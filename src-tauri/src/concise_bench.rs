//! How much does each style setting shorten a long dictation, and what does it lose? Made-up
//! dictations of 150 to 400 words with real redundancy (restated points, recaps, wind-up phrases)
//! go through `pipeline::clean_with_reply` with each cleanup model and each style, and a judge
//! model marks which of each dictation's points survived. It spends OpenRouter credit (about
//! $0.30 a full run), so it is ignored by default:
//!
//!   cargo test --lib concise_bench -- --ignored --nocapture
//!
//! Nothing here reads the user's settings or history: the settings are the defaults with the style
//! under test, and the dictations are the ones below. Results go to
//! docs/research/model-test/<BENCH_OUT or concise>.json. Environment:
//!   BENCH_CLEANUP   comma-separated models, instead of `MODELS`
//!   BENCH_STYLES    comma-separated style ids (see `styles`), instead of all
//!   BENCH_SAMPLES   comma-separated dictation ids, instead of all
//!   BENCH_JUDGE=0   skip the judge (facts are still checked by keyword)
//!   BENCH_MAX_USD   stop before spending more than this (default 0.80)

use crate::context::AppContext;
use crate::openrouter::{self as or, ChatMessage, ChatOptions};
use crate::settings::{CleanupLevel, CleanupSettings, RedundancyMode, Settings, Tone};
use crate::{cleanup, pipeline, secrets};
use serde_json::{json, Value};
use std::time::Duration;

const MODELS: &[&str] = &[
    "deepseek/deepseek-v4.1-flash",
    "google/gemini-3.1-flash-lite",
    "anthropic/claude-haiku-5.5",
    "openai/gpt-5.4-nano",
    "qwen/qwen3.8-flash",
    "mistralai/mistral-small-2603",
];
/// Marks which points a cleaned text still makes. Stronger than the models under test.
const JUDGE: &str = "google/gemini-3.8-flash";

struct Long {
    id: &'static str,
    app: &'static str,
    /// As a speech model writes it: punctuated, with the fillers and repeats left in.
    raw: &'static str,
    /// Names, numbers and days that must survive: each entry is alternatives split by `|`,
    /// matched in lower case with digit-group commas removed.
    facts: &'static [&'static str],
    /// What the dictation says, one statement a point, for the judge.
    points: &'static [&'static str],
    /// Whether the dictation repeats itself. The dense one is the over-cutting control: a good
    /// Concise pass leaves it almost as long as it was.
    redundant: bool,
}

const LONG: &[Long] = &[
    Long {
        id: "dev-prompt",
        app: "Claude",
        redundant: true,
        raw: "Okay so I want you to look at the settings page, um, specifically the settings page for the audio devices, because right now when you open the audio settings the microphone list takes like three seconds to load. So the microphone list is really slow, it takes about three seconds, and I think, I think the problem is that we're enumerating the devices every single time the page opens instead of caching them. So what I want is, I want you to cache the device list, uh, cache it on the Rust side, and then only refresh it when Windows tells us a device was added or removed. So basically don't enumerate on every open, cache it and refresh on the device change event. Um, also while you're in there, the dropdown should show the default device first, the Windows default should be at the top of the list. And, uh, make sure you don't break the fallback, you know, the fallback where if the selected microphone is unplugged we switch back to the default. That fallback has to keep working, so please don't break it. And write a test for the cache, at least one test that checks the list is only enumerated once across two opens. So to sum up, cache the device list, refresh only on device change, put the Windows default first, keep the unplugged fallback working, and add a test. Oh and don't touch the overlay code, the overlay is out of scope for this, so leave the overlay alone.",
        facts: &["three seconds|3 seconds", "cache|caching", "rust", "added or removed|device change|device-change|plugged", "default", "unplugged", "test", "overlay"],
        points: &[
            "The microphone list in the audio settings takes about three seconds to load.",
            "The suspected cause is that the devices are enumerated every time the page opens instead of being cached.",
            "Cache the device list on the Rust side.",
            "Refresh the cache only when Windows reports that a device was added or removed.",
            "The dropdown should show the Windows default device first.",
            "The fallback must keep working: if the selected microphone is unplugged, switch back to the default.",
            "Add a test that checks the list is enumerated only once across two opens.",
            "Do not touch the overlay code; it is out of scope.",
        ],
    },
    Long {
        id: "venue-email",
        app: "Outlook",
        redundant: true,
        raw: "Hi Dana, um, I wanted to follow up about the venue for the team offsite. So the offsite is on March fourteenth, and we're expecting forty people, so we need a room that fits forty people comfortably. I looked at the two options you sent, and honestly I think the Harbor Room is the better one, the Harbor Room is better than the loft, mainly because it has the outdoor space and the loft doesn't have any outdoor space at all. So my vote is the Harbor Room. Uh, the thing is, our budget is six thousand five hundred dollars for the whole day, that's everything, the room and the food, so six and a half thousand all in, and the quote they sent was seven thousand two hundred, which is over. So can you ask them if they can come down, you know, ask if they can bring it down to fit the budget, maybe by dropping the afternoon coffee service, because we don't really need the afternoon coffee. Also the deposit, they want a deposit of twelve hundred dollars by this Friday, so we need to pay the twelve hundred by Friday or we lose the date, so I'll need you to send me the invoice for that as soon as you can. And one more thing, nine people are vegetarian, so please make sure the lunch has vegetarian options for the nine vegetarians. So yeah, just to recap, Harbor Room, try to get the price down to the budget, send me the deposit invoice before Friday, and vegetarian lunch for nine. Thanks so much, talk soon.",
        facts: &["march 14|march fourteenth|14 march|14th of march", "40|forty", "harbor room", "6500|six thousand five hundred|6.5", "7200|seven thousand two hundred", "coffee", "1200|twelve hundred", "friday", "9 |nine", "vegetarian", "invoice"],
        points: &[
            "The offsite is on March 14 and forty people are expected.",
            "The speaker prefers the Harbor Room over the loft because it has outdoor space.",
            "The budget is $6,500 for the whole day, room and food included.",
            "The venue's quote was $7,200, which is over the budget.",
            "Dana should ask the venue to lower the price, perhaps by dropping the afternoon coffee service.",
            "A deposit of $1,200 is due by Friday, or the date is lost.",
            "Dana should send the invoice for the deposit as soon as possible.",
            "Nine people are vegetarian, so the lunch needs vegetarian options.",
        ],
    },
    Long {
        id: "release-update",
        app: "Slack",
        redundant: true,
        raw: "Hey team, quick update on the two point four release. So, um, the release is slipping, it was supposed to go out Tuesday and it's now going out Thursday. So Thursday instead of Tuesday. The reason is the signing certificate, the new signing certificate didn't arrive until this morning, so we couldn't sign the installer, and without the certificate we obviously can't ship, so that's what pushed it. On the QA side, QA found three bugs yesterday. Two of them are already fixed, so two out of the three are fixed, and the last one is the tray icon bug where the icon disappears after sleep, and I'm working on that one today, I should have that fixed today. Uh, Priya, I need you to review pull request four eighty two, that's the one with the installer changes, four eighty two, it's blocking the build so if you could look at it before lunch that would be great, before lunch ideally. And everybody else, please don't merge anything into main until Thursday, so main is frozen until the release is out, no merges to main. That's it, I'll post again tomorrow morning with where we are.",
        facts: &["2.4|two point four", "thursday", "tuesday", "certificate", "three|3", "two|2", "tray icon", "sleep", "priya", "482|four eighty two|four eighty-two", "lunch", "main", "tomorrow"],
        points: &[
            "The 2.4 release is slipping from Tuesday to Thursday.",
            "The cause is that the new signing certificate only arrived this morning, so the installer could not be signed.",
            "QA found three bugs and two of them are fixed.",
            "The remaining bug is the tray icon disappearing after sleep, and the speaker expects to fix it today.",
            "Priya is asked to review pull request 482, the installer changes, before lunch because it blocks the build.",
            "Nobody should merge into main until Thursday, when the release is out.",
            "The speaker will post another update tomorrow morning.",
        ],
    },
    Long {
        id: "pricing-notes",
        app: "Notion",
        redundant: true,
        raw: "Okay, so, thinking out loud about the pricing page. Um, right now we have three plans, the free plan, the pro plan at twelve dollars a month, and the team plan at thirty dollars a seat. And the problem, the main problem I keep coming back to, is that nobody understands the difference between pro and team. Like, people just don't get what's different between pro and team, we've had, I think, eleven support tickets about it this month alone, eleven tickets just asking what the difference is. So the page isn't explaining it. The page is not doing its job of explaining the difference. I think part of it is the comparison table, the table has like twenty rows and most of the rows are the same for both plans, so you can't see what's actually different because it's buried in twenty rows of mostly identical stuff. So, idea one, cut the table down to only the rows that differ, which I think is five rows, just show the five that are different. Idea two, and I like this one more, put a single sentence under each plan name that says who it's for, like pro is for one person and team is for groups that share a dictionary. That's really the difference, team shares a dictionary and has admin controls, and pro doesn't, that's the whole difference really. Uh, I also wonder if we should just rename team to something clearer, but I'm not sure about that, I don't want to rename things right before the launch, so let's leave the names alone for now, no renaming before launch. The launch is on the ninth, so whatever we do has to be done by the ninth, which means I need the new copy by Wednesday at the latest. So, next steps, I'll draft the one-line descriptions today, and I'll ask Marco to trim the table to the five rows, and we need it all done by Wednesday so it's ready for the launch on the ninth.",
        facts: &["12|twelve", "30|thirty", "eleven|11", "twenty|20", "five|5", "dictionary", "admin", "renam", "ninth|9th", "wednesday", "marco"],
        points: &[
            "There are three plans: free, pro at $12 a month and team at $30 a seat.",
            "The main problem is that people do not understand the difference between pro and team.",
            "There were eleven support tickets about that difference this month.",
            "The comparison table has about twenty rows, most of them the same for both plans, which buries the differences.",
            "Idea one: cut the table down to the five rows that differ.",
            "Idea two, which the speaker prefers: one sentence under each plan name saying who it is for.",
            "The real difference is that team shares a dictionary and has admin controls, and pro does not.",
            "The plans should not be renamed before the launch.",
            "The launch is on the ninth, and the new copy is needed by Wednesday.",
            "Next steps: the speaker drafts the one-line descriptions today and asks Marco to trim the table.",
        ],
    },
    Long {
        id: "refund-reply",
        app: "Outlook",
        redundant: true,
        raw: "Hi Jordan, thanks for getting in touch, and I'm really sorry about the trouble with your order. So I looked into it, I looked up order A seven seven three one, and you're right, you were charged twice. It looks like you were charged two times for the same order, the forty nine dollars went through twice on the third of May. So that's our mistake, that's on us, and I've already refunded the second charge. The refund is forty nine dollars and it should show up in your account in five to seven business days, so give it about a week, five to seven business days, depending on your bank. Um, you don't need to do anything, there's nothing you need to do on your end, the refund is automatic. I also wanted to let you know that your subscription itself is fine, the subscription is still active and it renews on the third of June as normal, so nothing changes there. And as an apology I've added one free month to your account, so your next renewal after June is free, that's one month on us. If the refund hasn't shown up after seven business days, just reply to this email and I'll chase it with the payments team. Again, really sorry about the mix-up, and thanks for your patience.",
        facts: &["7731|seven seven three one", "49|forty nine|forty-nine", "may", "5 to 7|five to seven|5-7", "business days", "june", "free month|month free|one month", "payments team"],
        points: &[
            "Order A7731 was charged twice: $49 went through twice on May 3.",
            "The double charge was the company's mistake.",
            "The second charge of $49 has already been refunded.",
            "The refund should appear in five to seven business days, depending on the bank.",
            "The customer does not need to do anything; the refund is automatic.",
            "The subscription is still active and renews on June 3 as normal.",
            "One free month has been added to the account as an apology.",
            "If the refund has not appeared after seven business days, the customer should reply and the sender will follow up with the payments team.",
        ],
    },
    Long {
        id: "kitchen-quotes",
        app: "WhatsApp",
        redundant: true,
        raw: "Okay so I talked to both contractors today about the kitchen, and I want to get this down while I remember it. So, um, the first one, Bergman, quoted eighteen thousand four hundred, and the second one, the guy from Northside, quoted twenty one thousand. So Bergman is the cheaper one, he's about two and a half thousand cheaper, eighteen four versus twenty one. But, and this is the thing, Bergman can't start until April sixth, he's booked up until then, whereas Northside could start in two weeks. So it's kind of a trade-off, right, it's cheaper but later, or more expensive but sooner. Cheaper and later with Bergman, pricier and sooner with Northside. Uh, I asked both of them about the cabinets, because you know we want to keep the existing cabinets and just repaint them, and Bergman said that's fine, he's happy to repaint the cabinets, but Northside really pushed for replacing them, he kept saying we should replace them, which would add another four thousand on top. And I don't want to replace them, I mean we agreed we'd keep the cabinets, so that's a point for Bergman. The other thing is the timeline, Bergman said three weeks start to finish, three weeks total, and Northside said four to five weeks. So Bergman is actually faster once he starts, even though he starts later. So honestly, I think I'm leaning Bergman. I'm leaning towards Bergman, because he's cheaper, he's fine with repainting the cabinets, and it's only three weeks of mess instead of five. The only downside is waiting until April, and I think we can live with waiting until April, your parents aren't coming until June anyway, so there's plenty of time before your parents visit in June. Um, he does need a deposit, ten percent up front, so that'd be eighteen hundred and forty dollars, and he wants an answer by Monday. So can you look at the two quotes tonight, I'll forward both quotes to you, and tell me what you think, because we need to give him an answer by Monday. Let me know.",
        facts: &["18400|eighteen thousand four hundred|18.4", "21000|twenty one thousand|twenty-one thousand", "april 6|april sixth|6 april|6th of april", "two weeks|2 weeks", "repaint", "4000|four thousand", "three weeks|3 weeks", "four to five|4 to 5|4-5", "june", "10%|ten percent|10 percent", "1840|eighteen hundred and forty", "monday", "tonight"],
        points: &[
            "Bergman quoted $18,400 and the contractor from Northside quoted $21,000.",
            "Bergman cannot start until April 6, while Northside could start in two weeks.",
            "Bergman is happy to repaint the existing cabinets.",
            "Northside pushed to replace the cabinets, which would add $4,000.",
            "Bergman said the job takes three weeks in total; Northside said four to five weeks.",
            "The speaker is leaning towards Bergman.",
            "Waiting until April is acceptable because the partner's parents are not visiting until June.",
            "Bergman needs a ten percent deposit up front, which is $1,840.",
            "Bergman wants an answer by Monday.",
            "The speaker will forward both quotes and asks the partner to look at them tonight and say what they think.",
        ],
    },
    Long {
        id: "deploy-steps",
        app: "Notion",
        redundant: false,
        raw: "Here are the steps for the Friday deploy. First, merge the release branch into main at nine AM. Second, run the database migration, it takes about twelve minutes, and the site stays up while it runs. Third, deploy the API servers one region at a time, starting with Frankfurt, then Virginia, then Singapore, and wait five minutes between regions to watch the error rate. If the error rate goes above two percent in any region, stop and roll back that region only. Fourth, once all three regions are healthy, switch the feature flag called new checkout to ten percent of users. Leave it at ten percent over the weekend. On Monday, if conversion hasn't dropped, Lena will raise it to fifty percent, and Omar will post the results in the release channel. The on-call engineer on Friday is Tobias, and his backup is Ines. Keep the old checkout code in place until the flag has been at one hundred percent for a full week.",
        facts: &["9|nine", "twelve|12", "frankfurt", "virginia", "singapore", "five minutes|5 minutes", "2%|two percent|2 percent", "10%|ten percent|10 percent", "50%|fifty percent|50 percent", "lena", "omar", "tobias", "ines", "100%|one hundred percent|100 percent", "week"],
        points: &[
            "On Friday, merge the release branch into main at 9 AM.",
            "Run the database migration, which takes about twelve minutes while the site stays up.",
            "Deploy the API servers one region at a time: Frankfurt, then Virginia, then Singapore.",
            "Wait five minutes between regions to watch the error rate.",
            "If the error rate goes above two percent in a region, stop and roll back only that region.",
            "Once all three regions are healthy, set the new checkout feature flag to ten percent of users and leave it there over the weekend.",
            "On Monday, if conversion has not dropped, Lena raises it to fifty percent.",
            "Omar posts the results in the release channel.",
            "The on-call engineer on Friday is Tobias and his backup is Ines.",
            "Keep the old checkout code until the flag has been at one hundred percent for a full week.",
        ],
    },
];

/// The style settings under test, by id: the Repetition and Tone rows of Styles at the two levels
/// that run a model.
fn styles() -> Vec<(&'static str, CleanupSettings)> {
    let s = |level, redundancy, tone| CleanupSettings { level, redundancy, tone, ..CleanupSettings::default() };
    vec![
        ("standard-stutters", s(CleanupLevel::Standard, RedundancyMode::Repeats, Tone::Natural)),
        ("standard-restated", s(CleanupLevel::Standard, RedundancyMode::Concise, Tone::Natural)),
        ("standard-restated-concise", s(CleanupLevel::Standard, RedundancyMode::Concise, Tone::Concise)),
        ("polished-restated", s(CleanupLevel::Polished, RedundancyMode::Concise, Tone::Natural)),
        ("polished-restated-concise", s(CleanupLevel::Polished, RedundancyMode::Concise, Tone::Concise)),
    ]
}

fn list(var: &str) -> Option<Vec<String>> {
    std::env::var(var).ok().filter(|v| !v.trim().is_empty()).map(|v| v.split(',').map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).collect())
}

fn words(t: &str) -> usize {
    t.split_whitespace().count()
}

/// Lower case, with "6,500" as "6500" and an en dash as a hyphen, for matching `facts`.
fn fold(t: &str) -> String {
    let chars: Vec<char> = t.to_lowercase().replace('–', "-").chars().collect();
    (0..chars.len())
        .filter(|&i| !(chars[i] == ',' && i > 0 && chars[i - 1].is_ascii_digit() && chars.get(i + 1).is_some_and(char::is_ascii_digit)))
        .map(|i| chars[i])
        .collect()
}

fn facts_kept(out: &str, facts: &[&str]) -> Vec<bool> {
    let out = format!("{} ", fold(out));
    facts.iter().map(|f| f.split('|').any(|alt| out.contains(alt))).collect()
}

/// Which points the text still makes, from the judge: one answer a point, or none when the judge
/// failed or answered in another shape. Also what the call cost.
async fn judge(key: &str, text: &str, points: &[&str]) -> (Option<Vec<bool>>, f64) {
    let system = "You check a rewritten text against a list of points. For each numbered point decide whether the text still makes it. A point is kept (1) when the text states it or makes it plain; the wording may differ and digits may replace number words. A point is lost (0) when the text leaves it out, leaves out part of it that matters, or changes a name, number, day or condition in it. Reply with only a JSON array of 0 and 1, one per point, in order.";
    let numbered: Vec<String> = points.iter().enumerate().map(|(i, p)| format!("{}. {p}", i + 1)).collect();
    let user = format!("TEXT:\n{text}\n\nPOINTS:\n{}", numbered.join("\n"));
    let opts = ChatOptions { max_tokens: 400, web_search: false, zdr: false, timeout: Duration::from_secs(40) };
    match or::chat_priced(key, JUDGE, &[ChatMessage::system(system), ChatMessage::user(user)], &opts).await {
        Ok((reply, _, cost)) => {
            let marks: Vec<bool> = reply
                .rfind(']')
                .and_then(|end| reply[..end].rfind('[').map(|start| &reply[start + 1..end]))
                .map(|inner| inner.chars().filter(|c| matches!(c, '0' | '1')).map(|c| c == '1').collect())
                .unwrap_or_default();
            ((marks.len() == points.len()).then_some(marks), cost)
        }
        Err(_) => (None, 0.0),
    }
}

/// One dictation through one model in one style, then the judge.
async fn run_one(key: String, model: String, style_id: &'static str, c: CleanupSettings, sample: &'static Long, judged: bool) -> Value {
    let mut s = Settings { cleanup: c.clone(), app_styles: vec![], cleanup_model: model.clone(), ..Settings::default() };
    s.dictionary.clear();
    let ctx = AppContext { app_name: sample.app.into(), ..Default::default() };
    let local = cleanup::local_pass(sample.raw, &c, &s.dictionary, &s.snippets, &s.language);
    let (out, ms, style, cost, reply) = pipeline::clean_with_reply(&s, &key, sample.raw, &ctx).await;
    // What happened to the model's text: kept, the request failed (a timeout or an error), the
    // drift check threw it out, or another guard fell back to the local text.
    let outcome = match &reply {
        None => "failed",
        Some(_) if style.ends_with("(local cleanup)") => "drift",
        Some(_) if out == local => "local",
        Some(_) => "kept",
    };
    let facts = facts_kept(&out, sample.facts);
    let (points, judge_cost) = if judged { judge(&key, &out, sample.points).await } else { (None, 0.0) };
    let (raw_w, local_w, out_w) = (words(sample.raw), words(&local), words(&out));
    json!({
        "sample": sample.id, "redundant": sample.redundant, "style": style_id, "model": model, "outcome": outcome,
        "rawWords": raw_w, "localWords": local_w, "outWords": out_w,
        "cutVsRaw": 1.0 - out_w as f64 / raw_w as f64,
        "cutVsLocal": 1.0 - out_w as f64 / local_w as f64,
        "facts": facts, "factsKept": facts.iter().filter(|k| **k).count(), "factsTotal": facts.len(),
        "points": points, "pointsKept": points.as_ref().map(|p| p.iter().filter(|k| **k).count()), "pointsTotal": sample.points.len(),
        "ms": ms, "cost": cost, "judgeCost": judge_cost, "out": out, "reply": reply,
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn concise_bench() {
    let key = secrets::get_key().expect("OpenRouter key (VELLUM_OPENROUTER_KEY or the credential store)");
    or::load_reasoning_catalog().await;
    crate::vocab::configure(&Settings::default());
    let models = list("BENCH_CLEANUP").unwrap_or_else(|| MODELS.iter().map(|m| m.to_string()).collect());
    let only_styles = list("BENCH_STYLES");
    let only_samples = list("BENCH_SAMPLES");
    let judged = std::env::var("BENCH_JUDGE").map_or(true, |v| v.trim() != "0");
    let cap: f64 = std::env::var("BENCH_MAX_USD").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0.80);
    let styles: Vec<_> = styles().into_iter().filter(|(id, _)| only_styles.as_ref().map_or(true, |o| o.iter().any(|s| s == id))).collect();
    let samples: Vec<&'static Long> = LONG.iter().filter(|l| only_samples.as_ref().map_or(true, |o| o.iter().any(|s| s == l.id))).collect();

    let mut rows: Vec<Value> = vec![];
    let mut spent = 0.0f64;
    'run: for sample in &samples {
        for (style_id, c) in &styles {
            if spent >= cap {
                println!("spend cap: ${spent:.4} of ${cap:.2}; stopping");
                break 'run;
            }
            // Every model at once on the same dictation and style.
            let mut set = tokio::task::JoinSet::new();
            for model in &models {
                set.spawn(run_one(key.clone(), model.clone(), style_id, c.clone(), sample, judged));
            }
            while let Some(row) = set.join_next().await {
                let row = row.expect("bench task");
                spent += row["cost"].as_f64().unwrap_or(0.0) + row["judgeCost"].as_f64().unwrap_or(0.0);
                println!(
                    "{:<15} {:<26} {:<30} {:>3} -> {:>3} words  cut {:>5.1}%  points {}/{}  {:<6} {} ms",
                    row["sample"].as_str().unwrap_or(""),
                    row["style"].as_str().unwrap_or(""),
                    row["model"].as_str().unwrap_or(""),
                    row["localWords"],
                    row["outWords"],
                    row["cutVsLocal"].as_f64().unwrap_or(0.0) * 100.0,
                    row["pointsKept"].as_u64().map_or("-".to_string(), |k| k.to_string()),
                    row["pointsTotal"],
                    row["outcome"].as_str().unwrap_or(""),
                    row["ms"],
                );
                rows.push(row);
            }
        }
    }
    let out = json!({ "ranAt": chrono::Local::now().to_rfc3339(), "models": models, "judge": if judged { JUDGE } else { "" }, "spentUsd": spent, "rows": rows });
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/research/model-test");
    std::fs::create_dir_all(&dir).unwrap();
    let name = std::env::var("BENCH_OUT").unwrap_or_else(|_| "concise".into());
    std::fs::write(dir.join(format!("{name}.json")), serde_json::to_string_pretty(&out).unwrap()).unwrap();
    println!("spent ${spent:.4}; wrote docs/research/model-test/{name}.json");
}

/// The dictations are what the brief asks for: 150 to 400 words each. Free; runs with the suite.
#[test]
fn long_samples_are_long() {
    for l in LONG {
        let n = words(l.raw);
        assert!((150..=400).contains(&n), "{}: {n} words", l.id);
        // Every fact is in the raw text as said, so a cleanup can only lose it.
        let all = facts_kept(l.raw, l.facts);
        assert!(all.iter().all(|k| *k), "{}: a fact is missing from the raw text: {all:?}", l.id);
    }
}
