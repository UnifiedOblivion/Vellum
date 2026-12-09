//! OpenRouter client: speech-to-text and the cleanup / command / ask LLM calls.
//!
//! One shared HTTP/2 client keeps TLS connections alive, and `prewarm` opens the connection
//! when the hotkey goes down, so the upload starts on a hot socket when the key is released.

use base64::Engine;
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const BASE: &str = "https://openrouter.ai/api/v1";
const REFERER: &str = "https://github.com/UnifiedOblivion/Vellum";
const TITLE: &str = "Vellum";

static CLIENT: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .pool_idle_timeout(Duration::from_secs(300))
        .pool_max_idle_per_host(4)
        .tcp_keepalive(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(70))
        .gzip(true)
        .build()
        .expect("http client")
});

#[derive(Debug, thiserror::Error)]
pub enum OrError {
    #[error("No OpenRouter API key. Add one in Settings › Account.")]
    NoKey,
    #[error("OpenRouter rejected your API key (401). Check it in Settings › Account.")]
    Unauthorized,
    #[error("No OpenRouter credit left (402). Add credit on OpenRouter to continue.")]
    NoCredits,
    #[error("OpenRouter API key limit reached (402). Raise the key limit on OpenRouter to continue.")]
    KeyLimit,
    #[error("OpenRouter is still settling an earlier request. Try again in a moment.")]
    InFlightBudget(Option<u64>),
    #[error("Request timed out. Check your connection and try again.")]
    Timeout,
    /// The detail (reqwest's message, with the request URL) goes to the log, not the pill.
    #[error("Couldn't reach OpenRouter. Check your connection and try again.")]
    Network(String),
    #[error("OpenRouter error {0}: {1}")]
    Api(u16, String),
}

impl OrError {
    /// Errors that another model or a retry might fix.
    pub fn retryable(&self) -> bool {
        matches!(self, OrError::Timeout | OrError::Network(_) | OrError::Api(_, _) | OrError::InFlightBudget(_))
    }
}

impl From<reqwest::Error> for OrError {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            OrError::Timeout
        } else {
            log::warn!("OpenRouter request failed: {e}");
            OrError::Network(e.to_string())
        }
    }
}

fn authed(rb: reqwest::RequestBuilder, key: &str) -> reqwest::RequestBuilder {
    rb.bearer_auth(key).header("HTTP-Referer", REFERER).header("X-OpenRouter-Title", TITLE).header("X-Title", TITLE)
}

/// Classify an HTTP 402 from OpenRouter. OpenRouter returns 402 not only when credits or the key
/// limit are gone, but also when concurrent in-flight requests temporarily exceed the account's
/// in-flight reservation budget (`openrouter_in_flight_budget` / `in_flight_budget_exhausted`),
/// which is transient and clears as soon as the earlier request settles.
fn classify_402(body: &str, retry_after_header: Option<&str>) -> OrError {
    let parsed = serde_json::from_str::<serde_json::Value>(body).ok();
    let err = parsed.as_ref().map(|v| &v["error"]);
    let msg = err.and_then(|e| e["message"].as_str()).unwrap_or("");
    let meta = err.map(|e| &e["metadata"]);
    let limit_source = meta.and_then(|m| m["limit_source"].as_str());
    let reason = meta.and_then(|m| m["reason"].as_str());
    let retry_after = retry_after_header
        .and_then(|s| s.trim().parse::<u64>().ok())
        .or_else(|| meta.and_then(|m| m["headers"]["Retry-After"].as_str()).and_then(|s| s.trim().parse::<u64>().ok()))
        .or_else(|| meta.and_then(|m| m["headers"]["Retry-After"].as_u64()));

    log::warn!(
        "OpenRouter HTTP 402 (limit_source={limit_source:?}, reason={reason:?}, retry_after={retry_after:?}): {}",
        if msg.is_empty() { body.chars().take(240).collect::<String>() } else { msg.chars().take(240).collect() }
    );

    if limit_source == Some("openrouter_in_flight_budget")
        || reason == Some("in_flight_budget_exhausted")
        || msg.to_ascii_lowercase().contains("in-flight")
    {
        return OrError::InFlightBudget(retry_after);
    }
    if limit_source == Some("openrouter_key_limit") {
        return OrError::KeyLimit;
    }
    OrError::NoCredits
}

async fn check(resp: reqwest::Response) -> Result<serde_json::Value, OrError> {
    let status = resp.status().as_u16();
    let retry_after = resp.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).map(str::to_string);
    let body = resp.text().await.map_err(OrError::from)?;
    match status {
        200..=299 => serde_json::from_str(&body).map_err(|e| OrError::Api(status, format!("bad JSON: {e}"))),
        401 => Err(OrError::Unauthorized),
        402 => Err(classify_402(&body, retry_after.as_deref())),
        _ => {
            let msg = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
                .unwrap_or_else(|| body.chars().take(300).collect());
            Err(OrError::Api(status, msg))
        }
    }
}

/// Open (or refresh) a pooled connection to OpenRouter. Fire-and-forget.
pub fn prewarm() {
    tokio::spawn(async {
        let _ = CLIENT.head(format!("{BASE}/models")).timeout(Duration::from_secs(5)).send().await;
    });
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    pub text: String,
    pub model: String,
    pub ms: u64,
    pub cost: Option<f64>,
}

pub struct SttOptions<'a> {
    pub language: &'a str,
    pub keyterms: &'a [String],
    pub zdr: bool,
}

pub async fn transcribe(key: &str, model: &str, wav: &[u8], opts: &SttOptions<'_>, timeout: Duration) -> Result<Transcript, OrError> {
    let t0 = Instant::now();
    let mut body = json!({
        "model": model,
        "input_audio": { "data": base64::engine::general_purpose::STANDARD.encode(wav), "format": "wav" },
        "temperature": 0,
        "response_format": "json",
    });
    if opts.language != "auto" && !opts.language.is_empty() {
        body["language"] = json!(opts.language);
    }
    if !opts.keyterms.is_empty() && takes_vocabulary_prompt(model) {
        // Providers that honour `prompt` (Groq/Together Whisper) get the vocabulary as context.
        let terms: Vec<&String> = opts.keyterms.iter().take(100).collect();
        body["prompt"] = json!(terms.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "));
    }
    if opts.zdr {
        body["provider"] = json!({ "zdr": true });
    }
    let resp = authed(CLIENT.post(format!("{BASE}/audio/transcriptions")), key).json(&body).timeout(timeout).send().await?;
    let v = check(resp).await?;
    Ok(Transcript {
        text: v["text"].as_str().unwrap_or_default().trim().to_string(),
        model: model.to_string(),
        ms: t0.elapsed().as_millis() as u64,
        cost: v["usage"]["cost"].as_f64(),
    })
}

/// Whether a speech model reads `prompt` as context to spell words by. Whisper does; speech-LLMs
/// such as Nemotron 3.5 Transcribe read it as part of the conversation and write the terms into
/// the transcript, or answer them (38 of 60 clips in docs/research/model-test/
/// stt-dictionary-2026-12-04.json), so they get no prompt.
fn takes_vocabulary_prompt(model: &str) -> bool {
    model.to_ascii_lowercase().contains("whisper")
}

/// When both primary and fallback fail, report the error the user can act on (auth, credit or
/// key limit) over a transient one, and keep primary's error when both are the same kind.
fn pick_hedged_error(p: OrError, f: OrError) -> OrError {
    if p.retryable() && !f.retryable() {
        f
    } else {
        p
    }
}

/// Whether an OpenRouter error means the model currently has no Zero Data Retention endpoint.
fn is_zdr_policy_miss(e: &OrError) -> bool {
    match e {
        OrError::Api(404, msg) => {
            let lower = msg.to_ascii_lowercase();
            lower.contains("zero data retention") || lower.contains("data policy")
        }
        _ => false,
    }
}

/// Session-scoped memory of STT models that returned a ZDR 404 recently, so users with Zero Data
/// Retention enabled don't pay an extra ~200 ms 404 round-trip on every dictation while a primary
/// model (e.g. Cohere Transcribe 2) has no ZDR endpoint yet. Re-probes automatically after 10 min.
const ZDR_MISS_TTL: Duration = Duration::from_secs(600);
static ZDR_UNSUPPORTED_STT: Lazy<parking_lot::Mutex<std::collections::HashMap<String, Instant>>> =
    Lazy::new(|| parking_lot::Mutex::new(std::collections::HashMap::new()));

fn recently_zdr_unsupported(model: &str) -> bool {
    let mut map = ZDR_UNSUPPORTED_STT.lock();
    if let Some(&at) = map.get(model) {
        if at.elapsed() < ZDR_MISS_TTL {
            return true;
        }
        map.remove(model);
    }
    false
}

fn note_zdr_unsupported(model: &str) {
    ZDR_UNSUPPORTED_STT.lock().insert(model.to_string(), Instant::now());
}

/// Transcribe with a hedge: if the primary model has not answered by `hedge_after`,
/// start the fallback in parallel and take whichever finishes first successfully.
pub async fn transcribe_hedged(
    key: &str,
    primary: &str,
    fallback: &str,
    wav: &[u8],
    opts: &SttOptions<'_>,
    hedge_after: Duration,
) -> Result<Transcript, OrError> {
    let hard = Duration::from_secs(45);
    let has_fallback = !fallback.is_empty() && fallback != primary;
    if opts.zdr && has_fallback && recently_zdr_unsupported(primary) {
        log::info!("skipping {primary} under ZDR (no ZDR endpoint); using fallback {fallback}");
        return transcribe(key, fallback, wav, opts, hard).await;
    }
    let p = transcribe(key, primary, wav, opts, hard);
    tokio::pin!(p);
    if !has_fallback {
        return p.await;
    }
    tokio::select! {
        r = &mut p => {
            match r {
                Ok(t) => return Ok(t),
                Err(e) if matches!(e, OrError::NoKey | OrError::Unauthorized) => return Err(e),
                Err(e) => {
                    if opts.zdr && is_zdr_policy_miss(&e) {
                        note_zdr_unsupported(primary);
                    }
                    // Try the fallback on 402 too: a primary model with a large upfront cost
                    // reservation (e.g. Voxtral) can return 402 while a lighter fallback succeeds
                    // with the same balance, and a transient in-flight hold may already be clearing.
                    log::warn!("primary STT failed ({e}); trying fallback");
                    if matches!(e, OrError::InFlightBudget(_)) {
                        tokio::time::sleep(Duration::from_millis(1200)).await;
                    }
                    return match transcribe(key, fallback, wav, opts, hard).await {
                        Ok(t) => Ok(t),
                        Err(fe) => Err(pick_hedged_error(e, fe)),
                    };
                }
            }
        }
        _ = tokio::time::sleep(hedge_after) => {}
    }
    log::info!("primary STT slow; hedging with {fallback}");
    let f = transcribe(key, fallback, wav, opts, hard);
    tokio::pin!(f);
    let mut p_done = false;
    let mut f_done = false;
    let mut p_err: Option<OrError> = None;
    let mut f_err: Option<OrError> = None;
    let mut f_blocked_by_in_flight = false;
    loop {
        tokio::select! {
            r = &mut p, if !p_done => match r {
                Ok(t) => return Ok(t),
                Err(e) => {
                    if opts.zdr && is_zdr_policy_miss(&e) {
                        note_zdr_unsupported(primary);
                    }
                    p_done = true;
                    p_err = Some(e);
                }
            },
            r = &mut f, if !f_done => match r {
                Ok(t) => return Ok(t),
                Err(e) => {
                    if !p_done && matches!(e, OrError::InFlightBudget(_)) {
                        // Primary is holding OpenRouter's in-flight budget; let it finish rather
                        // than treating the hedge's 402 as an out-of-credit error.
                        log::info!("hedge skipped: OpenRouter in-flight budget held by primary");
                        f_blocked_by_in_flight = true;
                    }
                    f_done = true;
                    f_err = Some(e);
                }
            },
        }
        if p_done && f_done {
            let p_e = p_err.take();
            let f_e = f_err.take();
            // If the hedge only failed because primary held the in-flight budget, primary has now
            // finished and released it: try the fallback sequentially unless the key itself is bad.
            if f_blocked_by_in_flight && !matches!(p_e, Some(OrError::NoKey | OrError::Unauthorized)) {
                log::warn!("primary STT failed after hedge was held back; trying fallback now");
                return match transcribe(key, fallback, wav, opts, hard).await {
                    Ok(t) => Ok(t),
                    Err(fe) => Err(match p_e {
                        Some(pe) => pick_hedged_error(pe, fe),
                        None => fe,
                    }),
                };
            }
            let err = match (p_e, f_e) {
                (Some(pe), Some(fe)) => pick_hedged_error(pe, fe),
                (a, b) => a.or(b).unwrap_or(OrError::Timeout),
            };
            return Err(err);
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatMessage {
    pub role: &'static str,
    pub content: serde_json::Value,
}

impl ChatMessage {
    pub fn system(s: impl Into<String>) -> Self {
        Self { role: "system", content: json!(s.into()) }
    }
    pub fn user(s: impl Into<String>) -> Self {
        Self { role: "user", content: json!(s.into()) }
    }
}

pub struct ChatOptions {
    pub max_tokens: u32,
    pub web_search: bool,
    pub zdr: bool,
    pub timeout: Duration,
}

/// Full response from a chat completion call, including whether the provider stopped at
/// `max_tokens` (`finish_reason == "length"`).
#[derive(Debug, Clone)]
pub struct ChatReply {
    pub text: String,
    pub ms: u64,
    pub cost: f64,
    pub truncated: bool,
}

fn is_length_truncated(choice: &Value) -> bool {
    choice["finish_reason"].as_str().is_some_and(|r| r.eq_ignore_ascii_case("length"))
        || choice["native_finish_reason"]
            .as_str()
            .is_some_and(|r| r.eq_ignore_ascii_case("length") || r.eq_ignore_ascii_case("max_tokens"))
}

pub async fn chat(key: &str, model: &str, messages: &[ChatMessage], o: &ChatOptions) -> Result<(String, u64), OrError> {
    chat_priced(key, model, messages, o).await.map(|(text, ms, _)| (text, ms))
}

/// `chat`, plus what OpenRouter charged for the call in USD (0 when it doesn't say).
pub async fn chat_priced(key: &str, model: &str, messages: &[ChatMessage], o: &ChatOptions) -> Result<(String, u64, f64), OrError> {
    let r = chat_priced_detailed(key, model, messages, o).await?;
    Ok((r.text, r.ms, r.cost))
}

/// `chat_priced`, plus whether the response hit `max_tokens` (`finish_reason == "length"`).
pub async fn chat_priced_detailed(key: &str, model: &str, messages: &[ChatMessage], o: &ChatOptions) -> Result<ChatReply, OrError> {
    let t0 = Instant::now();
    let mut provider = json!({ "sort": "latency" });
    if o.zdr {
        provider["zdr"] = json!(true);
    }
    let mut body = json!({
        "model": model,
        "messages": messages,
        "temperature": 0.2,
        "max_tokens": o.max_tokens,
        "provider": provider,
        "usage": { "include": true },
    });
    if let Some(r) = least_thinking(model).await {
        body["reasoning"] = r;
    }
    if o.web_search {
        body["plugins"] = json!([{ "id": "web", "max_results": 4 }]);
    }
    let mut attempts = 0u8;
    let v = loop {
        let resp = authed(CLIENT.post(format!("{BASE}/chat/completions")), key).json(&body).timeout(o.timeout).send().await?;
        match check(resp).await {
            Ok(v) => break v,
            Err(OrError::InFlightBudget(_)) if attempts == 0 && o.timeout >= Duration::from_secs(4) => {
                attempts += 1;
                log::warn!("chat call hit OpenRouter in-flight budget; retrying once after settle");
                tokio::time::sleep(Duration::from_millis(1200)).await;
            }
            Err(e) => return Err(e),
        }
    };
    let text = v["choices"][0]["message"]["content"].as_str().unwrap_or_default().to_string();
    let cost = v["usage"]["cost"].as_f64().unwrap_or(0.0);
    let truncated = is_length_truncated(&v["choices"][0]);
    Ok(ChatReply { text, ms: t0.elapsed().as_millis() as u64, cost, truncated })
}

/// Streamed counterpart to `chat_priced` for live cleanup and edit previews: keeps identical
/// temperature, reasoning and retry semantics while forwarding each token delta to `on_text`.
pub async fn chat_stream_priced(
    key: &str,
    model: &str,
    messages: &[ChatMessage],
    o: &ChatOptions,
    on_text: impl FnMut(&str),
) -> Result<(String, u64, f64), OrError> {
    let r = chat_stream_priced_detailed(key, model, messages, o, on_text).await?;
    Ok((r.text, r.ms, r.cost))
}

/// Streamed counterpart to `chat_priced_detailed`, also tracking `finish_reason == "length"`.
pub async fn chat_stream_priced_detailed(
    key: &str,
    model: &str,
    messages: &[ChatMessage],
    o: &ChatOptions,
    mut on_text: impl FnMut(&str),
) -> Result<ChatReply, OrError> {
    let t0 = Instant::now();
    let mut provider = json!({ "sort": "latency" });
    if o.zdr {
        provider["zdr"] = json!(true);
    }
    let mut body = json!({
        "model": model,
        "messages": messages,
        "temperature": 0.2,
        "max_tokens": o.max_tokens,
        "provider": provider,
        "stream": true,
        "usage": { "include": true },
    });
    if let Some(r) = least_thinking(model).await {
        body["reasoning"] = r;
    }
    let mut attempts = 0u8;
    let mut resp = loop {
        let r = authed(CLIENT.post(format!("{BASE}/chat/completions")), key).json(&body).timeout(o.timeout).send().await?;
        if r.status().is_success() {
            break r;
        }
        match check(r).await {
            Ok(_) => unreachable!("non-success status handled by check"),
            Err(OrError::InFlightBudget(_)) if attempts == 0 && o.timeout >= Duration::from_secs(4) => {
                attempts += 1;
                log::warn!("streamed chat call hit OpenRouter in-flight budget; retrying once after settle");
                tokio::time::sleep(Duration::from_millis(1200)).await;
            }
            Err(e) => return Err(e),
        }
    };
    let mut content = String::new();
    let mut cost = 0.0;
    let mut truncated = false;
    let mut line = Vec::<u8>::new();
    let mut handle_line = |raw_line: &[u8]| -> Result<(), OrError> {
        let text = String::from_utf8_lossy(raw_line).trim().to_string();
        let Some(data) = text.strip_prefix("data:") else { return Ok(()) };
        let data = data.trim();
        if data == "[DONE]" {
            return Ok(());
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(data) else { return Ok(()) };
        if let Some(msg) = v["error"]["message"].as_str() {
            return Err(OrError::Api(v["error"]["code"].as_u64().unwrap_or(0) as u16, msg.to_string()));
        }
        if let Some(c) = v["usage"]["cost"].as_f64() {
            cost = c;
        }
        if is_length_truncated(&v["choices"][0]) {
            truncated = true;
        }
        if let Some(t) = v["choices"][0]["delta"]["content"].as_str() {
            if !t.is_empty() {
                content.push_str(t);
                on_text(t);
            }
        }
        Ok(())
    };
    while let Some(chunk) = resp.chunk().await? {
        for &b in chunk.iter() {
            if b != b'\n' {
                line.push(b);
                continue;
            }
            handle_line(&line)?;
            line.clear();
        }
    }
    if !line.is_empty() {
        handle_line(&line)?;
    }
    Ok(ChatReply { text: content, ms: t0.elapsed().as_millis() as u64, cost, truncated })
}

#[derive(Debug, Clone, Default)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Default)]
pub struct Streamed {
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
    /// (url, title) of web pages the answer cites.
    pub sources: Vec<(String, String)>,
    pub first_token_ms: u64,
    pub cost: f64,
}

/// A streamed chat completion with tool calling. `on_text` gets each piece of answer text as it
/// arrives, so the voice can start on the first sentence. Messages are raw JSON because a
/// conversation with tools carries assistant tool calls and tool results.
pub async fn chat_stream(
    key: &str,
    model: &str,
    messages: &[serde_json::Value],
    tools: &[serde_json::Value],
    o: &ChatOptions,
    mut on_text: impl FnMut(&str),
) -> Result<Streamed, OrError> {
    let t0 = Instant::now();
    let mut provider = json!({ "sort": "latency" });
    if o.zdr {
        provider["zdr"] = json!(true);
    }
    let mut body = json!({
        "model": model,
        "messages": messages,
        "temperature": 0.3,
        "max_tokens": o.max_tokens,
        "provider": provider,
        "stream": true,
        "usage": { "include": true },
    });
    if !tools.is_empty() {
        body["tools"] = json!(tools);
    }
    if let Some(r) = least_thinking(model).await {
        body["reasoning"] = r;
    }
    let mut resp = authed(CLIENT.post(format!("{BASE}/chat/completions")), key).json(&body).timeout(o.timeout).send().await?;
    if !resp.status().is_success() {
        return Err(check(resp).await.err().unwrap_or(OrError::Api(0, "stream failed".into())));
    }
    let mut out = Streamed::default();
    let mut line = Vec::<u8>::new();
    while let Some(chunk) = resp.chunk().await? {
        for &b in chunk.iter() {
            if b != b'\n' {
                line.push(b);
                continue;
            }
            let text = String::from_utf8_lossy(&line).trim().to_string();
            line.clear();
            let Some(data) = text.strip_prefix("data:") else { continue };
            let data = data.trim();
            if data == "[DONE]" {
                continue;
            }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(data) else { continue };
            if let Some(msg) = v["error"]["message"].as_str() {
                return Err(OrError::Api(v["error"]["code"].as_u64().unwrap_or(0) as u16, msg.to_string()));
            }
            if let Some(c) = v["usage"]["cost"].as_f64() {
                out.cost = c;
            }
            let delta = &v["choices"][0]["delta"];
            if let Some(t) = delta["content"].as_str() {
                if !t.is_empty() {
                    if out.first_token_ms == 0 {
                        out.first_token_ms = t0.elapsed().as_millis() as u64;
                    }
                    out.content.push_str(t);
                    on_text(t);
                }
            }
            for tc in delta["tool_calls"].as_array().into_iter().flatten() {
                let i = tc["index"].as_u64().unwrap_or(out.tool_calls.len() as u64) as usize;
                while out.tool_calls.len() <= i {
                    out.tool_calls.push(ToolCall::default());
                }
                let call = &mut out.tool_calls[i];
                if let Some(id) = tc["id"].as_str() {
                    call.id = id.to_string();
                }
                if let Some(n) = tc["function"]["name"].as_str() {
                    call.name.push_str(n);
                }
                if let Some(a) = tc["function"]["arguments"].as_str() {
                    call.arguments.push_str(a);
                }
            }
            for a in delta["annotations"].as_array().into_iter().flatten() {
                if let Some(url) = a["url_citation"]["url"].as_str() {
                    if !out.sources.iter().any(|(u, _)| u == url) {
                        out.sources.push((url.to_string(), a["url_citation"]["title"].as_str().unwrap_or(url).to_string()));
                    }
                }
            }
        }
    }
    out.tool_calls.retain(|c| !c.name.is_empty());
    for (i, c) in out.tool_calls.iter_mut().enumerate() {
        if c.id.is_empty() {
            c.id = format!("call_{i}");
        }
    }
    Ok(out)
}

/// A one-shot web search answer with sources, for the assistant's web_search tool.
pub async fn web_answer(key: &str, model: &str, query: &str, zdr: bool) -> Result<(String, Vec<(String, String)>), OrError> {
    let mut provider = json!({ "sort": "latency" });
    if zdr {
        provider["zdr"] = json!(true);
    }
    let body = json!({
        "model": model,
        "messages": [
            { "role": "system", "content": format!("Answer from the search results, factually and briefly (under 120 words). Today is {}.", chrono::Local::now().format("%A %-d %B %Y")) },
            { "role": "user", "content": query },
        ],
        "temperature": 0.1,
        "max_tokens": 600,
        "provider": provider,
        "plugins": [{ "id": "web", "max_results": 5 }],
    });
    let resp = authed(CLIENT.post(format!("{BASE}/chat/completions")), key).json(&body).timeout(Duration::from_secs(25)).send().await?;
    let v = check(resp).await?;
    let msg = &v["choices"][0]["message"];
    let mut sources = vec![];
    for a in msg["annotations"].as_array().into_iter().flatten() {
        if let Some(url) = a["url_citation"]["url"].as_str() {
            if !sources.iter().any(|(u, _): &(String, String)| u == url) {
                sources.push((url.to_string(), a["url_citation"]["title"].as_str().unwrap_or(url).to_string()));
            }
        }
    }
    Ok((msg["content"].as_str().unwrap_or_default().trim().to_string(), sources))
}

/// One result from the web plugin: the page, its title, and what the search engine returned for it
/// (may be empty).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WebHit {
    pub url: String,
    pub title: String,
    pub snippet: String,
}

/// Run one web search through the web plugin for research.rs and return its results in rank
/// order, with what the call cost (the search plus the tokens). The plugin's url_citation
/// annotations carry the results; the markdown links in the model's reply are a fallback for
/// engines that attach none.
pub async fn web_results(key: &str, model: &str, query: &str, max_results: u32, zdr: bool) -> Result<(Vec<WebHit>, f64), OrError> {
    let mut provider = json!({ "sort": "latency" });
    if zdr {
        provider["zdr"] = json!(true);
    }
    let mut body = json!({
        "model": model,
        "messages": [
            { "role": "system", "content": format!(
                "List every search result, one line each: - [page title](url): one sentence on what it says about the query. Today is {}.",
                chrono::Local::now().format("%A %-d %B %Y")) },
            { "role": "user", "content": query },
        ],
        "temperature": 0,
        "max_tokens": 700,
        "provider": provider,
        "plugins": [{ "id": "web", "max_results": max_results }],
        "usage": { "include": true },
    });
    if let Some(r) = least_thinking(model).await {
        body["reasoning"] = r;
    }
    let resp = authed(CLIENT.post(format!("{BASE}/chat/completions")), key).json(&body).timeout(Duration::from_secs(30)).send().await?;
    let v = check(resp).await?;
    let msg = &v["choices"][0]["message"];
    let mut hits: Vec<WebHit> = vec![];
    for a in msg["annotations"].as_array().into_iter().flatten() {
        let c = &a["url_citation"];
        if let Some(url) = c["url"].as_str() {
            if !hits.iter().any(|h| h.url == url) {
                hits.push(WebHit {
                    url: url.to_string(),
                    title: c["title"].as_str().unwrap_or_default().trim().to_string(),
                    snippet: c["content"].as_str().unwrap_or_default().trim().to_string(),
                });
            }
        }
    }
    let text = msg["content"].as_str().unwrap_or_default();
    for (url, title, line) in markdown_links(text) {
        match hits.iter_mut().find(|h| h.url == url) {
            Some(h) if h.snippet.is_empty() => h.snippet = line,
            Some(_) => {}
            None => hits.push(WebHit { url, title, snippet: line }),
        }
    }
    Ok((hits, v["usage"]["cost"].as_f64().unwrap_or(0.0)))
}

/// (url, link text, the rest of the line) for each markdown link in a reply.
fn markdown_links(text: &str) -> Vec<(String, String, String)> {
    static LINK: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"\[([^\]]+)\]\((https?://[^\s)]+)\)").unwrap());
    let mut out: Vec<(String, String, String)> = vec![];
    for line in text.lines() {
        for c in LINK.captures_iter(line) {
            let url = c[2].to_string();
            if out.iter().any(|(u, _, _)| *u == url) {
                continue;
            }
            let rest = line[c.get(0).unwrap().end()..].trim_start_matches([':', ' ', '-', '–', '—']).trim().to_string();
            out.push((url, c[1].trim().to_string(), rest));
        }
    }
    out
}

/// model id -> the `reasoning` request field that asks for the least thinking it allows.
static REASONING: Lazy<tokio::sync::RwLock<Option<std::collections::HashMap<String, Value>>>> =
    Lazy::new(|| tokio::sync::RwLock::new(None));
/// Models that still spend hidden reasoning tokens even under `least_thinking` (e.g. `mandatory: true`
/// or lowest effort `"minimal"`/`"low"`). Hidden reasoning shares `max_tokens` on OpenRouter.
static THINKING_MODELS: Lazy<tokio::sync::RwLock<Option<std::collections::HashSet<String>>>> =
    Lazy::new(|| tokio::sync::RwLock::new(None));

/// Extra completion tokens budgeted when a model still generates hidden reasoning tokens at its
/// lowest thinking setting, so short dictations never hit `max_tokens` mid-sentence.
pub const REASONING_TOKEN_HEADROOM: u32 = 512;

/// The least thinking a catalog entry allows: the lowest named effort, or switching thinking
/// off for a model that thinks by default with no effort levels (Tencent Hy4 Flash, Qwen3.8
/// Flash). None when the model doesn't think or can't be told not to.
fn least_reasoning(r: &Value) -> Option<Value> {
    let efforts: Vec<&str> = r["supported_efforts"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if !efforts.is_empty() {
        let pick = ["none", "minimal", "low"].into_iter().find(|p| efforts.contains(p)).or(efforts.last().copied())?;
        return Some(json!({ "effort": pick, "exclude": true }));
    }
    (r["default_enabled"].as_bool() == Some(true) && r["mandatory"].as_bool() == Some(false)).then(|| json!({ "enabled": false }))
}

/// Whether a model will still emit hidden reasoning tokens even after applying `chosen`.
fn still_thinks(r: &Value, chosen: Option<&Value>) -> bool {
    if let Some(effort) = chosen.and_then(|v| v["effort"].as_str()) {
        return effort != "none";
    }
    if chosen.and_then(|v| v["enabled"].as_bool()) == Some(false) {
        return false;
    }
    r["mandatory"].as_bool() == Some(true)
}

/// Load each model's reasoning options once, so cleanup can ask for the least thinking a
/// model allows (thinking adds latency and does not help transcript cleanup).
pub async fn load_reasoning_catalog() -> bool {
    let Ok(resp) = CLIENT.get(format!("{BASE}/models")).timeout(Duration::from_secs(15)).send().await else { return false };
    if !resp.status().is_success() {
        return false;
    }
    let Ok(body) = resp.bytes().await else { return false };
    let Some((map, thinking)) = catalog_reasoning(&body) else { return false };
    *REASONING.write().await = Some(map);
    *THINKING_MODELS.write().await = Some(thinking);
    true
}

/// Load the catalog at startup and, when that fails (Vellum often starts with Windows before the
/// network is up), keep retrying with a growing pause until it loads. The task only sleeps in
/// between, and ends once the catalog is in.
pub async fn keep_reasoning_catalog() {
    let mut pause = Duration::from_secs(5);
    while !load_reasoning_catalog().await {
        log::info!("model catalog not loaded; retrying in {} s", pause.as_secs());
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(Duration::from_secs(300));
    }
}

/// The least-thinking request for the default models, used until the catalog has loaded, so the
/// first dictations after an offline start don't run at the model's default (GLM 5.3 Flash
/// defaults to maximum thinking). Values as the catalog gave them on 2026-12-04.
fn built_in_reasoning(model: &str) -> Option<Value> {
    match model {
        "z-ai/glm-5.3-flash" => Some(json!({ "effort": "low", "exclude": true })),
        "deepseek/deepseek-v4.1-flash" => Some(json!({ "effort": "none", "exclude": true })),
        _ => None,
    }
}

/// Each model's least-thinking request and whether it still emits hidden reasoning tokens. Only
/// `id` and `reasoning` are kept: the rest of the large catalog is skipped while parsing rather
/// than built into a JSON tree. Lenient like reading the tree was: a null or odd entry is skipped,
/// never failing the rest.
fn catalog_reasoning(body: &[u8]) -> Option<(std::collections::HashMap<String, Value>, std::collections::HashSet<String>)> {
    #[derive(Deserialize)]
    struct Catalog {
        #[serde(default)]
        data: Option<Vec<Item>>,
    }
    // Untagged buffers one entry at a time, so memory stays at one model's worth.
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Item {
        Model(Entry),
        Other(serde::de::IgnoredAny),
    }
    #[derive(Deserialize)]
    struct Entry {
        #[serde(default)]
        id: Option<Value>,
        #[serde(default)]
        reasoning: Value,
    }
    let mut map = std::collections::HashMap::new();
    let mut thinking = std::collections::HashSet::new();
    let items = serde_json::from_slice::<Catalog>(body).ok()?.data.unwrap_or_default();
    for item in items {
        let Item::Model(m) = item else { continue };
        let Some(Value::String(id)) = m.id else { continue };
        let chosen = least_reasoning(&m.reasoning);
        if still_thinks(&m.reasoning, chosen.as_ref()) {
            thinking.insert(id.clone());
        }
        if let Some(r) = chosen {
            map.insert(id, r);
        }
    }
    Some((map, thinking))
}

#[cfg(test)]
fn reasoning_map(body: &[u8]) -> Option<std::collections::HashMap<String, Value>> {
    catalog_reasoning(body).map(|(map, _)| map)
}

async fn least_thinking(model: &str) -> Option<Value> {
    match REASONING.read().await.as_ref() {
        Some(map) => map.get(model).cloned(),
        None => built_in_reasoning(model),
    }
}

/// Extra completion tokens to add to cleanup's `max_tokens` when `model` still emits hidden
/// reasoning tokens under `least_thinking`.
pub async fn reasoning_headroom(model: &str) -> u32 {
    let thinks = match THINKING_MODELS.read().await.as_ref() {
        Some(set) => set.contains(model),
        None => built_in_reasoning(model).as_ref().is_some_and(|v| still_thinks(&Value::Null, Some(v))),
    };
    if thinks { REASONING_TOKEN_HEADROOM } else { 0 }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfo {
    pub label: Option<String>,
    pub usage: Option<f64>,
    pub limit: Option<f64>,
    pub limit_remaining: Option<f64>,
    /// "daily" | "weekly" | "monthly" when the key's limit resets, else None.
    pub limit_reset: Option<String>,
    pub usage_daily: Option<f64>,
    pub usage_monthly: Option<f64>,
    /// A workspace budget that applies to this key, when the key itself has no limit.
    pub budget_limit: Option<f64>,
    pub budget_remaining: Option<f64>,
    /// The OpenRouter account's total credit balance (`/api/v1/credits`), when readable by this key.
    #[serde(default)]
    pub account_credits: Option<f64>,
    #[serde(default)]
    pub account_usage: Option<f64>,
    #[serde(default)]
    pub account_remaining: Option<f64>,
}

fn parse_key_info(key_json: &Value, credits_json: Option<&Value>) -> KeyInfo {
    let d = &key_json["data"];
    let budget = &d["effective_budget"];
    let (account_credits, account_usage, account_remaining) = match credits_json.map(|v| &v["data"]) {
        Some(c) => match (c["total_credits"].as_f64(), c["total_usage"].as_f64()) {
            (Some(total), Some(used)) if total.is_finite() && used.is_finite() => {
                (Some(total), Some(used), Some((total - used).max(0.0)))
            }
            _ => (None, None, None),
        },
        None => (None, None, None),
    };
    KeyInfo {
        label: d["label"].as_str().map(str::to_string),
        usage: d["usage"].as_f64(),
        limit: d["limit"].as_f64(),
        limit_remaining: d["limit_remaining"].as_f64(),
        limit_reset: d["limit_reset"].as_str().map(str::to_string),
        usage_daily: d["usage_daily"].as_f64(),
        usage_monthly: d["usage_monthly"].as_f64(),
        budget_limit: budget["limit_usd"].as_f64(),
        budget_remaining: budget["remaining_usd"].as_f64(),
        account_credits,
        account_usage,
        account_remaining,
    }
}

/// Validate a key and read both its key limit (`/key`) and the OpenRouter account's credit balance
/// (`/credits`). `/credits` is best-effort so a key that cannot read account totals still works.
pub async fn key_info(key: &str) -> Result<KeyInfo, OrError> {
    let key_fut = async {
        let resp = authed(CLIENT.get(format!("{BASE}/key")), key).timeout(Duration::from_secs(10)).send().await?;
        check(resp).await
    };
    let credits_fut = async {
        let resp = authed(CLIENT.get(format!("{BASE}/credits")), key).timeout(Duration::from_secs(10)).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        resp.json::<Value>().await.ok()
    };
    let (key_res, credits_json) = tokio::join!(key_fut, credits_fut);
    let v = key_res?;
    Ok(parse_key_info(&v, credits_json.as_ref()))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub open_weights: bool,
    pub price_per_minute: Option<f64>,
}

/// Transcription models currently on OpenRouter.
/// Always asked fresh; Settings shows its last copy while this runs.
pub async fn stt_models() -> Result<Vec<ModelInfo>, OrError> {
    let resp = CLIENT.get(format!("{BASE}/models?output_modalities=transcription")).timeout(Duration::from_secs(10)).send().await?;
    let v = check(resp).await?;
    let mut out: Vec<ModelInfo> = v["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|m| ModelInfo {
                    id: m["id"].as_str().unwrap_or_default().to_string(),
                    name: m["name"].as_str().unwrap_or_default().to_string(),
                    open_weights: !m["hugging_face_id"].is_null() && m["hugging_face_id"].as_str().map(|s| !s.is_empty()).unwrap_or(false),
                    price_per_minute: m["pricing"]["prompt"].as_str().and_then(|s| s.parse::<f64>().ok()).map(|p| p * 60.0),
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| b.open_weights.cmp(&a.open_weights).then(a.name.cmp(&b.name)));
    Ok(out)
}

// ---------- the assistant's voices (text to speech) ----------

pub const SPEECH_URL: &str = "https://openrouter.ai/api/v1/audio/speech";

/// Add Vellum's auth and attribution headers to a request (the speech player builds its own).
pub fn with_auth(rb: reqwest::RequestBuilder, key: &str) -> reqwest::RequestBuilder {
    authed(rb, key)
}

/// One speech model as the Voice settings show it.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SpeechModel {
    pub id: String,
    pub name: String,
    pub provider: String,
    /// The voice IDs the model accepts. Models that take any voice (no list published) are left
    /// out of the catalog, so this is always a list.
    pub voices: Option<Vec<String>>,
    /// The `speed` values the model accepts; None when it publishes no range (Vellum then sends
    /// no speed and changes the pace on this PC).
    pub speed: Option<[f32; 2]>,
    /// USD per input character.
    pub price_per_char: f64,
    /// Also billed for the audio it produces (Gemini), so the per-character price is only part
    /// of the cost.
    pub bills_output: bool,
    pub recommended: bool,
    /// How fast it starts speaking, from docs/assistant/tts-bench.txt; None when not measured.
    pub note: Option<String>,
}

/// The recommended models, fastest first (docs/assistant/tts-bench.txt, 2026-11-27).
pub const RECOMMENDED_SPEECH: [&str; 6] = [
    "speechify/simba-3.5",
    "x-ai/grok-voice-tts-1.0",
    "elevenlabs/eleven-flash-v2.5",
    "microsoft/mai-voice-2.1-flash",
    "deepgram/aura-2",
    "mistralai/voxtral-mini-tts-3-0",
];

/// First-audio time measured on one sentence (docs/assistant/tts-bench.txt). Only measured
/// models get a note.
fn speed_note(id: &str) -> Option<&'static str> {
    Some(match id {
        "speechify/simba-3.5" => "Fastest. Starts in about 0.3 s",
        "x-ai/grok-voice-tts-1.0" => "Starts in about 0.4 s",
        "elevenlabs/eleven-flash-v2.5" => "Starts in about 0.4 s",
        "microsoft/mai-voice-2.1-flash" => "About 0.4 s, or 1.5 s after sitting idle",
        "deepgram/aura-2" => "Starts in 0.3 to 0.4 s",
        "mistralai/voxtral-mini-tts-3-0" => "Starts in about 0.7 s",
        "deepgram/flux-tts" => "Starts in about 0.45 s",
        "microsoft/mai-voice-2.1" => "Starts in about 0.9 s",
        "elevenlabs/eleven-v4-turbo" => "Starts in about 1.1 s",
        "google/gemini-3.8-flash-tts" | "google/gemini-3.8-flash-lite-tts" => "Slow: about 2 s to start",
        "hexgrad/kokoro-82m" => "Slow: about 5 s to start",
        "canopylabs/orpheus-3b-0.1-ft" => "Slow: up to 5 s to start",
        _ => return None,
    })
}

/// Speed ranges of the recommended models as published on 2026-11-27, used until the catalog
/// has been fetched once.
fn builtin_speed_range(id: &str) -> Option<[f32; 2]> {
    match id {
        "speechify/simba-3.5" | "microsoft/mai-voice-2.1-flash" => Some([0.5, 2.0]),
        "x-ai/grok-voice-tts-1.0" => Some([0.7, 1.5]),
        "elevenlabs/eleven-flash-v2.5" => Some([0.7, 1.2]),
        _ => None,
    }
}

/// Merge `GET /audio/speech/models` (voices, speed) with `GET /models?output_modalities=speech`
/// (prices). Only models that stream PCM and publish a voice list are kept.
pub fn parse_speech_catalog(speech: &serde_json::Value, models: &serde_json::Value) -> Vec<SpeechModel> {
    let num = |v: &serde_json::Value| v.as_str().and_then(|p| p.parse::<f64>().ok()).unwrap_or(0.0);
    let prices: std::collections::HashMap<&str, (f64, bool)> = models["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| Some((m["id"].as_str()?, (num(&m["pricing"]["prompt"]), num(&m["pricing"]["completion"]) > 0.0))))
        .collect();
    let mut out: Vec<SpeechModel> = speech["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m["id"].as_str()?.to_string();
            let modality = m["output_modalities"].as_array()?.iter().find(|o| o["type"] == "speech")?;
            let params = &modality["supported_parameters"];
            if let Some(formats) = params["response_format"]["values"].as_array() {
                if !formats.iter().any(|f| f == "pcm") {
                    return None;
                }
            }
            if params["voice"]["type"] != "enum" {
                return None;
            }
            let voices: Vec<String> = params["voice"]["values"].as_array()?.iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
            if voices.is_empty() {
                return None;
            }
            let speed = (params["speed"]["type"] == "range")
                .then(|| Some([params["speed"]["min"].as_f64()? as f32, params["speed"]["max"].as_f64()? as f32]))
                .flatten();
            // "Speechify: Simba 3.5" → provider "Speechify", name "Simba 3.5".
            let full = m["name"].as_str().unwrap_or(&id);
            let (provider, name) = match full.split_once(": ") {
                Some((p, n)) => (p.trim().to_string(), n.trim().to_string()),
                None => (id.split('/').next().unwrap_or_default().to_string(), full.to_string()),
            };
            let (price_per_char, bills_output) = prices.get(id.as_str()).copied().unwrap_or((0.0, false));
            Some(SpeechModel {
                price_per_char,
                bills_output,
                recommended: RECOMMENDED_SPEECH.contains(&id.as_str()),
                note: speed_note(&id).map(str::to_string),
                id,
                name,
                provider,
                voices: Some(voices),
                speed,
            })
        })
        .collect();
    let rank = |m: &SpeechModel| RECOMMENDED_SPEECH.iter().position(|r| *r == m.id).unwrap_or(usize::MAX);
    out.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.provider.cmp(&b.provider)).then(a.name.cmp(&b.name)));
    out
}

static SPEECH_CATALOG: Lazy<parking_lot::Mutex<Option<(Instant, Vec<SpeechModel>)>>> = Lazy::new(Default::default);
const CATALOG_FOR: Duration = Duration::from_secs(60 * 60);

/// OpenRouter's speech models, cached for an hour. Both lists are public (no key, no cost). If
/// OpenRouter can't be reached, the last good list is used.
pub async fn speech_models() -> Result<Vec<SpeechModel>, String> {
    if let Some((at, list)) = SPEECH_CATALOG.lock().as_ref() {
        if at.elapsed() < CATALOG_FOR {
            return Ok(list.clone());
        }
    }
    let get = |url: String| async move {
        let r = CLIENT.get(url).timeout(Duration::from_secs(15)).send().await.map_err(|e| e.to_string())?;
        if !r.status().is_success() {
            return Err(format!("OpenRouter error {}", r.status().as_u16()));
        }
        r.json::<serde_json::Value>().await.map_err(|e| e.to_string())
    };
    let fetched = tokio::try_join!(get(format!("{BASE}/audio/speech/models")), get(format!("{BASE}/models?output_modalities=speech")));
    match fetched {
        Ok((speech, models)) => {
            let list = parse_speech_catalog(&speech, &models);
            if list.is_empty() {
                return Err("OpenRouter listed no speech models".into());
            }
            *SPEECH_CATALOG.lock() = Some((Instant::now(), list.clone()));
            Ok(list)
        }
        Err(e) => match SPEECH_CATALOG.lock().as_ref() {
            Some((_, list)) => Ok(list.clone()),
            None => Err(e),
        },
    }
}

/// Fetch the catalog in the background when there is none or it is an hour old.
pub fn refresh_speech_models() {
    let stale = SPEECH_CATALOG.lock().as_ref().map(|(at, _)| at.elapsed() >= CATALOG_FOR).unwrap_or(true);
    if stale {
        tokio::spawn(async {
            if let Err(e) = speech_models().await {
                log::warn!("speech models unavailable: {e}");
            }
        });
    }
}

/// The `speed` range a model accepts: from the catalog, or the built-in list before it loads.
pub fn speech_speed_range(model: &str) -> Option<[f32; 2]> {
    match SPEECH_CATALOG.lock().as_ref() {
        Some((_, list)) => list.iter().find(|m| m.id == model).and_then(|m| m.speed),
        None => builtin_speed_range(model),
    }
}

/// A voice the model accepts: `voice` itself when the catalog lists it for the model (or the
/// catalog hasn't loaded, or doesn't know the model), otherwise its first English voice.
pub fn speech_voice_for(model: &str, voice: &str) -> String {
    let guard = SPEECH_CATALOG.lock();
    let Some(voices) = guard.as_ref().and_then(|(_, list)| list.iter().find(|m| m.id == model)).and_then(|m| m.voices.as_ref()) else {
        return voice.to_string();
    };
    if voices.iter().any(|v| v == voice) {
        return voice.to_string();
    }
    if model == crate::settings::DEFAULT_OR_SPEECH_MODEL && voices.iter().any(|v| v == crate::settings::DEFAULT_OR_VOICE) {
        return crate::settings::DEFAULT_OR_VOICE.to_string();
    }
    voices.iter().find(|v| is_english_voice(v)).or(voices.first()).cloned().unwrap_or_else(|| voice.to_string())
}

/// Voice IDs that encode English: "en-US-Harper:…", "aura-2-thalia-en", "en_paul_neutral",
/// "gb_jane_neutral", and Kokoro's "af_"/"am_"/"bf_"/"bm_".
pub fn is_english_voice(id: &str) -> bool {
    let l = id.to_ascii_lowercase();
    l.starts_with("en-") || l.starts_with("en_") || l.starts_with("gb_") || l.ends_with("-en") || ["af_", "am_", "bf_", "bm_"].iter().any(|p| l.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_reasoning_matches_the_catalog() {
        // The catalog entries for the two defaults as OpenRouter listed them on 2026-12-04.
        let glm = json!({ "mandatory": true, "default_enabled": true, "supported_efforts": ["max", "high", "low"], "default_effort": "max" });
        let deepseek = json!({ "mandatory": false, "default_enabled": true, "supported_efforts": ["max", "high", "low", "none"], "default_effort": "high" });
        assert_eq!(built_in_reasoning("z-ai/glm-5.3-flash"), least_reasoning(&glm));
        assert_eq!(built_in_reasoning("deepseek/deepseek-v4.1-flash"), least_reasoning(&deepseek));
        assert_eq!(built_in_reasoning(crate::settings::DEFAULT_CLEANUP_MODEL), least_reasoning(&glm));
    }

    #[test]
    fn only_whisper_gets_the_vocabulary_prompt() {
        assert!(takes_vocabulary_prompt("openai/whisper-large-v3-turbo"));
        assert!(takes_vocabulary_prompt("openai/Whisper-1"));
        assert!(!takes_vocabulary_prompt("cohere/transcribe-2"));
        assert!(!takes_vocabulary_prompt("cohere/transcribe-2-nano"));
        assert!(!takes_vocabulary_prompt("nvidia/nemotron-3.5-transcribe"));
        assert!(!takes_vocabulary_prompt("mistralai/voxtral-mini-transcribe-3-0"));
        assert!(!takes_vocabulary_prompt("qwen/qwen3-asr-1.7b"));
    }

    #[test]
    fn detects_zdr_policy_404() {
        let miss = OrError::Api(404, "No endpoints found matching your data policy (Zero data retention).".into());
        assert!(is_zdr_policy_miss(&miss));
        assert!(!is_zdr_policy_miss(&OrError::Api(404, "Model not found".into())));
        assert!(!is_zdr_policy_miss(&OrError::Api(500, "Zero data retention".into())));
        assert!(!is_zdr_policy_miss(&OrError::Timeout));
    }

    #[test]
    fn catalog_skips_odd_entries() {
        let body = br#"{"data":[
            {"id":"a/thinks","name":"A","pricing":{"prompt":"1"},"reasoning":{"supported_efforts":["low","high"]}},
            {"id":null,"reasoning":{"supported_efforts":["low"]}},
            null, 7, "x",
            {"reasoning":{"supported_efforts":["low"]}},
            {"id":"b/plain"},
            {"id":"c/default-on","reasoning":{"default_enabled":true,"mandatory":false}}
        ]}"#;
        let map = reasoning_map(body).unwrap();
        assert_eq!(map.len(), 2);
        assert_eq!(map["a/thinks"], json!({ "effort": "low", "exclude": true }));
        assert_eq!(map["c/default-on"], json!({ "enabled": false }));
        assert!(reasoning_map(br#"{"data":null}"#).unwrap().is_empty());
        assert!(reasoning_map(br#"{}"#).unwrap().is_empty());
    }

    #[test]
    fn asks_for_the_least_thinking() {
        let r = |v: Value| least_reasoning(&v);
        assert_eq!(r(json!({ "supported_efforts": ["max", "high", "low", "none"] })), Some(json!({ "effort": "none", "exclude": true })));
        assert_eq!(r(json!({ "mandatory": true, "supported_efforts": ["max", "high", "low"] })), Some(json!({ "effort": "low", "exclude": true })));
        // Thinks by default, no effort levels: switch it off.
        assert_eq!(r(json!({ "mandatory": false, "default_enabled": true })), Some(json!({ "enabled": false })));
        assert_eq!(r(json!({ "mandatory": false })), None);
        assert_eq!(r(Value::Null), None);
    }

    #[test]
    fn tracks_models_that_still_spend_reasoning_tokens() {
        let body = br#"{"data":[
            {"id":"meta/muse-ember-1.1:free","reasoning":{"mandatory":true,"supported_efforts":["max","high","low","minimal"],"default_effort":"max"}},
            {"id":"z-ai/glm-5.3-flash","reasoning":{"mandatory":true,"supported_efforts":["max","high","low"],"default_effort":"max"}},
            {"id":"deepseek/deepseek-v4.1-flash","reasoning":{"mandatory":false,"supported_efforts":["max","high","low","none"],"default_effort":"high"}},
            {"id":"qwen/qwen3.8-flash","reasoning":{"mandatory":false,"default_enabled":true}},
            {"id":"locked/always-thinks","reasoning":{"mandatory":true}},
            {"id":"plain/no-thinking"}
        ]}"#;
        let (map, thinking) = catalog_reasoning(body).unwrap();
        assert_eq!(map["meta/muse-ember-1.1:free"], json!({ "effort": "minimal", "exclude": true }));
        assert!(thinking.contains("meta/muse-ember-1.1:free"));
        assert!(thinking.contains("z-ai/glm-5.3-flash"));
        assert!(thinking.contains("locked/always-thinks"));
        assert!(!thinking.contains("deepseek/deepseek-v4.1-flash"));
        assert!(!thinking.contains("qwen/qwen3.8-flash"));
        assert!(!thinking.contains("plain/no-thinking"));
    }

    #[test]
    fn detects_length_truncation_from_finish_reasons() {
        assert!(is_length_truncated(&json!({ "finish_reason": "length" })));
        assert!(is_length_truncated(&json!({ "finish_reason": null, "native_finish_reason": "MAX_TOKENS" })));
        assert!(is_length_truncated(&json!({ "finish_reason": "stop", "native_finish_reason": "length" })));
        assert!(!is_length_truncated(&json!({ "finish_reason": "stop", "native_finish_reason": "STOP" })));
        assert!(!is_length_truncated(&json!({})));
    }

    #[test]
    fn speech_catalog_merges_prices_and_keeps_only_usable_models() {
        let speech = json!({ "data": [
            { "id": "a/slow", "name": "A: Slow", "output_modalities": [{ "type": "speech", "supported_parameters": {
                "voice": { "type": "enum", "values": ["x", "y"] }, "response_format": { "values": ["mp3", "pcm"] } } }] },
            { "id": "speechify/simba-3.5", "name": "Speechify: Simba 3.5", "output_modalities": [{ "type": "speech", "supported_parameters": {
                "voice": { "type": "enum", "values": ["alicia"] }, "response_format": { "values": ["pcm"] }, "speed": { "type": "range", "min": 0.5, "max": 2 } } }] },
            { "id": "fish/any", "name": "Fish: Any", "output_modalities": [{ "type": "speech", "supported_parameters": {
                "voice": { "type": "unknown" }, "response_format": { "values": ["pcm"] } } }] },
            { "id": "mp3/only", "name": "Mp3: Only", "output_modalities": [{ "type": "speech", "supported_parameters": {
                "voice": { "type": "enum", "values": ["v"] }, "response_format": { "values": ["mp3"] } } }] },
        ]});
        let models = json!({ "data": [
            { "id": "speechify/simba-3.5", "pricing": { "prompt": "0.00001125", "completion": "0" } },
            { "id": "a/slow", "pricing": { "prompt": "0", "completion": "0.00001" } },
        ] });
        let list = parse_speech_catalog(&speech, &models);
        assert_eq!(list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["speechify/simba-3.5", "a/slow"], "recommended first; no-voice-list and mp3-only dropped");
        let simba = &list[0];
        assert_eq!((simba.provider.as_str(), simba.name.as_str()), ("Speechify", "Simba 3.5"));
        assert_eq!(simba.speed, Some([0.5, 2.0]));
        assert!(simba.recommended && simba.note.is_some());
        assert!((simba.price_per_char * 54_000.0 - 0.6075).abs() < 1e-9, "$0.61 per hour of speech");
        assert!(!simba.bills_output);
        assert_eq!((list[1].speed, list[1].price_per_char, list[1].bills_output, list[1].recommended, list[1].note.clone()), (None, 0.0, true, false, None));
    }

    #[test]
    fn english_voices_are_recognised() {
        for v in ["en-US-Harper:MAI-Voice-2.1-Flash", "aura-2-thalia-en", "en_paul_neutral", "gb_jane_sad", "af_heart", "bm_george"] {
            assert!(is_english_voice(v), "{v}");
        }
        for v in ["fr-FR-Marc:MAI-Voice-2.1", "aura-2-agathe-fr", "fr_marie_sad", "jf_alpha", "alicia"] {
            assert!(!is_english_voice(v), "{v}");
        }
    }

    #[test]
    fn classifies_openrouter_402_variants() {
        // Real payload captured from OpenRouter when two Voxtral transcription requests overlapped.
        let in_flight = r#"{"error":{"message":"This request would exceed your available credits given your current in-flight requests. Retry after in-flight requests settle, or add credits.","code":402,"metadata":{"reason":"in_flight_budget_exhausted","limit_source":"openrouter_in_flight_budget","headers":{"Retry-After":"120"}}}}"#;
        let err = classify_402(in_flight, Some("120"));
        assert!(matches!(err, OrError::InFlightBudget(Some(120))), "got {err:?}");
        assert!(err.retryable());

        // Header missing, Retry-After only in metadata.
        let err = classify_402(in_flight, None);
        assert!(matches!(err, OrError::InFlightBudget(Some(120))), "got {err:?}");

        // Key limit exhausted.
        let key_lim = r#"{"error":{"message":"Key limit exceeded","code":402,"metadata":{"limit_source":"openrouter_key_limit"}}}"#;
        let err = classify_402(key_lim, None);
        assert!(matches!(err, OrError::KeyLimit), "got {err:?}");
        assert!(!err.retryable());

        // Account credits exhausted or unrecognised 402 body.
        let no_credits = r#"{"error":{"message":"Insufficient credits","code":402,"metadata":{"limit_source":"openrouter_credits"}}}"#;
        let err = classify_402(no_credits, None);
        assert!(matches!(err, OrError::NoCredits), "got {err:?}");
        assert!(!err.retryable());
        assert!(matches!(classify_402("not json", None), OrError::NoCredits));
    }

    #[test]
    fn pick_hedged_error_prefers_actionable_over_transient() {
        assert!(matches!(pick_hedged_error(OrError::Timeout, OrError::NoCredits), OrError::NoCredits));
        assert!(matches!(pick_hedged_error(OrError::Timeout, OrError::KeyLimit), OrError::KeyLimit));
        // An in-flight budget hold on the hedge is transient, so primary's error stays.
        assert!(matches!(pick_hedged_error(OrError::Timeout, OrError::InFlightBudget(Some(120))), OrError::Timeout));
        assert!(matches!(pick_hedged_error(OrError::NoCredits, OrError::InFlightBudget(Some(120))), OrError::NoCredits));
    }

    #[test]
    fn parse_key_info_combines_key_limit_and_account_credits() {
        let key_json = json!({
            "data": {
                "label": "sk-or-v1-abc",
                "usage": 3.06236575,
                "limit": 10.0,
                "limit_remaining": 6.93763425,
                "limit_reset": null,
                "usage_daily": 0.01,
                "usage_monthly": 1.10,
                "effective_budget": { "limit_usd": 10.0, "remaining_usd": 6.93763425 }
            }
        });
        let credits_json = json!({ "data": { "total_credits": 17.0, "total_usage": 12.148931129 } });
        let info = parse_key_info(&key_json, Some(&credits_json));
        assert_eq!(info.limit, Some(10.0));
        assert!((info.limit_remaining.unwrap() - 6.93763425).abs() < 1e-9);
        assert_eq!(info.account_credits, Some(17.0));
        assert!((info.account_usage.unwrap() - 12.148931129).abs() < 1e-9);
        assert!((info.account_remaining.unwrap() - 4.851068871).abs() < 1e-9);

        // Overdrawn account clamps remaining to 0 instead of going negative.
        let over = json!({ "data": { "total_credits": 5.0, "total_usage": 5.02 } });
        let info = parse_key_info(&key_json, Some(&over));
        assert_eq!(info.account_remaining, Some(0.0));

        // When /credits isn't readable, key fields still populate cleanly.
        let info = parse_key_info(&key_json, None);
        assert_eq!(info.account_remaining, None);
        assert_eq!(info.limit, Some(10.0));
    }

    /// Live, blind: audio models rank the voice auditions in $VOICE_DIR (every .mp3 there, the same
    /// script in each), labelled A, B, C… in a shuffled order so names don't sway them. Writes
    /// $VOICE_DIR/judges.json. `cargo test --lib openrouter::tests::judge_voices -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn judge_voices() {
        let key = crate::secrets::get_key().expect("an OpenRouter key in Credential Manager");
        let dir = std::path::PathBuf::from(std::env::var("VOICE_DIR").expect("VOICE_DIR"));
        let mut clips: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().map(|x| x == "mp3").unwrap_or(false))
            .map(|p| (p.file_stem().unwrap().to_string_lossy().to_string(), std::fs::read(&p).unwrap()))
            .collect();
        let mut report = serde_json::Map::new();
        for (round, model) in ["google/gemini-4-neon", "xiaomi/mimo-v2.6-pro", "google/gemini-4-neon"].iter().enumerate() {
            // A different order each round: position in the list must not decide the ranking.
            clips.sort_by_key(|(n, _)| {
                let h = n.bytes().fold(round as u64 * 7919 + 17, |a, b| a.wrapping_mul(31).wrapping_add(b as u64));
                h % 1009
            });
            let labels: Vec<String> = (0..clips.len()).map(|i| ((b'A' + i as u8) as char).to_string()).collect();
            let mut content = vec![json!({ "type": "text", "text":
                "You are judging text-to-speech voices for a premium desktop voice assistant that speaks short answers aloud. \
                 Every clip reads the same script. Listen to each and score 1-10 on: naturalness (sounds like a real person, \
                 not synthetic), warmth, clarity, prosody (intonation and pacing fit the meaning, the question sounds like a question), \
                 polish (no artifacts, breaths, clipping, odd emphasis or mispronunciation), and fit (would you want this voice as \
                 your everyday assistant). Then rank all clips best to worst. Reply with JSON only: \
                 {\"scores\": {\"A\": {\"naturalness\":n, \"warmth\":n, \"clarity\":n, \"prosody\":n, \"polish\":n, \"fit\":n, \"note\": \"one short sentence\"}, ...}, \"ranking\": [\"A\", ...]}" })];
            for (label, (_, bytes)) in labels.iter().zip(&clips) {
                content.push(json!({ "type": "text", "text": format!("Clip {label}:") }));
                content.push(json!({ "type": "input_audio", "input_audio": { "data": base64::engine::general_purpose::STANDARD.encode(bytes), "format": "mp3" } }));
            }
            let body = json!({ "model": model, "messages": [{ "role": "user", "content": content }], "temperature": 0, "response_format": { "type": "json_object" } });
            let resp = authed(CLIENT.post(format!("{BASE}/chat/completions")), &key).json(&body).timeout(Duration::from_secs(180)).send().await.unwrap();
            let v = check(resp).await.unwrap();
            let text = v["choices"][0]["message"]["content"].as_str().unwrap_or_default();
            let start = text.find('{').unwrap_or(0);
            let end = text.rfind('}').map(|e| e + 1).unwrap_or(text.len());
            let mut parsed: serde_json::Value = serde_json::from_str(&text[start..end]).unwrap_or(json!({ "raw": text }));
            // Put the names back.
            let name_of = |l: &str| labels.iter().position(|x| x == l).map(|i| clips[i].0.clone()).unwrap_or_else(|| l.to_string());
            if let Some(r) = parsed["ranking"].as_array() {
                parsed["ranking"] = json!(r.iter().filter_map(|x| x.as_str()).map(name_of).collect::<Vec<_>>());
            }
            if let Some(s) = parsed["scores"].as_object() {
                parsed["scores"] = json!(s.iter().map(|(k, v)| (name_of(k), v.clone())).collect::<serde_json::Map<_, _>>());
            }
            parsed["cost"] = v["usage"]["cost"].clone();
            println!("{model} round {round}: {}", parsed["ranking"]);
            report.insert(format!("{round}-{model}"), parsed);
        }
        std::fs::write(dir.join("judges.json"), serde_json::to_string_pretty(&report).unwrap()).unwrap();
    }

    /// Live: streams a plain answer and a tool call with the stored key.
    /// `cargo test --lib openrouter::tests::live_stream -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_stream() {
        let key = crate::secrets::get_key().expect("an OpenRouter key in Credential Manager");
        let model = crate::settings::DEFAULT_ASK_MODEL;
        load_reasoning_catalog().await;
        let o = ChatOptions { max_tokens: 300, web_search: false, zdr: false, timeout: Duration::from_secs(30) };
        let tools = vec![json!({ "type": "function", "function": { "name": "set_timer", "description": "Start a countdown timer.",
            "parameters": { "type": "object", "properties": { "seconds": { "type": "integer" } }, "required": ["seconds"] } } })];
        for q in ["In one sentence, why is the sky blue?", "Set a timer for ten minutes."] {
            let t0 = Instant::now();
            let msgs = [json!({ "role": "system", "content": "You are a voice assistant. Be brief." }), json!({ "role": "user", "content": q })];
            let mut pieces = 0;
            let r = chat_stream(&key, model, &msgs, &tools, &o, |_| pieces += 1).await.unwrap();
            println!(
                "{q}\n  first token {} ms, total {} ms, {pieces} pieces, cost ${:.5}\n  text: {:?}\n  tools: {:?}",
                r.first_token_ms,
                t0.elapsed().as_millis(),
                r.cost,
                r.content,
                r.tool_calls.iter().map(|c| format!("{}({})", c.name, c.arguments)).collect::<Vec<_>>()
            );
        }
    }
}
