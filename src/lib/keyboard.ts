/** A 75% Windows keyboard for the shortcut map, on a 64-column grid (1 key unit = 4 columns).
 *
 *  Each key carries the name Vellum's keyboard hook reports for it (hotkey.rs `key_name`), or
 *  null for keys a shortcut can't use (Backspace, brackets, arrows...), which are drawn but stay
 *  inert. A `gap` entry is empty space. Every row sums to 64 columns. */

export type KeyDef = { id: string; label: string; name: string | null; span: number; glyph?: "win" | "arrow"; gap?: boolean; rot?: number };

const k = (label: string, name: string | null = label, span = 4): KeyDef => ({ id: label, label, name, span });
const side = (label: string, name: string, span: number, s: "l" | "r"): KeyDef => ({ id: `${name}-${s}`, label, name, span });
const gap = (span: number, n: number): KeyDef => ({ id: `gap-${n}`, label: "", name: null, span, gap: true });
const arrow = (id: string, rot: number): KeyDef => ({ id, label: "", name: null, span: 4, glyph: "arrow", rot });

export const ROWS: KeyDef[][] = [
  [k("Esc"), gap(3, 1), ...[1, 2, 3, 4].map((n) => k(`F${n}`)), gap(2, 2), ...[5, 6, 7, 8].map((n) => k(`F${n}`)), gap(2, 3), ...[9, 10, 11, 12].map((n) => k(`F${n}`)), gap(1, 4), k("Ins", "Insert")],
  [k("`"), ..."1234567890".split("").map((c) => k(c)), k("-", null), k("=", null), k("Backspace", null, 8), k("Home")],
  [k("Tab", "Tab", 6), ..."QWERTYUIOP".split("").map((c) => k(c)), k("[", null), k("]", null), k("\\", null, 6), k("PgUp", "PageUp")],
  [k("Caps", "CapsLock", 7), ..."ASDFGHJKL".split("").map((c) => k(c)), k(";"), k("'", null), k("Enter", "Enter", 9), k("PgDn", "PageDown")],
  [side("Shift", "Shift", 9, "l"), ..."ZXCVBNM".split("").map((c) => k(c)), k(","), k("."), k("/"), side("Shift", "Shift", 7, "r"), arrow("up", 0), k("End")],
  [
    side("Ctrl", "Ctrl", 5, "l"),
    { id: "Win-l", label: "Win", name: "Win", span: 5, glyph: "win" },
    side("Alt", "Alt", 5, "l"),
    k("Space", "Space", 25),
    side("Alt", "Alt", 4, "r"),
    k("Menu", "Menu"),
    side("Ctrl", "Ctrl", 4, "r"),
    arrow("left", -90),
    arrow("down", 180),
    arrow("right", 90),
  ],
];

/** Every key the hook can bind that has a place on the drawn board. */
export const DRAWN = new Set(ROWS.flat().flatMap((d) => (d.name ? [d.name] : [])));

/** The shortcut actions, their default chords and the colour each lights the board with. */
export type ActionId = "dictateHotkey" | "askHotkey" | "commandHotkey" | "handsFreeHotkey" | "pasteLastHotkey";

export const DEFAULTS: Record<ActionId, string[]> = {
  dictateHotkey: ["Ctrl", "Win"],
  handsFreeHotkey: ["Ctrl", "Win", "Space"],
  commandHotkey: ["Ctrl", "Win", "Alt"],
  askHotkey: ["Ctrl", "Win", "Shift"],
  pasteLastHotkey: ["Alt", "Shift", "Z"],
};

const FKEYS = Array.from({ length: 24 }, (_, i) => `F${i + 1}`);
const LONE_OK = new Set([...FKEYS, "CapsLock", "Pause", "ScrollLock", "Insert"]);

/** Why a chord would misbehave, or "" when it is fine. `others` are the other actions' chords. */
export function chordProblem(keys: string[], others: { label: string; keys: string[] }[]): string {
  if (!keys.length) return "";
  const mine = [...keys].sort().join("+");
  const twin = others.find((o) => o.keys.length && [...o.keys].sort().join("+") === mine);
  if (twin) return `Already used by ${twin.label}.`;
  if (keys.length === 1 && !LONE_OK.has(keys[0])) return "Single keys trigger while typing. Include Ctrl, Win, or Alt.";
  if (keys.every((x) => x === "Shift" || /^[A-Z0-9`.,/;]$/.test(x)) && keys.length > 0) return "Shift with a character conflicts with normal typing. Include Ctrl, Win, or Alt.";
  return "";
}

export function sameChord(a: string[], b: string[]) {
  return [...a].sort().join("+") === [...b].sort().join("+");
}
