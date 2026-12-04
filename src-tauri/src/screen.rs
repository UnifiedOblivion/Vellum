//! Screen context for dictation: the names and terms visible in the window being dictated into,
//! so cleanup spells "Priya Raman", "OpenRouter" or "useEffect" the way the screen does.
//!
//! Everything is read on this PC, while the user is still speaking: UI Automation gives the
//! window's text (and the text just before the caret); an app that exposes none (a canvas, a
//! game, a remote desktop) falls back to Windows' own on-device OCR. Only the short term list
//! and the last sentence before the caret go to the cleanup model, never the screen itself.
//! Password fields and password managers are never read.

use crate::context::{self, AppContext};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tokio::sync::oneshot;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::*;

#[derive(Clone, Debug, Default)]
pub struct ScreenContext {
    /// Distinctive names and terms on screen, most useful first.
    pub terms: Vec<String>,
    /// The end of the text before the caret in the focused field (at most one short sentence).
    pub before_caret: String,
    /// "uia" or "ocr".
    pub source: &'static str,
    pub ms: u64,
}

/// One read at a time: a huge browser tree can take a second or two, and a second read queued
/// behind it would only arrive later.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Apps whose windows are never read.
pub(crate) const NEVER: &[&str] = &[
    "1password.exe", "keepass.exe", "keepassxc.exe", "bitwarden.exe", "dashlane.exe", "lastpass.exe", "enpass.exe",
    "nordpass.exe", "roboform.exe", "proton pass.exe", "vellum.exe",
];

/// Whether `process` (an exe name, as `AppContext::process` holds it) is a password manager or
/// Vellum itself: never read, captured or sent, by any feature.
pub fn is_blocked(process: &str) -> bool {
    let p = process.to_ascii_lowercase();
    NEVER.contains(&p.as_str())
}

/// Start reading the window `ctx` points at; the receiver yields once the read is done.
/// `known`: terms Vellum already spells (dictionary, built-in vocabulary), left out of the list.
pub fn start(ctx: &AppContext, known: Vec<String>) -> Option<oneshot::Receiver<ScreenContext>> {
    if ctx.hwnd == 0 || is_blocked(&ctx.process) {
        return None;
    }
    if BUSY.swap(true, Ordering::AcqRel) {
        return None;
    }
    let (tx, rx) = oneshot::channel();
    let hwnd = ctx.hwnd;
    let spawned = std::thread::Builder::new().name("vellum-screen".into()).spawn(move || {
        let t0 = Instant::now();
        let r = read(hwnd, &known);
        BUSY.store(false, Ordering::Release);
        if let Some(mut r) = r {
            r.ms = t0.elapsed().as_millis() as u64;
            log::info!("screen context: {} terms via {} in {} ms", r.terms.len(), r.source, r.ms);
            let _ = tx.send(r);
        }
    });
    if spawned.is_err() {
        BUSY.store(false, Ordering::Release);
        return None;
    }
    Some(rx)
}

fn read(hwnd: isize, known: &[String]) -> Option<ScreenContext> {
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let out = (|| {
        let a: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok()?;
        let (before, password) = unsafe { focused_text(&a) };
        if password {
            return None;
        }
        let mut text = unsafe { window_text(&a, hwnd) }.unwrap_or_default();
        let mut source = "uia";
        // Little or no accessible text: read the pixels instead.
        if text.chars().filter(|c| c.is_alphabetic()).count() < 300 {
            if let Some(t) = ocr_window(hwnd) {
                text.push('\n');
                text.push_str(&t);
                source = "ocr";
            }
        }
        let terms = extract_terms(&text, &before, known, 60);
        Some(ScreenContext { terms, before_caret: last_sentence(&before), source, ms: 0 })
    })();
    unsafe { CoUninitialize() };
    out
}

/// Text before the caret in the focused element, and whether that element is a password field.
unsafe fn focused_text(a: &IUIAutomation) -> (String, bool) {
    let Ok(el) = a.GetFocusedElement() else { return (String::new(), false) };
    if el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
        return (String::new(), true);
    }
    let read = || -> windows::core::Result<String> {
        let tp = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)?;
        let sel = tp.GetSelection()?;
        if sel.Length()? < 1 {
            return Ok(String::new());
        }
        let caret = sel.GetElement(0)?;
        let r = caret.Clone()?;
        r.MoveEndpointByRange(TextPatternRangeEndpoint_End, &caret, TextPatternRangeEndpoint_Start)?;
        r.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -600)?;
        Ok(r.GetText(600)?.to_string())
    };
    (read().unwrap_or_default(), false)
}

/// The visible names in the window's control view, one per line.
unsafe fn window_text(a: &IUIAutomation, hwnd: isize) -> windows::core::Result<String> {
    let root = a.ElementFromHandle(HWND(hwnd as *mut _))?;
    let cache = a.CreateCacheRequest()?;
    cache.AddProperty(UIA_NamePropertyId)?;
    cache.AddProperty(UIA_IsOffscreenPropertyId)?;
    cache.AddProperty(UIA_ControlTypePropertyId)?;
    let cond = a.ControlViewCondition()?;
    let all = root.FindAllBuildCache(TreeScope_Descendants, &cond, &cache)?;
    // Chrome of the app itself, not its content.
    let skip = [
        UIA_ScrollBarControlTypeId,
        UIA_ThumbControlTypeId,
        UIA_MenuBarControlTypeId,
        UIA_MenuItemControlTypeId,
        UIA_ToolTipControlTypeId,
        UIA_SeparatorControlTypeId,
    ];
    let mut out = String::new();
    let n = all.Length()?.min(6000);
    for i in 0..n {
        let Ok(el) = all.GetElement(i) else { continue };
        if el.CachedIsOffscreen().map(|b| b.as_bool()).unwrap_or(false) {
            continue;
        }
        if el.CachedControlType().map(|t| skip.contains(&t)).unwrap_or(false) {
            continue;
        }
        let name = el.CachedName().map(|b| b.to_string()).unwrap_or_default();
        let name = name.trim();
        if name.chars().count() < 2 {
            continue;
        }
        out.push_str(name);
        out.push('\n');
        if out.len() > 30_000 {
            break;
        }
    }
    Ok(out)
}

fn ocr_window(hwnd: isize) -> Option<String> {
    let (x, y, w, h) = context::window_rect(hwnd)?;
    ocr_rect(x, y, w, h)
}

/// Windows' on-device OCR over a screen rectangle (physical pixels). Nothing leaves the PC.
pub fn ocr_rect(x: i32, y: i32, w: i32, h: i32) -> Option<String> {
    use windows::Media::Ocr::OcrEngine;
    let max = OcrEngine::MaxImageDimension().unwrap_or(2600) as i32;
    // Fit both sides under the engine's limit; never upscale.
    let fit = (max as f32 / w.max(h) as f32).min(1.0);
    let (ow, oh, mut px) = context::capture_bgra(x, y, w, h, ((w as f32) * fit) as i32)?;
    ocr_bgra(ow, oh, &mut px).ok().filter(|t| !t.trim().is_empty())
}

pub fn ocr_bgra(w: i32, h: i32, px: &mut [u8]) -> windows::core::Result<String> {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    // GDI leaves alpha at 0; OCR would see a transparent image.
    for p in px.chunks_exact_mut(4) {
        p[3] = 255;
    }
    let dw = DataWriter::new()?;
    dw.WriteBytes(px)?;
    let buf = dw.DetachBuffer()?;
    let bmp = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(&buf, BitmapPixelFormat::Bgra8, w, h, BitmapAlphaMode::Ignore)?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let res = engine.RecognizeAsync(&bmp)?.get()?;
    let lines = res.Lines()?;
    let mut out = String::new();
    for i in 0..lines.Size()? {
        out.push_str(&lines.GetAt(i)?.Text()?.to_string());
        out.push('\n');
    }
    Ok(out)
}

/// The last sentence (or fragment) before the caret, at most 200 characters, on one line.
fn last_sentence(before: &str) -> String {
    let t = before.trim_end_matches(['\r', '\n']);
    let tail: String = t.chars().rev().take(200).collect::<Vec<_>>().into_iter().rev().collect();
    // Start after the last sentence end that still leaves something to continue from.
    let cut = tail
        .char_indices()
        .filter(|(i, c)| matches!(c, '.' | '!' | '?' | '\n') && *i + 1 < tail.trim_end().len())
        .map(|(i, c)| i + c.len_utf8())
        .last()
        .unwrap_or(0);
    tail[cut..].split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------- terms ----------

/// Common English and interface words: capitalised, they are still not names.
const COMMON: &str = "the be to of and a in that have i it for not on with he as you do at this but his by from they we say her she or an will my one all would there their what so up out if about who get which go me when make can like time no just him know take people into year your good some could them see other than then now look only come its over think also back after use two how our work first well way even new want because any these give day most us is are was were been has had did does said made went got let may might must shall should here more much many very own same such each few both those why where while still too off down again once ever never always often next last long little great old big high small large early late young right left top bottom open close save edit view help file home search settings share print copy paste cut undo redo new add remove delete send reply forward cancel ok yes done back next previous more less show hide menu tools window insert format table page pages tab tabs today yesterday tomorrow monday tuesday wednesday thursday friday saturday sunday january february march april june july august september october november december am pm sign log login logout account profile notifications messages message inbox chat chats call calls video audio settings options preferences general privacy security update updates download upload install type name title date status none all sort filter select clear apply submit continue start stop play pause next zoom fit full screen minimize maximize restore untitled document documents desktop folder folders recent favorites starred archive trash draft drafts sent spam unread read mark labels label more less learn about contact support feedback terms policy cookies accept decline welcome hello hi thanks thank please sorry note notes list lists item items task tasks project projects team teams member members user users group groups channel channels thread threads post posts comment comments like likes follow following followers subscribe view views explore trending popular latest news watch later playlist library history downloads home page site web online offline free pro plus premium upgrade buy price cart checkout order orders total subtotal shipping address phone email password username first last middle edit run debug terminal output problems source control extensions explorer outline timeline branch main master changes commit push pull merge request issues issue code file files line column spaces encoding ready";

fn common(lower: &str) -> bool {
    static SET: once_cell::sync::Lazy<std::collections::HashSet<&'static str>> =
        once_cell::sync::Lazy::new(|| COMMON.split_whitespace().collect());
    SET.contains(lower)
}

/// How distinctive one word is as a spelling to keep (None: not worth keeping).
fn weight(tok: &str) -> Option<f32> {
    let n = tok.chars().count();
    if !(2..=40).contains(&n) || !tok.chars().any(|c| c.is_alphabetic()) {
        return None;
    }
    if tok.contains("://") || tok.starts_with("www.") || tok.contains('@') && !tok.starts_with('@') {
        return None; // URLs and email addresses are not dictated spellings
    }
    let body = tok.trim_start_matches(['@', '#']);
    if tok.starts_with(['@', '#']) && body.chars().count() >= 2 && body.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') {
        return Some(3.0);
    }
    if tok.chars().any(|c| !(c.is_alphanumeric() || "_-.'’".contains(c))) {
        return None;
    }
    let upper_after_first = tok.chars().skip(1).any(|c| c.is_uppercase());
    let has_lower = tok.chars().any(|c| c.is_lowercase());
    let has_digit = tok.chars().any(|c| c.is_ascii_digit());
    if tok.contains('_') {
        return Some(2.5);
    }
    if upper_after_first && has_lower {
        return Some(3.0); // OpenRouter, iPhone, useEffect, macOS
    }
    if has_digit {
        // "GPT-5", "V4.1", "S3" — but not plain numbers with a unit ("10am", "3rd").
        let letters: String = tok.chars().filter(|c| c.is_alphabetic()).collect();
        return (!common(&letters.to_lowercase()) && !["st", "nd", "rd", "th", "am", "pm", "k", "m", "x", "px", "ms", "s"].contains(&letters.to_lowercase().as_str())).then_some(2.0);
    }
    if !has_lower && (2..=6).contains(&n) && tok.chars().all(|c| c.is_ascii_uppercase()) {
        return (!common(&tok.to_lowercase()) && !["OK", "AM", "PM", "ID", "URL", "PDF", "FAQ", "TV"].contains(&tok)).then_some(1.5);
    }
    let mut cs = tok.chars();
    let first_upper = cs.next().is_some_and(|c| c.is_uppercase());
    if first_upper && has_lower && !upper_after_first && n >= 3 && !common(&tok.to_lowercase()) {
        return Some(1.0); // a capitalised word that isn't everyday English: probably a name
    }
    None
}

fn is_name_word(tok: &str) -> bool {
    let mut cs = tok.chars();
    cs.next().is_some_and(|c| c.is_uppercase()) && cs.clone().count() >= 1 && cs.all(|c| c.is_lowercase() || c == '\'') && !common(&tok.to_lowercase())
}

/// The distinctive names and terms in `text`, best first, at most `max` and about 900 characters.
/// Terms in the text before the caret rank higher; `known` spellings are left out.
pub fn extract_terms(text: &str, before: &str, known: &[String], max: usize) -> Vec<String> {
    use std::collections::HashMap;
    let mut score: HashMap<String, (f32, String)> = HashMap::new();
    let known: std::collections::HashSet<String> = known.iter().map(|k| k.to_lowercase()).collect();
    let mut add = |term: &str, w: f32| {
        let key = term.to_lowercase();
        if known.contains(&key) {
            return;
        }
        let e = score.entry(key).or_insert((0.0, term.to_string()));
        // Each extra sighting counts less than the first.
        e.0 += if e.0 == 0.0 { w } else { w * 0.35 };
    };
    // Words with their trailing punctuation trimmed, and whether each one ends a sentence.
    let split = |line: &str| -> Vec<(String, bool)> {
        line.split(|c: char| c.is_whitespace() || "()[]{}<>\"“”,;:|/\\*=+~^`".contains(c))
            .map(|t| (t.trim_matches(|c: char| ".-'’!?".contains(c)).to_string(), t.ends_with(['.', '!', '?'])))
            .collect()
    };
    for (source, boost) in [(text, 1.0f32), (before, 2.5)] {
        for line in source.lines() {
            let toks = split(line);
            let mut items: Vec<(&str, bool)> = toks.iter().filter(|(s, _)| !s.is_empty()).map(|(s, e)| (s.as_str(), *e)).collect();
            items.push(("", true)); // ends the last run
            let mut run: Vec<&str> = vec![];
            // A word capitalised because it starts the line or a sentence ("Increase", a label)
            // is not evidence of a name; it only counts inside a full name.
            let mut initial = true;
            let mut run_initial = false;
            for (t, ends) in items {
                let name = !t.is_empty() && is_name_word(t);
                if name {
                    if run.is_empty() {
                        run_initial = initial;
                    }
                    run.push(t);
                }
                if !name || ends {
                    // Two or three name words in a row are a full name: "Priya Raman".
                    if (2..=3).contains(&run.len()) {
                        add(&run.join(" "), 2.0 * boost);
                    }
                    for (k, w) in run.drain(..).enumerate() {
                        if k == 0 && run_initial {
                            continue;
                        }
                        if let Some(x) = weight(w) {
                            add(w, x * boost);
                        }
                    }
                    if !name && !t.is_empty() {
                        if let Some(w) = weight(t) {
                            add(t, w * boost);
                        }
                    }
                }
                initial = ends;
            }
        }
    }
    let mut all: Vec<(f32, String)> = score.into_values().collect();
    // Drop single words that only ever appear inside a kept full name.
    let phrases: Vec<String> = all.iter().filter(|(_, t)| t.contains(' ')).map(|(_, t)| t.to_lowercase()).collect();
    all.retain(|(s, t)| t.contains(' ') || *s > 1.2 || !phrases.iter().any(|p| p.split(' ').any(|w| w == t.to_lowercase())));
    all.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.1.cmp(&b.1)));
    let mut out = vec![];
    let mut chars = 0;
    for (_, t) in all {
        if out.len() >= max || chars + t.len() > 900 {
            break;
        }
        chars += t.len() + 2;
        out.push(t);
    }
    out
}

// ---------- does a screen term stand for something the speaker said? ----------

fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Edit distance, reusing the caller's two row buffers (it runs thousands of times per long
/// dictation, and allocating a row per character dominated the cost).
fn levenshtein(a: &[char], b: &[char], prev: &mut Vec<usize>, cur: &mut Vec<usize>) -> usize {
    prev.clear();
    prev.extend(0..=b.len());
    for (i, ca) in a.iter().enumerate() {
        cur.clear();
        cur.push(i + 1);
        for (j, cb) in b.iter().enumerate() {
            let v = (prev[j] + (ca != cb) as usize).min(prev[j + 1] + 1).min(cur[j] + 1);
            cur.push(v);
        }
        std::mem::swap(prev, cur);
    }
    prev[b.len()]
}

/// First letters that speech-to-text swaps for one another (cubernetes / Kubernetes).
fn same_onset(a: char, b: char) -> bool {
    let group = |c: char| match c {
        'c' | 'k' | 'q' => 'k',
        's' | 'z' | 'x' => 's',
        'f' | 'p' | 'v' => 'f',
        'g' | 'j' => 'g',
        'i' | 'y' | 'e' => 'i',
        'o' | 'u' | 'w' => 'o',
        c => c,
    };
    group(a) == group(b)
}

/// Whether some run of one to four spoken words sounds close enough to `term` to be a mishearing
/// of it ("open router" for OpenRouter, "pre a" for Priya). Spelling distance on squashed text.
#[cfg(test)]
pub fn heard_like(term: &str, said: &str) -> bool {
    Heard::new(said).like(term)
}

/// What the speaker said, squashed into words once, to test many screen terms against.
pub struct Heard {
    words: Vec<Vec<char>>,
}

impl Heard {
    pub fn new(said: &str) -> Self {
        Self { words: said.split_whitespace().map(|w| squash(w).chars().collect::<Vec<char>>()).filter(|w| !w.is_empty()).collect() }
    }

    pub fn like(&self, term: &str) -> bool {
        let t: Vec<char> = squash(term).chars().collect();
        if t.is_empty() {
            return false;
        }
        let (mut prev, mut cur, mut j) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..self.words.len() {
            j.clear();
            for w in self.words.iter().skip(i).take(4) {
                j.extend_from_slice(w);
                if j.len() + 3 < t.len() / 2 {
                    continue;
                }
                let d = levenshtein(&t, &j, &mut prev, &mut cur);
                if (d as f32) <= (t.len().max(j.len()) as f32 * 0.45).max(1.0) && same_onset(j[0], t[0]) {
                    return true;
                }
                if j.len() > t.len() * 2 {
                    break;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads the real foreground window (run by hand: cargo test --lib live_window -- --ignored --nocapture).
    #[test]
    #[ignore]
    fn live_window() {
        let ctx = context::foreground();
        let t0 = Instant::now();
        let r = read(ctx.hwnd, &[]).expect("read");
        println!("{} ({}): {} terms via {} in {} ms", ctx.app_name, ctx.title, r.terms.len(), r.source, t0.elapsed().as_millis());
        println!("terms: {:?}", r.terms);
        println!("before caret: {:?}", r.before_caret);
    }

    #[test]
    fn picks_names_and_identifiers() {
        let text = "Inbox\nPriya Raman\nRe: OpenRouter invoice for March\nuseEffect cleanup in src/App.tsx\n#design-review\nSettings\nThe quick brown fox\nGPT-5 and DeepSeek V4.1\n";
        let t = extract_terms(text, "", &[], 60);
        for want in ["Priya Raman", "OpenRouter", "useEffect", "#design-review", "GPT-5", "DeepSeek", "V4.1"] {
            assert!(t.iter().any(|x| x == want), "missing {want} in {t:?}");
        }
        for not in ["Inbox", "Settings", "The", "March", "Priya"] {
            assert!(!t.iter().any(|x| x == not), "kept {not} in {t:?}");
        }
    }

    #[test]
    fn labels_that_start_a_line_are_not_names() {
        let t = extract_terms("Increase\nClick here to continue\nWorking late.\nMeet with Kowalski. Zanzibar is next", "", &[], 60);
        for not in ["Increase", "Click", "Working", "Zanzibar"] {
            assert!(!t.iter().any(|x| x == not), "kept {not} in {t:?}");
        }
        assert!(t.contains(&"Kowalski".to_string()), "{t:?}");
    }

    #[test]
    fn known_terms_are_left_out() {
        let t = extract_terms("OpenRouter and Vellum", "", &["openrouter".into()], 60);
        assert!(!t.contains(&"OpenRouter".to_string()));
        assert!(t.contains(&"Vellum".to_string()));
    }

    #[test]
    fn caret_text_ranks_first() {
        let t = extract_terms("Kowalski\nZanzibar\n", "talk to Zanzibar", &[], 60);
        assert_eq!(t.first().map(String::as_str), Some("Zanzibar"));
    }

    #[test]
    fn sound_alikes() {
        assert!(heard_like("OpenRouter", "send it to open router today"));
        assert!(heard_like("Priya", "tell pria the plan"));
        assert!(heard_like("Kubernetes", "the cubernetties cluster"));
        assert!(!heard_like("Kubernetes", "send the invoice tomorrow"));
        assert!(!heard_like("OpenRouter", "thanks for the help"));
    }

    #[test]
    fn last_sentence_is_the_fragment_being_continued() {
        assert_eq!(last_sentence("Hi team. The build is"), "The build is");
        assert_eq!(last_sentence("Done."), "Done.");
        assert_eq!(last_sentence(""), "");
    }
}
