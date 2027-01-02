//! The whole app without its windows. The Tauri side calls into [`Core`] and
//! implements [`Ui`].
use crate::desktop::{Desktop, KeysInUse};
use crate::keys::{Bindings, KeyNews, KeySink, Keyboard};
use crate::meeting::Meetings;
use crate::mic::{FakeSource, Mic};
use crate::model::*;
use crate::models::Models;
use crate::pipeline::{Pipeline, Records};
use crate::polish::Provided;
use crate::session::{self, Event, Handle, Slot};
use crate::settings::SettingsFile;
use crate::store::{Opened, Store, AUDIO_AGE};
use crate::{files, keychain, keys};
use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::{Relaxed, SeqCst}};
use std::time::Duration;
use std::sync::{Arc, OnceLock};

/// Where things are kept.
#[derive(Debug, Clone)]
pub struct Paths {
    pub data: PathBuf,
    pub settings: PathBuf,
    pub database: PathBuf,
    /// Where a recording is written while it is made.
    pub recordings: PathBuf,
    /// Recordings that belong to a history entry.
    pub audio: PathBuf,
    /// A folder for each meeting. Never the one for recordings: whatever lies
    /// there after a crash becomes a history entry.
    pub meetings: PathBuf,
    pub models: PathBuf,
    /// Models that write the notes of meetings.
    pub writers: PathBuf,
    pub log: PathBuf,
}

impl Paths {
    pub fn in_folder(data: &Path) -> Self {
        Self {
            data: data.into(),
            settings: data.join("settings.json"),
            database: data.join("uttered.db"),
            recordings: data.join("recordings"),
            audio: data.join("audio"),
            meetings: data.join("meetings"),
            models: data.join("models"),
            writers: data.join("writers"),
            log: data.join("uttered.log"),
        }
    }

    pub fn create(&self) -> std::io::Result<()> {
        files::private_dir(&self.data)?;
        files::private_dir(&self.recordings)?;
        files::private_dir(&self.audio)?;
        files::private_dir(&self.meetings)?;
        files::private_dir(&self.models)
    }
}

/// What the windows have to show. Calls come from any thread.
pub trait Ui: Send + Sync {
    fn session(&self, state: &SessionState);
    fn level(&self, level: &uttered_engine::Level);
    fn history_changed(&self);
    fn settings_changed(&self, settings: &Settings);
    fn shortcut_captured(&self, shortcut: &str);

    // Meetings. They come from a thread of their own, in order.
    fn meeting(&self, _: &MeetingState) {}
    /// Ten times a second while a meeting is recorded.
    fn meeting_level(&self, _: &MeetingLevel) {}
    fn meeting_lines(&self, _: &MeetingLines) {}
    fn meetings_changed(&self) {}
    /// A note was made or deleted together with a meeting.
    fn notes_changed(&self) {}
}

pub struct Options {
    pub desktop: Arc<dyn Desktop>,
    pub fake_audio: FakeSource,
    /// Off in tests that press no keys.
    pub keyboard: bool,
}

/// While a shortcut is captured, no key reaches any app. The page ends that
/// itself after a while, but a page can hang.
const CAPTURE_LIMIT: Duration = Duration::from_secs(20);

/// A switch that goes off by itself.
#[derive(Default)]
struct Limited(Arc<AtomicU32>);

impl Limited {
    fn set(&self, on: bool, limit: Duration, act: impl Fn(bool) + Send + 'static) {
        let turn = self.0.fetch_add(1, SeqCst) + 1;
        act(on);
        if on {
            let latest = self.0.clone();
            std::thread::spawn(move || {
                std::thread::sleep(limit);
                if latest.load(SeqCst) == turn {
                    act(false);
                }
            });
        }
    }
}

pub struct Core {
    capture: Limited,
    pub paths: Paths,
    pub ui: Arc<dyn Ui>,
    pub desktop: Arc<dyn Desktop>,
    pub models: Models,
    pub writers: crate::writing::Writers,
    pub(crate) mic: Mic,
    pub(crate) meetings: Meetings,
    pub(crate) records: Records,
    /// Held while an entry and its recording are put into history.
    pub(crate) saving: Mutex<()>,
    pub(crate) last_text: Mutex<Option<String>>,
    pub(crate) keys_in_use: KeysInUse,
    /// Held while Enter is still to be pressed after a text.
    pub(crate) inserting: Mutex<()>,
    /// The person knows that the chosen microphone is missing.
    pub(crate) told_fallback: AtomicBool,
    settings: Mutex<SettingsFile>,
    store: Option<Store>,
    session: OnceLock<Handle>,
    keyboard: OnceLock<Keyboard>,
    /// Why shortcuts do not work, if they do not.
    keys_problem: Mutex<Option<String>>,
    media: Mutex<crate::media::Media>,
}

impl Core {
    pub fn start(paths: Paths, ui: Arc<dyn Ui>, options: Options) -> Result<Arc<Self>> {
        paths.create().map_err(|e| {
            log::error!("folders: {e}");
            AppError::new("disk", "Uttered could not create its data folder. Check that the disk is not full.")
        })?;
        let mut start_notices = Vec::new();
        let first_run = !paths.settings.exists();
        let (mut settings, _) = SettingsFile::open(&paths.settings);
        if let Some(message) = settings.pause_history() {
            start_notices.push(Notice::new(NoticeCode::Internal, message).action(NoticeAction::OpenSettings));
        }
        let store = match Store::open(&paths.database) {
            Ok((s, opened)) => {
                if let Opened::Damaged(_) = opened {
                    start_notices.push(Notice::new(NoticeCode::Internal, "The history file was damaged, so Uttered started a new one. The old file was kept."));
                }
                Some(s)
            }
            Err(e) => {
                start_notices.push(Notice::new(NoticeCode::Internal, format!("{} Dictation still works, but nothing is saved.", e.message)));
                None
            }
        };
        let sound = store.as_ref().is_some_and(|s| s.meetings().unwrap_or_default().iter().any(|m| m.audio));
        if sound {
            settings.there_is_sound();
        }
        if sound && settings.sound_paused() {
            let message = "Uttered no longer knows how long to keep the sound of your meetings, so it keeps all of it until you choose that again in settings.";
            start_notices.push(Notice::new(NoticeCode::Internal, message).action(NoticeAction::OpenMeetings));
        }
        let models = Models::open(&paths.models)?;
        let writers = crate::writing::Writers::open(&paths.writers)?;
        if first_run {
            // Offer the model that suits the language of the computer.
            let id = models.recommended(&settings.get().language);
            let _ = settings.patch(&serde_json::json!({ "modelId": id }));
        }

        // The microphone thread reports to a core that does not exist yet.
        let me: Arc<OnceLock<std::sync::Weak<Core>>> = Arc::default();
        let to = me.clone();
        let mic = Mic::new(
            paths.recordings.clone(),
            Arc::new(move |id, news| {
                if let Some(core) = to.get().and_then(std::sync::Weak::upgrade) {
                    core.mic_news(id, news);
                }
            }),
            options.fake_audio,
        );
        let keys_in_use = KeysInUse::default();
        options.desktop.watch_keys(keys_in_use.clone());
        let core = Arc::new(Self {
            capture: Limited::default(),
            paths,
            ui,
            desktop: options.desktop,
            models,
            writers,
            mic,
            meetings: Meetings::default(),
            records: Records::default(),
            saving: Mutex::new(()),
            last_text: Mutex::default(),
            keys_in_use,
            inserting: Mutex::new(()),
            told_fallback: AtomicBool::new(false),
            settings: Mutex::new(settings),
            store,
            session: OnceLock::new(),
            keyboard: OnceLock::new(),
            keys_problem: Mutex::default(),
            media: Mutex::default(),
        });
        let _ = me.set(Arc::downgrade(&core));

        let has_key = keychain::get().is_some();
        if core.settings().polish.has_key != has_key {
            let _ = core.settings.lock().set_has_key(has_key);
        }
        let s = core.settings();
        let theirs = core.clone();
        let handle = session::runner::spawn(s.double_tap_hands_free, move |_| Pipeline::new(theirs));
        let _ = core.session.set(handle);

        // Before anything can start a recording: a running one looks the same.
        core.recover();

        if options.keyboard {
            let to = Arc::downgrade(&core);
            let sink: KeySink = Arc::new(move |news| {
                let Some(core) = to.upgrade() else { return };
                match news {
                    KeyNews::Session(e) => {
                        if e == Event::Away {
                            // A8: a microphone kept ready is let go before sleep.
                            core.mic.close();
                        }
                        core.session().send(e);
                    }
                    KeyNews::Back => {
                        core.mic.back();
                        core.session().send(Event::Back);
                    }
                    KeyNews::Captured(s) => core.ui.shortcut_captured(&s),
                    KeyNews::Unavailable(why) => {
                        log::warn!("keys: not available");
                        *core.keys_problem.lock() = Some(why.clone());
                        if core.session.get().is_some() {
                            core.session().send(Event::Say(
                                Notice::new(NoticeCode::Accessibility, why).action(NoticeAction::OpenPermissions),
                            ));
                        }
                    }
                }
            });
            let _ = core.keyboard.set(Keyboard::start(Bindings::new(&s.shortcuts), sink));
        }
        core.mic.setup(s.microphone_id.clone(), s.keep_mic_ready);
        if core.models.has(&s.model_id) {
            core.models.load(&s.model_id);
        }
        let to = Arc::downgrade(&core);
        core.models.on_health_change(move || {
            // The windows read the list of models again when settings arrive.
            if let Some(core) = to.upgrade() {
                core.ui.settings_changed(&core.settings());
            }
        });
        let to = Arc::downgrade(&core);
        core.models.recheck_marked(&s.model_id, move |id| {
            if let Some(core) = to.upgrade().filter(|c| c.settings().model_id == id) {
                core.models.load(id);
            }
        });
        core.start_meetings();
        for n in start_notices {
            core.session().send(Event::Say(n));
        }
        let later = core.clone();
        std::thread::Builder::new()
            .name("housekeeping".into())
            .spawn(move || loop {
                later.tidy();
                later.tidy_meetings();
                std::thread::sleep(std::time::Duration::from_secs(24 * 3600));
            })
            .map_err(|_| AppError::new("internal", "Uttered could not start. Restart the computer."))?;
        Ok(core)
    }

    pub fn session(&self) -> &Handle {
        self.session.get().expect("set in start")
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().get().clone()
    }

    pub fn store(&self) -> Option<&Store> {
        self.store.as_ref()
    }

    pub fn store_or_error(&self) -> Result<&Store> {
        self.store().ok_or_else(|| {
            AppError::new("storage", "Uttered could not open its data. Restart it, and check that the disk is not full.")
        })
    }

    pub fn keys_problem(&self) -> Option<String> {
        self.keys_problem.lock().clone()
    }

    pub fn update_settings(&self, patch: &serde_json::Value) -> Result<Settings> {
        let before = self.settings();
        let other = patch.get("modelId").and_then(|id| id.as_str()).is_some_and(|id| id != before.model_id);
        if other && self.models.is_held() {
            return Err(crate::models::in_use());
        }
        let (now, chosen) = {
            let mut settings = self.settings.lock();
            let paused = settings.sound_paused();
            (settings.patch(patch)?, paused && !settings.sound_paused())
        };
        self.apply(&before, &now);
        if chosen {
            // Also if the choice is what the settings said meanwhile.
            self.tidy_meetings();
        }
        Ok(now)
    }

    pub fn set_polish_key(&self, key: Option<&str>) -> Result<Settings> {
        let mut settings = self.settings.lock();
        keychain::set(key)?;
        let now = settings.set_has_key(keychain::get().is_some())?;
        drop(settings);
        self.ui.settings_changed(&now);
        Ok(now)
    }

    fn apply(&self, before: &Settings, now: &Settings) {
        if before == now {
            return;
        }
        if before.shortcuts != now.shortcuts {
            if let Some(k) = self.keyboard.get() {
                k.set_bindings(Bindings::new(&now.shortcuts));
            }
        }
        if before.double_tap_hands_free != now.double_tap_hands_free {
            self.session().set_double_tap(now.double_tap_hands_free);
        }
        if (&before.microphone_id, before.keep_mic_ready) != (&now.microphone_id, now.keep_mic_ready) {
            self.told_fallback.store(false, Relaxed);
            self.mic.setup(now.microphone_id.clone(), now.keep_mic_ready);
        }
        if before.model_id != now.model_id && self.models.has(&now.model_id) {
            self.models.load(&now.model_id);
        }
        if before.history != now.history {
            self.tidy();
        }
        if before.meetings.keep_audio_days != now.meetings.keep_audio_days {
            self.tidy_meetings();
        }
        if before.meetings.writer != now.meetings.writer {
            self.meetings.look_for_writing();
        }
        self.ui.settings_changed(now);
    }

    /// Nobody knows how long history may be kept, so none of it is touched.
    pub(crate) fn history_paused(&self) -> bool {
        self.settings.lock().history_paused()
    }

    /// How many days the sound of a meeting is kept, or `None` while nobody
    /// knows. Then none is deleted.
    pub(crate) fn sound_days(&self) -> Option<u32> {
        let s = self.settings.lock();
        (!s.sound_paused()).then(|| s.get().meetings.keep_audio_days)
    }

    /// How long history may be kept, or `None` while nobody knows. A pause and
    /// what the settings say meanwhile ("never") are read under one lock, so
    /// one can never be seen without the other, whatever is called when.
    fn retention(&self) -> Option<(Keep, bool)> {
        let s = self.settings.lock();
        (!s.history_paused()).then(|| (s.get().history.keep, s.get().history.keep_audio))
    }

    /// The only place that deletes entries because of their age.
    pub(crate) fn tidy(&self) {
        let Some((keep, keep_audio)) = self.retention() else { return };
        if let Some(store) = self.store() {
            if store.tidy(keep, keep_audio).unwrap_or(false) {
                self.ui.history_changed();
            }
            self.sweep(if keep == Keep::Never { std::time::Duration::ZERO } else { AUDIO_AGE });
        }
    }

    /// Deletes recordings in the history folder that no entry names.
    fn sweep(&self, age: std::time::Duration) {
        let Some(store) = self.store() else { return };
        for path in store.unnamed_audio(&self.paths.audio, age).unwrap_or_default() {
            log::info!("history: deleting a recording without an entry");
            let _ = std::fs::remove_file(path);
        }
    }

    /// Everything goes, also the sound of what could not be saved and waits for
    /// the next start. Only what is being worked on stays.
    pub fn clear_history(&self) -> Result<()> {
        let store = self.store_or_error()?;
        store.clear_history()?;
        self.sweep(std::time::Duration::ZERO);
        let waiting = store.unnamed_audio(&self.paths.recordings, std::time::Duration::ZERO).unwrap_or_default();
        for path in waiting.iter().filter(|p| !self.records.needs(p)) {
            crate::mic::erase(path);
        }
        Ok(())
    }

    /// The provider as it is now, not as it was when the recording began. The
    /// lock keeps a key from being read next to another provider's address.
    pub(crate) fn provided(&self) -> Provided {
        let settings = self.settings.lock();
        let polish = settings.get().polish.clone();
        let key = polish.has_key.then(keychain::get).flatten();
        Provided { settings: polish, key }
    }

    pub fn test_polish(&self) -> PolishTest {
        let (ok, ms, message) = crate::polish::test(&self.provided());
        PolishTest { ok, ms, message }
    }

    pub fn validate_shortcut(&self, shortcut: &str, slot: &str) -> ShortcutCheck {
        let mut check = keys::validate(shortcut, slot, &self.settings().shortcuts);
        if check.ok && self.keyboard.get().is_some_and(|k| k.taken(shortcut)) {
            check.message = Some("Another program uses these keys too, so both may react.".into());
        }
        check
    }

    pub fn capture_shortcut(self: &Arc<Self>, on: bool) -> Result<()> {
        if let Some(why) = self.keys_problem().filter(|_| on) {
            return Err(AppError::new("accessibility", why));
        }
        let core = self.clone();
        self.capture.set(on, CAPTURE_LIMIT, move |on| {
            if let Some(k) = core.keyboard.get() {
                k.set_capturing(on);
            }
        });
        Ok(())
    }

    pub(crate) fn keyboard_session(&self, on: bool) {
        if let Some(k) = self.keyboard.get() {
            k.set_session(on);
        }
    }

    pub(crate) fn still_held(&self, slot: Slot) -> Option<bool> {
        self.keyboard.get()?.still_held(slot)
    }

    pub(crate) fn media(&self, recording: bool) {
        if recording && self.settings().pause_media && !self.meetings.is_recording() {
            self.media.lock().pause();
        } else if !recording {
            self.media.lock().resume();
        }
    }

    pub fn test_microphone(&self, on: bool) {
        self.mic.test(on);
    }

    pub fn preview_cleanup(&self, raw: &str, category: Category, tone: Option<Tone>) -> CleanupPreview {
        let mut s = self.settings();
        if let Some(t) = tone {
            s.styles = Styles { personal: t, work: t, email: t, other: t };
        }
        let r = uttered_text::clean(raw, &self.clean_options(&s, category, false));
        CleanupPreview { text: r.text, edits: r.edits.iter().map(crate::pipeline::edit).collect() }
    }

    /// Before the program ends: nothing of ours stays on the clipboard, and a
    /// meeting that is being recorded is closed.
    pub fn shut_down(&self) {
        self.desktop.settle();
        self.close_meetings();
        self.media.lock().quit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review 22: a page that hangs must not leave the keyboard dead.
    #[test]
    fn a_limited_switch_goes_off_by_itself_but_not_someone_elses() {
        let s = Limited::default();
        let log = Arc::<Mutex<Vec<bool>>>::default();
        let set = |on, ms| {
            let log = log.clone();
            s.set(on, Duration::from_millis(ms), move |on| log.lock().push(on));
        };
        set(true, 60);
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(*log.lock(), [true, false]);
        log.lock().clear();
        set(true, 60);
        set(false, 0);
        set(true, 400);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(*log.lock(), [true, false, true], "the first limit does not end the second capture");
    }
}
