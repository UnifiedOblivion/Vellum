<script lang="ts">
  import Icon from "./Icon.svelte";
  import ActionWell from "./ActionWell.svelte";
  import Keys, { TONE } from "./Keys.svelte";
  import { store } from "../lib/store.svelte";
  import { capture, ACTION_LABEL } from "../lib/capture.svelte";
  import { DEFAULTS, sameChord, type ActionId } from "../lib/keyboard";

  let {
    action,
    blurb,
    big = false,
    focused = false,
    onfocus,
  }: { action: ActionId; blurb: string; big?: boolean; focused?: boolean; onfocus?: (a: ActionId) => void } = $props();

  const keys = $derived(store.settings![action].keys);
  const live = $derived(capture.action === action);
  const shown = $derived(live && capture.chord.length ? capture.chord : keys);
  const custom = $derived(!sameChord(keys, DEFAULTS[action]));
  const justSaved = $derived(capture.savedAction === action && Date.now() - capture.savedAt < 1600);
  let tick = $state(0);
  $effect(() => {
    // Let the "Saved" chip expire without polling: one timer per save.
    if (capture.savedAction !== action || !capture.savedAt) return;
    const t = setTimeout(() => (tick = capture.savedAt), 1650);
    return () => clearTimeout(t);
  });
  const showSaved = $derived(justSaved && tick !== capture.savedAt);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="card"
  class:big
  class:focused
  class:live
  class:bad={live && !!capture.problem}
  style:--k-rgb={live ? "var(--live-rgb)" : "var(--accent-rgb)"}
  onpointerenter={() => onfocus?.(action)}
  onfocusin={() => onfocus?.(action)}
>
  <div class="top">
    <ActionWell tone={TONE[action]} size={big ? 44 : 36} glyph={big ? 22 : 18} on={focused || live} {live} saved={showSaved} />
    <div class="what">
      <div class="name">{ACTION_LABEL[action]}</div>
      <div class="blurb">{blurb}</div>
    </div>
    {#if showSaved}<span class="tag ok saved"><Icon name="check" size={12} />Saved</span>{/if}
  </div>
  {#if live && capture.problem}
    <div class="problem" role="alert"><Icon name="alert" size={13} />{capture.problem} Try another.</div>
  {/if}
  <!-- The bar along the foot: the chord on the left, what you can do with it on the right. -->
  <div class="foot">
    <div class="chord" aria-live="polite">
      {#if live && !capture.chord.length}
        <span class="ghosts" aria-hidden="true"><i></i><i></i><i></i></span>
        <span class="ask">Press keys, then release</span>
      {:else if shown.length}
        <Keys keys={shown} size={big ? "lg" : "md"} tone={TONE[action]} down={live ? capture.held : []} plus />
      {:else}
        <span class="ask">Not set</span>
      {/if}
    </div>
    <div class="actions">
      {#if live}
        <button class="btn sm quiet" onclick={() => capture.cancel()} title="Stop recording" data-tip-keys="Esc">Cancel</button>
      {:else}
        <button class="btn sm" onclick={() => capture.begin(action)} title="Change shortcut" data-tip-desc="Press your chosen keys together, then release. Press Esc to cancel.">
          <Icon name="keyboard" size={14} />Change
        </button>
        {#if custom}
          <button class="btn sm quiet" onclick={() => capture.reset(action)} title="Reset to default" data-tip-keys={DEFAULTS[action].join("+")}>Reset</button>
        {/if}
      {/if}
    </div>
  </div>
</div>

<style>
  /* A folio like any other at rest; the shortcut's own hue arrives only on its well, and as a
     whisper on the rim and the top edge while the card is the one in focus. */
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px 16px 0;
    border-radius: var(--r-lg);
    background: var(--bg-folio);
    border: 1px solid var(--border);
    border-top-color: var(--border-lit);
    transition:
      border-color var(--dur-std) var(--ease-std),
      box-shadow 260ms var(--ease-out),
      background-color var(--dur-std) var(--ease-std);
    min-width: 0;
  }
  .card.focused {
    border-color: rgb(var(--k-rgb) / 0.38);
    background-image: linear-gradient(180deg, rgb(var(--k-rgb) / 0.045), transparent 46%);
    box-shadow: inset 0 1px 0 rgb(var(--k-rgb) / 0.16);
  }
  .card.live {
    border-color: rgb(var(--k-rgb) / 0.75);
    background-image: linear-gradient(180deg, rgb(var(--k-rgb) / 0.08), transparent 60%);
    box-shadow:
      inset 0 1px 0 rgb(var(--k-rgb) / 0.2),
      0 0 0 3px rgb(var(--k-rgb) / 0.12);
  }
  .card.bad {
    border-color: rgb(var(--danger-rgb) / 0.75);
    background-image: none;
    box-shadow: 0 0 0 3px rgb(var(--danger-rgb) / 0.12);
  }
  .top {
    display: flex;
    gap: 12px;
    align-items: flex-start;
  }
  .what {
    min-width: 0;
    flex: 1;
    padding-top: 1px;
  }
  .name {
    font: 600 var(--t-md) / 1.3 var(--face-ui);
    letter-spacing: -0.01em;
    color: var(--text);
  }
  .big .name {
    font-size: 15px;
  }
  .blurb {
    margin-top: 2px;
    color: var(--text-3);
    font: 450 12.5px / 1.45 var(--face-ui);
    text-wrap: pretty;
  }
  .saved {
    animation: saved-in 320ms var(--ease-snap) backwards;
  }
  @keyframes saved-in {
    from {
      opacity: 0;
      transform: scale(0.8);
    }
  }
  /* The foot bar runs edge to edge over a hairline. It only wraps when the card is too narrow to
     hold a three-key chord and both buttons on one line (never in Shortcuts' two columns). */
  .foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px 10px;
    flex-wrap: wrap;
    margin: auto -16px 0;
    padding: 9px 12px 9px 16px;
    border-top: 1px solid var(--border-subtle);
  }
  .chord {
    min-height: 28px;
    display: flex;
    align-items: center;
    gap: 10px;
    white-space: nowrap;
  }
  /* Recording: the prompt may take two lines, so Cancel keeps its place at the right. */
  .live .chord {
    flex: 1 1 0;
    min-width: 0;
    white-space: normal;
  }
  .live .ask {
    line-height: 1.25;
  }
  .big .chord {
    min-height: 44px;
  }
  .ask {
    color: rgb(var(--k-rgb));
    font: 500 var(--t-sm) / 1 var(--face-ui);
  }
  .ghosts {
    display: inline-flex;
    gap: 4px;
  }
  .ghosts i {
    width: 26px;
    height: 28px;
    border-radius: 7px;
    border: 1px dashed rgb(var(--k-rgb) / 0.75);
    background: rgb(var(--k-rgb) / 0.08);
    animation: wait 1500ms var(--ease-in-out) infinite;
  }
  .ghosts i:nth-child(2) {
    width: 34px;
    animation-delay: 180ms;
  }
  .ghosts i:nth-child(3) {
    animation-delay: 360ms;
  }
  @keyframes wait {
    0%,
    100% {
      opacity: 0.35;
    }
    40% {
      opacity: 1;
    }
  }
  :global(:root.calm) .ghosts i {
    animation-duration: 1800ms !important;
    animation-delay: 0ms !important;
  }
  .problem {
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--danger);
    font-size: var(--t-xs);
    margin: -2px 0 0;
  }
  .actions {
    display: flex;
    gap: 4px;
    margin-left: auto;
  }
</style>
