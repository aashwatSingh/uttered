//! File operations that survive a virus scanner looking over our shoulder.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

/// A small file for the speech library, which only reads from disk. Gone when
/// dropped.
pub(crate) struct Temporary(PathBuf);

impl Temporary {
    pub fn new(name: &str, contents: &[u8]) -> io::Result<Self> {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!("uttered-{}-{n}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // `create_new` never follows a link that somebody else put there.
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
        let file_guard = Self(path);
        file.write_all(contents)?;
        Ok(file_guard)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = remove_file_patiently(&self.0);
    }
}

/// Renames, and tries again for a while when something holds the file open.
/// Windows scanners and indexers do that for a moment after a file is written.
pub(crate) fn rename_patiently(from: &Path, to: &Path) -> io::Result<()> {
    patiently(|| std::fs::rename(from, to))
}

/// Removes a folder and what is in it. A missing folder is fine.
pub(crate) fn remove_dir_patiently(dir: &Path) -> io::Result<()> {
    patiently(|| match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    })
}

pub(crate) fn remove_file_patiently(path: &Path) -> io::Result<()> {
    patiently(|| match std::fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    })
}

/// Up to about 6 seconds in total.
fn patiently(mut action: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let mut wait = Duration::from_millis(20);
    loop {
        match action() {
            Err(e) if is_busy(&e) && wait < Duration::from_secs(4) => {
                std::thread::sleep(wait);
                wait *= 2;
            }
            other => return other,
        }
    }
}

/// Access denied, sharing violation, lock violation, folder not empty yet.
fn is_busy(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33 | 145))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_errors_are_reported_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let started = std::time::Instant::now();
        assert!(rename_patiently(&dir.path().join("a"), &dir.path().join("b")).is_err());
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(remove_dir_patiently(&dir.path().join("a")).is_ok());
        assert!(remove_file_patiently(&dir.path().join("a")).is_ok());
    }

    /// Holds a file the way a scanner does: open, without sharing deletion.
    #[cfg(windows)]
    #[test]
    fn waits_for_a_scanner_to_let_go() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::write(&from, b"x").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&from).unwrap();
        assert!(std::fs::rename(&from, &to).is_err(), "the file should be held");
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        rename_patiently(&from, &to).unwrap();
        release.join().unwrap();
        assert!(to.exists());
    }
}
