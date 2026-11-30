<script lang="ts" module>
  import type { IconName } from "../lib/icons";
  export type MenuItem = { label: string; icon?: IconName; danger?: boolean; run: () => void } | "divider";
</script>

<script lang="ts">
  /** An overflow menu behind a "···" button. Opens under the button (above it near the window's
   *  bottom), arrow keys move through the items, Esc or a click outside closes it. */
  import { tick } from "svelte";
  import Icon from "./Icon.svelte";
  let { items, label = "More" }: { items: MenuItem[]; label?: string } = $props();

  let open = $state(false);
  let btn: HTMLButtonElement;
  let panel = $state<HTMLDivElement>();
  let pos = $state({ top: 0, left: 0 });

  async function toggle() {
    if (open) return close();
    open = true;
    await tick();
    if (!panel) return;
    const b = btn.getBoundingClientRect();
    const p = panel.getBoundingClientRect();
    const below = b.bottom + 4 + p.height < window.innerHeight - 8;
    pos = {
      top: below ? b.bottom + 4 : b.top - 4 - p.height,
      left: Math.max(8, Math.min(b.right - p.width, window.innerWidth - p.width - 8)),
    };
    panel.querySelector<HTMLButtonElement>("button")?.focus();
  }
  function close(refocus = true) {
    open = false;
    if (refocus) btn?.focus();
  }
  function pick(i: Exclude<MenuItem, "divider">) {
    close(false);
    i.run();
  }
  function keys(e: KeyboardEvent) {
    const all = [...(panel?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "Escape") {
      e.preventDefault();
      close();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = all.length;
      all[(at + (e.key === "ArrowDown" ? 1 : n - 1)) % n]?.focus();
    } else if (e.key === "Tab") {
      close(false);
    }
  }
</script>

<svelte:window
  onpointerdown={(e) => {
    if (open && !panel?.contains(e.target as Node) && !btn.contains(e.target as Node)) close(false);
  }}
  onblur={() => open && close(false)}
/>

<button bind:this={btn} class="btn quiet sm icon" type="button" title={label} aria-label={label} aria-haspopup="menu" aria-expanded={open} onclick={toggle}>
  <Icon name="more" size={16} />
</button>

{#if open}
  <div class="menu" role="menu" tabindex="-1" bind:this={panel} style:top="{pos.top}px" style:left="{pos.left}px" onkeydown={keys}>
    {#each items as i}
      {#if i === "divider"}
        <hr />
      {:else}
        <button type="button" role="menuitem" class:danger={i.danger} onclick={() => pick(i)}>
          {#if i.icon}<Icon name={i.icon} size={14} />{/if}
          {i.label}
        </button>
      {/if}
    {/each}
  </div>
{/if}

<style>
  /* A floating layer: opaque obsidian (no blur), a hairline rim, the top lip and a real shadow. */
  .menu {
    position: fixed;
    z-index: 900;
    min-width: 184px;
    padding: 4px;
    border-radius: 10px;
    background: var(--bg-menu);
    border: 1px solid rgb(255 255 255 / 0.1);
    box-shadow:
      var(--bevel-top),
      var(--shadow-menu);
    transform-origin: top right;
    animation: menu-in 130ms var(--ease-out) backwards;
  }
  @keyframes menu-in {
    from {
      opacity: 0;
      transform: translateY(-3px) scale(0.98);
    }
  }
  .menu button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 28px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--r-sm);
    background: none;
    color: var(--text-2);
    font: 500 12.5px / 1 var(--face-ui);
    text-align: left;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .menu button :global(.icon) {
    color: var(--text-3);
  }
  .menu button:hover,
  .menu button:focus-visible {
    background: var(--bg-pressed);
    color: var(--text);
    outline: none;
  }
  .menu button:hover :global(.icon),
  .menu button:focus-visible :global(.icon) {
    color: var(--text-2);
  }
  .menu button.danger,
  .menu button.danger :global(.icon) {
    color: var(--danger);
  }
  .menu button.danger:hover,
  .menu button.danger:focus-visible {
    background: var(--danger-wash);
  }
  hr {
    border: 0;
    border-top: 1px solid var(--border-subtle);
    margin: 4px 2px;
  }
  @media (forced-colors: active) {
    .menu {
      border-color: CanvasText;
    }
  }
</style>
