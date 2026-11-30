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

impl History {
    pub fn open(path: &std::path::Path) -> anyhow::Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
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

    pub fn list(&self, query: &str, limit: i64, offset: i64) -> Vec<Entry> {
        let c = self.conn.lock();
        // The escape character itself first, so a search like `C:\Users` matches literally.
        let like = format!("%{}%", query.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let Ok(mut st) = c.prepare(&format!(
            "SELECT {COLS} FROM entries WHERE (?1 = '' OR text LIKE ?2 ESCAPE '\\' OR raw LIKE ?2 ESCAPE '\\' OR app LIKE ?2 ESCAPE '\\')
             ORDER BY id DESC LIMIT ?3 OFFSET ?4"
        )) else {
            return vec![];
        };
        st.query_map(params![query, like, limit, offset], row_to_entry).map(|it| it.filter_map(Result::ok).collect()).unwrap_or_default()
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
    pub fn recent(&self, asks: bool, limit: i64) -> Vec<Entry> {
        let c = self.conn.lock();
        let kind = if asks { "mode = 'ask'" } else { "mode != 'ask'" };
        let Ok(mut st) = c.prepare(&format!("SELECT {COLS} FROM entries WHERE {kind} AND status='ok' AND TRIM(text) != '' ORDER BY id DESC LIMIT ?1")) else {
            return vec![];
        };
        st.query_map(params![limit], row_to_entry).map(|it| it.filter_map(Result::ok).collect()).unwrap_or_default()
    }

    pub fn delete(&self, id: i64) -> Option<String> {
        let audio = self.get(id).map(|e| e.audio_path);
        let _ = self.conn.lock().execute("DELETE FROM entries WHERE id=?1", [id]);
        audio.filter(|p| !p.is_empty())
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

    pub fn stats(&self) -> Stats {
        let c = self.conn.lock();
        let mut s = Stats::default();
        let ok = "status='ok' AND mode='dictate'";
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
        s.words_today = c
            .query_row(&format!("SELECT COALESCE(SUM(words),0) FROM entries WHERE {ok} AND date(created_at,'localtime') = date('now','localtime')"), [], |r| r.get(0))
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
            .prepare("SELECT total_ms FROM entries WHERE status='ok' AND total_ms > 0 ORDER BY id DESC LIMIT 200")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_list_stats() {
        let h = History::memory();
        let id = h.insert(&Entry { mode: "dictate".into(), text: "hello world".into(), words: 2, duration_ms: 1000, status: "ok".into(), total_ms: 500, ..Default::default() });
        assert!(id > 0);
        assert_eq!(h.list("", 10, 0).len(), 1);
        assert_eq!(h.list("world", 10, 0).len(), 1);
        assert_eq!(h.list("nope", 10, 0).len(), 0);
        let s = h.stats();
        assert_eq!(s.total_words, 2);
        assert_eq!(s.streak_days, 1);
        assert_eq!(s.median_latency_ms, 500);
        assert_eq!(h.last_ok().unwrap().text, "hello world");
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
        assert_eq!(texts(h.recent(false, 10)), ["an edit", "first dictation"]);
        assert_eq!(texts(h.recent(true, 10)), ["second answer", "an answer"]);
        assert_eq!(texts(h.recent(true, 1)), ["second answer"]);
    }

    #[test]
    fn paste_last_skips_answers_and_search_takes_backslashes() {
        let h = History::memory();
        h.insert(&Entry { mode: "dictate".into(), text: r"saved to C:\Users\you\Documents".into(), status: "ok".into(), ..Default::default() });
        h.insert(&Entry { mode: "ask".into(), text: "It's sunny.".into(), status: "ok".into(), ..Default::default() });
        assert_eq!(h.last_ok().unwrap().text, r"saved to C:\Users\you\Documents");
        assert_eq!(h.list(r"C:\Users", 10, 0).len(), 1);
        assert_eq!(h.list(r"me\", 10, 0).len(), 0);
        assert_eq!(h.list("50%", 10, 0).len(), 0);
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
        let s = h.stats();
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
