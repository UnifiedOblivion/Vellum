import { toast, dismissToast } from "./toast.svelte";
import { api, on, type DeleteKind } from "./api";

/** Delete with Undo, in place of "Are you sure?". The thing leaves the screen and a toast offers
 *  Undo (its button, or Ctrl+Z) for a few seconds; only when that time is up, or the page is
 *  left, is it deleted for real.
 *
 *  A delete that names its row (`key`) is also kept in Rust (pending.rs), so it goes through
 *  however the window or the app goes away first: the × button, Alt+F4, the taskbar's Close
 *  window, Quit in the tray, the restart into an update, Windows shutting down. The one case
 *  that does not is a crash or a killed process: Rust keeps that list in memory, so the delete
 *  never happened and the entry is back at the next launch.
 *
 *  Rust's list decides, and the screen follows it at both edges: the row leaves the screen only
 *  once Rust has the delete, and Undo puts it back only once Rust has let it go. So a way out
 *  never deletes a row the screen had put back, and never keeps one the screen had taken away.
 *  If Rust carries a delete out while the app stays open (an update whose installer did not
 *  start), it says so, and the toast comes down with no row put back.
 *
 *  The toast and the delete end together. While the toast is up the delete can be undone; a
 *  toast pushed out early by newer ones carries its delete out at that moment.
 *
 *  Kept for single things that live on this PC and come back whole (a dictation, a note, a
 *  style, a word). Deletes that reach outside (a calendar event with guests, a sign-in) or
 *  that wipe everything (Clear history, Clear memory) still ask first. */
export interface DeleteKey {
  kind: DeleteKind;
  id: number;
  /** The row's own creation stamp: the delete removes only the row that still carries it. */
  created: string;
}
export interface Delete {
  /** Names the row for Rust. Without it the delete lives in this window only. */
  key?: DeleteKey;
  /** Takes it off the screen. Called once Rust has the delete. */
  hide: () => void;
  /** Puts it back (Undo). Called once Rust has let the delete go. */
  restore: () => void;
  /** Deletes it for real, and forgets it here. Also called when Rust has deleted it already. */
  commit: () => void | Promise<void>;
}
/** A delete that is waiting on its Undo. Each of the three ends it, once. */
export interface Waiting {
  /** Carry it out now. */
  commit: () => Promise<void>;
  /** Take it back, as the toast's Undo does. */
  undo: () => Promise<void>;
  /** Drop it without deleting or restoring: something else (Clear history) took the row. */
  cancel: () => Promise<void>;
}

const pending = new Set<Waiting>();
const keyed = new Map<string, Waiting>();
const nameOf = (kind: DeleteKind, id: number) => `${kind}:${id}`;

export const UNDO_MS = 6000;

/** The delete waiting on this row, if there is one. */
export const waitingOn = (kind: DeleteKind, id: number) => keyed.get(nameOf(kind, id));
/** Whether this row is deleted on screen and still waiting on its Undo. */
export const isWaiting = (kind: DeleteKind, id: number) => keyed.has(nameOf(kind, id));

/** Rust carried waiting deletes out itself, on a way out the app may survive. Each ends here at
 *  once, its toast with it. Listened for from the first delete on, and no row is hidden before
 *  the listener is in place. */
let heard: Promise<unknown> | undefined;
const listening = () =>
  (heard ??= on<{ kind: DeleteKind; id: number }[]>("vellum://deletes-done", (rows) => {
    for (const r of rows) void keyed.get(nameOf(r.kind, r.id))?.commit();
  }).catch(() => {}));

export function undoable(text: string, d: Delete): Waiting {
  const { key } = d;
  /** asking: Rust is being told. shown: the row is off the screen with its Undo up. */
  let stage: "asking" | "shown" | "ended" = "asking";
  /** Whether Rust has this delete: not without a key, and not if the telling failed, and then
   *  the delete lives in this window only. */
  let held = false;
  let timer: number | undefined;
  let toastId: number | undefined;
  /** No more Undo from here: the timer and the toast go. Returns the stage that ended. */
  const stop = () => {
    const was = stage;
    stage = "ended";
    clearTimeout(timer);
    if (toastId !== undefined) dismissToast(toastId);
    return was;
  };
  const forget = () => {
    pending.delete(w);
    if (key && keyed.get(nameOf(key.kind, key.id)) === w) keyed.delete(nameOf(key.kind, key.id));
  };
  // Rust first. The row leaves the screen, and its Undo goes up, once Rust has answered.
  const told = (
    key
      ? Promise.all([api.deletePending(key.kind, key.id, key.created), listening()]).then(
          () => void (held = true),
          () => {},
        )
      : Promise.resolve()
  ).then(() => {
    if (stage !== "asking") return;
    stage = "shown";
    d.hide();
    timer = window.setTimeout(() => void w.commit(), UNDO_MS);
    toastId = toast(text, "info", UNDO_MS, { label: "Undo", run: () => void w.undo(), gone: () => void w.commit() });
  });
  const w: Waiting = {
    commit: async () => {
      if (stage === "ended") return;
      stop();
      await told;
      try {
        await d.commit();
      } finally {
        forget();
      }
    },
    undo: async () => {
      if (stage === "ended") return;
      const was = stop();
      await told;
      // Rust first here too. False: it no longer had the delete, because a way out carried it
      // out, and the row is gone. A call that fails outright says nothing about the row, which
      // then comes back: that errs on the side of keeping the user's words.
      const letGo = !held || !key || (await api.deletePendingDrop(key.kind, key.id).catch(() => true)) !== false;
      try {
        if (!letGo) await d.commit();
        else if (was === "shown") d.restore();
      } finally {
        forget();
      }
    },
    cancel: async () => {
      if (stage === "ended") return;
      stop();
      await told;
      if (held && key) await api.deletePendingDrop(key.kind, key.id).catch(() => {});
      forget();
    },
  };
  pending.add(w);
  if (key) keyed.set(nameOf(key.kind, key.id), w);
  return w;
}

/** For things kept in settings (a style, a word, a snippet): the delete is done at once, since
 *  putting it back is only another settings change, and the toast offers the way back. */
export const removed = (text: string, restore: () => void) => toast(text, "info", UNDO_MS, { label: "Undo", run: restore });

/** Commit every delete still waiting on its Undo (the window is closing to the tray). */
export const commitDeletes = () => Promise.all([...pending].map((p) => p.commit()));
