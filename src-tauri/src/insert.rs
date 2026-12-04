//! Text insertion into the focused app, clipboard snapshot/restore, and selection capture.

use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

const CF_UNICODETEXT: u32 = 13;
/// Formats that are GDI handles, not HGLOBAL memory, and cannot be copied byte-wise.
const NON_MEMORY_FORMATS: [u32; 6] = [2 /*BITMAP*/, 3 /*METAFILEPICT*/, 9 /*PALETTE*/, 14 /*ENHMETAFILE*/, 0x0080 /*OWNERDISPLAY*/, 0x0082 /*DSPBITMAP*/];

struct ClipboardGuard;

impl ClipboardGuard {
    fn open() -> Option<Self> {
        // Another app may hold the clipboard briefly; retry for up to ~250 ms.
        for _ in 0..25 {
            if unsafe { OpenClipboard(HWND::default()) }.is_ok() {
                return Some(Self);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

/// A byte copy of every memory-backed clipboard format.
pub struct ClipboardSnapshot {
    items: Vec<(u32, Vec<u8>)>,
}

/// None when the clipboard could not be opened (RDP, Excel or a clipboard manager holding it).
/// That is not the same as an empty clipboard: restoring it would empty the clipboard and lose
/// the dictation too, so callers skip the restore and leave the dictation there instead.
pub fn snapshot_clipboard() -> Option<ClipboardSnapshot> {
    let _g = ClipboardGuard::open()?;
    let mut items = Vec::new();
    let mut fmt = 0u32;
    loop {
        fmt = unsafe { EnumClipboardFormats(fmt) };
        if fmt == 0 {
            break;
        }
        if NON_MEMORY_FORMATS.contains(&fmt) {
            continue;
        }
        unsafe {
            let Ok(h) = GetClipboardData(fmt) else { continue };
            let hg = HGLOBAL(h.0);
            let size = GlobalSize(hg);
            if size == 0 || size > 64 * 1024 * 1024 {
                continue;
            }
            let p = GlobalLock(hg) as *const u8;
            if p.is_null() {
                continue;
            }
            items.push((fmt, std::slice::from_raw_parts(p, size).to_vec()));
            let _ = GlobalUnlock(hg);
        }
    }
    Some(ClipboardSnapshot { items })
}

unsafe fn put_bytes(fmt: u32, bytes: &[u8]) -> bool {
    let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) else { return false };
    let p = GlobalLock(h) as *mut u8;
    if p.is_null() {
        let _ = GlobalFree(h);
        return false;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
    let _ = GlobalUnlock(h);
    // Ownership passes to the system only on success.
    if SetClipboardData(fmt, HANDLE(h.0)).is_ok() {
        true
    } else {
        let _ = GlobalFree(h);
        false
    }
}

pub fn restore_clipboard(snap: &ClipboardSnapshot) {
    let Some(_g) = ClipboardGuard::open() else { return };
    unsafe {
        let _ = EmptyClipboard();
        for (fmt, bytes) in &snap.items {
            put_bytes(*fmt, bytes);
        }
    }
}

/// Put text on the clipboard, marked so Win+V history and cloud clipboard skip it.
pub fn set_clipboard_text(text: &str, private: bool) -> bool {
    let Some(_g) = ClipboardGuard::open() else { return false };
    unsafe {
        let _ = EmptyClipboard();
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
        let ok = put_bytes(CF_UNICODETEXT, bytes);
        if private {
            let zero = 0u32.to_le_bytes();
            let f1 = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
            let f2 = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
            let f3 = RegisterClipboardFormatW(w!("CanUploadToCloudClipboard"));
            if f1 != 0 {
                put_bytes(f1, &zero);
            }
            if f2 != 0 {
                put_bytes(f2, &zero);
            }
            if f3 != 0 {
                put_bytes(f3, &zero);
            }
        }
        ok
    }
}

pub fn get_clipboard_text() -> Option<String> {
    let _g = ClipboardGuard::open()?;
    unsafe {
        let h = GetClipboardData(CF_UNICODETEXT).ok()?;
        let hg = HGLOBAL(h.0);
        let units = GlobalSize(hg) / 2;
        let p = GlobalLock(hg) as *const u16;
        if p.is_null() {
            return None;
        }
        // Bounded by the allocation, in case the text has no terminator.
        let len = (0..units).take_while(|&i| *p.add(i) != 0).count();
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        let _ = GlobalUnlock(hg);
        Some(s)
    }
}

fn key_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn unicode_input(unit: u16, up: bool) -> INPUT {
    let flags = if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

/// Whether a process's token is elevated (run as administrator); None when it can't be read.
/// A same-account elevated process can be read with these rights from an unelevated one.
unsafe fn token_elevated(process: HANDLE) -> Option<bool> {
    let mut token = HANDLE::default();
    OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
    let mut e = TOKEN_ELEVATION::default();
    let mut len = 0u32;
    let size = std::mem::size_of::<TOKEN_ELEVATION>() as u32;
    let ok = GetTokenInformation(token, TokenElevation, Some(&mut e as *mut _ as *mut std::ffi::c_void), size, &mut len).is_ok();
    let _ = CloseHandle(token);
    ok.then_some(e.TokenIsElevated != 0)
}

/// Vellum's own elevation never changes while it runs.
static SELF_ELEVATED: once_cell::sync::Lazy<Option<bool>> = once_cell::sync::Lazy::new(|| unsafe { token_elevated(GetCurrentProcess()) });

/// Whether the foreground window's process is elevated; None when that can't be told.
fn foreground_elevated() -> Option<bool> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut token = HANDLE::default();
        let elevated = match OpenProcessToken(h, TOKEN_QUERY, &mut token) {
            Ok(()) => {
                let _ = CloseHandle(token);
                token_elevated(h)
            }
            // An elevated token's access list usually lets in only Administrators and SYSTEM,
            // which an unelevated caller's token holds deny-only: the process opened but its
            // token didn't, which is how an elevated app looks from here.
            Err(e) if e.code() == windows::Win32::Foundation::E_ACCESSDENIED => Some(true),
            Err(_) => None,
        };
        let _ = CloseHandle(h);
        elevated
    }
}

/// Windows (UIPI) silently drops synthetic keys an unelevated app sends to an elevated one, and
/// SendInput still reports success. Only a known yes on both sides counts, so an unreadable
/// token keeps the usual paste.
fn uipi_blocks(own_elevated: Option<bool>, target_elevated: Option<bool>) -> bool {
    own_elevated == Some(false) && target_elevated == Some(true)
}

/// Whether keys sent now would be dropped before reaching the foreground app.
fn foreground_blocks_keys() -> bool {
    let own = *SELF_ELEVATED;
    // An elevated Vellum reaches every app, so the target's token is only read when it matters.
    uipi_blocks(own, if own == Some(false) { foreground_elevated() } else { None })
}

fn send(inputs: &[INPUT]) {
    if !crate::sandbox::keys() {
        return;
    }
    unsafe {
        SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn held(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 }
}

/// Wait until the user has let go of Win/Alt/Shift/Ctrl, so a synthetic Ctrl+V cannot turn
/// into Win+V or Ctrl+Alt+V. Returns false if they are still held after `max`.
pub fn wait_for_modifiers_released(max: Duration) -> bool {
    let t0 = Instant::now();
    loop {
        let any = [VK_LWIN, VK_RWIN, VK_LMENU, VK_RMENU, VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL].iter().any(|&k| held(k));
        if !any {
            return true;
        }
        if t0.elapsed() >= max {
            return false;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

static SELECTION_HOLDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Held by an Edit or Ask recording from the moment it starts until its selection has been
/// copied, so an earlier dictation's paste cannot land on the text the user selected.
pub struct SelectionHold(());

impl SelectionHold {
    pub fn new() -> Self {
        SELECTION_HOLDS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Self(())
    }
}

impl Drop for SelectionHold {
    fn drop(&mut self) {
        SELECTION_HOLDS.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Wait while a Vellum chord is held (the user may already be dictating the next thing).
fn wait_for_chord_release() {
    let t0 = Instant::now();
    while crate::hotkey::chord_active() && t0.elapsed() < Duration::from_secs(600) {
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Caller-side wait before queueing a paste: the chord, then any pending selection copy.
/// Runs outside the worker so the selection copy itself is never stuck behind this paste.
fn wait_to_paste() {
    wait_for_chord_release();
    let t0 = Instant::now();
    while SELECTION_HOLDS.load(std::sync::atomic::Ordering::SeqCst) > 0 && t0.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(15));
        if crate::hotkey::chord_active() {
            wait_for_chord_release();
        }
    }
}

pub fn send_ctrl(key: VIRTUAL_KEY) {
    send(&[key_input(VK_CONTROL, false), key_input(key, false), key_input(key, true), key_input(VK_CONTROL, true)]);
}

/// One line break per `\r\n`, `\n` or lone `\r`, as `\n`: typing the `\r` of a `\r\n` as its own
/// key would give two line breaks.
fn unify_newlines(text: &str) -> std::borrow::Cow<'_, str> {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n").into()
    } else {
        text.into()
    }
}

/// Type text as Unicode keystrokes. Newlines become Shift+Enter so chat apps do not send early.
pub fn type_text(text: &str) {
    let mut batch: Vec<INPUT> = Vec::with_capacity(64);
    for ch in unify_newlines(text).chars() {
        if ch == '\n' {
            batch.extend([key_input(VK_SHIFT, false), key_input(VK_RETURN, false), key_input(VK_RETURN, true), key_input(VK_SHIFT, true)]);
            continue;
        }
        let mut buf = [0u16; 2];
        for unit in ch.encode_utf16(&mut buf) {
            batch.push(unicode_input(*unit, false));
            batch.push(unicode_input(*unit, true));
        }
        if batch.len() >= 64 {
            send(&batch);
            batch.clear();
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    if !batch.is_empty() {
        send(&batch);
    }
}

pub struct PasteOutcome {
    /// "paste", "type", or "clipboard" (the text was left on the clipboard for the user to paste).
    pub method: &'static str,
    /// For "clipboard": why, in words for the user.
    pub note: &'static str,
}

/// Keys stayed held, so synthetic keys would have combined with them.
pub const NOTE_KEYS_HELD: &str = "Keys were still held, so Vellum could not paste. The text is on your clipboard.";
/// The foreground app runs elevated and Vellum does not, so Windows would drop the keys.
pub const NOTE_ELEVATED: &str = "This app runs as administrator: press Ctrl+V";

impl PasteOutcome {
    fn sent(method: &'static str) -> Self {
        Self { method, note: "" }
    }

    fn on_clipboard(note: &'static str) -> Self {
        Self { method: "clipboard", note }
    }
}

/// Every clipboard operation runs on one worker thread, one at a time, and a paste's restore
/// finishes before the next job starts. Overlapping jobs would otherwise snapshot each other's
/// text and leave the user's own clipboard lost.
struct InsertJob {
    text: String,
    paste: bool,
    restore: bool,
    reply: std::sync::mpsc::Sender<PasteOutcome>,
}

type CaptureJob = std::sync::mpsc::Sender<Option<String>>;

#[derive(Default)]
struct Queues {
    inserts: std::collections::VecDeque<InsertJob>,
    captures: std::collections::VecDeque<CaptureJob>,
}

/// Selection captures have priority over pastes: the worker runs any waiting capture first,
/// and a paste that finds an Edit/Ask selection pending runs that capture before pasting.
/// The worker sleeps on a condvar while both queues are empty.
static QUEUES: once_cell::sync::Lazy<(std::sync::Mutex<Queues>, std::sync::Condvar)> = once_cell::sync::Lazy::new(|| {
    std::thread::Builder::new()
        .name("vellum-clipboard".into())
        .spawn(worker_loop)
        .expect("spawn clipboard thread");
    (std::sync::Mutex::new(Queues::default()), std::sync::Condvar::new())
});

fn worker_loop() {
    let (lock, cv) = &*QUEUES;
    loop {
        let next = {
            let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
            while q.inserts.is_empty() && q.captures.is_empty() {
                q = cv.wait(q).unwrap_or_else(|e| e.into_inner());
            }
            match q.captures.pop_front() {
                Some(c) => Err(c),
                None => Ok(q.inserts.pop_front().expect("non-empty")),
            }
        };
        match next {
            Err(reply) => {
                let _ = reply.send(do_capture());
            }
            Ok(job) => {
                // An update waits until the clipboard is back.
                let _working = crate::pipeline::Working::begin();
                let (outcome, pending) = do_insert(&job.text, job.paste, job.restore);
                let _ = job.reply.send(outcome);
                if let Some((snap, seq)) = pending {
                    // Give the target app time to read the clipboard before restoring.
                    std::thread::sleep(Duration::from_millis(450));
                    if unsafe { GetClipboardSequenceNumber() } == seq {
                        restore_clipboard(&snap);
                    }
                }
            }
        }
    }
}

fn pop_capture() -> Option<CaptureJob> {
    QUEUES.0.lock().unwrap_or_else(|e| e.into_inner()).captures.pop_front()
}

/// Insert text at the caret. Paste is the default; the clipboard is restored afterwards
/// unless the user copied something new in the meantime. Blocks until the text is sent.
pub fn insert(text: &str, paste: bool, restore: bool) -> PasteOutcome {
    if !crate::sandbox::keys() {
        // A sandbox build never types into the user's other apps.
        return PasteOutcome::sent("none");
    }
    wait_to_paste();
    let (rtx, rrx) = std::sync::mpsc::channel();
    {
        let (lock, cv) = &*QUEUES;
        lock.lock().unwrap_or_else(|e| e.into_inner()).inserts.push_back(InsertJob { text: text.to_string(), paste, restore, reply: rtx });
        cv.notify_one();
    }
    rrx.recv().unwrap_or(PasteOutcome::sent("none"))
}

/// Copy the current selection via Ctrl+C without disturbing the user's clipboard.
pub fn capture_selection() -> Option<String> {
    if !crate::sandbox::keys() {
        return None;
    }
    let (rtx, rrx) = std::sync::mpsc::channel();
    {
        let (lock, cv) = &*QUEUES;
        lock.lock().unwrap_or_else(|e| e.into_inner()).captures.push_back(rtx);
        cv.notify_one();
    }
    rrx.recv().ok().flatten()
}

fn do_insert(text: &str, paste: bool, restore: bool) -> (PasteOutcome, Option<(ClipboardSnapshot, u32)>) {
    // Re-check on the worker: a new chord or a pending Edit/Ask selection may have appeared
    // since the caller's wait. Run that selection's capture here, ahead of this paste.
    let t0 = Instant::now();
    loop {
        wait_for_chord_release();
        while let Some(reply) = pop_capture() {
            let _ = reply.send(do_capture());
        }
        if SELECTION_HOLDS.load(std::sync::atomic::Ordering::SeqCst) == 0 || t0.elapsed() > Duration::from_secs(10) {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    if !wait_for_modifiers_released(Duration::from_secs(8)) {
        // Synthetic keys now would combine with the held ones (Win+V, Ctrl+Alt+V...). Leave the
        // text on the clipboard instead, unrestored, and let the caller tell the user.
        set_clipboard_text(text, false);
        return (PasteOutcome::on_clipboard(NOTE_KEYS_HELD), None);
    }
    if foreground_blocks_keys() {
        // Typed or pasted, the keys would be dropped and the text lost. Leave it on the
        // clipboard, unrestored, for the user's own Ctrl+V.
        set_clipboard_text(text, false);
        return (PasteOutcome::on_clipboard(NOTE_ELEVATED), None);
    }
    if !paste || text.chars().count() <= 2 {
        type_text(text);
        return (PasteOutcome::sent("type"), None);
    }
    // An unreadable clipboard gives no snapshot, so the dictation stays on it after the paste.
    let snap = if restore { snapshot_clipboard() } else { None };
    if !set_clipboard_text(text, true) {
        type_text(text);
        return (PasteOutcome::sent("type"), None);
    }
    let seq = unsafe { GetClipboardSequenceNumber() };
    send_ctrl(VK_V);
    (PasteOutcome::sent("paste"), snap.map(|s| (s, seq)))
}

fn do_capture() -> Option<String> {
    if !wait_for_modifiers_released(Duration::from_millis(600)) {
        return None;
    }
    // When the clipboard can't be read there is nothing to put back; the copied selection stays.
    let snap = snapshot_clipboard();
    let before = unsafe { GetClipboardSequenceNumber() };
    send_ctrl(VK_C);
    let t0 = Instant::now();
    let mut text = None;
    while t0.elapsed() < Duration::from_millis(350) {
        if unsafe { GetClipboardSequenceNumber() } != before {
            std::thread::sleep(Duration::from_millis(15));
            text = get_clipboard_text();
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if text.is_none() {
        // Slow apps (Office, Electron) may still answer the Ctrl+C; give them a moment so the
        // late copy is caught and undone too.
        let grace = Duration::from_millis(700);
        if t0.elapsed() < grace {
            std::thread::sleep(grace - t0.elapsed());
        }
    }
    // Restore whenever the clipboard changed, whether or not text could be read from it.
    if let Some(snap) = snap.filter(|_| unsafe { GetClipboardSequenceNumber() } != before) {
        restore_clipboard(&snap);
    }
    text.filter(|t| !t.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crlf_pair_types_one_line_break() {
        assert_eq!(unify_newlines("one\r\ntwo"), "one\ntwo");
        assert_eq!(unify_newlines("a\r\n\r\nb"), "a\n\nb");
        assert_eq!(unify_newlines("old mac\rline"), "old mac\nline");
        assert_eq!(unify_newlines("unix\nline"), "unix\nline");
        assert!(matches!(unify_newlines("no breaks"), std::borrow::Cow::Borrowed(_)));
    }

    #[test]
    fn only_an_elevated_target_from_an_unelevated_vellum_is_blocked() {
        assert!(uipi_blocks(Some(false), Some(true)));
        assert!(!uipi_blocks(Some(false), Some(false)));
        assert!(!uipi_blocks(Some(true), Some(true)));
        assert!(!uipi_blocks(Some(true), None));
        // Unknown on either side keeps the usual paste.
        assert!(!uipi_blocks(Some(false), None));
        assert!(!uipi_blocks(None, Some(true)));
    }

    #[test]
    fn vellums_own_elevation_can_be_read() {
        // Reading the token is what the elevated-target check rests on; its own always opens.
        assert!(SELF_ELEVATED.is_some());
    }

    #[test]
    fn clipboard_outcomes_say_why() {
        assert_eq!(PasteOutcome::on_clipboard(NOTE_ELEVATED).method, "clipboard");
        assert_eq!(PasteOutcome::on_clipboard(NOTE_ELEVATED).note, "This app runs as administrator: press Ctrl+V");
        assert_eq!(PasteOutcome::sent("paste").note, "");
    }
}
