//! In-app updates from the public repo's GitHub Releases.
//!
//! A release carries `latest.json` (version, notes, the signed NSIS installer's URL and its
//! signature). Vellum reads it 30 seconds after launch and then every six hours: one small HTTPS
//! request, with nothing running in between. When a newer version exists, the main window shows
//! an Update control. Updating is two steps, so the window can save what it holds in between:
//! `update_download` fetches the installer and checks its signature (which must also name the
//! announced version) against the public key in `tauri.conf.json`; `update_apply` hands over to
//! the installer (passive: a progress bar, no questions), which reopens Vellum on the new version.
//! An unpublished or private repo answers 404: the sidebar stays quiet, and Settings › About says
//! no release is published yet.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

const FIRST_CHECK: Duration = Duration::from_secs(30);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// A download that stops sending for this long has stalled; the button comes back.
const STALL: Duration = Duration::from_secs(30);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Available {
    pub version: String,
    pub current: String,
    /// The release notes `latest.json` carries (the tag message the release was built from).
    pub notes: Option<String>,
}

#[derive(Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub current: String,
    pub available: Option<Available>,
    /// When the last check finished, in Unix milliseconds.
    pub checked_ms: Option<i64>,
    /// Why the last check failed, in words for the About section.
    pub error: Option<String>,
    pub checking: bool,
    pub installing: bool,
    /// Set once on the first launch after an update installed: the version now running.
    pub just_updated: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    /// 0–100, or None while the size is unknown.
    percent: Option<u8>,
}

#[derive(Serialize, Deserialize)]
struct Marker {
    from: String,
    to: String,
}

static STATUS: Mutex<Option<Status>> = Mutex::new(None);
static PENDING: Mutex<Option<Update>> = Mutex::new(None);
/// The verified installer, kept between download and apply (and for a retry after "wait").
static DOWNLOADED: Mutex<Option<(Update, Vec<u8>)>> = Mutex::new(None);
static CHECKING: AtomicBool = AtomicBool::new(false);
static INSTALLING: AtomicBool = AtomicBool::new(false);

fn marker_path() -> std::path::PathBuf {
    crate::settings::data_dir().join("update-pending.json")
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn with_status<T>(app: &AppHandle, f: impl FnOnce(&mut Status) -> T) -> T {
    let mut g = STATUS.lock();
    let s = g.get_or_insert_with(|| Status { current: app.package_info().version.to_string(), ..Default::default() });
    f(s)
}

fn publish(app: &AppHandle) {
    let s = with_status(app, |s| {
        s.checking = CHECKING.load(Ordering::Relaxed);
        s.installing = INSTALLING.load(Ordering::Relaxed);
        let mut out = s.clone();
        // The "just updated" note is for the first window that asks, not for every event.
        out.just_updated = None;
        out
    });
    let _ = app.emit_to("main", "vellum://update", s);
}

/// Called once from setup: notes an update that just installed, then checks in the background.
/// Returns true when this launch follows an update, so the main window opens even if the
/// installer restarted Vellum with `--background`.
pub fn start(app: &AppHandle) -> bool {
    if !crate::sandbox::system() {
        return false;
    }
    let current = app.package_info().version.to_string();
    let mut updated = false;
    if let Ok(raw) = std::fs::read(marker_path()) {
        let _ = std::fs::remove_file(marker_path());
        if let Ok(m) = serde_json::from_slice::<Marker>(&raw) {
            if m.to == current {
                log::info!("update: now on {current} (was {})", m.from);
                updated = true;
                with_status(app, |s| s.just_updated = Some(current.clone()));
            } else {
                log::warn!("update: {} did not install; still on {current}", m.to);
            }
        }
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        // The installer has long exited by now, so its copy in %TEMP% can go.
        if updated {
            sweep_installers(&app);
        }
        loop {
            let _ = check(&app).await;
            tokio::time::sleep(EVERY).await;
        }
    });
    updated
}

/// Removes the updater's folders in %TEMP% (`<app>-<version>-updater-*`, one per attempt).
fn sweep_installers(app: &AppHandle) {
    let prefix = format!("{}-", app.package_info().name);
    let Ok(dir) = std::fs::read_dir(std::env::temp_dir()) else { return };
    for e in dir.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(&prefix) && name.contains("-updater-") && e.path().is_dir() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Plain words for a failed check or download; the full error goes to the log.
fn explain(e: &Error) -> String {
    match e {
        Error::ReleaseNotFound | Error::TargetNotFound(_) | Error::TargetsNotFound(_) => "No release is published yet.".into(),
        Error::Reqwest(_) | Error::Network(_) => "Couldn't reach GitHub. Check your connection and try again.".into(),
        Error::Minisign(_) | Error::SignatureUtf8(_) | Error::SignedVersionMismatch { .. } | Error::MissingSignedVersion | Error::Base64(_) => {
            "The download's signature didn't match, so it wasn't installed.".into()
        }
        _ => "Something went wrong. Try again later.".into(),
    }
}

fn show_tray(app: &AppHandle, visible: bool) {
    if let Some(t) = app.tray_by_id("vellum") {
        let _ = t.set_visible(visible);
    }
}

async fn check(app: &AppHandle) -> Result<Option<Available>, String> {
    if !crate::sandbox::system() {
        return Err("Updates are off in a sandbox build.".into());
    }
    // Mid-install, a check could swap the release out from under the download.
    if INSTALLING.load(Ordering::Acquire) {
        return Err("An update is installing.".into());
    }
    if CHECKING.swap(true, Ordering::AcqRel) {
        return Err("A check is already running.".into());
    }
    publish(app);
    let h = app.clone();
    let result = async {
        let updater = app
            .updater_builder()
            .timeout(Duration::from_secs(60))
            // Also reaches the download, which has no overall limit: a stall ends it.
            .configure_client(|b| b.read_timeout(STALL))
            // The installer takes over from here; leave no stale icon in the notification area.
            .on_before_exit(move || {
                // The process ends inside the updater, past the app's own exit events, and the
                // updater has no hook after the installer has started: this is the last one.
                // If the installer then fails to start, the window that is still open has
                // already been told which deletes went through (`commit_pending`).
                crate::commit_pending(&h);
                show_tray(&h, false);
                log::info!("update: handing over to the installer");
            })
            .build()?;
        updater.check().await
    }
    .await;
    let out = match result {
        Ok(Some(u)) => {
            let a = Available {
                version: u.version.clone(),
                current: u.current_version.clone(),
                notes: u.body.clone().filter(|b| !b.trim().is_empty()),
            };
            log::info!("update: {} is available (running {})", a.version, a.current);
            *PENDING.lock() = Some(u);
            with_status(app, |s| {
                s.available = Some(a.clone());
                s.error = None;
            });
            Ok(Some(a))
        }
        Ok(None) => {
            *PENDING.lock() = None;
            *DOWNLOADED.lock() = None;
            with_status(app, |s| {
                s.available = None;
                s.error = None;
            });
            Ok(None)
        }
        Err(e) => {
            log::info!("update: check failed: {e}");
            let why = explain(&e);
            // A failed check keeps an update it already found: the installer is still there.
            with_status(app, |s| s.error = Some(why.clone()));
            Err(why)
        }
    };
    with_status(app, |s| s.checked_ms = Some(now_ms()));
    CHECKING.store(false, Ordering::Release);
    publish(app);
    out
}

#[tauri::command]
pub fn update_status(app: AppHandle) -> Status {
    with_status(&app, |s| {
        s.checking = CHECKING.load(Ordering::Relaxed);
        s.installing = INSTALLING.load(Ordering::Relaxed);
        let out = s.clone();
        s.just_updated = None;
        out
    })
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<Status, String> {
    check(&app).await?;
    Ok(update_status(app))
}

/// Stops an update attempt: the button comes back and the reason goes to the caller.
fn stop(app: &AppHandle, why: String) -> Result<(), String> {
    let _ = std::fs::remove_file(marker_path());
    // The plugin hides the tray icon just before starting the installer; if that then failed,
    // Vellum is still running and needs it back.
    show_tray(app, true);
    INSTALLING.store(false, Ordering::Release);
    publish(app);
    Err(why)
}

/// The download is in hand. The window that asked carries on to `update_apply` (its own flag
/// keeps the button busy meanwhile); if that window was closed first, the next click goes
/// straight to the installer, so the shared flag must not stay set.
fn ready() {
    INSTALLING.store(false, Ordering::Release);
}

/// Step one: downloads the installer and verifies its signature. Resolves when it is ready to
/// apply; the window then saves what it holds and calls `update_apply`.
#[tauri::command]
pub async fn update_download(app: AppHandle) -> Result<(), String> {
    if crate::pipeline::busy() {
        return Err("Finish dictating first, then update.".into());
    }
    let Some(update) = PENDING.lock().clone() else {
        return Err("No update is ready. Check again in Settings › About.".into());
    };
    if INSTALLING.swap(true, Ordering::AcqRel) {
        return Err("The update is already downloading.".into());
    }
    publish(&app);
    if DOWNLOADED.lock().as_ref().is_some_and(|(u, _)| u.version == update.version) {
        let _ = app.emit_to("main", "vellum://update-progress", Progress { percent: Some(100) });
        ready();
        return Ok(());
    }

    let (mut got, mut shown, mut at) = (0u64, None::<u8>, Instant::now());
    let h = app.clone();
    let bytes = update
        .download(
            |n, total| {
                got += n as u64;
                let pct = total.filter(|t| *t > 0).map(|t| ((got * 100) / t).min(100) as u8);
                // At most one event per whole percent, and never more than ten a second.
                if pct != shown && (at.elapsed() >= Duration::from_millis(100) || pct == Some(100)) {
                    shown = pct;
                    at = Instant::now();
                    let _ = h.emit_to("main", "vellum://update-progress", Progress { percent: pct });
                }
            },
            || {},
        )
        .await;
    match bytes {
        Ok(b) => {
            *DOWNLOADED.lock() = Some((update.clone(), b));
            ready();
            Ok(())
        }
        Err(e) => {
            log::warn!("update: download failed: {e}");
            stop(&app, explain(&e))
        }
    }
}

/// Step two: starts the verified installer, which closes Vellum and reopens it on the new
/// version. Returns only if something stopped that.
#[tauri::command]
pub async fn update_apply(app: AppHandle) -> Result<(), String> {
    // The installer goes with the release it was downloaded for, whatever a check found since.
    let Some((update, bytes)) = DOWNLOADED.lock().take() else {
        return stop(&app, "The download didn't finish. Try again.".into());
    };
    INSTALLING.store(true, Ordering::Release);
    if crate::pipeline::busy() {
        // Keep the download: the next try starts the installer at once.
        *DOWNLOADED.lock() = Some((update, bytes));
        return stop(&app, "Vellum is busy, so the update waited. Try again when it's done.".into());
    }
    let marker = Marker { from: update.current_version.clone(), to: update.version.clone() };
    let _ = std::fs::write(marker_path(), serde_json::to_vec(&marker).unwrap_or_default());
    // Checks the signature again, then on success starts the installer and exits the process.
    if let Err(e) = update.install(&bytes) {
        log::warn!("update: install failed: {e}");
        return stop(&app, explain(&e));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_a_missing_release_plainly() {
        assert_eq!(explain(&Error::ReleaseNotFound), "No release is published yet.");
        assert!(explain(&Error::Network("503".into())).starts_with("Couldn't reach GitHub"));
        assert!(explain(&Error::MissingSignedVersion).contains("signature"));
    }

    #[test]
    fn work_in_flight_holds_an_update_back() {
        assert!(!crate::pipeline::busy());
        let a = crate::pipeline::Working::begin();
        let b = crate::pipeline::Working::begin();
        assert!(crate::pipeline::busy());
        drop(a);
        assert!(crate::pipeline::busy());
        drop(b);
        assert!(!crate::pipeline::busy());
    }

    #[test]
    fn marker_round_trips() {
        let m = Marker { from: "0.1.0".into(), to: "0.1.1".into() };
        let back: Marker = serde_json::from_slice(&serde_json::to_vec(&m).unwrap()).unwrap();
        assert_eq!((back.from.as_str(), back.to.as_str()), ("0.1.0", "0.1.1"));
    }
}
