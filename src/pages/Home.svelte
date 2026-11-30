<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { api, on, type Entry, type Stats, type OverlayState } from "../lib/api";
  import { store, relTime, secs } from "../lib/store.svelte";
  import { credit, dollars } from "../lib/credit.svelte";
  import { VoiceEnvelope, restingBars } from "../lib/level";
  import Activity from "../components/Activity.svelte";
  import Keys from "../components/Keys.svelte";
  import Manuscript from "../components/Manuscript.svelte";
  import Signal from "../components/Signal.svelte";
  import Icon from "../components/Icon.svelte";
  import AppBadge from "../components/AppBadge.svelte";

  let { onnavigate, hasKey = true }: { onnavigate: (t: string) => void; hasKey?: boolean } = $props();
  let stats = $state<Stats | null>(null);
  let recent = $state<Entry[]>([]);
  let scratch = $state("");
  let unsubs: (() => void)[] = [];

  // ---------- the composer: the try-it surface shows the voice live while you dictate ----------
  const BARS = 48;
  // At rest the ribbon shows a calm voice silhouette, not a dotted line.
  const rest = () => restingBars(BARS, 0.1, 0.42, 0.9);
  let phase = $state<"idle" | "live" | "writing" | "done" | "error">("idle");
  // Raw: each level reading swaps in one new array instead of writing 48 tracked slots.
  let bars = $state.raw<number[]>(rest());
  let lastMs = $state(0);
  let focused = $state(false);
  const env = new VoiceEnvelope();
  let doneTimer: number | undefined;

  const hour = new Date().getHours();
  const greeting = hour < 5 ? "Working late" : hour < 12 ? "Good morning" : hour < 18 ? "Good afternoon" : "Good evening";
  const today = new Date().toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "short" });

  // Six, so Recent can fill the height Activity gives it; a narrow window shows three.
  let feedH = $state(0);
  let listH = $state(0);
  async function refresh() {
    [stats, recent] = await Promise.all([api.stats(), api.historyList("", 6, 0)]);
  }
  let gone = false;
  onMount(async () => {
    // Listeners first, so leaving the page before the first data arrives can't strand them.
    Promise.all([
      on<OverlayState>("vellum://overlay", (s) => {
        if (gone) return;
        clearTimeout(doneTimer);
        if (s.phase === "listening") {
          if (phase !== "live") env.reset();
          phase = "live";
        } else if (s.phase === "processing") {
          phase = "writing";
        } else if (s.phase === "done") {
          phase = "done";
          lastMs = s.ms;
          bars = rest();
          doneTimer = window.setTimeout(() => (phase = "idle"), 2600);
        } else if (s.phase === "error") {
          phase = "error";
          bars = rest();
          doneTimer = window.setTimeout(() => (phase = "idle"), 3200);
        } else if (phase !== "idle") {
          phase = "idle";
          bars = rest();
        }
        if (s.phase === "done" || s.phase === "answer" || s.phase === "error") refresh().then(() => !gone && countUp());
      }),
      on<number>("vellum://level", (l) => {
        if (gone || phase !== "live") return;
        bars = [...bars.slice(1), env.next(l)];
      }),
    ]).then((list) => (gone ? list.forEach((u) => u()) : unsubs.push(...list)));
    await refresh();
    if (gone) return;
    countUp();
    if (hasKey) credit.price(store.settings!.sttModel);
  });
  onDestroy(() => {
    gone = true;
    unsubs.forEach((u) => u());
    clearTimeout(doneTimer);
    cancelAnimationFrame(raf);
  });

  // ---------- figures count up once when they arrive (one short frame loop, then nothing) ----------
  let shown = $state({ week: 0, wpm: 0, saved: 0 });
  let raf = 0;
  function countUp() {
    if (!stats) return;
    const from = { ...shown };
    const to = { week: stats.wordsWeek, wpm: stats.avgWpm, saved: stats.minutesSaved };
    const t0 = performance.now();
    const calm = document.documentElement.classList.contains("calm");
    cancelAnimationFrame(raf);
    const tick = (t: number) => {
      const k = calm ? 1 : Math.min(1, (t - t0) / 900);
      const e = 1 - Math.pow(1 - k, 4);
      shown = {
        week: from.week + (to.week - from.week) * e,
        wpm: from.wpm + (to.wpm - from.wpm) * e,
        saved: from.saved + (to.saved - from.saved) * e,
      };
      if (k < 1) raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
  }

  const fmt = (n: number) => Math.round(n).toLocaleString();
  const s = $derived(store.settings!);
  /** Credit already lives in the rail's dock; Home names it only when it needs attention. */
  const creditAlert = $derived(!!credit.info && credit.remaining != null && (credit.level === "low" || credit.level === "out"));
  const stageLine = $derived(
    phase === "live"
      ? "Listening. Release to insert."
      : phase === "writing"
        ? "Cleaning up…"
        : phase === "done"
          ? `Inserted in ${secs(lastMs)}.`
          : phase === "error"
            ? "Dictation failed. Open History for details."
            : focused
              ? "Ready. Hold the shortcut and speak."
              : "Click inside the box, then hold the shortcut.",
  );
</script>

<header class="page-head home-head">
  <p class="date">{today}</p>
  <h1 class="h-page greet">{greeting}.</h1>
  {#if hasKey}
    <p class="lede">Hold <Keys keys={s.dictateHotkey.keys} tone="dictate" /> in any app and speak. Release to insert cleaned text at your cursor.</p>
  {:else}
    <p class="lede">
      Add an OpenRouter API key to start dictating with <Keys keys={s.dictateHotkey.keys} tone="dictate" /> in any app.
      <button class="link" onclick={() => onnavigate("account")}>Add API key</button>
    </p>
  {/if}
</header>

<!-- The composer: one vessel. You write (or dictate) on its page; its instrument bar shows the
     state, your voice as a ribbon of reeds, and the shortcut. -->
<section class="composer {phase}" class:focused aria-labelledby="try-h">
  <h2 class="composer-title" id="try-h">Test dictation</h2>
  <textarea
    class="scratch"
    bind:value={scratch}
    spellcheck="false"
    aria-label="Dictation test area"
    placeholder="Try dictating a sentence with fillers or a self-correction to see cleanup work."
    onfocus={() => (focused = true)}
    onblur={() => (focused = false)}
  ></textarea>
  <div class="instrument">
    <span class="status" aria-live="polite">
      <span class="sig" aria-hidden="true">
        {#if phase === "done"}<Icon name="check" size={14} />{:else if phase === "error"}<Icon name="alert" size={14} />{:else}<Signal
            state={phase === "live" ? "live" : phase === "writing" ? "writing" : "ready"}
            size={15}
          />{/if}
      </span>
      <span class="stage-line">{stageLine}</span>
    </span>
    <span class="ribbon" aria-hidden="true">
      {#each bars as b, i (i)}<i style:transform="scaleY({b})"></i>{/each}
    </span>
    {#if !hasKey}<span class="tag warn"><Icon name="key" size={12} />API key required</span>{:else}<span
        class="stage-keys"
        title="Dictate"
        data-tip-desc="Hold in any app and speak. Release to insert cleaned text."
        data-tip-keys={s.dictateHotkey.keys.join("+")}><Keys keys={s.dictateHotkey.keys} size="sm" tone="dictate" /></span
      >{/if}
  </div>
</section>

<!-- One telemetry strip: four figures between hairlines, no boxes inside it. -->
<div class="tele-wrap">
  <dl class="telemetry folio">
    <div class="cell" title="Words this week" data-tip-desc="Total words dictated over the last 7 days.">
      <dt>Words this week</dt>
      <dd class="num">{stats?.wordsWeek ? fmt(shown.week) : "0"}</dd>
      {#if stats && stats.streakDays > 1}<span class="sub num"><Icon name="check" size={11} />{stats.streakDays} days in a row</span>{/if}
    </div>
    <div class="cell" title="Words per minute" data-tip-desc="Average speaking pace across all dictations.">
      <dt>Words per minute</dt>
      <dd class="num">{stats?.avgWpm ? fmt(shown.wpm) : "0"}</dd>
    </div>
    <div class="cell" title="Minutes saved" data-tip-desc="Estimated time saved compared to typing at 40 words per minute.">
      <dt>Minutes saved</dt>
      <dd class="num">{stats && stats.minutesSaved >= 1 ? fmt(shown.saved) : "0"}</dd>
    </div>
    {#if creditAlert && credit.remaining != null}
      <div class="cell credit {credit.level}">
        <dt><Icon name="wallet" size={12} />Credit left</dt>
        <dd class="num">
          <button class="stretch" onclick={() => onnavigate("account")} title="Credit left" data-tip-desc="Remaining OpenRouter credit for this key. Click to open Account.">{dollars(credit.remaining)}</button>
        </dd>
      </div>
    {:else}
      <div class="cell" title="Insert time" data-tip-desc="Median time from releasing the shortcut to text appearing in your app.">
        <dt>Insert time</dt>
        <!-- The figure, then its unit a step smaller and quieter: "0.61 s" still reads as one value. -->
        <dd class="num">{#if stats?.medianLatencyMs}{secs(stats.medianLatencyMs).slice(0, -2)}<span class="unit">&nbsp;s</span>{:else}–{/if}</dd>
      </div>
    {/if}
  </dl>
</div>

<div class="band-wrap">
<div class="band">
  <Activity {stats} />

  <section class="folio recent" aria-labelledby="recent-h">
    <div class="folio-head">
      <h2 class="folio-title" id="recent-h">Recent</h2>
      {#if recent.length}
        <div class="panel-aside"><button class="btn xs quiet" onclick={() => onnavigate("history")}>All history<Icon name="arrowRight" size={13} /></button></div>
      {/if}
    </div>
    {#if !recent.length}
      <div class="empty-studio none">
        <span class="well-ico lg" aria-hidden="true"><Icon name="history" size={18} /></span>
        <h3>No dictations yet</h3>
        <p>Recent dictations appear here with cleanup changes highlighted.</p>
      </div>
    {:else}
      <!-- Beside Activity the feed takes the card's height rather than setting it: as many
           dictations as fit, the last fading out under "All history". -->
      <div class="feed" class:more={listH > feedH + 1} bind:clientHeight={feedH}>
      <ol class="list" bind:offsetHeight={listH}>
        {#each recent as e, i (e.id)}
          <li class="rise" class:failed={e.status === "failed"} style:--i={i}>
            <div class="meta">
              {#if e.app}<AppBadge app={e.app} process={e.process} />{/if}
              <span>{relTime(e.createdAt)}</span>
              {#if e.status === "failed"}<span class="fail-k"><Icon name="alert" size={12} />Not transcribed</span>{:else if e.totalMs}<span class="num">{secs(e.totalMs)}</span>{/if}
            </div>
            {#if e.status === "failed"}
              <p class="fail">{e.error} <button class="link" onclick={() => onnavigate("history")}>Retry in History</button></p>
            {:else}
              <Manuscript raw={e.raw} text={e.text} marks={e.mode === "dictate"} />
            {/if}
          </li>
        {/each}
      </ol>
      </div>
    {/if}
  </section>
</div>
</div>

<style>
  /* ---------- greeting: the date, then the greeting, then the one line that teaches ---------- */
  .home-head {
    margin-bottom: var(--s-6);
  }
  .date {
    margin: 0 0 6px;
    color: var(--text-3);
    font: 500 var(--t-xs) / 1.2 var(--face-ui);
  }
  .greet {
    font-size: var(--t-greet);
    font-weight: 680;
    line-height: 1.12;
    letter-spacing: -0.032em;
  }
  .home-head .lede {
    margin-top: 8px;
  }
  .lede :global(.keys) {
    vertical-align: -5px;
    margin: 0 2px;
  }

  /* ---------- the composer ----------
     One vessel, no halftone and no nested bay: a borderless writing page above an instrument
     bar. While you hold the shortcut its rim takes the main colour and the reeds speak; when you
     let go they lie flat and one razor light crosses them. */
  .composer {
    position: relative;
    border-radius: var(--r-xl);
    background: #111114;
    border: 1px solid var(--border);
    border-top-color: var(--border-lit);
    box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.04);
    overflow: hidden;
    transition:
      border-color var(--dur-panel) var(--ease-std),
      box-shadow var(--dur-panel) var(--ease-std);
  }
  .composer.focused {
    border-color: var(--border-strong);
  }
  .composer.live,
  .composer.writing {
    border-color: rgb(var(--live-rgb) / 0.5);
    box-shadow:
      inset 0 1px 0 rgb(var(--live-2-rgb) / 0.12),
      0 0 0 3px rgb(var(--live-rgb) / 0.08);
  }
  .composer.done {
    border-color: rgb(255 255 255 / 0.28);
  }
  .composer.error {
    border-color: rgb(var(--danger-rgb) / 0.45);
  }
  .composer-title {
    margin: 0;
    padding: 14px 18px 0;
    font: 550 var(--t-xs) / 1.2 var(--face-ui);
    color: var(--text-3);
  }
  /* The page you write on: Literata on 28px baseline rules, whisper-faint at rest so "click the
     lines" has lines to click, brightening while it has focus. */
  @property --scratch-rule {
    syntax: "<color>";
    inherits: false;
    initial-value: rgb(255 255 255 / 0.032);
  }
  .scratch {
    --scratch-rule: rgb(255 255 255 / 0.032);
    display: block;
    width: 100%;
    height: calc(28px * 3 + 1px);
    margin: 6px 0 14px;
    padding: 0 18px;
    resize: none;
    border: 0;
    background-color: transparent;
    background-image: linear-gradient(to bottom, transparent 27px, var(--scratch-rule) 27px, var(--scratch-rule) 28px);
    background-size: 100% 28px;
    background-origin: content-box;
    background-clip: content-box;
    background-attachment: local;
    color: var(--text);
    font: 400 17px / 28px var(--face-book);
    font-optical-sizing: auto;
    transition: --scratch-rule var(--dur-std) var(--ease-std);
  }
  .scratch::placeholder {
    color: rgb(var(--text-rgb) / 0.38);
    font-style: italic;
  }
  .scratch:focus {
    outline: none;
    --scratch-rule: var(--border);
  }
  /* The instrument bar: state on the left, the voice in the middle, the shortcut on the right. */
  .instrument {
    display: grid;
    grid-template-columns: minmax(0, 0.95fr) minmax(96px, 1.5fr) auto;
    align-items: center;
    gap: 18px;
    min-height: 44px;
    padding: 6px 12px 6px 14px;
    border-top: 1px solid var(--border-subtle);
    background: rgb(0 0 0 / 0.22);
  }
  .status {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    color: var(--text-2);
    font: 500 12.5px / 1.3 var(--face-ui);
    transition: color var(--dur-std) var(--ease-std);
  }
  .sig {
    display: grid;
    place-items: center;
    width: 15px;
    flex: none;
  }
  .stage-line {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
  }
  .live .status,
  .writing .status,
  .done .status {
    color: var(--text);
  }
  .error .status {
    color: var(--danger);
  }
  .stage-keys {
    display: inline-flex;
  }
  /* 48 reeds of 2px, bare on the bar. */
  .ribbon {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 24px;
    min-width: 0;
    overflow: hidden;
  }
  .ribbon i {
    width: 2px;
    height: 24px;
    flex: none;
    border-radius: 1px;
    /* at rest the reeds are grey; they take the main colour only while you speak */
    background: rgb(255 255 255 / 0.2);
    transform-origin: center;
    transition:
      transform 110ms linear,
      background var(--dur-panel) var(--ease-std);
  }
  .live .ribbon i {
    background: linear-gradient(to bottom, var(--live), #f4f4f6 50%, var(--live));
  }
  .done .ribbon i {
    background: rgb(255 255 255 / 0.55);
    transition: transform 500ms var(--ease-out);
  }
  /* writing: the voice lies flat and a razor light passes along it */
  .writing .ribbon i {
    transform: scaleY(0.08) !important;
    background: rgb(255 255 255 / 0.4);
    transition: transform 320ms var(--ease-out);
  }
  .writing .ribbon::after {
    content: "";
    position: absolute;
    top: 50%;
    left: 0;
    width: 64px;
    height: 2px;
    margin-top: -1px;
    border-radius: 1px;
    background: linear-gradient(90deg, transparent, var(--live-2) 25%, #fff 50%, var(--live-2) 75%, transparent);
    animation: sweep 1100ms var(--ease-in-out) infinite;
  }
  @keyframes sweep {
    from {
      left: -64px;
    }
    to {
      left: 100%;
    }
  }
  :global(:root.calm) .writing .ribbon::after {
    display: none;
  }
  :global(:root.calm) .writing .ribbon {
    animation: breathe 1800ms ease-in-out infinite !important;
    animation-duration: 1800ms !important;
  }
  @keyframes breathe {
    50% {
      opacity: 0.45;
    }
  }

  /* ---------- telemetry: one strip, four cells between hairlines ---------- */
  .tele-wrap {
    container-type: inline-size;
    margin-top: var(--s-4);
  }
  .telemetry {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    margin: 0;
    overflow: hidden;
  }
  .cell {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    min-width: 0;
    padding: 14px 16px 15px;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .cell + .cell {
    border-left: 1px solid var(--border-subtle);
  }
  .cell dt {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--text-3);
    font: 500 var(--t-xs) / 1.2 var(--face-ui);
  }
  .cell dd {
    margin: 0;
    font: 650 var(--t-fig) / 1.05 var(--face-ui);
    letter-spacing: -0.03em;
    color: var(--text);
  }
  .cell dd .unit {
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--text-2);
  }
  .sub {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--text-2);
    font: 500 11.5px / 1.2 var(--face-ui);
  }
  @container (max-width: 620px) {
    .telemetry {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .cell:nth-child(3) {
      border-left: 0;
    }
    .cell:nth-child(n + 3) {
      border-top: 1px solid var(--border-subtle);
    }
  }
  /* Credit appears here only when it is low or out: amber or rose, and it opens Account. */
  .credit {
    cursor: pointer;
  }
  .credit:hover {
    background: rgb(255 255 255 / 0.025);
  }
  .credit.low dd,
  .credit.low dt {
    color: var(--warn);
  }
  .credit.out dd,
  .credit.out dt {
    color: var(--danger);
  }
  .stretch {
    appearance: none;
    border: 0;
    background: none;
    padding: 0;
    color: inherit;
    font: inherit;
    letter-spacing: inherit;
    cursor: pointer;
  }
  /* the whole cell is the button's hit area */
  .stretch::after {
    content: "";
    position: absolute;
    inset: 0;
  }

  /* ---------- the band: activity beside recent, stacked when narrow ---------- */
  .band-wrap {
    container-type: inline-size;
    margin-top: var(--s-4);
  }
  .band {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--s-4);
    /* side by side, Activity and Recent end level */
    align-items: stretch;
  }
  .recent {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  /* Stacked (a narrow window): three dictations, each up to four lines. */
  .list li:nth-child(n + 4) {
    display: none;
  }
  .list :global(.ms) {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    overflow: hidden;
  }
  @container (min-width: 820px) {
    .band {
      grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
    }
    /* Beside Activity, Recent takes the band's height instead of setting it: the feed is
       size-contained, so Activity's content decides the height and the feed shows as many
       dictations (three lines each) as fit, fading the last one out. Neither card ends in a void. */
    .feed {
      position: relative;
      flex: 1 1 0;
      min-height: 0;
      overflow: hidden;
      contain: size;
    }
    .list li:nth-child(n + 4) {
      display: block;
    }
    .list :global(.ms) {
      -webkit-line-clamp: 3;
      line-clamp: 3;
    }
    .feed.more::after {
      content: "";
      position: absolute;
      inset: auto 0 0;
      height: 72px;
      background: linear-gradient(to bottom, rgb(15 15 17 / 0), var(--bg-folio) 88%);
      pointer-events: none;
    }
    .none {
      flex: 1;
      align-content: center;
    }
  }
  .none {
    padding: 40px 24px 36px;
  }
  .none h3 {
    margin: 0;
    font: 600 14px / 1.3 var(--face-ui);
    color: var(--text);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .list li {
    padding: 12px 16px 13px;
  }
  .list li + li {
    border-top: 1px solid var(--border-subtle);
  }
  .list :global(.ms) {
    font-size: 14.5px;
    line-height: 1.6;
  }
  .meta {
    display: flex;
    gap: 8px;
    align-items: center;
    color: var(--text-3);
    font-size: var(--t-xs);
    margin-bottom: 6px;
  }
  .meta > :global(*:not(:first-child))::before {
    content: "·" / "";
    margin-right: 8px;
    color: var(--text-4);
  }
  .fail-k {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--danger);
    font-weight: 550;
  }
  .fail {
    margin: 0;
    color: var(--text-2);
  }
  li.failed {
    background: linear-gradient(90deg, rgb(var(--danger-rgb) / 0.07), transparent 70%);
  }
</style>
