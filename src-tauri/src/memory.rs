//! Keeping the WebView2 footprint small while Vellum waits in the tray.
//!
//! The dictation pill is a WebView2 window that exists all day. Between dictations WebView2 is
//! asked for its low-memory mode (ICoreWebView2_19 MemoryUsageTargetLevel), which drops caches
//! and trims the renderer; when a dictation starts it goes back to normal before the first frame.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewWindow};

/// How long the pill stays at full resources after its last state change (its own "done" and
/// "error" cards fade out within 7 s).
const IDLE_AFTER: Duration = Duration::from_secs(9);

static LOW: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// A dictation, a reply being worked on, or an answer card is up. A settle never lowers the level
/// then, whichever order the pipeline and the pill's menu reported in.
static LIVE: AtomicBool = AtomicBool::new(false);

/// The pipeline's phase: live (listening, processing, an answer) or not.
pub fn overlay_live(on: bool) {
    LIVE.store(on, Ordering::SeqCst);
}

fn set_level(w: &WebviewWindow, low: bool) {
    let _ = w.with_webview(move |wv| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        use windows_core::Interface;
        let Ok(core) = wv.controller().CoreWebView2() else { return };
        // Older runtimes lack the interface; they simply keep the normal level.
        if let Ok(c) = core.cast::<ICoreWebView2_19>() {
            let level = if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
            let _ = c.SetMemoryUsageTargetLevel(level);
        }
    });
}

static MAIN_MINIMISED: AtomicBool = AtomicBool::new(false);

/// True while the main window is minimised behind the taskbar so callers (e.g. `pipeline.rs`
/// 21 Hz audio level ticks) can skip dead IPC emissions to a hidden WebView2 page.
pub fn main_is_minimised() -> bool {
    MAIN_MINIMISED.load(Ordering::Relaxed)
}

/// Hint Windows' memory manager to shed cold pages from Vellum's own working set into Standby RAM
/// once idle or after the main window minimises/closes. Hot pages stay resident; zero disk I/O.
fn trim_working_set() {
    use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
    use windows::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}

/// The main window was resized, which includes being minimised and restored. wry never tells
/// WebView2 a minimised window is out of sight, so it kept painting, running animations and timers
/// at full rate behind the taskbar (measured: 146 frames a second while minimised). Minimised, the
/// webview is marked not visible (Chromium stops drawing and throttles timers, as in a background
/// browser tab) and given the low memory target; restoring puts both back. Scheduled off the event
/// callback (Tauri's reported size is the client area, not 0×0), it reads the window's state and
/// applies it in one step on the UI thread, so a quick minimise-and-restore can never land in the
/// wrong order; it acts only when the state flips.
pub fn main_resized(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Some(w) = app.get_webview_window("main") else { return };
        let _ = w.with_webview(move |wv| unsafe {
            use webview2_com::Microsoft::Web::WebView2::Win32::{
                ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
            };
            use windows_core::Interface;
            let controller = wv.controller();
            let mut parent = Default::default();
            if controller.ParentWindow(&mut parent).is_err() {
                return;
            }
            // webview2-com links a newer `windows` crate, so its HWND crosses by raw pointer. The
            // webview's parent can be a container inside the window; minimised is a property of
            // the top-level window.
            use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, IsIconic, GA_ROOT};
            let top = GetAncestor(windows::Win32::Foundation::HWND(parent.0 as *mut _), GA_ROOT);
            let minimised = IsIconic(top).as_bool();
            if MAIN_MINIMISED.swap(minimised, Ordering::SeqCst) == minimised {
                return;
            }
            // Restoring: visible first, so the first frame back is drawn at once.
            if !minimised {
                let _ = controller.SetIsVisible(true);
            }
            if let Ok(c) = controller.CoreWebView2().and_then(|core| core.cast::<ICoreWebView2_19>()) {
                let level = if minimised { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
                let _ = c.SetMemoryUsageTargetLevel(level);
            }
            if minimised {
                let _ = controller.SetIsVisible(false);
                trim_working_set();
            }
        });
    });
}

/// Vellum is about to bring the main window back itself (tray, pill, a second launch): make its
/// page visible first, so it is drawn and can take focus the moment the window reappears.
pub fn main_showing(w: &WebviewWindow) {
    if !MAIN_MINIMISED.load(Ordering::SeqCst) {
        return;
    }
    let _ = w.with_webview(|wv| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL};
        use windows_core::Interface;
        if !MAIN_MINIMISED.swap(false, Ordering::SeqCst) {
            return;
        }
        let controller = wv.controller();
        let _ = controller.SetIsVisible(true);
        if let Ok(c) = controller.CoreWebView2().and_then(|core| core.cast::<ICoreWebView2_19>()) {
            let _ = c.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
        }
    });
}

/// The main window closed: the next one starts out restored.
pub fn main_closed() {
    MAIN_MINIMISED.store(false, Ordering::SeqCst);
    trim_working_set();
}

/// Something is about to be drawn: full resources now.
/// Both changes are decided on the UI thread, one at a time: decided where they're called, a
/// settle could check "still quiet", then an activation slip in before it lowered the level, and
/// the pill would draw a live dictation in low-memory mode.
pub fn overlay_active(app: &AppHandle) {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        if LOW.swap(false, Ordering::SeqCst) {
            if let Some(w) = h.get_webview_window("overlay") {
                set_level(&w, false);
            }
        }
    });
}

/// The pill is settling: drop to low memory once it has been quiet for a while.
pub fn overlay_idle_soon(app: &AppHandle) {
    let gen = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(IDLE_AFTER).await;
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            if GENERATION.load(Ordering::SeqCst) == gen && !LIVE.load(Ordering::SeqCst) && !LOW.swap(true, Ordering::SeqCst) {
                if let Some(w) = h.get_webview_window("overlay") {
                    set_level(&w, true);
                }
                trim_working_set();
            }
        });
    });
}
