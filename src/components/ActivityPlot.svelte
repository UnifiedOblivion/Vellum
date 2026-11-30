<script lang="ts" module>
  export type Day = { key: string; date: Date; words: number };
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { isCalm } from "../lib/motion";

  /** Words a day as a field of reeds, one per day, with the 7-day average drawn over them.
   *  Monochrome: the reeds brighten from grey toward today's white one (the chart isn't live, so it
   *  doesn't take the main colour; only the moment new words land does, briefly). Above it a
   *  readout that the scrubber drives: today against your usual day at rest, any day under the
   *  pointer or the arrow keys. */
  let {
    days,
    avg,
    ready,
    hasAny,
    note,
    enter,
  }: {
    /** The window to draw, oldest first, today last. */
    days: Day[];
    /** The 7-day average at each of those days. */
    avg: number[];
    /** Stats have arrived (until then only the frame draws). */
    ready: boolean;
    hasAny: boolean;
    /** The line under today's figure. */
    note: string;
    /** Play the entrance (set once, when the data first arrives). */
    enter: boolean;
  } = $props();

  const GUT = 38; // the right gutter holds the y labels
  const TOP = 12; // headroom over the tallest reed for today's node
  const AXIS = 24; // the x labels under the baseline

  let width = $state(480);
  let height = $state(180);
  let hover = $state<number | null>(null);

  const n = $derived(Math.max(1, days.length));
  const last = $derived(n - 1);
  const W = $derived(Math.max(120, width - GUT));
  const B = $derived(Math.max(TOP + 48, height - AXIS));
  const pitch = $derived(W / n);
  // Thin reeds, never wider than 6px: a fortnight reads as fourteen marks, ten weeks as a fine comb.
  const bw = $derived(Math.round(Math.min(6, Math.max(2, pitch * 0.42)) * 2) / 2);
  const cx = (i: number) => (i + 0.5) * pitch;

  /** A clean top for the scale, close over the tallest day, whose halfway line is round too. */
  function nice(v: number) {
    const p = 10 ** Math.floor(Math.log10(v));
    for (const m of [1, 1.2, 1.6, 2, 2.4, 3, 4, 5, 6, 8, 10]) if (m * p >= v) return m * p;
    return 10 * p;
  }
  const top = $derived(nice(Math.max(100, ...days.map((d) => d.words), ...avg)));
  const y = (v: number) => B - (v / top) * (B - TOP);
  const reedH = (v: number) => (v <= 0 ? 2 : Math.max(3, (v / top) * (B - TOP)));
  const tick = (v: number) => (v >= 10_000 ? `${Math.round(v / 1000)}k` : v.toLocaleString());

  /** Where the average leaves the floor: the line starts there (a day before the first words), so
   *  the empty days before it stay a clean row of stubs instead of a line lying on the baseline. */
  const from = $derived(Math.max(0, avg.findIndex((v) => v > 0) - 1));
  /** Monotone cubic through the averages (no overshoot below the floor). */
  const line = $derived.by(() => {
    if (!hasAny || avg.length - from < 2) return "";
    const p = avg.map((v, i) => [cx(i), y(v)] as const).slice(from);
    let d = `M${p[0][0].toFixed(1)} ${p[0][1].toFixed(1)}`;
    for (let i = 0; i < p.length - 1; i++) {
      const [x0, y0] = p[i];
      const [x1, y1] = p[i + 1];
      const prev = p[i - 1] ?? p[i];
      const next = p[i + 2] ?? p[i + 1];
      const t = 0.18;
      const c1y = Math.min(B, Math.max(TOP - 4, y0 + (y1 - prev[1]) * t));
      const c2y = Math.min(B, Math.max(TOP - 4, y1 - (next[1] - y0) * t));
      d += ` C${(x0 + pitch / 3).toFixed(1)} ${c1y.toFixed(1)} ${(x1 - pitch / 3).toFixed(1)} ${c2y.toFixed(1)} ${x1.toFixed(1)} ${y1.toFixed(1)}`;
    }
    return d;
  });
  /** The same curve closed to the baseline: a faint wash behind the reeds. */
  const area = $derived(line ? `${line} L${cx(last).toFixed(1)} ${B} L${cx(from).toFixed(1)} ${B} Z` : "");
  /** Older reeds sit back; the field brightens toward today. */
  const age = (i: number) => (n < 2 ? 1 : 0.42 + 0.5 * Math.pow(i / last, 1.4));

  // Mondays on a short window, month starts on a long one; none so close to "Today" they touch.
  const long = $derived(n > 35);
  const ticks = $derived(
    days
      .map((d, i) => ({ d, i }))
      .filter(({ d, i }) => (long ? d.date.getDate() === 1 : d.date.getDay() === 1) && cx(i) > 18 && cx(i) < cx(last) - 54)
      .map(({ d, i }) => ({
        x: cx(i),
        label: d.date.toLocaleDateString(undefined, long ? { month: "short" } : { day: "numeric", month: "short" }),
      })),
  );

  const fmt = (v: number) => Math.round(v).toLocaleString();
  const dayName = (d: Date) => d.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" });

  // ---------- today's figure counts up when it arrives and when new words land ----------
  const todayWords = $derived(ready ? (days[last]?.words ?? 0) : 0);
  let shown = $state(0);
  $effect(() => {
    const to = todayWords;
    const from = untrack(() => shown);
    if (from === to) return;
    if (isCalm()) {
      shown = to;
      return;
    }
    const t0 = performance.now();
    let raf = 0;
    const step = (t: number) => {
      const k = Math.min(1, (t - t0) / 900);
      shown = from + (to - from) * (1 - Math.pow(1 - k, 4));
      if (k < 1) raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  });

  // ---------- updates morph; a resize doesn't ----------
  // Geometry eases only for a moment after the data changes (a dictation landing), so dragging the
  // window edge never leaves the reeds trailing behind it.
  const signature = $derived(days.map((d) => d.words).join(","));
  let morph = $state(false);
  let landed = $state(false);
  let seen = "";
  let seenToday = -1;
  $effect(() => {
    const sig = signature;
    const today = todayWords;
    if (!ready) return;
    const first = !seen;
    const grew = !first && today > seenToday && seenToday >= 0;
    seen = sig;
    seenToday = today;
    if (first) return;
    morph = true;
    const a = window.setTimeout(() => (morph = false), 760);
    // New words today: a brief pulse of the main colour on today's reed (the one live moment).
    let b = 0;
    if (grew) {
      landed = false;
      requestAnimationFrame(() => (landed = true));
      b = window.setTimeout(() => (landed = false), 1700);
    }
    return () => {
      clearTimeout(a);
      clearTimeout(b);
    };
  });

  // ---------- the scrubber: pointer or arrow keys ----------
  function point(e: PointerEvent) {
    const r = (e.currentTarget as SVGElement).getBoundingClientRect();
    hover = Math.max(0, Math.min(last, Math.floor((e.clientX - r.left) / pitch)));
  }
  function key(e: KeyboardEvent) {
    const at = hover ?? last;
    const to =
      e.key === "ArrowLeft" || e.key === "ArrowDown"
        ? at - 1
        : e.key === "ArrowRight" || e.key === "ArrowUp"
          ? at + 1
          : e.key === "PageUp"
            ? at - 7
            : e.key === "PageDown"
              ? at + 7
              : e.key === "Home"
                ? 0
                : e.key === "End"
                  ? last
                  : null;
    if (to === null) return;
    e.preventDefault();
    hover = Math.max(0, Math.min(last, to));
  }
  const at = $derived(hover ?? last);
  const valueText = $derived(
    days[at] ? `${at === last ? "Today" : dayName(days[at].date)}: ${fmt(days[at].words)} words, 7-day average ${fmt(avg[at] ?? 0)} per day` : "",
  );
</script>

<div class="plot" class:enter class:morph class:landed class:ready>
  <!-- The readout: today at rest, the scrubbed day while you point or arrow through them. -->
  <div class="readout">
    <span class="fig num">{hover === null ? fmt(shown) : fmt(days[hover].words)}</span>
    <span class="what">
      {#if hover === null}
        <b>words today</b>
        <span class="note">{note}</span>
      {:else}
        <b>{hover === last ? "Today" : dayName(days[hover].date)}</b>
        <span class="note num">{fmt(avg[hover] ?? 0)} / day (7-day avg)</span>
      {/if}
    </span>
    {#if ready && hasAny}
      <span class="legend" aria-hidden="true"><i class="k-reed"></i>Words per day<i class="k-line"></i>7-day average</span>
    {/if}
  </div>

  <div
    class="chart"
    bind:clientWidth={width}
    bind:clientHeight={height}
    role="slider"
    tabindex={ready && hasAny ? 0 : -1}
    aria-label="Words per day"
    aria-valuemin={1}
    aria-valuemax={n}
    aria-valuenow={at + 1}
    aria-valuetext={valueText}
    onkeydown={key}
    onfocus={() => (hover = last)}
    onblur={() => (hover = null)}
  >
    <svg {width} {height} viewBox="0 0 {width} {height}" aria-hidden="true">
      <defs>
        <!-- Each reed is lit from above, like the composer's ribbon: pale at the top of the scale,
             graphite at the floor, so a big day carries more light than a quiet one. -->
        <linearGradient id="reed-lit" gradientUnits="userSpaceOnUse" x1="0" y1={TOP} x2="0" y2={B}>
          <stop offset="0" stop-color="#f4f4f6" />
          <stop offset="1" stop-color="#5c5c65" />
        </linearGradient>
        <linearGradient id="trend-wash" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stop-color="#f4f4f6" stop-opacity="0.07" />
          <stop offset="1" stop-color="#f4f4f6" stop-opacity="0" />
        </linearGradient>
      </defs>

      <!-- the scale: two hairlines and the baseline; labels in the gutter -->
      {#if ready && hasAny}
        {#each [top / 2, top] as g (g)}
          <line class="grid" x1="0" x2={W} y1={Math.round(y(g)) + 0.5} y2={Math.round(y(g)) + 0.5} />
          <text class="ylab num" x={width} y={Math.round(y(g)) + 0.5}>{tick(g)}</text>
        {/each}
      {/if}
      <line class="base" x1="0" x2={W} y1={B + 0.5} y2={B + 0.5} />

      {#if hover !== null}
        <line class="cursor" x1={cx(hover)} x2={cx(hover)} y1={TOP - 6} y2={B} />
      {/if}

      {#if ready}
        {#if area}<path class="wash" style:d={`path("${area}")`} />{/if}
        <g class="reeds" fill="url(#reed-lit)">
          {#each days as d, i (d.key)}
            {@const h = reedH(d.words)}
            <rect
              class="reed"
              class:ghost={d.words <= 0}
              class:today={i === last}
              class:on={hover === i}
              x={cx(i) - bw / 2}
              width={bw}
              rx={Math.min(bw / 2, 2)}
              style:y="{B - h}px"
              style:height="{h}px"
              style:fill-opacity={d.words > 0 && i !== last && hover !== i ? age(i) : null}
            />
          {/each}
        </g>

        {#if line}
          <!-- a surface ring under the line keeps it clean where it crosses the reeds -->
          <path class="trend-ring" pathLength="1" style:d={`path("${line}")`} />
          <path class="trend" pathLength="1" style:d={`path("${line}")`} />
          {#if hover !== null}
            <circle class="probe" cx={cx(hover)} cy={y(avg[hover] ?? 0)} r="3.5" />
          {/if}
          {#if landed}<circle class="ripple" style:cx="{cx(last)}px" style:cy="{y(avg[last] ?? 0)}px" r="5" />{/if}
          <circle class="halo" style:cx="{cx(last)}px" style:cy="{y(avg[last] ?? 0)}px" r="8" />
          <circle class="node" style:cx="{cx(last)}px" style:cy="{y(avg[last] ?? 0)}px" r="3.5" />
        {/if}

        {#if !hasAny}
          <text class="hint" x={W / 2} y={TOP + (B - TOP) * 0.55}>Daily word counts appear here, with today on the right.</text>
        {/if}

        {#each ticks as t (t.x)}
          <text class="xlab" x={t.x} y={B + 17}>{t.label}</text>
        {/each}
        <text class="xlab now" x={cx(last)} y={B + 17}>Today</text>
      {/if}

      <rect
        class="hit"
        x="0"
        y="0"
        width={W}
        height={B}
        role="presentation"
        onpointermove={ready && hasAny ? point : undefined}
        onpointerleave={() => (hover = null)}
      />
    </svg>
  </div>
</div>

<style>
  .plot {
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }

  /* ---------- the readout ---------- */
  .readout {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 34px;
  }
  .fig {
    min-width: 2ch;
    font: 650 var(--t-fig) / 1 var(--face-ui);
    letter-spacing: -0.03em;
    color: var(--text);
  }
  .what {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .what b {
    color: var(--text-2);
    font: 550 12.5px / 1.2 var(--face-ui);
  }
  .note {
    overflow: hidden;
    color: var(--text-3);
    font: 450 var(--t-xs) / 1.25 var(--face-ui);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* two marks, so a key: a reed and a stroke, in the chart's own inks */
  .legend {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-left: auto;
    align-self: flex-start;
    padding-top: 3px;
    color: var(--text-3);
    font: 500 11px / 1.2 var(--face-ui);
    white-space: nowrap;
  }
  .k-reed {
    width: 4px;
    height: 10px;
    border-radius: 1.5px;
    background: linear-gradient(#e6e6ea, #6a6a73);
  }
  .k-line {
    width: 12px;
    height: 1.5px;
    margin-left: 6px;
    border-radius: 1px;
    background: rgb(var(--text-rgb) / 0.88);
  }
  @container (max-width: 420px) {
    .legend {
      display: none;
    }
  }

  /* ---------- the chart ---------- */
  .chart {
    position: relative;
    /* taller on a tall window, never so short the scale crowds */
    height: clamp(150px, 21vh, 236px);
    border-radius: 6px;
    outline: none;
  }
  .chart:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 4px;
  }
  svg {
    display: block;
    overflow: visible;
  }
  .grid {
    stroke: var(--border-subtle);
  }
  .base {
    stroke: var(--border);
  }
  .ylab,
  .xlab {
    fill: var(--text-3);
    font: 500 10.5px var(--face-ui);
    letter-spacing: 0.01em;
  }
  .ylab {
    text-anchor: end;
    dominant-baseline: central;
  }
  .xlab {
    text-anchor: middle;
  }
  .xlab.now {
    fill: var(--text-2);
    font-weight: 600;
  }
  .hint {
    fill: var(--text-3);
    font: 500 12.5px var(--face-ui);
    text-anchor: middle;
    dominant-baseline: central;
  }
  .cursor {
    stroke: rgb(var(--accent-rgb) / 0.26);
  }

  /* the reeds: grey ramp at rest, today white, the scrubbed day lit; an empty day is a 2px stub on
     the baseline, so the days still read as slots */
  .reed {
    transition: fill var(--dur-fast) var(--ease-std);
  }
  .reed.ghost {
    fill: rgb(255 255 255 / 0.1);
  }
  .reed.today {
    fill: var(--text);
  }
  .reed.ghost.today {
    fill: rgb(255 255 255 / 0.42);
  }
  .reed.on {
    fill: #fff;
  }
  .reed.ghost.on {
    fill: rgb(255 255 255 / 0.6);
  }
  .wash {
    fill: url(#trend-wash);
  }
  .trend-ring,
  .trend {
    fill: none;
    stroke-linejoin: round;
    stroke-linecap: round;
  }
  .trend-ring {
    stroke: var(--bg-folio);
    stroke-width: 4.5;
  }
  .trend {
    stroke: rgb(var(--text-rgb) / 0.88);
    stroke-width: 1.5;
  }
  .probe {
    fill: var(--bg-folio);
    stroke: var(--text);
    stroke-width: 1.5;
  }
  /* the glow is a soft second circle, not a filter: no extra GPU texture kept alive */
  .halo {
    fill: rgb(var(--accent-rgb) / 0.1);
    stroke: rgb(var(--accent-rgb) / 0.16);
    stroke-width: 1;
  }
  .node {
    fill: var(--text);
    stroke: var(--bg-folio);
    stroke-width: 2;
  }
  .hit {
    fill: transparent;
    cursor: crosshair;
  }
  .ready:not(:has(.trend)) .hit {
    cursor: default;
  }

  /* ---------- entrance: the reeds rise in one wave and the average draws over them ----------
     One clip on one group (its leading edge slants, so each reed comes up from the baseline as the
     wave passes), one dash on the line, then today's node pops. Fill "backwards" only, so nothing
     stays animated or masked once it has played. */
  .enter .reeds,
  .enter .wash {
    animation: reeds-rise 880ms cubic-bezier(0.33, 0, 0.15, 1) 40ms backwards;
  }
  @keyframes reeds-rise {
    from {
      clip-path: polygon(-40% -10%, -40% -10%, 0% 110%, -40% 110%);
    }
    to {
      clip-path: polygon(-40% -10%, 100% -10%, 140% 110%, -40% 110%);
    }
  }
  .enter .trend,
  .enter .trend-ring {
    animation: trend-draw 900ms cubic-bezier(0.33, 0, 0.15, 1) 200ms backwards;
  }
  @keyframes trend-draw {
    from {
      stroke-dasharray: 1 1;
      stroke-dashoffset: 1;
    }
    to {
      stroke-dasharray: 1 1;
      stroke-dashoffset: 0;
    }
  }
  .node,
  .halo,
  .ripple {
    transform-box: fill-box;
    transform-origin: center;
  }
  .enter .node,
  .enter .halo {
    animation: node-pop 480ms var(--ease-tactile) 1020ms backwards;
  }
  @keyframes node-pop {
    from {
      transform: scale(0);
    }
  }

  /* ---------- updates: when a dictation lands, the field eases to its new shape ---------- */
  .morph .reed {
    transition:
      fill var(--dur-fast) var(--ease-std),
      y 620ms var(--ease-out),
      height 620ms var(--ease-out);
  }
  .morph .trend,
  .morph .trend-ring,
  .morph .wash {
    transition: d 620ms var(--ease-out);
  }
  .morph .node,
  .morph .halo {
    transition:
      cx 620ms var(--ease-out),
      cy 620ms var(--ease-out);
  }
  /* new words today: today's reed takes the main colour for a breath and settles white */
  .landed .reed.today {
    animation: reed-land 1600ms var(--ease-out);
  }
  @keyframes reed-land {
    0%,
    30% {
      fill: var(--live-2);
    }
    100% {
      fill: var(--text);
    }
  }
  .ripple {
    fill: none;
    stroke: rgb(var(--live-rgb) / 0.85);
    stroke-width: 1.5;
    animation: ripple 1100ms var(--ease-out) 120ms backwards;
    opacity: 0;
  }
  @keyframes ripple {
    from {
      transform: scale(1);
      opacity: 1;
    }
    to {
      transform: scale(3.2);
      opacity: 0;
    }
  }

  @media (forced-colors: active) {
    .reed,
    .reed.today,
    .node {
      fill: CanvasText;
    }
    .reed.ghost {
      fill: GrayText;
    }
    .trend {
      stroke: CanvasText;
    }
  }
</style>
