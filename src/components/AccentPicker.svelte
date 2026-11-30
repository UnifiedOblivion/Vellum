<script lang="ts">
  /** The main-colour picker: eight curated swatches and a custom hue track. Every colour is the
   *  violet's lightness and chroma at another hue (lib/accent.ts), so any choice sits on the dark
   *  theme the same way. The app recolours live as you pick or drag. */
  import { PRESETS, DEFAULT_HUE, swatch } from "../lib/accent";

  let { hue = $bindable(null), onchange }: { hue?: number | null; onchange?: () => void } = $props();

  const isPreset = (h: number | null) => PRESETS.some((p) => p.hue === h);
  const custom = $derived(!isPreset(hue));
  let open = $state(false);
  const showTrack = $derived(open || custom);
  /** The track runs the hue wheel from sky (240°) up through blue, violet, pink and orange to
   *  yellow (90°) and leaves out the green, teal and cyan arc between them: there is no green in
   *  this interface. A hue saved from inside that arc still loads and still colours the app; the
   *  thumb rests at the nearer end until it is moved. */
  const ARC_FROM = 240;
  const ARC_LEN = 210;
  const toHue = (v: number) => (ARC_FROM + v) % 360;
  function toTrack(h: number): number {
    const v = (((h - ARC_FROM) % 360) + 360) % 360;
    return v <= ARC_LEN ? v : v - ARC_LEN < 360 - v ? ARC_LEN : 0;
  }
  /** The hue track, painted with the real swatch colour every 10°. */
  const track = `linear-gradient(90deg, ${Array.from({ length: 22 }, (_, i) => `${swatch(toHue(i * 10))} ${((i * 10) / ARC_LEN) * 100}%`).join(", ")})`;

  function pick(h: number | null) {
    hue = h;
    open = false;
    onchange?.();
  }
</script>

<div class="accent">
  <div class="swatches" role="radiogroup" aria-label="Accent color">
    {#each PRESETS as p (p.name)}
      <button
        type="button"
        role="radio"
        aria-checked={hue === p.hue && !open}
        aria-label={p.name}
        title={p.name}
        class="sw"
        class:on={hue === p.hue && !open}
        style:--c={swatch(p.hue)}
        onclick={() => pick(p.hue)}
      ></button>
    {/each}
    <button
      type="button"
      role="radio"
      aria-checked={showTrack}
      aria-label="Custom color"
      title="Custom"
      data-tip-desc="Choose any hue, calibrated to match the dark theme."
      class="sw custom"
      class:on={showTrack}
      style:--c={custom ? swatch(hue) : undefined}
      onclick={() => (open = true)}
    ></button>
  </div>
  {#if showTrack}
    <input
      class="hue"
      type="range"
      min="0"
      max={ARC_LEN}
      step="1"
      aria-label="Hue"
      aria-valuetext="{Math.round(hue ?? DEFAULT_HUE)} degrees"
      value={toTrack(hue ?? DEFAULT_HUE)}
      style:--track={track}
      style:--c={swatch(hue)}
      oninput={(e) => {
        hue = toHue(Math.round(+e.currentTarget.value));
        onchange?.();
      }}
    />
  {/if}
</div>

<style>
  .accent {
    display: grid;
    justify-items: end;
    gap: 12px;
  }
  .swatches {
    display: flex;
    gap: 8px;
  }
  .sw {
    appearance: none;
    position: relative;
    width: 26px;
    height: 26px;
    padding: 0;
    border: 0;
    border-radius: var(--r-soft);
    background: var(--c);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.28),
      inset 0 0 0 1px rgb(0 0 0 / 0.25);
    cursor: pointer;
    transition: transform 140ms var(--ease-out);
  }
  .sw:hover {
    transform: scale(1.1);
  }
  /* The chosen colour: a white ring standing off the swatch. */
  .sw.on {
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.28),
      0 0 0 2px var(--bg-folio),
      0 0 0 4px var(--primary-bg);
  }
  /* The focus ring follows the swatch's own corners, a step further out. */
  .sw:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 3px;
    border-radius: var(--r-soft);
  }
  /* Custom: the hue track's own colours swept round the tile (blue, violet, pink, orange, amber:
     no green or teal, so the track's two ends meet in a seam at the top) until a custom hue is
     set, then that colour as a smaller tile inside the swept rim. */
  .sw.custom {
    --wheel: conic-gradient(#3b8ff4, #6f84f6, #8b7af0, #b56fd8, #d55da7, #e2646c, #e36d11, #d2901a);
    background: var(--wheel);
  }
  .sw.custom[style*="--c"]::after {
    content: "";
    position: absolute;
    inset: 6px;
    border-radius: var(--r-soft-sm);
    background: var(--c);
    box-shadow: 0 0 0 1px rgb(0 0 0 / 0.25);
  }
  .hue {
    appearance: none;
    width: var(--ctl, 300px);
    max-width: 100%;
    height: 18px;
    margin: 0;
    background: transparent;
    cursor: pointer;
  }
  .hue::-webkit-slider-runnable-track {
    height: 10px;
    border-radius: var(--r-soft-md);
    background: var(--track);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.12),
      inset 0 1px 2px rgb(0 0 0 / 0.4);
  }
  .hue::-webkit-slider-thumb {
    appearance: none;
    width: 18px;
    height: 18px;
    margin-top: -4px;
    border-radius: var(--r-soft);
    background: var(--c);
    border: 3px solid #fff;
    box-shadow: 0 2px 6px rgb(0 0 0 / 0.6);
  }
  .hue:focus-visible {
    outline: none;
  }
  .hue:focus-visible::-webkit-slider-thumb {
    box-shadow:
      0 2px 6px rgb(0 0 0 / 0.6),
      0 0 0 3px rgb(255 255 255 / 0.35);
  }
  @media (forced-colors: active) {
    .sw.on {
      outline: 2px solid Highlight;
      outline-offset: 2px;
    }
  }
</style>
