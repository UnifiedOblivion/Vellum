//! Automatic memory. After each finished assistant turn (and optionally from high-signal
//! first-person statements in dictation), one serialized background worker reads the exchange next
//! to what Vellum already remembers and applies at most two durable changes (add, update, forget)
//! plus reinforcement touches.
//!
//! Architecture:
//! - One bounded FIFO queue (`MAX_QUEUE = 8`) + `tokio::sync::Notify` — zero dedicated threads,
//!   zero idle timers, zero races between back-to-back turns.
//! - Reasoning-token headroom (`or::reasoning_headroom`) so reasoning models never exhaust
//!   `max_tokens` before emitting JSON.
//! - Hard Rust guards: single-line shape, secret/digit filter, user-word grounding (blocks facts
//!   lifted from answers or web searches), token-overlap dedupe/consolidation, locked-fact
//!   protection, rolling daily caps, and an in-memory undo journal for instant reversal.

use crate::context::AppContext;
use crate::openrouter::{self as or, ChatMessage, ChatOptions};
use crate::pipeline::AppState;
use crate::recall::{Fact, Recall, LEARNED_KEEP_DAYS};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::Notify;

/// The previous exchange counts as context only when it ended this recently.
pub const PREVIOUS_WITHIN: Duration = Duration::from_secs(30 * 60);
const MAX_FACT_CHARS: usize = 200;
const MAX_EXCHANGE_CHARS: usize = 4000;
const MAX_QUEUE: usize = 8;
const MAX_UNDO: usize = 8;
const MAX_ADDS_PER_DAY: usize = 6;
const MAX_DICTATION_CALLS_PER_DAY: usize = 12;
const MAX_DICTATION_BUFFER: usize = 6;
const DICTATION_FLUSH_COUNT: usize = 3;
const DICTATION_FLUSH_AGE: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Ask,
    Dictation,
}

impl Source {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Dictation => "dictation",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Exchange {
    pub question: String,
    pub answer: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Add { fact: String, kind: String },
    Update { id: i64, fact: String, kind: String },
    Touch { id: i64 },
    Forget { id: i64 },
}

/// One applied memory mutation reported to the overlay card and main window for calm feedback + Undo.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MemoryChange {
    pub change_id: u64,
    /// `"added"`, `"updated"`, or `"forgot"`.
    pub op: &'static str,
    pub id: i64,
    pub text: String,
}

/// Payload emitted to the main window on `vellum://memory`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryEventPayload {
    pub changes: Vec<MemoryChange>,
    pub on_card: bool,
}

#[derive(Debug, Clone)]
enum UndoAction {
    Added { fact_id: i64 },
    Updated { fact_id: i64, prev_text: String, prev_kind: String },
    Forgot { prev: Fact },
}

#[derive(Debug, Clone)]
struct UndoRecord {
    change_id: u64,
    action: UndoAction,
}

#[derive(Debug, Clone)]
struct Job {
    source: Source,
    turn: u64,
    latest: Exchange,
}

#[derive(Default)]
struct DictationBuffer {
    items: Vec<(Instant, String)>,
}

static QUEUE: Lazy<Mutex<VecDeque<Job>>> = Lazy::new(|| Mutex::new(VecDeque::with_capacity(MAX_QUEUE)));
static NOTIFY: Lazy<Notify> = Lazy::new(Notify::new);
static UNDO_SEQ: AtomicU64 = AtomicU64::new(1);
static UNDO_LOG: Lazy<Mutex<VecDeque<UndoRecord>>> = Lazy::new(|| Mutex::new(VecDeque::with_capacity(MAX_UNDO)));
static ADD_STAMPS: Lazy<Mutex<VecDeque<Instant>>> = Lazy::new(Default::default);
static DICTATION_CALL_STAMPS: Lazy<Mutex<VecDeque<Instant>>> = Lazy::new(Default::default);
static DICTATION_BUF: Lazy<Mutex<DictationBuffer>> = Lazy::new(Default::default);

const SYSTEM: &str = "You keep the long-term memory a voice assistant holds about its user. Decide whether the user's own words in the latest exchange change it.\n\
Keep only what passes all four tests: the user said it themselves; it is about the user (the people in their life, where they live or work, their role, projects, routines, tools, or how they want the assistant to answer or act); it will still be true in three months; it would change a future answer.\n\
Never keep: one-off requests, plans or tasks; anything the assistant said, searched or read from a tool; guesses; time, weather or news; passwords, codes, account, card or ID numbers; health, money or home-address details unless the user said to remember them.\n\
Text marked Dictated was written for someone else: use it only for a plain first-person statement about the writer, and only to add or touch.\n\
Prefer changing memory to growing it: update a fact about the same thing; touch a fact the exchange repeats or relies on; forget only when the user asks. Never change a (locked) fact.\n\
Write each fact in the third person, one idea, under 25 words. Reply with JSON only:\n\
{\"ops\":[{\"op\":\"add\",\"fact\":\"...\",\"kind\":\"person|place|work|routine|tool|preference\"},{\"op\":\"update\",\"id\":N,\"fact\":\"...\"},{\"op\":\"touch\",\"id\":N},{\"op\":\"forget\",\"id\":N}]}\n\
At most 2 of add, update and forget, plus up to 4 touches. Most exchanges need {\"ops\":[]}.";

const VALID_KINDS: [&str; 6] = ["person", "place", "work", "routine", "tool", "preference"];

fn norm_kind(raw: Option<&str>) -> String {
    let k = raw.unwrap_or("").trim().to_ascii_lowercase();
    if VALID_KINDS.contains(&k.as_str()) { k } else { String::new() }
}

fn clip(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() <= MAX_EXCHANGE_CHARS {
        return s.to_string();
    }
    s.chars().take(MAX_EXCHANGE_CHARS).collect::<String>() + "…"
}

pub fn user_message(facts: &[Fact], previous: Option<&Exchange>, latest: &Exchange, source: Source) -> String {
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
    match source {
        Source::Ask => {
            m.push_str(&format!("\nLatest exchange:\nUser: {}\nAssistant: {}\n", clip(&latest.question), clip(&latest.answer)));
        }
        Source::Dictation => {
            m.push_str(&format!("\nDictated (written by the user in another app):\n{}\n", clip(&latest.question)));
        }
    }
    m
}

/// Parse the model's JSON reply: accepts the new `{"ops":[...]}` schema as well as legacy
/// `{"action":"add|update|forget|none", ...}` responses, tolerating code fences or prose around it.
pub fn parse_ops(reply: &str) -> Vec<Op> {
    let (Some(a), Some(b)) = (reply.find('{'), reply.rfind('}')) else { return vec![] };
    if b < a {
        return vec![];
    }
    let Ok(v) = serde_json::from_str::<Value>(&reply[a..=b]) else { return vec![] };
    if let Some(arr) = v["ops"].as_array() {
        let mut out = Vec::with_capacity(arr.len().min(6));
        for item in arr {
            let op_name = item["op"].as_str().or_else(|| item["action"].as_str()).unwrap_or("").trim().to_ascii_lowercase();
            let fact = item["fact"].as_str().map(|s| s.trim().to_string()).unwrap_or_default();
            let id = item["id"].as_i64().or_else(|| item["id"].as_str().and_then(|s| s.trim().parse().ok()));
            let kind = norm_kind(item["kind"].as_str());
            match op_name.as_str() {
                "add" if !fact.is_empty() => out.push(Op::Add { fact, kind }),
                "update" if !fact.is_empty() && id.is_some() => out.push(Op::Update { id: id.unwrap(), fact, kind }),
                "touch" if id.is_some() => out.push(Op::Touch { id: id.unwrap() }),
                "forget" if id.is_some() => out.push(Op::Forget { id: id.unwrap() }),
                _ => {}
            }
        }
        return out;
    }
    // Legacy single-action fallback.
    let fact = v["fact"].as_str().map(|s| s.trim().to_string()).unwrap_or_default();
    let id = v["id"].as_i64().or_else(|| v["id"].as_str().and_then(|s| s.trim().parse().ok()));
    let kind = norm_kind(v["kind"].as_str());
    match v["action"].as_str().unwrap_or("none") {
        "add" if !fact.is_empty() => vec![Op::Add { fact, kind }],
        "update" if !fact.is_empty() && id.is_some() => vec![Op::Update { id: id.unwrap(), fact, kind }],
        "touch" if id.is_some() => vec![Op::Touch { id: id.unwrap() }],
        "forget" if id.is_some() => vec![Op::Forget { id: id.unwrap() }],
        _ => vec![],
    }
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

fn tokens(s: &str) -> HashSet<String> {
    const STOP: &[&str] = &[
        "the", "user", "users", "their", "they", "them", "that", "this", "with", "from", "into", "about", "have",
        "been", "were", "will", "would", "should", "could", "does", "dont", "when", "where", "which", "while", "also",
        "just", "very", "some", "only", "what", "your", "mine",
    ];
    s.split(|c: char| !c.is_alphanumeric())
        .map(|w| w.to_lowercase())
        .filter(|w| w.chars().count() >= 3 && !STOP.contains(&w.as_str()))
        .map(|mut w| {
            // Fold simple 3rd-person singular / plural inflection ("lives" -> "live", "works" -> "work")
            // so first-person dictated or asked sentences match third-person stored facts cleanly.
            if w.chars().count() >= 4 && w.ends_with('s') && !w.ends_with("ss") {
                w.pop();
            }
            w
        })
        .collect()
}

fn content_tokens_4(s: &str) -> Vec<String> {
    const STOP: &[&str] = &[
        "user", "users", "their", "they", "them", "that", "this", "with", "from", "into", "about", "have", "been",
        "were", "will", "would", "should", "could", "does", "dont", "when", "where", "which", "while", "also", "just",
        "very", "some", "only", "what", "your", "mine", "more", "most", "much", "such", "than", "then",
    ];
    s.split(|c: char| !c.is_alphanumeric())
        .map(|w| w.to_lowercase())
        .filter(|w| w.chars().count() >= 4 && !STOP.contains(&w.as_str()))
        .collect()
}

/// Token Jaccard similarity and containment (`overlap / min(|a|, |b|)`).
fn token_overlap(a: &str, b: &str) -> (f64, f64) {
    let ta = tokens(a);
    let tb = tokens(b);
    if ta.is_empty() || tb.is_empty() {
        return (0.0, 0.0);
    }
    let inter = ta.intersection(&tb).count() as f64;
    let union = ta.union(&tb).count() as f64;
    let min_len = ta.len().min(tb.len()) as f64;
    (inter / union, inter / min_len)
}

/// Rejects multiline text, out-of-range length, 6+ consecutive digits, and sensitive credential words.
fn is_safe_fact(text: &str) -> bool {
    let len = text.chars().count();
    if !(3..=MAX_FACT_CHARS).contains(&len) || text.contains('\n') || text.contains('\r') {
        return false;
    }
    let mut digits = 0usize;
    for b in text.bytes() {
        if b.is_ascii_digit() {
            digits += 1;
            if digits >= 6 {
                return false;
            }
        } else {
            digits = 0;
        }
    }
    for w in text.split(|c: char| !c.is_alphanumeric()) {
        let lw = w.to_ascii_lowercase();
        if matches!(lw.as_str(), "password" | "passcode" | "pin" | "cvv" | "ssn") {
            return false;
        }
    }
    true
}

/// Grounding guard: at least one 4+ char content token of the proposed fact must appear in the
/// user's own words (prefix-tolerant so "short" grounds "shorter" and "prefer" grounds "prefers").
/// Blocks facts hallucinated from the assistant's reply or web-search results.
fn is_grounded(fact: &str, user_words: &str) -> bool {
    let fact_toks = content_tokens_4(fact);
    if fact_toks.is_empty() {
        return false;
    }
    let user_toks: Vec<String> = user_words
        .split(|c: char| !c.is_alphanumeric())
        .map(|w| w.to_lowercase())
        .filter(|w| w.chars().count() >= 3)
        .collect();
    if user_toks.is_empty() {
        return false;
    }
    fact_toks.iter().any(|ft| {
        let f_pre: String = ft.chars().take(4).collect();
        user_toks.iter().any(|ut| {
            ut == ft || (ut.chars().count() >= 4 && (ut.starts_with(&f_pre) || ft.starts_with(ut.as_str())))
        })
    })
}

/// Find an existing fact that says essentially the same thing (exact/substring squash or high token overlap).
fn find_similar<'a>(fact: &str, facts: &'a [Fact]) -> Option<(&'a Fact, bool)> {
    let f = squash(fact);
    if f.len() < 6 {
        return None;
    }
    for existing in facts {
        let k = squash(&existing.text);
        if k == f {
            return Some((existing, true));
        }
        if (k.len() >= 12 && f.contains(&k)) || (f.len() >= 12 && k.contains(&f)) {
            return Some((existing, false));
        }
        let (jaccard, contain) = token_overlap(fact, &existing.text);
        if jaccard >= 0.6 || contain >= 0.8 {
            return Some((existing, false));
        }
    }
    None
}

/// Only forget when the user actually asked to: a model reading a correction as a deletion would
/// lose a fact silently, and a keyword check is cheap insurance against that.
fn asked_to_forget(question: &str) -> bool {
    let q = question.to_lowercase();
    ["forget", "delete", "remove", "don't remember", "do not remember", "no longer", "not anymore", "stop remembering"]
        .iter()
        .any(|k| q.contains(k))
}

/// Check rolling 24-hour counter; returns true if under `limit` (recording `now` when `commit` is true).
fn within_daily_cap(stamps: &Mutex<VecDeque<Instant>>, limit: usize, commit: bool) -> bool {
    let mut q = stamps.lock();
    let day = Duration::from_secs(24 * 3600);
    while q.front().is_some_and(|t| t.elapsed() >= day) {
        q.pop_front();
    }
    if q.len() >= limit {
        return false;
    }
    if commit {
        q.push_back(Instant::now());
    }
    true
}

fn push_undo(action: UndoAction) -> u64 {
    let change_id = UNDO_SEQ.fetch_add(1, Ordering::AcqRel);
    let mut log = UNDO_LOG.lock();
    while log.len() >= MAX_UNDO {
        log.pop_front();
    }
    log.push_back(UndoRecord { change_id, action });
    change_id
}

/// Reverse a recently applied automatic memory change by `change_id`. Returns true if found and undone.
pub fn undo_change(recall: &Recall, change_id: u64) -> bool {
    let rec = {
        let mut log = UNDO_LOG.lock();
        let pos = log.iter().position(|r| r.change_id == change_id);
        pos.and_then(|i| log.remove(i))
    };
    let Some(rec) = rec else { return false };
    match rec.action {
        UndoAction::Added { fact_id } => recall.forget(fact_id),
        UndoAction::Updated { fact_id, prev_text, prev_kind } => {
            recall.update_fact_with_kind(fact_id, &prev_text, &prev_kind)
        }
        UndoAction::Forgot { prev } => recall.restore_fact(&prev).is_some(),
    }
}

/// Check a batch of model operations against every Rust guard, then apply them to `recall`.
/// Returns only visible mutations (`added`, `updated`, `forgot`); silent reinforcement touches
/// refresh `touched`/`uses` without cluttering the UI.
pub fn apply_ops(
    recall: &Recall,
    ops: Vec<Op>,
    previous: Option<&Exchange>,
    latest: &Exchange,
    source: Source,
    enforce_daily_cap: bool,
) -> Vec<MemoryChange> {
    let mut facts = recall.facts();
    let user_words = match previous {
        Some(p) if latest.question.split_whitespace().count() < 5 => format!("{} {}", p.question, latest.question),
        _ => latest.question.clone(),
    };
    let max_mutations = if source == Source::Dictation { 1 } else { 2 };
    let mut mutations = 0usize;
    let mut touches = 0usize;
    let mut changes: Vec<MemoryChange> = vec![];

    for op in ops {
        match op {
            Op::Touch { id } => {
                if touches < 4 && facts.iter().any(|f| f.id == id) {
                    recall.touch(id);
                    touches += 1;
                }
            }
            Op::Add { fact, kind } => {
                if mutations >= max_mutations || !is_safe_fact(&fact) || !is_grounded(&fact, &user_words) {
                    continue;
                }
                if let Some((existing, exact)) = find_similar(&fact, &facts) {
                    let target_id = existing.id;
                    let locked = existing.locked;
                    let prev_text = existing.text.clone();
                    let prev_kind = existing.kind.clone();
                    if exact || locked || source == Source::Dictation {
                        if touches < 4 {
                            recall.touch(target_id);
                            touches += 1;
                        }
                        continue;
                    }
                    // Near-duplicate with new/refined wording on an unlocked fact -> update in place.
                    if recall.update_fact_with_kind(target_id, &fact, &kind) {
                        let change_id = push_undo(UndoAction::Updated { fact_id: target_id, prev_text, prev_kind });
                        changes.push(MemoryChange { change_id, op: "updated", id: target_id, text: fact.clone() });
                        mutations += 1;
                        facts = recall.facts();
                    }
                    continue;
                }
                if enforce_daily_cap && !within_daily_cap(&ADD_STAMPS, MAX_ADDS_PER_DAY, true) {
                    continue;
                }
                if let Some(id) = recall.learn_with(&fact, &kind, source.as_str()) {
                    let change_id = push_undo(UndoAction::Added { fact_id: id });
                    changes.push(MemoryChange { change_id, op: "added", id, text: fact.clone() });
                    mutations += 1;
                    facts = recall.facts();
                }
            }
            Op::Update { id, fact, kind } => {
                if source == Source::Dictation || mutations >= max_mutations {
                    continue;
                }
                let Some(f) = facts.iter().find(|f| f.id == id).cloned() else { continue };
                if f.locked || !is_safe_fact(&fact) || squash(&f.text) == squash(&fact) || !is_grounded(&fact, &user_words) {
                    continue;
                }
                if recall.update_fact_with_kind(id, &fact, &kind) {
                    let change_id = push_undo(UndoAction::Updated { fact_id: id, prev_text: f.text, prev_kind: f.kind });
                    changes.push(MemoryChange { change_id, op: "updated", id, text: fact.clone() });
                    mutations += 1;
                    facts = recall.facts();
                }
            }
            Op::Forget { id } => {
                if source == Source::Dictation || mutations >= max_mutations {
                    continue;
                }
                let Some(f) = facts.iter().find(|f| f.id == id).cloned() else { continue };
                if f.locked || !asked_to_forget(&latest.question) {
                    continue;
                }
                if recall.forget(id) {
                    let text = f.text.clone();
                    let change_id = push_undo(UndoAction::Forgot { prev: f });
                    changes.push(MemoryChange { change_id, op: "forgot", id, text });
                    mutations += 1;
                    facts = recall.facts();
                }
            }
        }
    }
    changes
}

/// Whether an exchange has enough user signal to warrant a curator call.
pub fn should_curate(previous: Option<&Exchange>, latest: &Exchange, source: Source) -> bool {
    let words = latest.question.split_whitespace().count();
    if words == 0 {
        return false;
    }
    if source == Source::Dictation {
        return words >= 4;
    }
    words >= 3 || previous.is_some_and(|p| p.answer.trim_end().ends_with('?'))
}

/// One curation pass against OpenRouter. Network or parse failures simply change nothing.
pub async fn curate_job(
    key: &str,
    model: &str,
    zdr: bool,
    recall: &Recall,
    previous: Option<&Exchange>,
    latest: &Exchange,
    source: Source,
    enforce_daily_cap: bool,
) -> Vec<MemoryChange> {
    if !should_curate(previous, latest, source) {
        return vec![];
    }
    let user = user_message(&recall.facts(), previous, latest, source);
    let headroom = or::reasoning_headroom(model).await;
    let opts = ChatOptions { max_tokens: 220 + headroom, web_search: false, zdr, timeout: Duration::from_secs(20) };
    let reply = match or::chat_priced_detailed(key, model, &[ChatMessage::system(SYSTEM), ChatMessage::user(user)], &opts).await {
        Ok(r) => r,
        Err(e) => {
            log::warn!("memory curator failed: {e}");
            return vec![];
        }
    };
    if reply.truncated {
        log::warn!("memory curator reply hit max_tokens ({} ms)", reply.ms);
    }
    let ops = parse_ops(&reply.text);
    let ops_count = ops.len();
    let changes = apply_ops(recall, ops, previous, latest, source, enforce_daily_cap);
    log::info!(
        "memory curator ({}): {ops_count} op(s) -> {} change(s) ({} ms)",
        source.as_str(),
        changes.len(),
        reply.ms
    );
    changes
}

// ---------- dictation local gate & timer-free batcher ----------

const FIRST_PERSON_CUES: &[&str] = &[
    "my name is ",
    "call me ",
    "i work at ",
    "i work for ",
    "i work as ",
    "i'm a ",
    "i am a ",
    "i live in ",
    "i'm based in ",
    "i am based in ",
    "i moved to ",
    "my manager ",
    "my boss ",
    "my partner ",
    "my wife ",
    "my husband ",
    "my team ",
    "my company ",
    "my project ",
    "my timezone ",
    "my time zone ",
    "i prefer ",
    "i always use ",
    "i usually ",
];

const EPHEMERAL_CUES: &[&str] = &[
    "today",
    "tomorrow",
    "tonight",
    "next week",
    "this week",
    "yesterday",
    "maybe",
    "might",
    "going to",
    "probably",
    "right now",
    "just now",
    "this morning",
    "this afternoon",
];

fn is_private_window(title: &str) -> bool {
    let t = title.to_ascii_lowercase();
    t.contains("inprivate") || t.contains("incognito") || t.contains("private browsing")
}

/// Local zero-cost filter for dictated text: extracts plain first-person durable candidate
/// sentences, skips blocked/private windows, drops questions and ephemeral plans, and touches any
/// already-known fact locally without sending an API request.
pub fn dictation_candidates(text: &str, process: &str, title: &str, recall: &Recall) -> Vec<String> {
    if crate::screen::is_blocked(process) || is_private_window(title) {
        return vec![];
    }
    let existing = recall.facts();
    let mut out = vec![];
    for raw in text.split(['.', '!', '?', '\n']) {
        let s = raw.trim();
        let wc = s.split_whitespace().count();
        if !(4..=36).contains(&wc) || !is_safe_fact(s) {
            continue;
        }
        // Check if original sentence ended in '?' by locating it in `text`.
        if let Some(pos) = text.find(s) {
            if text[pos + s.len()..].starts_with('?') {
                continue;
            }
        }
        let low = format!("{} ", s.to_ascii_lowercase());
        if !FIRST_PERSON_CUES.iter().any(|cue| low.contains(cue)) {
            continue;
        }
        if EPHEMERAL_CUES.iter().any(|e| low.contains(e)) {
            continue;
        }
        // If 80% contained in an existing fact, reinforce locally and skip sending.
        if let Some(f) = existing.iter().find(|f| token_overlap(s, &f.text).1 >= 0.8) {
            recall.touch(f.id);
            continue;
        }
        out.push(s.to_string());
    }
    out
}

fn push_job(q: &mut VecDeque<Job>, job: Job) {
    if q.len() >= MAX_QUEUE {
        // Overflow policy: drop oldest Dictation job first, else oldest job.
        if let Some(i) = q.iter().position(|j| j.source == Source::Dictation) {
            q.remove(i);
        } else {
            q.pop_front();
        }
    }
    q.push_back(job);
}

/// Queue a completed Ask turn for serialized background memory curation.
pub fn enqueue_ask(turn: u64, latest: Exchange) {
    if latest.question.trim().is_empty() {
        return;
    }
    {
        let mut q = QUEUE.lock();
        push_job(&mut q, Job { source: Source::Ask, turn, latest });
    }
    NOTIFY.notify_one();
}

/// Inspect a finished dictation locally (microseconds) and buffer any high-signal first-person
/// candidate sentences. Flushes into one batched curator job at 3 candidates or 10 minutes age
/// without running any background timer.
pub fn note_dictation(text: &str, ctx: &AppContext) {
    let recall = &crate::assistant::get().recall;
    let cands = dictation_candidates(text, &ctx.process, &ctx.title, recall);
    let flush = {
        let mut buf = DICTATION_BUF.lock();
        let now = Instant::now();
        for c in cands {
            if buf.items.len() >= MAX_DICTATION_BUFFER {
                buf.items.remove(0);
            }
            buf.items.push((now, c));
        }
        let due_count = buf.items.len() >= DICTATION_FLUSH_COUNT;
        let due_age = buf.items.first().is_some_and(|(at, _)| at.elapsed() >= DICTATION_FLUSH_AGE);
        if due_count || due_age {
            Some(buf.items.drain(..).map(|(_, s)| s).collect::<Vec<_>>())
        } else {
            None
        }
    };
    if let Some(lines) = flush {
        if !lines.is_empty() {
            enqueue_dictation_batch(lines);
        }
    }
}

fn enqueue_dictation_batch(lines: Vec<String>) {
    let joined = lines.join(". ");
    {
        let mut q = QUEUE.lock();
        push_job(&mut q, Job { source: Source::Dictation, turn: 0, latest: Exchange { question: joined, answer: String::new() } });
    }
    NOTIFY.notify_one();
}

fn drain_dictation_buffer() -> Option<Vec<String>> {
    let mut buf = DICTATION_BUF.lock();
    if buf.items.is_empty() {
        return None;
    }
    Some(buf.items.drain(..).map(|(_, s)| s).collect())
}

/// Start the single serialized background memory curator task (parks on `Notify` when idle:
/// zero extra threads, zero polling timers).
pub fn start(app: AppHandle, state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        let mut last_ask: Option<(Instant, Exchange)> = None;
        let mut last_prune_day: Option<chrono::NaiveDate> = None;
        loop {
            let job = loop {
                if let Some(j) = QUEUE.lock().pop_front() {
                    break j;
                }
                NOTIFY.notified().await;
            };
            let s = state.settings();
            if !s.assistant_memory || !s.assistant_auto_memory {
                if job.source == Source::Ask {
                    last_ask = Some((Instant::now(), job.latest));
                }
                continue;
            }
            if job.source == Source::Dictation && !s.assistant_dictation_memory {
                continue;
            }
            let Some(key) = state.key() else { continue };
            let recall = &crate::assistant::get().recall;

            // Run stale learned-fact decay once per local calendar day on the first active job.
            let today = chrono::Local::now().date_naive();
            if last_prune_day != Some(today) {
                last_prune_day = Some(today);
                let gone = recall.forget_stale(LEARNED_KEEP_DAYS);
                if gone > 0 {
                    log::info!("memory: let go of {gone} stale learned facts");
                    let _ = app.emit_to("main", "vellum://memory", MemoryEventPayload { changes: vec![], on_card: false });
                }
            }

            let previous = if job.source == Source::Ask {
                let prev = last_ask.take().filter(|(at, _)| at.elapsed() < PREVIOUS_WITHIN).map(|(_, e)| e);
                last_ask = Some((Instant::now(), job.latest.clone()));
                prev
            } else {
                if !within_daily_cap(&DICTATION_CALL_STAMPS, MAX_DICTATION_CALLS_PER_DAY, true) {
                    continue;
                }
                None
            };

            let changes = curate_job(
                &key,
                &s.ask_model,
                s.zero_data_retention,
                recall,
                previous.as_ref(),
                &job.latest,
                job.source,
                true,
            )
            .await;

            if !changes.is_empty() {
                let on_card = job.source == Source::Ask && crate::assistant::is_turn_on_card(job.turn);
                if on_card {
                    crate::assistant::emit_memory(&app, job.turn, changes.clone());
                }
                let _ = app.emit_to("main", "vellum://memory", MemoryEventPayload { changes, on_card });
            }

            // Flush any buffered dictation candidates alongside a finished Ask job if opt-in is on.
            if job.source == Source::Ask && s.assistant_dictation_memory {
                if let Some(lines) = drain_dictation_buffer() {
                    enqueue_dictation_batch(lines);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ex(q: &str) -> Exchange {
        Exchange { question: q.into(), answer: "Okay.".into() }
    }

    #[test]
    fn parses_new_ops_and_legacy_json() {
        assert_eq!(
            parse_ops("```json\n{\"ops\":[{\"op\":\"add\",\"fact\":\"The user's manager is Priya.\",\"kind\":\"person\"},{\"op\":\"touch\",\"id\":7}]}\n```"),
            vec![
                Op::Add { fact: "The user's manager is Priya.".into(), kind: "person".into() },
                Op::Touch { id: 7 },
            ]
        );
        // Legacy single-action payloads stay supported.
        assert_eq!(
            parse_ops("{\"action\":\"update\",\"id\":\"4\",\"fact\":\"Lives in Utrecht.\"}"),
            vec![Op::Update { id: 4, fact: "Lives in Utrecht.".into(), kind: String::new() }]
        );
        assert_eq!(parse_ops("{\"action\":\"forget\",\"id\":2}"), vec![Op::Forget { id: 2 }]);
        assert!(parse_ops("{\"ops\":[]}").is_empty());
        assert!(parse_ops("nothing to remember").is_empty());
    }

    #[test]
    fn grounding_and_safety_guards_block_hallucinations_and_secrets() {
        let r = Recall::memory();
        // Fact lifted from assistant answer (not in user's words) is rejected.
        let ungrounded = apply_ops(
            &r,
            vec![Op::Add { fact: "The user visited the Eiffel Tower.".into(), kind: "place".into() }],
            None,
            &Exchange { question: "What is the capital of France?".into(), answer: "Paris, home of the Eiffel Tower.".into() },
            Source::Ask,
            false,
        );
        assert!(ungrounded.is_empty());

        // Sensitive strings (6+ digits, password, pin) are rejected; "opinion" is not falsely rejected.
        assert!(!is_safe_fact("The user's card number is 411122223333."));
        assert!(!is_safe_fact("The user's pin is 4321."));
        assert!(!is_safe_fact("The user's password is secret."));
        assert!(is_safe_fact("The user prefers honest opinionated feedback."));

        // Grounded durable fact is saved with kind and source.
        let ok = apply_ops(
            &r,
            vec![Op::Add { fact: "The user lives in Lisbon, Portugal.".into(), kind: "place".into() }],
            None,
            &ex("I live in Lisbon now"),
            Source::Ask,
            false,
        );
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].op, "added");
        let saved = r.facts();
        assert_eq!(saved.len(), 1);
        assert!(saved[0].learned && saved[0].kind == "place" && saved[0].source == "ask");
    }

    #[test]
    fn near_duplicate_consolidates_or_touches_instead_of_duplicating() {
        let r = Recall::memory();
        let id = r.learn_with("The user lives in Lisbon.", "place", "ask").unwrap();
        // Near-duplicate with extra detail updates unlocked row in place instead of adding a 2nd row.
        let upd = apply_ops(
            &r,
            vec![Op::Add { fact: "The user lives in Lisbon, Portugal.".into(), kind: "place".into() }],
            None,
            &ex("I live in Lisbon, Portugal"),
            Source::Ask,
            false,
        );
        assert_eq!(r.facts().len(), 1);
        assert_eq!(upd.len(), 1);
        assert_eq!(upd[0].op, "updated");
        assert_eq!(r.fact(id).unwrap().text, "The user lives in Lisbon, Portugal.");

        // Locking protects against update and converts near-duplicate into a silent touch.
        r.set_locked(id, true);
        let locked_try = apply_ops(
            &r,
            vec![Op::Add { fact: "The user lives in Lisbon.".into(), kind: "place".into() }],
            None,
            &ex("I live in Lisbon"),
            Source::Ask,
            false,
        );
        assert!(locked_try.is_empty());
        assert_eq!(r.fact(id).unwrap().uses, 1);
    }

    #[test]
    fn undo_reverses_add_update_and_forget() {
        let r = Recall::memory();
        let added = apply_ops(
            &r,
            vec![Op::Add { fact: "The user works on Vellum.".into(), kind: "work".into() }],
            None,
            &ex("I work on Vellum every day"),
            Source::Ask,
            false,
        );
        assert_eq!(added.len(), 1);
        let id = added[0].id;
        // Update then undo restores previous text.
        let updated = apply_ops(
            &r,
            vec![Op::Update { id, fact: "The user builds Vellum in Rust.".into(), kind: "work".into() }],
            None,
            &ex("I build Vellum in Rust now"),
            Source::Ask,
            false,
        );
        assert_eq!(r.fact(id).unwrap().text, "The user builds Vellum in Rust.");
        assert!(undo_change(&r, updated[0].change_id));
        assert_eq!(r.fact(id).unwrap().text, "The user works on Vellum.");

        // Forget then undo restores the row.
        let forgot = apply_ops(&r, vec![Op::Forget { id }], None, &ex("Please forget that I work on Vellum"), Source::Ask, false);
        assert!(r.facts().is_empty());
        assert!(undo_change(&r, forgot[0].change_id));
        assert_eq!(r.facts().len(), 1);

        // Undo original add removes the row (re-add fresh to get a matching id).
        let added2 = apply_ops(
            &r,
            vec![Op::Add { fact: "The user prefers metric units.".into(), kind: "preference".into() }],
            None,
            &ex("I prefer metric units"),
            Source::Ask,
            false,
        );
        assert!(undo_change(&r, added2[0].change_id));
        assert!(!r.facts().iter().any(|f| f.text.contains("metric")));
    }

    #[test]
    fn short_follow_up_runs_only_when_previous_asked_a_question() {
        let prev_q = Exchange { question: "What's the weather?".into(), answer: "Which city are you in?".into() };
        let prev_s = Exchange { question: "Open Spotify.".into(), answer: "Opening Spotify.".into() };
        let short = Exchange { question: "Toronto.".into(), answer: "It is 4 degrees in Toronto.".into() };
        assert!(!should_curate(None, &short, Source::Ask));
        assert!(!should_curate(Some(&prev_s), &short, Source::Ask));
        assert!(should_curate(Some(&prev_q), &short, Source::Ask));
    }

    #[test]
    fn dictation_gate_filters_ephemeral_questions_private_windows_and_touches_known() {
        let r = Recall::memory();
        let known = r.learn_with("The user lives in Austin.", "place", "ask").unwrap();
        let text = "Hey team! I live in Austin. I work at Acme Corp on the search team. My manager Priya wants the slides tomorrow. Do you know if I prefer dark mode?";
        let cands = dictation_candidates(text, "slack.exe", "Slack - general", &r);
        // "I live in Austin" is already known -> touched locally, not returned.
        // "My manager Priya wants the slides tomorrow" -> ephemeral ("tomorrow"), dropped.
        // "Do you know if I prefer dark mode?" -> question, dropped.
        // "I work at Acme Corp on the search team" -> kept!
        assert_eq!(cands, vec!["I work at Acme Corp on the search team"]);
        assert_eq!(r.fact(known).unwrap().uses, 1);

        // Private browsing windows are skipped completely.
        assert!(dictation_candidates("I work at Acme Corp on the search team.", "msedge.exe", "Mail - InPrivate", &r).is_empty());
    }

    #[test]
    fn queue_overflow_drops_dictation_before_ask() {
        let mut q = VecDeque::new();
        push_job(&mut q, Job { source: Source::Ask, turn: 1, latest: ex("ask one") });
        push_job(&mut q, Job { source: Source::Dictation, turn: 0, latest: ex("dict one") });
        for t in 2..=8 {
            push_job(&mut q, Job { source: Source::Ask, turn: t, latest: ex("ask more") });
        }
        assert_eq!(q.len(), MAX_QUEUE);
        assert!(q.iter().all(|j| j.source == Source::Ask), "dictation job should be dropped before any Ask job");
        assert_eq!(q.front().unwrap().turn, 1);
    }

    #[test]
    fn prompt_lists_memory_and_both_exchanges() {
        let r = Recall::memory();
        let id = r.remember("The user's manager is Priya.").unwrap();
        r.set_locked(id, true);
        let m = user_message(&r.facts(), Some(&ex("first question here")), &ex("second question here"), Source::Ask);
        assert!(m.contains(&format!("[{id}] The user's manager is Priya. (locked)")));
        assert!(m.find("Previous exchange").unwrap() < m.find("Latest exchange").unwrap());
    }
}
