//! The rules of a session, as a pure function: `step(now, event) -> effects`.
//!
//! Nothing here waits, reads a clock, or touches the system, so every path can
//! be tested, including the ones that only happen when things arrive in an
//! unlucky order. Rule numbers (S1, I9, ...) refer to docs/BEHAVIOUR.md.
//!
//! There are two places a session can be:
//! - `capture`: the one being recorded. At most one.
//! - `jobs`: recorded ones on their way to the screen. At most two: the one
//!   being worked on and one waiting (S17). They finish in the order spoken.
//!
//! What the bar shows is computed from those by [`Machine::visible`]; it is
//! never stored, so it cannot get out of step.

use crate::model::{CopiedReason, Mode, Notice, NoticeAction, NoticeCode, SessionState};
use std::collections::VecDeque;

/// A press shorter than this is a tap.
pub const TAP: u64 = 300;
/// How long after a tap a second press still counts as a double tap.
pub const DOUBLE_TAP: u64 = 400;
/// A hold session younger than this turns into another mode, or is cancelled by other keys.
pub const YOUNG: u64 = 1_000;
/// Stopping hands-free this soon after starting it means "never mind" (S10).
pub const REGRET: u64 = 500;
/// A cancelled recording at least this long can be brought back (S15).
pub const WORTH_KEEPING: u64 = 500;

pub const ARMING_LIMIT: u64 = 5_000;
pub const WARN_AT: u64 = 19 * 60_000;
pub const STOP_AT: u64 = 20 * 60_000;
/// The recorder allows a slow driver or virus scanner 15 seconds.
const CLIP_LIMIT: u64 = 17_000;
const POLISH_LIMIT: u64 = 90_000;
const DELIVER_LIMIT: u64 = 12_000;
/// How long the outside gets to explain a job we gave up on.
const GIVE_UP_LIMIT: u64 = 2_000;

const SHOW_INSERTED: u64 = 1_200;
const SHOW_COPIED: u64 = 8_000;
const SHOW_CANCELLED: u64 = 4_000;
const SHOW_NOTICE: u64 = 5_000;
const SHOW_BUSY: u64 = 1_500;
/// Somebody who looks at the screen has read a message after this long.
const SEEN: u64 = 2_000;

/// Names one attempt at one session. Undo makes a second attempt, so a late
/// answer from the first can be told apart and ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tag {
    pub id: u64,
    pub attempt: u32,
}

/// The two clocks: one that never jumps, and the one people read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Now {
    pub ms: u64,
    pub unix: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    Hold,
    HandsFree,
    Command,
    PasteLast,
    Cancel,
}

/// Text that could not be put where the cursor is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    pub text: String,
    pub entry_id: String,
    pub reason: CopiedReason,
}

/// How a delivery ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Inserted { words: u32, entry_id: String },
    Copied(Copy),
    /// Saved to history only, because the screen was locked or asleep, or
    /// there is no text to show.
    Kept,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    // Keys
    Press(Slot),
    Release(Slot),
    /// A key that belongs to none of our shortcuts went down.
    OtherKey,
    // Buttons in the bar and the tray
    Start(Mode),
    Finish,
    Cancel,
    Undo,
    Dismiss,
    // The recorder
    MicOpen { id: u64 },
    MicFailed { id: u64, notice: Notice },
    /// Only zeros for a while, or sound again.
    MicSilent { id: u64, notice: Notice },
    MicSound { id: u64 },
    /// The microphone went away. What was recorded is safe.
    MicLost { id: u64 },
    /// The recording is closed and on disk.
    Clip { id: u64, ms: u64 },
    // Work on a recording
    Polishing { tag: Tag },
    Ready { tag: Tag },
    Failed { tag: Tag, notice: Notice },
    Delivered { tag: Tag, outcome: Outcome, after: Vec<Notice> },
    /// Not delivered, because our keys went down again just before. Ask again.
    Postponed { tag: Tag },
    /// Something outside a session has something to say, such as Paste last.
    Say(Notice),
    SayCopied(Copy),
    /// Lock screen, sleep or another user (S18).
    Away,
    /// The person is at the screen again.
    Back,
    /// Time passed.
    Tick,
}

/// Which way a job should end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    Insert,
    /// History only.
    Keep,
    /// Show it instead of inserting it, because the microphone went away (A3).
    Show,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Open the microphone and start recording. Answer with `MicOpen` or `MicFailed`.
    Open { id: u64, mode: Mode },
    /// The session changed mode while recording.
    Retarget { id: u64, mode: Mode },
    /// Stop and keep the recording. Answer with `Clip`.
    Stop { id: u64 },
    /// Stop because the person cancelled. Keep it in history if it is long enough. Answer with `Clip`.
    Shelve { id: u64 },
    /// Stop and delete. No answer needed.
    Discard { id: u64 },
    /// Turn the recording into text. Answer with `Ready` or `Failed`.
    Process { tag: Tag, mode: Mode },
    /// Stop working on it; the recording stays. `failed` says it took too long
    /// and wants a `Failed` answer; otherwise the person cancelled.
    Abandon { tag: Tag, failed: bool },
    /// Put the text where the cursor is. Answer with `Delivered`.
    Deliver { tag: Tag, how: Delivery },
    /// Nothing will ask for this session again.
    Forget { id: u64 },
    /// Listen for the cancel key, or stop doing so (S13).
    CancelKey(bool),
    /// Two short sounds: listening started, recording ended.
    SoundStart,
    SoundStop,
    /// A recording depends on keys that are held down, or no longer does.
    /// Nobody may press or let go of keys meanwhile.
    KeysInUse(bool),
    /// A recording started or ended, for pausing media.
    Recording(bool),
    /// Something is being recorded or turned into text, or no longer. Others
    /// leave the processor alone meanwhile.
    Busy(bool),
    PasteLast,
    /// Check that this shortcut is still held down (S19). Answer with `Release` if not.
    CheckHeld(Slot),
    Show(SessionState),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keys {
    /// The shortcut is held down.
    Down { slot: Slot, since: u64 },
    /// It was tapped; a second press may follow.
    Tapped { until: u64 },
    /// Nothing is held: hands-free, or started from a button.
    Free,
}

#[derive(Debug, Clone)]
struct Capture {
    id: u64,
    mode: Mode,
    keys: Keys,
    /// When the session was asked for.
    pressed: u64,
    /// When hands-free began, for S10.
    latched: Option<u64>,
    /// Set once audio arrives: monotonic and wall-clock start.
    live: Option<Now>,
    silent: Option<Notice>,
    warned: bool,
    sounded: bool,
    next_check: u64,
}

impl Capture {
    /// Keys of ours are down, or about to be. Pasting now would mix with them.
    fn holds_keys(&self) -> bool {
        !matches!(self.keys, Keys::Free)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Waiting for the recorder to close the file.
    Clip { deadline: u64 },
    /// Its turn has not come.
    Queued,
    Working { deadline: u64, polishing: bool },
    /// Text is ready; held back while shortcut keys are down.
    Ready,
    Delivering { deadline: u64 },
    /// We gave up and wait briefly for the reason.
    Failing { deadline: u64 },
}

impl Stage {
    fn deadline(self) -> Option<u64> {
        match self {
            Stage::Clip { deadline }
            | Stage::Working { deadline, .. }
            | Stage::Delivering { deadline }
            | Stage::Failing { deadline } => Some(deadline),
            Stage::Queued | Stage::Ready => None,
        }
    }

    /// There is no text yet.
    fn is_work(self) -> bool {
        matches!(self, Stage::Clip { .. } | Stage::Queued | Stage::Working { .. })
    }

    fn can_cancel(self) -> bool {
        !matches!(self, Stage::Delivering { .. } | Stage::Failing { .. })
    }
}

#[derive(Debug, Clone)]
struct Job {
    tag: Tag,
    mode: Mode,
    stage: Stage,
    ms: Option<u64>,
    how: Delivery,
}

#[derive(Debug, Clone)]
struct Banner {
    state: SessionState,
    until: u64,
    undo: Option<Undo>,
}

/// What Undo needs to bring a session back.
#[derive(Debug, Clone, Copy)]
struct Undo {
    tag: Tag,
    mode: Mode,
    ms: Option<u64>,
}

#[derive(Debug, Default)]
pub struct Machine {
    /// Setting `doubleTapHandsFree`.
    pub double_tap: bool,
    last_id: u64,
    capture: Option<Capture>,
    jobs: VecDeque<Job>,
    banner: Option<Banner>,
    /// Notices that wait for the current banner to end.
    after: VecDeque<Notice>,
    /// Those of [`Event::Say`]. Unlike the others they are not dropped when a
    /// session starts: each waits for its turn and a quiet moment.
    said: VecDeque<Notice>,
    /// The one of those that was shown last.
    saying: Option<Notice>,
    /// Nobody is at the screen, so there is no use in saying anything.
    away: bool,
    /// `busy` is shown on top of a running job for a moment.
    busy_until: Option<u64>,
    hold_down: bool,
    /// The hold keys that are down have already done something else, such as
    /// ending a hands-free session. What follows in the same chord (Space,
    /// Alt) must not start another session.
    spent: bool,
    cancel_key: bool,
    keys_in_use: bool,
    recording: bool,
    busy: bool,
    shown: Option<SessionState>,
}

impl Machine {
    pub fn new(double_tap: bool) -> Self {
        Self { double_tap, shown: Some(SessionState::Idle), ..Self::default() }
    }

    /// The state the interface should show.
    pub fn visible(&self) -> SessionState {
        if let Some(c) = &self.capture {
            if let Some(notice) = &c.silent {
                return SessionState::Notice(notice.clone());
            }
            return match c.live {
                None => SessionState::Arming { mode: c.mode },
                Some(start) => SessionState::Listening {
                    mode: c.mode,
                    started_at: start.unix,
                    warn_limit: c.warned,
                },
            };
        }
        if self.busy_until.is_some() {
            return SessionState::Notice(busy());
        }
        // A message the person must see stays on top of the next job's progress.
        if let Some(b) = self.banner.as_ref().filter(|b| b.is_important()) {
            return b.state.clone();
        }
        if let Some(job) = self.jobs.front() {
            return match job.stage {
                Stage::Working { polishing: true, .. } => SessionState::Polishing { mode: job.mode },
                _ => SessionState::Transcribing { mode: job.mode },
            };
        }
        self.banner.as_ref().map_or(SessionState::Idle, |b| b.state.clone())
    }

    pub fn is_recording(&self) -> bool {
        self.capture.is_some()
    }

    /// Nothing is going on and nothing is shown.
    pub fn is_idle(&self) -> bool {
        self.capture.is_none()
            && self.jobs.is_empty()
            && self.banner.is_none()
            && self.after.is_empty()
            && self.busy_until.is_none()
    }

    /// When `Tick` is next needed. `None` means not until something happens.
    pub fn deadline(&self) -> Option<u64> {
        let capture = self.capture.as_ref().into_iter().flat_map(|c| {
            let keys = match c.keys {
                Keys::Down { .. } => Some(c.next_check),
                Keys::Tapped { until } => Some(until),
                Keys::Free => None,
            };
            let limit = match c.live {
                None => c.pressed + ARMING_LIMIT,
                Some(start) if !c.warned => start.ms + WARN_AT,
                Some(start) => start.ms + STOP_AT,
            };
            keys.into_iter().chain([limit])
        });
        capture
            .chain(self.jobs.iter().filter_map(|j| j.stage.deadline()))
            .chain(self.banner.as_ref().map(|b| b.until))
            .chain(self.busy_until)
            .min()
    }

    /// Takes one event and says what has to be done.
    pub fn step(&mut self, now: Now, event: Event) -> Vec<Effect> {
        let mut fx = Vec::new();
        // Not every system says when the person is back, so a key press does too.
        if matches!(event, Event::Back | Event::Press(_) | Event::Start(_)) {
            self.away = false;
        }
        match event {
            Event::Press(slot) => self.press(now, slot, &mut fx),
            Event::Release(slot) => self.release(now, slot, &mut fx),
            Event::OtherKey => self.other_key(now, &mut fx),
            Event::Start(mode) => {
                let mode = if mode == Mode::Hold { Mode::HandsFree } else { mode };
                if self.capture.is_none() {
                    self.begin(now, mode, Keys::Free, &mut fx);
                }
            }
            Event::Finish => self.finish(now, Delivery::Insert, &mut fx),
            Event::Cancel => self.cancel(now, &mut fx),
            Event::Undo => self.undo(now, &mut fx),
            Event::Dismiss => self.dismiss(now, &mut fx),
            Event::MicOpen { id } => {
                if let Some(c) = self.capture.as_mut().filter(|c| c.id == id && c.live.is_none()) {
                    c.live = Some(now);
                    if !matches!(c.keys, Keys::Tapped { .. }) {
                        c.sounded = true;
                        fx.push(Effect::SoundStart);
                    }
                }
            }
            Event::MicFailed { id, notice } => {
                // Only while it is recorded. Later the job says itself what is wrong.
                if self.capture.as_ref().is_some_and(|c| c.id == id) {
                    self.throw_away(&mut fx);
                    self.spent = self.hold_down;
                    self.say(now, notice, &mut fx);
                }
            }
            Event::MicSilent { id, notice } => {
                if let Some(c) = self.capture.as_mut().filter(|c| c.id == id && c.live.is_some()) {
                    c.silent = Some(notice);
                }
            }
            Event::MicSound { id } => {
                if let Some(c) = self.capture.as_mut().filter(|c| c.id == id) {
                    c.silent = None;
                }
            }
            Event::MicLost { id } => {
                if self.capture.as_ref().is_some_and(|c| c.id == id) {
                    self.end_capture(now, Delivery::Show, mic_lost(), &mut fx);
                }
            }
            Event::Clip { id, ms } => {
                if let Some(job) = self.jobs.iter_mut().find(|j| j.tag.id == id) {
                    job.ms = Some(ms);
                    if matches!(job.stage, Stage::Clip { .. }) {
                        job.stage = Stage::Queued;
                    }
                } else if let Some(undo) = self.undo_of(id) {
                    undo.ms = Some(ms);
                }
            }
            Event::Polishing { tag } => {
                if let Some(job) = self.job(tag) {
                    if let Stage::Working { polishing: false, .. } = job.stage {
                        job.stage =
                            Stage::Working { deadline: now.ms + POLISH_LIMIT, polishing: true };
                    }
                }
            }
            Event::Ready { tag } => {
                if let Some(job) = self.job(tag) {
                    if let Stage::Working { .. } = job.stage {
                        job.stage = Stage::Ready;
                    }
                }
            }
            Event::Failed { tag, notice } => self.job_failed(now, tag, notice, &mut fx),
            Event::Delivered { tag, outcome, after } => {
                self.delivered(now, tag, outcome, after, &mut fx)
            }
            Event::Postponed { tag } => {
                if let Some(job) = self.job(tag) {
                    if let Stage::Delivering { .. } = job.stage {
                        job.stage = Stage::Ready;
                    }
                }
            }
            Event::Say(notice) => self.must_see(notice),
            Event::SayCopied(copy) => {
                if self.capture.is_none() {
                    self.show_banner(now, copied(copy), None, &mut fx);
                }
            }
            Event::Away => self.go_away(now, &mut fx),
            Event::Back => {}
            Event::Tick => {}
        }
        self.timers(now, &mut fx);
        // Before `advance`, whose deliveries depend on it.
        let keys_in_use = self.capture.as_ref().is_some_and(Capture::holds_keys);
        if keys_in_use != self.keys_in_use {
            self.keys_in_use = keys_in_use;
            fx.push(Effect::KeysInUse(keys_in_use));
        }
        self.advance(now, &mut fx);
        // Notices that were queued while a job ran are shown once it is over.
        if self.capture.is_none() && self.jobs.is_empty() && self.banner.is_none() {
            self.next_banner(now);
        }
        self.report(&mut fx);
        fx
    }

    // --- starting -------------------------------------------------------

    fn press(&mut self, now: Now, slot: Slot, fx: &mut Vec<Effect>) {
        match slot {
            Slot::Cancel => return self.cancel(now, fx),
            Slot::PasteLast => {
                if self.capture.is_none() {
                    fx.push(Effect::PasteLast);
                }
                return;
            }
            Slot::Hold => {
                self.hold_down = true;
                self.spent = false;
            }
            Slot::HandsFree | Slot::Command => {}
        }
        let Some(c) = &mut self.capture else {
            if self.spent {
                return;
            }
            let (mode, keys) = match slot {
                Slot::Hold => (Mode::Hold, Keys::Down { slot, since: now.ms }),
                Slot::Command => (Mode::Command, Keys::Down { slot, since: now.ms }),
                _ => (Mode::HandsFree, Keys::Free),
            };
            return self.begin(now, mode, keys, fx);
        };

        // S9: hands-free and command extend the hold keys, so the session that
        // the prefix started changes mode instead of being joined by another.
        let young = now.ms.saturating_sub(c.pressed) < YOUNG
            || c.latched.is_some_and(|t| now.ms.saturating_sub(t) < YOUNG);
        match (c.mode, c.keys, slot) {
            (Mode::Hold, Keys::Down { slot: Slot::Hold, .. }, Slot::HandsFree)
            | (Mode::Hold, Keys::Tapped { .. }, Slot::Hold | Slot::HandsFree) => {
                c.mode = Mode::HandsFree;
                c.keys = Keys::Free;
                c.latched = Some(now.ms);
                if c.live.is_some() && !c.sounded {
                    c.sounded = true;
                    fx.push(Effect::SoundStart);
                }
                fx.push(Effect::Retarget { id: c.id, mode: c.mode });
                // The second tap's own chord may still grow a Space.
                self.spent = slot == Slot::Hold;
            }
            (Mode::Hold | Mode::HandsFree, _, Slot::Command) if young => {
                c.mode = Mode::Command;
                c.keys = Keys::Down { slot, since: c.pressed };
                c.latched = None;
                c.next_check = now.ms + 1_000;
                fx.push(Effect::Retarget { id: c.id, mode: c.mode });
            }
            (Mode::HandsFree | Mode::Command, Keys::Free, Slot::Hold) => {
                self.spent = true;
                self.finish(now, Delivery::Insert, fx);
            }
            (Mode::HandsFree, Keys::Free, Slot::HandsFree)
            | (Mode::Command, Keys::Free, Slot::Command)
                if !self.spent =>
            {
                self.finish(now, Delivery::Insert, fx);
                self.spent = self.hold_down;
            }
            _ => {}
        }
    }

    fn begin(&mut self, now: Now, mode: Mode, keys: Keys, fx: &mut Vec<Effect>) {
        if self.jobs.len() >= 2 {
            self.busy_until = Some(now.ms + SHOW_BUSY);
            self.spent = self.hold_down;
            return;
        }
        // F8: a new session replaces any old message. One that has to be seen and
        // was hardly there, as at the start while the windows open, comes again.
        if let Some(Banner { state: state @ SessionState::Notice(n), until, .. }) = &self.banner {
            if self.saying.as_ref() == Some(n) && until.saturating_sub(now.ms) + SEEN > show_for(state) {
                self.said.push_front(n.clone());
            }
        }
        self.drop_banner(fx);
        self.after.clear();
        self.busy_until = None;
        self.last_id += 1;
        let id = self.last_id;
        self.capture = Some(Capture {
            id,
            mode,
            keys,
            pressed: now.ms,
            latched: matches!(keys, Keys::Free).then_some(now.ms),
            live: None,
            silent: None,
            warned: false,
            sounded: false,
            next_check: now.ms + 1_000,
        });
        fx.push(Effect::Open { id, mode });
    }

    // --- ending ---------------------------------------------------------

    fn release(&mut self, now: Now, slot: Slot, fx: &mut Vec<Effect>) {
        if slot == Slot::Hold {
            self.hold_down = false;
            self.spent = false;
        }
        let Some(c) = &mut self.capture else { return };
        let Keys::Down { slot: held, since } = c.keys else { return };
        if held != slot {
            return;
        }
        if now.ms.saturating_sub(since) >= TAP {
            // Nothing recorded after all this time: the microphone was not open yet.
            self.end_capture(now, Delivery::Insert, still_starting(), fx);
        } else if slot == Slot::Hold && self.double_tap {
            c.keys = Keys::Tapped { until: now.ms + DOUBLE_TAP };
        } else {
            self.throw_away(fx);
            self.say(now, too_short(), fx);
        }
    }

    fn other_key(&mut self, now: Now, fx: &mut Vec<Effect>) {
        let young = self.capture.as_ref().is_some_and(|c| {
            c.holds_keys() && now.ms.saturating_sub(c.pressed) < YOUNG
        });
        if young {
            self.throw_away(fx);
            self.spent = self.hold_down;
        }
    }

    /// The person is done talking.
    fn finish(&mut self, now: Now, how: Delivery, fx: &mut Vec<Effect>) {
        let regret = self
            .capture
            .as_ref()
            .is_some_and(|c| c.latched.is_some_and(|t| now.ms.saturating_sub(t) < REGRET));
        if regret {
            self.throw_away(fx);
        } else {
            self.end_capture(now, how, still_starting(), fx);
        }
    }

    /// Turns the recording into a job, or drops it if there is nothing in it yet.
    fn end_capture(&mut self, now: Now, how: Delivery, empty: Notice, fx: &mut Vec<Effect>) {
        let Some(c) = self.capture.take() else { return };
        if c.live.is_none() {
            fx.push(Effect::Discard { id: c.id });
            if how != Delivery::Keep {
                self.say(now, empty, fx);
            }
            return;
        }
        fx.push(Effect::Stop { id: c.id });
        if how != Delivery::Keep {
            fx.push(Effect::SoundStop);
        }
        self.jobs.push_back(Job {
            tag: Tag { id: c.id, attempt: 0 },
            mode: c.mode,
            stage: Stage::Clip { deadline: now.ms + CLIP_LIMIT },
            ms: None,
            how,
        });
    }

    fn throw_away(&mut self, fx: &mut Vec<Effect>) {
        if let Some(c) = self.capture.take() {
            fx.push(Effect::Discard { id: c.id });
        }
    }

    fn cancel(&mut self, now: Now, fx: &mut Vec<Effect>) {
        if let Some(c) = self.capture.take() {
            self.spent = self.hold_down;
            let ms = c.live.map_or(0, |start| now.ms.saturating_sub(start.ms));
            let undo = if ms >= WORTH_KEEPING {
                fx.push(Effect::Shelve { id: c.id });
                Some(Undo { tag: Tag { id: c.id, attempt: 0 }, mode: c.mode, ms: None })
            } else {
                fx.push(Effect::Discard { id: c.id });
                None
            };
            self.show_banner(now, SessionState::Cancelled { can_undo: undo.is_some() }, undo, fx);
        } else if self.jobs.front().is_some_and(|j| j.stage.can_cancel()) {
            let job = self.jobs.pop_front().expect("checked above");
            fx.push(Effect::Abandon { tag: job.tag, failed: false });
            let undo = Undo {
                tag: Tag { id: job.tag.id, attempt: job.tag.attempt + 1 },
                mode: job.mode,
                ms: job.ms,
            };
            self.show_banner(now, SessionState::Cancelled { can_undo: true }, Some(undo), fx);
        }
    }

    fn undo(&mut self, now: Now, fx: &mut Vec<Effect>) {
        let Some(undo) = self.banner.as_mut().and_then(|b| b.undo.take()) else { return };
        self.banner = None;
        if self.jobs.len() >= 2 {
            fx.push(Effect::Forget { id: undo.tag.id });
            self.busy_until = Some(now.ms + SHOW_BUSY);
            return;
        }
        let stage = match undo.ms {
            Some(_) => Stage::Queued,
            None => Stage::Clip { deadline: now.ms + CLIP_LIMIT },
        };
        self.jobs.push_back(Job {
            tag: undo.tag,
            mode: undo.mode,
            stage,
            ms: undo.ms,
            how: Delivery::Insert,
        });
    }

    fn dismiss(&mut self, now: Now, fx: &mut Vec<Effect>) {
        if let Some(c) = &mut self.capture {
            c.silent = None;
        } else if self.busy_until.take().is_none() {
            self.drop_banner(fx);
            self.next_banner(now);
        }
    }

    /// S18: the screen is locked or the computer sleeps. Save everything, insert nothing.
    fn go_away(&mut self, now: Now, fx: &mut Vec<Effect>) {
        self.away = true;
        self.hold_down = false;
        self.spent = false;
        match self.capture.as_ref().map(|c| c.keys) {
            Some(Keys::Tapped { .. }) => self.throw_away(fx),
            Some(_) => self.end_capture(now, Delivery::Keep, too_short(), fx),
            None => {}
        }
        for job in &mut self.jobs {
            if !matches!(job.stage, Stage::Delivering { .. }) {
                job.how = Delivery::Keep;
            }
        }
    }

    // --- jobs -----------------------------------------------------------

    fn job(&mut self, tag: Tag) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|j| j.tag == tag)
    }

    fn take_job(&mut self, tag: Tag) -> Option<Job> {
        let at = self.jobs.iter().position(|j| j.tag == tag)?;
        self.jobs.remove(at)
    }

    fn job_failed(&mut self, now: Now, tag: Tag, notice: Notice, fx: &mut Vec<Effect>) {
        // `Failed` before its turn is impossible; while delivering, only
        // `Delivered` counts.
        let expected = self.job(tag).is_some_and(|j| {
            matches!(j.stage, Stage::Working { .. } | Stage::Failing { .. })
        });
        if !expected {
            return;
        }
        let job = self.take_job(tag).expect("checked above");
        fx.push(Effect::Forget { id: tag.id });
        if job.how != Delivery::Keep {
            self.say(now, notice, fx);
        }
    }

    fn delivered(
        &mut self,
        now: Now,
        tag: Tag,
        outcome: Outcome,
        after: Vec<Notice>,
        fx: &mut Vec<Effect>,
    ) {
        let expected = self.job(tag).is_some_and(|j| {
            matches!(j.stage, Stage::Delivering { .. } | Stage::Failing { .. })
        });
        if !expected {
            return;
        }
        self.take_job(tag);
        fx.push(Effect::Forget { id: tag.id });
        match outcome {
            // Nothing to show. What went wrong is said when somebody is there.
            Outcome::Kept => return after.into_iter().for_each(|n| self.must_see(n)),
            Outcome::Inserted { words, entry_id } => {
                // Text still waiting to be copied by hand is not hidden by
                // the good news about the next one.
                let waiting = matches!(
                    self.banner,
                    Some(Banner { state: SessionState::Copied { .. }, .. })
                );
                if !waiting {
                    self.show_banner(now, SessionState::Inserted { words, entry_id }, None, fx);
                }
            }
            Outcome::Copied(copy) => self.show_banner(now, copied(copy), None, fx),
        }
        for notice in after {
            self.queue_after(notice);
        }
    }

    /// Gives the front job its next piece of work.
    fn advance(&mut self, now: Now, fx: &mut Vec<Effect>) {
        let keys_down = self.capture.as_ref().is_some_and(Capture::holds_keys);
        let Some(job) = self.jobs.front_mut() else { return };
        match job.stage {
            Stage::Queued => {
                let limit = 60_000 + job.ms.unwrap_or(0);
                job.stage = Stage::Working { deadline: now.ms + limit, polishing: false };
                fx.push(Effect::Process { tag: job.tag, mode: job.mode });
            }
            Stage::Ready if job.how == Delivery::Keep || !keys_down => {
                job.stage = Stage::Delivering { deadline: now.ms + DELIVER_LIMIT };
                fx.push(Effect::Deliver { tag: job.tag, how: job.how });
            }
            _ => {}
        }
    }

    // --- time -----------------------------------------------------------

    fn timers(&mut self, now: Now, fx: &mut Vec<Effect>) {
        self.capture_timers(now, fx);

        for job in &mut self.jobs {
            if job.stage.deadline().is_some_and(|t| t <= now.ms)
                && !matches!(job.stage, Stage::Failing { .. })
            {
                fx.push(Effect::Abandon { tag: job.tag, failed: true });
                job.stage = Stage::Failing { deadline: now.ms + GIVE_UP_LIMIT };
            }
        }
        while let Some(at) = self.jobs.iter().position(|j| {
            matches!(j.stage, Stage::Failing { deadline } if deadline <= now.ms)
        }) {
            let job = self.jobs.remove(at).expect("position is valid");
            fx.push(Effect::Forget { id: job.tag.id });
            if job.how != Delivery::Keep {
                self.say(now, gave_up(), fx);
            }
        }

        if self.busy_until.is_some_and(|t| t <= now.ms) {
            self.busy_until = None;
        }
        if self.banner.as_ref().is_some_and(|b| b.until <= now.ms) {
            self.drop_banner(fx);
            self.next_banner(now);
        }
    }

    fn capture_timers(&mut self, now: Now, fx: &mut Vec<Effect>) {
        let Some(c) = &mut self.capture else { return };
        match c.keys {
            Keys::Tapped { until } if until <= now.ms => {
                self.throw_away(fx);
                return self.say(now, too_short(), fx);
            }
            Keys::Down { slot, .. } if c.next_check <= now.ms => {
                c.next_check = now.ms + 1_000;
                fx.push(Effect::CheckHeld(slot));
            }
            _ => {}
        }
        match c.live {
            None if c.pressed + ARMING_LIMIT <= now.ms => {
                self.throw_away(fx);
                self.spent = self.hold_down;
                self.say(now, mic_stuck(), fx);
            }
            Some(start) => {
                if start.ms + STOP_AT <= now.ms {
                    // S16: what was said is inserted, never thrown away.
                    self.end_capture(now, Delivery::Insert, too_short(), fx);
                    self.spent = self.hold_down;
                } else if start.ms + WARN_AT <= now.ms {
                    c.warned = true;
                }
            }
            None => {}
        }
    }

    // --- messages -------------------------------------------------------

    fn say(&mut self, now: Now, notice: Notice, fx: &mut Vec<Effect>) {
        self.show_banner(now, SessionState::Notice(notice), None, fx);
    }

    fn show_banner(
        &mut self,
        now: Now,
        state: SessionState,
        undo: Option<Undo>,
        fx: &mut Vec<Effect>,
    ) {
        self.drop_banner(fx);
        let until = now.ms + show_for(&state);
        self.banner = Some(Banner { state, until, undo });
    }

    fn drop_banner(&mut self, fx: &mut Vec<Effect>) {
        if let Some(undo) = self.banner.take().and_then(|b| b.undo) {
            fx.push(Effect::Forget { id: undo.tag.id });
        }
    }

    fn next_banner(&mut self, now: Now) {
        let quiet = !self.away && self.capture.is_none() && self.jobs.is_empty();
        let said = || {
            self.saying = quiet.then(|| self.said.pop_front()).flatten();
            self.saying.clone()
        };
        self.banner = self.after.pop_front().or_else(said).map(|n| {
            let state = SessionState::Notice(n);
            Banner { until: now.ms + show_for(&state), state, undo: None }
        });
    }

    fn must_see(&mut self, notice: Notice) {
        let shown = matches!(&self.banner, Some(Banner { state: SessionState::Notice(n), .. }) if *n == notice);
        if !shown && !self.said.contains(&notice) {
            self.said.push_back(notice);
        }
    }

    fn queue_after(&mut self, notice: Notice) {
        if self.after.len() < 3 && !self.after.contains(&notice) {
            self.after.push_back(notice);
        }
    }

    fn undo_of(&mut self, id: u64) -> Option<&mut Undo> {
        self.banner.as_mut()?.undo.as_mut().filter(|u| u.tag.id == id)
    }

    /// Tells the outside about anything that changed.
    fn report(&mut self, fx: &mut Vec<Effect>) {
        let recording = self.capture.is_some();
        if recording != self.recording {
            self.recording = recording;
            fx.push(Effect::Recording(recording));
        }
        let busy = recording || self.jobs.iter().any(|j| j.stage.is_work());
        if busy != self.busy {
            self.busy = busy;
            fx.push(Effect::Busy(busy));
        }
        let cancel_key =
            recording || self.jobs.front().is_some_and(|j| j.stage.can_cancel());
        if cancel_key != self.cancel_key {
            self.cancel_key = cancel_key;
            fx.push(Effect::CancelKey(cancel_key));
        }
        let visible = self.visible();
        if self.shown.as_ref() != Some(&visible) {
            self.shown = Some(visible.clone());
            fx.push(Effect::Show(visible));
        }
    }
}

impl Banner {
    fn is_important(&self) -> bool {
        !matches!(self.state, SessionState::Inserted { .. })
    }
}

fn show_for(state: &SessionState) -> u64 {
    match state {
        SessionState::Inserted { .. } => SHOW_INSERTED,
        SessionState::Copied { .. } => SHOW_COPIED,
        SessionState::Cancelled { .. } => SHOW_CANCELLED,
        _ => SHOW_NOTICE,
    }
}

fn copied(copy: Copy) -> SessionState {
    SessionState::Copied { text: copy.text, entry_id: copy.entry_id, reason: copy.reason }
}

fn too_short() -> Notice {
    Notice::new(NoticeCode::TooShort, "Hold the keys down while you speak, then let go.")
}

fn still_starting() -> Notice {
    Notice::new(
        NoticeCode::TooShort,
        "The microphone was still starting, so nothing was recorded. Speak once the bar shows it is listening.",
    )
}

fn busy() -> Notice {
    Notice::new(NoticeCode::Busy, "Still working on the last two. Try again in a moment.")
}

fn mic_stuck() -> Notice {
    Notice::new(
        NoticeCode::MicBlocked,
        "The microphone did not start. Close other apps that use it, or choose another one in settings.",
    )
    .action(NoticeAction::OpenSettings)
}

fn mic_lost() -> Notice {
    Notice::new(NoticeCode::MicLost, "The microphone was unplugged before it heard anything.")
}

fn gave_up() -> Notice {
    Notice::new(
        NoticeCode::Internal,
        "That took too long, so Uttered stopped. Try again.",
    )
}

#[cfg(test)]
#[path = "machine_tests.rs"]
mod tests;
