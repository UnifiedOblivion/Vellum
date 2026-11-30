//! The assistant's note tools: take a note (or add to one by title), find, read, change and
//! delete notes. Notes live in assistant.db (recall.rs) and on the Notes page; every change made
//! here is announced to the main window as `vellum://notes` with the note's id.

use crate::recall::Recall;
use crate::tools::ToolOutput;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

const NAMES: [&str; 5] = ["take_note", "find_notes", "read_note", "update_note", "delete_note"];
/// A note read back to the model is cut here; research reports can be long.
const READ_MAX_CHARS: usize = 8000;

pub fn is_tool(name: &str) -> bool {
    NAMES.contains(&name)
}

pub fn schemas() -> Vec<Value> {
    let f = |name: &str, desc: &str, params: Value| json!({ "type": "function", "function": { "name": name, "description": desc, "parameters": params } });
    let id = json!({ "type": "integer" });
    vec![
        f(
            "take_note",
            "Save something the user wants kept as a note. With a title that matches an existing note, the text is added to it (\"add milk to my grocery list\": title Grocery, text milk).",
            json!({ "type": "object", "properties": {
                "text": { "type": "string", "description": "The note, or the line to add, in the user's words" },
                "title": { "type": "string", "description": "A short title; make one up for a new note if the user gave none" }
            }, "required": ["text"] }),
        ),
        f(
            "find_notes",
            "Search the user's notes by words in the title or body. Returns ids, titles and snippets; an empty query lists the latest.",
            json!({ "type": "object", "properties": { "query": { "type": "string" } } }),
        ),
        f("read_note", "Read a whole note by id (from find_notes).", json!({ "type": "object", "properties": { "id": id }, "required": ["id"] })),
        f(
            "update_note",
            "Replace a note's title and/or body. Read it first and send the complete new body.",
            json!({ "type": "object", "properties": { "id": id, "title": { "type": "string" }, "body": { "type": "string" } }, "required": ["id"] }),
        ),
        f(
            "delete_note",
            "Delete a note by id. Needs confirmed=true, which you may set only after the user has said yes to the question this tool returns.",
            json!({ "type": "object", "properties": { "id": id, "confirmed": { "type": "boolean", "description": "True only after the user explicitly confirmed." } }, "required": ["id"] }),
        ),
    ]
}

fn changed(app: &AppHandle, id: i64) {
    let _ = app.emit_to("main", "vellum://notes", id);
}

/// A title for a note the model didn't name: its first words.
fn title_from(text: &str) -> String {
    let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let first = first.trim_start_matches(['#', '-', '*', '•', ' ']);
    let words: Vec<&str> = first.split_whitespace().collect();
    let mut t = words.iter().take(6).copied().collect::<Vec<_>>().join(" ");
    t = t.trim_end_matches(['.', ',', ';', ':', '!', '?']).to_string();
    if words.len() > 6 {
        t.push('…');
    }
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => "Note".into(),
    }
}

fn str_arg<'a>(args: &'a Value, k: &str) -> Option<&'a str> {
    args[k].as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn id_arg(args: &Value) -> Option<i64> {
    match &args["id"] {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

pub fn run(app: &AppHandle, recall: &Recall, name: &str, args: &Value) -> ToolOutput {
    let out = run_inner(recall, name, args);
    if let Some(id) = out.1 {
        changed(app, id);
    }
    out.0
}

/// The tool's result, and the id of a note it changed (to tell the Notes page).
fn run_inner(recall: &Recall, name: &str, args: &Value) -> (ToolOutput, Option<i64>) {
    let fail = |m: &str| (ToolOutput { content: m.to_string(), summary: String::new(), ok: false }, None);
    let done = |content: String, summary: String, id: Option<i64>| (ToolOutput { content, summary, ok: true }, id);
    match name {
        "take_note" => {
            let Some(text) = str_arg(args, "text") else { return fail("text is empty: ask what to write down") };
            if let Some(title) = str_arg(args, "title") {
                if let Some(n) = recall.find_note_by_title(title) {
                    return if recall.append_note(n.id, text) {
                        done(format!("added to note {} \"{}\"", n.id, n.title), format!("Added to {}", n.title), Some(n.id))
                    } else {
                        fail("could not add to that note")
                    };
                }
            }
            let title = str_arg(args, "title").map(str::to_string).unwrap_or_else(|| title_from(text));
            let id = recall.add_note(&title, text, "note", "");
            done(format!("saved as note {id} \"{title}\""), format!("Noted · {title}"), Some(id))
        }
        "find_notes" => {
            let q = str_arg(args, "query").unwrap_or_default();
            let hits = recall.notes(q, 8);
            if hits.is_empty() {
                return done(if q.is_empty() { "the user has no notes".into() } else { format!("no notes match \"{q}\"") }, "No notes found".into(), None);
            }
            let list: Vec<Value> = hits.iter().map(|h| json!({ "id": h.id, "title": h.title, "snippet": h.snippet, "kind": h.kind, "updated": h.updated })).collect();
            let n = hits.len();
            done(Value::Array(list).to_string(), format!("Found {n} note{}", if n == 1 { "" } else { "s" }), None)
        }
        "read_note" => {
            let Some(n) = id_arg(args).and_then(|id| recall.note(id)) else { return fail("no note with that id; use find_notes") };
            let mut body = n.body.clone();
            if let Some((i, _)) = body.char_indices().nth(READ_MAX_CHARS) {
                body.truncate(i);
                body.push_str("\n…(cut here; the rest is on the Notes page)");
            }
            done(json!({ "id": n.id, "title": n.title, "kind": n.kind, "updated": n.updated, "body": body }).to_string(), format!("Read {}", n.title), None)
        }
        "update_note" => {
            let Some(n) = id_arg(args).and_then(|id| recall.note(id)) else { return fail("no note with that id; use find_notes") };
            let title = args["title"].as_str();
            let body = args["body"].as_str();
            if title.is_none() && body.is_none() {
                return fail("give a new title or body");
            }
            if title.is_some_and(|t| t.trim().is_empty()) {
                return fail("the title can't be empty");
            }
            if recall.update_note(n.id, title, body) {
                let t = title.map(str::trim).unwrap_or(&n.title).to_string();
                done(format!("note {} updated", n.id), format!("Updated {t}"), Some(n.id))
            } else {
                fail("could not update the note")
            }
        }
        "delete_note" => {
            let Some(n) = id_arg(args).and_then(|id| recall.note(id)) else { return fail("no note with that id; use find_notes") };
            // A real boolean only: the assistant's gate decides it and writes it back as one.
            if !args["confirmed"].as_bool().unwrap_or(false) {
                let what = if n.title.is_empty() { "this note".to_string() } else { format!("the note \"{}\"", n.title) };
                return fail(&format!("needs_confirmation: Delete {what}?"));
            }
            if recall.delete_note(n.id) {
                done(format!("note {} deleted", n.id), format!("Deleted {}", n.title), Some(n.id))
            } else {
                fail("could not delete the note")
            }
        }
        _ => fail("not a note tool"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_note_starts_or_adds_by_title() {
        let r = Recall::memory();
        let (out, id) = run_inner(&r, "take_note", &json!({ "text": "- eggs", "title": "Groceries" }));
        assert!(out.ok, "{}", out.content);
        let g = id.unwrap();
        // "add milk to my grocery list"
        let (out, id) = run_inner(&r, "take_note", &json!({ "text": "milk", "title": "grocery" }));
        assert!(out.ok && out.content.starts_with("added to note"), "{}", out.content);
        assert_eq!(id, Some(g));
        assert_eq!(r.note(g).unwrap().body, "- eggs\n- milk");
        // No title: one is made from the words.
        let (out, id) = run_inner(&r, "take_note", &json!({ "text": "call the plumber about the leak under the sink tomorrow" }));
        assert!(out.ok);
        assert_eq!(r.note(id.unwrap()).unwrap().title, "Call the plumber about the leak…");
        assert!(!run_inner(&r, "take_note", &json!({ "text": "  " })).0.ok);
    }

    #[test]
    fn find_read_update() {
        let r = Recall::memory();
        let id = r.add_note("Wi-Fi", "Password is on the router.", "note", "");
        let (out, _) = run_inner(&r, "find_notes", &json!({ "query": "router" }));
        let list: Value = serde_json::from_str(&out.content).unwrap();
        assert_eq!(list[0]["id"], id);
        let (out, _) = run_inner(&r, "read_note", &json!({ "id": id.to_string() }));
        assert!(out.content.contains("Password is on the router."));
        assert!(!run_inner(&r, "read_note", &json!({ "id": 999 })).0.ok);
        let (out, changed) = run_inner(&r, "update_note", &json!({ "id": id, "body": "Password: hunter2" }));
        assert!(out.ok);
        assert_eq!(changed, Some(id));
        assert_eq!(r.note(id).unwrap().body, "Password: hunter2");
        assert!(!run_inner(&r, "update_note", &json!({ "id": id })).0.ok);
        assert!(!run_inner(&r, "update_note", &json!({ "id": id, "title": " " })).0.ok);
        let (out, _) = run_inner(&r, "find_notes", &json!({ "query": "nothing here" }));
        assert!(out.ok && out.content.starts_with("no notes match"));
    }

    #[test]
    fn delete_asks_first() {
        let r = Recall::memory();
        let id = r.add_note("Old list", "x", "note", "");
        for args in [json!({ "id": id }), json!({ "id": id, "confirmed": false }), json!({ "id": id, "confirmed": "true" })] {
            let (out, changed) = run_inner(&r, "delete_note", &args);
            assert!(!out.ok && out.content == "needs_confirmation: Delete the note \"Old list\"?", "{}", out.content);
            assert!(changed.is_none());
        }
        assert!(r.note(id).is_some());
        let (out, _) = run_inner(&r, "delete_note", &json!({ "id": id, "confirmed": true }));
        assert!(out.ok);
        assert!(r.note(id).is_none());
    }

    #[test]
    fn titles_from_text() {
        assert_eq!(title_from("buy a new bike helmet."), "Buy a new bike helmet");
        assert_eq!(title_from("\n# Trip ideas\n- Lisbon"), "Trip ideas");
        assert_eq!(title_from(""), "Note");
    }
}
