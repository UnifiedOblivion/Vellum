import type { IconName } from "./icons";

/** Settings' sections, in the order the sub-nav shows them. The ids are the routes the overlay
 *  and the tray already use ("audio", "insertion"), so links into Settings keep working; only the
 *  names people read changed. "general" was split into Appearance and Startup and still opens
 *  Appearance. */
export type SectionId = "account" | "models" | "audio" | "insertion" | "appearance" | "startup" | "privacy" | "about";
export const SECTIONS: { id: SectionId; label: string; icon: IconName; lede: string; group: "" | "App" }[] = [
  { id: "account", label: "Account", icon: "key", lede: "Your OpenRouter API key and remaining credit.", group: "" },
  { id: "models", label: "Models", icon: "voice", lede: "Models used for speech recognition, cleanup, editing, and the assistant.", group: "" },
  { id: "audio", label: "Microphone", icon: "mic", lede: "Microphone selection, readiness, and recording limits.", group: "" },
  { id: "insertion", label: "Typing", icon: "insert", lede: "How dictated text is inserted into apps.", group: "" },
  { id: "appearance", label: "Appearance", icon: "eye", lede: "The pill, accent color, motion, and units.", group: "App" },
  { id: "startup", label: "Startup", icon: "play", lede: "Launch at sign-in and replay the welcome tour.", group: "App" },
  { id: "privacy", label: "Privacy", icon: "lock", lede: "Local storage, retention, and screen context controls.", group: "App" },
  { id: "about", label: "About", icon: "info", lede: "Version, updates, memory usage, and local data folder.", group: "App" },
];
/** The section a route name opens: old names still land somewhere sensible. */
export const sectionFor = (id: string | null | undefined): SectionId | null =>
  id === "general" ? "appearance" : SECTIONS.some((s) => s.id === id) ? (id as SectionId) : null;

/** One setting, for "Find a setting" and the command palette. `label` is the row's own label on
 *  the page, word for word: that is how the row is found and pointed at once its section shows
 *  (a section drawn as a card, like Account, has no row to point at and just opens). `words` are
 *  other things someone might type for it. The calendar is listed too, though it lives on the
 *  Connectors page. */
export type SettingRef = { label: string; section: SectionId | "calendar"; words: string };
export const SETTINGS: SettingRef[] = [
  { label: "OpenRouter API key", section: "account", words: "key replace remove credential sign in" },
  { label: "Credit left", section: "account", words: "balance money spend budget openrouter" },

  { label: "Speech recognition", section: "models", words: "model transcribe stt whisper nemotron" },
  { label: "Backup model", section: "models", words: "fallback second speech" },
  { label: "Language", section: "models", words: "detect english spanish french german" },
  { label: "Cleanup model", section: "models", words: "llm polish standard speed price" },
  { label: "Edit and Ask model", section: "models", words: "assistant command vision" },

  { label: "Microphone", section: "audio", words: "input device mic audio" },
  { label: "Keep microphone ready", section: "audio", words: "warm clipped first word always" },
  { label: "Sounds", section: "audio", words: "chime beep audio cue" },
  { label: "Maximum recording length", section: "audio", words: "limit minutes long dictation" },

  { label: "Insertion method", section: "insertion", words: "paste type clipboard" },
  { label: "Restore clipboard", section: "insertion", words: "paste copy history" },
  { label: "Trailing space", section: "insertion", words: "space after" },
  { label: "Smart leading space", section: "insertion", words: "space before cursor" },

  { label: "Show the pill", section: "appearance", words: "overlay indicator hide idle" },
  { label: "Pill style", section: "appearance", words: "dock compact minimal bar widget" },
  { label: "Overlay position", section: "appearance", words: "pill top bottom" },
  { label: "Assistant history", section: "appearance", words: "answers edge left right side dock notch sliver widget" },
  { label: "Assistant responses", section: "appearance", words: "assistant card notch top bottom live" },
  { label: "Dictation visual", section: "appearance", words: "aurora orb wave bars halftone animation visual" },
  { label: "Notch surface", section: "appearance", words: "atmospheric obsidian glow glass card style" },
  { label: "Live dictation preview", section: "appearance", words: "live text stream edit ask assistant preview transcript notch pill deepgram" },
  { label: "Accent color", section: "appearance", words: "colour main hue theme violet" },
  { label: "Motion", section: "appearance", words: "animation reduced effects" },
  { label: "Temperature", section: "appearance", words: "units fahrenheit celsius weather" },
  { label: "Clock", section: "appearance", words: "12-hour 24-hour time format" },

  { label: "Start with Windows", section: "startup", words: "launch login autostart boot tray" },
  { label: "Welcome tour", section: "startup", words: "onboarding replay walkthrough" },

  { label: "Keep history", section: "privacy", words: "save dictations store" },
  { label: "Delete history older than", section: "privacy", words: "retention days forever" },
  { label: "Keep audio recordings", section: "privacy", words: "save recording retry" },
  { label: "Zero-retention providers only", section: "privacy", words: "zdr data openrouter" },
  { label: "Allow Ask to view active window", section: "privacy", words: "screenshot screen context" },
  { label: "Spell names from your screen", section: "privacy", words: "screen context names terms" },
  { label: "Allow Ask to search the web", section: "privacy", words: "web search internet" },

  { label: "Updates", section: "about", words: "version check new release" },
  { label: "Data folder", section: "about", words: "files logs memory version" },

  { label: "Calendar", section: "calendar", words: "google outlook events connect" },
];

/** How well `text` answers a search, 0 for not at all. Every word of the query must appear;
 *  a match at the start of the text or of one of its words counts for more. */
export function match(text: string, query: string): number {
  const hay = text.toLowerCase();
  let score = 0;
  for (const term of query.toLowerCase().split(/\s+/).filter(Boolean)) {
    const i = hay.indexOf(term);
    if (i < 0) return 0;
    score += i === 0 ? 3 : /[\s\u{203a}/(-]/u.test(hay[i - 1]) ? 2 : 1; // 203a is the breadcrumb's angle mark (see markdown.ts on the escape)
  }
  return score;
}

/** `text` cut around the first place the query's first word appears, for marking it. */
export function cut(text: string, query: string): [string, string, string] {
  const term = query.trim().split(/\s+/)[0] ?? "";
  const i = term ? text.toLowerCase().indexOf(term.toLowerCase()) : -1;
  return i < 0 ? [text, "", ""] : [text.slice(0, i), text.slice(i, i + term.length), text.slice(i + term.length)];
}
