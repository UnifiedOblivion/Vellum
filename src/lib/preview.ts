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
