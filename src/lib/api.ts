import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type CleanupLevel = "raw" | "light" | "standard" | "polished";
export type FillerMode = "keep" | "hesitations" | "all";
export type RedundancyMode = "off" | "repeats" | "concise";
export type Tone = "natural" | "casual" | "professional" | "concise";

export interface CleanupSettings {
  level: CleanupLevel;
  fillers: FillerMode;
  redundancy: RedundancyMode;
  selfCorrections: boolean;
  spokenFormatting: boolean;
  smartFormatting: boolean;
  tone: Tone;
  customInstructions: string;
  llmMinWords: number;
}

export interface AppStyle {
  id: string;
  name: string;
  processes: string[];
  enabled: boolean;
  cleanup: CleanupSettings;
}

export interface DictionaryEntry {
  id: string;
  term: string;
  soundsLike: string[];
}

export interface Snippet {
  id: string;
  trigger: string;
  expansion: string;
}

export interface Hotkey {
  keys: string[];
}

export interface Settings {
  onboarded: boolean;
  dictateHotkey: Hotkey;
  commandHotkey: Hotkey;
  askHotkey: Hotkey;
  pasteLastHotkey: Hotkey;
  handsFreeHotkey: Hotkey;
  doubleTapHandsFree: boolean;
  inputDevice: string | null;
  micWarm: "never" | "afterUse" | "always";
  sounds: boolean;
  maxRecordingSecs: number;
  sttModel: string;
  sttFallbackModel: string;
  language: string;
  zeroDataRetention: boolean;
  cleanupModel: string;
  askModel: string;
  cleanup: CleanupSettings;
  appStyles: AppStyle[];
  dictionary: DictionaryEntry[];
  /** Built-in spellings the user switched off, by written term. */
  builtinOff: string[];
  snippets: Snippet[];
  askWebSearch: boolean;
  /** Deep research in the background: a spoken summary and a report saved in Notes. */
  askResearch: boolean;
  insertMethod: "paste" | "type";
  restoreClipboard: boolean;
  trailingSpace: boolean;
  smartSpacing: boolean;
  launchAtLogin: boolean;
  overlayPosition: "bottomCenter" | "topCenter";
  pillStyle: "dock" | "compact" | "minimal";
  answersPosition: "withPill" | "leftEdge" | "rightEdge" | "hidden";
  /** Show the subtle resting obsidian tab on the screen edge when Assistant history is docked to an edge. */
  edgeSliver: boolean;
  assistantPosition: "withPill" | "topCenter" | "bottomCenter";
  /** Dictation animation visual in the pill / notch. */
  voiceVisual: "aurora" | "bars" | "halftone";
  /** Inner card atmosphere inside the top notch and assistant cards. */
  notchSurface: "atmospheric" | "obsidian";
  /** Show live dictated text and real-time cleanup/editing directly in the overlay. */
  livePreview: boolean;
  /** When the pill shows while nothing is happening: always, when the pointer comes near, or never. */
  idlePill: "always" | "hover" | "never";
  /** Which default idlePill was saved under (Rust moves old "hover" files to "always" once). */
  idlePillRev: number;
  temperatureUnit: "fahrenheit" | "celsius";
  clockFormat: "12h" | "24h";
  motion: "system" | "full" | "reduced";
  /** The main colour as an OKLCH hue (lib/accent.ts); null is the original violet. */
  accentHue: number | null;
  historyEnabled: boolean;
  historyRetentionDays: number;
  keepAudio: boolean;
  screenContextForAsk: boolean;
  screenContext: boolean;
  circleToPoint: boolean;
  assistantSpeak: boolean;
  /** Where the voice comes from; the Windows voice only fills in when it fails or has no key. */
  assistantPlatform: VoicePlatform;
  /** The OpenRouter speech model and voice (assistantPlatform "openrouter"). */
  assistantOrModel: string;
  assistantOrVoice: string;
  /** The ElevenLabs voice and model (assistantPlatform "elevenlabs"). */
  assistantVoice: string;
  assistantVoiceName: string;
  assistantTtsModel: string;
  /** 0.8–1.5; whatever the model can't do natively is time-stretched on this PC. */
  assistantSpeed: number;
  /** The assistant's voice volume slider, 0–1 (50% is the comfortable default; the backend maps it to a gain). */
  assistantVolume: number;
  /** Which slider-to-loudness mapping assistantVolume was saved under; the backend owns it. */
  assistantVolumeCurve: number;
  assistantDuck: boolean;
  assistantMemory: boolean;
  /** Pick up durable facts from conversations without being asked. */
  assistantAutoMemory: boolean;
  /** Opt-in: also scan dictated text locally for plain first-person durable facts. */
  assistantDictationMemory: boolean;
  /** Loudness of the alarm sound, 0–1. */
  alarmVolume: number;
  connectors: Connector[];
  mailAccounts: MailAccount[];
  /** The coding agent used when the user names none: a CodingAgent id ("claude", "chatgpt",
   *  "gemini"…). An old "codex" is read as "chatgpt" by the backend. */
  codingAgent: string;
  codingOpenIn: CodingRoute;
  calendar: CalendarSettings;
  /** The DEFAULT_MODELS_REVISION already seen (accepted or declined). */
  defaultModelsSeen: number;
}

export type CodingRoute = "terminal" | "app" | "t3code";

/** A built-in spelling (vocab.rs): what a speech model writes instead (empty: casing only). */
export type BuiltinTerm = { term: string; heard: string[] };
export type BuiltinGroup = { name: string; terms: BuiltinTerm[] };

/** A rectangle in CSS pixels of a window. */
export type Rect = { x: number; y: number; w: number; h: number };

/** Whether an agent can run on one route, how, or what would enable it. */
export interface CodingRouteState {
  ok: boolean;
  /** How it runs there: "claude CLI", "the ChatGPT app", "gemini-4-neon in T3 Code". */
  via: string;
  /** What would make it run there. */
  hint: string;
  /** The route doesn't exist for this agent (Grok has no desktop app). */
  none: boolean;
}

export interface CodingAgent {
  id: string;
  name: string;
  /** The lab, or "Codex" under ChatGPT. */
  subtitle: string;
  /** Logo id in brands.ts; empty for agents only T3 Code knows. */
  brand: string;
  terminal: CodingRouteState;
  app: CodingRouteState;
  t3code: CodingRouteState;
}

export type CalendarProvider = "" | "google" | "microsoft" | "local";

export interface CalendarSettings {
  /** "" until the user picks one. */
  provider: CalendarProvider;
  /** Empty for the account's main calendar. */
  calendarId: string;
  calendarName: string;
  eventMinutes: number;
  /** Alert this long before an event on this PC; 0 for none. */
  alertMinutes: number;
  /** Client IDs for builds made without them (they are public; Google's secret is not kept here). */
  googleClientId: string;
  microsoftClientId: string;
}

export interface CalendarAccount {
  configured: boolean;
  builtIn: boolean;
  hasSecret: boolean;
  signedIn: boolean;
  email: string;
}

export interface CalendarStatus {
  google: CalendarAccount;
  microsoft: CalendarAccount;
}

export interface CalendarInfo {
  id: string;
  name: string;
  primary: boolean;
}

/** An event in local time ("2026-11-28T13:00:00"); an all-day event ends at midnight after its last day. */
export interface CalEvent {
  id: string;
  title: string;
  start: string;
  end: string;
  allDay: boolean;
  location: string;
  notes: string;
  attendees: string[];
  link: string;
}

export interface Connector {
  id: string;
  name: string;
  url: string;
  command: string;
  auth: "oauth" | "token" | "none";
  enabled: boolean;
  confirmWrites: boolean;
}

export interface ConnectorStatus {
  id: string;
  state: "off" | "connecting" | "ready" | "signin" | "error";
  message: string;
  tools: { name: string; title: string; readOnly: boolean }[];
}

export type MailSecurity = "tls" | "starttls";

export interface MailAccount {
  id: string;
  name: string;
  preset: "gmail" | "proton" | "hostinger" | "custom";
  email: string;
  username: string;
  imapHost: string;
  imapPort: number;
  imapSecurity: MailSecurity;
  smtpHost: string;
  smtpPort: number;
  smtpSecurity: MailSecurity;
  enabled: boolean;
}

export interface MailStatus {
  id: string;
  state: "off" | "connecting" | "ready" | "signin" | "error";
  message: string;
  hasPassword: boolean;
  tools: { name: string; title: string; readOnly: boolean }[];
}

export interface VoiceKeyStatus {
  masked: string | null;
  fromEnv: boolean;
  account: { tier: string; used: number; limit: number } | null;
  error: string | null;
}

export interface VoiceInfo {
  id: string;
  name: string;
  description: string;
  category: string;
}

export type VoicePlatform = "openrouter" | "elevenlabs";

/** One OpenRouter speech model (speech_models). */
export interface SpeechModel {
  id: string;
  name: string;
  provider: string;
  voices: string[] | null;
  /** The speed range the model accepts natively; null: it publishes none. */
  speed: [number, number] | null;
  /** USD per input character; 0 when OpenRouter lists no price. */
  pricePerChar: number;
  /** Also billed for the audio it produces, so pricePerChar is only part of the cost. */
  billsOutput: boolean;
  recommended: boolean;
  /** How fast it starts speaking, as measured; null when not measured. */
  note: string | null;
}

/** What voice_preview should say; anything left out comes from the saved settings. */
export interface PreviewOptions {
  platform?: VoicePlatform;
  model?: string;
  voice?: string;
  name?: string;
}

export interface Fact {
  id: number;
  text: string;
  created: string;
  /** Never changed or let go automatically. */
  locked: boolean;
  /** Picked up automatically rather than told or typed in. */
  learned: boolean;
  /** Category tag ("person", "place", "work", "routine", "tool", "preference", or ""). */
  kind?: string;
  /** Origin ("", "ask", or "dictation"). */
  source?: string;
  /** How many times later exchanges confirmed or relied on this fact. */
  uses?: number;
}

export interface MemoryChange {
  changeId: number;
  op: "added" | "updated" | "forgot";
  id: number;
  text: string;
}

export interface MemoryEventPayload {
  changes: MemoryChange[];
  onCard: boolean;
}

export interface Reminder {
  id: number;
  /** Local time; for a series, the next occurrence. */
  due: string;
  text: string;
  timer: boolean;
  /** "", "daily", "weekdays", "weekends", "weekly:mon,wed", "every:30m" */
  repeat: string;
  kind: "reminder" | "alarm";
  /** A paused series keeps its rule but doesn't go off. */
  paused: boolean;
  /** The last occurrence slept through (PC off or asleep); empty if none. */
  missed: string;
  /** A one-off that has gone off or was missed. */
  done: boolean;
}

export interface Note {
  id: number;
  title: string;
  body: string;
  /** "note", or "research" for a saved research report. */
  kind: string;
  created: string;
  updated: string;
  pinned: boolean;
  /** JSON list of sources (research notes). */
  sources: string;
}

export interface NoteHit {
  id: number;
  title: string;
  snippet: string;
  kind: string;
  created: string;
  updated: string;
  pinned: boolean;
}

export interface Source {
  url: string;
  title: string;
}

/** The overlay conversation card's event stream. */
export type AssistantEvent =
  | { kind: "start"; turn?: number; question: string; newThread: boolean; app: string; reminder: boolean }
  | { kind: "delta"; text: string }
  | { kind: "tool"; id: string; label: string; state: "running" | "ok" | "failed" | "ask" }
  | { kind: "sources"; items: Source[] }
  | { kind: "speaking"; on: boolean }
  | { kind: "done"; ms: number }
  | { kind: "error"; message: string }
  /** A reminder or alarm went off: the card offers Snooze and Dismiss, and lights while it rings. */
  | { kind: "alert"; id: number; alarm: boolean; ringing: boolean; snooze: boolean }
  /** A button on the answer card that opens part of the app ("openCalendar", "openNote:12"). */
  | { kind: "action"; action: string; label: string }
  /** The card's title for this turn in place of "Reminder" ("Research ready"). */
  | { kind: "heading"; title: string }
  /** Automatic memory updates applied after a turn, rendered as quiet chips with Undo. */
  | { kind: "memory"; turn: number; changes: MemoryChange[] }
  /** App control at work in another app: which app, the step it is on and what that step does.
   *  `id` is the tool row it belongs to; `step` counts from 1 (0 while the app is opening) up to
   *  `max`, the most steps one run takes. */
  | { kind: "operate"; id: string; app: string; step: number; max: number; act: OperateAct; label: string; state: OperateState };

export type OperateAct = "" | "read" | "launch" | "click" | "double" | "right" | "hover" | "type" | "key" | "scroll" | "window" | "wait";
export type OperateState = "reading" | "acting" | "confirm" | "done" | "failed" | "stopped";

export interface Entry {
  id: number;
  createdAt: string;
  mode: string;
  raw: string;
  text: string;
  app: string;
  process: string;
  style: string;
  durationMs: number;
  words: number;
  sttModel: string;
  sttMs: number;
  llmMs: number;
  totalMs: number;
  status: "ok" | "failed";
  error: string;
  audioPath: string;
  cost: number;
}

export interface Stats {
  totalWords: number;
  totalDictations: number;
  wordsToday: number;
  wordsWeek: number;
  avgWpm: number;
  minutesSaved: number;
  streakDays: number;
  medianLatencyMs: number;
  totalCost: number;
  daily: [string, number][];
  /** Words by hour of the local day (24 values, midnight first) over the last 90 days. */
  hours?: number[];
  /** The apps most words went to over the last 30 days, most first (at most three). */
  apps?: { app: string; process: string; words: number }[];
  /** [yyyy-mm-dd, hour of the local day, words] for each hour with words, last twelve weeks. */
  dayHours?: [string, number, number][];
  /** [yyyy-mm-dd, words, ms spoken, mean ms from release to text] for the last 14 days with dictation. */
  fortnight?: [string, number, number, number][];
}

/** What History's chips filter by: everything, one mode, or the entries that failed. */
export type HistoryKind = "" | "dictate" | "command" | "ask" | "failed";
/** What a delete that waits on its Undo removes (pending.rs). */
export type DeleteKind = "history" | "note";
export interface HistoryCounts {
  all: number;
  dictate: number;
  command: number;
  ask: number;
  failed: number;
}

export interface KeyInfo {
  label: string | null;
  usage: number | null;
  limit: number | null;
  limitRemaining: number | null;
  limitReset: string | null;
  usageDaily: number | null;
  usageMonthly: number | null;
  budgetLimit: number | null;
  budgetRemaining: number | null;
  accountCredits: number | null;
  accountUsage: number | null;
  accountRemaining: number | null;
}

export interface ModelInfo {
  id: string;
  name: string;
  openWeights: boolean;
  pricePerMinute: number | null;
}

export interface AppInfo {
  version: string;
  processes: number;
  workingSetMb: number;
  privateMb: number;
  dataDir: string;
}

export interface UpdateAvailable {
  version: string;
  current: string;
  notes: string | null;
}

/** update.rs: what the last check found, and whether a check or an install is running. */
export interface UpdateStatus {
  current: string;
  available: UpdateAvailable | null;
  checkedMs: number | null;
  error: string | null;
  checking: boolean;
  installing: boolean;
  /** Only on the first read after an update installed: the version now running. */
  justUpdated: string | null;
}

export type ModelSlot = "speech" | "speechBackup" | "cleanup" | "ask" | "voice";

export interface ModelDiff {
  slot: ModelSlot;
  label: string;
  current: string;
  recommended: string;
}

/** prompt.rs: a background yes/no prompt shown in the main window once idle. */
export type AppPrompt =
  | { kind: "update"; version: string; current: string; notes: string | null }
  | { kind: "defaultModels"; diffs: ModelDiff[] };

export interface OverlayState {
  phase: "idle" | "listening" | "processing" | "done" | "error" | "answer" | "cancelled";
  mode: string;
  handsFree: boolean;
  message: string;
  text: string;
  app: string;
  ms: number;
  action: string;
}

export interface LiveTextEvent {
  stage: "clear" | "listening" | "transcribed" | "editing" | "done";
  mode: string;
  raw: string;
  text: string;
}

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  keyStatus: () => invoke<{ masked: string | null; fromEnv: boolean }>("key_status"),
  setApiKey: (key: string) => invoke<KeyInfo>("set_api_key", { key }),
  keyInfo: () => invoke<KeyInfo>("key_info"),
  listDevices: () => invoke<string[]>("list_devices"),
  listSttModels: () => invoke<ModelInfo[]>("list_stt_models"),
  /** Entries a search finds, newest first; `kind` narrows them ("" for all). */
  historyList: (query: string, limit = 50, offset = 0, kind: HistoryKind = "") => invoke<Entry[]>("history_list", { query, kind, limit, offset }),
  /** How many entries a search finds, by kind (History's filter chips). */
  historyCounts: (query: string) => invoke<HistoryCounts>("history_counts", { query }),
  /** Recent successful entries of one kind: assistant answers (`asks`) or dictations and edits. */
  historyRecent: (asks: boolean, limit: number) => invoke<Entry[]>("history_recent", { asks, limit }),
  /** Delete an entry. With `created`, only the entry made then (a delete that waited on Undo). */
  historyDelete: (id: number, created?: string) => invoke<void>("history_delete", { id, created }),
  /** A delete was shown with its Undo: Rust carries it out if the window or the app goes first. */
  deletePending: (kind: DeleteKind, id: number, created: string) => invoke<void>("delete_pending", { kind, id, created }),
  /** Undo: that delete is off. False when Rust no longer had it: it has been carried out. */
  deletePendingDrop: (kind: DeleteKind, id: number) => invoke<boolean>("delete_pending_drop", { kind, id }),
  historyClear: () => invoke<void>("history_clear"),
  historyRetry: (id: number) => invoke<Entry>("history_retry", { id }),
  stats: () => invoke<Stats>("get_stats"),
  copyText: (text: string) => invoke<boolean>("copy_text", { text }),
  captureHotkey: (begin: boolean) => invoke<void>("capture_hotkey", { begin }),
  setPaused: (paused: boolean) => invoke<void>("set_paused", { paused }),
  overlayAction: (action: string) => invoke<void>("overlay_action", { action }),
  overlayHide: () => invoke<void>("overlay_hide"),
  /** The pill's pointer areas in CSS px of the overlay window (pill.rs); null for none. */
  pillZones: (hot: Rect | null, aside: Rect | null, menu: Rect | null) => invoke<void>("pill_zones", { hot, aside, menu }),
  pillMenu: (open: boolean) => invoke<void>("pill_menu", { open }),
  pillPin: (pinned: boolean) => invoke<void>("pill_pin", { pinned }),
  /** Paste a recent dictation into the app you are in, or copy it. */
  pillPaste: (text: string, copy = false) => invoke<void>("pill_paste", { text, copy }),
  getPaused: () => invoke<boolean>("get_paused"),
  pillAction: (action: "dictate" | "ask" | "edit" | "finish" | "cancel" | "pasteLast" | "openVellum" | "openSettings" | "openPrivacy" | "openHistory") => invoke<void>("pill_action", { action }),
  takeIntro: () => invoke<boolean>("take_intro"),
  /** Reveals the main window after first paint (without taking focus when opened for a background prompt). */
  mainReady: () => invoke<void>("main_ready"),
  appInfo: () => invoke<AppInfo>("app_info"),
  updateStatus: () => invoke<UpdateStatus>("update_status"),
  updateCheck: () => invoke<UpdateStatus>("update_check"),
  /** Downloads the update and verifies its signature; resolves when it is ready to apply. */
  updateDownload: () => invoke<void>("update_download"),
  /** Starts the installer, which closes and reopens Vellum. Rejects with the reason if it can't. */
  updateApply: () => invoke<void>("update_apply"),
  activePrompt: () => invoke<AppPrompt | null>("active_prompt"),
  updatePromptDecline: (version: string) => invoke<void>("update_prompt_decline", { version }),
  updatePromptClose: () => invoke<void>("update_prompt_close"),
  modelsPromptReply: (accept: boolean) => invoke<Settings>("models_prompt_reply", { accept }),
  appIcon: (process: string) => invoke<string | null>("app_icon", { process }),
  builtinTerms: () => invoke<BuiltinGroup[]>("builtin_terms"),
  openDataDir: () => invoke<void>("open_data_dir"),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  elevenStatus: () => invoke<VoiceKeyStatus>("eleven_status"),
  setElevenKey: (key: string) => invoke<VoiceKeyStatus>("set_eleven_key", { key }),
  deepgramStatus: () => invoke<{ masked: string | null; fromEnv: boolean }>("deepgram_status"),
  setDeepgramKey: (key: string) => invoke<{ masked: string | null; fromEnv: boolean }>("set_deepgram_key", { key }),
  elevenVoices: () => invoke<VoiceInfo[]>("eleven_voices"),
  speechModels: () => invoke<SpeechModel[]>("speech_models"),
  /** Resolves when the sample has finished playing or was stopped. */
  voicePreview: (o: PreviewOptions = {}) => invoke<void>("voice_preview", { ...o }),
  stopSpeaking: () => invoke<void>("stop_speaking"),
  askText: (question: string) => invoke<string>("ask_text", { question }),
  memoryList: () => invoke<Fact[]>("memory_list"),
  memoryAdd: (text: string) => invoke<number | null>("memory_add", { text }),
  memoryUpdate: (id: number, text: string) => invoke<boolean>("memory_update", { id, text }),
  memoryKeep: (id: number) => invoke<boolean>("memory_keep", { id }),
  memoryUndo: (changeId: number) => invoke<boolean>("memory_undo", { changeId }),
  memoryDelete: (id: number) => invoke<boolean>("memory_delete", { id }),
  memoryClear: () => invoke<void>("memory_clear"),
  memoryLock: (id: number, locked: boolean) => invoke<boolean>("memory_lock", { id, locked }),
  remindersList: () => invoke<Reminder[]>("reminders_list"),
  reminderCancel: (id: number) => invoke<boolean>("reminder_cancel", { id }),
  reminderAdd: (text: string, due: string, repeat: string, kind: Reminder["kind"]) => invoke<Reminder>("reminder_add", { text, due, repeat, kind }),
  reminderPause: (id: number, paused: boolean) => invoke<boolean>("reminder_pause", { id, paused }),
  alarmPreview: (volume: number) => invoke<void>("alarm_preview", { volume }),
  alarmPreviewStop: () => invoke<void>("alarm_preview_stop"),
  notesList: (query: string) => invoke<NoteHit[]>("notes_list", { query }),
  noteGet: (id: number) => invoke<Note | null>("note_get", { id }),
  noteAdd: (title: string, body: string) => invoke<Note | null>("note_add", { title, body }),
  noteSave: (id: number, title: string, body: string) => invoke<Note | null>("note_save", { id, title, body }),
  notePin: (id: number, pinned: boolean) => invoke<boolean>("note_pin", { id, pinned }),
  /** Delete a note. With `created`, only the note made then (a delete that waited on Undo). */
  noteDelete: (id: number, created?: string) => invoke<boolean>("note_delete", { id, created }),
  connectorsStatus: () => invoke<ConnectorStatus[]>("connectors_status"),
  connectorSignIn: (id: string) => invoke<ConnectorStatus>("connector_sign_in", { id }),
  connectorSetToken: (id: string, token: string) => invoke<ConnectorStatus>("connector_set_token", { id, token }),
  connectorSignOut: (id: string) => invoke<void>("connector_sign_out", { id }),
  connectorReconnect: (id: string) => invoke<ConnectorStatus>("connector_reconnect", { id }),
  mailStatuses: () => invoke<MailStatus[]>("mail_statuses"),
  mailSavePassword: (id: string, password: string) => invoke<MailStatus>("mail_save_password", { id, password }),
  mailTest: (id: string) => invoke<MailStatus>("mail_test", { id }),
  mailSignOut: (id: string) => invoke<MailStatus>("mail_sign_out", { id }),
  codingProjects: () => invoke<string[]>("coding_projects"),
  /** The coding agents on this PC and where each can run (detected, cached for half a minute). */
  codingAgents: () => invoke<CodingAgent[]>("coding_agents_list"),
  calendarStatus: () => invoke<CalendarStatus>("calendar_status"),
  /** Resolves with the account's address once signed in. */
  calendarSignIn: (provider: CalendarProvider) => invoke<string>("calendar_sign_in", { provider }),
  calendarSignOut: (provider: CalendarProvider) => invoke<void>("calendar_sign_out", { provider }),
  calendarSetGoogleSecret: (secret: string) => invoke<void>("calendar_set_google_secret", { secret }),
  calendarCalendars: (provider: CalendarProvider) => invoke<CalendarInfo[]>("calendar_calendars", { provider }),
  calendarUpcoming: (days: number) => invoke<CalEvent[]>("calendar_upcoming", { days }),
  calendarDeleteEvent: (id: string) => invoke<void>("calendar_delete_event", { id }),
  calendarExportIcs: (event: CalEvent) => invoke<void>("calendar_export_ics", { event }),
};

export function on<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => cb(e.payload));
}

export const uid = () => Math.random().toString(36).slice(2, 10);
