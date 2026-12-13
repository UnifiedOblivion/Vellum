mod agents;
mod alarm;
mod coding_agents;
mod appicon;
mod assistant;
mod audio;
mod calendar;
mod cleanup;
#[cfg(test)]
mod concise_bench;
mod context;
mod curator;
mod formats;
mod history;
mod hotkey;
mod ink;
mod insert;
mod live_stt;
mod logger;
mod mail;
mod mcp;
mod memory;
#[cfg(test)]
mod model_bench;
mod notes;
mod openrouter;
mod operate;
mod pending;
mod pill;
mod pipeline;
mod prompt;
mod recall;
mod research;
#[cfg(test)]
mod stt_bench;
mod sandbox;
mod schedule;
mod screen;
mod secrets;
mod settings;
mod sliver;
mod sounds;
mod speech;
mod sysinfo;
mod tools;
mod update;
mod vocab;
mod winsettings;

use hotkey::Action;
use pipeline::{AppState, OverlayState};
use serde::Serialize;
use settings::Settings;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_autostart::ManagerExt;

type S<'a> = State<'a, Arc<AppState>>;

/// Tauri links a different `windows` crate version, so convert its HWND by raw pointer.
pub(crate) fn hwnd_of(w: &WebviewWindow) -> Option<windows::Win32::Foundation::HWND> {
    w.hwnd().ok().map(|h| windows::Win32::Foundation::HWND(h.0 as *mut _))
}

/// Re-assert the overlay above other topmost windows without stealing focus.
/// The overlay stays "visible" to Tauri for its whole life (hiding it behind Tauri's back made
/// Tauri re-hide it on the next style change); when idle it simply draws nothing and ignores clicks.
pub fn show_no_activate(w: &WebviewWindow) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    if let Some(hwnd) = hwnd_of(w) {
        unsafe {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}

pub(crate) fn make_no_activate(w: &WebviewWindow) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    if let Some(hwnd) = hwnd_of(w) {
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize);
        }
    }
}

/// Give the window its large icon from the exe's own icon resource. Tauri sets only the small
/// one (title bar, Alt+Tab), so the taskbar fell back to Explorer's cached icon for the exe,
/// which can be a stale earlier icon after the icon set changes.
fn set_taskbar_icon(w: &WebviewWindow) {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HINSTANCE, LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;
    let Some(hwnd) = hwnd_of(w) else { return };
    unsafe {
        let Ok(module) = GetModuleHandleW(PCWSTR::null()) else { return };
        // tauri-build embeds the app icon under resource ID 32512.
        let name = PCWSTR(32512usize as *const u16);
        let load = |cx: i32, cy: i32| LoadImageW(HINSTANCE(module.0), name, IMAGE_ICON, cx, cy, LR_SHARED);
        let big = load(GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON));
        let small = load(GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        if let Ok(h) = big {
            SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(h.0 as isize));
        }
        if let Ok(h) = small {
            SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(h.0 as isize));
        }
    }
}

fn apply_bindings(s: &Settings) {
    hotkey::set_bindings(vec![
        (Action::Dictate, s.dictate_hotkey.keys.clone()),
        (Action::Command, s.command_hotkey.keys.clone()),
        (Action::Ask, s.ask_hotkey.keys.clone()),
        (Action::PasteLast, s.paste_last_hotkey.keys.clone()),
        (Action::HandsFree, s.hands_free_hotkey.keys.clone()),
    ]);
}

/// WebView2 switches for every window (they share one browser process, so they must match).
/// wry's own defaults come first; the rest switch off browser services Vellum never uses
/// (background fetches, component updates, translate, media casting, spare renderers).
pub(crate) const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,Translate,OptimizationHints,MediaRouter,SpareRendererForSitePerProcess --disable-background-networking --disable-component-update --disable-sync --disable-extensions";

/// Set when the main window is being created for a background prompt so its first paint shows
/// with `SW_SHOWNOACTIVATE` instead of stealing focus from the user's current app.
static MAIN_SHOW_SILENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Set while the main window is on screen but Tauri still records it as hidden, after
/// `show_window_no_activate`. Tauri re-hides a window it thinks is hidden on its next state change
/// (Minimize, Maximize), so the first time the window gains focus it is shown through Tauri as well;
/// by then it is already the foreground window, so nothing is taken from another app.
static MAIN_UNTRACKED_SHOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Show or surface the main window without taking focus from the user's current app.
fn show_window_no_activate(w: &WebviewWindow) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    memory::main_showing(w);
    MAIN_UNTRACKED_SHOW.store(true, Ordering::Release);
    if let Some(hwnd) = hwnd_of(w) {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            } else {
                let _ = SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
    }
}

/// Apply portable WebView2 user-data directory when running in portable mode so every window
/// shares the same self-contained browser profile inside `<exe_dir>\data\webview`.
pub(crate) fn with_webview_profile<'a, R: tauri::Runtime, M: tauri::Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    match settings::webview_data_dir() {
        Some(dir) => builder.data_directory(dir),
        None => builder,
    }
}

fn build_main_window(app: &AppHandle, url: String, focused: bool) {
    let built = with_webview_profile(
        WebviewWindowBuilder::new(app, "main", WebviewUrl::App(url.into()))
            .title("Vellum")
            .inner_size(1120.0, 740.0)
            .min_inner_size(920.0, 620.0)
            .decorations(false)
            .shadow(true)
            .theme(Some(tauri::Theme::Dark))
            // Opaque ink ground: a transparent Mica webview dimmed every colour by ~25%.
            .background_color(tauri::window::Color(11, 11, 15, 255))
            .additional_browser_args(BROWSER_ARGS)
            .center()
            .focused(focused)
            .visible(false),
    )
    .build();
    match built {
        Ok(w) => set_taskbar_icon(&w),
        Err(e) => {
            log::error!("main window: {e}");
            // No window means no Destroyed event: free a prompt that was waiting on this one.
            prompt::main_window_closed(app);
        }
    }
}

pub fn open_main(app: &AppHandle, section: Option<&str>) {
    MAIN_SHOW_SILENT.store(false, Ordering::Release);
    if let Some(w) = app.get_webview_window("main") {
        MAIN_UNTRACKED_SHOW.store(false, Ordering::Release);
        memory::main_showing(&w);
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        if let Some(sec) = section {
            let _ = w.emit("vellum://navigate", sec);
        }
        return;
    }
    let url = match section {
        Some(sec) => format!("index.html#{sec}"),
        None => "index.html".to_string(),
    };
    build_main_window(app, url, true);
}

/// Opens or reveals the main window without taking focus, for background prompts (update available,
/// new default models). When the window does not exist yet, marks it silent so `main_ready` reveals
/// it with `SW_SHOWNOACTIVATE` after first paint.
pub(crate) fn open_main_no_activate(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        show_window_no_activate(&w);
        return;
    }
    MAIN_SHOW_SILENT.store(true, Ordering::Release);
    build_main_window(app, "index.html".to_string(), false);
}

/// Called by the main window after first paint so it appears without flashing white — normally with
/// focus, or with `SW_SHOWNOACTIVATE` when opened silently for a background prompt.
#[tauri::command]
fn main_ready(app: AppHandle) {
    let silent = MAIN_SHOW_SILENT.swap(false, Ordering::AcqRel);
    if let Some(w) = app.get_webview_window("main") {
        if silent {
            show_window_no_activate(&w);
        } else {
            let _ = w.show();
        }
    }
}

fn create_overlay(app: &AppHandle) -> tauri::Result<()> {
    let w = with_webview_profile(
        WebviewWindowBuilder::new(app, "overlay", WebviewUrl::App("overlay.html".into()))
            .title("Vellum overlay")
            // Tall enough for the assistant's conversation card, or the pill's menu, above the pill.
            // Transparent and click-through outside what is drawn (pill.rs).
            .inner_size(520.0, 520.0)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .visible(false)
            .additional_browser_args(BROWSER_ARGS),
    )
    .build()?;
    make_no_activate(&w);
    let _ = w.set_ignore_cursor_events(true);
    // Shown once, at startup, while nothing else has focus to lose.
    let _ = w.show();
    Ok(())
}

// ---------- commands ----------

/// The spellings Vellum knows without being taught (code, AI tools, apps).
#[tauri::command]
fn builtin_terms() -> Vec<vocab::Group> {
    vocab::groups()
}

/// The icon of the app a dictation went into, as a PNG data URL (None when it can't be found).
#[tauri::command]
async fn app_icon(process: String) -> Option<String> {
    use base64::Engine;
    let png = tauri::async_runtime::spawn_blocking(move || appicon::get(&process)).await.ok().flatten()?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}

#[tauri::command]
fn get_settings(state: S) -> Settings {
    state.settings()
}

/// Saves from the main window and the pill, one at a time and each against the settings the one
/// before it left: as an async command a save no longer queues on the UI thread behind the others.
static SAVE_TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Async, with the file write and the start-with-Windows registry entry on a blocking thread: as
/// a plain command they ran on the UI thread, which also draws the pill.
#[tauri::command]
async fn save_settings(app: AppHandle, state: S<'_>, settings: Settings) -> Result<(), String> {
    save_settings_inner(&app, state.inner(), settings).await
}

/// Shared settings save path used by both `save_settings` and internal callers (e.g. default-models
/// prompt), so disk writes, side effects, and change events stay identical.
pub(crate) async fn save_settings_inner(app: &AppHandle, state: &Arc<AppState>, settings: Settings) -> Result<(), String> {
    let _turn = SAVE_TURN.lock().await;
    save_settings_locked(app, state, settings).await
}

/// A change made in Rust (the default-models prompt): applied to the settings as they stand once
/// this save's turn comes, so a save queued just before it is built on, not overwritten. The main
/// window gets the changed fields as a patch, so its next whole-object save doesn't undo them.
pub(crate) async fn edit_settings(app: &AppHandle, state: &Arc<AppState>, edit: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
    let _turn = SAVE_TURN.lock().await;
    let before = serde_json::to_value(state.settings()).map_err(|e| e.to_string())?;
    let mut next = state.settings();
    edit(&mut next);
    save_settings_locked(app, state, next.clone()).await?;
    let after = serde_json::to_value(&next).map_err(|e| e.to_string())?;
    if let (serde_json::Value::Object(b), serde_json::Value::Object(a)) = (before, after) {
        let patch: serde_json::Map<String, serde_json::Value> = a.into_iter().filter(|(k, v)| b.get(k) != Some(v)).collect();
        if !patch.is_empty() {
            let _ = app.emit_to("main", "vellum://settings-patch", serde_json::Value::Object(patch));
        }
    }
    Ok(next)
}

/// Pure decision for whether this process may touch Windows' `Start with Windows` Run entry.
/// Sandbox builds, `tauri dev`/debug binaries, and unbundled Cargo `target\` builds stay off it so
/// running a dev copy can never overwrite the installed app's startup path.
fn autostart_allowed(sandbox_system: bool, dev_binary: bool) -> bool {
    sandbox_system && !dev_binary
}

fn can_manage_autostart() -> bool {
    autostart_allowed(sandbox::system(), settings::is_dev_binary())
}

async fn save_settings_locked(app: &AppHandle, state: &Arc<AppState>, settings: Settings) -> Result<(), String> {
    let prev = state.settings();
    let onboarded_now = !prev.onboarded && settings.onboarded;
    let login = (prev.launch_at_login != settings.launch_at_login && can_manage_autostart()).then_some(settings.launch_at_login);
    let (h, to_disk) = (app.clone(), settings.clone());
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        settings::save(&to_disk).map_err(|e| e.to_string())?;
        if let Some(on) = login {
            let al = h.autolaunch();
            let _ = if on { al.enable() } else { al.disable() };
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;
    apply_bindings(&settings);
    if prev.input_device != settings.input_device {
        state.audio.cool();
    }
    let mic_warm_moved = prev.mic_warm != settings.mic_warm;
    // The voice's gain is read on every audio buffer, so a new volume is heard at once, even
    // part-way through an answer or the sample.
    speech::set_volume(settings.assistant_volume);
    // Sounds off closes the cue output; on, it opens with the next shortcut.
    sounds::set_enabled(settings.sounds);
    if prev.connectors != settings.connectors {
        let removed: Vec<String> = prev.connectors.iter().filter(|p| !settings.connectors.iter().any(|c| c.id == p.id)).map(|p| p.id.clone()).collect();
        mcp::want(settings.connectors.clone());
        tauri::async_runtime::spawn(async move {
            // A removed connector takes its sign-in with it.
            for id in removed {
                mcp::sign_out(&id).await;
            }
            mcp::sync().await;
        });
    }
    if prev.mail_accounts != settings.mail_accounts {
        let removed: Vec<String> = prev
            .mail_accounts
            .iter()
            .filter(|p| !settings.mail_accounts.iter().any(|a| a.id == p.id))
            .map(|p| p.id.clone())
            .collect();
        // A new account whose id an earlier one used (settings reset, an older build saving over
        // them) must not inherit that account's stored password. Connectors saves a new account
        // before its password, so nothing of the new account's is dropped here.
        let added: Vec<String> = settings
            .mail_accounts
            .iter()
            .filter(|a| !prev.mail_accounts.iter().any(|p| p.id == a.id))
            .map(|a| a.id.clone())
            .collect();
        let gone: Vec<String> = removed.into_iter().chain(added).collect();
        mail::sync_accounts(&settings.mail_accounts, &gone);
    }
    formats::set(&settings);
    let idle_pill = settings.idle_pill.clone();
    let answers_position = settings.answers_position;
    let edge_sliver = settings.edge_sliver;
    let calendar_moved = prev.calendar != settings.calendar;
    let overlay_moved = prev.overlay_position != settings.overlay_position;
    if prev.dictate_hotkey != settings.dictate_hotkey {
        if let Some(tray) = app.tray_by_id("vellum") {
            let _ = tray.set_tooltip(Some(tray_tooltip(&settings.dictate_hotkey.keys)));
        }
    }
    *state.settings.write() = settings;
    if mic_warm_moved {
        pipeline::mic_setting_changed();
    }
    if calendar_moved {
        // Another calendar or alert time: the alert loop looks again with the new settings.
        calendar::changed();
    }
    pill::set_mode(app, idle_pill);
    pill::set_answers_position(app, answers_position);
    pill::set_edge_sliver(app, edge_sliver);
    // The new settings travel with the event, so the pill and ink layer don't each ask for them
    // back (a dragged slider saves about four times a second).
    let now = state.settings();
    if overlay_moved {
        // The resting pill shows all day: move it to the new edge now, on the monitor it is on,
        // instead of at the next recording. In its own task, as the pipeline places it.
        let (h, s) = (app.clone(), now.clone());
        tauri::async_runtime::spawn(async move {
            let hwnd = h.get_webview_window("overlay").and_then(|w| hwnd_of(&w)).map_or(0, |w| w.0 as isize);
            pipeline::position_overlay(&h, &s, hwnd);
        });
    }
    let _ = app.emit_to("overlay", "vellum://settings", &now);
    // The ink layer reads the Motion setting again.
    let _ = app.emit_to("ink", "vellum://settings", &now);
    if onboarded_now {
        prompt::onboarded_changed(app);
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct KeyStatus {
    masked: Option<String>,
    from_env: bool,
}

// `async` on the slower plain commands runs them off the UI thread, which also serves the pill.
#[tauri::command(async)]
fn key_status() -> KeyStatus {
    KeyStatus { masked: secrets::masked(), from_env: std::env::var("VELLUM_OPENROUTER_KEY").map(|v| !v.is_empty()).unwrap_or(false) }
}

#[tauri::command]
async fn set_api_key(state: S<'_>, key: String) -> Result<openrouter::KeyInfo, String> {
    let key = key.trim().to_string();
    if key.is_empty() {
        secrets::set_key("").map_err(|e| e.to_string())?;
        *state.key.write() = None;
        return Err("API key removed".into());
    }
    let info = openrouter::key_info(&key).await.map_err(|e| e.to_string())?;
    secrets::set_key(&key).map_err(|e| e.to_string())?;
    *state.key.write() = Some(key);
    Ok(info)
}

#[tauri::command]
async fn key_info(state: S<'_>) -> Result<openrouter::KeyInfo, String> {
    let key = state.key().ok_or("No OpenRouter API key. Add one in Settings › Account.")?;
    openrouter::key_info(&key).await.map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn list_devices() -> Vec<String> {
    audio::list_devices()
}

#[tauri::command]
async fn list_stt_models() -> Result<Vec<openrouter::ModelInfo>, String> {
    openrouter::stt_models().await.map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn history_list(state: S, query: String, kind: Option<String>, limit: i64, offset: i64) -> Vec<history::Entry> {
    state.history.list(&query, kind.as_deref().unwrap_or(""), limit, offset)
}

/// How many entries a search finds, by kind: History's filter chips.
#[tauri::command(async)]
fn history_counts(state: S, query: String) -> history::Counts {
    state.history.counts(&query, &pending::WAITING.ids(pending::Kind::History))
}

/// The pill's lists: recent dictations (`asks` false) or recent assistant answers. Like the
/// counts, they leave out entries whose delete is waiting on its Undo.
#[tauri::command(async)]
fn history_recent(state: S, asks: bool, limit: i64) -> Vec<history::Entry> {
    state.history.recent(asks, limit.clamp(1, 100), &pending::WAITING.ids(pending::Kind::History))
}

/// Delete an entry. With `created`, only the entry made then: the delete that waited on its Undo.
#[tauri::command]
fn history_delete(app: AppHandle, state: S, id: i64, created: Option<String>) {
    pending::WAITING.drop_one(pending::Kind::History, id);
    let audio = match created {
        Some(made) => state.history.delete_made(id, &made).1,
        None => state.history.delete(id),
    };
    if let Some(p) = audio {
        let _ = std::fs::remove_file(p);
    }
    let _ = app.emit_to("overlay", "vellum://answers", ());
}

/// A delete was shown with its Undo. The row goes when the page says so, or on the way out.
#[tauri::command]
fn delete_pending(app: AppHandle, kind: pending::Kind, id: i64, created: String) {
    pending::WAITING.add(pending::Waiting { kind, id, created });
    // An Answers panel open on the pill drops the row now, as History did.
    if kind == pending::Kind::History {
        let _ = app.emit_to("overlay", "vellum://answers", ());
    }
}

/// Undo: that delete is off. False when it was not waiting any more: a way out has carried it
/// out, and the page must not put the row back.
#[tauri::command]
fn delete_pending_drop(app: AppHandle, kind: pending::Kind, id: i64) -> bool {
    let was = pending::WAITING.drop_one(kind, id);
    // And puts it back on Undo.
    if was && kind == pending::Kind::History {
        let _ = app.emit_to("overlay", "vellum://answers", ());
    }
    was
}

/// Carry out the deletes still waiting on their Undo (`pending.rs`). Every way out of the main
/// window and of the app comes through here; a second call finds nothing to do.
pub(crate) fn commit_pending(app: &AppHandle) {
    let state = app.state::<Arc<AppState>>();
    let out = pending::WAITING.commit_all(&state.history, &assistant::get().recall);
    if out.taken.is_empty() {
        return;
    }
    log::info!("deletes waiting on Undo carried out on the way out: {}", out.deleted);
    // Not every way out ends the app: the restart into an update comes through here before its
    // installer has started, and that can fail. A main window that is still open is told which
    // deletes are done, so no toast in it offers to undo a row that is gone.
    let _ = app.emit_to("main", "vellum://deletes-done", &out.taken);
    if out.deleted > 0 {
        let _ = app.emit_to("overlay", "vellum://answers", ());
    }
}

/// Async, with the delete, the VACUUM that rewrites the whole file and the recordings' removal on
/// a blocking thread: as a plain command they held the UI thread for as long as they took.
#[tauri::command]
async fn history_clear(app: AppHandle, state: S<'_>) -> Result<(), String> {
    pending::WAITING.drop_kind(pending::Kind::History);
    let st = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        st.history.clear();
        let _ = std::fs::remove_dir_all(settings::data_dir().join("recordings"));
    })
    .await
    .map_err(|e| e.to_string())?;
    let _ = app.emit_to("overlay", "vellum://answers", ());
    Ok(())
}

#[tauri::command]
async fn history_retry(state: S<'_>, id: i64) -> Result<history::Entry, String> {
    pipeline::retry(&state, id).await
}

/// Home's figures, without the entries whose delete is waiting on its Undo.
#[tauri::command(async)]
fn get_stats(state: S) -> history::Stats {
    state.history.stats(&pending::WAITING.ids(pending::Kind::History))
}

#[tauri::command]
fn copy_text(text: String) -> bool {
    insert::set_clipboard_text(&text, false)
}

#[tauri::command]
fn capture_hotkey(begin: bool) {
    if !sandbox::keys() {
        return;
    }
    if begin {
        hotkey::begin_capture();
    } else {
        hotkey::cancel_capture();
    }
}

#[tauri::command]
fn set_paused(app: AppHandle, state: S, paused: bool) {
    pause(&app, &state, paused);
}

/// The tray's "Pause shortcuts" item, kept so its tick follows a pause made anywhere.
static PAUSE_ITEM: parking_lot::Mutex<Option<CheckMenuItem<tauri::Wry>>> = parking_lot::Mutex::new(None);

/// Pause or resume shortcuts from any of the three places that offer it (the main window's dock,
/// the pill's menu, the tray): the tray's tick and both windows follow, so none of them shows a
/// stale state and a click there flips the real one.
fn pause(app: &AppHandle, state: &AppState, paused: bool) {
    state.paused.store(paused, Ordering::Relaxed);
    if let Some(item) = PAUSE_ITEM.lock().as_ref() {
        let _ = item.set_checked(paused);
    }
    let _ = app.emit("vellum://paused", paused);
}

#[tauri::command]
async fn overlay_action(app: AppHandle, state: S<'_>, action: String) -> Result<(), String> {
    let result = state.overlay_result.lock().clone();
    match action.as_str() {
        "copy" => {
            if let Some((text, _)) = result {
                insert::set_clipboard_text(&text, false);
            }
            // The card stays: the conversation may go on.
            return Ok(());
        }
        "insert" => {
            if let Some((text, ctx)) = result {
                let s = state.settings();
                tokio::task::spawn_blocking(move || {
                    use windows::Win32::Foundation::HWND;
                    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
                    unsafe {
                        let _ = SetForegroundWindow(HWND(ctx.hwnd as *mut _));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(60));
                    insert::insert(&text, s.insert_method == settings::InsertMethod::Paste, s.restore_clipboard);
                })
                .await
                .map_err(|e| e.to_string())?;
            }
        }
        // Stop talking but keep the card (and the conversation) open.
        "stop" => {
            assistant::interrupt();
            return Ok(());
        }
        "dismiss" => {
            // Closing a reminder or alarm card dismisses it.
            alarm::dismiss();
            assistant::end_conversation()
        }
        "snooze" => {
            alarm::snooze(&app, alarm::SNOOZE_MIN);
            assistant::end_conversation()
        }
        "openAccount" => open_main(&app, Some("account")),
        "openHistory" => open_main(&app, Some("history")),
        "openAudio" => open_main(&app, Some("audio")),
        "openCalendar" => open_main(&app, Some("calendar")),
        "openConnectors" => open_main(&app, Some("connectors")),
        // A research result's "Open report": the Notes page with that note open.
        a if a.starts_with("openNote:") => match a["openNote:".len()..].parse::<i64>() {
            Ok(id) => open_main(&app, Some(&format!("notes:{id}"))),
            Err(_) => open_main(&app, Some("notes")),
        },
        _ => {}
    }
    pipeline::emit_overlay(&app, OverlayState { phase: "idle", ..Default::default() });
    Ok(())
}

/// The circle-to-point layer loaded; send it whatever is already drawn.
#[tauri::command]
fn ink_ready(app: AppHandle) {
    ink::resync(&app);
}

#[tauri::command]
fn overlay_hide(app: AppHandle) {
    pill::set_card(&app, false);
    if !pill::menu_open() && !hotkey::is_busy() {
        pipeline::restore_overlay_position(&app);
    }
}

/// Where the pill reaches the pointer (`hot`) and where its open menu sits, in CSS pixels of the
/// overlay window; None for neither.
#[tauri::command]
fn pill_zones(hot: Option<pill::Rect>, aside: Option<pill::Rect>, menu: Option<pill::Rect>) {
    pill::set_zones(hot, aside, menu);
}

#[tauri::command]
fn pill_menu(app: AppHandle, open: bool) {
    pill::set_menu(&app, open);
}

#[tauri::command]
fn pill_pin(app: AppHandle, pinned: bool) {
    pill::set_pinned(&app, pinned);
}

/// A recent dictation from the pill's menu: pasted into the app you are in (the overlay never
/// takes focus), or only copied.
#[tauri::command]
fn pill_paste(app: AppHandle, state: S, text: String, copy: bool) {
    if copy {
        // Copying leaves the menu open: its button shows Copied.
        insert::set_clipboard_text(&text, false);
        return;
    }
    pill::set_menu(&app, false);
    let s = state.settings();
    std::thread::spawn(move || {
        // Left on the clipboard (an app run as administrator, keys still held): say so on the pill.
        let o = insert::insert(&text, s.insert_method == settings::InsertMethod::Paste, s.restore_clipboard);
        pipeline::report_unpasted(&app, &o);
    });
}

#[tauri::command]
fn get_paused(state: S) -> bool {
    state.paused.load(Ordering::Relaxed)
}

fn pill_open_section(action: &str) -> Option<Option<&'static str>> {
    match action {
        "openVellum" => Some(None),
        "openSettings" => Some(Some("general")),
        "openPrivacy" => Some(Some("privacy")),
        "openHistory" => Some(Some("history")),
        _ => None,
    }
}

/// The pill and its menu acting for the keyboard: "dictate" starts (or ends) a hands-free
/// dictation into the app you are in, "cancel" is Esc, "pasteLast" pastes the last dictation.
/// Async (off the UI thread): Open Vellum and Settings may create the main window, and creating a
/// window inside a synchronous command deadlocks the UI thread on Windows (the whole app froze,
/// the new window stuck on about:blank).
#[tauri::command(async)]
fn pill_action(app: AppHandle, action: String) {
    let now = std::time::Instant::now();
    if let Some(section) = pill_open_section(&action) {
        open_main(&app, section);
    } else {
        match action.as_str() {
            "dictate" => pill::send(hotkey::HotkeyEvent::Toggle(hotkey::Action::Dictate)),
            "ask" => pill::send(hotkey::HotkeyEvent::Toggle(hotkey::Action::Ask)),
            "edit" => pill::send(hotkey::HotkeyEvent::Toggle(hotkey::Action::Command)),
            // Finish whatever is recording, whichever way it started.
            "finish" => pill::send(hotkey::HotkeyEvent::Toggle(hotkey::Action::Dictate)),
            "cancel" => pill::send(hotkey::HotkeyEvent::Cancel),
            "pasteLast" => pill::send(hotkey::HotkeyEvent::Down(hotkey::Action::PasteLast, now)),
            _ => {}
        }
    }
    pill::set_menu(&app, false);
}

/// The launch intro plays once per process: the first window open after Vellum starts. Reopening
/// the window from the tray later goes straight to work.
static INTRO_TAKEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
fn take_intro() -> bool {
    // A window opened silently for a background prompt skips the splash intro without consuming it.
    if MAIN_SHOW_SILENT.load(Ordering::Acquire) {
        return false;
    }
    !INTRO_TAKEN.swap(true, Ordering::Relaxed)
}

#[tauri::command(async)]
fn app_info(app: AppHandle) -> sysinfo::AppInfo {
    let mut info = sysinfo::app_info();
    // The version the updater compares against (tauri.conf.json), so About and Updates agree.
    info.version = app.package_info().version.to_string();
    info
}

#[tauri::command]
fn open_data_dir() {
    let _ = std::process::Command::new("explorer").arg(settings::data_dir()).spawn();
}

#[tauri::command]
fn open_url(url: String) {
    if url.starts_with("https://") {
        let _ = std::process::Command::new("explorer").arg(url).spawn();
    }
}

// ---------- assistant ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VoiceKeyStatus {
    masked: Option<String>,
    from_env: bool,
    account: Option<speech::ElevenAccount>,
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DeepgramStatus {
    masked: Option<String>,
    from_env: bool,
}

#[tauri::command]
fn deepgram_status() -> DeepgramStatus {
    DeepgramStatus { masked: secrets::deepgram_masked(), from_env: secrets::deepgram_from_env() }
}

#[tauri::command]
fn set_deepgram_key(key: String) -> Result<DeepgramStatus, String> {
    secrets::set_deepgram(key.trim()).map_err(|e| e.to_string())?;
    Ok(deepgram_status())
}

#[tauri::command]
async fn eleven_status() -> VoiceKeyStatus {
    let masked = secrets::eleven_masked();
    let (account, error) = match secrets::get_eleven() {
        Some(k) => match speech::eleven_account(&k).await {
            Ok(a) => (Some(a), None),
            Err(e) => (None, Some(e)),
        },
        None => (None, None),
    };
    VoiceKeyStatus { masked, from_env: secrets::eleven_from_env(), account, error }
}

#[tauri::command]
async fn set_eleven_key(key: String) -> Result<VoiceKeyStatus, String> {
    let key = key.trim().to_string();
    if !key.is_empty() {
        speech::eleven_account(&key).await?;
    }
    secrets::set_eleven(&key).map_err(|e| e.to_string())?;
    Ok(eleven_status().await)
}

#[tauri::command]
async fn eleven_voices() -> Result<Vec<speech::VoiceInfo>, String> {
    let key = secrets::get_eleven().ok_or("No ElevenLabs API key. Add one in Assistant › Voice.")?;
    speech::eleven_voices(&key).await
}

/// OpenRouter's speech models with their voices, speed ranges and prices (cached for an hour).
#[tauri::command]
async fn speech_models() -> Result<Vec<openrouter::SpeechModel>, String> {
    openrouter::speech_models().await
}

/// Say a short line in a voice, so the owner can hear it before choosing. Each argument left out
/// comes from the saved settings; `voice` is the voice on the given (or saved) platform.
/// Resolves when the line has finished playing, or as soon as it is stopped (stop_speaking, or
/// another preview).
#[tauri::command]
async fn voice_preview(state: S<'_>, platform: Option<String>, model: Option<String>, voice: Option<String>, name: Option<String>) -> Result<(), String> {
    let mut s = state.settings();
    if let Some(p) = platform.filter(|p| p == settings::PLATFORM_OPENROUTER || p == settings::PLATFORM_ELEVENLABS) {
        s.assistant_platform = p;
    }
    if let Some(m) = model.filter(|m| !m.is_empty()) {
        s.assistant_or_model = m;
    }
    if let Some(v) = voice.filter(|v| !v.is_empty()) {
        if s.assistant_platform == settings::PLATFORM_ELEVENLABS {
            s.assistant_voice = v;
        } else {
            s.assistant_or_voice = v;
        }
    }
    assistant::interrupt();
    let v = assistant::voice(&s);
    // The sample plays at the volume on screen, not the last answer's.
    speech::set_volume(v.volume);
    let gen = speech::generation();
    let name = name.unwrap_or_default();
    let line = match (&v.cloud, name.trim()) {
        (None, _) => "Hi. This is the Windows voice, which Vellum uses when your chosen voice isn't available.".to_string(),
        (Some(_), "") => "Hi. Ask me anything, or tell me what to open, play, or remember.".to_string(),
        (Some(_), n) => format!("Hi, I'm {n}. Ask me anything, or tell me what to open, play, or remember."),
    };
    speech::speak_sample(&v, gen, &line).await?;
    speech::drained(gen).await;
    Ok(())
}

/// Ask by typing: the same turn as the Ask shortcut, from the Assistant page.
#[tauri::command]
async fn ask_text(app: AppHandle, state: S<'_>, question: String) -> Result<String, String> {
    let key = state.key().ok_or("No OpenRouter API key. Add one in Settings › Account.")?;
    let ctx = context::foreground();
    pipeline::position_overlay_for_assistant(&app, &state.settings(), ctx.hwnd);
    assistant::interrupt();
    let st = state.inner().clone();
    let t0 = std::time::Instant::now();
    let r = assistant::turn(&app, &st, &key, assistant::TurnInput { question: question.clone(), selection: None, ctx: ctx.clone(), circles: None, duration_ms: 0 })
        .await
        .map_err(|e| e.to_string())?;
    if r.replaced {
        // A newer question owns the card, History's next entry and Copy/Insert.
        return Ok(r.text);
    }
    // Saved like a spoken Ask (pipeline::process), so typed questions and Confirm/Cancel replies
    // reach History and the pill's Answers too.
    if state.settings().history_enabled && !r.text.trim().is_empty() {
        state.history.insert(&history::Entry {
            mode: "ask".into(),
            raw: question,
            text: r.text.clone(),
            app: ctx.app_name.clone(),
            process: ctx.process.clone(),
            style: "Assistant".into(),
            words: history::word_count(&r.text),
            llm_ms: r.llm_ms as i64,
            total_ms: t0.elapsed().as_millis() as i64,
            status: "ok".into(),
            cost: r.cost,
            ..Default::default()
        });
        let _ = app.emit_to("overlay", "vellum://answers", ());
    }
    *state.overlay_result.lock() = Some((r.text.clone(), ctx));
    Ok(r.text)
}

#[tauri::command]
fn stop_speaking() {
    assistant::interrupt();
}

#[tauri::command]
fn connectors_status() -> Vec<mcp::Status> {
    mcp::statuses()
}

fn connector(state: &S<'_>, id: &str) -> Result<settings::Connector, String> {
    state.settings().connectors.into_iter().find(|c| c.id == id).ok_or_else(|| "Connector not found".to_string())
}

/// OAuth sign-in in the browser; resolves when the server is connected (or sign-in failed).
#[tauri::command]
async fn connector_sign_in(state: S<'_>, id: String) -> Result<mcp::Status, String> {
    let c = connector(&state, &id)?;
    mcp::sign_in(c).await
}

#[tauri::command]
async fn connector_set_token(state: S<'_>, id: String, token: String) -> Result<mcp::Status, String> {
    let c = connector(&state, &id)?;
    mcp::set_token(&id, &token)?;
    mcp::disconnect(&id).await;
    Ok(mcp::connect(&c).await)
}

#[tauri::command]
async fn connector_sign_out(id: String) {
    mcp::sign_out(&id).await;
}

#[tauri::command]
async fn connector_reconnect(state: S<'_>, id: String) -> Result<mcp::Status, String> {
    let c = connector(&state, &id)?;
    mcp::disconnect(&id).await;
    Ok(mcp::connect(&c).await)
}

// ---------- mail ----------

fn mail_account(state: &S<'_>, id: &str) -> Result<(Vec<settings::MailAccount>, settings::MailAccount), String> {
    let all = state.settings().mail_accounts;
    let acct = all.iter().find(|a| a.id == id).cloned().ok_or_else(|| "Mail account not found".to_string())?;
    Ok((all, acct))
}

#[tauri::command]
fn mail_statuses(state: S) -> Vec<mail::MailStatus> {
    mail::statuses(&state.settings().mail_accounts)
}

#[tauri::command]
fn mail_save_password(state: S, id: String, password: String) -> Result<mail::MailStatus, String> {
    let (all, acct) = mail_account(&state, &id)?;
    mail::save_password(&all, &acct, &password)
}

#[tauri::command]
async fn mail_test(state: S<'_>, id: String) -> Result<mail::MailStatus, String> {
    let (all, acct) = mail_account(&state, &id)?;
    Ok(mail::test_connection(&all, &acct).await)
}

#[tauri::command]
fn mail_sign_out(state: S, id: String) -> Result<mail::MailStatus, String> {
    let (all, acct) = mail_account(&state, &id)?;
    Ok(mail::sign_out(&all, &acct))
}

#[tauri::command]
async fn coding_projects() -> Vec<String> {
    tokio::task::spawn_blocking(|| agents::projects().into_iter().map(|(n, _)| n).collect()).await.unwrap_or_default()
}

/// The coding agents on this PC and where each can run; looked at again when the Assistant page
/// opens (or after half a minute), never polled.
#[tauri::command]
async fn coding_agents_list() -> Vec<coding_agents::Agent> {
    tokio::task::spawn_blocking(|| coding_agents::agents(false).as_ref().clone()).await.unwrap_or_default()
}

#[tauri::command]
fn memory_list() -> Vec<recall::Fact> {
    assistant::get().recall.facts()
}

#[tauri::command]
fn memory_add(text: String) -> Option<i64> {
    assistant::get().recall.remember(&text)
}

#[tauri::command]
fn memory_update(id: i64, text: String) -> bool {
    assistant::get().recall.update_fact_manual(id, &text)
}

#[tauri::command]
fn memory_keep(id: i64) -> bool {
    assistant::get().recall.keep_fact(id)
}

#[tauri::command]
fn memory_undo(app: AppHandle, change_id: u64) -> bool {
    let ok = curator::undo_change(&assistant::get().recall, change_id);
    if ok {
        let _ = app.emit_to("main", "vellum://memory", curator::MemoryEventPayload { changes: vec![], on_card: true });
    }
    ok
}

#[tauri::command]
fn memory_delete(id: i64) -> bool {
    assistant::get().recall.forget(id)
}

#[tauri::command]
fn memory_lock(id: i64, locked: bool) -> bool {
    assistant::get().recall.set_locked(id, locked)
}

#[tauri::command]
fn memory_clear() {
    assistant::get().recall.forget_all();
}

/// Reminders, alarms and timers still to come (paused series included), and one-offs missed in
/// the last week.
#[tauri::command]
fn reminders_list() -> Vec<recall::Reminder> {
    assistant::get().recall.reminders()
}

/// Remove a reminder, alarm or timer (a whole series), or a missed one from the list.
#[tauri::command]
fn reminder_cancel(app: AppHandle, id: i64) -> bool {
    let gone = assistant::get().recall.delete_reminder(id);
    assistant::reminders_changed(&app);
    gone
}

/// Add a reminder or alarm from the app. `due` is local "YYYY-MM-DDTHH:MM"; for a series only
/// its time of day matters and it starts at the next occurrence.
#[tauri::command]
fn reminder_add(app: AppHandle, text: String, due: String, repeat: String, kind: String) -> Result<recall::Reminder, String> {
    let when = recall::parse(&due).ok_or("Select a date and time.")?;
    let rule = schedule::Repeat::parse(&repeat).ok_or("Select at least one day.")?;
    let now = chrono::Local::now().naive_local();
    let mut first = rule.first_at_or_after(when);
    if first <= now {
        first = rule.next_after(first, now).ok_or("That time has already passed. Choose a future time.")?;
    }
    if text.trim().is_empty() && kind != "alarm" {
        return Err("Enter what to be reminded about.".into());
    }
    let r = &assistant::get().recall;
    let id = r.add_scheduled(&first, &text, &kind, rule);
    assistant::reminders_changed(&app);
    r.reminder(id).ok_or_else(|| "Could not save the reminder. Try again.".into())
}

/// Pause or resume a repeating reminder or alarm.
#[tauri::command]
fn reminder_pause(app: AppHandle, id: i64, paused: bool) -> bool {
    let ok = assistant::get().recall.set_reminder_paused(id, paused, &chrono::Local::now().naive_local());
    assistant::reminders_changed(&app);
    ok
}

/// Play the alarm pattern once at the volume on screen.
#[tauri::command]
fn alarm_preview(volume: f32) {
    sounds::alarm_start(volume, false);
}

/// Cut the preview short (the page's Stop).
#[tauri::command]
fn alarm_preview_stop() {
    sounds::alarm_stop();
}

// ---------- notes ----------

#[tauri::command(async)]
fn notes_list(query: String) -> Vec<recall::NoteHit> {
    assistant::get().recall.notes(&query, 500)
}

#[tauri::command(async)]
fn note_get(id: i64) -> Option<recall::Note> {
    assistant::get().recall.note(id)
}

#[tauri::command]
fn note_add(title: String, body: String) -> Option<recall::Note> {
    let r = &assistant::get().recall;
    r.note(r.add_note(&title, &body, "note", ""))
}

#[tauri::command]
fn note_save(id: i64, title: String, body: String) -> Option<recall::Note> {
    let r = &assistant::get().recall;
    r.update_note(id, Some(&title), Some(&body)).then(|| r.note(id)).flatten()
}

#[tauri::command]
fn note_pin(id: i64, pinned: bool) -> bool {
    assistant::get().recall.set_note_pinned(id, pinned)
}

/// Delete a note. With `created`, only the note made then: the delete that waited on its Undo.
#[tauri::command]
fn note_delete(id: i64, created: Option<String>) -> bool {
    pending::WAITING.drop_one(pending::Kind::Note, id);
    let r = &assistant::get().recall;
    match created {
        Some(made) => r.delete_note_made(id, &made),
        None => r.delete_note(id),
    }
}

// ---------- calendar ----------

fn calendar_provider(provider: &str) -> Result<calendar::Provider, String> {
    calendar::Provider::from(provider).ok_or_else(|| "Choose Google, Microsoft, or On this PC".to_string())
}

#[tauri::command]
fn calendar_status(state: S) -> calendar::Status {
    calendar::status(&state.settings().calendar)
}

/// Browser sign-in; resolves with the account's address once the sign-in is kept.
#[tauri::command]
async fn calendar_sign_in(state: S<'_>, provider: String) -> Result<String, String> {
    let p = calendar_provider(&provider)?;
    calendar::sign_in(p, &state.settings().calendar).await
}

#[tauri::command]
fn calendar_sign_out(provider: String) -> Result<(), String> {
    calendar::sign_out(calendar_provider(&provider)?);
    Ok(())
}

/// A Google client secret typed under Advanced; kept encrypted, never in settings.json.
#[tauri::command]
fn calendar_set_google_secret(secret: String) -> Result<(), String> {
    calendar::set_google_secret(&secret)
}

#[tauri::command]
async fn calendar_calendars(state: S<'_>, provider: String) -> Result<Vec<calendar::CalendarInfo>, String> {
    let p = calendar_provider(&provider)?;
    calendar::calendars(p, &state.settings().calendar).await
}

#[tauri::command]
async fn calendar_upcoming(state: S<'_>, days: u32) -> Result<Vec<calendar::Event>, String> {
    calendar::upcoming(&state.settings(), days).await
}

#[tauri::command]
async fn calendar_delete_event(state: S<'_>, id: String) -> Result<(), String> {
    calendar::delete_from_app(&state.settings(), &id).await
}

/// "Add to Windows Calendar": the event as an .ics file, opened in the app Windows uses for them.
#[tauri::command]
async fn calendar_export_ics(event: calendar::Event) -> Result<(), String> {
    calendar::export(event).await
}

// ---------- tray ----------

/// The tray's hover text, naming the dictation shortcut as the Shortcuts page writes it.
fn tray_tooltip(dictate_keys: &[String]) -> String {
    if sandbox::ON {
        "Vellum sandbox — a development copy".into()
    } else if dictate_keys.is_empty() {
        "Vellum".into()
    } else {
        format!("Vellum — hold {} to dictate", dictate_keys.join("+"))
    }
}

fn build_tray(app: &AppHandle, state: Arc<AppState>) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Vellum", true, None::<&str>)?;
    let history = MenuItem::with_id(app, "history", "History", true, None::<&str>)?;
    let paste = MenuItem::with_id(app, "paste_last", "Paste last dictation", true, None::<&str>)?;
    let pause_item = CheckMenuItem::with_id(app, "pause", "Pause shortcuts", true, state.paused.load(Ordering::Relaxed), None::<&str>)?;
    *PAUSE_ITEM.lock() = Some(pause_item.clone());
    let quit = MenuItem::with_id(app, "quit", "Quit Vellum", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &history, &PredefinedMenuItem::separator(app)?, &paste, &pause_item, &PredefinedMenuItem::separator(app)?, &quit])?;
    let st = state.clone();
    TrayIconBuilder::with_id("vellum")
        .icon(app.default_window_icon().cloned().expect("icon"))
        .tooltip(tray_tooltip(&state.settings().dictate_hotkey.keys))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, ev| match ev.id().as_ref() {
            "open" => open_main(app, None),
            "history" => open_main(app, Some("history")),
            "paste_last" => {
                if let Some(e) = st.history.last_ok() {
                    let s = st.settings();
                    let app = app.clone();
                    std::thread::spawn(move || {
                        // The closing menu is still giving focus back to the app the user was in;
                        // a paste sent at once can arrive before that app has it.
                        std::thread::sleep(std::time::Duration::from_millis(80));
                        let o = insert::insert(&e.text, s.insert_method == settings::InsertMethod::Paste, s.restore_clipboard);
                        pipeline::report_unpasted(&app, &o);
                    });
                }
            }
            "pause" => {
                let p = !st.paused.load(Ordering::Relaxed);
                pause(app, &st, p);
            }
            "quit" => {
                commit_pending(app);
                app.exit(0)
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                open_main(tray.app_handle(), None);
            }
        })
        .build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    if sandbox::ON && context.config().identifier != sandbox::IDENTIFIER {
        // Without its own identifier a sandbox build would share the installed app's
        // single-instance lock and WebView2 profile. Stop before touching either.
        eprintln!("Vellum sandbox: built with identifier {:?}, expected {:?}. Refusing to start.", context.config().identifier, sandbox::IDENTIFIER);
        std::process::exit(2);
    }
    logger::init();
    let settings = settings::load();
    formats::set(&settings);
    let history = history::History::open(&settings::data_dir().join("history.db")).expect("open history database");
    for p in history.prune(settings.history_retention_days) {
        let _ = std::fs::remove_file(p);
    }
    let state = Arc::new(AppState {
        settings: parking_lot::RwLock::new(settings.clone()),
        audio: audio::Audio::spawn(),
        history,
        paused: Default::default(),
        key: parking_lot::RwLock::new(secrets::get_key()),
        overlay_result: Default::default(),
    });
    match recall::Recall::open(&settings::data_dir().join("assistant.db")) {
        Ok(r) => {
            // Learned facts nobody confirmed in half a year go; told and locked facts stay.
            let gone = r.forget_stale(recall::LEARNED_KEEP_DAYS);
            if gone > 0 {
                log::info!("memory: let go of {gone} stale learned facts");
            }
            assistant::init(r)
        }
        Err(e) => {
            log::error!("assistant memory unavailable ({e}); keeping it for this session only");
            assistant::init(recall::Recall::memory());
        }
    }
    let background = std::env::args().any(|a| a == "--background");

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| open_main(app, None)))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--background"])))
        .manage(state.clone())
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                tauri::WindowEvent::Resized(_) => memory::main_resized(window.app_handle()),
                // See MAIN_UNTRACKED_SHOW: the window is in front now, so Tauri can record it shown.
                tauri::WindowEvent::Focused(true) => {
                    if MAIN_UNTRACKED_SHOW.swap(false, Ordering::AcqRel) {
                        let _ = window.show();
                    }
                    // The user is in Vellum, so a waiting update or models prompt can show now.
                    prompt::main_focused();
                }
                // The window is gone, however it was closed (its × button, Alt+F4, the taskbar),
                // and the page's own timers went with it.
                tauri::WindowEvent::Destroyed => {
                    commit_pending(window.app_handle());
                    memory::main_closed();
                    prompt::main_window_closed(window.app_handle());
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            key_status,
            set_api_key,
            key_info,
            list_devices,
            list_stt_models,
            history_list,
            history_counts,
            history_recent,
            history_delete,
            delete_pending,
            delete_pending_drop,
            history_clear,
            history_retry,
            get_stats,
            copy_text,
            capture_hotkey,
            set_paused,
            overlay_action,
            overlay_hide,
            pill_zones,
            pill_menu,
            pill_pin,
            pill_action,
            pill_paste,
            get_paused,
            ink_ready,
            take_intro,
            main_ready,
            app_info,
            open_data_dir,
            open_url,
            app_icon,
            builtin_terms,
            eleven_status,
            set_eleven_key,
            deepgram_status,
            set_deepgram_key,
            eleven_voices,
            speech_models,
            voice_preview,
            ask_text,
            stop_speaking,
            memory_list,
            memory_add,
            memory_update,
            memory_keep,
            memory_undo,
            memory_delete,
            memory_lock,
            memory_clear,
            reminders_list,
            reminder_cancel,
            reminder_add,
            reminder_pause,
            alarm_preview,
            alarm_preview_stop,
            notes_list,
            note_get,
            note_add,
            note_save,
            note_pin,
            note_delete,
            calendar_status,
            calendar_sign_in,
            calendar_sign_out,
            calendar_set_google_secret,
            calendar_calendars,
            calendar_upcoming,
            calendar_delete_event,
            calendar_export_ics,
            connectors_status,
            connector_sign_in,
            connector_set_token,
            connector_sign_out,
            connector_reconnect,
            mail_statuses,
            mail_save_password,
            mail_test,
            mail_sign_out,
            coding_projects,
            coding_agents_list,
            update::update_status,
            update::update_check,
            update::update_download,
            update::update_apply,
            prompt::active_prompt,
            prompt::update_prompt_decline,
            prompt::update_prompt_close,
            prompt::models_prompt_reply,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            create_overlay(&handle)?;
            memory::overlay_idle_soon(&handle);
            build_tray(&handle, state.clone())?;
            sounds::preload();
            sounds::set_enabled(settings.sounds);
            apply_bindings(&settings);
            if settings.launch_at_login {
                if can_manage_autostart() {
                    let _ = handle.autolaunch().enable();
                } else if sandbox::system() && settings::is_dev_binary() {
                    log::info!("autostart: skipped in development build");
                }
            }
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            pill::set_sender(tx.clone());
            pill::set_mode(&handle, settings.idle_pill.clone());
            pill::set_answers_position(&handle, settings.answers_position);
            pill::set_edge_sliver(&handle, settings.edge_sliver);
            pill::start(handle.clone());
            hotkey::start(tx);
            let st = state.clone();
            let h2 = handle.clone();
            tauri::async_runtime::spawn(openrouter::keep_reasoning_catalog());
            tauri::async_runtime::spawn(assistant::run_reminders(handle.clone(), state.clone()));
            curator::start(handle.clone(), state.clone());
            tauri::async_runtime::spawn(calendar::run_alerts(handle.clone(), state.clone()));
            let h3 = handle.clone();
            mcp::on_change(move |list| {
                let _ = h3.emit_to("main", "vellum://connectors", list);
            });
            let h4 = handle.clone();
            mail::on_change(move |list| {
                let _ = h4.emit_to("main", "vellum://mail", list);
            });
            mcp::want(settings.connectors.clone());
            tauri::async_runtime::spawn(mcp::sync());
            tauri::async_runtime::spawn(pipeline::run(h2, st, rx));
            pipeline::position_overlay(&handle, &settings, 0);
            // After an update the installer may restart Vellum with --background; show it anyway.
            let updated = update::start(&handle);
            prompt::start(&handle, &state);
            if !background || !settings.onboarded || updated {
                open_main(&handle, None);
            }
            Ok(())
        })
        .build(context)
        .expect("error while building Vellum")
        .run(|app, event| match event {
            // Closing the main window keeps Vellum running in the tray.
            tauri::RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
            // Any other way out: an exit asked for in code, and the loop ending, which is also
            // where Windows shutting down or signing out arrives.
            tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit => commit_pending(app),
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pill_open_section_routes_main_window_targets() {
        assert_eq!(pill_open_section("openVellum"), Some(None));
        assert_eq!(pill_open_section("openSettings"), Some(Some("general")));
        assert_eq!(pill_open_section("openPrivacy"), Some(Some("privacy")));
        assert_eq!(pill_open_section("openHistory"), Some(Some("history")));
        assert_eq!(pill_open_section("dictate"), None);
        assert_eq!(pill_open_section("unknown"), None);
    }

    #[test]
    fn tray_tooltip_names_the_saved_dictation_shortcut() {
        if sandbox::ON {
            return;
        }
        let keys = |k: &[&str]| k.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(tray_tooltip(&keys(&["Ctrl", "Win"])), "Vellum — hold Ctrl+Win to dictate");
        assert_eq!(tray_tooltip(&keys(&["Alt", "F9"])), "Vellum — hold Alt+F9 to dictate");
        assert_eq!(tray_tooltip(&[]), "Vellum");
    }

    #[test]
    fn autostart_is_only_allowed_in_non_sandbox_release_installs() {
        assert!(autostart_allowed(true, false));
        assert!(!autostart_allowed(true, true));
        assert!(!autostart_allowed(false, false));
        assert!(!autostart_allowed(false, true));
    }
}
