/** Circle to point: the ink layer over the display while Ask is held (detection is in ink.rs).
 *
 *  It draws three things, all in physical pixels straight from Rust:
 *  - a short pointer trail that fades within 0.38 s, so pointing while speaking reads as a laser;
 *  - each circle, which inks itself in along the path the user drew, with a numbered badge;
 *  - the hand-off: when Ask is released the circles brighten once and fade as they are sent.
 *  Every stroke is cased: a soft violet glow, a deep violet casing, then the pale core, so the
 *  ink reads over light apps as well as dark ones.
 *  The canvas only animates while something moves; at rest it costs nothing. Reduced motion
 *  (Vellum's Motion setting, or Windows' when it is "Match Windows") swaps every movement for
 *  a short fade. */
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import geistFile from "@fontsource-variable/geist/files/geist-latin-wght-normal.woff2";
import { inkColours } from "./lib/accent";

type Pt = [number, number];
type Mark = { n: number; pts: Pt[]; x: number; y: number; w: number; h: number };
type Rect = { x: number; y: number; w: number; h: number };
type InkEvent =
  | { kind: "begin" }
  | { kind: "pts"; p: Pt[] }
  | { kind: "lift" }
  | { kind: "marks"; marks: Mark[]; hit?: number; removed?: number }
  | { kind: "full"; pts: Pt[] }
  | { kind: "end"; sent: boolean }
  | { kind: "focus"; x: number; y: number; w: number; h: number; label: string };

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
  .then(() => kick())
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
/** App control: the control about to be clicked or typed into, boxed with a label. `from` is the
 *  previous box, which the new one grows out of. */
let focus: (Rect & { label: string; t: number; from?: Rect }) | null = null;
/** Reduced motion: the previous box fades out instead of moving. */
let focusOld: (Rect & { t: number }) | null = null;
const FOCUS_MS = 1900;
let raf = 0;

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

/** The focus box as drawn at time t (its target once it has settled). */
function focusRect(t: number): Rect | null {
  if (!focus) return null;
  const age = t - focus.t;
  if (focus.from && !isCalm()) {
    const e = easeOut(age / 200);
    const f = focus.from;
    return { x: f.x + (focus.x - f.x) * e, y: f.y + (focus.y - f.y) * e, w: f.w + (focus.w - f.w) * e, h: f.h + (focus.h - f.h) * e };
  }
  return focus;
}

function focusBox(r: Rect, pad: number, a: number) {
  const x = r.x - pad;
  const y = r.y - pad;
  const w = r.w + 2 * pad;
  const h = r.h + 2 * pad;
  g.beginPath();
  g.roundRect(x, y, w, h, Math.min(10 * u, w / 2, h / 2));
  g.fillStyle = `rgb(${VIOLET} / ${0.08 * a})`;
  g.fill();
  cased(7, 0.32 * a, 3.6, 0.88 * a, 1.6, 0.96 * a);
  return { x, y, w, h };
}

/** The focus box: settles in from slightly larger (or moves from the last one), holds, fades.
 *  Returns whether anything of it is still up. */
function drawFocus(t: number): boolean {
  let up = false;
  if (focusOld) {
    const e = t - focusOld.t;
    if (e >= 140) focusOld = null;
    else {
      focusBox(focusOld, 4 * u, 1 - e / 140);
      up = true;
    }
  }
  if (!focus) return up;
  const age = t - focus.t;
  if (age > FOCUS_MS) {
    focus = null;
    return up;
  }
  const calm = isCalm();
  const moving = !!focus.from && !calm;
  const fadeIn = moving ? 1 : Math.min(1, age / 140);
  const a = fadeIn * Math.min(1, (FOCUS_MS - age) / 420);
  const pad = moving || calm ? 4 * u : 4 * u + (1 - easeOut(age / 220)) * 8 * u;
  const { x, y, w, h } = focusBox(focusRect(t)!, pad, a);
  if (focus.label) {
    g.font = `600 ${12 * u}px ${FONT}`;
    const lw = g.measureText(focus.label).width + 20 * u;
    const lh = 24 * u;
    // Above the box; below it when the top is too close; inside its top-left when neither fits.
    let ly = y - lh - 6 * u;
    let lx = x;
    if (ly < 4 * u) {
      ly = y + h + 6 * u;
      if (ly + lh > H() - 4 * u) {
        ly = y + 6 * u;
        lx = x + 6 * u;
      }
    }
    lx = clamp(lx, 4 * u, W() - lw - 4 * u);
    chip(focus.label, lx, ly, lw, lh, a);
  }
  return true;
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
  const focusing = drawFocus(t);
  let busy = focusing;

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
      if (focusing) kick();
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
  if (busy) kick();
}

function kick() {
  // size() clears `released` and kicks again with the canvas back.
  if (released) return size();
  if (!raf) raf = requestAnimationFrame(frame);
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
  const t = now();
  switch (e.kind) {
    case "begin":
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
      trail = [];
      hint = null;
      // Nothing to hand over: clear now rather than run a fade over an empty canvas.
      if (marks.length || leaving.length || rejected) ending = { t, sent: e.sent };
      break;
    case "focus": {
      // A new target while the last box is up: the box moves to it (or, calm, the old one fades).
      const prev = focusRect(t);
      const up = !!focus && t - focus.t < FOCUS_MS;
      if (up && prev && isCalm()) focusOld = { ...prev, t };
      focus = { x: e.x, y: e.y, w: e.w, h: e.h, label: e.label, t, from: up && prev && !isCalm() ? prev : undefined };
      break;
    }
  }
  kick();
});

// The Motion setting changed in Settings.
listen<InkSettings | null>("vellum://settings", ({ payload }) => (payload ? useSettings(payload) : readMotion()));
mq.addEventListener("change", () => kick());

readMotion();
size();
invoke("ink_ready").catch(() => {});
