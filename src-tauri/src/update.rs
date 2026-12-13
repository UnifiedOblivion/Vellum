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

use std::cmp::Ordering as CmpOrdering;
use std::path::{Path, PathBuf};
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

#[derive(Serialize, Deserialize)]
struct Declined {
    version: String,
}

static STATUS: Mutex<Option<Status>> = Mutex::new(None);
static PENDING: Mutex<Option<Update>> = Mutex::new(None);
/// The verified installer, kept between download and apply (and for a retry after "wait").
static DOWNLOADED: Mutex<Option<(Update, Vec<u8>)>> = Mutex::new(None);
static CHECKING: AtomicBool = AtomicBool::new(false);
static INSTALLING: AtomicBool = AtomicBool::new(false);
/// Kept for the whole launch after an update installed (unlike `Status::just_updated`, which is
/// consumed once by the first window), so the background prompt stays quiet unless a newer version
/// still appears.
static JUST_UPDATED_ON_LAUNCH: Mutex<Option<String>> = Mutex::new(None);
/// Cached declined version from `update-declined.json` so a restart doesn't re-ask.
static DECLINED: Mutex<Option<String>> = Mutex::new(None);

fn marker_path() -> PathBuf {
    crate::settings::data_dir().join("update-pending.json")
}

fn declined_path() -> PathBuf {
    crate::settings::data_dir().join("update-declined.json")
}

fn read_declined_from(path: &Path) -> Option<String> {
    let raw = std::fs::read(path).ok()?;
    let d: Declined = serde_json::from_slice(&raw).ok()?;
    let v = d.version.trim();
    (!v.is_empty()).then(|| v.to_string())
}

fn write_declined_to(path: &Path, version: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec(&Declined { version: version.trim().to_string() }).unwrap_or_default();
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// Semver-aware version comparison (`0.3.10` > `0.3.9`, `0.3.1` > `0.3.1-rc.1`).
/// Strips an optional leading `v` and ignores build metadata after `+`.
pub(crate) fn compare_versions(a: &str, b: &str) -> CmpOrdering {
    fn split(v: &str) -> (&str, Option<&str>) {
        let v = v.trim().strip_prefix('v').unwrap_or(v.trim());
        let v = v.split_once('+').map_or(v, |(core, _)| core);
        match v.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (v, None),
        }
    }
    let (ac, ap) = split(a);
    let (bc, bp) = split(b);
    let a_nums: Vec<u64> = ac.split('.').map(|s| s.parse().unwrap_or(0)).collect();
    let b_nums: Vec<u64> = bc.split('.').map(|s| s.parse().unwrap_or(0)).collect();
    let len = a_nums.len().max(b_nums.len());
    for i in 0..len {
        let an = a_nums.get(i).copied().unwrap_or(0);
        let bn = b_nums.get(i).copied().unwrap_or(0);
        match an.cmp(&bn) {
            CmpOrdering::Equal => {}
            ord => return ord,
        }
    }
    match (ap, bp) {
        (None, None) => CmpOrdering::Equal,
        (None, Some(_)) => CmpOrdering::Greater,
        (Some(_), None) => CmpOrdering::Less,
        (Some(x), Some(y)) => x.cmp(y),
    }
}

/// Pure decision for whether the background update popup should ask about `available_version`.
pub(crate) fn should_prompt_update(
    available_version: &str,
    declined: Option<&str>,
    prompted_this_session: Option<&str>,
    just_updated: Option<&str>,
    sandbox_system: bool,
    busy: bool,
    installing: bool,
) -> bool {
    if !sandbox_system || busy || installing {
        return false;
    }
    if available_version.trim().is_empty() {
        return false;
    }
    if prompted_this_session.is_some_and(|p| p == available_version) {
        return false;
    }
    if declined.is_some_and(|d| compare_versions(available_version, d) != CmpOrdering::Greater) {
        return false;
    }
    if just_updated.is_some_and(|j| compare_versions(available_version, j) != CmpOrdering::Greater) {
        return false;
    }
    true
}

pub(crate) fn is_installing() -> bool {
    INSTALLING.load(Ordering::Acquire)
}

pub(crate) fn current_available() -> Option<Available> {
    STATUS.lock().as_ref().and_then(|s| s.available.clone())
}

pub(crate) fn declined_version() -> Option<String> {
    DECLINED.lock().clone()
}

pub(crate) fn just_updated_on_launch() -> Option<String> {
    JUST_UPDATED_ON_LAUNCH.lock().clone()
}

/// Persists a declined version so restarts do not re-ask until a newer version appears.
pub(crate) fn decline_version(version: &str) {
    let v = version.trim();
    if v.is_empty() {
        return;
    }
    *DECLINED.lock() = Some(v.to_string());
    if let Err(e) = write_declined_to(&declined_path(), v) {
        log::warn!("update: could not save declined version {v}: {e}");
    }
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

/// Pure check for build modes where the in-app updater must stay inactive (sandbox, portable, or
/// development / Cargo build-tree binaries).
fn update_disabled_reason(sandbox_system: bool, portable: bool, dev_binary: bool) -> Option<&'static str> {
    if !sandbox_system {
        Some("Updates are off in a sandbox build.")
    } else if portable {
        Some("Portable builds update by replacing Vellum.exe from GitHub Releases (keep your data folder).")
    } else if dev_binary {
        Some("Updates are off in a development build.")
    } else {
        None
    }
}

/// Called once from setup: notes an update that just installed, then checks in the background.
/// Returns true when this launch follows an update, so the main window opens even if the
/// installer restarted Vellum with `--background`.
pub fn start(app: &AppHandle) -> bool {
    if update_disabled_reason(crate::sandbox::system(), crate::settings::is_portable(), crate::settings::is_dev_binary()).is_some() {
        return false;
    }
    let current = app.package_info().version.to_string();
    *DECLINED.lock() = read_declined_from(&declined_path());
    let mut updated = false;
    if let Ok(raw) = std::fs::read(marker_path()) {
        let _ = std::fs::remove_file(marker_path());
        if let Ok(m) = serde_json::from_slice::<Marker>(&raw) {
            if m.to == current {
                log::info!("update: now on {current} (was {})", m.from);
                updated = true;
                *JUST_UPDATED_ON_LAUNCH.lock() = Some(current.clone());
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
    if let Some(reason) = update_disabled_reason(crate::sandbox::system(), crate::settings::is_portable(), crate::settings::is_dev_binary()) {
        return Err(reason.into());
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
    match &out {
        Ok(Some(_)) => crate::prompt::enqueue_update(app),
        Ok(None) => crate::prompt::clear_update(),
        Err(_) => {}
    }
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

    #[test]
    fn compares_versions_numerically_and_handles_prereleases() {
        assert_eq!(compare_versions("0.3.2", "0.3.1"), CmpOrdering::Greater);
        assert_eq!(compare_versions("0.3.10", "0.3.9"), CmpOrdering::Greater);
        assert_eq!(compare_versions("v0.3.1", "0.3.1"), CmpOrdering::Equal);
        assert_eq!(compare_versions("0.3.1", "0.3.1-rc.1"), CmpOrdering::Greater);
        assert_eq!(compare_versions("0.3.1-rc.1", "0.3.1"), CmpOrdering::Less);
    }

    #[test]
    fn prompts_once_per_version_and_asks_again_for_newer_version() {
        // Fresh new version, idle/not busy, not sandbox: asks.
        assert!(should_prompt_update("0.3.1", None, None, None, true, false, false));
        // Already prompted this session for the same version: does not ask again.
        assert!(!should_prompt_update("0.3.1", None, Some("0.3.1"), None, true, false, false));
        // Declined version: does not ask again for same or older version.
        assert!(!should_prompt_update("0.3.1", Some("0.3.1"), None, None, true, false, false));
        assert!(!should_prompt_update("0.3.0", Some("0.3.1"), None, None, true, false, false));
        // Newer version after a declined one: asks again.
        assert!(should_prompt_update("0.3.2", Some("0.3.1"), None, None, true, false, false));
        assert!(should_prompt_update("0.3.10", Some("0.3.9"), None, None, true, false, false));
    }

    #[test]
    fn respects_sandbox_busy_installing_and_just_updated() {
        assert!(!should_prompt_update("0.3.1", None, None, None, false, false, false));
        assert!(!should_prompt_update("0.3.1", None, None, None, true, true, false));
        assert!(!should_prompt_update("0.3.1", None, None, None, true, false, true));
        // Launch right after updating to 0.3.1: do not prompt for 0.3.1 (or older),
        // but do prompt if 0.3.2 (newer still) is published.
        assert!(!should_prompt_update("0.3.1", None, None, Some("0.3.1"), true, false, false));
        assert!(!should_prompt_update("0.3.0", None, None, Some("0.3.1"), true, false, false));
        assert!(should_prompt_update("0.3.2", None, None, Some("0.3.1"), true, false, false));
    }

    #[test]
    fn declined_version_file_round_trips_in_temp_dir() {
        let path = std::env::temp_dir().join(format!("vellum-declined-test-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert_eq!(read_declined_from(&path), None);
        write_declined_to(&path, "0.3.1").unwrap();
        assert_eq!(read_declined_from(&path).as_deref(), Some("0.3.1"));
        write_declined_to(&path, "0.3.2").unwrap();
        assert_eq!(read_declined_from(&path).as_deref(), Some("0.3.2"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn updater_stays_off_in_sandbox_portable_and_dev_builds() {
        assert_eq!(update_disabled_reason(true, false, false), None);
        assert_eq!(update_disabled_reason(false, false, false), Some("Updates are off in a sandbox build."));
        assert!(update_disabled_reason(true, true, false).unwrap().contains("Portable builds"));
        assert_eq!(update_disabled_reason(true, false, true), Some("Updates are off in a development build."));
        assert_eq!(update_disabled_reason(false, true, true), Some("Updates are off in a sandbox build."));
        assert!(update_disabled_reason(true, true, true).unwrap().contains("Portable builds"));
    }
}
