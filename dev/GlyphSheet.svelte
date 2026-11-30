<script lang="ts">
  // Dev-only: every action glyph and page emblem at the sizes they ship at, in their wells and
  // bare, for checking the pixel grid at 100% and 150% (set the browser zoom or DPR).
  import ActionGlyph, { type ActionTone } from "../src/components/ActionGlyph.svelte";
  import ActionWell from "../src/components/ActionWell.svelte";
  import Icon from "../src/components/Icon.svelte";
  import type { IconName } from "../src/lib/icons";

  const TONES: ActionTone[] = ["dictate", "handsfree", "edit", "ask", "paste"];
  const EMBLEMS: IconName[] = ["home", "history", "book", "quill", "spark", "note", "plug", "keyboard", "gear"];
</script>

<main>
  <section>
    <h2>Wells: rest / on / live</h2>
    {#each TONES as t (t)}
      <div class="row">
        <ActionWell tone={t} size={22} glyph={14} />
        <ActionWell tone={t} size={22} glyph={14} on />
        <ActionWell tone={t} size={34} glyph={16} />
        <ActionWell tone={t} size={34} glyph={16} on />
        <ActionWell tone={t} size={34} glyph={16} on live />
        <ActionWell tone={t} size={40} glyph={18} />
        <ActionWell tone={t} size={40} glyph={18} on />
        <span class="bare" style:color="rgb(var(--hue-{t}-rgb))"><ActionGlyph action={t} size={16} /></span>
        <span class="bare mono"><ActionGlyph action={t} size={15} /></span>
        <span class="big"><ActionWell tone={t} size={96} glyph={64} on /></span>
      </div>
    {/each}
  </section>
  <section>
    <h2>Emblems</h2>
    <div class="row">
      {#each EMBLEMS as n (n)}<span class="lit-well emblem"><Icon name={n} size={20} /></span>{/each}
    </div>
  </section>
</main>

<style>
  main {
    padding: 24px;
    display: grid;
    gap: 24px;
    background: var(--bg-canvas);
    min-height: 100vh;
  }
  section {
    padding: 16px;
    border-radius: var(--r-lg);
    background: var(--bg-surface);
    border: 1px solid var(--border);
  }
  /* the app's lit-well material at the old emblem's 40px size */
  .emblem {
    width: 40px;
    height: 40px;
    border-radius: 12px;
  }
  h2 {
    margin: 0 0 12px;
    font: 600 var(--t-md) / 1 var(--face-ui);
    color: var(--text-2);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 18px;
    padding: 6px 0;
  }
  .bare {
    display: grid;
  }
  .mono {
    color: var(--live-pale);
  }
  .big {
    margin-left: auto;
  }
</style>
