/** Brief confirmations that something happened ("Copied", "Key saved"). One at a time on screen
 *  is the norm; a newer toast pushes older ones out rather than stacking a wall of them. A toast
 *  can carry one action ("Undo"), which also answers to Ctrl+Z while it is showing. What is on
 *  screen is what can still be undone: a toast pushed out early tells its owner (`gone`), so the
 *  offer and the thing behind it end together. */
export type ToastKind = "done" | "info" | "error";
export interface ToastAction {
  label: string;
  run: () => void;
  /** The toast was pushed out by newer ones before its time was up: the offer is over. */
  gone?: () => void;
}
export interface Toast {
  id: number;
  text: string;
  kind: ToastKind;
  leaving: boolean;
  /** How long it stays, so its hairline can run down in step. */
  ms: number;
  action?: ToastAction;
}

const MAX = 3;
let next = 1;
export const toasts = $state<Toast[]>([]);

function dismiss(id: number) {
  const t = toasts.find((x) => x.id === id);
  if (!t || t.leaving) return;
  t.leaving = true;
  // Leave faster than we arrived; then drop it from the list.
  setTimeout(() => {
    const i = toasts.findIndex((x) => x.id === id);
    if (i >= 0) toasts.splice(i, 1);
  }, 180);
}

export function toast(text: string, kind: ToastKind = "done", ms = kind === "error" ? 5200 : 2400, action?: ToastAction) {
  const id = next++;
  toasts.push({ id, text, kind, leaving: false, ms, action });
  const live = toasts.filter((t) => !t.leaving);
  if (live.length > MAX) {
    const out = live[0];
    dismiss(out.id);
    out.action?.gone?.();
  }
  setTimeout(() => dismiss(id), ms);
  return id;
}

/** Run a toast's action and take the toast down. */
export function runToast(id: number) {
  const t = toasts.find((x) => x.id === id);
  if (!t || t.leaving || !t.action) return;
  t.action.run();
  dismiss(id);
}

/** The newest toast that can still be undone, if any. */
export const undoableToast = () => [...toasts].reverse().find((t) => t.action && !t.leaving);

export { dismiss as dismissToast };
