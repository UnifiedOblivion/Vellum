/** The main colour: the one colour Vellum uses for what is live (listening, writing, AI work),
 *  the mark, and the choices you make (the selected voice).
 *
 *  It's chosen as a hue only. Every token is built in OKLCH at the same lightness and chroma as
 *  the original violet (measured from tokens.css), so any hue sits on the dark theme the way the
 *  violet does: never neon, never muddy. Yellows and greens get a little more lightness, where
 *  OKLCH at violet's lightness turns olive, and any colour outside sRGB loses chroma until it
 *  fits. `null` is the original violet, whose hand-tuned values in tokens.css stay untouched. */

export const DEFAULT_HUE = 287;

/** Curated starting points; the hue slider reaches everything between. Red is left out: rose
 *  means failure here. Green and teal are left out too (the owner's colour law: no green in the
 *  interface); a hue someone already saved from the old Teal, Green or Sky (225°, which read as
 *  cyan) swatch still loads, and shows as a custom colour. */
export const PRESETS: { name: string; hue: number | null }[] = [
  { name: "Violet", hue: null },
  { name: "Indigo", hue: 270 },
  { name: "Blue", hue: 255 },
  { name: "Sky", hue: 245 },
  { name: "Amber", hue: 75 },
  { name: "Orange", hue: 50 },
  { name: "Pink", hue: 345 },
  { name: "Orchid", hue: 320 },
];

type Rgb = [number, number, number];

const toSrgb = (c: number) => (c <= 0.0031308 ? 12.92 * c : 1.055 * Math.pow(c, 1 / 2.4) - 0.055);

function oklchToLinear(L: number, C: number, h: number): Rgb {
  const a = C * Math.cos((h * Math.PI) / 180);
  const b = C * Math.sin((h * Math.PI) / 180);
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ];
}

/** OKLCH to 0–255 sRGB, lowering chroma until the colour is displayable. */
export function oklch(L: number, C: number, h: number): Rgb {
  let c = C;
  for (let i = 0; i < 40; i++) {
    const lin = oklchToLinear(L, c, h);
    if (lin.every((v) => v >= -0.0005 && v <= 1.0005)) {
      return lin.map((v) => Math.round(Math.min(1, Math.max(0, toSrgb(v))) * 255)) as Rgb;
    }
    c *= 0.94;
  }
  const lin = oklchToLinear(L, 0, h);
  return lin.map((v) => Math.round(Math.min(1, Math.max(0, toSrgb(v))) * 255)) as Rgb;
}

/** Extra lightness around yellow-green, where the violet's lightness reads as olive. */
function lift(h: number): number {
  const d = Math.min(Math.abs(h - 100), 360 - Math.abs(h - 100));
  return 0.09 * Math.max(0, 1 - d / 60);
}

const hex = (c: Rgb) => "#" + c.map((v) => v.toString(16).padStart(2, "0")).join("");
const rgbVar = (c: Rgb) => c.join(" ");

/** The token values for a hue (the original violet's lightness/chroma at every step). */
export function palette(hue: number) {
  const h = ((hue % 360) + 360) % 360;
  const up = lift(h);
  const live = oklch(0.65 + up, 0.171, h);
  const live2 = oklch(0.773 + up * 0.6, 0.124, h);
  const pale = oklch(0.895 + up * 0.3, 0.056, h);
  const deep = oklch(0.506 + up, 0.183, h);
  // The ink layer's casing (ink.ts): its own three steps, measured from its violet.
  const inkLive = oklch(0.603 + up, 0.181, h);
  const inkDeep = oklch(0.499 + up, 0.17, h);
  const inkPale = oklch(0.867 + up * 0.3, 0.066, h);
  // The mark's slat gradient (Mark.svelte), top to bottom.
  const mark1 = oklch(0.742 + up * 0.6, 0.126, h);
  const mark2 = oklch(0.594 + up, 0.176, h);
  const mark3 = oklch(0.535 + up, 0.185, h);
  return { live, live2, pale, deep, inkLive, inkDeep, inkPale, mark1, mark2, mark3, hex };
}

/** A swatch's colour for a hue (null: the violet). */
export function swatch(hue: number | null): string {
  return hue == null ? "#8b7af0" : hex(palette(hue).live);
}

const VARS = ["--live", "--live-2", "--live-pale", "--live-deep", "--live-rgb", "--live-2-rgb", "--live-deep-rgb", "--mark-1", "--mark-2", "--mark-3"];

/** Point the `--live*` tokens at a hue, or back at tokens.css's violet for `null`. */
export function applyAccent(hue: number | null | undefined, root: HTMLElement = document.documentElement) {
  if (hue == null) {
    for (const v of VARS) root.style.removeProperty(v);
    return;
  }
  const p = palette(hue);
  root.style.setProperty("--live", hex(p.live));
  root.style.setProperty("--live-2", hex(p.live2));
  root.style.setProperty("--live-pale", hex(p.pale));
  root.style.setProperty("--live-deep", hex(p.deep));
  root.style.setProperty("--live-rgb", rgbVar(p.live));
  root.style.setProperty("--live-2-rgb", rgbVar(p.live2));
  root.style.setProperty("--live-deep-rgb", rgbVar(p.deep));
  root.style.setProperty("--mark-1", hex(p.mark1));
  root.style.setProperty("--mark-2", hex(p.mark2));
  root.style.setProperty("--mark-3", hex(p.mark3));
}

/** The ink layer's three stroke colours ("r g b") for a hue; null keeps its violet. */
export function inkColours(hue: number | null | undefined): { live: string; deep: string; pale: string } {
  if (hue == null) return { live: "124 106 230", deep: "93 77 190", pale: "212 204 252" };
  const p = palette(hue);
  return { live: rgbVar(p.inkLive), deep: rgbVar(p.inkDeep), pale: rgbVar(p.inkPale) };
}
