# Vellum and three other dictation apps

Checked on 2026-12-09. Each fact below comes from the app's own pricing page, help centre, terms, repository or README, read on that date. Individual plans only; team and business plans are left out.

| App | Price | Free-tier limit | Account | Where speech is processed | Licence |
| --- | --- | --- | --- | --- | --- |
| Vellum | Free | No Vellum plan or tier. Model usage is paid from your own OpenRouter balance. | No Vellum account. An OpenRouter key is required. | In the cloud, through OpenRouter with your own key. Raw and Light cleanup run on your PC. | MIT |
| Wispr Flow | Pro: $15 a month, or $12 a month billed annually | Weekly. On Mac and Windows, dictation slows after 2,000 words a week and new dictations are blocked after 5,000; the allowance resets each Sunday and can differ by account. | Required | In the cloud | Proprietary (Terms of Service) |
| Aqua Voice | Pro: $12 a month, or $10 a month billed annually | 2,000 free words (the first 2,000, not a weekly allowance) and the first 3 meetings | Required | In the cloud | Proprietary (Terms of Service) |
| Handy | Free | None stated | None in the documented setup steps | On your computer | MIT |

## Sources

### Vellum

All Vellum cells: [README.md](https://github.com/UnifiedOblivion/Vellum/blob/main/README.md), read on 2026-12-09 (commit 63fae52).

- Price: "Vellum is free and MIT-licensed: no subscription, no markup. You pay the model providers directly from your OpenRouter balance."
- Free-tier limit: same sentence as Price.
- Account: "Requests go straight from your PC to OpenRouter with your own key. No account, no telemetry, no Vellum server." and "Add your OpenRouter key in the welcome tour or in Settings › Account."
- Where speech is processed: "Where data goes: only from your PC to OpenRouter (speech, cleanup, the assistant)" and "Raw and Light cleanup run on your PC".
- Licence: "Licensed under the MIT License."

### Wispr Flow

- Price: <https://wisprflow.ai/pricing>, read on 2026-12-09.
- Free-tier limit: <https://docs.wisprflow.ai/articles/3715544288-weekly-word-limit-not-resetting-troubleshooting-guide> and <https://docs.wisprflow.ai/articles/4760791189-free-tier-weekly-word-cap-and-bonus-words-remove-desktop-trial-experiment>, read on 2026-12-09.
- Account: <https://wisprflow.ai/terms-of-service> (section 1, "Your Account"), read on 2026-12-09.
- Where speech is processed: <https://wisprflow.ai/data-controls>, read on 2026-12-09.
- Licence: <https://wisprflow.ai/terms-of-service> (sections 4 and 7), read on 2026-12-09.

### Aqua Voice

- Price: <https://aquavoice.com/pricing>, read on 2026-12-09.
- Free-tier limit: <https://aquavoice.com/pricing> and <https://aquavoice.com/llms.txt> ("within their first 2,000 words"), read on 2026-12-09.
- Account: <https://aquavoice.com/info/terms> (section 2) and <https://aquavoice.com/guide/getting-started-windows>, read on 2026-12-09.
- Where speech is processed: <https://aquavoice.com/llms.txt> ("Audio is processed in the cloud"), read on 2026-12-09.
- Licence: <https://aquavoice.com/info/terms> (sections 2 and 4), read on 2026-12-09.

### Handy

- Price: <https://github.com/cjpais/Handy> (README, "Why Handy?"), read on 2026-12-09.
- Free-tier limit: same README, read on 2026-12-09.
- Account: same README ("Quick Start", "Installation"), read on 2026-12-09.
- Where speech is processed: same README ("This happens on your own computer without sending any information to the cloud."), read on 2026-12-09.
- Licence: <https://github.com/cjpais/Handy/blob/main/LICENSE> (MIT, as reported by the GitHub API), read on 2026-12-09.

## Built with

| App | Built with | Source, read on 2026-12-09 |
| --- | --- | --- |
| Vellum | Tauri 2: a Rust core and a Svelte 5 UI | [README.md](https://github.com/UnifiedOblivion/Vellum/blob/main/README.md) |
| Wispr Flow | Electron, per third-party scans of the shipped Windows and macOS apps (no vendor statement found) | <https://desktopinsights.com/apps/wispr-flow?platform=windows>, <https://desktopinsights.com/apps/wispr-flow> |
| Aqua Voice | Electron front end with native Swift and C# parts, per its own job post; a third-party scan of the macOS app agrees (no scan of the Windows build found) | <https://jobs.ashbyhq.com/aqua-voice/5b75db44-55be-4195-9705-58f08fa76223>, <https://desktopinsights.com/apps/aqua-voice> |
| Handy | Tauri 2 and Rust | <https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml> |

## Features

Checked on 2026-12-09 against each app's own site, help centre, `llms.txt` or repository README. A checkmark (`✓`) means the feature is confirmed in the vendor's own documentation; a dash (`—`) means not found in the vendor's documentation read on that date (never a claim that a rival cannot add it).

| Feature | Vellum | Wispr Flow | Aqua Voice | Handy |
| --- | :---: | :---: | :---: | :---: |
| Edit selected text by voice | ✓ | ✓ | ✓ | — |
| Built-in assistant | ✓ | ✓ | — | — |
| Works other apps (UI control) | ✓ | — | — | — |
| Calls external MCP servers (client) | ✓ | — | — | — |
| Open source (MIT) | ✓ | — | — | ✓ |
| No account required | ✓ | — | — | ✓ |

### Feature sources (read 2026-12-09)

- **Vellum:**
  - Edit selected text (`Ctrl+Win+Alt`): [README.md](https://github.com/UnifiedOblivion/Vellum/blob/main/README.md) ("Edit by voice", line 79).
  - Built-in assistant (`Ctrl+Win+Shift`, speaks answers aloud, web research, calendar, mail, notes, reminders): [README.md](https://github.com/UnifiedOblivion/Vellum/blob/main/README.md) ("Voice assistant, tools, and MCP", lines 87–97).
  - Works other apps (`operate_app` clicks and types through Windows UI Automation controls step by step, Esc stops): [README.md](https://github.com/UnifiedOblivion/Vellum/blob/main/README.md) (line 93) and `src-tauri/src/operate.rs` (lines 1–24). Also hands coding tasks to installed agents (`src-tauri/src/agents.rs`, `src-tauri/src/coding_agents.rs`).
  - Calls external MCP servers (23 ready-made MCP connectors plus any local or remote MCP server): [README.md](https://github.com/UnifiedOblivion/Vellum/blob/main/README.md) (line 96) and `src/lib/connectors.ts` (lines 106–138).
  - Open source (MIT) & No Vellum account (uses your own OpenRouter key): [README.md](https://github.com/UnifiedOblivion/Vellum/blob/main/README.md) (lines 17, 46, 171).
- **Wispr Flow:**
  - Edit selected text: `✓` — Command Mode (Beta, off by default, available on trials and paid personal/Enterprise plans): <https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode>.
  - Built-in assistant: `✓` — Ask Anything / Ask Wispr assistant and meeting drawer (drafts/sends Gmail, answers from meeting context): <https://docs.wisprflow.ai/articles/7831254539-sending-email-from-ask-anything-results-errors-and-retries> and <https://docs.wisprflow.ai/articles/7436544674-memory-preference-documents-fill-in-meeting-prep-summaries-assistant-and-dictation-preferences>.
  - Works other apps (UI control): `—` (not found in `docs.wisprflow.ai` help centre).
  - Calls external MCP servers (client): `—` (not found as a general MCP client; Wispr Flow exposes a remote MCP server so Claude/ChatGPT can read Flow Notetaker transcripts at <https://docs.wisprflow.ai/articles/9551372685-connect-an-mcp-client-to-wispr-flow-remote-mcp-server>, plus built-in Calendar/Gmail/Slack connectors for meeting summaries at <https://docs.wisprflow.ai/articles/9962971864-connectors-in-wispr-flow-connect-disconnect-and-organization-blocked-connectors>).
  - Open source: `—` (proprietary; <https://wisprflow.ai/terms-of-service>).
  - No account required: `—` (account required; <https://wisprflow.ai/terms-of-service>, section 1).
- **Aqua Voice:**
  - Edit selected text: `✓` — Edit Mode (select text anywhere, hold Aqua key, speak change; included on all desktop plans): <https://aquavoice.com/edit-mode> and <https://aquavoice.com/llms.txt>.
  - Built-in assistant: `—` (not found; Aqua Voice documents dictation, Edit Mode, Notetaker meeting transcripts/summaries, and Aqua Pen which pastes circled screenshots into external AI apps like Claude, ChatGPT, and Cursor: <https://aquavoice.com/llms.txt>).
  - Works other apps (UI control): `—` (not found in <https://aquavoice.com/llms.txt>).
  - Calls external MCP servers (client): `—` (not found as an MCP client; Aqua Voice exposes an MCP server at `https://api.aquavoice.com/mcp` so external AI clients can read Aqua dictations and meetings: <https://aquavoice.com/mcp> and <https://aquavoice.com/llms.txt>).
  - Open source: `—` (proprietary; <https://aquavoice.com/info/terms>).
  - No account required: `—` (account required; <https://aquavoice.com/info/terms>, section 2).
- **Handy:**
  - Edit selected text: `—` (not found in <https://github.com/cjpais/Handy/blob/main/README.md>; Handy documents offline speech-to-text with optional post-processing of dictated text).
  - Built-in assistant: `—` (not found in <https://github.com/cjpais/Handy/blob/main/README.md>).
  - Works other apps (UI control): `—` (not found in <https://github.com/cjpais/Handy/blob/main/README.md>).
  - Calls external MCP servers (client): `—` (not found in <https://github.com/cjpais/Handy/blob/main/README.md>).
  - Open source (MIT): `✓` — <https://github.com/cjpais/Handy/blob/main/LICENSE> and <https://github.com/cjpais/Handy/blob/main/README.md>.
  - No account required: `✓` — <https://github.com/cjpais/Handy/blob/main/README.md> ("Quick Start", "Installation").

Prices and limits change. This page was checked on 2026-12-09; check each vendor's page for the current figures.
