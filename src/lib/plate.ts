import { tick } from "svelte";

/** The selection fill of a second rail (Settings' sections, the Styles list, the Notes list),
 *  drawn the way the main rail draws its own: one plate that travels to the row you choose, so
 *  the selection moves as one object instead of one row going dark as another lights.
 *
 *    <nav use:plate={{ selector: ".row.on", key: active }}>…</nav>
 *
 *  `selector` finds the chosen row inside the node; `key` is anything that changes when the
 *  choice (or the rows' order) does. The chosen row draws no fill of its own: style `.on` with
 *  a transparent background. The plate is placed at once the first time, after a resize, and
 *  when it comes back from having no row to sit on; only moves between rows slide (200ms, the
 *  rail's slight snap; at once under Reduced motion, by the calm rule). Measured with layout
 *  offsets, so a row still rising into place doesn't throw it off. */
export function plate(node: HTMLElement, opts: { selector: string; key: unknown }) {
  let selector = opts.selector;
  const el = document.createElement("span");
  el.className = "sel-plate";
  el.setAttribute("aria-hidden", "true");
  // Its own stacking context, so the plate (z-index -1) sits over the node's fill and under its rows.
  if (getComputedStyle(node).position === "static") node.style.position = "relative";
  node.style.isolation = "isolate";
  node.prepend(el);
  let shown = false;

  function offset(row: HTMLElement) {
    let top = 0;
    let left = 0;
    for (let at: HTMLElement | null = row; at && at !== node; at = at.offsetParent as HTMLElement | null) {
      top += at.offsetTop;
      left += at.offsetLeft;
      if (at.offsetParent && !node.contains(at.offsetParent)) return null;
    }
    return { top, left };
  }

  function place(glide: boolean) {
    // A keyed list that is its element's only child can be cleared wholesale (and the plate with
    // it) when it empties; put the plate back.
    if (el.parentNode !== node) {
      node.prepend(el);
      shown = false;
    }
    const row = node.querySelector<HTMLElement>(selector);
    const at = row && offset(row);
    if (!row || !at) {
      el.classList.remove("on");
      shown = false;
      return;
    }
    const move = glide && shown;
    el.classList.toggle("glide", move);
    el.style.transform = `translate(${at.left}px, ${at.top}px)`;
    el.style.width = `${row.offsetWidth}px`;
    el.style.height = `${row.offsetHeight}px`;
    el.classList.add("on");
    shown = true;
  }

  // After a change, rows may still be sliding in or out (lib/drawer.ts' row), so for a moment the
  // plate keeps re-aiming at its row each frame, then stops. Nothing runs while the list is still.
  let until = 0;
  let raf = 0;
  function step() {
    place(true);
    raf = performance.now() < until ? requestAnimationFrame(step) : 0;
  }
  function follow() {
    until = performance.now() + 340;
    if (!raf) raf = requestAnimationFrame(step);
  }

  const ro = new ResizeObserver(() => place(false));
  ro.observe(node);
  const mo = new MutationObserver(follow);
  mo.observe(node, { childList: true, subtree: true });
  tick().then(() => place(false));

  return {
    update(next: { selector: string; key: unknown }) {
      selector = next.selector;
      tick().then(follow);
    },
    destroy() {
      ro.disconnect();
      mo.disconnect();
      cancelAnimationFrame(raf);
      el.remove();
    },
  };
}
