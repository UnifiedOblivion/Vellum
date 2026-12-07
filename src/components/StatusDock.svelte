<script lang="ts">
  /** The rail's status dock: what Vellum is doing and what it can still spend.
   *
   *  The top is one control, pause/resume: a slim scope of 2px reeds over the state's glyph and
   *  word. The reeds draw the real microphone level while a dictation records (the same envelope
   *  as the overlay pill) in the main colour, a light passes along them while the words are
   *  cleaned up, they settle once in white when the words land, and they flatten to a dotted line
   *  while shortcuts are paused. At rest they are a still voice silhouette that costs nothing.
   *  The bottom is the OpenRouter credit, one hairline row with its gauge along the foot. */
  import { onMount } from "svelte";
  import { on } from "../lib/api";
  import { VoiceEnvelope, restingBars } from "../lib/level";
  import { credit, dollars, runway } from "../lib/credit.svelte";
  import Icon from "./Icon.svelte";
  import Keys from "./Keys.svelte";
  import Signal from "./Signal.svelte";

  type Activity = "ready" | "live" | "writing" | "done";
  let {
    activity,
    paused,
    keys,
    onpause,
    onaccount,
  }: { activity: Activity; paused: boolean; keys: string[]; onpause: () => void; onaccount: () => void } = $props();

  const BARS = 28;
  /** A calm voice silhouette: taller in the middle, never two neighbours alike. */
  const rest = restingBars(BARS, 0.18, 0.42, 0.9);
  /** Live readings swell in the middle and taper to the ends, like the pill. */
  const taper = Array.from({ length: BARS }, (_, i) => 0.5 + 0.5 * Math.sin(((i + 0.5) / BARS) * Math.PI));
  // Hotter than the default: normal speech moves the dock's small scope, not just a shout.
  const env = new VoiceEnvelope({ ceiling: 0.11, curve: 0.56, attack: 0.78, release: 0.68, gate: 0.004 });
  // Raw: each level reading swaps in one new array instead of writing every tracked slot.
  let levels = $state.raw<number[]>(restingBars(BARS));

  const mode = $derived<Activity | "paused">(paused ? "paused" : activity);

  // Each recording starts from the carrier, not from the last one's tail.
  let was: string = "";
  $effect(() => {
    if (mode === "live" && was !== "live") {
      env.reset();
      levels = restingBars(BARS);
    }
    was = mode;
  });

  onMount(() => {
    const un = on<number>("vellum://level", (l) => {
      if (mode !== "live") return;
      const v = env.next(l);
      levels = [...levels.slice(1), v > 0.2 ? v * (0.84 + Math.random() * 0.16) : v];
    });
    return () => void un.then((f) => f());
  });

  function height(i: number): number {
    switch (mode) {
      case "paused":
        return 0.12;
      case "live":
        return Math.max(0.12, levels[i] * taper[i]);
      case "writing":
        return 0.14;
      default:
        return rest[i];
    }
  }

  const word = $derived(
    { paused: "Paused", ready: "Ready", live: "Listening", writing: "Writing", done: "Inserted" }[mode],
  );
  const hint = $derived(
    { paused: "", ready: "", live: "Release to insert", writing: "Cleaning up", done: "" }[mode],
  );

  const shortRunway = $derived.by(() => {
    const m = credit.minutes;
    if (m == null) return "";
    if (m < 1) return "<1m";
    if (m < 120) return `~${Math.round(m)}m`;
    const h = m / 60;
    return `~${h < 10 ? h.toFixed(1) : Math.round(h)}h`;
  });
  const share = $derived(credit.share);
  const fuelTip = $derived.by(() => {
    const parts: string[] = [];
    if (credit.accountRemaining != null) parts.push(`Account ${dollars(credit.accountRemaining)}`);
    if (credit.keyRemaining != null) {
      parts.push(`Key limit ${dollars(credit.keyRemaining)}${credit.keyCap ? ` of ${dollars(credit.keyCap)}` : ""}`);
    }
    if (credit.minutes != null) parts.push(`${runway(credit.minutes)} of dictation left`);
    return parts.length ? parts.join(" · ") : "OpenRouter credit";
  });
</script>

<div class="dock {mode}">
  <button
    class="stage signal-host"
    type="button"
    onclick={onpause}
    disabled={mode === "live" || mode === "writing"}
    title={mode === "live" || mode === "writing" ? undefined : paused ? "Resume shortcuts" : "Pause shortcuts"}
  >
    <span class="scope" aria-hidden="true">
      <span class="reeds">
        {#each { length: BARS } as _, i (i)}<i style:--i={i} style:transform="scaleY({height(i)})"></i>{/each}
      </span>
      <span class="hover-act"><Icon name={paused ? "play" : "pause"} size={11} /></span>
    </span>
    <span class="line">
      <!-- The state's glyph: the voice bars while it waits, listens or writes; a check when the
           words land; a pause sign while shortcuts are off. -->
      <span class="glyph" aria-hidden="true">
        {#if mode === "done"}<Icon name="check" size={14} />
        {:else if mode === "paused"}<Icon name="pause" size={13} />
        {:else}<Signal state={mode} size={15} />{/if}
      </span>
      <span class="word" aria-live="polite">{word}</span>
      {#if mode === "paused"}
        <span class="resume">Resume</span>
      {:else if hint}
        <span class="hint">{hint}</span>
      {:else if mode === "ready"}
        <span class="keys-slot" class:compact={keys.length >= 3}><Keys {keys} size="sm" tone="dictate" /></span>
      {/if}
    </span>
  </button>

  {#if credit.info}
    <button class="fuel {credit.level}" type="button" onclick={onaccount} title={fuelTip}>
      <span class="amount">
        <span class="wallet" aria-hidden="true"><Icon name="wallet" size={13} /></span>
        {#if credit.remaining != null}
          <span class="num">{dollars(credit.remaining)}</span><span class="of">left</span>
          {#if shortRunway}<span class="cap">{shortRunway}</span>{:else if credit.cap}<span class="cap">of {dollars(credit.cap)}</span>{/if}
        {:else}
          <span class="num">{dollars(credit.info.usageMonthly ?? credit.info.usage ?? 0)}</span><span class="of">this month</span>
          <span class="cap">No cap</span>
        {/if}
      </span>
      {#if share != null}
        <span class="gauge" aria-hidden="true"><i style:transform="scaleX({share})"></i></span>
      {/if}
    </button>
  {/if}
</div>

<style>
  /* Unified obsidian instrument dock at the foot of the rail: voice scope + status above a
     1px hairline, balance + flush gauge below. */
  .dock {
    display: flex;
    flex-direction: column;
    border-radius: 10px;
    background: var(--pane);
    border: 1px solid var(--border);
    border-top-color: var(--border-lit);
    overflow: hidden;
  }

  /* ---------- stage: scope + status line, one pause/resume control ---------- */
  .stage {
    appearance: none;
    width: 100%;
    display: grid;
    gap: 7px;
    padding: 8px 9px 8px;
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--text);
    text-align: left;
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .stage:hover:not(:disabled) {
    background: rgb(255 255 255 / 0.032);
  }
  .stage:focus-visible {
    outline-offset: -2px;
  }
  .stage:disabled {
    cursor: default;
  }
  .stage:focus-visible,
  .fuel:focus-visible {
    outline-offset: -2px;
  }

  /* The scope: a recessed slot of 2px reeds. While Vellum listens or writes its rim takes the
     main colour; no glow, no cloud. */
  .scope {
    position: relative;
    height: 22px;
    border-radius: var(--r-sm);
    background: var(--bg-well);
    box-shadow: inset 0 0 0 1px var(--border-subtle);
    overflow: hidden;
    transition: box-shadow var(--dur-panel) var(--ease-std);
  }
  .live .scope,
  .writing .scope {
    box-shadow: inset 0 0 0 1px var(--live-border);
  }
  .reeds {
    position: absolute;
    inset: 0 10px;
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .reeds i {
    width: 2px;
    height: 16px;
    border-radius: 1px;
    background: rgb(255 255 255 / 0.24);
    transform-origin: center;
    transition:
      transform 240ms var(--ease-out),
      background var(--dur-panel);
  }
  .live .reeds i {
    background: linear-gradient(to bottom, var(--live), #f4f4f6 50%, var(--live));
    /* One reading every 46.9 ms (pipeline::TICK): follow it, don't smear it. */
    transition: transform 55ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }
  /* Writing: the reeds lie flat and one razor light travels along them. */
  .writing .reeds i {
    background: rgb(255 255 255 / 0.3);
  }
  .writing .scope::after {
    content: "";
    position: absolute;
    top: 50%;
    left: 0;
    width: 40px;
    height: 2px;
    margin-top: -1px;
    border-radius: 1px;
    background: linear-gradient(90deg, transparent, var(--live-2) 25%, #fff 50%, var(--live-2) 75%, transparent);
    animation: glide 1100ms var(--ease-in-out) infinite;
  }
  @keyframes glide {
    from {
      transform: translateX(-40px);
    }
    to {
      transform: translateX(200px);
    }
  }
  /* The words landed: the reeds settle once, in white. Only transform animates, and the fill is
     backwards, so nothing keeps a layer afterwards. */
  .done .reeds i {
    background: rgb(255 255 255 / 0.7);
    animation: land 480ms var(--ease-out) backwards;
    animation-delay: calc(var(--i) * 12ms);
  }
  .paused .reeds i {
    background: rgb(255 255 255 / 0.16);
  }
  /* Hovering the ready dock ripples the reeds once, left to right: it is a control. */
  .ready .stage:hover .reeds i {
    animation: ripple 560ms var(--ease-out) backwards;
    animation-delay: calc(var(--i) * 14ms);
  }
  @keyframes ripple {
    40% {
      scale: 1 1.5;
    }
  }
  @keyframes land {
    from {
      scale: 1 1.6;
    }
  }

  /* The action the click takes shows on hover, at the scope's end. */
  .hover-act {
    position: absolute;
    top: 50%;
    right: 3px;
    width: 18px;
    height: 16px;
    margin-top: -8px;
    display: grid;
    place-items: center;
    border-radius: 4px;
    background: var(--bg-raised);
    box-shadow: inset 0 0 0 1px var(--border-control);
    color: var(--text);
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease-std);
  }
  .stage:hover:not(:disabled) .hover-act,
  .stage:focus-visible .hover-act {
    opacity: 1;
  }
  /* Paused already shows its Resume pill; a second play sign in the scope would repeat it. */
  .paused .stage .hover-act {
    display: none;
  }

  .line {
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: 22px;
    padding: 0 0 0 3px;
  }
  .glyph {
    width: 15px;
    height: 15px;
    flex: none;
    display: grid;
    place-items: center;
  }
  .paused .glyph {
    color: var(--text-3);
  }
  .word {
    font: 600 var(--t-sm) / 1 var(--face-ui);
    letter-spacing: -0.005em;
  }
  .paused .word {
    color: var(--text-2);
  }
  .hint,
  .resume,
  .keys-slot {
    margin-left: auto;
  }
  .hint {
    color: var(--text-3);
    font: 500 11.5px / 1 var(--face-ui);
    white-space: nowrap;
  }
  .resume {
    height: 20px;
    display: inline-flex;
    align-items: center;
    padding: 0 8px;
    border-radius: 5px;
    background: var(--primary-bg);
    color: var(--text-inv);
    font: 600 11.5px / 1 var(--face-ui);
    transition: background var(--dur-fast);
  }
  .stage:hover .resume {
    background: #fff;
  }
  .keys-slot {
    display: inline-flex;
    min-width: 0;
  }
  /* Three keys (Ctrl Win Shift) still fit the line. */
  .keys-slot.compact :global(.keys) {
    gap: 2px;
  }
  .keys-slot.compact :global(.key) {
    padding: 0 4px 1px;
    font-size: 10px;
  }

  /* ---------- fuel: the credit, one compact instrument strip with a flush gauge ---------- */
  .fuel {
    appearance: none;
    position: relative;
    width: 100%;
    display: block;
    padding: 8px 9px 10px;
    border: 0;
    border-top: 1px solid var(--border-subtle);
    border-radius: 0;
    background: rgb(0 0 0 / 0.22);
    color: var(--text-3);
    text-align: left;
    cursor: pointer;
    overflow: hidden;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .fuel:hover {
    background: rgb(255 255 255 / 0.035);
  }
  .fuel:focus-visible {
    outline-offset: -2px;
  }
  .amount {
    display: flex;
    align-items: baseline;
    gap: 5px;
    font: 500 11.5px / 1 var(--face-ui);
    min-width: 0;
  }
  .wallet {
    display: inline-flex;
    align-self: center;
    margin-right: 1px;
    color: var(--text-3);
    flex: none;
  }
  .fuel.low .wallet {
    color: var(--warn);
  }
  .fuel.out .wallet {
    color: var(--danger);
  }
  .num {
    color: var(--text);
    font: 600 var(--t-sm) / 1 var(--face-ui);
    font-variant-numeric: tabular-nums;
    letter-spacing: -0.015em;
    flex: none;
  }
  .of {
    color: var(--text-3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .cap {
    margin-left: auto;
    flex: none;
    color: var(--text-3);
    font-size: 10.5px;
    font-variant-numeric: tabular-nums;
    transition: color var(--dur-fast);
  }
  .fuel:hover .cap {
    color: var(--text-2);
  }
  .gauge {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 2px;
    background: rgb(255 255 255 / 0.06);
    overflow: hidden;
  }
  .gauge i {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--text-2);
    transform-origin: left;
    transition: transform 700ms var(--ease-out);
  }
  .fuel.low .num {
    color: var(--warn);
  }
  .fuel.low .gauge i {
    background: var(--warn);
  }
  .fuel.out .num {
    color: var(--danger);
  }
  .fuel.out .gauge i {
    background: var(--danger);
  }

  /* reduced motion: states change colour and height without travelling light or ripples; while
     it writes, the reeds breathe slowly so the wait still reads as work */
  :global(:root.calm) .reeds i,
  :global(:root.calm) .writing .scope::after {
    animation: none !important;
  }
  :global(:root.calm) .writing .scope::after {
    display: none;
  }
  :global(:root.calm) .writing .reeds {
    animation: breathe 1800ms ease-in-out infinite !important;
    animation-duration: 1800ms !important;
  }
  @keyframes breathe {
    50% {
      opacity: 0.45;
    }
  }
</style>
