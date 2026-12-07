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
    color: var(--text);
    text-decoration: underline;
    text-decoration-style: dotted;
    text-decoration-color: rgb(var(--live-2-rgb) / 0.48);
    text-decoration-thickness: 1px;
    text-underline-offset: 0.32em;
    cursor: help;
    transition:
      color var(--dur-fast) var(--ease-std),
      text-decoration-color var(--dur-fast) var(--ease-std);
  }
  .lit:hover {
    color: var(--live-pale);
    text-decoration-style: solid;
    text-decoration-color: rgb(var(--live-2-rgb) / 0.85);
  }
  /* Quiet baseline marker where words were removed in clean mode: unobtrusive while reading,
     revealing the removed words on hover. */
  .seam {
    position: relative;
    display: inline-block;
    width: 6px;
    height: 0.9em;
    margin: 0;
    vertical-align: -0.1em;
    cursor: help;
  }
  .seam::before {
    content: "";
    position: absolute;
    left: 1.5px;
    bottom: 0.08em;
    width: 3px;
    height: 3px;
    border-radius: 1px;
    background: rgb(var(--danger-rgb) / 0.45);
    transition:
      background var(--dur-fast) var(--ease-std),
      transform var(--dur-fast) var(--ease-std);
  }
  .seam:hover::before {
    background: var(--danger);
    transform: scale(1.35);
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

  /* ---------- editorial diff (Changes / Redline) ---------- */
  /* Calm proofreading typography: no heavy highlighter boxes. Removed words step back with a
     delicate rose strike; rewritten words stay crisp with a refined accent underline. */
  del,
  ins {
    text-decoration: none;
    border-radius: 3px;
    padding: 0 2px;
    margin: 0;
    -webkit-box-decoration-break: clone;
    box-decoration-break: clone;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std),
      box-shadow var(--dur-std) var(--ease-out);
  }
  del {
    color: rgb(var(--text-rgb) / 0.36);
    background: transparent;
    text-decoration: line-through;
    text-decoration-color: rgb(var(--danger-rgb) / 0.56);
    text-decoration-thickness: 1px;
  }
  del:hover {
    color: rgb(var(--text-rgb) / 0.62);
    background: rgb(var(--danger-rgb) / 0.08);
  }
  ins {
    color: color-mix(in oklch, var(--text) 78%, var(--live-pale));
    background: rgb(var(--live-rgb) / 0.07);
    text-decoration: underline;
    text-decoration-color: rgb(var(--live-2-rgb) / 0.58);
    text-decoration-thickness: 1.5px;
    text-underline-offset: 0.28em;
  }
  ins:hover {
    color: var(--text);
    background: rgb(var(--live-rgb) / 0.14);
  }
  del + ins {
    margin-left: 3px;
  }
  .ret {
    display: inline-grid;
    place-items: center;
    width: 19px;
    height: 17px;
    margin-left: 3px;
    vertical-align: -0.14em;
    border-radius: var(--r-xs);
    color: var(--text-2);
    background: rgb(255 255 255 / 0.045);
    box-shadow: inset 0 0 0 1px var(--border-control);
  }
  .edits {
    line-height: 1.84;
  }

  /* ---------- the change the ledger points at ---------- */
  .lit.hl {
    color: var(--text);
    background: rgb(var(--live-rgb) / 0.2);
    border-radius: 3px;
    box-shadow: 0 0 0 1px rgb(var(--live-rgb) / 0.45);
  }
  .seam.hl::before {
    background: var(--danger);
    transform: scale(1.5);
  }
  del.hl,
  .pair.hl del {
    color: rgb(var(--text-rgb) / 0.78);
    background: rgb(var(--danger-rgb) / 0.16);
    box-shadow: inset 0 0 0 1px rgb(var(--danger-rgb) / 0.55);
  }
  ins.hl,
  .pair.hl ins,
  .ret.hl {
    color: var(--text);
    background: rgb(var(--live-rgb) / 0.22);
    box-shadow: inset 0 0 0 1px rgb(var(--live-rgb) / 0.65);
  }

  .tally {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    margin-top: var(--s-2);
  }
</style>
