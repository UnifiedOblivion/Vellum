//! Global hotkeys through a low-level keyboard hook (WH_KEYBOARD_LL).
//!
//! RegisterHotKey cannot report key release or modifier-only chords such as Ctrl+Win,
//! which hold-to-talk needs, so Vellum watches the keyboard itself. The callback does
//! only set arithmetic and a channel send, staying far below Windows' hook timeout.

use parking_lot::Mutex;
use std::collections::BTreeSet;
use std::time::Instant;
use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Dictate,
    Command,
    Ask,
    PasteLast,
    HandsFree,
}

#[derive(Clone, Debug)]
pub enum HotkeyEvent {
    Down(Action, Instant),
    Up(Action, Instant),
    /// The held chord turned into some other shortcut (e.g. Ctrl+Win+D); drop the recording.
    Abort(Action),
    /// Escape pressed while Vellum is busy.
    Cancel,
    /// The pill's menu or its Finish button: start this action hands-free, or finish the
    /// recording already running.
    Toggle(Action),
    /// A chord captured for the shortcut editor.
    Captured(Vec<String>),
    /// The keys held so far while capturing, so the editor can light them as they go down.
    Capturing(Vec<String>),
}

/// Modifiers first in a fixed order (Ctrl, Win, Alt, Shift), then the rest.
fn ordered(set: &[&'static str]) -> Vec<String> {
    let mut keys: Vec<&'static str> = set.to_vec();
    keys.sort_unstable_by_key(|&k| (MODIFIERS.iter().position(|&m| m == k).unwrap_or(9), k));
    keys.into_iter().map(str::to_string).collect()
}

struct Binding {
    action: Action,
    keys: BTreeSet<String>,
}

fn binding_matches(b: &Binding, pressed: &[&'static str]) -> bool {
    b.keys.len() == pressed.len() && pressed.iter().all(|&k| b.keys.contains(k))
}

struct State {
    tx: Option<UnboundedSender<HotkeyEvent>>,
    bindings: Vec<Binding>,
    /// Currently held key names, stored in a reused flat Vec so `WH_KEYBOARD_LL` performs zero
    /// heap allocations or deallocations on ordinary keystrokes system-wide.
    pressed: Vec<&'static str>,
    /// The virtual-key code each pressed non-modifier (or swallowed) name came from, for stale checks.
    pressed_vk: Vec<(&'static str, u32)>,
    active: Option<Action>,
    active_since: Option<Instant>,
    /// Keys swallowed on key-down whose key-up must be swallowed too.
    swallowed: Vec<u32>,
    capture: Option<Vec<&'static str>>,
    busy: bool,
    /// A reminder or alarm card is showing; Esc dismisses it.
    alert: bool,
    /// A chord with Win or Alt fired; mask the next release of Win, Alt or Shift.
    mask_used: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    tx: None,
    bindings: Vec::new(),
    pressed: Vec::new(),
    pressed_vk: Vec::new(),
    active: None,
    active_since: None,
    swallowed: Vec::new(),
    capture: None,
    busy: false,
    alert: false,
    mask_used: false,
});

/// The hook is installed, so pill.rs hears Esc from it instead of polling the key.
static HOOKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Lock-free mirror of `State.busy` so background pollers (`pill.rs`, `research.rs`) never
/// contend with `WH_KEYBOARD_LL`'s `STATE` mutex.
static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static ALLOW_INJECTED: once_cell::sync::Lazy<bool> =
    once_cell::sync::Lazy::new(|| std::env::var("VELLUM_ALLOW_INJECTED").map(|v| v == "1").unwrap_or(false));

const MODIFIERS: [&str; 4] = ["Ctrl", "Win", "Alt", "Shift"];
/// An unassigned virtual key, injected so a released Win key does not open Start.
const VK_DUMMY: u16 = 0xE8;

/// Static key name for every bindable virtual-key code, avoiding heap allocations inside the
/// global `WH_KEYBOARD_LL` keyboard hook.
fn key_name_static(vk: u32) -> Option<&'static str> {
    const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    const LETTERS: [&str; 26] = [
        "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V",
        "W", "X", "Y", "Z",
    ];
    const NUMPAD: [&str; 10] = ["Num0", "Num1", "Num2", "Num3", "Num4", "Num5", "Num6", "Num7", "Num8", "Num9"];
    const FN_KEYS: [&str; 24] = [
        "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F13", "F14", "F15", "F16", "F17",
        "F18", "F19", "F20", "F21", "F22", "F23", "F24",
    ];
    let vk16 = VIRTUAL_KEY(vk as u16);
    let name = match vk16 {
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL => "Ctrl",
        VK_LWIN | VK_RWIN => "Win",
        VK_MENU | VK_LMENU | VK_RMENU => "Alt",
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT => "Shift",
        VK_SPACE => "Space",
        VK_CAPITAL => "CapsLock",
        VK_TAB => "Tab",
        VK_RETURN => "Enter",
        VK_ESCAPE => "Esc",
        VK_INSERT => "Insert",
        VK_HOME => "Home",
        VK_END => "End",
        VK_PRIOR => "PageUp",
        VK_NEXT => "PageDown",
        VK_PAUSE => "Pause",
        VK_SCROLL => "ScrollLock",
        VK_APPS => "Menu",
        VK_OEM_3 => "`",
        VK_OEM_PERIOD => ".",
        VK_OEM_COMMA => ",",
        VK_OEM_2 => "/",
        VK_OEM_1 => ";",
        _ if (0x70..=0x87).contains(&vk) => FN_KEYS[(vk - 0x70) as usize],
        _ if (0x30..=0x39).contains(&vk) => DIGITS[(vk - 0x30) as usize],
        _ if (0x41..=0x5A).contains(&vk) => LETTERS[(vk - 0x41) as usize],
        _ if (0x60..=0x69).contains(&vk) => NUMPAD[(vk - 0x60) as usize],
        _ => return None,
    };
    Some(name)
}

#[cfg(test)]
pub fn key_name(vk: u32) -> Option<String> {
    key_name_static(vk).map(str::to_string)
}

fn is_modifier(name: &str) -> bool {
    MODIFIERS.contains(&name)
}

/// Replace the active bindings (called at start-up and whenever settings change).
pub fn set_bindings(list: Vec<(Action, Vec<String>)>) {
    let mut st = STATE.lock();
    st.bindings = list
        .into_iter()
        .filter(|(_, k)| !k.is_empty())
        .map(|(action, keys)| Binding { action, keys: keys.into_iter().collect() })
        .collect();
    // Prefer the most specific chord when several match.
    st.bindings.sort_by(|a, b| b.keys.len().cmp(&a.keys.len()));
}

pub fn set_busy(busy: bool) {
    BUSY.store(busy, std::sync::atomic::Ordering::Release);
    STATE.lock().busy = busy;
}

/// A recording or its processing is under way (research.rs holds its result card until it ends).
pub fn is_busy() -> bool {
    BUSY.load(std::sync::atomic::Ordering::Acquire)
}

/// A reminder or alarm card is on screen: Esc dismisses it (alarm.rs) instead of reaching the app.
pub fn set_alert(shown: bool) {
    STATE.lock().alert = shown;
}

pub fn alert_shown() -> bool {
    STATE.lock().alert
}

pub fn hooked() -> bool {
    HOOKED.load(std::sync::atomic::Ordering::Acquire)
}

/// What Esc going down does: cancel the work or alert under way, close the pill's menu, or both
/// (a menu left open under an alert closes with it). Swallowed whenever it does either.
fn esc_targets(busy: bool, alert: bool, menu: bool) -> (bool, bool) {
    (busy || alert, menu)
}

/// True while one of Vellum's chords is held down. Confirms the chord's modifiers with the
/// async key state (modifiers are never swallowed, so that state is reliable); a chord whose
/// key-up was never seen is cleared and aborted here, so it cannot stall pasting.
pub fn chord_active() -> bool {
    let mut st = STATE.lock();
    let Some(active) = st.active else { return false };
    // The key that completed the chord shows in the async state only after the hook returns.
    if st.active_since.map(|t| t.elapsed() < std::time::Duration::from_millis(300)).unwrap_or(true) {
        return true;
    }
    let mods_down = st
        .bindings
        .iter()
        .filter(|b| b.action == active)
        .any(|b| b.keys.iter().filter(|k| is_modifier(k)).all(|k| modifier_down(k)));
    if mods_down {
        return true;
    }
    // The chord's key-up was missed: forget its keys too, so a stale swallowed key cannot make
    // the next chord match the wrong binding.
    let stale: Vec<String> = st.bindings.iter().filter(|b| b.action == active).flat_map(|b| b.keys.iter().cloned()).collect();
    for k in &stale {
        if let Some(pos) = st.pressed_vk.iter().position(|&(name, _)| name == k.as_str()) {
            let (_, vk) = st.pressed_vk.swap_remove(pos);
            swallowed_remove(&mut st.swallowed, vk);
        }
        st.pressed.retain(|&name| name != k.as_str());
    }
    st.active = None;
    if let Some(tx) = &st.tx {
        let _ = tx.send(HotkeyEvent::Abort(active));
    }
    false
}

fn async_down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

fn modifier_down(name: &str) -> bool {
    let vks: &[VIRTUAL_KEY] = match name {
        "Ctrl" => &[VK_LCONTROL, VK_RCONTROL],
        "Win" => &[VK_LWIN, VK_RWIN],
        "Alt" => &[VK_LMENU, VK_RMENU],
        "Shift" => &[VK_LSHIFT, VK_RSHIFT],
        _ => return false,
    };
    vks.iter().any(|vk| async_down(vk.0))
}

pub fn begin_capture() {
    STATE.lock().capture = Some(Vec::with_capacity(8));
}

pub fn cancel_capture() {
    STATE.lock().capture = None;
}

fn send_dummy_key() {
    let mk = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(VK_DUMMY), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    };
    let inputs = [mk(KEYBD_EVENT_FLAGS(0)), mk(KEYEVENTF_KEYUP)];
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn pressed_vk_get(list: &[(&'static str, u32)], name: &str) -> Option<u32> {
    list.iter().find(|&&(k, _)| k == name).map(|&(_, vk)| vk)
}

fn pressed_vk_set(list: &mut Vec<(&'static str, u32)>, name: &'static str, vk: u32) {
    if let Some((_, cur)) = list.iter_mut().find(|(k, _)| *k == name) {
        *cur = vk;
    } else {
        list.push((name, vk));
    }
}

fn swallowed_insert(list: &mut Vec<u32>, vk: u32) {
    if !list.contains(&vk) {
        list.push(vk);
    }
}

fn swallowed_remove(list: &mut Vec<u32>, vk: u32) -> bool {
    if let Some(pos) = list.iter().position(|&x| x == vk) {
        list.swap_remove(pos);
        true
    } else {
        false
    }
}

/// Drop keys Windows no longer reports as held (a key-up we never saw, e.g. after Win+L or UAC
/// took the input). If the active chord lost a key that way, it is aborted: its Up never came.
fn purge_stale(st: &mut State, current: &str) {
    if st.pressed.is_empty() {
        return;
    }
    let pressed_vk = &st.pressed_vk;
    let swallowed = &st.swallowed;
    let held = |name: &str| -> bool {
        if is_modifier(name) {
            // A Win key swallowed while recording a shortcut never reaches the async state either.
            return modifier_down(name) || pressed_vk_get(pressed_vk, name).is_some_and(|vk| swallowed.contains(&vk));
        }
        // Windows never updates the async state for a key the hook swallowed, so a swallowed
        // key counts as held until its key-up arrives.
        pressed_vk_get(pressed_vk, name).map(|vk| swallowed.contains(&vk) || async_down(vk as u16)).unwrap_or(false)
    };
    let before = st.pressed.len();
    st.pressed.retain(|&k| k == current || held(k));
    if st.pressed.len() == before {
        return;
    }
    let pressed = &st.pressed;
    st.pressed_vk.retain(|&(k, _)| pressed.contains(&k));
    if let Some(active) = st.active {
        let still_held = st.bindings.iter().any(|b| b.action == active && b.keys.iter().all(|k| st.pressed.contains(&k.as_str())));
        if !still_held {
            st.active = None;
            if let Some(tx) = &st.tx {
                let _ = tx.send(HotkeyEvent::Abort(active));
            }
        }
    }
}

fn press(st: &mut State, name: &'static str, vk: u32) {
    if !st.pressed.contains(&name) {
        st.pressed.push(name);
    }
    if !is_modifier(name) {
        pressed_vk_set(&mut st.pressed_vk, name, vk);
    }
}

fn release(st: &mut State, name: &str) {
    st.pressed.retain(|&k| k != name);
    st.pressed_vk.retain(|&(k, _)| k != name);
}

/// Returns true when the key event must be swallowed.
fn on_key(vk: u32, down: bool) -> bool {
    let Some(name) = key_name_static(vk) else {
        // A key Vellum cannot bind (arrows, Delete, Backspace...) pressed while a chord is held
        // means the user is using some other shortcut, such as Ctrl+Win+Left to switch desktops.
        if down {
            let mut st = STATE.lock();
            if let Some(active) = st.active.take() {
                if let Some(tx) = &st.tx {
                    let _ = tx.send(HotkeyEvent::Abort(active));
                }
            }
        }
        return false;
    };
    let mut st = STATE.lock();
    let now = Instant::now();

    // Shortcut editor capture: swallow everything, report the chord when all keys are up.
    if st.capture.is_some() {
        let swallow = !is_modifier(name) || name == "Win";
        if down {
            purge_stale(&mut st, name);
            let repeat = st.pressed.contains(&name);
            press(&mut st, name, vk);
            if swallow {
                // Swallowed keys never reach Windows' key state; remember them so purge_stale
                // doesn't drop them while they are still held.
                pressed_vk_set(&mut st.pressed_vk, name, vk);
                swallowed_insert(&mut st.swallowed, vk);
            }
            let snapshot = st.pressed.clone();
            if let Some(c) = st.capture.as_mut() {
                for &k in &snapshot {
                    if !c.contains(&k) {
                        c.push(k);
                    }
                }
            }
            if !repeat {
                if let Some(tx) = &st.tx {
                    let _ = tx.send(HotkeyEvent::Capturing(ordered(&snapshot)));
                }
            }
        } else {
            release(&mut st, name);
            swallowed_remove(&mut st.swallowed, vk);
            if st.pressed.is_empty() {
                let chord = st.capture.take().unwrap_or_default();
                if let Some(tx) = &st.tx {
                    let _ = tx.send(HotkeyEvent::Captured(ordered(&chord)));
                }
            } else if let Some(tx) = &st.tx {
                let _ = tx.send(HotkeyEvent::Capturing(ordered(&st.pressed)));
            }
        }
        return swallow;
    }

    if down && name == "Esc" {
        // The menu flag is read from pill.rs itself, not copied here: a copy set in a second step
        // could end up open while the menu is closed, and then swallow Esc in every app.
        let (cancel, close_menu) = esc_targets(st.busy, st.alert, crate::pill::menu_open());
        if cancel {
            if let Some(tx) = &st.tx {
                let _ = tx.send(HotkeyEvent::Cancel);
            }
        }
        if close_menu {
            // pill.rs takes its own locks; never call into it holding this one.
            drop(st);
            crate::pill::esc();
            return true;
        }
        if cancel {
            return true;
        }
    }

    if down {
        purge_stale(&mut st, name);
        if st.pressed.contains(&name) {
            // Auto-repeat.
            return st.swallowed.contains(&vk);
        }
        press(&mut st, name, vk);
        // Win or Alt in a chord need a masking key on release: Win would open Start, Alt would
        // focus the menu bar, and Alt+Shift would switch the keyboard layout.
        let matched = st
            .bindings
            .iter()
            .find(|b| binding_matches(b, &st.pressed))
            .map(|b| (b.action, b.keys.contains("Win") || b.keys.contains("Alt")));
        if let Some((action, needs_mask)) = matched {
            if st.active != Some(action) {
                if let (Some(prev), Some(tx)) = (st.active, &st.tx) {
                    // Chord grew into a different binding (e.g. Ctrl+Win -> Ctrl+Win+Alt).
                    let _ = tx.send(HotkeyEvent::Up(prev, now));
                }
                st.active = Some(action);
                st.active_since = Some(now);
                if needs_mask {
                    st.mask_used = true;
                }
                if let Some(tx) = &st.tx {
                    let _ = tx.send(HotkeyEvent::Down(action, now));
                }
            }
            if !is_modifier(name) {
                swallowed_insert(&mut st.swallowed, vk);
                return true;
            }
        } else if let Some(active) = st.active {
            // Still a prefix of some binding? Keep waiting; otherwise it became another shortcut.
            let could_grow = st.bindings.iter().any(|b| st.pressed.iter().all(|&k| b.keys.contains(k)));
            if !could_grow {
                st.active = None;
                if let Some(tx) = &st.tx {
                    let _ = tx.send(HotkeyEvent::Abort(active));
                }
            }
        }
        false
    } else {
        release(&mut st, name);
        if let Some(action) = st.active {
            let still_held = st.bindings.iter().any(|b| b.action == action && b.keys.iter().all(|k| st.pressed.contains(&k.as_str())));
            if !still_held {
                st.active = None;
                if let Some(tx) = &st.tx {
                    let _ = tx.send(HotkeyEvent::Up(action, now));
                }
            }
        }
        if matches!(name, "Win" | "Alt" | "Shift") && st.mask_used {
            st.mask_used = false;
            drop(st);
            send_dummy_key();
            return false;
        }
        swallowed_remove(&mut st.swallowed, vk)
    }
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let injected = info.flags.0 & LLKHF_INJECTED.0 != 0;
        // Debug builds can accept synthetic keys (VELLUM_ALLOW_INJECTED=1) for automated testing;
        // our own dummy key is always ignored.
        let allow_injected = cfg!(debug_assertions) && *ALLOW_INJECTED && info.vkCode != VK_DUMMY as u32;
        if !injected || allow_injected {
            let msg = wparam.0 as u32;
            let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            if (down || up) && on_key(info.vkCode, down) {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Install the hook on a dedicated thread with its own message loop.
pub fn start(tx: UnboundedSender<HotkeyEvent>) {
    STATE.lock().tx = Some(tx);
    if !crate::sandbox::keys() {
        log::info!("hotkeys: off in the sandbox build (VELLUM_SANDBOX_HOTKEYS=1 turns them on)");
        return;
    }
    if cfg!(debug_assertions) && *ALLOW_INJECTED {
        log::info!("hotkeys: accepting synthetic key events (debug)");
    }
    std::thread::Builder::new()
        .name("vellum-hotkeys".into())
        .spawn(|| unsafe {
            let mut hook = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) {
                Ok(h) => h,
                Err(e) => {
                    log::error!("keyboard hook failed: {e}");
                    return;
                }
            };
            log::info!("keyboard hook installed");
            HOOKED.store(true, std::sync::atomic::Ordering::Release);
            // Windows silently drops a low-level hook that ever answers too slowly (e.g. while the
            // PC is under heavy load), so reinstall it every two minutes while no chord is held.
            let _ = SetTimer(None, 0, 120_000, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_TIMER {
                    let idle = STATE.lock().active.is_none();
                    if idle {
                        if let Ok(fresh) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) {
                            let _ = UnhookWindowsHookEx(hook);
                            hook = fresh;
                        }
                    }
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = UnhookWindowsHookEx(hook);
        })
        .expect("spawn hotkey thread");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(key_name(0xA2).as_deref(), Some("Ctrl"));
        assert_eq!(key_name(0x5B).as_deref(), Some("Win"));
        assert_eq!(key_name(0x41).as_deref(), Some("A"));
        assert_eq!(key_name(0x78).as_deref(), Some("F9"));
    }

    #[test]
    fn esc_reaches_the_app_only_when_vellum_has_nothing_for_it() {
        assert_eq!(esc_targets(false, false, false), (false, false));
        assert_eq!(esc_targets(true, false, false), (true, false));
        assert_eq!(esc_targets(false, true, false), (true, false));
        // The open menu takes it alone, and closes along with an alert or a cancel.
        assert_eq!(esc_targets(false, false, true), (false, true));
        assert_eq!(esc_targets(false, true, true), (true, true));
    }

    #[test]
    fn flat_key_state_orders_and_matches_bindings_without_duplication() {
        let binding = Binding {
            action: Action::Ask,
            keys: ["Ctrl", "Win", "Shift"].into_iter().map(str::to_string).collect(),
        };
        assert!(binding_matches(&binding, &["Shift", "Ctrl", "Win"]));
        assert!(!binding_matches(&binding, &["Ctrl", "Win"]));
        assert!(!binding_matches(&binding, &["Ctrl", "Win", "Alt"]));
        assert_eq!(ordered(&["A", "Shift", "Ctrl", "Win"]), vec!["Ctrl", "Win", "Shift", "A"]);
    }
}
