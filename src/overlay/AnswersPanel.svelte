<script lang="ts">
  import type { Entry } from "../lib/api";
  import { icons } from "../lib/icons";
  import { relTime } from "../lib/store.svelte";
  import ActionGlyph from "../components/ActionGlyph.svelte";
  import Loader from "../components/Loader.svelte";

  let {
    answers,
    loading = false,
    historyEnabled = true,
    paused = false,
    askKeys = ["Ctrl", "Win", "Shift"],
    closing = false,
    top = false,
    dock = "none",
    surface = "atmospheric",
    pinned = false,
    stamp = 0,
    copiedId = null,
    savedIds = [],
    selectedId = $bindable<number | null>(null),
    el = $bindable<HTMLElement | undefined>(undefined),
    onclose,
    onpin,
    onpaste,
    oncopy,
    onsave,
    onopenprivacy,
    onopenhistory,
  }: {
    answers: Entry[];
    loading?: boolean;
    historyEnabled?: boolean;
    paused?: boolean;
    askKeys?: string[];
    closing?: boolean;
    top?: boolean;
    /** When docked to the left or right screen edge, uses macOS side-notch arch geometry and slide motion. */
    dock?: "none" | "left" | "right";
    /** Surface look matching Settings › Appearance › Notch surface. */
    surface?: "atmospheric" | "obsidian";
    /** Pinned open: outside clicks pass through to the app underneath until unpinned or Esc. */
    pinned?: boolean;
    stamp?: number;
    copiedId?: number | null;
    /** Answers already kept as notes since the pill started: their button reads "Saved". */
    savedIds?: number[];
    selectedId?: number | null;
    el?: HTMLElement | undefined;
    onclose: () => void;
    onpin?: (next: boolean) => void;
    onpaste: (text: string) => void;
    oncopy: (entry: Entry) => void;
    onsave: (entry: Entry) => void;
    onopenprivacy: () => void;
    onopenhistory: () => void;
  } = $props();

  const selected = $derived(selectedId !== null ? (answers.find((a) => a.id === selectedId) ?? null) : null);

  const collapse = (t: string) => t.replace(/\s+/g, " ").trim();

  /** Re-evaluates relative times whenever `stamp` bumps on open or reload, with zero timers at rest. */
  function formatRel(iso: string): string {
    void stamp;
    return relTime(iso);
  }

  /** Local calendar day key + header ("Today", "Yesterday", or "Mon, Dec 5") for day-grouped history. */
  function dayGroup(iso: string, todayStart: number): { key: string; label: string } {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return { key: "earlier", label: "Earlier" };
    const y = d.getFullYear();
    const m = d.getMonth();
    const day = d.getDate();
    const key = `${y}-${m}-${day}`;
    const diffDays = Math.round((todayStart - new Date(y, m, day).getTime()) / 86_400_000);
    if (diffDays <= 0) return { key, label: "Today" };
    if (diffDays === 1) return { key, label: "Yesterday" };
    return { key, label: d.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" }) };
  }

  const grouped = $derived.by(() => {
    void stamp;
    const now = new Date();
    const todayStart = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
    const out: { key: string; label: string; items: Entry[] }[] = [];
    for (const e of answers) {
      const { key, label } = dayGroup(e.createdAt, todayStart);
      const last = out.at(-1);
      if (last && last.key === key) last.items.push(e);
      else out.push({ key, label, items: [e] });
    }
    return out;
  });

  function rowTip(e: Entry): string {
    const parts: string[] = [];
    if (e.app) parts.push(e.app);
    parts.push("Click to read in full");
    return parts.join(" · ");
  }
</script>

{#snippet miniCaps(list: string[])}
  <span class="mini-kc-row">
    {#each list as k}<kbd class="mini-kc" aria-label={k}
        >{#if k === "Win"}<svg class="win-glyph" viewBox="0 0 12 12" fill="currentColor" aria-hidden="true"
            ><rect x="0.5" y="0.5" width="4.8" height="4.8" rx="0.6" /><rect x="6.7" y="0.5" width="4.8" height="4.8" rx="0.6" /><rect x="0.5" y="6.7" width="4.8" height="4.8" rx="0.6" /><rect
              x="6.7"
              y="6.7"
              width="4.8"
              height="4.8"
              rx="0.6"
            /></svg
          >{:else}{k}{/if}</kbd
      >{/each}
  </span>
{/snippet}

<section
  class="answers-panel"
  class:closing
  class:top
  class:dock-left={dock === "left"}
  class:dock-right={dock === "right"}
  class:atmospheric={surface === "atmospheric"}
  class:pinned
  aria-label={selected ? "Assistant answer" : "Recent assistant answers"}
  bind:this={el}
>
  {#if dock === "left" || dock === "right"}
    <svg class="side-ear top" viewBox="0 0 18 18" aria-hidden="true">
      <path class="ear-fill" d="M 0 0 A 18 18 0 0 0 18 18 L 0 18 Z" />
    </svg>
    <svg class="side-ear bot" viewBox="0 0 18 18" aria-hidden="true">
      <path class="ear-fill" d="M 0 0 A 18 18 0 0 0 18 18 L 0 18 Z" />
    </svg>
  {/if}
  <div class="ans-surface">
  {#if selected}
    <header class="ans-head sub">
      <button class="ans-back" type="button" onclick={() => (selectedId = null)}>
        {@html icons.chevron}<span>Answers</span>
      </button>
      <span class="ans-meta">
        {#if selected.app}<span class="ans-meta-app">{selected.app}</span><span class="ans-dot" aria-hidden="true">·</span>{/if}<span class="num">{formatRel(selected.createdAt)}</span>
      </span>
      {#if onpin}
        <button
          class="ans-pin"
          class:on={pinned}
          type="button"
          aria-pressed={pinned}
          aria-label={pinned ? "Unpin Answers panel" : "Keep Answers open"}
          title={pinned ? "Pinned open — click to unpin" : "Keep open while working"}
          onclick={() => onpin(!pinned)}
        >{@html icons.pin}</button>
      {/if}
      <button class="ans-x" type="button" aria-label="Close Answers" title="Close" onclick={onclose}>{@html icons.x}</button>
    </header>
    <div class="ans-read">
      {#if selected.raw.trim()}
        <p class="ans-read-q">{collapse(selected.raw)}</p>
      {/if}
      <p class="ans-read-a">{selected.text.trim()}</p>
    </div>
    <footer class="ans-read-foot">
      <button class="b go" type="button" title="Paste answer at cursor" onclick={() => onpaste(selected.text)}>
        {@html icons.insert}Paste
      </button>
      <button class="b copy-btn" class:ok={copiedId === selected.id} type="button" title={copiedId === selected.id ? "Copied" : "Copy answer"} onclick={() => oncopy(selected)}>
        <span class="b-ico" aria-hidden="true">{@html copiedId === selected.id ? icons.check : icons.copy}</span><span>{copiedId === selected.id ? "Copied" : "Copy"}</span>
      </button>
      {#if savedIds.includes(selected.id)}
        <button class="b ok" type="button" disabled title="Saved to Notes">{@html icons.check}Saved</button>
      {:else}
        <button class="b" type="button" title="Save this answer as a note" onclick={() => onsave(selected)}>{@html icons.note}Save note</button>
      {/if}
      <span class="ans-foot-hint">
        {#if selected.words > 0}
          <span class="num">{selected.words} {selected.words === 1 ? "word" : "words"}</span>
          <span class="ans-dot" aria-hidden="true">·</span>
        {/if}
        <kbd class="mini-kc">Esc</kbd>
      </span>
    </footer>
  {:else}
    <header class="ans-head">
      <span class="ans-head-ico" aria-hidden="true"><ActionGlyph action="ask" size={14} /></span>
      <span class="ans-head-title">Answers</span>
      {#if answers.length}
        <span class="ans-count num">{answers.length}</span>
      {/if}
      <span class="ans-head-end">
        {#if pinned}
          <span class="ans-head-pin-lbl">Pinned</span>
        {:else if answers.length && dock === "none"}
          <span class="ans-head-hint">Click to read</span>
        {/if}
        {#if onpin}
          <button
            class="ans-pin"
            class:on={pinned}
            type="button"
            aria-pressed={pinned}
            aria-label={pinned ? "Unpin Answers panel" : "Keep Answers open"}
            title={pinned ? "Pinned open — click to unpin" : "Keep open while working"}
            onclick={() => onpin(!pinned)}
          >{@html icons.pin}</button>
        {/if}
        <button class="ans-x" type="button" aria-label="Close Answers" title="Close" onclick={onclose}>{@html icons.x}</button>
      </span>
    </header>

    {#if !historyEnabled && answers.length > 0}
      <div class="ans-banner" role="status">
        <span class="ans-banner-ico" aria-hidden="true">{@html icons.info}</span>
        <span class="ans-banner-text">History is off — new answers aren't saved.</span>
        <button class="ans-banner-btn" type="button" onclick={onopenprivacy}>Privacy</button>
      </div>
    {/if}

    {#if loading && answers.length === 0}
      <div class="ans-loading">
        <Loader label="Loading answers" />
      </div>
    {:else if !historyEnabled && answers.length === 0}
      <div class="ans-empty">
        <span class="ans-empty-tile" aria-hidden="true">{@html icons.lock}</span>
        <p class="ans-empty-title">History is turned off</p>
        <p class="ans-empty-copy">Turn on Keep history in Settings › Privacy to save assistant answers.</p>
        <button class="b go ans-empty-cta" type="button" onclick={onopenprivacy}>{@html icons.gear}Open Privacy settings</button>
      </div>
    {:else if answers.length === 0}
      <div class="ans-empty">
        <span class="ans-empty-tile" aria-hidden="true"><ActionGlyph action="ask" size={18} /></span>
        <p class="ans-empty-title">No answers yet</p>
        {#if paused}
          <p class="ans-empty-copy">Shortcuts are paused. Resume them from the pill menu, then hold {@render miniCaps(askKeys)} to ask the assistant.</p>
        {:else}
          <p class="ans-empty-copy">Hold {@render miniCaps(askKeys)} to ask the assistant. Answers stay here to read, copy, or paste.</p>
        {/if}
      </div>
    {:else}
      <div class="ans-list" role="list" aria-label="Recent assistant answers">
        {#each grouped as group (group.key)}
          <div class="ans-day" role="presentation">{group.label}</div>
          {#each group.items as e (e.id)}
            <div class="ans-item" class:copied={copiedId === e.id} role="listitem">
              <button class="ans-open" type="button" title={rowTip(e)} onclick={() => (selectedId = e.id)}>
                <span class="ans-q-row">
                  <span class="ans-q">{e.raw.trim() ? collapse(e.raw) : e.app || "Assistant"}</span>
                  <span class="ans-time num">{formatRel(e.createdAt)}</span>
                </span>
                <span class="ans-a">{collapse(e.text)}</span>
              </button>
              <div class="ans-acts">
                <button
                  class="ans-act"
                  class:ok={copiedId === e.id}
                  type="button"
                  title={copiedId === e.id ? "Copied" : "Copy answer"}
                  aria-label="Copy answer"
                  onclick={() => oncopy(e)}
                >
                  {@html copiedId === e.id ? icons.check : icons.copy}
                </button>
                <button
                  class="ans-act"
                  type="button"
                  title="Paste at cursor"
                  aria-label="Paste answer at cursor"
                  onclick={() => onpaste(e.text)}
                >
                  {@html icons.insert}
                </button>
              </div>
            </div>
          {/each}
        {/each}
      </div>
      <footer class="ans-foot">
        <button class="ans-foot-btn" type="button" title="Open full History in Vellum" onclick={onopenhistory}>
          {@html icons.history}<span>All history</span>
        </button>
        {#if paused}
          <span class="ans-foot-paused">{@html icons.pause}<span>Shortcuts paused</span></span>
        {:else}
          <span class="ans-foot-hint">{@render miniCaps(askKeys)}<span>to ask</span></span>
        {/if}
      </footer>
    {/if}
  {/if}
  </div>
</section>

<style>
  /* Dedicated Answers folio & macOS-style side-notch drawer: ultra-deep obsidian (#08080b),
     concave screen-edge shoulders when docked left/right, crisp dual-contrast edge for light and
     dark desktops, day-grouped scannable rows with top/bottom scroll-fade masks, Pin-open lock,
     and Literata for every answer. Zero idle animations, zero backdrop blur, zero extra windows. */
  .answers-panel {
    position: relative;
    flex: none;
    width: 496px;
    max-width: calc(100vw - 24px);
    max-height: 372px;
    display: flex;
    flex-direction: column;
    border-radius: 16px;
    background: linear-gradient(180deg, #0d0d11 0%, #08080b 100%);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.12),
      inset 0 1px 0 rgb(255 255 255 / 0.09),
      0 0 0 1px rgb(0 0 0 / 0.68),
      0 22px 54px -10px rgb(0 0 0 / 0.86),
      0 6px 18px -4px rgb(0 0 0 / 0.55);
    color: var(--text);
    overflow: visible;
    transform-origin: bottom center;
    animation: ans-open 420ms cubic-bezier(0.16, 1, 0.3, 1) backwards;
  }
  .ans-surface {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    border-radius: inherit;
    overflow: hidden;
    contain: layout style;
  }
  .answers-panel.top {
    transform-origin: top center;
    animation: ans-open-top 420ms cubic-bezier(0.16, 1, 0.3, 1) backwards;
  }
  .answers-panel.closing {
    pointer-events: none;
    animation: ans-close 320ms cubic-bezier(0.22, 1, 0.36, 1) forwards;
  }
  .answers-panel.top.closing {
    animation: ans-close-top 320ms cubic-bezier(0.22, 1, 0.36, 1) forwards;
  }
  /* Side-edge macOS notch drawer: pure jet-black bezel-fused housing with sweeping 18px concave
     top/bottom shoulders and optional atmospheric horizon glow. Generous 456px max height inside
     the 520px overlay window (scaling gracefully in smaller viewports) so both 18px ears and
     soft cast shadows keep clean top & bottom clearance. */
  .answers-panel.dock-left,
  .answers-panel.dock-right {
    box-sizing: border-box;
    width: 348px;
    max-width: calc(100vw - 16px);
    min-height: min(300px, calc(100vh - 60px));
    max-height: min(456px, calc(100vh - 56px));
    background: #000000;
  }
  .answers-panel.dock-left {
    border-radius: 0 26px 26px 0;
    padding: 8px 8px 8px 0;
    box-shadow:
      16px 18px 46px -10px rgb(0 0 0 / 0.88),
      4px 6px 16px -4px rgb(0 0 0 / 0.58);
    transform-origin: left center;
    animation: ans-open-left 500ms cubic-bezier(0.16, 1, 0.3, 1) backwards;
  }
  .answers-panel.dock-right {
    border-radius: 26px 0 0 26px;
    padding: 8px 0 8px 8px;
    box-shadow:
      -16px 18px 46px -10px rgb(0 0 0 / 0.88),
      -4px 6px 16px -4px rgb(0 0 0 / 0.58);
    transform-origin: right center;
    animation: ans-open-right 500ms cubic-bezier(0.16, 1, 0.3, 1) backwards;
  }
  .answers-panel.dock-left .ans-surface {
    border-radius: 0 18px 18px 0;
    background: #09090c;
    box-shadow:
      inset -1px 0 0 rgb(255 255 255 / 0.085),
      inset 0 1px 0 rgb(255 255 255 / 0.095),
      inset 0 -1px 0 rgb(255 255 255 / 0.06);
  }
  .answers-panel.dock-right .ans-surface {
    border-radius: 18px 0 0 18px;
    background: #09090c;
    box-shadow:
      inset 1px 0 0 rgb(255 255 255 / 0.085),
      inset 0 1px 0 rgb(255 255 255 / 0.095),
      inset 0 -1px 0 rgb(255 255 255 / 0.06);
  }
  /* Atmospheric: deep smoked obsidian with only a whisper-slight accent breath at the foot,
     preserving the overall dark aesthetic. */
  .answers-panel.atmospheric .ans-surface {
    background:
      radial-gradient(110% 54% at 50% 118%, rgb(var(--live-rgb) / 0.065) 0%, rgb(var(--live-deep-rgb, 94 76 199) / 0.025) 46%, transparent 72%),
      linear-gradient(180deg, #0c0c0f 0%, #09090c 60%, #07070a 100%);
  }
  .answers-panel.dock-left.atmospheric .ans-surface {
    box-shadow:
      inset -1px 0 0 rgb(255 255 255 / 0.085),
      inset 0 1px 0 rgb(255 255 255 / 0.095),
      inset 0 -1px 0 rgb(var(--live-2-rgb) / 0.06);
  }
  .answers-panel.dock-right.atmospheric .ans-surface {
    box-shadow:
      inset 1px 0 0 rgb(255 255 255 / 0.085),
      inset 0 1px 0 rgb(255 255 255 / 0.095),
      inset 0 -1px 0 rgb(var(--live-2-rgb) / 0.06);
  }
  .answers-panel.dock-left.closing {
    animation: ans-close-left 380ms cubic-bezier(0.22, 1, 0.36, 1) forwards;
  }
  .answers-panel.dock-right.closing {
    animation: ans-close-right 380ms cubic-bezier(0.22, 1, 0.36, 1) forwards;
  }
  /* Concave bezel-blending shoulders on left/right side notch. Pure static SVG, zero filter cost. */
  .side-ear {
    position: absolute;
    width: 18px;
    height: 18px;
    pointer-events: none;
    overflow: visible;
  }
  .side-ear .ear-fill {
    fill: #000000;
  }
  .answers-panel.dock-left .side-ear.top {
    left: 0;
    top: -17.5px;
  }
  .answers-panel.dock-left .side-ear.bot {
    left: 0;
    bottom: -17.5px;
    transform: scaleY(-1);
  }
  .answers-panel.dock-right .side-ear.top {
    right: 0;
    top: -17.5px;
    transform: scaleX(-1);
  }
  .answers-panel.dock-right .side-ear.bot {
    right: 0;
    bottom: -17.5px;
    transform: scale(-1, -1);
  }
  @keyframes ans-open-left {
    from {
      opacity: 0;
      transform: translateX(-40px) scaleX(0.925) scaleY(0.96);
    }
  }
  @keyframes ans-open-right {
    from {
      opacity: 0;
      transform: translateX(40px) scaleX(0.925) scaleY(0.96);
    }
  }
  @keyframes ans-close-left {
    to {
      opacity: 0;
      transform: translateX(-34px) scaleX(0.94) scaleY(0.97);
    }
  }
  @keyframes ans-close-right {
    to {
      opacity: 0;
      transform: translateX(34px) scaleX(0.94) scaleY(0.97);
    }
  }
  @keyframes ans-open {
    from {
      opacity: 0;
      transform: translateY(10px) scale(0.97);
    }
  }
  @keyframes ans-open-top {
    from {
      opacity: 0;
      transform: translateY(-10px) scale(0.97);
    }
  }
  @keyframes ans-close {
    to {
      opacity: 0;
      transform: translateY(8px) scale(0.98);
    }
  }
  @keyframes ans-close-top {
    to {
      opacity: 0;
      transform: translateY(-8px) scale(0.98);
    }
  }

  .num {
    font-variant-numeric: tabular-nums;
  }
  .ans-dot {
    color: var(--text-4);
  }

  /* ---------- header ---------- */
  .ans-head {
    flex: none;
    display: flex;
    align-items: center;
    gap: 7px;
    height: 38px;
    padding: 0 8px 0 14px;
    background: linear-gradient(180deg, rgb(255 255 255 / 0.045), rgb(255 255 255 / 0.01));
    border-bottom: 1px solid rgb(255 255 255 / 0.075);
  }
  .ans-head.sub {
    padding-left: 6px;
  }
  .ans-head-ico {
    display: grid;
    place-items: center;
    width: 14px;
    height: 14px;
    flex: none;
    color: var(--text-2);
  }
  .ans-head-title {
    font: 600 12.5px/1 var(--face-ui);
    letter-spacing: -0.005em;
    color: var(--text);
  }
  /* Machined count badge: a fine rim, a razor top hairline and a shaded foot; pearl tabular figures. */
  .ans-count {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 18px;
    height: 17px;
    padding: 0 5px;
    border-radius: var(--r-soft);
    background: linear-gradient(180deg, #1c1c21 0%, #121215 54%, #0e0e11 100%);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.1),
      inset 0 -1px 0 rgb(0 0 0 / 0.45),
      inset 0 0 0 1px rgb(255 255 255 / 0.07);
    color: var(--text-2);
    font: 600 var(--t-2xs) / 1 var(--face-ui);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.01em;
  }
  .ans-head-end {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }
  .ans-head-hint {
    font: 450 var(--t-2xs) / 1 var(--face-ui);
    color: var(--text-3);
  }
  .ans-head-pin-lbl {
    font: 500 10.5px/1 var(--face-ui);
    color: var(--text-2);
    letter-spacing: 0.01em;
  }
  /* Keep-open pin disc: a machined obsidian disc at rest (rim, top hairline, shaded foot), a pearl
     cap with a dark glyph when engaged. */
  .ans-pin {
    appearance: none;
    flex: none;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: var(--r-pill);
    background-color: rgb(255 255 255 / 0.035);
    background-image: linear-gradient(180deg, rgb(255 255 255 / 0.045), rgb(255 255 255 / 0) 62%);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.09),
      inset 0 -1px 0 rgb(0 0 0 / 0.4),
      inset 0 0 0 1px rgb(255 255 255 / 0.065);
    color: var(--text-3);
    display: grid;
    place-items: center;
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std),
      box-shadow var(--dur-fast) var(--ease-std),
      transform 110ms var(--ease-std);
  }
  .ans-pin:hover {
    background-color: rgb(255 255 255 / 0.075);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.12),
      inset 0 -1px 0 rgb(0 0 0 / 0.4),
      inset 0 0 0 1px rgb(255 255 255 / 0.12);
    color: var(--text);
  }
  .ans-pin:active {
    transform: scale(0.93);
  }
  .ans-pin.on {
    background-color: var(--primary-bg);
    background-image: var(--sheen-pearl);
    box-shadow:
      var(--lip-pearl),
      0 1px 3px rgb(0 0 0 / 0.4);
    color: var(--text-inv);
  }
  .ans-pin.on:hover {
    background-color: #fff;
  }
  .ans-pin :global(svg) {
    width: 12px;
    height: 12px;
  }
  .ans-back {
    appearance: none;
    height: 26px;
    padding: 0 9px 0 6px;
    border: 0;
    border-radius: var(--r-md);
    background: transparent;
    color: var(--text);
    font: 600 12.5px/1 var(--face-ui);
    display: inline-flex;
    align-items: center;
    gap: 4px;
    cursor: pointer;
    flex: none;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .ans-back:hover {
    background: rgb(255 255 255 / 0.06);
  }
  .ans-back :global(svg) {
    width: 14px;
    height: 14px;
    transform: rotate(180deg);
    color: var(--text-3);
  }
  .ans-meta {
    margin-left: auto;
    min-width: 0;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font: 450 var(--t-2xs) / 1.2 var(--face-ui);
    color: var(--text-3);
    white-space: nowrap;
  }
  .ans-meta-app {
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 200px;
  }
  .ans-x {
    appearance: none;
    flex: none;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: var(--r-pill);
    background: transparent;
    color: var(--text-3);
    display: grid;
    place-items: center;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std),
      transform 110ms var(--ease-std);
  }
  .ans-x:hover {
    background: rgb(255 255 255 / 0.09);
    color: var(--text);
  }
  .ans-x:active {
    transform: scale(0.93);
  }
  .ans-x :global(svg) {
    width: 13px;
    height: 13px;
  }

  /* ---------- inline history-off notice when older saved answers still exist ---------- */
  .ans-banner {
    flex: none;
    display: flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 8px 0 14px;
    background: var(--bg-well);
    border-bottom: 1px solid var(--border-subtle);
    font: 450 11.5px/1 var(--face-ui);
    color: var(--text-2);
  }
  .ans-banner-ico {
    display: grid;
    place-items: center;
    width: 13px;
    height: 13px;
    flex: none;
    color: var(--warn);
  }
  .ans-banner-ico :global(svg) {
    width: 13px;
    height: 13px;
  }
  .ans-banner-text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ans-banner-btn {
    appearance: none;
    flex: none;
    height: 22px;
    padding: 0 8px;
    border: 1px solid var(--border-control);
    border-radius: var(--r-sm);
    background: rgb(255 255 255 / 0.04);
    color: var(--text);
    font: 500 11px/1 var(--face-ui);
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std);
  }
  .ans-banner-btn:hover {
    background: rgb(255 255 255 / 0.08);
    border-color: var(--border-strong);
  }

  /* ---------- answers list ---------- */
  .ans-list {
    margin: 0;
    padding: 6px 8px 12px;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 1px;
    /* Soft top & bottom fade masks so scrolling rows dissolve smoothly inside the notch arch. */
    mask-image: linear-gradient(180deg, transparent 0, #000 10px, #000 calc(100% - 16px), transparent 100%);
    -webkit-mask-image: linear-gradient(180deg, transparent 0, #000 10px, #000 calc(100% - 16px), transparent 100%);
  }
  /* Day head: a quiet label on a hairline rule that fades out across the list. */
  .ans-day {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 8px 4px;
    font: 600 10.5px/1.2 var(--face-ui);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.015em;
    color: var(--text-3);
    user-select: none;
  }
  .ans-day::after {
    content: "";
    flex: 1;
    height: 1px;
    background: linear-gradient(90deg, rgb(255 255 255 / 0.075), rgb(255 255 255 / 0) 85%);
  }
  .ans-day:first-child {
    padding-top: 3px;
  }
  .ans-list::-webkit-scrollbar,
  .ans-read::-webkit-scrollbar {
    width: 5px;
    height: 5px;
  }
  .ans-list::-webkit-scrollbar-track,
  .ans-read::-webkit-scrollbar-track {
    background: transparent;
  }
  .ans-list::-webkit-scrollbar-thumb {
    background: transparent;
    border-radius: var(--r-soft-sm);
  }
  .ans-list:hover::-webkit-scrollbar-thumb {
    background: rgb(255 255 255 / 0.14);
  }
  .ans-read::-webkit-scrollbar-thumb {
    background: rgb(255 255 255 / 0.11);
    border-radius: var(--r-soft-sm);
  }
  .ans-read:hover::-webkit-scrollbar-thumb {
    background: rgb(255 255 255 / 0.18);
  }
  .ans-list::-webkit-scrollbar-thumb:hover,
  .ans-read::-webkit-scrollbar-thumb:hover {
    background: rgb(255 255 255 / 0.28);
  }
  .ans-item {
    position: relative;
    border-radius: 11px;
    transition:
      background var(--dur-fast) var(--ease-std),
      transform 110ms var(--ease-std);
  }
  .ans-item:hover {
    background: rgb(255 255 255 / 0.055);
  }
  .ans-item:active {
    transform: scale(0.992);
  }
  .ans-open {
    appearance: none;
    width: 100%;
    padding: 8px 8px 9px;
    border: 0;
    border-radius: var(--r-md);
    background: transparent;
    display: flex;
    flex-direction: column;
    gap: 3px;
    text-align: left;
    cursor: pointer;
    color: inherit;
  }
  .ans-q-row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .ans-q {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: 550 12px/1.35 var(--face-ui);
    color: rgb(244 244 246 / 0.72);
    transition: color var(--dur-fast) var(--ease-std);
  }
  .ans-item:hover .ans-q {
    color: var(--text);
  }
  /* Single-slot row end: timestamp at rest, action buttons crossfade into that slot on hover. */
  .ans-time {
    flex: none;
    font: 500 var(--t-2xs) / 1.35 var(--face-ui);
    color: var(--text-3);
    white-space: nowrap;
    transition: opacity var(--dur-fast) var(--ease-std);
  }
  .ans-item:hover .ans-time,
  .ans-item:focus-within .ans-time,
  .ans-item.copied .ans-time {
    opacity: 0;
  }
  /* Two lines of Literata spanning the full width of the row; clicking opens the full reader. */
  .ans-a {
    overflow: hidden;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow-wrap: anywhere;
    font: 400 13.5px/1.48 var(--face-book);
    font-optical-sizing: auto;
    color: rgb(244 244 246 / 0.88);
    transition: color var(--dur-fast) var(--ease-std);
  }
  .ans-item:hover .ans-a {
    color: var(--text);
  }
  .ans-acts {
    position: absolute;
    top: 5px;
    right: 6px;
    display: inline-flex;
    align-items: center;
    gap: 2px;
    opacity: 0;
    pointer-events: none;
    transform: translateX(4px);
    transition:
      opacity var(--dur-fast) var(--ease-std),
      transform var(--dur-fast) var(--ease-out);
  }
  .ans-item:hover .ans-acts,
  .ans-item:focus-within .ans-acts,
  .ans-item.copied .ans-acts {
    opacity: 1;
    pointer-events: auto;
    transform: translateX(0);
  }
  .ans-act {
    appearance: none;
    width: 22px;
    height: 22px;
    padding: 0;
    border: 0;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text-2);
    display: grid;
    place-items: center;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std),
      transform var(--dur-fast) var(--ease-std);
  }
  .ans-act :global(svg) {
    width: 13px;
    height: 13px;
  }
  .ans-act:hover {
    background: rgb(255 255 255 / 0.11);
    color: var(--text);
  }
  .ans-act:active {
    transform: scale(0.93);
  }
  .ans-act.ok {
    color: var(--ok);
  }

  /* ---------- full answer reader ---------- */
  .ans-read {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 12px 14px 14px;
    user-select: text;
    animation: ans-sub-in 140ms var(--ease-out) backwards;
  }
  @keyframes ans-sub-in {
    from {
      opacity: 0;
      transform: translateX(8px);
    }
  }
  .ans-read-q {
    margin: 0 0 9px;
    color: var(--text-3);
    font: 500 12.5px/1.45 var(--face-ui);
    overflow-wrap: anywhere;
  }
  .ans-read-a {
    margin: 0;
    color: var(--text);
    font: 400 14.5px/1.58 var(--face-book);
    font-optical-sizing: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .ans-read-foot {
    flex: none;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 14px;
    border-top: 1px solid rgb(255 255 255 / 0.075);
    background: rgb(0 0 0 / 0.18);
  }

  /* ---------- list footer ---------- */
  .ans-foot {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding: 0 14px 0 6px;
    border-top: 1px solid rgb(255 255 255 / 0.075);
    background: rgb(0 0 0 / 0.18);
  }
  .ans-foot-btn {
    appearance: none;
    height: 26px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--r-md);
    background: transparent;
    color: var(--text-2);
    font: 500 11.5px/1 var(--face-ui);
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    white-space: nowrap;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .ans-foot-btn :global(svg) {
    width: 13px;
    height: 13px;
  }
  .ans-foot-btn:hover {
    background: rgb(255 255 255 / 0.06);
    color: var(--text);
  }
  .ans-foot-hint {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text-3);
    font: 500 11.5px/1 var(--face-ui);
    white-space: nowrap;
  }
  .ans-foot-paused {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--warn);
    font: 500 11.5px/1 var(--face-ui);
    white-space: nowrap;
  }
  .ans-foot-paused :global(svg) {
    width: 11px;
    height: 11px;
  }

  /* ---------- empty & loading states ---------- */
  .ans-loading {
    display: grid;
    place-items: center;
    height: 108px;
  }
  .ans-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    padding: 26px 24px 28px;
    gap: 8px;
  }
  .ans-empty-tile {
    width: 36px;
    height: 36px;
    margin-bottom: 2px;
    border-radius: 10px;
    display: grid;
    place-items: center;
    background: var(--bg-surface);
    border: 1px solid var(--border-control);
    box-shadow: var(--bevel-top);
    color: var(--text-2);
  }
  .ans-empty-tile :global(svg) {
    width: 17px;
    height: 17px;
  }
  .ans-empty-title {
    margin: 0;
    font: 600 13.5px/1.25 var(--face-ui);
    letter-spacing: -0.01em;
    color: var(--text);
  }
  .ans-empty-copy {
    margin: 0;
    max-width: 344px;
    font: 450 12.5px/1.55 var(--face-ui);
    color: var(--text-3);
    text-wrap: balance;
  }
  .ans-empty-cta {
    margin-top: 6px;
    height: 28px;
    padding: 0 12px;
  }

  /* ---------- sculpted mini keycaps & card buttons (matching Overlay.svelte) ---------- */
  .mini-kc-row {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    vertical-align: middle;
  }
  .mini-kc {
    box-sizing: border-box;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: 18px;
    padding: 0 5px;
    border-radius: 5px;
    background: linear-gradient(to bottom, #25252a, #1a1a1e);
    border: 1px solid rgb(255 255 255 / 0.12);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.08),
      inset 0 -1.5px 0 rgb(0 0 0 / 0.55);
    color: var(--text-2);
    font: 600 10.5px/1 var(--face-ui);
    white-space: nowrap;
  }
  .mini-kc .win-glyph {
    width: 9px;
    height: 9px;
  }
  .b {
    appearance: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 9px;
    border-radius: 7px;
    border: 1px solid var(--border-control);
    background: rgb(255 255 255 / 0.04);
    box-shadow: var(--bevel-top);
    color: var(--text);
    font: 500 12px/1 var(--face-ui);
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std);
  }
  .b:hover {
    background: rgb(255 255 255 / 0.075);
    border-color: var(--border-strong);
  }
  .b:active {
    background: rgb(255 255 255 / 0.1);
    box-shadow: none;
  }
  .b.ok {
    color: var(--ok);
  }
  .b-ico {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 13px;
    height: 13px;
  }
  .copy-btn.ok {
    background: rgb(255 255 255 / 0.09);
    border-color: rgb(255 255 255 / 0.16);
    color: var(--text);
  }
  .copy-btn.ok .b-ico :global(path) {
    stroke-dasharray: 20;
    stroke-dashoffset: 20;
    animation: ans-check-draw 220ms var(--ease-out) forwards;
  }
  @keyframes ans-check-draw {
    to {
      stroke-dashoffset: 0;
    }
  }
  /* Already done (an answer kept as a note): the label stays, the button rests. */
  .b:disabled {
    cursor: default;
    background: transparent;
    border-color: var(--border-subtle);
    box-shadow: none;
    color: var(--text-2);
  }
  .b.go {
    color: var(--text-inv);
    font-weight: 600;
    background: var(--primary-bg);
    border-color: transparent;
    box-shadow: none;
  }
  .b.go:hover {
    background: #fff;
  }
  .b :global(svg) {
    width: 13px;
    height: 13px;
  }

  :global(:root.calm) .answers-panel,
  :global(:root.calm) .ans-read,
  :global(:root.calm) .copy-btn.ok .b-ico :global(path) {
    animation: none;
    stroke-dashoffset: 0;
  }

  @media (forced-colors: active) {
    .answers-panel {
      border: 1px solid CanvasText;
    }
    .side-ear {
      display: none;
    }
    .b.go,
    .ans-pin.on {
      border-color: ButtonText;
    }
    .ans-count,
    .ans-pin {
      outline: 1px solid CanvasText;
      outline-offset: -1px;
    }
  }
</style>
