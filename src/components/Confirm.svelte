<script lang="ts">
  /** A protected-focus question for actions that cannot be undone. Native <dialog>, so focus is
   *  trapped and Esc cancels; it rises out of a darkened page and leaves faster than it came. */
  import { toast } from "../lib/toast.svelte";
  let {
    open = $bindable(false),
    title,
    body,
    confirm,
    danger = true,
    onconfirm,
  }: { open?: boolean; title: string; body?: string; confirm: string; danger?: boolean; onconfirm: () => void | Promise<void> } = $props();
  // Several confirms can be on one page; each dialog names its own title.
  const uid = $props.id();
  const titleId = `confirm-title-${uid}`;

  let dlg: HTMLDialogElement;
  let closing = $state(false);
  // From the first click on the action until the dialog has closed, nothing else in it
  // responds: no second run of the action, and no "Keep" that the action would ignore.
  let busy = $state(false);

  $effect(() => {
    if (open && dlg && !dlg.open) {
      closing = false;
      busy = false;
      dlg.showModal();
    } else if (!open && dlg?.open) {
      close(true);
    }
  });

  function close(force = false) {
    if (closing || (busy && !force)) return;
    closing = true;
    setTimeout(() => {
      dlg?.close();
      closing = false;
      busy = false;
      open = false;
    }, 120);
  }
  async function go() {
    if (busy || closing) return;
    busy = true;
    try {
      await onconfirm();
    } catch (err) {
      toast(String(err), "error");
    } finally {
      close(true);
    }
  }
</script>

<dialog
  bind:this={dlg}
  class:closing
  aria-labelledby={titleId}
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
  onclick={(e) => {
    if (e.target === dlg) close();
  }}
>
  <div class="sheet">
    <h2 id={titleId}>{title}</h2>
    {#if body}<p class="body">{body}</p>{/if}
  </div>
  <footer class="actions">
    <button class="btn quiet" disabled={busy} onclick={() => close()}>Cancel</button>
    <button class="btn" class:danger class:solid={danger} disabled={busy} onclick={go}>{confirm}</button>
  </footer>
</dialog>

<style>
  /* The same obsidian dialog as Modal: hairline rim, top lip, deep shadow, a footer band. */
  dialog {
    padding: 0;
    border: 1px solid rgb(255 255 255 / 0.1);
    border-radius: 14px;
    background: var(--bg-dialog);
    color: var(--text);
    box-shadow:
      var(--bevel-top),
      var(--shadow-dialog);
    width: min(420px, calc(100vw - 48px));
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
  .sheet {
    padding: 18px 20px 20px;
  }
  h2 {
    margin: 0;
    font: 600 16px / 1.3 var(--face-ui);
    letter-spacing: -0.015em;
  }
  .body {
    margin: 6px 0 0;
    color: var(--text-2);
    font-size: var(--t-sm);
    line-height: 1.55;
    text-wrap: pretty;
  }
  .actions {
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
