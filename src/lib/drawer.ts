import { slide, type TransitionConfig } from "svelte/transition";
import { cubicIn, cubicOut } from "svelte/easing";
import { isCalm } from "./motion";

/** A drawer opening under its row (a connector's details, a dictionary seam, the assistant map).
 *  It opens over 200ms and closes faster (150ms), and its content fades with it, so the words
 *  arrive as the well opens instead of being uncovered at full strength by the moving edge.
 *  Reduced motion opens and closes at once.
 *
 *    <div class="detail" transition:drawer>…</div>
 */
/** A row joining or leaving a short list (a word added, a note deleted, a style put back by
 *  Undo): it opens or closes its own height while it fades, so the rows around it move aside
 *  instead of jumping. `on: false` skips it, for a list redrawn by a filter as you type. Svelte
 *  plays it only for a row added to or taken from a list already on screen, never when the page
 *  first draws the list.
 *
 *    <li transition:row={{ on: !filter }}>…</li>
 */
export function row(node: Element, params: { on?: boolean } = {}, options?: { direction?: "in" | "out" | "both" }): TransitionConfig {
  if (params.on === false || isCalm()) return { duration: 0 };
  const out = options?.direction === "out";
  const base = slide(node, { duration: out ? 160 : 220, easing: out ? cubicIn : cubicOut });
  return {
    ...base,
    css: (t, u) => `${base.css?.(t, u) ?? ""};opacity:${out ? t : Math.max(0, t * 1.4 - 0.4)}`,
  };
}

export function drawer(node: Element, _params?: unknown, options?: { direction?: "in" | "out" | "both" }): TransitionConfig {
  if (isCalm()) return { duration: 0 };
  const out = options?.direction === "out";
  const base = slide(node, { duration: out ? 150 : 200, easing: out ? cubicIn : cubicOut });
  return {
    ...base,
    // slide() shows the content at once; here it comes in over the first two thirds of the
    // opening (and leaves over the first half of the closing).
    css: (t, u) => `${base.css?.(t, u) ?? ""};opacity:${Math.min(1, t * (out ? 2 : 1.5))}`,
  };
}
