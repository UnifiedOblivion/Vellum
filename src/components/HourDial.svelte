<script lang="ts">
  /** When in the day you dictate: a 24-hour dial of reeds, midnight at the top and noon at the
   *  foot, each reed as long as the words you said in that hour. The busiest hour is white and named
   *  in the middle; the rest step down in grey with their share. Point at a reed or arrow round the
   *  dial to read an hour out. Monochrome, like the rest of Activity. */
  import { clockTime } from "../lib/store.svelte";

  let { hours, ready, enter }: { hours: number[]; ready: boolean; enter: boolean } = $props();

  const R0 = 27; // the face: the reeds start just outside it
  const LEN = 30; // the longest reed
  const HW = 93; // half the view box's width (labels sit outside the bezel)
  const HH = 76; // and half its height

  let hover = $state<number | null>(null);
  let sweeping = $state(false);
  $effect(() => {
    if (enter) sweeping = true;
  });

  const h24 = $derived(Array.from({ length: 24 }, (_, i) => Math.max(0, hours[i] ?? 0)));
  const max = $derived(Math.max(1, ...h24));
  const total = $derived(h24.reduce((a, b) => a + b, 0));
  const peak = $derived(total ? h24.indexOf(Math.max(...h24)) : -1);
  const len = (v: number) => (v <= 0 ? 3 : 5 + (v / max) * (LEN - 5));
  /** Brighter with more words: a grey ramp, the peak in white. */
  const tone = (v: number) => (v <= 0 ? 0.1 : 0.26 + 0.5 * (v / max));

  const at = (h: number) => new Date(2000, 0, 1, h);
  const hourName = (h: number) => clockTime(at(h), false);
  const span = (h: number) => `${hourName(h)} to ${hourName((h + 1) % 24)}`;
  const fmt = (v: number) => Math.round(v).toLocaleString();

  const shown = $derived(hover ?? (peak >= 0 ? peak : null));
  const valueText = $derived(shown === null ? "No dictations yet" : `${span(shown)}: ${fmt(h24[shown])} words`);

  function point(e: PointerEvent) {
    const r = (e.currentTarget as SVGElement).getBoundingClientRect();
    const dx = e.clientX - (r.left + r.width / 2);
    const dy = e.clientY - (r.top + r.height / 2);
    // clockwise from the top, one hour every 15°
    const deg = (Math.atan2(dx, -dy) * 180) / Math.PI;
    hover = Math.round(((deg + 360) % 360) / 15) % 24;
  }
  function key(e: KeyboardEvent) {
    const from = hover ?? (peak >= 0 ? peak : new Date().getHours());
    const d = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (e.key === "Home" || e.key === "End") {
      e.preventDefault();
      hover = e.key === "Home" ? 0 : 23;
      return;
    }
    if (!d) return;
    e.preventDefault();
    hover = (from + d + 24) % 24;
  }
</script>

<figure class="dial">
  <div
    class="face"
    role="slider"
    tabindex={ready && total ? 0 : -1}
    aria-label="Words dictated by hour of day, last 90 days"
    aria-valuemin={0}
    aria-valuemax={23}
    aria-valuenow={shown ?? 0}
    aria-valuetext={valueText}
    onkeydown={key}
    onblur={() => (hover = null)}
  >
    <svg viewBox="{-HW} {-HH} {HW * 2} {HH * 2}" width={HW * 2} height={HH * 2} aria-hidden="true">
      <circle class="rim" r={R0 - 3} />
      <!-- the bezel: a hairline where the longest reed would end, with a tick at each quarter -->
      <circle class="bezel" r={R0 + LEN + 3} />
      {#each [0, 6, 12, 18] as h (h)}
        <rect class="quarter" x="-0.75" width="1.5" y={-(R0 + LEN + 6)} height="5" transform="rotate({h * 15})" />
      {/each}
      {#each [0, 6, 12, 18] as h (h)}
        {@const a = (h * 15 * Math.PI) / 180}
        {@const r = R0 + LEN + (h % 12 === 0 ? 13 : 10)}
        <text
          class="lab"
          class:side={h % 12 !== 0}
          x={Math.sin(a) * r}
          y={-Math.cos(a) * r}
          text-anchor={h === 6 ? "start" : h === 18 ? "end" : "middle"}>{hourName(h)}</text
        >
      {/each}
      {#if ready && shown !== null}
        <text class="mid-1" y="-3">{hourName(shown)}</text>
        <text class="mid-2 num" y="11">{hover === null ? "busiest" : `${fmt(h24[shown])} words`}</text>
      {/if}
      <circle
        class="hit"
        r={R0 + LEN + 4}
        role="presentation"
        onpointermove={ready && total ? point : undefined}
        onpointerleave={() => (hover = null)}
      />
    </svg>
    <!-- the reeds on their own layer, so the entrance's sweep masks them and not the labels -->
    <svg
      class="reeds"
      class:sweep={sweeping}
      onanimationend={(e) => e.target === e.currentTarget && (sweeping = false)}
      viewBox="{-HW} {-HH} {HW * 2} {HH * 2}"
      width={HW * 2}
      height={HH * 2}
      aria-hidden="true"
    >
      <!-- drawn once the numbers arrive, at their lengths, so the sweep alone brings them in -->
      {#each ready ? h24 : [] as v, h (h)}
        {@const l = len(v)}
        <rect
          class="reed"
          class:ghost={v <= 0}
          class:on={hover === h}
          x="-1"
          width="2"
          rx="1"
          style:y="{-(R0 + l)}px"
          style:height="{l}px"
          style:fill-opacity={h === peak || hover === h ? 1 : tone(v)}
          transform="rotate({h * 15})"
        />
      {/each}
    </svg>
  </div>
  <figcaption>By time of day</figcaption>
</figure>

<style>
  .dial {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    margin: 0;
  }
  .face {
    position: relative;
    border-radius: 50%;
    outline: none;
  }
  .reeds {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }
  .face:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -6px;
  }
  svg {
    display: block;
    overflow: visible;
  }
  .rim {
    fill: none;
    stroke: var(--border);
  }
  .bezel {
    fill: none;
    stroke: var(--border-subtle);
  }
  .quarter {
    fill: var(--text-4);
  }
  /* a dictation landing lengthens its hour's reed (the dial never resizes, so geometry can always
     ease) */
  .reed {
    fill: var(--text);
    transition:
      fill-opacity var(--dur-fast) var(--ease-std),
      y 620ms var(--ease-out),
      height 620ms var(--ease-out);
  }
  .reed.ghost {
    fill: #fff;
  }
  .reed.on:not(.ghost) {
    fill: #fff;
  }
  .lab {
    fill: var(--text-3);
    font: 500 10px var(--face-ui);
    dominant-baseline: central;
  }
  .mid-1 {
    fill: var(--text);
    font: 600 12.5px var(--face-ui);
    letter-spacing: -0.01em;
    text-anchor: middle;
  }
  .mid-2 {
    fill: var(--text-3);
    font: 500 10px var(--face-ui);
    text-anchor: middle;
  }
  .hit {
    fill: transparent;
    cursor: crosshair;
  }
  figcaption {
    color: var(--text-3);
    font: 500 11.5px / 1.2 var(--face-ui);
  }

  /* Entrance: the hand sweeps once round the dial from midnight, revealing the reeds clockwise.
     One conic mask on one wrapper, on only while it plays (the class drops at animationend). */
  @property --dial-sweep {
    syntax: "<angle>";
    inherits: false;
    initial-value: 360deg;
  }
  .sweep {
    -webkit-mask-image: conic-gradient(#000 var(--dial-sweep), transparent var(--dial-sweep));
    mask-image: conic-gradient(#000 var(--dial-sweep), transparent var(--dial-sweep));
    animation: dial-sweep 900ms var(--ease-out) 280ms backwards;
  }
  @keyframes dial-sweep {
    from {
      --dial-sweep: 0deg;
    }
    to {
      --dial-sweep: 360deg;
    }
  }
  @media (forced-colors: active) {
    .reed {
      fill: CanvasText;
    }
    .reed.ghost {
      fill: GrayText;
    }
  }
</style>
