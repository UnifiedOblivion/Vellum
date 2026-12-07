<script lang="ts">
  import type { Snippet } from "svelte";
  import type { CleanupSettings } from "../lib/api";
  import { previewCleanup, previewLong, SAMPLE_RAW, LONG_RAW } from "../lib/preview";
  import { wordDiff } from "../lib/diff";
  import Segmented from "./Segmented.svelte";
  import Switch from "./Switch.svelte";
  import Icon from "./Icon.svelte";
  import Manuscript, { tally } from "./Manuscript.svelte";

  let {
    value = $bindable(),
    onchange,
    compact = false,
    children,
  }: {
    value: CleanupSettings;
    onchange: () => void;
    compact?: boolean;
    /** Drawn between the proof sheet and the controls (an app style's name and apps). */
    children?: Snippet;
  } = $props();

  const llm = $derived(value.level === "standard" || value.level === "polished");
  const raw = $derived(value.level === "raw");
  /** Which sample the proof sets: a sentence, or a longer update that rambles (so the cut shows). */
  let sample = $state<"short" | "long">("short");
  const said = $derived(sample === "long" ? LONG_RAW : SAMPLE_RAW);
  const preview = $derived(sample === "long" ? previewLong(value) : previewCleanup(value));
  const count = $derived(tally(preview !== said ? wordDiff(said, preview) : null));
  /** How much shorter cleanup leaves it: words said, words written. */
  const wordsIn = (t: string) => t.split(/\s+/).filter(Boolean).length;
  const cut = $derived.by(() => {
    const from = wordsIn(said);
    const to = wordsIn(preview);
    return { from, to, pct: from ? Math.round((1 - to / from) * 100) : 0 };
  });
  /** The proof as a redline (every change marked) or as the clean read it becomes. */
  let view = $state<"edits" | "clean">("edits");
  const ch = () => onchange();
  function setMinWords(n: number) {
    if (!Number.isFinite(n)) return;
    const words = Math.min(50, Math.max(0, Math.round(n)));
    if (words === value.llmMinWords) return;
    value.llmMinWords = words;
    ch();
  }
</script>

{#snippet needs(what: "llm" | "raw")}
  <span class="needs">{what === "llm" ? "Requires Standard or Polished" : "Off in Raw"}</span>
{/snippet}

<div class="editor" class:compact>
  <!-- The proof sheet: the sample dictation set in the book face, re-set the moment a control
       changes. It stays pinned above the controls while they scroll under it. -->
  <div class="proof-wrap">
    <aside class="proof" aria-label="Preview">
      <div class="proof-head">
        <span class="proof-title">Preview</span>
        <span class="proof-note">Sample preview. Live cleanup may vary.</span>
        <span class="proof-view">
          <Segmented
            label="Preview sample"
            bind:value={sample}
            options={[
              { value: "short", label: "Short", desc: "One sentence with fillers and a self-correction." },
              { value: "long", label: "Long", desc: "A longer spoken update that rambles, to show how much these settings shorten." },
            ]}
          />
          <Segmented
            label="Preview display"
            bind:value={view}
            options={[
              { value: "edits", label: "Changes", desc: "Show every cleanup edit inline: quiet strikes for removed words, underlined rewrites." },
              { value: "clean", label: "Clean", desc: "Final text as inserted, with hover hints where words changed." },
            ]}
          />
        </span>
      </div>
      <div class="proof-text" class:long={sample === "long"}><Manuscript raw={said} text={preview} {view} /></div>
      <div class="proof-foot num" aria-live="polite">
        <span class="cut-k" title="How much shorter cleanup leaves this sample"
          ><b>{cut.from}</b> words said<Icon name="arrowRight" size={11} /><b>{cut.to}</b> written{#if cut.pct > 0}<span class="pct">{cut.pct}% shorter</span>{/if}</span
        >
        {#if count.removed || count.changed || count.added}
          {#if count.removed}<span class="tally-k t-cut"><Icon name="minus" size={11} /><b>{count.removed}</b> removed</span>{/if}
          {#if count.changed}<span class="tally-k t-chg"><Icon name="swap" size={11} /><b>{count.changed}</b> rewritten</span>{/if}
          {#if count.added}<span class="tally-k t-add"><Icon name="plus" size={11} /><b>{count.added}</b> added</span>{/if}
        {:else}
          <span class="tally-k"><Icon name="check" size={11} />No cleanup changes</span>
        {/if}
      </div>
    </aside>
  </div>

  {@render children?.()}

  <div class="rows controls">
    <div class="row">
      <div>
        <div class="row-label">Cleanup level</div>
        <div class="row-help">
          {#if value.level === "raw"}Exact speech-to-text output with no changes.
          {:else if value.level === "light"}Instant cleanup on this PC: removes fillers and stutters, runs spoken commands, and applies your dictionary. No AI pass.
          {:else if value.level === "standard"}Runs Light cleanup, then an AI pass for punctuation, grammar, and self-corrections while keeping your phrasing.
          {:else}Rewrites speech into structured prose in your selected tone while preserving facts and names.{/if}
        </div>
      </div>
      <div class="row-control">
        <Segmented
          label="Cleanup level"
          bind:value={value.level}
          onchange={ch}
          options={[
            { value: "raw", label: "Raw", desc: "Exact speech-to-text output. Instant, with no AI cleanup cost." },
            { value: "light", label: "Light", desc: "Removes fillers and stutters and applies your dictionary on this PC. Instant and free." },
            { value: "standard", label: "Standard", desc: "Adds an AI pass for punctuation, grammar, and self-corrections. Billed via OpenRouter." },
            { value: "polished", label: "Polished", desc: "Rewrites into structured prose in your selected tone. Slowest option; billed via OpenRouter." },
          ]}
        />
      </div>
    </div>

    <div class="row" class:off={raw}>
      <div>
        <div class="row-label">Filler words{#if raw}{@render needs("raw")}{/if}</div>
        <div class="row-help">Remove hesitations (um, uh, er), or also strip conversational fillers like "you know" and "I mean".</div>
      </div>
      <div class="row-control">
        <Segmented
          label="Filler words"
          bind:value={value.fillers}
          onchange={ch}
          cumulative
          options={[
            { value: "keep", label: "Keep" },
            { value: "hesitations", label: "Hesitations" },
            { value: "all", label: "Verbal fillers" },
          ]}
        />
      </div>
    </div>

    <div class="row" class:off={raw}>
      <div>
        <div class="row-label">Repetition{#if raw}{@render needs("raw")}{/if}</div>
        <div class="row-help">
          Remove stutters and false starts ("I think we should, we should"). Restated points also condenses repeated ideas.
        </div>
      </div>
      <div class="row-control">
        <Segmented
          label="Repetition"
          bind:value={value.redundancy}
          onchange={ch}
          cumulative
          options={[
            { value: "off", label: "Keep" },
            { value: "repeats", label: "Stutters" },
            { value: "concise", label: "Restated points", disabled: !llm, hint: llm ? undefined : "Requires Standard or Polished" },
          ]}
        />
      </div>
    </div>

    <div class="row" class:off={!llm}>
      <div>
        <div class="row-label">Apply self-corrections{#if !llm}{@render needs("llm")}{/if}</div>
        <div class="row-help">"Thursday, no wait, Friday" becomes "Friday".</div>
      </div>
      <div class="row-control"><Switch label="Apply self-corrections" bind:checked={value.selfCorrections} onchange={ch} /></div>
    </div>

    <div class="row" class:off={raw}>
      <div>
        <div class="row-label">Spoken commands{#if raw}{@render needs("raw")}{/if}</div>
        <div class="row-help">Say "new line", "new paragraph", or "bullet point" to format while dictating.</div>
      </div>
      <div class="row-control"><Switch label="Spoken commands" bind:checked={value.spokenFormatting} onchange={ch} /></div>
    </div>

    <div class="row" class:off={!llm}>
      <div>
        <div class="row-label">Smart formatting{#if !llm}{@render needs("llm")}{/if}</div>
        <div class="row-help">Format spoken lists as bullets and write out numbers, dates, emails, and links.</div>
      </div>
      <div class="row-control"><Switch label="Smart formatting" bind:checked={value.smartFormatting} onchange={ch} /></div>
    </div>

    <div class="row" class:off={!llm}>
      <div>
        <div class="row-label">Tone{#if !llm}{@render needs("llm")}{/if}</div>
        <div class="row-help">Natural preserves your wording. Other tones adjust phrasing, most noticeably with Polished.</div>
      </div>
      <div class="row-control">
        <select class="select ctl" bind:value={value.tone} onchange={ch} aria-label="Tone">
          <option value="natural">Natural</option>
          <option value="casual">Casual</option>
          <option value="professional">Professional</option>
          <option value="concise">Concise</option>
        </select>
      </div>
    </div>

    {#if !compact}
      <div class="row stack" class:off={!llm}>
        <div>
          <div class="row-label">Custom instructions{#if !llm}{@render needs("llm")}{/if}</div>
          <div class="row-help">Extra rules for the AI cleanup pass, such as "Use British spelling", "Write 'k8s' as Kubernetes", or "Keep sentences short".</div>
        </div>
        <textarea class="textarea" rows="2" bind:value={value.customInstructions} oninput={ch} placeholder="Optional" aria-label="Custom instructions"></textarea>
      </div>

      <div class="row" class:off={!llm}>
        <div>
          <div class="row-label">Skip AI cleanup for short phrases{#if !llm}{@render needs("llm")}{/if}</div>
          <div class="row-help">Dictations shorter than this word count use local Light cleanup only, so short replies insert immediately.</div>
        </div>
        <div class="row-control">
          <!-- Not bind:value: an emptied or out-of-range field would save null or 999, which the
               settings file rejects. A whole number from 0 to 50 is kept; leaving the field
               shows the kept value again. -->
          <input
            class="input num words-in"
            type="number"
            min="0"
            max="50"
            value={value.llmMinWords}
            oninput={(e) => setMinWords(e.currentTarget.valueAsNumber)}
            onchange={(e) => (e.currentTarget.value = String(value.llmMinWords))}
            aria-label="Minimum words for AI cleanup"
          />
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  /* The editor measures itself: in a narrow pane each row puts its control under its words. */
  .editor {
    container: editor / inline-size;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  /* ---------- the proof sheet ----------
     Pinned under the top bar while the controls scroll; a band of canvas above and below it so
     rows never show in the gap as they pass under. */
  .proof-wrap {
    position: sticky;
    top: 0;
    z-index: 2;
    margin: -12px 0 -2px;
    padding: 12px 0 2px;
    background: var(--bg-canvas);
  }
  /* rows passing under the sheet fade out against its foot instead of being cut */
  .proof-wrap::after {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    top: 100%;
    height: 14px;
    background: linear-gradient(var(--bg-canvas), rgb(10 10 11 / 0));
    pointer-events: none;
  }
  .proof {
    padding: 14px 18px 13px;
    border-radius: var(--r-lg);
    background: var(--pane);
    border: 1px solid var(--border);
    border-top-color: var(--border-lit);
  }
  .proof-head {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 12px;
    padding-bottom: 10px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .proof-title {
    font: 600 var(--t-sm) / 1 var(--face-ui);
    color: var(--text);
  }
  .proof-note {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    color: var(--text-3);
    font-size: var(--t-xs);
  }
  .proof-view {
    margin-left: auto;
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  /* The long sample shows whole at the usual widths (up to nine lines, or a third of the window
     on a short one) and scrolls inside the sheet past that, so the controls keep their place. */
  .proof-text.long {
    max-height: max(calc(1.72 * 15.5px * 5), min(calc(1.72 * 15.5px * 9), 34vh));
    overflow-y: auto;
    overscroll-behavior: contain;
    padding-right: 6px;
  }
  .cut-k {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-right: auto;
    color: var(--text-3);
  }
  .cut-k b {
    color: var(--text);
    font-weight: 600;
  }
  .cut-k :global(.icon) {
    color: var(--text-4);
  }
  .cut-k .pct {
    margin-left: 5px;
    color: var(--text-2);
  }
  .proof :global(.ms) {
    font-size: 15.5px;
    line-height: 1.78;
    min-height: calc(1.78em * 3);
  }
  .proof-foot {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 14px;
    margin-top: 12px;
    padding-top: 10px;
    border-top: 1px solid var(--border-subtle);
    font: 500 11.5px / 1 var(--face-ui);
  }

  /* ---------- the controls ---------- */
  .ctl {
    width: 180px;
  }
  .words-in {
    width: 76px;
  }
  /* A row that does nothing at this level steps back, and says why in a quiet badge. */
  .needs {
    display: inline-flex;
    align-items: center;
    height: 18px;
    margin-left: 8px;
    padding: 0 6px;
    border-radius: var(--r-xs);
    vertical-align: 1px;
    background: rgb(255 255 255 / 0.05);
    color: var(--text-3);
    font: 500 10.5px / 1 var(--face-ui);
    letter-spacing: 0.005em;
    white-space: nowrap;
  }
  .row.off .row-label {
    color: var(--text-2);
  }
  .row.off .row-help,
  .row.off .row-control,
  .row.off .textarea {
    opacity: 0.42;
    transition: opacity var(--dur-std) var(--ease-std);
  }
  .row.off:hover .row-help,
  .row.off:hover .row-control,
  .row.off:focus-within .row-help,
  .row.off:focus-within .row-control,
  .row.off:hover .textarea,
  .row.off:focus-within .textarea {
    opacity: 0.75;
  }

  /* Narrow: a row with a wide control puts it under its words; a switch stays beside them. */
  @container editor (max-width: 540px) {
    .controls .row:not(.stack):has(.select, .input, :global(.seg)) {
      grid-template-columns: minmax(0, 1fr);
      gap: 10px;
    }
    .controls .row:has(.select, .input, :global(.seg)) .row-control {
      justify-content: flex-start;
    }
    .proof-note {
      display: none;
    }
  }
  /* A short window keeps the sheet in the flow, so the controls get the height. */
  @media (max-height: 640px) {
    .proof-wrap {
      position: static;
    }
  }
</style>
