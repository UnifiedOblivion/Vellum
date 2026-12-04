//! What the user is dictating into: foreground process and window title, plus an
//! on-demand screenshot of the foreground window for Ask mode.

use serde::Serialize;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppContext {
    /// e.g. "slack.exe"
    pub process: String,
    /// Friendly name, e.g. "Slack"
    pub app_name: String,
    pub title: String,
    #[serde(skip)]
    pub hwnd: isize,
    /// Full exe path, for the app's icon.
    #[serde(skip)]
    pub path: String,
    /// Names and terms read from the window while the user spoke (screen.rs), once ready.
    #[serde(skip)]
    pub screen: Option<std::sync::Arc<crate::screen::ScreenContext>>,
}

fn process_path(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn friendly(process: &str) -> String {
    let stem = process.trim_end_matches(".exe");
    let known = [
        ("code", "VS Code"), ("chrome", "Chrome"), ("msedge", "Edge"), ("firefox", "Firefox"), ("slack", "Slack"),
        ("discord", "Discord"), ("ms-teams", "Teams"), ("teams", "Teams"), ("outlook", "Outlook"), ("olk", "Outlook"),
        ("winword", "Word"), ("excel", "Excel"), ("powerpnt", "PowerPoint"), ("notion", "Notion"), ("obsidian", "Obsidian"),
        ("windowsterminal", "Windows Terminal"), ("cursor", "Cursor"), ("notepad", "Notepad"), ("explorer", "File Explorer"),
    ];
    known.iter().find(|(k, _)| *k == stem).map(|(_, v)| v.to_string()).unwrap_or_else(|| {
        let mut c = stem.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    })
}

pub fn foreground() -> AppContext {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return AppContext::default();
        }
        let mut title = [0u16; 512];
        let n = GetWindowTextW(hwnd, &mut title);
        let path = process_path(hwnd).unwrap_or_default();
        let process = path.rsplit('\\').next().unwrap_or_default().to_ascii_lowercase();
        AppContext {
            app_name: friendly(&process),
            process,
            title: String::from_utf16_lossy(&title[..n.max(0) as usize]),
            hwnd: hwnd.0 as isize,
            path,
            screen: None,
        }
    }
}

/// The character just before the caret (or before the start of the selection) in the focused
/// text field, read through UI Automation.
/// `None`: the field could not be read. `Some(None)`: the caret is at the very start.
///
/// UI Automation calls go into the other app's process and can stall when it is busy, so they
/// run on one long-lived thread and the caller gives up after `wait`.
pub fn char_before_caret(wait: std::time::Duration) -> Option<Option<char>> {
    use std::sync::mpsc;
    type Job = mpsc::Sender<Option<Option<char>>>;
    static UIA: once_cell::sync::Lazy<parking_lot::Mutex<mpsc::Sender<Job>>> = once_cell::sync::Lazy::new(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        let _ = std::thread::Builder::new().name("vellum-uia".into()).spawn(move || uia_worker(rx));
        parking_lot::Mutex::new(tx)
    });
    let (rtx, rrx) = mpsc::channel();
    UIA.lock().send(rtx).ok()?;
    rrx.recv_timeout(wait).ok().flatten()
}

fn uia_worker(rx: std::sync::mpsc::Receiver<std::sync::mpsc::Sender<Option<Option<char>>>>) {
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    // Created on first use, kept for the life of the thread.
    let mut automation: Option<IUIAutomation> = None;
    while let Ok(reply) = rx.recv() {
        if automation.is_none() {
            automation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok();
        }
        let r = automation.as_ref().and_then(|a| read_char_before(a).ok().flatten());
        let _ = reply.send(r);
    }
}

fn read_char_before(a: &windows::Win32::UI::Accessibility::IUIAutomation) -> windows::core::Result<Option<Option<char>>> {
    use windows::Win32::UI::Accessibility::*;
    unsafe {
        let el = a.GetFocusedElement()?;
        // Password fields are never read, not even the one character before the caret.
        if el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
            return Ok(None);
        }
        let Ok(tp) = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) else { return Ok(None) };
        let sel = tp.GetSelection()?;
        if sel.Length()? < 1 {
            return Ok(None);
        }
        let caret = sel.GetElement(0)?;
        let r = caret.Clone()?;
        // Collapse to the start of the selection, then reach back one character.
        r.MoveEndpointByRange(TextPatternRangeEndpoint_End, &caret, TextPatternRangeEndpoint_Start)?;
        let moved = r.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -1)?;
        if moved == 0 {
            return Ok(Some(None));
        }
        let text = r.GetText(4)?.to_string();
        Ok(Some(text.chars().last()))
    }
}

/// Whether a dictation that starts with `next` needs a space after `prev`.
pub fn needs_space_between(prev: char, next: char) -> bool {
    !prev.is_whitespace() && !"([{<“‘/\\@#$".contains(prev) && !next.is_whitespace() && !",.;:!?)]}>'’\"”%".contains(next)
}

/// The given window's screen rectangle (left, top, width, height), in physical pixels.
pub fn window_rect(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(HWND(hwnd as *mut _), &mut r).ok()? };
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    (w > 0 && h > 0).then_some((r.left, r.top, w, h))
}

/// Capture the given window (by screen rectangle) as PNG, scaled to at most `max_w` pixels wide.
pub fn screenshot_window(hwnd: isize, max_w: i32) -> Option<Vec<u8>> {
    let (x, y, w, h) = window_rect(hwnd)?;
    let (ow, oh, px) = capture_bgra(x, y, w, h, max_w)?;
    encode_png(ow, oh, &px)
}

/// Encode a top-down BGRA buffer as an RGB PNG.
pub fn encode_png(w: i32, h: i32, bgra: &[u8]) -> Option<Vec<u8>> {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for p in bgra.chunks_exact(4) {
        rgb.extend_from_slice(&[p[2], p[1], p[0]]);
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut wr = enc.write_header().ok()?;
        wr.write_image_data(&rgb).ok()?;
    }
    Some(out)
}

/// Capture a screen rectangle (physical pixels) as top-down BGRA, scaled to at most `max_w`
/// pixels wide. Windows marked "exclude from capture" (Vellum's ink layer) are left out.
pub fn capture_bgra(x: i32, y: i32, w: i32, h: i32, max_w: i32) -> Option<(i32, i32, Vec<u8>)> {
    unsafe {
        if w <= 0 || h <= 0 {
            return None;
        }
        let r = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let scale = (max_w as f32 / w as f32).min(1.0);
        // Scaled down, a 1 px side would round to 0, and a 0 px bitmap fails the capture.
        let (ow, oh) = ((((w as f32) * scale) as i32).max(1), (((h as f32) * scale) as i32).max(1));
        let screen = GetDC(HWND::default());
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, ow, oh);
        let old = SelectObject(mem, bmp);
        SetStretchBltMode(mem, HALFTONE);
        let ok = StretchBlt(mem, 0, 0, ow, oh, screen, r.left, r.top, w, h, SRCCOPY).as_bool();
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: ow,
                biHeight: -oh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (ow * oh * 4) as usize];
        let lines = GetDIBits(mem, bmp, 0, oh as u32, Some(px.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem);
        ReleaseDC(HWND::default(), screen);
        if !ok || lines == 0 {
            return None;
        }
        Some((ow, oh, px))
    }
}
