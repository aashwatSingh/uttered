//! The rules of a recording, as a pure function: `step(now, event) -> effects`.
//!
//! Like [`crate::session::machine`], nothing here waits, reads a clock or
//! touches a device. Rule numbers (N1, N8, ...) refer to docs/MEETINGS.md.
//!
//! There is at most one recording. What is still to be written down after it
//! has ended is not the business of this machine: it only hears how far that
//! is, to show it, and a new recording can begin meanwhile (N1).

use crate::model::{Ended, MarkKind, MeetingState, MeetingWarning, Missing, Side, Talking};

const SECOND: u64 = 1_000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;

/// The warning before the longest recording is reached (N8).
pub const NEAR_LIMIT: u64 = 5 * MINUTE;
/// After this long without a voice the bar asks, and later it stops (N8).
pub const QUIET_ASK: u64 = 10 * MINUTE;
pub const QUIET_STOP: u64 = 15 * MINUTE;
/// The other program has let go of the microphone for this long (N8).
pub const CALL_GONE: u64 = 20 * SECOND;
/// Time to answer "Call over?", and how long the other side has to be silent: a
/// listener's call program may let go of the microphone in the middle of a talk.
pub const CALL_STOP: u64 = 2 * MINUTE;
/// A longer sleep ends the meeting (N9).
pub const LONG_SLEEP: u64 = 5 * MINUTE;
/// A side without any signal for this long from the start is worth a warning (N11).
pub const NO_SIGNAL: u64 = MINUTE;
/// A new headset takes over within a moment. Only then is a side lost.
pub const LOST_FOR: u64 = 3 * SECOND;
/// Nobody misses less than this.
pub const WORTH_A_GAP: u64 = SECOND;
/// A dictation shorter than this was a slip of the finger.
pub const WORTH_A_MARK: u64 = 500;

/// Both sides, 16 kHz with 16 bits.
const BYTES_A_SECOND: u64 = 2 * 2 * 16_000;
/// Free space below which a recording does not start (N7).
pub const DISK_TO_START: u64 = 1_000_000_000;
/// Free space at which it ends, so that lines and notes still fit.
pub const DISK_FULL: u64 = 300_000_000;
/// Less than half an hour of room is left.
pub const DISK_LOW: u64 = DISK_FULL + 30 * 60 * BYTES_A_SECOND;

/// The clocks: one that never jumps back and goes on during sleep, the one
/// people read, and how much is recorded, which stands still in a pause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Now {
    pub ms: u64,
    pub unix: u64,
    pub at: u64,
}

/// What a track says about itself, ten times a second.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ear {
    pub talking: bool,
    /// Where in the recording somebody last spoke.
    pub last_speech: Option<u64>,
    /// It has given a signal at some time. Not: speech.
    pub heard: bool,
}

/// How far the last words of a recording are, and why it ended.
#[derive(Debug, Clone, PartialEq)]
pub struct Rest {
    pub note: String,
    pub done: f64,
    pub ended: Option<Ended>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    // The person
    Start { note: String, max_hours: u32 },
    Pause,
    Resume,
    Stop,
    Extend,
    /// The answer to "Still recording?" and "Call over?".
    Keep,
    /// Stop it, and nothing of it is kept.
    Discard,
    /// Uttered closes.
    Quit,
    // The tracks
    Opened,
    NotOpened,
    Ears { you: Ear, them: Ear },
    /// A device went away and nothing has taken its place.
    Lost { side: Side, at: u64 },
    /// That stretch is missing, and from there on it records again.
    Gap { side: Side, from: u64, to: u64 },
    /// The sound cannot be written any more.
    NotSaved,
    /// The computer slept. The clock of the recording stands still since.
    Slept { at: u64, lasted: u64 },
    /// Both files are closed.
    Closed,
    // What goes on around it
    Disk { free: u64 },
    /// Whether another program uses a microphone.
    OthersRecord(bool),
    Dictating(bool),
    /// The words come much later than they are said.
    Behind(bool),
    /// The last words of an earlier recording are still to come, or not any more.
    Finishing(Option<Rest>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Open both tracks. Answer with `Opened` or `NotOpened`.
    Open { note: String },
    /// Close both devices, and open them again.
    Pause,
    Resume,
    /// Close both files. Nothing after `at` may stay. Answer with `Closed`.
    Close { note: String, at: u64, ended: Ended, missing: Vec<Missing> },
    /// Close both files and delete everything. Answer with `Closed`.
    Discard { note: String },
    Mark { note: String, kind: MarkKind, from: u64, to: u64 },
    /// These stretches are missing so far.
    Missing { note: String, missing: Vec<Missing> },
    /// Keep the computer awake, or no longer (N9).
    Awake(bool),
    Show(MeetingState),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Other {
    /// No other program has used a microphone, or the person wants to go on.
    Unknown,
    Recording,
    /// It let go of the microphone at this moment.
    Gone(u64),
    /// "Call over?" It does not stop before this moment.
    Asked(u64),
}

#[derive(Debug, Clone)]
struct Run {
    note: String,
    /// Wall clock.
    started: u64,
    now: Now,
    paused: bool,
    /// Where a dictation began.
    dictating: Option<u64>,
    you: Ear,
    them: Ear,
    limit: u64,
    extended: bool,
    /// Until here the quiet is fine, because the person said so.
    kept: u64,
    other: Other,
    free: Option<u64>,
    /// Since where in the recording. First "you", then "them".
    lost: [Option<u64>; 2],
    missing: Vec<Missing>,
    behind: bool,
}

#[derive(Debug, Clone, Default)]
enum Phase {
    #[default]
    Idle,
    /// `dropped`: the person stopped it before it had begun.
    Opening { note: String, max_hours: u32, dropped: bool },
    Recording(Box<Run>),
    Closing { note: String, ended: Option<Ended> },
}

#[derive(Debug, Default)]
pub struct Machine {
    phase: Phase,
    /// A dictation is being recorded, meeting or not.
    dictating: bool,
    finishing: Option<Rest>,
    awake: bool,
    shown: Option<MeetingState>,
}

fn index(side: Side) -> usize {
    match side {
        Side::You => 0,
        Side::Them => 1,
    }
}

impl Run {
    /// Since when nobody has spoken.
    fn quiet_since(&self) -> u64 {
        let spoke = |e: &Ear| if e.talking { self.now.at } else { e.last_speech.unwrap_or(0) };
        spoke(&self.you).max(spoke(&self.them)).max(self.kept)
    }

    fn is_lost(&self, side: Side) -> bool {
        self.lost[index(side)].is_some_and(|at| self.now.at >= at + LOST_FOR)
    }

    /// In how many milliseconds it ends because the call is over, if the other
    /// side stays as silent as it is. `None` while it talks.
    fn call_ends_in(&self) -> Option<u64> {
        let Other::Asked(until) = self.other else { return None };
        let silent = self.them.last_speech.map_or(u64::MAX, |spoke| self.now.at.saturating_sub(spoke));
        let left = until.saturating_sub(self.now.ms).max(CALL_STOP.saturating_sub(silent));
        (!self.them.talking).then_some(left)
    }

    /// Why it has to stop now.
    fn over(&self) -> Option<Ended> {
        if self.free.is_some_and(|f| f <= DISK_FULL) {
            return Some(Ended::DiskFull);
        }
        if self.now.at >= self.limit {
            return Some(Ended::Limit);
        }
        if self.paused {
            return None;
        }
        if self.call_ends_in() == Some(0) {
            return Some(Ended::CallOver);
        }
        (self.now.at >= self.quiet_since() + QUIET_STOP).then_some(Ended::Quiet)
    }

    /// In how many milliseconds it stops by itself, for whatever reason comes
    /// first, if that is near.
    fn ends_in(&self) -> Option<u64> {
        if self.paused {
            return None;
        }
        let quiet = self.now.at.saturating_sub(self.quiet_since());
        let quiet = (quiet >= QUIET_ASK).then(|| QUIET_STOP.saturating_sub(quiet));
        let limit = Some(self.limit.saturating_sub(self.now.at)).filter(|left| *left <= NEAR_LIMIT);
        [self.call_ends_in(), quiet, limit].into_iter().flatten().min()
    }

    /// What to tell, the most urgent first. Questions come before facts, because
    /// they run out.
    fn warning(&self) -> Option<MeetingWarning> {
        use MeetingWarning::*;
        if !self.paused {
            if matches!(self.other, Other::Asked(_)) {
                return Some(CallOver);
            }
            if self.now.at >= self.quiet_since() + QUIET_ASK {
                return Some(NobodyTalking);
            }
        }
        if self.now.at + NEAR_LIMIT >= self.limit {
            return Some(NearLimit);
        }
        if self.free.is_some_and(|f| f < DISK_LOW) {
            return Some(DiskLow);
        }
        if self.paused {
            return None;
        }
        let silent = |side| {
            let ear = if side == Side::You { &self.you } else { &self.them };
            !ear.heard && self.now.at >= NO_SIGNAL && self.lost[index(side)].is_none()
        };
        let all = [
            (self.is_lost(Side::You), YouLost),
            (self.is_lost(Side::Them), ThemLost),
            (silent(Side::You), YouSilent),
            (silent(Side::Them), ThemSilent),
            (self.behind, Behind),
        ];
        all.into_iter().find(|(is_so, _)| *is_so).map(|(_, warning)| warning)
    }

    fn state(&self) -> MeetingState {
        MeetingState::Recording {
            note_id: self.note.clone(),
            started_at: self.started,
            // Whole seconds: nobody reads more, and what did not change is not sent.
            recorded_ms: self.now.at / SECOND * SECOND,
            paused: self.paused,
            dictating: self.dictating.is_some(),
            talking: Talking { you: self.you.talking && !self.paused, them: self.them.talking && !self.paused },
            warning: self.warning(),
            ends_at: self.ends_in().map(|left| (self.now.unix + left) / SECOND * SECOND),
        }
    }

    /// What is missing in a recording that ends at `at`, with what only the end
    /// shows: a side that is still lost, and one that never gave a signal.
    fn all_missing(&self, at: u64) -> Vec<Missing> {
        let end = at as i64;
        let mut all: Vec<Missing> = self.missing.iter().filter(|m| m.from_ms < end).map(|m| Missing { to_ms: m.to_ms.min(end), ..*m }).collect();
        for (side, ear) in [(Side::You, &self.you), (Side::Them, &self.them)] {
            if !ear.heard && at >= NO_SIGNAL {
                all.retain(|m| m.side != side);
                all.push(Missing { side, from_ms: 0, to_ms: end, unwritten: false });
            } else if let Some(from) = self.lost[index(side)].filter(|from| from + WORTH_A_GAP <= at) {
                all.push(Missing { side, from_ms: from as i64, to_ms: end, unwritten: false });
            }
        }
        all.sort_by_key(|m| (m.from_ms, index(m.side)));
        all
    }

    fn mark(&self, kind: MarkKind, from: u64, to: u64) -> Effect {
        Effect::Mark { note: self.note.clone(), kind, from, to }
    }

    fn end_dictation(&mut self, at: u64, fx: &mut Vec<Effect>) {
        if let Some(from) = self.dictating.take().filter(|from| at >= from + WORTH_A_MARK) {
            fx.push(self.mark(MarkKind::Dictated, from, at));
        }
    }
}

impl Machine {
    /// The state the windows should show.
    pub fn visible(&self) -> MeetingState {
        match &self.phase {
            Phase::Opening { note, .. } => MeetingState::Starting { note_id: note.clone() },
            Phase::Recording(run) => run.state(),
            Phase::Closing { note, ended } => MeetingState::Finishing { note_id: note.clone(), done: 0.0, ended: *ended },
            Phase::Idle => match &self.finishing {
                // In steps of one in a hundred, for the same reason as above.
                Some(r) => MeetingState::Finishing {
                    note_id: r.note.clone(),
                    done: (r.done.clamp(0.0, 1.0) * 100.0).floor() / 100.0,
                    ended: r.ended,
                },
                None => MeetingState::Idle,
            },
        }
    }

    /// The note of the recording that runs, begins or is being closed.
    pub fn note(&self) -> Option<&str> {
        match &self.phase {
            Phase::Idle => None,
            Phase::Opening { note, .. } | Phase::Closing { note, .. } => Some(note),
            Phase::Recording(run) => Some(&run.note),
        }
    }

    /// Whether the one extension is still to be had.
    pub fn can_extend(&self) -> bool {
        matches!(&self.phase, Phase::Recording(run) if !run.extended)
    }

    pub fn is_recording(&self) -> bool {
        matches!(self.phase, Phase::Recording(_))
    }

    pub fn step(&mut self, now: Now, event: Event) -> Vec<Effect> {
        let mut fx = Vec::new();
        match event {
            Event::Start { note, max_hours } => {
                if matches!(self.phase, Phase::Idle) {
                    fx.push(Effect::Open { note: note.clone() });
                    self.phase = Phase::Opening { note, max_hours, dropped: false };
                }
            }
            Event::Opened => self.opened(now, &mut fx),
            Event::NotOpened => {
                if matches!(self.phase, Phase::Opening { .. }) {
                    self.phase = Phase::Idle;
                }
            }
            Event::Stop => self.end(now.at, Ended::Stopped, &mut fx),
            Event::Quit => self.end(now.at, Ended::CutOff, &mut fx),
            Event::NotSaved => self.end(now.at, Ended::DiskFull, &mut fx),
            Event::Discard => self.discard(&mut fx),
            Event::Closed => {
                if matches!(self.phase, Phase::Closing { .. }) {
                    self.phase = Phase::Idle;
                }
            }
            Event::Finishing(rest) => self.finishing = rest,
            Event::Dictating(on) => {
                self.dictating = on;
                if let Phase::Recording(run) = &mut self.phase {
                    if on {
                        run.dictating.get_or_insert(now.at);
                    } else {
                        run.end_dictation(now.at, &mut fx);
                    }
                }
            }
            // Only a running recording asks. What one has heard says nothing about
            // the next one.
            Event::OthersRecord(on) => {
                if let Phase::Recording(run) = &mut self.phase {
                    run.other = match (on, run.other) {
                        // Back again: the question has answered itself.
                        (true, _) => Other::Recording,
                        (false, Other::Recording) => Other::Gone(now.ms),
                        (false, other) => other,
                    };
                }
            }
            other => {
                if let Phase::Recording(run) = &mut self.phase {
                    if let Some(at) = running(run, now, other, &mut fx) {
                        self.end(at, Ended::Asleep, &mut fx);
                    }
                }
            }
        }
        if let Phase::Recording(run) = &mut self.phase {
            // A long time without a tick in a pause: the computer slept. The
            // clock of the recording stands still then and cannot tell.
            let slept = run.paused && now.ms > run.now.ms + LONG_SLEEP;
            run.now = now;
            if matches!(run.other, Other::Gone(since) if !run.paused && now.ms >= since + CALL_GONE) {
                run.other = Other::Asked(now.ms + CALL_STOP);
            }
            if let Some(ended) = if slept { Some(Ended::Asleep) } else { run.over() } {
                let at = now.at.min(run.limit);
                self.end(at, ended, &mut fx);
            }
        }
        self.report(&mut fx);
        fx
    }

    fn opened(&mut self, now: Now, fx: &mut Vec<Effect>) {
        self.phase = match std::mem::take(&mut self.phase) {
            Phase::Opening { note, dropped: true, .. } => {
                fx.push(Effect::Discard { note: note.clone() });
                Phase::Closing { note, ended: None }
            }
            Phase::Opening { note, max_hours, .. } => Phase::Recording(Box::new(Run {
                note,
                started: now.unix,
                now,
                paused: false,
                dictating: self.dictating.then_some(now.at),
                you: Ear::default(),
                them: Ear::default(),
                limit: u64::from(max_hours.clamp(1, 3)) * HOUR,
                extended: false,
                kept: 0,
                other: Other::Unknown,
                free: None,
                lost: [None; 2],
                missing: Vec::new(),
                behind: false,
            })),
            other => other,
        };
    }

    /// Ends the recording. Nothing after `at` belongs to it.
    fn end(&mut self, at: u64, ended: Ended, fx: &mut Vec<Effect>) {
        self.phase = match std::mem::take(&mut self.phase) {
            Phase::Recording(mut run) => {
                run.end_dictation(at, fx);
                fx.push(Effect::Close { note: run.note.clone(), at, ended, missing: run.all_missing(at) });
                Phase::Closing { note: run.note, ended: Some(ended) }
            }
            // Nothing is recorded yet, so there is nothing to keep.
            Phase::Opening { note, max_hours, .. } => Phase::Opening { note, max_hours, dropped: true },
            other => other,
        };
    }

    fn discard(&mut self, fx: &mut Vec<Effect>) {
        self.phase = match std::mem::take(&mut self.phase) {
            Phase::Recording(run) => {
                fx.push(Effect::Discard { note: run.note.clone() });
                Phase::Closing { note: run.note, ended: None }
            }
            Phase::Opening { note, max_hours, .. } => Phase::Opening { note, max_hours, dropped: true },
            other => other,
        };
    }

    /// Tells the outside about anything that changed.
    fn report(&mut self, fx: &mut Vec<Effect>) {
        // A pause may last all night, and then the computer may sleep.
        let awake = matches!(&self.phase, Phase::Recording(run) if !run.paused);
        if awake != self.awake {
            self.awake = awake;
            fx.push(Effect::Awake(awake));
        }
        let state = self.visible();
        if self.shown.as_ref().unwrap_or(&MeetingState::Idle) != &state {
            self.shown = Some(state.clone());
            fx.push(Effect::Show(state));
        }
    }
}

/// What can happen while it records. `Some`: it ended at that moment, because
/// the computer slept for long.
fn running(run: &mut Run, now: Now, event: Event, fx: &mut Vec<Effect>) -> Option<u64> {
    match event {
        Event::Pause if !run.paused => {
            run.paused = true;
            fx.push(Effect::Pause);
            fx.push(run.mark(MarkKind::Paused, now.at, now.at));
        }
        Event::Resume if run.paused => {
            run.paused = false;
            fx.push(Effect::Resume);
            // The call may have ended in the pause: ask about that from now on.
            if matches!(run.other, Other::Gone(_) | Other::Asked(_)) {
                run.other = Other::Gone(now.ms);
            }
        }
        Event::Extend if !run.extended => {
            run.extended = true;
            run.limit += HOUR;
        }
        Event::Keep => {
            run.kept = now.at;
            if matches!(run.other, Other::Gone(_) | Other::Asked(_)) {
                run.other = Other::Unknown;
            }
        }
        Event::Ears { you, them } => {
            // A track that was opened again may have forgotten.
            let add = |old: Ear, new: Ear| Ear {
                talking: new.talking,
                last_speech: new.last_speech.max(old.last_speech),
                heard: old.heard || new.heard,
            };
            (run.you, run.them) = (add(run.you, you), add(run.them, them));
        }
        Event::Lost { side, at } => {
            run.lost[index(side)].get_or_insert(at);
        }
        Event::Gap { side, from, to } => {
            run.lost[index(side)] = None;
            if to >= from + WORTH_A_GAP {
                run.missing.push(Missing { side, from_ms: from as i64, to_ms: to as i64, unwritten: false });
                fx.push(run.mark(MarkKind::Device, from, to));
                fx.push(Effect::Missing { note: run.note.clone(), missing: run.missing.clone() });
            }
        }
        Event::Slept { at, lasted } => {
            if lasted > LONG_SLEEP {
                return Some(at);
            }
            if !run.paused {
                // How long it slept, though none of that is in the recording.
                fx.push(run.mark(MarkKind::Asleep, at, at + lasted));
                fx.push(Effect::Resume);
            }
            // Nobody could answer while it slept.
            if let Other::Gone(t) | Other::Asked(t) = &mut run.other {
                *t += lasted;
            }
        }
        Event::Disk { free } => run.free = Some(free),
        Event::Behind(on) => run.behind = on,
        _ => {}
    }
    None
}

#[cfg(test)]
#[path = "machine_tests.rs"]
mod tests;
