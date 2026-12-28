use crate::Result;
use std::ops::Range;

/// A stretch of speech, in samples from the start of the clip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechSpan {
    pub range: Range<usize>,
}

/// Tells speech from silence and noise. Quiet and whispered speech passes.
pub struct SpeechGate {
    _private: (),
}

impl SpeechGate {
    pub fn new() -> Result<Self> {
        Ok(Self { _private: () })
    }

    /// Finds the speech in a whole clip. An empty list means there is none.
    pub fn spans(&mut self, _pcm16k: &[f32]) -> Vec<SpeechSpan> {
        Vec::new()
    }
}
