# Changelog

All notable changes to Vellum are documented in this file.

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
