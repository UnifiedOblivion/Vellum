/** Tooltips for the whole window, from the ordinary `title` attribute.
 *
 *  One listener replaces the system tooltip (slow, unstyled, light-themed) with Vellum's bubble:
 *  it appears after a short hover, at once when you move from one tooltipped control to the next
 *  or reach one with the keyboard, sits above the control and flips below near the top edge.
 *  The `title`'s text moves to `data-tip-text` (the attribute is left empty) so the system bubble
 *  never shows too, and follows the title when it changes or is cleared; an icon-only control
 *  keeps its accessible name through `aria-label`. */

const MODS = new Set(["Ctrl", "Alt", "Shift", "Win"]);
const WIN_GLYPH =
  '<svg viewBox="0 0 12 12" width="10" height="10" fill="currentColor" aria-hidden="true"><rect x="0.5" y="0.5" width="4.8" height="4.8" rx="0.6"/><rect x="6.7" y="0.5" width="4.8" height="4.8" rx="0.6"/><rect x="0.5" y="6.7" width="4.8" height="4.8" rx="0.6"/><rect x="6.7" y="6.7" width="4.8" height="4.8" rx="0.6"/></svg>';

const SHOW_DELAY = 420;
const WARM_FOR = 300;
const GAP = 6;
const EDGE = 8;

let bubble: HTMLDivElement | null = null;
let owner: HTMLElement | null = null;
let timer: number | undefined;
let hiddenAt = 0;

/** Writes this file made to a claimed element's `title`, still to come back through the watch. */
const own = new WeakMap<Element, number>();
let watch: MutationObserver | null = null;

/** A claimed element's `title` changed from outside (a reactive title in the markup). A new
 *  text is claimed again, and the tip on screen follows it; a title cleared (emptied or removed)
 *  takes the tip with it, so it never shows what the control used to say. */
function changed(records: MutationRecord[]) {
  for (const r of records) {
    const el = r.target as HTMLElement;
    const n = own.get(el) ?? 0;
    if (n) {
      if (n === 1) own.delete(el);
      else own.set(el, n - 1);
      continue;
    }
    if (el.getAttribute("title")) {
      claim(el);
      if (el === owner) show(el);
      continue;
    }
    if (!el.hasAttribute("data-tip-text")) continue;
    el.removeAttribute("data-tip-text");
    if (el.hasAttribute("data-tip-aria")) {
      el.removeAttribute("aria-label");
      el.removeAttribute("data-tip-aria");
    }
    if (el === owner) hide(false);
  }
}

function claim(el: HTMLElement): string | null {
  const t = el.getAttribute("title");
  if (t) {
    el.setAttribute("data-tip-text", t);
    // Emptied, not removed: an empty title still keeps the system bubble away, and a title the
    // markup clears later (to nothing, or by removing it) is then a change the watch can see.
    // Watched first, so this write comes back through the watch (and is let pass) like any other.
    (watch ??= new MutationObserver(changed)).observe(el, { attributes: true, attributeFilter: ["title"] });
    own.set(el, (own.get(el) ?? 0) + 1);
    el.setAttribute("title", "");
    // A name tip.ts gave (marked data-tip-aria) follows the tip; one set in markup is left alone,
    // so a control that names itself stays right however its tip changes.
    if (el.hasAttribute("data-tip-aria")) el.setAttribute("aria-label", t);
    else if (!el.hasAttribute("aria-label") && !el.textContent?.trim()) {
      el.setAttribute("aria-label", t);
      el.setAttribute("data-tip-aria", "");
    }
    const desc = el.getAttribute("data-tip-desc");
    if (desc && !el.hasAttribute("aria-description")) el.setAttribute("aria-description", desc);
  }
  return el.getAttribute("data-tip-text");
}

function target(node: EventTarget | null): HTMLElement | null {
  const el = (node as Element | null)?.closest?.<HTMLElement>("[title], [data-tip-text]");
  return el ?? null;
}

function place(el: HTMLElement) {
  if (!bubble) return;
  const box = el.getBoundingClientRect();
  const b = bubble.getBoundingClientRect();
  // Controls in the side rail get their tip to the right, where it covers nothing.
  if (el.closest("[data-tip-side='right']")) {
    const top = Math.max(EDGE, Math.min(box.top + box.height / 2 - b.height / 2, window.innerHeight - b.height - EDGE));
    bubble.dataset.side = "right";
    bubble.style.top = `${Math.round(top)}px`;
    bubble.style.left = `${Math.round(box.right + GAP + 4)}px`;
    return;
  }
  // A row marked data-tip-side="bottom" (the Home figures, under the try-it box) opens its tip
  // below, so it covers nothing you're using; it flips above only when the window's edge is close.
  const below = !!el.closest("[data-tip-side='bottom']");
  let top = below ? box.bottom + GAP : box.top - b.height - GAP;
  bubble.dataset.side = below ? "bottom" : "top";
  if (below && top + b.height > window.innerHeight - EDGE) {
    top = box.top - b.height - GAP;
    bubble.dataset.side = "top";
  } else if (!below && top < EDGE) {
    top = box.bottom + GAP;
    bubble.dataset.side = "bottom";
  }
  let left = box.left + box.width / 2 - b.width / 2;
  left = Math.max(EDGE, Math.min(left, window.innerWidth - b.width - EDGE));
  bubble.style.top = `${Math.round(top)}px`;
  bubble.style.left = `${Math.round(left)}px`;
}

/** A rich tip: the `title` is its heading, `data-tip-desc` a line of explanation under it and
 *  `data-tip-keys` ("Ctrl+Win") the shortcut, drawn as keycaps. Plain titles stay one line. */
function fill(b: HTMLDivElement, el: HTMLElement, text: string) {
  const desc = el.getAttribute("data-tip-desc");
  const keys = el.getAttribute("data-tip-keys");
  if (!desc && !keys) {
    b.textContent = text;
    return;
  }
  b.classList.add("rich");
  const head = document.createElement("div");
  head.className = "tip-head";
  const t = document.createElement("span");
  t.className = "tip-title";
  t.textContent = text;
  head.appendChild(t);
  if (keys) {
    const ks = document.createElement("span");
    ks.className = "keys tip-keys";
    for (const name of keys.split("+").filter(Boolean)) {
      const kb = document.createElement("kbd");
      kb.className = MODS.has(name) ? "key mod" : name.length === 1 ? "key char" : "key";
      // The Windows key is its four-pane glyph, as on every other keycap in the app.
      if (name === "Win") {
        kb.setAttribute("aria-label", "Win");
        kb.innerHTML = WIN_GLYPH;
      } else kb.textContent = name;
      ks.appendChild(kb);
    }
    head.appendChild(ks);
  }
  b.appendChild(head);
  if (desc) {
    const d = document.createElement("div");
    d.className = "tip-desc";
    d.textContent = desc;
    b.appendChild(d);
  }
}

function show(el: HTMLElement) {
  // A disabled control's tip is usually stale (Svelte can't take back a title tip.ts already
  // moved), and there's nothing to do with it anyway.
  if (el.matches(":disabled")) return;
  const text = claim(el);
  if (!text) return;
  hide(false);
  owner = el;
  bubble = document.createElement("div");
  bubble.className = "tip-bubble";
  bubble.setAttribute("role", "tooltip");
  fill(bubble, el, text);
  document.body.appendChild(bubble);
  place(el);
}

function hide(remember = true) {
  window.clearTimeout(timer);
  if (bubble) {
    bubble.remove();
    bubble = null;
    if (remember) hiddenAt = performance.now();
  }
  owner = null;
}

function arm(el: HTMLElement, immediate: boolean) {
  claim(el);
  window.clearTimeout(timer);
  const warm = performance.now() - hiddenAt < WARM_FOR || bubble !== null;
  if (immediate || warm) show(el);
  else timer = window.setTimeout(() => show(el), SHOW_DELAY);
}

export function installTips(root: Document = document) {
  root.addEventListener("pointerover", (ev) => {
    if ((ev as PointerEvent).pointerType === "touch") return;
    const el = target(ev.target);
    if (!el) {
      if (owner || timer) hide();
      return;
    }
    if (el === owner) return;
    arm(el, false);
  });
  root.addEventListener("pointerout", (ev) => {
    const el = target(ev.target);
    if (!el) return;
    const to = target((ev as PointerEvent).relatedTarget);
    if (to === el) return;
    hide();
  });
  root.addEventListener("focusin", (ev) => {
    const el = target(ev.target);
    if (el && (el as Element).matches(":focus-visible")) arm(el, true);
  });
  root.addEventListener("focusout", () => hide());
  root.addEventListener("pointerdown", () => hide(false), { capture: true });
  root.addEventListener("keydown", (ev) => {
    if ((ev as KeyboardEvent).key === "Escape") hide();
  });
  window.addEventListener("scroll", () => hide(false), { capture: true, passive: true });
  window.addEventListener("blur", () => hide(false));
}
