//! Circle to point: while the Ask shortcut is held, circling something with the mouse marks it for
//! the assistant. Say "what's wrong with this" and circle the error; "move this one under that
//! one" with two circles, numbered 1 and 2 in the order drawn.
//!
//! The cursor is polled (every 8 ms) rather than hooked: a low-level mouse hook slows every other
//! window's drags and Windows drops it after a stall. Detection runs here, not in the page, so it
//! never waits on a webview. A circle is a path whose heading turns through about 340 degrees and
//! comes back near where it started; a scribble over a circle (four or more sharp reversals)
//! takes it back out. Dragging with the left button held is never a gesture.
//!
//! On release, each circle is captured at full resolution with the text inside it (Windows OCR,
//! on this PC) and the name of the control under its centre (UI Automation), plus one view of the
//! whole display with the circles drawn in. The ink layer itself is excluded from capture.
//!
//! The same layer shows what app control (operate.rs) is doing: one cue a step, on the control
//! it acts on (`cue`), held in amber while a step waits for the user's yes, and a short "Done"
//! when the run ends (`finish`). A cue is drawn on the display its control is on, in that
//! display's own physical pixels. Nothing here runs between cues: the window is hidden when the
//! last one has faded and closed after `KEEP_WINDOW` unused.

use crate::context;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

const POLL: Duration = Duration::from_millis(8);
/// More circles than this and the request gets heavy; the ninth is refused on screen.
pub const MAX_MARKS: usize = 8;
/// Travel before the pointer trail shows, so a still or nudged mouse draws nothing.
const ARM_TRAVEL: f32 = 12.0;
/// A held recording never runs this long; the poller stops on its own if nothing ends it.
const MAX_SESSION: Duration = Duration::from_secs(180);
/// The ink window closes after this long unused (it is a whole renderer process).
const KEEP_WINDOW: Duration = Duration::from_secs(300);

#[derive(Clone, Serialize)]
pub struct Mark {
    pub n: usize,
    /// The loop, relative to the display's top-left corner, physical pixels.
    pub pts: Vec<[i32; 2]>,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// When it was drawn, ms after the recording started.
    #[serde(skip)]
    pub at_ms: u64,
}

/// One circle, as the assistant receives it.
pub struct Capture {
    pub n: usize,
    pub at_ms: u64,
    pub png: Vec<u8>,
    /// Text inside the circle, read on this PC.
    pub text: String,
    /// The control under its centre, e.g. "button “Deploy”".
    pub element: String,
}

pub struct Captured {
    /// The whole display with every circle drawn in and numbered.
    pub overview: Option<Vec<u8>>,
    pub marks: Vec<Capture>,
}

struct Session {
    gen: u64,
    started: Instant,
    /// The display being drawn on: left, top, width, height (physical pixels).
    display: (i32, i32, i32, i32),
    marks: Vec<Mark>,
}

static GEN: AtomicU64 = AtomicU64::new(0);
static SESSION: Mutex<Option<Session>> = Mutex::new(None);
static LAST_USE: Mutex<Option<Instant>> = Mutex::new(None);

fn emit(app: &AppHandle, payload: serde_json::Value) {
    let _ = app.emit_to("ink", "vellum://ink", payload);
}

fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

fn display_at(x: i32, y: i32) -> (i32, i32, i32, i32) {
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(m, &mut info).as_bool() {
            let r = info.rcMonitor;
            return (r.left, r.top, r.right - r.left, r.bottom - r.top);
        }
    }
    (0, 0, 1920, 1080)
}

/// The Ask shortcut went down: start watching the mouse on the display under it.
pub fn begin(app: &AppHandle, started: Instant) {
    let gen = GEN.fetch_add(1, Ordering::AcqRel) + 1;
    let (cx, cy) = cursor();
    let display = display_at(cx, cy);
    *SESSION.lock() = Some(Session { gen, started, display, marks: vec![] });
    *LAST_USE.lock() = Some(Instant::now());
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move { show_window(&app2, gen, display) });
    let app3 = app.clone();
    let _ = std::thread::Builder::new().name("vellum-ink".into()).spawn(move || poll(app3, gen, display));
}

/// Recording released: stop watching and capture what was circled. `None` when nothing was.
pub fn end(app: &AppHandle) -> Option<oneshot::Receiver<Captured>> {
    GEN.fetch_add(1, Ordering::AcqRel);
    let s = SESSION.lock().take()?;
    if s.marks.is_empty() {
        emit(app, json!({ "kind": "end", "sent": false }));
        hide_soon(app);
        return None;
    }
    emit(app, json!({ "kind": "end", "sent": true }));
    hide_soon(app);
    let (tx, rx) = oneshot::channel();
    let _ = std::thread::Builder::new().name("vellum-ink-capture".into()).spawn(move || {
        let t0 = Instant::now();
        let c = capture(&s);
        log::info!("circle to point: {} circle(s) captured in {} ms", c.marks.len(), t0.elapsed().as_millis());
        // Debug builds keep what the model is sent, to check by eye.
        if cfg!(debug_assertions) {
            let dir = std::env::temp_dir();
            if let Some(o) = &c.overview {
                let _ = std::fs::write(dir.join("vellum-ink-overview.png"), o);
            }
            for m in &c.marks {
                let _ = std::fs::write(dir.join(format!("vellum-ink-{}.png", m.n)), &m.png);
                log::info!("circle {}: element {:?}, text {:?}", m.n, m.element, m.text);
            }
        }
        let _ = tx.send(c);
    });
    Some(rx)
}

/// The recording was cancelled or dropped: forget the circles.
pub fn cancel(app: &AppHandle) {
    GEN.fetch_add(1, Ordering::AcqRel);
    if SESSION.lock().take().is_some() {
        emit(app, json!({ "kind": "end", "sent": false }));
        hide_soon(app);
    }
}

/// The ink page finished loading (or reloaded): send it the current state.
pub fn resync(app: &AppHandle) {
    let marks = SESSION.lock().as_ref().map(|s| s.marks.clone());
    match marks {
        Some(m) => emit(app, json!({ "kind": "marks", "marks": m })),
        None => {
            emit(app, json!({ "kind": "end", "sent": false }));
            // A focus box sent while the page was still loading (the first one builds the window).
            let pending = LAST_FOCUS.lock().take().filter(|(at, _)| at.elapsed() < Duration::from_millis(1500));
            if let Some((_, payload)) = pending {
                emit(app, payload);
            }
        }
    }
}

// ---------- app control: the cue on the control being acted on ----------

static FOCUS_GEN: AtomicU64 = AtomicU64::new(0);
static LAST_FOCUS: Mutex<Option<(Instant, serde_json::Value)>> = Mutex::new(None);
/// The cue that is being held for the user's yes (its FOCUS_GEN), 0 when none is.
static HOLD: AtomicU64 = AtomicU64::new(0);
/// Kept from the first cue, so a held one can be let go from code that has no handle
/// (assistant::interrupt).
static APP: once_cell::sync::OnceCell<AppHandle> = once_cell::sync::OnceCell::new();

/// A cue is drawn for this long, then the layer is hidden (ink.ts fades it within the time).
const CUE_SHOWN: Duration = Duration::from_millis(2300);
/// A cue held for the user's yes is let go after this long if nobody answered.
const HOLD_MAX: Duration = Duration::from_secs(75);
/// How long the layer stays up after a run ends: the "Done" mark, or a plain fade.
const DONE_SHOWN: Duration = Duration::from_millis(1100);
const FADE_SHOWN: Duration = Duration::from_millis(280);

/// What app control (operate.rs) shows on screen for one step. Rectangles and points are screen
/// coordinates in physical pixels, as UI Automation and the pointer use them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cue<'a> {
    /// click, double, right, hover, type, key, scroll, window, launch or confirm.
    pub act: &'a str,
    /// The control (or the window) the step is about.
    pub rect: (i32, i32, i32, i32),
    /// Where the pointer lands, for a click.
    pub point: Option<(i32, i32)>,
    /// The step's line, "Clicking “Send”".
    pub label: &'a str,
    /// The step's number in the run, from 1; 0 for none.
    pub step: usize,
    /// For a key step, the keys as shown: "Ctrl+K Ctrl+S".
    pub keys: &'a str,
    /// For a scroll, up, down, left or right.
    pub dir: &'a str,
    /// The app's window, so a cue with no control of its own is set against it.
    pub window: Option<(i32, i32, i32, i32)>,
    /// Stay up (in amber) until let go: the step is waiting for the user's yes.
    pub hold: bool,
}

/// A rectangle relative to a display's top-left corner. Both are in physical pixels, so this is
/// exact on any display at any scaling; a display left of or above the main one has a negative
/// corner, which the subtraction takes care of.
pub(crate) fn relative(r: (i32, i32, i32, i32), display: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    (r.0 - display.0, r.1 - display.1, r.2, r.3)
}

fn overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> i64 {
    let w = ((a.0 + a.2).min(b.0 + b.2) - a.0.max(b.0)).max(0) as i64;
    let h = ((a.1 + a.3).min(b.1 + b.3) - a.1.max(b.1)).max(0) as i64;
    w * h
}

/// Which display a cue is drawn on: the one holding the point the pointer lands on, else the one
/// holding most of the control, else the nearest. A control on a second display is always
/// drawn there, never on the display the pointer or the app's first window happens to be on.
pub(crate) fn pick_display(displays: &[(i32, i32, i32, i32)], rect: (i32, i32, i32, i32), point: Option<(i32, i32)>) -> Option<usize> {
    let holds = |d: &(i32, i32, i32, i32), (x, y): (i32, i32)| x >= d.0 && x < d.0 + d.2 && y >= d.1 && y < d.1 + d.3;
    if let Some(p) = point {
        if let Some(i) = displays.iter().position(|d| holds(d, p)) {
            return Some(i);
        }
    }
    let best = displays.iter().enumerate().map(|(i, d)| (overlap(rect, *d), i)).max_by_key(|(area, i)| (*area, std::cmp::Reverse(*i)));
    if let Some((area, i)) = best {
        if area > 0 {
            return Some(i);
        }
    }
    // Wholly off every display (a window dragged out of sight): the nearest by its middle.
    let (cx, cy) = (rect.0 as i64 + rect.2 as i64 / 2, rect.1 as i64 + rect.3 as i64 / 2);
    displays
        .iter()
        .enumerate()
        .min_by_key(|(_, d)| {
            let dx = (d.0 as i64 - cx).max(0).max(cx - (d.0 as i64 + d.2 as i64));
            let dy = (d.1 as i64 - cy).max(0).max(cy - (d.1 as i64 + d.3 as i64));
            dx * dx + dy * dy
        })
        .map(|(i, _)| i)
}

/// Every display's rectangle, physical pixels.
fn displays() -> Vec<(i32, i32, i32, i32)> {
    crate::tools::monitors().iter().map(|m| m.rect).collect()
}

/// What the ink page is sent for a cue: everything relative to the display it is drawn on.
pub(crate) fn cue_payload(c: &Cue<'_>, display: (i32, i32, i32, i32)) -> serde_json::Value {
    let (x, y, w, h) = relative(c.rect, display);
    let mut p = json!({ "kind": "focus", "act": c.act, "x": x, "y": y, "w": w, "h": h, "label": c.label, "step": c.step, "hold": c.hold });
    if let Some((px, py)) = c.point {
        p["px"] = json!(px - display.0);
        p["py"] = json!(py - display.1);
    }
    if !c.keys.is_empty() {
        p["keys"] = json!(c.keys);
    }
    if !c.dir.is_empty() {
        p["dir"] = json!(c.dir);
    }
    if let Some(win) = c.window {
        let (wx, wy, ww, wh) = relative(win, display);
        p["win"] = json!([wx, wy, ww, wh]);
    }
    p
}

/// App control is about to act: draw the step's cue (a frame on the control, a mark where the
/// pointer lands, the keys being pressed, the way a scroll goes) with its label. It fades on its
/// own unless `hold` keeps it up for the user's yes. Skipped while a circle-to-point recording
/// owns the layer.
pub fn cue(app: &AppHandle, c: Cue<'_>) {
    if SESSION.lock().is_some() || c.rect.2 <= 0 || c.rect.3 <= 0 {
        return;
    }
    let _ = APP.set(app.clone());
    let gen = FOCUS_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    HOLD.store(if c.hold { gen } else { 0 }, Ordering::Release);
    *LAST_USE.lock() = Some(Instant::now());
    let all = displays();
    let display = pick_display(&all, c.rect, c.point).map(|i| all[i]).unwrap_or_else(|| display_at(c.rect.0 + c.rect.2 / 2, c.rect.1 + c.rect.3 / 2));
    let payload = cue_payload(&c, display);
    *LAST_FOCUS.lock() = Some((Instant::now(), payload.clone()));
    let hold = c.hold;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if place_window(&app, display).is_none() {
            return;
        }
        emit(&app, payload);
        // Hide once the cue has faded, unless another step (or a recording) came along.
        tokio::time::sleep(if hold { HOLD_MAX } else { CUE_SHOWN }).await;
        if FOCUS_GEN.load(Ordering::Acquire) != gen || SESSION.lock().is_some() {
            return;
        }
        if hold {
            // Nobody answered: let it go, with its fade.
            HOLD.store(0, Ordering::Release);
            emit(&app, json!({ "kind": "focus-end", "ok": false }));
            tokio::time::sleep(FADE_SHOWN).await;
            if FOCUS_GEN.load(Ordering::Acquire) != gen || SESSION.lock().is_some() {
                return;
            }
        }
        rest(&app, gen).await;
    });
}

/// Hide the layer, then close its window after a long idle (it is a whole renderer process).
async fn rest(app: &AppHandle, gen: u64) {
    if let Some(w) = app.get_webview_window("ink") {
        let _ = w.hide();
    }
    tokio::time::sleep(KEEP_WINDOW).await;
    let idle = LAST_USE.lock().map(|t| t.elapsed() >= KEEP_WINDOW).unwrap_or(true);
    if idle && SESSION.lock().is_none() && FOCUS_GEN.load(Ordering::Acquire) == gen {
        if let Some(w) = app.get_webview_window("ink") {
            let _ = w.close();
        }
    }
}

/// The run ended: the cue on screen leaves, after a white check and "Done" when it finished
/// (`ok`), with a plain fade otherwise. Nothing happens when no cue is up.
pub fn finish(app: &AppHandle, ok: bool) {
    // A held cue is let go whatever else is true (a recording that took the layer clears it).
    let held = HOLD.swap(0, Ordering::AcqRel) != 0;
    let shown = held || LAST_FOCUS.lock().as_ref().is_some_and(|(at, _)| at.elapsed() < CUE_SHOWN);
    *LAST_FOCUS.lock() = None;
    if !shown || SESSION.lock().is_some() || app.get_webview_window("ink").is_none() {
        return;
    }
    let gen = FOCUS_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    *LAST_USE.lock() = Some(Instant::now());
    emit(app, json!({ "kind": "focus-end", "ok": ok }));
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(if ok { DONE_SHOWN } else { FADE_SHOWN }).await;
        if FOCUS_GEN.load(Ordering::Acquire) != gen || SESSION.lock().is_some() {
            return;
        }
        rest(&app, gen).await;
    });
}

/// Let go of a cue held for the user's yes: they answered, stopped it or closed the card.
/// Does nothing when no cue is being held.
pub fn dismiss() {
    if HOLD.load(Ordering::Acquire) == 0 {
        return;
    }
    if let Some(app) = APP.get() {
        finish(app, false);
    }
}

// ---------- the window ----------

/// Whether a window's frame is exactly a display's rectangle.
pub(crate) fn covers(window: (i32, i32, i32, i32), display: (i32, i32, i32, i32)) -> bool {
    window == display
}

/// Build the ink window if needed, cover the display with it and show it without taking focus.
///
/// The window is put in place in physical pixels and then checked. Moving it to a display with
/// another scaling makes Windows tell it its scaling changed while it is still being moved, and
/// the window then resizes itself to keep its size in scaled units, which leaves it larger or
/// smaller than the display it landed on. So the frame is read back and set again until it is the
/// display's own (the second time it is already on that display, and nothing rescales it).
fn place_window(app: &AppHandle, display: (i32, i32, i32, i32)) -> Option<tauri::WebviewWindow> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW};
    let (x, y, w, h) = display;
    let win = match app.get_webview_window("ink") {
        Some(w) => w,
        None => build_window(app)?,
    };
    let Some(hwnd) = crate::hwnd_of(&win) else {
        let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
        let _ = win.set_size(tauri::PhysicalSize::new(w as u32, h as u32));
        crate::show_no_activate(&win);
        return Some(win);
    };
    for attempt in 0..4 {
        unsafe {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_ok() && covers((r.left, r.top, r.right - r.left, r.bottom - r.top), display) {
                if attempt > 0 {
                    log::info!("ink: placed on the display at {x},{y} ({w}x{h}) on try {}", attempt + 1);
                }
                return Some(win);
            }
        }
    }
    log::warn!("ink: the layer would not take the display at {x},{y} ({w}x{h})");
    Some(win)
}

/// Show the layer for session `gen`. A very quick release or cancel can end the session before
/// this runs (or while the window is first built); showing then would put up a layer nobody
/// draws on, so a stale show is dropped.
fn show_window(app: &AppHandle, gen: u64, display: (i32, i32, i32, i32)) {
    let current = || GEN.load(Ordering::Acquire) == gen;
    if !current() {
        return;
    }
    // The first build starts a renderer and takes a moment: look again once it is there.
    if app.get_webview_window("ink").is_none() && (build_window(app).is_none() || !current()) {
        return;
    }
    if place_window(app, display).is_some() {
        emit(app, json!({ "kind": "begin" }));
    }
}

fn build_window(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    let w = crate::with_webview_profile(
        tauri::WebviewWindowBuilder::new(app, "ink", tauri::WebviewUrl::App("ink.html".into()))
            .title("Vellum ink")
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .visible(false)
            .additional_browser_args(crate::BROWSER_ARGS),
    )
    .build()
    .map_err(|e| log::warn!("ink window: {e}"))
    .ok()?;
    crate::make_no_activate(&w);
    let _ = w.set_ignore_cursor_events(true);
    // Leave the ink out of every capture, Vellum's own included, so screenshots show the screen.
    if let Some(hwnd) = crate::hwnd_of(&w) {
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE};
        unsafe {
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        }
    }
    Some(w)
}

/// Hide once the closing animation has played; close the window after a long idle.
fn hide_soon(app: &AppHandle) {
    let app = app.clone();
    *LAST_USE.lock() = Some(Instant::now());
    tauri::async_runtime::spawn(async move {
        let gen = GEN.load(Ordering::Acquire);
        let focus_gen = FOCUS_GEN.load(Ordering::Acquire);
        tokio::time::sleep(Duration::from_millis(1400)).await;
        // App control drawing a focus box now owns the window's hiding.
        if GEN.load(Ordering::Acquire) != gen || SESSION.lock().is_some() || FOCUS_GEN.load(Ordering::Acquire) != focus_gen {
            return;
        }
        if let Some(w) = app.get_webview_window("ink") {
            let _ = w.hide();
        }
        tokio::time::sleep(KEEP_WINDOW).await;
        let idle = LAST_USE.lock().map(|t| t.elapsed() >= KEEP_WINDOW).unwrap_or(true);
        if idle && SESSION.lock().is_none() {
            if let Some(w) = app.get_webview_window("ink") {
                let _ = w.close();
            }
        }
    });
}

// ---------- watching the mouse ----------

fn poll(app: AppHandle, gen: u64, (ox, oy, dw, dh): (i32, i32, i32, i32)) {
    let t0 = Instant::now();
    let mut det = Detector::new(((dw * dw + dh * dh) as f32).sqrt());
    let start = cursor();
    let mut last = start;
    let mut armed = false;
    let mut batch: Vec<[i32; 2]> = vec![];
    let mut held = false;
    let mut since_emit = Instant::now();
    while GEN.load(Ordering::Acquire) == gen && t0.elapsed() < MAX_SESSION {
        std::thread::sleep(POLL);
        let p = cursor();
        // A drag (left button held) is the user working, not pointing.
        let down = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000 != 0;
        if down != held {
            held = down;
            det.clear();
            batch.clear();
            emit(&app, json!({ "kind": "lift" }));
        }
        if down || p == last {
            continue;
        }
        last = p;
        if !armed {
            let (dx, dy) = ((p.0 - start.0) as f32, (p.1 - start.1) as f32);
            if (dx * dx + dy * dy).sqrt() < ARM_TRAVEL {
                continue;
            }
            armed = true;
        }
        let rel = [p.0 - ox, p.1 - oy];
        batch.push(rel);
        if let Some(hit) = det.push(p.0 as f32, p.1 as f32) {
            on_hit(&app, gen, hit, (ox, oy));
        }
        // One message a frame, not one a poll.
        if since_emit.elapsed() >= Duration::from_millis(15) {
            emit(&app, json!({ "kind": "pts", "p": std::mem::take(&mut batch) }));
            since_emit = Instant::now();
        }
    }
}

fn on_hit(app: &AppHandle, gen: u64, hit: Hit, (ox, oy): (i32, i32)) {
    let mut guard = SESSION.lock();
    let Some(s) = guard.as_mut().filter(|s| s.gen == gen) else { return };
    match hit {
        Hit::Circle(path) => {
            let pts: Vec<[i32; 2]> = simplify(&path, 2.0).iter().map(|(x, y)| [*x as i32 - ox, *y as i32 - oy]).collect();
            let (x, y, w, h) = bounds(&pts);
            let at_ms = s.started.elapsed().as_millis() as u64;
            // Circling the same thing again redraws it rather than adding a second number.
            if let Some(m) = s.marks.iter_mut().find(|m| iou((m.x, m.y, m.w, m.h), (x, y, w, h)) > 0.45) {
                *m = Mark { n: m.n, pts, x, y, w, h, at_ms: m.at_ms };
                let n = m.n;
                emit(app, json!({ "kind": "marks", "marks": s.marks, "hit": n }));
                return;
            }
            if s.marks.len() >= MAX_MARKS {
                emit(app, json!({ "kind": "full", "pts": pts }));
                return;
            }
            let n = s.marks.len() + 1;
            s.marks.push(Mark { n, pts, x, y, w, h, at_ms });
            emit(app, json!({ "kind": "marks", "marks": s.marks, "hit": n }));
        }
        Hit::Scribble(bx, by, bw, bh) => {
            let (bx, by) = (bx - ox, by - oy);
            let cx = bx + bw / 2;
            let cy = by + bh / 2;
            // Only a scribble over a circle means anything: it takes that circle back.
            let Some(i) = s.marks.iter().rposition(|m| cx >= m.x && cx <= m.x + m.w && cy >= m.y && cy <= m.y + m.h || iou((m.x, m.y, m.w, m.h), (bx, by, bw, bh)) > 0.2) else { return };
            let gone = s.marks.remove(i).n;
            for (k, m) in s.marks.iter_mut().enumerate() {
                m.n = k + 1;
            }
            emit(app, json!({ "kind": "marks", "marks": s.marks, "removed": gone }));
        }
    }
}

fn bounds(pts: &[[i32; 2]]) -> (i32, i32, i32, i32) {
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for p in pts {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    (x0, y0, (x1 - x0).max(1), (y1 - y0).max(1))
}

fn iou(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> f32 {
    let ix = (a.0 + a.2).min(b.0 + b.2) - a.0.max(b.0);
    let iy = (a.1 + a.3).min(b.1 + b.3) - a.1.max(b.1);
    if ix <= 0 || iy <= 0 {
        return 0.0;
    }
    let inter = (ix * iy) as f32;
    inter / ((a.2 * a.3 + b.2 * b.3) as f32 - inter)
}

/// Drop points closer than `eps` to the last kept one (the loop is drawn smooth on screen anyway).
fn simplify(path: &[(f32, f32)], eps: f32) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = vec![];
    for &p in path {
        if out.last().map_or(true, |q| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt() >= eps) {
            out.push(p);
        }
    }
    out
}

// ---------- the detector ----------

#[derive(Debug, PartialEq)]
pub enum Hit {
    /// The loop's points, screen coordinates.
    Circle(Vec<(f32, f32)>),
    /// Box of a scribble: x, y, w, h (screen).
    Scribble(i32, i32, i32, i32),
}

/// Full turn needed for a circle (radians, a little under 360 degrees).
const TURN: f32 = 5.9;
/// A change of heading this sharp is a corner, not a curve.
const SHARP: f32 = 2.1;
const MIN_DIAG: f32 = 36.0;
const KEEP: Duration = Duration::from_millis(4000);
const COOLDOWN: Duration = Duration::from_millis(500);

pub struct Detector {
    pts: Vec<(f32, f32, Instant)>,
    quiet_until: Option<Instant>,
    max_diag: f32,
}

impl Detector {
    pub fn new(max_diag: f32) -> Self {
        Self { pts: vec![], quiet_until: None, max_diag }
    }

    pub fn clear(&mut self) {
        self.pts.clear();
    }

    pub fn push(&mut self, x: f32, y: f32) -> Option<Hit> {
        self.push_at(x, y, Instant::now())
    }

    pub fn push_at(&mut self, x: f32, y: f32, t: Instant) -> Option<Hit> {
        if let Some(&(lx, ly, _)) = self.pts.last() {
            if ((x - lx).powi(2) + (y - ly).powi(2)).sqrt() < 3.0 {
                return None;
            }
        }
        self.pts.push((x, y, t));
        self.pts.retain(|p| t.duration_since(p.2) <= KEEP);
        if self.pts.len() > 1200 {
            self.pts.drain(..self.pts.len() - 1200);
        }
        if self.quiet_until.is_some_and(|q| t < q) || self.pts.len() < 12 {
            return None;
        }
        let hit = self.circle().or_else(|| self.scribble(t));
        if hit.is_some() {
            self.pts.clear();
            self.quiet_until = Some(t + COOLDOWN);
        }
        hit
    }

    fn heading(a: (f32, f32, Instant), b: (f32, f32, Instant)) -> f32 {
        (b.1 - a.1).atan2(b.0 - a.0)
    }

    fn turn(prev: f32, next: f32) -> f32 {
        let mut d = next - prev;
        while d > std::f32::consts::PI {
            d -= std::f32::consts::TAU;
        }
        while d < -std::f32::consts::PI {
            d += std::f32::consts::TAU;
        }
        d
    }

    /// Walk back from the newest point adding up the turn; a circle is a full turn that ends
    /// near where it began.
    fn circle(&self) -> Option<Hit> {
        let p = &self.pts;
        let n = p.len();
        let mut sum = 0.0f32;
        let mut next_heading = Self::heading(p[n - 2], p[n - 1]);
        for i in (1..n - 1).rev() {
            // A jump (a fast flick, or the cursor warped) is never part of a drawn loop.
            if ((p[i].0 - p[i - 1].0).powi(2) + (p[i].1 - p[i - 1].1).powi(2)).sqrt() > 140.0 {
                return None;
            }
            let h = Self::heading(p[i - 1], p[i]);
            let d = Self::turn(h, next_heading);
            if d.abs() >= SHARP {
                return None;
            }
            sum += d;
            next_heading = h;
            if sum.abs() < TURN {
                continue;
            }
            let lap = &p[i - 1..];
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for q in lap {
                x0 = x0.min(q.0);
                y0 = y0.min(q.1);
                x1 = x1.max(q.0);
                y1 = y1.max(q.1);
            }
            let (w, h) = (x1 - x0, y1 - y0);
            let diag = (w * w + h * h).sqrt();
            if diag < MIN_DIAG || diag > self.max_diag || w.min(h) < 0.18 * w.max(h) {
                return None;
            }
            let tol = (diag * 0.16).clamp(26.0, 110.0);
            let end = p[n - 1];
            let dist = |q: &(f32, f32, Instant)| ((q.0 - end.0).powi(2) + (q.1 - end.1).powi(2)).sqrt();
            // The loop starts where it closes: the head point nearest the end. Anything before
            // it (the approach to the circle, whose corner adds to the turn) is cut off.
            let head = (lap.len() / 3).max(1);
            let (start, d) = lap[..head].iter().enumerate().map(|(j, q)| (j, dist(q))).fold((0, f32::MAX), |b, x| if x.1 < b.1 { x } else { b });
            if d > tol {
                return None;
            }
            let lap = &lap[start..];
            // What's left must still be a real loop, not the tail end of a curve.
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for q in lap {
                x0 = x0.min(q.0);
                y0 = y0.min(q.1);
                x1 = x1.max(q.0);
                y1 = y1.max(q.1);
            }
            if ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt() < MIN_DIAG || lap.len() < 8 {
                return None;
            }
            return Some(Hit::Circle(lap.iter().map(|q| (q.0, q.1)).collect()));
        }
        None
    }

    /// Back-and-forth over a small area: four or more reversals within 2.2 s.
    fn scribble(&self, t: Instant) -> Option<Hit> {
        let recent: Vec<&(f32, f32, Instant)> = self.pts.iter().filter(|p| t.duration_since(p.2) <= Duration::from_millis(2200)).collect();
        if recent.len() < 10 {
            return None;
        }
        // Resample to ~8 px steps so jitter isn't counted as reversals.
        let mut pts: Vec<(f32, f32)> = vec![(recent[0].0, recent[0].1)];
        for q in &recent[1..] {
            let l = pts[pts.len() - 1];
            if ((q.0 - l.0).powi(2) + (q.1 - l.1).powi(2)).sqrt() >= 8.0 {
                pts.push((q.0, q.1));
            }
        }
        if pts.len() < 6 {
            return None;
        }
        let mut length = 0.0;
        let mut sharp = 0;
        for i in 1..pts.len() {
            length += ((pts[i].0 - pts[i - 1].0).powi(2) + (pts[i].1 - pts[i - 1].1).powi(2)).sqrt();
            if i >= 2 {
                let a = (pts[i - 1].1 - pts[i - 2].1).atan2(pts[i - 1].0 - pts[i - 2].0);
                let b = (pts[i].1 - pts[i - 1].1).atan2(pts[i].0 - pts[i - 1].0);
                if Self::turn(a, b).abs() >= SHARP {
                    sharp += 1;
                }
            }
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for q in &pts {
            x0 = x0.min(q.0);
            y0 = y0.min(q.1);
            x1 = x1.max(q.0);
            y1 = y1.max(q.1);
        }
        let diag = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt().max(1.0);
        (sharp >= 4 && length >= 110.0 && length / diag >= 2.2).then(|| Hit::Scribble(x0 as i32, y0 as i32, (x1 - x0) as i32, (y1 - y0) as i32))
    }
}

// ---------- capture ----------

fn capture(s: &Session) -> Captured {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let (ox, oy, dw, dh) = s.display;
    let mut marks = vec![];
    for m in &s.marks {
        // Room around the circle so the model sees what it sits in.
        let pad = ((m.w.max(m.h) as f32 * 0.35) as i32).max(40);
        let x0 = (m.x - pad).max(0);
        let y0 = (m.y - pad).max(0);
        let x1 = (m.x + m.w + pad).min(dw);
        let y1 = (m.y + m.h + pad).min(dh);
        let Some((w, h, px)) = context::capture_bgra(ox + x0, oy + y0, x1 - x0, y1 - y0, 1280) else { continue };
        let Some(png) = context::encode_png(w, h, &px) else { continue };
        let text = crate::screen::ocr_rect(ox + m.x, oy + m.y, m.w, m.h)
            .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(500).collect())
            .unwrap_or_default();
        let element = element_at(ox + m.x + m.w / 2, oy + m.y + m.h / 2).unwrap_or_default();
        marks.push(Capture { n: m.n, at_ms: m.at_ms, png, text, element });
    }
    let overview = context::capture_bgra(ox, oy, dw, dh, 1600).and_then(|(w, h, mut px)| {
        let k = w as f32 / dw as f32;
        for m in &s.marks {
            ring(&mut px, w, h, (m.x as f32 * k, m.y as f32 * k, m.w as f32 * k, m.h as f32 * k), m.n);
        }
        context::encode_png(w, h, &px)
    });
    unsafe { CoUninitialize() };
    Captured { overview, marks }
}

/// "button “Deploy”" for the control at a screen point, when it has a short name.
fn element_at(x: i32, y: i32) -> Option<String> {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
    unsafe {
        let a: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let el = a.ElementFromPoint(POINT { x, y }).ok()?;
        let name = el.CurrentName().ok()?.to_string();
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 120 {
            return None;
        }
        let kind = el.CurrentLocalizedControlType().map(|b| b.to_string()).unwrap_or_default();
        Some(if kind.is_empty() { format!("“{name}”") } else { format!("{kind} “{name}”") })
    }
}

/// Draw a numbered ring around a box on a BGRA image: an ellipse outline and a filled badge.
fn ring(px: &mut [u8], w: i32, h: i32, (bx, by, bw, bh): (f32, f32, f32, f32), n: usize) {
    let violet = [230u8, 106, 124]; // BGR of #7c6ae6
    let pad = 6.0;
    let (cx, cy) = (bx + bw / 2.0, by + bh / 2.0);
    let (rx, ry) = (bw / 2.0 + pad, bh / 2.0 + pad);
    let thick = 3.0;
    let mut put = |x: i32, y: i32, c: [u8; 3]| {
        if x >= 0 && y >= 0 && x < w && y < h {
            let i = ((y * w + x) * 4) as usize;
            px[i..i + 3].copy_from_slice(&c);
        }
    };
    let (x0, x1) = ((cx - rx - thick) as i32, (cx + rx + thick) as i32);
    let (y0, y1) = ((cy - ry - thick) as i32, (cy + ry + thick) as i32);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = (x as f32 - cx) / rx;
            let dy = (y as f32 - cy) / ry;
            let d = (dx * dx + dy * dy).sqrt();
            // Distance from the outline, in pixels, approximately.
            if ((d - 1.0) * rx.min(ry)).abs() <= thick / 2.0 {
                put(x, y, violet);
            }
        }
    }
    // Badge: a filled circle at the top-right of the ring with the number in white.
    let (bxc, byc) = ((cx + rx * 0.72) as i32, (cy - ry * 0.72) as i32);
    let r = 11;
    for y in -r..=r {
        for x in -r..=r {
            if x * x + y * y <= r * r {
                put(bxc + x, byc + y, violet);
            }
        }
    }
    let glyph = DIGITS[n.min(9)];
    for (row, bits) in glyph.iter().enumerate() {
        for col in 0..5 {
            if bits >> (4 - col) & 1 == 1 {
                for sy in 0..2 {
                    for sx in 0..2 {
                        put(bxc - 5 + col * 2 + sx, byc - 7 + row as i32 * 2 + sy, [255, 255, 255]);
                    }
                }
            }
        }
    }
}

/// 5x7 bitmap digits, one row per byte (low five bits).
const DIGITS: [[u8; 7]; 10] = [
    [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
    [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
    [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
    [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
    [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
    [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
    [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
    [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
    [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
];

/// Put "[circle N]" into the question where each circle was drawn, by the share of the recording
/// that had passed: "move [circle 1] this under [circle 2] that".
pub fn mark_question(question: &str, duration_ms: u64, marks: &[(usize, u64)]) -> String {
    let words: Vec<&str> = question.split_whitespace().collect();
    if words.is_empty() || duration_ms == 0 {
        return question.to_string();
    }
    let mut at: Vec<(usize, usize)> = marks
        .iter()
        .map(|&(n, ms)| (((ms as f64 / duration_ms as f64) * words.len() as f64).round() as usize, n))
        .map(|(i, n)| (i.min(words.len()), n))
        .collect();
    at.sort();
    let mut out: Vec<String> = vec![];
    let mut k = 0;
    for (i, w) in words.iter().enumerate() {
        while k < at.len() && at[k].0 == i {
            out.push(format!("[circle {}]", at[k].1));
            k += 1;
        }
        out.push(w.to_string());
    }
    for (_, n) in &at[k..] {
        out.push(format!("[circle {n}]"));
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(d: &mut Detector, pts: &[(f32, f32)]) -> Option<Hit> {
        let t0 = Instant::now();
        let mut hit = None;
        for (i, &(x, y)) in pts.iter().enumerate() {
            if let Some(h) = d.push_at(x, y, t0 + Duration::from_millis(i as u64 * 8)) {
                hit = Some(h);
            }
        }
        hit
    }

    fn circle(cx: f32, cy: f32, r: f32, turns: f32, steps: usize) -> Vec<(f32, f32)> {
        (0..=steps).map(|i| {
            let a = turns * std::f32::consts::TAU * i as f32 / steps as f32;
            (cx + r * a.cos(), cy + r * a.sin())
        }).collect()
    }

    #[test]
    fn a_drawn_circle_is_a_circle() {
        let mut d = Detector::new(3000.0);
        assert!(matches!(feed(&mut d, &circle(500.0, 400.0, 60.0, 1.05, 80)), Some(Hit::Circle(_))));
    }

    #[test]
    fn a_wobbly_oval_is_a_circle() {
        let mut d = Detector::new(3000.0);
        let pts: Vec<(f32, f32)> = (0..=90).map(|i| {
            let a = 1.05 * std::f32::consts::TAU * i as f32 / 90.0;
            (500.0 + 110.0 * a.cos() + (i % 3) as f32, 400.0 + 55.0 * a.sin())
        }).collect();
        assert!(matches!(feed(&mut d, &pts), Some(Hit::Circle(_))));
    }

    #[test]
    fn half_a_circle_and_straight_moves_are_not() {
        let mut d = Detector::new(3000.0);
        assert_eq!(feed(&mut d, &circle(500.0, 400.0, 60.0, 0.6, 60)), None);
        let mut d = Detector::new(3000.0);
        let line: Vec<(f32, f32)> = (0..100).map(|i| (i as f32 * 6.0, 300.0 + (i as f32 * 0.3).sin() * 4.0)).collect();
        assert_eq!(feed(&mut d, &line), None);
    }

    #[test]
    fn the_approach_is_not_part_of_the_loop() {
        let mut d = Detector::new(3000.0);
        // A straight run in from the left, then a circle starting where the run ends.
        let mut pts: Vec<(f32, f32)> = (0..40).map(|i| (200.0 + i as f32 * 6.0, 380.0 + i as f32 * 0.5)).collect();
        pts.extend(circle(500.0, 400.0, 60.0, 1.05, 80).into_iter().map(|(x, y)| (x - 60.0 + 0.0, y - 20.0)));
        let Some(Hit::Circle(lap)) = feed(&mut d, &pts) else { panic!("no circle") };
        let min_x = lap.iter().map(|p| p.0).fold(f32::MAX, f32::min);
        assert!(min_x > 370.0, "loop reaches back into the approach: min x {min_x}");
    }

    #[test]
    fn a_tiny_circle_is_ignored() {
        let mut d = Detector::new(3000.0);
        assert_eq!(feed(&mut d, &circle(500.0, 400.0, 10.0, 1.1, 40)), None);
    }

    #[test]
    fn a_scribble_is_a_scribble() {
        let mut d = Detector::new(3000.0);
        let zig: Vec<(f32, f32)> = (0..80).map(|i| {
            let leg = (i / 8) as f32;
            let s = (i % 8) as f32 * 9.0;
            (300.0 + if (i / 8) % 2 == 0 { s } else { 63.0 - s }, 300.0 + leg * 2.0)
        }).collect();
        assert!(matches!(feed(&mut d, &zig), Some(Hit::Scribble(..))));
    }

    // ---------- app control cues: which display, and where on it ----------

    /// Main display 2560x1440 at 0,0; a 4K one to its left at 150% (so a negative corner); a
    /// 1080p one above the main.
    const MAIN: (i32, i32, i32, i32) = (0, 0, 2560, 1440);
    const LEFT: (i32, i32, i32, i32) = (-3840, -360, 3840, 2160);
    const ABOVE: (i32, i32, i32, i32) = (320, -1080, 1920, 1080);

    #[test]
    fn a_cue_is_drawn_on_the_display_its_control_is_on() {
        let all = [MAIN, LEFT, ABOVE];
        // Where the pointer lands decides, whatever the rectangle says.
        assert_eq!(pick_display(&all, (100, 100, 80, 30), Some((-200, 500))), Some(1));
        assert_eq!(pick_display(&all, (-3000, 0, 80, 30), Some((400, -20))), Some(2));
        // The edges belong to one display each: the main one starts at 0, the left one ends at -1.
        assert_eq!(pick_display(&all, (0, 0, 1, 1), Some((0, 700))), Some(0));
        assert_eq!(pick_display(&all, (0, 0, 1, 1), Some((-1, 700))), Some(1));
        assert_eq!(pick_display(&all, (0, 0, 1, 1), Some((2559, 1439))), Some(0));
        // No point: the display holding most of the control.
        assert_eq!(pick_display(&all, (-2000, 200, 300, 40), None), Some(1));
        assert_eq!(pick_display(&all, (-100, 500, 300, 40), None), Some(0), "two thirds of it is on the main display");
        assert_eq!(pick_display(&all, (-250, 500, 300, 40), None), Some(1));
        assert_eq!(pick_display(&all, (600, -40, 200, 60), None), Some(2), "40 of its 60 rows are on the one above");
        // An even split goes to the first listed, so it never flickers between two.
        assert_eq!(pick_display(&all, (-150, 500, 300, 40), None), Some(0));
        // A point on no display (a window dragged out of sight) falls back to the rectangle.
        assert_eq!(pick_display(&all, (-2000, 200, 300, 40), Some((9000, 9000))), Some(1));
        // Wholly off every display: the nearest one.
        assert_eq!(pick_display(&all, (5000, 600, 200, 100), None), Some(0));
        assert_eq!(pick_display(&all, (-9000, 0, 200, 100), None), Some(1));
        assert_eq!(pick_display(&all, (900, -4000, 200, 100), None), Some(2));
        assert_eq!(pick_display(&[], (0, 0, 10, 10), Some((1, 1))), None);
        assert_eq!(pick_display(&[MAIN], (-500, -500, 10, 10), None), Some(0));
    }

    #[test]
    fn a_cue_is_placed_in_its_display_s_own_pixels() {
        // On the left display a control at screen -3000,-100 is 840 px in and 260 px down.
        assert_eq!(relative((-3000, -100, 120, 44), LEFT), (840, 260, 120, 44));
        assert_eq!(relative((400, -1000, 50, 20), ABOVE), (80, 80, 50, 20));
        assert_eq!(relative((10, 20, 30, 40), MAIN), (10, 20, 30, 40));
        // Every corner of a display maps onto the layer's own corners.
        for d in [MAIN, LEFT, ABOVE] {
            assert_eq!(relative(d, d), (0, 0, d.2, d.3));
            assert_eq!(relative((d.0 + d.2 - 1, d.1 + d.3 - 1, 1, 1), d), (d.2 - 1, d.3 - 1, 1, 1));
        }
    }

    #[test]
    fn the_page_is_sent_the_step_relative_to_the_display() {
        let c = Cue {
            act: "click",
            rect: (-3000, -100, 120, 44),
            point: Some((-2940, -78)),
            label: "Clicking “Send”",
            step: 3,
            window: Some((-3500, -300, 1600, 1200)),
            ..Default::default()
        };
        let p = cue_payload(&c, LEFT);
        assert_eq!(p, json!({ "kind": "focus", "act": "click", "x": 840, "y": 260, "w": 120, "h": 44, "label": "Clicking “Send”", "step": 3, "hold": false, "px": 900, "py": 282, "win": [340, 60, 1600, 1200] }));
        // Keys and a direction ride along only when the step has them; a held cue says so.
        let k = cue_payload(&Cue { act: "key", rect: (0, 0, 800, 600), keys: "Ctrl+K Ctrl+S", step: 1, ..Default::default() }, MAIN);
        assert_eq!(k["keys"], "Ctrl+K Ctrl+S");
        assert!(k.get("px").is_none() && k.get("dir").is_none() && k.get("win").is_none());
        let s = cue_payload(&Cue { act: "scroll", rect: (0, 0, 800, 600), dir: "down", ..Default::default() }, MAIN);
        assert_eq!(s["dir"], "down");
        assert!(s.get("keys").is_none());
        let h = cue_payload(&Cue { act: "confirm", rect: (5, 5, 10, 10), hold: true, ..Default::default() }, MAIN);
        assert_eq!(h["hold"], true);
    }

    #[test]
    fn the_layer_counts_as_placed_only_when_it_is_exactly_the_display() {
        assert!(covers(LEFT, LEFT));
        // What a scaling change during the move leaves behind: right corner, wrong size.
        assert!(!covers((-3840, -360, 5760, 3240), LEFT));
        assert!(!covers((-3840, -360, 2560, 1440), LEFT));
        assert!(!covers((-3839, -360, 3840, 2160), LEFT));
    }

    /// The layer is closed when unused, never kept: the idle cost of app control is nothing.
    #[test]
    fn a_cue_never_outlives_its_time_and_the_window_is_closed_when_idle() {
        assert!(CUE_SHOWN <= Duration::from_millis(2500));
        assert!(DONE_SHOWN <= Duration::from_millis(1500) && FADE_SHOWN <= Duration::from_millis(400));
        assert!(HOLD_MAX < Duration::from_secs(180), "a held cue goes before its question expires");
        assert_eq!(KEEP_WINDOW, Duration::from_secs(300));
    }

    #[test]
    fn markers_land_where_the_circle_was_drawn() {
        let q = "move this one under that one";
        assert_eq!(mark_question(q, 3000, &[(1, 500), (2, 2000)]), "move [circle 1] this one under [circle 2] that one");
        assert_eq!(mark_question(q, 3000, &[(1, 3000)]), "move this one under that one [circle 1]");
    }
}
