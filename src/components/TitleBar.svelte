<script lang="ts">
  /** The window's one top bar, 44px over the workspace: where you are (area / page, with the
   *  page's count), the page's own controls (claimed through PageActions), then the Windows
   *  caption buttons. Everything that isn't a control drags the window. */
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { icons } from "../lib/icons";
  import { topbar } from "../lib/topbar.svelte";
  import { store } from "../lib/store.svelte";
  const win = getCurrentWindow();
  let { area, page }: { area: string; page: string } = $props();
  const claim = $derived(topbar.current);
  /** Closing ends this page: a setting changed in the last moment is saved first, not dropped
   *  with its debounce timer. */
  async function closeToTray() {
    await store.flush();
    await win.close();
  }
</script>

<header class="bar" data-tauri-drag-region>
  <div class="crumbs" data-tauri-drag-region>
    <!-- A page named like its area (Assistant) skips the repeat: "Assistant / Voice", never
         "Assistant / Assistant / Voice". -->
    {#if claim?.crumb}
      <!-- A page with parts of its own names the part as a third level. -->
      <span class="area" data-tauri-drag-region>{area}</span>
      <span class="sep" aria-hidden="true" data-tauri-drag-region>/</span>
      {#if page !== area}
        <span class="mid" data-tauri-drag-region>{page}</span>
        <span class="sep" aria-hidden="true" data-tauri-drag-region>/</span>
      {/if}
      <span class="here" aria-current="page" data-tauri-drag-region>{claim.crumb}</span>
    {:else if page !== area}
      <span class="area" data-tauri-drag-region>{area}</span>
      <span class="sep" aria-hidden="true" data-tauri-drag-region>/</span>
      <span class="here" aria-current="page" data-tauri-drag-region>{page}</span>
    {:else}
      <span class="here" aria-current="page" data-tauri-drag-region>{page}</span>
    {/if}
    {#if claim?.count != null && claim.count !== ""}
      {#if claim.countLabel}
        <span class="count-badge num" data-tauri-drag-region><span aria-hidden="true">{claim.count}</span><span class="sr">{claim.countLabel}</span></span>
      {:else}
        <span class="count-badge num" data-tauri-drag-region>{claim.count}</span>
      {/if}
    {/if}
  </div>
  <div class="grow" data-tauri-drag-region></div>
  {#if claim?.actions}
    {#key claim.owner}
      <div class="actions">{@render claim.actions()}</div>
    {/key}
    <span class="divider" aria-hidden="true"></span>
  {/if}
  <div class="controls">
    <button aria-label="Minimize" title="Minimize" onclick={() => win.minimize()}>{@html icons.min}</button>
    <button aria-label="Maximize" title="Maximize" onclick={() => win.toggleMaximize()}>{@html icons.max}</button>
    <button
      aria-label="Close to tray"
      title="Close to tray"
      data-tip-desc="Vellum stays active in the background so shortcuts keep working. Quit from the system tray."
      class="close"
      onclick={closeToTray}>{@html icons.close}</button
    >
  </div>
</header>

<style>
  .bar {
    position: relative;
    z-index: 3;
    height: 44px;
    flex: none;
    display: flex;
    align-items: center;
    padding-left: 20px;
    background: var(--bg-canvas);
    border-bottom: 1px solid var(--border-subtle);
  }
  .crumbs {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    font: 500 var(--t-sm) / 1 var(--face-ui);
    letter-spacing: -0.005em;
    white-space: nowrap;
  }
  .crumbs > span {
    text-box: trim-both cap alphabetic;
  }
  .area {
    color: var(--text-3);
  }
  .sep {
    color: var(--text-4);
  }
  .mid {
    color: var(--text-2);
  }
  .here {
    color: var(--text);
  }
  .count-badge {
    margin-left: 2px;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .grow {
    flex: 1;
    align-self: stretch;
    min-width: 16px;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    animation: arrive 140ms var(--ease-out) backwards;
  }
  @keyframes arrive {
    from {
      opacity: 0;
    }
  }
  .divider {
    width: 1px;
    height: 16px;
    margin: 0 4px 0 12px;
    background: var(--border);
    flex: none;
  }
  .controls {
    display: flex;
    align-self: stretch;
    flex: none;
  }
  .controls button {
    appearance: none;
    border: 0;
    background: transparent;
    color: var(--text-2);
    width: 46px;
    height: 100%;
    display: grid;
    place-items: center;
    cursor: default;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .controls button :global(svg) {
    width: 10px;
    height: 10px;
  }
  .controls button:hover {
    background: rgb(255 255 255 / 0.07);
    color: var(--text);
  }
  .controls .close:hover {
    background: #c42b1c;
    color: #fff;
  }
  .controls button:focus-visible {
    outline-offset: -2px;
    border-radius: 0;
  }
</style>
