<script lang="ts">
  /** The command palette (Ctrl+K, main window only): one field that reaches every page and
   *  setting, finds a dictation, an answer or a note, and runs a few actions. Everything it
   *  searches is on this PC: the pages and settings are a list in memory, dictations and notes
   *  come from the local history and notes stores. Nothing runs while it is closed.
   *
   *  A native <dialog>, so focus is trapped, Esc closes it and focus returns to where it was.
   *  The field is a combobox over one listbox: the arrows move, Enter opens, and Ctrl+C copies a
   *  dictation's text without leaving the list. */
  import { tick, untrack } from "svelte";
  import { api, type Entry, type NoteHit } from "../lib/api";
  import { store, relTime } from "../lib/store.svelte";
  import { ACTIONS, ACTION_LABEL } from "../lib/capture.svelte";
  import { SECTIONS, SETTINGS, match, cut } from "../lib/settings-index";
  import { updates } from "../lib/update.svelte";
  import { isCalm } from "../lib/motion";
  import { toast } from "../lib/toast.svelte";
  import { isWaiting } from "../lib/undo";
  import type { IconName } from "../lib/icons";
  import Icon from "./Icon.svelte";
  import Keys from "./Keys.svelte";

  let {
    open = $bindable(false),
    paused,
    onnavigate,
    onentry,
    onsetting,
    onpause,
  }: {
    open?: boolean;
    paused: boolean;
    onnavigate: (target: string) => void;
    /** Open a dictation in History, with the search that found it. */
    onentry: (id: number, query: string) => void;
    /** Open a setting's section and point at its row. */
    onsetting: (section: string, label: string) => void;
    onpause: () => void;
  } = $props();

  type Item = {
    id: string;
    icon: IconName;
    /** "Settings" in "Settings › Microphone". */
    path?: string;
    title: string;
    /** A dictation's, answer's or note's own words, set in the book face. */
    quote?: string;
    /** The quiet fact at the row's end ("Slack · 2 h ago"). */
    end?: string;
    keys?: string[];
    /** What Ctrl+C copies while this row is the current one. */
    copy?: string;
    /** Other words that find it. */
    words?: string;
    /** Found by a search of history or notes, so it belongs to the text that search was for. */
    found?: boolean;
    run: () => void | Promise<void>;
  };
  type Group = { name: string; items: Item[] };

  const PAGES: { id: string; label: string; icon: IconName; words: string }[] = [
    { id: "home", label: "Home", icon: "home", words: "activity stats words test dictation" },
    { id: "history", label: "History", icon: "history", words: "past dictations answers edits" },
    { id: "notes", label: "Notes", icon: "note", words: "research reports" },
    { id: "styles", label: "Styles", icon: "quill", words: "cleanup tone fillers per app" },
    { id: "dictionary", label: "Dictionary", icon: "book", words: "spellings snippets words" },
    { id: "assistant", label: "Assistant", icon: "spark", words: "voice memory reminders ask" },
    { id: "connectors", label: "Connectors", icon: "plug", words: "services mcp notion github" },
    { id: "shortcuts", label: "Shortcuts", icon: "keyboard", words: "hotkeys keys keyboard" },
    { id: "settings", label: "Settings", icon: "gear", words: "preferences options" },
  ];

  let dlg: HTMLDialogElement;
  let field = $state<HTMLInputElement>();
  let listEl = $state<HTMLElement>();
  let closing = $state(false);
  /** The palette's contents exist only while it is up. Closed, the dialog is one empty element,
   *  so every page does not carry its rows, icons and keycaps around (143 elements). */
  let live = $state(false);
  let query = $state("");
  let active = $state(0);
  let entries = $state.raw<Entry[]>([]);
  let notes = $state.raw<NoteHit[]>([]);
  /** The search `entries` and `notes` answer ("" for none). */
  let foundFor = $state("");
  /** Each search is a generation; an answer for an older one is dropped. */
  let generation = 0;
  let timer: number | undefined;

  const s = $derived(store.settings!);
  const q = $derived(query.trim());

  const sectionLabel = (id: string) => (id === "calendar" ? "Connectors" : "Settings");
  const sectionName = (id: string) => SECTIONS.find((x) => x.id === id)?.label ?? "Calendar";

  /** The lists that never leave memory: pages, settings, shortcuts and actions. */
  const fixed = $derived.by(() => {
    const pages: Item[] = PAGES.map((p) => ({ id: `page-${p.id}`, icon: p.icon, title: p.label, words: p.words, run: () => onnavigate(p.id) }));
    const settings: Item[] = [
      ...SECTIONS.map<Item>((x) => ({ id: `sec-${x.id}`, icon: x.icon, path: "Settings", title: x.label, words: x.lede, run: () => onnavigate(x.id) })),
      // Numbered, not named: a label has spaces, and an id with a space in it cannot be the
      // target of aria-activedescendant, so a screen reader would not say the row.
      ...SETTINGS.map<Item>((x, i) => ({
        id: `set-${i}`,
        icon: SECTIONS.find((y) => y.id === x.section)?.icon ?? "calendar",
        path: x.section === "calendar" ? "Connectors" : `${sectionLabel(x.section)} › ${sectionName(x.section)}`,
        title: x.label,
        words: x.words,
        run: () => (x.section === "calendar" ? onnavigate("calendar") : onsetting(x.section, x.label)),
      })),
      ...ACTIONS.map<Item>((a) => ({ id: `key-${a}`, icon: "keyboard", path: "Shortcuts", title: ACTION_LABEL[a], keys: s[a].keys, words: "shortcut hotkey keys", run: () => onnavigate("shortcuts") })),
    ];
    const actions: Item[] = [
      { id: "act-pause", icon: paused ? "play" : "pause", title: paused ? "Resume shortcuts" : "Pause shortcuts", words: "stop disable enable hotkeys", run: onpause },
      { id: "act-copy-last", icon: "copy", title: "Copy last dictation", words: "clipboard recent", run: copyLast },
      { id: "act-tour", icon: "play", title: "Replay welcome tour", words: "onboarding walkthrough", run: () => onnavigate("tour") },
      { id: "act-update", icon: "update", title: "Check for updates", words: "version new release", run: () => (void updates.check(), onnavigate("about")) },
      { id: "act-data", icon: "external", title: "Open data folder", words: "files logs history", run: () => void api.openDataDir() },
    ];
    return { pages, settings, actions };
  });

  const rank = (items: Item[], cap: number) =>
    items
      .map((it) => ({ it, n: Math.max(match(it.title, q) * 2, match(`${it.path ?? ""} ${it.title} ${it.words ?? ""}`, q)) }))
      .filter((x) => x.n > 0)
      .sort((a, b) => b.n - a.n)
      .slice(0, cap)
      .map((x) => x.it);

  const day = (iso: string) => relTime(iso);
  /** Lower case the way the history search compares (SQLite's LIKE folds A to Z only). */
  const fold = (t: string) => t.replace(/[A-Z]/g, (c) => c.toLowerCase());
  const wordsOf = (t: string) => t.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  /** Whether a dictation found for an earlier search is also a match for `text`, by the history
   *  search's own rule: the text, what was heard or the app holds it. */
  const entryHolds = (e: Entry, text: string) => [e.text, e.raw, e.app].some((part) => fold(part).includes(fold(text)));
  /** The same for a note, by the notes search's rule (every word starts a word of the note),
   *  read from what the row shows. A guess at the store's answer, good enough to decide what
   *  stays on screen: the row shows the note with its markdown marks taken out, so "ice**cream**"
   *  reads as one word here and as two to the store. */
  function noteHolds(n: NoteHit, text: string) {
    const has = wordsOf(`${n.title} ${n.snippet}`);
    const want = wordsOf(text);
    return want.length > 0 && want.every((w) => has.some((h) => h.startsWith(w)));
  }
  /** The dictations and notes to show for what is typed now. An answer belongs to the search it
   *  was asked with; while the next one is out, a row stays if it looks like a match for the new
   *  text too, so the list does not flash on every key. Such a row is shown, not acted on
   *  (`act`). Rows deleted on screen and still waiting on their Undo are left out. */
  const shown = $derived.by(() => {
    const fresh = foundFor === q;
    return {
      entries: entries.filter((e) => (fresh || entryHolds(e, q)) && !isWaiting("history", e.id)),
      notes: notes.filter((n) => (fresh || noteHolds(n, q)) && !isWaiting("note", n.id)),
    };
  });
  const groups = $derived.by<Group[]>(() => {
    if (!q) {
      return [
        { name: "Go to", items: fixed.pages },
        { name: "Actions", items: fixed.actions },
      ];
    }
    const found: Item[] = shown.entries.map((e) => ({
      id: `entry-${e.id}`,
      icon: e.mode === "ask" ? "spark" : e.mode === "command" ? "pencil" : "window",
      title: e.text,
      quote: e.text,
      end: [e.mode === "ask" ? "Answer" : e.app, day(e.createdAt)].filter(Boolean).join(" · "),
      copy: e.text,
      found: true,
      run: () => onentry(e.id, q),
    }));
    const noted: Item[] = shown.notes.map((n) => ({
      id: `note-${n.id}`,
      icon: "note",
      title: n.title || "Untitled note",
      end: day(n.updated),
      found: true,
      run: () => onnavigate(`notes:${n.id}`),
    }));
    return [
      { name: "Pages", items: rank(fixed.pages, 4) },
      { name: "Settings", items: rank(fixed.settings, 6) },
      { name: "Dictations and answers", items: found },
      { name: "Notes", items: noted },
      { name: "Actions", items: rank(fixed.actions, 4) },
    ].filter((g) => g.items.length);
  });
  const flat = $derived(groups.flatMap((g) => g.items));
  const current = $derived(flat[Math.min(active, flat.length - 1)]);
  /** Still waiting for history and notes to answer the search being shown. */
  let searching = $state(false);

  async function copyLast() {
    // Dictations only, asked for as such: twelve entries of every kind could all be answers and
    // edits, and the last dictation would be missed.
    const last = (await api.historyList("", 12, 0, "dictate")).find((e) => e.status === "ok" && e.text && !isWaiting("history", e.id));
    if (!last) return void toast("No dictations yet", "info");
    await api.copyText(last.text);
    toast("Copied to clipboard");
  }

  /** Enter, a click or Ctrl+C on a row left from the search before, kept until the search for
   *  what is typed now has answered. Typing again, or closing, lets it go. */
  let held: { gen: number; id: string; copy: boolean } | null = null;
  /** Open a row, or copy its text. Only the store's own search says what the typed text finds,
   *  so a found row is acted on only as part of the answer for that text. On a row left from
   *  the search before, the keypress waits for the answer and goes ahead if the row is in it. */
  function act(it: Item | undefined, copy = false) {
    if (!it || (copy && !it.copy)) return;
    if (it.found && foundFor !== q) {
      held = { gen: generation, id: it.id, copy };
      return;
    }
    held = null;
    if (copy) void api.copyText(it.copy!).then(() => toast("Copied to clipboard"));
    else void run(it);
  }

  /** History and notes are searched on this PC, a moment after the last keystroke. */
  function search() {
    clearTimeout(timer);
    active = 0;
    held = null;
    const gen = ++generation;
    const text = query.trim();
    if (text.length < 2) {
      entries = [];
      notes = [];
      foundFor = "";
      searching = false;
      return;
    }
    searching = true;
    timer = window.setTimeout(async () => {
      const [e, n] = await Promise.all([
        store.settings?.historyEnabled === false ? Promise.resolve([] as Entry[]) : api.historyList(text, 5, 0).catch(() => [] as Entry[]),
        api.notesList(text).catch(() => [] as NoteHit[]),
      ]);
      if (gen !== generation) return;
      entries = e.filter((x) => x.status === "ok" && x.text);
      notes = n.slice(0, 4);
      foundFor = text;
      searching = false;
      // A keypress that waited for this answer goes ahead, if its row is part of it.
      const h = held;
      held = null;
      if (h?.gen === gen) act(flat.find((x) => x.id === h.id), h.copy);
    }, 140);
  }

  $effect(() => {
    if (open && dlg && !dlg.open) {
      closing = false;
      query = "";
      active = 0;
      entries = [];
      notes = [];
      foundFor = "";
      searching = false;
      generation++;
      live = true;
      dlg.showModal();
      tick().then(() => field?.focus());
    } else if (!open && dlg?.open) {
      shut();
    }
  });

  /** Closed for good: the dialog shuts and its contents are taken out. However it closes (Esc,
   *  a click outside, or a row being run), a search still waiting on its keystroke pause never
   *  runs, and one already out is dropped when it answers. */
  function end() {
    clearTimeout(timer);
    generation++;
    held = null;
    dlg?.close();
    closing = false;
    open = false;
    live = false;
    // What it found goes with it: a closed palette holds no dictation or note text. The rows
    // built from the results are derived values nobody reads once the list is gone, and such a
    // value keeps its last answer; reading them once works them out again without the results.
    entries = [];
    notes = [];
    foundFor = "";
    searching = false;
    untrack(() => void [flat.length, current]);
  }

  function shut() {
    if (closing) return;
    clearTimeout(timer);
    generation++;
    // Reduced motion has no exit to wait for.
    if (isCalm()) {
      end();
      return;
    }
    closing = true;
    setTimeout(end, 110);
  }

  async function run(it: Item | undefined) {
    if (!it) return;
    // Close first: the page it opens takes the focus, not the field that is leaving.
    end();
    await it.run();
  }

  function move(to: number) {
    if (!flat.length) return;
    active = (to + flat.length) % flat.length;
    tick().then(() => listEl?.querySelector<HTMLElement>('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" }));
  }

  function key(e: KeyboardEvent) {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      move(active + 1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      move(active - 1);
    } else if (e.key === "PageDown") {
      e.preventDefault();
      move(Math.min(flat.length - 1, active + 5));
    } else if (e.key === "PageUp") {
      e.preventDefault();
      move(Math.max(0, active - 5));
    } else if (e.key === "Enter") {
      e.preventDefault();
      act(current);
    } else if (e.key.toLowerCase() === "c" && e.ctrlKey && !e.shiftKey && !e.altKey && current?.copy) {
      // With text selected in the field, Ctrl+C copies that, as it would anywhere.
      if (field && field.selectionStart !== field.selectionEnd) return;
      e.preventDefault();
      act(current, true);
    }
  }

  /** A dictation's text, started near the words that matched so the match is on screen. */
  function near(text: string): string {
    const flatText = text.replace(/\s+/g, " ");
    const term = q.split(/\s+/)[0] ?? "";
    const i = flatText.toLowerCase().indexOf(term.toLowerCase());
    return i > 44 ? `…${flatText.slice(flatText.lastIndexOf(" ", i - 28) + 1)}` : flatText;
  }
  const status = $derived(!q ? "" : searching && !flat.length ? "Searching" : flat.length ? `${flat.length} ${flat.length === 1 ? "result" : "results"}` : "No results");
</script>

<dialog
  bind:this={dlg}
  class:closing
  aria-label="Search or run a command"
  oncancel={(e) => {
    e.preventDefault();
    shut();
  }}
  onclick={(e) => {
    if (e.target === dlg) shut();
  }}
>
  {#if live}
  <div class="in">
    <Icon name="search" size={16} />
    <input
      bind:this={field}
      bind:value={query}
      class="field"
      type="text"
      role="combobox"
      aria-label="Search or run a command"
      aria-expanded="true"
      aria-controls="pal-list"
      aria-autocomplete="list"
      aria-activedescendant={current ? `pal-${current.id}` : undefined}
      placeholder="Search pages, settings, dictations, and notes"
      autocomplete="off"
      spellcheck="false"
      oninput={search}
      onkeydown={key}
    />
    <kbd class="key esc" aria-hidden="true">Esc</kbd>
  </div>

  <div class="list" id="pal-list" role="listbox" aria-label="Results" bind:this={listEl}>
    {#each groups as g, gi (g.name)}
      {@const base = groups.slice(0, gi).reduce((n, x) => n + x.items.length, 0)}
      <div class="group" role="group" aria-labelledby="pal-g-{gi}">
        <div class="group-head" id="pal-g-{gi}">{g.name}</div>
        {#each g.items as it, i (it.id)}
          {@const on = base + i === Math.min(active, flat.length - 1)}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div
            class="opt"
            class:on
            id="pal-{it.id}"
            role="option"
            tabindex="-1"
            aria-selected={on}
            onpointermove={() => (active = base + i)}
            onclick={() => act(it)}
          >
            <Icon name={it.icon} size={15} />
            {#if it.quote}
              {@const parts = cut(near(it.quote), q)}
              <span class="quote">{parts[0]}{#if parts[1]}<mark>{parts[1]}</mark>{/if}{parts[2]}</span>
            {:else}
              {@const parts = cut(it.title, q)}
              <span class="name">{#if it.path}<span class="path">{it.path} ›</span>{/if}<b>{parts[0]}{#if parts[1]}<mark>{parts[1]}</mark>{/if}{parts[2]}</b></span>
            {/if}
            <span class="end">
              {#if it.keys}<Keys keys={it.keys} size="sm" />{:else if it.end}<span class="num">{it.end}</span>{/if}
            </span>
          </div>
        {/each}
      </div>
    {/each}
    {#if !flat.length}
      <p class="none">{searching ? "Searching…" : `Nothing matches “${q}”.`}</p>
    {/if}
  </div>

  <footer>
    <span class="hint"><kbd class="key">↑</kbd><kbd class="key">↓</kbd>Move</span>
    <span class="hint"><kbd class="key">Enter</kbd>Open</span>
    {#if current?.copy}<span class="hint"><kbd class="key">Ctrl</kbd><kbd class="key">C</kbd>Copy text</span>{/if}
    <span class="local">Searches only this PC</span>
  </footer>
  <span class="sr" role="status" aria-live="polite">{status}</span>
  {/if}
</dialog>

<style>
  /* The palette is a working tool: a plain dark sheet, no halftone, nothing that moves once it is
     open. It drops in from 6px above in 160ms and leaves in 110ms. */
  dialog {
    width: min(620px, calc(100vw - 48px));
    max-height: none;
    margin: min(92px, 12vh) auto auto;
    padding: 0;
    overflow: hidden;
    border: 1px solid rgb(255 255 255 / 0.1);
    border-radius: var(--r-xl);
    background: linear-gradient(180deg, #1a1a1f, #111114 120px);
    color: var(--text);
    box-shadow:
      var(--bevel-strong),
      var(--shadow-dialog);
    animation: pal-in 160ms var(--ease-out) backwards;
  }
  dialog::backdrop {
    background: rgb(3 3 4 / 0.62);
    animation: fade-in 160ms var(--ease-out) backwards;
  }
  dialog.closing {
    animation: pal-out 110ms var(--ease-in) both;
  }
  dialog.closing::backdrop {
    animation: fade-out 110ms var(--ease-in) both;
  }
  @keyframes pal-in {
    from {
      opacity: 0;
      transform: translateY(-6px) scale(0.99);
    }
  }
  @keyframes pal-out {
    to {
      opacity: 0;
      transform: translateY(-4px) scale(0.99);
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

  .in {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 52px;
    padding: 0 14px 0 16px;
    border-bottom: 1px solid var(--border-subtle);
    color: var(--text-3);
  }
  .field {
    flex: 1;
    min-width: 0;
    height: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text);
    font: 450 15px / 1 var(--face-ui);
    letter-spacing: -0.008em;
    caret-color: var(--live-2);
  }
  .field::placeholder {
    color: var(--text-3);
  }
  /* The field is the dialog's one text input and always has the focus; its row carries the
     focus mark, so no ring is drawn round the bare input. */
  .field:focus-visible {
    outline: none;
  }
  .esc {
    height: 20px;
    min-width: 20px;
    padding: 0 6px 1px;
    font-size: 10.5px;
    border-radius: 5px;
  }

  .list {
    max-height: min(404px, calc(100vh - 270px));
    min-height: 72px;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 6px 8px 8px;
  }
  /* More above or below: the list's edge fades out, so a row cut by the edge reads as "there's
     more" rather than as a broken row. Driven by the list's own scroll position (a scroll
     timeline: no listener, nothing at rest). A list that fits has no timeline, so no fade. */
  @property --fade-top {
    syntax: "<length>";
    inherits: false;
    initial-value: 0px;
  }
  @property --fade-end {
    syntax: "<length>";
    inherits: false;
    initial-value: 0px;
  }
  @supports (animation-timeline: scroll()) {
    .list {
      -webkit-mask-image: linear-gradient(to bottom, transparent, #000 var(--fade-top), #000 calc(100% - var(--fade-end)), transparent);
      mask-image: linear-gradient(to bottom, transparent, #000 var(--fade-top), #000 calc(100% - var(--fade-end)), transparent);
      animation:
        list-top linear both,
        list-end linear both;
      animation-timeline: scroll(self), scroll(self);
      animation-range:
        0 24px,
        calc(100% - 24px) 100%;
    }
    @keyframes list-top {
      from {
        --fade-top: 0px;
      }
      to {
        --fade-top: 18px;
      }
    }
    @keyframes list-end {
      from {
        --fade-end: 32px;
      }
      to {
        --fade-end: 0px;
      }
    }
    /* Arrow keys bring the current row clear of the fades. */
    .list .opt {
      scroll-margin: 20px 0 34px;
    }
  }
  .group-head {
    padding: 8px 10px 5px;
    color: var(--text-3);
    font: 500 var(--t-xs) / 1.2 var(--face-ui);
  }
  /* (Named .opt, not .row: the settings pages own a global .row.) */
  .opt {
    display: flex;
    align-items: center;
    gap: 11px;
    height: 36px;
    padding: 0 10px;
    border-radius: var(--r-md);
    color: var(--text-2);
    font: 500 var(--t-sm) / 1.2 var(--face-ui);
    cursor: pointer;
    scroll-margin: 6px 0;
  }
  .opt :global(.icon) {
    color: var(--text-3);
  }
  /* The current row: lit like the rail's chosen row. One row is always current, so the list
     never needs a second, pointer-only highlight. */
  .opt.on {
    background: var(--rail-row-selected);
    box-shadow: inset 0 0 0 1px rgb(255 255 255 / 0.06);
    color: var(--text);
  }
  .opt.on :global(.icon) {
    color: var(--text);
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name b {
    color: var(--text);
    font-weight: 560;
  }
  .path {
    margin-right: 6px;
    color: var(--text-3);
  }
  .quote {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
    font: 400 14px / 1.3 var(--face-book);
    font-optical-sizing: auto;
  }
  /* What you typed, in what was found: a pearl wash. Nothing here is live, so no main colour. */
  mark {
    padding: 0 1px;
    border-radius: 3px;
    background: rgb(255 255 255 / 0.14);
    color: var(--text);
  }
  .end {
    margin-left: auto;
    flex: none;
    display: flex;
    align-items: center;
    padding-left: 12px;
    color: var(--text-3);
    font: 450 var(--t-xs) / 1 var(--face-ui);
    white-space: nowrap;
  }
  .none {
    margin: 0;
    padding: 22px 10px;
    color: var(--text-3);
    text-align: center;
  }

  footer {
    display: flex;
    align-items: center;
    gap: 16px;
    height: 36px;
    padding: 0 14px 0 16px;
    border-top: 1px solid var(--border-subtle);
    background: rgb(0 0 0 / 0.22);
    color: var(--text-3);
    font: 450 var(--t-xs) / 1 var(--face-ui);
  }
  .hint {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .hint .key {
    height: 18px;
    min-width: 18px;
    padding: 0 4px 1px;
    font-size: 10px;
    border-radius: 4px;
  }
  .hint .key:last-of-type {
    margin-right: 3px;
  }
  .local {
    margin-left: auto;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  @media (max-width: 560px) {
    .local {
      display: none;
    }
  }
  @media (forced-colors: active) {
    dialog {
      border-color: CanvasText;
    }
    .opt.on {
      background: Highlight;
      color: HighlightText;
      forced-color-adjust: none;
    }
    .opt.on :global(.icon),
    .opt.on .name b,
    .opt.on .path,
    .opt.on .quote,
    .opt.on .end {
      color: HighlightText;
    }
    mark {
      background: Mark;
      color: MarkText;
    }
  }
</style>
