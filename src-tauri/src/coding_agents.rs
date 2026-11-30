//! The coding agents start_coding_task can hand a task to, one per lab, and where each can run on
//! this PC: a terminal (the lab's command-line tool), its desktop app, or a T3 Code thread.
//!
//! What is known about each lab (names, spoken aliases, logo, CLI name and how it takes a first
//! prompt, install hints) is written here. What is on this PC is detected, never assumed:
//! - terminal: the CLI on PATH (the process PATH plus the user and system PATH from the registry,
//!   so a CLI installed after Vellum started still counts);
//! - app: the Claude link handler, the ChatGPT app's Store package, or an editor's install folder;
//! - T3 Code: the `t3` command, plus T3 Code's own settings (`~/.t3/userdata/settings.json`:
//!   provider instances, whether each is on, favourite and default models) and model manifest,
//!   read only. A lab without a T3 provider of its own can still run through T3 Code's OpenCode
//!   provider when OpenCode has one of that lab's models (Grok and Muse through OpenRouter).
//!
//! Detection is a handful of file and registry reads, cached for half a minute.

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How a CLI takes the task as its first prompt in an interactive session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Prompt {
    /// `cli "<task>"`
    Arg,
    /// `cli <flag> "<task>"`
    Flag(&'static str),
    /// `cli <subcommand> "<task>"`
    Sub(&'static str),
    /// No documented way to pass a first prompt to the interactive session: the CLI starts bare
    /// and the task goes on the clipboard.
    Clipboard,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum App {
    /// Claude desktop's Code tab, opened by a `claude://` link that carries the task and folder.
    ClaudeLink,
    /// A Microsoft Store app started through its app id; the task goes on the clipboard.
    Store { family: &'static str, app: &'static str },
    /// An editor opened on the project folder (paths under %LOCALAPPDATA%, then Program Files);
    /// the task goes on the clipboard.
    Editor { exe: &'static [&'static str] },
}

/// One lab's coding agent, as Vellum knows it.
#[derive(Debug)]
pub struct Spec {
    pub id: &'static str,
    pub name: &'static str,
    /// The small line under the name: the lab, or Codex under ChatGPT.
    pub subtitle: &'static str,
    /// Logo id in the UI's brand table.
    pub brand: &'static str,
    /// Spoken names that pick it, beyond its id and name.
    pub aliases: &'static [&'static str],
    /// The CLI's command names, first found wins.
    pub cli: &'static [&'static str],
    pub prompt: Prompt,
    pub cli_install: &'static str,
    pub app: Option<App>,
    /// How user-facing text names the app.
    pub app_name: &'static str,
    pub app_install: &'static str,
    /// T3 Code's driver for this lab, and the name T3 Code's settings show for it.
    pub t3_driver: Option<&'static str>,
    pub t3_name: &'static str,
    /// Parts of an OpenCode model id that are this lab's model, best first.
    pub opencode_models: &'static [&'static str],
    /// The model when T3 Code's settings name none for the provider. Empty: none known.
    pub default_model: &'static str,
}

pub const SPECS: &[Spec] = &[
    Spec {
        id: "claude",
        name: "Claude Code",
        subtitle: "Anthropic",
        brand: "claude",
        aliases: &["claude", "claude code", "claudecode", "anthropic", "clawed", "clawed code", "claud", "claude agent"],
        cli: &["claude"],
        prompt: Prompt::Arg,
        cli_install: "irm https://claude.ai/install.ps1 | iex",
        app: Some(App::ClaudeLink),
        app_name: "the Claude app",
        app_install: "Install the Claude desktop app from claude.ai/download.",
        t3_driver: Some("claudeAgent"),
        t3_name: "Claude",
        opencode_models: &[],
        default_model: "claude-opus-5-5",
    },
    Spec {
        id: "chatgpt",
        name: "ChatGPT",
        subtitle: "Codex",
        brand: "openai",
        aliases: &["chatgpt", "chat gpt", "codex", "openai", "open ai", "gpt", "codex cli", "chatgpt codex"],
        cli: &["codex"],
        prompt: Prompt::Arg,
        cli_install: "npm i -g @openai/codex",
        app: Some(App::Store { family: "OpenAI.Codex_2p2nqsd0c76g0", app: "App" }),
        app_name: "the ChatGPT app",
        app_install: "Install the ChatGPT app from the Microsoft Store.",
        t3_driver: Some("codex"),
        t3_name: "Codex",
        opencode_models: &[],
        default_model: "gpt-6.2-sol",
    },
    Spec {
        id: "gemini",
        name: "Gemini",
        subtitle: "Google",
        brand: "gemini",
        aliases: &["gemini", "google", "google gemini", "gemini cli", "antigravity"],
        cli: &["gemini"],
        prompt: Prompt::Flag("-i"),
        cli_install: "npm i -g @google/gemini-cli",
        app: Some(App::Editor { exe: &["Programs\\Antigravity\\Antigravity.exe", "Antigravity\\Antigravity.exe"] }),
        app_name: "Antigravity",
        app_install: "Install Google Antigravity from antigravity.google.",
        t3_driver: Some("antigravity"),
        t3_name: "Antigravity",
        opencode_models: &["google/gemini"],
        default_model: "gemini-4-neon",
    },
    Spec {
        id: "grok",
        name: "Grok",
        subtitle: "xAI",
        brand: "grok",
        aliases: &["grok", "grock", "xai", "x ai", "grok build", "spacexsi"],
        cli: &["grok"],
        prompt: Prompt::Flag("--prompt"),
        cli_install: "irm https://x.ai/cli/install.ps1 | iex",
        app: None,
        app_name: "",
        app_install: "",
        t3_driver: Some("grok"),
        t3_name: "Grok",
        opencode_models: &["x-ai/grok"],
        default_model: "grok-build",
    },
    Spec {
        id: "muse",
        name: "Muse Code",
        subtitle: "Meta",
        brand: "meta",
        aliases: &["muse", "muse code", "meta", "meta ai", "meta muse", "muse spark"],
        cli: &["muse"],
        prompt: Prompt::Clipboard,
        cli_install: "irm https://dev.meta.ai/install.ps1 | iex",
        app: None,
        app_name: "",
        app_install: "",
        t3_driver: Some("muse"),
        t3_name: "Muse Code",
        opencode_models: &["meta/muse", "meta/"],
        default_model: "",
    },
    Spec {
        id: "opencode",
        name: "OpenCode",
        subtitle: "Open source",
        brand: "opencode",
        aliases: &["opencode", "open code"],
        cli: &["opencode"],
        prompt: Prompt::Flag("--prompt"),
        cli_install: "npm i -g opencode-ai",
        app: None,
        app_name: "",
        app_install: "",
        t3_driver: Some("opencode"),
        t3_name: "OpenCode",
        opencode_models: &[],
        default_model: "",
    },
    Spec {
        id: "cursor",
        name: "Cursor",
        subtitle: "Anysphere",
        brand: "cursor",
        aliases: &["cursor", "cursor agent", "cursor cli"],
        cli: &["cursor-agent"],
        prompt: Prompt::Arg,
        cli_install: "irm 'https://cursor.com/install?win32=true' | iex",
        app: Some(App::Editor { exe: &["Programs\\cursor\\Cursor.exe", "cursor\\Cursor.exe"] }),
        app_name: "Cursor",
        app_install: "Install Cursor from cursor.com.",
        t3_driver: Some("cursor"),
        t3_name: "Cursor",
        opencode_models: &[],
        default_model: "",
    },
    Spec {
        id: "kiro",
        name: "Kiro",
        subtitle: "Amazon",
        brand: "kiro",
        aliases: &["kiro", "kiro cli", "kiero", "amazon", "aws"],
        cli: &["kiro-cli"],
        prompt: Prompt::Sub("chat"),
        cli_install: "Install the Kiro CLI from kiro.dev/cli.",
        app: Some(App::Editor { exe: &["Programs\\Kiro\\Kiro.exe", "Kiro\\Kiro.exe"] }),
        app_name: "Kiro",
        app_install: "Install Kiro from kiro.dev.",
        t3_driver: Some("kiro"),
        t3_name: "Kiro",
        opencode_models: &[],
        default_model: "default",
    },
];

// ---------------------------------------------------------------------------------------------
// What T3 Code has
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct T3Instance {
    pub id: String,
    pub driver: String,
    pub name: Option<String>,
    pub enabled: bool,
    /// Models to use, best first: the default selection, favourites, T3's own model order, the
    /// manifest's default and current models.
    pub models: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct T3State {
    pub instances: Vec<T3Instance>,
    /// The instance of T3 Code's default model selection.
    pub default_instance: Option<String>,
}

impl T3State {
    fn of_driver(&self, driver: &str) -> Vec<&T3Instance> {
        let mut v: Vec<&T3Instance> = self.instances.iter().filter(|i| i.driver == driver).collect();
        // The one the default selection uses first, then enabled ones, then by id.
        v.sort_by_key(|i| (self.default_instance.as_deref() != Some(i.id.as_str()), !i.enabled, i.id.clone()));
        v
    }
}

/// Drivers T3 Code ships enabled when its settings don't mention them.
const T3_ON_BY_DEFAULT: &[&str] = &["claudeAgent", "codex"];

fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// T3 Code's provider instances from its settings.json and model-manifest.json.
pub fn parse_t3(settings: &str, manifest: Option<&str>) -> T3State {
    let s: Value = serde_json::from_str(settings).unwrap_or(Value::Null);
    let m: Value = manifest.and_then(|m| serde_json::from_str(m).ok()).unwrap_or(Value::Null);
    let m = if m["manifest"].is_object() { &m["manifest"] } else { &m };
    let default_sel = &s["defaultModelSelection"];
    let default_instance = default_sel["instanceId"].as_str().map(str::to_string);

    let mut instances: Vec<T3Instance> = vec![];
    if let Some(map) = s["providerInstances"].as_object() {
        for (id, v) in map {
            let driver = v["driver"].as_str().unwrap_or(id).to_string();
            instances.push(T3Instance {
                id: id.clone(),
                enabled: v["enabled"].as_bool().unwrap_or(T3_ON_BY_DEFAULT.contains(&driver.as_str())),
                driver,
                name: v["displayName"].as_str().filter(|n| !n.trim().is_empty()).map(str::to_string),
                models: vec![],
            });
        }
    }
    // Every driver T3 Code knows has a default instance named after it; one the settings don't
    // mention is off (but for the two T3 Code always had).
    let mut drivers: Vec<String> = vec![];
    if let Some(c) = m["compatibility"].as_array() {
        drivers.extend(c.iter().filter_map(|x| x["driver"].as_str().map(str::to_string)));
    }
    for k in ["providers", "currentModels"] {
        if let Some(o) = m[k].as_object() {
            drivers.extend(o.keys().cloned());
        }
    }
    drivers.extend(T3_ON_BY_DEFAULT.iter().map(|d| d.to_string()));
    for d in drivers {
        if !instances.iter().any(|i| i.id == d) {
            instances.push(T3Instance { id: d.clone(), enabled: T3_ON_BY_DEFAULT.contains(&d.as_str()), driver: d, ..Default::default() });
        }
    }
    instances.sort_by(|a, b| a.id.cmp(&b.id));

    for inst in &mut instances {
        let mut models: Vec<String> = vec![];
        if default_instance.as_deref() == Some(inst.id.as_str()) {
            models.extend(default_sel["model"].as_str().map(str::to_string));
        }
        if s["fallbackModelSelection"]["instanceId"].as_str() == Some(inst.id.as_str()) {
            models.extend(s["fallbackModelSelection"]["model"].as_str().map(str::to_string));
        }
        if let Some(f) = s["favorites"].as_array() {
            models.extend(f.iter().filter(|x| x["provider"].as_str() == Some(inst.id.as_str())).filter_map(|x| x["model"].as_str().map(str::to_string)));
        }
        let prefs = &s["providerModelPreferences"][&inst.id];
        let hidden: HashSet<String> = strs(&prefs["hiddenModels"]).into_iter().collect();
        models.extend(strs(&prefs["modelOrder"]).into_iter().filter(|x| !hidden.contains(x)));
        models.extend(m["providers"][&inst.driver]["defaults"]["chat"].as_str().map(str::to_string));
        models.extend(strs(&m["currentModels"][&inst.driver]));
        let mut seen = HashSet::new();
        models.retain(|x| !x.trim().is_empty() && seen.insert(x.clone()));
        inst.models = models;
    }
    T3State { instances, default_instance }
}

fn t3_home() -> PathBuf {
    match std::env::var_os("T3CODE_HOME") {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => dirs::home_dir().unwrap_or_default().join(".t3"),
    }
}

fn read_t3() -> T3State {
    let dir = t3_home().join("userdata");
    let Ok(settings) = std::fs::read_to_string(dir.join("settings.json")) else { return T3State::default() };
    let manifest = std::fs::read_to_string(dir.join("model-manifest.json")).ok();
    parse_t3(&settings, manifest.as_deref())
}

// ---------------------------------------------------------------------------------------------
// What else is on this PC
// ---------------------------------------------------------------------------------------------

/// Everything detection found, separate from what it means, so tests can fake it.
#[derive(Clone, Debug, Default)]
pub struct Probe {
    /// CLI command name -> its path.
    pub clis: Vec<(String, PathBuf)>,
    /// Spec ids whose desktop app is installed, with the path to start it (empty when it starts
    /// by link or app id).
    pub apps: Vec<(String, PathBuf)>,
    /// T3 Code's `t3` command.
    pub t3_cli: Option<PathBuf>,
    pub t3: T3State,
}

fn reg_string(root: windows::Win32::System::Registry::HKEY, key: &str, value: &str) -> Option<String> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};
    let (k, v) = (HSTRING::from(key), HSTRING::from(value));
    let mut size = 0u32;
    unsafe {
        // REG_EXPAND_SZ values come back expanded under RRF_RT_REG_SZ.
        if RegGetValueW(root, &k, &v, RRF_RT_REG_SZ, None, None, Some(&mut size)).is_err() || size == 0 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        if RegGetValueW(root, &k, &v, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)).is_err() {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

fn reg_value_exists(root: windows::Win32::System::Registry::HKEY, key: &str, value: &str) -> bool {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_ANY};
    let (k, v) = (HSTRING::from(key), HSTRING::from(value));
    unsafe { RegGetValueW(root, &k, &v, RRF_RT_ANY, None, None, None).is_ok() }
}

/// Folders a CLI can live in: this process's PATH, the user's and the system's PATH as they are
/// now, and the usual per-user install folders.
fn search_dirs() -> Vec<PathBuf> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let mut raw: Vec<String> = vec![std::env::var("PATH").unwrap_or_default()];
    raw.extend(reg_string(HKEY_CURRENT_USER, "Environment", "Path"));
    raw.extend(reg_string(HKEY_LOCAL_MACHINE, "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment", "Path"));
    let mut out: Vec<PathBuf> = raw.iter().flat_map(|p| p.split(';')).map(str::trim).filter(|p| !p.is_empty()).map(PathBuf::from).collect();
    if let Some(h) = dirs::home_dir() {
        out.extend([h.join(".local").join("bin"), h.join(".bun").join("bin")]);
    }
    if let Some(d) = dirs::data_dir() {
        out.push(d.join("npm"));
    }
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert(p.to_string_lossy().to_lowercase()));
    out
}

/// A runnable file for `name` (.exe, .cmd or .bat; npm's extension-less shell script won't run).
/// symlink_metadata, so an App Execution Alias (a reparse point) counts too.
fn find_cli(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter().flat_map(|d| ["exe", "cmd", "bat"].map(|e| d.join(format!("{name}.{e}")))).find(|p| std::fs::symlink_metadata(p).is_ok())
}

fn find_app(app: &App) -> Option<PathBuf> {
    use windows::Win32::System::Registry::HKEY_CLASSES_ROOT;
    match app {
        App::ClaudeLink => reg_value_exists(HKEY_CLASSES_ROOT, "claude", "URL Protocol").then(PathBuf::new),
        App::Store { family, .. } => dirs::data_local_dir().map(|d| d.join("Packages").join(family)).filter(|p| p.is_dir()).map(|_| PathBuf::new()),
        App::Editor { exe } => {
            let roots: Vec<PathBuf> = [dirs::data_local_dir(), std::env::var_os("ProgramFiles").map(PathBuf::from)].into_iter().flatten().collect();
            roots.iter().flat_map(|r| exe.iter().map(move |e| r.join(e))).find(|p| p.is_file())
        }
    }
}

pub fn probe() -> Probe {
    let dirs = search_dirs();
    let mut clis = vec![];
    for name in SPECS.iter().flat_map(|s| s.cli.iter()) {
        if let Some(p) = find_cli(name, &dirs) {
            clis.push((name.to_string(), p));
        }
    }
    let apps = SPECS.iter().filter_map(|s| s.app.as_ref().and_then(find_app).map(|p| (s.id.to_string(), p))).collect();
    let t3_cli = t3_cli_in(&dirs);
    let t3 = if t3_cli.is_some() { read_t3() } else { T3State::default() };
    Probe { clis, apps, t3_cli, t3 }
}

fn t3_cli_in(dirs: &[PathBuf]) -> Option<PathBuf> {
    let p = t3_home().join("bin").join("t3.cmd");
    if p.exists() {
        Some(p)
    } else {
        find_cli("t3", dirs)
    }
}

/// T3 Code's `t3` command.
pub fn probe_t3_cli() -> Option<PathBuf> {
    t3_cli_in(&search_dirs())
}

// ---------------------------------------------------------------------------------------------
// Agents and their routes
// ---------------------------------------------------------------------------------------------

/// One route for one agent: can it run there, how, and if not, how to enable it.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RouteState {
    pub ok: bool,
    /// How it runs there: "claude CLI", "the ChatGPT app", "gemini-4-neon in T3 Code".
    pub via: String,
    /// What would make it run there; empty when it runs, or when the route doesn't exist for it.
    pub hint: String,
    /// The route doesn't exist for this agent at all (Grok has no desktop app).
    pub none: bool,
}

/// Where a T3 Code thread runs: a provider instance and model.
#[derive(Clone, Debug, PartialEq)]
pub struct T3Target {
    pub instance: String,
    /// None: the project's default model (only for the instance T3 Code defaults to).
    pub model: Option<String>,
    pub via_opencode: bool,
    /// The instance T3 Code's default model selection uses: only then may a thread fall back to
    /// the project's default model, which would otherwise be another lab's.
    pub is_default: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub brand: String,
    pub terminal: RouteState,
    pub app: RouteState,
    pub t3code: RouteState,
    #[serde(skip)]
    pub aliases: Vec<String>,
    #[serde(skip)]
    pub cli: Option<PathBuf>,
    #[serde(skip)]
    pub app_path: Option<PathBuf>,
    #[serde(skip)]
    pub t3: Option<T3Target>,
    #[serde(skip)]
    pub spec: Option<&'static Spec>,
}

impl Agent {
    pub fn route(&self, r: &str) -> &RouteState {
        match r {
            "app" => &self.app,
            "t3code" => &self.t3code,
            _ => &self.terminal,
        }
    }
    pub fn runs_anywhere(&self) -> bool {
        self.terminal.ok || self.app.ok || self.t3code.ok
    }
    /// "terminal, app and T3 Code"
    pub fn routes_text(&self) -> String {
        let r: Vec<&str> = ROUTES.iter().filter(|r| self.route(r).ok).map(|r| route_name(r)).collect();
        join_and(&r)
    }
}

pub const ROUTES: [&str; 3] = ["terminal", "app", "t3code"];

pub fn route_name(r: &str) -> &'static str {
    match r {
        "app" => "the desktop app",
        "t3code" => "T3 Code",
        _ => "a terminal",
    }
}

pub fn join_and(v: &[&str]) -> String {
    match v.len() {
        0 => String::new(),
        1 => v[0].to_string(),
        n => format!("{} and {}", v[..n - 1].join(", "), v[n - 1]),
    }
}

fn t3_route(spec: Option<&Spec>, driver: &str, t3_name: &str, probe: &Probe) -> (RouteState, Option<T3Target>) {
    if probe.t3_cli.is_none() {
        return (RouteState { hint: "Install T3 Code (t3.codes).".into(), ..Default::default() }, None);
    }
    let insts = probe.t3.of_driver(driver);
    let fallback_model = spec.map(|s| s.default_model).filter(|m| !m.is_empty());
    for inst in insts.iter().filter(|i| i.enabled) {
        let model = inst.models.first().cloned().or(fallback_model.map(str::to_string));
        let is_default = probe.t3.default_instance.as_deref() == Some(inst.id.as_str());
        if model.is_some() || is_default {
            let via = match &model {
                Some(m) => format!("{m} in T3 Code"),
                None => "the project's default model in T3 Code".into(),
            };
            return (RouteState { ok: true, via, ..Default::default() }, Some(T3Target { instance: inst.id.clone(), model, via_opencode: false, is_default }));
        }
    }
    // No provider of its own: one of its models through T3 Code's OpenCode provider.
    if let Some(spec) = spec.filter(|s| !s.opencode_models.is_empty()) {
        for oc in probe.t3.of_driver("opencode").into_iter().filter(|i| i.enabled) {
            let hit = spec.opencode_models.iter().find_map(|pat| oc.models.iter().find(|m| m.to_lowercase().contains(pat)));
            if let Some(m) = hit {
                let short = m.rsplit('/').next().unwrap_or(m);
                return (
                    RouteState { ok: true, via: format!("{short} through OpenCode in T3 Code"), ..Default::default() },
                    Some(T3Target {
                        instance: oc.id.clone(),
                        model: Some(m.clone()),
                        via_opencode: true,
                        is_default: probe.t3.default_instance.as_deref() == Some(oc.id.as_str()),
                    }),
                );
            }
        }
    }
    let hint = match insts.iter().find(|i| i.enabled) {
        Some(_) => format!("Choose a favorite {t3_name} model in T3 Code."),
        None => format!("Turn on {t3_name} in T3 Code's settings."),
    };
    (RouteState { hint, ..Default::default() }, None)
}

/// Agents only T3 Code runs, by driver: name, maker, brand id and how to set them up. fx is
/// Vercel's (Apache-2.0, fx.sh); Pi is Earendil's, made by Mario Zechner (MIT, pi.dev).
fn t3_only_maker(driver: &str) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    match driver {
        "fx" => Some(("fx", "Vercel", "fx", "Install fx from fx.sh and run fx login, then turn it on in T3 Code's settings.")),
        "pi" => Some(("Pi", "Earendil", "pi", "Install Pi from pi.dev and run pi, then /login; then turn it on in T3 Code's settings.")),
        _ => None,
    }
}

fn title_case(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// Every known agent, plus any other agent T3 Code can run, with where each runs.
pub fn build(probe: &Probe) -> Vec<Agent> {
    let mut out: Vec<Agent> = vec![];
    for spec in SPECS {
        let cli = spec.cli.iter().find_map(|n| probe.clis.iter().find(|(c, _)| c == n).map(|(c, p)| (c.clone(), p.clone())));
        let terminal = match &cli {
            Some((name, _)) => RouteState { ok: true, via: format!("{name} CLI"), ..Default::default() },
            None if spec.cli_install.starts_with("Install") => RouteState { hint: spec.cli_install.into(), ..Default::default() },
            None => RouteState { hint: format!("Install the {} CLI: {}", spec.cli[0], spec.cli_install), ..Default::default() },
        };
        let app_path = probe.apps.iter().find(|(id, _)| id == spec.id).map(|(_, p)| p.clone());
        let app = match (&spec.app, &app_path) {
            (None, _) => RouteState { none: true, hint: format!("{} has no desktop app.", spec.name), ..Default::default() },
            (Some(_), Some(_)) => RouteState { ok: true, via: spec.app_name.to_string(), ..Default::default() },
            (Some(_), None) => RouteState { hint: spec.app_install.to_string(), ..Default::default() },
        };
        let (t3code, t3) = match spec.t3_driver {
            Some(d) => t3_route(Some(spec), d, spec.t3_name, probe),
            None => (RouteState { none: true, ..Default::default() }, None),
        };
        let mut aliases: Vec<String> = spec.aliases.iter().map(|a| a.to_string()).collect();
        aliases.extend([spec.id.to_string(), spec.name.to_string()]);
        out.push(Agent {
            id: spec.id.into(),
            name: spec.name.into(),
            subtitle: spec.subtitle.into(),
            brand: spec.brand.into(),
            terminal,
            app,
            t3code,
            aliases,
            cli: cli.map(|(_, p)| p),
            app_path,
            t3,
            spec: Some(spec),
        });
    }
    // Other agents T3 Code knows (Pi, fx, whatever it adds next), by driver.
    let known: HashSet<&str> = SPECS.iter().filter_map(|s| s.t3_driver).collect();
    if probe.t3_cli.is_some() {
        let mut drivers: Vec<&str> = probe.t3.instances.iter().map(|i| i.driver.as_str()).filter(|d| !known.contains(d)).collect();
        drivers.dedup();
        for d in drivers {
            let maker = t3_only_maker(d);
            let name = maker
                .map(|m| m.0.to_string())
                .or_else(|| probe.t3.of_driver(d).iter().find_map(|i| i.name.clone()))
                .unwrap_or_else(|| title_case(d));
            let (mut t3code, t3) = t3_route(None, d, &name, probe);
            if let (false, Some((_, _, _, setup))) = (t3code.ok, maker) {
                // Not installed and not turned on: installing comes first.
                if t3code.hint.starts_with("Turn on") {
                    t3code.hint = setup.to_string();
                }
            }
            out.push(Agent {
                id: d.to_lowercase(),
                name: name.clone(),
                subtitle: maker.map(|m| m.1).unwrap_or("T3 Code").into(),
                brand: maker.map(|m| m.2).unwrap_or_default().into(),
                terminal: RouteState { none: true, hint: format!("{name} runs only in T3 Code."), ..Default::default() },
                app: RouteState { none: true, hint: format!("{name} runs only in T3 Code."), ..Default::default() },
                t3code,
                aliases: vec![d.to_string(), name],
                cli: None,
                app_path: None,
                t3,
                spec: None,
            });
        }
    }
    // Ones that run first, each group in the order above.
    out.sort_by_key(|a| !a.runs_anywhere());
    out
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// The agent a spoken name picks: an exact name or alias ("chat gpt", "Codex", "claude code"),
/// else the longest alias inside what was said ("the Gemini CLI", "Meta's Muse"). Aliases under
/// four letters only match exactly, so "pi" or "gpt" never hide inside another word.
pub fn resolve<'a>(spoken: &str, agents: &'a [Agent]) -> Option<&'a Agent> {
    let want = norm(spoken);
    if want.is_empty() {
        return None;
    }
    if let Some(a) = agents.iter().find(|a| norm(&a.id) == want || a.aliases.iter().any(|x| norm(x) == want)) {
        return Some(a);
    }
    agents
        .iter()
        .flat_map(|a| a.aliases.iter().map(move |x| (a, norm(x))))
        .filter(|(_, x)| x.len() >= 4 && want.contains(x.as_str()))
        .max_by_key(|(_, x)| x.len())
        .map(|(a, _)| a)
}

/// A saved default agent in today's ids: "codex" (from before ChatGPT took over the name) is
/// "chatgpt", any alias becomes its agent's id, blank is Claude Code, and anything else (an
/// agent only T3 Code knows) stays as written.
pub fn canonical_id(saved: &str) -> String {
    let want = norm(saved);
    if want.is_empty() {
        return "claude".into();
    }
    SPECS
        .iter()
        .find(|s| norm(s.id) == want || norm(s.name) == want || s.aliases.iter().any(|a| norm(a) == want))
        .map(|s| s.id.to_string())
        .unwrap_or_else(|| saved.trim().to_lowercase())
}

// ---------------------------------------------------------------------------------------------
// Cache
// ---------------------------------------------------------------------------------------------

const TTL: Duration = Duration::from_secs(30);
static CACHE: Mutex<Option<(Instant, Arc<Vec<Agent>>)>> = Mutex::new(None);

/// The agents on this PC, detected again when the last look is older than half a minute (or
/// `fresh` asks for it).
pub fn agents(fresh: bool) -> Arc<Vec<Agent>> {
    if !fresh {
        if let Some((at, v)) = CACHE.lock().as_ref() {
            if at.elapsed() < TTL {
                return v.clone();
            }
        }
    }
    let v = Arc::new(build(&probe()));
    *CACHE.lock() = Some((Instant::now(), v.clone()));
    v
}

/// The agents as last detected, without detecting (for labels drawn mid-turn).
pub fn cached() -> Option<Arc<Vec<Agent>>> {
    CACHE.lock().as_ref().map(|(_, v)| v.clone())
}

pub fn display_name(spoken: &str) -> Option<String> {
    let list = cached()?;
    resolve(spoken, &list).map(|a| a.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    const T3_SETTINGS: &str = r#"{
        "favorites": [
            {"provider": "codex", "model": "gpt-6.2-sol"},
            {"provider": "antigravity-2", "model": "gemini-4-neon"},
            {"provider": "antigravity", "model": "gemini-4-neon"},
            {"provider": "opencode", "model": "openrouter/meta/muse-spark-1.3-contributor"}
        ],
        "providerModelPreferences": {
            "opencode": {"hiddenModels": ["openrouter/x-ai/grok-4.6"], "modelOrder": ["openrouter/z-ai/glm-5.3-flash", "openrouter/x-ai/grok-4.6", "openrouter/google/gemini-4-pro"]}
        },
        "defaultModelSelection": {"instanceId": "claudeAgent", "model": "claude-opus-5-5"},
        "fallbackModelSelection": {"instanceId": "antigravity", "model": "gemini-4-neon"},
        "providerInstances": {
            "claudeAgent": {"driver": "claudeAgent", "enabled": true},
            "opencode": {"driver": "opencode", "enabled": true},
            "grok": {"driver": "grok", "enabled": false},
            "codex": {"driver": "codex", "enabled": true},
            "antigravity": {"driver": "antigravity", "displayName": "Antigravity", "enabled": true},
            "antigravity-2": {"driver": "antigravity", "displayName": "Antigravity 2", "enabled": true}
        }
    }"#;
    const T3_MANIFEST: &str = r#"{"manifest": {
        "compatibility": [{"driver": "cursor"}, {"driver": "kiro"}, {"driver": "muse"}, {"driver": "pi"}, {"driver": "grok"}],
        "currentModels": {"claudeAgent": ["claude-fable-5-2"], "antigravity": ["gemini-4-carbon"]},
        "providers": {"claudeAgent": {"defaults": {"chat": "claude-opus-5-5"}}}
    }}"#;

    fn probe_with(clis: &[&str], apps: &[&str], t3: bool) -> Probe {
        Probe {
            clis: clis.iter().map(|c| (c.to_string(), PathBuf::from(format!("C:\\bin\\{c}.exe")))).collect(),
            apps: apps.iter().map(|a| (a.to_string(), PathBuf::new())).collect(),
            t3_cli: t3.then(|| PathBuf::from("C:\\t3\\t3.cmd")),
            t3: if t3 { parse_t3(T3_SETTINGS, Some(T3_MANIFEST)) } else { T3State::default() },
        }
    }
    fn this_pc() -> Vec<Agent> {
        build(&probe_with(&["claude", "codex", "opencode"], &["claude", "chatgpt"], true))
    }
    fn get<'a>(v: &'a [Agent], id: &str) -> &'a Agent {
        v.iter().find(|a| a.id == id).unwrap_or_else(|| panic!("no {id}"))
    }

    #[test]
    fn spoken_names_pick_the_right_agent() {
        let v = this_pc();
        let pick = |s: &str| resolve(s, &v).map(|a| a.id.as_str());
        assert_eq!(pick("chat gpt"), Some("chatgpt"));
        assert_eq!(pick("ChatGPT"), Some("chatgpt"));
        assert_eq!(pick("codex"), Some("chatgpt"));
        assert_eq!(pick("Codex CLI"), Some("chatgpt"));
        assert_eq!(pick("OpenAI"), Some("chatgpt"));
        assert_eq!(pick("gemini"), Some("gemini"));
        assert_eq!(pick("the Gemini agent"), Some("gemini"));
        assert_eq!(pick("grok"), Some("grok"));
        assert_eq!(pick("Grok Build"), Some("grok"));
        assert_eq!(pick("claude code"), Some("claude"));
        assert_eq!(pick("Claude"), Some("claude"));
        assert_eq!(pick("clawed code"), Some("claude"));
        assert_eq!(pick("meta"), Some("muse"));
        assert_eq!(pick("muse"), Some("muse"));
        assert_eq!(pick("Meta's Muse Code"), Some("muse"));
        assert_eq!(pick("open code"), Some("opencode"));
        assert_eq!(pick("kiro"), Some("kiro"));
        assert_eq!(pick("pi"), Some("pi"), "an agent only T3 Code knows, by its driver");
        assert_eq!(pick("copilot"), None);
        assert_eq!(pick(""), None);
        // Short aliases never match inside a longer word.
        assert_eq!(pick("pipeline"), None);
    }

    #[test]
    fn reads_t3_codes_providers() {
        let t = parse_t3(T3_SETTINGS, Some(T3_MANIFEST));
        let inst = |id: &str| t.instances.iter().find(|i| i.id == id).unwrap_or_else(|| panic!("no {id}"));
        assert_eq!(t.default_instance.as_deref(), Some("claudeAgent"));
        assert_eq!(inst("claudeAgent").models[0], "claude-opus-5-5");
        assert!(inst("claudeAgent").models.contains(&"claude-fable-5-2".to_string()), "manifest's current models follow");
        assert_eq!(inst("codex").models, vec!["gpt-6.2-sol"]);
        assert_eq!(inst("antigravity").models[0], "gemini-4-neon");
        assert!(!inst("grok").enabled);
        // Drivers the settings don't mention are off.
        assert!(!inst("cursor").enabled && !inst("pi").enabled && !inst("muse").enabled);
        // Hidden models drop out of T3's order.
        assert!(!inst("opencode").models.iter().any(|m| m.contains("grok")));
        // Nothing readable: nothing found, but the two original providers.
        let empty = parse_t3("{}", None);
        assert!(empty.instances.iter().all(|i| i.models.is_empty()));
        assert_eq!(empty.instances.iter().filter(|i| i.enabled).count(), 2);
        assert_eq!(parse_t3("not json", None).instances.len(), 2);
    }

    #[test]
    fn routes_follow_what_is_installed() {
        let v = this_pc();
        let claude = get(&v, "claude");
        assert!(claude.terminal.ok && claude.app.ok && claude.t3code.ok);
        assert_eq!(claude.t3.as_ref().unwrap(), &T3Target { instance: "claudeAgent".into(), model: Some("claude-opus-5-5".into()), via_opencode: false, is_default: true });

        let gpt = get(&v, "chatgpt");
        assert_eq!((gpt.name.as_str(), gpt.subtitle.as_str()), ("ChatGPT", "Codex"));
        assert!(gpt.terminal.ok && gpt.app.ok && gpt.t3code.ok);
        assert_eq!(gpt.app.via, "the ChatGPT app");
        assert_eq!(gpt.t3.as_ref().unwrap().model.as_deref(), Some("gpt-6.2-sol"));

        // Gemini: no CLI, no Antigravity app, but T3 Code's Antigravity provider (two instances:
        // the first by id).
        let gem = get(&v, "gemini");
        assert!(!gem.terminal.ok && gem.terminal.hint.contains("@google/gemini-cli"));
        assert!(!gem.app.ok && !gem.app.none);
        assert!(gem.t3code.ok);
        assert_eq!(gem.t3.as_ref().unwrap().instance, "antigravity");

        // Grok: its T3 provider is off and OpenCode's Grok model is hidden, so nowhere.
        let grok = get(&v, "grok");
        assert!(!grok.runs_anywhere());
        assert!(grok.app.none);
        assert!(grok.t3code.hint.contains("Turn on Grok"), "{}", grok.t3code.hint);

        // Meta: Muse Code's provider is off, so Muse Spark through OpenCode.
        let muse = get(&v, "muse");
        assert!(muse.t3code.ok);
        let t = muse.t3.as_ref().unwrap();
        assert_eq!((t.instance.as_str(), t.model.as_deref(), t.via_opencode), ("opencode", Some("openrouter/meta/muse-spark-1.3-contributor"), true));
        assert!(muse.t3code.via.contains("OpenCode"));

        // T3 Code's other agents appear, off.
        let pi = get(&v, "pi");
        assert_eq!(pi.name, "Pi");
        assert!(!pi.runs_anywhere() && pi.terminal.none);
        assert!(pi.t3code.hint.starts_with("Install Pi from pi.dev"), "{}", pi.t3code.hint);
        assert_eq!((pi.subtitle.as_str(), pi.brand.as_str()), ("Earendil", "pi"));
        assert_eq!((t3_only_maker("fx").unwrap().0, t3_only_maker("fx").unwrap().1), ("fx", "Vercel"));

        // Agents that run come first.
        let first_off = v.iter().position(|a| !a.runs_anywhere()).unwrap();
        assert!(v[first_off..].iter().all(|a| !a.runs_anywhere()));
    }

    #[test]
    fn without_t3_code_only_clis_and_apps_count() {
        let v = build(&probe_with(&["gemini"], &[], false));
        let gem = get(&v, "gemini");
        assert!(gem.terminal.ok && !gem.t3code.ok);
        assert!(gem.t3code.hint.contains("Install T3 Code"));
        assert!(!get(&v, "claude").runs_anywhere());
        assert!(!v.iter().any(|a| a.id == "pi"), "no T3 Code, no T3-only agents");
    }

    #[test]
    fn saved_defaults_migrate() {
        assert_eq!(canonical_id("codex"), "chatgpt");
        assert_eq!(canonical_id("Codex"), "chatgpt");
        assert_eq!(canonical_id("claude"), "claude");
        assert_eq!(canonical_id(""), "claude");
        assert_eq!(canonical_id("ChatGPT"), "chatgpt");
        assert_eq!(canonical_id("Gemini"), "gemini");
        assert_eq!(canonical_id("pi"), "pi");
    }

    /// Prints what this PC has. `cargo test --lib coding_agents -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_detection() {
        let p = probe();
        println!("CLIs: {:?}", p.clis);
        println!("apps: {:?}", p.apps);
        println!("t3: {:?}", p.t3_cli);
        for i in &p.t3.instances {
            println!("  T3 {} ({}){} {} models, first {:?}", i.id, i.driver, if i.enabled { "" } else { " off" }, i.models.len(), i.models.first());
        }
        for a in build(&p) {
            let r = |s: &RouteState| if s.ok { format!("yes: {}", s.via) } else if s.none { "-".into() } else { format!("no: {}", s.hint) };
            println!("{:<12} {:<10} | terminal {} | app {} | t3 {}", a.name, a.subtitle, r(&a.terminal), r(&a.app), r(&a.t3code));
        }
    }
}
