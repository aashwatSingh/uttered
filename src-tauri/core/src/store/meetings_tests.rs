use super::super::{Opened, FIRST};
use super::*;
use std::path::Path;

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let (s, _) = Store::open(&dir.path().join("uttered.db")).unwrap();
    (dir, s)
}

fn line(side: LineSide, start_ms: i64, text: &str) -> NewLine {
    NewLine { side, start_ms, end_ms: start_ms + 900, text: text.into(), echo: Echo::No }
}

fn you(at: i64, text: &str) -> NewLine {
    line(LineSide::You, at, text)
}

fn them(at: i64, text: &str) -> NewLine {
    line(LineSide::Them, at, text)
}

fn texts(s: &Store, id: &str) -> Vec<(i64, String)> {
    s.meeting_lines(id, 0).unwrap().into_iter().map(|l| (l.n, l.text)).collect()
}

fn summary(from: &[i64]) -> Written {
    let item = |n: i64| WrittenItem { text: format!("from {n}"), from: vec![n], ..Default::default() };
    Written { summary: vec!["They met.".into()], decisions: from.iter().map(|n| item(*n)).collect(), ..Default::default() }
}

/// A file as version 0.1.4 leaves it behind.
fn old_file(path: &Path) {
    let db = Connection::open(path).unwrap();
    db.pragma_update(None, "journal_mode", "wal").unwrap();
    db.execute_batch(FIRST).unwrap();
    db.pragma_update(None, "user_version", 1).unwrap();
    db.execute("INSERT INTO notes VALUES ('n1','Old','Kept',5,1)", []).unwrap();
}

/// What version 0.1.4 does with the file, word for word from its store.rs.
fn as_version_0_1_4(path: &Path) {
    let db = Connection::open(path).unwrap();
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    // Its only migration is the first, so it changes nothing here.
    assert!(version >= 1);
    db.prepare("SELECT id FROM history LIMIT 1").unwrap().exists([]).unwrap();
    db.execute("INSERT INTO notes VALUES (?1,?2,?3,?4,?5)", params!["n2", "From the old one", "", 6, false]).unwrap();
    let mut all = db.prepare("SELECT * FROM notes ORDER BY pinned DESC, updated_at DESC").unwrap();
    let titles: Vec<String> = all.query_map([], |r| r.get(1)).unwrap().map(Result::unwrap).collect();
    assert_eq!(titles.len(), 3, "{titles:?}");
}

#[test]
fn a_file_from_0_1_4_is_brought_up_and_0_1_4_can_still_use_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uttered.db");
    old_file(&path);
    let (s, opened) = Store::open(&path).unwrap();
    assert_eq!(opened, Opened::Fine);
    assert_eq!(s.notes().unwrap()[0].body, "Kept");
    let id = s.create_meeting(None, 0).unwrap();
    s.add_meeting_lines(&id, &[you(0, "Hello.")], None).unwrap();
    drop(s);

    as_version_0_1_4(&path);
    // It deletes a note of ours without knowing about meetings.
    Connection::open(&path).unwrap().execute("DELETE FROM notes WHERE id=?1", [&id]).unwrap();

    let (s, opened) = Store::open(&path).unwrap();
    assert_eq!(opened, Opened::Fine);
    assert_eq!(s.notes().unwrap().len(), 2);
    assert!(s.meeting(&id).unwrap().is_none() && s.meeting_lines(&id, 0).unwrap().is_empty());
}

#[test]
fn a_meeting_makes_its_own_note_or_joins_one() {
    let (_d, s) = store();
    let id = s.create_meeting(None, 1_798_000_000_000).unwrap();
    let note = s.notes().unwrap().remove(0);
    assert_eq!(note.id, id);
    let words: Vec<&str> = note.title.split(' ').collect();
    assert_eq!((words[0], words[2], words[3]), ("Meeting", "Dec", "2026,"), "{}", note.title);
    assert!(words[4].len() == 5 && words[4].contains(':'), "{}", note.title);

    let mine = s.save_note(Note { id: "".into(), title: "Plan".into(), body: "mine".into(), updated_at: 0, pinned: false }).unwrap();
    let mine = mine.iter().find(|n| n.title == "Plan").unwrap().id.clone();
    assert_eq!(s.create_meeting(Some(&mine), 5).unwrap(), mine);
    assert_eq!(s.create_meeting(Some(&mine), 6).unwrap_err().code, "invalid", "one meeting for each note");
    assert_eq!(s.create_meeting(Some("gone"), 6).unwrap_err().code, "notFound");
    assert_eq!(s.meetings().unwrap().len(), 2);
    let m = s.meeting(&mine).unwrap().unwrap();
    assert_eq!((m.started_at, m.status, m.audio, m.ended), (5, MeetingStatus::Recording, true, None));
}

#[test]
fn a_meeting_round_trips() {
    let (_d, s) = store();
    let id = s.create_meeting(None, 1).unwrap();
    let change = |m: &mut Stored| {
        m.duration_ms = 60_000;
        m.status = MeetingStatus::Failed;
        m.error = Some("Why".into());
        m.audio = false;
        m.written = Some(summary(&[3]));
        m.written_by = Some("writer".into());
        m.edited = true;
        m.done_you = 7;
        m.ended = Some(Ended::CallOver);
        m.speakers = true;
        m.missing = vec![Missing { side: Side::Them, from_ms: 1, to_ms: 2, unwritten: false }];
    };
    let now = s.change_meeting(&id, change).unwrap().unwrap();
    assert_eq!(s.meeting(&id).unwrap().unwrap(), now);
    let mut want = now.clone();
    change(&mut want);
    assert_eq!(now, want);
    assert_eq!(s.change_meeting("gone", change).unwrap(), None);
}

#[test]
fn lines_are_numbered_once_and_each_side_has_its_place() {
    let (_d, s) = store();
    let id = s.create_meeting(None, 1).unwrap();
    assert_eq!(s.add_meeting_lines(&id, &[you(0, "a"), you(900, "b")], Some((Side::You, 2_000))).unwrap(), Some(0));
    assert_eq!(s.add_meeting_lines(&id, &[them(100, "c")], Some((Side::Them, 1_500))).unwrap(), Some(2));
    let m = s.meeting(&id).unwrap().unwrap();
    assert_eq!((m.done(Side::You), m.done(Side::Them)), (2_000, 1_500));
    s.add_meeting_lines(&id, &[], Some((Side::You, 1_000))).unwrap();
    assert_eq!(s.meeting(&id).unwrap().unwrap().done_you, 2_000, "it never goes back");

    s.delete_meeting_lines(&id, 3, Some(3)).unwrap();
    assert_eq!(s.add_meeting_lines(&id, &[them(5_000, "d")], None).unwrap(), Some(3), "3 is used up");
    assert_eq!(texts(&s, &id), [(1, "a".into()), (2, "b".into()), (4, "d".into())]);
    assert_eq!(s.meeting_lines(&id, 2).unwrap().len(), 1);
    assert_eq!(s.add_meeting_lines("gone", &[you(0, "x")], None).unwrap(), None);
}

/// If the lines and the place in the recording were not saved as one, a crash
/// between them would lose words or write them twice.
#[test]
fn lines_and_the_place_are_saved_together_or_not_at_all() {
    let (_d, s) = store();
    let id = s.create_meeting(None, 1).unwrap();
    s.db.lock()
        .execute_batch("CREATE TRIGGER no BEFORE UPDATE OF done_you ON meetings BEGIN SELECT raise(ABORT,'full'); END")
        .unwrap();
    assert!(s.add_meeting_lines(&id, &[you(0, "a")], Some((Side::You, 2_000))).is_err());
    assert!(texts(&s, &id).is_empty());
    s.db.lock().execute_batch("DROP TRIGGER no").unwrap();
    assert_eq!(s.add_meeting_lines(&id, &[you(0, "a")], Some((Side::You, 2_000))).unwrap(), Some(0));
}

#[test]
fn an_echo_counts_only_once_it_is_proven() {
    let (_d, s) = store();
    let id = s.create_meeting(None, 1).unwrap();
    let open = |at, text| NewLine { echo: Echo::Open, ..you(at, text) };
    s.add_meeting_lines(&id, &[open(0, "a"), you(5, "b"), open(9, "c"), open(12, "d")], None).unwrap();
    let echoes = || s.meeting_lines(&id, 0).unwrap().iter().map(|l| (l.n, l.echo)).collect::<Vec<_>>();
    s.judge_lines(&id, &[(1, true), (3, false)]).unwrap();
    assert_eq!(echoes(), [(1, false), (2, false), (3, false), (4, false)]);
    s.change_meeting(&id, |m| m.speakers = true).unwrap();
    assert_eq!(echoes(), [(1, true), (2, false), (3, false)], "4 waits for them");
    // Nobody is going to compare it in a meeting that failed, and it was said.
    s.change_meeting(&id, |m| m.status = MeetingStatus::Failed).unwrap();
    assert_eq!(echoes(), [(1, true), (2, false), (3, false), (4, false)]);
    s.judge_the_rest(&id).unwrap();
    assert_eq!(echoes(), [(1, true), (2, false), (3, false), (4, false)]);
}

/// A line that is held back was said all the same.
#[test]
fn deleting_from_here_takes_lines_that_nobody_can_see_yet() {
    let (_d, s) = store();
    let id = s.create_meeting(None, 1).unwrap();
    s.add_meeting_lines(&id, &[them(0, "a"), them(1_000, "b"), NewLine { echo: Echo::Open, ..you(1_500, "c") }], None).unwrap();
    s.change_meeting(&id, |m| m.speakers = true).unwrap();
    assert_eq!(texts(&s, &id).len(), 2);
    s.delete_meeting_lines(&id, 2, None).unwrap();
    s.judge_the_rest(&id).unwrap();
    assert_eq!(texts(&s, &id), [(1, "a".into())]);
}

#[test]
fn deleting_the_note_deletes_the_meeting_and_its_words() {
    let (d, s) = store();
    let id = s.create_meeting(None, 1).unwrap();
    let other = s.create_meeting(None, 2).unwrap();
    for id in [&id, &other] {
        s.add_meeting_lines(id, &[you(0, "zanzibar")], None).unwrap();
    }
    s.delete_note(&id).unwrap();
    assert!(s.meeting(&id).unwrap().is_none() && texts(&s, &id).is_empty());
    assert_eq!(texts(&s, &other).len(), 1);
    s.delete_note(&other).unwrap();
    let rows: i64 = s.db.lock().query_row("SELECT count(*) FROM meeting_lines", [], |r| r.get(0)).unwrap();
    assert_eq!(rows, 0);
    drop(s);
    for file in ["uttered.db", "uttered.db-wal"] {
        let bytes = std::fs::read(d.path().join(file)).unwrap_or_default();
        assert!(!bytes.windows(8).any(|w| w == b"zanzibar"), "still in {file}");
    }
}

#[test]
fn clearing_history_leaves_meetings_alone() {
    let (_d, s) = store();
    let id = s.create_meeting(None, 1).unwrap();
    s.add_meeting_lines(&id, &[you(0, "a")], None).unwrap();
    s.clear_history().unwrap();
    s.tidy(Keep::Never, false).unwrap();
    assert_eq!(texts(&s, &id).len(), 1);
}

#[test]
fn deleting_from_here_goes_by_time_and_takes_the_summary() {
    let (_d, s) = store();
    let id = s.create_meeting(None, 1).unwrap();
    // "them" was recognised late, so numbers and times do not run together.
    let all = [you(1_000, "a"), you(8_000, "b"), them(2_000, "c"), them(7_999, "d"), line(LineSide::Mark, 8_500, "dictated")];
    s.add_meeting_lines(&id, &all, None).unwrap();
    s.change_meeting(&id, |m| (m.written, m.edited) = (Some(summary(&[1])), true)).unwrap();
    let r = s.delete_meeting_lines(&id, 2, None).unwrap();
    assert_eq!((r.after, r.from_ms, r.stretches), (1, Some(8_000), vec![(Side::You, 8_000, 8_900)]));
    assert_eq!(texts(&s, &id).iter().map(|t| t.1.as_str()).collect::<Vec<_>>(), ["a", "c", "d"]);
    let m = s.meeting(&id).unwrap().unwrap();
    assert!(m.written.is_none() && !m.edited, "nobody can say what a summary was made from");
    assert_eq!(s.delete_meeting_lines(&id, 2, None).unwrap_err().code, "notFound");
}

/// What the other side said is in its echo as well.
#[test]
fn an_echo_goes_with_the_line_it_repeats() {
    let (_d, s) = store();
    let echo = |at, text| NewLine { echo: Echo::Yes, ..you(at, text) };
    let all = [them(1_000, "a"), echo(800, "A"), you(1_200, "mine"), them(5_000, "b"), echo(5_300, "B"), them(9_000, "c"), echo(8_750, "C")];
    let fill = |speakers: bool| {
        let id = s.create_meeting(None, 1).unwrap();
        s.add_meeting_lines(&id, &all, None).unwrap();
        s.change_meeting(&id, |m| m.speakers = speakers).unwrap();
        id
    };
    let left = |id: &str| texts(&s, id).into_iter().map(|t| t.1).collect::<String>();
    let id = fill(true);
    let r = s.delete_meeting_lines(&id, 1, Some(1)).unwrap();
    assert_eq!((left(&id).as_str(), r.after), ("minebBcC", 0));
    assert!(r.stretches.contains(&(Side::You, 700, 2_400)), "its sound too, also where nobody made a line of it: {:?}", r.stretches);
    // The echo of the first deleted line may begin before that line.
    let r = s.delete_meeting_lines(&id, 6, None).unwrap();
    assert_eq!((left(&id).as_str(), r.from_ms), ("minebB", Some(9_000)));
    assert!(r.stretches.contains(&(Side::You, 8_750, 9_650)));
    // With headphones these are the person's own words.
    let id = fill(false);
    let r = s.delete_meeting_lines(&id, 1, Some(1)).unwrap();
    assert_eq!((left(&id).as_str(), r.stretches.len()), ("AminebBcC", 1));
    // And if it turns out later that they are not, they go.
    assert_eq!(s.delete_echoes(&id, &r.echoes).unwrap(), None);
    s.change_meeting(&id, |m| m.speakers = true).unwrap();
    assert_eq!(s.delete_echoes(&id, &r.echoes).unwrap(), Some(1));
    assert_eq!(left(&id), "minebBcC");
}

#[test]
fn deleting_one_line_takes_what_came_only_from_it() {
    let (_d, s) = store();
    let id = s.create_meeting(None, 1).unwrap();
    s.add_meeting_lines(&id, &[you(0, "a"), them(0, "b"), you(10, "c")], None).unwrap();
    let mut w = summary(&[1, 2]);
    w.actions = vec![WrittenItem { text: "both".into(), from: vec![2, 3], ..Default::default() }];
    s.change_meeting(&id, |m| (m.written, m.edited) = (Some(w), true)).unwrap();
    let r = s.delete_meeting_lines(&id, 2, Some(2)).unwrap();
    assert_eq!((r.after, r.from_ms, r.stretches), (1, None, vec![(Side::Them, 0, 900)]));
    let w = s.meeting(&id).unwrap().unwrap().written.unwrap();
    assert_eq!((w.decisions.len(), w.actions[0].from.as_slice(), w.summary.len()), (1, &[3][..], 1));
    // One that nobody has changed is simply written again.
    s.change_meeting(&id, |m| m.edited = false).unwrap();
    s.delete_meeting_lines(&id, 1, Some(1)).unwrap();
    assert!(s.meeting(&id).unwrap().unwrap().written.is_none());
}

#[test]
fn discarding_keeps_what_the_person_wrote() {
    let (_d, s) = store();
    let edit = |id: &str, title: Option<&str>, body: &str, pinned| {
        let mut n = s.notes().unwrap().into_iter().find(|n| n.id == id).unwrap();
        n.title = title.map_or(n.title, Into::into);
        (n.body, n.pinned) = (body.into(), pinned);
        s.save_note(n).unwrap();
    };
    for (title, body, pinned, stays) in [
        (None, " \n", false, false),
        (None, "Ask for the price", false, true),
        (Some("Budget"), "", false, true),
        (None, "", true, true),
    ] {
        let id = s.create_meeting(None, 1).unwrap();
        edit(&id, title, body, pinned);
        assert_eq!(s.discard_meeting(&id, false).unwrap(), stays, "{title:?} {body:?} {pinned}");
        assert_eq!(s.notes().unwrap().iter().any(|n| n.id == id), stays);
        assert!(s.meeting(&id).unwrap().is_none());
        assert_eq!(s.discard_meeting(&id, false).unwrap(), stays, "a second time changes nothing");
    }
    // One that was there before stays, even if it is empty.
    let id = s.create_meeting(None, 1).unwrap();
    assert!(s.discard_meeting(&id, true).unwrap() && s.meeting(&id).unwrap().is_none());
}

#[test]
fn the_export_has_meetings() {
    let (_d, s) = store();
    let id = s.create_meeting(None, 1).unwrap();
    s.add_meeting_lines(&id, &[you(0, "Hello."), them(5, "Hi.")], None).unwrap();
    let all = s.export(&Settings::default()).unwrap();
    let m = &all["meetings"][0];
    assert_eq!((m["noteId"].as_str(), m["status"].as_str()), (Some(id.as_str()), Some("recording")));
    assert_eq!((m["lines"][1]["text"].as_str(), m["lines"][1]["side"].as_str()), (Some("Hi."), Some("them")));
}
