<script lang="ts">
  /** A dialog for a short form: native <dialog>, so focus is trapped and Esc closes it.
   *  Header, body and a recessed footer for the actions. */
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import { isCalm } from "../lib/motion";
  let {
    open = $bindable(false),
    title,
    width = 500,
    children,
    footer,
  }: { open?: boolean; title: string; width?: number; children: Snippet; footer?: Snippet } = $props();

  let dlg: HTMLDialogElement;
  let closing = $state(false);
  const id = `modal-${Math.random().toString(36).slice(2, 8)}`;

  $effect(() => {
    if (open && dlg && !dlg.open) {
      closing = false;
      dlg.showModal();
      // Start in the first field, not on the close button.
      dlg.querySelector<HTMLElement>(".body :is(input, textarea, select)")?.focus();
    } else if (!open && dlg?.open) {
      shut();
    }
  });

  function shut() {
    if (closing) return;
    // Reduced motion has no exit to wait for.
    if (isCalm()) {
      dlg?.close();
      open = false;
      return;
    }
    closing = true;
    setTimeout(() => {
      dlg?.close();
      closing = false;
      open = false;
    }, 120);
  }
</script>

<dialog
  bind:this={dlg}
  class:closing
  aria-labelledby={id}
  style:--w="{width}px"
  oncancel={(e) => {
    e.preventDefault();
    shut();
  }}
  onclick={(e) => {
    if (e.target === dlg) shut();
  }}
>
  <header>
    <h2 {id}>{title}</h2>
    <button class="btn quiet sm icon" type="button" title="Close" aria-label="Close" onclick={shut}><Icon name="x" size={15} /></button>
  </header>
  <div class="body">{@render children()}</div>
  {#if footer}<footer>{@render footer()}</footer>{/if}
</dialog>

<style>
  /* Obsidian dialog: opaque (no blur behind it), a hairline rim, the top lip, a deep shadow.
     It settles from 98.5% in 180ms and leaves in 120ms. */
  dialog {
    padding: 0;
    border: 1px solid rgb(255 255 255 / 0.1);
    border-radius: 14px;
    background: var(--bg-dialog);
    color: var(--text);
    box-shadow:
      var(--bevel-top),
      var(--shadow-dialog);
    width: min(var(--w), calc(100vw - 48px));
    overflow: hidden;
    animation: sheet-in 180ms var(--ease-out) backwards;
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.72);
    animation: fade-in 180ms var(--ease-out) backwards;
  }
  dialog.closing {
    animation: sheet-out 120ms var(--ease-in) both;
  }
  dialog.closing::backdrop {
    animation: fade-out 120ms var(--ease-in) both;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 16px 12px 0 20px;
  }
  h2 {
    margin: 0;
    font: 600 16px / 1.3 var(--face-ui);
    letter-spacing: -0.015em;
  }
  .body {
    padding: 12px 20px 20px;
    font-size: var(--t-sm);
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--s-2);
    padding: 12px 20px;
    background: var(--bg-overlay);
    border-top: 1px solid var(--border-subtle);
  }
  @keyframes sheet-in {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.985);
    }
  }
  @keyframes sheet-out {
    to {
      opacity: 0;
      transform: translateY(4px) scale(0.985);
    }
  }
  @media (forced-colors: active) {
    dialog {
      border-color: CanvasText;
    }
  }
  @keyframes fade-in {
    from {
      opacity: 0;
    }
  }
  @keyframes fade-out {
    to {
      opacity: 0;
    }
  }
</style>
