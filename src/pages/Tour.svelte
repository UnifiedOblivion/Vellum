<script lang="ts">
  /* The welcome tour: shown on first run (until onboarded) and from Settings › General.
   * Seven steps: welcome, dictation shortcuts and assistant shortcuts (changed on a live
   * keyboard), what cleanup does, what the assistant can do, circle-to-point and edit-in-place,
   * then the OpenRouter key, the microphone and a real try. Skip is always one click away. */
  import { onMount, onDestroy } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { api, on, type OverlayState } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import { icons, type IconName } from "../lib/icons";
  import { capture, ACTION_LABEL } from "../lib/capture.svelte";
  import type { ActionId } from "../lib/keyboard";
  import { toast } from "../lib/toast.svelte";
  import { isCalm } from "../lib/motion";
  import { previewCleanup, SAMPLE_RAW } from "../lib/preview";
  import { restingBars } from "../lib/level";
  import Icon from "../components/Icon.svelte";
  import Mark from "../components/Mark.svelte";
  import Keys, { TONE } from "../components/Keys.svelte";
  import Loader from "../components/Loader.svelte";
  import Switch from "../components/Switch.svelte";
  import Segmented from "../components/Segmented.svelte";
  import Signal from "../components/Signal.svelte";
  import Manuscript from "../components/Manuscript.svelte";
  import DotField from "../components/DotField.svelte";
  import BindCard from "../components/BindCard.svelte";
  import ActionWell from "../components/ActionWell.svelte";
  import VisualKeyboard, { type Binding } from "../components/VisualKeyboard.svelte";

  let {
    replay = false,
    hasKey = false,
    markHidden = false,
    onfinish,
    onkeychange,
  }: { replay?: boolean; hasKey?: boolean; markHidden?: boolean; onfinish: () => void; onkeychange?: (v: boolean) => void } = $props();

  const win = getCurrentWindow();
  const s = $derived(store.settings!);

  /** `area` is the part of the app a step is about; the flow backdrop redraws when it changes. */
  type Step = { id: string; short: string; area: "dictate" | "assist" | "system" };
  const STEPS: Step[] = [
    { id: "welcome", short: "Welcome", area: "dictate" },
    { id: "dictate", short: "Dictation", area: "dictate" },
    { id: "assist", short: "Assistant", area: "assist" },
    { id: "cleanup", short: "Cleanup", area: "dictate" },
    { id: "abilities", short: "Abilities", area: "assist" },
    { id: "point", short: "Point & edit", area: "assist" },
    { id: "connect", short: "Connect", area: "system" },
  ];

  let step = $state(0);
  let dir = $state<1 | -1>(1);
  let seen = $state(0);
  const cur = $derived(STEPS[step]);
  const last = $derived(step === STEPS.length - 1);
  const two = (n: number) => String(n).padStart(2, "0");

  // On first run the launch mark flies onto the hero mark (App holds it hidden meanwhile), so it
  // lands already written: the hero mark stays still under it instead of drawing itself again.
  // Coming back to the welcome step later writes it as usual.
  let flown = $state(false);
  $effect.pre(() => {
    if (markHidden) flown = true;
  });

  function goto(n: number) {
    if (n < 0 || n >= STEPS.length || n === step) return;
    if (capture.action) capture.cancel();
    if (step === 0) flown = false;
    dir = n > step ? 1 : -1;
    step = n;
    seen = Math.max(seen, n);
    document.querySelector(".tour-body")?.scrollTo({ top: 0 });
  }
  const next = () => (last ? done() : goto(step + 1));
  const back = () => goto(step - 1);

  /** As the main window's own close: what was set in the last moment is saved first, not
   *  dropped with its debounce timer. */
  async function closeToTray() {
    await store.flush();
    await win.close();
  }

  function done() {
    if (capture.action) capture.cancel();
    onfinish();
  }
  function skip() {
    if (capture.action) capture.cancel();
    if (!replay) toast("Tour skipped. You can replay it anytime in Settings › Startup.", "info", 4200);
    onfinish();
  }

  function onkey(e: KeyboardEvent) {
    if (capture.action) return;
    const t = e.target as HTMLElement;
    if (t.closest("input, textarea, select, [contenteditable]")) return;
    if (e.key === "ArrowRight" || (e.key === "Enter" && !t.closest("button, a"))) {
      e.preventDefault();
      next();
    } else if (e.key === "ArrowLeft") {
      e.preventDefault();
      back();
    }
  }

  // ---------- shortcuts ----------
  const DICTATE_ACTIONS: ActionId[] = ["dictateHotkey", "handsFreeHotkey", "commandHotkey"];
  const ASSIST_ACTIONS: ActionId[] = ["askHotkey", "pasteLastHotkey"];
  /** The actions with a card on this step. Clicking a key picks only one of these. */
  const stepActions = $derived(cur.id === "assist" ? ASSIST_ACTIONS : DICTATE_ACTIONS);
  const binding = (id: ActionId): Binding => ({ id, label: ACTION_LABEL[id], keys: s[id].keys, tone: TONE[id] });
  // Every shortcut stays on the board, this step's first, so a key shared with the other step's
  // shortcuts picks this step's.
  const bindings = $derived<Binding[]>([...stepActions, ...[...DICTATE_ACTIONS, ...ASSIST_ACTIONS].filter((a) => !stepActions.includes(a))].map(binding));
  function pickKey(a: ActionId) {
    if (!stepActions.includes(a)) return;
    if (cur.id === "assist") focusAssist = a;
    else focusDictate = a;
  }
  let focusDictate = $state<ActionId>("dictateHotkey");
  let focusAssist = $state<ActionId>("askHotkey");
  const kbFocus = $derived(capture.action ?? (cur.id === "assist" ? focusAssist : focusDictate));
  const kbHeld = $derived(capture.held.length ? capture.held : capture.problem ? capture.chord : []);

  // ---------- cleanup demo ----------
  const CLEAN = $derived(previewCleanup(s.cleanup.level === "raw" ? { ...s.cleanup, level: "standard" } : s.cleanup));
  let demo = $state<"idle" | "listening" | "writing" | "done">("idle");
  let typed = $state(0);
  let view = $state<"clean" | "edits">("edits");
  const words = SAMPLE_RAW.split(" ");
  const stage = $derived(demo === "idle" ? 0 : demo === "listening" ? 2 : demo === "writing" ? 4 : 5);
  /** The composer's ribbon: 48 reeds of 2px, a calm voice silhouette at rest. */
  const REEDS = restingBars(48, 0.16, 0.6, 0.9);
  const PIPE: { icon: IconName; name: string; line: string }[] = [
    { icon: "keyboard", name: "Hold your shortcut", line: "In any app, wherever your cursor is." },
    { icon: "voice", name: "Speak naturally", line: "Pauses, fillers, and restarts are fine." },
    { icon: "mic", name: "Transcribe", line: "Your words, in about a second." },
    { icon: "quill", name: "Clean up", line: "Removes fillers and repeats, applies self-corrections, and matches names on screen." },
    { icon: "insert", name: "Insert at cursor", line: "Cleaned text appears in the style set for that app." },
  ];
  let timers: number[] = [];
  function clearTimers() {
    timers.forEach((t) => clearTimeout(t));
    timers = [];
  }
  function runDemo() {
    clearTimers();
    if (isCalm()) {
      typed = words.length;
      demo = "done";
      return;
    }
    demo = "listening";
    typed = 0;
    words.forEach((_, i) => timers.push(window.setTimeout(() => (typed = i + 1), 260 + i * 95)));
    const end = 260 + words.length * 95;
    timers.push(window.setTimeout(() => (demo = "writing"), end + 150));
    timers.push(window.setTimeout(() => (demo = "done"), end + 1050));
  }
  $effect(() => {
    if (cur.id === "cleanup") runDemo();
    else {
      clearTimers();
      demo = "idle";
    }
  });

  // ---------- abilities ----------
  type Ability = { id: string; icon: IconName; name: string; line: string; said: string; chip: string; answer: string; confirm?: string; follow?: [string, string] };
  const ABILITIES: Ability[] = [
    {
      id: "research",
      icon: "search",
      name: "Research",
      line: "Spoken summary and cited report in Notes",
      said: "Research quiet mechanical keyboards under a hundred dollars and save a report.",
      chip: "Researching · 12 sources",
      answer: "Three stand out for sound and build quality. I saved the full comparison, with sources, to Notes.",
    },
    {
      id: "pc",
      icon: "window",
      name: "Your PC and apps",
      line: "Settings, apps, and windows; confirms before risky actions",
      said: "Turn on dark mode and open Spotify.",
      chip: "Windows settings · apps",
      answer: "Dark mode is on.",
      confirm: "Open Spotify?",
    },
    {
      id: "remind",
      icon: "alarm",
      name: "Reminders and calendar",
      line: "Alarms, repeating reminders, events",
      said: "Remind me every weekday at nine to check the build.",
      chip: "Every weekday · 9:00 AM",
      answer: "Done. I'll remind you Monday to Friday at 9:00 AM.",
    },
    {
      id: "notes",
      icon: "note",
      name: "Notes and memory",
      line: "Voice notes and saved memory facts",
      said: "Take a note: launch email, lead with the free tier, send Thursday.",
      chip: "Saved to Notes",
      answer: "Saved as “Launch email”.",
    },
    {
      id: "talk",
      icon: "voice",
      name: "Follow-ups",
      line: "Spoken answers with follow-ups within a minute",
      said: "What does this error in my terminal mean?",
      chip: "Reading your screen",
      answer: "Port 1420 is already in use, so the dev server couldn't start.",
      follow: ["How do I free it?", "Close the other dev server, or run it on a different port."],
    },
  ];
  let ability = $state(0);
  const ab = $derived(ABILITIES[ability]);
  function abKey(e: KeyboardEvent) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      e.stopPropagation();
      ability = (ability + (e.key === "ArrowDown" ? 1 : ABILITIES.length - 1)) % ABILITIES.length;
      (e.currentTarget as HTMLElement).querySelectorAll<HTMLElement>("[role=tab]")[ability]?.focus();
    }
  }
  /** The card speaks its answer for a moment, as the real one does, then settles. */
  let speaking = $state(false);
  let speakTimer: number | undefined;
  $effect(() => {
    void ability;
    clearTimeout(speakTimer);
    if (cur.id !== "abilities" || isCalm()) {
      speaking = false;
      return;
    }
    speaking = true;
    speakTimer = window.setTimeout(() => (speaking = false), 3000);
  });
  /** The turns on the card: a follow-up shows the first exchange dimmed above the current one. */
  const turns = $derived(
    ab.follow
      ? [
          { q: ab.said, a: ab.answer, past: true },
          { q: ab.follow[0], a: ab.follow[1], past: false },
        ]
      : [{ q: ab.said, a: ab.answer, past: false }],
  );

  // ---------- point & edit ----------
  let pointRun = $state(0);
  /** A quiet week with one spike (viewBox 400×132, baseline at 120). */
  const CHART_LINE = "M12 98 L43 92 L75 100 L106 88 L137 94 L169 84 L200 24 L231 80 L263 90 L294 80 L325 86 L357 76 L388 82";
  /** A hand-drawn loop round the spike's peak; its badge sits on the loop's top-right point. */
  const LOOP = "M198 9 C220 8 234 21 233 37 C232 53 218 63 199 62 C180 61 166 50 167 35 C168 20 178 10 198 9 Z";

  // ---------- connect ----------
  let key = $state("");
  let keyBusy = $state(false);
  let keyErr = $state("");
  let devices = $state<string[]>([]);
  let practice = $state("");
  let heard = $state(false);
  async function saveKey(e: SubmitEvent) {
    e.preventDefault();
    keyBusy = true;
    keyErr = "";
    try {
      await api.setApiKey(key.trim());
      key = "";
      onkeychange?.(true);
    } catch (err) {
      keyErr = String(err);
    } finally {
      keyBusy = false;
    }
  }

  let un: (() => void) | undefined;
  let gone = false;
  onMount(async () => {
    window.addEventListener("keydown", onkey);
    on<OverlayState>("vellum://overlay", (o) => {
      if (o.phase === "done" && cur.id === "connect") heard = true;
    }).then((u) => (gone ? u() : (un = u)));
    devices = await api.listDevices().catch(() => []);
  });
  onDestroy(() => {
    gone = true;
    window.removeEventListener("keydown", onkey);
    clearTimers();
    clearTimeout(speakTimer);
    un?.();
    if (capture.action) capture.cancel();
  });

  const primary = $derived(step === 0 ? "Get started" : last ? (replay ? "Finish tour" : "Start using Vellum") : "Continue");
</script>

<div class="tour">
  <!-- ---------- bar: brand, the steps as a slim progress line, skip, window buttons ---------- -->
  <header class="bar" data-tauri-drag-region>
    <div class="brand" data-tauri-drag-region>
      <Mark size={20} mode="still" />
      <span class="word" data-tauri-drag-region>Vellum</span>
    </div>
    <div class="mid" data-tauri-drag-region>
      <nav class="steps" aria-label="Tour steps">
        {#each STEPS as st, i (st.id)}
          <button
            class="pill"
            class:on={i === step}
            class:done={i < step}
            disabled={i > seen && i !== step + 1}
            aria-current={i === step ? "step" : undefined}
            aria-label="Step {i + 1}: {st.short}"
            onclick={() => goto(i)}
            title="Step {i + 1}: {st.short}"><i><b class="num">{two(i + 1)}</b></i></button
          >
        {/each}
      </nav>
      <span class="readout" aria-hidden="true" data-tauri-drag-region
        ><i class="num">{two(step + 1)} / {two(STEPS.length)}</i><span class="sep">·</span><b>{cur.short}</b></span
      >
    </div>
    <div class="right">
      <button class="btn sm quiet skip" onclick={skip} title={replay ? "Close the tour" : "Skip the tour"} data-tip-desc={replay ? undefined : "Replay it anytime in Settings › Startup."}>
        {replay ? "Close tour" : "Skip tour"}
      </button>
      <span class="divider" aria-hidden="true"></span>
      <div class="wctl">
        <button aria-label="Minimize" title="Minimize" onclick={() => win.minimize()}>{@html icons.min}</button>
        <button aria-label="Maximize" title="Maximize" onclick={() => win.toggleMaximize()}>{@html icons.max}</button>
        <button aria-label="Close to tray" title="Close to tray" class="close" onclick={closeToTray}>{@html icons.close}</button>
      </div>
    </div>
  </header>

  <!-- ---------- body ---------- -->
  <main class="tour-body" class:centred={step !== 0}>
    <div class="backdrop" class:welcome={step === 0} aria-hidden="true">
      {#if step === 0}
        <DotField variant="horizon" seed={7} crest={0.42} />
      {:else}
        {#key cur.area}<DotField variant="flow" seed={step === 6 ? 11 : 5} pitch={6} />{/key}
      {/if}
    </div>

    {#key step}
      <section class="stage" class:back={dir < 0} class:keys-step={cur.id === "dictate" || cur.id === "assist"} aria-labelledby="tour-h">
        {#if cur.id === "welcome"}
          <div class="welcome">
            <span class="hero-mark" class:hidden={markHidden} data-intro-target><Mark size={64} mode={markHidden || flown ? "still" : "write"} delay={100} /></span>
            <p class="hello">{replay ? "Welcome back" : "Welcome to Vellum"}</p>
            <h1 id="tour-h" class="hero">Dictate anywhere.<br /><span class="lit-line">Ask for anything.</span></h1>
            <p class="lede center">
              Vellum turns speech into clean text in any Windows app and puts a screen-aware assistant one shortcut away. This tour takes about a
              minute.
            </p>
            <div class="pillars">
              <div class="pillar">
                <ActionWell tone="dictate" size={40} glyph={20} />
                <b>Dictate anywhere</b>
                <span>Hold a shortcut and speak. Fillers, repeats, and false starts are cleaned up before text is inserted.</span>
                <Keys keys={s.dictateHotkey.keys} size="sm" tone="dictate" />
              </div>
              <div class="pillar">
                <ActionWell tone="ask" size={40} glyph={20} />
                <b>Ask assistant</b>
                <span>Questions, research, reminders, notes, and Windows settings, answered aloud.</span>
                <Keys keys={s.askHotkey.keys} size="sm" tone="ask" />
              </div>
              <div class="pillar">
                <span class="p-ico lit-well" aria-hidden="true"><Icon name="shield" size={20} /></span>
                <b>Local and open</b>
                <span>Native Windows app. History stays on this PC, and AI requests use your own OpenRouter API key.</span>
                <span class="tag">Open source</span>
              </div>
            </div>
          </div>
        {:else if cur.id === "dictate" || cur.id === "assist"}
          {@const isD = cur.id === "dictate"}
          <div class="head">
            <h1 id="tour-h" class="h-tour">{isD ? "Set your dictation shortcuts." : "Set your assistant shortcuts."}</h1>
            <p class="lede">
              {#if isD}Click <b>Change</b>, press your chosen keys together, and release. The keyboard highlights keys as you press them. Press Esc to cancel.
              {:else}Hold Ask to speak a request and hear the answer aloud. Press again within a minute to follow up.{/if}
            </p>
          </div>
          <div class="kb-wrap">
            <VisualKeyboard
              {bindings}
              focus={kbFocus}
              held={kbHeld}
              capturing={capture.action}
              conflict={!!capture.problem && !capture.held.length}
              saved={capture.savedAt}
              onpick={pickKey}
            />
          </div>
          <!-- Both shortcut steps end in one row of three equal cards, so they fit the window alike. -->
          {#if isD}
            <div class="binds">
              <BindCard action="dictateHotkey" blurb="Hold, speak, release. Cleaned text inserts at your cursor." focused={kbFocus === "dictateHotkey"} onfocus={(a) => (focusDictate = a)} />
              <BindCard action="handsFreeHotkey" blurb="Press once to start, and again to finish. Built for longer passages." focused={kbFocus === "handsFreeHotkey"} onfocus={(a) => (focusDictate = a)} />
              <BindCard action="commandHotkey" blurb="Select text, hold, and say how to change it." focused={kbFocus === "commandHotkey"} onfocus={(a) => (focusDictate = a)} />
            </div>
          {:else}
            <div class="binds">
              <BindCard action="askHotkey" blurb="Hold, ask, release. Works in any app over what you're doing." focused={kbFocus === "askHotkey"} onfocus={(a) => (focusAssist = a)} />
              <BindCard action="pasteLastHotkey" blurb="Insert your last dictation at the cursor again." focused={kbFocus === "pasteLastHotkey"} onfocus={(a) => (focusAssist = a)} />
              <div class="opt" class:on={s.circleToPoint}>
                <div class="opt-top">
                  <span class="opt-well lit-well" aria-hidden="true">
                    <!-- a loop drawn round something, its numbered badge at the top right -->
                    <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6"
                      ><path d="M12.8 4.42A6.5 5.75 0 1 0 15.86 7.53" /><circle
                        cx="15.25"
                        cy="4.25"
                        r="2"
                        fill="currentColor"
                        stroke="none"
                      /></svg
                    >
                  </span>
                  <div class="opt-what">
                    <div class="opt-name">Circle to point</div>
                    <div class="opt-blurb">Hold Ask, circle anything on screen, and say “this”.</div>
                  </div>
                </div>
                <div class="opt-foot">
                  <span class="opt-state">{s.circleToPoint ? "On" : "Off"}</span>
                  <Switch label="Circle to point" bind:checked={s.circleToPoint} onchange={() => store.persist()} />
                </div>
              </div>
            </div>
          {/if}
        {:else if cur.id === "cleanup"}
          <div class="head">
            <h1 id="tour-h" class="h-tour">Speak naturally. <span class="soft">Insert clean text.</span></h1>
            <p class="lede">Vellum removes fillers and repeats, keeps your correction when you change course, and matches names visible on screen.</p>
          </div>
          <div class="split">
            <!-- Home's composer, playing an example: the words arrive as spoken, then come out
                 clean; its instrument bar carries the state, the voice and the keys. -->
            <div class="composer demo {demo}">
              <div class="demo-head">
                <Segmented
                  label="Preview display"
                  value={view}
                  onchange={(v) => (view = v)}
                  options={[
                    { value: "edits", label: "Changes" },
                    { value: "clean", label: "Final text" },
                  ]}
                />
                <button class="btn sm quiet replay" onclick={runDemo} title="Replay example"><Icon name="retry" size={13} />Replay</button>
              </div>
              <div class="page-well">
                {#if demo === "done"}
                  <Manuscript raw={SAMPLE_RAW} text={CLEAN} {view} summary />
                {:else}
                  <p class="ms raw">{words.slice(0, typed).join(" ")}<span class="caret"></span></p>
                {/if}
              </div>
              <div class="instrument">
                <span class="status" aria-live="polite">
                  <span class="sig" aria-hidden="true">
                    {#if demo === "done"}<Icon name="check" size={14} />{:else if demo === "writing"}<Signal state="writing" size={15} />{:else if demo === "listening"}<Signal
                        state="live"
                        size={15}
                      />{:else}<Signal state="ready" size={15} />{/if}
                  </span>
                  {#if demo === "listening"}Listening{:else if demo === "writing"}Cleaning up{:else if demo === "done"}Inserted{:else}Ready{/if}
                </span>
                <span class="ribbon" aria-hidden="true">
                  {#each REEDS as h, i (i)}<i style:--h={h} style:--i={i}></i>{/each}
                </span>
                <Keys keys={s.dictateHotkey.keys} size="sm" tone="dictate" down={demo === "listening" ? s.dictateHotkey.keys : []} />
              </div>
            </div>
            <!-- The pipeline, lit in step with the demo on the left. -->
            <ol class="pipe" style:--fill={stage <= 1 ? 0 : (stage - 1) / 4} aria-label="How a dictation travels">
              {#each PIPE as p, i (p.name)}
                <li class:lit={stage > i} class:now={stage === i + 1 && demo !== "done"} class:live={i === 1 && demo === "listening"}>
                  <span class="node"><Icon name={p.icon} size={14} /></span>
                  <div>
                    <b>{p.name}</b>
                    <span>{p.line}</span>
                  </div>
                  {#if i === 4 && demo === "done"}<span class="arrived"><Icon name="check" size={13} /></span>{/if}
                </li>
              {/each}
            </ol>
          </div>
        {:else if cur.id === "abilities"}
          <div class="head">
            <h1 id="tour-h" class="h-tour">An assistant that <span class="soft">works across Windows.</span></h1>
            <p class="lede">Hold <Keys keys={s.askHotkey.keys} size="sm" tone="ask" /> in any app and ask. It answers aloud and confirms before risky actions like sending, deleting, or buying.</p>
          </div>
          <div class="abilities">
            <!-- svelte-ignore a11y_interactive_supports_focus -->
            <div class="ab-tabs" role="tablist" aria-orientation="vertical" tabindex="-1" onkeydown={abKey}>
              {#each ABILITIES as a, i (a.id)}
                <button role="tab" aria-selected={i === ability} tabindex={i === ability ? 0 : -1} class:on={i === ability} onclick={() => (ability = i)}>
                  <span class="ab-ico"><Icon name={a.icon} size={16} /></span>
                  <span class="ab-txt"><b>{a.name}</b><small>{a.line}</small></span>
                </button>
              {/each}
            </div>
            <!-- What you'll actually see: the overlay's answer card, small, over a stand-in desktop
                 above the taskbar, with the resting pill under it. -->
            <div class="desk" role="tabpanel" aria-label={ab.name}>
              <span class="win w1" aria-hidden="true"><i></i></span>
              <span class="win w2" aria-hidden="true"><i></i></span>
              {#key ability}
                <section class="a-card" class:live={speaking}>
                  <header class="a-head">
                    <span class="voice" class:on={speaking} class:lit={speaking} aria-hidden="true"><i></i><i></i><i></i><i></i><i></i></span>
                    <span class="a-title">{speaking ? "Speaking" : "Vellum"}</span>
                    {#if speaking}<span class="b slim" aria-hidden="true">{@html icons.pause}Stop</span>{/if}
                    <span class="b quiet" aria-hidden="true">{@html icons.x}</span>
                  </header>
                  <div class="thread">
                    {#each turns as t, i (i)}
                      <article class="turn" class:past={t.past}>
                        <p class="q">{t.q}</p>
                        {#if !t.past}
                          <ul class="tools">
                            <li class={ab.confirm ? "ask" : "ok"}>{@html ab.confirm ? icons.info : icons.check}{ab.chip}</li>
                          </ul>
                        {/if}
                        <p class="a">{t.a}</p>
                      </article>
                    {/each}
                  </div>
                  <footer class="a-foot" aria-hidden="true">
                    {#if ab.confirm}
                      <span class="confirm-q">{ab.confirm}</span>
                      <span class="b go">{@html icons.check}Confirm</span>
                      <span class="b">Cancel</span>
                    {:else if ab.id === "research"}
                      <span class="b go">{@html icons.note}Open report</span>
                      <span class="b">{@html icons.copy}Copy</span>
                    {:else}
                      <span class="b">{@html icons.copy}Copy</span>
                      <span class="b">{@html icons.insert}Insert</span>
                    {/if}
                    {#if !ab.confirm}<span class="hint"><span class="kbds">{#each s.askHotkey.keys as k}<kbd aria-label={k}
                            >{#if k === "Win"}<svg class="win-glyph" viewBox="0 0 12 12" fill="currentColor" aria-hidden="true"
                                ><rect x="0.5" y="0.5" width="4.8" height="4.8" rx="0.6" /><rect x="6.7" y="0.5" width="4.8" height="4.8" rx="0.6" /><rect
                                  x="0.5"
                                  y="6.7"
                                  width="4.8"
                                  height="4.8"
                                  rx="0.6"
                                /><rect x="6.7" y="6.7" width="4.8" height="4.8" rx="0.6" /></svg
                              >{:else}{k}{/if}</kbd
                          >{/each}</span> to reply</span>{/if}
                  </footer>
                </section>
              {/key}
              <span class="rest-pill" aria-hidden="true">{#each [0, 1, 2, 3, 4] as i (i)}<i></i>{/each}</span>
              <span class="taskbar" aria-hidden="true">{#each [0, 1, 2, 3, 4] as i (i)}<i class:here={i === 2}></i>{/each}</span>
            </div>
          </div>
        {:else if cur.id === "point"}
          <div class="head">
            <h1 id="tour-h" class="h-tour">Point with your mouse. <span class="soft">Edit with your voice.</span></h1>
            <p class="lede">Reference anything on screen or revise text directly in place.</p>
          </div>
          {#key pointRun}
            <div class="duo">
              <div class="trick">
                <div class="t-head">
                  <b>Circle to point</b>
                  <span class="how">Hold <Keys keys={s.askHotkey.keys} size="sm" tone="ask" /> and circle</span>
                </div>
                <!-- The chart keeps to the top of the screen and the answer sits under its baseline,
                     so nothing covers the data. The circle is the app's own ink: violet (it is drawn
                     while Ask is held), cased glow, deep rim, pale core, and its numbered badge. -->
                <div class="screen" aria-hidden="true">
                  <svg viewBox="0 0 400 132" class="chart">
                    <defs>
                      <linearGradient id="tour-area" x1="0" y1="0" x2="0" y2="1">
                        <stop offset="0" stop-color="#fff" stop-opacity="0.1" />
                        <stop offset="1" stop-color="#fff" stop-opacity="0" />
                      </linearGradient>
                    </defs>
                    <g class="grid">{#each [32, 64, 96] as y}<line x1="8" x2="392" y1={y} y2={y} />{/each}</g>
                    <line class="base" x1="8" x2="392" y1="120" y2="120" />
                    <path class="area" d="{CHART_LINE} L388 120 L12 120 Z" />
                    <path class="trend" d={CHART_LINE} />
                    <circle class="apex" cx="200" cy="24" r="3.5" />
                    <g class="ink">
                      <path class="wash" d={LOOP} />
                      <path class="glow" pathLength="100" d={LOOP} />
                      <path class="case" pathLength="100" d={LOOP} />
                      <path class="core" pathLength="100" d={LOOP} />
                    </g>
                    <g transform="translate(226 18)">
                      <g class="badge">
                        <circle r="10.5" class="ring" />
                        <circle r="8.75" class="dot" />
                        <text y="0.5">1</text>
                      </g>
                    </g>
                  </svg>
                  <div class="bubble"><Mark size={12} mode="still" />That spike is Tuesday's release.</div>
                </div>
                <p class="t-say">You: “What happened here?”</p>
              </div>
              <div class="trick">
                <div class="t-head">
                  <b>Edit or write</b>
                  <span class="how">Select, hold <Keys keys={s.commandHotkey.keys} size="sm" tone="edit" /></span>
                </div>
                <!-- The selection is spoken over, then struck, and the rewrite lands under it, so the
                     finished frame still shows what changed. Entrances only (fill backwards). -->
                <div class="screen editor" aria-hidden="true">
                  <div class="doc">
                    <span class="line short"></span>
                    <span class="was">hey can u send the file asap thx</span>
                    <span class="now">Could you send me the file when you have a moment? Thank you.</span>
                    <span class="line mid"></span>
                  </div>
                  <span class="chip-say"><Icon name="mic" size={12} />“Make this polite”</span>
                </div>
                <p class="t-say">With nothing selected, Vellum writes at the cursor instead.</p>
              </div>
            </div>
          {/key}
          <div class="center-row"><button class="btn sm quiet" onclick={() => pointRun++}><Icon name="retry" size={13} />Play again</button></div>
        {:else}
          <div class="head">
            <h1 id="tour-h" class="h-tour">Add your API key, <span class="soft">then test dictation.</span></h1>
            <p class="lede">Vellum uses your own OpenRouter API key: no subscription, roughly a tenth of a cent per minute of speech. Stored in Windows Credential Manager.</p>
          </div>
          <div class="split connect">
            <div class="rows conn">
              <div class="row stack">
                <div>
                  <div class="row-label">OpenRouter API key</div>
                  <div class="row-help">
                    Create one at <button class="link" onclick={() => api.openUrl("https://openrouter.ai/keys")}>openrouter.ai/keys</button>, add a few dollars of credit, and paste it here.
                  </div>
                </div>
                {#if hasKey}
                  <div class="have"><Icon name="shield" size={16} />API key saved. You can replace it anytime in Settings › Account.</div>
                {:else}
                  <form class="keyform" onsubmit={saveKey}>
                    <input class="input" type="password" autocomplete="off" spellcheck="false" placeholder="sk-or-v1-…" bind:value={key} aria-label="OpenRouter API key" />
                    <button class="btn primary" type="submit" disabled={!key.trim() || keyBusy}>{#if keyBusy}<Loader />Checking…{:else}Verify and save{/if}</button>
                  </form>
                  {#if keyErr}<p class="err" role="alert">{keyErr}</p>{/if}
                {/if}
              </div>
              <div class="row stack">
                <div>
                  <div class="row-label">Microphone</div>
                  <div class="row-help">A headset or close desk microphone gives the best accuracy.</div>
                </div>
                <select
                  class="select"
                  value={s.inputDevice ?? ""}
                  onchange={(e) => store.update((st) => (st.inputDevice = (e.currentTarget as HTMLSelectElement).value || null))}
                  aria-label="Microphone"
                >
                  <option value="">Windows default</option>
                  {#each devices as d}<option value={d}>{d}</option>{/each}
                </select>
              </div>
            </div>
            <!-- The practice pad: the same composer as Home's, ruled while it has focus. -->
            <div class="composer try" class:heard>
              <div class="try-head">
                <b>Test dictation</b>
                <Keys keys={s.dictateHotkey.keys} size="sm" tone="dictate" />
              </div>
              <textarea class="ruled" bind:value={practice} placeholder="Click here, hold the shortcut, and dictate a sentence with a filler word." aria-label="Dictation test area"></textarea>
              {#if heard}
                <p class="try-foot ok"><Icon name="check" size={14} />Ready to go. Vellum stays in the system tray, and past dictations are saved in History.</p>
              {:else if !hasKey}
                <p class="try-foot note"><Icon name="key" size={14} />Add an API key above to test dictation here, or finish and add one later in Settings.</p>
              {/if}
            </div>
          </div>
        {/if}
      </section>
    {/key}
  </main>

  <!-- ---------- foot: back on the left; the way on, and its key, on the right ---------- -->
  <footer class="foot">
    <button class="btn quiet back" onclick={back} disabled={step === 0}><Icon name="chevron" size={14} />Back</button>
    <div class="foot-right">
      <span class="hint">or press <Keys keys={["Enter"]} size="sm" /></span>
      <button class="btn primary go" onclick={next}>{primary}<Icon name="arrowRight" size={15} /></button>
    </div>
  </footer>
</div>

<style>
  .tour {
    height: 100%;
    display: grid;
    grid-template-rows: 44px minmax(0, 1fr) 56px;
    background: var(--bg-canvas);
  }

  /* ---------- bar ---------- */
  .bar {
    position: relative;
    z-index: 2;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: stretch;
    background: var(--bg-rail);
    border-bottom: 1px solid var(--border-subtle);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 0 16px 0 17px;
  }
  .word {
    font: 600 14.5px / 1 var(--face-ui);
    letter-spacing: -0.02em;
    text-box: trim-both cap alphabetic;
  }
  /* The steps: seven slim segments, finished ones half lit, upcoming ones faint. The current one
     swells into a pearl capsule carrying its number in ink, so it can't be mistaken for a
     finished bar; its name sits beside the row. */
  .mid {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 14px;
  }
  .steps {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .pill {
    appearance: none;
    display: grid;
    align-items: center;
    width: 28px;
    height: 24px;
    padding: 0;
    border: 0;
    background: none;
    cursor: pointer;
    border-radius: 4px;
    transition: width 260ms var(--ease-snap);
  }
  .pill i {
    display: grid;
    place-items: center;
    height: 3px;
    overflow: hidden;
    border-radius: 2px;
    background: rgb(255 255 255 / 0.12);
    transition:
      height 260ms var(--ease-snap),
      border-radius 260ms var(--ease-snap),
      background var(--dur-std) var(--ease-std),
      box-shadow var(--dur-std) var(--ease-std);
  }
  .pill i b {
    font: 650 10.5px / 1 var(--face-mono);
    letter-spacing: 0.02em;
    color: var(--text-inv);
    opacity: 0;
    transform: scale(0.6);
    transition:
      opacity 160ms var(--ease-std),
      transform 260ms var(--ease-snap);
  }
  .pill.done i {
    background: rgb(255 255 255 / 0.4);
  }
  .pill.on {
    width: 38px;
  }
  .pill.on i {
    height: 18px;
    border-radius: var(--r-soft);
    background: var(--primary-bg);
    box-shadow:
      0 0 0 3px rgb(255 255 255 / 0.07),
      0 1px 10px rgb(255 255 255 / 0.12);
  }
  .pill.on i b {
    opacity: 1;
    transform: none;
    transition-delay: 90ms, 0ms;
  }
  .pill:not(:disabled):not(.on):hover i {
    background: rgb(255 255 255 / 0.7);
  }
  .pill:disabled {
    cursor: default;
  }
  .pill:focus-visible {
    outline-offset: 0;
  }
  /* "01 / 07 · Welcome": where you are as a count in mono, then the step's name. */
  .readout {
    display: inline-flex;
    align-items: baseline;
    gap: 7px;
    min-width: 150px;
    white-space: nowrap;
  }
  .readout b {
    color: var(--text);
    font: 600 var(--t-xs) / 1 var(--face-ui);
  }
  .readout i {
    font: 500 11px / 1 var(--face-mono);
    font-style: normal;
    color: var(--text-3);
  }
  .readout .sep {
    color: var(--text-4);
    font: 500 var(--t-xs) / 1 var(--face-ui);
  }
  .right {
    display: flex;
    align-items: center;
    justify-content: flex-end;
  }
  .skip {
    margin-right: 4px;
  }
  .divider {
    width: 1px;
    height: 16px;
    margin: 0 4px 0 8px;
    background: var(--border);
  }
  .wctl {
    display: flex;
    align-self: stretch;
  }
  .wctl button {
    appearance: none;
    border: 0;
    background: transparent;
    color: var(--text-2);
    width: 46px;
    display: grid;
    place-items: center;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .wctl button :global(svg) {
    width: 10px;
    height: 10px;
  }
  .wctl button:hover {
    background: rgb(255 255 255 / 0.07);
    color: var(--text);
  }
  .wctl .close:hover {
    background: #c42b1c;
    color: #fff;
  }
  .wctl button:focus-visible {
    outline-offset: -2px;
    border-radius: 0;
  }

  /* ---------- body ---------- */
  .tour-body {
    position: relative;
    overflow-y: auto;
    overflow-x: hidden;
    /* Tight enough at 1120×740 that the shortcut steps fit without scrolling. */
    padding: clamp(16px, 3.4vh, 44px) clamp(24px, 5vw, 64px) clamp(20px, 3vh, 40px);
  }
  /* The steps after the welcome sit a little above the middle of a tall window instead of leaving
     its lower third empty; two flexible spacers share the spare height (more of it below), and
     both fall to nothing when a step needs the full height and scrolls. */
  .tour-body.centred {
    display: flex;
    flex-direction: column;
  }
  .tour-body.centred::before,
  .tour-body.centred::after {
    content: "";
    flex: 1 1 0;
  }
  .tour-body.centred::after {
    flex-grow: 1.6;
  }
  .tour-body.centred .stage {
    flex: none;
    width: 100%;
  }
  .backdrop {
    position: absolute;
    left: 0;
    right: 0;
    top: 0;
    height: 100%;
    min-height: 520px;
    pointer-events: none;
    opacity: 0.32;
    -webkit-mask-image: radial-gradient(ellipse 80% 70% at 85% 0%, #000 0%, transparent 70%);
    mask-image: radial-gradient(ellipse 80% 70% at 85% 0%, #000 0%, transparent 70%);
  }
  /* the welcome's horizon, softened so it never competes with the cards */
  .backdrop.welcome {
    top: auto;
    bottom: 0;
    height: 58%;
    min-height: 0;
    opacity: 0.72;
    -webkit-mask-image: linear-gradient(to bottom, transparent, #000 35%);
    mask-image: linear-gradient(to bottom, transparent, #000 35%);
  }
  .stage {
    position: relative;
    max-width: 1060px;
    margin: 0 auto;
    animation: step-in 420ms var(--ease-out) backwards;
  }
  .stage.back {
    animation-name: step-back;
  }
  @keyframes step-in {
    from {
      opacity: 0;
      transform: translateX(22px);
    }
  }
  @keyframes step-back {
    from {
      opacity: 0;
      transform: translateX(-22px);
    }
  }
  /* blocks inside a step rise in reading order */
  .stage > :global(*) {
    animation: rise 460ms var(--ease-out) backwards;
  }
  .stage > :global(*:nth-child(2)) {
    animation-delay: 70ms;
  }
  .stage > :global(*:nth-child(3)) {
    animation-delay: 140ms;
  }
  .stage > :global(*:nth-child(n + 4)) {
    animation-delay: 200ms;
  }
  .head {
    max-width: 720px;
    margin-bottom: clamp(16px, 2.6vh, 24px);
  }
  .h-tour {
    font: 700 clamp(26px, 3.4vw, 34px) / 1.08 var(--face-ui);
    letter-spacing: -0.035em;
    margin: 0;
    text-wrap: balance;
  }
  /* The headline's second clause steps back a shade; the gradient flourish is the welcome's alone. */
  .soft {
    color: var(--text-2);
  }
  .head .lede {
    margin-top: 10px;
  }
  .lede b {
    color: var(--text);
    font-weight: 600;
  }
  .lede :global(.keys) {
    vertical-align: -4px;
  }

  /* welcome */
  .welcome {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    padding-top: clamp(0px, 3vh, 28px);
  }
  .hero-mark {
    margin-bottom: 22px;
    display: block;
  }
  /* a plain quiet label, no brackets */
  .hello {
    margin: 0 0 12px;
    color: var(--text-3);
    font: 500 var(--t-xs) / 1.2 var(--face-ui);
    letter-spacing: 0.01em;
  }
  .hero-mark.hidden {
    visibility: hidden;
  }
  .hero {
    font: 700 clamp(32px, 4.6vw, var(--t-hero)) / 1.04 var(--face-ui);
    letter-spacing: -0.04em;
    margin: 0;
  }
  .lede.center {
    margin: 18px auto 0;
    max-width: 58ch;
    font-size: var(--t-md);
    line-height: 1.55;
  }
  .pillars {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
    width: 100%;
    max-width: 880px;
    margin-top: clamp(24px, 5vh, 44px);
    text-align: left;
  }
  /* Folios, opaque so the halftone behind never shows through the text. */
  .pillar {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 18px 18px 16px;
    border-radius: var(--r-lg);
    background: var(--bg-folio);
    border: 1px solid var(--border);
    border-top-color: var(--border-lit);
    transition: border-color var(--dur-std) var(--ease-std);
  }
  .pillar:hover {
    border-color: var(--border-strong);
  }
  .pillar :global(.aw),
  .pillar .p-ico {
    margin-bottom: 4px;
  }
  .pillar b {
    font: 600 var(--t-md) / 1.25 var(--face-ui);
    letter-spacing: -0.01em;
  }
  .pillar > span:not(.lit-well):not(.tag) {
    color: var(--text-3);
    font-size: var(--t-sm);
    line-height: 1.45;
    text-wrap: pretty;
  }
  .pillar :global(.keys),
  .pillar .tag {
    margin-top: auto;
    align-self: flex-start;
  }
  .pillar :global(.keys) {
    padding-top: 6px;
  }
  /* The two shortcuts' wells in their own colour, the third in the neutral material; hovering a
     pillar lights its well. */
  .p-ico {
    width: 40px;
    height: 40px;
    border-radius: 12px;
  }
  .pillar:hover :global(.aw::before),
  .pillar:hover :global(.aw::after) {
    opacity: 1;
  }

  /* shortcut steps: the keyboard and the card row share one width, so both end on the same edges */
  .stage.keys-step {
    max-width: 960px;
  }
  /* The keys a little shorter than the board's own lg size on short windows, so the keyboard
     and the card row fit 740px without scrolling (VisualKeyboard reads --h and --fh). */
  .kb-wrap :global(.kb.lg) {
    --h: clamp(24px, 4vh, 40px);
    --fh: clamp(18px, 3vh, 30px);
  }
  .binds {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
    margin-top: 14px;
  }
  /* A setting card in the binding cards' row, built as BindCard is (Shortcuts' double-tap card is
     the precedent): a folio, a 36px well, the name and blurb, and a full-bleed foot bar. */
  .opt {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
    padding: 14px 16px 0;
    border-radius: var(--r-lg);
    background: var(--bg-folio);
    border: 1px solid var(--border);
    transition: border-color var(--dur-std) var(--ease-std);
  }
  .opt:hover {
    border-color: var(--border-control);
  }
  .opt-top {
    display: flex;
    gap: 12px;
    align-items: flex-start;
  }
  /* A setting, not a shortcut: the neutral material, at the binding cards' well size. */
  .opt-well {
    width: 36px;
    height: 36px;
    border-radius: 11px;
  }
  .opt-well svg {
    width: 18px;
    height: 18px;
  }
  .opt-what {
    flex: 1;
    min-width: 0;
    padding-top: 1px;
  }
  .opt-name {
    font: 600 var(--t-md) / 1.3 var(--face-ui);
    letter-spacing: -0.01em;
    color: var(--text);
  }
  .opt-blurb {
    margin-top: 2px;
    color: var(--text-3);
    font: 450 12.5px / 1.45 var(--face-ui);
    text-wrap: pretty;
  }
  .opt-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin: auto -16px 0;
    padding: 9px 16px;
    min-height: 47px;
    border-top: 1px solid var(--border-subtle);
  }
  .opt-state {
    font: 550 var(--t-xs) / 1 var(--face-ui);
    color: var(--text-3);
  }
  .opt.on .opt-state {
    color: var(--text);
  }

  /* ---------- cleanup: the composer and the pipeline ---------- */
  .split {
    display: grid;
    grid-template-columns: minmax(0, 1.3fr) minmax(0, 1fr);
    gap: 14px;
    align-items: start;
  }
  /* Home's composer surface: one radius-16 vessel; its rim takes the main colour while it listens. */
  .composer {
    position: relative;
    border-radius: var(--r-xl);
    background: #111114;
    border: 1px solid var(--border);
    border-top-color: var(--border-lit);
    box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.04);
    overflow: hidden;
    transition:
      border-color var(--dur-panel) var(--ease-std),
      box-shadow var(--dur-panel) var(--ease-std);
  }
  .demo.listening,
  .demo.writing {
    border-color: rgb(var(--live-rgb) / 0.5);
    box-shadow:
      inset 0 1px 0 rgb(var(--live-2-rgb) / 0.12),
      0 0 0 3px rgb(var(--live-rgb) / 0.08);
  }
  .demo.done {
    border-color: rgb(255 255 255 / 0.2);
  }
  /* the demo keeps the pipeline's height, its instrument bar on the bottom edge */
  .demo {
    display: flex;
    flex-direction: column;
    align-self: stretch;
  }
  .demo .page-well {
    flex: 1;
  }
  .demo-head {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 12px 0 14px;
  }
  .replay {
    margin-left: auto;
  }
  .page-well {
    min-height: 152px;
    padding: 14px 18px 16px;
  }
  .page-well :global(.ms) {
    font-size: 16px;
    line-height: 1.65;
  }
  .raw {
    margin: 0;
    color: var(--text-2);
  }
  .caret {
    display: inline-block;
    width: 2px;
    height: 1.1em;
    margin-left: 2px;
    vertical-align: -3px;
    background: var(--live-2);
    animation: blink 900ms steps(1) infinite;
  }
  @keyframes blink {
    50% {
      opacity: 0.3;
    }
  }
  .demo:not(.listening) .caret {
    display: none;
  }
  /* The instrument bar: state on the left, the voice in the middle, the keys on the right. */
  .instrument {
    display: grid;
    grid-template-columns: minmax(96px, auto) minmax(80px, 1fr) auto;
    align-items: center;
    gap: 16px;
    min-height: 44px;
    padding: 6px 12px 6px 14px;
    border-top: 1px solid var(--border-subtle);
    background: rgb(0 0 0 / 0.22);
  }
  .status {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-2);
    font: 500 12.5px / 1.3 var(--face-ui);
    white-space: nowrap;
  }
  .demo:not(.idle) .status {
    color: var(--text);
  }
  .sig {
    display: grid;
    place-items: center;
    width: 15px;
    flex: none;
  }
  /* 48 reeds of 2px, bare on the bar: grey at rest, the main colour while it listens. */
  .ribbon {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 24px;
    min-width: 0;
    overflow: hidden;
  }
  .ribbon i {
    width: 2px;
    height: 24px;
    flex: none;
    border-radius: 1px;
    background: rgb(255 255 255 / 0.2);
    transform: scaleY(var(--h));
    transition:
      transform 320ms var(--ease-out),
      background var(--dur-panel) var(--ease-std);
  }
  .listening .ribbon i {
    background: linear-gradient(to bottom, var(--live), #f4f4f6 50%, var(--live));
    animation: talk 560ms var(--ease-in-out) infinite alternate;
    animation-delay: calc(var(--i) * -47ms);
  }
  @keyframes talk {
    from {
      transform: scaleY(calc(var(--h) * 1.5));
    }
    to {
      transform: scaleY(calc(var(--h) * 0.4));
    }
  }
  .done .ribbon i {
    background: rgb(255 255 255 / 0.5);
  }
  /* writing: the voice lies flat and a razor light passes along it */
  .writing .ribbon i {
    transform: scaleY(0.08);
    background: rgb(255 255 255 / 0.4);
  }
  .writing .ribbon::after {
    content: "";
    position: absolute;
    top: 50%;
    left: 0;
    width: 64px;
    height: 2px;
    margin-top: -1px;
    border-radius: 1px;
    background: linear-gradient(90deg, transparent, var(--live-2) 25%, #fff 50%, var(--live-2) 75%, transparent);
    animation: sweep 1100ms var(--ease-in-out) infinite;
  }
  @keyframes sweep {
    from {
      left: -64px;
    }
    to {
      left: 100%;
    }
  }
  /* The pipeline: five stations on a rail; the rail fills down to where the demo is. */
  .pipe {
    position: relative;
    list-style: none;
    margin: 0;
    padding: 18px 18px 18px 16px;
    border-radius: var(--r-lg);
    background: var(--bg-folio);
    border: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  .pipe::before,
  .pipe::after {
    content: "";
    position: absolute;
    left: 30px;
    top: 34px;
    bottom: 48px;
    width: 1px;
    background: var(--border);
  }
  .pipe::after {
    background: var(--primary-bg);
    transform-origin: top;
    transform: scaleY(var(--fill));
    transition: transform 700ms var(--ease-out);
  }
  .pipe li {
    position: relative;
    z-index: 1;
    display: flex;
    gap: 14px;
    align-items: flex-start;
    color: var(--text-3);
    transition: color 300ms var(--ease-std);
  }
  .node {
    width: 30px;
    height: 30px;
    flex: none;
    display: grid;
    place-items: center;
    border-radius: 9px;
    background: var(--bg-canvas);
    border: 1px solid var(--border);
    color: var(--text-3);
    transition:
      background 300ms var(--ease-std),
      color 300ms var(--ease-std),
      border-color 300ms var(--ease-std),
      box-shadow 300ms var(--ease-std),
      transform 300ms var(--ease-snap);
  }
  .pipe li b {
    display: block;
    color: var(--text-2);
    font-weight: 600;
    transition: color 300ms var(--ease-std);
  }
  .pipe li span:not(.node):not(.arrived) {
    display: block;
    margin-top: 2px;
    font-size: var(--t-xs);
    line-height: 1.45;
  }
  .pipe li.lit .node {
    background: var(--primary-bg);
    border-color: transparent;
    color: var(--text-inv);
  }
  .pipe li.lit b {
    color: var(--text);
  }
  .pipe li.lit {
    color: var(--text-2);
  }
  .pipe li.now .node {
    transform: scale(1.06);
  }
  /* the station that's talking is live: the main colour, and a tight ring, no glow */
  .pipe li.live .node {
    background: var(--live);
    color: #fff;
    box-shadow: 0 0 0 3px rgb(var(--live-rgb) / 0.18);
  }
  .arrived {
    margin-left: auto;
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    color: var(--ok);
    animation: rise 380ms var(--ease-snap) backwards;
  }

  /* ---------- abilities: the list, and the real answer card on a stand-in desktop ---------- */
  .abilities {
    display: grid;
    grid-template-columns: 280px minmax(0, 1fr);
    gap: 14px;
    align-items: stretch;
  }
  .ab-tabs {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px;
    border-radius: var(--r-lg);
    background: var(--bg-folio);
    border: 1px solid var(--border);
  }
  /* flat rows, like the rail: light alone says hover and here */
  .ab-tabs button {
    appearance: none;
    border: 0;
    background: transparent;
    display: flex;
    gap: 11px;
    align-items: center;
    text-align: left;
    padding: 9px 10px;
    border-radius: var(--r-md);
    color: var(--text-2);
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .ab-tabs button:hover {
    background: var(--rail-row-hover);
    color: var(--text);
  }
  .ab-tabs button.on {
    background: var(--rail-row-selected);
    color: var(--text);
  }
  .ab-tabs button:focus-visible {
    outline-offset: -2px;
  }
  .ab-ico {
    width: 18px;
    flex: none;
    display: grid;
    place-items: center;
    color: var(--text-3);
    transition: color var(--dur-fast) var(--ease-std);
  }
  .on .ab-ico,
  .ab-tabs button:hover .ab-ico {
    color: var(--text);
  }
  .ab-txt b {
    display: block;
    font-weight: 600;
  }
  .on .ab-txt b {
    font-weight: 650;
  }
  .ab-txt small {
    display: block;
    color: var(--text-3);
    font-size: var(--t-xs);
    line-height: 1.35;
    margin-top: 2px;
  }
  /* A dark desktop: two faint windows, a taskbar, the resting pill, and the card above it. */
  /* tall enough for the follow-up's two turns, so switching abilities never moves the page */
  .desk {
    position: relative;
    min-height: 372px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    padding: 22px 20px 36px;
    border-radius: var(--r-lg);
    background: #070709;
    border: 1px solid var(--border);
    overflow: hidden;
  }
  .win {
    position: absolute;
    border-radius: 8px;
    border: 1px solid rgb(255 255 255 / 0.05);
    background: rgb(255 255 255 / 0.012);
  }
  .win i {
    display: block;
    height: 14px;
    border-bottom: 1px solid rgb(255 255 255 / 0.04);
  }
  .w1 {
    left: 6%;
    top: 7%;
    width: 46%;
    height: 54%;
  }
  .w2 {
    right: 5%;
    top: 16%;
    width: 38%;
    height: 44%;
  }
  .taskbar {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 22px;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    background: #0b0b0d;
    border-top: 1px solid var(--border-subtle);
  }
  .taskbar i {
    width: 10px;
    height: 10px;
    border-radius: 2px;
    background: rgb(255 255 255 / 0.1);
  }
  .taskbar i.here {
    background: rgb(255 255 255 / 0.22);
  }
  /* the overlay's resting pill: a 44×8 strip of five ticks */
  .rest-pill {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    width: 44px;
    height: 8px;
    flex: none;
    border-radius: 999px;
    background: #09090b;
    border: 1px solid rgb(255 255 255 / 0.14);
  }
  .rest-pill i {
    width: 1px;
    height: 3px;
    background: rgb(255 255 255 / 0.32);
  }

  /* ---------- the answer card: the overlay's own, at its own size ---------- */
  .a-card {
    position: relative;
    width: min(400px, 100%);
    border-radius: 14px;
    background: #0e0e11;
    box-shadow:
      0 0 0 1px rgb(255 255 255 / 0.11),
      inset 0 1px 0 rgb(255 255 255 / 0.07),
      var(--shadow-dialog);
    overflow: hidden;
    text-align: left;
    transition: box-shadow 220ms var(--ease-std);
    animation: rise 320ms var(--ease-out) backwards;
  }
  .a-card.live {
    box-shadow:
      0 0 0 1px rgb(var(--live-rgb) / 0.45),
      inset 0 1px 0 rgb(var(--live-2-rgb) / 0.12),
      var(--shadow-dialog);
  }
  .a-head {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding: 0 8px 0 14px;
    color: var(--text-2);
    font: 600 11.5px / 1 var(--face-ui);
    letter-spacing: 0.01em;
  }
  .a-title {
    margin-right: auto;
  }
  .voice {
    display: flex;
    align-items: center;
    gap: 2px;
    height: 16px;
  }
  .voice i {
    display: block;
    width: 2.5px;
    height: 16px;
    border-radius: 2px;
    background: var(--text-3);
    transform: scaleY(0.32);
    transition:
      transform 240ms var(--ease-out),
      background-color 240ms;
  }
  .voice i:nth-child(2) {
    transform: scaleY(0.62);
  }
  .voice i:nth-child(3) {
    transform: scaleY(0.44);
  }
  .voice i:nth-child(4) {
    transform: scaleY(0.75);
  }
  .voice i:nth-child(5) {
    transform: scaleY(0.38);
  }
  .voice.lit i {
    background: var(--live-2);
  }
  .voice.on i {
    animation: voice-talk 820ms var(--ease-in-out) infinite alternate;
  }
  .voice.on i:nth-child(2) {
    animation-delay: -560ms;
  }
  .voice.on i:nth-child(3) {
    animation-delay: -240ms;
  }
  .voice.on i:nth-child(4) {
    animation-delay: -680ms;
  }
  .voice.on i:nth-child(5) {
    animation-delay: -120ms;
  }
  @keyframes voice-talk {
    0% {
      transform: scaleY(0.25);
    }
    40% {
      transform: scaleY(0.9);
    }
    70% {
      transform: scaleY(0.45);
    }
    100% {
      transform: scaleY(0.75);
    }
  }
  .thread {
    padding: 2px 14px 14px;
  }
  .turn + .turn {
    margin-top: 12px;
    padding-top: 12px;
    border-top: 1px solid var(--border-subtle);
  }
  .turn.past {
    opacity: 0.62;
  }
  .q {
    margin: 2px 0 6px;
    color: var(--text-3);
    font: 500 12.5px / 1.45 var(--face-ui);
  }
  .a {
    margin: 0;
    font: 400 14.5px / 1.55 var(--face-book);
    font-optical-sizing: auto;
    color: var(--text);
    text-wrap: pretty;
  }
  .tools {
    list-style: none;
    margin: 0 0 8px;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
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
  .tools li :global(svg) {
    width: 12px;
    height: 12px;
  }
  .tools li.ok :global(svg) {
    color: var(--ok);
  }
  .tools li.ask {
    color: var(--warn);
    box-shadow: inset 0 0 0 1px rgb(var(--warn-rgb) / 0.4);
  }
  .a-foot {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 10px 8px 14px;
    border-top: 1px solid var(--border-subtle);
    background: rgb(255 255 255 / 0.015);
  }
  .confirm-q {
    margin-right: auto;
    color: var(--text-2);
    font: 500 12.5px / 1 var(--face-ui);
  }
  /* The card's buttons, drawn (not live): 26px, machined like the app's. */
  .b {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 9px;
    border-radius: 7px;
    border: 1px solid var(--border-control);
    background: rgb(255 255 255 / 0.04);
    box-shadow: var(--bevel-top);
    color: var(--text);
    font: 500 12px / 1 var(--face-ui);
    white-space: nowrap;
  }
  .b :global(svg) {
    width: 13px;
    height: 13px;
  }
  .b.go {
    color: var(--text-inv);
    font-weight: 600;
    background: var(--primary-bg);
    border-color: transparent;
    box-shadow: none;
  }
  .b.slim {
    height: 24px;
    padding: 0 8px;
  }
  .b.quiet {
    width: 26px;
    padding: 0;
    justify-content: center;
    border-color: transparent;
    background: transparent;
    box-shadow: none;
    color: var(--text-3);
  }
  .hint {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-left: auto;
    color: var(--text-3);
    font: 500 11.5px / 1 var(--face-ui);
    white-space: nowrap;
  }
  .kbds {
    display: inline-flex;
    gap: 3px;
  }
  .hint kbd {
    display: inline-flex;
    align-items: center;
    height: 18px;
    padding: 0 5px;
    border-radius: 5px;
    background: linear-gradient(to bottom, #25252a, #1a1a1e);
    border: 1px solid rgb(255 255 255 / 0.12);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.08),
      inset 0 -1.5px 0 rgb(0 0 0 / 0.55);
    color: var(--text-2);
    font: 600 10.5px / 1 var(--face-ui);
  }
  /* the Windows key drawn as its four panes, as Keys.svelte draws it */
  .hint .win-glyph {
    width: 9px;
    height: 9px;
  }

  /* ---------- point & edit ---------- */
  .duo {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 14px;
  }
  .trick {
    padding: 14px 16px 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    border-radius: var(--r-lg);
    background: var(--bg-folio);
    border: 1px solid var(--border);
    border-top-color: var(--border-lit);
  }
  .t-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }
  .t-head b {
    font: 600 var(--t-md) / 1.25 var(--face-ui);
    letter-spacing: -0.01em;
  }
  .how {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--text-3);
    font-size: var(--t-xs);
  }
  /* the screens: a recessed well with a crisp hairline, nothing soft */
  .screen {
    position: relative;
    height: 200px;
    border-radius: 10px;
    background: #070709;
    border: 1px solid var(--border-subtle);
    overflow: hidden;
  }
  /* The chart takes the screen above a 50px strip; the answer bubble sits in that strip. */
  .chart {
    position: absolute;
    top: 10px;
    left: 12px;
    width: calc(100% - 24px);
    height: calc(100% - 60px);
    overflow: visible;
  }
  .chart .grid line {
    stroke: rgb(255 255 255 / 0.05);
  }
  .chart .base {
    stroke: rgb(255 255 255 / 0.12);
  }
  .chart .area {
    fill: url(#tour-area);
  }
  .chart .trend {
    fill: none;
    stroke: rgb(255 255 255 / 0.6);
    stroke-width: 1.6;
    stroke-linejoin: round;
    stroke-linecap: round;
  }
  .chart .apex {
    fill: #fff;
  }
  /* The ink: the loop draws itself along its path, the wash arrives as it closes, then the badge
     pops; stroke widths are the overlay's (9 / 4.2 / 1.8 px) in this box's units. */
  .ink path {
    fill: none;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .ink .wash {
    fill: rgb(var(--live-rgb) / 0.075);
    stroke: none;
    animation: fade 420ms var(--ease-out) 900ms backwards;
  }
  .ink .glow {
    stroke: rgb(var(--live-rgb) / 0.3);
    stroke-width: 8.5;
  }
  .ink .case {
    stroke: var(--live-deep);
    stroke-opacity: 0.88;
    stroke-width: 4;
  }
  .ink .core {
    stroke: var(--live-pale);
    stroke-width: 1.7;
  }
  .ink .glow,
  .ink .case,
  .ink .core {
    stroke-dasharray: 100 110;
    animation: lasso 700ms var(--ease-out) 500ms backwards;
  }
  @keyframes lasso {
    from {
      stroke-dashoffset: 100;
      opacity: 0;
    }
    6% {
      opacity: 1;
    }
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  .badge {
    transform-box: fill-box;
    transform-origin: center;
    animation: badge 420ms var(--ease-snap) 900ms backwards;
  }
  @keyframes badge {
    from {
      opacity: 0;
      transform: scale(0.2);
    }
  }
  .badge .ring {
    fill: rgb(255 255 255 / 0.92);
  }
  .badge .dot {
    fill: var(--live);
  }
  .badge text {
    fill: #fff;
    font: 600 11px var(--face-ui);
    text-anchor: middle;
    dominant-baseline: central;
  }
  /* the answer, as the overlay would show it: a small card, obsidian, its ring and lip */
  .bubble {
    position: absolute;
    right: 12px;
    bottom: 12px;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 7px 11px;
    border-radius: 10px;
    background: #0e0e11;
    box-shadow:
      0 0 0 1px rgb(255 255 255 / 0.11),
      inset 0 1px 0 rgb(255 255 255 / 0.07),
      var(--shadow-menu);
    font: 400 13.5px / 1.3 var(--face-book);
    animation: rise 380ms var(--ease-snap) 1700ms backwards;
  }
  .t-say {
    margin: 0;
    color: var(--text-3);
    font-size: var(--t-xs);
  }
  .editor .doc {
    position: absolute;
    inset: 22px 22px 54px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .line {
    display: block;
    flex: none;
    height: 7px;
    border-radius: 4px;
    background: rgb(255 255 255 / 0.07);
  }
  .line.short {
    width: 45%;
  }
  .line.mid {
    width: 70%;
  }
  .doc .was,
  .doc .now {
    font: 400 14.5px/1.45 var(--face-book);
  }
  /* The original line: its resting state is struck and dimmed; until the rewrite lands, the
     entrance holds it selected (its first frame, filled backwards through the delay). */
  .doc .was {
    align-self: flex-start;
    border-radius: 3px;
    color: var(--text-3);
    text-decoration: line-through;
    text-decoration-color: rgb(var(--danger-rgb) / 0.7);
    text-decoration-thickness: 1px;
    animation: unselect 380ms var(--ease-out) 1700ms backwards;
  }
  @keyframes unselect {
    from {
      color: var(--text);
      background-color: rgb(var(--text-rgb) / 0.26);
      box-shadow: 0 0 0 2px rgb(var(--text-rgb) / 0.26);
      text-decoration-color: transparent;
    }
  }
  .doc .now {
    margin-top: -4px;
    color: var(--live-pale);
    animation: swap-in 500ms var(--ease-out) 2000ms backwards;
  }
  @keyframes swap-in {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
  }
  .chip-say {
    position: absolute;
    left: 22px;
    bottom: 14px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 10px;
    border-radius: var(--r-md);
    background: #0e0e11;
    box-shadow:
      0 0 0 1px rgb(255 255 255 / 0.13),
      inset 0 1px 0 rgb(255 255 255 / 0.07);
    color: var(--text);
    font-size: var(--t-xs);
    animation: rise 380ms var(--ease-snap) 700ms backwards;
  }
  .chip-say :global(.icon) {
    color: var(--live-2);
  }
  .center-row {
    display: flex;
    justify-content: center;
    margin-top: 12px;
  }

  /* ---------- connect ---------- */
  .connect {
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    align-items: stretch;
  }
  .conn .row {
    padding: 16px;
  }
  .keyform {
    display: flex;
    gap: 8px;
  }
  .have {
    display: flex;
    gap: 8px;
    align-items: center;
    color: var(--text);
    font-weight: 500;
  }
  .have :global(.icon) {
    color: var(--ok);
  }
  .err {
    color: var(--danger);
    margin: 0;
    font-size: var(--t-sm);
  }
  .try {
    display: flex;
    flex-direction: column;
  }
  .try:focus-within {
    border-color: var(--border-strong);
  }
  .try.heard {
    border-color: rgb(255 255 255 / 0.28);
  }
  .try-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 14px 16px 6px 18px;
  }
  .try-head b {
    font: 550 var(--t-xs) / 1.2 var(--face-ui);
    color: var(--text-3);
  }
  /* The page you write on: Literata, ruled only while it has focus. */
  .ruled {
    flex: 1;
    display: block;
    width: 100%;
    min-height: calc(28px * 5 + 1px);
    margin: 0 0 14px;
    padding: 0 18px;
    resize: none;
    border: 0;
    background: transparent;
    color: var(--text);
    font: 400 16.5px / 28px var(--face-book);
    font-optical-sizing: auto;
  }
  .ruled::placeholder {
    color: rgb(var(--text-rgb) / 0.38);
    font-style: italic;
  }
  .ruled:focus,
  .ruled:focus-visible {
    outline: none;
    background-image: linear-gradient(to bottom, transparent 27px, var(--border) 27px, var(--border) 28px);
    background-size: 100% 28px;
    background-origin: content-box;
    background-clip: content-box;
    background-attachment: local;
  }
  .try-foot {
    display: flex;
    gap: 8px;
    align-items: center;
    margin: 0;
    padding: 11px 16px 12px 18px;
    border-top: 1px solid var(--border-subtle);
    background: rgb(0 0 0 / 0.22);
    font: 500 12.5px / 1.4 var(--face-ui);
    animation: rise 380ms var(--ease-snap) backwards;
  }
  .try-foot.ok {
    color: var(--text);
  }
  .try-foot.ok :global(.icon) {
    color: var(--ok);
  }
  .try-foot.note {
    color: var(--warn);
  }

  /* ---------- foot ---------- */
  .foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 16px 0 14px;
    background: var(--bg-rail);
    border-top: 1px solid var(--border-subtle);
  }
  .back :global(.icon) {
    transform: rotate(180deg);
  }
  .foot-right {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .foot .hint {
    gap: 7px;
    font: 450 var(--t-xs) / 1 var(--face-ui);
  }
  .go {
    padding: 0 14px 0 16px;
  }
  .go :global(.icon) {
    transition: transform 200ms var(--ease-tactile);
  }
  .go:hover :global(.icon) {
    transform: translateX(3px);
  }

  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(10px);
    }
  }

  /* reduced motion: the live demos breathe instead of moving */
  :global(:root.calm) .writing .ribbon::after {
    display: none;
  }
  :global(:root.calm) .listening .ribbon i,
  :global(:root.calm) .voice.on i {
    animation: breathe 1800ms ease-in-out infinite !important;
  }
  @keyframes breathe {
    50% {
      opacity: 0.45;
    }
  }

  /* narrow windows */
  /* the pillars stay three across down to small windows, a little tighter */
  @media (max-width: 960px) {
    .pillar {
      padding: 16px 14px 14px;
    }
  }
  @media (max-width: 720px) {
    .pillars {
      grid-template-columns: 1fr;
    }
  }
  /* Short windows (down to 600px tall): the welcome's vertical rhythm tightens so the three
     pillars end above the foot bar instead of under it. */
  @media (max-height: 680px) {
    .welcome {
      padding-top: 0;
    }
    .hero-mark {
      margin-bottom: clamp(12px, 2.4vh, 22px);
    }
    .hello {
      margin-bottom: 8px;
    }
    .lede.center {
      margin-top: clamp(10px, 2vh, 18px);
    }
    .pillars {
      margin-top: clamp(16px, 3vh, 44px);
    }
    .pillar {
      gap: 6px;
      padding: 14px 14px 12px;
    }
  }
  @media (max-width: 960px) {
    .binds {
      grid-template-columns: 1fr;
    }
    .split,
    .duo,
    .connect,
    .abilities {
      grid-template-columns: 1fr;
    }
    .foot .hint {
      display: none;
    }
    .readout {
      min-width: 0;
    }
    .readout b,
    .readout .sep {
      display: none;
    }
  }
  @media (forced-colors: active) {
    .pill i {
      background: GrayText;
    }
    .pill.done i {
      background: CanvasText;
    }
    .pill.on i {
      background: Highlight;
      box-shadow: none;
    }
    .pill.on i b {
      color: HighlightText;
    }
    .composer,
    .pipe,
    .pillar,
    .opt,
    .trick,
    .ab-tabs,
    .desk,
    .a-card {
      border: 1px solid CanvasText;
    }
  }
</style>
