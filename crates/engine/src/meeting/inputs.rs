//! What a track listens to: one microphone, or every output that is in use.

use crate::devices::MicrophoneSource;
use crate::source::{pipe, AudioSource, Opened, SourceOutput, WavSource};
#[cfg(test)]
use crate::source::{SourceReporter, SourceSink};
use crate::{EngineError, Result};
use std::path::Path;

/// The devices of a moment, by name.
#[derive(Debug, Clone, Default)]
pub(super) struct Found {
    /// Should be recorded.
    pub wanted: Vec<String>,
    /// Are there at all.
    pub there: Vec<String>,
    /// Another program plays on them, so they have to give something.
    pub playing: Vec<String>,
}

/// Finds and opens devices for a track. Lives on the track's thread.
pub(super) trait Inputs: Send {
    /// Asked about once a second. `None` when the system did not say.
    fn find(&mut self) -> Option<Found>;

    fn open(&mut self, name: &str) -> Result<Input>;

    /// A microphone always gives sound, if only noise, so silence means that it
    /// is gone. An output gives nothing while nothing is played.
    fn never_silent(&self) -> bool;

    /// What to say when there is nothing to record.
    fn nothing(&self) -> EngineError;
}

/// A device that is open. Dropping it closes it.
pub(super) struct Input {
    source: Box<dyn AudioSource>,
    pub about: Opened,
    pub output: SourceOutput,
}

impl Input {
    pub fn open(mut source: Box<dyn AudioSource>) -> Result<Self> {
        let (sink, reporter, output) = pipe();
        let about = source.open(sink, reporter)?;
        Ok(Self { source, about, output })
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        self.source.close();
    }
}

/// The chosen microphone, or the default one while that is missing.
pub(super) struct Microphone {
    device: Option<String>,
    /// Only to ask which device it would be now. Never opened.
    probe: MicrophoneSource,
}

impl Microphone {
    pub fn new(device: Option<String>) -> Self {
        Self { probe: MicrophoneSource::new(device.clone()), device }
    }
}

impl Inputs for Microphone {
    /// Follows the person: another default, or the chosen one plugged in again.
    fn find(&mut self) -> Option<Found> {
        let wanted: Vec<String> = self.probe.current().into_iter().collect();
        Some(Found { there: wanted.clone(), playing: Vec::new(), wanted })
    }

    fn open(&mut self, _name: &str) -> Result<Input> {
        Input::open(Box::new(MicrophoneSource::new(self.device.clone())))
    }

    fn never_silent(&self) -> bool {
        true
    }

    fn nothing(&self) -> EngineError {
        crate::devices::no_microphone()
    }
}

/// A WAV file that plays as if it were live, once. For tests.
pub(super) struct FileInput {
    source: Option<WavSource>,
}

impl FileInput {
    pub fn new(path: &Path, speed: f64) -> Result<Self> {
        Ok(Self { source: Some(WavSource::new(path, speed as f32)?) })
    }
}

impl Inputs for FileInput {
    fn find(&mut self) -> Option<Found> {
        let file = vec!["file".to_string()];
        Some(Found { wanted: file.clone(), there: file, playing: Vec::new() })
    }

    fn open(&mut self, _name: &str) -> Result<Input> {
        let source = self.source.take().ok_or_else(|| self.nothing())?;
        Input::open(Box::new(source))
    }

    fn never_silent(&self) -> bool {
        false
    }

    fn nothing(&self) -> EngineError {
        EngineError::new(crate::ErrorKind::MicMissing, "The sound file was played already.")
    }
}

/// Keeps the two ends of a pipe in one place for sources that tests drive.
#[cfg(test)]
pub(super) struct ByHand(pub std::sync::Arc<std::sync::Mutex<Option<(SourceSink, SourceReporter)>>>);

#[cfg(test)]
impl AudioSource for ByHand {
    fn open(&mut self, sink: SourceSink, reporter: SourceReporter) -> Result<Opened> {
        *self.0.lock().unwrap() = Some((sink, reporter));
        Ok(Opened { sample_rate: crate::SAMPLE_RATE, name: "By hand".into(), bluetooth: false, fallback: false })
    }

    fn close(&mut self) {
        *self.0.lock().unwrap() = None;
    }
}
