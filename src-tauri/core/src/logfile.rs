//! A small log file that never grows past two times 1 MB. Never log what
//! was said, clipboard contents, keys pressed or API keys.
//!
//! A thread of its own writes it. A disk can stand still for seconds, and the
//! keys, the session and the windows all have something to say.
use crate::files;
use log::{Level, LevelFilter, Log, Metadata, Record};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

const LIMIT: u64 = 1024 * 1024;
/// A line that took this long to write is worth another line.
const SLOW: Duration = Duration::from_millis(500);
/// How long the end of the program waits for the last lines.
const LAST_LINES: Duration = Duration::from_secs(1);

struct Output {
    path: PathBuf,
    file: Option<File>,
    size: u64,
}

impl Output {
    fn open(path: &Path) -> Self {
        let file = files::open_append(path).ok();
        let size = file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
        Self { path: path.into(), file, size }
    }

    fn write(&mut self, line: &str) {
        if self.size + line.len() as u64 > LIMIT {
            self.file = None;
            let _ = std::fs::rename(&self.path, self.path.with_extension("old.log"));
            self.file = files::open_append(&self.path).ok();
            self.size = 0;
        }
        self.size += line.len() as u64;
        if let Some(f) = &mut self.file {
            let _ = f.write_all(line.as_bytes());
        }
    }
}

enum Item {
    Line(String),
    /// Say so when everything before this is written.
    Flush(Sender<()>),
}

pub struct LogFile(Sender<Item>);

impl LogFile {
    pub fn new(path: &Path) -> Self {
        let mut output = Output::open(path);
        Self::to(move |line| {
            if cfg!(any(debug_assertions, feature = "e2e")) {
                eprint!("{line}");
            }
            output.write(line);
        })
    }

    /// Lines come out in the order they were logged in, each with the time it was logged at.
    fn to(mut write: impl FnMut(&str) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new().name("log".into()).spawn(move || {
            for item in rx {
                match item {
                    Item::Line(line) => {
                        let began = Instant::now();
                        write(&line);
                        let took = began.elapsed();
                        if took > SLOW {
                            write(&format!("{} WARN  log: the last line took {} ms to write\n", stamp(), took.as_millis()));
                        }
                    }
                    Item::Flush(done) => drop(done.send(())),
                }
            }
        });
        Self(tx)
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
            // The program may end with it.
            log::logger().flush();
            before(info);
        }));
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
        let _ = self.0.send(Item::Line(line));
    }
    /// Waits for the lines so far, but not for ever.
    fn flush(&self) {
        let (done, is_done) = mpsc::channel();
        let _ = self.0.send(Item::Flush(done));
        let _ = is_done.recv_timeout(LAST_LINES);
    }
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

    fn say(log: &LogFile, target: &str, text: &str) {
        log.log(&Record::builder().target(target).level(Level::Error).args(format_args!("{text}")).build())
    }

    #[test]
    fn turns_over_and_keeps_strangers_quiet() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uttered.log");
        let log = LogFile::new(&path);
        say(&log, "some_crate", "secret");
        let line = "x".repeat(100_000);
        for _ in 0..25 {
            say(&log, "uttered_core::test", &line);
        }
        log.flush();
        let sizes: Vec<u64> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).collect();
        assert_eq!(sizes.len(), 2);
        assert!(sizes.iter().all(|s| *s <= LIMIT), "{sizes:?}");
        let old = std::fs::read_to_string(dir.path().join("uttered.old.log")).unwrap();
        assert!(!old.contains("secret"));
    }

    #[test]
    fn a_disk_that_stands_still_holds_nobody_up_and_loses_nothing() {
        let (go, gate) = mpsc::channel::<()>();
        let (written, lines) = mpsc::channel();
        let log = LogFile::to(move |line| {
            // Opens for good once `go` is dropped.
            let _ = gate.recv();
            let _ = written.send(line.to_string());
        });
        let began = Instant::now();
        for i in 0..200 {
            say(&log, "uttered_core::test", &format!("line {i}"));
        }
        assert!(began.elapsed() < Duration::from_millis(200), "{:?}", began.elapsed());
        assert!(lines.try_recv().is_err(), "the disk still stands");
        // Not even the end of the program waits for ever.
        log.flush();
        assert!(began.elapsed() < LAST_LINES * 3, "{:?}", began.elapsed());

        drop(go);
        log.flush();
        let lines: Vec<String> = lines.try_iter().collect();
        let (slow, said): (Vec<_>, Vec<_>) = lines.iter().partition(|l| l.contains(" log: "));
        assert_eq!(said.len(), 200);
        assert!(said.iter().enumerate().all(|(i, l)| l.ends_with(&format!(" line {i}\n"))), "in order");
        assert_eq!(slow.len(), 1, "and it says that it had to wait: {slow:?}");
    }

    #[test]
    fn stamp_looks_like_a_date() {
        let s = stamp();
        assert_eq!(s.len(), 24);
        assert!(s.starts_with("20") && s.ends_with('Z'), "{s}");
    }
}
