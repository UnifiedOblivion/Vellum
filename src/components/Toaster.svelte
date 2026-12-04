<script lang="ts">
  import { flip } from "svelte/animate";
  import { cubicOut } from "svelte/easing";
  import { isCalm } from "../lib/motion";
  import { toasts, dismissToast, runToast, undoableToast } from "../lib/toast.svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "../lib/icons";
  const glyph: Record<string, IconName> = { done: "check", info: "info", error: "alert" };

  /** Ctrl+Z takes back the newest thing that can still be undone. A field you are typing in
   *  keeps the key for its own undo, and an open dialog keeps it too. */
  function undoKey(e: KeyboardEvent) {
    if (!e.ctrlKey || e.altKey || e.shiftKey || e.metaKey || e.key.toLowerCase() !== "z") return;
    const el = e.target as HTMLElement | null;
    if (el?.closest('input, textarea, select, [contenteditable=""], [contenteditable="true"]')) return;
    if (document.querySelector("dialog[open]")) return;
    const t = undoableToast();
    if (!t) return;
    e.preventDefault();
    runToast(t.id);
  }
</script>

<svelte:window onkeydown={undoKey} />

<div class="toaster" role="status" aria-live="polite">
  {#each toasts as t (t.id)}
    <!-- When a toast arrives or leaves, the others glide to their new places instead of jumping. -->
    <div class="slot" animate:flip={{ duration: isCalm() ? 0 : 220, easing: cubicOut }}>
    {#if t.action}
      <!-- A toast with an action is a group: its line, then the one button. -->
      <div class="toast {t.kind} acts" class:leaving={t.leaving} style:--life="{t.ms}ms">
        <span class="glyph" aria-hidden="true"><Icon name={glyph[t.kind]} size={14} /></span>
        <span class="text">{t.text}</span>
        <button class="act" type="button" aria-keyshortcuts="Control+Z" onclick={() => runToast(t.id)}>{t.action.label}</button>
        <span class="life" aria-hidden="true"></span>
      </div>
    {:else}
      <button class="toast {t.kind}" class:leaving={t.leaving} onclick={() => dismissToast(t.id)} style:--life="{t.ms}ms">
        <span class="glyph" aria-hidden="true"><Icon name={glyph[t.kind]} size={14} /></span>
        <span class="text">{t.text}</span>
        <span class="life" aria-hidden="true"></span>
      </button>
    {/if}
    </div>
  {/each}
</div>

<style>
  .toaster {
    position: fixed;
    right: 20px;
    /* A page with its own controls in that corner lifts the toasts clear of them. */
    bottom: var(--toast-bottom, 20px);
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
    z-index: 50;
    pointer-events: none;
  }
  .slot {
    display: flex;
    justify-content: flex-end;
    max-width: 100%;
  }
  /* A compact obsidian card: a bare drawn glyph, the line, and a hairline of its lifetime. */
  .toast {
    appearance: none;
    pointer-events: auto;
    position: relative;
    display: flex;
    align-items: center;
    gap: 9px;
    max-width: 380px;
    padding: 8px 14px 8px 11px;
    border-radius: 10px;
    border: 1px solid rgb(255 255 255 / 0.1);
    background: var(--bg-menu);
    box-shadow:
      var(--bevel-top),
      var(--shadow-menu);
    color: var(--text);
    font: 500 12.5px / 1.4 var(--face-ui);
    text-align: left;
    cursor: default;
    overflow: hidden;
    animation: toast-in 220ms var(--ease-out) backwards;
  }
  .toast.leaving {
    animation: toast-out 140ms var(--ease-in) both;
  }
  /* With an action: the line, then a pearl-text button set off by a hairline. */
  .toast.acts {
    padding-right: 5px;
  }
  .act {
    appearance: none;
    flex: none;
    height: 24px;
    margin-left: 5px;
    padding: 0 10px;
    border: 0;
    border-left: 1px solid var(--border);
    border-radius: 0 var(--r-sm) var(--r-sm) 0;
    background: transparent;
    color: var(--text);
    font: 600 12.5px / 1 var(--face-ui);
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .act:hover {
    background: rgb(255 255 255 / 0.08);
  }
  .act:focus-visible {
    outline-offset: -2px;
  }
  .glyph {
    display: grid;
    place-items: center;
    flex: none;
    color: var(--text-2);
  }
  .done .glyph {
    color: var(--ok);
  }
  .error .glyph {
    color: var(--danger);
  }
  /* the check is drawn, not switched on */
  .done .glyph :global(path) {
    stroke-dasharray: 16;
    stroke-dashoffset: 16;
    animation: draw 360ms var(--ease-out) 100ms forwards;
  }
  /* a hairline along the foot runs down for as long as the toast stays */
  .life {
    position: absolute;
    left: 10px;
    right: 10px;
    bottom: 0;
    height: 1px;
    background: linear-gradient(90deg, transparent, rgb(255 255 255 / 0.28), transparent);
    transform-origin: left;
    animation: life var(--life) linear both;
  }
  .error .life {
    background: linear-gradient(90deg, transparent, rgb(var(--danger-rgb) / 0.55), transparent);
  }
  @keyframes life {
    to {
      transform: scaleX(0);
    }
  }
  @keyframes draw {
    to {
      stroke-dashoffset: 0;
    }
  }
  @keyframes toast-in {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.985);
    }
  }
  @keyframes toast-out {
    to {
      opacity: 0;
      transform: translateY(3px) scale(0.985);
    }
  }
  :global(:root.calm) .life {
    display: none;
  }
  :global(:root.calm) .done .glyph :global(path) {
    stroke-dashoffset: 0;
  }
  @media (forced-colors: active) {
    .toast {
      border-color: CanvasText;
    }
  }
</style>
