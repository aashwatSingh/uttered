use super::*;
use crate::model::Missing;

fn meeting() -> Stored {
    Stored {
        note_id: "n".into(), started_at: 0, duration_ms: 1, status: MeetingStatus::Writing, error: None, audio: false,
        written: None, written_by: None, edited: false, done_you: 1, done_them: 1, ended: None, speakers: false,
        missing: Vec::<Missing>::new(),
    }
}

fn notes(text: &str) -> writing::Written {
    writing::Written { summary: vec![text.into()], ..Default::default() }
}

fn error(cancelled: bool) -> WriteError {
    WriteError { cancelled, message: "Why.".into() }
}

fn summary(m: &Stored) -> Option<&str> {
    m.written.as_ref().map(|w| w.summary[0].as_str())
}

/// N23 and N26a, every way it can end.
#[test]
fn only_a_good_result_replaces_what_was_there() {
    let old = Stored { written: Some(converted(notes("old"))), ..meeting() };
    let end = |result, same, stopped| {
        let mut m = old.clone();
        settle(&mut m, &old, result, same, stopped, "W");
        m
    };
    use MeetingStatus::*;
    let m = end(Ok(notes("new")), true, false);
    assert_eq!((m.status, summary(&m), m.written_by.as_deref(), m.edited), (Ready, Some("new"), Some("W"), false));
    for (result, same, stopped, status) in [
        (Ok(writing::Written::default()), true, false, Ready),
        (Ok(notes("new")), true, true, Ready),
        (Err(error(true)), true, true, Ready),
        (Err(error(true)), true, false, Waiting),
        (Err(error(false)), true, false, Failed),
        (Ok(notes("has what was deleted")), false, false, Waiting),
        (Err(error(false)), false, false, Waiting),
    ] {
        let m = end(result.clone(), same, stopped);
        assert_eq!((m.status, summary(&m)), (status, Some("old")), "{result:?} {same} {stopped}");
        assert_eq!(m.error.is_some(), status == Failed);
    }
}

#[test]
fn what_the_person_wrote_meanwhile_stays() {
    let before = meeting();
    let mut m = Stored { written: Some(converted(notes("mine"))), edited: true, ..meeting() };
    settle(&mut m, &before, Ok(notes("new")), true, false, "W");
    assert_eq!((m.status, summary(&m), m.edited), (MeetingStatus::Ready, Some("mine"), true));
    // Asked to write again over an edited one, which the page has asked about.
    let before = m.clone();
    m.status = MeetingStatus::Writing;
    settle(&mut m, &before, Ok(notes("new")), true, false, "W");
    assert_eq!((summary(&m), m.edited), (Some("new"), false));
}
