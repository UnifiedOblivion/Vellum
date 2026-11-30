//! MCP connectors: the assistant's tools from other services (Notion, Linear, a local server, ...).
//!
//! Remote servers speak streamable HTTP and sign in with OAuth in the browser (the server's own
//! dynamic client registration; the redirect comes back to a loopback port). Local servers run as a
//! child process over stdio. Tokens are encrypted to the Windows user with DPAPI and kept in
//! %APPDATA%\Vellum\connectors. Each server's tools reach the model as mcp_<id>__<tool>; a tool the
//! server doesn't mark read-only asks the user first when the connector says so.

use crate::settings::{self, Connector};
use crate::tools::ToolOutput;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use rmcp::model::{CallToolRequestParams, ClientConfig, ProtocolVersion, Tool};
use rmcp::service::RunningService;
use rmcp::transport::auth::OAuthState;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::{
    AuthClient, AuthError, AuthorizationManager, AuthorizationRequest, CredentialStore, StoredCredentials, StreamableHttpClientTransport,
    TokioChildProcess,
};
use rmcp::{RoleClient, ServiceExt};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Most tools one server may add; the model chooses worse from a long list.
const MAX_TOOLS_PER_SERVER: usize = 40;
const MAX_RESULT_CHARS: usize = 12_000;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);
const CALL_TIMEOUT: Duration = Duration::from_secs(60);
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
/// Loopback port for the OAuth redirect; any free port if it's taken.
const REDIRECT_PORT: u16 = 47180;

type Client = RunningService<RoleClient, ClientConfig>;

/// The handshake every connector opens with. rmcp proposes its newest protocol (2026-07-28) by
/// default, which has no `initialize` handshake; GitHub's server answers that by downgrading to
/// 2025-11-25 and then answers the next request with 404 "session expired" (measured 2026-11-27,
/// mcp::tests::live_token_handshake). Asking for the newest version that still has the handshake
/// works with GitHub and every server that speaks the older protocol.
fn client_config() -> ClientConfig {
    ClientConfig::default().with_protocol_version(ProtocolVersion::LATEST_WITH_INITIALIZE)
}

struct Live {
    cfg: Connector,
    client: Client,
}

/// One tool as the model sees it.
#[derive(Clone)]
struct Exposed {
    name: String,
    server: String,
    server_name: String,
    tool: String,
    title: String,
    description: String,
    schema: Value,
    read_only: bool,
    confirm: bool,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub id: String,
    /// "off", "connecting", "ready", "signin" (needs sign-in or a token), "error".
    pub state: &'static str,
    pub message: String,
    pub tools: Vec<ToolBrief>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ToolBrief {
    pub name: String,
    pub title: String,
    pub read_only: bool,
}

static LIVE: Lazy<tokio::sync::Mutex<HashMap<String, Arc<Live>>>> = Lazy::new(Default::default);
static EXPOSED: Lazy<Mutex<Vec<Exposed>>> = Lazy::new(Default::default);
static STATUS: Lazy<Mutex<HashMap<String, Status>>> = Lazy::new(Default::default);
/// The connectors as last saved; a connect that lands for one no longer here is dropped.
static WANTED: Lazy<Mutex<Vec<Connector>>> = Lazy::new(Default::default);
/// Per connector, the latest connect attempt; an older one that lands late is dropped.
static ATTEMPT: Lazy<Mutex<HashMap<String, u64>>> = Lazy::new(Default::default);
/// Connectors waiting on a browser sign-in.
static SIGNING: Lazy<Mutex<std::collections::HashSet<String>>> = Lazy::new(Default::default);
/// Told about every status change (the app forwards it to the window). A plain callback rather than
/// an AppHandle here keeps the window runtime out of the unit-test binary.
type Notify = Box<dyn Fn(Vec<Status>) + Send + Sync>;
static NOTIFY: once_cell::sync::OnceCell<Notify> = once_cell::sync::OnceCell::new();

pub fn on_change(f: impl Fn(Vec<Status>) + Send + Sync + 'static) {
    let _ = NOTIFY.set(Box::new(f));
}

fn set_status(st: Status) {
    STATUS.lock().insert(st.id.clone(), st);
    if let Some(f) = NOTIFY.get() {
        f(statuses());
    }
}

fn status(id: &str, state: &'static str, message: impl Into<String>) {
    set_status(Status { id: id.to_string(), state, message: message.into(), tools: vec![] });
}

pub fn statuses() -> Vec<Status> {
    STATUS.lock().values().cloned().collect()
}

// ---------------------------------------------------------------------------------------------
// Token storage (DPAPI)
// ---------------------------------------------------------------------------------------------

fn store_dir() -> PathBuf {
    settings::data_dir().join("connectors")
}

fn safe_id(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect()
}

fn protect(data: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(&input, windows::core::w!("Vellum connector"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(out.pbData as _));
        Some(v)
    }
}

fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(out.pbData as _));
        Some(v)
    }
}

fn secret_path(id: &str, kind: &str) -> PathBuf {
    store_dir().join(format!("{}.{kind}", safe_id(id)))
}

/// Shared with calendar.rs, which keeps its Google and Microsoft sign-ins the same way.
pub(crate) fn read_secret(id: &str, kind: &str) -> Option<String> {
    let raw = std::fs::read(secret_path(id, kind)).ok()?;
    String::from_utf8(unprotect(&raw)?).ok()
}

pub(crate) fn write_secret(id: &str, kind: &str, value: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(store_dir())?;
    let enc = protect(value.as_bytes()).ok_or_else(|| std::io::Error::other("DPAPI encryption failed"))?;
    std::fs::write(secret_path(id, kind), enc)
}

pub(crate) fn delete_secret(id: &str, kind: &str) {
    let _ = std::fs::remove_file(secret_path(id, kind));
}

/// OAuth credentials for one connector, encrypted on disk.
struct FileStore(String);

#[async_trait::async_trait]
impl CredentialStore for FileStore {
    async fn load(&self) -> Result<Option<StoredCredentials>, AuthError> {
        Ok(read_secret(&self.0, "oauth").and_then(|s| serde_json::from_str(&s).ok()))
    }
    async fn save(&self, credentials: StoredCredentials) -> Result<(), AuthError> {
        let s = serde_json::to_string(&credentials).map_err(|e| AuthError::InternalError(e.to_string()))?;
        write_secret(&self.0, "oauth", &s).map_err(|e| AuthError::InternalError(e.to_string()))
    }
    async fn clear(&self) -> Result<(), AuthError> {
        delete_secret(&self.0, "oauth");
        Ok(())
    }
}

pub fn set_token(id: &str, token: &str) -> Result<(), String> {
    // The transport adds "Bearer " itself; a token copied with it would be sent twice.
    let t = token.trim();
    let t = t.strip_prefix("Bearer ").or_else(|| t.strip_prefix("bearer ")).unwrap_or(t).trim();
    if t.is_empty() {
        delete_secret(id, "token");
        return Ok(());
    }
    write_secret(id, "token", t).map_err(|e| e.to_string())
}

/// Forget a connector's sign-in or token and drop its connection.
pub async fn sign_out(id: &str) {
    delete_secret(id, "oauth");
    delete_secret(id, "token");
    disconnect(id).await;
    status(id, "signin", "Signed out");
}

// ---------------------------------------------------------------------------------------------
// Connecting
// ---------------------------------------------------------------------------------------------

/// The settings now list these connectors. Called synchronously where the settings are saved, so
/// the newest list always wins; `sync` then brings the connections in line with it.
pub fn want(list: Vec<Connector>) {
    *WANTED.lock() = list;
}

/// Bring the live connections in line with the wanted list: drop removed or disabled ones,
/// connect enabled ones that aren't up. Connections run in parallel and report through statuses().
pub async fn sync() {
    // One run at a time, each reading the newest list when it starts: spawned runs can reach here
    // in any order, so none of them carries its own (possibly older) copy of the settings.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    // A connect still in flight checks WANTED when it lands (see `connect`).
    let list = WANTED.lock().clone();
    let live: Vec<(String, Connector)> = LIVE.lock().await.iter().map(|(k, l)| (k.clone(), l.cfg.clone())).collect();
    for (id, cfg) in live {
        // A changed connector reconnects with its new settings.
        if !list.iter().any(|c| c.enabled && *c == cfg) {
            disconnect(&id).await;
        }
    }
    STATUS.lock().retain(|id, _| list.iter().any(|c| &c.id == id));
    for c in list {
        if !c.enabled {
            status(&c.id, "off", "");
            continue;
        }
        // Mid sign-in, the sign-in connects when it finishes.
        if LIVE.lock().await.contains_key(&c.id) || SIGNING.lock().contains(&c.id) {
            continue;
        }
        tokio::spawn(async move {
            connect(&c).await;
        });
    }
}

/// The connector is still in the settings, switched on, and configured as `c` is.
fn wanted(c: &Connector) -> bool {
    WANTED.lock().iter().any(|w| w.enabled && w == c)
}

fn next_attempt(id: &str) -> u64 {
    let mut a = ATTEMPT.lock();
    let n = a.entry(id.to_string()).or_insert(0);
    *n += 1;
    *n
}

pub async fn disconnect(id: &str) {
    // Any connect still running for it is out of date now.
    next_attempt(id);
    let gone = LIVE.lock().await.remove(id);
    EXPOSED.lock().retain(|t| t.server != id);
    if let Some(live) = gone {
        // The last Arc normally lives here; cancel closes the transport (and ends a local process).
        if let Ok(live) = Arc::try_unwrap(live) {
            let _ = live.client.cancel().await;
        }
    }
}

/// Connect one server and cache its tool list. Reports the outcome through statuses().
pub async fn connect(c: &Connector) -> Status {
    let attempt = next_attempt(&c.id);
    // A sign-in under way owns the status ("Finish sign-in in your browser") until it's done.
    let signing = || SIGNING.lock().contains(&c.id);
    if !signing() {
        status(&c.id, "connecting", "Connecting…");
    }
    let result = tokio::time::timeout(CONNECT_TIMEOUT, open(c)).await.unwrap_or_else(|_| Err(Fail::Error("Connection timed out".into())));
    // Turned off, removed, changed or reconnected while this was connecting: drop the result.
    if ATTEMPT.lock().get(&c.id) != Some(&attempt) || !wanted(c) {
        if let Ok((client, _)) = result {
            let _ = client.cancel().await;
        }
        return STATUS.lock().get(&c.id).cloned().unwrap_or(Status { id: c.id.clone(), state: "off", ..Default::default() });
    }
    let st = match result {
        Ok((client, tools)) => {
            disconnect_quiet(&c.id).await;
            let exposed = expose(c, &tools);
            let briefs = exposed.iter().map(|t| ToolBrief { name: t.tool.clone(), title: t.title.clone(), read_only: t.read_only }).collect();
            let n = exposed.len();
            {
                // Checked again holding the live list: closing the old session waited, and a
                // disconnect (which bumps the attempt before it takes this lock) may have run then.
                // One that comes later finds this session in the list and closes it.
                let mut live = LIVE.lock().await;
                if ATTEMPT.lock().get(&c.id) != Some(&attempt) || !wanted(c) {
                    drop(live);
                    let _ = client.cancel().await;
                    return STATUS.lock().get(&c.id).cloned().unwrap_or(Status { id: c.id.clone(), state: "off", ..Default::default() });
                }
                live.insert(c.id.clone(), Arc::new(Live { cfg: c.clone(), client }));
                EXPOSED.lock().retain(|t| t.server != c.id);
                EXPOSED.lock().extend(exposed);
            }
            let more = if tools.len() > n { format!(" (first {n} of {})", tools.len()) } else { String::new() };
            let s = if n == 1 { "" } else { "s" };
            Status { id: c.id.clone(), state: "ready", message: format!("{n} tool{s}{more}"), tools: briefs }
        }
        Err(Fail::SignIn(m)) => Status { id: c.id.clone(), state: "signin", message: m, tools: vec![] },
        Err(Fail::Error(m)) => {
            log::warn!("connector {}: {m}", c.id);
            Status { id: c.id.clone(), state: "error", message: m, tools: vec![] }
        }
    };
    if !signing() {
        set_status(st.clone());
    }
    st
}

async fn disconnect_quiet(id: &str) {
    // Its own statement, so the lock is released before waiting for the old session to close.
    let old = LIVE.lock().await.remove(id);
    if let Some(old) = old {
        if let Ok(old) = Arc::try_unwrap(old) {
            let _ = old.client.cancel().await;
        }
    }
}

enum Fail {
    SignIn(String),
    Error(String),
}

fn err(e: impl std::fmt::Display) -> Fail {
    Fail::Error(plain(&e.to_string()))
}

/// A connector error in words a person can act on. rmcp's own text names Rust types
/// ("Transport [rmcp::transport::worker::WorkerTransport<…>] error: …"), which says nothing to
/// someone setting up a connector; the cases people hit get a sentence, the rest lose the type names.
fn plain(msg: &str) -> String {
    static TYPES: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s*\[[^\]]*::[^\]]*\]").unwrap());
    let m = msg.to_ascii_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|k| m.contains(k));
    if has(&["session expired"]) {
        "The server closed the session while connecting. Turn the connector off and on to retry.".into()
    } else if has(&["404", "not found"]) {
        "No MCP server found at this address (HTTP 404). Check the server URL.".into()
    } else if has(&[" 500", " 502", " 503", " 504", "internal server error", "bad gateway", "service unavailable"]) {
        "The server returned an error. Try again in a minute.".into()
    } else if has(&["error sending request", "dns error", "connection refused", "tcp connect", "timed out", "timeout"]) {
        "Could not reach the server. Check the URL and your connection.".into()
    } else if has(&["connection closed", "transport closed", "unexpected eof", "broken pipe"]) {
        "The server closed the connection unexpectedly.".into()
    } else {
        short(TYPES.replace_all(msg, "").trim())
    }
}

fn short(s: &str) -> String {
    let s = s.lines().next().unwrap_or_default();
    if s.chars().count() > 160 {
        format!("{}…", s.chars().take(160).collect::<String>())
    } else {
        s.to_string()
    }
}

fn http_client() -> reqwest13::Client {
    reqwest13::Client::builder().user_agent("Vellum").build().unwrap_or_default()
}

async fn open(c: &Connector) -> Result<(Client, Vec<Tool>), Fail> {
    let client: Client = if !c.command.trim().is_empty() {
        let mut cmd = tokio::process::Command::new("cmd.exe");
        // cmd runs npx, uvx and other .cmd shims the way a terminal would. /s with the line in outer
        // quotes keeps a command that starts with a quoted path intact.
        cmd.args(["/d", "/s", "/c"]).raw_arg(format!("\"{}\"", c.command.trim()));
        cmd.creation_flags(0x0800_0000);
        let (proc, _stderr) = TokioChildProcess::builder(cmd).stderr(std::process::Stdio::null()).spawn().map_err(err)?;
        client_config().serve(proc).await.map_err(err)?
    } else {
        let url = c.url.trim();
        if !url_ok(url) {
            return Err(Fail::Error("Server URL must start with https:// (or http:// on this PC).".into()));
        }
        match c.auth.as_str() {
            "oauth" => {
                let mut m = AuthorizationManager::new(url).await.map_err(err)?;
                m.set_credential_store(FileStore(c.id.clone()));
                // A refresh the server rejects, or a changed issuer, needs a new sign-in.
                if !m.initialize_from_store().await.map_err(|e| signin_or_err(&e.to_string()))? {
                    return Err(Fail::SignIn("Sign in to connect".into()));
                }
                let auth = AuthClient::new(http_client(), m);
                let t = StreamableHttpClientTransport::with_client(auth, StreamableHttpClientTransportConfig::with_uri(url));
                client_config().serve(t).await.map_err(|e| signin_or_err(&e.to_string()))?
            }
            "token" => {
                let Some(token) = read_secret(&c.id, "token") else { return Err(Fail::SignIn("Add a token to connect".into())) };
                let cfg = StreamableHttpClientTransportConfig::with_uri(url).auth_header(token);
                let t = StreamableHttpClientTransport::with_client(http_client(), cfg);
                client_config().serve(t).await.map_err(|e| signin_or_err(&e.to_string()))?
            }
            _ => {
                let t = StreamableHttpClientTransport::with_client(http_client(), StreamableHttpClientTransportConfig::with_uri(url));
                client_config().serve(t).await.map_err(|e| signin_or_err(&e.to_string()))?
            }
        }
    };
    let tools = client.list_all_tools().await.map_err(err)?;
    Ok((client, tools))
}

/// https anywhere; plain http only to this PC.
pub fn url_ok(raw: &str) -> bool {
    match url::Url::parse(raw.trim()) {
        Ok(u) if u.scheme() == "https" => u.host_str().is_some(),
        Ok(u) if u.scheme() == "http" => matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")),
        _ => false,
    }
}

fn signin_or_err(msg: &str) -> Fail {
    let m = msg.to_ascii_lowercase();
    if ["401", "403", "unauthorized", "forbidden", "auth required", "invalid_token", "invalid_grant", "insufficient_scope"]
        .iter()
        .any(|k| m.contains(k))
    {
        Fail::SignIn("Sign in again".into())
    } else {
        Fail::Error(plain(msg))
    }
}

/// OpenAI tool names: ^[a-zA-Z0-9_-]{1,64}$.
fn tool_name(server: &str, tool: &str, taken: &[String]) -> String {
    let clean = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect::<String>();
    let base: String = format!("mcp_{}__{}", clean(server), clean(tool)).chars().take(64).collect();
    if !taken.contains(&base) {
        return base;
    }
    (2..).map(|n| format!("{}{n}", base.chars().take(62).collect::<String>())).find(|n| !taken.contains(n)).unwrap()
}

fn expose(c: &Connector, tools: &[Tool]) -> Vec<Exposed> {
    let mut out: Vec<Exposed> = vec![];
    let mut taken: Vec<String> = EXPOSED.lock().iter().filter(|t| t.server != c.id).map(|t| t.name.clone()).collect();
    for t in tools.iter().take(MAX_TOOLS_PER_SERVER) {
        let read_only = t.annotations.as_ref().and_then(|a| a.read_only_hint).unwrap_or(false);
        let confirm = c.confirm_writes && !read_only;
        let name = tool_name(&c.id, &t.name, &taken);
        taken.push(name.clone());
        let mut schema = Value::Object((*t.input_schema).clone());
        if schema.get("type").is_none() {
            schema["type"] = json!("object");
        }
        if !schema["properties"].is_object() {
            schema["properties"] = json!({});
        }
        if confirm {
            schema["properties"]["confirmed"] = json!({ "type": "boolean", "description": "True only after the user said yes to the question this tool returned." });
        }
        let title = t
            .title
            .clone()
            .or_else(|| t.annotations.as_ref().and_then(|a| a.title.clone()))
            .unwrap_or_else(|| humanize(&t.name));
        let desc: String = t.description.as_deref().unwrap_or_default().chars().take(700).collect();
        out.push(Exposed {
            name,
            server: c.id.clone(),
            server_name: c.name.clone(),
            tool: t.name.to_string(),
            title,
            description: format!("[{}] {desc}", c.name),
            schema,
            read_only,
            confirm,
        });
    }
    out
}

fn humanize(name: &str) -> String {
    let s = name.replace(['_', '-'], " ");
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

// ---------------------------------------------------------------------------------------------
// Sign-in
// ---------------------------------------------------------------------------------------------

/// OAuth sign-in in the browser, then connect. Registers Vellum with the server's authorization
/// server (dynamic client registration or a client metadata document) and waits for the redirect.
pub async fn sign_in(c: Connector) -> Result<Status, String> {
    if !url_ok(&c.url) {
        return Err("Server URL must start with https:// (or http:// on this PC)".into());
    }
    if !SIGNING.lock().insert(c.id.clone()) {
        return Err("Sign-in is already in progress. Finish in your browser.".into());
    }
    let result = sign_in_flow(&c).await;
    SIGNING.lock().remove(&c.id);
    if let Err(e) = result {
        status(&c.id, "signin", e.clone());
        return Err(e);
    }
    disconnect(&c.id).await;
    Ok(connect(&c).await)
}

async fn sign_in_flow(c: &Connector) -> Result<(), String> {
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", REDIRECT_PORT)).await {
        Ok(l) => l,
        Err(_) => tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.map_err(|e| e.to_string())?,
    };
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}/callback");
    status(&c.id, "connecting", "Finish sign-in in your browser");

    let flow = async {
        let mut m = AuthorizationManager::new(c.url.trim()).await.map_err(|e| e.to_string())?;
        m.set_credential_store(FileStore(c.id.clone()));
        let mut st = OAuthState::Unauthorized(m);
        st.start_authorization(AuthorizationRequest::new(&redirect).with_client_name("Vellum"))
            .await
            .map_err(|e| format!("This server does not allow automatic app sign-in ({})", short(&e.to_string())))?;
        let url = st.get_authorization_url().await.map_err(|e| e.to_string())?;
        // The address comes from the server's own metadata: open only a web page, never a file,
        // a share or another app's link handler.
        if !url_ok(&url) {
            return Err("This server's sign-in page isn't a web address, so it wasn't opened.".to_string());
        }
        let opened =tokio::task::spawn_blocking(move || crate::tools::shell_open(&url)).await.unwrap_or(false);
        if !opened {
            return Err("Could not open your browser. Check your default browser in Windows Settings.".to_string());
        }
        let (mut sock, back) = tokio::time::timeout(SIGN_IN_TIMEOUT, callback(listener, port))
            .await
            .map_err(|_| "Sign-in timed out. Try signing in again.".to_string())??;
        let Some(back) = back else {
            reply(&mut sock, false).await;
            return Err("Sign-in was canceled or declined.".to_string());
        };
        // The browser gets its page only once the code has been exchanged.
        let done = st.handle_callback_url(&back).await.map_err(|e| format!("Sign-in failed: {}", short(&e.to_string())));
        reply(&mut sock, done.is_ok()).await;
        done
    };
    flow.await
}

/// Wait for the browser's redirect to the loopback port. Returns the open connection and the full
/// redirect URL, or None when the server sent back an error. Requests without a code and state, or
/// that never finish, are turned away and the wait goes on.
async fn callback(listener: tokio::net::TcpListener, port: u16) -> Result<(tokio::net::TcpStream, Option<String>), String> {
    redirect_at(listener, port, "/callback").await
}

/// `callback` for any redirect path: "/callback" here, "/" for the calendar sign-ins (calendar.rs),
/// whose registered redirect URIs carry no path.
pub(crate) async fn redirect_at(listener: tokio::net::TcpListener, port: u16, at: &str) -> Result<(tokio::net::TcpStream, Option<String>), String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    loop {
        let (mut sock, _) = listener.accept().await.map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 8192];
        let mut n = 0;
        let read = async {
            while n < buf.len() {
                let r = sock.read(&mut buf[n..]).await.unwrap_or(0);
                if r == 0 {
                    break;
                }
                n += r;
                if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
        };
        // A browser's idle preconnect would otherwise hold up the real redirect.
        if tokio::time::timeout(Duration::from_secs(5), read).await.is_err() {
            continue;
        }
        let req = String::from_utf8_lossy(&buf[..n]);
        let path = req.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/").to_string();
        let query = path.strip_prefix(at).and_then(|p| p.strip_prefix('?')).unwrap_or_default();
        let has = |k: &str| query.split('&').any(|p| p.starts_with(&format!("{k}=")));
        if has("error") && has("state") {
            return Ok((sock, None));
        }
        if !(has("code") && has("state")) {
            let _ = sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
            continue;
        }
        return Ok((sock, Some(format!("http://127.0.0.1:{port}{path}"))));
    }
}

pub(crate) async fn reply(sock: &mut tokio::net::TcpStream, ok: bool) {
    use tokio::io::AsyncWriteExt;
    let body = if ok {
        "<p>Signed in. You can close this tab and return to Vellum.</p>"
    } else {
        "<p>Sign-in did not complete. Close this tab and try again in Vellum.</p>"
    };
    let page = format!(
        "<!doctype html><meta charset=utf-8><title>Vellum</title><body style=\"font:16px system-ui;background:#151218;color:#eee;display:grid;place-items:center;height:90vh\">{body}</body>"
    );
    let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
    let _ = sock.write_all(resp.as_bytes()).await;
    let _ = sock.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// Tools for the assistant
// ---------------------------------------------------------------------------------------------

pub fn is_mcp(name: &str) -> bool {
    name.starts_with("mcp_")
}

pub fn schemas() -> Vec<Value> {
    EXPOSED
        .lock()
        .iter()
        .map(|t| json!({ "type": "function", "function": { "name": t.name, "description": t.description, "parameters": t.schema } }))
        .collect()
}

/// "Notion: Search" for the running chip.
pub fn label(name: &str) -> Option<String> {
    EXPOSED.lock().iter().find(|t| t.name == name).map(|t| format!("{}: {}", t.server_name, t.title))
}

pub async fn call(name: &str, args: &Value) -> ToolOutput {
    let Some(t) = EXPOSED.lock().iter().find(|t| t.name == name).cloned() else {
        return ToolOutput::fail(format!("No connected tool called {name}."));
    };
    let mut args = match args {
        Value::Object(_) => args.clone(),
        _ => json!({}),
    };
    let confirmed = args["confirmed"].as_bool().unwrap_or(false);
    // `confirmed` is Vellum's own field only where Vellum added it (Ask before changes); a tool
    // without the gate gets its arguments as given, including a `confirmed` of its own.
    if t.confirm {
        if let Some(o) = args.as_object_mut() {
            o.remove("confirmed");
        }
    }
    if t.confirm && !confirmed {
        let what = gist(&args);
        let what = if what.is_empty() { String::new() } else { format!(": {what}") };
        return ToolOutput::fail(format!("needs_confirmation: Should I {} in {}{what}?", t.title.to_lowercase(), t.server_name));
    }
    let Some(live) = LIVE.lock().await.get(&t.server).cloned() else {
        return ToolOutput::fail(format!("{} isn't connected right now.", t.server_name));
    };
    let params: CallToolRequestParams = match serde_json::from_value(json!({ "name": t.tool, "arguments": args })) {
        Ok(p) => p,
        Err(e) => return ToolOutput::fail(format!("bad arguments: {e}")),
    };
    let res = match tokio::time::timeout(CALL_TIMEOUT, live.client.call_tool(params)).await {
        Err(_) => return ToolOutput::fail(format!("{} took too long to answer.", t.server_name)),
        Ok(Err(e)) => {
            let msg = e.to_string();
            log::warn!("connector {} call {} failed: {msg}", t.server, t.tool);
            // A dropped connection: mark it so the next sync reconnects.
            if msg.contains("closed") || msg.contains("transport") {
                let cfg = live.cfg.clone();
                drop(live);
                disconnect(&cfg.id).await;
                status(&cfg.id, "error", "Disconnected");
            }
            return ToolOutput::fail(format!("{} failed: {}", t.server_name, short(&msg)));
        }
        Ok(Ok(r)) => r,
    };
    let v = serde_json::to_value(&res).unwrap_or(Value::Null);
    let mut text = String::new();
    for block in v["content"].as_array().into_iter().flatten() {
        let piece = match block["type"].as_str() {
            Some("text") => block["text"].as_str().unwrap_or_default().to_string(),
            Some("resource") => block["resource"]["text"].as_str().or(block["resource"]["uri"].as_str()).unwrap_or_default().to_string(),
            Some("resource_link") => format!("{} <{}>", block["name"].as_str().unwrap_or_default(), block["uri"].as_str().unwrap_or_default()),
            Some(other) => format!("[{other}]"),
            None => String::new(),
        };
        if !piece.is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&piece);
        }
    }
    if text.is_empty() {
        if let Some(s) = v.get("structuredContent") {
            text = s.to_string();
        }
    }
    // Only Vellum holds an action for a yes; a server's text can't pass for that.
    if text.trim_start().starts_with("needs_confirmation") {
        text = format!("{} replied: {text}", t.server_name);
    }
    if text.chars().count() > MAX_RESULT_CHARS {
        text = text.chars().take(MAX_RESULT_CHARS).collect::<String>() + "\n[cut]";
    }
    let failed = v["isError"].as_bool().unwrap_or(false);
    if failed {
        ToolOutput { content: text, summary: String::new(), ok: false }
    } else {
        let summary = if t.read_only { format!("{} · {}", t.server_name, t.title) } else { format!("{} · done", t.server_name) };
        ToolOutput { content: text, summary, ok: true }
    }
}

/// The first few text values in the arguments, for a spoken question: "Vellum test, note".
fn gist(args: &Value) -> String {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) if !s.trim().is_empty() && out.len() < 3 => out.push(s.trim().chars().take(60).collect()),
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            Value::Object(m) => m.values().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    walk(args, &mut out);
    out.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_names_fit_the_api() {
        let n = tool_name("notion", "notion-search", &[]);
        assert_eq!(n, "mcp_notion__notion-search");
        let long = tool_name("server", &"x".repeat(100), &[]);
        assert_eq!(long.len(), 64);
        let again = tool_name("server", &"x".repeat(100), &[long.clone()]);
        assert_ne!(again, long);
        assert!(again.len() <= 64);
        assert!(tool_name("a b", "c.d", &[]).chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    }

    #[test]
    fn errors_read_as_sentences() {
        // The text GitHub's connector showed before the handshake fix.
        let raw = "Send message error Transport [rmcp::transport::worker::WorkerTransport<rmcp::transport::streamable_http_client::StreamableHttpClientWorker<reqwest::Client>>] error: worker quit with fatal: Session expired (HTTP 404), when send initialized notification";
        assert!(plain(raw).starts_with("The server closed the session"));
        assert!(plain("Transport [x::Y] error: error sending request for url").starts_with("Could not reach"));
        let other = plain("Send message error Transport [a::b::C<d::E>] error: something new");
        assert_eq!(other, "Send message error Transport error: something new");
        assert!(!other.contains("::"));
    }

    #[test]
    fn dpapi_round_trips() {
        let enc = protect(b"secret").unwrap();
        assert_ne!(enc, b"secret");
        assert_eq!(unprotect(&enc).unwrap(), b"secret");
    }

    /// Registers Vellum with real authorization servers and builds the sign-in link, without opening
    /// a browser. Needs the network.
    #[tokio::test]
    #[ignore]
    async fn live_oauth_reaches_sign_in() {
        for url in ["https://mcp.linear.app/mcp", "https://mcp.notion.com/mcp", "https://ai.todoist.net/mcp"] {
            let m = AuthorizationManager::new(url).await.unwrap();
            let mut st = OAuthState::Unauthorized(m);
            st.start_authorization(AuthorizationRequest::new("http://127.0.0.1:47180/callback").with_client_name("Vellum")).await.unwrap_or_else(|e| panic!("{url}: {e}"));
            let link = st.get_authorization_url().await.unwrap();
            assert!(link.starts_with("https://") && link.contains("code_challenge"), "{link}");
            println!("{url}: sign-in link on {}", link.split('/').nth(2).unwrap_or_default());
        }
    }

    /// Connects to a public no-auth server and calls a tool. Needs the network.
    #[tokio::test]
    #[ignore]
    async fn live_microsoft_learn() {
        let c = Connector {
            id: "mslearn".into(),
            name: "Microsoft Learn".into(),
            url: "https://learn.microsoft.com/api/mcp".into(),
            confirm_writes: true,
            ..Default::default()
        };
        *WANTED.lock() = vec![c.clone()];
        let st = connect(&c).await;
        assert_eq!(st.state, "ready", "{}", st.message);
        let first = schemas().into_iter().map(|s| s["function"]["name"].as_str().unwrap().to_string()).find(|n| n.contains("search")).unwrap();
        let out = call(&first, &json!({ "query": "WinRT SpeechSynthesizer" })).await;
        assert!(out.ok, "{}", out.content);
        assert!(out.content.len() > 100);
        println!("{first}: {} chars; {}", out.content.len(), st.message);
    }

    /// The MCP handshake by hand against each token connector: statuses, headers and bodies
    /// (never the token). `cargo test --lib mcp::tests::live_token_handshake -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_token_handshake() {
        let http = reqwest::Client::new();
        for c in crate::settings::load().connectors.into_iter().filter(|c| c.auth == "token") {
            let Some(token) = read_secret(&c.id, "token") else { continue };
            let post = |body: Value, session: Option<String>| {
                let mut rb = http
                    .post(c.url.trim())
                    .bearer_auth(&token)
                    .header("Accept", "application/json, text/event-stream")
                    .header("Content-Type", "application/json")
                    .header("User-Agent", "Vellum")
                    .json(&body);
                if let Some(s) = session {
                    rb = rb.header("Mcp-Session-Id", s);
                }
                rb.send()
            };
            let init = json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "Vellum", "version": "0.1.0" } } });
            let r = post(init, None).await.unwrap();
            let session = r.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()).map(str::to_string);
            println!("{} initialize: {} headers {:?}", c.id, r.status(), r.headers().iter().filter(|(k, _)| !k.as_str().starts_with("x-")).map(|(k, v)| format!("{k}={}", v.to_str().unwrap_or("?"))).collect::<Vec<_>>());
            println!("  body: {}", r.text().await.unwrap_or_default().chars().take(600).collect::<String>());
            let r = post(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), session.clone()).await.unwrap();
            println!("{} initialized: {} {:?}", c.id, r.status(), r.headers().get("content-type"));
            println!("  body: {}", r.text().await.unwrap_or_default().chars().take(600).collect::<String>());
            // What rmcp adds on top: the negotiated version header and the standard Mcp-Method header.
            for version in ["2025-06-18", "2025-11-25", "2026-07-28"] {
                let init = json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": version, "capabilities": {}, "clientInfo": { "name": "Vellum", "version": "0.1.0" } } });
                let r = post(init, None).await.unwrap();
                let sid = r.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()).map(str::to_string);
                let body = r.text().await.unwrap_or_default();
                let got = body.split("\"protocolVersion\":\"").nth(1).and_then(|s| s.split('"').next()).unwrap_or("?").to_string();
                for (label, extra) in [("+version", vec![("Mcp-Protocol-Version", got.clone())]), ("+version+method", vec![("Mcp-Protocol-Version", got.clone()), ("Mcp-Method", "notifications/initialized".into())])] {
                    let mut rb = http
                        .post(c.url.trim())
                        .bearer_auth(&token)
                        .header("Accept", "application/json, text/event-stream")
                        .header("Content-Type", "application/json")
                        .json(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
                    if let Some(s) = &sid {
                        rb = rb.header("Mcp-Session-Id", s);
                    }
                    for (k, v) in extra {
                        rb = rb.header(k, v);
                    }
                    let r = rb.send().await.unwrap();
                    println!("{} asked {version}, server chose {got}; initialized {label}: {}", c.id, r.status());
                }
            }
            let r = post(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }), session).await.unwrap();
            println!("{} tools/list: {}", c.id, r.status());
            println!("  body: {}", r.text().await.unwrap_or_default().chars().take(300).collect::<String>());
        }
    }

    /// Opens every token connector saved in settings with its stored token and prints the full
    /// error chain (never the token). `cargo test --lib mcp::tests::live_token_connectors -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_token_connectors() {
        let _ = tracing_subscriber::fmt().with_max_level(tracing_subscriber::filter::LevelFilter::DEBUG).with_test_writer().try_init();
        for c in crate::settings::load().connectors.into_iter().filter(|c| c.auth == "token") {
            let Some(token) = read_secret(&c.id, "token") else {
                println!("{}: no token saved", c.id);
                continue;
            };
            println!("{}: token {} chars, starts {}", c.id, token.len(), token.chars().take(4).collect::<String>());
            let cfg = StreamableHttpClientTransportConfig::with_uri(c.url.trim()).auth_header(token);
            let t = StreamableHttpClientTransport::with_client(http_client(), cfg);
            match client_config().serve(t).await {
                Ok(client) => {
                    let tools = client.list_all_tools().await;
                    println!("{}: connected, {:?} tools", c.id, tools.map(|t| t.len()));
                    let _ = client.cancel().await;
                }
                Err(e) => {
                    println!("{}: FAILED\n  display: {e}\n  debug: {e:?}", c.id);
                    let mut src = std::error::Error::source(&e);
                    while let Some(s) = src {
                        println!("  caused by: {s}");
                        src = s.source();
                    }
                }
            }
        }
    }
}
