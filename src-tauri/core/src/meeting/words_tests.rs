use super::*;
use uttered_engine::ErrorKind;

fn piece(from_ms: u64, to_ms: u64) -> Piece {
    serde_json::from_value(serde_json::json!({
        "from_ms": from_ms, "to_ms": to_ms, "spans": [], "speech_seconds": 1.0, "cut": [null, null],
    }))
    .unwrap()
}

fn words() -> Words {
    Words::new()
}

fn nothing_open() -> HashMap<String, u64> {
    HashMap::new()
}

fn open(note: &str, until: u64) -> HashMap<String, u64> {
    HashMap::from([(note.to_string(), until)])
}

/// The next task. It has to be there already: waiting for one that never comes
/// would hold up all tests instead of failing one.
fn now(w: &Words, open: &HashMap<String, u64>) -> Task {
    {
        let i = w.inner.lock();
        let some = i.quit || i.jobs.iter().any(|j| j.can_go_on(open)) || (i.jobs.is_empty() && !i.rests);
        assert!(some, "there is nothing to do");
    }
    w.next(open)
}

fn next(w: &Words, open: &HashMap<String, u64>) -> String {
    match now(w, open) {
        Task::Piece(t) => format!("{} {:?} {}", t.note, t.side, t.piece.from_ms),
        Task::Cut { note, .. } => format!("cut {note}"),
        Task::Judge { note } => format!("judge {note}"),
        Task::Complete { note, .. } => format!("complete {note}"),
        Task::Failed { note, .. } => format!("failed {note}"),
        Task::Rest => "rest".into(),
        Task::Quit => "quit".into(),
    }
}

fn take(w: &Words) -> PieceTask {
    match now(w, &nothing_open()) {
        Task::Piece(t) => t,
        other => panic!("{other:?}"),
    }
}

fn lost() -> EngineError {
    EngineError::new(ErrorKind::ModelFailed, "x")
}

#[test]
fn the_oldest_piece_goes_first_and_the_running_meeting_before_an_earlier_one() {
    let w = words();
    w.resume("old", Path::new("/o"), None);
    assert_eq!(next(&w, &nothing_open()), "cut old");
    w.planned("old", 0, Ok(vec![(Track::You, piece(0, 5)), (Track::You, piece(9, 12)), (Track::Them, piece(3, 6))]));
    w.begin("new", Path::new("/n"));
    w.push("new", Track::You, piece(700, 900));
    w.push("new", Track::Them, piece(100, 200));
    let mut got = vec![];
    for _ in 0..5 {
        let t = take(&w);
        got.push(format!("{} {:?} {}", t.note, t.side, t.piece.from_ms));
        w.done(&t);
    }
    assert_eq!(got, ["new Them 100", "new You 700", "old You 0", "old Them 3", "old You 9"]);
    assert_eq!(next(&w, &nothing_open()), "complete old");
    assert_eq!(w.progress("old"), Some(1.0));
    assert_eq!(w.progress("new"), None, "it is still being recorded");
    w.forget("old");
    w.finish("new", Ended::Stopped, false);
    assert_eq!(next(&w, &nothing_open()), "complete new");
    w.forget("new");
    assert_eq!(next(&w, &nothing_open()), "rest");
    w.quit();
    assert_eq!(next(&w, &nothing_open()), "quit");
}

/// N18: an echo can only be told when the other side is known.
#[test]
fn you_is_judged_when_them_is_far_enough() {
    let w = words();
    w.begin("m", Path::new("/m"));
    w.settled("m", [9_000, 2_000]);
    assert_eq!(w.them_until("m"), 2_000);
    w.push("m", Track::Them, piece(1_500, 1_900));
    assert_eq!(w.them_until("m"), 1_500, "what waits is not known");
    let t = take(&w);
    assert_eq!(w.them_until("m"), 1_500, "nor what is being recognised");
    w.done(&t);
    assert_eq!(w.them_until("m"), 2_000);
    assert_eq!(next(&w, &open("m", 2_000)), "judge m");
    w.push("m", Track::You, piece(3_000, 4_000));
    assert_eq!(next(&w, &open("m", 2_001)), "m You 3000");
    w.done(&PieceTask { note: "m".into(), folder: "/m".into(), side: Track::You, piece: piece(3_000, 4_000), epoch: 0, live: true });
    w.finish("m", Ended::Stopped, false);
    assert_eq!(next(&w, &open("m", 1 << 40)), "judge m", "after the end everything is known, and it comes before the last word");
}

#[test]
#[should_panic(expected = "there is nothing to do")]
fn a_test_that_waits_for_nothing_fails() {
    let w = words();
    w.begin("m", Path::new("/m"));
    take(&w);
}

#[test]
fn a_deletion_voids_what_began_before_it() {
    let w = words();
    w.begin("m", Path::new("/m"));
    for (from, to) in [(0, 900), (1_000, 1_900), (2_000, 2_900), (3_000, 3_900)] {
        w.push("m", Track::You, piece(from, to));
    }
    w.done(&take(&w));
    let t = take(&w);
    w.while_deleting("m", || Ok((Some((1_500, u64::MAX)), ()))).unwrap();
    assert!(!w.is_current(&t), "its words may be from after that moment");
    w.again(&t);
    let t = take(&w);
    assert_eq!(t.piece.from_ms, 1_000, "its beginning is still wanted");
    assert!(w.is_current(&t));
    w.done(&t);
    assert_eq!(w.oldest("m"), None, "the later ones are gone");

    // One line alone changes nothing for the others, nor does a failed deletion.
    w.push("m", Track::You, piece(5_000, 6_000));
    let t = take(&w);
    w.while_deleting("m", || Ok((None, ()))).unwrap();
    let _ = w.while_deleting("m", || Err::<(Option<(u64, u64)>, ()), _>(AppError::new("x", "")));
    assert!(w.is_current(&t));
    w.forget("m");
    assert!(!w.is_current(&t), "nothing is saved for a meeting that is gone");
}

/// The recording goes on while something is deleted from it, and deleting
/// waits for the sound that is still on its way to the disk.
#[test]
fn what_is_said_after_a_deletion_stays() {
    let w = words();
    w.begin("m", Path::new("/m"));
    w.push("m", Track::You, piece(2_000, 4_000));
    w.while_deleting("m", || {
        w.push("m", Track::You, piece(6_000, 8_500));
        w.push("m", Track::Them, piece(9_000, 9_500));
        Ok((Some((1_000, 7_000)), ()))
    })
    .unwrap();
    // Look first: taking a piece that is not there would wait for ever.
    let left: Vec<u64> = w.inner.lock().job("m").unwrap().waiting.iter().map(|(_, p)| p.from_ms).collect();
    assert_eq!(left, [6_000, 9_000], "the sound before 7000 is silent, so nothing of it comes back");
}

#[test]
fn pieces_cut_from_a_file_that_was_shortened_meanwhile_are_cut_again() {
    let w = words();
    w.resume("m", Path::new("/m"), None);
    let Task::Cut { epoch, .. } = now(&w, &nothing_open()) else { panic!() };
    w.while_deleting("m", || Ok((Some((1, u64::MAX)), ()))).unwrap();
    w.planned("m", epoch, Ok(vec![(Track::You, piece(5, 9))]));
    let Task::Cut { epoch, .. } = now(&w, &nothing_open()) else { panic!("the old pieces were used") };
    w.planned("m", epoch, Ok(vec![]));
    assert_eq!(next(&w, &nothing_open()), "complete m");
}

/// A model that fails costs the live words and nothing else.
#[test]
fn what_broke_during_the_recording_is_tried_again_from_the_files() {
    let w = words();
    w.begin("m", Path::new("/m"));
    w.push("m", Track::You, piece(0, 9));
    w.done(&take(&w));
    w.push("m", Track::You, piece(10, 19));
    take(&w);
    w.broken("m", true, lost());
    w.push("m", Track::You, piece(20, 29));
    w.finish("m", Ended::Stopped, false);
    assert_eq!(next(&w, &nothing_open()), "cut m");
    w.planned("m", 1, Err(lost()));
    assert_eq!(next(&w, &nothing_open()), "failed m");
}

/// Stop may come while a piece is still being tried, and then it is the same.
#[test]
fn what_breaks_only_after_stop_is_tried_again_too() {
    let w = words();
    w.begin("m", Path::new("/m"));
    w.push("m", Track::You, piece(0, 9));
    let t = take(&w);
    w.finish("m", Ended::Stopped, false);
    w.broken("m", t.live, lost());
    assert_eq!(next(&w, &nothing_open()), "cut m");
}

#[test]
fn files_that_were_cut_off_are_read_again() {
    let w = words();
    w.begin("m", Path::new("/m"));
    w.push("m", Track::You, piece(0, 9));
    w.finish("m", Ended::Asleep, true);
    assert_eq!(next(&w, &nothing_open()), "cut m");
}

/// N15.
#[test]
fn no_piece_begins_while_a_dictation_is_busy() {
    let w = Arc::new(words());
    let waits = |w: &Arc<Words>| {
        let w = w.clone();
        let began = Instant::now();
        std::thread::spawn(move || {
            w.wait_for_dictation();
            began.elapsed()
        })
    };
    assert!(waits(&w).join().unwrap() < Duration::from_millis(50));
    w.dictation(true);
    let t = waits(&w);
    std::thread::sleep(Duration::from_millis(300));
    assert!(!t.is_finished());
    w.dictation(false);
    assert!(t.join().unwrap() >= Duration::from_millis(300));
    // Not for ever, whatever the dictation does.
    w.busy.store(1, SeqCst);
    let late = Words { origin: Instant::now().checked_sub(Duration::from_millis(HOLD + 1)).unwrap(), ..words() };
    late.busy.store(1, SeqCst);
    late.wait_for_dictation();
}
