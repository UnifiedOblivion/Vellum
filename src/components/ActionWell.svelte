<script lang="ts">
  /* A shortcut's identity: its glyph lit inside a well of its own colour (tokens.css --hue-*).
   * The material is the shared .lit-well (app.css); this sets the shortcut's ramp and its states:
   *   on     the shortcut in focus (hovered card, chosen legend chip): the light pools brighter
   *          and the colour blooms onto the card beneath;
   *   live   recording a new chord for it: the light breathes and a ring keeps leaving the well,
   *          only for as long as the recording lasts;
   *   saved  a new chord just saved: one small pop.
   * Decorative: the name always sits beside it. */
  import ActionGlyph, { type ActionTone } from "./ActionGlyph.svelte";

  let {
    tone,
    size = 34,
    glyph = 16,
    on = false,
    live = false,
    saved = false,
  }: { tone: ActionTone; size?: number; glyph?: number; on?: boolean; live?: boolean; saved?: boolean } = $props();
</script>

<span
  class="lit-well aw"
  class:on
  class:live
  class:saved
  style:--s="{size}px"
  style:--w-hi="var(--hue-{tone}-hi-rgb)"
  style:--w="var(--hue-{tone}-rgb)"
  style:--w-lo="var(--hue-{tone}-lo-rgb)"
  aria-hidden="true"
>
  {#if live}<i class="ring"></i>{/if}
  <ActionGlyph action={tone} size={glyph} />
</span>

<style>
  .aw {
    width: var(--s);
    height: var(--s);
    border-radius: calc(var(--s) * 0.3);
    /* The colour's own ramp, as a backlit precision key switch rather than a glowing tile: the
       glyph's light pooled tight behind it, the body tinted with the colour down to its deep
       foot, a crisp rim of the colour, and only a faint cast below. The glyph's lines run from
       the pale top colour to the colour itself. */
    --w-core: 0.24;
    --w-top: 0.22;
    --w-foot: 0.22;
    --w-edge: 0.32;
    --w-rim: 0.28;
    --w-glow: 0.5;
    --w-cast: rgb(var(--w) / 0.18);
    --w-ink: rgb(var(--w-hi));
    --w-ink-2: color-mix(in oklab, rgb(var(--w)) 70%, rgb(var(--w-hi)));
  }
  /* The boosts live on two layers that only fade, so a change of focus is a compositor fade:
     ::before pools more light behind the glyph and brightens the rim, ::after is the stronger
     bloom cast onto the card. */
  .aw::before,
  .aw::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    z-index: -1;
    pointer-events: none;
    opacity: 0;
    transition: opacity 260ms var(--ease-out);
  }
  .aw::before {
    background:
      radial-gradient(60% 56% at 50% 52%, rgb(var(--w) / 0.32), transparent 74%),
      linear-gradient(180deg, rgb(var(--w) / 0.12), transparent 70%);
    box-shadow:
      inset 0 1px 0 rgb(var(--w-hi) / 0.36),
      inset 0 0 0 1px rgb(var(--w) / 0.36);
  }
  .aw::after {
    box-shadow: 0 6px 14px -6px rgb(var(--w) / 0.26);
  }
  .on::before,
  .on::after {
    opacity: 1;
  }

  /* Recording: the light breathes and a ring leaves the well, while the recording lasts. */
  .live::before {
    animation: breathe 1500ms var(--ease-in-out) infinite;
  }
  .live::after {
    opacity: 1;
  }
  .ring {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    border: 1.5px solid rgb(var(--w-hi) / 0.75);
    pointer-events: none;
    animation: ring 1500ms var(--ease-out) infinite;
  }
  @keyframes breathe {
    0%,
    100% {
      opacity: 0.35;
    }
    45% {
      opacity: 1;
    }
  }
  @keyframes ring {
    from {
      transform: scale(1);
      opacity: 0.8;
    }
    to {
      transform: scale(1.5);
      opacity: 0;
    }
  }
  /* Saved: one pop, the same beat as the keyboard's save. */
  .saved {
    animation: pop 380ms var(--ease-snap);
  }
  @keyframes pop {
    from {
      transform: scale(0.86);
    }
  }
  /* Reduced motion: no ring, and the light breathes slowly in place. */
  :global(:root.calm) .ring {
    display: none;
  }
  :global(:root.calm) .live::before {
    animation-duration: 2000ms !important;
  }
  @media (forced-colors: active) {
    .aw::before,
    .aw::after,
    .ring {
      display: none;
    }
  }
</style>
