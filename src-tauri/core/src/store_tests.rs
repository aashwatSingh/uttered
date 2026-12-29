use super::*;
const DAY: Duration = Duration::from_secs(24 * 3600);

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let (s, o) = Store::open(&dir.path().join("uttered.db")).unwrap();
    assert_eq!(o, Opened::Fine);
    (dir, s)
}

fn heard(text: &str) -> HistoryEntry {
    HistoryEntry {
        id: new_id(),
        created_at: now(),
        raw: text.to_lowercase(),
        text: text.into(),
        app: Some("Notepad".into()),
        category: Category::Other,
        mode: Mode::Hold,
        duration_ms: 1_000,
        words: count_words(text).into(),
        model_id: "parakeet-v2".into(),
        polished: false,
        status: Status::Ok,
        error: None,
        has_audio: false,
        edits: vec![Edit { kind: EditKind::Filler, from: "um".into(), to: "".into(), at: Some(0) }],
    }
}

fn word(w: &str) -> DictionaryEntry {
    DictionaryEntry { id: "".into(), word: w.into(), sounds_like: vec![], starred: false, source: Source::Manual, created_at: 0 }
}

#[test]
fn history_comes_back_newest_first_and_in_pages() {
    let (_d, s) = store();
    for i in 0..25 {
        s.put_history(&mut heard(&format!("Entry {i}")), None).unwrap();
    }
    let mut seen = vec![];
    let mut before = None;
    loop {
        let p = s.list_history("", before, 10).unwrap();
        before = p.entries.last().map(|e| e.created_at);
        seen.extend(p.entries.into_iter().map(|e| e.text));
        if !p.more {
            break;
        }
    }
    let want: Vec<_> = (0..25).rev().map(|i| format!("Entry {i}")).collect();
    assert_eq!(seen, want, "entries saved in the same millisecond are neither lost nor doubled");
}

#[test]
fn search_takes_percent_and_underscore_literally() {
    let (_d, s) = store();
    for t in ["100% sure", "100 sure", "a_b", "acb", r"c:\temp"] {
        s.put_history(&mut heard(t), None).unwrap();
    }
    let find = |q: &str| -> Vec<String> {
        s.list_history(q, None, 50).unwrap().entries.into_iter().map(|e| e.text).collect()
    };
    assert_eq!(find("0%"), ["100% sure"]);
    assert_eq!(find("a_b"), ["a_b"]);
    assert_eq!(find(r"c:\t"), [r"c:\temp"]);
    assert_eq!(find("SURE").len(), 2);
    assert_eq!(find("' OR 1=1 --").len(), 0);
    assert_eq!(find("notepad").len(), 5);
}

#[test]
fn an_entry_round_trips_and_can_be_updated() {
    let (_d, s) = store();
    let mut e = heard("Hello");
    s.put_history(&mut e, None).unwrap();
    assert_eq!(s.history_entry(&e.id).unwrap().unwrap().0, e);
    e.text = "Changed".into();
    e.status = Status::Failed;
    s.put_history(&mut e, None).unwrap();
    assert_eq!(s.history_entry(&e.id).unwrap().unwrap().0, e);
    assert_eq!(s.last_text().unwrap(), None, "only what worked can be pasted again");
}

#[test]
fn deleting_and_tidying_remove_the_audio_too() {
    let (d, s) = store();
    let wav = |n: &str| {
        let p = d.path().join(n);
        std::fs::write(&p, b"x").unwrap();
        p
    };
    let (a, b, c) = (wav("a.wav"), wav("b.wav"), wav("c.wav"));
    let mut one = heard("one");
    s.put_history(&mut one, Some(&a)).unwrap();
    let mut two = heard("two");
    two.created_at = now() - 2 * DAY_MS;
    s.put_history(&mut two, Some(&b)).unwrap();
    let mut old = heard("old");
    old.created_at = now() - 20 * DAY_MS;
    s.put_history(&mut old, Some(&c)).unwrap();

    assert!(!s.tidy(Keep::Forever, true).unwrap());
    assert!(!c.exists(), "audio goes after 14 days");
    assert!(!s.history_entry(&old.id).unwrap().unwrap().0.has_audio);
    assert!(s.tidy(Keep::Hours24, true).unwrap());
    assert!(!b.exists() && a.exists());
    s.delete_history(&[one.id]).unwrap();
    assert!(!a.exists());
    assert!(s.list_history("", None, 10).unwrap().entries.is_empty());

    let e = wav("e.wav");
    s.put_history(&mut heard("gone"), Some(&e)).unwrap();
    s.tidy(Keep::Never, true).unwrap();
    assert!(!e.exists());
    assert!(s.list_history("", None, 10).unwrap().entries.is_empty());
}

/// With recordings not kept, only those whose words are safe in the text go.
#[test]
fn without_audio_only_what_became_text_loses_its_recording() {
    let (d, s) = store();
    let mut all = vec![];
    for (status, days) in [Status::Ok, Status::Cancelled, Status::Failed].into_iter().flat_map(|s| [(s, 0), (s, 15)]) {
        let p = d.path().join(format!("{status:?}-{days}.wav"));
        std::fs::write(&p, b"x").unwrap();
        let mut e = HistoryEntry { status, created_at: now() - days * DAY_MS, ..heard("x") };
        s.put_history(&mut e, Some(&p)).unwrap();
        all.push((e.id, p));
    }
    s.tidy(Keep::Forever, false).unwrap();
    let left: Vec<_> = all.iter().filter(|(_, f)| f.exists()).map(|(_, f)| f.file_name().unwrap().to_str().unwrap()).collect();
    assert_eq!(left, ["Cancelled-0.wav", "Failed-0.wav"], "and those only for 14 days");
    for (id, file) in &all {
        assert_eq!(s.history_entry(id).unwrap().unwrap().0.has_audio, file.exists());
    }
}

/// In the database or its log. The third file holds no text, and is locked on Windows.
fn on_disk(dir: &Path, text: &str) -> bool {
    ["uttered.db", "uttered.db-wal"].iter().any(|f| {
        std::fs::read(dir.join(f)).unwrap().windows(text.len()).any(|w| w == text.as_bytes())
    })
}

#[test]
fn deleted_text_is_gone_from_the_disk() {
    let (d, s) = store();
    let mut old = HistoryEntry { created_at: now() - 2 * DAY_MS, ..heard("Marmalade") };
    s.put_history(&mut old, None).unwrap();
    s.tidy(Keep::Hours24, true).unwrap();
    assert!(!on_disk(d.path(), "Marmalade") && !on_disk(d.path(), "marmalade"), "too old");

    let mut e = heard("Tangerine");
    s.put_history(&mut e, None).unwrap();
    assert!(on_disk(d.path(), "Tangerine"));
    s.delete_history(&[e.id]).unwrap();
    assert!(!on_disk(d.path(), "Tangerine"), "deleted from history");

    let n = Note { id: "".into(), title: "Clementine".into(), body: "".into(), updated_at: 0, pinned: false };
    let n = s.save_note(n).unwrap().remove(0);
    s.delete_note(&n.id).unwrap();
    let w = s.save_dictionary(word("Mandarin")).unwrap().remove(0);
    s.delete_dictionary(&w.id).unwrap();
    let t = Snippet { id: "".into(), trigger: "Satsuma".into(), expansion: "Kumquat".into(), created_at: 0 };
    let t = s.save_snippet(t).unwrap().remove(0);
    s.delete_snippet(&t.id).unwrap();
    for text in ["Clementine", "Mandarin", "Satsuma", "Kumquat"] {
        assert!(!on_disk(d.path(), text), "{text}");
    }
}

/// On Windows a file that is being played cannot be deleted.
#[test]
fn a_recording_that_cannot_be_deleted_now_is_not_forgotten() {
    let (d, s) = store();
    let audio = d.path().join("busy.wav");
    std::fs::create_dir(&audio).unwrap();
    let mut e = heard("x");
    s.put_history(&mut e, Some(&audio)).unwrap();
    s.tidy(Keep::Forever, false).unwrap();
    assert_eq!(s.history_entry(&e.id).unwrap().unwrap().1.as_deref(), Some(&*audio));
    std::fs::remove_dir(&audio).unwrap();
    std::fs::write(&audio, b"x").unwrap();
    s.tidy(Keep::Forever, false).unwrap();
    assert!(!audio.exists() && s.history_entry(&e.id).unwrap().unwrap().1.is_none());
}

/// A page can still save what was deleted a moment ago.
#[test]
fn a_late_save_does_not_bring_back_what_was_deleted() {
    let (_d, s) = store();
    let n = Note { id: "".into(), title: "a".into(), body: "b".into(), updated_at: 0, pinned: false };
    let n = s.save_note(n).unwrap().remove(0);
    s.delete_note(&n.id).unwrap();
    assert!(s.save_note(n).unwrap().is_empty());
    let w = s.save_dictionary(word("Uttered")).unwrap().remove(0);
    s.delete_dictionary(&w.id).unwrap();
    assert_eq!(s.save_dictionary(w).unwrap_err().code, "notFound");
    let t = Snippet { id: "".into(), trigger: "sig".into(), expansion: "Me".into(), created_at: 0 };
    let t = s.save_snippet(t).unwrap().remove(0);
    s.delete_snippet(&t.id).unwrap();
    assert_eq!(s.save_snippet(t).unwrap_err().code, "notFound");
    assert!(s.dictionary().unwrap().is_empty() && s.snippets().unwrap().is_empty());
}

#[test]
fn an_update_changes_what_is_there_and_nothing_else() {
    let (d, s) = store();
    let audio = d.path().join("a.wav");
    std::fs::write(&audio, b"x").unwrap();
    let mut e = HistoryEntry { status: Status::Failed, text: "".into(), ..heard("x") };
    s.put_history(&mut e, Some(&audio)).unwrap();

    (e.text, e.status) = ("Retried.".into(), Status::Ok);
    assert!(s.update_history(&mut e, true).unwrap() && e.has_audio);
    assert_eq!(s.history_entry(&e.id).unwrap().unwrap(), (e.clone(), Some(audio)));
    assert!(s.update_history(&mut e, false).unwrap() && !e.has_audio);
    assert!(s.update_history(&mut e, true).unwrap() && !e.has_audio, "a recording that is gone stays gone");
    assert_eq!(s.history_entry(&e.id).unwrap().unwrap(), (e.clone(), None));

    s.delete_history(std::slice::from_ref(&e.id)).unwrap();
    assert!(!s.update_history(&mut e, true).unwrap());
    assert!(texts(&s).is_empty(), "deleted while Retry ran");
}

#[test]
fn recordings_without_an_entry_are_found() {
    let (d, s) = store();
    let folder = d.path().join("audio");
    std::fs::create_dir(&folder).unwrap();
    let file = |name: &str, days: u32| {
        let f = std::fs::File::create(folder.join(name)).unwrap();
        f.set_modified(std::time::SystemTime::now() - DAY * days).unwrap();
        folder.join(name)
    };
    let (named, new, old) = (file("named.wav", 20), file("new.wav", 1), file("old.wav", 20));
    file("notes.txt", 20);
    // The same file under another spelling of the folder.
    s.put_history(&mut heard("x"), Some(&d.path().join("./audio/named.wav"))).unwrap();
    let find = |age| {
        let mut all = s.unnamed_audio(&folder, age).unwrap();
        all.sort();
        all
    };
    assert_eq!(find(Duration::ZERO), [new, old.clone()]);
    assert_eq!(find(AUDIO_AGE), [old]);
    assert!(named.exists());
    assert!(s.unnamed_audio(&d.path().join("missing"), Duration::ZERO).unwrap().is_empty());
}

#[test]
fn a_damaged_file_is_kept_aside_and_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uttered.db");
    std::fs::write(&path, b"this is not a database, not even close to one").unwrap();
    let (s, opened) = Store::open(&path).unwrap();
    let Opened::Damaged(kept) = opened else { panic!("not noticed") };
    assert!(std::fs::read(kept).unwrap().starts_with(b"this is not"));
    s.put_history(&mut heard("works"), None).unwrap();
}

#[test]
fn a_file_with_a_broken_page_is_noticed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uttered.db");
    {
        let (s, _) = Store::open(&path).unwrap();
        for i in 0..400 {
            s.put_history(&mut heard(&format!("Entry number {i} with some more words")), None).unwrap();
        }
        s.db.lock().execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
    }
    let mut bytes = std::fs::read(&path).unwrap();
    let n = bytes.len();
    bytes[4096 * 3..n / 2].fill(0xAB);
    std::fs::write(&path, bytes).unwrap();
    assert!(matches!(Store::open(&path).unwrap().1, Opened::Damaged(_)));
}

/// The names in a folder, without the ones SQLite needs while it runs.
fn names(dir: &Path) -> Vec<String> {
    let mut all: Vec<String> =
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    all.retain(|n| n != "uttered.db-wal" && n != "uttered.db-shm");
    all.sort();
    all
}

/// A good database with one entry in it, closed again.
fn with_one_entry(path: &Path) {
    let (s, _) = Store::open(path).unwrap();
    s.put_history(&mut heard("keep me"), None).unwrap();
}

fn texts(s: &Store) -> Vec<String> {
    s.list_history("", None, 50).unwrap().entries.into_iter().map(|e| e.text).collect()
}

/// A scanner, a permission or a full disk stops SQLite in the same place.
#[test]
fn a_blocked_file_is_never_taken_for_a_damaged_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uttered.db");
    with_one_entry(&path);
    let in_the_way = dir.path().join("uttered.db-wal");
    std::fs::create_dir(&in_the_way).unwrap();
    let before = std::fs::read(&path).unwrap();

    assert_eq!(Store::open(&path).err().map(|e| e.code).as_deref(), Some("storage"));
    assert_eq!(names(dir.path()), ["uttered.db"], "nothing was set aside");
    assert_eq!(std::fs::read(&path).unwrap(), before);

    std::fs::remove_dir(&in_the_way).unwrap();
    let (s, opened) = Store::open(&path).unwrap();
    assert_eq!((opened, texts(&s)), (Opened::Fine, vec!["keep me".to_string()]));
}

#[test]
fn only_damage_counts_as_damage() {
    let failure = |code: i32| rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None);
    use rusqlite::ffi::*;
    for code in [SQLITE_CORRUPT, SQLITE_CORRUPT_INDEX, SQLITE_NOTADB] {
        assert!(is_damage(&failure(code)), "{code}");
    }
    for code in [
        SQLITE_FULL, SQLITE_IOERR, SQLITE_IOERR_SHMOPEN, SQLITE_IOERR_WRITE, SQLITE_CANTOPEN, SQLITE_PERM, SQLITE_READONLY,
        SQLITE_AUTH, SQLITE_BUSY, SQLITE_LOCKED, SQLITE_NOMEM, SQLITE_PROTOCOL, SQLITE_ERROR,
    ] {
        assert!(!is_damage(&failure(code)), "{code}");
    }
    assert!(!is_damage(&rusqlite::Error::QueryReturnedNoRows));
    // The check itself reports pages that it could not read as if they were bad.
    assert!(is_damage(&check_failed("Tree 3 page 7: btreeInitPage() returns error code 11")));
    assert!(is_damage(&check_failed("Tree 3 page 7: unable to get the page. error code=11")));
    assert!(!is_damage(&check_failed("Tree 3 page 7: unable to get the page. error code=266")));
    assert!(!is_damage(&check_failed("Tree 3 page 7: unable to get the page. error code=10")));
}

#[test]
fn if_no_new_file_can_be_made_the_old_one_goes_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uttered.db");
    std::fs::write(&path, b"damaged").unwrap();
    std::fs::write(dir.path().join("uttered.db-wal"), b"its log").unwrap();
    let full = Store::start_again(&path, |p| {
        assert!(!p.exists() && !dir.path().join("uttered.db-wal").exists(), "both were moved");
        std::fs::write(p, b"half a file").unwrap();
        std::fs::write(dir.path().join("uttered.db-wal"), b"new").unwrap();
        Err(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL), None))
    });
    assert_eq!(full.err().map(|e| e.code).as_deref(), Some("storage"));
    assert_eq!(names(dir.path()), ["uttered.db"]);
    assert_eq!(std::fs::read(&path).unwrap(), b"damaged");
    assert_eq!(std::fs::read(dir.path().join("uttered.db-wal")).unwrap(), b"its log");
}

/// What earlier builds left behind after a start on a full disk.
#[test]
fn a_good_file_that_was_set_aside_by_mistake_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uttered.db");
    let aside = |n: &str| dir.path().join(n);
    {
        let (s, _) = Store::open(&path).unwrap();
        s.put_history(&mut heard("in the file"), None).unwrap();
        s.db.lock().execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
        s.put_history(&mut heard("only in the log"), None).unwrap();
        // As after a crash: the log has not been written back.
        std::fs::copy(&path, aside("uttered.db.damaged-1000")).unwrap();
        std::fs::copy(aside("uttered.db-wal"), aside("uttered.db-wal.damaged-1003")).unwrap();
    }
    for tail in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(aside(&format!("uttered.db{tail}")));
    }
    // The disk was still full at the next two starts.
    std::fs::write(aside("uttered.db.damaged-2000"), b"").unwrap();
    std::fs::write(&path, b"").unwrap();

    let (s, opened) = Store::open(&path).unwrap();
    assert_eq!(opened, Opened::Fine);
    assert_eq!(texts(&s), ["only in the log", "in the file"]);
    assert!(!aside("uttered.db.damaged-1000").exists());
}

#[test]
fn a_file_in_use_is_not_replaced_by_an_older_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uttered.db");
    with_one_entry(&path);
    std::fs::copy(&path, dir.path().join("uttered.db.damaged-1000")).unwrap();
    let (s, _) = Store::open(&path).unwrap();
    s.put_history(&mut heard("newer"), None).unwrap();
    drop(s);
    let (s, _) = Store::open(&path).unwrap();
    assert_eq!(texts(&s), ["newer", "keep me"]);
    assert!(dir.path().join("uttered.db.damaged-1000").exists());
}

#[test]
fn an_empty_database_from_an_older_version_moves_forward() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uttered.db");
    drop(Connection::open(&path).unwrap());
    let (s, o) = Store::open(&path).unwrap();
    assert_eq!(o, Opened::Fine);
    let v: i64 = s.db.lock().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(v as usize, MIGRATIONS.len());
}

#[test]
fn stats_count_days_and_streaks() {
    let (_d, s) = store();
    assert_eq!(s.stats().unwrap().day_streak, 0);
    s.add_to_stats(300, 120_000).unwrap();
    s.add_to_stats(100, 60_000).unwrap();
    s.db.lock()
        .execute_batch(
            "INSERT INTO daily VALUES (date('now','localtime','-1 day'),50,1000),
             (date('now','localtime','-2 day'),50,1000),(date('now','localtime','-4 day'),50,1000)",
        )
        .unwrap();
    let st = s.stats().unwrap();
    assert_eq!((st.words_today, st.total_words, st.day_streak), (400, 550, 3));
    assert_eq!(st.per_day.len(), 84);
    assert_eq!(st.per_day.last().unwrap().words, 400);
    assert_eq!(st.average_wpm, 180);
    // Nothing said today yet: the streak is not broken before the day is over.
    s.db.lock().execute("DELETE FROM daily WHERE day=date('now','localtime')", []).unwrap();
    assert_eq!(s.stats().unwrap().day_streak, 2);
}

#[test]
fn dictionary_refuses_nonsense_and_duplicates() {
    let (_d, s) = store();
    s.save_dictionary(DictionaryEntry { sounds_like: vec!["a mended".into(), " A  mended ".into()], ..word("Amended") }).unwrap();
    assert_eq!(s.dictionary().unwrap()[0].sounds_like, ["a mended"]);
    for bad in ["", "  ", "?!", &"x".repeat(61)] {
        assert_eq!(s.save_dictionary(word(bad)).unwrap_err().code, "invalid", "{bad:?}");
    }
    assert_eq!(s.save_dictionary(word("amended")).unwrap_err().code, "duplicate");
    let mut e = s.dictionary().unwrap().remove(0);
    e.starred = true;
    assert!(s.save_dictionary(e).unwrap()[0].starred);
}

#[test]
fn import_reads_lists_and_csv() {
    let (_d, s) = store();
    let r = s.import_words("\u{feff}Uttered\n\nkuber netes,Kubernetes\n\"kube, netes\",Kubernetes\nUTTERED\n???\n  \nZoë\r\n").unwrap();
    assert_eq!((r.added, r.skipped), (4, 2));
    let k = s.dictionary().unwrap().into_iter().find(|e| e.word == "Kubernetes").unwrap();
    assert_eq!(k.sounds_like, ["kuber netes", "kube, netes"]);
}

#[test]
fn snippets_and_notes() {
    let (_d, s) = store();
    let snip = |t: &str, e: &str| Snippet { id: "".into(), trigger: t.into(), expansion: e.into(), created_at: 0 };
    s.save_snippet(snip("my address", "1 Road\r\nTown")).unwrap();
    assert_eq!(s.snippets().unwrap()[0].expansion, "1 Road\nTown");
    assert_eq!(s.save_snippet(snip("My Address", "x")).unwrap_err().code, "duplicate");
    assert!(s.save_snippet(snip("x", &"a".repeat(4_001))).is_err());
    let n = s.save_note(Note { id: "".into(), title: "a".into(), body: "b".into(), updated_at: 0, pinned: false }).unwrap().remove(0);
    let pinned = s.save_note(Note { pinned: true, ..n.clone() }).unwrap().remove(0);
    assert_eq!(pinned.updated_at, n.updated_at, "pinning is not an edit");
    assert!(s.delete_note(&n.id).unwrap().is_empty());
}

#[test]
fn ten_thousand_entries_open_fast() {
    let (_d, s) = store();
    s.db.lock().execute_batch("BEGIN").unwrap();
    for i in 0..10_000 {
        let mut e = heard("The quick brown fox jumps over the lazy dog again and again");
        e.created_at = 1_700_000_000_000 + i * 60_000;
        s.put_history(&mut e, None).unwrap();
    }
    s.db.lock().execute_batch("COMMIT").unwrap();
    let t = std::time::Instant::now();
    s.list_history("", None, 50).unwrap();
    s.list_history("nothing matches this", None, 50).unwrap();
    assert!(t.elapsed().as_millis() < 500, "{:?}", t.elapsed());
}
