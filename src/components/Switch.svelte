<script lang="ts">
  let {
    checked = $bindable(false),
    label,
    disabled = false,
    onchange,
  }: { checked?: boolean; label: string; disabled?: boolean; onchange?: (v: boolean) => void } = $props();
  function toggle() {
    if (disabled) return;
    checked = !checked;
    onchange?.(checked);
  }
</script>

<button type="button" role="switch" aria-checked={checked} aria-label={label} {disabled} class="switch" class:on={checked} onclick={toggle}>
  <span class="thumb"></span>
</button>

<style>
  /* A compact 34×19 track, a softly rounded rectangle with a square thumb. Off is a faint well
     with a grey thumb; on is pearl with an ink thumb, the brightest thing in its row, with no
     glow. Pressing stretches the thumb toward where it is going, so it reads as a physical snap. */
  .switch {
    appearance: none;
    position: relative;
    width: 34px;
    height: 19px;
    flex: none;
    padding: 0;
    border-radius: var(--r-soft);
    border: 1px solid rgb(255 255 255 / 0.08);
    background: rgb(255 255 255 / 0.12);
    cursor: pointer;
    transition:
      background var(--dur-std) var(--ease-std),
      border-color var(--dur-std) var(--ease-std);
  }
  .switch:hover {
    background: rgb(255 255 255 / 0.16);
    border-color: rgb(255 255 255 / 0.14);
  }
  .thumb {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 13px;
    height: 13px;
    border-radius: var(--r-soft-md);
    background: var(--text-2);
    box-shadow: 0 1px 1.5px rgb(0 0 0 / 0.4);
    transform-origin: left center;
    transition:
      translate 150ms var(--ease-snap),
      scale 100ms var(--ease-std) 40ms,
      background var(--dur-std) var(--ease-std);
  }
  .switch:hover .thumb {
    background: #c4c4cc;
  }
  .switch:active .thumb {
    scale: 1.14 1;
  }
  .on {
    background: var(--primary-bg);
    border-color: transparent;
  }
  .on:hover {
    background: #fff;
    border-color: transparent;
  }
  .on .thumb,
  .on:hover .thumb {
    background: var(--text-inv);
    box-shadow: none;
    translate: 15px 0;
    transform-origin: right center;
  }
  .switch:focus-visible {
    outline-offset: 2px;
    border-radius: var(--r-soft);
  }
  .switch:disabled {
    opacity: 0.42;
    cursor: default;
  }
  @media (forced-colors: active) {
    .switch {
      border-color: CanvasText;
    }
    .thumb {
      background: CanvasText;
    }
    .on {
      background: Highlight;
    }
    .on .thumb {
      background: HighlightText;
    }
  }
</style>
