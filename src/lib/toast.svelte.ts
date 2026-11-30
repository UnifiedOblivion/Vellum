/** Brief confirmations that something happened ("Copied", "Key saved"). One at a time on screen
 *  is the norm; a newer toast pushes older ones out rather than stacking a wall of them. */
export type ToastKind = "done" | "info" | "error";
export interface Toast {
  id: number;
  text: string;
  kind: ToastKind;
  leaving: boolean;
  /** How long it stays, so its hairline can run down in step. */
  ms: number;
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

export function toast(text: string, kind: ToastKind = "done", ms = kind === "error" ? 5200 : 2400) {
  const id = next++;
  toasts.push({ id, text, kind, leaving: false, ms });
  const live = toasts.filter((t) => !t.leaving);
  if (live.length > MAX) dismiss(live[0].id);
  setTimeout(() => dismiss(id), ms);
  return id;
}

export { dismiss as dismissToast };
