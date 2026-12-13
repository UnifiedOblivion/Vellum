/** Where the app-control cues go on the ink layer, as plain arithmetic: no canvas, no clock.
 *  ink.ts draws with these; dev/checks/review.mjs checks them. Every number is in the layer's own
 *  pixels, measured from the display's top-left corner. */

export type Rect = { x: number; y: number; w: number; h: number };
export type Size = { w: number; h: number };
export type Side = "above" | "below" | "right" | "left" | "inside";

const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));

/** Whether two rectangles share any area. */
export const meets = (a: Rect, b: Rect) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

/** A rectangle grown by `by` on every side. */
export const grown = (r: Rect, by: number): Rect => ({ x: r.x - by, y: r.y - by, w: r.w + 2 * by, h: r.h + 2 * by });

/** The smallest rectangle holding both. */
export function around(a: Rect, b: Rect): Rect {
  const x = Math.min(a.x, b.x);
  const y = Math.min(a.y, b.y);
  return { x, y, w: Math.max(a.x + a.w, b.x + b.w) - x, h: Math.max(a.y + a.h, b.y + b.h) - y };
}

/** Where the action pill sits beside the control it names: above it, else below, right or left,
 *  the first place where the whole pill is on the display, `edge` clear of its sides and `gap`
 *  clear of the control. It never lies over the control; only a control that leaves no room on
 *  any side (it fills the display) takes the pill inside its own top-left corner. */
export function placePill(target: Rect, pill: Size, screen: Size, gap: number, edge: number): { x: number; y: number; side: Side } {
  const maxX = Math.max(edge, screen.w - pill.w - edge);
  const maxY = Math.max(edge, screen.h - pill.h - edge);
  const alongX = clamp(target.x, edge, maxX);
  const alongY = clamp(target.y + (target.h - pill.h) / 2, edge, maxY);
  // Each side is taken only when the pill fits there whole; the second bound keeps it on the
  // display when the control itself is partly off it.
  const above = target.y - gap - pill.h;
  if (above >= edge) return { x: alongX, y: Math.min(above, maxY), side: "above" };
  const below = target.y + target.h + gap;
  if (below <= maxY) return { x: alongX, y: Math.max(below, edge), side: "below" };
  const right = target.x + target.w + gap;
  if (right <= maxX) return { x: Math.max(right, edge), y: alongY, side: "right" };
  const left = target.x - gap - pill.w;
  if (left >= edge) return { x: Math.min(left, maxX), y: alongY, side: "left" };
  return { x: clamp(target.x + gap, edge, maxX), y: clamp(target.y + gap, edge, maxY), side: "inside" };
}

/** Where the pill sits for a step about the whole window (a key press, a switch of window): the
 *  foot of the window, centred, `inset` up from its edge and whole on the display. */
export function dockPill(win: Rect, pill: Size, screen: Size, inset: number, edge: number): { x: number; y: number } {
  const maxX = Math.max(edge, screen.w - pill.w - edge);
  const maxY = Math.max(edge, screen.h - pill.h - edge);
  return { x: clamp(win.x + (win.w - pill.w) / 2, edge, maxX), y: clamp(win.y + win.h - pill.h - inset, edge, maxY) };
}

/** A step about one control is framed; a step about the window (keys, switching, waiting, or a
 *  control that is the window itself) gets corner brackets, which leave the window readable. */
export function cueShape(act: string, rect: Rect, win: Rect | null): "frame" | "brackets" {
  if (act === "confirm") return "frame";
  if (act === "key" || act === "window" || act === "launch" || act === "wait") return "brackets";
  const whole = !!win && Math.abs(rect.x - win.x) < 2 && Math.abs(rect.y - win.y) < 2 && Math.abs(rect.w - win.w) < 2 && Math.abs(rect.h - win.h) < 2;
  return whole ? "brackets" : "frame";
}

/** "Ctrl+K Ctrl+S" as keycaps: one list of keys a combination. A plus that is itself the key
 *  ("Ctrl++") stays a key. */
export function keycaps(keys: string): string[][] {
  return keys
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 4)
    .map((chord) => {
      const plusKey = chord === "+" || chord.endsWith("++");
      const parts = (plusKey ? chord.slice(0, -1) : chord).split("+").filter(Boolean);
      if (plusKey) parts.push("+");
      return parts;
    })
    .filter((c) => c.length > 0);
}

/** How many times a key step presses its keys, from its line ("Pressing Down × 5"); 1 for once. */
export function timesOf(label: string): number {
  const m = /×\s*(\d+)\s*$/.exec(label);
  return m ? Math.max(1, Number(m[1])) : 1;
}

/** Eased 0..1 with a slight overshoot that settles: how a cue moves from one control to the next. */
export function glide(x: number): number {
  const c = 0.9;
  const t = clamp(x, 0, 1) - 1;
  return 1 + (c + 1) * t * t * t + c * t * t;
}

export function between(a: Rect, b: Rect, e: number): Rect {
  return { x: a.x + (b.x - a.x) * e, y: a.y + (b.y - a.y) * e, w: Math.max(1, a.w + (b.w - a.w) * e), h: Math.max(1, a.h + (b.h - a.h) * e) };
}
