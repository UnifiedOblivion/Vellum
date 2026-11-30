import { api, on, type UpdateStatus } from "./api";
import { store } from "./store.svelte";
import { toast } from "./toast.svelte";

/** App updates, shared by the rail's Update row and Settings › About.
 *
 *  Nothing here polls: update.rs checks GitHub 30 seconds after launch and every six hours,
 *  and tells this window over `vellum://update`; a download reports over
 *  `vellum://update-progress`. */
class Updates {
  status = $state<UpdateStatus | null>(null);
  /** Download progress, 0–100, while installing (null when the size is unknown). */
  percent = $state<number | null>(null);
  /** Set at the click, before the backend's own state arrives, so a second click does nothing. */
  private starting = $state(false);
  private started = false;

  get available() {
    return this.status?.available ?? null;
  }
  get installing() {
    return this.starting || !!this.status?.installing;
  }

  /** Once per window, from App. */
  async start() {
    if (this.started) return;
    this.started = true;
    await on<UpdateStatus>("vellum://update", (s) => {
      this.status = s;
      if (!s.installing && !this.starting) this.percent = null;
    });
    await on<{ percent: number | null }>("vellum://update-progress", (p) => (this.percent = p.percent));
    const s = await api.updateStatus().catch(() => null);
    if (!s) return;
    this.status = s;
    // Long enough to outlast the launch intro.
    if (s.justUpdated) toast(`Updated to Vellum ${s.justUpdated}`, "done", 5200);
  }

  async check() {
    try {
      this.status = await api.updateCheck();
    } catch {
      // The reason arrives with the status event and shows in Settings › About.
    }
  }

  /** Download and verify, save what the window holds, then hand over to the installer. */
  async install() {
    if (this.installing) return;
    this.starting = true;
    // Unknown until the first progress event: a server that sends no size never sends one, and
    // the label stays "Downloading…" rather than a stuck 0%.
    this.percent = null;
    try {
      await api.updateDownload();
      // Downloaded and verified, whether or not a size was known: the label moves to Installing.
      this.percent = 100;
      await store.flush();
      // The download stays ready; the next click goes straight to the installer.
      if (store.error) throw `Couldn't save your settings, so the update waited. ${store.error}`;
      await api.updateApply();
    } catch (e) {
      this.percent = null;
      toast(String(e), "error");
    } finally {
      this.starting = false;
    }
  }
}

export const updates = new Updates();
