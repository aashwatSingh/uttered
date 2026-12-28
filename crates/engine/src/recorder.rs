use crate::{AudioSource, EngineError, ErrorKind, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Number of bars in [`Level::bands`].
pub const BANDS: usize = 16;

/// Loudness for the bar on screen, about 30 times a second. Values are 0..1
/// and already scaled so that normal speech fills most of the range.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Level {
    pub rms: f32,
    pub bands: [f32; BANDS],
}

#[derive(Debug, Clone)]
pub enum RecorderEvent {
    /// The first real audio arrived. Everything from here on is kept.
    Started,
    Level(Level),
    /// The recording gets close to its longest length.
    NearLimit { remaining: Duration },
    /// The longest length was reached. Recording has stopped by itself; call
    /// [`Recorder::stop`] to collect it.
    LimitReached,
    /// The microphone is open but has given nothing but silence for a while.
    /// It is usually muted. Recording goes on; [`RecorderEvent::SoundBack`]
    /// follows if sound appears.
    MicSilent,
    SoundBack,
    /// The microphone went away. Audio up to here is safe; call
    /// [`Recorder::stop`] to collect it.
    MicLost(EngineError),
}

/// Gets recorder events on a background thread. Return quickly.
pub type EventSink = Arc<dyn Fn(RecorderEvent) + Send + Sync>;

/// Gets 16 kHz mono audio as it is recorded, on a background thread.
pub type AudioTap = Box<dyn FnMut(&[f32]) + Send>;

#[derive(Debug, Clone)]
pub struct RecorderConfig {
    /// `Microphone::id`, or `None` for the system default.
    pub device_id: Option<String>,
    /// Folder for the WAV files. Created if missing.
    pub spool_dir: PathBuf,
    /// Longest recording. Default 20 minutes.
    pub max_duration: Duration,
    /// When to send [`RecorderEvent::NearLimit`]. Default 19 minutes.
    pub warn_at: Duration,
    /// How much audio from before [`Recorder::start`] to keep when the
    /// microphone was already open through [`Recorder::open`]. Default 300 ms.
    pub pre_roll: Duration,
    /// Silence before [`RecorderEvent::MicSilent`]. Default 2 seconds.
    pub silent_after: Duration,
}

impl RecorderConfig {
    pub fn new(spool_dir: impl Into<PathBuf>) -> Self {
        Self {
            device_id: None,
            spool_dir: spool_dir.into(),
            max_duration: Duration::from_secs(20 * 60),
            warn_at: Duration::from_secs(19 * 60),
            pre_roll: Duration::from_millis(300),
            silent_after: Duration::from_secs(2),
        }
    }
}

/// A finished recording. The WAV stays on disk until [`Recording::delete`].
#[derive(Debug, Clone)]
pub struct Recording {
    /// 16 kHz mono 16-bit WAV.
    pub path: PathBuf,
    pub duration: Duration,
    /// The microphone never gave anything but silence.
    pub silent: bool,
    /// Set when the microphone went away before `stop`.
    pub interrupted: Option<EngineError>,
}

impl Recording {
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn delete(self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Records one dictation at a time.
pub struct Recorder {
    _config: RecorderConfig,
}

impl Recorder {
    /// Records from a real microphone. Does not touch the device yet.
    pub fn microphone(config: RecorderConfig, _events: EventSink) -> Self {
        Self { _config: config }
    }

    /// Records from any source, for tests.
    pub fn with_source(
        _source: Box<dyn AudioSource>,
        config: RecorderConfig,
        _events: EventSink,
    ) -> Self {
        Self { _config: config }
    }

    /// Opens the microphone ahead of time and keeps the last 300 ms in memory,
    /// so that `start` is instant. Nothing is written to disk. The system shows
    /// its microphone light from here on.
    pub fn open(&mut self) -> Result<()> {
        Err(not_built())
    }

    /// Lets go of the microphone when not recording.
    pub fn close(&mut self) {}

    /// Starts a recording, opening the microphone first if needed. `tap` gets
    /// the audio as it comes in.
    pub fn start(&mut self, _tap: Option<AudioTap>) -> Result<()> {
        Err(not_built())
    }

    /// Ends the recording. All audio has gone through the tap when this returns.
    pub fn stop(&mut self) -> Result<Recording> {
        Err(not_built())
    }

    /// Same as `stop`. The WAV is kept so that a cancel can be undone.
    pub fn cancel(&mut self) -> Result<Recording> {
        self.stop()
    }

    pub fn is_recording(&self) -> bool {
        false
    }

    /// Length of the current recording.
    pub fn elapsed(&self) -> Duration {
        Duration::ZERO
    }

    /// Switches microphone. Takes effect at the next `open` or `start`.
    pub fn set_device(&mut self, _device_id: Option<String>) {}
}

fn not_built() -> EngineError {
    EngineError::new(ErrorKind::Internal, "Recording is not built yet.")
}
