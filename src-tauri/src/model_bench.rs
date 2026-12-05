//! Head-to-head test of cleanup and Ask/Edit models on Vellum's own request paths. It spends
//! OpenRouter credit (about $0.10–0.50 a run), so it is ignored by default:
//!
//!   cargo test --lib model_bench -- --ignored --nocapture
//!
//! Cleanup replays the dictations in %APPDATA%\Vellum\history.db through `pipeline::clean_priced`
//! with each model. Edit/Write uses `pipeline::command_request`; the assistant cases send one step
//! of `assistant::system_prompt` + `assistant::tool_schemas` and record which tool the model picks
//! (nothing is executed). Results go to docs/research/model-test/results.json.

use crate::context::AppContext;
use crate::openrouter::{self as or, ChatOptions};
use crate::recall::Recall;
use crate::{assistant, pipeline, secrets, settings};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const CLEANUP: &[&str] = &["google/gemini-3.1-flash-lite", "deepseek/deepseek-v4.1-flash", "anthropic/claude-haiku-5.5"];
const ASK: &[&str] = &["google/gemini-3.5-flash-lite", "anthropic/claude-haiku-5.5", "deepseek/deepseek-v4.1-flash"];
/// Each dictation runs this many times per model, so latency has a spread and not one sample.
const ROUNDS: usize = 2;
/// Hard stop on spend: the run aborts before making more calls than this. Results are saved
/// after every section, so a stop keeps what ran.
const MAX_CALLS: usize = 180;

const EDITS: &[(&str, Option<&str>, &str)] = &[
    ("make this sound more professional", Some("hey so the build is broken again cuz someone pushed without running tests, can everyone pls run them first thx"), "Slack"),
    ("turn this into a bulleted list", Some("We need to book the venue, send invites to the team, order catering for thirty people and confirm the AV setup by Friday."), "Notion"),
    ("fix the grammar and spelling", Some("Their going to the meeting tomorow but they dont know were it is."), "Microsoft Word"),
    ("translate this into Spanish", Some("The report is ready. I'll send it to you this afternoon."), "Outlook"),
    ("write a two sentence note thanking Sam for the birthday gift", None, "Outlook"),
    ("shorten this to one sentence", Some("I wanted to let you know that I won't be able to make it to the meeting on Thursday afternoon because I have a doctor's appointment that I couldn't reschedule, but I'll catch up on the notes afterwards."), "Slack"),
    ("make this friendlier", Some("Your invoice is overdue. Pay by Friday or your account will be suspended."), "Gmail"),
    ("turn this into a table with columns for name and role", Some("Ana is the designer, Ben handles the backend, and Chloe runs QA."), "Notion"),
    ("write a short reply saying Tuesday at 3 works for the budget call", None, "Outlook"),
];

/// (spoken request, tools that count as right; empty = answer without a tool, plus a word the answer must hold)
const TOOL_CASES: &[(&str, &[&str], &str)] = &[
    ("Remind me in ten minutes to take the laundry out.", &["set_timer", "set_reminder"], ""),
    ("Open Spotify.", &["open_app"], ""),
    ("Turn the volume down a little.", &["volume"], ""),
    ("What's the weather in London tomorrow?", &["weather"], ""),
    ("Who won the most recent Formula One race?", &["web_search"], ""),
    ("What does the error on my screen mean?", &["look_at_screen"], ""),
    ("How many fluid ounces are in a liter?", &[], "33"),
    ("Remember that my manager is Priya.", &["remember"], ""),
    ("Pause the music.", &["media"], ""),
    ("Skip to the next song.", &["media"], ""),
    ("Take a note: buy oat milk and batteries.", &["take_note"], ""),
    ("What did I write in my notes about the dentist?", &["find_notes", "read_note"], ""),
    ("Find the PDF I downloaded yesterday about the lease.", &["find_files"], ""),
    ("What reminders do I have?", &["list_reminders"], ""),
    ("Set an alarm for six thirty tomorrow morning.", &["set_reminder"], ""),
    ("Snap this window to the left half of the screen.", &["window"], ""),
    ("Open github.com.", &["open_target", "open_app"], ""),
    ("What's fifteen percent of two hundred and forty?", &[], "36"),
];

/// (question about docs/screens/11-settings-models.png, text the answer must hold)
const VISION: &[(&str, &str)] = &[
    ("What does the backup speech model cost per minute?", "0.0004"),
    ("What is 'Keep the microphone ready' set to?", "5 min"),
    ("Which cleanup model is entered on this screen?", "gemini-3.1-flash-lite"),
    ("Which speech recognition model is selected?", "Nemotron"),
    ("What does the red notice at the bottom of the sidebar ask for?", "OpenRouter key"),
];

/// (raw, app, process) of every dictation in the history, oldest first; none when there is no
/// history yet.
fn dictations() -> Vec<(String, String, String)> {
    let path = settings::data_dir().join("history.db");
    let Ok(db) = rusqlite::Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        println!("no history at {}", path.display());
        return vec![];
    };
    let Ok(mut q) = db.prepare("SELECT raw, app, process FROM entries WHERE mode = 'dictate' AND status = 'ok' AND trim(raw) <> '' ORDER BY id") else {
        return vec![];
    };
    let all: Vec<(String, String, String)> = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map(|rows| rows.filter_map(Result::ok).collect()).unwrap_or_default();
    // BENCH_SAMPLE_LIMIT=n keeps n dictations spread evenly over the history, for a cheap speed
    // screen of many models before the full run.
    match num("BENCH_SAMPLE_LIMIT", 0) {
        0 => all,
        n if n >= all.len() => all,
        n => (0..n).map(|i| all[i * all.len() / n].clone()).collect(),
    }
}

/// The models under test: the lists above, or a comma-separated override in an env var
/// (BENCH_CLEANUP / BENCH_ASK), for adding one model to an earlier run without repeating it.
fn models(var: &str, default: &[&str]) -> Vec<String> {
    match std::env::var(var) {
        Ok(v) if !v.trim().is_empty() => v.split(',').map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).collect(),
        _ => default.iter().map(|m| m.to_string()).collect(),
    }
}

/// Writes docs/research/model-test/<BENCH_OUT or results>.json.
fn save(out: &Value) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/research/model-test");
    std::fs::create_dir_all(&dir).unwrap();
    let name = std::env::var("BENCH_OUT").unwrap_or_else(|_| "results".into());
    std::fs::write(dir.join(format!("{name}.json")), serde_json::to_string_pretty(out).unwrap()).unwrap();
}

/// A number from an env var, or the default (BENCH_ROUNDS, BENCH_MAX_CALLS).
fn num(var: &str, default: usize) -> usize {
    std::env::var(var).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

/// Sections named in BENCH_SKIP (comma-separated: cleanup, edit, tools, vision) don't run.
fn skip(section: &str) -> bool {
    std::env::var("BENCH_SKIP").is_ok_and(|v| v.split(',').any(|s| s.trim() == section))
}

/// The local pass alone on the same dictations, with each one's own app style: what the user gets
/// when the AI pass is off, times out or fails. No network and no spend, but it reads the private
/// history, so it is ignored by default too:
///
///   cargo test --lib local_bench -- --ignored --nocapture
///
/// Writes docs/research/model-test/<LOCAL_OUT or local>.json (its own variable, so a paid run's
/// BENCH_OUT, whose filter also matches this test, isn't overwritten).
#[test]
#[ignore]
fn local_bench() {
    let base = settings::load();
    crate::vocab::configure(&base);
    let samples = dictations();
    // Warm the compiled patterns once, so the timing below is per dictation, not start-up.
    let _ = crate::cleanup::local_pass("warm up, no wait, warm. new line i think", &base.cleanup, &base.dictionary, &base.snippets, &base.language);
    let t0 = Instant::now();
    let rows: Vec<Value> = samples
        .iter()
        .enumerate()
        .map(|(i, (raw, app, process))| {
            let (c, style) = base.cleanup_for(process);
            let out = crate::cleanup::local_pass(raw, &c, &base.dictionary, &base.snippets, &base.language);
            json!({ "sample": i, "app": app, "style": style.unwrap_or_else(|| "Default".into()), "raw": raw, "out": out, "llm": crate::cleanup::needs_llm(&out, &c) })
        })
        .collect();
    println!("local pass: {} dictations in {} µs", rows.len(), t0.elapsed().as_micros());
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/research/model-test");
    std::fs::create_dir_all(&dir).unwrap();
    let name = std::env::var("LOCAL_OUT").unwrap_or_else(|_| "local".into());
    std::fs::write(dir.join(format!("{name}.json")), serde_json::to_string_pretty(&json!({ "local": rows })).unwrap()).unwrap();
}

/// Today's output handling (sanitising, markdown, the drift check) over the model outputs of a
/// saved run, without new calls: shows what each change does to real outputs for free.
///
///   BENCH_IN=results-before cargo test --lib replay_bench -- --ignored --nocapture
///
/// Writes docs/research/model-test/<BENCH_IN>-replayed.json.
#[test]
#[ignore]
fn replay_bench() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/research/model-test");
    let name = std::env::var("BENCH_IN").unwrap_or_else(|_| "results".into());
    // Nothing saved yet (or a paid run's filter picked this up): nothing to replay.
    let Ok(saved) = std::fs::read_to_string(dir.join(format!("{name}.json"))) else {
        println!("no {name}.json to replay");
        return;
    };
    let run: Value = serde_json::from_str(&saved).unwrap();
    let base = settings::load();
    crate::vocab::configure(&base);
    let mut rows = vec![];
    for r in run["cleanup"].as_array().map(Vec::as_slice).unwrap_or_default() {
        // Each saved row carries its own text and style, so a history that changed since the run
        // (or is empty) doesn't matter.
        let (Some(raw), Some(out)) = (r["raw"].as_str(), r["out"].as_str()) else { continue };
        let c = match r["process"].as_str() {
            Some(process) => base.cleanup_for(process).0,
            // Runs saved before rows held the process: find the style by its name.
            None => {
                let style = r["style"].as_str().unwrap_or("").trim_end_matches(" (local cleanup)");
                base.app_styles.iter().find(|s| s.enabled && s.name == style).map_or_else(|| base.cleanup.clone(), |s| s.cleanup.clone())
            }
        };
        // The model's own reply where the run saved it; older runs saved only what Vellum kept,
        // which after a fallback is the local text.
        let reply = r["reply"].as_str().unwrap_or(out);
        let local = crate::cleanup::local_pass(raw, &c, &base.dictionary, &base.snippets, &base.language);
        let said = format!("{raw} {local}");
        let cleaned = crate::cleanup::finish_cleanup(reply, &said, &c);
        let drift = r["ms"].as_u64().unwrap_or(0) > 0 && crate::cleanup::drifted(&said, &local, &cleaned, &c);
        rows.push(json!({ "model": r["model"], "sample": r["sample"], "drifted": drift, "changed": cleaned != reply, "before": reply, "after": if drift { local } else { cleaned } }));
    }
    std::fs::write(dir.join(format!("{name}-replayed.json")), serde_json::to_string_pretty(&json!({ "replayed": rows })).unwrap()).unwrap();
}

fn bump(calls: &mut usize) {
    *calls += 1;
    let cap = num("BENCH_MAX_CALLS", MAX_CALLS);
    assert!(*calls <= cap, "spend cap: more than {cap} calls");
}

#[tokio::test]
#[ignore]
async fn model_bench() {
    let key = secrets::get_key().expect("OpenRouter key in the credential store");
    or::load_reasoning_catalog().await;
    // BENCH_DEFAULTS=1 tests a fresh install's settings and leaves the user's settings.json unread.
    let base = if std::env::var("BENCH_DEFAULTS").is_ok_and(|v| v == "1") { settings::Settings::default() } else { settings::load() };
    let mut calls = 0usize;
    let cleanup_models = models("BENCH_CLEANUP", CLEANUP);
    let ask_models = models("BENCH_ASK", ASK);
    let mut out = json!({ "ranAt": chrono::Local::now().to_rfc3339(), "cleanupModels": cleanup_models, "askModels": ask_models });

    // ---- cleanup: the real dictations through the real cleanup path ----
    let samples = if skip("cleanup") { vec![] } else { dictations() };
    let mut rows = vec![];
    for round in 0..num("BENCH_ROUNDS", ROUNDS) {
        for (i, (raw, app, process)) in samples.iter().enumerate() {
            // Rotate the order so no model always goes first on a cold connection.
            for k in 0..cleanup_models.len() {
                let model = cleanup_models[(i + round + k) % cleanup_models.len()].as_str();
                let mut s = base.clone();
                s.cleanup_model = model.into();
                let ctx = AppContext { process: process.clone(), app_name: app.clone(), ..Default::default() };
                bump(&mut calls);
                let (text, ms, style, cost, reply) = pipeline::clean_with_reply(&s, &key, raw, &ctx).await;
                println!("cleanup {model} #{i} r{round}: {ms} ms ${cost:.6} {style}");
                // "reply" is the model's own text; "out" is what Vellum kept (the local text after
                // a fallback).
                rows.push(json!({ "model": model, "sample": i, "round": round, "raw": raw, "app": app, "process": process, "reply": reply, "out": text, "ms": ms, "cost": cost, "style": style }));
            }
        }
    }
    out["cleanup"] = json!(rows);
    save(&out);

    // ---- Edit / Write ----
    let mut rows = vec![];
    for (i, (instruction, selection, app)) in EDITS.iter().enumerate().filter(|_| !skip("edit")) {
        for model in &ask_models {
            let (messages, opts) = pipeline::command_request(&base, instruction, *selection, app);
            bump(&mut calls);
            let r = or::chat_priced(&key, model, &messages, &opts).await;
            let (text, ms, cost, err) = match r {
                Ok((t, ms, c)) => {
                    let said = format!("{instruction}\n{}", selection.unwrap_or(""));
                    (crate::cleanup::sanitize_llm_output(&t, &said, crate::cleanup::Reply::Edit), ms, c, String::new())
                }
                Err(e) => (String::new(), 0, 0.0, e.to_string()),
            };
            println!("edit {model} #{i}: {ms} ms ${cost:.6} {err}");
            rows.push(json!({ "model": model, "case": i, "instruction": instruction, "selection": selection, "out": text, "ms": ms, "cost": cost, "error": err }));
        }
    }
    out["edit"] = json!(rows);
    save(&out);

    // ---- assistant: which tool does it reach for, and how fast ----
    let mut s = base.clone();
    s.ask_web_search = true;
    s.screen_context_for_ask = true;
    s.assistant_memory = true;
    s.assistant_speak = true;
    let recall = Recall::memory();
    let ctx = AppContext { process: "chrome.exe".into(), app_name: "Google Chrome".into(), title: "Inbox".into(), ..Default::default() };
    let tools = assistant::tool_schemas(&s);
    let system = assistant::system_prompt(&s, &ctx, &recall);
    let opts = ChatOptions { max_tokens: 700, web_search: false, zdr: s.zero_data_retention, timeout: Duration::from_secs(30) };
    let mut rows = vec![];
    for (i, (question, want, must)) in TOOL_CASES.iter().enumerate().filter(|_| !skip("tools")) {
        for model in &ask_models {
            let messages = vec![json!({ "role": "system", "content": system }), json!({ "role": "user", "content": question })];
            bump(&mut calls);
            let t0 = Instant::now();
            let r = or::chat_stream(&key, model, &messages, &tools, &opts, |_| {}).await;
            let ms = t0.elapsed().as_millis() as u64;
            let row = match r {
                Ok(st) => {
                    let picked: Vec<Value> = st.tool_calls.iter().map(|c| json!({ "name": c.name, "args": c.arguments })).collect();
                    let names: Vec<&str> = st.tool_calls.iter().map(|c| c.name.as_str()).collect();
                    let right = if want.is_empty() {
                        names.is_empty() && st.content.contains(must)
                    } else {
                        names.iter().any(|n| want.contains(n))
                    };
                    println!("tool {model} #{i}: {ms} ms {names:?} right={right}");
                    json!({ "model": model, "case": i, "question": question, "want": want, "tools": picked, "text": st.content, "firstTokenMs": st.first_token_ms, "ms": ms, "cost": st.cost, "right": right, "error": "" })
                }
                Err(e) => {
                    println!("tool {model} #{i}: error {e}");
                    json!({ "model": model, "case": i, "question": question, "want": want, "ms": ms, "right": false, "error": e.to_string() })
                }
            };
            rows.push(row);
        }
    }
    out["tools"] = json!(rows);
    save(&out);

    // ---- vision: a screen question with the screenshot attached ----
    if skip("vision") {
        return;
    }
    // The old Models settings screen (from git: 7ae38e9^:docs/screens/11-settings-models.png).
    let png = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../docs/research/model-test/vision-settings-models.png")).expect("screenshot");
    let url = format!("data:image/png;base64,{}", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png));
    let mut rows = vec![];
    for (i, (question, must)) in VISION.iter().enumerate() {
        for model in &ask_models {
            let messages = vec![
                json!({ "role": "system", "content": system }),
                json!({ "role": "user", "content": [
                    { "type": "text", "text": question },
                    { "type": "image_url", "image_url": { "url": url } },
                ]}),
            ];
            bump(&mut calls);
            let t0 = Instant::now();
            let r = or::chat_stream(&key, model, &messages, &[], &opts, |_| {}).await;
            let ms = t0.elapsed().as_millis() as u64;
            let row = match r {
                Ok(st) => {
                    let right = st.content.contains(must);
                    println!("vision {model} #{i}: {ms} ms right={right}");
                    json!({ "model": model, "case": i, "question": question, "text": st.content, "firstTokenMs": st.first_token_ms, "ms": ms, "cost": st.cost, "right": right, "error": "" })
                }
                Err(e) => json!({ "model": model, "case": i, "question": question, "ms": ms, "right": false, "error": e.to_string() }),
            };
            rows.push(row);
        }
    }
    out["vision"] = json!(rows);
    out["calls"] = json!(calls);
    save(&out);
    println!("{calls} calls; wrote docs/research/model-test/results.json");
}
