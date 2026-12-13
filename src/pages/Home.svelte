<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { flip } from "svelte/animate";
  import { api, on, type Entry, type Stats, type OverlayState } from "../lib/api";
  import { store, relTime, secs } from "../lib/store.svelte";
  import { isCalm } from "../lib/motion";
  import { credit, dollars } from "../lib/credit.svelte";
  import { VoiceEnvelope, restingBars } from "../lib/level";
  import { wordDiff } from "../lib/diff";
  import Activity from "../components/Activity.svelte";
  import Keys from "../components/Keys.svelte";
  import { tally } from "../components/Manuscript.svelte";
  import PageActions from "../components/PageActions.svelte";
  import Signal from "../components/Signal.svelte";
  import Spark from "../components/Spark.svelte";
  import Icon from "../components/Icon.svelte";
  import AppBadge from "../components/AppBadge.svelte";
  import { toast } from "../lib/toast.svelte";
  import type { IconName } from "../lib/icons";

  let {
    onnavigate,
    onentry,
    hasKey = true,
  }: {
    onnavigate: (t: string) => void;
    /** Open one dictation in History. */
    onentry?: (id: number) => void;
    hasKey?: boolean;
  } = $props();
  let stats = $state<Stats | null>(null);
  let recent = $state<Entry[]>([]);
  let scratch = $state("");
  let copiedId = $state<number | null>(null);
  let copyTimer: number | undefined;
  let unsubs: (() => void)[] = [];

  // Test dictation is helpful during a user's first few dictations; after that it tucks into the
  // top bar so Recent dictations have room to breathe. Explicit clicks are remembered on this PC.
  const TRY_KEY = "vellum.homeTry";
  function readTryPref(): boolean | null {
    try {
      const v = localStorage.getItem(TRY_KEY);
      return v === "1" ? true : v === "0" ? false : null;
    } catch {
      return null;
    }
  }
  let tryPref = $state<boolean | null>(readTryPref());
  const showTry = $derived(tryPref !== null ? tryPref : !stats || stats.totalDictations < 3);
  function toggleTry() {
    const next = !showTry;
    tryPref = next;
    try {
      localStorage.setItem(TRY_KEY, next ? "1" : "0");
    } catch {}
  }
  async function copyRecent(ev: MouseEvent, e: Entry) {
    ev.stopPropagation();
    await api.copyText(e.text);
    copiedId = e.id;
    clearTimeout(copyTimer);
    copyTimer = window.setTimeout(() => (copiedId = null), 1400);
    toast("Copied to clipboard");
  }

  // ---------- the composer: the try-it surface shows the voice live while you dictate ----------
  const BARS = 48;
  // At rest the ribbon shows a calm voice silhouette, not a dotted line.
  const rest = () => restingBars(BARS, 0.1, 0.42, 0.9);
  let phase = $state<"idle" | "live" | "writing" | "done" | "error">("idle");
  // Raw: swap between two preallocated buffers so 21 Hz level ticks allocate zero arrays.
  const barBufs: [number[], number[]] = [rest(), rest()];
  let barBufIdx = 0;
  let bars = $state.raw<number[]>(barBufs[0]);
  let lastMs = $state(0);
  let focused = $state(false);
  const env = new VoiceEnvelope();
  let doneTimer: number | undefined;
  /** What cleanup did to the dictation that last landed in the box. It stays after the "done"
   *  moment passes, so the proof of the test is still there when you look back at it. */
  let proof = $state<{ id: number; removed: number; changed: number; ms: number } | null>(null);

  const hour = new Date().getHours();
  const greeting = hour < 5 ? "Working late" : hour < 12 ? "Good morning" : hour < 18 ? "Good afternoon" : "Good evening";
  const today = new Date().toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "short" });

  // Six, so Recent can fill the height the row gives it; the feed shows as many as fit.
  let feedH = $state(0);
  let listH = $state(0);
  async function refresh() {
    [stats, recent] = await Promise.all([api.stats(), api.historyList("", 6, 0)]);
  }
  /** The dictation that just landed, if it went into the box: the newest entry, moments old. */
  function prove(ms: number) {
    const e = recent[0];
    if (!e || e.mode !== "dictate" || e.status !== "ok" || Date.now() - new Date(e.createdAt).getTime() > 20_000) return;
    const t = tally(e.raw && e.raw !== e.text ? wordDiff(e.raw, e.text) : null);
    proof = { id: e.id, removed: t.removed, changed: t.changed, ms: ms || e.totalMs };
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
          proof = null;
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
        if (s.phase === "done" || s.phase === "answer" || s.phase === "error") {
          // Whether the words went into the box is known now, while it still has the caret.
          const inBox = s.phase === "done" && focused;
          refresh().then(() => {
            if (gone) return;
            countUp();
            if (inBox) prove(s.ms);
          });
        }
      }),
      on<number>("vellum://level", (l) => {
        if (gone || phase !== "live") return;
        const cur = bars;
        barBufIdx ^= 1;
        const next = barBufs[barBufIdx];
        for (let i = 0; i < BARS - 1; i++) next[i] = cur[i + 1];
        next[BARS - 1] = env.next(l);
        bars = next;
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
    clearTimeout(copyTimer);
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

  // ---------- the fortnight behind each figure, a value a day, today last ----------
  const dayKey = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  const sparks = $derived.by(() => {
    const rows = new Map((stats?.fortnight ?? []).map((r) => [r[0], r]));
    const noon = new Date();
    noon.setHours(12, 0, 0, 0);
    const days = Array.from({ length: 14 }, (_, i) => {
      const d = new Date(noon);
      d.setDate(noon.getDate() - (13 - i));
      return rows.get(dayKey(d)) ?? null;
    });
    return {
      words: days.map((r) => (r ? r[1] : null)),
      pace: days.map((r) => (r && r[2] > 0 ? r[1] / (r[2] / 60_000) : null)),
      saved: days.map((r) => (r ? Math.max(0, r[1] / 40 - r[2] / 60_000) : null)),
      wait: days.map((r) => (r && r[3] > 0 ? r[3] : null)),
    };
  });

  /** An answer or an edit is marked as History marks it: its glyph and its word. */
  const modeLabel: Record<string, string> = { dictate: "Dictation", command: "Edit", ask: "Answer" };
  const modeIcon: Record<string, IconName> = { command: "quill", ask: "spark" };

  const fmt = (n: number) => Math.round(n).toLocaleString();
  const s = $derived(store.settings!);
  /** Credit already lives in the rail's dock; Home names it only when it needs attention. */
  const creditAlert = $derived(!!credit.info && credit.remaining != null && (credit.level === "low" || credit.level === "out"));
  /** The proof shows once the "done" moment has passed, in place of the resting line. */
  const proven = $derived(phase === "idle" || phase === "done" ? proof : null);
  const stageLine = $derived(
    phase === "live"
      ? "Listening. Release to insert."
      : phase === "writing"
        ? "Cleaning up…"
        : phase === "done"
          ? `Inserted in ${secs(lastMs)}.`
          : phase === "error"
            ? "Dictation failed. Open History for details."
            : proven
              ? `Inserted in ${secs(proven.ms)}.`
              : focused
                ? "Ready. Hold the shortcut and speak."
                : "Click the box, then hold the shortcut.",
  );
</script>

<PageActions>
  <button
    class="btn sm"
    class:active-try={showTry}
    type="button"
    onclick={toggleTry}
    title={showTry ? "Hide test dictation" : "Open test dictation"}
    data-tip-desc="Practice dictating into a scratch box to test your microphone and cleanup style."
  >
    <Icon name="voice" size={13} />{showTry ? "Hide test pad" : "Test dictation"}
  </button>
</PageActions>

<div class="home">
  <header class="hello">
    <p class="date">{today}</p>
    <h2 class="greet">{greeting}.</h2>
    {#if hasKey}
      <p class="lede">Hold <Keys keys={s.dictateHotkey.keys} tone="dictate" /> in any app and speak. Release to insert cleaned text at your cursor.</p>
    {:else}
      <p class="lede">
        Add an OpenRouter API key to start dictating with <Keys keys={s.dictateHotkey.keys} tone="dictate" /> in any app.
        <button class="link" onclick={() => onnavigate("account")}>Add API key</button>
      </p>
    {/if}
  </header>

  <div class="work" class:solo={!showTry}>
    {#if showTry}
      <!-- The composer: one vessel. You write (or dictate) on its page; its instrument bar shows the
           state, your voice as a ribbon of reeds, and the shortcut. After a dictation lands here the
           bar keeps what cleanup did to it. -->
      <section class="composer {phase}" class:focused class:proven={!!proven} aria-labelledby="try-h">
        <div class="composer-head">
          <h3 class="composer-title" id="try-h">Test dictation</h3>
          <button class="btn xs quiet" type="button" onclick={toggleTry} aria-label="Hide test dictation" title="Hide"><Icon name="x" size={12} /></button>
        </div>
        <textarea
          class="scratch"
          bind:value={scratch}
          spellcheck="false"
          aria-label="Dictation test area"
          placeholder="Try dictating a sentence with fillers or a self-correction to see cleanup work."
          onfocus={() => (focused = true)}
          onblur={() => (focused = false)}
          oninput={() => !scratch && (proof = null)}
        ></textarea>
        <div class="instrument">
          <span class="status">
            <span class="sig" aria-hidden="true">
              {#if phase === "done" || (proven && phase === "idle")}<Icon name="check" size={14} />{:else if phase === "error"}<Icon name="alert" size={14} />{:else}<Signal
                  state={phase === "live" ? "live" : phase === "writing" ? "writing" : "ready"}
                  size={15}
                />{/if}
            </span>
            <span class="stage-line" aria-live="polite">{stageLine}</span>
            {#if proven}
              <span class="proof num">
                {#if proven.removed}<span class="tally-k t-cut"><Icon name="minus" size={11} /><b>{proven.removed}</b> removed</span>{/if}
                {#if proven.changed}<span class="tally-k t-chg"><Icon name="swap" size={11} /><b>{proven.changed}</b> rewritten</span>{/if}
                {#if onentry}<button class="link see" type="button" onclick={() => onentry(proven.id)}>See changes</button>{/if}
              </span>
            {/if}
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
    {/if}

    <section class="folio recent" class:expanded={!showTry} aria-labelledby="recent-h">
      <div class="folio-head">
        <h3 class="folio-title" id="recent-h">Recent</h3>
        {#if recent.length}
          <div class="panel-aside"><button class="btn xs quiet" onclick={() => onnavigate("history")}>All history<Icon name="arrowRight" size={13} /></button></div>
        {/if}
      </div>
      {#if !recent.length}
        <div class="empty-studio none">
          <span class="well-ico lg" aria-hidden="true"><Icon name="history" size={18} /></span>
          <h4>No dictations yet</h4>
          <p>Recent dictations appear here, ready to copy or open in History.</p>
        </div>
      {:else if !showTry}
        <!-- Expanded editorial grid when Test dictation is tucked away: generous, clean prose cards. -->
        <ol class="grid-list">
          {#each recent.slice(0, 4) as e, i (e.id)}
            <li class="rcard rise" class:failed={e.status === "failed"} style:--i={i} animate:flip={{ duration: isCalm() ? 0 : 200 }}>
              <button class="entry" type="button" onclick={() => (onentry ? onentry(e.id) : onnavigate("history"))}>
                <span class="meta">
                  {#if e.mode !== "dictate"}<span class="mode"><Icon name={modeIcon[e.mode] ?? "info"} size={12} />{modeLabel[e.mode] ?? e.mode}</span>{/if}
                  {#if e.app}<AppBadge app={e.app} process={e.process} />{/if}
                  <span>{relTime(e.createdAt)}</span>
                  {#if e.style && e.mode === "dictate" && e.status === "ok"}<span class="rstyle">{e.style}</span>{/if}
                  {#if e.status === "failed"}<span class="fail-k"><Icon name="alert" size={12} />Not transcribed</span>{:else if e.totalMs}<span class="num dur">{secs(e.totalMs)}</span>{/if}
                </span>
                {#if e.status === "failed"}
                  <span class="fail">{e.error}{#if e.audioPath && e.mode !== "ask" && e.mode !== "command"}{" "}<span class="link">Retry in History</span>{/if}</span>
                {:else}
                  <p class="rcard-text">{e.text}</p>
                {/if}
              </button>
              {#if e.status === "ok"}
                <button
                  class="rcopy"
                  class:ok={copiedId === e.id}
                  type="button"
                  title={copiedId === e.id ? "Copied" : "Copy text"}
                  aria-label="Copy dictation"
                  onclick={(ev) => copyRecent(ev, e)}
                >
                  <Icon name={copiedId === e.id ? "check" : "copy"} size={13} />
                </button>
              {/if}
            </li>
          {/each}
        </ol>
      {:else}
        <!-- Compact side feed when Test dictation is open beside it. -->
        <div class="feed" class:more={listH > feedH + 1} bind:clientHeight={feedH}>
          <ol class="list" bind:offsetHeight={listH}>
            {#each recent as e, i (e.id)}
              <li class="rise" class:failed={e.status === "failed"} style:--i={i} animate:flip={{ duration: isCalm() ? 0 : 200 }}>
                <button class="entry" type="button" onclick={() => (onentry ? onentry(e.id) : onnavigate("history"))}>
                  <span class="meta">
                    {#if e.mode !== "dictate"}<span class="mode"><Icon name={modeIcon[e.mode] ?? "info"} size={12} />{modeLabel[e.mode] ?? e.mode}</span>{/if}
                    {#if e.app}<AppBadge app={e.app} process={e.process} />{/if}
                    <span>{relTime(e.createdAt)}</span>
                    {#if e.status === "failed"}<span class="fail-k"><Icon name="alert" size={12} />Not transcribed</span>{:else if e.totalMs}<span class="num">{secs(e.totalMs)}</span>{/if}
                  </span>
                  {#if e.status === "failed"}
                    <span class="fail">{e.error}{#if e.audioPath && e.mode !== "ask" && e.mode !== "command"}{" "}<span class="link">Retry in History</span>{/if}</span>
                  {:else}
                    <p class="rcard-text compact">{e.text}</p>
                  {/if}
                </button>
              </li>
            {/each}
          </ol>
        </div>
      {/if}
    </section>
  </div>

  <!-- One telemetry strip: four balanced cells between hairlines, each with its last fortnight in dots. -->
  <dl class="telemetry folio" data-tip-side="bottom">
    <div class="cell" title="Words this week" data-tip-desc="Total words dictated over the last 7 days. The dots are the last 14 days.">
      <dt>Words this week</dt>
      <dd class="num">{stats?.wordsWeek ? fmt(shown.week) : "0"}</dd>
      <span class="sub num">
        {#if stats && stats.streakDays > 1}<Icon name="check" size={11} />{stats.streakDays}-day streak{:else}Last 7 days{/if}
      </span>
      <Spark values={sparks.words} />
    </div>
    <div class="cell" title="Words per minute" data-tip-desc="Average speaking pace across all dictations. The dots are each of the last 14 days.">
      <dt>Speaking pace</dt>
      <dd class="num">{stats?.avgWpm ? fmt(shown.wpm) : "0"}<span class="unit">&nbsp;wpm</span></dd>
      <span class="sub">Average speed</span>
      <Spark values={sparks.pace} floor={0.8} />
    </div>
    <div class="cell" title="Minutes saved" data-tip-desc="Estimated time saved compared to typing at 40 words per minute. The dots are each of the last 14 days.">
      <dt>Time saved</dt>
      <dd class="num">{stats && stats.minutesSaved >= 1 ? fmt(shown.saved) : "0"}<span class="unit">&nbsp;min</span></dd>
      <span class="sub">vs 40 wpm typing</span>
      <Spark values={sparks.saved} />
    </div>
    {#if creditAlert && credit.remaining != null}
      <div class="cell credit {credit.level}">
        <dt><Icon name="wallet" size={12} />Credit left</dt>
        <dd class="num">
          <button class="stretch" onclick={() => onnavigate("account")} title="Credit left" data-tip-desc="Remaining OpenRouter credit. Click to open Account.">{dollars(credit.remaining)}</button>
        </dd>
        <span class="sub">Open Account</span>
      </div>
    {:else}
      <div class="cell" title="Insert time" data-tip-desc="Median time from releasing the shortcut to text appearing in your app. The dots are each of the last 14 days.">
        <dt>Insert time</dt>
        <!-- The figure, then its unit a step smaller and quieter: "0.61 s" still reads as one value. -->
        <dd class="num">{#if stats?.medianLatencyMs}{secs(stats.medianLatencyMs).slice(0, -2)}<span class="unit">&nbsp;s</span>{:else}—{/if}</dd>
        <span class="sub">After release</span>
        <Spark values={sparks.wait} floor={0.6} />
      </div>
    {/if}
  </dl>

  <Activity {stats} />
</div>

<style>
  /* Home fills the stage under the top bar: the greeting, the box beside what you last said, the
     four figures, and the land the page stands on, which takes the height that is left. A short
     window scrolls. The page's title is in the top bar; the greeting is a second-level heading. */
  .home {
    --gutter: 32px;
    display: flex;
    flex-direction: column;
    min-height: calc(100vh - 44px);
    padding: 20px var(--gutter) 0;
    container: home / inline-size;
  }
  @media (max-width: 960px) {
    .home {
      --gutter: 24px;
      padding-top: 16px;
    }
  }

  /* ---------- greeting: the date, then the greeting, then the one line that teaches ---------- */
  .hello {
    flex: none;
  }
  .date {
    margin: 0 0 5px;
    color: var(--text-3);
    font: 500 var(--t-xs) / 1.2 var(--face-ui);
  }
  .greet {
    margin: 0;
    color: var(--text);
    font: 680 var(--t-greet) / 1.12 var(--face-ui);
    letter-spacing: -0.032em;
  }
  .hello .lede {
    margin: 7px 0 0;
  }
  .lede :global(.keys) {
    vertical-align: -5px;
    margin: 0 2px;
  }

  /* ---------- the working row: optional composer + spacious recent dictations ---------- */
  .work {
    flex: none;
    display: grid;
    grid-template-columns: minmax(0, 1.45fr) minmax(0, 1fr);
    gap: 14px;
    height: 232px;
    margin-top: 16px;
  }
  .work.solo {
    grid-template-columns: minmax(0, 1fr);
    height: auto;
  }
  .active-try {
    background: rgb(255 255 255 / 0.09);
    border-color: var(--border-strong);
    color: var(--text);
  }
  @media (max-height: 700px) {
    .work:not(.solo) {
      height: 196px;
    }
  }
  @container home (max-width: 600px) {
    .work {
      grid-template-columns: minmax(0, 1fr);
      height: auto;
    }
    .composer {
      height: 196px;
    }
    .recent:not(.expanded) {
      height: 232px;
    }
  }

  /* ---------- the composer ----------
     One vessel, no halftone and no nested bay: a borderless writing page above an instrument
     bar. While you hold the shortcut its rim takes the main colour and the reeds speak; when you
     let go they lie flat and one razor light crosses them. */
  .composer {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    border-radius: var(--r-xl);
    background: var(--pane);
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
  .composer-head {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 10px 0 18px;
  }
  .composer-title {
    margin: 0;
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
    flex: 1;
    width: 100%;
    min-height: calc(28px * 2 + 1px);
    margin: 6px 0 12px;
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
    flex: none;
    display: grid;
    grid-template-columns: minmax(0, 1.7fr) minmax(56px, 1fr) auto;
    align-items: center;
    gap: 16px;
    min-height: 44px;
    padding: 6px 12px 6px 14px;
    border-top: 1px solid var(--border-subtle);
    background: rgb(0 0 0 / 0.22);
  }
  /* With the proof showing, the words come first and the voice takes what is left. */
  .proven .instrument {
    grid-template-columns: auto minmax(32px, 1fr) auto;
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
  .proven .stage-line {
    flex: none;
    white-space: nowrap;
  }
  .live .status,
  .writing .status,
  .done .status,
  .proven .status {
    color: var(--text);
  }
  .error .status {
    color: var(--danger);
  }
  /* What cleanup did, then the way to the whole comparison. */
  .proof {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    padding-left: 4px;
    color: var(--text-2);
    font: 500 var(--t-xs) / 1.3 var(--face-ui);
    white-space: nowrap;
  }
  .see {
    font-size: var(--t-xs);
  }
  .stage-keys {
    display: inline-flex;
  }
  /* 48 reeds of 2px on a 4px pitch, bare on the bar. A narrow bar shows the middle of them. */
  .ribbon {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 2px;
    height: 24px;
    min-width: 0;
    overflow: hidden;
    /* The gleam crosses the ribbon's own width (100cqw) on a transform, so it never lays out. */
    container-type: inline-size;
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
      transform: translateX(-64px);
    }
    to {
      transform: translateX(100cqw);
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

  /* ---------- recent: as many dictations as the row's height holds ---------- */
  .recent {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }
  .feed {
    position: relative;
    flex: 1 1 0;
    min-height: 0;
    overflow: hidden;
    contain: size;
  }
  .feed.more::after {
    content: "";
    position: absolute;
    inset: auto 0 0;
    height: 56px;
    background: linear-gradient(to bottom, rgb(15 15 18 / 0), #0f0f12 88%);
    pointer-events: none;
  }
  .none {
    flex: 1;
    align-content: center;
    padding: 20px 24px;
  }
  .none h4 {
    margin: 0;
    font: 600 14px / 1.3 var(--face-ui);
    color: var(--text);
  }
  .grid-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  @container home (max-width: 720px) {
    .grid-list {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .rcard {
    position: relative;
    min-width: 0;
    border-top: 1px solid var(--border-subtle);
  }
  .rcard:nth-child(-n + 2) {
    border-top: 0;
  }
  .rcard:nth-child(even) {
    border-left: 1px solid var(--border-subtle);
  }
  @container home (max-width: 720px) {
    .rcard:nth-child(2) {
      border-top: 1px solid var(--border-subtle);
    }
    .rcard:nth-child(even) {
      border-left: 0;
    }
  }
  .rcard .entry {
    padding: 10px 38px 11px 14px;
    height: 100%;
  }
  .rcard-text {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    margin: 0;
    font: 400 14.25px / 1.5 var(--face-book);
    font-optical-sizing: auto;
    color: #e8e8ec;
    text-wrap: pretty;
  }
  .rcard-text.compact {
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  .rcard:hover .rcard-text {
    color: var(--text);
  }
  .rstyle {
    color: var(--text-3);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rcopy {
    appearance: none;
    position: absolute;
    top: 10px;
    right: 10px;
    width: 26px;
    height: 26px;
    display: grid;
    place-items: center;
    border: 1px solid transparent;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text-3);
    opacity: 0;
    cursor: pointer;
    transition:
      opacity var(--dur-fast) var(--ease-std),
      background var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .rcard:hover .rcopy,
  .rcard:focus-within .rcopy,
  .rcopy.ok {
    opacity: 1;
  }
  .rcopy:hover {
    background: var(--bg-raised);
    border-color: var(--border-control);
    color: var(--text);
  }
  .rcopy.ok {
    color: var(--text);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .list li + li {
    border-top: 1px solid var(--border-subtle);
  }
  /* Each row is one button that opens the entry in History, lit as History's rows are. */
  .entry {
    appearance: none;
    display: block;
    width: 100%;
    padding: 10px 14px 11px;
    border: 0;
    border-radius: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .entry:hover {
    background: rgb(255 255 255 / 0.022);
  }
  .entry:focus-visible {
    outline-offset: -2px;
  }
  .list :global(.ms) {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    font-size: 14.5px;
    line-height: 1.55;
  }
  .meta {
    display: flex;
    gap: 8px;
    align-items: center;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    color: var(--text-3);
    font-size: var(--t-xs);
    margin-bottom: 4px;
  }
  .meta > :global(*) {
    flex: none;
  }
  /* With an answer's or an edit's word in front, the app's name gives way first, so the time
     stays whole. */
  .meta > :global(.badge) {
    flex: 0 1 auto;
  }
  .meta > :global(*:not(:first-child))::before {
    content: "·" / "";
    margin-right: 8px;
    color: var(--text-4);
  }
  .mode,
  .fail-k {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .mode {
    color: var(--text-2);
  }
  .fail-k {
    color: var(--danger);
    font-weight: 550;
  }
  .fail {
    display: block;
    margin: 0;
    color: var(--text-2);
  }
  .entry:hover .link {
    color: #fff;
    text-decoration-color: rgb(var(--accent-rgb) / 0.8);
  }
  li.failed {
    background: linear-gradient(90deg, rgb(var(--danger-rgb) / 0.07), transparent 70%);
  }

  /* ---------- telemetry: one strip, four cells between hairlines ---------- */
  .telemetry {
    flex: none;
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    margin: 14px 0 16px;
    overflow: hidden;
  }
  .cell {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 5px;
    min-width: 0;
    min-height: 88px;
    padding: 14px 16px 14px;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .cell:hover {
    background: rgb(255 255 255 / 0.022);
  }
  .cell:hover :global(.spark) {
    --dot: rgb(255 255 255 / 0.44);
    --tip: rgb(255 255 255 / 0.85);
  }
  .cell + .cell {
    border-left: 1px solid var(--border-subtle);
  }
  .cell dt {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--text-3);
    font: 500 11.5px / 1.2 var(--face-ui);
  }
  .cell dd {
    margin: 0;
    font: 650 var(--t-fig) / 1.05 var(--face-ui);
    letter-spacing: -0.032em;
    color: var(--text);
  }
  .cell dd .unit {
    font-size: 13.5px;
    font-weight: 550;
    letter-spacing: -0.01em;
    color: var(--text-3);
  }
  .sub {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--text-3);
    font: 500 11px / 1.2 var(--face-ui);
  }
  /* The fortnight stands in the cell's lower right corner, clear of the label. */
  .cell :global(.spark) {
    position: absolute;
    right: 16px;
    bottom: 14px;
  }
  @container home (max-width: 800px) {
    /* A narrow window keeps the last six days of each, and Recent drops each entry's timing. */
    .cell :global(.spark) {
      width: 30px;
    }
    .meta .num {
      display: none;
    }
  }
  @container home (max-width: 600px) {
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
</style>
