<script lang="ts">
  /** Settings → Calendar: which calendar the assistant uses, its sign-in, and the next seven days.
   *  Upcoming lives here rather than on Home: Home is the dictation stage, and this is where you
   *  check that the calendar you just connected is the one the assistant sees. */
  import { onMount } from "svelte";
  import { api, on, type CalEvent, type CalendarInfo, type CalendarProvider, type CalendarStatus, type Settings } from "../lib/api";
  import { store, clockTime } from "../lib/store.svelte";
  import type { IconName } from "../lib/icons";
  import BrandTile from "./BrandTile.svelte";
  import Icon from "./Icon.svelte";
  import Loader from "./Loader.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import Confirm from "./Confirm.svelte";
  import { toast } from "../lib/toast.svelte";

  const DAYS = 7;
  const cal = $derived(store.settings!.calendar);

  let status = $state<CalendarStatus | null>(null);
  let signingIn = $state(false);
  let calendars = $state<CalendarInfo[]>([]);
  let calendarsErr = $state("");
  let loadingCalendars = $state(false);
  let events = $state<CalEvent[]>([]);
  let eventsErr = $state("");
  let loadingEvents = $state(false);
  let advancedOpen = $state(false);
  let secret = $state("");
  let confirmOut = $state(false);
  let deleting = $state<CalEvent | null>(null);
  let confirmDelete = $state(false);

  const providers: { id: Exclude<CalendarProvider, "">; name: string; blurb: string; tile: string; icon?: IconName }[] = [
    { id: "google", name: "Google Calendar", blurb: "Your Google account", tile: "google-calendar" },
    { id: "microsoft", name: "Outlook", blurb: "Outlook.com or Microsoft 365", tile: "microsoft" },
    { id: "local", name: "On this PC", blurb: "Stored locally, no account", tile: "vellum-calendar", icon: "calendar" },
  ];
  const service = (p: CalendarProvider) => (p === "google" ? "Google" : p === "microsoft" ? "Microsoft" : "");

  const cloud = $derived(cal.provider === "google" || cal.provider === "microsoft");
  const acct = $derived(cal.provider === "google" ? status?.google : cal.provider === "microsoft" ? status?.microsoft : undefined);
  const ready = $derived(cal.provider === "local" || !!acct?.signedIn);
  // A build without a client ID says what it needs, and Advanced stays open until it has one
  // (Google also needs its secret: a client ID alone can't sign in).
  const incomplete = $derived(!!acct && (!acct.configured || (cal.provider === "google" && !acct.hasSecret)));
  const showAdvanced = $derived(cloud && !!acct && !acct.builtIn && (advancedOpen || incomplete));

  /** Saved at once, not debounced: sign-in and the event list read the saved settings. */
  async function saveNow() {
    await api.saveSettings($state.snapshot(store.settings) as Settings);
  }

  async function refreshStatus() {
    status = await api.calendarStatus().catch(() => status);
  }

  // Each load is numbered: switching provider or signing out while one is still out must not let
  // the older answer land over the newer state.
  let eventsSeq = 0;
  let calendarsSeq = 0;

  /** Empty both lists now, and drop any load still out. */
  function clearLists() {
    eventsSeq++;
    calendarsSeq++;
    calendars = [];
    events = [];
    loadingEvents = false;
    loadingCalendars = false;
  }

  async function loadEvents() {
    const seq = ++eventsSeq;
    if (!ready) {
      events = [];
      eventsErr = "";
      loadingEvents = false;
      return;
    }
    loadingEvents = true;
    try {
      const got = await api.calendarUpcoming(DAYS);
      if (seq !== eventsSeq) return;
      events = got;
      eventsErr = "";
    } catch (e) {
      if (seq !== eventsSeq) return;
      events = [];
      eventsErr = String(e);
    } finally {
      if (seq === eventsSeq) loadingEvents = false;
    }
  }

  async function loadCalendars() {
    const seq = ++calendarsSeq;
    if (!cloud || !acct?.signedIn) {
      calendars = [];
      loadingCalendars = false;
      return;
    }
    loadingCalendars = true;
    try {
      const got = await api.calendarCalendars(cal.provider);
      if (seq !== calendarsSeq) return;
      calendars = got;
      calendarsErr = "";
    } catch (e) {
      if (seq !== calendarsSeq) return;
      calendarsErr = String(e);
    } finally {
      if (seq === calendarsSeq) loadingCalendars = false;
    }
  }

  function loadAll() {
    loadCalendars();
    loadEvents();
  }

  onMount(() => {
    refreshStatus().then(loadAll);
    // The assistant added, moved or deleted something.
    const off = on<null>("vellum://calendar", () => loadEvents());
    return () => {
      off.then((f) => f());
    };
  });

  async function choose(p: Exclude<CalendarProvider, "">) {
    if (cal.provider === p) return;
    cal.provider = p;
    cal.calendarId = "";
    cal.calendarName = "";
    clearLists();
    eventsErr = "";
    await saveNow();
    await refreshStatus();
    loadAll();
  }

  /** Arrow keys move the choice through the tiles, as in any radio group; Tab enters at the chosen one. */
  let providerEl = $state<HTMLDivElement>();
  function providerKey(e: KeyboardEvent) {
    const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const radios = [...(providerEl?.querySelectorAll<HTMLButtonElement>("[role=radio]") ?? [])];
    const at = radios.indexOf(document.activeElement as HTMLButtonElement);
    const next = (Math.max(0, at) + step + providers.length) % providers.length;
    radios[next]?.focus();
    choose(providers[next].id);
  }

  async function stopUsing() {
    cal.provider = "";
    cal.calendarId = "";
    cal.calendarName = "";
    clearLists();
    await saveNow();
  }

  async function signIn() {
    if (!cloud) return;
    signingIn = true;
    try {
      const email = await api.calendarSignIn(cal.provider);
      toast(email ? `Signed in as ${email}` : `Signed in to ${service(cal.provider)}`);
      await refreshStatus();
      loadAll();
    } catch (e) {
      toast(String(e), "error");
    } finally {
      signingIn = false;
    }
  }

  async function signOut() {
    await api.calendarSignOut(cal.provider).catch(() => {});
    await refreshStatus();
    clearLists();
    toast(`Signed out of ${service(cal.provider)}`, "info");
  }

  async function pickCalendar(id: string) {
    cal.calendarId = id;
    cal.calendarName = calendars.find((c) => c.id === id)?.name ?? "";
    await saveNow();
    loadEvents();
  }

  async function saveClientId() {
    await saveNow();
    await refreshStatus();
  }

  async function saveSecret(e: SubmitEvent) {
    e.preventDefault();
    try {
      await api.calendarSetGoogleSecret(secret);
      secret = "";
      replacingSecret = false;
      await refreshStatus();
      toast("Client secret saved");
    } catch (err) {
      toast(String(err), "error");
    }
  }

  let replacingSecret = $state(false);

  async function exportIcs(e: CalEvent) {
    try {
      await api.calendarExportIcs($state.snapshot(e) as CalEvent);
    } catch (err) {
      toast(String(err), "error");
    }
  }

  async function remove() {
    if (!deleting) return;
    const e = deleting;
    try {
      await api.calendarDeleteEvent(e.id);
      events = events.filter((x) => x.id !== e.id);
      toast(`Deleted "${e.title}"`, "info");
    } catch (err) {
      toast(String(err), "error");
    }
  }

  function menuFor(e: CalEvent): MenuItem[] {
    const items: MenuItem[] = [{ label: "Add to Windows Calendar", icon: "calendarAdd", run: () => exportIcs(e) }];
    if (e.link?.startsWith("https://")) items.push({ label: cal.provider === "google" ? "Open in Google Calendar" : "Open in Outlook", icon: "external", run: () => api.openUrl(e.link) });
    items.push("divider", { label: "Delete", icon: "trash", danger: true, run: () => ((deleting = e), (confirmDelete = true)) });
    return items;
  }

  // ---------- how an event reads ----------
  // Times arrive as local wall-clock ISO strings without a zone, which Date reads as local time.
  const at = (s: string) => new Date(s);
  const dayKey = (s: string) => s.slice(0, 10);
  const time = (d: Date) => clockTime(d);
  function dayLabel(s: string): string {
    const d = at(s);
    const today = new Date();
    // Today in words; every other day by its short name, so the column reads as one week.
    if (d.toDateString() === today.toDateString()) return "Today";
    return d.toLocaleDateString([], { weekday: "short" });
  }
  function when(e: CalEvent): string {
    const s = at(e.start);
    const en = at(e.end);
    if (e.allDay) {
      const last = new Date(en.getFullYear(), en.getMonth(), en.getDate() - 1);
      return last > s ? `All day, until ${last.toLocaleDateString([], { weekday: "short", day: "numeric", month: "short" })}` : "All day";
    }
    if (dayKey(e.start) !== dayKey(e.end)) return `${time(s)} – ${en.toLocaleDateString([], { weekday: "short" })} ${time(en)}`;
    return `${time(s)} – ${time(en)}`;
  }
  const guests = (n: number) => (n === 1 ? "1 guest" : `${n} guests`);
</script>

<!-- Settings draws the section's head; this is its body. -->
<div class="cal">
  <div class="rows">
    <div class="row stack">
      <div class="pick-head">
        <div>
          <div class="row-label">Assistant calendar</div>
          <div class="row-help">Where Vellum adds events and checks your schedule when you ask, such as "add lunch with Maya on Friday at 1".</div>
        </div>
        {#if cal.provider}<button class="btn sm quiet" onclick={stopUsing} title="Stop using a calendar with the assistant. No events are deleted.">Turn off</button>
        {:else}<span class="tag"><Icon name="minus" size={11} />Off</span>{/if}
      </div>
      <div class="providers" role="radiogroup" aria-label="Assistant calendar" tabindex="-1" onkeydown={providerKey} bind:this={providerEl}>
        {#each providers as p, i (p.id)}
          <button
            type="button"
            role="radio"
            aria-checked={cal.provider === p.id}
            tabindex={(cal.provider ? cal.provider === p.id : i === 0) ? 0 : -1}
            class="choice"
            class:on={cal.provider === p.id}
            onclick={() => choose(p.id)}
          >
            <BrandTile id={p.tile} name={p.name} icon={p.icon} size={32} />
            <span class="c-text">
              <span class="c-name">{p.name}</span>
              <span class="c-blurb">{p.blurb}</span>
            </span>
            {#if cal.provider === p.id}<span class="tick" aria-hidden="true"><Icon name="check" size={13} /></span>{/if}
          </button>
        {/each}
      </div>
    </div>

    {#if cloud && acct}
      <div class="row in">
        <div>
          <div class="row-label">{cal.provider === "google" ? "Google account" : "Microsoft account"}</div>
          {#if acct.signedIn}
            <div class="state ok"><Icon name="check" size={13} /><span>Signed in{acct.email ? ` as ${acct.email}` : ""}</span></div>
          {:else if !acct.configured}
            <div class="state warn">
              <Icon name="alert" size={13} />
              <span>
                {cal.provider === "google"
                  ? "Google sign-in is not configured in this build. Add an OAuth client ID and secret from Google Cloud under Advanced."
                  : "Microsoft sign-in is not configured in this build. Add an application (client) ID from Microsoft Entra under Advanced."}
              </span>
            </div>
          {:else}
            <div class="state warn"><Icon name="key" size={13} /><span>Not signed in. Sign in once; credentials are stored encrypted on this PC.</span></div>
          {/if}
        </div>
        <div class="row-control">
          {#if acct.signedIn}
            <button class="btn sm quiet" onclick={() => (confirmOut = true)}>Sign out</button>
          {:else if acct.configured}
            <button class="btn primary" disabled={signingIn} onclick={signIn}>
              {#if signingIn}<Loader />Finish in your browser…{:else}Sign in with {service(cal.provider)}{/if}
            </button>
          {/if}
        </div>
      </div>

      {#if acct.signedIn}
        <div class="row in">
          <div>
            <div class="row-label">Add events to</div>
            <div class="row-help">The assistant also reads events from this calendar.{#if calendarsErr} <span class="err-text">Could not load calendars: {calendarsErr}</span>{/if}</div>
          </div>
          <div class="row-control">
            {#if loadingCalendars}<Loader label="Loading calendars" />{/if}
            <select class="select ctl" value={cal.calendarId} onchange={(e) => pickCalendar((e.currentTarget as HTMLSelectElement).value)} aria-label="Calendar to add events to">
              {#if !calendars.some((c) => c.id === cal.calendarId)}
                <option value={cal.calendarId}>{cal.calendarId ? cal.calendarName || "Selected calendar" : "Primary calendar"}</option>
              {/if}
              {#each calendars as c (c.id)}<option value={c.id}>{c.name}{c.primary ? " (primary)" : ""}</option>{/each}
            </select>
          </div>
        </div>
      {/if}

      {#if !acct.builtIn}
        <div class="row stack adv in">
          <button type="button" class="disclose" aria-expanded={showAdvanced} onclick={() => (advancedOpen = !showAdvanced)} disabled={incomplete}>
            <span class="chev" class:open={showAdvanced}><Icon name="chevron" size={14} /></span>Advanced: custom {cal.provider === "google" ? "Google OAuth client" : "Microsoft app registration"}
          </button>
          {#if showAdvanced}
            <div class="adv-body">
              {#if cal.provider === "google"}
                <p class="note">
                  In Google Cloud Console, enable the Google Calendar API, create a <b>Desktop app</b> OAuth client ID, and paste its ID and secret below.
                  Although Google classifies desktop client secrets as non-confidential, Vellum stores yours encrypted on this PC.
                  <button class="link" type="button" onclick={() => api.openUrl("https://console.cloud.google.com/apis/credentials")}>Open Credentials</button>
                </p>
                <label class="field">
                  <span class="f-label">Client ID</span>
                  <input class="input mono-in" bind:value={cal.googleClientId} onchange={saveClientId} spellcheck="false" autocomplete="off" placeholder="1234-abc.apps.googleusercontent.com" aria-label="Google client ID" />
                </label>
                {#if acct.hasSecret && !replacingSecret}
                  <div class="field">
                    <span class="f-label">Client secret</span>
                    <span class="saved"><Icon name="lock" size={13} />Saved and encrypted on this PC <button class="btn sm quiet" type="button" onclick={() => (replacingSecret = true)}>Replace</button></span>
                  </div>
                {:else}
                  <form class="field" onsubmit={saveSecret}>
                    <span class="f-label">Client secret</span>
                    <span class="inline">
                      <input class="input mono-in" type="password" bind:value={secret} spellcheck="false" autocomplete="off" placeholder="GOCSPX-…" aria-label="Google client secret" />
                      <button class="btn" type="submit" disabled={!secret.trim()}>Save</button>
                      {#if replacingSecret}<button class="btn quiet" type="button" onclick={() => ((replacingSecret = false), (secret = ""))}>Cancel</button>{/if}
                    </span>
                  </form>
                {/if}
              {:else}
                <p class="note">
                  In Microsoft Entra, register an application for personal and work accounts. Under Authentication, add the <b>Mobile and desktop applications</b> platform with redirect URI
                  <code>http://localhost</code>, then paste the application (client) ID below. No secret is required.
                  <button class="link" type="button" onclick={() => api.openUrl("https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade")}>Open App registrations</button>
                </p>
                <label class="field">
                  <span class="f-label">Application (client) ID</span>
                  <input class="input mono-in" bind:value={cal.microsoftClientId} onchange={saveClientId} spellcheck="false" autocomplete="off" placeholder="00000000-0000-0000-0000-000000000000" aria-label="Microsoft application ID" />
                </label>
              {/if}
            </div>
          {/if}
        </div>
      {/if}
    {/if}

    {#if cal.provider === "local"}
      <div class="row in">
        <div>
          <div class="row-label">Alert before events</div>
          <div class="row-help">Vellum chimes and announces upcoming events. Local events are stored in Vellum's data folder; use "Add to Windows Calendar" to export an event to Outlook or Calendar.</div>
        </div>
        <div class="row-control">
          <select class="select ctl" bind:value={cal.alertMinutes} onchange={saveNow} aria-label="Alert before events">
            <option value={0}>No alert</option>
            <option value={5}>5 minutes</option>
            <option value={10}>10 minutes</option>
            <option value={15}>15 minutes</option>
            <option value={30}>30 minutes</option>
            <option value={60}>1 hour</option>
          </select>
        </div>
      </div>
    {/if}

    {#if cal.provider}
      <div class="row in">
        <div>
          <div class="row-label">Default event length</div>
          <div class="row-help">Used when you do not specify a duration, such as "dentist on Tuesday at 3".</div>
        </div>
        <div class="row-control">
          <select class="select ctl" bind:value={cal.eventMinutes} onchange={saveNow} aria-label="Default event length">
            <option value={15}>15 minutes</option>
            <option value={30}>30 minutes</option>
            <option value={45}>45 minutes</option>
            <option value={60}>1 hour</option>
            <option value={90}>1½ hours</option>
            <option value={120}>2 hours</option>
          </select>
        </div>
      </div>
    {/if}
  </div>

  {#if cal.provider}
    <div class="up-head">
      <h2 class="group-title">Upcoming</h2>
      {#if ready}
        <button class="btn sm quiet" onclick={loadEvents} disabled={loadingEvents} title="Refresh upcoming events">
          {#if loadingEvents}<Loader />{:else}<Icon name="refresh" size={14} />{/if}Refresh
        </button>
      {/if}
    </div>
    <div class="rows">
      {#if !ready}
        <p class="cal-empty">Sign in above to view the next {DAYS} days.</p>
      {:else if eventsErr}
        <p class="cal-empty err-text"><Icon name="alert" size={14} />{eventsErr}</p>
      {:else if loadingEvents && !events.length}
        <p class="cal-empty"><Loader />Loading calendar…</p>
      {:else if !events.length}
        <p class="cal-empty">No events in the next {DAYS} days. Try asking Vellum to <q>add lunch with Maya on Friday at 1</q>.</p>
      {:else}
        <ul class="events" aria-label="The next {DAYS} days">
          {#each events as e, i (e.id)}
            {@const first = i === 0 || dayKey(events[i - 1].start) !== dayKey(e.start)}
            <li class="ev" class:cont={!first}>
              <span class="date num" class:today={first && dayLabel(e.start) === "Today"} aria-hidden={!first}>
                {#if first}<span class="dow">{dayLabel(e.start)}</span><span class="dom">{at(e.start).getDate()}</span>{/if}
              </span>
              <span class="ev-text">
                <span class="ev-title">{e.title}</span>
                <span class="ev-meta num">
                  {when(e)}{#if e.location}{" · "}{e.location}{/if}{#if e.attendees.length}{" · "}{guests(e.attendees.length)}{/if}
                </span>
              </span>
              <button class="btn sm icon quiet" onclick={() => exportIcs(e)} title="Add to Windows Calendar" aria-label={`Add ${e.title} to Windows Calendar`}>
                <Icon name="calendarAdd" size={15} />
              </button>
              <Menu label={`${e.title} options`} items={menuFor(e)} />
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
</div>

<Confirm
  bind:open={confirmOut}
  title={`Sign out of ${service(cal.provider)}?`}
  body="The assistant will not be able to read or add events until you sign in again. Saved credentials will be removed from this PC."
  confirm="Sign out"
  danger={false}
  onconfirm={signOut}
/>

<Confirm
  bind:open={confirmDelete}
  title={`Delete "${deleting?.title ?? ""}"?`}
  body={deleting?.attendees.length ? `${guests(deleting.attendees.length)} will be notified that the event was removed.` : "This event will be removed from your calendar."}
  confirm="Delete"
  onconfirm={remove}
/>

<style>
  .ctl {
    width: var(--ctl, 288px);
  }
  /* Rows that come and go with the provider and the sign-in slide in rather than pop. */
  .row.in {
    animation: open-in 180ms var(--ease-out) backwards;
  }

  /* ---- provider picker: three tiles. The chosen one is your choice, so it takes a rim and a
     wash of the main colour, with a white drawn check. ---- */
  .pick-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--s-4);
  }
  .providers {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--s-2);
  }
  .choice {
    appearance: none;
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    padding: 10px 10px 10px 10px;
    border: 1px solid var(--border-control);
    border-radius: 10px;
    background: rgb(255 255 255 / 0.025);
    box-shadow: var(--bevel-top);
    color: inherit;
    text-align: left;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std),
      box-shadow var(--dur-std) var(--ease-std),
      transform var(--dur-fast) var(--ease-out);
  }
  .choice:hover {
    background: rgb(255 255 255 / 0.05);
    border-color: var(--border-strong);
  }
  .choice:active {
    transform: scale(0.985);
    box-shadow: none;
  }
  .choice.on {
    background: var(--live-wash);
    border-color: rgb(var(--live-rgb) / 0.55);
    box-shadow: inset 0 1px 0 rgb(var(--live-2-rgb) / 0.12);
  }
  .c-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .c-name {
    font: 600 var(--t-sm) / 1.25 var(--face-ui);
    color: var(--text);
  }
  .c-blurb {
    color: var(--text-3);
    font-size: var(--t-xs);
    line-height: 1.35;
    text-wrap: pretty;
  }
  .tick {
    flex: none;
    display: grid;
    place-items: center;
    width: 18px;
    color: var(--ok);
  }

  /* ---- account state: a drawn glyph and a word ---- */
  .state {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    margin-top: 3px;
    font-size: var(--t-sm);
    color: var(--text-3);
    max-width: 70ch;
  }
  .state :global(.icon) {
    margin-top: 2px;
    flex: none;
  }
  .state.ok :global(.icon) {
    color: var(--ok);
  }
  .state.ok {
    color: var(--text-2);
  }
  .state.warn {
    color: var(--warn);
  }
  .err-text {
    color: var(--danger);
  }

  /* ---- advanced: a recessed drawer under its own disclosure ---- */
  .adv {
    gap: 0;
    padding: 0;
  }
  .disclose {
    appearance: none;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 44px;
    padding: 0 var(--s-4);
    border: 0;
    background: none;
    color: var(--text-2);
    font: 500 var(--t-sm) / 1 var(--face-ui);
    text-align: left;
    cursor: pointer;
  }
  .disclose:hover:not(:disabled) {
    color: var(--text);
  }
  .disclose:disabled {
    cursor: default;
  }
  .chev {
    display: inline-flex;
    color: var(--text-3);
    transition: transform 200ms var(--ease-out);
  }
  .chev.open {
    transform: rotate(90deg);
  }
  .adv-body {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 14px var(--s-4) 16px;
    background: var(--bg-well);
    border-top: 1px solid var(--border-subtle);
    animation: open-in 220ms var(--ease-out) backwards;
  }
  @keyframes open-in {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
  .note {
    margin: 0;
    color: var(--text-3);
    font-size: var(--t-sm);
    line-height: 1.5;
    max-width: 78ch;
  }
  .note b {
    color: var(--text-2);
    font-weight: 600;
  }
  .note code {
    font: 500 var(--t-xs) / 1 var(--face-mono);
    color: var(--text);
    padding: 2px 5px;
    border-radius: 5px;
    background: var(--bg-raised);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 7px;
    max-width: 520px;
    margin: 0;
  }
  .f-label {
    font-weight: 600;
    font-size: var(--t-sm);
    color: var(--text-2);
  }
  .inline {
    display: flex;
    gap: 8px;
  }
  .mono-in {
    font-family: var(--face-mono);
    font-size: var(--t-sm);
  }
  .saved {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    color: var(--text-3);
    font-size: var(--t-sm);
  }

  /* ---- upcoming ---- */
  .up-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-4);
    margin: var(--s-6) 0 var(--s-2);
  }
  .up-head .group-title {
    margin: 0;
  }
  /* A line inside the card, not the app's dashed empty-state card. */
  .cal-empty {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    padding: 18px var(--s-4);
    border: 0;
    background: none;
    color: var(--text-3);
    font-size: var(--t-sm);
  }
  .cal-empty q {
    color: var(--text-2);
  }
  .events {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .ev {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 52px;
    padding: 7px 8px 7px var(--s-4);
    border-top: 1px solid var(--border-subtle);
    transition: background-color var(--dur-fast);
  }
  .ev:first-child {
    border-top: 0;
  }
  .ev:hover {
    background-color: rgb(255 255 255 / 0.02);
  }
  /* later events on the same day hang under the day's date, with a hairline only across the text
     (16px inset + 36px date + 12px gap = the title column at 64px) */
  .ev.cont {
    border-top-color: transparent;
    background-image: linear-gradient(var(--border-subtle), var(--border-subtle));
    background-repeat: no-repeat;
    background-size: calc(100% - 64px) 1px;
    background-position: 64px 0;
  }
  .date {
    flex: none;
    width: 36px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 1px;
  }
  .dow {
    color: var(--text-3);
    font: 600 var(--t-2xs) / 1.2 var(--face-ui);
  }
  .dom {
    color: var(--text-2);
    font: 600 18px / 1 var(--face-ui);
    letter-spacing: -0.02em;
  }
  /* Today stands out by weight and white, never by colour. */
  .date.today .dow,
  .date.today .dom {
    color: var(--text);
  }
  .date.today .dom {
    font-weight: 700;
  }
  .ev-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .ev-title {
    color: var(--text);
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ev-meta {
    color: var(--text-3);
    font-size: var(--t-sm);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ev .btn.icon :global(.icon) {
    color: var(--text-3);
  }
  .ev .btn.icon:hover :global(.icon) {
    color: var(--text);
  }

  /* Settings' column measures itself (container "set"); narrow, the tiles stack. */
  @container set (max-width: 600px) {
    .providers {
      grid-template-columns: 1fr;
    }
  }
</style>
