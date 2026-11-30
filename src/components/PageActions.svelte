<script lang="ts">
  /** A page's primary control(s), moved into the window's top bar. Renders nothing in place:
   *
   *    <PageActions count={items.length} countLabel="7 dictations">
   *      <button class="btn sm" onclick={add}>New</button>
   *    </PageActions>
   *
   *  The children render at the right of the top bar while the page is open and leave with it.
   *  They are the page's own markup, so the page's scoped styles and state apply to them. */
  import type { Snippet } from "svelte";
  import { topbar } from "../lib/topbar.svelte";

  let {
    children,
    count = null,
    countLabel,
    crumb,
    note,
  }: { children?: Snippet; count?: string | number | null; countLabel?: string; crumb?: string; note?: string } = $props();

  const owner = Symbol("page-actions");
  // Claim again whenever what the page shows changes (the count, the part, the note, the controls).
  $effect(() => {
    topbar.claim({ owner, actions: children, count, countLabel, crumb, note });
  });
  $effect(() => () => topbar.release(owner));
</script>
