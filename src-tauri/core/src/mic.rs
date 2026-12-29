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

/// A note next to a recording: it may be of a password, so after a crash it is
/// deleted and not recovered. The recording has two names, one while it is
/// made and one when it is closed; the note is the same for both.
pub fn private_note(recording: &Path) -> PathBuf {
    let name = recording.file_name().unwrap_or_default().to_string_lossy();
    let base = name.trim_end_matches(".part").trim_end_matches(".wav");
    recording.with_file_name(format!("{base}.private"))
}

/// Deletes the recording and then its note, which stays if the first fails.
pub fn erase(recording: &Path) {
    let gone = match std::fs::remove_file(recording) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    };
    if gone {
        let _ = std::fs::remove_file(private_note(recording));
    } else {
        log::warn!("a recording could not be deleted yet");
    }
}

pub type MicSink = Arc<dyn Fn(u64, MicNews) + Send + Sync>;

/// Builds the source for each session, or `None` for the real microphone.
pub type FakeSource = Arc<dyn Fn() -> Option<Box<dyn AudioSource>> + Send + Sync>;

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
}

#[derive(Clone)]
pub struct Mic(Sender<Command>);

impl Mic {
    pub fn new(folder: PathBuf, sink: MicSink, fake: FakeSource) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut w = Worker::new(folder, sink, make(fake));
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
    /// Lets go of the microphone, before sleep.
    pub fn close(&self) {
        let _ = self.0.send(Command::Close);
    }
}

struct Worker {
    folder: PathBuf,
    sink: MicSink,
    make: Make,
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
}

impl Worker {
    fn new(folder: PathBuf, sink: MicSink, make: Make) -> Self {
        let current = Arc::new(AtomicU64::new(0));
        Self { folder, sink, make, current, recorder: None, made_for: None, once: false, running: None, device: None, ready: false }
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
            Command::Close => {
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
        self.current.store(id, SeqCst);
        match self.recorder().start(tap) {
            Ok(()) => {
                self.running = Some(id);
                if let Some(file) = self.current_file().filter(|_| id != 0) {
                    (self.sink)(id, MicNews::File(file));
                }
            }
            Err(e) => {
                log::warn!("mic: did not start: {:?}", e.kind());
                self.recorder = None;
                (self.sink)(id, MicNews::Failed(e));
            }
        }
    }

    /// Only the recording that runs now has this kind of name.
    fn current_file(&self) -> Option<PathBuf> {
        std::fs::read_dir(&self.folder)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.to_string_lossy().ends_with(".wav.part"))
            .max()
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
            Ok(clip) => {
                let path = clip.path.clone();
                clip.delete();
                erase(&path);
            }
            Err(e) if keep => (self.sink)(id, MicNews::Failed(e)),
            Err(_) => {}
        }
        if self.ready {
            self.get_ready();
        }
    }

    /// Opens the microphone ahead of time, if the person asked for it. Never a
    /// Bluetooth one: that would keep headphones in phone quality all day.
    fn get_ready(&mut self) {
        if !self.ready {
            return;
        }
        let mics = uttered_engine::list_microphones().unwrap_or_default();
        let chosen = mics
            .iter()
            .find(|m| Some(&m.id) == self.device.as_ref())
            .or_else(|| mics.iter().find(|m| m.is_default));
        if chosen.is_some_and(|m| !m.bluetooth) {
            if let Err(e) = self.recorder().open() {
                log::info!("mic: not kept ready: {:?}", e.kind());
            }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use parking_lot::Mutex;
    use uttered_engine::WavSource;

    /// A worker whose recorders note which microphone they were made for.
    fn worker() -> (Worker, Arc<Mutex<Vec<String>>>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let made = Arc::<Mutex<Vec<String>>>::default();
        let log = made.clone();
        let make: Make = Box::new(move |config, events| {
            log.lock().push(config.device_id.clone().unwrap_or_else(|| "default".into()));
            let source = WavSource::from_samples(vec![0.1; 16_000], 16_000, 1, 1.0);
            (Recorder::with_source(Box::new(source), config, events), true)
        });
        (Worker::new(dir.path().into(), Arc::new(|_, _| {}), make), made, dir)
    }

    fn pick(w: &mut Worker, device: &str) {
        w.command(Command::Setup { device: Some(device.into()), ready: false });
    }

    /// In onboarding the test always runs while a microphone is picked.
    #[test]
    fn picking_a_microphone_during_the_test_switches_at_once() {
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
