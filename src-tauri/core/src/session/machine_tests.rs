use super::*;
use proptest::prelude::*;
use std::collections::{BTreeMap, HashMap};

/// A machine with a clock and a scripted outside.
struct World {
    m: Machine,
    t: u64,
    log: Vec<Effect>,
}

const T0: u64 = 1_000_000;

/// N15: from the key down until there is text, also with a second one waiting.
#[test]
fn it_is_busy_from_the_key_to_the_text() {
    let mut w = World::new();
    let busy = |fx: &[Effect]| fx.iter().filter_map(|e| if let Effect::Busy(on) = e { Some(*on) } else { None }).collect::<Vec<_>>();
    assert_eq!(busy(&w.send(Event::Press(Slot::Hold))), [true]);
    w.send(Event::MicOpen { id: 1 });
    w.wait(2_000);
    w.send(Event::Release(Slot::Hold));
    w.send(Event::Clip { id: 1, ms: 2_000 });
    w.hold_and_talk(2, 2_000);
    w.send(Event::Ready { tag: tag(1) });
    w.insert(1);
    assert_eq!(busy(&w.log), [true], "the second one is not text yet");
    w.finish_work(2);
    assert_eq!(busy(&w.log), [true, false], "before it is inserted");
    w.insert(2);
    w.send(Event::Press(Slot::Hold));
    w.send(Event::Cancel);
    w.send(Event::Release(Slot::Hold));
    w.wait(60_000);
    assert_eq!(busy(&w.log), [true, false, true, false], "also when nothing came of it");
}

impl World {
    fn new() -> Self {
        Self { m: Machine::new(true), t: T0, log: vec![] }
    }
    fn now(&self) -> Now {
        Now { ms: self.t, unix: 1_700_000_000_000 + self.t }
    }
    fn send(&mut self, e: Event) -> Vec<Effect> {
        let fx = self.m.step(self.now(), e);
        self.log.extend(fx.clone());
        fx
    }
    /// Moves time on, waking the machine whenever it asked for it.
    fn wait(&mut self, ms: u64) -> Vec<Effect> {
        let end = self.t + ms;
        let mut all = vec![];
        while let Some(d) = self.m.deadline().filter(|d| *d <= end) {
            self.t = d.max(self.t);
            all.extend(self.send(Event::Tick));
            assert_ne!(self.m.deadline(), Some(d), "a tick must make progress");
        }
        self.t = end;
        all
    }
    fn state(&self) -> SessionState {
        self.m.visible()
    }
    fn kind(&self) -> String {
        self.state().label()
    }
    fn count(&self, f: impl Fn(&Effect) -> bool) -> usize {
        self.log.iter().filter(|e| f(e)).count()
    }
    fn opened(&self) -> usize {
        self.count(|e| matches!(e, Effect::Open { .. }))
    }
    fn delivered(&self) -> Vec<(u64, Delivery)> {
        self.log
            .iter()
            .filter_map(|e| match e {
                Effect::Deliver { tag, how } => Some((tag.id, *how)),
                _ => None,
            })
            .collect()
    }
    fn hold_and_talk(&mut self, id: u64, ms: u64) {
        self.send(Event::Press(Slot::Hold));
        self.wait(20);
        self.send(Event::MicOpen { id });
        self.wait(ms);
        self.send(Event::Release(Slot::Hold));
    }
    fn finish_work(&mut self, id: u64) {
        self.send(Event::Clip { id, ms: 1500 });
        self.send(Event::Ready { tag: tag(id) });
    }
    fn insert(&mut self, id: u64) {
        self.send(Event::Delivered {
            tag: tag(id),
            outcome: Outcome::Inserted { words: 3, entry_id: format!("e{id}") },
            after: vec![],
        });
    }
}

fn tag(id: u64) -> Tag {
    Tag { id, attempt: 0 }
}

fn message(w: &World) -> String {
    let SessionState::Notice(n) = w.state() else { panic!("{}", w.kind()) };
    n.message
}

fn notice(code: NoticeCode) -> Notice {
    Notice::new(code, "x")
}

#[test]
fn hold_talk_release_inserts_and_returns_to_idle() {
    let mut w = World::new();
    let fx = w.send(Event::Press(Slot::Hold));
    assert_eq!(fx[0], Effect::Open { id: 1, mode: Mode::Hold });
    assert_eq!(w.kind(), "arming Hold");
    let fx = w.send(Event::MicOpen { id: 1 });
    assert!(fx.contains(&Effect::SoundStart), "S3: the sound marks listening, not the key");
    assert!(matches!(w.state(), SessionState::Listening { started_at, .. } if started_at == w.now().unix));
    w.wait(2_000);
    let fx = w.send(Event::Release(Slot::Hold));
    assert!(fx.contains(&Effect::Stop { id: 1 }));
    assert_eq!(w.kind(), "transcribing Hold");
    w.send(Event::Clip { id: 1, ms: 2_150 });
    w.send(Event::Polishing { tag: tag(1) });
    assert_eq!(w.kind(), "polishing Hold");
    let fx = w.send(Event::Ready { tag: tag(1) });
    assert!(fx.contains(&Effect::Deliver { tag: tag(1), how: Delivery::Insert }));
    w.insert(1);
    assert_eq!(w.kind(), "inserted words=3");
    w.wait(1_199);
    assert_eq!(w.kind(), "inserted words=3");
    w.wait(1);
    assert!(w.m.is_idle());
}

#[test]
fn a_single_tap_says_to_hold_the_key_after_400_ms() {
    let mut w = World::new();
    w.send(Event::Press(Slot::Hold));
    w.send(Event::MicOpen { id: 1 });
    w.wait(299);
    w.send(Event::Release(Slot::Hold));
    w.wait(399);
    assert!(matches!(w.state(), SessionState::Listening { .. }));
    let fx = w.wait(1);
    assert!(fx.contains(&Effect::Discard { id: 1 }));
    assert_eq!(w.kind(), "notice TooShort");
}

#[test]
fn double_tap_at_390_ms_is_hands_free_and_at_410_ms_is_two_taps() {
    for (gap, hands_free) in [(390, true), (410, false)] {
        let mut w = World::new();
        w.send(Event::Press(Slot::Hold));
        w.send(Event::MicOpen { id: 1 });
        w.wait(100);
        w.send(Event::Release(Slot::Hold));
        w.wait(gap);
        w.send(Event::Press(Slot::Hold));
        w.wait(100);
        w.send(Event::Release(Slot::Hold));
        assert_eq!(w.opened(), if hands_free { 1 } else { 2 });
        w.wait(1_000);
        assert_eq!(w.m.is_recording(), hands_free, "gap {gap}");
    }
}

#[test]
fn double_tap_can_be_switched_off() {
    let mut w = World::new();
    w.m.double_tap = false;
    w.send(Event::Press(Slot::Hold));
    w.wait(100);
    w.send(Event::Release(Slot::Hold));
    assert_eq!(w.kind(), "notice TooShort");
    w.send(Event::Press(Slot::Hold));
    assert_eq!(w.kind(), "arming Hold");
}

#[test]
fn three_fast_presses_cancel_without_a_message() {
    let mut w = World::new();
    for _ in 0..3 {
        w.send(Event::Press(Slot::Hold));
        w.send(Event::MicOpen { id: 1 });
        w.wait(80);
        w.send(Event::Release(Slot::Hold));
        w.wait(80);
    }
    assert!(w.m.is_idle(), "{}", w.kind());
    assert_eq!(w.opened(), 1);
    assert_eq!(w.count(|e| matches!(e, Effect::Stop { .. })), 0);
}

#[test]
fn release_before_the_microphone_opened_is_too_short_and_not_stuck() {
    let mut w = World::new();
    w.send(Event::Press(Slot::Hold));
    w.wait(900);
    let fx = w.send(Event::Release(Slot::Hold));
    assert!(fx.contains(&Effect::Discard { id: 1 }));
    assert_eq!(w.kind(), "notice TooShort");
    w.send(Event::MicOpen { id: 1 });
    assert_eq!(w.kind(), "notice TooShort", "a late microphone is ignored");
    assert!(message(&w).contains("still starting"), "the keys were held: {}", message(&w));
}

#[test]
fn stopping_hands_free_before_the_microphone_opened_says_it_was_still_starting() {
    let mut w = World::new();
    w.send(Event::Start(Mode::HandsFree));
    w.wait(900);
    w.send(Event::Finish);
    assert!(message(&w).contains("still starting"), "{}", message(&w));
}

#[test]
fn a_tap_with_double_tap_off_still_says_to_hold_the_keys() {
    let mut w = World::new();
    w.m.double_tap = false;
    w.send(Event::Press(Slot::Hold));
    w.wait(100);
    w.send(Event::Release(Slot::Hold));
    assert!(message(&w).starts_with("Hold the keys"), "{}", message(&w));
}

/// Seen on a test machine that stalled for 2.4 s: the session finds the answer
/// of the microphone and the key-up waiting, takes the older one first, and
/// meanwhile its own check of the keys is due.
#[test]
fn a_session_that_was_held_up_checks_the_keys_before_it_reads_the_key_up() {
    let mut w = World::new();
    w.send(Event::Press(Slot::Hold));
    w.t += 2_365;
    let fx = w.send(Event::MicOpen { id: 1 });
    assert!(fx.contains(&Effect::CheckHeld(Slot::Hold)));
    assert_eq!(w.kind(), "listening Hold");
    w.send(Event::Release(Slot::Hold));
    assert_eq!(w.kind(), "transcribing Hold");
    // The release that the check asks for changes nothing.
    assert!(w.send(Event::Release(Slot::Hold)).is_empty());
    assert_eq!(w.count(|e| matches!(e, Effect::Stop { .. })), 1);
}

#[test]
fn space_after_the_prefix_turns_the_same_session_hands_free() {
    let mut w = World::new();
    w.send(Event::Press(Slot::Hold));
    w.send(Event::MicOpen { id: 1 });
    w.wait(60);
    let fx = w.send(Event::Press(Slot::HandsFree));
    assert!(fx.contains(&Effect::Retarget { id: 1, mode: Mode::HandsFree }));
    w.send(Event::Release(Slot::HandsFree));
    w.send(Event::Release(Slot::Hold));
    w.wait(5_000);
    assert_eq!(w.kind(), "listening HandsFree");
    assert_eq!(w.opened(), 1);
    // The same chord again: its prefix already ends the session, and the
    // Space that follows must not start another.
    w.send(Event::Press(Slot::Hold));
    assert_eq!(w.kind(), "transcribing HandsFree");
    w.wait(40);
    w.send(Event::Press(Slot::HandsFree));
    w.send(Event::Release(Slot::HandsFree));
    w.send(Event::Release(Slot::Hold));
    assert_eq!(w.opened(), 1);
    assert_eq!(w.count(|e| matches!(e, Effect::Stop { .. })), 1);
}

#[test]
fn alt_after_the_prefix_turns_the_same_session_into_a_command() {
    let mut w = World::new();
    w.send(Event::Press(Slot::Hold));
    w.send(Event::MicOpen { id: 1 });
    w.wait(100);
    w.send(Event::Press(Slot::Command));
    assert_eq!(w.kind(), "listening Command");
    w.wait(1_500);
    // Any part of the chord coming up ends it; the rest is ignored.
    w.send(Event::Release(Slot::Command));
    w.send(Event::Release(Slot::Hold));
    assert_eq!(w.kind(), "transcribing Command");
    assert_eq!(w.opened(), 1);
}

#[test]
fn alt_late_in_a_hold_session_changes_nothing() {
    let mut w = World::new();
    w.send(Event::Press(Slot::Hold));
    w.send(Event::MicOpen { id: 1 });
    w.wait(3_000);
    w.send(Event::Press(Slot::Command));
    assert_eq!(w.kind(), "listening Hold");
    w.send(Event::Release(Slot::Command));
    assert_eq!(w.kind(), "listening Hold");
    w.send(Event::Release(Slot::Hold));
    assert_eq!(w.kind(), "transcribing Hold");
}

#[test]
fn another_key_cancels_only_a_young_hold_session() {
    let mut w = World::new();
    w.send(Event::Press(Slot::Hold));
    w.send(Event::MicOpen { id: 1 });
    w.wait(200);
    w.send(Event::OtherKey);
    assert!(w.m.is_idle());
    // Ctrl+Meta is still down: Space now must not start hands-free.
    w.send(Event::Press(Slot::HandsFree));
    assert!(w.m.is_idle());
    w.send(Event::Release(Slot::Hold));

    w.send(Event::Press(Slot::Hold));
    w.send(Event::MicOpen { id: 2 });
    w.wait(1_001);
    w.send(Event::OtherKey);
    assert_eq!(w.kind(), "listening Hold");
    w.send(Event::Release(Slot::Hold));

    w.finish_work(2);
    w.insert(2);
    w.send(Event::Press(Slot::HandsFree));
    w.send(Event::OtherKey);
    assert_eq!(w.kind(), "arming HandsFree");
}

#[test]
fn undo_waits_for_its_own_recording() {
    let mut w = World::new();
    w.send(Event::Press(Slot::HandsFree));
    w.send(Event::MicOpen { id: 1 });
    w.wait(3_000);
    let fx = w.send(Event::Press(Slot::Cancel));
    assert!(fx.contains(&Effect::Shelve { id: 1 }));
    assert_eq!(w.kind(), "cancelled undo=true");
    let fx = w.send(Event::Undo);
    assert_eq!(w.kind(), "transcribing HandsFree");
    assert!(!fx.iter().any(|e| matches!(e, Effect::Process { .. })), "the file is not closed yet");
    let fx = w.send(Event::Clip { id: 1, ms: 3_000 });
    assert!(fx.contains(&Effect::Process { tag: tag(1), mode: Mode::HandsFree }));
}

#[test]
fn undo_is_gone_once_another_session_starts_or_4_s_pass() {
    let mut w = World::new();
    w.send(Event::Press(Slot::HandsFree));
    w.send(Event::MicOpen { id: 1 });
    w.wait(3_000);
    w.send(Event::Cancel);
    w.send(Event::Clip { id: 1, ms: 3_000 });
    let fx = w.send(Event::Press(Slot::Hold));
    assert!(fx.contains(&Effect::Forget { id: 1 }));
    w.send(Event::Undo);
    assert_eq!(w.kind(), "arming Hold");

    let mut w = World::new();
    w.send(Event::Press(Slot::HandsFree));
    w.send(Event::MicOpen { id: 1 });
    w.wait(3_000);
    w.send(Event::Cancel);
    let fx = w.wait(4_000);
    assert!(fx.contains(&Effect::Forget { id: 1 }));
    assert!(w.m.is_idle());
    w.send(Event::Undo);
    assert!(w.m.is_idle());
}

#[test]
fn short_cancelled_recordings_cannot_be_undone() {
    let mut w = World::new();
    w.send(Event::Press(Slot::HandsFree));
    w.send(Event::MicOpen { id: 1 });
    w.wait(499);
    let fx = w.send(Event::Cancel);
    assert!(fx.contains(&Effect::Discard { id: 1 }));
    assert_eq!(w.kind(), "cancelled undo=false");
}

#[test]
fn escape_during_transcribing_beats_a_late_result() {
    let mut w = World::new();
    w.hold_and_talk(1, 1_500);
    w.send(Event::Clip { id: 1, ms: 1_500 });
    let fx = w.send(Event::Press(Slot::Cancel));
    assert!(fx.contains(&Effect::Abandon { tag: tag(1), failed: false }));
    w.send(Event::Ready { tag: tag(1) });
    assert_eq!(w.kind(), "cancelled undo=true");
    assert!(w.delivered().is_empty());
    // Undo makes a second attempt, and the first one's answer still does not count.
    w.send(Event::Undo);
    w.send(Event::Ready { tag: tag(1) });
    assert!(w.delivered().is_empty());
    w.send(Event::Ready { tag: Tag { id: 1, attempt: 1 } });
    assert_eq!(w.delivered().len(), 1);
}

#[test]
fn escape_while_inserting_is_too_late() {
    let mut w = World::new();
    w.hold_and_talk(1, 1_500);
    w.finish_work(1);
    w.send(Event::Press(Slot::Cancel));
    w.insert(1);
    assert_eq!(w.kind(), "inserted words=3");
}

#[test]
fn cancel_key_is_listened_to_only_during_a_session() {
    let mut w = World::new();
    let keys = |w: &World| {
        w.log.iter().rev().find_map(|e| match e {
            Effect::CancelKey(on) => Some(*on),
            _ => None,
        })
    };
    assert_eq!(keys(&w), None);
    w.hold_and_talk(1, 1_500);
    assert_eq!(keys(&w), Some(true));
    w.finish_work(1);
    assert_eq!(keys(&w), Some(false), "not while pasting");
    w.insert(1);
    w.wait(5_000);
    assert_eq!(keys(&w), Some(false));
}

#[test]
fn a_press_while_transcribing_records_at_once_and_order_is_kept() {
    let mut w = World::new();
    w.hold_and_talk(1, 1_500);
    w.send(Event::Clip { id: 1, ms: 1_500 });
    w.wait(100);
    let fx = w.send(Event::Press(Slot::Hold));
    assert!(fx.contains(&Effect::Open { id: 2, mode: Mode::Hold }));
    w.send(Event::MicOpen { id: 2 });
    w.send(Event::Ready { tag: tag(1) });
    assert!(w.delivered().is_empty(), "not while the shortcut keys are down");
    w.wait(1_000);
    w.send(Event::Release(Slot::Hold));
    assert_eq!(w.delivered(), vec![(1, Delivery::Insert)]);
    w.send(Event::Clip { id: 2, ms: 1_000 });
    assert_eq!(w.count(|e| matches!(e, Effect::Process { .. })), 1, "one at a time");
    w.insert(1);
    assert_eq!(w.count(|e| matches!(e, Effect::Process { .. })), 2);
    w.send(Event::Ready { tag: tag(2) });
    w.insert(2);
    assert_eq!(w.delivered(), vec![(1, Delivery::Insert), (2, Delivery::Insert)]);
}

#[test]
fn a_postponed_text_goes_in_first_once_the_keys_are_up() {
    let mut w = World::new();
    w.hold_and_talk(1, 1_500);
    w.finish_work(1);
    assert_eq!(w.delivered().len(), 1);
    let fx = w.send(Event::Press(Slot::Hold));
    assert!(fx.contains(&Effect::KeysInUse(true)));
    w.send(Event::MicOpen { id: 2 });
    w.send(Event::Postponed { tag: tag(1) });
    w.wait(20_000);
    assert_eq!(w.delivered().len(), 1, "it waits as long as the person talks");
    let fx = w.send(Event::Release(Slot::Hold));
    let up = fx.iter().position(|e| *e == Effect::KeysInUse(false)).unwrap();
    let go = fx.iter().position(|e| matches!(e, Effect::Deliver { .. })).unwrap();
    assert!(up < go);
    w.insert(1);
    w.finish_work(2);
    w.insert(2);
    assert_eq!(w.delivered().iter().map(|d| d.0).collect::<Vec<_>>(), [1, 1, 2]);
}

#[test]
fn a_third_session_gets_busy_and_nothing_is_lost() {
    let mut w = World::new();
    w.hold_and_talk(1, 1_500);
    w.hold_and_talk(2, 1_500);
    w.send(Event::Press(Slot::Hold));
    assert_eq!(w.kind(), "notice Busy");
    w.send(Event::Release(Slot::Hold));
    assert_eq!(w.opened(), 2);
    w.wait(1_500);
    assert_eq!(w.kind(), "transcribing Hold");
    w.finish_work(1);
    w.insert(1);
    w.finish_work(2);
    w.insert(2);
    assert_eq!(w.delivered().len(), 2);
}

#[test]
fn a_lost_key_up_is_found_by_checking_the_keys() {
    let mut w = World::new();
    w.send(Event::Press(Slot::Hold));
    w.send(Event::MicOpen { id: 1 });
    let fx = w.wait(2_500);
    assert_eq!(fx.iter().filter(|e| **e == Effect::CheckHeld(Slot::Hold)).count(), 2);
    w.send(Event::Release(Slot::Hold));
    assert_eq!(w.kind(), "transcribing Hold");
}

/// What is said at start, such as that History is paused, must all be seen.
#[test]
fn notices_are_shown_one_after_the_other_and_a_dictation_does_not_swallow_them() {
    let mut w = World::new();
    for text in ["one", "two", "two", "three"] {
        w.send(Event::Say(Notice::new(NoticeCode::Internal, text)));
    }
    assert_eq!(message(&w), "one");
    w.wait(5_000);
    assert_eq!(message(&w), "two");
    // It was only just there, so it comes again. Read, it does not.
    for (shown, next) in [(0, "two"), (3_000, "three")] {
        w.wait(shown);
        let id = w.m.last_id + 1;
        w.hold_and_talk(id, 1_000);
        w.finish_work(id);
        w.insert(id);
        w.wait(1_200);
        assert_eq!(message(&w), next);
    }
    w.wait(5_000);
    assert!(w.m.is_idle(), "each once: {}", w.kind());
}

/// What a delivery has to say while nobody is there waits for them.
#[test]
fn notices_from_a_locked_screen_wait_until_the_person_is_back() {
    for back_first in [false, true] {
        let mut w = World::new();
        w.send(Event::Press(Slot::HandsFree));
        w.send(Event::MicOpen { id: 1 });
        w.wait(5_000);
        w.send(Event::Away);
        if back_first {
            w.send(Event::Back);
        }
        w.finish_work(1);
        w.send(Event::Delivered { tag: tag(1), outcome: Outcome::Kept, after: vec![notice(NoticeCode::Internal)] });
        if !back_first {
            w.wait(60_000);
            assert!(w.m.is_idle(), "{}", w.kind());
            w.send(Event::Back);
        }
        assert_eq!(w.kind(), "notice Internal", "back first: {back_first}");
    }
}

/// Not every system says when the person is back.
#[test]
fn a_key_press_says_that_the_person_is_back_too() {
    let mut w = World::new();
    w.send(Event::Away);
    w.send(Event::Say(notice(NoticeCode::Internal)));
    w.wait(60_000);
    assert_eq!(w.kind(), "idle");
    w.send(Event::Press(Slot::PasteLast));
    assert_eq!(w.kind(), "notice Internal");
}

#[test]
fn locking_the_screen_saves_and_inserts_nothing() {
    let mut w = World::new();
    w.send(Event::Press(Slot::HandsFree));
    w.send(Event::MicOpen { id: 1 });
    w.wait(5_000);
    let fx = w.send(Event::Away);
    assert!(fx.contains(&Effect::Stop { id: 1 }));
    w.finish_work(1);
    assert_eq!(w.delivered(), vec![(1, Delivery::Keep)]);
    w.send(Event::Delivered { tag: tag(1), outcome: Outcome::Kept, after: vec![] });
    assert!(w.m.is_idle());
}

#[test]
fn twenty_minutes_warns_then_inserts() {
    let mut w = World::new();
    w.send(Event::Press(Slot::Hold));
    w.send(Event::MicOpen { id: 1 });
    w.wait(WARN_AT - 1);
    assert!(matches!(w.state(), SessionState::Listening { warn_limit: false, .. }));
    w.wait(1);
    assert!(matches!(w.state(), SessionState::Listening { warn_limit: true, .. }));
    let fx = w.wait(60_000);
    assert!(fx.contains(&Effect::Stop { id: 1 }));
    w.send(Event::Release(Slot::Hold));
    assert_eq!(w.count(|e| matches!(e, Effect::Stop { .. })), 1);
}

#[test]
fn unplugged_microphone_shows_what_it_heard() {
    let mut w = World::new();
    w.send(Event::Press(Slot::Hold));
    w.send(Event::MicOpen { id: 1 });
    w.wait(2_000);
    w.send(Event::MicLost { id: 1 });
    w.finish_work(1);
    assert_eq!(w.delivered(), vec![(1, Delivery::Show)]);
}

#[test]
fn silence_is_reported_while_recording_goes_on() {
    let mut w = World::new();
    w.send(Event::Press(Slot::HandsFree));
    w.send(Event::MicOpen { id: 1 });
    w.wait(4_000);
    w.send(Event::MicSilent { id: 1, notice: notice(NoticeCode::MicSilent) });
    assert_eq!(w.kind(), "notice MicSilent");
    assert!(w.m.is_recording());
    w.send(Event::MicSound { id: 1 });
    assert_eq!(w.kind(), "listening HandsFree");
}

#[test]
fn a_microphone_that_never_opens_gives_up_after_5_s() {
    let mut w = World::new();
    w.send(Event::Press(Slot::Hold));
    let fx = w.wait(ARMING_LIMIT);
    assert!(fx.contains(&Effect::Discard { id: 1 }));
    assert_eq!(w.kind(), "notice MicBlocked");
}

/// The recorder itself allows a slow driver or virus scanner 15 seconds.
#[test]
fn a_slow_recorder_is_not_given_up_too_early() {
    let mut w = World::new();
    w.hold_and_talk(1, 1_500);
    w.wait(16_000);
    assert_eq!(w.count(|e| matches!(e, Effect::Abandon { .. })), 0);
    let fx = w.send(Event::Clip { id: 1, ms: 1_500 });
    assert!(fx.iter().any(|e| matches!(e, Effect::Process { .. })));
}

#[test]
fn a_stuck_recogniser_ends_with_a_reason() {
    let mut w = World::new();
    w.hold_and_talk(1, 1_500);
    w.send(Event::Clip { id: 1, ms: 1_500 });
    let fx = w.wait(61_500);
    assert!(fx.contains(&Effect::Abandon { tag: tag(1), failed: true }));
    w.send(Event::Failed { tag: tag(1), notice: notice(NoticeCode::ModelFailed) });
    assert_eq!(w.kind(), "notice ModelFailed");
    // And when even that answer never comes:
    w.hold_and_talk(2, 1_500);
    w.send(Event::Clip { id: 2, ms: 1_500 });
    w.wait(64_000);
    assert_eq!(w.kind(), "notice Internal");
}

#[test]
fn side_notices_follow_inserted() {
    let mut w = World::new();
    w.hold_and_talk(1, 1_500);
    w.finish_work(1);
    w.send(Event::Delivered {
        tag: tag(1),
        outcome: Outcome::Inserted { words: 1, entry_id: "e".into() },
        after: vec![notice(NoticeCode::PolishFailed)],
    });
    assert_eq!(w.kind(), "inserted words=1");
    w.wait(1_200);
    assert_eq!(w.kind(), "notice PolishFailed");
    w.wait(5_000);
    assert!(w.m.is_idle());
}

#[test]
fn text_waiting_to_be_copied_is_not_hidden_by_the_next_result() {
    let mut w = World::new();
    w.hold_and_talk(1, 1_500);
    w.hold_and_talk(2, 1_500);
    w.finish_work(1);
    w.send(Event::Delivered {
        tag: tag(1),
        outcome: Outcome::Copied(Copy {
            text: "a".into(),
            entry_id: "e".into(),
            reason: CopiedReason::NoTextField,
        }),
        after: vec![],
    });
    assert_eq!(w.kind(), "copied NoTextField");
    w.finish_work(2);
    w.insert(2);
    assert_eq!(w.kind(), "copied NoTextField");
}

#[test]
fn paste_last_is_ignored_while_recording() {
    let mut w = World::new();
    assert_eq!(w.send(Event::Press(Slot::PasteLast)), vec![Effect::PasteLast]);
    w.send(Event::Press(Slot::HandsFree));
    assert_eq!(w.send(Event::Press(Slot::PasteLast)), vec![]);
}

// --- anything can happen, in any order ----------------------------------

/// How the outside behaves in one run. Zero delays, long delays and answers
/// that never come are all allowed.
#[derive(Debug, Clone)]
struct Outside {
    delays: Vec<Option<u16>>,
    fail_every: u8,
}

#[derive(Debug, Clone)]
enum Act {
    HoldDown,
    HoldUp,
    /// Goes up without anyone hearing about it.
    HoldUpLost,
    Space,
    AltDown,
    AltUp,
    Other,
    Escape,
    PasteLast,
    Button(u8),
    Silent,
    Sound,
    Lost,
    Away,
    Back,
    Wait(u32),
}

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        6 => Just(Act::HoldDown),
        6 => Just(Act::HoldUp),
        1 => Just(Act::HoldUpLost),
        2 => Just(Act::Space),
        2 => Just(Act::AltDown),
        2 => Just(Act::AltUp),
        1 => Just(Act::Other),
        2 => Just(Act::Escape),
        1 => Just(Act::PasteLast),
        3 => (0u8..8).prop_map(Act::Button),
        1 => Just(Act::Silent),
        1 => Just(Act::Sound),
        1 => Just(Act::Lost),
        1 => Just(Act::Away),
        1 => Just(Act::Back),
        8 => prop_oneof![0u32..700, 0u32..5_000, Just(70_000u32), Just(1_300_000u32)].prop_map(Act::Wait),
    ]
}

struct Sim {
    m: Machine,
    t: u64,
    outside: Outside,
    answers: usize,
    /// Events on their way back to the machine, by time.
    due: BTreeMap<(u64, usize), Event>,
    hold: bool,
    alt: bool,
    /// How many times each session was ended.
    ended: HashMap<u64, u32>,
    mic: Option<u64>,
    opened: u64,
    shown: SessionState,
    delivered: Vec<u64>,
    postponed: u32,
    keys_in_use: bool,
    cancel_key: bool,
}

impl Sim {
    fn answer(&mut self, event: Event) {
        let n = self.answers;
        self.answers += 1;
        let delay = self.outside.delays[n % self.outside.delays.len()];
        if let Some(d) = delay {
            self.due.insert((self.t + u64::from(d), n), event);
        }
    }

    fn fails(&self) -> bool {
        self.outside.fail_every > 0 && self.answers % usize::from(self.outside.fail_every) == 0
    }

    fn send(&mut self, event: Event) {
        let fx = self.m.step(Now { ms: self.t, unix: self.t }, event);
        for e in fx {
            match e {
                Effect::Open { id, .. } => {
                    assert_eq!(self.mic, None, "one recording at a time");
                    assert_eq!(id, self.opened + 1, "ids are never reused");
                    self.opened = id;
                    self.mic = Some(id);
                    if self.fails() {
                        self.answer(Event::MicFailed { id, notice: notice(NoticeCode::MicMissing) });
                    } else {
                        self.answer(Event::MicOpen { id });
                    }
                }
                Effect::Stop { id } | Effect::Shelve { id } => {
                    assert_eq!(self.mic.take(), Some(id));
                    self.answer(Event::Clip { id, ms: 800 });
                }
                Effect::Discard { id } => {
                    assert_eq!(self.mic.take(), Some(id));
                    *self.ended.entry(id).or_default() += 1;
                }
                Effect::Process { tag, .. } => {
                    if self.fails() {
                        self.answer(Event::Failed { tag, notice: notice(NoticeCode::NothingHeard) });
                    } else {
                        self.answer(Event::Polishing { tag });
                        self.answer(Event::Ready { tag });
                    }
                }
                Effect::Abandon { tag, failed: true } => {
                    self.answer(Event::Failed { tag, notice: notice(NoticeCode::ModelFailed) });
                }
                Effect::Deliver { tag, how } => {
                    let held = self.m.capture.as_ref().is_some_and(Capture::holds_keys);
                    assert!(!held || how == Delivery::Keep, "no paste while our keys are down");
                    assert!(!self.delivered.contains(&tag.id), "inserted twice");
                    if self.answers % 5 == 3 && how == Delivery::Insert && self.postponed < 50 {
                        self.postponed += 1;
                        self.answer(Event::Postponed { tag });
                        continue;
                    }
                    self.delivered.push(tag.id);
                    let outcome = if how == Delivery::Keep {
                        Outcome::Kept
                    } else {
                        Outcome::Inserted { words: 1, entry_id: String::new() }
                    };
                    let after = if self.answers % 7 == 2 { vec![notice(NoticeCode::Internal)] } else { vec![] };
                    self.answer(Event::Delivered { tag, outcome, after });
                }
                Effect::Forget { id } => *self.ended.entry(id).or_default() += 1,
                Effect::Show(s) => {
                    assert_ne!(s, self.shown, "only changes are reported");
                    self.shown = s;
                }
                Effect::CheckHeld(slot) => {
                    let down = match slot {
                        Slot::Hold => self.hold,
                        _ => self.hold && self.alt,
                    };
                    if !down {
                        self.due.insert((self.t, usize::MAX - self.answers), Event::Release(slot));
                        self.answers += 1;
                    }
                }
                Effect::KeysInUse(on) => {
                    assert_ne!(on, self.keys_in_use);
                    self.keys_in_use = on;
                }
                Effect::CancelKey(on) => {
                    assert_ne!(on, self.cancel_key);
                    self.cancel_key = on;
                }
                _ => {}
            }
        }
        if let Some(id) = self.mic {
            assert!(self.m.capture.as_ref().is_some_and(|c| c.id == id), "a capture ended without an effect");
        }
        assert_eq!(self.shown, self.m.visible());
        assert_eq!(self.keys_in_use, self.m.capture.as_ref().is_some_and(Capture::holds_keys));
        if self.m.is_recording() {
            assert!(self.cancel_key, "Escape works while recording");
        }
        if self.m.is_idle() {
            assert!(!self.cancel_key, "Escape reaches apps when idle");
        }
        assert!(self.m.jobs.len() <= 2);
    }

    fn run(&mut self, ms: u64) {
        let end = self.t + ms;
        for _ in 0..100_000 {
            let due = self.due.keys().next().map(|k| k.0);
            let next = [due, self.m.deadline()].into_iter().flatten().min();
            let Some(next) = next.filter(|n| *n <= end) else {
                self.t = end;
                return;
            };
            self.t = self.t.max(next);
            if due == Some(next) {
                let (_, event) = self.due.pop_first().unwrap();
                self.send(event);
            } else {
                self.send(Event::Tick);
            }
        }
        panic!("spinning at {} with {:?}", self.t, self.m);
    }

    fn act(&mut self, act: Act) {
        let id = self.opened;
        match act {
            Act::HoldDown if !self.hold => {
                self.hold = true;
                self.send(Event::Press(Slot::Hold));
            }
            Act::HoldUp if self.hold => {
                if self.alt {
                    self.send(Event::Release(Slot::Command));
                }
                self.hold = false;
                self.send(Event::Release(Slot::Hold));
            }
            Act::HoldUpLost => self.hold = false,
            Act::Space => {
                self.send(Event::Press(Slot::HandsFree));
                self.send(Event::Release(Slot::HandsFree));
            }
            Act::AltDown if !self.alt => {
                self.alt = true;
                if self.hold {
                    self.send(Event::Press(Slot::Command));
                }
            }
            Act::AltUp if self.alt => {
                self.alt = false;
                if self.hold {
                    self.send(Event::Release(Slot::Command));
                }
            }
            Act::Other => self.send(Event::OtherKey),
            Act::Escape if self.cancel_key => self.send(Event::Press(Slot::Cancel)),
            Act::PasteLast => self.send(Event::Press(Slot::PasteLast)),
            Act::Button(n) => self.send(match n {
                0 => Event::Start(Mode::HandsFree),
                1 => Event::Start(Mode::Command),
                2 => Event::Start(Mode::Hold),
                3 => Event::Finish,
                4 => Event::Cancel,
                5 => Event::Undo,
                6 => Event::Dismiss,
                _ => Event::Say(notice(NoticeCode::MicFallback)),
            }),
            Act::Silent => {
                self.send(Event::MicSilent { id, notice: notice(NoticeCode::MicSilent) })
            }
            Act::Sound => self.send(Event::MicSound { id }),
            Act::Lost => self.send(Event::MicLost { id }),
            Act::Away => self.send(Event::Away),
            Act::Back => self.send(Event::Back),
            Act::Wait(ms) => self.run(u64::from(ms)),
            _ => {}
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 3_000, max_shrink_iters: 20_000, ..Default::default() })]

    #[test]
    fn every_path_returns_to_idle_and_no_recording_is_forgotten(
        acts in prop::collection::vec(act(), 1..60),
        delays in prop::collection::vec(prop::option::weighted(0.93, prop_oneof![0u16..30, 0u16..3_000]), 1..12),
        fail_every in 0u8..6,
        double_tap in any::<bool>(),
    ) {
        let mut s = Sim {
            m: Machine::new(double_tap),
            t: T0,
            outside: Outside { delays, fail_every },
            answers: 0,
            due: BTreeMap::new(),
            hold: false,
            alt: false,
            ended: HashMap::new(),
            mic: None,
            opened: 0,
            shown: SessionState::Idle,
            delivered: vec![],
            postponed: 0,
            keys_in_use: false,
            cancel_key: false,
        };
        for a in acts {
            s.act(a);
        }
        // Everyone goes home: keys up, and nobody touches anything.
        s.hold = false;
        s.alt = false;
        s.run(3 * 60 * 60_000);
        prop_assert!(s.m.is_idle(), "stuck in {:?}", s.m);
        prop_assert_eq!(s.m.deadline(), None, "an idle machine sleeps");
        prop_assert_eq!(s.mic, None);
        for id in 1..=s.opened {
            prop_assert_eq!(s.ended.get(&id), Some(&1), "session {} must end exactly once", id);
        }
    }
}
