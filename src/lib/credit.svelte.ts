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
  private hasKey = false;
  private seq = 0;
  private pendingForce = false;

  setHasKey(v: boolean) {
    this.hasKey = v;
  }

  /** Account-wide OpenRouter credit left (`/api/v1/credits`), when readable by this key. */
  get accountRemaining(): number | null {
    return this.info?.accountRemaining ?? null;
  }
  /** Key or workspace spending limit left (`/api/v1/key`), picking the tighter one when both exist. */
  get keyRemaining(): number | null {
    const l = this.info?.limitRemaining;
    const b = this.info?.budgetRemaining;
    if (l != null && b != null) return Math.min(l, b);
    return l ?? b ?? null;
  }
  /** The spending limit that `keyRemaining` counts down from. */
  get keyCap(): number | null {
    const l = this.info?.limitRemaining;
    const b = this.info?.budgetRemaining;
    if (l != null && b != null && b < l) return this.info?.budgetLimit ?? this.info?.limit ?? null;
    return this.info?.limit ?? this.info?.budgetLimit ?? null;
  }
  /** Which balance currently limits spending: the key limit, the account balance, or neither. */
  get cappedBy(): "key" | "account" | "none" {
    const k = this.keyRemaining;
    const a = this.accountRemaining;
    if (k == null && a == null) return "none";
    if (k != null && (a == null || k <= a)) return "key";
    return "account";
  }
  /** Dollars this key can actually spend right now (the tighter of account credit and key limit). */
  get remaining(): number | null {
    const k = this.keyRemaining;
    const a = this.accountRemaining;
    if (k != null && a != null) return Math.min(k, a);
    return a ?? k ?? null;
  }
  /** The governing cap for "left of $X" text (only shown when the key/workspace cap is binding). */
  get cap(): number | null {
    return this.cappedBy === "key" ? this.keyCap : null;
  }
  /** Meter fill ratio (0..1) for the governing balance, or null when nothing caps it. */
  get share(): number | null {
    const clamp = (v: number) => Math.min(1, Math.max(0, v));
    if (this.cappedBy === "key" && this.keyRemaining != null && this.keyCap) return clamp(this.keyRemaining / this.keyCap);
    if (this.cappedBy === "account" && this.accountRemaining != null && this.info?.accountCredits) {
      return clamp(this.accountRemaining / this.info.accountCredits);
    }
    return null;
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

  markStale() {
    this.at = 0;
  }

  async refresh(force = false) {
    if (this.loading) {
      if (force) this.pendingForce = true;
      return;
    }
    if (!force && Date.now() - this.at < FRESH_MS) return;
    const mySeq = ++this.seq;
    this.loading = true;
    try {
      const info = await api.keyInfo();
      if (mySeq !== this.seq) return;
      this.info = info;
      this.at = Date.now();
      this.error = "";
    } catch (e) {
      if (mySeq !== this.seq) return;
      this.error = String(e);
    } finally {
      if (mySeq === this.seq) this.loading = false;
      if (this.pendingForce && this.hasKey) {
        this.pendingForce = false;
        void this.refresh(true);
      } else {
        this.pendingForce = false;
      }
    }
  }

  set(info: KeyInfo) {
    this.seq++;
    this.pendingForce = false;
    this.hasKey = true;
    this.info = info;
    this.at = Date.now();
    this.error = "";
  }

  clear() {
    this.seq++;
    this.pendingForce = false;
    clearTimeout(this.settle);
    this.hasKey = false;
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

  /** A dictation, Ask or retry just finished: take its cost off now, confirm with OpenRouter shortly. */
  async spent(delta?: number) {
    if (!this.hasKey && !this.info) return;
    let c = delta ?? 0;
    if (delta === undefined && this.info) {
      try {
        const [last] = await api.historyList("", 1, 0);
        c = last?.status === "ok" ? last.cost : 0;
      } catch {
        // History may be off; the confirming read below still corrects the figure.
      }
    }
    if (c > 0 && this.info) {
      const i = this.info;
      const less = (v: number | null) => (v == null ? v : Math.max(0, v - c));
      const more = (v: number | null) => (v == null ? v : v + c);
      this.info = {
        ...i,
        limitRemaining: less(i.limitRemaining),
        budgetRemaining: less(i.budgetRemaining),
        accountRemaining: less(i.accountRemaining),
        usage: more(i.usage),
        usageDaily: more(i.usageDaily),
        usageMonthly: more(i.usageMonthly),
        accountUsage: more(i.accountUsage),
      };
    }
    this.at = 0;
    clearTimeout(this.settle);
    if (document.visibilityState === "visible") this.settle = window.setTimeout(() => this.refresh(true), SETTLE_MS);
  }

  /** Window came back to the front: refresh immediately if stale or errored, otherwise if older than FRESH_MS. */
  onWake() {
    if (document.visibilityState !== "visible") return;
    if (!this.hasKey && !this.info) return;
    if (this.at === 0 || this.error) void this.refresh(true);
    else void this.refresh(false);
  }
}

export const credit = new Credit();

document.addEventListener("visibilitychange", () => credit.onWake());
window.addEventListener("focus", () => credit.onWake());

export const dollars = (n: number) => (n >= 100 ? `$${Math.round(n).toLocaleString()}` : `$${n.toFixed(2)}`);

/** "about 5,900 minutes" / "about 98 hours" — the runway in the unit that reads best. */
export function runway(min: number): string {
  if (min < 1) return "less than a minute";
  if (min < 120) return `about ${Math.round(min).toLocaleString()} minutes`;
  const h = min / 60;
  return `about ${h < 10 ? h.toFixed(1) : Math.round(h).toLocaleString()} hours`;
}
