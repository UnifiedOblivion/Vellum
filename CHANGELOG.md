# Changelog

All notable changes to Vellum are documented in this file.

## v0.6.1

Protects Windows startup and in-app updates from development and Cargo build-tree binaries, preventing broken dev overlays and console windows after a reboot.

### What was fixed

- **Windows startup protection (`settings.rs`, `lib.rs`):** Development builds (`tauri::is_dev()` / debug builds) and unbundled binaries launched directly from a Cargo `target\` directory no longer register or modify the `Start with Windows` registry entry (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Vellum`). Running a dev copy can no longer hijack Windows login startup with a debug binary that opens a console window and fails to reach Vite (`ERR_CONNECTION_REFUSED`) on reboot. Installed and portable release builds continue to manage startup normally with zero added idle overhead.
- **In-app updater guard for dev builds (`update.rs`):** Background and manual update checks stay disabled in development and Cargo build-tree binaries so dev runs never poll GitHub, consume `update-pending.json` meant for the installed app, or launch the installer over the installed copy.

## v0.6.0

Refined macOS-style hardware notch widgets and multi-monitor screen-edge Assistant sidebar, reliable automatic memory with inline undo, dramatically upgraded PC and in-app assistant automation with on-screen step cues, smoother extended transitions, and deep CPU/RAM optimizations.

### What's new

- **Hardware notch polish, 3D Wisp↔Globe morph, and Appearance preview (`Overlay.svelte`, `VoiceOrb.svelte`, `Settings.svelte`):**
  - Unified the top-anchored hardware notch menu cleanly inside the `#000000` bezel (with inline **Answers** button avoiding shoulder overlap), calibrated dark-first smoked-obsidian surfaces with only a whisper-subtle atmospheric horizon, and replaced status dots with drawn three-reed telemetry and ring spinners.
  - Smoothly 3D-rotates the Parchment Wisp companion into Vellum's sculpted **Celestial Meridian Globe** strictly during built-in web search and deep research (never false-triggering on MCP connectors or replaying double entrances).
  - Added a live 16:9 **Desktop layout** preview and **Show edge tab at rest** toggle in **Settings › Appearance**.
- **Multi-monitor edge-hover Assistant History sidebar (`pill.rs`, `sliver.rs`, `AnswersPanel.svelte`):**
  - Defaulted Assistant History to **Left edge** and enabled left/right edge docking on **every connected monitor** (with smart 90 ms outer-edge vs. 165 ms monitor-seam dwell so cursor crossings never misfire), enlarged the resting native sliver (`118 × 22` logical px) and expanded drawer (`456 px` max height inside a `520 × 520` overlay), and added fullscreen suppression (`SHQueryUserNotificationState`), mouse-drag protection, and hysteresis re-arming.
- **Reliable Automatic Memory & cohesive UX upgrades (`curator.rs`, `recall.rs`, `assistant.rs`, `Assistant.svelte`, `History.svelte`, `Home.svelte`, `Overlay.svelte`):**
  - Rebuilt automatic memory extraction around a non-blocking bounded curator queue with reasoning-model token headroom, third-person rubric, user-word grounding, secret/PII blocking, token-overlap deduplication, daily learned-add caps, usage-aware eviction, 180-day decay, and priority prompt ranking (locked facts and preferences always stay in context).
  - Added **Learn from conversations** (on by default) and opt-in **Learn from dictation** (off by default, skipping password managers and private windows), **Keep** promotion from Learned to Saved, inline **Remembered / Updated / Forgot · Undo** chips right on the overlay card, an honest 60-second follow-up hairline, searchable Assistant settings via `Find a setting` and `Ctrl+K`, **Teach spelling** from highlighted History text straight into Dictionary, and smooth Home/Reminders row transitions.
- **Upgraded PC & third-party app automation with visual cues (`operate.rs`, `ink.rs`, `tools.rs`, `src/ink.ts`, `src/lib/inkcue.ts`, `Overlay.svelte`):**
  - Wakes Electron, Chromium, and WebView2 accessibility trees, supports click, double-click, right-click, hover, typing/replace/append with clipboard-restoring paste, multi-key combos, scrolling, and focus, replaces fixed sleeps with 70 ms stability polling, resolves spoken app names, adds `next_monitor` window movement, and enforces confirmation and password-field safety gates across every acting path.
  - Draws double-cased on-screen step cues on the active monitor with non-overlapping keycap/step pills, amber pause frames for held confirmations, and a live `Working in <app>` step strip with one-click **Stop** and **Confirm / Cancel** controls in the overlay card.

### Performance & transitions

- **Unhurried, silky animation timing (`Overlay.svelte`, `AnswersPanel.svelte`, `pill.rs`):** Extended resting↔ready↔menu morphs and concave shoulder scaling to `540 ms` (`cubic-bezier(0.16, 1, 0.3, 1)`), edge sidebar glides to `500 ms` open / `380 ms` close (synced with `430 ms` sliver restore and `440 ms` leave grace), and Assistant card entrances/exits to `360–380 ms` / `240 ms` while keeping reduced motion instant.
- **System resource reductions across idle and live states (`memory.rs`, `hotkey.rs`, `pill.rs`, `audio.rs`, `pipeline.rs`, `assistant.rs`, `ink.ts`, `Overlay.svelte`, `Home.svelte`):**
  - Added idle/minimised working-set trimming (`K32EmptyWorkingSet`), cutting settled idle `vellum.exe` working set RAM by ~80%.
  - Eliminated per-keystroke heap allocations in `WH_KEYBOARD_LL` with flat reused key buffers, added a deep-idle backoff tier (`110 ms / 260 ms`) and `1 s` stationary heartbeat in `pill.rs`, added a zero-copy mono `f32` audio path + bulk pre-roll ring draining + zero-allocation `trim_silence` in `audio.rs`, gated `21 Hz` level IPC while the main window is minimised, coalesced rapid Assistant SSE micro-chunks, double-buffered frontend visualizer arrays, gated overlay hitbox `report()` reflows, and prevented idle ink canvas reallocation on font load.

## v0.5.3

Live dictation preview across Edit and Ask modes alongside Dictate, seamless chord-upgrade tracking, and Windows portable builds published alongside the signed installer.

### What's new

- **Live preview in Edit and Ask modes (`pipeline.rs`, `live_stt.rs`, `Overlay.svelte`):** Holding **Edit** (`Ctrl+Win+Alt`) or **Ask** (`Ctrl+Win+Shift`) now streams your words live in both the floating pill tray and the top hardware notch using the same stabilized Windows Speech + fast progressive `cohere/transcribe-2-nano` refinement (or optional Deepgram Nova-3 BYOK) as Dictate, with zero extra idle resource usage.
- **Mode-aware preview headers, glyphs, and formatting:** The preview tray adapts to each mode — **Live dictation** → **Polishing** → **Cleaning up** → **Inserted** (with word-diff highlights preserved), **Edit instruction** → **Instruction heard** → **Editing live** → **Edited**, and **Asking Vellum** → **Prompt heard** → clean handoff into the Assistant answer card. Edit and Ask previews apply dictionary spellings and hesitation cleanup while keeping spoken formatting phrases (`"new line"`, `"bullet point"`) and snippets literal.
- **Windows portable mode & release zip (`settings.rs`, `lib.rs`, `ink.rs`, `update.rs`, `release.yml`):** Portable builds (`Vellum_0.5.3_x64-portable.zip`) run with no installer, store settings, history, notes, logs, and WebView2 cache inside `.\data\` next to `Vellum.exe` whenever a `portable` marker file is present, keep `Start with Windows` off by default, and are packaged automatically alongside the signed NSIS installer on every release.

### What was fixed

- **Seamless `Ctrl+Win` chord upgrades (`pipeline.rs`, `live_stt.rs`):** Growing a held `Ctrl+Win` chord into `Ctrl+Win+Alt` (Edit) or `Ctrl+Win+Shift` (Ask) now keeps the active live speech stream running, re-emits any displayed text under the new mode's rules and label, clears any pending double-tap timer from the prior chord so chord upgrades cannot abort mid-utterance, and respects password-manager blocking for Circle to Point.
- **Cleaner Edit & Ask transitions (`pipeline.rs`):** Guarded streamed Edit preview updates against leading-whitespace-only tokens so the live tray never flickers on model start, and deferred moving the overlay to `assistantPosition` until Circle to Point capture finishes so the Ask live preview stays steady while processing.

## v0.5.2

Cohere Transcribe 2 speech-to-text defaults with Mistral Voxtral Mini Transcribe 3 as the backup and ZDR fallback, plus stabilized real-time live dictation preview with fast progressive OpenRouter refinement (no Deepgram key required).

### What's new

- **New default speech models (`settings.rs`, `openrouter.rs`):** Switched default speech recognition to **Cohere Transcribe 2** (`cohere/transcribe-2`) with **Mistral Voxtral Mini Transcribe 3** (`mistralai/voxtral-mini-transcribe-3-0`) as the backup (measured on 60 public English clips: 8.12% WER vs 8.38% Voxtral / 10.03% Nemotron, 505 ms median / 635 ms p90 wait, clean silence handling, and ~2.2× lower cost). Bumped `DEFAULT_MODELS_REVISION` to `2` so existing users are offered the new defaults once.
- **Fast progressive live preview refinement (`pipeline.rs`, `live_stt.rs`):** When no Deepgram streaming key is configured (and Zero Data Retention is off), Vellum now refines the active un-chunked audio span every ~2–4 seconds via `cohere/transcribe-2-nano` (~410 ms median, $0.0005/min), upgrading misheard local words in-place while you keep talking without splitting final 12 s+ authoritative chunks.

### What was fixed

- **Eliminated wrong initial word flashes in live preview (`live_stt.rs`):** Added a hypothesis stabilizer (LocalAgreement-2, acoustic confidence promotion, trailing `0.00`-confidence suppression, 1-frame anti-shrink guard, and 320 ms pause flush) for both SAPI 5 and WinRT, and raised SAPI 5 `ComplexResponseSpeed` from 300 ms to 450 ms so brief mid-clause breaths stop freezing half-decoded words.
- **Clean word-level chunk boundaries & WinRT timestamps (`live_stt.rs`):** Added per-word sample timestamps, straddling-phrase word slicing, and seam overlap deduplication so OpenRouter refinements and authoritative chunks join seamlessly with live trailing words without duplicating or dropping boundary phrases.
- **Zero Data Retention fallback awareness (`openrouter.rs`):** When Zero Data Retention is enabled, `transcribe_hedged` detects a ZDR 404 policy miss once and routes directly to the ZDR-capable backup (`mistralai/voxtral-mini-transcribe-3-0`) for 10 minutes instead of paying an extra 404 round-trip on every dictation.

## v0.5.1

Reliable offline word-by-word live dictation on every Windows 11 PC, proper live punctuation and chunk refinement, truncation protection for mandatory-reasoning cleanup models, and smoother overlay visualizer performance.

### What was fixed

- **Live dictation preview now works out of the box on Windows 11 (`live_stt`):** Added a built-in offline Win32 SAPI 5 (`ISpAudio`) streaming engine fed directly from Vellum's 16 kHz microphone buffer (including its 400 ms pre-roll and custom input device selection). Previously, WinRT `SpeechRecognizer` failed silently (`0x80045509`) whenever Windows Online Speech Privacy was turned off, leaving live preview empty while speaking.
- **Continuous word-by-word streaming with live punctuation and chunk upgrades:** SAPI 5 runs as a true real-time `ISpAudio` device with virtual leading silence calibration so words stream steadily as you speak with no multi-second batching. Live preview now preserves sentence punctuation, spoken formatting, snippets, and dictionary spelling, infers commas/periods/question marks across natural pauses for unpunctuated local engines, and upgrades earlier phrases in-place as background OpenRouter chunks finish. Deepgram streaming also uses tighter 40 ms flushed frames.
- **No silent mid-sentence truncations on mandatory-reasoning cleanup models (`openrouter.rs`, `pipeline.rs`):** Models that still emit hidden thinking tokens at their lowest effort setting (such as GLM 5.3 Flash and Muse Ember 1.1) now receive +512 tokens of `max_tokens` headroom, and any `finish_reason == "length"` response falls back cleanly to local cleanup rather than inserting a cut-off sentence.
- **Cleaner live diff & chord switching (`Overlay.svelte`, `pipeline.rs`):** Word-diff highlights now appear once cleanup completes (eliminating partial-token flicker and spacing glitches while streaming), raw `<transcript>` tags are stripped during streaming, and upgrading a Dictate chord into Ask stops live preview cleanly.

### What changed

- **Overlay visualizer performance (`Overlay.svelte`):** Precomputed Velvet Silk Ribbon window/coordinate tables and flat writing paths, computed smoothed voice energies once per tick across layers, added CSS `contain: layout style paint` on `.aurora-wave` and `.liquid-bars`, and moved reed animation to GPU-composited `transform: scaleY`.

## v0.5.0

Parchment Wisp brand refresh, instant word-by-word live dictation preview, a visible native Win32 side-edge resting sliver, and a precision visual and animation overhaul across the overlay.

### What's new

- **Parchment Wisp brand identity & icons:** Replaced the V monogram with Vellum's sculpted Parchment Wisp companion mark across the app, launch intro, Windows installer/tray/desktop icons, and GitHub showcase.
- **Instant word-by-word live dictation preview (`live_stt`):** Live preview now streams words immediately as you speak using Windows 11's built-in local `SpeechRecognizer` (zero cost, zero extra key) or an optional Deepgram Nova-3 WebSocket BYOK key (`Settings › Appearance`), while preserving 12 s+ natural-pause OpenRouter audio chunking so short pauses never break final sentences.
- **Visible native side-edge resting sliver & auto-close (`sliver.rs`):** Docking **Answers** to the **Left edge** or **Right edge** displays a slim native Win32 layered edge sliver (~32 KB RAM, 0% idle CPU, zero extra WebView2) that glides open on pointer approach, stays open when pinned, and auto-closes cleanly when the pointer moves away.
- **Elevated overlay visualizers & Celestial Meridian Globe:**
  - **Velvet Silk Ribbon (Aurora):** Five accent-pure translucent silk layers with a warm-ivory pearl crest that smoothly interpolates across live audio readings and settles onto a quiet horizon under a single gliding pearl beam while writing.
  - **Celestial Meridian Globe:** During web search and research, the companion swaps into a smoked-obsidian glass astrolabe with continuous one-way meridian rotation and a split front/back 3D orbital spark (compositor `transform`/`opacity` only, zero filters).
  - **Pearl-silver reeds (Bars):** Layout-contained machined reeds sharing the single gliding writing beam.
  - **Machined micro-elements & whisper-subtle dark cards:** Upgraded the bezel step telemetry capsule, top-lit prompt strip, recessed-well tool micro-cards, and Answers badges/headers, and dialed the dark atmospheric card horizon tint further down for deeper smoked-obsidian restraint.

### What changed

- **Zero extra resource overhead:** Removed CSS `drop-shadow` filtering from animated overlay elements, replaced 18 per-reed processing animations with a single compositor beam, and preserved zero `backdrop-filter`, zero idle timers, and `WS_EX_NOACTIVATE` across all overlay surfaces.

## v0.4.1

macOS-style top and side bezel notch widgets, pinnable day-grouped Assistant history, and an optional live dictation and edit preview — all inside Vellum's existing single overlay window with zero extra processes or idle overhead.

### What's new

- **macOS-style top notch for dictation and Assistant responses:** Setting **Overlay position** or **Assistant responses** to **Top** now docks flush to the top screen bezel with concave shoulder fillets, a top-lit collapsible prompt strip, horizontal frosted activity step pills with a sweeping sheen while tools run, chrome-free scroll fades, and a morphing **Copy → Copied** check.
- **Side-edge Assistant history notch & Pin lock:** Left and right screen-edge **Answers** drawers now dock flush against the display edge with concave top and bottom bezel shoulders, **Today / Yesterday / date** day groupings, scroll-edge fade masks, and a **Pin** toggle in the header so you can keep Answers open while clicking and typing normally in other apps.
- **Live dictation & live edit preview (`Settings › Appearance` & Pill menu):** Turn on **Live dictation preview** to see dictated phrases appear at natural pauses as you speak, watch LLM cleanup and **Edit** stream live token-by-token in an attached preview tray, and spot rewritten words highlighted before insertion. Turning it off restores the classic compact pill with zero extra network or UI work.

### What changed

- **Single-overlay resource discipline:** All notch contours use static two-path SVG bezel fillets (no `backdrop-filter`, no filter animations, no extra WebView2 window), and `pill.rs` keeps desktop click-through active around pinned Answers drawers while preserving `WS_EX_NOACTIVATE`.

## v0.4.0

Customizable pill and edge widgets, a live assistant step timeline, a calmer editorial interface across Home, History, Styles, and Account, and a fix for false OpenRouter 402 credit errors on long dictations.

### What's new

- **Pill styles (`Settings › Appearance`):** Choose between **Dock** (machined capsule with resting voice reeds), **Compact** (tighter capsule with compact keycaps), and **Minimal** (whisper-thin obsidian bar at rest).
- **Left & right screen-edge Assistant history:** Set **Assistant history** to **With pill**, **Left edge**, **Right edge**, or **Off**. On a screen edge, moving the pointer to the middle of that edge (with a short dwell so crossing between monitors never triggers it accidentally) slides out recent assistant answers without spawning an extra browser window.
- **Assistant response placement & live step timeline:** Choose whether live assistant responses appear **With pill**, at the **Top**, or at the **Bottom** of the screen. The live card now shows a structured vertical tool step timeline with a step counter, live progress indicator, auto-folding completed multi-step runs, and hairline source chips.
- **Collapsible Test dictation on Home:** **Test dictation** now opens automatically during first-run setup (fewer than 3 dictations) and tucks behind a top-bar **Test dictation** button afterward, giving **Recent** a full-width 2×2 prose grid above the fold.
- **Interactive Activity horizon & hour grid:** Hovering or scrubbing across the **Activity** horizon smoothly glides the date readout and updates the header live for any day; the hour-of-day grid highlights the active weekday row and hour column.

### What changed

- **Calmer editorial diff typography (`History` & `Styles`):** Replaced heavy colored highlight boxes around removed and rewritten words with muted ink + rose strikethroughs and crisp accented underlines. In **History**, the inspector merges view controls and word counts into one header bar, wraps prose in a recessed sheet, collapses the Removed/Rewritten chip ledger behind a single disclosure row, and replaces the dotted timing strip with a 3 px monochrome segmented rail.
- **Redesigned Account folio & sidebar StatusDock:** **Settings › Account** now shows your spendable balance at the top beside dictation runway, followed by a two-column ledger separating **Account credit** (from `/api/v1/credits`) and **Key spending limit** (from `/api/v1/key`), with automatic refresh when returning to Vellum or retrying a dictation. The sidebar dock unifies status, shortcut caps, balance, runway, and a flush bottom gauge into one card.

### What was fixed

- **False OpenRouter "No credit left" (HTTP 402) errors on long dictations:** Serialized `/audio/transcriptions` calls through a single gate so chunk uploads, tails, back-to-back dictations, and retries never overlap and exhaust OpenRouter's upfront in-flight reservation budget on modest balances. Also distinguished temporary `in_flight_budget_exhausted` holds (retried automatically after a short settle delay) from actual account depletion and per-key spending limits.

## v0.3.2

### What was fixed

- **Prompts after an update:** The **New default models** and **Update now** prompts no longer wait for a minute without keyboard or mouse input while you are using Vellum. They now appear as soon as Vellum's window is in front, including right after an update restarts it. While you work in another app, they still wait until you have been away for a minute.

## v0.3.1

Vellum now asks before updating and offers the new default models to people upgrading. This release also carries everything listed under v0.3.0, which was never published on its own.

### What's new

- **Update prompt:** When a new version is found, Vellum asks **Update now** or **Not now**. It waits until you have been away from the keyboard and mouse for a minute and nothing is being dictated, and if the window is in the tray it opens without taking focus from the app you are in. **Not now** stops the question for that version; the **Update** row in the sidebar and **Settings › About** stay, and a newer version asks again.
- **New default models prompt:** After upgrading, if your saved models differ from Vellum's current defaults, Vellum lists each one beside its new default and asks **Switch** or **Keep mine**. **Switch** changes only the listed models. A speech backup you turned off stays off. Either answer is remembered until the defaults change again. New installs start on the defaults and are never asked.

## v0.3.0

Built-in IMAP/SMTP mail connectors, new default speech and cleanup models, a design and motion pass, and reliability fixes across dictation, insertion, the pill, and the assistant.

### What's new

- **Built-in mail connectors (`Connectors`):** Connect Gmail (using a Google app password), Proton Mail (through Proton Mail Bridge on this PC), Hostinger Mail, or any custom IMAP/SMTP server. The assistant can list, search, read, send, and reply to email, opening each connection only for that request and closing it right away. Sending and replying always ask for confirmation first and refuse bodies longer than the 4,000-character preview so you always approve the exact text being sent. Mail passwords are encrypted with Windows DPAPI in `%APPDATA%\Vellum\connectors` and never written to `settings.json` or logs.
- **Undo for memory facts and reminders:** Deleting a memory fact or a one-off, done, or missed reminder in **Assistant** now removes it immediately with a 6-second **Undo** toast (`Ctrl+Z`). Reminders due within seconds still cancel right away, and repeating series still ask first.
- **Save note on the live answer card:** Finished answers on the floating pill's Ask card now include a **Save note** button alongside **Copy** and **Insert**, saving directly to **Notes** and switching to **Saved**.
- **Clickable Recent rows on Home:** Selecting any entry under **Recent** on **Home** now opens that entry directly in **History**, with Edit and Answer glyphs matching History.

### What changed

- **New default models:** Speech recognition now defaults to **Mistral Voxtral Mini Transcribe 3** with **NVIDIA Nemotron 3.5 Transcribe** as the backup model. Standard and Polished cleanup now defaults to **GLM 5.3 Flash**, and **Settings › Models** compares seven measured cleanup models (re-measured 4 Dec 2026) with wait time, estimated cost per 1,000 cleanups, shortening percentage, and points kept.
- **Design and motion pass:** Selected rows in **Settings**, **Styles**, and **Notes** now share a single sliding selection plate; **Styles**, **Connectors**, and **Dictionary** sub-views ease in; added and removed list rows open and close smoothly; streamed assistant answers fade in as text arrives and settle to plain text; toasts glide to their new places; and the command palette fades at scrollable edges. Under Reduced motion, list and transition animations stay off.
- **Plainer error messages and clearer labels:** Network errors now say "Couldn't reach OpenRouter" instead of raw request errors (details still go to the log); History's **Spoken** readout labels counts as **words said** or **words asked** (counting what you spoke rather than the assistant's reply); **Shortcuts › During dictation** reflects your actual saved chords; and **Settings › Appearance** recolors the pill preview's ring, lead, and dots together.
- **Tighter default-width layouts:** Top bar controls clip cleanly at the divider so they never overlap window controls, **History** gives the list slightly more width around the default window size so style names fit, and **Connectors** keeps the filter field readable at narrower widths.

### What was fixed

- **Overlapping dictations:** Starting a new dictation while the previous one is still processing no longer overwrites its handle — older runs finish inserting without taking over the pill, and pressing `Esc` cancels all active runs.
- **Password managers and password fields:** Screen capture and circle-to-point for the assistant now refuse when a password manager is in front, and smart leading-space detection skips password fields.
- **Locked clipboard and administrator apps:** When another app holds the clipboard open (such as RDP, Excel, or a clipboard manager), Vellum skips restoring it so your dictation is never wiped; when the foreground app runs as administrator and Vellum does not, Vellum detects the elevation, leaves the text on the clipboard, and prompts you to press `Ctrl+V`. Typing `\r\n` no longer inserts double line breaks.
- **Long recordings and chunk uploads:** A failed chunk during a long recording now retries once, cancels sibling chunk uploads on unrecoverable failure or `Esc`, and skips full-file re-upload for recordings longer than 24 seconds. WAV encoding and writing also moved off the async thread.
- **Pill idle power, mixed-DPI placement, and `Esc` handling:** The pill's pointer watcher now sleeps when hidden or unreachable instead of polling, sizes and aligns itself for the target monitor's scale on mixed-DPI setups, and receives `Esc` directly from the keyboard hook while its menu is open without passing `Esc` through to the app behind.
- **Audio capture and ink overlay:** Audio capture now reuses a single mono buffer per stream instead of allocating on every callback; the ink overlay drops stale show requests after a quick release or cancel; and 1 px screen captures no longer scale to a 0 px bitmap.
- **Assistant turns and typed Ask history:** Typed Ask turns and Confirm/Cancel turns now save to **History** and the pill's **Answers** list like spoken ones; an assistant turn replaced by `Esc` or a follow-up no longer overwrites the newer turn's streaming, history, or memory.
- **Dictionary hints with non-Whisper speech models:** Dictionary vocabulary hints are now sent as a speech prompt only to Whisper models, preventing non-Whisper models from writing dictionary terms into transcripts.
- **Model catalog startup retry:** OpenRouter's model catalog now retries with backoff if loading fails at startup, and default cleanup models carry built-in low-thinking settings before the catalog loads.
- **Settings, notes, and Undo consistency:** Settings saves serialize safely across windows and run off the UI thread alongside History clearing; pending edits in **Notes** and the welcome tour flush before closing or restarting for an update; History entries waiting on Undo stay hidden across Home figures, the pill's Recent list, and the Answers panel; and **Retry** is hidden on Edit entries whose original selection is no longer present.
- **Unplugged microphones, tray, Dictionary, and tooltips:** A disconnected saved microphone keeps its name as `<name> (disconnected)` instead of showing as Windows default; the tray tooltip reflects your saved dictation shortcut and waits briefly for focus before **Paste last dictation**; **Dictionary › Add to your words** scrolls the workspace cleanly and keeps updated capitalization when re-adding an existing word; and reactive tooltips update or clear cleanly when their title changes.

## v0.2.0

A redesigned Horizon interface, a local command palette, a split History inspector, and safer Undo across the app.

### What's new

- **Command palette (`Ctrl+K`):** Jump to any page, setting, action, dictation, or note from anywhere in the Vellum window, or press `Ctrl+C` on a dictation or note result to copy its text. Searches only this PC.
- **History list and inspector:** Browse entries grouped by day beside a full details pane. Filter by **All**, **Dictation**, **Edits**, **Answers**, and **Failed** with live counts; toggle inline cleanup changes in the list; inspect **Changes**, **Final text**, and **Original** views; check words said vs. written and a dotted stage timing rail; and navigate with arrow keys, `Enter` to copy, and `Del` to delete.
- **Undo instead of delete prompts:** Deleting a history entry, note, app style, dictionary term, or snippet removes it immediately and offers a 6-second **Undo** toast (`Ctrl+Z`). Pending deletes for history entries and notes are tracked in Rust so they finish cleanly if you close the window, quit from the tray, or restart for an update.
- **Save an assistant answer as a note:** Keep any assistant reply in **Notes** with one click from the pill's answer card (**Save note**) or from **History** (**Save as note**). Your question becomes the title and the answer becomes the body.
- **Measured cleanup model picker:** In **Settings › Models**, pick from six cleanup models benchmarked across 35 runs each on Vellum's cleanup prompt — showing median wait time, estimated cost per 1,000 cleanups, shortening percentage, and points kept — or enter any OpenRouter model ID.
- **Long sample and shortening readout in Styles:** Switch between Short and Long samples in the **Styles** proof sheet to see words said, words written, and percentage cut for your current cleanup settings.
- **Find a setting:** Search across all Settings sections (including Calendar under **Connectors**) and jump straight to the matching row.
- **Activity horizon and hour-of-day grid on Home:** View your 7-day rolling average across a 70-day halftone horizon, see words by weekday and hour, check 14-day dot-spark trends under each metric, and review timing and cleanup changes directly in the live test box proof bar with a **See changes** link to History.

### What changed

- **Horizon visual refresh:** A deeper ink canvas, soft-rectangle marks in place of circles, one page title in the top bar, and neutral pearl shortcut wells that reserve your accent color for live activity and active selections. Empty **History** and **Notes** views now show quiet first-run states.
- **Regrouped sidebar and Settings:** Navigation is grouped into **Home**, **History**, **Notes**; **Dictation** (**Styles**, **Dictionary**); **Assistant** (**Assistant**, **Connectors**); and **Shortcuts** and **Settings** at the foot. **Settings** splits **General** into **Appearance** and **Startup**, moves **Calendar** to **Connectors › Calendar**, and renames **Audio** to **Microphone** and **Insertion** to **Typing** (existing `settings.json` keys and routes stay compatible).
- **Halftone dotted pill voice and lower resource use:** While listening, the pill draws your voice as a single stepped halftone dot sheet instead of 32 animated bars, cutting main-thread work, style recalculations, and GPU usage. Home's horizon and sparks render as clipped dot sheets, and the command palette mounts only while open.
- **Stronger shortening on rambling dictations:** **Restated points** and the **Concise** tone now merge repeated points, closing recaps, and wind-up phrases while keeping every detail mentioned once.
- **Clearer copy and errors:** Standardized terms across the app, added exact 6-second Undo tooltips, made pill descriptions reflect top or bottom placement, and updated error messages to state what happened and what to do next.

### What was fixed

- **Repeated digits in numbers:** Local stutter cleanup no longer drops repeated spoken digits or number words (for example, saying "seven seven" in an order or phone number keeps both digits).
- **Windows high contrast and reduced motion:** Segmented controls, primary buttons, and selected History rows now render clearly with system selection colors under Windows high contrast. Reduced motion no longer fires unnecessary style transitions on Home and Settings, reducing GPU process memory.
- **History ordering, counts, and Undo edge cases:** Fixed a duplicate day-group key bug that could hide History rows after a system clock setback; prevented slow search or filter loads from overwriting fresher filter counts; kept **Load more** aligned with the active filter; removed succeeded retries from **Failed** immediately; and bound pending deletes to exact entry/note timestamps with non-reused note IDs.
- **Command palette search accuracy:** Typing a new query no longer lets `Enter` or `Ctrl+C` act on a result from the previous query; entries and notes waiting on Undo are hidden from results; **Copy last dictation** filters to dictations so recent answers or edits cannot push it off the list; and screen readers now announce active setting matches properly.
- **Stale navigation links:** Updated assistant calendar guidance to point to **Connectors › Calendar** and updated welcome tour tips from **Settings › General** to **Settings › Startup**.

## v0.1.0

First public release.
