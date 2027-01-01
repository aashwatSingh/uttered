use super::*;
use crate::model::MeetingStatus;

struct Room {
    dir: tempfile::TempDir,
    store: Store,
}

fn room() -> Room {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("meetings")).unwrap();
    let (store, _) = Store::open(&dir.path().join("uttered.db")).unwrap();
    Room { dir, store }
}

/// To set its time. Windows opens a folder only for those who say that they
/// mean one.
fn open_folder(path: &Path) -> std::fs::File {
    let mut options = std::fs::OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        options.write(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    #[cfg(not(windows))]
    options.read(true);
    options.open(path).unwrap()
}

impl Room {
    fn root(&self) -> PathBuf {
        self.dir.path().join("meetings")
    }

    /// A folder with sound, last touched so many days ago.
    fn sound(&self, note: &str, days: u64) -> PathBuf {
        let f = folder(&self.root(), note);
        std::fs::create_dir(&f).unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(days * 24 * 3600);
        for side in [Side::You, Side::Them] {
            std::fs::write(file_of(&f, side), b"sound").unwrap();
            std::fs::File::options().write(true).open(file_of(&f, side)).unwrap().set_modified(old).unwrap();
        }
        open_folder(&f).set_modified(old).unwrap();
        f
    }

    fn sweep(&self) {
        sweep(&self.root(), &self.dir.path().join("uttered.db"), &self.store);
    }
}

#[test]
fn a_sweep_deletes_only_what_nobody_can_want() {
    let r = room();
    let id = r.store.create_meeting(None, 1).unwrap();
    let done = r.store.create_meeting(None, 2).unwrap();
    r.store.change_meeting(&done, |m| (m.audio, m.status) = (false, MeetingStatus::Ready)).unwrap();
    let (mine, left, new, old) = (r.sound(&id, 90), r.sound(&done, 0), r.sound("unknown", 1), r.sound("older", 8));
    assert!(is_old(&old) && !is_old(&new), "the system says when a folder was changed");
    // A new file in an old folder: somebody works in there.
    let used = r.sound("used", 8);
    std::fs::write(used.join("new"), b"x").unwrap();
    assert!(!is_old(&used));
    r.sweep();
    assert!(mine.is_dir() && has_sound(&mine), "a meeting names it");
    assert!(!left.exists(), "it was to be deleted before");
    assert!(new.is_dir(), "a few days old");
    assert!(!old.exists());
}

/// The damaged file may name them, and somebody may bring it back.
#[test]
fn a_sweep_keeps_everything_while_a_damaged_database_lies_there() {
    let r = room();
    let old = r.sound("older", 80);
    std::fs::write(r.dir.path().join("uttered.db.damaged-17"), b"x").unwrap();
    r.sweep();
    assert!(has_sound(&old));
    let marked = r.sound("deleted", 0);
    condemn(&marked);
    r.sweep();
    assert!(!marked.exists(), "but not what the person deleted");
}

#[test]
fn what_cannot_be_deleted_yet_keeps_its_mark() {
    let r = room();
    let f = r.sound("m", 0);
    // A folder in the way is as stubborn as a file that is held.
    let stubborn = f.join("held");
    std::fs::create_dir(&stubborn).unwrap();
    condemn(&f);
    assert!(!erase_now(&f));
    assert!(f.join(CONDEMNED).exists() && !has_sound(&f), "the rest is gone already");
    std::fs::remove_dir(&stubborn).unwrap();
    r.sweep();
    assert!(!f.exists());
}

/// The same note can be recorded into again after its meeting was discarded.
#[test]
fn a_late_deletion_does_not_touch_the_next_recording() {
    let r = room();
    let f = r.sound("m", 0);
    let stubborn = f.join("held");
    std::fs::create_dir(&stubborn).unwrap();
    erase(&f);
    assert!(prepare(&f).is_err(), "something of the last one is still there");
    std::fs::remove_dir(&stubborn).unwrap();
    prepare(&f).unwrap();
    std::fs::write(file_of(&f, Side::You), b"new").unwrap();
    // Longer than the first tries of the deletion take.
    std::thread::sleep(Duration::from_millis(900));
    assert!(has_sound(&f));
}

#[test]
fn an_id_from_a_page_cannot_lead_elsewhere() {
    let root = Path::new("/data/meetings");
    assert_eq!(folder(root, "a1-B2"), root.join("a1-B2"));
    assert_eq!(folder(root, "../../etc"), root.join("etc"));
    assert_eq!(folder(root, ".."), root.join("none"));
    assert_eq!(folder(root, ""), root.join("none"));
}

/// The person was told that it is gone. So if neither cutting, silencing nor
/// deleting the file works, the whole folder goes at the next start.
#[test]
fn a_recording_that_cannot_be_cut_goes_as_a_whole() {
    let r = room();
    let id = r.store.create_meeting(None, 1).unwrap();
    let f = r.sound(&id, 0);
    let stubborn = file_of(&f, Side::You);
    std::fs::remove_file(&stubborn).unwrap();
    std::fs::create_dir(&stubborn).unwrap();
    cut_off(&stubborn, 1_000);
    assert!(f.join(CONDEMNED).exists());
    std::fs::remove_dir(&stubborn).unwrap();
    r.sweep();
    assert!(!f.exists());
    cut_off(&stubborn, 1_000);
}
