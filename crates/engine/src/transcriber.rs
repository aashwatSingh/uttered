use crate::{AudioTap, EngineError, ErrorKind, Hints, Recognizer, Result, Transcript};
use std::path::Path;

/// A loaded model plus speech detection, ready to use from any thread. Clones
/// share the same model. Requests run one after another.
#[derive(Clone)]
pub struct Transcriber {
    _private: (),
}

impl Transcriber {
    pub fn new(_recognizer: Box<dyn Recognizer>) -> Result<Self> {
        Ok(Self { _private: () })
    }

    /// Runs the model once on a short clip so that the first real dictation is
    /// not slower than the rest. Returns at once; the work is in the background.
    pub fn warm_up(&self) {}

    /// Starts a live transcription. Feed it through [`Live::tap`].
    pub fn begin(&self, _hints: Hints) -> Live {
        Live { _private: () }
    }

    /// Transcribes a whole 16 kHz mono clip. Blocks.
    pub fn transcribe(&self, _pcm16k: &[f32], _hints: &Hints) -> Result<Transcript> {
        Err(not_built())
    }

    /// Transcribes a WAV file, for retry, undo and recovery. Blocks.
    pub fn transcribe_file(&self, _path: impl AsRef<Path>, _hints: &Hints) -> Result<Transcript> {
        Err(not_built())
    }
}

/// One dictation being decoded while it is spoken. Dropping it cancels it.
pub struct Live {
    _private: (),
}

impl Live {
    /// Hand this to [`crate::Recorder::start`].
    pub fn tap(&self) -> AudioTap {
        Box::new(|_| {})
    }

    /// Text decoded so far, for a live preview. Grows in steps at pauses.
    pub fn partial(&self) -> String {
        String::new()
    }

    /// Decodes what is left and returns the whole text. Call it after
    /// [`crate::Recorder::stop`]. Blocks.
    ///
    /// Fails with `NothingHeard` when there was no speech and `TooShort` when
    /// the clip cannot hold a word.
    pub fn finish(self) -> Result<Transcript> {
        Err(not_built())
    }

    /// Drops the work.
    pub fn cancel(self) {}
}

fn not_built() -> EngineError {
    EngineError::new(ErrorKind::Internal, "Transcription is not built yet.")
}
