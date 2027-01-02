//! The thread that owns the microphone. Opening one can take seconds, so
//! nothing else may wait for it.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use uttered_engine::{
    AudioSource, AudioTap, EngineError, EventSink, Recorder, RecorderConfig, RecorderEvent, Recording,
};

/// What a recording has to say, with the session it belongs to. Session 0 is
/// the microphone test in settings.
pub enum MicNews {
    Event(RecorderEvent),
    Failed(EngineError),
    /// The file that the sound is being written to.
    File(PathBuf),
    /// Closed, with the file.
    Clip(Recording),
}

/// A note next to a recording: it may be of a password, or it should be gone
/// already, so at the next start it is deleted and not recovered. The recording
/// has two names, one while it is made and one when it is closed; the note is
/// the same for both.
pub fn private_note(recording: &Path) -> PathBuf {
    let name = recording.file_name().unwrap_or_default().to_string_lossy();
    let base = name.trim_end_matches(".part").trim_end_matches(".wav");
    recording.with_file_name(format!("{base}.private"))
}

/// Deletes a recording, whichever of its two names it has, and then its note.
/// Returns at once. If a file cannot be deleted yet, for example because a
/// scanner holds it, the note says that it has to go: this tries again for a
/// few seconds, and [`crate::app::Core::recover`] does at the next start.
pub fn erase(recording: &Path) {
    let note = private_note(recording);
    if erase_now(&note) {
        return;
    }
    log::warn!("a recording could not be deleted yet");
    let _ = std::fs::write(&note, b"");
    let again = move || {
        for ms in [50, 100, 200, 400, 800, 1_600, 3_200] {
            std::thread::sleep(std::time::Duration::from_millis(ms));
            if erase_now(&note) {
                return;
            }
        }
    };
    let _ = std::thread::Builder::new().name("erase".into()).spawn(again);
}

/// True, and then without the note, if neither file is there any more.
fn erase_now(note: &Path) -> bool {
    let gone = |end| match std::fs::remove_file(note.with_extension(end)) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    };
    // In this order, because a recording that is being closed goes from the
    // first name to the second.
    let gone = gone("wav.part") & gone("wav");
    if gone {
        let _ = std::fs::remove_file(note);
    }
    gone
}

pub type MicSink = Arc<dyn Fn(u64, MicNews) + Send + Sync>;

/// Builds the source for each session, or `None` for the real microphone.
pub type FakeSource = Arc<dyn Fn() -> Option<Box<dyn AudioSource>> + Send + Sync>;

/// Whether the chosen microphone, or the default one, may be kept open.
type MayStayOpen = Box<dyn Fn(Option<&str>) -> bool + Send>;

/// Never a Bluetooth one: that would keep headphones in phone quality all day.
fn may_stay_open(device: Option<&str>) -> bool {
    let mics = uttered_engine::list_microphones().unwrap_or_default();
    mics.iter()
        .find(|m| Some(m.id.as_str()) == device)
        .or_else(|| mics.iter().find(|m| m.is_default))
        .is_some_and(|m| !m.bluetooth)
}

/// Builds a recorder. `true` if it can be used for more than one recording.
type Make = Box<dyn Fn(RecorderConfig, EventSink) -> (Recorder, bool) + Send>;

fn make(fake: FakeSource) -> Make {
    // A fake source is read again for every session.
    Box::new(move |config, events| match fake() {
        Some(source) => (Recorder::with_source(source, config, events), false),
        None => (Recorder::microphone(config, events), true),
    })
}

enum Command {
    Start { id: u64, tap: Option<AudioTap> },
    Stop { id: u64 },
    Discard { id: u64 },
    Test(bool),
    Setup { device: Option<String>, ready: bool },
    Close,
    Back,
}

#[derive(Clone)]
pub struct Mic(Sender<Command>);

impl Mic {
    pub fn new(folder: PathBuf, sink: MicSink, fake: FakeSource) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut w = Worker::new(folder, sink, make(fake), Box::new(may_stay_open));
        std::thread::Builder::new()
            .name("microphone".into())
            .spawn(move || {
                for c in rx {
                    w.command(c);
                }
            })
            .expect("the microphone thread starts");
        Self(tx)
    }

    pub fn start(&self, id: u64, tap: Option<AudioTap>) {
        let _ = self.0.send(Command::Start { id, tap });
    }
    pub fn stop(&self, id: u64) {
        let _ = self.0.send(Command::Stop { id });
    }
    pub fn discard(&self, id: u64) {
        let _ = self.0.send(Command::Discard { id });
    }
    pub fn test(&self, on: bool) {
        let _ = self.0.send(Command::Test(on));
    }
    /// `ready` keeps the microphone open between sessions.
    pub fn setup(&self, device: Option<String>, ready: bool) {
        let _ = self.0.send(Command::Setup { device, ready });
    }
    /// The person is at the screen again.
    pub fn back(&self) {
        let _ = self.0.send(Command::Back);
    }
    /// Lets go of the microphone, before sleep.
    pub fn close(&self) {
        let _ = self.0.send(Command::Close);
    }
}

struct Worker {
    folder: PathBuf,
    sink: MicSink,
    make: Make,
    may_stay_open: MayStayOpen,
    /// Session that events belong to.
    current: Arc<AtomicU64>,
    recorder: Option<Recorder>,
    /// The device that the recorder was made for.
    made_for: Option<String>,
    /// The recorder is good for one recording only.
    once: bool,
    running: Option<u64>,
    device: Option<String>,
    ready: bool,
    /// The screen is locked or the computer sleeps.
    away: bool,
}

impl Worker {
    fn new(folder: PathBuf, sink: MicSink, make: Make, may_stay_open: MayStayOpen) -> Self {
        let current = Arc::new(AtomicU64::new(0));
        Self { folder, sink, make, may_stay_open, current, recorder: None, made_for: None, once: false, running: None, device: None, ready: false, away: false }
    }

    fn command(&mut self, c: Command) {
        match c {
            Command::Start { id, tap } => {
                if self.running == Some(0) {
                    self.end(0, false);
                }
                self.start(id, tap);
            }
            Command::Stop { id } => self.end(id, true),
            Command::Discard { id } => self.end(id, false),
            Command::Test(true) if self.running.is_none() => self.start(0, None),
            Command::Test(true) => {}
            Command::Test(false) => self.end(0, false),
            Command::Setup { device, ready } => {
                self.ready = ready;
                let testing = self.running == Some(0);
                if testing {
                    self.end(0, false);
                }
                self.device = device;
                if testing {
                    self.start(0, None);
                } else if self.running.is_none() {
                    self.recorder = None;
                    self.get_ready();
                }
            }
            Command::Back => {
                self.away = false;
                if self.running.is_none() {
                    self.get_ready();
                }
            }
            Command::Close => {
                self.away = true;
                if self.running.is_none() {
                    self.recorder = None;
                }
            }
        }
    }

    fn recorder(&mut self) -> &mut Recorder {
        if self.recorder.is_none() || self.made_for != self.device {
            self.made_for = self.device.clone();
            let (sink, current) = (self.sink.clone(), self.current.clone());
            let events = Arc::new(move |e| sink(current.load(SeqCst), MicNews::Event(e)));
            let mut config = RecorderConfig::new(&self.folder);
            config.device_id = self.device.clone();
            let (recorder, again) = (self.make)(config, events);
            self.recorder = Some(recorder);
            self.once = !again;
        }
        self.recorder.as_mut().expect("just made")
    }

    fn start(&mut self, id: u64, tap: Option<AudioTap>) {
        self.away = false;
        self.current.store(id, SeqCst);
        let before = self.unfinished();
        match self.recorder().start(tap) {
            Ok(()) => {
                self.running = Some(id);
                match self.unfinished().into_iter().find(|f| !before.contains(f)) {
                    // The test is never kept, also if Uttered ends while it runs.
                    Some(file) if id == 0 => drop(std::fs::write(private_note(&file), b"")),
                    Some(file) => (self.sink)(id, MicNews::File(file)),
                    None => {}
                }
            }
            Err(e) => {
                log::warn!("mic: did not start: {:?}", e.kind());
                self.recorder = None;
                (self.sink)(id, MicNews::Failed(e));
            }
        }
    }

    /// The recording that runs now has this kind of name, and so has one whose
    /// last rename was blocked.
    fn unfinished(&self) -> Vec<PathBuf> {
        let files = std::fs::read_dir(&self.folder).into_iter().flatten().flatten().map(|e| e.path());
        files.filter(|p| p.to_string_lossy().ends_with(".wav.part")).collect()
    }

    fn end(&mut self, id: u64, keep: bool) {
        if self.running != Some(id) {
            return;
        }
        self.running = None;
        let Some(r) = &mut self.recorder else { return };
        let result = if keep { r.stop() } else { r.cancel() };
        if self.once {
            self.recorder = None;
        }
        match result {
            Ok(clip) if keep => (self.sink)(id, MicNews::Clip(clip)),
            Ok(clip) => erase(&clip.path),
            Err(e) if keep => (self.sink)(id, MicNews::Failed(e)),
            Err(_) => {}
        }
        if self.away {
            self.recorder = None;
        }
        self.get_ready();
    }

    /// Opens the microphone ahead of time, if the person asked for it, and
    /// otherwise lets go of one that was kept open.
    fn get_ready(&mut self) {
        if self.ready && !self.away && (self.may_stay_open)(self.device.as_deref()) {
            if let Err(e) = self.recorder().open() {
                log::info!("mic: not kept ready: {:?}", e.kind());
            }
        } else if let Some(r) = &mut self.recorder {
            r.close();
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use parking_lot::Mutex;
    use uttered_engine::{Opened, SourceReporter, SourceSink, WavSource};

    /// Second review, N4: without the note, the next start would take what is
    /// left of a password for a recording that a crash left behind.
    #[test]
    fn the_note_goes_only_when_no_sound_is_left_under_either_name() {
        for blocked in ["rec-1-1.wav", "rec-1-1.wav.part"] {
            let dir = tempfile::tempdir().unwrap();
            let (sound, note) = (dir.path().join(blocked), dir.path().join("rec-1-1.private"));
            // A folder refuses to be deleted, like a file that a scanner holds.
            std::fs::create_dir(&sound).unwrap();
            std::fs::write(&note, b"").unwrap();
            erase(&dir.path().join("rec-1-1.wav"));
            erase(&dir.path().join("rec-1-1.wav.part"));
            assert!(note.exists(), "{blocked} is still there");
            // The scanner lets go after a moment.
            std::fs::remove_dir(&sound).unwrap();
            let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while note.exists() && std::time::Instant::now() < end {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(!note.exists(), "tried again: {blocked}");
        }
    }

    /// What should be gone must not come back as a recovered recording.
    #[test]
    fn a_recording_that_cannot_be_deleted_gets_a_note() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("rec-1-1.wav")).unwrap();
        erase(&dir.path().join("rec-1-1.wav"));
        assert!(dir.path().join("rec-1-1.private").exists());
    }

    /// The tests share a count of open microphones.
    static ALONE: Mutex<()> = Mutex::new(());

    /// A worker whose recorders note which microphone they were made for.
    fn worker() -> (Worker, Arc<Mutex<Vec<String>>>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let made = Arc::<Mutex<Vec<String>>>::default();
        let log = made.clone();
        let make: Make = Box::new(move |config, events| {
            log.lock().push(config.device_id.clone().unwrap_or_else(|| "default".into()));
            let source = WavSource::from_samples(vec![0.1; 16_000], 16_000, 1, 1.0);
            (Recorder::with_source(Box::new(Counted(source, false)), config, events), true)
        });
        (Worker::new(dir.path().into(), Arc::new(|_, _| {}), make, Box::new(|_| true)), made, dir)
    }

    static NOW_OPEN: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

    struct Counted(WavSource, bool);

    impl AudioSource for Counted {
        fn open(&mut self, sink: SourceSink, reporter: SourceReporter) -> uttered_engine::Result<Opened> {
            if !std::mem::replace(&mut self.1, true) {
                NOW_OPEN.fetch_add(1, SeqCst);
            }
            self.0.open(sink, reporter)
        }
        fn close(&mut self) {
            if std::mem::take(&mut self.1) {
                NOW_OPEN.fetch_sub(1, SeqCst);
            }
            self.0.close();
        }
    }

    /// The recorder has a thread of its own, which may need a moment.
    fn open_now(want: i32) -> bool {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while NOW_OPEN.load(SeqCst) != want && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // And it stays that way.
        std::thread::sleep(std::time::Duration::from_millis(100));
        NOW_OPEN.load(SeqCst) == want
    }

    /// Review 18: the microphone must not listen behind the lock screen.
    #[test]
    fn locking_closes_a_microphone_that_is_kept_ready_until_the_person_is_back() {
        let _alone = ALONE.lock();
        let (mut w, _made, _dir) = worker();
        w.command(Command::Setup { device: None, ready: true });
        assert!(open_now(1));
        w.command(Command::Start { id: 1, tap: None });
        w.command(Command::Close);
        w.command(Command::Stop { id: 1 });
        assert!(open_now(0), "locked in the middle of a recording");
        w.command(Command::Back);
        assert!(open_now(1));
        w.command(Command::Close);
        assert!(open_now(0));
        // Talking is a sign that the person is back, too.
        w.command(Command::Start { id: 2, tap: None });
        w.command(Command::Stop { id: 2 });
        assert!(open_now(1));
    }

    /// Second review, N5: the switch counts at the end of the recording.
    #[test]
    fn a_microphone_is_not_kept_ready_once_that_is_switched_off() {
        let _alone = ALONE.lock();
        let (mut w, _made, _dir) = worker();
        w.command(Command::Setup { device: None, ready: true });
        assert!(open_now(1));
        w.command(Command::Start { id: 1, tap: None });
        w.command(Command::Setup { device: None, ready: false });
        assert!(open_now(1), "the recording goes on");
        w.command(Command::Stop { id: 1 });
        assert!(open_now(0), "switched off during a recording");

        // The same when another microphone is picked that may not stay open.
        w.command(Command::Setup { device: None, ready: true });
        assert!(open_now(1));
        w.may_stay_open = Box::new(|device| device != Some("headset"));
        w.command(Command::Start { id: 2, tap: None });
        w.command(Command::Setup { device: Some("headset".into()), ready: true });
        w.command(Command::Stop { id: 2 });
        assert!(open_now(0), "a headset was picked during a recording");
    }

    /// It would be marked, moved or deleted in place of the right one.
    #[test]
    fn an_old_recording_is_not_taken_for_the_running_one() {
        let _alone = ALONE.lock();
        let (mut w, _made, dir) = worker();
        // From before the clock was set back.
        let old = dir.path().join("rec-9999999999999-0.wav.part");
        std::fs::write(&old, b"x").unwrap();
        let files = Arc::<Mutex<Vec<PathBuf>>>::default();
        let log = files.clone();
        w.sink = Arc::new(move |_, news| {
            if let MicNews::File(f) = news {
                log.lock().push(f);
            }
        });
        w.command(Command::Start { id: 1, tap: None });
        w.command(Command::Stop { id: 1 });
        let files = files.lock();
        assert!(files.len() == 1 && files[0] != old, "{files:?}");
    }

    fn pick(w: &mut Worker, device: &str) {
        w.command(Command::Setup { device: Some(device.into()), ready: false });
    }

    /// In onboarding the test always runs while a microphone is picked.
    #[test]
    fn picking_a_microphone_during_the_test_switches_at_once() {
        let _alone = ALONE.lock();
        let (mut w, made, _dir) = worker();
        w.command(Command::Test(true));
        pick(&mut w, "headset");
        assert_eq!(w.running, Some(0), "the test goes on");
        assert_eq!(*made.lock(), ["default", "headset"]);
        w.command(Command::Test(false));
        w.command(Command::Start { id: 1, tap: None });
        assert_eq!(made.lock().last().unwrap(), "headset");
    }

    #[test]
    fn picking_a_microphone_during_a_dictation_counts_for_the_next() {
        let _alone = ALONE.lock();
        let (mut w, made, _dir) = worker();
        w.command(Command::Start { id: 1, tap: None });
        pick(&mut w, "headset");
        assert_eq!((w.running, made.lock().len()), (Some(1), 1), "the running one is left alone");
        w.command(Command::Stop { id: 1 });
        w.command(Command::Start { id: 2, tap: None });
        assert_eq!(*made.lock(), ["default", "headset"]);
        w.command(Command::Stop { id: 2 });
    }
}
