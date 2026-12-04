<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { api, on, type Note, type NoteHit } from "../lib/api";
  import { store, relTime } from "../lib/store.svelte";
  import { renderMarkdown, parseSources, toggleTask } from "../lib/markdown";
  import Icon from "../components/Icon.svelte";
  import Keys from "../components/Keys.svelte";
  import Loader from "../components/Loader.svelte";
  import Segmented from "../components/Segmented.svelte";
  import PageActions from "../components/PageActions.svelte";
  import DotField from "../components/DotField.svelte";
  import { toast } from "../lib/toast.svelte";
  import { undoable, type Waiting } from "../lib/undo";
  import { plate } from "../lib/plate";
  import { row } from "../lib/drawer";

  /** A note to open, e.g. a research report from the overlay's Open report; `at` tells repeats apart. */
  let { open = null }: { open?: { id: number; at: number } | null } = $props();

  const s = $derived(store.settings!);

  let query = $state("");
  let hits = $state<NoteHit[]>([]);
  /** How many notes there are at all, whatever the search. */
  let total = $state(0);
  let loaded = $state(false);

  let current = $state<Note | null>(null);
  let title = $state("");
  let body = $state("");
  let mode = $state<"read" | "write">("read");
  let saved = $state<"saved" | "saving" | "unsaved">("saved");
  /** Notes deleted on screen and still waiting on their Undo: left out of every list until then. */
  const hidden = new Set<number>();
  /** Each waiting delete, so leaving the page can carry them out. */
  const waiting = new Map<number, Waiting>();
  /** The page has been left: a delete that ends after that changes nothing on it. */
  let gone = false;
  const shownOnly = (list: NoteHit[]) => (hidden.size ? list.filter((h) => !hidden.has(h.id)) : list);
  let titleEl = $state<HTMLInputElement>();
  let bodyEl = $state<HTMLTextAreaElement>();
  // Plain fields: the autosave's bookkeeping isn't drawn anywhere.
  let dirty = false;
  let saveTimer: number | undefined;
  let searchTimer: number | undefined;

  const html = $derived(renderMarkdown(body));
  const sources = $derived(current ? parseSources(current.sources) : []);
  // Words as you'd count them: list dashes and task boxes aren't words, nor is a lone "#" or "—".
  const words = $derived(
    body
      .split("\n")
      .map((l) => l.replace(/^\s*[-*\u{2022}]\s+(\[[ xX]\]\s*)?/u, ""))
      .join(" ")
      .split(/\s+/)
      .filter((w) => /[\p{L}\p{N}]/u.test(w)).length,
  );
  /** List rows rise in only when the page arrives, not again on every search keystroke. */
  let arriving = $state(true);

  // Typing in search fires a refresh per keystroke: only the newest answer is shown, so a slow
  // early search can't land over a later one. The count has its own number, so a keystroke right
  // after a delete doesn't drop the delete's new count.
  let hitsSeq = 0;
  let totalSeq = 0;
  /** `searchOnly`: a search keystroke, where the note count can't have changed, so only the
   *  matches are fetched, not the whole list again. */
  async function refresh(searchOnly = false) {
    const seq = ++hitsSeq;
    const q = query.trim();
    if (searchOnly && loaded && q) {
      const found = await api.notesList(q);
      if (seq === hitsSeq) hits = shownOnly(found);
      return;
    }
    const tseq = ++totalSeq;
    const [all, found] = await Promise.all([api.notesList(""), q ? api.notesList(q) : Promise.resolve(null)]);
    if (tseq === totalSeq) total = shownOnly(all).length;
    if (seq === hitsSeq) hits = shownOnly(found ?? all);
    loaded = true;
  }

  async function select(id: number) {
    // A note deleted a moment ago and asked for again (the palette, a link, the assistant): the
    // delete is taken back, which opens the note. Opening it with the delete still armed would
    // let the timer remove the note from under its own editor.
    const w = waiting.get(id);
    if (w) return void w.undo();
    if (current?.id === id) return;
    // A note that didn't save stays open with its text, rather than being swapped out.
    if (!(await leave())) return;
    const n = await api.noteGet(id);
    if (!n) return refresh();
    current = n;
    title = n.title;
    body = n.body;
    mode = n.body.trim() ? "read" : "write";
    saved = "saved";
  }

  /** Before switching away: save what's typed, and drop a new note that was never written in. */
  async function leave(): Promise<boolean> {
    if (!(await flush())) return false;
    if (current && !title.trim() && !body.trim()) {
      const id = current.id;
      current = null;
      await api.noteDelete(id);
      await refresh();
    }
    return true;
  }

  async function create() {
    if (!(await leave())) return;
    const n = await api.noteAdd("", "");
    if (!n) return toast("Could not create note. Try again.", "error");
    query = "";
    await refresh();
    current = n;
    title = "";
    body = "";
    mode = "write";
    saved = "saved";
    await tick();
    titleEl?.focus();
  }

  function edited() {
    dirty = true;
    saved = "saving";
    clearTimeout(saveTimer);
    saveTimer = window.setTimeout(flush, 600);
  }

  /** The save under way, if any: a second flush (closing the window mid-save) waits for it. */
  let saving: Promise<boolean> | null = null;

  /** Saves what's typed; false when the save failed, so the draft is kept and nothing moves on. */
  function flush(): Promise<boolean> {
    clearTimeout(saveTimer);
    if (!current || !dirty) return saving ?? Promise.resolve(true);
    const run = save();
    const tracked = run.finally(() => {
      if (saving === tracked) saving = null;
    });
    saving = tracked;
    return tracked;
  }

  async function save(): Promise<boolean> {
    if (!current) return true;
    dirty = false;
    const id = current.id;
    const n = await api.noteSave(id, title, body);
    if (!n) {
      // Still unsaved: the next edit, switch or hide tries again.
      if (current?.id === id) {
        dirty = true;
        saved = "unsaved";
      }
      toast("Could not save note. Try again.", "error");
      return false;
    }
    if (current?.id === id) {
      current.updated = n.updated;
      current.title = n.title;
      if (!dirty) saved = "saved";
    }
    // The list follows without reordering under the pointer; a search or an event re-sorts it.
    const h = hits.find((x) => x.id === id);
    if (h) {
      h.title = n.title;
      h.updated = n.updated;
      h.snippet = flat(n.body);
    }
    return true;
  }

  const flat = (b: string) =>
    b
      .split("\n")
      .map((l) => l.trim().replace(/^[#>\-*\u{2022}\s]+/u, "").replace(/^\[[ xX]\]\s*/, ""))
      .filter(Boolean)
      .join(" · ")
      .replace(/\*\*|`/g, "")
      .slice(0, 160);

  async function togglePin() {
    if (!current) return;
    const pinned = !current.pinned;
    if (await api.notePin(current.id, pinned)) {
      current.pinned = pinned;
      refresh();
    }
  }

  async function copy() {
    if (!current) return;
    const text = title.trim() ? `${title.trim()}\n\n${body}` : body;
    if (await api.copyText(text)) toast("Note copied");
  }

  /** Deleting takes the note off the page and offers Undo; it is deleted for real only when the
   *  Undo runs out (lib/undo.ts). What was typed is saved first, so Undo brings back the note
   *  as it was a moment ago. */
  async function remove() {
    if (!current) return;
    const id = current.id;
    if (waiting.has(id)) return;
    if (!(await flush())) return;
    if (current?.id !== id || waiting.has(id)) return;
    // The delete names the note by id and by when it was made, and removes only that note: one
    // the assistant makes in the meantime is never taken for it.
    const created = current.created;
    /** Off the page, once Rust has the delete (or has carried it out itself). */
    const leavePage = () => {
      hidden.add(id);
      const at = hits.findIndex((h) => h.id === id);
      hits = hits.filter((h) => h.id !== id);
      total = Math.max(0, total - 1);
      if (current?.id !== id) return;
      // A key pressed between the click and Rust's answer is not saved into the next note.
      clearTimeout(saveTimer);
      dirty = false;
      current = null;
      const next = hits[Math.min(at, hits.length - 1)];
      if (next) void select(next.id);
    };
    const w = undoable("Note deleted", {
      key: { kind: "note", id, created },
      hide: leavePage,
      restore: () => {
        hidden.delete(id);
        waiting.delete(id);
        void refresh().then(() => select(id));
      },
      commit: async () => {
        waiting.delete(id);
        await api.noteDelete(id, created);
        // Carried out before the note had left the page (Rust did it, on a way out).
        if (!hidden.has(id) && !gone) leavePage();
        hidden.delete(id);
      },
    });
    waiting.set(id, w);
  }

  function search() {
    clearTimeout(searchTimer);
    searchTimer = window.setTimeout(() => refresh(true), 140);
  }

  function clearSearch() {
    if (!query) return;
    query = "";
    clearTimeout(searchTimer);
    refresh();
  }

  /** Links in a note open in the browser, never inside Vellum; a task box ticks its line. */
  function follow(e: MouseEvent) {
    const el = e.target as HTMLElement;
    const box = el.closest<HTMLButtonElement>("button[data-task-line]");
    if (box) {
      const next = toggleTask(body, Number(box.dataset.taskLine));
      if (next !== body) {
        body = next;
        // The same path as typing: the note on disk follows within the autosave's beat.
        edited();
      }
      return;
    }
    const a = el.closest<HTMLAnchorElement>("a[data-href]");
    if (!a) return;
    e.preventDefault();
    api.openUrl(a.dataset.href!);
  }

  /** A double-click on the text starts editing; on a task box or a link it is just two clicks. */
  function readDblClick(e: MouseEvent) {
    if ((e.target as HTMLElement).closest("button, a")) return;
    startWriting();
  }

  /** Enter in the title moves on to the body, as it would in a document. */
  function titleKey(e: KeyboardEvent) {
    if (e.key !== "Enter" || e.isComposing) return;
    e.preventDefault();
    startWriting();
  }

  async function startWriting() {
    mode = "write";
    await tick();
    bodyEl?.focus();
  }

  const host = (url: string) => {
    try {
      return new URL(url).hostname.replace(/^www\./, "");
    } catch {
      return url;
    }
  };

  // The open request last acted on (a plain field: nothing draws it).
  let opened = 0;
  function openTarget(): boolean {
    if (!open || open.at === opened) return false;
    opened = open.at;
    const id = open.id;
    query = "";
    refresh().then(() => select(id));
    return true;
  }
  // Asked again while this page is already showing.
  $effect(() => {
    if (open && loaded) untrack(openTarget);
  });

  onMount(() => {
    // Minimised, the window's timers slow to about once a second: save what's typed at once.
    const hide = () => {
      if (document.hidden) flush();
    };
    document.addEventListener("visibilitychange", hide);
    // Closing the window (or restarting into an update) saves what was typed in the last moment,
    // rather than dropping it with the autosave's timer.
    const unhold = store.hold(flush);
    refresh().then(() => {
      // The rows' arrival has played (8 staggered rises, about 650 ms); later rows just appear.
      window.setTimeout(() => (arriving = false), 700);
      // Asked to open one: that note, not the newest (the effect may have opened it already).
      if (openTarget() || open) return;
      if (hits[0]) select(hits[0].id);
    });
    // The assistant took, changed or deleted a note.
    const off = on<number>("vellum://notes", async (id) => {
      await refresh();
      if (current?.id === id && !dirty) {
        const n = await api.noteGet(id);
        if (!n) {
          current = null;
          if (hits[0]) select(hits[0].id);
        } else {
          current = n;
          title = n.title;
          body = n.body;
        }
      } else if (!current && hits[0]) {
        select(hits[0].id);
      }
    });
    return () => {
      gone = true;
      unhold();
      document.removeEventListener("visibilitychange", hide);
      off.then((f) => f());
      clearTimeout(searchTimer);
      leave();
      // A delete still waiting on its Undo goes through: its toast outlives the page otherwise.
      for (const w of [...waiting.values()]) void w.commit();
    };
  });

  /** Things to say; clicking one starts the note it would make, so the empty page is a way in. */
  const examples = [
    { say: "Take a note: the Wi-Fi password is on the router", title: "Wi-Fi", body: "The Wi-Fi password is on the router." },
    { say: "Add oat milk to my grocery list", title: "Grocery list", body: "- [ ] Oat milk" },
    { say: "What's in my packing note?", title: "Packing", body: "- [ ] " },
  ];
  async function starter(ex: { title: string; body: string }) {
    await create();
    title = ex.title;
    body = ex.body;
    edited();
    await startWriting();
    bodyEl?.setSelectionRange(body.length, body.length);
  }
</script>

<PageActions count={loaded && total ? total : null} countLabel="{total} {total === 1 ? 'note' : 'notes'}">
  <button class="btn sm" class:primary={loaded && total === 0} onclick={create}><Icon name="plus" size={14} />New note</button>
</PageActions>

<!-- No page intro: the top bar says where you are, and the split starts right under it. -->
{#if !loaded}
  <div class="loading" role="status"><Loader />Loading notes…</div>
{:else if total === 0 && !current}
  <div class="void">
    <!-- Nothing yet: the same quiet horizon as History's first run, low behind the way in. -->
    <div class="void-field"><DotField variant="horizon" seed={11} crest={0.36} /></div>
    <div class="empty-studio">
      <span class="well-ico lg" aria-hidden="true"><Icon name="note" size={18} /></span>
      <h2>No notes yet</h2>
      <p>Notes created by the assistant or written here. Stored only on this PC.</p>
      <p class="how">Hold <Keys keys={s.askHotkey.keys} tone="ask" /> and say "take a note" followed by what to save. Vellum stores it here, appends when you name a note, and reads it back when you ask.</p>
      <ul class="sayings" aria-label="Example voice commands">
        {#each examples as ex}
          <li>
            <button
              class="saying"
              onclick={() => starter(ex)}
              title="Start this note"
              data-tip-desc="Create this note here to edit, or hold Ask and speak it aloud."
              data-tip-keys={s.askHotkey.keys.join("+")}
              ><span class="say-mic" aria-hidden="true"><Icon name="mic" size={14} /></span><span class="say-q">“{ex.say}”</span><span class="say-go"
                >Start this note<Icon name="arrowRight" size={12} /></span
              ></button
            >
          </li>
        {/each}
      </ul>
    </div>
  </div>
{:else}
  <div class="notes">
    <aside class="side" aria-label="Your notes">
      <label class="filter">
        <Icon name="search" size={14} />
        <input
          class="input sm"
          type="search"
          placeholder="Search notes"
          spellcheck="false"
          bind:value={query}
          oninput={search}
          onkeydown={(e) => {
            if (e.key === "Escape" && query) {
              e.preventDefault();
              clearSearch();
            }
          }}
          aria-label="Search notes"
        />
        {#if query}<button class="clear" type="button" onclick={clearSearch} aria-label="Clear search"><Icon name="x" size={13} /></button>{/if}
      </label>
      <ul class="list" use:plate={{ selector: ".item.on", key: `${current?.id}|${hits.map((h) => h.id).join()}` }}>
        {#each hits as h, i (h.id)}
          <li transition:row={{ on: !query }}>
            <button class="item" class:rise={arriving} style:--i={i} class:on={current?.id === h.id} aria-current={current?.id === h.id ? "true" : undefined} onclick={() => select(h.id)}>
              <span class="item-title">
                {#if h.pinned}<span class="pinned" title="Pinned"><Icon name="pin" size={12} /></span>{/if}
                <span class="t">{h.title || "Untitled"}</span>
              </span>
              {#if h.snippet}<span class="snip">{h.snippet}</span>{/if}
              <span class="meta">
                <span class="num">{relTime(h.updated)}</span>
                {#if h.kind === "research"}<span class="kind"><Icon name="spark" size={12} />Research</span>{/if}
              </span>
            </button>
          </li>
        {:else}
          <li class="none">No notes match “{query.trim()}”.</li>
        {/each}
      </ul>
      <p class="kept"><Icon name="lock" size={12} />Stored only on this PC</p>
    </aside>

    <section class="pane" aria-label="Note">
      {#if current}
        <div class="bar">
          <Segmented
            label="View"
            bind:value={mode}
            options={[
              { value: "read", label: "Read" },
              { value: "write", label: "Edit" },
            ]}
          />
          <span class="state num" aria-live="polite">
            {#if saved === "saving"}Saving…{:else if saved === "unsaved"}<Icon name="alert" size={13} />Not saved{:else}<Icon name="check" size={13} />Saved · {relTime(current.updated)}{/if}
          </span>
          <span class="acts">
            <button
              class="btn sm quiet icon"
              class:lit={current.pinned}
              onclick={togglePin}
              title={current.pinned ? "Unpin" : "Pin to top"}
              data-tip-desc={current.pinned ? "Return this note to date order." : "Keep this note at the top of the list."}
              aria-label="Pin note"
              aria-pressed={current.pinned}><Icon name="pin" size={15} /></button
            >
            <button class="btn sm quiet icon" onclick={copy} title="Copy note" data-tip-desc="Copy title and body as Markdown." aria-label="Copy note"><Icon name="copy" size={15} /></button>
            <button class="btn sm quiet icon del" onclick={remove} title="Delete note" data-tip-desc="Delete this note from this PC. You can undo this for 6 seconds. The assistant will no longer have access to it." aria-label="Delete note"
              ><Icon name="trash" size={15} /></button
            >
          </span>
        </div>
        {#key current.id}
          <div class="doc" class:writing={mode === "write"}>
            <!-- One centred measure for reading and writing, so switching views never moves the text. -->
            <div class="measure">
              <input class="title-in" bind:this={titleEl} bind:value={title} oninput={edited} onkeydown={titleKey} placeholder="Untitled" aria-label="Title" spellcheck="true" />
              <p class="info num">
                {#if current.kind === "research"}<span class="kind"><Icon name="spark" size={12} />Research</span><span aria-hidden="true">·</span>{/if}
                <span>{words.toLocaleString()} {words === 1 ? "word" : "words"}</span>
                <span aria-hidden="true">·</span>
                <span>Created {new Date(current.created).toLocaleDateString([], { day: "numeric", month: "short", year: "numeric" })}</span>
              </p>
              {#if mode === "write"}
                <textarea class="body-in" bind:this={bodyEl} bind:value={body} oninput={edited} placeholder="Start writing. Use - for lists and # for headings." aria-label="Note"></textarea>
              {:else if body.trim()}
                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                <div class="md" onclick={follow} ondblclick={readDblClick}>{@html html}</div>
              {:else}
                <button class="blank" onclick={startWriting}>Empty note. Click to start writing.</button>
              {/if}
              <!-- Sources sit under the text in Read; Edit gives the whole pane to the editor. -->
              {#if sources.length && mode === "read"}
                <div class="sources">
                  <h3>Sources</h3>
                  <ol>
                    {#each sources as src (src.url)}
                      <li><button class="link" onclick={() => api.openUrl(src.url)} title={src.url}>{src.title || host(src.url)}</button> <span class="src-host">{host(src.url)}</span></li>
                    {/each}
                  </ol>
                </div>
              {/if}
            </div>
          </div>
        {/key}
      {:else}
        <div class="pick">
          <Icon name="note" size={20} />
          <p>Select a note or create a new one.</p>
        </div>
      {/if}
    </section>
  </div>
{/if}

<style>
  /* ---- nothing yet: an open canvas in the middle of the workspace ---- */
  .void {
    position: relative;
    min-height: calc(100vh - 44px);
    display: grid;
    place-items: center;
    padding: 24px;
    overflow: hidden;
  }
  .void-field {
    position: absolute;
    inset: 62% 0 0;
    opacity: 0.5;
    -webkit-mask-image: linear-gradient(to bottom, transparent, #000 50%);
    mask-image: linear-gradient(to bottom, transparent, #000 50%);
    pointer-events: none;
  }
  .void .empty-studio {
    position: relative;
    padding: 0 0 6vh;
    max-width: 640px;
  }
  .how {
    margin-top: 6px !important;
  }
  .how :global(.keys) {
    vertical-align: -5px;
    margin: 0 2px;
  }
  /* Things to say, as three small proof cards in the book face: click one to start that note. */
  .sayings {
    list-style: none;
    margin: 22px 0 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px;
    width: 100%;
  }
  .saying {
    appearance: none;
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
    padding: 12px 14px 11px;
    border: 1px solid var(--border);
    border-radius: var(--r-lg);
    background: var(--bg-folio);
    color: var(--text);
    text-align: left;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std);
  }
  .saying:hover {
    background: var(--bg-surface);
    border-color: var(--border-strong);
  }
  .say-mic {
    display: inline-flex;
    color: var(--text-3);
  }
  .say-q {
    flex: 1;
    font: 400 14px / 1.5 var(--face-book);
    font-optical-sizing: auto;
    text-wrap: pretty;
  }
  .say-go {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    /* text-3 holds AA on the folio at rest; the row's hover or focus brings it to full white */
    color: var(--text-3);
    font: 500 11.5px / 1 var(--face-ui);
    transition: color var(--dur-fast) var(--ease-std);
  }
  .saying:hover .say-go,
  .saying:focus-visible .say-go {
    color: var(--text);
  }

  /* Shown only if the notes take a moment: it fades in late, so a quick load never flashes it. */
  .loading {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: var(--s-6) var(--s-8);
    color: var(--text-3);
    font-size: var(--t-sm);
    animation: late-in 200ms var(--ease-out) 260ms backwards;
  }
  @keyframes late-in {
    from {
      opacity: 0;
    }
  }

  /* ---- the split: the list on the left, the open note on the right, edge to edge under the
     top bar. No card around it; the hairline between the panes is the only line. ---- */
  .notes {
    display: grid;
    grid-template-columns: clamp(232px, 26%, 288px) minmax(0, 1fr);
    height: calc(100vh - 44px);
  }
  .side {
    display: flex;
    flex-direction: column;
    min-height: 0;
    border-right: 1px solid var(--border-subtle);
    background: #080809;
  }
  /* The field and the list's rows share one 8px inset, so their edges line up. */
  .filter {
    position: relative;
    display: block;
    padding: 10px 8px 6px;
    color: var(--text-3);
  }
  .filter > :global(.icon) {
    position: absolute;
    left: 17px;
    top: 17px;
    pointer-events: none;
  }
  .filter .input {
    padding-left: 29px;
    padding-right: 30px;
    background-color: rgb(255 255 255 / 0.025);
  }
  /* Chromium's own clear cross is light-themed; ours matches the field. */
  .filter .input::-webkit-search-cancel-button {
    appearance: none;
    display: none;
  }
  .clear {
    position: absolute;
    right: 12px;
    top: 12px;
    width: 24px;
    height: 24px;
    display: grid;
    place-items: center;
    padding: 0;
    border: 0;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text-3);
    cursor: pointer;
    transition:
      background var(--dur-fast),
      color var(--dur-fast);
  }
  .clear:hover {
    background: rgb(255 255 255 / 0.06);
    color: var(--text);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0 0 8px;
    overflow-y: auto;
    flex: 1;
  }
  .item {
    width: calc(100% - 16px);
    appearance: none;
    border: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 10px 12px;
    margin: 2px 8px;
    border-radius: var(--r-md);
    background: transparent;
    color: var(--text);
    text-align: left;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      transform var(--dur-fast) var(--ease-out);
  }
  .item:hover {
    background: var(--rail-row-hover);
  }
  .item:active {
    transform: scale(0.985);
  }
  .item:focus-visible {
    outline-offset: -2px;
  }
  /* The open note takes the rail's flat selected light, no rim: a fill behind the row that slides
     from note to note (lib/plate.ts). */
  .item.on,
  .item.on:hover {
    background: transparent;
  }
  @media (forced-colors: active) {
    .item.on {
      outline: 1px solid Highlight;
    }
  }
  .item-title {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font: 600 13.5px / 1.3 var(--face-ui);
    letter-spacing: -0.008em;
  }
  .item-title .t {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .pinned {
    display: inline-flex;
    color: var(--text-2);
  }
  .snip {
    color: var(--text-3);
    font: 400 12.5px / 1.45 var(--face-book);
    font-optical-sizing: auto;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .meta {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-3);
    font: 500 var(--t-2xs) / 1.2 var(--face-ui);
  }
  /* A research report says so with a glyph and a word: no pill. */
  .kind {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--text-2);
    font-weight: 550;
  }
  .none {
    padding: 14px 20px;
    color: var(--text-3);
    font-size: var(--t-sm);
  }
  .kept {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    padding: 10px 20px 12px;
    border-top: 1px solid var(--border-subtle);
    /* text-3, not text-4: a privacy promise has to be readable (AA on the list's #080809). */
    color: var(--text-3);
    font: 500 var(--t-2xs) / 1.2 var(--face-ui);
  }

  /* ---- the open note ---- */
  .pane {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  /* The document's utility strip: the view, the save state, and the note's three actions. */
  .bar {
    flex: none;
    display: flex;
    align-items: center;
    gap: 14px;
    height: 44px;
    padding: 0 10px 0 20px;
    border-bottom: 1px solid var(--border-subtle);
    transition: box-shadow var(--dur-std) var(--ease-std);
  }
  .state {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text-3);
    font-size: var(--t-xs);
  }
  .state :global(.icon) {
    color: var(--ok);
  }
  .acts {
    margin-left: auto;
    display: flex;
    gap: 2px;
  }
  /* Pinned: the button stays lit, a raised plate. */
  .acts .lit {
    color: var(--text);
    background: var(--bg-raised);
  }
  .acts .del:hover {
    color: var(--danger);
    background: var(--danger-wash);
  }
  .doc {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    animation: doc-in 160ms var(--ease-out) backwards;
  }
  @keyframes doc-in {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }
  .doc.writing {
    overflow: hidden;
  }
  /* The measure: about 66 characters of the book face, centred in the pane. */
  .measure {
    max-width: calc(66ch + 64px);
    margin: 0 auto;
    padding: 30px 32px 48px;
    display: flex;
    flex-direction: column;
    font: 400 16px / 1.72 var(--face-book);
    font-optical-sizing: auto;
  }
  .doc.writing .measure {
    height: 100%;
    padding-bottom: 24px;
  }
  /* The title is always editable: a hairline under it on hover says so, a pearl line while typing. */
  .title-in {
    width: 100%;
    appearance: none;
    border: 0;
    padding: 2px 0;
    background: transparent;
    color: var(--text);
    font: 650 24px / 1.25 var(--face-ui);
    letter-spacing: -0.028em;
    border-radius: 0;
    transition: box-shadow var(--dur-fast);
  }
  .title-in::placeholder {
    color: var(--text-4);
  }
  .title-in:hover {
    box-shadow: inset 0 -1px 0 var(--border);
  }
  .title-in:focus-visible {
    outline: none;
    box-shadow: inset 0 -1.5px 0 rgb(var(--accent-rgb) / 0.6);
  }
  /* The editor has no box of its own; while it has focus the strip's foot lights instead. */
  .pane:has(.body-in:focus-visible) .bar {
    box-shadow: inset 0 -1px 0 rgb(var(--accent-rgb) / 0.45);
  }
  .info {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 8px;
    margin: 6px 0 22px;
    color: var(--text-3);
    font: 500 var(--t-xs) / 1.3 var(--face-ui);
  }
  .info > span[aria-hidden] {
    color: var(--text-4);
  }
  .body-in {
    flex: 1;
    width: 100%;
    min-height: 160px;
    appearance: none;
    resize: none;
    border: 0;
    padding: 0;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-optical-sizing: auto;
  }
  .body-in::placeholder {
    color: var(--text-4);
  }
  .body-in:focus-visible {
    outline: none;
  }
  .blank {
    appearance: none;
    border: 0;
    padding: 0;
    background: none;
    color: var(--text-4);
    font: inherit;
    font-style: italic;
    text-align: left;
    cursor: text;
    transition: color var(--dur-fast) var(--ease-std);
  }
  .blank:hover {
    color: var(--text-2);
  }
  .pick {
    flex: 1;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 8px;
    color: var(--text-3);
  }
  .pick p {
    margin: 0;
  }

  /* ---- read view: Markdown set in the book face ---- */
  .md {
    color: var(--text);
    user-select: text;
    text-wrap: pretty;
  }
  .md :global(p) {
    margin: 0 0 0.8em;
  }
  .md :global(:is(h3, h4, h5)) {
    margin: 1.2em 0 0.4em;
    font-family: var(--face-ui);
    font-weight: 600;
    color: var(--text);
    letter-spacing: -0.01em;
  }
  .md :global(h3) {
    font-size: 19px;
    letter-spacing: -0.02em;
  }
  .md :global(h4) {
    font-size: 16.5px;
    letter-spacing: -0.012em;
  }
  .md :global(h5) {
    font-size: 14.5px;
    color: var(--text-2);
  }
  .md :global(:is(h3, h4, h5):first-child) {
    margin-top: 0;
  }
  .md :global(:is(ul, ol)) {
    margin: 0 0 0.8em;
    padding-left: 1.4em;
  }
  .md :global(li) {
    margin: 0.15em 0;
  }
  .md :global(li::marker) {
    color: var(--text-3);
  }
  .md :global(li.task) {
    list-style: none;
    display: flex;
    gap: 9px;
    margin-left: -1.4em;
  }
  .md :global(li.task .box) {
    appearance: none;
    flex: none;
    width: 15px;
    height: 15px;
    margin-top: 0.44em;
    padding: 0;
    border: 0;
    border-radius: 4px;
    background: transparent;
    box-shadow: inset 0 0 0 1.5px var(--text-3);
    cursor: pointer;
    transition:
      box-shadow var(--dur-fast),
      background-color var(--dur-fast),
      transform var(--dur-fast) var(--ease-out);
  }
  .md :global(li.task .box:hover) {
    box-shadow: inset 0 0 0 1.5px var(--text);
  }
  .md :global(li.task .box:active) {
    transform: scale(0.9);
  }
  /* A ticked box is your choice made: it fills with the main colour, an ink check inside. */
  .md :global(li.task.done .box) {
    background: var(--live)
      url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 20 20' fill='none' stroke='%2309090b' stroke-width='2.4' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='m5 10.5 3.2 3.2 6.8-7.4'/%3E%3C/svg%3E")
      center / 12px no-repeat;
    box-shadow: none;
  }
  .md :global(li.task.done > span:last-child) {
    color: var(--text-3);
    text-decoration: line-through;
    text-decoration-color: var(--text-4);
  }
  .md :global(blockquote) {
    margin: 0 0 0.8em;
    padding: 0.5em 0.9em;
    border-radius: var(--r-md);
    background: rgb(255 255 255 / 0.03);
    box-shadow: inset 0 0 0 1px var(--border-subtle);
    color: var(--text-2);
  }
  .md :global(blockquote p) {
    margin: 0 0 0.5em;
  }
  .md :global(blockquote p:last-child) {
    margin-bottom: 0;
  }
  .md :global(hr) {
    border: 0;
    border-top: 1px solid var(--border);
    margin: 1.2em 0;
  }
  .md :global(code) {
    padding: 1px 5px;
    border-radius: 5px;
    background: var(--bg-well);
    box-shadow: inset 0 0 0 1px var(--border-subtle);
    font: 400 0.84em / 1.4 var(--face-mono, monospace);
  }
  .md :global(pre) {
    margin: 0 0 0.8em;
    padding: 10px 12px;
    border-radius: var(--r-md);
    background: var(--bg-well);
    box-shadow: inset 0 0 0 1px var(--border-subtle);
    overflow-x: auto;
  }
  .md :global(pre code) {
    padding: 0;
    background: none;
    box-shadow: none;
  }
  .md :global(strong) {
    font-weight: 600;
  }

  .sources {
    margin-top: 22px;
    padding-top: 14px;
    border-top: 1px solid var(--border-subtle);
    font-family: var(--face-ui);
  }
  .sources h3 {
    margin: 0 0 6px;
    font: 600 var(--t-xs) / 1.3 var(--face-ui);
    color: var(--text-2);
  }
  .sources ol {
    margin: 0;
    padding-left: 1.4em;
    color: var(--text-3);
    font-size: var(--t-sm);
    line-height: 1.5;
  }
  @media (max-width: 960px) {
    .measure {
      padding: 24px 24px 40px;
    }
    .sayings {
      grid-template-columns: 1fr;
    }
  }
  .sources li {
    margin: 3px 0;
  }
  .sources li::marker {
    font-variant-numeric: tabular-nums;
  }
  .src-host {
    margin-left: 6px;
    color: var(--text-4);
    font-size: var(--t-xs);
  }
</style>
