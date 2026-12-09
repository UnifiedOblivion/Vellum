# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

(A Tauri 2 desktop app for Windows 11. The UI is HTML/CSS rendered in WebView2; the design language follows Windows 11 conventions — Mica backdrop, title-bar controls on the right, Segoe-era spacing expectations — rather than a mobile platform.)

## Stack

Tauri 2 (Rust core) + Svelte 5 + Vite. Rust owns everything on the hot path (keyboard hook, mic capture, network, paste); the webview only renders settings and the overlay.

## Users

A public audience who bring their own OpenRouter API key (BYOK). They dictate across four situations, all first-class:

- Developers prompting AI tools and writing in code editors and terminals (technical vocabulary, no unwanted formatting).
- People writing documents and email (polished prose).
- Chat and messaging (quick, casual replies in Slack, Teams, Discord).
- People who need to type less for physical reasons (RSI, accessibility); reliability and hands-free use matter most to them.

## Product Purpose

Vellum turns speech into clean text in any Windows app: hold a shortcut, speak, release, and the cleaned text is pasted at the cursor. It also edits selected text by voice and answers spoken questions about what is on screen. Success means the user stops reaching for the keyboard because dictation is faster, more accurate and more dependable than typing.

## Positioning

A fast, light, open-source dictation app for Windows: a native Rust core instead of an Electron app, open-weights speech recognition through the user's own OpenRouter key, transparent cleanup controls the user can tune per app, and a pipeline that never loses a dictation (audio is saved before any network call and can be retried).

## Operating Context

- Lives in the system tray; the main window is opened occasionally for settings, history and stats, then closed.
- The always-visible surface is a small non-focus-stealing overlay at the bottom of the screen during dictation.
- Users dictate into other apps all day; Vellum must never steal focus or disturb the clipboard.

## Capabilities and Constraints

- Windows 11 only for v1.
- Modes: Dictate (hold Ctrl+Win), hands-free (double-tap or Ctrl+Win+Space), Command/Edit (Ctrl+Win+Alt: edit the selection or write at the cursor), Ask (Ctrl+Win+Shift: screen-aware answer card), Paste last (Alt+Shift+Z).
- Speech-to-text: Cohere Transcribe 2 via OpenRouter (default), Mistral Voxtral Mini Transcribe 3 hedged and ZDR fallback.
- Cleanup: Raw / Light (local rules) / Standard / Polished, with separate controls for fillers, redundancy, self-corrections, spoken formatting, smart formatting, tone, custom instructions; per-app style overrides.
- Dictionary (vocabulary + misheard forms) and snippets.
- Local-only history (SQLite) with timing breakdown and retry; local stats.
- Deferred to v1.1: MCP tool agent with action confirmations, learning from corrections, streaming partials.

## Brand Commitments

- Name: Vellum (fine writing parchment). A dark theme with an exceptionally polished, premium look and feel.
- App icon: the "Parchment Wisp" companion mark on a dark obsidian squircle (`assets/icon.svg`).

## Evidence on Hand

- No testimonials, customers, benchmarks of Vellum itself, or pricing exist yet. Do not invent them. Latency and memory figures for Vellum must come from measurement.

## Product Principles

1. Never lose the user's words: save first, retry always possible, degrade to local cleanup rather than fail.
2. Never get in the way: no focus stealing, no clipboard pollution, nothing running that the user did not ask for.
3. Show the user what happened: timings, models, styles and costs are visible, not hidden.
4. Tunable without being fiddly: good defaults per app, with every cleanup behaviour adjustable.

## Accessibility & Inclusion

Users include people with RSI or motor impairments: every action must be reachable by keyboard, hands-free mode must be dependable, focus states visible, and text contrast at least WCAG AA.
