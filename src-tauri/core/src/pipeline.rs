//! Everything a session does to the outside: recording, transcribing, cleaning
//! up, inserting and saving. The rules live in [`crate::session::machine`].

use crate::app::Core;
use crate::apps::{self, Known};
use crate::desktop::{Field, FieldKind, FrontApp, PasteError, PasteOptions};
use crate::mic::{self, MicNews};
use crate::model::*;
use crate::polish;
use crate::session::machine::Delivery;
use crate::session::runner::HELD_UP;
use crate::session::{Copy, Effect, Event, Outcome, Ports, Slot, Tag};
use crate::store::{count_words, new_id};
use crate::tone::{self, Tone as Sound};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::atomic::Ordering::SeqCst;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use uttered_engine::{EngineError, ErrorKind, Hints, Live, RecorderEvent, Recording};
use uttered_text::{CleanOptions, CleanResult};

/// How long to wait for a model that is still loading after start-up.
const MODEL_WAIT: Duration = Duration::from_secs(50);
/// Recordings shorter than this are not worth a history entry (H1).
const WORTH_AN_ENTRY: u64 = 500;

/// The reason in History for a recording that took too long.
const LATE: &str = "This took too long the first time. Retry to get the text.";
/// How long to wait for an app to say what has the keyboard: first a little,
/// then, if that was not enough, longer.
const PATIENCE: [Duration; 2] = [Duration::from_millis(220), Duration::from_millis(1_200)];
/// How often to ask that while recording.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// How long to wait for the last answers about a recording. Two questions can
/// be under way at its end, one after the other.
const VERDICT: Duration = Duration::from_secs(5);

/// What is known about one session.
#[derive(Default)]
struct Record {
    /// A password field had the keyboard at some moment of the recording (I9).
    /// Nothing takes this back.
    secret: bool,
    /// The first question about that is over, answered or not.
    asked: bool,
    /// An app has answered such a question.
    answered: bool,
    /// The window of a program that runs as administrator was in front, into
    /// which Windows lets nobody look.
    hidden: bool,
    /// Questions under way.
    looks: u32,
    /// The recording is over, and nothing more is asked about it.
    ended: bool,
    /// The sound file, while it is in the recordings folder.
    file: Option<PathBuf>,
    entry_id: String,
    mode: Option<Mode>,
    created_at: i64,
    /// The app in front when recording started. It decides the style (Y1).
    front: Option<FrontApp>,
    live: Option<Live>,
    clip: Option<Clip>,
    result: Option<Composed>,
    /// Shown after the text is in.
    after: Vec<Notice>,
    /// The history entry owns the audio file, or recovery will find it.
    audio_kept: bool,
    /// The recorder was told to stop and is still closing the file.
    closing: bool,
    /// Cancelled before the file was closed. It goes to history then.
    shelved: bool,
    /// How many are writing this session to history. See [`Saving`].
    saving: u32,
    /// Nobody else will ask for this session: the last one of those above
    /// forgets it.
    given_up: bool,
    /// Attempts before this one were given up, so they have no more say.
    attempt: u32,
    released: Option<Instant>,
}

impl Record {
    /// Keeps the note next to the sound file in step with what is known. It is
    /// private until an app has said otherwise.
    fn write_note(&self) {
        let Some(file) = &self.file else { return };
        let note = mic::private_note(file);
        if self.secret || !self.asked {
            if let Err(e) = std::fs::write(&note, b"") {
                log::warn!("could not mark a recording as private: {e}");
            }
        } else {
            let _ = std::fs::remove_file(note);
        }
    }
}

#[derive(Clone)]
struct Clip {
    /// `None` if it could not be saved, usually because the disk is full.
    path: Option<PathBuf>,
    ms: u64,
    silent: bool,
    microphone: String,
}

/// Finished text, ready to go.
#[derive(Clone, Default)]
struct Composed {
    raw: String,
    text: String,
    edits: Vec<Edit>,
    press_enter: bool,
    polished: bool,
    /// The whole dictation was one snippet: insert it as it is (N2).
    verbatim: bool,
    /// For commands: the window and text the result replaces.
    replaces: Option<(FrontApp, String)>,
}

#[derive(Default)]
pub struct Records(Mutex<HashMap<u64, Record>>);

impl Records {
    fn with<T>(&self, id: u64, f: impl FnOnce(&mut Record) -> T) -> Option<T> {
        self.0.lock().get_mut(&id).map(f)
    }
}

/// A session cannot be forgotten, and its sound not be deleted, as long as one
/// of these exists.
struct Saving(Arc<Core>, u64);

impl Drop for Saving {
    fn drop(&mut self) {
        let given_up = self.0.records.with(self.1, |r| {
            r.saving -= 1;
            r.given_up
        });
        if given_up == Some(true) {
            self.0.forget(self.1);
        }
    }
}

/// Runs the effects of the session.
pub struct Pipeline {
    core: Arc<Core>,
    /// States on their way to the windows.
    shown: Sender<SessionState>,
}

impl Pipeline {
    pub fn new(core: Arc<Core>) -> Self {
        let (shown, states) = mpsc::channel();
        let ui = core.ui.clone();
        // The session must not wait for windows. One thread tells them every
        // state in order, so what they hear last is how things are.
        std::thread::Builder::new()
            .name("windows".into())
            .spawn(move || {
                for state in states {
                    let began = Instant::now();
                    ui.session(&state);
                    if began.elapsed() > HELD_UP {
                        log::warn!("session: the windows took {} ms to take a state", began.elapsed().as_millis());
                    }
                }
            })
            .expect("the windows thread starts");
        Self { core, shown }
    }
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(f) {
        log::error!("could not start a thread: {e}");
    }
}

impl Ports for Pipeline {
    fn run(&mut self, effect: Effect) {
        let core = self.core.clone();
        match effect {
            Effect::Open { id, mode } => {
                // First of all: opening takes a while, and a meeting must not
                // hear any of this (N14).
                core.meetings.dictation(true);
                core.open(id, mode);
            }
            Effect::Retarget { id, mode } => {
                core.records.with(id, |r| r.mode = Some(mode));
                if mode == Mode::Command {
                    spawn("command check", move || {
                        // The session throws the recording away, if there still is one:
                        // the keys may have been let go meanwhile.
                        if let Some(notice) = core.command_problem() {
                            core.session().send(Event::MicFailed { id, notice });
                        }
                    });
                }
            }
            Effect::Stop { id } => {
                core.records.with(id, |r| {
                    r.released = Some(Instant::now());
                    r.closing = true;
                });
                core.last_look(id);
                core.mic.stop(id);
            }
            Effect::Shelve { id } => {
                core.records.with(id, |r| {
                    r.closing = true;
                    r.shelved = true;
                });
                core.last_look(id);
                core.mic.stop(id);
            }
            Effect::Discard { id } => {
                core.records.0.lock().remove(&id);
                core.mic.discard(id);
            }
            Effect::Process { tag, mode } => spawn("transcribe", move || core.process(tag, mode)),
            Effect::Abandon { tag, failed } => {
                // Now, because `Forget` may be the next effect.
                let saving = core.records.with(tag.id, |r| {
                    r.saving += 1;
                    r.attempt = tag.attempt + 1;
                    // Without a file yet, it is saved when that arrives.
                    r.shelved |= r.closing && !failed;
                    r.given_up |= r.closing && failed;
                });
                let saving = saving.map(|()| Saving(core.clone(), tag.id));
                spawn("abandon", move || {
                    core.abandon(tag, failed);
                    drop(saving);
                });
            }
            Effect::Deliver { tag, how } => spawn("insert", move || core.deliver(tag, how)),
            Effect::Forget { id } => spawn("forget", move || core.forget(id)),
            Effect::CancelKey(on) => core.keyboard_session(on),
            Effect::SoundStart => core.sound(Sound::Start),
            Effect::SoundStop => core.sound(Sound::Stop),
            Effect::Recording(on) => {
                core.meetings.dictation(on);
                core.media(on);
            }
            Effect::Busy(on) => core.meetings.busy(on),
            Effect::KeysInUse(on) => core.keys_in_use.store(on, SeqCst),
            Effect::PasteLast => spawn("paste last", move || core.paste_last()),
            Effect::CheckHeld(slot) => {
                if core.still_held(slot) == Some(false) {
                    log::info!("session: a key-up was missed");
                    if slot != Slot::Hold {
                        core.session().send(Event::Release(slot));
                    }
                    core.session().send(Event::Release(Slot::Hold));
                }
            }
            Effect::Show(state) => {
                // Once is enough until the choice changes, but only once it was shown.
                if matches!(&state, SessionState::Notice(n) if n.code == NoticeCode::MicFallback) {
                    core.told_fallback.store(true, SeqCst);
                }
                drop(self.shown.send(state));
            }
        }
    }
}

impl Core {
    // --- recording ------------------------------------------------------

    fn open(self: &Arc<Self>, id: u64, mode: Mode) {
        let refuse = |notice| self.session().send(Event::MicFailed { id, notice });
        let settings = self.settings();
        if !self.models.has(&settings.model_id) {
            if self.models.checking(&settings.model_id) {
                return refuse(Notice::new(
                    NoticeCode::ModelFailed,
                    "Uttered is checking the speech model. Try again in a moment.",
                ));
            }
            return refuse(
                Notice::new(NoticeCode::ModelMissing, "Uttered needs a speech model first. Download one, it takes a few minutes.")
                    .action(NoticeAction::OpenModels),
            );
        }
        self.models.load(&settings.model_id);
        let live = self.models.now().map(|t| t.begin(self.hints(&settings)));
        let tap = live.as_ref().map(Live::tap);
        self.records.0.lock().insert(
            id,
            Record {
                entry_id: new_id(),
                mode: Some(mode),
                created_at: crate::session::runner::unix_ms() as i64,
                live,
                looks: 1,
                ..Default::default()
            },
        );
        if mode == Mode::Command {
            // M3: said before recording, not after. The check may take a moment.
            let core = self.clone();
            spawn("command check", move || match core.command_problem() {
                Some(notice) => core.session().send(Event::MicFailed { id, notice }),
                // Not if the keys were let go meanwhile.
                None => drop(core.records.with(id, |_| core.mic.start(id, tap))),
            });
        } else {
            self.mic.start(id, tap);
        }
        let core = self.clone();
        spawn("front app", move || {
            let front = core.desktop.front();
            core.records.with(id, |r| r.front = front);
            loop {
                core.look(id);
                std::thread::sleep(LOOK_EVERY);
                let go_on = core.records.with(id, |r| {
                    r.looks += u32::from(!r.ended);
                    !r.ended
                });
                if go_on != Some(true) {
                    return;
                }
            }
        });
    }

    /// The recording ends now. Asks once more, on a thread of its own: neither
    /// the session nor the microphone may wait for an app.
    fn last_look(self: &Arc<Self>, id: u64) {
        self.records.with(id, |r| {
            r.ended = true;
            r.looks += 1;
        });
        let core = self.clone();
        spawn("last look", move || core.look(id));
    }

    /// Asks what has the keyboard while something is being recorded, and
    /// remembers for this session if it is a password field. The caller has
    /// counted the question in `looks`.
    fn look(&self, id: u64) {
        let front = self.desktop.front();
        let field = self.ask(front.as_ref());
        let live = self.records.with(id, |r| {
            r.looks -= 1;
            r.asked = true;
            r.answered |= field.is_some();
            r.hidden |= front.is_some_and(|f| f.elevated);
            r.secret |= field.is_some_and(|f| f.kind == FieldKind::Password);
            r.write_note();
            // No need to find out what the password is.
            r.live.take_if(|_| r.secret)
        });
        drop(live);
    }

    /// What has the keyboard, or `None` if the app does not say.
    fn ask(&self, front: Option<&FrontApp>) -> Option<Field> {
        let front = front?;
        if front.shell {
            // Nothing in front may be the lock screen, and the answer would be
            // about its own password field. The desktop and the taskbar have none.
            return (front.window != 0).then(Field::default);
        }
        PATIENCE.iter().find_map(|p| self.desktop.field(*p))
    }

    /// Whether a password field had the keyboard at any moment of the
    /// recording. Waits for the answers that are still to come, but not for ever.
    fn is_secret(&self, id: u64) -> bool {
        let end = Instant::now() + VERDICT;
        loop {
            match self.records.with(id, |r| (r.secret, r.ended && r.looks == 0)) {
                None => return false,
                Some((true, _)) => return true,
                Some((false, true)) => return false,
                Some(_) if Instant::now() > end => return false,
                Some(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    /// Removes everything about a session that has been kept so far.
    fn erase(&self, id: u64) {
        let Some((entry, clip, file)) = self.records.with(id, |r| {
            r.audio_kept = false;
            r.after.clear();
            r.result = None;
            (r.entry_id.clone(), r.clip.take(), r.file.take())
        }) else {
            return;
        };
        if let Some(store) = self.store() {
            let _ = store.delete_history(&[entry]);
        }
        for path in clip.and_then(|c| c.path).into_iter().chain(file) {
            mic::erase(&path);
        }
    }

    pub(crate) fn hints(&self, settings: &Settings) -> Hints {
        let words = self.store().and_then(|s| s.dictionary().ok()).unwrap_or_default();
        Hints {
            words: words.into_iter().map(|w| w.word).take(200).collect(),
            language: (settings.language != "auto").then(|| settings.language.clone()),
        }
    }

    /// News from the microphone thread. Must return quickly.
    pub(crate) fn mic_news(self: &Arc<Self>, id: u64, news: MicNews) {
        let session = self.session();
        match news {
            MicNews::Event(RecorderEvent::Level(level)) => {
                self.ui.level(&level);
                let n = self.levels.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if id != 0 && n % 12 == 0 {
                    let text = self
                        .records
                        .with(id, |r| r.live.as_ref().filter(|_| r.asked && !r.secret).map(Live::partial))
                        .flatten();
                    if let Some(text) = text.filter(|t| !t.is_empty()) {
                        self.ui.partial(&text);
                    }
                }
            }
            _ if id == 0 => {}
            MicNews::Event(e) => match e {
                RecorderEvent::Started => session.send(Event::MicOpen { id }),
                RecorderEvent::Fallback { using } => {
                    let notice = Notice::new(
                        NoticeCode::MicFallback,
                        format!("Your chosen microphone is not connected, so Uttered used {using}."),
                    )
                    .action(NoticeAction::OpenSettings);
                    if !self.told_fallback.load(SeqCst) {
                        self.records.with(id, |r| r.after.push(notice));
                    }
                }
                RecorderEvent::MicSilent { name } => {
                    session.send(Event::MicSilent { id, notice: mic_silent(&name) })
                }
                RecorderEvent::SoundBack => session.send(Event::MicSound { id }),
                RecorderEvent::MicLost(_) => session.send(Event::MicLost { id }),
                RecorderEvent::NotSaved(e) => log::error!("mic: the recording is not saved: {:?}", e.kind()),
                RecorderEvent::LimitReached => session.send(Event::Finish),
                RecorderEvent::NearLimit { .. } | RecorderEvent::Level(_) => {}
            },
            MicNews::File(path) => {
                self.records.with(id, |r| {
                    r.file = Some(path);
                    r.write_note();
                });
            }
            MicNews::Failed(e) => {
                let r = self.records.0.lock().remove(&id);
                if let Some(file) = r.filter(|r| r.secret).and_then(|r| r.file) {
                    mic::erase(&file);
                }
                session.send(Event::MicFailed { id, notice: notice_for(&e, None) });
            }
            MicNews::Clip(clip) => {
                let ms = clip.duration.as_millis() as u64;
                let how = self.records.with(id, |r| {
                    let mut c = Clip::from(&clip);
                    // If only its last rename failed, it still has its first name.
                    c.path = c.path.or_else(|| r.file.clone().filter(|f| f.is_file()));
                    r.clip = Some(c);
                    r.closing = false;
                    let shelved = std::mem::take(&mut r.shelved);
                    r.saving += u32::from(shelved || r.given_up);
                    (shelved, r.given_up)
                });
                let shelved = match how {
                    None => return mic::erase(&clip.path),
                    Some((false, false)) => return session.send(Event::Clip { id, ms }),
                    Some((shelved, _)) => shelved,
                };
                // Waits for the last answer of the app, which the microphone must not.
                let saving = Saving(self.clone(), id);
                spawn("save", move || {
                    let core = &saving.0;
                    if shelved {
                        core.save_cancelled(id);
                    } else {
                        // Too late for the session, but not for History.
                        core.save(id, Status::Failed, None, Some(LATE));
                        core.ui.history_changed();
                    }
                    core.session().send(Event::Clip { id, ms });
                });
            }
        }
    }

    // --- from sound to text ---------------------------------------------

    fn process(self: &Arc<Self>, tag: Tag, mode: Mode) {
        let id = tag.id;
        let started = Instant::now();
        let fail = |notice: Notice| self.session().send(Event::Failed { tag, notice });
        let Some((live, clip, front)) =
            self.records.with(id, |r| (r.live.take(), r.clip.clone(), r.front.clone()))
        else {
            return;
        };
        let ready = || self.session().send(Event::Ready { tag });
        if self.records.with(id, |r| r.secret) == Some(true) {
            return ready();
        }
        let Some(clip) = clip else { return fail(internal()) };
        let settings = self.settings();

        // The selection is read now, while the app is still in front, but
        // never from a password field.
        let selection = (mode == Mode::Command).then(|| {
            let field = self.ask(self.desktop.front().as_ref()).unwrap_or_default();
            if field.kind == FieldKind::Password {
                return Ok(None);
            }
            self.when_keys_are_free(|| self.read_selection())
        });

        let heard = match live {
            Some(live) => live.finish(),
            None => self
                .models
                .get(MODEL_WAIT)
                .and_then(|t| match &clip.path {
                    Some(path) => t.transcribe_file(path, &self.hints(&settings)),
                    None => Err(EngineError::new(ErrorKind::Io, "The recording could not be saved. Check that the disk is not full.")),
                }),
        };
        let raw = match heard {
            Ok(t) => {
                log::info!(
                    "transcribed {} ms of sound in {} ms, waited {} ms",
                    t.audio_ms, t.decode_ms, started.elapsed().as_millis()
                );
                t.text
            }
            Err(e) => {
                log::info!("no text: {:?}", e.kind());
                let notice = match e.kind() {
                    ErrorKind::NothingHeard | ErrorKind::TooShort if clip.silent => mic_silent(&clip.microphone),
                    _ => notice_for(&e, None),
                };
                return self.fail_job(tag, notice, e.kind() != ErrorKind::TooShort);
            }
        };

        // Known by now, unless the app hangs, and nothing goes out before.
        if self.is_secret(id) {
            return ready();
        }
        let composed = if mode == Mode::Command {
            self.session().send(Event::Polishing { tag });
            match self.run_command(&raw, selection.and_then(Result::ok).flatten()) {
                Ok(c) => c,
                Err(notice) => {
                    self.keep_result(tag, Composed { raw, ..Default::default() });
                    return self.fail_job(tag, notice, false);
                }
            }
        } else {
            self.compose(tag, &raw, front.as_ref(), &settings)
        };
        if composed.text.is_empty() && !composed.press_enter {
            self.keep_result(tag, composed);
            let notice = Notice::new(NoticeCode::NothingHeard, "There were no words to write. Try again.");
            return self.fail_job(tag, notice, false);
        }
        self.keep_result(tag, composed);
        ready();
    }

    /// What an attempt made of the words, unless it was given up meanwhile: its
    /// answer may come after that of the next one.
    fn keep_result(&self, tag: Tag, result: Composed) {
        self.records.with(tag.id, |r| {
            if tag.attempt >= r.attempt {
                r.result = Some(result);
            }
        });
    }

    fn fail_job(&self, tag: Tag, mut notice: Notice, retry: bool) {
        // Cancelled meanwhile, and in history as that.
        if self.records.with(tag.id, |r| tag.attempt < r.attempt) != Some(false) {
            return;
        }
        let id = self.save(tag.id, Status::Failed, None, Some(&notice.message));
        if !id.is_empty() {
            if retry && notice.action.is_none() {
                notice.action = Some(NoticeAction::Retry);
            }
            notice.entry_id = Some(id);
            self.ui.history_changed();
        }
        self.session().send(Event::Failed { tag, notice });
    }

    pub(crate) fn clean_options(&self, settings: &Settings, category: Category, terminal: bool) -> CleanOptions {
        let (dictionary, snippets) = match self.store() {
            Some(s) => (s.dictionary().unwrap_or_default(), s.snippets().unwrap_or_default()),
            None => Default::default(),
        };
        CleanOptions {
            cleanup: convert(&settings.cleanup),
            tone: convert(&tone_for(settings, category)),
            category: convert(&category),
            dictionary: dictionary
                .into_iter()
                .map(|d| uttered_text::DictionaryEntry { word: d.word, sounds_like: d.sounds_like })
                .collect(),
            snippets: snippets
                .into_iter()
                .map(|s| uttered_text::Snippet { trigger: s.trigger, expansion: s.expansion })
                .collect(),
            language: settings.language.clone(),
            terminal,
        }
    }

    fn compose(&self, tag: Tag, raw: &str, front: Option<&FrontApp>, settings: &Settings) -> Composed {
        let known = self.known(front, settings);
        let options = self.clean_options(settings, known.category, known.terminal);
        let CleanResult { text, edits, press_enter } = uttered_text::clean(raw, &options);
        let snippet = edits.iter().any(|e| e.kind == uttered_text::EditKind::Snippet);
        let verbatim = snippet && options.snippets.iter().any(|s| s.expansion == text);
        let mut out = Composed {
            raw: raw.to_string(),
            text,
            edits: edits.iter().map(edit).collect(),
            press_enter,
            verbatim,
            ..Default::default()
        };
        // N3: snippets are never sent anywhere. A few words need no polish.
        let wanted = settings.polish.enabled
            && settings.cleanup.level != CleanupLevel::None
            && !snippet
            && !known.terminal
            && count_words(&out.text) >= 4;
        if !wanted {
            return out;
        }
        // I9: if nobody could say what the words were meant for, it may have
        // been a password field.
        if self.records.with(tag.id, |r| r.answered && !r.hidden && !r.secret) != Some(true) {
            log::info!("not polished: no app said what kind of field this was");
            return out;
        }
        self.session().send(Event::Polishing { tag });
        let words: Vec<String> = options
            .dictionary
            .iter()
            .filter(|d| out.text.contains(d.word.as_str()))
            .map(|d| d.word.clone())
            .collect();
        let ctx = polish::Context {
            category: known.category,
            tone: tone_for(settings, known.category),
            level: settings.cleanup.level,
            words: &words,
        };
        match polish::tidy(&self.provided(), &out.text, &ctx) {
            Ok(better) => {
                if better != out.text {
                    out.edits.push(Edit { kind: EditKind::Polish, from: out.text, to: better.clone(), at: None });
                    out.text = better;
                }
                out.polished = true;
            }
            Err(e) => {
                let notice = Notice::new(NoticeCode::PolishFailed, format!("{} Your text was inserted without AI polish.", e.0))
                    .action(NoticeAction::OpenPolish);
                self.records.with(tag.id, |r| r.after.push(notice));
            }
        }
        out
    }

    // --- commands -------------------------------------------------------

    fn command_problem(&self) -> Option<Notice> {
        (!polish::is_set_up(&self.provided())).then(|| {
            Notice::new(NoticeCode::PolishNotSetUp, "Commands need an AI provider. Set one up in settings first.")
                .action(NoticeAction::OpenPolish)
        })
    }

    fn read_selection(&self) -> Result<Option<(FrontApp, String)>, PasteError> {
        let Some(front) = self.desktop.front().filter(|f| !f.shell) else { return Ok(None) };
        let known = self.known(Some(&front), &self.settings());
        match self.desktop.selection(&front, known.terminal) {
            Ok(text) => Ok(Some((front, text))),
            Err(PasteError::KeysInUse) => Err(PasteError::KeysInUse),
            Err(e) => {
                log::warn!("command: no selection: {e}");
                Ok(Some((front, String::new())))
            }
        }
    }

    /// Tries again as long as the person is holding the keys to talk. Gives up
    /// a little after the longest recording there can be.
    fn when_keys_are_free<T>(&self, f: impl Fn() -> Result<T, PasteError>) -> Result<T, PasteError> {
        let end = Instant::now() + Duration::from_secs(21 * 60);
        loop {
            match f() {
                Err(PasteError::KeysInUse) if Instant::now() < end => {
                    while self.keys_in_use.load(SeqCst) && Instant::now() < end {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
                done => return done,
            }
        }
    }

    fn run_command(&self, instruction: &str, target: Option<(FrontApp, String)>) -> Result<Composed, Notice> {
        let selection = target.as_ref().map_or("", |t| t.1.as_str());
        if selection.chars().count() > polish::MAX_SELECTION {
            return Err(Notice::new(
                NoticeCode::NoSelection,
                "That is more than 20,000 characters. Select a smaller part and try again.",
            ));
        }
        if selection.trim().is_empty() && polish::needs_selection(instruction) {
            return Err(Notice::new(NoticeCode::NoSelection, "Select some text first, then say what to do with it."));
        }
        let text = polish::command(&self.provided(), instruction, selection).map_err(|e| {
            Notice::new(NoticeCode::PolishFailed, e.0).action(NoticeAction::OpenPolish)
        })?;
        Ok(Composed { raw: instruction.into(), text, polished: true, verbatim: true, replaces: target, ..Default::default() })
    }

    // --- from text to the screen ----------------------------------------

    fn deliver(self: &Arc<Self>, tag: Tag, how: Delivery) {
        let id = tag.id;
        let Some((composed, ms, released)) = self.records.with(id, |r| {
            (r.result.clone().unwrap_or_default(), r.clip.as_ref().map_or(0, |c| c.ms), r.released)
        }) else {
            return;
        };
        let outcome = match how {
            _ if self.is_secret(id) => {
                self.erase(id);
                if how == Delivery::Keep { Outcome::Kept } else { password_field() }
            }
            Delivery::Keep => {
                self.save(id, Status::Ok, None, None);
                self.count(&composed, ms);
                Outcome::Kept
            }
            Delivery::Show => self.show(id, &composed, ms, CopiedReason::MicLost, None),
            Delivery::Insert => match {
                // An Enter that is still to come belongs to the text before.
                drop(self.inserting.lock());
                self.insert(id, &composed, ms)
            } {
                Ok(outcome) => outcome,
                Err(KeysHeld) => return self.session().send(Event::Postponed { tag }),
            },
        };
        if let (Outcome::Inserted { .. }, Some(released)) = (&outcome, released) {
            log::info!("inserted {} ms after the keys were let go", released.elapsed().as_millis());
        }
        let after = self.records.with(id, |r| std::mem::take(&mut r.after)).unwrap_or_default();
        self.ui.history_changed();
        self.session().send(Event::Delivered { tag, outcome, after });
    }

    /// Fails only when the person started to talk again, and then has done
    /// nothing that cannot be done again.
    fn insert(self: &Arc<Self>, id: u64, c: &Composed, ms: u64) -> Result<Outcome, KeysHeld> {
        let settings = self.settings();
        let front = self.desktop.front();
        let known = self.known(front.as_ref(), &settings);
        let name = front.as_ref().filter(|f| !f.shell).map(|_| known.name.clone());
        let field = self.ask(front.as_ref()).unwrap_or_default();
        let secret = field.kind == FieldKind::Password;
        // If nobody answered while the words were spoken, this answer has to do.
        if secret && self.records.with(id, |r| r.answered) == Some(false) {
            self.records.with(id, |r| r.secret = true);
            self.erase(id);
            return Ok(password_field());
        }
        let problem = if secret {
            // It came after the words, which were meant for another place.
            Some(CopiedReason::FocusChanged)
        } else if let Some((app, _)) = &c.replaces {
            // M6: the text to replace has to be where it was.
            let now = self.read_selection().map_err(|_| KeysHeld)?;
            let (window, selected) = now.map_or((0, String::new()), |(f, s)| (f.window, s));
            if window != app.window {
                Some(CopiedReason::FocusChanged)
            } else if c.replaces.as_ref().is_some_and(|r| r.1 != selected) {
                Some(CopiedReason::SelectionChanged)
            } else {
                None
            }
        } else {
            None
        };
        let problem = problem.or(match &front {
            Some(f) if f.elevated => Some(CopiedReason::ElevatedWindow),
            Some(f) if f.shell => Some(CopiedReason::NoTextField),
            _ if field.kind == FieldKind::NotEditable => Some(CopiedReason::NoTextField),
            _ => None,
        });
        if let Some(reason) = problem {
            return Ok(self.show(id, c, ms, reason, name));
        }

        let mut text = c.text.clone();
        if !c.verbatim && !text.is_empty() {
            let options = self.clean_options(&settings, known.category, known.terminal);
            text = uttered_text::join(field.before.as_deref(), &text, field.after.as_deref(), &options);
        }
        if known.terminal {
            text = one_line(&text);
        }
        // Saved first: whatever happens next, the words are safe.
        let entry_id = self.save(id, Status::Ok, name.clone(), None);
        let options = PasteOptions {
            keys: known.keys,
            restore: settings.restore_clipboard,
            remote: known.remote,
        };
        let done = if !text.is_empty() {
            self.desktop.paste(&text, options)
        } else if c.press_enter {
            self.desktop.press_enter()
        } else {
            Ok(())
        };
        match done {
            Ok(()) => {
                if c.press_enter && !text.is_empty() {
                    self.enter_soon(front.map_or(0, |f| f.window), known.remote);
                }
                self.count(c, ms);
                Ok(Outcome::Inserted { words: count_words(&text), entry_id })
            }
            Err(PasteError::KeysInUse) => Err(KeysHeld),
            Err(e) => {
                log::warn!("insert: {e}");
                Ok(self.show(id, c, ms, e.reason(), name))
            }
        }
    }

    /// Presses Enter once the app has the text. If the person talks again
    /// before that, it waits for their keys, and the next text waits for it:
    /// Enter together with Ctrl and the Windows key would start Narrator.
    fn enter_soon(self: &Arc<Self>, window: usize, remote: bool) {
        let (core, (locked, is_locked)) = (self.clone(), std::sync::mpsc::channel());
        spawn("enter", move || {
            let _turn = core.inserting.lock();
            let _ = locked.send(());
            std::thread::sleep(Duration::from_millis(if remote { 700 } else { 150 }));
            let done = core.when_keys_are_free(|| {
                // Not into a window the person has gone to meanwhile.
                if core.desktop.front().is_some_and(|f| f.window != window) {
                    return Ok(());
                }
                core.desktop.press_enter()
            });
            if let Err(e) = done {
                log::warn!("enter: {e}");
            }
        });
        let _ = is_locked.recv_timeout(Duration::from_secs(1));
    }

    /// The text could not go where it should: keep it on the clipboard and show it.
    fn show(&self, id: u64, c: &Composed, ms: u64, reason: CopiedReason, app: Option<String>) -> Outcome {
        let entry_id = self.save(id, Status::Ok, app, None);
        self.count(c, ms);
        // Only "press enter" was said. There is nothing to paste by hand, and
        // the clipboard is left as it is.
        if c.text.is_empty() {
            return Outcome::Kept;
        }
        if let Err(e) = self.desktop.copy(&c.text) {
            log::warn!("copy: {e}");
        }
        Outcome::Copied(Copy { text: c.text.clone(), entry_id, reason })
    }

    pub(crate) fn paste_last(self: &Arc<Self>) {
        let text = self.last_text.lock().clone().or_else(|| self.store()?.last_text().ok()?);
        let Some(text) = text else {
            return self.session().send(Event::Say(Notice::new(
                NoticeCode::NothingHeard,
                "There is nothing to paste yet. Dictate something first.",
            )));
        };
        let settings = self.settings();
        let result = self.when_keys_are_free(|| {
            let front = self.desktop.front();
            let known = self.known(front.as_ref(), &settings);
            let reason = match (&front, self.ask(front.as_ref()).unwrap_or_default().kind) {
                (_, FieldKind::Password) => Some(CopiedReason::PasswordField),
                (Some(f), _) if f.elevated => Some(CopiedReason::ElevatedWindow),
                (Some(f), _) if f.shell => Some(CopiedReason::NoTextField),
                (_, FieldKind::NotEditable) => Some(CopiedReason::NoTextField),
                _ => None,
            };
            if let Some(reason) = reason {
                return Err(PasteError::new(reason, "no place for it"));
            }
            let line = if known.terminal { one_line(&text) } else { text.clone() };
            let options = PasteOptions {
                keys: known.keys,
                restore: settings.restore_clipboard,
                remote: known.remote,
            };
            self.desktop.paste(&line, options)
        });
        if let Err(e) = result {
            log::warn!("paste last: {e}");
            let reason = e.reason();
            let hidden = reason == CopiedReason::PasswordField;
            if !hidden {
                let _ = self.desktop.copy(&text);
            }
            let text = if hidden { String::new() } else { text };
            self.session().send(Event::SayCopied(Copy { text, entry_id: String::new(), reason }));
        }
    }

    // --- keeping --------------------------------------------------------

    pub(crate) fn known(&self, front: Option<&FrontApp>, settings: &Settings) -> Known {
        apps::look_up(front.unwrap_or(&FrontApp::default()), &settings.app_overrides)
    }

    fn count(&self, c: &Composed, ms: u64) {
        if !c.text.is_empty() {
            *self.last_text.lock() = Some(c.text.clone());
            if let Some(s) = self.store() {
                let _ = s.add_to_stats(count_words(&c.text), ms);
            }
        }
    }

    /// Writes the session to history. The caller tells the windows, and only
    /// after pasting: Uttered's own page may replace the box the text goes to.
    /// Returns the id of the entry, or an empty
    /// string if nothing is kept.
    fn save(&self, id: u64, status: Status, app: Option<String>, error: Option<&str>) -> String {
        let settings = self.settings();
        if settings.history.keep == Keep::Never || self.is_secret(id) {
            return String::new();
        }
        // One after the other, so that the second knows where the first has put
        // the recording.
        let _one = self.saving.lock();
        let Some((mut entry, path)) = self.records.with(id, |r| {
            let clip = r.clip.clone();
            let c = r.result.clone().unwrap_or_default();
            let known = apps::look_up(r.front.as_ref().unwrap_or(&FrontApp::default()), &settings.app_overrides);
            let name = app.or_else(|| r.front.as_ref().filter(|f| !f.shell).map(|_| known.name));
            let entry = HistoryEntry {
                id: r.entry_id.clone(),
                created_at: r.created_at,
                words: count_words(&c.text).into(),
                raw: c.raw,
                text: c.text,
                app: name,
                category: known.category,
                mode: r.mode.unwrap_or(Mode::Hold),
                duration_ms: clip.as_ref().map_or(0, |c| c.ms) as i64,
                model_id: settings.model_id.clone(),
                polished: c.polished,
                status,
                error: error.map(str::to_string),
                has_audio: false,
                edits: c.edits,
            };
            (entry, clip.and_then(|c| c.path))
        }) else {
            return String::new();
        };
        if entry.duration_ms < WORTH_AN_ENTRY as i64 && entry.text.is_empty() {
            return String::new();
        }
        // The only copy of words that never became text is kept in any case.
        let keep_audio = settings.history.keep_audio || status == Status::Failed;
        let sound = path.filter(|p| p.is_file());
        match self.put(&mut entry, sound.as_deref().filter(|_| keep_audio)) {
            Ok(kept) => {
                self.records.with(id, |r| {
                    r.audio_kept = kept.is_some();
                    r.file = None;
                    if let (Some(c), Some(path)) = (&mut r.clip, kept) {
                        c.path = Some(path);
                    }
                });
                entry.id
            }
            Err(_) => {
                // What could not be saved is not deleted: the sound stays where
                // recovery finds it at the next start, whatever the settings say.
                self.records.with(id, |r| r.audio_kept = sound.is_some());
                let mut message = String::from("This one could not be saved to History. Check that the disk is not full.");
                if sound.is_some() {
                    message.push_str(" The recording is kept and will be in History when Uttered next starts.");
                }
                let notice = Notice::new(NoticeCode::Internal, message);
                self.records.with(id, |r| r.after.push(notice));
                String::new()
            }
        }
    }

    /// Writes an entry and gives it its recording, which moves out of the
    /// folder where recovery looks. The entry comes first: until it is written,
    /// recovery is what keeps the recording safe. Returns where it is now.
    fn put(&self, entry: &mut HistoryEntry, from: Option<&Path>) -> Result<Option<PathBuf>> {
        let store = self.store_or_error()?;
        let Some(from) = from else {
            store.put_history(entry, None)?;
            return Ok(None);
        };
        let to = self.paths.audio.join(format!("{}.wav", entry.id));
        store.put_history(entry, Some(&to))?;
        if from == to {
            return Ok(Some(to));
        }
        // It belongs to an entry now, so the note has done its work.
        let _ = std::fs::remove_file(mic::private_note(from));
        let Err(e) = std::fs::rename(from, &to) else { return Ok(Some(to)) };
        // Something holds it, usually a scanner and only for a moment. The
        // entry names it where it is, so that recovery leaves it alone. One
        // that still has its first name gets its last one from recovery.
        let part = from.extension().is_some_and(|e| e == "part");
        store.put_history(entry, Some(&if part { from.with_extension("") } else { from.into() }))?;
        for ms in [20, 40, 80, 160] {
            std::thread::sleep(Duration::from_millis(ms));
            if std::fs::rename(from, &to).is_ok() {
                store.put_history(entry, Some(&to))?;
                return Ok(Some(to));
            }
        }
        log::warn!("a recording stays where it is: {e}");
        Ok(Some(from.into()))
    }

    fn save_cancelled(&self, id: u64) {
        if !self.save(id, Status::Cancelled, None, None).is_empty() {
            self.ui.history_changed();
        }
    }

    fn abandon(&self, tag: Tag, failed: bool) {
        // Dropping the live transcription stops it.
        drop(self.records.with(tag.id, |r| r.live.take()));
        if failed {
            log::error!("session: gave up on a recording");
            let id = self.save(tag.id, Status::Failed, None, Some(LATE));
            let mut notice = Notice::new(NoticeCode::ModelFailed, "That took too long, so Uttered stopped. Try again.");
            if !id.is_empty() {
                notice.message = "That took too long, so Uttered stopped. The recording is in History.".into();
                notice = notice.action(NoticeAction::Retry).entry(id);
                self.ui.history_changed();
            }
            self.session().send(Event::Failed { tag, notice });
        } else {
            self.save_cancelled(tag.id);
        }
    }

    fn forget(&self, id: u64) {
        let r = {
            let mut all = self.records.0.lock();
            let Some(r) = all.get_mut(&id) else { return };
            if r.closing || r.saving > 0 {
                r.given_up = true;
                return;
            }
            all.remove(&id)
        };
        let Some(r) = r.filter(|r| !r.audio_kept) else { return };
        if let Some(path) = r.clip.and_then(|c| c.path) {
            mic::erase(&path);
        }
    }

    /// Deletes what is left of passwords and of recordings that could not be
    /// deleted earlier, before anyone hears it.
    fn erase_private(&self) {
        for folder in [&self.paths.recordings, &self.paths.audio] {
            for note in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
                if note.extension().is_some_and(|e| e == "private") {
                    mic::erase(&note.with_extension("wav"));
                }
            }
        }
    }

    /// Puts recordings that a crash left behind into history (S20).
    pub fn recover(&self) {
        self.erase_private();
        let Some(store) = self.store().filter(|_| !self.history_paused()) else { return };
        let found = match uttered_engine::recover_recordings(&self.paths.recordings) {
            Ok(f) => f,
            Err(e) => return log::warn!("recovery: {:?}", e.kind()),
        };
        // One that could not be moved out of here has its entry already.
        let Ok(unnamed) = store.unnamed_audio(&self.paths.recordings, Duration::ZERO) else {
            return log::warn!("recovery: the history cannot be read");
        };
        let named = |p: &Path| p.extension().is_some_and(|e| e == "wav") && !unnamed.iter().any(|u| u == p);
        let settings = self.settings();
        let mut n = 0;
        // One with a note is of a password, and Windows did not let go of it a
        // moment ago. The note goes last, so look for it first.
        for r in found.into_iter().filter(|r| !named(&r.path) && !mic::private_note(&r.path).exists() && r.path.is_file()) {
            let ms = r.duration.as_millis() as u64;
            if settings.history.keep == Keep::Never || ms < WORTH_AN_ENTRY {
                remove(&r.path);
                continue;
            }
            let created = r.created.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
            let mut entry = HistoryEntry {
                id: new_id(),
                created_at: created,
                raw: String::new(),
                text: String::new(),
                app: None,
                category: Category::Other,
                mode: Mode::Hold,
                duration_ms: ms as i64,
                words: 0,
                model_id: settings.model_id.clone(),
                polished: false,
                status: Status::Failed,
                error: Some("Uttered closed before this was written. Retry to get the text.".into()),
                has_audio: true,
                edits: vec![],
            };
            if self.put(&mut entry, Some(&r.path)).is_ok() {
                n += 1;
            }
        }
        if n > 0 {
            log::info!("recovery: found {n} recordings");
            self.ui.history_changed();
        }
    }

    /// H3: transcribes the saved audio again and updates the entry.
    pub fn retry_history(&self, id: &str) -> Result<HistoryEntry> {
        let store = self.store_or_error()?;
        let gone = || AppError::new("notFound", "The recording for this entry is no longer there.");
        let (mut entry, audio) = store.history_entry(id)?.ok_or_else(gone)?;
        let audio = audio.filter(|a| a.exists()).ok_or_else(gone)?;
        let settings = self.settings();
        self.models.load(&settings.model_id);
        let t = self.models.get(MODEL_WAIT)?;
        let raw = t.transcribe_file(&audio, &self.hints(&settings))?.text;
        let options = self.clean_options(&settings, entry.category, false);
        let clean = uttered_text::clean(&raw, &options);
        if clean.text.is_empty() {
            return Err(AppError::new("nothingHeard", "No words were found in this recording."));
        }
        let was_ok = entry.status == Status::Ok;
        entry.raw = raw;
        entry.words = count_words(&clean.text).into();
        entry.edits = clean.edits.iter().map(edit).collect();
        entry.text = clean.text;
        entry.polished = false;
        entry.status = Status::Ok;
        entry.error = None;
        entry.model_id = settings.model_id.clone();
        // The person may have deleted it while the model was working.
        let there = store.update_history(&mut entry, settings.history.keep_audio)?;
        if !entry.has_audio {
            remove(&audio);
        }
        if !there {
            return Err(gone());
        }
        if !was_ok {
            let _ = store.add_to_stats(entry.words as u32, entry.duration_ms as u64);
        }
        self.ui.history_changed();
        Ok(entry)
    }

    fn sound(&self, s: Sound) {
        let settings = self.settings();
        // The sound would be in the recording of the meeting (N12).
        if settings.sounds && !self.meetings.is_recording() {
            let quiet = settings.quiet_in_calls;
            tone::play(s, settings.sound_volume as f32, move || quiet && crate::call::in_call());
        }
    }
}

/// I9: says why nothing was inserted, and nothing else.
fn password_field() -> Outcome {
    Outcome::Copied(Copy { text: String::new(), entry_id: String::new(), reason: CopiedReason::PasswordField })
}

/// The shortcut keys went down again before the text could go in.
struct KeysHeld;

impl From<&Recording> for Clip {
    fn from(r: &Recording) -> Self {
        Self {
            // When the disk is full there may be a path without a file.
            path: r.path.is_file().then(|| r.path.clone()),
            ms: r.duration.as_millis() as u64,
            silent: r.silent,
            microphone: r.microphone.clone(),
        }
    }
}

fn remove(path: &Path) {
    if let Err(e) = std::fs::remove_file(path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            log::warn!("a recording could not be deleted: {e}");
        }
    }
}

/// I10: a line break in a terminal runs the line.
fn one_line(text: &str) -> String {
    text.split(['\n', '\r']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

pub(crate) fn tone_for(s: &Settings, c: Category) -> Tone {
    match c {
        Category::Personal => s.styles.personal,
        Category::Work => s.styles.work,
        Category::Email => s.styles.email,
        Category::Other | Category::Code => s.styles.other,
    }
}

/// Between two types with the same names, ours and the text crate's.
fn convert<A: serde::Serialize, B: serde::de::DeserializeOwned + Default>(a: &A) -> B {
    serde_json::to_value(a).ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

pub(crate) fn edit(e: &uttered_text::Edit) -> Edit {
    let kind = serde_json::to_value(e.kind).ok().and_then(|v| serde_json::from_value(v).ok());
    Edit { kind: kind.unwrap_or(EditKind::Style), from: e.from.clone(), to: e.to.clone(), at: Some(e.at) }
}

fn internal() -> Notice {
    Notice::new(NoticeCode::Internal, "Something went wrong with this recording. Try again.")
}

fn mic_silent(name: &str) -> Notice {
    let which = if name.is_empty() { "The microphone".into() } else { format!("\"{name}\"") };
    Notice::new(NoticeCode::MicSilent, format!("{which} is on but gives no sound. Check that it is not muted, or choose another."))
        .action(NoticeAction::OpenSettings)
}

/// The engine's own words, with the button that helps.
fn notice_for(e: &EngineError, action: Option<NoticeAction>) -> Notice {
    let code = serde_json::from_value(e.notice_code().into()).unwrap_or(NoticeCode::Internal);
    let action = action.or(match code {
        NoticeCode::MicMissing => Some(NoticeAction::OpenSettings),
        NoticeCode::MicBlocked => Some(NoticeAction::OpenPermissions),
        NoticeCode::ModelMissing => Some(NoticeAction::OpenModels),
        _ => None,
    });
    Notice { code, message: e.message().to_string(), action, entry_id: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review 20: with a full disk the "file" is the recordings folder, which
    /// must be neither renamed nor deleted.
    #[test]
    fn a_recording_without_a_file_has_no_path() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("rec-1-1.wav");
        std::fs::write(&file, b"x").unwrap();
        let recording = |path: &Path| Recording {
            path: path.into(),
            duration: Duration::from_secs(2),
            microphone: "m".into(),
            silent: false,
            interrupted: None,
            not_saved: None,
            missed: Duration::ZERO,
        };
        assert_eq!(Clip::from(&recording(dir.path())).path, None);
        assert_eq!(Clip::from(&recording(&dir.path().join("gone.wav"))).path, None);
        assert_eq!(Clip::from(&recording(&file)).path, Some(file));
    }

    #[test]
    fn terminals_get_one_line() {
        assert_eq!(one_line("a\r\n\r\n  b\nc\n"), "a b c");
    }
}
