import { api, type KeyInfo, type ModelInfo } from "./api";

/** The OpenRouter key's spendable credit, shared by the rail, Home and Account.
 *
 *  Updated by events, never by a timer: once at launch, again when Account opens if the
 *  figure is over a minute old, on the refresh button, and after each dictation. A finished
 *  dictation takes its own cost off at once (from History), then the real figure is re-read a
 *  few seconds later, or the next time the window is shown if it is hidden. */
const FRESH_MS = 60_000;
const SETTLE_MS = 4_000;

class Credit {
  info = $state<KeyInfo | null>(null);
  loading = $state(false);
  error = $state("");
  /** When `info` was last read from OpenRouter (ms since epoch); 0 = stale. */
  at = $state(0);
  /** Price of the current speech model, dollars per minute, once known. */
  perMinute = $state<number | null>(null);
  private priceFor = "";
  private settle: number | undefined;

  /** Dollars this key can still spend, or null when nothing caps it. */
  get remaining(): number | null {
    return this.info?.limitRemaining ?? this.info?.budgetRemaining ?? null;
  }
  /** The cap that `remaining` counts down from. */
  get cap(): number | null {
    return this.info?.limit ?? this.info?.budgetLimit ?? null;
  }
  /** "none": no cap to run out of. "low": under a dollar. "out": nothing left. */
  get level(): "none" | "ok" | "low" | "out" {
    const r = this.remaining;
    if (r == null) return "none";
    if (r < 0.005) return "out";
    return r < 1 ? "low" : "ok";
  }
  /** Minutes of dictation the remaining credit buys at the speech model's price. */
  get minutes(): number | null {
    const r = this.remaining;
    return r != null && this.perMinute ? r / this.perMinute : null;
  }

  async refresh(force = false) {
    if (this.loading || (!force && Date.now() - this.at < FRESH_MS)) return;
    this.loading = true;
    try {
      this.info = await api.keyInfo();
      this.at = Date.now();
      this.error = "";
    } catch (e) {
      this.error = String(e);
    } finally {
      this.loading = false;
    }
  }

  set(info: KeyInfo) {
    this.info = info;
    this.at = Date.now();
    this.error = "";
  }

  clear() {
    this.info = null;
    this.at = 0;
    this.error = "";
  }

  /** Learn the speech model's price once per model per session (the model list is one request). */
  async price(model: string) {
    if (this.priceFor === model) return;
    this.priceFor = model;
    try {
      this.learn(await api.listSttModels(), model);
    } catch {
      this.priceFor = "";
    }
  }

  /** Take the price from a model list already fetched elsewhere (Settings loads it anyway). */
  learn(models: ModelInfo[], model: string) {
    this.priceFor = model;
    this.perMinute = models.find((x) => x.id === model)?.pricePerMinute ?? null;
  }

  /** A dictation just finished: take its cost off now, confirm with OpenRouter shortly. */
  async spent() {
    if (!this.info) return;
    try {
      const [last] = await api.historyList("", 1, 0);
      const c = last?.status === "ok" ? last.cost : 0;
      if (c > 0 && this.info) {
        const i = this.info;
        const less = (v: number | null) => (v == null ? v : Math.max(0, v - c));
        const more = (v: number | null) => (v == null ? v : v + c);
        this.info = {
          ...i,
          limitRemaining: less(i.limitRemaining),
          budgetRemaining: less(i.budgetRemaining),
          usage: more(i.usage),
          usageDaily: more(i.usageDaily),
          usageMonthly: more(i.usageMonthly),
        };
      }
    } catch {
      // History may be off; the confirming read below still corrects the figure.
    }
    this.at = 0;
    clearTimeout(this.settle);
    if (document.visibilityState === "visible") this.settle = window.setTimeout(() => this.refresh(true), SETTLE_MS);
  }
}

export const credit = new Credit();

document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible" && credit.info && credit.at === 0) credit.refresh(true);
});

export const dollars = (n: number) => (n >= 100 ? `$${Math.round(n).toLocaleString()}` : `$${n.toFixed(2)}`);

/** "about 5,900 minutes" / "about 98 hours" — the runway in the unit that reads best. */
export function runway(min: number): string {
  if (min < 1) return "less than a minute";
  if (min < 120) return `about ${Math.round(min).toLocaleString()} minutes`;
  const h = min / 60;
  return `about ${h < 10 ? h.toFixed(1) : Math.round(h).toLocaleString()} hours`;
}
