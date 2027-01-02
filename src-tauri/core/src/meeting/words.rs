//! From the pieces of a recording to lines in the database.
//!
//! [`Words`] is the list of what is still to be done, for the meeting that is
//! being recorded and for earlier ones. [`start`] works it off on a thread of
//! its own and leaves the heavy part to [`Hands`].
//!
//! Recognition only ever reads files. So a piece that comes live, one that
//! waited for an hour and one from before a crash are all the same here, and
//! whatever goes wrong, the rest can be done later from the last moment that is
//! in the database.

use super::hands::{file_of, model_stopped, Hands};
use super::keep;
use super::machine::{Event, Rest};
use crate::app::Core;
use crate::model::{AppError, Ended, LineSide, MeetingLines, Missing, Side};
use crate::store::{Echo, NewLine};
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use uttered_engine::{EchoCheck, EngineError, Piece, Side as Track, SpokenLine};

/// While a dictation is recorded or recognised no new piece is begun, but not
/// for longer than this (N15).
const HOLD: u64 = 30_000;
/// "Them" has to be written down this far beyond a line of "you" before it can
/// be told whether it is an echo.
const BEYOND: u64 = 500;
/// How often a piece is tried. Before the last time the model is loaded again.
const TRIES: u32 = 3;
/// How long to wait before the database is asked again after it could not save.
const SAVE_AGAIN: Duration = Duration::from_secs(2);
/// How long to wait for the model of dictation, which goes first.
const FIRST_MODEL: Duration = Duration::from_secs(60);

pub(super) fn side(s: Track) -> Side {
    match s {
        Track::You => Side::You,
        Track::Them => Side::Them,
    }
}

/// Where the pieces of a meeting come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plan {
    /// From the tracks, or they are all here.
    Here,
    /// They are to be cut from the files.
    Needed,
    Cutting,
}

struct Job {
    note: String,
    folder: PathBuf,
    /// It is still being recorded.
    live: bool,
    ended: Option<Ended>,
    plan: Plan,
    /// Goes up when something is deleted, and no two jobs share one. Work that
    /// began before a deletion is void, also where the note records again.
    epoch: u64,
    /// The oldest first, whoever said it.
    waiting: VecDeque<(Track, Piece)>,
    current: Option<(Track, Piece)>,
    /// How far the tracks have handed out everything: you, them.
    settled: [u64; 2],
    /// Milliseconds of sound in pieces, for the progress.
    total: u64,
    done: u64,
    /// It cannot go on, and why.
    broken: Option<EngineError>,
    /// Where the echoes of deleted lines are, in case they come out as such.
    echoes: Vec<(i64, i64)>,
}

fn length(p: &Piece) -> u64 {
    p.to_ms.saturating_sub(p.from_ms).max(1)
}

impl Job {
    fn new(note: &str, folder: &Path, live: bool) -> Self {
        Self {
            note: note.into(),
            folder: folder.into(),
            live,
            ended: None,
            plan: if live { Plan::Here } else { Plan::Needed },
            epoch: 0,
            waiting: VecDeque::new(),
            current: None,
            settled: [0; 2],
            total: 0,
            done: 0,
            broken: None,
            echoes: Vec::new(),
        }
    }

    fn add(&mut self, side: Track, piece: Piece) {
        self.total += length(&piece);
        let at = self.waiting.partition_point(|(_, p)| p.from_ms <= piece.from_ms);
        self.waiting.insert(at, (side, piece));
    }

    /// Where the oldest piece begins that is not written down.
    fn oldest(&self, which: Option<Track>) -> Option<u64> {
        let all = self.current.iter().chain(&self.waiting);
        all.filter(|(s, _)| which.is_none_or(|w| w == *s)).map(|(_, p)| p.from_ms).min()
    }

    /// Everything that "them" said before this moment is written down.
    fn them_until(&self) -> u64 {
        if self.plan != Plan::Here {
            return 0;
        }
        let handed_out = if self.live { self.settled[1] } else { u64::MAX };
        handed_out.min(self.oldest(Some(Track::Them)).unwrap_or(u64::MAX))
    }

    /// Forgets all pieces. They come again from the files.
    fn plan_again(&mut self) {
        self.epoch += 1;
        self.waiting.clear();
        (self.current, self.broken) = (None, None);
        (self.plan, self.total, self.done) = (Plan::Needed, 0, 0);
    }

    fn can_judge(&self, open: &HashMap<String, u64>) -> bool {
        open.get(&self.note).is_some_and(|until| self.them_until() >= *until)
    }

    fn can_go_on(&self, open: &HashMap<String, u64>) -> bool {
        if self.can_judge(open) {
            return true;
        }
        if self.broken.is_some() {
            // The recording goes on. Afterwards it is tried again.
            return !self.live;
        }
        match self.plan {
            Plan::Cutting => false,
            Plan::Needed => true,
            Plan::Here => !self.live || !self.waiting.is_empty(),
        }
    }

    /// What is next for this meeting, if it can go on.
    fn take(&mut self, open: &HashMap<String, u64>) -> Task {
        let note = self.note.clone();
        if self.can_judge(open) {
            return Task::Judge { note };
        }
        if let Some(error) = self.broken.clone() {
            return Task::Failed { note, error };
        }
        if self.plan == Plan::Needed {
            self.plan = Plan::Cutting;
            return Task::Cut { note, folder: self.folder.clone(), epoch: self.epoch };
        }
        match self.waiting.pop_front() {
            Some((side, piece)) => {
                self.current = Some((side, piece.clone()));
                Task::Piece(PieceTask { note, folder: self.folder.clone(), side, piece, epoch: self.epoch, live: self.live })
            }
            None => Task::Complete { note, epoch: self.epoch },
        }
    }
}

/// What to do next.
#[derive(Debug)]
enum Task {
    Cut { note: String, folder: PathBuf, epoch: u64 },
    Piece(PieceTask),
    /// "Them" is far enough to tell echoes from words.
    Judge { note: String },
    Complete { note: String, epoch: u64 },
    Failed { note: String, error: EngineError },
    /// Nothing is left to do, so nobody needs the model.
    Rest,
    Quit,
}

#[derive(Debug, Clone)]
struct PieceTask {
    note: String,
    folder: PathBuf,
    side: Track,
    piece: Piece,
    epoch: u64,
    /// It was begun while the meeting was still being recorded.
    live: bool,
}

#[derive(Default)]
struct Inner {
    jobs: Vec<Job>,
    /// Somebody has been told that nothing is left to do.
    rests: bool,
    quit: bool,
    /// How many jobs there have been.
    jobs_made: u64,
    /// Notes with a job that the thread has not heard of yet.
    new: Vec<String>,
}

impl Inner {
    fn job(&mut self, note: &str) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|j| j.note == note)
    }
}

pub(crate) struct Words {
    inner: Mutex<Inner>,
    changed: Condvar,
    /// Held while lines are saved and while lines are deleted, so that a piece
    /// that is just being saved cannot bring back what was deleted. Dictation
    /// never needs it.
    saving: Mutex<()>,
    /// Since when a dictation is busy, in milliseconds after `origin`, or 0.
    busy: AtomicU64,
    origin: Instant,
}

impl Words {
    pub fn new() -> Self {
        let inner = Mutex::new(Inner { rests: true, ..Default::default() });
        Self { inner, changed: Condvar::new(), saving: Mutex::new(()), busy: AtomicU64::new(0), origin: Instant::now() }
    }

    fn change<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> T {
        let result = f(&mut self.inner.lock());
        self.changed.notify_all();
        result
    }

    fn change_job(&self, note: &str, f: impl FnOnce(&mut Job)) {
        self.change(|i| i.job(note).map(f));
    }

    fn add(&self, mut job: Job) {
        self.change(|i| {
            if i.job(&job.note).is_none() {
                i.rests = false;
                job.epoch = i.jobs_made << 32;
                i.jobs_made += 1;
                i.new.push(job.note.clone());
                i.jobs.push(job);
            }
        });
    }

    // --- from the recording ---------------------------------------------

    pub fn begin(&self, note: &str, folder: &Path) {
        self.add(Job::new(note, folder, true));
    }

    pub fn push(&self, note: &str, side: Track, piece: Piece) {
        self.change_job(note, |j| j.add(side, piece));
    }

    /// The tracks have handed out everything before these moments.
    pub fn settled(&self, note: &str, settled: [u64; 2]) {
        self.change_job(note, |j| j.settled = settled);
    }

    /// The recording is over and both files are closed. `read_again`: they do
    /// not hold what the tracks have handed out, but less or more.
    pub fn finish(&self, note: &str, ended: Ended, read_again: bool) {
        self.change_job(note, |j| {
            (j.live, j.ended) = (false, Some(ended));
            (j.total, j.done) = (j.waiting.iter().chain(&j.current).map(|(_, p)| length(p)).sum(), 0);
            if read_again || j.broken.is_some() {
                j.plan_again();
            }
        });
    }

    // --- from elsewhere --------------------------------------------------

    /// Writes down what is missing of a recording on disk.
    pub fn resume(&self, note: &str, folder: &Path, ended: Option<Ended>) {
        self.add(Job { ended, ..Job::new(note, folder, false) });
    }

    /// The meeting is deleted. Nothing of it is saved any more.
    pub fn forget(&self, note: &str) {
        let _saving = self.saving.lock();
        self.change(|i| i.jobs.retain(|j| j.note != note));
    }

    /// Runs `delete` while nothing can be saved. It says between which moments
    /// everything is gone, if it is: work that began before that is void then.
    /// What was said later is not: a recording goes on, and new pieces come in
    /// while this is busy.
    pub fn while_deleting<T>(
        &self,
        note: &str,
        delete: impl FnOnce() -> Result<(Option<(u64, u64)>, T), AppError>,
    ) -> Result<T, AppError> {
        let _saving = self.saving.lock();
        let (gone, result) = delete()?;
        if let Some((from, until)) = gone {
            self.change_job(note, |j| {
                j.epoch += 1;
                if j.plan == Plan::Cutting {
                    j.plan = Plan::Needed;
                }
                j.waiting.retain(|(_, p)| p.from_ms < from || p.to_ms > until);
            });
        }
        Ok(result)
    }

    /// Lines of "them" were deleted. Call it while nothing can be saved.
    pub fn unwanted_echoes(&self, note: &str, stretches: &[(i64, i64)]) {
        self.change_job(note, |j| j.echoes.extend(stretches));
    }

    /// A dictation is being recorded or recognised, or no longer. Never waits.
    pub fn dictation(&self, busy: bool) {
        let since = if busy { self.now().max(1) } else { 0 };
        self.busy.store(since, SeqCst);
    }

    /// Something could not be saved. Waits a moment before the next try. Holds no
    /// lock meanwhile. False if Uttered closes.
    pub fn before_saving_again(&self) -> bool {
        let end = Instant::now() + SAVE_AGAIN;
        let mut i = self.inner.lock();
        while !i.quit && !self.changed.wait_until(&mut i, end).timed_out() {}
        !i.quit
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(SeqCst) != 0
    }

    /// No line is saved or deleted as long as the guard lives.
    pub fn pause_saving(&self) -> parking_lot::MutexGuard<'_, ()> {
        self.saving.lock()
    }

    fn now(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }

    fn wait_for_dictation(&self) {
        loop {
            let since = self.busy.load(SeqCst);
            if since == 0 || self.now() >= since + HOLD || self.inner.lock().quit {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Where the oldest piece of this meeting begins that is not written down.
    pub fn oldest(&self, note: &str) -> Option<u64> {
        self.inner.lock().job(note)?.oldest(None)
    }

    pub fn has(&self, note: &str) -> bool {
        self.inner.lock().job(note).is_some()
    }

    /// Runs `f` if nothing is being recorded or written down, and nothing of
    /// the kind can begin until it is done.
    pub fn if_idle(&self, f: impl FnOnce()) {
        let i = self.inner.lock();
        if i.jobs.is_empty() {
            f();
        }
    }

    /// 0 to 1, of a meeting that is being finished.
    pub fn progress(&self, note: &str) -> Option<f64> {
        self.inner.lock().job(note).filter(|j| !j.live).map(|j| j.done as f64 / j.total.max(1) as f64)
    }

    /// The meeting that is being finished now.
    pub fn rest(&self) -> Option<Rest> {
        let i = self.inner.lock();
        let j = i.jobs.iter().find(|j| !j.live)?;
        Some(Rest { note: j.note.clone(), done: j.done as f64 / j.total.max(1) as f64, ended: j.ended })
    }

    /// Returns the folders of the recordings that were being finished.
    pub fn quit(&self) -> Vec<PathBuf> {
        self.change(|i| {
            i.quit = true;
            i.jobs.iter().filter(|j| !j.live).map(|j| j.folder.clone()).collect()
        })
    }

    // --- for the thread that works it off --------------------------------

    /// Waits for something to do. `open`: for each meeting, how far "them" has
    /// to be before its next line can be judged.
    fn next(&self, open: &HashMap<String, u64>) -> Task {
        let mut i = self.inner.lock();
        loop {
            if i.quit {
                return Task::Quit;
            }
            // The recording that runs goes first: somebody is reading it.
            let find = |live| i.jobs.iter().position(|j| j.live == live && j.can_go_on(open));
            if let Some(at) = find(true).or_else(|| find(false)) {
                return i.jobs[at].take(open);
            }
            if i.jobs.is_empty() && !i.rests {
                i.rests = true;
                return Task::Rest;
            }
            self.changed.wait(&mut i);
        }
    }

    /// The pieces that were cut from the files. Void if something was deleted
    /// meanwhile.
    fn planned(&self, note: &str, epoch: u64, pieces: Result<Vec<(Track, Piece)>, EngineError>) {
        self.change_job(note, |j| {
            if j.epoch != epoch || j.plan != Plan::Cutting {
                return;
            }
            j.plan = Plan::Here;
            match pieces {
                Ok(all) => all.into_iter().for_each(|(s, p)| j.add(s, p)),
                Err(e) => j.broken = Some(e),
            }
        });
    }

    fn is_current(&self, t: &PieceTask) -> bool {
        self.is_at(&t.note, t.epoch)
    }

    /// The job of this note is still the one that work began on, with nothing
    /// deleted from it.
    fn is_at(&self, note: &str, epoch: u64) -> bool {
        self.inner.lock().job(note).is_some_and(|j| j.epoch == epoch)
    }

    /// The piece is dealt with.
    fn done(&self, t: &PieceTask) {
        self.change_job(&t.note, |j| {
            if j.epoch == t.epoch {
                j.done += length(&t.piece);
            }
            j.current = None;
        });
    }

    /// Something was deleted while this piece was being recognised. What is
    /// left of its sound is read again.
    fn again(&self, t: &PieceTask) {
        self.change_job(&t.note, |j| {
            if let Some((side, piece)) = j.current.take() {
                j.total = j.total.saturating_sub(length(&piece));
                j.add(side, piece);
            }
        });
    }

    /// The model failed. `recording`: what failed was begun while the meeting was
    /// still being recorded.
    fn broken(&self, note: &str, recording: bool, error: EngineError) {
        self.change_job(note, |j| {
            if recording && !j.live {
                // Stop came meanwhile. After it, all is tried again (N15).
                j.plan_again();
            } else {
                (j.current, j.broken) = (None, Some(error));
            }
        });
    }

    fn them_until(&self, note: &str) -> u64 {
        self.inner.lock().job(note).map_or(0, |j| j.them_until())
    }
}

/// What the thread remembers of a meeting.
#[derive(Default)]
struct Memory {
    echo: EchoCheck,
    /// It has been proven, and the database knows.
    speakers: bool,
    /// Lines of "you" that are not judged yet, with their numbers.
    open: VecDeque<(i64, SpokenLine)>,
    /// A piece that could not be recognised, while nobody knows whether the
    /// piece or the model is to blame.
    aside: Option<PieceTask>,
    /// The last piece that gave words.
    good: Option<PieceTask>,
    /// This attempt has come further than the last one, so it is a new one.
    further: bool,
}

struct Worker {
    words: Arc<Words>,
    hands: Hands,
    memory: HashMap<String, Memory>,
    loaded: bool,
    /// Whose piece was recognised last.
    last: Option<String>,
}

/// Starts the thread.
pub(super) fn start(core: Weak<Core>, words: Arc<Words>) -> std::io::Result<()> {
    let mut w = Worker { words, hands: Hands::new()?, memory: HashMap::new(), loaded: false, last: None };
    std::thread::Builder::new().name("meeting words".into()).spawn(move || loop {
        let open = w
            .memory
            .iter()
            .filter_map(|(note, m)| Some((note.clone(), m.open.front()?.1.end_ms + BEYOND)))
            .collect();
        let task = w.words.next(&open);
        let Some(core) = core.upgrade() else { return };
        if matches!(task, Task::Quit) {
            return;
        }
        w.work(&core, task);
        core.meetings.send(Event::Finishing(w.words.rest()));
    })?;
    Ok(())
}

/// Why a piece did not become lines.
enum Trouble {
    /// Something was deleted meanwhile, or the meeting is gone.
    Void,
    Failed(EngineError),
}

impl Worker {
    fn work(&mut self, core: &Core, task: Task) {
        // A new recording into a note knows nothing of the one before it.
        let new = std::mem::take(&mut self.words.inner.lock().new);
        for note in new {
            self.memory.remove(&note);
            self.last = self.last.take().filter(|last| *last != note);
        }
        match task {
            Task::Cut { note, folder, epoch } => self.cut(core, &note, &folder, epoch),
            Task::Piece(t) => self.piece(core, &t),
            Task::Judge { note } => self.judge(core, &note),
            Task::Complete { note, epoch } => {
                // Nothing came after it that could show whose fault it was.
                if let Some(bad) = self.memory.get(&note).and_then(|m| m.aside.clone()) {
                    let works = self.works(core, &bad);
                    // That took a while. The meeting may be gone, and another one
                    // in its note by now.
                    if !self.words.is_at(&note, epoch) {
                        return;
                    }
                    if !works {
                        return self.words.broken(&note, false, model_stopped());
                    }
                    self.blame_the_piece(core, &note);
                }
                core.meeting_complete(&note);
                self.over(&note);
            }
            Task::Failed { note, error } => {
                core.meeting_failed(&note, &error);
                self.over(&note);
            }
            Task::Rest => {
                self.memory.clear();
                (self.loaded, self.last) = (false, None);
                self.hands.unload();
                self.words.if_idle(|| core.models.let_go());
            }
            Task::Quit => {}
        }
    }

    fn over(&mut self, note: &str) {
        self.memory.remove(note);
        self.words.forget(note);
    }

    fn cut(&mut self, core: &Core, note: &str, folder: &Path, epoch: u64) {
        let Some(store) = core.store() else { return self.over(note) };
        let _ = store.judge_the_rest(note);
        // A read can fail for a moment. Given up on at once, the meeting would
        // stay as it is until the next start.
        let mut read = store.meeting(note);
        for _ in 0..5 {
            if read.is_ok() || !self.words.before_saving_again() {
                break;
            }
            read = store.meeting(note);
        }
        let Ok(Some(m)) = read else { return self.over(note) };
        // What was remembered belongs to lines that are in the database now.
        let echo = if m.speakers { EchoCheck::proven_before() } else { EchoCheck::default() };
        self.memory.insert(note.into(), Memory { echo, speakers: m.speakers, ..Default::default() });
        let from = [Side::You, Side::Them].map(|s| m.done(s).max(0) as u64);
        self.words.planned(note, epoch, self.hands.cut(folder, from));
    }

    fn piece(&mut self, core: &Core, t: &PieceTask) {
        let mut error = model_stopped();
        for attempt in 1..=TRIES {
            if attempt == TRIES {
                self.loaded = false;
            }
            match self.attempt(core, t) {
                Ok(()) => {
                    self.words.done(t);
                    let m = self.memory.entry(t.note.clone()).or_default();
                    if !std::mem::replace(&mut m.further, true) {
                        keep::set_tries(&t.folder, 0);
                    }
                    self.blame_the_piece(core, &t.note);
                    core.meetings.progressed();
                    return self.judge(core, &t.note);
                }
                Err(Trouble::Void) => return self.words.again(t),
                Err(Trouble::Failed(e)) => {
                    log::warn!("meeting: a piece was not recognised: {:?}", e.kind());
                    error = e;
                    std::thread::sleep(Duration::from_millis(200 * u64::from(attempt)));
                }
            }
        }
        let m = self.memory.entry(t.note.clone()).or_default();
        // One bad piece must not stop the others. If the next one fails too, it
        // is the model.
        if self.loaded && m.aside.is_none() {
            m.aside = Some(t.clone());
            self.words.done(t);
        } else {
            m.aside = None;
            self.words.broken(&t.note, t.live, error);
        }
    }

    /// Whether the model still gives words for another piece of this meeting.
    /// Without this, one bad piece at the very end would fail the meeting again
    /// with every attempt.
    fn works(&mut self, core: &Core, bad: &PieceTask) -> bool {
        if !self.loaded && self.load(core).is_err() {
            return false;
        }
        // Not what it will say next, so nothing of this is remembered.
        self.last = None;
        let hints = Core::hints(&core.settings());
        let known = self.memory.get(&bad.note).and_then(|m| m.good.clone()).map(|t| vec![(t.side, t.piece)]);
        // After a new start nobody knows one that worked. Look from the beginning.
        let others = known.or_else(|| self.hands.cut(&bad.folder, [0, 0]).ok()).unwrap_or_default();
        let others = others.into_iter().filter(|(side, p)| (*side, p) != (bad.side, &bad.piece)).take(5);
        others.into_iter().any(|(side, p)| {
            self.words.wait_for_dictation();
            self.hands.lines(&bad.folder, side, &p, hints.clone()).is_ok_and(|lines| !lines.is_empty())
        })
    }

    /// The model works, so the piece that was put aside is what is broken. Its
    /// stretch is missing, and the meeting says so.
    fn blame_the_piece(&mut self, core: &Core, note: &str) {
        let Some(bad) = self.memory.get_mut(note).and_then(|m| m.aside.take()) else { return };
        let gap = Missing { side: side(bad.side), from_ms: bad.piece.from_ms as i64, to_ms: bad.piece.to_ms as i64, unwritten: true };
        core.save_meeting(note, |m| m.missing.push(gap));
    }

    fn attempt(&mut self, core: &Core, t: &PieceTask) -> Result<(), Trouble> {
        if !self.loaded {
            self.load(core).map_err(Trouble::Failed)?;
        }
        if self.last.as_deref() != Some(&t.note) {
            self.hands.start_over();
            self.last = Some(t.note.clone());
        }
        self.words.wait_for_dictation();
        if !self.words.is_current(t) {
            return Err(Trouble::Void);
        }
        let settings = core.settings();
        let heard = self.hands.lines(&t.folder, t.side, &t.piece, Core::hints(&settings)).map_err(Trouble::Failed)?;
        let heard = heard.into_iter().filter_map(|l| core.meeting_text(&l.text, &settings).map(|text| (l, text))).collect();
        self.save(core, t, heard)
    }

    fn save(&mut self, core: &Core, t: &PieceTask, heard: Vec<(SpokenLine, String)>) -> Result<(), Trouble> {
        let Some(store) = core.store() else { return Err(Trouble::Void) };
        let you = t.side == Track::You;
        let new: Vec<NewLine> = heard
            .iter()
            .map(|(l, text)| NewLine {
                side: if you { LineSide::You } else { LineSide::Them },
                start_ms: l.start_ms as i64,
                end_ms: l.end_ms as i64,
                text: text.clone(),
                echo: if you { Echo::Open } else { Echo::No },
            })
            .collect();
        let before = loop {
            {
                let _saving = self.words.saving.lock();
                if !self.words.is_current(t) {
                    return Err(Trouble::Void);
                }
                // A full disk is no fault of this piece, so it waits with it.
                if let Ok(before) = store.add_meeting_lines(&t.note, &new, Some((side(t.side), t.piece.to_ms as i64))) {
                    break before;
                }
            }
            if !self.words.before_saving_again() {
                return Err(Trouble::Void);
            }
        };
        let Some(before) = before else {
            // The note was deleted behind our back.
            self.over(&t.note);
            return Err(Trouble::Void);
        };
        let m = self.memory.entry(t.note.clone()).or_default();
        if !heard.is_empty() {
            m.good = Some(t.clone());
        }
        for (n, (line, _)) in (before + 1..).zip(heard) {
            if you {
                m.open.push_back((n, line));
            } else {
                m.echo.them(&line);
            }
        }
        if !new.is_empty() {
            core.meetings.show_lines(MeetingLines { note_id: t.note.clone(), after: before });
        }
        Ok(())
    }

    /// Judges the lines of "you" that "them" has caught up with.
    fn judge(&mut self, core: &Core, note: &str) {
        let (Some(store), Some(m)) = (core.store(), self.memory.get_mut(note)) else { return };
        let until = self.words.them_until(note);
        let mut judged = Vec::new();
        while m.open.front().is_some_and(|(_, l)| l.end_ms + BEYOND <= until) {
            judged.extend(m.open.pop_front().map(|(n, line)| (n, m.echo.you(&line))));
        }
        let Some((first, _)) = judged.first().copied() else { return };
        let proves = m.echo.proven() && !m.speakers;
        // Nothing may be deleted between this and what follows from it.
        let _saving = loop {
            let saving = self.words.saving.lock();
            // Both or again: without the second the first hides nothing.
            let judged = store.judge_lines(note, &judged).is_ok();
            if judged && (!proves || core.try_to_change(note, |m| m.speakers = true).is_ok()) {
                break saving;
            }
            drop(saving);
            if !self.words.before_saving_again() {
                return;
            }
        };
        let (echoes, folder) = self.words.change(|i| i.job(note).map(|j| (j.echoes.clone(), j.folder.clone()))).unwrap_or_default();
        let after = if proves {
            m.speakers = true;
            log::info!("meeting: the microphone hears the loudspeakers");
            for (from, to) in &echoes {
                keep::silence(&file_of(&folder, Track::You), *from as u64, *to as u64);
            }
            0
        } else if m.speakers {
            first - 1
        } else {
            return;
        };
        let gone = if echoes.is_empty() { Ok(None) } else { store.delete_echoes(note, &echoes) };
        let gone = gone.unwrap_or_else(|e| {
            log::error!("meeting: an echo was not deleted: {}", e.code);
            None
        });
        let after = gone.map_or(after, |before| before.min(after));
        core.meetings.show_lines(MeetingLines { note_id: note.into(), after });
    }

    fn load(&mut self, core: &Core) -> Result<(), EngineError> {
        // Dictation goes first. Whether its model loads is not our business.
        let _ = core.models.get(FIRST_MODEL);
        let started = Instant::now();
        self.hands.load(core.models.second(&core.settings())?)?;
        log::info!("meeting: the model loaded in {} ms", started.elapsed().as_millis());
        (self.loaded, self.last) = (true, None);
        Ok(())
    }
}

#[cfg(test)]
#[path = "words_tests.rs"]
mod tests;
