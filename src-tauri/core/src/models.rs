//! Speech models: which are there, and the one that is loaded.
use crate::model::*;
use parking_lot::{Condvar, Mutex};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use uttered_engine as engine;
use uttered_engine::{
    CancelToken, EngineError, ErrorKind, Health, InstalledModel, LineMaker, ModelState, ModelStore, Recognizer,
    Transcriber, COULD_NOT_OPEN,
};

/// The downloads that run, of speech models or of writing models.
#[derive(Clone, Default)]
pub(crate) struct Downloads(Arc<Mutex<HashMap<String, CancelToken>>>);

impl Downloads {
    /// Runs `fetch` on a thread of its own, unless this one is on its way
    /// already. `done` runs on that thread at the very end.
    pub fn start<T>(
        &self,
        kind: &'static str,
        id: &str,
        fetch: impl FnOnce(&str, &CancelToken) -> Result<T, EngineError> + Send + 'static,
        done: impl FnOnce(bool) + Send + 'static,
    ) -> Result<()> {
        let cancel = CancelToken::new();
        {
            let mut d = self.0.lock();
            if d.contains_key(id) {
                return Ok(());
            }
            d.insert(id.into(), cancel.clone());
        }
        let (all, name) = (self.clone(), id.to_string());
        std::thread::Builder::new()
            .name("download".into())
            .spawn(move || {
                let result = fetch(&name, &cancel);
                all.0.lock().remove(&name);
                if let Err(e) = &result {
                    log::warn!("{kind}: download of {name} ended: {:?}", e.kind());
                }
                done(result.is_ok());
            })
            .map(drop)
            .map_err(|_| {
                self.0.lock().remove(id);
                AppError::new("internal", "The download could not start. Restart Uttered.")
            })
    }

    pub fn cancel(&self, id: &str) {
        if let Some(c) = self.0.lock().get(id) {
            c.cancel();
        }
    }
}

enum Loaded {
    Nothing,
    Loading(String),
    Ready(String, Transcriber),
    Failed(String, EngineError),
}

/// Loads the copy of a model that writes down meetings.
pub type OpenSecond = Box<dyn FnOnce() -> Result<LineMaker, EngineError> + Send>;
type Pretend = dyn Fn() -> Box<dyn Recognizer> + Send + Sync;

type Open = dyn Fn(&InstalledModel) -> Result<Transcriber, EngineError> + Send + Sync;

/// The slow, outside parts, which tests replace.
struct Hooks {
    open: Box<Open>,
    /// Runs before each block a file check reads.
    reading: Box<dyn Fn() + Send + Sync>,
}

impl Default for Hooks {
    fn default() -> Self {
        Self {
            open: Box::new(|m| engine::load(m).and_then(Transcriber::new)),
            reading: Box::new(|| {}),
        }
    }
}

struct Inner {
    store: ModelStore,
    hooks: Hooks,
    /// Told when a check changed what can be said about a model.
    health_changed: OnceLock<Box<dyn Fn() + Send + Sync>>,
    loaded: Mutex<Loaded>,
    changed: Condvar,
    downloads: Downloads,
    /// The model that a meeting needs until it is written down.
    held: Mutex<Option<String>>,
    /// Instead of a real second copy, for tests.
    pretend: Mutex<Option<Arc<Pretend>>>,
}

/// N27a.
pub(crate) fn in_use() -> AppError {
    AppError::new("meetingBusy", "A meeting is being written down with this speech model. Try again when that is done.")
}

#[derive(Clone)]
pub struct Models(Arc<Inner>);

impl Models {
    pub fn open(dir: &Path) -> Result<Self> {
        Ok(Self::with(ModelStore::open(dir)?, Hooks::default()))
    }

    fn with(store: ModelStore, hooks: Hooks) -> Self {
        Self(Arc::new(Inner {
            store,
            hooks,
            health_changed: OnceLock::new(),
            loaded: Mutex::new(Loaded::Nothing),
            changed: Condvar::new(),
            downloads: Downloads::default(),
            held: Mutex::default(),
            pretend: Mutex::default(),
        }))
    }

    /// Calls `then` whenever a check of a model's files has finished with an
    /// answer, from the thread that ran it. Set once.
    pub fn on_health_change(&self, then: impl Fn() + Send + Sync + 'static) {
        let _ = self.0.health_changed.set(Box::new(then));
    }

    /// Looks again, in the background, at models marked broken without proof
    /// (version 0.1.0 did that after any failed load). `recovered` runs for
    /// each one whose files turn out to be fine.
    pub fn recheck_marked(&self, first: &str, recovered: impl Fn(&str) + Send + 'static) {
        let mut ids = self.0.store.unconfirmed_marks();
        if ids.is_empty() {
            return;
        }
        ids.sort_by_key(|id| *id != first);
        let me = self.clone();
        let _ = std::thread::Builder::new().name("model-check".into()).spawn(move || {
            for id in ids {
                let health = me.check(id);
                if health == Health::Intact {
                    log::info!("model: {id} was marked broken but its files are fine");
                    recovered(id);
                }
            }
        });
    }

    /// Whether this model's files are being looked at right now.
    pub fn checking(&self, id: &str) -> bool {
        self.0.store.checking(id)
    }

    fn check(&self, id: &str) -> Health {
        let health = self.0.store.check_with(id, &self.0.hooks.reading);
        log::info!("model: {id} checked: {health:?}");
        {
            let mut l = self.0.loaded.lock();
            if let Loaded::Failed(i, e) = &mut *l {
                if i == id && health == Health::Damaged {
                    if let Err(damaged) = self.0.store.installed(id) {
                        *e = damaged;
                    }
                }
            }
        }
        if health != Health::Unknown {
            if let Some(then) = self.0.health_changed.get() {
                then();
            }
        }
        health
    }

    /// Uses this recogniser instead of a downloaded model.
    pub fn preload(&self, t: Transcriber) {
        *self.0.loaded.lock() = Loaded::Ready("test".into(), t);
        self.0.changed.notify_all();
    }

    pub fn list(&self, active: &str, language: &str) -> Vec<engine::ModelInfo> {
        self.0.store.list(Some(active), spoken(language).as_deref())
    }

    pub fn recommended(&self, language: &str) -> &'static str {
        self.0.store.recommended_id(spoken(language).as_deref())
    }

    pub fn has(&self, id: &str) -> bool {
        matches!(&*self.0.loaded.lock(), Loaded::Ready(..)) || self.0.store.installed(id).is_ok()
    }

    /// Loads a model in the background, unless it is loaded already. Until then
    /// recordings are kept and transcribed once it is ready.
    pub fn load(&self, id: &str) {
        {
            let mut l = self.0.loaded.lock();
            if matches!(&*l, Loaded::Loading(i) | Loaded::Ready(i, _) if i == id || i == "test") {
                return;
            }
            *l = Loaded::Loading(id.into());
        }
        let (me, id) = (self.clone(), id.to_string());
        let _ = std::thread::Builder::new().name("model".into()).spawn(move || {
            let started = std::time::Instant::now();
            let result = me.0.store.installed(&id).and_then(|m| (me.0.hooks.open)(&m));
            let mut l = me.0.loaded.lock();
            // Another model may have been chosen meanwhile.
            if !matches!(&*l, Loaded::Loading(i) if *i == id) {
                return;
            }
            let mut suspect = false;
            *l = match result {
                Ok(t) => {
                    t.warm_up();
                    log::info!("model: {id} loaded in {} ms", started.elapsed().as_millis());
                    Loaded::Ready(id.clone(), t)
                }
                Err(mut e) => {
                    log::error!("model: {id} did not load: {:?}", e.kind());
                    suspect = e.kind() == ErrorKind::ModelFailed;
                    // Do not ask for a download that the files do not call for.
                    if ModelStore::says_damaged(&e) && me.0.store.installed(&id).is_ok() {
                        e = EngineError::new(ErrorKind::ModelFailed, COULD_NOT_OPEN);
                    }
                    Loaded::Failed(id.clone(), e)
                }
            };
            me.0.changed.notify_all();
            drop(l);
            // Nobody waits for this: they have their answer already.
            if suspect {
                me.check(&id);
            }
        });
    }

    fn unload(&self, id: &str) {
        let mut l = self.0.loaded.lock();
        if matches!(&*l, Loaded::Loading(i) | Loaded::Ready(i, _) | Loaded::Failed(i, _) if i == id) {
            *l = Loaded::Nothing;
        }
    }

    /// The loaded model, waiting for it if it is on its way.
    pub fn get(&self, wait: Duration) -> Result<Transcriber, EngineError> {
        let mut l = self.0.loaded.lock();
        let end = std::time::Instant::now() + wait;
        loop {
            match &*l {
                Loaded::Ready(_, t) => return Ok(t.clone()),
                Loaded::Failed(_, e) => return Err(e.clone()),
                Loaded::Nothing => {
                    return Err(EngineError::new(ErrorKind::ModelMissing, "Download a speech model first."))
                }
                Loaded::Loading(_) => {
                    if self.0.changed.wait_until(&mut l, end).timed_out() {
                        return Err(EngineError::new(
                            ErrorKind::ModelFailed,
                            "The speech model is taking too long to load. Restart Uttered, or choose a smaller model.",
                        ));
                    }
                }
            }
        }
    }

    /// The model if it can be used this instant.
    pub fn now(&self) -> Option<Transcriber> {
        match &*self.0.loaded.lock() {
            Loaded::Ready(_, t) => Some(t.clone()),
            _ => None,
        }
    }

    /// Starts a download. `progress` runs on its thread, `done` at the very end.
    pub fn download(
        &self,
        id: &str,
        progress: impl Fn(engine::DownloadProgress) + Send + Sync + 'static,
        done: impl FnOnce(bool) + Send + 'static,
    ) -> Result<()> {
        let me = self.clone();
        self.0.downloads.start("model", id, move |id, cancel| me.0.store.download(id, cancel, &progress), done)
    }

    pub fn cancel_download(&self, id: &str) {
        self.0.downloads.cancel(id);
    }

    // --- for meetings ---------------------------------------------------

    /// The model to write down a meeting with: the one for dictation if it can
    /// tell when each word was said, otherwise the best one on the disk that
    /// can. `None` if there is none (N19a).
    pub fn for_meetings(&self, settings: &Settings) -> Option<String> {
        if self.0.pretend.lock().is_some() {
            return Some("test".into());
        }
        let can = |id: &str| engine::gives_word_times(id) && self.0.store.installed(id).is_ok();
        if can(&settings.model_id) {
            return Some(settings.model_id.clone());
        }
        let language = spoken(&settings.language).unwrap_or_default();
        let code = language.split(['-', '_']).next().unwrap_or_default().to_lowercase();
        self.list(&settings.model_id, &settings.language)
            .into_iter()
            .filter(|m| m.state == ModelState::Ready && can(&m.id))
            .max_by_key(|m| (code.is_empty() || m.languages.iter().any(|l| *l == code), m.recommended, m.accuracy))
            .map(|m| m.id)
    }

    /// Nobody may delete or change models until [`Self::let_go`].
    pub(crate) fn hold(&self, id: &str) {
        *self.0.held.lock() = Some(id.into());
    }

    pub(crate) fn let_go(&self) {
        *self.0.held.lock() = None;
    }

    pub(crate) fn is_held(&self) -> bool {
        self.0.held.lock().is_some()
    }

    /// How to load the copy for meetings. The caller does it, on its own thread.
    pub(crate) fn second(&self, settings: &Settings) -> Result<OpenSecond, EngineError> {
        let held = self.0.held.lock().clone();
        let id = held.or_else(|| self.for_meetings(settings)).ok_or_else(|| {
            EngineError::new(ErrorKind::ModelMissing, "Writing down a meeting needs one of the Parakeet speech models. Download one, then try again.")
        })?;
        self.hold(&id);
        if let Some(pretend) = self.0.pretend.lock().clone() {
            return Ok(Box::new(move || Ok(LineMaker::new(pretend()))));
        }
        let model = self.0.store.installed(&id)?;
        Ok(Box::new(move || LineMaker::load(&model)))
    }

    /// Meetings are written down by this recogniser instead of a real one.
    #[doc(hidden)]
    pub fn pretend_second(&self, make: impl Fn() -> Box<dyn Recognizer> + Send + Sync + 'static) {
        *self.0.pretend.lock() = Some(Arc::new(make));
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        if self.0.held.lock().as_deref() == Some(id) {
            return Err(in_use());
        }
        self.unload(id);
        Ok(self.0.store.delete(id)?)
    }

    pub fn fits_language(&self, id: &str) -> Vec<String> {
        self.0.store.list(None, None).into_iter().find(|m| m.id == id).map_or(vec![], |m| m.languages)
    }
}

/// The language in the settings, or the system's if they say "auto".
fn spoken(setting: &str) -> Option<String> {
    if setting != "auto" {
        return Some(setting.to_string());
    }
    system_language()
}

#[cfg(target_os = "windows")]
fn system_language() -> Option<String> {
    let mut name = [0u16; 85];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut name) };
    (n > 1).then(|| String::from_utf16_lossy(&name[..n as usize - 1]))
}

#[cfg(not(target_os = "windows"))]
fn system_language() -> Option<String> {
    let lang = std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")).ok()?;
    let code = lang.split(['.', '@']).next()?.replace('_', "-");
    (code.len() >= 2 && code != "POSIX").then_some(code).filter(|c| c != "C")
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::fs;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
    use std::sync::mpsc;
    use uttered_engine::{Hints, ModelState, Recognizer, Transcript};

    const WAIT: Duration = Duration::from_secs(20);
    const WEIGHTS: &[u8] = b"weights as published";

    struct Silent;
    impl Recognizer for Silent {
        fn transcribe(&mut self, _: &[f32], _: &Hints) -> Result<Transcript, EngineError> {
            Ok(Transcript::default())
        }
    }

    /// Models with one made-up model on disk, a recogniser that fails on
    /// demand, and a file check that says what it is doing.
    struct Room {
        models: Models,
        dir: tempfile::TempDir,
        fails: Arc<AtomicBool>,
        blocks: Arc<AtomicU32>,
        /// Hears of every finished check that had an answer.
        checked: mpsc::Receiver<()>,
        /// While this is held, a check stops before its next block.
        hold: Arc<Mutex<()>>,
    }

    fn room() -> Room {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("tiny")).unwrap();
        fs::write(dir.path().join("tiny/weights.bin"), WEIGHTS).unwrap();
        let hash: String = Sha256::digest(WEIGHTS).iter().map(|b| format!("{b:02x}")).collect();
        let store = engine::test_model(
            dir.path(),
            &[("weights.bin", WEIGHTS.len() as u64, Box::leak(hash.into_boxed_str()))],
        )
        .unwrap();
        let (fails, blocks, hold) =
            (Arc::new(AtomicBool::new(true)), Arc::new(AtomicU32::new(0)), Arc::new(Mutex::new(())));
        let (failing, counting, held) = (fails.clone(), blocks.clone(), hold.clone());
        let hooks = Hooks {
            open: Box::new(move |_| {
                if failing.load(SeqCst) {
                    Err(EngineError::new(ErrorKind::ModelFailed, COULD_NOT_OPEN))
                } else {
                    Transcriber::new(Box::new(Silent))
                }
            }),
            reading: Box::new(move || {
                counting.fetch_add(1, SeqCst);
                drop(held.lock());
            }),
        };
        let models = Models::with(store, hooks);
        let (tell, checked) = mpsc::channel();
        models.on_health_change(move || {
            let _ = tell.send(());
        });
        Room { models, dir, fails, blocks, checked, hold }
    }

    /// N19a: any Parakeet model on the disk will do, whatever dictation uses.
    #[test]
    fn a_meeting_finds_a_model_that_can_tell_when_words_were_said() {
        let dir = tempfile::tempdir().unwrap();
        // As large as the real ones, without anything in them.
        let put = |id: &str, files: &[(&str, u64)]| {
            fs::create_dir(dir.path().join(id)).unwrap();
            for (name, bytes) in files {
                fs::File::create(dir.path().join(id).join(name)).unwrap().set_len(*bytes).unwrap();
            }
        };
        let models = Models::open(dir.path()).unwrap();
        let pick = |id: &str, language: &str| {
            models.for_meetings(&Settings { model_id: id.into(), language: language.into(), ..Default::default() })
        };
        put("whisper-turbo", &[("turbo-encoder.int8.onnx", 674_716_297), ("turbo-decoder.int8.onnx", 361_080_764), ("turbo-tokens.txt", 816_730)]);
        assert!(models.has("whisper-turbo"));
        assert_eq!(pick("whisper-turbo", "en"), None);
        let small = [("encoder.int8.onnx", 131_113_202), ("decoder.int8.onnx", 3_955_863), ("joiner.int8.onnx", 1_411_403), ("tokens.txt", 9_953)];
        put("parakeet-small", &small);
        assert_eq!(pick("whisper-turbo", "en").as_deref(), Some("parakeet-small"));
        assert_eq!(pick("whisper-turbo", "de").as_deref(), Some("parakeet-small"), "better than none");
        let many = [
            ("encoder.int8.onnx", 42_455_741), ("encoder.int8.weights", 610_897_920), ("decoder.int8.onnx", 11_845_274),
            ("joiner.int8.onnx", 6_355_277), ("tokens.txt", 93_939), ("bpe.vocab", 117_408), ("README.md", 5_413),
        ];
        put("parakeet-ultra", &many);
        assert_eq!(pick("whisper-turbo", "de-AT").as_deref(), Some("parakeet-ultra"));
        assert_eq!(pick("parakeet-small", "de").as_deref(), Some("parakeet-small"), "the one in use, which is loaded already");
    }

    impl Room {
        fn state(&self) -> ModelState {
            self.models.list("tiny", "en")[0].state
        }
        fn file(&self, name: &str) -> std::path::PathBuf {
            self.dir.path().join("tiny").join(name)
        }
        fn fail_to_load(&self) -> EngineError {
            self.models.load("tiny");
            self.models.get(WAIT).err().expect("the load fails")
        }
        fn wait_until(&self, what: &str, done: impl Fn() -> bool) {
            let end = std::time::Instant::now() + WAIT;
            while !done() {
                assert!(std::time::Instant::now() < end, "never {what}");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }

    #[test]
    fn a_passing_failure_leaves_a_good_model_ready() {
        let room = room();
        assert_eq!(room.fail_to_load().message(), COULD_NOT_OPEN);
        room.checked.recv_timeout(WAIT).unwrap();
        assert_eq!(room.state(), ModelState::Ready);
        assert!(room.models.has("tiny"));
        room.fails.store(false, SeqCst);
        room.models.load("tiny");
        assert!(room.models.get(WAIT).is_ok(), "the next try works");
    }

    #[test]
    fn a_damaged_file_makes_the_model_broken() {
        let room = room();
        fs::write(room.file("weights.bin"), b"weights as tampered!").unwrap();
        room.fail_to_load();
        room.checked.recv_timeout(WAIT).unwrap();
        assert_eq!(room.state(), ModelState::Broken);
        assert!(!room.models.has("tiny"));
        assert!(ModelStore::says_damaged(&room.models.get(WAIT).err().unwrap()));
    }

    #[test]
    fn a_missing_file_makes_the_model_broken() {
        let room = room();
        fs::remove_file(room.file("weights.bin")).unwrap();
        assert!(ModelStore::says_damaged(&room.fail_to_load()));
        room.checked.recv_timeout(WAIT).unwrap();
        assert_eq!(room.state(), ModelState::Broken);
    }

    #[test]
    fn two_failures_in_a_row_hash_the_files_once() {
        let room = room();
        room.fail_to_load();
        room.checked.recv_timeout(WAIT).unwrap();
        let once = room.blocks.load(SeqCst);
        assert!(once > 0);
        assert_eq!(room.fail_to_load().message(), COULD_NOT_OPEN);
        room.checked.recv_timeout(WAIT).unwrap();
        assert_eq!(room.blocks.load(SeqCst), once);
        assert_eq!(room.state(), ModelState::Ready);
    }

    #[test]
    fn nobody_waits_for_the_check() {
        let room = room();
        let held = room.hold.lock();
        // Both answer while the check is stuck.
        room.fail_to_load();
        room.wait_until("checking", || room.models.checking("tiny"));
        assert!(room.models.has("tiny"));
        assert_eq!(room.fail_to_load().message(), COULD_NOT_OPEN);
        drop(held);
        room.checked.recv_timeout(WAIT).unwrap();
    }

    #[test]
    fn deleting_during_the_check_stops_it() {
        let room = room();
        let held = room.hold.lock();
        room.fail_to_load();
        room.wait_until("reading", || room.blocks.load(SeqCst) == 1);
        room.models.delete("tiny").unwrap();
        drop(held);
        assert!(room.checked.recv_timeout(Duration::from_millis(200)).is_err());
        assert_eq!(room.blocks.load(SeqCst), 1);
        assert_eq!(room.state(), ModelState::Absent);
        assert!(!room.dir.path().join("tiny").exists());
    }

    #[test]
    fn downloading_during_the_check_stops_it() {
        let room = room();
        let held = room.hold.lock();
        room.fail_to_load();
        room.wait_until("reading", || room.blocks.load(SeqCst) == 1);
        let (done, finished) = mpsc::channel();
        let ended = move |ok| {
            let _ = done.send(ok);
        };
        room.models.download("tiny", |_| {}, ended).unwrap();
        assert!(finished.recv_timeout(WAIT).unwrap(), "the files are there already");
        drop(held);
        assert!(room.checked.recv_timeout(Duration::from_millis(200)).is_err());
        assert_eq!(room.state(), ModelState::Ready);
    }

    fn recheck(room: &Room) -> mpsc::Receiver<String> {
        let (tell, recovered) = mpsc::channel();
        room.models.recheck_marked("tiny", move |id| drop(tell.send(id.to_string())));
        recovered
    }

    #[test]
    fn an_old_mistaken_mark_recovers_by_itself() {
        let room = room();
        fs::write(room.file(".broken"), b"").unwrap();
        assert_eq!(room.state(), ModelState::Broken);
        assert_eq!(recheck(&room).recv_timeout(WAIT).unwrap(), "tiny");
        assert_eq!(room.state(), ModelState::Ready);
    }

    #[test]
    fn a_real_mark_stays_and_is_looked_at_once() {
        let room = room();
        fs::write(room.file("weights.bin"), b"weights as tampered!").unwrap();
        fs::write(room.file(".broken"), b"").unwrap();
        // The sender is dropped without a word once the check is over.
        assert!(recheck(&room).recv_timeout(WAIT).is_err());
        assert_eq!(room.state(), ModelState::Broken);
        let read = room.blocks.load(SeqCst);
        assert!(recheck(&room).recv_timeout(WAIT).is_err());
        assert_eq!(room.blocks.load(SeqCst), read);
    }
}
