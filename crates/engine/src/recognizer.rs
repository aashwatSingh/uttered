use crate::{EngineError, ErrorKind, InstalledModel, Result};

/// Things the recogniser should know about the speaker.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hints {
    /// Names and jargon to listen for. Models that cannot use them ignore them.
    pub words: Vec<String>,
    /// BCP-47 code such as `en` or `de`, or `None` to detect it.
    pub language: Option<String>,
}

/// What the recogniser heard, before any clean-up.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Transcript {
    pub text: String,
    /// Language the model reports, when it does.
    pub language: Option<String>,
    /// Length of the audio.
    pub audio_ms: u64,
    /// Time spent in the recogniser.
    pub decode_ms: u64,
}

/// A loaded speech model. Give it 16 kHz mono audio of up to about 30 seconds;
/// [`crate::Transcriber`] handles longer clips and silence.
pub trait Recognizer: Send {
    fn transcribe(&mut self, pcm16k: &[f32], hints: &Hints) -> Result<Transcript, EngineError>;

    /// Longest clip in seconds this model handles well in one go.
    fn max_seconds(&self) -> f32 {
        24.0
    }
}

/// Loads a model into memory. Blocks for one to a few seconds.
pub fn load(_model: &InstalledModel) -> Result<Box<dyn Recognizer>, EngineError> {
    Err(EngineError::new(ErrorKind::Internal, "Recognition is not built yet."))
}
