<script lang="ts">
  /** Shared Obsidian Press yes/no prompt dialog (used for available updates and new default models).
   *  Native <dialog> traps focus; initial focus is always placed on the No button so a stray Enter
   *  or Space never installs or changes anything, and Esc always means No. */
  import type { Snippet } from "svelte";
  import Loader from "./Loader.svelte";
  import { isCalm } from "../lib/motion";

  let {
    open = $bindable(false),
    title,
    yesLabel,
    noLabel,
    busy = false,
    busyLabel = "Working…",
    progress,
    width = 460,
    children,
    onyes,
    onno,
    onclosed,
  }: {
    open?: boolean;
    title: string;
    yesLabel: string;
    noLabel: string;
    busy?: boolean;
    busyLabel?: string;
    /** When defined while busy, renders a 2px progress hairline (0–100, or null when indeterminate). */
    progress?: number | null;
    width?: number;
    children?: Snippet;
    onyes: () => void | Promise<void>;
    onno: () => void | Promise<void>;
    onclosed?: () => void;
  } = $props();

  const uid = $props.id();
  const titleId = `prompt-title-${uid}`;

  let dlg: HTMLDialogElement;
  let noBtn: HTMLButtonElement;
  let closing = $state(false);
  let running = $state(false);

  const locked = $derived(busy || running);

  $effect(() => {
    if (open && dlg && !dlg.open) {
      closing = false;
      running = false;
      dlg.showModal();
      // Always start focus on No so a stray Enter or Space never triggers Yes.
      noBtn?.focus();
    } else if (!open && dlg?.open) {
      shut(true);
    }
  });

  function shut(force = false) {
    if (!dlg?.open || closing || (locked && !force)) return;
    if (isCalm()) {
      dlg?.close();
      closing = false;
      running = false;
      open = false;
      onclosed?.();
      return;
    }
    closing = true;
    setTimeout(() => {
      dlg?.close();
      closing = false;
      running = false;
      open = false;
      onclosed?.();
    }, 120);
  }

  async function accept() {
    if (locked || closing) return;
    running = true;
    try {
      await onyes();
    } finally {
      running = false;
      shut(true);
    }
  }

  async function decline() {
    if (locked || closing) return;
    running = true;
    try {
      await onno();
    } finally {
      running = false;
      shut(true);
    }
  }
</script>

<dialog
  bind:this={dlg}
  class:closing
  aria-labelledby={titleId}
  style:--w="{width}px"
  oncancel={(e) => {
    e.preventDefault();
    void decline();
  }}
  onclose={() => {
    // shut() sets open to false before this event arrives. Otherwise the browser closed the dialog
    // itself (a second Esc can't be cancelled): keep it up while working, else treat it as No.
    if (!open) return;
    if (locked) {
      dlg.showModal();
      noBtn?.focus();
      return;
    }
    void Promise.resolve(onno()).finally(() => {
      closing = false;
      running = false;
      open = false;
      onclosed?.();
    });
  }}
  onclick={(e) => {
    if (e.target === dlg) void decline();
  }}
>
  <div class="sheet">
    <h2 id={titleId}>{title}</h2>
    {#if children}
      <div class="content">{@render children()}</div>
    {/if}
  </div>
  {#if locked && progress !== undefined}
    <div
      class="meter"
      class:indeterminate={progress == null}
      role="progressbar"
      aria-label={busyLabel}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={progress ?? undefined}
    >
      <i style:transform={progress != null ? `scaleX(${Math.min(100, Math.max(0, progress)) / 100})` : undefined}></i>
    </div>
  {/if}
  <footer class="actions">
    <button bind:this={noBtn} class="btn quiet" type="button" disabled={locked} onclick={() => void decline()}>{noLabel}</button>
    <button class="btn primary" type="button" disabled={locked} onclick={() => void accept()}>
      {#if locked}
        <Loader /><span class="num">{busyLabel}</span>
      {:else}
        {yesLabel}
      {/if}
    </button>
  </footer>
</dialog>

<style>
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
  .sheet {
    padding: 18px 20px 18px;
  }
  h2 {
    margin: 0;
    font: 600 16px / 1.35 var(--face-ui);
    letter-spacing: -0.015em;
    text-wrap: pretty;
  }
  .content {
    margin-top: 8px;
    color: var(--text-2);
    font-size: var(--t-sm);
    line-height: 1.55;
  }
  /* Download progress: the same 2px pearl hairline used in Settings › About. */
  .meter {
    height: 2px;
    background: rgb(255 255 255 / 0.08);
    overflow: hidden;
  }
  .meter i {
    display: block;
    height: 100%;
    background: var(--primary-bg);
    transform-origin: left;
    transition: transform 160ms linear;
  }
  .meter.indeterminate i {
    width: 38%;
    animation: slide 1.1s var(--ease-in-out) infinite;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--s-2);
    padding: 12px 20px;
    background: var(--bg-overlay);
    border-top: 1px solid var(--border-subtle);
  }
  @keyframes slide {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(320%);
    }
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
  @media (forced-colors: active) {
    dialog {
      border-color: CanvasText;
    }
  }
</style>
