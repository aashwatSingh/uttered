//! The sound of meetings on disk: where it is, how long it stays, and how it
//! goes. Every meeting has a folder of its own, named after its note.
//!
//! What is to be deleted may be held by a virus scanner for a moment, or
//! Uttered may close in the middle. So a folder that has to go is marked first,
//! and a marked one goes at the next start at the latest.

use super::hands::file_of;
use crate::store::Store;
use std::path::{Path, PathBuf};
use std::time::Duration;
use uttered_engine::{cut_off_recording, silence_recording, Side};

/// A file with this name says that the folder has to go.
const CONDEMNED: &str = "delete";
/// And this one that the whole meeting has to, which the database may not know.
/// It says whether the note stays in any case.
const DISCARDED: &str = "discard";
/// A recording in here could not be opened. The next start tries again.
const AGAIN: &str = "again";
/// How many attempts to write it down have begun and not come back: a crash
/// inside the speech library ends the whole program.
const TRIES: &str = "tries";
/// After so many, a start does not try again by itself.
pub(super) const ENOUGH_TRIES: u32 = 2;
/// How long a folder stays that no meeting names. The database may have been
/// damaged, and somebody may bring it back.
const UNNAMED: Duration = Duration::from_secs(7 * 24 * 3600);

pub(super) fn folder(root: &Path, note: &str) -> PathBuf {
    // Ids are made by us and have no other characters, but they come back from a page.
    let name: String = note.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    root.join(if name.is_empty() { "none".into() } else { name })
}

/// Says that this folder has to go, whatever happens next.
pub(super) fn condemn(folder: &Path) {
    mark(folder, CONDEMNED, "");
}

/// The same for the meeting with everything in it. Also where there is no sound
/// left: the marks are how the next start knows, if the database does not let go.
pub(super) fn condemn_all(folder: &Path, keep_note: bool) {
    if let Err(e) = crate::files::private_dir(folder) {
        log::warn!("meeting: a folder could not be marked: {e}");
    }
    condemn(folder);
    mark(folder, DISCARDED, if keep_note { "keep" } else { "" });
}

fn mark(folder: &Path, name: &str, text: &str) {
    if folder.is_dir() {
        if let Err(e) = std::fs::write(folder.join(name), text) {
            log::warn!("meeting: a folder could not be marked: {e}");
        }
    }
}

/// If the meeting has to go: whether its note stays in any case.
pub(super) fn is_discarded(folder: &Path) -> Option<bool> {
    std::fs::read_to_string(folder.join(DISCARDED)).ok().map(|text| text == "keep")
}

/// The two sound files of a meeting.
pub(super) fn sound_files(folder: &Path) -> [PathBuf; 2] {
    [Side::You, Side::Them].map(|side| file_of(folder, side))
}

/// Deletes the sound and leaves the marks, so that the next start goes on.
pub(super) fn empty(folder: &Path) {
    for file in sound_files(folder) {
        let _ = std::fs::remove_file(file);
    }
}

pub(super) fn try_again(folder: &Path, later: bool) {
    if later {
        mark(folder, AGAIN, "");
    } else {
        let _ = std::fs::remove_file(folder.join(AGAIN));
    }
}

pub(super) fn is_for_later(folder: &Path) -> bool {
    folder.join(AGAIN).exists()
}

pub(super) fn tries(folder: &Path) -> u32 {
    std::fs::read_to_string(folder.join(TRIES)).ok().and_then(|n| n.trim().parse().ok()).unwrap_or(0)
}

/// Written before an attempt begins. 0: one has come back.
pub(super) fn set_tries(folder: &Path, tries: u32) {
    if tries > 0 {
        mark(folder, TRIES, &tries.to_string());
    } else {
        let _ = std::fs::remove_file(folder.join(TRIES));
    }
}

/// Makes the folder for a new recording. The note may have had one before, of
/// which something is still there.
pub(super) fn prepare(folder: &Path) -> std::io::Result<()> {
    if folder.exists() && !erase_now(folder) {
        return Err(std::io::ErrorKind::ResourceBusy.into());
    }
    crate::files::private_dir(folder)
}

/// Deletes the sound of a meeting. What cannot be deleted now is tried again
/// for a while, and at the next start.
pub(super) fn erase(folder: &Path) {
    condemn(folder);
    if erase_now(folder) {
        return;
    }
    log::warn!("meeting: the sound could not be deleted yet");
    let folder = folder.to_path_buf();
    let again = move || {
        for ms in [50, 100, 200, 400, 800, 1_600, 3_200] {
            std::thread::sleep(Duration::from_millis(ms));
            // Without the mark it is the folder of a new recording by now.
            if !folder.join(CONDEMNED).exists() || erase_now(&folder) {
                return;
            }
        }
    };
    let _ = std::thread::Builder::new().name("erase".into()).spawn(again);
}

/// True if nothing is left. The marks go last.
fn erase_now(folder: &Path) -> bool {
    let Ok(files) = std::fs::read_dir(folder) else { return !folder.exists() };
    let (marks, sound): (Vec<_>, Vec<_>) = files.flatten().map(|f| f.path()).partition(|p| p.ends_with(CONDEMNED) || p.ends_with(DISCARDED));
    let gone = |p: &PathBuf| std::fs::remove_file(p).is_ok() || !p.exists();
    sound.iter().filter(|p| !gone(p)).count() == 0 && marks.iter().all(gone) && std::fs::remove_dir(folder).is_ok()
}

/// Removes everything from this moment on. If the file cannot be made shorter,
/// that part is silenced, and if that fails too, the whole file goes: the
/// person has asked for it to be gone.
pub(super) fn cut_off(file: &Path, at_ms: u64) {
    if !file.exists() {
        return;
    }
    let Err(e) = cut_off_recording(file, at_ms) else { return };
    log::warn!("meeting: a recording could not be cut: {:?}", e.kind());
    silence(file, at_ms, u64::MAX);
}

pub(super) fn silence(file: &Path, from_ms: u64, to_ms: u64) {
    if !file.exists() {
        return;
    }
    if let Err(e) = silence_recording(file, from_ms, to_ms) {
        log::error!("meeting: a part of a recording could not be silenced: {:?}", e.kind());
        if std::fs::remove_file(file).is_err() {
            file.parent().into_iter().for_each(condemn);
        }
    }
}

/// Whether there is any sound of this meeting.
pub(super) fn has_sound(folder: &Path) -> bool {
    sound_files(folder).iter().any(|file| file.is_file())
}

/// Deletes what is left of sound that had to go, and folders that no meeting
/// names. The latter only when they are old, and never while a damaged database
/// lies beside ours, which may name them.
pub(super) fn sweep(root: &Path, database: &Path, store: &Store) {
    let Ok(folders) = std::fs::read_dir(root) else { return };
    let damaged = database
        .file_name()
        .map(|n| format!("{}.damaged-", n.to_string_lossy()))
        .zip(database.parent().and_then(|d| std::fs::read_dir(d).ok()))
        .is_some_and(|(name, files)| files.flatten().any(|f| f.file_name().to_string_lossy().starts_with(&name)));
    for folder in folders.flatten().map(|f| f.path()).filter(|p| p.is_dir()) {
        let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let goes = if folder.join(CONDEMNED).exists() {
            // Its mark is all that says so as long as the database has it.
            is_discarded(&folder).is_none() || matches!(store.meeting(&name), Ok(None))
        } else {
            match store.meeting(&name) {
                Ok(Some(m)) => !m.audio,
                Ok(None) => !damaged && is_old(&folder),
                Err(_) => false,
            }
        };
        if goes {
            log::info!("meeting: deleting sound that is no longer needed");
            erase(&folder);
        }
    }
}

/// Nothing in it was touched for a while.
fn is_old(folder: &Path) -> bool {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path());
    files.chain([folder.to_path_buf()]).all(|p| {
        let changed = std::fs::metadata(&p).and_then(|m| m.modified());
        changed.is_ok_and(|t| t.elapsed().unwrap_or_default() >= UNNAMED)
    })
}

#[cfg(test)]
#[path = "keep_tests.rs"]
mod tests;
