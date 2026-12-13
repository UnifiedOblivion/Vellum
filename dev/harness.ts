// Dev-only harness: renders the main window in an ordinary browser with Tauri's IPC mocked, so
// pages can be looked at and captured without the app. Served by `npx vite` only; it is not a
// build input (vite.config.ts lists index, overlay and ink) and not in tsconfig's include.
//
//   /dev/harness.html#shortcuts         a page (any rail route)
//   /dev/harness.html?tour              the welcome tour (first run)
//   /dev/harness.html?calm#shortcuts    reduced motion
//   /dev/harness.html?overlay=command   the overlay pill listening in a mode (dictate, command, ask)
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";

const q = new URLSearchParams(location.search);

// ---- For the checks in dev/checks (window.__harness): every command the page sent, in order;
// answers that can be held back, to stage a slow search; and the deletes waiting on their Undo,
// kept the way src-tauri/src/pending.rs keeps them. ?undo=<ms> shortens the six seconds an Undo
// is offered, ?rows=<n> adds n older entries so History has pages to load, and ?only=<n> leaves
// History with its first n entries.
type Args = Record<string, unknown>;
const H = {
  calls: [] as { cmd: string; args: Args; at: number }[],
  /** Milliseconds to hold back an answer, by command; `delayFor` decides call by call. */
  delay: {} as Record<string, number>,
  delayFor: null as null | ((cmd: string, args: Args) => number | undefined),
  waiting: [] as { kind: string; id: number; created: string }[],
  /** Filled in further down, once the lists they read exist. */
  entries: (): { id: number; mode: string; status: string; text: string; createdAt: string }[] => [],
  notes: (): { id: number; title: string; created: string }[] => [],
  addEntries: (_rows: Args[]): void => {},
  addNote: (_title: string, _body: string): number => 0,
  swapNote: (_id: number, _title: string): void => {},
  /** What pending.rs does on a way out: every waiting delete is carried out, and (unless
   *  `tell` is false, to stage the moment before the page has heard) the page is told which. */
  wayOut: (_tell = true): void => {},
  /** Animation frames asked for since the page loaded (counted for ?ink= only): a page at rest
   *  asks for none. */
  frames: 0,
  /** The ink layer's cue arithmetic (src/lib/inkcue.ts), set for ?ink= only. */
  inkcue: null as null | typeof import("../src/lib/inkcue"),
  emit,
};
(window as unknown as { __harness: typeof H }).__harness = H;
const unwait = (kind: string, id: unknown) => (H.waiting = H.waiting.filter((w) => !(w.kind === kind && w.id === id)));
if (q.has("undo") || q.has("followup")) {
  const real = window.setTimeout.bind(window);
  const shortUndo = q.has("undo") ? Number(q.get("undo")) : null;
  const shortFollowup = q.has("followup") ? Number(q.get("followup")) : null;
  window.setTimeout = ((fn: TimerHandler, ms?: number, ...rest: unknown[]) => {
    if (shortUndo !== null && ms === 6000) return real(fn, shortUndo, ...rest);
    if (shortFollowup !== null && ms === 60000) return real(fn, shortFollowup, ...rest);
    return real(fn, ms, ...rest);
  }) as typeof window.setTimeout;
}

const hotkey = (...keys: string[]) => ({ keys });
const cleanup = {
  level: "standard",
  fillers: "hesitations",
  redundancy: "concise",
  selfCorrections: true,
  spokenFormatting: true,
  smartFormatting: true,
  tone: "natural",
  customInstructions: "",
  llmMinWords: 4,
};
const settings = {
  onboarded: !q.has("tour"),
  dictateHotkey: hotkey("Ctrl", "Win"),
  commandHotkey: hotkey("Ctrl", "Win", "Alt"),
  askHotkey: hotkey("Ctrl", "Win", "Shift"),
  pasteLastHotkey: hotkey("Alt", "Shift", "Z"),
  handsFreeHotkey: hotkey("Ctrl", "Win", "Space"),
  doubleTapHandsFree: true,
  // ?mic=<name>: a saved microphone; one not in list_devices reads as unplugged.
  inputDevice: q.get("mic"),
  micWarm: "afterUse",
  sounds: true,
  maxRecordingSecs: 600,
  sttModel: "openai/gpt-4o-mini-transcribe",
  sttFallbackModel: "openai/whisper-1",
  language: "auto",
  zeroDataRetention: false,
  cleanupModel: "openai/gpt-4.1-mini",
  askModel: "openai/gpt-4.1-mini",
  cleanup,
  appStyles: [],
  dictionary: [],
  builtinOff: [],
  snippets: [],
  askWebSearch: false,
  askResearch: true,
  insertMethod: "paste",
  restoreClipboard: true,
  trailingSpace: true,
  smartSpacing: true,
  launchAtLogin: true,
  overlayPosition: q.get("pos") === "top" || q.has("top") ? "topCenter" : "bottomCenter",
  pillStyle: (q.get("style") as "dock" | "compact" | "minimal") || "dock",
  answersPosition: (q.get("answersPos") as "withPill" | "leftEdge" | "rightEdge" | "hidden") || (q.get("pill") === "answers" ? "withPill" : "leftEdge"),
  edgeSliver: q.get("edgeSliver") !== "0",
  assistantPosition: (q.get("assistantPos") as "withPill" | "topCenter" | "bottomCenter") || "withPill",
  voiceVisual: (q.get("visual") as "aurora" | "bars" | "halftone") || "aurora",
  notchSurface: (q.get("surface") as "atmospheric" | "obsidian") || "atmospheric",
  livePreview: q.get("livePreview") !== "0",
  idlePill: "always",
  temperatureUnit: "fahrenheit",
  clockFormat: "12h",
  motion: q.has("calm") ? "reduced" : q.get("motion") === "system" ? "system" : "full",
  accentHue: q.has("hue") ? Number(q.get("hue")) : null,
  historyEnabled: q.get("history") !== "0",
  historyRetentionDays: 0,
  keepAudio: false,
  screenContextForAsk: true,
  screenContext: true,
  circleToPoint: true,
  assistantSpeak: true,
  assistantPlatform: "openrouter",
  assistantOrModel: "speechify/simba-3.5",
  assistantOrVoice: "beth",
  assistantVoice: "",
  assistantVoiceName: "River",
  assistantTtsModel: "",
  assistantSpeed: 1,
  assistantVolume: 0.5,
  assistantVolumeCurve: 2,
  assistantDuck: true,
  assistantMemory: true,
  assistantAutoMemory: true,
  assistantDictationMemory: false,
  alarmVolume: 0.8,
  connectors: [],
  mailAccounts: [],
  codingAgent: "claude",
  codingOpenIn: "terminal",
  calendar: { provider: "", calendarId: "", calendarName: "", eventMinutes: 60, alertMinutes: 10, googleClientId: "", microsoftClientId: "" },
  defaultModelsSeen: 2,
};

const LISTS = new Set(["list_devices", "list_stt_models", "history_list", "memory_list", "reminders_list", "notes_list", "connectors_status", "mail_statuses", "coding_projects", "builtin_terms", "eleven_voices", "speech_models", "calendar_upcoming"]);

// ?demo fills the window with a believable week of use (stats, history, a capped key), so pages
// can be judged with content in them; without it every list is empty.
const demo = q.has("demo");
const ago = (h: number) => new Date(Date.now() - h * 3600_000).toISOString();
const entry = (id: number, h: number, e: Partial<Record<string, unknown>>) => ({
  id,
  createdAt: ago(h),
  mode: "dictate",
  raw: "",
  text: "",
  app: "",
  process: "",
  style: "",
  durationMs: 6200,
  words: 0,
  sttModel: "nvidia/nemotron-3.5-transcribe",
  sttMs: 420,
  llmMs: 610,
  totalMs: 1240,
  status: "ok",
  error: "",
  audioPath: "C:/audio/x.wav",
  cost: 0.0021,
  ...e,
});
const history = [
  entry(9, 0.2, {
    app: "Slack",
    process: "slack.exe",
    style: "Chat",
    raw: "um so I think we should ship the build on Thursday, no wait, Friday, because uh the installer still needs signing",
    text: "I think we should ship the build on Friday, because the installer still needs signing.",
    words: 15,
  }),
  entry(8, 1.4, {
    app: "Visual Studio Code",
    process: "Code.exe",
    style: "Code & terminals",
    raw: "rename the function to parse config and you know make it return a result type instead of throwing",
    text: "Rename the function to parseConfig and make it return a Result type instead of throwing.",
    words: 16,
  }),
  entry(7, 3, { app: "Outlook", process: "OUTLOOK.EXE", status: "failed", error: "OpenRouter timed out after 20 seconds.", raw: "", text: "", words: 0, llmMs: 0 }),
  entry(6, 5, {
    mode: "ask",
    app: "Chrome",
    process: "chrome.exe",
    raw: "what's the weather in Lisbon tomorrow",
    text: "Tomorrow in Lisbon: sunny, 21° in the afternoon, a light breeze off the river.",
    words: 15,
  }),
  entry(12, 0.05, {
    mode: "ask",
    app: "Visual Studio Code",
    process: "Code.exe",
    raw: "how do I undo the last git commit but keep the changes",
    text: "Run git reset --soft HEAD~1. It moves the branch back one commit and leaves every change staged, so you can edit and commit again. If you already pushed, use git revert instead so you don't rewrite shared history.",
    words: 40,
  }),
  entry(11, 0.6, {
    mode: "ask",
    app: "Outlook",
    process: "OUTLOOK.EXE",
    raw: "what's on my calendar this afternoon",
    text: "Two things this afternoon: the design review at 2:00 and a call with Priya at 4:30.",
    words: 17,
  }),
  entry(10, 2.2, {
    mode: "ask",
    app: "Chrome",
    process: "chrome.exe",
    raw: "remind me to send the invoice at five",
    text: "Done. I'll remind you to send the invoice at 5:00 PM.",
    words: 12,
  }),
  entry(5, 26, {
    app: "Word",
    process: "WINWORD.EXE",
    style: "Email",
    raw: "dear Anna thank you for the the draft new paragraph I've added my notes on section two and three",
    text: "Dear Anna, thank you for the draft.\nI've added my notes on sections two and three.",
    words: 17,
    llmMs: 820,
    totalMs: 1630,
  }),
  entry(4, 29, {
    app: "Windows Terminal",
    process: "WindowsTerminal.exe",
    style: "Code & terminals",
    raw: "git commit dash m fix the overlay flicker",
    text: 'git commit -m "fix the overlay flicker"',
    words: 7,
    llmMs: 0,
    totalMs: 560,
  }),
  entry(3, 52, { app: "Notion", process: "Notion.exe", raw: "Call the printer company about the invoice.", text: "Call the printer company about the invoice.", words: 7, llmMs: 0, totalMs: 610 }),
];
const daily: [string, number][] = [];
for (let i = 0; i < 70; i++) {
  const d = new Date();
  d.setDate(d.getDate() - i);
  const key = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  const weekend = d.getDay() === 0 || d.getDay() === 6;
  daily.push([key, Math.round((weekend ? 120 : 640) * (0.55 + 0.45 * Math.sin(i / 6) ** 2) + (70 - i) * 6)]);
}
const stats = { totalWords: 48210, totalDictations: 1312, wordsToday: 820, wordsWeek: 4318, avgWpm: 148, minutesSaved: 194, streakDays: 6, medianLatencyMs: 610, totalCost: 2.86, daily };

// ---- ?demo for Settings, Styles and Notes: two app styles, the local calendar with a week of
// events, a microphone list, the model list, and a handful of notes (one pinned, one research).
if (demo) {
  Object.assign(settings, {
    appStyles: [
      {
        id: "s-code",
        name: "Code & terminals",
        processes: ["code.exe", "windowsterminal.exe", "cursor.exe"],
        enabled: true,
        cleanup: { ...cleanup, level: "light", fillers: "all", redundancy: "repeats", smartFormatting: false },
      },
      { id: "s-chat", name: "Chat", processes: ["slack.exe", "discord.exe", "teams.exe"], enabled: true, cleanup: { ...cleanup, tone: "casual" } },
      { id: "s-mail", name: "Email", processes: ["outlook.exe"], enabled: false, cleanup: { ...cleanup, level: "polished", tone: "professional" } },
    ],
    calendar: { ...settings.calendar, provider: "local" },
  });
}
const at = (days: number, h: number, m = 0) => {
  const d = new Date();
  d.setDate(d.getDate() + days);
  d.setHours(h, m, 0, 0);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}:00`;
};
const ev = (id: string, title: string, start: string, end: string, e: Record<string, unknown> = {}) => ({ id, title, start, end, allDay: false, location: "", notes: "", attendees: [], link: "", ...e });
const events = [
  ev("e1", "Design review with Priya", at(0, 14), at(0, 15), { location: "Studio B", attendees: ["priya@example.com", "sam@example.com"] }),
  ev("e2", "Dentist", at(0, 16, 30), at(0, 17, 15)),
  ev("e3", "Ship the installer build", at(1, 10), at(1, 11)),
  ev("e4", "Lunch with Maya", at(2, 13), at(2, 14), { location: "Café Lisboa" }),
  ev("e5", "Quarterly planning", at(4, 9, 30), at(4, 12), { attendees: ["a@x.com", "b@x.com", "c@x.com", "d@x.com"] }),
];
type DemoNote = { id: number; title: string; body: string; kind: string; created: string; updated: string; pinned: boolean; sources: string };
let nextNote = 20;
const notes: DemoNote[] = [
  {
    id: 4,
    title: "Packing for Lisbon",
    body: "- [x] Passport\n- [x] Charger and the travel adapter\n- [ ] Rain jacket\n- [ ] Two books for the flight\n- [ ] Print the hotel booking",
    kind: "note",
    created: ago(80),
    updated: ago(2),
    pinned: true,
    sources: "",
  },
  {
    id: 3,
    title: "Quiet mechanical keyboards",
    body:
      "## Short answer\nFor a quiet office, **linear switches with dampening** are the safest choice: they skip the click and the tactile bump that carries through a desk.\n\n## What to look for\n- Silent linears, like a silent red, with built-in dampers\n- A gasket-mounted case, which softens the bottom-out\n- O-rings only if you type heavily\n\nMost reviewers agree a foam-filled board with silent switches is barely louder than a laptop.",
    kind: "research",
    created: ago(30),
    updated: ago(30),
    pinned: false,
    sources: JSON.stringify([
      { title: "The quietest switches, measured", url: "https://www.rtings.com/keyboard/tests/typing-noise" },
      { title: "Gasket mounts explained", url: "https://www.keychron.com/blogs/archived/gasket-mount" },
    ]),
  },
  { id: 2, title: "Wi-Fi", body: "The Wi-Fi password is on the router, under the sticker.", kind: "note", created: ago(54), updated: ago(50), pinned: false, sources: "" },
  {
    id: 1,
    title: "Ideas for the onboarding",
    body: "Start with the practice pad, not the keyboard.\n\nLet people say one sentence with an \"um\" in it and watch it come out clean. That is the whole pitch in four seconds.",
    kind: "note",
    created: ago(140),
    updated: ago(120),
    pinned: false,
    sources: "",
  },
];
const flat = (b: string) =>
  b
    .split("\n")
    .map((l) => l.trim().replace(/^[#>\-*•\s]+/, "").replace(/^\[[ xX]\]\s*/, ""))
    .filter(Boolean)
    .join(" · ")
    .replace(/\*\*|`/g, "")
    .slice(0, 160);
const hit = (n: DemoNote) => ({ id: n.id, title: n.title, snippet: flat(n.body), kind: n.kind, created: n.created, updated: n.updated, pinned: n.pinned });
const sortedNotes = () => [...notes].sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updated.localeCompare(a.updated));
function demoPhase4(cmd: string, args: Record<string, unknown>): unknown {
  switch (cmd) {
    case "list_devices":
      return ["Microphone (Shure MV7)", "Headset (Jabra Evolve2 65)", "Microphone Array (Realtek)"];
    case "list_stt_models":
      return [
        { id: "cohere/transcribe-2", name: "Cohere: Transcribe 2", openWeights: true, pricePerMinute: 0.0015 },
        { id: "cohere/transcribe-2-nano", name: "Cohere: Transcribe 2 Nano", openWeights: true, pricePerMinute: 0.0005 },
        { id: "mistralai/voxtral-mini-transcribe-3-0", name: "Mistral: Voxtral Mini Transcribe 3", openWeights: false, pricePerMinute: 0.0035 },
        { id: "nvidia/nemotron-3.5-transcribe", name: "NVIDIA: Nemotron 3.5 Transcribe", openWeights: true, pricePerMinute: 0.001 },
        { id: "openai/gpt-4o-mini-transcribe", name: "OpenAI: GPT-4o mini Transcribe", openWeights: false, pricePerMinute: 0.003 },
        { id: "openai/whisper-1", name: "OpenAI: Whisper", openWeights: true, pricePerMinute: 0.006 },
      ];
    case "app_info":
      return { version: "0.1.0", processes: 5, workingSetMb: 142, privateMb: 96, dataDir: "C:/Users/you/AppData/Roaming/Vellum" };
    case "calendar_status": {
      const acct = { configured: true, builtIn: true, hasSecret: false, signedIn: false, email: "" };
      return { google: acct, microsoft: acct };
    }
    case "calendar_upcoming":
      return events;
    case "notes_list": {
      const q = String(args.query ?? "").toLowerCase();
      return sortedNotes()
        .filter((n) => !q || `${n.title} ${n.body}`.toLowerCase().includes(q))
        .map(hit);
    }
    case "note_get":
      return structuredClone(notes.find((n) => n.id === args.id) ?? null);
    case "note_add": {
      const n = { id: nextNote++, title: String(args.title), body: String(args.body), kind: "note", created: ago(0), updated: ago(0), pinned: false, sources: "" };
      notes.push(n);
      return structuredClone(n);
    }
    case "note_save": {
      const n = notes.find((x) => x.id === args.id);
      if (!n) return null;
      Object.assign(n, { title: String(args.title), body: String(args.body), updated: ago(0) });
      return structuredClone(n);
    }
    case "note_pin": {
      const n = notes.find((x) => x.id === args.id);
      if (n) n.pinned = !!args.pinned;
      return !!n;
    }
    case "note_delete": {
      // With `created`, only the note made then: a delete that waited on its Undo.
      unwait("note", args.id);
      const i = notes.findIndex((x) => x.id === args.id && (args.created == null || x.created === args.created));
      if (i >= 0) notes.splice(i, 1);
      return i >= 0;
    }
  }
  return undefined;
}
H.notes = () => notes.map((n) => ({ id: n.id, title: n.title, created: n.created }));
H.addNote = (title, body) => {
  const id = nextNote++;
  notes.push({ id, title, body, kind: "note", created: ago(1), updated: ago(1), pinned: false, sources: "" });
  return id;
};
// The assistant deletes a note and takes another, which lands on the same id (as a plain SQLite
// rowid would; recall.rs no longer lets it, and the delete's own stamp is the second check).
H.swapNote = (id, title) => {
  const i = notes.findIndex((n) => n.id === id);
  if (i >= 0) notes.splice(i, 1);
  notes.push({ id, title, body: "Made while the other note's Undo was still showing.", kind: "note", created: new Date().toISOString(), updated: new Date().toISOString(), pinned: false, sources: "" });
};

// ---- ?demo for the Assistant, Connectors and Dictionary pages: speech models and voices,
// memory, reminders, three connected services in three states, words, snippets and the
// built-in terms. Self-contained: phase5() answers its own commands, or undefined (it shares
// `at` with the block above).
const P5 = {
  models: [
    { id: "speechify/simba-3.5", name: "Simba 3.5", provider: "Speechify", voices: ["beth", "george", "henry", "cliff", "lisa", "emily"], speed: [0.5, 2], pricePerChar: 0.0000105, billsOutput: false, recommended: true, note: "Starts in about 0.4 s" },
    { id: "openai/gpt-4o-mini-tts", name: "GPT-4o mini TTS", provider: "OpenAI", voices: ["alloy", "ash", "coral", "sage", "verse"], speed: [0.25, 4], pricePerChar: 0.000012, billsOutput: true, recommended: true, note: "Starts in about 0.7 s" },
    { id: "microsoft/mai-voice-2.1-flash", name: "MAI Voice 2.1 Flash", provider: "Microsoft", voices: ["en-US-Harper:MAI-Voice-2.1-Flash", "en-GB-Oliver:MAI-Voice-2.1-Flash"], speed: null, pricePerChar: 0.000008, billsOutput: false, recommended: true, note: "Starts in about 0.3 s" },
    { id: "deepgram/aura-2", name: "Aura 2", provider: "Deepgram", voices: ["aura-2-thalia-en", "aura-2-orion-en"], speed: null, pricePerChar: 0.00003, billsOutput: false, recommended: false, note: null },
    { id: "hexgrad/kokoro-82m", name: "Kokoro 82M", provider: "Hexgrad", voices: ["af_heart", "am_adam", "bf_emma"], speed: [0.5, 2], pricePerChar: 0.0000006, billsOutput: false, recommended: false, note: "Starts in about 0.9 s" },
  ],
  facts: [
    { id: 1, text: "My manager is Maya Okafor; she prefers short bullet updates.", created: ago(240), locked: true, learned: false, kind: "person", source: "", uses: 4 },
    { id: 2, text: "I work on Vellum, a Windows dictation app, mostly in Rust and Svelte.", created: ago(120), locked: false, learned: true, kind: "work", source: "ask", uses: 2 },
    { id: 3, text: "Answers about the weather should use Celsius.", created: ago(30), locked: false, learned: true, kind: "preference", source: "ask", uses: 1 },
  ],
  reminders: [
    { id: 1, due: at(1, 7), text: "", timer: false, repeat: "weekdays", kind: "alarm", paused: false, missed: "", done: false },
    { id: 2, due: at(0, 17), text: "Call Maya about the launch email", timer: false, repeat: "", kind: "reminder", paused: false, missed: "", done: false },
    { id: 3, due: at(2, 9), text: "Check the nightly build", timer: false, repeat: "weekly:mon,wed,fri", kind: "reminder", paused: true, missed: "", done: false },
    { id: 4, due: at(-1, 15, 30), text: "Water the plants", timer: false, repeat: "", kind: "reminder", paused: false, missed: at(-1, 15, 30), done: true },
  ],
  connectors: [
    { id: "notion", name: "Notion", url: "https://mcp.notion.com/mcp", command: "", auth: "oauth", enabled: true, confirmWrites: true },
    { id: "github", name: "GitHub", url: "https://api.githubcopilot.com/mcp/", command: "", auth: "token", enabled: true, confirmWrites: true },
    { id: "linear", name: "Linear", url: "https://mcp.linear.app/mcp", command: "", auth: "oauth", enabled: true, confirmWrites: true },
  ],
  mailAccounts: [
    {
      id: "gmail",
      name: "Gmail",
      preset: "gmail",
      email: "maya@gmail.com",
      username: "",
      imapHost: "imap.gmail.com",
      imapPort: 993,
      imapSecurity: "tls",
      smtpHost: "smtp.gmail.com",
      smtpPort: 465,
      smtpSecurity: "tls",
      enabled: true,
    },
    {
      id: "proton",
      name: "Proton Mail",
      preset: "proton",
      email: "maya@proton.me",
      username: "",
      imapHost: "127.0.0.1",
      imapPort: 1143,
      imapSecurity: "starttls",
      smtpHost: "127.0.0.1",
      smtpPort: 1025,
      smtpSecurity: "starttls",
      enabled: true,
    },
  ],
  mailTools: [
    { name: "mail_list", title: "List & search mail", readOnly: true },
    { name: "mail_read", title: "Read message", readOnly: true },
    { name: "mail_send", title: "Send email", readOnly: false },
    { name: "mail_reply", title: "Reply to email", readOnly: false },
  ],
  mailPasswords: new Set<string>(["gmail", "proton"]),
  mailErrors: new Map<string, string>([
    ["proton", "Proton Mail Bridge isn't running. Open Proton Mail Bridge and make sure the ports match."],
  ]),
  status: [
    {
      id: "notion",
      state: "ready",
      message: "46 tools",
      tools: [
        ["search", "Search", true], ["fetch", "Fetch page", true], ["create-pages", "Create pages", false], ["update-page", "Update page", false],
        ["move-pages", "Move pages", false], ["duplicate-page", "Duplicate page", false], ["create-database", "Create database", false], ["query-database", "Query database", true],
        ["get-comments", "Get comments", true], ["create-comment", "Create comment", false], ["get-users", "List users", true],
      ].map(([name, title, readOnly]) => ({ name, title, readOnly })),
    },
    { id: "github", state: "signin", message: "", tools: [] },
    { id: "linear", state: "error", message: "Couldn't connect: the server answered 503", tools: [] },
  ],
  dictionary: [
    { id: "d1", term: "Kubernetes", soundsLike: ["cooper netties", "cuber nettis"] },
    { id: "d2", term: "Okafor", soundsLike: ["oh kafor"] },
    { id: "d3", term: "Tauri", soundsLike: ["tory", "towery"] },
    { id: "d4", term: "OpenRouter", soundsLike: [] },
  ],
  snippets: [
    { id: "s1", trigger: "my calendar link", expansion: "https://cal.com/maya/30min" },
    { id: "s2", trigger: "sign off", expansion: "Thanks,\nMaya" },
  ],
  builtin: [
    {
      name: "AI and models",
      terms: [
        { term: "xhigh", heard: ["x high", "xi high"] },
        { term: "ChatGPT", heard: ["chat gpt", "chat gbt"] },
        { term: "OpenRouter", heard: ["open router"] },
        { term: "Claude Code", heard: ["clawed code"] },
        { term: "ElevenLabs", heard: ["eleven labs"] },
        { term: "Midjourney", heard: [] },
      ],
    },
    {
      name: "Code and dev tools",
      terms: [
        { term: "GitHub", heard: ["git hub"] },
        { term: "TypeScript", heard: ["type script"] },
        { term: "Supabase", heard: ["supa base", "super base"] },
        { term: "kubectl", heard: ["cube control", "kube control"] },
        { term: "npm", heard: ["n p m"] },
        { term: "API", heard: ["a p i"] },
      ],
    },
    {
      name: "Apps and services",
      terms: [
        { term: "macOS", heard: ["mac os"] },
        { term: "YouTube", heard: ["you tube"] },
        { term: "WhatsApp", heard: ["whats app"] },
        { term: "iPhone", heard: [] },
      ],
    },
  ],
};
// The coding agents as detected on the owner's PC on 2026-11-27 (cargo test live_detection).
const route = (ok: boolean, via: string, hint = "", none = false) => ({ ok, via, hint, none });
const NO_APP = (name: string) => route(false, "", `${name} has no desktop app.`, true);
const T3_ONLY = (name: string) => route(false, "", `${name} runs only in T3 Code.`, true);
const CODING_AGENTS = [
  { id: "claude", name: "Claude Code", subtitle: "Anthropic", brand: "claude", terminal: route(true, "claude CLI"), app: route(true, "the Claude app"), t3code: route(true, "claude-opus-5-5 in T3 Code") },
  { id: "chatgpt", name: "ChatGPT", subtitle: "Codex", brand: "openai", terminal: route(true, "codex CLI"), app: route(true, "the ChatGPT app"), t3code: route(true, "gpt-6.2-sol in T3 Code") },
  {
    id: "gemini",
    name: "Gemini",
    subtitle: "Google",
    brand: "gemini",
    terminal: route(false, "", "Install the gemini CLI: npm i -g @google/gemini-cli"),
    app: route(false, "", "Install Google Antigravity from antigravity.google."),
    t3code: route(true, "gemini-4-neon in T3 Code"),
  },
  {
    id: "grok",
    name: "Grok",
    subtitle: "xAI",
    brand: "grok",
    terminal: route(false, "", "Install the grok CLI: irm https://x.ai/cli/install.ps1 | iex"),
    app: NO_APP("Grok"),
    t3code: route(true, "grok-4.6 through OpenCode in T3 Code"),
  },
  {
    id: "muse",
    name: "Muse Code",
    subtitle: "Meta",
    brand: "meta",
    terminal: route(false, "", "Install the muse CLI: irm https://dev.meta.ai/install.ps1 | iex"),
    app: NO_APP("Muse Code"),
    t3code: route(true, "muse-spark-1.3-contributor through OpenCode in T3 Code"),
  },
  { id: "opencode", name: "OpenCode", subtitle: "Open source", brand: "opencode", terminal: route(true, "opencode CLI"), app: NO_APP("OpenCode"), t3code: route(true, "openrouter/stealth/ox-alpha in T3 Code") },
  {
    id: "cursor",
    name: "Cursor",
    subtitle: "Anysphere",
    brand: "cursor",
    terminal: route(false, "", "Install the cursor-agent CLI: irm 'https://cursor.com/install?win32=true' | iex"),
    app: route(false, "", "Install Cursor from cursor.com."),
    t3code: route(false, "", "Turn on Cursor in T3 Code's settings."),
  },
  {
    id: "kiro",
    name: "Kiro",
    subtitle: "Amazon",
    brand: "kiro",
    terminal: route(false, "", "Install the Kiro CLI from kiro.dev/cli."),
    app: route(false, "", "Install Kiro from kiro.dev."),
    t3code: route(false, "", "Turn on Kiro in T3 Code's settings."),
  },
  { id: "fx", name: "fx", subtitle: "Vercel", brand: "fx", terminal: T3_ONLY("fx"), app: T3_ONLY("fx"), t3code: route(false, "", "Install fx from fx.sh and run fx login, then turn it on in T3 Code's settings.") },
  { id: "pi", name: "Pi", subtitle: "Earendil", brand: "pi", terminal: T3_ONLY("Pi"), app: T3_ONLY("Pi"), t3code: route(false, "", "Install Pi from pi.dev and run pi, then /login; then turn it on in T3 Code's settings.") },
];
function mailStatusFor(a: { id: string; preset: string; email: string; imapHost: string; smtpHost: string; enabled: boolean }) {
  const hasPassword = P5.mailPasswords.has(a.id);
  if (!a.enabled) return { id: a.id, state: "off", message: "", hasPassword, tools: [] };
  if (!a.email.trim() || !a.imapHost.trim() || !a.smtpHost.trim()) return { id: a.id, state: "signin", message: "Finish setup to connect", hasPassword, tools: [] };
  if (!hasPassword) {
    const msg = a.preset === "gmail" ? "Add an app password to connect" : a.preset === "proton" ? "Add your Bridge password to connect" : "Add a password to connect";
    return { id: a.id, state: "signin", message: msg, hasPassword: false, tools: [] };
  }
  const err = P5.mailErrors.get(a.id);
  if (err) return { id: a.id, state: "error", message: err, hasPassword: true, tools: [] };
  return { id: a.id, state: "ready", message: "4 tools", hasPassword: true, tools: P5.mailTools };
}
function allMailStatuses() {
  return (settings.mailAccounts as { id: string; preset: string; email: string; imapHost: string; smtpHost: string; enabled: boolean }[]).map(mailStatusFor);
}
const memFacts = demo ? structuredClone(P5.facts) : [];
let nextFactId = 100;
const memUndoLog = new Map<number, { op: "added" | "updated" | "forgot"; id: number; prev?: (typeof P5.facts)[number] }>();
function memoryCmd(cmd: string, args: Args): unknown {
  if (cmd === "memory_list") return structuredClone(memFacts);
  if (cmd === "memory_add") {
    const text = String(args.text ?? "").trim();
    if (!text) return null;
    const f = { id: ++nextFactId, text, created: new Date().toISOString(), locked: false, learned: false, kind: "", source: "", uses: 0 };
    memFacts.push(f);
    return structuredClone(f);
  }
  if (cmd === "memory_update") {
    const f = memFacts.find((x) => x.id === Number(args.id));
    if (f) {
      f.text = String(args.text ?? f.text).trim();
      f.learned = false;
    }
    return null;
  }
  if (cmd === "memory_lock") {
    const f = memFacts.find((x) => x.id === Number(args.id));
    if (f) f.locked = !!args.locked;
    return null;
  }
  if (cmd === "memory_keep") {
    const f = memFacts.find((x) => x.id === Number(args.id));
    if (f) f.learned = false;
    return null;
  }
  if (cmd === "memory_delete") {
    const idx = memFacts.findIndex((x) => x.id === Number(args.id));
    if (idx >= 0) memFacts.splice(idx, 1);
    return null;
  }
  if (cmd === "memory_clear") {
    memFacts.length = 0;
    return null;
  }
  if (cmd === "memory_undo") {
    const cid = Number(args.changeId ?? args.change_id ?? 0);
    const entry = memUndoLog.get(cid);
    if (!entry) return false;
    memUndoLog.delete(cid);
    if (entry.op === "added") {
      const idx = memFacts.findIndex((x) => x.id === entry.id);
      if (idx >= 0) memFacts.splice(idx, 1);
    } else if (entry.prev) {
      const idx = memFacts.findIndex((x) => x.id === entry.id);
      if (idx >= 0) memFacts[idx] = entry.prev;
      else memFacts.push(entry.prev);
    }
    return true;
  }
  return undefined;
}
function phase5(cmd: string, args: Args): unknown {
  const mem = memoryCmd(cmd, args);
  if (mem !== undefined) return mem;
  if (cmd === "speech_models") return P5.models;
  if (cmd === "reminders_list") return P5.reminders;
  if (cmd === "connectors_status") return P5.status;
  if (cmd === "builtin_terms") return P5.builtin;
  if (cmd === "eleven_status") return { masked: null, fromEnv: false, account: null, error: null };
  return undefined;
}
if (demo) Object.assign(settings, { dictionary: P5.dictionary, snippets: P5.snippets, connectors: P5.connectors, mailAccounts: structuredClone(P5.mailAccounts) });

// ---- ?demo&activity=rich|sparse|empty: Home's Activity card in three data states. rich (the
// default) is the demo's ten weeks plus when-you-dictate hours and top apps; sparse is the
// owner's fortnight (nothing until six days ago, then a jump) with long transcripts in Recent;
// empty is a first run. In the console, __dictate(120) lands 120 words today the way a finished
// dictation does: the stats change, then the overlay's "done" event makes Home refresh.
// Self-contained: activityMock() answers get_stats and history_list, or undefined.
const ACT = demo ? (q.get("activity") ?? "rich") : "";
const dayKey = (back: number) => {
  const d = new Date();
  d.setDate(d.getDate() - back);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};
const actStats = (() => {
  if (ACT === "sparse") {
    const days = [210, 460, 380, 720, 940, 520]; // six days ago … today
    const daily = days.map((w, i): [string, number] => [dayKey(days.length - 1 - i), w]);
    const total = days.reduce((a, b) => a + b, 0);
    const hours = Array.from({ length: 24 }, (_, h) => (h >= 9 && h <= 11 ? [520, 760, 410][h - 9] : h >= 14 && h <= 16 ? [180, 260, 120][h - 14] : h === 21 ? 380 : 0));
    hours[13] = total - hours.reduce((a, b) => a + b, 0); // the rest just after lunch
    const apps = [
      { app: "Claude", process: "claude.exe", words: 1310 },
      { app: "Visual Studio Code", process: "Code.exe", words: 720 },
      { app: "Slack", process: "slack.exe", words: 400 },
    ];
    const fortnight = daily.map(([key, words], i): [string, number, number, number] => [key, words, Math.round((words / 142) * 60_000), 700 - i * 12]);
    const now = new Date().getHours();
    const dayHours = daily.flatMap(([key, words], i): [string, number, number][] => [
      [key, i === days.length - 1 ? Math.min(now, 10) : 10, Math.round(words * 0.6)],
      [key, i === days.length - 1 ? Math.min(now, 14) : 14 + (i % 3), Math.round(words * 0.4)],
    ]);
    return { totalWords: total, totalDictations: 41, wordsToday: 520, wordsWeek: total, avgWpm: 142, minutesSaved: 52, streakDays: 6, medianLatencyMs: 640, totalCost: 0.31, daily, hours, apps, fortnight, dayHours };
  }
  if (ACT === "empty") return { totalWords: 0, totalDictations: 0, wordsToday: 0, wordsWeek: 0, avgWpm: 0, minutesSaved: 0, streakDays: 0, medianLatencyMs: 0, totalCost: 0, daily: [], hours: Array(24).fill(0), apps: [], fortnight: [], dayHours: [] };
  // rich: a working day's shape, mornings strongest, a dip at lunch, an evening tail
  const shape = [0, 0, 0, 0, 0, 0, 2, 8, 30, 64, 72, 58, 26, 34, 52, 48, 40, 30, 14, 10, 16, 20, 8, 2];
  const sum = shape.reduce((a, b) => a + b, 0);
  const hours = shape.map((v) => Math.round((v / sum) * 41_400));
  const apps = [
    { app: "Slack", process: "slack.exe", words: 6120 },
    { app: "Visual Studio Code", process: "Code.exe", words: 4870 },
    { app: "Word", process: "WINWORD.EXE", words: 2210 },
  ];
  // The same working day, laid over the last twelve weeks: [day, local hour, words]. Each day's
  // words fall into its hours by the shape above, with the weekends shifted late and thin.
  const dayHours: [string, number, number][] = [];
  for (const [key, words] of daily) {
    const d = new Date(`${key}T12:00:00`);
    if ((Date.now() - +d) / 86_400_000 > 84) continue;
    const weekend = d.getDay() === 0 || d.getDay() === 6;
    shape.forEach((v, h) => {
      const share = weekend ? shape[(h + 21) % 24] : v;
      const n = Math.round((share / sum) * words * (0.6 + 0.8 * Math.abs(Math.sin(d.getDate() * 1.7 + h * 0.9))));
      if (n > 0) dayHours.push([key, h, n]);
    });
  }
  // The last fortnight, a row a day: words, time spoken (a pace that drifts round 148 a minute)
  // and the mean wait, which improves over the two weeks.
  const fortnight = daily
    .slice(0, 14)
    .reverse()
    .map(([key, words], i): [string, number, number, number] => [key, words, Math.round((words / (138 + 14 * Math.sin(i * 1.3))) * 60_000), Math.round(760 - i * 11 + 40 * Math.cos(i * 2.1))]);
  return { ...stats, daily: daily.map(([k, w]): [string, number] => [k, w]), hours, apps, dayHours, fortnight };
})();
const longEntries = [
  entry(26, 0.3, {
    app: "Claude",
    process: "claude.exe",
    raw: "okay so um the activity card on home has this huge empty area under the chart and I think it needs to like fill the space properly, maybe a taller chart with an axis, and uh something that shows when in the day I actually dictate, because right now it's just one small curve sitting at the top of a big box and the rest of the card is blank",
    text: "The activity card on Home has a huge empty area under the chart, and it needs to fill the space properly: maybe a taller chart with an axis, and something that shows when in the day I actually dictate. Right now it's one small curve at the top of a big box, and the rest of the card is blank.",
    words: 58,
  }),
  entry(25, 2.2, {
    app: "Visual Studio Code",
    process: "Code.exe",
    style: "Code & terminals",
    raw: "write a function that takes the daily totals and um returns the seven day rolling average but make sure it handles the days with no dictation as zero rather than skipping them, and add a test for a fortnight where only the last six days have any words in them",
    text: "Write a function that takes the daily totals and returns the seven-day rolling average, treating days with no dictation as zero rather than skipping them. Add a test for a fortnight where only the last six days have any words.",
    words: 41,
  }),
  entry(24, 5.5, {
    app: "Slack",
    process: "slack.exe",
    style: "Chat",
    raw: "hey so I tried the new build this morning and the dictation is honestly way faster, like it lands before I've even taken my hands off the keys, the only thing is the um the home page still looks a bit unfinished at the bottom so I'll send some screenshots later today",
    text: "Hey, I tried the new build this morning and dictation is honestly way faster; it lands before I've even taken my hands off the keys. The only thing is the Home page still looks a bit unfinished at the bottom, so I'll send some screenshots later today.",
    words: 48,
  }),
  entry(23, 22, { app: "Word", process: "WINWORD.EXE", style: "Email", raw: "dear Sam thanks for the notes", text: "Dear Sam, thanks for the notes.", words: 6 }),
  entry(22, 27, { app: "Claude", process: "claude.exe", raw: "summarise this thread in three bullet points", text: "Summarise this thread in three bullet points.", words: 7 }),
];
const actHistory = ACT === "sparse" ? longEntries : ACT === "empty" ? [] : null;
// The history store's three answers, over whichever list the page is showing: a search, one kind
// of entry, and the counts behind the filter chips. Newest first, as the store returns them.
type Row = (typeof history)[number];
// ?order=id lists by id, as the real store does. Here ids and times disagree, which is what a
// clock set back between dictations leaves behind: a day comes up twice with others in between.
const byId = q.get("order") === "id";
const found = (list: Row[], query: unknown) => {
  const text = String(query ?? "").toLowerCase();
  return list.filter((e) => !text || `${e.text} ${e.raw} ${e.app}`.toLowerCase().includes(text)).sort((a, b) => (byId ? b.id - a.id : +new Date(b.createdAt) - +new Date(a.createdAt)));
};
const ofKind = (list: Row[], kind: unknown) => (!kind ? list : list.filter((e) => (kind === "failed" ? e.status !== "ok" : e.mode === kind)));
function historyMock(list: Row[], cmd: string, args: Record<string, unknown>): unknown {
  if (cmd === "history_list") {
    const at = Number(args.offset ?? 0);
    return ofKind(found(list, args.query), args.kind).slice(at, at + Number(args.limit ?? 50));
  }
  if (cmd === "history_counts") {
    // Entries whose delete is waiting on its Undo are left out, as lib.rs leaves them out.
    const out = new Set(H.waiting.filter((w) => w.kind === "history").map((w) => w.id));
    const all = found(list, args.query).filter((e) => !out.has(e.id));
    const n = (kind: string) => ofKind(all, kind).length;
    return { all: all.length, dictate: n("dictate"), command: n("command"), ask: n("ask"), failed: n("failed") };
  }
  if (cmd === "history_delete") {
    // With `created`, only the entry made then: a delete that waited on its Undo.
    unwait("history", args.id);
    const i = list.findIndex((e) => e.id === args.id && (args.created == null || e.createdAt === args.created));
    if (i >= 0) list.splice(i, 1);
    return null;
  }
  if (cmd === "history_clear") {
    H.waiting = H.waiting.filter((w) => w.kind !== "history");
    list.length = 0;
    return null;
  }
  if (cmd === "history_retry") {
    const e = list.find((x) => x.id === args.id);
    if (!e) throw new Error("That entry is no longer in your history.");
    Object.assign(e, { status: "ok", error: "", raw: "send the the notes to Anna before lunch", text: "Send the notes to Anna before lunch.", words: 7, llmMs: 580, totalMs: 1190 });
    return structuredClone(e);
  }
  return undefined;
}
function activityMock(cmd: string, args: Record<string, unknown>): unknown {
  if (!ACT) return undefined;
  if (cmd === "get_stats") return structuredClone(actStats);
  if (actHistory) return historyMock(actHistory, cmd, args);
  return undefined;
}
(window as unknown as { __dictate: (n?: number) => Promise<void> }).__dictate = async (n = 120) => {
  const s = actStats as typeof actStats & { daily: [string, number][]; hours: number[]; apps: { app: string; process: string; words: number }[] };
  const k = dayKey(0);
  const row = s.daily.find((d) => d[0] === k);
  if (row) row[1] += n;
  else s.daily.push([k, n]);
  s.wordsToday += n;
  s.wordsWeek += n;
  s.totalWords += n;
  s.totalDictations += 1;
  s.streakDays = Math.max(1, s.streakDays);
  s.hours[new Date().getHours()] += n;
  if (s.apps[0]) s.apps[0].words += n;
  else s.apps.push({ app: "Notepad", process: "notepad.exe", words: n });
  // The dictation itself, newest in the list, so Home's box can show what cleanup did to it.
  (actHistory ?? shelf).unshift(
    entry(Date.now() % 1_000_000, 0, {
      app: "Vellum",
      process: "vellum.exe",
      raw: "um so this is a test of the the dictation box, I mean the scratch pad",
      text: "This is a test of the scratch pad.",
      words: 8,
    }),
  );
  await emit("vellum://overlay", { phase: "done", mode: "dictate", handsFree: false, message: "", text: "", app: "", ms: 640, action: "" });
};

const extraAnswers = [
  entry(20, 0.02, {
    mode: "ask",
    app: "Visual Studio Code",
    process: "Code.exe",
    raw: "explain the difference between git rebase and git merge when syncing a long-lived feature branch",
    text: "Both bring commits from main into your feature branch, but they produce different histories.\n\n1. git merge creates a merge commit tying both histories together. It never rewrites existing commit hashes, so it is safe on branches shared with teammates.\n\n2. git rebase replays your branch's commits on top of the latest main, producing a linear history with cleaner git bisect and git log output. Because it creates new commit hashes, avoid rebasing commits you have already pushed to a shared branch unless everyone agrees on --force-with-lease.\n\nRule of thumb: rebase private feature branches locally before opening a PR; merge when integrating shared branches.",
    words: 109,
  }),
  entry(19, 0.35, {
    mode: "ask",
    app: "Windows Terminal",
    process: "WindowsTerminal.exe",
    raw: "which PowerShell command finds the process listening on port 5199",
    text: "Run Get-NetTCPConnection -LocalPort 5199 | Select-Object OwningProcess, then pass that PID to Get-Process -Id <pid>.",
    words: 17,
  }),
  entry(18, 1.1, {
    mode: "ask",
    app: "Slack",
    process: "slack.exe",
    raw: "what time is 3 PM Eastern in Lisbon right now",
    text: "3:00 PM Eastern is 8:00 PM in Lisbon (WET, five hours ahead).",
    words: 12,
  }),
  entry(17, 3.8, {
    mode: "ask",
    app: "Notion",
    process: "Notion.exe",
    raw: "give me a crisp one-line summary of what WAL mode in SQLite does",
    text: "Write-Ahead Logging appends changes to a separate -wal file so readers never block writers and writers never block readers.",
    words: 20,
  }),
  entry(16, 18, {
    mode: "ask",
    app: "Chrome",
    process: "chrome.exe",
    raw: "how much protein is in two large eggs",
    text: "Two large eggs have about 12 to 13 grams of protein, split roughly 7 grams in the whites and 5 to 6 grams in the yolks.",
    words: 26,
  }),
];
(window as unknown as { __newAnswer: (question: string, text: string, app?: string) => Promise<void> }).__newAnswer = async (question, text, app = "Visual Studio Code") => {
  const nextId = Math.max(20, ...history.map((e) => e.id), ...extraAnswers.map((e) => e.id)) + 1;
  history.unshift(
    entry(nextId, 0, {
      mode: "ask",
      app,
      process: "Code.exe",
      raw: question,
      text,
      words: text.trim().split(/\s+/).filter(Boolean).length,
    }),
  );
  await emit("vellum://answers", null);
};

// The History page's list under ?demo: the week above, the long dictations, an edit by voice, and
// older days, so the list scrolls, every filter has entries, and the long text wraps. (The pill's
// Recent and Answers lists keep reading `history`.)
const shelf: Row[] = [
  ...history,
  ...longEntries,
  entry(31, 7.5, {
    mode: "command",
    app: "Word",
    process: "WINWORD.EXE",
    raw: "make this paragraph shorter and friendlier",
    text: "Thanks for the quick turnaround. The draft reads well, and I only have two small notes.",
    words: 16,
    llmMs: 940,
    totalMs: 1480,
  }),
  entry(30, 31, {
    mode: "command",
    app: "Outlook",
    process: "OUTLOOK.EXE",
    raw: "turn this into a bulleted list",
    text: "- Sign the installer\n- Upload the build\n- Post the release notes",
    words: 11,
    llmMs: 700,
    totalMs: 1190,
  }),
  entry(29, 54, {
    app: "Slack",
    process: "slack.exe",
    style: "Chat",
    raw: "so basically the the release is on track, I mean we have two bugs left and uh both are small",
    text: "The release is on track. We have two bugs left, and both are small.",
    words: 14,
  }),
  entry(28, 76, {
    app: "Notion",
    process: "Notion.exe",
    raw: "meeting notes colon the budget is approved for the second quarter and um hiring starts in April",
    text: "Meeting notes: the budget is approved for the second quarter, and hiring starts in April.",
    words: 15,
  }),
  entry(27, 99, { app: "Chrome", process: "chrome.exe", raw: "best ramen near the station", text: "Best ramen near the station", words: 5, llmMs: 0, totalMs: 540 }),
];
// ?only=<n>: History with its first n entries. ?rows=<n>: n older entries after the week, two in
// three of them dictations, so the list and each filter have more than one page.
if (q.has("only")) shelf.splice(Number(q.get("only")));
for (let i = 0; i < Number(q.get("rows") ?? 0); i++) {
  const mode = i % 3 === 2 ? (i % 2 ? "ask" : "command") : "dictate";
  const text = `Older ${mode === "dictate" ? "dictation" : mode === "ask" ? "answer" : "edit"} number ${i + 1}, kept to fill the list.`;
  shelf.push(entry(1000 + i, 120 + i * 3, { mode, app: "Notion", process: "Notion.exe", raw: text, text, words: 9, llmMs: 0, totalMs: 520 }));
}
const listed = () => actHistory ?? shelf;
H.entries = () => found(listed(), "").map((e) => ({ id: e.id, mode: e.mode, status: e.status, text: e.text, createdAt: e.createdAt }));
H.addEntries = (rows) => void listed().push(...rows.map((r, i) => entry(5000 + listed().length + i, 0, r)));
H.wayOut = (tell = true) => {
  const taken = H.waiting;
  H.waiting = [];
  for (const w of taken) {
    if (w.kind === "history") {
      const i = listed().findIndex((e) => e.id === w.id && e.createdAt === w.created);
      if (i >= 0) listed().splice(i, 1);
    } else {
      const i = notes.findIndex((n) => n.id === w.id && n.created === w.created);
      if (i >= 0) notes.splice(i, 1);
    }
  }
  if (tell && taken.length) void emit("vellum://deletes-done", taken);
};

let harnessPaused = q.has("paused");

mockWindows("main");
mockIPC(
  (cmd, args) => {
    const a = (args ?? {}) as Args;
    H.calls.push({ cmd, args: a, at: performance.now() });
    if (H.calls.length > 4000) H.calls.splice(0, 1000);
    const out = answer(cmd, a);
    const ms = H.delayFor?.(cmd, a) ?? H.delay[cmd] ?? 0;
    return ms > 0 ? new Promise((done) => setTimeout(() => done(out), ms)) : out;
  },
  { shouldMockEvents: true },
);
function answer(cmd: string, args: Args): unknown {
  {
    if (cmd === "delete_pending") {
      unwait(String(args.kind), args.id);
      H.waiting.push({ kind: String(args.kind), id: Number(args.id), created: String(args.created) });
      return null;
    }
    if (cmd === "delete_pending_drop") {
      // True when it was waiting; false when a way out has carried it out already.
      const had = H.waiting.some((w) => w.kind === args.kind && w.id === args.id);
      unwait(String(args.kind), args.id);
      return had;
    }
    const act = activityMock(cmd, (args ?? {}) as Record<string, unknown>);
    if (act !== undefined) return act;
    const p5 = demo ? phase5(cmd, args) : memoryCmd(cmd, args);
    if (p5 !== undefined) return p5;
    if (cmd === "get_settings") return structuredClone(settings);
    if (cmd === "save_settings") {
      if (args.settings && typeof args.settings === "object") {
        Object.assign(settings, structuredClone(args.settings));
        const live = new Set((settings.mailAccounts as { id: string }[]).map((a) => a.id));
        for (const id of [...P5.mailPasswords]) if (!live.has(id)) P5.mailPasswords.delete(id);
        for (const id of [...P5.mailErrors.keys()]) if (!live.has(id)) P5.mailErrors.delete(id);
        void emit("vellum://mail", allMailStatuses());
      }
      return null;
    }
    if (cmd === "mail_statuses") return allMailStatuses();
    if (cmd === "mail_save_password") {
      const id = String(args.id ?? "");
      const pw = String(args.password ?? "").trim();
      if (pw) P5.mailPasswords.add(id);
      else P5.mailPasswords.delete(id);
      P5.mailErrors.delete(id);
      const list = allMailStatuses();
      void emit("vellum://mail", list);
      return list.find((x) => x.id === id) ?? { id, state: "signin", message: "", hasPassword: false, tools: [] };
    }
    if (cmd === "mail_test") {
      const id = String(args.id ?? "");
      const acct = (settings.mailAccounts as { id: string; preset: string; email: string; imapHost: string; smtpHost: string; enabled: boolean }[]).find((a) => a.id === id);
      if (!acct) throw new Error("Mail account not found");
      if (acct.preset === "proton" && !P5.mailPasswords.has(id)) {
        // missing password stays signin
      } else if (P5.mailPasswords.has(id)) {
        P5.mailErrors.delete(id);
      }
      const list = allMailStatuses();
      void emit("vellum://mail", list);
      return list.find((x) => x.id === id);
    }
    if (cmd === "mail_sign_out") {
      const id = String(args.id ?? "");
      P5.mailPasswords.delete(id);
      P5.mailErrors.delete(id);
      const list = allMailStatuses();
      void emit("vellum://mail", list);
      return list.find((x) => x.id === id);
    }
    // Detection is about this PC, not about a week of use, so it answers with or without ?demo.
    if (cmd === "coding_agents_list") return CODING_AGENTS;
    if (cmd === "key_status") return { masked: "sk-or-v1-…a9f2", fromEnv: false };
    if (cmd === "key_info")
      return demo
        ? { label: "harness", usage: 0.36, limit: 10, limitRemaining: 9.64, limitReset: null, usageDaily: 0.1, usageMonthly: 1.4, budgetLimit: null, budgetRemaining: null, accountCredits: 20, accountUsage: 7.5, accountRemaining: 12.5 }
        : { label: "harness", usage: 3.2, limit: null, limitRemaining: null, limitReset: null, usageDaily: 0.1, usageMonthly: 1.4, budgetLimit: null, budgetRemaining: null, accountCredits: null, accountUsage: null, accountRemaining: null };
    if (cmd === "take_intro") return false;
    if (cmd === "main_ready") return null;
    if (cmd === "active_prompt") return null;
    if (cmd === "update_prompt_decline" || cmd === "update_prompt_close") {
      void emit("vellum://prompt", null);
      return null;
    }
    if (cmd === "models_prompt_reply") {
      if (args.accept) {
        Object.assign(settings, {
          sttModel: "cohere/transcribe-2",
          sttFallbackModel: "mistralai/voxtral-mini-transcribe-3-0",
          cleanupModel: "z-ai/glm-5.3-flash",
          askModel: "deepseek/deepseek-v4.1-flash",
          assistantOrModel: "speechify/simba-3.5",
        });
      }
      settings.defaultModelsSeen = 2;
      void emit("vellum://prompt", null);
      return structuredClone(settings);
    }
    const p4 = demo ? demoPhase4(cmd, (args ?? {}) as Record<string, unknown>) : undefined;
    if (p4 !== undefined) return p4;
    if (cmd === "get_stats") return demo ? stats : null;
    if (demo) {
      const h = historyMock(shelf, cmd, (args ?? {}) as Record<string, unknown>);
      if (h !== undefined) return h;
    }
    if (cmd === "history_counts") return { all: 0, dictate: 0, command: 0, ask: 0, failed: 0 };
    // The pill's Recent and Answers lists: the sample history in any mode, so the overlay
    // previews have content (?answers=0 shows the empty Answers state, ?history=0 shows History
    // turned off, ?many=1 adds extra answers including a long multi-paragraph one).
    if (cmd === "history_recent") {
      const { asks = false, limit = 4 } = (args ?? {}) as { asks?: boolean; limit?: number };
      if (asks && (q.get("answers") === "0" || (q.get("history") === "0" && q.get("answers") !== "keep"))) return [];
      const base = asks && q.has("many") ? [...extraAnswers, ...history] : history;
      return base
        .filter((e) => e.status === "ok" && e.text && (e.mode === "ask") === asks)
        .sort((a, b) => b.id - a.id)
        .slice(0, limit);
    }
    if (cmd === "get_paused") return harnessPaused;
    if (cmd === "set_paused") {
      harnessPaused = !!(args as { paused?: boolean } | undefined)?.paused;
      void emit("vellum://paused", harnessPaused);
      return null;
    }
    if (cmd === "pill_menu") {
      const { open = false } = (args ?? {}) as { open?: boolean };
      void emit("vellum://pill-menu", open);
      return null;
    }
    if (cmd === "pill_pin") return null;
    if (cmd === "deepgram_status") return { masked: null, fromEnv: false };
    if (cmd === "set_deepgram_key") return { masked: null, fromEnv: false };
    if (cmd === "pill_paste") {
      const { copy = false } = (args ?? {}) as { copy?: boolean };
      if (!copy) void emit("vellum://pill-menu", false);
      return null;
    }
    if (cmd === "pill_action") {
      void emit("vellum://pill-menu", false);
      return null;
    }
    if (LISTS.has(cmd)) return [];
    return null;
  }
}

// ?ink=click|double|right|hover|type|key|scroll|window|confirm: the screen cue app control draws
// for one step, over a stand-in desktop (light on the left, dark on the right). &x, &y, &w and
// &h place the control, &label, &keys and &dir set its words, and ?calm is reduced motion.
// ?ink=run walks a whole run: the window, a click, typing, keys, a held step, then Done.
// ?ink=idle draws nothing. Later cues can be sent with __harness.emit("vellum://ink", …).
const inkMode = q.get("ink");
// ?overlay=dictate|command|ask (listening), plus &phase=processing|done|cancelled|error, or
// ?overlay=answer for the assistant's card mid-answer.
const overlayMode = q.get("overlay");
if (inkMode) {
  const desk = document.createElement("div");
  const bg = q.get("bg");
  const fill = bg === "dark" ? "#0d0d10" : bg === "light" ? "#f7f7f8" : "linear-gradient(90deg,#f7f7f8 0 50%,#101012 50%)";
  desk.style.cssText = `position:fixed;inset:0;z-index:-1;background:${fill}`;
  const canvas = document.createElement("canvas");
  canvas.id = "ink";
  canvas.style.cssText = "display:block;width:100vw;height:100vh";
  document.body.style.cssText = "margin:0;height:100vh;overflow:hidden;background:transparent";
  document.body.replaceChildren(desk, canvas);
  const nextFrame = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (cb) => {
    H.frames += 1;
    return nextFrame(cb);
  };
  H.inkcue = await import("../src/lib/inkcue");
  await import("../src/ink");
  const num = (k: string, d: number) => (q.has(k) ? Number(q.get(k)) : d);
  // The ink layer works in physical pixels: the stand-in "display" is this window.
  const dpr = window.devicePixelRatio || 1;
  const px = (v: number) => Math.round(v * dpr);
  const win: [number, number, number, number] = [px(60), px(50), px(innerWidth - 120), px(innerHeight - 100)];
  const cue = (act: string, r: [number, number, number, number], label: string, step: number, extra: Record<string, unknown> = {}) =>
    emit("vellum://ink", { kind: "focus", act, x: px(r[0]), y: px(r[1]), w: px(r[2]), h: px(r[3]), label, step, hold: false, win, ...extra });
  const pause = (ms: number) => new Promise((done) => setTimeout(done, ms));
  setTimeout(async () => {
    if (inkMode === "idle") return;
    const whole: [number, number, number, number] = [60, 50, innerWidth - 120, innerHeight - 100];
    if (inkMode === "run") {
      const send: [number, number, number, number] = [innerWidth - 220, innerHeight - 150, 96, 34];
      const box: [number, number, number, number] = [200, innerHeight - 150, innerWidth - 440, 34];
      await cue("window", whole, "Working in Mail", 0);
      await pause(900);
      await cue("click", [200, 120, 150, 30], "Clicking “New message”", 1, { px: px(275), py: px(135) });
      await pause(900);
      await cue("type", box, "Typing in “Message”", 2);
      await pause(900);
      await cue("key", whole, "Pressing Ctrl+K Ctrl+S", 3, { keys: "Ctrl+K Ctrl+S" });
      await pause(900);
      await cue("confirm", send, "Waiting for your yes: clicking “Send”", 4, { hold: true });
      await pause(1600);
      await cue("click", send, "Clicking “Send”", 4, { px: px(send[0] + 48), py: px(send[1] + 17) });
      await pause(700);
      await emit("vellum://ink", { kind: "focus-end", ok: true });
      return;
    }
    const windowed = inkMode === "key" || inkMode === "window";
    const r: [number, number, number, number] = windowed ? whole : [num("x", 240), num("y", 220), num("w", 180), num("h", 36)];
    const words: Record<string, string> = {
      click: "Clicking “Send”",
      double: "Double-clicking “report.docx”",
      right: "Right-clicking “notes.txt”",
      hover: "Pointing at “File”",
      type: "Typing in “Search”",
      key: "Pressing Ctrl+K Ctrl+S",
      scroll: "Scrolling down",
      window: "Working in Notepad",
      confirm: "Waiting for your yes: clicking “Send”",
    };
    const extra: Record<string, unknown> = {};
    if (inkMode === "click" || inkMode === "double" || inkMode === "right" || inkMode === "hover") {
      extra.px = px(r[0] + r[2] / 2);
      extra.py = px(r[1] + r[3] / 2);
    }
    if (inkMode === "key") extra.keys = q.get("keys") ?? "Ctrl+K Ctrl+S";
    if (inkMode === "scroll") extra.dir = q.get("dir") ?? "down";
    if (inkMode === "confirm") extra.hold = true;
    await cue(inkMode, r, q.get("label") ?? words[inkMode] ?? "", num("step", inkMode === "window" ? 0 : 3), extra);
  }, 300);
} else if (overlayMode) {
  const host = document.createElement("div");
  host.id = "overlay";
  // The overlay window is transparent over whatever app is open: stand in a desktop behind it,
  // a light document on the left and a dark editor on the right.
  const desk = document.createElement("div");
  const bg = q.get("bg");
  const fill = bg === "dark" ? "#0d0d10" : bg === "light" ? "#f3f4f6" : "linear-gradient(90deg,#eceef2 0 50%,#1e1f22 50%)";
  desk.style.cssText = `position:fixed;inset:0;z-index:-1;background:${fill}`;
  document.body.replaceChildren(desk, host);
  await import("../src/overlay");
  const state = (phase: string, mode = "dictate", extra = {}) =>
    emit("vellum://overlay", { phase, mode, handsFree: false, message: "", text: "", app: "", ms: 0, action: "", ...extra });
  setTimeout(async () => {
    if (overlayMode === "edge-left" || overlayMode === "edge-right") {
      const side = overlayMode === "edge-left" ? "left" : "right";
      await state("idle");
      await emit("vellum://edge-dock", side);
      await emit("vellum://pill-menu", true);
      return;
    }
    if (overlayMode === "live-preview") {
      const m = q.get("mode") ?? "dictate";
      const stage = q.get("stage") ?? (m === "ask" ? "listening" : "editing");
      const ph = q.get("phase") ?? (stage === "listening" ? "listening" : stage === "done" ? "done" : "processing");
      await state(ph, m);
      await emit("vellum://live-text", {
        stage,
        mode: m,
        raw:
          m === "ask"
            ? "what's on my calendar tomorrow afternoon"
            : m === "command"
              ? "make this shorter and friendlier"
              : "uh send the updated release notes to the team before uh 3 pm",
        text:
          m === "ask"
            ? "What's on my calendar tomorrow afternoon?"
            : m === "command" && stage === "listening"
              ? "Make this shorter and friendlier."
              : "Send the updated release notes to the team before 3 PM.",
      });
      return;
    }
    if (overlayMode === "answer-working") {
      await state("answer", "ask");
      await emit("vellum://assistant", { kind: "start", question: "Summarize my latest notes and check if I'm free at 3 PM.", reminder: false, newThread: true });
      await emit("vellum://assistant", { kind: "tool", id: "t1", label: "Read 3 recent notes", state: "ok" });
      await emit("vellum://assistant", { kind: "tool", id: "t2", label: "Checking Google Calendar", state: "running" });
      return;
    }
    if (overlayMode === "answer-memory") {
      await state("answer", "ask");
      await emit("vellum://assistant", { kind: "start", turn: 41, question: "We moved to Toronto last month — what's the weather like tomorrow?", reminder: false, newThread: true });
      await emit("vellum://assistant", { kind: "tool", id: "t1", label: 'Searching "Toronto weather tomorrow"', state: "ok" });
      await emit("vellum://assistant", {
        kind: "delta",
        text: "Tomorrow in Toronto: crisp and mostly sunny, high of 11°C with light winds.",
      });
      await emit("vellum://assistant", { kind: "done" });
      const added = { id: 99, text: "The user lives in Toronto.", created: new Date().toISOString(), locked: false, learned: true, kind: "place", source: "ask", uses: 1 };
      memFacts.push(added);
      memUndoLog.set(701, { op: "added", id: added.id });
      await emit("vellum://assistant", {
        kind: "memory",
        turn: 41,
        changes: [{ changeId: 701, op: "added", id: added.id, text: added.text }],
      });
      return;
    }
    if (overlayMode === "answer") {
      await state("answer", "ask");
      await emit("vellum://assistant", { kind: "start", question: "What's on my calendar tomorrow afternoon?", reminder: false, newThread: true });
      await emit("vellum://assistant", { kind: "tool", id: "t1", label: "Read your calendar", state: "ok" });
      await emit("vellum://assistant", {
        kind: "delta",
        text: "Two things after lunch: the design review with Priya at 2:00, then a dentist appointment at 4:30. You're free from 3:00 to 4:15.",
      });
      await emit("vellum://assistant", { kind: "speaking", on: true });
      return;
    }
    // ?overlay=operate: app control at work in another app (&step=N, &act=click|type|key|scroll|…,
    // &stage=reading for the first look). ?overlay=operate-confirm: a step held for the user's
    // yes; Confirm and Cancel send their answer as a new question (ask_text, in __harness.calls).
    if (overlayMode === "operate" || overlayMode === "operate-confirm") {
      const app = q.get("app") ?? "Microsoft Teams";
      const held = overlayMode === "operate-confirm";
      await state("answer", "ask");
      await emit("vellum://assistant", { kind: "start", question: "Tell Maya in Teams that I'm running ten minutes late.", reminder: false, newThread: true });
      await emit("vellum://assistant", { kind: "tool", id: "t1", label: `Opened ${app}`, state: "ok" });
      if (held) {
        await emit("vellum://assistant", { kind: "tool", id: "t2", label: "Waiting for confirmation", state: "ask" });
        await emit("vellum://assistant", { kind: "operate", id: "t2", app, step: 4, max: 22, act: "key", label: "Pressing Enter", state: "confirm" });
        await emit("vellum://assistant", { kind: "delta", text: `Should I press Enter in ${app}? That sends it.` });
        await emit("vellum://assistant", { kind: "done" });
        return;
      }
      const reading = q.get("stage") === "reading";
      const act = q.get("act") ?? "type";
      const lines: Record<string, string> = {
        click: "Clicking “New chat”",
        double: "Double-clicking “Maya Okafor”",
        right: "Right-clicking “Maya Okafor”",
        hover: "Pointing at “Chat”",
        type: "Typing in “Type a message”",
        key: "Pressing Ctrl+N",
        scroll: "Scrolling down",
        window: `Switching to ${app}`,
        wait: "Waiting",
      };
      const label = reading ? `Reading ${app}` : (q.get("label") ?? lines[act] ?? "Working");
      await emit("vellum://assistant", { kind: "tool", id: "t2", label: `${label}…`, state: "running" });
      await emit("vellum://assistant", {
        kind: "operate",
        id: "t2",
        app,
        step: Number(q.get("step") ?? (reading ? 1 : 3)),
        max: 22,
        act: reading ? "read" : act,
        label,
        state: reading ? "reading" : "acting",
      });
      return;
    }
    // ?overlay=confirmed: a held action, then the follow-up turn that confirms it.
    if (overlayMode === "confirmed") {
      await state("answer", "ask");
      await emit("vellum://assistant", { kind: "start", question: "Move this to Friday at two.", reminder: false, newThread: true });
      await emit("vellum://assistant", { kind: "tool", id: "t1", label: "Calendar · 3 events", state: "ok" });
      await emit("vellum://assistant", { kind: "tool", id: "t2", label: "Waiting for confirmation", state: "ask" });
      await emit("vellum://assistant", { kind: "delta", text: "Should I move “Design review” to Friday 4 December, 2:00 to 3:00 PM? 2 guests will get the update." });
      await emit("vellum://assistant", { kind: "done" });
      await emit("vellum://assistant", { kind: "start", question: "Yes, go ahead.", reminder: false, newThread: false });
      await emit("vellum://assistant", { kind: "tool", id: "t3", label: "Event updated", state: "ok" });
      await emit("vellum://assistant", { kind: "delta", text: "Done. Design review is now on Friday at 2:00 PM." });
      await emit("vellum://assistant", { kind: "done" });
      return;
    }
    // ?overlay=idle: the pill at rest; &pill=ready shows it as the pointer comes near (click it
    // for the menu), &pill=answers opens the Answers widget (&read=1 opens the first answer in full).
    if (overlayMode === "idle") {
      await state("idle");
      if (q.has("paused")) await emit("vellum://paused", true);
      const pill = q.get("pill");
      if (pill === "ready" || pill === "answers") await emit("vellum://pill-hover", true);
      if (pill === "answers") {
        setTimeout(() => {
          document.querySelector<HTMLButtonElement>(".ans-trigger, .notch-ans-btn")?.click();
          if (q.has("read")) {
            setTimeout(() => document.querySelector<HTMLButtonElement>(".ans-open")?.click(), 120);
          }
        }, 80);
      }
      return;
    }
    const phase = q.get("phase") ?? "listening";
    await state("listening", overlayMode, { handsFree: q.has("hf") });
    // A sentence's worth of level readings, so the wave has a voice in it.
    for (let i = 0; i < 60; i++) {
      await emit("vellum://level", 0.02 + 0.07 * Math.abs(Math.sin(i / 3.1) * Math.cos(i / 7.3)));
    }
    if (phase !== "listening") await state(phase, overlayMode, { ms: 620, message: phase === "error" ? "Couldn't reach OpenRouter. Check your connection." : "" });
  }, 300);
} else {
  await import("../src/main");
}
