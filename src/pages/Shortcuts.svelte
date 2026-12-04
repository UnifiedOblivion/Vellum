<script lang="ts">
  import { onDestroy } from "svelte";
  import { store } from "../lib/store.svelte";
  import { capture, ACTIONS, ACTION_LABEL } from "../lib/capture.svelte";
  import { DEFAULTS, sameChord, type ActionId } from "../lib/keyboard";
  import Icon from "../components/Icon.svelte";
  import Switch from "../components/Switch.svelte";
  import Keys, { TONE } from "../components/Keys.svelte";
  import ActionGlyph from "../components/ActionGlyph.svelte";
  import BindCard from "../components/BindCard.svelte";
  import PageActions from "../components/PageActions.svelte";
  import VisualKeyboard, { type Binding } from "../components/VisualKeyboard.svelte";

  const s = $derived(store.settings!);
  const ROWS: { id: ActionId; blurb: string }[] = [
    { id: "dictateHotkey", blurb: "Hold, speak, release. Cleaned text inserts at your cursor." },
    { id: "handsFreeHotkey", blurb: "Press once to start dictating, and again (or press Dictate) to finish." },
    { id: "commandHotkey", blurb: "Select text, hold, and say how to edit it. With nothing selected, writes at the cursor." },
    { id: "askHotkey", blurb: "Hold and speak a request, or circle anything on screen. Press again within a minute to follow up." },
    { id: "pasteLastHotkey", blurb: "Insert your most recent dictation at the cursor again." },
  ];
  let focus = $state<ActionId>("dictateHotkey");
  const bindings = $derived<Binding[]>(ACTIONS.map((id) => ({ id, label: ACTION_LABEL[id], keys: s[id].keys, tone: TONE[id] })));
  const allDefault = $derived(ACTIONS.every((a) => sameChord(s[a].keys, DEFAULTS[a])));
  const held = $derived(capture.held.length ? capture.held : capture.problem ? capture.chord : []);
  /** While Dictate is held, adding keys grows it into another shortcut and the recording carries
   *  on in that mode with what you have said (hotkey.rs, pipeline.rs: the chord "grows"). Built
   *  from your own bindings, so a rebound shortcut reads right: only a shortcut that is Dictate
   *  plus more keys can be reached this way. */
  const GROWS: { id: ActionId; what: string }[] = [
    { id: "commandHotkey", what: "Switch to Edit mode, keeping what you have said." },
    { id: "askHotkey", what: "Switch to Ask, keeping what you have said." },
    { id: "handsFreeHotkey", what: "Keep dictating hands-free, so you can let go of the keys." },
  ];
  const grows = $derived(
    GROWS.map((g) => {
      const base = s.dictateHotkey.keys;
      const keys = s[g.id].keys;
      const extra = keys.filter((k) => !base.includes(k));
      return { ...g, extra: base.every((k) => keys.includes(k)) && extra.length ? extra : null };
    }).filter((g) => g.extra),
  );
  const dictateChord = $derived(s.dictateHotkey.keys.join("+"));

  function resetAll() {
    if (capture.action) capture.cancel();
    store.update((st) => {
      for (const a of ACTIONS) st[a] = { keys: [...DEFAULTS[a]] };
    });
  }
  onDestroy(() => {
    if (capture.action) capture.cancel();
  });
</script>

<PageActions>
  <button class="btn sm" onclick={resetAll} disabled={allDefault} title="Reset all shortcuts" data-tip-desc="Restore all shortcuts to their default keys.">
    <Icon name="retry" size={14} />Reset all
  </button>
</PageActions>

<p class="lede page-lede">Shortcuts work across all Windows apps. Hover a card to highlight its keys, or select Change to record a new combination.</p>

<!-- The keyboard spans the same width as the cards under it; the cards are its legend. -->
<div class="kb-dock">
  <VisualKeyboard
    {bindings}
    size="compact"
    focus={capture.action ?? focus}
    {held}
    capturing={capture.action}
    conflict={!!capture.problem && !capture.held.length}
    saved={capture.savedAt}
    onpick={(a) => (focus = a)}
  />
</div>

<div class="grid" aria-label="Shortcuts">
  {#each ROWS as r (r.id)}
    <BindCard action={r.id} blurb={r.blurb} focused={(capture.action ?? focus) === r.id} onfocus={(a) => (focus = a)} />
  {/each}
  <!-- The sixth cell is a setting, built like its neighbours: a well, a name, a foot bar. -->
  <div class="tap" class:on={s.doubleTapHandsFree}>
    <div class="tap-top">
      <span class="tap-well lit-well" aria-hidden="true"><ActionGlyph action="handsfree" size={18} /></span>
      <div class="tap-what">
        <div class="tap-name">Double-tap for hands-free</div>
        <div class="tap-blurb">Tap your Dictate shortcut twice quickly to record hands-free.</div>
      </div>
    </div>
    <div class="tap-foot">
      <span class="twice" aria-hidden="true"><Keys keys={s.dictateHotkey.keys} tone="dictate" plus /><span class="x num">×2</span></span>
      <Switch label="Double-tap for hands-free" bind:checked={s.doubleTapHandsFree} onchange={() => store.persist()} />
    </div>
  </div>
</div>

<h2 class="group-title">During dictation</h2>
<div class="rows cheats">
  <div class="cheat"><span class="trigger"><Keys keys={["Esc"]} size="sm" /></span><span>Cancel recording. Nothing is inserted or sent.</span></div>
  {#each grows as g (g.id)}
    <div class="cheat"><span class="trigger">Add <Keys keys={g.extra ?? []} size="sm" tone={TONE[g.id]} /></span><span>{g.what}</span></div>
  {/each}
  <div class="cheat"><span class="trigger">Release</span><span>Finish recording and insert text where your cursor was when you started.</span></div>
  <div class="cheat"><span class="trigger">Quick tap</span><span>Ignored, so an accidental keypress does not send a blank recording.</span></div>
  <div class="cheat"><span class="trigger">Combined with another key</span><span>Holding {dictateChord} and pressing D (or another key) cancels quietly so Windows shortcuts still work.</span></div>
</div>

<style>
  /* The keys a touch taller than the compact board's own, so at this width a key keeps the
     proportions of a real one instead of stretching flat. */
  .kb-dock :global(.kb.compact) {
    --h: clamp(27px, 4.4vh, 38px);
    --fh: clamp(22px, 3.4vh, 29px);
  }
  /* Two columns: every card has room for a three-key chord and both buttons on one line. */
  .grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
    margin-top: 14px;
  }

  /* the double-tap setting, as a binding card's twin */
  .tap {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
    padding: 14px 16px 0;
    border-radius: var(--r-lg);
    background: var(--bg-folio);
    border: 1px solid var(--border);
    border-top-color: var(--border-lit);
  }
  .tap-top {
    display: flex;
    gap: 12px;
    align-items: flex-start;
  }
  .tap-well {
    width: 36px;
    height: 36px;
    border-radius: 11px;
  }
  .tap-what {
    min-width: 0;
    flex: 1;
    padding-top: 1px;
  }
  .tap-name {
    font: 600 var(--t-md) / 1.3 var(--face-ui);
    letter-spacing: -0.01em;
    color: var(--text);
  }
  .tap-blurb {
    margin-top: 2px;
    color: var(--text-3);
    font: 450 12.5px / 1.45 var(--face-ui);
    text-wrap: pretty;
  }
  .tap-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin: auto -16px 0;
    padding: 9px 16px;
    min-height: 47px;
    border-top: 1px solid var(--border-subtle);
  }
  .twice {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    opacity: 0.5;
    transition: opacity var(--dur-std) var(--ease-std);
  }
  .tap.on .twice {
    opacity: 1;
  }
  .x {
    color: var(--text-3);
    font: 600 var(--t-xs) / 1 var(--face-ui);
  }

  /* While you're dictating: a compact two-column reference, the trigger then what it does. */
  .cheats {
    display: grid;
  }
  .cheat {
    display: grid;
    grid-template-columns: 170px minmax(0, 1fr);
    gap: 16px;
    align-items: center;
    min-height: 40px;
    padding: 9px 16px;
    border-top: 1px solid var(--border-subtle);
    color: var(--text-2);
    font-size: 12.5px;
    line-height: 1.45;
  }
  .cheat:first-child {
    border-top: 0;
  }
  .trigger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--text);
    font-weight: 550;
  }
  .group-title {
    margin-top: 26px;
  }
  @media (max-width: 960px) {
    .cheat {
      grid-template-columns: 1fr;
      gap: 4px;
    }
  }
</style>
