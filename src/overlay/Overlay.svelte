<script lang="ts">
  import { onMount, tick } from "svelte";
  import { emitTo } from "@tauri-apps/api/event";
  import { api, on, type AssistantEvent, type Entry, type LiveTextEvent, type MemoryChange, type OperateAct, type OperateState, type OverlayState, type Rect, type Settings, type Source } from "../lib/api";
  import { relTime } from "../lib/store.svelte";
  import { icons } from "../lib/icons";
  import { wordDiff } from "../lib/diff";
  import { VoiceEnvelope, restingBars } from "../lib/level";
  import { applyMotion, isCalm } from "../lib/motion";
  import { applyAccent } from "../lib/accent";
  import { saveAnswer } from "../lib/answer-note";
  import Mark from "../components/Mark.svelte";
  import Loader from "../components/Loader.svelte";
  import ActionGlyph from "../components/ActionGlyph.svelte";
  import VoiceOrb from "../components/VoiceOrb.svelte";
  import AnswersPanel from "./AnswersPanel.svelte";

  // 32 precision reeds of 2px with 2px gaps: 126px of voice, whole pixels so every reed is crisp.
  const BARS = 32;
  let phase = $state<OverlayState["phase"]>("idle");
  let st = $state<OverlayState | null>(null);
  // Raw: each level reading swaps between two preallocated fixed-length buffers so 21 Hz speech
  // updates trigger Svelte reactivity with zero per-tick array allocations.
  const levelBufs: [number[], number[]] = [restingBars(BARS), restingBars(BARS)];
  let levelBufIdx = 0;
  let levels = $state.raw<number[]>(levelBufs[0]);
  let top = $state(false);
  let pillStyle = $state<Settings["pillStyle"]>("dock");
  let answersPosition = $state<Settings["answersPosition"]>("leftEdge");
  let assistantPosition = $state<Settings["assistantPosition"]>("withPill");
  let voiceVisual = $state<Settings["voiceVisual"]>("aurora");
  let notchSurface = $state<Settings["notchSurface"]>("atmospheric");
  let waveTick = $state(0);
  let livePreview = $state(true);
  let liveText = $state<LiveTextEvent | null>(null);
  let liveScroll: HTMLElement | undefined = $state();
  let answersPinned = $state(false);
  let promptExpanded = $state(false);
  let edgeDock = $state<"none" | "left" | "right">("none");
  let edgeRestoring = $state(false);
  let edgeRestoreTimer: number | undefined;
  let expandedTurns = $state<number[]>([]);
  let copied = $state(false);
  let copiedTimer: number | undefined;
  let hideTimer: number | undefined;
  // Tuned hotter than the Home composer: normal speech fills half to all of the 24 px track.
  const env = new VoiceEnvelope({ ceiling: 0.09, curve: 0.58, attack: 0.78, release: 0.68, gate: 0.004 });
  // Bars feather towards the mic well and the label, so the row reads as one voice shape.
  const taper = Array.from({ length: BARS }, (_, i) => 0.76 + 0.24 * Math.sin((Math.PI * i) / (BARS - 1)));
  /** 18 symmetrical indices for the Liquid Bars visual (mapped across the latest readings). */
  const LIQUID_BARS = 18;
  const liquidTaper = Array.from({ length: LIQUID_BARS }, (_, i) => {
    const u = i / (LIQUID_BARS - 1);
    return 0.34 + 0.66 * Math.sin(Math.PI * u);
  });
  const currentLevel = $derived(levels[levels.length - 1] ?? 0);
  /* Velvet Silk Ribbon: 23 points across a 128 × 28 track. Every shape it draws keeps the same
     commands at any level, flat (writing) included, so the paths' CSS `d` transition can carry
     the silk from one reading to the next and settle it onto the horizon when writing starts. */
  const SILK_W = 128;
  const SILK_MID = 14;
  const SILK_STEPS = 22;
  /** Precomputed window & coordinate tables so each 47ms tick avoids ~90 Math.pow(Math.sin) calls
   *  and ~140 intermediate point-array allocations while producing byte-identical SVG paths. */
  const SILK_U = Array.from({ length: SILK_STEPS + 1 }, (_, i) => i / SILK_STEPS);
  const SILK_X = SILK_U.map((u) => u * SILK_W);
  const SILK_X_STR = SILK_X.map((x) => x.toFixed(1));
  const SILK_MX_FWD = Array.from({ length: SILK_STEPS }, (_, i) => ((SILK_X[i] + SILK_X[i + 1]) * 0.5).toFixed(1));
  const SILK_MX_REV = Array.from({ length: SILK_STEPS }, (_, i) => ((SILK_X[SILK_STEPS - i] + SILK_X[SILK_STEPS - i - 1]) * 0.5).toFixed(1));
  const SILK_WIN_ENV = SILK_U.map((u) => Math.sin(Math.PI * u) ** 1.45);
  const SILK_WIN_PATH = SILK_U.map((u) => Math.sin(Math.PI * u) ** 1.35);
  const silkEnergyBuf = new Float32Array(SILK_STEPS + 1);
  const silkTopY = new Float64Array(SILK_STEPS + 1);
  const silkBotY = new Float64Array(SILK_STEPS + 1);
  const silkPathY = new Float64Array(SILK_STEPS + 1);
  /** Quadratic curves through the points' midpoints: one M, then Qs, then an L to the last point. */
  function silkCurveY(ys: Float64Array, move: boolean, reverseX = false) {
    let s = `${move ? "M" : " L"} ${reverseX ? SILK_X_STR[SILK_STEPS] : SILK_X_STR[0]} ${ys[0].toFixed(2)}`;
    for (let i = 1; i < SILK_STEPS; i++) {
      const xi = reverseX ? SILK_X_STR[SILK_STEPS - i] : SILK_X_STR[i];
      const mx = reverseX ? SILK_MX_REV[i] : SILK_MX_FWD[i];
      const my = (ys[i] + ys[i + 1]) * 0.5;
      s += ` Q ${xi} ${ys[i].toFixed(2)} ${mx} ${my.toFixed(2)}`;
    }
    return `${s} L ${reverseX ? SILK_X_STR[0] : SILK_X_STR[SILK_STEPS]} ${ys[SILK_STEPS].toFixed(2)}`;
  }
  /** Smoothed per-sample voice energies computed once per tick and shared across all silk layers. */
  function silkEnergies(ls: number[]): Float32Array {
    const n = ls.length;
    for (let k = 0; k <= SILK_STEPS; k++) {
      const i = Math.min(n - 1, Math.floor(SILK_U[k] * n));
      const a = ls[Math.max(0, i - 1)] ?? 0;
      const b = ls[i] ?? 0;
      const c = ls[Math.min(n - 1, i + 1)] ?? 0;
      silkEnergyBuf[k] = (a + 2 * b + c) * 0.25;
    }
    return silkEnergyBuf;
  }
  /** A closed silk sheet that tapers to nothing at both ends; `under` sets how far it falls below
   *  its crest. Flat, it is a hairline lens on the horizon. */
  function auroraEnvelope(energies: Float32Array | null, tickNo: number, phaseOffset: number, freq: number, ampScale: number, under = 0.72): string {
    for (let i = 0; i <= SILK_STEPS; i++) {
      const envWin = SILK_WIN_ENV[i];
      if (!energies) {
        silkTopY[i] = SILK_MID - 0.85 * envWin;
        silkBotY[SILK_STEPS - i] = SILK_MID + 0.85 * envWin * under;
        continue;
      }
      const u = SILK_U[i];
      const energy = energies[i] > 0.09 ? energies[i] : 0.09;
      const carrier =
        0.58 +
        0.42 * Math.sin(u * Math.PI * freq + tickNo * 0.38 + phaseOffset) +
        0.24 * Math.sin(u * Math.PI * (freq * 1.65) - tickNo * 0.26 + phaseOffset * 1.35);
      const lift = (carrier > 0.4 ? carrier : 0.4) * envWin * energy * 10.6 * ampScale;
      const skew = Math.sin(u * Math.PI * (freq * 0.85) + tickNo * 0.31 + phaseOffset) * envWin * energy * 3.0;
      silkTopY[i] = SILK_MID - lift + skew;
      silkBotY[SILK_STEPS - i] = SILK_MID + lift * under + skew;
    }
    return `${silkCurveY(silkTopY, true, false)}${silkCurveY(silkBotY, false, true)} Z`;
  }
  /** A filament along the silk (the crest, or its accent echo); flat, the horizon itself. */
  function auroraPath(energies: Float32Array | null, tickNo: number, phaseOffset: number, freq: number, ampScale: number): string {
    for (let i = 0; i <= SILK_STEPS; i++) {
      if (!energies) {
        silkPathY[i] = SILK_MID;
        continue;
      }
      const u = SILK_U[i];
      const energy = energies[i] > 0.08 ? energies[i] : 0.08;
      const wave =
        Math.sin(u * Math.PI * freq + tickNo * 0.4 + phaseOffset) * 0.72 +
        Math.sin(u * Math.PI * (freq * 1.7) - tickNo * 0.29 + phaseOffset * 1.4) * 0.28;
      silkPathY[i] = SILK_MID + wave * SILK_WIN_PATH[i] * energy * 11.4 * ampScale;
    }
    return silkCurveY(silkPathY, true, false);
  }
  const SILK_FLAT_LINE = `path("${auroraPath(null, 0, 0, 3.25, 0.96)}")`;
  /** Precomputed flat horizon paths reused during writing with zero allocations. */
  const SILK_FLAT = {
    veil: `path("${auroraEnvelope(null, 0, 0.2, 2.1, 1.08, 0.82)}")`,
    fold: `path("${auroraEnvelope(null, 0, 1.85, 3.1, 0.78, 0.56)}")`,
    echo: SILK_FLAT_LINE,
    crest: SILK_FLAT_LINE,
  };
  /** The ribbon's layers for the latest reading, deep veil to crest. Read only while the Aurora
   *  visual is on screen, so nothing is built for the other visuals. */
  const silk = $derived.by(() => {
    if (phase === "processing") return SILK_FLAT;
    const energies = silkEnergies(levels);
    const crest = `path("${auroraPath(energies, waveTick, 0, 3.25, 0.96)}")`;
    return {
      veil: `path("${auroraEnvelope(energies, waveTick, 0.2, 2.1, 1.08, 0.82)}")`,
      fold: `path("${auroraEnvelope(energies, waveTick, 1.85, 3.1, 0.78, 0.56)}")`,
      echo: `path("${auroraPath(energies, waveTick, 1.45, 2.55, 0.9)}")`,
      crest,
    };
  });
  /** How many rows of dots a level lights on each side of the middle row: none under 0.2 (a quiet
   *  room: the envelope's carrier ripple stays between 0.1 and 0.17, so silence is one still line
   *  and writes nothing), then one, two or three. Whole rows only, so a dot is never cut. */
  const rows = (v: number) => (v < 0.2 ? 0 : Math.min(3, 1 + Math.floor(((v - 0.2) / 0.8) * 3)));
  const BAR_X0 = Array.from({ length: BARS }, (_, i) => `${4 * i - 1}px`);
  const BAR_X1 = Array.from({ length: BARS }, (_, i) => `${4 * i + 3}px`);
  const outlineParts = new Array<string>(BARS * 2);
  /** The voice's outline: one stepped clip over a sheet of fixed dots, a step for each column
   *  (4px wide, from the 28px track's middle row outwards). A column steps a whole row of dots at
   *  a time, so its edge always falls between dots and a steady level writes nothing; `flat`
   *  leaves only the middle row (writing). */
  function outline(ls: number[], flat: boolean) {
    const n = ls.length;
    for (let i = 0; i < n; i++) {
      const h = flat ? 2 : 2 + 4 * rows(ls[i] * taper[i]);
      const yTop = 14 - h;
      const yBot = 14 + h;
      outlineParts[i] = `${BAR_X0[i]} ${yTop}px,${BAR_X1[i]} ${yTop}px`;
      outlineParts[2 * n - 1 - i] = `${BAR_X1[i]} ${yBot}px,${BAR_X0[i]} ${yBot}px`;
    }
    return `polygon(${outlineParts.join(",")})`;
  }

  const modeLabel = (m: string) => (m === "command" ? "Edit" : m === "ask" ? "Ask" : "Dictating");

  // ---------- the conversation card ----------
  type Tool = { id: string; label: string; state: "running" | "ok" | "failed" | "ask" };
  /** A reminder or alarm that went off: Snooze and Dismiss, and the rim lit while it rings. */
  type Alert = { id: number; alarm: boolean; ringing: boolean; snooze: boolean };
  /** A button the assistant offered, e.g. Settings → Calendar when no calendar is set up. */
  type Offer = { action: string; label: string };
  type MemChip = MemoryChange & { undone?: boolean; leaving?: boolean };
  /** App control at work in another app: the step it is on (of at most `max`) and what it does. */
  type Op = { id: string; app: string; step: number; max: number; act: OperateAct; label: string; state: OperateState };
  type Turn = { turn?: number; q: string; a: string; tools: Tool[]; memories: MemChip[]; sources: Source[]; reminder: boolean; error: string; alert?: Alert; offer?: Offer; heading?: string; op?: Op };
  let turns = $state<Turn[]>([]);
  let speaking = $state(false);
  let thinking = $state(false);
  let hovered = $state(false);
  /** True while the assistant's 60-second follow-up window is still open; hovering keeps the card
   *  visible, but never extends the backend's 60s conversation thread window. */
  const FOLLOWUP_MS = 60000;
  let threadOpen = $state(true);
  let threadTick = $state(0);
  let threadArmed = false;
  let threadTimer: number | undefined;
  const memTimers = new Set<number>();
  function clearMemTimers() {
    for (const id of memTimers) clearTimeout(id);
    memTimers.clear();
  }
  function clearThreadWindow() {
    clearTimeout(threadTimer);
    threadTimer = undefined;
    threadArmed = false;
    threadTick = 0;
  }
  function startThreadWindow() {
    if (threadArmed) return;
    threadArmed = true;
    threadOpen = true;
    threadTick += 1;
    clearTimeout(threadTimer);
    threadTimer = window.setTimeout(() => {
      threadOpen = false;
      threadTimer = undefined;
    }, FOLLOWUP_MS);
  }
  const memVerb = (op: MemoryChange["op"]) => (op === "updated" ? "Updated" : op === "forgot" ? "Forgot" : "Remembered");
  async function undoMem(t: Turn, m: MemChip) {
    if (m.undone) return;
    m.undone = true;
    await api.memoryUndo(m.changeId).catch(() => {});
    const t1 = window.setTimeout(() => {
      memTimers.delete(t1);
      m.leaving = true;
      const t2 = window.setTimeout(() => {
        memTimers.delete(t2);
        const i = t.memories.indexOf(m);
        if (i >= 0) t.memories.splice(i, 1);
      }, isCalm() ? 0 : 120);
      memTimers.add(t2);
    }, 1400);
    memTimers.add(t1);
  }
  let askKeys = $state(["Ctrl", "Win", "Shift"]);
  let thread: HTMLElement | undefined = $state();
  /** The thread is scrolled past its first line: its top edge fades instead of cutting text. */
  let clipped = $state(false);
  const last = $derived(turns.at(-1));
  /** A research result: its card is headed as one, with the note glyph instead of the voice. */
  const research = $derived(!!last && (!!last.heading || !!last.offer?.action.startsWith("openNote:")));
  /** Matches only Vellum's built-in web search and deep research tool labels (never arbitrary
   *  MCP connector labels like "Notion: Update page…"). */
  const isWebSearchLabel = (label: string) =>
    /^Searching "/i.test(label) ||
    /^(Starting research|Planning searches|Running \d+ search(?:es)?|Reading \d+ pages?)\b/i.test(label);
  function lastMatching<T>(items: T[] | undefined, pred: (item: T) => boolean): T | null {
    if (!items) return null;
    for (let i = items.length - 1; i >= 0; i--) {
      if (pred(items[i])) return items[i];
    }
    return null;
  }
  const lastRunningTool = $derived(
    lastMatching(last?.tools, (t) => t.state === "running" && isWebSearchLabel(t.label)) ??
      lastMatching(last?.tools, (t) => t.state === "running"),
  );
  /** True while the assistant is actively searching the web or researching pages — smoothly morphs
   *  the Parchment Wisp companion into Vellum's sculpted Celestial Meridian Globe. */
  const searchingWeb = $derived(!!lastRunningTool && isWebSearchLabel(lastRunningTool.label));
  const lastToolCount = $derived(last?.tools.length ?? 0);
  const lastToolsDone = $derived(last?.tools.filter((t) => t.state === "ok").length ?? 0);
  /** App control in the last turn, while there is something to show of it: a step held for the
   *  user's yes, or (only while the turn is still running) the app being read or acted in. A run
   *  that ended, or a turn that was stopped, leaves its tool row and nothing else. */
  const op = $derived.by(() => {
    const o = last?.op;
    if (!o) return null;
    if (o.state === "confirm") return o;
    return thinking && (o.state === "reading" || o.state === "acting") ? o : null;
  });
  const opHeld = $derived(op?.state === "confirm");
  const opWord = (o: Op) => (o.state === "confirm" ? "Waiting for your yes" : o.state === "reading" ? (o.act === "launch" ? "Opening" : "Reading") : "Working");
  const opIcons: Record<string, string> = {
    read: icons.eye,
    launch: icons.external,
    click: icons.pointer,
    double: icons.pointer,
    right: icons.pointer,
    hover: icons.pointer,
    type: icons.textCaret,
    key: icons.keyboard,
    scroll: icons.scroll,
    window: icons.window,
    wait: icons.timer,
  };
  /** The step's line. A held step has not been done, so it reads as what comes next. */
  const opLine = (o: Op) => (o.state === "confirm" && o.label ? `Next: ${o.label.charAt(0).toLowerCase()}${o.label.slice(1)}` : o.label);
  /** The glyph for what the step does; a held step shows the pause bars whatever it would do. */
  const opIcon = (o: Op) => (o.state === "confirm" ? icons.pause : (opIcons[o.act] ?? icons.window));
  /** One reed for each step a run may take: the ones done, the one being worked on, the rest. */
  function opReeds(o: Op): ("done" | "now" | "")[] {
    const n = Math.max(1, Math.min(40, o.max || 1));
    return Array.from({ length: n }, (_, i) => (i + 1 < o.step ? "done" : i + 1 === o.step ? "now" : ""));
  }
  const stageTop = $derived(phase === "answer" ? (assistantPosition === "topCenter" || (assistantPosition === "withPill" && top)) : top);
  const showLiveTray = $derived(
    livePreview &&
      !!liveText &&
      liveText.stage !== "clear" &&
      !!liveText.text.trim() &&
      (phase === "listening" || phase === "processing" || phase === "done"),
  );
  const liveMode = $derived(
    liveText?.stage === "listening" && phase === "listening" && st?.mode
      ? st.mode
      : (liveText?.mode || st?.mode || "dictate"),
  );
  const liveDiff = $derived.by(() => {
    if (!liveText || liveMode !== "dictate" || liveText.stage !== "done") return null;
    if (!liveText.raw.trim() || liveText.raw.trim() === liveText.text.trim()) return null;
    const pieces = wordDiff(liveText.raw, liveText.text, 400);
    if (!pieces) return null;
    const out: { text: string; rewritten: boolean; spaceBefore: boolean; isBreak: boolean }[] = [];
    let afterBreak = true;
    for (const p of pieces) {
      if (p.kind === "struck") continue;
      if (p.kind === "added" && p.text === "\n") {
        out.push({ text: "\n", rewritten: false, spaceBefore: false, isBreak: true });
        afterBreak = true;
        continue;
      }
      out.push({
        text: p.kind === "changed" ? p.to : p.text,
        rewritten: p.kind !== "same",
        spaceBefore: !afterBreak,
        isBreak: false,
      });
      afterBreak = false;
    }
    return out;
  });
  const liveWords = $derived(liveText?.text.trim() ? liveText.text.trim().split(/\s+/).length : 0);
  const liveStageLabel = $derived.by(() => {
    if (!liveText) return "";
    if (liveText.stage === "listening") {
      if (liveMode === "command") return "Edit instruction";
      if (liveMode === "ask") return "Asking Vellum";
      return "Live dictation";
    }
    if (liveText.stage === "transcribed") {
      if (liveMode === "command") return "Instruction heard";
      if (liveMode === "ask") return "Prompt heard";
      return "Polishing";
    }
    if (liveText.stage === "editing") return liveMode === "command" ? "Editing live" : "Cleaning up";
    if (liveText.stage === "done") return liveMode === "command" ? "Edited" : "Inserted";
    return "";
  });
  const liveStageIcon = $derived.by(() => {
    if (!liveText) return icons.voice;
    if (liveText.stage === "done") return icons.check;
    if (liveText.stage === "editing" || liveMode === "command") return icons.pencil;
    if (liveMode === "ask") return icons.spark;
    return icons.voice;
  });
  const liveAriaLabel = $derived(
    liveMode === "command" ? "Live edit preview" : liveMode === "ask" ? "Live assistant preview" : "Live dictation preview",
  );

  function toggleTurnSteps(idx: number) {
    expandedTurns = expandedTurns.includes(idx) ? expandedTurns.filter((x) => x !== idx) : [...expandedTurns, idx];
  }

  function setAnswersPinned(next: boolean) {
    answersPinned = next;
    api.pillPin(next).catch(() => {});
  }

  /** The card glides out smoothly (opacity and a small drop) before the window settles; none when calm. */
  function leave(_: Element) {
    return {
      duration: isCalm() ? 0 : 240,
      easing: (t: number) => 1 - (1 - t) ** 3,
      css: (t: number) => `opacity: ${t}; transform: translateY(${(1 - t) * 7}px) scale(${0.978 + 0.022 * t})`,
    };
  }

  // Once per frame however many tokens stream in: each scroll reads layout.
  let following = false;
  function follow() {
    if (following) return;
    following = true;
    requestAnimationFrame(async () => {
      await tick();
      following = false;
      if (!thread) return;
      thread.scrollTo({ top: thread.scrollHeight });
      clipped = thread.scrollTop > 1;
    });
  }

  /** The answer still arriving: the pieces of the last turn's text that came in over the last
   *  360ms, each fading up where it lands (offsets into its text). They settle into the plain
   *  text as they age; once none are left nothing runs. None under Reduced motion. */
  let fresh = $state<{ id: number; from: number; to: number; at: number }[]>([]);
  let freshId = 0;
  let freshTimer: number | undefined;
  function settleFresh() {
    const cut = performance.now() - 360;
    fresh = fresh.filter((p) => p.at > cut);
    freshTimer = fresh.length ? window.setTimeout(settleFresh, 120) : undefined;
  }

  function onAssistant(e: AssistantEvent) {
    if (e.kind === "start") {
      clearTimeout(hideTimer);
      clearThreadWindow();
      threadOpen = true;
      fresh = [];
      if (e.newThread) {
        clearMemTimers();
        turns = [];
        expandedTurns = [];
      }
      promptExpanded = false;
      turns.push({ turn: e.turn, q: e.question, a: "", tools: [], memories: [], sources: [], reminder: e.reminder, error: "" });
      thinking = !e.reminder;
      follow();
      return;
    }
    if (e.kind === "memory") {
      const target = (e.turn ? lastMatching(turns, (x) => x.turn === e.turn) : null) ?? turns.at(-1);
      if (!target || !e.changes.length) return;
      for (const c of e.changes) {
        if (!target.memories.some((x) => x.changeId === c.changeId)) {
          target.memories.push({ ...c });
        }
      }
      follow();
      return;
    }
    const t = turns.at(-1);
    if (!t) return;
    if (e.kind === "delta") {
      const from = t.a.length;
      t.a += e.text;
      if (!isCalm()) {
        fresh.push({ id: ++freshId, from, to: t.a.length, at: performance.now() });
        freshTimer ??= window.setTimeout(settleFresh, 120);
      }
      follow();
    } else if (e.kind === "tool") {
      const at = t.tools.findIndex((x) => x.id === e.id);
      if (at >= 0) t.tools[at] = { id: e.id, label: e.label, state: e.state };
      else t.tools.push({ id: e.id, label: e.label, state: e.state });
      follow();
    } else if (e.kind === "operate") {
      const had = !!t.op;
      t.op = { id: e.id, app: e.app, step: e.step, max: e.max, act: e.act, label: e.label, state: e.state };
      // The strip keeps its height from step to step: only its arrival moves the thread.
      if (!had) follow();
    } else if (e.kind === "sources") {
      t.sources = e.items;
    } else if (e.kind === "action") {
      t.offer = { action: e.action, label: e.label };
    } else if (e.kind === "heading") {
      t.heading = e.title;
    } else if (e.kind === "speaking") {
      speaking = e.on;
      if (!e.on && !thinking) {
        idleCard();
        if (!t.alert?.ringing) startThreadWindow();
      }
    } else if (e.kind === "done") {
      thinking = false;
      if (!speaking) {
        idleCard();
        if (!t.alert?.ringing) startThreadWindow();
      }
    } else if (e.kind === "error") {
      thinking = false;
      t.error = e.message;
    } else if (e.kind === "alert") {
      // Only the card that went off carries the buttons; a later "snooze" by voice is a new turn.
      let at = turns.length - 1;
      while (at >= 0 && !turns[at].reminder) at--;
      if (at >= 0) turns[at].alert = { id: e.id, alarm: e.alarm, ringing: e.ringing, snooze: e.snooze };
      if (!e.ringing && !speaking && !thinking) {
        idleCard();
        startThreadWindow();
      }
    }
  }

  /** A finished conversation stays up for the follow-up minute, then gets out of the way. */
  function idleCard() {
    clearTimeout(hideTimer);
    hideTimer = window.setTimeout(() => {
      // An alarm keeps its card while it rings (it stops itself after two minutes).
      if (hovered || last?.alert?.ringing) return idleCard();
      if (phase === "answer") act("dismiss");
    }, 60000);
  }

  const host = (url: string) => {
    try {
      return new URL(url).hostname.replace(/^www\./, "");
    } catch {
      return url;
    }
  };

  function settle(afterMs: number) {
    clearTimeout(hideTimer);
    hideTimer = window.setTimeout(() => {
      phase = "idle";
      // Back to click-through whatever the idle pill shows (a timed-out error card used to leave
      // the window taking clicks while the idle pill was on).
      api.overlayHide();
    }, afterMs);
  }

  onMount(() => {
    const use = (s: Settings) => {
      const prevIdle = idleMode;
      const prevHistory = historyEnabled;
      top = s.overlayPosition === "topCenter";
      pillStyle = s.pillStyle ?? "dock";
      answersPosition = s.answersPosition ?? "leftEdge";
      assistantPosition = s.assistantPosition ?? "withPill";
      voiceVisual = s.voiceVisual ?? "aurora";
      notchSurface = s.notchSurface ?? "atmospheric";
      livePreview = s.livePreview ?? true;
      idleMode = s.idlePill;
      historyEnabled = s.historyEnabled;
      sounds = s.sounds;
      device = s.inputDevice;
      keys = { dictate: s.dictateHotkey.keys, ask: s.askHotkey.keys, edit: s.commandHotkey.keys };
      askKeys = s.askHotkey.keys;
      // The pill and card honour the Motion setting (and Windows' animation switch) too.
      applyMotion(s.motion);
      applyAccent(s.accentHue);
      if (s.idlePill === "never" && prevIdle !== "never" && surface === "menu") {
        api.pillMenu(false).catch(() => {});
      }
      if (answersPosition === "hidden" && surface === "answers") {
        api.pillMenu(false).catch(() => {});
      }
      if (surface === "answers" && prevHistory !== s.historyEnabled) {
        void loadAnswers();
      }
    };
    const read = () => api.getSettings().then(use);
    read();
    api.getPaused().then((p) => (paused = p)).catch(() => {});
    const offs = [
      // A save sends the new settings along; ask only if one ever arrives without them.
      on<Settings | null>("vellum://settings", (s) => (s ? use(s) : read())),
      on<boolean>("vellum://pill-hover", onHover),
      on<boolean>("vellum://paused", (p) => (paused = p)),
      on<boolean>("vellum://pill-menu", (open) => {
        if (!open) {
          lastZonesKey = "";
          menuClosed();
        }
      }),
      on<"none" | "left" | "right">("vellum://edge-dock", (side) => {
        clearTimeout(edgeRestoreTimer);
        lastZonesKey = "";
        if (side === "left" || side === "right") {
          clearTimeout(closeTimer);
          edgeRestoring = false;
          edgeDock = side;
          surfaceClosing = false;
          answersSelectedId = null;
          answersLoading = answers.length === 0;
          surface = "answers";
          void loadAnswers();
        } else if (edgeDock !== "none") {
          edgeRestoring = true;
          menuClosed();
          edgeRestoreTimer = window.setTimeout(() => {
            edgeDock = "none";
            edgeRestoring = false;
          }, 480);
        }
      }),
      on<void>("vellum://edge-restored", () => {
        clearTimeout(edgeRestoreTimer);
        edgeDock = "none";
        edgeRestoring = false;
      }),
      on<void>("vellum://answers", () => {
        if (surface === "answers") void loadAnswers();
        // Closed: drop the cached rows, so a cleared or deleted answer can't flash back (with live
        // Copy and Paste) on the next open while the fresh list loads.
        else answers = [];
      }),
      on<AssistantEvent>("vellum://assistant", onAssistant),
      on<LiveTextEvent>("vellum://live-text", (ev) => {
        if (ev.stage === "clear") {
          liveText = null;
          return;
        }
        liveText = ev;
        requestAnimationFrame(() => {
          if (liveScroll) liveScroll.scrollTop = liveScroll.scrollHeight;
        });
      }),
      on<number>("vellum://level", (l) => {
        // Ignore stray trailing readings once listening has ended so idle/processing does zero work.
        if (phase !== "listening") return;
        // Every reading shifts the row; the envelope keeps it moving through pauses. A little
        // grain per bar keeps loud stretches from looking like a flat plateau.
        const v = env.next(l);
        waveTick = (waveTick + 1) % 10000;
        const cur = levels;
        levelBufIdx ^= 1;
        const next = levelBufs[levelBufIdx];
        for (let i = 0; i < BARS - 1; i++) next[i] = cur[i + 1];
        next[BARS - 1] = v > 0.2 ? v * (0.84 + Math.random() * 0.16) : v;
        levels = next;
      }),
      on<OverlayState>("vellum://overlay", (s) => {
        clearTimeout(hideTimer);
        st = s;
        if (s.phase !== "idle" && (surface !== "none" || edgeDock !== "none")) {
          // A live dictation, answer card, or error takes over immediately: clear any open sheet.
          clearTimeout(closeTimer);
          clearTimeout(edgeRestoreTimer);
          edgeDock = "none";
          edgeRestoring = false;
          answersPinned = false;
          surface = "none";
          surfaceClosing = false;
          menuView = "main";
          answersSelectedId = null;
          api.pillMenu(false).catch(() => {});
        }
        if (s.phase === "listening" && phase !== "listening") {
          env.reset();
          const reset = restingBars(BARS);
          levelBufIdx ^= 1;
          const buf = levelBufs[levelBufIdx];
          for (let i = 0; i < BARS; i++) buf[i] = reset[i];
          levels = buf;
          liveText = null;
        }
        if (s.phase === "idle" || s.phase === "cancelled" || s.phase === "error" || s.phase === "answer") {
          liveText = null;
        }
        if (s.phase !== "answer") {
          clearThreadWindow();
          clearMemTimers();
        }
        phase = s.phase;
        clearTimeout(copiedTimer);
        copied = false;
        if (s.phase === "done") settle(1500);
        if (s.phase === "cancelled") settle(900);
        if (s.phase === "idle") settle(0);
        if (s.phase === "error") settle(7000);
      }),
    ];
    return () => {
      clearTimeout(hideTimer);
      clearTimeout(closeTimer);
      clearTimeout(hoverOff);
      clearTimeout(noticeTimer);
      clearTimeout(snoozeTimer);
      clearTimeout(copyTimer);
      clearTimeout(copiedTimer);
      clearTimeout(freshTimer);
      clearTimeout(edgeRestoreTimer);
      clearThreadWindow();
      clearMemTimers();
      for (const off of offs) off.then((f) => f());
    };
  });

  async function act(action: string) {
    if (action === "dismiss" || action === "snooze") {
      clearThreadWindow();
      clearMemTimers();
      turns = [];
      speaking = thinking = false;
    }
    if (action === "copy") {
      clearTimeout(copiedTimer);
      copied = true;
      await api.overlayAction("copy");
      copiedTimer = window.setTimeout(() => (copied = false), 1400);
      return;
    }
    await api.overlayAction(action);
  }
  // The assistant asked before acting: answer with a click instead of the shortcut. The yes goes in
  // as a new turn, which is what lets the action through.
  const waiting = $derived(!thinking && !!last?.tools.some((t) => t.state === "ask"));
  function answer(yes: boolean) {
    api.askText(yes ? "Yes, go ahead." : "No, cancel that.").catch(() => {});
  }
  const errorAction: Record<string, string> = { openAccount: "Open Account", openHistory: "Open History", openAudio: "Check microphone" };

  // ---------- the pill at rest: hover, its menu, Answers, and hiding it for an hour ----------
  // pill.rs watches the pointer and lets clicks through only over the areas reported here.
  // Hidden until the settings arrive: someone who chose Hidden or On hover never sees the pill
  // flash at launch; the default "always" shows it a moment later.
  type Surface = "none" | "menu" | "answers";
  let idleMode = $state<Settings["idlePill"]>("hover");
  let historyEnabled = $state(true);
  let hovering = $state(false);
  let surface = $state<Surface>("none");
  let surfaceClosing = $state(false);
  let menuView = $state<"main" | "mic">("main");
  let paused = $state(false);
  let sounds = $state(true);
  let device = $state<string | null>(null);
  let devices = $state<string[]>([]);
  /** Whether `devices` is this opening's own list: until it is, the saved microphone is only
   *  unknown, not unplugged. */
  let devicesKnown = $state(false);
  /** The saved microphone when Windows no longer lists it: it keeps its name and its check,
   *  marked disconnected, rather than reading as the default. */
  const unplugged = $derived(devicesKnown && device && !devices.includes(device) ? device : null);
  const micList = $derived(unplugged ? [null, ...devices, unplugged] : [null, ...devices]);
  let recent = $state<Entry[]>([]);
  let answers = $state<Entry[]>([]);
  let answersLoading = $state(false);
  let answersStamp = $state(0);
  let answersSelectedId = $state<number | null>(null);
  let answersGen = 0;
  /** How many recent dictations the menu lists, each up to two lines. */
  const RECENT = 4;
  /** How many recent assistant answers the Answers panel fetches on demand. */
  const ANSWERS = 20;
  /** Seven whole-pixel reeds (2px wide, 2px apart) for the resting pill's folded voice mark. */
  const REST_REEDS = [4, 6, 4, 8, 4, 6, 4];
  const COMPACT_REEDS = [4, 6, 8, 6, 4];
  let copiedId = $state<number | null>(null);
  let copyTimer = 0;
  let keys =$state<{ dictate: string[]; ask: string[]; edit: string[] }>({ dictate: ["Ctrl", "Win"], ask: ["Ctrl", "Win", "Shift"], edit: ["Ctrl", "Win", "Alt"] });
  /** "Hide for 1 hour": the idle pill stays away until then (shortcuts still work). */
  let hiddenUntil = $state(0);
  let notice = $state(false);
  let pillEl: HTMLElement | undefined = $state();
  let ansBtnEl: HTMLElement | undefined = $state();
  let panelEl: HTMLElement | undefined = $state();
  let noticeEl: HTMLElement | undefined = $state();
  let hoverOff: number | undefined;
  let closeTimer: number | undefined;
  let noticeTimer: number | undefined;
  let snoozeTimer: number | undefined;

  const surfaceOpen = $derived(surface !== "none");
  const menuOpen = $derived(surface === "menu");
  const answersOpen = $derived(surface === "answers");
  const resting = $derived(phase === "idle" || phase === "answer" || phase === "error");
  const snoozed = $derived(hiddenUntil > 0);
  /** What the pill draws: its live states, or at rest one of hidden / resting / ready / menu. */
  const look = $derived.by(() => {
    if (phase === "listening") return st?.handsFree ? "handsfree" : "listening";
    if (!resting) return phase;
    if (phase === "idle" && menuOpen) return "menu";
    if (phase === "idle" && answersOpen) return "ready";
    if (snoozed || idleMode === "never") return "hidden";
    if (hovering) return "ready";
    return idleMode === "always" ? "resting" : "hidden";
  });
  /** The pill can be reached at rest unless it is set to Hidden or hidden for the hour. */
  const reachable = $derived(resting && idleMode !== "never" && !snoozed);
  /** Floating Answers companion capsule beside the bottom pill when configured to live with the pill. */
  const showAnswersTrigger = $derived(!top && answersPosition === "withPill" && edgeDock === "none" && phase === "idle" && (look === "ready" || look === "menu"));
  /** Integrated Answers trigger nestled inside the top hardware notch (zero concave-ear collision). */
  const showInlineAnswersTrigger = $derived(top && answersPosition === "withPill" && edgeDock === "none" && phase === "idle" && (look === "ready" || look === "menu"));
  /** Top-anchored hardware notch hosts its pill menu seamlessly inside the pure-black bezel. */
  const topMenuOpen = $derived(top && menuOpen && phase === "idle" && edgeDock === "none");

  /** Folding the ready pill back to rest: its width is `auto`, and a transition from `auto` starts
   *  from the width of the contents it will hold next, so the capsule snapped from about 182px to
   *  41px in one frame before easing to 58px. Pin the width it has now, let the new contents
   *  render, then release it, so the fold eases from where the pill actually is. */
  let lastLook = "";
  $effect.pre(() => {
    const next = look;
    const was = lastLook;
    lastLook = next;
    const el = pillEl;
    if (!el || isCalm() || !(was === "ready" || was === "menu") || !(next === "resting" || next === "hidden")) return;
    const cs = getComputedStyle(el);
    const rectW = el.getBoundingClientRect().width;
    const pinnedW = cs.boxSizing === "border-box" ? rectW : rectW - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight);
    // Pinned with transitions off and applied at once, while the ready contents are still in: set
    // with them on, the pin would itself animate from `auto`, which the new contents shrink.
    el.style.transition = "none";
    el.style.width = `${pinnedW}px`;
    void el.offsetWidth;
    el.style.transition = "";
    tick().then(() => {
      void el.offsetWidth; // the pinned width with the new contents and class, as the transition's start
      el.style.width = "";
    });
  });

  function onHover(on: boolean) {
    clearTimeout(hoverOff);
    if (on) {
      hovering = true;
      api.getPaused().then((p) => (paused = p)).catch(() => {});
    } else {
      // A gentle unhover grace so brushing the edge of the notch or pill feels fluid, not twitchy.
      hoverOff = window.setTimeout(() => (hovering = false), 340);
    }
  }

  async function openMenu() {
    if (phase !== "idle") return;
    clearTimeout(closeTimer);
    menuView = "main";
    surfaceClosing = false;
    devicesKnown = false;
    surface = "menu";
    await api.pillMenu(true);
    // A dictation took over, or the menu closed, while that was on its way: fetch nothing.
    if (surface !== "menu" || phase !== "idle") return;
    const [s, p, d, h] = await Promise.allSettled([api.getSettings(), api.getPaused(), api.listDevices(), api.historyRecent(false, RECENT)]);
    if (s.status === "fulfilled") {
      sounds = s.value.sounds;
      livePreview = s.value.livePreview ?? true;
      device = s.value.inputDevice;
      historyEnabled = s.value.historyEnabled;
    }
    if (p.status === "fulfilled") paused = p.value;
    devicesKnown = d.status === "fulfilled";
    if (d.status === "fulfilled") devices = d.value;
    // Dictations and edits only: assistant answers have their own place.
    if (h.status === "fulfilled") recent = h.value.filter((e) => e.text.trim()).slice(0, RECENT);
  }

  async function loadAnswers() {
    const gen = ++answersGen;
    answersLoading = answers.length === 0;
    // History only: the settings and pause listeners already keep History, the Ask keys and the
    // paused footer current, and a slow reply here must not overwrite a newer value from them.
    const [h] = await Promise.allSettled([api.historyRecent(true, ANSWERS)]);
    if (gen !== answersGen) return;
    answersLoading = false;
    answersStamp = Date.now();
    if (h.status === "fulfilled") {
      answers = h.value.filter((e) => e.text.trim()).slice(0, ANSWERS);
      if (answersSelectedId !== null && !answers.some((e) => e.id === answersSelectedId)) {
        answersSelectedId = null;
      }
    }
  }

  async function openAnswers() {
    if (phase !== "idle") return;
    clearTimeout(closeTimer);
    surfaceClosing = false;
    answersSelectedId = null;
    // The loader, not a flash of the empty state, while the first list is on its way.
    answersLoading = answers.length === 0;
    surface = "answers";
    await api.pillMenu(true);
    if (surface !== "answers" || phase !== "idle") return;
    await loadAnswers();
  }

  /** The open sheet leaves (Rust closes it on an outside click or Esc, and after any action). */
  function menuClosed() {
    if (surface === "none") return;
    clearTimeout(closeTimer);
    answersPinned = false;
    surfaceClosing = true;
    const closeMs = isCalm() ? 0 : edgeDock !== "none" ? 385 : 325;
    closeTimer = window.setTimeout(
      () => {
        surface = "none";
        surfaceClosing = false;
        menuView = "main";
        answersSelectedId = null;
      },
      closeMs,
    );
  }

  function togglePill(e?: MouseEvent) {
    if ((e?.target as HTMLElement | null)?.closest?.(".pill-menu, .notch-ans-btn")) return;
    e?.preventDefault();
    // Clicked again while it fades out: bring it back rather than close it twice.
    if (menuOpen && !surfaceClosing) api.pillMenu(false);
    else if (phase === "idle") openMenu();
  }

  function toggleAnswers(e?: MouseEvent) {
    e?.preventDefault();
    if (answersOpen && !surfaceClosing) api.pillMenu(false);
    else if (phase === "idle") openAnswers();
  }

  async function changeSettings(patch: Partial<Settings>) {
    const s = await api.getSettings();
    Object.assign(s, patch);
    await api.saveSettings(s);
    // The main window holds its own copy and saves it whole: give it the change, or its next save
    // would put the old value back.
    emitTo("main", "vellum://settings-patch", patch).catch(() => {});
  }

  function copyRecent(e: Entry) {
    api.pillPaste(e.text, true);
    copiedId = e.id;
    clearTimeout(copyTimer);
    copyTimer = window.setTimeout(() => (copiedId = null), 1200);
  }
  /** Answers kept as notes since the pill started; no timer, the button just stays "Saved". */
  let savedNotes = $state<number[]>([]);
  async function saveNote(e: Entry) {
    if (savedNotes.includes(e.id)) return;
    if (await saveAnswer(e)) savedNotes = [...savedNotes, e.id];
  }
  /** The live card's answer kept as a note, as the Answers panel keeps one: the question its
   *  title, the answer its body. The turn it was saved from; a new turn offers it again. */
  let keptTurn = $state.raw<Turn | null>(null);
  async function keepTurn() {
    const t = last;
    if (!t || keptTurn === t || !t.a.trim()) return;
    if (await saveAnswer({ raw: t.q, text: t.a })) keptTurn = t;
  }

  function hideForHour() {
    clearTimeout(snoozeTimer);
    clearTimeout(noticeTimer);
    hiddenUntil = Date.now() + 3_600_000;
    snoozeTimer = window.setTimeout(() => (hiddenUntil = 0), 3_600_000);
    api.pillMenu(false);
    notice = true;
    noticeTimer = window.setTimeout(() => (notice = false), 8000);
  }

  function undoHide() {
    clearTimeout(snoozeTimer);
    clearTimeout(noticeTimer);
    hiddenUntil = 0;
    notice = false;
  }

  /** The Answers companion slides out from behind the pill and tucks back in as it leaves (a
   *  reversible transition, so a pointer coming straight back turns it around mid-way). A live
   *  dictation taking over, and the calm motion setting, remove it at once. */
  function dock(_node: Element) {
    return {
      duration: isCalm() || phase !== "idle" ? 0 : 420,
      // The pill's own morph curve, so the companion travels with it as one movement.
      easing: (t: number) => 1 - (1 - t) ** 4,
      css: (t: number) => `opacity: ${t}; transform: translateX(${(1 - t) * 10}px) scale(${0.955 + 0.045 * t})`,
    };
  }

  /** Last reported quantized zone tuple so settle timers skip redundant `pill_zones` IPC calls
   *  and avoid waking `pill-pointer` when layout rects have not moved. */
  let lastZonesKey = "";
  const rectKey = (r: Rect | null) => (r ? `${Math.round(r.x)},${Math.round(r.y)},${Math.round(r.w)},${Math.round(r.h)}` : "-");
  function pushZones(hot: Rect | null, aside: Rect | null, menu: Rect | null) {
    const key = `${rectKey(hot)}|${rectKey(aside)}|${rectKey(menu)}`;
    if (key === lastZonesKey) return;
    lastZonesKey = key;
    api.pillZones(hot, aside, menu).catch(() => {});
  }

  /** Tell pill.rs where the pointer may reach: the reveal zone at rest (plus the Answers companion
   *  when ready), the pill's own buttons while a click-started recording runs, and the open menu,
   *  Answers panel or notice while they are up. */
  function report() {
    const W = window.innerWidth;
    const H = window.innerHeight;
    const box = (el?: HTMLElement): Rect | null => {
      if (!el) return null;
      const r = el.getBoundingClientRect();
      return r.width ? { x: r.left - 4, y: r.top - 4, w: r.width + 8, h: r.height + 8 } : null;
    };
    const union = (a: Rect | null, b: Rect | null): Rect | null => {
      if (!a || !b) return a ?? b;
      const x = Math.min(a.x, b.x);
      const y = Math.min(a.y, b.y);
      return { x, y, w: Math.max(a.x + a.w, b.x + b.w) - x, h: Math.max(a.y + a.h, b.y + b.h) - y };
    };
    let hot: Rect | null = null;
    let aside: Rect | null = null;
    if (edgeDock !== "none") {
      pushZones(null, null, surfaceOpen ? box(panelEl) : null);
      return;
    }
    if (reachable || surfaceOpen) {
      const pill = box(pillEl);
      // A pill you can see wakes only under the pointer: its own box with a 4px edge. The resting
      // pill sits inside the ready pill it grows into, so the pointer never falls out mid-morph.
      // Set to reveal on approach, nothing is drawn to aim at, so a zone anchored to the screen edge
      // finds it (unioned with the pill's box, so the revealed pill never leaves the pointer).
      hot = idleMode === "hover" ? union({ x: (W - 216) / 2, y: top ? 0 : H - 56, w: 216, h: 56 }, pill) : pill;
      // The Answers companion is its own zone at its own height, stretched across the gap to the
      // pill, so moving between them never drops the hover and empty desktop beside it stays
      // click-through.
      const comp = showAnswersTrigger ? box(ansBtnEl) : null;
      if (comp) aside = pill && pill.x > comp.x + comp.w ? { ...comp, w: pill.x - comp.x } : comp;
    }
    if (look === "handsfree") hot = box(pillEl);
    if (notice) hot = union(hot, box(noticeEl));
    pushZones(hot, aside, surfaceOpen ? box(panelEl) : null);
  }

  let lastMorphSig = "";
  $effect(() => {
    // Track only signals that can change interactive hitbox geometry.
    const morphSig = `${phase}|${look}|${surface}|${menuView}|${top}|${edgeDock}|${edgeRestoring}|${pillStyle}|${showAnswersTrigger}|${showInlineAnswersTrigger}|${topMenuOpen}|${notice}`;
    void [
      reachable,
      answersPosition,
      look === "ready" || look === "menu" ? paused : false,
      surfaceOpen ? recent.length : 0,
      surfaceOpen ? answers.length : 0,
      surfaceOpen ? answersLoading : false,
      surfaceOpen ? answersSelectedId : null,
    ];
    const morphed = morphSig !== lastMorphSig;
    lastMorphSig = morphSig;
    report();
    // Skip mid-animation layout reads when nothing interactive is animating (cards take clicks
    // across the full window, calm mode is instant, and inactive states have empty hitboxes).
    const interactive = reachable || surfaceOpen || notice || look === "handsfree" || edgeDock !== "none";
    if (!interactive || phase === "answer" || phase === "error" || isCalm()) return;
    // During an animated morph, follow the growing pill/drawer at three clean checkpoints aligned
    // with the 500–540ms curves; non-morph updates (e.g. list load) need only one post-layout pass.
    const delays = morphed ? [140, 340, 580] : [60];
    const timers = delays.map((ms) => window.setTimeout(report, ms));
    return () => timers.forEach(clearTimeout);
  });

  const lastWords = (t: string) => t.replace(/\s+/g, " ").trim();
  /** The whole dictation on hover (two lines show in the row), capped so the tip stays a tip. */
  const recentTip = (t: string) => {
    const s = lastWords(t);
    return `${s.length > 600 ? `${s.slice(0, 600)}…` : s}\n\nClick to paste at the cursor`;
  };
</script>

{#snippet caps(list: string[])}
  <span class="kc-row">
    {#each list as k}<kbd class="kc" aria-label={k}
        >{#if k === "Win"}<svg class="win-glyph" viewBox="0 0 12 12" fill="currentColor" aria-hidden="true"
            ><rect x="0.5" y="0.5" width="4.8" height="4.8" rx="0.6" /><rect x="6.7" y="0.5" width="4.8" height="4.8" rx="0.6" /><rect x="0.5" y="6.7" width="4.8" height="4.8" rx="0.6" /><rect
              x="6.7"
              y="6.7"
              width="4.8"
              height="4.8"
              rx="0.6"
            /></svg
          >{:else}{k}{/if}</kbd
      >{/each}
  </span>
{/snippet}

<!-- WebView2's own right-click menu never opens on the pill: it offers Refresh (which reloads the
     overlay mid-session) and can take focus from the app a paste is meant for. The pill and the
     Answers button keep their own right-click actions. -->
<svelte:document oncontextmenu={(e) => e.preventDefault()} />

<div class="stage" class:top={stageTop} class:edge-left={edgeDock === "left"} class:edge-right={edgeDock === "right"}>
  {#if phase === "answer" && last}
    {@const alert = last.alert}
    <section
      class="card answer"
      class:notch-top={stageTop}
      class:atmospheric={notchSurface === "atmospheric"}
      class:live={speaking || thinking || !!alert?.ringing}
      class:alarm={!!alert?.alarm}
      role="group"
      aria-label="Vellum Assistant"
      onpointerenter={() => (hovered = true)}
      onpointerleave={() => (hovered = false)}
      out:leave
    >
      {#if stageTop}
        <svg class="top-ear left" viewBox="0 0 18 18" aria-hidden="true">
          <path class="ear-fill" d="M 0 0 A 18 18 0 0 1 18 18 L 18 0 Z" />
        </svg>
        <svg class="top-ear right" viewBox="0 0 18 18" aria-hidden="true">
          <path class="ear-fill" d="M 0 0 A 18 18 0 0 1 18 18 L 18 0 Z" />
        </svg>
      {/if}
      <!-- Screen readers hear the finished answer (or the error), not every streamed word. -->
      <p class="sr" aria-live="polite">{thinking ? "" : last.error || last.a.trim()}</p>
      <header class="notch-bar">
        {#if alert?.alarm}
          <span class="bell" class:ringing={alert.ringing} aria-hidden="true">{@html icons.alarm}</span>
        {:else if research && !speaking && !thinking && !searchingWeb}
          <span class="glyph" aria-hidden="true">{@html icons.note}</span>
        {:else}
          <VoiceOrb size={21} state={searchingWeb ? "searching" : speaking ? "speaking" : thinking || !!lastRunningTool ? "thinking" : "idle"} />
        {/if}
        <span class="title"
          >{alert?.alarm
            ? alert.ringing
              ? "Alarm ringing"
              : "Alarm"
            : searchingWeb
              ? /^(Starting research|Planning searches|Running \d+ search|Reading \d+ page)|\bresearch\b/i.test(lastRunningTool?.label ?? "")
                ? "Researching"
                : "Searching"
              : research
                ? last.heading || "Research"
                : last.reminder
                  ? "Reminder"
                  : speaking
                    ? "Speaking"
                    : op
                      ? opHeld
                        ? "Confirm to continue"
                        : `Working in ${op.app}`
                      : lastRunningTool
                        ? "Working"
                        : thinking
                          ? "Thinking"
                          : "Vellum"}</span
        >
        {#if lastToolCount > 0 && !alert}
          <span class="step-pill num" class:live={!!lastRunningTool && !opHeld} class:held={opHeld}>
            <!-- Three reeds of the mark, drawn: lit and moving only while a step runs. -->
            <span class="sp-reeds" aria-hidden="true"><i></i><i></i><i></i></span>
            <span class="sp-txt"
              >{#if op && op.step > 0}Step <b>{op.step}</b>{:else if lastRunningTool}<b>{lastToolsDone + 1}</b><span class="sp-of">/{lastToolCount}</span>{:else}<b>{lastToolCount}</b> {lastToolCount === 1 ? "step" : "steps"}{/if}</span
            >
          </span>
        {/if}
        {#if speaking}<button class="b slim pill-act" onclick={() => act("stop")}>{@html icons.pause}Stop</button>{/if}
        <button class="b quiet round-act" onclick={() => act("dismiss")} aria-label="Close">{@html icons.x}</button>
      </header>
      <div class="card-surface">
      {#if last.q && turns.length === 1 && !alert}
        <button
          class="prompt-band"
          class:expanded={promptExpanded}
          type="button"
          title={promptExpanded ? "Collapse prompt" : "Expand prompt"}
          onclick={() => (promptExpanded = !promptExpanded)}
        >
          <span class="prompt-band-text">{last.q}</span>
          {#if last.q.length > 52}
            <span class="prompt-band-chev" aria-hidden="true">{@html icons.chevron}</span>
          {/if}
        </button>
      {/if}
      <div class="thread" class:clipped bind:this={thread} onscroll={() => (clipped = !!thread && thread.scrollTop > 1)}>
        {#each turns as t, i (i)}
          {@const foldable = t.tools.length > 2 && !!t.a.trim() && !t.tools.some((x) => x.state === "running" || x.state === "ask" || x.state === "failed")}
          {@const collapsed = foldable && !expandedTurns.includes(i)}
          <!-- App control's own row is the strip below while it works; the row comes back when the run ends. -->
          {@const strip = i === turns.length - 1 ? op : null}
          {@const rows = strip ? t.tools.filter((x) => x.id !== strip.id) : t.tools}
          <article class="turn" class:past={i < turns.length - 1}>
            {#if t.q && (turns.length > 1 || !!alert)}<p class="q">{t.q}</p>{/if}
            {#if rows.length}
              {#if collapsed}
                <button class="tools-fold" type="button" onclick={() => toggleTurnSteps(i)}>
                  <span class="tf-ico" aria-hidden="true">{@html icons.check}</span>
                  <span>{t.tools.length} steps completed</span>
                  <span class="tf-chev" aria-hidden="true">{@html icons.chevron}</span>
                </button>
              {:else}
                <ul class="tools-pills">
                  {#each rows as tool (tool.id)}
                    <!-- A question the next turn answered is settled: it stops asking in amber. -->
                    {@const asked = tool.state === "ask" && i < turns.length - 1}
                    <li class={asked ? "asked" : tool.state}>
                      <span class="tool-ico" aria-hidden="true">
                        {#if tool.state === "running"}<span class="spin"></span>{:else}{@html tool.state === "ok" ? icons.check : tool.state === "ask" ? icons.info : icons.alert}{/if}
                      </span>
                      <span class="tool-lbl">{asked ? "Asked first" : tool.label}</span>
                    </li>
                  {/each}
                </ul>
              {/if}
            {/if}
            {#if strip}
              <!-- App control at work: the app, what this step does, and the step it is on. -->
              <div class="op-strip" class:held={strip.state === "confirm"} role="group" aria-label={`${opWord(strip)}: ${strip.app}. ${opLine(strip)}`}>
                <span class="op-ico" aria-hidden="true">{@html opIcon(strip)}</span>
                <span class="op-body">
                  <span class="op-head"><span class="op-app">{strip.app}</span><span class="op-word">{opWord(strip)}</span></span>
                  {#key strip.label}<span class="op-lbl">{opLine(strip) || " "}</span>{/key}
                </span>
                {#if strip.step > 0}
                  <span class="op-count num">
                    <span class="op-num">Step <b>{strip.step}</b></span>
                    <span class="op-reeds" aria-hidden="true">{#each opReeds(strip) as r, n (n)}<i class={r}></i>{/each}</span>
                  </span>
                {/if}
              </div>
            {/if}
            {#if t.a && i === turns.length - 1 && fresh.length}
              <!-- Arriving: the settled text, then each new piece fading up where it lands (the
                   same characters as the plain text below, trimmed the same way). -->
              {@const lead = t.a.length - t.a.trimStart().length}
              {@const end = lead + t.a.trim().length}
              {@const at = (n: number) => Math.min(end, Math.max(lead, n))}
              <p class="a">{t.a.slice(lead, at(fresh[0].from))}{#each fresh as p (p.id)}<span class="fresh">{t.a.slice(at(p.from), at(p.to))}</span>{/each}{#if thinking}<span class="caret" aria-hidden="true"></span>{/if}</p>
            {:else if t.a}<p class="a">{t.a.trim()}{#if thinking && i === turns.length - 1}<span class="caret" aria-hidden="true"></span>{/if}</p>
            {:else if thinking && i === turns.length - 1 && !t.tools.length}<p class="a wait"><Loader label="Thinking" /></p>{/if}
            {#if t.error}<p class="err">{t.error}</p>{/if}
            {#if t.sources.length}
              <p class="sources">
                {#each t.sources.slice(0, 4) as s (s.url)}<button onclick={() => api.openUrl(s.url)} title={s.title}>{host(s.url)}</button>{/each}
              </p>
            {/if}
            {#if t.memories.length}
              <ul class="tools-pills mem" aria-label="Memory updates">
                {#each t.memories as m (m.changeId)}
                  <li class="ok mem-chip" class:undone={m.undone} class:leaving={m.leaving}>
                    <span class="tool-ico" aria-hidden="true">{@html icons.spark}</span>
                    {#if m.undone}
                      <span class="mem-lbl">Undone</span>
                    {:else}
                      <span class="mem-verb">{memVerb(m.op)}</span>
                      <span class="tool-lbl mem-fact" title={m.text}>{m.text}</span>
                      <span class="mem-sep" aria-hidden="true"></span>
                      <button class="mem-undo" type="button" onclick={() => undoMem(t, m)}>Undo</button>
                    {/if}
                  </li>
                {/each}
              </ul>
            {/if}
          </article>
        {/each}
      </div>
      <footer class:confirming={waiting}>
        {#if !thinking && !speaking && !waiting && !alert && threadTick > 0 && threadOpen}
          {#key threadTick}<i class="thread-life" aria-hidden="true"></i>{/key}
        {/if}
        {#if waiting}
          <span class="hint confirm-hint"><kbd>Esc</kbd> to cancel</span>
          <div class="confirm-actions">
            <button class="b pill-btn cancel-pill" onclick={() => answer(false)}>Cancel</button>
            <button class="b pill-btn go confirm-pill" onclick={() => answer(true)}>{@html icons.check}Confirm</button>
          </div>
        {:else if alert}
          <button class="b go" onclick={() => act("dismiss")}>{@html icons.check}Dismiss</button>
          {#if alert.snooze}<button class="b" onclick={() => act("snooze")}>{@html icons.alarm}Snooze 10 min</button>{/if}
          <span class="hint"><kbd>Esc</kbd> to dismiss</span>
        {:else if last.offer}
          <!-- The offer is the card's next step, so it is the white primary; the answer stays copyable. -->
          <button class="b go" onclick={() => act(last.offer!.action)}>{@html last.offer.action.startsWith("openNote:") ? icons.note : icons.gear}{last.offer.label}</button>
          {#if last.a.trim()}
            <button class="b copy-btn" class:ok={copied} disabled={thinking} onclick={() => act("copy")}><span class="b-ico" aria-hidden="true">{@html copied ? icons.check : icons.copy}</span><span>{copied ? "Copied" : "Copy"}</span></button>
          {/if}
          {@render askHint()}
        {:else if !last.reminder && thinking && !last.error && (!last.a.trim() || (!!op && !opHeld))}
          <span class="work-status">
            <span class="spin" aria-hidden="true"></span>
            <span class="ws-txt">{op ? "Vellum has the pointer and keys" : searchingWeb ? "Searching live sources…" : lastRunningTool ? "Performing action…" : "Working…"}</span>
          </span>
          {#if op}
            <!-- Vellum has the pointer and the keys in another app: stopping is one click as well as Esc. -->
            <span class="hint stop-hint"><kbd>Esc</kbd></span>
            <button class="b slim stop-btn" onclick={() => act("stop")}>{@html icons.stop}Stop</button>
          {:else}
            <span class="hint"><kbd>Esc</kbd> to stop</span>
          {/if}
        {:else if !last.reminder}
          <div class="foot-actions">
            <button class="b copy-btn" class:ok={copied} disabled={thinking || !last.a} onclick={() => act("copy")}><span class="b-ico" aria-hidden="true">{@html copied ? icons.check : icons.copy}</span><span>{copied ? "Copied" : "Copy"}</span></button>
            <button class="b" disabled={thinking || !last.a} onclick={() => act("insert")}>{@html icons.insert}Insert</button>
            {#if keptTurn === last}
              <button class="b ok" type="button" disabled title="Saved to Notes">{@html icons.check}Saved</button>
            {:else}
              <button class="b" type="button" disabled={thinking || !last.a.trim()} title="Save this answer as a note" onclick={keepTurn}>{@html icons.note}Save note</button>
            {/if}
          </div>
          {@render askHint()}
        {:else}
          {@render askHint()}
        {/if}
      </footer>
      </div>
    </section>
  {:else if phase === "error" && st}
    <section class="card error" role="alert">
      <span class="glyph-state bad" aria-hidden="true">{@html icons.alert}</span>
      <p>{st.message}</p>
      <div class="row">
        {#if st.action && errorAction[st.action]}<button class="b" onclick={() => act(st!.action)}>{errorAction[st.action]}</button>{/if}
        <button class="b quiet" onclick={() => act("dismiss")} aria-label="Dismiss">{@html icons.x}</button>
      </div>
    </section>
  {/if}

{#snippet askHint()}
  <span class="hint">
    <span class="kbds"
      >{#each askKeys as k}<kbd aria-label={k}
          >{#if k === "Win"}<svg class="win-glyph" viewBox="0 0 12 12" fill="currentColor" aria-hidden="true"
              ><rect x="0.5" y="0.5" width="4.8" height="4.8" rx="0.6" /><rect x="6.7" y="0.5" width="4.8" height="4.8" rx="0.6" /><rect
                x="0.5"
                y="6.7"
                width="4.8"
                height="4.8"
                rx="0.6"
              /><rect x="6.7" y="6.7" width="4.8" height="4.8" rx="0.6" /></svg
            >{:else}{k}{/if}</kbd
        >{/each}</span
    >
    <span class="hint-word" class:closed={!threadOpen}>
      <span class="hw-reply" aria-hidden={!threadOpen}>to reply</span>
      <span class="hw-ask" aria-hidden={threadOpen}>to ask</span>
    </span>
  </span>
{/snippet}

{#snippet pillMenuBody()}
  {#if menuView === "mic"}
    <div class="pm-subhead">
      <button class="pm-back" type="button" onclick={() => (menuView = "main")}>{@html icons.chevron}<span>Microphone</span></button>
    </div>
    <ul class="pm-mic-list">
      {#each micList as d (d ?? "")}
        <li>
          <button
            class="pm-mic-btn"
            class:selected={device === d}
            type="button"
            role="menuitemradio"
            aria-checked={device === d}
            onclick={() => {
              device = d;
              changeSettings({ inputDevice: d });
              menuView = "main";
            }}
          >
            <span class="pm-mic-check">{#if device === d}{@html icons.check}{/if}</span>
            <span class="pm-mic-name">{d ?? "Windows default"}</span>
            {#if d === null}<span class="pm-mic-tag">System</span>{:else if d === unplugged}<span class="pm-mic-tag">Disconnected</span>{/if}
          </button>
        </li>
      {/each}
      {#if !devices.length}<li class="pm-empty">No microphones found</li>{/if}
    </ul>
  {:else}
    <div class="pm-section">
      <div class="pm-head"><span class="pm-head-title">Recent</span>{#if recent.length}<span class="pm-head-hint">Click to paste</span>{/if}</div>
      {#if recent.length}
        <ul class="pm-recent-list">
          {#each recent as e (e.id)}
            <li class="pm-recent-item">
              <button class="pm-recent-paste" type="button" role="menuitem" title={recentTip(e.text)} onclick={() => api.pillPaste(e.text)}>
                <span class="pm-recent-text">{lastWords(e.text)}</span>
                <span class="pm-recent-time">{relTime(e.createdAt)}</span>
              </button>
              <button class="pm-copy" class:ok={copiedId === e.id} type="button" title={copiedId === e.id ? "Copied" : "Copy"} aria-label="Copy dictation" onclick={() => copyRecent(e)}>
                {@html copiedId === e.id ? icons.check : icons.copy}
              </button>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="pm-empty">No dictations yet</p>
      {/if}
    </div>
    <div class="pm-sep"></div>
    <div class="pm-switches">
      <button class="pm-row clickable" type="button" role="menuitem" title="Choose input microphone" onclick={() => (menuView = "mic")}>
        <span class="pm-row-ico">{@html icons.mic}</span>
        <span class="pm-row-lbl">Microphone</span>
        <span class="pm-row-val">{device ?? "Windows default"}{device && device === unplugged ? " (disconnected)" : ""}</span>
        <span class="pm-row-chev">{@html icons.chevron}</span>
      </button>
      <div class="pm-row" title="Show spoken words live across Dictate, Edit, and Ask right in the overlay">
        <span class="pm-row-ico">{@html icons.eye}</span>
        <span class="pm-row-lbl">Live preview</span>
        <button
          class="switch"
          class:on={livePreview}
          type="button"
          role="switch"
          aria-checked={livePreview}
          aria-label="Live preview"
          onclick={() => {
            livePreview = !livePreview;
            changeSettings({ livePreview });
          }}><span class="thumb"></span></button
        >
      </div>
      <div class="pm-row" title="Play a chime when recording starts and stops">
        <span class="pm-row-ico">{@html icons.bell}</span>
        <span class="pm-row-lbl">Sounds</span>
        <button
          class="switch"
          class:on={sounds}
          type="button"
          role="switch"
          aria-checked={sounds}
          aria-label="Sounds"
          onclick={() => {
            sounds = !sounds;
            changeSettings({ sounds });
          }}><span class="thumb"></span></button
        >
      </div>
      <div class="pm-row" title="Pause all Vellum keyboard shortcuts">
        <span class="pm-row-ico">{@html icons.pause}</span>
        <span class="pm-row-lbl">Pause shortcuts</span>
        <button
          class="switch"
          class:on={paused}
          type="button"
          role="switch"
          aria-checked={paused}
          aria-label="Pause shortcuts"
          onclick={() => {
            paused = !paused;
            api.setPaused(paused);
          }}><span class="thumb"></span></button
        >
      </div>
    </div>
    <div class="pm-sep"></div>
    <footer class="pm-footer">
      <button class="pm-foot-btn" type="button" role="menuitem" title="Open the Vellum window" onclick={() => api.pillAction("openVellum")}>{@html icons.window}<span>Open Vellum</span></button>
      <button class="pm-foot-btn" type="button" role="menuitem" title="Open Vellum Settings" onclick={() => api.pillAction("openSettings")}>{@html icons.gear}<span>Settings</span></button>
      {#if idleMode !== "never"}
        <button class="pm-foot-btn hide-btn" type="button" role="menuitem" title="Hide the idle pill for 1 hour" onclick={hideForHour}>Hide for 1 hour</button>
      {/if}
    </footer>
  {/if}
{/snippet}

  {#if menuOpen && phase === "idle" && !top}
    <div class="pill-menu" class:closing={surfaceClosing} role="menu" tabindex="-1" aria-label={menuView === "mic" ? "Choose microphone" : "Vellum menu"} bind:this={panelEl}>
      {@render pillMenuBody()}
    </div>
  {:else if answersOpen && phase === "idle"}
    <AnswersPanel
      {answers}
      loading={answersLoading}
      {historyEnabled}
      {paused}
      {askKeys}
      closing={surfaceClosing}
      top={stageTop}
      dock={edgeDock}
      surface={notchSurface}
      pinned={answersPinned}
      stamp={answersStamp}
      {copiedId}
      bind:selectedId={answersSelectedId}
      bind:el={panelEl}
      onclose={() => api.pillMenu(false)}
      onpin={setAnswersPinned}
      onpaste={(text) => api.pillPaste(text)}
      oncopy={copyRecent}
      savedIds={savedNotes}
      onsave={saveNote}
      onopenprivacy={() => api.pillAction("openPrivacy")}
      onopenhistory={() => api.pillAction("openHistory")}
    />
  {:else if showLiveTray && liveText && !top}
    <section
      class="live-tray"
      class:atmospheric={notchSurface === "atmospheric"}
      class:active={liveText.stage !== "done"}
      class:editing={liveText.stage === "editing"}
      aria-live="polite"
      aria-label={liveAriaLabel}
    >
      <div class="lt-head">
        <span class="lt-ico" aria-hidden="true">{@html liveStageIcon}</span>
        <span class="lt-stage">{liveStageLabel}</span>
        {#if liveWords > 0}
          <span class="lt-words num">{liveWords} {liveWords === 1 ? "word" : "words"}</span>
        {/if}
      </div>
      <div class="lt-body" bind:this={liveScroll}>
        <p class="lt-text">
          {#if liveDiff}
            {#each liveDiff as p, idx (idx)}{#if p.isBreak}<br />{:else}{p.spaceBefore ? " " : ""}{#if p.rewritten}<span class="lt-rewritten">{p.text}</span>{:else}{p.text}{/if}{/if}{/each}
          {:else}
            {liveText.text.trim()}
          {/if}{#if liveText.stage !== "done"}<span class="caret" aria-hidden="true"></span>{/if}
        </p>
      </div>
    </section>
  {:else if notice}
    <section class="hide-notice" role="status" bind:this={noticeEl}>
      <span class="glyph-state" aria-hidden="true">{@html icons.info}</span>
      <span class="hide-notice-text"><strong>Pill hidden for 1 hour.</strong> Shortcuts still work.</span>
      <button class="b go" type="button" onclick={undoHide}>Undo</button>
      <button class="b quiet" type="button" aria-label="Dismiss" onclick={() => (notice = false)}>{@html icons.x}</button>
      <i class="hide-life" aria-hidden="true"></i>
    </section>
  {/if}

  {#if edgeDock === "none" && !edgeRestoring && !(phase === "answer" && stageTop)}
  <div class="pill-dock" class:compact={pillStyle !== "dock"} class:notch-top={top && phase !== "answer"}>
    <div class="dock-left">
      {#if showAnswersTrigger}
        <button
          class="ans-trigger"
          class:active={answersOpen}
          type="button"
          aria-expanded={answersOpen}
          aria-label={answersOpen ? "Close assistant answers" : "Open recent assistant answers"}
          title="Recent assistant answers"
          bind:this={ansBtnEl}
          transition:dock
          onclick={toggleAnswers}
          oncontextmenu={toggleAnswers}
        >
          <span class="ans-lead" aria-hidden="true"><ActionGlyph action="ask" size={13} /></span>
          <span class="ans-label">Answers</span>
        </button>
      {/if}
    </div>
    <div
      class="pill-wrap"
      class:notch-top={top && phase !== "answer"}
      class:notch-expanded={top && (showLiveTray || topMenuOpen) && phase !== "answer"}
      class:notch-rest={top && (look === "resting" || look === "hidden") && phase !== "answer"}
      class:style-compact={pillStyle === "compact"}
      class:style-minimal={pillStyle === "minimal"}
      class:hidden={look === "hidden"}
    >
      {#if top && phase !== "answer" && look !== "hidden"}
        <svg class="pill-ear left" viewBox="0 0 18 18" aria-hidden="true">
          <path class="ear-fill" d="M 0 0 A 18 18 0 0 1 18 18 L 18 0 Z" />
        </svg>
        <svg class="pill-ear right" viewBox="0 0 18 18" aria-hidden="true">
          <path class="ear-fill" d="M 0 0 A 18 18 0 0 1 18 18 L 18 0 Z" />
        </svg>
      {/if}
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <div
        class="pill {look} style-{pillStyle}"
        class:notch-top={top && phase !== "answer"}
        class:with-live={top && showLiveTray && phase !== "answer"}
        class:with-menu={topMenuOpen}
        class:atmospheric={notchSurface === "atmospheric"}
        class:processing={phase === "processing"}
        class:listening={phase === "listening"}
        class:paused={paused && look === "resting"}
        role={look === "ready" || look === "resting" || look === "menu" ? "button" : undefined}
        aria-label={look === "ready" || look === "resting" || look === "menu"
          ? paused
            ? "Vellum pill. Shortcuts paused. Click to open menu"
            : `Vellum pill. Hold ${keys.dictate.join("+")} to dictate, or click to open menu`
          : undefined}
        aria-hidden={look === "hidden"}
        bind:this={pillEl}
        onclick={(e) => (look === "ready" || look === "resting" || look === "menu") && togglePill(e)}
        oncontextmenu={(e) => (look === "ready" || look === "resting" || look === "menu") && togglePill(e)}
        onkeydown={() => {}}
      >
      <div class="pill-row">
      {#if look === "resting"}
        {#if pillStyle === "minimal"}
          <span class="min-bar" class:paused aria-hidden="true"></span>
        {:else if top}
          <span class="notch-dots" aria-hidden="true">
            {#if paused}
              <i class="pbar"></i><i class="pbar"></i>
            {:else}
              <i></i><i></i><i></i><i></i>
            {/if}
          </span>
        {:else}
          <span class="rest-mark" aria-hidden="true">
            {#if paused}
              <i class="pbar"></i><i class="pbar"></i>
            {:else}
              {#each pillStyle === "compact" ? COMPACT_REEDS : REST_REEDS as h, i (i)}<i class="rbar" style:height="{h}px"></i>{/each}
            {/if}
          </span>
        {/if}
      {:else if look === "ready" || look === "menu"}
        {#if paused}
          <span class="ready-lead paused">{@html icons.pause}</span>
          <span class="ready-hint">Paused</span>
        {:else}
          {#if voiceVisual !== "halftone" || top}
            <VoiceOrb size={19} state="idle" />
          {:else}
            <span class="ready-lead"><ActionGlyph action="dictate" size={13} /></span>
          {/if}
          <span class="ready-hint">{#if top && pillStyle === "dock"}<span>Hold</span>{/if}{@render caps(keys.dictate)}{#if pillStyle === "dock"}<span>{top ? "to speak" : "to dictate"}</span>{/if}</span>
        {/if}
        {#if showInlineAnswersTrigger}
          <span class="notch-div" aria-hidden="true"></span>
          <button
            class="notch-ans-btn"
            class:active={answersOpen}
            type="button"
            aria-expanded={answersOpen}
            aria-label={answersOpen ? "Close assistant answers" : "Open recent assistant answers"}
            title="Recent assistant answers"
            bind:this={ansBtnEl}
            onclick={(e) => {
              e.stopPropagation();
              toggleAnswers(e);
            }}
            oncontextmenu={(e) => {
              e.stopPropagation();
              toggleAnswers(e);
            }}
          >
            <ActionGlyph action="ask" size={12} />
            <span>Answers</span>
          </button>
        {/if}
        <span class="ready-chev" aria-hidden="true">{@html icons.chevron}</span>
      {:else if phase === "listening" || phase === "processing"}
        {#if voiceVisual === "halftone"}
          <span class="lead" class:lock={st?.handsFree}>
            {#if phase === "processing"}<Mark size={18} mode="loop" />{:else if st?.handsFree}{@html icons.lock}{:else}<ActionGlyph action={st?.mode === "command" ? "edit" : st?.mode === "ask" ? "ask" : "dictate"} size={15} />{/if}
          </span>
          <span class="wave" aria-hidden="true"><b style:clip-path={outline(levels, phase === "processing")}></b></span>
        {:else}
          <span class="orb-slot" class:lock={st?.handsFree && phase === "listening"}>
            {#if st?.handsFree && phase === "listening"}
              <span class="lead lock">{@html icons.lock}</span>
            {:else}
              <VoiceOrb size={21} state={phase === "processing" ? "thinking" : "listening"} level={currentLevel} />
            {/if}
          </span>
          {#if voiceVisual === "bars"}
            <span class="liquid-bars" class:processing={phase === "processing"} aria-hidden="true">
              {#each liquidTaper as weight, i (i)}
                {@const rawL = levels[Math.min(levels.length - 1, Math.floor(((i + 0.5) / LIQUID_BARS) * levels.length))] ?? 0.1}
                {@const sy = phase === "processing" ? 0.091 : Math.min(1, Math.max(0.091, (0.12 + rawL * 0.92) * weight))}
                <i style:transform="scaleY({sy.toFixed(3)})"></i>
              {/each}
            </span>
          {:else}
            <span class="aurora-wave" class:processing={phase === "processing"} aria-hidden="true">
              <svg viewBox="0 0 128 28" preserveAspectRatio="none">
                <defs>
                  <!-- Silk sheets are lit from above: pale at the crest, the main colour through
                       the body, falling to its deep shade underneath. No pearl in the fills, so
                       the overlapping layers stay clear instead of greying. -->
                  <linearGradient id="ov-aw-veil" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0" style:stop-color="var(--live-2, #b4a7ff)" stop-opacity="0.26" />
                    <stop offset="0.5" style:stop-color="var(--live, #8b7af0)" stop-opacity="0.16" />
                    <stop offset="1" style:stop-color="var(--live-deep, #5e4cc7)" stop-opacity="0.04" />
                  </linearGradient>
                  <linearGradient id="ov-aw-fold" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0" style:stop-color="var(--live-pale, #ddd6ff)" stop-opacity="0.38" />
                    <stop offset="0.42" style:stop-color="var(--live-2, #b4a7ff)" stop-opacity="0.15" />
                    <stop offset="1" style:stop-color="var(--live-deep, #5e4cc7)" stop-opacity="0.02" />
                  </linearGradient>
                  <linearGradient id="ov-aw-echo" x1="0" y1="0" x2="1" y2="0">
                    <stop offset="0" style:stop-color="var(--live-2, #b4a7ff)" stop-opacity="0" />
                    <stop offset="0.16" style:stop-color="var(--live-2, #b4a7ff)" stop-opacity="0.44" />
                    <stop offset="0.5" style:stop-color="var(--live-pale, #ddd6ff)" stop-opacity="0.52" />
                    <stop offset="0.84" style:stop-color="var(--live, #8b7af0)" stop-opacity="0.4" />
                    <stop offset="1" style:stop-color="var(--live, #8b7af0)" stop-opacity="0" />
                  </linearGradient>
                  <linearGradient id="ov-aw-spine" x1="0" y1="0" x2="1" y2="0">
                    <stop offset="0" stop-color="#ffffff" stop-opacity="0" />
                    <stop offset="0.1" style:stop-color="var(--live-pale, #ddd6ff)" stop-opacity="0.5" />
                    <stop offset="0.3" stop-color="#ffffff" stop-opacity="0.9" />
                    <stop offset="0.5" stop-color="#fff8ec" stop-opacity="1" />
                    <stop offset="0.7" stop-color="#ffffff" stop-opacity="0.9" />
                    <stop offset="0.9" style:stop-color="var(--live-pale, #ddd6ff)" stop-opacity="0.5" />
                    <stop offset="1" stop-color="#ffffff" stop-opacity="0" />
                  </linearGradient>
                  <linearGradient id="ov-aw-glint" x1="0" y1="0" x2="1" y2="0">
                    <stop offset="0.26" stop-color="#ffffff" stop-opacity="0" />
                    <stop offset="0.5" stop-color="#fffdf6" stop-opacity="0.9" />
                    <stop offset="0.74" stop-color="#ffffff" stop-opacity="0" />
                  </linearGradient>
                </defs>
                <path class="aw-veil" style:d={silk.veil} fill="url(#ov-aw-veil)" />
                <path class="aw-fold" style:d={silk.fold} fill="url(#ov-aw-fold)" />
                <path class="aw-echo" style:d={silk.echo} stroke="url(#ov-aw-echo)" />
                <path class="aw-front" style:d={silk.crest} stroke="url(#ov-aw-spine)" />
                <path class="aw-glint" style:d={silk.crest} stroke="url(#ov-aw-glint)" transform="translate(0 -0.5)" />
              </svg>
            </span>
          {/if}
        {/if}
        <span class="label">{phase === "processing" ? (st?.mode === "ask" ? "Thinking" : "Writing") : modeLabel(st?.mode ?? "")}</span>
        {#if look === "handsfree"}
          <span class="hf-sep" aria-hidden="true"></span>
          <span class="hf-controls">
            <button class="hf-btn cancel" type="button" title="Cancel · Esc" aria-label="Cancel recording" onclick={() => api.pillAction("cancel")}>{@html icons.x}</button>
            <button class="hf-btn finish" type="button" title="Finish · {keys.dictate.join('+')}" aria-label="Finish recording" onclick={() => api.pillAction("finish")}>{@html icons.check}</button>
          </span>
        {/if}
      {:else if phase === "done"}
        {#if top && showLiveTray && liveText}
          <VoiceOrb size={19} state="idle" />
          <span class="bezel-title">{liveMode === "command" ? "Edit" : "Dictation"}</span>
          {#if st?.ms}<span class="label num">{(st.ms / 1000).toFixed(2)} s</span>{/if}
        {:else}
          <span class="glyph-state good" aria-hidden="true">{@html icons.check}</span>
          <span class="label">Inserted{#if st?.ms}&nbsp;<span class="num">{(st.ms / 1000).toFixed(2)} s</span>{/if}</span>
        {/if}
      {:else if phase === "cancelled"}
        <span class="glyph-state" aria-hidden="true">{@html icons.x}</span>
        <span class="label">{st?.message || "Canceled"}</span>
      {/if}
      </div>
      {#if topMenuOpen}
        <div
          class="pill-menu in-notch"
          class:atmospheric={notchSurface === "atmospheric"}
          class:closing={surfaceClosing}
          role="menu"
          tabindex="-1"
          aria-label={menuView === "mic" ? "Choose microphone" : "Vellum menu"}
          bind:this={panelEl}
        >
          {@render pillMenuBody()}
        </div>
      {:else if top && showLiveTray && liveText && phase !== "answer"}
        <div
          class="notch-live-inner"
          class:atmospheric={notchSurface === "atmospheric"}
          class:active={liveText.stage !== "done"}
          class:editing={liveText.stage === "editing"}
          aria-live="polite"
          aria-label={liveAriaLabel}
        >
          <div class="lt-head">
            <span class="lt-ico" aria-hidden="true">{@html liveStageIcon}</span>
            <span class="lt-stage">{liveStageLabel}</span>
            {#if liveWords > 0}
              <span class="lt-words num">{liveWords} {liveWords === 1 ? "word" : "words"}</span>
            {/if}
          </div>
          <div class="lt-body" bind:this={liveScroll}>
            <p class="lt-text">
              {#if liveDiff}
                {#each liveDiff as p, idx (idx)}{#if p.isBreak}<br />{:else}{p.spaceBefore ? " " : ""}{#if p.rewritten}<span class="lt-rewritten">{p.text}</span>{:else}{p.text}{/if}{/if}{/each}
              {:else}
                {liveText.text.trim()}
              {/if}{#if liveText.stage !== "done"}<span class="caret" aria-hidden="true"></span>{/if}
            </p>
          </div>
        </div>
      {/if}
      </div>
    </div>
  </div>
  {/if}
</div>

<style>
  :global(html),
  :global(body) {
    background: transparent !important;
    overflow: hidden;
    margin: 0;
    -webkit-font-smoothing: antialiased;
  }
  .stage {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding: 12px 12px 10px;
  }
  .stage.top .pill-dock {
    align-items: start;
  }
  .stage.top {
    flex-direction: column-reverse;
    justify-content: flex-end;
    padding: 0 22px 12px;
  }
  .stage.edge-left {
    align-items: flex-start;
    justify-content: center;
    padding: 12px 12px 12px 0;
  }
  .stage.edge-right {
    align-items: flex-end;
    justify-content: center;
    padding: 12px 0 12px 12px;
  }

  /* Twin companion dock: keeps the main pill mathematically centred in every state while letting
     the Answers companion capsule emerge 6px to its left when approached or open. */
  .pill-dock {
    width: 100%;
    display: grid;
    grid-template-columns: minmax(max-content, 1fr) auto 1fr;
    /* Edge-anchored, not centred: the 34px companion arriving beside the 14px resting pill would
       otherwise grow the row and lift the pill's centre 10px before it starts to open. */
    align-items: end;
    gap: 6px;
    pointer-events: none;
  }
  .pill-dock.notch-top {
    display: flex;
    align-items: flex-start;
    justify-content: center;
    gap: 0;
  }
  .pill-dock.notch-top .dock-left {
    display: none;
  }
  .dock-left {
    display: flex;
    justify-content: flex-end;
    align-items: center;
  }
  .pill-wrap {
    position: relative;
    justify-self: center;
    display: flex;
    align-items: center;
    justify-content: center;
    pointer-events: none;
  }
  .pill-wrap > .pill,
  .ans-trigger {
    pointer-events: auto;
  }
  /* Concave macOS top-bezel shoulders on the top-anchored dictation notch: fixed 18×18 SVG scaled
     purely on the compositor via transform (zero layout reflow) so every state has tangent-matched
     shoulders with zero overhang fangs. */
  .pill-wrap.notch-top {
    --ear-s: 0.833;
  }
  .pill-wrap.notch-top.notch-expanded {
    --ear-s: 1;
  }
  .pill-wrap.notch-top.notch-rest {
    --ear-s: 0.556;
  }
  .pill-wrap.notch-top.notch-rest.style-compact {
    --ear-s: 0.389;
  }
  .pill-wrap.notch-top.notch-rest.style-minimal {
    --ear-s: 0.222;
  }
  .pill-ear {
    position: absolute;
    top: 0;
    width: 18px;
    height: 18px;
    pointer-events: none;
    overflow: visible;
    transition:
      transform 540ms cubic-bezier(0.16, 1, 0.3, 1),
      opacity 340ms var(--ease-std);
  }
  .pill-ear .ear-fill {
    fill: #000000;
  }
  .pill-ear.left {
    left: -17.5px;
    transform-origin: top right;
    transform: scale(var(--ear-s, 0.833));
  }
  .pill-ear.right {
    right: -17.5px;
    transform-origin: top left;
    transform: scale(calc(var(--ear-s, 0.833) * -1), var(--ear-s, 0.833));
  }
  .pill-wrap.hidden .pill-ear {
    opacity: 0;
  }
  /* Integrated Answers trigger inside the pure-black top hardware notch (zero ear collision). */
  .notch-div {
    width: 1px;
    height: 14px;
    flex: none;
    background: rgb(255 255 255 / 0.14);
    margin: 0 1px;
  }
  .notch-ans-btn {
    appearance: none;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 8px 0 6px;
    border: 0;
    border-radius: var(--r-pill);
    background: rgb(255 255 255 / 0.08);
    box-shadow: inset 0 0 0 1px rgb(255 255 255 / 0.09);
    color: rgb(244 244 246 / 0.86);
    font: 500 11.5px/1 var(--face-ui);
    letter-spacing: -0.005em;
    cursor: pointer;
    white-space: nowrap;
    transition:
      background-color var(--dur-fast) var(--ease-std),
      box-shadow var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .notch-ans-btn:hover,
  .notch-ans-btn.active {
    background: rgb(255 255 255 / 0.16);
    box-shadow: inset 0 0 0 1px rgb(255 255 255 / 0.18);
    color: #ffffff;
  }
  .bezel-title {
    color: var(--text);
    font: 600 12.5px/1 var(--face-ui);
    letter-spacing: -0.008em;
  }
  /* Answers companion capsule: matches the ready pill's 34px obsidian machining, dual-contrast
     rim and 24px neutral glyph well, unfolding quietly out to the left of the pill on approach. */
  .ans-trigger {
    appearance: none;
    height: 34px;
    padding: 0 11px 0 5px;
    border: 0;
    border-radius: var(--r-pill);
    background: linear-gradient(180deg, rgb(255 255 255 / 0.05), rgb(255 255 255 / 0)) #09090b;
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.16),
      inset 0 1px 0 rgb(255 255 255 / 0.1),
      0 0 0 1px rgb(0 0 0 / 0.6),
      0 10px 28px -6px rgb(0 0 0 / 0.86),
      0 2px 6px rgb(0 0 0 / 0.45);
    color: var(--text-2);
    font: 500 12px/1 var(--face-ui);
    letter-spacing: -0.005em;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    white-space: nowrap;
    transition:
      background-color 280ms var(--ease-std),
      box-shadow 360ms cubic-bezier(0.16, 1, 0.3, 1),
      color 260ms var(--ease-std),
      transform 340ms cubic-bezier(0.16, 1, 0.3, 1);
  }
  .ans-trigger:hover {
    color: var(--text);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.24),
      inset 0 1px 0 rgb(255 255 255 / 0.12),
      0 0 0 1px rgb(0 0 0 / 0.65),
      0 12px 32px -6px rgb(0 0 0 / 0.9),
      0 2px 6px rgb(0 0 0 / 0.5);
  }
  .ans-trigger:active {
    transform: translateY(0.5px);
  }
  .ans-trigger.active {
    /* The same translucent sheen over a lighter fill: only the colour underneath changes, so it
       still eases instead of the gradient swapping in one frame. */
    background: linear-gradient(180deg, rgb(255 255 255 / 0.05), rgb(255 255 255 / 0)) #121216;
    color: var(--text);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.24),
      inset 0 1px 0 rgb(255 255 255 / 0.12),
      0 0 0 1px rgb(0 0 0 / 0.62),
      0 8px 24px -6px rgb(0 0 0 / 0.85);
  }
  .ans-lead {
    width: 24px;
    height: 24px;
    flex: none;
    display: grid;
    place-items: center;
    border-radius: var(--r-pill);
    background: #131317;
    box-shadow: inset 0 0 0 1px rgb(255 255 255 / 0.1);
    color: #dcdce2;
    transition:
      color var(--dur-fast) var(--ease-std),
      box-shadow var(--dur-fast) var(--ease-std);
  }
  .ans-trigger:hover .ans-lead,
  .ans-trigger.active .ans-lead {
    color: #ffffff;
    box-shadow: inset 0 0 0 1px rgb(255 255 255 / 0.18);
  }
  .pill-dock.compact .ans-trigger {
    height: 30px;
    padding: 0 10px 0 4px;
    gap: 5px;
    font-size: 11.5px;
  }
  .pill-dock.compact .ans-lead {
    width: 22px;
    height: 22px;
  }
  .ans-label {
    padding-right: 1px;
  }
  /* ---------- the pill ----------
     Studio hardware over any app: pure obsidian, a crisp hairline rim, a lip of light along the
     top and a tight contact shadow. No glow and no haze in any state. */
  .pill {
    interpolate-size: allow-keywords;
    height: 38px;
    min-width: 176px;
    padding: 0 14px 0 8px;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    justify-content: center;
    gap: 0;
    border-radius: var(--r-pill);
    /* The resting capsule's machined fill in every state, so the material never changes as the
       pill opens, listens or folds; only its size does. A solid colour sits under the gradient. */
    background: linear-gradient(180deg, rgb(255 255 255 / 0.05), rgb(255 255 255 / 0)) #09090b;
    box-shadow:
      0 0 0 1px rgb(255 255 255 / 0.13),
      inset 0 1px 0 rgb(255 255 255 / 0.08),
      0 12px 32px -6px rgb(0 0 0 / 0.88);
    color: var(--text);
    font: 500 12.5px/1 var(--face-ui);
    letter-spacing: -0.005em;
    transition:
      min-width 420ms cubic-bezier(0.16, 1, 0.3, 1),
      width 420ms cubic-bezier(0.16, 1, 0.3, 1),
      height 420ms cubic-bezier(0.16, 1, 0.3, 1),
      padding 420ms cubic-bezier(0.16, 1, 0.3, 1),
      border-radius 400ms cubic-bezier(0.16, 1, 0.3, 1),
      opacity 280ms var(--ease-std),
      transform 420ms cubic-bezier(0.16, 1, 0.3, 1),
      background-color 280ms var(--ease-std),
      box-shadow 340ms var(--ease-std);
    overflow: hidden;
    white-space: nowrap;
  }
  .pill-row {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    min-height: 100%;
    width: 100%;
  }
  .pill.resting .pill-row,
  .pill.hidden .pill-row {
    gap: 0;
  }
  .pill.ready .pill-row,
  .pill.menu .pill-row {
    gap: 7px;
  }
  .pill.style-compact.ready .pill-row,
  .pill.style-compact.menu .pill-row,
  .pill.style-minimal.ready .pill-row,
  .pill.style-minimal.menu .pill-row {
    gap: 6px;
  }
  .pill.style-compact.listening .pill-row,
  .pill.style-compact.processing .pill-row,
  .pill.style-compact.handsfree .pill-row,
  .pill.style-minimal.listening .pill-row,
  .pill.style-minimal.processing .pill-row,
  .pill.style-minimal.handsfree .pill-row,
  .pill.done .pill-row,
  .pill.cancelled .pill-row {
    gap: 8px;
  }
  .pill.handsfree .pill-row {
    gap: 9px;
  }
  /* Resting: the live dictation pill folded down to rest. 58x14 machined obsidian holding seven
     still 2px reeds (matching the live wave's reed pitch). Dual-contrast edge (inset pearl rim +
     top bevel + outer dark keyline) reads crisply over both light documents and dark taskbars,
     with zero idle animation and zero added colour. */
  .pill.resting,
  .pill.hidden {
    min-width: 58px;
    width: 58px;
    height: 14px;
    padding: 0;
    gap: 0;
    justify-content: center;
    opacity: 1;
    cursor: pointer;
    /* A solid fill under the gradient: without it the shorthand leaves background-color
       transparent, and leaving rest would fade the fill in, the pill see-through meanwhile. */
    background: linear-gradient(180deg, rgb(255 255 255 / 0.05), rgb(255 255 255 / 0)) #09090b;
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.22),
      inset 0 1px 0 rgb(255 255 255 / 0.16),
      0 0 0 1px rgb(0 0 0 / 0.65),
      0 4px 12px -2px rgb(0 0 0 / 0.58),
      0 1px 3px rgb(0 0 0 / 0.42);
  }
  /* The morph between resting, ready and menu: one unhurried liquid exponential curve across size,
     padding, corner radius, rim and shadow (locked with .pill-ear at 540ms), so hovering and
     unhovering the notch or dock feels seamless and silky with zero snap or bounce. */
  .pill.resting,
  .pill.hidden,
  .pill.ready,
  .pill.menu {
    --morph: cubic-bezier(0.16, 1, 0.3, 1);
    transition:
      min-width 540ms var(--morph),
      width 540ms var(--morph),
      height 540ms var(--morph),
      padding 540ms var(--morph),
      gap 540ms var(--morph),
      border-radius 540ms var(--morph),
      opacity 360ms var(--ease-std),
      transform 540ms var(--morph),
      background-color 360ms var(--ease-std),
      box-shadow 540ms var(--morph);
  }
  .pill.resting.paused {
    box-shadow:
      inset 0 0 0 1px rgb(var(--warn-rgb) / 0.46),
      inset 0 1px 0 rgb(var(--warn-rgb) / 0.22),
      0 0 0 1px rgb(0 0 0 / 0.68),
      0 4px 12px -2px rgb(0 0 0 / 0.58),
      0 1px 3px rgb(0 0 0 / 0.42);
  }
  /* Compact pill style: tighter footprint at rest, ready and live. */
  .pill.style-compact.resting,
  .pill.style-compact.hidden {
    min-width: 44px;
    width: 44px;
    height: 12px;
  }
  .pill.style-compact.ready,
  .pill.style-compact.menu {
    height: 30px;
    padding: 0 8px 0 4px;
    gap: 6px;
  }
  .pill.style-compact.ready .ready-lead,
  .pill.style-compact.menu .ready-lead {
    width: 22px;
    height: 22px;
  }
  .pill.style-compact.listening,
  .pill.style-compact.processing,
  .pill.style-compact.handsfree {
    height: 34px;
    min-width: 152px;
    padding: 0 12px 0 5px;
    gap: 8px;
  }
  .pill.style-compact.listening .lead,
  .pill.style-compact.processing .lead,
  .pill.style-compact.handsfree .lead {
    width: 24px;
    height: 24px;
  }
  .pill.style-compact .wave {
    width: 102px;
  }
  .pill.style-compact .aurora-wave {
    width: 104px;
  }
  .pill.style-compact .liquid-bars {
    width: 98px;
  }
  /* Minimal pill style: whisper-thin obsidian bar at rest, unfolding smoothly on hover or dictation. */
  .pill.style-minimal.resting,
  .pill.style-minimal.hidden {
    min-width: 40px;
    width: 40px;
    height: 6px;
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.34),
      0 0 0 1px rgb(0 0 0 / 0.7),
      0 2px 8px -1px rgb(0 0 0 / 0.6);
  }
  .pill.style-minimal.ready,
  .pill.style-minimal.menu {
    height: 30px;
    padding: 0 8px 0 4px;
    gap: 6px;
  }
  .pill.style-minimal.ready .ready-lead,
  .pill.style-minimal.menu .ready-lead {
    width: 22px;
    height: 22px;
  }
  .pill.style-minimal.listening,
  .pill.style-minimal.processing,
  .pill.style-minimal.handsfree {
    height: 34px;
    min-width: 148px;
    padding: 0 12px 0 5px;
    gap: 8px;
  }
  .pill.style-minimal.listening .lead,
  .pill.style-minimal.processing .lead,
  .pill.style-minimal.handsfree .lead {
    width: 24px;
    height: 24px;
  }
  .pill.style-minimal .wave {
    width: 98px;
  }
  .pill.style-minimal .aurora-wave {
    width: 98px;
  }
  .pill.style-minimal .liquid-bars {
    width: 94px;
  }
  .min-bar {
    display: block;
    width: 18px;
    height: 2px;
    border-radius: 1px;
    background: rgb(244 244 246 / 0.56);
    animation: fade-in 340ms var(--ease-out) 130ms backwards;
  }
  .min-bar.paused {
    background: var(--warn);
  }
  .rest-mark {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 2px;
    /* Folding back: the reeds settle in smoothly as the capsule closes around them, not before. */
    animation: fade-in 340ms var(--ease-out) 140ms backwards;
  }
  .rbar {
    display: block;
    width: 2px;
    border-radius: 1px;
    background: rgb(244 244 246 / 0.42);
  }
  .rbar:nth-child(2),
  .rbar:nth-child(6) {
    background: rgb(244 244 246 / 0.62);
  }
  .rbar:nth-child(3),
  .rbar:nth-child(5) {
    background: rgb(244 244 246 / 0.5);
  }
  .rbar:nth-child(4) {
    background: rgb(244 244 246 / 0.84);
  }
  .pbar {
    display: block;
    width: 2px;
    height: 6px;
    border-radius: 1px;
    background: var(--warn);
  }
  .pbar + .pbar {
    margin-left: 1px;
  }
  .pill.hidden {
    opacity: 0;
    transform: translateY(8px) scale(0.92);
    cursor: default;
    pointer-events: none;
  }
  /* Top-anchored pure jet-black (#000000) hardware notch: seamless against y = 0 with sweeping
     18px concave shoulders, minimal resting dots, pill keycaps on hover, and unified expanded card
     housing while live dictation preview streams. */
  .notch-dots {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    animation: fade-in 340ms var(--ease-out) 140ms backwards;
  }
  .notch-dots i:not(.pbar) {
    display: block;
    width: 3px;
    height: 3px;
    border-radius: 50%;
    background: rgb(255 255 255 / 0.46);
  }
  .pill.notch-top {
    border-radius: 0 0 18px 18px;
    background: #000000;
    box-shadow:
      0 12px 32px -6px rgb(0 0 0 / 0.72),
      0 3px 10px -2px rgb(0 0 0 / 0.48);
  }
  .pill.notch-top.resting,
  .pill.notch-top.hidden {
    min-width: 112px;
    width: 112px;
    height: 20px;
    border-radius: 0 0 12px 12px;
    background: #000000;
    box-shadow: 0 1px 4px rgb(0 0 0 / 0.28);
  }
  .pill.notch-top.resting.paused {
    box-shadow:
      inset 0 -1.5px 0 rgb(var(--warn-rgb) / 0.52),
      0 1px 4px rgb(0 0 0 / 0.28);
  }
  .pill.notch-top.style-compact.resting,
  .pill.notch-top.style-compact.hidden {
    min-width: 84px;
    width: 84px;
    height: 15px;
    border-radius: 0 0 10px 10px;
  }
  .pill.notch-top.style-minimal.resting,
  .pill.notch-top.style-minimal.hidden {
    min-width: 62px;
    width: 62px;
    height: 8px;
    border-radius: 0 0 6px 6px;
    box-shadow: none;
  }
  .pill.notch-top.hidden {
    transform: translateY(-6px) scale(0.94);
  }
  .pill.notch-top.ready,
  .pill.notch-top.menu {
    height: 38px;
    padding: 0 14px 0 11px;
    border-radius: 0 0 18px 18px;
    background: #000000;
    box-shadow:
      0 14px 36px -6px rgb(0 0 0 / 0.76),
      0 4px 12px -2px rgb(0 0 0 / 0.48);
  }
  .pill.notch-top.ready:hover,
  .pill.notch-top.menu {
    background: #000000;
    box-shadow:
      0 16px 40px -6px rgb(0 0 0 / 0.82),
      0 4px 14px -2px rgb(0 0 0 / 0.54);
  }
  .pill.notch-top.ready:active {
    transform: none;
  }
  .pill.notch-top .ready-hint {
    color: rgb(255 255 255 / 0.62);
    gap: 6px;
  }
  .pill.notch-top .kc {
    height: 22px;
    min-width: 24px;
    padding: 0 8px;
    border-radius: 8px;
    background: rgb(255 255 255 / 0.11);
    border: 1px solid rgb(255 255 255 / 0.1);
    box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.08);
    color: #f4f4f6;
    font: 600 10.5px/1 var(--face-ui);
  }
  .pill.notch-top.listening,
  .pill.notch-top.handsfree {
    height: 40px;
    padding: 0 16px 0 11px;
    border-radius: 0 0 19px 19px;
    background: #000000;
    box-shadow:
      0 14px 36px -6px rgb(0 0 0 / 0.84),
      0 6px 18px -10px rgb(var(--live-rgb) / 0.05);
  }
  .pill.notch-top.processing {
    height: 40px;
    padding: 0 16px 0 11px;
    border-radius: 0 0 19px 19px;
    background: #000000;
    box-shadow:
      0 14px 36px -6px rgb(0 0 0 / 0.82),
      0 4px 16px -10px rgb(255 255 255 / 0.1);
  }
  .pill.notch-top.done,
  .pill.notch-top.cancelled {
    height: 36px;
    padding: 0 15px;
    border-radius: 0 0 17px 17px;
    background: #000000;
  }
  .pill.notch-top.with-live,
  .pill.notch-top.with-menu {
    box-sizing: border-box;
    width: 452px;
    max-width: calc(100vw - 44px);
    height: auto;
    padding: 0 10px 10px;
    border-radius: 0 0 26px 26px;
    background: #000000;
    box-shadow:
      0 22px 50px -12px rgb(0 0 0 / 0.88),
      0 6px 18px -6px rgb(0 0 0 / 0.54);
  }
  .pill.notch-top.with-live .pill-row,
  .pill.notch-top.with-menu .pill-row {
    height: 38px;
    min-height: 38px;
    padding: 0 4px;
    justify-content: flex-start;
  }
  .pill.notch-top.with-live .label {
    margin-left: auto;
  }
  .pill.notch-top.with-menu .ready-chev {
    margin-left: auto;
  }
  .pill.notch-top.with-menu .notch-div {
    margin-left: auto;
  }
  .pill.notch-top.with-menu .notch-div + .notch-ans-btn + .ready-chev {
    margin-left: 2px;
  }
  .notch-live-inner {
    width: 100%;
    border-radius: 17px;
    background: #09090c;
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.085),
      inset 0 1px 0 rgb(255 255 255 / 0.09);
    overflow: hidden;
    white-space: normal;
    transform-origin: top center;
    animation: notch-inner-in 380ms cubic-bezier(0.16, 1, 0.3, 1) backwards;
  }
  .notch-live-inner.atmospheric {
    background:
      radial-gradient(110% 54% at 50% 118%, rgb(var(--live-rgb) / 0.065) 0%, rgb(var(--live-deep-rgb) / 0.025) 46%, transparent 72%),
      linear-gradient(180deg, #0c0c0f 0%, #09090c 60%, #07070a 100%);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.085),
      inset 0 1px 0 rgb(255 255 255 / 0.09),
      inset 0 -1px 0 rgb(var(--live-2-rgb) / 0.06);
  }
  .notch-live-inner.atmospheric.active {
    background:
      radial-gradient(115% 60% at 50% 116%, rgb(var(--live-rgb) / 0.1) 0%, rgb(var(--live-deep-rgb) / 0.04) 46%, transparent 74%),
      linear-gradient(180deg, #0c0c0f 0%, #09090c 58%, #07070a 100%);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.09),
      inset 0 1px 0 rgb(255 255 255 / 0.1),
      inset 0 -1px 0 rgb(var(--live-2-rgb) / 0.1);
  }
  .notch-live-inner.active .lt-ico {
    color: var(--live-2);
  }
  .notch-live-inner.editing .lt-stage {
    color: var(--live-pale);
  }
  @keyframes notch-inner-in {
    from {
      opacity: 0;
      transform: translateY(-6px) scale(0.975);
    }
  }

  /* ---------- live dictation & live editing preview tray (bottom pill) ----------
     Expands smoothly above the floating pill when Live dictation preview is enabled. */
  .live-tray {
    flex: none;
    width: 444px;
    max-width: calc(100vw - 24px);
    border-radius: 17px;
    background: linear-gradient(180deg, #0e0e12 0%, #08080b 100%);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.12),
      inset 0 1px 0 rgb(255 255 255 / 0.08),
      0 0 0 1px rgb(0 0 0 / 0.68),
      0 18px 44px -10px rgb(0 0 0 / 0.86);
    color: var(--text);
    overflow: hidden;
    pointer-events: none;
    animation: live-tray-in 360ms cubic-bezier(0.16, 1, 0.3, 1) backwards;
    transition: box-shadow 320ms var(--ease-std);
  }
  .live-tray.atmospheric {
    background:
      radial-gradient(110% 54% at 50% 118%, rgb(var(--live-rgb) / 0.065) 0%, rgb(var(--live-deep-rgb) / 0.025) 46%, transparent 72%),
      linear-gradient(180deg, #0c0c0f 0%, #09090c 60%, #07070a 100%);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.12),
      inset 0 1px 0 rgb(255 255 255 / 0.09),
      inset 0 -1px 0 rgb(var(--live-2-rgb) / 0.06),
      0 0 0 1px rgb(0 0 0 / 0.68),
      0 18px 44px -10px rgb(0 0 0 / 0.86);
  }
  .live-tray.active {
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.13),
      inset 0 1px 0 rgb(255 255 255 / 0.1),
      0 0 0 1px rgb(0 0 0 / 0.72),
      0 18px 44px -10px rgb(0 0 0 / 0.9);
  }
  .live-tray.atmospheric.active {
    background:
      radial-gradient(115% 60% at 50% 116%, rgb(var(--live-rgb) / 0.1) 0%, rgb(var(--live-deep-rgb) / 0.04) 46%, transparent 74%),
      linear-gradient(180deg, #0c0c0f 0%, #09090c 58%, #07070a 100%);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.13),
      inset 0 1px 0 rgb(255 255 255 / 0.1),
      inset 0 -1px 0 rgb(var(--live-2-rgb) / 0.1),
      0 0 0 1px rgb(0 0 0 / 0.72),
      0 18px 44px -10px rgb(0 0 0 / 0.9);
  }
  @keyframes live-tray-in {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.975);
    }
  }
  .lt-head {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 14px;
    border-bottom: 1px solid var(--border-subtle);
    background: linear-gradient(180deg, rgb(255 255 255 / 0.045), rgb(255 255 255 / 0.01));
    font: 550 11px/1 var(--face-ui);
    color: var(--text-3);
  }
  .lt-ico {
    display: grid;
    place-items: center;
    width: 13px;
    height: 13px;
    flex: none;
    color: var(--text-2);
  }
  .live-tray.active .lt-ico {
    color: var(--live-2);
  }
  .lt-ico :global(svg) {
    width: 12px;
    height: 12px;
  }
  .lt-stage {
    color: var(--text-2);
    letter-spacing: 0.005em;
  }
  .live-tray.editing .lt-stage {
    color: var(--live-pale);
  }
  .lt-words {
    margin-left: auto;
    font: 500 10.5px/1 var(--face-ui);
    color: var(--text-3);
  }
  .lt-body {
    max-height: 112px;
    overflow-y: auto;
    padding: 10px 14px 12px;
    scrollbar-width: none;
    mask-image: linear-gradient(180deg, transparent 0, #000 8px, #000 100%);
    -webkit-mask-image: linear-gradient(180deg, transparent 0, #000 8px, #000 100%);
  }
  .lt-body::-webkit-scrollbar {
    display: none;
  }
  .lt-text {
    margin: 0;
    font: 400 14.5px/1.52 var(--face-book);
    font-optical-sizing: auto;
    color: rgb(244 244 246 / 0.94);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .lt-rewritten {
    color: var(--live-pale);
    background: rgb(var(--live-rgb) / 0.14);
    border-radius: 3px;
    padding: 0 2px;
  }
  /* Ready: the pointer came near. A 34px pill that teaches the shortcut; a click opens the menu.
     It keeps the same height while the menu is open, so nothing jumps. */
  .pill.ready,
  .pill.menu {
    min-width: 0;
    height: 34px;
    padding: 0 10px 0 5px;
    gap: 7px;
    /* Centred while the capsule widens, so its contents reveal evenly from the middle. */
    justify-content: center;
    cursor: pointer;
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.16),
      inset 0 1px 0 rgb(255 255 255 / 0.1),
      0 0 0 1px rgb(0 0 0 / 0.6),
      0 10px 28px -6px rgb(0 0 0 / 0.86),
      0 2px 6px rgb(0 0 0 / 0.45);
  }
  .pill.ready:hover {
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.24),
      inset 0 1px 0 rgb(255 255 255 / 0.12),
      0 0 0 1px rgb(0 0 0 / 0.65),
      0 12px 32px -6px rgb(0 0 0 / 0.9),
      0 2px 6px rgb(0 0 0 / 0.5);
  }
  .pill.ready:active {
    transform: translateY(0.5px);
  }
  .pill.menu {
    /* The same translucent sheen over a lighter fill: only the colour underneath changes, so it
       still eases instead of the gradient swapping in one frame. */
    background: linear-gradient(180deg, rgb(255 255 255 / 0.05), rgb(255 255 255 / 0)) #121216;
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.2),
      inset 0 1px 0 rgb(255 255 255 / 0.1),
      0 0 0 1px rgb(0 0 0 / 0.62),
      0 8px 24px -6px rgb(0 0 0 / 0.85);
  }
  .ready-lead,
  .ready-hint,
  .ready-chev {
    /* The contents fade up softly once the capsule has opened enough to hold them. */
    animation: fade-in 340ms var(--ease-out) 120ms backwards;
  }
  .ready-lead {
    width: 24px;
    height: 24px;
    flex: none;
    display: grid;
    place-items: center;
    border-radius: var(--r-pill);
    background: #131317;
    box-shadow: inset 0 0 0 1px rgb(255 255 255 / 0.1);
    color: #dcdce2;
  }
  .ready-lead :global(svg) {
    width: 13px;
    height: 13px;
  }
  .ready-lead.paused {
    color: var(--warn);
    box-shadow: inset 0 0 0 1px rgb(var(--warn-rgb) / 0.32);
  }
  .ready-hint {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text-2);
    font: 500 12px/1 var(--face-ui);
  }
  .ready-chev {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    margin-left: 1px;
    color: var(--text-3);
    transform: rotate(-90deg);
    transition:
      transform var(--dur-std) var(--ease-out),
      color var(--dur-fast) var(--ease-std);
  }
  .ready-chev :global(svg) {
    width: 12px;
    height: 12px;
  }
  .pill.ready:hover .ready-chev {
    color: var(--text);
  }
  .pill.menu .ready-chev {
    transform: rotate(90deg);
    color: var(--text);
  }
  /* Keycaps on the ready pill, lit from above like the app's .sm keycaps (20px exact). */
  .kc-row {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .kc {
    box-sizing: border-box;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: 20px;
    min-width: 20px;
    padding: 0 5px 1px;
    border-radius: 5px;
    background: linear-gradient(180deg, #27272d, #1b1b20);
    border: 1px solid rgb(255 255 255 / 0.14);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.1),
      inset 0 -1.5px 0 rgb(0 0 0 / 0.6);
    color: var(--text);
    font: 600 10px/1 var(--face-ui);
    white-space: nowrap;
  }
  .kc .win-glyph {
    width: 9px;
    height: 9px;
  }
  /* A click-started recording: Cancel and Finish after a hairline, so the reading order stays
     badge, voice, word. Finish is pearl (never green); Cancel turns rose only under the pointer. */
  .pill.handsfree {
    padding: 0 6px;
    gap: 9px;
  }
  .hf-sep {
    width: 1px;
    height: 16px;
    flex: none;
    background: var(--border);
    margin: 0 1px;
  }
  .hf-controls {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    animation: settle-in 160ms var(--ease-out) backwards;
  }
  .hf-btn {
    appearance: none;
    width: 26px;
    height: 26px;
    padding: 0;
    border-radius: var(--r-pill);
    display: grid;
    place-items: center;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std),
      transform var(--dur-fast) var(--ease-std);
  }
  .hf-btn :global(svg) {
    width: 13px;
    height: 13px;
  }
  .hf-btn:active {
    transform: scale(0.93);
  }
  .hf-btn.cancel {
    background: rgb(255 255 255 / 0.055);
    border: 1px solid var(--border-control);
    box-shadow: var(--bevel-top);
    color: var(--text-2);
  }
  .hf-btn.cancel:hover {
    background: var(--danger-wash);
    border-color: rgb(var(--danger-rgb) / 0.34);
    color: var(--danger);
    box-shadow: none;
  }
  .hf-btn.finish {
    background: var(--primary-bg);
    border: 1px solid transparent;
    color: var(--text-inv);
    box-shadow: var(--shadow-control);
  }
  .hf-btn.finish:hover {
    background: var(--primary-bg-hover);
  }
  .hf-btn.finish:active {
    background: var(--primary-bg-active);
    box-shadow: none;
  }

  /* ---------- the pill menu ----------
     Opens upward from the pill: 496px, radius 14, the app's menu surface. One 14px inset rail
     (6px section pad + 8px row pad) lines up header, recents, switches, mic list and footer, with
     concentric 8px inner radii. No text inputs: the window never takes focus. */
  .pill-menu {
    flex: none;
    /* Wide enough that each recent dictation reads as two lines of context, not a stub; the
       overlay window is 520px, so this keeps its 12px margins. */
    width: 496px;
    border-radius: 14px;
    background: var(--bg-menu);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.115),
      inset 0 1px 0 rgb(255 255 255 / 0.08),
      0 0 0 1px rgb(0 0 0 / 0.55),
      var(--shadow-dialog);
    color: var(--text);
    overflow: hidden;
    transform-origin: bottom center;
    animation: menu-open 400ms cubic-bezier(0.16, 1, 0.3, 1) backwards;
  }
  .pill-menu.in-notch {
    width: 100%;
    max-height: 374px;
    display: flex;
    flex-direction: column;
    border-radius: 17px;
    background: #09090c;
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.085),
      inset 0 1px 0 rgb(255 255 255 / 0.09);
    white-space: normal;
    cursor: default;
    transform-origin: top center;
    animation: notch-inner-in 420ms cubic-bezier(0.16, 1, 0.3, 1) backwards;
  }
  .pill-menu.in-notch .pm-section {
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .pill-menu.in-notch .pm-recent-list {
    max-height: 174px;
    overflow-y: auto;
    scrollbar-width: none;
  }
  .pill-menu.in-notch .pm-recent-list::-webkit-scrollbar {
    display: none;
  }
  .pill-menu.in-notch.atmospheric {
    background:
      radial-gradient(110% 52% at 50% 118%, rgb(var(--live-rgb) / 0.06) 0%, rgb(var(--live-deep-rgb) / 0.022) 46%, transparent 72%),
      linear-gradient(180deg, #0c0c0f 0%, #09090c 60%, #07070a 100%);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.085),
      inset 0 1px 0 rgb(255 255 255 / 0.09),
      inset 0 -1px 0 rgb(var(--live-2-rgb) / 0.06);
  }
  .pill-menu.in-notch.closing {
    animation: notch-menu-close 320ms cubic-bezier(0.22, 1, 0.36, 1) forwards;
  }
  .pill-menu.in-notch .pm-footer {
    background: rgb(0 0 0 / 0.18);
  }
  .pill-menu.closing {
    pointer-events: none;
    animation: menu-close 320ms cubic-bezier(0.22, 1, 0.36, 1) forwards;
  }
  @keyframes menu-open {
    from {
      opacity: 0;
      transform: translateY(8px) scale(0.97);
    }
  }
  @keyframes menu-close {
    to {
      opacity: 0;
      transform: translateY(5px) scale(0.985);
    }
  }
  @keyframes notch-menu-close {
    to {
      opacity: 0;
      transform: translateY(-6px) scale(0.98);
    }
  }
  .pm-sep {
    height: 1px;
    background: var(--border-subtle);
  }
  .pm-section {
    padding: 8px 6px 5px;
  }
  .pm-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 8px 5px;
  }
  .pm-head-title {
    font: 550 11.5px/1.25 var(--face-ui);
    color: var(--text-2);
    letter-spacing: 0.005em;
  }
  .pm-head-hint {
    font: 450 var(--t-2xs) / 1.25 var(--face-ui);
    color: var(--text-3);
  }
  .pm-recent-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .pm-recent-item {
    display: flex;
    align-items: flex-start;
    border-radius: var(--r-md);
    padding: 5px 4px 5px 8px;
    gap: 6px;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .pm-recent-item:hover {
    background: var(--bg-pressed);
  }
  .pm-recent-paste {
    appearance: none;
    flex: 1;
    min-width: 0;
    padding: 0;
    border: 0;
    background: transparent;
    display: flex;
    align-items: flex-start;
    gap: 12px;
    text-align: left;
    cursor: pointer;
    color: rgb(244 244 246 / 0.86);
    transition: color var(--dur-fast) var(--ease-std);
  }
  .pm-recent-item:hover .pm-recent-paste {
    color: var(--text);
  }
  /* Two lines of the dictation, then an ellipsis; the whole text is in the tooltip. */
  .pm-recent-text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow-wrap: anywhere;
    font: 400 13px/1.42 var(--face-book);
    font-optical-sizing: auto;
  }
  /* Fixed right-aligned tabular column locked to line 1's height, so every dictation wraps to the
     exact same right edge and 1-line and 2-line rows both align cleanly. */
  .pm-recent-time {
    flex: none;
    min-width: 62px;
    text-align: right;
    font: 500 var(--t-2xs) / 18.5px var(--face-ui);
    color: var(--text-3);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .pm-copy {
    appearance: none;
    flex: none;
    width: 22px;
    height: 22px;
    margin-top: -2px;
    padding: 0;
    border: 0;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text-3);
    opacity: 0.55;
    display: grid;
    place-items: center;
    cursor: pointer;
    transition:
      opacity var(--dur-fast) var(--ease-std),
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std),
      transform var(--dur-fast) var(--ease-std);
  }
  .pm-copy :global(svg) {
    width: 13px;
    height: 13px;
  }
  .pm-recent-item:hover .pm-copy,
  .pm-copy:focus-visible,
  .pm-copy.ok {
    opacity: 1;
  }
  .pm-copy:hover {
    background: rgb(255 255 255 / 0.08);
    color: var(--text);
  }
  .pm-copy:active {
    transform: scale(0.93);
  }
  .pm-copy.ok {
    color: var(--ok);
  }
  .pm-empty {
    margin: 0;
    padding: 6px 8px 8px;
    color: var(--text-3);
    font: 450 12px/1.4 var(--face-ui);
    list-style: none;
  }
  .pm-switches {
    padding: 4px 6px;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .pm-row {
    display: flex;
    align-items: center;
    height: 30px;
    padding: 0 8px;
    gap: 9px;
    border-radius: var(--r-md);
    font: 500 12.5px/1 var(--face-ui);
    color: rgb(244 244 246 / 0.88);
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .pm-row.clickable {
    appearance: none;
    width: 100%;
    border: 0;
    background: transparent;
    text-align: left;
    cursor: pointer;
  }
  .pm-row:hover {
    background: var(--bg-pressed);
    color: var(--text);
  }
  .pm-row-ico {
    width: 14px;
    height: 14px;
    flex: none;
    display: grid;
    place-items: center;
    color: var(--text-3);
    transition: color var(--dur-fast) var(--ease-std);
  }
  .pm-row:hover .pm-row-ico,
  .pm-row:hover .pm-row-chev {
    color: var(--text-2);
  }
  .pm-row-ico :global(svg),
  .pm-row-chev :global(svg) {
    width: 14px;
    height: 14px;
  }
  .pm-row-val {
    margin-left: auto;
    min-width: 0;
    max-width: 260px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: 450 12px/1.3 var(--face-ui);
    color: var(--text-3);
    transition: color var(--dur-fast) var(--ease-std);
  }
  .pm-row:hover .pm-row-val {
    color: var(--text-2);
  }
  .pm-row-chev {
    flex: none;
    color: var(--text-3);
    display: grid;
    place-items: center;
    transition: color var(--dur-fast) var(--ease-std);
  }
  /* The app's switch: 34×19, pearl track when on, near-black thumb. */
  .switch {
    margin-left: auto;
    appearance: none;
    position: relative;
    width: 34px;
    height: 19px;
    flex: none;
    padding: 0;
    border-radius: var(--r-soft);
    border: 1px solid rgb(255 255 255 / 0.08);
    background: rgb(255 255 255 / 0.12);
    cursor: pointer;
    transition:
      background var(--dur-std) var(--ease-std),
      border-color var(--dur-std) var(--ease-std);
  }
  .switch:hover {
    background: rgb(255 255 255 / 0.16);
    border-color: rgb(255 255 255 / 0.14);
  }
  .switch .thumb {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 13px;
    height: 13px;
    border-radius: var(--r-soft-md);
    background: var(--text-2);
    box-shadow: 0 1px 1.5px rgb(0 0 0 / 0.4);
    transition:
      translate 150ms var(--ease-snap),
      background var(--dur-std) var(--ease-std);
  }
  .switch.on {
    background: var(--primary-bg);
    border-color: transparent;
  }
  .switch.on:hover {
    background: #fff;
  }
  .switch.on .thumb {
    background: var(--text-inv);
    box-shadow: none;
    translate: 15px 0;
  }
  .pm-subhead {
    display: flex;
    align-items: center;
    height: 38px;
    padding: 0 6px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .pm-back {
    appearance: none;
    height: 28px;
    padding: 0 10px 0 6px;
    border: 0;
    border-radius: var(--r-md);
    background: transparent;
    color: var(--text);
    font: 600 12.5px/1 var(--face-ui);
    display: inline-flex;
    align-items: center;
    gap: 4px;
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .pm-back:hover {
    background: var(--bg-pressed);
  }
  .pm-back :global(svg) {
    width: 14px;
    height: 14px;
    transform: rotate(180deg);
    color: var(--text-3);
  }
  .pm-mic-list {
    list-style: none;
    margin: 0;
    padding: 5px 6px;
    display: flex;
    flex-direction: column;
    gap: 1px;
    max-height: 240px;
    overflow-y: auto;
    animation: sub-in 140ms var(--ease-out) backwards;
  }
  @keyframes sub-in {
    from {
      opacity: 0;
      transform: translateX(8px);
    }
  }
  .pm-mic-btn {
    appearance: none;
    width: 100%;
    height: 30px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--r-md);
    background: transparent;
    color: var(--text-2);
    font: 500 12.5px/1 var(--face-ui);
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .pm-mic-btn:hover {
    background: var(--bg-pressed);
    color: var(--text);
  }
  .pm-mic-btn.selected {
    background: rgb(255 255 255 / 0.045);
    color: var(--text);
    font-weight: 550;
  }
  .pm-mic-btn.selected:hover {
    background: var(--bg-pressed);
  }
  .pm-mic-check {
    width: 14px;
    height: 14px;
    flex: none;
    display: grid;
    place-items: center;
    color: var(--ok);
  }
  .pm-mic-check :global(svg) {
    width: 13px;
    height: 13px;
  }
  .pm-mic-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    line-height: 1.3;
  }
  .pm-mic-tag {
    font: 500 11px/1 var(--face-ui);
    color: var(--text-3);
  }
  .pm-footer {
    display: flex;
    align-items: center;
    gap: 2px;
    height: 36px;
    padding: 0 6px;
    background: rgb(255 255 255 / 0.015);
  }
  .pm-foot-btn {
    appearance: none;
    height: 26px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--r-md);
    background: transparent;
    color: var(--text-2);
    font: 500 11.5px/1 var(--face-ui);
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    white-space: nowrap;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .pm-foot-btn :global(svg) {
    width: 13px;
    height: 13px;
  }
  .pm-foot-btn:hover {
    background: var(--bg-pressed);
    color: var(--text);
  }
  .pm-foot-btn.hide-btn {
    margin-left: auto;
    color: var(--text-3);
  }
  .pm-foot-btn.hide-btn:hover {
    color: var(--text-2);
  }
  /* "Hide for 1 hour": a small notice with Undo, and a hairline that runs out over 8 s. */
  .hide-notice {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 8px 9px 12px;
    border-radius: 11px;
    background: var(--bg-menu);
    box-shadow:
      0 0 0 1px rgb(255 255 255 / 0.115),
      inset 0 1px 0 rgb(255 255 255 / 0.07),
      var(--shadow-menu);
    color: var(--text);
    font: 500 12.5px/1.3 var(--face-ui);
    overflow: hidden;
    animation: rise 180ms var(--ease-out) backwards;
  }
  .hide-notice-text {
    color: var(--text-2);
    white-space: nowrap;
  }
  .hide-notice-text strong {
    color: var(--text);
    font-weight: 550;
  }
  .hide-life {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 1px;
    background: rgb(255 255 255 / 0.28);
    transform-origin: left center;
    animation: life 8000ms linear forwards;
  }
  @keyframes life {
    to {
      transform: scaleX(0);
    }
  }
  /* listening: the rim turns to the main colour, with one razor-thin ring outside it */
  .pill.listening {
    box-shadow:
      0 0 0 1px rgb(var(--live-rgb) / 0.65),
      0 0 0 4px rgb(var(--live-rgb) / 0.12),
      inset 0 1px 0 rgb(255 255 255 / 0.08),
      0 12px 32px -6px rgb(0 0 0 / 0.88);
  }
  .pill.done,
  .pill.cancelled {
    min-width: 0;
    padding: 0 16px 0 12px;
    gap: 8px;
  }

  /* The mode badge: a dark machined well holding the glyph of what you are holding. */
  .lead {
    position: relative;
    width: 26px;
    height: 26px;
    flex: none;
    display: grid;
    place-items: center;
    border-radius: var(--r-pill);
    color: var(--live-pale);
    background: #131317;
    box-shadow: inset 0 0 0 1px rgb(var(--live-2-rgb) / 0.35);
  }
  .lead :global(svg) {
    width: 14px;
    height: 14px;
  }
  /* Recording: one crisp ring leaves the badge. Transform and opacity only, so it stays on the
     compositor instead of repainting a shadow every frame. */
  .listening .lead:not(.lock)::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    border: 1px solid rgb(var(--live-rgb) / 0.5);
    animation: rec 1500ms var(--ease-out) infinite;
    pointer-events: none;
  }
  .processing .lead {
    background: #131317;
    box-shadow: inset 0 0 0 1px rgb(255 255 255 / 0.1);
  }
  @keyframes rec {
    from {
      transform: scale(1);
      opacity: 0.7;
    }
    to {
      transform: scale(1.32);
      opacity: 0;
    }
  }

  /* Living Parchment Wisp badge slot + Luminous Velvet Ribbon & Machined Silver Bars visuals. */
  .orb-slot {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
  }
  .aurora-wave {
    position: relative;
    display: block;
    width: 128px;
    height: 28px;
    flex: none;
    overflow: hidden;
    contain: layout style paint;
  }
  .aurora-wave svg {
    width: 100%;
    height: 100%;
    display: block;
    overflow: visible;
  }
  /* Five layers, deep to bright: the atmospheric veil, the silk fold, the accent echo, the pearl
     crest and its specular glint. A reading rewrites each path's `d`; the transition, a little
     longer than the 47ms between readings, keeps the silk gliding between them, and nothing runs
     once readings stop. Writing settles every layer onto the horizon (same commands, flat). */
  .aurora-wave path {
    transition:
      d 94ms linear,
      opacity 260ms var(--ease-std);
  }
  .aurora-wave .aw-veil,
  .aurora-wave .aw-fold {
    stroke: none;
  }
  .aurora-wave .aw-echo,
  .aurora-wave .aw-front,
  .aurora-wave .aw-glint {
    fill: none;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .aurora-wave .aw-echo {
    stroke-width: 0.85;
  }
  .aurora-wave .aw-front {
    stroke-width: 1.25;
  }
  .aurora-wave .aw-glint {
    stroke-width: 0.55;
  }
  .aurora-wave.processing path {
    transition:
      d 420ms cubic-bezier(0.22, 1, 0.36, 1),
      opacity 420ms var(--ease-std);
  }
  .aurora-wave.processing .aw-veil {
    opacity: 0.55;
  }
  .aurora-wave.processing .aw-fold {
    opacity: 0.7;
  }
  .aurora-wave.processing .aw-echo {
    opacity: 0.3;
  }
  .aurora-wave.processing .aw-front {
    opacity: 0.42;
  }
  .aurora-wave.processing .aw-glint {
    opacity: 0;
  }
  /* Writing: one pearl light glides along the hushed silk, fading in and out at its tapered ends
     (transform and opacity only). The bars visual shares it. */
  .aurora-wave.processing::after,
  .liquid-bars.processing::after {
    content: "";
    position: absolute;
    top: 50%;
    left: 0;
    width: 44px;
    height: 6px;
    margin-top: -3px;
    pointer-events: none;
    background:
      linear-gradient(90deg, transparent, rgb(var(--live-2-rgb) / 0.42) 36%, rgb(255 248 236 / 0.95) 72%, #ffffff 80%, transparent) center / 100% 1.5px no-repeat,
      radial-gradient(closest-side, rgb(var(--live-2-rgb) / 0.2), transparent) 74% 50% / 56% 100% no-repeat;
    animation: silk-glide 1300ms cubic-bezier(0.45, 0, 0.25, 1) infinite;
  }
  @keyframes silk-glide {
    0% {
      transform: translateX(-44px);
      opacity: 0;
    }
    20%,
    80% {
      opacity: 1;
    }
    100% {
      transform: translateX(128px);
      opacity: 0;
    }
  }
  /* Machined pearl-silver reeds: a polished pearl shaft whose tips catch the main colour. Driven
     by compositor scaleY (zero layout reflow) inside a contained 118×26 paint boundary. */
  .liquid-bars {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 3px;
    width: 118px;
    height: 26px;
    flex: none;
    contain: layout style paint;
  }
  .liquid-bars i {
    display: block;
    width: 2px;
    height: 22px;
    border-radius: 999px;
    transform-origin: center;
    background: linear-gradient(
      180deg,
      rgb(var(--live-2-rgb) / 0.92) 0%,
      #f1f1f5 24%,
      #ffffff 50%,
      #c4c4ce 76%,
      rgb(var(--live-rgb) / 0.88) 100%
    );
    transition:
      transform 96ms cubic-bezier(0.22, 1, 0.36, 1),
      background-color 260ms var(--ease-std);
  }
  .liquid-bars.processing i {
    transform: scaleY(0.091) !important;
    background: rgb(244 244 246 / 0.32);
  }

  /* The voice as halftone: a 126 x 28 px sheet of 2px dots on a 4px pitch, 32 columns by seven
     rows; whole pixels keep every dot crisp at 100%. The middle row is pearl, the next pair the
     pale main colour, the outer two pairs the main colour. */
  .wave {
    display: block;
    width: 126px;
    height: 28px;
    flex: none;
    position: relative;
    overflow: hidden;
  }
  /* One element. Its dots are fixed gradients, painted once; a reading (one every 46.9 ms,
     pipeline::TICK) only rewrites the clip that shows them, a step for each column from the
     middle row outwards, with no transition. Nothing runs between readings and a quiet room is a
     single dotted line. Measured while speaking against the 32 reeds this replaced (each a 45 ms
     transform transition): a third of the main-thread time, a sixth of the GPU process's. */
  .wave b {
    position: absolute;
    inset: 0;
    background:
      radial-gradient(circle at 1px 2px, #f4f4f6 0 1px, transparent 1.4px) 0 12px / 4px 4px repeat-x,
      radial-gradient(circle at 1px 2px, var(--live-2) 0 1px, transparent 1.4px) 0 8px / 4px 4px repeat-x,
      radial-gradient(circle at 1px 2px, var(--live-2) 0 1px, transparent 1.4px) 0 16px / 4px 4px repeat-x,
      radial-gradient(circle at 1px 2px, var(--live) 0 1px, transparent 1.4px) 0 4px / 4px 4px repeat-x,
      radial-gradient(circle at 1px 2px, var(--live) 0 1px, transparent 1.4px) 0 20px / 4px 4px repeat-x,
      radial-gradient(circle at 1px 2px, var(--live) 0 1px, transparent 1.4px) 0 0 / 4px 4px repeat-x,
      radial-gradient(circle at 1px 2px, var(--live) 0 1px, transparent 1.4px) 0 24px / 4px 4px repeat-x;
  }
  /* Writing: the voice settles to its middle row of points and one razor light glides along
     them, the one authored motion. The wave clips it, so the light never crosses the badge or
     the label. */
  .processing .wave b {
    background: radial-gradient(circle at 1px 2px, rgb(var(--text-rgb) / 0.3) 0 1px, transparent 1.4px) 0 12px / 4px 4px repeat-x;
  }
  .processing .wave::after {
    content: "";
    position: absolute;
    top: 50%;
    left: 0;
    width: 40px;
    height: 2px;
    margin-top: -1px;
    border-radius: 1px;
    background: linear-gradient(90deg, transparent, var(--live-2) 25%, #fff 50%, var(--live-2) 75%, transparent);
    animation: gleam 1050ms var(--ease-in-out) infinite;
  }
  /* The label is as wide as its word, so a short one (Edit, Ask) leaves no dead space before the
     pill's right padding. */
  .label {
    color: var(--text-2);
    min-width: 0;
  }
  .listening .label {
    color: var(--text);
    font-weight: 600;
  }
  .num {
    font-variant-numeric: tabular-nums;
    color: var(--text-3);
  }

  /* A state's drawn glyph, bare: the check that lands, the cross, the alert. */
  .glyph-state {
    display: grid;
    place-items: center;
    flex: none;
    color: var(--text-3);
  }
  .glyph-state :global(svg) {
    width: 15px;
    height: 15px;
  }
  .glyph-state.good {
    color: var(--ok);
  }
  .glyph-state.bad {
    color: var(--danger);
  }
  /* the check is drawn, not switched on */
  .glyph-state.good :global(path) {
    stroke-dasharray: 16;
    stroke-dashoffset: 16;
    animation: draw 360ms var(--ease-out) 60ms forwards;
  }
  .done .label {
    color: var(--text);
    animation: settle-in 320ms var(--ease-out) 80ms backwards;
  }
  @keyframes draw {
    to {
      stroke-dashoffset: 0;
    }
  }
  @keyframes settle-in {
    from {
      opacity: 0;
      transform: translateX(-4px);
    }
  }

  /* ---------- cards & pure jet-black Assistant Notch ----------
     Top-docked: pure #000000 hardware outer housing with 18px concave shoulders and a pure-black
     bezel header wrapping a rounded 17px inner .card-surface (matte obsidian or subtle atmospheric
     accent horizon glow). Bottom-docked: floating obsidian card with the same crisp structure. */
  .card {
    position: relative;
    width: 456px;
    max-width: calc(100vw - 24px);
    border-radius: 18px;
    background: #0a0a0d;
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.12),
      inset 0 1px 0 rgb(255 255 255 / 0.08),
      0 0 0 1px rgb(0 0 0 / 0.68),
      0 22px 54px -10px rgb(0 0 0 / 0.88),
      0 6px 18px -4px rgb(0 0 0 / 0.55);
    color: var(--text);
    overflow: visible;
    animation: rise 360ms cubic-bezier(0.16, 1, 0.3, 1);
  }
  .card.answer:not(.notch-top) {
    overflow: hidden;
  }
  .card-surface {
    display: flex;
    flex-direction: column;
    border-radius: 0 0 18px 18px;
    overflow: hidden;
    contain: layout style;
  }
  /* Atmospheric: deep smoked obsidian with only a whisper-slight accent breath along the bottom
     horizon (6.5% settled, 10% while live), preserving the overall dark aesthetic. */
  .card.answer:not(.notch-top).atmospheric .card-surface {
    background:
      radial-gradient(110% 54% at 50% 118%, rgb(var(--live-rgb) / 0.065) 0%, rgb(var(--live-deep-rgb) / 0.025) 46%, transparent 72%),
      linear-gradient(180deg, #0c0c0f 0%, #09090c 60%, #07070a 100%);
  }
  .card.answer:not(.notch-top).atmospheric.live .card-surface {
    background:
      radial-gradient(115% 60% at 50% 116%, rgb(var(--live-rgb) / 0.1) 0%, rgb(var(--live-deep-rgb) / 0.04) 46%, transparent 74%),
      linear-gradient(180deg, #0c0c0f 0%, #09090c 58%, #07070a 100%);
  }
  .card.notch-top {
    box-sizing: border-box;
    width: 452px;
    max-width: calc(100vw - 44px);
    padding: 0 10px 10px;
    border-radius: 0 0 26px 26px;
    background: #000000;
    box-shadow:
      0 22px 44px -14px rgb(0 0 0 / 0.86),
      0 6px 16px -6px rgb(0 0 0 / 0.52);
    transform-origin: top center;
    animation: notch-drop 380ms cubic-bezier(0.16, 1, 0.3, 1);
  }
  .card.notch-top .card-surface {
    border-radius: 17px;
    background: #09090c;
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.085),
      inset 0 1px 0 rgb(255 255 255 / 0.09);
  }
  .card.notch-top.atmospheric .card-surface {
    background:
      radial-gradient(110% 54% at 50% 118%, rgb(var(--live-rgb) / 0.065) 0%, rgb(var(--live-deep-rgb) / 0.025) 46%, transparent 72%),
      linear-gradient(180deg, #0c0c0f 0%, #09090c 60%, #07070a 100%);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.085),
      inset 0 1px 0 rgb(255 255 255 / 0.09),
      inset 0 -1px 0 rgb(var(--live-2-rgb) / 0.06);
  }
  .card.notch-top.atmospheric.live .card-surface {
    background:
      radial-gradient(115% 60% at 50% 116%, rgb(var(--live-rgb) / 0.1) 0%, rgb(var(--live-deep-rgb) / 0.04) 46%, transparent 74%),
      linear-gradient(180deg, #0c0c0f 0%, #09090c 58%, #07070a 100%);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.09),
      inset 0 1px 0 rgb(255 255 255 / 0.1),
      inset 0 -1px 0 rgb(var(--live-2-rgb) / 0.1);
  }
  @keyframes notch-drop {
    from {
      opacity: 0;
      transform: translateY(-10px) scale(0.975);
    }
  }
  /* Concave outward-flaring top shoulders ("ears") that blend the Assistant Notch into y = 0. */
  .top-ear {
    position: absolute;
    top: 0;
    width: 18px;
    height: 18px;
    pointer-events: none;
    overflow: visible;
  }
  .top-ear .ear-fill {
    fill: #000000;
  }
  .top-ear.left {
    left: -17.5px;
  }
  .top-ear.right {
    right: -17.5px;
    transform: scaleX(-1);
  }
  .answer {
    transition: box-shadow 220ms var(--ease-std);
  }
  /* the rim lights only while it is thinking, working or speaking */
  .answer.live {
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.16),
      inset 0 1px 0 rgb(255 255 255 / 0.12),
      0 0 0 1px rgb(0 0 0 / 0.72),
      0 22px 54px -10px rgb(0 0 0 / 0.92);
  }
  .answer.notch-top.live {
    box-shadow:
      0 22px 48px -12px rgb(0 0 0 / 0.92),
      0 6px 18px -10px rgb(var(--live-rgb) / 0.04);
  }
  /* One 15px inset down the card's left edge: header, prompt strip, thread and footer line up. */
  .answer header.notch-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 38px;
    padding: 0 10px 0 14px;
    border-bottom: 1px solid var(--border-subtle);
    color: var(--text-2);
    font: 600 12.5px/1 var(--face-ui);
    letter-spacing: -0.008em;
  }
  .answer.notch-top header.notch-bar {
    height: 38px;
    padding: 0 2px 0 4px;
    border-bottom: 0;
    background: transparent;
  }
  /* The prompt strip at the top of .card-surface: a raised plate that catches the light on its
     top edge and meets the thread on a machined seam (a dark line over a faint light one). */
  .prompt-band {
    appearance: none;
    position: relative;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 15px;
    border: 0;
    border-bottom: 1px solid rgb(0 0 0 / 0.55);
    background-color: rgb(255 255 255 / 0.05);
    background-image: linear-gradient(180deg, rgb(255 255 255 / 0.03), rgb(255 255 255 / 0) 70%);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.09),
      0 1px 0 rgb(255 255 255 / 0.045);
    color: rgb(244 244 246 / 0.92);
    font: 550 13px/1.38 var(--face-ui);
    text-align: left;
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .prompt-band:hover {
    background-color: rgb(255 255 255 / 0.075);
    color: var(--text);
  }
  .prompt-band:focus-visible {
    outline-offset: -2px;
  }
  .prompt-band-text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .prompt-band.expanded .prompt-band-text {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .prompt-band-chev {
    flex: none;
    width: 12px;
    height: 12px;
    display: grid;
    place-items: center;
    color: var(--text-3);
    transform: rotate(90deg);
    transition: transform var(--dur-std) var(--ease-out);
  }
  .prompt-band.expanded .prompt-band-chev {
    transform: rotate(-90deg);
  }
  .prompt-band-chev :global(svg) {
    width: 11px;
    height: 11px;
  }
  .answer header .title {
    margin-right: auto;
    color: var(--text);
  }
  /* Telemetry capsule in the bezel header, machined from obsidian: a face that falls off from a
     razor top hairline to a shaded foot, inside a fine rim; the count in pearl tabular figures.
     Its glyph is three reeds, graphite once the steps are done and in the main colour, rising
     and falling, while a step runs (transform only, only while live). */
  .step-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 20px;
    padding: 0 8px 0 6px;
    border-radius: var(--r-pill);
    background: linear-gradient(180deg, #1c1c21 0%, #121215 54%, #0e0e11 100%);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.11),
      inset 0 -1px 0 rgb(0 0 0 / 0.5),
      inset 0 0 0 1px rgb(255 255 255 / 0.07),
      0 0 0 0.5px rgb(0 0 0 / 0.9);
    color: var(--text-3);
    font: 550 10.5px/1 var(--face-ui);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.012em;
    white-space: nowrap;
    transition:
      box-shadow 220ms var(--ease-std),
      color 220ms var(--ease-std);
  }
  .sp-txt b {
    font-weight: 650;
    color: var(--text-2);
    transition: color 220ms var(--ease-std);
  }
  .sp-of {
    color: var(--text-3);
  }
  /* The pill's glyph: three reeds of the mark, drawn (never a dot). Graphite at rest. */
  .sp-reeds {
    display: inline-flex;
    align-items: center;
    gap: 1px;
    height: 8px;
    flex: none;
  }
  .sp-reeds i {
    width: 2px;
    height: 4px;
    border-radius: 1px;
    background: #8a8a94;
    transition: background-color 220ms var(--ease-std);
  }
  .sp-reeds i:nth-child(2) {
    height: 8px;
  }
  .sp-reeds i:nth-child(3) {
    height: 6px;
  }
  .step-pill.live {
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.14),
      inset 0 -1px 0 rgb(0 0 0 / 0.5),
      inset 0 0 0 1px rgb(255 255 255 / 0.1),
      0 0 0 0.5px rgb(0 0 0 / 0.9);
    color: var(--text-2);
  }
  .step-pill.live .sp-txt b {
    color: var(--text);
  }
  /* While a step runs the reeds take the main colour and rise and fall (transform only, and
     only while live). */
  .step-pill.live .sp-reeds i {
    background: var(--live-2);
    animation: sp-reed 900ms cubic-bezier(0.37, 0, 0.63, 1) infinite alternate;
  }
  .step-pill.live .sp-reeds i:nth-child(2) {
    animation-delay: -300ms;
  }
  .step-pill.live .sp-reeds i:nth-child(3) {
    animation-delay: -600ms;
  }
  @keyframes sp-reed {
    from {
      transform: scaleY(0.5);
    }
    to {
      transform: scaleY(1);
    }
  }
  /* A step held for the user's yes: amber, and still. */
  .step-pill.held {
    box-shadow:
      inset 0 1px 0 rgb(var(--warn-rgb) / 0.2),
      inset 0 -1px 0 rgb(0 0 0 / 0.5),
      inset 0 0 0 1px rgb(var(--warn-rgb) / 0.3),
      0 0 0 0.5px rgb(0 0 0 / 0.9);
    color: #f6cf84;
  }
  .step-pill.held .sp-txt b {
    color: var(--warn);
  }
  .step-pill.held .sp-reeds i {
    background: var(--warn);
  }
  /* A research result: the note it saved, in place of the orb. */
  .glyph {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    color: var(--text-2);
  }
  .glyph :global(svg) {
    width: 15px;
    height: 15px;
  }
  /* An alarm's clock: still once it has stopped, a small swing while it rings. */
  .bell {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    color: var(--text-2);
  }
  .bell :global(svg) {
    width: 16px;
    height: 16px;
  }
  .bell.ringing {
    color: var(--accent);
    animation: ring 1000ms var(--ease-in-out) infinite;
    transform-origin: 50% 20%;
  }
  @keyframes ring {
    0%,
    40%,
    100% {
      transform: rotate(0);
    }
    8% {
      transform: rotate(-14deg);
    }
    16% {
      transform: rotate(12deg);
    }
    24% {
      transform: rotate(-9deg);
    }
    32% {
      transform: rotate(6deg);
    }
  }
  .thread {
    max-height: 212px;
    overflow-y: auto;
    padding: 12px 15px 14px;
    scrollbar-width: none;
    user-select: text;
    mask-image: linear-gradient(180deg, #000 0, #000 calc(100% - 10px), transparent 100%);
    -webkit-mask-image: linear-gradient(180deg, #000 0, #000 calc(100% - 10px), transparent 100%);
  }
  .thread::-webkit-scrollbar {
    display: none;
  }
  .thread.clipped {
    -webkit-mask-image: linear-gradient(to bottom, transparent, #000 20px, #000 calc(100% - 10px), transparent 100%);
    mask-image: linear-gradient(to bottom, transparent, #000 20px, #000 calc(100% - 10px), transparent 100%);
  }
  /* A ringing alarm's label is the card's headline, not a sentence. */
  .answer.alarm .thread {
    padding: 6px 14px 16px;
  }
  .answer.alarm .a {
    font: 600 19px/1.3 var(--face-ui);
    letter-spacing: -0.015em;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: -1px;
    padding: 0;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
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
    font: 500 12.5px/1.45 var(--face-ui);
  }
  .a {
    margin: 0;
    font: 400 14.5px/1.55 var(--face-book);
    font-optical-sizing: auto;
    color: var(--text);
    white-space: pre-wrap;
  }
  /* The answer arrives as it is spoken: each new piece of text fades up where it lands, then
     settles into the plain text (no layout moves; opacity only). */
  .fresh {
    animation: ink-in 320ms var(--ease-out) backwards;
  }
  @keyframes ink-in {
    from {
      opacity: 0.14;
    }
  }
  .caret {
    display: inline-block;
    width: 2px;
    height: 1em;
    margin-left: 2px;
    vertical-align: -0.12em;
    background: var(--live-2);
    animation: blink 900ms steps(2, start) infinite;
  }
  @keyframes blink {
    to {
      visibility: hidden;
    }
  }
  /* Thinking: the voice loader, the same four bars every wait in Vellum uses. */
  .a.wait {
    display: flex;
    height: 22px;
    align-items: center;
  }
  /* Machined obsidian activity micro-cards: top-lit dark slate with a dedicated 16px recessed
     glyph well, subtle status tinting, and a quiet compositor shimmer beam while running. */
  .tools-pills {
    list-style: none;
    margin: 0 0 10px;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .tools-pills li {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 26px;
    max-width: 100%;
    padding: 0 10px 0 5px;
    border-radius: 8px;
    background-color: rgb(255 255 255 / 0.03);
    background-image: linear-gradient(180deg, rgb(255 255 255 / 0.035) 0%, rgb(255 255 255 / 0) 62%);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.085),
      inset 0 -1px 0 rgb(0 0 0 / 0.38),
      inset 0 0 0 1px rgb(255 255 255 / 0.07);
    color: var(--text-2);
    font: 500 11.5px/1 var(--face-ui);
    letter-spacing: -0.005em;
    animation: settle-in 180ms cubic-bezier(0.22, 1, 0.36, 1) backwards;
    transition:
      background-color 220ms var(--ease-std),
      box-shadow 220ms var(--ease-std),
      color 220ms var(--ease-std);
  }
  .tools-pills li.running {
    overflow: hidden;
    background-color: rgb(var(--live-rgb) / 0.065);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.12),
      inset 0 -1px 0 rgb(0 0 0 / 0.36),
      inset 0 0 0 1px rgb(var(--live-2-rgb) / 0.26);
    color: var(--text);
  }
  /* One understated pass of pearl light across the running card, then a rest. */
  .tools-pills li.running::after {
    content: "";
    position: absolute;
    inset: 0;
    width: 60%;
    pointer-events: none;
    background: linear-gradient(
      100deg,
      transparent 15%,
      rgb(255 255 255 / 0.045) 40%,
      rgb(255 248 236 / 0.1) 50%,
      rgb(255 255 255 / 0.045) 60%,
      transparent 85%
    );
    transform: translateX(-180%);
    animation: pill-shimmer 2.4s cubic-bezier(0.45, 0, 0.25, 1) infinite;
  }
  @keyframes pill-shimmer {
    0% {
      transform: translateX(-180%);
    }
    55%,
    100% {
      transform: translateX(360%);
    }
  }
  .tools-pills li.ok {
    background-color: rgb(255 255 255 / 0.024);
    color: var(--text-2);
  }
  .tools-pills li.ok .tool-ico {
    background-color: rgb(255 255 255 / 0.05);
    color: var(--text);
  }
  .tools-pills li.failed {
    background-color: rgb(var(--danger-rgb) / 0.065);
    box-shadow:
      inset 0 1px 0 rgb(var(--danger-rgb) / 0.18),
      inset 0 -1px 0 rgb(0 0 0 / 0.34),
      inset 0 0 0 1px rgb(var(--danger-rgb) / 0.26);
    color: var(--danger);
  }
  .tools-pills li.failed .tool-ico {
    background-color: rgb(var(--danger-rgb) / 0.14);
    color: var(--danger);
  }
  .tools-pills li.ask {
    background-color: rgb(var(--warn-rgb) / 0.055);
    box-shadow:
      inset 0 1px 0 rgb(var(--warn-rgb) / 0.18),
      inset 0 -1px 0 rgb(0 0 0 / 0.34),
      inset 0 0 0 1px rgb(var(--warn-rgb) / 0.24);
    color: #f6cf84;
  }
  .tools-pills li.ask .tool-ico {
    background-color: rgb(var(--warn-rgb) / 0.15);
    color: var(--warn);
  }
  .tools-pills li.asked {
    background-color: rgb(255 255 255 / 0.018);
    background-image: none;
    box-shadow:
      inset 0 -1px 0 rgb(0 0 0 / 0.3),
      inset 0 0 0 1px rgb(255 255 255 / 0.06);
    color: var(--text-3);
  }
  /* The glyph sits in a finely recessed well: shaded under its top edge, light caught along its
     foot, over the card's tint. */
  .tool-ico {
    position: relative;
    z-index: 1;
    width: 16px;
    height: 16px;
    border-radius: 5px;
    background-color: rgb(255 255 255 / 0.03);
    background-image: linear-gradient(180deg, rgb(0 0 0 / 0.36), rgb(0 0 0 / 0) 70%);
    box-shadow:
      inset 0 1px 1px rgb(0 0 0 / 0.5),
      inset 0 0 0 1px rgb(255 255 255 / 0.05),
      0 1px 0 rgb(255 255 255 / 0.05);
    flex: none;
    display: grid;
    place-items: center;
    color: var(--text-2);
  }
  .tools-pills li.running .tool-ico {
    background-color: rgb(var(--live-rgb) / 0.1);
  }
  .tool-ico :global(svg) {
    width: 10px;
    height: 10px;
  }
  .tool-lbl {
    position: relative;
    z-index: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* App control at work in another app: one machined strip. The glyph well says what the step
     does, the head names the app and the state in words, the line under it is the step, and
     the reeds count the steps a run may take. Lit in the main colour while Vellum acts; amber
     and still while a step waits for the user's yes. */
  .op-strip {
    display: grid;
    grid-template-columns: 26px minmax(0, 1fr) auto;
    align-items: center;
    column-gap: 9px;
    margin: 0 0 10px;
    padding: 8px 10px 8px 8px;
    border-radius: 10px;
    background-color: rgb(var(--live-rgb) / 0.055);
    background-image: linear-gradient(180deg, rgb(255 255 255 / 0.035) 0%, rgb(255 255 255 / 0) 62%);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.1),
      inset 0 -1px 0 rgb(0 0 0 / 0.36),
      inset 0 0 0 1px rgb(var(--live-2-rgb) / 0.24);
    animation: settle-in 180ms cubic-bezier(0.22, 1, 0.36, 1) backwards;
    transition:
      background-color 200ms var(--ease-std),
      box-shadow 200ms var(--ease-std);
  }
  .op-strip.held {
    background-color: rgb(var(--warn-rgb) / 0.06);
    box-shadow:
      inset 0 1px 0 rgb(var(--warn-rgb) / 0.2),
      inset 0 -1px 0 rgb(0 0 0 / 0.34),
      inset 0 0 0 1px rgb(var(--warn-rgb) / 0.34);
  }
  .op-ico {
    width: 26px;
    height: 26px;
    border-radius: 7px;
    display: grid;
    place-items: center;
    background-color: rgb(var(--live-rgb) / 0.12);
    background-image: linear-gradient(180deg, rgb(0 0 0 / 0.3), rgb(0 0 0 / 0) 70%);
    box-shadow:
      inset 0 1px 1px rgb(0 0 0 / 0.5),
      inset 0 0 0 1px rgb(255 255 255 / 0.06),
      0 1px 0 rgb(255 255 255 / 0.05);
    color: var(--text);
    transition:
      background-color 200ms var(--ease-std),
      color 200ms var(--ease-std);
  }
  .op-ico :global(svg) {
    width: 14px;
    height: 14px;
  }
  .op-strip.held .op-ico {
    background-color: rgb(var(--warn-rgb) / 0.16);
    color: var(--warn);
  }
  .op-body {
    min-width: 0;
    display: grid;
    row-gap: 5px;
  }
  .op-head {
    display: flex;
    align-items: baseline;
    gap: 6px;
    min-width: 0;
    color: var(--text-3);
    font: 550 11px/1 var(--face-ui);
    white-space: nowrap;
  }
  .op-app {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-2);
  }
  .op-word {
    flex: none;
  }
  .op-strip.held .op-word {
    color: #f6cf84;
  }
  .op-lbl {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
    font: 500 12.5px/1.25 var(--face-ui);
    letter-spacing: -0.005em;
    animation: op-swap 160ms var(--ease-out) backwards;
  }
  /* Each new step's line fades up into the place of the last. */
  @keyframes op-swap {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }
  .op-count {
    display: grid;
    justify-items: end;
    row-gap: 6px;
  }
  .op-num {
    color: var(--text-3);
    font: 550 10.5px/1 var(--face-ui);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .op-num b {
    font-weight: 650;
    color: var(--text);
  }
  .op-reeds {
    display: inline-flex;
    align-items: flex-end;
    gap: 1px;
    height: 8px;
  }
  .op-reeds i {
    width: 2px;
    height: 4px;
    border-radius: 1px;
    background: rgb(255 255 255 / 0.1);
  }
  .op-reeds i.done {
    height: 6px;
    background: rgb(240 240 242 / 0.5);
  }
  .op-reeds i.now {
    height: 8px;
    background: var(--live-2);
  }
  .op-strip.held .op-reeds i.now {
    background: var(--warn);
  }
  .tools-fold {
    appearance: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    margin: 0 0 9px;
    padding: 0 9px 0 5px;
    border-radius: var(--r-pill);
    border: 0;
    background-color: rgb(255 255 255 / 0.035);
    background-image: linear-gradient(180deg, rgb(255 255 255 / 0.04), rgb(255 255 255 / 0) 62%);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.085),
      inset 0 -1px 0 rgb(0 0 0 / 0.38),
      inset 0 0 0 1px rgb(255 255 255 / 0.07);
    color: var(--text-3);
    font: 500 11px/1 var(--face-ui);
    font-variant-numeric: tabular-nums;
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease-std),
      box-shadow var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std),
      transform var(--dur-fast) var(--ease-std);
  }
  .tools-fold:hover {
    background-color: rgb(255 255 255 / 0.065);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.11),
      inset 0 -1px 0 rgb(0 0 0 / 0.38),
      inset 0 0 0 1px rgb(255 255 255 / 0.12);
    color: var(--text-2);
  }
  .tools-fold:active {
    transform: translateY(0.5px);
    box-shadow:
      inset 0 1px 1px rgb(0 0 0 / 0.4),
      inset 0 0 0 1px rgb(255 255 255 / 0.08);
  }
  .tf-ico,
  .tf-chev {
    display: grid;
    place-items: center;
    width: 11px;
    height: 11px;
  }
  /* The check in a small recessed well, like the micro-cards' glyph wells. */
  .tf-ico {
    width: 15px;
    height: 15px;
    border-radius: 4px;
    background: linear-gradient(180deg, rgb(0 0 0 / 0.36), rgb(255 255 255 / 0.04));
    box-shadow:
      inset 0 1px 1px rgb(0 0 0 / 0.5),
      inset 0 0 0 1px rgb(255 255 255 / 0.06);
    color: var(--text-2);
  }
  .tf-ico :global(svg) {
    width: 9px;
    height: 9px;
  }
  .tf-chev :global(svg) {
    width: 11px;
    height: 11px;
  }
  .tf-chev {
    transition: transform var(--dur-fast) var(--ease-out);
  }
  .tools-fold:hover .tf-chev {
    transform: translateX(1px);
  }
  .spin {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1.25px solid rgb(255 255 255 / 0.12);
    border-top-color: var(--live-2);
    border-right-color: rgb(var(--live-2-rgb) / 0.45);
    animation: spin 760ms linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .err {
    margin: 6px 0 0;
    color: var(--danger);
    font: 500 12.5px/1.4 var(--face-ui);
  }
  .sources {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin: 9px 0 0;
  }
  .sources button {
    appearance: none;
    height: 21px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--r-soft);
    background-color: rgb(255 255 255 / 0.03);
    background-image: linear-gradient(180deg, rgb(255 255 255 / 0.035), rgb(255 255 255 / 0) 65%);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.075),
      inset 0 -1px 0 rgb(0 0 0 / 0.32),
      inset 0 0 0 1px rgb(255 255 255 / 0.065);
    color: var(--text-2);
    font: 500 11px/1 var(--face-ui);
    letter-spacing: 0.004em;
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease-std),
      box-shadow var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std),
      transform var(--dur-fast) var(--ease-std);
  }
  .sources button:hover {
    background-color: rgb(255 255 255 / 0.06);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.1),
      inset 0 -1px 0 rgb(0 0 0 / 0.32),
      inset 0 0 0 1px rgb(255 255 255 / 0.12);
    color: var(--text);
  }
  .sources button:active {
    transform: translateY(0.5px);
    box-shadow:
      inset 0 1px 1px rgb(0 0 0 / 0.4),
      inset 0 0 0 1px rgb(255 255 255 / 0.08);
  }
  /* Quiet memory chips tucked under the turn's answer, sharing the 26px obsidian pill language. */
  .tools-pills.mem {
    margin: 9px 0 0;
  }
  .tools-pills.mem li.mem-chip {
    padding-right: 6px;
    gap: 6px;
    transition:
      opacity 120ms var(--ease-std),
      background-color 220ms var(--ease-std),
      box-shadow 220ms var(--ease-std),
      color 220ms var(--ease-std);
  }
  .tools-pills.mem li.mem-chip.leaving {
    opacity: 0;
  }
  .tools-pills.mem li.mem-chip.undone {
    padding-right: 10px;
    color: var(--text-3);
  }
  .mem-verb,
  .mem-lbl {
    flex: none;
    color: var(--text-2);
    font-weight: 500;
  }
  .mem-fact {
    color: var(--text);
    max-width: 240px;
  }
  .mem-sep {
    flex: none;
    width: 1px;
    height: 11px;
    background: rgb(255 255 255 / 0.12);
  }
  .mem-undo {
    flex: none;
    appearance: none;
    border: 0;
    background: transparent;
    padding: 0 4px;
    height: 20px;
    border-radius: 5px;
    color: var(--text-2);
    font: 550 11px/1 var(--face-ui);
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .mem-undo:hover {
    background: rgb(255 255 255 / 0.08);
    color: var(--text);
  }
  /* The footer is part of the card, not a slab bolted under it: a hairline and a breath of light. */
  .answer footer {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 10px 8px 14px;
    border-top: 1px solid rgb(255 255 255 / 0.075);
    background: rgb(0 0 0 / 0.16);
  }
  /* Follow-up window hairline: 60 discrete steps across the 60s window (transform-only). */
  .thread-life {
    position: absolute;
    left: 0;
    right: 0;
    top: -1px;
    height: 1px;
    background: rgb(255 255 255 / 0.24);
    transform-origin: left center;
    animation: thread-life 60s steps(60, end) forwards;
    pointer-events: none;
  }
  @keyframes thread-life {
    to {
      transform: scaleX(0);
    }
  }
  .hint-word {
    display: inline-grid;
    align-items: center;
  }
  .hint-word > span {
    grid-area: 1 / 1;
    transition: opacity 160ms var(--ease-std);
  }
  .hint-word .hw-ask {
    opacity: 0;
  }
  .hint-word.closed .hw-reply {
    opacity: 0;
  }
  .hint-word.closed .hw-ask {
    opacity: 1;
  }
  .answer footer.confirming {
    padding: 9px 12px 9px 14px;
  }
  .answer footer .confirm-hint {
    margin-left: 0;
  }
  .confirm-actions {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }
  .foot-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    animation: fade-in 180ms var(--ease-out) backwards;
  }
  .work-status {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    color: var(--text-2);
    font: 500 11.5px/1 var(--face-ui);
    letter-spacing: -0.004em;
  }
  .work-status .spin {
    flex: none;
  }
  .ws-txt {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    /* The line box is the font's own height, so descenders are not clipped. */
    line-height: 1.3;
  }
  /* Stop, while Vellum works in another app: a pearl control beside its key. */
  .answer footer .stop-btn {
    flex: none;
  }
  .hint {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-left: auto;
    padding-right: 0;
    color: var(--text-3);
    font: 500 11.5px/1 var(--face-ui);
    white-space: nowrap;
  }
  .kbds {
    display: inline-flex;
    gap: 3px;
  }
  /* Mini keycaps, lit from above like the app's. */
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
    font: 600 10.5px/1 var(--face-ui);
  }
  /* the Windows key drawn as its four panes, as the app's keycaps draw it */
  .hint .win-glyph {
    width: 9px;
    height: 9px;
  }
  .b:disabled {
    opacity: 0.42;
    cursor: default;
    box-shadow: none;
  }
  .b.slim {
    height: 24px;
    padding: 0 9px;
    font-size: 11.5px;
  }
  .b.pill-act {
    border-radius: var(--r-pill);
    border-color: transparent;
    background: rgb(255 255 255 / 0.08);
    box-shadow: none;
  }
  .b.pill-act:hover {
    background: rgb(255 255 255 / 0.14);
  }
  .b.round-act {
    width: 24px;
    height: 24px;
    border-radius: var(--r-pill);
  }
  .b.round-act:hover {
    background: rgb(255 255 255 / 0.1);
  }
  .b-ico {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 13px;
    height: 13px;
  }
  .copy-btn.ok {
    background: rgb(255 255 255 / 0.09);
    border-color: rgb(255 255 255 / 0.16);
    color: var(--text);
  }
  .copy-btn.ok .b-ico :global(path) {
    stroke-dasharray: 20;
    stroke-dashoffset: 20;
    animation: draw 220ms var(--ease-out) forwards;
  }
  .error {
    display: grid;
    grid-template-columns: auto 1fr auto;
    align-items: center;
    gap: 10px;
    padding: 8px 8px 8px 12px;
    width: auto;
    max-width: 480px;
    box-shadow:
      0 0 0 1px rgb(var(--danger-rgb) / 0.32),
      inset 0 1px 0 rgb(255 255 255 / 0.06),
      var(--shadow-dialog);
  }
  .error p {
    margin: 0;
    font: 500 13px/1.4 var(--face-ui);
    color: var(--text);
  }
  .error .row {
    display: flex;
    gap: 4px;
  }
  /* The card's buttons: 26px, machined like the app's, the lip gone when pressed. */
  .b {
    appearance: none;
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
    font: 500 12px/1 var(--face-ui);
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std);
  }
  .b:hover {
    background: rgb(255 255 255 / 0.075);
    border-color: var(--border-strong);
  }
  .b:active {
    background: rgb(255 255 255 / 0.1);
    box-shadow: none;
  }
  .b.ok {
    color: var(--ok);
  }
  .b.go {
    color: var(--text-inv);
    font-weight: 600;
    background: var(--primary-bg);
    border-color: transparent;
    box-shadow: none;
  }
  .b.go:hover {
    background: #fff;
  }
  /* Confirmation full-pill buttons: crisp outlined Cancel + pearl primary Confirm with accent halo. */
  .b.pill-btn {
    height: 30px;
    padding: 0 15px;
    border-radius: var(--r-pill);
    font-size: 12px;
  }
  .b.cancel-pill {
    background: rgb(255 255 255 / 0.04);
    border-color: rgb(255 255 255 / 0.18);
    box-shadow: none;
    color: var(--text-2);
  }
  .b.cancel-pill:hover {
    background: rgb(255 255 255 / 0.09);
    border-color: rgb(255 255 255 / 0.28);
    color: var(--text);
  }
  .b.confirm-pill {
    box-shadow:
      0 0 0 2px #09090c,
      0 0 0 3px rgb(255 255 255 / 0.24);
  }
  .b.confirm-pill:hover {
    box-shadow:
      0 0 0 2px #09090c,
      0 0 0 3.2px rgb(var(--live-2-rgb) / 0.56);
  }
  /* The close cross: no plate and no edge light, a wash only under the pointer. */
  .b.quiet {
    border-color: transparent;
    background: transparent;
    box-shadow: none;
    width: 26px;
    padding: 0;
    justify-content: center;
    color: var(--text-3);
  }
  .b.quiet:hover {
    background: rgb(255 255 255 / 0.06);
    color: var(--text);
  }
  .b :global(svg) {
    width: 13px;
    height: 13px;
  }
  :global(:focus) {
    outline: none;
  }
  :global(:focus-visible) {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  /* Reduced motion (lib/motion.ts sets .calm from the Motion setting or Windows): nothing travels,
     swings or bounces; what is live breathes slowly instead. */
  :global(:root.calm) .listening .lead:not(.lock)::after {
    animation: breathe 1600ms ease-in-out infinite;
    transform: none;
  }
  :global(:root.calm) .bell.ringing {
    animation: breathe 1600ms ease-in-out infinite;
  }
  :global(:root.calm) .processing .wave::after,
  :global(:root.calm) .aurora-wave.processing::after,
  :global(:root.calm) .liquid-bars.processing::after {
    animation: none;
    opacity: 0;
  }
  :global(:root.calm) .processing .wave,
  :global(:root.calm) .aurora-wave.processing,
  :global(:root.calm) .liquid-bars.processing {
    animation: breathe 1600ms ease-in-out infinite;
  }
  :global(:root.calm) .aurora-wave path,
  :global(:root.calm) .liquid-bars i {
    transition: none;
  }
  :global(:root.calm) .spin {
    animation: breathe 1600ms ease-in-out infinite;
  }
  :global(:root.calm) .caret,
  :global(:root.calm) .fresh {
    animation: none;
  }
  :global(:root.calm) .card,
  :global(:root.calm) .live-tray,
  :global(:root.calm) .notch-live-inner,
  :global(:root.calm) .pill-menu,
  :global(:root.calm) .pm-mic-list,
  :global(:root.calm) .hf-controls,
  :global(:root.calm) .hide-notice,
  :global(:root.calm) .rest-mark,
  :global(:root.calm) .notch-dots,
  :global(:root.calm) .min-bar,
  :global(:root.calm) .ready-lead,
  :global(:root.calm) .ready-hint,
  :global(:root.calm) .ready-chev,
  :global(:root.calm) .tools-pills li,
  :global(:root.calm) .tools-pills li.running::after,
  :global(:root.calm) .step-pill.live .sp-reeds i,
  :global(:root.calm) .op-strip,
  :global(:root.calm) .op-lbl,
  :global(:root.calm) .foot-actions,
  :global(:root.calm) .done .label {
    animation: none;
  }
  :global(:root.calm) .pill-ear,
  :global(:root.calm) .hint-word > span {
    transition: none;
  }
  :global(:root.calm) .thread-life {
    display: none;
  }
  :global(:root.calm) .glyph-state.good :global(path),
  :global(:root.calm) .copy-btn.ok .b-ico :global(path) {
    animation: none;
    stroke-dashoffset: 0;
  }
  :global(:root.calm) .pill {
    transition:
      opacity 200ms,
      box-shadow 260ms var(--ease-out);
  }
  @keyframes fade-in {
    from {
      opacity: 0;
    }
  }
  @keyframes breathe {
    50% {
      opacity: 0.45;
    }
  }

  @keyframes gleam {
    from {
      transform: translateX(-40px);
    }
    to {
      transform: translateX(126px);
    }
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.985);
    }
  }
  @media (forced-colors: active) {
    .pill,
    .ans-trigger,
    .pill-menu,
    .live-tray,
    .card {
      border: 1px solid CanvasText;
    }
    .pill-ear,
    .top-ear {
      display: none;
    }
    .pill,
    .ans-trigger {
      background-image: none !important;
    }
    .rbar,
    .pbar,
    .notch-dots i:not(.pbar),
    .liquid-bars i {
      background: CanvasText;
    }
    .aurora-wave path {
      stroke: CanvasText;
    }
    .aurora-wave .aw-veil,
    .aurora-wave .aw-fold,
    .aurora-wave .aw-glint {
      display: none;
    }
    .step-pill,
    .tools-pills li,
    .tools-fold,
    .op-strip,
    .sources button {
      border: 1px solid CanvasText;
    }
    /* A step held for a yes is told apart by its rule as well as its words. */
    .op-strip.held {
      border-style: dashed;
    }
    .thread-life {
      background: CanvasText;
    }
    .sp-reeds i,
    .op-reeds i {
      forced-color-adjust: none;
      background: GrayText;
    }
    .step-pill.live .sp-reeds i,
    .step-pill.held .sp-reeds i,
    .op-reeds i.done {
      background: CanvasText;
    }
    .op-reeds i.now {
      background: Highlight;
    }
    /* the voice's dots in the system's text colour; its clip is unchanged */
    .wave b,
    .processing .wave b {
      forced-color-adjust: none;
      background: radial-gradient(circle at 1px 2px, CanvasText 0 1px, transparent 1.4px) 0 0 / 4px 4px;
    }
  }
</style>
