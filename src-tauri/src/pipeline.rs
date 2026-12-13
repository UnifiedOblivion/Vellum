//! The dictation state machine: hotkey events in, text out.
//!
//! Hot path on release: stop mic -> trim -> WAV -> STT (hedged) -> local rules -> LLM (optional,
//! with timeout fallback) -> paste. Long dictations are cut at natural pauses and the finished
//! chunks are transcribed while the user is still talking, so release only waits for the tail.
//! Audio is written to disk before any network call, so a failed request can be retried.

use crate::audio::{self, Audio};
use crate::cleanup::{self, PromptContext};
use crate::context::{self, AppContext};
use crate::history::{self, Entry, History};
use crate::hotkey::{self, Action, HotkeyEvent};
use crate::insert;
use crate::openrouter::{self as or, ChatMessage, ChatOptions, OrError, SttOptions, Transcript};
use crate::settings::{self, InsertMethod, MicWarm, Settings};
use crate::sounds;
use parking_lot::{Mutex, RwLock};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::task::JoinHandle;

const TAP_MS: u128 = 220;
const DOUBLE_TAP_WINDOW_MS: u128 = 450;
const WARM_AFTER_USE: Duration = Duration::from_secs(300);
/// Serialises `/audio/transcriptions` calls so chunk uploads, the tail, back-to-back dictations
/// and History retries never overlap on OpenRouter. OpenRouter holds an upfront reservation per
/// active audio request (e.g. ~$3.82 on Voxtral), so two simultaneous requests trip HTTP 402
/// (`openrouter_in_flight_budget`) on modest balances even though sequential requests settle at
/// once on HTTP 200.
static STT_GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
/// The Mic setting changed: the idle loop looks again at once instead of at its next wake.
static MIC_SETTING: tokio::sync::Notify = tokio::sync::Notify::const_new();
/// The newest recording's number. A recording still processing when a newer one starts keeps
/// inserting its text, but no longer drives the pill: its "done", error or idle would close the
/// newer one's listening pill.
static LATEST_SESSION: AtomicU64 = AtomicU64::new(0);

/// `emit_overlay` for the processing of recording `session`; skipped once a newer one started.
fn emit_for(app: &AppHandle, session: u64, s: OverlayState) {
    if LATEST_SESSION.load(Ordering::SeqCst) == session {
        emit_overlay(app, s);
    } else {
        log::info!("overlay {} from an earlier recording skipped: a newer one is under way", s.phase);
    }
}

pub fn mic_setting_changed() {
    MIC_SETTING.notify_one();
}

/// Work in flight beyond a recording and its processing (which `hotkey::is_busy` tracks): an
/// assistant turn, a background research run and a clipboard restore.
static WORKING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Something is under way that closing Vellum would lose; an update waits for it. Read from the
/// pipeline's own state rather than the overlay's phase, which a reminder card can overwrite
/// mid-recording.
pub fn busy() -> bool {
    hotkey::is_busy() || WORKING.load(Ordering::Acquire) > 0
}

/// Marks work in flight for as long as it lives, so an update waits for it.
pub struct Working(());

impl Working {
    pub fn begin() -> Self {
        WORKING.fetch_add(1, Ordering::AcqRel);
        Working(())
    }
}

impl Drop for Working {
    fn drop(&mut self) {
        WORKING.fetch_sub(1, Ordering::AcqRel);
    }
}
/// The level tick while recording: the pill's wave moves one reed per tick. Exactly three steps of
/// Windows' default 15.625 ms timer, so ticks stay evenly spaced even where the finer timer
/// (FineTimer) isn't granted. A 40 ms tick woke on that grid at 47, 47 and 31 ms (measured), so the
/// wave scrolled at an uneven speed and hitched every few reeds.
pub const TICK: Duration = Duration::from_micros(46_875);
/// Chunking: cut after at least this much audio, at a pause of at least QUIET_TICKS ticks (375 ms,
/// what the old 9 uneven 40 ms ticks averaged).
const CHUNK_MIN_SAMPLES: usize = audio::TARGET_RATE as usize * 12;
const QUIET_TICKS: u32 = 8;
const QUIET_LEVEL: f32 = 0.012;
/// Progressive live-preview refinement (when no Deepgram streaming key is set and ZDR is off):
/// refines the active un-chunked audio span via `cohere/transcribe-2-nano` (~410 ms, $0.0005/min)
/// on brief natural pauses after >= 2 s of new speech, or every ~4 s during continuous speech.
const PREVIEW_PAUSE_MIN_SAMPLES: usize = audio::TARGET_RATE as usize * 2;
const PREVIEW_CONTINUOUS_MIN_SAMPLES: usize = audio::TARGET_RATE as usize * 4;
const PREVIEW_MAX_SPAN_SAMPLES: usize = audio::TARGET_RATE as usize * 14;
const PREVIEW_QUIET_TICKS: u32 = 4;
const PREVIEW_MIN_COOLDOWN: Duration = Duration::from_millis(2200);
/// A chunked recording whose chunk or tail still failed after its own retry is sent again whole
/// only up to this much speech: two chunks' worth (24 s, about 770 KB of WAV), close to what the
/// chunks themselves sent. Longer ones fail with their audio saved for Retry in History, instead
/// of sending up to the longest limit (20 minutes, about 38 MB) in one request that likely fails
/// the same way.
const WHOLE_CLIP_FALLBACK_SAMPLES: usize = CHUNK_MIN_SAMPLES * 2;

/// Fast OpenRouter STT model used for progressive live-preview refinement while speaking.
/// Returns `None` when Zero Data Retention is active (Transcribe 2 Nano has no ZDR endpoint)
/// or when the user fixed a language outside Cohere's 14 supported languages.
fn live_preview_model(s: &Settings) -> Option<&'static str> {
    if s.zero_data_retention {
        return None;
    }
    let lang = s.language.trim().to_ascii_lowercase();
    let supported = matches!(
        lang.as_str(),
        "" | "auto" | "ar" | "zh" | "nl" | "en" | "fr" | "de" | "el" | "it" | "ja" | "ko" | "pl" | "pt" | "es" | "vi"
    );
    supported.then_some(settings::LIVE_PREVIEW_STT_MODEL)
}

pub struct AppState {
    pub settings: RwLock<Settings>,
    pub audio: Audio,
    pub history: History,
    pub paused: AtomicBool,
    /// Cached OpenRouter key (Credential Manager is read once).
    pub key: RwLock<Option<String>>,
    /// Result shown in the overlay, for its Copy / Insert buttons.
    pub overlay_result: Mutex<Option<(String, AppContext)>>,
}

impl AppState {
    pub fn settings(&self) -> Settings {
        self.settings.read().clone()
    }
    pub fn key(&self) -> Option<String> {
        self.key.read().clone()
    }
}

#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OverlayState {
    /// idle | listening | processing | done | error | answer | cancelled
    pub phase: &'static str,
    pub mode: &'static str,
    pub hands_free: bool,
    pub message: String,
    pub text: String,
    pub app: String,
    pub ms: u64,
    pub action: &'static str,
}

/// Live dictation / live edit preview update sent to the overlay when `livePreview` is enabled.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveTextEvent {
    /// clear | listening | transcribed | editing | done
    pub stage: &'static str,
    pub mode: &'static str,
    pub raw: String,
    pub text: String,
}

fn emit_live_text(app: &AppHandle, session: u64, stage: &'static str, mode: &'static str, raw: String, text: String) {
    if stage == "clear" || LATEST_SESSION.load(Ordering::SeqCst) == session {
        let _ = app.emit_to("overlay", "vellum://live-text", LiveTextEvent { stage, mode, raw, text });
    }
}

fn mode_name(a: Action) -> &'static str {
    match a {
        Action::Dictate | Action::HandsFree => "dictate",
        Action::Command => "command",
        Action::Ask => "ask",
        Action::PasteLast => "paste",
    }
}

/// Whether live dictation preview streams for this recording action (Dictate, Edit, and Ask).
fn supports_live_preview(mode: Action) -> bool {
    matches!(mode, Action::Dictate | Action::Command | Action::Ask)
}

/// Format a live-preview utterance for the active mode: Dictate honours the active app's cleanup
/// level (including Raw), dictionary, and snippets; Edit and Ask apply a light pass without
/// spoken-formatting or snippet expansion so spoken instructions and assistant prompts stay literal.
fn format_live_preview(mode: Action, spoken: &str, s: &Settings, process: &str) -> String {
    let text = match mode {
        Action::Command | Action::Ask => {
            let ic = settings::CleanupSettings {
                level: settings::CleanupLevel::Light,
                spoken_formatting: false,
                ..settings::CleanupSettings::default()
            };
            cleanup::local_pass(spoken, &ic, &s.dictionary, &[], &s.language)
        }
        _ => {
            let (c, _) = s.cleanup_for(process);
            if c.level == settings::CleanupLevel::Raw {
                spoken.trim().to_string()
            } else {
                let light_c = settings::CleanupSettings { level: settings::CleanupLevel::Light, ..c };
                cleanup::local_pass(spoken, &light_c, &s.dictionary, &s.snippets, &s.language)
            }
        }
    };
    text.trim().to_string()
}

pub fn emit_overlay(app: &AppHandle, s: OverlayState) {
    let interactive = matches!(s.phase, "answer" | "error");
    if s.phase != "answer" {
        // Whatever replaces a reminder or alarm card, Esc stops dismissing it.
        crate::alarm::card_closed();
    }
    crate::pill::set_card(app, interactive);
    // The pill spends most of the day idle: let WebView2 trim it then, and give it full
    // resources back the moment there is something to draw.
    crate::memory::overlay_live(matches!(s.phase, "listening" | "processing" | "answer"));
    match s.phase {
        "listening" | "processing" | "answer" => crate::memory::overlay_active(app),
        _ => crate::memory::overlay_idle_soon(app),
    }
    // Every way a recording is dropped ends here; circles drawn for it go with it.
    if matches!(s.phase, "cancelled" | "idle" | "error") {
        crate::ink::cancel(app);
    }
    if matches!(s.phase, "cancelled" | "idle" | "error" | "answer") {
        let _ = app.emit_to("overlay", "vellum://live-text", LiveTextEvent { stage: "clear", mode: "", raw: String::new(), text: String::new() });
    }
    let _ = app.emit_to("overlay", "vellum://overlay", &s);
    let _ = app.emit_to("main", "vellum://overlay", &s);
}

fn recordings_dir() -> std::path::PathBuf {
    let d = settings::data_dir().join("recordings");
    let _ = std::fs::create_dir_all(&d);
    d
}

type ChunkTask = JoinHandle<Result<Transcript, OrError>>;

struct Recording {
    /// This recording's number (LATEST_SESSION).
    session: u64,
    mode: Action,
    down_at: Instant,
    started: Instant,
    hands_free: bool,
    pending_tap: Option<Instant>,
    /// The chord went down again within the double-tap window and is still held.
    second_tap: bool,
    ctx: AppContext,
    chunk_start: usize,
    quiet_ticks: u32,
    /// Loudest input level seen so far in this recording.
    peak_level: f32,
    chunks: Vec<ChunkTask>,
    /// Word-by-word live preview stream (Deepgram WebSocket or Windows native speech); stopped on release.
    live_stt: Option<crate::live_stt::LiveSession>,
    /// Shared current mode read by the live preview callback so chord upgrades (e.g. Ctrl+Win ->
    /// Ctrl+Win+Alt or Ctrl+Win+Shift) update preview formatting and labels live.
    live_mode: Arc<Mutex<Action>>,
    /// Progressive OpenRouter live-preview refinement (used when no Deepgram key is configured).
    preview_enabled: bool,
    preview_task: Option<JoinHandle<()>>,
    preview_cut: usize,
    preview_at: Instant,
    heard_speech_since_preview: bool,
    /// Held while this Edit/Ask recording's selection is still to be copied.
    selection_hold: Option<insert::SelectionHold>,
    /// The window's names and terms, read while the user speaks (screen.rs).
    screen: Option<tokio::sync::oneshot::Receiver<crate::screen::ScreenContext>>,
    /// What the user circled while asking, captured at release (ink.rs).
    circles: Option<tokio::sync::oneshot::Receiver<crate::ink::Captured>>,
    /// 1 ms timer precision while the mic records (the level tick stays even); `finish` drops it.
    _fine: Option<FineTimer>,
}

/// Vellum's timers wake to the millisecond while held. At Windows' default 15.6 ms precision even a
/// grid-aligned tick slipped a whole step every ~17 ticks (measured 61 ms gaps among 46 ms ones),
/// a visible hitch in the scrolling wave. Held only while recording; Windows 11 applies it to
/// this process alone.
struct FineTimer;

impl FineTimer {
    fn hold() -> Self {
        unsafe { windows::Win32::Media::timeBeginPeriod(1) };
        FineTimer
    }
}

impl Drop for FineTimer {
    fn drop(&mut self) {
        unsafe { windows::Win32::Media::timeEndPeriod(1) };
    }
}

impl Recording {
    fn set_mode(&mut self, mode: Action) {
        self.mode = mode;
        *self.live_mode.lock() = mode;
        if matches!(mode, Action::Command | Action::Ask) {
            self.selection_hold.get_or_insert_with(insert::SelectionHold::new);
        } else {
            self.selection_hold = None;
        }
    }

    /// A held chord grew into another shortcut (Ctrl+Win, then Alt or Shift: Dictate becomes Edit
    /// or Ask). Live preview stays active and updates its mode/formatting in place; Circle to point
    /// follows Ask.
    fn grow(&mut self, app: &AppHandle, s: &Settings, mode: Action) {
        let was = self.mode;
        // Upgrading to another shortcut supersedes any short-tap double-tap window from the prior chord.
        self.pending_tap = None;
        self.second_tap = false;
        self.set_mode(mode);
        if mode != was {
            if let Some(ref live) = self.live_stt {
                live.reemit();
            }
        }
        if mode == Action::Ask && was != Action::Ask {
            crate::speech::prewarm(s.assistant_speak.then(|| crate::assistant::voice(s)));
            crate::tools::warm();
            if s.circle_to_point && !crate::screen::is_blocked(&self.ctx.process) {
                crate::ink::begin(app, self.started);
            }
        } else if was == Action::Ask && mode != Action::Ask {
            crate::ink::cancel(app);
        }
    }

    fn overlay(&self, phase: &'static str) -> OverlayState {
        OverlayState { phase, mode: mode_name(self.mode), hands_free: self.hands_free, app: self.ctx.app_name.clone(), ..Default::default() }
    }
}

pub async fn run(app: AppHandle, state: Arc<AppState>, mut rx: UnboundedReceiver<HotkeyEvent>) {
    let mut rec: Option<Recording> = None;
    let mut task: Option<JoinHandle<()>> = None;
    // Earlier recordings still processing when a newer one started: Esc cancels them too.
    let mut older: Vec<JoinHandle<()>> = vec![];
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_used = Instant::now();
    let mut mic_open = false;
    let mut queued: Option<HotkeyEvent> = None;

    if state.settings().mic_warm == MicWarm::Always {
        mic_open = warm_mic(&state).await;
        // The start tap's output keeps the mic's hours: open with it, closed when it closes.
        if state.settings().sounds {
            sounds::warm();
        }
    }

    loop {
        // The level tick runs only while recording. Between dictations with the mic warm, the
        // loop instead sleeps until the mic is due to close (or the Mic setting changes).
        let cool_in = (rec.is_none() && mic_open && task.is_none()).then(|| match state.settings.read().mic_warm {
            MicWarm::Never => Duration::ZERO,
            MicWarm::AfterUse => WARM_AFTER_USE.saturating_sub(last_used.elapsed()) + Duration::from_millis(1),
            MicWarm::Always => Duration::from_secs(3600),
        });
        let ev = if let Some(q) = queued.take() {
            Some(q)
        } else {
            tokio::select! {
                ev = rx.recv() => match ev { Some(e) => Some(e), None => break },
                _ = tick.tick(), if rec.is_some() => None,
                _ = tokio::time::sleep(cool_in.unwrap_or_default()), if cool_in.is_some() => None,
                _ = MIC_SETTING.notified(), if cool_in.is_some() => None,
                _ = async { task.as_mut().unwrap().await }, if task.is_some() => {
                    task = None;
                    hotkey::set_busy(rec.is_some());
                    last_used = Instant::now();
                    None
                }
            }
        };

        let Some(ev) = ev else {
            on_tick(&app, &state, &mut rec, &mut task).await;
            if rec.is_none() && mic_open && task.is_none() {
                let warm = state.settings.read().mic_warm.clone();
                if warm == MicWarm::Never || (warm == MicWarm::AfterUse && last_used.elapsed() > WARM_AFTER_USE) {
                    state.audio.cool();
                    sounds::cool();
                    mic_open = false;
                }
            }
            continue;
        };

        if !matches!(ev, HotkeyEvent::Captured(_) | HotkeyEvent::Capturing(_)) {
            log::info!("hotkey event: {ev:?}");
        }
        // Paused drops new shortcuts, but Esc must still be able to stop what is already running
        // (the hook keeps swallowing Esc while Vellum is busy).
        if state.paused.load(Ordering::Relaxed) && !matches!(ev, HotkeyEvent::Captured(_) | HotkeyEvent::Capturing(_) | HotkeyEvent::Cancel) {
            continue;
        }

        match ev {
            HotkeyEvent::Capturing(keys) => {
                let _ = app.emit_to("main", "vellum://capturing", keys);
            }
            HotkeyEvent::Captured(keys) => {
                let _ = app.emit_to("main", "vellum://captured", keys);
            }
            HotkeyEvent::Cancel => {
                // Esc on a reminder or alarm card dismisses it (alarm.rs).
                if rec.is_none() && task.is_none() && crate::alarm::escape(&app) {
                    continue;
                }
                crate::assistant::interrupt();
                if let Some(r) = rec.take() {
                    state.audio.cancel();
                    r.chunks.into_iter().for_each(|c| c.abort());
                    if let Some(p) = r.preview_task {
                        p.abort();
                    }
                }
                if let Some(t) = task.take() {
                    t.abort();
                }
                older.drain(..).for_each(|t| t.abort());
                hotkey::set_busy(false);
                emit_overlay(&app, OverlayState { phase: "cancelled", message: "Canceled".into(), ..Default::default() });
            }
            HotkeyEvent::Abort(a) => {
                if rec.as_ref().map(|r| !r.hands_free).unwrap_or(false) {
                    log::info!("{a:?} chord grew into another shortcut; recording dropped");
                    let r = rec.take().unwrap();
                    state.audio.cancel();
                    r.chunks.into_iter().for_each(|c| c.abort());
                    hotkey::set_busy(task.is_some());
                    emit_overlay(&app, OverlayState { phase: "idle", ..Default::default() });
                }
            }
            HotkeyEvent::Toggle(action) => {
                let at = Instant::now();
                match rec.take() {
                    None if task.is_none() => {
                        crate::assistant::interrupt();
                        if let Some(mut r) = start_recording(&app, &state, action, at).await {
                            // Started by a click, so nothing is held: it runs until Finish.
                            r.hands_free = true;
                            emit_overlay(&app, r.overlay("listening"));
                            mic_open = true;
                            rec = Some(r);
                        }
                    }
                    None => {}
                    Some(r) => task = Some(finish(&app, &state, r, at).await),
                }
            }
            HotkeyEvent::Down(Action::PasteLast, _) => {
                if let Some(e) = state.history.last_ok() {
                    let s = state.settings();
                    let app = app.clone();
                    tokio::spawn(async move {
                        let text = e.text.clone();
                        if let Ok(o) = tokio::task::spawn_blocking(move || insert::insert(&text, s.insert_method == InsertMethod::Paste, s.restore_clipboard)).await {
                            report_unpasted(&app, &o);
                        }
                    });
                }
            }
            HotkeyEvent::Down(action, at) => match rec.as_mut() {
                None => {
                    // Any shortcut cuts the assistant off mid-sentence: the user wants to talk.
                    crate::assistant::interrupt();
                    // The last recording may still be processing. It keeps going (its text still
                    // lands), but its handle moves aside so this one's can't overwrite it.
                    older.retain(|t| !t.is_finished());
                    if let Some(t) = task.take() {
                        older.push(t);
                    }
                    if let Some(r) = start_recording(&app, &state, action, at).await {
                        mic_open = true;
                        rec = Some(r);
                    }
                }
                Some(r) => {
                    if action == Action::HandsFree {
                        if r.hands_free {
                            let r = rec.take().unwrap();
                            task = Some(finish(&app, &state, r, at).await);
                        } else {
                            r.hands_free = true;
                            r.grow(&app, &state.settings(), Action::Dictate);
                            emit_overlay(&app, r.overlay("listening"));
                        }
                    } else if r.pending_tap.is_some() && action == r.mode {
                        // A possible second tap. It only locks hands-free once released quickly
                        // (see Up): locking on this Down would let Ctrl+Win+Arrow, which starts
                        // the same way, lock hands-free before its Abort arrives.
                        r.pending_tap = None;
                        r.second_tap = true;
                        r.down_at = at;
                    } else if r.hands_free {
                        // Any dictation chord ends hands-free.
                        let r = rec.take().unwrap();
                        task = Some(finish(&app, &state, r, at).await);
                    } else if action != r.mode {
                        // Chord grew (Ctrl+Win -> Ctrl+Win+Alt / Ctrl+Win+Shift): switch mode, keep the audio.
                        if r.pending_tap.is_some() {
                            r.down_at = at;
                        }
                        r.grow(&app, &state.settings(), action);
                        emit_overlay(&app, r.overlay("listening"));
                    }
                }
            },
            HotkeyEvent::Up(action, at) => {
                let Some(r) = rec.as_mut() else { continue };
                if r.hands_free {
                    continue;
                }
                // A chord upgrade arrives as Up(old) immediately followed by Down(new).
                if let Ok(next) = rx.try_recv() {
                    if let HotkeyEvent::Down(new_action, _) = next {
                        if new_action != action && new_action != Action::PasteLast {
                            if new_action == Action::HandsFree {
                                r.hands_free = true;
                                r.grow(&app, &state.settings(), Action::Dictate);
                            } else {
                                r.grow(&app, &state.settings(), new_action);
                            }
                            emit_overlay(&app, r.overlay("listening"));
                            continue;
                        }
                    }
                    queued = Some(next);
                }
                let held = at.duration_since(r.down_at).as_millis();
                if r.second_tap {
                    r.second_tap = false;
                    if held < TAP_MS {
                        // Second quick tap of a double-tap: lock into hands-free.
                        r.hands_free = true;
                        emit_overlay(&app, r.overlay("listening"));
                        continue;
                    }
                    // Tap then hold: an ordinary hold-to-talk dictation; finish below.
                } else if held < TAP_MS {
                    if state.settings().double_tap_hands_free && r.mode == Action::Dictate {
                        r.pending_tap = Some(Instant::now());
                    } else {
                        let r = rec.take().unwrap();
                        state.audio.cancel();
                        r.chunks.into_iter().for_each(|c| c.abort());
                        hotkey::set_busy(task.is_some());
                        emit_overlay(&app, OverlayState { phase: "idle", ..Default::default() });
                    }
                    continue;
                }
                let r = rec.take().unwrap();
                task = Some(finish(&app, &state, r, at).await);
            }
        }
    }
}

/// Key down: open the mic, then show the pill and play the start tap together, the moment the mic
/// is capturing (the tap means "speak now", so never before). The output for the tap opens
/// alongside the mic, and the work that isn't needed for that moment runs after it.
async fn start_recording(app: &AppHandle, state: &Arc<AppState>, action: Action, at: Instant) -> Option<Recording> {
    let s = state.settings();
    if s.sounds {
        sounds::warm();
    }
    // A shortcut pressed with the pill's menu or edge dock open: clear it immediately so the
    // live pill takes over cleanly without a delayed restore fighting `position_overlay`.
    crate::pill::clear_edge_dock(app);
    crate::pill::set_menu(app, false);
    let ctx = context::foreground();
    or::prewarm();
    if action == Action::Ask {
        crate::speech::prewarm(s.assistant_speak.then(|| crate::assistant::voice(&s)));
        crate::tools::warm();
    }
    let device = s.input_device.clone();
    let audio = state.audio.clone();
    match tokio::task::spawn_blocking(move || audio.start(device)).await.unwrap_or_else(|e| Err(e.to_string())) {
        Ok(open_ms) => {
            let capturing = at.elapsed();
            let hands_free = action == Action::HandsFree;
            let initial_mode = if hands_free { Action::Dictate } else { action };
            let r = Recording {
                session: LATEST_SESSION.fetch_add(1, Ordering::SeqCst) + 1,
                mode: initial_mode,
                down_at: at,
                started: Instant::now(),
                hands_free,
                pending_tap: None,
                second_tap: false,
                ctx,
                chunk_start: 0,
                quiet_ticks: 0,
                peak_level: 0.0,
                chunks: vec![],
                live_stt: None,
                live_mode: Arc::new(Mutex::new(initial_mode)),
                preview_enabled: false,
                preview_task: None,
                preview_cut: 0,
                preview_at: Instant::now(),
                heard_speech_since_preview: false,
                selection_hold: None,
                screen: None,
                circles: None,
                _fine: Some(FineTimer::hold()),
            };
            let mut r = r;
            r.set_mode(r.mode);
            position_overlay(app, &s, r.ctx.hwnd);
            // One moment: the tap and the pill go out back to back.
            if s.sounds {
                sounds::start();
            }
            let cued = at.elapsed();
            emit_overlay(app, r.overlay("listening"));
            let shown = at.elapsed();
            hotkey::set_busy(true);
            log::info!(
                "start timing: key down -> mic capturing {} ms (open took {open_ms} ms) -> tap queued {} ms -> pill {} ms",
                capturing.as_millis(),
                cued.as_millis(),
                shown.as_millis()
            );
            if s.live_preview && supports_live_preview(r.mode) {
                let app_live = app.clone();
                let session = r.session;
                let live_mode = r.live_mode.clone();
                let keyterms: Vec<String> = s.dictionary.iter().map(|d| d.term.clone()).collect();
                let dg_key = crate::secrets::get_deepgram();
                let uses_default_mic = s.input_device.is_none();
                r.preview_enabled = dg_key.is_none() && live_preview_model(&s).is_some();
                let s_live = s.clone();
                let proc_live = r.ctx.process.clone();
                r.live_stt = Some(crate::live_stt::start(
                    state.audio.clone(),
                    s.language.clone(),
                    keyterms,
                    dg_key,
                    uses_default_mic,
                    move |spoken| {
                        let mode = *live_mode.lock();
                        let trimmed = format_live_preview(mode, &spoken, &s_live, &proc_live);
                        if !trimmed.is_empty() {
                            emit_live_text(&app_live, session, "listening", mode_name(mode), spoken, trimmed);
                        }
                    },
                ));
            }
            if s.screen_context && r.mode == Action::Dictate {
                let mut known: Vec<String> = s.dictionary.iter().map(|d| d.term.clone()).collect();
                known.extend(crate::vocab::terms().iter().map(|t| t.to_string()));
                r.screen = crate::screen::start(&r.ctx, known);
            }
            // Circles capture the screen: never over a password manager (screen::NEVER).
            if action == Action::Ask && s.circle_to_point && !crate::screen::is_blocked(&r.ctx.process) {
                crate::ink::begin(app, r.started);
            }
            Some(r)
        }
        Err(e) => {
            // A slow device can still finish opening after we gave up on it; make sure it does
            // not keep recording into a buffer nobody reads.
            state.audio.cancel();
            if s.sounds {
                sounds::error();
            }
            emit_overlay(app, OverlayState { phase: "error", message: format!("Microphone unavailable: {e}"), action: "openAudio", ..Default::default() });
            // No recording, so the warm window the mic keeps never starts; the output doesn't
            // stay open for it either.
            if s.mic_warm != MicWarm::Always {
                sounds::cool();
            }
            None
        }
    }
}

/// When pasting was unsafe (keys stayed held) or would be dropped (an app running as
/// administrator), the text was left on the clipboard; the outcome's note says which.
pub(crate) fn report_unpasted(app: &AppHandle, o: &insert::PasteOutcome) {
    log::info!("inserted by {}", o.method);
    if o.method == "clipboard" {
        emit_overlay(app, OverlayState { phase: "error", message: o.note.into(), ..Default::default() });
    }
}

async fn on_tick(app: &AppHandle, state: &Arc<AppState>, rec: &mut Option<Recording>, task: &mut Option<JoinHandle<()>>) {
    let Some(r) = rec.as_mut() else { return };
    if state.paused.load(Ordering::Relaxed) {
        // Pausing stops a running recording too (hands-free would otherwise run to its limit).
        let r = rec.take().unwrap();
        state.audio.cancel();
        r.chunks.into_iter().for_each(|c| c.abort());
        hotkey::set_busy(task.is_some());
        emit_overlay(app, OverlayState { phase: "cancelled", message: "Paused".into(), ..Default::default() });
        return;
    }
    let level = state.audio.level();
    r.peak_level = r.peak_level.max(level);
    let _ = app.emit_to("overlay", "vellum://level", level);
    // Home's try-it stage shows the same wave while the main window is visible. Skip emitting
    // 21 Hz level ticks while minimised behind the taskbar (memory::main_resized tracks that
    // lock-free without a UI-thread round trip).
    if !crate::memory::main_is_minimised() && app.get_webview_window("main").is_some() {
        let _ = app.emit_to("main", "vellum://level", level);
    }

    if let Some(t) = r.pending_tap {
        if t.elapsed().as_millis() > DOUBLE_TAP_WINDOW_MS {
            // A lone short tap: treat as accidental.
            let r = rec.take().unwrap();
            state.audio.cancel();
            r.chunks.into_iter().for_each(|c| c.abort());
            hotkey::set_busy(task.is_some());
            emit_overlay(app, OverlayState { phase: "idle", ..Default::default() });
            return;
        }
    }

    let max_secs = state.settings.read().max_recording_secs as u64;
    if r.started.elapsed().as_secs() >= max_secs {
        let r = rec.take().unwrap();
        *task = Some(finish(app, state, r, Instant::now()).await);
        return;
    }

    // Chunked transcription at natural pauses (dictation only; commands need the whole utterance).
    // Always uses full 12 s+ chunks so pauses never split mid-sentence in the authoritative transcript.
    let quiet = QUIET_LEVEL.min(r.peak_level * 0.25).max(0.002);
    if level >= quiet {
        r.quiet_ticks = 0;
        r.heard_speech_since_preview = true;
    } else {
        r.quiet_ticks += 1;
    }
    let mut chunk_fired = false;
    if r.mode == Action::Dictate && r.quiet_ticks == QUIET_TICKS {
        if let Some(key) = state.key() {
            let cut = state.audio.len16().saturating_sub((audio::TARGET_RATE / 5) as usize); // keep 200 ms of the pause
            if cut > r.chunk_start + CHUNK_MIN_SAMPLES {
                // Copying, resampling and encoding the chunk runs on a blocking thread: done here it
                // held up this loop, and with it the overlay's level ticks, just as the speaker paused.
                let (mic, from, s2, slot, n) = (state.audio.clone(), r.chunk_start, state.settings(), r.chunks.len(), r.chunks.len() + 1);
                let live_handle = r.live_stt.as_ref().map(|l| l.handle());
                r.chunks.push(tokio::spawn(async move {
                    let prepared = tokio::task::spawn_blocking(move || {
                        // Normalize before trimming, as the whole-clip path does, so soft words are kept.
                        let gained = audio::normalize(&mic.segment16(from, cut));
                        audio::trim_silence(&gained, audio::TARGET_RATE).map(|sp| (audio::encode_wav(sp, audio::TARGET_RATE), sp.len()))
                    })
                    .await
                    .map_err(|e| OrError::Network(format!("chunk preparation failed: {e}")))?;
                    let Some((wav, n16)) = prepared else {
                        // A silent stretch: nothing to send, and nothing lost.
                        if let Some(ref lh) = live_handle {
                            lh.apply_authoritative_chunk(slot, cut, String::new());
                        }
                        return Ok(Transcript { text: String::new(), model: String::new(), ms: 0, cost: None });
                    };
                    let dur = (n16 as u64 * 1000) / audio::TARGET_RATE as u64;
                    log::info!("chunk {n} sent ({dur} ms of speech)");
                    let res = transcribe_retrying(&s2, &key, &wav, dur, &format!("chunk {n}")).await;
                    if let (Ok(ref t), Some(ref lh)) = (&res, &live_handle) {
                        lh.apply_authoritative_chunk(slot, cut, t.text.clone());
                    }
                    res
                }));
                r.chunk_start = cut;
                r.preview_cut = cut;
                r.preview_at = Instant::now();
                r.heard_speech_since_preview = false;
                chunk_fired = true;
            }
        }
    }

    // Progressive OpenRouter live-preview refinement (no Deepgram key needed): upgrades SAPI/WinRT
    // words on-screen every ~2–4 s via `cohere/transcribe-2-nano` without splitting final chunks.
    if r.preview_task.as_ref().is_some_and(|t| t.is_finished()) {
        r.preview_task = None;
    }
    if !chunk_fired
        && r.preview_enabled
        && r.preview_task.is_none()
        && r.heard_speech_since_preview
        && r.peak_level >= QUIET_LEVEL
        && supports_live_preview(r.mode)
    {
        if let Some(live_handle) = r.live_stt.as_ref().map(|l| l.handle()) {
            let len16 = state.audio.len16();
            let from = r.chunk_start;
            let base = r.preview_cut.max(from);
            let unrefined = len16.saturating_sub(base);
            let at_pause = r.quiet_ticks >= PREVIEW_QUIET_TICKS && unrefined >= PREVIEW_PAUSE_MIN_SAMPLES;
            let continuous = unrefined >= PREVIEW_CONTINUOUS_MIN_SAMPLES && r.preview_at.elapsed() >= Duration::from_millis(3500);
            let span = len16.saturating_sub(from);
            if (at_pause || continuous)
                && span <= PREVIEW_MAX_SPAN_SAMPLES
                && r.started.elapsed() >= Duration::from_millis(2000)
                && r.preview_at.elapsed() >= PREVIEW_MIN_COOLDOWN
            {
                let s2 = state.settings();
                if let (Some(key), Some(model)) = (state.key(), live_preview_model(&s2)) {
                    let to = if at_pause { len16.saturating_sub((audio::TARGET_RATE / 10) as usize).max(base) } else { len16 };
                    if to > from + audio::TARGET_RATE as usize {
                        let mic = state.audio.clone();
                        r.preview_cut = to;
                        r.preview_at = Instant::now();
                        r.heard_speech_since_preview = false;
                        r.preview_task = Some(tokio::spawn(async move {
                            let Ok(prepared) = tokio::task::spawn_blocking(move || {
                                let gained = audio::normalize(&mic.segment16(from, to));
                                audio::trim_silence(&gained, audio::TARGET_RATE).map(|sp| audio::encode_wav(sp, audio::TARGET_RATE))
                            })
                            .await
                            else {
                                return;
                            };
                            let Some(wav) = prepared else { return };
                            // Non-blocking: never queue behind authoritative chunks or final transcription.
                            let Ok(_permit) = STT_GATE.try_acquire() else { return };
                            let opts = SttOptions { language: &s2.language, keyterms: &[], zdr: false };
                            match or::transcribe(&key, model, &wav, &opts, Duration::from_secs(4)).await {
                                Ok(t) if !t.text.trim().is_empty() => {
                                    live_handle.apply_preview_refinement(from, to, t.text, at_pause);
                                }
                                Ok(_) => {}
                                Err(e) => log::debug!("live preview refinement skipped ({e})"),
                            }
                        }));
                    }
                }
            }
        }
    }
}

async fn warm_mic(state: &Arc<AppState>) -> bool {
    let audio = state.audio.clone();
    let device = state.settings().input_device;
    let ok = tokio::task::spawn_blocking(move || audio.start(device)).await.ok().map(|r| r.is_ok()).unwrap_or(false);
    // Cancel either way: a timed-out start can still complete later.
    state.audio.cancel();
    ok
}

/// Stop recording and spawn the processing task. `key_at` is when the key that ended it went up
/// (or down, for hands-free), for the timing line.
///
/// One moment on release: capture ends, then the stop tap and the pill's switch to processing go
/// out together, before the recording is collected and resampled. Ending capture first keeps
/// the tap out of what is transcribed.
async fn finish(app: &AppHandle, state: &Arc<AppState>, mut r: Recording, key_at: Instant) -> JoinHandle<()> {
    let released = Instant::now();
    // Stop live preview streaming immediately before closing the mic.
    if let Some(mut live) = r.live_stt.take() {
        live.stop();
    }
    // Capture the circles now, before the answer card or anything else changes the screen.
    r.circles = crate::ink::end(app);
    state.audio.halt();
    // The wave stops here: back to the default timer for transcription and the answer.
    r._fine = None;
    let halted = key_at.elapsed();
    let s = state.settings();
    if s.sounds {
        sounds::stop();
    }
    let cued = key_at.elapsed();
    emit_overlay(app, r.overlay("processing"));
    let shown = key_at.elapsed();
    log::info!(
        "stop timing: release -> capture stopped {} ms -> tap queued {} ms -> pill {} ms",
        halted.as_millis(),
        cued.as_millis(),
        shown.as_millis()
    );
    let audio = state.audio.clone();
    let recording = tokio::task::spawn_blocking(move || audio.stop()).await.ok().flatten();
    let device_err = state.audio.last_error();
    if s.mic_warm == MicWarm::Never {
        state.audio.cool();
        sounds::cool();
    }
    let app = app.clone();
    let state = state.clone();
    let session = r.session;
    tokio::spawn(async move {
        let Some(recording) = recording else {
            let message = match device_err {
                Some(e) => format!("Microphone stopped: {e}"),
                None => "Recording failed. Try again or check your microphone.".into(),
            };
            emit_for(&app, session, OverlayState { phase: "error", message, action: "openAudio", ..Default::default() });
            return;
        };
        if let Some(e) = device_err {
            log::warn!("microphone reported an error during this recording: {e}");
        }
        if let Err(msg) = process(&app, &state, r, recording, released).await {
            if state.settings().sounds {
                sounds::error();
            }
            emit_for(&app, session, OverlayState { phase: "error", message: msg.0, action: msg.1, ..Default::default() });
        }
    })
}

/// (message, overlay action hint)
struct Fail(String, &'static str);

impl From<OrError> for Fail {
    fn from(e: OrError) -> Self {
        let action = match e {
            OrError::NoKey | OrError::Unauthorized | OrError::NoCredits | OrError::KeyLimit => "openAccount",
            _ => "openHistory",
        };
        Fail(e.to_string(), action)
    }
}

fn hedge_after(duration_ms: u64) -> Duration {
    // Typical latency is ~0.4–0.9 s; give long clips more room before hedging.
    Duration::from_millis(1600 + duration_ms / 30)
}

async fn transcribe_wav(s: &Settings, key: &str, wav: &[u8], duration_ms: u64) -> Result<Transcript, OrError> {
    let keyterms: Vec<String> = s.dictionary.iter().map(|d| d.term.clone()).collect();
    let opts = SttOptions { language: &s.language, keyterms: &keyterms, zdr: s.zero_data_retention };
    let mut waits = [Duration::from_millis(1500), Duration::from_millis(3000)].into_iter();
    loop {
        let r = {
            let _permit = STT_GATE.acquire().await.expect("stt gate");
            or::transcribe_hedged(key, &s.stt_model, &s.stt_fallback_model, wav, &opts, hedge_after(duration_ms)).await
        };
        match r {
            Err(OrError::InFlightBudget(_)) => {
                if let Some(wait) = waits.next() {
                    log::warn!("OpenRouter in-flight budget busy; retrying transcription in {} ms", wait.as_millis());
                    tokio::time::sleep(wait).await;
                    continue;
                }
                return r;
            }
            other => return other,
        }
    }
}

/// `transcribe_wav` for one piece of a chunked recording, sent again once when the failure is one
/// a retry might fix (each try already falls back to the second model). A retry of the piece is
/// far cheaper than sending the whole recording again.
async fn transcribe_retrying(s: &Settings, key: &str, wav: &[u8], duration_ms: u64, what: &str) -> Result<Transcript, OrError> {
    match transcribe_wav(s, key, wav, duration_ms).await {
        Err(e) if e.retryable() => {
            log::warn!("{what} failed ({e}); sending it once more");
            transcribe_wav(s, key, wav, duration_ms).await
        }
        r => r,
    }
}

/// After a chunked recording's chunk or tail failed its retry: whether to send the whole
/// recording in one request. Only a short one, and only for a failure another request might fix
/// (a key or credit problem fails the same way).
fn whole_clip_fallback(speech_samples: usize, e: &OrError) -> bool {
    e.retryable() && speech_samples <= WHOLE_CLIP_FALLBACK_SAMPLES
}

/// Local rules, then (when enabled) the LLM pass with a timeout that falls back to the local text;
/// also what the LLM pass cost in USD (0 when it didn't run).
pub(crate) async fn clean_priced(s: &Settings, key: &str, raw: &str, ctx: &AppContext) -> (String, u64, String, f64) {
    let (text, ms, style, cost, _) = clean_with_reply(s, key, raw, ctx).await;
    (text, ms, style, cost)
}

/// `clean_priced`, plus the model's reply as it came, before any check (none when no model ran),
/// so the bench can judge the model and not only what Vellum kept.
pub(crate) async fn clean_with_reply(s: &Settings, key: &str, raw: &str, ctx: &AppContext) -> (String, u64, String, f64, Option<String>) {
    clean_with_reply_inner(s, key, raw, ctx, None).await
}

/// Same as `clean_priced`, streaming partial cleanup text to `on_stream` as tokens arrive.
async fn clean_priced_streaming(
    s: &Settings,
    key: &str,
    raw: &str,
    ctx: &AppContext,
    on_stream: impl FnMut(&str) + Send,
) -> (String, u64, String, f64) {
    let mut cb = on_stream;
    let (text, ms, style, cost, _) = clean_with_reply_inner(s, key, raw, ctx, Some(&mut cb)).await;
    (text, ms, style, cost)
}

async fn clean_with_reply_inner<'a>(
    s: &Settings,
    key: &str,
    raw: &str,
    ctx: &AppContext,
    mut on_stream: Option<&'a mut (dyn FnMut(&str) + Send)>,
) -> (String, u64, String, f64, Option<String>) {
    let (c, style) = s.cleanup_for(&ctx.process);
    let local = cleanup::local_pass(raw, &c, &s.dictionary, &s.snippets, &s.language);
    let style_name = style.unwrap_or_else(|| "Default".into());
    if !cleanup::needs_llm(&local, &c) {
        return (local, 0, style_name, 0.0, None);
    }
    let (screen_terms, before_caret) = match &ctx.screen {
        Some(sc) => (sc.terms.clone(), sc.before_caret.clone()),
        None => (vec![], String::new()),
    };
    let sys = cleanup::system_prompt(
        &c,
        &PromptContext { app_name: &ctx.app_name, window_title: &ctx.title, dictionary: &s.dictionary, transcript: &local, screen_terms: &screen_terms, before_caret: &before_caret },
    );
    // Screen terms the speaker said nothing like are held to the same rule as the dictionary:
    // the model may not bring them in.
    let mut guarded = s.dictionary.clone();
    let heard = crate::screen::Heard::new(&format!("{raw} {local}"));
    guarded.extend(
        screen_terms
            .iter()
            .filter(|t| !heard.like(t))
            .map(|t| settings::DictionaryEntry { id: String::new(), term: t.clone(), sounds_like: vec![] }),
    );
    // Words, with Chinese or Japanese counted by characters, so their token budget and timeout
    // grow with the dictation too. Mandatory-reasoning models spend hidden thinking tokens out of
    // the same `max_tokens` pool, so add headroom when the model still thinks at its lowest effort.
    let words = cleanup::length_units(&local).ceil() as u32;
    let headroom = or::reasoning_headroom(&s.cleanup_model).await;
    let opts = ChatOptions {
        max_tokens: (words * 3).max(64) + 64 + headroom,
        web_search: false,
        zdr: s.zero_data_retention,
        timeout: Duration::from_millis(2500 + words as u64 * 25),
    };
    let msgs = [ChatMessage::system(sys), ChatMessage::user(cleanup::transcript_message(&local))];
    let llm_res = if let Some(cb) = on_stream.as_deref_mut() {
        let mut acc = String::new();
        let mut last_emit = Instant::now() - Duration::from_secs(1);
        or::chat_stream_priced_detailed(key, &s.cleanup_model, &msgs, &opts, |delta| {
            acc.push_str(delta);
            if last_emit.elapsed() >= Duration::from_millis(32) {
                last_emit = Instant::now();
                let preview = acc
                    .trim_start()
                    .trim_start_matches("<transcript>")
                    .trim_end_matches("</transcript>")
                    .trim_start();
                if !preview.is_empty() {
                    cb(preview);
                }
            }
        })
        .await
    } else {
        or::chat_priced_detailed(key, &s.cleanup_model, &msgs, &opts).await
    };
    match llm_res {
        Ok(res) => {
            let ms = res.ms;
            let cost = res.cost;
            if res.truncated {
                log::warn!("cleanup model {} hit max_tokens (finish_reason=length); using local cleanup", s.cleanup_model);
                return (local, ms, format!("{style_name} (local cleanup)"), cost, Some(res.text));
            }
            let reply = res.text;
            let said = format!("{raw} {local}");
            let out = cleanup::finish_cleanup(&reply, &said, &c);
            let reply = Some(reply);
            // Some models answer or carry out a dictated request instead of cleaning it (Claude
            // Haiku 5.5 did on 23 of 48 real dictations): that is never text to type.
            if cleanup::drifted(&said, &local, &out, &c) {
                log::warn!("cleanup model wrote something other than a cleanup; using local cleanup");
                return (local, ms, format!("{style_name} (local cleanup)"), cost, reply);
            }
            // Re-apply snippets/dictionary in case the model respelled a term.
            let out = cleanup::apply_snippets(&cleanup::apply_dictionary(&out, &s.dictionary), &s.snippets);
            // The model may only use dictionary terms the speaker said (it once appended
            // "for NorthwindLabs" to unrelated dictations). Heard forms count, so check the raw text.
            let out = match cleanup::guard_terms(&said, &out, &guarded) {
                cleanup::Guarded::Clean(t) => t,
                cleanup::Guarded::Trimmed(t, terms) => {
                    log::warn!("cleanup model added unspoken terms {terms:?}; cut them");
                    t
                }
                cleanup::Guarded::Rejected(terms) => {
                    log::warn!("cleanup model wove in unspoken terms {terms:?}; using local cleanup");
                    return (local, ms, style_name, cost, reply);
                }
            };
            if out.trim().is_empty() && words > 3 {
                (local, ms, style_name, cost, reply)
            } else {
                (out, ms, style_name, cost, reply)
            }
        }
        Err(e) => {
            log::warn!("cleanup LLM failed ({e}); using local cleanup");
            (local, 0, format!("{style_name} (local cleanup)"), 0.0, None)
        }
    }
}

/// The Edit/Write request: apply a spoken instruction to the selection, or write new text at
/// the cursor when nothing is selected.
pub(crate) fn command_request(s: &Settings, instruction: &str, selection: Option<&str>, app_name: &str) -> (Vec<ChatMessage>, ChatOptions) {
    let app = if app_name.is_empty() { "the active app" } else { app_name };
    // Shared by both: the instruction was spoken, and the reply is pasted as it comes.
    let spoken = "The instruction was spoken: ignore its filler words and follow the speaker's final correction. Return ONLY the text itself: no preamble, no explanation, no notes on what changed, no quotes or code fences.";
    let (sys, user) = match selection {
        Some(sel) => (
            format!(
                "You edit text in {app}. Apply the user's spoken instruction to the selected text and return ONLY the replacement text. {spoken} Change only what the instruction asks for; keep the rest of the meaning, names and facts. Preserve formatting conventions (line breaks, lists, plain text or markdown) unless told otherwise. Lists put one item per line, starting with \"- \" (\"1.\" for steps)."
            ),
            format!("Instruction: {instruction}\n\nSelected text:\n<<<\n{sel}\n>>>"),
        ),
        None => (
            format!(
                "You write text on request. The text is inserted into {app} at the cursor. Return ONLY the text to insert. {spoken} Write what was asked at the length asked, in the form that suits {app}. Use plain text unless asked for formatting, and no subject line or placeholders such as [Your Name] unless asked."
            ),
            instruction.to_string(),
        ),
    };
    let words = selection.map(|t| t.split_whitespace().count()).unwrap_or(0) as u64;
    let opts = ChatOptions { max_tokens: 2000, web_search: false, zdr: s.zero_data_retention, timeout: Duration::from_millis(8000 + words * 30) };
    (vec![ChatMessage::system(sys), ChatMessage::user(user)], opts)
}

/// A recording's chunk requests, stopped when dropped: once one has failed for good, or when the
/// recording is canceled while they run, the rest would only keep uploading and spending.
struct Chunks(Vec<ChunkTask>);

impl Drop for Chunks {
    fn drop(&mut self) {
        // Aborting a finished task does nothing.
        self.0.iter().for_each(|c| c.abort());
    }
}

/// The chunk transcripts joined in order, and what they cost. Waits on all of them at once, so
/// the first failure (after that chunk's own retry) ends the wait and stops the others.
async fn collect_chunks(chunks: Vec<ChunkTask>) -> Result<(String, f64), OrError> {
    use std::future::Future;
    use std::pin::Pin;
    use std::task::Poll;
    let mut chunks = Chunks(chunks);
    let mut done: Vec<Option<Transcript>> = chunks.0.iter().map(|_| None).collect();
    std::future::poll_fn(|cx| {
        let mut pending = false;
        for (c, slot) in chunks.0.iter_mut().zip(done.iter_mut()) {
            if slot.is_some() {
                continue;
            }
            match Pin::new(c).poll(cx) {
                Poll::Ready(Ok(Ok(t))) => *slot = Some(t),
                Poll::Ready(Ok(Err(e))) => return Poll::Ready(Err(e)),
                Poll::Ready(Err(e)) => return Poll::Ready(Err(OrError::Network(format!("chunk task failed: {e}")))),
                Poll::Pending => pending = true,
            }
        }
        if pending {
            Poll::Pending
        } else {
            Poll::Ready(Ok(()))
        }
    })
    .await?;
    let cost = done.iter().flatten().map(|t| t.cost.unwrap_or(0.0)).sum();
    let text = done.into_iter().flatten().map(|t| t.text).filter(|p| !p.trim().is_empty()).collect::<Vec<_>>().join(" ");
    Ok((text, cost))
}

/// Where `part`, a slice `trim_silence` returned, sits in `whole`, so the samples can move to
/// another thread and the slice be taken again there.
fn speech_range(whole: &[i16], part: &[i16]) -> std::ops::Range<usize> {
    let start = (part.as_ptr() as usize).saturating_sub(whole.as_ptr() as usize) / std::mem::size_of::<i16>();
    let start = start.min(whole.len());
    start..(start + part.len()).min(whole.len())
}

async fn process(app: &AppHandle, state: &Arc<AppState>, mut r: Recording, mut recording: audio::Recording, released: Instant) -> Result<(), Fail> {
    // Through to the history write, whatever the overlay shows meanwhile.
    let _working = Working::begin();
    let s = state.settings();
    let session = r.session;
    // Held in the guard from here, so every way out of this task, Esc's abort included, stops the
    // chunk requests still running.
    let mut chunks = Chunks(std::mem::take(&mut r.chunks));
    // The un-normalised take isn't needed again: free it now rather than after the request.
    let samples = audio::normalize(&std::mem::take(&mut recording.samples));
    let Some(speech) = audio::trim_silence(&samples, audio::TARGET_RATE) else {
        drop(chunks);
        let silent = recording.peak < 0.002;
        let msg = if silent { "Microphone is silent. Check Settings › Microphone." } else { "No speech detected. Try speaking again." };
        emit_for(app, session, OverlayState { phase: "error", message: msg.into(), action: if silent { "openAudio" } else { "" }, ..Default::default() });
        return Ok(());
    };
    let speech_ms = speech.len() as u64 * 1000 / audio::TARGET_RATE as u64;
    if speech_ms < 250 && chunks.0.is_empty() {
        emit_for(app, session, OverlayState { phase: "idle", ..Default::default() });
        return Ok(());
    }
    let speech_samples = speech.len();
    let speech_at = speech_range(&samples, speech);
    let wav_path = recordings_dir().join(format!("{}.wav", chrono::Local::now().format("%Y%m%d-%H%M%S-%3f")));
    // Encoding and writing a long recording (up to tens of MB) runs on a blocking thread, not on
    // this async one. It is still awaited here, so the audio is on disk before any request.
    let path = wav_path.clone();
    let written = tokio::task::spawn_blocking(move || {
        let wav = audio::encode_wav(&samples[speech_at], audio::TARGET_RATE);
        // A recording that couldn't be written (disk full, no access) has no audio to retry from.
        let saved = match std::fs::write(&path, &wav) {
            Ok(()) => true,
            Err(e) => {
                log::error!("could not save the recording to {}: {e}", path.display());
                false
            }
        };
        (samples, wav, saved)
    })
    .await;
    let Ok((samples, wav, saved)) = written else {
        drop(chunks);
        return Err(Fail("Couldn't save the recording. Try again.".into(), ""));
    };

    let mut entry = Entry {
        mode: mode_name(r.mode).into(),
        app: r.ctx.app_name.clone(),
        process: r.ctx.process.clone(),
        duration_ms: recording.duration_ms as i64,
        audio_path: if saved { wav_path.to_string_lossy().into() } else { String::new() },
        status: "failed".into(),
        ..Default::default()
    };

    let key = match state.key() {
        Some(k) => k,
        None => {
            entry.error = OrError::NoKey.to_string();
            if !s.history_enabled {
                // History is off: nothing will ever point at this recording.
                let _ = std::fs::remove_file(&wav_path);
            } else {
                state.history.insert(&entry);
            }
            return Err(OrError::NoKey.into());
        }
    };

    // Command and Ask read the selection while the audio uploads.
    let wants_selection = matches!(r.mode, Action::Command | Action::Ask);
    let hold = r.selection_hold.take();
    let sel_task = if wants_selection {
        Some(tokio::task::spawn_blocking(move || {
            let sel = insert::capture_selection();
            drop(hold); // only now may an earlier dictation's paste go ahead
            sel
        }))
    } else {
        drop(hold);
        None
    };

    // Transcribe: earlier chunks are (mostly) done already; only the tail is new work.
    let stt: Result<Transcript, OrError> = if chunks.0.is_empty() {
        transcribe_wav(&s, &key, &wav, speech_ms).await
    } else {
        let tail_samples = &samples[r.chunk_start.min(samples.len())..];
        let tail = audio::trim_silence(tail_samples, audio::TARGET_RATE).map(|t| audio::encode_wav(t, audio::TARGET_RATE));
        let t0 = Instant::now();
        let tail_fut = async {
            match &tail {
                Some(w) => transcribe_retrying(&s, &key, w, (w.len() as u64 / 32).max(1), "the last chunk").await.map(Some),
                None => Ok(None),
            }
        };
        // The first failure ends both: the remaining chunk requests are stopped and the tail's
        // request is dropped with its future.
        match tokio::try_join!(collect_chunks(std::mem::take(&mut chunks.0)), tail_fut) {
            Ok(((head, cost), tail_t)) => {
                let tail_text = tail_t.as_ref().map(|t| t.text.clone()).unwrap_or_default();
                Ok(Transcript {
                    text: format!("{head} {tail_text}").trim().to_string(),
                    model: s.stt_model.clone(),
                    ms: t0.elapsed().as_millis() as u64,
                    cost: Some(cost + tail_t.and_then(|t| t.cost).unwrap_or(0.0)),
                })
            }
            Err(e) if whole_clip_fallback(speech_samples, &e) => {
                log::warn!("a chunk failed ({e}); the recording is short, so transcribing it whole");
                transcribe_wav(&s, &key, &wav, speech_ms).await
            }
            Err(e) => {
                log::warn!("a chunk failed ({e}); not sending {speech_ms} ms of speech again in one request");
                Err(e)
            }
        }
    };

    let transcript = match stt {
        Ok(t) => t,
        Err(e) => {
            entry.error = e.to_string();
            if s.history_enabled {
                state.history.insert(&entry);
            } else {
                // History is off: nothing will ever point at this recording.
                let _ = std::fs::remove_file(&wav_path);
            }
            let mut f: Fail = e.into();
            if f.1 == "openHistory" {
                // An Ask or Edit is saved but can't be retried (retry_refusal), so it isn't offered.
                if saved && s.history_enabled && retry_refusal(mode_name(r.mode)).is_none() {
                    f.0 = format!("{} — audio is saved. Retry from History.", f.0);
                } else {
                    // Nothing in History to retry from.
                    f.1 = "";
                }
            }
            return Err(f);
        }
    };
    entry.raw = transcript.text.clone();
    entry.stt_model = transcript.model.clone();
    entry.stt_ms = transcript.ms as i64;
    entry.cost = transcript.cost.unwrap_or(0.0);

    if transcript.text.trim().is_empty() {
        emit_for(app, session, OverlayState { phase: "error", message: "No speech detected".into(), ..Default::default() });
        let _ = std::fs::remove_file(&wav_path);
        return Ok(());
    }

    let selection = match sel_task {
        Some(t) => t.await.ok().flatten(),
        None => None,
    };

    if let Some(rx) = r.screen.take() {
        // The read ran while the user spoke; a slow one gets a moment more, never longer.
        if let Ok(Ok(sc)) = tokio::time::timeout(Duration::from_millis(150), rx).await {
            r.ctx.screen = Some(Arc::new(sc));
        }
    }

    // An Edit or Ask whose model call fails keeps no History entry: its recording goes with it,
    // and the error doesn't send the user to History for something that isn't there.
    let model_failed = |e: OrError| -> Fail {
        let _ = std::fs::remove_file(&wav_path);
        let mut f = Fail::from(e);
        if f.1 == "openHistory" {
            f.1 = "";
        }
        f
    };
    let (final_text, llm_ms, style) = match r.mode {
        Action::Command => {
            // "new line" or "bullet point" in an instruction is something to do, said to the model;
            // turning it into a line break here would garble the instruction.
            let ic = settings::CleanupSettings { spoken_formatting: false, ..settings::CleanupSettings::default() };
            let instruction = cleanup::local_pass(&transcript.text, &ic, &s.dictionary, &[], &s.language);
            let (messages, opts) = command_request(&s, &instruction, selection.as_deref(), &r.ctx.app_name);
            let (out, ms, cost) = if s.live_preview {
                emit_live_text(app, session, "transcribed", "command", transcript.text.clone(), instruction.clone());
                let mut acc = String::new();
                let mut last_emit = Instant::now() - Duration::from_secs(1);
                let instr = instruction.clone();
                or::chat_stream_priced(&key, &s.ask_model, &messages, &opts, |delta| {
                    acc.push_str(delta);
                    if last_emit.elapsed() >= Duration::from_millis(32) {
                        let preview = acc.trim_start();
                        if !preview.is_empty() {
                            last_emit = Instant::now();
                            emit_live_text(app, session, "editing", "command", instr.clone(), preview.to_string());
                        }
                    }
                })
                .await
                .map_err(model_failed)?
            } else {
                or::chat_priced(&key, &s.ask_model, &messages, &opts).await.map_err(model_failed)?
            };
            entry.cost += cost;
            let said = format!("{instruction}\n{}", selection.as_deref().unwrap_or(""));
            (cleanup::sanitize_llm_output(&out, &said, cleanup::Reply::Edit), ms, if selection.is_some() { "Edit selection".into() } else { "Write".into() })
        }
        Action::Ask => {
            if s.live_preview && r.circles.is_some() {
                let heard = transcript.text.trim().to_string();
                if !heard.is_empty() {
                    emit_live_text(app, session, "transcribed", "ask", transcript.text.clone(), heard);
                }
            }
            let circles = match r.circles.take() {
                Some(rx) => tokio::time::timeout(Duration::from_millis(2500), rx).await.ok().and_then(|c| c.ok()),
                None => None,
            };
            position_overlay_for_assistant(app, &s, r.ctx.hwnd);
            let input = crate::assistant::TurnInput {
                question: transcript.text.clone(),
                selection: selection.clone(),
                ctx: r.ctx.clone(),
                circles,
                duration_ms: recording.duration_ms as u64,
            };
            let t = crate::assistant::turn(app, state, &key, input).await.map_err(model_failed)?;
            if t.replaced {
                // A newer Ask owns the card, History's next entry and Copy/Insert; this one's
                // partial answer goes nowhere.
                let _ = std::fs::remove_file(&wav_path);
                return Ok(());
            }
            entry.cost += t.cost;
            (t.text, t.llm_ms, "Assistant".into())
        }
        _ => {
            let (text, ms, style, cost) = if s.live_preview {
                let (c, _) = s.cleanup_for(&r.ctx.process);
                let local_now = cleanup::local_pass(&transcript.text, &c, &s.dictionary, &s.snippets, &s.language);
                emit_live_text(app, session, "transcribed", "dictate", transcript.text.clone(), local_now.clone());
                let raw_for_stream = local_now;
                clean_priced_streaming(&s, &key, &transcript.text, &r.ctx, |partial| {
                    emit_live_text(app, session, "editing", "dictate", raw_for_stream.clone(), partial.to_string());
                })
                .await
            } else {
                clean_priced(&s, &key, &transcript.text, &r.ctx).await
            };
            entry.cost += cost;
            (text, ms, style)
        }
    };

    entry.llm_ms = llm_ms as i64;
    entry.style = style;
    entry.text = final_text.clone();
    entry.words = history::word_count(&final_text);

    if r.mode == Action::Ask {
        entry.total_ms = released.elapsed().as_millis() as i64;
        entry.status = "ok".into();
        finalize_audio(&s, &mut entry, &wav_path);
        if s.history_enabled {
            state.history.insert(&entry);
            let _ = app.emit_to("overlay", "vellum://answers", ());
        }
        // The conversation card already shows the answer; Copy and Insert use this.
        *state.overlay_result.lock() = Some((final_text, r.ctx.clone()));
        return Ok(());
    }

    if final_text.trim().is_empty() {
        emit_for(app, session, OverlayState { phase: "error", message: "Nothing to insert. Try dictating again.".into(), ..Default::default() });
        let _ = std::fs::remove_file(&wav_path);
        return Ok(());
    }
    let mut to_insert = final_text.clone();
    if s.trailing_space && r.mode == Action::Dictate && !to_insert.ends_with('\n') && !to_insert.ends_with(' ') {
        to_insert.push(' ');
    }
    let paste = s.insert_method == InsertMethod::Paste;
    let restore = s.restore_clipboard;
    let smart_space = s.smart_spacing && r.mode == Action::Dictate;
    let outcome = tokio::task::spawn_blocking(move || {
        // Continuing after a word ("…the end.|" then a new dictation) gets a space first. Read
        // from the field itself, so a new or empty field never starts with one.
        if smart_space {
            if let (Some(Some(prev)), Some(next)) = (context::char_before_caret(Duration::from_millis(180)), to_insert.chars().next()) {
                if context::needs_space_between(prev, next) {
                    to_insert.insert(0, ' ');
                }
            }
        }
        insert::insert(&to_insert, paste, restore)
    })
    .await;
    let unpasted = matches!(&outcome, Ok(o) if o.method == "clipboard");

    entry.total_ms = released.elapsed().as_millis() as i64;
    entry.status = "ok".into();
    finalize_audio(&s, &mut entry, &wav_path);
    if s.history_enabled {
        state.history.insert(&entry);
        let (process, path) = (r.ctx.process.clone(), r.ctx.path.clone());
        tokio::task::spawn_blocking(move || crate::appicon::remember(&process, &path));
    }
    if r.mode == Action::Dictate && s.assistant_memory && s.assistant_auto_memory && s.assistant_dictation_memory {
        crate::curator::note_dictation(&final_text, &r.ctx);
    }
    *state.overlay_result.lock() = Some((final_text.clone(), r.ctx.clone()));
    if let Ok(o) = &outcome {
        if unpasted {
            report_unpasted(app, o);
            return Ok(());
        }
        log::info!("inserted by {}", o.method);
    }
    if s.live_preview {
        emit_live_text(app, session, "done", mode_name(r.mode), transcript.text.clone(), final_text.clone());
    }
    emit_for(app, session, OverlayState { phase: "done", mode: mode_name(r.mode), text: final_text, app: r.ctx.app_name.clone(), ms: entry.total_ms as u64, ..Default::default() });
    Ok(())
}

fn finalize_audio(s: &Settings, entry: &mut Entry, path: &std::path::Path) {
    if !s.keep_audio || !s.history_enabled {
        let _ = std::fs::remove_file(path);
        entry.audio_path.clear();
    }
}

/// Retry re-runs transcription and dictation cleanup only, so it refuses the entries where that
/// would save the wrong thing. On a question to the assistant it would put the cleaned question
/// where the answer belongs (and into Answers as if it were one). On an Edit (mode "command") it
/// would save the cleaned instruction as the edited text, and the selection it applied to is gone.
fn retry_refusal(mode: &str) -> Option<&'static str> {
    match mode {
        "ask" => Some("Retry works on dictations. Ask the assistant again to get a new answer."),
        "command" => Some("Retry works on dictations. This was an edit, and its selection is gone: select the text again and redo the edit."),
        _ => None,
    }
}

/// Re-run a saved recording (History -> Retry). Returns the updated entry; does not insert.
pub async fn retry(state: &Arc<AppState>, id: i64) -> Result<Entry, String> {
    let mut e = state.history.get(id).ok_or("History entry not found")?;
    if let Some(why) = retry_refusal(&e.mode) {
        return Err(why.into());
    }
    if e.audio_path.is_empty() {
        return Err("No saved audio is available to retry this entry.".into());
    }
    let wav = std::fs::read(&e.audio_path).map_err(|_| "The saved audio file for this entry is missing.".to_string())?;
    let s = state.settings();
    let key = state.key().ok_or_else(|| OrError::NoKey.to_string())?;
    let t = transcribe_wav(&s, &key, &wav, e.duration_ms as u64).await.map_err(|e| e.to_string())?;
    let ctx = AppContext { process: e.process.clone(), app_name: e.app.clone(), ..Default::default() };
    let (text, llm_ms, style, clean_cost) = clean_priced(&s, &key, &t.text, &ctx).await;
    // What this retry spent joins what the entry already cost.
    e.cost += t.cost.unwrap_or(0.0) + clean_cost;
    e.raw = t.text;
    e.text = text;
    e.words = history::word_count(&e.text);
    e.stt_model = t.model;
    e.stt_ms = t.ms as i64;
    e.llm_ms = llm_ms as i64;
    e.style = style;
    e.status = "ok".into();
    e.error.clear();
    if !s.keep_audio {
        let _ = std::fs::remove_file(&e.audio_path);
        e.audio_path.clear();
    }
    state.history.update(&e);
    Ok(e)
}

/// Where the single overlay window is anchored inside the target monitor's work area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayAnchor {
    BottomCenter,
    TopCenter,
    LeftEdge,
    RightEdge,
}

impl OverlayAnchor {
    pub fn from_position(pos: &settings::OverlayPosition) -> Self {
        match pos {
            settings::OverlayPosition::BottomCenter => Self::BottomCenter,
            settings::OverlayPosition::TopCenter => Self::TopCenter,
        }
    }

    pub fn for_assistant(s: &Settings) -> Self {
        match s.assistant_position {
            settings::AssistantPosition::WithPill => Self::from_position(&s.overlay_position),
            settings::AssistantPosition::TopCenter => Self::TopCenter,
            settings::AssistantPosition::BottomCenter => Self::BottomCenter,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BottomCenter => "bottomCenter",
            Self::TopCenter => "topCenter",
            Self::LeftEdge => "leftEdge",
            Self::RightEdge => "rightEdge",
        }
    }
}

static LAST_ANCHOR: Mutex<OverlayAnchor> = Mutex::new(OverlayAnchor::BottomCenter);

/// Place the overlay at the pill's configured edge (bottom or top centre) of `hwnd`'s monitor.
pub fn position_overlay(app: &AppHandle, s: &Settings, hwnd: isize) {
    position_overlay_anchor(app, OverlayAnchor::from_position(&s.overlay_position), hwnd);
}

/// Place the overlay where the live Assistant card is configured to appear.
pub fn position_overlay_for_assistant(app: &AppHandle, s: &Settings, hwnd: isize) {
    position_overlay_anchor(app, OverlayAnchor::for_assistant(s), hwnd);
}

/// Snap the overlay back to the pill's resting edge on whichever monitor currently holds it.
/// Used after an edge-docked Answers panel or a displaced Assistant card closes.
pub fn restore_overlay_position(app: &AppHandle) {
    let s = app.state::<Arc<AppState>>().settings();
    let target = OverlayAnchor::from_position(&s.overlay_position);
    if *LAST_ANCHOR.lock() == target {
        return;
    }
    let hwnd = app
        .get_webview_window("overlay")
        .and_then(|w| crate::hwnd_of(&w))
        .map_or(0, |h| h.0 as isize);
    position_overlay_anchor(app, target, hwnd);
}

/// Place the overlay at `anchor` on the monitor that contains `hwnd`.
///
/// Windows rescales the overlay when it lands on a monitor with another scale (it keeps its
/// logical size). Placed with the size it had on the old monitor, it sat too high, or under the
/// taskbar, once rescaled. So its size and margin come from the target monitor's scale, and after
/// a move between scales it is lined up once more with the size and place it actually got.
pub fn position_overlay_anchor(app: &AppHandle, anchor: OverlayAnchor, hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTOPRIMARY};
    let mon = unsafe { MonitorFromWindow(HWND(hwnd as *mut _), MONITOR_DEFAULTTOPRIMARY) };
    position_overlay_on_monitor(app, anchor, mon);
}

/// Place the overlay at `anchor` on the monitor that contains the screen point `(px, py)`.
pub fn position_overlay_at_point(app: &AppHandle, anchor: OverlayAnchor, px: i32, py: i32) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
    let mon = unsafe { MonitorFromPoint(POINT { x: px, y: py }, MONITOR_DEFAULTTOPRIMARY) };
    position_overlay_on_monitor(app, anchor, mon);
}

fn position_overlay_on_monitor(app: &AppHandle, anchor: OverlayAnchor, mon: windows::Win32::Graphics::Gdi::HMONITOR) {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let Some(w) = app.get_webview_window("overlay") else { return };
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut dpi_y) = (0u32, 0u32);
    let ok = unsafe {
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y).is_err() {
            dpi = 0;
        }
        GetMonitorInfoW(mon, &mut mi).as_bool()
    };
    if !ok {
        return;
    }
    let wa = mi.rcWork;
    let work = (wa.left, wa.top, wa.right, wa.bottom);
    let size = w.outer_size().unwrap_or(tauri::PhysicalSize::new(520, 520));
    let from = w.scale_factor().unwrap_or(1.0);
    // An unknown monitor DPI keeps the window's own scale: placed as before this change.
    let to = if dpi == 0 { from } else { f64::from(dpi) / 96.0 };
    let (x, y) = overlay_origin_anchor(work, size_at_scale((size.width, size.height), from, to), to, anchor);
    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
    if (from - to).abs() > 1e-6 {
        // Windows rescaled the window during the move, by its own rounding and to a place of its
        // own choosing. Both reads queue behind the move on the UI thread, so they see the result.
        if let (Ok(got), Ok(at)) = (w.outer_size(), w.outer_position()) {
            let (x2, y2) = overlay_origin_anchor(work, (got.width, got.height), to, anchor);
            if (x2, y2) != (at.x, at.y) {
                log::info!("overlay moved to a {to}x monitor landed at {},{}; lining it up at {x2},{y2}", at.x, at.y);
                let _ = w.set_position(tauri::PhysicalPosition::new(x2, y2));
            }
        }
    }
    {
        let mut last = LAST_ANCHOR.lock();
        if *last != anchor {
            *last = anchor;
            let _ = app.emit_to("overlay", "vellum://overlay-anchor", anchor.as_str());
        }
    }
    crate::show_no_activate(&w);
}

/// The window's physical size once on a monitor at scale `to`: the same logical size, rounded as
/// Tauri rounds it.
fn size_at_scale((w, h): (u32, u32), from: f64, to: f64) -> (u32, u32) {
    if from <= 0.0 || to <= 0.0 || (from - to).abs() <= 1e-6 {
        return (w, h);
    }
    let at = |v: u32| (f64::from(v) / from * to).round() as u32;
    (at(w), at(h))
}

/// The overlay's top-left corner for a given `OverlayAnchor` inside the work area (physical px).
/// TopCenter and Left/RightEdge dock flush against the screen bezel so the macOS-style top notch
/// and side history notch grow organically out of the display edge; BottomCenter keeps a 4 px
/// logical margin above the taskbar.
fn overlay_origin_anchor((left, top, right, bottom): (i32, i32, i32, i32), (w, h): (u32, u32), scale: f64, anchor: OverlayAnchor) -> (i32, i32) {
    let margin = (4.0 * scale.max(1.0)).round() as i32;
    match anchor {
        OverlayAnchor::BottomCenter => (left + ((right - left) - w as i32) / 2, bottom - h as i32 - margin),
        OverlayAnchor::TopCenter => (left + ((right - left) - w as i32) / 2, top),
        OverlayAnchor::LeftEdge => (left, top + ((bottom - top) - h as i32) / 2),
        OverlayAnchor::RightEdge => (right - w as i32, top + ((bottom - top) - h as i32) / 2),
    }
}

#[cfg(test)]
fn overlay_origin(work: (i32, i32, i32, i32), size: (u32, u32), scale: f64, at: &settings::OverlayPosition) -> (i32, i32) {
    overlay_origin_anchor(work, size, scale, OverlayAnchor::from_position(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tick must sit on Windows' 15.625 ms timer grid, or its wakes alternate between two
    /// spacings and the pill's wave scrolls unevenly. Chunking keeps its 375 ms pause.
    #[test]
    fn level_tick_sits_on_the_windows_timer_grid() {
        assert_eq!(TICK.as_micros() % 15_625, 0);
        assert_eq!(TICK.as_micros() * QUIET_TICKS as u128, 375_000);
    }

    /// Only a short chunked recording is sent again whole after a chunk failed, and only for a
    /// failure another request might fix.
    #[test]
    fn whole_clip_fallback_only_for_short_recordings_and_fixable_failures() {
        let timeout = OrError::Timeout;
        assert!(whole_clip_fallback(CHUNK_MIN_SAMPLES + 1, &timeout));
        assert!(whole_clip_fallback(WHOLE_CLIP_FALLBACK_SAMPLES, &timeout));
        assert!(whole_clip_fallback(WHOLE_CLIP_FALLBACK_SAMPLES, &OrError::Api(502, "bad gateway".into())));
        assert!(!whole_clip_fallback(WHOLE_CLIP_FALLBACK_SAMPLES + 1, &timeout));
        // Ten minutes of speech: never one 19 MB request.
        assert!(!whole_clip_fallback(audio::TARGET_RATE as usize * 600, &OrError::Network("reset".into())));
        // A key or credit problem fails the same way whatever is sent.
        assert!(!whole_clip_fallback(CHUNK_MIN_SAMPLES + 1, &OrError::NoCredits));
        assert!(!whole_clip_fallback(CHUNK_MIN_SAMPLES + 1, &OrError::KeyLimit));
        assert!(!whole_clip_fallback(CHUNK_MIN_SAMPLES + 1, &OrError::Unauthorized));
        // A transient in-flight budget hold IS retryable on a short clip.
        assert!(whole_clip_fallback(CHUNK_MIN_SAMPLES + 1, &OrError::InFlightBudget(Some(120))));
        assert!(!whole_clip_fallback(WHOLE_CLIP_FALLBACK_SAMPLES + 1, &OrError::InFlightBudget(Some(120))));
        // Overlay action hints: credit/key limits open Account; transient in-flight holds offer History.
        assert_eq!(Fail::from(OrError::NoCredits).1, "openAccount");
        assert_eq!(Fail::from(OrError::KeyLimit).1, "openAccount");
        assert_eq!(Fail::from(OrError::InFlightBudget(Some(120))).1, "openHistory");
        // A recording with chunks is longer than one chunk, so the short case can occur at all.
        assert!(WHOLE_CLIP_FALLBACK_SAMPLES > CHUNK_MIN_SAMPLES);
    }

    fn chunk(r: Result<Transcript, OrError>, after: Duration) -> ChunkTask {
        tokio::spawn(async move {
            tokio::time::sleep(after).await;
            r
        })
    }

    /// An aborted task ends the next time the runtime gets to it.
    async fn ended(h: &tokio::task::AbortHandle) -> bool {
        for _ in 0..200 {
            if h.is_finished() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        false
    }

    fn said(text: &str, cost: f64) -> Result<Transcript, OrError> {
        Ok(Transcript { text: text.into(), model: String::new(), ms: 0, cost: Some(cost) })
    }

    #[tokio::test]
    async fn chunks_join_in_order_whatever_order_they_finish() {
        let chunks = vec![chunk(said("one", 0.1), Duration::from_millis(30)), chunk(said("  ", 0.0), Duration::ZERO), chunk(said("three", 0.2), Duration::from_millis(5))];
        let (text, cost) = collect_chunks(chunks).await.unwrap();
        assert_eq!(text, "one three");
        assert!((cost - 0.3).abs() < 1e-9);
    }

    /// The first failure ends the wait at once and stops the chunk requests still running.
    #[tokio::test]
    async fn a_failed_chunk_stops_the_others() {
        let slow = chunk(said("late", 0.0), Duration::from_secs(30));
        let slow_abort = slow.abort_handle();
        let chunks = vec![slow, chunk(Err(OrError::Timeout), Duration::from_millis(5))];
        let t0 = Instant::now();
        let r = tokio::time::timeout(Duration::from_secs(5), collect_chunks(chunks)).await.expect("waited on the slow chunk");
        assert!(matches!(r, Err(OrError::Timeout)));
        assert!(t0.elapsed() < Duration::from_secs(5));
        assert!(ended(&slow_abort).await, "the slow chunk was left running");
    }

    /// Canceling the recording while its chunks are awaited stops them too.
    #[tokio::test]
    async fn dropping_the_wait_stops_the_chunks() {
        let slow = chunk(said("late", 0.0), Duration::from_secs(30));
        let slow_abort = slow.abort_handle();
        let wait = tokio::spawn(collect_chunks(vec![slow]));
        tokio::time::sleep(Duration::from_millis(10)).await;
        wait.abort();
        let _ = wait.await;
        assert!(ended(&slow_abort).await, "the chunk outlived its recording");
    }

    /// Simulates overlapping chunks + tail sharing a 1-permit STT gate: max in-flight stays 1,
    /// and aborting a running or queued chunk releases the permit so the next call proceeds.
    #[tokio::test]
    async fn stt_gate_serialises_concurrent_chunks_and_recovers_on_abort() {
        use std::sync::atomic::AtomicUsize;
        let gate = Arc::new(tokio::sync::Semaphore::new(1));
        let in_flight = Arc::new(AtomicUsize::new(0));
        let max_seen = Arc::new(AtomicUsize::new(0));
        let mut tasks = vec![];
        for _ in 0..6 {
            let (g, cur, max) = (gate.clone(), in_flight.clone(), max_seen.clone());
            tasks.push(tokio::spawn(async move {
                let _p = g.acquire().await.unwrap();
                let now = cur.fetch_add(1, Ordering::SeqCst) + 1;
                max.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(8)).await;
                cur.fetch_sub(1, Ordering::SeqCst);
            }));
        }
        for t in tasks {
            t.await.unwrap();
        }
        assert_eq!(max_seen.load(Ordering::SeqCst), 1, "two STT calls overlapped");

        // Aborting a task holding the permit must return it so the next dictation isn't blocked.
        let g = gate.clone();
        let holder = tokio::spawn(async move {
            let _p = g.acquire().await.unwrap();
            tokio::time::sleep(Duration::from_secs(30)).await;
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
        holder.abort();
        let _ = holder.await;
        assert!(tokio::time::timeout(Duration::from_millis(200), gate.acquire()).await.is_ok(), "permit leaked after abort");
    }

    /// Live: verifies `key_info` reads both account credit and key limit, and runs two rounds of
    /// concurrent chunks + tail through `transcribe_wav` and `collect_chunks` without tripping
    /// OpenRouter's 402 in-flight budget limit. Spends ~$0.0006.
    /// `cargo test --lib pipeline::tests::live_chunked_stt_and_key_info -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_chunked_stt_and_key_info() {
        let key = crate::secrets::get_key().expect("an OpenRouter key in Credential Manager");
        let before = or::key_info(&key).await.expect("key_info before");
        println!(
            "BEFORE: account_remaining={:?} (credits={:?}, usage={:?}) | key_remaining={:?} of {:?}",
            before.account_remaining, before.account_credits, before.account_usage, before.limit_remaining, before.limit
        );
        assert!(before.account_remaining.is_some(), "expected /api/v1/credits to populate account_remaining");
        assert!(before.limit_remaining.is_some(), "expected /api/v1/key to populate limit_remaining");

        // 1-second 16 kHz mono WAV tone.
        let samples: Vec<i16> = (0..audio::TARGET_RATE as usize)
            .map(|i| ((2.0 * std::f32::consts::PI * 440.0 * i as f32 / audio::TARGET_RATE as f32).sin() * 1000.0) as i16)
            .collect();
        let wav = Arc::new(audio::encode_wav(&samples, audio::TARGET_RATE));
        let s = Arc::new(Settings {
            stt_model: settings::DEFAULT_STT_MODEL.into(),
            stt_fallback_model: settings::DEFAULT_STT_FALLBACK.into(),
            ..Settings::default()
        });

        for round in 1..=2 {
            let t0 = Instant::now();
            // Spawn 4 chunks concurrently, then run tail concurrently with collect_chunks — the
            // exact concurrency shape of a long chunked dictation on key release.
            let mut chunks: Vec<ChunkTask> = vec![];
            for n in 1..=4 {
                let (s2, k2, w2) = (s.clone(), key.clone(), wav.clone());
                chunks.push(tokio::spawn(async move {
                    transcribe_retrying(&s2, &k2, &w2, 1000, &format!("round {round} chunk {n}")).await
                }));
            }
            let tail_label = format!("round {round} tail");
            let tail_fut = transcribe_retrying(&s, &key, &wav, 1000, &tail_label);
            let ((_, chunks_cost), tail_t) = tokio::try_join!(collect_chunks(chunks), tail_fut)
                .unwrap_or_else(|e| panic!("round {round} failed: {e}"));
            let total_cost = chunks_cost + tail_t.cost.unwrap_or(0.0);
            println!("ROUND {round}: 5/5 chunks+tail succeeded in {} ms (cost=${total_cost:.6})", t0.elapsed().as_millis());
        }

        tokio::time::sleep(Duration::from_secs(2)).await;
        let after = or::key_info(&key).await.expect("key_info after");
        println!(
            "AFTER:  account_remaining={:?} (credits={:?}, usage={:?}) | key_remaining={:?} of {:?}",
            after.account_remaining, after.account_credits, after.account_usage, after.limit_remaining, after.limit
        );
        assert!(after.account_usage.unwrap() >= before.account_usage.unwrap(), "account_usage should not go backwards");
        assert!(after.usage.unwrap() >= before.usage.unwrap(), "key usage should not go backwards");
    }

    #[test]
    fn speech_range_finds_the_trimmed_slice() {
        let whole: Vec<i16> = (0..100).collect();
        assert_eq!(speech_range(&whole, &whole[20..70]), 20..70);
        assert_eq!(speech_range(&whole, &whole[..]), 0..100);
        assert_eq!(speech_range(&whole, &whole[100..]), 100..100);
    }

    /// Retry would save a cleaned-up instruction as an Edit's result, or a cleaned question as an
    /// answer: both are refused, and dictations (failed ones included) are not.
    #[test]
    fn retry_refuses_edits_and_answers() {
        assert!(retry_refusal("command").is_some_and(|m| m.contains("edit")));
        assert!(retry_refusal("ask").is_some());
        assert!(retry_refusal("dictate").is_none());
    }

    #[test]
    fn overlay_size_follows_the_target_monitors_scale() {
        assert_eq!(size_at_scale((520, 440), 1.0, 1.0), (520, 440));
        assert_eq!(size_at_scale((520, 440), 1.0, 1.5), (780, 660));
        assert_eq!(size_at_scale((780, 660), 1.5, 1.0), (520, 440));
        assert_eq!(size_at_scale((650, 550), 1.25, 1.75), (910, 770));
        // A bad scale leaves the size alone rather than dividing by zero.
        assert_eq!(size_at_scale((520, 440), 0.0, 1.5), (520, 440));
    }

    /// From a 100% monitor to a 150% one whose taskbar is 72 px: placed with the old 440 px
    /// height, the rescaled 660 px window ran 220 px below the work area, under the taskbar.
    #[test]
    fn overlay_sits_inside_the_target_work_area() {
        use settings::OverlayPosition::{BottomCenter, TopCenter};
        let work = (1920, 0, 1920 + 2560, 1440 - 72);
        let size = size_at_scale((520, 440), 1.0, 1.5);
        let (x, y) = overlay_origin(work, size, 1.5, &BottomCenter);
        assert_eq!(x, 1920 + (2560 - 780) / 2);
        assert_eq!(y + size.1 as i32, work.3 - 6);
        // TopCenter docks flush to the top bezel (y = work.1) for the macOS-style top notch.
        assert_eq!(overlay_origin(work, size, 1.5, &TopCenter), (x, 0));
        // At 100% BottomCenter keeps its 4 px margin above the taskbar.
        let primary = (0, 0, 1920, 1032);
        assert_eq!(overlay_origin(primary, (520, 440), 1.0, &BottomCenter), (700, 1032 - 440 - 4));
        // Left and right edge notches dock flush against the screen edge and centre vertically.
        assert_eq!(overlay_origin_anchor(primary, (520, 440), 1.0, OverlayAnchor::LeftEdge), (0, (1032 - 440) / 2));
        assert_eq!(overlay_origin_anchor(primary, (520, 440), 1.0, OverlayAnchor::RightEdge), (1920 - 520, (1032 - 440) / 2));
        assert_eq!(overlay_origin_anchor(work, size, 1.5, OverlayAnchor::LeftEdge), (1920, (work.3 - size.1 as i32) / 2));
        assert_eq!(overlay_origin_anchor(work, size, 1.5, OverlayAnchor::RightEdge), (work.2 - size.0 as i32, (work.3 - size.1 as i32) / 2));
    }

    #[test]
    fn live_preview_model_respects_zdr_and_supported_languages() {
        let mut s = Settings::default();
        assert_eq!(live_preview_model(&s), Some(settings::LIVE_PREVIEW_STT_MODEL));
        s.language = "en".into();
        assert_eq!(live_preview_model(&s), Some(settings::LIVE_PREVIEW_STT_MODEL));
        s.language = "es".into();
        assert_eq!(live_preview_model(&s), Some(settings::LIVE_PREVIEW_STT_MODEL));
        // Languages outside Cohere's 14-language set skip Nano preview refinement.
        s.language = "ru".into();
        assert_eq!(live_preview_model(&s), None);
        // Zero Data Retention always skips Nano (no ZDR endpoint on OpenRouter).
        s.language = "auto".into();
        s.zero_data_retention = true;
        assert_eq!(live_preview_model(&s), None);
    }

    #[test]
    fn preview_covers_dictate_edit_and_ask_with_mode_specific_formatting() {
        assert!(supports_live_preview(Action::Dictate));
        assert!(supports_live_preview(Action::Command));
        assert!(supports_live_preview(Action::Ask));
        assert!(!supports_live_preview(Action::PasteLast));

        let mut s = Settings::default();
        s.dictionary.push(settings::DictionaryEntry {
            id: "1".into(),
            term: "Vellum".into(),
            sounds_like: vec!["vellim".into()],
        });
        s.snippets.push(settings::Snippet {
            id: "1".into(),
            trigger: "my email".into(),
            expansion: "owner@example.com".into(),
        });

        // Dictate expands spoken formatting and snippets while cleaning hesitations and dictionary terms.
        let dictated = format_live_preview(Action::Dictate, "uh hello vellim new line my email", &s, "notepad.exe");
        assert!(dictated.contains("Vellum"), "expected dictionary spelling in {dictated:?}");
        assert!(dictated.contains('\n'), "expected spoken new line in {dictated:?}");
        assert!(dictated.to_ascii_lowercase().contains("owner@example.com"), "expected snippet expansion in {dictated:?}");

        // Edit and Ask keep spoken formatting phrases and snippets literal while still cleaning hesitations
        // and applying dictionary spellings.
        for mode in [Action::Command, Action::Ask] {
            let out = format_live_preview(mode, "uh check vellim new line my email", &s, "notepad.exe");
            assert!(out.contains("Vellum"), "mode {mode:?} lost dictionary term: {out:?}");
            assert!(!out.contains('\n'), "mode {mode:?} should not expand spoken new line: {out:?}");
            assert!(!out.to_ascii_lowercase().contains("owner@example.com"), "mode {mode:?} should not expand snippets: {out:?}");
            assert!(!out.to_lowercase().starts_with("uh "), "mode {mode:?} should trim hesitations: {out:?}");
        }

        // Raw dictation mode leaves Dictate untouched without disabling Edit/Ask hesitation & dictionary cleanup.
        s.cleanup.level = settings::CleanupLevel::Raw;
        assert_eq!(format_live_preview(Action::Dictate, "  uh vellim  ", &s, "notepad.exe"), "uh vellim");
        assert_eq!(format_live_preview(Action::Command, "uh make vellim shorter", &s, "notepad.exe"), "Make Vellum shorter");
        assert_eq!(format_live_preview(Action::Ask, "uh ask vellim today", &s, "notepad.exe"), "Ask Vellum today");
    }
}
