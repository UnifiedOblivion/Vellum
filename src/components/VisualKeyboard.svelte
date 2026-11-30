<script lang="ts" module>
  import type { ActionId } from "../lib/keyboard";
  import type { Tone } from "./Keys.svelte";
  export type Binding = { id: ActionId; label: string; keys: string[]; tone: Tone };
</script>

<script lang="ts">
  import { ROWS, DRAWN } from "../lib/keyboard";

  let {
    bindings,
    focus = null,
    held = [],
    capturing = null,
    conflict = false,
    saved = 0,
    size = "lg",
    onpick,
  }: {
    bindings: Binding[];
    /** The action whose keys are lit fully; the others show as a soft tint. */
    focus?: ActionId | null;
    /** Keys held right now while recording a new shortcut. */
    held?: string[];
    /** The action being recorded, which colours the held keys. */
    capturing?: ActionId | null;
    /** The chord just pressed can't be used: shake it in rose. */
    conflict?: boolean;
    /** A timestamp that changes when a chord was saved: the focused keys pop. */
    saved?: number;
    size?: "lg" | "compact";
    /** Clicking a bound key picks the action it belongs to. */
    onpick?: (id: ActionId) => void;
  } = $props();

  // The caps stay pearl and graphite, and so do their rims and corner marks: the shortcuts are
  // told apart by the mark's shape, not by a hue. Only recording a new chord takes the main
  // colour, because that is live.
  const PEARL = "var(--text-rgb)";
  const LIVE = "var(--live-rgb)";

  /** Which actions use each key name. */
  const owners = $derived.by(() => {
    const m = new Map<string, Binding[]>();
    for (const b of bindings) for (const k of b.keys) m.set(k, [...(m.get(k) ?? []), b]);
    return m;
  });
  const focusB = $derived(bindings.find((b) => b.id === focus) ?? null);
  const capB = $derived(bindings.find((b) => b.id === capturing) ?? null);
  /** Bound keys the drawn board has no place for (F13–F24, the number pad, Pause...). */
  const extra = $derived.by(() => {
    const keys = capB ? held : (focusB?.keys ?? []);
    return keys.filter((k) => !DRAWN.has(k));
  });

  function state(name: string | null) {
    if (!name) return { cls: "", rgb: "", tip: "", pips: [] as Tone[] };
    const list = owners.get(name) ?? [];
    if (capB && held.includes(name)) return { cls: conflict ? "held conflict" : "held", rgb: conflict ? "var(--danger-rgb)" : LIVE, tip: "", pips: [] };
    const mine = focusB && list.find((b) => b.id === focusB.id);
    const pips = list.filter((b) => b !== mine).map((b) => b.tone);
    const tip = list.length ? `Used by ${list.map((b) => b.label).join(", ")}` : "";
    if (mine && !capB) return { cls: "bound", rgb: PEARL, tip, pips };
    if (list.length) return { cls: "soft", rgb: PEARL, tip, pips: pips.slice(1) };
    return { cls: "", rgb: "", tip, pips: [] };
  }
</script>

<div class="kb {size}" class:capturing={!!capB} style:--cap-rgb={capB ? LIVE : undefined}>
  <div class="deck">
    {#each ROWS as row, r (r)}
      <div class="kb-row" class:frow={r === 0}>
        {#each row as key (key.id)}
          {#if key.gap}
            <span class="gap" style:grid-column="span {key.span}"></span>
          {:else}
            {@const st = state(key.name)}
            {#key saved && st.cls === "bound" ? saved : 0}
              <button
                type="button"
                class="cap {st.cls}"
                class:inert={!key.name}
                class:pop={saved > 0 && st.cls === "bound"}
                style:grid-column="span {key.span}"
                style:--k-rgb={st.rgb || undefined}
                tabindex={st.cls === "bound" || st.cls === "soft" ? 0 : -1}
                disabled={!key.name}
                title={st.tip || undefined}
                aria-label={key.glyph === "arrow" ? `${key.id} arrow` : key.label}
                onclick={() => {
                  const o = key.name ? owners.get(key.name) : undefined;
                  if (o?.length) onpick?.((o.find((b) => b.id !== focus) ?? o[0]).id);
                }}
              >
                {#if key.glyph === "win"}
                  <svg viewBox="0 0 12 12" fill="currentColor" aria-hidden="true"
                    ><rect x="0.5" y="0.5" width="4.8" height="4.8" rx="0.6" /><rect x="6.7" y="0.5" width="4.8" height="4.8" rx="0.6" /><rect
                      x="0.5"
                      y="6.7"
                      width="4.8"
                      height="4.8"
                      rx="0.6"
                    /><rect x="6.7" y="6.7" width="4.8" height="4.8" rx="0.6" /></svg
                  >
                {:else if key.glyph === "arrow"}
                  <svg viewBox="0 0 10 10" aria-hidden="true" style:transform="rotate({key.rot}deg)"><path d="M5 2.2 8 6.6H2Z" fill="currentColor" /></svg>
                {:else}
                  <span class="lg-label" class:char={key.label.length === 1}>{key.label}</span>
                {/if}
                {#if st.pips.length}
                  <!-- One mark for "another shortcut uses this key too"; the tooltip names them. -->
                  <span class="pips" aria-hidden="true"><i class={st.pips[0]} style:--p-rgb={PEARL}></i></span>
                {/if}
              </button>
            {/key}
          {/if}
        {/each}
      </div>
    {/each}
  </div>
  {#if extra.length}
    <div class="extra">Also: {#each extra as e}<kbd class="key">{e}</kbd>{/each}</div>
  {/if}
</div>

<style>
  /* The chassis: one matte step above the canvas with a hairline rim, holding a recessed deck.
     No drop-shadow blob; it sits in the page like a folio. */
  .kb {
    --h: 38px;
    --fh: 30px;
    --gap: 5px;
    position: relative;
    padding: 10px;
    border-radius: var(--r-xl);
    background: #0e0e10;
    border: 1px solid var(--border);
    box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.04);
    transition:
      border-color 260ms var(--ease-out),
      box-shadow 260ms var(--ease-out);
  }
  .kb.compact {
    --h: clamp(26px, 3.6vh, 32px);
    --fh: clamp(22px, 3vh, 26px);
    --gap: 4px;
    padding: 9px;
  }
  .kb.lg {
    --h: clamp(26px, 4.3vh, 40px);
    --fh: clamp(20px, 3.3vh, 30px);
  }
  /* While recording, the chassis rim takes the action's colour. */
  .kb.capturing {
    border-color: rgb(var(--cap-rgb) / 0.55);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.04),
      0 0 0 3px rgb(var(--cap-rgb) / 0.1);
  }
  .deck {
    display: flex;
    flex-direction: column;
    gap: var(--gap);
    padding: 8px;
    border-radius: 10px;
    background: var(--bg-well);
    box-shadow:
      inset 0 1px 3px rgb(0 0 0 / 0.7),
      inset 0 0 0 1px rgb(255 255 255 / 0.025);
  }
  .kb-row {
    display: grid;
    grid-template-columns: repeat(64, minmax(0, 1fr));
    height: var(--h);
    margin: 0 calc(var(--gap) / -2);
  }
  .kb-row > * {
    margin: 0 calc(var(--gap) / 2);
  }
  .kb-row.frow {
    height: var(--fh);
    margin-bottom: 3px;
  }
  .cap {
    --lip: 3px;
    appearance: none;
    position: relative;
    min-width: 0;
    display: grid;
    place-items: center;
    padding: 0 0 calc(var(--lip) - 1px);
    border-radius: 7px;
    border: 1px solid rgb(255 255 255 / 0.06);
    background: linear-gradient(180deg, #19191c, #141417);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.05),
      inset 0 calc(var(--lip) * -1) 0 #08080a;
    color: #76767f;
    font: 600 11px / 1 var(--face-ui);
    cursor: default;
    transition:
      transform 70ms var(--ease-out),
      background 160ms var(--ease-out),
      border-color 160ms,
      color 160ms,
      box-shadow 160ms var(--ease-out);
  }
  .compact .cap {
    font-size: 10px;
    border-radius: 6px;
  }
  .cap.inert {
    opacity: 0.55;
  }
  .cap svg {
    width: 12px;
    height: 12px;
  }
  .lg-label {
    white-space: nowrap;
    overflow: hidden;
    max-width: 100%;
    padding: 0 3px;
  }
  .lg-label.char {
    font: 600 12px / 1 var(--face-mono);
  }
  .compact .lg-label.char {
    font-size: 11px;
  }
  /* Another shortcut's key: a fine white outline, a step brighter than an unused key. */
  .cap.soft {
    cursor: pointer;
    background: linear-gradient(180deg, #212125, #18181b);
    border-color: rgb(255 255 255 / 0.22);
    color: #d4d4da;
  }
  /* The focused shortcut's keys: matte pearl caps, the brightest thing on the board, held in a
     tight 1px rim of that shortcut's own hue. No glow: light never fogs the deck. */
  .cap.bound {
    cursor: pointer;
    background: linear-gradient(180deg, #f6f6f8, #e2e2e7);
    border-color: #f0f0f3;
    color: var(--text-inv);
    font-weight: 700;
    box-shadow:
      inset 0 1px 0 #fff,
      inset 0 calc(var(--lip) * -1) 0 #b4b4bc,
      0 0 0 1px rgb(var(--k-rgb));
  }
  .cap.soft:hover {
    border-color: rgb(var(--k-rgb) / 0.85);
    color: #fff;
  }
  .cap.bound:hover {
    background: #fff;
  }
  /* A key held down while recording: pressed in, pearl, ringed in the colour being recorded. */
  .cap.held {
    transform: translateY(2px);
    background: linear-gradient(180deg, #ffffff, #e8e8ed);
    border-color: #fff;
    color: var(--text-inv);
    font-weight: 700;
    box-shadow:
      inset 0 1px 0 #fff,
      inset 0 -1px 0 #b4b4bc,
      0 0 0 1px rgb(var(--k-rgb)),
      0 0 0 4px rgb(var(--k-rgb) / 0.16);
    transition-duration: 50ms;
  }
  .cap.held.conflict {
    background: linear-gradient(180deg, rgb(var(--danger-rgb) / 0.75), rgb(var(--danger-rgb) / 0.45));
    border-color: var(--danger);
    color: #fff;
    box-shadow:
      0 0 0 1px var(--danger),
      0 0 0 4px rgb(var(--danger-rgb) / 0.16);
  }
  .cap.held.conflict {
    animation: shake 280ms var(--ease-out) backwards;
  }
  .cap.pop {
    animation: pop 380ms var(--ease-snap) backwards;
  }
  @keyframes shake {
    20% {
      transform: translate(-3px, 2px);
    }
    45% {
      transform: translate(3px, 2px);
    }
    70% {
      transform: translate(-2px, 2px);
    }
  }
  @keyframes pop {
    0% {
      transform: scale(0.94);
      box-shadow: 0 0 0 0 rgb(var(--ok-rgb) / 0.8);
    }
    45% {
      transform: scale(1.08);
      box-shadow: 0 0 0 4px rgb(var(--ok-rgb) / 0.45);
    }
  }
  .pips {
    position: absolute;
    top: 4px;
    right: 4px;
    display: flex;
    gap: 2px;
  }
  /* The corner mark: a crisp pearl chip for the other shortcut that uses this key. On a pearl key
     it gets a dark hairline so it still reads. The five shortcuts are told apart by the mark's
     shape: dictate a square, hands-free an open square, edit a diamond, ask an upright bar,
     paste last a flat bar. */
  .pips i {
    box-sizing: border-box;
    width: 4px;
    height: 4px;
    border-radius: 1px;
    background: rgb(var(--p-rgb));
  }
  .pips i.handsfree {
    width: 5px;
    height: 5px;
    border: 1px solid rgb(var(--p-rgb));
    border-radius: 1px;
    background: transparent;
  }
  .pips i.paste {
    width: 6px;
    height: 2px;
    margin-top: 1px;
  }
  .pips i.edit {
    transform: rotate(45deg);
    border-radius: 0.5px;
  }
  .pips i.ask {
    width: 2px;
    height: 6px;
    margin-top: -1px;
  }
  .cap.bound .pips i {
    box-shadow: 0 0 0 1px rgb(0 0 0 / 0.45);
  }
  /* An open square has no fill to outline: on a pearl key it is drawn in ink instead. */
  .cap.bound .pips i.handsfree {
    border-color: rgb(0 0 0 / 0.62);
    box-shadow: none;
  }
  /* On the short compact board, smaller pips tucked into the corner and the label nudged down,
     so a shared key's dots never touch its name. */
  .compact .pips {
    top: 3px;
    right: 3px;
    gap: 1.5px;
  }
  .compact .pips i {
    width: 3.5px;
    height: 3.5px;
    border-radius: 1px;
  }
  .compact .pips i.handsfree {
    width: 4.5px;
    height: 4.5px;
    border-radius: 1px;
  }
  .compact .pips i.paste {
    width: 5px;
    height: 2px;
  }
  .compact .pips i.ask {
    width: 2px;
    height: 5px;
  }
  .compact .cap:has(.pips) .lg-label {
    transform: translateY(2px);
  }
  .extra {
    position: absolute;
    right: 20px;
    bottom: -14px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 6px 0 10px;
    border-radius: var(--r-md);
    background: var(--bg-menu);
    border: 1px solid rgb(255 255 255 / 0.1);
    box-shadow: var(--bevel-top), var(--shadow-menu);
    color: var(--text-3);
    font-size: var(--t-xs);
  }
  .extra .key {
    height: 18px;
    min-width: 18px;
    font-size: 10px;
    padding: 0 5px;
  }
  @media (forced-colors: active) {
    .cap {
      border: 1px solid CanvasText;
    }
    /* Opted out of the system's own adjustment: it laid a Canvas backplate behind the label, so
       HighlightText sat on Canvas and a focused key's name could not be read. */
    .cap.bound,
    .cap.bound:hover,
    .cap.held {
      forced-color-adjust: none;
      background: Highlight;
      border-color: Highlight;
      box-shadow: none;
      color: HighlightText;
    }
    /* A conflicting chord: system text on Canvas with a heavy dashed edge, never raw rose. */
    .cap.held.conflict {
      background: Canvas;
      border: 2px dashed CanvasText;
      color: CanvasText;
    }
    /* The corner marks keep their shapes in system colours, so a shared key still says so. */
    .pips i {
      background: CanvasText;
      border-color: CanvasText;
      box-shadow: none;
      forced-color-adjust: none;
    }
    .pips i.handsfree {
      background: transparent;
      border-color: CanvasText;
    }
    .cap.bound .pips i {
      background: HighlightText;
      border-color: HighlightText;
      box-shadow: none;
    }
    .cap.bound .pips i.handsfree {
      background: transparent;
      border-color: HighlightText;
    }
  }
</style>
