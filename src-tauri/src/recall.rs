//! What the assistant keeps between conversations: facts you asked it to remember, reminders and
//! alarms, and notes. All of it stays on this PC in `assistant.db`, and all of it is listed (and
//! editable) in the app.

use crate::schedule::Repeat;
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

pub struct Recall {
    conn: Mutex<Connection>,
    /// Notes are searched with SQLite FTS5 when the build has it, with LIKE otherwise.
    fts: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    pub id: i64,
    pub text: String,
    pub created: String,
    /// Locked facts are never pruned or changed automatically.
    pub locked: bool,
    /// Picked up from a conversation by the curator, rather than told or typed in.
    pub learned: bool,
    /// Category tag ("person", "place", "work", "routine", "tool", "preference", or "").
    pub kind: String,
    /// Origin ("", "ask", or "dictation").
    pub source: String,
    /// How many times later conversations confirmed or relied on this fact.
    pub uses: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub id: i64,
    /// Local time, "YYYY-MM-DDTHH:MM:SS". For a series, the next occurrence.
    pub due: String,
    pub text: String,
    /// A countdown ("10 minute timer") rather than a reminder at a time of day.
    pub timer: bool,
    /// The repeat rule (schedule.rs): "", "daily", "weekdays", "weekends", "weekly:mon,wed", "every:30m".
    pub repeat: String,
    /// "reminder" (a spoken card) or "alarm" (rings until dismissed).
    pub kind: String,
    /// A paused series keeps its rule but doesn't go off.
    pub paused: bool,
    /// The last occurrence that went by while the PC was off or asleep, local time; empty if none.
    pub missed: String,
    /// A one-off that has gone off (or was missed).
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: i64,
    pub title: String,
    pub body: String,
    /// "note", or "research" for a saved research report.
    pub kind: String,
    pub created: String,
    pub updated: String,
    pub pinned: bool,
    /// JSON list of sources for a research note; empty otherwise.
    pub sources: String,
}

/// A note in a list or search result: its title and a short piece of the body.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NoteHit {
    pub id: i64,
    pub title: String,
    pub snippet: String,
    pub kind: String,
    pub created: String,
    pub updated: String,
    pub pinned: bool,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS facts (id INTEGER PRIMARY KEY, text TEXT NOT NULL, created TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS reminders (id INTEGER PRIMARY KEY, due TEXT NOT NULL, text TEXT NOT NULL, timer INTEGER NOT NULL DEFAULT 0, done INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS notes (id INTEGER PRIMARY KEY, title TEXT NOT NULL DEFAULT '', body TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL DEFAULT 'note', created TEXT NOT NULL, updated TEXT NOT NULL, pinned INTEGER NOT NULL DEFAULT 0, sources TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS note_ids (k INTEGER PRIMARY KEY CHECK (k = 0), hi INTEGER NOT NULL);
CREATE TRIGGER IF NOT EXISTS notes_ids_ad AFTER DELETE ON notes BEGIN
  INSERT OR REPLACE INTO note_ids (k, hi) VALUES (0, MAX(old.id, COALESCE((SELECT hi FROM note_ids WHERE k = 0), 0)));
END;
";

/// The id a new note takes: one above every note there is and every note there ever was.
///
/// `notes.id` is a plain rowid, and SQLite hands the highest deleted rowid out again. A delete
/// that is waiting on its Undo names a note by id, so a reused id could send it to a note made
/// since. `note_ids` keeps the highest id ever deleted (one row, kept by the trigger above), and
/// every insert goes above it. This adds a table and a trigger to an existing `assistant.db`
/// and changes nothing in `notes`, so an older Vellum still opens the file.
const NEXT_NOTE_ID: &str = "(SELECT MAX(COALESCE((SELECT MAX(id) FROM notes), 0), COALESCE((SELECT hi FROM note_ids WHERE k = 0), 0)) + 1)";

/// Full-text search over notes, kept in step with the table by triggers.
const NOTES_FTS: &str = "
CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(title, body, content='notes', content_rowid='id', tokenize='unicode61 remove_diacritics 2');
CREATE TRIGGER IF NOT EXISTS notes_fts_ai AFTER INSERT ON notes BEGIN
  INSERT INTO notes_fts(rowid, title, body) VALUES (new.id, new.title, new.body);
END;
CREATE TRIGGER IF NOT EXISTS notes_fts_ad AFTER DELETE ON notes BEGIN
  INSERT INTO notes_fts(notes_fts, rowid, title, body) VALUES ('delete', old.id, old.title, old.body);
END;
CREATE TRIGGER IF NOT EXISTS notes_fts_au AFTER UPDATE OF title, body ON notes BEGIN
  INSERT INTO notes_fts(notes_fts, rowid, title, body) VALUES ('delete', old.id, old.title, old.body);
  INSERT INTO notes_fts(rowid, title, body) VALUES (new.id, new.title, new.body);
END;
";

const MAX_FACTS: usize = 200;
/// Facts the curator learned (not told, not locked) are let go after this long without being
/// confirmed or changed, so passing details don't pile up.
pub const LEARNED_KEEP_DAYS: i64 = 180;
/// Missed one-off reminders stay in the list this long, so you can see what you slept through.
const MISSED_SHOWN_DAYS: i64 = 7;

fn columns(c: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    Ok(c.prepare(&format!("PRAGMA table_info({table})"))?.query_map([], |r| r.get::<_, String>(1))?.filter_map(Result::ok).collect())
}

/// Columns added after the first release; ALTER TABLE adds them to an older assistant.db.
fn migrate(c: &Connection) -> rusqlite::Result<()> {
    for (table, adds) in [
        (
            "facts",
            &[
                ("locked", "ALTER TABLE facts ADD COLUMN locked INTEGER NOT NULL DEFAULT 0"),
                ("learned", "ALTER TABLE facts ADD COLUMN learned INTEGER NOT NULL DEFAULT 0"),
                ("touched", "ALTER TABLE facts ADD COLUMN touched TEXT"),
                ("kind", "ALTER TABLE facts ADD COLUMN kind TEXT NOT NULL DEFAULT ''"),
                ("source", "ALTER TABLE facts ADD COLUMN source TEXT NOT NULL DEFAULT ''"),
                ("uses", "ALTER TABLE facts ADD COLUMN uses INTEGER NOT NULL DEFAULT 0"),
            ][..],
        ),
        (
            "reminders",
            &[
                ("repeat", "ALTER TABLE reminders ADD COLUMN repeat TEXT NOT NULL DEFAULT ''"),
                ("kind", "ALTER TABLE reminders ADD COLUMN kind TEXT NOT NULL DEFAULT 'reminder'"),
                ("paused", "ALTER TABLE reminders ADD COLUMN paused INTEGER NOT NULL DEFAULT 0"),
                ("missed", "ALTER TABLE reminders ADD COLUMN missed TEXT NOT NULL DEFAULT ''"),
            ][..],
        ),
    ] {
        let cols = columns(c, table)?;
        for (name, ddl) in adds {
            if !cols.iter().any(|c| c == name) {
                c.execute(ddl, [])?;
            }
        }
    }
    Ok(())
}

/// Set up notes search; false when this SQLite has no FTS5 (search falls back to LIKE).
fn setup_fts(c: &Connection) -> bool {
    let existed = c.query_row("SELECT 1 FROM sqlite_master WHERE name = 'notes_fts'", [], |_| Ok(())).optional().ok().flatten().is_some();
    if let Err(e) = c.execute_batch(NOTES_FTS) {
        log::warn!("notes search without FTS5: {e}");
        return false;
    }
    if !existed {
        // Notes written before the index existed.
        let _ = c.execute("INSERT INTO notes_fts(notes_fts) VALUES ('rebuild')", []);
    }
    true
}

const REMINDER_COLS: &str = "id, due, text, timer, repeat, kind, paused, missed, done";

fn fact_row(r: &rusqlite::Row) -> rusqlite::Result<Fact> {
    Ok(Fact {
        id: r.get(0)?,
        text: r.get(1)?,
        created: r.get(2)?,
        locked: r.get::<_, i64>(3)? != 0,
        learned: r.get::<_, i64>(4)? != 0,
        kind: r.get(5)?,
        source: r.get(6)?,
        uses: r.get(7)?,
    })
}

fn reminder_row(r: &rusqlite::Row) -> rusqlite::Result<Reminder> {
    Ok(Reminder {
        id: r.get(0)?,
        due: r.get(1)?,
        text: r.get(2)?,
        timer: r.get::<_, i64>(3)? != 0,
        repeat: r.get(4)?,
        kind: r.get(5)?,
        paused: r.get::<_, i64>(6)? != 0,
        missed: r.get(7)?,
        done: r.get::<_, i64>(8)? != 0,
    })
}

const NOTE_COLS: &str = "id, title, body, kind, created, updated, pinned, sources";

fn note_row(r: &rusqlite::Row) -> rusqlite::Result<Note> {
    Ok(Note {
        id: r.get(0)?,
        title: r.get(1)?,
        body: r.get(2)?,
        kind: r.get(3)?,
        created: r.get(4)?,
        updated: r.get(5)?,
        pinned: r.get::<_, i64>(6)? != 0,
        sources: r.get(7)?,
    })
}

impl Recall {
    pub fn open(path: &std::path::Path) -> anyhow::Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "busy_timeout", 3000)?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.pragma_update(None, "cache_size", -1000)?;
        conn.execute_batch(SCHEMA)?;
        migrate(&conn)?;
        let fts = setup_fts(&conn);
        Ok(Self { conn: Mutex::new(conn), fts })
    }

    pub fn memory() -> Self {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        migrate(&conn).unwrap();
        let fts = setup_fts(&conn);
        Self { conn: Mutex::new(conn), fts }
    }

    pub fn facts(&self) -> Vec<Fact> {
        let c = self.conn.lock();
        let mut st = c.prepare("SELECT id, text, created, locked, learned, kind, source, uses FROM facts ORDER BY id").unwrap();
        st.query_map([], fact_row).unwrap().filter_map(Result::ok).collect()
    }

    #[cfg(test)]
    pub fn fact(&self, id: i64) -> Option<Fact> {
        let c = self.conn.lock();
        c.query_row("SELECT id, text, created, locked, learned, kind, source, uses FROM facts WHERE id = ?1", [id], fact_row)
            .optional()
            .ok()
            .flatten()
    }

    /// Facts selected for the assistant's system prompt, up to `limit` lines:
    /// locked facts first (up to half the budget), then standing preferences, then most recently
    /// confirmed/touched facts. Keeps core facts visible even past 60+ stored memories.
    pub fn facts_for_prompt(&self, limit: usize) -> Vec<Fact> {
        if limit == 0 {
            return vec![];
        }
        let c = self.conn.lock();
        let locked_cap = (limit / 2).max(1);
        let mut out: Vec<Fact> = Vec::with_capacity(limit);
        let mut seen = std::collections::HashSet::with_capacity(limit);
        let mut push_query = |sql: &str, cap: usize| {
            if out.len() >= limit || cap == 0 {
                return;
            }
            if let Ok(mut st) = c.prepare(sql) {
                if let Ok(rows) = st.query_map([cap as i64], fact_row) {
                    for f in rows.filter_map(Result::ok) {
                        if out.len() >= limit {
                            break;
                        }
                        if seen.insert(f.id) {
                            out.push(f);
                        }
                    }
                }
            }
        };
        push_query(
            "SELECT id, text, created, locked, learned, kind, source, uses FROM facts
             WHERE locked = 1 ORDER BY COALESCE(touched, created) DESC, id DESC LIMIT ?1",
            locked_cap,
        );
        push_query(
            "SELECT id, text, created, locked, learned, kind, source, uses FROM facts
             WHERE kind = 'preference' ORDER BY COALESCE(touched, created) DESC, uses DESC, id DESC LIMIT ?1",
            limit,
        );
        push_query(
            "SELECT id, text, created, locked, learned, kind, source, uses FROM facts
             ORDER BY COALESCE(touched, created) DESC, uses DESC, id DESC LIMIT ?1",
            limit,
        );
        out
    }

    /// Store a fact the user told or typed; an identical one is not stored twice. Returns its id,
    /// or `None` when the text is empty or all 200 slots are occupied by typed/locked facts.
    pub fn remember(&self, text: &str) -> Option<i64> {
        self.insert_with(text, false, "", "")
    }

    /// Store a fact the curator picked up from a conversation.
    #[cfg(test)]
    pub fn learn(&self, text: &str) -> Option<i64> {
        self.insert_with(text, true, "", "ask")
    }

    /// Store a fact picked up automatically with its category (`kind`) and `source` ("ask" or "dictation").
    pub fn learn_with(&self, text: &str, kind: &str, source: &str) -> Option<i64> {
        self.insert_with(text, true, kind, source)
    }

    fn insert_with(&self, text: &str, learned: bool, kind: &str, source: &str) -> Option<i64> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if let Some(f) = self.facts().into_iter().find(|f| f.text.eq_ignore_ascii_case(text)) {
            if !learned && f.learned {
                let _ = self.keep_fact(f.id);
            } else {
                self.touch(f.id);
            }
            return Some(f.id);
        }
        let c = self.conn.lock();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM facts", [], |r| r.get(0)).unwrap_or(0);
        if n as usize >= MAX_FACTS {
            // Only evict learned, unlocked facts (least used, then oldest touched) so typed or
            // locked facts are never silently deleted.
            let evicted = c
                .execute(
                    "DELETE FROM facts WHERE id = (
                        SELECT id FROM facts WHERE learned = 1 AND locked = 0
                        ORDER BY uses ASC, COALESCE(touched, created) ASC, id ASC LIMIT 1
                    )",
                    [],
                )
                .unwrap_or(0);
            if evicted == 0 {
                return None;
            }
        }
        let at = now();
        c.execute(
            "INSERT INTO facts (text, created, learned, touched, kind, source, uses) VALUES (?1, ?2, ?3, ?2, ?4, ?5, 0)",
            params![text, at, learned as i64, kind, source],
        )
        .ok()?;
        Some(c.last_insert_rowid())
    }

    /// Record that a later exchange confirmed or relied on this fact, refreshing its decay window.
    pub fn touch(&self, id: i64) -> bool {
        self.conn
            .lock()
            .execute("UPDATE facts SET touched = ?1, uses = uses + 1 WHERE id = ?2", params![now(), id])
            .map(|n| n > 0)
            .unwrap_or(false)
    }

    /// Promote an automatically learned fact to a saved fact (no longer decays automatically).
    pub fn keep_fact(&self, id: i64) -> bool {
        self.conn
            .lock()
            .execute("UPDATE facts SET learned = 0, touched = ?1 WHERE id = ?2", params![now(), id])
            .map(|n| n > 0)
            .unwrap_or(false)
    }

    #[cfg(test)]
    pub fn update_fact(&self, id: i64, text: &str) -> bool {
        self.conn
            .lock()
            .execute("UPDATE facts SET text = ?1, touched = ?2 WHERE id = ?3", params![text.trim(), now(), id])
            .map(|n| n > 0)
            .unwrap_or(false)
    }

    /// Update a fact from the curator (optionally setting `kind` if non-empty).
    pub fn update_fact_with_kind(&self, id: i64, text: &str, kind: &str) -> bool {
        let c = self.conn.lock();
        if kind.is_empty() {
            c.execute("UPDATE facts SET text = ?1, touched = ?2 WHERE id = ?3", params![text.trim(), now(), id])
        } else {
            c.execute("UPDATE facts SET text = ?1, kind = ?2, touched = ?3 WHERE id = ?4", params![text.trim(), kind, now(), id])
        }
        .map(|n| n > 0)
        .unwrap_or(false)
    }

    /// Manual user edit: saves the new text and promotes a learned fact to Saved.
    pub fn update_fact_manual(&self, id: i64, text: &str) -> bool {
        self.conn
            .lock()
            .execute("UPDATE facts SET text = ?1, learned = 0, touched = ?2 WHERE id = ?3", params![text.trim(), now(), id])
            .map(|n| n > 0)
            .unwrap_or(false)
    }

    /// Restore a previously deleted fact (used by automatic-memory Undo).
    pub fn restore_fact(&self, f: &Fact) -> Option<i64> {
        let c = self.conn.lock();
        c.execute(
            "INSERT INTO facts (text, created, locked, learned, touched, kind, source, uses) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![f.text, f.created, f.locked as i64, f.learned as i64, now(), f.kind, f.source, f.uses],
        )
        .ok()?;
        Some(c.last_insert_rowid())
    }

    /// Lock or unlock a fact. Locked facts are never pruned or changed by the curator.
    pub fn set_locked(&self, id: i64, locked: bool) -> bool {
        self.conn.lock().execute("UPDATE facts SET locked = ?1 WHERE id = ?2", params![locked as i64, id]).map(|n| n > 0).unwrap_or(false)
    }

    /// Let go of learned, unlocked facts nobody confirmed or changed in `days`. Returns how many.
    pub fn forget_stale(&self, days: i64) -> usize {
        let cutoff = fmt(&(chrono::Local::now().naive_local() - chrono::Duration::days(days)));
        self.conn
            .lock()
            .execute("DELETE FROM facts WHERE learned = 1 AND locked = 0 AND COALESCE(touched, created) < ?1", params![cutoff])
            .unwrap_or(0)
    }

    pub fn forget(&self, id: i64) -> bool {
        self.conn.lock().execute("DELETE FROM facts WHERE id = ?1", params![id]).map(|n| n > 0).unwrap_or(false)
    }

    pub fn forget_all(&self) {
        let _ = self.conn.lock().execute("DELETE FROM facts", []);
    }

    // ---------- reminders, alarms and timers ----------

    pub fn add_reminder(&self, due: &chrono::NaiveDateTime, text: &str, timer: bool) -> i64 {
        let c = self.conn.lock();
        let _ = c.execute("INSERT INTO reminders (due, text, timer) VALUES (?1, ?2, ?3)", params![fmt(due), text.trim(), timer as i64]);
        c.last_insert_rowid()
    }

    /// A reminder or alarm, one-off or repeating. `due` is the first occurrence.
    pub fn add_scheduled(&self, due: &chrono::NaiveDateTime, text: &str, kind: &str, repeat: Repeat) -> i64 {
        let kind = if kind == "alarm" { "alarm" } else { "reminder" };
        let c = self.conn.lock();
        let _ = c.execute("INSERT INTO reminders (due, text, kind, repeat) VALUES (?1, ?2, ?3, ?4)", params![fmt(due), text.trim(), kind, repeat.code()]);
        c.last_insert_rowid()
    }

    fn reminders_where(&self, clause: &str, p: impl rusqlite::Params) -> Vec<Reminder> {
        let c = self.conn.lock();
        let mut st = c.prepare(&format!("SELECT {REMINDER_COLS} FROM reminders WHERE {clause}")).unwrap();
        st.query_map(p, reminder_row).unwrap().filter_map(Result::ok).collect()
    }

    /// Reminders still to go off, soonest first; paused series are left out.
    pub fn pending(&self) -> Vec<Reminder> {
        self.reminders_where("done = 0 AND paused = 0 ORDER BY due", [])
    }

    /// Everything to show in a list: what is still to come (paused series included), then one-offs
    /// missed in the last week.
    pub fn reminders(&self) -> Vec<Reminder> {
        let since = fmt(&(chrono::Local::now().naive_local() - chrono::Duration::days(MISSED_SHOWN_DAYS)));
        self.reminders_where("done = 0 OR (missed != '' AND missed >= ?1) ORDER BY done, due", params![since])
    }

    pub fn reminder(&self, id: i64) -> Option<Reminder> {
        self.reminders_where("id = ?1", params![id]).pop()
    }

    /// Cancel a reminder that hasn't gone off yet; for a series, the whole series.
    pub fn cancel_reminder(&self, id: i64) -> bool {
        self.conn.lock().execute("DELETE FROM reminders WHERE id = ?1 AND done = 0", params![id]).map(|n| n > 0).unwrap_or(false)
    }

    /// Remove any reminder from the list, including one that was missed.
    pub fn delete_reminder(&self, id: i64) -> bool {
        self.conn.lock().execute("DELETE FROM reminders WHERE id = ?1", params![id]).map(|n| n > 0).unwrap_or(false)
    }

    /// Pause or resume a series. Resuming moves it to its next occurrence after `now`, so nothing
    /// from while it was paused goes off.
    pub fn set_reminder_paused(&self, id: i64, paused: bool, now: &chrono::NaiveDateTime) -> bool {
        let Some(r) = self.reminder(id) else { return false };
        let mut due = r.due.clone();
        if !paused {
            if let (Some(rule), Some(d)) = (Repeat::parse(&r.repeat), parse(&r.due)) {
                if d <= *now {
                    if let Some(next) = rule.next_after(d, *now) {
                        due = fmt(&next);
                    }
                }
            }
        }
        self.conn
            .lock()
            .execute("UPDATE reminders SET paused = ?1, due = ?2 WHERE id = ?3 AND done = 0", params![paused as i64, due, id])
            .map(|n| n > 0)
            .unwrap_or(false)
    }

    pub fn mark_done(&self, id: i64) {
        let _ = self.conn.lock().execute("UPDATE reminders SET done = 1 WHERE id = ?1", params![id]);
    }

    /// Pending reminders that are due at `at`.
    pub fn due(&self, at: &chrono::NaiveDateTime) -> Vec<Reminder> {
        let at = fmt(at);
        self.pending().into_iter().filter(|r| r.due <= at).collect()
    }

    /// Take everything due at `now` off the schedule, each occurrence once: a one-off is marked
    /// done, a series moves on to its next occurrence after `now`. What `is_late` calls too late
    /// is recorded as missed instead of going off. Returns what should go off now, with `due` set
    /// to the occurrence that is going off.
    pub fn take_due(&self, now: &chrono::NaiveDateTime, is_late: impl Fn(&chrono::NaiveDateTime) -> bool) -> Vec<Reminder> {
        let mut fire = vec![];
        for mut r in self.due(now) {
            let Some(due) = parse(&r.due) else {
                // Unreadable: drop it rather than retry it every minute.
                self.mark_done(r.id);
                continue;
            };
            let rule = Repeat::parse(&r.repeat).unwrap_or(Repeat::Once);
            // After a long sleep, a series goes off for its latest occurrence, not its oldest.
            let occurrence = rule.latest_at_or_before(due, *now);
            let late = is_late(&occurrence);
            let missed = if late { fmt(&occurrence) } else { String::new() };
            let c = self.conn.lock();
            match rule.next_after(occurrence, *now) {
                Some(next) => {
                    let _ = c.execute("UPDATE reminders SET due = ?1, missed = ?2 WHERE id = ?3", params![fmt(&next), missed, r.id]);
                }
                None => {
                    let _ = c.execute("UPDATE reminders SET done = 1, missed = ?1 WHERE id = ?2", params![missed, r.id]);
                }
            }
            drop(c);
            if !late {
                r.due = fmt(&occurrence);
                r.missed = String::new();
                fire.push(r);
            }
        }
        fire
    }

    /// Bring a reminder or alarm back in `minutes`, as a one-off copy (a series keeps its own
    /// schedule). Returns the new reminder's id and when it goes off.
    pub fn snooze(&self, id: i64, minutes: i64, now: &chrono::NaiveDateTime) -> Option<(i64, chrono::NaiveDateTime)> {
        let r = self.reminder(id)?;
        let due = *now + chrono::Duration::minutes(minutes.clamp(1, 24 * 60));
        let new = if r.timer { self.add_reminder(&due, &r.text, true) } else { self.add_scheduled(&due, &r.text, &r.kind, Repeat::Once) };
        Some((new, due))
    }

    // ---------- notes ----------

    /// Save a note and return its id. `kind` is "note" or "research"; `sources_json` is a JSON
    /// list of sources for research notes (empty for ordinary notes).
    pub fn add_note(&self, title: &str, body: &str, kind: &str, sources_json: &str) -> i64 {
        let kind = if kind.trim().is_empty() { "note" } else { kind.trim() };
        let at = now();
        let c = self.conn.lock();
        let _ = c.execute(
            &format!("INSERT INTO notes (id, title, body, kind, created, updated, sources) VALUES ({NEXT_NOTE_ID}, ?1, ?2, ?3, ?4, ?4, ?5)"),
            params![title.trim(), body.trim_end(), kind, at, sources_json.trim()],
        );
        c.last_insert_rowid()
    }

    pub fn note(&self, id: i64) -> Option<Note> {
        let c = self.conn.lock();
        c.query_row(&format!("SELECT {NOTE_COLS} FROM notes WHERE id = ?1"), params![id], note_row).optional().ok().flatten()
    }

    /// Change a note's title and/or body; None leaves that part as it is.
    pub fn update_note(&self, id: i64, title: Option<&str>, body: Option<&str>) -> bool {
        let Some(n) = self.note(id) else { return false };
        let title = title.map(str::trim).unwrap_or(&n.title).to_string();
        let body = body.map(str::trim_end).unwrap_or(&n.body).to_string();
        if title == n.title && body == n.body {
            return true;
        }
        self.conn
            .lock()
            .execute("UPDATE notes SET title = ?1, body = ?2, updated = ?3 WHERE id = ?4", params![title, body, now(), id])
            .map(|n| n > 0)
            .unwrap_or(false)
    }

    /// Add text to the end of a note. A note that is a list gets the new lines as list items.
    pub fn append_note(&self, id: i64, text: &str) -> bool {
        let Some(n) = self.note(id) else { return false };
        let text = text.trim();
        if text.is_empty() {
            return false;
        }
        let body = n.body.trim_end();
        let marker = body.lines().rev().find(|l| !l.trim().is_empty()).and_then(|l| {
            let l = l.trim_start();
            ["- [ ] ", "- ", "* ", "• "].into_iter().find(|m| l.starts_with(m))
        });
        let added = match marker {
            Some(m) => text
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| {
                    let l = l.trim();
                    if ["- ", "* ", "• "].iter().any(|p| l.starts_with(p)) {
                        l.to_string()
                    } else {
                        format!("{m}{l}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n"),
            None => text.to_string(),
        };
        let joined = if body.is_empty() { added } else { format!("{body}\n{added}") };
        self.update_note(id, None, Some(&joined))
    }

    pub fn set_note_pinned(&self, id: i64, pinned: bool) -> bool {
        self.conn.lock().execute("UPDATE notes SET pinned = ?1 WHERE id = ?2", params![pinned as i64, id]).map(|n| n > 0).unwrap_or(false)
    }

    pub fn delete_note(&self, id: i64) -> bool {
        self.conn.lock().execute("DELETE FROM notes WHERE id = ?1", params![id]).map(|n| n > 0).unwrap_or(false)
    }

    /// Delete a note only if it is still the one made at `created`: the delete that waited on
    /// an Undo. The stamp counts seconds, so it is a second check beside ids that are never
    /// given out twice (`NEXT_NOTE_ID`).
    pub fn delete_note_made(&self, id: i64, created: &str) -> bool {
        self.conn.lock().execute("DELETE FROM notes WHERE id = ?1 AND created = ?2", params![id, created]).map(|n| n > 0).unwrap_or(false)
    }

    /// The note a spoken title means: an exact match (ignoring case and a trailing "note" or
    /// "list"), else the shortest title that contains it.
    pub fn find_note_by_title(&self, title: &str) -> Option<Note> {
        let want = title_key(title);
        if want.is_empty() {
            return None;
        }
        let all: Vec<(i64, String)> = {
            let c = self.conn.lock();
            let mut st = c.prepare("SELECT id, title FROM notes ORDER BY updated DESC").ok()?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).ok()?.filter_map(Result::ok).collect();
            rows
        };
        let id = all
            .iter()
            .find(|(_, t)| title_key(t) == want)
            .or_else(|| all.iter().filter(|(_, t)| title_key(t).contains(&want)).min_by_key(|(_, t)| t.len()))
            .map(|(id, _)| *id)?;
        self.note(id)
    }

    /// Notes for a list: pinned first, then most recently changed. With a query, the notes that
    /// match it, best first.
    pub fn notes(&self, query: &str, limit: i64) -> Vec<NoteHit> {
        let q = query.trim();
        let c = self.conn.lock();
        let hit = |r: &rusqlite::Row| -> rusqlite::Result<NoteHit> {
            Ok(NoteHit {
                id: r.get(0)?,
                title: r.get(1)?,
                snippet: snippet_of(&r.get::<_, String>(2)?),
                kind: r.get(3)?,
                created: r.get(4)?,
                updated: r.get(5)?,
                pinned: r.get::<_, i64>(6)? != 0,
            })
        };
        if q.is_empty() {
            let mut st = c.prepare("SELECT id, title, substr(body, 1, 400), kind, created, updated, pinned FROM notes ORDER BY pinned DESC, updated DESC LIMIT ?1").unwrap();
            return st.query_map(params![limit], hit).unwrap().filter_map(Result::ok).collect();
        }
        if self.fts {
            let m = fts_query(q);
            if !m.is_empty() {
                let found = c
                    .prepare(
                        "SELECT n.id, n.title, snippet(notes_fts, 1, '', '', '…', 24), n.kind, n.created, n.updated, n.pinned \
                         FROM notes_fts JOIN notes n ON n.id = notes_fts.rowid WHERE notes_fts MATCH ?1 \
                         ORDER BY n.pinned DESC, bm25(notes_fts, 4.0, 1.0) LIMIT ?2",
                    )
                    .and_then(|mut st| {
                        let rows: Vec<NoteHit> = st.query_map(params![m, limit], hit)?.filter_map(Result::ok).collect();
                        Ok(rows)
                    });
                if let Ok(found) = found {
                    return found;
                }
            }
        }
        let like = format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let mut st = c
            .prepare(
                "SELECT id, title, substr(body, 1, 400), kind, created, updated, pinned FROM notes \
                 WHERE title LIKE ?1 ESCAPE '\\' OR body LIKE ?1 ESCAPE '\\' ORDER BY pinned DESC, updated DESC LIMIT ?2",
            )
            .unwrap();
        st.query_map(params![like, limit], hit).unwrap().filter_map(Result::ok).collect()
    }
}

/// Every word must appear, each as a prefix ("gro" finds "groceries").
fn fts_query(q: &str) -> String {
    q.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(12)
        .map(|w| format!("\"{w}\"*"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A one-line preview of a body: markdown marks dropped, whitespace collapsed.
fn snippet_of(body: &str) -> String {
    let flat: String = body
        .lines()
        .map(|l| l.trim().trim_start_matches(['#', '>', '-', '*', '•', ' ']).trim_start_matches("[ ]").trim_start_matches("[x]").trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let flat = flat.replace("**", "").replace('`', "");
    match flat.char_indices().nth(160) {
        Some((i, _)) => format!("{}…", flat[..i].trim_end()),
        None => flat,
    }
}

/// A title as spoken: lower case, without "my"/"the" or a trailing "note"/"list", each word
/// singular ("groceries" and "grocery" match).
fn title_key(t: &str) -> String {
    let t = t.trim().to_lowercase();
    let t = t.trim_start_matches("my ").trim_start_matches("the ");
    let t = t.trim_end_matches(" notes").trim_end_matches(" note").trim_end_matches(" list");
    t.split_whitespace()
        .map(|w| {
            if let Some(stem) = w.strip_suffix("ies").filter(|s| s.len() > 2) {
                format!("{stem}y")
            } else if w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") {
                w[..w.len() - 1].to_string()
            } else {
                w.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn fmt(t: &chrono::NaiveDateTime) -> String {
    t.format("%Y-%m-%dT%H:%M:%S").to_string()
}

pub fn parse(s: &str) -> Option<chrono::NaiveDateTime> {
    let s = s.trim();
    for f in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(t) = chrono::NaiveDateTime::parse_from_str(s, f) {
            return Some(t);
        }
    }
    None
}

fn now() -> String {
    fmt(&chrono::Local::now().naive_local())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_dedupe_edit_forget() {
        let r = Recall::memory();
        let a = r.remember("Maya is my manager").unwrap();
        assert_eq!(r.remember("maya is my manager"), Some(a));
        let b = r.remember("I live in Amsterdam").unwrap();
        assert!(r.update_fact(b, "I live in Utrecht"));
        assert_eq!(r.facts().iter().map(|f| f.text.as_str()).collect::<Vec<_>>(), vec!["Maya is my manager", "I live in Utrecht"]);
        assert!(r.forget(a));
        assert_eq!(r.facts().len(), 1);
    }

    #[test]
    fn learned_facts_age_out_unless_locked() {
        let r = Recall::memory();
        let told = r.remember("My partner is Sam").unwrap();
        let learned = r.learn("Prefers short replies").unwrap();
        let keep = r.learn("Works on the Harbor Lights project").unwrap();
        assert!(r.set_locked(keep, true));
        // Age every fact past the cutoff.
        r.conn.lock().execute("UPDATE facts SET created = '2020-01-01T00:00:00', touched = '2020-01-01T00:00:00'", []).unwrap();
        assert_eq!(r.forget_stale(LEARNED_KEEP_DAYS), 1);
        let left: Vec<i64> = r.facts().iter().map(|f| f.id).collect();
        assert_eq!(left, vec![told, keep]);
        assert!(!left.contains(&learned));
        let f = r.facts();
        assert!(!f[0].learned && !f[0].locked);
        assert!(f[1].learned && f[1].locked);
    }

    #[test]
    fn old_database_gains_the_new_columns() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE facts (id INTEGER PRIMARY KEY, text TEXT NOT NULL, created TEXT NOT NULL); INSERT INTO facts (text, created) VALUES ('old fact', '2026-01-01T00:00:00');
             CREATE TABLE reminders (id INTEGER PRIMARY KEY, due TEXT NOT NULL, text TEXT NOT NULL, timer INTEGER NOT NULL DEFAULT 0, done INTEGER NOT NULL DEFAULT 0);
             INSERT INTO reminders (due, text, timer) VALUES ('2099-01-01T09:00:00', 'old reminder', 0);",
        )
        .unwrap();
        c.execute_batch(SCHEMA).unwrap();
        migrate(&c).unwrap();
        migrate(&c).unwrap(); // a second run is a no-op
        let fts = setup_fts(&c);
        let r = Recall { conn: Mutex::new(c), fts };
        let f = r.facts();
        assert_eq!(f.len(), 1);
        assert!(!f[0].locked && !f[0].learned);
        // The old reminder survives as a one-off spoken reminder.
        let p = r.pending();
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].text.as_str(), p[0].repeat.as_str(), p[0].kind.as_str(), p[0].paused), ("old reminder", "", "reminder", false));
    }

    #[test]
    fn reminders_fire_once_in_order() {
        let r = Recall::memory();
        let t = parse("2026-11-26T17:00").unwrap();
        let late = r.add_reminder(&parse("2026-11-26T18:00").unwrap(), "later", false);
        let early = r.add_reminder(&t, "call Maya", false);
        assert_eq!(r.pending().iter().map(|x| x.id).collect::<Vec<_>>(), vec![early, late]);
        let due = r.due(&parse("2026-11-26T17:00:30").unwrap());
        assert_eq!(due.len(), 1);
        r.mark_done(early);
        assert!(r.due(&parse("2026-11-26T17:30").unwrap()).is_empty());
        assert!(r.cancel_reminder(late));
        assert!(r.pending().is_empty());
    }

    fn never_late(_: &chrono::NaiveDateTime) -> bool {
        false
    }

    #[test]
    fn a_series_moves_on_after_each_occurrence() {
        let r = Recall::memory();
        let id = r.add_scheduled(&parse("2026-11-27T07:00").unwrap(), "Wake up", "alarm", Repeat::Weekdays);
        // Not yet.
        assert!(r.take_due(&parse("2026-11-27T06:59").unwrap(), never_late).is_empty());
        // Friday 7:00 goes off once, and the series moves to Monday.
        let at = parse("2026-11-27T07:00:20").unwrap();
        let fired = r.take_due(&at, never_late);
        assert_eq!(fired.len(), 1);
        assert_eq!((fired[0].id, fired[0].kind.as_str(), fired[0].due.as_str()), (id, "alarm", "2026-11-27T07:00:00"));
        assert!(r.take_due(&at, never_late).is_empty(), "only once per occurrence");
        let next = r.reminder(id).unwrap();
        assert_eq!(next.due, "2026-11-30T07:00:00");
        assert!(!next.done);
        // Cancelling cancels the series.
        assert!(r.cancel_reminder(id));
        assert!(r.reminder(id).is_none());
    }

    #[test]
    fn missed_while_off_goes_off_if_recent_else_is_recorded() {
        let r = Recall::memory();
        let grace = |now: chrono::NaiveDateTime| move |due: &chrono::NaiveDateTime| now - *due > crate::schedule::LATE_GRACE;
        let soon = r.add_scheduled(&parse("2026-11-27T07:00").unwrap(), "stand-up", "reminder", Repeat::Once);
        let long_ago = r.add_scheduled(&parse("2026-11-27T05:00").unwrap(), "pills", "alarm", Repeat::Once);
        let daily = r.add_scheduled(&parse("2026-11-25T06:00").unwrap(), "run", "alarm", Repeat::Daily);
        let now = parse("2026-11-27T07:08").unwrap();
        let fired = r.take_due(&now, grace(now));
        // 7:00 is eight minutes late: it goes off. 5:00 is missed. The daily one's latest
        // occurrence (today 6:00) is over an hour late: missed, and the series carries on.
        assert_eq!(fired.iter().map(|x| x.id).collect::<Vec<_>>(), vec![soon]);
        let missed = r.reminder(long_ago).unwrap();
        assert!(missed.done);
        assert_eq!(missed.missed, "2026-11-27T05:00:00");
        let d = r.reminder(daily).unwrap();
        assert!(!d.done);
        assert_eq!(d.missed, "2026-11-27T06:00:00");
        assert_eq!(d.due, "2026-11-28T06:00:00");
        // The missed one-off still shows in the list; the one that went off doesn't.
        let shown: Vec<i64> = r.reminders().iter().map(|x| x.id).collect();
        assert!(shown.contains(&daily));
        assert!(!shown.contains(&soon));
        assert!(r.delete_reminder(long_ago));
        assert!(r.reminder(long_ago).is_none());
        // The next on-time occurrence clears the missed mark.
        let t = parse("2026-11-28T06:00:05").unwrap();
        assert_eq!(r.take_due(&t, grace(t)).len(), 1);
        assert_eq!(r.reminder(daily).unwrap().missed, "");
    }

    #[test]
    fn paused_series_skip_and_resume_ahead() {
        let r = Recall::memory();
        let id = r.add_scheduled(&parse("2026-11-27T07:00").unwrap(), "", "alarm", Repeat::Daily);
        let now = parse("2026-11-26T12:00").unwrap();
        assert!(r.set_reminder_paused(id, true, &now));
        assert!(r.pending().is_empty());
        assert_eq!(r.reminders().len(), 1, "paused ones still show");
        assert!(r.take_due(&parse("2026-11-27T07:00").unwrap(), never_late).is_empty());
        // Resumed three days later: the next one is tomorrow, not the ones it slept through.
        let later = parse("2026-11-30T09:00").unwrap();
        assert!(r.set_reminder_paused(id, false, &later));
        assert_eq!(r.reminder(id).unwrap().due, "2026-12-01T07:00:00");
    }

    #[test]
    fn snooze_is_a_one_off_copy() {
        let r = Recall::memory();
        let id = r.add_scheduled(&parse("2026-11-27T07:00").unwrap(), "Wake up", "alarm", Repeat::Weekdays);
        let now = parse("2026-11-27T07:01").unwrap();
        r.take_due(&now, never_late);
        let (new, due) = r.snooze(id, 10, &now).unwrap();
        assert_eq!(due, parse("2026-11-27T07:11").unwrap());
        let s = r.reminder(new).unwrap();
        assert_eq!((s.text.as_str(), s.kind.as_str(), s.repeat.as_str()), ("Wake up", "alarm", ""));
        assert_eq!(r.reminder(id).unwrap().due, "2026-11-30T07:00:00", "the series keeps its schedule");
    }

    #[test]
    fn notes_add_find_edit_delete() {
        let r = Recall::memory();
        assert!(r.fts, "the bundled SQLite has FTS5");
        let g = r.add_note("Groceries", "- eggs\n- bread", "note", "");
        let w = r.add_note("Wi-Fi", "The password is on the router, under the sticker.", "note", "");
        let res = r.add_note("Heat pumps in the Netherlands", "## Summary\nSubsidies cover about a third.", "research", r#"[{"url":"https://example.org","title":"Example"}]"#);
        assert!(g > 0 && w > g && res > w);
        assert_eq!(r.note(res).unwrap().kind, "research");
        assert!(r.note(res).unwrap().sources.contains("example.org"));

        // Search by word prefix in the body or the title, best first.
        let hits = r.notes("rout", 10);
        assert_eq!(hits.iter().map(|h| h.id).collect::<Vec<_>>(), vec![w]);
        assert!(hits[0].snippet.contains("router"));
        assert_eq!(r.notes("grocer", 10)[0].id, g);
        assert_eq!(r.notes("subsidies third", 10)[0].id, res);
        assert!(r.notes("nothing-like-this", 10).is_empty());
        // Punctuation in a query is not FTS syntax.
        assert_eq!(r.notes("wi-fi\"", 10)[0].id, w);

        // Appending to a list keeps it a list; the search index follows edits.
        assert!(r.append_note(g, "milk"));
        assert_eq!(r.note(g).unwrap().body, "- eggs\n- bread\n- milk");
        assert_eq!(r.notes("milk", 10)[0].id, g);
        assert!(r.update_note(w, Some("Home Wi-Fi"), None));
        assert_eq!(r.note(w).unwrap().title, "Home Wi-Fi");
        assert_eq!(r.notes("home", 10)[0].id, w);

        // Spoken titles find the note.
        assert_eq!(r.find_note_by_title("my grocery list").map(|n| n.id), Some(g));
        assert_eq!(r.find_note_by_title("groceries").map(|n| n.id), Some(g));
        assert_eq!(r.find_note_by_title("shopping").map(|n| n.id), None);
        assert_eq!(r.find_note_by_title("wi-fi").map(|n| n.id), Some(w));

        // Pinned notes list first.
        assert!(r.set_note_pinned(res, true));
        assert_eq!(r.notes("", 10)[0].id, res);
        assert!(r.notes("", 10)[0].pinned);

        assert!(r.delete_note(g));
        assert!(r.note(g).is_none());
        assert!(r.notes("milk", 10).is_empty(), "deleted notes leave the index");
    }

    #[test]
    fn a_note_id_is_never_given_out_twice() {
        let r = Recall::memory();
        let a = r.add_note("One", "", "note", "");
        let b = r.add_note("Two", "", "note", "");
        assert_eq!((a, b), (1, 2));
        // The newest note goes: plain SQLite would hand its id to the next one.
        assert!(r.delete_note(b));
        let c = r.add_note("Three", "", "note", "");
        assert_eq!(c, 3);
        // An older one going does not pull the mark back down.
        assert!(r.delete_note(a));
        assert!(r.delete_note(c));
        assert_eq!(r.add_note("Four", "", "note", ""), 4);
        // With every note gone the count still carries on.
        assert!(r.delete_note(4));
        assert_eq!(r.add_note("Five", "", "note", ""), 5);
        assert_eq!(r.notes("five", 10)[0].id, 5, "search follows the new id");
    }

    #[test]
    fn a_waiting_delete_takes_only_the_note_it_was_shown_for() {
        let r = Recall::memory();
        let id = r.add_note("Shopping", "milk", "note", "");
        r.conn.lock().execute("UPDATE notes SET created = '2026-11-01T09:00:00' WHERE id = ?1", [id]).unwrap();
        assert!(!r.delete_note_made(id, "2026-11-02T09:00:00"));
        assert!(r.note(id).is_some());
        assert!(r.delete_note_made(id, "2026-11-01T09:00:00"));
        assert!(r.note(id).is_none());
        assert!(!r.delete_note_made(id, "2026-11-01T09:00:00"));
    }

    #[test]
    fn an_old_database_takes_the_next_id_above_what_it_holds() {
        // An assistant.db from before `note_ids`: three notes, the middle one already deleted.
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE notes (id INTEGER PRIMARY KEY, title TEXT NOT NULL DEFAULT '', body TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL DEFAULT 'note', created TEXT NOT NULL, updated TEXT NOT NULL, pinned INTEGER NOT NULL DEFAULT 0, sources TEXT NOT NULL DEFAULT '');
             INSERT INTO notes (id, title, created, updated) VALUES (1, 'a', '2026-01-01T00:00:00', '2026-01-01T00:00:00'), (3, 'c', '2026-01-01T00:00:00', '2026-01-01T00:00:00');",
        )
        .unwrap();
        c.execute_batch(SCHEMA).unwrap();
        c.execute_batch(SCHEMA).unwrap(); // a second open changes nothing
        migrate(&c).unwrap();
        let fts = setup_fts(&c);
        let r = Recall { conn: Mutex::new(c), fts };
        assert_eq!(r.note(3).unwrap().title, "c", "the notes it held are as they were");
        assert_eq!(r.add_note("d", "", "note", ""), 4);
        assert!(r.delete_note(4));
        assert_eq!(r.add_note("e", "", "note", ""), 5);
    }

    #[test]
    fn notes_search_without_fts_uses_like() {
        let r = Recall::memory();
        let r = Recall { fts: false, ..r };
        let id = r.add_note("100% done", "a_b and more", "note", "");
        assert_eq!(r.notes("100%", 10)[0].id, id);
        assert_eq!(r.notes("a_b", 10)[0].id, id);
        assert!(r.notes("a%b", 10).is_empty());
    }

    #[test]
    fn appending_to_prose_adds_a_line() {
        let r = Recall::memory();
        let id = r.add_note("Ideas", "A podcast about maps.", "note", "");
        assert!(r.append_note(id, "A board game about trains."));
        assert_eq!(r.note(id).unwrap().body, "A podcast about maps.\nA board game about trains.");
        assert!(!r.append_note(id, "  "));
    }

    #[test]
    fn snippets_are_flat_and_short() {
        assert_eq!(snippet_of("## Plan\n- **one**\n- [ ] two\n\n`code`"), "Plan · one · two · code");
        let long = "word ".repeat(100);
        let s = snippet_of(&long);
        assert!(s.chars().count() <= 161 && s.ends_with('…'));
    }

    #[test]
    fn eviction_drops_only_learned_unlocked_facts_and_never_typed_or_locked() {
        let r = Recall::memory();
        let typed = r.remember("The user's name is Jordan.").unwrap();
        let locked_learned = r.learn_with("The user lives in Austin.", "place", "ask").unwrap();
        r.set_locked(locked_learned, true);
        let used_learned = r.learn_with("The user uses Rust daily.", "tool", "ask").unwrap();
        r.touch(used_learned);
        let unused_learned = r.learn_with("The user likes dark roast coffee.", "preference", "ask").unwrap();
        // Fill remaining slots up to MAX_FACTS with typed facts.
        for i in 4..MAX_FACTS {
            assert!(r.remember(&format!("Typed fact number {i}.")).is_some());
        }
        assert_eq!(r.facts().len(), MAX_FACTS);
        // Next insert must evict `unused_learned` (learned, unlocked, uses == 0), keeping typed & locked & higher-use.
        let added = r.learn_with("The user works on Vellum.", "work", "ask");
        assert!(added.is_some());
        let ids: Vec<i64> = r.facts().into_iter().map(|f| f.id).collect();
        assert!(!ids.contains(&unused_learned), "least-used learned unlocked fact should be evicted first");
        assert!(ids.contains(&typed));
        assert!(ids.contains(&locked_learned));
        assert!(ids.contains(&used_learned));
        // Now lock all remaining learned facts: once none are evictable, adds return None rather than evicting typed rows.
        for f in r.facts() {
            if f.learned {
                r.set_locked(f.id, true);
            }
        }
        assert_eq!(r.remember("Should not evict typed rows."), None);
        assert_eq!(r.learn_with("Should not evict typed rows either.", "work", "ask"), None);
    }

    #[test]
    fn prompt_ranking_keeps_locked_and_preferences_ahead_of_recency() {
        let r = Recall::memory();
        let old_locked = r.remember("The user's partner is Sam.").unwrap();
        r.set_locked(old_locked, true);
        let pref = r.learn_with("The user prefers short direct answers.", "preference", "ask").unwrap();
        for i in 0..55 {
            r.learn_with(&format!("Routine detail number {i}."), "routine", "ask");
        }
        let chosen = r.facts_for_prompt(40);
        assert_eq!(chosen.len(), 40);
        assert!(chosen.iter().any(|f| f.id == old_locked), "older locked fact must stay in prompt budget");
        assert!(chosen.iter().any(|f| f.id == pref), "standing preference must stay in prompt budget");
    }

    #[test]
    fn keep_fact_and_touch_update_metadata() {
        let r = Recall::memory();
        let id = r.learn_with("The user works with Priya.", "person", "ask").unwrap();
        let before = r.fact(id).unwrap();
        assert!(before.learned && before.uses == 0 && before.kind == "person" && before.source == "ask");
        assert!(r.touch(id));
        assert_eq!(r.fact(id).unwrap().uses, 1);
        assert!(r.keep_fact(id));
        assert!(!r.fact(id).unwrap().learned);
    }
}
