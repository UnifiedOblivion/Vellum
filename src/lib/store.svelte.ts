import { api, type Settings } from "./api";

/** App-wide reactive state. Settings save automatically (debounced) after any edit. */
class Store {
  settings = $state<Settings | null>(null);
  saving = $state(false);
  savedAt = $state(0);
  error = $state("");
  private timer: number | undefined;

  async load() {
    this.settings = await api.getSettings();
  }

  /** Mutate settings, then persist. */
  update(fn: (s: Settings) => void) {
    if (!this.settings) return;
    fn(this.settings);
    this.persist();
  }

  /** The save under way, if any. */
  private inflight: Promise<void> | null = null;
  /** Pages' own saves held on a timer (a note's autosave), run by every flush. */
  private holds = new Set<() => Promise<unknown>>();

  /** A page that saves on a timer of its own registers its save here, so closing the window,
   *  the restart into an update and minimising save it too. Returns the way to unregister. */
  hold(save: () => Promise<unknown>): () => void {
    this.holds.add(save);
    return () => void this.holds.delete(save);
  }

  /** A save waiting on its debounce goes now (the window is being minimised, where timers slow).
   *  Resolves once nothing is left unsaved: also waits for a save already under way, and for
   *  the pages' own held saves. */
  async flush(): Promise<void> {
    if (this.timer !== undefined) {
      clearTimeout(this.timer);
      this.timer = undefined;
      void this.save();
    }
    const held = Promise.all([...this.holds].map((f) => f().catch(() => {})));
    while (this.inflight) await this.inflight;
    await held;
  }

  persist() {
    clearTimeout(this.timer);
    this.timer = window.setTimeout(() => {
      this.timer = undefined;
      void this.save();
    }, 250);
  }

  private save(): Promise<void> {
    if (!this.settings) return Promise.resolve();
    const run = (async () => {
      this.saving = true;
      try {
        await api.saveSettings($state.snapshot(this.settings) as Settings);
        this.savedAt = Date.now();
        this.error = "";
      } catch (e) {
        this.error = String(e);
      } finally {
        this.saving = false;
      }
    })();
    const tracked = run.finally(() => {
      if (this.inflight === tracked) this.inflight = null;
    });
    this.inflight = tracked;
    return tracked;
  }
}

export const store = new Store();

// A minimised window is hidden to WebView2, which slows its timers to about once a second: a
// setting changed just before minimising is saved at once instead.
document.addEventListener("visibilitychange", () => {
  if (document.hidden) store.flush();
});

/** A time of day in the user's clock format (Settings > General): "9:30 AM" or "09:30". */
export function clockTime(d: Date, withMinutes = true): string {
  const hour12 = store.settings?.clockFormat !== "24h";
  return d.toLocaleTimeString([], withMinutes ? { hour: "numeric", minute: "2-digit", hour12 } : { hour: "numeric", hour12 });
}

export function relTime(iso: string): string {
  const t = new Date(iso).getTime();
  const d = (Date.now() - t) / 1000;
  if (d < 45) return "just now";
  // Rounded, but never up into the next unit: 59.6 minutes is "59 min ago", not "60 min ago",
  // and 23.7 hours is "23 h ago", not "24 h ago".
  if (d < 3600) return `${Math.min(59, Math.round(d / 60))} min ago`;
  if (d < 86400) return `${Math.min(23, Math.round(d / 3600))} h ago`;
  const date = new Date(iso);
  if (d < 6 * 86400) return date.toLocaleDateString(undefined, { weekday: "long" });
  return date.toLocaleDateString(undefined, { day: "numeric", month: "short", year: d > 300 * 86400 ? "numeric" : undefined });
}

export function secs(ms: number): string {
  return ms >= 10_000 ? `${Math.round(ms / 1000)} s` : `${(ms / 1000).toFixed(2)} s`;
}
