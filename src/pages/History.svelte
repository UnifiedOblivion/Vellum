<script module lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import type { Entry as RetriedEntry, HistoryKind } from "../lib/api";
  /** Retries still running, kept outside the page: leaving History and coming back mid-retry must
   *  not let the same recording be sent (and paid for) twice, and the page showing when one ends
   *  gets its result. */
  const inFlight = new SvelteSet<number>();
  let showing: ((e: RetriedEntry) => void) | null = null;
  /** The filter last used in this window, so coming back to History shows the same list. */
  let lastKind: HistoryKind = "";
  /** Whether the list's rows show what cleanup changed. A preference of this PC's window, kept
   *  in the page's own storage: nothing else needs to know it, so settings.json doesn't. */
  const ROWS_KEY = "historyRows";
  function readRows(): boolean {
    try {
      return localStorage.getItem(ROWS_KEY) === "changes";
    } catch {
      return false;
    }
  }
</script>

<script lang="ts">
  import { onMount, onDestroy, tick } from "svelte";
  import { emit } from "@tauri-apps/api/event";
  import { api, on, type Entry, type HistoryCounts, type OverlayState } from "../lib/api";
  import { relTime, secs, store, clockTime } from "../lib/store.svelte";
  import { credit } from "../lib/credit.svelte";
  import { wordDiff } from "../lib/diff";
  import { undoable, type Waiting } from "../lib/undo";
  import { saveAnswer } from "../lib/answer-note";
  import Manuscript, { group, type Shown } from "../components/Manuscript.svelte";
  import Icon from "../components/Icon.svelte";
  import type { IconName } from "../lib/icons";
  import Loader from "../components/Loader.svelte";
  import Confirm from "../components/Confirm.svelte";
  import Segmented from "../components/Segmented.svelte";
  import AppBadge from "../components/AppBadge.svelte";
  import DotField from "../components/DotField.svelte";
  import PageActions from "../components/PageActions.svelte";
  import { toast } from "../lib/toast.svelte";

  let {
    open = null,
    onteach,
  }: {
    /** A dictation to show, with the search that found it (from the command palette). */
    open?: { id: number; query: string; at: number } | null;
    /** Open Dictionary with a selected 1–3 word transcript phrase prefilled as "how it's often heard". */
    onteach?: (heard: string) => void;
  } = $props();

  const PAGE = 40;
  type View = "edits" | "clean" | "heard";

  let items = $state<Entry[]>([]);
  let counts = $state<HistoryCounts | null>(null);
  let kind = $state<HistoryKind>(lastKind);
  let query = $state("");
  let more = $state(false);
  let loaded = $state(false);
  /** The entry the inspector shows. */
  let selected = $state<number | null>(null);
  let view = $state<View>("edits");
  /** The change a ledger chip points at; pinned survives the pointer leaving. */
  let focus = $state<number | null>(null);
  let pinned = $state<number | null>(null);
  let ledgerOpen = $state(false);
  let rowChanges = $state(readRows());
  /** Rows being retried. A set, not one id: a second Retry started while the first is still
   *  running used to lose its "Transcribing…" state (and its disabled button) when the first ended. */
  const busy = inFlight;
  const setBusy = (id: number, on: boolean) => {
    if (on) inFlight.add(id);
    else inFlight.delete(id);
  };
  /** Whether an entry belongs under a filter chip. */
  const ofKind = (e: Entry, k: HistoryKind) => k === "" || (k === "failed" ? e.status !== "ok" : e.mode === k);
  /** A retry came back. Under a filter it no longer fits (Failed, once it succeeds) the entry
   *  leaves the list and the row that takes its place is chosen. The counts follow either way. */
  function applyRetried(u: Entry) {
    if (ofKind(u, shownFor.k)) items = items.map((x) => (x.id === u.id ? u : x));
    else if (items.some((x) => x.id === u.id)) {
      const at = visible.findIndex((x) => x.id === u.id);
      const next = at < 0 ? null : (visible[at + 1] ?? visible[at - 1] ?? null);
      const was = selected === u.id;
      items = items.filter((x) => x.id !== u.id);
      if (was) {
        select(next?.id ?? null);
        // Its Retry button had the keyboard and is gone: focus goes to the row now showing, or
        // to the search field, instead of falling to the window.
        tick().then(() => {
          if (document.activeElement && document.activeElement !== document.body) return;
          (next ? rowEl(next.id) : searchEl)?.focus();
        });
      }
    }
    void refreshCounts();
  }
  showing = applyRetried;
  /** Entries deleted on screen and still waiting on their Undo. */
  const hidden = new SvelteSet<number>();
  /** Each waiting delete, so leaving the page can carry them out and Clear history can end them. */
  const waiting = new Map<number, Waiting>();
  let copied = $state<number | null>(null);
  let copyTimer: number | undefined;
  let confirmClear = $state(false);
  let retryError = $state<Record<number, string>>({});
  let timer: number | undefined;
  let un: (() => void) | undefined;
  let listEl = $state<HTMLElement>();
  let searchEl = $state<HTMLInputElement>();
  let inspBodyEl = $state<HTMLElement>();
  /** A 1–3 word selection inside the inspector's transcript sheet, offered as "Teach spelling". */
  let teachPhrase = $state("");
  function syncTeachSelection() {
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || !sel.anchorNode || !sel.focusNode) {
      teachPhrase = "";
      return;
    }
    const sheet = inspBodyEl?.querySelector(".sheet");
    if (!sheet || !sheet.contains(sel.anchorNode) || !sheet.contains(sel.focusNode)) {
      teachPhrase = "";
      return;
    }
    const cleaned = sel
      .toString()
      .trim()
      .replace(/^[\s.,!?;:"'()[\]{}“”‘’—–-]+|[\s.,!?;:"'()[\]{}“”‘’—–-]+$/g, "")
      .replace(/\s+/g, " ");
    const words = cleaned ? cleaned.split(" ") : [];
    teachPhrase = words.length >= 1 && words.length <= 3 && cleaned.length >= 2 && cleaned.length <= 48 ? cleaned : "";
  }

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
  /** Let a deleted entry's diff go. Emptied as well as dropped: the inspector's last look at it
   *  can outlive the entry (a value in the markup that the next entry shown never asks for
   *  keeps its last answer), and then what is kept is an empty ledger, not the words. */
  function dropLedger(id: number) {
    const hit = ledgers.get(id);
    if (!hit) return;
    Object.assign(hit.l, { shown: null, removed: [], changed: [], added: [] });
    ledgers.delete(id);
  }
  const visible = $derived(items.filter((e) => !hidden.has(e.id)));
  const info = $derived(new Map(visible.map((e) => [e.id, ledgerOf(e)])));
  const current = $derived(visible.find((e) => e.id === selected) ?? null);
  const removedWords = (l: Ledger) => l.removed.reduce((n, r) => n + r.words.split(" ").length, 0);
  const wordsIn = (text: string) => text.split(/\s+/).filter(Boolean).length;

  /** Each reset starts a new generation; a page that arrives for an older one is dropped. */
  let generation = 0;
  /** The generation whose first page is on screen, and the search and filter it was asked with.
   *  "Load more" continues that list and no other: it waits while a reset is still out, and it
   *  asks with these, not with whatever the field and the chips read by now. */
  let settled = 0;
  let shownFor: { q: string; k: HistoryKind } = { q: "", k: "" };
  let paging = false;
  /** Every reading of the counts takes the next number, whoever asks for it: a list being
   *  loaded, a delete, an Undo, a retry. A reading is shown only if none was asked after it, so
   *  the newest always wins, however late an older answer comes in. */
  let countsSeq = 0;
  const askCounts = (q: string) => {
    const seq = ++countsSeq;
    return api.historyCounts(q).then((c) => ({ seq, c }));
  };
  async function load(reset = true, q = query, k: HistoryKind = kind) {
    if (!reset) return loadMore();
    const gen = ++generation;
    const text = q.trim();
    const [page, first] = await Promise.all([api.historyList(text, PAGE, 0, k), askCounts(text)]);
    // A delete or an Undo while this was out had the counts read again, for the list then on
    // screen. This list's own were read before that change: they are read once more, so it
    // lands with counts that are both its own and current.
    let read = first;
    while (read.seq !== countsSeq && gen === generation) read = await askCounts(text);
    if (gen !== generation) return false;
    items = page;
    settled = gen;
    shownFor = { q: text, k };
    more = page.length === PAGE;
    counts = read.c;
    loaded = true;
    teachPhrase = "";
    // Diffs are kept for the rows the list holds, so what left it is not kept in memory.
    const here = new Set(page.map((e) => e.id));
    for (const id of [...ledgers.keys()]) if (!here.has(id)) ledgers.delete(id);
    keepSelection();
    return true;
  }
  async function loadMore() {
    // One at a time, so a double click can't repeat a page; and never while a reset is out.
    if (paging || settled !== generation) return false;
    const gen = generation;
    paging = true;
    try {
      const page = await api.historyList(shownFor.q, PAGE, items.length, shownFor.k);
      if (gen !== generation) return false;
      items = [...items, ...page];
      more = page.length === PAGE;
      keepSelection();
      return true;
    } finally {
      paging = false;
    }
  }
  async function refreshCounts() {
    const read = await askCounts(shownFor.q).catch(() => null);
    if (read && read.seq === countsSeq && !gone) counts = read.c;
  }
  /** Take an entry off the counts, or put it back, without asking: the chips and the top bar
   *  follow a delete and its Undo at once. Always followed by `refreshCounts`, whose reading
   *  outdates any that was asked before the change. */
  function tally(e: Entry, by: 1 | -1) {
    if (!counts) return;
    const c = { ...counts };
    c.all += by;
    if (e.mode === "dictate" || e.mode === "command" || e.mode === "ask") c[e.mode] += by;
    if (e.status !== "ok") c.failed += by;
    counts = c;
  }
  /** The inspector always shows something while the list has rows: the entry it had, else the first. */
  function keepSelection() {
    if (selected !== null && visible.some((e) => e.id === selected)) return;
    select(visible[0]?.id ?? null);
  }
  function select(id: number | null) {
    if (selected === id) return;
    selected = id;
    focus = null;
    pinned = null;
    view = "edits";
    teachPhrase = "";
  }
  function search() {
    clearTimeout(timer);
    timer = window.setTimeout(() => load(true), 160);
  }
  function setKind(k: HistoryKind) {
    kind = lastKind = k;
    clearTimeout(timer);
    void load(true);
  }
  /** From the "No results" state: empty the search and the filter and show everything again. The
   *  query is emptied only once the full list is in, so the first-run state never flashes in
   *  between, and focus goes to the search field because the button that had it is gone. */
  async function clearSearch() {
    clearTimeout(timer);
    if (await load(true, "", "")) {
      query = "";
      kind = lastKind = "";
    }
    searchEl?.focus();
  }
  let gone = false;
  onMount(() => {
    // The inspector's Copy sits in the window's bottom right corner: toasts rise above its footer.
    document.documentElement.style.setProperty("--toast-bottom", "76px");
    // The listener is held before the first load, so leaving early can't strand it.
    on<OverlayState>("vellum://overlay", (s) => {
      if (gone) return;
      if (s.phase === "done" || s.phase === "answer" || s.phase === "error") load(true);
    }).then((u) => (gone ? u() : (un = u)));
    document.addEventListener("selectionchange", syncTeachSelection);
    if (!open) load();
  });
  // A dictation asked for from outside: show the search that found it, with it selected.
  $effect(() => {
    if (!open) return;
    const { id, query: q } = open;
    void open.at;
    query = q;
    kind = lastKind = "";
    void load(true, q, "").then(async () => {
      if (!visible.some((e) => e.id === id)) return;
      select(id);
      await tick();
      listEl?.querySelector<HTMLElement>(`[data-id="${id}"]`)?.scrollIntoView({ block: "nearest" });
    });
  });
  onDestroy(() => {
    gone = true;
    document.removeEventListener("selectionchange", syncTeachSelection);
    document.documentElement.style.removeProperty("--toast-bottom");
    if (showing === applyRetried) showing = null;
    // A search typed just before leaving would otherwise still run against a page that's gone.
    clearTimeout(timer);
    clearTimeout(copyTimer);
    un?.();
    // A delete still waiting on its Undo goes through: its toast outlives the page otherwise.
    for (const w of [...waiting.values()]) void w.commit();
  });

  function point(i: number | null) {
    focus = i ?? pinned;
    if (i != null && view === "heard") view = "edits";
  }
  function pin(i: number) {
    pinned = pinned === i ? null : i;
    focus = pinned;
    if (view === "heard") view = "edits";
  }

  async function copy(e: Entry) {
    await api.copyText(e.text);
    clearTimeout(copyTimer);
    copied = e.id;
    toast("Copied to clipboard");
    copyTimer = window.setTimeout(() => (copied = null), 1400);
  }
  /** Answers kept as notes while this page is open: their button reads "Saved to Notes". */
  const noted = new SvelteSet<number>();
  async function keep(e: Entry) {
    if (noted.has(e.id)) return;
    if (await saveAnswer(e)) {
      noted.add(e.id);
      toast("Saved to Notes");
    } else toast("Could not save note. Try again.", "error");
  }
  async function retry(e: Entry) {
    if (inFlight.has(e.id)) return;
    const prevCost = e.cost ?? 0;
    setBusy(e.id, true);
    retryError[e.id] = "";
    try {
      const updated = await api.historyRetry(e.id);
      showing?.(updated);
      credit.spent(Math.max(0, (updated.cost ?? 0) - prevCost));
      toast(updated.status === "ok" ? "Transcription succeeded" : "Transcription failed", updated.status === "ok" ? "done" : "error");
    } catch (err) {
      retryError[e.id] = String(err);
    } finally {
      setBusy(e.id, false);
    }
  }
  /** Deleting takes the row away and offers Undo; the entry and its audio are removed only when
   *  the Undo runs out (lib/undo.ts). Selection moves to the row that takes its place, and the
   *  counts drop with the row, so the page never shows a number for a list it is not showing. */
  function remove(e: Entry) {
    if (waiting.has(e.id)) return;
    const deletedLabel = e.status === "failed" ? "Entry dismissed" : e.mode === "ask" ? "Answer deleted" : e.mode === "command" ? "Edit deleted" : "Dictation deleted";
    const w = undoable(deletedLabel, {
      key: { kind: "history", id: e.id, created: e.createdAt },
      // Rust has the delete by now, and leaves the entry out of its counts.
      hide: () => {
        const at = visible.findIndex((x) => x.id === e.id);
        const next = at < 0 ? null : (visible[at + 1] ?? visible[at - 1] ?? null);
        const hadFocus = !!listEl?.contains(document.activeElement);
        hidden.add(e.id);
        if (at >= 0) tally(e, -1);
        void refreshCounts();
        if (selected === e.id) select(next?.id ?? null);
        if (hadFocus && next) tick().then(() => rowEl(next.id)?.focus());
      },
      // Rust has let the delete go by now, and counts the entry again.
      restore: () => {
        hidden.delete(e.id);
        waiting.delete(e.id);
        const listed = items.some((x) => x.id === e.id);
        if (listed) tally(e, 1);
        void refreshCounts();
        // Under another filter or search by now, the entry is back but not on screen: the
        // inspector and the list's one tab stop stay on a row that is.
        if (!listed) return keepSelection();
        select(e.id);
        // Focus goes back with it when it is still somewhere in the list.
        const inList = !!listEl?.contains(document.activeElement);
        tick().then(() => {
          rowEl(e.id)?.scrollIntoView({ block: "nearest" });
          if (inList) rowEl(e.id)?.focus();
        });
      },
      commit: async () => {
        waiting.delete(e.id);
        await api.historyDelete(e.id, e.createdAt);
        items = items.filter((x) => x.id !== e.id);
        // Carried out before the row had left the screen (Rust did it, on a way out): nothing
        // here has followed it yet.
        if (!hidden.delete(e.id) && !gone) {
          keepSelection();
          void refreshCounts();
        }
        dropLedger(e.id);
      },
    });
    waiting.set(e.id, w);
  }
  async function clearAll() {
    // Entries waiting on their Undo are part of "all": their timers stop and their toasts come
    // down here, so nothing offers to undo a row that is gone, and nothing deletes it twice.
    const waits = [...waiting.values()];
    waiting.clear();
    await Promise.all(waits.map((w) => w.cancel()));
    // A list still on its way belongs to the history that is going.
    settled = ++generation;
    await api.historyClear();
    hidden.clear();
    items = [];
    more = false;
    counts = { all: 0, dictate: 0, command: 0, ask: 0, failed: 0 };
    countsSeq++;
    // What the page still held of the cleared transcripts: their diffs and any retry message.
    for (const id of [...ledgers.keys()]) dropLedger(id);
    retryError = {};
    select(null);
    // The first-run state that shows next reads none of these, and a derived value nobody reads
    // keeps its last answer: the old rows, their diffs and the entry the inspector had. Reading
    // them once works them out again over the empty list, which lets the old ones go.
    void [days.length, info.size, current];
    toast("History cleared", "info");
  }
  function setRows(on: boolean) {
    rowChanges = on;
    try {
      localStorage.setItem(ROWS_KEY, on ? "changes" : "text");
    } catch {
      // Storage is off in this profile: the choice lasts until the window closes.
    }
  }

  const modeLabel: Record<string, string> = { dictate: "Dictation", command: "Edit", ask: "Answer" };
  const modeIcon: Record<string, IconName> = { command: "quill", ask: "spark" };
  const short = (model: string) => model.split("/").pop() ?? model;
  /** Only a dictation can be run again from its recording: an edit worked on a selection that is
   *  gone by now, and an answer has its own way back (ask again). */
  const canRetry = (e: Entry) => !!e.audioPath && e.mode !== "ask" && e.mode !== "command";
  const money = (c: number) => `$${c < 0.01 ? c.toFixed(4) : c.toFixed(3)}`;
  const fullTime = (iso: string) => `${new Date(iso).toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" })}, ${clockTime(new Date(iso))}`;

  /** The inspector's heading: the day and the time, short enough to share a line with the app. */
  const headTime = (iso: string) => `${dayLabel(iso, true)}, ${clockTime(new Date(iso))}`;

  // Day headings
  function dayKey(iso: string) {
    return new Date(iso).toDateString();
  }
  function dayLabel(iso: string, short = false) {
    const d = new Date(iso);
    const today = new Date();
    const y = new Date();
    y.setDate(today.getDate() - 1);
    if (d.toDateString() === today.toDateString()) return "Today";
    if (d.toDateString() === y.toDateString()) return "Yesterday";
    return d.toLocaleDateString(undefined, short ? { day: "numeric", month: "short" } : { weekday: "long", day: "numeric", month: "long" });
  }
  /** The list in day groups, each entry keeping its place in the whole list (for the stagger). */
  const days = $derived.by(() => {
    const out: { key: string; day: string; label: string; words: number; rows: { e: Entry; i: number }[] }[] = [];
    // The list comes newest entry first, which is newest time first unless the PC's clock was
    // set back between dictations. Then a day can come up twice with another day in between;
    // its second group takes a key of its own, because two groups with one key stop the list
    // from drawing at all.
    const groups = new Map<string, number>();
    visible.forEach((e, i) => {
      const day = dayKey(e.createdAt);
      const last = out[out.length - 1];
      if (last && last.day === day) {
        last.rows.push({ e, i });
        last.words += e.words;
      } else {
        const n = groups.get(day) ?? 0;
        groups.set(day, n + 1);
        out.push({ key: n ? `${day} #${n}` : day, day, label: dayLabel(e.createdAt), words: e.words, rows: [{ e, i }] });
      }
    });
    return out;
  });

  /** The three steps from letting go to text in the app, sized by how long each took. */
  function steps(e: Entry) {
    const heard = Math.max(0, e.sttMs);
    const polished = Math.max(0, e.llmMs);
    const total = Math.max(e.totalMs, heard + polished);
    const paste = Math.max(0, total - heard - polished);
    return { heard, polished, paste, total: total || 1 };
  }

  // ---------- the list's keyboard: up and down move through it, as in the rail ----------
  const rowEl = (id: number) => listEl?.querySelector<HTMLElement>(`[data-id="${id}"]`);
  function listKey(ev: KeyboardEvent, e: Entry) {
    const at = visible.findIndex((x) => x.id === e.id);
    const to =
      ev.key === "ArrowDown" ? at + 1 : ev.key === "ArrowUp" ? at - 1 : ev.key === "Home" ? 0 : ev.key === "End" ? visible.length - 1 : ev.key === "PageDown" ? at + 6 : ev.key === "PageUp" ? at - 6 : null;
    if (to !== null) {
      ev.preventDefault();
      const next = visible[Math.max(0, Math.min(visible.length - 1, to))];
      if (!next) return;
      select(next.id);
      tick().then(() => rowEl(next.id)?.focus());
    } else if (ev.key === "Enter" && e.status === "ok") {
      ev.preventDefault();
      void copy(e);
    } else if (ev.key === "Delete") {
      ev.preventDefault();
      remove(e);
    }
  }

  const chips = $derived.by(() => {
    const c = counts;
    const all: { kind: HistoryKind; label: string; n: number | null; icon?: IconName }[] = [
      { kind: "", label: "All", n: c?.all ?? null },
      { kind: "dictate", label: "Dictation", n: c?.dictate ?? null },
      { kind: "command", label: "Edits", n: c?.command ?? null },
      { kind: "ask", label: "Answers", n: c?.ask ?? null },
    ];
    // Failed appears only when something failed (or while it is the filter in use).
    if ((c?.failed ?? 0) > 0 || kind === "failed") all.push({ kind: "failed", label: "Failed", n: c?.failed ?? null, icon: "alert" });
    return all;
  });
  const shownCount = $derived(counts ? (kind === "" ? counts.all : kind === "failed" ? counts.failed : counts[kind]) : null);
  const kindWord: Record<HistoryKind, string> = { "": "entries", dictate: "dictations", command: "edits", ask: "answers", failed: "failed entries" };
  const kindOne: Record<HistoryKind, string> = { "": "entry", dictate: "dictation", command: "edit", ask: "answer", failed: "failed entry" };
  /** Nothing has ever been dictated (as against a search or a filter that finds nothing). */
  const firstRun = $derived(loaded && !visible.length && !query.trim() && kind === "" && (counts?.all ?? 0) === 0);
</script>

<!-- The top bar carries the list's count, where it is kept, and its one destructive action. -->
<PageActions count={shownCount != null && shownCount > 0 ? shownCount : null} countLabel="{shownCount ?? 0} {shownCount === 1 ? kindOne[kind] : kindWord[kind]}" note="Stored only on this PC">
  {#if (counts?.all ?? 0) > 0}
    <button class="btn sm quiet clear" onclick={() => (confirmClear = true)} title="Clear history" aria-label="Clear history" data-tip-desc="Remove all saved history entries and audio recordings from this PC."
      ><Icon name="trash" size={14} /><span class="clear-label">Clear history</span></button
    >
  {/if}
</PageActions>

<Confirm
  bind:open={confirmClear}
  title="Clear all history?"
  body="This permanently deletes all saved history entries and audio recordings on this PC."
  confirm="Clear history"
  onconfirm={clearAll}
/>

<div class="hist">
  <!-- What to show, how the rows read, and the search. Nothing to filter on a first run. -->
  {#if !firstRun}
  <div class="tools">
    <div class="chips" role="group" aria-label="Show">
      {#each chips as c (c.kind)}
        <button class="chip" class:on={kind === c.kind} class:bad={c.kind === "failed"} type="button" aria-pressed={kind === c.kind} onclick={() => setKind(c.kind)}>
          {#if c.icon}<Icon name={c.icon} size={12} />{/if}{c.label}{#if c.n != null}<span class="n num">{c.n}</span>{/if}
        </button>
      {/each}
    </div>
    <button
      class="btn sm quiet icon rows-toggle"
      class:on={rowChanges}
      type="button"
      aria-pressed={rowChanges}
      aria-label="Show cleanup changes in the list"
      title="Show changes in the list"
      data-tip-desc="Each row shows what cleanup removed and rewrote, marked in the text, instead of the final text alone."
      onclick={() => setRows(!rowChanges)}><Icon name="swap" size={14} /></button
    >
    <label class="search-field find">
      <Icon name="search" size={14} />
      <input class="input sm" type="search" placeholder="Search text or app" bind:value={query} bind:this={searchEl} oninput={search} aria-label="Search history" />
    </label>
  </div>
  {/if}

  <!-- The note is the way there: it opens Settings › Privacy instead of only naming it. -->
  {#if !store.settings?.historyEnabled}
    <p class="off">
      <button class="tag warn off-link" type="button" title="Open Privacy settings" onclick={() => emit("vellum://navigate", "privacy")}>
        <Icon name="alert" size={12} />History is turned off in Settings › Privacy<Icon name="arrowRight" size={12} />
      </button>
    </p>
  {/if}

  {#if firstRun}
    <!-- Nothing yet: the horizon the words will stand on, and how to put the first ones there. -->
    <div class="first">
      <div class="first-field"><DotField variant="horizon" seed={5} crest={0.34} /></div>
      <div class="empty-studio">
        <span class="well-ico lg" aria-hidden="true"><Icon name="history" size={18} /></span>
        <h2>No dictations yet</h2>
        <p>Hold your dictation shortcut in any app and speak. Past dictations appear here with cleanup changes and timing.</p>
      </div>
    </div>
  {:else if loaded && !visible.length}
    <div class="empty-studio">
      <span class="well-ico lg" aria-hidden="true"><Icon name="search" size={18} /></span>
      {#if query.trim()}
        <h2>No results for “{query.trim()}”</h2>
        <p>Try a different word or app name{kind ? ", or switch back to All" : ""}.</p>
      {:else}
        <h2>No {kindWord[kind]}</h2>
        <p>No entries of this kind yet.</p>
      {/if}
      <button class="btn sm reset-search" type="button" onclick={clearSearch}>{query.trim() ? "Clear search" : "Show all"}</button>
    </div>
  {:else if loaded}
    <div class="split">
      <!-- The list: one row a dictation, grouped by day. Up and down move through it. -->
      <div class="pane list-pane">
        <div class="list" bind:this={listEl}>
          {#each days as d (d.key)}
            <section class="day-group" aria-label={d.label}>
              <h2 class="day"><b>{d.label}</b><span class="num">{d.rows.length} {d.rows.length === 1 ? "entry" : "entries"}</span>{#if d.words}<span class="num">{d.words.toLocaleString()} {d.words === 1 ? "word" : "words"}</span>{/if}</h2>
              <ol class="rows-list">
                {#each d.rows as { e, i } (e.id)}
                  {@const l = info.get(e.id)!}
                  {@const on = selected === e.id}
                  <li class="e rise" class:on class:failed={e.status === "failed"} style:--i={i}>
                    <!-- The whole row is one button; what it says sits above it for the pointer to pass through. -->
                    <button
                      class="pick"
                      type="button"
                      data-id={e.id}
                      tabindex={on || (current === null && i === 0) ? 0 : -1}
                      aria-current={on ? "true" : undefined}
                      aria-labelledby="e-meta-{e.id} e-text-{e.id}"
                      onclick={() => select(e.id)}
                      onfocus={() => select(e.id)}
                      onkeydown={(ev) => listKey(ev, e)}
                    ></button>
                    <div class="e-meta" id="e-meta-{e.id}">
                      <span class="e-who">
                        {#if e.mode !== "dictate"}<span class="mode"><Icon name={modeIcon[e.mode] ?? "info"} size={12} />{modeLabel[e.mode] ?? e.mode}</span>{/if}
                        {#if e.app}<AppBadge app={e.app} process={e.process} />{/if}
                        <time datetime={e.createdAt} title={fullTime(e.createdAt)}>{relTime(e.createdAt)}</time>
                        {#if e.style && e.mode === "dictate" && e.status === "ok"}<span class="style">{e.style}</span>{/if}
                        {#if e.status === "failed"}<span class="fail-k"><Icon name="alert" size={12} />Not transcribed</span>{/if}
                      </span>
                      {#if e.status === "ok"}
                        <span class="e-end num">
                          {#if l.removed.length}<span class="tally-k t-cut" title="Removed"><Icon name="minus" size={11} /><b>{removedWords(l)}</b></span>{/if}
                          {#if l.changed.length}<span class="tally-k t-chg" title="Rewritten"><Icon name="swap" size={11} /><b>{l.changed.length}</b></span>{/if}
                          <span class="facts">{e.words} {e.words === 1 ? "word" : "words"}{#if e.totalMs}<span class="dur"><span class="sep" aria-hidden="true">·</span>{secs(e.totalMs)}</span>{/if}</span>
                        </span>
                      {/if}
                    </div>
                    <div class="e-text" id="e-text-{e.id}">
                      {#if e.status === "failed"}
                        <p class="err">{e.error || "Transcription failed."}</p>
                      {:else if rowChanges && l.shown}
                        <Manuscript raw={e.raw} text={e.text} view="edits" />
                      {:else}
                        <p class="preview">{e.text}</p>
                      {/if}
                    </div>
                    {#if e.status === "failed" && canRetry(e)}
                      <button class="btn xs primary row-act" disabled={busy.has(e.id)} onclick={() => retry(e)} title="Retry transcription" data-tip-desc="Re-run transcription using the saved audio recording.">
                        {#if busy.has(e.id)}<Loader />Transcribing…{:else}<Icon name="retry" size={13} />Retry{/if}
                      </button>
                    {/if}
                  </li>
                {/each}
              </ol>
            </section>
          {/each}
          {#if more}<button class="btn sm more" onclick={() => load(false)}>Load more</button>{/if}
        </div>
      </div>

      <!-- The inspector: the chosen dictation, what cleanup did to it, and where the time went. -->
      <section class="pane insp" aria-label="Details">
        {#if current}
          {@const e = current}
          {@const l = info.get(e.id)!}
          {@const s = steps(e)}
          {#key e.id}
            <header class="insp-head">
              <span class="who">
                {#if e.mode !== "dictate"}<span class="mode"><Icon name={modeIcon[e.mode] ?? "info"} size={13} />{modeLabel[e.mode] ?? e.mode}</span>{/if}
                {#if e.app}<AppBadge app={e.app} process={e.process} />{/if}
                <time class="num" datetime={e.createdAt} title={fullTime(e.createdAt)}>{headTime(e.createdAt)}</time>
              </span>
              <span class="head-end">
                {#if e.style && e.mode === "dictate"}<span class="tag">{e.style}</span>{/if}
                <button class="btn xs quiet icon del" title={e.status === "failed" ? "Dismiss" : "Delete entry"} data-tip-desc={e.status === "failed" ? "Dismiss this failed entry and remove any saved audio. You can undo this for 6 seconds." : "Delete this entry and any saved audio from this PC. You can undo this for 6 seconds."} aria-label={e.status === "failed" ? "Dismiss" : "Delete entry"} onclick={() => remove(e)}>
                  <Icon name="trash" size={14} />
                </button>
              </span>
            </header>

            <div class="insp-body" bind:this={inspBodyEl}>
              {#if e.status === "failed"}
                <p class="fail-line"><Icon name="alert" size={14} />Not transcribed</p>
                <p class="err big">{e.error || "Transcription failed."} {#if canRetry(e)}The recording is saved on this PC, so you can retry without speaking again.{/if}</p>
              {:else if e.mode === "dictate" && l.shown}
                <div class="insp-bar">
                  <Segmented
                    label="Transcript view"
                    bind:value={view}
                    options={[
                      { value: "edits", label: "Changes" },
                      { value: "clean", label: "Final text" },
                      { value: "heard", label: "Original" },
                    ]}
                  />
                  <span class="inout num" title="Words spoken compared to final written text">
                    <b>{wordsIn(e.raw)}</b><Icon name="arrowRight" size={11} /><b>{wordsIn(e.text)}</b><span class="inout-u">words</span>
                    {#if l.kept != null}<span class="kept" title="Percentage of spoken words kept unchanged">{l.kept}% kept</span>{/if}
                  </span>
                </div>
                <div class="sheet">
                  {#if view === "heard"}
                    <p class="ms heard selectable">{e.raw}</p>
                  {:else}
                    <Manuscript raw={e.raw} text={e.text} view={view === "edits" ? "edits" : "clean"} {focus} />
                  {/if}
                </div>

                {#if l.total > 0}
                  <section class="ledger-box" aria-label="Cleanup changes">
                    <button
                      class="ledger-toggle"
                      type="button"
                      aria-expanded={ledgerOpen}
                      onclick={() => (ledgerOpen = !ledgerOpen)}
                    >
                      <span class="lt-title num">{l.total} {l.total === 1 ? "edit" : "edits"}</span>
                      <span class="lt-counts num">
                        {#if l.removed.length}<span class="lt-c cut">{removedWords(l)} removed</span>{/if}
                        {#if l.changed.length}<span class="lt-c chg">{l.changed.length} rewritten</span>{/if}
                        {#if l.added.length}<span class="lt-c add">{l.added.length} added</span>{/if}
                        {#if l.breaks}<span class="lt-c">{l.breaks} {l.breaks === 1 ? "line break" : "line breaks"}</span>{/if}
                      </span>
                      <span class="lt-chev" class:open={ledgerOpen} aria-hidden="true"><Icon name="chevron" size={13} /></span>
                    </button>
                    {#if ledgerOpen}
                      <div class="ledger">
                        {#if l.changed.length}
                          <div class="lg">
                            <span class="lg-k chg">Rewritten</span>
                            <span class="lg-v">
                              {#each l.changed as c (c.i)}
                                <button class="mark chg" class:on={pinned === c.i} onpointerenter={() => point(c.i)} onpointerleave={() => point(null)} onfocus={() => point(c.i)} onblur={() => point(null)} onclick={() => pin(c.i)}><s>{c.from}</s><Icon name="arrowRight" size={10} /><span>{c.to}</span></button>
                              {/each}
                            </span>
                          </div>
                        {/if}
                        {#if l.removed.length}
                          <div class="lg">
                            <span class="lg-k cut">Removed</span>
                            <span class="lg-v">
                              {#each l.removed as r (r.i)}
                                <button class="mark cut" class:on={pinned === r.i} onpointerenter={() => point(r.i)} onpointerleave={() => point(null)} onfocus={() => point(r.i)} onblur={() => point(null)} onclick={() => pin(r.i)}>{r.words}</button>
                              {/each}
                            </span>
                          </div>
                        {/if}
                        {#if l.added.length || l.breaks}
                          <div class="lg">
                            <span class="lg-k add">Added</span>
                            <span class="lg-v">
                              {#each l.added as a (a.i)}
                                <button class="mark add" class:on={pinned === a.i} onpointerenter={() => point(a.i)} onpointerleave={() => point(null)} onfocus={() => point(a.i)} onblur={() => point(null)} onclick={() => pin(a.i)}>{a.text}</button>
                              {/each}
                              {#if l.breaks}<span class="mark static"><Icon name="returnKey" size={11} />{l.breaks} {l.breaks === 1 ? "new line" : "new lines"}</span>{/if}
                            </span>
                          </div>
                        {/if}
                      </div>
                    {/if}
                  </section>
                {/if}
              {:else if e.mode === "dictate"}
                <div class="sheet"><p class="ms selectable">{e.text}</p></div>
                <p class="note">{e.raw && e.raw !== e.text ? "This entry is too long for a word-by-word comparison." : "No changes were made during cleanup."}</p>
              {:else}
                <div class="sheet qa">
                  <p class="qa-k">{e.mode === "ask" ? "You asked" : "You said"}</p>
                  <p class="ms heard selectable">{e.raw}</p>
                  <p class="qa-k">{e.mode === "ask" ? "Answer" : "Result"}</p>
                  <p class="ms selectable">{e.text}</p>
                </div>
              {/if}

              {#if e.status === "ok"}
                <!-- What you said: the transcript's words, not the entry's (for an answer or an
                     edit those are the result's, which isn't what was spoken). -->
                {@const said = e.raw ? wordsIn(e.raw) : e.words}
                <!-- Where the time went, as one rail of dots in three steps of pearl: heard dim,
                     cleanup brighter, the paste white. Each stretch is as long as its share. -->
                <div class="pipe" aria-label="Timing">
                  <div class="rail" aria-hidden="true">
                    <i class="b-heard" style:flex-grow={s.heard || 1}></i>
                    {#if s.polished}<i class="b-pol" style:flex-grow={s.polished}></i>{/if}
                    {#if s.paste}<i class="b-paste" style:flex-grow={s.paste}></i>{/if}
                  </div>
                  <dl class="stages num">
                    <div class="st-heard"><dt>Transcribed</dt><dd>{secs(e.sttMs)}{#if e.sttModel}<small>{short(e.sttModel)}</small>{/if}</dd></div>
                    <div class="st-pol">
                      {#if e.mode === "dictate"}
                        <dt>Cleanup</dt>
                        <dd>
                          {e.llmMs ? secs(e.llmMs) : l.total ? "On this PC" : "Skipped"}
                          <small>{e.llmMs ? (e.style ? `${e.style} style` : "AI cleanup") : l.total ? "Dictionary and spacing rules" : "No changes needed"}</small>
                        </dd>
                      {:else}
                        <dt>{modeLabel[e.mode] ?? e.mode}</dt>
                        <dd>{e.llmMs ? secs(e.llmMs) : "—"}</dd>
                      {/if}
                    </div>
                    {#if e.totalMs}<div class="st-paste"><dt>Total</dt><dd>{secs(e.totalMs)}<small>after release</small></dd></div>{/if}
                    <div><dt>Spoken</dt><dd>{e.durationMs ? secs(e.durationMs) : "—"}<small>{said} {said === 1 ? "word" : "words"} {e.mode === "ask" ? "asked" : "said"}{#if e.cost > 0}{" · "}{money(e.cost)}{/if}</small></dd></div>
                  </dl>
                </div>
              {/if}
              {#if retryError[e.id]}<p class="err">{retryError[e.id]}</p>{/if}
            </div>

            <footer class="insp-foot">
              <span class="foot-hint">{#if e.status === "ok"}<kbd class="key">Enter</kbd>copies{/if}<kbd class="key">Del</kbd>{e.status === "failed" ? "dismisses" : "deletes"}</span>
              {#if teachPhrase && onteach && e.status === "ok"}
                <button
                  class="btn sm teach-btn"
                  type="button"
                  onmousedown={(ev) => ev.preventDefault()}
                  onclick={() => {
                    const phrase = teachPhrase;
                    teachPhrase = "";
                    onteach(phrase);
                  }}
                  title={`Teach Dictionary how to spell “${teachPhrase}”`}
                  data-tip-desc="Open Dictionary with this selection prefilled as “how it's often heard”."
                >
                  <Icon name="book" size={14} />Teach spelling
                </button>
              {/if}
              {#if canRetry(e)}
                <button class="btn sm" class:primary={e.status === "failed"} disabled={busy.has(e.id)} onclick={() => retry(e)} title="Retry transcription" data-tip-desc="Re-run transcription using the saved audio recording.">
                  {#if busy.has(e.id)}<Loader />Transcribing…{:else}<Icon name="retry" size={14} />Retry{/if}
                </button>
              {/if}
              {#if e.mode === "ask" && e.status === "ok"}
                <button class="btn sm" disabled={noted.has(e.id)} onclick={() => keep(e)} title="Save as note" data-tip-desc="Keep this answer in Notes, with your question as its title.">
                  <Icon name={noted.has(e.id) ? "check" : "note"} size={14} />{noted.has(e.id) ? "Saved to Notes" : "Save as note"}
                </button>
              {/if}
              {#if e.status === "ok"}
                <button class="btn sm primary" class:done={copied === e.id} onclick={() => copy(e)} data-tip-desc={e.mode === "ask" ? "Copy this answer to the clipboard." : "Copy the final text to the clipboard."}>
                  <Icon name={copied === e.id ? "check" : "copy"} size={14} />{copied === e.id ? "Copied" : "Copy text"}
                </button>
              {/if}
            </footer>
          {/key}
        {/if}
      </section>
    </div>
  {/if}
</div>

<style>
  /* History fills the stage under the top bar: a strip of tools, then the list beside the
     inspector. Each pane scrolls on its own; the page itself never does. A working page: no
     halftone here once there is something to read. */
  .hist {
    display: flex;
    flex-direction: column;
    height: calc(100vh - 44px);
    min-height: 460px;
    padding: 12px 24px 20px;
    container: hist / inline-size;
  }

  /* ---------- the tools ---------- */
  .tools {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 30px;
  }
  .chips {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  /* Filter chips: soft rectangles. The one in use is pearl, like a primary control: it is your
     choice of what to show, not something live. */
  .chip {
    appearance: none;
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 9px;
    border: 1px solid var(--border-control);
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text-2);
    font: 500 12.5px / 1 var(--face-ui);
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .chip:hover {
    border-color: var(--border-strong);
    color: var(--text);
  }
  .chip .n {
    color: var(--text-3);
    font-size: 11px;
  }
  .chip.bad :global(.icon) {
    color: var(--danger);
  }
  .chip.on {
    border-color: transparent;
    background: var(--primary-bg);
    color: var(--text-inv);
    font-weight: 600;
  }
  .chip.on .n {
    color: rgb(9 9 11 / 0.62);
  }
  .chip.on.bad :global(.icon) {
    color: var(--danger-solid);
  }
  /* The rows toggle: lit while the list shows changes. */
  .rows-toggle {
    margin-left: auto;
  }
  .rows-toggle.on {
    background: rgb(255 255 255 / 0.09);
    color: var(--text);
    box-shadow: inset 0 0 0 1px var(--border-control);
  }
  .find {
    flex: 0 1 250px;
    min-width: 140px;
  }
  .clear:hover {
    color: var(--danger);
    background: var(--danger-wash);
  }
  @media (max-width: 1099px) {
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
    flex: none;
    margin: 10px 0 0;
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

  /* ---------- nothing yet: the horizon, and how to begin ---------- */
  .first {
    position: relative;
    flex: 1;
    min-height: 0;
    display: grid;
    place-items: center;
    margin: 0 -24px -20px;
    overflow: hidden;
  }
  .first-field {
    position: absolute;
    inset: 44% 0 0;
    opacity: 0.55;
    -webkit-mask-image: linear-gradient(to bottom, transparent, #000 46%);
    mask-image: linear-gradient(to bottom, transparent, #000 46%);
  }
  .first .empty-studio {
    margin-bottom: 12vh;
  }

  /* ---------- the split ---------- */
  .split {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(0, 1.12fr) minmax(0, 1fr);
    gap: 14px;
    margin-top: 12px;
  }
  .pane {
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--pane);
    border: 1px solid var(--border);
    border-top-color: var(--border-lit);
    border-radius: var(--r-lg);
  }

  /* ---------- the list ---------- */
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    scroll-padding: 34px 0 8px;
  }
  .rows-list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  /* A day: a quiet heading with its count and words, pinned while its rows pass under it. */
  .day {
    position: sticky;
    top: 0;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    margin: 0;
    padding: 0 14px;
    border-bottom: 1px solid var(--border-subtle);
    background: #141418;
    color: var(--text-3);
    font: 500 var(--t-xs) / 1 var(--face-ui);
  }
  .day b {
    color: var(--text-2);
    font-weight: 560;
  }
  .day span::before {
    content: "·" / "";
    margin-right: 8px;
    color: var(--text-4);
  }
  .e {
    position: relative;
    padding: 12px 15px 13px;
    border-bottom: 1px solid var(--border-subtle);
    transition: background var(--dur-fast) var(--ease-std);
  }
  .day-group:last-child .e:last-child {
    border-bottom: 0;
  }
  .e:hover {
    background: rgb(255 255 255 / 0.022);
  }
  /* The chosen row: lit like the rail's chosen row, with the same pearl sliver at its edge. */
  .e.on {
    background: var(--rail-row-selected);
  }
  /* Inset from the pane's rounded edge, and drawn in as the row is chosen: it grows from its middle
     as it fades in (160ms), the way the rail's sliver lands. Calm shows it at once. */
  .e.on::before {
    content: "";
    position: absolute;
    left: 4px;
    top: 11px;
    width: 2px;
    height: 14px;
    border-radius: var(--r-soft-sm);
    background: var(--primary-bg);
    animation: sliver-in 160ms var(--ease-out) backwards;
  }
  @keyframes sliver-in {
    from {
      opacity: 0;
      transform: scaleY(0.3);
    }
  }
  .e.failed {
    background: linear-gradient(90deg, rgb(var(--danger-rgb) / 0.07), transparent 70%);
  }
  .e.failed.on {
    background: linear-gradient(90deg, rgb(var(--danger-rgb) / 0.1), rgb(255 255 255 / 0.05) 70%);
  }
  .pick {
    appearance: none;
    position: absolute;
    inset: 0;
    width: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    cursor: pointer;
  }
  .pick:focus-visible {
    outline-offset: -2px;
    border-radius: var(--r-sm);
  }
  /* What the row says sits over its button and lets the pointer through. */
  .e-meta,
  .e-text {
    position: relative;
    pointer-events: none;
  }
  .e-meta {
    display: flex;
    align-items: center;
    min-width: 0;
    min-height: 18px;
    color: var(--text-3);
    font: 500 var(--t-xs) / 1 var(--face-ui);
  }
  /* Who and when stay on one line: a long style name gives way first, then the row clips. */
  .e-who {
    display: flex;
    align-items: center;
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
  }
  .e-who > :global(*) {
    flex: none;
  }
  .e-who > .style {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    line-height: 1.3;
  }
  .e-who > :global(*:not(:first-child))::before {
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
  .e-end {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 9px;
    padding-left: 10px;
    white-space: nowrap;
  }
  .e-end .tally-k {
    opacity: 0.62;
    transition: opacity var(--dur-fast) var(--ease-std);
  }
  .e:hover .e-end .tally-k,
  .e.on .e-end .tally-k {
    opacity: 1;
  }
  .facts {
    color: var(--text-3);
  }
  .sep {
    margin: 0 5px;
    color: var(--text-4);
  }
  .e-text {
    margin-top: 5px;
  }
  .preview {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    margin: 0;
    font: 400 14.5px / 1.5 var(--face-book);
    font-optical-sizing: auto;
    color: #e6e6ea;
    text-wrap: pretty;
  }
  .e.on .preview {
    color: var(--text);
  }
  /* Rows that show changes: the redline, held to three lines. */
  .e-text :global(.ms) {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    overflow: hidden;
    font-size: 14.5px;
    line-height: 1.75;
    white-space: normal;
  }
  .err {
    margin: 0;
    color: var(--text-2);
    font-size: var(--t-sm);
  }
  .e.failed .e-text {
    padding-right: 96px;
  }
  .row-act {
    position: absolute;
    right: 12px;
    top: 9px;
  }
  .more {
    margin: 12px 14px 14px;
  }

  /* ---------- the inspector ---------- */
  .insp-head {
    flex: none;
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 40px;
    padding: 5px 8px 5px 14px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .who {
    display: flex;
    align-items: center;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    color: var(--text-3);
    font: 500 var(--t-xs) / 1.3 var(--face-ui);
  }
  .who > :global(*) {
    flex: none;
  }
  /* In a narrow inspector the app's name gives way, so the time is never cut. */
  .who > :global(.badge) {
    flex: 0 1 auto;
  }
  .who > :global(*:not(:first-child))::before {
    content: "·" / "";
    margin: 0 7px;
    color: var(--text-4);
  }
  .head-end {
    margin-left: auto;
    flex: none;
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .del:hover {
    color: var(--danger);
    background: var(--danger-wash);
  }
  .insp-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 16px 18px 18px;
    animation: insp-in 160ms var(--ease-out) backwards;
  }
  @keyframes insp-in {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }
  .insp-bar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px var(--s-3);
  }
  .inout {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text-3);
    font: 500 var(--t-xs) / 1 var(--face-ui);
  }
  .inout b {
    color: var(--text);
    font-weight: 600;
  }
  .inout-u {
    margin-left: 1px;
  }
  .inout :global(.icon) {
    color: var(--text-4);
  }
  .kept {
    margin-left: 4px;
    padding-left: 8px;
    border-left: 1px solid var(--border-subtle);
    color: var(--text-3);
  }
  .sheet {
    margin-top: 14px;
    padding: 18px 20px;
    border-radius: var(--r-md);
    background: rgb(255 255 255 / 0.02);
    border: 1px solid var(--border-subtle);
  }
  .sheet :global(.ms) {
    font-size: 16px;
    line-height: 1.78;
    max-width: 66ch;
  }
  .heard {
    color: var(--text-2);
    font-style: italic;
    margin: 0;
  }
  .qa {
    margin-top: 0;
  }
  .qa .ms {
    margin: 0 0 12px;
  }
  .qa .ms:last-child {
    margin-bottom: 0;
  }
  .qa-k {
    margin: 0 0 4px;
    font: 550 var(--t-xs) / 1 var(--face-ui);
    color: var(--text-3);
  }
  .note {
    margin: 10px 0 0;
    font-size: var(--t-xs);
    color: var(--text-3);
  }
  .fail-line {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 0 6px;
    color: var(--danger);
    font: 600 var(--t-sm) / 1.3 var(--face-ui);
  }
  .err.big {
    max-width: 52ch;
    line-height: 1.55;
  }

  /* collapsible edit breakdown: serene at rest, razor-clean on demand */
  .ledger-box {
    margin-top: 12px;
    border-radius: var(--r-md);
    border: 1px solid var(--border-subtle);
    background: rgb(255 255 255 / 0.014);
    overflow: hidden;
  }
  .ledger-toggle {
    appearance: none;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    height: 36px;
    padding: 0 12px;
    border: 0;
    background: transparent;
    color: var(--text-2);
    font: 500 var(--t-xs) / 1 var(--face-ui);
    text-align: left;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .ledger-toggle:hover {
    background: rgb(255 255 255 / 0.03);
    color: var(--text);
  }
  .lt-title {
    color: var(--text);
    font-weight: 560;
  }
  .lt-counts {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: var(--text-3);
  }
  .lt-c::before {
    content: "·" / "";
    margin-right: 8px;
    color: var(--text-4);
  }
  .lt-c:first-child::before {
    content: none;
  }
  .lt-c.cut {
    color: rgb(var(--danger-rgb) / 0.82);
  }
  .lt-c.chg {
    color: rgb(var(--live-2-rgb) / 0.9);
  }
  .lt-chev {
    margin-left: auto;
    display: inline-grid;
    place-items: center;
    color: var(--text-3);
    transition: transform var(--dur-std) var(--ease-snap);
  }
  .lt-chev.open {
    transform: rotate(90deg);
  }
  .ledger {
    display: grid;
    gap: 10px;
    padding: 10px 12px 12px;
    border-top: 1px solid var(--border-subtle);
  }
  .ledger .lg {
    display: grid;
    grid-template-columns: 74px 1fr;
    gap: 10px;
    align-items: start;
  }
  .lg-k {
    display: inline-flex;
    align-items: center;
    height: 24px;
    font: 500 11.5px / 1 var(--face-ui);
    color: var(--text-3);
  }
  .lg-v {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  /* Neutral hairline tags: calm at rest, spotlighting the exact edit on hover or pin. */
  .mark {
    appearance: none;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-height: 24px;
    padding: 2px 8px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--r-sm);
    background: rgb(255 255 255 / 0.025);
    color: var(--text-2);
    font: 400 13px / 1.25 var(--face-book);
    text-align: left;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .mark:focus-visible {
    outline-offset: 2px;
  }
  .mark.cut {
    color: var(--text-3);
    text-decoration: line-through;
    text-decoration-color: rgb(var(--danger-rgb) / 0.62);
  }
  .mark.cut:hover,
  .mark.cut.on {
    color: var(--text);
    background: rgb(var(--danger-rgb) / 0.12);
    border-color: rgb(var(--danger-rgb) / 0.45);
  }
  .mark.chg,
  .mark.add {
    color: var(--text);
  }
  .mark.chg:hover,
  .mark.chg.on,
  .mark.add:hover,
  .mark.add.on {
    background: rgb(var(--live-rgb) / 0.16);
    border-color: rgb(var(--live-rgb) / 0.5);
  }
  .mark.chg s {
    color: var(--text-3);
    text-decoration-color: rgb(var(--danger-rgb) / 0.55);
  }
  .mark.chg :global(.icon) {
    color: var(--live-2);
  }
  .mark.static {
    cursor: default;
    font: 500 var(--t-xs) / 1 var(--face-ui);
    color: var(--text-3);
  }

  /* timing: crisp 3px segmented monochrome hairline over aligned 4-column figures */
  .pipe {
    margin-top: 18px;
    padding-top: 14px;
    border-top: 1px solid var(--border-subtle);
  }
  .rail {
    display: flex;
    gap: 3px;
    height: 3px;
    margin-bottom: 14px;
  }
  .rail i {
    --seg: rgb(255 255 255 / 0.28);
    flex-basis: 0;
    min-width: 6px;
    border-radius: 2px;
    background: var(--seg);
    transform-origin: left;
    animation: grow 360ms var(--ease-out) backwards;
  }
  .rail .b-pol {
    --seg: rgb(255 255 255 / 0.56);
    animation-delay: 50ms;
  }
  .rail .b-paste {
    --seg: var(--text);
    animation-delay: 100ms;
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
  /* soft-square legend markers matching the rail segments (the Shape Rule) */
  .st-heard dt::before,
  .st-pol dt::before,
  .st-paste dt::before {
    content: "";
    width: 5px;
    height: 5px;
    border-radius: 1.5px;
    flex: none;
  }
  .st-heard dt::before {
    background: rgb(255 255 255 / 0.28);
  }
  .st-pol dt::before {
    background: rgb(255 255 255 / 0.56);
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
    /* A long model name wraps to a second line rather than losing its end. */
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  .insp-foot {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 44px;
    padding: 6px 10px 6px 14px;
    border-top: 1px solid var(--border-subtle);
    background: rgb(0 0 0 / 0.22);
  }
  .foot-hint {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-right: auto;
    color: var(--text-3);
    font: 450 var(--t-xs) / 1 var(--face-ui);
    white-space: nowrap;
  }
  .foot-hint .key {
    height: 18px;
    min-width: 18px;
    padding: 0 5px 1px;
    font-size: 10px;
    border-radius: 4px;
  }
  .foot-hint .key:not(:first-child) {
    margin-left: 6px;
  }
  .insp-foot .btn.done {
    color: var(--text-inv);
  }
  .sheet :global(.ms) {
    user-select: text;
    cursor: text;
  }
  .teach-btn {
    animation: teach-in 120ms var(--ease-out);
  }
  @keyframes teach-in {
    from {
      opacity: 0;
    }
  }
  :global(:root.calm) .teach-btn {
    animation: none;
  }

  /* At the default window and below, a row's time steps out (the inspector's Total has it), so
     the style name keeps its room ("Code & terminals", not "Cod…"). */
  @container hist (max-width: 960px) {
    .e-end .dur {
      display: none;
    }
    .e-who > :global(*:not(:first-child))::before {
      margin: 0 6px;
    }
  }
  /* Around the default window the list takes a little more of the split (the inspector wraps; a
     meta line can't). Narrower, the inspector keeps its share so its own head still fits. */
  @container hist (min-width: 761px) and (max-width: 960px) {
    .split {
      grid-template-columns: minmax(0, 1.26fr) minmax(0, 1fr);
    }
  }
  /* ---------- a narrow window: tighter gutters, and the timing in two columns ---------- */
  @container hist (max-width: 860px) {
    .split {
      gap: 10px;
    }
    .stages {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .foot-hint {
      display: none;
    }
    .insp-foot {
      justify-content: flex-end;
    }
    .sheet :global(.ms) {
      font-size: 15px;
    }
    .find {
      flex-basis: 170px;
    }
  }
  @container hist (max-width: 760px) {
    .e-end .facts {
      display: none;
    }
    .kept {
      margin-left: 0;
      flex-basis: 100%;
    }
  }
  @media (max-width: 960px) {
    .hist {
      padding: 12px 16px 16px;
    }
    .first {
      margin: 0 -16px -16px;
    }
  }
  @media (forced-colors: active) {
    .pane {
      border-color: CanvasText;
    }
    .chip {
      border-color: ButtonText;
    }
    .chip.on,
    .e.on {
      background: Highlight;
      color: HighlightText;
      forced-color-adjust: none;
    }
    .e.on .preview,
    .e.on .e-meta,
    .e.on .e-meta :global(*),
    .e.on .e-meta :global(*)::before,
    .e.on .e-text :global(*),
    .chip.on .n {
      color: HighlightText;
    }
    .e.on::before {
      background: HighlightText;
    }
    .rows-toggle.on {
      outline: 1px solid Highlight;
    }
    .rail i {
      --seg: CanvasText;
      forced-color-adjust: none;
    }
  }
</style>
