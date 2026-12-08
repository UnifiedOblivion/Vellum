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
use std::sync::atomic::{AtomicBool, Ordering};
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

/// Pure hit-test for the screen-edge Answers dock trigger strip: within 6 logical px of the
/// chosen work-area edge, inside the middle 38% vertically.
fn edge_hit(pos: AnswersPosition, px: i32, py: i32, (left, top, right, bottom): (i32, i32, i32, i32), scale: f64) -> Option<EdgeSide> {
    let height = bottom - top;
    if height <= 0 {
        return None;
    }
    let band_top = top + (height * 31) / 100;
    let band_bot = bottom - (height * 31) / 100;
    if py < band_top || py > band_bot {
        return None;
    }
    let strip = (9.0 * scale.max(1.0)).round() as i32;
    match pos {
        AnswersPosition::LeftEdge if px >= left && px <= left + strip => Some(EdgeSide::Left),
        AnswersPosition::RightEdge if px <= right && px >= right - strip => Some(EdgeSide::Right),
        _ => None,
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
const LEAVE_CLOSE_GRACE: Duration = Duration::from_millis(320);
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
static ANSWERS_POS: Mutex<AnswersPosition> = Mutex::new(AnswersPosition::WithPill);
static EDGE_DOCK: Mutex<Option<EdgeSide>> = Mutex::new(None);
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

/// The pointer watcher, so a change here is looked at now instead of after the current nap (or,
/// with nothing to watch, at all: it sleeps until woken).
static WATCHER: Mutex<Option<std::thread::Thread>> = Mutex::new(None);
/// Esc went down while the menu was open (hotkey.rs, which swallows it so the app behind never
/// sees it); the watcher closes the menu.
static ESC: AtomicBool = AtomicBool::new(false);

fn wake() {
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
    *ANSWERS_POS.lock() = pos;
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

/// Dismiss any open edge-docked Answers panel immediately (e.g. when a dictation or live card
/// takes over the single overlay window).
pub fn clear_edge_dock(app: &AppHandle) {
    crate::sliver::hide(app);
    if EDGE_DOCK.lock().take().is_some() {
        let _ = app.emit_to("overlay", "vellum://edge-dock", "none");
        let _ = app.emit_to("overlay", "vellum://edge-restored", ());
    }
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
            let _ = app.emit_to("overlay", "vellum://edge-dock", "none");
            let h = app.clone();
            tauri::async_runtime::spawn(async move {
                // Wait for the panel's 110 ms close slide before moving the window back to the
                // pill's edge, so the resting pill never flashes at the side of the screen.
                tokio::time::sleep(Duration::from_millis(130)).await;
                if EDGE_DOCK.lock().is_none()
                    && !CARD.load(Ordering::Relaxed)
                    && !MENU.load(Ordering::Relaxed)
                    && !crate::hotkey::is_busy()
                {
                    crate::pipeline::restore_overlay_position(&h);
                }
                let _ = h.emit_to("overlay", "vellum://edge-restored", ());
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

/// How long the pointer must dwell on a screen edge before the Answers dock slides out, so
/// crossing the seam between two monitors never triggers it accidentally.
const EDGE_DWELL: Duration = Duration::from_millis(90);

fn watch(app: AppHandle) {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect, IsWindow};
    // Registered from inside the thread, before its first look at the zones: a change made
    // before this is seen by that look, and one made after it wakes the thread, so the first
    // zones the overlay reports can never be missed while it sleeps.
    *WATCHER.lock() = Some(std::thread::current());
    let mut was_down = false;
    let mut edge_dwell: Option<(EdgeSide, Instant)> = None;
    let mut near_edge = false;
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
            let nap = if idle_never && !hover && !near_edge { 100 } else { NEAR };
            std::thread::park_timeout(Duration::from_millis(nap));
        } else {
            // Hidden, hidden for the hour, or a live state with nothing to click: nothing can be
            // hovered, so sleep until set_zones, set_menu or set_answers_position changes that.
            edge_dwell = None;
            near_edge = false;
            crate::sliver::hide(&app);
            std::thread::park();
        }
        // Read after the nap: a wake from set_menu must see the menu it just opened.
        let menu_open = MENU.load(Ordering::Relaxed);
        let card = CARD.load(Ordering::Relaxed);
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
        let mut p = POINT::default();
        let mut r = RECT::default();
        if unsafe { GetCursorPos(&mut p).is_err() || GetWindowRect(hwnd, &mut r).is_err() } {
            continue;
        }

        // Side-edge Answers dock reveal + visible resting native sliver (idle only).
        if edge_enabled && !menu_open && !card && EDGE_DOCK.lock().is_none() && !crate::hotkey::is_busy() {
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let (mut mdpi, mut mdpi_y) = (0u32, 0u32);
            let ok = unsafe {
                let mon = MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY);
                if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut mdpi, &mut mdpi_y).is_err() {
                    mdpi = 0;
                }
                GetMonitorInfoW(mon, &mut mi).as_bool()
            };
            if ok {
                let wa = mi.rcWork;
                let work = (wa.left, wa.top, wa.right, wa.bottom);
                let mscale = if mdpi == 0 { scale } else { f64::from(mdpi) / 96.0 };
                let sliver_side = match ans_pos {
                    AnswersPosition::LeftEdge => Some(crate::sliver::Side::Left),
                    AnswersPosition::RightEdge => Some(crate::sliver::Side::Right),
                    _ => None,
                };
                crate::sliver::sync(&app, sliver_side, work, mscale);
                near_edge = near_edge_band(ans_pos, p.x, p.y, work, mscale);
                if let Some(side) = edge_hit(ans_pos, p.x, p.y, work, mscale) {
                    let triggered = match edge_dwell {
                        Some((s, since)) if s == side => since.elapsed() >= EDGE_DWELL,
                        _ => {
                            edge_dwell = Some((side, Instant::now()));
                            false
                        }
                    };
                    if triggered {
                        edge_dwell = None;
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
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 2, 520, work, 1.0), Some(EdgeSide::Left));
        assert_eq!(edge_hit(AnswersPosition::RightEdge, 2, 520, work, 1.0), None);
        assert_eq!(edge_hit(AnswersPosition::WithPill, 2, 520, work, 1.0), None);
        // Too far from the edge or in the top/bottom corners does not trigger.
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 14, 520, work, 1.0), None);
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 1, 80, work, 1.0), None);
        assert_eq!(edge_hit(AnswersPosition::LeftEdge, 1, 980, work, 1.0), None);
        // Right edge scales strip width at 150% DPI (9 px).
        assert_eq!(edge_hit(AnswersPosition::RightEdge, 1912, 520, work, 1.5), Some(EdgeSide::Right));
        assert_eq!(edge_hit(AnswersPosition::RightEdge, 1905, 520, work, 1.5), None);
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
}
