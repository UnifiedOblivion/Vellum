//! A reminder or alarm that has gone off: the ringing, and what Snooze, Dismiss, Esc and the
//! assistant's stop_alarm do to it.
//!
//! An alarm rings (sounds.rs) until it is dismissed or snoozed, or for two minutes at most. Any
//! Vellum shortcut silences it, so the user can press Ask and say "snooze" without the mic
//! hearing the alarm; what went off stays known for that, until it is dismissed or the card
//! closes. While its card is on screen, Esc dismisses it (hotkey.rs swallows that Esc).

use crate::assistant::Event;
use once_cell::sync::OnceCell;
use parking_lot::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

/// An alarm rings for at most this long, then stops on its own.
pub const RING_FOR: Duration = Duration::from_secs(120);
/// Snooze from the card, or "snooze" without a number.
pub const SNOOZE_MIN: i64 = 10;
/// After this long, "stop" or "snooze" no longer means the thing that went off.
const RECENT: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Debug)]
pub struct Alert {
    pub id: i64,
    pub text: String,
    pub alarm: bool,
    pub timer: bool,
    pub at: Instant,
}

struct State {
    alert: Option<Alert>,
    ringing: bool,
    /// Bumped on every alert, so a late auto-stop can't silence a newer alarm.
    gen: u64,
}

static STATE: Mutex<State> = Mutex::new(State { alert: None, ringing: false, gen: 0 });
static APP: OnceCell<AppHandle> = OnceCell::new();

fn emit(a: &Alert, ringing: bool) {
    if let Some(app) = APP.get() {
        let _ = app.emit_to("overlay", "vellum://assistant", &Event::Alert { id: a.id, alarm: a.alarm, ringing, snooze: !a.timer });
    }
}

/// Something went off and its card is showing: remember it, and ring if it is an alarm.
pub fn raise(app: &AppHandle, r: &crate::recall::Reminder, volume: f32) {
    let _ = APP.set(app.clone());
    let alert = Alert { id: r.id, text: r.text.clone(), alarm: r.kind == "alarm" && !r.timer, timer: r.timer, at: Instant::now() };
    let (gen, was_ringing) = {
        let mut st = STATE.lock();
        st.gen += 1;
        st.alert = Some(alert.clone());
        let was = st.ringing;
        st.ringing = alert.alarm;
        (st.gen, was)
    };
    crate::hotkey::set_alert(true);
    // A reminder that replaces a ringing alarm takes its place: the old ring stops with it, or
    // nothing would (its own stop now sees a newer alert).
    if was_ringing && !alert.alarm {
        crate::sounds::alarm_stop();
    }
    if alert.alarm {
        crate::sounds::alarm_start(volume, true);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(RING_FOR).await;
            let a = {
                let mut st = STATE.lock();
                if st.gen != gen || !st.ringing {
                    return;
                }
                st.ringing = false;
                st.alert.clone()
            };
            crate::sounds::alarm_stop();
            if let Some(a) = a {
                log::info!("alarm {} stopped ringing on its own", a.id);
                emit(&a, false);
            }
        });
    }
    emit(&alert, alert.alarm);
}

/// Stop the ringing but keep what went off, for "snooze" or "stop" by voice.
pub fn silence() {
    let a = {
        let mut st = STATE.lock();
        if !st.ringing {
            return;
        }
        st.ringing = false;
        st.alert.clone()
    };
    crate::sounds::alarm_stop();
    if let Some(a) = a {
        emit(&a, false);
    }
}

/// The card left the screen (closed, or replaced by a conversation or a dictation): Esc goes
/// back to the app underneath.
pub fn card_closed() {
    crate::hotkey::set_alert(false);
}

/// What went off in the last quarter of an hour and hasn't been dismissed.
pub fn recent() -> Option<Alert> {
    STATE.lock().alert.clone().filter(|a| a.at.elapsed() < RECENT)
}

fn take() -> Option<Alert> {
    let a = {
        let mut st = STATE.lock();
        st.ringing = false;
        st.alert.take()
    };
    crate::sounds::alarm_stop();
    card_closed();
    a.filter(|a| a.at.elapsed() < RECENT)
}

/// Dismiss what went off. Returns it, if there was one.
pub fn dismiss() -> Option<Alert> {
    let a = take();
    if let Some(a) = &a {
        log::info!("alert {} dismissed", a.id);
    }
    a
}

/// Bring what went off back in `minutes`. Returns it and the new time.
pub fn snooze(app: &AppHandle, minutes: i64) -> Option<(Alert, chrono::NaiveDateTime)> {
    let a = take()?;
    let now = chrono::Local::now().naive_local();
    let (_, due) = crate::assistant::get().recall.snooze(a.id, minutes, &now)?;
    crate::assistant::reminders_changed(app);
    log::info!("alert {} snoozed until {}", a.id, crate::recall::fmt(&due));
    Some((a, due))
}

/// Esc while a reminder or alarm card is up: dismiss it and close the card. False when no such
/// card is showing.
pub fn escape(app: &AppHandle) -> bool {
    if !crate::hotkey::alert_shown() {
        return false;
    }
    crate::assistant::interrupt();
    dismiss();
    crate::assistant::end_conversation();
    crate::pipeline::emit_overlay(app, crate::pipeline::OverlayState { phase: "idle", ..Default::default() });
    true
}
