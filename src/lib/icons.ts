// Vellum's icon family, on a 20px grid. Outlines are 1.6 strokes with butt caps and mitred
// corners; solid slats (the mark's bars: the voice settling into lines of text) and solid heads
// give each glyph its weight. Fills come before strokes, so a glyph's last <path> stays its
// drawn stroke (the shield's tick and the toast check animate that path).
//
// Pixel grid: straight strokes and slats are centred on 1.75, 3.25, 4.25, 5.75, 6.75, 8.25,
// 9.25 or their mirrors about 10, which land on whole device pixels at 16px for both 100% and
// 150% scaling (and at 12 and 14px). Solid edges sit on multiples of 1.25. Glyphs that must be
// symmetric about the centre (plus, minus, the dial hands) stay on 10.
const s = (d: string) =>
  `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="butt" stroke-linejoin="miter" aria-hidden="true">${d}</svg>`;

/** A solid shape: heads, dots, wedges. */
const f = (d: string) => `<path d="${d}" fill="currentColor" stroke="none"/>`;

/** Slats: solid bars, each [x, y, width, height = 1.6]. */
type Slat = [x: number, y: number, w: number, h?: number];
const bars = (...b: Slat[]) => f(b.map(([x, y, w, h = 1.6]) => `M${x} ${y}h${w}v${h}h${-w}Z`).join(""));

export const icons = {
  // places
  /** A roof over a door of slats. */
  home: s(`${bars([7.5, 8.45, 2.5], [7.5, 10.95, 5], [7.5, 13.45, 5])}<path d="M2.5 10.25 10 3.75l7.5 6.5"/><path d="M4.25 8.6v8.15h11.5V8.6"/>`),
  /** A dial whose past dissolves into slats. */
  history: s(`${bars([2.5, 7.45, 2.5], [3.75, 4.95, 2.5], [6.25, 2.45, 2.5])}<path d="M10 3.25a6.75 6.75 0 1 1-6.75 6.75"/><path d="M10 6V10h3.25"/>`),
  /** An open book: a written line on each page; the right page's first line is still forming. */
  book: s(`${bars([5, 7.45, 3.75], [5, 10.95, 3.75], [11.25, 7.45, 2.5], [11.25, 10.95, 3.75])}<path d="M3.25 4.25h4L10 6l2.75-1.75h4v10h-4L10 16l-2.75-1.75h-4Z"/><path d="M10 6v10"/>`),
  /** A nib with its breather hole, and three slats of ink that grow toward its tip. */
  quill: s(`${bars([2.5, 8.45, 2.5], [2.5, 10.95, 5], [2.5, 13.45, 7.5])}<circle cx="13.75" cy="9.5" r="1.1" fill="currentColor" stroke="none"/><path d="M10.75 3.25h6v5l-3 7-3-7Z"/><path d="M13.75 15.25V10.6"/>`),
  /** A keyboard whose keys are slats, the space bar the longest. */
  keyboard: s(`${bars([3.75, 7.45, 2.5], [7.5, 7.45, 2.5], [11.25, 7.45, 2.5], [15, 7.45, 1.25], [3.75, 10.95, 1.25], [6.25, 10.95, 7.5], [15, 10.95, 1.25])}<path d="M1.75 4.25h16.5v11.5H1.75Z"/>`),
  /** Three slat sliders, each with its knob. */
  gear: s(`${bars([2.5, 3.45, 7.5], [10, 8.45, 7.5], [2.5, 13.45, 3.75], [13.75, 13.45, 3.75])}<circle cx="13.75" cy="4.25" r="1.5"/><circle cx="6.25" cy="9.25" r="1.5"/><circle cx="10" cy="14.25" r="1.5"/>`),
  /** Notes: a card with a folded corner; its first line is still settling. */
  note: s(`${bars([6.25, 8.45, 2.5], [10, 8.45, 2.5], [6.25, 10.95, 7.5], [6.25, 13.45, 3.75])}<path d="M4.25 3.25h8l3.5 3.5v10H4.25Z"/><path d="M12.25 3.25v3.5h3.5"/>`),
  /** Assistant: a speech bubble whose tail is the mark's V, holding a spoken answer drawn as three
   *  voice slats (the Ask shortcut's glyph, ActionGlyph.svelte, in one colour). */
  spark: s(`${bars([6.2, 6.375, 1.6, 3.75], [9.2, 5.125, 1.6, 6.25], [12.2, 6.375, 1.6, 3.75])}<path d="M3.25 3.25h13.5v10h-5L10 16.75l-1.75-3.5h-5Z"/>`),
  /** Connectors: a cabled plug, its pins two slats, about to meet its socket. */
  plug: s(`${bars([3.75, 6.25, 3.75, 7.5], [7.5, 7.45, 2.5], [7.5, 10.95, 2.5])}<path d="M11.75 6.75h4v6.5h-4Z"/><path d="M1.75 10h2M15.75 10h2.5"/>`),

  // voice and text
  /** A capsule with a slat grille, on a slat base. */
  mic: s(`${bars([8.75, 5.95, 2.5], [8.75, 8.45, 2.5], [6.25, 15.95, 7.5])}<rect x="6.75" y="2.75" width="6.5" height="9" rx="3.25"/><path d="M4.25 8.25a5.75 5.75 0 0 0 11.5 0M10 14v1.95"/>`),
  /** Five voice bars: the Signal glyph. */
  voice: s(bars([2.1, 6.875, 1.8, 6.25], [5.6, 3.75, 1.8, 12.5], [9.1, 5.625, 1.8, 8.75], [12.6, 2.5, 1.8, 15], [16.1, 6.25, 1.8, 7.5])),
  /** Edit: a pen and the line of text it is changing. */
  pencil: s(`${bars([10, 15.95, 7.5])}<path d="M13.5 3.5l3 3-8 8L4 16l1.5-4.5Z"/><path d="m11.5 5.5 3 3"/>`),
  /** Paste last: the V's point lands in a gap in the line. */
  insert: s(`${bars([2.5, 13.45, 5], [12.5, 13.45, 5])}<path d="M6 4.25 10 13.25l4-9"/>`),
  /** The cursor is a slat. */
  terminal: s(`${bars([10, 10.95, 3.75])}<path d="M3.25 4.25h13.5v11.5H3.25Z"/><path d="M6.25 7.5 9 10l-2.75 2.5"/>`),
  copy: s(`<path d="M13.25 6.75v-3.5h-10v10h3.5"/><path d="M6.75 6.75h10v10h-10Z"/>`),
  returnKey: s(`${f("M7.5 8 3.25 11.75 7.5 15.5Z")}<path d="M15.75 4.25v7.5h-9"/>`),
  swap: s(`${f("M12.5 3.75l4.25 3-4.25 3ZM7.5 10.25l-4.25 3 4.25 3Z")}<path d="M3.25 6.75H13M16.75 13.25H7"/>`),

  // things
  search: s(`<circle cx="8.75" cy="8.75" r="5.5"/><path d="m12.75 12.75 4 4" stroke-width="2.6"/>`),
  window: s(`${bars([3.25, 4.25, 13.5, 3.25])}<path d="M3.25 4.25h13.5v11.5H3.25Z"/>`),
  calendar: s(`${bars([3.25, 4.25, 13.5, 3.25], [5, 9.95, 2.5], [8.75, 9.95, 2.5], [12.5, 9.95, 2.5], [5, 12.45, 2.5], [8.75, 12.45, 2.5])}<path d="M3.25 4.25h13.5v12.5H3.25Z"/><path d="M6.75 2v2.5M13.25 2v2.5"/>`),
  calendarAdd: s(`${bars([3.25, 4.25, 13.5, 3.25], [5, 9.95, 2.5], [8.75, 9.95, 2.5], [5, 12.45, 2.5])}<path d="M16.75 10.25v-6H3.25v12.5H10"/><path d="M6.75 2v2.5M13.25 2v2.5"/><path d="M14.25 11.5V17M11.5 14.25H17"/>`),
  alarm: s(`<circle cx="10" cy="10.5" r="5.75"/><path d="M10 7.5v3.25h2.75"/><path d="m2.5 6.5 3.25-3.25M17.5 6.5l-3.25-3.25M5.75 15.25 4.5 16.75M14.25 15.25l1.25 1.5"/>`),
  bell: s(`${bars([8.75, 15.95, 2.5])}<path d="M3.25 14.25h13.5M5.75 14.25V9.5a4.25 4.25 0 0 1 8.5 0v4.75M10 3v2.25"/>`),
  /** A stopwatch with the elapsed time as a solid wedge. */
  timer: s(`${bars([7.5, 2.45, 5])}${f("M10 11.25V7.5a3.75 3.75 0 0 1 3.75 3.75Z")}<circle cx="10" cy="11.25" r="5.75"/><path d="M10 4.05v1.5"/>`),
  eye: s(`<circle cx="10" cy="10" r="2.25" fill="currentColor" stroke="none"/><path d="M2.25 10Q10 2.25 17.75 10 10 17.75 2.25 10Z"/>`),
  pin: s(`${bars([6.25, 2.45, 7.5])}<path d="M8.25 4.05v4.2l-3 3.5h9.5l-3-3.5v-4.2"/><path d="M10 11.75v6"/>`),
  // app control: what a step does in another app
  /** The pointer: a solid arrow head on its tail. */
  pointer: s(f("M5 2.5v13.75l3.4-3.1 2.2 4.6 2.15-1-2.2-4.6h4.7Z")),
  /** Typing: the text caret beside the line it writes. */
  textCaret: s(`${bars([2.5, 7.45, 6.25], [2.5, 10.95, 3.75])}<path d="M12 4.25h4.5M14.25 4.25v11.5M12 15.75h4.5"/>`),
  /** Scrolling: a chevron each way. */
  scroll: s(`<path d="m5.75 8 4.25-4.25L14.25 8M5.75 12l4.25 4.25L14.25 12"/>`),

  // states
  /** A shield with a solid chief; the tick is its last path (Settings draws it in). */
  shield: s(`${f("M10 2.5l5.75 2.25V7.5H4.25V4.75Z")}<path d="M10 2.5l5.75 2.25V10c0 3.5-2.25 5.75-5.75 7.5-3.5-1.75-5.75-4-5.75-7.5V4.75Z"/><path d="m7 10.75 2.25 2.25 4-4"/>`),
  key: s(`<circle cx="6.25" cy="9.25" r="3.25"/><path d="M9.5 9.25h8M13.25 9.25v3.25M15.75 9.25v2.25"/>`),
  /** Credit: a wallet with a slat of a card above it. */
  wallet: s(`${bars([5, 2.45, 7.5], [13.45, 9.95, 1.6])}<path d="M3.25 5.75h13.5v11H3.25Z"/><path d="M16.75 8.25h-5v5h5"/>`),
  lock: s(`${bars([9.2, 11.25, 1.6, 2.5])}<path d="M6.75 9.25V6.5a3.25 3.25 0 0 1 6.5 0v2.75"/><path d="M4.25 9.25h11.5v7.5H4.25Z"/>`),
  pause: s(bars([5, 5, 2.5, 10], [12.5, 5, 2.5, 10])),
  play: s(f("M6.25 4.25v11.5L15.75 10Z")),
  /** Stop: a solid square, the same height as the pause bars. */
  stop: s(f("M5 5h10v10H5Z")),
  alert: s(`${bars([9.2, 7.75, 1.6, 4], [9.2, 13.25, 1.6])}<path d="M10 3.75l7.5 13h-15Z"/>`),
  info: s(`${bars([9.2, 5.5, 1.6], [9.2, 8.75, 1.6, 5])}<circle cx="10" cy="10" r="6.75"/>`),

  // actions
  check: s(`<path d="m4.5 10.5 3.5 3.5 7.5-8"/>`),
  x: s(`<path d="m5 5 10 10M15 5 5 15"/>`),
  plus: s(`<path d="M10 4v12M4 10h12"/>`),
  minus: s(`<path d="M4 10h12"/>`),
  chevron: s(`<path d="M7.5 4.5 13 10l-5.5 5.5"/>`),
  arrowRight: s(`${f("M12 5.75 16.75 10 12 14.25Z")}<path d="M3 10h9.5"/>`),
  external: s(`${f("M16.75 3.25v5l-5-5Z")}<path d="M8.25 4.25h-4v11.5h11.5v-4"/><path d="m9 11 5.5-5.5"/>`),
  /** A new version: an arrow landing in a tray, on a slat of text. */
  update: s(`${f("M5.75 7.5 10 11.75l4.25-4.25Z")}${bars([7.5, 13.45, 5])}<path d="M10 2.5v5.5"/><path d="M3.25 11.75v5h13.5v-5"/>`),
  more: s(bars([3.75, 8.75, 2.5, 2.5], [8.75, 8.75, 2.5, 2.5], [13.75, 8.75, 2.5, 2.5])),
  trash: s(`<path d="M3.25 5.75h13.5M8.25 5.75v-2.5h3.5v2.5M4.75 5.75l1 11h8.5l1-11"/>`),
  retry: s(`${f("M9.75 2.25 13.25 5l-3.5 2.75Z")}<path d="M15.75 10.75A5.75 5.75 0 1 1 10 5"/>`),
  refresh: s(`${f("M9.75 2.25 13 4.75l-3.25 2.5ZM10.25 12.75 7 15.25l3.25 2.5Z")}<path d="M5.45 12.63A5.25 5.25 0 0 1 10 4.75M14.55 7.37A5.25 5.25 0 0 1 10 15.25"/>`),
  repeat: s(`${f("M12.5 3.75l4.25 3-4.25 3ZM7.5 10.25l-4.25 3 4.25 3Z")}<path d="M3.25 10.75v-4H13M16.75 9.25v4H7"/>`),

  // window caption glyphs (Windows 11)
  min: `<svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5h10" stroke="currentColor" stroke-width="1"/></svg>`,
  max: `<svg viewBox="0 0 10 10" aria-hidden="true"><rect x="0.5" y="0.5" width="9" height="9" rx="1" fill="none" stroke="currentColor" stroke-width="1"/></svg>`,
  close: `<svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 0l10 10M10 0 0 10" stroke="currentColor" stroke-width="1"/></svg>`,
};

export type IconName = keyof typeof icons;
