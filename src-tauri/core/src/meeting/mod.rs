//! Recording meetings: both sides of a call become two sound files, the files
//! become lines, and the lines stay with a note. The rules (N1 to N28) are in
//! docs/MEETINGS.md.
//!
//! ```text
//! tracks (engine) --pieces--> Words --lines--> database --> windows
//!    \--how they are--> Control (Machine) --state----------/
//! ```
//!
//! - [`machine`]: the rules of a recording, without threads or devices.
//! - [`control`]: the thread that owns the tracks.
//! - [`words`]: the thread that turns pieces into lines; [`hands`] does the
//!   heavy part of that with the lowest priority.
//! - [`keep`]: the files.
//! - [`write`]: when the notes are written, and what becomes of them.
//!
//! Dictation knows three things of all this: [`Meetings::dictation`],
//! [`Meetings::busy`] and [`Meetings::is_recording`]. None of them waits.

mod control;
mod hands;
mod keep;
mod machine;
mod markdown;
mod words;
mod write;

use crate::app::Core;
use crate::model::*;
use crate::store::{Removed, Store, Stored};
use control::{busy, Control, Message, Place};
use hands::file_of;
use machine::{Event, DISK_TO_START};
use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use uttered_engine::{free_space, repair_recording, Blanker, EngineError, Side as Track, WavFile};
use words::Words;
pub use write::{Begin, Pen};
use write::{Scribe, Writer};

/// Opening two devices takes five seconds at most, and closing as well.
const PATIENCE: Duration = Duration::from_secs(15);
/// The same when Uttered closes. What is not done by then is repaired at the
/// next start.
const CLOSING: Duration = Duration::from_secs(6);
/// Sound that could not be written down is kept this long.
const KEEP_FAILED: i64 = 7;
const DAY_MS: i64 = 86_400_000;

/// Two sound files instead of devices, for tests.
#[derive(Debug, Clone)]
pub struct Pretend {
    pub you: PathBuf,
    pub them: PathBuf,
    /// How many times faster than real time.
    pub speed: f64,
}

/// What the windows are told. One thread does it, in order, so that a window
/// that hangs holds up nothing else.
enum Shown {
    State(MeetingState),
    Level(MeetingLevel),
    Lines(MeetingLines),
    Meetings,
    Notes,
}

pub struct Meetings {
    to: Sender<Message>,
    /// For the thread, until it starts.
    messages: Mutex<Option<Receiver<Message>>>,
    words: Arc<Words>,
    scribe: Scribe,
    blank: Blanker,
    recording: Arc<AtomicBool>,
    shown: Mutex<Option<Sender<Shown>>>,
    state: Mutex<MeetingState>,
    pretend: Mutex<Option<Pretend>>,
    /// Writes the notes instead of a real model, for tests.
    pretend_writer: Mutex<Option<Arc<Begin>>>,
    /// When the windows last heard of progress, in milliseconds after `origin`.
    told: AtomicU64,
    origin: Instant,
}

impl Default for Meetings {
    fn default() -> Self {
        let (to, messages) = mpsc::channel();
        Self {
            to,
            messages: Mutex::new(Some(messages)),
            words: Arc::new(Words::new()),
            scribe: Scribe::default(),
            blank: Blanker::default(),
            recording: Arc::default(),
            shown: Mutex::default(),
            state: Mutex::new(MeetingState::Idle),
            pretend: Mutex::default(),
            pretend_writer: Mutex::default(),
            told: AtomicU64::new(0),
            origin: Instant::now(),
        }
    }
}

impl Meetings {
    // --- for dictation: nothing here waits -------------------------------

    /// A dictation is recorded, or no longer. What is said meanwhile is not part
    /// of a meeting (N14).
    pub(crate) fn dictation(&self, on: bool) {
        self.blank.set(on);
        self.send(Event::Dictating(on));
    }

    /// A dictation is recorded or recognised, or no longer (N15).
    pub(crate) fn busy(&self, on: bool) {
        self.words.dictation(on);
    }

    /// Then Uttered makes no sounds and does not pause music (N12).
    pub(crate) fn is_recording(&self) -> bool {
        self.recording.load(SeqCst)
    }

    /// There may be a writing model now, or another one.
    pub fn look_for_writing(&self) {
        self.scribe.look();
    }

    // --- for the threads of this module ----------------------------------

    fn send(&self, e: Event) {
        let _ = self.to.send(Message::Event(e));
    }

    /// Asks the recording thread. `None` if it does not answer.
    fn ask<T>(&self, wait: Duration, message: impl FnOnce(Sender<T>) -> Message) -> Option<T> {
        let (reply, answer) = mpsc::channel();
        self.to.send(message(reply)).ok()?;
        answer.recv_timeout(wait).ok()
    }

    fn tell(&self, what: Shown) {
        if let Some(to) = &*self.shown.lock() {
            let _ = to.send(what);
        }
    }

    fn show(&self, state: MeetingState) {
        *self.state.lock() = state.clone();
        self.tell(Shown::State(state));
    }

    fn show_level(&self, level: MeetingLevel) {
        self.tell(Shown::Level(level));
    }

    fn show_lines(&self, lines: MeetingLines) {
        self.tell(Shown::Lines(lines));
    }

    fn show_changed(&self) {
        self.tell(Shown::Meetings);
    }

    /// A piece of an earlier recording is done. The list of meetings shows how
    /// far it is, but nobody reads that more than twice a second.
    fn progressed(&self) {
        let now = self.origin.elapsed().as_millis() as u64;
        if self.words.rest().is_some() && now >= self.told.load(SeqCst) + 500 {
            self.told.store(now, SeqCst);
            self.show_changed();
        }
    }

    fn pretend(&self) -> Option<Pretend> {
        self.pretend.lock().clone()
    }

    fn start(&self, core: &Arc<Core>) -> std::io::Result<()> {
        let (to, shown) = mpsc::channel();
        *self.shown.lock() = Some(to);
        let ui = core.ui.clone();
        std::thread::Builder::new().name("meeting windows".into()).spawn(move || {
            for what in shown {
                match what {
                    Shown::State(s) => ui.meeting(&s),
                    Shown::Level(l) => ui.meeting_level(&l),
                    Shown::Lines(l) => ui.meeting_lines(&l),
                    Shown::Meetings => ui.meetings_changed(),
                    Shown::Notes => ui.notes_changed(),
                }
            }
        })?;
        words::start(Arc::downgrade(core), self.words.clone())?;
        write::start(Arc::downgrade(core))?;
        if let Some(messages) = self.messages.lock().take() {
            let (weak, to) = (Arc::downgrade(core), self.to.clone());
            let control = Control::new(weak, self.words.clone(), self.blank.clone(), to, self.recording.clone());
            std::thread::Builder::new().name("meeting".into()).spawn(move || control.run(&messages))?;
        }
        Ok(())
    }
}

/// When the sound of this meeting goes, in Unix time, if it is there and nobody
/// needs it. `days`: how long the person wants to keep it (N26).
fn audio_until(m: &Stored, days: u32, folder: &Path) -> Option<i64> {
    if !m.audio || matches!(m.status, MeetingStatus::Recording | MeetingStatus::Transcribing) {
        return None;
    }
    // All there is of some words stays for a week, or longer if the person
    // wants to keep even what is not needed.
    let days = if m.is_unfinished() { KEEP_FAILED.max(days.into()) } else { days.into() };
    // At once, whatever the clock says.
    let until = if days == 0 { m.started_at } else { m.started_at + m.duration_ms + days * DAY_MS };
    // One that could not be opened does not go by itself, however old (N27a):
    // its date stays ahead until it was opened or the person deletes it.
    if m.status == MeetingStatus::Failed && keep::is_for_later(folder) {
        return Some(until.max(crate::session::runner::unix_ms() as i64 + KEEP_FAILED * DAY_MS));
    }
    Some(until)
}

fn gone() -> AppError {
    AppError::new("notFound", "This meeting was deleted in the meantime.")
}

impl Core {
    // --- start and end of the program ------------------------------------

    /// Starts the threads and finishes what an earlier run left behind (N6).
    pub(crate) fn start_meetings(self: &Arc<Self>) {
        if let Err(e) = self.meetings.start(self) {
            return log::error!("meeting: could not start: {e}");
        }
        let Some(store) = self.store() else { return };
        for m in store.meetings().unwrap_or_default() {
            let folder = self.meeting_folder(&m.note_id);
            if let Some(keep_note) = keep::is_discarded(&folder) {
                let _ = self.discard(&m.note_id, keep_note);
            } else if matches!(m.status, MeetingStatus::Recording | MeetingStatus::Transcribing)
                || (m.status == MeetingStatus::Failed && keep::is_for_later(&folder))
            {
                self.recover_meeting(store, &m);
            } else if m.status == MeetingStatus::Writing {
                self.change_meeting(&m.note_id, |m| m.status = MeetingStatus::Waiting);
            }
        }
        keep::sweep(&self.paths.meetings, &self.paths.database, store);
        self.meetings.scribe.look();
    }

    fn recover_meeting(&self, store: &Store, m: &Stored) {
        let folder = self.meeting_folder(&m.note_id);
        // A file that cannot be opened may hold the whole meeting. Only one that
        // was opened says what is in it.
        let (mut length, mut closed) = (0, false);
        for file in keep::sound_files(&folder) {
            match file.try_exists().map(|there| there.then(|| repair_recording(&file))) {
                Ok(None) => {}
                Ok(Some(Ok(d))) => length = length.max(d.as_millis() as i64),
                Ok(Some(Err(e))) => {
                    log::warn!("meeting: a recording cannot be opened: {:?}", e.kind());
                    closed = true;
                }
                Err(e) => {
                    log::warn!("meeting: cannot look for a recording: {e}");
                    closed = true;
                }
            }
        }
        log::info!("meeting: found one that was not finished, {length} ms long");
        if !closed && length == 0 && store.meeting_lines(&m.note_id, 0).is_ok_and(|l| l.is_empty()) {
            // It was cut off before there was anything.
            let _ = self.discard(&m.note_id, false);
            return;
        }
        keep::try_again(&folder, closed);
        let tries = keep::tries(&folder);
        let why = if closed {
            Some("The recording of this meeting could not be opened. It is kept, and Uttered tries again at the next start.")
        } else if tries >= keep::ENOUGH_TRIES {
            log::error!("meeting: gave up after {tries} attempts that did not come back");
            Some("Uttered closed twice while it wrote down this recording, so it has stopped trying by itself. The recording is kept.")
        } else {
            None
        };
        let now = self.change_meeting(&m.note_id, |m| {
            m.duration_ms = m.duration_ms.max(length);
            m.status = if why.is_some() { MeetingStatus::Failed } else { MeetingStatus::Transcribing };
            m.error = why.map(String::from);
            m.ended.get_or_insert(Ended::CutOff);
        });
        if why.is_none() {
            keep::set_tries(&folder, tries + 1);
            self.meetings.words.resume(&m.note_id, &folder, now.and_then(|m| m.ended));
        }
    }

    /// Before the program ends: closes the files. The next start goes on.
    pub(crate) fn close_meetings(&self) {
        // What is stopped on purpose has not crashed.
        self.meetings.words.quit().iter().for_each(|folder| keep::set_tries(folder, 0));
        self.meetings.scribe.quit();
        if self.meetings.ask(CLOSING, Message::Quit).is_none() {
            log::warn!("meeting: closing took too long");
        }
    }

    // --- commands ---------------------------------------------------------

    pub fn meeting_state(&self) -> MeetingState {
        self.meetings.state.lock().clone()
    }

    /// Records into this note, or into a new one. Returns the id of the note
    /// when both sides are being recorded.
    pub fn start_meeting(&self, note_id: Option<&str>) -> Result<String> {
        if self.meetings.is_recording() {
            return Err(busy());
        }
        let store = self.store_or_error()?;
        let settings = self.settings();
        let Some(model) = self.models.for_meetings(&settings) else {
            return Err(AppError::new(
                "meetingNoModel",
                "Writing down a meeting needs one of the Parakeet speech models. Download one first, it takes a few minutes.",
            ));
        };
        if free_space(&self.paths.meetings).is_ok_and(|free| free < DISK_TO_START) {
            return Err(AppError::new("meetingNoSpace", "There is less than 1 GB free on this disk. Make some room, then start again."));
        }
        let id = store.create_meeting(note_id, crate::session::runner::unix_ms() as i64)?;
        let folder = self.meeting_folder(&id);
        let max_hours = settings.meetings.max_hours;
        let started = match keep::prepare(&folder) {
            Err(e) => {
                log::error!("meeting: no folder: {e}");
                Err(AppError::new("disk", "Uttered could not create a folder for the recording. Check that the disk is not full."))
            }
            Ok(()) => {
                self.models.hold(&model);
                let start = |reply| Message::Start { note: id.clone(), folder: folder.clone(), max_hours, reply };
                self.meetings
                    .ask(PATIENCE, start)
                    .unwrap_or_else(|| Err(AppError::new("internal", "The recording could not start. Restart Uttered.")))
            }
        };
        if let Err(e) = started {
            // A note that was there before is none of our business.
            let _ = self.discard(&id, note_id.is_some());
            return Err(e);
        }
        self.meetings.tell(Shown::Notes);
        self.meetings.show_changed();
        Ok(id)
    }

    pub fn pause_meeting(&self) {
        self.meetings.send(Event::Pause);
    }

    pub fn resume_meeting(&self) {
        self.meetings.send(Event::Resume);
    }

    pub fn stop_meeting(&self) {
        self.meetings.send(Event::Stop);
    }

    pub fn keep_recording(&self) {
        self.meetings.send(Event::Keep);
    }

    pub fn extend_meeting(&self) -> Result<()> {
        match self.meetings.ask(PATIENCE, Message::Extend) {
            Some(true) => Ok(()),
            _ => Err(AppError::new("invalid", "A recording can be made longer only once. Stop this one and start another.")),
        }
    }

    /// Deletes the lines and the sound. The note stays if anything was written
    /// in it.
    pub fn discard_meeting(&self, note_id: &str) -> Result<()> {
        self.store_or_error()?.meeting(note_id)?.ok_or_else(gone)?;
        self.discard(note_id, false)
    }

    /// Deletes a note and everything that was recorded with it.
    pub fn delete_note(&self, id: &str) -> Result<Vec<Note>> {
        let store = self.store_or_error()?;
        if store.meeting(id)?.is_some() {
            // What the next start finishes keeps a note that was written in.
            self.discard(id, false).map_err(|e| AppError::new(e.code, "The sound is deleted, but the note could not be deleted now. Check that the disk is not full, then delete it again. If you do not, the next start still deletes what was said in the meeting, and keeps what you typed."))?;
        }
        store.delete_note(id)
    }

    /// Without what was written.
    pub fn list_meetings(&self) -> Result<Vec<Meeting>> {
        let all = self.store_or_error()?.meetings()?;
        Ok(all.into_iter().map(|m| Meeting { written: None, ..self.shown(m) }).collect())
    }

    pub fn get_meeting(&self, note_id: &str) -> Result<Option<Meeting>> {
        Ok(self.store_or_error()?.meeting(note_id)?.map(|m| self.shown(m)))
    }

    pub fn get_meeting_lines(&self, note_id: &str, after: i64) -> Result<Vec<Line>> {
        self.store_or_error()?.meeting_lines(note_id, after)
    }

    /// Deletes the lines `from` to `to` with their sound, or, without `to`,
    /// everything that was said from that line on: what is written down, what is
    /// still to be recognised, and the sound (N26a).
    pub fn delete_meeting_lines(&self, note_id: &str, from: i64, to: Option<i64>) -> Result<Meeting> {
        let store = self.store_or_error()?;
        let had = store.meeting(note_id)?.is_some_and(|m| m.written.is_some());
        let after = self.meetings.words.while_deleting(note_id, || {
            let removed = store.delete_meeting_lines(note_id, from, to)?;
            self.meetings.scribe.outdated(note_id);
            self.meetings.words.unwanted_echoes(note_id, &removed.echoes);
            Ok((self.silence_meeting(note_id, &removed), removed.after))
        })?;
        // The summary went with them, so it is written again.
        if had && self.meeting_writer().is_some() {
            // Also after an attempt to write it again that failed.
            self.change_meeting(note_id, |m| {
                if m.written.is_none() && matches!(m.status, MeetingStatus::Ready | MeetingStatus::Failed) && !m.is_unfinished() {
                    (m.status, m.error) = (MeetingStatus::Waiting, None);
                }
            });
            self.meetings.scribe.look();
        }
        self.meetings.show_lines(MeetingLines { note_id: note_id.into(), after });
        self.meetings.show_changed();
        self.get_meeting(note_id)?.ok_or_else(gone)
    }

    /// Writes the notes, or writes them again. If the recording itself is not
    /// written down yet, that comes first.
    pub fn write_meeting(&self, note_id: &str) -> Result<()> {
        let m = self.store_or_error()?.meeting(note_id)?.ok_or_else(gone)?;
        let folder = self.meeting_folder(note_id);
        if self.meetings.words.has(note_id) {
            return Err(AppError::new("meetingBusy", "This meeting is still being written down. The notes come after that."));
        }
        if m.is_unfinished() && m.audio && keep::has_sound(&folder) {
            let model = self.models.for_meetings(&self.settings()).ok_or_else(|| {
                AppError::new("meetingNoModel", "Writing down a meeting needs one of the Parakeet speech models. Download one first.")
            })?;
            // The person asked for it, so it counts anew.
            keep::set_tries(&folder, 0);
            self.models.hold(&model);
            self.recover_meeting(self.store_or_error()?, &m);
            // Only the end of a job lets go again, and a file that cannot be
            // opened gets none.
            self.meetings.words.if_idle(|| self.models.let_go());
            return Ok(());
        }
        if self.meeting_writer().is_none() {
            return Err(AppError::new("meetingNoWriter", "Download a writing model first. It writes the notes on this computer."));
        }
        self.change_meeting(note_id, |m| {
            if matches!(m.status, MeetingStatus::Ready | MeetingStatus::Failed) {
                (m.status, m.error) = (MeetingStatus::Waiting, None);
            }
        });
        self.meetings.scribe.look();
        Ok(())
    }

    /// The transcript stays, and so does an earlier summary.
    pub fn cancel_writing(&self, note_id: &str) -> Result<()> {
        self.store_or_error()?;
        if !self.meetings.scribe.stop(note_id) {
            self.change_meeting(note_id, |m| {
                if m.status == MeetingStatus::Waiting {
                    m.status = MeetingStatus::Ready;
                }
            });
        }
        Ok(())
    }

    /// Writing models, the best first. None if this computer cannot run them.
    pub fn list_writers(&self) -> Vec<crate::writing::Writer> {
        self.writers.list()
    }

    /// Starts to download a writing model. `progress` and `done` run on a thread
    /// of the download, as with the speech models.
    pub fn download_writer(
        self: &Arc<Self>,
        id: &str,
        progress: impl Fn(uttered_engine::DownloadProgress) + Send + Sync + 'static,
        done: impl FnOnce(bool) + Send + 'static,
    ) -> Result<()> {
        let core = self.clone();
        self.writers.download(id, progress, move |ok| {
            // A meeting may have waited for it since another one was deleted.
            core.meetings.scribe.look();
            done(ok);
        })
    }

    pub fn cancel_writer(&self, id: &str) {
        self.writers.cancel(id);
    }

    /// Deletes a writing model. What is being written with it stops, and its
    /// turn comes again if there is another one.
    pub fn delete_writer(&self, id: &str) -> Result<Vec<crate::writing::Writer>> {
        self.meetings.scribe.let_go(|| self.writers.delete(id))?;
        self.meetings.scribe.look();
        Ok(self.writers.list())
    }

    pub fn save_written(&self, note_id: &str, written: Written) -> Result<Meeting> {
        self.store_or_error()?;
        let m = self.change_meeting(note_id, |m| (m.written, m.edited) = (Some(written), true));
        m.map(|m| self.shown(m)).ok_or_else(gone)
    }

    pub fn delete_meeting_audio(&self, note_id: &str) -> Result<Meeting> {
        self.store_or_error()?;
        if self.meetings.words.has(note_id) {
            return Err(AppError::new("meetingBusy", "The sound is still needed to write down this meeting. Try again when that is done."));
        }
        self.drop_sound(note_id).map(|m| self.shown(m)).ok_or_else(gone)
    }

    /// The meeting, or a part of it, to paste somewhere else.
    pub fn meeting_markdown(&self, note_id: &str, what: MeetingPart) -> Result<String> {
        let store = self.store_or_error()?;
        let meeting = self.get_meeting(note_id)?.ok_or_else(gone)?;
        let note = store.notes()?.into_iter().find(|n| n.id == note_id).ok_or_else(gone)?;
        let lines = store.meeting_lines(note_id, 0)?;
        markdown::markdown(&markdown::Page { note: &note, meeting: &meeting, lines: &lines }, what)
            .ok_or_else(|| AppError::new("empty", "There is nothing to copy yet."))
    }

    /// Records two files instead of the microphone and the computer's sound.
    #[doc(hidden)]
    pub fn pretend_meetings(&self, pretend: Option<Pretend>) {
        *self.meetings.pretend.lock() = pretend;
    }

    // --- behind the commands ---------------------------------------------

    fn meeting_folder(&self, note_id: &str) -> PathBuf {
        keep::folder(&self.paths.meetings, note_id)
    }

    /// The writing model of the settings, or the best that is there.
    fn meeting_writer(&self) -> Option<Writer> {
        if let Some(begin) = self.meetings.pretend_writer.lock().clone() {
            return Some(("test".into(), begin));
        }
        let model = self.writers.ready(&self.settings().meetings.writer)?;
        let name = model.name.clone();
        Some((name, Arc::new(move |lines, heard| Arc::new(crate::writing::write(&model, lines, heard)) as Arc<dyn Pen>)))
    }

    /// Notes are written by this instead of a real model.
    #[doc(hidden)]
    pub fn pretend_writer(&self, begin: Arc<Begin>) {
        *self.meetings.pretend_writer.lock() = Some(begin);
    }

    fn shown(&self, m: Stored) -> Meeting {
        let progress = match m.status {
            MeetingStatus::Writing => self.meetings.scribe.progress(&m.note_id),
            _ => self.meetings.words.progress(&m.note_id),
        };
        let audio_until = self.sound_days().and_then(|days| audio_until(&m, days, &self.meeting_folder(&m.note_id)));
        let auto_title = self.store().and_then(|s| s.meeting_title(m.started_at).ok()).unwrap_or_default();
        Meeting { audio_until, auto_title, ..m.shown(progress) }
    }

    /// Changes a meeting in the database and tells the windows.
    fn try_to_change(&self, note_id: &str, change: impl FnOnce(&mut Stored)) -> Result<Option<Stored>> {
        let changed = self.store_or_error()?.change_meeting(note_id, change);
        match &changed {
            Ok(_) => self.meetings.show_changed(),
            Err(e) => log::error!("meeting: not saved: {}", e.code),
        }
        changed
    }

    /// The same when nothing depends on it. `None` if the meeting is gone or
    /// could not be saved.
    fn change_meeting(&self, note_id: &str, change: impl FnOnce(&mut Stored)) -> Option<Stored> {
        self.try_to_change(note_id, change).ok().flatten()
    }

    /// The same when it must not be lost: tries again until it is saved or
    /// Uttered closes. Not for threads that anybody waits for.
    fn save_meeting(&self, note_id: &str, change: impl Fn(&mut Stored)) -> Option<Stored> {
        loop {
            match self.try_to_change(note_id, &change) {
                Ok(m) => return m,
                Err(_) if self.meetings.words.before_saving_again() => {}
                Err(_) => return None,
            }
        }
    }

    /// Deletes a meeting with its sound, whatever is being done with it, and its
    /// note if that is empty and not to be kept. If the database does not let
    /// go of it, the next start does the rest, and the caller hears of it.
    fn discard(&self, note_id: &str, keep_note: bool) -> Result<()> {
        let folder = self.meeting_folder(note_id);
        keep::condemn_all(&folder, keep_note);
        if self.meetings.ask(PATIENCE, |reply| Message::Drop { note: note_id.into(), reply }).is_none() {
            log::error!("meeting: the recording did not stop");
        }
        self.meetings.words.forget(note_id);
        self.meetings.scribe.stop(note_id);
        match self.store_or_error()?.discard_meeting(note_id, keep_note) {
            Ok(_) => {
                keep::erase(&folder);
                self.meetings.tell(Shown::Notes);
                self.meetings.show_changed();
                Ok(())
            }
            Err(e) => {
                log::error!("meeting: not deleted: {}", e.code);
                keep::empty(&folder);
                Err(AppError::new(e.code, "The sound is deleted, but the words could not be deleted now. Check that the disk is not full, then try again. Otherwise Uttered does it at the next start."))
            }
        }
    }

    /// Takes the sound of deleted lines away. Called while nothing is saved.
    /// Returns between which moments nothing at all is left, if that was asked for.
    fn silence_meeting(&self, note_id: &str, removed: &Removed) -> Option<(u64, u64)> {
        let folder = self.meeting_folder(note_id);
        for (side, from, to) in &removed.stretches {
            let which = if *side == Side::You { Track::You } else { Track::Them };
            keep::silence(&file_of(&folder, which), (*from).max(0) as u64, (*to).max(0) as u64);
        }
        let both = keep::sound_files(&folder);
        let from = removed.from_ms?.max(0) as u64;
        let end = Instant::now() + PATIENCE;
        loop {
            let place = self.meetings.ask(PATIENCE, |reply| Message::Where { note: note_id.into(), reply });
            match place.unwrap_or(Place::Over) {
                Place::Busy if Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
                Place::At(now) => {
                    // The tracks write half a second after it was heard. Once
                    // now, and again when this moment has reached the files.
                    let arrived = |file: &PathBuf| WavFile::open(file).map_or(true, |f| f.duration_ms() >= now);
                    let silence = || both.iter().for_each(|file| keep::silence(file, from, now));
                    silence();
                    let end = Instant::now() + PATIENCE;
                    while !both.iter().all(arrived) {
                        if Instant::now() > end {
                            log::error!("meeting: the sound took too long to reach the disk");
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    silence();
                    return Some((from, now));
                }
                Place::Busy | Place::Over => {
                    both.iter().for_each(|file| keep::cut_off(file, from));
                    let ms = from as i64;
                    self.change_meeting(note_id, |m| {
                        m.duration_ms = m.duration_ms.min(ms);
                        m.missing.retain(|gap| gap.from_ms < ms);
                        m.missing.iter_mut().for_each(|gap| gap.to_ms = gap.to_ms.min(ms));
                    });
                    return Some((from, u64::MAX));
                }
            }
        }
    }

    /// The transcript is complete and saved. Nobody needs the sound any more,
    /// unless the person wants to keep it (N26).
    fn meeting_complete(&self, note_id: &str) {
        log::info!("meeting: written down");
        let goes = self.sound_days() == Some(0);
        let writes = self.meeting_writer().is_some();
        let saved = self.save_meeting(note_id, |m| {
            (m.status, m.error) = (if writes { MeetingStatus::Waiting } else { MeetingStatus::Ready }, None);
            m.audio &= !goes;
            (m.done_you, m.done_them) = (m.done_you.max(m.duration_ms), m.done_them.max(m.duration_ms));
        });
        if goes && saved.is_some() {
            keep::erase(&self.meeting_folder(note_id));
        }
        self.meetings.scribe.look();
    }

    fn meeting_failed(&self, note_id: &str, error: &EngineError) {
        log::error!("meeting: not written down: {:?}", error.kind());
        self.save_meeting(note_id, |m| (m.status, m.error) = (MeetingStatus::Failed, Some(error.message().into())));
    }

    /// Deletes the sound. What was not written down by then is missing for good.
    fn drop_sound(&self, note_id: &str) -> Option<Stored> {
        let m = self.change_meeting(note_id, |m| {
            m.audio = false;
            if !m.is_unfinished() {
                return;
            }
            for side in [Side::You, Side::Them] {
                let from = m.done(side);
                if from < m.duration_ms {
                    m.missing.push(Missing { side, from_ms: from, to_ms: m.duration_ms, unwritten: true });
                }
            }
            (m.status, m.error) = (MeetingStatus::Ready, None);
        })?;
        keep::erase(&self.meeting_folder(note_id));
        Some(m)
    }

    /// Deletes sound that is older than the settings allow.
    pub(crate) fn tidy_meetings(&self) {
        let Some(store) = self.store() else { return };
        let now = crate::session::runner::unix_ms() as i64;
        let Some(days) = self.sound_days() else { return };
        for m in store.meetings().unwrap_or_default() {
            let until = audio_until(&m, days, &self.meeting_folder(&m.note_id));
            if until.is_some_and(|until| now >= until) && !self.meetings.words.has(&m.note_id) {
                self.drop_sound(&m.note_id);
            }
        }
    }

    /// What was said, with the person's own spellings and without "um" (N20).
    /// `None` if nothing is left.
    fn meeting_text(&self, heard: &str, settings: &Settings) -> Option<String> {
        let mut options = self.clean_options(settings, Category::Other, false);
        options.snippets.clear();
        options.tone = uttered_text::Tone::Formal;
        options.cleanup = uttered_text::Cleanup {
            level: uttered_text::Level::Light,
            remove_fillers: true,
            backtrack: false,
            lists: false,
            spoken_punctuation: false,
            numbers: false,
            press_enter_command: false,
        };
        let text = uttered_text::clean(heard, &options).text;
        text.chars().any(char::is_alphanumeric).then_some(text)
    }
}
