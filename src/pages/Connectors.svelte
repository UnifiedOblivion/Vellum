<script lang="ts" module>
  /** The view last shown in this window, so coming back to Connectors opens where you were. */
  let lastView: "services" | "calendar" = "services";
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import { drawer, row } from "../lib/drawer";
  import { api, on, type Connector, type ConnectorStatus, type Settings } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import { gallery, slug, type GalleryItem } from "../lib/connectors";
  import type { IconName } from "../lib/icons";
  import Switch from "../components/Switch.svelte";
  import Segmented from "../components/Segmented.svelte";
  import Icon from "../components/Icon.svelte";
  import Loader from "../components/Loader.svelte";
  import Confirm from "../components/Confirm.svelte";
  import Modal from "../components/Modal.svelte";
  import Menu, { type MenuItem } from "../components/Menu.svelte";
  import BrandTile from "../components/BrandTile.svelte";
  import PageActions from "../components/PageActions.svelte";
  import CalendarSection from "../components/CalendarSection.svelte";
  import MailSection from "../components/MailSection.svelte";
  import { toast } from "../lib/toast.svelte";

  let { section = null, at = 0 }: { section?: string | null; at?: number } = $props();

  // ---------- two views, switched from the top bar: the services, and the calendar ----------
  // The calendar used to be a Settings section; it is a service the assistant uses, so it lives
  // here now. "calendar" links (the overlay's "Settings → Calendar") open this view.
  type View = "services" | "calendar";
  const VIEWS: { value: View; label: string }[] = [
    { value: "services", label: "Services" },
    { value: "calendar", label: "Calendar" },
  ];
  let view = $state<View>(lastView);
  $effect(() => {
    lastView = view;
  });
  function show(v: View) {
    view = v;
    document.getElementById("page")?.scrollTo({ top: 0 });
  }
  // Asked for by a link, on arrival or while this page is open; `at` tells two asks apart.
  $effect.pre(() => {
    void at;
    if (section === "calendar") view = "calendar";
  });

  const s = $derived(store.settings!);
  let statuses = $state<Record<string, ConnectorStatus>>({});
  let busy = $state<Set<string>>(new Set());
  const setBusy = (id: string, on: boolean) => {
    const next = new Set(busy);
    if (on) next.add(id);
    else next.delete(id);
    busy = next;
  };
  let open = $state<string | null>(null);
  let tokenFor = $state<string | null>(null);
  let token = $state("");
  // A token typed for one connector never carries over to another.
  $effect(() => {
    tokenFor;
    token = "";
  });
  let removing = $state<Connector | null>(null);
  let confirmRemove = $state(false);
  let custom = $state(false);
  let cName = $state("");
  let cKind = $state<"remote" | "local">("remote");
  let cUrl = $state("");
  let cCommand = $state("");
  let cAuth = $state<Connector["auth"]>("oauth");

  let query = $state("");
  let allTools = $state<Set<string>>(new Set());
  const TOOLS_SHOWN = 8;

  const added = $derived(new Set(s.connectors.map((c) => c.id)));
  const available = $derived(
    gallery.filter((g) => !added.has(g.id) && (!query.trim() || `${g.name} ${g.blurb}`.toLowerCase().includes(query.trim().toLowerCase()))),
  );
  const item = (id: string) => gallery.find((g) => g.id === id);
  const customKind = (c: Connector): "" | "remote" | "local" => (item(c.id) ? "" : c.command ? "local" : "remote");

  onMount(() => {
    api.connectorsStatus().then((list) => (statuses = Object.fromEntries(list.map((x) => [x.id, x]))));
    const off = on<ConnectorStatus[]>("vellum://connectors", (list) => (statuses = Object.fromEntries(list.map((x) => [x.id, x]))));
    return () => {
      off.then((f) => f());
    };
  });

  /** Save now, not debounced: sign-in and token calls read the saved list. */
  async function saveNow() {
    await api.saveSettings($state.snapshot(store.settings) as Settings);
  }

  async function add(g: GalleryItem) {
    const c: Connector = { id: g.id, name: g.name, url: g.url, command: "", auth: g.auth, enabled: true, confirmWrites: true };
    s.connectors = [...s.connectors, c];
    await saveNow();
    open = c.id;
    if (c.auth === "oauth") signIn(c);
    else if (c.auth === "token") tokenFor = c.id;
  }

  async function signIn(c: Connector) {
    setBusy(c.id, true);
    try {
      const st = await api.connectorSignIn(c.id);
      if (st.state === "ready") toast(`${c.name} connected`);
    } catch (e) {
      toast(String(e), "error");
    } finally {
      setBusy(c.id, false);
    }
  }

  async function saveToken(c: Connector, e: SubmitEvent) {
    e.preventDefault();
    setBusy(c.id, true);
    try {
      const st = await api.connectorSetToken(c.id, token);
      token = "";
      tokenFor = null;
      if (st.state === "ready") toast(`${c.name} connected`);
      else toast(st.message || "Connection failed", "error");
    } catch (err) {
      toast(String(err), "error");
    } finally {
      setBusy(c.id, false);
    }
  }

  async function reconnect(c: Connector) {
    setBusy(c.id, true);
    try {
      await api.connectorReconnect(c.id);
    } finally {
      setBusy(c.id, false);
    }
  }

  async function remove(c: Connector) {
    s.connectors = s.connectors.filter((x) => x.id !== c.id);
    await saveNow();
    toast(`${c.name} removed`, "info");
  }

  function setField(c: Connector, patch: Partial<Connector>) {
    store.update((st) => {
      st.connectors = st.connectors.map((x) => (x.id === c.id ? { ...x, ...patch } : x));
    });
  }

  async function addCustom(e: SubmitEvent) {
    e.preventDefault();
    let id = slug(cName);
    while (added.has(id)) id += "-2";
    const c: Connector = {
      id,
      name: cName.trim(),
      url: cKind === "remote" ? cUrl.trim() : "",
      command: cKind === "local" ? cCommand.trim() : "",
      auth: cKind === "remote" ? cAuth : "none",
      enabled: true,
      confirmWrites: true,
    };
    s.connectors = [...s.connectors, c];
    await saveNow();
    custom = false;
    cName = cUrl = cCommand = "";
    open = c.id;
    if (c.auth === "oauth") signIn(c);
    else if (c.auth === "token") tokenFor = c.id;
  }

  // Matches the backend: https anywhere, plain http only to this PC.
  const urlOk = (u: string) => {
    try {
      const x = new URL(u.trim());
      return x.protocol === "https:" || (x.protocol === "http:" && ["localhost", "127.0.0.1", "[::1]"].includes(x.hostname));
    } catch {
      return false;
    }
  };
  const customOk = $derived(cName.trim() && (cKind === "remote" ? urlOk(cUrl) : cCommand.trim().length > 0));
  /** Needs the user: a sign-in or token that's missing or no longer works. The backend reports a
      rejected sign-in (401, 403, invalid token) as "signin"; "error" is the server failing (a 503,
      a timeout), which Retry answers, with Sign in and Replace token still in the row's menu. */
  const needsAuth = (c: Connector) => c.enabled && c.auth !== "none" && statuses[c.id]?.state === "signin";

  function line(c: Connector): string {
    const st = statuses[c.id];
    if (!c.enabled) return "Off";
    if (!st) return "Connecting…";
    if (st.state === "signin" && c.auth === "token") return "Add a token to connect";
    return st.message || { ready: "Connected", connecting: "Connecting…", signin: "Sign in to connect", error: "Connection failed", off: "Off" }[st.state];
  }
  const stateOf = (c: Connector) => (!c.enabled ? "off" : (statuses[c.id]?.state ?? "connecting"));
  const glyph: Record<string, IconName> = { ready: "check", signin: "key", error: "alert", off: "pause" };
  function statusLine(c: Connector): string {
    const st = statuses[c.id];
    const n = st?.tools?.length ?? 0;
    // A ready connector's message is already the tool count ("46 tools", or "first 40 of 46").
    if (st?.state === "ready" && c.enabled && n) return `Connected · ${st.message || `${n} tool${n === 1 ? "" : "s"}`}`;
    return line(c);
  }

  function menuFor(c: Connector): MenuItem[] {
    const st = statuses[c.id];
    const items: MenuItem[] = [{ label: open === c.id ? "Hide details" : "Details", icon: "info", run: () => (open = open === c.id ? null : c.id) }];
    if (st?.state === "ready") items.push({ label: "Reconnect", icon: "refresh", run: () => reconnect(c) });
    if (c.auth === "oauth" && st?.state === "error") items.push({ label: "Sign in", icon: "key", run: () => signIn(c) });
    if (c.auth === "token") items.push({ label: "Replace token", icon: "key", run: () => ((tokenFor = c.id), (open = c.id)) });
    if (c.auth !== "none" && st && st.state !== "signin" && st.state !== "off") items.push({ label: "Sign out", icon: "x", run: () => api.connectorSignOut(c.id) });
    items.push("divider", { label: "Remove", icon: "trash", danger: true, run: () => ((removing = c), (confirmRemove = true)) });
    return items;
  }
  const actionFor = (g: GalleryItem) => (g.auth === "oauth" ? "Connect" : g.auth === "token" ? "Add token" : "Add");
</script>

<!-- The top bar: the gallery's filter and the way to add a server that isn't in it. -->
<PageActions crumb={view === "calendar" ? "Calendar" : undefined}>
  <Segmented label="Connectors view" value={view} onchange={show} options={VIEWS} />
  {#if view === "services"}
    <label class="search-field tb-filter">
      <Icon name="search" size={14} />
      <input class="input sm" type="search" placeholder="Filter services" spellcheck="false" bind:value={query} aria-label="Filter services" />
    </label>
    <button class="btn sm custom-btn" onclick={() => (custom = true)} title="Custom server" aria-label="Custom server" data-tip-desc="Add an MCP server by URL or local command."
      ><Icon name="plus" size={14} /><span class="custom-label">Custom server</span></button
    >
  {/if}
</PageActions>

{#if view === "calendar"}
  <div class="cal-view">
    <p class="lede page-lede">Calendar connected to the assistant.</p>
    <CalendarSection />
  </div>
{:else}
<div class="view">
<p class="lede page-lede">
  Give the assistant access to email and external services. Sign in once; sending mail and write actions ask for confirmation first.
  {#if !s.connectors.length && !s.mailAccounts?.length}Connect a mailbox or service below, then use Ask: <q>check my unread Gmail</q> or <q>add milk to my Todoist</q>.{/if}
</p>

<MailSection {query} />

{#if s.connectors.length}
  <section class="block" aria-labelledby="conn-h">
    <h2 class="list-title" id="conn-h">Connected<span class="n num">{s.connectors.length}</span></h2>
    <ul class="folio list">
      {#each s.connectors as c (c.id)}
        {@const st = statuses[c.id]}
        {@const g = item(c.id)}
        {@const state = busy.has(c.id) ? "connecting" : stateOf(c)}
        <li class="conn" class:expanded={open === c.id} transition:row>
          <div class="conn-row">
            <button class="ident" onclick={() => (open = open === c.id ? null : c.id)} aria-expanded={open === c.id} aria-controls="conn-{c.id}">
              <BrandTile id={c.id} name={c.name} custom={customKind(c)} size={36} />
              <span class="who">
                <span class="name">{c.name}<span class="chev" aria-hidden="true"><Icon name="chevron" size={12} /></span></span>
                <span class="status {state}">
                  {#if state === "connecting"}<Loader />{:else}<Icon name={glyph[state] ?? "info"} size={13} />{/if}
                  <span class="status-text">{statusLine(c)}</span>
                </span>
              </span>
            </button>
            <div class="ctl">
              {#if c.enabled && st?.state === "error"}
                <button class="btn sm" disabled={busy.has(c.id)} onclick={() => reconnect(c)}><Icon name="refresh" size={14} />Retry</button>
              {:else if needsAuth(c) && c.auth === "oauth"}
                <button class="btn sm primary" disabled={busy.has(c.id)} onclick={() => signIn(c)}>Sign in</button>
              {:else if needsAuth(c) && c.auth === "token" && tokenFor !== c.id}
                <!-- A token the service turned away comes back as "Sign in again": that one is replaced, not added. -->
                <button class="btn sm primary" onclick={() => { tokenFor = c.id; open = c.id; }}>{st?.message === "Sign in again" ? "New token" : "Add token"}</button>
              {/if}
              <Switch label={`Use ${c.name}`} checked={c.enabled} onchange={(v) => setField(c, { enabled: v })} />
              <Menu label={`${c.name} options`} items={menuFor(c)} />
            </div>
          </div>

          {#if open === c.id}
            <!-- The drawer: a recessed well under the row, its content on the name's column. -->
            <div class="detail" id="conn-{c.id}" transition:drawer>
              <div class="detail-in">
                {#if tokenFor === c.id}
                  <form class="token" onsubmit={(e) => saveToken(c, e)}>
                    <input class="input" type="password" autocomplete="off" spellcheck="false" placeholder={g?.tokenHint ?? "Access token"} bind:value={token} aria-label={`${c.name} token`} />
                    <button class="btn primary" type="submit" disabled={!token.trim() || busy.has(c.id)}>Connect</button>
                    {#if g?.tokenUrl}<button class="link" type="button" onclick={() => api.openUrl(g.tokenUrl!)}>Create token <Icon name="external" size={12} /></button>{/if}
                  </form>
                  <p class="note">Encrypted on this PC and readable only by your Windows account.</p>
                {/if}

                <div class="ask">
                  <div><div class="row-label">Ask before changes</div><div class="row-help">Require confirmation for any tool not marked read-only (creating, editing, sending, or deleting).</div></div>
                  <Switch label="Ask before changes" checked={c.confirmWrites} onchange={(v) => setField(c, { confirmWrites: v })} />
                </div>

                {#if st?.tools?.length}
                  {@const showAll = allTools.has(c.id)}
                  <ul class="tools" aria-label={`${c.name} tools`}>
                    {#each showAll ? st.tools : st.tools.slice(0, TOOLS_SHOWN) as t (t.name)}
                      <li class:writes={!t.readOnly} title={t.readOnly ? `${t.name} · read-only` : `${t.name} · can modify data`}><Icon name={t.readOnly ? "eye" : "pencil"} size={12} />{t.title}</li>
                    {/each}
                    {#if st.tools.length > TOOLS_SHOWN}
                      <li class="more">
                        <button type="button" onclick={() => { const n = new Set(allTools); if (showAll) n.delete(c.id); else n.add(c.id); allTools = n; }}>
                          {showAll ? "Show fewer" : `+${st.tools.length - TOOLS_SHOWN} more`}
                        </button>
                      </li>
                    {/if}
                  </ul>
                {/if}

                <p class="where"><Icon name={c.command ? "terminal" : "plug"} size={12} /><span class="selectable">{c.url || c.command}</span></p>
              </div>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  </section>
{/if}

<section class="block" aria-labelledby="avail-h">
  <h2 class="list-title" id="avail-h">Available<span class="n num">{available.length}</span></h2>
  <div class="folio gallery-card">
    {#if available.length}
      <ul class="gallery">
        {#each available as g (g.id)}
          <li class="g-row">
            <BrandTile id={g.id} name={g.name} size={36} />
            <span class="g-text">
              <span class="name">{g.name}</span>
              <span class="blurb">{g.blurb}</span>
            </span>
            <button class="act" onclick={() => add(g)} aria-label={`${actionFor(g)} ${g.name}`}>{actionFor(g)}</button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="none">{query.trim() ? `No services match "${query.trim()}".` : "All listed services are connected."}</p>
    {/if}
    <div class="g-foot">
      <span>Using another MCP server?</span>
      <button class="btn sm quiet" onclick={() => (custom = true)}><Icon name="plus" size={14} />Add custom server</button>
    </div>
  </div>
</section>
</div>
{/if}

<Modal bind:open={custom} title="Add custom server">
  <form id="custom-form" class="form" onsubmit={addCustom}>
    <label class="field">
      <span class="row-label">Name</span>
      <input class="input" bind:value={cName} placeholder="e.g. Home Assistant" aria-label="Server name" />
    </label>
    <div class="field">
      <span class="row-label">Connection</span>
      <Segmented label="Connection type" bind:value={cKind} options={[{ value: "remote", label: "Remote URL" }, { value: "local", label: "On this PC" }]} />
    </div>
    {#if cKind === "remote"}
      <label class="field">
        <span class="row-label">URL</span>
        <input class="input" bind:value={cUrl} placeholder="https://example.com/mcp" spellcheck="false" aria-label="Server URL" />
      </label>
      <div class="field">
        <span class="row-label">Authentication</span>
        <Segmented label="Authentication" bind:value={cAuth} options={[{ value: "oauth", label: "Browser" }, { value: "token", label: "Token" }, { value: "none", label: "None" }]} />
      </div>
    {:else}
      <label class="field">
        <span class="row-label">Command</span>
        <input class="input mono-in" bind:value={cCommand} spellcheck="false" placeholder="npx -y @modelcontextprotocol/server-filesystem C:\Users\you\Documents" aria-label="Server command" />
        <span class="row-help">Runs locally in the background and communicates over stdio.</span>
      </label>
    {/if}
  </form>
  {#snippet footer()}
    <button class="btn quiet" type="button" onclick={() => (custom = false)}>Cancel</button>
    <button class="btn primary" type="submit" form="custom-form" disabled={!customOk}>Add server</button>
  {/snippet}
</Modal>

<Confirm
  bind:open={confirmRemove}
  title={`Remove ${removing?.name ?? ""}?`}
  body="The assistant will lose access to this service and its saved sign-in will be removed."
  confirm="Remove"
  onconfirm={async () => {
    if (removing) await remove(removing);
  }}
/>

<style>
  /* ---------- the top bar ---------- */
  .tb-filter {
    flex: 0 1 220px;
    width: 220px;
    min-width: 130px;
  }
  /* Under 1200px (the default window is 1120) the button keeps its glyph and drops its words, so
     the filter keeps room for its whole placeholder; a narrower window shortens the filter too. */
  @media (max-width: 1099px) {
    .tb-filter {
      flex-basis: 150px;
      width: 150px;
    }
  }
  @media (min-width: 1100px) and (max-width: 1199px) {
    .tb-filter {
      flex-basis: 196px;
    }
  }
  @media (max-width: 1199px) {
    .custom-btn {
      width: 28px;
      padding: 0;
      justify-content: center;
    }
    .custom-label {
      display: none;
    }
  }
  .lede q {
    color: var(--text);
  }
  /* The calendar reads at the narrower column a form takes, like a Settings section. */
  .cal-view {
    max-width: 740px;
    margin: 0 auto;
  }
  /* A view arrives the way a page does, as the Assistant's views do: a 140ms fade and a 3px rise. */
  .cal-view,
  .view {
    animation: view-in 140ms var(--ease-out) backwards;
  }
  @keyframes view-in {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }

  .block + .block {
    margin-top: var(--s-6);
  }
  /* A list's heading: its name and its count, quiet, above its folio. */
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

  /* ---------- connected: a row per service, its drawer under it ---------- */
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow: hidden;
  }
  .conn + .conn {
    border-top: 1px solid var(--border-subtle);
  }
  .conn-row {
    display: flex;
    align-items: center;
    gap: var(--s-4);
    min-height: 60px;
    padding: 10px 10px 10px 16px;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .conn-row:hover,
  .expanded .conn-row {
    background: rgb(255 255 255 / 0.02);
  }
  .ident {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 12px;
    appearance: none;
    border: 0;
    background: none;
    padding: 0;
    text-align: left;
    color: inherit;
    cursor: pointer;
    border-radius: var(--r-md);
  }
  .ident:focus-visible {
    outline-offset: 4px;
  }
  .who {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }
  .name {
    font: 600 var(--t-md) / 1.2 var(--face-ui);
    letter-spacing: -0.01em;
    color: var(--text);
  }
  /* The state is a drawn glyph and a word: white check when connected, amber key to sign in,
     rose alert when it failed, a pause when it's off. */
  .status {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font: 500 var(--t-xs) / 1.2 var(--face-ui);
    color: var(--text-3);
  }
  .status-text {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .status.ready {
    color: var(--text-2);
  }
  .status.ready :global(.icon) {
    color: var(--ok);
  }
  .status.signin {
    color: var(--warn);
  }
  .status.error {
    color: var(--danger);
  }
  /* The disclosure rides on the name, so it sits in the same place on every row. */
  .name {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .chev {
    display: inline-grid;
    place-items: center;
    flex: none;
    /* text-3 at rest: the name opens a drawer, and the chevron is how you know. */
    color: var(--text-3);
    transition:
      transform var(--dur-std) var(--ease-snap),
      color var(--dur-fast) var(--ease-std);
  }
  .ident:hover .chev {
    color: var(--text);
  }
  .expanded .chev {
    transform: rotate(90deg);
    color: var(--text-2);
  }
  .ctl {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    flex: none;
  }
  .ctl :global(.switch) {
    margin: 0 2px 0 6px;
  }

  .detail {
    background: var(--bg-well);
    border-top: 1px solid var(--border-subtle);
  }
  /* The drawer's content sits on the name's column (16px inset, the 36px tile and its gap), and
     its switch under the row's switch (the menu button, its gap and the row's inset). */
  .detail-in {
    padding: 14px 48px 16px 64px;
  }
  .ask {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-6);
    padding-bottom: 12px;
  }
  .token {
    display: flex;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
  }
  .token .input {
    flex: 1;
    min-width: 220px;
    max-width: 360px;
  }
  .note {
    margin: 6px 0 14px;
    font-size: var(--t-xs);
    color: var(--text-3);
  }
  .tools {
    list-style: none;
    margin: 0 0 12px;
    padding: 12px 0 0;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .tools li {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 22px;
    padding: 0 8px 0 6px;
    border-radius: var(--r-sm);
    background: rgb(255 255 255 / 0.04);
    box-shadow: inset 0 0 0 1px var(--border-subtle);
    color: var(--text-2);
    font: 500 11.5px / 1 var(--face-ui);
  }
  .tools li :global(.icon) {
    color: var(--text-3);
  }
  .tools li.writes :global(.icon) {
    color: var(--text-2);
  }
  .tools .more {
    padding: 0;
    background: none;
    box-shadow: none;
  }
  .tools .more button {
    height: 22px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--r-sm);
    background: none;
    color: var(--text);
    font: 550 11.5px / 1 var(--face-ui);
    cursor: pointer;
    text-decoration: underline;
    text-decoration-color: rgb(255 255 255 / 0.28);
    text-underline-offset: 3px;
  }
  .tools .more button:hover {
    background: rgb(255 255 255 / 0.05);
  }
  .where {
    display: flex;
    align-items: center;
    gap: 7px;
    margin: 0;
    color: var(--text-3);
    font: 450 12px / 1.3 var(--face-mono);
    min-width: 0;
  }
  .where :global(.icon) {
    flex: none;
  }
  .where span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  /* ---------- available: two columns of hairline rows in one folio ---------- */
  .gallery-card {
    padding: 0 16px;
    container-type: inline-size;
    overflow: hidden;
  }
  .gallery {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    column-gap: 28px;
  }
  .g-row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 62px;
    padding: 12px 0;
    border-top: 1px solid var(--border-subtle);
  }
  /* the first row of each column sits on the folio's own top edge */
  .g-row:nth-child(-n + 2) {
    border-top: 0;
  }
  .g-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .g-row .name {
    font-size: var(--t-sm);
  }
  .blurb {
    color: var(--text-3);
    font: 450 var(--t-xs) / 1.4 var(--face-ui);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  /* Connect rests as quiet text with no rim and steps forward with its row (or its own focus): the
     control rim, the raised fill, white text and the lip, so a column of them never reads as a
     wall of buttons. */
  .act {
    appearance: none;
    flex: none;
    height: 26px;
    min-width: 78px;
    padding: 0 10px;
    border-radius: 7px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-3);
    font: 500 12px / 1 var(--face-ui);
    cursor: pointer;
    white-space: nowrap;
    transition:
      background var(--dur-std) var(--ease-std),
      border-color var(--dur-std) var(--ease-std),
      color var(--dur-std) var(--ease-std),
      box-shadow var(--dur-std) var(--ease-std),
      transform var(--dur-fast) var(--ease-std);
  }
  .g-row:hover .act,
  .act:focus-visible {
    background: var(--bg-raised);
    border-color: var(--border-control);
    color: var(--text);
    box-shadow: var(--bevel-top), var(--shadow-control);
  }
  .g-row .act:hover {
    background: var(--bg-pressed);
    border-color: var(--border-strong);
  }
  .g-row .act:active {
    box-shadow: none;
    transform: translateY(0.5px);
  }
  .none {
    margin: 0;
    padding: 20px 0;
    color: var(--text-3);
  }
  .g-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-4);
    margin: 0 -16px;
    padding: 8px 10px 8px 16px;
    border-top: 1px solid var(--border-subtle);
    color: var(--text-3);
    font-size: var(--t-xs);
  }
  /* one column when the folio itself is narrow (a small window or high scaling) */
  @container (max-width: 640px) {
    .gallery {
      grid-template-columns: 1fr;
    }
    .g-row:nth-child(2) {
      border-top: 1px solid var(--border-subtle);
    }
  }

  /* ---------- custom server dialog ---------- */
  .form {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 7px;
    align-items: flex-start;
  }
  .field .input {
    width: 100%;
  }
  .mono-in {
    font-family: var(--face-mono);
    font-size: var(--t-sm);
  }
  @media (forced-colors: active) {
    .act {
      border: 1px solid ButtonText;
    }
    .tools li {
      border: 1px solid CanvasText;
    }
  }
</style>
