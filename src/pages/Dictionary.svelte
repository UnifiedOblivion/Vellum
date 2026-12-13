<script lang="ts">
  import { store } from "../lib/store.svelte";
  import { api, uid, type BuiltinGroup, type BuiltinTerm } from "../lib/api";
  import { onMount, tick } from "svelte";
  import { drawer, row } from "../lib/drawer";
  import { isCalm } from "../lib/motion";
  import Segmented from "../components/Segmented.svelte";
  import Icon from "../components/Icon.svelte";
  import PageActions from "../components/PageActions.svelte";
  import { toast } from "../lib/toast.svelte";
  import { removed } from "../lib/undo";

  /** Removing a word or a snippet is done at once and can be undone from the toast: it goes back
   *  where it was in its list. */
  function take(list: "dictionary" | "snippets", id: string, said: string) {
    const from = store.settings![list] as { id: string }[];
    const at = from.findIndex((x) => x.id === id);
    if (at < 0) return;
    const kept = $state.snapshot(from[at]) as { id: string };
    store.update((st) => ((st[list] as { id: string }[]) = (st[list] as { id: string }[]).filter((x) => x.id !== id)));
    removed(said, () =>
      store.update((st) => {
        const to = st[list] as { id: string }[];
        if (!to.some((x) => x.id === kept.id)) to.splice(Math.min(at, to.length), 0, kept);
      }),
    );
  }

  let {
    prefill = null,
  }: {
    /** A misheard phrase passed from History's "Teach spelling" action. */
    prefill?: { heard: string; at: number } | null;
  } = $props();

  let tab = $state<"words" | "snippets">("words");
  let term = $state("");
  let heard = $state("");
  let trigger = $state("");
  let expansion = $state("");
  let filter = $state("");

  // What Vellum already knows without being taught: searched, not shown as a wall.
  let groups = $state<BuiltinGroup[]>([]);
  let showBuiltin = $state(false);
  let check = $state("");
  let activeCat = $state("all");
  let termInput: HTMLInputElement | undefined = $state();
  onMount(() => {
    api.builtinTerms().then((g) => (groups = g)).catch(() => {});
  });
  $effect(() => {
    if (!prefill) return;
    const phrase = prefill.heard.trim();
    void prefill.at;
    if (!phrase) return;
    tab = "words";
    heard = phrase;
    term = "";
    tick().then(() => {
      document.getElementById("page")?.scrollTo({ top: 0 });
      termInput?.focus({ preventScroll: true });
    });
  });
  type Found = BuiltinTerm & { group: string };
  const all = $derived<Found[]>(groups.flatMap((g) => g.terms.map((t) => ({ ...t, group: g.name }))));
  const norm = (x: string) => x.toLowerCase().replace(/[\s-]+/g, " ").trim();
  /** Exact spellings and heard forms first, then partial matches. */
  const matches = $derived.by(() => {
    const q = norm(check);
    if (!q) return [];
    const exact: Found[] = [];
    const partial: Found[] = [];
    for (const t of all) {
      const forms = [t.term, ...t.heard].map(norm);
      if (forms.includes(q)) exact.push(t);
      else if (forms.some((f) => f.includes(q))) partial.push(t);
    }
    return [...exact, ...partial];
  });
  const MAX_SHOWN = 6;
  /** The user's own rule covers it: same spelling, or one of their heard forms is this one's. */
  const overridden = (t: BuiltinTerm) =>
    s.dictionary.some((d) => norm(d.term) === norm(t.term) || d.soundsLike.some((h) => t.heard.some((x) => norm(x) === norm(h))));
  const isOff = (t: BuiltinTerm) => s.builtinOff.includes(t.term);
  function setOff(t: BuiltinTerm, off: boolean) {
    store.update((st) => (st.builtinOff = off ? [...new Set([...st.builtinOff, t.term])] : st.builtinOff.filter((x) => x !== t.term)));
  }
  function addMissing() {
    term = check.trim();
    check = "";
    // The page scrolls inside the window's workspace (#page), not the window itself. Focus
    // without its own jump, so the scroll up stays smooth.
    termInput?.focus({ preventScroll: true });
    document.getElementById("page")?.scrollTo({ top: 0, behavior: isCalm() ? "auto" : "smooth" });
  }

  const s = $derived(store.settings!);
  /** Past this many words the list gets a filter in the top bar. */
  const FILTER_AT = 8;
  const filtering = $derived(tab === "words" && s.dictionary.length > FILTER_AT);
  const words = $derived(s.dictionary.filter((d) => !filtering || !filter || d.term.toLowerCase().includes(filter.toLowerCase())));

  // The rule the strip will add, read back as you type it: each way it's heard, then the spelling.
  const heardList = $derived(heard.split(",").map((x) => x.trim()).filter(Boolean));
  const known = $derived(term.trim() ? s.dictionary.find((d) => d.term.toLowerCase() === term.trim().toLowerCase()) : undefined);

  function addWord(e: SubmitEvent) {
    e.preventDefault();
    const t = term.trim();
    if (!t) return;
    const soundsLike = heard.split(",").map((x) => x.trim()).filter(Boolean);
    const had = !!known;
    store.update((st) => {
      const existing = st.dictionary.find((d) => d.term.toLowerCase() === t.toLowerCase());
      if (existing) {
        // The spelling just typed is the one wanted, capitals and all.
        existing.term = t;
        existing.soundsLike = [...new Set([...existing.soundsLike, ...soundsLike])];
      } else st.dictionary.unshift({ id: uid(), term: t, soundsLike });
    });
    toast(had ? `Updated “${t}” in Dictionary` : `Added “${t}” to Dictionary`);
    term = "";
    heard = "";
  }
  function addSnippet(e: SubmitEvent) {
    e.preventDefault();
    if (!trigger.trim() || !expansion.trim()) return;
    store.update((st) => st.snippets.unshift({ id: uid(), trigger: trigger.trim(), expansion }));
    toast(`Saved snippet “${trigger.trim()}”`);
    trigger = "";
    expansion = "";
  }
</script>

<PageActions>
  {#if filtering}
    <label class="search-field tb-filter">
      <Icon name="search" size={14} />
      <input class="input sm" type="search" bind:value={filter} placeholder="Filter words" aria-label="Filter words" spellcheck="false" />
    </label>
  {/if}
  <Segmented
    label="Dictionary section"
    bind:value={tab}
    options={[
      { value: "words", label: `Words · ${s.dictionary.length}` },
      { value: "snippets", label: `Snippets · ${s.snippets.length}` },
    ]}
  />
</PageActions>

<p class="lede page-lede">Add custom spellings and spoken text snippets. Both run on this PC before text is inserted.</p>

{#if tab === "words"}
<div class="view">
  <!-- The quick-add strip: both fields and the button on one line; as you type, the rule it will
       add reads back along its foot. -->
  <form class="quick" class:armed={!!term.trim()} onsubmit={addWord} aria-label="Add a word">
    <div class="fields">
      <label class="f">
        <span class="lbl">Correct spelling</span>
        <input class="input" bind:this={termInput} bind:value={term} placeholder="e.g. Kubernetes" aria-label="Correct spelling" spellcheck="false" />
      </label>
      <label class="f">
        <span class="lbl">Often heard as <span class="opt">(optional, comma-separated)</span></span>
        <input class="input" bind:value={heard} placeholder="e.g. cooper netties, cuber nettis" aria-label="Often heard as" spellcheck="false" />
      </label>
      <button class="btn primary" type="submit" disabled={!term.trim()}><Icon name="plus" size={15} />Add word</button>
    </div>
    {#if term.trim()}
      <div class="seam" transition:drawer>
        <p class="rule">
          {#if heardList.length}
            <span class="said">{heardList.map((h) => `“${h}”`).join(", ")}</span>
            <span class="to"><Icon name="arrowRight" size={13} /><span class="sr">becomes</span></span>
          {/if}
          <b class="spell">{term.trim()}</b>
          {#if !heardList.length}<span class="aside"><Icon name="check" size={12} />Spelling only</span>{/if}
          {#if known && known.term !== term.trim()}<span class="aside">Already listed as {known.term}; this spelling replaces it.</span>
          {:else if known}<span class="aside">Already listed; what you add here joins it.</span>{/if}
        </p>
      </div>
    {/if}
  </form>

  {#if !s.dictionary.length}
    <div class="empty-studio">
      <span class="well-ico lg" aria-hidden="true"><Icon name="book" size={18} /></span>
      <h2>No words yet</h2>
      <p>Add names, acronyms, and technical terms. Vellum enforces these spellings during cleanup so they are not altered.</p>
    </div>
  {:else}
    <section class="saved" aria-labelledby="words-h">
      <h2 class="list-title" id="words-h">Your words<span class="n num">{s.dictionary.length}</span></h2>
      <ul class="folio table" aria-label="Words">
        {#each words as d (d.id)}
          <li transition:row={{ on: !filter.trim() }}>
            <span class="term">{d.term}</span>
            <span class="heard">
              {#if d.soundsLike.length}
                <span class="from" aria-hidden="true"><Icon name="arrowRight" size={13} /></span>
                {#each d.soundsLike as h}<span class="was" title="Heard as “{h}”, written as “{d.term}”">{h}</span>{/each}
              {:else}
                <span class="spell-only"><Icon name="check" size={12} />Spelling only</span>
              {/if}
            </span>
            <button
              class="btn sm quiet icon del"
              aria-label="Remove {d.term}"
              title="Remove word"
              data-tip-desc="Remove this custom spelling rule. You can undo this for 6 seconds."
              onclick={() => take("dictionary", d.id, `Removed “${d.term}”`)}><Icon name="x" size={14} /></button
            >
          </li>
        {:else}
          <li class="none">No words match “{filter}”.</li>
        {/each}
      </ul>
    </section>
  {/if}

  <!-- What Vellum already knows: a quiet hairline line under your own words, never their equal. -->
  {#if all.length}
    <section class="builtin" class:open={showBuiltin} aria-label="Built-in terms">
      <div class="bt-bar">
        <div class="bt-summary">
          <span class="bt-ico" aria-hidden="true"><Icon name="book" size={14} /></span>
          <p class="bt-line">Vellum already spells <strong class="num">{all.length} tech and app names</strong>. Your words always take priority.</p>
        </div>
        <div class="bt-controls">
          <label class="search-field bt-search">
            <Icon name="search" size={13} />
            <input
              class="input sm"
              type="search"
              bind:value={check}
              placeholder="Check a word"
              aria-label="Check if a word is covered by Vellum's built-in terms"
              spellcheck="false"
              autocomplete="off"
            />
          </label>
          <button class="bt-toggle" type="button" aria-expanded={showBuiltin} aria-controls="builtin-drawer" onclick={() => (showBuiltin = !showBuiltin)}>
            {showBuiltin ? "Hide list" : "Show all"}<span class="chev" aria-hidden="true"><Icon name="chevron" size={12} /></span>
          </button>
        </div>
      </div>

      {#if check.trim()}
        <div class="bt-answer" aria-live="polite" transition:drawer>
          {#if matches.length}
            <ul class="bt-result-list">
              {#each matches.slice(0, MAX_SHOWN) as m (m.term)}
                {@const off = isOff(m)}
                <li class="bt-result-row" class:off>
                  <span class="bt-status-ico" class:muted={off} aria-hidden="true"><Icon name={off ? "minus" : "check"} size={14} /></span>
                  <span class="bt-verdict">{off ? "Off — would spell" : "Covered — spelled"} <strong>{m.term}</strong></span>
                  {#if m.heard.length}
                    <span class="bt-heard-inline">
                      <span class="bt-heard-lbl">from</span>
                      {#each m.heard.slice(0, 3) as h}<span class="bt-heard-chip">{h}</span>{/each}
                    </span>
                  {/if}
                  <span class="bt-meta-right">
                    {#if overridden(m)}<span class="bt-override-note">Overridden by your dictionary</span>{/if}
                    <span class="bt-cat-label">{m.group}</span>
                    <button class="btn sm quiet" type="button" title={off ? "Use this built-in spelling again" : "Stop using this built-in spelling"} aria-label="{off ? 'Turn on' : 'Turn off'} {m.term}" onclick={() => setOff(m, !off)}
                      >{off ? "Turn on" : "Turn off"}</button
                    >
                  </span>
                </li>
              {/each}
            </ul>
            {#if matches.length > MAX_SHOWN}
              <div class="bt-more-foot">Showing <span class="num">{MAX_SHOWN}</span> of <span class="num">{matches.length}</span> matching built-in terms. Type more to narrow.</div>
            {/if}
          {:else}
            <div class="bt-not-found">
              <span class="bt-status-ico muted" aria-hidden="true"><Icon name="info" size={14} /></span>
              <p><strong>“{check.trim()}”</strong> is not in the built-in list.</p>
              <button class="btn sm" type="button" onclick={addMissing}><Icon name="plus" size={13} />Add to your words</button>
            </div>
          {/if}
        </div>
      {/if}

      {#if showBuiltin}
        <div class="bt-drawer" id="builtin-drawer" transition:drawer>
          <div class="bt-cats-bar" role="tablist" aria-label="Built-in term categories">
            {#each [{ name: "all", label: "All", n: all.length }, ...groups.map((g) => ({ name: g.name, label: g.name, n: g.terms.length }))] as c (c.name)}
              <button class="bt-cat-pill" class:active={activeCat === c.name} type="button" role="tab" aria-selected={activeCat === c.name} onclick={() => (activeCat = c.name)}
                >{c.label}<span class="c num">{c.n}</span></button
              >
            {/each}
          </div>
          <div class="bt-groups">
            {#each groups.filter((g) => activeCat === "all" || g.name === activeCat) as g (g.name)}
              <div class="bt-group">
                <h3 class="bt-group-head">{g.name}<span class="c num">{g.terms.length}</span></h3>
                <ul class="bt-index">
                  {#each g.terms as t (t.term)}
                    <li>
                      <button
                        class="bt-term-btn"
                        class:off={isOff(t)}
                        type="button"
                        title={isOff(t) ? "Off — select to turn on" : t.heard.length ? `Heard as: ${t.heard.join(", ")}` : `Spelled as ${t.term}`}
                        aria-label={isOff(t) ? `${t.term}, off` : undefined}
                        onclick={() => (check = t.term)}>{t.term}</button
                      >
                    </li>
                  {/each}
                </ul>
              </div>
            {/each}
          </div>
          <div class="bt-drawer-foot">Select any term to see how Vellum hears it or turn it off. Ordinary English words are left alone unless spoken in their technical form.</div>
        </div>
      {/if}
    </section>
  {/if}
</div>
{:else}
<div class="view">
  <form class="quick" class:armed={!!trigger.trim()} onsubmit={addSnippet} aria-label="Add a snippet">
    <div class="fields">
      <label class="f">
        <span class="lbl">When I say</span>
        <input class="input" bind:value={trigger} placeholder="e.g. my calendar link" aria-label="Trigger phrase" spellcheck="false" />
      </label>
      <label class="f">
        <span class="lbl">Insert</span>
        <input class="input" bind:value={expansion} placeholder="e.g. https://cal.com/you/30min" aria-label="Expansion" spellcheck="false" />
      </label>
      <button class="btn primary" type="submit" disabled={!trigger.trim() || !expansion.trim()}><Icon name="plus" size={15} />Add snippet</button>
    </div>
    {#if trigger.trim()}
      <div class="seam" transition:drawer>
        <p class="rule">
          <span class="said">“{trigger.trim()}”</span>
          <span class="to"><Icon name="arrowRight" size={13} /><span class="sr">inserts</span></span>
          {#if expansion.trim()}<b class="spell exp-line">{expansion}</b>{:else}<span class="aside">…</span>{/if}
        </p>
      </div>
    {/if}
  </form>
  {#if !s.snippets.length}
    <div class="empty-studio">
      <span class="well-ico lg" aria-hidden="true"><Icon name="insert" size={18} /></span>
      <h2>No snippets yet</h2>
      <p>Expand short spoken phrases into full text, such as scheduling links, addresses, or standard sign-offs.</p>
    </div>
  {:else}
    <section class="saved" aria-labelledby="snippets-h">
      <h2 class="list-title" id="snippets-h">Your snippets<span class="n num">{s.snippets.length}</span></h2>
      <ul class="folio table snippets" aria-label="Snippets">
        {#each s.snippets as sn (sn.id)}
          <li transition:row>
            <span class="term">“{sn.trigger}”</span>
            <span class="heard">
              <span class="from right" aria-hidden="true"><Icon name="arrowRight" size={13} /></span>
              <span class="exp selectable">{sn.expansion}</span>
            </span>
            <button
              class="btn sm quiet icon del"
              aria-label="Remove snippet {sn.trigger}"
              title="Remove snippet"
              data-tip-desc="Stop expanding this trigger phrase. You can undo this for 6 seconds."
              onclick={() => take("snippets", sn.id, `Removed snippet “${sn.trigger}”`)}><Icon name="x" size={14} /></button
            >
          </li>
        {/each}
      </ul>
    </section>
  {/if}
</div>
{/if}

<style>
  /* Words and Snippets arrive the way a page does: a 140ms fade and a 3px rise, once. */
  .view {
    animation: view-in 140ms var(--ease-out) backwards;
  }
  @keyframes view-in {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }
  /* ---------- the top bar's filter ---------- */
  .tb-filter {
    flex: 0 1 200px;
    width: 200px;
    min-width: 130px;
  }
  @media (max-width: 1040px) {
    .tb-filter {
      width: 160px;
    }
  }

  /* ---------- the quick-add strip ----------
     A composer, not a form card: one step brighter than a folio, the control rim and its lip,
     the fields and the pearl button on one line. Its foot opens into a seam that reads the rule
     back while you type. */
  .quick {
    border-radius: var(--r-lg);
    background: var(--bg-surface);
    border: 1px solid var(--border-control);
    box-shadow: var(--bevel-top);
    overflow: hidden;
    transition: border-color var(--dur-std) var(--ease-std);
  }
  .quick:focus-within {
    border-color: var(--border-strong);
  }
  .fields {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.35fr) auto;
    gap: 10px;
    align-items: end;
    padding: 12px 14px 14px;
  }
  .f {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  .lbl {
    font: 550 var(--t-xs) / 1.2 var(--face-ui);
    color: var(--text-2);
  }
  .opt {
    color: var(--text-3);
    font-weight: 450;
  }
  /* inside the strip the inputs sit one step deeper than its surface */
  .quick .input {
    background: rgb(0 0 0 / 0.22);
  }
  .seam {
    border-top: 1px solid var(--border-subtle);
    background: rgb(0 0 0 / 0.22);
  }
  .rule {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 8px;
    margin: 0;
    padding: 9px 14px 10px;
    min-height: 40px;
    font: 500 var(--t-sm) / 1.3 var(--face-ui);
    color: var(--text-2);
  }
  .rule .said {
    font: italic 400 14px / 1.3 var(--face-book);
    color: var(--text-2);
  }
  .to {
    display: inline-grid;
    color: var(--text-3);
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .spell {
    font: 600 var(--t-md) / 1.3 var(--face-ui);
    letter-spacing: -0.01em;
    color: var(--text);
  }
  .exp-line {
    font-weight: 500;
    max-width: 52ch;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .aside {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text-3);
    font-size: var(--t-xs);
  }

  /* ---------- your words / snippets ---------- */
  .saved,
  .empty-studio {
    margin-top: var(--s-6);
  }
  .list-title {
    display: flex;
    align-items: center;
    gap: 7px;
    margin: 0 0 var(--s-2);
    padding-left: 2px;
    font: 550 var(--t-xs) / 1 var(--face-ui);
    color: var(--text-2);
  }
  .list-title .n {
    color: var(--text-3);
    font-weight: 500;
  }
  .list-title .n::before {
    content: "·" / "";
    margin-right: 7px;
    color: var(--text-4);
  }
  .table {
    list-style: none;
    padding: 0;
    margin: 0;
    overflow: hidden;
  }
  .table li {
    display: grid;
    grid-template-columns: minmax(120px, 32%) minmax(0, 1fr) auto;
    gap: var(--s-3);
    align-items: center;
    min-height: 46px;
    padding: 6px 8px 6px 16px;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .table li + li {
    border-top: 1px solid var(--border-subtle);
  }
  .table li:hover {
    background: rgb(255 255 255 / 0.02);
  }
  .table li.none {
    display: block;
    min-height: 0;
    padding: 14px 16px;
    color: var(--text-3);
  }
  .table li.none:hover {
    background: none;
  }
  /* remove waits out of sight and comes forward with its row (or keyboard focus) */
  .del {
    opacity: 0;
    transition:
      opacity var(--dur-std) var(--ease-std),
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .table li:hover .del,
  .del:focus-visible {
    opacity: 1;
  }
  .table .del:hover {
    color: var(--danger);
    background: var(--danger-wash);
  }
  .term {
    font: 600 var(--t-md) / 1.3 var(--face-ui);
    letter-spacing: -0.01em;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .heard {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
    min-width: 0;
  }
  /* the arrow points back at the spelling: what was heard becomes the word on the left */
  .from {
    display: grid;
    margin-right: 3px;
    color: var(--text-4);
    transform: scaleX(-1);
  }
  .from.right {
    transform: none;
  }
  /* what the speech model hears: the spoken word, in the book face */
  .was {
    display: inline-flex;
    align-items: center;
    height: 24px;
    padding: 0 8px;
    border-radius: var(--r-sm);
    background: rgb(255 255 255 / 0.04);
    border: 1px solid var(--border-subtle);
    color: var(--text-2);
    font: italic 400 13.5px / 1 var(--face-book);
  }
  .spell-only {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text-3);
    font-size: var(--t-xs);
  }
  .exp {
    min-width: 0;
    color: var(--text-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* ---------- built in: search, not a wall ----------
     One quiet line under your own words, a check-a-word field, and the full list grouped on
     demand as a borderless index. Never the equal of your words. */
  .builtin {
    margin-top: var(--s-6);
    border: 1px solid var(--border-subtle);
    border-radius: var(--r-lg);
    overflow: hidden;
    transition: border-color var(--dur-std) var(--ease-std);
  }
  .builtin:focus-within {
    border-color: var(--border);
  }
  .bt-bar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px 12px;
    min-height: 50px;
    padding: 10px 12px 10px 14px;
  }
  .bt-summary {
    flex: 1 1 260px;
    min-width: 0;
    display: flex;
    align-items: flex-start;
    gap: 9px;
  }
  .bt-ico {
    display: grid;
    flex: none;
    margin-top: 2px;
    color: var(--text-3);
  }
  .bt-line {
    margin: 0;
    color: var(--text-3);
    font: 450 var(--t-xs) / 1.5 var(--face-ui);
    text-wrap: pretty;
  }
  .bt-line strong {
    color: var(--text-2);
    font-weight: 550;
  }
  .bt-controls {
    flex: none;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .bt-search {
    flex: none;
    width: 204px;
  }
  .bt-toggle {
    appearance: none;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 28px;
    padding: 0 8px 0 10px;
    border: 1px solid transparent;
    border-radius: var(--r-md);
    background: transparent;
    color: var(--text-2);
    font: 550 var(--t-xs) / 1 var(--face-ui);
    cursor: pointer;
    white-space: nowrap;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std);
  }
  .bt-toggle:hover {
    background: rgb(255 255 255 / 0.05);
    color: var(--text);
  }
  .bt-toggle[aria-expanded="true"] {
    background: rgb(255 255 255 / 0.05);
    border-color: var(--border-subtle);
    color: var(--text);
  }
  .chev {
    display: grid;
    transition: transform var(--dur-panel) var(--ease-out);
  }
  .builtin.open .chev {
    transform: rotate(90deg);
  }
  .bt-answer {
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-well);
  }
  .bt-result-list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .bt-result-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 10px;
    min-height: 44px;
    padding: 8px 10px 8px 14px;
  }
  .bt-result-row + .bt-result-row {
    border-top: 1px solid var(--border-subtle);
  }
  .bt-status-ico {
    display: grid;
    place-items: center;
    flex: none;
    color: var(--ok);
  }
  .bt-status-ico.muted {
    color: var(--text-3);
  }
  .bt-verdict {
    font: 450 var(--t-sm) / 1.4 var(--face-ui);
    color: var(--text-2);
  }
  .bt-verdict strong {
    color: var(--text);
    font-weight: 600;
    letter-spacing: -0.01em;
  }
  .bt-result-row.off .bt-verdict strong {
    color: var(--text-2);
  }
  .bt-heard-inline {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px;
  }
  .bt-heard-lbl {
    font: 450 var(--t-xs) / 1.3 var(--face-ui);
    color: var(--text-3);
    margin-right: 2px;
  }
  .bt-heard-chip {
    display: inline-flex;
    align-items: center;
    height: 22px;
    padding: 0 8px;
    border-radius: 5px;
    background: rgb(255 255 255 / 0.04);
    border: 1px solid var(--border-subtle);
    color: var(--text-2);
    font: italic 400 13px / 1.3 var(--face-book);
  }
  .bt-meta-right {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .bt-cat-label {
    font: 500 11.5px / 1.3 var(--face-ui);
    color: var(--text-3);
  }
  .bt-override-note {
    font: 500 11.5px / 1.3 var(--face-ui);
    color: var(--text-2);
    padding: 3px 8px;
    border-radius: 5px;
    background: rgb(255 255 255 / 0.05);
    border: 1px solid var(--border-subtle);
  }
  .bt-not-found {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 48px;
    padding: 8px 10px 8px 14px;
  }
  .bt-not-found p {
    margin: 0;
    flex: 1;
    color: var(--text-2);
    font: 450 var(--t-sm) / 1.4 var(--face-ui);
  }
  .bt-not-found strong {
    color: var(--text);
    font-weight: 550;
  }
  .bt-more-foot {
    padding: 8px 14px 10px;
    border-top: 1px solid var(--border-subtle);
    color: var(--text-3);
    font: 450 var(--t-xs) / 1.4 var(--face-ui);
  }
  .bt-drawer {
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-folio);
  }
  .bt-cats-bar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .bt-cat-pill {
    appearance: none;
    height: 26px;
    padding: 0 10px;
    border-radius: var(--r-sm);
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-3);
    font: 500 var(--t-xs) / 1 var(--face-ui);
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std);
  }
  .bt-cat-pill:hover {
    background: rgb(255 255 255 / 0.045);
    color: var(--text);
  }
  .bt-cat-pill.active {
    background: var(--bg-raised);
    border-color: var(--border);
    color: var(--text);
    font-weight: 550;
  }
  .bt-cat-pill .c {
    color: var(--text-3);
    font-weight: 500;
  }
  .bt-groups {
    max-height: 360px;
    overflow-y: auto;
  }
  .bt-group {
    padding: 14px 16px 16px;
  }
  .bt-group + .bt-group {
    border-top: 1px solid var(--border-subtle);
  }
  .bt-group-head {
    display: flex;
    align-items: baseline;
    gap: 7px;
    margin: 0 0 10px;
    font: 550 var(--t-xs) / 1.3 var(--face-ui);
    color: var(--text-2);
  }
  .bt-group-head .c {
    color: var(--text-3);
    font-weight: 500;
  }
  .bt-group-head .c::before {
    content: "·";
    margin-right: 7px;
  }
  .bt-index {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 2px 12px;
  }
  .bt-term-btn {
    appearance: none;
    width: calc(100% + 6px);
    height: 26px;
    padding: 0 6px;
    margin-left: -6px;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: var(--text-2);
    font: 450 12.5px / 1.3 var(--face-ui);
    text-align: left;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .bt-term-btn:hover {
    background: rgb(255 255 255 / 0.045);
    color: var(--text);
  }
  .bt-term-btn.off {
    color: var(--text-3);
    text-decoration: line-through;
    text-decoration-color: rgb(255 255 255 / 0.3);
  }
  .bt-drawer-foot {
    padding: 8px 16px 10px;
    border-top: 1px solid var(--border-subtle);
    background: rgb(255 255 255 / 0.015);
    color: var(--text-3);
    font: 450 11.5px / 1.4 var(--face-ui);
  }

  @media (max-width: 960px) {
    .fields {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    }
    .fields .btn {
      grid-column: 1 / -1;
      justify-self: end;
    }
  }
  @media (forced-colors: active) {
    .quick,
    .builtin,
    .was,
    .bt-heard-chip,
    .bt-cat-pill.active {
      border: 1px solid CanvasText;
    }
  }
</style>
