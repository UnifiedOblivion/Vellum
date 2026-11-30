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

**North star: "Obsidian Press."** Vellum is a true dark-mode Windows 11 tool built like a precision instrument: a pure neutral obsidian ladder with no blue cast, one 44px top bar that tells you where you are and holds the page's own controls, a flat sidebar, pearl-white controls, sculpted keycaps and Literata for anything you said. It takes its clarity from T3 Code (the breadcrumb top bar, flat rows, 1px hairlines, bevels that vanish on press, hover-reveal scrollbars) and keeps Vellum's own identity: the Dissolve V mark, the slat icon family, ActionGlyph and its lit wells, the five shortcut hues, and the main colour.

There is one main colour (violet unless you choose another) and it means only that something is live, or that you chose it: Vellum listening, writing or processing, the words cleanup wrote, the mark's slats, the selected voice. Every other control is pearl white. Beyond the main colour, colour is identification only: brand logos in their own colours, and each shortcut's icon in its own hue. Rose and amber appear only for failure and warnings.

It is an Operate surface: scanability, consistency and the real usage scene come first. Craft lives in exact values: hairlines at 5.5–19% white, 1px top bevels, tabular figures, and motion that settles in 120–220ms.

**Key characteristics**
- A 220px rail and a 44px top bar share one baseline; the workspace below is flat `bg-canvas` with no glare wash, no emblems and no header bands.
- Pages open with a compact intro (22px heading and a one-line lede) and put their primary action in the top bar.
- Every state carries a drawn glyph and a word; there are no status dots.
- Clean read by default: words cleanup wrote are lit in the main colour and a fine rose notch marks removals; the full redline is one switch away.

## Colors

### Surfaces (the obsidian ladder)
- `bg-rail` #050506 the sidebar; `bg-well` #060607 recessed wells (the dock's scope, segmented tracks, History's inspector, the keyboard deck); `bg-canvas` #0a0a0b the workspace and the top bar; `bg-folio` #0f0f11 folios and settings groups; `bg-surface` #131316 cards and the empty-state tile; `bg-raised` #19191d the segmented thumb and hovered controls; `bg-pressed` #222227 a pressed row or menu item; `bg-menu` #16161a menus and toasts; `bg-dialog` #121215 dialogs; `bg-overlay` #0c0c0e dialog footers.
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
- **Violet by default** (`--live`, `--live-2`, `--live-pale`, `--live-deep`, `--live-rgb`, and `--live-wash` / `--live-border` derived from it): the overlay's listening ring and reeds, the processing gleam, the dock's Listening reeds and scope rim, Home's composer while live, lit cleanup words and their redline marks, the circle-to-point ink, the mark's slats, the selected voice, the calendar provider you chose (Settings), Notes' ticked boxes, History's "rewritten" tally (`--live-2`), the timing bar's cleanup segment, and the brief pulse on today's reed in Home's Activity when new words land. Settings' main-colour preview is a small copy of the listening pill in it.
- **Chosen in Settings › General** from eight swatches (Violet, Indigo, Blue, Sky, Amber, Orange, Pink, Orchid) or a custom hue track. The track runs from sky (240°) through blue, violet, pink and orange to yellow (90°) and leaves out the green, teal and cyan arc; the Custom swatch's wheel shows the same colours with a seam where the two ends meet. A hue saved earlier from inside that arc still loads and colours the app (the thumb rests at the nearer end). Only the hue changes: `src/lib/accent.ts` rebuilds every `--live*` and `--mark-*` token in OKLCH at the violet's own lightness and chroma, so any hue sits on the dark theme the same way. The main window, the overlay and the ink layer all follow it live.

### Identification colour
- **Brand logos** (connectors, Google Calendar, Outlook) keep their own colours; near-black marks (Notion, GitHub) draw in white.
- **Each shortcut** has a fixed ramp, built in OKLCH in three stops: `--hue-*-hi-rgb` (the glyph and the light), `--hue-*-rgb` and `--hue-*-lo-rgb` (the well's deep foot). **There is no green and no teal.** Three shortcuts carry a hue, matched so none outshines another: dictate azure (254°), edit tangerine (54°), ask orchid (318°). The other two are told apart by value rather than hue: hands-free is **ice** (dictate's azure lifted to L 0.86 at half its chroma: dictation with nothing held) and paste last is **ivory** (a warm white at 80°, L 0.90, C 0.045, a quarter of amber's chroma so it never reads as a warning). A ramp appears in that shortcut's lit well (binding cards, the tour's pillars), as a whisper on its binding card's rim and top edge while the card is in focus or recording, and on the keyboard map as a 1px rim round the focused shortcut's keys and the corner mark on a key another shortcut shares. The keycaps themselves stay pearl or graphite.

### Status
- **Success** is white with a drawn check (`--ok` is white): connected, saved, the streak, pasted. **Rose** `danger`: failure, removal, conflict, destructive. **Amber** `warn`: a warning before failure (low credit, missing key).
- A destructive button rests neutral and turns rose on hover or focus; only its confirm button is solid rose (`--danger-solid`).
- History's tallies: removed rose, rewritten `--live-2`, added and line breaks white. The timing bar: heard white 28%, cleaned up `--live`, pasted white.

### Named rules
**The One Colour Rule.** If it isn't live (or your choice), it isn't the main colour; other colour only identifies a brand or a shortcut. Rose never invites a click except the destructive confirm; amber only warns.
**The Pearl Rule.** Controls are pearl or neutral. A switch, slider, focus ring or selection indicator never takes the main colour.
**The Glyph Rule.** Every state carries a drawn glyph and a word, since colour no longer separates them.

## Typography

- **Scale** (`--t-*`): 2xs 11 (rail group heads, timestamps), xs 12 (help, captions, badges), sm 13 (the dense interface: rows, buttons, inputs, the top bar), md 14 (dialog bodies, binding-card names), book 15.5 (Literata transcripts), lg 17 (section heads, `.h-section`), xl 19, page 22 (`.h-page`), fig 26 (telemetry figures), greet 28 (Home's greeting), hero 38 (the tour). A Settings section opens with a 20px 650 title; an open note's title is 24px 650 −0.028em over Literata 16/1.72.
- **Page heading** 650 22px −0.028em; **lede** 450 13px `text-2`, at most 62ch.
- **Labels** are plain sentence case: rail group heads 11px 500 `text-3`; group titles above a folio 12px 550 `text-2`. The kicker is retired, the tour's included (its step number lives in the bar's readout).
- **Manuscript** (Literata 400, 15.5px, 1.68): transcripts; 14.5px/1.55 in History rows, Home's Recent and the overlay's answer.
- **The Tabular Figures Rule.** Every number that can change uses tabular lining figures.
- `text-box: trim-both cap alphabetic` trims breadcrumb and badge text where WebView2 supports it.

## Layout

### Shell
- **Sidebar** (220px, `bg-rail`, 1px `border-subtle` right edge). A 44px brand header (20px mark, wordmark) on the top bar's baseline. Group heads Dictation, Assistant, System as plain labels. Nav rows 30px, radius 7, a bare 15px icon and a 13px label: rest `text-2`, hover `rail-row-hover`, current `rail-row-selected` at weight 550. A 2×14px pearl sliver marks the current row and slides 200ms with a slight snap (measured, so it stays exact at any scaling; the first placement is instant). The row's `rail-row-selected` fill is a plate that travels with the sliver, so the selection moves as one object. When credit is low or out, Settings carries a bare wallet glyph in amber or rose. An amber "Add your key" row appears when there is no key. When a new version is out, an **Update row** of the same shape sits at the top of the foot in the pearl-neutral of a control (white 4% fill, `border-control` rim, top bevel; an update isn't live or a warning, so neither the main colour nor amber): the update glyph, "Update available" over the version, and an arrow; it opens Settings › About. While the update downloads it reads "Updating Vellum · Downloading N%" (then "Installing…") with the white loader in place of the arrow and a 2px pearl hairline filling along its foot. It leaves once Vellum runs the new version. The status dock sits at the foot behind a hairline.
- **Top bar** (44px, `bg-canvas`, `border-subtle` foot, drags the window): the breadcrumb (area in `text-3`, `/` in `text-4`, page in `text` with `aria-current`), an optional count badge, a drag spacer, the page's controls, a 1×16px divider, then the 46px Windows caption buttons. While a page is scrolled, an 18px shade sits under the bar so content passes beneath it; it fades in over the first 24px of scroll on a scroll timeline (compositor only, no listener, nothing at rest).
- **Workspace**: flat `bg-canvas`, a centred column 820px wide (Dictionary, Assistant) or 960px (Home, History, Styles, Shortcuts, Connectors), padded 24/32/48 (20/20/40 under 960px). Notes and Settings are split workspaces (`.page-inner.full`): edge to edge under the top bar, no page intro, panes divided by one `border-subtle` hairline. Pages enter with a 140ms fade and a 3px rise.
- **Scrollbars**: 6px, invisible at rest, 14% white when the pane is hovered, 28% on the thumb.

### Top-bar actions (`PageActions`)
A page puts its primary control in the top bar by rendering `<PageActions>` anywhere in its markup:

```svelte
<PageActions count={items.length} countLabel="7 dictations">
  <button class="btn sm" onclick={add}>New note</button>
</PageActions>
```

`PageActions` renders nothing in place. It claims `topbar` (`src/lib/topbar.svelte.ts`) with its children snippet, the count and its spoken label, under a private owner symbol; it re-claims when those change and releases on unmount only if it still owns the claim, so a route change can't clear the next page's controls. `TitleBar` renders the claimed snippet inside a `{#key owner}` block that fades in over 140ms. The snippet keeps the page's scope, so its state, `bind:` and scoped styles work in the top bar. The count badge shows the digits and reads `countLabel` to screen readers. A `crumb` adds a third breadcrumb level for a page with parts of its own: the page's name steps back to `text-2` and the crumb becomes the current item (`System / Settings / General`). A page named like its area skips the repeat: the Assistant's view is its crumb and the bar reads `Assistant / Voice`.

Current claims: Dictionary's Words/Snippets segmented control, with a filter in front of it once there are more than eight words (200px, 160px under 1040px); Styles' New app style; Assistant's view switcher (Overview, Voice, Memory, Reminders; the view is the crumb) and Ask keycaps (the keycaps drop under 1040px); Notes' count and New note (pearl while there are no notes); Connectors' service filter (220px, 150px under 1040px) and Custom server; Shortcuts' Reset all; History's search, count and Clear history (180px search and an icon-only Clear under 1040px); Settings' section as the crumb. Home claims nothing.

### Surfaces
- **Folios** (`.folio`, `.rows`, `.panel`): `bg-folio`, 1px `border`, radius 12, no shadow. An optional `.folio-head` is 40px with a 12.5px 600 title over a `border-subtle` rule.
- **Rows** (`.row`): label and help on the left, control on the right, at least 50px, padding 11px 16px, divided by `border-subtle`.
- **Wells**: `bg-well` for anything recessed (scopes, segmented tracks, the inspector, the keyboard deck).

## Components

### Buttons and inputs
- `.btn` is 32px (`.sm` 28, `.xs` 24), radius 8, white 4% under the `--sheen` over a `border-control` hairline with the top bevel and a control shadow; hover 7.5% and `border-strong`; press drops the sheen and the shadow and sinks 0.5px. Variants: `primary` pearl cap, `quiet` (borderless, flat, `text-2`), `danger` (neutral until hover), `danger solid` (the confirm only, with the same lit top and shaded foot).
- Inputs are 32px (`.input.sm` 28), white 3.2% over `border-control`, recessed (`--recess`); focus clears the recess and draws a pearl border and 3px ring. A closed select stays a raised button (bevel and control shadow). `.search-field` puts a glyph inside a small input.

### Switch, segmented control, slider
- **Switch** 34×19: off is white 12% with a 13px `text-2` thumb; on is a pearl track with a black thumb moved 15px. The thumb stretches to 1.14 wide while pressed.
- **Segmented**: a `bg-well` track (2px padding, radius 8) with a sliding `bg-raised` thumb (24px, ring and bevel); 12.5px labels, `text-3` at rest and `text` 550 when chosen. Cumulative mode keeps the multi-span capsule with 11px pearl ticks.
- **Slider**: a 4px pill track, pearl fill over white 10%; a 14px pearl thumb with a 2px `bg-folio` collar.

### Menus, dialogs, toasts, tooltips
- **Menu**: `bg-menu`, 1px rim, bevel and `--shadow-menu`; items 28px, radius 6, 12.5px; hover `bg-pressed`. Opens in 130ms.
- **Modal** and **Confirm**: `bg-dialog`, white 10% border, radius 14, bevel and `--shadow-dialog`; header 16px 600, footer band on `bg-overlay` behind a hairline (Confirm: Keep as a quiet button, the destructive action solid rose). Opens 180ms from 0.985 scale, closes 120ms. Backdrop is a flat dim, never blur.
- **Toast**: radius 10 on `bg-menu`, a bare 14px glyph (white check, rose alert, `text-2` info), 12.5px copy and a 1px life hairline.
- **Tooltips**: `src/lib/tip.ts` turns every `title` into Vellum's bubble (#19191e, white 11% border, padding 5px 9px). Add `data-tip-desc` for a line of explanation and `data-tip-keys="Ctrl+Win"` for keycaps beside the title. Above the control, flipped below near the top edge, to the right inside the rail; 420ms on a cold hover, at once between tooltipped controls or by keyboard; hidden on press, scroll or Esc.

### Empty states
- `.empty-studio` is an open canvas: a 36px `bg-surface` tile holding the page's glyph, flanked by two shadowless cards fanned ±10° behind it at 0.84 scale (drawn in CSS from the tile's `::before`/`::after`; they start squared behind the tile and fan out once, 460ms, as the state arrives), a 16px title, a `text-3` explanation and quiet starters.

### Keycaps
- Sculpted keys with a dark lip: default 24px, `.sm` 20px (running text, the dock, the top bar), `.lg` 36px (the tour). Surface #25252a → #1a1a1e with a white 13% rim and 1px top light. Modifiers are a shade cooler; single characters use Geist Mono; Win is the four-pane glyph. A `data-tone` lifts a shortcut's keys one step; `.key.down` presses them in.

### Keyboard map (VisualKeyboard)
- A 75% Windows layout on a 64-column grid: a matte #0e0e10 chassis (radius 16, a `border` hairline, no drop shadow) holding a `bg-well` deck. Unused keys are graphite (#19191c → #141417, white 6% rim, #76767f labels). The focused shortcut's keys are matte pearl caps with ink labels inside a tight 1px rim of that shortcut's hue, with no glow; other shortcuts' keys carry a white 22% outline, and a key two shortcuts share carries one corner mark for the other shortcut (its tooltip names them): a 4px chip in that shortcut's hue, or, for the two without a hue, a shape as well: an open 5px ring for hands-free and a 6×2px bar for paste last. The marks keep their shapes in system colours under `forced-colors`; keys a shortcut can't use are dimmed. While recording, the chassis rim takes the recording shortcut's hue and each key presses in pearl, ringed in that hue, as it goes down; a rejected chord shakes rose; a saved chord pops with a white ring. Keys off the board (F13–F24, number pad) appear in an "Also:" pill.

### Icons and lit wells
- **The house family** (`src/lib/icons.ts`): a 20px grid, 1.6 strokes with butt caps and mitred corners, and solid slats (the mark's bars, the voice settling into lines of text). Its pixel-grid rules are written at the top of the file. In the rail, the top bar and row meta, icons are bare glyphs, never boxed.
- **The five shortcut glyphs** (`ActionGlyph.svelte`) extend it in three layers: a faint **body**, the **line** (lit from above, pale top colour down to the hue) and the **lit** layer (the slats). Dictate: the microphone on its stand, its capsule the mark's dissolve. Hands-free: the capsule with nothing holding it, two rings of sound. Edit or write: two lines held in a selection with the caret at its end. Ask: a speech bubble whose tail is the mark's V, the answer as three lit slats. Paste last: two lit lines dropping on the V into a gap. Outside a well every layer falls back to `currentColor`.
- **The lit well** (`.lit-well`) is the one material for icon tiles: a dark solid tile lit by its glyph like a backlit keyswitch, with a crisp top edge, a hairline rim, a 1.5px glyph halo and no haze. **ActionWell** sets a shortcut's ramp and its states: **on** pools more light and casts `0 6px 14px -6px` of its hue at 26%; **live** (recording a chord) breathes and rings only while recording; **saved** pops once. Wells are decorative (`aria-hidden`); the name always sits beside them. Page emblems are retired; neutral wells remain on the tour and in a few settings.

### Binding card
- A folio (`bg-folio`, `border`, radius 12, padding 14/16): the action's 36px lit well, the name (14px 600), one line of purpose (12.5px `text-3`), then a foot bar over a `border-subtle` hairline that runs edge to edge, with the chord as toned keycaps on the left and Change (records) and Reset (when not default) on the right. In focus its rim takes the hue at 38% and a faint wash and top edge of it; recording, the rim at 75% with a 3px ring, the well breathes and rings, and the card shows ghost keys, then the live chord (the prompt may wrap so Cancel keeps its place); a conflict turns the card rose with the reason; a save pops the well and shows a "Saved" chip. The cards are the keyboard's legend: hovering or focusing one shows its keys, clicking a bound key picks its card.

### Status dock
- One compact block at the rail's foot, no box. A 22px `bg-well` scope of 28 two-pixel reeds above a status line (glyph, word, and the shortcut as small keycaps or a Resume hint); clicking it pauses or resumes. Listening lights the reeds in the main colour with a `--live-border` rim; Writing passes a light along the scope; Done settles white; Paused is flat. Below, the credit row (`$9.64 left · of $10.00`) with a 2px gauge at its foot: `text-2`, amber when low, rose when out; it opens Settings › Account.

### Home
- The date, a 28px greeting and the lede with your dictation keys. Then **the composer**: one radius-16 surface holding "Try it here", the Literata scratch pad (28px baseline rules, white 3.2% at rest so "click the lines" has lines, brightening to `border` while focused) and an instrument strip (status glyph and line, a 48-reed ribbon, the keys). The composer's border carries its state: `border-strong` focused, the main colour with a 3px ring while live or writing, white when done, rose on error.
- **Telemetry**: one folio of four cells divided by hairlines (two by two in a narrow container): words this week with the streak as a check and "N days in a row", words a minute, minutes saved, and wait after release, or credit left when credit is low or out.
- **Activity and Recent** side by side from 820px of container width (1.15 : 1), stacked below it. Activity sets the band's height; Recent's feed is size-contained beside it, so it shows as many dictations as fit (three lines of Literata each, six fetched) and fades the last one out under a 72px wash to `bg-folio`, and the two cards always end level. Stacked, Recent shows three, four lines each. With no dictations Recent is the open-canvas empty state (the History glyph tile, "Nothing yet").
- **Activity** (`Activity.svelte`) is monochrome: it isn't live, so it never takes the main colour at rest. The head names the window ("Last 14 days", growing in whole weeks with your history to "Last 12 weeks").
  - **The readout**: today's words as a 26px tabular figure beside "words today" and one line against your usual day (the mean of the days you dictated in the four weeks before today: "34% above your usual day of 612", "About your usual day", "Your usual day is 612 words"); a key at the right (a lit reed "Words a day", a stroke "7-day average"). While you scrub, the figure and lines become that day ("Tue 18 Nov", "461 a day that week").
  - **The reeds** (`ActivityPlot.svelte`): one reed a day (2–6px, 2px rounded top), lit from above (pale at the top of the scale to graphite at the floor) and stepping back with age; today's reed is white; an empty day is a 2px stub, so the days still read as slots. The 7-day average rides over them as a 1.5px pearl line on a 4.5px `bg-folio` ring, from the day before your first words, over a 7% wash, ending in today's white node with a soft halo. Two solid hairline gridlines with round labels in a 38px right gutter (the scale tops out at a clean step just over the tallest day), Mondays or month starts under the baseline and "Today". Height `clamp(150px, 21vh, 236px)`, so a tall window gets a taller chart. Pointer or arrow keys (a `slider`: ←/→ a day, PgUp/PgDn a week, Home/End) scrub with a white 26% crosshair, the day's reed lit white and a ring on the average.
  - **The foot**, under a hairline: the **hour dial** (`HourDial.svelte`, "When you dictate"): 24 reeds of 2px round a 24-hour face (midnight at the top, noon at the foot, a hairline bezel with quarter ticks and locale hour labels), each as long as the words said in that hour over 90 days, brighter with more, the busiest white and named in the middle ("10 AM busiest"); point or arrow round it to read an hour. Beside it the **ledger**: Best day, Usual day, Days dictated ("6 of the last 14"), Mostly in (the top app's icon and name with its share of the last 30 days; the tip lists the top three), All time; 30px rows on `border-subtle` hairlines, labels `text-3`, figures 13px 600 tabular. Before any dictation the ledger is one line saying what will appear, the reeds are a row of stubs with a hint, and the dial is an empty face.
  - get_stats carries `hours` (24 values, last 90 days) and `apps` (top three, last 30 days) for it; nothing polls, the card redraws when Home refreshes after a dictation. A visually hidden summary describes the window, the best day and today.

### History
- The top bar holds the search, the count and Clear history. Days are plain headings with a count (`Today · 4`).
- Each row: a meta line (app glyph and name · time · mode glyph and word · style, separated by middle dots that screen readers skip), the cleaned text in Literata (two lines), and a strip of tallies with counts and the original words, then words and time, then a chevron. Copy, Retry and Delete appear on hover or focus; Retry is pearl on a failed row. A failed row takes a faint rose wash and "Not transcribed"; there is no side bar.
- Opening a row reveals the inspector on `bg-well`, bleeding to the row's edges: the ledger of changes as wash-only marks, and the timing bar with swatched stages.

### Styles
- Master and detail. The list (208px, sticky) uses the rail's flat rows two lines tall: Default (every app and its level), a hairline, then "App styles" with a count and each style's name, its app count and level ("Off" when off). An app style's on/off switch sits in the detail header beside Delete this style, not in the narrow list. The chosen style takes `rail-row-selected`; arrow keys move through the list.
- The detail sits flat on the canvas: the style's name and where it applies (Delete this style on an app style), then the editor. The **proof sheet** comes first and pins under the top bar while the controls scroll (in the flow below 640px of window height): `bg-overlay`, `border`, radius 12, the sample in Literata 15.5/1.72 with wash-only marks, a Redline / Clean toggle and a borderless tally line. An app style's name and its apps (mono `.exe` chips, radius 6) follow in their own folio, then one folio of controls. A row that does nothing at the current level dims (help and control to 42%) and says why in a quiet badge ("Needs Standard or Polished", "Not used in Raw").

### Notes
- A split workspace: the list (232–288px, #080809, `border-subtle` right edge) with a 28px search, the rail's flat row states, a Literata snippet, relative time and "Research" as a glyph and a word, and a "Stored only on this PC" foot; the document on the canvas. The note count sits in the top bar beside New note.
- The document: a 44px utility strip (Read / Edit, the save state with a white check, pin, copy and delete), then one centred measure (66ch of Literata 16/1.72) shared by reading and writing, so switching never moves the text. Ticked boxes fill with the main colour. While the editor has focus the strip's foot lights pearl.
- Empty: an open canvas centred in the area, the fanned tile, what Notes is for and how to make one, and three Literata cards of things to say; clicking one starts that note.

### Shortcuts
- The keyboard spans the card grid's width (960px); its keys run a touch taller here (4.4vh, 27–38px) so they keep a real key's proportions. There is no legend row: the binding cards below are the legend.
- Binding cards in two columns, so a three-key chord and both buttons always share one line. The sixth cell is the double-tap setting built as the cards' twin: a neutral lit well with the hands-free glyph, its name and purpose, and a foot bar with your dictate keys "×2" and the switch.
- "While you're dictating" is a compact two-column folio: the trigger (170px) and what it does, 12.5px.

### Settings
- Two panes: a 184px section sub-nav (#080809, sticky, the rail's 30px rows with 14px glyphs; arrow keys move through it; a wallet glyph in amber or rose on Account when credit is low or out) beside one section at a time, in a column up to 740px, centred in its pane. Under a 600px pane a row with a wide control puts it under its words; switches and two-option segmented controls stay beside them. Links into Settings land on their section and the top bar reads `System / Settings / <section>`; coming back to Settings opens the section you left. Each section opens with a 20px title and a one-line lede.
- Every select and text field in a row sits on one control rail (`--ctl`, 288px), so their edges line up; model IDs are mono. In a narrow column, a row with a wide control puts it under its words while a switch stays beside them.
- **Account** is one ledger card: a bare white shield, "Connected to OpenRouter", the masked key in mono and where it is kept, with Replace key (a disclosure that opens a `bg-well` drawer with the form) and Remove on the right; below a hairline, the balance at 30px tabular, a 4px pearl runway (amber low, rose out; credit isn't live, so never the main colour), the runway in hours and when it was checked. With no key the card is the key form.
- **About** holds the version row, then an "Updates" group. With an update ready it is one folio: "Vellum X is ready to install", a line on what installing does (closes, installs, reopens; settings, history and notes stay) and a pearl **Update and restart** with the update glyph; while downloading the button shows the loader and "Downloading N%", and a 2px pearl hairline fills under the head. Below a hairline, "What's new" sets the release's own notes (Markdown, the interface face at 13px in `text-2`, scrolling past about twelve lines; links open in the browser). Otherwise it is one row whose label carries the state as glyph and word ("Vellum is up to date" with a white check and when it was checked, "Couldn't check for updates" with the info glyph and the reason, "Checking for updates…") and a quiet **Check now**. A launch after an update shows the toast "Updated to Vellum X".
- **Calendar**: three provider tiles, the chosen one with a main-colour rim and wash and a white drawn check; Upcoming marks Today by weight and white, never colour.

### Assistant
- Four views switched from the top bar; the page remembers the last one while the app runs. Each view keeps the page heading and lede.
- **Overview**: an Ask composer (Home's radius-16 surface: a spark glyph, a borderless Literata 16px question line and a pearl Ask; the main-colour rim and 3px ring while asking) over a strip of three starter prompts in Literata with a refresh button that steps through all thirteen. Below it, "How the assistant works" as a hairline disclosure holding the assistant map (open on the first visit, collapsed after), then the capabilities folio, where the two built-in abilities read "Always on" with a white check.
- **Voice**: every voice row. Model and voice tiles are radius-10 hairline tiles; the chosen one takes a 7% main-colour wash and rim with a live radio. A voice's sample plays as three live reeds, with a stop glyph on hover.
- **Memory**: a quick-add strip and the remembered facts in Literata; "Learned" marks facts it picked up itself. A row's end is one slot: at rest its metadata (Learned, and a lock glyph on a locked fact) on the row's 16px inset; on hover or focus the lock and delete buttons replace it in place, so nothing shifts and every row ends level. Forget everything sits quietly under the list.
- **Reminders**: a group title with the upcoming count and a pearl Add, the reminders folio (a bare glyph, the label, the schedule with a repeat glyph, "Missed" in rose with its glyph, "Done" with a white check, a switch to pause a series), and the alarm volume on its own folio.

### Connectors
- The top bar holds the filter and Custom server. With nothing connected, the lede carries two example requests instead of an info box.
- **Connected**: one folio of rows: a 36px brand tile, the name with a chevron, and the state as glyph and word (white check "Connected · N tools", amber "Sign in", rose with the server's reason, a pause glyph when off, a loader while connecting); then Retry, Sign in or the token button, the switch and the menu. The name opens a drawer on `bg-well`: the token form, Ask before changes, the tool chips (writes marked with a pencil, "+N more" to expand) and the server address in mono.
- **Available**: a two-column folio (one column in a narrow container) of 62px rows with a Connect that rests as borderless `text-3` and steps forward (the `border-control` rim, the raised fill, `text`) when the row is hovered or the button focused.
- `BrandTile` takes a `size` (default 40): the logo in full colour on a `bg-menu` tile with a hairline and the top bevel, radius a quarter of the size.

### Dictionary
- The top bar holds Words/Snippets (and the filter past eight words). An inline quick-add strip (the composer surface, radius 12) takes the spelling and how it's often heard; as you type, a seam under it previews the rule (`“heard” → Term`, "Spelling only", or a note when the word already exists). Snippets use the same strip ("When I say" / "Insert").
- Your words are one folio of 46px rows: the term, then a mirrored arrow and the heard spellings as Literata italic chips; remove appears on hover or focus.
- **Built-in terms: search, not a wall.** One hairline section under your words: a single quiet line with the count, a 204px "Check a word" field and a quiet Show all. Checking answers in a `bg-well` seam: "Covered — spelled **Term**" with a white check, the heard forms as Literata italic chips, the group, "Overridden by your dictionary" when your words cover it, and a quiet Turn off / Turn on (a turned-off term reads "Off — would spell", muted). No match offers "Add to your words". Show all opens a `bg-folio` drawer: category tabs with counts, then each group as a borderless index of 26px term buttons (turned-off terms struck through); selecting one checks it.

### Overlay
- **Pill**: 38px, near-black with the resting capsule's machined fill (#16161b down to #09090b) in every state, so the material never changes through the morph; a 13% white ring, a top bevel and a soft cast. Idle is a 44×8 strip of five ticks. Listening rings the pill in the main colour (65%) with a 4px 12% halo, no haze; 32 reeds of 2px in a 126×24 wave; the lead is a 26px disc with the mode's glyph. Processing sweeps a 2px gleam across the reeds. Done shows a bare white check; cancelled and error show their glyphs.
- **Pill at rest** (Settings › General › Show the pill, on by default; off, "Reveal on approach" chooses On hover or Hidden): a 58×14 obsidian capsule holding seven still 2px reeds at the live wave's pitch, with an inset pearl rim and an outer dark keyline so it reads on light and dark backgrounds. Paused shortcuts swap the reeds for two amber bars and an amber rim. Nothing moves at rest. When the pointer comes within the 216×56 zone at the bottom centre (or top centre), it rises into a 34px ready pill kept dead centre: a 24px neutral disc with the dictate glyph, the dictate keycaps and "to dictate", and a chevron, while a matching 34px obsidian **Answers** companion capsule (the Ask glyph in its 24px disc and "Answers") glides out 6px to its left. Shortcuts paused swaps in an amber pause disc and "Shortcuts paused" on the main pill while Answers stays reachable. The window is click-through except over that zone (including the companion while ready), the open menu or Answers sheet, a click-started pill's buttons, or a card (pill.rs polls the pointer; the overlay never takes focus).
- **Pill menu** (a click or right-click on the resting or ready pill): 496px, radius 14, `bg-menu`, rising 8px and scaling from 0.97 over 160ms (closing 110ms); the pill stays at 34px beneath it with its chevron turned down. One 14px inset rail lines up every section, split by hairlines: Recent (the last four dictations and edits in Literata 13, two lines each with the whole text in the tooltip, a right-aligned time column on the first line, click to paste, a quiet copy button that turns to a check); Microphone (opens an inline list with a check on the active device), Sounds and Pause shortcuts on pearl switches; a footer of Open Vellum, Settings and a quiet "Hide for 1 hour", which leaves an 8-second notice with a pearl Undo and a hairline that runs out.
- **Answers widget** (a click on the Answers companion beside the pill; closes on an outside click, Esc, or the start of any dictation or live card): 496px (max 372px tall), radius 14, #0e0e11 (the live answer card's reading surface), sharing the menu's 160ms/110ms rise (dropping downward when the overlay sits at Top) and outside-click/Esc dismissal, fetched on open and refreshed on `vellum://answers` only while open. One 14px inset rail aligns the 38px header (Ask glyph, "Answers", count badge, "Click to read", close), scrollable rows (up to 20 recent answers: spoken question and right-aligned tabular time above two lines of Literata 13.5/1.48, with quiet Copy and Paste buttons in a reserved top-right slot), and a 36px footer (All history and the Ask keycaps, or an amber "Shortcuts paused" note). Clicking any row slides into a full-answer reader (back button, app and time metadata, selectable Literata 14.5/1.58 body, pearl Paste, Copy, word count and Esc hint). Empty states carry a 36px `bg-surface` glyph tile: "No answers yet" with the Ask keycaps, or "History is turned off" with a lock glyph and a pearl "Open Privacy settings" button (plus a slim `bg-well` warning strip when History is off but older answers remain).
- **Click-started recording**: after the label, a 1px hairline, then a 26px Cancel (neutral, rose under the pointer) and a 26px pearl Finish. Hold-to-talk keeps the bare pill.
- **Answer card**: 420px, radius 14, #0e0e11, a white 11% ring with the dialog shadow; the main colour on the ring while the answer is live. A 36px header, the answer in Literata 14.5/1.55, 22px tool chips, and a footer of 26px buttons with a pearl Go.

### Diagrams
- **Dictation pipeline** (tour step 4): five stations on a vertical rail that fills in step with the demo; lit stations turn pearl, and only the talking station takes the main colour (with a 3px ring, no glow) while it listens.
- **Assistant map** (Assistant page, inside the "How the assistant works" disclosure, so it draws no frame of its own): you ask → Vellum chooses tools (asks before changes) → six tools fan out → the answer, out loud. Plain labels, a hairline hub, 2px reeds for the voice. Links draw once; hovering a tool lights its link white.

### Welcome tour
- Full window: a 44px bar (`bg-rail`), the body, and a 56px foot (`bg-rail`, `border-subtle` top). The bar holds the brand (20px mark, "Vellum"), seven progress pills in the centre (3px bars in 28px slots, 6px apart; finished white 40%, upcoming 12%; the current one swells into a 38×18 pearl capsule with its number in ink mono and a faint pearl halo, so it never reads as a finished bar; clickable up to one past the furthest step seen, each titled with its step) beside a readout (the step name in `text`, then `of 07` in mono `text-3`; the name dropped under 960px), then a quiet Skip tour or Close tour and the caption buttons. The foot holds a quiet Back on the left and "or press Enter" with the pearl Continue on the right; the step number appears only in the current pill.
- **Steps**: welcome (the 64px mark, a plain "Welcome to Vellum" label, the 38px headline, three folio pillars over the halftone horizon at 72%), dictation shortcuts and assistant shortcuts (a 960px stage: the keyboard and three binding cards share its edges; Circle to point sits in the assistant row built as a BindCard is, a folio with a 36px well and a full-bleed foot bar), the cleanup demo (Home's composer playing the sample: Literata words arriving as spoken, then the marked-up result; the 48-reed instrument bar; beside it the pipeline), the assistant's abilities (a flat list on the left; on the right the overlay's own answer card at its real size over a stand-in desktop with the resting pill and a taskbar; the card speaks for a moment when an ability is chosen, then settles), circle-to-point and edit-in-place (flat `#070709` screens with hairlines; the answer as a small card), and the key and microphone folio beside a composer practice pad.
- Enter or → continues, ← goes back; Skip is always one click and the tour can be replayed from Settings › General. Later headlines step their second clause back to `text-2`; the welcome headline is the one place for `.lit-line` (white fading to grey).

### Halftone fields (DotField)
- `horizon`: layered ridges of dots that swell where the light falls; `flow`: hatched strokes following a smooth field. Drawn once on a canvas (again only on resize), revealed once, then still. Used on the launch veil and the tour; Home no longer carries one.

## Motion

One thesis, voice becoming text. Transform, opacity and clip-path only; finite except while something is actually happening (listening, writing, recording a shortcut). Reduced motion (Match Windows, Full, Reduced) shortens everything to a fade; `:root.calm` slows the live reeds to a breathe.

- **Durations**: `--dur-fast` 120ms (hovers, presses, exits), `--dur-std` 160ms (switches, menus, tooltips), `--dur-panel` 220ms (dialogs, drawers). Exits are faster than entrances.
- **Easing**: `--ease-out` for entrances, `--ease-std` for colour and border, `--ease-snap` (a slight overshoot) for switch and segmented thumbs and the rail sliver, `--ease-tactile` for things you flick.
- **Pages**: 140ms fade and 3px rise; top-bar controls fade in over 140ms.
- **Launch:** a silver halftone horizon rises, the mark writes itself, "Vellum" rises letter by letter, then the mark flies to the rail (or to the tour's hero mark on first run) and the veil lifts.
- **Activity**: each time Home is shown, once the numbers arrive, the reeds rise in one left-to-right wave (one clip with a slanted leading edge on one group, 880ms, so each reed comes up from the baseline as it passes), the 7-day average draws itself behind the wave (one dash, 900ms from 200ms), today's node pops (480ms at about 1s), the hour dial's reeds sweep in clockwise from midnight (one conic mask on the reeds' own layer, 900ms from 280ms, dropped at `animationend`) and today's figure counts up (900ms). When a dictation lands, the field eases to its new shape for 620ms (geometry eases only then, so a resize never trails), today's reed flushes `--live-2` and settles white over 1.6s, and one main-colour ring leaves the node; that brief pulse is Activity's only use of the main colour. Calm shows the final state.
- **Keys** press in 50–70ms; conflict shake 280ms; save pop 380ms.

**Memory budget (WebView2):** no `filter` animations, no standing `will-change`, entrances fill `backwards` only, animate one wrapper rather than large SVG sets, halftones are static canvases. Between dictations the overlay's WebView2 drops to its low-memory mode.

## Windows 11

- Caption buttons 46px wide at the right of the 44px top bar (the tour's bar too); close turns `#c42b1c`. Everything that isn't a control drags the window (`data-tauri-drag-region` on the bar, crumbs and spacer).
- Works from 880×600 at 100–150% scaling: grids collapse to one column under 960px, Home's bands follow their container's width, the keyboard's key height follows the window height.
- `forced-colors: active`: system colours draw every edge, selection and focus, including switches, the pill and the answer card.

## Compatibility tokens

All retired. Every page reads the new ladder, so `tokens.css` no longer carries the old aliases (`--ink-0..4`, `--shell`, `--rule`, `--rule-2`, `--rule-strong`, `--tint-1..3`, `--r-card`, `--dur-1/2/3`, `--edge-light`, `--shadow-card`, `--shadow-pop`, `--menu-bg`, `--menu-rim`), nor the `.kicker` and `.emblem` classes; don't bring them back. The `--area-*`, `--act-*`, `--cobalt*`, `--periwinkle` and `--violet*` tokens are gone too.

## Do's and Don'ts

### Do
- Give every state a drawn glyph and a word; colour is never the only signal.
- Put a page's primary control in the top bar through `PageActions`.
- Show a shortcut as toned keycaps, the same everywhere.
- Use `title` (+ `data-tip-desc`, `data-tip-keys`) for tooltips.
- Keep numbers tabular.

### Don't
- Add a hue. The main colour is for live states and your choices only; rose and amber for failure and warnings only.
- Use green or teal anywhere: not as a token, a shortcut's hue, a swatch or a success colour (success is white with a drawn check). Third-party brand logos keep their own colours.
- Colour a control: switches, sliders, focus rings and the selection sliver stay pearl.
- Use status dots.
- Box an icon in the rail, top bar or a row's meta, or put an emblem or header band on a page.
- Put a bar down one side of a rounded card (the rail's 2×14px sliver is the one exception).
- Poll; refresh on events.
- Loop an animation while nothing is happening.
- Use glass or blur, or a radial glare wash; gradient text only on the tour's welcome headline (`.lit-line`).
