//! When a reminder or alarm comes round again: the repeat rules, the next occurrence after one
//! fires, and how late a due time is in real time (DST-aware).
//!
//! Due times are stored as local wall-clock times ("YYYY-MM-DDTHH:MM:SS"), so "weekdays at 7:00"
//! stays at 7:00 across daylight-saving changes. A time that falls in the spring-forward gap goes
//! off as the clock jumps past it; a time in the autumn overlap goes off once, the first time.

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Weekday};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Once,
    Daily,
    Weekdays,
    Weekends,
    /// Bit 0 is Monday, bit 6 Sunday.
    Weekly(u8),
    /// Every N minutes from the first time.
    Every(u32),
}

const WEEKDAYS: u8 = 0b001_1111;
const WEEKENDS: u8 = 0b110_0000;
const DAY_CODES: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const DAY_NAMES: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAY_SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// A missed occurrence still goes off when it is at most this late (the PC was asleep or off);
/// later than that it is recorded as missed instead.
pub const LATE_GRACE: Duration = Duration::minutes(10);

fn day_bit(d: Weekday) -> u8 {
    1 << d.num_days_from_monday()
}

fn parse_day(s: &str) -> Option<u8> {
    let s = s.trim().to_ascii_lowercase();
    if s.len() < 2 {
        return None;
    }
    DAY_CODES.iter().zip(DAY_NAMES).position(|(code, name)| name.to_ascii_lowercase().starts_with(&s) || s.starts_with(code)).map(|i| 1 << i)
}

impl Repeat {
    /// Read a stored or model-written rule. Accepts "" / "once", "daily", "weekdays", "weekends",
    /// "weekly:mon,wed" (full day names too), "every:30m" and "every:2h". Day sets that are really
    /// daily, weekdays or weekends become those.
    pub fn parse(s: &str) -> Option<Repeat> {
        let s = s.trim().to_ascii_lowercase();
        let r = match s.as_str() {
            "" | "once" | "none" | "never" | "no" => Repeat::Once,
            "daily" | "every day" | "everyday" => Repeat::Daily,
            "weekdays" | "every weekday" | "workdays" => Repeat::Weekdays,
            "weekends" | "every weekend" => Repeat::Weekends,
            _ => {
                let days = |list: &str| -> Option<Repeat> {
                    let mut mask = 0u8;
                    for d in list.split([',', ' ', '/']).filter(|d| !d.trim().is_empty() && d.trim() != "and") {
                        mask |= parse_day(d)?;
                    }
                    Repeat::Weekly(mask).normal()
                };
                if let Some(list) = s.strip_prefix("weekly:").or_else(|| s.strip_prefix("weekly ")) {
                    days(list)?
                } else if let Some(n) = s.strip_prefix("every:").or_else(|| s.strip_prefix("every ")) {
                    let n = n.trim();
                    if !n.starts_with(|c: char| c.is_ascii_digit()) {
                        // "every monday and thursday"
                        return days(n);
                    }
                    let (num, unit) = n.split_at(n.find(|c: char| !c.is_ascii_digit()).unwrap_or(n.len()));
                    let num: u32 = num.parse().ok()?;
                    let mins = match unit.trim() {
                        "m" | "min" | "mins" | "minute" | "minutes" => num,
                        "h" | "hr" | "hrs" | "hour" | "hours" => num.checked_mul(60)?,
                        _ => return None,
                    };
                    if mins == 0 {
                        return None;
                    }
                    Repeat::Every(mins)
                } else {
                    // Bare day names: "tuesday", "sat and sun".
                    days(&s)?
                }
            }
        };
        Some(r)
    }

    fn normal(self) -> Option<Repeat> {
        Some(match self {
            Repeat::Weekly(0) => return None,
            Repeat::Weekly(0b111_1111) => Repeat::Daily,
            Repeat::Weekly(WEEKDAYS) => Repeat::Weekdays,
            Repeat::Weekly(WEEKENDS) => Repeat::Weekends,
            r => r,
        })
    }

    /// The stored form, which `parse` reads back.
    pub fn code(&self) -> String {
        match self {
            Repeat::Once => String::new(),
            Repeat::Daily => "daily".into(),
            Repeat::Weekdays => "weekdays".into(),
            Repeat::Weekends => "weekends".into(),
            Repeat::Weekly(m) => format!("weekly:{}", (0..7).filter(|i| m & (1 << i) != 0).map(|i| DAY_CODES[i]).collect::<Vec<_>>().join(",")),
            Repeat::Every(n) if n % 60 == 0 => format!("every:{}h", n / 60),
            Repeat::Every(n) => format!("every:{n}m"),
        }
    }

    pub fn repeats(&self) -> bool {
        *self != Repeat::Once
    }

    fn on(&self, d: NaiveDate) -> bool {
        let bit = day_bit(d.weekday());
        match self {
            Repeat::Once | Repeat::Every(_) => true,
            Repeat::Daily => true,
            Repeat::Weekdays => WEEKDAYS & bit != 0,
            Repeat::Weekends => WEEKENDS & bit != 0,
            Repeat::Weekly(m) => m & bit != 0,
        }
    }

    /// The first occurrence strictly after `after`, for a series whose last occurrence was `prev`.
    /// Day rules keep `prev`'s time of day; None for a one-off.
    pub fn next_after(&self, prev: NaiveDateTime, after: NaiveDateTime) -> Option<NaiveDateTime> {
        match *self {
            Repeat::Once => None,
            Repeat::Every(n) => {
                let step = Duration::minutes(n as i64);
                if prev > after {
                    return Some(prev);
                }
                let k = (after - prev).num_minutes() / n as i64 + 1;
                let mut t = prev + step * k as i32;
                while t <= after {
                    t += step;
                }
                Some(t)
            }
            _ => {
                let time = prev.time();
                let start = (prev.date() + Duration::days(1)).max(after.date());
                (0..15).map(|i| start + Duration::days(i)).filter(|d| self.on(*d)).map(|d| d.and_time(time)).find(|t| *t > after)
            }
        }
    }

    /// The latest occurrence of the series at or before `now`, starting from the stored `due`
    /// (which is itself at or before `now`). Used to fire a series once after a long sleep.
    pub fn latest_at_or_before(&self, due: NaiveDateTime, now: NaiveDateTime) -> NaiveDateTime {
        match *self {
            Repeat::Once => due,
            Repeat::Every(n) => {
                if due > now {
                    return due;
                }
                let k = (now - due).num_minutes() / n as i64;
                due + Duration::minutes(n as i64 * k)
            }
            _ => {
                let mut last = due;
                while let Some(next) = self.next_after(last, last) {
                    if next > now {
                        break;
                    }
                    last = next;
                }
                last
            }
        }
    }

    /// Where a new series starts: `wanted` itself when it falls on a day the rule covers,
    /// otherwise the next covered day at the same time.
    pub fn first_at_or_after(&self, wanted: NaiveDateTime) -> NaiveDateTime {
        if self.on(wanted.date()) {
            wanted
        } else {
            self.next_after(wanted, wanted).unwrap_or(wanted)
        }
    }

    /// The rule in words, for the assistant and the list: "Weekdays at 7:00 AM", "Every 30 min".
    pub fn describe(&self, first: NaiveDateTime) -> String {
        let at = clock(first.time());
        match *self {
            Repeat::Once => format!("{} at {at}", first.format("%a %-d %b")),
            Repeat::Daily => format!("Every day at {at}"),
            Repeat::Weekdays => format!("Weekdays at {at}"),
            Repeat::Weekends => format!("Weekends at {at}"),
            Repeat::Weekly(m) => {
                let days: Vec<&str> = (0..7).filter(|i| m & (1 << i) != 0).map(|i| if m.count_ones() == 1 { DAY_NAMES[i] } else { DAY_SHORT[i] }).collect();
                let list = match days.len() {
                    1 => format!("{}s", days[0]),
                    _ => {
                        let (last, rest) = days.split_last().unwrap();
                        format!("{} and {last}", rest.join(", "))
                    }
                };
                format!("{list} at {at}")
            }
            Repeat::Every(n) if n % 60 == 0 && n > 60 => format!("Every {} hours", n / 60),
            Repeat::Every(60) => "Every hour".into(),
            Repeat::Every(n) => format!("Every {n} min"),
        }
    }
}

fn clock(t: NaiveTime) -> String {
    crate::formats::time(t)
}

/// The real instant a local wall-clock time stands for. In the autumn overlap that is the first
/// of the two; in the spring gap it is the moment the clock jumps to.
pub fn resolve<Tz: TimeZone>(tz: &Tz, t: NaiveDateTime) -> DateTime<Tz> {
    if let Some(x) = tz.from_local_datetime(&t).earliest() {
        return x;
    }
    (1..=180).find_map(|m| tz.from_local_datetime(&(t + Duration::minutes(m))).earliest()).unwrap_or_else(|| tz.from_utc_datetime(&t))
}

/// How late `due` is at `now`, in real time (negative when it is still ahead).
pub fn late_by<Tz: TimeZone>(tz: &Tz, due: NaiveDateTime, now: &DateTime<Tz>) -> Duration {
    now.clone().signed_duration_since(resolve(tz, due))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{FixedOffset, MappedLocalTime, NaiveDate};

    fn t(s: &str) -> NaiveDateTime {
        crate::recall::parse(s).unwrap()
    }

    #[test]
    fn rules_parse_and_round_trip() {
        for (input, code) in [
            ("", ""),
            ("once", ""),
            ("daily", "daily"),
            ("Every day", "daily"),
            ("weekdays", "weekdays"),
            ("weekends", "weekends"),
            ("weekly:mon,wed", "weekly:mon,wed"),
            ("weekly:Wednesday, monday", "weekly:mon,wed"),
            ("weekly:mon,tue,wed,thu,fri", "weekdays"),
            ("weekly:sat,sun", "weekends"),
            ("weekly:mon,tue,wed,thu,fri,sat,sun", "daily"),
            ("every:30m", "every:30m"),
            ("every:2h", "every:2h"),
            ("every 90 minutes", "every:90m"),
            ("tuesday", "weekly:tue"),
            ("every monday and thursday", "weekly:mon,thu"),
        ] {
            let r = Repeat::parse(input).unwrap_or_else(|| panic!("{input} did not parse"));
            assert_eq!(r.code(), code, "{input}");
            assert_eq!(Repeat::parse(&r.code()), Some(r));
        }
        for bad in ["weekly:", "weekly:funday", "every:0m", "every:5x", "fortnightly"] {
            assert_eq!(Repeat::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn next_occurrence_for_each_rule() {
        // 2026-11-27 is a Friday.
        let fri7 = t("2026-11-27T07:00");
        assert_eq!(Repeat::Once.next_after(fri7, fri7), None);
        assert_eq!(Repeat::Daily.next_after(fri7, fri7), Some(t("2026-11-28T07:00")));
        assert_eq!(Repeat::Weekdays.next_after(fri7, fri7), Some(t("2026-11-30T07:00")), "Friday to Monday");
        assert_eq!(Repeat::Weekends.next_after(fri7, fri7), Some(t("2026-11-28T07:00")));
        assert_eq!(Repeat::Weekends.next_after(t("2026-11-29T07:00"), t("2026-11-29T07:00")), Some(t("2026-12-05T07:00")), "Sunday to Saturday");
        let mon_wed = Repeat::parse("weekly:mon,wed").unwrap();
        assert_eq!(mon_wed.next_after(fri7, fri7), Some(t("2026-11-30T07:00")));
        assert_eq!(mon_wed.next_after(t("2026-11-30T07:00"), t("2026-11-30T07:00")), Some(t("2026-12-02T07:00")));
        assert_eq!(mon_wed.next_after(t("2026-12-02T07:00"), t("2026-12-02T07:00")), Some(t("2026-12-07T07:00")));
        let every = Repeat::Every(30);
        assert_eq!(every.next_after(fri7, fri7), Some(t("2026-11-27T07:30")));
        assert_eq!(every.next_after(fri7, t("2026-11-27T09:10")), Some(t("2026-11-27T09:30")), "skips the ones slept through");
        assert_eq!(every.next_after(fri7, t("2026-11-27T09:30")), Some(t("2026-11-27T10:00")));
    }

    #[test]
    fn after_a_long_gap_the_next_one_is_in_the_future() {
        // Off for nine days: the next weekday alarm is the coming one, not one in the past.
        let last = t("2026-11-27T07:00");
        let now = t("2026-12-06T12:00"); // Sunday
        assert_eq!(Repeat::Weekdays.next_after(last, now), Some(t("2026-12-07T07:00")));
        assert_eq!(Repeat::Weekdays.latest_at_or_before(last, now), t("2026-12-04T07:00"));
        assert_eq!(Repeat::Daily.latest_at_or_before(last, t("2026-11-29T07:05")), t("2026-11-29T07:00"));
        assert_eq!(Repeat::Every(15).latest_at_or_before(last, t("2026-11-27T08:20")), t("2026-11-27T08:15"));
        assert_eq!(Repeat::Once.latest_at_or_before(last, now), last);
    }

    #[test]
    fn a_new_series_starts_on_a_covered_day() {
        // Saturday 7:00 for a weekday alarm starts on Monday.
        assert_eq!(Repeat::Weekdays.first_at_or_after(t("2026-11-28T07:00")), t("2026-11-30T07:00"));
        assert_eq!(Repeat::Weekdays.first_at_or_after(t("2026-11-27T07:00")), t("2026-11-27T07:00"));
        assert_eq!(Repeat::Once.first_at_or_after(t("2026-11-28T07:00")), t("2026-11-28T07:00"));
    }

    #[test]
    fn rules_read_as_words() {
        let at = t("2026-11-27T07:00");
        // The default 12-hour clock (formats.rs); no test switches it, so this holds in parallel.
        assert_eq!(Repeat::Weekdays.describe(at), "Weekdays at 7:00 AM");
        assert_eq!(Repeat::Daily.describe(t("2026-11-27T18:30")), "Every day at 6:30 PM");
        assert_eq!(Repeat::parse("weekly:mon,wed").unwrap().describe(at), "Mon and Wed at 7:00 AM");
        assert_eq!(Repeat::parse("weekly:mon,wed,fri").unwrap().describe(at), "Mon, Wed and Fri at 7:00 AM");
        assert_eq!(Repeat::parse("weekly:tue").unwrap().describe(at), "Tuesdays at 7:00 AM");
        assert_eq!(Repeat::Every(45).describe(at), "Every 45 min");
        assert_eq!(Repeat::Every(120).describe(at), "Every 2 hours");
        assert_eq!(Repeat::Once.describe(at), "Fri 27 Nov at 7:00 AM");
    }

    /// Central European time for 2026: UTC+1, and UTC+2 from 29 March 01:00 UTC to 25 October
    /// 01:00 UTC. Enough of a real zone to test the gap and the overlap without a tz database.
    #[derive(Clone, Copy, Debug)]
    struct Cet;

    impl Cet {
        fn summer_utc(utc: &NaiveDateTime) -> bool {
            *utc >= NaiveDate::from_ymd_opt(2026, 3, 29).unwrap().and_hms_opt(1, 0, 0).unwrap()
                && *utc < NaiveDate::from_ymd_opt(2026, 10, 25).unwrap().and_hms_opt(1, 0, 0).unwrap()
        }
        fn off(summer: bool) -> FixedOffset {
            FixedOffset::east_opt(if summer { 7200 } else { 3600 }).unwrap()
        }
    }

    impl TimeZone for Cet {
        type Offset = FixedOffset;
        fn from_offset(_: &FixedOffset) -> Self {
            Cet
        }
        fn offset_from_local_date(&self, local: &NaiveDate) -> MappedLocalTime<FixedOffset> {
            self.offset_from_local_datetime(&local.and_hms_opt(12, 0, 0).unwrap())
        }
        fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> MappedLocalTime<FixedOffset> {
            // A local time is valid under an offset when converting it back lands on that offset.
            let fits = |summer: bool| Cet::summer_utc(&(*local - Duration::seconds(Cet::off(summer).local_minus_utc() as i64))) == summer;
            match (fits(false), fits(true)) {
                (true, true) => MappedLocalTime::Ambiguous(Cet::off(true), Cet::off(false)),
                (false, true) => MappedLocalTime::Single(Cet::off(true)),
                (true, false) => MappedLocalTime::Single(Cet::off(false)),
                (false, false) => MappedLocalTime::None,
            }
        }
        fn offset_from_utc_date(&self, utc: &NaiveDate) -> FixedOffset {
            self.offset_from_utc_datetime(&utc.and_hms_opt(12, 0, 0).unwrap())
        }
        fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> FixedOffset {
            Cet::off(Cet::summer_utc(utc))
        }
    }

    fn cet(s: &str) -> DateTime<Cet> {
        Cet.from_local_datetime(&t(s)).earliest().unwrap()
    }

    #[test]
    fn dst_keeps_the_wall_clock_time() {
        // Daily 7:00 across both changes stays at 7:00 local.
        assert_eq!(Repeat::Daily.next_after(t("2026-03-28T07:00"), t("2026-03-28T07:00")), Some(t("2026-03-29T07:00")));
        assert_eq!(Repeat::Daily.next_after(t("2026-10-24T07:00"), t("2026-10-24T07:00")), Some(t("2026-10-25T07:00")));
        // ...and those are 23 and 25 real hours apart.
        assert_eq!(resolve(&Cet, t("2026-03-29T07:00")) - resolve(&Cet, t("2026-03-28T07:00")), Duration::hours(23));
        assert_eq!(resolve(&Cet, t("2026-10-25T07:00")) - resolve(&Cet, t("2026-10-24T07:00")), Duration::hours(25));
    }

    #[test]
    fn dst_gap_goes_off_as_the_clock_jumps() {
        // 02:30 does not exist on 29 March: the clock goes 01:59 -> 03:00. It resolves to the
        // jump, so at 03:00 it is on time, not half an hour late (and not "missed").
        let due = t("2026-03-29T02:30");
        assert_eq!(resolve(&Cet, due), cet("2026-03-29T03:00"));
        assert_eq!(late_by(&Cet, due, &cet("2026-03-29T03:00")), Duration::zero());
        assert!(late_by(&Cet, due, &cet("2026-03-29T03:05")) < LATE_GRACE);
        // The next day it is back to 02:30.
        assert_eq!(Repeat::Daily.next_after(due, t("2026-03-29T03:00")), Some(t("2026-03-30T02:30")));
    }

    #[test]
    fn dst_overlap_goes_off_once() {
        // 02:30 happens twice on 25 October; it means the first one, so after it fires and moves
        // to the next day, the repeat of the hour cannot fire it again.
        let due = t("2026-10-25T02:30");
        let first = resolve(&Cet, due);
        assert_eq!(first.offset().local_minus_utc(), 7200);
        let second = Cet.from_local_datetime(&due).latest().unwrap();
        assert_eq!(second - first, Duration::hours(1));
        assert_eq!(late_by(&Cet, due, &second), Duration::hours(1));
        assert_eq!(Repeat::Daily.next_after(due, due), Some(t("2026-10-26T02:30")));
    }

    #[test]
    fn lateness_is_real_time() {
        let due = t("2026-11-27T07:00");
        assert_eq!(late_by(&Cet, due, &cet("2026-11-27T07:09")), Duration::minutes(9));
        assert!(late_by(&Cet, due, &cet("2026-11-27T07:11")) > LATE_GRACE);
        assert!(late_by(&Cet, due, &cet("2026-11-27T06:59")) < Duration::zero());
    }
}
