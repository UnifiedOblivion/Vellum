//! The pill's pointer life: hover reveal, clicks and its menu (Settings > General > Pill).
//!
//! The overlay window stays click-through so it never blocks the app underneath. This module
//! watches the pointer (GetCursorPos about 30 times a second, a few microseconds each, never
//! waiting on the UI thread) and lets
//! clicks through only while the pointer is over the pill's hot area or its open menu, or while a
//! card (an answer or an error) is up. The overlay reports those areas in CSS pixels whenever its
//! layout changes (`pill_zones`).

use crate::hotkey::HotkeyEvent;
use crate::settings::IdlePill;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc::UnboundedSender;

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
}

fn should_take_clicks(card: bool, hover: bool, menu: bool) -> bool {
    card || hover || menu
}

fn should_close_menu(menu_open: bool, down: bool, was_down: bool, hover: bool, esc: bool) -> bool {
    menu_open && ((down && !was_down && !hover) || esc)
}

static ZONES: Mutex<Zones> = Mutex::new(Zones { hot: None, aside: None, menu: None });
static MODE: Mutex<IdlePill> = Mutex::new(IdlePill::Always);
/// A card is up (answer or error): the whole window takes clicks, as before this module.
static CARD: AtomicBool = AtomicBool::new(false);
static HOVER: AtomicBool = AtomicBool::new(false);
static MENU: AtomicBool = AtomicBool::new(false);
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

/// The pointer watcher, so a change here is looked at now instead of after the current nap.
static WATCHER: Mutex<Option<std::thread::Thread>> = Mutex::new(None);

fn wake() {
    if let Some(t) = WATCHER.lock().as_ref() {
        t.unpark();
    }
}

pub fn set_mode(app: &AppHandle, mode: IdlePill) {
    *MODE.lock() = mode;
    apply(app);
    wake();
}

/// The phase changed: cards take clicks over the whole window.
pub fn set_card(app: &AppHandle, on: bool) {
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

pub fn set_menu(app: &AppHandle, open: bool) {
    if MENU.swap(open, Ordering::Relaxed) != open {
        let _ = app.emit_to("overlay", "vellum://pill-menu", open);
        if open {
            crate::memory::overlay_active(app);
        } else if !CARD.load(Ordering::Relaxed) {
            crate::memory::overlay_idle_soon(app);
        }
    }
    if !open {
        ZONES.lock().menu = None;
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
        let take = should_take_clicks(CARD.load(Ordering::Relaxed), HOVER.load(Ordering::Relaxed), MENU.load(Ordering::Relaxed));
        if TAKING.swap(take, Ordering::Relaxed) != take {
            if let Some(w) = h.get_webview_window("overlay") {
                let _ = w.set_ignore_cursor_events(!take);
            }
        }
    });
}

/// Watch the pointer for as long as Vellum runs.
pub fn start(app: AppHandle) {
    if let Ok(h) = std::thread::Builder::new().name("pill-pointer".into()).spawn(move || watch(app)) {
        *WATCHER.lock() = Some(h.thread().clone());
    }
}

/// The pointer check rate. It stays this fast everywhere: a pen or touch tap lands on the pill
/// with no travel to see coming, and must find it already taking clicks.
const NEAR: u64 = 33;

fn watch(app: AppHandle) {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect, IsWindow};
    let mut was_down = false;
    // The overlay lives all day: its handle is looked up once (Tauri's lookup and scale factor
    // each wait on the UI thread), and the scale comes straight from the window's DPI.
    let mut overlay: Option<HWND> = None;
    loop {
        let idle_never = *MODE.lock() == IdlePill::Never && !MENU.load(Ordering::Relaxed);
        let nap = if idle_never && !HOVER.load(Ordering::Relaxed) { 120 } else { NEAR };
        std::thread::park_timeout(Duration::from_millis(nap));
        // Read after the nap: a wake from set_menu must see the menu it just opened.
        let menu_open = MENU.load(Ordering::Relaxed);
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
        let (x, y) = (f64::from(p.x - r.left) / scale, f64::from(p.y - r.top) / scale);
        let hover = ZONES.lock().hovered(x, y, menu_open);
        if HOVER.swap(hover, Ordering::Relaxed) != hover {
            let _ = app.emit_to("overlay", "vellum://pill-hover", hover);
            apply(&app);
        }
        if menu_open {
            // A click anywhere else, or Esc, closes the menu; it never takes focus to hear either.
            let down = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 };
            let esc = unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0 };
            if should_close_menu(menu_open, down, was_down, hover, esc) {
                set_menu(&app, false);
            }
            was_down = down;
        } else {
            was_down = false;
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
        // Fresh outside press closes.
        assert!(should_close_menu(true, true, false, false, false));
        // Held button outside does not re-fire.
        assert!(!should_close_menu(true, true, true, false, false));
        // Click inside hot zone or open panel keeps it open.
        assert!(!should_close_menu(true, true, false, true, false));
        // Esc closes even while hovered inside.
        assert!(should_close_menu(true, false, false, true, true));
        // Never closes when already closed.
        assert!(!should_close_menu(false, true, false, false, true));
    }

    #[test]
    fn takes_clicks_only_when_interactive() {
        assert!(!should_take_clicks(false, false, false));
        assert!(should_take_clicks(true, false, false));
        assert!(should_take_clicks(false, true, false));
        assert!(should_take_clicks(false, false, true));
    }
}
