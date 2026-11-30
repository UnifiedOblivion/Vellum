<script lang="ts" module>
  /* The five shortcut glyphs: Vellum's house family (20px grid, 1.6 strokes, butt caps, mitred
   * corners, solid slats) drawn in three layers so they can be lit:
   *   body  the silhouette, a faint fill that gives the glyph mass;
   *   line  the structure (strokes, and solid structure), lit from above;
   *   lit   the voice and the text it becomes, the brightest layer.
   * Each layer reads a colour variable (--g-*) and falls back to currentColor, so a glyph drawn
   * outside a well (the overlay pill) is one colour with a fainter body. The lit layer always
   * carries the slats: the mark's own rule, the voice breaking into lines of text.
   *
   * Grid: strokes centred on 3.25, 4.25, 5.75, 6.75, 8.25 or their mirrors about 10, solid
   * edges on multiples of 1.25, as in lib/icons.ts; glyphs symmetric about the centre stay on 10. */
  export type ActionTone = "dictate" | "handsfree" | "edit" | "ask" | "paste";

  /** An arc of a circle centred on (10, 10), between two angles (degrees, clockwise from 3 o'clock). */
  function arc(r: number, from: number, to: number) {
    const p = (a: number) =>
      [10 + r * Math.cos((a * Math.PI) / 180), 10 + r * Math.sin((a * Math.PI) / 180)].map((v) => +v.toFixed(3)).join(" ");
    return `M${p(from)}A${r} ${r} 0 0 1 ${p(to)}`;
  }
  /** Hands-free: two rings of sound either side of the capsule, the voice carrying on unheld. */
  const WAVES = [arc(4.75, 145, 215), arc(4.75, -35, 35), arc(7.75, 150, 210), arc(7.75, -30, 30)].join("");

  let uid = 0;
</script>

<script lang="ts">
  let { action, size = 16 }: { action: ActionTone; size?: number } = $props();
  const id = `ag${uid++}`;
  const line = `url(#${id}l)`;
  const lit = `url(#${id}t)`;
  const clip = `url(#${id}c)`;
</script>

<svg class="glyph" viewBox="0 0 20 20" width={size} height={size} fill="none" stroke-width="1.6" stroke-linecap="butt" stroke-linejoin="miter" aria-hidden="true">
  <defs>
    <!-- Light falls from above: each layer runs from its top colour to its foot colour. -->
    <linearGradient id="{id}l" x1="0" y1="2" x2="0" y2="18" gradientUnits="userSpaceOnUse">
      <stop offset="0" style="stop-color: var(--g-line-a, currentColor)" />
      <stop offset="1" style="stop-color: var(--g-line-b, currentColor)" />
    </linearGradient>
    <linearGradient id="{id}t" x1="0" y1="2" x2="0" y2="18" gradientUnits="userSpaceOnUse">
      <stop offset="0" style="stop-color: var(--g-lit-a, currentColor)" />
      <stop offset="1" style="stop-color: var(--g-lit-b, currentColor)" />
    </linearGradient>
    {#if action === "dictate"}
      <clipPath id="{id}c"><rect x="6.25" y="2.5" width="7.5" height="10" rx="3.75" /></clipPath>
    {:else if action === "handsfree"}
      <clipPath id="{id}c"><rect x="7.5" y="5" width="5" height="10" rx="2.5" /></clipPath>
    {/if}
  </defs>
  {#if action === "dictate"}
    <!-- Dictate: the microphone held on its stand, its capsule the mark's own dissolve: solid
         below, breaking into slats toward the top as the voice turns into text. -->
    <rect class="b" x="6.25" y="2.5" width="7.5" height="10" rx="3.75" />
    <path class="t" fill={lit} clip-path={clip} d="M6.25 2.5h7.5v1.25h-7.5ZM6.25 5h7.5v1.25h-7.5ZM6.25 7.5h7.5v5h-7.5Z" />
    <path class="l" stroke={line} d="M4.25 8.25a5.75 5.75 0 0 0 11.5 0M10 14v2" />
    <path class="lf" fill={line} d="M6.25 15.95h7.5v1.6h-7.5Z" />
  {:else if action === "handsfree"}
    <!-- Hands-free: the same capsule with nothing holding it, sound carrying out either side. -->
    <rect class="b" x="7.5" y="5" width="5" height="10" rx="2.5" />
    <path class="t" fill={lit} clip-path={clip} d="M7.5 5h5v1.25h-5ZM7.5 7.5h5v1.25h-5ZM7.5 10h5v5h-5Z" />
    <path class="l" stroke={line} d={WAVES} />
  {:else if action === "edit"}
    <!-- Edit or write: two lines of text held in a selection, the caret standing at its end; the
         selected words are the lit ones, about to be rewritten. -->
    <path class="b" d="M2.5 6.25h11.25v7.5H2.5Z" />
    <path class="lf" fill={line} d="M2.5 2.45h8.75v1.6H2.5ZM2.5 15.95h6.25v1.6H2.5Z" />
    <path class="t" fill={lit} d="M3.75 7.45h8.75v1.6H3.75ZM3.75 10.95h5v1.6h-5Z" />
    <path class="l" stroke={line} d="M15.75 4.25v11.5M14.25 4.25h3M14.25 15.75h3" />
  {:else if action === "ask"}
    <!-- Ask: a speech bubble whose tail is the mark's V, holding the answer spoken aloud. -->
    <path class="b" d="M3.25 3.25h13.5v10h-5L10 16.75l-1.75-3.5h-5Z" />
    <path class="t" fill={lit} d="M6.2 6.375h1.6v3.75H6.2ZM9.2 5.125h1.6v6.25H9.2ZM12.2 6.375h1.6v3.75h-1.6Z" />
    <path class="l" stroke={line} d="M3.25 3.25h13.5v10h-5L10 16.75l-1.75-3.5h-5Z" />
  {:else}
    <!-- Paste last: your last dictation, two lit lines, drops on the V into the gap in a line. -->
    <path class="b" d="M6.75 8.25 10 14.25l3.25-6Z" />
    <path class="t" fill={lit} d="M6.25 2.45h7.5v1.6h-7.5ZM7.5 4.95h5v1.6h-5Z" />
    <path class="lf" fill={line} d="M2.5 14.95h5v1.6h-5ZM12.5 14.95h5v1.6h-5Z" />
    <path class="l" stroke={line} d="M6.75 8.25 10 14.25l3.25-6" />
  {/if}
</svg>

<style>
  .glyph {
    display: block;
    flex: none;
    overflow: visible;
  }
  .b {
    fill: var(--g-body, currentColor);
    fill-opacity: var(--g-body-alpha, 0.2);
  }
  @media (forced-colors: active) {
    .b {
      fill: none;
    }
    .l {
      stroke: CanvasText;
    }
    .lf,
    .t {
      fill: CanvasText;
    }
  }
</style>
