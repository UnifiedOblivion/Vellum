//! Global hotkeys through a low-level keyboard hook (WH_KEYBOARD_LL).
//!
//! RegisterHotKey cannot report key release or modifier-only chords such as Ctrl+Win,
//! which hold-to-talk needs, so Vellum watches the keyboard itself. The callback does
//! only set arithmetic and a channel send, staying far below Windows' hook timeout.

use parking_lot::Mutex;
use std::collections::{BTreeMap, BTreeSet};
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
fn ordered(set: &BTreeSet<String>) -> Vec<String> {
    let mut keys: Vec<String> = set.iter().cloned().collect();
    keys.sort_by_key(|k| MODIFIERS.iter().position(|m| m == k).unwrap_or(9));
    keys
}

struct Binding {
    action: Action,
    keys: BTreeSet<String>,
}

struct State {
    tx: Option<UnboundedSender<HotkeyEvent>>,
    bindings: Vec<Binding>,
    pressed: BTreeSet<String>,
    /// The virtual-key code each pressed non-modifier name came from, for stale-key checks.
    pressed_vk: BTreeMap<String, u32>,
    active: Option<Action>,
    active_since: Option<Instant>,
    /// Keys swallowed on key-down whose key-up must be swallowed too.
    swallowed: BTreeSet<u32>,
    capture: Option<BTreeSet<String>>,
    busy: bool,
    /// A reminder or alarm card is showing; Esc dismisses it.
    alert: bool,
    /// A chord with Win or Alt fired; mask the next release of Win, Alt or Shift.
    mask_used: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    tx: None,
    bindings: Vec::new(),
    pressed: BTreeSet::new(),
    pressed_vk: BTreeMap::new(),
    active: None,
    active_since: None,
    swallowed: BTreeSet::new(),
    capture: None,
    busy: false,
    alert: false,
    mask_used: false,
});

/// The hook is installed, so pill.rs hears Esc from it instead of polling the key.
static HOOKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static ALLOW_INJECTED: once_cell::sync::Lazy<bool> =
    once_cell::sync::Lazy::new(|| std::env::var("VELLUM_ALLOW_INJECTED").map(|v| v == "1").unwrap_or(false));

const MODIFIERS: [&str; 4] = ["Ctrl", "Win", "Alt", "Shift"];
/// An unassigned virtual key, injected so a released Win key does not open Start.
const VK_DUMMY: u16 = 0xE8;

pub fn key_name(vk: u32) -> Option<String> {
    let vk16 = VIRTUAL_KEY(vk as u16);
    let name = match vk16 {
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL => "Ctrl".into(),
        VK_LWIN | VK_RWIN => "Win".into(),
        VK_MENU | VK_LMENU | VK_RMENU => "Alt".into(),
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT => "Shift".into(),
        VK_SPACE => "Space".into(),
        VK_CAPITAL => "CapsLock".into(),
        VK_TAB => "Tab".into(),
        VK_RETURN => "Enter".into(),
        VK_ESCAPE => "Esc".into(),
        VK_INSERT => "Insert".into(),
        VK_HOME => "Home".into(),
        VK_END => "End".into(),
        VK_PRIOR => "PageUp".into(),
        VK_NEXT => "PageDown".into(),
        VK_PAUSE => "Pause".into(),
        VK_SCROLL => "ScrollLock".into(),
        VK_APPS => "Menu".into(),
        VK_OEM_3 => "`".into(),
        VK_OEM_PERIOD => ".".into(),
        VK_OEM_COMMA => ",".into(),
        VK_OEM_2 => "/".into(),
        VK_OEM_1 => ";".into(),
        _ if (0x70..=0x87).contains(&vk) => format!("F{}", vk - 0x6F),
        _ if (0x30..=0x39).contains(&vk) || (0x41..=0x5A).contains(&vk) => char::from(vk as u8).to_string(),
        _ if (0x60..=0x69).contains(&vk) => format!("Num{}", vk - 0x60),
        _ => return None,
    };
    Some(name)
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
    STATE.lock().busy = busy;
}

/// A recording or its processing is under way (research.rs holds its result card until it ends).
pub fn is_busy() -> bool {
    STATE.lock().busy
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
        if let Some(vk) = st.pressed_vk.remove(k) {
            st.swallowed.remove(&vk);
        }
        st.pressed.remove(k);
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
    STATE.lock().capture = Some(BTreeSet::new());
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

/// Drop keys Windows no longer reports as held (a key-up we never saw, e.g. after Win+L or UAC
/// took the input). If the active chord lost a key that way, it is aborted: its Up never came.
fn purge_stale(st: &mut State, current: &str) {
    let pressed_vk = st.pressed_vk.clone();
    let swallowed = st.swallowed.clone();
    let held = |name: &str| -> bool {
        if is_modifier(name) {
            // A Win key swallowed while recording a shortcut never reaches the async state either.
            return modifier_down(name) || pressed_vk.get(name).is_some_and(|vk| swallowed.contains(vk));
        }
        // Windows never updates the async state for a key the hook swallowed, so a swallowed
        // key counts as held until its key-up arrives.
        pressed_vk.get(name).map(|&vk| swallowed.contains(&vk) || async_down(vk as u16)).unwrap_or(false)
    };
    let before = st.pressed.len();
    st.pressed.retain(|k| k == current || held(k));
    if st.pressed.len() == before {
        return;
    }
    let pressed = st.pressed.clone();
    st.pressed_vk.retain(|k, _| pressed.contains(k));
    if let Some(active) = st.active {
        let still_held = st.bindings.iter().any(|b| b.action == active && b.keys.iter().all(|k| st.pressed.contains(k)));
        if !still_held {
            st.active = None;
            if let Some(tx) = &st.tx {
                let _ = tx.send(HotkeyEvent::Abort(active));
            }
        }
    }
}

fn press(st: &mut State, name: &str, vk: u32) {
    st.pressed.insert(name.to_string());
    if !is_modifier(name) {
        st.pressed_vk.insert(name.to_string(), vk);
    }
}

fn release(st: &mut State, name: &str) {
    st.pressed.remove(name);
    st.pressed_vk.remove(name);
}

/// Returns true when the key event must be swallowed.
fn on_key(vk: u32, down: bool) -> bool {
    let Some(name) = key_name(vk) else {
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
        let swallow = !is_modifier(&name) || name == "Win";
        if down {
            purge_stale(&mut st, &name);
            let repeat = st.pressed.contains(&name);
            press(&mut st, &name, vk);
            if swallow {
                // Swallowed keys never reach Windows' key state; remember them so purge_stale
                // doesn't drop them while they are still held.
                st.pressed_vk.insert(name.clone(), vk);
                st.swallowed.insert(vk);
            }
            let snapshot = st.pressed.clone();
            if let Some(c) = st.capture.as_mut() {
                c.extend(snapshot.iter().cloned());
            }
            if !repeat {
                if let Some(tx) = &st.tx {
                    let _ = tx.send(HotkeyEvent::Capturing(ordered(&snapshot)));
                }
            }
        } else {
            release(&mut st, &name);
            st.swallowed.remove(&vk);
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
        purge_stale(&mut st, &name);
        if st.pressed.contains(&name) {
            // Auto-repeat.
            return st.swallowed.contains(&vk);
        }
        press(&mut st, &name, vk);
        // Win or Alt in a chord need a masking key on release: Win would open Start, Alt would
        // focus the menu bar, and Alt+Shift would switch the keyboard layout.
        let matched = st.bindings.iter().find(|b| b.keys == st.pressed).map(|b| (b.action, b.keys.contains("Win") || b.keys.contains("Alt")));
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
            if !is_modifier(&name) {
                st.swallowed.insert(vk);
                return true;
            }
        } else if let Some(active) = st.active {
            // Still a prefix of some binding? Keep waiting; otherwise it became another shortcut.
            let could_grow = st.bindings.iter().any(|b| st.pressed.iter().all(|k| b.keys.contains(k)));
            if !could_grow {
                st.active = None;
                if let Some(tx) = &st.tx {
                    let _ = tx.send(HotkeyEvent::Abort(active));
                }
            }
        }
        false
    } else {
        release(&mut st, &name);
        if let Some(action) = st.active {
            let still_held = st.bindings.iter().any(|b| b.action == action && b.keys.iter().all(|k| st.pressed.contains(k)));
            if !still_held {
                st.active = None;
                if let Some(tx) = &st.tx {
                    let _ = tx.send(HotkeyEvent::Up(action, now));
                }
            }
        }
        if matches!(name.as_str(), "Win" | "Alt" | "Shift") && st.mask_used {
            st.mask_used = false;
            drop(st);
            send_dummy_key();
            return false;
        }
        st.swallowed.remove(&vk)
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
}
