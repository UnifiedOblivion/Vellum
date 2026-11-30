<script module lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import type { Entry as RetriedEntry } from "../lib/api";
  /** Retries still running, kept outside the page: leaving History and coming back mid-retry must
   *  not let the same recording be sent (and paid for) twice, and the page showing when one ends
   *  gets its result. */
  const inFlight = new SvelteSet<number>();
  let showing: ((e: RetriedEntry) => void) | null = null;
</script>

<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { slide } from "svelte/transition";
  import { emit } from "@tauri-apps/api/event";
  import { cubicOut } from "svelte/easing";
  import { api, on, type Entry, type OverlayState } from "../lib/api";
  import { relTime, secs, store, clockTime } from "../lib/store.svelte";
  import { wordDiff } from "../lib/diff";
  import { isCalm } from "../lib/motion";
  import Manuscript, { group, type Shown } from "../components/Manuscript.svelte";
  import Icon from "../components/Icon.svelte";
  import Loader from "../components/Loader.svelte";
  import Confirm from "../components/Confirm.svelte";
  import Segmented from "../components/Segmented.svelte";
  import AppBadge from "../components/AppBadge.svelte";
  import PageActions from "../components/PageActions.svelte";
  import { toast } from "../lib/toast.svelte";

  const PAGE = 40;
  type View = "edits" | "clean" | "heard";

  let items = $state<Entry[]>([]);
  let query = $state("");
  let more = $state(false);
  /** Rows being retried. A set, not one id: a second Retry started while the first is still
   *  running used to lose its "Transcribing…" state (and its disabled button) when the first ended. */
  const busy = inFlight;
  const setBusy = (id: number, on: boolean) => {
    if (on) inFlight.add(id);
    else inFlight.delete(id);
  };
  const applyRetried = (u: Entry) => (items = items.map((x) => (x.id === u.id ? u : x)));
  showing = applyRetried;
  onDestroy(() => {
    if (showing === applyRetried) showing = null;
  });
  let copied = $state<number | null>(null);
  let opened = $state<Set<number>>(new Set());
  let views = $state<Record<number, View>>({});
  /** The change a ledger chip points at, per entry; pinned survives the pointer leaving. */
  let focus = $state<Record<number, number | null>>({});
  let pinned = $state<Record<number, number | null>>({});
  let confirmClear = $state(false);
  let retryError = $state<Record<number, string>>({});
  let timer: number | undefined;
  let un: (() => void) | undefined;

  type Ledger = {
    shown: Shown[] | null;
    removed: { i: number; words: string }[];
    changed: { i: number; from: string; to: string }[];
    added: { i: number; text: string }[];
    breaks: number;
    kept: number | null;
    total: number;
  };

  /** What cleanup did to one dictation, worked out from what was heard and what was written. */
  function ledger(e: Entry): Ledger {
    const empty: Ledger = { shown: null, removed: [], changed: [], added: [], breaks: 0, kept: null, total: 0 };
    if (e.mode !== "dictate" || e.status !== "ok" || !e.raw || e.raw === e.text) return empty;
    const pieces = wordDiff(e.raw, e.text);
    if (!pieces) return empty;
    const shown = group(pieces);
    const l: Ledger = { ...empty, shown };
    shown.forEach((p, i) => {
      if (p.kind === "cut") l.removed.push({ i, words: p.words.join(" ") });
      else if (p.kind === "changed") l.changed.push({ i, from: p.from, to: p.to });
      else if (p.kind === "added") {
        if (p.text === "\n") l.breaks++;
        else l.added.push({ i, text: p.text });
      }
    });
    const said = pieces.filter((p) => p.kind === "struck" || p.kind === "changed" || (p.kind === "same" && p.text !== "\n")).length;
    const same = pieces.filter((p) => p.kind === "same" && p.text !== "\n").length;
    l.kept = said ? Math.round((same / said) * 100) : null;
    l.total = l.removed.reduce((n, r) => n + r.words.split(" ").length, 0) + l.changed.length + l.added.length + l.breaks;
    return l;
  }
  // Word diffs are kept per entry, so a new dictation or another page diffs only what is new.
  const ledgers = new Map<number, { e: Pick<Entry, "raw" | "text" | "mode" | "status">; l: Ledger }>();
  function ledgerOf(e: Entry): Ledger {
    const hit = ledgers.get(e.id);
    if (hit && hit.e.raw === e.raw && hit.e.text === e.text && hit.e.mode === e.mode && hit.e.status === e.status) return hit.l;
    const l = ledger(e);
    ledgers.set(e.id, { e: { raw: e.raw, text: e.text, mode: e.mode, status: e.status }, l });
    return l;
  }
  const info = $derived(new Map(items.map((e) => [e.id, ledgerOf(e)])));

  /** Each reset starts a new generation; a page that arrives for an older one is dropped. */
  let generation = 0;
  let paging = false;
  async function load(reset = true, q = query) {
    if (!reset && paging) return false; // one "Load more" at a time, so a double click can't repeat a page
    const gen = reset ? ++generation : generation;
    paging = !reset;
    try {
      const page = await api.historyList(q.trim(), PAGE, reset ? 0 : items.length);
      if (gen !== generation) return false;
      items = reset ? page : [...items, ...page];
      more = page.length === PAGE;
      return true;
    } finally {
      if (!reset) paging = false;
    }
  }
  function search() {
    clearTimeout(timer);
    timer = window.setTimeout(() => load(true), 160);
  }
  /** From the "No results" state: empty the search and show everything again. The query is
   *  emptied only once the full list is in, so "No dictations yet" never flashes in between, and
   *  focus goes to the search field because the button that had it is gone. */
  let searchEl = $state<HTMLInputElement>();
  async function clearSearch() {
    clearTimeout(timer);
    if (await load(true, "")) query = "";
    searchEl?.focus();
  }
  let gone = false;
  onMount(() => {
    // The listener is held before the first load, so leaving early can't strand it.
    on<OverlayState>("vellum://overlay", (s) => {
      if (gone) return;
      if (s.phase === "done" || s.phase === "answer" || s.phase === "error") load(true);
    }).then((u) => (gone ? u() : (un = u)));
    load();
  });
  onDestroy(() => {
    gone = true;
    // A search typed just before leaving would otherwise still run against a page that's gone.
    clearTimeout(timer);
    un?.();
  });

  function toggle(id: number) {
    const next = new Set(opened);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    opened = next;
  }
  const viewOf = (id: number): View => views[id] ?? "edits";
  function point(id: number, i: number | null) {
    focus[id] = i ?? pinned[id] ?? null;
    if (i != null && viewOf(id) === "heard") views[id] = "edits";
  }
  function pin(id: number, i: number) {
    pinned[id] = pinned[id] === i ? null : i;
    focus[id] = pinned[id];
    if (viewOf(id) === "heard") views[id] = "edits";
  }

  async function copy(e: Entry) {
    await api.copyText(e.text);
    copied = e.id;
    toast("Copied to clipboard");
    setTimeout(() => (copied = null), 1400);
  }
  async function retry(e: Entry) {
    if (inFlight.has(e.id)) return;
    setBusy(e.id, true);
    retryError[e.id] = "";
    try {
      const updated = await api.historyRetry(e.id);
      showing?.(updated);
      toast(updated.status === "ok" ? "Transcription succeeded" : "Transcription failed", updated.status === "ok" ? "done" : "error");
    } catch (err) {
      retryError[e.id] = String(err);
    } finally {
      setBusy(e.id, false);
    }
  }
  async function remove(e: Entry) {
    await api.historyDelete(e.id);
    items = items.filter((x) => x.id !== e.id);
    toast("Dictation deleted", "info");
  }
  async function clearAll() {
    await api.historyClear();
    items = [];
    toast("History cleared", "info");
  }
  const modeLabel: Record<string, string> = { dictate: "Dictation", command: "Edit", ask: "Ask" };
  const short = (model: string) => model.split("/").pop() ?? model;
  const money = (c: number) => `$${c < 0.01 ? c.toFixed(4) : c.toFixed(3)}`;

  // Day headings
  function dayKey(iso: string) {
    return new Date(iso).toDateString();
  }
  function dayLabel(iso: string) {
    const d = new Date(iso);
    const today = new Date();
    const y = new Date();
    y.setDate(today.getDate() - 1);
    if (d.toDateString() === today.toDateString()) return "Today";
    if (d.toDateString() === y.toDateString()) return "Yesterday";
    return d.toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" });
  }

  /** The list in day groups, each entry keeping its place in the whole list (for the stagger). */
  const days = $derived.by(() => {
    const out: { key: string; label: string; rows: { e: Entry; i: number }[] }[] = [];
    items.forEach((e, i) => {
      const key = dayKey(e.createdAt);
      const last = out[out.length - 1];
      if (last && last.key === key) last.rows.push({ e, i });
      else out.push({ key, label: dayLabel(e.createdAt), rows: [{ e, i }] });
    });
    return out;
  });
  const removedWords = (l: Ledger) => l.removed.reduce((n, r) => n + r.words.split(" ").length, 0);

  /** The three steps from letting go to text in the app, sized by how long each took. */
  function steps(e: Entry) {
    const heard = Math.max(0, e.sttMs);
    const polished = Math.max(0, e.llmMs);
    const total = Math.max(e.totalMs, heard + polished);
    const paste = Math.max(0, total - heard - polished);
    return { heard, polished, paste, total: total || 1 };
  }
  const drawer = () => ({ duration: isCalm() ? 0 : 240, easing: cubicOut });
</script>

<!-- The top bar carries the list's count, its search and its one destructive action. -->
<PageActions
  count={items.length ? `${items.length}${more ? "+" : ""}` : null}
  countLabel="{items.length}{more ? ' or more' : ''} {items.length === 1 ? 'dictation' : 'dictations'}"
>
  <label class="search-field tb-search">
    <Icon name="search" size={14} />
    <input class="input sm" type="search" placeholder="Search text or app" bind:value={query} bind:this={searchEl} oninput={search} aria-label="Search history" />
  </label>
  {#if items.length}
    <button class="btn sm quiet clear" onclick={() => (confirmClear = true)} title="Clear history" data-tip-desc="Remove all saved dictations and audio recordings from this PC."
      ><Icon name="trash" size={14} /><span class="clear-label">Clear history</span></button
    >
  {/if}
</PageActions>

<header class="page-head">
  <h1 class="h-page">History</h1>
  <p class="lede">
    Dictations are stored on this PC. Select any entry to inspect cleanup changes, original speech, and timing.
  </p>
  <!-- The note is the way there: it opens Settings › Privacy instead of only naming it. -->
  {#if !store.settings?.historyEnabled}
    <p class="off">
      <button class="tag warn off-link" type="button" title="Open Privacy settings" onclick={() => emit("vellum://navigate", "privacy")}>
        <Icon name="alert" size={12} />History is turned off in Settings › Privacy<Icon name="arrowRight" size={12} />
      </button>
    </p>
  {/if}
</header>

<Confirm
  bind:open={confirmClear}
  title="Clear all history?"
  body="This permanently deletes all saved dictations and audio recordings on this PC."
  confirm="Clear history"
  onconfirm={clearAll}
/>

{#if !items.length}
  <div class="empty-studio">
    <span class="well-ico lg" aria-hidden="true"><Icon name={query ? "search" : "history"} size={18} /></span>
    {#if query}
      <h2>No results for "{query}"</h2>
      <p>Try a different word or app name.</p>
      <button class="btn sm reset-search" type="button" onclick={clearSearch}>Clear search</button>
    {:else}
      <h2>No dictations yet</h2>
      <p>Hold your dictation shortcut in any app and speak. Past dictations appear here with cleanup changes and timing.</p>
    {/if}
  </div>
{:else}
  {#each days as d (d.key)}
    <section class="day-group">
      <h2 class="day">{d.label}<span class="day-n num" aria-label="{d.rows.length} {d.rows.length === 1 ? 'dictation' : 'dictations'}">{d.rows.length}</span></h2>
      <ol class="rows list">
        {#each d.rows as { e, i } (e.id)}
          {@const l = info.get(e.id)!}
          {@const isOpen = opened.has(e.id)}
          <li class="entry rise" class:failed={e.status === "failed"} class:open={isOpen} style:--i={i}>
            <div class="meta">
              <span class="bits">
                {#if e.app}<AppBadge app={e.app} process={e.process} />{/if}
                <time datetime={e.createdAt} title={`${new Date(e.createdAt).toLocaleDateString()} ${clockTime(new Date(e.createdAt))}`}>{relTime(e.createdAt)}</time>
                {#if e.mode !== "dictate"}<span class="mode"><Icon name={e.mode === "ask" ? "info" : "quill"} size={12} />{modeLabel[e.mode] ?? e.mode}</span>{/if}
                {#if e.style && e.mode === "dictate"}<span class="style">{e.style}</span>{/if}
                {#if e.status === "failed"}<span class="fail-k"><Icon name="alert" size={12} />Not transcribed</span>{/if}
              </span>
              <span class="actions">
                {#if e.status === "ok"}
                  <button
                    class="btn xs quiet icon"
                    class:done={copied === e.id}
                    title={copied === e.id ? "Copied" : "Copy text"}
                    data-tip-desc={copied === e.id ? undefined : "Copy the final text that was inserted."}
                    aria-label="Copy text"
                    onclick={() => copy(e)}
                  >
                    <Icon name={copied === e.id ? "check" : "copy"} size={14} />
                  </button>
                {/if}
                {#if e.audioPath && e.mode !== "ask"}
                  <button
                    class="btn xs"
                    class:primary={e.status === "failed"}
                    class:quiet={e.status !== "failed"}
                    disabled={busy.has(e.id)}
                    onclick={() => retry(e)}
                    title="Retry transcription"
                    data-tip-desc="Re-run transcription using the saved audio recording."
                  >
                    {#if busy.has(e.id)}<Loader />Transcribing…{:else}<Icon name="retry" size={13} />Retry{/if}
                  </button>
                {/if}
                <button
                  class="btn xs quiet icon del"
                  title={e.status === "failed" ? "Dismiss" : "Delete entry"}
                  data-tip-desc="Delete this dictation and its saved audio from this PC."
                  aria-label="Delete"
                  onclick={() => remove(e)}
                >
                  <Icon name="trash" size={14} />
                </button>
              </span>
            </div>

            {#if e.status === "failed"}
              <p class="err">{e.error || "Transcription failed."} {#if e.audioPath && e.mode !== "ask"}The recording is saved on this PC, so you can retry without speaking again.{/if}</p>
            {:else}
              <button class="summary" aria-expanded={isOpen} aria-controls="detail-{e.id}" onclick={() => toggle(e.id)}>
                <span class="preview" class:full={isOpen}>{e.text}</span>
                <span class="strip num">
                  {#if e.mode !== "dictate"}
                    <span class="quiet-note">{e.mode === "ask" ? "Assistant answer" : "Edit or write"}</span>
                  {:else if l.total}
                    {#if l.removed.length}<span class="tally-k t-cut" title="Removed" data-tip-desc="Fillers, stutters, and false starts removed by cleanup. Expand to inspect."
                        ><Icon name="minus" size={11} /><b>{removedWords(l)}</b> removed</span
                      >{/if}
                    {#if l.changed.length}<span class="tally-k t-chg" title="Rewritten" data-tip-desc="Words replaced by cleanup, such as self-corrections or spelling fixes. Expand to compare."
                        ><Icon name="swap" size={11} /><b>{l.changed.length}</b> rewritten</span
                      >{/if}
                    {#if l.added.length}<span class="tally-k t-add" title="Added" data-tip-desc="Words inserted by cleanup that were not in the raw transcript."
                        ><Icon name="plus" size={11} /><b>{l.added.length}</b> added</span
                      >{/if}
                    {#if l.breaks}<span class="tally-k t-brk" title="Line breaks" data-tip-desc="Line breaks added from spoken commands or smart formatting."
                        ><Icon name="returnKey" size={11} /><b>{l.breaks}</b> {l.breaks === 1 ? "line break" : "line breaks"}</span
                      >{/if}
                  {:else}
                    <span class="quiet-note"><Icon name="check" size={11} />No cleanup changes</span>
                  {/if}
                  <span class="facts"><span>{e.words} words</span>{#if e.totalMs}<span aria-hidden="true">·</span><span>in {secs(e.totalMs)}</span>{/if}</span>
                  <span class="chev" aria-hidden="true"><Icon name="chevron" size={13} /></span>
                </span>
              </button>

              {#if isOpen}
                {@const s = steps(e)}
                <div class="detail" id="detail-{e.id}" transition:slide={drawer()}>
                  {#if e.mode === "dictate" && l.shown}
                    <div class="detail-head">
                      <Segmented
                        label="Transcript view"
                        value={viewOf(e.id)}
                        onchange={(v) => (views[e.id] = v)}
                        options={[
                          { value: "edits", label: "Changes" },
                          { value: "clean", label: "Final text" },
                          { value: "heard", label: "Original" },
                        ]}
                      />
                      {#if l.kept != null}<span class="kept num" title="Percentage of spoken words kept unchanged in the final text">{l.kept}% unchanged</span>{/if}
                    </div>
                    <div class="text">
                      {#if viewOf(e.id) === "heard"}
                        <p class="ms heard selectable">{e.raw}</p>
                      {:else}
                        <Manuscript raw={e.raw} text={e.text} view={viewOf(e.id) === "edits" ? "edits" : "clean"} focus={focus[e.id] ?? null} />
                      {/if}
                    </div>

                    <section class="ledger" aria-label="Cleanup changes">
                      {#if l.removed.length}
                        <div class="lg">
                          <span class="lg-k cut"><Icon name="minus" size={12} />Removed</span>
                          <span class="lg-v">
                            {#each l.removed as r (r.i)}
                              <button class="mark cut" class:on={pinned[e.id] === r.i} onpointerenter={() => point(e.id, r.i)} onpointerleave={() => point(e.id, null)} onfocus={() => point(e.id, r.i)} onblur={() => point(e.id, null)} onclick={() => pin(e.id, r.i)}>{r.words}</button>
                            {/each}
                          </span>
                        </div>
                      {/if}
                      {#if l.changed.length}
                        <div class="lg">
                          <span class="lg-k chg"><Icon name="swap" size={12} />Rewritten</span>
                          <span class="lg-v">
                            {#each l.changed as c (c.i)}
                              <button class="mark chg" class:on={pinned[e.id] === c.i} onpointerenter={() => point(e.id, c.i)} onpointerleave={() => point(e.id, null)} onfocus={() => point(e.id, c.i)} onblur={() => point(e.id, null)} onclick={() => pin(e.id, c.i)}><s>{c.from}</s><Icon name="arrowRight" size={11} /><span>{c.to}</span></button>
                            {/each}
                          </span>
                        </div>
                      {/if}
                      {#if l.added.length || l.breaks}
                        <div class="lg">
                          <span class="lg-k add"><Icon name="plus" size={12} />Added</span>
                          <span class="lg-v">
                            {#each l.added as a (a.i)}
                              <button class="mark add" class:on={pinned[e.id] === a.i} onpointerenter={() => point(e.id, a.i)} onpointerleave={() => point(e.id, null)} onfocus={() => point(e.id, a.i)} onblur={() => point(e.id, null)} onclick={() => pin(e.id, a.i)}>{a.text}</button>
                            {/each}
                            {#if l.breaks}<span class="mark static"><Icon name="returnKey" size={11} />{l.breaks} {l.breaks === 1 ? "new line" : "new lines"}</span>{/if}
                          </span>
                        </div>
                      {/if}
                    </section>
                  {:else if e.mode === "dictate"}
                    <div class="text"><p class="ms selectable">{e.text}</p></div>
                    <p class="note">{e.raw && e.raw !== e.text ? "This entry is too long for a word-by-word comparison." : "No changes were made during cleanup."}</p>
                  {:else}
                    <div class="text qa">
                      <p class="qa-k">{e.mode === "ask" ? "You asked" : "You said"}</p>
                      <p class="ms heard selectable">{e.raw}</p>
                      <p class="qa-k">{e.mode === "ask" ? "Answer" : "Result"}</p>
                      <p class="ms selectable">{e.text}</p>
                    </div>
                  {/if}

                  <div class="pipe" aria-label="Timing">
                    <div class="bar" aria-hidden="true">
                      <i class="b-heard" style:flex-grow={s.heard}></i>
                      {#if s.polished}<i class="b-pol" style:flex-grow={s.polished}></i>{/if}
                      {#if s.paste}<i class="b-paste" style:flex-grow={s.paste}></i>{/if}
                    </div>
                    <dl class="stages num">
                      <div class="st-heard"><dt>Transcribed</dt><dd>{secs(e.sttMs)}{#if e.sttModel}<small>{short(e.sttModel)}</small>{/if}</dd></div>
                      <div class="st-pol">
                        <dt>Cleanup</dt>
                        <dd>
                          {e.llmMs ? secs(e.llmMs) : l.total ? "On this PC" : "Skipped"}
                          <small>{e.llmMs ? (e.style ? `${e.style} style` : "AI cleanup") : l.total ? "Dictionary and spacing rules" : "No changes needed"}</small>
                        </dd>
                      </div>
                      {#if e.totalMs}<div class="st-paste"><dt>Total</dt><dd>{secs(e.totalMs)}<small>after release</small></dd></div>{/if}
                      <div><dt>Spoken</dt><dd>{e.durationMs ? secs(e.durationMs) : "—"}<small>{e.words} words{#if e.cost > 0}{" · "}{money(e.cost)}{/if}</small></dd></div>
                    </dl>
                  </div>
                </div>
              {/if}
            {/if}
            {#if retryError[e.id]}<p class="err">{retryError[e.id]}</p>{/if}
          </li>
        {/each}
      </ol>
    </section>
  {/each}
  {#if more}<button class="btn sm more" onclick={() => load(false)}>Load more</button>{/if}
{/if}

<style>
  /* ---------- the top bar's search and clear ---------- */
  .tb-search {
    flex: 0 1 240px;
    width: 240px;
    min-width: 140px;
  }
  .clear:hover {
    color: var(--danger);
    background: var(--danger-wash);
  }
  @media (max-width: 1040px) {
    .tb-search {
      width: 180px;
    }
    .clear {
      width: 28px;
      padding: 0;
      justify-content: center;
    }
    .clear-label {
      display: none;
    }
  }

  .off {
    margin: var(--s-3) 0 0;
  }
  /* The warning tag as a button: the same amber tag, a touch brighter under the pointer. */
  .off-link {
    appearance: none;
    border: 0;
    font-family: inherit;
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .off-link:hover {
    background: rgb(var(--warn-rgb) / 0.18);
  }
  .reset-search {
    margin-top: 12px;
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  /* A day: a quiet heading with its count, then the day's folio. */
  .day-group + .day-group {
    margin-top: var(--s-6);
  }
  .day {
    display: flex;
    align-items: center;
    gap: 7px;
    margin: 0 0 var(--s-2);
    padding-left: 2px;
    font: 550 var(--t-xs) / 1 var(--face-ui);
    color: var(--text-3);
  }
  .day-n {
    color: var(--text-4);
    font-weight: 500;
  }
  .day-n::before {
    content: "·" / "";
    margin-right: 7px;
  }

  /* ---------- one dictation: a row in its day's folio ---------- */
  .entry {
    position: relative;
    padding: 12px 14px 12px 16px;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .entry + .entry {
    border-top: 1px solid var(--border-subtle);
  }
  .entry:hover {
    background: rgb(255 255 255 / 0.02);
  }
  .entry.open {
    background: rgb(255 255 255 / 0.015);
  }
  .entry.failed {
    background: linear-gradient(90deg, rgb(var(--danger-rgb) / 0.07), transparent 70%);
  }
  .meta {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    min-height: 22px;
  }
  /* App, time, mode, style: one line of type, dotted apart. */
  .bits {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    min-width: 0;
    color: var(--text-3);
    font: 500 var(--t-xs) / 1 var(--face-ui);
  }
  .bits > :global(*:not(:first-child))::before {
    content: "·" / "";
    margin: 0 7px;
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
  /* Row actions wait out of sight and come forward with the row (or its keyboard focus). */
  .actions {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 2px;
    opacity: 0;
    transition: opacity var(--dur-std) var(--ease-std);
  }
  .entry:hover .actions,
  .entry:focus-within .actions,
  .entry.open .actions,
  .entry.failed .actions {
    opacity: 1;
  }
  .actions .btn.done {
    color: var(--ok);
  }
  .actions .btn.del:hover {
    color: var(--danger);
    background: var(--danger-wash);
  }

  /* the row's body opens it */
  .summary {
    appearance: none;
    display: block;
    width: 100%;
    margin: 6px 0 0;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    text-align: left;
    cursor: pointer;
    border-radius: var(--r-sm);
  }
  .summary:focus-visible {
    outline-offset: 4px;
  }
  .preview {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    font: 400 14.5px / 1.55 var(--face-book);
    font-optical-sizing: auto;
    color: var(--text);
    max-width: 74ch;
    text-wrap: pretty;
  }
  /* open: the inspector below carries the text, so the preview steps back to one quiet line */
  .preview.full {
    -webkit-line-clamp: 1;
    line-clamp: 1;
    color: var(--text-3);
  }
  /* The whisper line: what cleanup did, then the facts and the chevron. */
  .strip {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 14px;
    margin-top: 7px;
    font: 500 11.5px / 1 var(--face-ui);
  }
  .quiet-note {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text-3);
  }
  .facts {
    display: inline-flex;
    gap: 5px;
    margin-left: auto;
    color: var(--text-3);
  }
  .chev {
    display: inline-grid;
    place-items: center;
    width: 20px;
    height: 18px;
    margin-left: -8px;
    border-radius: 5px;
    color: var(--text-3);
    transition:
      transform var(--dur-panel) var(--ease-out),
      color var(--dur-fast),
      background var(--dur-fast);
  }
  .summary:hover .chev {
    color: var(--text);
    background: rgb(255 255 255 / 0.06);
  }
  .entry.open .chev {
    transform: rotate(90deg);
    color: var(--text);
  }

  /* ---------- the inspector: a recessed well that opens under the row ---------- */
  .detail {
    margin: 12px -14px -12px -16px;
    padding: 14px 16px 16px;
    background: var(--bg-well);
    border-top: 1px solid var(--border-subtle);
  }
  .detail-head {
    display: flex;
    align-items: center;
    gap: var(--s-3);
    margin-bottom: 12px;
  }
  .kept {
    margin-left: auto;
    color: var(--text-3);
    font-size: var(--t-xs);
  }
  .text {
    max-height: 248px;
    overflow: auto;
    overscroll-behavior: contain;
  }
  .text :global(.ms) {
    font-size: 15px;
    max-width: 74ch;
  }
  .heard {
    color: var(--text-2);
    font-style: italic;
    margin: 0;
  }
  .qa .ms {
    margin: 0 0 8px;
  }
  .qa-k {
    margin: 0 0 3px;
    font: 550 var(--t-xs) / 1 var(--face-ui);
    color: var(--text-3);
  }
  .note {
    margin: 8px 0 0;
    font-size: var(--t-xs);
    color: var(--text-3);
  }

  /* the ledger: every change, by kind, each pointing at its place in the text */
  .ledger {
    display: grid;
    gap: 8px;
    margin-top: 14px;
  }
  /* Scoped to the ledger: the empty state's tile is also `.lg`, and a bare `.lg` here pushed its
     glyph out of the tile into a second column. */
  .ledger .lg {
    display: grid;
    grid-template-columns: 92px 1fr;
    gap: 10px;
    align-items: start;
  }
  .lg-k {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    font: 550 var(--t-xs) / 1 var(--face-ui);
    color: var(--text-2);
  }
  .lg-k.cut :global(.icon) {
    color: var(--danger);
  }
  .lg-k.chg :global(.icon) {
    color: var(--live-2);
  }
  .lg-k.add :global(.icon) {
    color: var(--text);
  }
  .lg-v {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  /* Ledger chips: wash only, like the marks they point at; a ring only when pointed at. */
  .mark {
    appearance: none;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--r-sm);
    font: 400 13.5px / 1 var(--face-book);
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      box-shadow var(--dur-std) var(--ease-std);
  }
  .mark:focus-visible {
    outline-offset: 2px;
  }
  .mark.cut {
    color: rgb(var(--text-rgb) / 0.72);
    background: rgb(var(--danger-rgb) / 0.13);
    text-decoration: line-through;
    text-decoration-color: rgb(var(--danger-rgb) / 0.75);
  }
  .mark.cut:hover,
  .mark.cut.on {
    background: rgb(var(--danger-rgb) / 0.22);
    box-shadow: inset 0 0 0 1px rgb(var(--danger-rgb) / 0.6);
  }
  .mark.chg,
  .mark.add {
    color: var(--live-pale);
    background: rgb(var(--live-rgb) / 0.16);
  }
  .mark.chg:hover,
  .mark.chg.on,
  .mark.add:hover,
  .mark.add.on {
    background: rgb(var(--live-rgb) / 0.28);
    box-shadow: inset 0 0 0 1px rgb(var(--live-rgb) / 0.7);
  }
  .mark.chg s {
    color: rgb(var(--text-rgb) / 0.55);
    text-decoration-color: rgb(var(--danger-rgb) / 0.75);
  }
  .mark.chg :global(.icon) {
    color: var(--text-3);
  }
  .mark.static {
    cursor: default;
    font: 500 var(--t-xs) / 1 var(--face-ui);
    color: var(--text-2);
    background: rgb(255 255 255 / 0.05);
  }

  /* timing: one bar, sized by where the time went (heard in dim white, cleanup in the main
     colour, the paste in white), over the figures */
  .pipe {
    margin-top: 16px;
    padding-top: 14px;
    border-top: 1px solid var(--border-subtle);
  }
  .bar {
    display: flex;
    gap: 3px;
    height: 3px;
    margin-bottom: 12px;
  }
  .bar i {
    flex-basis: 0;
    min-width: 6px;
    border-radius: 2px;
    transform-origin: left;
    animation: grow 560ms var(--ease-out) backwards;
  }
  .b-heard {
    background: rgb(255 255 255 / 0.28);
  }
  .b-pol {
    background: var(--live);
    animation-delay: 70ms !important;
  }
  .b-paste {
    background: var(--text);
    animation-delay: 140ms !important;
  }
  @keyframes grow {
    from {
      transform: scaleX(0);
    }
  }
  .stages {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 12px;
    margin: 0;
  }
  .stages dt {
    display: flex;
    align-items: center;
    gap: 6px;
    font: 500 11.5px / 1 var(--face-ui);
    color: var(--text-3);
    margin-bottom: 6px;
  }
  /* each stage carries its bar's swatch, so the legend needs no colour words */
  .st-heard dt::before,
  .st-pol dt::before,
  .st-paste dt::before {
    content: "";
    width: 8px;
    height: 3px;
    border-radius: 1px;
    flex: none;
  }
  .st-heard dt::before {
    background: rgb(255 255 255 / 0.28);
  }
  .st-pol dt::before {
    background: var(--live);
  }
  .st-paste dt::before {
    background: var(--text);
  }
  .stages dd {
    margin: 0;
    font: 600 var(--t-sm) / 1.2 var(--face-ui);
    color: var(--text);
  }
  .stages small {
    display: block;
    margin-top: 3px;
    font: 500 11px / 1.25 var(--face-ui);
    color: var(--text-3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .err {
    color: var(--text-2);
    margin: 6px 0 0;
    font-size: var(--t-sm);
  }
  .more {
    margin-top: var(--s-5);
  }
  @media (max-width: 960px) {
    .stages {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
</style>
