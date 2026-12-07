<script lang="ts" module>
  export type Day = { key: string; date: Date; words: number };
</script>

<script lang="ts">
  import { stepClip } from "../lib/halftone";
  import { isCalm } from "../lib/motion";

  /** Home's activity horizon. The ridge is the 7-day average, drawn as a halftone landform; under
   *  it each day keeps its own dot, as big as that day's words. Scrub it with the pointer or the
   *  arrow keys to read any day out. Monochrome: nothing here is live, so nothing takes the main
   *  colour except the breath when new words land.
   *
   *  The halftone is six sheets of fixed dots, one for each size of dot, each shown through one
   *  stepped clip: the crest row, the three rows under it, the field below and the bare ground.
   *  No canvas and no bitmap to keep, and only six gradients on the page. (A column element with
   *  five gradients of its own, 180 times over, cost Blink's style heap several megabytes.) */
  let {
    days,
    avg,
    ready,
    hasAny,
    enter,
    onhover,
  }: {
    /** The window to draw, oldest first, today last. */
    days: Day[];
    /** The 7-day average at each of those days. */
    avg: number[];
    /** Stats have arrived (until then only the ground draws). */
    ready: boolean;
    hasAny: boolean;
    /** Play the entrance (set once, when the data first arrives). */
    enter: boolean;
    /** Fired as the pointer or keyboard scrubs across days (null on leave). */
    onhover?: (item: { day: Day; avg: number; isToday: boolean } | null) => void;
  } = $props();

  const PITCH = 5; // the halftone's grid, both ways
  const X0 = 32; // the plot starts at the page's gutter
  const X1 = 84; // and stops short of the right edge: air for today's node, and room for the scale's label beside it
  const DAYS = 16; // the row of day dots
  const AXIS = 22; // the labels under it
  const HEAD = 10; // room over the tallest ridge for the node

  let width = $state(720);
  let height = $state(190);
  let hover = $state<number | null>(null);

  const n = $derived(Math.max(1, days.length));
  const last = $derived(n - 1);
  const plotW = $derived(Math.max(120, width - X0 - X1));
  /** The ridge's floor, and how many rows of dots fit over it. */
  const floor = $derived(Math.max(PITCH * 6, height - DAYS - AXIS));
  const rows = $derived(Math.max(4, Math.floor((floor - HEAD) / PITCH)));
  const X = (i: number) => X0 + (n > 1 ? (plotW * i) / (n - 1) : plotW);

  /** A clean top for the scale, close over the highest average. */
  function nice(v: number) {
    const p = 10 ** Math.floor(Math.log10(v));
    for (const m of [1, 1.2, 1.6, 2, 2.4, 3, 4, 5, 6, 8, 10]) if (m * p >= v) return m * p;
    return 10 * p;
  }
  const top = $derived(nice(Math.max(100, ...avg)));
  const tick = (v: number) => (v >= 10_000 ? `${Math.round(v / 1000)}k` : v.toLocaleString());
  const ridgeY = (i: number) => floor - Math.max(1, Math.round(((avg[i] ?? 0) / top) * rows)) * PITCH;

  /** The ridge, a column every 5px across the whole width: how many dots stand in each. Left of
   *  the first day it eases away; right of today it falls off, so today's node stands on a brow. */
  const cols = $derived.by(() => {
    const count = Math.max(1, Math.floor(width / PITCH));
    const off = (width - count * PITCH) / 2;
    const out: number[] = [];
    for (let k = 0; k < count; k++) {
      if (!ready) {
        out.push(0);
        continue;
      }
      if (!hasAny) {
        // No words yet: a low, quiet rise of ground, the same every time, for them to stand on.
        const x = k * PITCH;
        out.push(Math.max(1, Math.round(rows * (0.2 + 0.1 * Math.sin(x / 120 + 0.6) + 0.055 * Math.sin(x / 47 + 2.1) + 0.03 * Math.sin(x / 19)))));
        continue;
      }
      const u = (off + (k + 0.5) * PITCH - X0) / plotW;
      let v: number;
      if (u < 0) v = (avg[0] ?? 0) * Math.max(0, 1 + u * 2.4);
      else if (u > 1) v = (avg[last] ?? 0) * Math.max(0.2, 1 - (u - 1) * 9);
      else {
        const f = u * last;
        const i = Math.floor(f);
        const t = f - i;
        const s = t * t * (3 - 2 * t); // eased between days, so the ridge has no corners
        v = (avg[i] ?? 0) + ((avg[Math.min(last, i + 1)] ?? 0) - (avg[i] ?? 0)) * s;
      }
      out.push(v <= 0 ? 0 : Math.max(1, Math.round((v / top) * rows)));
    }
    return out;
  });

  /** Where the grid of dots starts: centred in the width, on a whole pixel so the dots stay crisp. */
  const left = $derived(Math.round((width - cols.length * PITCH) / 2));

  /** The six clips, bottom sheet first: the field (the whole of each column), the crest row and
   *  the three rows under it, and the ground (the one row left where the average is nothing).
   *  `under(k)` is the line k rows down from each column's crest, stopping at the floor. */
  const clips = $derived.by(() => {
    const under = (k: number) => cols.map((r) => (r > k ? floor - (r - k) * PITCH : floor));
    const ground = cols.map(() => floor);
    const lines = [under(0), under(1), under(2), under(3), under(4)];
    return [
      stepClip(left, PITCH, cols.map((r) => floor - Math.max(1, r) * PITCH), ground),
      stepClip(left, PITCH, lines[0], lines[1]),
      stepClip(left, PITCH, lines[1], lines[2]),
      stepClip(left, PITCH, lines[2], lines[3]),
      stepClip(left, PITCH, lines[3], lines[4]),
      stepClip(left, PITCH, cols.map((r) => (r === 0 ? floor - PITCH : floor)), ground),
    ];
  });

  /** Each day's dot: as wide as its words, never wide enough to touch its neighbours. */
  const most = $derived(Math.max(1, ...days.map((d) => d.words)));
  const maxDot = $derived(Math.min(7, Math.max(3, plotW / Math.max(1, n - 1) - 1.5)));
  const dot = (w: number) => (w <= 0 ? 2 : Math.round((2.5 + Math.sqrt(w / most) * (maxDot - 2.5)) * 2) / 2);

  // Mondays on a short window, month starts on a long one; none so close to "Today" they touch.
  const long = $derived(n > 35);
  const ticks = $derived(
    days
      .map((d, i) => ({ d, i }))
      .filter(({ d, i }) => (long ? d.date.getDate() === 1 : d.date.getDay() === 1) && X(i) > X0 + 18 && X(i) < X(last) - 54)
      .map(({ d, i }) => ({
        x: X(i),
        label: d.date.toLocaleDateString(undefined, long ? { month: "short" } : { day: "numeric", month: "short" }),
      })),
  );

  const fmt = (v: number) => Math.round(v).toLocaleString();
  const dayName = (d: Date) => d.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" });

  // ---------- a dictation landing ----------
  // The ridge takes its new shape at once (its dots switch; nothing slides). New words today give
  // today's node one breath of the main colour: the one live moment here.
  const signature = $derived(days.map((d) => d.words).join(","));
  const todayWords = $derived(ready ? (days[last]?.words ?? 0) : 0);
  let landed = $state(false);
  let seen = "";
  let seenToday = -1;
  $effect(() => {
    const sig = signature;
    const today = todayWords;
    if (!ready) return;
    const first = !seen;
    const grew = !first && today > seenToday && seenToday >= 0;
    const same = sig === seen;
    seen = sig;
    seenToday = today;
    if (first || same || !grew || isCalm()) return;
    landed = true;
    const b = window.setTimeout(() => (landed = false), 1700);
    return () => clearTimeout(b);
  });

  // ---------- the scrubber: pointer or arrow keys ----------
  function point(e: PointerEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    hover = Math.max(0, Math.min(last, Math.round(((e.clientX - r.left - X0) / plotW) * last)));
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
  const live = $derived(ready && hasAny);
  $effect(() => {
    if (!onhover) return;
    if (hover !== null && live && days[hover]) {
      onhover({ day: days[hover], avg: avg[hover] ?? 0, isToday: hover === last });
    } else {
      onhover(null);
    }
  });
  const valueText = $derived(
    days[at] ? `${at === last ? "Today" : dayName(days[at].date)}: ${fmt(days[at].words)} words, 7-day average ${fmt(avg[at] ?? 0)} per day` : "",
  );
  /** The label over the scrubbed day, kept inside the plot at either end. */
  const probeX = $derived(hover === null ? 0 : Math.max(122, Math.min(width - 122, X(hover))));
  const axisX = $derived(hover === null ? 0 : Math.max(46, Math.min(width - 46, X(hover))));
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div
  class="plot"
  class:enter
  class:landed
  class:live
  bind:clientWidth={width}
  bind:clientHeight={height}
  role="slider"
  tabindex={live ? 0 : -1}
  aria-label="Words per day"
  aria-valuemin={1}
  aria-valuemax={n}
  aria-valuenow={at + 1}
  aria-valuetext={valueText}
  onkeydown={key}
  onfocus={() => (hover = last)}
  onblur={() => (hover = null)}
  onpointermove={live ? point : undefined}
  onpointerleave={() => (hover = null)}
>
  <!-- the scale: one hairline where the top of the ridge would stand, named at the right -->
  {#if live}
    <span class="top-line" style:top="{floor - rows * PITCH}px" aria-hidden="true"></span>
    <span class="top-lab num" style:top="{floor - rows * PITCH}px" aria-hidden="true">{tick(top)} a day</span>
  {/if}

  <div class="ridge" class:ghost={!live} style:height="{floor}px" style:--ox="{left}px" style:--oy="{floor % PITCH}px" aria-hidden="true">
    {#each clips as c, k (k)}<i class="s{k}" style:clip-path={c}></i>{/each}
  </div>

  {#if ready && !hasAny}
    <p class="hint">Daily word counts appear here, with today on the right.</p>
  {/if}

  {#if live}
    <!-- subtle vertical spotlight band that glides via GPU transform as you scrub -->
    <span class="beam" class:show={hover !== null} style:transform="translate3d({X(at)}px, 0, 0)" style:height="{floor + DAYS}px" aria-hidden="true"></span>
    <!-- today: a node on the ridge, a hairline down to its day -->
    <span class="stem" class:dim={hover !== null && hover !== last} style:transform="translateX({X(last)}px)" style:top="{ridgeY(last)}px" style:height="{floor - ridgeY(last) + DAYS / 2}px" aria-hidden="true"></span>
    <span class="node" class:dim={hover !== null && hover !== last} style:transform="translate({X(last)}px, {ridgeY(last)}px)" aria-hidden="true"></span>
    <span class="stem on" class:show={hover !== null && hover !== last} style:transform="translate3d({X(at)}px, 0, 0)" style:top="{ridgeY(at)}px" style:height="{floor - ridgeY(at) + DAYS / 2}px" aria-hidden="true"></span>
    <span class="ring" class:show={hover !== null && hover !== last} style:transform="translate3d({X(at)}px, {ridgeY(at)}px, 0)" aria-hidden="true"></span>
    {#if hover !== null}
      <span class="probe num" style:transform="translate3d({probeX}px, {Math.max(34, ridgeY(hover) - 14)}px, 0) translate(-50%, -100%)" aria-hidden="true">
        <b>{hover === last ? "Today" : dayName(days[hover].date)}</b>{fmt(days[hover].words)} words<span class="sep">·</span>{fmt(avg[hover] ?? 0)}/day avg
      </span>
    {/if}
  {/if}

  <!-- each day's own dot -->
  {#if ready}
    <div class="days" style:top="{floor}px" style:left="{X0}px" style:width="{plotW}px" aria-hidden="true">
      {#each days as d, i (d.key)}
        <i class:none={d.words <= 0} class:today={i === last} class:on={hover === i} style:left="{n > 1 ? (i / (n - 1)) * 100 : 100}%" style:--s="{dot(d.words)}px"></i>
      {/each}
    </div>
    <div class="axis" class:scrubbing={hover !== null} aria-hidden="true">
      {#each ticks as t (t.x)}<span style:left="{t.x}px">{t.label}</span>{/each}
      <span class="now" style:left="{X(last)}px">Today</span>
      {#if hover !== null && days[hover]}
        <span class="axis-pill" style:transform="translate3d({axisX}px, 0, 0) translateX(-50%)">{hover === last ? "Today" : dayName(days[hover].date)}</span>
      {/if}
    </div>
  {/if}
</div>

<style>
  .plot {
    position: relative;
    flex: 1;
    min-height: 132px;
    overflow: hidden;
    outline: none;
    touch-action: pan-y;
  }
  .plot.live {
    cursor: crosshair;
  }
  /* The focus mark sits inside the plot: it runs to the window's edges. */
  .plot:focus-visible::after {
    content: "";
    position: absolute;
    inset: 2px 2px 2px 2px;
    border-radius: var(--r-md);
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
    pointer-events: none;
  }

  /* ---------- the ridge ----------
     Dots on a 5px grid that stands on the floor and is centred in the width, so the rows line up
     across the whole landform. Six sheets share that grid, each one size of dot: the crest dot is
     the largest and brightest, the next three step down, the field under them is quiet, and
     where the average is nothing the ground is one faint dot. Each sheet's clip (set inline)
     shows only its own rows of each column. */
  .ridge {
    --c1: #f4f4f6;
    --c2: rgb(255 255 255 / 0.66);
    --c3: rgb(255 255 255 / 0.46);
    --c4: rgb(255 255 255 / 0.32);
    --c5: rgb(255 255 255 / 0.17);
    --c0: rgb(255 255 255 / 0.14);
    position: absolute;
    left: 0;
    right: 0;
    top: 0;
    pointer-events: none;
  }
  /* A sheet's clip never eases: a transition between two clips of this size builds an object for
     every number in them on every frame (megabytes of heap for one change), and Reduced motion's
     1ms rule would run one on every resize. The ridge takes its new shape at once. */
  .ridge i {
    position: absolute;
    inset: 0;
    background: radial-gradient(circle at 2.5px 2.5px, var(--c) 0 var(--r), transparent calc(var(--r) + 0.45px)) var(--ox, 0) var(--oy, 0) / 5px 5px;
    transition: none;
  }
  /* The field comes first, so it also runs under the four rows above it. */
  .ridge .s0 {
    --c: var(--c5);
    --r: 0.9px;
  }
  .ridge .s1 {
    --c: var(--c1);
    --r: 1.75px;
  }
  .ridge .s2 {
    --c: var(--c2);
    --r: 1.5px;
  }
  .ridge .s3 {
    --c: var(--c3);
    --r: 1.3px;
  }
  .ridge .s4 {
    --c: var(--c4);
    --r: 1.1px;
  }
  .ridge .s5 {
    --c: var(--c0);
    --r: 1.75px;
  }
  /* No words yet: the same land, far off and unlit. */
  .ridge.ghost {
    --c1: rgb(255 255 255 / 0.3);
    --c2: rgb(255 255 255 / 0.2);
    --c3: rgb(255 255 255 / 0.14);
    --c4: rgb(255 255 255 / 0.1);
    --c5: rgb(255 255 255 / 0.06);
  }
  .hint {
    position: absolute;
    left: 0;
    right: 0;
    top: 18%;
    margin: 0;
    color: var(--text-3);
    font: 500 12.5px / 1.4 var(--face-ui);
    text-align: center;
  }
  .top-line {
    position: absolute;
    left: 0;
    right: 0;
    height: 1px;
    background: linear-gradient(90deg, transparent, var(--border-subtle) 12%, var(--border-subtle));
    pointer-events: none;
  }
  .top-lab {
    position: absolute;
    right: 12px;
    padding-top: 4px;
    color: var(--text-3);
    font: 500 10.5px / 1 var(--face-ui);
    letter-spacing: 0.01em;
    pointer-events: none;
  }

  /* ---------- today, and the day under the pointer ---------- */
  .beam,
  .stem,
  .node,
  .ring,
  .probe {
    position: absolute;
    left: 0;
    top: 0;
    pointer-events: none;
  }
  .beam {
    width: 34px;
    margin-left: -17px;
    background: linear-gradient(to bottom, rgb(255 255 255 / 0), rgb(255 255 255 / 0.055) 45%, rgb(255 255 255 / 0.02));
    opacity: 0;
    transition:
      transform 80ms cubic-bezier(0.22, 1, 0.36, 1),
      opacity var(--dur-fast) var(--ease-std);
  }
  .beam.show {
    opacity: 1;
  }
  .stem {
    width: 1px;
    margin-left: -0.5px;
    background: rgb(255 255 255 / 0.3);
    transition: opacity var(--dur-fast) var(--ease-std);
  }
  .stem.dim {
    opacity: 0.4;
  }
  .stem.on {
    background: linear-gradient(to bottom, rgb(255 255 255 / 0.65), rgb(255 255 255 / 0.18));
    opacity: 0;
    transition:
      transform 80ms cubic-bezier(0.22, 1, 0.36, 1),
      opacity var(--dur-fast) var(--ease-std);
  }
  .stem.on.show {
    opacity: 1;
  }
  /* The node is data, so it stays round; its glow is a ring, not a filter. */
  .node {
    width: 7px;
    height: 7px;
    margin: -3.5px 0 0 -3.5px;
    border-radius: 50%;
    background: var(--text);
    box-shadow:
      0 0 0 2px var(--bg-canvas),
      0 0 0 7px rgb(255 255 255 / 0.1);
    transition: opacity var(--dur-fast) var(--ease-std);
  }
  .node.dim {
    opacity: 0.55;
  }
  .ring {
    width: 9px;
    height: 9px;
    margin: -4.5px 0 0 -4.5px;
    border-radius: 50%;
    background: var(--bg-canvas);
    box-shadow:
      inset 0 0 0 2px var(--text),
      0 0 0 4px rgb(255 255 255 / 0.14);
    opacity: 0;
    transition:
      transform 80ms cubic-bezier(0.22, 1, 0.36, 1),
      opacity var(--dur-fast) var(--ease-std);
  }
  .ring.show {
    opacity: 1;
  }
  .probe {
    z-index: 2;
    padding: 6px 10px 6px;
    border-radius: var(--r-md);
    background: #17171c;
    box-shadow:
      inset 0 0 0 1px var(--border-control),
      var(--bevel-top),
      0 10px 24px -8px #000;
    color: var(--text-2);
    font: 500 11.5px / 1.3 var(--face-ui);
    white-space: nowrap;
    transition: transform 80ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .probe b {
    margin-right: 8px;
    color: var(--text);
    font-weight: 600;
  }
  .probe .sep {
    margin: 0 6px;
    color: var(--text-4);
  }

  /* ---------- the days ---------- */
  .days {
    position: absolute;
    height: 16px;
    pointer-events: none;
  }
  .days i {
    position: absolute;
    top: 50%;
    width: var(--s);
    height: var(--s);
    margin: calc(var(--s) / -2) 0 0 calc(var(--s) / -2);
    border-radius: 50%;
    background: rgb(255 255 255 / 0.48);
    transition:
      transform var(--dur-fast) var(--ease-out),
      background var(--dur-fast) var(--ease-std),
      box-shadow var(--dur-fast) var(--ease-std);
  }
  .days i.none {
    background: rgb(255 255 255 / 0.13);
  }
  .days i.today {
    background: var(--text);
  }
  .days i.on {
    background: #fff;
    transform: scale(1.35);
    box-shadow: 0 0 0 3px rgb(255 255 255 / 0.18);
  }
  .axis {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 22px;
    pointer-events: none;
  }
  .axis span {
    position: absolute;
    top: 3px;
    transform: translateX(-50%);
    color: var(--text-3);
    font: 500 10.5px / 1.2 var(--face-ui);
    letter-spacing: 0.01em;
    white-space: nowrap;
    transition: opacity var(--dur-fast) var(--ease-std);
  }
  .axis.scrubbing span:not(.axis-pill) {
    opacity: 0.32;
  }
  .axis .now {
    color: var(--text-2);
    font-weight: 600;
  }
  .axis .axis-pill {
    left: 0;
    top: 1px;
    padding: 2px 7px;
    border-radius: var(--r-xs);
    background: var(--bg-raised);
    box-shadow: inset 0 0 0 1px var(--border-control);
    color: var(--text);
    font-weight: 600;
    transition: transform 80ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  /* ---------- entrance: the land rises in one wave, then today's node lands ----------
     One clip on the ridge, one fade on the row of days; fill "backwards" only, so nothing stays
     clipped or animated once it has played. */
  .enter .ridge:not(.ghost) {
    animation: ridge-rise 900ms cubic-bezier(0.33, 0, 0.15, 1) 40ms backwards;
  }
  @keyframes ridge-rise {
    from {
      clip-path: polygon(-40% -10%, -40% -10%, 0% 110%, -40% 110%);
    }
    to {
      clip-path: polygon(-40% -10%, 100% -10%, 140% 110%, -40% 110%);
    }
  }
  .enter .days {
    animation: days-in 520ms var(--ease-out) 360ms backwards;
  }
  @keyframes days-in {
    from {
      opacity: 0;
    }
  }
  .enter .node,
  .enter .stem:not(.on) {
    animation: node-in 380ms var(--ease-out) 900ms backwards;
  }
  @keyframes node-in {
    from {
      opacity: 0;
    }
  }

  /* ---------- updates: when a dictation lands, the ridge's dots switch to the new shape ----------
     new words today: today's node takes the main colour for a breath and settles white */
  .landed .node {
    animation: node-land 1600ms var(--ease-out);
  }
  @keyframes node-land {
    0%,
    30% {
      background: var(--live-2);
      box-shadow:
        0 0 0 2px var(--bg-canvas),
        0 0 0 9px rgb(var(--live-rgb) / 0.22);
    }
  }

  @media (forced-colors: active) {
    .ridge {
      --c1: CanvasText;
      --c2: CanvasText;
      --c3: CanvasText;
      --c4: CanvasText;
      --c5: GrayText;
      --c0: GrayText;
    }
    .ridge i,
    .days i,
    .node,
    .ring {
      forced-color-adjust: none;
    }
    .days i,
    .node {
      background: CanvasText;
    }
    .days i.none {
      background: GrayText;
    }
    .days i.on {
      background: Highlight;
    }
    .ring {
      background: Canvas;
      box-shadow: inset 0 0 0 1.5px Highlight;
    }
    .stem {
      background: CanvasText;
    }
    .probe {
      border: 1px solid CanvasText;
      box-shadow: none;
    }
  }
</style>
