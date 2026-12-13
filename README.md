<p align="center">
  <img src=".github/assets/hero.svg" alt="Vellum: voice dictation and a voice assistant for Windows 11 that show every word they changed" width="100%">
</p>

<p align="center">
  <strong>Native Windows 11 voice dictation and a voice assistant that show every word they changed.</strong>
</p>

<p align="center">
  <a href="https://github.com/UnifiedOblivion/Vellum/releases/latest"><img src=".github/assets/download-button.svg" alt="Download Vellum for Windows 11" height="40"></a>
</p>

<p align="center">
  <a href="https://github.com/UnifiedOblivion/Vellum/releases/latest"><img src="https://img.shields.io/github/v/release/UnifiedOblivion/Vellum?style=flat-square&color=0f0f11&labelColor=19191d" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/Windows-11-0f0f11?style=flat-square&labelColor=19191d&logo=windows11&logoColor=f0f0f3" alt="Windows 11">
  <img src="https://img.shields.io/badge/Tauri_2-Rust_%2B_Svelte_5-0f0f11?style=flat-square&labelColor=19191d&logo=tauri&logoColor=b4a7ff" alt="Tauri 2, Rust, and Svelte 5">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-0f0f11?style=flat-square&labelColor=19191d" alt="MIT License"></a>
</p>

<p align="center">
  <a href="#from-messy-speech-to-clean-text">Overview</a> &middot;
  <a href="#shortcuts">Shortcuts</a> &middot;
  <a href="#features">Features</a> &middot;
  <a href="#install-and-costs">Install &amp; Costs</a> &middot;
  <a href="#privacy-and-data">Privacy</a> &middot;
  <a href="#build-from-source">Build</a>
</p>

---

## From messy speech to clean text

Hold <kbd>Ctrl</kbd>+<kbd>Win</kbd> in any app, talk, and let go. Vellum drops the ums, keeps the correction when you change your mind mid-sentence, spells your terms right, and types the result where your cursor is.

<p align="center">
  <img src=".github/assets/demo-dictation.gif" alt="Recording of Vellum's pill over a notes window: Ctrl+Win is held while a sentence with fillers and a self-correction is spoken, the pill shows Dictating, then Writing, then Inserted, and the cleaned sentence lands at the cursor" width="100%">
</p>

<p align="center">
  <img src=".github/assets/cleanup-demo.svg" alt="The same dictation in Vellum's three views. Changes strikes six removed words in rose and lights two rewritten words; Final text is the clean sentence; Original is what was said" width="100%">
</p>

- **It shows its work.** Every dictation keeps a word-by-word record of what cleanup removed and rewrote, with timing and cost, on your PC.
- **It never loses a take.** Audio is saved to disk before anything goes over the network. A failed dictation can be retried without speaking again, and if the cleanup model fails, local rules finish the job.
- **It stays out of the way.** The overlay never takes focus, your clipboard is restored after pasting, and dictations stay out of Clipboard History.
- **Your key, no middleman.** Requests go straight from your PC to [OpenRouter](https://openrouter.ai/keys) with your own key. No account, no telemetry, no Vellum server.

## Shortcuts

All shortcuts work globally across Windows 11 apps.

<p align="center">
  <img src=".github/assets/shortcuts-keymap.svg" alt="Default global shortcuts shown as sculpted keycaps: Dictate (Ctrl+Win, hold), Hands-free (Ctrl+Win+Space, toggle), Edit or write (Ctrl+Win+Alt, hold), Ask assistant (Ctrl+Win+Shift, hold), Paste last (Alt+Shift+Z, press), and Cancel (Esc, press)" width="100%">
</p>

### Change a shortcut

<p align="center">
  <img src=".github/assets/demo-shortcuts.gif" alt="Recording of the Shortcuts page: Change is clicked on Ask assistant, a chord already used by Edit or write is refused with a conflict message, Ctrl+Alt+Space is held and saved with the keyboard map lighting each key, and Reset restores the default" width="100%">
</p>

1. Open **Shortcuts**. Hover a card to light its keys on the keyboard map.
2. Click **Change**, press the new combination, and let go to save. **Esc** cancels.
3. **Reset** puts one shortcut back; **Reset all** restores every shortcut.

Vellum refuses a combination another action already uses, or one that would get in the way of typing (a lone letter key, or Shift plus a character), and says why. Turn on **Double-tap for hands-free** to start hands-free by tapping Dictate twice.

## Features

### Dictation & editing at cursor

| Feature | What it does |
| --- | --- |
| **No clipped first words** | The mic keeps a 400 ms pre-roll, so the start of a sentence is never lost. |
| **Long dictations** | After 12 seconds, finished stretches are transcribed while you keep talking. Up to 20 minutes a recording. |
| **A backup transcriber** | Defaults to Cohere Transcribe 2 with Mistral Voxtral Mini Transcribe 3 stepping in when the first is slow, fails, or Zero Data Retention is on. Auto-detect or 17 languages. |
| **Names spelled right** | Reads the names and identifiers in the window you're dictating into, on your PC, and uses them. It never inserts a term you didn't say. |
| **Clean pasting** | Your clipboard comes back afterwards and dictations stay out of Clipboard History. A typing mode skips the clipboard altogether. |
| **Edit by voice** | Select text, hold <kbd>Ctrl</kbd>+<kbd>Win</kbd>+<kbd>Alt</kbd>, and say what to change: shorter, friendlier, in Spanish, as a list. Your instruction streams live as you speak, followed by the edited replacement streaming live before insertion. With nothing selected, it writes at the cursor. |

### Voice assistant, tools, and MCP

<p align="center">
  <img src=".github/assets/demo-assistant.gif" alt="Recording of the assistant: Ctrl+Win+Shift is held, a calendar event is circled while saying &quot;move this to Friday at two&quot;, the answer card reads the calendar and waits for confirmation because two guests will be notified, and after Confirm it reports the event updated" width="100%">
</p>

| Feature | What it does |
| --- | --- |
| **Talks back** | Answers out loud a sentence at a time, lowering other apps' audio while it speaks. Your prompt streams live in the overlay as you speak, then hands off seamlessly into the answer card with an accurate 60-second follow-up hairline. |
| **Sees what you mean** | Ask about the window in front of you, or circle up to 8 things on screen while you talk. |
| **Researches** | Searches the web, reads the pages, tells you the answer, and saves a cited report to Notes. |
| **Runs your PC** | Wi-Fi, Bluetooth, dark mode, night light, Do Not Disturb, brightness, audio devices, media, volume, windows (including `next_monitor`), spoken app launching, files, weather, and power. |
| **Works other apps** | Reads and drives native Windows and Electron/WebView2 apps—click, double-click, right-click, hover, type/paste (restoring your clipboard), key combos, scroll, and focus—with smart stability waits, double-cased on-screen step cues, amber confirmation holds, a live card step strip, and instant <kbd>Esc</kbd>/Stop abort. Also hands coding tasks to installed agents (Claude Code, Codex, Gemini, Cursor, OpenCode). |
| **Automatic memory & reminders** | Background automatic memory (**Learn from conversations** on by default; opt-in **Learn from dictation**) extracts lasting user facts with grounding, secret/PII, dedupe, and daily rate guards, surfaces inline **Remembered · Undo** chips right on the overlay card, and manages timers, reminders, alarms, calendars (**Connectors › Calendar**), and Markdown notes. |
| **Reads and sends email** | Built-in IMAP/SMTP mail connectors under **Connectors** for Gmail (app password), Proton Mail (through Proton Mail Bridge), Hostinger Mail, and any custom IMAP/SMTP server. Lists, searches, reads, sends, and replies — sending and replying always ask first. |
| **Connects to your tools** | 23 ready-made MCP connectors (Notion, Linear, GitHub, Jira, Figma, Stripe, and more), plus any remote or local MCP server. |
| **Asks before acting** | Anything that sends, posts, deletes, pays, notifies guests, or shuts down waits for your yes. The check lives in the app's core, so the model can't talk its way past it. |

### Pill overlay & hardware notch widgets

<p align="center">
  <img src=".github/assets/widgets-showcase.svg" alt="Vellum's overlay widgets: pure jet-black hardware top notch with Parchment Wisp companion, Velvet Silk Ribbon wave, and mode-aware live word-by-word preview across Dictate, Edit, and Ask; smoked-obsidian Assistant Notch with Celestial Meridian Globe, machined step cards, and confirmation controls; and the visible native side-edge sliver gliding open into the pinnable Answers drawer" width="100%">
</p>

<p align="center">
  <img src=".github/assets/demo-pill.gif" alt="Recording of the pill above the taskbar: at rest, opening into the ready pill with the Answers companion as the pointer comes near, its menu of recent dictations and switches, the Answers widget and reader, then one dictation through Dictating, Writing and Inserted" width="100%">
</p>

- **Pure-black hardware notch & floating pill:** choose **Dock**, **Compact**, or **Minimal** in **Settings › Appearance** (with a live 16:9 desktop layout preview), dock it flush at the top as a pure `#000000` hardware notch with sweeping concave shoulders, unified in-notch menu, and smooth `540 ms` hover/unhover morphs, or float it above the taskbar.
- **Customizable visuals & dark obsidian notch:** pick **Aurora** (living **Parchment Wisp** companion paired with a tapered luminous velvet silk ribbon wave), **Bars** (machined silver equalizer reeds), or **Halftone** (stepped dot sheet), and switch expanded notch cards between **Atmospheric** (deep smoked obsidian with a whisper-subtle accent horizon) and **Obsidian** (strictly matte dark). While web-searching or researching, the companion smoothly 3D-morphs into Vellum's sculpted **Celestial Meridian Globe**.
- **Instant word-by-word live preview across Dictate, Edit, and Ask:** see words stream live as you speak in every voice mode—with mode-aware headers, icons, literal instruction/prompt formatting, and seamless `Ctrl+Win` chord upgrades—via stabilized local Windows 11 speech with fast progressive OpenRouter refinement (or an optional Deepgram Nova-3 BYOK streaming key), then watch Vellum's authoritative OpenRouter pass clean, edit, or hand off to the Assistant card on release.
- **Multi-monitor side-edge sliver & auto-close:** dock **Answers** to the **Left edge** (default) or **Right edge** to show a sleek native Win32 resting edge tab (~46 KB cached surface, 0% idle CPU, zero extra WebView2) on **every connected monitor**—with smart outer-edge vs. monitor-seam dwell, fullscreen and window-drag protection, smooth `500 ms / 380 ms` edge glides, pin lock, and leave auto-close.
- **Light on resources:** zero-allocation global keyboard hook, adaptive deep-idle pointer backoff, zero-copy mono audio capture, and automatic idle working-set trimming keep Vellum quiet and responsive all day without ever stealing focus from the window you're typing in.

### Everything else

<p align="center">
  <img src=".github/assets/demo-workspace.gif" alt="Recording of Vellum's main window: on Home the 70-day activity horizon is read day by day and switched to the hour-of-day grid, the command palette (Ctrl+K) is opened and a search for &quot;build&quot; finds three dictations, and the chosen one opens in History's list and inspector with its changes, removed words and stage timing" width="100%">
</p>

| Feature | What it does |
| --- | --- |
| **Command palette** | Press <kbd>Ctrl</kbd>+<kbd>K</kbd> anywhere in Vellum to jump to any page, setting, action, dictation, or note. Searches only this PC. |
| **History** | List and inspector view with filter chips (All, Dictation, Edits, Answers, Failed), quiet editorial cleanup diffs, three detail views (Changes, Final text, and Original), a collapsible edit ledger, a monochrome stage timing rail, cost, **Teach spelling** from any highlighted phrase straight into Dictionary, **Save as note** on answers, **Retry** from saved audio for failed dictations, and 6-second **Undo** on delete. |
| **Answers** | The last 20 assistant replies, grouped by day, one click from the pill or sliding smoothly out from a pinnable left or right screen-edge notch on any monitor, with one-click **Save note** on both the live answer card and the reader. |
| **Home** | An optional **Test dictation** pad (open during first-run setup, toggled from the top bar afterward), an expanded 2×2 **Recent** grid that opens directly in History, four 14-day dot-spark metrics, and an interactive 70-day activity horizon and hour-of-day grid. |
| **Dictionary & snippets** | 216 built-in spellings of tech and AI terms, your own words with fixes for misheard ones, and spoken shortcuts that expand into text. |
| **Styles & models** | Four cleanup levels from **Raw** to **Polished**; switches for fillers, repeats, self-corrections, and spoken commands like "new line"; four tones; per-app styles for code, chat, and email; a live Changes / Clean editorial proof sheet with Short and Long samples and word-reduction counts; and a measured cleanup model picker in **Settings › Models** (defaulting to **GLM 5.3 Flash**, alongside six other measured models). |
| **Settings & undo** | Regrouped sidebar and Settings with **Find a setting**, Mail and Calendar under **Connectors**, and 6-second **Undo** toasts (<kbd>Ctrl</kbd>+<kbd>Z</kbd>) in place of delete prompts for local items, memory facts, and non-repeating reminders. |
| **Updates** | Checks GitHub Releases at launch and every 6 hours, asks before installing (at once while Vellum is in front, otherwise once you're idle), verifies the installer's signature, and keeps your data. After an upgrade, offers to switch to new default models. |
| **Accessibility** | Full keyboard navigation, reduced motion, Windows high contrast, and your choice of accent color. |

<table>
  <tr>
    <td width="50%">
      <img src="docs/screens/appearance.png" alt="Settings Appearance page showing the live 16:9 desktop layout preview with the top hardware notch and left screen-edge tab, plus pill style and surface controls" width="100%">
      <br><sub><strong>Appearance &amp; hardware notch</strong> — Live 16:9 desktop preview, top/bottom notch styles, and multi-monitor edge sliver controls.</sub>
    </td>
    <td width="50%">
      <img src="docs/screens/memory.png" alt="Assistant Memory page showing Memory, Learn from conversations, opt-in Learn from dictation, quick-add bar, and saved/learned fact cards" width="100%">
      <br><sub><strong>Automatic memory</strong> — Curated long-term memory with conversation learning, opt-in dictation learning, locking, and instant undo.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/screens/cleanup.png" alt="Styles page showing a live Changes/Clean proof sheet and per-app cleanup controls" width="100%">
      <br><sub><strong>Styles</strong> — Live Changes / Clean proof sheet, independent switches, and per-app overrides.</sub>
    </td>
    <td width="50%">
      <img src="docs/screens/history.png" alt="History page showing the list beside the inspector: a dictation's changes, its ledger of removed words, the stage timing rail, and Retry on a failed dictation" width="100%">
      <br><sub><strong>History &amp; Teach spelling</strong> — Word-level diff ledger, timing breakdown, cost, Teach spelling, and one-click retry.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/screens/assistant.png" alt="Assistant page showing the Ask composer, architecture map, and capability switches" width="100%">
      <br><sub><strong>Voice assistant &amp; PC control</strong> — Multi-step tool loop, screen context, research, app automation, and confirmation gates.</sub>
    </td>
    <td width="50%">
      <img src="docs/screens/shortcuts.png" alt="Shortcuts page showing the 75% Windows keyboard map and shortcut binding cards" width="100%">
      <br><sub><strong>Shortcuts</strong> — Interactive 75% Windows keyboard map and global chord bindings.</sub>
    </td>
  </tr>
</table>

## Install and costs

### Install (Windows 11)

1. **Download** from [Releases](https://github.com/UnifiedOblivion/Vellum/releases/latest):
   - **Installer (`Vellum_*_x64-setup.exe`):** standard Windows install with signature-checked in-app updates.
   - **Portable (`Vellum_*_x64-portable.zip`):** extract anywhere and run `Vellum.exe` with no installer required. Keeps settings, history, notes, logs, and WebView2 data in `data\` next to the executable (leaves `Start with Windows` off by default; update by replacing `Vellum.exe` while keeping `data\`).
   - Builds aren't code-signed yet, so Windows SmartScreen may warn on first run: choose **More info › Run anyway**.
2. **Add your OpenRouter key** in the welcome tour or in **Settings › Account**. It's stored in Windows Credential Manager (never plaintext on disk), or can be supplied via `VELLUM_OPENROUTER_KEY`.
3. **Hold <kbd>Ctrl</kbd>+<kbd>Win</kbd>** in any app, speak, and let go.

Closing the window keeps Vellum in the system tray, and **Start with Windows** starts it there when you sign in.

### Costs

Vellum is free and MIT-licensed: no subscription, no markup. You pay the model providers directly from your [OpenRouter](https://openrouter.ai/keys) balance.

- **Free modes:** **Raw** and **Light** cleanup run on your PC, and dictations under 4 words skip the cleanup model.
- **No surprises:** each request's cost is saved with the dictation, and the sidebar shows your remaining balance, turning amber below $1.
- **Optional extras:** the assistant's web search and research are billed per use and can be switched off.

## Privacy and data

Vellum has no telemetry, no analytics, and no Vellum backend server.

### Local storage (`%APPDATA%\Vellum`, or `.\data\` in portable mode)

| Path | Contents |
| --- | --- |
| `settings.json` | Preferences, shortcuts, styles, dictionary, snippets, and connector configs (no secrets) |
| `history.db` | Local SQLite dictation history and usage stats (optional 1, 7, 30, or 90-day retention; can be disabled) |
| `assistant.db` | Local SQLite database for notes, research reports, reminders, alarms, and memory facts |
| `calendar.db` | Local SQLite calendar (used when you select **On this PC** under **Connectors › Calendar**) |
| `connectors/` | OAuth refresh tokens, optional Google client secret, MCP bearer tokens, and mail passwords encrypted with Windows DPAPI (`CryptProtectData`) |
| `recordings/` | 16 kHz WAV audio written prior to STT; deleted immediately after insertion unless **Keep audio recordings** is on or a dictation fails |
| `icons/` | Cached app icons for History entries |
| `vellum.log` | Operational log rotated at 2 MB to `vellum.old.log`; never logs transcript text |

### Credentials, network, and boundaries

- **Keys:** your OpenRouter key (and an optional ElevenLabs key) live in Windows Credential Manager, never in `settings.json`.
- **Where data goes:** only from your PC to OpenRouter (speech, cleanup, the assistant), public web pages the assistant reads for research, Open-Meteo for weather, GitHub for updates, and mail, calendar, or MCP services you connect yourself.
- **Your controls:** **Settings › Privacy** can limit OpenRouter to providers that keep no data, stop the assistant's screenshots (dictation never sends one), turn off on-screen terms, and turn off or expire history. Password fields and password managers are always skipped.

## Build from source

### Requirements

- Windows 11, [Rust](https://rustup.rs) 1.85+ (`x86_64-pc-windows-msvc`), [Node.js](https://nodejs.org) 20+, and Visual Studio C++ Build Tools (*Desktop development with C++*).

### Commands

```sh
npm ci
npm run tauri dev                         # development build with hot reload
npm run tauri build                       # NSIS installer in src-tauri/target/release/bundle/nsis
npx svelte-check --threshold warning      # frontend typecheck
npm run build                             # production frontend bundle
cargo test --manifest-path src-tauri/Cargo.toml --lib -- --skip live_
node dev/checks/review.mjs                # headless browser UI checks
```

Optional environment variables are listed in [`env.example`](env.example) (`VELLUM_OPENROUTER_KEY`, `ELEVENLABS_API_KEY`, and optional build-time Google/Microsoft Calendar OAuth client IDs—builds without them let you paste your own under **Connectors › Calendar › Advanced**).

<details>
<summary>Previewing the Svelte UI in a browser without Tauri</summary>

```sh
npm run dev -- --port 5199 --strictPort
```

Open `http://localhost:5199/dev/harness.html?demo#home` (`home`, `history`, `dictionary`, `styles`, `shortcuts`, `assistant`, `notes`, `connectors`, `settings`; query flags: `?tour`, `?calm`, `?overlay=idle&pill=ready`, `?overlay=dictate|command|ask`, `?overlay=answer`).

</details>

<details>
<summary>Publishing a signed release (maintainers)</summary>

Match the version in `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`, then push an annotated tag whose message becomes **What's new** (lightweight tags are refused):

```sh
git tag -a v0.6.0 -m "Hardware notch refinements, multi-monitor edge sidebar, automatic memory, upgraded PC/app control, and system resource optimizations" && git push origin v0.6.0
```

[`.github/workflows/release.yml`](.github/workflows/release.yml) builds and signs the NSIS installer using `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (matching `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`), packages the standalone portable zip (`Vellum_<version>_x64-portable.zip`), and drafts a GitHub Release with the installer, signature, `latest.json`, and portable zip.

</details>

### Project layout

```text
Vellum/
├── assets/                   # Parchment Wisp app icon
├── dev/                      # Browser-only mocked IPC harness and automated UI checks
├── docs/
│   ├── screens/              # App screenshots used in this README
│   └── sounds/               # Synthesized start, stop, and error cues
├── src/                      # Svelte 5 + TypeScript UI
│   ├── components/           # Obsidian Press components, command palette, keyboard map, diff viewer, horizon plots
│   ├── lib/                  # IPC client, stores, shortcut capture, undo, updater, icons
│   ├── overlay/              # Floating pill, pill menu, Answers panel, answer card
│   └── pages/                # Home, History, Dictionary, Styles, Assistant, Notes, Connectors, Shortcuts, Settings, Tour
├── src-tauri/src/            # Native Rust core (hotkey, audio, pipeline, live_stt, openrouter, cleanup, vocab,
│                             # insert, screen, ink, assistant, tools, winsettings, operate, research,
│                             # coding_agents, mcp, mail, calendar, speech, history, pending, recall,
│                             # pill, sliver, memory, sandbox, update, secrets)
├── DESIGN.md                 # Obsidian Press / Horizon design system
└── PRODUCT.md                # Product scope and principles
```

## Contributing & License

Contributions are welcome—see [CONTRIBUTING.md](CONTRIBUTING.md) and our [Code of Conduct](CODE_OF_CONDUCT.md). Report security issues privately via [SECURITY.md](SECURITY.md).

Typography uses [Geist and Geist Mono](https://vercel.com/font) (OFL) and [Literata](https://github.com/googlefonts/literata) (OFL); service icons use [Simple Icons](https://simpleicons.org) (CC0).

Licensed under the [MIT License](LICENSE).
