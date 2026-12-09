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
