//! The pill's pointer life: hover reveal, clicks and its menu (Settings > General > Pill).
//!
//! The overlay window stays click-through so it never blocks the app underneath. This module
//! watches the pointer (GetCursorPos about 30 times a second, a few microseconds each, never
//! waiting on the UI thread, and not at all while nothing the pointer could reach is drawn) and lets
//! clicks through only while the pointer is over the pill's hot area or its open menu, or while a
//! card (an answer or an error) is up. The overlay reports those areas in CSS pixels whenever its
//! layout changes (`pill_zones`).

use crate::hotkey::HotkeyEvent;
use crate::pipeline::OverlayAnchor;
use crate::settings::{AnswersPosition, IdlePill};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EdgeSide {
    Left,
    Right,
}

impl EdgeSide {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    const fn anchor(self) -> OverlayAnchor {
        match self {
            Self::Left => OverlayAnchor::LeftEdge,
            Self::Right => OverlayAnchor::RightEdge,
        }
    }
}

/// Pure hit-test for the screen-edge Answers dock trigger strip:
/// - Directly over the visible 118 px resting sliver (`±61 px` around vertical centre), matches the
///   full 16 logical px tab width so hovering any pixel of the tab opens the sidebar.
/// - Elsewhere in the middle 38% trigger band (or anywhere when the sliver is hidden at rest),
///   uses a tight 6 logical px screen-edge rail so scrollbars and edge nav rails stay unobstructed.
fn edge_hit(
    pos: AnswersPosition,
    px: i32,
    py: i32,
    (left, top, right, bottom): (i32, i32, i32, i32),
    scale: f64,
    sliver_visible: bool,
) -> Option<EdgeSide> {
    let height = bottom - top;
    if height <= 0 {
        return None;
    }
    let scale = scale.max(1.0);
    let cy = top + height / 2;
    let sliver_half = (61.0 * scale).round() as i32;
    let half_band = ((height * 19) / 100).max(sliver_half);
    let band_top = (cy - half_band).max(top);
    let band_bot = (cy + half_band).min(bottom);
    if py < band_top || py > band_bot {
        return None;
    }
    let over_sliver = sliver_visible && (py - cy).abs() <= sliver_half;
    let logical_strip = if over_sliver { 16.0 } else { 6.0 };
    let strip = (logical_strip * scale).round() as i32;
    match pos {
        AnswersPosition::LeftEdge if px >= left && px <= left + strip => Some(EdgeSide::Left),
        AnswersPosition::RightEdge if px <= right && px >= right - strip => Some(EdgeSide::Right),
        _ => None,
    }
}

/// Hysteresis check for clearing `EDGE_REARM` after a close or dictation: the pointer must move at
/// least 32 logical px away from the active edge (or outside the vertical trigger band) before
/// edge-hover can open the sidebar again.
fn edge_rearm_cleared(
    pos: AnswersPosition,
    px: i32,
    py: i32,
    (left, top, right, bottom): (i32, i32, i32, i32),
    scale: f64,
) -> bool {
    let height = bottom - top;
    if height <= 0 {
        return true;
    }
    let scale = scale.max(1.0);
    let cy = top + height / 2;
    let half_band = ((height * 19) / 100).max((61.0 * scale).round() as i32);
    if py < (cy - half_band).max(top) || py > (cy + half_band).min(bottom) {
        return true;
    }
    let margin = (32.0 * scale).round() as i32;
    match pos {
        AnswersPosition::LeftEdge => px > left + margin || px < left,
        AnswersPosition::RightEdge => px < right - margin || px > right,
        _ => true,
    }
}

/// True when the pointer is within 80 logical px of the active edge trigger band, so the watcher
/// can drop from 100 ms idle sleep to 33 ms as the user approaches the edge.
fn near_edge_band(pos: AnswersPosition, px: i32, py: i32, (left, top, right, bottom): (i32, i32, i32, i32), scale: f64) -> bool {
    let height = bottom - top;
    if height <= 0 {
        return false;
    }
    let band_top = top + (height * 22) / 100;
    let band_bot = bottom - (height * 22) / 100;
    if py < band_top || py > band_bot {
        return false;
    }
    let reach = (80.0 * scale.max(1.0)).round() as i32;
    match pos {
        AnswersPosition::LeftEdge => px >= left && px <= left + reach,
        AnswersPosition::RightEdge => px <= right && px >= right - reach,
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, Default, serde::Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

#[derive(Default)]
struct Zones {
    /// Where the pointer reveals and reaches the pill, already padded by the overlay.
    hot: Option<Rect>,
    /// The Answers companion beside the pill, with the gap to the pill bridged, while it shows.
    /// Its own rectangle, so the strip around the pill never grows to cover empty desktop.
    aside: Option<Rect>,
    /// The open menu or Answers panel, while it is open.
    menu: Option<Rect>,
}

impl Zones {
    fn hovered(&self, x: f64, y: f64, menu_open: bool) -> bool {
        self.hot.is_some_and(|h| h.contains(x, y))
            || self.aside.is_some_and(|a| a.contains(x, y))
            || (menu_open && self.menu.is_some_and(|m| m.contains(x, y)))
    }

    fn any(&self) -> bool {
        self.hot.is_some() || self.aside.is_some() || self.menu.is_some()
    }
}

fn should_take_clicks(card: bool, hover: bool, menu: bool, pinned: bool) -> bool {
    card || hover || (menu && !pinned)
}

/// Whether the pointer watcher has anything to look at. With no zone reported, no menu open,
/// hover cleared and no side-edge Answers dock enabled, a check can only find "not hovered" again,
/// so the watcher sleeps until `wake` instead of polling.
fn should_watch(zones: bool, menu: bool, hover: bool, edge_enabled: bool, card: bool) -> bool {
    zones || menu || hover || (edge_enabled && !card)
}

fn should_close_menu(menu_open: bool, down: bool, was_down: bool, hover: bool, esc: bool, pinned: bool) -> bool {
    menu_open && (esc || (!pinned && down && !was_down && !hover))
}

/// Grace window after the pointer leaves an unpinned side drawer or pill menu before it auto-closes.
const LEAVE_CLOSE_GRACE: Duration = Duration::from_millis(440);
/// If an edge drawer or menu opened and the pointer immediately pulled away before ever landing on
/// the reported panel rect, close it after this initial settle grace.
const INITIAL_LEAVE_GRACE: Duration = Duration::from_millis(750);

fn should_auto_close(
    menu_open: bool,
    pinned: bool,
    hover: bool,
    had_hover: bool,
    leave_elapsed: Option<Duration>,
    open_elapsed: Option<Duration>,
) -> bool {
    if !menu_open || pinned || hover {
        return false;
    }
    if had_hover {
        leave_elapsed.is_some_and(|d| d >= LEAVE_CLOSE_GRACE)
    } else {
        open_elapsed.is_some_and(|d| d >= INITIAL_LEAVE_GRACE)
    }
}

static ZONES: Mutex<Zones> = Mutex::new(Zones { hot: None, aside: None, menu: None });
static MODE: Mutex<IdlePill> = Mutex::new(IdlePill::Always);
static ANSWERS_POS: Mutex<AnswersPosition> = Mutex::new(AnswersPosition::LeftEdge);
/// Whether the resting screen-edge sliver tab is drawn while idle (when docked to LeftEdge/RightEdge).
static EDGE_SLIVER: AtomicBool = AtomicBool::new(true);
static EDGE_DOCK: Mutex<Option<EdgeSide>> = Mutex::new(None);
/// True while an edge-docked Answers sidebar is sliding closed (~150 ms) before restoring the
/// overlay window position, so the native sliver never flashes over the closing animation.
static EDGE_RESTORING: AtomicBool = AtomicBool::new(false);
/// Generation counter so an older close-restore timer can never clear a newer restore or re-open.
static EDGE_RESTORE_GEN: AtomicU64 = AtomicU64::new(0);
/// After closing an edge-docked sidebar (via ×, Esc, or outside click), require the pointer to leave
/// the edge trigger strip once before hovering re-opens it.
static EDGE_REARM: AtomicBool = AtomicBool::new(false);
/// A card is up (answer or error): the whole window takes clicks, as before this module.
static CARD: AtomicBool = AtomicBool::new(false);
static HOVER: AtomicBool = AtomicBool::new(false);
static MENU: AtomicBool = AtomicBool::new(false);
/// The open Answers sheet is pinned open: outside clicks pass through to the app underneath
/// instead of dismissing the sheet, while Esc or a new dictation still closes it.
static PINNED: AtomicBool = AtomicBool::new(false);
/// What the window was last told, so `set_ignore_cursor_events` runs only on a change.
static TAKING: AtomicBool = AtomicBool::new(false);
static SENDER: Mutex<Option<UnboundedSender<HotkeyEvent>>> = Mutex::new(None);

pub fn set_sender(tx: UnboundedSender<HotkeyEvent>) {
    *SENDER.lock() = Some(tx);
}

/// Feed a shortcut event in as if the keys had been pressed (the menu's Dictate, the pill's Stop).
pub fn send(ev: HotkeyEvent) {
    if let Some(tx) = SENDER.lock().as_ref() {
        let _ = tx.send(ev);
    }
}

/// True when the pointer is within 80 logical px of the overlay window, so the watcher keeps full
/// 30 Hz responsiveness whenever the user is anywhere near the resting pill.
fn near_pill_rect(px: i32, py: i32, (left, top, right, bottom): (i32, i32, i32, i32), scale: f64) -> bool {
    let pad = (80.0 * scale.max(1.0)).round() as i32;
    px >= left - pad && px <= right + pad && py >= top - pad && py <= bottom + pad
}

/// Adaptive watcher poll period in ms:
/// - 33 ms (30 Hz) whenever near the pill or edge trigger band, hovered, dwelling, or menu open.
/// - 50 ms (20 Hz) moving far away / 66 ms (15 Hz) still >= 1.5 s / 110 ms deep-still >= 4 s when shown.
/// - 100 ms (10 Hz) moving / 200 ms still >= 1.5 s / 260 ms deep-still >= 4 s when hidden (`Never`).
const fn watcher_nap_ms(idle_never: bool, active_near: bool, still: bool, deep_still: bool) -> u64 {
    if active_near {
        NEAR
    } else if idle_never {
        if deep_still {
            260
        } else if still {
            200
        } else {
            100
        }
    } else if deep_still {
        110
    } else if still {
        66
    } else {
        50
    }
}

/// The pointer watcher, so a change here is looked at now instead of after the current nap (or,
/// with nothing to watch, at all: it sleeps until woken).
static WATCHER: Mutex<Option<std::thread::Thread>> = Mutex::new(None);
/// Incremented on every state change (`wake`) so the watcher's stationary-cursor fast path
/// immediately runs a full re-evaluation whenever zones, menu, card, or settings change.
static WATCH_EPOCH: AtomicU64 = AtomicU64::new(0);
/// Esc went down while the menu was open (hotkey.rs, which swallows it so the app behind never
/// sees it); the watcher closes the menu.
static ESC: AtomicBool = AtomicBool::new(false);

fn wake() {
    WATCH_EPOCH.fetch_add(1, Ordering::Release);
    if let Some(t) = WATCHER.lock().as_ref() {
        t.unpark();
    }
}

/// Esc for the open menu, from the keyboard hook. Only a flag and an unpark, so the hook returns
/// at once; the menu closes on the watcher thread.
pub fn esc() {
    ESC.store(true, Ordering::Release);
    wake();
}

pub fn set_mode(app: &AppHandle, mode: IdlePill) {
    *MODE.lock() = mode;
    apply(app);
    wake();
}

pub fn set_answers_position(app: &AppHandle, pos: AnswersPosition) {
    let changed = {
        let mut guard = ANSWERS_POS.lock();
        let prev = *guard;
        *guard = pos;
        prev != pos
    };
    if changed {
        EDGE_REARM.store(false, Ordering::Release);
    }
    if !matches!(pos, AnswersPosition::LeftEdge | AnswersPosition::RightEdge) {
        crate::sliver::hide(app);
    }
    let mismatch = match *EDGE_DOCK.lock() {
        Some(EdgeSide::Left) => pos != AnswersPosition::LeftEdge,
        Some(EdgeSide::Right) => pos != AnswersPosition::RightEdge,
        None => false,
    };
    if mismatch {
        set_menu(app, false);
    }
    wake();
}

pub fn set_edge_sliver(app: &AppHandle, show: bool) {
    EDGE_SLIVER.store(show, Ordering::Release);
    if !show {
        crate::sliver::hide(app);
    }
    wake();
}

/// Dismiss any open edge-docked Answers panel immediately (e.g. when a dictation or live card
/// takes over the single overlay window). Arms `EDGE_REARM` so a pointer parked at the screen
/// edge does not immediately reopen the sidebar once the dictation finishes.
pub fn clear_edge_dock(app: &AppHandle) {
    crate::sliver::hide(app);
    EDGE_RESTORE_GEN.fetch_add(1, Ordering::AcqRel);
    EDGE_RESTORING.store(false, Ordering::Release);
    EDGE_REARM.store(true, Ordering::Release);
    if EDGE_DOCK.lock().take().is_some() {
        let _ = app.emit_to("overlay", "vellum://edge-dock", "none");
        let _ = app.emit_to("overlay", "vellum://edge-restored", ());
    }
    WATCH_EPOCH.fetch_add(1, Ordering::Release);
}

/// The phase changed: cards take clicks over the whole window.
pub fn set_card(app: &AppHandle, on: bool) {
    if on {
        clear_edge_dock(app);
    }
    CARD.store(on, Ordering::Relaxed);
    apply(app);
    wake();
}

pub fn set_zones(hot: Option<Rect>, aside: Option<Rect>, menu: Option<Rect>) {
    {
        let mut z = ZONES.lock();
        z.hot = hot;
        z.aside = aside;
        z.menu = menu;
    }
    wake();
}

/// Whether the pill's menu or Answers panel is open. The keyboard hook reads it on Esc, which it
/// swallows only while the menu is open.
pub fn menu_open() -> bool {
    MENU.load(Ordering::Relaxed)
}

pub fn set_pinned(app: &AppHandle, pinned: bool) {
    PINNED.store(pinned && MENU.load(Ordering::Relaxed), Ordering::Relaxed);
    apply(app);
    wake();
}

pub fn set_menu(app: &AppHandle, open: bool) {
    if !open {
        PINNED.store(false, Ordering::Relaxed);
    }
    if MENU.swap(open, Ordering::Relaxed) != open {
        if open {
            // An Esc meant for an earlier menu must not close this one.
            ESC.store(false, Ordering::Release);
        }
        let _ = app.emit_to("overlay", "vellum://pill-menu", open);
        if open {
            crate::memory::overlay_active(app);
        } else if !CARD.load(Ordering::Relaxed) {
            crate::memory::overlay_idle_soon(app);
        }
    }
    if !open {
        ZONES.lock().menu = None;
        if EDGE_DOCK.lock().take().is_some() {
            let gen = EDGE_RESTORE_GEN.fetch_add(1, Ordering::AcqRel) + 1;
            EDGE_RESTORING.store(true, Ordering::Release);
            EDGE_REARM.store(true, Ordering::Release);
            crate::sliver::hide(app);
            let _ = app.emit_to("overlay", "vellum://edge-dock", "none");
            let h = app.clone();
            tauri::async_runtime::spawn(async move {
                // Wait for the panel's smooth 380 ms close glide (plus IPC + compositor frame) before
                // moving the window back to the pill's edge, so neither the resting pill nor the
                // native edge sliver flashes over the closing animation.
                tokio::time::sleep(Duration::from_millis(430)).await;
                if EDGE_RESTORE_GEN.load(Ordering::Acquire) != gen {
                    return;
                }
                if EDGE_DOCK.lock().is_none()
                    && !CARD.load(Ordering::Relaxed)
                    && !MENU.load(Ordering::Relaxed)
                    && !crate::hotkey::is_busy()
                {
                    crate::pipeline::restore_overlay_position(&h);
                }
                EDGE_RESTORING.store(false, Ordering::Release);
                let _ = h.emit_to("overlay", "vellum://edge-restored", ());
                wake();
            });
        }
    }
    apply(app);
    wake();
}

/// Whether the overlay takes clicks follows the card, hover and menu flags. Callers come from the
/// pointer thread, the pipeline and commands at once, so the change runs on the UI thread, one at
/// a time, reading the flags as they are then: the last one to run always matches the latest
/// state (decided off it, two calls could land in the wrong order and leave the pill click-through
/// while a card is up, or blocking clicks with nothing showing).
fn apply(app: &AppHandle) {
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let take = should_take_clicks(
            CARD.load(Ordering::Relaxed),
            HOVER.load(Ordering::Relaxed),
            MENU.load(Ordering::Relaxed),
            PINNED.load(Ordering::Relaxed),
        );
        if TAKING.swap(take, Ordering::Relaxed) != take {
            if let Some(w) = h.get_webview_window("overlay") {
                let _ = w.set_ignore_cursor_events(!take);
            }
        }
    });
}

/// Watch the pointer for as long as Vellum runs.
pub fn start(app: AppHandle) {
    let _ = std::thread::Builder::new().name("pill-pointer".into()).spawn(move || watch(app));
}

/// The pointer check rate. It stays this fast everywhere: a pen or touch tap lands on the pill
/// with no travel to see coming, and must find it already taking clicks.
const NEAR: u64 = 33;

/// How long the pointer must dwell on an outer screen edge before the Answers dock glides out.
const EDGE_DWELL: Duration = Duration::from_millis(90);
/// Slightly longer dwell on an inner seam shared with an adjacent monitor so normal crossings
/// between displays pass straight through, while resting on that monitor's edge tab opens smoothly.
const SEAM_EDGE_DWELL: Duration = Duration::from_millis(165);

const fn edge_dwell_for(abuts_monitor: bool) -> Duration {
    if abuts_monitor { SEAM_EDGE_DWELL } else { EDGE_DWELL }
}

fn is_fullscreen_active() -> bool {
    use windows::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    matches!(
        unsafe { SHQueryUserNotificationState() },
        Ok(QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
    )
}

fn watch(app: AppHandle) {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect, IsWindow};
    // Registered from inside the thread, before its first look at the zones: a change made
    // before this is seen by that look, and one made after it wakes the thread, so the first
    // zones the overlay reports can never be missed while it sleeps.
    *WATCHER.lock() = Some(std::thread::current());
    struct CachedMonitor {
        bounds: (i32, i32, i32, i32),
        work: (i32, i32, i32, i32),
        mscale: f64,
        abuts_monitor: bool,
        ans_pos: AnswersPosition,
        at: Instant,
    }
    let mut was_down = false;
    let mut edge_dwell: Option<(EdgeSide, Instant)> = None;
    let mut near_edge = false;
    let mut near_pill = false;
    let mut fullscreen = false;
    let mut last_fs_check = Instant::now() - Duration::from_secs(1);
    let mut last_cursor: Option<(i32, i32)> = None;
    let mut still_since = Instant::now();
    let mut last_epoch = u64::MAX;
    let mut last_busy = false;
    let mut last_full_refresh = Instant::now() - Duration::from_secs(1);
    let mut mon_cache: Option<CachedMonitor> = None;
    let mut last_mon_bounds: Option<(i32, i32, i32, i32)> = None;
    let mut was_menu_open = false;
    let mut menu_opened_at: Option<Instant> = None;
    let mut menu_had_hover = false;
    let mut menu_left_at: Option<Instant> = None;
    // The overlay lives all day: its handle is looked up once (Tauri's lookup and scale factor
    // each wait on the UI thread), and the scale comes straight from the window's DPI.
    let mut overlay: Option<HWND> = None;
    loop {
        let menu_open = MENU.load(Ordering::Relaxed);
        let hover = HOVER.load(Ordering::Relaxed);
        let card = CARD.load(Ordering::Relaxed);
        let ans_pos = *ANSWERS_POS.lock();
        let edge_enabled = matches!(ans_pos, AnswersPosition::LeftEdge | AnswersPosition::RightEdge);
        if should_watch(ZONES.lock().any(), menu_open, hover, edge_enabled, card) {
            let idle_never = *MODE.lock() == IdlePill::Never && !menu_open;
            let active_near = menu_open || hover || edge_dwell.is_some() || near_edge || near_pill;
            let still_for = still_since.elapsed();
            let still = still_for >= Duration::from_millis(1500);
            let deep_still = still_for >= Duration::from_secs(4);
            let nap = watcher_nap_ms(idle_never, active_near, still, deep_still);
            std::thread::park_timeout(Duration::from_millis(nap));
        } else {
            // Hidden, hidden for the hour, or a live state with nothing to click: nothing can be
            // hovered, so sleep until set_zones, set_menu or set_answers_position changes that.
            edge_dwell = None;
            near_edge = false;
            near_pill = false;
            mon_cache = None;
            last_epoch = u64::MAX;
            crate::sliver::hide(&app);
            std::thread::park();
        }
        // Read after the nap: a wake from set_menu must see the menu it just opened.
        let menu_open = MENU.load(Ordering::Relaxed);
        let hover_now = HOVER.load(Ordering::Relaxed);
        let card = CARD.load(Ordering::Relaxed);
        let busy = crate::hotkey::is_busy();
        let epoch = WATCH_EPOCH.load(Ordering::Acquire);
        let mut p = POINT::default();
        if unsafe { GetCursorPos(&mut p).is_err() } {
            continue;
        }
        let cursor_moved = last_cursor != Some((p.x, p.y));
        if cursor_moved {
            last_cursor = Some((p.x, p.y));
            still_since = Instant::now();
        }
        let state_changed = epoch != last_epoch || busy != last_busy;
        // Stationary-cursor fast path: when the pointer has not moved and no app/overlay state
        // changed, skip redundant GDI/monitor/DPI/sliver syscalls except for a periodic 1 s
        // heartbeat (which catches fullscreen transitions or display/taskbar changes).
        if !cursor_moved
            && !state_changed
            && !menu_open
            && !hover_now
            && edge_dwell.is_none()
            && overlay.is_some()
            && last_full_refresh.elapsed() < Duration::from_secs(1)
        {
            continue;
        }
        last_epoch = epoch;
        last_busy = busy;
        last_full_refresh = Instant::now();
        if state_changed {
            mon_cache = None;
        }

        let ans_pos = *ANSWERS_POS.lock();
        let edge_enabled = matches!(ans_pos, AnswersPosition::LeftEdge | AnswersPosition::RightEdge);
        let hwnd = match overlay {
            Some(h) if unsafe { IsWindow(h).as_bool() } => h,
            _ => {
                let Some(w) = app.get_webview_window("overlay") else { continue };
                let Some(h) = crate::hwnd_of(&w) else { continue };
                overlay = Some(h);
                h
            }
        };
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        let scale = if dpi == 0 { 1.0 } else { f64::from(dpi) / 96.0 };
        let mut r = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut r).is_err() } {
            continue;
        }
        near_pill = near_pill_rect(p.x, p.y, (r.left, r.top, r.right, r.bottom), scale);

        // Side-edge Answers dock reveal + visible resting native sliver (idle only).
        let restoring = EDGE_RESTORING.load(Ordering::Acquire);
        if edge_enabled && !menu_open && !card && !restoring && EDGE_DOCK.lock().is_none() && !busy {
            let fs_interval = if near_edge { Duration::from_millis(250) } else { Duration::from_millis(500) };
            if last_fs_check.elapsed() >= fs_interval {
                fullscreen = is_fullscreen_active();
                last_fs_check = Instant::now();
            }
            if fullscreen {
                edge_dwell = None;
                near_edge = false;
                crate::sliver::hide(&app);
            } else {
                // Reuse monitor geometry/DPI/seam result while the pointer stays within the same
                // monitor rect (< 1 s old), avoiding 4 GDI/HiDPI syscalls per tick during normal mousing.
                let mon_info = match &mon_cache {
                    Some(c)
                        if c.ans_pos == ans_pos
                            && c.at.elapsed() < Duration::from_secs(1)
                            && p.x >= c.bounds.0
                            && p.x < c.bounds.2
                            && p.y >= c.bounds.1
                            && p.y < c.bounds.3 =>
                    {
                        Some((c.bounds, c.work, c.mscale, c.abuts_monitor))
                    }
                    _ => {
                        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                        let (mut mdpi, mut mdpi_y) = (0u32, 0u32);
                        let (cur_mon, ok) = unsafe {
                            let mon = MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY);
                            if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut mdpi, &mut mdpi_y).is_err() {
                                mdpi = 0;
                            }
                            (mon, GetMonitorInfoW(mon, &mut mi).as_bool())
                        };
                        if ok {
                            let wa = mi.rcWork;
                            let work = (wa.left, wa.top, wa.right, wa.bottom);
                            let bounds = (mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right, mi.rcMonitor.bottom);
                            let mscale = if mdpi == 0 { scale } else { f64::from(mdpi) / 96.0 };
                            // Detect whether another monitor shares this chosen edge so we use a
                            // slightly longer dwell on inner seams while still supporting every monitor.
                            let seam_probe = POINT {
                                x: match ans_pos {
                                    AnswersPosition::LeftEdge => mi.rcMonitor.left - 8,
                                    AnswersPosition::RightEdge => mi.rcMonitor.right + 8,
                                    _ => p.x,
                                },
                                y: (wa.top + wa.bottom) / 2,
                            };
                            let abuts_monitor = unsafe {
                                let neighbor = MonitorFromPoint(seam_probe, MONITOR_DEFAULTTONULL);
                                !neighbor.is_invalid() && neighbor != cur_mon
                            };
                            mon_cache = Some(CachedMonitor {
                                bounds,
                                work,
                                mscale,
                                abuts_monitor,
                                ans_pos,
                                at: Instant::now(),
                            });
                            Some((bounds, work, mscale, abuts_monitor))
                        } else {
                            None
                        }
                    }
                };
                if let Some((bounds, work, mscale, abuts_monitor)) = mon_info {
                    if last_mon_bounds != Some(bounds) {
                        last_mon_bounds = Some(bounds);
                        EDGE_REARM.store(false, Ordering::Release);
                        edge_dwell = None;
                    }
                    let show_sliver = EDGE_SLIVER.load(Ordering::Relaxed);
                    let sliver_side = if show_sliver {
                        match ans_pos {
                            AnswersPosition::LeftEdge => Some(crate::sliver::Side::Left),
                            AnswersPosition::RightEdge => Some(crate::sliver::Side::Right),
                            _ => None,
                        }
                    } else {
                        None
                    };
                    near_edge = near_edge_band(ans_pos, p.x, p.y, work, mscale);
                    if EDGE_REARM.load(Ordering::Acquire) && edge_rearm_cleared(ans_pos, p.x, p.y, work, mscale) {
                        EDGE_REARM.store(false, Ordering::Release);
                    }
                    let mouse_down =
                        unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 };
                    let hit = if mouse_down {
                        None
                    } else {
                        edge_hit(ans_pos, p.x, p.y, work, mscale, show_sliver)
                    };
                    let armed_hit = if EDGE_REARM.load(Ordering::Acquire) { None } else { hit };
                    crate::sliver::sync(&app, sliver_side, work, mscale, armed_hit.is_some());
                    if let Some(side) = armed_hit {
                        let dwell = edge_dwell_for(abuts_monitor);
                        let triggered = match edge_dwell {
                            Some((s, since)) if s == side => since.elapsed() >= dwell,
                            _ => {
                                edge_dwell = Some((side, Instant::now()));
                                false
                            }
                        };
                        if triggered {
                            edge_dwell = None;
                            EDGE_RESTORE_GEN.fetch_add(1, Ordering::AcqRel);
                            crate::sliver::hide(&app);
                            crate::pipeline::position_overlay_at_point(&app, side.anchor(), p.x, p.y);
                            *EDGE_DOCK.lock() = Some(side);
                            let _ = app.emit_to("overlay", "vellum://edge-dock", side.as_str());
                            set_menu(&app, true);
                            continue;
                        }
                    } else {
                        edge_dwell = None;
                    }
                }
            }
        } else {
            edge_dwell = None;
            near_edge = false;
            crate::sliver::hide(&app);
        }

        let (x, y) = (f64::from(p.x - r.left) / scale, f64::from(p.y - r.top) / scale);
        let hover = ZONES.lock().hovered(x, y, menu_open);
        if HOVER.swap(hover, Ordering::Relaxed) != hover {
            let _ = app.emit_to("overlay", "vellum://pill-hover", hover);
            apply(&app);
        }
        // Taken every time, so an Esc that arrives as the menu closes is not left for the next one.
        let esc_pressed = ESC.swap(false, Ordering::AcqRel);
        if menu_open {
            if !was_menu_open {
                was_menu_open = true;
                menu_opened_at = Some(Instant::now());
                menu_had_hover = hover;
                menu_left_at = None;
            }
            let pinned = PINNED.load(Ordering::Relaxed);
            if hover || pinned {
                if hover {
                    menu_had_hover = true;
                }
                menu_left_at = None;
            } else if menu_had_hover && menu_left_at.is_none() {
                menu_left_at = Some(Instant::now());
            }
            // A click anywhere else, Esc, or moving the pointer outside an unpinned menu/drawer
            // closes it; the overlay never takes focus to hear any of them.
            let down = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 };
            let esc = esc_pressed || (!crate::hotkey::hooked() && unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0 });
            let auto_close = should_auto_close(
                menu_open,
                pinned,
                hover,
                menu_had_hover,
                menu_left_at.map(|t| t.elapsed()),
                menu_opened_at.map(|t| t.elapsed()),
            );
            if should_close_menu(menu_open, down, was_down, hover, esc, pinned) || auto_close {
                set_menu(&app, false);
            }
            was_down = down;
        } else {
            was_down = false;
            was_menu_open = false;
            menu_opened_at = None;
            menu_had_hover = false;
            menu_left_at = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_hover_covers_hot_and_open_panel_only() {
        let z = Zones {
            hot: Some(Rect { x: 152.0, y: 384.0, w: 216.0, h: 56.0 }),
            aside: Some(Rect { x: 60.0, y: 396.0, w: 92.0, h: 32.0 }),
            menu: Some(Rect { x: 12.0, y: 40.0, w: 496.0, h: 336.0 }),
        };
        // Inside the strip around the pill, and on the Answers companion to its left.
        assert!(z.hovered(260.0, 420.0, false));
        assert!(z.hovered(80.0, 410.0, false));
        // Empty desktop below the companion stays click-through.
        assert!(!z.hovered(80.0, 435.0, false));
        // Panel area counts as hovered only while open.
        assert!(!z.hovered(200.0, 180.0, false));
        assert!(z.hovered(200.0, 180.0, true));
        // Outside both rects never counts as hovered.
        assert!(!z.hovered(4.0, 20.0, true));
    }

    #[test]
    fn menu_closes_on_fresh_outside_click_or_esc() {
        // Fresh outside press closes when unpinned.
        assert!(should_close_menu(true, true, false, false, false, false));
        // Held button outside does not re-fire.
        assert!(!should_close_menu(true, true, true, false, false, false));
        // Click inside hot zone or open panel keeps it open.
        assert!(!should_close_menu(true, true, false, true, false, false));
        // Esc closes even while hovered inside or pinned.
        assert!(should_close_menu(true, false, false, true, true, false));
        assert!(should_close_menu(true, false, false, false, true, true));
        // Outside click does not close when pinned.
        assert!(!should_close_menu(true, true, false, false, false, true));
        // Never closes when already closed.
        assert!(!should_close_menu(false, true, false, false, true, false));
    }

    #[test]
    fn watcher_sleeps_only_with_nothing_to_hover() {
        // Hidden or snoozed at rest: no zone, no menu, hover already cleared, no edge dock.
        assert!(!should_watch(false, false, false, false, false));
        // Any zone (the resting pill, the reveal strip, a notice) keeps it looking.
        assert!(should_watch(true, false, false, false, false));
        // An open menu needs the outside-click check even before its zone arrives.
        assert!(should_watch(false, true, false, false, false));
        // A hover left over when the zones went away is cleared before it sleeps.
        assert!(should_watch(false, false, true, false, false));
        // Edge-docked Answers keeps it looking while idle, but sleeps while a live card is up.
        assert!(should_watch(false, false, false, true, false));
        assert!(!should_watch(false, false, false, true, true));
        assert!(!Zones::default().any());
        assert!(Zones { aside: Some(Rect::default()), ..Default::default() }.any());
    }

    #[test]
    fn edge_hit_triggers_only_in_middle_strip_of_chosen_edge() {
        let work = (0, 0, 1920, 1040);
        // Middle of left edge (y = 520, x = 2) triggers LeftEdge only.
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 2, 520, work, 1.0, true), Some(EdgeSide::Left));
        assert_eq!(edge_hit(AnswersPosition::RightEdge, 2, 520, work, 1.0, true), None);
        assert_eq!(edge_hit(AnswersPosition::WithPill, 2, 520, work, 1.0, true), None);
        // Full 16px width triggers directly over the visible 118px sliver (y = 520 ± 61),
        // while outside the sliver's height (y = 400) or when hidden at rest uses the tight 6px rail.
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 15, 520, work, 1.0, true), Some(EdgeSide::Left));
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 15, 575, work, 1.0, true), Some(EdgeSide::Left));
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 15, 400, work, 1.0, true), None);
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 5, 400, work, 1.0, true), Some(EdgeSide::Left));
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 12, 520, work, 1.0, false), None);
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 5, 520, work, 1.0, false), Some(EdgeSide::Left));
        // Too far from the edge or in the top/bottom corners does not trigger.
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 18, 520, work, 1.0, true), None);
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 1, 80, work, 1.0, true), None);
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 1, 980, work, 1.0, true), None);
        // Right edge scales strip width at 150% DPI (16 * 1.5 = 24 px over sliver, 9 px when hidden).
        assert_eq!(edge_hit(AnswersPosition::RightEdge, 1898, 520, work, 1.5, true), Some(EdgeSide::Right));
        assert_eq!(edge_hit(AnswersPosition::RightEdge, 1892, 520, work, 1.5, true), None);
        assert_eq!(edge_hit(AnswersPosition::RightEdge, 1912, 520, work, 1.5, false), Some(EdgeSide::Right));
        assert_eq!(edge_hit(AnswersPosition::RightEdge, 1909, 520, work, 1.5, false), None);
        // Secondary monitor with positive offset works on its own left/right edge, with longer seam dwell.
        let right_mon = (1920, 0, 3840, 1040);
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 1924, 520, right_mon, 1.0, true), Some(EdgeSide::Left));
        assert_eq!(edge_hit(AnswersPosition::RightEdge, 3836, 520, right_mon, 1.0, true), Some(EdgeSide::Right));
        assert_eq!(edge_dwell_for(false), EDGE_DWELL);
        assert_eq!(edge_dwell_for(true), SEAM_EDGE_DWELL);
        assert!(SEAM_EDGE_DWELL > EDGE_DWELL);
    }

    #[test]
    fn edge_rearm_requires_hysteresis_clearance_from_edge() {
        let work = (0, 0, 1920, 1040);
        // Staying within 32px of the left edge inside the middle band keeps re-arm held.
        assert!(!edge_rearm_cleared(AnswersPosition::LeftEdge, 16, 520, work, 1.0));
        assert!(!edge_rearm_cleared(AnswersPosition::LeftEdge, 32, 520, work, 1.0));
        assert!(edge_rearm_cleared(AnswersPosition::LeftEdge, 33, 520, work, 1.0));
        // Leaving the vertical band also re-arms immediately.
        assert!(edge_rearm_cleared(AnswersPosition::LeftEdge, 2, 100, work, 1.0));
        // Scales at 150% DPI (48px on right edge).
        assert!(!edge_rearm_cleared(AnswersPosition::RightEdge, 1880, 520, work, 1.5));
        assert!(edge_rearm_cleared(AnswersPosition::RightEdge, 1870, 520, work, 1.5));
    }

    #[test]
    fn auto_closes_unpinned_menu_after_pointer_leaves() {
        // Never closes while hovered or pinned.
        assert!(!should_auto_close(true, false, true, true, Some(Duration::from_secs(2)), Some(Duration::from_secs(2))));
        assert!(!should_auto_close(true, true, false, true, Some(Duration::from_secs(2)), Some(Duration::from_secs(2))));
        // Respects the 320 ms grace after leaving.
        assert!(!should_auto_close(true, false, false, true, Some(Duration::from_millis(200)), Some(Duration::from_secs(2))));
        assert!(should_auto_close(true, false, false, true, Some(LEAVE_CLOSE_GRACE), Some(Duration::from_secs(2))));
        // If opened and pointer pulled away before ever landing on the panel, closes after initial grace.
        assert!(!should_auto_close(true, false, false, false, None, Some(Duration::from_millis(400))));
        assert!(should_auto_close(true, false, false, false, None, Some(INITIAL_LEAVE_GRACE)));
    }

    #[test]
    fn takes_clicks_only_when_interactive() {
        assert!(!should_take_clicks(false, false, false, false));
        assert!(should_take_clicks(true, false, false, false));
        assert!(should_take_clicks(false, true, false, false));
        assert!(should_take_clicks(false, false, true, false));
        // Pinned menu stays click-through outside its hovered rect so other apps stay usable.
        assert!(!should_take_clicks(false, false, true, true));
        assert!(should_take_clicks(false, true, true, true));
    }

    #[test]
    fn adaptive_watcher_nap_keeps_30hz_near_targets_and_backs_off_when_still() {
        // Near pill/edge, hovering, dwelling, or menu open always keeps 33 ms responsiveness.
        assert_eq!(watcher_nap_ms(false, true, false, false), NEAR);
        assert_eq!(watcher_nap_ms(false, true, true, false), NEAR);
        assert_eq!(watcher_nap_ms(true, true, true, true), NEAR);
        // Far away with visible pill: 50 ms moving, 66 ms still, 110 ms deep-still.
        assert_eq!(watcher_nap_ms(false, false, false, false), 50);
        assert_eq!(watcher_nap_ms(false, false, true, false), 66);
        assert_eq!(watcher_nap_ms(false, false, true, true), 110);
        // Far away with hidden pill: 100 ms moving, 200 ms still, 260 ms deep-still.
        assert_eq!(watcher_nap_ms(true, false, false, false), 100);
        assert_eq!(watcher_nap_ms(true, false, true, false), 200);
        assert_eq!(watcher_nap_ms(true, false, true, true), 260);
        // Pill proximity scales with DPI.
        let win = (700, 0, 1220, 440);
        assert!(near_pill_rect(630, 200, win, 1.0));
        assert!(!near_pill_rect(600, 200, win, 1.0));
        assert!(near_pill_rect(600, 200, win, 1.5));
    }
}
