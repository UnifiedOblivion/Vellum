//! The voice assistant: a spoken, multi-turn conversation that can act on Windows.
//!
//! One turn: the question (with any selected text) goes to the model with the tool list; its answer
//! streams back and every finished sentence is spoken at once. Tool calls run between model steps
//! (at most a few per turn). Pressing Ask again within a minute of the last reply continues the same
//! conversation; pressing any Vellum shortcut while it talks cuts it off.

use crate::context::{self, AppContext};
use crate::openrouter::{self as or, ChatOptions, OrError};
use crate::pipeline::{emit_overlay, AppState, OverlayState};
use crate::recall::{self, Recall};
use crate::schedule::Repeat;
use crate::settings::Settings;
use crate::speech::{self, Sentences, Utterance, Voice};
use crate::tools;
use once_cell::sync::OnceCell;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

/// A follow-up within this long continues the conversation.
pub const THREAD_WINDOW: Duration = Duration::from_secs(60);
const MAX_STEPS: usize = 6;
const KEEP_MESSAGES: usize = 24;

pub struct Assistant {
    pub recall: Recall,
    convo: Mutex<Conversation>,
    /// Bumped by every interruption; a turn stops at its next step when it no longer matches.
    cancel: AtomicU64,
    reminders_changed: tokio::sync::Notify,
    /// The window the user was in when they asked, for look_at_screen.
    hwnd: Mutex<isize>,
    /// That window's exe, so look_at_screen can refuse a password manager.
    process: Mutex<String>,
    /// Counts turns, so a confirmation can be tied to the user speaking again.
    turn_no: AtomicU64,
    /// Actions that asked the user for a yes: canonical call -> the turn that asked.
    asked: Mutex<std::collections::HashMap<String, u64>>,
}

#[derive(Default)]
struct Conversation {
    messages: Vec<Value>,
    last: Option<Instant>,
}

static ASSISTANT: OnceCell<Assistant> = OnceCell::new();

pub fn init(recall: Recall) {
    let _ = ASSISTANT.set(Assistant {
        recall,
        convo: Mutex::new(Conversation::default()),
        cancel: AtomicU64::new(0),
        reminders_changed: tokio::sync::Notify::new(),
        hwnd: Mutex::new(0),
        process: Mutex::new(String::new()),
        turn_no: AtomicU64::new(0),
        asked: Mutex::new(Default::default()),
    });
}

pub fn get() -> &'static Assistant {
    ASSISTANT.get().expect("assistant initialised at startup")
}

/// Stop talking and abandon the running turn (a new shortcut, Esc, or the card's Stop / Close).
pub fn interrupt() {
    if let Some(a) = ASSISTANT.get() {
        a.cancel.fetch_add(1, Ordering::AcqRel);
    }
    speech::stop();
    // A ringing alarm goes quiet too, but stays known so "snooze" by voice still works.
    crate::alarm::silence();
    // A step app control was holding on screen for the user's yes: they answered or stopped it.
    crate::ink::dismiss();
}

/// Reminders changed (set, cancelled, snoozed, gone off): wake the reminder loop and refresh the
/// list in the main window.
pub(crate) fn reminders_changed(app: &AppHandle) {
    if let Some(a) = ASSISTANT.get() {
        a.reminders_changed.notify_one();
    }
    let _ = app.emit_to("main", "vellum://reminders", ());
}

/// Close the card and start the next question fresh.
pub fn end_conversation() {
    interrupt();
    CARDS_CLOSED.fetch_add(1, Ordering::AcqRel);
    if let Some(a) = ASSISTANT.get() {
        *a.convo.lock() = Conversation::default();
    }
}

/// Events the overlay's conversation card draws from.
#[derive(Serialize, Clone)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Event {
    Start { turn: u64, question: String, new_thread: bool, app: String, reminder: bool },
    Delta { text: String },
    Tool { id: String, label: String, state: &'static str },
    Sources { items: Vec<Source> },
    Speaking { on: bool },
    Done { ms: u64 },
    Error { message: String },
    /// A reminder or alarm went off (alarm.rs): the card offers Snooze and Dismiss, and lights
    /// while it rings.
    Alert { id: i64, alarm: bool, ringing: bool, snooze: bool },
    /// A button on the answer card that opens part of the app ("openCalendar"), through
    /// overlay_action.
    Action { action: String, label: String },
    /// The card's title for this turn, in place of "Reminder" ("Research ready").
    Heading { title: String },
    /// Automatic memory changes applied after a turn (curator.rs), rendered as quiet chips with Undo.
    Memory { turn: u64, changes: Vec<crate::curator::MemoryChange> },
    /// App control at work (operate.rs): the app, the step it is on and what that step does, for
    /// the tool row `id`. `act` is click, double, right, hover, type, key, scroll, window, wait,
    /// launch or read; `state` is reading, acting, confirm, done, failed or stopped. `max` is the
    /// most steps one run takes.
    Operate { id: String, app: String, step: u32, max: u32, act: &'static str, label: String, state: &'static str },
}

/// Bumped each time the card closes and the conversation ends, so a background job (research)
/// knows whether the card it started from is still up.
static CARDS_CLOSED: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize, Clone)]
pub struct Source {
    pub url: String,
    pub title: String,
}

fn emit(app: &AppHandle, e: Event) {
    let _ = app.emit_to("overlay", "vellum://assistant", &e);
}

/// Offer a button on the answer card that opens part of the app, e.g. Settings → Calendar when a
/// calendar tool finds none set up (calendar.rs).
pub(crate) fn offer(app: &AppHandle, action: &str, label: &str) {
    emit(app, Event::Action { action: action.to_string(), label: label.to_string() });
}

/// True while the overlay card still holds a live conversation containing `turn` (not closed since).
pub(crate) fn is_turn_on_card(turn: u64) -> bool {
    let Some(a) = ASSISTANT.get() else { return false };
    if turn == 0 {
        return false;
    }
    let c = a.convo.lock();
    !c.messages.is_empty() && a.turn_no.load(Ordering::Acquire) >= turn
}

/// Send newly applied automatic memory changes to the overlay card for `turn`.
pub(crate) fn emit_memory(app: &AppHandle, turn: u64, changes: Vec<crate::curator::MemoryChange>) {
    emit(app, Event::Memory { turn, changes });
}

/// The voice answers are spoken in: the chosen platform with its key, or the Windows voice when
/// that platform has no key.
pub fn voice(s: &Settings) -> Voice {
    let cloud = if s.assistant_platform == crate::settings::PLATFORM_ELEVENLABS {
        crate::secrets::get_eleven().map(|key| speech::Cloud::Eleven { key, voice_id: s.assistant_voice.clone(), model: s.assistant_tts_model.clone() })
    } else {
        crate::secrets::get_key().map(|key| speech::Cloud::OpenRouter {
            key,
            voice: crate::openrouter::speech_voice_for(&s.assistant_or_model, &s.assistant_or_voice),
            speed_range: crate::openrouter::speech_speed_range(&s.assistant_or_model),
            model: s.assistant_or_model.clone(),
        })
    };
    Voice { cloud, speed: s.assistant_speed.clamp(MIN_SPEED, MAX_SPEED), volume: s.assistant_volume }
}

/// The assistant's speaking-rate range; a rate saved outside it (older builds went to 2×) is
/// pulled back in.
pub const MIN_SPEED: f32 = 0.8;
pub const MAX_SPEED: f32 = 1.5;

pub struct TurnInput {
    pub question: String,
    pub selection: Option<String>,
    pub ctx: AppContext,
    /// What the user circled on screen while asking (ink.rs).
    pub circles: Option<crate::ink::Captured>,
    /// Length of the spoken question, to place each circle in it.
    pub duration_ms: u64,
}

fn data_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png))
}

/// The user's message for a question asked while circling things: the question with a
/// "[circle N]" marker where each was drawn, what each one holds, then the images.
fn circled_message(question: &str, c: &crate::ink::Captured, duration_ms: u64) -> Value {
    let order: Vec<(usize, u64)> = c.marks.iter().map(|m| (m.n, m.at_ms)).collect();
    let mut text = crate::ink::mark_question(question, duration_ms, &order);
    text.push_str(&format!(
        "\n\nWhile speaking, the user circled {} on their screen with the mouse. Words like \"this\", \"that\", \"here\" or \"these\" refer to the circled things; [circle N] shows when each was drawn.",
        if c.marks.len() == 1 { "one thing".to_string() } else { format!("{} things, numbered in the order drawn", c.marks.len()) }
    ));
    for m in &c.marks {
        text.push_str(&format!("\nCircle {}:", m.n));
        if !m.element.is_empty() {
            text.push_str(&format!(" around the {}.", m.element));
        }
        if !m.text.is_empty() {
            text.push_str(&format!(" Text inside (read by OCR, may have small errors): «{}».", m.text));
        }
    }
    text.push_str("\nImages follow: first the whole screen with each circle drawn and numbered in violet, then a close-up of each circle in order.");
    let mut parts = vec![json!({ "type": "text", "text": text })];
    if let Some(o) = &c.overview {
        parts.push(json!({ "type": "image_url", "image_url": { "url": data_url(o) } }));
    }
    for m in &c.marks {
        parts.push(json!({ "type": "image_url", "image_url": { "url": data_url(&m.png) } }));
    }
    json!({ "role": "user", "content": parts })
}

/// Swap images in earlier turns for a short note, so a long conversation doesn't re-send them.
fn drop_images(messages: &mut [Value]) {
    for m in messages {
        if let Some(parts) = m.get_mut("content").and_then(|c| c.as_array_mut()) {
            for p in parts.iter_mut() {
                if p["type"] == "image_url" {
                    *p = json!({ "type": "text", "text": "(an image shown in an earlier turn)" });
                }
            }
        }
    }
}

/// Whether a turn still owns the card and the conversation: no newer turn has started and the
/// card has not been closed since it began (research's `on_card` asks the same).
fn owns_card(turn: u64, turn_now: u64, closed: u64, closed_now: u64) -> bool {
    turn_now == turn && closed_now == closed
}

pub struct TurnResult {
    pub text: String,
    pub llm_ms: u64,
    pub cost: f64,
    /// A newer turn started before this one finished. Its answer is partial and the card shows
    /// the newer one, so callers neither save it nor hand it to Copy and Insert.
    pub replaced: bool,
}

pub async fn turn(app: &AppHandle, state: &Arc<AppState>, key: &str, input: TurnInput) -> Result<TurnResult, OrError> {
    // An update waits for the turn to finish.
    let _working = crate::pipeline::Working::begin();
    let a = get();
    let s = state.settings();
    let my = a.cancel.load(Ordering::Acquire);
    let live = || a.cancel.load(Ordering::Acquire) == my;
    let t0 = Instant::now();
    *a.hwnd.lock() = input.ctx.hwnd;
    *a.process.lock() = input.ctx.process.clone();
    let closed = CARDS_CLOSED.load(Ordering::Acquire);
    let turn_no = a.turn_no.fetch_add(1, Ordering::AcqRel) + 1;
    let newest = || owns_card(turn_no, a.turn_no.load(Ordering::Acquire), closed, CARDS_CLOSED.load(Ordering::Acquire));

    let (mut messages, new_thread) = {
        let mut c = a.convo.lock();
        let fresh = c.last.map(|t| t.elapsed() > THREAD_WINDOW).unwrap_or(true) || c.messages.is_empty();
        if fresh {
            c.messages.clear();
            a.asked.lock().clear();
        }
        c.last = Some(Instant::now());
        (c.messages.clone(), fresh)
    };

    emit_overlay(app, OverlayState { phase: "answer", mode: "ask", app: input.ctx.app_name.clone(), ..Default::default() });
    emit(app, Event::Start { turn: turn_no, question: input.question.clone(), new_thread, app: input.ctx.app_name.clone(), reminder: false });
    crate::alarm::card_closed();

    let system = json!({ "role": "system", "content": system_prompt(&s, &input.ctx, &a.recall) });
    if messages.is_empty() {
        messages.push(system);
    } else {
        messages[0] = system;
    }
    let mut q = input.question.clone();
    if let Some(sel) = &input.selection {
        q = format!("{q}\n\nSelected text:\n<<<\n{sel}\n>>>");
    }
    // Earlier turns' images stay out of this request; this turn's go in.
    drop_images(&mut messages);
    match input.circles.as_ref().filter(|c| !c.marks.is_empty()) {
        Some(c) => messages.push(circled_message(&q, c, input.duration_ms)),
        None => messages.push(json!({ "role": "user", "content": q })),
    }

    let tool_list = tool_schemas(&s);
    let utter = s.assistant_speak.then(|| {
        let app2 = app.clone();
        Utterance::start(voice(&s), s.assistant_duck, move |on| emit(&app2, Event::Speaking { on }))
    });
    let mut sentences = Sentences::default();
    let mut answer = String::new();
    let mut sources: Vec<Source> = vec![];
    let mut cost = 0.0;
    let mut first_ms = 0;
    let opts = ChatOptions { max_tokens: 700, web_search: false, zdr: s.zero_data_retention, timeout: Duration::from_secs(30) };

    let mut result: Result<(), OrError> = Ok(());
    for step in 0..MAX_STEPS {
        if !live() {
            break;
        }
        // The last step gets no tools, so the model has to answer.
        let tools_now: &[Value] = if step + 1 == MAX_STEPS { &[] } else { &tool_list };
        let mut pending_delta = String::new();
        let mut last_emit = Instant::now();
        let streamed = or::chat_stream(key, &s.ask_model, &messages, tools_now, &opts, |t| {
            if a.cancel.load(Ordering::Acquire) != my {
                return;
            }
            answer.push_str(t);
            pending_delta.push_str(t);
            // Send the very first token with zero delay, then coalesce rapid SSE micro-chunks
            // (~24 ms / >= 32 bytes) to cut WebView2 IPC + DOM span churn without changing visuals.
            if pending_delta.len() >= 32 || last_emit.elapsed() >= Duration::from_millis(24) || answer.len() == t.len() {
                emit(app, Event::Delta { text: std::mem::take(&mut pending_delta) });
                last_emit = Instant::now();
            }
            if let Some(u) = &utter {
                for piece in sentences.push(t) {
                    u.say(piece);
                }
            }
        })
        .await;
        if !pending_delta.is_empty() && a.cancel.load(Ordering::Acquire) == my {
            emit(app, Event::Delta { text: std::mem::take(&mut pending_delta) });
        }
        let st = match streamed {
            Ok(st) => st,
            Err(e) => {
                result = Err(e);
                break;
            }
        };
        cost += st.cost;
        if first_ms == 0 && st.first_token_ms > 0 {
            first_ms = st.first_token_ms;
        }
        for (url, title) in st.sources {
            if !sources.iter().any(|x| x.url == url) {
                sources.push(Source { url, title });
            }
        }
        if st.tool_calls.is_empty() || !live() {
            if !st.content.is_empty() {
                messages.push(json!({ "role": "assistant", "content": st.content }));
            }
            break;
        }
        messages.push(json!({
            "role": "assistant",
            "content": if st.content.is_empty() { Value::Null } else { json!(st.content) },
            "tool_calls": st.tool_calls.iter().map(|c| json!({ "id": c.id, "type": "function", "function": { "name": c.name, "arguments": c.arguments } })).collect::<Vec<_>>(),
        }));
        let mut screenshot: Option<Vec<u8>> = None;
        let mut held: Vec<String> = vec![];
        for call in &st.tool_calls {
            // Stopped (Esc, another shortcut) while an earlier tool in this batch ran: run nothing
            // more. Each call still gets its reply, so the conversation stays valid to continue.
            if !live() {
                messages.push(json!({ "role": "tool", "tool_call_id": call.id, "content": "not run: the user stopped this request" }));
                continue;
            }
            let mut args: Value = serde_json::from_str(if call.arguments.trim().is_empty() { "{}" } else { &call.arguments }).unwrap_or(json!({}));
            if !args.is_object() {
                args = json!({});
            }
            // A yes counts only when this exact action asked in the turn just before: the model can't
            // confirm on the user's behalf, and an unanswered question doesn't stay approved. The
            // approval is used up as it's granted, so a doubled "yes" can't run the action twice.
            let gate = confirm_key(&call.name, &args);
            if args.get("confirmed").is_some() {
                let wants = match &args["confirmed"] {
                    Value::Bool(b) => *b,
                    Value::String(s) => s.trim().eq_ignore_ascii_case("true"),
                    _ => false,
                };
                let granted = wants && {
                    let mut asked = a.asked.lock();
                    let ok = asked.get(&gate).is_some_and(|t| t + 1 == turn_no);
                    if ok {
                        asked.remove(&gate);
                    }
                    ok
                };
                args["confirmed"] = json!(granted);
            }
            emit(app, Event::Tool { id: call.id.clone(), label: running_label(&call.name, &args), state: "running" });
            let out = run_tool(app, state, key, &s, &call.name, &args, &mut sources, &mut screenshot, &call.id, my).await;
            log::info!("tool {} -> {}", call.name, if out.ok { "ok" } else { "failed" });
            // Only Vellum's own gates hold an action (power, note deletes, calendar changes, app
            // control's risky steps and connector writes); mcp::call keeps a server's text from
            // passing for one.
            let asking = !out.ok
                && (call.name == "power"
                    || call.name == "open_target"
                    || call.name == "delete_note"
                    || call.name == "operate_app"
                    || crate::mcp::is_mcp(&call.name)
                    || crate::calendar::is_calendar(&call.name)
                    || crate::mail::is_mail(&call.name))
                && out.content.starts_with("needs_confirmation");
            if asking {
                a.asked.lock().insert(gate, turn_no);
            }
            let label = if asking {
                "Waiting for confirmation".to_string()
            } else if out.summary.is_empty() {
                running_label(&call.name, &args).trim_end_matches('…').to_string()
            } else {
                out.summary.clone()
            };
            let state = if asking { "ask" } else if out.ok { "ok" } else { "failed" };
            emit(app, Event::Tool { id: call.id.clone(), label, state });
            let content = if asking {
                let q = out.content.trim_start_matches("needs_confirmation:").trim().to_string();
                held.push(q.clone());
                format!("needs_confirmation: not done; Vellum asked the user: {q}")
            } else {
                out.content
            };
            messages.push(json!({ "role": "tool", "tool_call_id": call.id, "content": content }));
        }
        // A held action ends the turn with Vellum's own question. Seen live: handed the question
        // back, the model told the user the held action was done.
        if !held.is_empty() {
            let q = held.join(" ");
            if !answer.is_empty() && !answer.ends_with(char::is_whitespace) {
                answer.push(' ');
                emit(app, Event::Delta { text: " ".into() });
            }
            answer.push_str(&q);
            emit(app, Event::Delta { text: q.clone() });
            if let Some(u) = &utter {
                if let Some(rest) = sentences.finish() {
                    u.say(rest);
                }
                u.say(q.clone());
            }
            messages.push(json!({ "role": "assistant", "content": q }));
            break;
        }
        if let Some(png) = screenshot {
            messages.push(json!({ "role": "user", "content": [
                { "type": "text", "text": "Here is the screenshot you asked for." },
                { "type": "image_url", "image_url": { "url": data_url(&png) } },
            ]}));
        }
        if !answer.is_empty() && !answer.ends_with(char::is_whitespace) {
            answer.push(' ');
            emit(app, Event::Delta { text: " ".into() });
        }
    }

    if let Some(u) = &utter {
        if let Some(rest) = sentences.finish() {
            u.say(rest);
        }
    }
    // A turn stopped (Esc, the card's Stop, a follow-up) and already replaced by a newer one, or
    // whose card was closed, leaves the conversation alone and says nothing more: its Done or
    // Error would end the newer turn's streaming on the same card, and its messages would
    // overwrite the newer turn's. Stopped with nothing newer, it ends as before: its exchange is
    // kept for a follow-up, and its Done takes the card out of "thinking" (the Stop button
    // relies on that). Decided, and sent, under the conversation's lock, which a newer turn takes
    // right after counting itself and before its Start: either it is counted first and this turn
    // is silent, or it starts from this exchange and its Start follows this Done. (An emit from
    // here only posts to the UI thread's queue, so holding the lock over it never waits on it.)
    {
        let mut c = a.convo.lock();
        if newest() {
            // The next turn swaps this turn's images out before sending anyway; doing it now keeps
            // several MB of screenshots from waiting in memory until then.
            let mut messages = messages;
            drop_images(&mut messages);
            c.messages = trim(messages);
            c.last = Some(Instant::now());
            if !sources.is_empty() {
                emit(app, Event::Sources { items: sources.clone() });
            }
            match result {
                Ok(()) => emit(app, Event::Done { ms: t0.elapsed().as_millis() as u64 }),
                Err(ref e) => emit(app, Event::Error { message: e.to_string() }),
            }
        } else {
            log::info!("assistant: turn {turn_no} was replaced before it finished; its exchange is dropped");
        }
    }
    // Enqueue memory curation before waiting on TTS playback and even if the turn was replaced or
    // the card was closed: the user's own words still stand, and the curator runs in a serialized
    // FIFO background queue (curator.rs) so it never delays speech or races later turns.
    let answer = answer.trim().to_string();
    if result.is_ok() && s.assistant_memory && s.assistant_auto_memory && !input.question.trim().is_empty() {
        crate::curator::enqueue_ask(turn_no, crate::curator::Exchange { question: input.question.clone(), answer: answer.clone() });
    }
    if let Some(u) = utter {
        u.finish().await;
    }
    // The minute for a follow-up starts when it stops talking; a newer turn keeps its own.
    {
        let mut c = a.convo.lock();
        if newest() {
            c.last = Some(Instant::now());
        }
    }
    result?;
    log::info!("assistant: first token {first_ms} ms, turn {} ms", t0.elapsed().as_millis());
    let replaced = a.turn_no.load(Ordering::Acquire) != turn_no;
    Ok(TurnResult { text: answer, llm_ms: first_ms, cost, replaced })
}

/// The tool name and its arguments without `confirmed`, keys sorted, so the asking call and the
/// confirming call compare equal whatever order the model writes them in.
fn confirm_key(name: &str, args: &Value) -> String {
    fn canon(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let mut keys: Vec<&String> = m.keys().filter(|k| *k != "confirmed").collect();
                keys.sort();
                Value::Array(keys.into_iter().map(|k| json!([k, canon(&m[k])])).collect())
            }
            Value::Array(a) => Value::Array(a.iter().map(canon).collect()),
            other => other.clone(),
        }
    }
    format!("{name}:{}", canon(args))
}

/// Keep the system prompt and the most recent exchanges, cut at a user message so no tool result
/// is left without the call that asked for it.
fn trim(mut m: Vec<Value>) -> Vec<Value> {
    if m.len() <= KEEP_MESSAGES + 1 {
        return m;
    }
    let mut start = m.len() - KEEP_MESSAGES;
    while start < m.len() && m[start]["role"] != "user" {
        start += 1;
    }
    let system = m.remove(0);
    let mut out = vec![system];
    out.extend(m.into_iter().skip(start - 1));
    out
}

pub(crate) fn system_prompt(s: &Settings, ctx: &AppContext, recall: &Recall) -> String {
    let now = chrono::Local::now();
    let mut p = format!(
        "You are Vellum, a voice assistant on the user's Windows PC. Today is {}, local time {} (UTC{}).\n",
        now.format("%A %-d %B %Y"),
        crate::formats::time(now.time()),
        now.format("%:z"),
    );
    p.push_str(&crate::formats::prompt_line());
    if s.assistant_speak {
        p.push_str(
            "Your replies are read aloud. Answer in one to three short spoken sentences; no markdown, no lists unless asked, no URLs. \
             Say numbers, times and units the way a person would.\n",
        );
    } else {
        p.push_str("Your replies are shown as text. Be brief and direct; plain text only.\n");
    }
    p.push_str(
        "Do things with your tools instead of explaining how. After a tool works, confirm in a few words. If it fails, say so plainly. \
         If a needed detail is missing, ask one short question. Never invent facts: use web_search for news, prices, scores, \
         schedules or anything recent. A tool result that starts with needs_confirmation means nothing happened yet: ask the user \
         that question, never say it is done, and only call the tool again with confirmed=true after they say yes.\n",
    );
    p.push_str(
        "To switch Wi-Fi, Bluetooth, airplane mode, dark mode, night light or do not disturb, set the brightness, or change the \
         speakers or microphone in use, call windows_setting (open_settings only shows a page). To do something inside an app \
         (click, fill in, write, change the app's own options), call operate_app with the app and the whole task in the user's \
         words; it works the app on screen. After a yes to its question, call it again with exactly the same app and task plus \
         confirmed=true.\n",
    );
    p.push_str(&routing_prompt());
    let connected: Vec<String> = s.connectors.iter().filter(|c| c.enabled).map(|c| c.name.clone()).collect();
    if !connected.is_empty() {
        p.push_str(&format!(
            "Tools named mcp_<service>__<tool> act in the user's connected services ({}). Read with them freely; \
             before changing anything, say what will change.\n",
            connected.join(", ")
        ));
    }
    if s.ask_research {
        p.push_str(
            "Research: when the user says research, look into, find out and compare, or asks something that needs several sources \
             weighed (comparisons, \"what's the best\", pros and cons, a contested or many-sided question), call research; use web_search \
             only for one quick fact. research runs in the background for a minute or more: say in one short sentence that you're on it \
             and will tell them when the report is ready, and don't answer the question yourself. If they say stop the research, call cancel_research.\n",
        );
    }
    p.push_str(&crate::calendar::prompt(s));
    p.push_str(&crate::mail::prompt(s));
    if !ctx.app_name.is_empty() {
        p.push_str(&format!("The user is in {} (window \"{}\").\n", ctx.app_name, ctx.title));
    }
    p.push_str(
        "Reminders: set_reminder for a time of day; for a schedule give repeat (\"every weekday at 7\" is weekdays, \
         \"Mondays and Thursdays\" is weekly:mon,thu), and kind alarm when the user says alarm or wake me up. set_timer is for countdowns.\n\
         Notes: take_note keeps anything the user wants written down or kept (lists, ideas, things to do, a note they dictate); \
         \"add X to my Y list\" is take_note with title Y. For questions about their notes, find_notes then read_note.\n",
    );
    if let Some(al) = crate::alarm::recent() {
        let what = if al.alarm { "An alarm" } else if al.timer { "A timer" } else { "A reminder" };
        let label = if al.text.is_empty() { String::new() } else { format!(" (\"{}\")", al.text) };
        p.push_str(&format!(
            "{what}{label} went off {} min ago. If the user says stop, dismiss, snooze or I'm up, call stop_alarm; snooze_minutes is 10 unless they say.\n",
            al.at.elapsed().as_secs() / 60
        ));
    }
    if s.assistant_memory {
        let facts = recall.facts_for_prompt(40);
        p.push_str("Use remember when the user tells you a lasting fact or preference about themselves, or asks you to remember something about them; forget when they ask. Content they want kept is a note, not memory.\n");
        if !facts.is_empty() {
            p.push_str("What you know about the user:\n");
            for f in &facts {
                p.push_str(&format!("[{}] {}\n", f.id, f.text));
            }
        }
    }
    p
}

/// Which tool does a PC task: the quick, exact one whenever there is one, app control only for
/// what has to be done on screen.
pub(crate) fn routing_prompt() -> String {
    "Pick the most direct tool, since each does its job at once and exactly: volume and media for sound and playback; window to \
     switch to, minimize, maximize, snap, close or move a window to the other screen; open_app, open_target and open_settings to \
     open an app, a file, a folder, a web page or a Settings page; windows_setting for the switches above; type_text to put \
     text where the cursor already is; clipboard to copy or read. Use operate_app only for what needs clicking or typing inside \
     an app's own window, and never for something one of those tools does. operate_app opens the app itself, so don't call \
     open_app first; give it the whole task in one call (\"open the Downloads folder in File Explorer and sort it by date\"), \
     and a task across two apps as one call naming the app it ends in. When the user wants an app opened and then something \
     done in it, that is one operate_app call. After any tool, say what was done in a few words, in the past tense, without \
     listing the steps.\n"
        .to_string()
}

pub(crate) fn tool_schemas(s: &Settings) -> Vec<Value> {
    let f = |name: &str, desc: &str, params: Value| json!({ "type": "function", "function": { "name": name, "description": desc, "parameters": params } });
    let mut v = tools::schemas();
    v.push(f(
        "set_timer",
        "Start a countdown timer. Vellum chimes and speaks when it ends.",
        json!({ "type": "object", "properties": { "seconds": { "type": "integer", "minimum": 1 }, "label": { "type": "string" } }, "required": ["seconds"] }),
    ));
    v.push(f(
        "set_reminder",
        "Remind the user at a local date and time, once or on a repeating schedule. Work out the time from today's date. kind alarm rings until dismissed.",
        json!({ "type": "object", "properties": {
            "when": { "type": "string", "description": "Local time, YYYY-MM-DDTHH:MM; for a repeating one, the first time" },
            "text": { "type": "string" },
            "repeat": { "type": "string", "description": "Omit for once. daily, weekdays, weekends, weekly:mon,wed (any days), every:30m or every:2h" },
            "kind": { "type": "string", "enum": ["reminder", "alarm"] }
        }, "required": ["when", "text"] }),
    ));
    v.push(f("list_reminders", "List reminders, alarms and timers with their ids and schedules.", json!({ "type": "object", "properties": {} })));
    v.push(f(
        "cancel_reminder",
        "Cancel a reminder, alarm or timer by id (from list_reminders). A repeating one is cancelled entirely.",
        json!({ "type": "object", "properties": { "id": { "type": "integer" } }, "required": ["id"] }),
    ));
    v.push(f(
        "stop_alarm",
        "Stop the alarm or reminder that just went off. Give snooze_minutes to have it go off again later; omit it to dismiss.",
        json!({ "type": "object", "properties": { "snooze_minutes": { "type": "integer", "minimum": 1 } } }),
    ));
    v.extend(crate::notes::schemas());
    if s.assistant_memory {
        v.push(f(
            "remember",
            "Save a lasting fact about the user, written in the third person, e.g. \"Maya is the user's manager\".",
            json!({ "type": "object", "properties": { "fact": { "type": "string" } }, "required": ["fact"] }),
        ));
        v.push(f("forget", "Delete a remembered fact by its id.", json!({ "type": "object", "properties": { "id": { "type": "integer" } }, "required": ["id"] })));
    }
    if s.ask_web_search {
        v.push(f(
            "web_search",
            "Search the web for current or factual information. Returns an answer with sources.",
            json!({ "type": "object", "properties": { "query": { "type": "string" } }, "required": ["query"] }),
        ));
    }
    if s.ask_research {
        v.push(f(
            "research",
            "Research a question in depth in the background: several web searches, reads the pages, weighs the sources, then speaks a short \
             summary and saves a full report with sources in Notes. Returns at once; the result comes a minute or more later.",
            json!({ "type": "object", "properties": {
                "question": { "type": "string", "description": "The full question in the user's words, with every detail they gave (place, budget, dates)" },
                "depth": { "type": "string", "enum": ["quick", "standard", "deep"], "description": "quick: a few sources, under a minute; standard (default); deep: more searches and pages, for big or contested questions or when the user asks for thorough" }
            }, "required": ["question"] }),
        ));
        v.push(f("cancel_research", "Stop the research that is running.", json!({ "type": "object", "properties": {} })));
    }
    if s.screen_context_for_ask {
        v.push(f(
            "look_at_screen",
            "See a screenshot of the window the user was in when they asked. Use it when they refer to what is on screen.",
            json!({ "type": "object", "properties": {} }),
        ));
    }
    v.push(crate::agents::schema(&s.coding_agent, &s.coding_open_in));
    v.extend(crate::calendar::schemas(s));
    v.extend(crate::mail::schemas(s));
    v.push(crate::winsettings::schema());
    v.push(crate::operate::schema());
    v.extend(crate::mcp::schemas());
    v
}

fn running_label(name: &str, args: &Value) -> String {
    let arg = |k: &str| args[k].as_str().unwrap_or_default().to_string();
    match name {
        "open_app" => format!("Opening {}…", arg("name")),
        "open_target" => "Opening…".into(),
        "open_settings" => "Opening Settings…".into(),
        "find_files" => format!("Searching for \"{}\"…", arg("query")),
        "media" => "Controlling media…".into(),
        "volume" => "Adjusting volume…".into(),
        "window" => "Arranging windows…".into(),
        "clipboard" => "Using clipboard…".into(),
        "type_text" => "Typing…".into(),
        "weather" => format!("Checking weather in {}…", arg("location")),
        "power" => "Power…".into(),
        "set_timer" => "Setting timer…".into(),
        "set_reminder" if arg("kind") == "alarm" => "Setting alarm…".into(),
        "set_reminder" => "Setting reminder…".into(),
        "list_reminders" => "Checking reminders…".into(),
        "cancel_reminder" => "Canceling…".into(),
        "stop_alarm" if args["snooze_minutes"].is_number() => "Snoozing…".into(),
        "stop_alarm" => "Dismissing…".into(),
        "take_note" => "Saving note…".into(),
        "find_notes" => "Searching notes…".into(),
        "read_note" => "Reading note…".into(),
        "update_note" => "Updating note…".into(),
        "delete_note" => "Deleting note…".into(),
        "remember" => "Saving to memory…".into(),
        "forget" => "Removing from memory…".into(),
        "web_search" => format!("Searching \"{}\"…", arg("query")),
        "research" => "Starting research…".into(),
        "cancel_research" => "Stopping research…".into(),
        "look_at_screen" => "Checking screen…".into(),
        "start_coding_task" => crate::agents::label(args),
        n if crate::calendar::is_calendar(n) => crate::calendar::label(n).unwrap_or("Calendar…").to_string(),
        n if crate::mail::is_mail(n) => crate::mail::label(n, args).unwrap_or("Mail…").to_string(),
        "windows_setting" => {
            let what = match arg("setting").replace('_', " ") {
                w if w.is_empty() => "a setting".to_string(),
                w => w,
            };
            match arg("action").as_str() {
                "get" | "list" => format!("Checking {what}…"),
                _ => format!("Changing {what}…"),
            }
        }
        "operate_app" => match arg("app") {
            a if a.trim().is_empty() => "Working in this app…".into(),
            a => format!("Working in {a}…"),
        },
        other => match crate::mcp::label(other) {
            Some(l) => format!("{l}…"),
            None => format!("{other}…"),
        },
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_tool(
    app: &AppHandle,
    _state: &Arc<AppState>,
    key: &str,
    s: &Settings,
    name: &str,
    args: &Value,
    sources: &mut Vec<Source>,
    screenshot: &mut Option<Vec<u8>>,
    call_id: &str,
    // The turn's interruption count: a long tool stops once it moves on.
    my: u64,
) -> tools::ToolOutput {
    let a = get();
    let ok = |content: String, summary: String| tools::ToolOutput { content, summary, ok: true };
    let fail = |content: &str| tools::ToolOutput { content: content.to_string(), summary: String::new(), ok: false };
    match name {
        "set_timer" => {
            let secs = args["seconds"].as_i64().unwrap_or(0);
            if secs <= 0 {
                return fail("seconds must be positive");
            }
            let due = chrono::Local::now().naive_local() + chrono::Duration::seconds(secs);
            let label = args["label"].as_str().unwrap_or_default();
            let id = a.recall.add_reminder(&due, label, true);
            reminders_changed(app);
            ok(format!("timer {id} set, ends {}", recall::fmt(&due)), format!("Timer · {}", human_span(secs)))
        }
        "set_reminder" => {
            let Some(when) = args["when"].as_str().and_then(recall::parse) else { return fail("when must be YYYY-MM-DDTHH:MM local time") };
            let Some(rule) = Repeat::parse(args["repeat"].as_str().unwrap_or_default()) else {
                return fail("repeat must be daily, weekdays, weekends, weekly:mon,wed (any days), every:30m or every:2h; omit it for once");
            };
            let kind = if args["kind"].as_str() == Some("alarm") { "alarm" } else { "reminder" };
            let now = chrono::Local::now().naive_local();
            let mut due = rule.first_at_or_after(when);
            if due < now {
                // A series set for a time already gone today starts at its next occurrence.
                match rule.next_after(due, now) {
                    Some(next) => due = next,
                    None => return fail("that time has already passed; ask the user for a future time"),
                }
            }
            let text = args["text"].as_str().unwrap_or_default();
            let id = a.recall.add_scheduled(&due, text, kind, rule);
            reminders_changed(app);
            let noun = if kind == "alarm" { "Alarm" } else { "Reminder" };
            let when_words = if rule.repeats() { rule.describe(due) } else { format!("{} {}", due.format("%a"), crate::formats::time(due.time())) };
            ok(format!("{kind} {id} set: {}, first at {}", rule.describe(due), recall::fmt(&due)), format!("{noun} · {when_words}"))
        }
        "list_reminders" => {
            let list: Vec<Value> = a
                .recall
                .reminders()
                .iter()
                .map(|r| {
                    let rule = Repeat::parse(&r.repeat).unwrap_or(Repeat::Once);
                    let due = recall::parse(&r.due);
                    json!({
                        "id": r.id,
                        "kind": if r.timer { "timer" } else { r.kind.as_str() },
                        "text": r.text,
                        "next": if r.done { Value::Null } else { json!(r.due) },
                        "schedule": due.map(|d| rule.describe(d)).unwrap_or_default(),
                        "paused": r.paused,
                        "missed": if r.missed.is_empty() { Value::Null } else { json!(r.missed) },
                    })
                })
                .collect();
            ok(Value::Array(list).to_string(), String::new())
        }
        "cancel_reminder" => {
            let id = args["id"].as_i64().unwrap_or(-1);
            if a.recall.cancel_reminder(id) {
                reminders_changed(app);
                ok("cancelled".into(), "Reminder canceled".into())
            } else {
                fail("no pending reminder with that id")
            }
        }
        "stop_alarm" => match args["snooze_minutes"].as_i64().filter(|m| *m > 0) {
            Some(m) => match crate::alarm::snooze(app, m) {
                Some((_, due)) => ok(format!("snoozed until {}", recall::fmt(&due)), format!("Snoozed until {}", crate::formats::time(due.time()))),
                None => fail("nothing has gone off in the last 15 minutes"),
            },
            None => match crate::alarm::dismiss() {
                Some(al) => ok("dismissed".into(), if al.alarm { "Alarm off".into() } else { "Dismissed".into() }),
                None => fail("nothing has gone off in the last 15 minutes"),
            },
        },
        n if crate::notes::is_tool(n) => crate::notes::run(app, &a.recall, n, args),
        // The Assistant page refreshes its memory list on this event instead of polling.
        "remember" => match a.recall.remember(args["fact"].as_str().unwrap_or_default()) {
            Some(id) => {
                let _ = app.emit_to("main", "vellum://memory", crate::curator::MemoryEventPayload { changes: vec![], on_card: true });
                ok(format!("saved as [{id}]"), "Saved to memory".into())
            }
            None => fail("fact was empty or memory is full"),
        },
        "forget" => {
            if a.recall.forget(args["id"].as_i64().unwrap_or(-1)) {
                let _ = app.emit_to("main", "vellum://memory", crate::curator::MemoryEventPayload { changes: vec![], on_card: true });
                ok("forgotten".into(), "Removed from memory".into())
            } else {
                fail("no fact with that id")
            }
        }
        "web_search" => {
            let q = args["query"].as_str().unwrap_or_default();
            match or::web_answer(key, &s.ask_model, q, s.zero_data_retention).await {
                Ok((text, found)) => {
                    let n = found.len();
                    for (url, title) in found {
                        if !sources.iter().any(|x| x.url == url) {
                            sources.push(Source { url, title });
                        }
                    }
                    let _ = app;
                    ok(text, format!("Searched web · {n} {}", if n == 1 { "source" } else { "sources" }))
                }
                Err(e) => fail(&format!("search failed: {e}")),
            }
        }
        "research" => start_research(app, _state, key, s, args),
        "cancel_research" => match crate::research::cancel() {
            Some(q) => ok(format!("stopped the research on \"{q}\"; nothing was saved"), "Research stopped".into()),
            None => fail("no research is running"),
        },
        "look_at_screen" if crate::screen::is_blocked(&a.process.lock()) => {
            fail("the window in front is a password manager, which Vellum never captures")
        }
        "look_at_screen" => {
            let hwnd = *a.hwnd.lock();
            match tokio::task::spawn_blocking(move || context::screenshot_window(hwnd, 1600)).await.ok().flatten() {
                Some(png) => {
                    *screenshot = Some(png);
                    ok("screenshot attached in the next message".into(), "Checked screen".into())
                }
                None => fail("could not capture the window"),
            }
        }
        "start_coding_task" => crate::agents::run(args, &s.coding_agent, &s.coding_open_in).await,
        n if crate::calendar::is_calendar(n) => crate::calendar::run(app, s, n, args).await,
        n if crate::mail::is_mail(n) => crate::mail::run(app, s, n, args).await,
        "windows_setting" => crate::winsettings::run(args).await,
        "operate_app" => {
            let user_hwnd = *a.hwnd.lock();
            let live = move || get().cancel.load(Ordering::Acquire) == my;
            let (app2, id) = (app.clone(), call_id.to_string());
            let progress = move |label: String| emit(&app2, Event::Tool { id: id.clone(), label, state: "running" });
            let (app3, id3) = (app.clone(), call_id.to_string());
            let status = move |st: crate::operate::Status| {
                emit(&app3, Event::Operate { id: id3.clone(), app: st.app, step: st.step as u32, max: crate::operate::MAX_STEPS as u32, act: st.act, label: st.label, state: st.state });
            };
            let cx = crate::operate::Ctx { app, key, model: &s.ask_model, zdr: s.zero_data_retention, progress: &progress, status: &status, live: &live };
            crate::operate::run(&cx, args, user_hwnd).await
        }
        n if crate::mcp::is_mcp(n) => crate::mcp::call(n, args).await,
        _ => tools::run(name, args).await,
    }
}

fn human_span(secs: i64) -> String {
    match secs {
        s if s < 60 => format!("{s} s"),
        s if s % 60 == 0 && s < 3600 => format!("{} min", s / 60),
        s if s < 3600 => format!("{} min {} s", s / 60, s % 60),
        s => format!("{} h {} min", s / 3600, (s % 3600) / 60),
    }
}

/// Fires reminders, alarms and timers: sleeps until the next one is due (or the list changes),
/// then shows it in the overlay and says it (or rings, for an alarm). Each occurrence goes off
/// once; one slept through (PC asleep or off) still goes off when it is under ten minutes late,
/// and is marked missed otherwise.
pub async fn run_reminders(app: AppHandle, state: Arc<AppState>) {
    let a = get();
    loop {
        let now = chrono::Local::now();
        let naive = now.naive_local();
        if !a.recall.due(&naive).is_empty() {
            let fired = a.recall.take_due(&naive, |due| crate::schedule::late_by(&chrono::Local, *due, &now) > crate::schedule::LATE_GRACE);
            let _ = app.emit_to("main", "vellum://reminders", ());
            for r in fired {
                fire(&app, &state, &r).await;
            }
        }
        let wait = a
            .recall
            .pending()
            .first()
            .and_then(|r| recall::parse(&r.due))
            .map(|due| (due - chrono::Local::now().naive_local()).to_std().unwrap_or(Duration::ZERO))
            .unwrap_or(Duration::from_secs(3600))
            // Re-check at least every minute: the PC may have slept through the due time.
            .min(Duration::from_secs(60));
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = a.reminders_changed.notified() => {}
        }
    }
}

async fn fire(app: &AppHandle, state: &Arc<AppState>, r: &recall::Reminder) {
    let s = state.settings();
    let alarm = r.kind == "alarm" && !r.timer;
    let spoken = match (r.timer, r.text.is_empty()) {
        (true, true) => "Your timer is done.".to_string(),
        (true, false) => format!("Your {} timer is done.", r.text),
        (false, _) => format!("Reminder: {}", r.text),
    };
    // An alarm rings instead of speaking; its card shows what it is for.
    let shown = match (alarm, r.text.trim().is_empty()) {
        (true, true) => "Alarm".to_string(),
        (true, false) => r.text.trim().to_string(),
        (false, _) => spoken.clone(),
    };
    log::info!("{} {} fired", if alarm { "alarm" } else { "reminder" }, r.id);
    if !alarm {
        // Waits for the chime's output to open, so the card lands with it.
        crate::sounds::play_synced(crate::sounds::Cue::Start).await;
    }
    crate::pipeline::position_overlay_for_assistant(app, &s, context::foreground().hwnd);
    emit_overlay(app, OverlayState { phase: "answer", mode: "ask", ..Default::default() });
    emit(app, Event::Start { turn: 0, question: String::new(), new_thread: true, app: String::new(), reminder: true });
    emit(app, Event::Delta { text: shown.clone() });
    emit(app, Event::Done { ms: 0 });
    crate::alarm::raise(app, r, s.alarm_volume);
    *state.overlay_result.lock() = Some((shown, AppContext::default()));
    if s.assistant_speak && !alarm {
        tokio::time::sleep(Duration::from_millis(350)).await;
        let app2 = app.clone();
        let u = Utterance::start(voice(&s), s.assistant_duck, move |on| emit(&app2, Event::Speaking { on }));
        u.say(spoken);
        u.finish().await;
    }
}

/// Show and say a line on the answer card the way a reminder fires, for alerts raised elsewhere
/// (calendar.rs: an event on this PC is about to start). The same steps as `fire`, kept separate so
/// the reminders code stays its own.
pub(crate) async fn announce(app: &AppHandle, state: &Arc<AppState>, spoken: String) {
    let s = state.settings();
    crate::sounds::play_synced(crate::sounds::Cue::Start).await;
    crate::pipeline::position_overlay_for_assistant(app, &s, context::foreground().hwnd);
    emit_overlay(app, OverlayState { phase: "answer", mode: "ask", ..Default::default() });
    emit(app, Event::Start { turn: 0, question: String::new(), new_thread: true, app: String::new(), reminder: true });
    emit(app, Event::Delta { text: spoken.clone() });
    emit(app, Event::Done { ms: 0 });
    *state.overlay_result.lock() = Some((spoken.clone(), AppContext::default()));
    if s.assistant_speak {
        tokio::time::sleep(Duration::from_millis(350)).await;
        let app2 = app.clone();
        let u = Utterance::start(voice(&s), s.assistant_duck, move |on| emit(&app2, Event::Speaking { on }));
        u.say(spoken);
        u.finish().await;
    }
}

/// The research tool: claim the one research slot, run the pipeline in the background
/// (research.rs) and answer at once, so the voice turn isn't held while it works.
fn start_research(app: &AppHandle, state: &Arc<AppState>, key: &str, s: &Settings, args: &Value) -> tools::ToolOutput {
    use crate::research::{self, Depth, Failure};
    let out = |content: String, summary: String, ok: bool| tools::ToolOutput { content, summary, ok };
    let question = args["question"].as_str().map(str::trim).unwrap_or_default().to_string();
    if question.is_empty() {
        return out("question is empty: ask the user what to research".into(), String::new(), false);
    }
    let depth = Depth::parse(args["depth"].as_str().unwrap_or_default());
    let ticket = match research::begin(&question) {
        Ok(t) => t,
        Err((q, secs)) => {
            return out(
                format!("busy: already researching \"{q}\" (started {secs} s ago); one runs at a time. Tell the user it's still working on that, and that saying \"stop the research\" frees it for this one."),
                "Already researching".into(),
                true,
            )
        }
    };
    // Progress shows on the card this turn opened, for as long as that card stays up.
    let turn = get().turn_no.load(Ordering::Acquire);
    let closed = CARDS_CLOSED.load(Ordering::Acquire);
    let on_card = move || get().turn_no.load(Ordering::Acquire) == turn && CARDS_CLOSED.load(Ordering::Acquire) == closed;
    let row = format!("research-{turn}");
    let (app, state, key, model, zdr, q) = (app.clone(), state.clone(), key.to_string(), s.ask_model.clone(), s.zero_data_retention, question.clone());
    // An update waits until the report is saved.
    let working = crate::pipeline::Working::begin();
    tokio::spawn(async move {
        let _working = working;
        let progress = {
            let (app, row) = (app.clone(), row.clone());
            move |label: &str| {
                if on_card() {
                    emit(&app, Event::Tool { id: row.clone(), label: label.to_string(), state: "running" });
                }
            }
        };
        let result = research::run(&key, &model, zdr, &q, depth, &ticket.cancel, &progress).await;
        let last_row = |label: &str, state: &'static str| {
            if on_card() {
                emit(&app, Event::Tool { id: row.clone(), label: label.to_string(), state });
            }
        };
        match result {
            Ok(r) => {
                let id = get().recall.add_note(&r.title, &r.body, "research", &r.sources_json());
                let _ = app.emit_to("main", "vellum://notes", id);
                log::info!("research saved as note {id}: {} sources, ${:.4}, {} ms", r.sources.len(), r.cost, r.ms);
                last_row("Report saved to Notes", "ok");
                drop(ticket);
                research_ready(&app, &state, &q, Ok((id, r.title, r.summary))).await;
            }
            Err(Failure::Cancelled) => {
                log::info!("research cancelled");
                last_row("Research stopped", "failed");
            }
            Err(Failure::Failed(e)) => {
                log::warn!("research failed: {e}");
                last_row("Research failed", "failed");
                drop(ticket);
                research_ready(&app, &state, &q, Err(e)).await;
            }
        }
    });
    out(
        format!(
            "started: researching \"{question}\" in the background ({} depth, {}). Vellum will say a short summary and save the full report in Notes when it's done. \
             Tell the user in one short sentence that you're researching it and will tell them in {}; don't answer the question yourself.",
            depth.name(),
            depth.eta(),
            depth.eta()
        ),
        format!("Researching · {}", depth.eta()),
        true,
    )
}

/// A research finished: show the summary on the answer card with an "Open report" button and say
/// it (or say why it failed). Waits while a dictation, question or alarm has the overlay, so it
/// never cuts one off. A follow-up within the minute can ask about the report.
async fn research_ready(app: &AppHandle, state: &Arc<AppState>, question: &str, outcome: Result<(i64, String, String), String>) {
    let t0 = Instant::now();
    while (crate::hotkey::is_busy() || crate::hotkey::alert_shown()) && t0.elapsed() < Duration::from_secs(180) {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let a = get();
    let s = state.settings();
    let text = match &outcome {
        Ok((_, _, summary)) if !summary.is_empty() => summary.clone(),
        Ok((_, title, _)) => format!("Research on {title} is complete. The report is saved in Notes."),
        Err(e) => format!("Could not finish researching \"{question}\": {e}."),
    };
    // The conversation still on screen gets the result as its next turn; otherwise a fresh card.
    let open = {
        let c = a.convo.lock();
        !c.messages.is_empty() && c.last.is_some_and(|t| t.elapsed() < THREAD_WINDOW)
    };
    crate::sounds::play_synced(crate::sounds::Cue::Start).await;
    if !open {
        crate::pipeline::position_overlay_for_assistant(app, &s, context::foreground().hwnd);
    }
    emit_overlay(app, OverlayState { phase: "answer", mode: "ask", ..Default::default() });
    emit(app, Event::Start { turn: 0, question: String::new(), new_thread: !open, app: String::new(), reminder: true });
    emit(app, Event::Heading { title: if outcome.is_ok() { "Research ready".into() } else { "Research".into() } });
    emit(app, Event::Delta { text: text.clone() });
    if let Ok((id, ..)) = &outcome {
        emit(app, Event::Action { action: format!("openNote:{id}"), label: "Open report".into() });
    }
    emit(app, Event::Done { ms: 0 });
    *state.overlay_result.lock() = Some((text.clone(), AppContext::default()));
    if let Ok((id, title, _)) = &outcome {
        let mut c = a.convo.lock();
        if c.messages.is_empty() {
            c.messages.push(json!({ "role": "system", "content": "" }));
        }
        c.messages.push(json!({ "role": "assistant", "content": format!("{text} (Full report with sources: note {id}, \"{title}\".)") }));
        c.last = Some(Instant::now());
    }
    if s.assistant_speak {
        tokio::time::sleep(Duration::from_millis(350)).await;
        let app2 = app.clone();
        let u = Utterance::start(voice(&s), s.assistant_duck, move |on| emit(&app2, Event::Speaking { on }));
        u.say(text);
        u.finish().await;
    }
    // The minute for a follow-up starts when it stops talking.
    if outcome.is_ok() {
        a.convo.lock().last = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The routing guidance names tools by name: each must be a tool that exists, the direct
    /// ones come before app control, and app control is told to open the app itself.
    #[test]
    fn the_routing_guidance_names_only_tools_that_exist() {
        let mut all = tools::schemas();
        all.push(crate::winsettings::schema());
        all.push(crate::operate::schema());
        let names: Vec<&str> = all.iter().filter_map(|t| t["function"]["name"].as_str()).collect();
        let prompt = routing_prompt();
        for tool in ["volume", "media", "window", "open_app", "open_target", "open_settings", "windows_setting", "type_text", "clipboard", "operate_app"] {
            assert!(names.contains(&tool), "{tool} is not a tool: {names:?}");
            assert!(prompt.contains(tool), "{tool} is not in the guidance");
        }
        assert!(prompt.find("windows_setting").unwrap() < prompt.find("Use operate_app only").unwrap());
        assert!(prompt.contains("operate_app opens the app itself"));
        assert!(prompt.contains("one operate_app call"));
    }

    #[test]
    fn the_card_is_told_which_step_app_control_is_on() {
        let e = Event::Operate { id: "c1".into(), app: "Notepad".into(), step: 3, max: crate::operate::MAX_STEPS as u32, act: "type", label: "Typing in “Text editor”".into(), state: "acting" };
        assert_eq!(
            serde_json::to_value(e).unwrap(),
            json!({ "kind": "operate", "id": "c1", "app": "Notepad", "step": 3, "max": 22, "act": "type", "label": "Typing in “Text editor”", "state": "acting" })
        );
    }

    #[test]
    fn a_turn_owns_the_card_until_a_newer_turn_or_a_close() {
        // Nothing since it began (stopped by Esc or the card's Stop, or not): it still ends the card.
        assert!(owns_card(7, 7, 2, 2));
        // A follow-up started: the stopped turn neither reports nor saves.
        assert!(!owns_card(7, 8, 2, 2));
        // The card was closed (Dismiss, Snooze): the conversation it ended stays ended.
        assert!(!owns_card(7, 7, 2, 3));
        assert!(!owns_card(7, 8, 2, 3));
    }

    #[test]
    fn trim_keeps_system_and_starts_at_a_user_turn() {
        let mut m = vec![json!({"role":"system","content":"s"})];
        for i in 0..20 {
            m.push(json!({"role":"user","content":format!("q{i}")}));
            m.push(json!({"role":"assistant","content":"", "tool_calls":[]}));
            m.push(json!({"role":"tool","content":"r"}));
        }
        let t = trim(m);
        assert_eq!(t[0]["role"], "system");
        assert_eq!(t[1]["role"], "user");
        assert!(t.len() <= KEEP_MESSAGES + 1);
        assert_eq!(t.last().unwrap()["role"], "tool");
    }

    #[test]
    fn confirm_key_ignores_order_and_the_flag() {
        let a = confirm_key("power", &json!({ "action": "restart", "confirmed": false, "x": { "b": 1, "a": 2 } }));
        let b = confirm_key("power", &json!({ "x": { "a": 2, "b": 1 }, "confirmed": true, "action": "restart" }));
        assert_eq!(a, b);
        assert_ne!(a, confirm_key("power", &json!({ "action": "shutdown" })));
    }

    #[test]
    fn spans_read_naturally() {
        assert_eq!(human_span(600), "10 min");
        assert_eq!(human_span(90), "1 min 30 s");
        assert_eq!(human_span(5400), "1 h 30 min");
    }

    #[test]
    fn every_tool_has_a_label() {
        let mut s = Settings::default();
        s.ask_web_search = true;
        for t in tool_schemas(&s) {
            let name = t["function"]["name"].as_str().unwrap();
            assert!(!running_label(name, &json!({})).starts_with(name), "{name} has no label");
        }
    }
}
