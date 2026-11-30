//! Automatic memory. After each finished assistant turn, one small background request reads the
//! exchange (and the one before it, if recent) next to what Vellum already remembers, and makes
//! at most one change: add a fact, update one, forget one, or nothing.
//!
//! The curator sees the latest exchange and the previous one (if under 30 minutes old), adds at
//! most one memory and dedupes; memories the user locks are never auto-forgotten.

use crate::openrouter::{self as or, ChatMessage, ChatOptions};
use crate::recall::{Fact, Recall};
use serde_json::Value;
use std::time::Duration;

/// The previous exchange counts as context only when it ended this recently.
pub const PREVIOUS_WITHIN: Duration = Duration::from_secs(30 * 60);
const MAX_FACT_CHARS: usize = 200;
const MAX_EXCHANGE_CHARS: usize = 4000;

#[derive(Debug, Clone, PartialEq)]
pub struct Exchange {
    pub question: String,
    pub answer: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    None,
    Add(String),
    Update(i64, String),
    Forget(i64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Added(i64, String),
    Updated(i64, String),
    Forgot(i64, String),
}

const SYSTEM: &str = "You curate the long-term memory a voice assistant keeps about its user. Read the latest exchange \
(and the one before it, when given) and decide whether anything in it is worth remembering for future conversations.\n\
Remember only durable facts about the user that will still be useful in a month: the people in their life and who they are \
to the user, where they live and work, their projects and goals, routines and schedules, the tools and apps they rely on, \
and standing preferences about how the assistant should answer or act.\n\
Never remember: one-off requests or questions, what the assistant said or looked up, the time, weather or news, anything \
already in memory (even reworded), guesses, passwords, codes, card or account numbers, or health details the user did not \
ask you to keep.\n\
If the exchange corrects a remembered fact, update that fact. If the user asked to forget something that is remembered, \
forget it.\n\
Write a fact in the third person as one short sentence under 25 words, e.g. \"The user's manager is Priya.\"\n\
Reply with JSON only, one of: {\"action\":\"none\"} {\"action\":\"add\",\"fact\":\"...\"} \
{\"action\":\"update\",\"id\":N,\"fact\":\"...\"} {\"action\":\"forget\",\"id\":N}. Most exchanges need {\"action\":\"none\"}.";

fn clip(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() <= MAX_EXCHANGE_CHARS {
        return s.to_string();
    }
    s.chars().take(MAX_EXCHANGE_CHARS).collect::<String>() + "…"
}

pub fn user_message(facts: &[Fact], previous: Option<&Exchange>, latest: &Exchange) -> String {
    let mut m = String::from("Memory:\n");
    if facts.is_empty() {
        m.push_str("(empty)\n");
    }
    for f in facts {
        m.push_str(&format!("[{}] {}{}\n", f.id, f.text, if f.locked { " (locked)" } else { "" }));
    }
    if let Some(p) = previous {
        m.push_str(&format!("\nPrevious exchange:\nUser: {}\nAssistant: {}\n", clip(&p.question), clip(&p.answer)));
    }
    m.push_str(&format!("\nLatest exchange:\nUser: {}\nAssistant: {}\n", clip(&latest.question), clip(&latest.answer)));
    m
}

/// The model's JSON, tolerating code fences or a sentence around it.
pub fn parse(reply: &str) -> Decision {
    let (Some(a), Some(b)) = (reply.find('{'), reply.rfind('}')) else { return Decision::None };
    if b < a {
        return Decision::None;
    }
    let Ok(v) = serde_json::from_str::<Value>(&reply[a..=b]) else { return Decision::None };
    let fact = v["fact"].as_str().map(|s| s.trim().to_string()).unwrap_or_default();
    let id = v["id"].as_i64().or_else(|| v["id"].as_str().and_then(|s| s.trim().parse().ok()));
    match v["action"].as_str().unwrap_or("none") {
        "add" if !fact.is_empty() => Decision::Add(fact),
        "update" if !fact.is_empty() && id.is_some() => Decision::Update(id.unwrap(), fact),
        "forget" if id.is_some() => Decision::Forget(id.unwrap()),
        _ => Decision::None,
    }
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// True when `fact` says nothing a remembered fact doesn't already say.
fn already_known(fact: &str, facts: &[Fact]) -> bool {
    let f = squash(fact);
    f.len() < 6 || facts.iter().any(|k| {
        let k = squash(&k.text);
        k == f || (k.len() >= 12 && f.contains(&k)) || (f.len() >= 12 && k.contains(&f))
    })
}

/// Only forget when the user actually asked to: a model reading a correction as a deletion would
/// lose a fact silently, and a keyword check is cheap insurance against that.
fn asked_to_forget(question: &str) -> bool {
    let q = question.to_lowercase();
    ["forget", "delete", "remove", "don't remember", "do not remember", "no longer", "not anymore", "stop remembering"].iter().any(|k| q.contains(k))
}

/// Check a decision against the rules a model can't be trusted to keep, then apply it.
pub fn apply(recall: &Recall, decision: Decision, latest: &Exchange) -> Option<Change> {
    let facts = recall.facts();
    let ok_text = |t: &str| (3..=MAX_FACT_CHARS).contains(&t.chars().count()) && !t.contains('\n');
    match decision {
        Decision::None => None,
        Decision::Add(t) => {
            if !ok_text(&t) || already_known(&t, &facts) {
                return None;
            }
            recall.learn(&t).map(|id| Change::Added(id, t))
        }
        Decision::Update(id, t) => {
            let f = facts.iter().find(|f| f.id == id)?;
            if f.locked || !ok_text(&t) || squash(&f.text) == squash(&t) {
                return None;
            }
            recall.update_fact(id, &t).then(|| Change::Updated(id, t))
        }
        Decision::Forget(id) => {
            let f = facts.iter().find(|f| f.id == id)?;
            if f.locked || !asked_to_forget(&latest.question) {
                return None;
            }
            recall.forget(id).then(|| Change::Forgot(id, f.text.clone()))
        }
    }
}

/// One curation pass. Network or parse failures just mean nothing is learned this turn.
pub async fn curate(key: &str, model: &str, zdr: bool, recall: &Recall, previous: Option<&Exchange>, latest: &Exchange) -> Option<Change> {
    if latest.question.split_whitespace().count() < 3 {
        return None;
    }
    let user = user_message(&recall.facts(), previous, latest);
    let opts = ChatOptions { max_tokens: 160, web_search: false, zdr, timeout: Duration::from_secs(20) };
    let (reply, ms) = match or::chat(key, model, &[ChatMessage::system(SYSTEM), ChatMessage::user(user)], &opts).await {
        Ok(r) => r,
        Err(e) => {
            log::warn!("memory curator failed: {e}");
            return None;
        }
    };
    let decision = parse(&reply);
    // The log names the kind of change only; what was remembered stays in assistant.db.
    let kind = match &decision {
        Decision::None => "none",
        Decision::Add(_) => "add",
        Decision::Update(..) => "update",
        Decision::Forget(_) => "forget",
    };
    let change = apply(recall, decision, latest);
    log::info!("memory curator: {kind} -> {} ({ms} ms)", if change.is_some() { "applied" } else { "no change" });
    change
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ex(q: &str) -> Exchange {
        Exchange { question: q.into(), answer: "Okay.".into() }
    }

    #[test]
    fn parses_fenced_and_bare_json() {
        assert_eq!(parse("```json\n{\"action\":\"add\",\"fact\":\"The user's manager is Priya.\"}\n```"), Decision::Add("The user's manager is Priya.".into()));
        assert_eq!(parse("{\"action\":\"update\",\"id\":\"4\",\"fact\":\"Lives in Utrecht.\"}"), Decision::Update(4, "Lives in Utrecht.".into()));
        assert_eq!(parse("{\"action\":\"forget\",\"id\":2}"), Decision::Forget(2));
        assert_eq!(parse("{\"action\":\"add\",\"fact\":\"\"}"), Decision::None);
        assert_eq!(parse("nothing to remember"), Decision::None);
    }

    #[test]
    fn duplicates_and_junk_are_not_stored() {
        let r = Recall::memory();
        r.remember("The user's manager is Priya.");
        assert_eq!(apply(&r, Decision::Add("the users manager is Priya".into()), &ex("my manager is Priya")), None);
        assert_eq!(apply(&r, Decision::Add("ok".into()), &ex("ok then sure")), None);
        assert_eq!(apply(&r, Decision::Add("x".repeat(300)), &ex("a b c")), None);
        let got = apply(&r, Decision::Add("The user lives in Lisbon, Portugal.".into()), &ex("I live in Lisbon now"));
        assert!(matches!(got, Some(Change::Added(_, _))));
        assert!(r.facts().iter().any(|f| f.learned && f.text.contains("Lisbon")));
    }

    #[test]
    fn locked_facts_are_left_alone_and_forgetting_needs_asking() {
        let r = Recall::memory();
        let a = r.remember("The user's partner is Sam.").unwrap();
        let b = r.remember("The user prefers metric units.").unwrap();
        r.set_locked(a, true);
        assert_eq!(apply(&r, Decision::Update(a, "The user's partner is Alex.".into()), &ex("my partner is Alex")), None);
        assert_eq!(apply(&r, Decision::Forget(a), &ex("forget my partner")), None);
        // A forget the user didn't ask for is refused.
        assert_eq!(apply(&r, Decision::Forget(b), &ex("what's the weather tomorrow")), None);
        assert!(matches!(apply(&r, Decision::Forget(b), &ex("please forget that I prefer metric")), Some(Change::Forgot(_, _))));
        assert!(matches!(apply(&r, Decision::Update(99, "x y z".into()), &ex("a b c")), None));
    }

    #[test]
    fn prompt_lists_memory_and_both_exchanges() {
        let r = Recall::memory();
        let id = r.remember("The user's manager is Priya.").unwrap();
        r.set_locked(id, true);
        let m = user_message(&r.facts(), Some(&ex("first question here")), &ex("second question here"));
        assert!(m.contains(&format!("[{id}] The user's manager is Priya. (locked)")));
        assert!(m.find("Previous exchange").unwrap() < m.find("Latest exchange").unwrap());
    }

    /// Live check against OpenRouter (spends a fraction of a cent):
    /// cargo test --lib curator::tests::live -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn live() {
        let key = crate::secrets::get_key().expect("OpenRouter key");
        crate::openrouter::load_reasoning_catalog().await;
        let model = crate::settings::DEFAULT_ASK_MODEL;
        let cases = [
            ("What's the weather in London tomorrow?", "Rain, about 9 degrees.", false),
            ("My manager Priya wants the report by Friday, remind me Thursday at 4.", "Reminder set for Thursday at 4 PM.", true),
            ("From now on keep your answers really short.", "Got it.", true),
            ("Open Spotify.", "Opening Spotify.", false),
        ];
        for (q, a, want) in cases {
            let r = Recall::memory();
            let got = curate(&key, model, false, &r, None, &Exchange { question: q.into(), answer: a.into() }).await;
            println!("{q} -> {got:?}");
            assert_eq!(got.is_some(), want, "{q}");
        }
    }
}
