<script lang="ts">
  /** Vellum's state glyph: five voice bars. ready: still, in white, and they ripple once when
   *  the pointer reaches the nearest `.signal-host`. live: speaking (while a dictation records).
   *  writing: settled low while a light passes along them. Animation runs only in live and
   *  writing, which last seconds; ready costs nothing at rest. */
  let { state = "ready", size = 16 }: { state?: "ready" | "live" | "writing"; size?: number } = $props();
  const H = [5, 10, 7, 12, 6];
</script>

<svg class="sig {state}" viewBox="0 0 16 16" width={size} height={size} aria-hidden="true">
  {#each H as h, i (i)}
    <rect x={1.6 + i * 3} y={8 - h / 2} width="1.8" height={h} rx="0.9" style:--i={i} />
  {/each}
</svg>

<style>
  .sig {
    display: block;
    flex: none;
    overflow: visible;
  }
  rect {
    fill: currentColor;
    transform-box: fill-box;
    transform-origin: center;
  }
  .ready {
    color: var(--ok);
  }
  :global(.signal-host:hover) .ready rect {
    animation: ripple 560ms var(--ease-out) backwards;
    animation-delay: calc(var(--i) * 45ms);
  }
  @keyframes ripple {
    45% {
      transform: scaleY(1.45);
    }
  }
  .live {
    color: var(--live-2);
  }
  .live rect {
    animation: speak 900ms var(--ease-in-out) infinite;
    animation-delay: calc(var(--i) * -170ms);
  }
  @keyframes speak {
    0%,
    100% {
      transform: scaleY(0.4);
    }
    50% {
      transform: scaleY(1.15);
    }
  }
  .writing {
    color: var(--live-2);
  }
  .writing rect {
    transform: scaleY(0.35);
    animation: pass 1100ms var(--ease-in-out) infinite;
    animation-delay: calc(var(--i) * 90ms);
  }
  @keyframes pass {
    0%,
    60%,
    100% {
      opacity: 0.45;
    }
    25% {
      opacity: 1;
    }
  }
  /* reduced motion: a slow breath instead of speech, never a 1 ms flicker */
  :global(:root.calm) .live rect,
  :global(:root.calm) .writing rect {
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
