//! Built-in vocabulary: how speech models tend to mishear names from code, AI tools and apps,
//! and the spelling each one should end up with. Applied in the local pass before the user's
//! own dictionary, with one compiled regex for the whole list.
//!
//! Only distinctive forms are listed. A phrase that is also ordinary English ("react to",
//! "a cursor", "I phone her", "three JS files", "my sequel") is left alone, so the list can never
//! damage normal speech. The list was rebuilt on 2026-11-28 from two independent audits
//! (GPT-6.2-Sol and Opus 5.5) of public mis-transcriptions and this app's own dictations.
//!
//! The user's words win three ways: a built-in never fires on a phrase the user's dictionary
//! already maps, the user can switch a built-in off (`Settings.builtin_off`), and the whole pass
//! is skipped when the dictation language is set to anything but English.

use crate::settings::{DictionaryEntry, Settings};
use once_cell::sync::Lazy;
use parking_lot::RwLock;
use regex::{Regex, RegexBuilder};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

type Entry = (&'static str, &'static [&'static str]);

/// (group, entries). Each entry is (written term, heard forms). Heard forms match
/// case-insensitively on word boundaries, with any run of spaces or hyphens between words. The
/// term itself is also matched, to fix casing, unless it is in `ORDINARY`.
pub const GROUPS: &[(&str, &[Entry])] = &[
    (
        "AI and models",
        &[
            ("xhigh", &["x high", "x-high", "xi high", "x hi"]),
            ("ChatGPT", &["chat gpt", "chat g p t", "chat gbt", "chat g b t"]),
            ("GPT", &["g p t", "g b t"]),
            ("OpenAI", &["open ai", "open a i"]),
            ("OpenRouter", &["open router"]),
            ("Anthropic", &["an thropic"]),
            ("Claude Code", &["clawed code", "claud code"]),
            ("Claude Fable", &["clawed fable"]),
            ("Claude Opus", &["clawed opus"]),
            ("Claude Sonnet", &["clawed sonnet"]),
            ("Claude Haiku", &["clawed haiku"]),
            ("Claude AI", &["clawed ai"]),
            ("Claude", &[]),
            ("Codex CLI", &["codex c l i"]),
            ("Gemini CLI", &["gemini c l i"]),
            ("Google Antigravity", &["google anti gravity"]),
            ("Antigravity CLI", &["anti gravity cli", "antigravity c l i"]),
            ("Google AI Studio", &["google a i studio"]),
            ("Google DeepMind", &["google deep mind"]),
            ("Grok Build", &["grock build"]),
            ("Grok", &["grock"]),
            ("xAI", &["x ai", "x a i"]),
            ("Muse Code", &["mews code"]),
            ("Muse Spark", &["mews spark"]),
            ("Meta AI", &["meta a i"]),
            ("DeepSeek", &["deep seek"]),
            ("Qwen", &["kwen", "q wen"]),
            ("Mistral AI", &["mistral a i"]),
            ("Ollama", &["o llama"]),
            ("Nemotron", &["nemo tron"]),
            ("AI", &["a i"]),
            ("RAG", &["r a g"]),
            ("LLM", &["l l m"]),
            ("LLMs", &["l l ms"]),
            ("ElevenLabs", &["eleven labs", "11 labs", "11labs"]),
            ("Hugging Face", &[]),
            ("Midjourney", &[]),
            ("Stable Diffusion", &[]),
            ("LangChain", &["lang chain"]),
            ("LlamaIndex", &["llama index"]),
            ("PyTorch", &["py torch", "pie torch"]),
            ("TensorFlow", &["tensor flow"]),
            ("CUDA", &[]),
            ("MCP", &["m c p"]),
            ("Wispr Flow", &["whisper flow"]),
            // "Higgs field" alone is physics, so only the forms no physicist says are respelled.
            ("Higgsfield AI", &["higgs field ai", "higgs field a i"]),
            ("Higgsfield", &["hicks field", "higs field"]),
            ("Kimodo", &["kimo do", "key modo", "kemodo"]),
        ],
    ),
    (
        "Code and dev tools",
        &[
            // Coding agents and editors
            ("OpenCode", &[]),
            ("Cursor CLI", &["cursor c l i"]),
            ("Kiro CLI", &["kiro c l i", "kiero cli"]),
            ("Kiro", &["kiero"]),
            ("GitHub Copilot", &["git hub copilot", "github co pilot", "git hub co pilot"]),
            ("Microsoft Copilot", &["microsoft co pilot"]),
            ("T3 Code", &["t 3 code", "t three code"]),
            ("VS Code", &["v s code", "vscode"]),
            ("Visual Studio Code", &[]),
            ("Visual Studio", &[]),
            ("JetBrains", &["jet brains"]),
            ("IntelliJ", &["intelli j"]),
            ("Xcode", &[]),
            ("Neovim", &["neo vim"]),
            ("Windows Terminal", &[]),
            ("Windows 11", &["windows eleven"]),
            ("PowerShell", &["power shell"]),
            ("Git Bash", &[]),
            ("WSL", &["w s l"]),
            ("winget", &["win get"]),
            ("PowerToys", &["power toys"]),
            ("DevTools", &[]),
            // Languages, runtimes and frameworks
            ("JavaScript", &["java script"]),
            ("TypeScript", &["type script"]),
            ("Node.js", &["node js", "node dot js", "nodejs"]),
            ("Next.js", &["next js", "next dot js", "nextjs"]),
            ("Nuxt", &["nuxt js"]),
            ("Three.js", &["three dot js", "threejs"]),
            ("Vue.js", &["vue js", "vuejs"]),
            ("React Native", &[]),
            ("SvelteKit", &["svelte kit", "svelt kit"]),
            ("Svelte", &["svelt"]),
            ("Vite", &["vite js", "vitejs", "vite config"]),
            ("Tailwind CSS", &["tail wind css"]),
            ("Tauri", &[]),
            ("Django", &[]),
            ("FastAPI", &[]),
            ("Golang", &["go lang"]),
            ("C++", &["c plus plus"]),
            ("WebAssembly", &["web assembly"]),
            ("WebGL", &["web gl", "web g l"]),
            ("WebGPU", &["web gpu", "web g p u"]),
            ("WebSocket", &["web socket"]),
            ("WebSockets", &["web sockets"]),
            ("WebView2", &["web view 2", "web view two", "webview 2", "webview two"]),
            ("WebView", &["web view"]),
            ("useEffect", &["use effect"]),
            ("useState hook", &["use state hook"]),
            ("async/await", &["async await"]),
            ("regex", &["reg ex"]),
            // Data, infrastructure and services
            ("PostgreSQL", &["postgre sql", "postgres q l", "postgre s q l"]),
            ("Postgres", &["post gress", "postgress"]),
            ("SQLite", &["sequel lite", "sql lite", "sequel light"]),
            ("MySQL", &["my sql"]),
            ("SQL", &["s q l"]),
            ("NoSQL", &["no s q l"]),
            ("MongoDB", &["mongo db", "mongo d b"]),
            ("Redis", &["riddies"]),
            ("GraphQL", &["graph ql", "graph q l"]),
            ("gRPC", &["g r p c"]),
            ("Kubernetes", &["cooper netties"]),
            ("kubectl", &["cube control", "kube control", "cube cuddle", "kube cuddle", "cube c t l", "kube c t l"]),
            ("K8s", &["k 8 s", "k eights"]),
            ("nginx", &["engine x", "n jinx"]),
            ("Dockerfile", &["docker file"]),
            ("Docker Compose", &[]),
            ("Supabase", &["supa base", "super base", "superbase"]),
            ("Firebase", &["fire base"]),
            ("Cloudflare", &["cloud flare"]),
            ("Vercel", &["ver cell", "versel"]),
            ("Netlify", &["net lify"]),
            ("AWS", &["a w s"]),
            ("GitHub Actions", &["git hub actions"]),
            ("GitHub", &["git hub"]),
            ("GitLab", &["git lab"]),
            ("npm", &["n p m"]),
            ("pnpm", &["p n p m"]),
            ("npx", &["n p x"]),
            ("Webpack", &["web pack"]),
            ("ESLint", &["es lint", "e s lint"]),
            ("pytest", &["py test"]),
            ("GSAP", &["g sap", "gee sap", "g s a p"]),
            ("PostHog", &["post hog"]),
            ("n8n", &["n eight n", "n 8 n"]),
            ("Zapier", &["zappier"]),
            ("Replit", &["rep lit"]),
            ("Jira", &[]),
            ("Figma", &["fig ma"]),
            ("HyperFrames", &["hyper frames"]),
            ("Firecrawl", &["fire crawl", "fire crawler"]),
            ("Context7", &["context 7", "context seven"]),
            ("Exa", &[]),
            // Files and formats
            ("Cargo.toml", &["cargo toml", "cargo dot toml"]),
            ("package.json", &["package json", "package dot json"]),
            ("tsconfig.json", &["ts config json", "t s config json", "tsconfig json", "ts config dot json"]),
            ("tsconfig", &["ts config", "t s config"]),
            ("pyproject.toml", &["py project toml", "pyproject toml", "py project dot toml"]),
            ("README.md", &["readme md", "readme dot md", "read me dot md", "read me md"]),
            ("README file", &["read me file"]),
            ("README", &[]),
            ("CLAUDE.md", &["claude md", "claude dot md"]),
            ("AGENTS.md", &["agents md", "agents dot md"]),
            ("JSON", &["j son"]),
            ("YAML", &[]),
            ("TOML", &[]),
            // Said letter by letter
            ("API", &["a p i"]),
            ("APIs", &["a p is", "a p i s"]),
            ("SDK", &["s d k"]),
            ("CLI", &["c l i"]),
            ("IDE", &["i d e"]),
            ("UI", &["u i"]),
            ("UX", &["u x"]),
            ("UI/UX", &["ui ux", "u i u x", "ui slash ux"]),
            ("CSS", &["c s s"]),
            ("HTML", &["h t m l"]),
            ("XML", &["x m l"]),
            ("URL", &["u r l"]),
            ("HTTP", &["h t t p"]),
            ("HTTPS", &["h t t p s"]),
            ("SSH", &["s s h"]),
            ("DNS", &["d n s"]),
            ("VPN", &["v p n"]),
            ("CPU", &["c p u"]),
            ("GPU", &["g p u"]),
            ("SSD", &["s s d"]),
            ("USB", &["u s b"]),
            ("CSV", &["c s v"]),
            ("PDF", &["p d f"]),
            ("SVG", &["s v g"]),
            ("PNG", &["p n g"]),
            ("JPEG", &["j peg", "jay peg"]),
            ("SEO", &["s e o"]),
            ("OCR", &["o c r"]),
            ("TTS", &["t t s"]),
            ("PR", &["p r"]),
            ("PRs", &["p rs", "p r s"]),
            ("CI/CD", &["ci cd", "c i c d", "ci slash cd", "cicd"]),
            ("OAuth", &["o auth"]),
            ("JWT", &["j w t"]),
            ("localhost", &["local host"]),
        ],
    ),
    (
        "Apps and services",
        &[
            ("macOS", &["mac os", "mac o s"]),
            ("iOS", &["i o s"]),
            ("Wi-Fi", &["wi fi", "wifi"]),
            ("iPhone", &[]),
            ("iPad", &[]),
            ("iCloud", &[]),
            ("AirPods", &["air pods"]),
            ("Xbox", &["x box"]),
            ("PlayStation", &["play station 5", "play station 4"]),
            ("YouTube", &["you tube"]),
            ("TikTok", &["tik tok"]),
            ("PayPal", &["pay pal"]),
            ("LinkedIn", &[]),
            ("WhatsApp", &["whats app"]),
            ("Gmail", &["g mail"]),
            ("Airbnb", &["air b n b", "air bnb"]),
            ("eBay", &["e bay"]),
            ("DoorDash", &["door dash"]),
            ("HubSpot", &["hub spot"]),
            ("SharePoint", &[]),
            ("OneDrive", &[]),
            ("OneNote", &[]),
            ("PowerPoint", &[]),
            ("Dropbox", &[]),
            ("FaceTime", &[]),
            ("Cascadeur", &["cascader", "cascade er", "cascadeer", "cascador"]),
            ("MetaHumans", &["meta humans"]),
            ("MetaHuman", &["meta human"]),
        ],
    ),
];

/// Names whose own spelling is also an ordinary word in English or another language ("anthropic",
/// "grok", French "vite", Italian "ai"). Only their distinctive heard forms are matched, never
/// the bare word.
const ORDINARY: &[&str] = &["Anthropic", "Grok", "Svelte", "Vite", "AI"];

/// Lower-case names a sentence may start with that keep their spelling ("npm install"). The rest
/// of the lower-case terms read as ordinary words at a sentence start ("Regex is…").
const SENTENCE_CASE_WINS: &[&str] = &["regex", "localhost", "async/await"];

struct Compiled {
    re: Regex,
    /// normalised heard form -> written term
    map: HashMap<String, &'static str>,
}

fn normalise(s: &str) -> String {
    s.split(|c: char| c.is_whitespace() || c == '-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ").to_lowercase()
}

fn pattern(form: &str) -> String {
    // Words joined by any run of spaces or hyphens.
    form.split(|c: char| c.is_whitespace() || c == '-').filter(|w| !w.is_empty()).map(regex::escape).collect::<Vec<_>>().join(r"[\s-]+")
}

fn entries() -> impl Iterator<Item = &'static Entry> {
    GROUPS.iter().flat_map(|(_, list)| list.iter())
}

static COMPILED: Lazy<Compiled> = Lazy::new(|| {
    let mut map: HashMap<String, &'static str> = HashMap::new();
    let mut forms: Vec<String> = Vec::new();
    for (term, heard) in entries() {
        let own = (!ORDINARY.contains(term)).then_some(*term);
        for f in heard.iter().copied().chain(own) {
            let key = normalise(f);
            if map.insert(key, term).is_none() {
                forms.push(f.to_string());
            }
        }
    }
    // Longest first, so "claude code" wins over "claude" and "web sockets" over "web socket".
    forms.sort_by_key(|f| std::cmp::Reverse(f.len()));
    // Word edges only where the form starts or ends with a letter or digit, so "c++" still ends
    // cleanly and "node.js" / "ui/ux" match as wholes.
    let edge = |c: Option<char>| if c.is_some_and(|c| c.is_alphanumeric() || c == '_') { r"\b" } else { "" };
    let alt = forms.iter().map(|f| format!("{}{}{}", edge(f.chars().next()), pattern(f), edge(f.chars().last()))).collect::<Vec<_>>().join("|");
    let re = RegexBuilder::new(&format!("(?:{alt})")).case_insensitive(true).size_limit(1 << 23).build().expect("vocab regex");
    Compiled { re, map }
});

/// Terms the user switched off, and whether the dictation language lets the list run at all.
static OFF: Lazy<RwLock<HashSet<String>>> = Lazy::new(|| RwLock::new(HashSet::new()));
static ENGLISH: AtomicBool = AtomicBool::new(true);

/// Read the user's choices; called at startup and on every settings save.
pub fn configure(s: &Settings) {
    *OFF.write() = s.builtin_off.iter().cloned().collect();
    let lang = s.language.trim().to_lowercase();
    ENGLISH.store(lang == "auto" || lang.is_empty() || lang.starts_with("en"), Ordering::Relaxed);
}

/// Every built-in spelling, in list order (screen context leaves these out of its own list).
pub fn terms() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for (t, _) in entries() {
        if !out.contains(t) {
            out.push(t);
        }
    }
    out
}

#[derive(Serialize)]
pub struct Term {
    pub term: &'static str,
    /// What a speech model writes instead; empty when only the casing is fixed.
    pub heard: Vec<&'static str>,
}

#[derive(Serialize)]
pub struct Group {
    pub name: &'static str,
    pub terms: Vec<Term>,
}

/// The list as the Dictionary page shows it: by group, with the heard forms.
pub fn groups() -> Vec<Group> {
    GROUPS
        .iter()
        .map(|(name, list)| Group {
            name,
            terms: list.iter().map(|(term, heard)| Term { term, heard: heard.to_vec() }).collect(),
        })
        .collect()
}

/// Whether a sentence starting with `word` keeps its lower-case first letter ("npm", "iOS").
pub fn keeps_case(word: &str) -> bool {
    !word.is_empty()
        && word.chars().next().is_some_and(|c| c.is_lowercase())
        && !SENTENCE_CASE_WINS.contains(&word)
        && entries().any(|(t, _)| *t == word)
}

/// Respell every built-in term found in `text`, leaving alone what the user's own dictionary
/// handles and the terms the user switched off.
pub fn apply(text: &str, dict: &[DictionaryEntry]) -> String {
    if !ENGLISH.load(Ordering::Relaxed) {
        return text.to_string();
    }
    let c = &*COMPILED;
    let mine: HashSet<String> = dict.iter().flat_map(|e| e.sounds_like.iter().map(|s| normalise(s))).collect();
    let off = OFF.read();
    c.re
        .replace_all(text, |m: &regex::Captures| {
            let key = normalise(&m[0]);
            match c.map.get(&key) {
                Some(term) if !mine.contains(&key) && !off.contains(*term) => (*term).to_string(),
                _ => m[0].to_string(),
            }
        })
        .into_owned()
}

/// Built-in terms present in `text` (after `apply`), so the AI pass can be told to keep them.
pub fn present_in(text: &str) -> Vec<&'static str> {
    let c = &*COMPILED;
    let off = OFF.read();
    let mut out: Vec<&'static str> = Vec::new();
    for m in c.re.find_iter(text) {
        if let Some(t) = c.map.get(&normalise(m.as_str())) {
            if !out.contains(t) && !off.contains(*t) {
                out.push(t);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fix(s: &str) -> String {
        apply(s, &[])
    }

    #[test]
    fn effort_levels_join() {
        assert_eq!(fix("run it on x high effort"), "run it on xhigh effort");
        assert_eq!(fix("use X-High"), "use xhigh");
        assert_eq!(fix("set it to Xi High"), "set it to xhigh");
    }

    #[test]
    fn code_terms() {
        assert_eq!(fix("push to git hub and run n p m install"), "push to GitHub and run npm install");
        assert_eq!(fix("a type script and java script app on node js"), "a TypeScript and JavaScript app on Node.js");
        assert_eq!(fix("open the web view 2 devtools"), "open the WebView2 DevTools");
        assert_eq!(fix("deploy on super base with cube control"), "deploy on Supabase with kubectl");
        assert_eq!(fix("put it behind engine x"), "put it behind nginx");
        assert_eq!(fix("write it in c plus plus"), "write it in C++");
    }

    #[test]
    fn longest_form_wins() {
        assert_eq!(fix("ask clawed code"), "ask Claude Code");
        assert_eq!(fix("use web sockets"), "use WebSockets");
        assert_eq!(fix("ask git hub copilot"), "ask GitHub Copilot");
    }

    #[test]
    fn coding_agent_names() {
        assert_eq!(fix("ask chat gbt to fix it"), "ask ChatGPT to fix it");
        assert_eq!(fix("have the gemini c l i review it"), "have the Gemini CLI review it");
        assert_eq!(fix("start grock build in vellum"), "start Grok Build in vellum");
        assert_eq!(fix("give it to mews code"), "give it to Muse Code");
        assert_eq!(fix("open it in opencode with kiero cli"), "open it in OpenCode with Kiro CLI");
        assert_eq!(fix("ask x ai"), "ask xAI");
        // "grok" is also a verb: only "grock" is respelled.
        assert_eq!(fix("I grok it"), "I grok it");
    }

    #[test]
    fn creative_and_research_tools() {
        assert_eq!(fix("rig it in cascader then export a meta human"), "rig it in Cascadeur then export a MetaHuman");
        assert_eq!(fix("render with hyper frames and generate on higgs field ai"), "render with HyperFrames and generate on Higgsfield AI");
        assert_eq!(fix("scrape it with fire crawl, check context seven and search exa"), "scrape it with Firecrawl, check Context7 and search Exa");
        assert_eq!(fix("run kimo do on the clip"), "run Kimodo on the clip");
        // The physics field stays physics.
        assert_eq!(fix("the higgs field gives mass"), "the higgs field gives mass");
    }

    #[test]
    fn ordinary_words_survive() {
        for s in [
            "I react to the cursor and slack off, the rust on the gate is extra high",
            "my star sign is gemini",
            "my ex high school friend",
            "we stopped mid journey",
            "my sequel comes out in May",
            "the parser rejects pattern X",
            "I phone my mom and I pad the chair",
            "copy three JS files",
            "use memo paper and use callback numbers",
            "a sync function and a play station for kids",
            "one drive to the shop and we drop box after box",
            "the view JS is fine",
        ] {
            assert_eq!(fix(s), s);
        }
    }

    #[test]
    fn the_users_dictionary_wins() {
        let mine = [DictionaryEntry { id: "1".into(), term: "Git Hub Inc".into(), sounds_like: vec!["git hub".into()] }];
        assert_eq!(apply("push to git hub", &mine), "push to git hub");
    }

    #[test]
    fn present_terms_are_listed() {
        let t = fix("deploy on cloud flare with x high");
        assert_eq!(present_in(&t), vec!["Cloudflare", "xhigh"]);
    }

    #[test]
    fn sentence_start_keeps_lower_case_names() {
        assert!(keeps_case("npm"));
        assert!(keeps_case("iOS"));
        assert!(!keeps_case("regex"));
        assert!(!keeps_case("hello"));
    }
}
