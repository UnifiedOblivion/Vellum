//! Background prompts shown in the main window when they will not interrupt other work.
//!
//! Coordinates the two non-urgent yes/no prompts — an available Vellum update and newer default
//! models — behind one gate:
//! - never in a sandbox build (`sandbox::system()` false);
//! - never while dictation, Ask, or an install is running;
//! - at once while Vellum's main window is the foreground window (the user is already in Vellum,
//!   as they are right after an update restarts it); otherwise only after at least 60 seconds
//!   with no keyboard or mouse input (`GetLastInputInfo`);
//! - re-tests every 30 seconds while a prompt is waiting, and straight away when the main window
//!   gains focus; runs no timer at all when nothing is queued;
//! - never more than one prompt at a time (a second prompt waits in the queue until the first is
//!   answered and the gate opens again);
//! - shows the main window without taking focus (`open_main_no_activate`).

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::pipeline::AppState;
use crate::settings::{self, DefaultModelsDecision, ModelDiff, Settings};
use crate::update;

/// Minimum time without keyboard or mouse input before surfacing a background prompt.
const IDLE_REQUIRED: Duration = Duration::from_secs(60);
/// How often the waiter re-tests the gate while a prompt is queued (never runs when idle/empty).
const RETEST: Duration = Duration::from_secs(30);

/// Cuts the waiter's 30-second sleep short when the main window gains focus.
static WAKE: LazyLock<tokio::sync::Notify> = LazyLock::new(tokio::sync::Notify::new);

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Prompt {
    Update {
        version: String,
        current: String,
        notes: Option<String>,
    },
    DefaultModels {
        diffs: Vec<ModelDiff>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NextKind {
    Update,
    DefaultModels,
}

#[derive(Default)]
struct PromptState {
    /// Prompt currently presented in the main window (at most one at a time).
    active: Option<Prompt>,
    update_queued: bool,
    models_queued: bool,
    /// Version already prompted in this process (ask once per new version found).
    update_prompted: Option<String>,
    /// Whether the default-models prompt has already been shown in this process.
    models_prompted: bool,
    waiter_running: bool,
}

static STATE: Mutex<PromptState> = Mutex::new(PromptState {
    active: None,
    update_queued: false,
    models_queued: false,
    update_prompted: None,
    models_prompted: false,
    waiter_running: false,
});

/// Time since the last keyboard or mouse input across the Windows session.
fn idle_duration() -> Duration {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut lii = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        if !GetLastInputInfo(&mut lii).as_bool() {
            // If Windows cannot report last input, err on the side of not interrupting.
            return Duration::ZERO;
        }
        Duration::from_millis(u64::from(GetTickCount().wrapping_sub(lii.dwTime)))
    }
}

/// Whether Vellum's main window is shown, not minimized, and the foreground window.
fn main_in_front(app: &AppHandle) -> bool {
    app.get_webview_window("main").is_some_and(|w| {
        w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true) && w.is_focused().unwrap_or(false)
    })
}

/// Pure gate check: all conditions that must hold before surfacing any background prompt. The
/// idle wait only protects work in other apps, so it is skipped while Vellum is in front.
fn gate_open(
    sandbox_system: bool,
    onboarded: bool,
    busy: bool,
    installing: bool,
    has_active: bool,
    idle: Duration,
    vellum_in_front: bool,
) -> bool {
    sandbox_system && onboarded && !busy && !installing && !has_active && (vellum_in_front || idle >= IDLE_REQUIRED)
}

/// Waits out one re-test interval, or less if the main window gains focus meanwhile.
async fn wait_retest() {
    tokio::select! {
        _ = tokio::time::sleep(RETEST) => {}
        _ = WAKE.notified() => {}
    }
}

/// Called when the main window gains focus: a waiting prompt can show now instead of after the
/// rest of its 30-second re-test interval.
pub fn main_focused() {
    if STATE.lock().waiter_running {
        WAKE.notify_one();
    }
}

/// Pure queue selector: never shows two prompts at once; prioritizes an available update over
/// default models when both are queued.
fn pick_next(has_active: bool, update_ready: bool, models_ready: bool) -> Option<NextKind> {
    if has_active {
        return None;
    }
    if update_ready {
        Some(NextKind::Update)
    } else if models_ready {
        Some(NextKind::DefaultModels)
    } else {
        None
    }
}

fn mark_models_seen_silently(app: &AppHandle, state: &Arc<AppState>) {
    if state.settings().default_models_seen >= settings::DEFAULT_MODELS_REVISION {
        return;
    }
    let h = app.clone();
    let st = state.clone();
    tauri::async_runtime::spawn(async move {
        let mark = |s: &mut Settings| s.default_models_seen = s.default_models_seen.max(settings::DEFAULT_MODELS_REVISION);
        if let Err(e) = crate::edit_settings(&h, &st, mark).await {
            log::warn!("prompt: could not persist default_models_seen quietly: {e}");
        }
    });
}

/// Called once from setup: checks whether existing settings should be offered the current
/// `DEFAULT_MODELS_REVISION` (or quietly marked seen if every slot already matches).
pub fn start(app: &AppHandle, state: &Arc<AppState>) {
    if !crate::sandbox::system() {
        return;
    }
    match settings::check_default_models(&state.settings()) {
        DefaultModelsDecision::UpToDate => {}
        DefaultModelsDecision::MarkSeenSilently => mark_models_seen_silently(app, state),
        DefaultModelsDecision::Prompt(_) => {
            STATE.lock().models_queued = true;
            ensure_waiter(app);
        }
    }
}

/// Called by `update::check` when a newer version is found.
pub fn enqueue_update(app: &AppHandle) {
    if !crate::sandbox::system() {
        return;
    }
    let Some(avail) = update::current_available() else { return };
    let declined = update::declined_version();
    let just_updated = update::just_updated_on_launch();
    let should_queue = {
        let mut g = STATE.lock();
        let eligible = update::should_prompt_update(
            &avail.version,
            declined.as_deref(),
            g.update_prompted.as_deref(),
            just_updated.as_deref(),
            crate::sandbox::system(),
            false,
            false,
        );
        if eligible {
            g.update_queued = true;
        }
        eligible
    };
    if should_queue {
        ensure_waiter(app);
    }
}

/// Called by `update::check` when no update is available anymore.
pub fn clear_update() {
    STATE.lock().update_queued = false;
}

/// Called when the main window is destroyed so a closed dialog does not block a queued second prompt.
pub fn main_window_closed(app: &AppHandle) {
    let has_more = {
        let mut g = STATE.lock();
        g.active = None;
        g.update_queued || g.models_queued
    };
    if has_more {
        ensure_waiter(app);
    }
}

/// Called when onboarding finishes so any queued prompt can start waiting on the idle gate.
pub fn onboarded_changed(app: &AppHandle) {
    let has_more = {
        let g = STATE.lock();
        g.active.is_none() && (g.update_queued || g.models_queued)
    };
    if has_more {
        ensure_waiter(app);
    }
}

fn ensure_waiter(app: &AppHandle) {
    if !crate::sandbox::system() {
        return;
    }
    {
        let mut g = STATE.lock();
        if g.waiter_running || g.active.is_some() || (!g.update_queued && !g.models_queued) {
            return;
        }
        g.waiter_running = true;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let (has_work, has_active) = {
                let mut g = STATE.lock();
                if g.active.is_some() || (!g.update_queued && !g.models_queued) {
                    g.waiter_running = false;
                    return;
                }
                (true, g.active.is_some())
            };
            debug_assert!(has_work);

            let state = app.state::<Arc<AppState>>();
            let onboarded = state.settings().onboarded;
            let in_front = main_in_front(&app);
            let open = gate_open(
                crate::sandbox::system(),
                onboarded,
                crate::pipeline::busy(),
                update::is_installing(),
                has_active,
                idle_duration(),
                in_front,
            );
            if !open {
                wait_retest().await;
                continue;
            }

            if let Some(prompt) = try_materialize_next(&app, state.inner()) {
                // Show main without taking focus (unless it is already in front), then deliver
                // the prompt. If the window is newly created it will also fetch `active_prompt`
                // once mounted.
                if !in_front {
                    crate::open_main_no_activate(&app);
                }
                let _ = app.emit_to("main", "vellum://prompt", Some(prompt));
                return;
            }

            // Nothing remained eligible after re-evaluation; exit with zero idle overhead.
            {
                let mut g = STATE.lock();
                if g.active.is_some() || (!g.update_queued && !g.models_queued) {
                    g.waiter_running = false;
                    return;
                }
            }
            wait_retest().await;
        }
    });
}

/// Re-checks live state at the exact moment the gate opens and promotes at most one queued prompt
/// into `active`. Clears `waiter_running` once a prompt is activated; when nothing is promoted,
/// the waiter loop clears it as it exits.
fn try_materialize_next(app: &AppHandle, state: &Arc<AppState>) -> Option<Prompt> {
    let declined = update::declined_version();
    let just_updated = update::just_updated_on_launch();
    let avail = update::current_available();
    let current_settings = state.settings();

    let mut silently_mark_models = false;
    let prompt = {
        let mut g = STATE.lock();
        loop {
            let next = pick_next(g.active.is_some(), g.update_queued, g.models_queued);
            match next {
                // The waiter loop decides whether to stop, under its own lock, so a prompt queued
                // in between never starts a second waiter.
                None => break None,
                Some(NextKind::Update) => {
                    g.update_queued = false;
                    let eligible = avail.as_ref().filter(|a| {
                        update::should_prompt_update(
                            &a.version,
                            declined.as_deref(),
                            g.update_prompted.as_deref(),
                            just_updated.as_deref(),
                            crate::sandbox::system(),
                            crate::pipeline::busy(),
                            update::is_installing(),
                        )
                    });
                    if let Some(a) = eligible {
                        g.update_prompted = Some(a.version.clone());
                        let p = Prompt::Update {
                            version: a.version.clone(),
                            current: a.current.clone(),
                            notes: a.notes.clone(),
                        };
                        g.active = Some(p.clone());
                        g.waiter_running = false;
                        break Some(p);
                    }
                }
                Some(NextKind::DefaultModels) => {
                    g.models_queued = false;
                    if g.models_prompted {
                        continue;
                    }
                    match settings::check_default_models(&current_settings) {
                        DefaultModelsDecision::UpToDate => continue,
                        DefaultModelsDecision::MarkSeenSilently => {
                            silently_mark_models = true;
                            continue;
                        }
                        DefaultModelsDecision::Prompt(diffs) => {
                            g.models_prompted = true;
                            let p = Prompt::DefaultModels { diffs };
                            g.active = Some(p.clone());
                            g.waiter_running = false;
                            break Some(p);
                        }
                    }
                }
            }
        }
    };

    if silently_mark_models {
        mark_models_seen_silently(app, state);
    }
    prompt
}

fn finish_active(app: &AppHandle) {
    let has_more = {
        let mut g = STATE.lock();
        g.active = None;
        g.update_queued || g.models_queued
    };
    let _ = app.emit_to("main", "vellum://prompt", Option::<Prompt>::None);
    if has_more {
        ensure_waiter(app);
    }
}

#[tauri::command]
pub fn active_prompt() -> Option<Prompt> {
    STATE.lock().active.clone()
}

/// User clicked "Not now" or pressed Esc on the update prompt: persist the declined version so a
/// restart does not ask again until a newer version appears.
#[tauri::command]
pub fn update_prompt_decline(app: AppHandle, version: String) {
    update::decline_version(&version);
    finish_active(&app);
}

/// Update dialog closed after an install error (not declined; sidebar Update row stays).
#[tauri::command]
pub fn update_prompt_close(app: AppHandle) {
    finish_active(&app);
}

/// User answered the new-default-models prompt ("Switch" or "Keep mine"). Applies the pure change,
/// saves through the normal `save_settings` path, and returns the saved `Settings`.
#[tauri::command]
pub async fn models_prompt_reply(app: AppHandle, state: State<'_, Arc<AppState>>, accept: bool) -> Result<Settings, String> {
    let res = crate::edit_settings(&app, state.inner(), |s| {
        settings::apply_default_models_reply(s, accept);
    })
    .await;
    finish_active(&app);
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_requires_idle_not_busy_not_installing_onboarded_and_not_sandbox() {
        let idle_ok = Duration::from_secs(60);
        let idle_short = Duration::from_secs(59);
        assert!(gate_open(true, true, false, false, false, idle_ok, false));
        assert!(gate_open(true, true, false, false, false, Duration::from_secs(120), false));
        assert!(!gate_open(true, true, false, false, false, idle_short, false));
        assert!(!gate_open(false, true, false, false, false, idle_ok, false));
        assert!(!gate_open(true, false, false, false, false, idle_ok, false));
        assert!(!gate_open(true, true, true, false, false, idle_ok, false));
        assert!(!gate_open(true, true, false, true, false, idle_ok, false));
        assert!(!gate_open(true, true, false, false, true, idle_ok, false));
    }

    #[test]
    fn vellum_in_front_skips_only_the_idle_wait() {
        let busy_now = Duration::ZERO;
        assert!(gate_open(true, true, false, false, false, busy_now, true));
        assert!(!gate_open(false, true, false, false, false, busy_now, true));
        assert!(!gate_open(true, false, false, false, false, busy_now, true));
        assert!(!gate_open(true, true, true, false, false, busy_now, true));
        assert!(!gate_open(true, true, false, true, false, busy_now, true));
        assert!(!gate_open(true, true, false, false, true, busy_now, true));
    }

    #[test]
    fn queue_never_picks_a_second_prompt_while_one_is_active() {
        assert_eq!(pick_next(true, true, true), None);
        assert_eq!(pick_next(false, true, true), Some(NextKind::Update));
        assert_eq!(pick_next(false, false, true), Some(NextKind::DefaultModels));
        assert_eq!(pick_next(false, true, false), Some(NextKind::Update));
        assert_eq!(pick_next(false, false, false), None);
    }
}
