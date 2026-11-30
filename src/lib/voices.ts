// Readable names for OpenRouter's voice IDs, English first, and prices per hour of speech.
// The IDs are whatever each provider uses ("en-US-Harper:MAI-Voice-2.1-Flash", "aura-2-thalia-en",
// "gb_jane_sad", "af_heart", "multi_female_skye_v3_uranus_bigtts"), so each shape is read here.

import type { SpeechModel } from "./api";

/** About 15 characters a second of speech: 54,000 an hour. */
const CHARS_PER_HOUR = 54_000;

/** "$0.61 / hour"; "Price not listed" when OpenRouter gives none. */
export function pricePerHour(m: SpeechModel): string {
  if (!m.pricePerChar) return "Price not listed";
  const dollars = m.pricePerChar * CHARS_PER_HOUR;
  const text = dollars < 0.01 ? "Under $0.01 / hour" : `$${dollars.toFixed(2)} / hour`;
  return m.billsOutput ? `${text} + audio` : text;
}

/** Voice IDs that encode English (the same rule as openrouter.rs is_english_voice). */
export function isEnglish(id: string): boolean {
  const l = id.toLowerCase();
  return l.startsWith("en-") || l.startsWith("en_") || l.startsWith("gb_") || l.endsWith("-en") || ["af_", "am_", "bf_", "bm_"].some((p) => l.startsWith(p));
}

let names: Intl.DisplayNames | null = null;
function language(code: string): string {
  try {
    names ??= new Intl.DisplayNames(["en"], { type: "language" });
    return names.of(code) ?? code;
  } catch {
    return code;
  }
}

const cap = (w: string) => w.charAt(0).toUpperCase() + w.slice(1);
const words = (s: string) => s.split(/[_\-\s]+/).filter(Boolean).map(cap).join(" ");

/** Kokoro's first letter is the language, its second the gender. */
const KOKORO_LANG: Record<string, string> = { a: "en-US", b: "en-GB", e: "es", f: "fr", h: "hi", i: "it", j: "ja", p: "pt-BR", z: "zh" };

/** A voice ID as a name and a short detail (language, gender or mood). */
export function voiceLabel(id: string): { name: string; detail: string } {
  let m: RegExpMatchArray | null;
  // Microsoft: en-US-Harper:MAI-Voice-2.1-Flash
  if ((m = id.match(/^([a-z]{2}-[A-Z]{2})-([^:]+)(?::.*)?$/))) return { name: m[2], detail: language(m[1]) };
  // Deepgram: aura-2-thalia-en, flux-alexis-en
  if ((m = id.match(/^(?:aura-2|flux)-(.+)-([a-z]{2})$/))) return { name: words(m[1]), detail: language(m[2]) };
  // Voxtral: en_paul_neutral, gb_jane_sad
  if ((m = id.match(/^(en|gb|fr|es|de|it|pt|nl)_([a-z]+)_([a-z]+)$/)))
    return { name: cap(m[2]), detail: `${language(m[1] === "gb" ? "en-GB" : m[1])}, ${m[3]}` };
  // Kokoro: af_heart
  if ((m = id.match(/^([abefhijpz])([fm])_([a-z]+)$/)))
    return { name: cap(m[3]), detail: `${language(KOKORO_LANG[m[1]])}, ${m[2] === "f" ? "female" : "male"}` };
  // ByteDance Seed: multi_female_skye_v3_uranus_bigtts
  if ((m = id.match(/^multi_(male|female)_(.+?)(?:_p\d+)?_v\d+_uranus_bigtts$/))) return { name: words(m[2]), detail: m[1] };
  // AssemblyAI: aai-audrey
  if ((m = id.match(/^aai-(.+)$/))) return { name: words(m[1]), detail: "" };
  return { name: words(id), detail: "" };
}

/** A model's voices with labels: American English first, then other English, then the rest,
 *  each group in the model's own order. */
export function voicesOf(model: SpeechModel | undefined): { id: string; name: string; detail: string }[] {
  const rank = (id: string) => (/^(en-US-|a[fm]_)/.test(id) ? 0 : isEnglish(id) ? 1 : 2);
  return [...(model?.voices ?? [])].sort((a, b) => rank(a) - rank(b)).map((id) => ({ id, ...voiceLabel(id) }));
}

/** The voice to use with a model: `current` when the model has it, else the first in voicesOf
 *  (American English where the IDs say so). */
/** The voice a model starts on when it's chosen (the owner's pick); others start on their first English voice. */
const PREFERRED_VOICE: Record<string, string> = { "speechify/simba-3.5": "beth" };

export function voiceFor(model: SpeechModel, current: string): string {
  if (model.voices?.includes(current)) return current;
  const preferred = PREFERRED_VOICE[model.id];
  if (preferred && model.voices?.includes(preferred)) return preferred;
  return voicesOf(model)[0]?.id ?? current;
}

/** All models grouped by provider, in catalog order. */
export function byProvider(models: SpeechModel[]): [string, SpeechModel[]][] {
  const groups = new Map<string, SpeechModel[]>();
  for (const m of [...models].sort((a, b) => a.provider.localeCompare(b.provider) || a.name.localeCompare(b.name))) {
    groups.set(m.provider, [...(groups.get(m.provider) ?? []), m]);
  }
  return [...groups];
}
