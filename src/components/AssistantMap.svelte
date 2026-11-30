<script lang="ts">
  /* How the assistant works, as one diagram: you ask (with what's on screen and anything you
   * circle), Vellum picks the tools it needs, asks before changing anything, and answers out loud.
   * The links draw themselves once on arrival; hovering a tool lights its link. It sits inside the
   * Assistant page's "How the assistant works" disclosure, so it draws no frame of its own. */
  import Icon from "./Icon.svelte";
  import Mark from "./Mark.svelte";
  import Keys from "./Keys.svelte";
  import type { IconName } from "../lib/icons";

  let { keys }: { keys: string[] } = $props();

  const TOOLS: { icon: IconName; name: string; line: string }[] = [
    { icon: "search", name: "Research", line: "Cited reports in Notes" },
    { icon: "window", name: "PC and apps", line: "Settings, windows, apps" },
    { icon: "alarm", name: "Reminders", line: "Timers, alarms, schedules" },
    { icon: "calendar", name: "Calendar", line: "Events and scheduling" },
    { icon: "note", name: "Notes and memory", line: "Notes and saved facts" },
    { icon: "plug", name: "Connectors", line: "Linked external services" },
  ];
  let hot = $state(-1);
  const ROW = 44;
  const H = TOOLS.length * ROW;
  const path = (i: number) => {
    const y = i * ROW + ROW / 2;
    return `M0 ${H / 2} C 48 ${H / 2}, 52 ${y}, 100 ${y}`;
  };
</script>

<figure class="map" aria-label="How the assistant works">
  <div class="col ask">
    <span class="lab">You</span>
    <b>Hold and ask</b>
    <Keys {keys} size="sm" tone="ask" />
    <ul>
      <li><Icon name="eye" size={13} />Sees your active window</li>
      <li><Icon name="pencil" size={13} />Anything you circle</li>
      <li><Icon name="repeat" size={13} />Follow up within a minute</li>
    </ul>
  </div>
  <svg class="link-in" viewBox="0 0 60 10" preserveAspectRatio="none" aria-hidden="true"><path d="M0 5H60" pathLength="100" /></svg>
  <div class="col core">
    <span class="core-mark"><Mark size={28} mode="still" /></span>
    <b>Vellum</b>
    <span>Selects the right tools</span>
    <span class="guard"><Icon name="shield" size={12} />Confirms sensitive actions</span>
  </div>
  <svg class="fan" viewBox="0 0 100 {H}" preserveAspectRatio="none" style:height="{H}px" aria-hidden="true">
    {#each TOOLS as _, i}<path d={path(i)} pathLength="100" class:hot={hot === i} style:--i={i} />{/each}
  </svg>
  <ul class="tools" style:height="{H}px">
    {#each TOOLS as t, i (t.name)}
      <li style:height="{ROW}px" onpointerenter={() => (hot = i)} onpointerleave={() => (hot = -1)} class:hot={hot === i}>
        <span class="t-ico"><Icon name={t.icon} size={14} /></span>
        <span class="t-txt"><b>{t.name}</b><small>{t.line}</small></span>
      </li>
    {/each}
  </ul>
  <div class="col out">
    <span class="lab">Answer</span>
    <span class="voice" aria-hidden="true">{#each [5, 9, 14, 8, 12, 6, 10] as h, i}<i style:height="{h}px" style:--i={i}></i>{/each}</span>
    <b>Spoken</b>
    <span>And shown on the overlay card.</span>
  </div>
</figure>

<style>
  .map {
    margin: 0;
    display: grid;
    grid-template-columns: minmax(140px, 1fr) 24px minmax(160px, 1fr) 44px minmax(170px, 1.2fr) minmax(108px, 0.78fr);
    align-items: center;
    padding: 18px 20px 20px;
    overflow: hidden;
  }
  .col {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  .col b {
    font: 600 var(--t-md) / 1.2 var(--face-ui);
    letter-spacing: -0.01em;
    color: var(--text);
  }
  .col > span:not(.lab):not(.guard):not(.core-mark):not(.voice) {
    color: var(--text-3);
    font-size: var(--t-xs);
    line-height: 1.4;
  }
  /* a plain label: no brackets, no square */
  .lab {
    font: 500 var(--t-2xs) / 1.2 var(--face-ui);
    letter-spacing: 0.01em;
    color: var(--text-3);
  }
  .ask ul {
    list-style: none;
    margin: 6px 0 0;
    padding: 0;
    display: grid;
    gap: 5px;
  }
  .ask li {
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--text-3);
    font-size: var(--t-xs);
  }
  /* The hub: one step of light and a hairline, no glow. */
  .core {
    align-items: center;
    text-align: center;
    padding: 14px 8px 12px;
    border-radius: var(--r-lg);
    background: var(--bg-surface);
    border: 1px solid var(--border-control);
    box-shadow: var(--bevel-top);
  }
  .core-mark {
    display: grid;
    margin-bottom: 2px;
  }
  .guard {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-top: 4px;
    color: var(--text-2);
    font: 500 11.5px / 1 var(--face-ui);
  }
  svg path {
    fill: none;
    stroke: rgb(255 255 255 / 0.18);
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
    stroke-dasharray: 100;
    animation: draw 900ms var(--ease-out) backwards;
    animation-delay: calc(240ms + var(--i, 0) * 60ms);
    transition: stroke var(--dur-std) var(--ease-std);
  }
  svg path.hot {
    stroke: rgb(255 255 255 / 0.9);
  }
  .link-in {
    width: 100%;
    height: 10px;
  }
  .fan {
    width: 100%;
  }
  @keyframes draw {
    from {
      stroke-dashoffset: 100;
    }
  }
  .tools {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
  }
  .tools li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 8px;
    border-radius: var(--r-md);
    transition: background var(--dur-fast) var(--ease-std);
  }
  .tools li.hot {
    background: rgb(255 255 255 / 0.04);
  }
  .t-ico {
    width: 28px;
    height: 28px;
    flex: none;
    display: grid;
    place-items: center;
    border-radius: 7px;
    border: 1px solid var(--border);
    color: var(--text-2);
    transition:
      background var(--dur-std) var(--ease-std),
      border-color var(--dur-std) var(--ease-std),
      color var(--dur-std) var(--ease-std);
  }
  .hot .t-ico {
    background: var(--primary-bg);
    border-color: transparent;
    color: var(--text-inv);
  }
  .t-txt {
    min-width: 0;
  }
  .t-txt b {
    display: block;
    font-weight: 600;
    font-size: var(--t-sm);
    white-space: nowrap;
  }
  .t-txt small {
    display: block;
    color: var(--text-3);
    font-size: var(--t-xs);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .out {
    padding-left: 16px;
    border-left: 1px solid var(--border-subtle);
    margin-left: 8px;
  }
  /* the answer as a still voice: 2px reeds, the same as every voice in Vellum */
  .voice {
    display: flex;
    align-items: center;
    gap: 2px;
    height: 16px;
  }
  .voice i {
    width: 2px;
    border-radius: 1px;
    background: var(--text-2);
  }
  /* Narrow windows (or 125–150% scaling): the answer moves to a row under the diagram. */
  @media (max-width: 1080px) {
    .map {
      grid-template-columns: minmax(124px, 1fr) 20px minmax(150px, 1fr) 36px minmax(168px, 1.3fr);
    }
    .out {
      grid-column: 1 / -1;
      flex-direction: row;
      align-items: center;
      gap: 12px;
      margin: 14px 0 0;
      padding: 14px 0 0;
      border-left: 0;
      border-top: 1px solid var(--border-subtle);
    }
  }
  @media (forced-colors: active) {
    .core,
    .t-ico {
      border: 1px solid CanvasText;
    }
    svg path {
      stroke: CanvasText;
    }
  }
</style>
