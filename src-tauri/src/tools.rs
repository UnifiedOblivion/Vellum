//! Built-in Windows tools the voice assistant can call: launching apps, pages and settings,
//! finding files, media keys and volume, window control, clipboard, typing, weather and power.
//!
//! Every tool validates its arguments before it touches the system, so a malformed call from
//! the model comes back as a message it can correct instead of an action taken on a guess.

use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HANDLE, HWND, LPARAM, LUID, RECT};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct ToolOutput {
    /// What goes back to the model as the tool result (plain text or compact JSON).
    pub content: String,
    /// One short past-tense line for the UI, e.g. "Opened Spotify", "Volume 40%". Empty if nothing worth showing.
    pub summary: String,
    pub ok: bool,
}

impl ToolOutput {
    pub(crate) fn done(content: impl Into<String>, summary: impl Into<String>) -> Self {
        Self { content: content.into(), summary: summary.into(), ok: true }
    }
    pub(crate) fn fail(content: impl Into<String>) -> Self {
        Self { content: content.into(), summary: String::new(), ok: false }
    }
}

// ---------------------------------------------------------------------------------------------
// Schemas and dispatch
// ---------------------------------------------------------------------------------------------

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": description,
            "parameters": { "type": "object", "properties": properties, "required": required, "additionalProperties": false }
        }
    })
}

/// OpenAI tool definitions: [{"type":"function","function":{"name","description","parameters":{JSON Schema}}}]
pub fn schemas() -> Vec<Value> {
    vec![
        tool(
            "open_app",
            "Launch an installed Windows app by name, e.g. 'Spotify', 'Word', 'Calculator'. Use the name the user said.",
            json!({ "name": { "type": "string", "description": "App name as spoken." } }),
            &["name"],
        ),
        tool(
            "open_target",
            "Open a web page (http/https URL or bare domain), a file or folder path, or a known folder: downloads, documents, desktop, pictures, music, videos, home. Running a program, installer or script file needs confirmed=true, which you may set only after the user has said yes to the question this tool returns.",
            json!({
                "target": { "type": "string", "description": "URL, absolute path, or known folder word." },
                "confirmed": { "type": "boolean", "description": "True only after the user explicitly confirmed running this program." }
            }),
            &["target"],
        ),
        tool(
            "open_settings",
            "Open a Windows Settings page by its ms-settings name, e.g. 'bluetooth', 'display', 'sound', 'network-wifi', 'windowsupdate', 'defaultapps', 'nightlight'.",
            json!({ "page": { "type": "string", "description": "ms-settings page name, with or without the 'ms-settings:' prefix." } }),
            &["page"],
        ),
        tool(
            "find_files",
            "Search file and folder names in the user's Recent items, Desktop, Documents, Downloads, Pictures, Videos and Music. Returns up to 8 best matches, most recent first among equals, as [{name, path, modified}]. Open one with open_target.",
            json!({
                "query": { "type": "string", "description": "Words from the file or folder name." },
                "kind": { "type": "string", "enum": ["file", "folder"], "description": "Only files or only folders." }
            }),
            &["query"],
        ),
        tool(
            "media",
            "Control whatever is playing (music, video) with the media keys.",
            json!({ "action": { "type": "string", "enum": ["play_pause", "next", "previous", "stop"] } }),
            &["action"],
        ),
        tool(
            "volume",
            "Read or change the system output volume. up/down move 10 points. Returns the resulting level.",
            json!({
                "action": { "type": "string", "enum": ["set", "up", "down", "mute", "unmute", "get"] },
                "level": { "type": "integer", "minimum": 0, "maximum": 100, "description": "Target percent for 'set'." }
            }),
            &["action"],
        ),
        tool(
            "window",
            "Manage open windows. 'app' matches a program or window title (e.g. 'chrome', 'notepad'); leave it empty for the window the user is in. 'focus' switches to it (restoring it if minimized). 'next_monitor' moves it to the other screen. 'list' returns open windows. 'close' asks the app to close, so it keeps its own save prompts. A window for an app that open_app just started is waited for.",
            json!({
                "action": { "type": "string", "enum": ["focus", "minimize", "maximize", "restore", "close", "snap_left", "snap_right", "next_monitor", "list"] },
                "app": { "type": "string", "description": "Program or window title; empty for the current window." }
            }),
            &["action"],
        ),
        tool(
            "clipboard",
            "Read the clipboard text, or replace it with new text.",
            json!({
                "action": { "type": "string", "enum": ["read", "write"] },
                "text": { "type": "string", "description": "Text to put on the clipboard for 'write'." }
            }),
            &["action"],
        ),
        tool(
            "type_text",
            "Type text at the user's cursor in the app they are using. Only when the user asks you to write or insert something there.",
            json!({ "text": { "type": "string" } }),
            &["text"],
        ),
        tool(
            "weather",
            "Current weather and a 3-day forecast for a city, in the user's units (named in the result). If the user gave no place and none is known, ask which city.",
            json!({ "location": { "type": "string", "description": "City, optionally with region or country, e.g. 'Paris' or 'Portland, Oregon'." } }),
            &["location"],
        ),
        tool(
            "power",
            "Lock, sleep, sign out, restart or shut down the PC. Everything except lock needs confirmed=true, which you may set only after the user has said yes to the question this tool returns.",
            json!({
                "action": { "type": "string", "enum": ["lock", "sleep", "sign_out", "restart", "shutdown"] },
                "confirmed": { "type": "boolean", "description": "True only after the user explicitly confirmed." }
            }),
            &["action"],
        ),
    ]
}

/// Run one tool call. Never panics; unknown tool or bad args -> ok=false with a helpful content message.
pub async fn run(name: &str, args: &Value) -> ToolOutput {
    // Providers send arguments as a JSON string; accept that as well as a parsed object.
    let args = match args {
        Value::String(s) => serde_json::from_str::<Value>(s).unwrap_or(Value::Null),
        other => other.clone(),
    };
    let args = if args.is_object() { args } else { json!({}) };
    match name {
        "open_app" => open_app(&args).await,
        "open_target" => open_target(&args).await,
        "open_settings" => open_settings(&args).await,
        "find_files" => find_files(&args).await,
        "media" => media(&args).await,
        "volume" => volume(&args).await,
        "window" => window(&args).await,
        "clipboard" => clipboard(&args).await,
        "type_text" => type_text(&args).await,
        "weather" => weather(&args).await,
        "power" => power(&args).await,
        _ => ToolOutput::fail(format!("Unknown tool '{name}'. Available: {}.", tool_names().join(", "))),
    }
}

fn tool_names() -> Vec<String> {
    schemas().iter().filter_map(|s| s["function"]["name"].as_str().map(String::from)).collect()
}

/// Trimmed string argument; numbers and booleans are stringified so loose model output still works.
pub(crate) fn arg(args: &Value, key: &str) -> String {
    match &args[key] {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn missing(key: &str, tool: &str) -> ToolOutput {
    ToolOutput::fail(format!("Missing '{key}' for {tool}."))
}

pub(crate) async fn blocking<F: FnOnce() -> ToolOutput + Send + 'static>(f: F) -> ToolOutput {
    tokio::task::spawn_blocking(f).await.unwrap_or_else(|e| ToolOutput::fail(format!("Tool failed: {e}")))
}

/// COM for the current thread, released on drop only when this call initialised it.
pub(crate) struct ComGuard(bool);

impl ComGuard {
    pub(crate) fn apartment() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok())
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Fuzzy matching
// ---------------------------------------------------------------------------------------------

/// Lowercase words, with filler words that people say but app names rarely contain dropped.
fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty() && *t != "the" && *t != "app")
        .map(String::from)
        .collect()
}

/// How well `candidate` matches spoken `query`; 0 is no match, higher is better.
/// Tiers (thousands): exact 6, same letters ignoring spaces 5, starts with the query's words 4,
/// contains them as a run 3, partial-word prefix 2, some words shared 1. Whole words outrank
/// partial ones so "word" picks "Microsoft Word" over "WordPad". Within a tier, fewer extra words wins.
pub(crate) fn match_score(query: &str, candidate: &str) -> u32 {
    let q = words(query);
    let c = words(candidate);
    if q.is_empty() || c.is_empty() {
        return 0;
    }
    let extra = c.len().saturating_sub(q.len()).min(99) as u32;
    let close = 100 - extra;
    if q == c {
        return 6000;
    }
    if q.concat() == c.concat() {
        return 5000 + close;
    }
    if c.starts_with(&q) {
        return 4000 + close;
    }
    if c.windows(q.len()).any(|w| w == q.as_slice()) {
        return 3000 + close;
    }
    if c.join(" ").starts_with(&q.join(" ")) {
        return 2000 + close;
    }
    let hits = q.iter().filter(|t| c.iter().any(|w| w.starts_with(t.as_str()))).count();
    if hits == q.len() {
        return 2000 + close;
    }
    if hits > 0 && hits * 2 >= q.len() {
        return 1000 + ((hits * 100 / q.len()) as u32).saturating_sub(extra.min(49));
    }
    0
}

/// Letter-pair similarity (0..=1), for "did you mean" lists when nothing matched.
fn similarity(a: &str, b: &str) -> f32 {
    fn pairs(s: &str) -> Vec<(char, char)> {
        let cs: Vec<char> = words(s).concat().chars().collect();
        cs.windows(2).map(|w| (w[0], w[1])).collect()
    }
    let (pa, mut pb) = (pairs(a), pairs(b));
    if pa.is_empty() || pb.is_empty() {
        return 0.0;
    }
    let total = (pa.len() + pb.len()) as f32;
    let mut common = 0;
    for p in &pa {
        if let Some(i) = pb.iter().position(|x| x == p) {
            pb.swap_remove(i);
            common += 1;
        }
    }
    2.0 * common as f32 / total
}

/// Index of the highest non-zero score; ties keep the earlier item.
pub(crate) fn best_match<T>(items: &[T], score: impl Fn(&T) -> u32) -> Option<usize> {
    let mut best: Option<(usize, u32)> = None;
    for (i, it) in items.iter().enumerate() {
        let s = score(it);
        if s > 0 && best.is_none_or(|(_, b)| s > b) {
            best = Some((i, s));
        }
    }
    best.map(|(i, _)| i)
}

pub(crate) fn closest_names<'a>(query: &str, names: impl Iterator<Item = &'a str>, n: usize) -> Vec<String> {
    let mut scored: Vec<(f32, &str)> = names.map(|s| (similarity(query, s), s)).filter(|(s, _)| *s > 0.0).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<String> = Vec::new();
    for (_, s) in scored {
        if !out.iter().any(|o| o == s) {
            out.push(s.to_string());
        }
        if out.len() == n {
            break;
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// open_app
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct StartApp {
    name: String,
    id: String,
}

#[derive(Default)]
struct AppCache {
    apps: Vec<StartApp>,
    at: Option<Instant>,
    refreshing: bool,
}

static APPS: Lazy<Mutex<AppCache>> = Lazy::new(|| Mutex::new(AppCache::default()));
const APP_TTL: Duration = Duration::from_secs(600);

fn parse_start_apps(json_text: &str) -> Vec<StartApp> {
    let v: Value = serde_json::from_str(json_text.trim()).unwrap_or(Value::Null);
    // ConvertTo-Json emits a bare object, not an array, when there is exactly one entry.
    let items = match v {
        Value::Array(a) => a,
        o @ Value::Object(_) => vec![o],
        _ => Vec::new(),
    };
    items
        .iter()
        .filter_map(|it| {
            let name = it["Name"].as_str()?.trim();
            let id = it["AppID"].as_str()?.trim();
            (!name.is_empty() && !id.is_empty()).then(|| StartApp { name: name.to_string(), id: id.to_string() })
        })
        .collect()
}

fn load_start_apps() -> Vec<StartApp> {
    let out = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-StartApps | ConvertTo-Json -Compress",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    match out {
        Ok(o) => parse_start_apps(&String::from_utf8_lossy(&o.stdout)),
        Err(e) => {
            log::warn!("Get-StartApps failed: {e}");
            Vec::new()
        }
    }
}

/// Blocking refresh; keeps the old list when PowerShell returns nothing.
fn refresh_apps() -> Vec<StartApp> {
    let apps = load_start_apps();
    let mut c = APPS.lock();
    c.refreshing = false;
    if apps.is_empty() {
        log::warn!("Get-StartApps returned no apps");
        return c.apps.clone();
    }
    c.apps = apps.clone();
    c.at = Some(Instant::now());
    apps
}

/// Fire-and-forget warm-up called when the Ask hotkey goes down (e.g. build/refresh the app list cache).
pub fn warm() {
    let start = {
        let mut c = APPS.lock();
        let fresh = c.at.is_some_and(|t| t.elapsed() < APP_TTL);
        if fresh || c.refreshing {
            false
        } else {
            c.refreshing = true;
            true
        }
    };
    if start {
        let spawned = std::thread::Builder::new().name("vellum-apps".into()).spawn(|| {
            refresh_apps();
        });
        if spawned.is_err() {
            APPS.lock().refreshing = false;
        }
    }
}

/// The cached app list, loading it now if it has never loaded; a stale list is used while a
/// background refresh runs, since installed apps rarely change mid-conversation.
fn start_apps() -> Vec<StartApp> {
    let (apps, fresh) = {
        let c = APPS.lock();
        (c.apps.clone(), c.at.is_some_and(|t| t.elapsed() < APP_TTL))
    };
    if apps.is_empty() {
        return refresh_apps();
    }
    if !fresh {
        warm();
    }
    apps
}

/// What people say for an app, and the names Start lists it under (the first that is installed
/// wins). Only for names the plain matcher gets wrong or cannot reach: a short spoken name that
/// several apps contain ("chrome" is also in "Chrome Remote Desktop"), or one that shares no
/// word with the listed name ("files", "cmd", "vs code").
const SPOKEN: &[(&[&str], &[&str])] = &[
    (&["chrome", "google chrome"], &["Google Chrome"]),
    (&["edge", "microsoft edge"], &["Microsoft Edge"]),
    (&["firefox", "mozilla firefox"], &["Firefox", "Mozilla Firefox"]),
    (&["vs code", "vscode", "v s code", "visual studio code"], &["Visual Studio Code"]),
    (&["word", "ms word", "microsoft word"], &["Word", "Microsoft Word"]),
    (&["excel", "ms excel", "microsoft excel"], &["Excel", "Microsoft Excel"]),
    (&["powerpoint", "power point", "ppt"], &["PowerPoint", "Microsoft PowerPoint"]),
    (&["outlook", "mail", "email", "e mail"], &["Outlook", "Outlook (new)", "Outlook (classic)", "Mail"]),
    (&["teams", "microsoft teams", "ms teams"], &["Microsoft Teams", "Teams"]),
    (&["explorer", "file explorer", "files", "file manager", "windows explorer", "this pc", "my computer"], &["File Explorer"]),
    (&["terminal", "windows terminal"], &["Terminal", "Windows Terminal"]),
    (&["command prompt", "cmd", "command line"], &["Command Prompt"]),
    (&["powershell", "power shell"], &["Windows PowerShell", "PowerShell"]),
    (&["calc", "calculator"], &["Calculator"]),
    (&["snipping tool", "snip", "screenshot tool"], &["Snipping Tool"]),
    (&["store", "app store", "microsoft store", "windows store"], &["Microsoft Store"]),
    (&["photos", "photo viewer"], &["Photos", "Microsoft Photos"]),
    (&["paint", "ms paint"], &["Paint"]),
    (&["task manager"], &["Task Manager"]),
    (&["settings", "windows settings", "pc settings"], &["Settings"]),
    (&["control panel"], &["Control Panel"]),
    (&["notepad plus plus", "notepad++"], &["Notepad++"]),
    (&["clock", "alarms", "alarms and clock"], &["Clock", "Alarms & Clock"]),
    (&["media player", "windows media player"], &["Media Player", "Windows Media Player Legacy"]),
    (&["to do", "todo", "microsoft to do"], &["Microsoft To Do", "To Do"]),
    (&["sticky notes"], &["Sticky Notes"]),
    (&["onedrive", "one drive"], &["OneDrive"]),
    (&["vlc"], &["VLC media player"]),
    (&["zoom"], &["Zoom Workplace", "Zoom"]),
    (&["obs"], &["OBS Studio"]),
    (&["docker"], &["Docker Desktop"]),
    (&["acrobat", "adobe reader", "pdf reader"], &["Adobe Acrobat", "Acrobat Reader"]),
    (&["photoshop"], &["Adobe Photoshop"]),
];

/// The listed names a spoken app name stands for, if it is one of the known ones.
fn spoken_names(query: &str) -> &'static [&'static str] {
    let q = words(query).join(" ");
    SPOKEN.iter().find(|(said, _)| said.iter().any(|s| words(s).join(" ") == q)).map(|(_, names)| *names).unwrap_or(&[])
}

/// How well a Start entry answers what was said: the plain match, or (one point under an exact
/// one) the match of a known spoken name's listed names, earlier names first.
fn app_score(query: &str, name: &str) -> u32 {
    let own = match_score(query, name);
    let via = spoken_names(query).iter().enumerate().map(|(i, n)| match_score(n, name).saturating_sub(1 + i as u32)).max().unwrap_or(0);
    // A known spoken name only ever means its own apps, not whatever else contains the word.
    if via >= 3000 {
        via.max(if own == 6000 { own } else { 0 })
    } else {
        own.max(via)
    }
}

fn resolve_app(query: &str, apps: &[StartApp]) -> Result<StartApp, Vec<String>> {
    match best_match(apps, |a| app_score(query, &a.name)) {
        Some(i) => Ok(apps[i].clone()),
        None => Err(closest_names(query, apps.iter().map(|a| a.name.as_str()), 5)),
    }
}

/// Programs that ship with Windows but that Start does not always list, by what people call
/// them: started by their own name when no Start entry matched. A fixed list, never a name the
/// model made up.
const BUILT_IN: &[(&[&str], &str, &str)] = &[
    (&["task manager"], "taskmgr.exe", "Task Manager"),
    (&["file explorer", "explorer", "files", "file manager", "windows explorer", "this pc", "my computer"], "explorer.exe", "File Explorer"),
    (&["notepad"], "notepad.exe", "Notepad"),
    (&["paint", "ms paint"], "mspaint.exe", "Paint"),
    (&["calculator", "calc"], "calc.exe", "Calculator"),
    (&["command prompt", "cmd", "command line"], "cmd.exe", "Command Prompt"),
    (&["powershell", "power shell"], "powershell.exe", "PowerShell"),
    (&["control panel"], "control.exe", "Control Panel"),
    (&["snipping tool", "snip", "screenshot tool"], "snippingtool.exe", "Snipping Tool"),
    (&["settings", "windows settings", "pc settings"], "ms-settings:", "Settings"),
    (&["character map"], "charmap.exe", "Character Map"),
    (&["magnifier"], "magnify.exe", "Magnifier"),
    (&["on screen keyboard", "onscreen keyboard"], "osk.exe", "On-Screen Keyboard"),
];

fn built_in(query: &str) -> Option<(&'static str, &'static str)> {
    let q = words(query).join(" ");
    BUILT_IN.iter().find(|(said, _, _)| said.iter().any(|s| words(s).join(" ") == q)).map(|(_, cmd, label)| (*cmd, *label))
}

/// The app that open_app last started, so a `window` call right behind it waits for its window
/// instead of finding none.
static LAUNCHED: Mutex<Option<(String, Instant)>> = Mutex::new(None);
/// How long after a launch a missing window is still "on its way".
const LAUNCH_GRACE: Duration = Duration::from_secs(10);

/// After a launch: remember it, and make sure its window ends up in front. Windows sometimes
/// opens an app behind the others when the launch came from a background process; if the user
/// has not moved to another window meanwhile, the new window is brought forward. Runs for a few
/// seconds on a thread of its own and then ends.
fn launched(said: &str, label: &str) {
    *LAUNCHED.lock() = Some((label.to_string(), Instant::now()));
    let (said, label) = (said.to_string(), label.to_string());
    let before: Vec<isize> = top_windows().iter().map(|w| w.hwnd).collect();
    let was_front = unsafe { GetForegroundWindow() }.0 as isize;
    let _ = std::thread::Builder::new().name("vellum-launch".into()).spawn(move || {
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(150));
            let wins = top_windows();
            let new = wins.iter().find(|w| !before.contains(&w.hwnd) && (window_score(&said, w) > 0 || window_score(&label, w) > 0));
            let Some(w) = new else { continue };
            let front = unsafe { GetForegroundWindow() }.0 as isize;
            // Already in front, or the user went somewhere else: leave it.
            if front != w.hwnd && (front == was_front || front == 0) {
                std::thread::sleep(Duration::from_millis(120));
                let _ = focus_window(HWND(w.hwnd as *mut _));
            }
            return;
        }
    });
}

async fn open_app(args: &Value) -> ToolOutput {
    let name = arg(args, "name");
    if name.is_empty() {
        return missing("name", "open_app");
    }
    blocking(move || {
        let apps = start_apps();
        let found = if apps.is_empty() { Err(vec![]) } else { resolve_app(&name, &apps) };
        match found {
            Ok(app) => {
                unsafe {
                    let _ = AllowSetForegroundWindow(ASFW_ANY);
                }
                let r = std::process::Command::new("explorer.exe").arg(format!("shell:AppsFolder\\{}", app.id)).spawn();
                match r {
                    Ok(_) => {
                        launched(&name, &app.name);
                        ToolOutput::done(format!("Opened {}.", app.name), format!("Opened {}", app.name))
                    }
                    Err(e) => {
                        log::warn!("launch {} failed: {e}", app.id);
                        ToolOutput::fail(format!("Found {} but could not launch it: {e}", app.name))
                    }
                }
            }
            Err(close) => {
                // Not in Start: a program that ships with Windows, by its own name.
                if let Some((cmd, label)) = built_in(&name) {
                    if shell_open(cmd) {
                        launched(&name, label);
                        return ToolOutput::done(format!("Opened {label}."), format!("Opened {label}"));
                    }
                }
                // Or one that is running without a Start entry (a portable app): bring it forward.
                let wins = top_windows();
                if let Some(i) = best_match(&wins, |w| if window_score(&name, w) >= 3000 { window_score(&name, w) } else { 0 }) {
                    let label = label(&wins[i]);
                    return if focus_window(HWND(wins[i].hwnd as *mut _)) {
                        ToolOutput::done(format!("{label} was already open; it is in front now."), format!("Switched to {label}"))
                    } else {
                        ToolOutput::fail(format!("{label} is open but Windows did not let it come to the front; it may be flashing in the taskbar."))
                    };
                }
                if apps.is_empty() {
                    ToolOutput::fail("Could not read the installed app list.")
                } else if close.is_empty() {
                    ToolOutput::fail(format!("No installed app matches '{name}'."))
                } else {
                    ToolOutput::fail(format!("No installed app matches '{name}'. Closest: {}.", close.join(", ")))
                }
            }
        }
    })
    .await
}

// ---------------------------------------------------------------------------------------------
// open_target / open_settings
// ---------------------------------------------------------------------------------------------

/// ShellExecute "open" on this thread. Returns false when the shell reports failure.
pub(crate) fn shell_open(target: &str) -> bool {
    use windows::Win32::UI::Shell::ShellExecuteW;
    let _com = ComGuard::apartment();
    unsafe {
        // Let the launched app take the foreground even though Vellum is a background process.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let file = HSTRING::from(target);
        let r = ShellExecuteW(HWND::default(), windows::core::w!("open"), &file, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
        r.0 as isize > 32
    }
}

fn known_folder(word: &str) -> Option<(PathBuf, &'static str)> {
    let w = words(word);
    let w: Vec<&str> = w.iter().map(|s| s.as_str()).filter(|s| !matches!(*s, "my" | "folder" | "directory")).collect();
    let (dir, label) = match w.as_slice() {
        ["downloads"] | ["download"] => (dirs::download_dir(), "Downloads"),
        ["documents"] | ["document"] | ["docs"] => (dirs::document_dir(), "Documents"),
        ["desktop"] => (dirs::desktop_dir(), "Desktop"),
        ["pictures"] | ["photos"] | ["images"] => (dirs::picture_dir(), "Pictures"),
        ["music"] => (dirs::audio_dir(), "Music"),
        ["videos"] | ["video"] => (dirs::video_dir(), "Videos"),
        ["home"] | ["user"] | ["profile"] => (dirs::home_dir(), "your home folder"),
        _ => return None,
    };
    dir.map(|d| (d, label))
}

/// Expands `%VAR%` and a leading `~`.
fn expand_path(s: &str) -> PathBuf {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('%') {
            Some(j) if j > 0 => {
                let var = &after[..j];
                match std::env::var(var) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => {
                        out.push('%');
                        out.push_str(var);
                        out.push('%');
                    }
                }
                rest = &after[j + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    if let Some(tail) = out.strip_prefix('~') {
        if let Some(home) = dirs::home_dir() {
            return home.join(tail.trim_start_matches(['\\', '/']));
        }
    }
    PathBuf::from(out)
}

static BARE_DOMAIN: Lazy<regex::Regex> =
    Lazy::new(|| regex::Regex::new(r"(?i)^(www\.)?[a-z0-9-]+(\.[a-z0-9-]+)*\.[a-z]{2,}(/\S*)?$").expect("domain regex"));

enum Target {
    Url(String),
    Path(PathBuf, String),
}

fn classify_target(t: &str) -> Result<Target, String> {
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return match reqwest::Url::parse(t) {
            Ok(u) if !t.chars().any(char::is_whitespace) => Ok(Target::Url(u.to_string())),
            _ => Err(format!("'{t}' is not a valid web address.")),
        };
    }
    if lower.starts_with("ms-settings:") {
        return Err("Use open_settings for Settings pages.".into());
    }
    if let Some((dir, label)) = known_folder(t) {
        return Ok(Target::Path(dir, label.to_string()));
    }
    let p = expand_path(t);
    if p.is_absolute() && p.exists() {
        let label = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string());
        return Ok(Target::Path(p, label));
    }
    if BARE_DOMAIN.is_match(t) {
        return Ok(Target::Url(format!("https://{t}")));
    }
    if lower.contains("://") || lower.starts_with("javascript:") || lower.starts_with("file:") {
        return Err("Only http and https links can be opened.".into());
    }
    Err(format!("'{t}' is not a web address, an existing path, or a known folder (downloads, documents, desktop, pictures, music, videos, home)."))
}

/// The extension of a file Windows would execute when opened (checked by name only, no disk access).
fn runs_code_name(p: &std::path::Path) -> bool {
    const RUNS: &[&str] = &[
        "exe", "com", "scr", "pif", "msi", "msp", "msix", "msixbundle", "appx", "appxbundle", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "cpl", "reg", "jar", "lnk", "url", "application", "appref-ms",
    ];
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).is_some_and(|e| RUNS.contains(&e.as_str()))
}

/// A file Windows would execute when opened: programs, installers, scripts and shortcuts to them.
fn runs_code(p: &std::path::Path) -> bool {
    runs_code_name(p) && p.is_file()
}

/// A path on another computer, after `%VAR%` expansion and with either slash: `\\host\share`,
/// `//host/share`, `/\host`, `\\?\UNC\host`. Local device paths (`\\?\C:\…`, `\\.\…`) are not.
fn on_network(p: &std::path::Path) -> bool {
    let s = p.to_string_lossy().replace('/', "\\");
    let upper = s.to_ascii_uppercase();
    if upper.starts_with(r"\\?\UNC\") || upper.starts_with(r"\\.\UNC\") {
        return true;
    }
    if upper.starts_with(r"\\?\") || upper.starts_with(r"\\.\") {
        return false;
    }
    s.starts_with(r"\\")
}

async fn open_target(args: &Value) -> ToolOutput {
    let t = arg(args, "target");
    if t.is_empty() {
        return missing("target", "open_target");
    }
    // A network path is asked about before it is touched: even checking that it exists connects to
    // that machine and offers it this Windows sign-in. Checked after `%VAR%` expansion, and the
    // one question says so when the file is a program, since the same yes then runs it.
    let expanded = expand_path(&t);
    if on_network(&expanded) && !args["confirmed"].as_bool().unwrap_or(false) {
        let what = if runs_code_name(&expanded) { "a program on another computer. Should I run it?" } else { "on another computer. Should I open it?" };
        return ToolOutput::fail(format!("needs_confirmation: {t} is {what}"));
    }
    let target = match classify_target(&t) {
        Ok(x) => x,
        Err(e) => return ToolOutput::fail(e),
    };
    // Opening a program or script runs it: ask first, as for the other actions that change things.
    if let Target::Path(p, label) = &target {
        if runs_code(p) && !args["confirmed"].as_bool().unwrap_or(false) {
            return ToolOutput::fail(format!("needs_confirmation: {label} is a program. Should I run it?"));
        }
    }
    blocking(move || match target {
        Target::Url(u) => {
            let host = reqwest::Url::parse(&u).ok().and_then(|x| x.host_str().map(|h| h.trim_start_matches("www.").to_string())).unwrap_or(u.clone());
            if shell_open(&u) {
                ToolOutput::done(format!("Opened {u} in the default browser."), format!("Opened {host}"))
            } else {
                ToolOutput::fail(format!("Windows could not open {u}."))
            }
        }
        Target::Path(p, label) => {
            let s = p.display().to_string();
            if shell_open(&s) {
                ToolOutput::done(format!("Opened {s}."), format!("Opened {label}"))
            } else {
                ToolOutput::fail(format!("Windows could not open {s}."))
            }
        }
    })
    .await
}

/// Normalised ms-settings page name, or None when it contains anything but a-z, 0-9 and '-'.
pub(crate) fn settings_page(raw: &str) -> Option<String> {
    let s = raw.trim().to_ascii_lowercase();
    let s = s.strip_prefix("ms-settings:").unwrap_or(&s).trim().replace([' ', '_'], "-");
    let ok = !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    ok.then_some(s)
}

async fn open_settings(args: &Value) -> ToolOutput {
    let raw = arg(args, "page");
    if raw.is_empty() {
        return missing("page", "open_settings");
    }
    let Some(page) = settings_page(&raw) else {
        return ToolOutput::fail(format!("'{raw}' is not a Settings page name; use letters, digits and hyphens, e.g. 'bluetooth' or 'network-wifi'."));
    };
    blocking(move || {
        if shell_open(&format!("ms-settings:{page}")) {
            ToolOutput::done(format!("Opened Settings > {page}."), format!("Opened {page} settings"))
        } else {
            ToolOutput::fail(format!("Windows could not open ms-settings:{page}."))
        }
    })
    .await
}

// ---------------------------------------------------------------------------------------------
// find_files
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    File,
    Folder,
}

struct Hit {
    name: String,
    path: PathBuf,
    modified: SystemTime,
    score: u32,
}

const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const MAX_DEPTH: usize = 4;
const MAX_ENTRIES: usize = 30_000;
const SEARCH_BUDGET: Duration = Duration::from_millis(1500);

fn skip_dir(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    matches!(n.as_str(), "node_modules" | ".git" | "$recycle.bin" | "appdata")
}

/// The path a .lnk shortcut points at, read without resolving (resolution can search the disk).
fn lnk_target(path: &Path) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = link.cast().ok()?;
        pf.Load(&HSTRING::from(path.as_os_str()), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        (n > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n])))
    }
}

fn kind_ok(kind: Option<Kind>, is_dir: bool) -> bool {
    match kind {
        Some(Kind::File) => !is_dir,
        Some(Kind::Folder) => is_dir,
        None => true,
    }
}

fn search_files(query: &str, kind: Option<Kind>) -> Vec<Hit> {
    let t0 = Instant::now();
    let mut hits: Vec<Hit> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut entries = 0usize;

    // Recent items first: the shortcut's own name is the target's name, so only matching ones
    // need their target read, and the shortcut's time is when the user last opened it.
    if let Some(recent) = dirs::data_dir().map(|d| d.join("Microsoft\\Windows\\Recent")) {
        let _com = ComGuard::apartment();
        if let Ok(rd) = std::fs::read_dir(&recent) {
            for e in rd.flatten() {
                entries += 1;
                let fname = e.file_name().to_string_lossy().to_string();
                let Some(stem) = fname.strip_suffix(".lnk") else { continue };
                let score = match_score(query, stem);
                if score == 0 {
                    continue;
                }
                let Some(target) = lnk_target(&e.path()) else { continue };
                let Ok(meta) = std::fs::metadata(&target) else { continue };
                if !kind_ok(kind, meta.is_dir()) {
                    continue;
                }
                let modified = e.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                let key = target.to_string_lossy().to_lowercase();
                if seen.insert(key) {
                    let name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(stem.to_string());
                    hits.push(Hit { name, path: target, modified, score });
                }
                if t0.elapsed() > SEARCH_BUDGET / 3 {
                    break;
                }
            }
        }
    }

    // Breadth-first across all roots so one deep folder cannot use up the whole budget.
    let roots = [dirs::desktop_dir(), dirs::document_dir(), dirs::download_dir(), dirs::picture_dir(), dirs::video_dir(), dirs::audio_dir()];
    let mut queue: std::collections::VecDeque<(PathBuf, usize)> = roots.into_iter().flatten().map(|r| (r, 0)).collect();
    'walk: while let Some((dir, depth)) = queue.pop_front() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            entries += 1;
            if entries >= MAX_ENTRIES || t0.elapsed() >= SEARCH_BUDGET {
                break 'walk;
            }
            let Ok(meta) = e.metadata() else { continue };
            let attrs = meta.file_attributes();
            if attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let is_dir = meta.is_dir();
            if is_dir && (skip_dir(&name) || attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0) {
                continue;
            }
            if is_dir && depth + 1 < MAX_DEPTH {
                queue.push_back((e.path(), depth + 1));
            }
            if !kind_ok(kind, is_dir) {
                continue;
            }
            let score = match_score(query, &name);
            if score == 0 {
                continue;
            }
            let path = e.path();
            if seen.insert(path.to_string_lossy().to_lowercase()) {
                hits.push(Hit { name, path, modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), score });
            }
        }
    }
    rank_hits(&mut hits);
    hits.truncate(8);
    hits
}

/// Match tier first (thousands of `match_score`), then the most recently modified.
fn rank_hits(hits: &mut [Hit]) {
    hits.sort_by(|a, b| (b.score / 1000).cmp(&(a.score / 1000)).then(b.modified.cmp(&a.modified)).then(b.score.cmp(&a.score)));
}

async fn find_files(args: &Value) -> ToolOutput {
    let query = arg(args, "query");
    if query.is_empty() {
        return missing("query", "find_files");
    }
    let kind = match arg(args, "kind").to_ascii_lowercase().as_str() {
        "" => None,
        "file" | "files" => Some(Kind::File),
        "folder" | "folders" | "directory" => Some(Kind::Folder),
        other => return ToolOutput::fail(format!("Unknown kind '{other}'; use 'file' or 'folder'.")),
    };
    blocking(move || {
        let hits = search_files(&query, kind);
        if hits.is_empty() {
            return ToolOutput::done(
                format!("No files or folders named like '{query}' in Recent items, Desktop, Documents, Downloads, Pictures, Videos or Music."),
                "No files found",
            );
        }
        let list: Vec<Value> = hits
            .iter()
            .map(|h| {
                let modified = chrono::DateTime::<chrono::Local>::from(h.modified).format("%Y-%m-%d %H:%M").to_string();
                json!({ "name": h.name, "path": h.path.display().to_string(), "modified": modified })
            })
            .collect();
        let n = list.len();
        ToolOutput::done(Value::Array(list).to_string(), format!("Found {n} {}", if n == 1 { "match" } else { "matches" }))
    })
    .await
}

// ---------------------------------------------------------------------------------------------
// media
// ---------------------------------------------------------------------------------------------

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = KEYEVENTF_EXTENDEDKEY;
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

async fn media(args: &Value) -> ToolOutput {
    let action = arg(args, "action").to_ascii_lowercase();
    let (vk, summary) = match action.as_str() {
        "play_pause" | "play" | "pause" | "toggle" => (VK_MEDIA_PLAY_PAUSE, "Toggled playback"),
        "next" | "skip" => (VK_MEDIA_NEXT_TRACK, "Skipped to the next track"),
        "previous" | "prev" | "back" => (VK_MEDIA_PREV_TRACK, "Went to the previous track"),
        "stop" => (VK_MEDIA_STOP, "Stopped playback"),
        "" => return missing("action", "media"),
        other => return ToolOutput::fail(format!("Unknown media action '{other}'; use play_pause, next, previous or stop.")),
    };
    if !crate::sandbox::keys() {
        return ToolOutput::fail(crate::sandbox::NO_INPUT);
    }
    let sent = unsafe { SendInput(&[key(vk, false), key(vk, true)], std::mem::size_of::<INPUT>() as i32) };
    if sent == 2 {
        ToolOutput::done(format!("{summary}."), summary)
    } else {
        ToolOutput::fail("Windows blocked the media key.")
    }
}

// ---------------------------------------------------------------------------------------------
// Audio: endpoint volume and ducking, on one COM thread
// ---------------------------------------------------------------------------------------------

mod audio {
    use super::*;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::*;

    type Job = Box<dyn FnOnce(&mut Vec<Ducked>) + Send>;

    pub(super) struct Ducked {
        id: String,
        vol: ISimpleAudioVolume,
        before: f32,
        set: f32,
    }

    /// Audio COM objects and the ducked-session list live on one thread, so `duck` can be
    /// called from anywhere and on/off requests apply in the order they were made.
    static WORKER: Lazy<Option<std::sync::mpsc::Sender<Job>>> = Lazy::new(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let spawned = std::thread::Builder::new().name("vellum-audio-tools".into()).spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut ducked: Vec<Ducked> = Vec::new();
            for job in rx {
                job(&mut ducked);
            }
        });
        match spawned {
            Ok(_) => Some(tx),
            Err(e) => {
                log::warn!("audio tools thread: {e}");
                None
            }
        }
    });

    fn post(job: Job) -> bool {
        WORKER.as_ref().is_some_and(|tx| tx.send(job).is_ok())
    }

    /// Run `f` on the audio thread and wait for its result.
    pub(super) fn call<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let (tx, rx) = std::sync::mpsc::channel();
        if !post(Box::new(move |_| {
            let _ = tx.send(f());
        })) {
            return None;
        }
        rx.recv_timeout(Duration::from_secs(5)).ok()
    }

    fn endpoint() -> windows::core::Result<IAudioEndpointVolume> {
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
            dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
        }
    }

    pub(super) enum VolOp {
        Get,
        Set(u32),
        Step(i32),
        Mute(bool),
    }

    /// Applies `op` to the default output device; returns (level percent, muted).
    pub(super) fn apply(op: VolOp) -> windows::core::Result<(u32, bool)> {
        let ep = endpoint()?;
        unsafe {
            let now = (ep.GetMasterVolumeLevelScalar()? * 100.0).round() as i32;
            let target = match op {
                VolOp::Get | VolOp::Mute(_) => None,
                VolOp::Set(v) => Some(v as i32),
                VolOp::Step(d) => Some(now + d),
            };
            if let Some(t) = target {
                let t = t.clamp(0, 100);
                ep.SetMasterVolumeLevelScalar(t as f32 / 100.0, std::ptr::null())?;
                // Turning the volume up should be heard, as the hardware keys do.
                if t > 0 && !matches!(op, VolOp::Step(d) if d < 0) {
                    ep.SetMute(false, std::ptr::null())?;
                }
            }
            if let VolOp::Mute(m) = op {
                ep.SetMute(m, std::ptr::null())?;
            }
            let level = (ep.GetMasterVolumeLevelScalar()? * 100.0).round() as u32;
            let muted = ep.GetMute()?.as_bool();
            Ok((level, muted))
        }
    }

    struct Session {
        id: String,
        pid: u32,
        active: bool,
        vol: ISimpleAudioVolume,
    }

    /// Every audio session on every active output device.
    fn sessions() -> Vec<Session> {
        let mut out = Vec::new();
        let r: windows::core::Result<()> = (|| unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let devs = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for i in 0..devs.GetCount()? {
                let Ok(dev) = devs.Item(i) else { continue };
                let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
                let Ok(list) = mgr.GetSessionEnumerator() else { continue };
                for j in 0..list.GetCount().unwrap_or(0) {
                    let Ok(ctl) = list.GetSession(j) else { continue };
                    let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else { continue };
                    let Ok(vol) = ctl.cast::<ISimpleAudioVolume>() else { continue };
                    let active = ctl.GetState().map(|s| s == AudioSessionStateActive).unwrap_or(false);
                    let pid = ctl2.GetProcessId().unwrap_or(0);
                    let id = match ctl2.GetSessionInstanceIdentifier() {
                        Ok(p) => {
                            let s = p.to_string().unwrap_or_default();
                            CoTaskMemFree(Some(p.0 as *const _));
                            s
                        }
                        Err(_) => continue,
                    };
                    out.push(Session { id, pid, active, vol });
                }
            }
            Ok(())
        })();
        if let Err(e) = r {
            log::warn!("audio sessions: {e}");
        }
        out
    }

    /// Fraction of its own volume a ducked session keeps.
    const DUCK_TO: f32 = 0.25;

    pub(super) fn duck_on(ducked: &mut Vec<Ducked>) {
        let own = own_process_tree();
        for s in sessions() {
            if !s.active || own.contains(&s.pid) || ducked.iter().any(|d| d.id == s.id) {
                continue;
            }
            unsafe {
                let Ok(before) = s.vol.GetMasterVolume() else { continue };
                let set = before * DUCK_TO;
                if s.vol.SetMasterVolume(set, std::ptr::null()).is_ok() {
                    ducked.push(Ducked { id: s.id, vol: s.vol, before, set });
                }
            }
        }
    }

    pub(super) fn duck_off(ducked: &mut Vec<Ducked>) {
        for d in ducked.drain(..) {
            unsafe {
                // Leave a session alone if the user changed its volume while ducked.
                match d.vol.GetMasterVolume() {
                    Ok(now) if (now - d.set).abs() < 0.02 => {
                        if let Err(e) = d.vol.SetMasterVolume(d.before, std::ptr::null()) {
                            log::warn!("unduck {}: {e}", d.id);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    pub(super) fn duck(on: bool) {
        let posted = post(Box::new(move |ducked| if on { duck_on(ducked) } else { duck_off(ducked) }));
        if !posted {
            log::warn!("duck({on}): audio thread unavailable");
        }
    }
}

/// Vellum and every process it started (WebView2 plays page audio from a child process).
fn own_process_tree() -> HashSet<u32> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let me = std::process::id();
    let mut set = HashSet::from([me]);
    let mut pairs: Vec<(u32, u32)> = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return set };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                pairs.push((e.th32ProcessID, e.th32ParentProcessID));
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    loop {
        let before = set.len();
        for (pid, parent) in &pairs {
            if *pid != 0 && set.contains(parent) {
                set.insert(*pid);
            }
        }
        if set.len() == before {
            break;
        }
    }
    set
}

/// Lower every OTHER process's active audio session to ~25% of its current volume while the assistant speaks (on=true), restore the exact previous volumes (on=false). Idempotent; never touches Vellum's own sessions; safe to call from any thread.
pub fn duck(on: bool) {
    audio::duck(on);
}

async fn volume(args: &Value) -> ToolOutput {
    use audio::VolOp;
    let action = arg(args, "action").to_ascii_lowercase();
    let op = match action.as_str() {
        "get" => VolOp::Get,
        "up" => VolOp::Step(10),
        "down" => VolOp::Step(-10),
        "mute" => VolOp::Mute(true),
        "unmute" => VolOp::Mute(false),
        "set" => {
            let level = args["level"].as_f64().or_else(|| arg(args, "level").trim_end_matches('%').parse::<f64>().ok());
            match level {
                Some(l) if (0.0..=100.0).contains(&l) => VolOp::Set(l.round() as u32),
                Some(l) => return ToolOutput::fail(format!("Volume level {l} is out of range; use 0 to 100.")),
                None => return missing("level", "volume set"),
            }
        }
        "" => return missing("action", "volume"),
        other => return ToolOutput::fail(format!("Unknown volume action '{other}'; use set, up, down, mute, unmute or get.")),
    };
    let is_get = matches!(op, VolOp::Get);
    blocking(move || match audio::call(move || audio::apply(op).map_err(|e| e.to_string())) {
        Some(Ok((level, muted))) => {
            let content = json!({ "level": level, "muted": muted }).to_string();
            let summary = if is_get {
                String::new()
            } else if muted {
                format!("Muted (volume {level}%)")
            } else {
                format!("Volume {level}%")
            };
            ToolOutput::done(content, summary)
        }
        Some(Err(e)) => ToolOutput::fail(format!("Could not reach the audio device: {e}")),
        None => ToolOutput::fail("The audio device did not respond."),
    })
    .await
}

// ---------------------------------------------------------------------------------------------
// window
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub(crate) struct Win {
    pub(crate) hwnd: isize,
    /// exe stem, lowercase, e.g. "chrome"
    pub(crate) exe: String,
    pub(crate) title: String,
}

/// Names people say for programs whose exe name differs; the first is the display label.
const EXE_ALIASES: &[(&str, &[&str])] = &[
    ("msedge", &["Edge", "Microsoft Edge"]),
    ("chrome", &["Chrome", "Google Chrome"]),
    ("firefox", &["Firefox", "Mozilla Firefox"]),
    ("code", &["VS Code", "Visual Studio Code", "VSCode"]),
    ("devenv", &["Visual Studio"]),
    ("winword", &["Word", "Microsoft Word"]),
    ("excel", &["Excel", "Microsoft Excel"]),
    ("powerpnt", &["PowerPoint", "Microsoft PowerPoint"]),
    ("onenote", &["OneNote"]),
    ("outlook", &["Outlook", "Mail", "Email"]),
    ("olk", &["Outlook", "Mail", "Email"]),
    ("hxoutlook", &["Mail", "Email"]),
    ("ms-teams", &["Teams", "Microsoft Teams"]),
    ("teams", &["Teams", "Microsoft Teams"]),
    ("windowsterminal", &["Terminal", "Windows Terminal"]),
    ("cmd", &["Command Prompt", "cmd"]),
    ("powershell", &["PowerShell", "Windows PowerShell"]),
    ("pwsh", &["PowerShell"]),
    ("explorer", &["File Explorer", "Files", "Explorer"]),
    ("taskmgr", &["Task Manager"]),
    ("mspaint", &["Paint"]),
    ("calculatorapp", &["Calculator"]),
    ("systemsettings", &["Settings", "Windows Settings"]),
    ("snippingtool", &["Snipping Tool"]),
    ("photos", &["Photos"]),
    ("notepad++", &["Notepad++", "Notepad plus plus"]),
    ("acrobat", &["Acrobat", "Adobe Acrobat", "Adobe Reader"]),
    ("acrord32", &["Adobe Reader", "Acrobat"]),
    ("vlc", &["VLC", "VLC media player"]),
    ("steamwebhelper", &["Steam"]),
];

fn aliases(exe: &str) -> &'static [&'static str] {
    EXE_ALIASES.iter().find(|(e, _)| *e == exe).map(|(_, a)| *a).unwrap_or(&[])
}

pub(crate) fn window_score(query: &str, w: &Win) -> u32 {
    let own = match_score(query, &w.exe).max(match_score(query, &w.title));
    aliases(&w.exe).iter().map(|a| match_score(query, a)).fold(own, u32::max)
}

pub(crate) fn exe_of(hwnd: HWND) -> (u32, String) {
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return (0, String::new());
        }
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return (pid, String::new()) };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return (pid, String::new());
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let file = path.rsplit('\\').next().unwrap_or_default().to_ascii_lowercase();
        (pid, file.trim_end_matches(".exe").to_string())
    }
}

unsafe extern "system" fn collect_hwnd(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let v = &mut *(lparam.0 as *mut Vec<isize>);
    v.push(hwnd.0 as isize);
    BOOL(1)
}

fn is_vellum_title(t: &str) -> bool {
    t == "Vellum" || t == "Vellum overlay"
}

/// Visible, uncloaked, unowned app windows in Z order (front first), Vellum's own skipped.
pub(crate) fn top_windows() -> Vec<Win> {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    let mut raw: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect_hwnd), LPARAM(&mut raw as *mut Vec<isize> as isize));
    }
    let me = std::process::id();
    let mut out = Vec::new();
    for h in raw {
        let hwnd = HWND(h as *mut _);
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                continue;
            }
            if GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.0.is_null()) {
                continue;
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TOOLWINDOW.0 != 0 {
                continue;
            }
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4).is_ok() && cloaked != 0 {
                continue;
            }
            let n = GetWindowTextLengthW(hwnd);
            if n <= 0 {
                continue;
            }
            let mut buf = vec![0u16; n as usize + 1];
            let got = GetWindowTextW(hwnd, &mut buf);
            let title = String::from_utf16_lossy(&buf[..got.max(0) as usize]);
            if title.is_empty() || is_vellum_title(&title) || title == "Program Manager" {
                continue;
            }
            let (pid, exe) = exe_of(hwnd);
            if pid == me {
                continue;
            }
            out.push(Win { hwnd: h, exe, title });
        }
    }
    out
}

/// Bring a window to the front from a background process. Windows only lets the foreground
/// thread (or the last process to send input) change the foreground, so borrow the current
/// foreground thread's input state for the call.
pub(crate) fn focus_window(hwnd: HWND) -> bool {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        if in_front(hwnd) {
            return true;
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let fg_thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let me = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != me && AttachThreadInput(me, fg_thread, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(me, fg_thread, false);
        }
        if !in_front(hwnd) {
            // A no-op mouse move makes Vellum the last process to send input, which also grants
            // foreground rights.
            let nudge = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE, time: 0, dwExtraInfo: 0 } } };
            SendInput(&[nudge], std::mem::size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(hwnd);
        }
        if !in_front(hwnd) {
            // What Alt+Tab itself calls: it switches where SetForegroundWindow only flashes the
            // taskbar button.
            SwitchToThisWindow(hwnd, true);
        }
        // The switch lands a moment after the call returns (and a window being restored from the
        // taskbar takes its animation's time): look for up to a fifth of a second.
        for _ in 0..10 {
            if in_front(hwnd) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        in_front(hwnd)
    }
}

/// Whether a window is the one in front: itself, or a dialog it owns (Save As over the app).
fn in_front(hwnd: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        !fg.0.is_null() && (fg == hwnd || GetAncestor(fg, GA_ROOTOWNER) == hwnd)
    }
}

/// A display: its whole rectangle and the part not taken by the taskbar, physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Monitor {
    pub rect: (i32, i32, i32, i32),
    pub work: (i32, i32, i32, i32),
}

unsafe extern "system" fn collect_monitor(m: windows::Win32::Graphics::Gdi::HMONITOR, _: windows::Win32::Graphics::Gdi::HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO};
    let v = &mut *(data.0 as *mut Vec<Monitor>);
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if GetMonitorInfoW(m, &mut info).as_bool() {
        let (r, w) = (info.rcMonitor, info.rcWork);
        v.push(Monitor { rect: (r.left, r.top, r.right - r.left, r.bottom - r.top), work: (w.left, w.top, w.right - w.left, w.bottom - w.top) });
    }
    BOOL(1)
}

/// Every display, left to right then top to bottom.
pub(crate) fn monitors() -> Vec<Monitor> {
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC};
    let mut out: Vec<Monitor> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(HDC::default(), None, Some(collect_monitor), LPARAM(&mut out as *mut Vec<Monitor> as isize));
    }
    out.sort_by_key(|m| (m.rect.0, m.rect.1));
    out
}

/// Where a window goes on another display: the same place and share of the work area it had on
/// the one it leaves, kept wholly inside the new one. Displays differ in size and scaling, so the
/// window keeps its proportions rather than its pixels.
pub(crate) fn remap(win: (i32, i32, i32, i32), from: (i32, i32, i32, i32), to: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let fx = to.2 as f64 / from.2.max(1) as f64;
    let fy = to.3 as f64 / from.3.max(1) as f64;
    let w = ((win.2 as f64 * fx).round() as i32).clamp(200.min(to.2), to.2);
    let h = ((win.3 as f64 * fy).round() as i32).clamp(120.min(to.3), to.3);
    let x = to.0 + ((win.0 - from.0) as f64 * fx).round() as i32;
    let y = to.1 + ((win.1 - from.1) as f64 * fy).round() as i32;
    (x.clamp(to.0, to.0 + to.2 - w), y.clamp(to.1, to.1 + to.3 - h), w, h)
}

/// Move a window to the next display (the first again after the last), keeping it maximized if
/// it was. Err(true) when the PC has only one display.
fn next_monitor(hwnd: HWND) -> Result<(), bool> {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    let all = monitors();
    if all.len() < 2 {
        return Err(true);
    }
    unsafe {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            return Err(false);
        }
        let here = (mi.rcMonitor.left, mi.rcMonitor.top);
        let at = all.iter().position(|m| (m.rect.0, m.rect.1) == here).unwrap_or(0);
        let (from, to) = (all[at].work, all[(at + 1) % all.len()].work);
        let maximized = IsZoomed(hwnd).as_bool();
        if maximized || IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() {
            return Err(false);
        }
        let (x, y, w, h) = remap((r.left, r.top, r.right - r.left, r.bottom - r.top), from, to);
        if SetWindowPos(hwnd, HWND::default(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE).is_err() {
            return Err(false);
        }
        if maximized {
            let _ = ShowWindow(hwnd, SW_MAXIMIZE);
        }
    }
    Ok(())
}

/// Fill the left or right half of the window's monitor work area, compensating for the
/// invisible resize borders Windows 10/11 add around normal windows.
fn snap(hwnd: HWND, left: bool) -> bool {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    unsafe {
        if IsZoomed(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return false;
        }
        let wa = mi.rcWork;
        let (mut bl, mut bt, mut br, mut bb) = (0, 0, 0, 0);
        let mut wr = RECT::default();
        let mut fr = RECT::default();
        if GetWindowRect(hwnd, &mut wr).is_ok()
            && DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut fr as *mut RECT as *mut _, std::mem::size_of::<RECT>() as u32).is_ok()
        {
            bl = (fr.left - wr.left).max(0);
            bt = (fr.top - wr.top).max(0);
            br = (wr.right - fr.right).max(0);
            bb = (wr.bottom - fr.bottom).max(0);
        }
        let half = (wa.right - wa.left) / 2;
        let x = if left { wa.left } else { wa.right - half };
        SetWindowPos(hwnd, HWND::default(), x - bl, wa.top - bt, half + bl + br, wa.bottom - wa.top + bt + bb, SWP_NOZORDER | SWP_NOACTIVATE).is_ok()
    }
}

pub(crate) fn label(w: &Win) -> String {
    if let Some(a) = aliases(&w.exe).first() {
        return a.to_string();
    }
    if w.exe == "applicationframehost" || w.exe.is_empty() {
        // UWP apps all run in ApplicationFrameHost; their title is the useful name.
        return w.title.clone();
    }
    let mut c = w.exe.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Whether a window call that found nothing should wait: the app it names was started by
/// open_app a moment ago and its window is still on its way.
pub(crate) fn just_launched(app: &str, launched: Option<&(String, Instant)>) -> bool {
    launched.is_some_and(|(name, at)| at.elapsed() < LAUNCH_GRACE && (match_score(app, name) > 0 || match_score(name, app) > 0 || spoken_names(app).iter().any(|n| match_score(n, name) >= 3000)))
}

fn window_blocking(action: &str, app: &str) -> ToolOutput {
    let mut wins = top_windows();
    if action == "list" {
        let list: Vec<Value> = wins
            .iter()
            .take(15)
            .map(|w| {
                let mut v = json!({ "app": label(w), "title": w.title });
                if unsafe { IsIconic(HWND(w.hwnd as *mut _)) }.as_bool() {
                    v["minimized"] = json!(true);
                }
                v
            })
            .collect();
        return ToolOutput::done(Value::Array(list).to_string(), String::new());
    }
    let pick = |wins: &[Win]| best_match(wins, |w| window_score(app, w)).map(|i| wins[i].clone());
    let target = if app.is_empty() {
        let fg = unsafe { GetForegroundWindow() }.0 as isize;
        // When Vellum's own window is in front, act on the window behind it.
        wins.iter().find(|w| w.hwnd == fg).or_else(|| wins.first()).cloned()
    } else {
        let mut found = pick(&wins);
        // "Open Calculator and snap it left": the app was started a moment ago and has no window
        // yet. Wait for it rather than report that nothing matches.
        if found.is_none() && just_launched(app, LAUNCHED.lock().as_ref()) {
            let t0 = Instant::now();
            while found.is_none() && t0.elapsed() < Duration::from_secs(6) {
                std::thread::sleep(Duration::from_millis(120));
                wins = top_windows();
                found = pick(&wins);
            }
            if found.is_some() {
                // Let it finish arriving before it is moved or resized.
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        found
    };
    let Some(w) = target else {
        if app.is_empty() {
            return ToolOutput::fail("There is no open window to act on.");
        }
        let open: Vec<String> = wins.iter().take(15).map(label).collect();
        return ToolOutput::fail(format!("No open window matches '{app}'. Open: {}.", open.join(", ")));
    };
    let hwnd = HWND(w.hwnd as *mut _);
    let name = label(&w);
    if action == "next_monitor" {
        return match next_monitor(hwnd) {
            Ok(()) => {
                let done = format!("Moved {name} to the other screen");
                ToolOutput::done(format!("{done} ({}).", w.title), done)
            }
            Err(true) => ToolOutput::fail("This PC has one screen, so there is nowhere to move the window."),
            Err(false) => ToolOutput::fail(format!("Could not move {name}.")),
        };
    }
    let (ok, done) = unsafe {
        match action {
            "focus" => (focus_window(hwnd), format!("Switched to {name}")),
            "minimize" => (ShowWindowAsync(hwnd, SW_MINIMIZE).as_bool() || IsIconic(hwnd).as_bool(), format!("Minimized {name}")),
            "maximize" => (ShowWindowAsync(hwnd, SW_MAXIMIZE).as_bool() || IsZoomed(hwnd).as_bool(), format!("Maximized {name}")),
            "restore" => {
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
                (true, format!("Restored {name}"))
            }
            "close" => (PostMessageW(hwnd, WM_CLOSE, None, None).is_ok(), format!("Asked {name} to close")),
            "snap_left" => (snap(hwnd, true), format!("Snapped {name} left")),
            "snap_right" => (snap(hwnd, false), format!("Snapped {name} right")),
            _ => (false, String::new()),
        }
    };
    if ok {
        ToolOutput::done(format!("{done} ({}).", w.title), done)
    } else if action == "focus" {
        ToolOutput::fail(format!("Windows did not let {name} come to the front; it may be flashing in the taskbar."))
    } else {
        ToolOutput::fail(format!("Could not {action} {name}."))
    }
}

/// The window action a loose model reply means: "switch to", "Snap-Left", "move to other monitor".
pub(crate) fn window_action(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().replace([' ', '-'], "_").as_str() {
        "switch" | "switch_to" | "show" | "activate" | "bring_to_front" => "focus".to_string(),
        "minimise" | "hide" => "minimize".to_string(),
        "maximise" | "fullscreen" | "full_screen" => "maximize".to_string(),
        "next_monitor" | "other_monitor" | "move_monitor" | "move_to_next_monitor" | "move_to_other_monitor" | "next_screen" | "other_screen" | "next_display" | "other_display" => "next_monitor".to_string(),
        other => other.to_string(),
    }
}

async fn window(args: &Value) -> ToolOutput {
    let action = window_action(&arg(args, "action"));
    const ACTIONS: [&str; 9] = ["focus", "minimize", "maximize", "restore", "close", "snap_left", "snap_right", "next_monitor", "list"];
    if action.is_empty() {
        return missing("action", "window");
    }
    if !ACTIONS.contains(&action.as_str()) {
        return ToolOutput::fail(format!("Unknown window action '{action}'; use {}.", ACTIONS.join(", ")));
    }
    let app = arg(args, "app");
    blocking(move || window_blocking(&action, &app)).await
}

// ---------------------------------------------------------------------------------------------
// clipboard / type_text
// ---------------------------------------------------------------------------------------------

const CLIP_MAX: usize = 4000;

fn truncate_chars(s: &str, max: usize) -> (String, bool) {
    match s.char_indices().nth(max) {
        Some((i, _)) => (s[..i].to_string(), true),
        None => (s.to_string(), false),
    }
}

async fn clipboard(args: &Value) -> ToolOutput {
    let action = arg(args, "action").to_ascii_lowercase();
    match action.as_str() {
        "read" => {
            blocking(|| match crate::insert::get_clipboard_text() {
                Some(t) if !t.is_empty() => {
                    let total = t.chars().count();
                    let (text, cut) = truncate_chars(&t, CLIP_MAX);
                    let content = if cut { format!("{text}\n[truncated: {total} characters in total]") } else { text };
                    ToolOutput::done(content, "Read the clipboard")
                }
                _ => ToolOutput::done("The clipboard has no text.", "Clipboard is empty"),
            })
            .await
        }
        "write" => {
            // Raw, untrimmed: the user may want exact whitespace.
            let Some(text) = args["text"].as_str().map(String::from) else { return missing("text", "clipboard write") };
            blocking(move || {
                if crate::insert::set_clipboard_text(&text, false) {
                    ToolOutput::done("Copied to the clipboard.", "Copied to clipboard")
                } else {
                    ToolOutput::fail("Another app is holding the clipboard; try again.")
                }
            })
            .await
        }
        "" => missing("action", "clipboard"),
        other => ToolOutput::fail(format!("Unknown clipboard action '{other}'; use read or write.")),
    }
}

async fn type_text(args: &Value) -> ToolOutput {
    let Some(text) = args["text"].as_str().map(String::from).filter(|t| !t.is_empty()) else {
        return missing("text", "type_text");
    };
    blocking(move || {
        let n = text.chars().count();
        let out = crate::insert::insert(&text, true, true);
        match out.method {
            "paste" | "type" => ToolOutput::done(format!("Typed {n} characters at the cursor."), format!("Typed {n} characters")),
            "clipboard" if out.note == crate::insert::NOTE_ELEVATED => {
                ToolOutput::fail("The app at the cursor runs as administrator, so Windows blocked Vellum's keystrokes; the text is on the clipboard for the user to paste with Ctrl+V.")
            }
            "clipboard" => ToolOutput::fail("Keys were still held down, so the text was put on the clipboard instead; the user can paste it."),
            _ => ToolOutput::fail("Could not type the text."),
        }
    })
    .await
}

// ---------------------------------------------------------------------------------------------
// weather
// ---------------------------------------------------------------------------------------------

static HTTP: Lazy<reqwest::Client> = Lazy::new(|| reqwest::Client::builder().timeout(Duration::from_secs(8)).build().unwrap_or_default());

/// WMO weather interpretation codes, as Open-Meteo reports them.
pub(crate) fn wmo_words(code: i64) -> &'static str {
    match code {
        0 => "clear sky",
        1 => "mainly clear",
        2 => "partly cloudy",
        3 => "overcast",
        45 => "fog",
        48 => "freezing fog",
        51 => "light drizzle",
        53 => "drizzle",
        55 => "heavy drizzle",
        56 | 57 => "freezing drizzle",
        61 => "light rain",
        63 => "rain",
        65 => "heavy rain",
        66 | 67 => "freezing rain",
        71 => "light snow",
        73 => "snow",
        75 => "heavy snow",
        77 => "snow grains",
        80 => "light rain showers",
        81 => "rain showers",
        82 => "violent rain showers",
        85 => "light snow showers",
        86 => "heavy snow showers",
        95 => "thunderstorm",
        96 | 99 => "thunderstorm with hail",
        _ => "unknown",
    }
}

/// From several geocoder results, the one whose country or region matches what followed the
/// comma ("Portland, Oregon"); otherwise the geocoder's first (most populous) result.
fn pick_place<'a>(results: &'a [Value], qualifier: &str) -> Option<&'a Value> {
    let q = qualifier.trim().to_lowercase();
    if !q.is_empty() {
        let hit = results.iter().find(|r| {
            ["country", "admin1", "country_code", "admin2"]
                .iter()
                .any(|k| r[*k].as_str().is_some_and(|v| { let v = v.to_lowercase(); v == q || v.starts_with(&q) || q.starts_with(&v) }))
        });
        if hit.is_some() {
            return hit;
        }
    }
    results.first()
}

fn round1(v: &Value) -> Value {
    v.as_f64().map(|x| json!((x * 10.0).round() / 10.0)).unwrap_or(Value::Null)
}

async fn weather(args: &Value) -> ToolOutput {
    let location = arg(args, "location");
    if location.is_empty() {
        return ToolOutput::fail("Ask the user which city; offer to remember it.");
    }
    let (city, qualifier) = match location.split_once(',') {
        Some((c, q)) => (c.trim().to_string(), q.trim().to_string()),
        None => (location.clone(), String::new()),
    };
    let geo = HTTP
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query(&[("name", city.as_str()), ("count", if qualifier.is_empty() { "1" } else { "10" }), ("language", "en"), ("format", "json")])
        .send()
        .await;
    let geo: Value = match geo {
        Ok(r) if r.status().is_success() => r.json().await.unwrap_or(Value::Null),
        Ok(r) => return ToolOutput::fail(format!("The weather service's place lookup failed ({}).", r.status())),
        Err(e) => {
            log::warn!("geocode: {e}");
            return ToolOutput::fail("Could not reach the weather service.");
        }
    };
    let results = geo["results"].as_array().cloned().unwrap_or_default();
    let Some(place) = pick_place(&results, &qualifier) else {
        return ToolOutput::fail(format!("No place called '{location}' was found. Ask the user to check the name."));
    };
    let (Some(lat), Some(lon)) = (place["latitude"].as_f64(), place["longitude"].as_f64()) else {
        return ToolOutput::fail("The weather service returned a place without coordinates.");
    };
    let c = crate::formats::celsius();
    let (temp_unit, wind_unit, precip_unit) = if c { ("C", "km/h", "mm") } else { ("F", "mph", "inch") };
    let fc = HTTP
        .get("https://api.open-meteo.com/v1/forecast")
        .query(&[
            ("latitude", lat.to_string()),
            ("longitude", lon.to_string()),
            ("temperature_unit", if c { "celsius" } else { "fahrenheit" }.into()),
            ("wind_speed_unit", if c { "kmh" } else { "mph" }.into()),
            ("precipitation_unit", if c { "mm" } else { "inch" }.into()),
            ("current", "temperature_2m,apparent_temperature,weather_code,wind_speed_10m,precipitation".into()),
            ("daily", "temperature_2m_max,temperature_2m_min,precipitation_probability_max,weather_code".into()),
            ("forecast_days", "3".into()),
            ("timezone", "auto".into()),
        ])
        .send()
        .await;
    let fc: Value = match fc {
        Ok(r) if r.status().is_success() => r.json().await.unwrap_or(Value::Null),
        Ok(r) => return ToolOutput::fail(format!("The weather forecast request failed ({}).", r.status())),
        Err(e) => {
            log::warn!("forecast: {e}");
            return ToolOutput::fail("Could not reach the weather service.");
        }
    };
    let cur = &fc["current"];
    if cur.is_null() {
        return ToolOutput::fail("The weather service returned no current conditions.");
    }
    let conditions = wmo_words(cur["weather_code"].as_i64().unwrap_or(-1));
    let d = &fc["daily"];
    let n = d["time"].as_array().map(|a| a.len()).unwrap_or(0);
    let days: Vec<Value> = (0..n)
        .map(|i| {
            json!({
                "date": d["time"][i],
                "high": round1(&d["temperature_2m_max"][i]),
                "low": round1(&d["temperature_2m_min"][i]),
                "rain_chance": d["precipitation_probability_max"][i],
                "conditions": wmo_words(d["weather_code"][i].as_i64().unwrap_or(-1)),
            })
        })
        .collect();
    let name = place["name"].as_str().unwrap_or(&city).to_string();
    let out = json!({
        "place": name,
        "region": place["admin1"],
        "country": place["country"],
        "units": { "temp": temp_unit, "wind": wind_unit, "precip": precip_unit },
        "now": {
            "temp": round1(&cur["temperature_2m"]),
            "feels_like": round1(&cur["apparent_temperature"]),
            "conditions": conditions,
            "wind": round1(&cur["wind_speed_10m"]),
            "precip": round1(&cur["precipitation"]),
        },
        "days": days,
    });
    let temp = cur["temperature_2m"].as_f64().map(|t| format!("{}°{temp_unit}, ", t.round())).unwrap_or_default();
    ToolOutput::done(out.to_string(), format!("Weather in {name}: {temp}{conditions}"))
}

// ---------------------------------------------------------------------------------------------
// power
// ---------------------------------------------------------------------------------------------

/// SetSuspendState needs SeShutdownPrivilege, which user tokens hold but leave disabled.
fn enable_shutdown_privilege() {
    use windows::Win32::Security::*;
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).is_err() {
            return;
        }
        let mut luid = LUID::default();
        if LookupPrivilegeValueW(PCWSTR::null(), SE_SHUTDOWN_NAME, &mut luid).is_ok() {
            let tp = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }] };
            let _ = AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None);
        }
        let _ = CloseHandle(token);
    }
}

fn shutdown_exe(flags: &[&str]) {
    if let Err(e) = std::process::Command::new("shutdown.exe").args(flags).creation_flags(CREATE_NO_WINDOW).spawn() {
        log::warn!("shutdown.exe {flags:?}: {e}");
    }
}

/// The confirmation question for a power action, or None when it may run straight away.
pub(crate) fn power_question(action: &str) -> Option<&'static str> {
    match action {
        "sleep" => Some("Put the PC to sleep?"),
        "sign_out" => Some("Sign out of Windows? Unsaved work in open apps may be lost."),
        "restart" => Some("Restart the PC now? Unsaved work may be lost."),
        "shutdown" => Some("Shut down the PC now? Unsaved work may be lost."),
        _ => None,
    }
}

async fn power(args: &Value) -> ToolOutput {
    let raw = arg(args, "action").to_ascii_lowercase().replace([' ', '-'], "_");
    let action = match raw.as_str() {
        "lock" => "lock",
        "sleep" | "suspend" => "sleep",
        "sign_out" | "signout" | "log_out" | "logout" | "log_off" | "logoff" => "sign_out",
        "restart" | "reboot" => "restart",
        "shutdown" | "shut_down" | "power_off" | "turn_off" => "shutdown",
        "" => return missing("action", "power"),
        other => return ToolOutput::fail(format!("Unknown power action '{other}'; use lock, sleep, sign_out, restart or shutdown.")),
    };
    if action == "lock" {
        return blocking(|| match unsafe { windows::Win32::System::Shutdown::LockWorkStation() } {
            Ok(()) => ToolOutput::done("Locked the PC.", "Locked the PC"),
            Err(e) => ToolOutput::fail(format!("Could not lock the PC: {e}")),
        })
        .await;
    }
    // A real boolean only: the assistant's gate decides it and writes it back as one.
    let confirmed = args["confirmed"].as_bool().unwrap_or(false);
    if !confirmed {
        let q = power_question(action).unwrap_or("Are you sure?");
        return ToolOutput::fail(format!("needs_confirmation: {q}"));
    }
    let summary = match action {
        "sleep" => "Putting the PC to sleep",
        "sign_out" => "Signing out",
        "restart" => "Restarting the PC",
        _ => "Shutting down the PC",
    };
    // Act a moment later so this result and the UI line land before the session goes away.
    let spawned = std::thread::Builder::new().name("vellum-power".into()).spawn(move || {
        std::thread::sleep(Duration::from_millis(1200));
        match action {
            "sleep" => {
                enable_shutdown_privilege();
                let ok = unsafe { windows::Win32::System::Power::SetSuspendState(false, false, false) }.as_bool();
                if !ok {
                    log::warn!("SetSuspendState failed; falling back to rundll32");
                    let _ = std::process::Command::new("rundll32.exe").args(["powrprof.dll,SetSuspendState", "0,1,0"]).creation_flags(CREATE_NO_WINDOW).spawn();
                }
            }
            "sign_out" => shutdown_exe(&["/l"]),
            "restart" => shutdown_exe(&["/r", "/t", "0"]),
            _ => shutdown_exe(&["/s", "/t", "0"]),
        }
    });
    match spawned {
        Ok(_) => ToolOutput::done(format!("{summary}."), summary),
        Err(e) => ToolOutput::fail(format!("Could not start: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<StartApp> {
        list.iter().map(|n| StartApp { name: n.to_string(), id: format!("id:{n}") }).collect()
    }

    #[test]
    fn matcher_prefers_exact_then_whole_words() {
        let apps = names(&["Spotify Premium Helper", "Spotify", "Notepad"]);
        assert_eq!(resolve_app("spotify", &apps).unwrap().name, "Spotify");
        assert_eq!(resolve_app("the Spotify app", &apps).unwrap().name, "Spotify");

        let apps = names(&["WordPad", "Microsoft Word"]);
        assert_eq!(resolve_app("word", &apps).unwrap().name, "Microsoft Word");

        let apps = names(&["Visual Studio Code", "Visual Studio 2022", "Code Writer"]);
        assert_eq!(resolve_app("visual studio code", &apps).unwrap().name, "Visual Studio Code");
        assert_eq!(resolve_app("code", &apps).unwrap().name, "Code Writer");

        let apps = names(&["PowerPoint", "Power Automate"]);
        assert_eq!(resolve_app("power point", &apps).unwrap().name, "PowerPoint");
        assert_eq!(resolve_app("power auto", &apps).unwrap().name, "Power Automate");

        let apps = names(&["Calculator", "Calendar"]);
        assert_eq!(resolve_app("calc", &apps).unwrap().name, "Calculator");
    }

    #[test]
    fn a_spoken_name_opens_its_own_app_not_whatever_contains_the_word() {
        let apps = names(&["Chrome Remote Desktop", "Google Chrome", "Chrome Apps"]);
        assert_eq!(resolve_app("chrome", &apps).unwrap().name, "Google Chrome");
        assert_eq!(resolve_app("the Chrome app", &apps).unwrap().name, "Google Chrome");
        let apps = names(&["Files Go", "File Explorer", "Visual Studio 2022", "Visual Studio Code", "Command Prompt"]);
        assert_eq!(resolve_app("files", &apps).unwrap().name, "File Explorer");
        assert_eq!(resolve_app("vs code", &apps).unwrap().name, "Visual Studio Code");
        assert_eq!(resolve_app("VSCode", &apps).unwrap().name, "Visual Studio Code");
        assert_eq!(resolve_app("cmd", &apps).unwrap().name, "Command Prompt");
        // The first listed name that is installed wins; the exact name said always does.
        let apps = names(&["Mailbird", "Outlook (new)"]);
        assert_eq!(resolve_app("mail", &apps).unwrap().name, "Outlook (new)");
        let apps = names(&["Mailbird", "Outlook (new)", "Mail"]);
        assert_eq!(resolve_app("mail", &apps).unwrap().name, "Mail");
        // A name that is not a known spoken one is matched as before.
        assert!(spoken_names("spotify").is_empty());
        assert_eq!(spoken_names("the Chrome app"), ["Google Chrome"]);
        // The spoken name's app is not installed: the plain match still finds what there is.
        let apps = names(&["Chrome Remote Desktop"]);
        assert_eq!(resolve_app("chrome", &apps).unwrap().name, "Chrome Remote Desktop");
    }

    #[test]
    fn built_in_programs_come_from_a_fixed_list() {
        assert_eq!(built_in("Task Manager"), Some(("taskmgr.exe", "Task Manager")));
        assert_eq!(built_in("the calculator app"), Some(("calc.exe", "Calculator")));
        assert_eq!(built_in("settings"), Some(("ms-settings:", "Settings")));
        assert_eq!(built_in("File Explorer").map(|b| b.0), Some("explorer.exe"));
        // Never a name the model made up, and never anything with arguments.
        for q in ["regedit", "format c", "powershell -c calc", "cmd /c del", "notepad secrets.txt", ""] {
            assert_eq!(built_in(q), None, "{q}");
        }
    }

    #[test]
    fn a_running_app_is_found_by_what_people_call_it() {
        let win = |exe: &str, title: &str| Win { hwnd: 1, exe: exe.into(), title: title.into() };
        assert_eq!(window_score("outlook", &win("olk", "Inbox - Maya")), 6000);
        assert_eq!(label(&win("olk", "Inbox - Maya")), "Outlook");
        assert_eq!(window_score("calculator", &win("calculatorapp", "")), 6000);
        assert_eq!(window_score("command prompt", &win("cmd", "C:\\Windows\\system32\\cmd.exe")), 6000);
        assert_eq!(label(&win("cmd", "")), "Command Prompt");
        assert!(window_score("teams", &win("ms-teams", "Chat | Design")) >= 6000);
        assert_eq!(window_score("excel", &win("olk", "Inbox")), 0);
    }

    #[test]
    fn a_window_keeps_its_place_and_share_on_another_display() {
        // Work areas: the main display, a smaller one to its left, a smaller one to its right.
        let main = (0, 0, 2560, 1400);
        let left = (-1920, 0, 1920, 1040);
        let right = (2560, 0, 1920, 1040);
        assert_eq!(remap((640, 350, 1280, 700), main, left), (-1440, 260, 960, 520));
        // Moving it back gives the frame it started with.
        assert_eq!(remap((-1440, 260, 960, 520), left, main), (640, 350, 1280, 700));
        // A window hanging off the edge is brought wholly inside the new display.
        let moved = remap((2400, 1300, 800, 600), main, right);
        assert_eq!(moved, (3880, 594, 600, 446));
        assert!(moved.0 >= right.0 && moved.0 + moved.2 <= right.0 + right.2 && moved.1 + moved.3 <= right.1 + right.3);
        // It never shrinks to nothing on a much smaller display.
        assert_eq!(remap((0, 0, 300, 200), (0, 0, 3000, 3000), (5000, 0, 1000, 1000)), (5000, 0, 200, 120));
        // The same display: no change.
        assert_eq!(remap((100, 100, 800, 600), (0, 0, 1920, 1040), (0, 0, 1920, 1040)), (100, 100, 800, 600));
    }

    #[test]
    fn a_window_call_waits_only_for_the_app_just_started() {
        let now = ("Calculator".to_string(), Instant::now());
        assert!(just_launched("calc", Some(&now)));
        assert!(just_launched("Calculator", Some(&now)));
        assert!(!just_launched("spotify", Some(&now)));
        assert!(!just_launched("calc", None));
        let chrome = ("Google Chrome".to_string(), Instant::now());
        assert!(just_launched("chrome", Some(&chrome)));
        let files = ("File Explorer".to_string(), Instant::now());
        assert!(just_launched("files", Some(&files)));
        // Long enough ago and a missing window is just missing.
        if let Some(then) = Instant::now().checked_sub(LAUNCH_GRACE + Duration::from_secs(1)) {
            assert!(!just_launched("calc", Some(&("Calculator".to_string(), then))));
        }
    }

    #[test]
    fn loose_window_actions_are_read() {
        for (said, means) in [
            ("Switch to", "focus"),
            ("bring-to-front", "focus"),
            ("Snap-Left", "snap_left"),
            ("snap right", "snap_right"),
            ("maximise", "maximize"),
            ("Full Screen", "maximize"),
            ("minimise", "minimize"),
            ("move to other monitor", "next_monitor"),
            ("next screen", "next_monitor"),
            (" list ", "list"),
            ("close", "close"),
        ] {
            assert_eq!(window_action(said), means, "{said}");
        }
        // Anything else is passed through, and refused by the tool as unknown.
        assert_eq!(window_action("explode"), "explode");
        assert_eq!(window_action(""), "");
    }

    #[test]
    fn matcher_tiers_are_ordered() {
        let exact = match_score("spotify", "Spotify");
        let prefix_words = match_score("microsoft", "Microsoft Edge");
        let contains = match_score("edge", "Microsoft Edge");
        let partial = match_score("spot", "Spotify");
        let overlap = match_score("spotify music", "Spotify");
        assert!(exact > prefix_words && prefix_words > contains && contains > partial && partial > overlap && overlap > 0);
        assert_eq!(match_score("zoom", "Spotify"), 0);
        assert_eq!(match_score("the app", "Spotify"), 0);
    }

    #[test]
    fn no_match_lists_closest_names() {
        let apps = names(&["Spotify", "Slack", "Steam", "Notepad", "Paint", "Photos", "Teams"]);
        let close = resolve_app("spotifly", &apps).unwrap_err();
        assert!(!close.is_empty() && close.len() <= 5);
        assert_eq!(close[0], "Spotify");
    }

    #[test]
    fn parses_start_apps_array_and_single_object() {
        let many = r#"[{"Name":"Spotify","AppID":"SpotifyAB.Spotify!Spotify"},{"Name":"","AppID":"x"},{"Name":"Notepad"}]"#;
        let apps = parse_start_apps(many);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].id, "SpotifyAB.Spotify!Spotify");
        let one = r#"{"Name":"Calculator","AppID":"Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"}"#;
        assert_eq!(parse_start_apps(one).len(), 1);
        assert!(parse_start_apps("garbage").is_empty());
    }

    #[test]
    fn settings_page_validation() {
        assert_eq!(settings_page("bluetooth").as_deref(), Some("bluetooth"));
        assert_eq!(settings_page("ms-settings:network-wifi").as_deref(), Some("network-wifi"));
        assert_eq!(settings_page(" MS-SETTINGS:Display ").as_deref(), Some("display"));
        assert_eq!(settings_page("night light").as_deref(), Some("night-light"));
        assert_eq!(settings_page("display&calc"), None);
        assert_eq!(settings_page("../x"), None);
        assert_eq!(settings_page("ms-settings:"), None);
        assert_eq!(settings_page(""), None);
    }

    #[test]
    fn wmo_codes_map_to_words() {
        assert_eq!(wmo_words(0), "clear sky");
        assert_eq!(wmo_words(3), "overcast");
        assert_eq!(wmo_words(63), "rain");
        assert_eq!(wmo_words(75), "heavy snow");
        assert_eq!(wmo_words(99), "thunderstorm with hail");
        assert_eq!(wmo_words(42), "unknown");
    }

    #[test]
    fn picks_place_by_qualifier() {
        let results = vec![
            json!({"name":"Portland","admin1":"Maine","country":"United States","country_code":"US"}),
            json!({"name":"Portland","admin1":"Oregon","country":"United States","country_code":"US"}),
        ];
        assert_eq!(pick_place(&results, "Oregon").unwrap()["admin1"], "Oregon");
        assert_eq!(pick_place(&results, "").unwrap()["admin1"], "Maine");
        assert_eq!(pick_place(&results, "Narnia").unwrap()["admin1"], "Maine");
        assert!(pick_place(&[], "x").is_none());
    }

    #[test]
    fn targets_are_classified_safely() {
        assert!(matches!(classify_target("https://example.com/a?b=c"), Ok(Target::Url(_))));
        assert!(matches!(classify_target("youtube.com"), Ok(Target::Url(u)) if u == "https://youtube.com"));
        assert!(matches!(classify_target("downloads"), Ok(Target::Path(..))));
        assert!(matches!(classify_target("my documents folder"), Ok(Target::Path(..))));
        assert!(classify_target("javascript:alert(1)").is_err());
        assert!(classify_target("file:///C:/Windows").is_err());
        assert!(classify_target("ms-settings:display").is_err());
        assert!(classify_target("C:\\definitely\\not\\here.txt").is_err());
        assert!(classify_target("https://bad host.com").is_err());
    }

    #[test]
    fn expands_env_vars() {
        let win = std::env::var("SystemRoot").unwrap_or_default();
        assert_eq!(expand_path("%SystemRoot%\\System32"), PathBuf::from(format!("{win}\\System32")));
        assert_eq!(expand_path("100%"), PathBuf::from("100%"));
        assert_eq!(expand_path("%NO_SUCH_VAR_123%\\x"), PathBuf::from("%NO_SUCH_VAR_123%\\x"));
    }

    #[test]
    fn ranks_files_by_tier_then_recency() {
        let t = |s: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        let mut hits = vec![
            Hit { name: "old exact".into(), path: "a".into(), modified: t(1), score: match_score("budget", "budget") },
            Hit { name: "new partial".into(), path: "b".into(), modified: t(9), score: match_score("budget", "budgeting notes") },
            Hit { name: "new word".into(), path: "c".into(), modified: t(8), score: match_score("budget", "q3 budget final.xlsx") },
            Hit { name: "old word".into(), path: "d".into(), modified: t(2), score: match_score("budget", "budget 2024.xlsx") },
        ];
        rank_hits(&mut hits);
        let order: Vec<&str> = hits.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(order, ["old exact", "old word", "new word", "new partial"]);
    }

    #[test]
    fn truncates_on_char_boundaries() {
        let (s, cut) = truncate_chars("héllo", 2);
        assert_eq!((s.as_str(), cut), ("hé", true));
        assert_eq!(truncate_chars("hi", 4000), ("hi".to_string(), false));
    }

    #[test]
    fn schemas_are_valid_and_unique() {
        let all = schemas();
        let mut seen = HashSet::new();
        for s in &all {
            assert_eq!(s["type"], "function");
            let f = &s["function"];
            let name = f["name"].as_str().expect("name");
            assert!(seen.insert(name.to_string()), "duplicate {name}");
            assert!(name.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
            assert!(!f["description"].as_str().unwrap_or("").is_empty());
            let p = &f["parameters"];
            assert_eq!(p["type"], "object");
            let props = p["properties"].as_object().expect("properties");
            for r in p["required"].as_array().expect("required") {
                assert!(props.contains_key(r.as_str().unwrap()), "{name} requires unknown {r}");
            }
            for (k, v) in props {
                assert!(v["type"].is_string(), "{name}.{k} has no type");
            }
        }
        assert_eq!(all.len(), 11);
    }

    /// A program asks before it runs; nothing is started without confirmed=true.
    #[tokio::test]
    async fn open_target_asks_before_running_a_program() {
        let dir = std::env::temp_dir().join(format!("vellum-open-gate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bat = dir.join("setup.BAT");
        std::fs::write(&bat, "exit /b 0\r\n").unwrap();
        assert!(runs_code(&bat));
        assert!(!runs_code(&dir.join("notes.txt")));
        assert!(!runs_code(&dir), "a folder opens in Explorer, it doesn't run");
        for confirmed in [json!(null), json!(false), json!("true")] {
            let out = open_target(&json!({ "target": bat.display().to_string(), "confirmed": confirmed })).await;
            assert!(!out.ok && out.content.starts_with("needs_confirmation: "), "{confirmed}: {}", out.content);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A network path is asked about before anything touches it, in every spelling, and a program
    /// there is named as one in that single question.
    #[tokio::test]
    async fn network_paths_ask_first_and_name_programs() {
        use std::path::Path;
        for p in [r"\\host\share\a.txt", "//host/share/a.txt", r"/\host\share", r"\\?\UNC\host\share", r"\\.\UNC\host\share"] {
            assert!(on_network(Path::new(p)), "{p}");
        }
        for p in [r"C:\Users", r"\\?\C:\Users", r"\\.\PhysicalDrive0", "notes.txt"] {
            assert!(!on_network(Path::new(p)), "{p}");
        }
        // Expanded before the check: a variable that holds a share is still a share.
        std::env::set_var("VELLUM_TEST_SHARE", r"\\host");
        let out = open_target(&json!({ "target": r"%VELLUM_TEST_SHARE%\share\setup.exe" })).await;
        assert!(out.content.starts_with("needs_confirmation: ") && out.content.contains("a program"), "{}", out.content);
        let out = open_target(&json!({ "target": "//host/share/report.pdf" })).await;
        assert!(out.content.starts_with("needs_confirmation: ") && !out.content.contains("a program"), "{}", out.content);
    }

    /// Every schema has a run arm: an empty call reaches the tool's own validation (which fails
    /// before acting, since each tool requires an argument) rather than the unknown-tool arm.
    #[tokio::test]
    async fn every_schema_has_a_run_arm() {
        for name in tool_names() {
            let out = run(&name, &json!({})).await;
            assert!(!out.ok, "{name} succeeded with no args");
            assert!(!out.content.starts_with("Unknown tool"), "{name} has no run arm");
        }
        let out = run("launch_rocket", &json!({})).await;
        assert!(!out.ok && out.content.starts_with("Unknown tool"));
    }

    #[tokio::test]
    async fn power_needs_confirmation_without_acting() {
        for action in ["sleep", "sign_out", "restart", "shutdown", "reboot"] {
            let out = run("power", &json!({ "action": action })).await;
            assert!(!out.ok);
            assert!(out.content.starts_with("needs_confirmation: "), "{action}: {}", out.content);
            assert!(out.summary.is_empty());
            let out = run("power", &json!({ "action": action, "confirmed": false })).await;
            assert!(out.content.starts_with("needs_confirmation: "));
            let out = run("power", &json!({ "action": action, "confirmed": "True" })).await;
            assert!(out.content.starts_with("needs_confirmation: "), "a string must not confirm");
        }
        // String-encoded arguments, as providers send them.
        let out = run("power", &json!("{\"action\":\"shutdown\"}")).await;
        assert!(out.content.starts_with("needs_confirmation: Shut down"));
    }

    #[tokio::test]
    async fn bad_args_are_explained() {
        assert!(run("volume", &json!({"action":"set","level":150})).await.content.contains("out of range"));
        assert!(run("volume", &json!({"action":"set"})).await.content.contains("level"));
        assert!(run("media", &json!({"action":"rewind"})).await.content.contains("play_pause"));
        assert!(run("window", &json!({"action":"explode"})).await.content.contains("snap_left"));
        assert!(run("open_settings", &json!({"page":"a;b"})).await.content.contains("not a Settings page"));
        assert!(run("find_files", &json!({"query":"x","kind":"blob"})).await.content.contains("file"));
        let w = run("weather", &json!({"location":"  "})).await;
        assert_eq!(w.content, "Ask the user which city; offer to remember it.");
    }

    #[test]
    fn run_future_is_send() {
        fn assert_send<T: Send>(_: &T) {}
        let v = json!({});
        let fut = run("volume", &v);
        assert_send(&fut);
    }

    /// Manual smoke check: reads the Start menu app list and the volume, changes nothing.
    /// `cargo test --lib tools::tests::smoke -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn smoke_app_list_and_volume_get() {
        let apps = tokio::task::spawn_blocking(start_apps).await.unwrap();
        println!("{} start apps", apps.len());
        assert!(!apps.is_empty());
        for q in ["notepad", "calculator", "settings", "edge"] {
            println!("{q:>12} -> {:?}", resolve_app(q, &apps).map(|a| a.name));
        }
        let out = run("volume", &json!({"action":"get"})).await;
        println!("volume get -> ok={} {}", out.ok, out.content);
        assert!(out.ok);
        let out = run("window", &json!({"action":"list"})).await;
        println!("window list -> {}", out.content);
        assert!(out.ok);
    }

    /// Live, and it changes things, but puts each back: volume (restored), clipboard (restored),
    /// launching Calculator, snapping and closing it, a file search and a weather lookup.
    /// `cargo test --lib tools::tests::live_reversible -- --ignored --nocapture --test-threads=1`
    #[tokio::test]
    #[ignore]
    async fn live_reversible() {
        let show = |name: &str, o: &ToolOutput| println!("{name:<28} ok={} summary={:?} content={}", o.ok, o.summary, o.content.chars().take(220).collect::<String>());
        // volume: down 10, check, restore
        let before = run("volume", &json!({"action":"get"})).await;
        let level = serde_json::from_str::<Value>(&before.content).ok().and_then(|v| v["level"].as_u64()).unwrap_or(50);
        let down = run("volume", &json!({"action":"down"})).await;
        show("volume down", &down);
        let back = run("volume", &json!({"action":"set","level":level})).await;
        show("volume restore", &back);
        assert!(down.ok && back.ok);
        // clipboard: write, read, restore
        let orig = run("clipboard", &json!({"action":"read"})).await;
        let w = run("clipboard", &json!({"action":"write","text":"vellum clipboard test"})).await;
        let r = run("clipboard", &json!({"action":"read"})).await;
        show("clipboard write", &w);
        show("clipboard read", &r);
        assert!(r.content.contains("vellum clipboard test"));
        if orig.ok {
            let text = serde_json::from_str::<Value>(&orig.content).ok().and_then(|v| v["text"].as_str().map(String::from)).unwrap_or(orig.content.clone());
            run("clipboard", &json!({"action":"write","text":text})).await;
        }
        // Calculator: open, wait, snap left, close
        let o = run("open_app", &json!({"name":"calculator"})).await;
        show("open_app calculator", &o);
        tokio::time::sleep(Duration::from_millis(2500)).await;
        let s = run("window", &json!({"action":"snap_left","app":"calculator"})).await;
        show("window snap_left", &s);
        let f = run("window", &json!({"action":"focus","app":"calculator"})).await;
        show("window focus", &f);
        let c = run("window", &json!({"action":"close","app":"calculator"})).await;
        show("window close", &c);
        // read-only lookups
        show("find_files assistant", &run("find_files", &json!({"query":"assistant"})).await);
        show("weather Amsterdam", &run("weather", &json!({"location":"Amsterdam"})).await);
        show("open_settings (dry) bad", &run("open_settings", &json!({"page":"../evil"})).await);
        show("power sleep unconfirmed", &run("power", &json!({"action":"sleep"})).await);
    }
}
