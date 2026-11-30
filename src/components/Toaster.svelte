<script lang="ts">
  import { toasts, dismissToast } from "../lib/toast.svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "../lib/icons";
  const glyph: Record<string, IconName> = { done: "check", info: "info", error: "alert" };
</script>

<div class="toaster" role="status" aria-live="polite">
  {#each toasts as t (t.id)}
    <button class="toast {t.kind}" class:leaving={t.leaving} onclick={() => dismissToast(t.id)} style:--life="{t.ms}ms">
      <span class="glyph" aria-hidden="true"><Icon name={glyph[t.kind]} size={14} /></span>
      <span class="text">{t.text}</span>
      <span class="life" aria-hidden="true"></span>
    </button>
  {/each}
</div>

<style>
  .toaster {
    position: fixed;
    right: 20px;
    bottom: 20px;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
    z-index: 50;
    pointer-events: none;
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
