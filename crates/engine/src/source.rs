use crate::{EngineError, Result};
use std::path::Path;

/// Shape of the audio a source delivers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub sample_rate: u32,
    pub channels: u16,
}

/// What a source tells the recorder outside of audio data.
#[derive(Debug, Clone)]
pub enum SourceEvent {
    /// The device is gone or the stream broke. No more audio will come.
    Lost(EngineError),
    /// The source has nothing more to give (files only).
    Ended,
}

/// Where a source puts its audio. Both calls are safe from a real-time thread:
/// they do not block or allocate.
pub trait SourceSink: Send {
    /// Interleaved samples in -1..1.
    fn audio(&mut self, interleaved: &[f32]);
    fn event(&mut self, event: SourceEvent);
}

/// Something that produces audio: a microphone, or a file in tests.
pub trait AudioSource: Send {
    /// Opens the source and starts delivering to `sink` from any thread.
    /// Returns once the format is known.
    fn open(&mut self, sink: Box<dyn SourceSink>) -> Result<Format>;
    /// Stops delivery. The sink is not called again after this returns.
    fn close(&mut self);
}

/// Plays a WAV file as if it were a microphone.
pub struct WavSource {
    _private: (),
}

impl WavSource {
    /// `speed` 1.0 plays in real time, larger is faster, 0 means as fast as possible.
    pub fn new(_path: impl AsRef<Path>, _speed: f32) -> Result<Self> {
        Ok(Self { _private: () })
    }

    /// Interleaved samples from memory.
    pub fn from_samples(_samples: Vec<f32>, _format: Format, _speed: f32) -> Self {
        Self { _private: () }
    }
}

impl AudioSource for WavSource {
    fn open(&mut self, _sink: Box<dyn SourceSink>) -> Result<Format> {
        Ok(Format { sample_rate: crate::SAMPLE_RATE, channels: 1 })
    }
    fn close(&mut self) {}
}
