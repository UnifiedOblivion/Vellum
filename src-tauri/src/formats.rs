//! The user's temperature and clock formats (Settings > General > Formats). Everything that says
//! or shows a time or a temperature reads them here: weather, reminders, alarms, the calendar and
//! the assistant's prompt. Kept in two atomics so code far from the settings can read them; set
//! at startup and on every save.

use crate::settings::{ClockFormat, Settings, TemperatureUnit};
use chrono::NaiveTime;
use std::sync::atomic::{AtomicBool, Ordering};

static CELSIUS: AtomicBool = AtomicBool::new(false);
static H24: AtomicBool = AtomicBool::new(false);

pub fn set(s: &Settings) {
    // The built-in vocabulary's switches live in the same settings; read them here too.
    crate::vocab::configure(s);
    CELSIUS.store(s.temperature_unit == TemperatureUnit::Celsius, Ordering::Relaxed);
    H24.store(s.clock_format == ClockFormat::H24, Ordering::Relaxed);
}

pub fn celsius() -> bool {
    CELSIUS.load(Ordering::Relaxed)
}

pub fn h24() -> bool {
    H24.load(Ordering::Relaxed)
}

/// "1:05 PM", or "13:05" on the 24-hour clock.
pub fn time(t: NaiveTime) -> String {
    time_in(t, h24())
}

pub fn time_in(t: NaiveTime, h24: bool) -> String {
    t.format(if h24 { "%-H:%M" } else { "%-I:%M %p" }).to_string()
}

/// One line for the assistant's prompt, so it answers in the user's units.
pub fn prompt_line() -> String {
    let (temp, wind, rain) = if celsius() { ("Celsius", "km/h", "millimetres") } else { ("Fahrenheit", "mph", "inches") };
    let clock = if h24() { "the 24-hour clock (13:30)" } else { "the 12-hour clock with AM and PM (1:30 PM)" };
    format!(
        "The user's formats: temperatures in {temp}, wind in {wind}, rain in {rain}, times on {clock}. Use them in every answer, \
         converting figures found elsewhere.\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_formats() {
        let t = NaiveTime::from_hms_opt(13, 5, 0).unwrap();
        assert_eq!(time_in(t, false), "1:05 PM");
        assert_eq!(time_in(t, true), "13:05");
        let m = NaiveTime::from_hms_opt(0, 30, 0).unwrap();
        assert_eq!(time_in(m, false), "12:30 AM");
        assert_eq!(time_in(m, true), "0:30");
    }
}
