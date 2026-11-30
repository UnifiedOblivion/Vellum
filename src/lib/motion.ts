/** Motion preference for the main window. "calm" on <html> switches every animation to its
 *  reduced form; the CSS keys off that class instead of the media query, so the in-app
 *  setting can override Windows' "Animation effects" switch in either direction. */
export type MotionPref = "system" | "full" | "reduced";

const mq = matchMedia("(prefers-reduced-motion: reduce)");
let pref: MotionPref = "system";

export function isCalm() {
  return pref === "reduced" || (pref === "system" && mq.matches);
}

export function applyMotion(p: MotionPref | undefined) {
  pref = p ?? "system";
  document.documentElement.classList.toggle("calm", isCalm());
}

mq.addEventListener("change", () => applyMotion(pref));
applyMotion("system");
