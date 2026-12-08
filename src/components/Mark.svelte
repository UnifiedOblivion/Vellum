<script lang="ts" module>
  /* The Vellum mark, "Parchment Wisp": a living domed parchment-scroll companion whose right edge
   * dissolves into OblivionForge horizontal acoustic slats and floating dashes. Drawn in a clean
   * 100×100 coordinate box with two scale-tuned LODs (FINE for 48px+ heroes, BOLD for 12–47px UI
   * chrome) so the curl, eyes, and rightward dissolve read crisply at every size. */

  type Dash = { x: number; y: number; w: number; h: number; r: number; k: number };

  // Full Option 2 silhouette (48px+): smooth domed head, soft scroll cheek flare, and 4 carved
  // OblivionForge rightward dissolve bars meeting the curved underside cleanly.
  const BODY_FINE =
    "M 21 72 C 23 64, 23 54, 23.5 46 C 24.5 27, 36.5 17, 51 17 C 63 17, 71.5 23, 74.5 31 " +
    "C 75.3 33, 73.9 34.8, 71.6 34.8 L 64.5 34.8 C 61.9 34.8, 61.9 39.0, 64.5 39.0 " +
    "L 73.2 39.0 C 75.8 39.0, 75.8 43.4, 73.2 43.4 L 61.5 43.4 C 58.8 43.4, 58.8 48.0, 61.5 48.0 " +
    "L 78.0 48.0 C 80.7 48.0, 80.7 52.8, 78.0 52.8 L 61.5 52.8 C 58.8 52.8, 58.8 57.4, 61.5 57.4 " +
    "L 71.5 57.4 C 74.1 57.4, 74.1 61.8, 71.5 61.8 L 63.5 61.8 C 61.0 61.8, 61.0 66.0, 63.5 66.0 " +
    "L 68.2 66.0 C 70.6 66.0, 70.6 70.2, 68.2 70.2 L 62.8 70.2 " +
    "C 60.4 70.2, 59.6 74.8, 57.2 78.8 C 54.4 83.2, 49.8 85.2, 44.5 85.2 L 24 85.2 Z";

  // Bolder 3-groove silhouette for small UI sizes (12–47px) so the dissolve reads cleanly at 16–20px.
  const BODY_BOLD =
    "M 21 72 C 23 64, 23 54, 23.5 46 C 24.5 27, 36.5 17, 51 17 C 63 17, 71.5 23.5, 74.8 32 " +
    "C 75.6 34.2, 74.0 36.2, 71.5 36.2 L 63.0 36.2 C 59.8 36.2, 59.8 42.0, 63.0 42.0 " +
    "L 77.6 42.0 C 80.8 42.0, 80.8 48.2, 77.6 48.2 L 61.2 48.2 C 58.0 48.2, 58.0 54.4, 61.2 54.4 " +
    "L 73.2 54.4 C 76.2 54.4, 76.2 60.4, 73.2 60.4 L 62.6 60.4 C 59.6 60.4, 59.6 66.4, 62.6 66.4 " +
    "L 65.5 66.4 C 61.5 75.5, 54.8 85.2, 44.5 85.2 L 24 85.2 Z";

  // Curled vellum bottom lip rolling up seamlessly into the underside curve.
  const SCROLL_CURL =
    "M 11.8 72.2 L 43.2 72.2 C 43.2 79.5, 46.8 83.4, 51.6 83.8 " +
    "C 49.0 85.6, 45.6 86.4, 41.6 86.4 L 24.2 86.4 C 16.5 86.4, 11.8 80.2, 11.8 72.2 Z";

  const DASHES_FINE: Dash[] = [
    { x: 76.8, y: 39.0, w: 7.4, h: 4.4, r: 2.2, k: 1 },
    { x: 81.8, y: 48.0, w: 7.8, h: 4.8, r: 2.4, k: 2 },
    { x: 75.2, y: 57.4, w: 9.2, h: 4.4, r: 2.2, k: 3 },
  ];

  const DASHES_BOLD: Dash[] = [
    { x: 81.6, y: 42.0, w: 8.6, h: 6.2, r: 3.1, k: 1 },
    { x: 77.6, y: 54.4, w: 9.8, h: 6.0, r: 3.0, k: 2 },
  ];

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
    /** still: resting mark. write: uncurls, wakes eyes & streams dashes in (launch/tour). loop: breathes & ripples (waits). */
    mode?: "still" | "write" | "loop";
    delay?: number;
    /** Subtle companion blink + moonlight shimmer across the dissolve dashes on `.mark-host:hover`. */
    hover?: boolean;
    label?: string;
  } = $props();

  const id = `vm${uid++}`;
  const fine = $derived(size >= 48);
  const body = $derived(fine ? BODY_FINE : BODY_BOLD);
  const dashes = $derived(fine ? DASHES_FINE : DASHES_BOLD);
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
    <clipPath id="{id}b"><path d={body} /></clipPath>
    <!-- Option 2 luminous volumetric mesh: royal indigo base -> electric violet -> orchid -> warm moonlight cream -->
    <linearGradient id="{id}mesh" gradientUnits="userSpaceOnUse" x1="18" y1="84" x2="76" y2="18">
      <stop offset="0" style:stop-color="var(--live-deep, #3422b4)" />
      <stop offset="0.34" style:stop-color="var(--mark-2, #8266ff)" />
      <stop offset="0.68" style:stop-color="var(--mark-1, #d4b0ff)" />
      <stop offset="0.92" stop-color="#fff0d9" />
      <stop offset="1" stop-color="#fff9ec" />
    </linearGradient>
    <radialGradient id="{id}cream" cx="68%" cy="27%" r="44%">
      <stop offset="0" stop-color="#fff4d6" stop-opacity="0.98" />
      <stop offset="0.46" stop-color="#f9e4ff" stop-opacity="0.62" />
      <stop offset="1" stop-color="#8266ff" stop-opacity="0" />
    </radialGradient>
    <radialGradient id="{id}spec" cx="38%" cy="25%" r="30%">
      <stop offset="0" stop-color="#ffffff" stop-opacity="0.66" />
      <stop offset="0.55" stop-color="#e8d8ff" stop-opacity="0.22" />
      <stop offset="1" stop-color="#ffffff" stop-opacity="0" />
    </radialGradient>
    <radialGradient id="{id}deep" cx="28%" cy="76%" r="44%">
      <stop offset="0" style:stop-color="var(--live-deep, #2a1b96)" stop-opacity="0.92" />
      <stop offset="0.52" style:stop-color="var(--mark-3, #5f44e8)" stop-opacity="0.48" />
      <stop offset="1" style:stop-color="var(--mark-2, #8266ff)" stop-opacity="0" />
    </radialGradient>
    <!-- Soft airbrushed ambient occlusion tucked seamlessly behind the curled scroll fold -->
    <radialGradient id="{id}crease" cx="30%" cy="74%" r="22%">
      <stop offset="0" stop-color="#14094c" stop-opacity="0.46" />
      <stop offset="0.65" stop-color="#14094c" stop-opacity="0.16" />
      <stop offset="1" stop-color="#14094c" stop-opacity="0" />
    </radialGradient>
    <!-- Soft specular lip light fading from dark indigo left to luminous pearl right -->
    <linearGradient id="{id}lip" gradientUnits="userSpaceOnUse" x1="12" y1="72" x2="43" y2="72">
      <stop offset="0" stop-color="#ffffff" stop-opacity="0.06" />
      <stop offset="0.6" stop-color="#e8d8ff" stop-opacity="0.28" />
      <stop offset="1" stop-color="#fff8ec" stop-opacity="0.72" />
    </linearGradient>
    <!-- Sculpted curled vellum scroll lip: deep indigo left rolling up to glowing violet & luminous pearl edge -->
    <linearGradient id="{id}curl" gradientUnits="userSpaceOnUse" x1="12" y1="79" x2="54" y2="79">
      <stop offset="0" style:stop-color="var(--live-deep, #281990)" />
      <stop offset="0.34" style:stop-color="var(--mark-3, #4a34ce)" />
      <stop offset="0.68" style:stop-color="var(--mark-2, #8a6eff)" />
      <stop offset="0.88" style:stop-color="var(--mark-1, #dec9ff)" />
      <stop offset="1" stop-color="#fff7ea" />
    </linearGradient>
    <linearGradient id="{id}dash" gradientUnits="userSpaceOnUse" x1="74" y1="36" x2="90" y2="66">
      <stop offset="0" stop-color="#fff0dd" />
      <stop offset="0.28" style:stop-color="var(--mark-1, #d4b0ff)" />
      <stop offset="0.72" style:stop-color="var(--mark-2, #8d72ff)" />
      <stop offset="1" style:stop-color="var(--mark-3, #6b52e8)" />
    </linearGradient>
  </defs>

  <g class="wisp">
    <!-- Domed parchment body with Option 2 layered volumetric lighting -->
    <g class="body-group" clip-path="url(#{id}b)">
      <rect x="14" y="14" width="74" height="76" fill="url(#{id}mesh)" />
      <rect x="14" y="14" width="74" height="76" fill="url(#{id}deep)" />
      <rect x="14" y="14" width="74" height="76" fill="url(#{id}cream)" />
      <rect x="14" y="14" width="74" height="76" fill="url(#{id}spec)" />
      <rect x="14" y="14" width="74" height="76" fill="url(#{id}crease)" />
    </g>

    <!-- Sculpted curled scroll base -->
    <path class="curl" d={SCROLL_CURL} fill="url(#{id}curl)" />
    {#if fine}
      <path d="M 12.6 72.5 L 43.0 72.5" stroke="url(#{id}lip)" stroke-width="0.9" stroke-linecap="round" />
    {/if}

    <!-- Attentive tilted obsidian pill eyes -->
    <g class="eyes">
      <g class="eye" transform="translate(34.2 45.4) rotate(11)">
        <rect class="eye-pill" x="-3.1" y="-7.2" width="6.2" height="14.4" rx="3.1" />
      </g>
      <g class="eye" transform="translate(46.0 45.4) rotate(11)">
        <rect class="eye-pill" x="-3.1" y="-7.2" width="6.2" height="14.4" rx="3.1" />
      </g>
    </g>

    <!-- OblivionForge rightward floating dissolve dashes -->
    <g class="dashes" fill="url(#{id}dash)">
      {#each dashes as d, i (i)}
        <rect class="dash" x={d.x} y={d.y} width={d.w} height={d.h} rx={d.r} style:--k={d.k} />
      {/each}
    </g>

    {#if hover}
      <!-- Hover shimmer running across the dissolve dashes -->
      <g class="glints" fill="#fff8ec">
        {#each dashes as d, i (i)}
          <rect x={d.x} y={d.y} width={d.w} height={d.h} rx={d.r} style:--k={d.k} />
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
  .wisp,
  .curl,
  .dash,
  .eye-pill {
    transform-box: fill-box;
    transform-origin: center;
  }
  .eye-pill {
    fill: #09090b;
  }

  /* write (launch intro & tour hero): the Parchment Wisp uncurls into presence, its eyes wake open
     with a welcoming blink, and the OblivionForge dissolve dashes stream cleanly in from the right. */
  .write .body-group {
    animation: wisp-rise 520ms cubic-bezier(0.22, 1, 0.36, 1) backwards;
    animation-delay: var(--delay);
    transform-box: fill-box;
    transform-origin: 44% 78%;
  }
  .write .curl {
    animation: curl-in 480ms cubic-bezier(0.22, 1, 0.36, 1) backwards;
    animation-delay: calc(var(--delay) + 80ms);
  }
  .write .eye-pill {
    animation: eye-wake 520ms cubic-bezier(0.22, 1, 0.36, 1) backwards;
    animation-delay: calc(var(--delay) + 210ms);
  }
  .write .dash {
    animation: dash-in 520ms var(--ease-out) backwards;
    animation-delay: calc(var(--delay) + 240ms + var(--k) * 58ms);
  }
  @keyframes wisp-rise {
    from {
      opacity: 0;
      transform: translateY(8px) scale(0.86);
    }
  }
  @keyframes curl-in {
    from {
      opacity: 0;
      transform: translateX(-6px) scaleX(0.75);
    }
  }
  @keyframes eye-wake {
    0% {
      opacity: 0;
      transform: scaleY(0.08);
    }
    52% {
      opacity: 1;
      transform: scaleY(1.06);
    }
    74% {
      transform: scaleY(0.16);
    }
    100% {
      opacity: 1;
      transform: scaleY(1);
    }
  }
  @keyframes dash-in {
    from {
      opacity: 0;
      transform: translateX(14px) scaleX(0.6);
    }
  }

  /* hover (sidebar rail): one charming companion blink, floating dashes drift gently rightward,
     and a warm moonlight glint runs across the dissolve bars. */
  .glints rect {
    opacity: 0;
  }
  :global(.mark-host:hover) .eye-pill {
    animation: eye-blink 340ms cubic-bezier(0.4, 0, 0.2, 1);
  }
  :global(.mark-host:hover) .dash {
    animation: dash-nudge 560ms var(--ease-out);
    animation-delay: calc(var(--k) * 42ms);
  }
  :global(.mark-host:hover) .glints rect {
    animation: glint 560ms var(--ease-out) backwards;
    animation-delay: calc(var(--k) * 42ms);
  }
  @keyframes eye-blink {
    0%,
    100% {
      transform: scaleY(1);
    }
    45% {
      transform: scaleY(0.12);
    }
  }
  @keyframes dash-nudge {
    0%,
    100% {
      transform: translateX(0);
    }
    40% {
      transform: translateX(2.4px);
    }
  }
  @keyframes glint {
    35% {
      opacity: 0.62;
    }
    to {
      opacity: 0;
    }
  }

  /* loop (thinking / processing waits): soft breathing float + acoustic ripple across the dissolve dashes. */
  .loop .wisp {
    animation: wisp-float 1600ms var(--ease-in-out) infinite;
  }
  .loop .dash {
    animation: dash-speak 1050ms var(--ease-in-out) infinite;
    animation-delay: calc(var(--k) * -140ms);
  }
  @keyframes wisp-float {
    0%,
    100% {
      transform: translateY(0);
    }
    50% {
      transform: translateY(-1.8px);
    }
  }
  @keyframes dash-speak {
    0%,
    100% {
      opacity: 1;
      transform: translateX(0);
    }
    50% {
      opacity: 0.34;
      transform: translateX(2.2px);
    }
  }

  /* reduced motion (lib/motion.ts sets .calm on <html>) */
  :global(:root.calm) .write .body-group,
  :global(:root.calm) .write .curl,
  :global(:root.calm) .write .eye-pill,
  :global(:root.calm) .write .dash,
  :global(:root.calm) .loop .wisp,
  :global(:root.calm) .mark-host:hover .eye-pill,
  :global(:root.calm) .mark-host:hover .dash {
    animation: none;
  }
  :global(:root.calm) .glints {
    display: none;
  }
  :global(:root.calm) .loop .dash {
    animation: breathe 1600ms ease-in-out infinite !important;
    animation-duration: 1600ms !important;
    animation-delay: 0ms !important;
  }
  @keyframes breathe {
    50% {
      opacity: 0.45;
    }
  }

  @media (forced-colors: active) {
    .body-group rect,
    .curl,
    .dash {
      fill: CanvasText !important;
    }
    .eye-pill {
      fill: Canvas !important;
    }
  }
</style>
