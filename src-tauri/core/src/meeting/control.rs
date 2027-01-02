//! The thread around the [`Machine`]: it owns the tracks, asks them how they
//! are, and carries out what the machine says.
//!
//! What can take long or hang, such as a sound device or another program, has a
//! thread of its own and answers with a message. Pieces do not come through
//! here: they go from the track straight to [`Words`], so that nothing can hold
//! them up.

use super::hands::file_of;
use super::keep;
use super::machine::{Ear, Effect, Event, Machine, Now};
use super::words::{side, Words};
use super::Pretend;
use crate::app::Core;
use crate::model::*;
use crate::session::runner::unix_ms;
use crate::store::{Echo, NewLine};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use uttered_engine::{
    free_space, Blanker, MeetingClock, Side as Which, Track, TrackConfig, TrackEvent, TrackEvents, TrackSource, WallClock,
};

/// How often the meters move while a meeting is recorded.
const LOOK: Duration = Duration::from_millis(100);
/// The words are so far behind what is said that it is worth a warning.
const BEHIND: u64 = 120_000;
/// How often to ask whether another program records, and how full the disk is.
const ASK_OTHERS: Duration = Duration::from_secs(2);
const ASK_DISK: Duration = Duration::from_secs(5);

type Reply<T> = Sender<T>;

pub(super) enum Message {
    Event(Event),
    /// Start a recording, and say when it runs or why it does not.
    Start { note: String, folder: PathBuf, max_hours: u32, reply: Reply<Result<()>> },
    Opened(Result<Tracks>),
    Closed,
    /// Ask for the one extension.
    Extend(Reply<bool>),
    /// Stop this meeting and keep nothing, if it is the one that runs. Answers
    /// when its files are closed.
    Drop { note: String, reply: Reply<()> },
    Where { note: String, reply: Reply<Place> },
    Quit(Reply<()>),
}

/// What the recording of a meeting is doing.
pub(super) enum Place {
    /// It runs, and is here.
    At(u64),
    /// It opens or closes its files.
    Busy,
    Over,
}

/// Both tracks of a recording.
pub(super) struct Tracks {
    clock: MeetingClock,
    you: Track,
    them: Track,
    folder: PathBuf,
}

impl Tracks {
    /// Opens both, each on a thread of its own. Fails if one does, and then
    /// leaves nothing behind.
    fn open(to: &Sender<Message>, words: &Arc<Words>, note: &str, folder: &Path, blank: Blanker, sources: Sources) -> Result<Self> {
        let clock = MeetingClock::at_speed(sources.speed);
        let events = |which: Which| -> TrackEvents {
            let (to, words, note) = (to.clone(), words.clone(), note.to_string());
            Arc::new(move |e| {
                let event = match e {
                    TrackEvent::Piece(piece) => return words.push(&note, which, piece),
                    TrackEvent::Lost { at_ms, error } => {
                        log::warn!("meeting: {which:?} was lost: {:?}", error.kind());
                        Event::Lost { side: side(which), at: at_ms }
                    }
                    TrackEvent::Gap { from_ms, to_ms } => Event::Gap { side: side(which), from: from_ms, to: to_ms },
                    TrackEvent::NotSaved(error) => {
                        log::error!("meeting: {which:?} is not saved: {:?}", error.kind());
                        Event::NotSaved
                    }
                };
                let _ = to.send(Message::Event(event));
            })
        };
        let start = |which, source, blank| {
            let config = TrackConfig { blank, ..TrackConfig::new(file_of(folder, which)) };
            Track::start(source, &clock, config, events(which))
        };
        let (you, them) = std::thread::scope(|s| {
            let you = s.spawn(|| start(Which::You, sources.you, Some(blank)));
            let them = start(Which::Them, sources.them, None);
            (you.join(), them)
        });
        let you = you.map_err(|_| AppError::new("internal", "The recording could not start. Try again."))?;
        match (you, them) {
            (Ok(you), Ok(them)) => Ok(Self { clock, you, them, folder: folder.into() }),
            (Err(e), other) | (other, Err(e)) => {
                if let Ok(track) = other {
                    let _ = track.stop();
                }
                log::warn!("meeting: did not start: {:?}", e.kind());
                Err(e.into())
            }
        }
    }

    /// Closes both files. Returns how long the longer one is, and whether a
    /// track ended without handing out all that it had written.
    fn close(self) -> (u64, bool) {
        let (you, them) = std::thread::scope(|s| {
            let you = s.spawn(|| self.you.stop());
            (you.join().ok(), self.them.stop())
        });
        let ends = [you, Some(them)];
        let short = ends.iter().any(|end| !matches!(end, Some(Ok(end)) if !end.cut_short));
        let ends = ends.into_iter().flatten().filter_map(|end| match end {
            Ok(end) => {
                if end.missed > Duration::ZERO {
                    log::warn!("meeting: {} ms of sound were missed", end.missed.as_millis());
                }
                Some(end.duration_ms)
            }
            Err(e) => {
                log::error!("meeting: a file could not be closed: {:?}", e.kind());
                None
            }
        });
        (ends.max().unwrap_or(0), short)
    }
}

/// What the two tracks record.
struct Sources {
    you: TrackSource,
    them: TrackSource,
    speed: f64,
}

pub(super) struct Control {
    core: Weak<Core>,
    words: Arc<Words>,
    blank: Blanker,
    to: Sender<Message>,
    /// Something is or is about to be recorded, for those who make sounds.
    recording: Arc<AtomicBool>,
    machine: Machine,
    /// Goes on while the computer sleeps, also in a pause.
    origin: WallClock,
    tracks: Option<Tracks>,
    folder: PathBuf,
    /// Who waits for the start.
    starting: Option<Reply<Result<()>>>,
    /// Who waits until the files are closed.
    closing: Vec<Reply<()>>,
    /// Ends the threads that look around during a recording.
    around: Arc<AtomicBool>,
}

impl Control {
    pub fn new(core: Weak<Core>, words: Arc<Words>, blank: Blanker, to: Sender<Message>, recording: Arc<AtomicBool>) -> Self {
        Self {
            core,
            words,
            blank,
            to,
            recording,
            machine: Machine::default(),
            origin: WallClock::start(),
            tracks: None,
            folder: PathBuf::new(),
            starting: None,
            closing: Vec::new(),
            around: Arc::default(),
        }
    }

    pub fn run(mut self, rx: &Receiver<Message>) {
        loop {
            let message = if self.machine.is_recording() {
                rx.recv_timeout(LOOK)
            } else {
                rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            let Some(core) = self.core.upgrade() else { return };
            match message {
                Ok(m) => self.message(&core, m),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.look(&core);
        }
    }

    fn now(&self) -> Now {
        Now {
            ms: self.origin.passed().as_millis() as u64,
            unix: unix_ms(),
            at: self.tracks.as_ref().map_or(0, |t| t.clock.now_ms()),
        }
    }

    fn message(&mut self, core: &Arc<Core>, m: Message) {
        match m {
            Message::Event(e) => self.step(core, e),
            Message::Start { note, folder, max_hours, reply } => {
                if self.machine.note().is_some() {
                    let _ = reply.send(Err(busy()));
                    return;
                }
                (self.folder, self.starting) = (folder, Some(reply));
                self.step(core, Event::Start { note, max_hours });
            }
            Message::Opened(Ok(tracks)) => {
                self.tracks = Some(tracks);
                self.step(core, Event::Opened);
                if self.machine.is_recording() {
                    self.look_around();
                }
                self.started(if self.machine.is_recording() { Ok(()) } else { Err(stopped_early()) });
            }
            Message::Opened(Err(e)) => {
                self.recording.store(false, SeqCst);
                core.meetings.scribe.look();
                self.step(core, Event::NotOpened);
                self.started(Err(e));
                self.closed();
            }
            Message::Closed => {
                self.recording.store(false, SeqCst);
                // What waits to be written has waited for this.
                core.meetings.scribe.look();
                self.step(core, Event::Closed);
                self.closed();
            }
            Message::Extend(reply) => {
                let can = self.machine.can_extend();
                self.step(core, Event::Extend);
                let _ = reply.send(can);
            }
            Message::Drop { note, reply } => {
                if self.machine.note() != Some(&note) {
                    let _ = reply.send(());
                    return;
                }
                self.closing.push(reply);
                self.step(core, Event::Discard);
            }
            Message::Where { note, reply } => {
                let _ = reply.send(match &self.tracks {
                    _ if self.machine.note() != Some(&note) => Place::Over,
                    Some(t) => Place::At(t.clock.now_ms()),
                    None => Place::Busy,
                });
            }
            Message::Quit(reply) => {
                if self.machine.note().is_none() {
                    let _ = reply.send(());
                    return;
                }
                self.closing.push(reply);
                self.step(core, Event::Quit);
            }
        }
    }

    fn started(&mut self, how: Result<()>) {
        if let Some(reply) = self.starting.take() {
            let _ = reply.send(how);
        }
    }

    fn closed(&mut self) {
        self.around.store(false, SeqCst);
        for reply in self.closing.drain(..) {
            let _ = reply.send(());
        }
    }

    /// Asks the tracks how they are.
    fn look(&mut self, core: &Arc<Core>) {
        let Some(t) = self.tracks.as_ref().filter(|_| self.machine.is_recording()) else { return };
        let (you, them) = (t.you.status(), t.them.status());
        let slept = t.clock.take_sleep();
        let note = self.machine.note().unwrap_or_default();
        self.words.settled(note, [you.settled_ms, them.settled_ms]);
        let behind = self.words.oldest(note).is_some_and(|from| t.clock.now_ms() > from + BEHIND);
        core.meetings.show_level(MeetingLevel { you: you.level, them: them.level });
        if let Some(s) = slept {
            let lasted = s.lasted.as_millis() as u64;
            log::info!("meeting: the computer slept for {lasted} ms");
            self.step(core, Event::Slept { at: s.at_ms, lasted });
        }
        let ear = |s: uttered_engine::TrackStatus| Ear { talking: s.talking, last_speech: s.last_speech_ms, heard: s.heard };
        self.step(core, Event::Ears { you: ear(you), them: ear(them) });
        self.step(core, Event::Behind(behind));
    }

    /// Looks every now and then whether a call goes on and how full the disk
    /// is. Each question has its own thread, because each could hang.
    fn look_around(&mut self) {
        let on = Arc::new(AtomicBool::new(true));
        self.around = on.clone();
        let repeat = |name: &str, every: Duration, ask: Box<dyn Fn() -> Option<Event> + Send>| {
            let (on, to) = (on.clone(), self.to.clone());
            let ask = move || loop {
                if let Some(e) = ask() {
                    let _ = to.send(Message::Event(e));
                }
                let end = Instant::now() + every;
                while Instant::now() < end {
                    if !on.load(SeqCst) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            };
            if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(ask) {
                log::error!("meeting: could not start a thread: {e}");
            }
        };
        repeat("meeting call", ASK_OTHERS, Box::new(|| crate::call::others_recording().ok().map(Event::OthersRecord)));
        let folder = self.folder.clone();
        repeat("meeting disk", ASK_DISK, Box::new(move || free_space(&folder).ok().map(|free| Event::Disk { free })));
    }

    fn step(&mut self, core: &Arc<Core>, e: Event) {
        for effect in self.machine.step(self.now(), e) {
            self.run_effect(core, effect);
        }
    }

    fn run_effect(&mut self, core: &Arc<Core>, effect: Effect) {
        match effect {
            Effect::Open { note } => self.open(core, note),
            Effect::Pause => {
                if let Some(t) = &self.tracks {
                    t.clock.pause();
                }
            }
            Effect::Resume => {
                if let Some(t) = &self.tracks {
                    t.clock.resume();
                }
            }
            Effect::Close { note, at, ended, missing } => self.close(core, note, at, ended, missing),
            Effect::Discard { note } => {
                let (tracks, to, core) = (self.tracks.take(), self.to.clone(), core.clone());
                self.aside(move || {
                    // Whoever asked for it deletes the rest, and hears if that fails.
                    core.meetings.words.forget(&note);
                    if let Some(t) = tracks {
                        t.close();
                    }
                    let _ = to.send(Message::Closed);
                });
            }
            Effect::Mark { note, kind, from, to } => core.mark_meeting(&note, kind, from as i64, to as i64),
            Effect::Missing { note, missing } => {
                core.change_meeting(&note, |m| m.missing = merged(&m.missing, missing));
            }
            Effect::Awake(on) => keep_awake(on),
            Effect::Show(state) => core.meetings.show(state),
        }
    }

    fn open(&mut self, core: &Arc<Core>, note: String) {
        self.recording.store(true, SeqCst);
        let sources = match core.meetings.pretend() {
            Some(Pretend { you, them, speed }) => {
                Sources { you: TrackSource::File { path: you }, them: TrackSource::File { path: them }, speed }
            }
            None => Sources {
                you: TrackSource::Microphone { device: core.settings().microphone_id },
                them: TrackSource::ComputerSound,
                speed: 1.0,
            },
        };
        self.words.begin(&note, &self.folder);
        let (to, words, folder, blank) = (self.to.clone(), self.words.clone(), self.folder.clone(), self.blank.clone());
        self.aside(move || {
            let opened = Tracks::open(&to, &words, &note, &folder, blank, sources);
            if opened.is_err() {
                words.forget(&note);
            }
            let _ = to.send(Message::Opened(opened));
        });
    }

    fn close(&mut self, core: &Arc<Core>, note: String, at: u64, ended: Ended, missing: Vec<Missing>) {
        let Some(tracks) = self.tracks.take() else { return };
        let (to, core) = (self.to.clone(), core.clone());
        self.aside(move || {
            let folder = tracks.folder.clone();
            let (length, short) = tracks.close();
            // After a long sleep a moment from after waking may be in there.
            let cut = ended == Ended::Asleep && length > at;
            if cut {
                for which in [Which::You, Which::Them] {
                    keep::cut_off(&file_of(&folder, which), at);
                }
            }
            let duration = if cut { at } else { length };
            log::info!("meeting: ended after {duration} ms: {ended:?}");
            core.save_meeting(&note, |m| {
                m.duration_ms = duration as i64;
                (m.ended, m.status, m.missing) = (Some(ended), MeetingStatus::Transcribing, merged(&m.missing, missing.clone()));
            });
            // Also after a write error in the last moment, when the recording had
            // ended by Stop already.
            core.meetings.words.finish(&note, ended, cut || short);
            core.meetings.send(Event::Finishing(core.meetings.words.rest()));
            let _ = to.send(Message::Closed);
        });
    }

    /// On a thread of its own, or here if there can be none.
    fn aside(&self, f: impl FnOnce() + Send + 'static) {
        let work = Arc::new(parking_lot::Mutex::new(Some(f)));
        let theirs = work.clone();
        let run = move || {
            if let Some(f) = theirs.lock().take() {
                f();
            }
        };
        if std::thread::Builder::new().name("meeting files".into()).spawn(run).is_err() {
            if let Some(f) = work.lock().take() {
                f();
            }
        }
    }
}

/// What the tracks say is missing, and what could not be recognised.
fn merged(known: &[Missing], from_tracks: Vec<Missing>) -> Vec<Missing> {
    let mut all = from_tracks;
    all.extend(known.iter().filter(|m| !all.contains(m)).copied().collect::<Vec<_>>());
    all.sort_by_key(|m| m.from_ms);
    all
}

fn stopped_early() -> AppError {
    AppError::new("cancelled", "The recording was stopped before it began.")
}

pub(super) fn busy() -> AppError {
    AppError::new("meetingBusy", "A meeting is being recorded already. Stop it first.")
}

/// Keeps the computer from falling asleep by itself while this thread lives.
/// Always called from the same thread, as Windows wants it.
fn keep_awake(on: bool) {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
        let state = if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS };
        // SAFETY: takes flags and returns the ones from before.
        if unsafe { SetThreadExecutionState(state) }.0 == 0 {
            log::warn!("meeting: the computer may fall asleep");
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = on;
}

impl Core {
    pub(super) fn mark_meeting(&self, note: &str, kind: MarkKind, from: i64, to: i64) {
        let Some(store) = self.store() else { return };
        let text = serde_json::to_value(kind).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
        let mark = NewLine { side: LineSide::Mark, start_ms: from, end_ms: to, text, echo: Echo::No };
        match store.add_meeting_lines(note, &[mark], None) {
            Ok(Some(after)) => self.meetings.show_lines(MeetingLines { note_id: note.into(), after }),
            Ok(None) => {}
            Err(e) => log::error!("meeting: a mark was not saved: {}", e.code),
        }
    }
}
