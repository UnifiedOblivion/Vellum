<script lang="ts">
  /** The window's one top bar, 44px over the workspace. It carries the page's only title (the
   *  page itself opens straight on its content), then a quiet second word when the page has a
   *  part of its own (Settings' section) and the page's count; the command field; the page's own
   *  controls (claimed through PageActions); then the Windows caption buttons. Everything that
   *  isn't a control drags the window. */
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { icons } from "../lib/icons";
  import { topbar } from "../lib/topbar.svelte";
  import { store } from "../lib/store.svelte";
  import { commitDeletes } from "../lib/undo";
  import Icon from "./Icon.svelte";
  import Keys from "./Keys.svelte";
  const win = getCurrentWindow();
  let { page, onpalette }: { page: string; onpalette: () => void } = $props();
  const claim = $derived(topbar.current);
  /** Closing ends this page: a setting or a note changed in the last moment is saved first, not
   *  dropped with its debounce timer, and a delete still waiting on its Undo goes through. */
  async function closeToTray() {
    await commitDeletes();
    await store.flush();
    await win.close();
  }
</script>

<header class="bar" data-tauri-drag-region>
  <div class="where" data-tauri-drag-region>
    <h1 class="title" data-tauri-drag-region>{page}</h1>
    {#if claim?.crumb}
      <!-- A new part (another section or view) eases in, as the page under it does. -->
      {#key claim.crumb}<span class="part" data-tauri-drag-region>{claim.crumb}</span>{/key}
    {/if}
    {#if claim?.count != null && claim.count !== ""}
      {#if claim.countLabel}
        <span class="count-badge num" data-tauri-drag-region>{#key claim.count}<span class="n" aria-hidden="true">{claim.count}</span>{/key}<span class="sr">{claim.countLabel}</span></span>
      {:else}
        <span class="count-badge num" data-tauri-drag-region>{#key claim.count}<span class="n">{claim.count}</span>{/key}</span>
      {/if}
    {/if}
    {#if claim?.note}
      <span class="note" data-tauri-drag-region>{claim.note}</span>
    {/if}
  </div>
  <div class="grow" data-tauri-drag-region></div>
  <!-- The command field is a button that opens the palette: it looks like the field you are about
       to type in, and shrinks to its glyph when the window is narrow. -->
  <button
    class="cmd"
    type="button"
    aria-label="Search or run a command"
    aria-haspopup="dialog"
    aria-keyshortcuts="Control+K"
    title="Search or run a command"
    data-tip-desc="Go to a page or a setting, find a dictation or a note, or run an action."
    data-tip-keys="Ctrl+K"
    data-tip-side="bottom"
    onclick={onpalette}
  >
    <Icon name="search" size={14} />
    <span class="cmd-label">Search</span>
    <span class="cmd-keys" aria-hidden="true"><Keys keys={["Ctrl", "K"]} size="sm" /></span>
  </button>
  {#if claim?.actions}
    {#key claim.owner}
      <div class="actions">{@render claim.actions()}</div>
    {/key}
  {/if}
  <span class="divider" aria-hidden="true"></span>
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
    gap: 8px;
    padding-left: 20px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .where {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    white-space: nowrap;
  }
  .where > * {
    text-box: trim-both cap alphabetic;
  }
  /* The page's one title. */
  .title {
    margin: 0;
    color: var(--text);
    font: 600 var(--t-md) / 1 var(--face-ui);
    letter-spacing: -0.012em;
  }
  /* A part of the page (Settings' section, the assistant's view): the same line, a step back. */
  .part {
    color: var(--text-2);
    font: 500 var(--t-sm) / 1 var(--face-ui);
    letter-spacing: -0.005em;
  }
  .part::before {
    content: "/" / "";
    margin-right: 9px;
    color: var(--text-4);
  }
  .part {
    animation: arrive 140ms var(--ease-out) backwards;
  }
  /* A count that changes (a row deleted, a search narrowing) steps to its new figure: the digits
     come up 2px as they fade in, once. */
  .count-badge .n {
    display: inline-block;
    animation: count-in 160ms var(--ease-out) backwards;
  }
  @keyframes count-in {
    from {
      opacity: 0;
      transform: translateY(2px);
    }
  }
  /* Clipped for the ellipsis, with room below the trimmed line box for descenders. */
  .note {
    min-width: 0;
    overflow: clip;
    overflow-clip-margin: 4px;
    text-overflow: ellipsis;
    color: var(--text-3);
    font: 450 var(--t-xs) / 1 var(--face-ui);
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
    min-width: 8px;
  }

  /* ---------- the command field ---------- */
  .cmd {
    appearance: none;
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    width: 204px;
    height: 28px;
    padding: 0 5px 0 9px;
    border: 1px solid var(--border-control);
    border-radius: var(--r-md);
    background: rgb(255 255 255 / 0.032);
    /* --recess without its 2px blur. This field is on every page from launch, and a blurred inset
       shadow is a kind of paint the shell does not otherwise draw: the first one costs the GPU
       process about a quarter of a megabyte. The hard line reads the same at this size. */
    box-shadow:
      inset 0 1px 0 rgb(0 0 0 / 0.34),
      0 1px 0 rgb(255 255 255 / 0.028);
    color: var(--text-3);
    font: 450 12.5px / 1 var(--face-ui);
    text-align: left;
    cursor: pointer;
    transition:
      border-color var(--dur-fast) var(--ease-std),
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .cmd:hover {
    border-color: var(--border-strong);
    background: rgb(255 255 255 / 0.05);
    color: var(--text-2);
  }
  .cmd:active {
    background: rgb(255 255 255 / 0.07);
  }
  .cmd-label {
    flex: 1;
    text-box: trim-both cap alphabetic;
  }
  .cmd-keys {
    display: inline-flex;
  }
  .cmd-keys :global(.key) {
    height: 18px;
    min-width: 18px;
    padding: 0 4px 1px;
    font-size: 10px;
  }
  /* A narrow window keeps the glyph and drops the words, so a page's own controls still fit. */
  @media (max-width: 1099px) {
    .cmd {
      width: 28px;
      padding: 0;
      justify-content: center;
    }
    .cmd-label,
    .cmd-keys {
      display: none;
    }
  }

  /* A page's controls can never paint over the caption buttons: whatever doesn't fit is clipped
     at the divider (with room left for a focus ring), and each page drops its extras before it
     gets there. */
  .actions {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    overflow: clip;
    overflow-clip-margin: 4px;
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
    margin: 0 0 0 4px;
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
  @media (forced-colors: active) {
    .cmd {
      border-color: ButtonText;
      box-shadow: none;
    }
  }
</style>
