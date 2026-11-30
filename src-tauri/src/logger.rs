//! Minimal file logger: %APPDATA%\Vellum\vellum.log, rotated at 2 MB. No transcript text is logged.

use parking_lot::Mutex;
use std::io::Write;

const ROTATE_AT: u64 = 2 * 1024 * 1024;
/// A rotation that could not happen (the old log is held open elsewhere) is tried again after
/// this much more logging, not on every line.
const RETRY_AFTER: u64 = 256 * 1024;

struct Log {
    file: std::fs::File,
    /// Bytes in the file, so it rotates while Vellum runs for weeks too, not only at startup.
    len: u64,
    rotate_at: u64,
}

struct FileLog {
    file: Mutex<Option<Log>>,
}

fn log_path() -> std::path::PathBuf {
    crate::settings::data_dir().join("vellum.log")
}

fn open_log() -> Option<Log> {
    let f = std::fs::OpenOptions::new().create(true).append(true).open(log_path()).ok()?;
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    Some(Log { file: f, len, rotate_at: ROTATE_AT })
}

fn rotate() -> bool {
    std::fs::rename(log_path(), crate::settings::data_dir().join("vellum.old.log")).is_ok()
}

impl Log {
    /// Rename the full log aside and continue in a fresh one. The open handle is kept until the
    /// new file is open (Rust opens files with delete sharing, so renaming it while open works):
    /// if anything fails, lines keep going to the file already open.
    fn roll(&mut self) {
        if rotate() {
            if let Some(fresh) = open_log() {
                *self = fresh;
                return;
            }
        }
        self.rotate_at = self.len + RETRY_AFTER;
    }
}

impl log::Log for FileLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info && (m.target().starts_with("vellum") || m.level() <= log::Level::Warn)
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let line = format!("{} {:<5} {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"), r.level(), r.args());
        if cfg!(debug_assertions) {
            eprint!("{line}");
        }
        if let Some(l) = self.file.lock().as_mut() {
            if l.len > l.rotate_at {
                l.roll();
            }
            if l.file.write_all(line.as_bytes()).is_ok() {
                l.len += line.len() as u64;
            }
        }
    }
    fn flush(&self) {}
}

pub fn init() {
    if std::fs::metadata(log_path()).map(|m| m.len() > ROTATE_AT).unwrap_or(false) {
        rotate();
    }
    let logger = Box::leak(Box::new(FileLog { file: Mutex::new(open_log()) }));
    let _ = log::set_logger(logger);
    log::set_max_level(log::LevelFilter::Info);
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    /// The rotation relies on renaming a log that is still open; Rust's default share mode allows it.
    #[test]
    fn open_file_can_be_renamed() {
        let dir = std::env::temp_dir().join(format!("vellum-log-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.log"), dir.join("b.log"));
        std::fs::write(&b, "old").unwrap();
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&a).unwrap();
        f.write_all(b"one\n").unwrap();
        std::fs::rename(&a, &b).unwrap();
        f.write_all(b"two\n").unwrap();
        drop(f);
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "one\ntwo\n");
        assert!(!a.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
