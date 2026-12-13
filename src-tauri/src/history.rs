//! Local dictation history and stats (SQLite in %APPDATA%\Vellum\history.db). Never synced.

use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

pub struct History {
    conn: Mutex<Connection>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: i64,
    pub created_at: String,
    pub mode: String,
    pub raw: String,
    pub text: String,
    pub app: String,
    pub process: String,
    pub style: String,
    pub duration_ms: i64,
    pub words: i64,
    pub stt_model: String,
    pub stt_ms: i64,
    pub llm_ms: i64,
    pub total_ms: i64,
    pub status: String,
    pub error: String,
    pub audio_path: String,
    pub cost: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub total_words: i64,
    pub total_dictations: i64,
    pub words_today: i64,
    pub words_week: i64,
    pub avg_wpm: f64,
    /// Minutes saved vs typing at 40 wpm.
    pub minutes_saved: f64,
    pub streak_days: i64,
    pub median_latency_ms: i64,
    pub total_cost: f64,
    /// (yyyy-mm-dd, words) for the last 365 days with activity.
    pub daily: Vec<(String, i64)>,
    /// Words by hour of the local day (24 values, midnight first) over the last 90 days.
    pub hours: Vec<i64>,
    /// The apps most words went to over the last 30 days, most first (at most three).
    pub apps: Vec<AppWords>,
    /// (yyyy-mm-dd, hour of the local day, words) for each hour with words over the last twelve
    /// weeks: Home's grid of when in the day each day's words were said.
    pub day_hours: Vec<(String, i64, i64)>,
    /// (yyyy-mm-dd, words, milliseconds spoken, mean milliseconds from release to text) for each
    /// of the last fourteen local days with dictation: the small charts under Home's four figures.
    pub fortnight: Vec<(String, i64, i64, i64)>,
}

/// How many entries a search finds, by kind: History's filter chips. A failed entry counts under
/// its own kind and under `failed`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub all: i64,
    pub dictate: i64,
    pub command: i64,
    pub ask: i64,
    pub failed: i64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppWords {
    pub app: String,
    pub process: String,
    pub words: i64,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS entries (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  mode TEXT NOT NULL DEFAULT 'dictate',
  raw TEXT NOT NULL DEFAULT '',
  text TEXT NOT NULL DEFAULT '',
  app TEXT NOT NULL DEFAULT '',
  process TEXT NOT NULL DEFAULT '',
  style TEXT NOT NULL DEFAULT '',
  duration_ms INTEGER NOT NULL DEFAULT 0,
  words INTEGER NOT NULL DEFAULT 0,
  stt_model TEXT NOT NULL DEFAULT '',
  stt_ms INTEGER NOT NULL DEFAULT 0,
  llm_ms INTEGER NOT NULL DEFAULT 0,
  total_ms INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL DEFAULT 'ok',
  error TEXT NOT NULL DEFAULT '',
  audio_path TEXT NOT NULL DEFAULT '',
  cost REAL NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_entries_created ON entries(created_at);
CREATE INDEX IF NOT EXISTS idx_entries_status_mode_id ON entries(status, mode, id DESC);
";

fn row_to_entry(r: &rusqlite::Row) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: r.get(0)?,
        created_at: r.get(1)?,
        mode: r.get(2)?,
        raw: r.get(3)?,
        text: r.get(4)?,
        app: r.get(5)?,
        process: r.get(6)?,
        style: r.get(7)?,
        duration_ms: r.get(8)?,
        words: r.get(9)?,
        stt_model: r.get(10)?,
        stt_ms: r.get(11)?,
        llm_ms: r.get(12)?,
        total_ms: r.get(13)?,
        status: r.get(14)?,
        error: r.get(15)?,
        audio_path: r.get(16)?,
        cost: r.get(17)?,
    })
}

const COLS: &str = "id, created_at, mode, raw, text, app, process, style, duration_ms, words, stt_model, stt_ms, llm_ms, total_ms, status, error, audio_path, cost";
/// The search every list and count shares: ?1 is the text typed, ?2 that text as a LIKE pattern.
const SEARCH: &str = "(?1 = '' OR text LIKE ?2 ESCAPE '\\' OR raw LIKE ?2 ESCAPE '\\' OR app LIKE ?2 ESCAPE '\\')";

/// A search as a LIKE pattern. The escape character itself goes first, so a search like
/// `C:\Users` matches literally.
fn like(query: &str) -> String {
    format!("%{}%", query.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"))
}

/// A WHERE clause's tail that leaves out these entries: the ones whose delete is waiting on its
/// Undo (`pending.rs`), which the screen no longer shows. Ids are numbers, so they can go into the
/// statement as they are.
fn left_out(except: &[i64]) -> String {
    if except.is_empty() {
        String::new()
    } else {
        format!(" AND id NOT IN ({})", except.iter().map(i64::to_string).collect::<Vec<_>>().join(","))
    }
}

impl History {
    pub fn open(path: &std::path::Path) -> anyhow::Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "busy_timeout", 3000)?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        // Cap page cache at 1 MiB (half SQLite's default 2 MiB) to keep resident RAM lean in tray.
        conn.pragma_update(None, "cache_size", -1000)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    #[cfg(test)]
    pub fn memory() -> Self {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        Self { conn: Mutex::new(conn) }
    }

    pub fn insert(&self, e: &Entry) -> i64 {
        let c = self.conn.lock();
        let res = c.execute(
            "INSERT INTO entries (mode, raw, text, app, process, style, duration_ms, words, stt_model, stt_ms, llm_ms, total_ms, status, error, audio_path, cost)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![e.mode, e.raw, e.text, e.app, e.process, e.style, e.duration_ms, e.words, e.stt_model, e.stt_ms, e.llm_ms, e.total_ms, e.status, e.error, e.audio_path, e.cost],
        );
        match res {
            Ok(_) => c.last_insert_rowid(),
            Err(err) => {
                log::error!("history insert failed: {err}");
                0
            }
        }
    }

    pub fn update(&self, e: &Entry) {
        let c = self.conn.lock();
        let _ = c.execute(
            "UPDATE entries SET raw=?2, text=?3, words=?4, stt_model=?5, stt_ms=?6, llm_ms=?7, total_ms=?8, status=?9, error=?10, audio_path=?11, cost=?12, style=?13 WHERE id=?1",
            params![e.id, e.raw, e.text, e.words, e.stt_model, e.stt_ms, e.llm_ms, e.total_ms, e.status, e.error, e.audio_path, e.cost, e.style],
        );
    }

    pub fn get(&self, id: i64) -> Option<Entry> {
        let c = self.conn.lock();
        c.query_row(&format!("SELECT {COLS} FROM entries WHERE id=?1"), [id], row_to_entry).optional().ok().flatten()
    }

    /// Entries a search finds, newest first. `kind` narrows them: "" for all, a mode ("dictate",
    /// "command", "ask"), or "failed" for the ones that were not transcribed.
    pub fn list(&self, query: &str, kind: &str, limit: i64, offset: i64) -> Vec<Entry> {
        let c = self.conn.lock();
        let Ok(mut st) = c.prepare(&format!(
            "SELECT {COLS} FROM entries WHERE {SEARCH}
               AND (?3 = '' OR (?3 = 'failed' AND status != 'ok') OR (?3 != 'failed' AND mode = ?3))
             ORDER BY id DESC LIMIT ?4 OFFSET ?5"
        )) else {
            return vec![];
        };
        st.query_map(params![query, like(query), kind, limit, offset], row_to_entry).map(|it| it.filter_map(Result::ok).collect()).unwrap_or_default()
    }

    /// How many entries a search finds, by kind. `except` are entries left out of the count:
    /// the ones whose delete is waiting on its Undo (`pending.rs`), which the list no longer shows.
    pub fn counts(&self, query: &str, except: &[i64]) -> Counts {
        let left_out = left_out(except);
        let c = self.conn.lock();
        c.query_row(
            &format!(
                "SELECT COUNT(*), COALESCE(SUM(mode = 'dictate'), 0), COALESCE(SUM(mode = 'command'), 0), COALESCE(SUM(mode = 'ask'), 0),
                        COALESCE(SUM(status != 'ok'), 0)
                 FROM entries WHERE {SEARCH}{left_out}"
            ),
            params![query, like(query)],
            |r| Ok(Counts { all: r.get(0)?, dictate: r.get(1)?, command: r.get(2)?, ask: r.get(3)?, failed: r.get(4)? }),
        )
        .unwrap_or_default()
    }

    /// The most recent successful dictation, for Paste last; an assistant answer isn't one.
    pub fn last_ok(&self) -> Option<Entry> {
        let c = self.conn.lock();
        c.query_row(&format!("SELECT {COLS} FROM entries WHERE status='ok' AND text != '' AND mode != 'ask' ORDER BY id DESC LIMIT 1"), [], row_to_entry)
            .optional()
            .ok()
            .flatten()
    }

    /// The latest successful entries of one kind, newest first: assistant answers (`asks`), or
    /// everything else (dictations and Edit results), for the pill's Recent list and its Answers.
    /// `except` are left out, as in `counts`.
    pub fn recent(&self, asks: bool, limit: i64, except: &[i64]) -> Vec<Entry> {
        let left_out = left_out(except);
        let c = self.conn.lock();
        let kind = if asks { "mode = 'ask'" } else { "mode != 'ask'" };
        let Ok(mut st) = c.prepare(&format!("SELECT {COLS} FROM entries WHERE {kind} AND status='ok' AND TRIM(text) != ''{left_out} ORDER BY id DESC LIMIT ?1")) else {
            return vec![];
        };
        st.query_map(params![limit], row_to_entry).map(|it| it.filter_map(Result::ok).collect()).unwrap_or_default()
    }

    pub fn delete(&self, id: i64) -> Option<String> {
        let audio = self.get(id).map(|e| e.audio_path);
        let _ = self.conn.lock().execute("DELETE FROM entries WHERE id=?1", [id]);
        audio.filter(|p| !p.is_empty())
    }

    /// Delete an entry only if it is still the one made at `created_at`: the delete that waited
    /// on an Undo. Returns whether a row went, and its recording to remove. Entry ids are never
    /// given out twice (AUTOINCREMENT), so the stamp is a second check, not the only one.
    pub fn delete_made(&self, id: i64, created_at: &str) -> (bool, Option<String>) {
        let c = self.conn.lock();
        let audio: Option<String> =
            c.query_row("SELECT audio_path FROM entries WHERE id=?1 AND created_at=?2", params![id, created_at], |r| r.get(0)).optional().ok().flatten();
        let gone = c.execute("DELETE FROM entries WHERE id=?1 AND created_at=?2", params![id, created_at]).unwrap_or(0) > 0;
        (gone, audio.filter(|p| gone && !p.is_empty()))
    }

    pub fn clear(&self) {
        let _ = self.conn.lock().execute_batch("DELETE FROM entries; VACUUM;");
    }

    /// Delete entries older than `days` (0 keeps everything). Returns audio files to remove.
    pub fn prune(&self, days: u32) -> Vec<String> {
        if days == 0 {
            return vec![];
        }
        let c = self.conn.lock();
        let cutoff = format!("-{days} days");
        let paths: Vec<String> = c
            .prepare("SELECT audio_path FROM entries WHERE created_at < strftime('%Y-%m-%dT%H:%M:%fZ','now', ?1) AND audio_path != ''")
            .and_then(|mut s| s.query_map([&cutoff], |r| r.get(0)).map(|it| it.filter_map(Result::ok).collect()))
            .unwrap_or_default();
        let _ = c.execute("DELETE FROM entries WHERE created_at < strftime('%Y-%m-%dT%H:%M:%fZ','now', ?1)", [&cutoff]);
        paths
    }

    /// Home's figures. `except` are left out of every one, as in `counts`.
    pub fn stats(&self, except: &[i64]) -> Stats {
        let left_out = left_out(except);
        let c = self.conn.lock();
        let mut s = Stats::default();
        let ok = format!("status='ok' AND mode='dictate'{left_out}");
        let _ = c.query_row(
            &format!("SELECT COALESCE(SUM(words),0), COUNT(*), COALESCE(SUM(duration_ms),0), COALESCE(SUM(cost),0) FROM entries WHERE {ok}"),
            [],
            |r| {
                s.total_words = r.get(0)?;
                s.total_dictations = r.get(1)?;
                let dur: i64 = r.get(2)?;
                s.total_cost = r.get(3)?;
                if dur > 0 {
                    s.avg_wpm = s.total_words as f64 / (dur as f64 / 60_000.0);
                    let typing_min = s.total_words as f64 / 40.0;
                    s.minutes_saved = (typing_min - dur as f64 / 60_000.0).max(0.0);
                }
                Ok(())
            },
        );
        // A 2-day UTC lower bound lets SQLite use idx_entries_created before the local-date check,
        // covering every UTC offset (-12..+14) without a full table scan.
        s.words_today = c
            .query_row(
                &format!(
                    "SELECT COALESCE(SUM(words),0) FROM entries
                     WHERE {ok} AND created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now','-2 days') AND date(created_at,'localtime') = date('now','localtime')"
                ),
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        s.words_week = c
            .query_row(&format!("SELECT COALESCE(SUM(words),0) FROM entries WHERE {ok} AND created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now','-7 days')"), [], |r| r.get(0))
            .unwrap_or(0);
        s.daily = c
            .prepare(&format!(
                "SELECT date(created_at,'localtime') d, SUM(words) FROM entries WHERE {ok} AND created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now','-371 days') GROUP BY d ORDER BY d"
            ))
            .and_then(|mut st| st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))).map(|it| it.filter_map(Result::ok).collect()))
            .unwrap_or_default();
        let mut lat: Vec<i64> = c
            .prepare(&format!("SELECT total_ms FROM entries WHERE status='ok' AND total_ms > 0{left_out} ORDER BY id DESC LIMIT 200"))
            .and_then(|mut st| st.query_map([], |r| r.get(0)).map(|it| it.filter_map(Result::ok).collect()))
            .unwrap_or_default();
        lat.sort_unstable();
        s.median_latency_ms = lat.get(lat.len() / 2).copied().unwrap_or(0);
        s.streak_days = streak(&s.daily);
        // Home's Activity card: when in the day you dictate, and where the words go. Both windows
        // count whole local days, like `daily`, so the card can take shares from its sums. The
        // created_at bound lets the index do the work before the local-date test.
        s.hours = vec![0; 24];
        if let Ok(mut st) = c.prepare(&format!(
            "SELECT CAST(strftime('%H', created_at, 'localtime') AS INTEGER) h, SUM(words) FROM entries
             WHERE {ok} AND created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now','-92 days') AND date(created_at,'localtime') > date('now','localtime','-90 days')
             GROUP BY h"
        )) {
            if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))) {
                for (h, w) in rows.filter_map(Result::ok) {
                    if let Some(slot) = usize::try_from(h).ok().and_then(|h| s.hours.get_mut(h)) {
                        *slot = w;
                    }
                }
            }
        }
        s.apps = c
            .prepare(&format!(
                "SELECT app, MAX(process), SUM(words) w FROM entries
                 WHERE {ok} AND app != '' AND created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now','-32 days') AND date(created_at,'localtime') > date('now','localtime','-30 days')
                 GROUP BY app ORDER BY w DESC LIMIT 3"
            ))
            .and_then(|mut st| {
                st.query_map([], |r| Ok(AppWords { app: r.get(0)?, process: r.get(1)?, words: r.get(2)? })).map(|it| it.filter_map(Result::ok).collect())
            })
            .unwrap_or_default();
        // The same words by local day and hour, for the grid of when each day's words were said:
        // twelve whole weeks, like the widest window the activity plot draws.
        s.day_hours = c
            .prepare(&format!(
                "SELECT date(created_at,'localtime') d, CAST(strftime('%H', created_at, 'localtime') AS INTEGER) h, SUM(words) FROM entries
                 WHERE {ok} AND created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now','-86 days') AND date(created_at,'localtime') > date('now','localtime','-84 days')
                 GROUP BY d, h ORDER BY d, h"
            ))
            .and_then(|mut st| {
                st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))).map(|it| it.filter_map(Result::ok).collect())
            })
            .unwrap_or_default();
        // The last fourteen local days, one row a day: words, time spoken, and the mean wait from
        // release to text (over the entries that recorded one).
        s.fortnight = c
            .prepare(&format!(
                "SELECT date(created_at,'localtime') d, SUM(words), SUM(duration_ms), CAST(COALESCE(AVG(NULLIF(total_ms,0)),0) AS INTEGER) FROM entries
                 WHERE {ok} AND created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now','-16 days') AND date(created_at,'localtime') > date('now','localtime','-14 days')
                 GROUP BY d ORDER BY d"
            ))
            .and_then(|mut st| {
                st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?)))
                    .map(|it| it.filter_map(Result::ok).collect())
            })
            .unwrap_or_default();
        s
    }
}

/// Consecutive days with dictation, ending today or yesterday.
fn streak(daily: &[(String, i64)]) -> i64 {
    use chrono::{Local, NaiveDate};
    let days: std::collections::BTreeSet<NaiveDate> = daily.iter().filter_map(|(d, _)| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()).collect();
    let today = Local::now().date_naive();
    let mut day = if days.contains(&today) { today } else { today.pred_opt().unwrap_or(today) };
    let mut n = 0;
    while days.contains(&day) {
        n += 1;
        day = match day.pred_opt() {
            Some(d) => d,
            None => break,
        };
    }
    n
}

pub fn word_count(s: &str) -> i64 {
    s.split_whitespace().count() as i64
}

/// Replaces the history at `path` with eleven weeks of made-up dictations, edits and answers.
/// Only the sandbox seed test calls it; every sentence here is invented.
#[cfg(test)]
pub fn seed_made_up(path: &std::path::Path) {
    const SAID: &[(&str, &str, &str, &str, &str)] = &[
        ("um so I think we should ship the build on Thursday, no wait, Friday, because uh the installer still needs signing", "I think we should ship the build on Friday, because the installer still needs signing.", "Slack", "slack.exe", "Chat"),
        ("rename the function to parse config and you know make it return a result type instead of throwing", "Rename the function to parseConfig and make it return a Result type instead of throwing.", "Visual Studio Code", "Code.exe", "Code & terminals"),
        ("dear anna thank you for the the draft I've added my notes on sections two and three", "Dear Anna, thank you for the draft. I've added my notes on sections two and three.", "Word", "WINWORD.EXE", "Email"),
        ("git commit dash m fix the overlay flicker", "git commit -m \"fix the overlay flicker\"", "Windows Terminal", "WindowsTerminal.exe", "Code & terminals"),
        ("call the printer company about the invoice", "Call the printer company about the invoice.", "Notion", "Notion.exe", ""),
        ("so basically the plan for the offsite is we leave on Tuesday morning and uh we come back Thursday night", "The plan for the offsite: we leave on Tuesday morning and come back Thursday night.", "Outlook", "OUTLOOK.EXE", "Email"),
        ("can you send me the the latest numbers for the lisbon store before the the review", "Can you send me the latest numbers for the Lisbon store before the review?", "Slack", "slack.exe", "Chat"),
        ("add a unit test for the empty list case and one for a list with a single item", "Add a unit test for the empty list case and one for a list with a single item.", "Visual Studio Code", "Code.exe", "Code & terminals"),
    ];
    const ASKED: &[(&str, &str, &str)] = &[
        ("what's the weather in lisbon tomorrow", "Tomorrow in Lisbon: sunny, 21° in the afternoon, a light breeze off the river.", "Chrome"),
        ("how do I undo my last commit but keep the changes", "Run git reset --soft HEAD~1. It moves the branch back one commit and leaves every change staged.", "Visual Studio Code"),
        ("what's on my calendar this afternoon", "Two things this afternoon: the design review at 2:00 and a call with Priya at 4:30.", "Outlook"),
    ];
    // A small fixed generator, so every seeded sandbox holds the same history.
    let mut seed: u32 = 0x5eed_1234;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let h = History::open(path).expect("open sandbox history");
    h.clear();
    let c = h.conn.lock();
    let now = chrono::Utc::now();
    for day in (0..77).rev() {
        let date = now - chrono::Duration::days(day);
        let weekend = matches!(chrono::Datelike::weekday(&date), chrono::Weekday::Sat | chrono::Weekday::Sun);
        let quiet = rand() % 9 == 0;
        let n = if quiet { 0 } else if weekend { 1 + rand() % 4 } else { 5 + rand() % 12 };
        // Today is still under way: keep it lighter than a full day.
        let n = if day == 0 { n.min(7).max(4) } else { n };
        for k in 0..n {
            let hour = [9, 10, 10, 11, 14, 15, 15, 16, 17, 20, 21, 8][(rand() % 12) as usize];
            let when = date.date_naive().and_hms_opt(hour, rand() % 60, rand() % 60).unwrap();
            // Keep today's entries in the past.
            let when = if day == 0 { (now - chrono::Duration::minutes(12 + 53 * k as i64)).naive_utc() } else { when };
            let created = when.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
            let pick = rand();
            if pick % 7 == 0 {
                let (q, a, app) = ASKED[(pick / 7) as usize % ASKED.len()];
                let _ = c.execute(
                    "INSERT INTO entries (created_at, mode, raw, text, app, process, style, duration_ms, words, stt_model, stt_ms, llm_ms, total_ms, status, cost) VALUES (?1,'ask',?2,?3,?4,'',?5,?6,?7,'nvidia/nemotron-3.5-transcribe',?8,?9,?10,'ok',?11)",
                    params![created, q, a, app, "", 2600, word_count(a), 430, 1400, 1900, 0.0034],
                );
                continue;
            }
            let (raw, text, app, process, style) = SAID[(pick / 7) as usize % SAID.len()];
            // Long sessions repeat the sentence, so the word counts vary the way real days do.
            let reps = 1 + (rand() % 5) as usize;
            let text = vec![text; reps].join(" ");
            let raw = vec![raw; reps].join(" ");
            let words = word_count(&text);
            let failed = pick % 61 == 0;
            let mode = if pick % 11 == 0 { "command" } else { "dictate" };
            let stt = 300 + (rand() % 260) as i64;
            let llm = 420 + (rand() % 420) as i64;
            let _ = c.execute(
                "INSERT INTO entries (created_at, mode, raw, text, app, process, style, duration_ms, words, stt_model, stt_ms, llm_ms, total_ms, status, error, cost) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,'nvidia/nemotron-3.5-transcribe',?10,?11,?12,?13,?14,?15)",
                params![
                    created,
                    mode,
                    if failed { "" } else { raw.as_str() },
                    if failed { "" } else { text.as_str() },
                    app,
                    process,
                    style,
                    words * 400,
                    if failed { 0 } else { words },
                    stt,
                    llm,
                    stt + llm + 190,
                    if failed { "failed" } else { "ok" },
                    if failed { "OpenRouter timed out after 20 seconds." } else { "" },
                    0.0021
                ],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_list_stats() {
        let h = History::memory();
        let id = h.insert(&Entry { mode: "dictate".into(), text: "hello world".into(), words: 2, duration_ms: 1000, status: "ok".into(), total_ms: 500, ..Default::default() });
        assert!(id > 0);
        assert_eq!(h.list("", "", 10, 0).len(), 1);
        assert_eq!(h.list("world", "", 10, 0).len(), 1);
        assert_eq!(h.list("nope", "", 10, 0).len(), 0);
        let s = h.stats(&[]);
        assert_eq!(s.total_words, 2);
        assert_eq!(s.streak_days, 1);
        assert_eq!(s.median_latency_ms, 500);
        assert_eq!(h.last_ok().unwrap().text, "hello world");
        // The grid's one cell: today, at this hour, with both words.
        assert_eq!(s.day_hours.len(), 1);
        assert_eq!(s.day_hours[0].2, 2);
        assert!((0..24).contains(&s.day_hours[0].1));
        assert_eq!(s.day_hours[0].0, s.daily[0].0);
        // The fortnight's one day: its words, its second of speech, its half-second wait.
        assert_eq!(s.fortnight, vec![(s.daily[0].0.clone(), 2, 1000, 500)]);
    }

    #[test]
    fn kinds_filter_the_list_and_count_what_a_search_finds() {
        let h = History::memory();
        let put = |mode: &str, text: &str, status: &str| h.insert(&Entry { mode: mode.into(), text: text.into(), status: status.into(), ..Default::default() });
        put("dictate", "ship the build", "ok");
        put("dictate", "ship the fix", "ok");
        put("command", "make it shorter", "ok");
        put("ask", "the weather is fine", "ok");
        put("dictate", "", "failed");
        let texts = |kind: &str| h.list("", kind, 10, 0).into_iter().map(|e| e.text).collect::<Vec<_>>();
        assert_eq!(texts("").len(), 5);
        assert_eq!(texts("dictate"), ["", "ship the fix", "ship the build"]);
        assert_eq!(texts("command"), ["make it shorter"]);
        assert_eq!(texts("ask"), ["the weather is fine"]);
        assert_eq!(texts("failed"), [""]);
        assert_eq!(h.counts("", &[]), Counts { all: 5, dictate: 3, command: 1, ask: 1, failed: 1 });
        // A search narrows every count the same way it narrows the list.
        assert_eq!(h.counts("ship", &[]), Counts { all: 2, dictate: 2, command: 0, ask: 0, failed: 0 });
        assert_eq!(h.list("ship", "ask", 10, 0).len(), 0);
        assert_eq!(h.counts("nothing like this", &[]), Counts::default());
        // A kind is matched as a value, never spliced into the query.
        assert_eq!(h.list("", "x' OR '1'='1", 10, 0).len(), 0);
    }

    #[test]
    fn counts_leave_out_entries_whose_delete_is_waiting() {
        let h = History::memory();
        let put = |mode: &str, text: &str, status: &str| h.insert(&Entry { mode: mode.into(), text: text.into(), status: status.into(), ..Default::default() });
        let a = put("dictate", "ship the build", "ok");
        let b = put("ask", "the weather is fine", "ok");
        let c = put("dictate", "", "failed");
        assert_eq!(h.counts("", &[a]), Counts { all: 2, dictate: 1, command: 0, ask: 1, failed: 1 });
        // A failed entry leaves both its kind and Failed.
        assert_eq!(h.counts("", &[c]), Counts { all: 2, dictate: 1, command: 0, ask: 1, failed: 0 });
        assert_eq!(h.counts("", &[a, b, c]), Counts::default());
        // Under a search too, and an id that is not there changes nothing.
        assert_eq!(h.counts("ship", &[a]), Counts::default());
        assert_eq!(h.counts("", &[9999]), h.counts("", &[]));
    }

    #[test]
    fn a_waiting_delete_takes_only_the_entry_it_was_shown_for() {
        let h = History::memory();
        let id = h.insert(&Entry { mode: "dictate".into(), text: "first".into(), status: "ok".into(), audio_path: "a.wav".into(), ..Default::default() });
        let made = h.get(id).unwrap().created_at;
        // Another stamp is another entry: nothing goes, and no recording is handed back.
        assert_eq!(h.delete_made(id, "2020-01-01T00:00:00.000Z"), (false, None));
        assert!(h.get(id).is_some());
        assert_eq!(h.delete_made(id, &made), (true, Some("a.wav".into())));
        assert!(h.get(id).is_none());
        assert_eq!(h.delete_made(id, &made), (false, None));
    }

    #[test]
    fn an_entry_id_is_never_given_out_twice() {
        let h = History::memory();
        let put = |text: &str| h.insert(&Entry { mode: "dictate".into(), text: text.into(), status: "ok".into(), ..Default::default() });
        let a = put("one");
        let b = put("two");
        // Deleting the newest entry does not free its id, and neither does Clear history.
        h.delete(b);
        let c = put("three");
        assert!(c > b && b > a);
        h.clear();
        assert!(put("four") > c);
    }

    #[test]
    fn recent_keeps_dictations_and_answers_apart() {
        let h = History::memory();
        let put = |mode: &str, text: &str, status: &str| h.insert(&Entry { mode: mode.into(), text: text.into(), status: status.into(), ..Default::default() });
        put("dictate", "first dictation", "ok");
        put("ask", "an answer", "ok");
        put("command", "an edit", "ok");
        put("dictate", "", "ok");
        put("dictate", "failed one", "error");
        put("ask", "second answer", "ok");
        let texts = |v: Vec<Entry>| v.into_iter().map(|e| e.text).collect::<Vec<_>>();
        assert_eq!(texts(h.recent(false, 10, &[])), ["an edit", "first dictation"]);
        assert_eq!(texts(h.recent(true, 10, &[])), ["second answer", "an answer"]);
        assert_eq!(texts(h.recent(true, 1, &[])), ["second answer"]);
    }

    #[test]
    fn recent_and_stats_leave_out_entries_whose_delete_is_waiting() {
        let h = History::memory();
        let put = |mode: &str, text: &str, words: i64, total_ms: i64| {
            h.insert(&Entry { mode: mode.into(), text: text.into(), words, duration_ms: 1000, total_ms, status: "ok".into(), ..Default::default() })
        };
        let a = put("dictate", "first dictation", 2, 400);
        let b = put("dictate", "second dictation", 3, 900);
        let q = put("ask", "an answer", 2, 0);
        let texts = |v: Vec<Entry>| v.into_iter().map(|e| e.text).collect::<Vec<_>>();
        // The pill's Recent and Answers drop the waiting row; the limit counts what is left.
        assert_eq!(texts(h.recent(false, 1, &[b])), ["first dictation"]);
        assert_eq!(texts(h.recent(true, 10, &[q])), Vec::<String>::new());
        assert_eq!(texts(h.recent(false, 10, &[q])), ["second dictation", "first dictation"]);
        // Home's figures lose its words, its day and its wait.
        let s = h.stats(&[b]);
        assert_eq!((s.total_words, s.total_dictations, s.words_today), (2, 1, 2));
        assert_eq!(s.median_latency_ms, 400);
        assert_eq!(s.fortnight[0].1, 2);
        let s = h.stats(&[a, b]);
        assert_eq!((s.total_words, s.total_dictations, s.streak_days), (0, 0, 0));
        assert!(s.daily.is_empty() && s.day_hours.is_empty() && s.apps.is_empty());
        // An id that is not there changes nothing.
        assert_eq!(h.stats(&[9999]).total_words, h.stats(&[]).total_words);
    }

    #[test]
    fn paste_last_skips_answers_and_search_takes_backslashes() {
        let h = History::memory();
        h.insert(&Entry { mode: "dictate".into(), text: r"saved to C:\Users\you\Documents".into(), status: "ok".into(), ..Default::default() });
        h.insert(&Entry { mode: "ask".into(), text: "It's sunny.".into(), status: "ok".into(), ..Default::default() });
        assert_eq!(h.last_ok().unwrap().text, r"saved to C:\Users\you\Documents");
        assert_eq!(h.list(r"C:\Users", "", 10, 0).len(), 1);
        assert_eq!(h.list(r"me\", "", 10, 0).len(), 0);
        assert_eq!(h.list("50%", "", 10, 0).len(), 0);
    }

    #[test]
    fn stats_hours_and_apps() {
        let h = History::memory();
        let put = |app: &str, process: &str, words: i64, mode: &str| {
            h.insert(&Entry { mode: mode.into(), app: app.into(), process: process.into(), words, duration_ms: 1000, status: "ok".into(), ..Default::default() })
        };
        put("Slack", "slack.exe", 5, "dictate");
        put("Code", "Code.exe", 3, "dictate");
        put("Slack", "slack.exe", 2, "dictate");
        put("Word", "WINWORD.EXE", 40, "ask"); // questions aren't dictation
        let old = put("Word", "WINWORD.EXE", 50, "dictate");
        h.conn.lock().execute("UPDATE entries SET created_at = strftime('%Y-%m-%dT%H:%M:%fZ','now','-120 days') WHERE id = ?1", [old]).unwrap();
        let s = h.stats(&[]);
        assert_eq!(s.hours.len(), 24);
        assert_eq!(s.hours.iter().sum::<i64>(), 10);
        let now = chrono::Local::now().format("%H").to_string().parse::<usize>().unwrap();
        // the inserts land in this hour, unless the clock turned between them and the read
        assert!(s.hours[now] == 10 || s.hours[(now + 23) % 24] > 0);
        assert_eq!(s.apps.len(), 2);
        assert_eq!((s.apps[0].app.as_str(), s.apps[0].process.as_str(), s.apps[0].words), ("Slack", "slack.exe", 7));
        assert_eq!((s.apps[1].app.as_str(), s.apps[1].words), ("Code", 3));
    }
}
