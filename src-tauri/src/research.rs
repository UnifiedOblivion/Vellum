//! Deep research: the assistant's `research` tool runs here, in the background, so the voice turn
//! isn't held for a minute or two.
//!
//! Plan (one cheap call turns the question into a few search queries), search (the queries run in
//! parallel through OpenRouter's web plugin), read (the best distinct pages are fetched directly
//! and stripped to text), write (one call to the user's Ask model weighs the sources and writes a
//! Markdown report with numbered citations). The report is saved as a research note; the caller
//! (assistant.rs) shows and speaks the summary with an "Open report" button. One research runs at
//! a time, and it can be cancelled by voice.

use crate::openrouter::{self as or, ChatMessage, ChatOptions, OrError, WebHit};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Per page: the whole fetch, connect to last byte.
const PAGE_TIMEOUT: Duration = Duration::from_secs(8);
/// Bytes read from one page before the rest is ignored.
const PAGE_MAX_BYTES: usize = 1_500_000;
/// A page with less readable text than this is skipped (a cookie wall, an app shell).
const PAGE_MIN_CHARS: usize = 300;
/// Pages read from one site at most, so one domain can't fill the report.
const PER_DOMAIN: usize = 2;
/// Search results that weren't read go to the writer as snippets, up to this many.
const SNIPPET_SOURCES: usize = 6;
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Quick,
    Standard,
    Deep,
}

impl Depth {
    pub fn parse(s: &str) -> Depth {
        match s.trim().to_ascii_lowercase().as_str() {
            "quick" | "fast" | "short" => Depth::Quick,
            "deep" | "thorough" | "long" => Depth::Deep,
            _ => Depth::Standard,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Depth::Quick => "quick",
            Depth::Standard => "standard",
            Depth::Deep => "deep",
        }
    }
    /// What the user is told to expect.
    pub fn eta(self) -> &'static str {
        match self {
            Depth::Quick => "under a minute",
            Depth::Standard => "about a minute",
            Depth::Deep => "two or three minutes",
        }
    }
    fn budget(self) -> Budget {
        match self {
            Depth::Quick => Budget { queries: 3, per_query: 4, read: 5, page_chars: 5000, report_tokens: 1600 },
            Depth::Standard => Budget { queries: 4, per_query: 5, read: 7, page_chars: 6000, report_tokens: 2200 },
            Depth::Deep => Budget { queries: 6, per_query: 6, read: 10, page_chars: 6000, report_tokens: 3000 },
        }
    }
}

struct Budget {
    queries: usize,
    per_query: u32,
    read: usize,
    page_chars: usize,
    report_tokens: u32,
}

// ---------- the one running research ----------

/// Cancels a running research: checked between steps, and wakes the step that is waiting.
#[derive(Default)]
pub struct Cancel {
    flag: AtomicBool,
    notify: tokio::sync::Notify,
}

impl Cancel {
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }
    /// Run `f` unless the research is cancelled first.
    async fn guard<T>(&self, f: impl Future<Output = T>) -> Result<T, Failure> {
        // Listening starts before the flag is read, so a cancel in between still wakes this step.
        let woken = self.notify.notified();
        if self.is_cancelled() {
            return Err(Failure::Cancelled);
        }
        tokio::select! {
            r = f => if self.is_cancelled() { Err(Failure::Cancelled) } else { Ok(r) },
            _ = woken => Err(Failure::Cancelled),
        }
    }
}

struct Running {
    question: String,
    started: Instant,
    cancel: Arc<Cancel>,
}

static RUNNING: Lazy<Mutex<Option<Running>>> = Lazy::new(|| Mutex::new(None));

/// Holds the research slot; dropping it frees the slot for the next one.
pub struct Ticket {
    pub cancel: Arc<Cancel>,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut slot = RUNNING.lock();
        if slot.as_ref().is_some_and(|r| Arc::ptr_eq(&r.cancel, &self.cancel)) {
            *slot = None;
        }
    }
}

/// Claim the research slot, or say what is already running: (question, seconds since it started).
pub fn begin(question: &str) -> Result<Ticket, (String, u64)> {
    let mut slot = RUNNING.lock();
    if let Some(r) = slot.as_ref() {
        return Err((r.question.clone(), r.started.elapsed().as_secs()));
    }
    let cancel = Arc::new(Cancel::default());
    *slot = Some(Running { question: question.to_string(), started: Instant::now(), cancel: cancel.clone() });
    Ok(Ticket { cancel })
}

/// Stop the running research; returns its question, or None when nothing is running.
pub fn cancel() -> Option<String> {
    let slot = RUNNING.lock();
    let r = slot.as_ref()?;
    r.cancel.cancel();
    Some(r.question.clone())
}

// ---------- the pipeline ----------

#[derive(Debug)]
pub enum Failure {
    Cancelled,
    Failed(String),
}

impl From<OrError> for Failure {
    fn from(e: OrError) -> Self {
        Failure::Failed(e.to_string())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SourceRef {
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub title: String,
    /// Two or three sentences, plain, to be spoken.
    pub summary: String,
    /// The Markdown report with citations numbered to match `sources`, and a footer.
    pub body: String,
    pub sources: Vec<SourceRef>,
    pub cost: f64,
    pub searches: usize,
    pub pages_read: usize,
    pub ms: u64,
}

impl Report {
    /// The note's sources column: the JSON list the Notes page reads (`parseSources`).
    pub fn sources_json(&self) -> String {
        Value::Array(self.sources.iter().map(|s| json!({ "url": s.url, "title": s.title })).collect()).to_string()
    }
}

/// A page read in full.
#[derive(Debug, Clone)]
struct Page {
    url: String,
    title: String,
    text: String,
    published: String,
}

/// Plan, search, read, write. `progress` gets a short label as each step starts.
pub async fn run(key: &str, model: &str, zdr: bool, question: &str, depth: Depth, cancel: &Cancel, progress: &(dyn Fn(&str) + Send + Sync)) -> Result<Report, Failure> {
    let t0 = Instant::now();
    let b = depth.budget();
    let mut cost = 0.0;
    let today = chrono::Local::now().format("%A %-d %B %Y").to_string();

    // Plan.
    progress("Planning searches…");
    let plan_prompt = format!(
        "Break the user's research question into {n} focused web search queries that together cover it from different angles: \
         the core facts and numbers, comparisons or alternatives, recent developments, official or expert sources, and downsides or criticism. \
         Each query is short, the way a person types into a search engine; add the year when recency matters. Today is {today}. \
         Reply with a JSON array of {n} strings and nothing else.",
        n = b.queries
    );
    let opts = ChatOptions { max_tokens: 400, web_search: false, zdr, timeout: Duration::from_secs(25) };
    let queries = match cancel.guard(or::chat_priced(key, model, &[ChatMessage::system(plan_prompt), ChatMessage::user(question)], &opts)).await? {
        Ok((text, _, c)) => {
            cost += c;
            parse_queries(&text, question, b.queries)
        }
        Err(e) if !e.retryable() => return Err(e.into()),
        Err(e) => {
            log::warn!("research: planning failed ({e}); searching the question itself");
            vec![question.to_string()]
        }
    };
    log::info!("research: {} queries planned", queries.len());

    // Search, in parallel.
    progress(&format!("Running {} {}…", queries.len(), if queries.len() == 1 { "search" } else { "searches" }));
    let mut set = tokio::task::JoinSet::new();
    for (i, q) in queries.iter().enumerate() {
        let (key, model, q) = (key.to_string(), model.to_string(), q.clone());
        let n = b.per_query;
        set.spawn(async move { (i, or::web_results(&key, &model, &q, n, zdr).await) });
    }
    let mut results: Vec<Vec<WebHit>> = vec![vec![]; queries.len()];
    let mut first_err: Option<OrError> = None;
    let joined = cancel
        .guard(async {
            let mut out = vec![];
            while let Some(r) = set.join_next().await {
                if let Ok(r) = r {
                    out.push(r);
                }
            }
            out
        })
        .await;
    let joined = match joined {
        Ok(j) => j,
        Err(e) => {
            set.abort_all();
            return Err(e);
        }
    };
    for (i, r) in joined {
        match r {
            Ok((hits, c)) => {
                cost += c;
                results[i] = hits;
            }
            Err(e) => {
                log::warn!("research: search {i} failed: {e}");
                first_err.get_or_insert(e);
            }
        }
    }
    let candidates = rank_hits(&results);
    if candidates.is_empty() {
        return Err(match first_err {
            Some(e) => e.into(),
            None => Failure::Failed("no usable pages were found".into()),
        });
    }

    // Read the best distinct pages, in parallel.
    let picked = pick_for_reading(&candidates, b.read);
    progress(&format!("Reading {} {}…", picked.len(), if picked.len() == 1 { "page" } else { "pages" }));
    let mut set = tokio::task::JoinSet::new();
    for (rank, c) in picked.iter().enumerate() {
        let url = c.url.clone();
        let cap = b.page_chars;
        set.spawn(async move { (rank, url.clone(), fetch_page(&url, cap).await) });
    }
    let fetched = cancel
        .guard(async {
            let mut out = vec![];
            while let Some(r) = set.join_next().await {
                if let Ok(r) = r {
                    out.push(r);
                }
            }
            out
        })
        .await;
    let mut fetched = match fetched {
        Ok(f) => f,
        Err(e) => {
            set.abort_all();
            return Err(e);
        }
    };
    fetched.sort_by_key(|(rank, _, _)| *rank);
    let mut pages: Vec<(String, Page)> = vec![];
    for (_, asked, r) in fetched {
        match r {
            Ok(p) => pages.push((asked, p)),
            Err(e) => log::info!("research: skipped {} ({e})", domain(&asked)),
        }
    }
    log::info!("research: read {} of {} pages", pages.len(), picked.len());

    // The writer's sources: pages read in full, then the best snippets of the rest.
    let mut sources: Vec<Evidence> = vec![];
    for (asked, p) in &pages {
        let title = if p.title.is_empty() { candidates.iter().find(|c| c.url == *asked).map(|c| c.title.clone()).unwrap_or_default() } else { p.title.clone() };
        sources.push(Evidence { url: p.url.clone(), title, text: p.text.clone(), published: p.published.clone(), full: true });
    }
    for c in &candidates {
        if sources.len() >= pages.len() + SNIPPET_SOURCES {
            break;
        }
        let read = pages.iter().any(|(asked, p)| *asked == c.url || normalize_url(&p.url) == normalize_url(&c.url));
        if !read && c.snippet.chars().count() >= 40 {
            sources.push(Evidence { url: c.url.clone(), title: c.title.clone(), text: c.snippet.clone(), published: String::new(), full: false });
        }
    }
    if sources.is_empty() {
        return Err(Failure::Failed("none of the pages could be read".into()));
    }

    // Weigh and write.
    progress("Writing report…");
    let write_prompt = writer_prompt(&today);
    let pack = evidence_pack(question, &sources);
    let opts = ChatOptions { max_tokens: b.report_tokens, web_search: false, zdr, timeout: Duration::from_secs(150) };
    let (text, _, c) = cancel.guard(or::chat_priced(key, model, &[ChatMessage::system(write_prompt), ChatMessage::user(pack)], &opts)).await??;
    cost += c;
    let written = parse_written(&text);
    if written.report.trim().is_empty() {
        return Err(Failure::Failed("the model returned an empty report".into()));
    }
    let refs: Vec<SourceRef> = sources.iter().map(|s| SourceRef { url: s.url.clone(), title: s.title.clone() }).collect();
    let (mut body, cited) = number_citations(&written.report, &refs);
    let summary = if written.summary.is_empty() { spoken(&first_paragraph(&body)) } else { spoken(&written.summary) };
    let title = if written.title.is_empty() { title_from_question(question) } else { written.title };
    let ms = t0.elapsed().as_millis() as u64;
    body.push_str(&format!(
        "\n\n---\n_Researched {} · {} searches · {} pages read · ${:.3} · {} s_",
        chrono::Local::now().format("%-d %b %Y"),
        queries.len(),
        pages.len(),
        cost,
        ms / 1000
    ));
    log::info!("research: {} searches, {} pages read, {} sources cited, ${cost:.4}, {ms} ms", queries.len(), pages.len(), cited.len());
    Ok(Report { title, summary, body, sources: cited, cost, searches: queries.len(), pages_read: pages.len(), ms })
}

struct Evidence {
    url: String,
    title: String,
    text: String,
    published: String,
    /// Read in full (false: only the search engine's snippet).
    full: bool,
}

fn writer_prompt(today: &str) -> String {
    format!(
        "You are a careful research analyst. Answer the user's question using ONLY the numbered sources below. Today is {today}.\n\
         Rules:\n\
         - Claim only what the source text supports. Cite every factual claim with its source number in square brackets, like [2] or [1][4]. Never cite a number that isn't listed.\n\
         - Sources marked \"search snippet only\" were not read in full: treat them as weaker evidence.\n\
         - Weigh the sources: prefer official, primary and independent ones, larger studies, and recent dates. When sources disagree, say so and say which looks more reliable and why.\n\
         - Watch the dates: flag figures that may be out of date.\n\
         - If the evidence is thin, missing or conflicting, say so plainly instead of guessing.\n\
         Reply in exactly this layout:\n\
         TITLE: a short title for the report, under 8 words\n\
         SUMMARY: the answer in two or three plain sentences to be read aloud: no citations, no markdown, no URLs\n\
         REPORT:\n\
         The answer in two or three sentences, with citations.\n\n\
         ## Key findings\n\
         - One finding per bullet, each with citations.\n\n\
         ## How sure\n\
         - **Agreement:** which findings several independent sources back.\n\
         - **Disagreements:** where sources conflict, and which to trust.\n\
         - **Recency:** how current the evidence is.\n\
         - **Gaps:** what the sources don't settle.\n\n\
         Add a ## Details section only if it helps. Don't write a Sources or References list; it is added for you."
    )
}

fn evidence_pack(question: &str, sources: &[Evidence]) -> String {
    let mut p = format!("Question: {question}\n\nSources:\n");
    for (i, s) in sources.iter().enumerate() {
        p.push_str(&format!("\n[{}] {} ({})\nURL: {}\n", i + 1, if s.title.is_empty() { domain(&s.url) } else { s.title.clone() }, domain(&s.url), s.url));
        if !s.published.is_empty() {
            p.push_str(&format!("Published: {}\n", s.published));
        }
        p.push_str(if s.full { "Text (page read in full):\n" } else { "Text (search snippet only):\n" });
        p.push_str(s.text.trim());
        p.push('\n');
    }
    p
}

// ---------- planning ----------

/// The search queries from the planner's reply: a JSON array (fenced or not), or failing that one
/// query per line of a list. Never empty: the question itself is the last resort.
pub fn parse_queries(reply: &str, question: &str, max: usize) -> Vec<String> {
    let mut found: Vec<String> = vec![];
    let body = strip_fences(reply);
    if let (Some(a), Some(z)) = (body.find('['), body.rfind(']')) {
        if a < z {
            if let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&body[a..=z]) {
                for it in items {
                    let q = match &it {
                        Value::String(s) => s.clone(),
                        Value::Object(o) => o.get("query").or_else(|| o.get("q")).and_then(|v| v.as_str()).unwrap_or_default().to_string(),
                        _ => String::new(),
                    };
                    found.push(q);
                }
            }
        }
    }
    if found.is_empty() {
        for line in body.lines() {
            let mut l = line.trim();
            l = l.trim_start_matches(['-', '*', '•', ' ']);
            // "1." / "2)" numbering
            let digits = l.chars().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 && l[digits..].starts_with(['.', ')']) {
                l = &l[digits + 1..];
            }
            let l = l.trim().trim_end_matches(',').trim().trim_matches(['"', '\'', '`', '“', '”']).trim();
            // Prose around the list ("Here are the queries:") isn't a query.
            if l.is_empty() || l.ends_with(':') || l.starts_with('[') || l.starts_with(']') {
                continue;
            }
            found.push(l.to_string());
        }
    }
    let mut out: Vec<String> = vec![];
    for q in found {
        let q = q.split_whitespace().collect::<Vec<_>>().join(" ");
        if q.is_empty() || q.chars().count() > 200 || out.iter().any(|x| x.eq_ignore_ascii_case(&q)) {
            continue;
        }
        out.push(q);
        if out.len() >= max.max(1) {
            break;
        }
    }
    if out.is_empty() {
        out.push(question.trim().to_string());
    }
    out
}

fn strip_fences(s: &str) -> String {
    s.lines().filter(|l| !l.trim_start().starts_with("```")).collect::<Vec<_>>().join("\n")
}

// ---------- search results ----------

/// A distinct search result, merged across queries.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub url: String,
    pub title: String,
    pub snippet: String,
    /// How many queries found it.
    pub found: usize,
    /// Its best position in any query's results (0 is first).
    pub best: usize,
}

/// Merge every query's results into one list without duplicates (the same page under another
/// spelling of its URL counts once), best first: found by more queries, then ranked higher.
/// Only https pages: the Notes page opens nothing else.
pub fn rank_hits(results: &[Vec<WebHit>]) -> Vec<Candidate> {
    let mut out: Vec<(String, Candidate)> = vec![];
    for hits in results {
        let mut seen_here: Vec<String> = vec![];
        for (rank, h) in hits.iter().enumerate() {
            if !h.url.starts_with("https://") {
                continue;
            }
            let k = normalize_url(&h.url);
            if seen_here.contains(&k) {
                continue;
            }
            seen_here.push(k.clone());
            match out.iter_mut().find(|(key, _)| *key == k) {
                Some((_, c)) => {
                    c.found += 1;
                    c.best = c.best.min(rank);
                    if c.snippet.len() < h.snippet.len() {
                        c.snippet = h.snippet.clone();
                    }
                    if c.title.is_empty() {
                        c.title = h.title.clone();
                    }
                }
                None => out.push((k, Candidate { url: h.url.clone(), title: h.title.clone(), snippet: h.snippet.clone(), found: 1, best: rank })),
            }
        }
    }
    let mut list: Vec<Candidate> = out.into_iter().map(|(_, c)| c).collect();
    // Stable: equal candidates keep the order the searches returned them in.
    list.sort_by(|a, b| b.found.cmp(&a.found).then(a.best.cmp(&b.best)));
    list
}

/// The pages to read: the best candidates, at most PER_DOMAIN from one site, skipping what can't
/// be read as a web page (PDFs, video).
fn pick_for_reading(list: &[Candidate], n: usize) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = vec![];
    for c in list {
        if out.len() >= n {
            break;
        }
        if !readable(&c.url) {
            continue;
        }
        let d = domain(&c.url);
        if out.iter().filter(|o| domain(&o.url) == d).count() >= PER_DOMAIN {
            continue;
        }
        out.push(c.clone());
    }
    out
}

fn readable(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
    let d = domain(url);
    !(path.ends_with(".pdf") || path.ends_with(".zip") || path.ends_with(".mp4") || path.ends_with(".mp3"))
        && !["youtube.com", "youtu.be", "vimeo.com", "tiktok.com", "instagram.com", "facebook.com", "x.com", "twitter.com"].iter().any(|v| d == *v || d.ends_with(&format!(".{v}")))
}

/// The site a URL belongs to, without "www." ("" when it doesn't parse).
pub fn domain(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase())).map(|h| h.trim_start_matches("www.").to_string()).unwrap_or_default()
}

/// One spelling per page: host without "www.", no fragment, no tracking parameters, no trailing
/// slash, scheme ignored. Unparseable URLs are returned as they are.
pub fn normalize_url(url: &str) -> String {
    let Ok(u) = url::Url::parse(url.trim()) else { return url.trim().to_string() };
    let host = u.host_str().unwrap_or_default().to_ascii_lowercase();
    let host = host.trim_start_matches("www.");
    let path = u.path().trim_end_matches('/');
    let keep: Vec<String> = u
        .query_pairs()
        .filter(|(k, _)| {
            let k = k.to_ascii_lowercase();
            !(k.starts_with("utm_") || ["fbclid", "gclid", "msclkid", "ref", "ref_src", "mc_cid", "mc_eid", "srsltid"].contains(&k.as_str()))
        })
        .map(|(k, v)| if v.is_empty() { k.to_string() } else { format!("{k}={v}") })
        .collect();
    let port = u.port().map(|p| format!(":{p}")).unwrap_or_default();
    if keep.is_empty() {
        format!("{host}{port}{path}")
    } else {
        format!("{host}{port}{path}?{}", keep.join("&"))
    }
}

// ---------- reading pages ----------

/// An https address on the public internet: not localhost, nor a loopback, private, link-local or
/// unspecified IP written as the host.
fn public_https(u: &reqwest::Url) -> bool {
    if u.scheme() != "https" {
        return false;
    }
    match u.host() {
        Some(url::Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            d != "localhost" && !d.ends_with(".localhost")
        }
        Some(url::Host::Ipv4(ip)) => !(ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified() || ip.is_broadcast()),
        Some(url::Host::Ipv6(ip)) => {
            let seg = ip.segments()[0];
            !(ip.is_loopback() || ip.is_unspecified() || (seg & 0xfe00) == 0xfc00 || (seg & 0xffc0) == 0xfe80)
        }
        None => false,
    }
}

static WEB: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .user_agent(UA)
        // A page found on the web can redirect anywhere: follow only to public https addresses,
        // never to this PC or the local network (the request would be made before any check).
        .redirect(reqwest::redirect::Policy::custom(|a| {
            // `previous` includes the first address, so this allows five redirects, as
            // reqwest's own `Policy::limited(5)` would.
            if a.previous().len() > 5 || !public_https(a.url()) {
                a.stop()
            } else {
                a.follow()
            }
        }))
        .connect_timeout(Duration::from_secs(5))
        .timeout(PAGE_TIMEOUT)
        .gzip(true)
        .build()
        .expect("http client")
});

/// Fetch one page (one request, a normal browser UA, redirects followed) and keep its readable
/// text, cut to `cap` characters.
async fn fetch_page(url: &str, cap: usize) -> Result<Page, String> {
    let mut resp = WEB
        .get(url)
        .header(reqwest::header::ACCEPT, "text/html,application/xhtml+xml;q=0.9,text/plain;q=0.8")
        .header(reqwest::header::ACCEPT_LANGUAGE, "en;q=0.9,*;q=0.5")
        .send()
        .await
        .map_err(|e| if e.is_timeout() { "timed out".to_string() } else { "unreachable".to_string() })?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let final_url = resp.url().to_string();
    if !final_url.starts_with("https://") {
        return Err("redirected off https".into());
    }
    let ctype = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("text/html").to_ascii_lowercase();
    let plain = ctype.starts_with("text/plain");
    if !(ctype.contains("html") || plain) {
        return Err(format!("not a web page ({})", ctype.split(';').next().unwrap_or_default()));
    }
    let mut bytes: Vec<u8> = vec![];
    loop {
        match resp.chunk().await {
            Ok(Some(c)) => {
                bytes.extend_from_slice(&c);
                if bytes.len() >= PAGE_MAX_BYTES {
                    break;
                }
            }
            Ok(None) => break,
            // A slow tail: keep what arrived.
            Err(_) if !bytes.is_empty() => break,
            Err(_) => return Err("timed out".into()),
        }
    }
    let raw = String::from_utf8_lossy(&bytes);
    let x = if plain { Extracted { title: String::new(), text: tidy(&raw), published: String::new() } } else { html_to_text(&raw) };
    if x.text.chars().count() < PAGE_MIN_CHARS {
        return Err("too little text".into());
    }
    Ok(Page { url: final_url, title: x.title, text: cut(&x.text, cap), published: x.published })
}

/// Cut text to about `max` characters at a paragraph or sentence end.
fn cut(text: &str, max: usize) -> String {
    let Some((at, _)) = text.char_indices().nth(max) else { return text.to_string() };
    let head = &text[..at];
    let end = head.rfind("\n\n").filter(|i| *i > at / 2).or_else(|| head.rfind(". ").map(|i| i + 1).filter(|i| *i > at / 2)).unwrap_or(at);
    format!("{} …", head[..end].trim_end())
}

#[derive(Debug, Default, PartialEq)]
pub struct Extracted {
    pub title: String,
    pub text: String,
    /// The publication date the page states, as written ("" when none).
    pub published: String,
}

/// Elements whose contents are never page text.
const SKIP: [&str; 13] = ["script", "style", "noscript", "svg", "nav", "footer", "aside", "form", "template", "iframe", "button", "select", "head"];
/// Elements that stand as their own paragraph (a blank line before and after).
const PARA: [&str; 19] = ["p", "section", "article", "main", "header", "blockquote", "pre", "table", "ul", "ol", "dl", "figure", "hr", "h1", "h2", "h3", "h4", "h5", "h6"];
/// Elements that start a new line.
const LINE: [&str; 7] = ["div", "br", "tr", "dt", "dd", "figcaption", "li"];
/// Marks a paragraph break inside strip_tags' output; source whitespace never makes one.
const BREAK: char = '\u{1}';

/// A page's readable text: the article (or main) element when it holds enough text, else the
/// whole page, without scripts, styles, navigation, footers, forms or asides; entities decoded,
/// whitespace collapsed, one paragraph per line with a blank line between blocks.
pub fn html_to_text(html: &str) -> Extracted {
    let lower = html.to_ascii_lowercase();
    let title = element_text(html, &lower, "title").or_else(|| meta(html, &lower, "og:title")).unwrap_or_default();
    let published = meta(html, &lower, "article:published_time")
        .or_else(|| meta(html, &lower, "date"))
        .or_else(|| json_field(html, "datePublished"))
        .or_else(|| attr_after(html, &lower, "<time", "datetime"))
        .unwrap_or_default();
    let mut text = String::new();
    for tag in ["article", "main"] {
        if let (Some(a), Some(z)) = (find_open(&lower, tag, 0), lower.rfind(&format!("</{tag}>"))) {
            if a < z {
                let t = strip_tags(&html[a..z], &lower[a..z]);
                if t.chars().count() >= 400 {
                    text = t;
                    break;
                }
            }
        }
    }
    if text.is_empty() {
        let start = find_open(&lower, "body", 0).unwrap_or(0);
        text = strip_tags(&html[start..], &lower[start..]);
    }
    Extracted { title: tidy(&decode_entities(&title)).replace('\n', " "), text, published: decode_entities(&published).trim().to_string() }
}

/// The index of `<tag` followed by whitespace, `>` or `/`.
fn find_open(lower: &str, tag: &str, from: usize) -> Option<usize> {
    let pat = format!("<{tag}");
    let mut at = from;
    while let Some(i) = lower[at..].find(&pat) {
        let i = at + i;
        match lower.as_bytes().get(i + pat.len()) {
            Some(b) if b.is_ascii_whitespace() || *b == b'>' || *b == b'/' => return Some(i),
            None => return None,
            _ => at = i + pat.len(),
        }
    }
    None
}

fn element_text(html: &str, lower: &str, tag: &str) -> Option<String> {
    let a = find_open(lower, tag, 0)?;
    let open_end = lower[a..].find('>')? + a + 1;
    let z = lower[open_end..].find(&format!("</{tag}"))? + open_end;
    let t = html[open_end..z].trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// The content of `<meta property|name="key" content="…">`.
fn meta(html: &str, lower: &str, key: &str) -> Option<String> {
    let mut at = 0;
    while let Some(i) = find_open(lower, "meta", at) {
        let end = lower[i..].find('>').map(|e| i + e).unwrap_or(lower.len());
        let tag_l = &lower[i..end];
        if [format!("property=\"{key}\""), format!("name=\"{key}\""), format!("property='{key}'"), format!("name='{key}'")].iter().any(|p| tag_l.contains(p.as_str())) {
            if let Some(v) = attr(&html[i..end], tag_l, "content") {
                return Some(v);
            }
        }
        at = end;
    }
    None
}

/// An attribute's value inside one tag (`tag_l` is the same tag lowercased).
fn attr(tag: &str, tag_l: &str, name: &str) -> Option<String> {
    let mut at = 0;
    while let Some(i) = tag_l[at..].find(name) {
        let i = at + i;
        at = i + name.len();
        let before_ok = i == 0 || tag_l.as_bytes()[i - 1].is_ascii_whitespace();
        let rest = tag_l[at..].trim_start();
        if !before_ok || !rest.starts_with('=') {
            continue;
        }
        let vstart = tag.len() - tag[at..].trim_start().len() + 1;
        let v = tag[vstart..].trim_start();
        let (q, body) = match v.chars().next() {
            Some(q @ ('"' | '\'')) => (Some(q), &v[1..]),
            _ => (None, v),
        };
        let end = match q {
            Some(q) => body.find(q).unwrap_or(body.len()),
            None => body.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(body.len()),
        };
        let val = body[..end].trim();
        return (!val.is_empty()).then(|| val.to_string());
    }
    None
}

fn attr_after(html: &str, lower: &str, open: &str, name: &str) -> Option<String> {
    let i = lower.find(open)?;
    let end = lower[i..].find('>').map(|e| i + e)?;
    attr(&html[i..end], &lower[i..end], name)
}

/// `"field": "value"` in embedded JSON-LD.
fn json_field(html: &str, field: &str) -> Option<String> {
    let i = html.find(&format!("\"{field}\""))? + field.len() + 2;
    let rest = html[i..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let end = rest.find('"')?;
    let v = &rest[..end];
    (!v.is_empty() && v.len() < 60).then(|| v.to_string())
}

/// The text of an HTML fragment (`lower` is the same fragment lowercased, so byte positions match).
fn strip_tags(html: &str, lower: &str) -> String {
    let b = lower.as_bytes();
    let mut out = String::with_capacity(html.len() / 3);
    // Line breaks in the source are only spaces in a page.
    let text = |out: &mut String, s: &str| out.extend(s.chars().map(|c| if c.is_whitespace() { ' ' } else { c }));
    let mut i = 0;
    let mut text_from = 0;
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        text(&mut out, &html[text_from..i]);
        if lower[i..].starts_with("<!--") {
            i = lower[i..].find("-->").map(|e| i + e + 3).unwrap_or(b.len());
            text_from = i;
            continue;
        }
        let close = b.get(i + 1) == Some(&b'/');
        let name_at = if close { i + 2 } else { i + 1 };
        let name_len = lower[name_at..].bytes().take_while(|c| c.is_ascii_alphanumeric()).count();
        if name_len == 0 {
            // A bare "<" in text.
            out.push('<');
            i += 1;
            text_from = i;
            continue;
        }
        let name = &lower[name_at..name_at + name_len];
        let tag_end = tag_end(b, name_at + name_len);
        let self_closing = tag_end >= 2 && b[tag_end - 2] == b'/';
        if !close && !self_closing && SKIP.contains(&name) {
            // Skip to the matching close tag (nested ones of the same name included).
            i = skip_element(lower, name, tag_end);
            text_from = i;
            continue;
        }
        if PARA.contains(&name) {
            out.push('\n');
            out.push(BREAK);
            out.push('\n');
        } else if LINE.contains(&name) {
            out.push('\n');
            if name == "li" && !close {
                out.push_str("- ");
            }
        } else if matches!(name, "td" | "th") {
            out.push(' ');
        }
        i = tag_end;
        text_from = i;
    }
    if text_from < html.len() {
        text(&mut out, &html[text_from..]);
    }
    paragraphs(&decode_entities(&out))
}

/// strip_tags' lines: spaces collapsed, empty lines dropped, one blank line where a BREAK was.
fn paragraphs(s: &str) -> String {
    let mut out: Vec<String> = vec![];
    let mut blank = false;
    for line in s.lines() {
        if line.contains(BREAK) {
            blank = !out.is_empty();
        }
        let l = line.split(|c: char| c.is_whitespace() || c == BREAK).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        if l.is_empty() || l == "-" {
            continue;
        }
        if blank {
            out.push(String::new());
            blank = false;
        }
        out.push(l);
    }
    out.join("\n")
}

/// Just past the `>` that ends a tag starting before `from`, quotes respected.
fn tag_end(b: &[u8], from: usize) -> usize {
    let mut q: Option<u8> = None;
    let mut i = from;
    while i < b.len() {
        match (q, b[i]) {
            (None, b'"' | b'\'') => q = Some(b[i]),
            (Some(c), x) if x == c => q = None,
            (None, b'>') => return i + 1,
            _ => {}
        }
        i += 1;
    }
    b.len()
}

/// Just past the close tag matching an open `name` element whose open tag ended at `from`.
fn skip_element(lower: &str, name: &str, from: usize) -> usize {
    let close = format!("</{name}");
    let mut depth = 1;
    let mut at = from;
    loop {
        let next_close = lower[at..].find(&close).map(|i| at + i);
        // Scripts and styles don't nest; their text may even contain "<script".
        let next_open = if matches!(name, "script" | "style" | "template") { None } else { find_open(lower, name, at) };
        match (next_open, next_close) {
            (Some(o), Some(c)) if o < c => {
                depth += 1;
                at = o + name.len() + 1;
            }
            (_, Some(c)) => {
                depth -= 1;
                let end = tag_end(lower.as_bytes(), c + close.len());
                if depth == 0 {
                    return end;
                }
                at = end;
            }
            (_, None) => return lower.len(),
        }
    }
}

/// Decode the entities pages actually use: the XML five, &nbsp;, typographic quotes and dashes,
/// and every numeric one. Unknown names stay as written.
pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest[1..].find(|c: char| c == ';' || c == '&' || c.is_whitespace()).map(|e| e + 1);
        let decoded = match end {
            Some(e) if rest.as_bytes()[e] == b';' && e <= 12 => entity(&rest[1..e]).map(|c| (c, e + 1)),
            _ => None,
        };
        match decoded {
            Some((c, used)) => {
                out.push_str(&c);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<String> {
    if let Some(n) = name.strip_prefix('#') {
        let code = match n.strip_prefix(['x', 'X']) {
            Some(h) => u32::from_str_radix(h, 16).ok()?,
            None => n.parse().ok()?,
        };
        return char::from_u32(code).filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).map(|c| c.to_string());
    }
    let c = match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" | "#39" => "'",
        "nbsp" | "ensp" | "emsp" | "thinsp" => " ",
        "mdash" => "—",
        "ndash" => "–",
        "hellip" => "…",
        "lsquo" => "‘",
        "rsquo" => "’",
        "ldquo" => "“",
        "rdquo" => "”",
        "laquo" => "«",
        "raquo" => "»",
        "middot" => "·",
        "bull" => "•",
        "copy" => "©",
        "reg" => "®",
        "trade" => "™",
        "deg" => "°",
        "euro" => "€",
        "pound" => "£",
        "times" => "×",
        "minus" => "−",
        "shy" | "zwj" | "zwnj" => "",
        _ => return None,
    };
    Some(c.to_string())
}

/// Collapse spaces within lines, trim them, and keep at most one blank line between blocks.
pub fn tidy(s: &str) -> String {
    let mut out: Vec<String> = vec![];
    let mut blank = false;
    for line in s.replace('\u{a0}', " ").replace('\r', "").lines() {
        let l = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if l.is_empty() || l == "-" {
            blank = !out.is_empty();
            continue;
        }
        if blank {
            out.push(String::new());
            blank = false;
        }
        out.push(l);
    }
    out.join("\n")
}

// ---------- the written report ----------

#[derive(Debug, Default, PartialEq)]
pub struct Written {
    pub title: String,
    pub summary: String,
    pub report: String,
}

/// Split the writer's reply into its TITLE, SUMMARY and REPORT parts. A reply that ignored the
/// layout is all report.
pub fn parse_written(reply: &str) -> Written {
    let text = reply.trim();
    // A model that wrapped everything in a fence.
    let text = if text.starts_with("```") { strip_fences(text) } else { text.to_string() };
    let mut w = Written::default();
    let mut report: Vec<&str> = vec![];
    let mut in_report = false;
    for line in text.lines() {
        let t = line.trim().trim_start_matches(['*', '#', ' ']).trim_end_matches('*');
        if !in_report {
            let upper = t.to_ascii_uppercase();
            if let Some(v) = upper.strip_prefix("TITLE:").map(|_| t[6..].trim()) {
                w.title = v.trim_matches(['*', '"', ' ']).to_string();
                continue;
            }
            if upper.starts_with("SUMMARY:") {
                w.summary = t[8..].trim_matches(['*', ' ']).to_string();
                continue;
            }
            if upper.starts_with("REPORT:") {
                in_report = true;
                let rest = t[7..].trim();
                if !rest.is_empty() {
                    report.push(rest);
                }
                continue;
            }
            // The summary ran onto a second line.
            if !w.summary.is_empty() && !t.is_empty() && report.is_empty() && !line.trim_start().starts_with('#') {
                w.summary.push(' ');
                w.summary.push_str(t);
                continue;
            }
        }
        report.push(line);
    }
    w.report = report.join("\n").trim().to_string();
    if !in_report && w.title.is_empty() && w.summary.is_empty() {
        w.report = text.trim().to_string();
    }
    w
}

/// Renumber the report's citations by first use, so [1] is the first source cited and the
/// sources list holds exactly the cited sources in that order. Citations of numbers that aren't
/// sources are dropped, and any Sources / References section the model wrote is removed (the
/// note's own list replaces it). With no citations at all, every source is listed.
pub fn number_citations(report: &str, sources: &[SourceRef]) -> (String, Vec<SourceRef>) {
    static CITE: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"\[(\d+(?:\s*[,–\-]\s*\d+)*)\]").unwrap());
    let report = drop_sources_section(report);
    let mut order: Vec<usize> = vec![];
    let mut out = String::with_capacity(report.len());
    let mut last = 0;
    for m in CITE.find_iter(&report) {
        // "[2](https://…)" is a link, not a citation.
        if report[m.end()..].starts_with('(') {
            continue;
        }
        let mut nums: Vec<usize> = vec![];
        for part in m.as_str()[1..m.len() - 1].split(',') {
            let part = part.trim();
            let (a, z) = match part.split_once(['-', '–']) {
                Some((a, z)) => (a.trim().parse::<usize>().unwrap_or(0), z.trim().parse::<usize>().unwrap_or(0)),
                None => (part.parse::<usize>().unwrap_or(0), part.parse::<usize>().unwrap_or(0)),
            };
            if a == 0 || z < a || z - a > 20 {
                continue;
            }
            for n in a..=z {
                if n <= sources.len() && !nums.contains(&n) {
                    nums.push(n);
                }
            }
        }
        let mut before = &report[last..m.start()];
        if nums.is_empty() {
            // Drop the citation and the space before it.
            before = before.trim_end_matches(' ');
            out.push_str(before);
            last = m.end();
            continue;
        }
        out.push_str(before);
        let new: Vec<String> = nums
            .iter()
            .map(|n| {
                let at = order.iter().position(|o| o == n).unwrap_or_else(|| {
                    order.push(*n);
                    order.len() - 1
                });
                format!("[{}]", at + 1)
            })
            .collect();
        out.push_str(&new.join(""));
        last = m.end();
    }
    out.push_str(&report[last..]);
    let list = if order.is_empty() { sources.to_vec() } else { order.iter().map(|n| sources[n - 1].clone()).collect() };
    (out.trim().to_string(), list)
}

/// Remove a "Sources" / "References" heading and everything under it, up to the next heading of
/// the same or a higher level.
fn drop_sources_section(report: &str) -> String {
    let lines: Vec<&str> = report.lines().collect();
    let level = |l: &str| -> Option<usize> {
        let t = l.trim_start();
        let n = t.chars().take_while(|c| *c == '#').count();
        (n > 0 && t[n..].starts_with(' ')).then_some(n)
    };
    let is_sources = |l: &str| {
        let t = l.trim().trim_start_matches('#').trim().trim_matches(['*', ':', ' ']).to_ascii_lowercase();
        matches!(t.as_str(), "sources" | "references" | "sources and references" | "bibliography" | "citations")
    };
    let mut out: Vec<&str> = vec![];
    let mut skipping: Option<usize> = None;
    for l in lines {
        if let Some(lv) = skipping {
            match level(l) {
                Some(n) if n <= lv => skipping = None,
                _ => continue,
            }
        }
        if is_sources(l) {
            // A bare "Sources:" line counts as a level-2 heading.
            skipping = Some(level(l).unwrap_or(2));
            continue;
        }
        out.push(l);
    }
    out.join("\n").trim_end().to_string()
}

/// Text made for the voice: no citations, markdown or URLs, at most three sentences.
pub fn spoken(s: &str) -> String {
    static CITE: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"\s*\[\d+(?:\s*[,–\-]\s*\d+)*\]").unwrap());
    static LINK: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"\[([^\]]+)\]\([^)]*\)").unwrap());
    static URL: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"https?://\S+").unwrap());
    let t = LINK.replace_all(s, "$1");
    let t = CITE.replace_all(&t, "");
    let t = URL.replace_all(&t, "");
    let t: String = t.chars().filter(|c| !matches!(c, '*' | '_' | '#' | '`')).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    // At most three sentences.
    let mut n = 0;
    for (i, c) in t.char_indices() {
        if matches!(c, '.' | '!' | '?') && t[i + c.len_utf8()..].starts_with(' ') {
            n += 1;
            if n == 3 {
                return t[..i + c.len_utf8()].to_string();
            }
        }
    }
    t
}

fn first_paragraph(body: &str) -> String {
    body.split("\n\n").map(str::trim).find(|p| !p.is_empty() && !p.starts_with('#')).unwrap_or_default().to_string()
}

fn title_from_question(q: &str) -> String {
    let q = q.trim().trim_end_matches(['?', '.', '!']);
    let q = q.strip_prefix("research ").or_else(|| q.strip_prefix("Research ")).unwrap_or(q);
    let mut t: String = q.chars().take(70).collect();
    if q.chars().count() > 70 {
        t.push('…');
    }
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => "Research".into(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn redirects_stay_on_the_public_web() {
        let ok = |s: &str| super::public_https(&reqwest::Url::parse(s).unwrap());
        assert!(ok("https://example.com/a"));
        assert!(ok("https://8.8.8.8/"));
        for bad in ["http://example.com/", "https://localhost:8080/", "https://127.0.0.1/", "https://192.168.1.10/", "https://10.0.0.2/", "https://169.254.169.254/", "https://[::1]/", "https://[fd00::1]/", "file:///C:/x"] {
            assert!(!ok(bad), "{bad}");
        }
    }

    use super::*;

    #[test]
    fn html_text_drops_scripts_styles_and_navigation() {
        let html = r#"<!doctype html><html><head><title>Heat pumps &amp; furnaces</title>
            <meta property="article:published_time" content="2026-03-14T09:00:00Z">
            <style>body { color: red }</style><script>var x = "<p>not text</p>";</script></head>
            <body><nav><ul><li>Home</li><li>About</li></ul></nav>
            <header><h1>Heat&nbsp;pumps in   winter</h1></header>
            <p>A heat pump moves heat &mdash; it doesn&#39;t make it.</p>
            <!-- a comment <p>hidden</p> -->
            <ul><li>COP of 3&ndash;4</li><li>Works to &#x2212;25&deg;C</li></ul>
            <aside>Subscribe!</aside><footer>© 2026</footer>
            <noscript>Enable JS</noscript></body></html>"#;
        let x = html_to_text(html);
        assert_eq!(x.title, "Heat pumps & furnaces");
        assert_eq!(x.published, "2026-03-14T09:00:00Z");
        assert_eq!(x.text, "Heat pumps in winter\n\nA heat pump moves heat — it doesn't make it.\n\n- COP of 3–4\n- Works to −25°C");
        for junk in ["Home", "About", "color", "not text", "hidden", "Subscribe", "2026", "Enable JS"] {
            assert!(!x.text.contains(junk), "{junk} leaked: {}", x.text);
        }
    }

    #[test]
    fn html_text_prefers_the_article() {
        let para = "The study followed 1,200 homes over three winters. ".repeat(10);
        let html = format!("<body><div class=promo>Buy now</div><article class=\"post\"><h2>Findings</h2><p>{para}</p></article><div>Related links</div></body>");
        let x = html_to_text(&html);
        assert!(x.text.starts_with("Findings\n\nThe study followed"), "{}", x.text);
        assert!(!x.text.contains("Buy now") && !x.text.contains("Related links"));
        // A short article (a teaser) falls back to the whole body.
        let x = html_to_text("<body><p>Intro text here.</p><article>Short</article><p>More body.</p></body>");
        assert!(x.text.contains("Intro text here.") && x.text.contains("More body."), "{}", x.text);
    }

    #[test]
    fn entities_and_whitespace() {
        assert_eq!(decode_entities("a &lt;b&gt; &amp;&amp; c&#8217;s &unknown; & done"), "a <b> && c’s &unknown; & done");
        assert_eq!(decode_entities("&#0; &#xZZ; &#128512;"), "&#0; &#xZZ; 😀");
        assert_eq!(tidy("  one \t two \n\n\n\n three\u{a0}four \n - \n"), "one two\n\nthree four");
        // Nested navs and a stray "<" in text.
        let x = html_to_text("<body><p>1 < 2 is true</p><nav><nav>inner</nav>outer</nav><p>after</p></body>");
        assert_eq!(x.text, "1 < 2 is true\n\nafter");
        // Quoted ">" inside an attribute doesn't end the tag.
        let x = html_to_text(r#"<body><p data-x="a>b">kept</p></body>"#);
        assert_eq!(x.text, "kept");
    }

    #[test]
    fn urls_dedupe_across_spellings() {
        assert_eq!(normalize_url("https://www.Example.com/a/b/?utm_source=x&id=3#top"), "example.com/a/b?id=3");
        assert_eq!(normalize_url("http://example.com/a/b"), "example.com/a/b");
        assert_eq!(domain("https://www.bbc.co.uk/news/x"), "bbc.co.uk");
        let hit = |u: &str, s: &str| WebHit { url: u.into(), title: u.into(), snippet: s.into() };
        let results = vec![
            vec![hit("https://a.com/x", "short"), hit("https://b.com/y", ""), hit("http://insecure.com/", "skipped")],
            vec![hit("https://www.a.com/x/?utm_medium=z", "a longer snippet"), hit("https://c.com/z", "")],
            vec![hit("https://b.com/y#section", ""), hit("https://a.com/x", "")],
        ];
        let r = rank_hits(&results);
        let urls: Vec<&str> = r.iter().map(|c| c.url.as_str()).collect();
        assert_eq!(urls, ["https://a.com/x", "https://b.com/y", "https://c.com/z"]);
        assert_eq!(r[0].found, 3);
        assert_eq!(r[0].snippet, "a longer snippet");
        assert_eq!(r[1].found, 2);
    }

    #[test]
    fn reading_skips_pdfs_and_caps_each_site() {
        let c = |u: &str| Candidate { url: u.into(), title: String::new(), snippet: String::new(), found: 1, best: 0 };
        let list = vec![c("https://a.com/1"), c("https://a.com/2"), c("https://www.a.com/3"), c("https://b.org/paper.pdf"), c("https://www.youtube.com/watch?v=1"), c("https://d.net/x")];
        let picked: Vec<String> = pick_for_reading(&list, 5).into_iter().map(|c| c.url).collect();
        assert_eq!(picked, ["https://a.com/1", "https://a.com/2", "https://d.net/x"]);
        assert_eq!(pick_for_reading(&list, 1).len(), 1);
    }

    #[test]
    fn plans_parse_from_json_fences_and_lists() {
        let q = "Heat pump or gas furnace?";
        assert_eq!(parse_queries(r#"["heat pump efficiency cold climate", "gas furnace cost 2026"]"#, q, 4), ["heat pump efficiency cold climate", "gas furnace cost 2026"]);
        let fenced = "Here you go:\n```json\n[\n  \"a query\",\n  \"A Query\",\n  {\"query\": \"third one\"}\n]\n```";
        assert_eq!(parse_queries(fenced, q, 4), ["a query", "third one"]);
        let bullets = "Search queries:\n1. heat pump COP below freezing\n2) \"furnace AFUE ratings\"\n- running cost comparison,\n* heat pump downsides";
        assert_eq!(parse_queries(bullets, q, 3), ["heat pump COP below freezing", "furnace AFUE ratings", "running cost comparison"]);
        assert_eq!(parse_queries("", q, 3), [q]);
        assert_eq!(parse_queries("[]", q, 3), [q]);
    }

    #[test]
    fn citations_renumber_to_match_the_sources_list() {
        let s = |n: u32| SourceRef { url: format!("https://s{n}.com/"), title: format!("S{n}") };
        let sources = vec![s(1), s(2), s(3), s(4), s(5)];
        let report = "Heat pumps win [3]. Costs vary [1, 3]. Range [4-5]. Bogus [9]. A [link](https://x.com) and [2](https://y.com).\n\n## Sources\n1. S1\n2. S2\n\n## How sure\nSolid [3][1].";
        let (body, list) = number_citations(report, &sources);
        assert_eq!(body, "Heat pumps win [1]. Costs vary [2][1]. Range [3][4]. Bogus. A [link](https://x.com) and [2](https://y.com).\n\n## How sure\nSolid [1][2].");
        let titles: Vec<&str> = list.iter().map(|x| x.title.as_str()).collect();
        assert_eq!(titles, ["S3", "S1", "S4", "S5"]);
        // Every number in the body points into the list.
        for c in regex::Regex::new(r"\[(\d+)\](?:[^(]|$)").unwrap().captures_iter(&body) {
            let n: usize = c[1].parse().unwrap();
            assert!(n >= 1 && n <= list.len());
        }
        // No citations: every source is listed.
        let (_, list) = number_citations("Nothing cited.", &sources);
        assert_eq!(list.len(), 5);
        // A trailing References section with a bare label goes too.
        let (body, _) = number_citations("Answer [2].\n\nReferences:\n[1] https://s1.com\n[2] https://s2.com", &sources);
        assert_eq!(body, "Answer [1].");
    }

    #[test]
    fn written_reply_splits_into_parts() {
        let reply = "TITLE: Heat pumps vs gas furnaces\nSUMMARY: Heat pumps cost less to run in most cold climates.\nThey lose some efficiency below minus fifteen.\nREPORT:\nHeat pumps win [1].\n\n## Key findings\n- A [2]";
        let w = parse_written(reply);
        assert_eq!(w.title, "Heat pumps vs gas furnaces");
        assert_eq!(w.summary, "Heat pumps cost less to run in most cold climates. They lose some efficiency below minus fifteen.");
        assert_eq!(w.report, "Heat pumps win [1].\n\n## Key findings\n- A [2]");
        let w = parse_written("**TITLE:** X\n**SUMMARY:** Y.\n**REPORT:**\nZ [1]");
        assert_eq!((w.title.as_str(), w.summary.as_str(), w.report.as_str()), ("X", "Y.", "Z [1]"));
        let w = parse_written("Just a report [1].");
        assert_eq!(w.report, "Just a report [1].");
        assert!(w.title.is_empty() && w.summary.is_empty());
    }

    #[test]
    fn spoken_text_is_plain() {
        assert_eq!(spoken("**Heat pumps** win [1][2]. See [this](https://x.com) at https://y.com now. Third [3-4]! Fourth."), "Heat pumps win. See this at now. Third!");
    }

    #[test]
    fn one_research_at_a_time() {
        let t = begin("first").unwrap();
        let busy = begin("second").err().unwrap();
        assert_eq!(busy.0, "first");
        assert_eq!(cancel().as_deref(), Some("first"));
        assert!(t.cancel.is_cancelled());
        drop(t);
        assert!(cancel().is_none());
        let t = begin("third").unwrap();
        drop(t);
    }

    #[tokio::test]
    async fn cancel_stops_a_waiting_step() {
        let c = Arc::new(Cancel::default());
        let c2 = c.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            c2.cancel();
        });
        let r = c.guard(tokio::time::sleep(Duration::from_secs(10))).await;
        assert!(matches!(r, Err(Failure::Cancelled)));
    }

    /// Live, about 2–6 cents: one quick research with the stored key and the default Ask model.
    /// Writes docs/research-sample.md. `cargo test --lib research::tests::live_quick -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_quick() {
        let key = crate::secrets::get_key().expect("an OpenRouter key in Credential Manager");
        or::load_reasoning_catalog().await;
        let q = "Is a heat pump or a gas furnace cheaper to run in a cold climate like Minnesota?";
        let c = Cancel::default();
        let steps = Mutex::new(vec![]);
        let r = run(&key, crate::settings::DEFAULT_ASK_MODEL, false, q, Depth::Quick, &c, &|s: &str| steps.lock().push(s.to_string())).await;
        let r = match r {
            Ok(r) => r,
            Err(e) => panic!("research failed: {e:?}"),
        };
        println!("steps: {:?}\ntitle: {}\nsummary: {}\n{} searches, {} pages read, {} sources, ${:.4}, {} ms", steps.lock(), r.title, r.summary, r.searches, r.pages_read, r.sources.len(), r.cost, r.ms);
        let mut doc = format!("# {}\n\n> Spoken summary: {}\n\n{}\n\n## Sources (the note's list)\n", r.title, r.summary, r.body);
        for (i, s) in r.sources.iter().enumerate() {
            doc.push_str(&format!("{}. {} <{}>\n", i + 1, s.title, s.url));
        }
        doc.push_str(&format!("\nsources JSON: `{}`\n", r.sources_json()));
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/research-sample.md");
        std::fs::write(&path, doc).unwrap();
        println!("wrote {}", path.display());
    }
}
