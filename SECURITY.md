# Security Policy

## Reporting a vulnerability

Please do not report security vulnerabilities through public GitHub issues or pull requests.

Use GitHub's private vulnerability reporting feature (**Security › Advisories › Report a vulnerability** in this repository) to send details privately to the maintainers.

When reporting an issue, include:

- A clear description of the vulnerability and its potential impact.
- Step-by-step reproduction instructions or a minimal proof of concept.
- The affected Vellum version or commit SHA and your Windows 11 build.
- Any suggested mitigation or patch, if you have one.

Maintainers will review private reports, confirm reproduction, and coordinate disclosure before any details are published.

## Supported versions

Security fixes are applied to the `main` branch. Please verify that the issue reproduces on the latest commit before reporting.

## Security architecture

Vellum is designed as a local-first Windows 11 client with no Vellum backend server:

- **API keys:** Your OpenRouter key and optional ElevenLabs key are stored in **Windows Credential Manager** (under the `Vellum` service), never written to `settings.json` or `vellum.log`.
- **OAuth and connector credentials:** Calendar refresh tokens, user-supplied OAuth client secrets, and MCP connector tokens are encrypted to the current Windows user with **Windows DPAPI** (`CryptProtectData`) under `%APPDATA%\Vellum\connectors\`.
- **Logs:** `%APPDATA%\Vellum\vellum.log` records operational events and timings only; transcript text is never logged.
- **Screen and app-control boundaries:** Screen context (`screen.rs`) and app control (`operate.rs`) skip password fields and known password managers. `operate_app` never acts on Vellum's own windows and verifies that mouse clicks land inside the target window.
- **Confirmation gates:** Risky assistant actions — sending, posting, submitting, deleting, purchasing, or signing out in another app; system power actions other than lock; deleting notes; deleting calendar events or notifying guests; and non-read-only MCP connector tools (when enabled) — are gated in Rust (`assistant.rs`). Approval is bound to the exact tool call and accepted only on the immediately following turn after you confirm.
- **Network routing:** Audio, prompts, and tool requests go directly from your PC to the providers and MCP servers you configure. Settings › Privacy offers a zero-data-retention switch (`zdr: true`) for OpenRouter requests.
