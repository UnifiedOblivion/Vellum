<script lang="ts">
  /** When you dictate: a grid of dots, a row for each weekday and a column for each hour, every
   *  dot as big as the words said in that hour on that weekday over the last twelve weeks. The
   *  busiest hour is named under it; point at a dot, or move through the grid with the arrow
   *  keys, to read any hour out. Monochrome, drawn once as five paths (one per dot size). */
  import { clockTime } from "../lib/store.svelte";

  let {
    cells,
    ready,
    enter,
  }: {
    /** [yyyy-mm-dd, hour of the local day, words] for each hour that has words. */
    cells: [string, number, number][];
    ready: boolean;
    enter: boolean;
  } = $props();

  const P = 12; // the grid's pitch
  const L = 30; // room on the left for the weekday names
  const T = 3;
  const W = L + 24 * P;
  const H = T + 7 * P + 15; // the hour labels under the rows
  const RADII = [0.9, 1.6, 2.4, 3.2, 4.1];

  /** Monday first: a working week reads left to right, top to bottom. */
  const DAYS = Array.from({ length: 7 }, (_, i) => new Date(2024, 0, 1 + i));
  const short = (d: number) => DAYS[d].toLocaleDateString(undefined, { weekday: "short" });
  const full = (d: number) => DAYS[d].toLocaleDateString(undefined, { weekday: "long" });

  /** Words by weekday (Monday first) and hour. */
  const grid = $derived.by(() => {
    const m = Array.from({ length: 7 }, () => Array<number>(24).fill(0));
    for (const [key, hour, words] of cells) {
      const [y, mo, d] = key.split("-").map(Number);
      const day = (new Date(y, mo - 1, d).getDay() + 6) % 7;
      if (hour >= 0 && hour < 24 && words > 0) m[day][hour] += words;
    }
    return m;
  });
  const max = $derived(Math.max(1, ...grid.flat()));
  const total = $derived(grid.flat().reduce((a, b) => a + b, 0));
  const peak = $derived.by(() => {
    if (!total) return null;
    let best = { d: 0, h: 0, v: -1 };
    grid.forEach((row, d) => row.forEach((v, h) => v > best.v && (best = { d, h, v })));
    return best;
  });
  const level = (v: number) => (v <= 0 ? 0 : Math.min(4, 1 + Math.floor((v / max) * 3.999)));
  const cx = (h: number) => L + (h + 0.5) * P;
  const cy = (d: number) => T + (d + 0.5) * P;
  const circle = (x: number, y: number, r: number) => `M${x - r} ${y}a${r} ${r} 0 1 0 ${r * 2} 0a${r} ${r} 0 1 0 ${-r * 2} 0`;
  /** One path per dot size. */
  const paths = $derived(
    RADII.map((r, lv) => {
      let d = "";
      grid.forEach((row, day) =>
        row.forEach((v, h) => {
          if (level(v) === lv) d += circle(cx(h), cy(day), r);
        }),
      );
      return d;
    }),
  );

  const hourName = (h: number) => clockTime(new Date(2000, 0, 1, h), false);
  const span = (h: number) => `${hourName(h)} to ${hourName((h + 1) % 24)}`;
  const fmt = (v: number) => Math.round(v).toLocaleString();

  let hover = $state<{ d: number; h: number } | null>(null);
  const shown = $derived(hover ?? (peak ? { d: peak.d, h: peak.h } : null));
  const valueText = $derived(shown ? `${full(shown.d)}, ${span(shown.h)}: ${fmt(grid[shown.d][shown.h])} words` : "No dictations yet");

  function point(e: PointerEvent) {
    const r = (e.currentTarget as SVGElement).getBoundingClientRect();
    const k = W / r.width;
    const h = Math.floor(((e.clientX - r.left) * k - L) / P);
    const d = Math.floor(((e.clientY - r.top) * k - T) / P);
    hover = h >= 0 && h < 24 && d >= 0 && d < 7 ? { d, h } : null;
  }
  function key(e: KeyboardEvent) {
    const from = hover ?? (peak ? { d: peak.d, h: peak.h } : { d: 0, h: new Date().getHours() });
    const step: Record<string, [number, number]> = { ArrowRight: [0, 1], ArrowLeft: [0, -1], ArrowDown: [1, 0], ArrowUp: [-1, 0] };
    if (e.key === "Home" || e.key === "End") {
      e.preventDefault();
      hover = { d: from.d, h: e.key === "Home" ? 0 : 23 };
      return;
    }
    const s = step[e.key];
    if (!s) return;
    e.preventDefault();
    hover = { d: (from.d + s[0] + 7) % 7, h: (from.h + s[1] + 24) % 24 };
  }
  const live = $derived(ready && total > 0);
</script>

<figure class="hours" class:enter={enter && live}>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div
    class="face"
    role="slider"
    tabindex={live ? 0 : -1}
    aria-label="Words dictated by weekday and hour, last 12 weeks"
    aria-valuemin={0}
    aria-valuemax={23}
    aria-valuenow={shown?.h ?? 0}
    aria-valuetext={valueText}
    onkeydown={key}
    onblur={() => (hover = null)}
  >
    <svg viewBox="0 0 {W} {H}" aria-hidden="true" role="presentation" onpointermove={live ? point : undefined} onpointerleave={() => (hover = null)}>
      {#if live && hover}
        <rect class="band" x={L} y={T + hover.d * P} width={24 * P} height={P} rx="3" />
        <rect class="band" x={L + hover.h * P} y={T} width={P} height={7 * P} rx="3" />
      {/if}
      {#each DAYS as _, d (d)}
        <text class="lab" class:on={shown?.d === d && hover !== null} x={L - 9} y={cy(d)} text-anchor="end">{short(d)}</text>
      {/each}
      {#each [0, 6, 12, 18] as h (h)}
        <text class="lab hour" class:on={hover?.h === h} x={cx(h)} y={H - 3} text-anchor="middle">{hourName(h)}</text>
      {/each}
      <g class="dots">
        {#each paths as d, lv (lv)}
          {#if d}<path class="l{lv}" {d} />{/if}
        {/each}
      </g>
      {#if live && shown}
        <circle class="mark" class:peak={hover === null} cx={cx(shown.h)} cy={cy(shown.d)} r="5.4" />
      {/if}
    </svg>
  </div>
  <figcaption class="num">
    {#if !ready}
      &nbsp;
    {:else if !total}
      The hours you dictate in appear here.
    {:else if hover}
      <b>{short(hover.d)}, {span(hover.h)}</b>{fmt(grid[hover.d][hover.h])} words
    {:else if peak}
      <b>Busiest</b>{full(peak.d)}s, {hourName(peak.h)}
    {/if}
  </figcaption>
</figure>

<style>
  .hours {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    margin: 0;
  }
  .face {
    border-radius: var(--r-md);
    outline: none;
  }
  .face:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 4px;
  }
  svg {
    display: block;
    width: 100%;
    max-width: 520px;
    height: auto;
    overflow: visible;
  }
  .band {
    fill: rgb(255 255 255 / 0.045);
    pointer-events: none;
  }
  .lab {
    fill: var(--text-3);
    font: 500 8.5px var(--face-ui);
    letter-spacing: 0.01em;
    dominant-baseline: central;
    transition: fill var(--dur-fast) var(--ease-std);
  }
  .lab.hour {
    dominant-baseline: auto;
  }
  .lab.on {
    fill: var(--text);
  }
  /* The dots: a grey ramp by size, the fullest hours in white. */
  .l0 {
    fill: rgb(255 255 255 / 0.13);
  }
  .l1 {
    fill: rgb(255 255 255 / 0.34);
  }
  .l2 {
    fill: rgb(255 255 255 / 0.52);
  }
  .l3 {
    fill: rgb(255 255 255 / 0.74);
  }
  .l4 {
    fill: var(--text);
  }
  /* The hour being read out: a pearl ring round its dot. */
  .mark {
    fill: none;
    stroke: var(--text);
    stroke-width: 1;
  }
  .mark.peak {
    stroke: rgb(255 255 255 / 0.4);
  }
  figcaption {
    min-height: 16px;
    padding-left: calc(30 / 318 * min(100%, 520px));
    color: var(--text-3);
    font: 450 var(--t-xs) / 1.3 var(--face-ui);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  figcaption b {
    margin-right: 8px;
    color: var(--text-2);
    font-weight: 560;
  }

  /* entrance: the grid fades up once; nothing stays animated */
  .enter .dots {
    animation: dots-in 520ms var(--ease-out) 80ms backwards;
  }
  @keyframes dots-in {
    from {
      opacity: 0;
    }
  }

  @media (forced-colors: active) {
    .l1,
    .l2,
    .l3,
    .l4 {
      fill: CanvasText;
    }
    .l0 {
      fill: GrayText;
    }
    .mark {
      stroke: Highlight;
    }
  }
</style>
