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

// ---------- app control: the box around the control being acted on ----------

static FOCUS_GEN: AtomicU64 = AtomicU64::new(0);
static LAST_FOCUS: Mutex<Option<(Instant, serde_json::Value)>> = Mutex::new(None);

/// App control (operate.rs) is about to act on a control: draw a soft violet box around it with a
/// short label ("Clicking “Send”"), which fades on its own. `rect` is the control's screen
/// rectangle in physical pixels. Skipped while a circle-to-point recording owns the layer.
pub fn focus(app: &AppHandle, (x, y, w, h): (i32, i32, i32, i32), label: &str) {
    if SESSION.lock().is_some() || w <= 0 || h <= 0 {
        return;
    }
    let gen = FOCUS_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    *LAST_USE.lock() = Some(Instant::now());
    let display = display_at(x + w / 2, y + h / 2);
    let payload = json!({ "kind": "focus", "x": x - display.0, "y": y - display.1, "w": w, "h": h, "label": label });
    *LAST_FOCUS.lock() = Some((Instant::now(), payload.clone()));
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if place_window(&app, display).is_none() {
            return;
        }
        emit(&app, payload);
        // Hide once the box has faded, unless another step (or a recording) came along.
        tokio::time::sleep(Duration::from_millis(2300)).await;
        if FOCUS_GEN.load(Ordering::Acquire) != gen || SESSION.lock().is_some() {
            return;
        }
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
    });
}

// ---------- the window ----------

/// Build the ink window if needed, cover the display with it and show it without taking focus.
fn place_window(app: &AppHandle, (x, y, w, h): (i32, i32, i32, i32)) -> Option<tauri::WebviewWindow> {
    let win = match app.get_webview_window("ink") {
        Some(w) => w,
        None => build_window(app)?,
    };
    let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
    let _ = win.set_size(tauri::PhysicalSize::new(w as u32, h as u32));
    crate::show_no_activate(&win);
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

    #[test]
    fn markers_land_where_the_circle_was_drawn() {
        let q = "move this one under that one";
        assert_eq!(mark_question(q, 3000, &[(1, 500), (2, 2000)]), "move [circle 1] this one under [circle 2] that one");
        assert_eq!(mark_question(q, 3000, &[(1, 3000)]), "move this one under that one [circle 1]");
    }
}
