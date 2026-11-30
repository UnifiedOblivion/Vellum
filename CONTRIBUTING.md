# Contributing to Vellum

Thank you for your interest in contributing to Vellum. Vellum is a native Windows 11 voice dictation app and voice assistant built with Tauri 2, Rust, and Svelte 5.

## Development setup

### Requirements

- Windows 11
- [Rust](https://rustup.rs) 1.85 or newer (`x86_64-pc-windows-msvc` toolchain)
- [Node.js](https://nodejs.org) 20 or newer
- Visual Studio C++ Build Tools (Desktop development with C++ workload)

### Run locally

```sh
npm ci
npm run tauri dev
```

Your OpenRouter API key is stored in Windows Credential Manager. For development, you can set `VELLUM_OPENROUTER_KEY` in a local `.env` file (never commit `.env`) or in your shell. Optional OAuth and debug environment variables are documented in [`env.example`](env.example).

### Preview UI pages without launching Tauri

The dev harness renders the Svelte UI in an ordinary browser with mocked Tauri IPC so you can inspect layouts and states quickly:

```sh
npm run dev -- --port 5199 --strictPort
```

Open `http://localhost:5199/dev/harness.html?demo#home`. Supported routes include `home`, `history`, `dictionary`, `styles`, `shortcuts`, `assistant`, `notes`, `connectors`, and `settings`. Add `?tour` to inspect the first-run walkthrough, `?calm` for reduced motion, or `?overlay=dictate`, `?overlay=ask`, and `?overlay=answer` for the floating overlay.

## Project boundaries and conventions

- **Rust owns the hot path (`src-tauri/src/`):** Global keyboard hook, audio capture, audio persistence, network requests, local cleanup rules, screen context (UI Automation and on-device OCR), text insertion, SQLite storage, MCP connectors, and voice playback. Keep UI and WebView overhead off the critical path.
- **Svelte 5 interface (`src/`):** Uses Svelte 5 runes and TypeScript. Follow [`DESIGN.md`](DESIGN.md) ("Obsidian Press") for any UI change:
  - **The One Colour Rule:** Reserve the main color (violet by default) strictly for live states and user-selected active items. Rose is for failures and removals; amber is for warnings.
  - **The Pearl Rule:** Controls (buttons, switches, sliders, focus rings, selection indicators) stay pearl or neutral.
  - **The Glyph Rule:** Pair every state with a drawn glyph and a word. Do not use status dots.
  - **The Tabular Figures Rule:** Use tabular lining figures for changing numbers.
  - **Events over polling:** Refresh UI state from Tauri events rather than timers.
- **Privacy and safety invariants:**
  - Never log transcript text or secrets to `vellum.log`.
  - Keep audio saved locally before STT network calls so failed dictations remain retryable.
  - Preserve password-field and password-manager exclusions in screen context and `operate_app`.
  - Keep Rust-side confirmation gates intact for risky assistant actions (sending, deleting, purchases, power actions, note deletion, calendar deletes or guest invites, and MCP connector writes).
- **Voice and copy:** Use plain, active US English. Keep UI copy direct and accurate to what the code does.

## Before opening a pull request

Run the frontend typecheck and Rust unit tests locally:

```sh
npx svelte-check --threshold warning
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

## Pull request guidelines

- Keep pull requests focused on a single bug fix, feature, or improvement.
- For larger changes, open an issue first to discuss the approach and confirm alignment with [`PRODUCT.md`](PRODUCT.md) and [`DESIGN.md`](DESIGN.md).
- Include before/after screenshots for UI changes (captured from the app or `/dev/harness.html?demo`).
- Update `README.md` or design documentation when behavior, shortcuts, or defaults change.
- Never commit API keys, personal paths, local recordings, or `.env` files.

## Community standards

All contributors are expected to follow the [Code of Conduct](CODE_OF_CONDUCT.md). By submitting a pull request, you agree that your contributions will be licensed under the [MIT License](LICENSE).
