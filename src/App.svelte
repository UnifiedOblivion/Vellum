<script lang="ts">
  import { onMount, tick } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { api, on, type MemoryEventPayload, type OverlayState, type Settings as SettingsData } from "./lib/api";
  import { store } from "./lib/store.svelte";
  import { credit } from "./lib/credit.svelte";
  import { updates } from "./lib/update.svelte";
  import { toast } from "./lib/toast.svelte";
  import { UNDO_MS } from "./lib/undo";
  import Loader from "./components/Loader.svelte";
  import type { IconName } from "./lib/icons";
  import TitleBar from "./components/TitleBar.svelte";
  import Icon from "./components/Icon.svelte";
  import Mark from "./components/Mark.svelte";
  import StatusDock from "./components/StatusDock.svelte";
  import Toaster from "./components/Toaster.svelte";
  import AppPrompts from "./components/AppPrompts.svelte";
  import CommandPalette from "./components/CommandPalette.svelte";
  import DotField from "./components/DotField.svelte";
  import { applyMotion, isCalm } from "./lib/motion";
  import { applyAccent } from "./lib/accent";
  import { installPress } from "./lib/press";
  import { installTips } from "./lib/tip";
  import Home from "./pages/Home.svelte";
  import History from "./pages/History.svelte";
  import Dictionary from "./pages/Dictionary.svelte";
  import Styles from "./pages/Styles.svelte";
  import Shortcuts from "./pages/Shortcuts.svelte";
  import Assistant from "./pages/Assistant.svelte";
  import Notes from "./pages/Notes.svelte";
  import Connectors from "./pages/Connectors.svelte";
  import Settings from "./pages/Settings.svelte";
  import Tour from "./pages/Tour.svelte";

  type Route = "home" | "history" | "dictionary" | "styles" | "assistant" | "notes" | "connectors" | "shortcuts" | "settings";
  /** The rail's groups. The first is what you come back to every day and carries no label; the
   *  last (how Vellum is set up) sits at the rail's foot, above the status dock. */
  type Area = "daily" | "dictate" | "assist" | "setup";
  const nav: { id: Route; label: string; icon: IconName; area: Area; tip: string }[] = [
    { id: "home", label: "Home", icon: "home", area: "daily", tip: "Test dictation and check your words, pace, and OpenRouter credit." },
    { id: "history", label: "History", icon: "history", area: "daily", tip: "Review past dictations and cleanup changes. Copy, retry, or delete entries." },
    { id: "notes", label: "Notes", icon: "note", area: "daily", tip: "View notes you dictated or created with the assistant, plus research reports." },
    { id: "styles", label: "Styles", icon: "quill", area: "dictate", tip: "Set your default cleanup level and create per-app styles." },
    { id: "dictionary", label: "Dictionary", icon: "book", area: "dictate", tip: "Custom spellings Vellum should keep and spoken triggers for text snippets." },
    { id: "assistant", label: "Assistant", icon: "spark", area: "assist", tip: "Configure the assistant voice, reminders, research, and PC permissions." },
    { id: "connectors", label: "Connectors", icon: "plug", area: "assist", tip: "Connect external services the assistant can use, such as Notion or GitHub, and your calendar." },
    { id: "shortcuts", label: "Shortcuts", icon: "keyboard", area: "setup", tip: "View and customize every Vellum shortcut on an interactive keyboard." },
    { id: "settings", label: "Settings", icon: "gear", area: "setup", tip: "Manage your account, models, microphone, typing, appearance, and privacy." },
  ];
  const groups: { area: Area; label: string }[] = [
    { area: "daily", label: "" },
    { area: "dictate", label: "Dictation" },
    { area: "assist", label: "Assistant" },
    { area: "setup", label: "" },
  ];
  /** Overview and list pages take the wider column; forms and settings read at a narrower one. */
  const WIDE = new Set<Route>(["home", "styles", "shortcuts", "connectors", "notes"]);
  /** Split workspaces fill the area under the top bar edge to edge and lay out their own panes. */
  const FULL = new Set<Route>(["home", "history", "notes", "settings"]);
  /** Whether the welcome tour is open again from Settings (it is also shown until onboarded). */
  let touring = $state(false);
  // Settings sub-sections reachable from the overlay ("openAccount" etc.). "general" is the old
  // name of what is now Appearance and Startup; Settings still answers to it.
  const settingsSections = ["account", "models", "audio", "insertion", "privacy", "general", "appearance", "startup", "about"];

  let route = $state<Route>("home");
  let section = $state<string | null>(null);
  let sectionAt = $state(0);
  /** A note to open on the Notes page ("notes:12" from a research card's Open report). */
  let noteTarget = $state<{ id: number; at: number } | null>(null);
  /** A dictation to open on the History page, with the search that found it (the palette). */
  let historyTarget = $state<{ id: number; query: string; at: number } | null>(null);
  /** A setting to point at once its section is showing (the palette, by the row's label). */
  let settingTarget = $state<{ label: string; at: number } | null>(null);
  /** A misheard phrase sent from History's "Teach spelling" action to Dictionary. */
  let dictPrefill = $state<{ heard: string; at: number } | null>(null);
  let paletteOpen = $state(false);
  let hasKey = $state(true);
  let paused = $state(false);
  /** What the dictation engine is doing right now, mirrored from the overlay's events. */
  let activity = $state<"ready" | "live" | "writing" | "done">("ready");
  let settleTimer: number | undefined;

  function keyChanged(v: boolean) {
    hasKey = v;
    credit.setHasKey(v);
    if (!v) credit.clear();
  }

  function go(target: string) {
    if (target === "tour") {
      touring = true;
      return;
    }
    const note = /^notes:(\d+)$/.exec(target);
    if (note) {
      noteTarget = { id: +note[1], at: Date.now() };
      target = "notes";
    } else {
      noteTarget = null;
    }
    // A dictation or a setting asked for by name is shown once. Any later move, back to the
    // same page included, starts clean: no old search run again, no row scrolled to and focused.
    historyTarget = null;
    settingTarget = null;
    dictPrefill = null;
    const assistView = /^assistant:(overview|voice|memory|reminders)$/.exec(target);
    if (assistView) {
      route = "assistant";
      section = assistView[1];
      sectionAt = Date.now();
    } else if (settingsSections.includes(target)) {
      route = "settings";
      section = target;
      // Asking for the section already shown still scrolls to it.
      sectionAt = Date.now();
    } else if (target === "calendar") {
      // The calendar moved from Settings to Connectors; "Settings → Calendar" links still land on it.
      route = "connectors";
      section = "calendar";
      sectionAt = Date.now();
    } else if (nav.some((n) => n.id === target)) {
      route = target as Route;
      section = null;
      // The page pane is shared by every route; start each page at its top instead of
      // inheriting the previous page's scroll position.
      document.getElementById("page")?.scrollTo({ top: 0 });
    }
  }

  const current = $derived(nav.find((n) => n.id === route) ?? nav[0]);
  /** From the palette: a dictation opens in History with the search that found it. */
  function openEntry(id: number, query: string) {
    go("history");
    historyTarget = { id, query, at: Date.now() };
  }
  /** From the palette or Settings' own search: a setting's section, with the row pointed at. */
  function openSetting(sectionId: string, label: string) {
    go(sectionId);
    settingTarget = { label, at: Date.now() };
  }
  /** From History's inspector: teach Dictionary a selected phrase. */
  function teachSpelling(heard: string) {
    go("dictionary");
    dictPrefill = { heard, at: Date.now() };
  }
  // The selection sliver slides to the active row; measured, so group heads and scaling stay exact.
  let navEl = $state<HTMLElement>();
  let indY = $state(0);
  let indH = $state(30);
  /** The first placement is instant; only moves between rows slide. */
  let indReady = $state(false);
  function placePlate() {
    const on = navEl?.querySelector<HTMLElement>(".nav.on");
    if (!on || !navEl) return;
    indY = on.getBoundingClientRect().top - navEl.getBoundingClientRect().top + navEl.scrollTop;
    indH = on.offsetHeight;
    if (!indReady) requestAnimationFrame(() => requestAnimationFrame(() => (indReady = true)));
  }
  // The main colour follows the setting as it changes, so the picker previews live.
  $effect(() => applyAccent(store.settings?.accentHue));
  $effect(() => {
    void route;
    if (!navEl) return;
    placePlate();
    const ro = new ResizeObserver(placePlate);
    ro.observe(navEl);
    return () => ro.disconnect();
  });

  // Launch intro: the mark writes itself large in the middle of the window, the name resolves
  // under it, then the mark flies to its place in the rail and the app is lit behind it.
  // Plays once per process; reopening from the tray only replays the small mark in the rail.
  let intro = $state(false);
  let held = $state(false);
  // When the intro plays, the flying mark lands fully written, so the rail mark must already be
  // complete underneath it; it never goes back to "write" in this window.
  let brandStill = $state(false);
  let introMark = $state<HTMLElement>();
  let introWord = $state<HTMLElement>();
  let introVeil = $state<HTMLElement>();
  let introField = $state<HTMLElement>();
  let brandMark = $state<HTMLElement>();
  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

  /** Where an element will sit once the entrances that move it have played. While the intro
   *  holds the app, the tour's step is frozen at the start of its slide (22px) and its blocks at
   *  the start of their rise (10px), so measuring then would land the flying mark off target and
   *  it would snap. The entrances on the element and its ancestors are seeked to their end for
   *  the measurement and put straight back, all before the next frame. */
  function restingRect(el: HTMLElement) {
    const end = (a: Animation) => Number(a.effect?.getComputedTiming().endTime);
    const moving = document.getAnimations().filter((a) => {
      const t = (a.effect as KeyframeEffect | null)?.target;
      return a.currentTime !== null && Number.isFinite(end(a)) && t instanceof Element && t.contains(el);
    });
    const was = moving.map((a) => a.currentTime);
    for (const a of moving) a.currentTime = end(a);
    const rect = el.getBoundingClientRect();
    moving.forEach((a, i) => (a.currentTime = was[i]));
    return rect;
  }

  async function playIntro() {
    await tick();
    await sleep(1250);
    const anims: Animation[] = [];
    const from = introMark?.getBoundingClientRect();
    // Returning users: the mark lands in the rail. First run: on the welcome tour's hero mark.
    const target = store.settings?.onboarded ? brandMark : document.querySelector<HTMLElement>("[data-intro-target]");
    const to = target && restingRect(target);
    if (introMark && from && to && to.width > 0) {
      const dx = to.left + to.width / 2 - (from.left + from.width / 2);
      const dy = to.top + to.height / 2 - (from.top + from.height / 2);
      const s = to.width / from.width;
      anims.push(
        introMark.animate([{ transform: "none" }, { transform: `translate(${dx}px, ${dy}px) scale(${s})` }], {
          duration: 640,
          easing: "cubic-bezier(0.65, 0, 0.35, 1)",
          fill: "forwards",
        }),
      );
    } else if (introMark) {
      anims.push(introMark.animate([{ opacity: 1 }, { opacity: 0, transform: "scale(0.96)" }], { duration: 300, fill: "forwards" }));
    }
    introWord && anims.push(introWord.animate([{ opacity: 1 }, { opacity: 0, transform: "translateY(-8px)" }], { duration: 220, easing: "ease-in", fill: "forwards" }));
    introField && anims.push(introField.animate([{ opacity: 1 }, { opacity: 0, transform: "translateY(18px)" }], { duration: 520, easing: "ease-in", fill: "forwards" }));
    introVeil && anims.push(introVeil.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 520, delay: 200, easing: "ease-out", fill: "forwards" }));
    setTimeout(() => (held = false), 220);
    await Promise.all(anims.map((a) => a.finished.catch(() => {})));
    intro = false;
  }

  onMount(() => {
    let gone = false;
    const unsubs: (() => void)[] = [];
    const track = (p: Promise<() => void>) => p.then((u) => (gone ? u() : unsubs.push(u)));
    installPress();
    installTips();
    void (async () => {
      await store.load();
      if (gone) return;
      hasKey = !!(await api.keyStatus()).masked;
      if (gone) return;
      credit.setHasKey(hasKey);
      if (hasKey) credit.refresh(true);
      go(location.hash.slice(1) || "home");
      await track(on<string>("vellum://navigate", (t) => !gone && go(t)));
      // A setting changed from the pill's menu (microphone, sounds): take it into this window's copy.
      await track(
        on<Partial<SettingsData>>("vellum://settings-patch", (p) => {
          if (!gone && store.settings) Object.assign(store.settings, p);
        }),
      );
      // Paused can also change from the pill's menu or the tray; the dock follows either.
      // Listening first, so a toggle that lands while the first read is out isn't missed.
      await track(on<boolean>("vellum://paused", (p) => { if (!gone) paused = p; }));
      paused = await api.getPaused().catch(() => paused);
      if (gone) return;
      void updates.start();
      // A background memory update (e.g. from dictation or after the answer card closed) shows a
      // quiet Undo toast only when the main window is actually visible.
      await track(
        on<MemoryEventPayload | null>("vellum://memory", (ev) => {
          if (gone || !ev || ev.onCard || !ev.changes?.length || document.hidden) return;
          const first = ev.changes[0];
          const verb = first.op === "updated" ? "Updated memory" : first.op === "forgot" ? "Forgot" : "Remembered";
          const clipped = first.text.length > 56 ? `${first.text.slice(0, 55).trimEnd()}…` : first.text;
          toast(`${verb}: ${clipped}`, "info", UNDO_MS, {
            label: "Undo",
            run: () => {
              void api.memoryUndo(first.changeId).catch(() => {});
            },
          });
        }),
      );
      await track(
        on<OverlayState>("vellum://overlay", (s) => {
          if (gone) return;
          clearTimeout(settleTimer);
          activity = s.phase === "listening" ? "live" : s.phase === "processing" ? "writing" : s.phase === "done" ? "done" : "ready";
          // "Inserted" holds for a moment, then the dock settles back to ready.
          if (activity === "done") settleTimer = window.setTimeout(() => (activity = "ready"), 1600);
          if (s.phase === "done" || s.phase === "answer") credit.spent();
          else if (s.phase === "error" && s.action === "openAccount" && hasKey) credit.refresh(true);
        }),
      );
      if (gone) return;
      applyMotion(store.settings?.motion);
      intro = !isCalm() && (await api.takeIntro().catch(() => false));
      if (gone) return;
      held = intro;
      brandStill = intro;
      // Show only after first paint, so the window never flashes white.
      requestAnimationFrame(() => void api.mainReady().catch(() => getCurrentWindow().show()));
      if (intro) playIntro();
    })();
    return () => {
      gone = true;
      clearTimeout(settleTimer);
      unsubs.forEach((u) => u());
    };
  });

  /** The tour ends (finished or skipped): mark onboarding done and land on Home. */
  async function finishTour() {
    store.update((st) => (st.onboarded = true));
    touring = false;
    route = "home";
    brandStill = false;
  }

  async function togglePause() {
    paused = !paused;
    await api.setPaused(paused);
  }

  /** Ctrl+F goes to the page's own search or filter (History, Notes, Connectors, Dictionary, the
   *  voice list), as it would in any list: the top bar's field first, else the first one showing
   *  on the page. A page without one, the tour and an open dialog leave the key alone. */
  function findKey(e: KeyboardEvent) {
    if (!e.ctrlKey || e.altKey || e.shiftKey || e.metaKey) return;
    // Ctrl+K opens the command palette from anywhere in this window (and closes it again). The
    // tour and the launch intro have no pages to go to; another open dialog keeps the key.
    if (e.key.toLowerCase() === "k") {
      if (!store.settings?.onboarded || touring || intro) return;
      if (!paletteOpen && document.querySelector("dialog[open]")) return;
      e.preventDefault();
      paletteOpen = !paletteOpen;
      return;
    }
    if (e.key.toLowerCase() !== "f") return;
    // An open dialog or menu keeps the key: moving focus out of a menu would strand it open.
    if (document.querySelector('dialog[open], [role="menu"]')) return;
    const field = [...document.querySelectorAll<HTMLInputElement>('.main input[type="search"]')].find((el) => el.offsetParent !== null && !el.disabled);
    if (!field) return;
    e.preventDefault();
    field.focus();
    field.select();
  }
</script>

<svelte:window onkeydown={findKey} />

{#if store.settings}
  {#if !store.settings.onboarded || touring}
    <div class="frame solo" class:held>
      <Tour replay={store.settings.onboarded} {hasKey} markHidden={intro} onfinish={finishTour} onkeychange={keyChanged} />
    </div>
  {:else}
    <div class="frame" class:held>
      <aside class="rail">
        <div class="brand mark-host" data-tauri-drag-region>
          <span class="brand-mark" class:hidden={intro} bind:this={brandMark}>
            <Mark size={20} mode={brandStill ? "still" : "write"} delay={120} hover />
          </span>
          <span class="word" data-tauri-drag-region>Vellum</span>
        </div>
        <nav aria-label="Sections" bind:this={navEl} style:--ind-y="{indY}px" style:--ind-h="{indH}px" data-tip-side="right">
          <span class="plate" class:ready={indReady} aria-hidden="true"></span>
          <span class="ind" class:ready={indReady} aria-hidden="true"></span>
          {#each groups as g (g.area)}
            <div class="group {g.area}">
              {#if g.label}<span class="group-head">{g.label}</span>{/if}
              {#each nav.filter((n) => n.area === g.area) as n (n.id)}
                <button
                  class="nav"
                  class:on={route === n.id}
                  aria-current={route === n.id ? "page" : undefined}
                  onclick={() => go(n.id)}
                  title={n.label}
                  data-tip-desc={n.tip}
                  data-tip-keys={n.id === "home" ? store.settings.dictateHotkey.keys.join("+") : n.id === "assistant" ? store.settings.askHotkey.keys.join("+") : undefined}
                >
                  <Icon name={n.icon} size={15} />
                  <span class="label">{n.label}</span>
                  {#if n.id === "settings" && hasKey && (credit.level === "low" || credit.level === "out")}
                    <span class="badge {credit.level}" aria-label={credit.level === "out" ? "No OpenRouter credit left" : "OpenRouter credit is low"}><Icon name="wallet" size={14} /></span>
                  {/if}
                </button>
              {/each}
            </div>
          {/each}
        </nav>
        <div class="foot">
          {#if updates.available}
            {@const busy = updates.installing}
            <!-- A new version: one pearl-neutral row that opens Settings › About, where the notes and
                 Update and restart are. While it downloads, the row shows how far it has got. -->
            <button
              class="upd"
              class:busy
              onclick={() => go("about")}
              title="Update Vellum"
              data-tip-desc="Vellum {updates.available.version} is ready. Read what's new and install it from Settings › About."
            >
              <Icon name="update" size={15} />
              <span class="what">
                <b>{busy ? "Updating Vellum" : "Update available"}</b>
                <small class="num">
                  {#if !busy}Vellum {updates.available.version}{:else if updates.percent != null && updates.percent >= 100}Installing…{:else if updates.percent != null}Downloading {updates.percent}%{:else}Downloading…{/if}
                </small>
              </span>
              {#if busy}<Loader />{:else}<Icon name="arrowRight" size={14} />{/if}
              {#if busy}<i class="upd-gauge" style:transform="scaleX({(updates.percent ?? 0) / 100})" aria-hidden="true"></i>{/if}
            </button>
          {/if}
          {#if !hasKey}
            <button class="need" onclick={() => go("account")}>
              <Icon name="key" size={15} />
              <span class="what"><b>Add API key</b><small>Add an OpenRouter key to dictate</small></span>
              <Icon name="arrowRight" size={14} />
            </button>
          {:else}
            <StatusDock {activity} {paused} keys={store.settings.dictateHotkey.keys} onpause={togglePause} onaccount={() => go("account")} />
          {/if}
        </div>
      </aside>
      <div class="main">
        <TitleBar page={current.label} onpalette={() => (paletteOpen = true)} />
        <main class="page" id="page">
          {#key route}
            <div class="page-inner" class:wide={WIDE.has(route)} class:full={FULL.has(route)}>
              {#if route === "home"}<Home onnavigate={go} onentry={(id) => openEntry(id, "")} {hasKey} />
              {:else if route === "history"}<History open={historyTarget} onteach={teachSpelling} />
              {:else if route === "dictionary"}<Dictionary prefill={dictPrefill} />
              {:else if route === "styles"}<Styles />
              {:else if route === "assistant"}<Assistant {section} at={sectionAt} find={settingTarget} />
              {:else if route === "notes"}<Notes open={noteTarget} />
              {:else if route === "connectors"}<Connectors {section} at={sectionAt} />
              {:else if route === "shortcuts"}<Shortcuts />
              {:else}<Settings {section} at={sectionAt} find={settingTarget} onkeychange={keyChanged} onopensetting={openSetting} />{/if}
            </div>
          {/key}
        </main>
      </div>
    </div>
    <CommandPalette bind:open={paletteOpen} {paused} onnavigate={go} onentry={openEntry} onsetting={openSetting} onpause={togglePause} />
  {/if}
  <AppPrompts paused={intro || touring || !store.settings.onboarded} />
  <Toaster />
{/if}

{#if intro}
  <div class="intro" aria-hidden="true">
    <div class="veil" bind:this={introVeil}></div>
    <div class="intro-field" bind:this={introField}><DotField variant="horizon" seed={7} crest={0.5} /></div>
    <div class="lockup">
      <div class="intro-mark" bind:this={introMark}><Mark size={120} mode="write" delay={80} /></div>
      <div class="intro-word" bind:this={introWord}>
        <div class="intro-name">{#each "Vellum" as ch, i}<span style:--i={i}>{ch}</span>{/each}</div>
        <div class="intro-tag">Voice to text, anywhere</div>
      </div>
    </div>
  </div>
{/if}

<style>
  /* Obsidian Press: a pitch-black rail and the workspace one step lighter beside it, both under
     one 44px line (the rail's brand and the workspace's top bar). No inset sheet, no wash. */
  .frame {
    height: 100%;
    display: grid;
    grid-template-columns: 220px minmax(0, 1fr);
    background: var(--bg-canvas);
  }
  .frame.solo {
    display: flex;
    flex-direction: column;
    background: var(--bg-canvas);
  }
  .rail {
    background: var(--bg-rail);
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding: 0 8px 8px;
    border-right: 1px solid var(--border-subtle);
  }
  .brand {
    height: 44px;
    flex: none;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 0 8px 0 9px;
  }
  .brand-mark {
    display: block;
  }
  .brand-mark.hidden {
    visibility: hidden;
  }
  .word {
    font: 600 14.5px/1 var(--face-ui);
    letter-spacing: -0.02em;
    text-box: trim-both cap alphabetic;
  }
  nav {
    flex: 1;
    display: flex;
    flex-direction: column;
    position: relative;
    overflow-y: auto;
    min-height: 0;
    padding-bottom: 8px;
  }
  .group {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  /* The everyday pages come first, bare. Dictation and Assistant are told apart by a plain label
     and the space above it. Shortcuts and Settings sit at the rail's foot, just above the dock. */
  .group.daily {
    padding-top: 6px;
  }
  .group.setup {
    margin-top: auto;
    padding-top: 16px;
  }
  .group-head {
    padding: 16px 10px 5px;
    color: var(--text-3);
    font: 500 var(--t-2xs) / 1.2 var(--face-ui);
    letter-spacing: 0.01em;
  }
  /* Above the sliding plate, which would otherwise pass over the label between groups. */
  .group-head {
    position: relative;
    z-index: 1;
  }
  /* Flat rows: no borders, gradients, shadows or icon boxes; light alone says hover and here.
     The one moving part is the WinUI selection sliver, 2px of pearl that slides to the row
     you choose (measured, so it lands exactly at any scaling). */
  .ind {
    position: absolute;
    left: 0;
    top: 0;
    width: 2px;
    height: 14px;
    border-radius: 2px;
    background: var(--primary-bg);
    transform: translateY(calc(var(--ind-y) + (var(--ind-h) - 14px) / 2));
    pointer-events: none;
    z-index: 1;
  }
  .ind.ready {
    transition: transform 200ms var(--ease-snap);
  }
  /* The current row's plate travels with the sliver, so the selection moves as one object instead
     of the fill jumping while the sliver slides. Transform only; placed without a transition the
     first time, like the sliver. */
  .plate {
    position: absolute;
    left: 0;
    right: 0;
    top: 0;
    height: var(--ind-h);
    border-radius: 7px;
    background: var(--rail-row-selected);
    transform: translateY(var(--ind-y));
    pointer-events: none;
  }
  .plate.ready {
    transition: transform 200ms var(--ease-snap);
  }
  .nav {
    appearance: none;
    border: 0;
    background: transparent;
    display: flex;
    align-items: center;
    gap: 9px;
    height: 30px;
    padding: 0 8px 0 10px;
    border-radius: 7px;
    color: var(--text-2);
    font: 500 var(--t-sm) / 1 var(--face-ui);
    letter-spacing: -0.005em;
    cursor: pointer;
    position: relative;
    text-align: left;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .nav :global(.icon) {
    color: #7c7c85;
    transition: color var(--dur-fast) var(--ease-std);
  }
  .label {
    text-box: trim-both cap alphabetic;
  }
  .nav:hover {
    background: var(--rail-row-hover);
    color: var(--text);
  }
  .nav:hover :global(.icon),
  .nav.on :global(.icon) {
    color: var(--text);
  }
  .nav:active {
    background: var(--rail-row-active);
  }
  /* The current row's fill is the plate behind it. */
  .nav.on,
  .nav.on:hover,
  .nav.on:active {
    background: transparent;
    color: #fff;
    font-weight: 550;
  }
  .nav:focus-visible {
    outline-offset: -2px;
  }
  /* Credit running low: the wallet glyph, in amber (rose when it's out), at the row's end. */
  .badge {
    margin-left: auto;
    display: grid;
    place-items: center;
  }
  .nav .badge :global(.icon) {
    color: var(--warn);
  }
  .nav .badge.out :global(.icon) {
    color: var(--danger);
  }

  /* ---------- the rail's foot: what Vellum is doing, and what it can still spend ---------- */
  .foot {
    flex: none;
    margin-top: auto;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }
  /* No key yet: one amber row that goes straight to Account. */
  .need {
    appearance: none;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 10px;
    border: 1px solid rgb(var(--warn-rgb) / 0.24);
    border-radius: var(--r-md);
    background: var(--warn-wash);
    color: var(--warn);
    font: 500 var(--t-xs) / 1.2 var(--face-ui);
    text-align: left;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std);
  }
  .need:hover {
    background: rgb(var(--warn-rgb) / 0.17);
    border-color: rgb(var(--warn-rgb) / 0.4);
  }
  .need > :global(.icon:last-child) {
    margin-left: auto;
  }
  /* A new version is ready: the same row shape, in the pearl-neutral of a control (it isn't live
     and isn't a warning, so neither the main colour nor amber). */
  .upd {
    appearance: none;
    position: relative;
    overflow: hidden;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 8px;
    padding: 9px 10px;
    border: 1px solid var(--border-control);
    border-radius: var(--r-md);
    background: rgb(255 255 255 / 0.04);
    box-shadow: var(--bevel-top);
    color: var(--text);
    font: 500 var(--t-xs) / 1.2 var(--face-ui);
    text-align: left;
    cursor: pointer;
    animation: upd-in 220ms var(--ease-out) backwards;
    transition:
      background var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std);
  }
  .upd:hover {
    background: rgb(255 255 255 / 0.075);
    border-color: var(--border-strong);
  }
  .upd:active {
    box-shadow: none;
  }
  .upd:focus-visible {
    outline-offset: 2px;
  }
  .upd > :global(.icon:first-child) {
    flex: none;
  }
  .upd > :global(:is(.icon, .loader):last-of-type) {
    margin-left: auto;
    flex: none;
  }
  .upd > :global(.icon:last-of-type) {
    color: var(--text-3);
  }
  /* Download progress: a 2px pearl hairline along the row's foot. */
  .upd-gauge {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 2px;
    background: var(--primary-bg);
    transform-origin: left;
    transition: transform 160ms linear;
  }
  @keyframes upd-in {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
  }
  .what {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .what b {
    color: var(--text);
    font-weight: 600;
    font-size: var(--t-sm);
  }
  .what small {
    color: var(--text-3);
    font-size: 11.5px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  /* The workspace: ink, with one faint overhead light from the top right behind the top bar and
     the page alike. Static paint; nothing here moves. */
  .main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--ground-light), var(--bg-canvas);
  }
  .page {
    flex: 1;
    overflow-y: auto;
    scrollbar-gutter: stable;
  }
  .page-inner {
    max-width: calc(820px + 64px);
    margin: 0 auto;
    padding: var(--s-6) var(--s-8) var(--s-12);
  }
  .page-inner.wide {
    max-width: calc(960px + 64px);
  }
  @media (max-width: 960px) {
    .page-inner {
      padding: var(--s-5) var(--s-5) var(--s-10);
    }
  }
  .page-inner.full {
    max-width: none;
    min-height: 100%;
    padding: 0;
  }
  /* Content passes under the top bar rather than being cut by it: a short shade appears below the
     bar over the first 24px of scroll and stays while the page is scrolled. It is driven by the
     pane's own scroll position (a scroll timeline), so it runs on the compositor, needs no
     listener and does nothing while the page is still. */
  @supports (animation-timeline: scroll()) and (timeline-scope: --page) {
    .main {
      position: relative;
      timeline-scope: --page;
    }
    .page {
      scroll-timeline: --page block;
    }
    .main::after {
      content: "";
      position: absolute;
      left: 0;
      right: 0;
      top: 44px;
      height: 18px;
      z-index: 2;
      pointer-events: none;
      background: linear-gradient(to bottom, rgb(0 0 0 / 0.5), rgb(0 0 0 / 0.16) 45%, transparent);
      opacity: 0;
      animation: under-bar linear both;
      animation-timeline: --page;
      animation-range: 0 24px;
    }
    @keyframes under-bar {
      to {
        opacity: 1;
      }
    }
    /* Reduced motion: the shade is there or not, with no fade over the first 24px. (A scroll
       timeline ignores the calm rule's short duration, so the range itself is shortened.) */
    :global(:root.calm) .main::after {
      animation-range: 0 1px;
    }
  }
  @media (forced-colors: active) {
    .ind {
      background: Highlight;
      forced-color-adjust: none;
    }
    .plate {
      background: transparent;
      outline: 1px solid CanvasText;
      outline-offset: -1px;
    }
    .main::after {
      display: none;
    }
  }

  /* Changing pages is instant and crisp: the new page fades up 3px in 140ms, once, as a whole.
     No blur filters (animated blur kept ~8 MB in the renderer); fill "backwards" only, so nothing
     keeps a transform afterwards (sticky bars stay sticky). */
  .page-inner {
    animation: page-in 140ms var(--ease-out) backwards;
  }
  @keyframes page-in {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }
  /* While the launch intro plays, the app waits behind it. */
  .frame.held :global(*) {
    animation-play-state: paused !important;
  }

  /* ---------- launch intro ---------- */
  .intro {
    position: fixed;
    inset: 0;
    z-index: 100;
    pointer-events: none;
    display: grid;
    place-items: center;
  }
  .veil {
    position: absolute;
    inset: 0;
    pointer-events: auto; /* nothing hidden behind the intro can be clicked by accident */
    background:
      radial-gradient(ellipse 60% 46% at 50% 100%, rgb(255 255 255 / 0.055), transparent 72%),
      radial-gradient(ellipse 38% 34% at 50% 40%, rgb(var(--live-rgb) / 0.16), transparent 68%),
      radial-gradient(ellipse 22% 20% at 52% 36%, rgb(255 244 214 / 0.07), transparent 70%),
      #050506;
  }
  /* The voice horizon rises under the lockup: a halftone ridge in cobalt and ice. */
  .intro-field {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 52%;
    -webkit-mask-image: linear-gradient(to bottom, transparent, #000 30%, #000 70%, transparent);
    mask-image: linear-gradient(to bottom, transparent, #000 30%, #000 70%, transparent);
  }
  .lockup {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 20px;
    margin-top: -70px;
  }
  .intro-mark {
    transform-origin: center;
  }
  .intro-word {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
  }
  .intro-name {
    font: 700 40px/1 var(--face-ui);
    letter-spacing: -0.035em;
    color: var(--text);
  }
  .intro-name span {
    display: inline-block;
    animation: letter 560ms var(--ease-out) backwards;
    animation-delay: calc(460ms + var(--i) * 40ms);
  }
  .intro-tag {
    font: 600 10.5px/1 var(--face-mono);
    letter-spacing: 0.22em;
    text-transform: uppercase;
    color: var(--text-3);
    animation: letter 520ms var(--ease-out) backwards;
    animation-delay: 760ms;
  }
  @keyframes letter {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }
</style>
