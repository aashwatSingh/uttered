use super::*;
use crate::model::MeetingWarning as W;

const UNIX: u64 = 1_800_000_000_000;

/// A recording with a clock that the test moves.
struct Room {
    m: Machine,
    now: Now,
    paused: bool,
    fx: Vec<Effect>,
    you: Ear,
    them: Ear,
}

/// Both sides have been heard, and somebody is speaking.
const SPEAKS: Ear = Ear { talking: true, last_speech: None, heard: true };
const QUIET: Ear = Ear { talking: false, last_speech: None, heard: true };
const DEAD: Ear = Ear { talking: false, last_speech: None, heard: false };

impl Room {
    fn new() -> Self {
        Self { m: Machine::default(), now: Now { ms: 1_000, unix: UNIX, at: 0 }, paused: false, fx: vec![], you: SPEAKS, them: QUIET }
    }

    fn recording(max_hours: u32) -> Self {
        let mut r = Self::new();
        r.send(Event::Start { note: "n".into(), max_hours });
        assert_eq!(r.m.visible(), MeetingState::Starting { note_id: "n".into() });
        r.send(Event::Opened);
        assert!(r.fx.contains(&Effect::Open { note: "n".into() }) && r.fx.contains(&Effect::Awake(true)));
        r.fx.clear();
        r
    }

    fn send(&mut self, e: Event) {
        match e {
            Event::Pause => self.paused = true,
            Event::Resume => self.paused = false,
            _ => {}
        }
        self.fx.extend(self.m.step(self.now, e));
    }

    /// Lets time pass, with a look at the tracks once a second.
    fn pass(&mut self, ms: u64) {
        let end = self.now.ms + ms;
        while self.now.ms < end {
            let step = (end - self.now.ms).min(1_000);
            self.now.ms += step;
            self.now.unix += step;
            if !self.paused {
                self.now.at += step;
            }
            for e in [&mut self.you, &mut self.them] {
                if e.talking && !self.paused {
                    e.last_speech = Some(self.now.at);
                }
            }
            self.send(Event::Ears { you: self.you, them: self.them });
        }
    }

    fn warning(&self) -> Option<W> {
        match self.m.visible() {
            MeetingState::Recording { warning, .. } => warning,
            other => panic!("not recording: {other:?}"),
        }
    }

    /// In how many seconds it says it will stop.
    fn left(&self) -> Option<u64> {
        match self.m.visible() {
            MeetingState::Recording { ends_at, .. } => ends_at.map(|e| (e - self.now.unix).div_ceil(1_000)),
            other => panic!("not recording: {other:?}"),
        }
    }

    /// How it ended, if it did.
    fn ended(&self) -> Option<(u64, Ended, Vec<Missing>)> {
        self.fx.iter().find_map(|e| match e {
            Effect::Close { at, ended, missing, .. } => Some((*at, *ended, missing.clone())),
            _ => None,
        })
    }

    fn marks(&self) -> Vec<(MarkKind, u64, u64)> {
        self.fx
            .iter()
            .filter_map(|e| match e {
                Effect::Mark { kind, from, to, .. } => Some((*kind, *from, *to)),
                _ => None,
            })
            .collect()
    }

    fn has(&self, e: &Effect) -> bool {
        self.fx.contains(e)
    }
}

#[test]
fn a_recording_starts_runs_and_stops() {
    let mut r = Room::recording(2);
    r.pass(65_400);
    let MeetingState::Recording { note_id, started_at, recorded_ms, paused, dictating, talking, warning, ends_at } = r.m.visible() else { panic!() };
    assert_eq!((note_id.as_str(), started_at, recorded_ms), ("n", UNIX, 65_000));
    assert!(!paused && !dictating && talking.you && !talking.them && warning.is_none() && ends_at.is_none());
    r.send(Event::Stop);
    assert_eq!(r.ended(), Some((65_400, Ended::Stopped, vec![])));
    assert!(r.has(&Effect::Awake(false)));
    assert_eq!(r.m.visible(), MeetingState::Finishing { note_id: "n".into(), done: 0.0, ended: Some(Ended::Stopped) });
    r.send(Event::Closed);
    assert_eq!(r.m.visible(), MeetingState::Idle);
    assert_eq!(r.fx.last(), Some(&Effect::Show(MeetingState::Idle)));
}

/// N1: the words of the last meeting may still be on their way.
#[test]
fn only_a_recording_blocks_another() {
    let mut r = Room::recording(2);
    let second = || Event::Start { note: "second".into(), max_hours: 2 };
    r.send(second());
    assert!(r.fx.is_empty() && r.m.note() == Some("n"));
    r.send(Event::Stop);
    r.send(Event::Closed);
    let rest = |done| Event::Finishing(Some(Rest { note: "n".into(), done, ended: Some(Ended::Stopped) }));
    r.send(rest(0.456));
    assert_eq!(r.m.visible(), MeetingState::Finishing { note_id: "n".into(), done: 0.45, ended: Some(Ended::Stopped) });
    r.send(second());
    assert!(r.has(&Effect::Open { note: "second".into() }));
    r.send(Event::Opened);
    r.send(rest(0.9));
    assert!(r.m.is_recording(), "the recording is what is shown");
    r.send(Event::Finishing(None));
    r.send(Event::Stop);
    r.send(Event::Closed);
    assert_eq!(r.m.visible(), MeetingState::Idle);
}

#[test]
fn a_recording_that_cannot_open_is_over() {
    let mut r = Room::new();
    r.send(Event::Start { note: "n".into(), max_hours: 2 });
    r.send(Event::NotOpened);
    assert_eq!(r.m.visible(), MeetingState::Idle);
    assert!(!r.fx.iter().any(|e| matches!(e, Effect::Awake(_) | Effect::Close { .. })));
}

#[test]
fn one_that_is_stopped_before_it_began_leaves_nothing() {
    for e in [Event::Stop, Event::Discard, Event::Quit] {
        let mut r = Room::new();
        r.send(Event::Start { note: "n".into(), max_hours: 2 });
        r.send(e);
        r.send(Event::Opened);
        assert!(r.has(&Effect::Discard { note: "n".into() }) && r.ended().is_none());
        r.send(Event::Closed);
        assert_eq!(r.m.visible(), MeetingState::Idle);
    }
}

#[test]
fn discarding_keeps_nothing() {
    let mut r = Room::recording(2);
    r.pass(5_000);
    r.send(Event::Discard);
    assert!(r.has(&Effect::Discard { note: "n".into() }) && r.ended().is_none());
    assert_eq!(r.m.visible(), MeetingState::Finishing { note_id: "n".into(), done: 0.0, ended: None });
}

/// N10.
#[test]
fn a_pause_stops_the_clock_and_leaves_a_mark() {
    let mut r = Room::recording(2);
    r.pass(30_000);
    r.send(Event::Pause);
    r.send(Event::Pause);
    r.pass(HOUR);
    assert!(r.m.is_recording(), "no limit runs out in a pause");
    let MeetingState::Recording { paused, recorded_ms, talking, warning, .. } = r.m.visible() else { panic!() };
    assert!(paused && recorded_ms == 30_000 && !talking.you && warning.is_none());
    assert!(r.has(&Effect::Awake(false)), "the computer may sleep meanwhile");
    r.send(Event::Resume);
    r.send(Event::Resume);
    r.pass(10_000);
    assert_eq!(r.marks(), [(MarkKind::Paused, 30_000, 30_000)]);
    assert_eq!(r.fx.iter().filter(|e| matches!(e, Effect::Pause | Effect::Resume)).count(), 2);
    r.send(Event::Stop);
    assert_eq!(r.ended().unwrap().0, 40_000);
}

/// N8.
#[test]
fn the_longest_recording_warns_ends_and_can_be_extended_once() {
    let mut r = Room::recording(1);
    r.pass(HOUR - NEAR_LIMIT - 1_000);
    assert_eq!(r.warning(), None);
    r.pass(1_000);
    assert_eq!((r.warning(), r.left()), (Some(W::NearLimit), Some(300)));
    assert!(r.m.can_extend());
    r.send(Event::Extend);
    assert_eq!(r.warning(), None);
    assert!(!r.m.can_extend());
    r.send(Event::Extend);
    r.pass(HOUR + NEAR_LIMIT - 1_000);
    assert_eq!((r.warning(), r.left()), (Some(W::NearLimit), Some(1)));
    r.pass(1_000);
    assert_eq!(r.ended(), Some((2 * HOUR, Ended::Limit, vec![])));
}

#[test]
fn nobody_talking_asks_and_then_stops() {
    let mut r = Room::recording(2);
    r.pass(MINUTE);
    r.you = QUIET;
    r.pass(QUIET_ASK - 1_000);
    assert_eq!(r.warning(), None);
    r.pass(1_000);
    assert_eq!((r.warning(), r.left()), (Some(W::NobodyTalking), Some(300)));
    // A voice answers the question, whoever it is.
    r.them = SPEAKS;
    r.pass(1_000);
    assert_eq!(r.warning(), None);
    r.them = QUIET;
    r.pass(QUIET_ASK);
    r.send(Event::Keep);
    assert_eq!(r.warning(), None);
    r.pass(QUIET_STOP - 1_000);
    assert!(r.ended().is_none());
    r.pass(1_000);
    let (at, ended, _) = r.ended().unwrap();
    assert_eq!((at, ended), (r.now.at, Ended::Quiet));
}

#[test]
fn a_meeting_in_which_nobody_ever_spoke_stops_too() {
    let mut r = Room::recording(3);
    (r.you, r.them) = (QUIET, QUIET);
    r.pass(QUIET_STOP);
    assert_eq!(r.ended(), Some((QUIET_STOP, Ended::Quiet, vec![])));
}

#[test]
fn the_end_of_a_call_asks_and_then_stops() {
    let mut r = Room::recording(2);
    r.send(Event::OthersRecord(false));
    r.pass(MINUTE);
    assert_eq!(r.warning(), None, "there was no call");
    r.send(Event::OthersRecord(true));
    r.pass(MINUTE);
    r.send(Event::OthersRecord(false));
    r.pass(CALL_GONE - 1_000);
    assert_eq!(r.warning(), None, "it may only be changing the microphone");
    r.pass(1_000);
    assert_eq!((r.warning(), r.left()), (Some(W::CallOver), Some(120)));
    r.send(Event::OthersRecord(true));
    assert_eq!(r.warning(), None, "the call goes on");

    r.send(Event::OthersRecord(false));
    r.pass(CALL_GONE);
    r.send(Event::Keep);
    r.pass(10 * MINUTE);
    assert!(r.m.is_recording() && r.warning().is_none(), "it asks once about each call");
    r.send(Event::OthersRecord(true));
    r.send(Event::OthersRecord(false));
    r.pass(CALL_GONE + CALL_STOP - 1_000);
    assert!(r.ended().is_none());
    r.pass(1_000);
    assert_eq!(r.ended().unwrap().1, Ended::CallOver);
}

/// A listener joins without a microphone, or the call program lets go of it
/// when it is muted. The talk goes on.
#[test]
fn a_call_is_not_over_while_the_other_side_talks() {
    let mut r = Room::recording(2);
    (r.you, r.them) = (QUIET, SPEAKS);
    r.send(Event::OthersRecord(true));
    r.pass(MINUTE);
    r.send(Event::OthersRecord(false));
    r.pass(CALL_GONE);
    assert_eq!((r.warning(), r.left()), (Some(W::CallOver), None), "it asks, and says no time that is not true");
    r.pass(20 * MINUTE);
    assert!(r.ended().is_none() && r.warning() == Some(W::CallOver));
    r.them.talking = false;
    r.pass(1_000);
    assert_eq!(r.left(), Some(119));
    r.pass(MINUTE);
    assert_eq!(r.left(), Some(59));
    r.them.talking = true;
    r.pass(5_000);
    assert_eq!(r.left(), None);
    r.them.talking = false;
    r.pass(CALL_STOP - 1_000);
    assert!(r.ended().is_none());
    r.pass(1_000);
    assert_eq!(r.ended().unwrap().1, Ended::CallOver);
}

/// The time that is shown is the time it stops, whatever for.
#[test]
fn the_time_shown_is_that_of_the_first_reason() {
    let mut r = Room::recording(1);
    (r.you, r.them) = (QUIET, SPEAKS);
    r.pass(HOUR - MINUTE - CALL_GONE);
    r.send(Event::OthersRecord(true));
    r.send(Event::OthersRecord(false));
    r.pass(CALL_GONE);
    assert_eq!((r.warning(), r.left()), (Some(W::CallOver), Some(60)), "the longest recording ends first");
    r.pass(MINUTE);
    assert_eq!(r.ended().unwrap().1, Ended::Limit);
}

/// A call that runs before the recording starts counts too: nobody presses the
/// button before the call. The first question is asked as soon as it records.
#[test]
fn a_call_from_before_is_known() {
    let mut r = Room::recording(2);
    r.send(Event::OthersRecord(true));
    r.send(Event::OthersRecord(false));
    r.pass(CALL_GONE);
    assert_eq!(r.warning(), Some(W::CallOver));
}

#[test]
fn a_call_that_ends_in_a_pause_is_asked_about_afterwards() {
    let mut r = Room::recording(2);
    r.send(Event::OthersRecord(true));
    r.pass(1_000);
    r.send(Event::Pause);
    r.send(Event::OthersRecord(false));
    r.pass(HOUR);
    assert_eq!(r.warning(), None);
    r.send(Event::Resume);
    r.pass(CALL_GONE - 1_000);
    assert_eq!(r.warning(), None);
    r.pass(1_000);
    assert_eq!(r.warning(), Some(W::CallOver));
}

/// N9.
#[test]
fn a_short_sleep_leaves_a_mark_and_a_long_one_ends_it() {
    let mut r = Room::recording(2);
    r.pass(MINUTE);
    let sleep = |r: &mut Room, ms: u64| {
        r.now.ms += ms;
        r.now.unix += ms;
        r.send(Event::Slept { at: r.now.at, lasted: ms });
    };
    sleep(&mut r, LONG_SLEEP);
    assert_eq!(r.marks(), [(MarkKind::Asleep, MINUTE, MINUTE + LONG_SLEEP)]);
    assert!(r.has(&Effect::Resume), "the tracks wait for this");
    r.pass(MINUTE);
    r.now.at += 40; // What the clock may have counted before it noticed.
    let fell_asleep = 2 * MINUTE;
    r.now.ms += LONG_SLEEP + 1;
    r.send(Event::Slept { at: fell_asleep, lasted: LONG_SLEEP + 1 });
    assert_eq!(r.ended(), Some((fell_asleep, Ended::Asleep, vec![])));
    assert_eq!(r.marks().len(), 1);
}

#[test]
fn nobody_has_to_answer_in_their_sleep() {
    let mut r = Room::recording(2);
    r.send(Event::OthersRecord(true));
    r.send(Event::OthersRecord(false));
    r.pass(CALL_GONE);
    r.now.ms += CALL_STOP + 60_000;
    r.now.unix += CALL_STOP + 60_000;
    r.send(Event::Slept { at: r.now.at, lasted: CALL_STOP + 60_000 });
    assert_eq!((r.warning(), r.left()), (Some(W::CallOver), Some(120)));
}

#[test]
fn a_night_in_a_pause_ends_it() {
    let mut r = Room::recording(2);
    r.pass(MINUTE);
    r.send(Event::Pause);
    r.now.ms += LONG_SLEEP;
    r.send(Event::Behind(false));
    assert!(r.ended().is_none());
    r.now.ms += LONG_SLEEP + 1;
    r.send(Event::Behind(false));
    assert_eq!(r.ended(), Some((MINUTE, Ended::Asleep, vec![])));
}

/// N4 and N11.
#[test]
fn a_lost_device_is_marked_and_only_worth_a_warning_when_nothing_follows() {
    let mut r = Room::recording(2);
    r.pass(10_000);
    r.send(Event::Lost { side: Side::Them, at: 10_000 });
    r.pass(1_000);
    assert_eq!(r.warning(), None, "a new headset takes over");
    r.send(Event::Gap { side: Side::Them, from: 10_000, to: 10_900 });
    assert!(r.marks().is_empty(), "nobody misses so little");

    r.send(Event::Lost { side: Side::You, at: 11_000 });
    r.pass(LOST_FOR);
    assert_eq!(r.warning(), Some(W::YouLost));
    r.send(Event::Gap { side: Side::You, from: 11_000, to: 14_000 });
    assert_eq!(r.warning(), None);
    assert_eq!(r.marks(), [(MarkKind::Device, 11_000, 14_000)]);
    let you = Missing { side: Side::You, from_ms: 11_000, to_ms: 14_000, unwritten: false };
    assert!(r.has(&Effect::Missing { note: "n".into(), missing: vec![you] }));

    r.pass(6_000);
    r.send(Event::Lost { side: Side::Them, at: 20_000 });
    r.pass(40_000);
    assert_eq!(r.warning(), Some(W::ThemLost));
    r.send(Event::Stop);
    let them = Missing { side: Side::Them, from_ms: 20_000, to_ms: 60_000, unwritten: false };
    assert_eq!(r.ended().unwrap().2, [you, them]);
}

/// N11: being quiet is not a fault, giving nothing is.
#[test]
fn a_side_without_any_signal_is_reported() {
    let mut r = Room::recording(2);
    r.them = DEAD;
    r.pass(NO_SIGNAL - 1_000);
    assert_eq!(r.warning(), None);
    r.pass(1_000);
    assert_eq!(r.warning(), Some(W::ThemSilent));
    r.you = DEAD;
    r.pass(1_000);
    assert_eq!(r.warning(), Some(W::ThemSilent), "you has been heard before");
    r.them = QUIET;
    r.pass(1_000);
    assert_eq!(r.warning(), None);
    r.send(Event::Stop);
    assert!(r.ended().unwrap().2.is_empty(), "late is not missing");

    let mut r = Room::recording(2);
    (r.you, r.them) = (DEAD, QUIET);
    r.pass(90_000);
    assert_eq!(r.warning(), Some(W::YouSilent));
    r.send(Event::Stop);
    assert_eq!(r.ended().unwrap().2, [Missing { side: Side::You, from_ms: 0, to_ms: 90_000, unwritten: false }]);

    let mut r = Room::recording(2);
    r.them = DEAD;
    r.pass(20_000);
    r.send(Event::Stop);
    assert!(r.ended().unwrap().2.is_empty(), "too short to tell");
}

/// N7.
#[test]
fn a_disk_that_fills_up_warns_and_then_ends_it() {
    let mut r = Room::recording(2);
    r.send(Event::Disk { free: DISK_LOW });
    assert_eq!(r.warning(), None);
    r.send(Event::Disk { free: DISK_LOW - 1 });
    assert_eq!((r.warning(), r.left()), (Some(W::DiskLow), None));
    r.pass(5_000);
    r.send(Event::Disk { free: DISK_FULL });
    assert_eq!(r.ended(), Some((5_000, Ended::DiskFull, vec![])));

    let mut r = Room::recording(2);
    r.pass(5_000);
    r.send(Event::NotSaved);
    assert_eq!(r.ended().unwrap().1, Ended::DiskFull);
}

/// N14: the mark. That nothing is heard meanwhile is the business of the track.
#[test]
fn a_dictation_leaves_a_mark() {
    let mut r = Room::recording(2);
    r.pass(3_000);
    r.send(Event::Dictating(true));
    assert!(matches!(r.m.visible(), MeetingState::Recording { dictating: true, .. }));
    r.pass(4_000);
    r.send(Event::Dictating(false));
    r.send(Event::Dictating(false));
    assert!(matches!(r.m.visible(), MeetingState::Recording { dictating: false, .. }));
    r.send(Event::Dictating(true));
    r.now.at += WORTH_A_MARK - 1;
    r.send(Event::Dictating(false));
    assert_eq!(r.marks(), [(MarkKind::Dictated, 3_000, 7_000)], "not for a slip of the finger");
    r.send(Event::Dictating(true));
    r.pass(1_000);
    r.send(Event::Stop);
    assert_eq!(r.marks().len(), 2, "also when the recording ends first");
}

#[test]
fn a_dictation_from_before_the_meeting_counts() {
    let mut r = Room::new();
    r.send(Event::Dictating(true));
    r.send(Event::Start { note: "n".into(), max_hours: 2 });
    r.send(Event::Opened);
    r.pass(2_000);
    r.send(Event::Dictating(false));
    assert_eq!(r.marks(), [(MarkKind::Dictated, 0, 2_000)]);
}

#[test]
fn questions_come_before_facts() {
    let mut r = Room::recording(1);
    r.them = DEAD;
    r.send(Event::Behind(true));
    r.pass(1_000);
    assert_eq!(r.warning(), Some(W::Behind));
    r.pass(NO_SIGNAL);
    assert_eq!(r.warning(), Some(W::ThemSilent));
    r.send(Event::Disk { free: DISK_LOW - 1 });
    assert_eq!(r.warning(), Some(W::DiskLow));
    r.pass(HOUR - NEAR_LIMIT - 61_000);
    assert_eq!(r.warning(), Some(W::NearLimit));
    r.send(Event::OthersRecord(true));
    r.send(Event::OthersRecord(false));
    r.pass(CALL_GONE);
    assert_eq!(r.warning(), Some(W::CallOver));
}

/// N6 and N27a: nobody pressed Stop.
#[test]
fn closing_uttered_cuts_it_off() {
    let mut r = Room::recording(2);
    r.pass(5_000);
    r.send(Event::Quit);
    assert_eq!(r.ended().unwrap().1, Ended::CutOff);
    r.fx.clear();
    r.send(Event::Quit);
    r.send(Event::Stop);
    assert!(r.fx.is_empty(), "once is enough");
}

/// What is shown changes at most once a second when nothing happens.
#[test]
fn the_windows_hear_only_of_changes() {
    let mut r = Room::recording(2);
    for _ in 0..100 {
        r.now.ms += 100;
        r.now.unix += 100;
        r.now.at += 100;
        r.send(Event::Ears { you: SPEAKS, them: QUIET });
    }
    let shown = r.fx.iter().filter(|e| matches!(e, Effect::Show(_))).count();
    assert!((10..=11).contains(&shown), "{shown}");
}

/// Whatever comes in whatever order, a recording that began is closed exactly
/// once, and the computer is not kept awake for ever.
#[test]
fn any_order_of_events_closes_what_it_opened() {
    use proptest::prelude::*;
    let event = prop_oneof![
        Just(Event::Start { note: "n".into(), max_hours: 1 }),
        Just(Event::Opened), Just(Event::NotOpened), Just(Event::Closed), Just(Event::Pause), Just(Event::Resume),
        Just(Event::Stop), Just(Event::Discard), Just(Event::Extend), Just(Event::Keep), Just(Event::Quit), Just(Event::NotSaved),
        Just(Event::Dictating(true)), Just(Event::Dictating(false)),
        Just(Event::OthersRecord(true)), Just(Event::OthersRecord(false)),
        (0u64..4_000_000).prop_map(|at| Event::Lost { side: Side::You, at }),
        (0u64..4_000_000, 0u64..9_000).prop_map(|(from, n)| Event::Gap { side: Side::Them, from, to: from + n }),
        (0u64..600_000).prop_map(|lasted| Event::Slept { at: 5, lasted }),
        Just(Event::Ears { you: SPEAKS, them: DEAD }), Just(Event::Behind(true)),
    ];
    proptest!(|(events in proptest::collection::vec((event, 0u64..400_000), 1..80))| {
        let mut m = Machine::default();
        let mut now = Now::default();
        let (mut opened, mut closed, mut awake) = (0, 0, false);
        for (e, wait) in events.into_iter().chain([(Event::Stop, 0), (Event::Opened, 0)]) {
            now.ms += wait;
            now.unix += wait;
            now.at += wait;
            let answered = matches!(e, Event::NotOpened) && matches!(m.visible(), MeetingState::Starting { .. });
            closed += i32::from(answered);
            for effect in m.step(now, e) {
                match effect {
                    Effect::Open { .. } => opened += 1,
                    Effect::Close { .. } | Effect::Discard { .. } => closed += 1,
                    Effect::Awake(on) => awake = on,
                    _ => {}
                }
            }
        }
        prop_assert_eq!(opened, closed);
        prop_assert!(!awake);
    });
}

/// Stop is often pressed while the call program is still open. The next
/// recording, maybe in a room and without any call, knows nothing of that.
#[test]
fn the_last_meetings_call_is_not_this_ones() {
    let mut r = Room::recording(2);
    r.send(Event::OthersRecord(true));
    r.pass(MINUTE);
    r.send(Event::Stop);
    r.send(Event::Closed);
    r.fx.clear();
    r.now.at = 0;
    r.send(Event::Start { note: "m".into(), max_hours: 2 });
    r.send(Event::Opened);
    r.send(Event::OthersRecord(false));
    r.pass(CALL_GONE + CALL_STOP);
    assert!(r.warning().is_none() && r.ended().is_none(), "{:?}", r.ended());
}
