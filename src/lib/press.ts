import { isCalm } from "./motion";

/** Press feedback for every button: a soft bloom of light from where the pointer went down,
 *  under the label, gone in about half a second. One listener for the whole window; the bloom is
 *  a short-lived child element, so buttons that already use ::before/::after keep them. */
const SKIP = ".stretch, .switch, [data-noink]";

export function installPress(root: Document = document) {
  root.addEventListener(
    "pointerdown",
    (ev) => {
      if (ev.button !== 0 || isCalm()) return;
      const el = (ev.target as Element | null)?.closest<HTMLElement>("button, a.btn, [role=tab]");
      if (!el || el.matches(SKIP) || (el as HTMLButtonElement).disabled) return;
      const box = el.getBoundingClientRect();
      if (!box.width || !box.height) return;
      if (getComputedStyle(el).position === "static") el.style.position = "relative";
      // Its own stacking context, so the bloom (z-index -1) sits over the face but under the label.
      el.style.isolation = "isolate";
      const size = Math.hypot(box.width, box.height) * 2;
      const ink = document.createElement("span");
      ink.className = "ink";
      ink.style.setProperty("--x", `${ev.clientX - box.left}px`);
      ink.style.setProperty("--y", `${ev.clientY - box.top}px`);
      ink.style.setProperty("--s", `${size}px`);
      el.appendChild(ink);
      ink.addEventListener("animationend", () => ink.remove(), { once: true });
    },
    { passive: true },
  );
}
