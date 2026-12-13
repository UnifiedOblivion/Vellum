<script lang="ts" module>
  /** The section last shown in this window, so coming back to Settings opens where you were. */
  let last = "account";
  /** The speech models from the last visit: shown at once while a fresh list loads every visit. */
  let lastModels: import("../lib/api").ModelInfo[] | null = null;
</script>

<script lang="ts">
  import { onMount, tick } from "svelte";
  import { emit } from "@tauri-apps/api/event";
  import { api, type AppInfo, type ModelInfo } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import Switch from "../components/Switch.svelte";
  import Segmented from "../components/Segmented.svelte";
  import Icon from "../components/Icon.svelte";
  import Loader from "../components/Loader.svelte";
  import Confirm from "../components/Confirm.svelte";
  import ActionGlyph from "../components/ActionGlyph.svelte";
  import VoiceOrb from "../components/VoiceOrb.svelte";
  import PageActions from "../components/PageActions.svelte";
  import AccentPicker from "../components/AccentPicker.svelte";
  import { SECTIONS, SETTINGS, sectionFor, settingWhere, match, cut, type SettingRef } from "../lib/settings-index";
  import { CLEANUP_MODELS, DEFAULT_CLEANUP_MODEL, MEASURED_ON } from "../lib/cleanup-models";
  import { toast } from "../lib/toast.svelte";
  import { applyMotion } from "../lib/motion";
  import { credit, dollars, runway } from "../lib/credit.svelte";
  import { relTime } from "../lib/store.svelte";
  import { updates } from "../lib/update.svelte";
  import { renderMarkdown } from "../lib/markdown";
  import { plate } from "../lib/plate";

  let {
    section = null,
    at = 0,
    find = null,
    onkeychange,
    onopensetting,
  }: {
    section?: string | null;
    at?: number;
    /** A setting to point at once its section is showing (the command palette), by its label. */
    find?: { label: string; at: number } | null;
    onkeychange?: (has: boolean) => void;
    /** Open a setting that lives on another page (Assistant or Connectors). */
    onopensetting?: (section: string, label: string) => void;
  } = $props();

  const s = $derived(store.settings!);
  const save = () => store.persist();

  // account
  let masked = $state<string | null>(null);
  let fromEnv = $state(false);
  let keyInput = $state("");
  let keyBusy = $state(false);
  let keyMsg = $state("");
  let keyOk = $state(false);
  /** The key form behind "Replace key" once a key is saved; always open when there is none. */
  let replacing = $state(false);

  // models / audio / about
  let models = $state<ModelInfo[]>([]);
  let modelsErr = $state("");
  let modelsLoading = $state(true);
  let devices = $state<string[]>([]);
  /** Until the list is in, a saved microphone not in it is only unknown, not unplugged. */
  let devicesLoaded = $state(false);
  let app = $state<AppInfo | null>(null);
  let measuring = $state(false);
  let confirmRemove = $state(false);
  let dgMasked = $state<string | null>(null);
  let dgFromEnv = $state(false);
  let dgOpen = $state(false);
  let dgInput = $state("");
  let dgBusy = $state(false);

  /** One section at a time: the sub-nav switches the right pane, and links into Settings
   *  ("Settings → Account" on the overlay, the dock's credit) land on theirs at once. The list
   *  and its order live in lib/settings-index.ts, with the index that finds a setting. */
  const sections = SECTIONS;
  // Opens on the section asked for, else where you were; later asks go through the effect below.
  const opening = () => sectionFor(section) ?? sectionFor(last) ?? "account";
  let active = $state<string>(opening());
  const cur = $derived(sections.find((x) => x.id === active) ?? sections[0]);

  /** Show a section, from the top. */
  async function show(id: string) {
    active = id;
    last = id;
    query = "";
    await tick();
    document.getElementById("page")?.scrollTo({ top: 0 });
  }
  // A section asked for while Settings is open (a second overlay link); `at` tells two asks for
  // the same section apart.
  $effect(() => {
    void at;
    const id = sectionFor(section);
    if (id) show(id);
  });

  // ---------- find a setting ----------
  let query = $state("");
  let findEl = $state<HTMLInputElement>();
  const hits = $derived.by(() => {
    const q = query.trim();
    if (!q) return [];
    const name = (x: SettingRef) => settingWhere(x.section);
    return SETTINGS.map((x) => ({ x, where: name(x), n: Math.max(match(x.label, q) * 2, match(`${name(x)} ${x.label} ${x.words}`, q)) }))
      .filter((h) => h.n > 0)
      .sort((a, b) => b.n - a.n);
  });
  /** The row a found setting lives in, lit for a moment once its section is on screen. */
  let pointed: HTMLElement | null = null;
  let pointTimer: number | undefined;
  async function pointAt(label: string) {
    await tick();
    clearTimeout(pointTimer);
    pointed?.classList.remove("found");
    const row = [...document.querySelectorAll<HTMLElement>("#page .row")].find((r) => r.querySelector(".row-label")?.textContent?.trim().startsWith(label));
    if (!row) return;
    pointed = row;
    row.scrollIntoView({ block: "center" });
    row.classList.add("found");
    // The row's own control takes the focus, so the keyboard carries on from what was found.
    row.querySelector<HTMLElement>("button, select, input")?.focus({ preventScroll: true });
    pointTimer = window.setTimeout(() => row.classList.remove("found"), 1800);
  }
  async function openHit(x: SettingRef) {
    if (x.section === "calendar" || x.section.startsWith("assistant:")) {
      query = "";
      if (onopensetting) return void onopensetting(x.section, x.label);
      return void emit("vellum://navigate", x.section);
    }
    await show(x.section);
    await pointAt(x.label);
  }
  function findKey(e: KeyboardEvent) {
    if (e.key === "Enter" && hits.length) {
      e.preventDefault();
      void openHit(hits[0].x);
    } else if (e.key === "Escape" && query) {
      e.preventDefault();
      e.stopPropagation();
      query = "";
    } else if (e.key === "ArrowDown" && hits.length) {
      e.preventDefault();
      document.querySelector<HTMLElement>(".hits .hit")?.focus();
    }
  }
  /** Up and down walk the results; up from the first goes back to the field. */
  function hitKey(e: KeyboardEvent, i: number) {
    const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const all = [...document.querySelectorAll<HTMLElement>(".hits .hit")];
    if (i + step < 0) findEl?.focus();
    else all[Math.min(all.length - 1, i + step)]?.focus();
  }
  // A setting asked for from outside (the palette): its section is already showing by now.
  $effect(() => {
    if (!find) return;
    const { label } = find;
    void find.at;
    void pointAt(label);
  });
  $effect(() => () => clearTimeout(pointTimer));
  $effect(() => {
    if (active === "account" && masked) credit.refresh();
  });
  $effect(() => {
    if (models.length && s.sttModel) credit.learn(models, s.sttModel);
  });
  function openCredits(url: string) {
    credit.markStale();
    void api.openUrl(url);
  }

  /** Up and down move through the sections, as in the main rail. */
  let navEl = $state<HTMLElement>();
  function navKey(e: KeyboardEvent) {
    const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const i = sections.findIndex((x) => x.id === active);
    const next = sections[(i + step + sections.length) % sections.length];
    show(next.id);
    tick().then(() => navEl?.querySelector<HTMLButtonElement>(`[data-id="${next.id}"]`)?.focus());
  }

  onMount(async () => {
    // The model list is the slow one (a network request): ask for it first, alongside the rest,
    // and show the last visit's list until the fresh one lands.
    if (lastModels) {
      models = lastModels;
      modelsLoading = false;
    }
    api
      .listSttModels()
      .then((m) => {
        models = lastModels = m;
        modelsErr = "";
        credit.learn(m, s.sttModel);
      })
      .catch((e) => (modelsErr = String(e)))
      .finally(() => (modelsLoading = false));
    const ks = await api.keyStatus();
    masked = ks.masked;
    fromEnv = ks.fromEnv;
    if (masked) credit.refresh();
    api.deepgramStatus().then((r) => {
      dgMasked = r.masked;
      dgFromEnv = r.fromEnv;
    }).catch(() => {});
    devices = await api.listDevices();
    devicesLoaded = true;
    app = await api.appInfo();
  });

  async function saveKey(e: SubmitEvent) {
    e.preventDefault();
    keyBusy = true;
    keyMsg = "";
    try {
      credit.set(await api.setApiKey(keyInput));
      masked = (await api.keyStatus()).masked;
      keyOk = true;
      keyMsg = "API key verified and saved to Windows Credential Manager.";
      keyInput = "";
      onkeychange?.(true);
      toast("API key verified and saved");
    } catch (err) {
      keyOk = false;
      keyMsg = String(err);
    } finally {
      keyBusy = false;
    }
  }
  async function removeKey() {
    await api.setApiKey("").catch(() => {});
    masked = null;
    credit.clear();
    keyMsg = "";
    keyOk = false;
    replacing = false;
    onkeychange?.(false);
    toast("API key removed", "info");
  }
  const checkedAt = (ms: number) => relTime(new Date(ms).toISOString());
  /** Release notes often open with their own "What's new" heading; the section already says it. */
  const withoutOwnTitle = (md: string) => md.replace(/^\s*#{1,6}\s*what['\u{2019}]?s new\s*\n+/iu, "");
  /** Links in the release notes open in the browser, never inside Vellum. */
  function openNoteLink(e: MouseEvent) {
    const a = (e.target as HTMLElement).closest<HTMLAnchorElement>("a[data-href]");
    if (!a) return;
    e.preventDefault();
    api.openUrl(a.dataset.href!);
  }
  async function refreshApp() {
    measuring = true;
    try {
      // Hold the loader for a beat so a fast measurement still reads as a fresh one.
      [app] = await Promise.all([api.appInfo(), new Promise((r) => setTimeout(r, 350))]);
    } finally {
      measuring = false;
    }
  }

  const languages: [string, string][] = [
    ["auto", "Detect automatically"],
    ["en", "English"],
    ["es", "Spanish"],
    ["fr", "French"],
    ["de", "German"],
    ["it", "Italian"],
    ["pt", "Portuguese"],
    ["nl", "Dutch"],
    ["pl", "Polish"],
    ["sv", "Swedish"],
    ["tr", "Turkish"],
    ["ru", "Russian"],
    ["uk", "Ukrainian"],
    ["hi", "Hindi"],
    ["ja", "Japanese"],
    ["ko", "Korean"],
    ["zh", "Chinese"],
    ["ar", "Arabic"],
  ];
  const price = (m: ModelInfo) => (m.pricePerMinute != null ? `$${m.pricePerMinute.toFixed(4)}/min` : "");
  // "sk-or-v1…abcd" shown as its prefix, a mask, and the last four
  const keyParts = $derived.by(() => {
    const m = masked ?? "";
    const i = m.search(/[\u{2026}.]{1,3}/u);
    return i > 0 ? [m.slice(0, i), m.slice(i).replace(/^[\u{2026}.]+/u, "")] : [m, ""];
  });
  const share = $derived(credit.share);
  const resets: Record<string, string> = { daily: "resets daily", weekly: "resets weekly", monthly: "resets monthly" };
  const ofLine = $derived.by(() => {
    let t = "left";
    if (credit.cap) {
      t += ` of ${dollars(credit.cap)}`;
      const r = credit.info?.limitReset;
      if (r && resets[r]) t += `, ${resets[r]}`;
    } else if (credit.accountRemaining != null && credit.keyRemaining == null) {
      t = "account credit left · no key cap";
    }
    return t;
  });
  const keyCappedOut = $derived(credit.level === "out" && credit.cappedBy === "key" && (credit.accountRemaining ?? 0) >= 0.005);
  const modelName = $derived(models.find((m) => m.id === s.sttModel)?.name.replace(/^[^:]+:\s*/, "") ?? "your speech model");
  /** The listening pill's voice, still: sixteen columns of dots, each this many rows above and
   *  below its middle row, as the stepped clip the overlay draws its own voice with. */
  const VOICE = (() => {
    const rows = [0, 1, 2, 1, 2, 2, 1, 1, 2, 1, 0, 1, 2, 1, 0, 0];
    let top = "";
    let bottom = "";
    rows.forEach((r, i) => {
      const h = 2 + r * 4;
      top += `${4 * i - 1}px ${10 - h}px,${4 * i + 3}px ${10 - h}px,`;
      bottom = `${4 * i + 3}px ${10 + h}px,${4 * i - 1}px ${10 + h}px,` + bottom;
    });
    return `polygon(${top}${bottom.slice(0, -1)})`;
  })();
</script>

<PageActions crumb={query.trim() ? "Search" : cur.label} />

<div class="settings">
  <!-- The sections, as a second rail: a field that finds any setting, then flat rows, the current
       one lit. What Vellum does comes first; how the app itself behaves sits under "App". -->
  <div class="sub">
    <label class="search-field find">
      <Icon name="search" size={14} />
      <input class="input sm" type="search" placeholder="Find a setting" spellcheck="false" autocomplete="off" bind:value={query} bind:this={findEl} onkeydown={findKey} aria-label="Find a setting" aria-controls="set-body" />
    </label>
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <nav class="sub-nav" aria-label="Settings sections" bind:this={navEl} onkeydown={navKey} use:plate={{ selector: ".sub-row.on", key: `${active}|${!!query.trim()}` }}>
      {#each sections as x, i (x.id)}
        {#if x.group && x.group !== sections[i - 1]?.group}<span class="sub-head">{x.group}</span>{/if}
        <button
          class="sub-row"
          class:on={active === x.id && !query.trim()}
          data-id={x.id}
          aria-current={active === x.id && !query.trim() ? "page" : undefined}
          tabindex={active === x.id ? 0 : -1}
          onclick={() => show(x.id)}
        >
          <Icon name={x.icon} size={14} />
          <span class="sub-label">{x.label}</span>
          {#if x.id === "account" && masked && (credit.level === "low" || credit.level === "out")}
            <span class="sub-badge {credit.level}" aria-label={credit.level === "out" ? "No OpenRouter credit left" : "OpenRouter credit is low"}><Icon name="wallet" size={13} /></span>
          {/if}
        </button>
      {/each}
    </nav>
  </div>

  <div class="body" id="set-body">
    {#if query.trim()}
      <!-- What the field found, across every section. Choosing one opens its section and lights
           the row for a moment. -->
      <section class="sec" aria-labelledby="set-title">
        <header class="sec-head">
          <h2 id="set-title" class="sec-title">{hits.length ? "Settings found" : "No setting found"}</h2>
          <p class="sec-lede" role="status">
            {#if hits.length}{hits.length} {hits.length === 1 ? "setting matches" : "settings match"} “{query.trim()}”.{:else}Nothing matches “{query.trim()}”. Try a shorter word, such as “pill” or “clipboard”.{/if}
          </p>
        </header>
        {#if hits.length}
          <ul class="rows hits">
            {#each hits as h, i (h.x.section + h.x.label)}
              {@const parts = cut(h.x.label, query)}
              <li>
                <button class="hit" type="button" onclick={() => openHit(h.x)} onkeydown={(e) => hitKey(e, i)}>
                  <span class="hit-name">{parts[0]}{#if parts[1]}<mark>{parts[1]}</mark>{/if}{parts[2]}</span>
                  <span class="hit-where">{h.where}<Icon name="chevron" size={12} /></span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    {:else}
    {#key active}
      <section class="sec" id="set-{active}" aria-labelledby="set-title">
        <header class="sec-head">
          <h2 id="set-title" class="sec-title">{cur.label}</h2>
          <p class="sec-lede">{cur.lede}</p>
        </header>

        {#if active === "account"}
          <!-- One ledger card: who the key is, what it can still spend, and the key's own actions. -->
          <div class="folio acct" class:low={credit.level === "low"} class:out={credit.level === "out"}>
            {#if masked}
              <div class="who">
                <span class="seal" aria-hidden="true"><Icon name="shield" size={20} /></span>
                <div class="who-text">
                  <div class="conn">Connected to OpenRouter</div>
                  <div class="keyid num" title="Masked API key">
                    <span>{keyParts[0]}</span><span class="dots" aria-hidden="true"><i></i><i></i><i></i><i></i></span><span>{keyParts[1]}</span>
                    <!-- OpenRouter's default label is a fragment of the key itself; show only a name you gave it -->
                    {#if credit.info?.label && !credit.info.label.startsWith("sk-")}<span class="label">{credit.info.label}</span>{/if}
                  </div>
                  {#if fromEnv}
                    <span class="vault"><Icon name="key" size={12} />From VELLUM_OPENROUTER_KEY</span>
                  {:else}
                    <span class="vault"><Icon name="lock" size={12} />Stored in Windows Credential Manager</span>
                  {/if}
                </div>
                <div class="who-acts">
                  <button class="btn sm quiet disclose" aria-expanded={replacing} aria-controls="key-drawer" onclick={() => (replacing = !replacing)}
                    >Replace key<span class="chev" class:open={replacing} aria-hidden="true"><Icon name="chevron" size={13} /></span></button
                  >
                  {#if !fromEnv}<button class="btn sm quiet danger" onclick={() => (confirmRemove = true)}>Remove</button>{/if}
                </div>
              </div>
            {/if}

            {#if !masked || replacing}
              <div class="keybox" class:drawer={!!masked} id="key-drawer">
                <div>
                  <div class="row-label">{masked ? "Replace API key" : "OpenRouter API key"}</div>
                  <div class="row-help">
                    Vellum sends audio and text to OpenRouter with your own key, so you pay OpenRouter's price directly. Typical dictation costs about a tenth of a cent a minute.
                    <button class="link" onclick={() => api.openUrl("https://openrouter.ai/keys")}>Create API key</button>
                  </div>
                </div>
                <form class="keyform" onsubmit={saveKey}>
                  <input class="input mono" type="password" autocomplete="off" spellcheck="false" placeholder={masked ? "Paste new API key" : "sk-or-v1-…"} bind:value={keyInput} aria-label="OpenRouter API key" />
                  <button class="btn primary" type="submit" disabled={!keyInput.trim() || keyBusy}>{#if keyBusy}<Loader />Checking…{:else}Verify and save{/if}</button>
                </form>
                {#if keyMsg}<p class="msg" class:ok={keyOk} role="status"><Icon name={keyOk ? "check" : "alert"} size={14} />{keyMsg}</p>{/if}
              </div>
            {/if}

            {#if masked}
              <div class="bal">
                {#if credit.info && credit.remaining != null}
                  <div class="bal-hero">
                    <div class="bal-primary">
                      <div class="bal-top">
                        <span class="amount num">{dollars(credit.remaining)}</span>
                        <span class="of num">{ofLine}</span>
                      </div>
                      <span class="bal-sub">
                        {#if credit.cappedBy === "key" && credit.accountRemaining != null}
                          Spendable now (capped by API key limit)
                        {:else if credit.cappedBy === "account"}
                          Available OpenRouter credit
                        {:else}
                          Available to spend
                        {/if}
                      </span>
                    </div>
                    {#if credit.minutes != null && credit.level !== "out"}
                      <div class="bal-runway-stat">
                        <span class="br-val num">{runway(credit.minutes)}</span>
                        <span class="br-at">at {modelName}'s rate</span>
                      </div>
                    {/if}
                  </div>
                  {#if share != null}
                    <div class="meter" role="meter" aria-label="Credit left" aria-valuemin={0} aria-valuemax={credit.cap ?? credit.info.accountCredits ?? 0} aria-valuenow={credit.remaining}>
                      <i style:transform="scaleX({share})"></i>
                    </div>
                  {/if}
                  {#if credit.accountRemaining != null || credit.keyRemaining != null}
                    <dl class="bal-grid num">
                      <div class="bal-cell">
                        <dt>Account credit</dt>
                        <dd>
                          {#if credit.accountRemaining != null}
                            <strong>{dollars(credit.accountRemaining)}</strong>
                            {#if credit.info.accountCredits != null && credit.info.accountUsage != null}
                              <span class="bc-sub">{dollars(credit.info.accountUsage)} used of {dollars(credit.info.accountCredits)}</span>
                            {/if}
                          {:else}
                            <span class="bc-muted">Managed on OpenRouter</span>
                          {/if}
                        </dd>
                        <button class="link bc-act" type="button" onclick={() => openCredits("https://openrouter.ai/settings/credits")}>Add credit</button>
                      </div>
                      <div class="bal-cell">
                        <dt>Key spending limit</dt>
                        <dd>
                          {#if credit.keyRemaining != null}
                            <strong>{dollars(credit.keyRemaining)}</strong>
                            <span class="bc-sub">{#if credit.keyCap}of {dollars(credit.keyCap)}{/if}{#if credit.info.limitReset && resets[credit.info.limitReset]} · {resets[credit.info.limitReset]}{/if}</span>
                          {:else}
                            <strong>No cap</strong>
                            <span class="bc-sub">Uses full account balance</span>
                          {/if}
                        </dd>
                        <button class="link bc-act" type="button" onclick={() => openCredits("https://openrouter.ai/settings/keys")}>Manage key</button>
                      </div>
                    </dl>
                  {/if}
                  {#if keyCappedOut || credit.level === "out" || credit.level === "low"}
                    <div class="runway">
                      {#if keyCappedOut}
                        <Icon name="alert" size={14} /><span>API key spending limit reached. Dictation will fail until you raise the limit. <button class="link" onclick={() => openCredits("https://openrouter.ai/settings/keys")}>Raise key limit</button></span>
                      {:else if credit.level === "out"}
                        <Icon name="alert" size={14} /><span>No OpenRouter credit left. Dictation will fail until you add credit. <button class="link" onclick={() => openCredits("https://openrouter.ai/settings/credits")}>Add credit</button></span>
                      {:else if credit.level === "low"}
                        <Icon name="alert" size={14} /><span>Less than $1.00 left. <button class="link" onclick={() => openCredits("https://openrouter.ai/settings/credits")}>Add credit</button></span>
                      {/if}
                    </div>
                  {/if}
                {:else if credit.info}
                  <div class="bal-top">
                    <span class="amount sm">No spending cap</span>
                  </div>
                  <div class="runway num">
                    <Icon name="wallet" size={14} /><span>{dollars(credit.info.usageMonthly ?? 0)} this month, {dollars(credit.info.usageDaily ?? 0)} today. Check your balance on
                      <button class="link" onclick={() => openCredits("https://openrouter.ai/settings/credits")}>OpenRouter</button>.</span>
                  </div>
                {:else if credit.error}
                  <div class="runway err"><Icon name="alert" size={14} /><span>Could not load credit balance: {credit.error}</span></div>
                {:else}
                  <div class="runway"><Loader /><span>Checking credit balance…</span></div>
                {/if}
                <div class="bal-foot num">
                  <button class="refresh" class:spin={credit.loading} onclick={() => credit.refresh(true)} disabled={credit.loading} title="Refresh balance from OpenRouter">
                    <Icon name="refresh" size={13} />
                    <span>{credit.loading ? "Checking…" : credit.at ? `Updated ${relTime(new Date(credit.at).toISOString())}` : "Check now"}</span>
                  </button>
                  {#if credit.info && (credit.info.usageDaily != null || credit.info.usageMonthly != null)}
                    <span class="bal-spend">
                      {dollars(credit.info.usageDaily ?? 0)} today · {dollars(credit.info.usageMonthly ?? 0)} this month
                    </span>
                  {/if}
                </div>
              </div>
            {/if}
          </div>
        {:else if active === "models"}
          <div class="rows">
            <div class="row">
              <div>
                <div class="row-label">Speech recognition</div>
                <div class="row-help">Default: Cohere Transcribe 2, the most accurate and fastest in Vellum's own test at half the cost, with Mistral Voxtral Mini Transcribe 3 as the backup (and zero-data-retention fallback).</div>
              </div>
              <div class="row-control">
                {#if modelsLoading}<Loader label="Loading models" />{/if}
                <select class="select ctl" bind:value={s.sttModel} onchange={save} aria-label="Speech recognition model">
                  {#if !models.some((m) => m.id === s.sttModel)}<option value={s.sttModel}>{s.sttModel}</option>{/if}
                  {#each models as m (m.id)}
                    <option value={m.id} title={m.openWeights ? "Open-weights model" : undefined}>{m.name.replace(/^[^:]+:\s*/, "")} · {price(m)}</option>
                  {/each}
                </select>
              </div>
            </div>
            <div class="row">
              <div>
                <div class="row-label">Backup model</div>
                <div class="row-help">If the primary model is slow or fails, Vellum queries this backup in parallel and uses whichever responds first.</div>
              </div>
              <div class="row-control">
                <select class="select ctl" bind:value={s.sttFallbackModel} onchange={save} aria-label="Backup speech model">
                  <option value="">No backup</option>
                  {#if s.sttFallbackModel && !models.some((m) => m.id === s.sttFallbackModel)}<option value={s.sttFallbackModel}>{s.sttFallbackModel}</option>{/if}
                  {#each models as m (m.id)}<option value={m.id}>{m.name.replace(/^[^:]+:\s*/, "")} · {price(m)}</option>{/each}
                </select>
              </div>
            </div>
            {#if modelsErr}<p class="msg pad">Could not load model list: {modelsErr}</p>{/if}
            <div class="row">
              <div>
                <div class="row-label">Language</div>
                <div class="row-help">Selecting a fixed language is faster and more accurate than automatic detection.</div>
              </div>
              <div class="row-control">
                <select class="select ctl" bind:value={s.language} onchange={save} aria-label="Language">
                  {#each languages as [code, name]}<option value={code}>{name}</option>{/each}
                </select>
              </div>
            </div>
            <div class="row stack">
              <div class="model-top">
                <div>
                  <div class="row-label">Cleanup model</div>
                  <div class="row-help">Runs Standard and Polished cleanup. Choose a fast model; any OpenRouter model ID works.</div>
                </div>
                <div class="row-control"><input class="input ctl mono" bind:value={s.cleanupModel} onchange={save} spellcheck="false" aria-label="Cleanup model" /></div>
              </div>
              <!-- Seven models measured on Vellum's own cleanup: pick one, or type any other ID above. -->
              <div class="models" role="group" aria-label="Measured cleanup models">
                <div class="m-head" aria-hidden="true"><span>Measured {MEASURED_ON}</span><span>Wait</span><span>Per 1,000</span><span>Shorter</span><span>Points kept</span></div>
                {#each CLEANUP_MODELS as m (m.id)}
                  {@const on = s.cleanupModel.trim() === m.id}
                  <button
                    class="m"
                    class:on
                    type="button"
                    aria-pressed={on}
                    aria-label="{m.name}: {(m.ms / 1000).toFixed(1)} seconds, ${m.per1000.toFixed(2)} per 1,000 cleanups, {m.cut}% shorter, {m.kept}% of points kept"
                    onclick={() => {
                      s.cleanupModel = m.id;
                      save();
                    }}
                  >
                    <span class="m-name"><b>{m.name}</b>{#if m.id === DEFAULT_CLEANUP_MODEL}<span class="m-def">Default</span>{/if}</span>
                    <span class="num">{(m.ms / 1000).toFixed(1)} s</span>
                    <span class="num">${m.per1000.toFixed(2)}</span>
                    <span class="num">{m.cut}%</span>
                    <span class="num">{m.kept}%</span>
                  </button>
                {/each}
              </div>
              <div class="row-help m-note">
                Measured on 7 sample dictations (about 256 words each) across 5 styles — 35 runs per model. Wait is the median; Per 1,000 is the estimated cost for 1,000 cleanups of that length;
                Points kept is how much of what was said remains. Prices and speeds can change.
              </div>
            </div>
            <div class="row">
              <div>
                <div class="row-label">Edit and Ask model</div>
                <div class="row-help">Handles Edit instructions and Ask requests. Choose a vision-capable model for screen context.</div>
              </div>
              <div class="row-control"><input class="input ctl mono" bind:value={s.askModel} onchange={save} spellcheck="false" aria-label="Edit and Ask model" /></div>
            </div>
          </div>
        {:else if active === "audio"}
          <div class="rows">
            <div class="row">
              <div>
                <div class="row-label">Microphone</div>
                <div class="row-help">"Windows default" follows the input device chosen in Windows Sound settings.</div>
              </div>
              <div class="row-control">
                <select
                  class="select ctl"
                  value={s.inputDevice ?? ""}
                  onchange={(e) => store.update((st) => (st.inputDevice = (e.currentTarget as HTMLSelectElement).value || null))}
                  aria-label="Microphone"
                >
                  <option value="">Windows default</option>
                  {#each devices as d}<option value={d}>{d}</option>{/each}
                  <!-- The saved microphone keeps its name while it's unplugged, rather than reading as the default. -->
                  {#if s.inputDevice && !devices.includes(s.inputDevice)}<option value={s.inputDevice}>{s.inputDevice}{devicesLoaded ? " (disconnected)" : ""}</option>{/if}
                </select>
              </div>
            </div>
            <div class="row">
              <div>
                <div class="row-label">Keep microphone ready</div>
                <div class="row-help">
                  Prevents clipping the first word. Windows shows its microphone indicator while active. Audio is kept only while a shortcut is held.
                </div>
              </div>
              <div class="row-control">
                <Segmented
                  label="Keep microphone ready"
                  bind:value={s.micWarm}
                  onchange={save}
                  options={[
                    { value: "never", label: "Only while held", desc: "Opens the microphone when you press a shortcut. The start of the first word may be clipped." },
                    { value: "afterUse", label: "5 min after use", desc: "Stays ready for 5 minutes after dictation so follow-ups start immediately." },
                    { value: "always", label: "Always", desc: "Always open and ready. Windows displays its microphone indicator continuously." },
                  ]}
                />
              </div>
            </div>
            <div class="row">
              <div><div class="row-label">Sounds</div><div class="row-help">Play a soft chime when recording starts and stops.</div></div>
              <div class="row-control"><Switch label="Sounds" bind:checked={s.sounds} onchange={save} /></div>
            </div>
            <div class="row">
              <div><div class="row-label">Maximum recording length</div><div class="row-help">Recording stops and processes automatically after this duration.</div></div>
              <div class="row-control">
                <select class="select ctl" bind:value={s.maxRecordingSecs} onchange={save} aria-label="Maximum recording length">
                  <option value={120}>2 minutes</option>
                  <option value={300}>5 minutes</option>
                  <option value={600}>10 minutes</option>
                  <option value={1200}>20 minutes</option>
                </select>
              </div>
            </div>
          </div>
        {:else if active === "insertion"}
          <div class="rows">
            <div class="row">
              <div>
                <div class="row-label">Insertion method</div>
                <div class="row-help">Paste is instant and works in most apps. Type avoids the clipboard but is slower for long text.</div>
              </div>
              <div class="row-control">
                <Segmented label="Insertion method" bind:value={s.insertMethod} onchange={save} options={[{ value: "paste", label: "Paste" }, { value: "type", label: "Type" }]} />
              </div>
            </div>
            <div class="row">
              <div><div class="row-label">Restore clipboard</div><div class="row-help">Restore your previous clipboard contents after pasting. Dictations are excluded from Windows clipboard history (Win+V) either way.</div></div>
              <div class="row-control"><Switch label="Restore clipboard" bind:checked={s.restoreClipboard} onchange={save} /></div>
            </div>
            <div class="row">
              <div><div class="row-label">Trailing space</div><div class="row-help">Append a space after each dictation so consecutive dictations do not run together.</div></div>
              <div class="row-control"><Switch label="Trailing space" bind:checked={s.trailingSpace} onchange={save} /></div>
            </div>
            <div class="row">
              <div><div class="row-label">Smart leading space</div><div class="row-help">Insert a space when your cursor immediately follows a word. Vellum checks the character before the cursor and skips empty fields.</div></div>
              <div class="row-control"><Switch label="Smart leading space" bind:checked={s.smartSpacing} onchange={save} /></div>
            </div>
          </div>
        {:else if active === "privacy"}
          <div class="rows">
            <div class="row">
              <div><div class="row-label">Keep history</div><div class="row-help">Save dictations on this PC in Vellum's data folder. Never uploaded.</div></div>
              <div class="row-control"><Switch label="Keep history" bind:checked={s.historyEnabled} onchange={save} /></div>
            </div>
            <div class="row">
              <div><div class="row-label">Delete history older than</div></div>
              <div class="row-control">
                <select class="select ctl" bind:value={s.historyRetentionDays} onchange={save} aria-label="Delete history older than">
                  <option value={0}>Keep forever</option>
                  <option value={1}>1 day</option>
                  <option value={7}>7 days</option>
                  <option value={30}>30 days</option>
                  <option value={90}>90 days</option>
                </select>
              </div>
            </div>
            <div class="row">
              <div>
                <div class="row-label">Keep audio recordings</div>
                <div class="row-help">When off, audio is deleted immediately after insertion and saved only on failure so you can retry.</div>
              </div>
              <div class="row-control"><Switch label="Keep audio recordings" bind:checked={s.keepAudio} onchange={save} /></div>
            </div>
            <div class="row">
              <div>
                <div class="row-label" title="Zero-retention providers" data-tip-desc="Turns on OpenRouter's zero data retention option for every request Vellum sends.">
                  Zero-retention providers only <span class="hint-i" aria-hidden="true"><Icon name="info" size={13} /></span>
                </div>
                <div class="row-help">Ask OpenRouter to route only to providers that do not retain data. Fewer providers qualify, so requests may fail more often.</div>
              </div>
              <div class="row-control"><Switch label="Zero-retention providers only" bind:checked={s.zeroDataRetention} onchange={save} /></div>
            </div>
            <div class="row">
              <div>
                <div class="row-label">Allow Ask to view active window</div>
                <div class="row-help">Send a screenshot of the active window with Ask requests. Dictate and Edit never send screenshots.</div>
              </div>
              <div class="row-control"><Switch label="Allow Ask to view active window" bind:checked={s.screenContextForAsk} onchange={save} /></div>
            </div>
            <div class="row">
              <div>
                <div class="row-label" title="Spell names from your screen" data-tip-desc="Reads visible names and terms in the active window on this PC. Password fields are never read.">
                  Spell names from your screen <span class="hint-i" aria-hidden="true"><Icon name="info" size={13} /></span>
                </div>
                <div class="row-help">While dictating, Vellum reads visible names and terms in the active window on this PC so words like "Priya" or "useEffect" are spelled accurately. Only that short term list is sent. Password fields and password managers are never read.</div>
              </div>
              <div class="row-control"><Switch label="Spell names from your screen" bind:checked={s.screenContext} onchange={save} /></div>
            </div>
            <div class="row">
              <div>
                <div class="row-label">Allow Ask to search the web</div>
                <div class="row-help">Look up current events and live information. OpenRouter bills web search separately.</div>
              </div>
              <div class="row-control"><Switch label="Allow Ask to search the web" bind:checked={s.askWebSearch} onchange={save} /></div>
            </div>
          </div>
        {:else if active === "startup"}
          <div class="rows">
            <div class="row">
              <div><div class="row-label">Start with Windows</div><div class="row-help">Launch Vellum quietly in the system tray when you sign in.</div></div>
              <div class="row-control"><Switch label="Start with Windows" bind:checked={s.launchAtLogin} onchange={save} /></div>
            </div>
            <div class="row">
              <div>
                <div class="row-label">Welcome tour</div>
                <div class="row-help">Replay the walkthrough of shortcuts, dictation, and the assistant.</div>
              </div>
              <div class="row-control">
                <button class="btn sm" onclick={() => emit("vellum://navigate", "tour")}><Icon name="play" size={13} />Replay tour</button>
              </div>
            </div>
          </div>
        {:else if active === "appearance"}
          <h3 class="group-title">Pill &amp; widgets</h3>
          {@const assistTop = s.assistantPosition === "topCenter" || (s.assistantPosition === "withPill" && s.overlayPosition === "topCenter")}
          {@const edgeDocked = s.answersPosition === "leftEdge" || s.answersPosition === "rightEdge"}
          <div class="desk-preview" aria-hidden="true">
            <div class="dp-screen">
              {#if s.overlayPosition === "topCenter" || assistTop}
                <div class="dp-top-notch" class:expanded={s.livePreview || assistTop} class:atmospheric={s.notchSurface === "atmospheric"} class:style-compact={s.pillStyle === "compact"} class:style-minimal={s.pillStyle === "minimal"}>
                  <span class="dp-ear left"></span>
                  <span class="dp-ear right"></span>
                  <div class="dp-notch-bar">
                    <span class="dp-wisp-reed"></span>
                    {#if s.overlayPosition === "topCenter" && s.answersPosition === "withPill"}
                      <span class="dp-inline-ans"></span>
                    {/if}
                    <span class="dp-bar-meta"></span>
                  </div>
                  {#if s.livePreview || assistTop}
                    <div class="dp-notch-card">
                      <span class="dp-line lg"></span>
                      <span class="dp-line sm"></span>
                    </div>
                  {/if}
                </div>
              {/if}
              {#if edgeDocked}
                <div class="dp-edge" class:left={s.answersPosition === "leftEdge"} class:right={s.answersPosition === "rightEdge"} class:ghost={!s.edgeSliver}>
                  <span class="dp-edge-sliver">
                    <i></i><i class="mid"></i><i></i>
                  </span>
                </div>
              {/if}
              {#if s.overlayPosition === "bottomCenter"}
                <div class="dp-bottom-stack">
                  {#if s.livePreview || !assistTop}
                    <div class="dp-float-card" class:atmospheric={s.notchSurface === "atmospheric"}>
                      <span class="dp-line lg"></span>
                      <span class="dp-line sm"></span>
                    </div>
                  {/if}
                  <div class="dp-bottom-row">
                    {#if s.answersPosition === "withPill"}
                      <span class="dp-ans-chip"></span>
                    {/if}
                    <span class="dp-pill" class:style-compact={s.pillStyle === "compact"} class:style-minimal={s.pillStyle === "minimal"} class:muted={s.idlePill === "never"}>
                      <span class="dp-pill-wave"></span>
                    </span>
                  </div>
                </div>
              {/if}
              <div class="dp-taskbar"></div>
            </div>
            <div class="dp-summary">
              <div class="dp-sum-title">Desktop layout</div>
              <dl class="dp-facts">
                <div><dt>Dictation</dt><dd>{s.overlayPosition === "topCenter" ? "Top notch" : "Bottom pill"} · {s.pillStyle === "minimal" ? "Minimal" : s.pillStyle === "compact" ? "Compact" : "Dock"}</dd></div>
                <div><dt>Assistant</dt><dd>{assistTop ? "Top hardware notch" : "Bottom obsidian card"}</dd></div>
                <div><dt>History</dt><dd>{s.answersPosition === "leftEdge" ? (s.edgeSliver ? "Left edge tab" : "Left edge hover") : s.answersPosition === "rightEdge" ? (s.edgeSliver ? "Right edge tab" : "Right edge hover") : s.answersPosition === "withPill" ? "With pill" : "Off"}</dd></div>
                <div><dt>Surface</dt><dd>{s.notchSurface === "atmospheric" ? "Atmospheric horizon" : "Matte obsidian"}</dd></div>
              </dl>
            </div>
          </div>
          <div class="rows">
            <div class="row">
              <div>
                <div class="row-label">Show the pill</div>
                <div class="row-help">{s.overlayPosition === "topCenter" ? "A small pill at the top of the screen" : "A small pill above the taskbar"} shows Vellum is ready. Point at it to see your shortcut; click it for recent dictations and quick settings. It always shows while you dictate.</div>
              </div>
              <div class="row-control">
                <Switch
                  label="Show the pill"
                  checked={s.idlePill === "always"}
                  onchange={(on) => {
                    s.idlePill = on ? "always" : "hover";
                    save();
                  }}
                />
              </div>
            </div>
            {#if s.idlePill !== "always"}
              <div class="row">
                <div><div class="row-label">Reveal on approach</div><div class="row-help">While the pill is hidden, it appears when the pointer nears the {s.overlayPosition === "topCenter" ? "top" : "bottom"} edge of the screen.</div></div>
                <div class="row-control">
                  <Switch
                    label="Reveal on approach"
                    checked={s.idlePill === "hover"}
                    onchange={(on) => {
                      s.idlePill = on ? "hover" : "never";
                      save();
                    }}
                  />
                </div>
              </div>
            {/if}
            <div class="row">
              <div>
                <div class="row-label">Pill style</div>
                <div class="row-help">
                  {#if s.pillStyle === "minimal"}A whisper-thin hairline bar at rest that unfolds when approached or dictating.
                  {:else if s.pillStyle === "compact"}A tighter capsule with compact keycaps and a smaller recording footprint.
                  {:else}Full machined capsule with resting voice reeds and shortcut label on hover.{/if}
                </div>
              </div>
              <div class="row-control">
                <Segmented
                  label="Pill style"
                  bind:value={s.pillStyle}
                  onchange={save}
                  options={[
                    { value: "dock", label: "Dock" },
                    { value: "compact", label: "Compact" },
                    { value: "minimal", label: "Minimal" },
                  ]}
                />
              </div>
            </div>
            <div class="row">
              <div>
                <div class="row-label">Overlay position</div>
                <div class="row-help">
                  {#if s.overlayPosition === "topCenter"}Docks flush against the top screen bezel as a macOS-style hardware notch with concave shoulders.
                  {:else}Floats as a machined obsidian pill centered just above the Windows taskbar.{/if}
                </div>
              </div>
              <div class="row-control">
                <Segmented label="Overlay position" bind:value={s.overlayPosition} onchange={save} options={[{ value: "bottomCenter", label: "Bottom pill" }, { value: "topCenter", label: "Top notch" }]} />
              </div>
            </div>
            <div class="row">
              <div>
                <div class="row-label">Assistant history</div>
                <div class="row-help">
                  {#if s.answersPosition === "leftEdge"}{s.edgeSliver ? "A slim obsidian tab rests on the left screen edge — hover to slide out past answers, and move away to close (unless pinned)." : "Hover the middle of the left screen edge to slide out past answers, and move away to close (unless pinned)."}
                  {:else if s.answersPosition === "rightEdge"}{s.edgeSliver ? "A slim obsidian tab rests on the right screen edge — hover to slide out past answers, and move away to close (unless pinned)." : "Hover the middle of the right screen edge to slide out past answers, and move away to close (unless pinned)."}
                  {:else if s.answersPosition === "hidden"}Hidden from the desktop overlay. Past answers stay saved in History.
                  {:else}{s.overlayPosition === "topCenter" ? "Shows an Answers button right inside the top notch when you hover over it." : "Appears as an Answers button beside the pill when you hover over it."}{/if}
                </div>
              </div>
              <div class="row-control">
                <Segmented
                  label="Assistant history"
                  bind:value={s.answersPosition}
                  onchange={save}
                  options={[
                    { value: "leftEdge", label: "Left edge" },
                    { value: "rightEdge", label: "Right edge" },
                    { value: "withPill", label: "With pill" },
                    { value: "hidden", label: "Off" },
                  ]}
                />
              </div>
            </div>
            <div class="row" class:dim-row={!edgeDocked}>
              <div>
                <div class="row-label">Show edge tab at rest</div>
                <div class="row-help">
                  {#if edgeDocked}
                    Keep a slim obsidian tab visible on the {s.answersPosition === "leftEdge" ? "left" : "right"} screen edge. Turn off to keep the edge clear until you hover it.
                  {:else}
                    Available when Assistant history is set to Left edge or Right edge.
                  {/if}
                </div>
              </div>
              <div class="row-control">
                <Switch label="Show edge tab at rest" disabled={!edgeDocked} bind:checked={s.edgeSliver} onchange={save} />
              </div>
            </div>
            <div class="row">
              <div>
                <div class="row-label">Assistant responses</div>
                <div class="row-help">
                  {#if s.assistantPosition === "topCenter"}Docks flush to the top edge of the screen as a macOS-style notch while working and answering.
                  {:else if s.assistantPosition === "bottomCenter"}Appears as a floating obsidian card above the taskbar.
                  {:else}Follows the pill's top notch or bottom position.{/if}
                </div>
              </div>
              <div class="row-control">
                <Segmented
                  label="Assistant responses"
                  bind:value={s.assistantPosition}
                  onchange={save}
                  options={[
                    { value: "withPill", label: "With pill" },
                    { value: "topCenter", label: "Top notch" },
                    { value: "bottomCenter", label: "Bottom" },
                  ]}
                />
              </div>
            </div>
            <div class="row">
              <div>
                <div class="row-label">Dictation visual</div>
                <div class="row-help">
                  {#if s.voiceVisual === "bars"}Living accent orb paired with symmetrical liquid precision bars.
                  {:else if s.voiceVisual === "halftone"}Vellum's classic stepped halftone dot wave.
                  {:else}Living Parchment Wisp companion paired with a luminous velvet silk acoustic ribbon.{/if}
                </div>
              </div>
              <div class="row-control">
                <Segmented
                  label="Dictation visual"
                  bind:value={s.voiceVisual}
                  onchange={save}
                  options={[
                    { value: "aurora", label: "Aurora" },
                    { value: "bars", label: "Bars" },
                    { value: "halftone", label: "Halftone" },
                  ]}
                />
              </div>
            </div>
            <div class="row">
              <div>
                <div class="row-label">Notch surface</div>
                <div class="row-help">
                  {#if s.notchSurface === "obsidian"}Pure jet-black MacBook notch housing with strictly matte obsidian inner cards.
                  {:else}Pure jet-black notch housing with a subtle ambient accent horizon glow inside expanded cards.{/if}
                </div>
              </div>
              <div class="row-control">
                <Segmented
                  label="Notch surface"
                  bind:value={s.notchSurface}
                  onchange={save}
                  options={[
                    { value: "atmospheric", label: "Atmospheric" },
                    { value: "obsidian", label: "Obsidian" },
                  ]}
                />
              </div>
            </div>
            <div class="row">
              <div>
                <div class="row-label">Live dictation preview</div>
                <div class="row-help">
                  Streams words live as you speak across Dictate, Edit, and Ask ({dgMasked ? "Deepgram Nova-3" : "built-in Windows Speech + fast OpenRouter refinement"}), then finishes with full OpenRouter STT &amp; live cleanup on release.
                </div>
              </div>
              <div class="row-control">
                <Switch
                  label="Live dictation preview"
                  checked={s.livePreview}
                  onchange={(on) => {
                    s.livePreview = on;
                    save();
                  }}
                />
              </div>
            </div>
            {#if s.livePreview}
              <div class="row stack">
                <div class="dg-head">
                  <div>
                    <div class="row-label">Deepgram streaming key <span class="dg-opt">(optional)</span></div>
                    <div class="row-help">
                      {#if dgMasked}Connected (<span class="mono">{dgMasked}</span>){dgFromEnv ? " via DEEPGRAM_API_KEY" : ""}. Used for sub-200 ms live word preview while speaking.
                      {:else}Add your own Deepgram API key for studio-grade real-time Nova-3 streaming while speaking. Leave blank to use free local Windows Speech.{/if}
                    </div>
                  </div>
                  {#if !dgFromEnv}
                    <div class="dg-actions">
                      <button class="btn sm" type="button" onclick={() => { dgOpen = !dgOpen; dgInput = ""; }}>
                        {dgOpen ? "Cancel" : dgMasked ? "Replace key" : "Add key"}
                      </button>
                      {#if dgMasked && !dgOpen}
                        <button
                          class="btn sm danger"
                          type="button"
                          disabled={dgBusy}
                          onclick={async () => {
                            dgBusy = true;
                            try {
                              const r = await api.setDeepgramKey("");
                              dgMasked = r.masked;
                              dgFromEnv = r.fromEnv;
                              toast("Deepgram key removed", "info");
                            } catch (e) {
                              toast(String(e), "error");
                            } finally {
                              dgBusy = false;
                            }
                          }}>Remove</button
                        >
                      {/if}
                    </div>
                  {/if}
                </div>
                {#if dgOpen && !dgFromEnv}
                  <form
                    class="dg-form"
                    onsubmit={async (e) => {
                      e.preventDefault();
                      const v = dgInput.trim();
                      if (!v) return;
                      dgBusy = true;
                      try {
                        const r = await api.setDeepgramKey(v);
                        dgMasked = r.masked;
                        dgFromEnv = r.fromEnv;
                        dgInput = "";
                        dgOpen = false;
                        toast("Deepgram streaming key saved");
                      } catch (err) {
                        toast(String(err), "error");
                      } finally {
                        dgBusy = false;
                      }
                    }}
                  >
                    <input class="input sm mono" type="password" placeholder="Deepgram API key" bind:value={dgInput} autocomplete="off" spellcheck="false" />
                    <button class="btn sm primary" type="submit" disabled={dgBusy || !dgInput.trim()}>{dgBusy ? "Saving…" : "Save key"}</button>
                  </form>
                {/if}
              </div>
            {/if}
            <div class="row stack colour">
              <div class="colour-head">
                <div>
                  <div class="row-label">Accent color</div>
                  <div class="row-help">Highlights live activity: the Parchment Wisp companion, waveform accents, and cleanup rewrites.</div>
                </div>
                <!-- The pick seen where it lives: a small copy of the listening pill/notch. -->
                <span class="pill-preview" class:compact={s.pillStyle !== "dock"} aria-hidden="true">
                  {#if s.voiceVisual === "halftone"}
                    <span class="pp-lead"><ActionGlyph action="dictate" size={13} /></span>
                    <span class="pp-voice" style:clip-path={VOICE}></span>
                  {:else}
                    <VoiceOrb size={20} state="listening" level={0.45} />
                    {#if s.voiceVisual === "bars"}
                      <span class="pp-reeds">{#each [2, 5, 9, 13, 15, 11, 14, 8, 4, 2] as h, i (i)}<i style:height="{h}px"></i>{/each}</span>
                    {:else}
                      <svg class="pp-silk" viewBox="0 0 64 20">
                        <defs>
                          <linearGradient id="pp-silk-veil" x1="0" y1="0" x2="0" y2="1">
                            <stop offset="0" style:stop-color="var(--live-2)" stop-opacity="0.3" />
                            <stop offset="0.5" style:stop-color="var(--live)" stop-opacity="0.18" />
                            <stop offset="1" style:stop-color="var(--live-deep)" stop-opacity="0.04" />
                          </linearGradient>
                          <linearGradient id="pp-silk-fold" x1="0" y1="0" x2="0" y2="1">
                            <stop offset="0" style:stop-color="var(--live-pale)" stop-opacity="0.4" />
                            <stop offset="0.42" style:stop-color="var(--live-2)" stop-opacity="0.16" />
                            <stop offset="1" style:stop-color="var(--live-deep)" stop-opacity="0.02" />
                          </linearGradient>
                          <linearGradient id="pp-silk-echo" x1="0" y1="0" x2="1" y2="0">
                            <stop offset="0" style:stop-color="var(--live-2)" stop-opacity="0" />
                            <stop offset="0.2" style:stop-color="var(--live-2)" stop-opacity="0.46" />
                            <stop offset="0.5" style:stop-color="var(--live-pale)" stop-opacity="0.54" />
                            <stop offset="0.82" style:stop-color="var(--live)" stop-opacity="0.42" />
                            <stop offset="1" style:stop-color="var(--live)" stop-opacity="0" />
                          </linearGradient>
                          <linearGradient id="pp-silk-crest" x1="0" y1="0" x2="1" y2="0">
                            <stop offset="0" stop-color="#ffffff" stop-opacity="0" />
                            <stop offset="0.12" style:stop-color="var(--live-pale)" stop-opacity="0.55" />
                            <stop offset="0.32" stop-color="#ffffff" stop-opacity="0.92" />
                            <stop offset="0.5" stop-color="#fff8ec" stop-opacity="1" />
                            <stop offset="0.7" stop-color="#ffffff" stop-opacity="0.9" />
                            <stop offset="0.9" style:stop-color="var(--live-pale)" stop-opacity="0.5" />
                            <stop offset="1" stop-color="#ffffff" stop-opacity="0" />
                          </linearGradient>
                          <linearGradient id="pp-silk-glint" x1="0" y1="0" x2="1" y2="0">
                            <stop offset="0.26" stop-color="#ffffff" stop-opacity="0" />
                            <stop offset="0.48" stop-color="#fffdf6" stop-opacity="0.9" />
                            <stop offset="0.7" stop-color="#ffffff" stop-opacity="0" />
                          </linearGradient>
                        </defs>
                        <path
                          d="M 0 10 C 10 9.6, 16 4.6, 26 5.2 C 36 5.8, 42 9.2, 50 7.6 C 56 6.6, 60 9.2, 64 10 C 58 11, 54 12.6, 47 12.4 C 38 12.2, 32 15.6, 22 14.8 C 13 14.2, 7 10.6, 0 10 Z"
                          fill="url(#pp-silk-veil)"
                        />
                        <path
                          d="M 4 10 C 12 9, 20 7.4, 30 8.4 C 40 9.4, 46 6, 54 7.2 C 58 7.8, 61 9.4, 62 10 C 56 10.8, 50 11.2, 42 10.8 C 32 10.4, 22 12.6, 12 11.6 C 8 11.2, 6 10.4, 4 10 Z"
                          fill="url(#pp-silk-fold)"
                        />
                        <path class="s-line" d="M 3 10 C 12 12.6, 20 13.4, 30 11 C 40 8.6, 48 12.2, 61 10" stroke="url(#pp-silk-echo)" stroke-width="0.8" />
                        <path class="s-line" d="M 2 10 C 12 8.6, 18 5.4, 28 7.4 C 38 9.4, 44 11.6, 52 9 C 56 7.8, 59 9.2, 62 10" stroke="url(#pp-silk-crest)" stroke-width="1.2" />
                        <path
                          class="s-line"
                          d="M 2 10 C 12 8.6, 18 5.4, 28 7.4 C 38 9.4, 44 11.6, 52 9 C 56 7.8, 59 9.2, 62 10"
                          stroke="url(#pp-silk-glint)"
                          stroke-width="0.5"
                          transform="translate(0 -0.45)"
                        />
                      </svg>
                    {/if}
                  {/if}
                  <span class="pp-word">Listening</span>
                </span>
              </div>
              <AccentPicker bind:hue={s.accentHue} onchange={save} />
            </div>
          </div>

          <h3 class="group-title">Motion and units</h3>
          <div class="rows">
            <div class="row">
              <div>
                <div class="row-label">Motion</div>
                <div class="row-help">Match Windows follows Windows Settings › Accessibility › Visual effects › Animation effects. Reduced disables motion while keeping subtle loading pulses.</div>
              </div>
              <div class="row-control">
                <Segmented
                  label="Motion"
                  bind:value={s.motion}
                  onchange={(v) => {
                    applyMotion(v);
                    save();
                  }}
                  options={[{ value: "system", label: "Match Windows" }, { value: "full", label: "Full" }, { value: "reduced", label: "Reduced" }]}
                />
              </div>
            </div>
            <div class="row">
              <div><div class="row-label">Temperature</div><div class="row-help">Used for weather answers, with matching wind and rain units.</div></div>
              <div class="row-control">
                <Segmented label="Temperature" bind:value={s.temperatureUnit} onchange={save} options={[{ value: "fahrenheit", label: "°F" }, { value: "celsius", label: "°C" }]} />
              </div>
            </div>
            <div class="row">
              <div><div class="row-label">Clock</div><div class="row-help">Used for reminders, alarms, calendar events, and spoken times.</div></div>
              <div class="row-control">
                <Segmented label="Clock" bind:value={s.clockFormat} onchange={save} options={[{ value: "12h", label: "12-hour" }, { value: "24h", label: "24-hour" }]} />
              </div>
            </div>
          </div>
        {:else if active === "about"}
          <div class="rows">
            <div class="row">
              <div>
                <div class="row-label">Vellum {app?.version ?? ""}</div>
                <div class="row-help num">
                  {#if app}Using {app.workingSetMb.toFixed(0)} MB of memory across {app.processes} processes, including this window. Closing this window keeps Vellum running in the system tray.{/if}
                </div>
              </div>
              <div class="row-control">
                <button class="btn sm quiet" onclick={refreshApp} disabled={measuring}>{#if measuring}<Loader />Measuring…{:else}Refresh{/if}</button>
                <button class="btn sm" onclick={() => api.openDataDir()}><Icon name="external" size={14} />Data folder</button>
              </div>
            </div>
          </div>

          <h3 class="group-title">Updates</h3>
          {#if updates.available}
            {@const u = updates.available}
            <!-- A new version: what it is, what installing does, then the release's own notes. -->
            <div class="folio upd">
              <div class="row upd-head">
                <div>
                  <div class="row-label num">Vellum {u.version} is ready to install</div>
                  <div class="row-help num">
                    You're on {u.current}. Vellum closes, installs the update, and reopens in a few seconds. Your settings, history, and notes stay intact.
                  </div>
                </div>
                <div class="row-control">
                  <button class="btn sm primary" onclick={() => updates.install()} disabled={updates.installing}>
                    {#if updates.installing}
                      <Loader /><span class="num">{updates.percent == null ? "Downloading…" : updates.percent >= 100 ? "Installing…" : `Downloading ${updates.percent}%`}</span>
                    {:else}
                      <Icon name="update" size={14} />Update and restart
                    {/if}
                  </button>
                </div>
              </div>
              {#if updates.installing}
                <div class="upd-meter" role="progressbar" aria-label="Downloading the update" aria-valuemin={0} aria-valuemax={100} aria-valuenow={updates.percent ?? undefined}>
                  <i style:transform="scaleX({(updates.percent ?? 0) / 100})"></i>
                </div>
              {/if}
              {#if u.notes}
                <div class="upd-notes">
                  <div class="upd-notes-title">What's new</div>
                  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                  <div class="upd-md" onclick={openNoteLink}>{@html renderMarkdown(withoutOwnTitle(u.notes))}</div>
                </div>
              {/if}
            </div>
          {:else}
            <div class="rows">
              <div class="row">
                <div>
                  {#if updates.status?.checking}
                    <div class="row-label">Checking for updates…</div>
                    <div class="row-help">Looking for a newer version on GitHub.</div>
                  {:else if updates.status?.error}
                    <div class="row-label upd-state"><Icon name="info" size={14} />Could not check for updates</div>
                    <div class="row-help">{updates.status.error}</div>
                  {:else if updates.status?.checkedMs}
                    <div class="row-label upd-state"><Icon name="check" size={14} />Vellum is up to date</div>
                    <div class="row-help num">Checked {checkedAt(updates.status.checkedMs)}. Vellum looks again every six hours.</div>
                  {:else}
                    <div class="row-label">Automatic updates</div>
                    <div class="row-help">Vellum checks for a new version when it starts and every six hours.</div>
                  {/if}
                </div>
                <div class="row-control">
                  <button class="btn sm quiet" onclick={() => updates.check()} disabled={!!updates.status?.checking}>
                    {#if updates.status?.checking}<Loader />Checking…{:else}<Icon name="refresh" size={14} />Check now{/if}
                  </button>
                </div>
              </div>
            </div>
          {/if}
        {/if}
      </section>
    {/key}
    {/if}
  </div>
</div>

<Confirm
  bind:open={confirmRemove}
  title="Remove OpenRouter API key?"
  body="Dictation will stop working until you add a new key. The saved key will be deleted from Windows Credential Manager."
  confirm="Remove key"
  onconfirm={removeKey}
/>

<style>
  /* Two panes under the top bar: the sections on the left, one section on the right. The page
     pane scrolls; the sub-nav stays put beside it. */
  .settings {
    display: grid;
    grid-template-columns: 184px minmax(0, 1fr);
    min-height: calc(100vh - 44px);
  }

  /* ---------- the sub-nav: a field that finds any setting, then the main rail's rows, one size
     down. It stays put while the section beside it scrolls. ---------- */
  .sub {
    position: sticky;
    top: 0;
    align-self: start;
    height: calc(100vh - 44px);
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 10px 16px;
    border-right: 1px solid var(--border-subtle);
    overflow-y: auto;
  }
  .find {
    flex: none;
    max-width: none;
  }
  .sub-nav {
    --plate-r: 7px;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .sub-head {
    padding: 14px 10px 5px;
    color: var(--text-3);
    font: 500 var(--t-2xs) / 1.2 var(--face-ui);
    letter-spacing: 0.01em;
  }

  /* ---------- what "Find a setting" found: one row a setting, where it lives at its end ---------- */
  .hits {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .hits li + li {
    border-top: 1px solid var(--border-subtle);
  }
  /* ---------- the cleanup model picker: a small table of measured models ---------- */
  .model-top {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--s-4);
  }
  .models {
    display: grid;
    border: 1px solid var(--border-subtle);
    border-radius: var(--r-md);
    overflow: hidden;
  }
  .m-head,
  .m {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 62px 76px 66px 86px;
    align-items: center;
    gap: 8px;
    padding: 0 12px 0 14px;
    text-align: right;
  }
  .m-head {
    height: 28px;
    color: var(--text-3);
    font: 500 11px / 1 var(--face-ui);
    background: rgb(0 0 0 / 0.2);
  }
  .m-head span:first-child,
  .m-name {
    text-align: left;
  }
  .m {
    appearance: none;
    position: relative;
    height: 34px;
    border: 0;
    border-top: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-2);
    font: 450 12.5px / 1 var(--face-ui);
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .m:hover {
    background: rgb(255 255 255 / 0.03);
  }
  .m:focus-visible {
    outline-offset: -2px;
  }
  .m-name {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .m-name b {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
    font-weight: 550;
  }
  .m-def {
    flex: none;
    color: var(--text-3);
    font-size: 11px;
  }
  /* The model in use: lit like the rail's chosen row, with the same pearl sliver. */
  .m.on {
    background: var(--rail-row-selected);
    color: var(--text);
  }
  .m.on::before {
    content: "";
    position: absolute;
    left: 0;
    top: 10px;
    width: 2px;
    height: 14px;
    border-radius: 0 2px 2px 0;
    background: var(--primary-bg);
  }
  .m-note {
    max-width: 78ch;
  }
  @media (max-width: 1040px) {
    .model-top {
      grid-template-columns: minmax(0, 1fr);
      gap: var(--s-3);
    }
    .m-head,
    .m {
      grid-template-columns: minmax(0, 1fr) 46px 56px 54px 76px;
      gap: 6px;
      padding: 0 10px 0 12px;
    }
  }
  .dg-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    width: 100%;
  }
  .dg-opt {
    font-weight: 450;
    color: var(--text-3);
  }
  .dg-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }
  .dg-form {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    margin-top: 8px;
  }
  .dg-form .input {
    flex: 1;
    min-width: 0;
  }
  @media (forced-colors: active) {
    .models,
    .m {
      border-color: CanvasText;
    }
    .m.on {
      background: Highlight;
      color: HighlightText;
      forced-color-adjust: none;
    }
    .m.on .m-name b,
    .m.on .m-def {
      color: HighlightText;
    }
  }
  .hit {
    appearance: none;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 44px;
    padding: 0 12px 0 16px;
    border: 0;
    background: transparent;
    color: var(--text);
    font: 550 var(--t-sm) / 1.3 var(--face-ui);
    text-align: left;
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .hit:hover {
    background: rgb(255 255 255 / 0.035);
  }
  .hit:focus-visible {
    outline-offset: -2px;
  }
  .hit-name {
    min-width: 0;
  }
  /* The matched letters, in pearl like the palette's: a match is found text, not a live state. */
  .hit mark {
    padding: 0 1px;
    border-radius: 3px;
    background: rgb(255 255 255 / 0.14);
    color: var(--text);
  }
  .dg-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    width: 100%;
  }
  .dg-opt {
    font-weight: 450;
    color: var(--text-3);
  }
  .dg-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }
  .dg-form {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    margin-top: 8px;
  }
  .dg-form .input {
    flex: 1;
    min-width: 0;
  }
  @media (forced-colors: active) {
    .hit mark {
      background: Mark;
      color: MarkText;
    }
  }
  .hit-where {
    margin-left: auto;
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--text-3);
    font-weight: 450;
    font-size: var(--t-xs);
  }
  /* The row a found setting lives in: a pearl rim for a moment (it is where you asked to go, not
     something live, so it takes no colour). */
  .sec :global(.row.found) {
    box-shadow: inset 0 0 0 1px rgb(var(--accent-rgb) / 0.42);
    background: rgb(255 255 255 / 0.03);
  }
  .sec :global(.row) {
    transition:
      box-shadow 400ms var(--ease-std),
      background 400ms var(--ease-std);
  }
  .sub-row {
    appearance: none;
    display: flex;
    align-items: center;
    gap: 9px;
    height: 30px;
    padding: 0 8px 0 10px;
    border: 0;
    border-radius: 7px;
    background: transparent;
    color: var(--text-2);
    font: 500 var(--t-sm) / 1 var(--face-ui);
    letter-spacing: -0.005em;
    text-align: left;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .sub-row :global(.icon) {
    color: #7c7c85;
    transition: color var(--dur-fast) var(--ease-std);
  }
  .sub-label {
    text-box: trim-both cap alphabetic;
  }
  .sub-row:hover {
    background: var(--rail-row-hover);
    color: var(--text);
  }
  .sub-row:hover :global(.icon),
  .sub-row.on :global(.icon) {
    color: var(--text);
  }
  .sub-row:active {
    background: var(--rail-row-active);
  }
  /* The chosen row's fill is the plate behind it (lib/plate.ts), which slides between rows. */
  .sub-row.on,
  .sub-row.on:hover,
  .sub-row.on:active {
    background: transparent;
    color: #fff;
    font-weight: 550;
  }
  .sub-row:focus-visible {
    outline-offset: -2px;
  }
  .sub-badge {
    margin-left: auto;
    display: grid;
    place-items: center;
  }
  .sub-row .sub-badge :global(.icon) {
    color: var(--warn);
  }
  .sub-row .sub-badge.out :global(.icon) {
    color: var(--danger);
  }

  /* ---------- the section ---------- */
  .body {
    min-width: 0;
    container: set / inline-size;
  }
  .sec {
    /* The right-column control rail: every select and text field in a row is this wide, so
       their edges line up down the page. */
    --ctl: 288px;
    /* centred in the right pane, so a wide window doesn't leave the column hugging the sub-nav */
    max-width: 740px;
    margin: 0 auto;
    padding: 24px 32px 48px;
    animation: sec-in 140ms var(--ease-out) backwards;
  }
  @keyframes sec-in {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }
  .sec-head {
    margin-bottom: 18px;
  }
  .sec-title {
    margin: 0;
    font: 650 20px / 1.2 var(--face-ui);
    letter-spacing: -0.024em;
    color: var(--text);
  }
  .sec-lede {
    margin: 4px 0 0;
    color: var(--text-2);
    font-size: var(--t-sm);
    font-weight: 450;
  }
  .ctl {
    width: var(--ctl);
  }
  .mono {
    font-family: var(--face-mono);
    font-size: 12.5px;
  }
  .hint-i {
    display: inline-flex;
    vertical-align: -2px;
    margin-left: 4px;
    color: var(--text-3);
    cursor: help;
  }
  .msg {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    color: var(--danger);
    font-size: var(--t-sm);
  }
  .msg.ok {
    color: var(--ok);
  }
  .msg.pad {
    padding: 10px 16px;
    border-top: 1px solid var(--border-subtle);
  }

  /* ---------- account: one ledger card ---------- */
  .acct {
    overflow: hidden;
  }
  .acct.low {
    border-color: rgb(var(--warn-rgb) / 0.3);
  }
  .acct.out {
    border-color: rgb(var(--danger-rgb) / 0.38);
  }
  .who {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding: 14px 12px 14px 16px;
  }
  /* The key is in: a bare shield and its check, white, the check drawn once. */
  .seal {
    flex: none;
    display: grid;
    place-items: center;
    margin-top: -1px;
    color: var(--ok);
  }
  .seal :global(path:last-child) {
    stroke-dasharray: 12;
    stroke-dashoffset: 0;
    animation: tick 520ms var(--ease-out) 200ms backwards;
  }
  @keyframes tick {
    from {
      stroke-dashoffset: 12;
    }
  }
  .who-text {
    min-width: 0;
    flex: 1;
  }
  .conn {
    font-weight: 600;
    color: var(--text);
  }
  .keyid {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 5px;
    font: 500 12.5px / 1 var(--face-mono);
    color: var(--text-2);
  }
  .dots {
    display: inline-flex;
    gap: 3px;
  }
  .dots i {
    width: 4px;
    height: 4px;
    border-radius: 2px;
    background: var(--text-4);
  }
  .label {
    margin-left: 4px;
    color: var(--text-3);
    font: 500 var(--t-xs) / 1 var(--face-ui);
  }
  .vault {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-top: 8px;
    color: var(--text-3);
    font-size: var(--t-xs);
  }
  .who-acts {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: none;
  }
  .chev {
    display: inline-flex;
    color: var(--text-3);
    transition: transform var(--dur-panel) var(--ease-out);
  }
  .chev.open {
    transform: rotate(90deg);
  }

  /* The key form: the whole card when there's no key yet; a recessed drawer under the identity
     when you replace one. */
  .keybox {
    display: grid;
    gap: 12px;
    padding: 16px;
  }
  .keybox.drawer {
    background: var(--bg-well);
    border-top: 1px solid var(--border-subtle);
    animation: drawer-in 180ms var(--ease-out) backwards;
  }
  @keyframes drawer-in {
    from {
      opacity: 0;
      transform: translateY(-3px);
    }
  }
  .keyform {
    display: flex;
    gap: var(--s-2);
    max-width: 560px;
  }

  .bal {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 16px 12px;
    border-top: 1px solid var(--border-subtle);
  }
  .bal-top {
    display: flex;
    align-items: baseline;
    gap: 10px;
    flex-wrap: wrap;
  }
  .amount {
    font: 650 30px / 1 var(--face-ui);
    letter-spacing: -0.03em;
    color: var(--text);
  }
  .amount.sm {
    font-size: 19px;
    letter-spacing: -0.015em;
  }
  .low .amount {
    color: var(--warn);
  }
  .out .amount {
    color: var(--danger);
  }
  .bal-hero {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
  }
  .bal-primary {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .bal-sub {
    color: var(--text-3);
    font: 450 var(--t-xs) / 1.2 var(--face-ui);
  }
  .bal-runway-stat {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 3px;
    text-align: right;
  }
  .br-val {
    color: var(--text);
    font: 600 var(--t-sm) / 1.15 var(--face-ui);
  }
  .br-at {
    color: var(--text-3);
    font: 450 11px / 1.2 var(--face-ui);
  }
  .of {
    color: var(--text-3);
    font-size: var(--t-sm);
  }
  .bal-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    margin: 4px -18px 0;
    border-top: 1px solid var(--border-subtle);
    border-bottom: 1px solid var(--border-subtle);
  }
  .bal-cell {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    padding: 13px 18px;
  }
  .bal-cell + .bal-cell {
    border-left: 1px solid var(--border-subtle);
  }
  .bal-cell dt {
    color: var(--text-3);
    font: 500 11.5px / 1.2 var(--face-ui);
  }
  .bal-cell dd {
    margin: 0;
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 6px;
  }
  .bal-cell strong {
    color: var(--text);
    font: 620 17px / 1.15 var(--face-ui);
    letter-spacing: -0.02em;
  }
  .bc-sub {
    color: var(--text-3);
    font: 450 var(--t-xs) / 1.2 var(--face-ui);
  }
  .bc-muted {
    color: var(--text-2);
    font: 500 var(--t-sm) / 1.2 var(--face-ui);
  }
  .bc-act {
    margin-top: 2px;
    font-size: var(--t-xs);
  }
  .bal-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .bal-spend {
    color: var(--text-3);
    font: 450 var(--t-xs) / 1.2 var(--face-ui);
  }
  @container (max-width: 480px) {
    .bal-grid {
      grid-template-columns: minmax(0, 1fr);
    }
    .bal-cell + .bal-cell {
      border-left: 0;
      border-top: 1px solid var(--border-subtle);
    }
  }
  /* The runway: a 4px pearl bar; amber when low, rose when out. Credit isn't live, so it never
     takes the main colour. */
  .meter {
    height: 4px;
    border-radius: 2px;
    background: rgb(255 255 255 / 0.08);
    overflow: hidden;
  }
  .meter i {
    display: block;
    height: 100%;
    border-radius: 2px;
    background: linear-gradient(90deg, var(--text-3), var(--text));
    transform-origin: left;
    transition: transform 700ms var(--ease-out);
    animation: fill 900ms var(--ease-out) 120ms backwards;
  }
  .low .meter i {
    background: var(--warn);
  }
  .out .meter i {
    background: var(--danger);
  }
  @keyframes fill {
    from {
      transform: scaleX(0);
    }
  }
  .runway {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    line-height: 1.45;
    color: var(--text-2);
    font-size: var(--t-sm);
  }
  .runway :global(.icon) {
    color: var(--text);
    margin-top: 2px;
    flex: none;
  }
  .low .runway :global(.icon) {
    color: var(--warn);
  }
  .runway.err,
  .runway.err :global(.icon),
  .out .runway :global(.icon) {
    color: var(--danger);
  }
  .refresh {
    appearance: none;
    align-self: flex-start;
    margin: 0 0 0 -8px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text-3);
    font: 500 var(--t-xs) / 1 var(--face-ui);
    cursor: pointer;
    transition:
      background var(--dur-fast),
      color var(--dur-fast);
  }
  .refresh:hover {
    background: rgb(255 255 255 / 0.06);
    color: var(--text);
  }
  .refresh.spin :global(.icon) {
    animation: spin 900ms linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  /* ---------- general › main colour ---------- */
  .colour {
    gap: 14px;
  }
  .colour-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
  }
  /* A small copy of the overlay's listening pill: near-black, ringed in the main colour, the
     mode badge with the dictate glyph, its dotted voice held still, and the word. */
  .pill-preview {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    padding: 0 12px 0 3px;
    border-radius: var(--r-pill);
    background: #09090b;
    box-shadow:
      0 0 0 1px rgb(var(--live-rgb) / 0.65),
      0 0 0 4px rgb(var(--live-rgb) / 0.12),
      inset 0 1px 0 rgb(255 255 255 / 0.08);
    transition: box-shadow 180ms var(--ease-std);
  }
  .pill-preview.compact {
    height: 30px;
    padding: 0 10px 0 4px;
    gap: 6px;
  }
  .pill-preview.compact .pp-lead {
    width: 21px;
    height: 21px;
  }
  /* A new swatch recolours the whole copy together, over the same 180ms: the ring, the lead disc
     and the dots. */
  .pp-lead {
    width: 24px;
    height: 24px;
    display: grid;
    place-items: center;
    border-radius: var(--r-pill);
    color: var(--live-pale);
    background: #131317;
    box-shadow: inset 0 0 0 1px rgb(var(--live-2-rgb) / 0.35);
    transition:
      color 180ms var(--ease-std),
      box-shadow 180ms var(--ease-std);
  }
  /* The overlay's voice at five rows: a pearl middle row, the main colour outwards. The coloured
     rows are fills seen through a mask of dots (a fill can ease to a new colour; a gradient
     cannot), so they recolour with the ring instead of snapping. */
  .pp-voice {
    position: relative;
    flex: none;
    width: 62px;
    height: 20px;
    background: radial-gradient(circle at 1px 2px, #f4f4f6 0 1px, transparent 1.4px) 0 8px / 4px 4px repeat-x;
  }
  .pp-voice::before,
  .pp-voice::after {
    content: "";
    position: absolute;
    inset: 0;
    transition: background-color 180ms var(--ease-std);
  }
  .pp-voice::before {
    background-color: var(--live-2);
    -webkit-mask:
      radial-gradient(circle at 1px 2px, #000 0 1px, transparent 1.4px) 0 4px / 4px 4px repeat-x,
      radial-gradient(circle at 1px 2px, #000 0 1px, transparent 1.4px) 0 12px / 4px 4px repeat-x;
    mask:
      radial-gradient(circle at 1px 2px, #000 0 1px, transparent 1.4px) 0 4px / 4px 4px repeat-x,
      radial-gradient(circle at 1px 2px, #000 0 1px, transparent 1.4px) 0 12px / 4px 4px repeat-x;
  }
  .pp-voice::after {
    background-color: var(--live);
    -webkit-mask:
      radial-gradient(circle at 1px 2px, #000 0 1px, transparent 1.4px) 0 0 / 4px 4px repeat-x,
      radial-gradient(circle at 1px 2px, #000 0 1px, transparent 1.4px) 0 16px / 4px 4px repeat-x;
    mask:
      radial-gradient(circle at 1px 2px, #000 0 1px, transparent 1.4px) 0 0 / 4px 4px repeat-x,
      radial-gradient(circle at 1px 2px, #000 0 1px, transparent 1.4px) 0 16px / 4px 4px repeat-x;
  }
  .pp-word {
    color: var(--text);
    font: 500 12px / 1 var(--face-ui);
  }
  /* The Aurora visual held still: the overlay's silk layers (veil, fold, accent echo, pearl crest
     and its glint) drawn once at this size. */
  .pp-silk {
    flex: none;
    width: 64px;
    height: 20px;
    overflow: visible;
  }
  .pp-silk .s-line {
    fill: none;
    stroke-linecap: round;
  }
  /* The Bars visual held still: machined pearl reeds with tips catching the main colour. */
  .pp-reeds {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 3px;
    height: 20px;
    padding: 0 2px;
  }
  .pp-reeds i {
    display: block;
    width: 2px;
    border-radius: 999px;
    background: linear-gradient(180deg, var(--live-2) 0%, #f1f1f5 24%, #ffffff 50%, #c4c4ce 76%, var(--live) 100%);
  }

  /* ---------- narrow: a row with a wide control puts it under its words; a switch and a short
     two-option segmented control stay beside them ---------- */
  @container set (max-width: 600px) {
    .sec {
      padding: 20px 20px 40px;
    }
    .sec :global(.row:not(.stack):has(.select, .seg:not(.short), .input, .row-control > :nth-child(2))) {
      grid-template-columns: minmax(0, 1fr);
      gap: 10px;
    }
    .sec :global(.row:has(.select, .seg:not(.short), .input, .row-control > :nth-child(2)) .row-control) {
      justify-content: flex-start;
      flex-wrap: wrap;
    }
    .sec :global(.select),
    .sec :global(.input) {
      max-width: 100%;
    }
    .colour-head {
      flex-direction: column;
      align-items: flex-start;
      gap: 12px;
    }
    .colour :global(.accent) {
      justify-items: start;
    }
    .who {
      flex-wrap: wrap;
    }
    .who-acts {
      width: 100%;
      padding-left: 22px;
    }
  }
  @media (max-width: 960px) {
    .settings {
      grid-template-columns: 164px minmax(0, 1fr);
    }
  }

  /* ---------- About › Updates ---------- */
  .upd {
    overflow: hidden;
  }
  .upd-state {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .upd-state :global(.icon) {
    color: var(--text);
  }
  /* Download progress: a 2px pearl hairline under the head (an update isn't live, so it never
     takes the main colour). */
  .upd-meter {
    height: 2px;
    background: rgb(255 255 255 / 0.08);
  }
  .upd-meter i {
    display: block;
    height: 100%;
    background: var(--primary-bg);
    transform-origin: left;
    transition: transform 160ms linear;
  }
  .upd-notes {
    padding: 12px var(--s-4) 14px;
    border-top: 1px solid var(--border-subtle);
  }
  .upd-notes-title {
    margin-bottom: 8px;
    color: var(--text-2);
    font: 550 var(--t-xs) / 1.3 var(--face-ui);
  }
  /* The release's own notes: the interface face at row size, scrolling past about twelve lines. */
  .upd-md {
    max-height: 232px;
    overflow-y: auto;
    color: var(--text-2);
    font-size: var(--t-sm);
    line-height: 1.55;
    user-select: text;
    text-wrap: pretty;
  }
  .upd-md :global(p),
  .upd-md :global(:is(ul, ol)) {
    margin: 0 0 0.6em;
  }
  .upd-md :global(:is(ul, ol)) {
    padding-left: 1.3em;
  }
  .upd-md :global(li) {
    margin: 0.1em 0;
  }
  .upd-md :global(li::marker) {
    color: var(--text-4);
  }
  .upd-md :global(:is(h3, h4, h5)) {
    margin: 0.9em 0 0.3em;
    color: var(--text);
    font: 600 var(--t-sm) / 1.3 var(--face-ui);
  }
  .upd-md :global(:is(h3, h4, h5):first-child) {
    margin-top: 0;
  }
  .upd-md :global(> :last-child) {
    margin-bottom: 0;
  }
  .upd-md :global(strong) {
    color: var(--text);
    font-weight: 600;
  }
  .upd-md :global(code) {
    padding: 1px 5px;
    border-radius: 5px;
    background: var(--bg-well);
    box-shadow: inset 0 0 0 1px var(--border-subtle);
    font: 400 0.88em / 1.4 var(--face-mono, monospace);
  }
  .upd-md :global(a) {
    color: var(--text);
    text-decoration: underline;
    text-decoration-color: var(--border-strong);
    text-underline-offset: 2px;
  }
  .upd-md :global(a:hover) {
    text-decoration-color: currentColor;
  }
  .dg-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    width: 100%;
  }
  .dg-opt {
    font-weight: 450;
    color: var(--text-3);
  }
  .dg-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }
  .dg-form {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    margin-top: 8px;
  }
  .dg-form .input {
    flex: 1;
    min-width: 0;
  }
  /* Live desktop widget layout preview in Settings › Appearance (16:9 monitor silhouette,
     strictly neutral obsidian desktop, pure CSS, zero idle animations). */
  .dim-row .row-label,
  .dim-row .row-help {
    opacity: 0.52;
  }
  .desk-preview {
    margin-bottom: 12px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    padding: 12px;
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .dp-screen {
    position: relative;
    flex: none;
    width: 248px;
    height: 140px;
    border-radius: 8px;
    overflow: hidden;
    background:
      radial-gradient(85% 90% at 24% 16%, rgb(255 255 255 / 0.05), transparent 62%),
      linear-gradient(180deg, #17171d 0%, #101015 100%);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.08),
      inset 0 1px 0 rgb(255 255 255 / 0.09);
  }
  .dp-top-notch {
    position: absolute;
    top: 0;
    left: 50%;
    transform: translateX(-50%);
    width: 68px;
    padding: 3px 4px 4px;
    border-radius: 0 0 8px 8px;
    background: #000000;
    transition: width 220ms var(--ease-out);
  }
  .dp-top-notch.expanded {
    width: 118px;
    border-radius: 0 0 11px 11px;
  }
  .dp-top-notch.style-compact:not(.expanded) {
    width: 54px;
  }
  .dp-top-notch.style-minimal:not(.expanded) {
    width: 42px;
    padding-bottom: 2px;
  }
  .dp-ear {
    position: absolute;
    top: 0;
    width: 7px;
    height: 7px;
    overflow: hidden;
  }
  .dp-ear::before {
    content: "";
    position: absolute;
    inset: 0;
    background: radial-gradient(circle at 0 100%, transparent 6.5px, #000000 7px);
  }
  .dp-ear.left {
    left: -6.5px;
  }
  .dp-ear.right {
    right: -6.5px;
    transform: scaleX(-1);
  }
  .dp-notch-bar {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 11px;
    padding: 0 3px;
  }
  .dp-wisp-reed {
    width: 8px;
    height: 3px;
    border-radius: 1.5px;
    background: linear-gradient(90deg, var(--live-2), #fff8ec);
    flex: none;
  }
  .dp-inline-ans {
    width: 14px;
    height: 5px;
    border-radius: 2.5px;
    background: rgb(255 255 255 / 0.18);
  }
  .dp-bar-meta {
    margin-left: auto;
    width: 14px;
    height: 3px;
    border-radius: 1.5px;
    background: rgb(255 255 255 / 0.24);
  }
  .dp-notch-card {
    margin-top: 2px;
    padding: 6px 7px 7px;
    border-radius: 6px;
    background: #0a0a0e;
    box-shadow: inset 0 0 0 1px rgb(255 255 255 / 0.08);
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .dp-top-notch.atmospheric .dp-notch-card,
  .dp-float-card.atmospheric {
    background:
      radial-gradient(110% 60% at 50% 118%, rgb(var(--live-rgb) / 0.1) 0%, rgb(var(--live-deep-rgb) / 0.04) 46%, transparent 74%),
      linear-gradient(180deg, #0c0c0f 0%, #09090c 100%);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.085),
      inset 0 -1px 0 rgb(var(--live-2-rgb) / 0.1);
  }
  .dp-line {
    display: block;
    height: 3px;
    border-radius: 1.5px;
    background: rgb(244 244 246 / 0.52);
  }
  .dp-line.lg {
    width: 82%;
  }
  .dp-line.sm {
    width: 54%;
    background: rgb(244 244 246 / 0.26);
  }
  .dp-edge {
    position: absolute;
    top: 50%;
    transform: translateY(-50%);
    display: flex;
    align-items: center;
  }
  .dp-edge.left {
    left: 0;
  }
  .dp-edge.right {
    right: 0;
  }
  .dp-edge-sliver {
    width: 7px;
    height: 34px;
    background: #000000;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2.5px;
    box-shadow: 0 2px 6px rgb(0 0 0 / 0.5);
  }
  .dp-edge.left .dp-edge-sliver {
    border-radius: 0 4px 4px 0;
  }
  .dp-edge.right .dp-edge-sliver {
    border-radius: 4px 0 0 4px;
  }
  .dp-edge-sliver i {
    width: 1.5px;
    height: 4px;
    border-radius: 1px;
    background: rgb(244 244 246 / 0.48);
  }
  .dp-edge-sliver i.mid {
    height: 6px;
    background: rgb(244 244 246 / 0.86);
  }
  .dp-edge.ghost .dp-edge-sliver {
    background: transparent;
    border: 1px dashed rgb(255 255 255 / 0.24);
    box-shadow: none;
  }
  .dp-edge.ghost .dp-edge-sliver i {
    opacity: 0.35;
  }
  .dp-bottom-stack {
    position: absolute;
    bottom: 12px;
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 5px;
  }
  .dp-float-card {
    width: 112px;
    padding: 6px 7px;
    border-radius: 6px;
    background: #0a0a0e;
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.1),
      0 6px 14px rgb(0 0 0 / 0.6);
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .dp-bottom-row {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .dp-ans-chip {
    width: 22px;
    height: 11px;
    border-radius: 999px;
    background: #0b0b0f;
    box-shadow: inset 0 0 0 1px rgb(255 255 255 / 0.18);
  }
  .dp-pill {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: 12px;
    padding: 0 7px;
    border-radius: 999px;
    background: #09090b;
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.22),
      0 3px 10px rgb(0 0 0 / 0.65);
  }
  .dp-pill.style-compact {
    height: 10px;
    padding: 0 5px;
  }
  .dp-pill.style-minimal {
    height: 6px;
    padding: 0 7px;
  }
  .dp-pill.muted {
    opacity: 0.4;
  }
  .dp-pill-wave {
    width: 24px;
    height: 2px;
    border-radius: 1px;
    background: linear-gradient(90deg, rgb(var(--live-rgb) / 0.45), #ffffff, rgb(var(--live-rgb) / 0.45));
  }
  .dp-taskbar {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 6px;
    background: rgb(255 255 255 / 0.04);
    border-top: 1px solid rgb(255 255 255 / 0.06);
  }
  .dp-summary {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .dp-sum-title {
    font: 600 12.5px/1.2 var(--face-ui);
    color: var(--text);
    letter-spacing: -0.01em;
  }
  .dp-facts {
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .dp-facts > div {
    display: flex;
    align-items: baseline;
    gap: 10px;
    font: 450 12px/1.3 var(--face-ui);
  }
  .dp-facts dt {
    width: 66px;
    flex: none;
    color: var(--text-3);
  }
  .dp-facts dd {
    margin: 0;
    color: var(--text-2);
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  @media (forced-colors: active) {
    .desk-preview,
    .dp-screen,
    .dp-top-notch,
    .dp-pill,
    .dp-edge-sliver,
    .dp-float-card {
      border: 1px solid CanvasText;
      box-shadow: none;
    }
    .dp-ear {
      display: none;
    }
    .pill-preview,
    .pp-lead {
      border: 1px solid CanvasText;
      box-shadow: none;
    }
    .pp-voice {
      forced-color-adjust: none;
      background: radial-gradient(circle at 1px 2px, CanvasText 0 1px, transparent 1.4px) 0 0 / 4px 4px;
    }
    .pp-voice::before,
    .pp-voice::after {
      display: none;
    }
    .sub-row.on {
      outline: 1px solid Highlight;
    }
  }
</style>
