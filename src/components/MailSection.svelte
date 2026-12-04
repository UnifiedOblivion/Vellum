<script lang="ts">
  import { onMount } from "svelte";
  import { drawer, row } from "../lib/drawer";
  import { api, on, type MailAccount, type MailSecurity, type MailStatus, type Settings } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import { mailPreset, mailPresets, slug, type MailPreset } from "../lib/connectors";
  import type { IconName } from "../lib/icons";
  import Switch from "./Switch.svelte";
  import Icon from "./Icon.svelte";
  import Loader from "./Loader.svelte";
  import Confirm from "./Confirm.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import BrandTile from "./BrandTile.svelte";
  import { toast } from "../lib/toast.svelte";

  let { query = "" }: { query?: string } = $props();

  const s = $derived(store.settings!);
  const accounts = $derived(s.mailAccounts ?? []);

  let statuses = $state<Record<string, MailStatus>>({});
  let busy = $state<Set<string>>(new Set());
  let open = $state<string | null>(null);
  let removing = $state<MailAccount | null>(null);
  let confirmRemove = $state(false);

  // Per-open-drawer form drafts (kept local so editing doesn't trigger premature saves, and
  // passwords never enter Settings state or settings.json).
  let dName = $state("");
  let dEmail = $state("");
  let dUsername = $state("");
  let dPassword = $state("");
  let dImapHost = $state("");
  let dImapPort = $state(993);
  let dImapSec = $state<MailSecurity>("tls");
  let dSmtpHost = $state("");
  let dSmtpPort = $state(465);
  let dSmtpSec = $state<MailSecurity>("tls");

  const setBusy = (id: string, on: boolean) => {
    const next = new Set(busy);
    if (on) next.add(id);
    else next.delete(id);
    busy = next;
  };

  function hydrateDraft(a: MailAccount) {
    dName = a.name;
    dEmail = a.email;
    dUsername = a.username;
    dPassword = "";
    dImapHost = a.imapHost;
    dImapPort = a.imapPort;
    dImapSec = a.imapSecurity;
    dSmtpHost = a.smtpHost;
    dSmtpPort = a.smtpPort;
    dSmtpSec = a.smtpSecurity;
  }

  function openAccount(a: MailAccount) {
    if (open === a.id) {
      open = null;
      dPassword = "";
      return;
    }
    hydrateDraft(a);
    open = a.id;
  }

  // A password typed for one account never carries over to another.
  $effect(() => {
    void open;
    dPassword = "";
  });

  const matchingPresets = $derived(
    mailPresets.filter((p) => !query.trim() || `${p.name} ${p.blurb} mail email imap smtp`.toLowerCase().includes(query.trim().toLowerCase())),
  );

  const countForPreset = (presetId: MailAccount["preset"]) => accounts.filter((a) => a.preset === presetId).length;

  onMount(() => {
    api.mailStatuses().then((list) => (statuses = Object.fromEntries(list.map((x) => [x.id, x]))));
    const off = on<MailStatus[]>("vellum://mail", (list) => (statuses = Object.fromEntries(list.map((x) => [x.id, x]))));
    return () => {
      off.then((f) => f());
    };
  });

  async function saveNow() {
    await api.saveSettings($state.snapshot(store.settings) as Settings);
  }

  async function addPreset(p: MailPreset) {
    const existing = new Set(accounts.map((a) => a.id));
    let id = slug(p.id);
    let n = 2;
    while (existing.has(id)) {
      id = `${slug(p.id)}-${n++}`;
    }
    const existingSame = countForPreset(p.id);
    const name = existingSame > 0 ? `${p.name} ${existingSame + 1}` : p.name;
    const acct: MailAccount = {
      id,
      name,
      preset: p.id,
      email: "",
      username: "",
      imapHost: p.imapHost,
      imapPort: p.imapPort,
      imapSecurity: p.imapSecurity,
      smtpHost: p.smtpHost,
      smtpPort: p.smtpPort,
      smtpSecurity: p.smtpSecurity,
      enabled: true,
    };
    s.mailAccounts = [...accounts, acct];
    await saveNow();
    const list = await api.mailStatuses().catch(() => null);
    if (list) statuses = Object.fromEntries(list.map((x) => [x.id, x]));
    hydrateDraft(acct);
    open = acct.id;
  }

  function hasDraftChanges(a: MailAccount): boolean {
    if (open !== a.id) return false;
    return (
      dPassword.trim().length > 0 ||
      dName.trim() !== a.name ||
      dEmail.trim() !== a.email ||
      dUsername.trim() !== a.username ||
      dImapHost.trim() !== a.imapHost ||
      Number(dImapPort) !== a.imapPort ||
      dImapSec !== a.imapSecurity ||
      dSmtpHost.trim() !== a.smtpHost ||
      Number(dSmtpPort) !== a.smtpPort ||
      dSmtpSec !== a.smtpSecurity
    );
  }

  async function persistDraft(a: MailAccount): Promise<MailAccount> {
    const p = mailPreset(a.preset);
    const updated: MailAccount = {
      ...a,
      name: dName.trim() || p.name,
      email: dEmail.trim(),
      username: a.preset === "custom" ? dUsername.trim() : "",
      imapHost: a.preset === "custom" ? dImapHost.trim() : p.imapHost,
      imapPort: a.preset === "custom" || a.preset === "proton" ? Math.max(1, Math.min(65535, Number(dImapPort) || p.imapPort)) : p.imapPort,
      imapSecurity: a.preset === "custom" || a.preset === "proton" ? dImapSec : p.imapSecurity,
      smtpHost: a.preset === "custom" ? dSmtpHost.trim() : p.smtpHost,
      smtpPort: a.preset === "custom" || a.preset === "proton" ? Math.max(1, Math.min(65535, Number(dSmtpPort) || p.smtpPort)) : p.smtpPort,
      smtpSecurity: a.preset === "custom" || a.preset === "proton" ? dSmtpSec : p.smtpSecurity,
    };
    s.mailAccounts = accounts.map((x) => (x.id === a.id ? updated : x));
    await saveNow();
    if (dPassword.trim().length > 0) {
      const st = await api.mailSavePassword(a.id, dPassword);
      statuses = { ...statuses, [st.id]: st };
      dPassword = "";
    } else {
      const list = await api.mailStatuses().catch(() => null);
      if (list) statuses = Object.fromEntries(list.map((x) => [x.id, x]));
    }
    return updated;
  }

  async function saveOnly(a: MailAccount, e: SubmitEvent) {
    e.preventDefault();
    setBusy(a.id, true);
    try {
      const updated = await persistDraft(a);
      toast(`${updated.name} saved`);
    } catch (err) {
      toast(String(err), "error");
    } finally {
      setBusy(a.id, false);
    }
  }

  async function testAccount(a: MailAccount) {
    setBusy(a.id, true);
    try {
      const target = open === a.id ? await persistDraft(a) : a;
      const st = await api.mailTest(target.id);
      statuses = { ...statuses, [st.id]: st };
      if (st.state === "ready") toast(`${target.name} connected — IMAP & SMTP verified`);
      else if (st.state === "signin") toast(st.message || "Enter your password first", "info");
      else toast(st.message || "Connection test failed", "error");
    } catch (err) {
      toast(String(err), "error");
    } finally {
      setBusy(a.id, false);
    }
  }

  async function toggleEnabled(a: MailAccount, enabled: boolean) {
    s.mailAccounts = accounts.map((x) => (x.id === a.id ? { ...x, enabled } : x));
    await saveNow();
    const list = await api.mailStatuses().catch(() => null);
    if (list) statuses = Object.fromEntries(list.map((x) => [x.id, x]));
  }

  async function signOut(a: MailAccount) {
    const st = await api.mailSignOut(a.id);
    statuses = { ...statuses, [st.id]: st };
    toast(`Signed out of ${a.name}`, "info");
  }

  async function remove(a: MailAccount) {
    if (open === a.id) open = null;
    s.mailAccounts = accounts.filter((x) => x.id !== a.id);
    await saveNow();
    toast(`${a.name} removed`, "info");
  }

  const stateOf = (a: MailAccount) => (!a.enabled ? "off" : (statuses[a.id]?.state ?? "signin"));
  const glyph: Record<string, IconName> = { ready: "check", signin: "key", error: "alert", off: "pause" };

  function statusLine(a: MailAccount): string {
    const st = statuses[a.id];
    if (!a.enabled) return "Off";
    if (busy.has(a.id)) return "Testing IMAP & SMTP…";
    if (!st) return "Finish setup to connect";
    if (st.state === "ready") {
      const who = a.email.trim();
      return who ? `Ready · ${who} · 4 tools` : "Ready · 4 tools";
    }
    return st.message || { connecting: "Testing…", signin: "Add a password to connect", error: "Connection failed", off: "Off" }[st.state];
  }

  function menuFor(a: MailAccount): MenuItem[] {
    const st = statuses[a.id];
    const items: MenuItem[] = [{ label: open === a.id ? "Hide details" : "Details", icon: "info", run: () => openAccount(a) }];
    if (a.enabled) items.push({ label: "Test connection", icon: "refresh", run: () => testAccount(a) });
    if (st?.hasPassword) items.push({ label: "Clear password", icon: "x", run: () => signOut(a) });
    items.push("divider", { label: "Remove", icon: "trash", danger: true, run: () => ((removing = a), (confirmRemove = true)) });
    return items;
  }

  const defaultTools = [
    { name: "mail_list", title: "List & search mail", readOnly: true },
    { name: "mail_read", title: "Read message", readOnly: true },
    { name: "mail_send", title: "Send email", readOnly: false },
    { name: "mail_reply", title: "Reply to email", readOnly: false },
  ];
</script>

{#if accounts.length > 0 || matchingPresets.length > 0}
  <section class="mail-block" aria-labelledby="mail-h">
    <h2 class="list-title" id="mail-h">
      Mail{#if accounts.length}<span class="n num">{accounts.length}</span>{/if}
    </h2>

    {#if accounts.length > 0}
      <ul class="folio list mail-list">
        {#each accounts as a (a.id)}
          {@const st = statuses[a.id]}
          {@const p = mailPreset(a.preset)}
          {@const state = busy.has(a.id) ? "connecting" : stateOf(a)}
          <li class="conn" class:expanded={open === a.id} transition:row>
            <div class="conn-row">
              <button class="ident" onclick={() => openAccount(a)} aria-expanded={open === a.id} aria-controls="mail-{a.id}">
                <BrandTile id={a.preset === "custom" ? `mail-${a.id}` : a.preset} name={a.name} size={36} />
                <span class="who">
                  <span class="name">{a.name}<span class="chev" aria-hidden="true"><Icon name="chevron" size={12} /></span></span>
                  <span class="status {state}">
                    {#if state === "connecting"}<Loader />{:else}<Icon name={glyph[state] ?? "info"} size={13} />{/if}
                    <span class="status-text">{statusLine(a)}</span>
                  </span>
                </span>
              </button>
              <div class="ctl">
                {#if a.enabled && st?.state === "error"}
                  <button class="btn sm" disabled={busy.has(a.id)} onclick={() => testAccount(a)}><Icon name="refresh" size={14} />Retry</button>
                {:else if a.enabled && state === "signin" && open !== a.id}
                  <button class="btn sm primary" onclick={() => openAccount(a)}>Set up</button>
                {/if}
                <Switch label={`Use ${a.name}`} checked={a.enabled} onchange={(v) => toggleEnabled(a, v)} />
                <Menu label={`${a.name} options`} items={menuFor(a)} />
              </div>
            </div>

            {#if open === a.id}
              <div class="detail" id="mail-{a.id}" transition:drawer>
                <div class="detail-in">
                  <p class="help-line">
                    {p.help}
                    {#if p.helpUrl && p.helpLink}
                      <button class="link" type="button" onclick={() => api.openUrl(p.helpUrl!)}>{p.helpLink} <Icon name="external" size={12} /></button>
                    {/if}
                  </p>

                  <form class="mail-form" onsubmit={(e) => saveOnly(a, e)}>
                    <div class="grid-2">
                      <label class="m-field">
                        <span class="f-label">Email address</span>
                        <input
                          class="input"
                          type="email"
                          spellcheck="false"
                          autocomplete="off"
                          placeholder={p.emailPlaceholder}
                          bind:value={dEmail}
                          aria-label={`${a.name} email address`}
                        />
                      </label>
                      <label class="m-field">
                        <span class="f-label">{p.passwordLabel}</span>
                        <input
                          class="input"
                          type="password"
                          spellcheck="false"
                          autocomplete="off"
                          placeholder={st?.hasPassword ? "Saved (leave blank to keep)" : p.passwordHint}
                          bind:value={dPassword}
                          aria-label={`${a.name} ${p.passwordLabel.toLowerCase()}`}
                        />
                      </label>
                    </div>

                    {#if a.preset === "proton"}
                      <div class="grid-3">
                        <label class="m-field">
                          <span class="f-label">IMAP port</span>
                          <input class="input mono-in num" type="number" min="1" max="65535" bind:value={dImapPort} aria-label="Proton IMAP port" />
                        </label>
                        <label class="m-field">
                          <span class="f-label">SMTP port</span>
                          <input class="input mono-in num" type="number" min="1" max="65535" bind:value={dSmtpPort} aria-label="Proton SMTP port" />
                        </label>
                        <label class="m-field">
                          <span class="f-label">Security</span>
                          <select
                            class="select"
                            value={dImapSec}
                            onchange={(e) => {
                              const v = (e.currentTarget as HTMLSelectElement).value as MailSecurity;
                              dImapSec = v;
                              dSmtpSec = v;
                            }}
                            aria-label="Proton Bridge security"
                          >
                            <option value="starttls">STARTTLS (default)</option>
                            <option value="tls">TLS / SSL</option>
                          </select>
                        </label>
                      </div>
                    {/if}

                    {#if a.preset === "custom"}
                      <div class="grid-2">
                        <label class="m-field">
                          <span class="f-label">Account name</span>
                          <input class="input" type="text" placeholder="e.g. Work mail" bind:value={dName} aria-label="Mail account name" />
                        </label>
                        <label class="m-field">
                          <span class="f-label">Login username <span class="opt">(optional)</span></span>
                          <input class="input" type="text" spellcheck="false" autocomplete="off" placeholder="Same as email address" bind:value={dUsername} aria-label="Mail login username" />
                        </label>
                      </div>
                      <div class="grid-server">
                        <label class="m-field">
                          <span class="f-label">IMAP host</span>
                          <input class="input mono-in" type="text" spellcheck="false" placeholder="imap.example.com" bind:value={dImapHost} aria-label="IMAP host" />
                        </label>
                        <label class="m-field">
                          <span class="f-label">Port</span>
                          <input class="input mono-in num" type="number" min="1" max="65535" bind:value={dImapPort} aria-label="IMAP port" />
                        </label>
                        <label class="m-field">
                          <span class="f-label">Security</span>
                          <select class="select" bind:value={dImapSec} aria-label="IMAP security">
                            <option value="tls">TLS</option>
                            <option value="starttls">STARTTLS</option>
                          </select>
                        </label>
                      </div>
                      <div class="grid-server">
                        <label class="m-field">
                          <span class="f-label">SMTP host</span>
                          <input class="input mono-in" type="text" spellcheck="false" placeholder="smtp.example.com" bind:value={dSmtpHost} aria-label="SMTP host" />
                        </label>
                        <label class="m-field">
                          <span class="f-label">Port</span>
                          <input class="input mono-in num" type="number" min="1" max="65535" bind:value={dSmtpPort} aria-label="SMTP port" />
                        </label>
                        <label class="m-field">
                          <span class="f-label">Security</span>
                          <select class="select" bind:value={dSmtpSec} aria-label="SMTP security">
                            <option value="tls">TLS</option>
                            <option value="starttls">STARTTLS</option>
                          </select>
                        </label>
                      </div>
                    {:else if accounts.length > 1}
                      <label class="m-field label-narrow">
                        <span class="f-label">Account name</span>
                        <input class="input" type="text" placeholder={p.name} bind:value={dName} aria-label="Mail account name" />
                      </label>
                    {/if}

                    <div class="actions">
                      <button class="btn primary" type="button" disabled={busy.has(a.id)} onclick={() => testAccount(a)}>
                        {#if busy.has(a.id)}<Loader />Testing…{:else}Test connection{/if}
                      </button>
                      <button class="btn" type="submit" disabled={busy.has(a.id) || !hasDraftChanges(a)}>Save</button>
                      <span class="dpapi-note"><Icon name="lock" size={12} />Password encrypted to your Windows account</span>
                    </div>
                  </form>

                  <p class="confirm-note">
                    <Icon name="shield" size={13} />
                    <span>Reading never asks. Sending and replying always ask you to confirm recipients, subject, and body first.</span>
                  </p>

                  <ul class="tools" aria-label={`${a.name} tools`}>
                    {#each st?.tools?.length ? st.tools : defaultTools as t (t.name)}
                      <li class:writes={!t.readOnly} title={t.readOnly ? `${t.name} · read-only` : `${t.name} · always asks first`}>
                        <Icon name={t.readOnly ? "eye" : "pencil"} size={12} />{t.title}
                      </li>
                    {/each}
                  </ul>

                  <p class="where">
                    <Icon name="plug" size={12} />
                    <span class="selectable">
                      IMAP {dImapHost || "—"}:{dImapPort} ({dImapSec.toUpperCase()}) · SMTP {dSmtpHost || "—"}:{dSmtpPort} ({dSmtpSec.toUpperCase()})
                    </span>
                  </p>
                </div>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}

    {#if matchingPresets.length > 0}
      <div class="folio gallery-card" class:with-above={accounts.length > 0}>
        <ul class="gallery">
          {#each matchingPresets as p (p.id)}
            {@const addedCount = countForPreset(p.id)}
            <li class="g-row">
              <BrandTile id={p.id === "custom" ? "other-mail" : p.id} name={p.name} size={36} />
              <span class="g-text">
                <span class="name">{p.name}</span>
                <span class="blurb">{p.blurb}</span>
              </span>
              <button class="act" onclick={() => addPreset(p)} aria-label={`Add ${p.name}`}>
                {addedCount > 0 ? "Add another" : "Add"}
              </button>
            </li>
          {/each}
        </ul>
      </div>
    {/if}
  </section>
{/if}

<Confirm
  bind:open={confirmRemove}
  title={`Remove ${removing?.name ?? ""}?`}
  body="The assistant will lose access to this mailbox and its saved password will be removed from this PC."
  confirm="Remove"
  onconfirm={async () => {
    if (removing) await remove(removing);
  }}
/>

<style>
  .mail-block {
    margin-bottom: var(--s-6);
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
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow: hidden;
  }
  .with-above {
    margin-top: var(--s-3);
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
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font: 600 var(--t-md) / 1.2 var(--face-ui);
    letter-spacing: -0.01em;
    color: var(--text);
  }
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
  .chev {
    display: inline-grid;
    place-items: center;
    flex: none;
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

  /* ---------- mail setup drawer ---------- */
  .detail {
    background: var(--bg-well);
    border-top: 1px solid var(--border-subtle);
    container-type: inline-size;
  }
  .detail-in {
    padding: 14px 48px 16px 64px;
  }
  @container (max-width: 680px) {
    .detail-in {
      padding: 14px 16px 16px 16px;
    }
  }
  .help-line {
    margin: 0 0 14px;
    font: 450 var(--t-xs) / 1.5 var(--face-ui);
    color: var(--text-2);
    max-width: 74ch;
  }
  .help-line .link {
    margin-left: 6px;
    white-space: nowrap;
  }
  .mail-form {
    display: flex;
    flex-direction: column;
    gap: 12px;
    margin-bottom: 14px;
  }
  .grid-2 {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }
  .grid-3 {
    display: grid;
    grid-template-columns: 120px 120px minmax(0, 1fr);
    gap: 10px;
    max-width: 480px;
  }
  .grid-server {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 96px 132px;
    gap: 10px;
  }
  @container (max-width: 580px) {
    .grid-2,
    .grid-3,
    .grid-server {
      grid-template-columns: 1fr;
      max-width: none;
    }
  }
  .m-field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
  }
  .label-narrow {
    max-width: 300px;
  }
  .f-label {
    font: 550 var(--t-xs) / 1.2 var(--face-ui);
    color: var(--text-2);
  }
  .opt {
    color: var(--text-3);
    font-weight: 450;
  }
  .mono-in {
    font-family: var(--face-mono);
    font-size: var(--t-xs);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    padding-top: 2px;
  }
  .dpapi-note {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-left: 4px;
    font-size: var(--t-xs);
    color: var(--text-3);
  }
  .confirm-note {
    display: flex;
    align-items: center;
    gap: 7px;
    margin: 0 0 12px;
    padding-top: 12px;
    border-top: 1px solid var(--border-subtle);
    font: 450 var(--t-xs) / 1.45 var(--face-ui);
    color: var(--text-3);
  }
  .confirm-note :global(.icon) {
    flex: none;
    color: var(--text-2);
  }
  .tools {
    list-style: none;
    margin: 0 0 12px;
    padding: 0;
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

  /* ---------- presets folio (matches Available MCP gallery exactly) ---------- */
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
  @container (max-width: 640px) {
    .gallery {
      grid-template-columns: 1fr;
    }
    .g-row:nth-child(2) {
      border-top: 1px solid var(--border-subtle);
    }
  }
</style>
