<script lang="ts" module>
  /* The Vellum mark, "Dissolve V": the left arm is one solid stroke (the writing); the right
   * arm breaks into violet slats that fragment toward its top (the voice, dissolving into
   * text). Geometry is in a 100-unit box. */
  type Slat = { x: number; y: number; w: number; h: number; k: number; t: number };

  const LEFT = "M8 12 H30 L50 66 V90 H40 Z";
  const RIGHT = "M50 66 L70 12 H92 L60 90 H50 Z";

  /** Rows of slats from the top of the arm down to `until`, solid below it. `gap(t)` is the
   *  space under each row and `cuts(t)` the breaks near the outer edge ([distance in from the
   *  edge, width]); t runs from 1 at the top to 0 at `until`. */
  function slats(step: number, until: number, gap: (t: number) => number, cuts: (t: number) => [number, number][]) {
    const out: Slat[] = [];
    const rows: number[] = [];
    for (let y = 12; y < until; y += step) rows.push(y);
    const solidTop = 12 + rows.length * step;
    // The solid foot assembles first (k = 0), then each row upward.
    out.push({ x: 40, y: solidTop, w: 60, h: 90 - solidTop, k: 0, t: 0 });
    rows.forEach((y, i) => {
      const t = 1 - (y - 12) / (until - 12);
      const h = step - gap(t);
      const xo = 92 - (y - 12) * (32 / 78); // the arm's outer edge at this row
      const breaks = cuts(t)
        .map(([d, w]) => [xo - d, w] as [number, number])
        .sort((a, b) => a[0] - b[0]);
      let x = 40;
      const k = rows.length - i;
      breaks.forEach(([p, w], j) => {
        out.push({ x, y, w: p - x, h, k: k + j * 0.5, t });
        x = p + w;
      });
      out.push({ x, y, w: 100 - x, h, k: k + breaks.length * 0.5, t });
    });
    return out;
  }

  // Fine: the full rhythm, for the intro and anything 48 px and up.
  const FINE = slats(
    7.2,
    62,
    (t) => 1 + 2 * t,
    (t) => [...(t > 0.2 ? [[4, 1.2 + 1.3 * t] as [number, number]] : []), ...(t > 0.5 ? [[9.5, 1 + t] as [number, number]] : [])],
  );
  // Bold: fewer, deeper cuts so the slats still read at sidebar and title-bar sizes.
  const BOLD = slats(
    10.5,
    54,
    (t) => 2.6 + 1.6 * t,
    (t) => (t > 0.3 ? [[5.5, 2.2 + t]] : []),
  );

  let uid = 0;
</script>

<script lang="ts">
  let {
    size = 28,
    mode = "still",
    delay = 0,
    hover = false,
    label,
  }: {
    size?: number;
    /** still: the plain mark. write: assembles once (launch). loop: the slats keep speaking, for waits. */
    mode?: "still" | "write" | "loop";
    delay?: number;
    /** Light the slats in turn while the pointer is over the nearest `.mark-host`. */
    hover?: boolean;
    label?: string;
  } = $props();

  const id = `vm${uid++}`;
  const geo = $derived(size < 48 ? BOLD : FINE);
</script>

<svg
  class="mark {mode}"
  class:hover
  width={size}
  height={size}
  viewBox="0 0 100 100"
  style:--delay="{delay}ms"
  role={label ? "img" : undefined}
  aria-label={label}
  aria-hidden={label ? undefined : "true"}
>
  <defs>
    <clipPath id="{id}c"><path d={RIGHT} /></clipPath>
    <linearGradient id="{id}g" gradientUnits="userSpaceOnUse" x1="0" y1="12" x2="0" y2="90">
      <!-- The mark's slats take the main colour (lib/accent.ts); these fallbacks are the violet. -->
      <stop offset="0" style:stop-color="var(--mark-1, #ab9df5)" />
      <stop offset="0.55" style:stop-color="var(--mark-2, #7a68e0)" />
      <stop offset="1" style:stop-color="var(--mark-3, #6655d2)" />
    </linearGradient>
  </defs>
  <path class="arm" d={LEFT} />
  <g clip-path="url(#{id}c)">
    <g fill="url(#{id}g)">
      {#each geo as s, i (i)}
        <rect class="slat" x={s.x} y={s.y} width={s.w} height={s.h} style:--k={s.k} style:--t={s.t} />
      {/each}
    </g>
    {#if hover}
      <g class="glints" fill="#fff">
        {#each geo as s, i (i)}
          <rect x={s.x} y={s.y} width={s.w} height={s.h} style:--k={s.k} />
        {/each}
      </g>
    {/if}
  </g>
</svg>

<style>
  .mark {
    display: block;
    flex: none;
    overflow: visible;
  }
  .arm {
    fill: var(--text);
  }
  .slat {
    transform-box: fill-box;
  }

  /* write: the solid arm is drawn down to the vertex, then the slats fly in from the right and
     settle, foot first, so the voice assembles into the letter */
  .write .arm {
    animation: arm-in 480ms var(--ease-in-out) backwards;
    animation-delay: var(--delay);
  }
  .write .slat {
    animation: slat-in 560ms var(--ease-out) backwards;
    animation-delay: calc(var(--delay) + 300ms + var(--k) * 42ms);
  }
  @keyframes arm-in {
    from {
      clip-path: inset(0 0 100% 0);
    }
    to {
      clip-path: inset(0 0 0 0);
    }
  }
  @keyframes slat-in {
    from {
      opacity: 0;
      transform: translateX(calc(10px + var(--t) * 22px));
    }
  }

  /* hover: a light runs up the slats once, foot to tip */
  .glints rect {
    opacity: 0;
  }
  :global(.mark-host:hover) .glints rect {
    animation: glint 620ms var(--ease-out) backwards;
    animation-delay: calc(var(--k) * 38ms);
  }
  @keyframes glint {
    35% {
      opacity: 0.55;
    }
    to {
      opacity: 0;
    }
  }

  /* loop: the slats keep speaking while something is worked on */
  .loop .slat {
    animation: speak 1150ms var(--ease-in-out) infinite;
    animation-delay: calc(var(--k) * -120ms);
  }
  @keyframes speak {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.3;
    }
  }

  /* reduced motion (lib/motion.ts sets .calm on <html>) */
  :global(:root.calm) .write .arm,
  :global(:root.calm) .write .slat {
    animation: none;
  }
  :global(:root.calm) .glints {
    display: none;
  }
  /* !important: the global reduced-motion rule would otherwise shrink this to a 1 ms flicker */
  :global(:root.calm) .loop .slat {
    animation: breathe 1600ms ease-in-out infinite !important;
    animation-duration: 1600ms !important;
    animation-delay: 0ms !important;
  }
  @keyframes breathe {
    50% {
      opacity: 0.45;
    }
  }
</style>
