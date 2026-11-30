<script lang="ts">
  import { brandFor, isDarkMark } from "../lib/brands";
  import { monogram } from "../lib/connectors";
  import Icon from "./Icon.svelte";
  import type { IconName } from "../lib/icons";

  /** A connector's mark on a neutral obsidian tile, in its own brand colours: the colour comes
   *  from the logo alone, never a tinted tile. Near-black marks (Notion, GitHub) draw in white so
   *  they don't vanish, and the few raster site icons sit inset like a small app icon. `icon`
   *  draws one of Vellum's own glyphs instead (the calendar kept on this PC). `size` is the
   *  tile's edge in px (40 by default; the Connectors lists use 36). */
  let {
    id,
    name,
    custom = "",
    icon,
    size = 40,
  }: { id: string; name: string; custom?: "" | "remote" | "local"; icon?: IconName; size?: number } = $props();
  const b = $derived(custom ? undefined : brandFor(id));
  const fill = $derived(b?.kind === "path" ? (isDarkMark(b.hex) ? "#f4f4f6" : b.hex) : "#f4f4f6");
</script>

<span class="tile" style:--t="{size}px" aria-hidden="true">
  {#if b?.kind === "path"}
    <svg viewBox={b.box ?? "0 0 24 24"}><path d={b.path} {fill} /></svg>
  {:else if b?.kind === "shapes"}
    <svg viewBox="0 0 24 24">{#each b.shapes as s}<path d={s.d} fill={s.fill} />{/each}</svg>
  {:else if b?.kind === "image"}
    <img src={b.src} alt="" draggable="false" class:full={b.full} />
  {:else if icon}
    <Icon name={icon} size={18} />
  {:else if custom === "local"}
    <Icon name="terminal" size={18} />
  {:else if custom === "remote"}
    <Icon name="plug" size={18} />
  {:else}
    <span class="mono">{monogram(name)}</span>
  {/if}
</span>

<style>
  /* An obsidian tile one step above the menu ground, a whisper rim and the top lip: the logo is
     the only colour on it. Sizes scale from the 40px tile. */
  .tile {
    flex: none;
    width: var(--t);
    height: var(--t);
    display: grid;
    place-items: center;
    border-radius: calc(var(--t) * 0.25);
    background: var(--bg-menu);
    border: 1px solid var(--border);
    box-shadow: var(--bevel-top);
    color: var(--text-2);
    overflow: hidden;
  }
  svg {
    width: calc(var(--t) * 0.5);
    height: calc(var(--t) * 0.5);
  }
  img {
    width: calc(var(--t) * 0.6);
    height: calc(var(--t) * 0.6);
    object-fit: contain;
  }
  /* A site icon with its own background: inset with rounded corners, like an app icon. */
  img.full {
    width: calc(var(--t) * 0.65);
    height: calc(var(--t) * 0.65);
    border-radius: calc(var(--t) * 0.17);
    object-fit: cover;
  }
  .mono {
    color: var(--text);
    font: 650 12.5px / 1 var(--face-ui);
    letter-spacing: 0.02em;
  }
  @media (forced-colors: active) {
    .tile {
      border-color: CanvasText;
    }
  }
</style>
