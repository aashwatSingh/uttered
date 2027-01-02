//! When the notes of a meeting are written, and what becomes of them.
//!
//! [`crate::writing`] does the writing, in a program of its own. This is the
//! thread that decides whose turn it is: one meeting at a time, never while
//! something is being recorded, and standing still during a dictation (N24).
//! What is to be written has the status "waiting" in the database, so a crash
//! or a new start changes nothing about it.

use crate::app::Core;
use crate::model::{LineSide, MeetingStatus, Written, WrittenItem};
use crate::store::{Store, Stored};
use crate::writing::{self, WriteError};
use parking_lot::{Condvar, Mutex};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// How long to leave it alone when the database cannot save.
const LATER: Duration = Duration::from_secs(5);
/// How often to look whether a dictation or a recording has begun.
const LOOK: Duration = Duration::from_millis(50);

/// Notes that are being written. The real one is [`writing::Writing`].
#[doc(hidden)]
pub trait Pen: Send + Sync {
    fn pause(&self);
    fn resume(&self);
    /// `wait` returns soon after.
    fn cancel(&self);
    fn wait(&self) -> Result<writing::Written, WriteError>;
}

impl Pen for writing::Writing {
    fn pause(&self) {
        self.pause();
    }
    fn resume(&self) {
        self.resume();
    }
    fn cancel(&self) {
        self.cancel();
    }
    fn wait(&self) -> Result<writing::Written, WriteError> {
        self.wait()
    }
}

/// Begins to write these lines, and hears how far it is.
#[doc(hidden)]
pub type Begin = dyn Fn(&[writing::Line], Box<dyn Fn(f32) + Send>) -> Arc<dyn Pen> + Send + Sync;

/// What can write: its name, and how to begin.
pub(super) type Writer = (String, Arc<Begin>);

struct Now {
    note: String,
    /// `None` until it begins to write.
    pen: Option<Arc<dyn Pen>>,
    done: f32,
    /// The person has stopped it.
    stopped: bool,
    /// The model is done with. What is left is to save what it wrote.
    written: bool,
}

impl Now {
    fn cancel(&self) {
        if let Some(pen) = &self.pen {
            pen.cancel();
        }
    }
}

#[derive(Default)]
struct Inner {
    now: Option<Now>,
    /// Somebody has something to write, or there is room for it now.
    look: bool,
    quit: bool,
}

#[derive(Default)]
pub(crate) struct Scribe {
    inner: Mutex<Inner>,
    changed: Condvar,
}

impl Scribe {
    /// There may be something to do.
    pub fn look(&self) {
        self.inner.lock().look = true;
        self.changed.notify_all();
    }

    pub fn quit(&self) {
        let mut i = self.inner.lock();
        i.quit = true;
        if let Some(now) = &i.now {
            now.cancel();
        }
        self.changed.notify_all();
    }

    pub fn progress(&self, note: &str) -> Option<f64> {
        self.inner.lock().now.as_ref().filter(|n| n.note == note).map(|n| n.done.into())
    }

    /// Stops what is written for this meeting. Returns whether anything was.
    pub fn stop(&self, note: &str) -> bool {
        let mut i = self.inner.lock();
        let Some(now) = i.now.as_mut().filter(|n| n.note == note) else { return false };
        now.stopped = true;
        now.cancel();
        true
    }

    /// Its lines have changed, so what is written for it is out of date.
    pub fn outdated(&self, note: &str) {
        if let Some(now) = self.inner.lock().now.as_ref().filter(|n| n.note == note) {
            now.cancel();
        }
    }

    /// Runs `f` while no model is at work, and stops the one that is. Its
    /// meeting comes back to the queue. Notes that wait to be saved are not
    /// waited for: on a full disk, deleting a model is what makes room.
    pub fn let_go<T>(&self, f: impl FnOnce() -> T) -> T {
        let mut i = self.inner.lock();
        while let Some(now) = i.now.as_ref().filter(|n| !n.written) {
            now.cancel();
            self.changed.wait_for(&mut i, LOOK);
        }
        f()
    }

    /// Waits until there may be something to do, or for so long. False if
    /// Uttered closes.
    fn wait(&self, at_most: Option<Duration>) -> bool {
        let end = at_most.map(|t| Instant::now() + t);
        let mut i = self.inner.lock();
        while !i.look && !i.quit {
            match end {
                Some(end) if self.changed.wait_until(&mut i, end).timed_out() => break,
                Some(_) => {}
                None => self.changed.wait(&mut i),
            }
        }
        i.look = false;
        !i.quit
    }

    fn over(&self) -> Option<Now> {
        let now = self.inner.lock().now.take();
        self.changed.notify_all();
        now
    }
}

pub(super) fn start(core: Weak<Core>) -> std::io::Result<()> {
    std::thread::Builder::new().name("meeting writing".into()).spawn(move || {
        let mut later = None;
        loop {
            let Some(core) = core.upgrade() else { return };
            if !core.meetings.scribe.wait(later.take()) {
                return;
            }
            while let Some(m) = next(&core) {
                if !write(&core, &m) {
                    later = Some(LATER);
                    break;
                }
            }
        }
    })?;
    Ok(())
}

/// The meeting that has waited longest, unless something is being recorded.
fn next(core: &Core) -> Option<Stored> {
    if core.meetings.is_recording() || core.meetings.scribe.inner.lock().quit {
        return None;
    }
    let all = core.store()?.meetings().ok()?;
    // One that is being written according to the database is not: this is the
    // only thread that writes, so its end could not be saved.
    let waits = |m: &Stored| matches!(m.status, MeetingStatus::Waiting | MeetingStatus::Writing);
    all.into_iter().filter(waits).min_by_key(|m| m.started_at)
}

/// What the model gets: neither marks nor echoes.
fn lines(store: &Store, note: &str) -> Option<Vec<writing::Line>> {
    let side = |s| match s {
        LineSide::You => Some(writing::Side::You),
        LineSide::Them => Some(writing::Side::Them),
        LineSide::Mark => None,
    };
    let mut all: Vec<writing::Line> = store
        .meeting_lines(note, 0)
        .ok()?
        .into_iter()
        .filter(|l| !l.echo)
        .filter_map(|l| Some(writing::Line { n: l.n, side: side(l.side)?, start_ms: l.start_ms, end_ms: l.end_ms, text: l.text }))
        .collect();
    all.sort_by_key(|l| (l.start_ms, l.n));
    Some(all)
}

fn converted(w: writing::Written) -> Written {
    let items = |all: Vec<writing::Item>| {
        all.into_iter().map(|i| WrittenItem { text: i.text, owner: i.owner, due: i.due, from: i.from }).collect()
    };
    Written { summary: w.summary, decisions: items(w.decisions), actions: items(w.actions), questions: items(w.questions) }
}

/// Writes the notes of one meeting. False if the database could not save.
fn write(core: &Arc<Core>, m: &Stored) -> bool {
    let note = m.note_id.as_str();
    let scribe = &core.meetings.scribe;
    let given = core.store().and_then(|s| lines(s, note)).unwrap_or_default();
    // Without a model, which was deleted meanwhile, or without a word.
    let (Some((name, begin)), false) = (core.meeting_writer(), given.is_empty()) else {
        let ready = |m: &mut Stored| {
            if matches!(m.status, MeetingStatus::Waiting | MeetingStatus::Writing) {
                m.status = MeetingStatus::Ready;
            }
        };
        return core.try_to_change(note, ready).is_ok();
    };
    scribe.inner.lock().now = Some(Now { note: note.into(), pen: None, done: 0.0, stopped: false, written: false });
    // First of all it has to be saved that it begins. A model takes gigabytes
    // and is not started for nothing.
    let begun = core.try_to_change(note, |m| {
        if matches!(m.status, MeetingStatus::Waiting | MeetingStatus::Writing) {
            (m.status, m.error) = (MeetingStatus::Writing, None);
        }
    });
    if !matches!(&begun, Ok(Some(m)) if m.status == MeetingStatus::Writing) {
        scribe.over();
        return begun.is_ok();
    }
    let (heard, id) = (Arc::downgrade(core), note.to_string());
    let pen = begin(
        &given,
        Box::new(move |done| {
            let Some(core) = heard.upgrade() else { return };
            if let Some(now) = core.meetings.scribe.inner.lock().now.as_mut().filter(|n| n.note == id) {
                now.done = done;
            }
            core.meetings.show_changed();
        }),
    );
    {
        let mut i = scribe.inner.lock();
        let quit = i.quit;
        if let Some(now) = &mut i.now {
            now.pen = Some(pen.clone());
            // Stopped while it was about to begin.
            if now.stopped || quit {
                pen.cancel();
            }
        }
    }
    let result = wait(core, &*pen);
    if let Some(now) = &mut scribe.inner.lock().now {
        now.written = true;
    }
    let stopped = || scribe.inner.lock().now.as_ref().is_some_and(|n| n.stopped);
    let saved = loop {
        {
            // While a line is being deleted nothing is saved, and the other way round.
            let _saving = core.meetings.words.pause_saving();
            let same = core.store().and_then(|s| lines(s, note)).is_some_and(|now| now == given);
            let (result, stopped) = (result.clone(), stopped());
            if core.try_to_change(note, |m2| settle(m2, m, result, same, stopped, &name)).is_ok() {
                break true;
            }
        }
        // What it has written took minutes, so it is not given up easily.
        if !core.meetings.words.before_saving_again() {
            break false;
        }
    };
    scribe.over();
    saved
}

/// Lets it write, except while the person dictates, and ends it when a
/// recording begins or Uttered closes.
fn wait(core: &Core, pen: &dyn Pen) -> Result<writing::Written, WriteError> {
    let over = Mutex::new(false);
    let ended = Condvar::new();
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut over = over.lock();
            while !*over {
                if core.meetings.is_recording() || core.meetings.scribe.inner.lock().quit {
                    pen.cancel();
                } else if core.meetings.words.is_busy() {
                    pen.pause();
                } else {
                    pen.resume();
                }
                ended.wait_for(&mut over, LOOK);
            }
        });
        let result = pen.wait();
        *over.lock() = true;
        ended.notify_all();
        result
    })
}

/// What becomes of a meeting after writing (N23). `before`: as it was when that
/// began. `same`: its lines are still those that were written from.
fn settle(m: &mut Stored, before: &Stored, result: Result<writing::Written, WriteError>, same: bool, stopped: bool, name: &str) {
    if m.status != MeetingStatus::Writing {
        return;
    }
    (m.status, m.error) = (MeetingStatus::Ready, None);
    match result {
        _ if stopped => {}
        // Something was deleted, and it may be in there.
        _ if !same => m.status = MeetingStatus::Waiting,
        // Almost nothing was said. That is no reason to take a good one away.
        Ok(w) if w.is_empty() => {}
        Ok(w) => {
            // What the person has changed meanwhile is worth more.
            if (&m.written, m.edited) == (&before.written, before.edited) {
                (m.written, m.written_by, m.edited) = (Some(converted(w)), Some(name.into()), false);
            }
        }
        // For a recording, or because Uttered closes: its turn comes again.
        Err(e) if e.cancelled => m.status = MeetingStatus::Waiting,
        Err(e) => (m.status, m.error) = (MeetingStatus::Failed, Some(e.message)),
    }
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
