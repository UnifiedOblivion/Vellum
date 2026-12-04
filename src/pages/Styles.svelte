<script lang="ts">
  import { store } from "../lib/store.svelte";
  import { uid, type AppStyle } from "../lib/api";
  import CleanupEditor from "../components/CleanupEditor.svelte";
  import Switch from "../components/Switch.svelte";
  import Icon from "../components/Icon.svelte";
  import PageActions from "../components/PageActions.svelte";
  import { removed } from "../lib/undo";
  import { plate } from "../lib/plate";
  import { row } from "../lib/drawer";

  const s = $derived(store.settings!);
  /** The style open in the editor: "default", or an app style's id. */
  let open = $state<string>("default");

  /** Deleting a style is done at once (its apps fall back to the default style) and can be
   *  undone from the toast: the style goes back where it was, and opens again. */
  function deleteStyle(id: string) {
    const at = s.appStyles.findIndex((y) => y.id === id);
    if (at < 0) return;
    const kept = $state.snapshot(s.appStyles[at]) as AppStyle;
    store.update((x) => (x.appStyles = x.appStyles.filter((y) => y.id !== id)));
    if (open === id) open = "default";
    removed(`Deleted “${kept.name || "Untitled style"}”`, () => {
      store.update((x) => {
        if (!x.appStyles.some((y) => y.id === kept.id)) x.appStyles.splice(Math.min(at, x.appStyles.length), 0, kept);
      });
      open = kept.id;
    });
  }
  let newProc = $state<Record<string, string>>({});
  const persist = () => store.persist();

  const levelName: Record<string, string> = { raw: "Raw", light: "Light", standard: "Standard", polished: "Polished" };
  // A deleted style that was open falls back to the default.
  $effect(() => {
    if (open !== "default" && !s.appStyles.some((x) => x.id === open)) open = "default";
  });

  function addStyle() {
    const id = uid();
    store.update((st) =>
      st.appStyles.push({ id, name: "New style", processes: [], enabled: true, cleanup: structuredClone($state.snapshot(st.cleanup)) } as AppStyle),
    );
    open = id;
  }
  function addProcess(style: AppStyle) {
    let p = (newProc[style.id] ?? "").trim().toLowerCase();
    if (!p) return;
    if (!p.endsWith(".exe")) p += ".exe";
    if (!style.processes.includes(p)) style.processes.push(p);
    newProc[style.id] = "";
    persist();
  }
  const apps = (st: AppStyle) => (st.processes.length ? `${st.processes.length} ${st.processes.length === 1 ? "app" : "apps"}` : "No apps yet");

  /** Up and down move through the list, as in any list of choices. */
  let listEl = $state<HTMLElement>();
  function listKey(e: KeyboardEvent) {
    const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (!step || !(e.target as HTMLElement).matches(".pick")) return;
    e.preventDefault();
    const picks = [...(listEl?.querySelectorAll<HTMLButtonElement>(".pick") ?? [])];
    const next = picks[picks.indexOf(e.target as HTMLButtonElement) + step];
    next?.focus();
    next?.click();
  }
</script>

<PageActions>
  <button class="btn sm" onclick={addStyle} title="New app style" data-tip-desc="Create a separate cleanup style for specific apps, such as terminals or chat."
    ><Icon name="plus" size={14} />New app style</button
  >
</PageActions>

<p class="lede page-lede">
  Control how Vellum cleans up your dictation. The default style applies everywhere; app styles override it inside the apps you list.
</p>

<div class="split">
  <!-- The styles, master: one flat list in the rail's own language. -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <nav class="list" aria-label="Styles" bind:this={listEl} onkeydown={listKey} use:plate={{ selector: ".st.on", key: `${open}|${s.appStyles.map((x) => x.id).join()}` }}>
    <div class="st" class:on={open === "default"}>
      <button class="pick" aria-current={open === "default" ? "true" : undefined} onclick={() => (open = "default")}>
        <span class="st-name">Default</span>
        <span class="st-sub">Every app<span class="dot" aria-hidden="true">·</span>{levelName[s.cleanup.level]}</span>
      </button>
    </div>

    <div class="list-head">
      <span>App styles</span>
      {#if s.appStyles.length}<span class="n num">{s.appStyles.length}</span>{/if}
    </div>
    {#each s.appStyles as st (st.id)}
      <div class="st" class:on={open === st.id} class:disabled={!st.enabled} transition:row>
        <button class="pick" aria-current={open === st.id ? "true" : undefined} onclick={() => (open = st.id)} title={st.processes.length ? st.processes.join(", ") : undefined}>
          <span class="st-name">{st.name || "Untitled style"}</span>
          <span class="st-sub">{apps(st)}<span class="dot" aria-hidden="true">·</span>{st.enabled ? levelName[st.cleanup.level] : "Off"}</span>
        </button>
      </div>
    {:else}
      <p class="no-apps">No app styles yet. Add one to use a different cleanup level in specific apps, such as Light in a terminal.</p>
    {/each}
  </nav>

  <!-- The style, detail: flat on the canvas. The proof sheet, then (for an app style) its name
       and apps, then the controls. -->
  <section class="detail" aria-label="Style settings">
    {#if open === "default"}
      <div class="detail-head">
        <div>
          <h2 class="h-section">Default</h2>
          <p class="detail-sub">Applies to any app without an app style</p>
        </div>
      </div>
      <CleanupEditor bind:value={s.cleanup} onchange={persist} />
    {:else}
      {#each s.appStyles as st (st.id)}
        {#if st.id === open}
          <div class="detail-head">
            <div>
              <h2 class="h-section">{st.name || "Untitled style"}{#if !st.enabled}<span class="off-tag">Off</span>{/if}</h2>
              <p class="detail-sub">{st.processes.length ? st.processes.map((p) => p.replace(/\.exe$/, "")).join(", ") : "No apps yet"}</p>
            </div>
            <!-- The style's own switch lives here, beside Delete, not in the narrow list; the list
                 row says "Off" when it is off. -->
            <div class="head-acts">
              <span class="use">
                <span class="use-k" aria-hidden="true">Use this style</span>
                <Switch label="Enable {st.name || 'this'} style" bind:checked={st.enabled} onchange={persist} />
              </span>
              <button class="btn sm quiet danger" onclick={() => deleteStyle(st.id)} data-tip-desc="Apps assigned to this style revert to your default style. You can undo this for 6 seconds."
                ><Icon name="trash" size={14} />Delete</button
              >
            </div>
          </div>
          <CleanupEditor bind:value={st.cleanup} onchange={persist} compact>
            <!-- Where this style applies: its name and the apps that switch to it. -->
            <div class="rows target">
              <div class="row">
                <div class="row-label">Name</div>
                <div class="row-control"><input class="input name-in" bind:value={st.name} oninput={persist} aria-label="Style name" /></div>
              </div>
              <div class="row stack">
                <div>
                  <div class="row-label">Apps</div>
                  <div class="row-help">Executable names from Task Manager › Details (for example, slack.exe).</div>
                </div>
                <div class="procs">
                  {#each st.processes as p}
                    <span class="proc">
                      {p}
                      <button
                        aria-label="Remove {p}"
                        title="Remove {p}"
                        onclick={() => {
                          st.processes = st.processes.filter((x) => x !== p);
                          persist();
                        }}><Icon name="x" size={11} /></button
                      >
                    </span>
                  {/each}
                  <form
                    class="proc-add"
                    onsubmit={(e) => {
                      e.preventDefault();
                      addProcess(st);
                    }}
                  >
                    <input class="input sm" placeholder="app.exe" bind:value={newProc[st.id]} aria-label="Add app" spellcheck="false" />
                    <button class="btn sm" type="submit">Add</button>
                  </form>
                </div>
              </div>
            </div>
          </CleanupEditor>
        {/if}
      {/each}
    {/if}
  </section>
</div>

<style>
  /* Master and detail side by side; the list stays in view while the editor scrolls. */
  .split {
    display: grid;
    grid-template-columns: 208px minmax(0, 1fr);
    gap: 28px;
    align-items: start;
  }

  /* ---------- the list: the main rail's rows, two lines tall ---------- */
  .list {
    position: sticky;
    top: 12px;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .st {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-right: 10px;
    border-radius: var(--r-md);
    transition: background var(--dur-fast) var(--ease-std);
  }
  .st:hover {
    background: var(--rail-row-hover);
  }
  /* The chosen style's fill is the plate behind it (lib/plate.ts), which slides between rows. */
  .st.on,
  .st.on:hover {
    background: transparent;
  }
  @media (forced-colors: active) {
    .st.on {
      outline: 1px solid Highlight;
    }
  }
  .pick {
    appearance: none;
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 8px 4px 8px 10px;
    border: 0;
    border-radius: var(--r-md);
    background: transparent;
    color: var(--text-2);
    text-align: left;
    cursor: pointer;
  }
  .pick:focus-visible {
    outline-offset: -2px;
  }
  .st-name {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font: 500 var(--t-sm) / 1.2 var(--face-ui);
    letter-spacing: -0.005em;
    transition: color var(--dur-fast) var(--ease-std);
  }
  .st:hover .st-name,
  .st.on .st-name {
    color: var(--text);
  }
  .st.on .st-name {
    font-weight: 600;
  }
  .st-sub {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    color: var(--text-3);
    font: 500 var(--t-2xs) / 1.2 var(--face-ui);
  }
  .dot {
    margin: 0 5px;
    color: var(--text-4);
  }
  .st.disabled .st-name {
    color: var(--text-3);
  }
  .list-head {
    display: flex;
    align-items: center;
    gap: 7px;
    margin: 14px 0 4px;
    padding: 12px 10px 0;
    border-top: 1px solid var(--border-subtle);
    color: var(--text-3);
    font: 500 var(--t-2xs) / 1.2 var(--face-ui);
  }
  .list-head .n {
    color: var(--text-4);
  }
  .no-apps {
    margin: 2px 0 0;
    padding: 4px 10px;
    color: var(--text-3);
    font-size: var(--t-xs);
    line-height: 1.5;
  }

  /* ---------- the detail ---------- */
  .detail {
    min-width: 0;
  }
  /* A style arrives the way a page does (a 140ms fade and a 3px rise, once) as the plate in the
     list reaches it, so choosing a style reads as one move from the list to its editor. */
  .detail-head,
  .detail > :global(.editor) {
    animation: style-in 140ms var(--ease-out) backwards;
  }
  @keyframes style-in {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }
  .detail-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 14px;
  }
  .detail-head .h-section {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .detail-sub {
    margin: 3px 0 0;
    color: var(--text-3);
    font-size: var(--t-xs);
  }
  /* the name keeps at least 220px; on a narrow detail the switch and Delete wrap under it */
  .detail-head {
    flex-wrap: wrap;
    row-gap: 10px;
  }
  .detail-head > div:first-child {
    flex: 1 1 220px;
    min-width: 0;
  }
  .head-acts {
    display: flex;
    align-items: center;
    gap: 14px;
    flex: none;
    margin-left: auto;
  }
  .use {
    display: inline-flex;
    align-items: center;
    gap: 9px;
    padding-right: 14px;
    border-right: 1px solid var(--border-subtle);
  }
  .use-k {
    color: var(--text-2);
    font: 500 var(--t-xs) / 1 var(--face-ui);
  }
  .off-tag {
    height: 18px;
    display: inline-flex;
    align-items: center;
    padding: 0 6px;
    border-radius: var(--r-xs);
    background: rgb(255 255 255 / 0.05);
    color: var(--text-3);
    font: 500 10.5px / 1 var(--face-ui);
    letter-spacing: 0;
  }

  /* an app style's name and apps */
  .name-in {
    width: 240px;
  }
  .procs {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
  }
  .proc {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    height: 26px;
    padding: 0 3px 0 9px;
    border-radius: var(--r-sm);
    background: rgb(255 255 255 / 0.04);
    border: 1px solid var(--border-subtle);
    color: var(--text);
    font: 500 12px / 1 var(--face-mono);
  }
  .proc button {
    appearance: none;
    border: 0;
    background: transparent;
    color: var(--text-3);
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border-radius: var(--r-xs);
    cursor: pointer;
    transition:
      background var(--dur-fast),
      color var(--dur-fast);
  }
  .proc button:hover {
    background: rgb(255 255 255 / 0.07);
    color: var(--text);
  }
  .proc-add {
    display: flex;
    gap: 6px;
  }
  .proc-add .input {
    width: 140px;
    font-family: var(--face-mono);
    font-size: 12px;
  }

  @media (max-width: 960px) {
    .split {
      grid-template-columns: 176px minmax(0, 1fr);
      gap: 20px;
    }
  }
</style>
