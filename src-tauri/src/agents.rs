//! start_coding_task: hand a coding task to a coding agent (Claude Code, ChatGPT's Codex, Gemini,
//! Grok, Muse Code and the rest in coding_agents.rs) in one of the user's projects, somewhere the
//! user can watch it: a Windows Terminal tab, the agent's desktop app, or T3 Code.

use crate::coding_agents::{self as reg, Agent, App, Prompt, T3Target};
use crate::tools::ToolOutput;
use serde_json::{json, Value};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// How the tool reads to the model this turn: the agents this PC has right now, and the defaults.
pub fn schema(default_agent: &str, default_open: &str) -> Value {
    let agents = reg::agents(false);
    let ready: Vec<String> = agents
        .iter()
        .filter(|a| a.runs_anywhere())
        .map(|a| {
            let who = match (a.id.as_str(), a.spec) {
                ("chatgpt", _) => "ChatGPT (also called Codex)".to_string(),
                (_, Some(s)) if s.subtitle != "Open source" => format!("{} by {}", a.name, a.subtitle),
                _ => a.name.clone(),
            };
            format!("{who}: {}", a.routes_text())
        })
        .collect();
    let default = reg::resolve(default_agent, &agents).map(|a| a.name.clone()).unwrap_or_else(|| "Claude Code".into());
    let agents_line = if ready.is_empty() { "No coding agent is set up on this PC yet.".to_string() } else { format!("Agents on this PC and where each can open: {}.", ready.join("; ")) };
    json!({
        "type": "function",
        "function": {
            "name": "start_coding_task",
            "description": format!(
                "Start a coding agent on a task in one of the user's code projects, where the user can watch it: a Windows Terminal tab, \
                 the agent's desktop app, or T3 Code. Use it when the user asks to have code written, fixed, reviewed or explained in a \
                 project. Write the task as a clear instruction in the user's words. {agents_line} Without a named agent it uses {default}, \
                 in {}. Leave agent and open_in out unless the user named them. If the project isn't found, the result lists the projects there are.",
                reg::route_name(default_open)
            ),
            "parameters": {
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": "Project folder name as the user said it, or an absolute path." },
                    "task": { "type": "string", "description": "What the agent should do." },
                    "agent": { "type": "string", "description": "The agent the user named, as they said it: \"Gemini\", \"ChatGPT\", \"Codex\", \"Claude\", \"Grok\", \"Meta\"…" },
                    "open_in": { "type": "string", "enum": ["terminal", "app", "t3code"], "description": "terminal: a Windows Terminal tab; app: the agent's desktop app; t3code: a T3 Code thread." }
                },
                "required": ["project", "task"],
                "additionalProperties": false
            }
        }
    })
}

/// "Starting Gemini on vellum…"
pub fn label(args: &Value) -> String {
    let arg = |k: &str| args[k].as_str().unwrap_or_default().to_string();
    let who = reg::display_name(&arg("agent")).unwrap_or_else(|| "the coding agent".into());
    format!("Starting {who} on {}…", arg("project"))
}

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("C:\\"))
}

/// Folders that usually hold code projects, each searched one level deep.
fn roots() -> Vec<PathBuf> {
    let h = home();
    let mut v = vec![
        h.join(".t3").join("projects"),
        h.join("Projects"),
        h.join("projects"),
        h.join("source").join("repos"),
        h.join("code"),
        h.join("Code"),
        h.join("dev"),
        h.join("repos"),
        h.join("src"),
        h.join("git"),
        h.join("GitHub"),
    ];
    if let Some(d) = dirs::document_dir() {
        v.extend([d.join("Projects"), d.join("GitHub"), d.join("Code")]);
    }
    v.dedup();
    v
}

fn is_project(p: &Path) -> bool {
    [".git", "package.json", "Cargo.toml", "pyproject.toml", "go.mod", "pom.xml", "build.gradle", "CLAUDE.md", "AGENTS.md"].iter().any(|m| p.join(m).exists())
}

pub fn projects() -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = vec![];
    for r in roots() {
        let Ok(rd) = std::fs::read_dir(&r) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() || !is_project(&p) {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let canon = std::fs::canonicalize(&p).unwrap_or(p.clone());
            if !out.iter().any(|(_, q)| std::fs::canonicalize(q).unwrap_or(q.clone()) == canon) {
                out.push((name, p));
            }
        }
    }
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    out
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Exact name, then prefix, then contains, then every spoken word in the name. Several matches at
/// the best level come back as candidates.
pub fn find(spoken: &str, list: &[(String, PathBuf)]) -> Result<PathBuf, Vec<String>> {
    let p = PathBuf::from(spoken.trim());
    if p.is_absolute() && p.is_dir() {
        return Ok(p);
    }
    let want = norm(spoken.trim().trim_start_matches("the ").trim_end_matches(" project").trim_end_matches(" repo"));
    if want.is_empty() {
        return Err(list.iter().map(|(n, _)| n.clone()).collect());
    }
    let words: Vec<String> = spoken.split_whitespace().map(norm).filter(|w| !w.is_empty() && w != "project" && w != "repo" && w != "the").collect();
    let tiers: [&dyn Fn(&str) -> bool; 4] = [
        &|n| n == want,
        &|n| n.starts_with(&want),
        &|n| n.contains(&want),
        &|n| !words.is_empty() && words.iter().all(|w| n.contains(w.as_str())),
    ];
    for tier in tiers {
        let hits: Vec<&(String, PathBuf)> = list.iter().filter(|(n, _)| tier(&norm(n))).collect();
        match hits.len() {
            0 => continue,
            1 => return Ok(hits[0].1.clone()),
            _ => return Err(hits.iter().map(|(n, _)| n.clone()).collect()),
        }
    }
    Err(list.iter().map(|(n, _)| n.clone()).collect())
}

fn which(exe: &str) -> Option<PathBuf> {
    let out = std::process::Command::new("where.exe").arg(exe).creation_flags(CREATE_NO_WINDOW).output().ok()?;
    if !out.status.success() {
        return None;
    }
    // npm installs an extension-less shell script next to the .cmd; only a runnable file will do.
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| PathBuf::from(l.trim()))
        .find(|p| p.exists() && p.extension().is_some_and(|e| ["exe", "cmd", "bat"].iter().any(|x| e.eq_ignore_ascii_case(x))))
}

/// One command line for `cmd /d /s /c "<line>"`: every part quoted, so & | < > ^ inside a path or
/// title stay literal. A % would still expand, so a path holding one is refused.
fn cmd_line(parts: &[&str]) -> Result<String, String> {
    if parts.iter().any(|p| p.contains('%') || p.contains('"')) {
        return Err("a path or title contains % or a quote, which T3 Code can't be started with".into());
    }
    Ok(format!("\"{}\"", parts.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join(" ")))
}

/// RFC 3986 percent-encoding of everything but unreserved characters (spaces become %20).
fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn route_of(s: &str) -> &'static str {
    match s {
        "app" => "app",
        "t3code" => "t3code",
        _ => "terminal",
    }
}

/// Where the task opens. A route the user named is kept or refused (with where the agent can run
/// instead); the default route gives way to T3 Code, then any route that runs the agent, with a
/// note saying so.
pub fn choose_route(a: &Agent, asked: &str, default: &str) -> Result<(&'static str, Option<String>), String> {
    let elsewhere = || match a.routes_text() {
        r if r.is_empty() => format!("{} can't run anywhere on this PC yet.", a.name),
        r => format!("{} can run in {r}; ask the user whether to use that.", a.name),
    };
    let why = |r: &str| {
        let st = a.route(r);
        if st.hint.is_empty() {
            String::new()
        } else {
            format!(" ({})", st.hint.trim_end_matches('.'))
        }
    };
    if !asked.trim().is_empty() {
        let r = route_of(asked.trim());
        if a.route(r).ok {
            return Ok((r, None));
        }
        return Err(format!("{} can't open in {} on this PC{}. {}", a.name, reg::route_name(r), why(r), elsewhere()));
    }
    let r = route_of(default);
    if a.route(r).ok {
        return Ok((r, None));
    }
    let alt = if a.t3code.ok { Some("t3code") } else { reg::ROUTES.into_iter().find(|x| a.route(x).ok) };
    match alt {
        Some(alt) => Ok((alt, Some(format!("{} can't open in {} on this PC, so it opened in {} instead; say so in a few words.", a.name, reg::route_name(r), reg::route_name(alt))))),
        None => Err(format!("{} isn't set up on this PC{}.", a.name, why(r))),
    }
}

fn available(agents: &[Agent]) -> String {
    let names: Vec<&str> = agents.iter().filter(|a| a.runs_anywhere()).map(|a| a.name.as_str()).collect();
    if names.is_empty() {
        "none is set up".into()
    } else {
        reg::join_and(&names)
    }
}

pub async fn run(args: &Value, default_agent: &str, default_open: &str) -> ToolOutput {
    let s = |k: &str| args[k].as_str().unwrap_or_default().trim().to_string();
    let task = s("task");
    if task.is_empty() {
        return ToolOutput::fail("Missing 'task': what should the agent do?");
    }
    let agents = tokio::task::spawn_blocking(|| reg::agents(false)).await.unwrap_or_default();
    let named = s("agent");
    let Some(agent) = reg::resolve(if named.is_empty() { default_agent } else { &named }, &agents) else {
        let what = if named.is_empty() { default_agent.to_string() } else { named.clone() };
        return ToolOutput::fail(format!("No coding agent called '{what}'. Agents on this PC: {}.", available(&agents)));
    };
    if !agent.runs_anywhere() {
        return ToolOutput::fail(format!(
            "{} isn't set up on this PC. To use it: {}. Agents that are: {}.",
            agent.name,
            reg::ROUTES.iter().map(|r| agent.route(r).hint.trim_end_matches('.')).filter(|h| !h.is_empty()).collect::<Vec<_>>().join("; or "),
            available(&agents)
        ));
    }
    let (route, note) = match choose_route(agent, &s("open_in"), default_open) {
        Ok(x) => x,
        Err(e) => return ToolOutput::fail(e),
    };
    let list = tokio::task::spawn_blocking(projects).await.unwrap_or_default();
    let dir = match find(&s("project"), &list) {
        Ok(d) => d,
        Err(cands) if cands.len() < list.len() => {
            return ToolOutput::fail(format!("Several projects match: {}. Ask the user which one.", cands.join(", ")));
        }
        Err(_) => {
            let names: Vec<String> = list.iter().map(|(n, _)| n.clone()).take(40).collect();
            return ToolOutput::fail(format!("No project called '{}'. Projects: {}.", s("project"), names.join(", ")));
        }
    };
    let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut out = match route {
        "app" => open_app(agent, &dir, &name, &task).await,
        "t3code" => match &agent.t3 {
            Some(t) => open_t3(&agent.name, t, &dir, &name, &task).await,
            None => ToolOutput::fail(format!("{} can't run in T3 Code here.", agent.name)),
        },
        _ => {
            let (cli, prompt, who) = (agent.cli.clone(), agent.spec.map(|s| s.prompt).unwrap_or(Prompt::Arg), agent.name.clone());
            let (d, t) = (dir.clone(), task.clone());
            match tokio::task::spawn_blocking(move || terminal(cli.as_deref(), prompt, &who, &d, &t)).await {
                Ok(Ok(false)) => ToolOutput::done(format!("Started {} in a terminal tab in {}.", agent.name, dir.display()), format!("{} · {name} · terminal", agent.name)),
                Ok(Ok(true)) => ToolOutput::done(
                    format!("Started {} in a terminal tab in {}. It can't take a task when it starts, so the task is on the clipboard for the user to paste; tell them that in one sentence.", agent.name, dir.display()),
                    format!("{} · {name} · task copied", agent.name),
                ),
                Ok(Err(e)) => ToolOutput::fail(format!("Couldn't open a terminal: {e}")),
                Err(e) => ToolOutput::fail(e.to_string()),
            }
        }
    };
    if let (true, Some(n)) = (out.ok, note) {
        out.content = format!("{} {n}", out.content);
    }
    out
}

/// A Windows Terminal tab (or a plain console without it) in the project, running the agent's CLI
/// with the task as its first prompt. The task goes through a file so no shell quoting touches it.
/// Ok(true) when the CLI started bare and the task went on the clipboard instead.
fn terminal(cli: Option<&Path>, prompt: Prompt, who: &str, dir: &Path, task: &str) -> Result<bool, String> {
    let cli = cli.ok_or_else(|| format!("{who}'s command isn't installed"))?;
    // A .cmd or .bat (an npm shim) hands its arguments to cmd.exe, which would act on & | < > ^ %
    // or a line break in the task: such a task goes on the clipboard instead.
    let batch = cli.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let unsafe_for_cmd = task.chars().any(|c| "&|<>^%\"\r\n".contains(c));
    let prompt = if batch && unsafe_for_cmd { Prompt::Clipboard } else { prompt };
    let q = |p: &str| p.replace('\'', "''");
    let cli_q = q(&cli.display().to_string());
    let mut task_file: Option<PathBuf> = None;
    let line = if prompt == Prompt::Clipboard {
        if !crate::insert::set_clipboard_text(task, false) {
            return Err("copying the task failed".into());
        }
        format!("& '{cli_q}'")
    } else {
        // Unique per task: two tasks in one step must not share a file.
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file = std::env::temp_dir().join(format!("vellum-task-{}-{}-{seq}.md", chrono::Local::now().format("%Y%m%d-%H%M%S"), std::process::id()));
        std::fs::write(&file, task).map_err(|e| e.to_string())?;
        let before = match prompt {
            Prompt::Flag(f) | Prompt::Sub(f) => format!(" '{f}'"),
            _ => String::new(),
        };
        // The shell reads the task, then deletes the file before the agent starts: the dictated
        // task doesn't stay behind in %TEMP%.
        let path_q = q(&file.display().to_string());
        let read = format!("$vellumTask = Get-Content -Raw -LiteralPath '{path_q}'; Remove-Item -LiteralPath '{path_q}'; ");
        task_file = Some(file);
        match which("pwsh") {
            Some(_) => format!("{read}& '{cli_q}'{before} $vellumTask"),
            // Windows PowerShell 5.1 drops embedded double quotes when it passes arguments to a program.
            None => format!("{read}& '{cli_q}'{before} ($vellumTask -replace '\"', \"'\")"),
        }
    };
    let shell = which("pwsh").unwrap_or_else(|| PathBuf::from("powershell.exe"));
    let title = format!("{who} · {}", dir.file_name().unwrap_or_default().to_string_lossy());
    let spawned = if let Some(wt) = which("wt") {
        std::process::Command::new(wt)
            .args(["-w", "0", "new-tab", "-d"])
            .arg(dir)
            .args(["--title", &title, "--"])
            .arg(&shell)
            .args(["-NoLogo", "-NoExit", "-Command", &line])
            .spawn()
    } else {
        std::process::Command::new(&shell).args(["-NoLogo", "-NoExit", "-Command", &line]).current_dir(dir).creation_flags(CREATE_NEW_CONSOLE).spawn()
    };
    if spawned.is_err() {
        if let Some(f) = &task_file {
            let _ = std::fs::remove_file(f);
        }
    }
    spawned.map(|_| prompt == Prompt::Clipboard).map_err(|e| e.to_string())
}

async fn open_app(a: &Agent, dir: &Path, name: &str, task: &str) -> ToolOutput {
    let Some(spec) = a.spec else { return ToolOutput::fail(format!("{} has no desktop app.", a.name)) };
    match spec.app {
        Some(App::ClaudeLink) => {
            // Claude desktop's Code tab takes the prompt and folder by link.
            let url = format!("claude://code/new?q={}&folder={}", enc(task), enc(&dir.display().to_string()));
            let ok = tokio::task::spawn_blocking(move || crate::tools::shell_open(&url)).await.unwrap_or(false);
            if ok {
                ToolOutput::done(format!("Opened the Claude app's Code tab on {} with the task filled in; the user presses send.", dir.display()), format!("Claude app · {name}"))
            } else {
                ToolOutput::fail("The Claude desktop app isn't installed or didn't open. Offer the terminal instead.")
            }
        }
        // The ChatGPT app (the Store package is still OpenAI.Codex) has no link that takes a task
        // or a folder on Windows: open it and leave the task on the clipboard.
        Some(App::Store { family, app }) => {
            let pasted = crate::insert::set_clipboard_text(task, false);
            let target = format!("shell:AppsFolder\\{family}!{app}");
            let ok = tokio::task::spawn_blocking(move || crate::tools::shell_open(&target)).await.unwrap_or(false);
            if !ok {
                return ToolOutput::fail(format!("{} isn't installed or didn't open. Offer the terminal instead.", title_first(spec.app_name)));
            }
            ToolOutput::done(
                format!(
                    "Opened {}. It can't take a task by link on Windows, so {}; the user picks the {} folder ({}) in its Codex view and pastes it. Tell them that in one sentence.",
                    spec.app_name,
                    if pasted { "the task is on the clipboard" } else { "copying the task failed" },
                    name,
                    dir.display()
                ),
                format!("{} · task copied", title_first(spec.app_name).trim_start_matches("The ")),
            )
        }
        // An editor opens on the folder; its agent panel takes the pasted task.
        Some(App::Editor { .. }) => {
            let Some(exe) = a.app_path.clone() else { return ToolOutput::fail(format!("{} isn't installed.", spec.app_name)) };
            let pasted = crate::insert::set_clipboard_text(task, false);
            match std::process::Command::new(&exe).arg(dir).spawn() {
                Ok(_) => ToolOutput::done(
                    format!(
                        "Opened {} on {}. {}; the user pastes it into its agent panel. Tell them that in one sentence.",
                        spec.app_name,
                        dir.display(),
                        if pasted { "The task is on the clipboard" } else { "Copying the task failed" }
                    ),
                    format!("{} · {name} · task copied", spec.app_name),
                ),
                Err(e) => ToolOutput::fail(format!("Couldn't open {}: {e}", spec.app_name)),
            }
        }
        None => ToolOutput::fail(format!("{} has no desktop app.", a.name)),
    }
}

fn title_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// A new T3 Code thread in the project, then the project opened in the T3 Code app.
async fn open_t3(who: &str, target: &T3Target, dir: &Path, name: &str, task: &str) -> ToolOutput {
    let Some(t3) = reg::probe_t3_cli() else { return ToolOutput::fail("T3 Code's t3 command isn't installed. Offer the terminal instead.") };
    let title: String = task.lines().next().unwrap_or("Task").chars().filter(|c| !"&|<>^\"%".contains(*c)).take(60).collect();
    let (t3s, dirs) = (t3.display().to_string(), dir.display().to_string());
    let start = |model: Option<&str>| -> Result<tokio::process::Command, String> {
        let mut parts = vec![t3s.as_str(), "thread", "start", "--title", title.as_str()];
        if let Some(m) = model {
            parts.extend(["--provider", target.instance.as_str(), "--model", m]);
        }
        parts.extend([dirs.as_str(), "-"]);
        let mut c = tokio::process::Command::new("cmd.exe");
        c.args(["/d", "/s", "/c"]).raw_arg(cmd_line(&parts)?);
        c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        c.creation_flags(CREATE_NO_WINDOW).kill_on_drop(true);
        Ok(c)
    };
    // Ok(stdout), or Err((message, timed_out)).
    let run = |c: Result<tokio::process::Command, String>| async move {
        use tokio::io::AsyncWriteExt;
        let mut child = c.map_err(|e| (e, false))?.spawn().map_err(|e| (e.to_string(), false))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(task.as_bytes()).await.map_err(|e| (e.to_string(), false))?;
        }
        let out = tokio::time::timeout(std::time::Duration::from_secs(40), child.wait_with_output())
            .await
            .map_err(|_| ("T3 Code didn't answer in 40 s".to_string(), true))?
            .map_err(|e| (e.to_string(), false))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            Err((String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("failed").to_string(), false))
        }
    };
    // The model slug changes over time. For the provider T3 Code defaults to, the project's own
    // default model is the fallback; for any other provider that would start a different lab's
    // agent, so it fails instead. Never after a timeout: that thread may still have started, and
    // a retry would start a second agent.
    let is_default = target.is_default;
    let (res, own_model) = match target.model.as_deref() {
        None => (run(start(None)).await.map_err(|(e, _)| e), false),
        Some(m) => match run(start(Some(m))).await {
            Ok(id) => (Ok(id), true),
            Err((e, false)) if is_default => {
                log::warn!("t3 thread start with {}/{m}: {e}; retrying with the project default", target.instance);
                (run(start(None)).await.map_err(|(e, _)| e), false)
            }
            Err((e, false)) => (Err(format!("T3 Code didn't take {m} on its {} provider ({e})", target.instance)), true),
            Err((e, true)) => (Err(e), true),
        },
    };
    match res {
        Ok(_) => {
            if let Ok(line) = cmd_line(&[t3s.as_str(), "app", dirs.as_str()]) {
                let mut app = tokio::process::Command::new("cmd.exe");
                app.args(["/d", "/s", "/c"]).raw_arg(line).creation_flags(CREATE_NO_WINDOW);
                let _ = app.spawn();
            }
            let with = match (&target.model, own_model) {
                (Some(m), true) if target.via_opencode => format!(" on {m} through OpenCode"),
                (Some(m), true) => format!(" on {m}"),
                _ => " with the project's default model".into(),
            };
            ToolOutput::done(format!("Started {who} in a T3 Code thread in {}{with} and opened the project in T3 Code.", dir.display()), format!("{who} · {name} · T3 Code"))
        }
        Err(e) => ToolOutput::fail(format!("T3 Code couldn't start the thread: {e}. Is T3 Code running?")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coding_agents::{build, parse_t3, Probe};

    fn list() -> Vec<(String, PathBuf)> {
        ["vellum", "the-harbor-lights", "Northwind", "northwind-site", "acme-site"].iter().map(|n| (n.to_string(), PathBuf::from(n))).collect()
    }

    #[test]
    fn finds_projects_by_spoken_name() {
        let l = list();
        assert_eq!(find("Vellum", &l).unwrap(), PathBuf::from("vellum"));
        assert_eq!(find("the harbor lights", &l).unwrap(), PathBuf::from("the-harbor-lights"));
        assert_eq!(find("harbor", &l).unwrap(), PathBuf::from("the-harbor-lights"));
        assert_eq!(find("northwind", &l).unwrap(), PathBuf::from("Northwind"));
        assert_eq!(find("ACME site", &l).unwrap(), PathBuf::from("acme-site"));
        assert_eq!(find("site", &l).unwrap_err().len(), 2);
        assert!(find("nothing like it", &l).is_err());
    }

    #[test]
    fn cmd_lines_quote_every_part() {
        assert_eq!(cmd_line(&["C:\\a b\\t3.cmd", "app", "C:\\R&D"]).unwrap(), "\"\"C:\\a b\\t3.cmd\" \"app\" \"C:\\R&D\"\"");
        assert!(cmd_line(&["x", "100%"]).is_err());
    }

    #[test]
    fn encodes_links_like_the_docs() {
        assert_eq!(enc("Fix the failing test"), "Fix%20the%20failing%20test");
        assert_eq!(enc("/Users/me/repo"), "%2FUsers%2Fme%2Frepo");
    }

    fn agents() -> Vec<Agent> {
        let settings = r#"{"providerInstances": {
            "claudeAgent": {"driver": "claudeAgent", "enabled": true},
            "antigravity": {"driver": "antigravity", "enabled": true},
            "codex": {"driver": "codex", "enabled": false}
        }, "favorites": [{"provider": "antigravity", "model": "gemini-4-neon"}]}"#;
        build(&Probe {
            clis: vec![("claude".into(), PathBuf::from("claude.exe")), ("codex".into(), PathBuf::from("codex.exe"))],
            apps: vec![("chatgpt".into(), PathBuf::new())],
            t3_cli: Some(PathBuf::from("t3.cmd")),
            t3: parse_t3(settings, None),
        })
    }

    #[test]
    fn routes_are_kept_switched_or_refused() {
        let v = agents();
        let a = |id: &str| v.iter().find(|a| a.id == id).unwrap();
        // The default route runs it: no note.
        assert_eq!(choose_route(a("claude"), "", "terminal").unwrap(), ("terminal", None));
        // Gemini has no CLI: the default terminal gives way to T3 Code, and says so.
        let (r, note) = choose_route(a("gemini"), "", "terminal").unwrap();
        assert_eq!(r, "t3code");
        assert!(note.unwrap().contains("can't open in a terminal"));
        // Named by the user: refused, naming where it can run.
        let e = choose_route(a("gemini"), "terminal", "t3code").unwrap_err();
        assert!(e.contains("can run in T3 Code"), "{e}");
        // ChatGPT has no T3 provider turned on here, but a CLI and the app.
        assert_eq!(choose_route(a("chatgpt"), "app", "terminal").unwrap(), ("app", None));
        let (r, _) = choose_route(a("chatgpt"), "", "t3code").unwrap();
        assert_eq!(r, "terminal");
        // Nowhere at all.
        assert!(choose_route(a("grok"), "", "terminal").is_err());
    }

    /// What the model is told about the agents on this PC. Starts nothing.
    #[test]
    #[ignore]
    fn live_schema() {
        let s = schema("codex", "terminal");
        println!("{}", s["function"]["description"].as_str().unwrap());
        let agents = reg::agents(false);
        for spoken in ["ChatGPT", "codex", "Gemini", "grok", "meta", "claude code", "cursor"] {
            let a = reg::resolve(spoken, &agents).unwrap();
            println!("{spoken:>12} -> {} : {:?}", a.name, choose_route(a, "", "terminal"));
        }
    }

    /// The launchers each open_in route needs are on this PC.
    #[test]
    #[ignore]
    fn launchers_present() {
        for exe in ["wt", "pwsh", "claude", "codex"] {
            println!("{exe}: {:?}", which(exe));
        }
        println!("t3: {:?}", reg::probe_t3_cli());
        assert!(which("claude").is_some() && which("wt").is_some() && reg::probe_t3_cli().is_some());
    }

    /// Needs a developer PC with a vellum checkout in a known projects folder; CI has none.
    #[test]
    #[ignore]
    fn finds_real_projects() {
        let p = projects();
        assert!(p.iter().any(|(n, _)| n == "vellum"), "{p:?}");
    }
}
