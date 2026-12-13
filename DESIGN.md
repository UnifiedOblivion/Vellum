---
name: Vellum
description: Voice dictation and a voice assistant for Windows 11 that show exactly what they changed.
colors:
  bg-well: "#060607"
  bg-rail: "#050506"
  bg-canvas: "#0a0a0b"
  bg-folio: "#0f0f11"
  bg-surface: "#131316"
  bg-raised: "#19191d"
  bg-pressed: "#222227"
  bg-menu: "#16161a"
  bg-dialog: "#121215"
  text: "#f4f4f6"
  text-2: "#a6a6ae"
  text-3: "#888891"
  text-4: "#5a5a63"
  text-inv: "#09090b"
  primary-bg: "#f0f0f3"
  accent: "#ffffff"
  live-deep: "#5e4cc7"
  live: "#8b7af0"
  live-2: "#b4a7ff"
  live-pale: "#ddd6ff"
  ok: "#f0f0f2"
  danger: "#f0717c"
  danger-solid: "#dc4c58"
  warn: "#f0b44c"
  border-subtle: "rgba(255, 255, 255, 0.055)"
  border: "rgba(255, 255, 255, 0.08)"
  border-control: "rgba(255, 255, 255, 0.115)"
  border-strong: "rgba(255, 255, 255, 0.19)"
typography:
  hero:
    fontFamily: "Geist Variable, Segoe UI Variable Text, Segoe UI, system-ui, sans-serif"
    fontSize: "38px"
    fontWeight: 700
    lineHeight: 1.04
    letterSpacing: "-0.04em"
  greet:
    fontFamily: "Geist Variable, Segoe UI, system-ui, sans-serif"
    fontSize: "28px"
    fontWeight: 680
    lineHeight: 1.1
    letterSpacing: "-0.03em"
  page:
    fontFamily: "Geist Variable, Segoe UI, system-ui, sans-serif"
    fontSize: "22px"
    fontWeight: 650
    lineHeight: 1.15
    letterSpacing: "-0.028em"
  section:
    fontFamily: "Geist Variable, Segoe UI, system-ui, sans-serif"
    fontSize: "17px"
    fontWeight: 600
    lineHeight: 1.25
  body:
    fontFamily: "Geist Variable, Segoe UI, system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 500
    lineHeight: 1.5
  help:
    fontFamily: "Geist Variable, Segoe UI, system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: 450
    lineHeight: 1.45
  label:
    fontFamily: "Geist Variable, Segoe UI, system-ui, sans-serif"
    fontSize: "11px"
    fontWeight: 500
    lineHeight: 1.2
  manuscript:
    fontFamily: "Literata Variable, Literata, Georgia, serif"
    fontSize: "15.5px"
    fontWeight: 400
    lineHeight: 1.68
  figure:
    fontFamily: "Geist Variable, Segoe UI, system-ui, sans-serif"
    fontSize: "26px"
    fontWeight: 650
    lineHeight: 1.05
    letterSpacing: "-0.03em"
  keycap:
    fontFamily: "Geist Variable, Segoe UI, system-ui, sans-serif"
    fontSize: "11.5px"
    fontWeight: 600
    lineHeight: 1
rounded:
  xs: "4px"
  sm: "6px"
  md: "8px"
  lg: "12px"
  xl: "16px"
  soft: "5px"
  soft-md: "3px"
  soft-sm: "2px"
  pill: "9999px"
spacing:
  s-1: "4px"
  s-2: "8px"
  s-3: "12px"
  s-4: "16px"
  s-5: "20px"
  s-6: "24px"
  s-8: "32px"
  s-10: "40px"
  s-12: "48px"
components:
  button-primary:
    backgroundColor: "{colors.primary-bg}"
    textColor: "{colors.text-inv}"
    rounded: "{rounded.md}"
    height: "32px"
  button:
    backgroundColor: "rgba(255, 255, 255, 0.04)"
    textColor: "{colors.text}"
    rounded: "{rounded.md}"
    height: "32px"
  folio:
    backgroundColor: "{colors.bg-folio}"
    rounded: "{rounded.lg}"
  keycap:
    backgroundColor: "linear-gradient(180deg, #25252a, #1a1a1e)"
    textColor: "#ffffff"
    rounded: "{rounded.sm}"
    height: "24px"
  nav-item:
    textColor: "{colors.text-2}"
    rounded: "7px"
    height: "30px"
  topbar:
    backgroundColor: "{colors.bg-canvas}"
    height: "44px"
---

# Design System: Vellum

## Overview

**North star: "Obsidian Press."** Vellum is a true dark-mode Windows 11 tool built like a precision instrument: a pure neutral obsidian ladder with no blue cast, one 44px top bar that names the page and holds the command field and the page's own controls, a flat sidebar, pearl-white controls, sculpted keycaps and Literata for anything you said. It takes its clarity from T3 Code (the top bar, flat rows, 1px hairlines, bevels that vanish on press, hover-reveal scrollbars) and keeps Vellum's own identity: the Parchment Wisp mark, the slat icon family, ActionGlyph and its lit wells, the halftone horizon, and the main colour.

**Direction: "Horizon."** The ground is ink (#060607) under one faint overhead light. Panes are a gradient and hairlines, never glass. The halftone appears only where it carries meaning or atmosphere: Home's activity (your words are the ridge), the tour and the launch veil, and first-run empty states. A working page is calm and fast first, so lists, editors, Settings and the command palette carry none.

There is one main colour (violet unless you choose another) and it means only that something is live, or that you chose it: Vellum listening, writing or processing, the mark's slats, the selected voice. One named exception: the words cleanup wrote (see "The Rewritten Words Exception"). Every other control is pearl white. Beyond the main colour, colour is identification only, and only for brand logos in their own colours; the five shortcuts carry no hue. Rose and amber appear only for failure and warnings.

It is an Operate surface: scanability, consistency and the real usage scene come first. Craft lives in exact values: hairlines at 5.5–19% white, 1px top bevels, tabular figures, and motion that settles in 120–220ms.

**Key characteristics**
- A 220px rail and a 44px top bar share one baseline; the workspace below is ink (`bg-canvas`) under one faint light, with no emblems and no header bands.
- Each page has one title, in the top bar. The page itself opens straight on its content (a one-line lede where it helps) and puts its primary action in the top bar.
- Ctrl K opens the command palette from anywhere in the main window.
- Every state carries a drawn glyph and a word; there are no status dots.
- Marks and controls are soft rectangles, not circles (see "The Shape Rule").
- A delete of one local thing is undone, not confirmed (see "Undo").
- Clean read by default: words cleanup wrote are lit in the main colour and a fine rose notch marks removals; the full redline is one switch away.

## Colors

### Surfaces (the obsidian ladder)
- `bg-rail` #050506 the sidebar; `bg-well` #060607 recessed wells (the dock's scope, segmented tracks, History's inspector, the keyboard deck); `bg-canvas` #060607 the workspace and the top bar (ink), under `--ground-light` (one static radial light, white 3.5%, from the top right); `bg-folio` #111114, and `--pane` (a 200px gradient from #17171b to #0f0f12) on folios, settings groups and panes; `bg-surface` #131316 cards and the empty-state tile; `bg-raised` #19191d the segmented thumb and hovered controls; `bg-pressed` #222227 a pressed row or menu item; `bg-menu` #16161a menus and toasts; `bg-dialog` #121215 dialogs; `bg-overlay` #0c0c0e dialog footers.
- Rail rows: `--rail-row-hover` (white 5.5%), `--rail-row-selected` (9%), `--rail-row-active` (12%).

### Text and borders
- **Text**: `text` #f4f4f6, `text-2` #a6a6ae (ledes, rest rows), `text-3` #888891 (help, labels, the breadcrumb's area), `text-4` #5a5a63 (placeholders, separators, disabled).
- **Borders**: `border-subtle` 5.5% (dividers inside a folio, the top bar's foot), `border` 8% (folios, tracks), `border-control` 11.5% (buttons, inputs), `border-strong` 19% (hover, focused composer). `--bevel-top` is a 1px inset top light on controls; it disappears on press.
- **One light, overhead** (all static paint): a container catches it on its top edge only, as a brighter hairline (`--border-lit`, 11.5%, on folios, the composer, binding cards and the proof sheet), never as a lip or a shadow. A control's face falls off from lip to foot (`--sheen`, a 4% gradient laid over the fill, so hover still eases the fill beneath it). The pearl primary is a cap (`--sheen-pearl` with `--lip-pearl`: a white top edge and a shaded foot), like the keyboard map's lit keys. A field you type in sits below the surface (`--recess`: shade under its top edge, light caught along its foot).

### Pearl: every control
- Primary buttons are pearl (`primary-bg` #f0f0f3, hover #fff) with near-black text.
- The on switch (pearl track, black thumb), slider fill, focus rings (`--focus-ring`, 2px), links, text selection, the sidebar's 2×14px selected sliver, and the focused shortcut's keys are white or pearl.
- `--accent` is white and `--accent-wash` its 7% tint; inputs focus to a white 34% border with a 3px 7% ring.

### Live: the main colour
- **Violet by default** (`--live`, `--live-2`, `--live-pale`, `--live-deep`, `--live-rgb`, and `--live-wash` / `--live-border` derived from it): the overlay's listening ring and the outer rows of its dotted voice, the processing gleam, the dock's Listening reeds and scope rim, Home's composer while live, lit cleanup words and their redline marks (the named exception below), the circle-to-point ink, the mark's slats, the selected voice, the calendar provider you chose (Connectors › Calendar), Notes' ticked boxes, History's "rewritten" tally (`--live-2`), a shortcut's well, card and keyboard rim while a new chord is being recorded, and the brief pulse on today's node in Home's activity when new words land. Settings' main-colour preview is a small copy of the listening pill in it; a new swatch recolours its ring, lead disc and dots together over 180ms (the coloured dots are fills seen through a dot mask, so they can ease).
- **Chosen in Settings › Appearance** from eight swatches (Violet, Indigo, Blue, Sky, Amber, Orange, Pink, Orchid) or a custom hue track. The track runs from sky (240°) through blue, violet, pink and orange to yellow (90°) and leaves out the green, teal and cyan arc; the Custom swatch's wheel shows the same colours with a seam where the two ends meet. A hue saved earlier from inside that arc still loads and colours the app (the thumb rests at the nearer end). Only the hue changes: `src/lib/accent.ts` rebuilds every `--live*` and `--mark-*` token in OKLCH at the violet's own lightness and chroma, so any hue sits on the dark theme the same way. The main window, the overlay and the ink layer all follow it live.

### Identification colour
- **Brand logos** (connectors, Google Calendar, Outlook) keep their own colours; near-black marks (Notion, GitHub) draw in white.
- **The five shortcuts carry no hue.** (The `--hue-*` ramps are retired: azure, ice, tangerine, orchid and ivory broke the colour law.) A shortcut is told apart by its glyph and its name; its lit well is pearl, its binding card's rim is pearl in focus, and on the keyboard map each shortcut's corner mark has its own shape. Recording a new chord is live, so that alone takes the main colour: the well, the card's rim and the keyboard's rim. **There is no green and no teal anywhere.**

### Status
- **Success** is white with a drawn check (`--ok` is white): connected, saved, the streak, pasted. **Rose** `danger`: failure, removal, conflict, destructive. **Amber** `warn`: a warning before failure (low credit, missing key).
- A destructive button rests neutral and turns rose on hover or focus; only its confirm button is solid rose (`--danger-solid`).
- History's tallies: removed rose, rewritten `--live-2`, added and line breaks white. The timing rail carries no colour (time spent isn't live): heard white 30%, cleaned up white 60%, pasted white.

### Named rules
**The One Colour Rule.** If it isn't live (or your choice), it isn't the main colour; other colour only identifies a brand. Rose never invites a click except the destructive confirm; amber only warns.
**The Rewritten Words Exception.** Words that cleanup rewrote or added are marked in the main colour wherever a transcript shows its changes (Manuscript's lit words and redline, History's ledger chips and "rewritten" tally, the style preview). They are neither live nor chosen: the colour there means "Vellum wrote this", against rose for "Vellum removed this". It is the one standing exception to the One Colour Rule, kept by the owner's decision; do not extend it to anything else.
**The Pearl Rule.** Controls are pearl or neutral. A switch, slider, focus ring or selection indicator never takes the main colour. A chosen filter chip is pearl; a search match is a pearl wash.
**The Glyph Rule.** Every state carries a drawn glyph and a word, since colour no longer separates them.
**The Shape Rule.** Marks and controls are soft rectangles, not circles. One small radius, scaled to the mark: `--r-soft` 5px for marks 20px and up (switch tracks, colour swatches, radio marks, badges), `--r-soft-md` 3px for 12 to 19px (switch and slider thumbs), `--r-soft-sm` 2px under 12px (slider tracks, scrollbar thumbs). A focus ring follows the shape it rings. Round is kept only where it carries meaning, and these are the named exceptions: the overlay pill's capsule and the parts nested in it (its lead disc, the ready and Answers capsules, the hands-free buttons); the two copies of the pill (Settings' main-colour preview, the tour's rest pill); dots that are data (the halftone, Home's day dots and nodes, the hour grid, History's timing rail and its legend); the overlay's ring spinner; the press bloom (`.ink`); and the circle-to-point ink with its badge, drawn by hand on screen.

## Typography

- **Scale** (`--t-*`): 2xs 11 (rail group heads, timestamps), xs 12 (help, captions, badges), sm 13 (the dense interface: rows, buttons, inputs, the top bar), md 14 (dialog bodies, binding-card names), book 15.5 (Literata transcripts), lg 17 (section heads, `.h-section`), xl 19, page 22 (`.h-page`), fig 26 (telemetry figures), greet 28 (Home's greeting), hero 38 (the tour). A Settings section opens with a 20px 650 title; an open note's title is 24px 650 −0.028em over Literata 16/1.72.
- **Page heading** 650 22px −0.028em; **lede** 450 13px `text-2`, at most 62ch.
- **Labels** are plain sentence case: rail group heads 11px 500 `text-3`; group titles above a folio 12px 550 `text-2`. The kicker is retired, the tour's included (its step number lives in the bar's readout).
- **Manuscript** (Literata 400, 15.5px, 1.68): transcripts; 14.5px/1.55 in History rows, Home's Recent and the overlay's answer.
- **The Tabular Figures Rule.** Every number that can change uses tabular lining figures.
- `text-box: trim-both cap alphabetic` trims breadcrumb and badge text where WebView2 supports it.

## Layout

### Shell
- **Sidebar** (220px, `bg-rail`, 1px `border-subtle` right edge). A 44px brand header (20px mark, wordmark) on the top bar's baseline. Rows in four groups: Home, History and Notes with no head (what you use every day); **Dictation** (Styles, Dictionary); **Assistant** (Assistant, Connectors); and Shortcuts and Settings at the foot, above the dock, with no head. Routes are unchanged; Calendar is a view of Connectors (the old `calendar` route opens it). Nav rows 30px, radius 7, a bare 15px icon and a 13px label: rest `text-2`, hover `rail-row-hover`, current `rail-row-selected` at weight 550. A 2×14px pearl sliver marks the current row and slides 200ms with a slight snap (measured, so it stays exact at any scaling; the first placement is instant). The row's `rail-row-selected` fill is a plate that travels with the sliver, so the selection moves as one object. When credit is low or out, Settings carries a bare wallet glyph in amber or rose. An amber "Add your key" row appears when there is no key. When a new version is out, an **Update row** of the same shape sits at the top of the foot in the pearl-neutral of a control (white 4% fill, `border-control` rim, top bevel; an update isn't live or a warning, so neither the main colour nor amber): the update glyph, "Update available" over the version, and an arrow; it opens Settings › About. While the update downloads it reads "Updating Vellum · Downloading N%" (then "Installing…") with the white loader in place of the arrow and a 2px pearl hairline filling along its foot. It leaves once Vellum runs the new version. The status dock sits at the foot behind a hairline.
- **Top bar** (44px, `bg-canvas`, `border-subtle` foot, drags the window): the page's one title (an `<h1>`, 14px 600), then a quiet second word after a `/` when the page has a part of its own (Settings' section, the Assistant's view, Connectors' Calendar), an optional count badge and an optional quiet note ("Stored only on this PC"); a drag spacer; the **command field** (a 204×28 button that looks like the field you are about to type in: a search glyph, "Search" and Ctrl K keycaps; a 28px glyph button under 1100px of window width); the page's controls; a 1×16px divider; then the 46px Windows caption buttons. While a page is scrolled, an 18px shade sits under the bar so content passes beneath it; it fades in over the first 24px of scroll on a scroll timeline (compositor only, no listener, nothing at rest).
- **Workspace**: ink (`bg-canvas` under `--ground-light`), a centred column 820px wide (Dictionary, Assistant) or 960px (Styles, Shortcuts, Connectors), padded 24/32/48 (20/20/40 under 960px). A page in a column opens with `.lede.page-lede`, one line, and no heading of its own. Home, History, Notes and Settings are full workspaces (`.page-inner.full`): edge to edge under the top bar, managing their own gutters and scrolling. Pages enter with a 140ms fade and a 3px rise.
- **Scrollbars**: 6px, invisible at rest, 14% white when the pane is hovered, 28% on the thumb.

### Top-bar actions (`PageActions`)
A page puts its primary control in the top bar by rendering `<PageActions>` anywhere in its markup:

```svelte
<PageActions count={items.length} countLabel="7 dictations">
  <button class="btn sm" onclick={add}>New note</button>
</PageActions>
```

`PageActions` renders nothing in place. It claims `topbar` (`src/lib/topbar.svelte.ts`) with its children snippet, the count and its spoken label, under a private owner symbol; it re-claims when those change and releases on unmount only if it still owns the claim, so a route change can't clear the next page's controls. `TitleBar` renders the claimed snippet inside a `{#key owner}` block that fades in over 140ms. The snippet keeps the page's scope, so its state, `bind:` and scoped styles work in the top bar. The count badge shows the digits and reads `countLabel` to screen readers. A `crumb` names the part of the page in view, after the title (`Settings / Models`, `Assistant / Voice`, `Connectors / Calendar`). A `note` adds one quiet line after the count.

Current claims: Dictionary's Words/Snippets segmented control, with a filter in front of it once there are more than eight words (200px, 160px under 1040px); Styles' New app style; Assistant's view switcher (Overview, Voice, Memory, Reminders; the view is the crumb) and Ask keycaps (the keycaps drop under 1200px, so they never crowd the default 1120px window); Notes' count and New note (pearl while there are no notes); Connectors' Services / Calendar switch, and in Services the filter (220px; 196px under 1200px, 150px under 1100px) and Custom server (a glyph under 1200px); Shortcuts' Reset all; History's count, the note "Stored only on this PC" and Clear history (a glyph under 1100px; its search and filter chips sit in the page); Settings' section as the crumb ("Search" while finding a setting). Home claims nothing.

The claimed controls sit in an area that clips at the divider (`overflow: clip`, with 4px left for a focus ring), so a page's controls can never paint over the caption buttons; each page drops its extras before it gets there. A new crumb fades in over 140ms, and a count that changes steps to its new figure (2px up as it fades, 160ms).

### Surfaces
- **Folios** (`.folio`, `.rows`, `.panel`): the `--pane` gradient, 1px `border` with a `--border-lit` top edge, radius 12, no shadow, no blur. An optional `.folio-head` is 40px with a 12.5px 600 title over a `border-subtle` rule.
- **Rows** (`.row`): label and help on the left, control on the right, at least 50px, padding 11px 16px, divided by `border-subtle`.
- **Wells**: `bg-well` for anything recessed (scopes, segmented tracks, the inspector, the keyboard deck).

## Components

### Buttons and inputs
- `.btn` is 32px (`.sm` 28, `.xs` 24), radius 8, white 4% under the `--sheen` over a `border-control` hairline with the top bevel and a control shadow; hover 7.5% and `border-strong`; press drops the sheen and the shadow and sinks 0.5px. Variants: `primary` pearl cap, `quiet` (borderless, flat, `text-2`), `danger` (neutral until hover), `danger solid` (the confirm only, with the same lit top and shaded foot).
- Inputs are 32px (`.input.sm` 28), white 3.2% over `border-control`, recessed (`--recess`); focus clears the recess and draws a pearl border and 3px ring. A closed select stays a raised button (bevel and control shadow). `.search-field` puts a glyph inside a small input.

### Switch, segmented control, slider
- **Switch** 34×19, a soft rectangle (`--r-soft` track, `--r-soft-md` thumb): off is white 12% with a 13px `text-2` thumb; on is a pearl track with a black thumb moved 15px. The thumb stretches to 1.14 wide while pressed. The overlay's menu draws the same switch.
- **Segmented**: a `bg-well` track (2px padding, radius 8) with a sliding `bg-raised` thumb (24px, ring and bevel); 12.5px labels, `text-3` at rest and `text` 550 when chosen. Cumulative mode keeps the multi-span capsule with 11px pearl ticks.
- **Slider**: a 4px track (`--r-soft-sm`), pearl fill over white 10%; a 14px pearl thumb (`--r-soft-md`) with a 2px `bg-folio` collar.
- **Colour swatches** (AccentPicker) are 22px soft rectangles (`--r-soft`); the chosen one carries a pearl ring of the same shape.
- **Filter chips** (History): 26px, radius 6, a `border-control` rim; the one in use is pearl with ink text, because it is your choice of what to show and not something live.

### Menus, dialogs, toasts, tooltips
- **Menu**: `bg-menu`, 1px rim, bevel and `--shadow-menu`; items 28px, radius 6, 12.5px; hover `bg-pressed`. Opens in 130ms.
- **Modal** and **Confirm**: `bg-dialog`, white 10% border, radius 14, bevel and `--shadow-dialog`; header 16px 600, footer band on `bg-overlay` behind a hairline (Confirm: Keep as a quiet button, the destructive action solid rose). Opens 180ms from 0.985 scale, closes 120ms. Backdrop is a flat dim, never blur.
- **Toast**: radius 10 on `bg-menu`, a bare 14px glyph (white check, rose alert, `text-2` info), 12.5px copy and a 1px life hairline. A toast can carry one action, set off by a hairline ("Undo"); Ctrl+Z runs the newest one while it shows (not inside a text field or an open dialog). A page with controls in the window's lower right corner lifts the toasts with `--toast-bottom`. When a toast arrives or leaves, the others glide to their new places (a 220ms FLIP).
- **Undo, not "Are you sure?"** (`src/lib/undo.ts`). Deleting one thing that lives on this PC and comes back whole takes it off the screen at once and offers Undo for 6 seconds: a dictation (History), a note, a style, a dictionary word, a snippet, a remembered fact, a one-off reminder (one due before its Undo would run out goes at once, since it would still ring). A fact or a reminder waits in this window only: it is deleted when its Undo runs out, the page is left or the window is closed from its own × button. A dictation or a note is deleted for real only when the Undo runs out, or when the page, the window or the app goes away first: Rust is told of each waiting delete (`src-tauri/src/pending.rs`) and carries it out on every way out (the × button, Alt+F4, the taskbar, Quit, the restart into an update, Windows shutting down). Only a crash or a killed process leaves the entry undeleted. Rust's list decides and the screen follows it: the row leaves the screen once Rust has the delete, Undo puts it back once Rust has let it go, and when Rust carries a delete out while the window stays open (an update whose installer did not start) the toast comes down with nothing put back. A settings item is removed at once and put back by Undo. What is on screen is what can still be undone: a toast pushed out by newer ones carries its delete out at that moment, Clear history takes the waiting toasts down with it, and a note asked for again while its delete waits is restored, not opened over a running timer. The counts drop with the row and return with Undo. A Confirm still asks before anything that wipes everything or reaches outside this PC: Clear history, Forget everything, Remove API key, calendar sign-out, deleting a calendar event (guests are told), deleting a reminder series, removing a connector.
- **Command palette** (`CommandPalette.svelte`, Ctrl K or the top bar's command field; main window only): a native dialog, 620px, radius 16, a plain dark sheet with no halftone. A 52px input over a list of 36px rows grouped as Go to and Actions when empty, then Pages, Settings (sections, single settings by their row label, shortcuts), Dictations and answers, and Notes as you type. One row is always current (the rail's selected fill); arrows, PgUp/PgDn and Enter drive it and Ctrl+C copies a dictation's text. A match is marked with a pearl wash. While the list can scroll, its edge fades (18px at the top once scrolled, 32px at the foot until the end), driven by the list's own scroll timeline, so a row cut by the edge reads as more to come. Its foot says "Searches only this PC". It opens in 160ms from 6px above and leaves in 110ms. Its contents are in the page only while it is open, so a closed palette costs every page one empty dialog.
- **Tooltips**: `src/lib/tip.ts` turns every `title` into Vellum's bubble (#19191e, white 11% border, padding 5px 9px). Add `data-tip-desc` for a line of explanation and `data-tip-keys="Ctrl+Win"` for keycaps beside the title. Above the control, flipped below near the top edge, to the right inside the rail; 420ms on a cold hover, at once between tooltipped controls or by keyboard; hidden on press, scroll or Esc.

### Empty states
- A page that has never had anything in it (History, Notes) sets its empty state over a low, quiet halftone horizon (`DotField`, 50 to 55% and faded in from above), drawn only while the page is empty. An empty list inside a working page (Dictionary, a search with no results) carries none.
- `.empty-studio` is an open canvas: a 36px `bg-surface` tile holding the page's glyph, flanked by two shadowless cards fanned ±10° behind it at 0.84 scale (drawn in CSS from the tile's `::before`/`::after`; they start squared behind the tile and fan out once, 460ms, as the state arrives), a 16px title, a `text-3` explanation and quiet starters.

### Keycaps
- Sculpted keys with a dark lip: default 24px, `.sm` 20px (running text, the dock, the top bar), `.lg` 36px (the tour). Surface #25252a → #1a1a1e with a white 13% rim and 1px top light. Modifiers are a shade cooler; single characters use Geist Mono; Win is the four-pane glyph. A `data-tone` lifts a shortcut's keys one step; `.key.down` presses them in.

### Keyboard map (VisualKeyboard)
- A 75% Windows layout on a 64-column grid: a matte #0e0e10 chassis (radius 16, a `border` hairline, no drop shadow) holding a `bg-well` deck. Unused keys are graphite (#19191c → #141417, white 6% rim, #76767f labels). The focused shortcut's keys are matte pearl caps with ink labels inside a tight 1px pearl rim, with no glow; other shortcuts' keys carry a white 22% outline, and a key two shortcuts share carries one pearl corner mark for the other shortcut (its tooltip names them), told apart by shape: dictate a 4px square, hands-free an open 5px square, edit a diamond, ask a 2×6px upright bar, paste last a 6×2px flat bar. The marks keep their shapes in system colours under `forced-colors`; keys a shortcut can't use are dimmed. While recording (live), the chassis rim takes the main colour and each key presses in pearl, ringed in the main colour, as it goes down; a rejected chord shakes rose; a saved chord pops with a white ring. Keys off the board (F13–F24, number pad) appear in an "Also:" tag (radius 8).

### Icons and lit wells
- **The house family** (`src/lib/icons.ts`): a 20px grid, 1.6 strokes with butt caps and mitred corners, and solid slats (the mark's bars, the voice settling into lines of text). Its pixel-grid rules are written at the top of the file. In the rail, the top bar and row meta, icons are bare glyphs, never boxed.
- **The five shortcut glyphs** (`ActionGlyph.svelte`) extend it in three layers: a faint **body**, the **line** (lit from above, pale top colour down to the hue) and the **lit** layer (the slats). Dictate: the microphone on its stand, its capsule the mark's dissolve. Hands-free: the capsule with nothing holding it, two rings of sound. Edit or write: two lines held in a selection with the caret at its end. Ask: a speech bubble whose tail is the mark's V, the answer as three lit slats. Paste last: two lit lines dropping on the V into a gap. Outside a well every layer falls back to `currentColor`.
- **The lit well** (`.lit-well`) is the one material for icon tiles: a dark solid tile lit by its glyph like a backlit keyswitch, with a crisp top edge, a hairline rim, a 1.5px glyph halo and no haze. **ActionWell** is a shortcut's well: a pearl ramp, never a hue. Its states: **on** pools more light; **live** (recording a chord) takes the main colour, breathes and rings only while recording; **saved** pops once. Wells are decorative (`aria-hidden`); the name always sits beside them. Page emblems are retired; neutral wells remain on the tour and in a few settings.

### Binding card
- A folio (`bg-folio`, `border`, radius 12, padding 14/16): the action's 36px lit well, the name (14px 600), one line of purpose (12.5px `text-3`), then a foot bar over a `border-subtle` hairline that runs edge to edge, with the chord as toned keycaps on the left and Change (records) and Reset (when not default) on the right. In focus its rim is pearl at 38% with a faint pearl wash and top edge; recording, the rim takes the main colour at 75% with a 3px ring, the well breathes and rings, and the card shows ghost keys, then the live chord (the prompt may wrap so Cancel keeps its place); a conflict turns the card rose with the reason; a save pops the well and shows a "Saved" chip. The cards are the keyboard's legend: hovering or focusing one shows its keys, clicking a bound key picks its card.

### Status dock
- One compact block at the rail's foot, no box. A 22px `bg-well` scope of 28 two-pixel reeds above a status line (glyph, word, and the shortcut as small keycaps or a Resume hint); clicking it pauses or resumes. Listening lights the reeds in the main colour with a `--live-border` rim; Writing passes a light along the scope; Done settles white; Paused is flat. Below, the credit row (`$9.64 left · of $10.00`) with a 2px gauge at its foot: `text-2`, amber when low, rose when out; it opens Settings › Account.

### Home
- A full workspace that fills the window under the top bar and scrolls on a short one (gutters 32px, 24px under 960px). The date, a 28px greeting (an `<h2>`; the page's title is in the top bar) and the lede with your dictation keys.
- **The working row** (232px; 196px on a window under 700px tall): the composer beside Recent, 1.52 : 1. **The composer** is one radius-16 pane holding "Test dictation", the Literata scratch pad (28px baseline rules, white 3.2% at rest so "click the lines" has lines, brightening to `border` while focused) and an instrument strip (status glyph and line, a ribbon of 48 two-pixel reeds on a 4px pitch, the keys). The composer's border carries its state: `border-strong` focused, the main colour with a 3px ring while live or writing, white when done, rose on error. **It keeps its proof:** after a dictation lands in the box, the strip keeps "Inserted in 0.6 s", what cleanup removed and rewrote, and "See changes", which opens that dictation in History; it clears when the box is emptied or the next dictation starts. **Recent** is a folio whose feed is size-contained: as many dictations as fit (two lines of Literata each, six fetched), the last fading out. Each row is one button that opens its entry in History (History's row hover, an inset focus ring); an answer or an edit carries History's glyph and word ahead of its app, whose name gives way first.
- **Telemetry**: one folio of four cells divided by hairlines (two by two in a narrow container): words this week with the streak as a check and "N days in a row", words per minute, minutes saved, and insert time, or credit left when credit is low or out. Each figure has its last 14 days in its lower right corner as **dot columns** (`Spark.svelte`: 5px columns on a 5px grid, up to six dots tall, today brightest, a day with nothing a single faint dot; the last six days under 800px). get_stats carries `fortnight` for them.
- With no dictations Recent is the open-canvas empty state (the History glyph tile, "Nothing yet").
- **Activity** (`Activity.svelte`) is the land the page stands on: it has no card, runs to the window's edges and takes whatever height is left (at least 214px). It is monochrome: it isn't live, so it never takes the main colour at rest.
  - **The head**: today's words as a tabular figure beside "words today" and one line against your usual day (the mean of the days you dictated in the four weeks before today: "34% above your usual 612 words", "On pace with your usual day", "Usual day: 612 words"); at the right the window ("Last 14 days", growing in whole weeks with your history to "Last 12 weeks") and a Days / Hours segmented control, remembered while the app runs.
  - **Days: the horizon** (`Horizon.svelte`). The 7-day average is a ridge of halftone dots on a 5px grid: a column for every 5px of width, each a stack of dots that are large and pale at the crest and fall away to faint points at the ground; a day with no average is a faint flat line. Each day's own words sit over the ridge as one dot, larger with more words; today is a white node on a hairline stem. A top hairline marks the tallest average with its figure ("612 a day") at the right, in the 84px the plot leaves beside today's node, and the axis carries Mondays or month starts and "Today". Pointer or arrow keys (a `slider`: ←/→ a day, PgUp/PgDn a week, Home/End) scrub: a ring takes the day's dot and a probe line names the day, its words and that week's average. Before any dictation the ridge is a ghost silhouette with a hint.
  - **Hours** (`HourGrid.svelte`, "When you dictate"): seven rows (Monday first) by 24 columns of dots, each dot one of four sizes by the words said in that hour of that weekday; the busiest cell is ringed and named under the grid ("Busiest Fridays, 10 AM"). Point or arrow through it (a `slider`: ←/→ an hour, ↑/↓ a weekday, Home/End) to read a cell. Beside it the **ledger**: Best day, Usual day, Days dictated ("6 of the last 14"), Top app (its icon and name with its share of the last 30 days; the tip lists the top three), All time; rows on `border-subtle` hairlines, labels `text-3`, figures 13px 600 tabular. Before any dictation the ledger is one line saying what will appear.
  - **No canvas, and a sheet for each size of dot.** The ridge is six full-width sheets of fixed dots (the field, the crest row, the three rows under it, the bare ground), each one gradient shown through one stepped clip (`lib/halftone.ts`); a spark is three sheets and today's column; the hour grid is five SVG paths (one a dot size). So the halftone costs no pixel buffer, Home holds about twenty gradients, and it repaints only when the data or the window changes. Never draw a column as its own element with its own gradients (the first build did: 180 elements and 900 gradients cost several megabytes of style memory), and never ease a sheet's clip: a transition between two clips this size builds an object for every number on every frame, and Reduced motion's global 1ms transition would start one on every resize, so the sheets set `transition: none`.
  - get_stats carries `daily`, `fortnight` (date, words, time spoken, mean insert time for the last 14 local days), `dayHours` (date, hour, words) and `apps` (top three, last 30 days) for it; nothing polls, the page redraws when Home refreshes after a dictation. A visually hidden summary describes the window, the best day and today.

### History
- A list beside an inspector, edge to edge under the top bar (which holds the count, "Stored only on this PC" and Clear history). No halftone on the working page: it is a list you scan.
- **Tools** (hidden before the first dictation): filter chips All, Dictation, Edits, Answers and Failed with their counts (the store filters by kind and counts what a search finds), a rows toggle and the search (text or app).
- **The list**: sticky day heads ("Today · 4 entries · 212 words"), then rows of one meta line (app glyph and name · time · style) over two lines of Literata. The rows toggle is a density choice kept on this PC: the final text, or the same two lines as a redline with cleanup's changes marked inline (Manuscript's marks). The list is one tab stop: arrows, Home/End and PgUp/PgDn move, Enter copies, Delete removes with Undo. The selected row takes `rail-row-selected` and the rail's 2×14px pearl sliver, inset 4px from the pane's edge, which grows in from its middle as it fades (160ms). At the default window and below, a row's time steps out of its meta line (the inspector's Total has it), and around the default width the list takes 1.26 of the split, so the style name keeps its room. A failed row reads "Not transcribed" in rose with its glyph; there is no side bar.
- **The inspector** (the selected dictation; under the list in a narrow window): app, time, mode and style; a Changes / Final text / Original switch over the transcript in Literata; "87 words said → 61 written · 70% unchanged"; the ledger of changes as wash-only chips; then **timing** as a rail of dots (two rows on a 6px pitch) in three steps of pearl, each stretch as long as its share of the wait: transcribed dim, cleanup brighter, inserted white, with the stages, their times and their models under it, each carrying its rail's dot. The foot holds key hints, Retry on a failed entry, "Save as note" on an answer, and Copy text.
- **First run**: the page's glyph tile, "No dictations yet" and how to make the first one, over the quiet halftone horizon. A search or a filter with no results is a plain line with a way out.

### Styles
- Master and detail. The list (208px, sticky) uses the rail's flat rows two lines tall: Default (every app and its level), a hairline, then "App styles" with a count and each style's name, its app count and level ("Off" when off). An app style's on/off switch sits in the detail header beside Delete this style, not in the narrow list. The chosen style takes `rail-row-selected`; arrow keys move through the list.
- The detail sits flat on the canvas: the style's name and where it applies (Delete this style on an app style), then the editor. The **proof sheet** comes first and pins under the top bar while the controls scroll (in the flow below 640px of window height): `bg-overlay`, `border`, radius 12, the sample in Literata 15.5/1.72 with wash-only marks, a Short / Long sample switch (the long one is an 87-word ramble and scrolls inside the sheet), a Redline / Clean toggle and a borderless tally line that ends with what cleanup did to the length ("87 words said → 61 written · 30% shorter"). Delete this style removes it at once and offers Undo. An app style's name and its apps (mono `.exe` chips, radius 6) follow in their own folio, then one folio of controls. A row that does nothing at the current level dims (help and control to 42%) and says why in a quiet badge ("Needs Standard or Polished", "Not used in Raw").

### Notes
- A split workspace: the list (232–288px, #080809, `border-subtle` right edge) with a 28px search, the rail's flat row states, a Literata snippet, relative time and "Research" as a glyph and a word, and a "Stored only on this PC" foot; the document on the canvas. The note count sits in the top bar beside New note.
- The document: a 44px utility strip (Read / Edit, the save state with a white check, pin, copy and delete), then one centred measure (66ch of Literata 16/1.72) shared by reading and writing, so switching never moves the text. Ticked boxes fill with the main colour. While the editor has focus the strip's foot lights pearl.
- Empty: an open canvas centred in the area, the fanned tile, what Notes is for and how to make one, and three Literata cards of things to say; clicking one starts that note. Before the first note it stands over the quiet halftone horizon.
- Deleting a note takes it off the list at once and offers Undo; an answer saved from History or the Answers sheet arrives as a note titled with its question.

### Shortcuts
- The keyboard spans the card grid's width (960px); its keys run a touch taller here (4.4vh, 27–38px) so they keep a real key's proportions. There is no legend row: the binding cards below are the legend.
- Binding cards in two columns, so a three-key chord and both buttons always share one line. The sixth cell is the double-tap setting built as the cards' twin: a neutral lit well with the hands-free glyph, its name and purpose, and a foot bar with your dictate keys "×2" and the switch.
- No shortcut has a colour of its own: wells, card rims, the keyboard's caps and corner marks are pearl, told apart by glyph, name and shape. The main colour appears only while a chord is being recorded.
- "During dictation" is a compact two-column folio: the trigger (170px) and what it does, 12.5px. Its rows are built from your own shortcuts: for each shortcut that is Dictate plus more keys (Edit, Ask, hands-free), "Add" and those keys, since the held chord grows into that mode and keeps what you have said; and the cancel row names your Dictate chord.

### Settings
- Two panes: a 184px section sub-nav (#080809, sticky, the rail's 30px rows with 14px glyphs; arrow keys move through it; a wallet glyph in amber or rose on Account when credit is low or out) beside one section at a time, in a column up to 740px, centred in its pane. The sub-nav opens with a **Find a setting** field, then what Vellum does (Account, Models, Microphone, Typing), then under an "App" head how the app behaves (Appearance, Startup, Privacy, About). Section ids and every `settings.json` key are unchanged; Calendar moved to Connectors. Under a 600px pane a row with a wide control puts it under its words; switches and two-option segmented controls stay beside them. Links into Settings land on their section and the top bar reads `Settings / <section>`; coming back to Settings opens the section you left. Each section opens with a 20px title and a one-line lede. No halftone anywhere in Settings.
- **Find a setting** lists matching rows as you type, each one line with its section at the end ("Motion · Appearance"); Enter or a click opens the section and lights the row once. The command palette searches the same index.
- **Models › Cleanup model** is a stacked row: the label and the model-id field, then a table of the six measured models as buttons (name, speed, cost per 1,000 dictations, how much it shortens, how much meaning it keeps), the chosen one with the selection fill and a check, and under it the date and size of the measurement. Any other id can still be typed.
- Every select and text field in a row sits on one control rail (`--ctl`, 288px), so their edges line up; model IDs are mono. In a narrow column, a row with a wide control puts it under its words while a switch stays beside them.
- **Account** is one ledger card: a bare white shield, "Connected to OpenRouter", the masked key in mono and where it is kept, with Replace key (a disclosure that opens a `bg-well` drawer with the form) and Remove on the right; below a hairline, the balance at 30px tabular, a 4px pearl runway (amber low, rose out; credit isn't live, so never the main colour), the runway in hours and when it was checked. With no key the card is the key form.
- **About** holds the version row, then an "Updates" group. With an update ready it is one folio: "Vellum X is ready to install", a line on what installing does (closes, installs, reopens; settings, history and notes stay) and a pearl **Update and restart** with the update glyph; while downloading the button shows the loader and "Downloading N%", and a 2px pearl hairline fills under the head. Below a hairline, "What's new" sets the release's own notes (Markdown, the interface face at 13px in `text-2`, scrolling past about twelve lines; links open in the browser). Otherwise it is one row whose label carries the state as glyph and word ("Vellum is up to date" with a white check and when it was checked, "Couldn't check for updates" with the info glyph and the reason, "Checking for updates…") and a quiet **Check now**. A launch after an update shows the toast "Updated to Vellum X".

### Assistant
- Four views switched from the top bar; the page remembers the last one while the app runs. Each view keeps the page heading and lede.
- **Overview**: an Ask composer (Home's radius-16 surface: a spark glyph, a borderless Literata 16px question line and a pearl Ask; the main-colour rim and 3px ring while asking) over a strip of three starter prompts in Literata with a refresh button that steps through all thirteen. Below it, "How the assistant works" as a hairline disclosure holding the assistant map (open on the first visit, collapsed after), then the capabilities folio, where the two built-in abilities read "Always on" with a white check.
- **Voice**: every voice row. Model and voice tiles are radius-10 hairline tiles; the chosen one takes a 7% main-colour wash and rim with a live radio. A voice's sample plays as three live reeds, with a stop glyph on hover.
- **Memory**: a quick-add strip and the remembered facts in Literata; "Learned" marks facts it picked up itself. A row's end is one slot: at rest its metadata (Learned, and a lock glyph on a locked fact) on the row's 16px inset; on hover or focus the lock and delete buttons replace it in place, so nothing shifts and every row ends level. Forget everything sits quietly under the list.
- **Reminders**: a group title with the upcoming count and a pearl Add, the reminders folio (a bare glyph, the label, the schedule with a repeat glyph, "Missed" in rose with its glyph, "Done" with a white check, a switch to pause a series), and the alarm volume on its own folio.

### Connectors
- Two views switched from the top bar, remembered while the app runs: **Services** and **Calendar** (the crumb reads `Connectors / Calendar`; the old `calendar` route and the overlay's calendar link open it). In Services the top bar also holds the filter and Custom server. With nothing connected, the lede carries two example requests instead of an info box.
- **Calendar**: three provider tiles, the chosen one with a main-colour rim and wash and a white drawn check; Upcoming marks Today by weight and white, never colour.
- **Connected**: one folio of rows: a 36px brand tile, the name with a chevron (`text-3` at rest, turning 90° on the rail's snap as the drawer opens), and the state as glyph and word (white check "Connected · N tools", amber "Sign in", rose with the server's reason, a pause glyph when off, a loader while connecting); then Retry, Sign in or the token button, the switch and the menu. The name opens a drawer on `bg-well`: the token form, Ask before changes, the tool chips (writes marked with a pencil, "+N more" to expand) and the server address in mono.
- **Available**: a two-column folio (one column in a narrow container) of 62px rows with a Connect that rests as borderless `text-3` and steps forward (the `border-control` rim, the raised fill, `text`) when the row is hovered or the button focused.
- `BrandTile` takes a `size` (default 40): the logo in full colour on a `bg-menu` tile with a hairline and the top bevel, radius a quarter of the size.

### Dictionary
- The top bar holds Words/Snippets (and the filter past eight words). An inline quick-add strip (the composer surface, radius 12) takes the spelling and how it's often heard; as you type, a seam under it previews the rule (`“heard” → Term`, "Spelling only", or a note when the word already exists). Snippets use the same strip ("When I say" / "Insert").
- Your words are one folio of 46px rows: the term, then a mirrored arrow and the heard spellings as Literata italic chips; remove appears on hover or focus, takes the word or snippet out at once and offers Undo.
- **Built-in terms: search, not a wall.** One hairline section under your words: a single quiet line with the count, a 204px "Check a word" field and a quiet Show all. Checking answers in a `bg-well` seam: "Covered — spelled **Term**" with a white check, the heard forms as Literata italic chips, the group, "Overridden by your dictionary" when your words cover it, and a quiet Turn off / Turn on (a turned-off term reads "Off — would spell", muted). No match offers "Add to your words". Show all opens a `bg-folio` drawer: category tabs with counts, then each group as a borderless index of 26px term buttons (turned-off terms struck through); selecting one checks it.

### Overlay
- **Pill**: 38px, near-black with the resting capsule's machined fill (#16161b down to #09090b) in every state, so the material never changes through the morph; a 13% white ring, a top bevel and a soft cast. Idle is a 44×8 strip of five ticks. Listening rings the pill in the main colour (65%) with a 4px 12% halo, no haze; the lead is a 26px disc with the mode's glyph. Processing settles the voice to its middle row of points and sweeps a 2px gleam along them. Done shows a bare white check; cancelled and error show their glyphs.
- **The voice is halftone.** The wave is a 126×28 sheet of 2px dots on a 4px pitch, 32 columns by seven rows: the middle row pearl, the next pair `--live-2`, the outer two pairs `--live`. It is one element whose dots are fixed gradients, painted once; a reading (every 46.9ms) only rewrites the clip that shows them, a step for each column from the middle row outwards, a whole row of dots at a time (one, two or three rows each side, so a dot is never cut) and with no transition. A quiet room is one still dotted line that writes nothing: the envelope's carrier ripple stays under the first step (0.2). A steady level writes nothing either, and nothing runs between readings. Two cheaper-looking builds were measured and dropped: a column each with fading dots, and a column each with its own clip, both of which repainted more than the reeds they replaced. Under `forced-colors` the dots take the system's text colour. The pill's own box, the rest capsule and its seven still reeds are unchanged.
- **Pill at rest** (Settings › Appearance › Show the pill, on by default; off, "Reveal on approach" chooses On hover or Hidden): a 58×14 obsidian capsule holding seven still 2px reeds at the live wave's pitch, with an inset pearl rim and an outer dark keyline so it reads on light and dark backgrounds. Paused shortcuts swap the reeds for two amber bars and an amber rim. Nothing moves at rest. When the pointer comes within the 216×56 zone at the bottom centre (or top centre), it rises into a 34px ready pill kept dead centre: a 24px neutral disc with the dictate glyph, the dictate keycaps and "to dictate", and a chevron, while a matching 34px obsidian **Answers** companion capsule (the Ask glyph in its 24px disc and "Answers") glides out 6px to its left. Shortcuts paused swaps in an amber pause disc and "Shortcuts paused" on the main pill while Answers stays reachable. The window is click-through except over that zone (including the companion while ready), the open menu or Answers sheet, a click-started pill's buttons, or a card (pill.rs polls the pointer; the overlay never takes focus).
- **Pill menu** (a click or right-click on the resting or ready pill): at the bottom, 496px, radius 14, `bg-menu`, rising 8px and scaling from 0.97 over 160ms (closing 130ms) with the pill staying at 34px beneath it; at the top, housed seamlessly inside the unified 452px `#000000` hardware notch (`max-height: 374px` inner surface, expanding downward over 210ms and closing in 130ms). One 14px inset rail lines up every section, split by hairlines: Recent (the last four dictations and edits in Literata 13, two lines each with the whole text in the tooltip, a right-aligned time column on the first line, click to paste, a quiet copy button that turns to a check); Microphone (opens an inline list with a check on the active device; a saved microphone Windows no longer lists keeps its name and its check, tagged "Disconnected", as Settings' select reads "<name> (disconnected)"), Live preview, Sounds and Pause shortcuts on pearl switches; a footer of Open Vellum, Settings and a quiet "Hide for 1 hour", which leaves an 8-second notice with a pearl Undo and a hairline that runs out.
- **Answers sidebar & widget** (defaults to **Left edge** — configurable in Settings › Appearance to Left edge, Right edge, With pill, or Off, with a **Show edge tab at rest** switch): when edge-docked, a native Win32 layered obsidian sliver (`sliver.rs`, 3 vertical pearl micro-reeds, ~32 KB RAM, 0% idle CPU, suppressed during fullscreen apps, mouse drags, and interior multi-monitor seams) rests at mid-edge and subtly swells on hover before sliding out a 348px × max-380px bezel-fused `#000000` drawer with 18px concave shoulders (opens 240ms, closes 140ms; auto-closes on leave unless pinned, with 32px post-close re-arm hysteresis). When configured With pill, sits as a 34px companion capsule beside the bottom pill or as an inline button inside the top hardware notch. Rows use a single-slot end: question and right-aligned tabular time at rest, crossfading to Copy and Paste buttons on hover/focus above two lines of Literata 13.5/1.48. Clicking any row opens a full-answer reader (back button, app and time metadata, selectable Literata 14.5/1.58 body, pearl Paste, Copy, "Save note" which turns to "Saved", word count and Esc hint).
- **Click-started recording**: after the label, a 1px hairline, then a 26px Cancel (neutral, rose under the pointer) and a 26px pearl Finish. Hold-to-talk keeps the bare pill.
- **Overlay visualizers, companion badge & hardware notch**: Alongside the halftone voice sheet, the overlay offers **Aurora** (a five-layer Velvet Silk Ribbon tinted in the main colour with a warm-pearl crest that interpolates smoothly across 47ms readings and settles flat under one gliding pearl beam while writing) and **Bars** (18 layout-contained pearl-silver reeds sharing the single writing beam). In the bezel header, **VoiceOrb** pairs the living Parchment Wisp companion with a sculpted smoked-obsidian **Celestial Meridian Globe** during built-in web search and deep research — smoothly turning edge-on via a 560ms / 520ms 3D rotational morph with a crisp midpoint ring pulse (continuous one-way meridian rotation and a split front/back 3D orbital spark; transform and opacity only, zero filters or `backdrop-filter`, unmounting the inactive SVG at rest). Top-docked pills, live previews, pill menus, and assistant cards sit inside a unified `#000000` hardware notch (452px expanded so 18px concave shoulders have 16.5px clearance per side inside 520px; shoulders scale strictly via compositor `transform` across Minimal/Compact/Dock/Expanded). Settings › Appearance › **Notch surface** chooses between **Atmospheric** (smoked obsidian `#0c0c0f`→`#07070a` with a whisper-slight bottom-horizon tint in the main colour — 6.5% settled, 10% while live) and strictly neutral matte **Obsidian** (`#09090c`).
- **Answer card**: 456px floating bottom / 452px top hardware notch, smoked obsidian `#09090c`, a fine white ring with deep shadow; the main colour lifts the rim subtly while live. A 38px bezel header, top-lit prompt strip, the answer in Literata 14.5/1.55 (streamed text fades up where it lands; see Motion), machined 26px tool micro-cards, and a footer that shows a crisp ring spinner with live working status + `Esc to stop` while tools run, then smoothly reveals Copy, Insert, Save note, or right-aligned Confirm/Cancel controls. The header's step capsule carries three drawn reeds (graphite at rest; the main colour, rising and falling, only while a step runs), never a dot.
- **App control** (Vellum working in another app): on the card, app control's tool row becomes one strip while it works: a 26px glyph well for what the step does (pointer, text caret, keyboard, chevrons, window, eye), the app's name and the state in words (Opening, Reading, Working), the step's line (each new one fades up 160ms into the last one's place), and "Step N" over one 2px reed for each step a run may take (done in pearl, the current one lit). The header reads "Working in <app>" and its capsule "Step N"; the footer reads "Vellum has the pointer and keys" beside an `Esc` keycap and a pearl Stop. A step held for your yes turns the strip, its glyph well (pause bars) and the capsule amber and still, reads "Waiting for your yes" and "Next: …", and the footer becomes Confirm/Cancel; amber here is the warning before an action that can't be undone. When the run ends the strip goes and the tool row returns with what was done. On screen, the ink layer draws one cue a step on the display the control is on: a double-cased frame (dark keyline, deep casing, pale core, so it reads on white and on black) with a pearl point where the pointer lands and one opening ring for a click (two for a double click, a small slat menu for a right click), side brackets and a still caret for typing, two chevrons for a scroll, and corner brackets on the window for keys and window switches. Beside it, never over it, sits an obsidian pill (28px, radius 9, pearl rim, dark keyline) with the step's number on a main-colour badge and its line, or the keys as keycaps; it goes above the control, else below, right or left, always whole on the display. From step to step the frame and pill move 220ms with a slight overshoot; under reduced motion the old cue fades out and the new one fades in with a still ring in place of the pulse. A held step is an amber frame with pause bars, drawn once; a finished run leaves a white check and "Done" for under a second. Every mark is a soft rectangle. A cue that has arrived is left as drawn (no frames until its fade), and once nothing is up the canvas memory is handed back and the window is hidden, then closed after five minutes unused.

### Diagrams
- **Dictation pipeline** (tour step 4): five stations on a vertical rail that fills in step with the demo; lit stations turn pearl, and only the talking station takes the main colour (with a 3px ring, no glow) while it listens.
- **Assistant map** (Assistant page, inside the "How the assistant works" disclosure, so it draws no frame of its own): you ask → Vellum chooses tools (asks before changes) → six tools fan out → the answer, out loud. Plain labels, a hairline hub, 2px reeds for the voice. Links draw once; hovering a tool lights its link white.

### Welcome tour
- Full window: a 44px bar (`bg-rail`), the body, and a 56px foot (`bg-rail`, `border-subtle` top). The bar holds the brand (20px mark, "Vellum"), seven progress pills in the centre (3px bars in 28px slots, 6px apart; finished white 40%, upcoming 12%; the current one swells into a 38×18 pearl plate (radius 5, the Shape Rule) with its number in ink mono and a faint pearl halo, so it never reads as a finished bar; clickable up to one past the furthest step seen, each titled with its step) beside a readout ("01 / 07" in mono `text-3`, a `text-4` dot, then the step name in `text`; the dot and name dropped under 960px), then a quiet Skip tour or Close tour and the caption buttons. The foot holds a quiet Back on the left and "or press Enter" with the pearl Continue on the right; the step number appears only in the current pill.
- **Steps**: welcome (the 64px mark, a plain "Welcome to Vellum" label, the 38px headline, three folio pillars over the halftone horizon at 72%), dictation shortcuts and assistant shortcuts (a 960px stage: the keyboard and three binding cards share its edges; Circle to point sits in the assistant row built as a BindCard is, a folio with a 36px well and a full-bleed foot bar), the cleanup demo (Home's composer playing the sample: Literata words arriving as spoken, then the marked-up result; the 48-reed instrument bar; beside it the pipeline), the assistant's abilities (a flat list on the left; on the right the overlay's own answer card at its real size over a stand-in desktop with the resting pill and a taskbar; the card speaks for a moment when an ability is chosen, then settles), circle-to-point and edit-in-place (flat `#070709` screens with hairlines; the answer as a small card), and the key and microphone folio beside a composer practice pad.
- The tour's shortcut wells, cards and keyboard are the Shortcuts page's own: pearl, with the main colour only in the demos that are live (the listening composer, the answer card speaking, the circle-to-point ink).
- Enter or → continues, ← goes back; Skip is always one click and the tour can be replayed from Settings › Startup. Later headlines step their second clause back to `text-2`; the welcome headline is the one place for `.lit-line` (white fading to grey).

### Halftone fields (DotField)
- `horizon`: layered ridges of dots that swell where the light falls; `flow`: hatched strokes following a smooth field. Drawn once on a canvas (again only on resize), revealed once, then still.
- **Where halftone goes, page by page.** It is used where it carries data or sets a first impression, and nowhere a page is for scanning or setting. A canvas `DotField`: the launch veil, the tour, and the first-run states of History and Notes (drawn only while the page is empty, so a page in use holds no canvas). Halftone as data, with no canvas: Home's horizon, hour grid and sparks, History's timing rail, and the overlay's voice. None: the History list, Notes in use, Styles, Dictionary, Shortcuts, Settings, Connectors, the Assistant, the command palette, menus and dialogs.

## Motion

One thesis, voice becoming text. Transform, opacity and clip-path only; finite except while something is actually happening (listening, writing, recording a shortcut). Reduced motion (Match Windows, Full, Reduced) shortens everything to a fade; `:root.calm` slows the live reeds to a breathe.

- **A transition names its properties.** `app.css` sets `transition-property: none` on everything at zero specificity, so nothing in the main window transitions unless its own rule says what does. With the CSS default (`all`), Reduced motion's 1ms rule started a transition on every element for every change of style. On Home's first measure a dozen ran at once, some on compositor layers of their own, and the GPU process committed more memory to draw them: in a fresh Chrome on this PC, 189 MB of private bytes against 156 MB without them (the working set differed by about 1 MB). A rule that sets only `transition-duration` or `transition-delay` must sit on an element whose `transition` is declared.
- **Durations**: `--dur-fast` 120ms (hovers, presses, exits), `--dur-std` 160ms (switches, menus, tooltips), `--dur-panel` 220ms (dialogs, drawers). Exits are faster than entrances.
- **Easing**: `--ease-out` for entrances, `--ease-std` for colour and border, `--ease-snap` (a slight overshoot) for switch and segmented thumbs and the rail sliver, `--ease-tactile` for things you flick.
- **Pages**: 140ms fade and 3px rise; top-bar controls fade in over 140ms.
- **Launch:** a silver halftone horizon rises, the mark writes itself, "Vellum" rises letter by letter, then the mark flies to the rail (or to the tour's hero mark on first run) and the veil lifts.
- **Activity**: each time Home is shown, once the numbers arrive, the ridge rises in one left-to-right wave (one clip on the ridge's own group, 900ms), the day dots fade in behind it (520ms from 360ms), today's node pops (380ms at 900ms) and today's figure counts up (900ms); the hour grid's dots fade in once (520ms). When a dictation lands, the ridge's dots switch to the new shape at once (halftone does not slide, and easing the clips costs megabytes of memory), today's figure counts up, and today's node flushes `--live-2` and settles white over 1.6s; that brief pulse is Activity's only use of the main colour. Nothing runs at rest. Calm shows the final state.
- **Undo toast**: its 1px life hairline runs out over the 6 seconds the Undo is offered; one transform, and it stops with the toast.
- **Second rails** (Settings' sections, the Styles list, the Notes list): the chosen row's fill is one plate (`lib/plate.ts`) that slides to the row you choose on the rail's curve (200ms, a slight snap), as the main rail's does; placed at once the first time and after a resize, it follows rows still sliding for 340ms after a change, then stops.
- **Views**: a part of a page switched from the top bar or a list (the Assistant's views, Connectors' Services and Calendar, Dictionary's Words and Snippets, a style's editor) arrives as a page does: 140ms, 3px.
- **Drawers and rows** (`lib/drawer.ts`): a drawer under its row opens over 200ms and closes in 150ms, its content fading with it. A row added to or taken from a short list (a word, a snippet, a connected service, an app style, a note) opens or closes its own height while it fades, so the rows around it move aside; not while a filter is redrawing the list, and never when the page first draws it.
- **Answer card**: streamed text fades up where it lands (opacity from 14%, 320ms) and settles into plain text within 360ms; nothing runs once the answer is in.
- **Keys** press in 50–70ms; conflict shake 280ms; save pop 380ms.

**Memory budget (WebView2):** no `filter` animations, no standing `will-change`, no blurred shadow on the top bar (each new kind of paint the shell draws at launch costs the GPU process a fixed quarter of a megabyte or so; the segmented thumb shares the key caps' shadow for the same reason), entrances fill `backwards` only, animate one wrapper rather than large SVG sets, halftones are static (a canvas drawn once, or elements painted by fixed gradients; a canvas is never left on a page in use). Between dictations the overlay's WebView2 drops to its low-memory mode.

## Windows 11

- Caption buttons 46px wide at the right of the 44px top bar (the tour's bar too); close turns `#c42b1c`. Everything that isn't a control drags the window (`data-tauri-drag-region` on the bar, crumbs and spacer).
- Opens at 1120×740 and works down to its 920×620 minimum at 100–150% scaling: grids collapse to one column under 960px, Home's working row shortens under 700px of height and the page scrolls, History's inspector moves under the list, the keyboard's key height follows the window height.
- `forced-colors: active`: system colours draw every edge, selection and focus, including switches, the pill and the answer card.

## Compatibility tokens

All retired. Every page reads the new ladder, so `tokens.css` no longer carries the old aliases (`--ink-0..4`, `--shell`, `--rule`, `--rule-2`, `--rule-strong`, `--tint-1..3`, `--r-card`, `--dur-1/2/3`, `--edge-light`, `--shadow-card`, `--shadow-pop`, `--menu-bg`, `--menu-rim`), nor the `.kicker` and `.emblem` classes; don't bring them back. The `--area-*`, `--act-*`, `--cobalt*`, `--periwinkle` and `--violet*` tokens are gone too.

## Do's and Don'ts

### Do
- Give every state a drawn glyph and a word; colour is never the only signal.
- Put a page's primary control in the top bar through `PageActions`.
- Show a shortcut as pearl keycaps, the same everywhere.
- Use `title` (+ `data-tip-desc`, `data-tip-keys`) for tooltips.
- Keep numbers tabular.
- Draw marks and controls as soft rectangles (`--r-soft`, `--r-soft-md`, `--r-soft-sm`), and make the focus ring follow the shape.
- Offer Undo after deleting one thing that lives on this PC; keep a Confirm for anything that wipes everything or reaches outside it.
- Give a page one title, in the top bar.

### Don't
- Add a hue. The main colour is for live states and your choices only; rose and amber for failure and warnings only.
- Use green or teal anywhere: not as a token, a shortcut's hue, a swatch or a success colour (success is white with a drawn check). Third-party brand logos keep their own colours.
- Colour a control: switches, sliders, focus rings and the selection sliver stay pearl.
- Use status dots.
- Draw a circle where the Shape Rule has no named exception for it.
- Put halftone on a page for scanning or setting (a list, an editor, Settings, the command palette), or leave a canvas on a page in use.
- Give a shortcut a colour of its own.
- Box an icon in the rail, top bar or a row's meta, or put an emblem or header band on a page.
- Put a bar down one side of a rounded card (the rail's 2×14px sliver is the one exception).
- Poll; refresh on events.
- Loop an animation while nothing is happening.
- Use glass or blur, or a radial glare wash; gradient text only on the tour's welcome headline (`.lit-line`).
