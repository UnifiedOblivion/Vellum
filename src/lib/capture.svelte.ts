import { api, on } from "./api";
import { store } from "./store.svelte";
import { chordProblem, DEFAULTS, type ActionId } from "./keyboard";
import type { Settings } from "./api";

export const ACTION_LABEL: Record<ActionId, string> = {
  dictateHotkey: "Dictate",
  handsFreeHotkey: "Hands-free",
  commandHotkey: "Edit or write",
  askHotkey: "Ask assistant",
  pasteLastHotkey: "Paste last",
};
export const ACTIONS = Object.keys(ACTION_LABEL) as ActionId[];

/** Records a new shortcut through the keyboard hook: keys light as they go down
 *  (vellum://capturing), the chord is checked when they are all released (vellum://captured),
 *  and a good chord is saved at once. One recorder is live at a time. */
class Capture {
  action = $state<ActionId | null>(null);
  held = $state<string[]>([]);
  /** Every key pressed during this recording, in order. */
  chord = $state<string[]>([]);
  problem = $state("");
  /** Changes whenever a chord is saved, so the keyboard can celebrate it. */
  savedAt = $state(0);
  savedAction = $state<ActionId | null>(null);
  private off: (() => void)[] = [];

  async begin(action: ActionId) {
    if (this.action) await this.cancel();
    this.action = action;
    this.held = [];
    this.chord = [];
    this.problem = "";
    this.off.push(
      await on<string[]>("vellum://capturing", (k) => {
        // A fresh press after a rejected chord starts a new one.
        if (this.problem) this.chord = [];
        this.held = k;
        const all = [...this.chord];
        for (const x of k) if (!all.includes(x)) all.push(x);
        this.chord = all;
        this.problem = "";
      }),
      await on<string[]>("vellum://captured", (k) => this.finish(k)),
    );
    await api.captureHotkey(true);
  }

  private finish(keys: string[]) {
    const action = this.action;
    this.unlisten();
    this.held = [];
    if (!action || !keys.length || (keys.length === 1 && keys[0] === "Esc")) {
      this.action = null;
      return;
    }
    const s = store.settings!;
    const others = ACTIONS.filter((a) => a !== action).map((a) => ({ label: ACTION_LABEL[a], keys: s[a].keys }));
    const problem = chordProblem(keys, others);
    if (problem) {
      // Stay in recording so the next try needs no extra click.
      this.begin(action).then(() => {
        this.problem = problem;
        this.chord = keys;
      });
      return;
    }
    this.set(action, keys);
    this.action = null;
  }

  set(action: ActionId, keys: string[]) {
    store.update((st: Settings) => (st[action] = { keys }));
    this.chord = [];
    this.problem = "";
    this.savedAction = action;
    this.savedAt = Date.now();
  }

  reset(action: ActionId) {
    this.set(action, [...DEFAULTS[action]]);
  }

  async cancel() {
    this.unlisten();
    this.action = null;
    this.held = [];
    this.chord = [];
    this.problem = "";
    await api.captureHotkey(false);
  }

  private unlisten() {
    this.off.forEach((f) => f());
    this.off = [];
  }
}

export const capture = new Capture();
