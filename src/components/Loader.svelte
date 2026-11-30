<script lang="ts">
  /** The mark's voice at button size: four violet bars speaking while something is being worked on.
   *  Use <Mark mode="loop"> for waits that own a whole area; this one sits inside a control. */
  let { label }: { label?: string } = $props();
</script>

<span class="loader" role={label ? "status" : undefined} aria-label={label} aria-hidden={label ? undefined : "true"}>
  {#each [0, 1, 2, 3] as i}<i style:--i={i}></i>{/each}
</span>

<style>
  .loader {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    height: 14px;
    flex: none;
  }
  i {
    width: 2px;
    height: 12px;
    border-radius: 1px;
    background: currentColor;
    color: var(--accent);
    transform: scaleY(0.4);
    animation: speak 900ms var(--ease-in-out) infinite;
    animation-delay: calc(var(--i) * -130ms);
  }
  i:nth-child(2) {
    height: 14px;
  }
  i:nth-child(4) {
    height: 9px;
  }
  @keyframes speak {
    0%,
    100% {
      transform: scaleY(0.35);
    }
    50% {
      transform: scaleY(1);
    }
  }
  /* reduced motion (lib/motion.ts sets .calm on <html>): breathe instead of speaking */
  :global(:root.calm) i {
    animation: breathe 1600ms ease-in-out infinite !important;
    animation-duration: 1600ms !important;
    transform: scaleY(0.7);
  }
  @keyframes breathe {
    50% {
      opacity: 0.4;
    }
  }
</style>
