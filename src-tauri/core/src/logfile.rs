//! A small log file that never grows past two times 1 MB. Never log what
//! was said, clipboard contents, keys pressed or API keys.
use crate::files;
use log::{Level, LevelFilter, Log, Metadata, Record};
use parking_lot::Mutex;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

const LIMIT: u64 = 1024 * 1024;

struct Inner {
    file: Option<File>,
    size: u64,
}

pub struct LogFile {
    path: PathBuf,
    inner: Mutex<Inner>,
}

impl LogFile {
    pub fn new(path: &Path) -> Self {
        let file = files::open_append(path).ok();
        let size = file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
        Self { path: path.into(), inner: Mutex::new(Inner { file, size }) }
    }

    /// Makes this the log of the whole program.
    pub fn install(self) {
        if log::set_boxed_logger(Box::new(self)).is_ok() {
            log::set_max_level(LevelFilter::Info);
        }
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // The message may quote text, the place cannot.
            let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
            log::error!("a thread stopped unexpectedly at {at}");
            before(info);
        }));
    }

    fn write(&self, line: &str) {
        let mut inner = self.inner.lock();
        if inner.size + line.len() as u64 > LIMIT {
            inner.file = None;
            let _ = std::fs::rename(&self.path, self.path.with_extension("old.log"));
            inner.file = files::open_append(&self.path).ok();
            inner.size = 0;
        }
        inner.size += line.len() as u64;
        if let Some(f) = &mut inner.file {
            let _ = f.write_all(line.as_bytes());
        }
    }
}

fn ours(target: &str) -> bool {
    target.starts_with("uttered")
}

impl Log for LogFile {
    fn enabled(&self, m: &Metadata<'_>) -> bool {
        m.level() <= if ours(m.target()) { Level::Info } else { Level::Error }
    }
    fn log(&self, r: &Record<'_>) {
        if !self.enabled(r.metadata()) {
            return;
        }
        // Other people's crates may quote anything, so only say that they complained.
        let line = if ours(r.target()) {
            format!("{} {:5} {}\n", stamp(), r.level(), r.args())
        } else {
            format!("{} {:5} from {}\n", stamp(), r.level(), r.target())
        };
        if cfg!(any(debug_assertions, feature = "e2e")) {
            eprint!("{line}");
        }
        self.write(&line);
    }
    fn flush(&self) {}
}

/// `2026-12-29T10:20:30.123Z`
pub fn stamp() -> String {
    let ms = crate::session::runner::unix_ms();
    let (days, rest) = ((ms / 86_400_000) as i64, ms % 86_400_000);
    // Days to a civil date, counting years from March.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    let (h, min, s) = (rest / 3_600_000, rest / 60_000 % 60, rest / 1_000 % 60);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}.{:03}Z", rest % 1_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_over_and_keeps_strangers_quiet() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uttered.log");
        let log = LogFile::new(&path);
        let say = |target: &str, text: &str| {
            log.log(&Record::builder().target(target).level(Level::Error).args(format_args!("{text}")).build())
        };
        say("some_crate", "secret");
        let line = "x".repeat(100_000);
        for _ in 0..25 {
            say("uttered_core::test", &line);
        }
        let sizes: Vec<u64> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).collect();
        assert_eq!(sizes.len(), 2);
        assert!(sizes.iter().all(|s| *s <= LIMIT), "{sizes:?}");
        let old = std::fs::read_to_string(dir.path().join("uttered.old.log")).unwrap();
        assert!(!old.contains("secret"));
    }

    #[test]
    fn stamp_looks_like_a_date() {
        let s = stamp();
        assert_eq!(s.len(), 24);
        assert!(s.starts_with("20") && s.ends_with('Z'), "{s}");
    }
}
