<script lang="ts" module>
  export type AssistantView = "overview" | "voice" | "memory" | "reminders";
  /** The view last open, so coming back to the page lands where you left it. */
  let lastView: AssistantView = "overview";
  /** ElevenLabs status and voices from the last visit: shown at once while fresh ones load on
   *  every visit, so the page never waits on the network and never shows an old list for long. */
  let lastStatus: import("../lib/api").VoiceKeyStatus | null = null;
  let lastVoices: import("../lib/api").VoiceInfo[] = [];
  /** The key (as shown, masked) the saved voices came from. */
  let lastVoicesKey: string | null = null;
</script>

<script lang="ts">
  import { onMount, tick } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { drawer, row } from "../lib/drawer";
  import {
    api,
    on,
    type CodingAgent,
    type CodingRoute,
    type Fact,
    type MemoryEventPayload,
    type PreviewOptions,
    type Reminder,
    type Settings,
    type SpeechModel,
    type VoiceInfo,
    type VoiceKeyStatus,
  } from "../lib/api";
  import BrandTile from "../components/BrandTile.svelte";
  import { byProvider, pricePerHour, voiceFor, voiceLabel, voicesOf } from "../lib/voices";
  import Slider from "../components/Slider.svelte";
  import { store, clockTime } from "../lib/store.svelte";
  import Switch from "../components/Switch.svelte";
  import Segmented from "../components/Segmented.svelte";
  import Icon from "../components/Icon.svelte";
  import Keys from "../components/Keys.svelte";
  import AssistantMap from "../components/AssistantMap.svelte";
  import Loader from "../components/Loader.svelte";
  import Confirm from "../components/Confirm.svelte";
  import Modal from "../components/Modal.svelte";
  import PageActions from "../components/PageActions.svelte";
  import { toast } from "../lib/toast.svelte";
  import { undoable, UNDO_MS, type Waiting } from "../lib/undo";

  let {
    section = null,
    at = 0,
    find = null,
  }: {
    section?: string | null;
    at?: number;
    /** A setting to point at once its view is showing (from Find a setting or Ctrl+K), by label. */
    find?: { label: string; at: number } | null;
  } = $props();

  const s = $derived(store.settings!);
  const save = () => store.persist();

  // ---------- the four views, switched from the top bar ----------
  const VIEWS: { value: AssistantView; label: string }[] = [
    { value: "overview", label: "Overview" },
    { value: "voice", label: "Voice" },
    { value: "memory", label: "Memory" },
    { value: "reminders", label: "Reminders" },
  ];
  const asView = (x: string | null): AssistantView | null =>
    x === "overview" || x === "voice" || x === "memory" || x === "reminders" ? x : null;
  const opening = () => asView(section) ?? lastView;
  let view = $state<AssistantView>(opening());
  $effect(() => {
    lastView = view;
  });
  function show(v: AssistantView) {
    view = v;
    document.getElementById("page")?.scrollTo({ top: 0 });
  }
  $effect(() => {
    void at;
    const target = asView(section);
    if (target) show(target);
  });

  /** The row a found setting lives in, lit with a quiet pearl rim once its view is on screen. */
  let pointed: HTMLElement | null = null;
  let pointTimer: number | undefined;
  async function pointAt(label: string) {
    await tick();
    clearTimeout(pointTimer);
    pointed?.classList.remove("found");
    const rowEl = [...document.querySelectorAll<HTMLElement>("#page .row")].find((r) =>
      r.querySelector(".row-label")?.textContent?.trim().startsWith(label),
    );
    if (!rowEl) return;
    pointed = rowEl;
    rowEl.scrollIntoView({ block: "center" });
    rowEl.classList.add("found");
    rowEl.querySelector<HTMLElement>("button, select, input")?.focus({ preventScroll: true });
    pointTimer = window.setTimeout(() => rowEl.classList.remove("found"), 1800);
  }
  $effect(() => {
    if (!find) return;
    const { label } = find;
    void find.at;
    void pointAt(label);
  });
  $effect(() => () => clearTimeout(pointTimer));

  // "How the assistant works" opens on the first visit and stays folded once it has been seen.
  const MAP_SEEN = "vellum.assistantMap.seen";
  function mapSeen() {
    try {
      return localStorage.getItem(MAP_SEEN) === "1";
    } catch {
      return false;
    }
  }
  let mapOpen = $state(!mapSeen());

  let status = $state<VoiceKeyStatus | null>(null);
  let voices = $state<VoiceInfo[]>([]);
  let voicesErr = $state("");
  let keyInput = $state("");
  let keyBusy = $state(false);
  let keyMsg = $state("");
  let playing = $state<string | null>(null);
  let facts = $state<Fact[]>([]);
  let reminders = $state<Reminder[]>([]);
  let newFact = $state("");
  let newFactEl = $state<HTMLInputElement>();
  let editing = $state<number | null>(null);
  let editText = $state("");
  let confirmForget = $state(false);
  let showAll = $state(false);
  type FactFilter = "all" | "learned" | "saved" | "locked";
  let factFilter = $state<FactFilter>("all");
  let factQuery = $state("");
  /** Facts learned or updated live while this page is open: carry a quiet pearl rim for 1800ms. */
  const arrivedFacts = new SvelteSet<number>();
  const arrivedTimers = new Map<number, number>();
  function markArrived(ids: number[]) {
    for (const id of ids) {
      arrivedFacts.add(id);
      const prev = arrivedTimers.get(id);
      if (prev) clearTimeout(prev);
      arrivedTimers.set(
        id,
        window.setTimeout(() => {
          arrivedFacts.delete(id);
          arrivedTimers.delete(id);
        }, 1800),
      );
    }
  }
  const orderedFacts = $derived([...facts].sort((a, b) => b.id - a.id));
  const factCounts = $derived.by(() => {
    let learned = 0;
    let saved = 0;
    let locked = 0;
    for (const f of facts) {
      if (f.learned) learned++;
      else saved++;
      if (f.locked) locked++;
    }
    return { all: facts.length, learned, saved, locked };
  });
  const factToolsShown = $derived(facts.length > 8);
  const shownFacts = $derived.by(() => {
    const q = factToolsShown ? factQuery.trim().toLowerCase() : "";
    const filter = factToolsShown ? factFilter : "all";
    return orderedFacts.filter((f) => {
      if (filter === "learned" && !f.learned) return false;
      if (filter === "saved" && f.learned) return false;
      if (filter === "locked" && !f.locked) return false;
      if (!q) return true;
      return f.text.toLowerCase().includes(q) || (f.kind ?? "").toLowerCase().includes(q);
    });
  });
  const factStarters = [
    "My name is ",
    "I prefer brief, direct answers without filler",
    "I live in ",
  ];
  function pickStarter(text: string) {
    newFact = text;
    newFactEl?.focus();
  }

  // The owner's shortlist (River the default, then Hope, Archer and Mark); the rest of the account's
  // voices sit behind "All voices". Voices you made yourself always show. A library voice works by
  // id even before ElevenLabs lists it on the account, so a pick missing from the list still shows.
  const picks: VoiceInfo[] = [
    { id: "SAz9YHcvj6GT2YYXdXww", name: "River", description: "Relaxed, neutral, informative", category: "premade" },
    { id: "OYTbf65OHHFELVut7v2H", name: "Hope", description: "Natural, clear, calm", category: "professional" },
    { id: "Fahco4VZzobUeiPqni1S", name: "Archer", description: "Grounded, friendly, conversational", category: "professional" },
    { id: "UgBBYS2sOqTuMpoF3BR0", name: "Mark", description: "Natural, conversational", category: "professional" },
  ];
  const isOwn = (v: VoiceInfo) => v.category === "cloned" || v.category === "generated";
  const shown = $derived.by(() => {
    if (showAll) return voices;
    const own = voices.filter(isOwn);
    const chosen = voices.filter((v) => v.id === s.assistantVoice);
    const pick = picks.map((p) => voices.find((v) => v.id === p.id) ?? p);
    return [...new Map([...pick, ...own, ...chosen].map((v) => [v.id, v])).values()];
  });

  /** Bumped by every status load and key change: a reply to an older one is stale (the key it
   *  was asked with may be gone) and is dropped. */
  let statusSeq = 0;
  async function loadStatus() {
    const seq = ++statusSeq;
    // The last visit's copies first (same key only), then fresh ones from ElevenLabs.
    if (!status && lastStatus) status = lastStatus;
    if (!voices.length && lastStatus?.masked && lastStatus.masked === lastVoicesKey && lastVoices.length) voices = lastVoices;
    // Both requests at once: the voice list no longer waits for the account check. Without a key
    // the voice request fails at once on this PC, without going to ElevenLabs.
    const freshVoices = api.elevenVoices();
    freshVoices.catch(() => {});
    const fresh = await api.elevenStatus();
    if (seq !== statusSeq) return;
    status = lastStatus = fresh;
    if (!fresh.masked) {
      voices = lastVoices = [];
      return;
    }
    // Another key since the copy was taken: it belongs to another account.
    if (fresh.masked !== lastVoicesKey) voices = [];
    const key = fresh.masked;
    freshVoices
      .then((v) => {
        if (seq !== statusSeq) return;
        voices = lastVoices = v;
        lastVoicesKey = key;
        voicesErr = "";
      })
      .catch((e) => {
        if (seq === statusSeq) voicesErr = String(e);
      });
  }
  /** Facts and reminders deleted on screen and still waiting on their Undo: left out of the lists
   *  until then, however often they reload. */
  const hiddenFacts = new Set<number>();
  const hiddenReminders = new Set<number>();
  /** Each waiting delete, so leaving the page carries them out. */
  const waiting = new Set<Waiting>();
  const loadMemory = async () => {
    const [f, r] = await Promise.all([api.memoryList(), api.remindersList()]);
    facts = hiddenFacts.size ? f.filter((x) => !hiddenFacts.has(x.id)) : f;
    reminders = hiddenReminders.size ? r.filter((x) => !hiddenReminders.has(x.id)) : r;
  };

  // ---------- coding agents: what this PC has, looked at once each time the page opens ----------
  let agents = $state<CodingAgent[] | null>(null);
  let agentsErr = $state("");
  const ROUTES: CodingRoute[] = ["terminal", "app", "t3code"];
  const ROUTE_WORD: Record<CodingRoute, string> = { terminal: "Terminal", app: "App", t3code: "T3 Code" };
  const ROUTE_PLACE: Record<CodingRoute, string> = { terminal: "a terminal", app: "its desktop app", t3code: "T3 Code" };
  const runs = (a: CodingAgent) => ROUTES.some((r) => a[r].ok);
  function loadAgents() {
    agentsErr = "";
    api
      .codingAgents()
      .then((list) => (agents = list))
      .catch((e) => {
        agents = [];
        agentsErr = String(e);
      });
  }
  /** The tooltip: how it runs on each route, or what would enable it there. */
  function agentDesc(a: CodingAgent) {
    return ROUTES.filter((r) => !a[r].none)
      .map((r) => `${ROUTE_WORD[r]}: ${a[r].ok ? a[r].via : a[r].hint || "not available"}`)
      .join(" · ");
  }
  /** One way to enable an agent that runs nowhere: the chosen route's first, else T3 Code's, else any. */
  function enableHint(a: CodingAgent) {
    const order: CodingRoute[] = [s.codingOpenIn, "t3code", "terminal", "app"];
    return order.filter((r) => !a[r].none).map((r) => a[r].hint).find(Boolean) ?? "";
  }
  function chooseAgent(a: CodingAgent) {
    if (!runs(a)) return;
    store.update((st) => (st.codingAgent = a.id));
  }
  /** When the default agent can't open where tasks open by default, say where it goes instead
   *  (the same choice the backend makes: T3 Code first). */
  const routeNote = $derived.by(() => {
    const a = agents?.find((x) => x.id === s.codingAgent);
    if (!a || !runs(a) || a[s.codingOpenIn].ok) return "";
    const alt = a.t3code.ok ? "t3code" : ROUTES.find((r) => a[r].ok)!;
    return `${a.name} is not available in ${ROUTE_PLACE[s.codingOpenIn]} on this PC, so tasks open in ${ROUTE_PLACE[alt]}.`;
  });

  onMount(() => {
    loadStatus();
    loadModels();
    loadMemory();
    loadAgents();
    try {
      localStorage.setItem(MAP_SEEN, "1");
    } catch {
      /* private storage off: the map simply opens again next time */
    }
    // Reminders fire and the assistant learns things while this page is open: both arrive as
    // events, so nothing polls.
    const off = on<MemoryEventPayload | null>("vellum://memory", (ev) => {
      if (ev?.changes?.length) {
        const ids = ev.changes.filter((c) => c.op === "added" || c.op === "updated").map((c) => c.id);
        if (ids.length) markArrived(ids);
      }
      void loadMemory();
    });
    const offReminders = on("vellum://reminders", () => loadMemory());
    return () => {
      clearTimeout(alarmTimer);
      clearTimeout(pointTimer);
      for (const t of arrivedTimers.values()) clearTimeout(t);
      arrivedTimers.clear();
      off.then((f) => f());
      offReminders.then((f) => f());
      // A delete still waiting on its Undo goes through: its toast outlives the page otherwise.
      for (const w of [...waiting]) void w.commit();
    };
  });

  async function saveKey(e: SubmitEvent) {
    e.preventDefault();
    keyBusy = true;
    keyMsg = "";
    const hadKey = !!status?.masked;
    try {
      statusSeq++;
      status = lastStatus = await api.setElevenKey(keyInput);
      keyInput = "";
      // A newly connected account starts on River; replacing a key keeps the chosen voice.
      if (!hadKey) {
        store.update((st) => {
          st.assistantPlatform = "elevenlabs";
          st.assistantVoice = picks[0].id;
          st.assistantVoiceName = picks[0].name;
        });
      }
      toast("ElevenLabs key verified and saved");
      loadStatus();
    } catch (err) {
      keyMsg = String(err);
    } finally {
      keyBusy = false;
    }
  }
  async function removeKey() {
    statusSeq++;
    status = lastStatus = await api.setElevenKey("");
    voices = lastVoices = [];
    lastVoicesKey = null;
    toast("ElevenLabs key removed", "info");
  }

  function choose(v: VoiceInfo) {
    store.update((st) => {
      st.assistantVoice = v.id;
      st.assistantVoiceName = v.name;
    });
  }

  // ---------- OpenRouter voices ----------
  let models = $state<SpeechModel[]>([]);
  let modelsErr = $state("");
  let allModels = $state(false);
  let voiceFilter = $state("");
  const loadModels = () =>
    api
      .speechModels()
      .then((m) => {
        models = m;
        modelsErr = "";
      })
      .catch((e) => (modelsErr = String(e)));
  const model = $derived(models.find((m) => m.id === s.assistantOrModel));
  /** Collapsed: the recommended models, plus the chosen one if it isn't among them. */
  const shortlist = $derived(models.filter((m) => m.recommended || m.id === s.assistantOrModel));
  const groups = $derived(byProvider(models));
  const orVoices = $derived(voicesOf(model));
  /** Past this many voices the list gets a filter box, and shows at most VOICE_CAP until filtered. */
  const FILTER_AT = 12;
  const VOICE_CAP = 48;
  const filtered = $derived.by(() => {
    const q = voiceFilter.trim().toLowerCase();
    if (!q) return orVoices;
    return orVoices.filter((v) => `${v.id} ${v.name} ${v.detail}`.toLowerCase().includes(q));
  });
  const visibleVoices = $derived.by(() => {
    const list = voiceFilter.trim() ? filtered : filtered.slice(0, VOICE_CAP);
    // The chosen voice always shows, even past the cap.
    const chosen = orVoices.find((v) => v.id === s.assistantOrVoice);
    return chosen && !list.includes(chosen) && !voiceFilter.trim() ? [chosen, ...list] : list;
  });
  function chooseModel(m: SpeechModel) {
    store.update((st) => {
      st.assistantOrModel = m.id;
      st.assistantOrVoice = voiceFor(m, st.assistantOrVoice);
    });
    voiceFilter = "";
  }
  function chooseOrVoice(id: string) {
    store.update((st) => {
      st.assistantOrVoice = id;
    });
  }
  /** "Voice 3150" isn't a name to introduce itself by. */
  const sayable = (name: string) => (/\d/.test(name) ? "" : name);

  // ---------- previews ----------
  // One sample plays at a time: starting another stops the first (the backend interrupts it), and
  // a playing sample's button is Stop. voice_preview resolves when playback ends, so the button
  // goes back to Play by itself. `run` tells an old preview's finish from the current one's.
  let run = 0;
  async function play(key: string, opts: PreviewOptions, save = false) {
    if (playing === key) {
      run++;
      playing = null;
      api.stopSpeaking().catch(() => {});
      return;
    }
    const mine = ++run;
    playing = key;
    try {
      // The sample reads saved settings, so the volume and speed on screen are saved first.
      if (save) await api.saveSettings($state.snapshot(store.settings) as Settings);
      await api.voicePreview(opts);
    } catch (e) {
      if (run === mine) toast(String(e), "error");
    } finally {
      if (run === mine) playing = null;
    }
  }
  /** The chosen voice at the volume and speed on screen. */
  const sample = () =>
    play("sample", { name: s.assistantPlatform === "openrouter" ? sayable(voiceLabel(s.assistantOrVoice).name) : s.assistantVoiceName }, true);
  const preview = (v: VoiceInfo) => play(`el:${v.id}`, { platform: "elevenlabs", voice: v.id, name: v.name });
  const previewOr = (v: { id: string; name: string }) =>
    play(`or:${v.id}`, { platform: "openrouter", model: s.assistantOrModel, voice: v.id, name: sayable(v.name) });

  // ---------- the ask composer ----------
  let question = $state("");
  let asking = $state(false);
  let askEl = $state<HTMLInputElement>();
  async function ask(e: SubmitEvent) {
    e.preventDefault();
    asking = true;
    try {
      await api.askText(question);
      question = "";
      loadMemory();
    } catch (err) {
      toast(String(err), "error");
    } finally {
      asking = false;
    }
  }

  async function addFact(e: SubmitEvent) {
    e.preventDefault();
    if (!newFact.trim()) return;
    const saved = await api.memoryAdd(newFact);
    if (!saved) {
      toast("Memory is full — delete or unlock a fact to add another", "error");
      return;
    }
    newFact = "";
    loadMemory();
  }
  async function keepFact(f: Fact) {
    await api.memoryKeep(f.id);
    loadMemory();
  }
  async function saveEdit(f: Fact) {
    if (editText.trim() && editText.trim() !== f.text) await api.memoryUpdate(f.id, editText);
    editing = null;
    loadMemory();
  }
  async function lock(f: Fact) {
    await api.memoryLock(f.id, !f.locked);
    loadMemory();
  }
  /** Deleting a fact takes it off the list and offers Undo; it is deleted for real when the Undo
   *  runs out, the page is left or the window closes (lib/undo.ts). */
  function forget(f: Fact) {
    if (hiddenFacts.has(f.id)) return;
    const w: Waiting = undoable("Fact deleted", {
      hide: () => {
        hiddenFacts.add(f.id);
        facts = facts.filter((x) => x.id !== f.id);
        if (editing === f.id) editing = null;
      },
      restore: () => {
        waiting.delete(w);
        hiddenFacts.delete(f.id);
        void loadMemory();
      },
      commit: async () => {
        waiting.delete(w);
        await api.memoryDelete(f.id);
        hiddenFacts.delete(f.id);
      },
    });
    waiting.add(w);
  }
  /** A one-off, or one already done or missed, leaves the list with an Undo; a whole series asks
   *  first. */
  let deletingSeries = $state<Reminder | null>(null);
  let confirmSeries = $state(false);
  function askCancel(r: Reminder) {
    if (r.repeat && !r.done) {
      deletingSeries = r;
      confirmSeries = true;
    } else removeReminder(r);
  }
  function removeReminder(r: Reminder) {
    if (hiddenReminders.has(r.id)) return;
    // One about to go off is deleted at once: held for its Undo, it would still ring.
    if (!r.done && new Date(r.due).getTime() - Date.now() < UNDO_MS + 2000) return void cancelReminder(r);
    const w: Waiting = undoable(r.done ? "Removed from list" : `${kindName(r)} deleted`, {
      hide: () => {
        hiddenReminders.add(r.id);
        reminders = reminders.filter((x) => x.id !== r.id);
      },
      restore: () => {
        waiting.delete(w);
        hiddenReminders.delete(r.id);
        void loadMemory();
      },
      commit: async () => {
        waiting.delete(w);
        await api.reminderCancel(r.id);
        hiddenReminders.delete(r.id);
      },
    });
    waiting.add(w);
  }
  async function cancelReminder(r: Reminder) {
    await api.reminderCancel(r.id);
    toast(r.done ? "Removed from list" : `${kindName(r)} deleted`, "info");
    loadMemory();
  }

  // ---------- reminders and alarms ----------
  // One clock everywhere ("9:30 AM"), and a day in words: Today, Tomorrow, or "Sat, Nov 28".
  const clock = (iso: string | Date) => clockTime(new Date(iso));
  function dayWord(iso: string | Date): string {
    const d = new Date(iso);
    const today = new Date();
    const tomorrow = new Date(today.getFullYear(), today.getMonth(), today.getDate() + 1);
    if (d.toDateString() === today.toDateString()) return "Today";
    if (d.toDateString() === tomorrow.toDateString()) return "Tomorrow";
    return d.toLocaleDateString([], { weekday: "short", day: "numeric", month: "short" });
  }
  const when = (iso: string | Date) => `${dayWord(iso)} at ${clock(iso)}`;
  /** The same inside a sentence: "ends today at 9:30 AM". */
  const whenIn = (iso: string) => when(iso).replace(/^(Today|Tomorrow)/, (w) => w.toLowerCase());

  const DAY_CODES = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
  const DAY_SHORT = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  const DAY_LONG = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
  const DAY_LETTER = ["M", "T", "W", "T", "F", "S", "S"];

  /** A repeat rule in words: "Weekdays at 7:00", "Mon and Wed at 7:00", "Every 30 min". */
  function rule(r: Reminder): string {
    const at = clock(r.due);
    if (r.repeat === "daily") return `Every day at ${at}`;
    if (r.repeat === "weekdays") return `Weekdays at ${at}`;
    if (r.repeat === "weekends") return `Weekends at ${at}`;
    if (r.repeat.startsWith("weekly:")) {
      const days = r.repeat.slice(7).split(",").map((c) => DAY_SHORT[DAY_CODES.indexOf(c)] ?? c);
      if (days.length === 1) return `${new Date(r.due).toLocaleDateString([], { weekday: "long" })}s at ${at}`;
      return `${days.slice(0, -1).join(", ")} and ${days.at(-1)} at ${at}`;
    }
    const every = /^every:(\d+)([mh])$/.exec(r.repeat);
    if (every) {
      const n = +every[1];
      if (every[2] === "h") return n === 1 ? "Every hour" : `Every ${n} hours`;
      return `Every ${n} min`;
    }
    return "";
  }
  function schedule(r: Reminder): string {
    if (r.done) return "";
    if (r.timer) return `Timer ends ${whenIn(r.due)}`;
    if (!r.repeat) return when(r.due);
    if (r.paused) return `${rule(r)} · paused`;
    // The rule already says the time; the next one only needs its day ("· tomorrow", "· next Sat, Nov 28").
    if (!r.repeat.startsWith("every:")) {
      const day = dayWord(r.due);
      return `${rule(r)} · ${day === "Today" || day === "Tomorrow" ? day.toLowerCase() : `next ${day}`}`;
    }
    return `${rule(r)} · next ${whenIn(r.due)}`;
  }
  const kindName = (r: Reminder) => (r.timer ? "Timer" : r.kind === "alarm" ? "Alarm" : "Reminder");
  async function pauseReminder(r: Reminder, paused: boolean) {
    await api.reminderPause(r.id, paused);
    loadMemory();
  }

  /** The alarm sample plays once (two seconds); the button shows Stop until it ends. */
  let alarmPlaying = $state(false);
  let alarmTimer: number | undefined;
  function hearAlarm() {
    clearTimeout(alarmTimer);
    if (alarmPlaying) {
      alarmPlaying = false;
      api.alarmPreviewStop().catch(() => {});
      return;
    }
    alarmPlaying = true;
    api.alarmPreview(s.alarmVolume).catch(() => {});
    alarmTimer = window.setTimeout(() => (alarmPlaying = false), 2000);
  }

  let adding = $state(false);
  let fKind = $state<Reminder["kind"]>("reminder");
  let fText = $state("");
  let fRepeat = $state<"once" | "daily" | "weekdays" | "weekends" | "days">("once");
  let fDays = $state([true, false, true, false, false, false, false]);
  let fDate = $state("");
  let fTime = $state("");
  let fErr = $state("");
  let fBusy = $state(false);
  const pad = (n: number) => String(n).padStart(2, "0");
  function openAdd() {
    const next = new Date(Date.now() + 60 * 60 * 1000);
    next.setMinutes(0, 0, 0);
    fDate = `${next.getFullYear()}-${pad(next.getMonth() + 1)}-${pad(next.getDate())}`;
    fTime = `${pad(next.getHours())}:00`;
    fText = "";
    fErr = "";
    adding = true;
  }
  const repeatCode = $derived(
    fRepeat === "once" ? "" : fRepeat === "days" ? `weekly:${DAY_CODES.filter((_, i) => fDays[i]).join(",")}` : fRepeat,
  );
  const formOk = $derived(
    !!fTime && (fRepeat !== "once" || !!fDate) && (fRepeat !== "days" || fDays.some(Boolean)) && (fKind === "alarm" || !!fText.trim()),
  );
  /** A repeating one's first time, as the backend will pick it: the next matching day at the
   *  time, today included while that time is still ahead. */
  const nextAt = $derived.by(() => {
    if (fRepeat === "once" || !/^\d{2}:\d{2}$/.test(fTime)) return null;
    const [h, m] = fTime.split(":").map(Number);
    const now = new Date();
    for (let i = 0; i < 8; i++) {
      const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() + i, h, m);
      if (d <= now) continue;
      const wd = (d.getDay() + 6) % 7; // Monday first, as DAY_CODES
      const fits = fRepeat === "daily" || (fRepeat === "weekdays" ? wd < 5 : fRepeat === "weekends" ? wd >= 5 : fDays[wd]);
      if (fits) return d;
    }
    return null;
  });
  async function addReminder(e: SubmitEvent) {
    e.preventDefault();
    if (!formOk || fBusy) return;
    fBusy = true;
    fErr = "";
    // For a repeating one only the time matters; the backend starts it at its next occurrence.
    const now = new Date();
    const date = fRepeat === "once" ? fDate : `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
    try {
      const r = await api.reminderAdd(fText.trim(), `${date}T${fTime}`, repeatCode, fKind);
      adding = false;
      toast(`${kindName(r)} set · ${r.repeat ? rule(r) : when(r.due)}`);
      loadMemory();
    } catch (err) {
      fErr = String(err);
    } finally {
      fBusy = false;
    }
  }
  const credits = $derived(status?.account ? Math.max(0, status.account.limit - status.account.used) : null);
  const tries = [
    "What's the weather this weekend?",
    "Open Spotify and play",
    "Set a timer for ten minutes",
    "Remind me at five to call Maya",
    "Wake me up at seven on weekdays",
    "Add oat milk to my grocery list",
    "Research the best heat pumps for cold winters",
    "Snap this window to the left",
    "Turn on dark mode",
    "In Notepad, turn on word wrap",
    "What does this error mean?",
    "Remember that my manager is Maya",
    "Turn the volume down a bit",
  ];
  // Three at a time in the composer; More ideas moves on through all thirteen, round and round.
  const TRY_SHOWN = 3;
  let tryAt = $state(0);
  const someTries = $derived(Array.from({ length: TRY_SHOWN }, (_, i) => tries[(tryAt + i) % tries.length]));
  function pickTry(t: string) {
    question = t;
    askEl?.focus();
  }
  const upcoming = $derived(reminders.filter((r) => !r.done && !r.paused).length);
</script>

<!-- The top bar: the page's four views, and the Ask shortcut beside them. The breadcrumb names the
     view ("Assistant / Voice"). -->
<PageActions
  crumb={VIEWS.find((v) => v.value === view)?.label}
  count={view === "memory" && s.assistantMemory ? facts.length : null}
  countLabel={view === "memory" && s.assistantMemory ? `${facts.length} ${facts.length === 1 ? "fact" : "facts"}` : undefined}
>
  <Segmented label="Assistant view" value={view} onchange={show} options={VIEWS} />
  <div
    class="head-keys tb-keys"
    title="Ask"
    data-tip-desc="Hold in any app and speak your request. Press again within a minute to follow up."
    data-tip-keys={s.askHotkey.keys.join("+")}
  >
    <span>Ask</span>
    <Keys keys={s.askHotkey.keys} size="sm" tone="ask" />
  </div>
</PageActions>

<!-- The top bar names the page and the view; each view opens on one line of what it holds (the
     overview keeps the Ask intro). -->
{#if view === "overview"}
  <p class="lede page-lede">
    Hold the Ask shortcut to speak a request. Vellum answers out loud, runs tasks on this PC, and remembers saved facts. Press Ask again within a minute to follow up.
  </p>
{:else if view === "voice"}
  <p class="lede page-lede">Configure how the assistant speaks answers: voice provider, voice selection, volume, and speed.</p>
{:else if view === "memory"}
  <p class="lede page-lede">Facts the assistant uses to personalize answers. Select a fact to edit it, or lock it to keep it permanently.</p>
{:else}
  <p class="lede page-lede">Reminders, alarms, and timers created by voice or added here. Repeating items can be paused.</p>
{/if}

{#key view}
  <div class="view">
    {#if view === "overview"}
      <!-- The ask composer: a question line over a strip of things to try. -->
      <form class="composer" class:asking onsubmit={ask}>
        <div class="ask-line">
          <span class="ask-glyph" aria-hidden="true"><Icon name="spark" size={16} /></span>
          <input class="ask-in" bind:this={askEl} placeholder="Type a question or command to test the assistant" bind:value={question} aria-label="Ask the assistant" />
          <button class="btn primary" type="submit" disabled={!question.trim() || asking}>{#if asking}<Loader />Asking…{:else}Ask<Icon name="arrowRight" size={14} />{/if}</button>
        </div>
        <div class="tries">
          <span class="tries-k">Try</span>
          {#key tryAt}
            <ul aria-label="Example prompts">
              {#each someTries as t (t)}<li><button type="button" title={t} onclick={() => pickTry(t)}>“{t}”</button></li>{/each}
            </ul>
          {/key}
          <button
            type="button"
            class="btn xs quiet icon more-tries"
            title="More examples"
            data-tip-desc="Cycle through {tries.length} example prompts."
            aria-label="Show more example prompts"
            onclick={() => (tryAt = (tryAt + TRY_SHOWN) % tries.length)}><Icon name="refresh" size={13} /></button
          >
        </div>
      </form>

      <section class="how" class:open={mapOpen}>
        <button class="how-head" aria-expanded={mapOpen} aria-controls="assistant-map" onclick={() => (mapOpen = !mapOpen)}>
          <span class="how-title">How the assistant works</span>
          <span class="how-line">Speak a request, Vellum runs the right tools, and answers out loud</span>
          <span class="chev" aria-hidden="true"><Icon name="chevron" size={13} /></span>
        </button>
        {#if mapOpen}
          <div id="assistant-map" class="how-body" transition:drawer>
            <AssistantMap keys={s.askHotkey.keys} />
          </div>
        {/if}
      </section>

      <h2 class="group-title">Capabilities</h2>
      <div class="rows">
        <div class="row">
          <div>
            <div class="row-label">On this PC</div>
            <div class="row-help">Apps, Windows settings, media, window layout, timers, alarms, reminders, and notes. Sleep, restart, and shut down always ask for confirmation.</div>
          </div>
          <div class="row-control"><span class="always"><Icon name="check" size={13} />Always on</span></div>
        </div>
        <div class="row">
          <div>
            <div class="row-label">App control</div>
            <div class="row-help">Clicks and types in other apps while highlighting each step on screen. Sending, posting, deleting, or purchasing always asks for confirmation. Press Esc to stop.</div>
          </div>
          <div class="row-control"><span class="always"><Icon name="check" size={13} />Always on</span></div>
        </div>
        <div class="row">
          <div><div class="row-label">Search the web</div><div class="row-help">Look up news, prices, scores, and recent information with sources. OpenRouter bills each search.</div></div>
          <div class="row-control"><Switch label="Search the web" bind:checked={s.askWebSearch} onchange={save} /></div>
        </div>
        <div class="row">
          <div>
            <div class="row-label">Deep research</div>
            <div class="row-help">Say “research…” to search and read sources in the background, then save a cited report in Notes. Takes 1–3 minutes depending on depth and costs a few cents (up to ~30¢ for deep research).</div>
          </div>
          <div class="row-control"><Switch label="Deep research" bind:checked={s.askResearch} onchange={save} /></div>
        </div>
        <div class="row">
          <div><div class="row-label">Screen context</div><div class="row-help">When you refer to "this" or "what's on screen", Vellum captures a screenshot of the active window.</div></div>
          <div class="row-control"><Switch label="Screen context" bind:checked={s.screenContextForAsk} onchange={save} /></div>
        </div>
        <div class="row">
          <div>
            <div class="row-label">Circle to point</div>
            <div class="row-help">Hold Ask and circle anything on screen with your mouse while saying "this" or "that". Circles are numbered in order; scribble over one to remove it. Each circle sends a close-up and its text.</div>
          </div>
          <div class="row-control"><Switch label="Circle to point" bind:checked={s.circleToPoint} onchange={save} /></div>
        </div>
        <div class="row stack">
          <div class="voice-head agents-head">
            <div>
              <div class="row-label">Coding agents</div>
              <div class="row-help">
                Say "Have Gemini fix the failing test in Vellum" to start that agent in your project. Name any agent below, or add "in T3 Code" or "in the desktop app" to pick where it opens; otherwise your default below is used.
              </div>
            </div>
            <Segmented
              label="Default target"
              bind:value={s.codingOpenIn}
              onchange={save}
              options={[
                { value: "terminal", label: "Terminal" },
                { value: "app", label: "Desktop app" },
                { value: "t3code", label: "T3 Code" },
              ]}
            />
          </div>
          {#if agents === null}
            <div class="row-help loading"><Loader /> Detecting coding agents…</div>
          {:else if agentsErr}
            <p class="msg"><Icon name="alert" size={14} />Could not detect coding agents: {agentsErr}. <button class="link" onclick={loadAgents}>Try again</button></p>
          {:else}
            <ul class="agents" aria-label="Default coding agent">
              {#each agents as a (a.id)}
                {@const ready = runs(a)}
                <li class:on={ready && s.codingAgent === a.id} class:off={!ready}>
                  <button
                    class="pick"
                    onclick={() => chooseAgent(a)}
                    aria-pressed={ready && s.codingAgent === a.id}
                    aria-disabled={!ready}
                    title={a.subtitle && a.subtitle !== "T3 Code" ? `${a.name} · ${a.subtitle}` : a.name}
                    data-tip-desc={agentDesc(a)}
                  >
                    <BrandTile id={a.brand} name={a.name} size={30} />
                    <span class="pick-text">
                      <span class="name">{a.name}{#if a.subtitle}<span class="sub">{a.subtitle}</span>{/if}</span>
                      {#if ready}
                        <span class="routes">
                          {#each ROUTES as r (r)}
                            {#if !a[r].none}
                              <span class="route" class:ok={a[r].ok}><Icon name={a[r].ok ? "check" : "minus"} size={11} />{ROUTE_WORD[r]}</span>
                            {/if}
                          {/each}
                        </span>
                      {:else}
                        <span class="desc">{enableHint(a)}</span>
                      {/if}
                    </span>
                    {#if ready}<span class="radio" aria-hidden="true"></span>{/if}
                  </button>
                </li>
              {/each}
            </ul>
            {#if routeNote}<div class="row-help route-note"><Icon name="info" size={13} />{routeNote}</div>{/if}
          {/if}
        </div>
        <div class="row">
          <div><div class="row-label">Memory</div><div class="row-help">Remember lasting facts about you and apply them to future answers. Stored locally on this PC.</div></div>
          <div class="row-control"><Switch label="Memory" bind:checked={s.assistantMemory} onchange={save} /></div>
        </div>
        {#if s.assistantMemory}
          <div class="row">
            <div>
              <div class="row-label">Learn from conversations</div>
              <div class="row-help">After each answer, Vellum saves lasting details about you — people, projects, routines, or preferences — and skips one-off requests. Learned facts fade after six months unless referenced again or locked.</div>
            </div>
            <div class="row-control"><Switch label="Learn from conversations" bind:checked={s.assistantAutoMemory} onchange={save} /></div>
          </div>
          {#if s.assistantAutoMemory}
            <div class="row sub-row">
              <div>
                <div class="row-label">Learn from dictation</div>
                <div class="row-help">Also watch dictated text for clear first-person facts about you (skips password managers and private windows) and batch them quietly. Off by default.</div>
              </div>
              <div class="row-control"><Switch label="Learn from dictation" bind:checked={s.assistantDictationMemory} onchange={save} /></div>
            </div>
          {/if}
        {/if}
      </div>
    {:else if view === "voice"}
      <!-- The view's own heading names it, so its one group goes untitled. -->
      <div class="rows">
        <div class="row">
          <div><div class="row-label">Speak answers</div><div class="row-help">When off, answers appear as text only.</div></div>
          <div class="row-control"><Switch label="Speak answers" bind:checked={s.assistantSpeak} onchange={save} /></div>
        </div>

        <div class="row">
          <div>
            <div class="row-label">Voice provider</div>
            <div class="row-help">
              {s.assistantPlatform === "openrouter" ? "Uses your saved OpenRouter API key." : "Uses your ElevenLabs API key."} Falls back to the Windows voice if unavailable.
            </div>
          </div>
          <div class="row-control">
            <Segmented
              label="Voice provider"
              bind:value={s.assistantPlatform}
              onchange={save}
              options={[
                { value: "openrouter", label: "OpenRouter" },
                { value: "elevenlabs", label: "ElevenLabs (your key)" },
              ]}
            />
          </div>
        </div>

        {#if s.assistantPlatform === "openrouter"}
          <div class="row stack">
            <div class="voice-head">
              <div>
                <div class="row-label">Model</div>
                <div class="row-help">Prices are per hour of speech, billed to your OpenRouter credit.</div>
              </div>
              {#if models.length > shortlist.length || allModels}
                <button class="btn sm quiet more" onclick={() => (allModels = !allModels)} aria-expanded={allModels}
                  >{allModels ? "Recommended only" : `Show all ${models.length} models`}<Icon name="arrowRight" size={13} /></button
                >
              {/if}
            </div>
            {#if modelsErr && !models.length}
              <p class="msg"><Icon name="alert" size={14} />Could not load OpenRouter voices: {modelsErr} <button class="link" onclick={loadModels}>Try again</button></p>
            {:else if !models.length}
              <div class="row-help loading"><Loader /> Loading voices…</div>
            {:else}
              {#snippet modelCard(m: SpeechModel)}
                <li class:on={s.assistantOrModel === m.id}>
                  <button class="pick" onclick={() => chooseModel(m)} aria-pressed={s.assistantOrModel === m.id}>
                    <span class="radio" aria-hidden="true"></span>
                    <span class="pick-text">
                      <span class="name">{m.name}{#if allModels && m.recommended}<em>Recommended</em>{/if}<span class="price num">{pricePerHour(m)}</span></span>
                      <span class="desc">{allModels ? "" : `${m.provider} · `}{m.note ?? "Speed not measured"}</span>
                    </span>
                  </button>
                </li>
              {/snippet}
              {#if allModels}
                {#each groups as [provider, list] (provider)}
                  <div class="provider">{provider}</div>
                  <ul class="voices models">
                    {#each list as m (m.id)}{@render modelCard(m)}{/each}
                  </ul>
                {/each}
              {:else}
                <ul class="voices models">
                  {#each shortlist as m (m.id)}{@render modelCard(m)}{/each}
                </ul>
              {/if}
            {/if}
          </div>

          {#if model}
            <div class="row stack">
              <div class="voice-head">
                <div class="row-label">Voice <span class="val">{model.name}, {orVoices.length} {orVoices.length === 1 ? "voice" : "voices"}</span></div>
                {#if orVoices.length > FILTER_AT}
                  <label class="search-field filter">
                    <Icon name="search" size={14} />
                    <input class="input sm" type="search" placeholder="Filter voices" bind:value={voiceFilter} aria-label="Filter voices" spellcheck="false" />
                  </label>
                {/if}
              </div>
              {#if !visibleVoices.length}
                <div class="row-help">No voices match "{voiceFilter}".</div>
              {:else}
                <ul class="voices">
                  {#each visibleVoices as v (v.id)}
                    {@const key = `or:${v.id}`}
                    <li class:on={s.assistantOrVoice === v.id} class:speaking={playing === key}>
                      <button class="pick" onclick={() => chooseOrVoice(v.id)} aria-pressed={s.assistantOrVoice === v.id} title={v.id}>
                        <span class="radio" aria-hidden="true"></span>
                        <span class="pick-text">
                          <span class="name">{v.name}</span>
                          {#if v.detail}<span class="desc">{v.detail}</span>{/if}
                        </span>
                      </button>
                      {@render playBtn(key, v.name, () => previewOr(v))}
                    </li>
                  {/each}
                </ul>
                {#if !voiceFilter.trim() && filtered.length > VOICE_CAP}
                  <div class="row-help">Showing {VOICE_CAP} of {filtered.length} voices (English first). Type to filter the full list.</div>
                {/if}
              {/if}
            </div>
          {/if}
        {:else}
          <div class="row stack">
            <div>
              <div class="row-label">ElevenLabs API key</div>
              <div class="row-help">
                {#if !status}<span class="checking"><Loader />Checking…</span>
                {:else if status.masked && status.account}
                  Connected, {status.account.tier} plan.
                  {#if credits != null}<span class="num">{credits.toLocaleString()}</span> credits left this month, about {Math.round((credits * 2) / 250).toLocaleString()} spoken answers.{/if}
                  {#if status.fromEnv}Using ELEVENLABS_API_KEY from your environment.{/if}
                {:else if status.masked && status.error}
                  <span class="bad">{status.error}</span> Answers fall back to the Windows voice until resolved.
                {:else}
                  Without an ElevenLabs key, answers fall back to the Windows voice. Connects using your own ElevenLabs account.
                  <button class="link" onclick={() => api.openUrl("https://elevenlabs.io/app/settings/api-keys")}>Create API key</button>
                {/if}
              </div>
            </div>
            {#if status && !status.fromEnv}
              <form class="keyform" onsubmit={saveKey}>
                <input class="input" type="password" autocomplete="off" spellcheck="false" placeholder={status.masked ? "Paste new API key" : "ElevenLabs API key"} bind:value={keyInput} aria-label="ElevenLabs API key" />
                <button class="btn primary" type="submit" disabled={!keyInput.trim() || keyBusy}>{#if keyBusy}<Loader />Checking…{:else}Verify and save{/if}</button>
                {#if status.masked}<button class="btn quiet danger" type="button" onclick={removeKey}>Remove</button>{/if}
              </form>
              {#if keyMsg}<p class="msg" role="status"><Icon name="alert" size={14} />{keyMsg}</p>{/if}
            {/if}
          </div>

          {#if status?.masked}
            <div class="row stack">
              <div class="voice-head">
                <div class="row-label">Voice</div>
                {#if !voicesErr && voices.length && (voices.length > shown.length || showAll)}
                  <button class="btn sm quiet more" onclick={() => (showAll = !showAll)}
                    >{showAll ? "Fewer voices" : `All ${voices.length} voices`}<Icon name="arrowRight" size={13} /></button
                  >
                {/if}
              </div>
              {#if voicesErr}<p class="msg"><Icon name="alert" size={14} />Could not load voices: {voicesErr}</p>
              {:else if !voices.length}<div class="row-help loading"><Loader /> Loading voices…</div>
              {:else}
                <ul class="voices">
                  {#each shown as v (v.id)}
                    {@const key = `el:${v.id}`}
                    <li class:on={s.assistantVoice === v.id} class:speaking={playing === key}>
                      <button class="pick" onclick={() => choose(v)} aria-pressed={s.assistantVoice === v.id}>
                        <span class="radio" aria-hidden="true"></span>
                        <span class="pick-text">
                          <span class="name">{v.name}{#if isOwn(v)}<em>Yours</em>{/if}</span>
                          <span class="desc">{v.description || v.category}</span>
                        </span>
                      </button>
                      {@render playBtn(key, v.name, () => preview(v))}
                    </li>
                  {/each}
                </ul>
              {/if}
            </div>
            <div class="row">
              <div><div class="row-label">Quality</div><div class="row-help">Natural supports 94 languages. Fastest starts sooner, in 32.</div></div>
              <div class="row-control">
                <Segmented
                  label="Voice quality"
                  bind:value={s.assistantTtsModel}
                  onchange={save}
                  options={[
                    { value: "eleven_v4_turbo", label: "Natural" },
                    { value: "eleven_flash_v2_5", label: "Fastest" },
                  ]}
                />
              </div>
            </div>
          {/if}
        {/if}

        <div class="row">
          <div>
            <div class="row-label">Volume <span class="val num">{Math.round(s.assistantVolume * 100)}%</span></div>
            <div class="row-help">Playback volume for spoken answers, relative to Windows volume.</div>
          </div>
          <div class="row-control slide">
            <Slider label="Voice volume" min={0.05} max={1} step={0.05} width={200} bind:value={s.assistantVolume} format={(v) => `${Math.round(v * 100)}%`} onchange={save} />
            <button
              class="btn sm icon"
              class:live={playing === "sample"}
              title={playing === "sample" ? "Stop" : "Preview voice"}
              aria-label={playing === "sample" ? "Stop preview" : "Preview voice at current volume and speed"}
              onclick={sample}><Icon name={playing === "sample" ? "stop" : "play"} size={13} /></button
            >
          </div>
        </div>
        <div class="row">
          <div>
            <div class="row-label">Speed <span class="val num">{s.assistantSpeed.toFixed(2)}×</span></div>
            <div class="row-help">Normal speed is 1× (range 0.8× to 1.5×). Beyond the provider's native range, speed is adjusted on this PC while preserving pitch.</div>
          </div>
          <div class="row-control slide">
            <Slider
              label="Speaking speed"
              min={0.8}
              max={1.5}
              step={0.05}
              width={200}
              bind:value={s.assistantSpeed}
              format={(v) => `${v.toFixed(2)} times`}
              ticks={[{ at: 1, text: "1×" }, { at: 1.25, text: "1.25×" }, { at: 1.5, text: "1.5×" }]}
              onchange={save}
            />
            <span class="btn-slot" aria-hidden="true"></span>
          </div>
        </div>
        <div class="row">
          <div><div class="row-label">Lower other audio while speaking</div><div class="row-help">Media volume drops to 25% while the assistant speaks, then restores.</div></div>
          <div class="row-control"><Switch label="Lower other audio" bind:checked={s.assistantDuck} onchange={save} /></div>
        </div>
      </div>
    {:else if view === "memory"}
      <div class="rows mem-settings">
        <div class="row">
          <div><div class="row-label">Memory</div><div class="row-help">Remember lasting facts about you and apply them to future answers. Stored locally on this PC.</div></div>
          <div class="row-control"><Switch label="Memory" bind:checked={s.assistantMemory} onchange={save} /></div>
        </div>
        <div class="row" class:dim={!s.assistantMemory}>
          <div>
            <div class="row-label">Learn from conversations</div>
            <div class="row-help">
              {#if s.assistantMemory}
                Automatically save lasting details from your own words (people, places, work, routines, tools, or preferences) and skip one-off tasks. Learned facts fade after six months unless referenced again or locked.
              {:else}
                Turn on Memory above to learn automatically from conversations.
              {/if}
            </div>
          </div>
          <div class="row-control"><Switch label="Learn from conversations" bind:checked={s.assistantAutoMemory} disabled={!s.assistantMemory} onchange={save} /></div>
        </div>
        <div class="row sub-row" class:dim={!s.assistantMemory || !s.assistantAutoMemory}>
          <div>
            <div class="row-label">Learn from dictation</div>
            <div class="row-help">
              {#if s.assistantMemory && s.assistantAutoMemory}
                Quietly catch plain first-person facts you dictate (skips password managers and private windows) and batch them in the background. Off by default.
              {:else}
                Turn on Memory and Learn from conversations to enable learning from dictation.
              {/if}
            </div>
          </div>
          <div class="row-control"><Switch label="Learn from dictation" bind:checked={s.assistantDictationMemory} disabled={!s.assistantMemory || !s.assistantAutoMemory} onchange={save} /></div>
        </div>
      </div>

      {#if s.assistantMemory}
        <h2 class="group-title">Saved facts</h2>
        <form class="quick" onsubmit={addFact}>
          <input class="input" bind:this={newFactEl} placeholder="Add a fact for the assistant to remember" bind:value={newFact} aria-label="Add a fact" />
          <button class="btn primary" type="submit" disabled={!newFact.trim()}><Icon name="plus" size={14} />Add</button>
        </form>
        {#if factToolsShown}
          <div class="fact-tools">
            <div class="fact-chips" role="group" aria-label="Filter facts">
              {#each [
                { id: "all", label: "All", n: factCounts.all },
                { id: "learned", label: "Learned", n: factCounts.learned },
                { id: "saved", label: "Saved", n: factCounts.saved },
                { id: "locked", label: "Locked", n: factCounts.locked },
              ] as c (c.id)}
                <button
                  type="button"
                  class="fchip"
                  class:on={factFilter === c.id}
                  aria-pressed={factFilter === c.id}
                  onclick={() => (factFilter = c.id as FactFilter)}
                >{c.label}<span class="n num">{c.n}</span></button>
              {/each}
            </div>
            <label class="search-field fact-search">
              <Icon name="search" size={14} />
              <input class="input sm" type="search" bind:value={factQuery} placeholder="Filter facts" aria-label="Filter facts" spellcheck="false" />
            </label>
          </div>
        {/if}
        <ul class="rows facts">
          {#each shownFacts as f (f.id)}
            <li
              class="fact"
              class:locked={f.locked}
              class:arrived={arrivedFacts.has(f.id)}
              transition:row={{ on: factFilter === "all" && !factQuery.trim() }}
            >
              {#if editing === f.id}
                <form class="edit" onsubmit={(e) => { e.preventDefault(); saveEdit(f); }}>
                  <!-- svelte-ignore a11y_autofocus -->
                  <input class="input" bind:value={editText} autofocus aria-label="Edit fact" onkeydown={(e) => e.key === "Escape" && (editing = null)} />
                  <button class="btn sm primary" type="submit">Save</button>
                </form>
              {:else}
                <button class="fact-text" onclick={() => { editing = f.id; editText = f.text; }} title="Edit">{f.text}</button>
                <!-- One slot at the row's end: the note's metadata at rest, its actions over it on
                     hover or focus, so nothing shifts and every row ends on the same inset. -->
                <span class="fact-end">
                  <span class="fact-meta">
                    {#if f.learned}<span class="learned" title={f.source === "dictation" ? "Learned from dictation" : "Learned from a conversation"}><Icon name="spark" size={12} />Learned</span>{/if}
                    {#if f.locked}<span class="locked-mark" title="Locked: will not fade or change automatically"><Icon name="lock" size={12} />Locked</span>{/if}
                  </span>
                  <span class="fact-acts">
                    {#if f.learned}
                      <button
                        class="btn sm quiet keep"
                        onclick={() => keepFact(f)}
                        title="Keep as a saved fact"
                        data-tip-desc="Promote this learned fact to saved so it won't auto-expire."
                        aria-label="Keep fact"
                      ><Icon name="check" size={13} />Keep</button>
                    {/if}
                    <button class="btn sm quiet icon lock" class:on={f.locked} onclick={() => lock(f)} title={f.locked ? "Unlock fact" : "Lock fact so it never fades or changes automatically"} aria-label="Lock fact" aria-pressed={f.locked}>
                      <Icon name="lock" size={14} />
                    </button>
                    <button class="btn sm quiet icon del" onclick={() => forget(f)} title="Delete fact" data-tip-desc="Remove this fact from memory. You can undo this for 6 seconds." aria-label="Delete fact"><Icon name="trash" size={14} /></button>
                  </span>
                </span>
              {/if}
            </li>
          {:else}
            {#if facts.length}
              <li class="none">
                No matching facts. <button class="link" type="button" onclick={() => { factFilter = "all"; factQuery = ""; }}>Show all</button>
              </li>
            {:else}
              <li class="none empty-facts">
                <p>No saved facts yet. Say “remember that…” when asking, turn on learning above, or start with one:</p>
                <div class="starters">
                  {#each factStarters as st}
                    <button class="starter" type="button" onclick={() => pickStarter(st)}>{st.endsWith(" ") ? `${st.trim()}…` : st}</button>
                  {/each}
                </div>
              </li>
            {/if}
          {/each}
        </ul>
        {#if facts.length}
          <div class="foot-act"><button class="btn sm quiet danger" onclick={() => (confirmForget = true)}><Icon name="trash" size={13} />Clear all memory</button></div>
        {/if}
      {/if}
    {:else}
      <div class="sec-head">
        <h2 class="group-title">Reminders and alarms{#if upcoming}<span class="n num">{upcoming}</span>{/if}</h2>
        <button class="btn sm primary" onclick={openAdd}><Icon name="plus" size={14} />Add</button>
      </div>
      <ul class="rows rems">
        {#each reminders as r (r.id)}
          <li class="rem" class:paused={r.paused || r.done} transition:row>
            <span class="rem-glyph" title={kindName(r)}><Icon name={r.timer ? "timer" : r.kind === "alarm" ? "alarm" : "bell"} size={16} /></span>
            <div class="rem-text">
              <div class="row-label">{r.text || kindName(r)}</div>
              <div class="rem-when num">
                {#if r.repeat}<Icon name="repeat" size={12} />{/if}
                {#if schedule(r)}<span>{schedule(r)}</span>{/if}
                {#if r.missed}<span class="state missed"><Icon name="alert" size={12} />Missed {whenIn(r.missed)}</span>
                {:else if r.done}<span class="state done"><Icon name="check" size={12} />Done</span>{/if}
              </div>
            </div>
            <div class="row-control">
              {#if r.repeat && !r.done}
                <Switch label={`${r.paused ? "Resume" : "Pause"} ${r.text || kindName(r)}`} checked={!r.paused} onchange={(on) => pauseReminder(r, !on)} />
              {/if}
              <button
                class="btn sm quiet icon del"
                onclick={() => askCancel(r)}
                title={r.done ? "Remove from list" : r.repeat ? "Delete all occurrences" : "Cancel"}
                aria-label={`${r.done ? "Remove" : r.repeat ? "Delete all" : "Cancel"} ${r.text || kindName(r)}`}
              >
                <Icon name="trash" size={14} />
              </button>
            </div>
          </li>
        {:else}
          <li class="none">No reminders or alarms set. Try saying "wake me up at seven on weekdays" or "remind me at five to call Maya".</li>
        {/each}
      </ul>
      <div class="rows alarm-vol">
        <div class="row">
          <div>
            <div class="row-label">Alarm volume <span class="val num">{Math.round(s.alarmVolume * 100)}%</span></div>
            <div class="row-help">Alarms ring for up to two minutes until dismissed or snoozed. Press Esc to dismiss, or press any Vellum shortcut to silence the ring and say "snooze".</div>
          </div>
          <div class="row-control slide">
            <Slider label="Alarm volume" min={0.1} max={1} step={0.05} width={200} bind:value={s.alarmVolume} format={(v) => `${Math.round(v * 100)}%`} onchange={save} />
            <button class="btn sm icon" title={alarmPlaying ? "Stop" : "Preview alarm volume"} aria-label={alarmPlaying ? "Stop alarm preview" : "Preview alarm volume"} onclick={hearAlarm}>
              <Icon name={alarmPlaying ? "pause" : "play"} size={13} />
            </button>
          </div>
        </div>
      </div>
    {/if}
  </div>
{/key}

<!-- A voice card's preview: Play, and while the sample speaks three live reeds that turn to Stop
     under the pointer. -->
{#snippet playBtn(key: string, name: string, onplay: () => void)}
  <button
    class="play"
    onclick={onplay}
    aria-label={playing === key ? `Stop ${name}` : `Preview ${name}`}
    title={playing === key ? "Stop" : `Preview ${name}`}
    data-tip-desc={playing === key ? undefined : "Play a short sample without changing your selected voice."}
  >
    {#if playing === key}
      <span class="eq" aria-hidden="true"><i></i><i></i><i></i></span>
      <span class="stop-glyph" aria-hidden="true"><Icon name="stop" size={14} /></span>
    {:else}
      <Icon name="play" size={14} />
    {/if}
  </button>
{/snippet}

<Modal bind:open={adding} title={fKind === "alarm" ? "New alarm" : "New reminder"} width={460}>
  <form id="reminder-form" class="form" onsubmit={addReminder}>
    <div class="field">
      <Segmented
        label="Reminder or alarm"
        bind:value={fKind}
        options={[
          { value: "reminder", label: "Reminder" },
          { value: "alarm", label: "Alarm" },
        ]}
      />
      <span class="row-help">{fKind === "alarm" ? "Rings until dismissed or snoozed." : "Shows an overlay card and reads the reminder aloud."}</span>
    </div>
    <label class="field">
      <span class="row-label">{fKind === "alarm" ? "Label" : "Remind me to"}</span>
      <input class="input" bind:value={fText} placeholder={fKind === "alarm" ? "Optional, e.g. Wake up" : "e.g. Call Maya"} aria-label={fKind === "alarm" ? "Alarm label" : "Reminder"} />
    </label>
    <div class="field">
      <span class="row-label">Repeat</span>
      <Segmented
        label="Repeat"
        bind:value={fRepeat}
        options={[
          { value: "once", label: "Once" },
          { value: "daily", label: "Daily" },
          { value: "weekdays", label: "Weekdays" },
          { value: "weekends", label: "Weekends" },
          { value: "days", label: "Days" },
        ]}
      />
      {#if fRepeat === "days"}
        <div class="days" role="group" aria-label="Days">
          {#each DAY_LETTER as d, i}
            <button type="button" class="day" class:on={fDays[i]} aria-pressed={fDays[i]} aria-label={DAY_LONG[i]} title={DAY_SHORT[i]} onclick={() => (fDays[i] = !fDays[i])}>{d}</button>
          {/each}
        </div>
        {#if !fDays.some(Boolean)}<span class="row-help pick-hint" role="status">Select at least one day.</span>{/if}
      {/if}
    </div>
    <div class="when">
      {#if fRepeat === "once"}
        <label class="field"><span class="row-label">Date</span><input class="input num" type="date" bind:value={fDate} aria-label="Date" /></label>
      {/if}
      <label class="field"><span class="row-label">Time</span><input class="input num" type="time" bind:value={fTime} aria-label="Time" /></label>
      {#if fRepeat !== "once"}
        <div class="field">
          <span class="row-label">Next</span>
          <span class="next num" aria-live="polite">{nextAt ? when(nextAt) : "Select a day and time"}</span>
        </div>
      {/if}
    </div>
    {#if fErr}<p class="msg" role="status"><Icon name="alert" size={14} />{fErr}</p>{/if}
  </form>
  {#snippet footer()}
    <button class="btn quiet" type="button" onclick={() => (adding = false)}>Cancel</button>
    <button class="btn primary" type="submit" form="reminder-form" disabled={!formOk || fBusy}>
      {#if fBusy}<Loader />{fKind === "alarm" ? "Setting…" : "Adding…"}{:else}{fKind === "alarm" ? "Set alarm" : "Add reminder"}{/if}
    </button>
  {/snippet}
</Modal>

<Confirm
  bind:open={confirmSeries}
  title={`Delete ${deletingSeries?.text ? `"${deletingSeries.text}"` : `this ${deletingSeries ? kindName(deletingSeries).toLowerCase() : "series"}`}?`}
  body={deletingSeries ? `${rule(deletingSeries)}: deletes all future occurrences. Use the switch to pause it instead.` : ""}
  confirm="Delete all"
  onconfirm={() => {
    if (deletingSeries) return cancelReminder(deletingSeries);
  }}
/>

<Confirm
  bind:open={confirmForget}
  title="Clear all memory?"
  body="This permanently deletes all saved facts on this PC."
  confirm="Clear memory"
  onconfirm={async () => {
    await api.memoryClear();
    loadMemory();
  }}
/>

<style>
  /* ---------- the top bar ---------- */
  /* Under 1200px (the default window is 1120) the view switch needs the room; the Ask keys are
     on the page's lede and the rail's tooltip, so they step out. */
  @media (max-width: 1249px) {
    .tb-keys {
      display: none;
    }
  }

  /* A view arrives the way a page does: a 140ms fade and a 3px rise, once. */
  .view {
    animation: view-in 140ms var(--ease-out) backwards;
  }
  @keyframes view-in {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }
  .group-title .n {
    margin-left: 7px;
    color: var(--text-3);
    font-weight: 500;
  }
  .group-title .n::before {
    content: "·" / "";
    margin-right: 7px;
    color: var(--text-4);
  }

  /* ---------- overview: the ask composer ----------
     Home's composer, built for typing: one radius-16 vessel, a question line, a strip of things
     to try along its foot. While it asks, the rim takes the main colour (the assistant is live). */
  .composer {
    border-radius: var(--r-xl);
    background: #111114;
    border: 1px solid var(--border-control);
    box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.04);
    overflow: hidden;
    transition:
      border-color var(--dur-panel) var(--ease-std),
      box-shadow var(--dur-panel) var(--ease-std);
  }
  .composer:focus-within {
    border-color: var(--border-strong);
  }
  .composer.asking {
    border-color: rgb(var(--live-rgb) / 0.5);
    box-shadow:
      inset 0 1px 0 rgb(var(--live-2-rgb) / 0.12),
      0 0 0 3px rgb(var(--live-rgb) / 0.08);
  }
  .ask-line {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 10px 10px 16px;
  }
  .ask-glyph {
    display: grid;
    flex: none;
    color: var(--text-3);
    transition: color var(--dur-std) var(--ease-std);
  }
  .composer:focus-within .ask-glyph {
    color: var(--text);
  }
  .asking .ask-glyph {
    color: var(--live-2);
  }
  .ask-in {
    flex: 1;
    min-width: 0;
    height: 36px;
    border: 0;
    background: transparent;
    color: var(--text);
    font: 400 16px / 1.4 var(--face-book);
    font-optical-sizing: auto;
  }
  .ask-in::placeholder {
    color: rgb(var(--text-rgb) / 0.38);
    font-style: italic;
  }
  .ask-in:focus {
    outline: none;
  }
  .ask-line .btn :global(.icon) {
    transition: transform 200ms var(--ease-tactile);
  }
  .ask-line .btn:not(:disabled):hover :global(.icon) {
    transform: translateX(2px);
  }
  .tries {
    display: flex;
    /* When the prompts wrap, "Try" and the refresh button stay on the first line. */
    align-items: flex-start;
    gap: 10px;
    min-height: 40px;
    padding: 6px 8px 6px 16px;
    border-top: 1px solid var(--border-subtle);
    background: rgb(0 0 0 / 0.22);
  }
  .tries-k {
    flex: none;
    color: var(--text-3);
    /* the prompt buttons' 28px line, so the word sits level with the first row of them */
    font: 500 var(--t-xs) / 28px var(--face-ui);
  }
  /* narrow windows wrap the prompts to a second line rather than cutting them off */
  .tries ul {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 2px 4px;
    list-style: none;
    margin: 0;
    padding: 0;
    animation: view-in 160ms var(--ease-out) backwards;
  }
  .tries li {
    min-width: 0;
    flex: 0 1 auto;
    display: flex;
  }
  .tries li button {
    appearance: none;
    min-width: 0;
    max-width: 100%;
    height: 28px;
    padding: 0 10px;
    border: 1px solid transparent;
    border-radius: var(--r-md);
    background: transparent;
    color: var(--text-2);
    font: 400 13.5px / 1 var(--face-book);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .tries li button:hover {
    background: rgb(255 255 255 / 0.05);
    border-color: var(--border);
    color: var(--text);
  }
  .more-tries {
    flex: none;
    margin-left: auto;
    /* centred on the first 28px line of prompts */
    margin-top: 2px;
  }

  /* ---------- overview: how it works, folded once seen ---------- */
  .how {
    margin-top: var(--s-4);
    border: 1px solid var(--border);
    border-top-color: var(--border-lit);
    border-radius: var(--r-lg);
    background: var(--bg-folio);
    overflow: hidden;
  }
  .how-head {
    appearance: none;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 42px;
    padding: 0 12px 0 16px;
    border: 0;
    background: transparent;
    color: var(--text);
    text-align: left;
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .how-head:hover {
    background: rgb(255 255 255 / 0.02);
  }
  .how-head:focus-visible {
    outline-offset: -2px;
  }
  .how-title {
    font: 600 12.5px / 1.2 var(--face-ui);
  }
  .how-line {
    min-width: 0;
    color: var(--text-3);
    font: 450 var(--t-xs) / 1.2 var(--face-ui);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .chev {
    display: grid;
    flex: none;
    margin-left: auto;
    color: var(--text-3);
    transition: transform var(--dur-panel) var(--ease-out);
  }
  .how.open .chev {
    transform: rotate(90deg);
  }
  .how-body {
    border-top: 1px solid var(--border-subtle);
  }
  .always {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text-2);
    font: 500 var(--t-xs) / 1 var(--face-ui);
    white-space: nowrap;
  }
  .always :global(.icon) {
    color: var(--ok);
  }
  /* ---------- voice ---------- */
  .keyform {
    display: flex;
    gap: 8px;
    margin-top: 10px;
  }
  .keyform .input {
    flex: 1;
    max-width: 380px;
  }
  .msg {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 8px 0 0;
    color: var(--danger);
    font-size: var(--t-sm);
  }
  .bad {
    color: var(--danger);
  }
  .loading,
  .checking {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .voice-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s-4);
    min-height: 28px;
  }
  .more {
    flex: none;
  }
  .filter {
    flex: 0 1 200px;
  }
  /* Two by two, so four picks never leave one orphaned on its own line. */
  .voices {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 6px;
  }
  /* ---------- coding agents ---------- */
  .agents-head {
    align-items: flex-start;
  }
  .agents-head .row-help {
    max-width: 62ch;
  }
  /* The voice tiles' grid and material, three across when the column allows. */
  .agents {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(236px, 1fr));
    gap: 6px;
  }
  .agents .pick {
    gap: 10px;
    padding: 8px 12px 8px 9px;
  }
  .agents .name {
    gap: 7px;
  }
  .sub {
    color: var(--text-3);
    font: 500 var(--t-xs) / 1.2 var(--face-ui);
    white-space: nowrap;
  }
  .routes {
    display: flex;
    gap: 9px;
    margin-top: 4px;
    font: 500 11px / 1 var(--face-ui);
    color: var(--text-4);
    white-space: nowrap;
  }
  .route {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .route.ok {
    color: var(--text-2);
  }
  /* Not set up anywhere: dimmed, with how to enable it in place of the routes. */
  .agents li.off {
    background: transparent;
    border-style: dashed;
  }
  .agents li.off:hover {
    background: transparent;
    border-color: var(--border);
  }
  .agents li.off .pick {
    cursor: default;
  }
  .agents li.off :global(.tile),
  .agents li.off .name {
    opacity: 0.5;
  }
  .agents li.off .desc {
    color: var(--text-4);
  }
  .route-note {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .route-note :global(.icon) {
    flex: none;
    color: var(--text-3);
  }

  /* A pick: a quiet hairline tile. The chosen one is your choice, so it takes the main colour:
     a rim, the faintest wash and a filled radio. */
  .agents li,
  .voices li {
    display: flex;
    align-items: stretch;
    border-radius: 10px;
    background: rgb(255 255 255 / 0.02);
    border: 1px solid var(--border-subtle);
    transition:
      border-color var(--dur-std) var(--ease-std),
      background var(--dur-std) var(--ease-std);
  }
  .agents li:hover,
  .voices li:hover {
    background: rgb(255 255 255 / 0.035);
    border-color: var(--border-control);
  }
  .agents li.on,
  .voices li.on {
    background: rgb(var(--live-rgb) / 0.07);
    border-color: rgb(var(--live-rgb) / 0.5);
  }
  .pick {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    appearance: none;
    border: 0;
    background: none;
    text-align: left;
    padding: 9px 4px 9px 12px;
    cursor: pointer;
    color: var(--text);
    border-radius: 9px;
  }
  .pick:focus-visible {
    outline-offset: -2px;
  }
  /* The last element when there's no play button (model cards). */
  .models .pick {
    padding-right: 12px;
  }
  .pick-text {
    flex: 1;
    min-width: 0;
  }
  /* A radio: an empty soft square, its rim and inner mark in the main colour once chosen. */
  .radio {
    flex: none;
    width: 14px;
    height: 14px;
    border-radius: var(--r-soft-md);
    box-shadow: inset 0 0 0 1.5px var(--text-4);
    display: grid;
    place-items: center;
    transition: box-shadow var(--dur-std) var(--ease-out);
  }
  .radio::after {
    content: "";
    width: 6px;
    height: 6px;
    border-radius: 1.5px;
    background: var(--live);
    transform: scale(0);
    transition: transform var(--dur-std) var(--ease-snap);
  }
  .pick:hover .radio {
    box-shadow: inset 0 0 0 1.5px var(--text-3);
  }
  .on .radio {
    box-shadow: inset 0 0 0 1.5px var(--live);
  }
  .on .radio::after {
    transform: scale(1);
  }
  .name {
    display: flex;
    align-items: center;
    gap: 6px;
    font: 600 var(--t-sm) / 1.2 var(--face-ui);
  }
  .price {
    margin-left: auto;
    padding-left: 8px;
    flex: none;
    color: var(--text-2);
    font: 500 var(--t-xs) / 1.2 var(--face-ui);
  }
  .provider {
    margin: 4px 0 -4px;
    color: var(--text-3);
    font: 550 var(--t-xs) / 1.2 var(--face-ui);
  }
  .name em {
    font-style: normal;
    font: 550 10.5px / 1 var(--face-ui);
    padding: 3px 6px;
    border-radius: 5px;
    color: var(--text-2);
    background: rgb(255 255 255 / 0.06);
  }
  .desc {
    display: block;
    margin-top: 3px;
    color: var(--text-3);
    font-size: var(--t-xs);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .play {
    position: relative;
    appearance: none;
    border: 0;
    width: 38px;
    flex: none;
    display: grid;
    place-items: center;
    background: none;
    color: var(--text-3);
    cursor: pointer;
    border-radius: 0 9px 9px 0;
    transition:
      color var(--dur-fast) var(--ease-std),
      background var(--dur-fast) var(--ease-std);
  }
  .play:hover {
    color: var(--text);
    background: rgb(255 255 255 / 0.05);
  }
  .play:focus-visible {
    outline-offset: -2px;
  }
  /* While a sample speaks: three reeds in the main colour; under the pointer they give way to Stop. */
  .eq {
    display: flex;
    align-items: center;
    gap: 2px;
    height: 14px;
  }
  .eq i {
    width: 2px;
    height: 14px;
    border-radius: 1px;
    background: var(--live-2);
    transform-origin: center;
    animation: eq 760ms var(--ease-in-out) infinite alternate;
  }
  .eq i:nth-child(2) {
    animation-delay: -420ms;
  }
  .eq i:nth-child(3) {
    animation-delay: -180ms;
  }
  @keyframes eq {
    from {
      transform: scaleY(0.3);
    }
    to {
      transform: scaleY(1);
    }
  }
  :global(:root.calm) .eq i {
    animation: eq-breathe 1800ms ease-in-out infinite !important;
    transform: scaleY(0.7);
  }
  @keyframes eq-breathe {
    50% {
      opacity: 0.45;
    }
  }
  .stop-glyph {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    opacity: 0;
  }
  .play:hover .eq,
  .play:focus-visible .eq {
    opacity: 0;
  }
  .play:hover .stop-glyph,
  .play:focus-visible .stop-glyph {
    opacity: 1;
  }
  .speaking {
    border-color: rgb(var(--live-rgb) / 0.4);
  }
  .val {
    margin-left: 6px;
    color: var(--text-2);
    font-weight: 500;
  }
  .slide {
    gap: 10px;
  }
  .btn.live {
    color: var(--live-2);
  }
  .btn-slot {
    width: 28px;
    flex: none;
  }

  /* ---------- memory ---------- */
  .mem-settings {
    margin-bottom: var(--s-4);
  }
  .row.sub-row {
    padding-left: 28px;
  }
  .row.dim {
    opacity: 0.56;
  }
  /* Pearl arrival rim for a found setting or a fact learned while this page is open.
     Opacity-only over ::after so nothing shifts and no main colour lands on a resting row. */
  .view :global(.row),
  .fact {
    position: relative;
  }
  .view :global(.row)::after,
  .fact::after {
    content: "";
    position: absolute;
    inset: 0;
    pointer-events: none;
    border-radius: inherit;
    box-shadow: inset 0 0 0 1px rgb(255 255 255 / 0.34);
    background: rgb(255 255 255 / 0.03);
    opacity: 0;
    transition: opacity 220ms var(--ease-std);
  }
  .view :global(.row.found)::after,
  .fact.arrived::after {
    opacity: 1;
    transition: opacity 160ms var(--ease-out);
  }
  :global(:root.calm) .view :global(.row)::after,
  :global(:root.calm) .fact::after {
    transition: none;
  }
  /* the add strip: the same composer material as Dictionary's */
  .quick {
    display: flex;
    gap: 8px;
    padding: 10px;
    margin-bottom: var(--s-3);
    border-radius: var(--r-lg);
    background: var(--bg-surface);
    border: 1px solid var(--border-control);
    box-shadow: var(--bevel-top);
  }
  .quick:focus-within {
    border-color: var(--border-strong);
  }
  .quick .input {
    flex: 1;
    background: rgb(0 0 0 / 0.22);
  }
  .fact-tools {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    margin-bottom: var(--s-2);
  }
  .fact-chips {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .fchip {
    appearance: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 9px;
    border: 1px solid var(--border-control);
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text-2);
    font: 500 12.5px / 1 var(--face-ui);
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .fchip:hover {
    border-color: var(--border-strong);
    color: var(--text);
  }
  .fchip .n {
    color: var(--text-3);
    font-size: 11px;
  }
  .fchip.on {
    border-color: transparent;
    background: var(--primary-bg);
    color: var(--text-inv);
    font-weight: 600;
  }
  .fchip.on .n {
    color: rgb(9 9 11 / 0.62);
  }
  .fact-search {
    width: 200px;
  }
  .facts,
  .rems {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .fact {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 50px;
    padding: 8px 8px 8px 16px;
    transition: background var(--dur-fast) var(--ease-std);
  }
  .fact + .fact,
  .rem + .rem {
    border-top: 1px solid var(--border-subtle);
  }
  .fact:hover {
    background: rgb(255 255 255 / 0.02);
  }
  .fact-text {
    flex: 1;
    appearance: none;
    border: 0;
    background: none;
    padding: 0;
    text-align: left;
    color: var(--text);
    font: 400 var(--t-md) / 1.5 var(--face-book);
    font-optical-sizing: auto;
    cursor: text;
    border-radius: var(--r-xs);
  }
  /* The row's end is one grid cell holding two layers: the metadata (Learned, the lock) at rest,
     right-aligned on the row's 16px inset, and the action buttons over it on hover or focus. */
  .fact-end {
    flex: none;
    display: grid;
    align-items: center;
    justify-items: end;
  }
  .fact-end > * {
    grid-area: 1 / 1;
  }
  .fact-meta {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    padding-right: 8px;
    color: var(--text-3);
    transition: opacity var(--dur-std) var(--ease-std);
  }
  .learned {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font: 500 11px / 1 var(--face-ui);
  }
  /* a locked note keeps its lock in sight at rest */
  .locked-mark {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--text-2);
    font: 500 11px / 1 var(--face-ui);
  }
  .fact-acts {
    display: flex;
    align-items: center;
    gap: 2px;
    opacity: 0;
    transition: opacity var(--dur-std) var(--ease-std);
  }
  .fact:hover .fact-acts,
  .fact:focus-within .fact-acts {
    opacity: 1;
  }
  .fact:hover .fact-meta,
  .fact:focus-within .fact-meta {
    opacity: 0;
  }
  .keep {
    gap: 4px;
    color: var(--text-2);
  }
  .keep:hover {
    color: var(--text);
  }
  .empty-facts {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .empty-facts p {
    margin: 0;
  }
  .starters {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .starter {
    appearance: none;
    padding: 5px 10px;
    border-radius: var(--r-sm);
    border: 1px solid var(--border-control);
    background: rgb(255 255 255 / 0.02);
    color: var(--text-2);
    font: 400 var(--t-sm) / 1.35 var(--face-book);
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std);
  }
  .starter:hover {
    background: rgb(255 255 255 / 0.05);
    border-color: var(--border-strong);
    color: var(--text);
  }
  .lock.on {
    color: var(--text);
  }
  .del:hover {
    color: var(--danger);
    background: var(--danger-wash);
  }
  .edit {
    display: flex;
    gap: 8px;
    width: 100%;
  }
  .edit .input {
    flex: 1;
  }
  .none {
    padding: 14px 16px;
    color: var(--text-3);
    font-size: var(--t-xs);
    line-height: 1.45;
  }
  .foot-act {
    display: flex;
    justify-content: flex-end;
    margin-top: var(--s-2);
  }

  /* ---------- reminders and alarms ---------- */
  .sec-head {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--s-4);
    margin: 0 0 var(--s-2);
  }
  .sec-head .group-title {
    margin: 0 0 6px;
  }
  .rem {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 12px;
    min-height: 54px;
    padding: 9px 12px 9px 16px;
  }
  /* a bare glyph: the kind of thing it is, never boxed */
  .rem-glyph {
    width: 20px;
    display: grid;
    place-items: center;
    color: var(--text-2);
    transition: color var(--dur-std) var(--ease-std);
  }
  .rem-when {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 8px;
    margin-top: 3px;
    color: var(--text-3);
    font: 450 var(--t-xs) / 1.35 var(--face-ui);
  }
  .rem-when :global(.icon) {
    color: var(--text-3);
  }
  .state {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-weight: 550;
  }
  .state.missed,
  .state.missed :global(.icon) {
    color: var(--danger);
  }
  .state.done,
  .state.done :global(.icon) {
    color: var(--ok);
  }
  .rem .row-label {
    transition: color var(--dur-std) var(--ease-std);
  }
  .rem.paused .row-label {
    color: var(--text-3);
  }
  .rem.paused .rem-glyph {
    color: var(--text-4);
  }
  /* Its own folio under the list, so the list's rows keep one text column. */
  .alarm-vol {
    margin-top: var(--s-3);
  }

  /* ---------- the reminder dialog ---------- */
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
  .field .row-help {
    margin-top: 0;
  }
  .when {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }
  .when input {
    color-scheme: dark;
  }
  /* A repeating one's next time, read-only in the cell the date leaves free. */
  .next {
    display: flex;
    align-items: center;
    height: 32px;
    color: var(--text-2);
  }
  .pick-hint {
    color: var(--warn);
  }
  .days {
    display: flex;
    gap: 6px;
    animation: view-in 180ms var(--ease-out) backwards;
  }
  /* A chosen day is a raised plate with a white rim, like the segmented thumb. */
  .day {
    appearance: none;
    width: 32px;
    height: 32px;
    border-radius: 16px;
    border: 1px solid var(--border);
    background: var(--bg-well);
    color: var(--text-3);
    font: 600 var(--t-sm) / 1 var(--face-ui);
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-std),
      color var(--dur-fast) var(--ease-std),
      border-color var(--dur-fast) var(--ease-std),
      transform var(--dur-fast) var(--ease-out);
  }
  .day:hover {
    color: var(--text);
    border-color: var(--border-strong);
  }
  .day:active {
    transform: scale(0.94);
  }
  .day.on {
    background: var(--bg-raised);
    border-color: rgb(255 255 255 / 0.26);
    box-shadow: var(--bevel-top);
    color: var(--text);
  }

  @media (max-width: 960px) {
    .voices {
      grid-template-columns: 1fr;
    }
    .agents-head {
      flex-direction: column;
      align-items: stretch;
    }
    .agents-head :global(.seg) {
      align-self: flex-start;
    }
    .how-line {
      display: none;
    }
  }
  @media (forced-colors: active) {
    .composer,
    .quick,
    .how,
    .agents li,
    .voices li {
      border: 1px solid CanvasText;
    }
    .agents li.off {
      border-color: GrayText;
    }
    .agents li.on,
    .voices li.on {
      outline: 2px solid Highlight;
      outline-offset: 1px;
    }
    .view :global(.row.found)::after,
    .fact.arrived::after {
      border: 2px solid Highlight;
      box-shadow: none;
      background: transparent;
    }
    .fchip.on {
      outline: 2px solid Highlight;
    }
    .radio {
      forced-color-adjust: none;
      box-shadow: none;
      border: 1.5px solid CanvasText;
    }
    .on .radio {
      border-color: Highlight;
    }
    .radio::after {
      forced-color-adjust: none;
      background: Highlight;
    }
    .eq i {
      background: CanvasText;
    }
  }
</style>
