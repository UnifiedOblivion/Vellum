// Checks for the front-end findings of the phase 2 review, run against the dev harness in a
// headless browser:
//
//   node dev/checks/review.mjs            every check
//   node dev/checks/review.mjs 9 14       only the checks whose number is given
//
// Each check opens its own harness page, so each starts from the same made-up history and notes.
// The number is the finding's number in the review. Findings fixed in Rust (2 and 4 in part, 7,
// and the calendar wording of 16) are checked by `cargo test --lib -- --skip live_`.
// 21 to 24 are fixes 1 to 4 of the second review (the ordering races).
import assert from "node:assert/strict";
import { start, sleep } from "./browser.mjs";

const H = "/dev/harness.html";
const checks = [];
const check = (n, name, fn) => checks.push({ n, name, fn });

// ---- small readers, run inside the page ----
const rowIds = () => [...document.querySelectorAll(".pick[data-id]")].map((b) => Number(b.dataset.id));
const chipCount = (label) => {
  const c = [...document.querySelectorAll(".chip")].find((x) => x.textContent.trim().startsWith(label));
  return c ? Number(c.querySelector(".n")?.textContent ?? NaN) : null;
};
const undoToasts = () => document.querySelectorAll(".toast.acts:not(.leaving)").length;
const sent = (cmd) => window.__harness.calls.filter((c) => c.cmd === cmd).map((c) => c.args);
const waitingDeletes = () => window.__harness.waiting.map((w) => ({ ...w }));
const entries = () => window.__harness.entries();
const notes = () => window.__harness.notes();
const focusRow = (id) => {
  const b = document.querySelector(`.pick[data-id="${id}"]`);
  b?.focus();
  return document.activeElement === b;
};
const searchValue = () => document.querySelector('input[aria-label="Search history"]')?.value ?? null;
const paletteRows = () => [...document.querySelectorAll('dialog[open] [role="option"]')].map((o) => ({ id: o.id, on: o.getAttribute("aria-selected") === "true", text: o.textContent.trim() }));
const activeRow = () => document.querySelector("dialog[open] .field")?.getAttribute("aria-activedescendant") ?? null;

async function history(b, query = "") {
  const p = await b.open(`${H}?demo&calm${query}#history`);
  await p.wait("History's rows", () => document.querySelectorAll(".pick[data-id]").length > 0);
  return p;
}
async function palette(p, text) {
  await p.key("k", { ctrl: true });
  await p.wait("the palette", () => document.activeElement === document.querySelector("dialog[open] .field"));
  if (text) await p.type(text);
}
/** Arrow down to the palette row whose id starts with `prefix`. */
async function arrowTo(p, prefix) {
  for (let i = 0; i < 40; i++) {
    if ((await p.js(activeRow))?.startsWith(prefix)) return;
    await p.key("ArrowDown");
  }
  throw new Error(`no palette row ${prefix}`);
}
async function deleteRow(p, id) {
  assert.ok(await p.js(focusRow, id), `row ${id} takes the focus`);
  await p.key("Delete");
  await p.wait(`row ${id} to leave`, (x) => !document.querySelector(`.pick[data-id="${x}"]`), id);
}
const rail = (p, label) => p.click('nav[aria-label="Sections"] .nav', label);

// ---------------------------------------------------------------- 1 stale targets
check(1, "a dictation opened from the palette is shown once, not on every later History visit", async (b) => {
  const p = await b.open(`${H}?demo&calm#home`);
  await palette(p, "ramen");
  await p.wait("the dictation in the palette", () => !!document.querySelector('[id="pal-entry-27"]'));
  await arrowTo(p, "pal-entry-27");
  await p.key("Enter");
  await p.wait("History with the search that found it", () => document.querySelector('input[aria-label="Search history"]')?.value === "ramen");
  await p.wait("the dictation selected", () => document.querySelector('.pick[data-id="27"]')?.getAttribute("aria-current") === "true");
  await rail(p, "Home");
  await p.wait("Home", () => !document.querySelector('input[aria-label="Search history"]'));
  await rail(p, "History");
  await p.wait("History's whole list", () => document.querySelectorAll(".pick[data-id]").length > 1);
  assert.equal(await p.js(searchValue), "", "the old search is not typed back in");
  assert.equal((await p.js(sent, "history_list")).at(-1).query, "", "and not run again");
  await p.close();
});
check(1, "a setting opened from the palette is pointed at once, not on every later Settings visit", async (b) => {
  const p = await b.open(`${H}?demo&calm#home`);
  await palette(p, "backup model");
  await p.wait("the setting in the palette", () => [...document.querySelectorAll('[id^="pal-set-"]')].some((o) => o.textContent.includes("Backup model")));
  await arrowTo(p, "pal-set-");
  await p.key("Enter");
  const inFound = () => {
    const row = [...document.querySelectorAll("#page .row")].find((r) => r.querySelector(".row-label")?.textContent?.trim().startsWith("Backup model"));
    return !!row && row.contains(document.activeElement);
  };
  await p.wait("the row to take the focus", inFound);
  await rail(p, "Home");
  await p.wait("Home", () => !document.querySelector('input[aria-label="Find a setting"]'));
  await rail(p, "Settings");
  await p.wait("Settings", () => !!document.querySelector('input[aria-label="Find a setting"]'));
  await sleep(350);
  assert.equal(await p.js(inFound), false, "the row does not take the focus again");
  assert.equal(await p.js(() => document.querySelectorAll("#page .row.found").length), 0, "and is not lit again");
  await p.close();
});

// ---------------------------------------------------------------- 2 deletes and the way out
check(2, "a delete waiting on Undo is told to Rust at once, and Undo takes it back off", async (b) => {
  const p = await history(b);
  const id = (await p.js(rowIds))[2];
  const created = (await p.js(entries)).find((e) => e.id === id).createdAt;
  await deleteRow(p, id);
  await p.wait("the delete to be registered", (x) => window.__harness.waiting.some((w) => w.kind === "history" && w.id === x), id);
  assert.deepEqual(await p.js(waitingDeletes), [{ kind: "history", id, created }]);
  assert.ok((await p.js(entries)).some((e) => e.id === id), "the entry itself is still there");
  await p.key("z", { ctrl: true });
  await p.wait("the registration to be dropped", () => window.__harness.waiting.length === 0);
  await p.wait("the row to come back", (x) => !!document.querySelector(`.pick[data-id="${x}"]`), id);
  assert.equal((await p.js(sent, "history_delete")).length, 0);
  await p.close();
});
check(2, "when the Undo runs out the delete names the entry by id and creation stamp", async (b) => {
  const p = await history(b, "&undo=500");
  const id = (await p.js(rowIds))[1];
  const created = (await p.js(entries)).find((e) => e.id === id).createdAt;
  await deleteRow(p, id);
  await p.wait("the delete to go through", () => window.__harness.calls.some((c) => c.cmd === "history_delete"));
  assert.deepEqual(await p.js(sent, "history_delete"), [{ id, created }]);
  assert.ok(!(await p.js(entries)).some((e) => e.id === id));
  assert.deepEqual(await p.js(waitingDeletes), []);
  assert.equal(await p.js(undoToasts), 0);
  await p.close();
});
check(2, "a note's delete is registered the same way", async (b) => {
  const p = await b.open(`${H}?demo&calm#notes`);
  await p.click(".item", "Wi-Fi");
  await p.wait("the note open", () => document.querySelector(".title-in")?.value === "Wi-Fi");
  const created = (await p.js(notes)).find((n) => n.id === 2).created;
  await p.click(".del");
  await p.wait("the delete to be registered", () => window.__harness.waiting.length === 1);
  assert.deepEqual(await p.js(waitingDeletes), [{ kind: "note", id: 2, created }]);
  await p.close();
});

// ---------------------------------------------------------------- 3 a note pending delete
check(3, "the palette does not offer a note that is waiting on its Undo, and opening one takes the delete back", async (b) => {
  const p = await b.open(`${H}?demo&calm&undo=2500#notes`);
  await p.click(".item", "Wi-Fi");
  await p.wait("the note open", () => document.querySelector(".title-in")?.value === "Wi-Fi");
  await p.click(".del");
  await p.wait("the delete to be registered", () => window.__harness.waiting.length === 1);
  await palette(p, "router");
  await p.wait("the notes search to answer", () => window.__harness.calls.some((c) => c.cmd === "notes_list" && c.args.query === "router"));
  await sleep(150);
  assert.ok(!(await p.js(paletteRows)).some((r) => r.id === "pal-note-2"), "the deleted note is not a result");
  await p.key("Escape");
  await p.wait("the palette to close", () => !document.querySelector("dialog[open]"));
  // Asked for by id all the same (a link, the assistant): the delete is undone, then it opens.
  await p.js(() => window.__harness.emit("vellum://navigate", "notes:2"));
  await p.wait("the note open again", () => document.querySelector(".title-in")?.value === "Wi-Fi");
  await p.wait("the delete to be off", () => window.__harness.waiting.length === 0);
  assert.equal(await p.js(undoToasts), 0, "its Undo toast is gone with it");
  await sleep(2800);
  assert.equal((await p.js(sent, "note_delete")).length, 0, "nothing deleted it under the editor");
  assert.ok((await p.js(notes)).some((n) => n.id === 2));
  assert.equal(await p.js(() => document.querySelector(".title-in")?.value), "Wi-Fi");
  await p.close();
});

// ---------------------------------------------------------------- 4 only its own note
check(4, "a delete that waited removes only the note it was shown for", async (b) => {
  const p = await b.open(`${H}?demo&calm&undo=900#notes`);
  await p.click(".item", "Wi-Fi");
  await p.wait("the note open", () => document.querySelector(".title-in")?.value === "Wi-Fi");
  const created = (await p.js(notes)).find((n) => n.id === 2).created;
  await p.click(".del");
  await p.wait("the delete to be registered", () => window.__harness.waiting.length === 1);
  // The assistant deletes that note and takes another, which lands on the same id.
  await p.js(() => window.__harness.swapNote(2, "Made since"));
  await p.wait("the delayed delete to run", () => window.__harness.calls.some((c) => c.cmd === "note_delete"));
  assert.deepEqual(await p.js(sent, "note_delete"), [{ id: 2, created }]);
  assert.equal((await p.js(notes)).find((n) => n.id === 2)?.title, "Made since", "the newer note is still there");
  await p.close();
});

// ---------------------------------------------------------------- 5 clear history
check(5, "Clear history ends the single deletes that were waiting", async (b) => {
  const p = await history(b, "&undo=2500");
  const id = (await p.js(rowIds))[0];
  await deleteRow(p, id);
  await p.wait("its Undo toast", () => document.querySelectorAll(".toast.acts:not(.leaving)").length === 1);
  await p.click(".clear");
  await p.click("dialog[open] .btn.danger");
  await p.wait("the cleared page", () => document.querySelector(".first h2")?.textContent === "No dictations yet");
  assert.equal(await p.js(undoToasts), 0, "no toast still offers Undo");
  assert.deepEqual(await p.js(waitingDeletes), []);
  await p.wait("the dialog to close", () => !document.querySelector("dialog[open]"));
  await p.key("z", { ctrl: true });
  await sleep(2800);
  assert.equal((await p.js(sent, "history_delete")).length, 0, "the timer does not delete it a second time");
  assert.deepEqual(await p.js(rowIds), [], "and Ctrl+Z brings nothing back");
  assert.equal(await p.js(() => document.querySelector(".first h2")?.textContent), "No dictations yet");
  await p.close();
});

// ---------------------------------------------------------------- 6 toast eviction
check(6, "a toast pushed off the screen carries its delete out, so every Undo on screen still works", async (b) => {
  const p = await history(b);
  const ids = (await p.js(rowIds)).slice(0, 4);
  for (const id of ids) await deleteRow(p, id);
  await p.wait("the first delete to go through", () => window.__harness.calls.some((c) => c.cmd === "history_delete"));
  assert.deepEqual((await p.js(sent, "history_delete")).map((a) => a.id), [ids[0]], "the delete whose toast left is done, at once");
  await p.wait("three Undo toasts", () => document.querySelectorAll(".toast.acts:not(.leaving)").length === 3);
  assert.deepEqual((await p.js(waitingDeletes)).map((w) => w.id), ids.slice(1), "and exactly the three on screen are still waiting");
  for (let i = 0; i < 3; i++) {
    await p.key("z", { ctrl: true });
    await p.wait("an Undo to land", (n) => window.__harness.waiting.length === n, 2 - i);
  }
  const back = await p.js(rowIds);
  for (const id of ids.slice(1)) assert.ok(back.includes(id), `${id} is back`);
  assert.ok(!back.includes(ids[0]) && !(await p.js(entries)).some((e) => e.id === ids[0]), "the first one stays deleted");
  assert.equal(await p.js(undoToasts), 0);
  await p.close();
});

// ---------------------------------------------------------------- 8 palette and stale results
check(8, "Enter and Ctrl+C never act on a result of an earlier search", async (b) => {
  const p = await b.open(`${H}?demo&calm#home`);
  await palette(p, "ramen");
  await p.wait("the dictation in the palette", () => !!document.querySelector('[id="pal-entry-27"]'));
  // The next search is slow to answer; the query changes and Enter follows at once.
  await p.js(() => (window.__harness.delay = { history_list: 900, notes_list: 900 }));
  await p.js(() => document.querySelector("dialog[open] .field").select());
  await p.type("lisbon");
  assert.ok(!(await p.js(paletteRows)).some((r) => r.id === "pal-entry-27"), "the old result leaves with the old query");
  await p.key("Enter");
  await p.key("c", { ctrl: true });
  await sleep(200);
  assert.equal(await p.js(searchValue), null, "Enter opened no dictation");
  assert.equal((await p.js(sent, "copy_text")).length, 0, "Ctrl+C copied nothing");
  // Once the answer for what is typed arrives, its rows can be acted on.
  await p.wait("the results for the new search", () => [...document.querySelectorAll('[id^="pal-entry-"]')].some((o) => /lisbon/i.test(o.textContent)));
  assert.ok((await p.js(paletteRows)).every((r) => !r.id.startsWith("pal-entry-") || /lisbon/i.test(r.text)));
  await p.close();
});
check(8, "a result that still matches what is typed stays while the next search is out", async (b) => {
  const p = await b.open(`${H}?demo&calm#home`);
  await palette(p, "rame");
  await p.wait("the dictation in the palette", () => !!document.querySelector('[id="pal-entry-27"]'));
  await p.js(() => (window.__harness.delay = { history_list: 900, notes_list: 900 }));
  await p.type("n");
  assert.ok((await p.js(paletteRows)).some((r) => r.id === "pal-entry-27"), "no flash: the row holds the new text too");
  await p.close();
});
check(8, "running a row closes the palette for good: no search runs afterwards", async (b) => {
  const p = await b.open(`${H}?demo&calm#home`);
  await palette(p, "hist");
  await p.key("Enter");
  await p.wait("History", () => !!document.querySelector('input[aria-label="Search history"]'));
  await sleep(450);
  assert.ok(!(await p.js(sent, "history_list")).some((a) => a.query === "hist"), "the search waiting on its keystroke pause was dropped");
  assert.ok(!(await p.js(sent, "notes_list")).some((a) => a.query === "hist"));
  await p.close();
});

// ---------------------------------------------------------------- 9 load more and a filter change
check(9, "Load more during a filter change skips no rows and mixes no lists", async (b) => {
  const p = await history(b, "&rows=130");
  await p.wait("the first page", () => document.querySelectorAll(".pick[data-id]").length === 40);
  await p.click(".btn.more");
  await p.wait("the second page", () => document.querySelectorAll(".pick[data-id]").length === 80);
  const dictations = (await p.js(entries)).filter((e) => e.mode === "dictate").map((e) => e.id);
  assert.ok(dictations.length > 80, "the made-up history has three pages of dictations");
  // The filter's first page is slow; Load more is clicked while it is still out.
  await p.js(() => (window.__harness.delayFor = (cmd, a) => (cmd === "history_list" && a.offset === 0 ? 600 : undefined)));
  await p.click(".chip", "Dictation");
  await p.click(".btn.more");
  await p.wait("the filter to land", (first) => document.querySelector(".pick[data-id]")?.dataset.id === String(first) && document.querySelectorAll(".pick[data-id]").length === 40, dictations[0]);
  await sleep(150);
  assert.deepEqual(await p.js(rowIds), dictations.slice(0, 40), "the list is the filter's first page, nothing appended");
  assert.ok(!(await p.js(sent, "history_list")).some((a) => a.kind === "dictate" && a.offset > 0), "no page was asked for with the old list's offset");
  await p.js(() => (window.__harness.delayFor = null));
  await p.click(".btn.more");
  await p.wait("the filter's second page", () => document.querySelectorAll(".pick[data-id]").length === 80);
  assert.deepEqual(await p.js(rowIds), dictations.slice(0, 80), "then the next page follows on, with no gap");
  // A search typed but not yet run does not leak into the list on screen.
  await p.click('input[aria-label="Search history"]');
  await p.type("answer");
  await p.click(".btn.more");
  const more = (await p.js(sent, "history_list")).filter((a) => a.offset === 80);
  assert.deepEqual(more, [{ query: "", kind: "dictate", limit: 40, offset: 80 }], "Load more continues the list on screen");
  await p.close();
});

// ---------------------------------------------------------------- 10 retry under Failed
check(10, "a retry that succeeds leaves the Failed list, and the counts follow", async (b) => {
  const p = await history(b);
  const all = await p.js(chipCount, "All");
  const dictation = await p.js(chipCount, "Dictation");
  assert.equal(await p.js(chipCount, "Failed"), 1);
  await p.click(".chip", "Failed");
  await p.wait("the failed entry alone", () => document.querySelectorAll(".pick[data-id]").length === 1 && !!document.querySelector(".e.failed"));
  await p.click(".row-act");
  await p.wait("the row to leave the Failed list", () => document.querySelectorAll(".pick[data-id]").length === 0);
  await p.wait("the Failed count to drop", () => [...document.querySelectorAll(".chip")].find((x) => x.textContent.trim().startsWith("Failed"))?.querySelector(".n")?.textContent === "0");
  assert.equal(await p.js(() => document.querySelector(".empty-studio h2")?.textContent), "No failed entries");
  assert.equal(await p.js(chipCount, "All"), all, "the entry is still in the history");
  assert.equal(await p.js(chipCount, "Dictation"), dictation);
  await p.click(".chip", "All");
  await p.wait("the entry under All, transcribed", () => document.querySelector('.pick[data-id="7"]') && !document.querySelector(".e.failed"));
  await p.close();
});

// ---------------------------------------------------------------- 11 cleared transcripts
// What these two measure is the page's own memory. A browser keeps nodes it has taken out of
// the document for a while, with their handlers and whatever those can see; the page cannot
// hurry that, so it is reported beside the result and not judged.
const removedNote = (held) => (held.removed ? `the browser still holds ${held.removed} copies through nodes it removed from the page and has not let go` : "");
check(11, "after Clear history the page holds none of the cleared text", async (b) => {
  const p = await history(b);
  // A dictation whose one odd word is put together in the page, so no script source holds it.
  const token = await p.js((a, n) => {
    const word = a + n.toString(36) + "q";
    window.__harness.addEntries([{ raw: `um ${word} is the the codeword for today`, text: `${word} is the codeword for today.`, words: 6, app: "Notion", process: "Notion.exe" }]);
    void window.__harness.emit("vellum://overlay", { phase: "done", mode: "dictate", handsFree: false, message: "", text: "", app: "", ms: 600, action: "" });
    return word;
  }, "zv", Date.now());
  await p.wait("the new dictation", (t) => [...document.querySelectorAll(".e")].some((r) => r.textContent.includes(t)), token);
  // Selected (its diff is worked out and shown), and found once in the palette.
  await p.js((t) => [...document.querySelectorAll(".pick[data-id]")].find((x) => x.closest(".e").textContent.includes(t)).click(), token);
  await p.wait("its changes in the inspector", (t) => document.querySelector(".insp")?.textContent.includes(t), token);
  await palette(p, "codeword");
  await p.wait("it in the palette", (t) => [...document.querySelectorAll('[id^="pal-entry-"]')].some((o) => o.textContent.includes(t)), token);
  await p.key("Escape");
  await p.wait("the palette to close", () => !document.querySelector("dialog[open]"));
  assert.ok((await p.heldBy(token)).page > 0, "the probe sees the text while the entry exists");
  await p.click(".clear");
  await p.click("dialog[open] .btn.danger");
  await p.wait("the cleared page", () => document.querySelector(".first h2")?.textContent === "No dictations yet");
  await p.wait("the dialog to close", () => !document.querySelector("dialog[open]"));
  // The harness's own record of what was asked is not the page's memory.
  await p.js(() => (window.__harness.calls.length = 0));
  await sleep(400);
  assert.ok(!(await p.js((t) => document.body.textContent.includes(t), token)), "it is off the page");
  const held = await p.heldBy(token);
  assert.equal(held.page, 0, `the page still holds it:\n          ${held.path}`);
  await p.close();
  return removedNote(held);
});
check(11, "a deleted entry's diff is dropped when its delete goes through", async (b) => {
  const p = await history(b, "&undo=400");
  const token = await p.js((a, n) => {
    const word = a + n.toString(36) + "q";
    window.__harness.addEntries([{ raw: `um ${word} is the the codeword for today`, text: `${word} is the codeword for today.`, words: 6 }]);
    void window.__harness.emit("vellum://overlay", { phase: "done", mode: "dictate", handsFree: false, message: "", text: "", app: "", ms: 600, action: "" });
    return word;
  }, "zw", Date.now());
  const id = await p.wait("the new dictation", (t) => Number([...document.querySelectorAll(".pick[data-id]")].find((x) => x.closest(".e").textContent.includes(t))?.dataset.id ?? 0), token);
  await deleteRow(p, id);
  await p.wait("the delete to go through", () => window.__harness.calls.some((c) => c.cmd === "history_delete"));
  await p.js(() => (window.__harness.calls.length = 0));
  await sleep(400);
  const held = await p.heldBy(token);
  assert.equal(held.page, 0, `the page still holds it:\n          ${held.path}`);
  await p.close();
  return removedNote(held);
});

// ---------------------------------------------------------------- 12 the match highlight
check(12, "Find a setting marks matches in pearl, and in the system's mark colours under forced colours", async (b) => {
  const p = await b.open(`${H}?demo&calm#settings`);
  await p.click('input[aria-label="Find a setting"]');
  await p.type("micro");
  await p.wait("a marked match", () => !!document.querySelector(".hit mark"));
  const read = () => {
    const probe = (css) => {
      const el = document.body.appendChild(Object.assign(document.createElement("span"), { style: css }));
      const s = getComputedStyle(el);
      const out = { color: s.color, background: s.backgroundColor };
      el.remove();
      return out;
    };
    const m = getComputedStyle(document.querySelector(".hit mark"));
    return { mark: { color: m.color, background: m.backgroundColor }, text: probe("color: var(--text)").color, live: probe("color: var(--live-pale)").color, system: probe("color: MarkText; background: Mark") };
  };
  const plain = await p.js(read);
  assert.equal(plain.mark.background, "rgba(255, 255, 255, 0.14)", "a pearl wash, as in the palette");
  assert.equal(plain.mark.color, plain.text, "pearl text");
  assert.notEqual(plain.mark.color, plain.live, "not the live colour");
  await p.send("Emulation.setEmulatedMedia", { features: [{ name: "forced-colors", value: "active" }] });
  const forced = await p.js(read);
  assert.deepEqual(forced.mark, forced.system, "Mark and MarkText under forced colours");
  await p.close();
});

// ---------------------------------------------------------------- 13 palette ids
check(13, "every palette row has an id a screen reader can follow", async (b) => {
  const p = await b.open(`${H}?demo&calm#home`);
  await palette(p, "microphone");
  await p.wait("setting rows", () => document.querySelectorAll('[id^="pal-set-"]').length > 1);
  const rows = await p.js(paletteRows);
  assert.ok(rows.every((r) => /^[A-Za-z][\w-]*$/.test(r.id)), `ids without spaces: ${rows.map((r) => r.id).join(" | ")}`);
  assert.equal(new Set(rows.map((r) => r.id)).size, rows.length, "each id once");
  for (let i = 0; i < rows.length; i++) {
    const at = await p.js(() => {
      const id = document.querySelector("dialog[open] .field").getAttribute("aria-activedescendant");
      // The attribute is a space-separated id list: an id with a space in it names nothing.
      return { id, found: id !== null && !/\s/.test(id) && document.getElementById(id)?.getAttribute("aria-selected") === "true" };
    });
    assert.ok(at.found, `aria-activedescendant "${at.id}" is the selected row`);
    await p.key("ArrowDown");
  }
  await p.close();
});

// ---------------------------------------------------------------- 14 Undo under another filter
check(14, "Undo after the filter changed leaves the inspector and the list's tab stop on a row that is showing", async (b) => {
  const p = await history(b);
  const all = await p.js(chipCount, "All");
  const id = (await p.js(entries)).find((e) => e.mode === "dictate" && e.status === "ok").id;
  await deleteRow(p, id);
  await p.click(".chip", "Answers");
  await p.wait("the answers", () => document.querySelector(".chip.on")?.textContent.trim().startsWith("Answers") && document.querySelectorAll(".pick[data-id]").length > 0);
  await p.wait("the selection to settle on an answer", () => !!document.querySelector('.pick[aria-current="true"]'));
  await p.key("z", { ctrl: true });
  await p.wait("the Undo to land", () => window.__harness.waiting.length === 0);
  await sleep(150);
  const state = await p.js((x) => ({
    listed: !!document.querySelector(`.pick[data-id="${x}"]`),
    stops: [...document.querySelectorAll('.pick[tabindex="0"]')].map((s) => s.getAttribute("aria-current")),
    inspector: !!document.querySelector(".insp .insp-head"),
  }), id);
  assert.equal(state.listed, false, "a dictation is not listed under Answers");
  assert.deepEqual(state.stops, ["true"], "one tab stop, on the selected row");
  assert.ok(state.inspector, "the inspector still shows an entry");
  await p.wait("the count to come back", (n) => [...document.querySelectorAll(".chip")].find((x) => x.textContent.trim().startsWith("All"))?.querySelector(".n")?.textContent === String(n), all);
  await p.click(".chip", "All");
  await p.wait("the entry back under All", (x) => !!document.querySelector(`.pick[data-id="${x}"]`), id);
  await p.close();
});

// ---------------------------------------------------------------- 15 counts during the Undo window
check(15, "deleting the only entry shows the empty history at once, and Undo brings its count back", async (b) => {
  const p = await history(b, "&only=1");
  assert.equal(await p.js(() => document.querySelector(".count-badge [aria-hidden]")?.textContent.trim()), "1");
  const id = (await p.js(rowIds))[0];
  await deleteRow(p, id);
  await p.wait("the first-run page", () => document.querySelector(".first h2")?.textContent === "No dictations yet");
  assert.equal(await p.js(() => document.querySelector(".count-badge")), null, "no count of 1 over an empty list");
  assert.ok(!(await p.js(() => document.body.textContent.includes("No entries of this kind yet."))));
  assert.equal(await p.js(undoToasts), 1);
  await p.key("z", { ctrl: true });
  await p.wait("the row back", (x) => !!document.querySelector(`.pick[data-id="${x}"]`), id);
  await p.wait("its count back", () => !!document.querySelector(".count-badge"));
  await p.close();
});
check(15, "the filter counts drop with the row and return with Undo", async (b) => {
  const p = await history(b);
  const before = { all: await p.js(chipCount, "All"), dictation: await p.js(chipCount, "Dictation"), answers: await p.js(chipCount, "Answers") };
  const id = (await p.js(entries)).find((e) => e.mode === "dictate" && e.status === "ok").id;
  // Counts are slow to read from here on: what shows next is the page's own arithmetic.
  await p.js(() => (window.__harness.delay = { history_counts: 700 }));
  await deleteRow(p, id);
  assert.deepEqual({ all: await p.js(chipCount, "All"), dictation: await p.js(chipCount, "Dictation"), answers: await p.js(chipCount, "Answers") }, { all: before.all - 1, dictation: before.dictation - 1, answers: before.answers });
  await sleep(900);
  assert.equal(await p.js(chipCount, "All"), before.all - 1, "the store agrees once it has answered");
  await p.key("z", { ctrl: true });
  await p.wait("the row back", (x) => !!document.querySelector(`.pick[data-id="${x}"]`), id);
  assert.equal(await p.js(chipCount, "All"), before.all);
  await sleep(900);
  assert.deepEqual({ all: await p.js(chipCount, "All"), dictation: await p.js(chipCount, "Dictation"), answers: await p.js(chipCount, "Answers") }, before);
  await p.close();
});

// ---------------------------------------------------------------- 16 copy the last dictation
check(16, "Copy the last dictation finds it behind a run of answers", async (b) => {
  const p = await b.open(`${H}?demo&calm#home`);
  const last = (await p.js(entries)).find((e) => e.mode === "dictate" && e.status === "ok").text;
  // Twelve newer entries, none of them a dictation.
  await p.js(() => window.__harness.addEntries(Array.from({ length: 12 }, (_, i) => ({ mode: "ask", raw: `question ${i}`, text: `Answer ${i}.`, words: 2 }))));
  await palette(p, "copy last");
  await p.wait("the action", () => !!document.querySelector('[id="pal-act-copy-last"]'));
  await arrowTo(p, "pal-act-copy-last");
  await p.key("Enter");
  await p.wait("the copy", () => window.__harness.calls.some((c) => c.cmd === "copy_text"));
  assert.deepEqual(await p.js(sent, "copy_text"), [{ text: last }]);
  assert.equal((await p.js(sent, "history_list")).at(-1).kind, "dictate", "it asks for dictations only");
  await p.close();
});

// ---------------------------------------------------------------- 17 found while verifying
// Not a review finding: the sandbox build's History drew no rows, because its made-up history
// had been written just after midnight and listed one day in two places.
check(17, "History draws its rows when a day comes up twice in the list", async (b) => {
  const p = await b.open(`${H}?demo&calm&order=id#history`);
  await p.wait("History's rows", () => document.querySelectorAll(".pick[data-id]").length > 0);
  const shown = await p.js(() => ({ rows: [...document.querySelectorAll(".pick[data-id]")].map((x) => Number(x.dataset.id)), days: [...document.querySelectorAll(".day b")].map((x) => x.textContent) }));
  const stored = (await p.js(entries)).map((e) => e.id);
  assert.deepEqual(shown.rows, stored, "every entry, in the store's order");
  assert.ok(new Set(shown.days).size < shown.days.length, `the made-up list does repeat a day: ${shown.days.join(", ")}`);
  await p.close();
});

// ---------------------------------------------------------------- 21 Rust first, at both edges
const rowShown = (id) => !!document.querySelector(`.pick[data-id="${id}"]`);
check(21, "a row leaves the screen only once Rust has the delete", async (b) => {
  const p = await history(b);
  const id = (await p.js(rowIds))[1];
  // Rust is slow to answer: until it has, nothing on screen says the entry is deleted.
  await p.js(() => (window.__harness.delay = { delete_pending: 600 }));
  assert.ok(await p.js(focusRow, id));
  await p.key("Delete");
  await p.key("Delete");
  await sleep(250);
  assert.equal((await p.js(sent, "delete_pending")).length, 1, "asked once, however often Delete is pressed meanwhile");
  assert.ok(await p.js(rowShown, id), "the row is still on screen while Rust has not answered");
  assert.equal(await p.js(undoToasts), 0, "and no Undo is offered yet");
  await p.wait("the row to leave", (x) => !document.querySelector(`.pick[data-id="${x}"]`), id);
  assert.equal(await p.js(undoToasts), 1, "its Undo goes up with it");
  assert.deepEqual((await p.js(waitingDeletes)).map((w) => w.id), [id]);
  await p.close();
});
check(21, "Undo puts the row back only once Rust has let the delete go", async (b) => {
  const p = await history(b);
  const id = (await p.js(rowIds))[1];
  await deleteRow(p, id);
  await p.wait("its Undo toast", () => document.querySelectorAll(".toast.acts:not(.leaving)").length === 1);
  await p.js(() => (window.__harness.delay = { delete_pending_drop: 600 }));
  await p.key("z", { ctrl: true });
  await sleep(250);
  assert.equal((await p.js(sent, "delete_pending_drop")).length, 1, "Rust is asked first");
  assert.ok(!(await p.js(rowShown, id)), "the row is not back while Rust has not answered");
  assert.equal(await p.js(undoToasts), 0, "the toast is down, so Undo cannot be asked for twice");
  await p.wait("the row to come back", (x) => !!document.querySelector(`.pick[data-id="${x}"]`), id);
  assert.equal((await p.js(sent, "history_delete")).length, 0);
  await p.close();
});
check(21, "an Undo that reaches Rust after a way out took the delete puts nothing back", async (b) => {
  const p = await history(b, "&undo=4000");
  const all = await p.js(chipCount, "All");
  const id = (await p.js(rowIds))[1];
  await deleteRow(p, id);
  await p.wait("its Undo toast", () => document.querySelectorAll(".toast.acts:not(.leaving)").length === 1);
  // The way out has deleted the row, and the page has not heard of it yet.
  await p.js(() => window.__harness.wayOut(false));
  await p.key("z", { ctrl: true });
  await p.wait("Rust's answer", () => window.__harness.calls.some((c) => c.cmd === "delete_pending_drop"));
  await sleep(250);
  assert.ok(!(await p.js(rowShown, id)), "the row is not put back");
  assert.ok(!(await p.js(entries)).some((e) => e.id === id), "it is deleted");
  assert.equal(await p.js(undoToasts), 0);
  assert.equal(await p.js(chipCount, "All"), all - 1, "and the count stays down");
  await p.close();
});

// ---------------------------------------------------------------- 22 a way out the app survives
check(22, "when Rust carries the waiting deletes out and the app stays open, no Undo is left for them", async (b) => {
  const p = await history(b, "&undo=4000");
  const all = await p.js(chipCount, "All");
  const ids = (await p.js(rowIds)).slice(0, 2);
  for (const id of ids) await deleteRow(p, id);
  await p.wait("two Undo toasts", () => document.querySelectorAll(".toast.acts:not(.leaving)").length === 2);
  // The restart into an update: the deletes go through, the page is told, the installer then
  // does not start and Vellum is still here.
  await p.js(() => window.__harness.wayOut());
  // At once, not when their four seconds are up.
  await sleep(400);
  assert.equal(await p.js(undoToasts), 0, "the toasts come down when Rust says the deletes are done");
  await p.key("z", { ctrl: true });
  await sleep(300);
  const rows = await p.js(rowIds);
  assert.ok(ids.every((id) => !rows.includes(id)), "Ctrl+Z brings nothing back");
  assert.equal((await p.js(sent, "delete_pending_drop")).length, 0, "and asks for nothing");
  assert.equal(await p.js(chipCount, "All"), all - 2);
  // The list read again is the list on screen: the page holds no row of its own for them.
  await p.js(() => window.__harness.emit("vellum://overlay", { phase: "done", mode: "dictate", handsFree: false, message: "", text: "", app: "", ms: 600, action: "" }));
  await sleep(300);
  assert.deepEqual(await p.js(rowIds), rows);
  await p.close();
});
check(22, "the same for a note: its toast comes down and the note stays gone", async (b) => {
  const p = await b.open(`${H}?demo&calm&undo=4000#notes`);
  await p.click(".item", "Wi-Fi");
  await p.wait("the note open", () => document.querySelector(".title-in")?.value === "Wi-Fi");
  await p.click(".del");
  await p.wait("its Undo toast", () => document.querySelectorAll(".toast.acts:not(.leaving)").length === 1);
  await p.js(() => window.__harness.wayOut());
  await sleep(400);
  assert.equal(await p.js(undoToasts), 0, "the toast comes down when Rust says the delete is done");
  await p.key("z", { ctrl: true });
  // Asked for by id as well, which takes back a delete that is still waiting.
  await p.js(() => window.__harness.emit("vellum://navigate", "notes:2"));
  await sleep(400);
  assert.ok(!(await p.js(notes)).some((n) => n.id === 2), "the note is gone");
  assert.notEqual(await p.js(() => document.querySelector(".title-in")?.value), "Wi-Fi", "and is not opened again");
  assert.ok(!(await p.js(() => [...document.querySelectorAll(".item")].some((i) => i.textContent.includes("Wi-Fi")))));
  await p.close();
});
check(22, "a delete Rust carried out before the row had left the screen still takes the row away", async (b) => {
  const p = await history(b);
  const all = await p.js(chipCount, "All");
  const id = (await p.js(rowIds))[0];
  await p.js(() => (window.__harness.delay = { delete_pending: 500 }));
  assert.ok(await p.js(focusRow, id));
  await p.key("Delete");
  await sleep(100);
  await p.js(() => window.__harness.wayOut());
  await p.wait("the row to leave", (x) => !document.querySelector(`.pick[data-id="${x}"]`), id);
  await sleep(600);
  assert.equal(await p.js(undoToasts), 0, "no Undo goes up for it afterwards");
  assert.equal(await p.js(chipCount, "All"), all - 1);
  assert.ok(await p.js(() => !!document.querySelector('.pick[aria-current="true"]')), "the inspector moves to a row that is there");
  await p.close();
});

// ---------------------------------------------------------------- 23 one sequence for the counts
const overlayDone = () => window.__harness.emit("vellum://overlay", { phase: "done", mode: "dictate", handsFree: false, message: "", text: "", app: "", ms: 600, action: "" });
check(23, "a list that was loading during an Undo does not land with the counts from before it", async (b) => {
  const p = await history(b);
  const all = await p.js(chipCount, "All");
  const id = (await p.js(entries)).find((e) => e.mode === "dictate" && e.status === "ok").id;
  await deleteRow(p, id);
  await sleep(200);
  assert.equal(await p.js(chipCount, "All"), all - 1);
  // The list is read again, slowly: its counts are worked out now, without the hidden row.
  await p.js(() => {
    let n = 0;
    window.__harness.delayFor = (cmd) => (cmd === "history_list" ? 700 : cmd === "history_counts" && n++ === 0 ? 700 : undefined);
  });
  await p.js(overlayDone);
  await sleep(100);
  await p.key("z", { ctrl: true });
  await p.wait("the row back", (x) => !!document.querySelector(`.pick[data-id="${x}"]`), id);
  assert.equal(await p.js(chipCount, "All"), all, "the count returns with the row");
  await sleep(1000);
  assert.equal(await p.js(chipCount, "All"), all, "and the slow list does not take it down again");
  await p.close();
});
check(23, "a search that was loading during an Undo lands with its own counts", async (b) => {
  const p = await history(b);
  const all = await p.js(chipCount, "All");
  const id = (await p.js(entries)).find((e) => e.mode === "dictate" && e.status === "ok" && !/ramen/i.test(e.text)).id;
  await deleteRow(p, id);
  await sleep(200);
  await p.js(() => {
    let n = 0;
    window.__harness.delayFor = (cmd, a) => (cmd === "history_list" && a.query === "ramen" ? 700 : cmd === "history_counts" && a.query === "ramen" && n++ === 0 ? 700 : undefined);
  });
  await p.click('input[aria-label="Search history"]');
  await p.type("ramen");
  await sleep(300);
  // The toast's own button: Ctrl+Z belongs to the field that is being typed in.
  await p.click(".toast.acts .act");
  await p.wait("the Undo to land", () => window.__harness.waiting.length === 0);
  assert.equal(await p.js(chipCount, "All"), all, "the count returns while the old list is still showing");
  await p.wait("the search to land", () => document.querySelectorAll(".pick[data-id]").length === 1 && !!document.querySelector('.pick[data-id="27"]'));
  assert.equal(await p.js(chipCount, "All"), 1, "the list lands with the search's counts, not the whole history's");
  await sleep(300);
  assert.equal(await p.js(chipCount, "All"), 1);
  await p.js(() => (window.__harness.delayFor = null));
  await p.js(() => {
    const f = document.querySelector('input[aria-label="Search history"]');
    f.value = "";
    f.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await p.wait("the whole list", (x) => !!document.querySelector(`.pick[data-id="${x}"]`), id);
  await p.wait("the whole count", (n) => [...document.querySelectorAll(".chip")].find((x) => x.textContent.trim().startsWith("All"))?.querySelector(".n")?.textContent === String(n), all);
  await p.close();
});

// ---------------------------------------------------------------- 24 the palette and the store's answer
check(24, "Enter on a row the new search does not find opens nothing, though the row stays until the answer", async (b) => {
  const p = await b.open(`${H}?demo&calm#home`);
  // The store reads this body as "ice" and "cream"; the row shows it as "icecream".
  const id = await p.js(() => window.__harness.addNote("Dessert", "ice**cream** for the party"));
  await palette(p, "ice");
  await p.wait("the note in the palette", (x) => !!document.querySelector(`[id="pal-note-${x}"]`), id);
  await p.js(() => (window.__harness.delay = { history_list: 700, notes_list: 700 }));
  await p.type("cream");
  assert.ok((await p.js(paletteRows)).some((r) => r.id === `pal-note-${id}`), "no flash: the row looks like a match and stays");
  await arrowTo(p, `pal-note-${id}`);
  await p.key("Enter");
  await sleep(250);
  assert.ok(await p.js(() => !!document.querySelector("dialog[open]")), "Enter waits for the store's answer");
  assert.equal((await p.js(sent, "note_get")).length, 0);
  await p.wait("the answer: the note is not found", (x) => !document.querySelector(`[id="pal-note-${x}"]`), id);
  await sleep(250);
  assert.ok(await p.js(() => !!document.querySelector("dialog[open]")), "the palette is still open");
  assert.equal((await p.js(sent, "note_get")).length, 0, "and the note was never opened");
  await p.close();
});
check(24, "Enter on a row the new search does find opens it once the answer is in", async (b) => {
  const p = await b.open(`${H}?demo&calm#home`);
  await palette(p, "rame");
  await p.wait("the dictation in the palette", () => !!document.querySelector('[id="pal-entry-27"]'));
  await p.js(() => (window.__harness.delay = { history_list: 700, notes_list: 700 }));
  await p.type("n");
  await arrowTo(p, "pal-entry-27");
  await p.key("Enter");
  await sleep(250);
  assert.equal(await p.js(searchValue), null, "not before the answer");
  await p.js(() => (window.__harness.delay = {}));
  await p.wait("History with the search that found it", () => document.querySelector('input[aria-label="Search history"]')?.value === "ramen");
  await p.wait("the dictation selected", () => document.querySelector('.pick[data-id="27"]')?.getAttribute("aria-current") === "true");
  await p.close();
});
check(24, "Ctrl+C waits the same way, and typing on lets a waiting keypress go", async (b) => {
  const p = await b.open(`${H}?demo&calm#home`);
  const text = (await p.js(entries)).find((e) => e.id === 27).text;
  await palette(p, "rame");
  await p.wait("the dictation in the palette", () => !!document.querySelector('[id="pal-entry-27"]'));
  await p.js(() => (window.__harness.delay = { history_list: 500, notes_list: 500 }));
  await p.type("n");
  await arrowTo(p, "pal-entry-27");
  await p.key("c", { ctrl: true });
  await sleep(200);
  assert.equal((await p.js(sent, "copy_text")).length, 0, "nothing is copied before the answer");
  await p.wait("the copy, once the answer is in", () => window.__harness.calls.some((c) => c.cmd === "copy_text"));
  assert.deepEqual(await p.js(sent, "copy_text"), [{ text }]);
  // Enter on a row left from the search before, then another key: the Enter is dropped.
  await p.type(" ");
  await p.type("n");
  await p.wait("the row still showing", () => !!document.querySelector('[id="pal-entry-27"]'));
  await arrowTo(p, "pal-entry-27");
  await p.key("Enter");
  await p.type("o");
  await sleep(1100);
  assert.ok(await p.js(() => !!document.querySelector("dialog[open]")), "the palette is still open");
  assert.equal(await p.js(searchValue), null, "and no dictation was opened");
  await p.close();
});

// ---------------------------------------------------------------- 25 live preview across Dictate, Edit, and Ask
check(25, "live preview appears with mode-appropriate labels across Edit, Ask, and chord upgrades without regressing Dictate", async (b) => {
  // Bottom pill: Edit listening -> Instruction heard -> Editing live -> Edited (no word-diff markup).
  const p = await b.open(`${H}?overlay=command&calm`, { width: 520, height: 440 });
  await p.wait("Edit pill listening", () => document.querySelector(".pill .label")?.textContent?.trim() === "Edit");
  await p.js(() =>
    window.__harness.emit("vellum://live-text", { stage: "listening", mode: "command", raw: "make this shorter", text: "Make this shorter." }),
  );
  await p.wait("Edit live tray", () => document.querySelector(".live-tray .lt-stage")?.textContent?.trim() === "Edit instruction");
  assert.equal(await p.js(() => document.querySelector(".live-tray")?.getAttribute("aria-label")), "Live edit preview");
  await p.js(async () => {
    await window.__harness.emit("vellum://overlay", { phase: "processing", mode: "command", handsFree: false, message: "", text: "", app: "", ms: 0, action: "" });
    await window.__harness.emit("vellum://live-text", { stage: "transcribed", mode: "command", raw: "make this shorter", text: "Make this shorter" });
  });
  await p.wait("Instruction heard", () => document.querySelector(".live-tray .lt-stage")?.textContent?.trim() === "Instruction heard");
  await p.js(() =>
    window.__harness.emit("vellum://live-text", { stage: "editing", mode: "command", raw: "Make this shorter", text: "Shorter version." }),
  );
  await p.wait("Editing live", () => document.querySelector(".live-tray .lt-stage")?.textContent?.trim() === "Editing live");
  await p.js(async () => {
    await window.__harness.emit("vellum://live-text", { stage: "done", mode: "command", raw: "make this shorter", text: "Shorter version." });
    await window.__harness.emit("vellum://overlay", { phase: "done", mode: "command", handsFree: false, message: "", text: "Shorter version.", app: "", ms: 420, action: "" });
  });
  await p.wait("Edited tray", () => document.querySelector(".live-tray .lt-stage")?.textContent?.trim() === "Edited");
  assert.equal(await p.js(() => document.querySelectorAll(".live-tray .lt-rewritten").length), 0, "Edit does not diff instruction against replacement");
  await p.close();

  // Bottom pill: Ask listening -> Prompt heard -> hands off cleanly to Assistant answer card.
  const pAsk = await b.open(`${H}?overlay=ask&calm`, { width: 520, height: 440 });
  await pAsk.wait("Ask pill listening", () => document.querySelector(".pill .label")?.textContent?.trim() === "Ask");
  await pAsk.js(() =>
    window.__harness.emit("vellum://live-text", {
      stage: "listening",
      mode: "ask",
      raw: "what is on my calendar today",
      text: "What is on my calendar today?",
    }),
  );
  await pAsk.wait("Ask live tray", () => document.querySelector(".live-tray .lt-stage")?.textContent?.trim() === "Asking Vellum");
  assert.equal(await pAsk.js(() => document.querySelector(".live-tray")?.getAttribute("aria-label")), "Live assistant preview");
  await pAsk.js(async () => {
    await window.__harness.emit("vellum://overlay", { phase: "processing", mode: "ask", handsFree: false, message: "", text: "", app: "", ms: 0, action: "" });
    await window.__harness.emit("vellum://live-text", {
      stage: "transcribed",
      mode: "ask",
      raw: "What's on my calendar today?",
      text: "What's on my calendar today?",
    });
  });
  await pAsk.wait("Prompt heard", () => document.querySelector(".live-tray .lt-stage")?.textContent?.trim() === "Prompt heard");
  await pAsk.js(async () => {
    await window.__harness.emit("vellum://overlay", { phase: "answer", mode: "ask", handsFree: false, message: "", text: "", app: "", ms: 0, action: "" });
    await window.__harness.emit("vellum://assistant", { kind: "start", question: "What's on my calendar today?", newThread: true, app: "", reminder: false });
  });
  await pAsk.wait("Answer card takes over", () => !!document.querySelector(".card.answer") && !document.querySelector(".live-tray"));
  await pAsk.close();

  // Top notch: Dictate -> chord upgrade to Edit & Ask updates live header immediately, and Dictate done keeps word-diff highlights.
  const pTop = await b.open(`${H}?overlay=dictate&top&calm`, { width: 520, height: 440 });
  await pTop.wait("Top notch listening", () => document.querySelector(".pill.notch-top .label")?.textContent?.trim() === "Dictating");
  await pTop.js(() =>
    window.__harness.emit("vellum://live-text", { stage: "listening", mode: "dictate", raw: "check this paragraph", text: "Check this paragraph" }),
  );
  await pTop.wait("Notch live dictation", () => document.querySelector(".notch-live-inner .lt-stage")?.textContent?.trim() === "Live dictation");
  await pTop.js(() =>
    window.__harness.emit("vellum://overlay", { phase: "listening", mode: "command", handsFree: false, message: "", text: "", app: "", ms: 0, action: "" }),
  );
  await pTop.wait("Chord upgrade to Edit", () => document.querySelector(".notch-live-inner .lt-stage")?.textContent?.trim() === "Edit instruction");
  await pTop.js(() =>
    window.__harness.emit("vellum://overlay", { phase: "listening", mode: "ask", handsFree: false, message: "", text: "", app: "", ms: 0, action: "" }),
  );
  await pTop.wait("Chord upgrade to Ask", () => document.querySelector(".notch-live-inner .lt-stage")?.textContent?.trim() === "Asking Vellum");
  await pTop.js(async () => {
    await window.__harness.emit("vellum://overlay", { phase: "done", mode: "dictate", handsFree: false, message: "", text: "Ship the update at 3 PM.", app: "", ms: 500, action: "" });
    await window.__harness.emit("vellum://live-text", { stage: "done", mode: "dictate", raw: "uh ship the update at three pm", text: "Ship the update at 3 PM." });
  });
  await pTop.wait("Dictate done diff preserved", () => document.querySelector(".notch-live-inner .lt-stage")?.textContent?.trim() === "Inserted");
  assert.ok((await pTop.js(() => document.querySelectorAll(".notch-live-inner .lt-rewritten").length)) > 0, "Dictate keeps rewritten highlights");
  await pTop.close();
});

check(26, "macOS notch ears, unified menu, globe morph, edge sidebar, and Appearance controls", async (b) => {
  // 1. Top notch resting ears scale to style (no overhang fangs in minimal/compact/dock) & inline Answers avoids ear collision.
  const pRest = await b.open(`${H}?overlay=idle&top&style=minimal&calm`, { width: 520, height: 440 });
  await pRest.wait("Minimal top notch resting", () => !!document.querySelector(".pill.notch-top.style-minimal.resting"));
  const minGeom = await pRest.js(() => {
    const ear = document.querySelector(".pill-ear.left")?.getBoundingClientRect();
    const pill = document.querySelector(".pill.notch-top")?.getBoundingClientRect();
    return { earH: ear?.height ?? 0, pillH: pill?.height ?? 0 };
  });
  assert.ok(minGeom.earH > 0 && minGeom.earH <= minGeom.pillH, `minimal ear (${minGeom.earH}px) must fit within resting notch (${minGeom.pillH}px)`);
  await pRest.close();

  // 2. Top notch ready with answersPos=withPill hosts Answers inside the notch (no detached floating .ans-trigger) and opens unified .pill-menu.in-notch.
  const pTopMenu = await b.open(`${H}?overlay=idle&top&pill=ready&answersPos=withPill&calm`, { width: 520, height: 440 });
  await pTopMenu.wait("Top notch inline Answers", () => !!document.querySelector(".pill.notch-top .notch-ans-btn"));
  assert.equal(await pTopMenu.js(() => document.querySelectorAll(".ans-trigger").length), 0, "top notch uses inline Answers instead of colliding floating capsule");
  await pTopMenu.js(() => document.querySelector(".pill.notch-top")?.click());
  await pTopMenu.wait("Unified top-notch menu", () => !!document.querySelector(".pill.notch-top.with-menu .pill-menu.in-notch"));
  const menuBox = await pTopMenu.js(() => {
    const earL = document.querySelector(".pill-ear.left")?.getBoundingClientRect();
    const earR = document.querySelector(".pill-ear.right")?.getBoundingClientRect();
    const pill = document.querySelector(".pill.notch-top.with-menu")?.getBoundingClientRect();
    return { left: earL?.left ?? -1, right: earR?.right ?? 9999, bottom: pill?.bottom ?? 9999, vw: window.innerWidth, vh: window.innerHeight };
  });
  assert.ok(menuBox.left >= 8 && menuBox.right <= menuBox.vw - 8, `top notch ears stay unclipped inside 520px viewport (${JSON.stringify(menuBox)})`);
  assert.ok(menuBox.bottom <= menuBox.vh - 6, `unified top-notch menu stays within 440px height (${JSON.stringify(menuBox)})`);
  await pTopMenu.close();

  // 3. Wisp <-> Meridian Globe 3D morph triggers ONLY on built-in web search/research (not MCP connectors),
  //    never replays `g-in` after finishing, and reverses cleanly on settle.
  const pGlobe = await b.open(`${H}?overlay=answer-working&top`, { width: 520, height: 440 });
  await pGlobe.wait("Working notch shows Wisp", () => !!document.querySelector(".card.notch-top .v-badge .wisp-svg") && !document.querySelector(".v-badge .globe-svg"));
  assert.equal(await pGlobe.js(() => document.querySelectorAll(".card.answer footer .work-status .spin").length), 1, "working footer shows ring spinner instead of status dot or disabled buttons");
  // MCP connector tool with "page" / "URL" must NOT false-trigger the globe.
  await pGlobe.js(() =>
    window.__harness.emit("vellum://assistant", { kind: "tool", id: "mcp1", label: "Notion: Update page…", state: "running" }),
  );
  await new Promise((r) => setTimeout(r, 80));
  assert.equal(await pGlobe.js(() => document.querySelectorAll(".v-badge .globe-svg").length), 0, "MCP connector label must not trigger Meridian Globe");
  await pGlobe.js(() =>
    window.__harness.emit("vellum://assistant", { kind: "tool", id: "t3", label: "Planning searches…", state: "running" }),
  );
  await pGlobe.wait("Morph to Celestial Meridian Globe", () => !!document.querySelector(".v-badge.searching.to-globe .globe-svg") && !!document.querySelector(".v-badge.searching.to-globe .morph-halo"));
  await pGlobe.wait("Header reads Researching", () => document.querySelector(".card.notch-top header .title")?.textContent?.trim() === "Researching");
  // Wait for the 560ms morph to settle and verify `.globe-svg` does not gain `.fresh` (no double entrance).
  await pGlobe.wait("Morph settles without replaying g-in", () => !!document.querySelector(".v-badge.searching:not(.to-globe) .globe-svg:not(.fresh)"));
  await pGlobe.js(async () => {
    await window.__harness.emit("vellum://assistant", { kind: "tool", id: "t3", label: "Searched 4 sources", state: "ok" });
    await window.__harness.emit("vellum://assistant", { kind: "delta", text: "Here is what I found." });
    await window.__harness.emit("vellum://assistant", { kind: "done" });
  });
  await pGlobe.wait("Morph back to Parchment Wisp", () => !!document.querySelector(".v-badge:not(.searching) .wisp-svg") && !!document.querySelector(".card.answer footer .copy-btn"));
  await pGlobe.close();

  // 4. Edge-hover sidebar (left & right) stays unclipped within 440px height and defaults to Left edge in Settings › Appearance.
  const pEdge = await b.open(`${H}?overlay=edge-left&demo&calm`, { width: 520, height: 440 });
  await pEdge.wait("Left edge Answers sidebar", () => !!document.querySelector(".answers-panel.dock-left .ans-item"));
  const edgeGeom = await pEdge.js(() => {
    const earT = document.querySelector(".side-ear.top")?.getBoundingClientRect();
    const earB = document.querySelector(".side-ear.bot")?.getBoundingClientRect();
    return { top: earT?.top ?? -1, bottom: earB?.bottom ?? 9999, vh: window.innerHeight };
  });
  assert.ok(edgeGeom.top >= 4 && edgeGeom.bottom <= edgeGeom.vh - 4, `side-edge ears stay unclipped vertically (${JSON.stringify(edgeGeom)})`);
  await pEdge.close();

  const pSet = await b.open(`${H}?demo&calm#settings`, { width: 1200, height: 820 });
  await pSet.click(".sub-row", "Appearance");
  await pSet.wait("Appearance desktop preview & edge tab switch", () => !!document.querySelector(".desk-preview") && !!document.querySelector('button[role="switch"][aria-label="Show edge tab at rest"]'));
  await pSet.close();
});

check(27, "Automatic memory UI, overlay chip + follow-up truth, Assistant setting search, and History teach spelling", async (b) => {
  // 1. Settings › Find a setting reaches Assistant › Memory, lights the row, and focuses its switch.
  const pFind = await b.open(`${H}?demo&calm#settings`, { width: 1200, height: 820 });
  await pFind.click('input[aria-label="Find a setting"]');
  await pFind.type("learn");
  await pFind.wait("Learn from conversations in Settings hits", () =>
    [...document.querySelectorAll(".hits .hit")].some((el) => el.textContent?.includes("Learn from conversations")),
  );
  await pFind.click(".hits .hit", "Learn from conversations");
  await pFind.wait("Lands on Assistant › Memory with row lit", () =>
    !!document.querySelector('.row.found button[role="switch"][aria-label="Learn from conversations"]') &&
    document.activeElement?.getAttribute("aria-label") === "Learn from conversations",
  );
  // Dictation learning ships off by default; Keep promotes a learned fact to Saved.
  const defaults = await pFind.js(() => ({
    auto: document.querySelector('button[role="switch"][aria-label="Learn from conversations"]')?.getAttribute("aria-checked"),
    dict: document.querySelector('button[role="switch"][aria-label="Learn from dictation"]')?.getAttribute("aria-checked"),
    firstText: document.querySelector(".facts .fact .fact-text")?.textContent?.trim() ?? "",
  }));
  assert.equal(defaults.auto, "true", "Learn from conversations defaults on");
  assert.equal(defaults.dict, "false", "Learn from dictation defaults off");
  assert.ok(defaults.firstText.includes("Celsius"), `facts are ordered newest first (got "${defaults.firstText}")`);
  await pFind.js(() => document.querySelector(".facts .fact .keep")?.click());
  await pFind.wait("Keep invokes memory_keep", () => window.__harness.calls.some((c) => c.cmd === "memory_keep"));
  // Turning Memory off keeps both sub-toggles mounted (disabled) so search never lands on a missing row.
  await pFind.js(() => document.querySelector('button[role="switch"][aria-label="Memory"]')?.click());
  await pFind.wait("Sub-toggles disabled when Memory off", () =>
    document.querySelector('button[role="switch"][aria-label="Learn from conversations"]')?.hasAttribute("disabled") &&
    document.querySelector('button[role="switch"][aria-label="Learn from dictation"]')?.hasAttribute("disabled"),
  );
  await pFind.close();

  // 2. Empty Memory shows 3 Literata starters that prefill quick-add.
  const pEmpty = await b.open(`${H}?calm#assistant:memory`, { width: 1200, height: 820 });
  await pEmpty.wait("Empty memory starters", () => document.querySelectorAll(".empty-facts .starter").length === 3);
  await pEmpty.js(() => document.querySelector(".empty-facts .starter")?.click());
  await pEmpty.wait("Starter prefills quick-add input", () => (document.querySelector('.quick input')?.value ?? "").length > 0);
  await pEmpty.close();

  // 3. Overlay memory chip + Undo + accurate follow-up window transition ("to reply" -> "to ask").
  const pMem = await b.open(`${H}?overlay=answer-memory&top&followup=320`, { width: 520, height: 440 });
  await pMem.wait("Memory chip under answer", () =>
    document.querySelector(".tools-pills.mem .mem-verb")?.textContent?.trim() === "Remembered" &&
    document.querySelector(".tools-pills.mem .mem-fact")?.textContent?.includes("Toronto"),
  );
  assert.ok(await pMem.js(() => !!document.querySelector(".answer footer .thread-life") && !document.querySelector(".hint-word.closed")), "follow-up starts open with hairline");
  await pMem.js(() => document.querySelector(".tools-pills.mem .mem-undo")?.click());
  await pMem.wait("Undo calls memory_undo and shows Undone", () =>
    window.__harness.calls.some((c) => c.cmd === "memory_undo") &&
    document.querySelector(".tools-pills.mem .mem-lbl")?.textContent?.trim() === "Undone",
  );
  // Hovering keeps the card open, while the 60s (shortened to 320ms) follow-up window expires honestly.
  await pMem.js(() => document.querySelector(".card.answer")?.dispatchEvent(new MouseEvent("pointerenter", { bubbles: true })));
  await pMem.wait("Follow-up hint flips to 'to ask'", () => !!document.querySelector(".hint-word.closed") && !document.querySelector(".answer footer .thread-life"));
  await pMem.close();

  // 4. Teach a spelling from History -> Dictionary prefill + focus.
  const pHist = await b.open(`${H}?demo&calm#history`, { width: 1200, height: 820 });
  await pHist.wait("History inspector loaded", () => !!document.querySelector(".insp-body .sheet .ms"));
  assert.equal(await pHist.js(() => document.querySelectorAll(".teach-btn").length), 0, "Teach spelling hidden with no selection");
  const pickedWord = await pHist.js(() => {
    const ms = document.querySelector(".insp-body .sheet .ms");
    const walk = document.createTreeWalker(ms, NodeFilter.SHOW_TEXT);
    let node;
    while ((node = walk.nextNode())) {
      const m = /[A-Za-z]{5,}/.exec(node.textContent || "");
      if (m) {
        const range = document.createRange();
        range.setStart(node, m.index);
        range.setEnd(node, m.index + m[0].length);
        const sel = window.getSelection();
        sel.removeAllRanges();
        sel.addRange(range);
        document.dispatchEvent(new Event("selectionchange"));
        window.__pickedWord = m[0];
        return m[0];
      }
    }
    return "";
  });
  assert.ok(pickedWord.length >= 5, `selected a real word from inspector (got "${pickedWord}")`);
  await pHist.wait("Teach spelling appears on 1-3 word selection", () => !!document.querySelector(".teach-btn"));
  await pHist.js(() => document.querySelector(".teach-btn")?.click());
  await pHist.wait("Navigates to Dictionary with heard prefilled & spelling focused", () => {
    const inputs = [...document.querySelectorAll(".composer input, form input")];
    const hasHeard = inputs.some((el) => el.value === window.__pickedWord);
    return hasHeard && document.activeElement?.tagName === "INPUT" && document.activeElement?.value === "";
  });
  await pHist.close();
});

// ---------------------------------------------------------------- 28: app control
// What the card and the ink layer show while Vellum works in another app.
const text = (sel) => document.querySelector(sel)?.textContent?.replace(/\s+/g, " ").trim() ?? null;
const count = (sel) => document.querySelectorAll(sel).length;
/** One canvas pixel of the ink layer as [r, g, b, a], or null once the canvas has been given back. */
const inkPixel = (x, y) => {
  const cv = document.getElementById("ink");
  if (!cv || !cv.width || !cv.height) return null;
  return [...cv.getContext("2d").getImageData(x, y, 1, 1).data];
};
const inkSize = () => {
  const cv = document.getElementById("ink");
  return [cv.width, cv.height];
};
const frames = () => window.__harness.frames;
/** The animations, filters and layers a node asks for: the overlay's laws forbid all but the first. */
const paint = (sel) => {
  const el = document.querySelector(sel);
  if (!el) return null;
  const s = getComputedStyle(el);
  return { animation: s.animationName, filter: s.filter, backdrop: s.backdropFilter, willChange: s.willChange };
};

check(28, "the card shows the app, the step and its number while Vellum works in another app, and Stop stops it", async (b) => {
  const p = await b.open(`${H}?overlay=operate`, { width: 560, height: 460 });
  await p.wait("the app-control strip", () => !!document.querySelector(".card.answer .op-strip"));
  assert.equal(await p.js(text, ".op-strip .op-app"), "Microsoft Teams");
  assert.equal(await p.js(text, ".op-strip .op-word"), "Working");
  assert.equal(await p.js(text, ".op-strip .op-lbl"), "Typing in “Type a message”");
  assert.equal(await p.js(text, ".op-strip .op-num"), "Step 3");
  assert.deepEqual(await p.js(() => ["i", "i.done", "i.now"].map((s) => document.querySelectorAll(`.op-reeds ${s}`).length)), [22, 2, 1], "one reed a step: two done, one being worked");
  assert.equal(await p.js(count, ".op-strip.held"), 0, "working is not the held state");
  // The strip stands in for app control's own row; the other rows stay.
  assert.deepEqual(await p.js(() => [...document.querySelectorAll(".tools-pills:not(.mem) li .tool-lbl")].map((x) => x.textContent.trim())), ["Opened Microsoft Teams"]);
  // The notch bar: the app by name, the step number, drawn reeds and no dot.
  assert.equal(await p.js(text, ".answer header .title"), "Working in Microsoft Teams");
  assert.equal(await p.js(text, ".step-pill.live .sp-txt"), "Step 3");
  assert.equal(await p.js(count, ".step-pill .sp-reeds i"), 3);
  assert.equal(await p.js(count, ".sp-dot, .dot, .status-dot"), 0, "no status dots");
  // The footer says why stopping matters and offers Stop beside its key.
  assert.equal(await p.js(text, "footer .work-status .ws-txt"), "Vellum has the pointer and keys");
  assert.equal(await p.js(count, "footer .work-status .spin"), 1);
  assert.equal(await p.js(text, "footer .hint kbd"), "Esc");
  assert.equal(await p.js(text, "footer .stop-btn"), "Stop");
  for (const sel of [".op-strip", ".op-ico", ".op-lbl", ".op-reeds i.now", ".step-pill", ".sp-reeds i", "footer .stop-btn"]) {
    const s = await p.js(paint, sel);
    assert.equal(s.filter, "none", `${sel} has no filter`);
    assert.equal(s.backdrop, "none", `${sel} has no backdrop-filter`);
    assert.equal(s.willChange, "auto", `${sel} has no will-change`);
  }

  // The next step: the same strip, a new line and number.
  await p.js(() => (document.querySelector(".op-strip").dataset.kept = "1"));
  await p.js(() => window.__harness.emit("vellum://assistant", { kind: "operate", id: "t2", app: "Microsoft Teams", step: 4, max: 22, act: "key", label: "Pressing Ctrl+N", state: "acting" }));
  await p.wait("the next step's line", () => document.querySelector(".op-strip .op-lbl")?.textContent.trim() === "Pressing Ctrl+N");
  assert.equal(await p.js(text, ".op-strip .op-num"), "Step 4");
  assert.equal(await p.js(count, ".op-reeds i.done"), 3);
  assert.equal(await p.js(() => document.querySelector(".op-strip").dataset.kept), "1", "the strip is the same node from step to step");
  assert.equal(await p.js(text, ".step-pill.live .sp-txt"), "Step 4");

  // Stop is one click, and it is the same stop as Esc.
  await p.click("footer .stop-btn");
  await p.wait("Stop to reach Rust", () => window.__harness.calls.some((c) => c.cmd === "overlay_action" && c.args.action === "stop"));

  // The run ends: the strip goes, app control's row comes back with what it did, and the card
  // is an answer again with its follow-up hairline.
  await p.js(async () => {
    const e = (x) => window.__harness.emit("vellum://assistant", x);
    await e({ kind: "operate", id: "t2", app: "Microsoft Teams", step: 5, max: 22, act: "", label: "Done", state: "done" });
    await e({ kind: "tool", id: "t2", label: "Told Maya in Microsoft Teams", state: "ok" });
    await e({ kind: "delta", text: "I told Maya you're running ten minutes late." });
    await e({ kind: "done" });
  });
  await p.wait("the strip to leave", () => !document.querySelector(".op-strip"));
  assert.deepEqual(await p.js(() => [...document.querySelectorAll(".tools-pills:not(.mem) li .tool-lbl")].map((x) => x.textContent.trim())), ["Opened Microsoft Teams", "Told Maya in Microsoft Teams"]);
  assert.equal(await p.js(text, ".answer header .title"), "Vellum");
  assert.equal(await p.js(count, ".step-pill.live, .step-pill.held"), 0);
  assert.equal(await p.js(text, ".step-pill .sp-txt"), "2 steps");
  assert.equal(await p.js(count, "footer .stop-btn"), 0);
  assert.equal(await p.js(count, "footer .foot-actions .copy-btn"), 1);
  assert.equal(await p.js(count, "footer .thread-life"), 1, "the follow-up hairline still starts when the answer is done");
  await p.close();

  // A turn that was stopped without a last word from the run leaves no strip saying "Working".
  const cut = await b.open(`${H}?overlay=operate&stage=reading`, { width: 560, height: 460 });
  await cut.wait("the strip while the app is read", () => document.querySelector(".op-strip .op-word")?.textContent.trim() === "Reading");
  assert.equal(await cut.js(text, ".op-strip .op-lbl"), "Reading Microsoft Teams");
  await cut.js(() => window.__harness.emit("vellum://assistant", { kind: "done" }));
  await cut.wait("the strip to leave with the turn", () => !document.querySelector(".op-strip"));
  await cut.close();

  // Reduced motion: the strip and the reeds are drawn still.
  const calm = await b.open(`${H}?overlay=operate&calm`, { width: 560, height: 460 });
  await calm.wait("the strip", () => !!document.querySelector(".op-strip"));
  for (const sel of [".op-strip", ".op-lbl", ".step-pill.live .sp-reeds i"]) assert.equal((await calm.js(paint, sel)).animation, "none", `${sel} does not move under reduced motion`);
  await calm.close();
});

check(28, "a step held for a yes is amber and still, and Confirm or Cancel answers it", async (b) => {
  const p = await b.open(`${H}?overlay=operate-confirm`, { width: 560, height: 460 });
  await p.wait("the held strip", () => !!document.querySelector(".card.answer .op-strip.held"));
  assert.equal(await p.js(text, ".op-strip .op-word"), "Waiting for your yes");
  assert.equal(await p.js(text, ".op-strip .op-lbl"), "Next: pressing Enter", "a step that has not been done is not said to be happening");
  assert.equal(await p.js(text, ".op-strip .op-num"), "Step 4");
  assert.equal(await p.js(text, ".answer header .title"), "Confirm to continue");
  assert.equal(await p.js(text, ".step-pill.held .sp-txt"), "Step 4");
  assert.equal(await p.js(count, ".step-pill.live"), 0);
  // Amber, and nothing moving: it is waiting, not working. (The notch pill's colour arrives over
  // its 220 ms transition.)
  const colours = () => [".op-strip.held .op-word", ".op-strip.held .op-ico", ".step-pill.held .sp-txt b"].map((s) => getComputedStyle(document.querySelector(s)).color);
  await p.wait("the amber to settle", () => getComputedStyle(document.querySelector(".step-pill.held .sp-txt b")).color === "rgb(240, 180, 76)");
  assert.deepEqual(await p.js(colours), ["rgb(246, 207, 132)", "rgb(240, 180, 76)", "rgb(240, 180, 76)"]);
  assert.equal((await p.js(paint, ".step-pill.held .sp-reeds i")).animation, "none");
  assert.equal(await p.js(() => getComputedStyle(document.querySelector(".op-reeds i.now")).backgroundColor), "rgb(240, 180, 76)");
  assert.equal(await p.js(count, "footer .stop-btn, footer .work-status"), 0);
  assert.equal(await p.js(text, "footer.confirming .confirm-pill"), "Confirm");
  assert.equal(await p.js(text, "footer.confirming .cancel-pill"), "Cancel");
  assert.equal(await p.js(text, ".thread .a"), "Should I press Enter in Microsoft Teams? That sends it.");

  // Confirm sends the yes as a new question, which is what lets the step through.
  await p.click("footer .confirm-pill");
  await p.wait("the yes", () => window.__harness.calls.some((c) => c.cmd === "ask_text" && c.args.question === "Yes, go ahead."));
  // The run carries on in the next turn: the old question is settled, the new strip is live.
  await p.js(async () => {
    const e = (x) => window.__harness.emit("vellum://assistant", x);
    await e({ kind: "start", question: "Yes, go ahead.", reminder: false, newThread: false });
    await e({ kind: "tool", id: "t3", label: "Pressing Enter…", state: "running" });
    await e({ kind: "operate", id: "t3", app: "Microsoft Teams", step: 4, max: 22, act: "key", label: "Pressing Enter", state: "acting" });
  });
  await p.wait("the run to carry on", () => document.querySelectorAll(".op-strip").length === 1 && !document.querySelector(".op-strip.held"));
  assert.equal(await p.js(text, ".op-strip .op-lbl"), "Pressing Enter");
  assert.equal(await p.js(text, ".turn.past .tools-pills li.asked .tool-lbl"), "Asked first");
  assert.equal(await p.js(count, "footer.confirming"), 0);
  assert.equal(await p.js(text, "footer .stop-btn"), "Stop");
  await p.close();

  const no = await b.open(`${H}?overlay=operate-confirm`, { width: 560, height: 460 });
  await no.click("footer .cancel-pill");
  await no.wait("the no", () => window.__harness.calls.some((c) => c.cmd === "ask_text" && c.args.question === "No, cancel that."));
  assert.equal(await no.js(() => window.__harness.calls.filter((c) => c.cmd === "ask_text").length), 1);
  await no.close();
});

check(28, "the screen cue is drawn on the control, its pill never covers it, and the layer costs nothing at rest", async (b) => {
  const size = { width: 900, height: 600 };
  // At rest the page holds no canvas memory and asks for no frames.
  const idle = await b.open(`${H}?ink=idle`, size);
  await idle.wait("the canvas to be given back", () => document.getElementById("ink").width === 0 && document.getElementById("ink").height === 0);
  const before = await idle.js(frames);
  await sleep(400);
  assert.equal(await idle.js(frames), before, "no frames at rest");

  // Where the pill goes, as arithmetic: whole on the display and clear of the control.
  const bad = await idle.js(() => {
    const { placePill, dockPill, meets, cueShape, keycaps, timesOf, glide } = window.__harness.inkcue;
    const screen = { w: 900, h: 600 };
    const pill = { w: 210, h: 28 };
    const out = [];
    const sides = {};
    for (let x = -40; x <= 900; x += 47)
      for (let y = -30; y <= 600; y += 31)
        for (const [w, h] of [[14, 14], [120, 30], [400, 200], [60, 560], [860, 40]]) {
          const target = { x, y, w, h };
          const at = placePill(target, pill, screen, 8, 8);
          sides[at.side] = (sides[at.side] ?? 0) + 1;
          const box = { x: at.x, y: at.y, ...pill };
          if (box.x < 8 || box.y < 8 || box.x + box.w > 892 || box.y + box.h > 592) out.push(["off the display", target, at]);
          if (at.side !== "inside" && meets(box, target)) out.push(["over the control", target, at]);
        }
    const eq = (a, b, what) => JSON.stringify(a) === JSON.stringify(b) || out.push([what, a, b]);
    // Above by default; below when the control is at the top; beside a tall one; inside only
    // when the control leaves no room at all.
    eq(placePill({ x: 300, y: 300, w: 120, h: 30 }, pill, screen, 8, 8), { x: 300, y: 264, side: "above" }, "above");
    eq(placePill({ x: 2, y: 2, w: 40, h: 20 }, pill, screen, 8, 8), { x: 8, y: 30, side: "below" }, "below a control in the corner");
    eq(placePill({ x: 860, y: 570, w: 36, h: 26 }, pill, screen, 8, 8), { x: 682, y: 534, side: "above" }, "kept on the display at the right edge");
    eq(placePill({ x: 20, y: 4, w: 300, h: 590 }, pill, screen, 8, 8).side, "right", "right of a tall control");
    eq(placePill({ x: 600, y: 4, w: 296, h: 590 }, pill, screen, 8, 8).side, "left", "left of a tall control at the right edge");
    eq(placePill({ x: 0, y: 0, w: 900, h: 600 }, pill, screen, 8, 8).side, "inside", "inside a control that fills the display");
    if (!["above", "below", "right", "left"].every((s) => sides[s] > 0)) out.push(["sides used", sides]);
    // A step about the window: the pill at the window's foot, whole on the display even when
    // the window is not.
    eq(dockPill({ x: 100, y: 100, w: 600, h: 400 }, pill, screen, 26, 8), { x: 295, y: 446 }, "docked at the foot");
    eq(dockPill({ x: 500, y: 300, w: 900, h: 700 }, pill, screen, 26, 8), { x: 682, y: 564 }, "docked on the display");
    const win = { x: 60, y: 50, w: 780, h: 500 };
    eq(cueShape("click", { x: 200, y: 200, w: 80, h: 30 }, win), "frame", "a control is framed");
    eq(cueShape("click", { ...win }, win), "brackets", "the window itself is bracketed");
    eq(cueShape("key", { ...win }, win), "brackets", "keys are the window's");
    eq(cueShape("confirm", { ...win }, win), "frame", "a held step is always framed");
    eq(keycaps("Ctrl+K Ctrl+S"), [["Ctrl", "K"], ["Ctrl", "S"]], "keycaps");
    eq(keycaps("Ctrl++"), [["Ctrl", "+"]], "a plus that is the key");
    eq(keycaps("Shift+F10"), [["Shift", "F10"]], "one combination");
    eq([timesOf("Pressing Down × 5"), timesOf("Pressing Enter")], [5, 1], "times");
    let peak = 0;
    for (let i = 0; i <= 100; i++) peak = Math.max(peak, glide(i / 100));
    if (Math.abs(glide(0)) > 1e-9 || Math.abs(glide(1) - 1) > 1e-9 || peak <= 1 || peak > 1.12) out.push(["glide", glide(0), glide(1), peak]);
    return out.slice(0, 6);
  });
  assert.deepEqual(bad, [], "pill placement");
  await idle.close();

  // A click on a control at 240,220 (180 by 36): the frame, the point where the pointer lands,
  // and the pill above it with the step's number in the main colour.
  const p = await b.open(`${H}?ink=click&x=240&y=220&w=180&h=36`, size);
  await p.wait("the step badge", (x, y) => {
    const cv = document.getElementById("ink");
    if (!cv.width) return false;
    const d = cv.getContext("2d").getImageData(x, y, 1, 1).data;
    return d[3] > 230 && d[2] > 180 && d[0] < 180;
  }, 241, 192);
  // The font's arrival redraws the layer once; measure after it.
  await p.js(() => document.fonts.ready.then(() => true));
  await sleep(260);
  const edge = await p.js(inkPixel, 236, 238);
  assert.ok(edge[3] > 200, `the frame's left edge is drawn (${edge})`);
  const point = await p.js(inkPixel, 330, 238);
  assert.ok(point[0] > 235 && point[1] > 235 && point[2] > 235 && point[3] > 235, `a pearl point where the pointer lands (${point})`);
  const plate = await p.js(inkPixel, 300, 181);
  assert.ok(plate[3] > 230 && plate[0] < 40 && plate[1] < 40 && plate[2] < 45, `the pill is a dark plate (${plate})`);
  const inside = await p.js(inkPixel, 270, 238);
  assert.ok(inside[3] < 40, `the control itself stays readable under a faint wash (${inside})`);
  // It has arrived: it stands as drawn, with no frames, until its fade.
  const standing = await p.js(frames);
  await sleep(500);
  assert.equal(await p.js(frames), standing, "no frames while a cue stands");
  assert.ok((await p.js(inkPixel, 236, 238))[3] > 200, "and it is still up");
  // Then it fades and the canvas is given back.
  await p.wait("the canvas to be given back after the cue", () => document.getElementById("ink").width === 0 && document.getElementById("ink").height === 0);
  const after = await p.js(frames);
  await sleep(300);
  assert.equal(await p.js(frames), after, "no frames once it has gone");

  // A finished run: the frame leaves and "Done" stands where the pill was, then nothing.
  await p.js((cue) => window.__harness.emit("vellum://ink", cue), { kind: "focus", act: "click", x: 240, y: 220, w: 180, h: 36, px: 330, py: 238, label: "Clicking “Send”", step: 3, hold: false, win: [60, 50, 780, 500] });
  await p.wait("the cue again", (x, y) => (document.getElementById("ink").width ? document.getElementById("ink").getContext("2d").getImageData(x, y, 1, 1).data[3] > 200 : false), 236, 238);
  await p.js(() => window.__harness.emit("vellum://ink", { kind: "focus-end", ok: true }));
  await p.wait("the frame to leave while Done stands", () => {
    const cv = document.getElementById("ink");
    if (!cv.width) return false;
    const g = cv.getContext("2d");
    return g.getImageData(236, 238, 1, 1).data[3] === 0 && g.getImageData(238, 181, 1, 1).data[3] > 230;
  });
  await p.wait("the canvas to be given back after Done", () => document.getElementById("ink").width === 0);
  await p.close();

  // A control in the corner of the display: the pill goes below it, never over it.
  const corner = await b.open(`${H}?ink=hover&x=2&y=2&w=40&h=20`, size);
  await corner.wait("the corner cue's pill", () => {
    const cv = document.getElementById("ink");
    return cv.width ? cv.getContext("2d").getImageData(60, 53, 1, 1).data[3] > 230 : false;
  });
  const covered = await corner.js(() => {
    const d = document.getElementById("ink").getContext("2d").getImageData(2, 2, 40, 20).data;
    let n = 0;
    for (let i = 0; i < d.length; i += 4) if (d[i + 3] > 200 && d[i] < 40 && d[i + 1] < 40 && d[i + 2] < 45) n++;
    return n;
  });
  assert.equal(covered, 0, "no part of the dark pill lies over a small control");
  await corner.close();

  // Held for a yes: amber, drawn once, kept up with no frames until it is let go.
  const held = await b.open(`${H}?ink=confirm&x=240&y=220&w=180&h=36`, size);
  await held.wait("the amber frame", () => {
    const cv = document.getElementById("ink");
    if (!cv.width) return false;
    const d = cv.getContext("2d").getImageData(330, 216, 1, 1).data;
    return d[3] > 230 && d[0] > 200 && d[1] > 150 && d[2] < 170;
  });
  await held.js(() => document.fonts.ready.then(() => true));
  await sleep(320);
  const holding = await held.js(frames);
  await sleep(2300);
  assert.equal(await held.js(frames), holding, "a held cue asks for no frames");
  const still = await held.js(inkPixel, 330, 216);
  assert.ok(still && still[3] > 230 && still[0] > 200 && still[2] < 170, `and stays up in amber past a cue's usual time (${still})`);
  await held.js(() => window.__harness.emit("vellum://ink", { kind: "focus-end", ok: false }));
  await held.wait("the canvas to be given back once it is let go", () => document.getElementById("ink").width === 0);
  await held.close();

  // Reduced motion: no pulse; a still ring marks the click instead.
  const calm = await b.open(`${H}?ink=click&x=240&y=220&w=180&h=36&calm`, size);
  await calm.wait("the still ring", () => {
    const cv = document.getElementById("ink");
    return cv.width ? cv.getContext("2d").getImageData(319, 238, 1, 1).data[3] > 200 : false;
  });
  // A pulse would have passed this spot and gone; the ring stays while the cue stands.
  await sleep(450);
  assert.ok((await calm.js(inkPixel, 319, 238))[3] > 200, "the ring stands, it does not pulse");
  await calm.close();
});

// ---------------------------------------------------------------- run
const want = process.argv.slice(2).map(Number);
const todo = checks.filter((c) => !want.length || want.includes(c.n));
const browser = await start();
let failed = 0;
try {
  // The first page load can make Vite re-bundle a dependency and reload; let that happen here.
  await (await browser.open(`${H}?demo&calm#home`)).close();
  for (const c of todo) {
    const t0 = Date.now();
    try {
      const note = await c.fn(browser);
      console.log(`PASS  ${String(c.n).padStart(2)}  ${c.name}  (${Date.now() - t0} ms)${note ? `\n        note: ${note}` : ""}`);
    } catch (e) {
      failed++;
      console.log(`FAIL  ${String(c.n).padStart(2)}  ${c.name}\n        ${String(e.message).split("\n").join("\n        ")}`);
    }
  }
} finally {
  await browser.stop();
}
console.log(`\n${todo.length - failed} of ${todo.length} checks pass`);
process.exit(failed ? 1 : 0);
