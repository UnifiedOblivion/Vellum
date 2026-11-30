<script lang="ts" module>
  import type { Piece } from "../lib/diff";

  /** Pieces regrouped for display: a run of removed words becomes one seam. */
  export type Shown =
    | { kind: "same"; text: string }
    | { kind: "cut"; words: string[] }
    | { kind: "changed"; from: string; to: string }
    | { kind: "added"; text: string };

  export function group(pieces: Piece[]): Shown[] {
    const out: Shown[] = [];
    for (const p of pieces) {
      const last = out[out.length - 1];
      if (p.kind === "struck") {
        if (last?.kind === "cut") last.words.push(p.text);
        else out.push({ kind: "cut", words: [p.text] });
      } else out.push(p);
    }
    return out;
  }

  export function tally(pieces: Piece[] | null) {
    const t = { removed: 0, changed: 0, added: 0 };
    for (const p of pieces ?? []) {
      if (p.kind === "struck") t.removed++;
      else if (p.kind === "changed") t.changed++;
      else if (p.kind === "added" && p.text !== "\n") t.added++;
    }
    return t;
  }
</script>

<script lang="ts">
  import { wordDiff } from "../lib/diff";
  import Icon from "./Icon.svelte";

  /** A cleaned transcript with what cleanup changed made visible.
   *  clean (default): the finished text; words cleanup wrote are lit in the main colour with a
   *  soft underline, a fine rose notch marks where words were removed, and hovering either shows
   *  what was said.
   *  edits: the full redline as editorial proof-marks, wash only: removed words struck through on
   *  a rose wash, new words on a wash of the main colour, a return-key mark where cleanup started
   *  a new line. */
  let {
    raw,
    text,
    marks = true,
    view = "clean",
    summary = false,
    focus = null,
  }: {
    raw: string;
    text: string;
    marks?: boolean;
    view?: "clean" | "edits";
    summary?: boolean;
    /** Index into group(wordDiff(raw, text)) of the change to light up (from History's ledger). */
    focus?: number | null;
  } = $props();

  const pieces = $derived(marks && raw && raw !== text ? wordDiff(raw, text) : null);
  const shown = $derived(pieces ? group(pieces) : null);
  const count = $derived(tally(pieces));
  const quote = (s: string) => `“${s}”`;
</script>

<p class="ms" class:edits={view === "edits"}>
  {#if shown}
    {#each shown as p, i (i)}
      {#if p.kind === "same"}{#if p.text === "\n"}{"\n"}{:else}{p.text}{" "}{/if}{:else if view === "clean"}{#if p.kind === "changed"}<span class="lit" class:hl={focus === i} data-tip="Original: {quote(p.from)}" style:--d={Math.min(i, 30)}>{p.to}</span>{" "}{:else if p.kind === "added"}{#if p.text === "\n"}{"\n"}{:else}<span class="lit" class:hl={focus === i} data-tip="Added by cleanup" style:--d={Math.min(i, 30)}>{p.text}</span>{" "}{/if}{:else}<span class="seam" class:hl={focus === i} data-tip="Removed: {quote(p.words.join(' '))}" role="img" aria-label="Removed {p.words.join(' ')}" style:--d={Math.min(i, 30)}></span>{" "}{/if}{:else if p.kind === "changed"}<span class="pair" class:hl={focus === i}><del style:--d={Math.min(i, 30)}>{p.from}</del><ins style:--d={Math.min(i, 30)}>{p.to}</ins></span>{" "}{:else if p.kind === "added"}{#if p.text === "\n"}<span class="ret" class:hl={focus === i} title="New line"><Icon name="returnKey" size={12} /></span>{"\n"}{:else}<ins class:hl={focus === i} style:--d={Math.min(i, 30)}>{p.text}</ins>{" "}{/if}{:else}<del class:hl={focus === i} style:--d={Math.min(i, 30)}>{p.words.join(" ")}</del>{" "}{/if}
    {/each}
  {:else}
    {text}
  {/if}
</p>
{#if summary && pieces}
  <div class="tally num">
    {#if count.removed}<span class="tag t-cut"><Icon name="minus" size={12} />{count.removed} removed</span>{/if}
    {#if count.changed}<span class="tag t-chg"><Icon name="swap" size={12} />{count.changed} rewritten</span>{/if}
    {#if count.added}<span class="tag t-add"><Icon name="plus" size={12} />{count.added} added</span>{/if}
  </div>
{/if}

<style>
  p {
    margin: 0;
    white-space: pre-wrap;
  }

  /* ---------- clean read ---------- */
  .lit {
    position: relative;
    color: var(--live-2);
    text-decoration: underline;
    text-decoration-color: rgb(var(--live-2-rgb) / 0.4);
    text-decoration-thickness: 1px;
    text-underline-offset: 0.3em;
    cursor: help;
    animation: lit-in 900ms var(--ease-out) backwards;
    animation-delay: calc(160ms + var(--d, 0) * 16ms);
  }
  @keyframes lit-in {
    from {
      color: #fff;
      text-shadow: 0 0 14px rgb(var(--live-2-rgb) / 0.9);
      text-decoration-color: transparent;
    }
  }
  /* where words were removed: a fine notch in the line */
  .seam {
    position: relative;
    display: inline-block;
    width: 7px;
    height: 0.95em;
    margin: 0 1px;
    vertical-align: -0.12em;
    cursor: help;
  }
  .seam::before {
    content: "";
    position: absolute;
    left: 3px;
    top: 0;
    bottom: 0;
    width: 1.5px;
    border-radius: 1px;
    background: linear-gradient(to bottom, rgb(var(--danger-rgb) / 0.9), rgb(var(--danger-rgb) / 0.25));
    transform-origin: bottom;
    animation: seam-in 520ms var(--ease-out) backwards;
    animation-delay: calc(160ms + var(--d, 0) * 16ms);
  }
  .seam:hover::before {
    background: var(--danger);
  }
  @keyframes seam-in {
    from {
      transform: scaleY(0);
    }
  }
  /* what was said, on hover */
  [data-tip]::after {
    content: attr(data-tip);
    position: absolute;
    left: 50%;
    bottom: calc(100% + 6px);
    transform: translate(-50%, 4px);
    padding: 5px 9px;
    border-radius: 7px;
    background: #19191e;
    box-shadow:
      0 0 0 1px rgb(255 255 255 / 0.11),
      var(--bevel-top),
      0 8px 24px rgb(0 0 0 / 0.75);
    color: var(--text);
    font: 500 var(--t-xs)/1.2 var(--face-ui);
    white-space: nowrap;
    text-decoration: none;
    text-shadow: none;
    opacity: 0;
    pointer-events: none;
    transition:
      opacity 140ms,
      transform 200ms var(--ease-out);
    z-index: 5;
  }
  [data-tip]:hover::after {
    opacity: 1;
    transform: translate(-50%, 0);
  }

  /* ---------- redline ---------- */
  /* Proof-marks, not capsules: a wash behind the words and nothing around them. */
  del,
  ins {
    text-decoration: none;
    border-radius: var(--r-xs);
    padding: 1px 3px;
    margin: 0 1px;
    -webkit-box-decoration-break: clone;
    box-decoration-break: clone;
    animation: mark-in 360ms var(--ease-out) backwards;
    animation-delay: calc(var(--d, 0) * 12ms);
  }
  del {
    /* Struck but still readable: what you said should be legible under the line. */
    color: rgb(var(--text-rgb) / 0.62);
    background: rgb(var(--danger-rgb) / 0.13);
    text-decoration: line-through;
    text-decoration-color: rgb(var(--danger-rgb) / 0.75);
    text-decoration-thickness: 1px;
  }
  ins {
    color: var(--live-pale);
    background: rgb(var(--live-rgb) / 0.16);
  }
  del + ins {
    margin-left: 2px;
  }
  @keyframes mark-in {
    from {
      opacity: 0;
    }
  }
  .ret {
    display: inline-grid;
    place-items: center;
    width: 20px;
    height: 18px;
    margin-left: 3px;
    vertical-align: -0.15em;
    border-radius: var(--r-xs);
    color: var(--live-2);
    background: rgb(var(--live-rgb) / 0.16);
  }
  .edits {
    line-height: 1.9;
  }

  /* ---------- the change the ledger points at ---------- */
  .hl,
  .pair.hl > * {
    transition:
      box-shadow var(--dur-panel) var(--ease-out),
      background var(--dur-panel);
  }
  /* The ledger's spotlight: the wash deepens and one crisp ring closes round the edit. */
  .lit.hl {
    color: var(--text);
    background: rgb(var(--live-rgb) / 0.26);
    border-radius: var(--r-xs);
    box-shadow: 0 0 0 2px rgb(var(--live-rgb) / 0.26);
  }
  .seam.hl::before {
    left: 2.5px;
    width: 2.5px;
    background: var(--danger);
  }
  del.hl,
  .pair.hl del {
    box-shadow: inset 0 0 0 1px rgb(var(--danger-rgb) / 0.7);
    background: rgb(var(--danger-rgb) / 0.22);
  }
  ins.hl,
  .pair.hl ins,
  .ret.hl {
    box-shadow: inset 0 0 0 1px rgb(var(--live-rgb) / 0.8);
    background: rgb(var(--live-rgb) / 0.3);
  }

  .tally {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    margin-top: var(--s-2);
  }
</style>
