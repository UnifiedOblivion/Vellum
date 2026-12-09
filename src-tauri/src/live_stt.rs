//! Word-by-word live dictation preview while the user is still speaking.
//!
//! Three engines, zero extra processes and zero new crate dependencies:
//! 1. Optional Deepgram Nova-3 WebSocket (`wss://api.deepgram.com/v1/listen`) when the user saves
//!    their own Deepgram API key in Settings › Account (sub-200 ms studio-grade interim streaming).
//! 2. Windows 11 WinRT `SpeechRecognizer` when the user has enabled Windows Online Speech privacy
//!    and is recording from the default microphone.
//! 3. Built-in offline Win32 SAPI 5 (`SpInprocRecognizer`) fed directly from Vellum's own 16 kHz
//!    `Audio` PCM stream (`$0`, offline, zero privacy prompt, respects Vellum's chosen mic and
//!    400 ms pre-roll, word-by-word `SPEI_HYPOTHESIS` + `SPEI_RECOGNITION`).
//!
//! As long dictations complete natural-pause OpenRouter chunks in the background, `pipeline.rs`
//! feeds each authoritative punctuated chunk back into `LiveSession::apply_authoritative_chunk`,
//! upgrading earlier local words in-place while new words continue streaming live word-by-word.
//! On release, Vellum still transcribes and cleans the complete recording through OpenRouter so
//! final inserted text never loses accuracy.

use crate::audio::Audio;
use base64::Engine;
use parking_lot::Mutex;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Once};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

static RUSTLS_INIT: Once = Once::new();

fn ensure_rustls_provider() {
    RUSTLS_INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Cloneable handle to an active `LiveSession` for feeding authoritative OpenRouter chunk
/// transcripts into the live preview without taking ownership of the session's drop lifecycle.
#[derive(Clone)]
pub struct LiveHandle {
    stop: Arc<AtomicBool>,
    buffer: Arc<Mutex<LiveBuffer>>,
    on_text: Arc<dyn Fn(String) + Send + Sync>,
}

impl LiveHandle {
    /// Upgrade the live preview prefix up to `up_to_sample` (16 kHz) with an authoritative
    /// OpenRouter chunk transcript, keeping any newer live-streamed words after that boundary.
    pub fn apply_authoritative_chunk(&self, slot: usize, up_to_sample: usize, text: String) {
        if self.stop.load(Ordering::Acquire) {
            return;
        }
        let next = {
            let mut buf = self.buffer.lock();
            buf.set_authoritative_chunk(slot, up_to_sample, text);
            buf.render_if_changed()
        };
        if let Some(rendered) = next {
            (self.on_text)(rendered);
        }
    }
}

/// Active live preview stream; dropping or calling `stop()` tears it down immediately.
pub struct LiveSession {
    stop: Arc<AtomicBool>,
    buffer: Arc<Mutex<LiveBuffer>>,
    on_text: Arc<dyn Fn(String) + Send + Sync>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl LiveSession {
    pub fn handle(&self) -> LiveHandle {
        LiveHandle { stop: self.stop.clone(), buffer: self.buffer.clone(), on_text: self.on_text.clone() }
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.task.take() {
            t.abort();
        }
    }
}

impl Drop for LiveSession {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Start a live word-by-word preview stream for the active recording.
///
/// Priority:
/// - Deepgram Nova-3 WebSocket when `deepgram_key` is present (falls back to Windows Speech on error)
/// - WinRT `SpeechRecognizer` when Online Speech privacy is accepted and using the default mic
///   (falls back to SAPI 5 on error)
/// - Offline Win32 SAPI 5 fed directly from Vellum's `Audio` 16 kHz PCM stream
pub fn start(
    audio: Audio,
    language: String,
    keyterms: Vec<String>,
    deepgram_key: Option<String>,
    uses_default_mic: bool,
    on_text: impl Fn(String) + Send + Sync + 'static,
) -> LiveSession {
    let stop = Arc::new(AtomicBool::new(false));
    let buffer = Arc::new(Mutex::new(LiveBuffer::default()));
    let on_text: Arc<dyn Fn(String) + Send + Sync> = Arc::new(on_text);
    let stop_c = stop.clone();
    let buf_c = buffer.clone();
    let cb_c = on_text.clone();

    let task = if let Some(key) = deepgram_key.filter(|k| !k.trim().is_empty()) {
        tokio::spawn(async move {
            if let Err(e) = run_deepgram(audio.clone(), key, language.clone(), keyterms, stop_c.clone(), buf_c.clone(), cb_c.clone()).await {
                if !stop_c.load(Ordering::Acquire) {
                    log::warn!("Deepgram live preview ended ({e}); falling back to Windows speech");
                    spawn_windows_speech(audio, language, uses_default_mic, stop_c, buf_c, cb_c);
                }
            }
        })
    } else {
        spawn_windows_speech(audio, language, uses_default_mic, stop_c, buf_c, cb_c);
        tokio::spawn(async {})
    };

    LiveSession { stop, buffer, on_text, task: Some(task) }
}

// ---------------------------------------------------------------------------------------------
// Live transcript state, sentence punctuation, and chunk alignment
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct LocalPhrase {
    text: String,
    start_sample: usize,
    end_sample: usize,
    engine_punctuated: bool,
}

#[derive(Clone, Debug)]
struct LiveInterim {
    text: String,
    start_sample: usize,
    end_sample: usize,
}

#[derive(Default)]
struct LiveBuffer {
    /// Completed OpenRouter chunk transcripts in slot order: `Some((up_to_sample, text))`.
    auth_chunks: Vec<Option<(usize, String)>>,
    /// Finalized phrases from the live streaming engine (Deepgram / WinRT / SAPI 5).
    local_phrases: Vec<LocalPhrase>,
    /// Currently spoken interim hypothesis (updates word-by-word).
    interim: Option<LiveInterim>,
    /// Last string emitted to avoid redundant overlay IPC when nothing changed.
    last_emitted: String,
}

impl LiveBuffer {
    fn set_authoritative_chunk(&mut self, slot: usize, up_to_sample: usize, text: String) {
        if self.auth_chunks.len() <= slot {
            self.auth_chunks.resize(slot + 1, None);
        }
        self.auth_chunks[slot] = Some((up_to_sample, text));
    }

    fn set_interim(&mut self, text: String, start_sample: usize, end_sample: usize) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            self.interim = None;
        } else {
            self.interim = Some(LiveInterim { text: trimmed.to_string(), start_sample, end_sample });
        }
    }

    fn push_final(&mut self, text: String, start_sample: usize, end_sample: usize, engine_punctuated: bool) {
        self.interim = None;
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            self.local_phrases.push(LocalPhrase {
                text: trimmed.to_string(),
                start_sample,
                end_sample,
                engine_punctuated,
            });
        }
    }

    fn render(&self) -> String {
        // Contiguous completed OpenRouter chunks form the authoritative prefix.
        let mut auth_end_sample: usize = 0;
        let mut phrases: Vec<LocalPhrase> = Vec::new();
        for slot in &self.auth_chunks {
            let Some((end_s, txt)) = slot else { break };
            auth_end_sample = auth_end_sample.max(*end_s);
            let t = txt.trim();
            if !t.is_empty() {
                phrases.push(LocalPhrase {
                    text: t.to_string(),
                    start_sample: 0,
                    end_sample: *end_s,
                    engine_punctuated: true,
                });
            }
        }

        // Append only live-streamed phrases that fall after the authoritative prefix.
        for p in &self.local_phrases {
            if auth_end_sample > 0 {
                // Skip phrases covered by the authoritative chunk (or without sample timestamps).
                if p.end_sample == 0 {
                    continue;
                }
                let mid = p.start_sample.saturating_add(p.end_sample) / 2;
                if mid <= auth_end_sample {
                    continue;
                }
            }
            phrases.push(p.clone());
        }

        let interim = self.interim.as_ref().filter(|it| {
            if auth_end_sample == 0 {
                return true;
            }
            // Keep interim only when it clearly extends past the authoritative chunk boundary.
            it.end_sample > auth_end_sample + 1600 || it.start_sample >= auth_end_sample
        });

        render_live_sequence(&phrases, interim)
    }

    fn render_if_changed(&mut self) -> Option<String> {
        let out = self.render();
        if out.is_empty() || out == self.last_emitted {
            None
        } else {
            self.last_emitted = out.clone();
            Some(out)
        }
    }
}

/// Words that rarely or never end a complete English sentence; when a speech engine pauses after
/// one of these, the next phrase is almost certainly a continuation of the same sentence.
const NON_TERMINAL_END: &[&str] = &[
    "a", "an", "the", "and", "or", "but", "nor", "than", "as", "our", "your", "their", "my", "his", "her", "its", "if",
    "to", "of", "with", "for", "in", "on", "at", "from", "into", "about", "that", "which", "who", "whom", "whose",
    "because", "so", "while", "when", "where", "whether", "until", "unless", "although", "though", "since", "between",
    "through", "during", "without", "within", "before", "after", "like", "very", "really", "just", "some", "any",
    "every", "each", "this", "these", "those", "no", "not", "is", "are", "was", "were", "be", "been", "being", "have",
    "has", "had", "will", "would", "can", "could", "should", "may", "might", "must",
];

/// Clause connectors that naturally continue the previous sentence (often after a comma on a pause)
/// rather than starting a brand-new sentence unless the pause was long.
const CLAUSE_CONTINUERS: &[&str] = &[
    "and", "or", "but", "because", "so", "which", "that", "while", "since", "until", "unless", "although", "though",
    "before", "after", "to", "for", "with", "in", "on", "at", "of", "from", "into", "about", "than", "as",
];

/// Clause connectors that take a comma when joining after a brief pause.
const COMMA_CONTINUERS: &[&str] = &["and", "but", "so", "because", "while", "although", "though", "which"];

/// Words that strongly signal the start of a new English sentence when following a finalized phrase.
const SENTENCE_OPENERS: &[&str] = &[
    "also", "next", "first", "second", "third", "finally", "however", "actually", "basically", "please", "can", "could",
    "would", "should", "do", "does", "did", "is", "are", "was", "were", "what", "why", "how", "when", "where", "who",
    "let's", "lets", "i", "i'm", "i've", "i'll", "i'd", "we", "we're", "we'll", "we've", "you", "you're", "your",
    "they", "they're", "it", "it's", "this", "that's", "there", "there's", "here", "here's", "make", "ensure", "check",
    "want", "need", "remember", "thanks", "thank", "yes", "no", "okay", "ok", "hey", "hi", "hello", "one", "another",
];

/// Question starters for detecting interrogative finalized phrases from unpunctuated engines.
const QUESTION_STARTERS: &[&str] = &[
    "who", "what", "where", "when", "why", "how", "is", "are", "was", "were", "do", "does", "did", "can", "could",
    "would", "should", "will", "won't", "have", "has", "haven't", "aren't", "isn't", "don't", "doesn't", "didn't",
    "can't", "couldn't", "wouldn't", "shouldn't",
];

fn first_word_core(s: &str) -> String {
    s.split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '\u{2019}')
        .to_lowercase()
}

fn last_word_core(s: &str) -> String {
    s.split_whitespace()
        .last()
        .unwrap_or("")
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '\u{2019}')
        .to_lowercase()
}

fn ends_with_non_terminal(s: &str) -> bool {
    let last_raw = s.split_whitespace().last().unwrap_or("");
    let trimmed = last_raw.trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | ':'));
    // Keep "Plan A." or state abbreviations like "OR." as terminal.
    if trimmed == "A" || (trimmed.len() >= 2 && trimmed.chars().all(char::is_uppercase)) {
        return false;
    }
    let core = last_word_core(s);
    NON_TERMINAL_END.contains(&core.as_str())
}

fn looks_like_question(s: &str) -> bool {
    let trimmed = s.trim().trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | ':'));
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    if words.len() < 3 {
        return false;
    }
    let first = first_word_core(trimmed);
    let lower = trimmed.to_lowercase();
    if lower.starts_with("want me to ") || lower.starts_with("do you ") || lower.starts_with("can you ") || lower.starts_with("could you ") || lower.starts_with("would you ") {
        return true;
    }
    // Avoid turning "How to build a house" or "What a great day" or "When I get home" into questions.
    let second = words.get(1).map(|w| first_word_core(w)).unwrap_or_default();
    if first == "how" && second == "to" {
        return false;
    }
    if first == "what" && matches!(second.as_str(), "a" | "an") {
        return false;
    }
    if matches!(first.as_str(), "when" | "where" | "while") && matches!(second.as_str(), "i" | "we" | "you" | "he" | "she" | "they" | "it" | "the" | "a") {
        return false;
    }
    if QUESTION_STARTERS.contains(&first.as_str()) {
        // "Is/Are/Do/Can/Would..." followed by a subject is almost always a question.
        return true;
    }
    lower.ends_with(" right") || lower.ends_with(" isn't it") || lower.ends_with(" don't you") || lower.ends_with(" aren't they")
}

/// Capitalize the first alphabetic character of a sentence unless it's a deliberately lowercase
/// technical name (`npm`, `iOS`, etc.).
fn capitalize_start(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() {
        return String::new();
    }
    let first_tok = s.split_whitespace().next().unwrap_or("");
    if crate::vocab::keeps_case(first_tok.trim_end_matches(|c: char| matches!(c, '.' | ',' | '?' | '!'))) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut done = false;
    for c in s.chars() {
        if !done && c.is_alphabetic() {
            out.extend(c.to_uppercase());
            done = true;
        } else {
            out.push(c);
        }
    }
    out
}

/// Lowercase the leading character of a continuation phrase unless it is a pronoun ("I", "I'm"...)
/// an acronym ("API", "SQL", "HTTP"), or a known capitalized term.
fn lowercase_continuation(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() {
        return String::new();
    }
    let first_word = s.split_whitespace().next().unwrap_or("");
    let letters: String = first_word.chars().filter(|c| c.is_alphabetic()).collect();
    if letters == "I" || first_word.starts_with("I'") || first_word.starts_with("I\u{2019}") {
        return s.to_string();
    }
    if letters.len() >= 2 && letters.chars().all(|c| c.is_uppercase()) {
        return s.to_string();
    }
    if first_word.chars().skip(1).any(char::is_uppercase) {
        return s.to_string();
    }
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_uppercase() => {
            let mut out = String::with_capacity(s.len());
            for lc in c.to_lowercase() {
                out.push(lc);
            }
            out.push_str(chars.as_str());
            out
        }
        _ => s.to_string(),
    }
}

fn end_punct(s: &str) -> char {
    if looks_like_question(s) { '?' } else { '.' }
}

/// Render finalized phrases plus an optional active interim hypothesis into properly capitalized
/// and punctuated live dictation text.
fn render_live_sequence(phrases: &[LocalPhrase], interim: Option<&LiveInterim>) -> String {
    let mut out = String::new();
    let mut prev_end_sample: usize = 0;
    let mut prev_punctuated = false;
    let mut prev_word_count: usize = 0;

    for (idx, phrase) in phrases.iter().enumerate() {
        let cur = phrase.text.trim();
        if cur.is_empty() {
            continue;
        }
        let is_last_overall = idx + 1 == phrases.len() && interim.is_none();
        if out.is_empty() {
            let mut first = capitalize_start(cur);
            if is_last_overall && !phrase.engine_punctuated && !first.ends_with(['.', '?', '!', ':', ';', ',']) && !ends_with_non_terminal(&first) && first.split_whitespace().count() >= 3 {
                first.push(end_punct(&first));
            }
            out = first;
            prev_end_sample = phrase.end_sample;
            prev_punctuated = phrase.engine_punctuated;
            prev_word_count = cur.split_whitespace().count();
            continue;
        }

        let gap_ms = if phrase.start_sample > 0 && prev_end_sample > 0 {
            phrase.start_sample.saturating_sub(prev_end_sample) as u64 * 1000 / 16_000
        } else {
            0
        };

        append_next_piece(&mut out, cur, gap_ms, prev_punctuated, prev_word_count, false);
        if is_last_overall && !phrase.engine_punctuated && !out.ends_with(['.', '?', '!', ':', ';', ',']) && !ends_with_non_terminal(&out) && cur.split_whitespace().count() >= 3 {
            let tail_sentence = last_sentence_slice(&out).to_string();
            out.push(end_punct(&tail_sentence));
        }
        prev_end_sample = phrase.end_sample;
        prev_punctuated = phrase.engine_punctuated;
        prev_word_count = cur.split_whitespace().count();
    }

    if let Some(it) = interim {
        let cur = it.text.trim();
        if !cur.is_empty() {
            // While a phrase is still being spoken, trim a trailing period/comma on the active
            // interim fragment only if it isn't a question/exclamation, so dots don't flicker mid-word.
            let live_cur = cur.trim_end_matches(|c| matches!(c, '.' | ','));
            let live_cur = if live_cur.is_empty() { cur } else { live_cur };
            if out.is_empty() {
                out = capitalize_start(live_cur);
            } else {
                let gap_ms = if it.start_sample > 0 && prev_end_sample > 0 {
                    it.start_sample.saturating_sub(prev_end_sample) as u64 * 1000 / 16_000
                } else {
                    0
                };
                append_next_piece(&mut out, live_cur, gap_ms, prev_punctuated, prev_word_count, true);
            }
        }
    }

    out
}

fn last_sentence_slice(s: &str) -> &str {
    for (i, c) in s.char_indices().rev() {
        if matches!(c, '.' | '?' | '!' | '\n') {
            return s[i + c.len_utf8()..].trim();
        }
    }
    s.trim()
}

fn append_next_piece(out: &mut String, cur: &str, gap_ms: u64, prev_punctuated: bool, prev_word_count: usize, cur_is_interim: bool) {
    let prev_ends_strong = out.ends_with(['?', '!']);
    let prev_ends_period = out.ends_with('.');
    let prev_non_term = ends_with_non_terminal(out);
    let next_first = first_word_core(cur);
    let next_is_continuer = CLAUSE_CONTINUERS.contains(&next_first.as_str());
    let next_is_opener = SENTENCE_OPENERS.contains(&next_first.as_str());

    if prev_ends_strong {
        out.push(' ');
        out.push_str(&capitalize_start(cur));
        return;
    }

    if prev_ends_period {
        if prev_non_term {
            // Speech engine put a period after a word that cannot end a sentence ("capable of. Removing").
            out.pop();
            out.push(' ');
            out.push_str(&lowercase_continuation(cur));
        } else if !prev_punctuated && next_is_continuer && gap_ms < 750 {
            // Unpunctuated engine pause followed by a clause continuer.
            out.pop();
            if gap_ms >= 300 && COMMA_CONTINUERS.contains(&next_first.as_str()) {
                out.push(',');
            }
            out.push(' ');
            out.push_str(&lowercase_continuation(cur));
        } else {
            // Real sentence boundary (Deepgram / OpenRouter chunk / clear pause): preserve the period!
            out.push(' ');
            out.push_str(&capitalize_start(cur));
        }
        return;
    }

    // Previous phrase had no terminal punctuation (typical for SAPI 5 / WinRT).
    if out.ends_with([',', ';', ':']) {
        out.push(' ');
        out.push_str(&lowercase_continuation(cur));
        return;
    }

    if prev_non_term {
        out.push(' ');
        out.push_str(&lowercase_continuation(cur));
        return;
    }

    let prev_sentence = last_sentence_slice(out).to_string();
    let prev_len = prev_sentence.split_whitespace().count().max(prev_word_count);

    // Decide whether this boundary starts a new sentence or continues the current sentence.
    let start_new_sentence = if next_is_continuer {
        gap_ms >= 800 && prev_len >= 4
    } else if next_is_opener {
        prev_len >= 3 && (gap_ms >= 320 || gap_ms == 0)
    } else {
        gap_ms >= 650 && prev_len >= 3
    };

    if start_new_sentence {
        out.push(end_punct(&prev_sentence));
        out.push(' ');
        out.push_str(&capitalize_start(cur));
    } else {
        let add_comma = !cur_is_interim && (gap_ms >= 140 || (COMMA_CONTINUERS.contains(&next_first.as_str()) && prev_len >= 5));
        if add_comma && !out.ends_with([',', ';', ':']) {
            out.push(',');
        }
        out.push(' ');
        out.push_str(&lowercase_continuation(cur));
    }
}

/// Join finalized speech phrases and an active interim hypothesis into properly capitalized and
/// punctuated live dictation text.
#[cfg(test)]
pub fn join_live_phrases(committed: &[String], interim: &str) -> String {
    let phrases: Vec<LocalPhrase> = committed
        .iter()
        .filter(|s| !s.trim().is_empty())
        .map(|s| LocalPhrase {
            text: s.trim().to_string(),
            start_sample: 0,
            end_sample: 0,
            engine_punctuated: s.trim().ends_with(['.', '?', '!']),
        })
        .collect();
    let it = (!interim.trim().is_empty()).then(|| LiveInterim {
        text: interim.trim().to_string(),
        start_sample: 0,
        end_sample: 0,
    });
    render_live_sequence(&phrases, it.as_ref())
}

// ---------------------------------------------------------------------------------------------
// Windows Speech dispatcher: WinRT (if privacy accepted & default mic) -> Offline SAPI 5
// ---------------------------------------------------------------------------------------------

/// Read-only check of Windows' Online Speech Recognition privacy toggle (`HasAccepted == 1`).
/// When off (Windows 11 default), WinRT `SpeechRecognizer::CompileConstraintsAsync` always fails
/// with `0x80045509` after ~200–1500 ms, so checking first lets us jump straight to offline SAPI 5.
fn windows_online_speech_accepted() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

    let mut val: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Speech_OneCore\\Settings\\OnlineSpeechPrivacy"),
            w!("HasAccepted"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut val as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    status.is_ok() && val == 1
}

fn spawn_windows_speech(
    audio: Audio,
    language: String,
    uses_default_mic: bool,
    stop: Arc<AtomicBool>,
    buffer: Arc<Mutex<LiveBuffer>>,
    on_text: Arc<dyn Fn(String) + Send + Sync>,
) {
    let _ = std::thread::Builder::new().name("vellum-live-speech".into()).spawn(move || {
        if stop.load(Ordering::Acquire) {
            return;
        }
        // Only try WinRT SpeechRecognizer when Online Speech privacy is accepted and the user is
        // recording from the default mic (WinRT cannot bind to a custom input device or pre-roll).
        if uses_default_mic && windows_online_speech_accepted() {
            match run_winrt_speech(&language, &stop, &buffer, &on_text) {
                Ok(()) => return,
                Err(e) => {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    log::info!("Windows WinRT live speech unavailable ({e}); using offline SAPI 5");
                }
            }
        }
        if stop.load(Ordering::Acquire) {
            return;
        }
        let source: Arc<dyn PcmSource> = Arc::new(LiveAudioSource(audio));
        if let Err(e) = run_sapi_speech(source, &stop, &buffer, &on_text) {
            if !stop.load(Ordering::Acquire) {
                log::info!("Windows SAPI 5 live speech preview skipped: {e}");
            }
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Offline Win32 SAPI 5 (SpInprocRecognizer fed directly from Vellum's 16 kHz Audio PCM stream)
// ---------------------------------------------------------------------------------------------

trait PcmSource: Send + Sync {
    fn len16(&self) -> usize;
    fn segment16(&self, a: usize, b: usize) -> Vec<i16>;
    fn eof(&self) -> bool {
        false
    }
}

struct LiveAudioSource(Audio);

impl PcmSource for LiveAudioSource {
    fn len16(&self) -> usize {
        self.0.len16()
    }
    fn segment16(&self, a: usize, b: usize) -> Vec<i16> {
        self.0.segment16(a, b)
    }
}

/// `SPDFID_WaveFormatEx` (`{C31ADBAE-527F-4FF5-A230-F62BB61FF70C}`) from `sapi.h`.
const SPDFID_WAVE_FORMAT_EX: windows::core::GUID = windows::core::GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);

/// 250 ms of virtual leading digital silence served immediately at stream start so SAPI 5's
/// background-noise VAD locks on frame 0 even when speech begins at sample 0 with zero pre-roll.
const LEADING_SILENCE_SAMPLES: usize = (crate::audio::TARGET_RATE as usize) / 4;

/// `SPFEI(event)` macro from `sapi.h`: combines the event bit with `SPFEI_FLAGCHECK`.
const fn spfei(event: windows::Win32::Media::Speech::SPEVENTENUM) -> u64 {
    const FLAGCHECK: u64 = (1u64 << 30) | (1u64 << 33);
    (1u64 << (event.0 as u32)) | FLAGCHECK
}

/// Live 16 kHz mono 16-bit PCM stream implementing SAPI 5's `ISpAudio` (`ISpStreamFormat` ->
/// `IStream`) over Vellum's recording buffer via a hand-built COM vtable (avoiding `windows-core`
/// version clashes with WebView2). Implementing `ISpAudio` tells SAPI this is a real-time live
/// microphone stream rather than a file, so it consumes 20–50 ms frames continuously with zero
/// multi-second initial read buffering, zero microphone contention, and full 400 ms pre-roll.
#[repr(C)]
struct AudioSpStream {
    vtable: *const windows::Win32::Media::Speech::ISpAudio_Vtbl,
    ref_count: std::sync::atomic::AtomicU32,
    source: Arc<dyn PcmSource>,
    stop: Arc<AtomicBool>,
    cursor: AtomicUsize,
    state: std::sync::atomic::AtomicI32,
    notify_bytes: std::sync::atomic::AtomicU32,
    volume: std::sync::atomic::AtomicU32,
    buf_info: Mutex<windows::Win32::Media::Speech::SPAUDIOBUFFERINFO>,
    event: windows::Win32::Foundation::HANDLE,
}

impl Drop for AudioSpStream {
    fn drop(&mut self) {
        if !self.event.is_invalid() {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.event);
            }
        }
    }
}

impl AudioSpStream {
    const VTABLE: windows::Win32::Media::Speech::ISpAudio_Vtbl = windows::Win32::Media::Speech::ISpAudio_Vtbl {
        base__: windows::Win32::Media::Speech::ISpStreamFormat_Vtbl {
            base__: windows::Win32::System::Com::IStream_Vtbl {
                base__: windows::Win32::System::Com::ISequentialStream_Vtbl {
                    base__: windows::core::IUnknown_Vtbl {
                        QueryInterface: Self::query_interface,
                        AddRef: Self::add_ref,
                        Release: Self::release,
                    },
                    Read: Self::read,
                    Write: Self::write,
                },
                Seek: Self::seek,
                SetSize: Self::set_size,
                CopyTo: Self::copy_to,
                Commit: Self::commit,
                Revert: Self::revert,
                LockRegion: Self::lock_region,
                UnlockRegion: Self::unlock_region,
                Stat: Self::stat,
                Clone: Self::clone_stream,
            },
            GetFormat: Self::get_format,
        },
        SetState: Self::set_state,
        SetFormat: Self::set_format,
        GetStatus: Self::get_status,
        SetBufferInfo: Self::set_buffer_info,
        GetBufferInfo: Self::get_buffer_info,
        GetDefaultFormat: Self::get_default_format,
        EventHandle: Self::event_handle,
        GetVolumeLevel: Self::get_volume_level,
        SetVolumeLevel: Self::set_volume_level,
        GetBufferNotifySize: Self::get_buffer_notify_size,
        SetBufferNotifySize: Self::set_buffer_notify_size,
    };

    fn create(source: Arc<dyn PcmSource>, stop: Arc<AtomicBool>) -> windows::Win32::Media::Speech::ISpAudio {
        use windows::core::Interface;
        use windows::Win32::Media::Speech::{SPAUDIOBUFFERINFO, SPAS_CLOSED};
        use windows::Win32::System::Threading::CreateEventW;
        // Manual-reset event kept signaled; `get_status`/`read` pace on 8 ms sleeps when no new
        // audio samples have arrived yet, so SAPI neither busy-spins nor deadlocks waiting on a
        // separate notification thread.
        let event = unsafe { CreateEventW(None, true, true, None).unwrap_or_default() };
        let boxed = Box::new(Self {
            vtable: &Self::VTABLE,
            ref_count: std::sync::atomic::AtomicU32::new(1),
            source,
            stop,
            cursor: AtomicUsize::new(0),
            state: std::sync::atomic::AtomicI32::new(SPAS_CLOSED.0),
            notify_bytes: std::sync::atomic::AtomicU32::new(1600), // 50 ms at 16 kHz mono 16-bit
            volume: std::sync::atomic::AtomicU32::new(10_000),
            buf_info: Mutex::new(SPAUDIOBUFFERINFO { ulMsMinNotification: 40, ulMsBufferSize: 500, ulMsEventBias: 0 }),
            event,
        });
        unsafe { windows::Win32::Media::Speech::ISpAudio::from_raw(Box::into_raw(boxed) as *mut c_void) }
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        iid: *const windows::core::GUID,
        interface: *mut *mut c_void,
    ) -> windows::core::HRESULT {
        use windows::core::{IUnknown, Interface};
        use windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, S_OK};
        use windows::Win32::Media::Speech::{ISpAudio, ISpStreamFormat};
        use windows::Win32::System::Com::{ISequentialStream, IStream};
        if interface.is_null() || iid.is_null() {
            return E_POINTER;
        }
        let id = *iid;
        if id == IUnknown::IID
            || id == ISequentialStream::IID
            || id == IStream::IID
            || id == ISpStreamFormat::IID
            || id == ISpAudio::IID
        {
            Self::add_ref(this);
            *interface = this;
            S_OK
        } else {
            *interface = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        let me = &*(this as *const Self);
        me.ref_count.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let me = &*(this as *const Self);
        let prev = me.ref_count.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this as *mut Self));
            0
        } else {
            prev - 1
        }
    }

    fn total_len16(&self) -> usize {
        LEADING_SILENCE_SAMPLES + self.source.len16()
    }

    unsafe extern "system" fn read(this: *mut c_void, pv: *mut c_void, cb: u32, pcbread: *mut u32) -> windows::core::HRESULT {
        use windows::Win32::Foundation::{E_POINTER, S_OK};
        if pv.is_null() {
            return E_POINTER;
        }
        let me = &*(this as *const Self);
        let max_samples = (cb as usize) / 2;
        if max_samples == 0 {
            if !pcbread.is_null() {
                *pcbread = 0;
            }
            return S_OK;
        }
        // As a live `ISpAudio` device, serve virtual leading silence seamlessly followed by real
        // 20–50 ms audio chunks without returning an artificial short read across the silence seam.
        loop {
            if me.stop.load(Ordering::Acquire) {
                if !pcbread.is_null() {
                    *pcbread = 0;
                }
                return S_OK;
            }
            let mut cur = me.cursor.load(Ordering::Acquire);
            let mut written_samples = 0usize;
            let dst = pv as *mut u8;
            if cur < LEADING_SILENCE_SAMPLES {
                let take = (LEADING_SILENCE_SAMPLES - cur).min(max_samples);
                std::ptr::write_bytes(dst, 0, take * 2);
                cur += take;
                written_samples += take;
            }
            if written_samples < max_samples && cur >= LEADING_SILENCE_SAMPLES {
                let src_cur = cur - LEADING_SILENCE_SAMPLES;
                let avail = me.source.len16();
                if avail > src_cur {
                    let take = (avail - src_cur).min(max_samples - written_samples);
                    let pcm = me.source.segment16(src_cur, src_cur + take);
                    if !pcm.is_empty() {
                        std::ptr::copy_nonoverlapping(pcm.as_ptr() as *const u8, dst.add(written_samples * 2), pcm.len() * 2);
                        cur += pcm.len();
                        written_samples += pcm.len();
                    }
                }
            }
            if written_samples > 0 {
                if !pcbread.is_null() {
                    *pcbread = (written_samples * 2) as u32;
                }
                me.cursor.store(cur, Ordering::Release);
                return S_OK;
            }
            if me.source.eof() {
                if !pcbread.is_null() {
                    *pcbread = 0;
                }
                return S_OK;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    unsafe extern "system" fn write(_this: *mut c_void, _pv: *const c_void, _cb: u32, pcbwritten: *mut u32) -> windows::core::HRESULT {
        if !pcbwritten.is_null() {
            *pcbwritten = 0;
        }
        windows::Win32::Foundation::STG_E_ACCESSDENIED
    }

    unsafe extern "system" fn seek(
        this: *mut c_void,
        dlibmove: i64,
        dworigin: windows::Win32::System::Com::STREAM_SEEK,
        plibnewposition: *mut u64,
    ) -> windows::core::HRESULT {
        use windows::Win32::Foundation::{STG_E_INVALIDFUNCTION, S_OK};
        use windows::Win32::System::Com::{STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET};
        let me = &*(this as *const Self);
        let new_bytes: u64 = match dworigin {
            STREAM_SEEK_CUR if dlibmove == 0 => (me.cursor.load(Ordering::Acquire) as u64) * 2,
            STREAM_SEEK_SET if dlibmove >= 0 => {
                let target_samples = (dlibmove as usize) / 2;
                let clamped = target_samples.min(me.total_len16());
                me.cursor.store(clamped, Ordering::Release);
                (clamped as u64) * 2
            }
            STREAM_SEEK_END if dlibmove == 0 => (me.total_len16() as u64) * 2,
            _ => return STG_E_INVALIDFUNCTION,
        };
        if !plibnewposition.is_null() {
            *plibnewposition = new_bytes;
        }
        S_OK
    }

    unsafe extern "system" fn set_size(_this: *mut c_void, _libnewsize: u64) -> windows::core::HRESULT {
        windows::Win32::Foundation::E_NOTIMPL
    }

    unsafe extern "system" fn copy_to(
        _this: *mut c_void,
        _pstm: *mut c_void,
        _cb: u64,
        _pcbread: *mut u64,
        _pcbwritten: *mut u64,
    ) -> windows::core::HRESULT {
        windows::Win32::Foundation::E_NOTIMPL
    }

    unsafe extern "system" fn commit(_this: *mut c_void, _grfcommitflags: u32) -> windows::core::HRESULT {
        windows::Win32::Foundation::S_OK
    }

    unsafe extern "system" fn revert(_this: *mut c_void) -> windows::core::HRESULT {
        windows::Win32::Foundation::S_OK
    }

    unsafe extern "system" fn lock_region(_this: *mut c_void, _liboffset: u64, _cb: u64, _dwlocktype: u32) -> windows::core::HRESULT {
        windows::Win32::Foundation::E_NOTIMPL
    }

    unsafe extern "system" fn unlock_region(_this: *mut c_void, _liboffset: u64, _cb: u64, _dwlocktype: u32) -> windows::core::HRESULT {
        windows::Win32::Foundation::E_NOTIMPL
    }

    unsafe extern "system" fn stat(
        this: *mut c_void,
        pstatstg: *mut windows::Win32::System::Com::STATSTG,
        _grfstatflag: u32,
    ) -> windows::core::HRESULT {
        let me = &*(this as *const Self);
        if !pstatstg.is_null() {
            let mut st: windows::Win32::System::Com::STATSTG = std::mem::zeroed();
            st.r#type = windows::Win32::System::Com::STGTY_STREAM.0 as u32;
            st.cbSize = (me.cursor.load(Ordering::Acquire) as u64) * 2;
            *pstatstg = st;
        }
        windows::Win32::Foundation::S_OK
    }

    unsafe extern "system" fn clone_stream(_this: *mut c_void, _ppstm: *mut *mut c_void) -> windows::core::HRESULT {
        windows::Win32::Foundation::E_NOTIMPL
    }

    unsafe extern "system" fn get_format(
        _this: *mut c_void,
        pguidformatid: *const windows::core::GUID,
        ppcomemwaveformatex: *mut *mut windows::Win32::Media::Audio::WAVEFORMATEX,
    ) -> windows::core::HRESULT {
        use windows::Win32::Foundation::{E_OUTOFMEMORY, E_POINTER, S_OK};
        use windows::Win32::Media::Audio::{WAVEFORMATEX, WAVE_FORMAT_PCM};
        use windows::Win32::System::Com::CoTaskMemAlloc;
        if ppcomemwaveformatex.is_null() {
            return E_POINTER;
        }
        if !pguidformatid.is_null() {
            *(pguidformatid as *mut windows::core::GUID) = SPDFID_WAVE_FORMAT_EX;
        }
        let ptr = CoTaskMemAlloc(std::mem::size_of::<WAVEFORMATEX>()) as *mut WAVEFORMATEX;
        if ptr.is_null() {
            *ppcomemwaveformatex = std::ptr::null_mut();
            return E_OUTOFMEMORY;
        }
        *ptr = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: crate::audio::TARGET_RATE,
            nAvgBytesPerSec: crate::audio::TARGET_RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        *ppcomemwaveformatex = ptr;
        S_OK
    }

    unsafe extern "system" fn set_state(
        this: *mut c_void,
        new_state: windows::Win32::Media::Speech::SPAUDIOSTATE,
        _reserved: u64,
    ) -> windows::core::HRESULT {
        let me = &*(this as *const Self);
        me.state.store(new_state.0, Ordering::Release);
        windows::Win32::Foundation::S_OK
    }

    unsafe extern "system" fn set_format(
        _this: *mut c_void,
        pguidformatid: *const windows::core::GUID,
        pwaveformatex: *const windows::Win32::Media::Audio::WAVEFORMATEX,
    ) -> windows::core::HRESULT {
        use windows::Win32::Foundation::{E_INVALIDARG, S_OK};
        use windows::Win32::Media::Audio::WAVE_FORMAT_PCM;
        if !pguidformatid.is_null() && *pguidformatid != SPDFID_WAVE_FORMAT_EX {
            return E_INVALIDARG;
        }
        if !pwaveformatex.is_null() {
            let w = &*pwaveformatex;
            if w.wFormatTag != WAVE_FORMAT_PCM as u16
                || w.nChannels != 1
                || w.nSamplesPerSec != crate::audio::TARGET_RATE
                || w.wBitsPerSample != 16
            {
                return E_INVALIDARG;
            }
        }
        S_OK
    }

    unsafe extern "system" fn get_status(
        this: *mut c_void,
        pstatus: *mut windows::Win32::Media::Speech::SPAUDIOSTATUS,
    ) -> windows::core::HRESULT {
        use windows::Win32::Foundation::{E_POINTER, S_OK};
        use windows::Win32::Media::Speech::SPAUDIOSTATE;
        if pstatus.is_null() {
            return E_POINTER;
        }
        let me = &*(this as *const Self);
        let cur = me.cursor.load(Ordering::Acquire);
        let mut avail = me.total_len16();
        if avail <= cur && !me.stop.load(Ordering::Acquire) && !me.source.eof() {
            std::thread::sleep(Duration::from_millis(8));
            avail = me.total_len16();
        }
        let cur_bytes = (cur as u64) * 2;
        let dev_bytes = (avail as u64) * 2;
        let pending = dev_bytes.saturating_sub(cur_bytes).min(u32::MAX as u64) as u32;
        *pstatus = windows::Win32::Media::Speech::SPAUDIOSTATUS {
            cbFreeBuffSpace: 65_536,
            cbNonBlockingIO: pending,
            State: SPAUDIOSTATE(me.state.load(Ordering::Acquire)),
            CurSeekPos: cur_bytes,
            CurDevicePos: dev_bytes,
            dwAudioLevel: 50,
            dwReserved2: 0,
        };
        S_OK
    }

    unsafe extern "system" fn set_buffer_info(
        this: *mut c_void,
        pbuffinfo: *const windows::Win32::Media::Speech::SPAUDIOBUFFERINFO,
    ) -> windows::core::HRESULT {
        if !pbuffinfo.is_null() {
            let me = &*(this as *const Self);
            *me.buf_info.lock() = *pbuffinfo;
        }
        windows::Win32::Foundation::S_OK
    }

    unsafe extern "system" fn get_buffer_info(
        this: *mut c_void,
        pbuffinfo: *mut windows::Win32::Media::Speech::SPAUDIOBUFFERINFO,
    ) -> windows::core::HRESULT {
        use windows::Win32::Foundation::{E_POINTER, S_OK};
        if pbuffinfo.is_null() {
            return E_POINTER;
        }
        let me = &*(this as *const Self);
        *pbuffinfo = *me.buf_info.lock();
        S_OK
    }

    unsafe extern "system" fn get_default_format(
        this: *mut c_void,
        pformatid: *mut windows::core::GUID,
        ppcomemwaveformatex: *mut *mut windows::Win32::Media::Audio::WAVEFORMATEX,
    ) -> windows::core::HRESULT {
        Self::get_format(this, pformatid as *const windows::core::GUID, ppcomemwaveformatex)
    }

    unsafe extern "system" fn event_handle(this: *mut c_void) -> windows::Win32::Foundation::HANDLE {
        let me = &*(this as *const Self);
        me.event
    }

    unsafe extern "system" fn get_volume_level(this: *mut c_void, plevel: *mut u32) -> windows::core::HRESULT {
        if !plevel.is_null() {
            let me = &*(this as *const Self);
            *plevel = me.volume.load(Ordering::Acquire);
        }
        windows::Win32::Foundation::S_OK
    }

    unsafe extern "system" fn set_volume_level(this: *mut c_void, level: u32) -> windows::core::HRESULT {
        let me = &*(this as *const Self);
        me.volume.store(level, Ordering::Release);
        windows::Win32::Foundation::S_OK
    }

    unsafe extern "system" fn get_buffer_notify_size(this: *mut c_void, pcbsize: *mut u32) -> windows::core::HRESULT {
        if !pcbsize.is_null() {
            let me = &*(this as *const Self);
            *pcbsize = me.notify_bytes.load(Ordering::Acquire);
        }
        windows::Win32::Foundation::S_OK
    }

    unsafe extern "system" fn set_buffer_notify_size(this: *mut c_void, cbsize: u32) -> windows::core::HRESULT {
        let me = &*(this as *const Self);
        me.notify_bytes.store(cbsize.max(320), Ordering::Release);
        windows::Win32::Foundation::S_OK
    }
}

struct ComGuard;
impl Drop for ComGuard {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

fn run_sapi_speech(
    source: Arc<dyn PcmSource>,
    stop: &Arc<AtomicBool>,
    buffer: &Arc<Mutex<LiveBuffer>>,
    on_text: &Arc<dyn Fn(String) + Send + Sync>,
) -> windows::core::Result<()> {
    use windows::core::{w, IUnknown, Interface, PCWSTR, PWSTR};
    use windows::Win32::Media::Speech::{
        ISpAudio, ISpRecoResult, ISpRecognizer, SpInprocRecognizer, SPEI_END_SR_STREAM, SPEI_HYPOTHESIS,
        SPEI_RECOGNITION, SPET_LPARAM_IS_OBJECT, SPET_LPARAM_IS_POINTER, SPET_LPARAM_IS_STRING, SPET_LPARAM_IS_TOKEN,
        SPEVENT, SPLO_STATIC, SPRST_ACTIVE, SPRST_INACTIVE_WITH_PURGE, SPRS_ACTIVE, SPRS_INACTIVE,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let _com = ComGuard;

    if stop.load(Ordering::Acquire) {
        return Ok(());
    }

    unsafe {
        let recognizer: ISpRecognizer = CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_INPROC_SERVER)?;
        // Snappy phrase finalization without cutting off normal mid-sentence breaths.
        let _ = recognizer.SetPropertyNum(w!("ResponseSpeed"), 100);
        let _ = recognizer.SetPropertyNum(w!("ComplexResponseSpeed"), 300);

        let stream_audio: ISpAudio = AudioSpStream::create(source, stop.clone());
        let stream_unk: IUnknown = stream_audio.cast()?;
        recognizer.SetInput(&stream_unk, true)?;

        let context = recognizer.CreateRecoContext()?;
        let interest = spfei(SPEI_HYPOTHESIS) | spfei(SPEI_RECOGNITION) | spfei(SPEI_END_SR_STREAM);
        context.SetInterest(interest, interest)?;
        context.SetNotifyWin32Event()?;

        let grammar = context.CreateGrammar(1)?;
        grammar.LoadDictation(PCWSTR::null(), SPLO_STATIC)?;
        grammar.SetDictationState(SPRS_ACTIVE)?;
        recognizer.SetRecoState(SPRST_ACTIVE)?;

        let mut ended = false;
        while !stop.load(Ordering::Acquire) && !ended {
            let _ = context.WaitForNotifyEvent(25);
            loop {
                let mut events = [SPEVENT::default(); 8];
                let mut fetched: u32 = 0;
                if context.GetEvents(events.len() as u32, events.as_mut_ptr(), &mut fetched).is_err() || fetched == 0 {
                    break;
                }
                for ev in &events[..fetched as usize] {
                    let eid = ev._bitfield & 0xFFFF;
                    let lparam_type = (ev._bitfield >> 16) & 0xFFFF;

                    if (eid == SPEI_HYPOTHESIS.0 || eid == SPEI_RECOGNITION.0)
                        && lparam_type == SPET_LPARAM_IS_OBJECT.0
                        && ev.lParam.0 != 0
                    {
                        let res = ISpRecoResult::from_raw(ev.lParam.0 as *mut c_void);
                        if !stop.load(Ordering::Acquire) {
                            let mut text_ptr = PWSTR::null();
                            let text = if res.GetText(0xFFFF_FFFF, 0xFFFF_FFFF, true, &mut text_ptr, None).is_ok() && !text_ptr.is_null() {
                                let s = text_ptr.to_string().unwrap_or_default();
                                CoTaskMemFree(Some(text_ptr.0 as *const c_void));
                                s
                            } else {
                                String::new()
                            };
                            let (start_sample, end_sample) = match res.GetPhrase() {
                                Ok(p) if !p.is_null() => {
                                    let pos = (*p).Base.ullAudioStreamPosition;
                                    let len = (*p).Base.ulAudioSizeBytes as u64;
                                    CoTaskMemFree(Some(p as *const c_void));
                                    let s0 = ((pos / 2) as usize).saturating_sub(LEADING_SILENCE_SAMPLES);
                                    let s1 = ((pos.saturating_add(len) / 2) as usize).saturating_sub(LEADING_SILENCE_SAMPLES);
                                    (s0, s1)
                                }
                                _ => (0, 0),
                            };
                            if !text.trim().is_empty() {
                                let next = {
                                    let mut buf = buffer.lock();
                                    if eid == SPEI_RECOGNITION.0 {
                                        buf.push_final(text, start_sample, end_sample, false);
                                    } else {
                                        buf.set_interim(text, start_sample, end_sample);
                                    }
                                    buf.render_if_changed()
                                };
                                if let Some(rendered) = next {
                                    on_text(rendered);
                                }
                            }
                        }
                    } else {
                        if eid == SPEI_END_SR_STREAM.0 {
                            ended = true;
                        }
                        // Release any owned lParam payload to prevent COM/heap leaks.
                        if ev.lParam.0 != 0 {
                            if lparam_type == SPET_LPARAM_IS_OBJECT.0 || lparam_type == SPET_LPARAM_IS_TOKEN.0 {
                                let _ = IUnknown::from_raw(ev.lParam.0 as *mut c_void);
                            } else if lparam_type == SPET_LPARAM_IS_POINTER.0 || lparam_type == SPET_LPARAM_IS_STRING.0 {
                                CoTaskMemFree(Some(ev.lParam.0 as *const c_void));
                            }
                        }
                    }
                }
            }
        }

        // Unblock any pending Read() before tearing down the recognizer.
        stop.store(true, Ordering::Release);
        let _ = grammar.SetDictationState(SPRS_INACTIVE);
        let _ = recognizer.SetRecoState(SPRST_INACTIVE_WITH_PURGE);
        let _ = recognizer.SetInput(None, false);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Windows 11 native WinRT SpeechRecognizer (when Online Speech privacy is accepted)
// ---------------------------------------------------------------------------------------------

fn run_winrt_speech(
    language: &str,
    stop: &Arc<AtomicBool>,
    buffer: &Arc<Mutex<LiveBuffer>>,
    on_text: &Arc<dyn Fn(String) + Send + Sync>,
) -> windows::core::Result<()> {
    use windows::Foundation::TypedEventHandler;
    use windows::Globalization::Language;
    use windows::Media::SpeechRecognition::{
        SpeechContinuousRecognitionResultGeneratedEventArgs, SpeechContinuousRecognitionSession,
        SpeechRecognitionHypothesisGeneratedEventArgs, SpeechRecognizer,
    };
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let _com = ComGuard;

    if stop.load(Ordering::Acquire) {
        return Ok(());
    }

    let recognizer = if language != "auto" && !language.trim().is_empty() {
        Language::CreateLanguage(&windows::core::HSTRING::from(language))
            .ok()
            .and_then(|lang| SpeechRecognizer::Create(&lang).ok())
            .map(Ok)
            .unwrap_or_else(SpeechRecognizer::new)?
    } else {
        SpeechRecognizer::new()?
    };

    let compiled = recognizer.CompileConstraintsAsync()?.get()?;
    if compiled.Status()?.0 != 0 {
        let _ = recognizer.Close();
        return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL));
    }
    if stop.load(Ordering::Acquire) {
        let _ = recognizer.Close();
        return Ok(());
    }

    let hyp_buf = buffer.clone();
    let hyp_stop = stop.clone();
    let hyp_cb = on_text.clone();
    let hyp_token = recognizer.HypothesisGenerated(&TypedEventHandler::<SpeechRecognizer, SpeechRecognitionHypothesisGeneratedEventArgs>::new(
        move |_sender, args| {
            if hyp_stop.load(Ordering::Acquire) {
                return Ok(());
            }
            if let Some(args) = args {
                if let Ok(h) = args.Hypothesis() {
                    if let Ok(text) = h.Text() {
                        let interim = text.to_string_lossy();
                        let next = {
                            let mut b = hyp_buf.lock();
                            b.set_interim(interim, 0, 0);
                            b.render_if_changed()
                        };
                        if let Some(rendered) = next {
                            hyp_cb(rendered);
                        }
                    }
                }
            }
            Ok(())
        },
    ))?;

    let session = recognizer.ContinuousRecognitionSession()?;
    let res_buf = buffer.clone();
    let res_stop = stop.clone();
    let res_cb = on_text.clone();
    let res_token = session.ResultGenerated(&TypedEventHandler::<
        SpeechContinuousRecognitionSession,
        SpeechContinuousRecognitionResultGeneratedEventArgs,
    >::new(move |_sender, args| {
        if res_stop.load(Ordering::Acquire) {
            return Ok(());
        }
        if let Some(args) = args {
            if let Ok(res) = args.Result() {
                if let Ok(text) = res.Text() {
                    let phrase = text.to_string_lossy();
                    if !phrase.trim().is_empty() {
                        let next = {
                            let mut b = res_buf.lock();
                            b.push_final(phrase, 0, 0, false);
                            b.render_if_changed()
                        };
                        if let Some(rendered) = next {
                            res_cb(rendered);
                        }
                    }
                }
            }
        }
        Ok(())
    }))?;

    session.StartAsync()?.get()?;

    while !stop.load(Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(30));
    }

    let _ = session.CancelAsync().and_then(|op| op.get());
    let _ = session.RemoveResultGenerated(res_token);
    let _ = recognizer.RemoveHypothesisGenerated(hyp_token);
    let _ = recognizer.Close();
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Deepgram Nova-3 real-time WebSocket streaming (BYOK, zero extra crate dependencies)
// ---------------------------------------------------------------------------------------------

fn encode_ws_frame(opcode: u8, payload: &[u8], mask_key: [u8; 4]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x80 | (opcode & 0x0f));
    let len = payload.len();
    if len < 126 {
        frame.push(0x80 | (len as u8));
    } else if len <= 65535 {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    frame.extend_from_slice(&mask_key);
    for (i, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask_key[i & 3]);
    }
    frame
}

async fn read_ws_frame<R: AsyncRead + Unpin>(r: &mut R) -> Result<(u8, Vec<u8>), String> {
    let mut hdr = [0u8; 2];
    r.read_exact(&mut hdr).await.map_err(|e| e.to_string())?;
    let opcode = hdr[0] & 0x0f;
    let masked = (hdr[1] & 0x80) != 0;
    let mut len = (hdr[1] & 0x7f) as u64;
    if len == 126 {
        let mut b = [0u8; 2];
        r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
        len = u16::from_be_bytes(b) as u64;
    } else if len == 127 {
        let mut b = [0u8; 8];
        r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
        len = u64::from_be_bytes(b);
    }
    if len > 2 * 1024 * 1024 {
        return Err("WebSocket frame too large".into());
    }
    let mask = if masked {
        let mut m = [0u8; 4];
        r.read_exact(&mut m).await.map_err(|e| e.to_string())?;
        Some(m)
    } else {
        None
    };
    let mut payload = vec![0u8; len as usize];
    if len > 0 {
        r.read_exact(&mut payload).await.map_err(|e| e.to_string())?;
    }
    if let Some(m) = mask {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= m[i & 3];
        }
    }
    Ok((opcode, payload))
}

fn pseudo_mask(seq: u64) -> [u8; 4] {
    let v = (seq.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 32) as u32;
    v.to_le_bytes()
}

fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

async fn run_deepgram(
    audio: Audio,
    key: String,
    language: String,
    keyterms: Vec<String>,
    stop: Arc<AtomicBool>,
    buffer: Arc<Mutex<LiveBuffer>>,
    on_text: Arc<dyn Fn(String) + Send + Sync>,
) -> Result<(), String> {
    ensure_rustls_provider();
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let cfg = ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(cfg));

    let tcp = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(("api.deepgram.com", 443)))
        .await
        .map_err(|_| "Deepgram connect timed out".to_string())?
        .map_err(|e| format!("Deepgram TCP connect failed: {e}"))?;
    let _ = tcp.set_nodelay(true);
    let server = ServerName::try_from("api.deepgram.com").map_err(|e| e.to_string())?;
    let mut tls = tokio::time::timeout(Duration::from_secs(5), connector.connect(server, tcp))
        .await
        .map_err(|_| "Deepgram TLS timed out".to_string())?
        .map_err(|e| format!("Deepgram TLS failed: {e}"))?;

    let mut path = String::from(
        "/v1/listen?model=nova-3&encoding=linear16&sample_rate=16000&channels=1&interim_results=true&smart_format=true&punctuate=true&endpointing=300",
    );
    if language != "auto" && !language.trim().is_empty() {
        path.push_str("&language=");
        path.push_str(&url_encode_query(language.trim()));
    } else {
        path.push_str("&language=multi");
    }
    for term in keyterms.iter().take(25) {
        let t = term.trim();
        if !t.is_empty() && t.len() <= 40 {
            path.push_str("&keyterm=");
            path.push_str(&url_encode_query(t));
        }
    }

    let nonce_raw = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(42);
    let ws_key = base64::engine::general_purpose::STANDARD.encode(nonce_raw.to_le_bytes());
    let req = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: api.deepgram.com\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {ws_key}\r\n\
         Sec-WebSocket-Version: 13\r\n\
         Authorization: Token {}\r\n\r\n",
        key.trim()
    );
    tls.write_all(req.as_bytes()).await.map_err(|e| e.to_string())?;
    tls.flush().await.map_err(|e| e.to_string())?;

    // Read HTTP 101 Switching Protocols response headers.
    let mut resp = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    while resp.len() < 8192 {
        tls.read_exact(&mut byte).await.map_err(|e| e.to_string())?;
        resp.push(byte[0]);
        if resp.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let status_line = String::from_utf8_lossy(&resp).lines().next().unwrap_or("").to_string();
    if !status_line.contains("101") {
        return Err(format!("Deepgram rejected handshake: {status_line}"));
    }

    let (mut reader, mut writer) = tokio::io::split(tls);
    let stop_r = stop.clone();
    let buf_r = buffer.clone();

    let read_task = tokio::spawn(async move {
        while !stop_r.load(Ordering::Acquire) {
            let Ok((opcode, payload)) = read_ws_frame(&mut reader).await else { break };
            if opcode == 0x8 {
                break;
            }
            if opcode != 0x1 {
                continue;
            }
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(&payload) else { continue };
            if v["type"].as_str() != Some("Results") {
                continue;
            }
            let transcript = v["channel"]["alternatives"][0]["transcript"].as_str().unwrap_or("").trim();
            let is_final = v["is_final"].as_bool().unwrap_or(false);
            if transcript.is_empty() {
                continue;
            }
            let start_sec = v["start"].as_f64().unwrap_or(0.0).max(0.0);
            let dur_sec = v["duration"].as_f64().unwrap_or(0.0).max(0.0);
            let start_sample = (start_sec * crate::audio::TARGET_RATE as f64) as usize;
            let end_sample = ((start_sec + dur_sec) * crate::audio::TARGET_RATE as f64) as usize;
            let next = {
                let mut b = buf_r.lock();
                if is_final {
                    b.push_final(transcript.to_string(), start_sample, end_sample, true);
                } else {
                    b.set_interim(transcript.to_string(), start_sample, end_sample);
                }
                b.render_if_changed()
            };
            if let Some(rendered) = next {
                on_text(rendered);
            }
        }
    });

    // Stream newly captured 16 kHz PCM frames every ~40 ms and flush immediately so words land live.
    let mut cursor: usize = 0;
    let mut seq: u64 = 1;
    let mut interval = tokio::time::interval(Duration::from_millis(40));
    while !stop.load(Ordering::Acquire) {
        interval.tick().await;
        let len = audio.len16();
        if len > cursor {
            let pcm = audio.segment16(cursor, len);
            cursor = len;
            if !pcm.is_empty() {
                let mut bytes = Vec::with_capacity(pcm.len() * 2);
                for s in pcm {
                    bytes.extend_from_slice(&s.to_le_bytes());
                }
                let frame = encode_ws_frame(0x2, &bytes, pseudo_mask(seq));
                seq += 1;
                if writer.write_all(&frame).await.is_err() || writer.flush().await.is_err() {
                    break;
                }
            }
        }
    }

    // Politely close stream.
    let close_msg = encode_ws_frame(0x1, br#"{"type":"CloseStream"}"#, pseudo_mask(seq));
    let _ = writer.write_all(&close_msg).await;
    let close_frame = encode_ws_frame(0x8, &[], pseudo_mask(seq + 1));
    let _ = writer.write_all(&close_frame).await;
    let _ = writer.flush().await;
    read_task.abort();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_real_sentence_periods_and_joins_mid_clause_pauses() {
        // Real completed sentences keep periods and capitalize the next sentence.
        let committed = vec!["Let's ship the update today.".to_string(), "Please check the tests.".to_string()];
        assert_eq!(join_live_phrases(&committed, "Also update the changelog."), "Let's ship the update today. Please check the tests. Also update the changelog");

        // Mid-clause pause after a non-terminal word ("of.") joins without a period.
        let mid = vec!["It is capable of.".to_string()];
        assert_eq!(join_live_phrases(&mid, "Removing fillers"), "It is capable of removing fillers");
    }

    #[test]
    fn infers_sentence_punctuation_and_questions_for_unpunctuated_engines() {
        let mut buf = LiveBuffer::default();
        buf.push_final("it's 11 degrees in Amsterdam right now".into(), 0, 32_000, false);
        assert_eq!(buf.render(), "It's 11 degrees in Amsterdam right now.");

        // Short pause + participle continuation adds a natural comma instead of a broken period.
        buf.push_final("rising to 14 this afternoon".into(), 36_800, 64_000, false);
        assert_eq!(buf.render(), "It's 11 degrees in Amsterdam right now, rising to 14 this afternoon.");

        // Pause + question phrase ends previous sentence with '.' and question with '?'.
        buf.push_final("want me to send it".into(), 76_800, 96_000, false);
        assert_eq!(buf.render(), "It's 11 degrees in Amsterdam right now, rising to 14 this afternoon. Want me to send it?");
    }

    #[test]
    fn live_phrases_keep_pronoun_i_and_acronyms_capitalized() {
        let mid = vec!["I think we should use.".to_string()];
        assert_eq!(join_live_phrases(&mid, "API keys and SQL"), "I think we should use. API keys and SQL");
        let cont = vec!["Looking at the.".to_string()];
        assert_eq!(join_live_phrases(&cont, "API and I'm ready"), "Looking at the API and I'm ready");
    }

    #[test]
    fn live_phrases_preserve_capitalization_after_question_mark() {
        let committed = vec!["Are we ready?".to_string()];
        assert_eq!(join_live_phrases(&committed, "Yes let's ship."), "Are we ready? Yes let's ship");
    }

    #[test]
    fn authoritative_chunk_upgrades_prefix_without_duplicating_live_tail() {
        let mut buf = LiveBuffer::default();
        buf.push_final("your 3:00 with light a move to four".into(), 0, 40_000, false);
        buf.push_final("and I drafted a reply".into(), 42_000, 72_000, false);
        buf.set_interim("want me to send".into(), 82_000, 96_000);

        // OpenRouter chunk 0 finishes for samples 0..76_000 with studio-grade text.
        buf.set_authoritative_chunk(0, 76_000, "Your 3:00 with Maya moved to four, and I drafted a reply.".into());
        assert_eq!(
            buf.render(),
            "Your 3:00 with Maya moved to four, and I drafted a reply. Want me to send"
        );
    }

    #[tokio::test]
    async fn ws_frame_round_trips_small_and_medium_payloads() {
        for len in [0usize, 12, 125, 126, 2048] {
            let data: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            let encoded = encode_ws_frame(0x2, &data, [0x12, 0x34, 0x56, 0x78]);
            let mut cursor = std::io::Cursor::new(encoded);
            let (op, decoded) = read_ws_frame(&mut cursor).await.unwrap();
            assert_eq!(op, 0x2);
            assert_eq!(decoded, data);
        }
    }

    /// End-to-end offline SAPI 5 verification: feeds a real 16 kHz speech WAV through `AudioSpStream`
    /// and verifies word-by-word hypotheses and punctuated finalized phrases arrive with zero
    /// Windows Online Speech privacy opt-in.
    #[test]
    fn sapi_streams_word_by_word_from_pcm_source() {
        let wav_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/assistant/voices/windows.wav");
        let Ok(bytes) = std::fs::read(&wav_path) else {
            return;
        };
        // Parse standard PCM WAV header (`fmt ` + `data` chunks) and resample to 16 kHz mono i16.
        let mut pos = 12usize;
        let mut rate = 16_000u32;
        let mut channels = 1u16;
        let mut pcm_bytes: &[u8] = &[];
        while pos + 8 <= bytes.len() {
            let id = &bytes[pos..pos + 4];
            let len = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
            let body = &bytes[pos + 8..(pos + 8 + len).min(bytes.len())];
            if id == b"fmt " && body.len() >= 16 {
                channels = u16::from_le_bytes(body[2..4].try_into().unwrap());
                rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
            } else if id == b"data" {
                pcm_bytes = body;
                break;
            }
            pos += 8 + len + (len & 1);
        }
        assert!(!pcm_bytes.is_empty());
        let mono_f32: Vec<f32> = pcm_bytes
            .chunks_exact(2 * channels as usize)
            .map(|frame| {
                let mut sum = 0.0f32;
                for c in 0..channels as usize {
                    sum += i16::from_le_bytes([frame[c * 2], frame[c * 2 + 1]]) as f32 / 32768.0;
                }
                sum / channels as f32
            })
            .collect();
        let target_len = (mono_f32.len() as u64 * crate::audio::TARGET_RATE as u64 / rate as u64) as usize;
        let ratio = rate as f64 / crate::audio::TARGET_RATE as f64;
        let samples16: Vec<i16> = (0..target_len)
            .map(|i| {
                let src = ((i as f64) * ratio) as usize;
                let v = mono_f32[src.min(mono_f32.len() - 1)].clamp(-1.0, 1.0);
                (v * 32767.0) as i16
            })
            .collect();

        struct SliceSource(Vec<i16>);
        impl PcmSource for SliceSource {
            fn len16(&self) -> usize {
                self.0.len()
            }
            fn segment16(&self, a: usize, b: usize) -> Vec<i16> {
                self.0[a.min(self.0.len())..b.min(self.0.len())].to_vec()
            }
            fn eof(&self) -> bool {
                true
            }
        }

        let stop = Arc::new(AtomicBool::new(false));
        let buffer = Arc::new(Mutex::new(LiveBuffer::default()));
        let updates = Arc::new(Mutex::new(Vec::<String>::new()));
        let u_cb = updates.clone();
        let on_text: Arc<dyn Fn(String) + Send + Sync> = Arc::new(move |t| {
            u_cb.lock().push(t);
        });

        run_sapi_speech(Arc::new(SliceSource(samples16.clone())), &stop, &buffer, &on_text).expect("SAPI 5 live stream");
        let got = updates.lock();
        assert!(got.len() >= 10, "expected continuous word-by-word updates, got {}: {:?}", got.len(), &*got);
        let final_text = got.last().cloned().unwrap_or_default();
        assert!(final_text.to_lowercase().contains("amsterdam"), "expected 'Amsterdam' in {final_text:?}");
        assert!(final_text.ends_with('?') || final_text.ends_with('.'), "expected sentence punctuation in {final_text:?}");
    }

    /// Simulates a live microphone pushing 20 ms chunks into the buffer incrementally with zero
    /// leading silence in the mic buffer itself, verifying `AudioSpStream`'s virtual silence +
    /// `ISpAudio` real-time streaming delivers word-by-word hypotheses continuously as speech arrives.
    #[test]
    fn sapi_streams_incrementally_as_live_mic_chunks_arrive() {
        let wav_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/assistant/voices/windows.wav");
        let Ok(bytes) = std::fs::read(&wav_path) else {
            return;
        };
        let mut pos = 12usize;
        let mut rate = 16_000u32;
        let mut channels = 1u16;
        let mut pcm_bytes: &[u8] = &[];
        while pos + 8 <= bytes.len() {
            let id = &bytes[pos..pos + 4];
            let len = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
            let body = &bytes[pos + 8..(pos + 8 + len).min(bytes.len())];
            if id == b"fmt " && body.len() >= 16 {
                channels = u16::from_le_bytes(body[2..4].try_into().unwrap());
                rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
            } else if id == b"data" {
                pcm_bytes = body;
                break;
            }
            pos += 8 + len + (len & 1);
        }
        let mono_f32: Vec<f32> = pcm_bytes
            .chunks_exact(2 * channels as usize)
            .map(|frame| {
                let mut sum = 0.0f32;
                for c in 0..channels as usize {
                    sum += i16::from_le_bytes([frame[c * 2], frame[c * 2 + 1]]) as f32 / 32768.0;
                }
                sum / channels as f32
            })
            .collect();
        let target_len = (mono_f32.len() as u64 * crate::audio::TARGET_RATE as u64 / rate as u64) as usize;
        let ratio = rate as f64 / crate::audio::TARGET_RATE as f64;
        // First 4 seconds of raw speech starting at sample 0 (no artificial silence in the mic buffer).
        let samples16: Vec<i16> = (0..target_len.min(64_000))
            .map(|i| {
                let src = ((i as f64) * ratio) as usize;
                (mono_f32[src.min(mono_f32.len() - 1)].clamp(-1.0, 1.0) * 32767.0) as i16
            })
            .collect();

        struct PacedSource {
            buf: Mutex<Vec<i16>>,
            done: AtomicBool,
        }
        impl PcmSource for PacedSource {
            fn len16(&self) -> usize {
                self.buf.lock().len()
            }
            fn segment16(&self, a: usize, b: usize) -> Vec<i16> {
                let g = self.buf.lock();
                g[a.min(g.len())..b.min(g.len())].to_vec()
            }
            fn eof(&self) -> bool {
                self.done.load(Ordering::Acquire)
            }
        }

        let started = std::time::Instant::now();
        let src = Arc::new(PacedSource { buf: Mutex::new(Vec::new()), done: AtomicBool::new(false) });
        let src_feed = src.clone();
        let feeder = std::thread::spawn(move || {
            // Feed 320 samples (20 ms) every 20 ms (real-time 1x mic cadence).
            for chunk in samples16.chunks(320) {
                src_feed.buf.lock().extend_from_slice(chunk);
                std::thread::sleep(Duration::from_millis(20));
            }
            src_feed.done.store(true, Ordering::Release);
        });

        let stop = Arc::new(AtomicBool::new(false));
        let buffer = Arc::new(Mutex::new(LiveBuffer::default()));
        let events = Arc::new(Mutex::new(Vec::<(u128, usize, String)>::new()));
        let ev_cb = events.clone();
        let src_obs = src.clone();
        let on_text: Arc<dyn Fn(String) + Send + Sync> = Arc::new(move |t| {
            ev_cb.lock().push((started.elapsed().as_millis(), src_obs.len16(), t));
        });

        run_sapi_speech(src, &stop, &buffer, &on_text).expect("paced SAPI 5 stream");
        let _ = feeder.join();

        let got = events.lock();
        assert!(got.len() >= 8, "expected continuous word-by-word updates while streaming, got {}", got.len());
        // Verify words arrived steadily in the first 2 seconds (no batching until pause/release).
        let arrived_within_2s = got.iter().filter(|(_, fed, _)| *fed <= 32_000).count();
        assert!(arrived_within_2s >= 4, "expected live updates within first 2 s, got only {arrived_within_2s}: {:?}", &*got);
    }
}
