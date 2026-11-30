<script lang="ts" module>
  import { api } from "../lib/api";

  // One request per program for the life of the window; every row for that app shares it.
  const icons = new Map<string, Promise<string | null>>();
  function iconFor(process: string): Promise<string | null> {
    let p = icons.get(process);
    if (!p) {
      p = api.appIcon(process).catch(() => null);
      icons.set(process, p);
    }
    return p;
  }
</script>

<script lang="ts">
  import Icon from "./Icon.svelte";

  /** The app a dictation went into: its real icon, then its name. */
  let { app, process = "" }: { app: string; process?: string } = $props();

  let src = $state<string | null>(null);
  $effect(() => {
    src = null;
    if (!process) return;
    let live = true;
    iconFor(process).then((s) => live && (src = s));
    return () => (live = false);
  });
</script>

<span class="badge" title={process || app}>
  <span class="ico" aria-hidden="true">
    {#if src}<img {src} alt="" width="15" height="15" decoding="async" />{:else}<Icon name="window" size={13} />{/if}
  </span>
  <span class="name">{app}</span>
</span>

<style>
  /* Typography, not a capsule: the app's own icon, bare, then its name. */
  .badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    max-width: 220px;
    flex: none;
  }
  .ico {
    width: 15px;
    height: 15px;
    flex: none;
    display: grid;
    place-items: center;
    color: var(--text-3);
  }
  img {
    width: 15px;
    height: 15px;
    border-radius: 3px;
    display: block;
  }
  .name {
    font: 550 var(--t-xs) / 1 var(--face-ui);
    color: var(--text);
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
</style>
