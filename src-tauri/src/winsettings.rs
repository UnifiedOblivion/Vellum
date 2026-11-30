//! The assistant's windows_setting tool: it changes Windows settings rather than only opening their
//! pages, and reports the state Windows ends up in ("Bluetooth is on").
//!
//! How each one is done, and how sure it is:
//! - Wi-Fi and Bluetooth: Windows.Devices.Radios, the documented radio API behind the quick
//!   settings buttons. When Windows refuses radio access, the switch on the Settings page is used.
//! - Dark mode: the Personalize registry values Settings itself writes, then the
//!   WM_SETTINGCHANGE "ImmersiveColorSet" broadcast that makes the taskbar and open apps repaint.
//! - Brightness: built-in panels through WMI (WmiMonitorBrightnessMethods); external monitors over
//!   DDC/CI (dxva2), which works only when the monitor allows it (an option in its own menu).
//! - Night light, Do not disturb and airplane mode have no supported API (night light lives in an
//!   undocumented CloudStore blob whose layout changes between builds). Vellum flips the switch on
//!   the Settings page itself through UI Automation, found by its automation id (the same in every
//!   language), then reads the switch back. Settings shows for a moment, and closes again if it was
//!   not already open.
//! - Default output and input device: IPolicyConfig, the interface Windows' own sound settings
//!   use. It is undocumented but unchanged since Windows 7 (EarTrumpet and SoundSwitch rely on it).
//!
//! Turning Wi-Fi off or airplane mode on can cut Vellum's own connection before it has answered,
//! so those two happen a few seconds after the reply instead of at once.

use crate::tools::{self, arg, blocking, ToolOutput};
use serde_json::{json, Value};
use std::os::windows::process::CommandExt;
use std::time::{Duration, Instant};
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::*;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// How long after the reply Wi-Fi goes off / airplane mode goes on.
const CUT_DELAY: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Setting {
    Wifi,
    Bluetooth,
    Airplane,
    Dark,
    NightLight,
    Dnd,
    Brightness,
    Output,
    Input,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Get,
    On,
    Off,
    Toggle,
    Set,
    Up,
    Down,
    List,
}

const SETTINGS: [&str; 9] = ["wifi", "bluetooth", "airplane_mode", "dark_mode", "night_light", "do_not_disturb", "brightness", "output_device", "input_device"];

pub fn schema() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "windows_setting",
            "description": "Change or read a Windows setting and get back its real state. wifi, bluetooth, airplane_mode, dark_mode, night_light, do_not_disturb: on, off, toggle or get. brightness: set (value 0-100), up, down or get, on every display that allows it. output_device (speakers, headphones) and input_device (microphone): list, get, or set with value = the device name. Use open_settings only to show a page.",
            "parameters": {
                "type": "object",
                "properties": {
                    "setting": { "type": "string", "enum": SETTINGS },
                    "action": { "type": "string", "enum": ["get", "on", "off", "toggle", "set", "up", "down", "list"] },
                    "value": { "type": "string", "description": "Brightness percent for set, or the device name for output_device / input_device set." },
                    "scope": { "type": "string", "enum": ["both", "apps", "system"], "description": "dark_mode only: apps, Windows itself (taskbar, Start), or both (the default)." }
                },
                "required": ["setting", "action"],
                "additionalProperties": false
            }
        }
    })
}

fn parse_setting(raw: &str) -> Option<Setting> {
    let s = raw.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    Some(match s.as_str() {
        "wifi" | "wi_fi" | "wireless" | "wlan" => Setting::Wifi,
        "bluetooth" | "bt" => Setting::Bluetooth,
        "airplane_mode" | "airplane" | "aeroplane_mode" | "flight_mode" | "flight" => Setting::Airplane,
        "dark_mode" | "dark" | "dark_theme" | "theme" => Setting::Dark,
        "night_light" | "nightlight" | "night_mode" | "blue_light" => Setting::NightLight,
        "do_not_disturb" | "dnd" | "focus" | "focus_assist" | "quiet_hours" => Setting::Dnd,
        "brightness" | "screen_brightness" | "display_brightness" => Setting::Brightness,
        "output_device" | "output" | "speakers" | "playback_device" | "audio_output" => Setting::Output,
        "input_device" | "input" | "microphone" | "mic" | "recording_device" | "audio_input" => Setting::Input,
        _ => return None,
    })
}

fn parse_act(raw: &str) -> Option<Act> {
    Some(match raw.trim().to_ascii_lowercase().as_str() {
        "get" | "status" | "state" | "read" => Act::Get,
        "on" | "enable" | "true" | "turn_on" => Act::On,
        "off" | "disable" | "false" | "turn_off" => Act::Off,
        "toggle" | "switch" | "flip" => Act::Toggle,
        "set" => Act::Set,
        "up" | "increase" | "raise" | "brighter" => Act::Up,
        "down" | "decrease" | "lower" | "dimmer" | "dim" => Act::Down,
        "list" => Act::List,
        _ => return None,
    })
}

/// Which actions each setting takes; anything else is refused before touching the system.
fn allowed(setting: Setting, act: Act) -> bool {
    match setting {
        Setting::Brightness => matches!(act, Act::Get | Act::Set | Act::Up | Act::Down),
        Setting::Output | Setting::Input => matches!(act, Act::Get | Act::List | Act::Set),
        _ => matches!(act, Act::Get | Act::On | Act::Off | Act::Toggle),
    }
}

fn on_off(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

/// Brightness from loose model output: 40, "40", "40%". None when it isn't a number in 0..=100.
fn percent(raw: &str) -> Option<u32> {
    let v: f64 = raw.trim().trim_end_matches('%').trim().parse().ok()?;
    (0.0..=100.0).contains(&v).then(|| v.round() as u32)
}

pub async fn run(args: &Value) -> ToolOutput {
    let args = match args {
        Value::String(s) => serde_json::from_str::<Value>(s).unwrap_or(json!({})),
        other => other.clone(),
    };
    let raw_setting = arg(&args, "setting");
    let Some(setting) = parse_setting(&raw_setting) else {
        return ToolOutput::fail(format!("Unknown setting '{raw_setting}'; use one of {}.", SETTINGS.join(", ")));
    };
    let raw_act = arg(&args, "action");
    let Some(act) = parse_act(&raw_act) else {
        return ToolOutput::fail(format!("Unknown action '{raw_act}'; use get, on, off, toggle, set, up, down or list."));
    };
    if !allowed(setting, act) {
        let ok = match setting {
            Setting::Brightness => "get, set, up or down",
            Setting::Output | Setting::Input => "get, list or set",
            _ => "get, on, off or toggle",
        };
        return ToolOutput::fail(format!("{raw_setting} takes {ok}, not {raw_act}."));
    }
    let value = arg(&args, "value");
    match setting {
        Setting::Wifi | Setting::Bluetooth => blocking(move || radio(setting, act)).await,
        Setting::Airplane => blocking(move || switch_setting(&AIRPLANE, act)).await,
        Setting::NightLight => blocking(move || switch_setting(&NIGHT_LIGHT, act)).await,
        Setting::Dnd => blocking(move || switch_setting(&DND, act)).await,
        Setting::Dark => {
            let scope = match arg(&args, "scope").to_ascii_lowercase().as_str() {
                "apps" | "app" => Scope::Apps,
                "system" | "windows" => Scope::System,
                _ => Scope::Both,
            };
            blocking(move || dark_mode(act, scope)).await
        }
        Setting::Brightness => {
            let target = match act {
                Act::Set => match percent(&value) {
                    Some(p) => Bright::To(p),
                    None => return ToolOutput::fail("brightness set needs value: a percent from 0 to 100."),
                },
                Act::Up => Bright::By(10),
                Act::Down => Bright::By(-10),
                _ => Bright::Get,
            };
            blocking(move || brightness(target)).await
        }
        Setting::Output | Setting::Input => {
            if act == Act::Set && value.is_empty() {
                return ToolOutput::fail("Say which device: value is its name (use list to see them).");
            }
            let output = setting == Setting::Output;
            blocking(move || audio_device(output, act, &value)).await
        }
    }
}

/// COM in the multithreaded apartment for this call (WinRT async waits and UI Automation).
///
/// The process-wide MTA is also kept alive for good: windows-rs caches WinRT activation
/// factories, and if the last MTA thread uninitialised, COM would unload the radio DLL under the
/// cached factory and the next call would crash (seen in a test run).
struct Mta(bool);

impl Mta {
    fn init() -> Self {
        static KEEP: once_cell::sync::OnceCell<bool> = once_cell::sync::OnceCell::new();
        KEEP.get_or_init(|| unsafe { CoIncrementMTAUsage() }.is_ok());
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Mta {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Wi-Fi and Bluetooth: Windows.Devices.Radios
// ---------------------------------------------------------------------------------------------

mod radios {
    use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};

    pub fn find(kind: RadioKind) -> windows::core::Result<Vec<Radio>> {
        let list = Radio::GetRadiosAsync()?.get()?;
        let mut out = vec![];
        for i in 0..list.Size()? {
            let r = list.GetAt(i)?;
            if r.Kind()? == kind {
                out.push(r);
            }
        }
        Ok(out)
    }

    pub fn any_on(rs: &[Radio]) -> bool {
        rs.iter().any(|r| r.State().map(|s| s == RadioState::On).unwrap_or(false))
    }

    /// Err(true) when Windows denied access (privacy setting or policy), Err(false) otherwise.
    pub fn set(rs: &[Radio], on: bool) -> Result<(), bool> {
        let access = Radio::RequestAccessAsync().and_then(|op| op.get()).unwrap_or(RadioAccessStatus::Unspecified);
        if access == RadioAccessStatus::DeniedByUser || access == RadioAccessStatus::DeniedBySystem {
            return Err(true);
        }
        let want = if on { RadioState::On } else { RadioState::Off };
        let mut denied = false;
        let mut failed = false;
        for r in rs {
            match r.SetStateAsync(want).and_then(|op| op.get()) {
                Ok(s) if s == RadioAccessStatus::Allowed => {}
                Ok(_) => denied = true,
                Err(e) => {
                    log::warn!("radio set: {e}");
                    failed = true;
                }
            }
        }
        if denied {
            Err(true)
        } else if failed {
            Err(false)
        } else {
            Ok(())
        }
    }

    /// Wait (up to `max`) for the radios to report the wanted state.
    pub fn settle(rs: &[Radio], on: bool, max: std::time::Duration) -> bool {
        let t0 = std::time::Instant::now();
        loop {
            if any_on(rs) == on {
                return true;
            }
            if t0.elapsed() >= max {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
    }
}

fn radio(setting: Setting, act: Act) -> ToolOutput {
    use windows::Devices::Radios::RadioKind;
    let wifi = setting == Setting::Wifi;
    let (kind, label, page) = if wifi { (RadioKind::WiFi, "Wi-Fi", &WIFI_PAGE) } else { (RadioKind::Bluetooth, "Bluetooth", &BLUETOOTH_PAGE) };
    let _com = Mta::init();
    let rs = match radios::find(kind) {
        Ok(r) => r,
        Err(e) => return ToolOutput::fail(format!("Windows did not list its radios: {e}")),
    };
    if rs.is_empty() {
        return ToolOutput::fail(format!(
            "This PC has no {label} radio Windows can switch: none was found, or its adapter is turned off in Device Manager."
        ));
    }
    let now = radios::any_on(&rs);
    let want = match act {
        Act::Get => return ToolOutput::done(format!("{label} is {}.", on_off(now)), String::new()),
        Act::On => true,
        Act::Off => false,
        _ => !now,
    };
    if want == now {
        return ToolOutput::done(format!("{label} was already {}.", on_off(now)), format!("{label} is {}", on_off(now)));
    }
    if wifi && !want {
        // Wi-Fi may be how Vellum reaches the model and the voice: switch it after the reply.
        let spawned = std::thread::Builder::new().name("vellum-wifi-off".into()).spawn(|| {
            std::thread::sleep(CUT_DELAY);
            let _com = Mta::init();
            match radios::find(RadioKind::WiFi) {
                Ok(rs) => match radios::set(&rs, false) {
                    Ok(()) => log::info!("wifi off: {}", if radios::settle(&rs, false, Duration::from_secs(3)) { "done" } else { "not confirmed" }),
                    Err(denied) => log::warn!("wifi off failed (denied: {denied})"),
                },
                Err(e) => log::warn!("wifi off: {e}"),
            }
        });
        return match spawned {
            Ok(_) => ToolOutput::done(
                format!("Wi-Fi switches off in about {} seconds, after this reply, because it may cut Vellum's own connection. Tell the user it is turning off.", CUT_DELAY.as_secs()),
                "Turning Wi-Fi off",
            ),
            Err(e) => ToolOutput::fail(format!("Could not schedule it: {e}")),
        };
    }
    match radios::set(&rs, want) {
        Ok(()) => {
            let settled = radios::settle(&rs, want, Duration::from_secs(4));
            let state = radios::any_on(&rs);
            if settled {
                ToolOutput::done(format!("{label} is {}.", on_off(state)), format!("{label} {}", on_off(state)))
            } else {
                ToolOutput::fail(format!("Windows accepted the change but {label} still reports {}.", on_off(state)))
            }
        }
        // Radio access denied (Settings > Privacy > Radios): use the Settings switch instead.
        Err(true) => switch_setting(page, if want { Act::On } else { Act::Off }),
        Err(false) => ToolOutput::fail(format!("Windows could not switch {label} {}.", on_off(want))),
    }
}

// ---------------------------------------------------------------------------------------------
// Settings page switches: night light, do not disturb, airplane mode (and radio fallbacks)
// ---------------------------------------------------------------------------------------------

pub(crate) struct Switch {
    pub page: &'static str,
    /// Fragments of the switch's automation id (the same in every Windows language).
    pub ids: &'static [&'static str],
    /// Its English name, used when no id fragment matches.
    pub names: &'static [&'static str],
    pub label: &'static str,
    /// Turning it on cuts the network (so it happens after the reply).
    pub cuts_network_on: bool,
}

const NIGHT_LIGHT: Switch = Switch {
    page: "display",
    ids: &["Display_BlueLight_AutomaticOnScheduleWithTime"],
    names: &["Night light"],
    label: "Night light",
    cuts_network_on: false,
};
const DND: Switch = Switch {
    page: "notifications",
    ids: &["QuietHours_MuteNotification_Enabled"],
    names: &["Do not disturb"],
    label: "Do not disturb",
    cuts_network_on: false,
};
const AIRPLANE: Switch = Switch {
    page: "network-airplanemode",
    ids: &["AirplaneMode", "Airplane_Mode", "FlightMode"],
    names: &["Airplane mode", "Aeroplane mode", "Flight mode"],
    label: "Airplane mode",
    cuts_network_on: true,
};
const WIFI_PAGE: Switch = Switch { page: "network-wifi", ids: &[], names: &["Wi-Fi", "WiFi"], label: "Wi-Fi", cuts_network_on: false };
const BLUETOOTH_PAGE: Switch = Switch { page: "bluetooth", ids: &[], names: &["Bluetooth"], label: "Bluetooth", cuts_network_on: false };

/// The open Settings window: SystemSettings.exe, usually hosted in an ApplicationFrameHost frame.
fn settings_window() -> Option<isize> {
    tools::top_windows().into_iter().find(|w| w.exe == "systemsettings" || (w.exe == "applicationframehost" && hosts(w.hwnd, "systemsettings"))).map(|w| w.hwnd)
}

unsafe extern "system" fn collect_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let v = &mut *(lparam.0 as *mut Vec<isize>);
    v.push(hwnd.0 as isize);
    BOOL(1)
}

/// Whether one of the window's direct children belongs to `exe` (a UWP app inside its frame).
pub(crate) fn hosts(hwnd: isize, exe: &str) -> bool {
    child_exes(hwnd).iter().any(|(_, e)| e == exe)
}

/// (pid, exe) of a window's child windows.
pub(crate) fn child_exes(hwnd: isize) -> Vec<(u32, String)> {
    use windows::Win32::UI::WindowsAndMessaging::EnumChildWindows;
    let mut kids: Vec<isize> = vec![];
    unsafe {
        let _ = EnumChildWindows(HWND(hwnd as *mut _), Some(collect_child), LPARAM(&mut kids as *mut Vec<isize> as isize));
    }
    let mut out: Vec<(u32, String)> = vec![];
    for k in kids.into_iter().take(64) {
        let pe = tools::exe_of(HWND(k as *mut _));
        if !out.contains(&pe) {
            out.push(pe);
        }
    }
    out
}

/// Pick the switch: an automation id fragment first, then an exact English name.
pub(crate) fn pick_switch(items: &[(String, String)], sw: &Switch) -> Option<usize> {
    let by_id = items.iter().position(|(id, _)| {
        let id = id.to_ascii_lowercase();
        sw.ids.iter().any(|f| id.contains(&f.to_ascii_lowercase()))
    });
    by_id.or_else(|| items.iter().position(|(_, name)| sw.names.iter().any(|n| name.trim().eq_ignore_ascii_case(n))))
}

/// Read a switch on a Settings page and, when `decide` (given its state) says so, set it.
/// Returns (before, after).
fn flip(sw: &Switch, decide: &dyn Fn(bool) -> Option<bool>) -> Result<(bool, bool), String> {
    use windows::Win32::UI::Accessibility::*;
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    let _com = Mta::init();
    let a: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.map_err(|e| format!("UI Automation is unavailable: {e}"))?;
    let was_open = settings_window().is_some();
    if !tools::shell_open(&format!("ms-settings:{}", sw.page)) {
        return Err("Windows could not open Settings.".into());
    }
    let close = |hwnd: Option<isize>| {
        if !was_open {
            if let Some(h) = hwnd.or_else(settings_window) {
                std::thread::sleep(Duration::from_millis(500));
                unsafe {
                    let _ = PostMessageW(HWND(h as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
    };
    let t0 = Instant::now();
    let found = loop {
        if let Some(h) = settings_window() {
            if let Some(el) = unsafe { find_switch(&a, h, sw) } {
                break Some((h, el));
            }
        }
        if t0.elapsed() > Duration::from_secs(10) {
            break None;
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    let Some((hwnd, el)) = found else {
        close(None);
        return Err(format!("Settings did not show a {} switch on this PC.", sw.label));
    };
    let read = |tp: &IUIAutomationTogglePattern| unsafe { tp.CurrentToggleState() }.map(|s| s == ToggleState_On);
    let result = (|| -> Result<(bool, bool), String> {
        let tp: IUIAutomationTogglePattern = unsafe { el.GetCurrentPatternAs(UIA_TogglePatternId) }.map_err(|e| format!("The {} switch cannot be switched: {e}", sw.label))?;
        let before = read(&tp).map_err(|e| e.to_string())?;
        let Some(w) = decide(before).filter(|w| *w != before) else { return Ok((before, before)) };
        unsafe { tp.Toggle() }.map_err(|e| format!("Settings refused: {e}"))?;
        let t1 = Instant::now();
        loop {
            let now = read(&tp).unwrap_or(before);
            if now == w || t1.elapsed() > Duration::from_secs(3) {
                return Ok((before, now));
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    })();
    close(Some(hwnd));
    result
}

unsafe fn find_switch(a: &windows::Win32::UI::Accessibility::IUIAutomation, hwnd: isize, sw: &Switch) -> Option<windows::Win32::UI::Accessibility::IUIAutomationElement> {
    use windows::Win32::UI::Accessibility::*;
    let root = a.ElementFromHandle(HWND(hwnd as *mut _)).ok()?;
    let cond = a.CreatePropertyCondition(UIA_IsTogglePatternAvailablePropertyId, &windows::core::VARIANT::from(true)).ok()?;
    let all = root.FindAll(TreeScope_Descendants, &cond).ok()?;
    let mut els = vec![];
    let mut items = vec![];
    for i in 0..all.Length().ok()?.min(400) {
        let Ok(el) = all.GetElement(i) else { continue };
        let id = el.CurrentAutomationId().map(|b| b.to_string()).unwrap_or_default();
        let name = el.CurrentName().map(|b| b.to_string()).unwrap_or_default();
        items.push((id, name));
        els.push(el);
    }
    pick_switch(&items, sw).map(|i| els[i].clone())
}

/// The state wanted, given the current one; None for a read.
fn wanted(act: Act, now: bool) -> Option<bool> {
    match act {
        Act::On => Some(true),
        Act::Off => Some(false),
        Act::Toggle => Some(!now),
        _ => None,
    }
}

fn switch_setting(sw: &'static Switch, act: Act) -> ToolOutput {
    let label = sw.label;
    if act == Act::Get {
        return match flip(sw, &|_| None) {
            Ok((now, _)) => ToolOutput::done(format!("{label} is {}.", on_off(now)), String::new()),
            Err(e) => ToolOutput::fail(e),
        };
    }
    if sw.cuts_network_on && act != Act::Off {
        // Airplane mode would cut the connection before the reply: read it now, switch it after.
        let now = match flip(sw, &|_| None) {
            Ok((now, _)) => now,
            Err(e) => return ToolOutput::fail(e),
        };
        if wanted(act, now) == Some(true) && !now {
            let spawned = std::thread::Builder::new().name("vellum-airplane".into()).spawn(move || {
                std::thread::sleep(CUT_DELAY);
                match flip(sw, &|_| Some(true)) {
                    Ok((_, after)) => log::info!("{label} -> {}", on_off(after)),
                    Err(e) => log::warn!("{label}: {e}"),
                }
            });
            return match spawned {
                Ok(_) => ToolOutput::done(
                    format!("{label} turns on in about {} seconds, after this reply, because it cuts the network Vellum answers over. Tell the user.", CUT_DELAY.as_secs()),
                    format!("Turning {} on", label.to_lowercase()),
                ),
                Err(e) => ToolOutput::fail(format!("Could not schedule it: {e}")),
            };
        }
    }
    match flip(sw, &|now| wanted(act, now)) {
        Ok((before, after)) => {
            let target = wanted(act, before);
            if Some(after) != target {
                ToolOutput::fail(format!("Switched it in Settings, but {label} still reads {}.", on_off(after)))
            } else if before == after {
                ToolOutput::done(format!("{label} was already {}.", on_off(after)), format!("{label} is {}", on_off(after)))
            } else {
                ToolOutput::done(format!("{label} is {} (switched in Settings).", on_off(after)), format!("{label} {}", on_off(after)))
            }
        }
        Err(e) => ToolOutput::fail(e),
    }
}

// ---------------------------------------------------------------------------------------------
// Dark mode
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Scope {
    Both,
    Apps,
    System,
}

const PERSONALIZE: PCWSTR = windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
const APPS_LIGHT: PCWSTR = windows::core::w!("AppsUseLightTheme");
const SYSTEM_LIGHT: PCWSTR = windows::core::w!("SystemUsesLightTheme");

fn read_dword(name: PCWSTR) -> Option<u32> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut v: u32 = 0;
    let mut size = 4u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, PERSONALIZE, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut size)) };
    r.is_ok().then_some(v)
}

fn write_dword(name: PCWSTR, v: u32) -> bool {
    use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD};
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, PERSONALIZE, name, REG_DWORD.0, Some(&v as *const u32 as *const _), 4) }.is_ok()
}

/// (apps dark, Windows dark). A missing value means light, Windows' default.
fn dark_state() -> (bool, bool) {
    (read_dword(APPS_LIGHT).unwrap_or(1) == 0, read_dword(SYSTEM_LIGHT).unwrap_or(1) == 0)
}

/// Tell open windows the colour mode changed, as Settings does, so they repaint now.
fn broadcast_theme() {
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};
    let topic = windows::core::w!("ImmersiveColorSet");
    unsafe {
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(topic.as_ptr() as isize), SMTO_ABORTIFHUNG, 1500, None);
    }
}

fn describe_dark((apps, sys): (bool, bool)) -> String {
    match (apps, sys) {
        (true, true) => "Dark mode is on for apps and Windows.".into(),
        (false, false) => "Light mode is on for apps and Windows (dark mode is off).".into(),
        (true, false) => "Apps are dark; Windows itself (taskbar, Start) is light.".into(),
        (false, true) => "Windows itself (taskbar, Start) is dark; apps are light.".into(),
    }
}

/// Write dark (true) or light for the scope and broadcast; returns the state read back.
fn set_dark(dark: bool, scope: Scope) -> Option<(bool, bool)> {
    let v = if dark { 0 } else { 1 };
    let mut ok = true;
    if scope != Scope::System {
        ok &= write_dword(APPS_LIGHT, v);
    }
    if scope != Scope::Apps {
        ok &= write_dword(SYSTEM_LIGHT, v);
    }
    broadcast_theme();
    ok.then(dark_state)
}

fn dark_mode(act: Act, scope: Scope) -> ToolOutput {
    let now = dark_state();
    let cur = match scope {
        Scope::Apps => now.0,
        Scope::System => now.1,
        Scope::Both => now.0 && now.1,
    };
    let want = match act {
        Act::Get => return ToolOutput::done(describe_dark(now), String::new()),
        Act::On => true,
        Act::Off => false,
        _ => !cur,
    };
    match set_dark(want, scope) {
        Some(after) => {
            let summary = if want { "Dark mode on" } else { "Light mode on" };
            ToolOutput::done(describe_dark(after), summary)
        }
        None => ToolOutput::fail("Windows would not save the colour mode."),
    }
}

// ---------------------------------------------------------------------------------------------
// Brightness: WMI for built-in panels, DDC/CI for external monitors
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Bright {
    Get,
    To(u32),
    By(i32),
}

fn powershell(script: &str, wait: Duration) -> Option<String> {
    use std::io::Read;
    let mut child = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let t0 = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t0.elapsed() < wait => std::thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                return None;
            }
        }
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    Some(out)
}

/// Numbers, one per line, from PowerShell output.
fn levels(out: &str) -> Vec<u32> {
    out.lines().filter_map(|l| l.trim().parse::<u32>().ok()).filter(|v| *v <= 100).collect()
}

/// Built-in panels whose brightness WMI exposes (laptops, tablets, all-in-ones). A desktop has
/// none; that answer is remembered for a while so each request doesn't pay for PowerShell.
fn panel(target: Bright) -> Vec<u32> {
    static NO_PANEL: parking_lot::Mutex<Option<Instant>> = parking_lot::Mutex::new(None);
    if NO_PANEL.lock().is_some_and(|t| t.elapsed() < Duration::from_secs(1800)) {
        return vec![];
    }
    const READ: &str = "(Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightness -ErrorAction Stop) | ForEach-Object { $_.CurrentBrightness }";
    let script = match target {
        Bright::Get => READ.to_string(),
        Bright::To(p) => format!(
            "$m = Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightnessMethods -ErrorAction Stop; foreach ($x in @($m)) {{ Invoke-CimMethod -InputObject $x -MethodName WmiSetBrightness -Arguments @{{ Timeout = [uint32]1; Brightness = [byte]{p} }} | Out-Null }}; Start-Sleep -Milliseconds 200; {READ}"
        ),
        Bright::By(d) => format!(
            "$c = @(Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightness -ErrorAction Stop)[0].CurrentBrightness; $v = [Math]::Max(0, [Math]::Min(100, $c + ({d}))); $m = Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightnessMethods -ErrorAction Stop; foreach ($x in @($m)) {{ Invoke-CimMethod -InputObject $x -MethodName WmiSetBrightness -Arguments @{{ Timeout = [uint32]1; Brightness = [byte]$v }} | Out-Null }}; Start-Sleep -Milliseconds 200; {READ}"
        ),
    };
    let got = powershell(&script, Duration::from_secs(8)).map(|o| levels(&o)).unwrap_or_default();
    if got.is_empty() {
        *NO_PANEL.lock() = Some(Instant::now());
    }
    got
}

mod ddc {
    use windows::Win32::Devices::Display::*;
    use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};

    /// Every physical monitor handle, released together on drop.
    pub struct Monitors {
        all: Vec<PHYSICAL_MONITOR>,
        /// (index into all, display number, description, min, current, max) for those that answer.
        pub ddc: Vec<(usize, usize, String, u32, u32, u32)>,
    }

    impl Drop for Monitors {
        fn drop(&mut self) {
            if !self.all.is_empty() {
                unsafe {
                    let _ = DestroyPhysicalMonitors(&self.all);
                }
            }
        }
    }

    unsafe extern "system" fn collect(h: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
        (*(lp.0 as *mut Vec<HMONITOR>)).push(h);
        BOOL(1)
    }

    pub fn open() -> Monitors {
        let mut out = Monitors { all: vec![], ddc: vec![] };
        let mut mons: Vec<HMONITOR> = vec![];
        unsafe {
            let _ = EnumDisplayMonitors(HDC::default(), None, Some(collect), LPARAM(&mut mons as *mut Vec<HMONITOR> as isize));
            for (n, m) in mons.iter().enumerate() {
                let mut count = 0u32;
                if GetNumberOfPhysicalMonitorsFromHMONITOR(*m, &mut count).is_err() || count == 0 {
                    continue;
                }
                let mut arr = vec![PHYSICAL_MONITOR::default(); count as usize];
                if GetPhysicalMonitorsFromHMONITOR(*m, &mut arr).is_err() {
                    continue;
                }
                for pm in arr {
                    let (mut lo, mut cur, mut hi) = (0u32, 0u32, 0u32);
                    let ok = GetMonitorBrightness(pm.hPhysicalMonitor, &mut lo, &mut cur, &mut hi) != 0;
                    // A packed struct: copy the field out before borrowing it.
                    let raw = pm.szPhysicalMonitorDescription;
                    let end = raw.iter().position(|c| *c == 0).unwrap_or(raw.len());
                    let desc = String::from_utf16_lossy(&raw[..end]).trim().to_string();
                    out.all.push(pm);
                    if ok && hi > lo {
                        out.ddc.push((out.all.len() - 1, n + 1, desc, lo, cur, hi));
                    }
                }
            }
        }
        out
    }

    pub fn set(m: &Monitors, i: usize, raw: u32) -> bool {
        unsafe { SetMonitorBrightness(m.all[i].hPhysicalMonitor, raw) != 0 }
    }

    pub fn get(m: &Monitors, i: usize) -> Option<(u32, u32, u32)> {
        let (mut lo, mut cur, mut hi) = (0u32, 0u32, 0u32);
        unsafe { (GetMonitorBrightness(m.all[i].hPhysicalMonitor, &mut lo, &mut cur, &mut hi) != 0).then_some((lo, cur, hi)) }
    }
}

/// Percent of a monitor's own range, and back.
fn to_percent(lo: u32, cur: u32, hi: u32) -> u32 {
    if hi <= lo {
        return 0;
    }
    ((cur.clamp(lo, hi) - lo) as f64 * 100.0 / (hi - lo) as f64).round() as u32
}

fn from_percent(lo: u32, hi: u32, p: u32) -> u32 {
    lo + ((hi.saturating_sub(lo)) as f64 * p.min(100) as f64 / 100.0).round() as u32
}

fn target_percent(t: Bright, now: u32) -> Option<u32> {
    match t {
        Bright::Get => None,
        Bright::To(p) => Some(p.min(100)),
        Bright::By(d) => Some((now as i32 + d).clamp(0, 100) as u32),
    }
}

fn monitor_name(desc: &str, n: usize) -> String {
    if desc.is_empty() || desc.to_ascii_lowercase().contains("generic") {
        format!("display {n}")
    } else {
        desc.to_string()
    }
}

fn brightness(target: Bright) -> ToolOutput {
    let mut parts: Vec<String> = vec![];
    let mut failed: Vec<String> = vec![];
    for (k, v) in panel(target).into_iter().enumerate() {
        parts.push(format!("{} {v}%", if k == 0 { "built-in display".to_string() } else { format!("built-in display {}", k + 1) }));
    }
    let mons = ddc::open();
    for &(i, n, ref desc, lo, cur, hi) in &mons.ddc {
        let name = monitor_name(desc, n);
        let now = to_percent(lo, cur, hi);
        let Some(want) = target_percent(target, now) else {
            parts.push(format!("{name} {now}%"));
            continue;
        };
        if !ddc::set(&mons, i, from_percent(lo, hi, want)) {
            failed.push(name);
            continue;
        }
        // Monitors apply DDC writes slowly; read back what it reports now.
        std::thread::sleep(Duration::from_millis(80));
        let after = ddc::get(&mons, i).map(|(lo, cur, hi)| to_percent(lo, cur, hi)).unwrap_or(want);
        parts.push(format!("{name} {after}%"));
    }
    if parts.is_empty() && failed.is_empty() {
        return ToolOutput::fail(
            "No display here lets Windows change its brightness: there is no built-in panel, and the monitors don't accept DDC/CI (it can be switched on in the monitor's own menu). Use the monitor's buttons.",
        );
    }
    let mut content = format!("Brightness: {}.", parts.join(", "));
    if !failed.is_empty() {
        content.push_str(&format!(" {} did not accept the change.", failed.join(", ")));
    }
    let summary = match (target, parts.first()) {
        (Bright::Get, _) => String::new(),
        (_, Some(p)) => format!("Brightness · {}", p.rsplit(' ').next().unwrap_or_default()),
        _ => String::new(),
    };
    if parts.is_empty() {
        ToolOutput::fail(content)
    } else {
        ToolOutput::done(content, summary)
    }
}

// ---------------------------------------------------------------------------------------------
// Default output / input device
// ---------------------------------------------------------------------------------------------

mod endpoints {
    use super::*;
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::*;

    pub struct Device {
        pub id: String,
        pub name: String,
    }

    fn id_of(d: &IMMDevice) -> windows::core::Result<String> {
        unsafe {
            let p = d.GetId()?;
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            Ok(s)
        }
    }

    /// Active devices for the direction, and the id of the current default (the "console" role,
    /// which is what Settings shows).
    pub fn list(output: bool) -> windows::core::Result<(Vec<Device>, Option<String>)> {
        let flow = if output { eRender } else { eCapture };
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let col = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
            let mut out = vec![];
            for i in 0..col.GetCount()? {
                let Ok(d) = col.Item(i) else { continue };
                let Ok(id) = id_of(&d) else { continue };
                let name = d
                    .OpenPropertyStore(STGM_READ)
                    .and_then(|st| st.GetValue(&PKEY_Device_FriendlyName))
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                out.push(Device { id, name: if name.is_empty() { "Unnamed device".into() } else { name } });
            }
            let def = en.GetDefaultAudioEndpoint(flow, eConsole).ok().and_then(|d| id_of(&d).ok());
            Ok((out, def))
        }
    }

    /// CPolicyConfigClient and IPolicyConfig (Windows 7 and later).
    const CLSID_POLICY_CONFIG: windows::core::GUID = windows::core::GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID_POLICY_CONFIG: windows::core::GUID = windows::core::GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    /// Vtable slot of IPolicyConfig::SetDefaultEndpoint: IUnknown's three, then GetMixFormat,
    /// GetDeviceFormat, ResetDeviceFormat, SetDeviceFormat, GetProcessingPeriod,
    /// SetProcessingPeriod, GetShareMode, SetShareMode, GetPropertyValue, SetPropertyValue.
    const SET_DEFAULT_ENDPOINT: usize = 13;

    /// Make `id` the default for every role (console, multimedia, communications), as the sound
    /// settings page does.
    pub fn set_default(id: &str) -> windows::core::Result<()> {
        unsafe {
            let unk: windows::core::IUnknown = CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL)?;
            let mut p: *mut core::ffi::c_void = std::ptr::null_mut();
            unk.query(&IID_POLICY_CONFIG, &mut p).ok()?;
            if p.is_null() {
                return Err(windows::core::Error::from(windows::Win32::Foundation::E_NOINTERFACE));
            }
            let vtbl = *(p as *const *const usize);
            type SetDefault = unsafe extern "system" fn(*mut core::ffi::c_void, PCWSTR, i32) -> windows::core::HRESULT;
            type Release = unsafe extern "system" fn(*mut core::ffi::c_void) -> u32;
            let set: SetDefault = std::mem::transmute(*vtbl.add(SET_DEFAULT_ENDPOINT));
            let release: Release = std::mem::transmute(*vtbl.add(2));
            let wid = HSTRING::from(id);
            let mut result = Ok(());
            for role in [eConsole, eMultimedia, eCommunications] {
                let hr = set(p, PCWSTR(wid.as_ptr()), role.0);
                if hr.is_err() {
                    result = Err(windows::core::Error::from(hr));
                }
            }
            release(p);
            result
        }
    }
}

fn audio_device(output: bool, act: Act, value: &str) -> ToolOutput {
    let _com = Mta::init();
    let what = if output { "output" } else { "input" };
    let (devices, def) = match endpoints::list(output) {
        Ok(x) => x,
        Err(e) => return ToolOutput::fail(format!("Could not read the audio devices: {e}")),
    };
    if devices.is_empty() {
        return ToolOutput::fail(format!("There is no active audio {what} device."));
    }
    let current = def.as_deref().and_then(|d| devices.iter().find(|x| x.id == d)).map(|x| x.name.clone()).unwrap_or_else(|| "none".into());
    match act {
        Act::Get => ToolOutput::done(format!("The default {what} device is {current}."), String::new()),
        Act::List => {
            let list: Vec<Value> = devices.iter().map(|d| json!({ "name": d.name, "default": Some(&d.id) == def.as_ref() })).collect();
            ToolOutput::done(Value::Array(list).to_string(), String::new())
        }
        _ => {
            let Some(i) = tools::best_match(&devices, |d| tools::match_score(value, &d.name)) else {
                let names: Vec<&str> = devices.iter().map(|d| d.name.as_str()).collect();
                return ToolOutput::fail(format!("No {what} device matches '{value}'. Devices: {}.", names.join("; ")));
            };
            let pick = &devices[i];
            if Some(&pick.id) == def.as_ref() {
                return ToolOutput::done(format!("{} was already the default {what} device.", pick.name), format!("{} already in use", pick.name));
            }
            if let Err(e) = endpoints::set_default(&pick.id) {
                return ToolOutput::fail(format!("Windows would not switch to {}: {e}", pick.name));
            }
            let now = endpoints::list(output).ok().and_then(|(_, d)| d);
            if now.as_deref() == Some(pick.id.as_str()) {
                ToolOutput::done(format!("The default {what} device is now {} (was {current}).", pick.name), format!("Switched to {}", pick.name))
            } else {
                ToolOutput::fail(format!("Asked Windows to switch to {}, but the default is still {current}.", pick.name))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_is_well_formed() {
        let s = schema();
        assert_eq!(s["function"]["name"], "windows_setting");
        let props = s["function"]["parameters"]["properties"].as_object().unwrap();
        for r in s["function"]["parameters"]["required"].as_array().unwrap() {
            assert!(props.contains_key(r.as_str().unwrap()));
        }
        for name in SETTINGS {
            assert!(parse_setting(name).is_some(), "{name} does not parse");
        }
    }

    #[test]
    fn settings_and_actions_parse_loosely() {
        assert_eq!(parse_setting("Wi-Fi"), Some(Setting::Wifi));
        assert_eq!(parse_setting("night light"), Some(Setting::NightLight));
        assert_eq!(parse_setting("DND"), Some(Setting::Dnd));
        assert_eq!(parse_setting("microphone"), Some(Setting::Input));
        assert_eq!(parse_setting("volume"), None);
        assert_eq!(parse_act("Enable"), Some(Act::On));
        assert_eq!(parse_act("dim"), Some(Act::Down));
        assert_eq!(parse_act("explode"), None);
        assert!(allowed(Setting::Brightness, Act::Set));
        assert!(!allowed(Setting::Brightness, Act::Toggle));
        assert!(!allowed(Setting::Wifi, Act::Set));
        assert!(allowed(Setting::Output, Act::List));
    }

    #[test]
    fn brightness_math() {
        assert_eq!(percent("40%"), Some(40));
        assert_eq!(percent(" 75 "), Some(75));
        assert_eq!(percent("140"), None);
        assert_eq!(percent("bright"), None);
        assert_eq!(to_percent(0, 50, 100), 50);
        assert_eq!(to_percent(10, 10, 110), 0);
        assert_eq!(from_percent(0, 255, 100), 255);
        assert_eq!(from_percent(10, 110, 50), 60);
        assert_eq!(target_percent(Bright::By(-10), 5), Some(0));
        assert_eq!(target_percent(Bright::By(10), 95), Some(100));
        assert_eq!(target_percent(Bright::Get, 40), None);
        assert_eq!(levels("60\r\n\r\nx\n101\n7"), vec![60, 7]);
        assert_eq!(monitor_name("Generic PnP Monitor", 2), "display 2");
        assert_eq!(monitor_name("DELL U2723QE", 1), "DELL U2723QE");
    }

    #[test]
    fn switches_are_found_by_id_then_name() {
        let items = vec![
            ("SystemSettings_Notifications_ShowAppNotifications_ToggleSwitch".to_string(), "Notifications".to_string()),
            ("SystemSettings_Notifications_QuietHours_MuteNotification_Enabled_ToggleSwitch".to_string(), "Nicht stören".to_string()),
        ];
        assert_eq!(pick_switch(&items, &DND), Some(1));
        let items = vec![("x".to_string(), "Download over metered connections".to_string()), ("y".to_string(), "Bluetooth".to_string())];
        assert_eq!(pick_switch(&items, &BLUETOOTH_PAGE), Some(1));
        assert_eq!(pick_switch(&items, &NIGHT_LIGHT), None);
    }

    #[test]
    fn dark_mode_reads_as_words() {
        assert_eq!(describe_dark((true, true)), "Dark mode is on for apps and Windows.");
        assert!(describe_dark((true, false)).starts_with("Apps are dark"));
    }

    /// Bad arguments are refused before anything on the PC is touched.
    #[tokio::test]
    async fn bad_args_are_refused() {
        assert!(run(&json!({})).await.content.contains("Unknown setting"));
        assert!(run(&json!({"setting":"wifi","action":"explode"})).await.content.contains("Unknown action"));
        assert!(run(&json!({"setting":"wifi","action":"set"})).await.content.contains("takes get, on, off or toggle"));
        assert!(run(&json!({"setting":"brightness","action":"set","value":"loud"})).await.content.contains("0 to 100"));
        assert!(run(&json!({"setting":"output_device","action":"set"})).await.content.contains("which device"));
        assert!(run(&json!("{\"setting\":\"volume\",\"action\":\"get\"}")).await.content.contains("Unknown setting"));
    }

    /// Live and read-only except dark mode, which is flipped and put straight back:
    /// `cargo test --lib winsettings::tests::live -- --ignored --nocapture --test-threads=1`
    #[tokio::test]
    #[ignore]
    async fn live_reads_and_dark_mode_round_trip() {
        let show = |n: &str, o: &ToolOutput| println!("{n:<26} ok={} summary={:?} content={}", o.ok, o.summary, o.content);
        for s in ["wifi", "bluetooth"] {
            show(s, &run(&json!({"setting": s, "action": "get"})).await);
        }
        show("brightness get", &run(&json!({"setting":"brightness","action":"get"})).await);
        show("output list", &run(&json!({"setting":"output_device","action":"list"})).await);
        show("output get", &run(&json!({"setting":"output_device","action":"get"})).await);
        show("input get", &run(&json!({"setting":"input_device","action":"get"})).await);
        let before = dark_state();
        show("dark get", &run(&json!({"setting":"dark_mode","action":"get"})).await);
        let flipped = run(&json!({"setting":"dark_mode","action":"toggle","scope":"apps"})).await;
        show("dark toggle apps", &flipped);
        let mid = dark_state();
        // Put it back exactly as it was.
        let restore = set_dark(before.0, Scope::Apps);
        println!("restored apps dark={} (before {:?}, mid {:?}, now {:?})", before.0, before, mid, dark_state());
        assert!(flipped.ok && mid.0 != before.0, "dark mode did not change");
        assert_eq!(restore, Some(before));
        show("night light get", &run(&json!({"setting":"night_light","action":"get"})).await);
        show("dnd get", &run(&json!({"setting":"do_not_disturb","action":"get"})).await);
    }
}
