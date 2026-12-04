<script lang="ts">
  /** Hosts Vellum's background yes/no prompts (available updates and new default models), reusing
   *  the shared PromptDialog component and never showing more than one at a time. */
  import { onMount } from "svelte";
  import { api, on, type AppPrompt, type ModelInfo, type SpeechModel } from "../lib/api";
  import { updates } from "../lib/update.svelte";
  import { store } from "../lib/store.svelte";
  import { toast } from "../lib/toast.svelte";
  import { renderMarkdown } from "../lib/markdown";
  import { friendlyModelName } from "../lib/model-names";
  import PromptDialog from "./PromptDialog.svelte";
  import Icon from "./Icon.svelte";

  let { paused = false }: { paused?: boolean } = $props();

  let prompt = $state<AppPrompt | null>(null);
  /** Kept during the 120ms close animation so dialog content doesn't vanish mid-fade. */
  let shown = $state<AppPrompt | null>(null);
  let open = $state(false);
  let savingModels = $state(false);

  let sttModels = $state<ModelInfo[]>([]);
  let speechModels = $state<SpeechModel[]>([]);
  let fetchedStt = false;
  let fetchedSpeech = false;

  const withoutOwnTitle = (md: string) => md.replace(/^\s*#{1,6}\s*what['\u{2019}]?s new\s*\n+/iu, "");

  function openNoteLink(e: MouseEvent) {
    const a = (e.target as HTMLElement).closest<HTMLAnchorElement>("a[data-href]");
    if (!a) return;
    e.preventDefault();
    api.openUrl(a.dataset.href!);
  }

  function enrichModelNames(p: AppPrompt) {
    if (p.kind !== "defaultModels") return;
    const needsStt = p.diffs.some((d) => d.slot === "speech" || d.slot === "speechBackup");
    const needsVoice = p.diffs.some((d) => d.slot === "voice");
    if (needsStt && !fetchedStt) {
      fetchedStt = true;
      api
        .listSttModels()
        .then((m) => (sttModels = m))
        .catch(() => {});
    }
    if (needsVoice && !fetchedSpeech) {
      fetchedSpeech = true;
      api
        .speechModels()
        .then((m) => (speechModels = m))
        .catch(() => {});
    }
  }

  function acceptPrompt(p: AppPrompt | null) {
    prompt = p;
    if (p) {
      shown = p;
      enrichModelNames(p);
    }
  }

  $effect(() => {
    open = !!prompt && !paused;
  });

  onMount(() => {
    let unlisten: (() => void) | undefined;
    let alive = true;
    (async () => {
      const u = await on<AppPrompt | null>("vellum://prompt", (p) => {
        if (alive) acceptPrompt(p);
      });
      if (!alive) {
        u();
        return;
      }
      unlisten = u;
      const existing = await api.activePrompt().catch(() => null);
      if (alive && existing && !prompt) acceptPrompt(existing);
    })();
    return () => {
      alive = false;
      unlisten?.();
    };
  });

  const updateBusyLabel = $derived(
    updates.percent == null ? "Downloading…" : updates.percent >= 100 ? "Installing…" : `Downloading ${updates.percent}%`,
  );

  async function onUpdateYes() {
    await updates.install();
    // If we return here, the installer did not take over and updates.install() already showed the
    // error toast. Close the dialog and leave the sidebar Update row so the user can retry.
    prompt = null;
    await api.updatePromptClose().catch(() => {});
  }

  async function onUpdateNo() {
    const version = shown?.kind === "update" ? shown.version : null;
    prompt = null;
    if (version) await api.updatePromptDecline(version).catch(() => {});
  }

  async function onModelsReply(accept: boolean) {
    savingModels = true;
    try {
      await store.flush();
      const updated = await api.modelsPromptReply(accept);
      if (updated) store.settings = updated;
      if (accept) toast("Switched to the new default models", "done");
    } catch (e) {
      toast(String(e), "error");
    } finally {
      savingModels = false;
      prompt = null;
    }
  }

  function handleClosed() {
    if (!prompt) shown = null;
  }
</script>

{#if shown?.kind === "update"}
  <PromptDialog
    bind:open
    title="Vellum {shown.version} is available. Update now?"
    yesLabel="Update now"
    noLabel="Not now"
    busy={updates.installing}
    busyLabel={updateBusyLabel}
    progress={updates.installing ? updates.percent : undefined}
    width={460}
    onyes={onUpdateYes}
    onno={onUpdateNo}
    onclosed={handleClosed}
  >
    <p class="lead num">
      You're on {shown.current}. Vellum closes, installs the update, and reopens in a few seconds. Your settings, history, and notes stay intact.
    </p>
    {#if shown.notes}
      <div class="notes">
        <div class="notes-title">What's new</div>
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="notes-md" onclick={openNoteLink}>{@html renderMarkdown(withoutOwnTitle(shown.notes))}</div>
      </div>
    {/if}
  </PromptDialog>
{:else if shown?.kind === "defaultModels"}
  <PromptDialog
    bind:open
    title="New default models"
    yesLabel="Switch"
    noLabel="Keep mine"
    busy={savingModels}
    busyLabel="Saving…"
    width={500}
    onyes={() => onModelsReply(true)}
    onno={() => onModelsReply(false)}
    onclosed={handleClosed}
  >
    <p class="lead">Vellum has updated its recommended defaults. Switch these settings to the new models?</p>
    <ul class="diffs">
      {#each shown.diffs as d (d.slot)}
        {@const curName = friendlyModelName(d.current, d.slot, sttModels, speechModels)}
        {@const recName = friendlyModelName(d.recommended, d.slot, sttModels, speechModels)}
        <li class="diff-row">
          <span class="diff-slot">{d.label}</span>
          <span class="diff-change">
            <span class="diff-cur" title={d.current || undefined}>{curName}</span>
            <Icon name="arrowRight" size={12} />
            <span class="diff-rec" title={d.recommended}>{recName}</span>
          </span>
        </li>
      {/each}
    </ul>
  </PromptDialog>
{/if}

<style>
  .lead {
    margin: 0;
    color: var(--text-2);
    text-wrap: pretty;
  }
  .notes {
    margin-top: 14px;
    padding: 10px 12px;
    border-radius: var(--r-md);
    border: 1px solid var(--border-subtle);
    background: var(--bg-well);
  }
  .notes-title {
    margin-bottom: 6px;
    color: var(--text-2);
    font: 550 var(--t-xs) / 1.3 var(--face-ui);
  }
  .notes-md {
    max-height: 180px;
    overflow-y: auto;
    color: var(--text-2);
    font-size: var(--t-sm);
    line-height: 1.5;
    user-select: text;
    text-wrap: pretty;
  }
  .notes-md :global(p),
  .notes-md :global(:is(ul, ol)) {
    margin: 0 0 0.55em;
  }
  .notes-md :global(:is(ul, ol)) {
    padding-left: 1.25em;
  }
  .notes-md :global(li) {
    margin: 0.1em 0;
  }
  .notes-md :global(li::marker) {
    color: var(--text-4);
  }
  .notes-md :global(:is(h3, h4, h5)) {
    margin: 0.8em 0 0.25em;
    color: var(--text);
    font: 600 var(--t-sm) / 1.3 var(--face-ui);
  }
  .notes-md :global(:is(h3, h4, h5):first-child) {
    margin-top: 0;
  }
  .notes-md :global(> :last-child) {
    margin-bottom: 0;
  }
  .notes-md :global(strong) {
    color: var(--text);
    font-weight: 600;
  }
  .notes-md :global(code) {
    padding: 1px 5px;
    border-radius: 5px;
    background: var(--bg-surface);
    box-shadow: inset 0 0 0 1px var(--border-subtle);
    font: 400 0.88em / 1.4 var(--face-mono, monospace);
  }
  .notes-md :global(a) {
    color: var(--text);
    text-decoration: underline;
    text-decoration-color: var(--border-strong);
    text-underline-offset: 2px;
  }
  .notes-md :global(a:hover) {
    text-decoration-color: currentColor;
  }

  .diffs {
    list-style: none;
    margin: 14px 0 0;
    padding: 0;
    border-radius: var(--r-md);
    border: 1px solid var(--border-subtle);
    background: var(--bg-well);
    overflow: hidden;
  }
  .diff-row {
    display: grid;
    grid-template-columns: 108px minmax(0, 1fr);
    align-items: center;
    gap: 10px;
    padding: 9px 12px;
    border-top: 1px solid var(--border-subtle);
    font-size: var(--t-xs);
    line-height: 1.4;
  }
  .diff-row:first-child {
    border-top: 0;
  }
  .diff-slot {
    color: var(--text-3);
    font-weight: 550;
  }
  .diff-change {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .diff-change :global(.icon) {
    color: var(--text-4);
    flex: none;
  }
  .diff-cur {
    color: var(--text-3);
    overflow-wrap: anywhere;
  }
  .diff-rec {
    color: var(--text);
    font-weight: 550;
    overflow-wrap: anywhere;
  }
</style>
