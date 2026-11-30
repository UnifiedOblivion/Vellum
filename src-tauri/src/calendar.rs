//! The assistant's calendar, in whichever calendar the user picked in Connectors → Calendar:
//! Google Calendar, Microsoft (Outlook.com and Microsoft 365, through Graph), or one kept on this
//! PC in calendar.db.
//!
//! Google and Microsoft sign in in the browser: authorization code with PKCE, redirected to a
//! loopback port (the listener is mcp.rs's). Client IDs are built in from VELLUM_GOOGLE_CLIENT_ID,
//! VELLUM_GOOGLE_CLIENT_SECRET and VELLUM_MS_CLIENT_ID, or typed under Advanced when a build has
//! none. Refresh tokens are encrypted to the Windows user with DPAPI, like connector tokens.
//!
//! The model works in local wall-clock time ("YYYY-MM-DDTHH:MM"); this module converts to what each
//! service wants (RFC 3339 with the offset for Google, UTC or the Windows zone name for Graph).
//! Events the model lists get short numbers, so it never has to repeat a 150-character Graph id.

use crate::settings::{CalendarSettings, Settings};
use crate::tools::ToolOutput;
use base64::Engine;
use chrono::{DateTime, Local, LocalResult, NaiveDate, NaiveDateTime, TimeZone, Utc};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
const GOOGLE_AUTH: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN: &str = "https://oauth2.googleapis.com/token";
const GOOGLE_API: &str = "https://www.googleapis.com/calendar/v3";
/// Events on any calendar, plus reading the calendar list for the default-calendar picker.
const GOOGLE_SCOPES: &str = "https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/calendar.readonly";
const MS_AUTH: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/authorize";
const MS_TOKEN: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/token";
const GRAPH: &str = "https://graph.microsoft.com/v1.0";
/// openid and profile only add the account name to the sign-in answer (the id token).
const MS_SCOPES: &str = "openid profile offline_access Calendars.ReadWrite";
/// File kind for the encrypted sign-ins in %APPDATA%\Vellum\connectors (google.calendar,
/// microsoft.calendar, and google-client.calendar for a client secret typed under Advanced).
const SECRET_KIND: &str = "calendar";
const GOOGLE_SECRET_ID: &str = "google-client";
/// Most events one list hands the model.
const MAX_LISTED: usize = 25;

static HTTP: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .gzip(true)
        .build()
        .expect("http client")
});

/// Events changed (by the assistant or the app): the alert loop looks again.
static CHANGED: Lazy<tokio::sync::Notify> = Lazy::new(tokio::sync::Notify::new);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Google,
    Microsoft,
    Local,
}

impl Provider {
    pub fn from(s: &str) -> Option<Self> {
        match s {
            "google" => Some(Self::Google),
            "microsoft" => Some(Self::Microsoft),
            "local" => Some(Self::Local),
            _ => None,
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Microsoft => "microsoft",
            Self::Local => "local",
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Google => "Google Calendar",
            Self::Microsoft => "the Microsoft (Outlook) calendar",
            Self::Local => "Vellum's calendar on this PC",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Events and local time
// ---------------------------------------------------------------------------------------------

/// One event, in local wall-clock time. All-day events run from midnight on their first day to
/// midnight after their last (the end is exclusive, as in iCalendar and both services).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    /// The provider's id (a number for events on this PC).
    #[serde(default)]
    pub id: String,
    pub title: String,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub notes: String,
    /// Guests' email addresses.
    #[serde(default)]
    pub attendees: Vec<String>,
    /// The event's page in Google Calendar or Outlook on the web.
    #[serde(default)]
    pub link: String,
}

fn midnight(d: NaiveDate) -> NaiveDateTime {
    d.and_hms_opt(0, 0, 0).expect("midnight exists")
}

/// A local wall-clock time placed in `tz`. A time skipped by a clock change moves forward an hour;
/// a repeated one takes its first occurrence.
fn place<Tz: TimeZone>(tz: &Tz, t: NaiveDateTime) -> DateTime<Tz> {
    match tz.from_local_datetime(&t) {
        LocalResult::Single(x) => x,
        LocalResult::Ambiguous(a, _) => a,
        LocalResult::None => tz.from_local_datetime(&(t + chrono::Duration::hours(1))).earliest().unwrap_or_else(|| tz.from_utc_datetime(&t)),
    }
}

/// "2026-11-28T13:00:00+01:00": a local time as RFC 3339 with the zone's offset on that date.
pub(crate) fn rfc3339_in<Tz: TimeZone>(tz: &Tz, t: NaiveDateTime) -> String
where
    Tz::Offset: std::fmt::Display,
{
    place(tz, t).format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

pub(crate) fn rfc3339(t: NaiveDateTime) -> String {
    rfc3339_in(&Local, t)
}

fn to_utc(t: NaiveDateTime) -> NaiveDateTime {
    place(&Local, t).with_timezone(&Utc).naive_utc()
}

fn from_utc(t: NaiveDateTime) -> NaiveDateTime {
    Utc.from_utc_datetime(&t).with_timezone(&Local).naive_local()
}

/// "2026-11-28T13:00" (seconds and a space instead of the T are fine too) as a local time, an
/// RFC 3339 time with an offset converted to local time, or "2026-11-28" as a date (true).
pub(crate) fn parse_when(s: &str) -> Option<(NaiveDateTime, bool)> {
    let s = s.trim();
    for f in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(t) = NaiveDateTime::parse_from_str(s, f) {
            return Some((t, false));
        }
    }
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return Some((t.with_timezone(&Local).naive_local(), false));
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok().map(|d| (midnight(d), true))
}

/// The Windows time zone name ("W. Europe Standard Time"), which Graph takes for all-day events.
fn windows_tz() -> Option<String> {
    use windows::Win32::System::Time::{GetDynamicTimeZoneInformation, DYNAMIC_TIME_ZONE_INFORMATION};
    let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
    if unsafe { GetDynamicTimeZoneInformation(&mut z) } == u32::MAX {
        return None;
    }
    let end = z.TimeZoneKeyName.iter().position(|c| *c == 0).unwrap_or(z.TimeZoneKeyName.len());
    let name = String::from_utf16_lossy(&z.TimeZoneKeyName[..end]).trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// The time of day in the user's clock format ("1:00 PM" or "13:00").
fn hm(t: NaiveDateTime) -> String {
    crate::formats::time(t.time())
}

/// "Friday 28 November from 1:00 PM to 2:00 PM", for spoken confirmations.
fn when_words(e: &Event) -> String {
    let day = |t: NaiveDateTime| t.format("%A %-d %B").to_string();
    if e.all_day {
        let last = e.end.date().pred_opt().unwrap_or(e.start.date()).max(e.start.date());
        if last == e.start.date() {
            format!("all day on {}", day(e.start))
        } else {
            format!("all day from {} to {}", day(e.start), day(midnight(last)))
        }
    } else if e.start.date() == e.end.date() {
        format!("on {} from {} to {}", day(e.start), hm(e.start), hm(e.end))
    } else {
        format!("from {} {} to {} {}", day(e.start), hm(e.start), day(e.end), hm(e.end))
    }
}

/// "[3] Fri 28 Nov 13:00–14:00: Lunch with Maya · Café Rex · 2 guests", one line of a list.
fn list_line(n: u32, e: &Event) -> String {
    let when = if e.all_day {
        let last = e.end.date().pred_opt().unwrap_or(e.start.date()).max(e.start.date());
        if last == e.start.date() {
            format!("{} all day", e.start.format("%a %-d %b"))
        } else {
            format!("{}–{} all day", e.start.format("%a %-d %b"), last.format("%a %-d %b"))
        }
    } else if e.start.date() == e.end.date() {
        format!("{} {}–{}", e.start.format("%a %-d %b"), hm(e.start), hm(e.end))
    } else {
        format!("{} {} – {} {}", e.start.format("%a %-d %b"), hm(e.start), e.end.format("%a %-d %b"), hm(e.end))
    };
    let mut l = format!("[{n}] {when}: {}", e.title);
    if !e.location.is_empty() {
        l.push_str(&format!(" · {}", e.location));
    }
    match e.attendees.len() {
        0 => {}
        1 => l.push_str(" · 1 guest"),
        k => l.push_str(&format!(" · {k} guests")),
    }
    l
}

fn short_when(e: &Event) -> String {
    if e.all_day {
        e.start.format("%a %-d %b").to_string()
    } else {
        format!("{} {}", e.start.format("%a"), hm(e.start))
    }
}

// ---------------------------------------------------------------------------------------------
// Reading the model's arguments
// ---------------------------------------------------------------------------------------------

fn text_arg(args: &Value, k: &str) -> Option<String> {
    args.get(k).and_then(|v| v.as_str()).map(|s| s.trim().to_string())
}

fn attendees_arg(args: &Value) -> Result<Vec<String>, String> {
    let raw: Vec<String> = match args.get("attendees") {
        Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str()).map(|s| s.trim().to_string()).collect(),
        Some(Value::String(s)) => s.split([',', ';']).map(|x| x.trim().to_string()).collect(),
        _ => vec![],
    };
    let list: Vec<String> = raw.into_iter().filter(|s| !s.is_empty()).collect();
    if let Some(bad) = list.iter().find(|a| !a.contains('@') || a.contains(' ')) {
        return Err(format!("attendees must be email addresses; \"{bad}\" isn't one. Ask the user for the address, or leave the guest out."));
    }
    Ok(list)
}

fn confirmed(args: &Value) -> bool {
    args.get("confirmed").and_then(|v| v.as_bool()).unwrap_or(false)
}

/// Where an event ends: `end` (for an all-day event, its last day), else `duration_minutes`, else
/// the default length (one day for all-day events).
fn end_from(args: &Value, start: NaiveDateTime, all_day: bool, default_minutes: u32) -> Result<NaiveDateTime, String> {
    if let Some(raw) = text_arg(args, "end").filter(|s| !s.is_empty()) {
        let (e, _) = parse_when(&raw).ok_or("end must be local time YYYY-MM-DDTHH:MM (or YYYY-MM-DD, the last day of an all-day event)")?;
        let e = if all_day { midnight(e.date()) + chrono::Duration::days(1) } else { e };
        if e <= start {
            return Err("end must be after start".into());
        }
        return Ok(e);
    }
    let mins = args.get("duration_minutes").and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))).filter(|m| *m > 0);
    if all_day {
        let days = mins.map(|m| (m + 1439) / 1440).unwrap_or(1).max(1);
        return Ok(start + chrono::Duration::days(days));
    }
    Ok(start + chrono::Duration::minutes(mins.unwrap_or(default_minutes.max(5) as i64)))
}

/// The model gave a new end or length.
fn has_end(args: &Value) -> bool {
    text_arg(args, "end").is_some_and(|s| !s.is_empty()) || args.get("duration_minutes").is_some_and(|v| v.as_f64().is_some_and(|m| m > 0.0))
}

/// A new event from calendar_add's arguments.
pub(crate) fn draft(args: &Value, default_minutes: u32) -> Result<Event, String> {
    let title = text_arg(args, "title").unwrap_or_default();
    if title.is_empty() {
        return Err("title is required".into());
    }
    let raw = text_arg(args, "start").unwrap_or_default();
    let (start, date_only) = parse_when(&raw).ok_or("start must be local time YYYY-MM-DDTHH:MM, or YYYY-MM-DD for an all-day event")?;
    let all_day = args.get("all_day").and_then(|v| v.as_bool()).unwrap_or(date_only);
    let start = if all_day { midnight(start.date()) } else { start };
    let end = end_from(args, start, all_day, default_minutes)?;
    Ok(Event {
        id: String::new(),
        title,
        start,
        end,
        all_day,
        location: text_arg(args, "location").unwrap_or_default(),
        notes: text_arg(args, "notes").unwrap_or_default(),
        attendees: attendees_arg(args)?,
        link: String::new(),
    })
}

/// `old` with calendar_update's changes. Moving the start keeps the event's length unless a new
/// end or duration comes with it.
pub(crate) fn amend(old: &Event, args: &Value, default_minutes: u32) -> Result<Event, String> {
    let mut e = old.clone();
    if let Some(t) = text_arg(args, "title").filter(|t| !t.is_empty()) {
        e.title = t;
    }
    if let Some(l) = text_arg(args, "location") {
        e.location = l;
    }
    if let Some(n) = text_arg(args, "notes") {
        e.notes = n;
    }
    let want_all_day = args.get("all_day").and_then(|v| v.as_bool());
    let start_raw = text_arg(args, "start").filter(|s| !s.is_empty());
    if let Some(raw) = start_raw {
        let (t, date_only) = parse_when(&raw).ok_or("start must be local time YYYY-MM-DDTHH:MM, or YYYY-MM-DD for an all-day event")?;
        let all_day = want_all_day.unwrap_or(date_only);
        e.all_day = all_day;
        e.start = if all_day { midnight(t.date()) } else { t };
        e.end = if has_end(args) || all_day != old.all_day { end_from(args, e.start, all_day, default_minutes)? } else { e.start + (old.end - old.start) };
    } else if let Some(all_day) = want_all_day.filter(|a| *a != old.all_day) {
        if !all_day {
            return Err("give start (and end) as well when changing an all-day event to a timed one".into());
        }
        e.all_day = true;
        e.start = midnight(old.start.date());
        e.end = end_from(args, e.start, true, default_minutes)?;
    } else if has_end(args) {
        e.end = end_from(args, e.start, e.all_day, default_minutes)?;
    }
    if e.end <= e.start {
        return Err("end must be after start".into());
    }
    Ok(e)
}

// ---------------------------------------------------------------------------------------------
// Short numbers for listed events
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct Refs {
    next: u32,
    items: Vec<(u32, Provider, String)>,
}

static REFS: Lazy<Mutex<Refs>> = Lazy::new(Default::default);

fn ref_for(p: Provider, id: &str) -> u32 {
    let mut r = REFS.lock();
    if let Some((n, _, _)) = r.items.iter().find(|(_, q, i)| *q == p && i == id) {
        return *n;
    }
    r.next += 1;
    let n = r.next;
    r.items.push((n, p, id.to_string()));
    if r.items.len() > 500 {
        r.items.remove(0);
    }
    n
}

/// The provider id behind a listed number, or an id the model passed whole.
fn resolve(p: Provider, raw: Option<&Value>) -> Result<String, String> {
    let n = match raw {
        Some(Value::Number(n)) => n.as_u64(),
        Some(Value::String(s)) => {
            let s = s.trim().trim_start_matches('[').trim_end_matches(']');
            match s.parse::<u64>() {
                Ok(n) => Some(n),
                Err(_) if !s.is_empty() => return Ok(s.to_string()),
                Err(_) => None,
            }
        }
        _ => None,
    };
    let Some(n) = n else { return Err("id is required: the [number] from calendar_list".into()) };
    REFS.lock()
        .items
        .iter()
        .find(|(k, q, _)| *k as u64 == n && *q == p)
        .map(|(_, _, id)| id.clone())
        .ok_or_else(|| format!("There's no event [{n}]; call calendar_list to find it first."))
}

// ---------------------------------------------------------------------------------------------
// The calendar on this PC
// ---------------------------------------------------------------------------------------------

pub struct Store {
    conn: Mutex<Connection>,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS events (
  id INTEGER PRIMARY KEY,
  title TEXT NOT NULL,
  start TEXT NOT NULL,
  end TEXT NOT NULL,
  all_day INTEGER NOT NULL DEFAULT 0,
  location TEXT NOT NULL DEFAULT '',
  notes TEXT NOT NULL DEFAULT '',
  attendees TEXT NOT NULL DEFAULT '[]',
  alerted INTEGER NOT NULL DEFAULT 0,
  created TEXT NOT NULL,
  -- When the alert was last set up: on adding, and when the start moves.
  armed TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS events_start ON events(start);
";

fn fmt(t: &NaiveDateTime) -> String {
    t.format("%Y-%m-%dT%H:%M:%S").to_string()
}

fn unfmt(s: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").unwrap_or_default()
}

impl Store {
    pub fn open(path: &std::path::Path) -> anyhow::Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    #[cfg(test)]
    pub fn memory() -> Self {
        let conn = Connection::open_in_memory().expect("in-memory database");
        conn.execute_batch(SCHEMA).expect("calendar schema");
        Self { conn: Mutex::new(conn) }
    }

    fn row(r: &rusqlite::Row) -> rusqlite::Result<Event> {
        let attendees: String = r.get(7)?;
        Ok(Event {
            id: r.get::<_, i64>(0)?.to_string(),
            title: r.get(1)?,
            start: unfmt(&r.get::<_, String>(2)?),
            end: unfmt(&r.get::<_, String>(3)?),
            all_day: r.get::<_, i64>(4)? != 0,
            location: r.get(5)?,
            notes: r.get(6)?,
            attendees: serde_json::from_str(&attendees).unwrap_or_default(),
            link: String::new(),
        })
    }

    const COLS: &'static str = "id, title, start, end, all_day, location, notes, attendees";

    pub fn add(&self, e: &Event) -> i64 {
        let c = self.conn.lock();
        let _ = c.execute(
            "INSERT INTO events (title, start, end, all_day, location, notes, attendees, created, armed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![
                e.title,
                fmt(&e.start),
                fmt(&e.end),
                e.all_day as i64,
                e.location,
                e.notes,
                serde_json::to_string(&e.attendees).unwrap_or_else(|_| "[]".into()),
                fmt(&Local::now().naive_local())
            ],
        );
        c.last_insert_rowid()
    }

    pub fn get(&self, id: i64) -> Option<Event> {
        let c = self.conn.lock();
        c.query_row(&format!("SELECT {} FROM events WHERE id = ?1", Self::COLS), params![id], Self::row).ok()
    }

    /// Replace an event; a new start time arms its alert again.
    pub fn update(&self, id: i64, e: &Event) -> bool {
        let c = self.conn.lock();
        c.execute(
            "UPDATE events SET title = ?1, alerted = CASE WHEN start = ?2 THEN alerted ELSE 0 END, armed = CASE WHEN start = ?2 THEN armed ELSE ?9 END, \
             start = ?2, end = ?3, all_day = ?4, location = ?5, notes = ?6, attendees = ?7 WHERE id = ?8",
            params![
                e.title,
                fmt(&e.start),
                fmt(&e.end),
                e.all_day as i64,
                e.location,
                e.notes,
                serde_json::to_string(&e.attendees).unwrap_or_else(|_| "[]".into()),
                id,
                fmt(&Local::now().naive_local())
            ],
        )
        .map(|n| n > 0)
        .unwrap_or(false)
    }

    pub fn delete(&self, id: i64) -> bool {
        self.conn.lock().execute("DELETE FROM events WHERE id = ?1", params![id]).map(|n| n > 0).unwrap_or(false)
    }

    /// Events overlapping [from, to), soonest first.
    pub fn between(&self, from: &NaiveDateTime, to: &NaiveDateTime) -> Vec<Event> {
        let c = self.conn.lock();
        let Ok(mut st) = c.prepare(&format!("SELECT {} FROM events WHERE start < ?2 AND end > ?1 ORDER BY start, id", Self::COLS)) else { return vec![] };
        st.query_map(params![fmt(from), fmt(to)], Self::row).map(|rows| rows.filter_map(Result::ok).collect()).unwrap_or_default()
    }

    /// Timed events still waiting for their alert, each with when its alert is due: `lead` before
    /// the start, or at the start for an event added (or moved) inside that window, so an alert
    /// never talks over the assistant confirming the event it just added.
    fn waiting(&self, lead: chrono::Duration) -> Vec<(Event, NaiveDateTime)> {
        let c = self.conn.lock();
        let Ok(mut st) = c.prepare(&format!("SELECT {}, armed FROM events WHERE alerted = 0 AND all_day = 0 ORDER BY start", Self::COLS)) else { return vec![] };
        st.query_map([], |r| {
            let e = Self::row(r)?;
            let armed = unfmt(&r.get::<_, String>(8)?);
            let at = if armed > e.start - lead { e.start } else { e.start - lead };
            Ok((e, at))
        })
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    /// Events whose alert is due at `now`. The hook a reminders system can call: say each one,
    /// then `mark_alerted`.
    pub fn due_alerts(&self, now: &NaiveDateTime, lead: chrono::Duration) -> Vec<Event> {
        self.waiting(lead).into_iter().filter(|(_, at)| at <= now).map(|(e, _)| e).collect()
    }

    pub fn mark_alerted(&self, id: i64) {
        let _ = self.conn.lock().execute("UPDATE events SET alerted = 1 WHERE id = ?1", params![id]);
    }

    /// When the next alert is due.
    pub fn next_alert_at(&self, lead: chrono::Duration) -> Option<NaiveDateTime> {
        self.waiting(lead).into_iter().map(|(_, at)| at).min()
    }
}

static LOCAL: Lazy<Option<Store>> = Lazy::new(|| match Store::open(&crate::settings::data_dir().join("calendar.db")) {
    Ok(s) => Some(s),
    Err(e) => {
        log::error!("calendar: local store unavailable ({e})");
        None
    }
});

/// The calendar kept on this PC (calendar.db in Vellum's data folder).
pub fn local() -> Option<&'static Store> {
    LOCAL.as_ref()
}

// ---------------------------------------------------------------------------------------------
// Sign-in: OAuth 2.0 authorization code with PKCE on a loopback redirect
// ---------------------------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Default)]
struct Tokens {
    refresh: String,
    access: String,
    /// Unix seconds when `access` stops working.
    expires: i64,
    email: String,
}

fn load_tokens(p: Provider) -> Option<Tokens> {
    crate::mcp::read_secret(p.key(), SECRET_KIND).and_then(|s| serde_json::from_str::<Tokens>(&s).ok()).filter(|t| !t.refresh.is_empty())
}

fn save_tokens(p: Provider, t: &Tokens) -> Result<(), String> {
    let s = serde_json::to_string(t).map_err(|e| e.to_string())?;
    crate::mcp::write_secret(p.key(), SECRET_KIND, &s).map_err(|e| e.to_string())
}

struct Client {
    id: String,
    secret: Option<String>,
}

fn non_empty(s: Option<&str>) -> Option<String> {
    s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

fn built_in(p: Provider) -> bool {
    match p {
        Provider::Google => non_empty(option_env!("VELLUM_GOOGLE_CLIENT_ID")).is_some(),
        Provider::Microsoft => non_empty(option_env!("VELLUM_MS_CLIENT_ID")).is_some(),
        Provider::Local => true,
    }
}

/// The OAuth client for a provider: built into this copy of Vellum, or typed under Advanced.
fn client(p: Provider, cal: &CalendarSettings) -> Option<Client> {
    match p {
        Provider::Google => {
            let id = non_empty(option_env!("VELLUM_GOOGLE_CLIENT_ID")).or_else(|| non_empty(Some(&cal.google_client_id)))?;
            let secret = non_empty(option_env!("VELLUM_GOOGLE_CLIENT_SECRET")).or_else(|| crate::mcp::read_secret(GOOGLE_SECRET_ID, SECRET_KIND).filter(|s| !s.is_empty()));
            Some(Client { id, secret })
        }
        Provider::Microsoft => {
            let id = non_empty(option_env!("VELLUM_MS_CLIENT_ID")).or_else(|| non_empty(Some(&cal.microsoft_client_id)))?;
            Some(Client { id, secret: None })
        }
        Provider::Local => None,
    }
}

fn random_bytes(n: usize) -> Option<Vec<u8>> {
    use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    let mut b = vec![0u8; n];
    unsafe { BCryptGenRandom(BCRYPT_ALG_HANDLE::default(), &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_ok().then_some(b)
}

fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.is_ok().then_some(out)
}

fn b64url(b: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

/// A random URL-safe string from `n` random bytes (PKCE verifier, OAuth state).
fn random_token(n: usize) -> Option<String> {
    random_bytes(n).map(|b| b64url(&b))
}

/// PKCE S256: BASE64URL(SHA256(verifier)).
pub(crate) fn challenge(verifier: &str) -> Option<String> {
    sha256(verifier.as_bytes()).map(|h| b64url(&h))
}

/// The redirect URI each service is registered with, on the port Vellum is listening on. Google
/// desktop clients take any 127.0.0.1 port; Microsoft ignores the port of a localhost redirect.
pub(crate) fn redirect_uri(p: Provider, port: u16) -> String {
    match p {
        Provider::Google => format!("http://127.0.0.1:{port}"),
        _ => format!("http://localhost:{port}"),
    }
}

pub(crate) fn auth_url(p: Provider, client_id: &str, redirect: &str, challenge: &str, state: &str) -> String {
    let mut u = url::Url::parse(if p == Provider::Google { GOOGLE_AUTH } else { MS_AUTH }).expect("auth url");
    {
        let mut q = u.query_pairs_mut();
        q.append_pair("client_id", client_id)
            .append_pair("redirect_uri", redirect)
            .append_pair("response_type", "code")
            .append_pair("scope", if p == Provider::Google { GOOGLE_SCOPES } else { MS_SCOPES })
            .append_pair("state", state)
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256");
        if p == Provider::Google {
            // A refresh token every time, even when this account signed in before.
            q.append_pair("access_type", "offline").append_pair("prompt", "consent");
        } else {
            q.append_pair("response_mode", "query").append_pair("prompt", "select_account");
        }
    }
    u.into()
}

pub(crate) enum Grant<'a> {
    Code { code: &'a str, verifier: &'a str, redirect: &'a str },
    Refresh(&'a str),
}

/// The form body for the token endpoint.
fn token_form(p: Provider, c: &Client, g: &Grant) -> String {
    let mut f = url::form_urlencoded::Serializer::new(String::new());
    f.append_pair("client_id", &c.id);
    if let Some(s) = &c.secret {
        f.append_pair("client_secret", s);
    }
    if p == Provider::Microsoft {
        f.append_pair("scope", MS_SCOPES);
    }
    match g {
        Grant::Code { code, verifier, redirect } => {
            f.append_pair("grant_type", "authorization_code").append_pair("code", code).append_pair("code_verifier", verifier).append_pair("redirect_uri", redirect);
        }
        Grant::Refresh(r) => {
            f.append_pair("grant_type", "refresh_token").append_pair("refresh_token", r);
        }
    }
    f.finish()
}

enum TokenFail {
    /// The refresh token was revoked or expired: sign in again.
    Rejected,
    Other(String),
}

async fn token_call(p: Provider, c: &Client, g: &Grant<'_>) -> Result<Value, TokenFail> {
    let url = if p == Provider::Google { GOOGLE_TOKEN } else { MS_TOKEN };
    let resp = HTTP
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(token_form(p, c, g))
        .send()
        .await
        .map_err(|e| TokenFail::Other(format!("Network error: {}", short(&e.to_string()))))?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if status.is_success() && v["access_token"].is_string() {
        return Ok(v);
    }
    let code = v["error"].as_str().unwrap_or_default();
    if code == "invalid_grant" || code == "interaction_required" {
        return Err(TokenFail::Rejected);
    }
    let desc = v["error_description"].as_str().unwrap_or(code);
    Err(TokenFail::Other(if desc.is_empty() { format!("Sign-in server returned {status}") } else { short(desc) }))
}

fn now_secs() -> i64 {
    Utc::now().timestamp()
}

/// A claim from a JWT's payload. The token came straight from the token endpoint over TLS, so it
/// isn't verified again here; it only names the account.
pub(crate) fn jwt_claim(jwt: &str, claim: &str) -> Option<String> {
    let payload = jwt.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    v[claim].as_str().map(str::to_string)
}

static SIGNING: Lazy<Mutex<std::collections::HashSet<&'static str>>> = Lazy::new(Default::default);

fn missing_client(p: Provider) -> String {
    match p {
        Provider::Google => "Google sign-in requires an OAuth client ID and secret. Add them under Advanced.".into(),
        _ => "Microsoft sign-in requires an application (client) ID. Add it under Advanced.".into(),
    }
}

/// Sign in in the browser and keep the refresh token. Returns the account's email address.
pub async fn sign_in(p: Provider, cal: &CalendarSettings) -> Result<String, String> {
    if p == Provider::Local {
        return Err("The local calendar does not require sign-in.".into());
    }
    let c = client(p, cal).ok_or_else(|| missing_client(p))?;
    if !SIGNING.lock().insert(p.key()) {
        return Err("Sign-in is already in progress. Finish in your browser.".into());
    }
    let r = sign_in_flow(p, &c).await;
    SIGNING.lock().remove(p.key());
    if r.is_ok() {
        log::info!("calendar: signed in to {}", p.key());
    }
    r
}

async fn sign_in_flow(p: Provider, c: &Client) -> Result<String, String> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = redirect_uri(p, port);
    let (Some(verifier), Some(state)) = (random_token(32), random_token(16)) else { return Err("Windows could not generate a sign-in token.".into()) };
    let ch = challenge(&verifier).ok_or("Windows could not hash the sign-in token.")?;
    let link = auth_url(p, &c.id, &redirect, &ch, &state);
    let opened = tokio::task::spawn_blocking(move || crate::tools::shell_open(&link)).await.unwrap_or(false);
    if !opened {
        return Err("Could not open your browser. Check your default browser in Windows Settings.".into());
    }
    let (mut sock, back) = tokio::time::timeout(SIGN_IN_TIMEOUT, crate::mcp::redirect_at(listener, port, "/")).await.map_err(|_| "Sign-in timed out. Try signing in again.".to_string())??;
    let Some(back) = back else {
        crate::mcp::reply(&mut sock, false).await;
        return Err("Sign-in was canceled or declined.".into());
    };
    let q: std::collections::HashMap<String, String> = url::Url::parse(&back).map(|u| u.query_pairs().into_owned().collect()).unwrap_or_default();
    if q.get("state") != Some(&state) {
        crate::mcp::reply(&mut sock, false).await;
        return Err("The sign-in response did not match this request. Try again.".into());
    }
    let Some(code) = q.get("code") else {
        crate::mcp::reply(&mut sock, false).await;
        return Err("Sign-in was canceled or declined.".into());
    };
    let got = token_call(p, c, &Grant::Code { code, verifier: &verifier, redirect: &redirect }).await;
    crate::mcp::reply(&mut sock, got.is_ok()).await;
    let v = got.map_err(|e| match e {
        TokenFail::Rejected => "The sign-in code was declined. Try again.".to_string(),
        TokenFail::Other(m) => format!("Sign-in failed: {m}"),
    })?;
    let mut t = Tokens {
        refresh: v["refresh_token"].as_str().unwrap_or_default().to_string(),
        access: v["access_token"].as_str().unwrap_or_default().to_string(),
        expires: now_secs() + v["expires_in"].as_i64().unwrap_or(3600),
        email: String::new(),
    };
    if t.refresh.is_empty() {
        return Err("Sign-in did not include a lasting session. Try signing in again.".into());
    }
    t.email = match p {
        Provider::Microsoft => v["id_token"].as_str().and_then(|j| jwt_claim(j, "preferred_username").or_else(|| jwt_claim(j, "email"))).unwrap_or_default(),
        // The primary calendar's id is the account's address.
        _ => {
            let mut u = url::Url::parse(GOOGLE_API).expect("api url");
            u.path_segments_mut().expect("base").extend(["users", "me", "calendarList", "primary"]);
            match HTTP.get(u).bearer_auth(&t.access).send().await {
                Ok(r) => r.json::<Value>().await.ok().and_then(|v| v["id"].as_str().map(str::to_string)).unwrap_or_default(),
                Err(_) => String::new(),
            }
        }
    };
    save_tokens(p, &t)?;
    Ok(t.email)
}

pub fn sign_out(p: Provider) {
    crate::mcp::delete_secret(p.key(), SECRET_KIND);
}

/// Keep (or, empty, forget) a Google client secret typed under Advanced. Encrypted like tokens.
pub fn set_google_secret(secret: &str) -> Result<(), String> {
    let s = secret.trim();
    if s.is_empty() {
        crate::mcp::delete_secret(GOOGLE_SECRET_ID, SECRET_KIND);
        return Ok(());
    }
    crate::mcp::write_secret(GOOGLE_SECRET_ID, SECRET_KIND, s).map_err(|e| e.to_string())
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    /// A client ID is available (built in or typed under Advanced).
    pub configured: bool,
    /// The client ID is built into this copy of Vellum, so Advanced isn't needed.
    pub built_in: bool,
    /// Google only: a client secret is available (built in or saved).
    pub has_secret: bool,
    pub signed_in: bool,
    pub email: String,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub google: Account,
    pub microsoft: Account,
}

pub fn status(cal: &CalendarSettings) -> Status {
    let acct = |p: Provider| {
        let c = client(p, cal);
        let t = load_tokens(p);
        Account {
            configured: c.is_some(),
            built_in: built_in(p),
            has_secret: c.as_ref().is_some_and(|c| c.secret.is_some()),
            signed_in: t.is_some(),
            email: t.map(|t| t.email).unwrap_or_default(),
        }
    };
    Status { google: acct(Provider::Google), microsoft: acct(Provider::Microsoft) }
}

// ---------------------------------------------------------------------------------------------
// Talking to Google Calendar and Microsoft Graph
// ---------------------------------------------------------------------------------------------

#[derive(Debug)]
pub(crate) enum CalError {
    NotChosen,
    NoClient(Provider),
    SignIn(Provider),
    NoStore,
    Failed(String),
}

impl CalError {
    /// For the model.
    fn tool_text(&self) -> String {
        match self {
            Self::NotChosen => "No calendar is set up yet. Tell the user to choose one in Connectors → Calendar: Google, Microsoft (Outlook) or one kept on this PC.".into(),
            Self::NoClient(p) => format!("Sign-in for {} isn't set up in this copy of Vellum. Tell the user to finish it in Connectors → Calendar.", p.name()),
            Self::SignIn(p) => format!("Vellum isn't signed in to {}, or the sign-in expired. Tell the user to sign in under Connectors → Calendar.", p.name()),
            Self::NoStore => "The calendar on this PC couldn't be opened.".into(),
            Self::Failed(m) => m.clone(),
        }
    }
    /// For the app.
    fn ui_text(&self) -> String {
        match self {
            Self::NotChosen => "Choose a calendar first.".into(),
            Self::NoClient(p) => missing_client(*p),
            Self::SignIn(_) => "Sign in again to view your events.".into(),
            Self::NoStore => "Could not open the calendar on this PC.".into(),
            Self::Failed(m) => m.clone(),
        }
    }
    /// The overlay offers Connectors → Calendar for these.
    fn needs_settings(&self) -> bool {
        matches!(self, Self::NotChosen | Self::NoClient(_) | Self::SignIn(_))
    }
}

fn short(s: &str) -> String {
    let s = s.lines().next().unwrap_or_default();
    if s.chars().count() > 200 {
        format!("{}…", s.chars().take(200).collect::<String>())
    } else {
        s.to_string()
    }
}

struct Ctx<'a> {
    p: Provider,
    cal: &'a CalendarSettings,
    store: Option<&'a Store>,
}

impl Ctx<'_> {
    fn store(&self) -> Result<&Store, CalError> {
        self.store.ok_or(CalError::NoStore)
    }

    async fn access(&self, force: bool) -> Result<String, CalError> {
        let mut t = load_tokens(self.p).ok_or(CalError::SignIn(self.p))?;
        if !force && !t.access.is_empty() && t.expires > now_secs() + 60 {
            return Ok(t.access);
        }
        let c = client(self.p, self.cal).ok_or(CalError::NoClient(self.p))?;
        let v = token_call(self.p, &c, &Grant::Refresh(&t.refresh)).await.map_err(|e| match e {
            TokenFail::Rejected => CalError::SignIn(self.p),
            TokenFail::Other(m) => CalError::Failed(format!("Could not renew sign-in: {m}")),
        })?;
        t.access = v["access_token"].as_str().unwrap_or_default().to_string();
        t.expires = now_secs() + v["expires_in"].as_i64().unwrap_or(3600);
        // Microsoft hands out a new refresh token with each renewal.
        if let Some(r) = v["refresh_token"].as_str().filter(|r| !r.is_empty()) {
            t.refresh = r.to_string();
        }
        save_tokens(self.p, &t).map_err(CalError::Failed)?;
        Ok(t.access)
    }

    /// One API request, renewing the access token once if the service turns it away.
    async fn call(&self, method: reqwest::Method, url: url::Url, body: Option<&Value>) -> Result<Value, CalError> {
        for attempt in 0..2 {
            let token = self.access(attempt > 0).await?;
            let mut rb = HTTP.request(method.clone(), url.as_str()).bearer_auth(&token);
            if self.p == Provider::Microsoft {
                // Times come back in this PC's zone rather than UTC (all-day events stay on their day).
                if let Some(tz) = windows_tz() {
                    rb = rb.header("Prefer", format!("outlook.timezone=\"{tz}\""));
                }
            }
            if let Some(b) = body {
                rb = rb.json(b);
            }
            let resp = rb.send().await.map_err(|e| CalError::Failed(format!("Could not reach {}: {}", self.p.name(), short(&e.to_string()))))?;
            let status = resp.status().as_u16();
            if status == 401 && attempt == 0 {
                continue;
            }
            let text = resp.text().await.unwrap_or_default();
            if (200..300).contains(&status) {
                return Ok(if text.trim().is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(Value::Null) });
            }
            if status == 401 {
                return Err(CalError::SignIn(self.p));
            }
            let msg = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["error"]["message"].as_str().map(str::to_string)).unwrap_or_else(|| text.chars().take(200).collect());
            log::warn!("calendar {}: {status} {}", self.p.key(), short(&msg));
            return Err(CalError::Failed(match status {
                404 | 410 => "That event no longer exists.".into(),
                403 => format!("{} declined the request: {}", self.p.name(), short(&msg)),
                _ => format!("{} returned {status}: {}", self.p.name(), short(&msg)),
            }));
        }
        Err(CalError::SignIn(self.p))
    }

    fn google_events(&self, rest: &[&str]) -> url::Url {
        let cal = if self.cal.calendar_id.is_empty() { "primary" } else { self.cal.calendar_id.as_str() };
        let mut u = url::Url::parse(GOOGLE_API).expect("api url");
        u.path_segments_mut().expect("base").extend(["calendars", cal, "events"]).extend(rest);
        u
    }

    fn graph(&self, segs: &[&str]) -> url::Url {
        let mut u = url::Url::parse(GRAPH).expect("graph url");
        u.path_segments_mut().expect("base").extend(segs);
        u
    }

    /// Where Graph lists and creates events: the chosen calendar, or the default one.
    fn graph_calendar(&self, tail: &str) -> url::Url {
        if self.cal.calendar_id.is_empty() {
            self.graph(&["me", tail])
        } else {
            self.graph(&["me", "calendars", &self.cal.calendar_id, tail])
        }
    }

    async fn list(&self, from: NaiveDateTime, to: NaiveDateTime) -> Result<Vec<Event>, CalError> {
        match self.p {
            Provider::Local => Ok(self.store()?.between(&from, &to)),
            Provider::Google => {
                let mut u = self.google_events(&[]);
                u.query_pairs_mut()
                    .append_pair("timeMin", &rfc3339(from))
                    .append_pair("timeMax", &rfc3339(to))
                    .append_pair("singleEvents", "true")
                    .append_pair("orderBy", "startTime")
                    .append_pair("maxResults", "100");
                let v = self.call(reqwest::Method::GET, u, None).await?;
                Ok(v["items"].as_array().into_iter().flatten().filter_map(from_google).collect())
            }
            Provider::Microsoft => {
                let mut u = self.graph_calendar("calendarView");
                u.query_pairs_mut()
                    .append_pair("startDateTime", &rfc3339(from))
                    .append_pair("endDateTime", &rfc3339(to))
                    .append_pair("$orderby", "start/dateTime")
                    .append_pair("$top", "100")
                    .append_pair("$select", "id,subject,start,end,isAllDay,location,attendees,bodyPreview,webLink,isCancelled");
                let v = self.call(reqwest::Method::GET, u, None).await?;
                Ok(v["value"].as_array().into_iter().flatten().filter_map(from_graph).collect())
            }
        }
    }

    async fn get(&self, id: &str) -> Result<Event, CalError> {
        match self.p {
            Provider::Local => {
                let n: i64 = id.parse().map_err(|_| CalError::Failed("There's no such event on this PC.".into()))?;
                self.store()?.get(n).ok_or_else(|| CalError::Failed("That event no longer exists.".into()))
            }
            Provider::Google => {
                let v = self.call(reqwest::Method::GET, self.google_events(&[id]), None).await?;
                from_google(&v).ok_or_else(|| CalError::Failed("That event no longer exists.".into()))
            }
            Provider::Microsoft => {
                let v = self.call(reqwest::Method::GET, self.graph(&["me", "events", id]), None).await?;
                from_graph(&v).ok_or_else(|| CalError::Failed("That event no longer exists.".into()))
            }
        }
    }

    async fn create(&self, e: &Event) -> Result<Event, CalError> {
        match self.p {
            Provider::Local => {
                let id = self.store()?.add(e);
                Ok(Event { id: id.to_string(), ..e.clone() })
            }
            Provider::Google => {
                let mut u = self.google_events(&[]);
                u.query_pairs_mut().append_pair("sendUpdates", if e.attendees.is_empty() { "none" } else { "all" });
                let v = self.call(reqwest::Method::POST, u, Some(&google_body(e))).await?;
                Ok(from_google(&v).unwrap_or_else(|| Event { id: v["id"].as_str().unwrap_or_default().to_string(), ..e.clone() }))
            }
            Provider::Microsoft => {
                let v = self.call(reqwest::Method::POST, self.graph_calendar("events"), Some(&graph_body(e, windows_tz().as_deref()))).await?;
                Ok(from_graph(&v).unwrap_or_else(|| Event { id: v["id"].as_str().unwrap_or_default().to_string(), ..e.clone() }))
            }
        }
    }

    async fn update(&self, id: &str, old: &Event, new: &Event) -> Result<Event, CalError> {
        match self.p {
            Provider::Local => {
                let n: i64 = id.parse().map_err(|_| CalError::Failed("There's no such event on this PC.".into()))?;
                if !self.store()?.update(n, new) {
                    return Err(CalError::Failed("That event no longer exists.".into()));
                }
                Ok(new.clone())
            }
            Provider::Google => {
                let mut u = self.google_events(&[id]);
                u.query_pairs_mut().append_pair("sendUpdates", if new.attendees.is_empty() { "none" } else { "all" });
                let v = self.call(reqwest::Method::PATCH, u, Some(&google_patch(old, new))).await?;
                Ok(from_google(&v).unwrap_or_else(|| new.clone()))
            }
            Provider::Microsoft => {
                let v = self.call(reqwest::Method::PATCH, self.graph(&["me", "events", id]), Some(&graph_patch(old, new, windows_tz().as_deref()))).await?;
                Ok(from_graph(&v).unwrap_or_else(|| new.clone()))
            }
        }
    }

    async fn delete(&self, id: &str, notify: bool) -> Result<(), CalError> {
        match self.p {
            Provider::Local => {
                let n: i64 = id.parse().map_err(|_| CalError::Failed("There's no such event on this PC.".into()))?;
                if self.store()?.delete(n) {
                    Ok(())
                } else {
                    Err(CalError::Failed("That event no longer exists.".into()))
                }
            }
            Provider::Google => {
                let mut u = self.google_events(&[id]);
                u.query_pairs_mut().append_pair("sendUpdates", if notify { "all" } else { "none" });
                self.call(reqwest::Method::DELETE, u, None).await.map(|_| ())
            }
            // Deleting a meeting you organise sends the cancellation itself.
            Provider::Microsoft => self.call(reqwest::Method::DELETE, self.graph(&["me", "events", id]), None).await.map(|_| ()),
        }
    }
}

/// `{"date": ...}` for an all-day event, `{"dateTime": RFC 3339}` otherwise.
fn google_time(t: NaiveDateTime, all_day: bool) -> Value {
    if all_day {
        json!({ "date": t.format("%Y-%m-%d").to_string() })
    } else {
        json!({ "dateTime": rfc3339(t) })
    }
}

/// Insert body for Google Calendar's events.insert.
pub(crate) fn google_body(e: &Event) -> Value {
    let mut b = json!({ "summary": e.title, "start": google_time(e.start, e.all_day), "end": google_time(e.end, e.all_day) });
    if !e.location.is_empty() {
        b["location"] = json!(e.location);
    }
    if !e.notes.is_empty() {
        b["description"] = json!(e.notes);
    }
    if !e.attendees.is_empty() {
        b["attendees"] = json!(e.attendees.iter().map(|a| json!({ "email": a })).collect::<Vec<_>>());
    }
    b
}

/// Patch body for events.patch: only what changed. Switching between timed and all-day clears the
/// other field explicitly, since a patch merges.
pub(crate) fn google_patch(old: &Event, new: &Event) -> Value {
    let mut b = json!({});
    if new.title != old.title {
        b["summary"] = json!(new.title);
    }
    if new.location != old.location {
        b["location"] = json!(new.location);
    }
    if new.notes != old.notes {
        b["description"] = json!(new.notes);
    }
    if new.start != old.start || new.end != old.end || new.all_day != old.all_day {
        for (k, t) in [("start", new.start), ("end", new.end)] {
            let mut v = google_time(t, new.all_day);
            if new.all_day {
                v["dateTime"] = Value::Null;
            } else {
                v["date"] = Value::Null;
            }
            b[k] = v;
        }
    }
    b
}

/// Graph's dateTimeTimeZone. Timed events go in UTC; all-day ones need midnight in a named zone.
fn graph_time(t: NaiveDateTime, all_day: bool, tz: Option<&str>) -> Value {
    if all_day {
        json!({ "dateTime": t.format("%Y-%m-%dT00:00:00").to_string(), "timeZone": tz.unwrap_or("UTC") })
    } else {
        json!({ "dateTime": to_utc(t).format("%Y-%m-%dT%H:%M:%S").to_string(), "timeZone": "UTC" })
    }
}

/// Create body for Graph's POST /me/events.
pub(crate) fn graph_body(e: &Event, tz: Option<&str>) -> Value {
    let mut b = json!({
        "subject": e.title,
        "isAllDay": e.all_day,
        "start": graph_time(e.start, e.all_day, tz),
        "end": graph_time(e.end, e.all_day, tz),
    });
    if !e.location.is_empty() {
        b["location"] = json!({ "displayName": e.location });
    }
    if !e.notes.is_empty() {
        b["body"] = json!({ "contentType": "text", "content": e.notes });
    }
    if !e.attendees.is_empty() {
        b["attendees"] = json!(e.attendees.iter().map(|a| json!({ "emailAddress": { "address": a }, "type": "required" })).collect::<Vec<_>>());
    }
    b
}

/// Patch body for Graph's PATCH /me/events/{id}: only what changed.
pub(crate) fn graph_patch(old: &Event, new: &Event, tz: Option<&str>) -> Value {
    let mut b = json!({});
    if new.title != old.title {
        b["subject"] = json!(new.title);
    }
    if new.location != old.location {
        b["location"] = json!({ "displayName": new.location });
    }
    if new.notes != old.notes {
        b["body"] = json!({ "contentType": "text", "content": new.notes });
    }
    if new.start != old.start || new.end != old.end || new.all_day != old.all_day {
        b["isAllDay"] = json!(new.all_day);
        b["start"] = graph_time(new.start, new.all_day, tz);
        b["end"] = graph_time(new.end, new.all_day, tz);
    }
    b
}

pub(crate) fn from_google(v: &Value) -> Option<Event> {
    if v["status"] == "cancelled" {
        return None;
    }
    let time = |t: &Value| -> Option<(NaiveDateTime, bool)> {
        if let Some(d) = t["date"].as_str() {
            return NaiveDate::parse_from_str(d, "%Y-%m-%d").ok().map(|d| (midnight(d), true));
        }
        DateTime::parse_from_rfc3339(t["dateTime"].as_str()?).ok().map(|x| (x.with_timezone(&Local).naive_local(), false))
    };
    let (start, all_day) = time(&v["start"])?;
    let (end, _) = time(&v["end"]).unwrap_or((start, all_day));
    Some(Event {
        id: v["id"].as_str()?.to_string(),
        title: v["summary"].as_str().unwrap_or("(no title)").to_string(),
        start,
        end,
        all_day,
        location: v["location"].as_str().unwrap_or_default().to_string(),
        notes: v["description"].as_str().unwrap_or_default().to_string(),
        attendees: v["attendees"].as_array().into_iter().flatten().filter(|a| a["self"] != true).filter_map(|a| a["email"].as_str().map(str::to_string)).collect(),
        link: v["htmlLink"].as_str().unwrap_or_default().to_string(),
    })
}

fn is_utc(tz: &str) -> bool {
    matches!(tz, "UTC" | "Etc/UTC" | "Etc/GMT" | "tzone://Microsoft/Utc" | "Coordinated Universal Time")
}

pub(crate) fn from_graph(v: &Value) -> Option<Event> {
    if v["isCancelled"] == true {
        return None;
    }
    let all_day = v["isAllDay"].as_bool().unwrap_or(false);
    let time = |t: &Value| -> Option<NaiveDateTime> {
        let x = NaiveDateTime::parse_from_str(t["dateTime"].as_str()?, "%Y-%m-%dT%H:%M:%S%.f").ok()?;
        // Asked for in this PC's zone (the Prefer header); UTC when the zone couldn't be named.
        Some(if !all_day && is_utc(t["timeZone"].as_str().unwrap_or("UTC")) { from_utc(x) } else { x })
    };
    let start = time(&v["start"])?;
    let end = time(&v["end"]).unwrap_or(start);
    Some(Event {
        id: v["id"].as_str()?.to_string(),
        title: v["subject"].as_str().filter(|s| !s.is_empty()).unwrap_or("(no title)").to_string(),
        start,
        end,
        all_day,
        location: v["location"]["displayName"].as_str().unwrap_or_default().to_string(),
        notes: v["bodyPreview"].as_str().unwrap_or_default().trim().to_string(),
        attendees: v["attendees"].as_array().into_iter().flatten().filter_map(|a| a["emailAddress"]["address"].as_str().map(str::to_string)).collect(),
        link: v["webLink"].as_str().unwrap_or_default().to_string(),
    })
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CalendarInfo {
    pub id: String,
    pub name: String,
    pub primary: bool,
}

/// The calendars the signed-in account can add events to, main one first.
pub async fn calendars(p: Provider, cal: &CalendarSettings) -> Result<Vec<CalendarInfo>, String> {
    let ctx = Ctx { p, cal, store: None };
    let mut out = match p {
        Provider::Local => return Ok(vec![CalendarInfo { id: String::new(), name: "On this PC".into(), primary: true }]),
        Provider::Google => {
            let mut u = url::Url::parse(GOOGLE_API).expect("api url");
            u.path_segments_mut().expect("base").extend(["users", "me", "calendarList"]);
            u.query_pairs_mut().append_pair("minAccessRole", "writer").append_pair("maxResults", "100");
            let v = ctx.call(reqwest::Method::GET, u, None).await.map_err(|e| e.ui_text())?;
            v["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| {
                    let primary = c["primary"] == true;
                    Some(CalendarInfo {
                        // The main calendar is "primary" to the API whatever the account's address.
                        id: if primary { String::new() } else { c["id"].as_str()?.to_string() },
                        name: c["summaryOverride"].as_str().or(c["summary"].as_str()).unwrap_or("Calendar").to_string(),
                        primary,
                    })
                })
                .collect::<Vec<_>>()
        }
        Provider::Microsoft => {
            let mut u = ctx.graph(&["me", "calendars"]);
            u.query_pairs_mut().append_pair("$select", "id,name,isDefaultCalendar,canEdit").append_pair("$top", "100");
            let v = ctx.call(reqwest::Method::GET, u, None).await.map_err(|e| e.ui_text())?;
            v["value"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|c| c["canEdit"] != false)
                .filter_map(|c| {
                    let primary = c["isDefaultCalendar"] == true;
                    Some(CalendarInfo { id: if primary { String::new() } else { c["id"].as_str()?.to_string() }, name: c["name"].as_str().unwrap_or("Calendar").to_string(), primary })
                })
                .collect::<Vec<_>>()
        }
    };
    out.sort_by_key(|c| !c.primary);
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// The app: Connectors → Calendar
// ---------------------------------------------------------------------------------------------

fn ctx_for(s: &Settings) -> Result<Ctx<'_>, CalError> {
    let p = Provider::from(&s.calendar.provider).ok_or(CalError::NotChosen)?;
    Ok(Ctx { p, cal: &s.calendar, store: local() })
}

/// The next `days` days of events (from now, including any under way), for the Upcoming list.
pub async fn upcoming(s: &Settings, days: u32) -> Result<Vec<Event>, String> {
    let ctx = ctx_for(s).map_err(|e| e.ui_text())?;
    let now = Local::now().naive_local();
    let to = midnight(now.date()) + chrono::Duration::days(days.clamp(1, 60) as i64 + 1);
    ctx.list(now, to).await.map_err(|e| e.ui_text())
}

/// Delete from the app, which asked the user first.
pub async fn delete_from_app(s: &Settings, id: &str) -> Result<(), String> {
    let ctx = ctx_for(s).map_err(|e| e.ui_text())?;
    let old = ctx.get(id).await.map_err(|e| e.ui_text())?;
    ctx.delete(id, !old.attendees.is_empty()).await.map_err(|e| e.ui_text())?;
    CHANGED.notify_one();
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// iCalendar export ("Add to Windows Calendar")
// ---------------------------------------------------------------------------------------------

/// RFC 5545 TEXT escaping: backslash, semicolon, comma, and line breaks as \n.
pub(crate) fn ics_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\\n");
            }
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out
}

/// RFC 5545 folding: lines of at most 75 octets, continued after CRLF and one space, never
/// splitting a UTF-8 character.
pub(crate) fn ics_fold(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + line.len() / 70 * 3);
    let mut used = 0;
    for c in line.chars() {
        let n = c.len_utf8();
        if used + n > 75 {
            out.push_str("\r\n ");
            used = 1;
        }
        out.push(c);
        used += n;
    }
    out
}

/// One event as an .ics file: UTC times for timed events, DATE values for all-day ones.
pub(crate) fn ics(e: &Event, stamp: DateTime<Utc>) -> String {
    let utc = |t: NaiveDateTime| to_utc(t).format("%Y%m%dT%H%M%SZ").to_string();
    let uid: String = e.id.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).take(120).collect();
    let uid = if uid.is_empty() { format!("{}", stamp.timestamp_millis()) } else { uid };
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".into(),
        "PRODID:-//Vellum//Calendar//EN".into(),
        "CALSCALE:GREGORIAN".into(),
        "METHOD:PUBLISH".into(),
        "BEGIN:VEVENT".into(),
        format!("UID:{uid}@vellum"),
        format!("DTSTAMP:{}", stamp.format("%Y%m%dT%H%M%SZ")),
    ];
    if e.all_day {
        lines.push(format!("DTSTART;VALUE=DATE:{}", e.start.format("%Y%m%d")));
        lines.push(format!("DTEND;VALUE=DATE:{}", e.end.format("%Y%m%d")));
    } else {
        lines.push(format!("DTSTART:{}", utc(e.start)));
        lines.push(format!("DTEND:{}", utc(e.end)));
    }
    lines.push(format!("SUMMARY:{}", ics_escape(&e.title)));
    if !e.location.is_empty() {
        lines.push(format!("LOCATION:{}", ics_escape(&e.location)));
    }
    if !e.notes.is_empty() {
        lines.push(format!("DESCRIPTION:{}", ics_escape(&e.notes)));
    }
    lines.extend(["END:VEVENT".to_string(), "END:VCALENDAR".to_string()]);
    let mut out = String::new();
    for l in lines {
        out.push_str(&ics_fold(&l));
        out.push_str("\r\n");
    }
    out
}

/// Write the event as an .ics file and open it, which hands it to the calendar app Windows uses
/// for .ics files (Outlook, the Calendar app, ...).
pub async fn export(e: Event) -> Result<(), String> {
    let dir = std::env::temp_dir().join("Vellum");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name: String = e.title.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).take(60).collect::<String>().trim().to_string();
    let path = dir.join(format!("{}.ics", if name.is_empty() { "Event" } else { &name }));
    std::fs::write(&path, ics(&e, Utc::now())).map_err(|e| e.to_string())?;
    let target = path.to_string_lossy().to_string();
    let opened = tokio::task::spawn_blocking(move || crate::tools::shell_open(&target)).await.unwrap_or(false);
    if opened {
        Ok(())
    } else {
        Err("No app is set in Windows to open calendar (.ics) files. Choose a default app for .ics files in Windows Settings.".into())
    }
}

// ---------------------------------------------------------------------------------------------
// Assistant tools
// ---------------------------------------------------------------------------------------------

pub fn is_calendar(name: &str) -> bool {
    matches!(name, "calendar_add" | "calendar_list" | "calendar_update" | "calendar_delete")
}

pub fn label(name: &str) -> Option<&'static str> {
    Some(match name {
        "calendar_add" => "Adding to calendar…",
        "calendar_list" => "Checking calendar…",
        "calendar_update" => "Updating event…",
        "calendar_delete" => "Deleting event…",
        _ => return None,
    })
}

/// The system prompt's lines about the calendar.
pub fn prompt(s: &Settings) -> String {
    match Provider::from(&s.calendar.provider) {
        None => "No calendar is set up. If the user asks about their calendar, tell them they can choose one in Connectors → Calendar.\n".into(),
        Some(p) => format!(
            "The user's calendar is {}. Use calendar_list for what's on and calendar_add to add events, with local times worked out from today's date. \
             To change or delete an event, find it with calendar_list and use its [number]. Add guests only by email address.\n",
            p.name()
        ),
    }
}

pub fn schemas(s: &Settings) -> Vec<Value> {
    let which = Provider::from(&s.calendar.provider).map(|p| p.name()).unwrap_or("the user's calendar (none set up yet)");
    let f = |name: &str, desc: String, params: Value| json!({ "type": "function", "function": { "name": name, "description": desc, "parameters": params } });
    let when = "Local time YYYY-MM-DDTHH:MM, or YYYY-MM-DD for an all-day event";
    let confirm = json!({ "type": "boolean", "description": "True only after the user said yes to the question this tool returned." });
    vec![
        f(
            "calendar_add",
            format!("Add an event to {which}. With attendees, invitations are sent, so it asks the user first."),
            json!({ "type": "object", "properties": {
                "title": { "type": "string" },
                "start": { "type": "string", "description": when },
                "end": { "type": "string", "description": "Local end time; for an all-day event, the last day YYYY-MM-DD. Omit to use duration_minutes or the default length." },
                "duration_minutes": { "type": "integer", "minimum": 1 },
                "all_day": { "type": "boolean" },
                "location": { "type": "string" },
                "notes": { "type": "string" },
                "attendees": { "type": "array", "items": { "type": "string" }, "description": "Guests' email addresses" },
                "confirmed": confirm,
            }, "required": ["title", "start"] }),
        ),
        f(
            "calendar_list",
            format!("List events in {which} with their [numbers]. Defaults to today and tomorrow; with query and no dates, the next 60 days."),
            json!({ "type": "object", "properties": {
                "from": { "type": "string", "description": "Local YYYY-MM-DD or YYYY-MM-DDTHH:MM" },
                "to": { "type": "string", "description": "Local YYYY-MM-DD (that whole day included) or YYYY-MM-DDTHH:MM" },
                "query": { "type": "string", "description": "Words to look for in titles, places and notes" },
            } }),
        ),
        f(
            "calendar_update",
            format!("Change an event in {which}: its title, time, place or notes. Moving the start keeps the length unless end or duration_minutes is given."),
            json!({ "type": "object", "properties": {
                "id": { "type": "string", "description": "The event's [number] from calendar_list" },
                "title": { "type": "string" },
                "start": { "type": "string", "description": when },
                "end": { "type": "string" },
                "duration_minutes": { "type": "integer", "minimum": 1 },
                "all_day": { "type": "boolean" },
                "location": { "type": "string" },
                "notes": { "type": "string" },
                "confirmed": confirm,
            }, "required": ["id"] }),
        ),
        f(
            "calendar_delete",
            format!("Delete an event from {which}. Always asks the user first."),
            json!({ "type": "object", "properties": {
                "id": { "type": "string", "description": "The event's [number] from calendar_list" },
                "confirmed": confirm,
            }, "required": ["id"] }),
        ),
    ]
}

/// What a calendar tool did, beyond its result for the model.
pub(crate) struct Outcome {
    pub out: ToolOutput,
    /// Events changed: refresh the app's list and the alert loop.
    pub changed: bool,
    /// Offer Connectors → Calendar on the answer card.
    pub offer: bool,
}

fn done(content: String, summary: String, changed: bool) -> Outcome {
    Outcome { out: ToolOutput::done(content, summary), changed, offer: false }
}

fn fail(content: impl Into<String>) -> Outcome {
    Outcome { out: ToolOutput::fail(content), changed: false, offer: false }
}

fn failed(e: CalError) -> Outcome {
    Outcome { out: ToolOutput::fail(e.tool_text()), changed: false, offer: e.needs_settings() }
}

fn ask(q: String) -> Outcome {
    fail(format!("needs_confirmation: {q}"))
}

/// Run a calendar tool against the chosen calendar. `store` is the calendar on this PC.
pub(crate) async fn execute(s: &Settings, store: Option<&Store>, name: &str, args: &Value) -> Outcome {
    let Some(p) = Provider::from(&s.calendar.provider) else { return failed(CalError::NotChosen) };
    let ctx = Ctx { p, cal: &s.calendar, store };
    let r = match name {
        "calendar_add" => add(&ctx, args).await,
        "calendar_list" => list(&ctx, args).await,
        "calendar_update" => update(&ctx, args).await,
        "calendar_delete" => delete(&ctx, args).await,
        _ => return fail(format!("unknown calendar tool {name}")),
    };
    r.unwrap_or_else(failed)
}

async fn add(ctx: &Ctx<'_>, args: &Value) -> Result<Outcome, CalError> {
    let e = match draft(args, ctx.cal.event_minutes) {
        Ok(e) => e,
        Err(m) => return Ok(fail(m)),
    };
    if !e.attendees.is_empty() && !confirmed(args) {
        return Ok(ask(format!("Should I add \"{}\" {} and send invitations to {}?", e.title, when_words(&e), e.attendees.join(", "))));
    }
    let made = ctx.create(&e).await?;
    let n = ref_for(ctx.p, &made.id);
    Ok(done(format!("added [{n}] \"{}\" {} to {}", made.title, when_words(&made), ctx.p.name()), format!("Added · {}", short_when(&made)), true))
}

fn range_end(raw: &str) -> Option<NaiveDateTime> {
    parse_when(raw).map(|(t, date_only)| if date_only { t + chrono::Duration::days(1) } else { t })
}

async fn list(ctx: &Ctx<'_>, args: &Value) -> Result<Outcome, CalError> {
    let now = Local::now().naive_local();
    let today = midnight(now.date());
    let query = text_arg(args, "query").unwrap_or_default().to_lowercase();
    let from_arg = text_arg(args, "from").filter(|s| !s.is_empty());
    let from = match &from_arg {
        Some(raw) => match parse_when(raw) {
            Some((t, _)) => t,
            None => return Ok(fail("from must be YYYY-MM-DD or YYYY-MM-DDTHH:MM")),
        },
        None if !query.is_empty() => now,
        None => today,
    };
    let to = match text_arg(args, "to").filter(|s| !s.is_empty()) {
        Some(raw) => match range_end(&raw) {
            Some(t) => t,
            None => return Ok(fail("to must be YYYY-MM-DD or YYYY-MM-DDTHH:MM")),
        },
        None if !query.is_empty() => from + chrono::Duration::days(60),
        // "What's on Friday?": that day.
        None if from_arg.is_some() => midnight(from.date()) + chrono::Duration::days(1),
        // Today and tomorrow.
        None => today + chrono::Duration::days(2),
    };
    if to <= from {
        return Ok(fail("to must be after from"));
    }
    let mut events = ctx.list(from, to).await?;
    if !query.is_empty() {
        events.retain(|e| format!("{} {} {}", e.title, e.location, e.notes).to_lowercase().contains(&query));
    }
    let last = to - chrono::Duration::minutes(1);
    let span = format!("{} {} to {} {}", from.format("%a %-d %b"), hm(from), last.format("%a %-d %b"), hm(last));
    if events.is_empty() {
        let what = if query.is_empty() { "No events".to_string() } else { format!("No events matching \"{query}\"") };
        return Ok(done(format!("{what} in {} from {span}.", ctx.p.name()), "Calendar · no events".into(), false));
    }
    let n = events.len();
    let mut text = format!("{n} event{} in {} from {span} (times are local):\n", if n == 1 { "" } else { "s" }, ctx.p.name());
    for e in events.iter().take(MAX_LISTED) {
        text.push_str(&list_line(ref_for(ctx.p, &e.id), e));
        text.push('\n');
    }
    if n > MAX_LISTED {
        text.push_str(&format!("…and {} more; narrow the range to see them.\n", n - MAX_LISTED));
    }
    Ok(done(text, format!("Calendar · {n} event{}", if n == 1 { "" } else { "s" }), false))
}

async fn update(ctx: &Ctx<'_>, args: &Value) -> Result<Outcome, CalError> {
    let id = match resolve(ctx.p, args.get("id")) {
        Ok(id) => id,
        Err(m) => return Ok(fail(m)),
    };
    let old = ctx.get(&id).await?;
    let new = match amend(&old, args, ctx.cal.event_minutes) {
        Ok(e) => e,
        Err(m) => return Ok(fail(m)),
    };
    if new == old {
        return Ok(fail("nothing to change: give a new title, start, end, place or notes"));
    }
    if !old.attendees.is_empty() && !confirmed(args) {
        let n = old.attendees.len();
        let what = if (new.start, new.end, new.all_day) != (old.start, old.end, old.all_day) {
            format!("move \"{}\" to {}", old.title, when_words(&new).trim_start_matches("on "))
        } else if new.title != old.title {
            format!("rename \"{}\" to \"{}\"", old.title, new.title)
        } else {
            format!("change the details of \"{}\"", old.title)
        };
        return Ok(ask(format!("Should I {what}? {n} guest{} will get the update.", if n == 1 { "" } else { "s" })));
    }
    let saved = ctx.update(&id, &old, &new).await?;
    let n = ref_for(ctx.p, &saved.id);
    Ok(done(format!("updated [{n}]: now \"{}\" {}", saved.title, when_words(&saved)), "Event updated".into(), true))
}

async fn delete(ctx: &Ctx<'_>, args: &Value) -> Result<Outcome, CalError> {
    let id = match resolve(ctx.p, args.get("id")) {
        Ok(id) => id,
        Err(m) => return Ok(fail(m)),
    };
    let old = ctx.get(&id).await?;
    if !confirmed(args) {
        let guests = match old.attendees.len() {
            0 => String::new(),
            1 => " and tell its guest".into(),
            n => format!(" and tell its {n} guests"),
        };
        return Ok(ask(format!("Should I delete \"{}\" {}{guests}?", old.title, when_words(&old))));
    }
    ctx.delete(&id, !old.attendees.is_empty()).await?;
    Ok(done(format!("deleted \"{}\"", old.title), "Event deleted".into(), true))
}

/// The assistant's entry point: runs the tool, refreshes the app's list after a change, and offers
/// Connectors → Calendar on the answer card when the calendar needs setting up.
pub async fn run(app: &tauri::AppHandle, s: &Settings, name: &str, args: &Value) -> ToolOutput {
    use tauri::Emitter;
    let o = execute(s, local(), name, args).await;
    if o.offer {
        crate::assistant::offer(app, "openCalendar", "Open Calendar settings");
    }
    if o.changed {
        CHANGED.notify_one();
        let _ = app.emit_to("main", "vellum://calendar", ());
    }
    o.out
}

/// Tell the alert loop the local calendar changed (the app deleted an event, the settings moved).
pub fn changed() {
    CHANGED.notify_one();
}

// ---------------------------------------------------------------------------------------------
// Alerts for the calendar on this PC
// ---------------------------------------------------------------------------------------------

/// The spoken alert for an event starting at `e.start`, said at `now`.
fn alert_line(e: &Event, now: NaiveDateTime) -> String {
    let mins = (e.start - now).num_minutes();
    let place = if e.location.is_empty() { String::new() } else { format!(", at {}", e.location) };
    if mins <= 0 {
        format!("{} is starting now{place}.", e.title)
    } else if mins == 1 {
        format!("In a minute: {}{place}.", e.title)
    } else if mins < 60 {
        format!("In {mins} minutes: {}{place}, at {}.", e.title, hm(e.start))
    } else {
        format!("Coming up at {}: {}{place}.", hm(e.start), e.title)
    }
}

/// Alerts for events on this PC, `alert_minutes` before they start, shown and spoken like a
/// reminder. Google and Microsoft calendars alert in their own apps, so this loop leaves them be.
pub async fn run_alerts(app: tauri::AppHandle, state: std::sync::Arc<crate::pipeline::AppState>) {
    // An alert missed by more than this (the PC was asleep) is dropped rather than said late.
    let grace = chrono::Duration::minutes(5);
    loop {
        let (provider, alert_minutes) = {
            let s = state.settings.read();
            (Provider::from(&s.calendar.provider), s.calendar.alert_minutes)
        };
        let alerting = matches!(provider, Some(Provider::Local)) && alert_minutes > 0;
        // With no local calendar alerting, only a settings change (CHANGED) can start it; the
        // hourly look is a backstop, where it used to wake every minute.
        let mut wait = Duration::from_secs(if alerting { 60 } else { 3600 });
        if let (true, Some(store)) = (alerting, local()) {
            let lead = chrono::Duration::minutes(alert_minutes as i64);
            let now = Local::now().naive_local();
            for e in store.due_alerts(&now, lead) {
                let Ok(id) = e.id.parse::<i64>() else { continue };
                store.mark_alerted(id);
                if e.start + grace >= now {
                    log::info!("calendar: alert for event {id}");
                    crate::assistant::announce(&app, &state, alert_line(&e, Local::now().naive_local())).await;
                }
            }
            if let Some(next) = store.next_alert_at(lead) {
                wait = (next - Local::now().naive_local()).to_std().unwrap_or(Duration::ZERO).min(wait);
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(wait.max(Duration::from_millis(250))) => {}
            _ = CHANGED.notified() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn t(s: &str) -> NaiveDateTime {
        parse_when(s).unwrap().0
    }

    fn ev(title: &str, start: &str, end: &str) -> Event {
        Event { id: String::new(), title: title.into(), start: t(start), end: t(end), all_day: false, location: String::new(), notes: String::new(), attendees: vec![], link: String::new() }
    }

    #[test]
    fn rfc3339_carries_the_zone_offset() {
        let cet = FixedOffset::east_opt(3600).unwrap();
        assert_eq!(rfc3339_in(&cet, t("2026-11-28T13:00")), "2026-11-28T13:00:00+01:00");
        let ist = FixedOffset::east_opt(5 * 3600 + 1800).unwrap();
        assert_eq!(rfc3339_in(&ist, t("2026-01-02T09:05")), "2026-01-02T09:05:00+05:30");
        let ny = FixedOffset::west_opt(5 * 3600).unwrap();
        assert_eq!(rfc3339_in(&ny, t("2026-12-31T23:30")), "2026-12-31T23:30:00-05:00");
    }

    #[test]
    fn local_time_round_trips_through_rfc3339_and_utc() {
        let x = t("2026-07-14T08:45");
        let s = rfc3339(x);
        assert!(s.starts_with("2026-07-14T08:45:00") && (s.ends_with('Z') || s.contains('+') || s[19..].contains('-')), "{s}");
        assert_eq!(DateTime::parse_from_rfc3339(&s).unwrap().with_timezone(&Local).naive_local(), x);
        assert_eq!(from_utc(to_utc(x)), x);
        assert_eq!(parse_when(&s).unwrap().0, x);
    }

    #[test]
    fn when_parses_times_dates_and_offsets() {
        assert_eq!(parse_when("2026-11-28T13:00"), Some((t("2026-11-28 13:00"), false)));
        assert_eq!(parse_when("2026-11-28T13:00:30").unwrap().0.format("%S").to_string(), "30");
        assert_eq!(parse_when("2026-11-28"), Some((midnight(NaiveDate::from_ymd_opt(2026, 11, 28).unwrap()), true)));
        assert!(parse_when("Friday at 1").is_none());
        let z = parse_when("2026-11-28T12:00:00Z").unwrap().0;
        assert_eq!(z, from_utc(t("2026-11-28T12:00")));
    }

    #[test]
    fn drafts_take_end_duration_or_default() {
        let e = draft(&json!({ "title": "Lunch with Maya", "start": "2026-11-28T13:00" }), 45).unwrap();
        assert_eq!(e.end, t("2026-11-28T13:45"));
        assert!(!e.all_day);
        let e = draft(&json!({ "title": "x", "start": "2026-11-28T13:00", "duration_minutes": 90 }), 60).unwrap();
        assert_eq!(e.end, t("2026-11-28T14:30"));
        let e = draft(&json!({ "title": "x", "start": "2026-11-28T13:00", "end": "2026-11-28T13:20" }), 60).unwrap();
        assert_eq!(e.end, t("2026-11-28T13:20"));
        assert!(draft(&json!({ "title": "x", "start": "2026-11-28T13:00", "end": "2026-11-28T12:00" }), 60).is_err());
        assert!(draft(&json!({ "title": "", "start": "2026-11-28T13:00" }), 60).is_err());
        assert!(draft(&json!({ "title": "x", "start": "Friday" }), 60).is_err());
    }

    #[test]
    fn all_day_drafts_end_after_their_last_day() {
        let e = draft(&json!({ "title": "Trip", "start": "2026-12-01" }), 60).unwrap();
        assert!(e.all_day);
        assert_eq!((e.start, e.end), (t("2026-12-01"), t("2026-12-02")));
        let e = draft(&json!({ "title": "Trip", "start": "2026-12-01", "end": "2026-12-03" }), 60).unwrap();
        assert_eq!(e.end, t("2026-12-04"));
        let e = draft(&json!({ "title": "Off", "start": "2026-12-01T10:00", "all_day": true }), 60).unwrap();
        assert_eq!((e.start, e.end), (t("2026-12-01"), t("2026-12-02")));
        assert_eq!(when_words(&e), "all day on Tuesday 1 December");
    }

    #[test]
    fn attendees_must_be_addresses() {
        let e = draft(&json!({ "title": "x", "start": "2026-11-28T13:00", "attendees": ["maya@example.com", " sam@example.org "] }), 60).unwrap();
        assert_eq!(e.attendees, vec!["maya@example.com", "sam@example.org"]);
        let e = draft(&json!({ "title": "x", "start": "2026-11-28T13:00", "attendees": "a@b.c, d@e.f" }), 60).unwrap();
        assert_eq!(e.attendees.len(), 2);
        let err = draft(&json!({ "title": "x", "start": "2026-11-28T13:00", "attendees": ["Maya"] }), 60).unwrap_err();
        assert!(err.contains("Maya"), "{err}");
    }

    #[test]
    fn amend_moves_keeping_length() {
        let old = ev("Dentist", "2026-11-28T13:00", "2026-11-28T13:45");
        let e = amend(&old, &json!({ "start": "2026-11-29T09:00" }), 60).unwrap();
        assert_eq!((e.start, e.end), (t("2026-11-29T09:00"), t("2026-11-29T09:45")));
        let e = amend(&old, &json!({ "start": "2026-11-29T09:00", "duration_minutes": 30 }), 60).unwrap();
        assert_eq!(e.end, t("2026-11-29T09:30"));
        let e = amend(&old, &json!({ "end": "2026-11-28T14:00" }), 60).unwrap();
        assert_eq!((e.start, e.end), (old.start, t("2026-11-28T14:00")));
        let e = amend(&old, &json!({ "title": "Dentist (Dr Lee)", "location": "Main St" }), 60).unwrap();
        assert_eq!((e.title.as_str(), e.location.as_str(), e.start), ("Dentist (Dr Lee)", "Main St", old.start));
        let e = amend(&old, &json!({ "all_day": true }), 60).unwrap();
        assert!(e.all_day && e.start == t("2026-11-28") && e.end == t("2026-11-29"));
        assert!(amend(&e, &json!({ "all_day": false }), 60).is_err());
        assert!(amend(&old, &json!({ "end": "2026-11-28T12:00" }), 60).is_err());
    }

    #[test]
    fn google_bodies() {
        let mut e = ev("Lunch, with Maya", "2026-11-28T13:00", "2026-11-28T14:00");
        e.location = "Café Rex".into();
        e.attendees = vec!["maya@example.com".into()];
        let b = google_body(&e);
        assert_eq!(b["summary"], "Lunch, with Maya");
        assert_eq!(b["start"]["dateTime"], rfc3339(e.start));
        assert_eq!(b["end"]["dateTime"], rfc3339(e.end));
        assert!(b["start"].get("date").is_none());
        assert_eq!(b["location"], "Café Rex");
        assert_eq!(b["attendees"][0]["email"], "maya@example.com");
        assert!(b.get("description").is_none());

        let all = draft(&json!({ "title": "Trip", "start": "2026-12-01", "end": "2026-12-03" }), 60).unwrap();
        let b = google_body(&all);
        assert_eq!(b["start"], json!({ "date": "2026-12-01" }));
        assert_eq!(b["end"], json!({ "date": "2026-12-04" }));

        // A patch carries only what changed; a switch to all-day clears dateTime.
        let mut moved = e.clone();
        moved.title = "Lunch".into();
        let p = google_patch(&e, &moved);
        assert_eq!(p, json!({ "summary": "Lunch" }));
        let p = google_patch(&e, &amend(&e, &json!({ "all_day": true }), 60).unwrap());
        assert_eq!(p["start"]["date"], "2026-11-28");
        assert!(p["start"]["dateTime"].is_null() && p["start"].get("dateTime").is_some());
        assert!(p.get("summary").is_none());
    }

    #[test]
    fn graph_bodies() {
        let mut e = ev("Standup", "2026-11-28T09:30", "2026-11-28T09:45");
        e.notes = "Bring the numbers".into();
        e.attendees = vec!["sam@contoso.com".into()];
        let b = graph_body(&e, Some("W. Europe Standard Time"));
        assert_eq!(b["subject"], "Standup");
        assert_eq!(b["isAllDay"], false);
        assert_eq!(b["start"]["timeZone"], "UTC");
        assert_eq!(b["start"]["dateTime"], to_utc(e.start).format("%Y-%m-%dT%H:%M:%S").to_string());
        assert_eq!(b["body"], json!({ "contentType": "text", "content": "Bring the numbers" }));
        assert_eq!(b["attendees"][0], json!({ "emailAddress": { "address": "sam@contoso.com" }, "type": "required" }));

        let all = draft(&json!({ "title": "Holiday", "start": "2026-12-24" }), 60).unwrap();
        let b = graph_body(&all, Some("Pacific Standard Time"));
        assert_eq!(b["isAllDay"], true);
        assert_eq!(b["start"], json!({ "dateTime": "2026-12-24T00:00:00", "timeZone": "Pacific Standard Time" }));
        assert_eq!(b["end"], json!({ "dateTime": "2026-12-25T00:00:00", "timeZone": "Pacific Standard Time" }));

        let mut renamed = e.clone();
        renamed.location = "Room 4".into();
        assert_eq!(graph_patch(&e, &renamed, None), json!({ "location": { "displayName": "Room 4" } }));
        let later = amend(&e, &json!({ "start": "2026-11-28T10:00" }), 60).unwrap();
        let p = graph_patch(&e, &later, None);
        assert_eq!(p["isAllDay"], false);
        assert_eq!(p["start"]["dateTime"], to_utc(t("2026-11-28T10:00")).format("%Y-%m-%dT%H:%M:%S").to_string());
        assert!(p.get("subject").is_none());
    }

    #[test]
    fn services_events_parse_to_local_time() {
        let g = json!({ "id": "abc", "summary": "Gym", "htmlLink": "https://calendar.google.com/x",
            "start": { "dateTime": "2026-11-28T12:00:00Z" }, "end": { "dateTime": "2026-11-28T13:00:00Z" },
            "attendees": [{ "email": "me@x.com", "self": true }, { "email": "a@x.com" }] });
        let e = from_google(&g).unwrap();
        assert_eq!(e.start, from_utc(t("2026-11-28T12:00")));
        assert_eq!(e.attendees, vec!["a@x.com"]);
        let g = json!({ "id": "d", "start": { "date": "2026-12-24" }, "end": { "date": "2026-12-25" } });
        let e = from_google(&g).unwrap();
        assert!(e.all_day && e.title == "(no title)" && e.end == t("2026-12-25"));
        assert!(from_google(&json!({ "id": "c", "status": "cancelled", "start": { "date": "2026-12-24" } })).is_none());

        let m = json!({ "id": "AAMk=", "subject": "Review", "isAllDay": false,
            "start": { "dateTime": "2026-11-28T12:00:00.0000000", "timeZone": "UTC" },
            "end": { "dateTime": "2026-11-28T12:30:00", "timeZone": "UTC" },
            "location": { "displayName": "Teams" }, "attendees": [{ "emailAddress": { "address": "b@x.com" } }] });
        let e = from_graph(&m).unwrap();
        assert_eq!((e.start, e.end), (from_utc(t("2026-11-28T12:00")), from_utc(t("2026-11-28T12:30"))));
        assert_eq!((e.location.as_str(), e.attendees.len()), ("Teams", 1));
        // In this PC's zone (the Prefer header) the times are taken as they are.
        let m = json!({ "id": "x", "subject": "Off", "isAllDay": true,
            "start": { "dateTime": "2026-12-24T00:00:00.0000000", "timeZone": "W. Europe Standard Time" },
            "end": { "dateTime": "2026-12-25T00:00:00.0000000", "timeZone": "W. Europe Standard Time" } });
        let e = from_graph(&m).unwrap();
        assert!(e.all_day && e.start == t("2026-12-24") && e.end == t("2026-12-25"));
    }

    #[test]
    fn ics_escapes_and_uses_crlf() {
        assert_eq!(ics_escape("a,b;c\\d\ne\r\nf"), "a\\,b\\;c\\\\d\\ne\\nf");
        let mut e = ev("Lunch; Maya, Sam", "2026-11-28T13:00", "2026-11-28T14:00");
        e.id = "42".into();
        e.notes = "line one\nline two".into();
        let stamp = Utc.with_ymd_and_hms(2026, 11, 27, 10, 0, 0).unwrap();
        let s = ics(&e, stamp);
        assert!(s.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n"));
        assert!(s.ends_with("END:VEVENT\r\nEND:VCALENDAR\r\n"));
        assert!(!s.replace("\r\n", "").contains('\n'), "every line break is CRLF");
        assert!(s.contains("SUMMARY:Lunch\\; Maya\\, Sam\r\n"));
        assert!(s.contains("DESCRIPTION:line one\\nline two\r\n"));
        assert!(s.contains("UID:42@vellum\r\n"));
        assert!(s.contains("DTSTAMP:20261127T100000Z\r\n"));
        assert!(s.contains(&format!("DTSTART:{}\r\n", to_utc(e.start).format("%Y%m%dT%H%M%SZ"))));

        let all = draft(&json!({ "title": "Trip", "start": "2026-12-01", "end": "2026-12-03" }), 60).unwrap();
        let s = ics(&all, stamp);
        assert!(s.contains("DTSTART;VALUE=DATE:20261201\r\nDTEND;VALUE=DATE:20261204\r\n"));
    }

    #[test]
    fn ics_folds_at_75_octets_without_splitting_characters() {
        let short = "SUMMARY:short";
        assert_eq!(ics_fold(short), short);
        let long = format!("DESCRIPTION:{}", "x".repeat(200));
        let folded = ics_fold(&long);
        let lines: Vec<&str> = folded.split("\r\n").collect();
        assert!(lines.iter().all(|l| l.len() <= 75), "{lines:?}");
        assert_eq!(lines[0].len(), 75);
        assert!(lines[1..].iter().all(|l| l.starts_with(' ')));
        assert_eq!(folded.replace("\r\n ", ""), long);
        // Two-byte and three-byte characters stay whole.
        let wide = format!("SUMMARY:{}", "é€".repeat(40));
        let folded = ics_fold(&wide);
        for l in folded.split("\r\n") {
            assert!(l.len() <= 75);
        }
        assert_eq!(folded.replace("\r\n ", ""), wide);
        // In a whole file too.
        let mut e = ev(&"Planning ".repeat(20), "2026-11-28T13:00", "2026-11-28T14:00");
        e.location = "Ü".repeat(60);
        for l in ics(&e, Utc::now()).split("\r\n") {
            assert!(l.len() <= 75, "{l}");
        }
    }

    #[test]
    fn local_store_keeps_finds_and_alerts() {
        let s = Store::memory();
        let a = s.add(&ev("Dentist", "2026-11-28T13:00", "2026-11-28T13:45"));
        let mut all = draft(&json!({ "title": "Trip", "start": "2026-11-29", "end": "2026-11-30" }), 60).unwrap();
        all.attendees = vec!["x@y.z".into()];
        let b = s.add(&all);
        assert_eq!(s.get(a).unwrap().title, "Dentist");
        assert_eq!(s.get(b).unwrap().attendees, vec!["x@y.z"]);

        // Overlap: an event under way at `from` counts; one starting at `to` doesn't.
        let found = s.between(&t("2026-11-28T13:30"), &t("2026-11-29T00:00"));
        assert_eq!(found.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), vec!["Dentist"]);
        assert_eq!(s.between(&t("2026-11-28T00:00"), &t("2026-12-01T00:00")).len(), 2);

        // Alerts: timed events only, `lead` before the start, once.
        let lead = chrono::Duration::minutes(10);
        s.conn.lock().execute("UPDATE events SET armed = '2026-11-01T00:00:00'", []).unwrap();
        assert!(s.due_alerts(&t("2026-11-28T12:49"), lead).is_empty());
        assert_eq!(s.next_alert_at(lead), Some(t("2026-11-28T12:50")));
        assert_eq!(s.due_alerts(&t("2026-11-28T12:50"), lead).len(), 1);
        s.mark_alerted(a);
        assert!(s.due_alerts(&t("2026-12-31T00:00"), lead).is_empty(), "all-day events don't alert");
        assert_eq!(s.next_alert_at(lead), None);

        // Moving it arms the alert again; keeping the time doesn't.
        let mut moved = s.get(a).unwrap();
        moved.notes = "bring card".into();
        assert!(s.update(a, &moved));
        assert!(s.due_alerts(&t("2026-12-31T00:00"), lead).is_empty());
        moved.start = t("2030-11-30T10:00");
        moved.end = t("2030-11-30T10:45");
        assert!(s.update(a, &moved));
        assert_eq!(s.next_alert_at(lead), Some(t("2030-11-30T09:50")));

        // Added inside the lead window: the alert waits for the start instead of talking over
        // the assistant's confirmation.
        let soon = s.add(&ev("Call", "2026-11-28T13:00", "2026-11-28T13:15"));
        s.conn.lock().execute("UPDATE events SET armed = '2026-11-28T12:55:00' WHERE id = ?1", params![soon]).unwrap();
        assert!(s.due_alerts(&t("2026-11-28T12:56"), lead).is_empty());
        assert_eq!(s.due_alerts(&t("2026-11-28T13:00"), lead).len(), 1);

        assert!(s.delete(a));
        assert!(!s.delete(a));
        assert!(s.get(a).is_none());
    }

    #[test]
    fn alert_lines_read_naturally() {
        let mut e = ev("Dentist", "2026-11-28T13:00", "2026-11-28T13:45");
        assert_eq!(alert_line(&e, t("2026-11-28T12:50")), "In 10 minutes: Dentist, at 1:00 PM.");
        e.location = "Main St".into();
        assert_eq!(alert_line(&e, t("2026-11-28T13:00")), "Dentist is starting now, at Main St.");
    }

    fn local_settings() -> Settings {
        let mut s = Settings::default();
        s.calendar.provider = "local".into();
        s
    }

    #[tokio::test]
    async fn tools_work_on_the_local_calendar() {
        let s = local_settings();
        let store = Store::memory();
        let tomorrow = (Local::now() + chrono::Duration::days(1)).date_naive();
        let at = |h: u32| format!("{}T{h:02}:00", tomorrow.format("%Y-%m-%d"));

        let o = execute(&s, Some(&store), "calendar_add", &json!({ "title": "Lunch with Maya", "start": at(13), "location": "Café Rex" })).await;
        assert!(o.out.ok && o.changed, "{}", o.out.content);
        assert!(o.out.content.contains("Lunch with Maya"));

        // Guests mean invitations: it asks first.
        let o = execute(&s, Some(&store), "calendar_add", &json!({ "title": "Review", "start": at(15), "attendees": ["sam@example.com"] })).await;
        assert!(!o.out.ok && o.out.content.starts_with("needs_confirmation: "), "{}", o.out.content);
        let o = execute(&s, Some(&store), "calendar_add", &json!({ "title": "Review", "start": at(15), "attendees": ["sam@example.com"], "confirmed": true })).await;
        assert!(o.out.ok, "{}", o.out.content);

        let o = execute(&s, Some(&store), "calendar_list", &json!({})).await;
        assert!(o.out.ok && !o.changed);
        let lines: Vec<&str> = o.out.content.lines().filter(|l| l.starts_with('[')).collect();
        assert_eq!(lines.len(), 2, "{}", o.out.content);
        assert!(lines[0].contains("1:00 PM–2:00 PM: Lunch with Maya · Café Rex"), "{}", lines[0]);
        assert!(lines[1].contains("1 guest"));
        let num = |l: &str| l[1..l.find(']').unwrap()].to_string();
        let (lunch, review) = (num(lines[0]), num(lines[1]));

        let o = execute(&s, Some(&store), "calendar_list", &json!({ "query": "maya" })).await;
        assert_eq!(o.out.content.lines().filter(|l| l.starts_with('[')).count(), 1);

        let o = execute(&s, Some(&store), "calendar_update", &json!({ "id": lunch, "start": at(12) })).await;
        assert!(o.out.ok && o.changed, "{}", o.out.content);
        assert!(o.out.content.contains("from 12:00 PM to 1:00 PM"), "{}", o.out.content);
        let o = execute(&s, Some(&store), "calendar_update", &json!({ "id": review, "title": "Design review" })).await;
        assert!(o.out.content.starts_with("needs_confirmation: "), "guests get the update: {}", o.out.content);

        // Delete always asks.
        let o = execute(&s, Some(&store), "calendar_delete", &json!({ "id": lunch.parse::<u64>().unwrap() })).await;
        assert!(o.out.content.starts_with("needs_confirmation: Should I delete \"Lunch with Maya\""), "{}", o.out.content);
        let o = execute(&s, Some(&store), "calendar_delete", &json!({ "id": lunch, "confirmed": true })).await;
        assert!(o.out.ok && o.changed, "{}", o.out.content);
        let o = execute(&s, Some(&store), "calendar_delete", &json!({ "id": "99999" })).await;
        assert!(!o.out.ok && !o.offer);
    }

    #[tokio::test]
    async fn without_a_calendar_it_points_to_settings() {
        let s = Settings::default();
        let o = execute(&s, None, "calendar_list", &json!({})).await;
        assert!(!o.out.ok && o.offer);
        // The calendar is set up under Connectors; nothing the assistant says may send the user
        // to a Settings section that is no longer there.
        assert!(o.out.content.contains("Connectors → Calendar"));
        assert!(prompt(&s).contains("Connectors → Calendar"));
        for e in [CalError::NotChosen, CalError::NoClient(Provider::Google), CalError::SignIn(Provider::Microsoft)] {
            let said = e.tool_text();
            assert!(said.contains("Connectors → Calendar") && !said.contains("Settings → Calendar"), "{said}");
        }
        assert!(!prompt(&s).contains("Settings → Calendar"));
        assert!(prompt(&local_settings()).contains("calendar_add"));
    }

    #[test]
    fn every_tool_has_a_label_and_a_confirm_flag_where_it_asks() {
        for t in schemas(&local_settings()) {
            let name = t["function"]["name"].as_str().unwrap();
            assert!(is_calendar(name) && label(name).is_some(), "{name}");
            if name != "calendar_list" {
                assert!(t["function"]["parameters"]["properties"]["confirmed"].is_object(), "{name}");
            }
        }
        assert!(!is_calendar("calendar"));
    }

    #[test]
    fn pkce_matches_rfc_7636() {
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap(), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let a = random_token(32).unwrap();
        assert_eq!(a.len(), 43);
        assert_ne!(a, random_token(32).unwrap());
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    }

    #[test]
    fn sign_in_links_and_token_requests() {
        let g = auth_url(Provider::Google, "123.apps.googleusercontent.com", &redirect_uri(Provider::Google, 51234), "CH", "ST");
        let u = url::Url::parse(&g).unwrap();
        let q: std::collections::HashMap<String, String> = u.query_pairs().into_owned().collect();
        assert_eq!(u.host_str(), Some("accounts.google.com"));
        assert_eq!(q["redirect_uri"], "http://127.0.0.1:51234");
        assert_eq!(q["scope"], GOOGLE_SCOPES);
        assert_eq!((q["code_challenge_method"].as_str(), q["access_type"].as_str(), q["state"].as_str()), ("S256", "offline", "ST"));

        let m = auth_url(Provider::Microsoft, "abcd-ef", &redirect_uri(Provider::Microsoft, 51234), "CH", "ST");
        let q: std::collections::HashMap<String, String> = url::Url::parse(&m).unwrap().query_pairs().into_owned().collect();
        assert!(m.starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize?"));
        assert_eq!(q["redirect_uri"], "http://localhost:51234");
        assert!(q["scope"].contains("Calendars.ReadWrite") && q["scope"].contains("offline_access"));
        assert_eq!(q["response_mode"], "query");

        let parse = |s: String| -> std::collections::HashMap<String, String> { url::form_urlencoded::parse(s.as_bytes()).into_owned().collect() };
        let gc = Client { id: "gid".into(), secret: Some("gs&x".into()) };
        let f = parse(token_form(Provider::Google, &gc, &Grant::Code { code: "c/1", verifier: "v", redirect: "http://127.0.0.1:5" }));
        assert_eq!((f["grant_type"].as_str(), f["code"].as_str(), f["client_secret"].as_str(), f["code_verifier"].as_str()), ("authorization_code", "c/1", "gs&x", "v"));
        assert!(!f.contains_key("scope"));
        let mc = Client { id: "mid".into(), secret: None };
        let f = parse(token_form(Provider::Microsoft, &mc, &Grant::Refresh("r+1")));
        assert_eq!((f["grant_type"].as_str(), f["refresh_token"].as_str(), f["scope"].as_str()), ("refresh_token", "r+1", MS_SCOPES));
        assert!(!f.contains_key("client_secret"));
    }

    #[test]
    fn id_token_names_the_account() {
        let payload = b64url(br#"{"preferred_username":"maya@outlook.com","name":"Maya"}"#);
        let jwt = format!("eyJhbGciOiJub25lIn0.{payload}.sig");
        assert_eq!(jwt_claim(&jwt, "preferred_username").as_deref(), Some("maya@outlook.com"));
        assert_eq!(jwt_claim(&jwt, "email"), None);
        assert_eq!(jwt_claim("nonsense", "email"), None);
    }

    #[test]
    fn listed_numbers_resolve_per_provider() {
        let n = ref_for(Provider::Microsoft, "AAMkAGI2THVSAAA=");
        assert_eq!(ref_for(Provider::Microsoft, "AAMkAGI2THVSAAA="), n);
        assert_eq!(resolve(Provider::Microsoft, Some(&json!(n))).unwrap(), "AAMkAGI2THVSAAA=");
        assert_eq!(resolve(Provider::Microsoft, Some(&json!(format!("[{n}]")))).unwrap(), "AAMkAGI2THVSAAA=");
        assert!(resolve(Provider::Google, Some(&json!(n))).is_err());
        assert_eq!(resolve(Provider::Google, Some(&json!("abc123"))).unwrap(), "abc123");
        assert!(resolve(Provider::Google, None).is_err());
    }

    #[test]
    fn windows_names_its_time_zone() {
        let tz = windows_tz().expect("a Windows time zone");
        assert!(tz.ends_with("Time") || tz == "UTC", "{tz}");
    }
}
