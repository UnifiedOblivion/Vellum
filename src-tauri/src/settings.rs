//! User settings, persisted as JSON in %APPDATA%\Vellum\settings.json.
//! Every field has a default so older files load after new fields are added.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Picked by the speech test (src/stt_bench.rs, 2026-12-09): lowest overall word error rate on 60
/// public English clips (8.12% vs 8.38% for Voxtral Mini Transcribe 3 and 10.03% for Nemotron 3.5
/// Transcribe), tighter tail latency (median 505 ms, p90 635 ms), clean empty output on silence,
/// and ~2.2x lower cost ($0.0015/min).
pub const DEFAULT_STT_MODEL: &str = "cohere/transcribe-2";
/// The previous default: statistically tied on accuracy (8.38% WER), clean on silence, multi-region
/// Mistral routing, and Zero Data Retention (ZDR) capable, making it an ideal hedge and ZDR backup.
pub const DEFAULT_STT_FALLBACK: &str = "mistralai/voxtral-mini-transcribe-3-0";
/// Fast, low-cost OpenRouter speech model used for progressive live preview refinement while the
/// user is still speaking (when no Deepgram streaming key is configured and ZDR is off): 8.20% WER,
/// 410 ms median / 553 ms p90 wait, $0.0005/min.
pub const LIVE_PREVIEW_STT_MODEL: &str = "cohere/transcribe-2-nano";
/// Picked by the model test (src/model_bench.rs, 2026-12-04): judged best by all three blind
/// reviewers on 55 real dictations against DeepSeek V4.1 Flash, the previous default, at the same
/// median wait (683 ms vs 696 ms), with thinking at its lowest setting.
pub const DEFAULT_CLEANUP_MODEL: &str = "z-ai/glm-5.3-flash";
/// Edit, Ask and the assistant: DeepSeek V4.1 Flash won the 2026-11-26 test (tool choice 8/8 at
/// ~300 ms median, reads screenshots). It accepts images, which screen questions need.
pub const DEFAULT_ASK_MODEL: &str = "deepseek/deepseek-v4.1-flash";

/// Bump this revision whenever any `DEFAULT_*` model constant (`DEFAULT_STT_MODEL`,
/// `DEFAULT_STT_FALLBACK`, `DEFAULT_CLEANUP_MODEL`, `DEFAULT_ASK_MODEL`, `DEFAULT_TTS_MODEL`,
/// `DEFAULT_OR_SPEECH_MODEL`) changes so existing users are offered the new defaults once.
pub const DEFAULT_MODELS_REVISION: u32 = 2;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CleanupLevel {
    /// Exactly what the model heard.
    Raw,
    /// Local rules only (instant, offline): fillers, stutters, spoken punctuation, replacements.
    Light,
    /// Local rules, then an LLM pass that fixes punctuation, grammar and self-corrections
    /// while keeping the speaker's wording.
    Standard,
    /// LLM rewrite into clean, well-structured prose in the chosen tone.
    Polished,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FillerMode {
    /// Keep every word.
    Keep,
    /// Remove hesitation sounds only: um, uh, er, ah, hmm.
    Hesitations,
    /// Also remove verbal fillers used as filler: "like", "you know", "I mean", "sort of", "basically".
    All,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RedundancyMode {
    Off,
    /// Drop words or phrases said twice in a row and abandoned false starts.
    Repeats,
    /// Also merge sentences that restate the same point.
    Concise,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Tone {
    Natural,
    Casual,
    Professional,
    Concise,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CleanupSettings {
    pub level: CleanupLevel,
    pub fillers: FillerMode,
    pub redundancy: RedundancyMode,
    /// "Meet at 4, no, 5" becomes "Meet at 5".
    pub self_corrections: bool,
    /// "new line", "comma", "bullet point" become formatting.
    pub spoken_formatting: bool,
    /// Turn spoken lists into bullets and numbers into digits.
    pub smart_formatting: bool,
    pub tone: Tone,
    pub custom_instructions: String,
    /// Utterances shorter than this many words skip the LLM pass (local rules still apply).
    pub llm_min_words: u32,
}

impl Default for CleanupSettings {
    fn default() -> Self {
        Self {
            level: CleanupLevel::Standard,
            fillers: FillerMode::Hesitations,
            redundancy: RedundancyMode::Concise,
            self_corrections: true,
            spoken_formatting: true,
            smart_formatting: true,
            tone: Tone::Natural,
            custom_instructions: String::new(),
            llm_min_words: 4,
        }
    }
}

/// Overrides cleanup for apps whose process name matches.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStyle {
    pub id: String,
    pub name: String,
    /// Lower-case process names, e.g. "code.exe", "slack.exe".
    pub processes: Vec<String>,
    pub enabled: bool,
    pub cleanup: CleanupSettings,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryEntry {
    pub id: String,
    /// The correct spelling, sent to the model as vocabulary.
    pub term: String,
    /// Misheard forms that should be replaced by `term`.
    #[serde(default)]
    pub sounds_like: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snippet {
    pub id: String,
    /// Spoken trigger phrase, e.g. "my calendar link".
    pub trigger: String,
    pub expansion: String,
}

/// A key chord. Keys are names such as "Ctrl", "Win", "Alt", "Shift", "Space", "F9", "A".
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Hotkey {
    pub keys: Vec<String>,
}

impl Hotkey {
    pub fn new(keys: &[&str]) -> Self {
        Self { keys: keys.iter().map(|k| k.to_string()).collect() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum InsertMethod {
    /// Clipboard + Ctrl+V, clipboard restored afterwards. Fast and works almost everywhere.
    Paste,
    /// Synthesised Unicode keystrokes. Slower, never touches the clipboard.
    Type,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MicWarm {
    /// Close the mic after every dictation. Mic indicator only shows while recording.
    Never,
    /// Keep the mic open for 5 minutes after a dictation so the next one starts instantly.
    AfterUse,
    /// Keep the mic open all the time. Fastest start; Windows shows the mic indicator constantly.
    Always,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum OverlayPosition {
    BottomCenter,
    TopCenter,
}

/// Visual profile of the floating dictation pill.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PillStyle {
    /// Machined resting capsule that opens to show the shortcut on hover.
    #[default]
    Dock,
    /// Tighter, lower-profile capsule with compact shortcut caps.
    Compact,
    /// Whisper-thin obsidian bar at rest that unfolds on hover or dictation.
    Minimal,
}

/// Where recent Assistant answers can be opened from.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AnswersPosition {
    /// Companion button beside the pill on hover (or inside the top notch).
    WithPill,
    /// Slides out from the middle of the left screen edge on pointer approach.
    #[default]
    LeftEdge,
    /// Slides out from the middle of the right screen edge on pointer approach.
    RightEdge,
    /// Do not show an overlay trigger (answers remain in History).
    Hidden,
}

/// Visual animation shown while dictating in the overlay pill / notch.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum VoiceVisual {
    /// Luminous accent voice orb paired with a three-layer harmonic silk wave.
    #[default]
    Aurora,
    /// Luminous voice orb paired with symmetrical liquid precision bars.
    Bars,
    /// Vellum's classic stepped halftone dot matrix.
    Halftone,
}

/// Inner surface material of the expanded top notch and assistant cards.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum NotchSurface {
    /// Pure jet-black hardware notch housing with a subtle ambient accent horizon glow inside cards.
    #[default]
    Atmospheric,
    /// Pure jet-black notch housing with strictly neutral matte obsidian cards.
    Obsidian,
}

/// Where the live Assistant response card appears.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AssistantPosition {
    /// Follow the pill's top or bottom edge.
    #[default]
    WithPill,
    /// Always anchor live Assistant responses at the top centre of the screen.
    TopCenter,
    /// Always anchor live Assistant responses at the bottom centre of the screen.
    BottomCenter,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TemperatureUnit {
    Fahrenheit,
    Celsius,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ClockFormat {
    #[serde(rename = "12h")]
    H12,
    #[serde(rename = "24h")]
    H24,
}

/// When the pill shows while nothing is happening. It always shows during a dictation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum IdlePill {
    /// The small resting capsule stays above the taskbar.
    Always,
    /// Hidden until the pointer comes near it.
    Hover,
    /// Only while dictating, thinking or answering.
    Never,
}

/// How much the main window animates. Windows' "Animation effects" switch is often turned off
/// for speed rather than comfort, so the app lets people choose for itself.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Motion {
    /// Follow Windows (prefers-reduced-motion).
    System,
    Full,
    Reduced,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub onboarded: bool,

    // Shortcuts
    pub dictate_hotkey: Hotkey,
    pub command_hotkey: Hotkey,
    pub ask_hotkey: Hotkey,
    pub paste_last_hotkey: Hotkey,
    pub hands_free_hotkey: Hotkey,
    /// Double-tap the dictate chord to keep recording hands-free.
    pub double_tap_hands_free: bool,

    // Audio
    pub input_device: Option<String>,
    pub mic_warm: MicWarm,
    pub sounds: bool,
    pub max_recording_secs: u32,

    // Speech to text
    pub stt_model: String,
    pub stt_fallback_model: String,
    /// "auto" or an ISO-639-1 code.
    pub language: String,

    /// Only use OpenRouter providers with a zero-data-retention policy.
    pub zero_data_retention: bool,

    // Cleanup
    pub cleanup_model: String,
    pub ask_model: String,
    pub cleanup: CleanupSettings,
    pub app_styles: Vec<AppStyle>,
    pub dictionary: Vec<DictionaryEntry>,
    /// Built-in spellings (vocab.rs) the user switched off, by their written term.
    pub builtin_off: Vec<String>,
    pub snippets: Vec<Snippet>,
    /// Let Ask mode search the web (OpenRouter web plugin, billed per search).
    pub ask_web_search: bool,
    /// Let the assistant run deep research in the background (research.rs): several searches,
    /// the pages read, a spoken summary and a report saved in Notes. Billed per research.
    pub ask_research: bool,

    // Insertion
    pub insert_method: InsertMethod,
    pub restore_clipboard: bool,
    pub trailing_space: bool,
    /// Start a dictation with a space when the caret sits right after a word.
    pub smart_spacing: bool,

    // App
    pub launch_at_login: bool,
    pub overlay_position: OverlayPosition,
    #[serde(default)]
    pub pill_style: PillStyle,
    #[serde(default)]
    pub answers_position: AnswersPosition,
    /// Show the subtle obsidian sliver tab on the screen edge at rest when Assistant history is
    /// docked to the left or right edge. When false, hovering the screen edge still opens the sidebar.
    pub edge_sliver: bool,
    #[serde(default)]
    pub assistant_position: AssistantPosition,
    #[serde(default)]
    pub voice_visual: VoiceVisual,
    #[serde(default)]
    pub notch_surface: NotchSurface,
    /// Show live dictated text and real-time cleanup/editing directly in the overlay while speaking
    /// and processing.
    pub live_preview: bool,
    /// Replaced by `idle_pill`; read once by `tidy` to carry an old "off" over.
    #[serde(skip_serializing)]
    pub show_idle_pill: Option<bool>,
    pub idle_pill: IdlePill,
    /// Which default `idle_pill` was saved under: missing (0) means the old "On hover" default,
    /// which load moves to the visible resting pill once (PILL_REV).
    #[serde(default)]
    pub idle_pill_rev: u8,
    pub temperature_unit: TemperatureUnit,
    pub clock_format: ClockFormat,
    pub motion: Motion,
    /// The main colour as an OKLCH hue in degrees (src/lib/accent.ts builds the tokens from it);
    /// None is the original violet.
    pub accent_hue: Option<f32>,
    pub history_enabled: bool,
    pub history_retention_days: u32,
    pub keep_audio: bool,
    /// Let the assistant look at the window you were in (its look_at_screen tool).
    pub screen_context_for_ask: bool,
    /// Read the names and terms in the window you dictate into (on this PC: UI Automation, or
    /// Windows OCR) so cleanup spells them right. Only the short term list leaves the PC.
    pub screen_context: bool,
    /// While Ask is held, circling something with the mouse shows it to the assistant (ink.rs).
    pub circle_to_point: bool,

    // Assistant
    /// Speak answers aloud, through `assistant_platform`; the Windows voice fills in when that
    /// fails or has no key.
    pub assistant_speak: bool,
    /// Where the voice comes from: "openrouter" (the OpenRouter key, the default) or
    /// "elevenlabs" (the user's own ElevenLabs key). Missing in files from before the choice
    /// existed: `tidy` picks ElevenLabs for anyone who had added its key.
    #[serde(default)]
    pub assistant_platform: String,
    /// The OpenRouter speech model and its voice.
    pub assistant_or_model: String,
    pub assistant_or_voice: String,
    /// The ElevenLabs voice (used when the platform is "elevenlabs").
    pub assistant_voice: String,
    pub assistant_voice_name: String,
    /// "eleven_v4_turbo" (natural, 94 languages) or "eleven_flash_v2_5" (fastest).
    pub assistant_tts_model: String,
    /// Speaking rate, 0.8–1.5 (default 1). ElevenLabs goes to 1.2; Vellum time-stretches the rest locally.
    pub assistant_speed: f32,
    /// The assistant volume slider, 0.0–1.0, applied to the voice only (speech::gain maps it).
    pub assistant_volume: f32,
    /// The slider-to-loudness mapping `assistant_volume` was saved under: missing (0) means the
    /// old one, where the slider was the gain itself; load converts it to VOLUME_CURVE.
    #[serde(default)]
    pub assistant_volume_curve: u8,
    /// Lower other apps' audio while the assistant speaks.
    pub assistant_duck: bool,
    /// Let the assistant remember facts you tell it, and use them.
    pub assistant_memory: bool,
    /// Also pick up lasting facts from conversations on its own (curator.rs), on by default.
    pub assistant_auto_memory: bool,
    /// Opt-in: also scan dictated text locally for plain first-person durable facts (off by default).
    pub assistant_dictation_memory: bool,
    /// Loudness of the alarm sound, 0.0–1.0 (reminders use the start cue and the voice).
    pub alarm_volume: f32,
    /// MCP servers the assistant can use (Notion, Linear, a local server, ...).
    pub connectors: Vec<Connector>,
    /// Email accounts the assistant can read and send from (IMAP/SMTP; passwords live in DPAPI, never here).
    pub mail_accounts: Vec<MailAccount>,
    /// Coding agent for start_coding_task when the user doesn't name one: an id from
    /// coding_agents.rs ("claude", "chatgpt", "gemini"…) or a T3 Code driver. "codex" from older
    /// builds reads as "chatgpt".
    pub coding_agent: String,
    /// Where a coding task opens when the user doesn't say: "terminal", "app" or "t3code".
    pub coding_open_in: String,
    /// The calendar the assistant adds to and reads (calendar.rs).
    pub calendar: CalendarSettings,
    /// The `DEFAULT_MODELS_REVISION` this user has already seen (accepted or declined).
    /// Missing in older settings files (reads as 0); `Settings::default()` sets it to
    /// `DEFAULT_MODELS_REVISION` so fresh installs are never asked.
    #[serde(default)]
    pub default_models_seen: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CalendarSettings {
    /// "" (none chosen yet), "google", "microsoft" or "local" (kept on this PC).
    pub provider: String,
    /// The calendar new events go to and lists read; empty for the account's main calendar.
    pub calendar_id: String,
    pub calendar_name: String,
    /// Length of an event when the user gives no end or duration.
    pub event_minutes: u32,
    /// Vellum's alert this many minutes before an event on this PC starts; 0 for none.
    pub alert_minutes: u32,
    /// OAuth client IDs for builds made without VELLUM_GOOGLE_CLIENT_ID / VELLUM_MS_CLIENT_ID.
    /// Client IDs are public; Google's client secret is kept encrypted, never here.
    pub google_client_id: String,
    pub microsoft_client_id: String,
}

impl Default for CalendarSettings {
    fn default() -> Self {
        Self {
            provider: String::new(),
            calendar_id: String::new(),
            calendar_name: String::new(),
            event_minutes: 60,
            alert_minutes: 10,
            google_client_id: String::new(),
            microsoft_client_id: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum MailSecurity {
    #[default]
    Tls,
    Starttls,
}

/// Non-secret configuration for one built-in IMAP/SMTP mail account. Passwords are stored only
/// via Windows DPAPI (never in settings.json).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct MailAccount {
    /// Short unique slug (e.g. "gmail", "proton", "hostinger", "gmail-2").
    pub id: String,
    pub name: String,
    /// Preset id: "gmail", "proton", "hostinger", or "custom".
    pub preset: String,
    /// Full email address used as From and default login username.
    pub email: String,
    /// Optional login username when it differs from `email`.
    pub username: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub imap_security: MailSecurity,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_security: MailSecurity,
    pub enabled: bool,
}

impl Default for MailAccount {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            preset: "custom".into(),
            email: String::new(),
            username: String::new(),
            imap_host: String::new(),
            imap_port: 993,
            imap_security: MailSecurity::Tls,
            smtp_host: String::new(),
            smtp_port: 465,
            smtp_security: MailSecurity::Tls,
            enabled: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Connector {
    /// Short slug, unique; tool names are mcp_<id>__<tool>.
    pub id: String,
    pub name: String,
    /// Remote server URL (streamable HTTP). Empty for a local server.
    pub url: String,
    /// Local server command line, run over stdio. Empty for a remote server.
    pub command: String,
    /// "oauth", "token" (bearer token, stored encrypted) or "none".
    pub auth: String,
    pub enabled: bool,
    /// Ask before a tool that isn't marked read-only changes anything.
    pub confirm_writes: bool,
}

impl Default for Connector {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            url: String::new(),
            command: String::new(),
            auth: "none".into(),
            enabled: true,
            confirm_writes: true,
        }
    }
}

pub const DEFAULT_VOICE_ID: &str = "SAz9YHcvj6GT2YYXdXww";
pub const DEFAULT_TTS_MODEL: &str = "eleven_v4_turbo";

pub const PLATFORM_OPENROUTER: &str = "openrouter";
pub const PLATFORM_ELEVENLABS: &str = "elevenlabs";
/// The fastest voice measured on OpenRouter (docs/assistant/tts-bench.txt: first audio in
/// 0.24–0.33 s), and among the cheapest at about $0.61 per hour of speech.
pub const DEFAULT_OR_SPEECH_MODEL: &str = "speechify/simba-3.5";
/// Beth: the owner's pick of Simba's voices.
pub const DEFAULT_OR_VOICE: &str = "beth";

impl Default for Settings {
    fn default() -> Self {
        Self {
            onboarded: false,
            dictate_hotkey: Hotkey::new(&["Ctrl", "Win"]),
            command_hotkey: Hotkey::new(&["Ctrl", "Win", "Alt"]),
            ask_hotkey: Hotkey::new(&["Ctrl", "Win", "Shift"]),
            paste_last_hotkey: Hotkey::new(&["Alt", "Shift", "Z"]),
            hands_free_hotkey: Hotkey::new(&["Ctrl", "Win", "Space"]),
            double_tap_hands_free: true,
            input_device: None,
            mic_warm: MicWarm::AfterUse,
            sounds: true,
            max_recording_secs: 600,
            stt_model: DEFAULT_STT_MODEL.into(),
            stt_fallback_model: DEFAULT_STT_FALLBACK.into(),
            language: "auto".into(),
            zero_data_retention: false,
            cleanup_model: DEFAULT_CLEANUP_MODEL.into(),
            ask_model: DEFAULT_ASK_MODEL.into(),
            cleanup: CleanupSettings::default(),
            app_styles: default_app_styles(),
            dictionary: vec![],
            builtin_off: vec![],
            snippets: vec![],
            ask_web_search: false,
            ask_research: true,
            insert_method: InsertMethod::Paste,
            restore_clipboard: true,
            trailing_space: true,
            smart_spacing: true,
            launch_at_login: !is_portable(),
            overlay_position: OverlayPosition::BottomCenter,
            pill_style: PillStyle::Dock,
            answers_position: AnswersPosition::LeftEdge,
            edge_sliver: true,
            assistant_position: AssistantPosition::WithPill,
            voice_visual: VoiceVisual::Aurora,
            notch_surface: NotchSurface::Atmospheric,
            live_preview: true,
            show_idle_pill: None,
            // Visible by default: the resting pill above the taskbar shows Vellum is running.
            idle_pill: IdlePill::Always,
            idle_pill_rev: PILL_REV,
            temperature_unit: TemperatureUnit::Fahrenheit,
            clock_format: ClockFormat::H12,
            motion: Motion::System,
            accent_hue: None,
            history_enabled: true,
            history_retention_days: 0,
            keep_audio: false,
            screen_context_for_ask: true,
            screen_context: true,
            circle_to_point: true,
            assistant_speak: true,
            assistant_platform: PLATFORM_OPENROUTER.into(),
            assistant_or_model: DEFAULT_OR_SPEECH_MODEL.into(),
            assistant_or_voice: DEFAULT_OR_VOICE.into(),
            assistant_voice: DEFAULT_VOICE_ID.into(),
            assistant_voice_name: "River".into(),
            assistant_tts_model: DEFAULT_TTS_MODEL.into(),
            assistant_speed: 1.0,
            // Half way: the level the owner found right (speech::gain), with room either side.
            assistant_volume: 0.5,
            assistant_volume_curve: VOLUME_CURVE,
            assistant_duck: true,
            assistant_memory: true,
            assistant_auto_memory: true,
            assistant_dictation_memory: false,
            alarm_volume: 0.8,
            connectors: vec![],
            mail_accounts: vec![],
            coding_agent: "claude".into(),
            coding_open_in: "terminal".into(),
            calendar: CalendarSettings::default(),
            default_models_seen: DEFAULT_MODELS_REVISION,
        }
    }
}

fn default_app_styles() -> Vec<AppStyle> {
    // Standard, not Light: prompts dictated into code tools need false starts and run-ons fixed
    // as much as anything else.
    let code = CleanupSettings {
        level: CleanupLevel::Standard,
        fillers: FillerMode::All,
        smart_formatting: false,
        ..CleanupSettings::default()
    };
    let chat = CleanupSettings { tone: Tone::Casual, ..CleanupSettings::default() };
    let email = CleanupSettings {
        level: CleanupLevel::Polished,
        fillers: FillerMode::All,
        redundancy: RedundancyMode::Concise,
        tone: Tone::Professional,
        ..CleanupSettings::default()
    };
    vec![
        AppStyle {
            id: "code".into(),
            name: "Code & terminals".into(),
            processes: ["code.exe", "cursor.exe", "windowsterminal.exe", "wezterm-gui.exe", "devenv.exe", "idea64.exe", "zed.exe", "alacritty.exe"]
                .iter().map(|s| s.to_string()).collect(),
            enabled: true,
            cleanup: code,
        },
        AppStyle {
            id: "chat".into(),
            name: "Chat".into(),
            processes: ["slack.exe", "discord.exe", "teams.exe", "ms-teams.exe", "telegram.exe", "whatsapp.exe", "signal.exe"]
                .iter().map(|s| s.to_string()).collect(),
            enabled: true,
            cleanup: chat,
        },
        AppStyle {
            id: "email".into(),
            name: "Email".into(),
            processes: ["outlook.exe", "olk.exe", "thunderbird.exe"].iter().map(|s| s.to_string()).collect(),
            enabled: true,
            cleanup: email,
        },
    ]
}

/// A model slot that can be updated when Vellum ships newer recommended defaults.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ModelSlot {
    Speech,
    SpeechBackup,
    Cleanup,
    Ask,
    Voice,
}

impl ModelSlot {
    pub const fn label(self) -> &'static str {
        match self {
            ModelSlot::Speech => "Speech",
            ModelSlot::SpeechBackup => "Speech backup",
            ModelSlot::Cleanup => "Cleanup",
            ModelSlot::Ask => "Ask",
            ModelSlot::Voice => "Voice",
        }
    }
}

/// One model slot where the user's saved model differs from Vellum's current default.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModelDiff {
    pub slot: ModelSlot,
    pub label: &'static str,
    pub current: String,
    pub recommended: String,
}

/// What Vellum should do about offering the current `DEFAULT_MODELS_REVISION`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DefaultModelsDecision {
    /// Already seen this revision (fresh install or already answered).
    UpToDate,
    /// Revision is older, but every active model slot already matches the current default.
    /// Quietly mark `default_models_seen = DEFAULT_MODELS_REVISION` without asking.
    MarkSeenSilently,
    /// Revision is older and at least one active model slot differs; prompt with these rows.
    Prompt(Vec<ModelDiff>),
}

/// Returns the model slots where `s` differs from Vellum's current defaults, in display order.
pub fn differing_model_slots(s: &Settings) -> Vec<ModelDiff> {
    let mut diffs = Vec::new();
    let mut check = |slot: ModelSlot, current: &str, recommended: &str| {
        if current.trim() != recommended {
            diffs.push(ModelDiff {
                slot,
                label: slot.label(),
                current: current.trim().to_string(),
                recommended: recommended.to_string(),
            });
        }
    };
    check(ModelSlot::Speech, &s.stt_model, DEFAULT_STT_MODEL);
    // "No backup" is a choice made in Settings, not an old default: leave it alone.
    if !s.stt_fallback_model.trim().is_empty() {
        check(ModelSlot::SpeechBackup, &s.stt_fallback_model, DEFAULT_STT_FALLBACK);
    }
    check(ModelSlot::Cleanup, &s.cleanup_model, DEFAULT_CLEANUP_MODEL);
    check(ModelSlot::Ask, &s.ask_model, DEFAULT_ASK_MODEL);
    if s.assistant_platform == PLATFORM_ELEVENLABS {
        check(ModelSlot::Voice, &s.assistant_tts_model, DEFAULT_TTS_MODEL);
    } else {
        check(ModelSlot::Voice, &s.assistant_or_model, DEFAULT_OR_SPEECH_MODEL);
    }
    diffs
}

/// Decides whether to ask the user about newer default models, quietly mark them seen, or do nothing.
pub fn check_default_models(s: &Settings) -> DefaultModelsDecision {
    if s.default_models_seen >= DEFAULT_MODELS_REVISION {
        return DefaultModelsDecision::UpToDate;
    }
    let diffs = differing_model_slots(s);
    if diffs.is_empty() {
        DefaultModelsDecision::MarkSeenSilently
    } else {
        DefaultModelsDecision::Prompt(diffs)
    }
}

/// Applies the user's answer to the new-default-models prompt: when `accept` is true, updates
/// only the slots that currently differ; in either case marks `default_models_seen` as seen.
/// Returns true if any model slot was changed.
pub fn apply_default_models_reply(s: &mut Settings, accept: bool) -> bool {
    let mut changed = false;
    if accept {
        for diff in differing_model_slots(s) {
            match diff.slot {
                ModelSlot::Speech => s.stt_model = DEFAULT_STT_MODEL.into(),
                ModelSlot::SpeechBackup => s.stt_fallback_model = DEFAULT_STT_FALLBACK.into(),
                ModelSlot::Cleanup => s.cleanup_model = DEFAULT_CLEANUP_MODEL.into(),
                ModelSlot::Ask => s.ask_model = DEFAULT_ASK_MODEL.into(),
                ModelSlot::Voice => {
                    if s.assistant_platform == PLATFORM_ELEVENLABS {
                        s.assistant_tts_model = DEFAULT_TTS_MODEL.into();
                    } else {
                        s.assistant_or_model = DEFAULT_OR_SPEECH_MODEL.into();
                    }
                }
            }
            changed = true;
        }
    }
    s.default_models_seen = DEFAULT_MODELS_REVISION;
    changed
}

impl Settings {
    /// Cleanup settings for the foreground process, honouring per-app styles.
    pub fn cleanup_for(&self, process: &str) -> (CleanupSettings, Option<String>) {
        let p = process.to_ascii_lowercase();
        for style in &self.app_styles {
            if style.enabled && style.processes.iter().any(|x| x.eq_ignore_ascii_case(&p)) {
                return (style.cleanup.clone(), Some(style.name.clone()));
            }
        }
        (self.cleanup.clone(), None)
    }
}

/// Resolve portable data folder for a given executable directory: active when a `portable` or
/// `portable.txt` marker file or an existing `data` folder sits next to the executable.
fn portable_dir_in(exe_dir: &std::path::Path) -> Option<PathBuf> {
    if exe_dir.join("portable").exists() || exe_dir.join("portable.txt").exists() || exe_dir.join("data").is_dir() {
        Some(exe_dir.join("data"))
    } else {
        None
    }
}

/// When running as a portable copy (a `portable` / `portable.txt` marker or `data` folder beside
/// `Vellum.exe`), returns `<exe_dir>\data` so all settings, databases, logs, and WebView2 cache
/// stay self-contained next to the executable. Never activates in sandbox builds.
pub fn portable_data_dir() -> Option<PathBuf> {
    static PORTABLE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    PORTABLE
        .get_or_init(|| {
            if crate::sandbox::ON {
                return None;
            }
            let exe = std::env::current_exe().ok()?;
            let dir = exe.parent()?;
            let candidate = portable_dir_in(dir)?;
            std::fs::create_dir_all(&candidate).ok()?;
            Some(candidate)
        })
        .clone()
}

/// True when Vellum is running in portable mode (storing data beside the executable).
pub fn is_portable() -> bool {
    portable_data_dir().is_some()
}

/// True when `exe` sits inside a Cargo build output directory (`<target>/<profile>/<bin>` or
/// `<target>/<triple>/<profile>/<bin>`). Binaries launched straight from a repo's `target\`
/// tree must never register themselves in Windows startup or run the in-app updater.
pub(crate) fn is_cargo_target_exe(exe: &std::path::Path) -> bool {
    let Some(exe_dir) = exe.parent() else { return false };
    if exe_dir.join(".cargo-lock").is_file() {
        return true;
    }
    let target_candidates = [exe_dir.parent(), exe_dir.parent().and_then(std::path::Path::parent)];
    target_candidates.into_iter().flatten().any(|dir| {
        dir.join(".rustc_info.json").is_file()
            || (dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("target"))
                && dir.parent().is_some_and(|p| p.join("Cargo.toml").is_file()))
    })
}

/// True when this process is a development or Cargo build-tree binary rather than an installed
/// or portable release copy:
/// - `tauri::is_dev()` (`!custom-protocol`): WebViews load `devUrl` (`http://localhost:1427`),
///   which fails with `ERR_CONNECTION_REFUSED` if Windows launches it at login without Vite;
/// - `cfg!(debug_assertions)`: Windows debug builds omit `windows_subsystem = "windows"`,
///   opening a console window at login and echoing logs to stderr;
/// - `is_cargo_target_exe(...)`: launched directly from Cargo's `target\` directory instead of
///   an installed or extracted portable folder.
pub(crate) fn is_dev_binary() -> bool {
    if tauri::is_dev() || cfg!(debug_assertions) {
        return true;
    }
    static IN_TARGET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IN_TARGET.get_or_init(|| std::env::current_exe().ok().is_some_and(|p| is_cargo_target_exe(&p)))
}

/// Dedicated WebView2 user-data directory for portable mode (`<exe_dir>\data\webview`), or `None`
/// for normal installs (which use WebView2's default `%LOCALAPPDATA%` location).
pub fn webview_data_dir() -> Option<PathBuf> {
    let dir = portable_data_dir()?.join("webview");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir)
}

pub fn data_dir() -> PathBuf {
    if let Some(dir) = portable_data_dir() {
        return dir;
    }
    let dir = dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join(crate::sandbox::data_folder());
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn load() -> Settings {
    let mut s = match std::fs::read_to_string(settings_path()) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
            log::warn!("settings.json unreadable ({e}); keeping a backup and using defaults");
            let _ = std::fs::copy(settings_path(), data_dir().join("settings.corrupt.json"));
            Settings::default()
        }),
        Err(_) => Settings::default(),
    };
    s.tidy();
    s
}

/// The current assistant volume curve (speech::gain): squared, 100% at 0.2 of full scale.
pub const VOLUME_CURVE: u8 = 2;

/// `idle_pill_rev` for files saved since the resting pill became the default.
pub const PILL_REV: u8 = 1;

impl Settings {
    /// Pull values an older build allowed back into today's ranges.
    fn tidy(&mut self) {
        self.tidy_with(|| crate::secrets::get_eleven().is_some());
    }

    /// `tidy`, with whether an ElevenLabs key is stored asked only when it matters.
    fn tidy_with(&mut self, has_eleven_key: impl FnOnce() -> bool) {
        // Files from before the platform choice: whoever set up ElevenLabs keeps it; everyone
        // else gets OpenRouter, which needs no second key.
        if self.assistant_platform.is_empty() {
            self.assistant_platform = if has_eleven_key() { PLATFORM_ELEVENLABS } else { PLATFORM_OPENROUTER }.into();
        } else if self.assistant_platform != PLATFORM_ELEVENLABS {
            self.assistant_platform = PLATFORM_OPENROUTER.into();
        }
        if self.assistant_or_model.trim().is_empty() {
            self.assistant_or_model = DEFAULT_OR_SPEECH_MODEL.into();
        }
        if self.assistant_or_voice.trim().is_empty() {
            self.assistant_or_voice = DEFAULT_OR_VOICE.into();
        }
        // Coding agents by today's ids ("codex" became ChatGPT), and a known route.
        self.coding_agent = crate::coding_agents::canonical_id(&self.coding_agent);
        if !["terminal", "app", "t3code"].contains(&self.coding_open_in.as_str()) {
            self.coding_open_in = "terminal".into();
        }
        // The old idle switch: off stays off; on takes the default (the visible pill, below).
        if self.show_idle_pill.take() == Some(false) {
            self.idle_pill = IdlePill::Never;
        }
        // Saved under the old "On hover" default: the pill now shows at rest. A choice of Hidden
        // is kept; this runs once.
        if self.idle_pill_rev < PILL_REV {
            if self.idle_pill == IdlePill::Hover {
                self.idle_pill = IdlePill::Always;
            }
            self.idle_pill_rev = PILL_REV;
        }
        self.assistant_speed = self.assistant_speed.clamp(crate::assistant::MIN_SPEED, crate::assistant::MAX_SPEED);
        // A volume saved as a straight gain moves to the slider level that plays no louder.
        if self.assistant_volume_curve < VOLUME_CURVE {
            self.assistant_volume = crate::speech::level_for_gain(self.assistant_volume);
            self.assistant_volume_curve = VOLUME_CURVE;
        }
    }
}

/// Saves from the main window and the pill can arrive at once, and they share the temp file.
static SAVE_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

/// Atomic write: temp file then rename, so a crash never leaves a half-written file. One save
/// at a time, so two writers never interleave in the temp file or rename it from under each other.
pub fn save(s: &Settings) -> anyhow::Result<()> {
    let _one_at_a_time = SAVE_LOCK.lock();
    let tmp = data_dir().join("settings.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(s)?)?;
    std::fs::rename(&tmp, settings_path())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assistant_speed_defaults_to_1x_and_stays_within_1_5x() {
        assert_eq!(Settings::default().assistant_speed, 1.0);
        let mut s: Settings = serde_json::from_str(r#"{"assistantSpeed":2.0}"#).unwrap();
        s.tidy();
        assert_eq!(s.assistant_speed, 1.5);
        let mut s: Settings = serde_json::from_str(r#"{"assistantSpeed":1.25}"#).unwrap();
        s.tidy();
        assert_eq!(s.assistant_speed, 1.25);
    }

    #[test]
    fn old_volume_converts_to_the_same_loudness() {
        // The owner's 5% under the old mapping is the new 50%.
        let mut s: Settings = serde_json::from_str(r#"{"assistantVolume":0.05}"#).unwrap();
        s.tidy();
        assert!((s.assistant_volume - 0.5).abs() < 1e-4, "{}", s.assistant_volume);
        assert_eq!(s.assistant_volume_curve, VOLUME_CURVE);
        // Anything louder than the new top lands at 100%, which is quieter than before.
        let mut s: Settings = serde_json::from_str(r#"{"assistantVolume":0.55}"#).unwrap();
        s.tidy();
        assert_eq!(s.assistant_volume, 1.0);
        // Saved under today's curve: left alone, and converting twice changes nothing.
        let mut s: Settings = serde_json::from_str(r#"{"assistantVolume":0.3,"assistantVolumeCurve":2}"#).unwrap();
        s.tidy();
        s.tidy();
        assert_eq!(s.assistant_volume, 0.3);
        // A fresh install starts at 50% on today's curve.
        let mut d = Settings::default();
        d.tidy();
        assert_eq!((d.assistant_volume, d.assistant_volume_curve), (0.5, VOLUME_CURVE));
    }

    #[test]
    fn resting_pill_is_the_default_and_old_hover_files_move_once() {
        assert_eq!(Settings::default().idle_pill, IdlePill::Always);
        // A file from before: "hover" moves to the visible pill, Hidden stays hidden.
        for (saved, now) in [("hover", IdlePill::Always), ("never", IdlePill::Never), ("always", IdlePill::Always)] {
            let mut s: Settings = serde_json::from_str(&format!(r#"{{"idlePill":"{saved}"}}"#)).unwrap();
            s.tidy_with(|| false);
            assert_eq!((s.idle_pill.clone(), s.idle_pill_rev), (now, PILL_REV), "{saved}");
        }
        // Chosen after the move: On hover is kept.
        let mut s: Settings = serde_json::from_str(&format!(r#"{{"idlePill":"hover","idlePillRev":{PILL_REV}}}"#)).unwrap();
        s.tidy_with(|| false);
        assert_eq!(s.idle_pill, IdlePill::Hover);
    }

    #[test]
    fn voice_platform_defaults_to_openrouter_and_migrates_elevenlabs_users() {
        let d = Settings::default();
        assert_eq!((d.assistant_platform.as_str(), d.assistant_or_model.as_str(), d.assistant_or_voice.as_str()), ("openrouter", "speechify/simba-3.5", "beth"));
        // A file from before the choice reads as "" (field-level default), then tidy decides.
        let old = r#"{"assistantVoice":"abc"}"#;
        let mut s: Settings = serde_json::from_str(old).unwrap();
        assert_eq!(s.assistant_platform, "");
        s.tidy_with(|| true);
        assert_eq!(s.assistant_platform, "elevenlabs", "an ElevenLabs key on file keeps ElevenLabs");
        assert_eq!(s.assistant_voice, "abc");
        let mut s: Settings = serde_json::from_str(old).unwrap();
        s.tidy_with(|| false);
        assert_eq!(s.assistant_platform, "openrouter");
        assert_eq!((s.assistant_or_model.as_str(), s.assistant_or_voice.as_str()), ("speechify/simba-3.5", "beth"));
        // A saved choice stands, whatever keys exist; the key isn't even looked up.
        let mut s: Settings = serde_json::from_str(r#"{"assistantPlatform":"openrouter"}"#).unwrap();
        s.tidy_with(|| panic!("not asked"));
        assert_eq!(s.assistant_platform, "openrouter");
        let mut s: Settings = serde_json::from_str(r#"{"assistantPlatform":"elevenlabs"}"#).unwrap();
        s.tidy_with(|| panic!("not asked"));
        assert_eq!(s.assistant_platform, "elevenlabs");
        // Anything else (the old Windows voice, a typo) goes to OpenRouter; blanks get defaults.
        let mut s: Settings = serde_json::from_str(r#"{"assistantPlatform":"windows","assistantOrModel":" ","assistantOrVoice":""}"#).unwrap();
        s.tidy_with(|| true);
        assert_eq!((s.assistant_platform.as_str(), s.assistant_or_model.as_str(), s.assistant_or_voice.as_str()), ("openrouter", "speechify/simba-3.5", "beth"));
    }

    #[test]
    fn coding_agent_choices_migrate() {
        let load = |j: &str| {
            let mut s: Settings = serde_json::from_str(j).unwrap();
            s.tidy_with(|| false);
            (s.coding_agent, s.coding_open_in)
        };
        // Codex is ChatGPT's coding agent now; the old value keeps choosing it.
        assert_eq!(load(r#"{"codingAgent":"codex","codingOpenIn":"app"}"#), ("chatgpt".into(), "app".into()));
        assert_eq!(load(r#"{"codingAgent":"claude","codingOpenIn":"t3code"}"#), ("claude".into(), "t3code".into()));
        assert_eq!(load(r#"{"codingAgent":"gemini"}"#), ("gemini".into(), "terminal".into()));
        // Blank or unknown routes fall back; an agent only T3 Code knows is kept.
        assert_eq!(load(r#"{"codingAgent":"","codingOpenIn":"somewhere"}"#), ("claude".into(), "terminal".into()));
        assert_eq!(load(r#"{"codingAgent":"pi"}"#), ("pi".into(), "terminal".into()));
        assert_eq!(Settings::default().coding_agent, "claude");
    }

    #[test]
    fn partial_json_fills_defaults() {
        let s: Settings = serde_json::from_str(r#"{"language":"de"}"#).unwrap();
        assert_eq!(s.language, "de");
        assert_eq!(s.stt_model, DEFAULT_STT_MODEL);
        assert_eq!(s.cleanup.level, CleanupLevel::Standard);
        assert_eq!(s.pill_style, PillStyle::Dock);
        assert_eq!(s.answers_position, AnswersPosition::LeftEdge);
        assert!(s.edge_sliver);
        assert_eq!(s.assistant_position, AssistantPosition::WithPill);
        assert_eq!(s.voice_visual, VoiceVisual::Aurora);
        assert_eq!(s.notch_surface, NotchSurface::Atmospheric);
        assert!(s.live_preview);
    }

    #[test]
    fn widget_settings_round_trip_camel_case() {
        let s: Settings = serde_json::from_str(
            r#"{"pillStyle":"minimal","answersPosition":"rightEdge","edgeSliver":false,"assistantPosition":"topCenter","voiceVisual":"bars","notchSurface":"obsidian","livePreview":false}"#,
        )
        .unwrap();
        assert_eq!(s.pill_style, PillStyle::Minimal);
        assert_eq!(s.answers_position, AnswersPosition::RightEdge);
        assert!(!s.edge_sliver);
        assert_eq!(s.assistant_position, AssistantPosition::TopCenter);
        assert_eq!(s.voice_visual, VoiceVisual::Bars);
        assert_eq!(s.notch_surface, NotchSurface::Obsidian);
        assert!(!s.live_preview);
        let j = serde_json::to_string(&s).unwrap();
        assert!(j.contains(r#""pillStyle":"minimal""#));
        assert!(j.contains(r#""answersPosition":"rightEdge""#));
        assert!(j.contains(r#""edgeSliver":false"#));
        assert!(j.contains(r#""assistantPosition":"topCenter""#));
        assert!(j.contains(r#""voiceVisual":"bars""#));
        assert!(j.contains(r#""notchSurface":"obsidian""#));
        assert!(j.contains(r#""livePreview":false"#));
    }

    #[test]
    fn app_style_overrides_by_process() {
        let s = Settings::default();
        let (c, name) = s.cleanup_for("Code.exe");
        assert!(!c.smart_formatting, "the code style's own setting applies");
        assert_eq!(name.as_deref(), Some("Code & terminals"));
        let (c, name) = s.cleanup_for("notepad.exe");
        assert!(c.smart_formatting);
        assert!(name.is_none());
    }

    #[test]
    fn old_settings_json_loads_with_default_models_seen_zero() {
        let old = r#"{
            "onboarded": true,
            "sttModel": "openai/gpt-4o-mini-transcribe",
            "sttFallbackModel": "openai/whisper-1",
            "cleanupModel": "deepseek/deepseek-v4.1-flash",
            "askModel": "deepseek/deepseek-v4.1-flash",
            "assistantPlatform": "openrouter",
            "assistantOrModel": "speechify/simba-3.5"
        }"#;
        let mut s: Settings = serde_json::from_str(old).unwrap();
        s.tidy_with(|| false);
        assert_eq!(s.default_models_seen, 0);
        assert!(s.onboarded);
        assert_eq!(s.stt_model, "openai/gpt-4o-mini-transcribe");
    }

    #[test]
    fn fresh_install_is_never_asked_about_default_models() {
        let s = Settings::default();
        assert_eq!(s.default_models_seen, DEFAULT_MODELS_REVISION);
        assert_eq!(check_default_models(&s), DefaultModelsDecision::UpToDate);
    }

    #[test]
    fn old_file_with_old_models_asks_and_lists_only_differing_slots() {
        let old = r#"{
            "sttModel": "nvidia/nemotron-3.5-transcribe",
            "sttFallbackModel": "openai/whisper-1",
            "cleanupModel": "deepseek/deepseek-v4.1-flash",
            "askModel": "deepseek/deepseek-v4.1-flash",
            "assistantPlatform": "openrouter",
            "assistantOrModel": "speechify/simba-3.5"
        }"#;
        let mut s: Settings = serde_json::from_str(old).unwrap();
        s.tidy_with(|| false);
        assert_eq!(
            check_default_models(&s),
            DefaultModelsDecision::Prompt(vec![
                ModelDiff {
                    slot: ModelSlot::Speech,
                    label: "Speech",
                    current: "nvidia/nemotron-3.5-transcribe".into(),
                    recommended: DEFAULT_STT_MODEL.into(),
                },
                ModelDiff {
                    slot: ModelSlot::SpeechBackup,
                    label: "Speech backup",
                    current: "openai/whisper-1".into(),
                    recommended: DEFAULT_STT_FALLBACK.into(),
                },
                ModelDiff {
                    slot: ModelSlot::Cleanup,
                    label: "Cleanup",
                    current: "deepseek/deepseek-v4.1-flash".into(),
                    recommended: DEFAULT_CLEANUP_MODEL.into(),
                },
            ])
        );
    }

    #[test]
    fn old_file_already_on_new_defaults_is_marked_seen_silently() {
        let json = serde_json::json!({
            "sttModel": DEFAULT_STT_MODEL,
            "sttFallbackModel": DEFAULT_STT_FALLBACK,
            "cleanupModel": DEFAULT_CLEANUP_MODEL,
            "askModel": DEFAULT_ASK_MODEL,
            "assistantPlatform": PLATFORM_OPENROUTER,
            "assistantOrModel": DEFAULT_OR_SPEECH_MODEL,
        })
        .to_string();
        let mut s: Settings = serde_json::from_str(&json).unwrap();
        s.tidy_with(|| false);
        assert_eq!(s.default_models_seen, 0);
        assert_eq!(check_default_models(&s), DefaultModelsDecision::MarkSeenSilently);
    }

    #[test]
    fn a_speech_backup_turned_off_is_not_offered_back() {
        let mut s = Settings { default_models_seen: 0, stt_fallback_model: String::new(), ..Settings::default() };
        assert_eq!(check_default_models(&s), DefaultModelsDecision::MarkSeenSilently);
        s.stt_model = "openai/whisper-1".into();
        assert_eq!(differing_model_slots(&s).iter().map(|d| d.slot).collect::<Vec<_>>(), vec![ModelSlot::Speech]);
        apply_default_models_reply(&mut s, true);
        assert_eq!(s.stt_fallback_model, "");
    }

    #[test]
    fn accepting_default_models_changes_only_differing_slots() {
        let mut s = Settings {
            default_models_seen: 0,
            stt_model: "openai/whisper-1".into(),
            stt_fallback_model: DEFAULT_STT_FALLBACK.into(),
            cleanup_model: "openai/gpt-4.1-mini".into(),
            ask_model: DEFAULT_ASK_MODEL.into(),
            assistant_platform: PLATFORM_ELEVENLABS.into(),
            assistant_tts_model: "eleven_flash_v2_5".into(),
            assistant_or_model: "openai/gpt-4o-mini-tts".into(),
            language: "de".into(),
            ..Settings::default()
        };
        let diffs = differing_model_slots(&s);
        assert_eq!(
            diffs.iter().map(|d| d.slot).collect::<Vec<_>>(),
            vec![ModelSlot::Speech, ModelSlot::Cleanup, ModelSlot::Voice]
        );
        assert!(apply_default_models_reply(&mut s, true));
        assert_eq!(s.stt_model, DEFAULT_STT_MODEL);
        assert_eq!(s.stt_fallback_model, DEFAULT_STT_FALLBACK);
        assert_eq!(s.cleanup_model, DEFAULT_CLEANUP_MODEL);
        assert_eq!(s.ask_model, DEFAULT_ASK_MODEL);
        assert_eq!(s.assistant_tts_model, DEFAULT_TTS_MODEL);
        // Inactive platform's model and unrelated settings stay untouched.
        assert_eq!(s.assistant_or_model, "openai/gpt-4o-mini-tts");
        assert_eq!(s.language, "de");
        assert_eq!(s.default_models_seen, DEFAULT_MODELS_REVISION);
        assert_eq!(check_default_models(&s), DefaultModelsDecision::UpToDate);
    }

    #[test]
    fn declining_default_models_keeps_user_models_and_marks_revision_seen() {
        let mut s = Settings {
            default_models_seen: 0,
            stt_model: "openai/whisper-1".into(),
            cleanup_model: "openai/gpt-4.1-mini".into(),
            ..Settings::default()
        };
        assert!(!apply_default_models_reply(&mut s, false));
        assert_eq!(s.stt_model, "openai/whisper-1");
        assert_eq!(s.cleanup_model, "openai/gpt-4.1-mini");
        assert_eq!(s.default_models_seen, DEFAULT_MODELS_REVISION);
        assert_eq!(check_default_models(&s), DefaultModelsDecision::UpToDate);
    }

    #[test]
    fn portable_mode_detects_marker_files_and_data_folder() {
        let root = std::env::temp_dir().join(format!("vellum-portable-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(portable_dir_in(&root), None);

        std::fs::write(root.join("portable"), b"").unwrap();
        assert_eq!(portable_dir_in(&root), Some(root.join("data")));
        std::fs::remove_file(root.join("portable")).unwrap();

        std::fs::write(root.join("portable.txt"), b"").unwrap();
        assert_eq!(portable_dir_in(&root), Some(root.join("data")));
        std::fs::remove_file(root.join("portable.txt")).unwrap();

        std::fs::create_dir_all(root.join("data")).unwrap();
        assert_eq!(portable_dir_in(&root), Some(root.join("data")));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cargo_target_exe_detection_matches_build_trees_and_ignores_installs() {
        let root = std::env::temp_dir().join(format!("vellum-target-exe-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);

        // Installed or extracted portable copy: never treated as a Cargo build tree.
        let installed = root.join("AppData").join("Local").join("Vellum").join("vellum.exe");
        std::fs::create_dir_all(installed.parent().unwrap()).unwrap();
        assert!(!is_cargo_target_exe(&installed));

        // Folder literally named "target" without Cargo markers or sibling Cargo.toml: safe.
        let benign_target = root.join("tools").join("target").join("Vellum").join("vellum.exe");
        std::fs::create_dir_all(benign_target.parent().unwrap()).unwrap();
        assert!(!is_cargo_target_exe(&benign_target));

        // Standard Cargo layout: <crate>/Cargo.toml + <crate>/target/release/vellum.exe
        let crate_dir = root.join("repo").join("src-tauri");
        let release_exe = crate_dir.join("target").join("release").join("vellum.exe");
        std::fs::create_dir_all(release_exe.parent().unwrap()).unwrap();
        std::fs::write(crate_dir.join("Cargo.toml"), b"[package]\nname = \"vellum\"\n").unwrap();
        assert!(is_cargo_target_exe(&release_exe));

        // Target-triple layout: <crate>/target/x86_64-pc-windows-msvc/release/vellum.exe
        let triple_exe = crate_dir.join("target").join("x86_64-pc-windows-msvc").join("release").join("vellum.exe");
        std::fs::create_dir_all(triple_exe.parent().unwrap()).unwrap();
        assert!(is_cargo_target_exe(&triple_exe));

        // Custom CARGO_TARGET_DIR with `.rustc_info.json` and no adjacent Cargo.toml.
        let custom_target = root.join("cargo-out");
        let custom_exe = custom_target.join("release").join("vellum.exe");
        std::fs::create_dir_all(custom_exe.parent().unwrap()).unwrap();
        std::fs::write(custom_target.join(".rustc_info.json"), b"{}").unwrap();
        assert!(is_cargo_target_exe(&custom_exe));

        // Profile dir carrying `.cargo-lock` directly next to the binary.
        let lock_dir = root.join("custom-profile");
        let lock_exe = lock_dir.join("vellum.exe");
        std::fs::create_dir_all(&lock_dir).unwrap();
        std::fs::write(lock_dir.join(".cargo-lock"), b"").unwrap();
        assert!(is_cargo_target_exe(&lock_exe));

        let _ = std::fs::remove_dir_all(&root);
    }
}
