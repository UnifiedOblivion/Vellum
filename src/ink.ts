/** Circle to point: the ink layer over the display while Ask is held (detection is in ink.rs).
 *
 *  It draws three things, all in physical pixels straight from Rust:
 *  - a short pointer trail that fades within 0.38 s, so pointing while speaking reads as a laser;
 *  - each circle, which inks itself in along the path the user drew, with a numbered badge;
 *  - the hand-off: when Ask is released the circles brighten once and fade as they are sent.
 *  Every stroke is cased: a soft violet glow, a deep violet casing, then the pale core, so the
 *  ink reads over light apps as well as dark ones.
 *
 *  The same layer shows what app control is doing, one cue a step (ink.rs `cue`): a frame on the
 *  control with a mark where the pointer lands (one pulse for a click, two for a double click, a
 *  small menu for a right click), side brackets and a caret where it types, chevrons the way it
 *  scrolls, corner brackets on the window for keys and window switches, and a dark pill beside
 *  it with the step's number and line (the keys as keycaps). A step waiting for the user's yes
 *  is held in amber, still; a finished run leaves a white check and "Done". From one step to the
 *  next the frame and the pill move with a slight overshoot.
 *
 *  The canvas only animates while something moves: a cue that has arrived is left as drawn and
 *  a timer wakes the page for its fade, a held one waits for an event, and once nothing is up
 *  the canvas memory is handed back. Reduced motion (Vellum's Motion setting, or Windows' when
 *  it is "Match Windows") swaps every movement for a short fade. */
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import geistFile from "@fontsource-variable/geist/files/geist-latin-wght-normal.woff2";
import { inkColours } from "./lib/accent";
import { around, between, cueShape, dockPill, glide, grown, keycaps, placePill, timesOf, type Rect } from "./lib/inkcue";

type Pt = [number, number];
type Mark = { n: number; pts: Pt[]; x: number; y: number; w: number; h: number };
type InkEvent =
  | { kind: "begin" }
  | { kind: "pts"; p: Pt[] }
  | { kind: "lift" }
  | { kind: "marks"; marks: Mark[]; hit?: number; removed?: number }
  | { kind: "full"; pts: Pt[] }
  | { kind: "end"; sent: boolean }
  | {
      kind: "focus";
      x: number;
      y: number;
      w: number;
      h: number;
      label: string;
      act?: string;
      step?: number;
      hold?: boolean;
      px?: number;
      py?: number;
      keys?: string;
      dir?: string;
      win?: [number, number, number, number];
    }
  | { kind: "focus-end"; ok: boolean };

const TRAIL_MS = 380;
const DRAW_MS = 380;
const GONE_MS = 240;
/** How long the "Up to 8 circles" chip stays after a ninth circle. */
const FULL_MS = 1200;
/** The ink's three steps in the main colour (violet by default; Settings › General changes it). */
let VIOLET = "124 106 230";
/** The casing between glow and core: dark enough to hold the pale core over a white page. */
let DEEP = "93 77 190";
let PALE = "212 204 252";
const FONT = `"Geist Variable", "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif`;

// The interface face, the same file the app uses; text drawn before it loads uses the fallback.
const face = new FontFace("Geist Variable", `url(${geistFile})`, { weight: "100 900" });
document.fonts.add(face);
face
  .load()
  .then(() => {
    if (!released) kick();
  })
  .catch(() => {});

// ---------- motion preference ----------
type MotionPref = "system" | "full" | "reduced";
const mq = matchMedia("(prefers-reduced-motion: reduce)");
let motionPref: MotionPref = "system";
const isCalm = () => motionPref === "reduced" || (motionPref === "system" && mq.matches);
type InkSettings = { motion?: MotionPref; accentHue?: number | null };
function useSettings(s: InkSettings) {
  motionPref = s.motion ?? "system";
  ({ live: VIOLET, deep: DEEP, pale: PALE } = inkColours(s.accentHue));
}
function readMotion() {
  invoke<InkSettings>("get_settings")
    .then(useSettings)
    .catch(() => {});
}

const cv = document.getElementById("ink") as HTMLCanvasElement;
const g = cv.getContext("2d")!;
/** Physical pixels per CSS pixel: line widths are set in CSS pixels and scaled by this. */
let u = window.devicePixelRatio || 1;
/** Canvas pixels per physical pixel (below 1 on very large displays, to bound memory). */
let k = 1;

/** The canvas memory was handed back after the last session (up to ~15 MB at 2560 px). */
let released = false;
function release() {
  cv.width = 0;
  cv.height = 0;
  released = true;
}

function size() {
  released = false;
  u = window.devicePixelRatio || 1;
  const pw = Math.round(innerWidth * u);
  const ph = Math.round(innerHeight * u);
  k = Math.min(1, 2560 / Math.max(pw, 1));
  cv.width = Math.round(pw * k);
  cv.height = Math.round(ph * k);
  kick();
}
addEventListener("resize", size);

/** The display in the units everything is drawn in (physical pixels). */
const W = () => cv.width / k;
const H = () => cv.height / k;

let trail: { x: number; y: number; t: number }[] = [];
let marks: (Mark & { born: number })[] = [];
let leaving: (Mark & { gone: number })[] = [];
let rejected: { pts: Pt[]; t: number } | null = null;
let ending: { t: number; sent: boolean } | null = null;
let hint: { x: number; y: number; t: number } | null = null;
let hinted = false;
/** A circle-to-point recording is open (between "begin" and "end"): the canvas is kept. */
let open = false;

/** App control: the cue for the step being done. Its rectangle is the control (or the window). */
type Tone = { live: string; deep: string; pale: string };
type PillLay = { key: string; w: number; h: number; text: string; textW: number; caps: { label: string; w: number; gap: number }[]; times: string; badge: boolean };
type Cue = Rect & {
  act: string;
  label: string;
  step: number;
  hold: boolean;
  keys: string;
  dir: string;
  /** Where the pointer lands (the control's middle when the step has no point). */
  px: number;
  py: number;
  win: Rect | null;
  t: number;
  /** The frame this one moves out of, and where the pill was. */
  from?: Rect;
  pillFrom?: { x: number; y: number };
  /** The pill as last drawn. */
  at?: Rect;
  lay?: PillLay;
};
let cue: Cue | null = null;
/** The cue before, fading out where it stood (reduced motion, or a change of shape). */
let cueOld: { c: Cue; t: number } | null = null;
/** The run ended: the cue leaves, after "Done" when it went well. */
let cueEnd: { t: number; ok: boolean } | null = null;
/** A cue stays this long, the last CUE_FADE of it fading (ink.rs hides the layer just after). */
const CUE_MS = 1900;
const CUE_FADE = 420;
const MOVE_MS = 220;
const SWAP_MS = 140;
const OUT_MS = 220;
const DONE_MS = 900;
const PILL_H = 28;
/** Amber: the step is waiting for the user's yes. */
const AMBER: Tone = { live: "240 180 76", deep: "112 74 12", pale: "248 204 122" };
const hc = matchMedia("(forced-colors: active)");
let raf = 0;
/** The timer that wakes the page for a cue's fade, so no frames run while it only stands. */
let wake = 0;

const now = () => performance.now();
const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));
const easeOut = (x: number) => 1 - Math.pow(1 - clamp(x, 0, 1), 3);
/** A little overshoot, for the badge popping in. */
const snap = (x: number) => {
  const c = 1.7;
  const t = clamp(x, 0, 1) - 1;
  return 1 + (c + 1) * t * t * t + c * t * t;
};

/** A smooth closed curve through the points (quadratic through midpoints). */
function loop(pts: Pt[]) {
  g.beginPath();
  if (pts.length < 3) return;
  const mid = (a: Pt, b: Pt): Pt => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
  const m0 = mid(pts[pts.length - 1], pts[0]);
  g.moveTo(m0[0], m0[1]);
  for (let i = 0; i < pts.length; i++) {
    const a = pts[i];
    const b = pts[(i + 1) % pts.length];
    const m = mid(a, b);
    g.quadraticCurveTo(a[0], a[1], m[0], m[1]);
  }
  g.closePath();
}

function length(pts: Pt[]) {
  let l = 0;
  for (let i = 1; i < pts.length; i++) l += Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]);
  return l + Math.hypot(pts[0][0] - pts[pts.length - 1][0], pts[0][1] - pts[pts.length - 1][1]);
}

/** Where the badge sits: the loop's most top-right point. */
function corner(pts: Pt[]): Pt {
  let best = pts[0];
  for (const p of pts) if (p[0] - p[1] > best[0] - best[1]) best = p;
  return best;
}

/** Stroke the current path three times: glow, casing, core. */
function cased(glowW: number, glowA: number, caseW: number, caseA: number, coreW: number, coreA: number) {
  g.strokeStyle = `rgb(${VIOLET} / ${glowA})`;
  g.lineWidth = glowW * u;
  g.stroke();
  g.strokeStyle = `rgb(${DEEP} / ${caseA})`;
  g.lineWidth = caseW * u;
  g.stroke();
  g.strokeStyle = `rgb(${PALE} / ${coreA})`;
  g.lineWidth = coreW * u;
  g.stroke();
}

/** A dark chip with a violet rim and one line of text; returns nothing, draws at (x, y). */
function chip(text: string, x: number, y: number, w: number, h: number, a: number, rim = VIOLET) {
  g.beginPath();
  g.roundRect(x, y, w, h, h / 2);
  g.fillStyle = `rgb(14 14 17 / ${0.92 * a})`;
  g.fill();
  g.strokeStyle = `rgb(${rim} / ${0.55 * a})`;
  g.lineWidth = 1 * u;
  g.stroke();
  g.fillStyle = `rgb(244 244 246 / ${a})`;
  g.textAlign = "left";
  g.textBaseline = "middle";
  g.fillText(text, x + (h * 11) / 26, y + h / 2 + 0.5 * u);
}

/** One circle at linear progress `p` (0..1). Each part eases once, here: the line draws along
 *  the user's path, the wash arrives as it closes, the badge pops last. `still` (reduced
 *  motion) draws it whole, with no overshoot; the caller fades it in. */
function drawMark(m: Mark, p: number, alpha: number, glow = 1, still = false) {
  const total = length(m.pts);
  g.lineJoin = "round";
  g.lineCap = "round";
  const drawn = still ? 1 : easeOut(p);
  const wash = still ? 1 : easeOut((p - 0.35) / 0.65);
  loop(m.pts);
  g.fillStyle = `rgb(${VIOLET} / ${0.075 * wash * alpha})`;
  g.fill();
  // At the very start a round cap alone would draw a dot; wait for some line.
  if (drawn > 0.01) {
    g.setLineDash(drawn < 1 ? [total * drawn, total] : []);
    loop(m.pts);
    cased(9, 0.3 * alpha * glow, 4.2, 0.88 * alpha, 1.8, 0.96 * alpha);
    g.setLineDash([]);
  }
  // Numbered badge, kept whole on the display.
  const pop = still ? 1 : snap((p - 0.45) / 0.55);
  if (pop <= 0) return;
  const [bx, by] = corner(m.pts);
  const cx = clamp(bx, 15 * u, W() - 15 * u);
  const cy = clamp(by, 15 * u, H() - 15 * u);
  g.save();
  g.translate(cx, cy);
  g.scale(pop, pop);
  g.beginPath();
  g.arc(0, 0, 13 * u, 0, Math.PI * 2);
  g.fillStyle = `rgb(255 255 255 / ${0.92 * alpha})`;
  g.fill();
  g.beginPath();
  g.arc(0, 0, 11 * u, 0, Math.PI * 2);
  g.fillStyle = `rgb(${VIOLET} / ${alpha})`;
  g.fill();
  if (pop > 0.5) {
    g.fillStyle = `rgb(255 255 255 / ${alpha})`;
    g.font = `600 ${12.5 * u}px ${FONT}`;
    g.textAlign = "center";
    g.textBaseline = "middle";
    g.fillText(String(m.n), 0, 0.5 * u);
  }
  g.restore();
}

/** A smooth open path through the points (quadratic through midpoints). */
function line(pts: { x: number; y: number }[]) {
  g.beginPath();
  g.moveTo(pts[0].x, pts[0].y);
  for (let i = 1; i < pts.length - 1; i++) {
    g.quadraticCurveTo(pts[i].x, pts[i].y, (pts[i].x + pts[i + 1].x) / 2, (pts[i].y + pts[i + 1].y) / 2);
  }
  const l = pts[pts.length - 1];
  g.lineTo(l.x, l.y);
}

const BUCKETS = 5;
function drawTrail(t: number) {
  trail = trail.filter((p) => t - p.t < TRAIL_MS);
  if (trail.length >= 2) {
    // A few continuous strokes, oldest to newest, each one width and alpha for its age. Stroking
    // every short segment with round caps stacked the translucent caps into beads.
    const groups: { pts: { x: number; y: number }[]; life: number }[] = [];
    let cur = -1;
    for (const p of trail) {
      const b = Math.min(BUCKETS - 1, Math.max(0, Math.floor((1 - (t - p.t) / TRAIL_MS) * BUCKETS)));
      if (b !== cur) {
        const prev = groups.at(-1);
        groups.push({ pts: prev ? [prev.pts[prev.pts.length - 1]] : [], life: (b + 0.5) / BUCKETS });
        cur = b;
      }
      groups[groups.length - 1].pts.push(p);
    }
    g.lineCap = "round";
    g.lineJoin = "round";
    for (const pass of [0, 1, 2]) {
      for (const gr of groups) {
        if (gr.pts.length < 2) continue;
        const life = gr.life;
        line(gr.pts);
        if (pass === 0) {
          g.strokeStyle = `rgb(${VIOLET} / ${0.2 * life})`;
          g.lineWidth = (8 + 6 * life) * u;
        } else if (pass === 1) {
          g.strokeStyle = `rgb(${DEEP} / ${0.7 * life})`;
          g.lineWidth = (2.6 + 2.6 * life) * u;
        } else {
          g.strokeStyle = `rgb(${PALE} / ${0.9 * life})`;
          g.lineWidth = (1.2 + 2.2 * life) * u;
        }
        g.stroke();
      }
    }
  }
  // The pointer's head: a white point in a deep violet ring, inside a soft glow.
  const h = trail[trail.length - 1];
  if (h && t - h.t < 120) {
    g.beginPath();
    g.arc(h.x, h.y, 8 * u, 0, Math.PI * 2);
    g.fillStyle = `rgb(${VIOLET} / 0.22)`;
    g.fill();
    g.beginPath();
    g.arc(h.x, h.y, (3.2 + 1.4) * u, 0, Math.PI * 2);
    g.fillStyle = `rgb(${DEEP} / 0.85)`;
    g.fill();
    g.beginPath();
    g.arc(h.x, h.y, 3.2 * u, 0, Math.PI * 2);
    g.fillStyle = "rgb(255 255 255 / 0.95)";
    g.fill();
  }
}

function drawHint(t: number) {
  if (!hint) return;
  const age = t - hint.t;
  if (age > 2000) {
    hint = null;
    return;
  }
  const a = Math.min(1, age / 180) * Math.min(1, (2000 - age) / 240);
  const label = "Circle anything on screen";
  g.font = `600 ${12 * u}px ${FONT}`;
  const w = g.measureText(label).width + 22 * u;
  const h = 26 * u;
  // Below and right of the pointer; above it near the foot of the display, and always whole.
  const below = hint.y + 18 * u + h <= H() - 8 * u;
  const rise = isCalm() ? 0 : (1 - easeOut(age / 220)) * 6 * u;
  const x = clamp(hint.x + 18 * u, 8 * u, W() - w - 8 * u);
  const y = clamp(below ? hint.y + 18 * u + rise : hint.y - 18 * u - h - rise, 8 * u, H() - h - 8 * u);
  chip(label, x, y, w, h, a);
}

// ---------- app control: the cue for the step being done ----------

/** The cue's colours: the main colour while Vellum acts, amber while it waits for a yes. With
 *  Windows' contrast themes on, plain white (yellow for the hold) cased in black. */
function toneOf(hold: boolean): Tone {
  if (hc.matches) return hold ? { live: "255 255 0", deep: "0 0 0", pale: "255 255 0" } : { live: "255 255 255", deep: "0 0 0", pale: "255 255 255" };
  return hold ? AMBER : { live: VIOLET, deep: DEEP, pale: PALE };
}

/** Stroke the current path cased twice: a dark keyline, the deep casing, then the pale core. The
 *  keyline and casing hold the line over a white page, the core over a black one. */
function inked(tn: Tone, a: number, weight = 1) {
  g.strokeStyle = `rgb(6 6 9 / ${0.5 * a})`;
  g.lineWidth = 5.4 * weight * u;
  g.stroke();
  g.strokeStyle = `rgb(${tn.deep} / ${0.92 * a})`;
  g.lineWidth = 3.4 * weight * u;
  g.stroke();
  g.strokeStyle = `rgb(${tn.pale} / ${0.97 * a})`;
  g.lineWidth = 1.5 * weight * u;
  g.stroke();
}

/** A frame round a control, with a faint wash. */
function frameOf(r: Rect, pad: number, a: number, tn: Tone) {
  const b = grown(r, pad);
  g.beginPath();
  g.roundRect(b.x, b.y, b.w, b.h, Math.min(9 * u, b.w / 2, b.h / 2));
  g.fillStyle = `rgb(${tn.live} / ${0.07 * a})`;
  g.fill();
  inked(tn, a);
}

/** Four corner brackets on a rectangle grown by `pad` (negative: just inside it). */
function corners(r: Rect, pad: number, a: number, tn: Tone) {
  const b = grown(r, Math.max(pad, -Math.min(r.w, r.h) / 4));
  const arm = Math.min(22 * u, b.w / 3, b.h / 3);
  const rad = Math.min(7 * u, arm / 2);
  g.beginPath();
  const at: [number, number, number, number][] = [
    [b.x, b.y, 1, 1],
    [b.x + b.w, b.y, -1, 1],
    [b.x + b.w, b.y + b.h, -1, -1],
    [b.x, b.y + b.h, 1, -1],
  ];
  for (const [cx, cy, sx, sy] of at) {
    g.moveTo(cx, cy + sy * arm);
    g.arcTo(cx, cy, cx + sx * arm, cy, rad);
    g.lineTo(cx + sx * arm, cy);
  }
  inked(tn, a);
}

/** A bracket down each side of a text field, with a faint wash between them. */
function sides(r: Rect, pad: number, a: number, tn: Tone) {
  const b = grown(r, pad);
  const arm = Math.min(9 * u, b.w / 4);
  const rad = Math.min(5 * u, arm, b.h / 2);
  g.beginPath();
  g.roundRect(b.x, b.y, b.w, b.h, rad);
  g.fillStyle = `rgb(${tn.live} / ${0.06 * a})`;
  g.fill();
  g.beginPath();
  for (const [edge, s] of [
    [b.x, 1],
    [b.x + b.w, -1],
  ]) {
    g.moveTo(edge + s * arm, b.y);
    g.arcTo(edge, b.y, edge, b.y + b.h, rad);
    g.arcTo(edge, b.y + b.h, edge + s * arm, b.y + b.h, rad);
    g.lineTo(edge + s * arm, b.y + b.h);
  }
  inked(tn, a);
}

/** The caret where the text goes in: still, never blinking. */
function caret(r: Rect, a: number, tn: Tone) {
  if (a <= 0) return;
  const h = clamp(r.h - 10 * u, Math.min(10 * u, r.h), 20 * u);
  const x = r.x + Math.min(10 * u, r.w / 2);
  const y = r.h > 64 * u ? r.y + 9 * u : r.y + (r.h - h) / 2;
  g.beginPath();
  g.moveTo(x, y);
  g.lineTo(x, y + h);
  inked(tn, a, 0.9);
}

/** Where the pointer lands: a pearl point in a dark casing. A soft square, as the Shape Rule has
 *  every mark but the hand-drawn circles. */
function contact(x: number, y: number, a: number, tn: Tone) {
  if (a <= 0) return;
  const sq = (half: number, rad: number, fill: string) => {
    g.beginPath();
    g.roundRect(x - half, y - half, 2 * half, 2 * half, rad);
    g.fillStyle = fill;
    g.fill();
  };
  sq(6.4 * u, 3.2 * u, `rgb(6 6 9 / ${0.5 * a})`);
  sq(5.2 * u, 2.6 * u, `rgb(${tn.deep} / ${0.95 * a})`);
  sq(3.2 * u, 1.6 * u, `rgb(255 255 255 / ${0.97 * a})`);
}

/** A soft-square ring round the point. */
function ring(x: number, y: number, half: number, a: number, tn: Tone, weight = 0.8) {
  if (a <= 0) return;
  g.beginPath();
  g.roundRect(x - half, y - half, 2 * half, 2 * half, Math.min(6 * u, half * 0.45));
  inked(tn, a, weight);
}

/** One press: a ring that opens out from the point and fades, once. `p` runs 0 to 1. */
function pulse(x: number, y: number, p: number, a: number, tn: Tone) {
  if (p <= 0 || p >= 1) return;
  ring(x, y, (7 + 13 * easeOut(p)) * u, a * (1 - p), tn);
}

/** Two chevrons pointing the way the view is scrolled, `slide` along that way. */
function chevrons(x: number, y: number, dir: string, slide: number, a: number, tn: Tone) {
  const [dx, dy] = dir === "up" ? [0, -1] : dir === "left" ? [-1, 0] : dir === "right" ? [1, 0] : [0, 1];
  const s = 7 * u;
  g.beginPath();
  for (const step of [-1, 1]) {
    const off = step * 5 * u + slide + s * 0.5;
    const tx = x + dx * off;
    const ty = y + dy * off;
    g.moveTo(tx - dx * s - dy * s, ty - dy * s + dx * s);
    g.lineTo(tx, ty);
    g.lineTo(tx - dx * s + dy * s, ty - dy * s - dx * s);
  }
  inked(tn, a);
}

/** A dark plate that reads on any page: obsidian, a pearl rim inside, a dark keyline outside. */
function plate(x: number, y: number, w: number, h: number, r: number, a: number) {
  g.beginPath();
  g.roundRect(x - u, y - u, w + 2 * u, h + 2 * u, r + u);
  g.fillStyle = `rgb(0 0 0 / ${0.5 * a})`;
  g.fill();
  g.beginPath();
  g.roundRect(x, y, w, h, r);
  g.fillStyle = `rgb(14 14 17 / ${0.95 * a})`;
  g.fill();
  g.beginPath();
  g.roundRect(x + 0.5 * u, y + 0.5 * u, w - u, h - u, Math.max(0, r - 0.5 * u));
  g.strokeStyle = `rgb(255 255 255 / ${0.15 * a})`;
  g.lineWidth = u;
  g.stroke();
}

/** A right click opens a menu: a small one drawn below and right of the point, whole on screen. */
function menuGlyph(x: number, y: number, a: number) {
  if (a <= 0) return;
  const w = 20 * u;
  const h = 18 * u;
  const bx = clamp(x + 9 * u, 4 * u, Math.max(4 * u, W() - w - 4 * u));
  const by = clamp(y + 9 * u, 4 * u, Math.max(4 * u, H() - h - 4 * u));
  plate(bx, by, w, h, 5 * u, a);
  g.fillStyle = `rgb(244 244 246 / ${0.92 * a})`;
  for (let i = 0; i < 3; i++) {
    g.beginPath();
    g.roundRect(bx + 5 * u, by + (4.4 + i * 4) * u, (i === 2 ? 7 : 10) * u, 1.6 * u, 0.8 * u);
    g.fill();
  }
}

/** The label cut to `max` wide, ending in an ellipsis when it was cut. `g.font` is the label's. */
function fitLabel(label: string, max: number): string {
  if (g.measureText(label).width <= max) return label;
  const chars = [...label];
  let lo = 0;
  let hi = chars.length;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (g.measureText(chars.slice(0, mid).join("") + "…").width <= max) lo = mid;
    else hi = mid - 1;
  }
  return chars.slice(0, lo).join("").trimEnd() + "…";
}

/** What the pill holds and how wide that makes it: the step's number, then its line, or for a
 *  key step "Pressing" and the keys as keycaps. Measured once a cue (again if the display's
 *  scaling or the font changes). */
function layPill(c: Cue): PillLay {
  const key = `${u}|${face.status}|${Math.round(W())}`;
  if (c.lay?.key === key) return c.lay;
  const badge = c.step > 0 || c.hold;
  const lead = (badge ? 5 + 18 + 7 : 11) * u;
  const chords = c.act === "key" && c.keys ? keycaps(c.keys) : [];
  g.font = `600 ${12 * u}px ${FONT}`;
  const text = chords.length ? "Pressing" : fitLabel(c.label, Math.max(60 * u, Math.min(380 * u, W() - 16 * u - lead - 11 * u)));
  const textW = g.measureText(text).width;
  let w = lead + textW;
  const caps: PillLay["caps"] = [];
  let times = "";
  if (chords.length) {
    const n = timesOf(c.label);
    if (n > 1) {
      times = `× ${n}`;
      w += 7 * u + g.measureText(times).width;
    }
    g.font = `600 ${11 * u}px ${FONT}`;
    chords.forEach((chord, ci) =>
      chord.forEach((label, ki) => {
        const cw = Math.max(18 * u, g.measureText(label).width + 11 * u);
        const gap = (ki > 0 ? 3 : ci > 0 ? 9 : 7) * u;
        caps.push({ label, w: cw, gap });
        w += gap + cw;
      }),
    );
  }
  w += (chords.length && !times ? 5 : 11) * u;
  c.lay = { key, w, h: PILL_H * u, text, textW, caps, times, badge };
  return c.lay;
}

function drawPill(c: Cue, x: number, y: number, lay: PillLay, a: number, tn: Tone) {
  plate(x, y, lay.w, lay.h, 9 * u, a);
  const mid = y + lay.h / 2;
  let cx = x + 11 * u;
  g.textBaseline = "middle";
  if (lay.badge) {
    const bs = 18 * u;
    const bx = x + 5 * u;
    const by = y + 5 * u;
    g.beginPath();
    g.roundRect(bx, by, bs, bs, 5 * u);
    g.fillStyle = `rgb(${tn.live} / ${a})`;
    g.fill();
    if (c.hold) {
      // Two bars: paused, waiting for you.
      g.fillStyle = `rgb(20 15 6 / ${a})`;
      g.beginPath();
      g.roundRect(bx + 5.4 * u, by + 5 * u, 2.6 * u, 8 * u, u);
      g.roundRect(bx + 10 * u, by + 5 * u, 2.6 * u, 8 * u, u);
      g.fill();
    } else {
      g.fillStyle = hc.matches ? `rgb(0 0 0 / ${a})` : `rgb(255 255 255 / ${a})`;
      g.font = `650 ${11 * u}px ${FONT}`;
      g.textAlign = "center";
      g.fillText(String(c.step), bx + bs / 2, by + bs / 2 + 0.5 * u);
    }
    cx = bx + bs + 7 * u;
  }
  g.textAlign = "left";
  g.font = `600 ${12 * u}px ${FONT}`;
  g.fillStyle = `rgb(244 244 246 / ${a})`;
  g.fillText(lay.text, cx, mid + 0.5 * u);
  cx += lay.textW;
  if (lay.caps.length) {
    g.font = `600 ${11 * u}px ${FONT}`;
    g.textAlign = "center";
    for (const cap of lay.caps) {
      cx += cap.gap;
      g.beginPath();
      g.roundRect(cx, y + 5 * u, cap.w, 18 * u, 5 * u);
      g.fillStyle = `rgb(255 255 255 / ${0.1 * a})`;
      g.fill();
      g.beginPath();
      g.roundRect(cx + 0.5 * u, y + 5.5 * u, cap.w - u, 17 * u, 4.5 * u);
      g.strokeStyle = `rgb(255 255 255 / ${0.24 * a})`;
      g.lineWidth = u;
      g.stroke();
      g.fillStyle = `rgb(244 244 246 / ${a})`;
      g.fillText(cap.label, cx + cap.w / 2, mid + 0.5 * u);
      cx += cap.w;
    }
  }
  if (lay.times) {
    g.textAlign = "left";
    g.font = `600 ${12 * u}px ${FONT}`;
    g.fillStyle = `rgb(244 244 246 / ${0.7 * a})`;
    g.fillText(lay.times, cx + 7 * u, mid + 0.5 * u);
  }
}

/** The run finished: a white drawn check and "Done", where the step's pill stood. */
function donePill(at: Rect, a: number) {
  g.font = `600 ${12 * u}px ${FONT}`;
  const lead = (11 + 13 + 7) * u;
  const w = lead + g.measureText("Done").width + 11 * u;
  const h = PILL_H * u;
  const x = clamp(at.x, 8 * u, Math.max(8 * u, W() - w - 8 * u));
  const y = clamp(at.y, 8 * u, Math.max(8 * u, H() - h - 8 * u));
  plate(x, y, w, h, 9 * u, a);
  const cx = x + 11 * u;
  const cy = y + h / 2;
  g.beginPath();
  g.moveTo(cx + 1 * u, cy + 0.5 * u);
  g.lineTo(cx + 4.8 * u, cy + 4.2 * u);
  g.lineTo(cx + 12 * u, cy - 4 * u);
  g.lineCap = "round";
  g.lineJoin = "round";
  g.strokeStyle = `rgb(240 240 242 / ${a})`;
  g.lineWidth = 1.8 * u;
  g.stroke();
  g.fillStyle = `rgb(244 244 246 / ${a})`;
  g.textAlign = "left";
  g.textBaseline = "middle";
  g.fillText("Done", x + lead, cy + 0.5 * u);
}

/** The cue's frame at time t: on its way from the last one, or where it belongs. */
function cueRect(c: Cue, t: number): Rect {
  if (c.from && !isCalm()) return between(c.from, c, glide((t - c.t) / MOVE_MS));
  return c;
}

/** Draw one cue at alpha `a`. `still` draws it as it stands once arrived: for reduced motion,
 *  and for a cue that is on its way out. */
function paintCue(c: Cue, r: Rect, a: number, t: number, still: boolean, withPill = true) {
  if (a <= 0) return;
  const tn = toneOf(c.hold);
  const age = t - c.t;
  // A cue with nothing to move from settles in from slightly larger, once.
  const settle = !c.from && !still ? 1 - easeOut(age / 200) : 0;
  const shape = cueShape(c.act, c, c.win);
  const pointed = c.act === "click" || c.act === "double" || c.act === "right" || c.act === "hover";
  g.lineJoin = "round";
  g.lineCap = "round";
  if (shape === "brackets") {
    // Just inside the window's edge, so they show on a maximized window too.
    corners(r, -(8 + 10 * settle) * u, a, tn);
  } else if (c.act === "type" && r.h <= 160 * u) {
    sides(r, (4 + 8 * settle) * u, a, tn);
  } else {
    frameOf(r, (4 + 8 * settle) * u, a, tn);
  }
  if (c.act === "type" && shape === "frame") caret(r, a *(still ? 1 : clamp((age - 60) / 120, 0, 1)), tn);
  if (pointed) {
    if (still) {
      if (c.act !== "hover") ring(c.px, c.py, 11 * u, a * 0.9, tn);
      if (c.act === "double") ring(c.px, c.py, 16 * u, a * 0.7, tn);
    } else if (c.act === "double") {
      pulse(c.px, c.py, (age - 50) / 110, a, tn);
      pulse(c.px, c.py, (age - 110) / 110, a, tn);
      // What stays says it was two presses, after the pulses have gone.
      ring(c.px, c.py, 11 * u, a * 0.7 * clamp((age - 160) / 60, 0, 1), tn);
    } else if (c.act !== "hover") {
      pulse(c.px, c.py, (age - 70) / 150, a, tn);
    }
    const pa = a * (still ? 1 : clamp((age - 40) / 100, 0, 1));
    contact(c.px, c.py, pa, tn);
    if (c.act === "right") menuGlyph(c.px, c.py, pa);
  }
  if (c.act === "scroll") chevrons(c.px, c.py, c.dir || "down", still ? 0 : -(1 - easeOut(age / 200)) * 9 * u, a, tn);
  if (!withPill || (!c.label && !c.keys)) return;
  const lay = layPill(c);
  const screen = { w: W(), h: H() };
  let pos: { x: number; y: number };
  if (shape === "brackets") {
    pos = dockPill(c.win ?? c, lay, screen, 26 * u, 8 * u);
  } else {
    // Beside the frame as it will stand, and clear of the mark where the pointer lands.
    let target = grown(c, 6 * u);
    if (pointed) target = around(target, { x: c.px - 20 * u, y: c.py - 20 * u, w: 52 * u, h: 50 * u });
    pos = placePill(target, lay, screen, 8 * u, 8 * u);
  }
  if (c.pillFrom && !still) {
    const e = glide(age / MOVE_MS);
    pos = { x: c.pillFrom.x + (pos.x - c.pillFrom.x) * e, y: c.pillFrom.y + (pos.y - c.pillFrom.y) * e };
  }
  drawPill(c, pos.x, pos.y, lay, a, tn);
  c.at = { x: pos.x, y: pos.y, w: lay.w, h: lay.h };
}

/** Draw the cue. `up`: something of it is on screen. `wait`: 0 while it is moving (draw the next
 *  frame), else how many ms it stands unchanged (Infinity: until an event says otherwise). */
function drawCue(t: number): { up: boolean; wait: number } {
  const calm = isCalm();
  let up = false;
  let wait = Infinity;
  if (cueOld) {
    const e = t - cueOld.t;
    if (e >= SWAP_MS) cueOld = null;
    else {
      paintCue(cueOld.c, cueOld.c, 1 - e / SWAP_MS, t, true);
      up = true;
      wait = 0;
    }
  }
  if (!cue) return { up, wait };
  if (cueEnd) {
    const e = t - cueEnd.t;
    const dur = cueEnd.ok && cue.at ? DONE_MS : OUT_MS;
    if (e >= dur) {
      cue = null;
      cueEnd = null;
      return { up, wait };
    }
    // The frame leaves; a run that finished leaves "Done" where its pill stood for a moment.
    const showDone = cueEnd.ok && !!cue.at;
    if (e < OUT_MS) paintCue(cue, cueRect(cue, t), 1 - e / OUT_MS, t, true, !showDone);
    if (showDone) donePill(cue.at!, Math.min(1, (dur - e) / 240));
    const standing = showDone && e >= OUT_MS && e < dur - 240;
    return { up: true, wait: standing ? dur - 240 - e : 0 };
  }
  const age = t - cue.t;
  if (!cue.hold && age >= CUE_MS) {
    cue = null;
    return { up, wait };
  }
  const moving = !!cue.from && !calm;
  const fadeIn = moving ? 1 : Math.min(1, age / SWAP_MS);
  const a = fadeIn * (cue.hold ? 1 : Math.min(1, (CUE_MS - age) / CUE_FADE));
  paintCue(cue, cueRect(cue, t), a, t, calm);
  const arrived = age >= (calm ? SWAP_MS : MOVE_MS);
  if (!arrived) wait = 0;
  else if (!cue.hold) wait = age < CUE_MS - CUE_FADE ? Math.min(wait, CUE_MS - CUE_FADE - age) : 0;
  return { up: true, wait };
}

function drawRejected(t: number): boolean {
  if (!rejected) return false;
  const e = t - rejected.t;
  if (e > FULL_MS) {
    rejected = null;
    return false;
  }
  if (e < 600) {
    // A ninth circle: drawn in rose, with a short shake (a plain fade when calm), then gone.
    const dx = isCalm() ? 0 : Math.sin(e / 18) * 5 * u * (1 - e / 600);
    const pts = rejected.pts.map(([x, y]) => [x + dx, y] as Pt);
    loop(pts);
    g.strokeStyle = `rgb(240 106 116 / ${0.9 * (1 - e / 600)})`;
    g.lineWidth = 2.6 * u;
    g.stroke();
  }
  // Says why, beside where it was drawn, for a moment.
  const label = "Limit of 8 circles";
  g.font = `600 ${12 * u}px ${FONT}`;
  const w = g.measureText(label).width + 22 * u;
  const h = 26 * u;
  const [cx, cy] = corner(rejected.pts);
  const x = clamp(cx + 10 * u, 8 * u, W() - w - 8 * u);
  const y = clamp(cy - h - 10 * u, 8 * u, H() - h - 8 * u);
  const a = Math.min(1, e / 120) * Math.min(1, (FULL_MS - e) / 240);
  chip(label, x, y, w, h, a, "240 106 116");
  return true;
}

function frame() {
  raf = 0;
  const t = now();
  const calm = isCalm();
  g.setTransform(k, 0, 0, k, 0, 0);
  g.clearRect(0, 0, W(), H());
  const shown = drawCue(t);
  let busy = shown.up && shown.wait === 0;

  // Closing: the circles brighten once as they're handed over, then fade; or just fade.
  // Calm: one plain fade, no glow spike.
  let alpha = 1;
  let glow = 1;
  if (ending) {
    const e = t - ending.t;
    const dur = calm ? 320 : ending.sent ? 900 : 220;
    if (e >= dur) {
      ending = null;
      marks = [];
      leaving = [];
      trail = [];
      rejected = null;
      hint = null;
      // Nothing left to draw: give the canvas back until the next session.
      if (shown.up) kick();
      else release();
      return;
    }
    if (calm || !ending.sent) {
      alpha = 1 - e / dur;
    } else {
      glow = 1 + 1.6 * Math.sin(Math.min(1, e / 360) * Math.PI);
      alpha = e < 360 ? 1 : 1 - easeOut((e - 360) / 540);
    }
    busy = true;
  }

  for (const m of marks) {
    const age = t - m.born;
    if (calm) {
      if (age < 140) busy = true;
      drawMark(m, 1, alpha * Math.min(1, age / 140), glow, true);
    } else {
      const p = Math.min(1, age / DRAW_MS);
      if (p < 1) busy = true;
      drawMark(m, p, alpha, glow);
    }
  }
  leaving = leaving.filter((m) => t - m.gone < GONE_MS);
  for (const m of leaving) {
    busy = true;
    drawMark(m, 1, 1 - easeOut((t - m.gone) / GONE_MS), 1, calm);
  }
  if (drawRejected(t)) busy = true;
  if (!ending) {
    drawTrail(t);
    if (trail.length) busy = true;
  }
  drawHint(t);
  if (hint) busy = true;
  if (busy) return kick();
  if (shown.up) {
    // A cue that has arrived stands as drawn: no frames until its fade (or, held, an event).
    if (Number.isFinite(shown.wait)) wakeIn(shown.wait);
    return;
  }
  // Nothing on screen and no recording open: hand the canvas memory back until the next event.
  if (!open && !marks.length) release();
}

function kick() {
  // size() clears `released` and kicks again with the canvas back.
  if (released) return size();
  if (!raf) raf = requestAnimationFrame(frame);
}

function wakeIn(ms: number) {
  clearTimeout(wake);
  wake = window.setTimeout(() => {
    wake = 0;
    kick();
  }, Math.max(16, ms));
}

function remember(): boolean {
  // The hint shows for the first few sessions only.
  try {
    const n = Number(localStorage.getItem("inkHints") ?? "0");
    if (n >= 5) return false;
    localStorage.setItem("inkHints", String(n + 1));
  } catch {
    /* storage unavailable: show it */
  }
  return true;
}

listen<InkEvent>("vellum://ink", ({ payload: e }) => {
  if (released) size();
  // Whatever was standing is drawn afresh below, which sets the timer again if it still stands.
  clearTimeout(wake);
  wake = 0;
  const t = now();
  switch (e.kind) {
    case "begin":
      open = true;
      // A recording takes the layer: a cue left from app control goes at once.
      cue = null;
      cueOld = null;
      cueEnd = null;
      trail = [];
      marks = [];
      leaving = [];
      ending = null;
      hint = null;
      hinted = false;
      // The Motion setting may have changed since the last Ask.
      readMotion();
      break;
    case "pts": {
      if (ending) break;
      // Points closer than 3px add nothing to the line but more caps to stack.
      for (const [x, y] of e.p) {
        const l = trail[trail.length - 1];
        if (l && Math.hypot(x - l.x, y - l.y) < 3 * u) continue;
        trail.push({ x, y, t });
      }
      if (!hinted && marks.length === 0 && e.p.length) {
        hinted = true;
        const [x, y] = e.p[e.p.length - 1];
        if (remember()) hint = { x, y, t };
      }
      break;
    }
    case "lift":
      trail = [];
      break;
    case "marks": {
      const before = new Map(marks.map((m) => [m.n, m]));
      if (e.removed != null) {
        const gone = marks.find((m) => m.n === e.removed);
        if (gone) leaving.push({ ...gone, gone: t });
      }
      // The circle just drawn (or redrawn) inks itself in; the rest stay as they were.
      marks = e.marks.map((m) => ({ ...m, born: m.n === e.hit ? t : (before.get(m.n)?.born ?? t - DRAW_MS) }));
      // A circle just landed: the trail that drew it is spent.
      if (e.hit != null) trail = [];
      hint = null;
      break;
    }
    case "full":
      rejected = { pts: e.pts, t };
      trail = [];
      break;
    case "end":
      open = false;
      trail = [];
      hint = null;
      // Nothing to hand over: clear now rather than run a fade over an empty canvas.
      if (marks.length || leaving.length || rejected) ending = { t, sent: e.sent };
      break;
    case "focus": {
      const act = e.act || "click";
      const next: Cue = {
        x: e.x,
        y: e.y,
        w: Math.max(1, e.w),
        h: Math.max(1, e.h),
        act,
        label: e.label ?? "",
        step: e.step ?? 0,
        hold: !!e.hold,
        keys: e.keys ?? "",
        dir: e.dir ?? "",
        px: e.px ?? e.x + e.w / 2,
        py: e.py ?? e.y + e.h / 2,
        win: e.win ? { x: e.win[0], y: e.win[1], w: e.win[2], h: e.win[3] } : null,
        t,
      };
      // A new step while the last cue is up: the frame and the pill move to it. A cue of
      // another shape (a frame after brackets), or any cue under reduced motion, is swapped
      // instead: the old one fades where it stood and the new one fades in.
      const last = cue && !cueEnd && (cue.hold || t - cue.t < CUE_MS) ? cue : null;
      if (last) {
        const at = cueRect(last, t);
        const moves = !isCalm() && cueShape(last.act, last, last.win) === cueShape(next.act, next, next.win);
        if (moves) {
          next.from = at;
          if (last.at) next.pillFrom = { x: last.at.x, y: last.at.y };
        } else {
          cueOld = { c: { ...last, ...at, from: undefined, pillFrom: undefined }, t };
        }
      }
      cueEnd = null;
      cue = next;
      break;
    }
    case "focus-end":
      if (cue && (cue.hold || t - cue.t < CUE_MS)) cueEnd = { t, ok: e.ok };
      else cue = null;
      break;
  }
  kick();
});

// The Motion setting changed in Settings.
listen<InkSettings | null>("vellum://settings", ({ payload }) => (payload ? useSettings(payload) : readMotion()));
mq.addEventListener("change", () => {
  if (!released) kick();
});
hc.addEventListener("change", () => {
  if (!released) kick();
});

readMotion();
size();
invoke("ink_ready").catch(() => {});
