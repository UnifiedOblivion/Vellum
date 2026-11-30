import type { CleanupSettings } from "./api";

/** An authored sample dictation, tagged by what each cleanup rule would do to it.
 *  Used to preview settings instantly, without a network call. */
type Tag = "hes" | "filler" | "repeat" | "restate" | "correction" | "spoken" | "keep" | "lead" | "slang";
const SAMPLE: [string, Tag][] = [
  ["um", "hes"],
  ["so", "lead"],
  ["I think we should,", "repeat"],
  ["uh,", "hes"],
  ["we should move the meeting to", "keep"],
  ["Thursday, no wait,", "correction"],
  ["Friday and,", "keep"],
  ["you know,", "filler"],
  ["invite the design team", "keep"],
  ["new line", "spoken"],
  ["also send them the notes", "keep"],
  // The AI pass rewrites this one word, so the preview shows a rewritten word too.
  ["'cause", "slang"],
  ["they missed the call", "keep"],
  // Says the last point again; only "Restated points" (with the AI pass) drops it.
  ["so they weren't there", "restate"],
];

export const SAMPLE_RAW = SAMPLE.map(([t]) => t).join(" ");

/** A longer dictation, the kind that rambles: an update said aloud, with a stutter, a date put
 *  right, and the point made twice at the end. It shows how much each setting shortens what was
 *  said, which the short sample is too brief to show. Each piece carries its tag and, where the
 *  AI pass would re-punctuate it, how it reads after that pass. */
const LONG: [string, Tag, string?][] = [
  ["okay so", "lead"],
  ["um", "hes"],
  ["I wanted to give you a quick update on the launch,", "keep", "I wanted to give you a quick update on the launch."],
  ["basically", "filler"],
  ["we're,", "repeat"],
  ["uh,", "hes"],
  ["we're on track for", "keep"],
  ["the fifteenth, no sorry,", "correction"],
  ["the sixteenth, and", "keep"],
  ["you know,", "filler"],
  ["the main thing left is the pricing page,", "keep"],
  ["which,", "repeat"],
  ["which still needs legal to sign off", "keep", "which still needs legal to sign off."],
  ["new line", "spoken"],
  ["so the plan is I'll chase legal tomorrow morning and then,", "keep", "The plan is I'll chase legal tomorrow morning, and then"],
  ["like,", "filler"],
  ["once they approve it we publish,", "keep"],
  ["'cause", "slang"],
  ["there's nothing else blocking us,", "keep", "there's nothing else blocking us."],
  // Says the whole update again in a breath; only "Restated points" (with the AI pass) drops it.
  ["so yeah that's basically where we are, we're on track and just waiting on legal", "restate", "So that's where we are: on track, and waiting on legal."],
];
export const LONG_RAW = LONG.map(([t]) => t).join(" ");

/** The long sample as the given settings would leave it (the same rules as the short one). */
export function previewLong(c: CleanupSettings): string {
  if (c.level === "raw") return LONG_RAW;
  const llm = c.level === "standard" || c.level === "polished";
  const parts: string[] = [];
  for (const [text, tag, after] of LONG) {
    if (tag === "hes" && c.fillers !== "keep") continue;
    if (tag === "filler" && c.fillers === "all") continue;
    if (tag === "repeat" && c.redundancy !== "off") continue;
    if (tag === "restate" && llm && c.redundancy === "concise") continue;
    if (tag === "correction" && llm && c.selfCorrections) continue;
    if (tag === "lead" && c.level === "polished") continue;
    if (tag === "spoken" && c.spokenFormatting) parts.push("\n");
    else if (tag === "slang" && llm) parts.push("because");
    else parts.push(llm && after ? after : text);
  }
  let out = parts
    .join(" ")
    .replace(/ ?\n ?/g, "\n")
    .replace(/^\s+/, "");
  if (llm) {
    // The AI pass ends the last sentence and starts each one with a capital.
    out = out.replace(/[,\s]+$/, "").replace(/([^.!?])$/, "$1.");
    if (c.level === "polished" && c.tone === "casual") return out.toLowerCase().replace(/\.$/, "");
    if (c.tone === "casual") out = out.replace(/\.$/, "");
    return out.replace(/(^|[.!?]\s+|\n)([a-z])/g, (_m, a, b) => a + b.toUpperCase());
  }
  return out.replace(/(^|\n)([a-z])/g, (_m, a, b) => a + b.toUpperCase());
}

export function previewCleanup(c: CleanupSettings): string {
  if (c.level === "raw") return SAMPLE_RAW;
  const llm = c.level === "standard" || c.level === "polished";
  const parts: string[] = [];
  for (const [text, tag] of SAMPLE) {
    if (tag === "hes" && c.fillers !== "keep") continue;
    if (tag === "filler" && c.fillers === "all") continue;
    if (tag === "repeat" && c.redundancy !== "off") continue;
    if (tag === "restate" && llm && c.redundancy === "concise") continue;
    if (tag === "correction" && llm && c.selfCorrections) continue;
    if (tag === "lead" && c.level === "polished") continue;
    if (tag === "spoken" && c.spokenFormatting) {
      parts.push("\n");
      continue;
    }
    if (tag === "slang" && llm) {
      parts.push("because");
      continue;
    }
    parts.push(text);
  }
  let out = parts.join(" ").replace(/ ?\n ?/g, "\n");
  if (llm) {
    out = out
      .replace(/and,(\s)/g, "and$1")
      .replace(/,\s*\n/g, ".\n")
      .replace(/team\n/, "team.\n")
      .replace(/call$/, "call.")
      .replace(/^(um|uh),?\s/i, (m) => m);
    if (c.level === "polished") {
      out = out.replace(/^we should move/i, "Let's move").replace(/also send them/i, "Also, please send them");
      if (c.tone === "professional") out = out.replace(/^Let's move/, "Please move").replace("invite the design team", "invite the design team");
      if (c.tone === "casual") out = out.toLowerCase().replace(/\.$/, "");
    } else if (c.tone === "casual") {
      out = out.replace(/\.$/, "");
    }
  }
  out = out.replace(/^\s+/, "");
  if (c.tone !== "casual" || c.level !== "polished") out = out.replace(/(^|\n)([a-z])/g, (_m, a, b) => a + b.toUpperCase());
  return out;
}
