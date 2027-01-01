use serde::{Deserialize, Serialize};
use std::fmt;

/// Everything that can go wrong between the microphone and the raw text.
///
/// The kind is for code, [`EngineError::message`] is for people: one short
/// sentence that says what happened and what to do next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    /// There is no microphone, or the chosen one is not plugged in.
    MicMissing,
    /// The system refused access to the microphone.
    MicBlocked,
    /// The microphone went away while recording.
    MicLost,
    /// The microphone is open but delivers nothing but zeros.
    MicSilent,
    /// There is no loudspeaker or headphone whose sound could be recorded.
    NoOutput,
    /// There was sound, but no speech in it.
    NothingHeard,
    /// The recording is too short to hold a word.
    TooShort,
    /// The model is not downloaded.
    ModelMissing,
    /// Model files are damaged, or the recogniser failed.
    ModelFailed,
    /// The person cancelled.
    Cancelled,
    /// The download server could not be reached or kept dropping out.
    Network,
    /// Not enough free disk space.
    DiskFull,
    /// A downloaded file does not match its pinned checksum.
    BadDownload,
    /// Another operation on the same thing is in progress.
    Busy,
    /// Reading or writing a file failed.
    Io,
    /// A bug on our side.
    Internal,
}

/// An error from the engine. Cheap to clone and safe to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineError {
    kind: ErrorKind,
    message: String,
    detail: Option<String>,
}

impl EngineError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into(), detail: None }
    }

    /// Adds technical detail for the log. It is never part of the message.
    pub fn with_detail(mut self, detail: impl fmt::Display) -> Self {
        self.detail = Some(detail.to_string());
        self
    }

    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// One short sentence for the person using the app.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Technical detail for the log.
    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }

    /// The `NoticeCode` of the contract this maps to.
    pub fn notice_code(&self) -> &'static str {
        match self.kind {
            ErrorKind::MicMissing => "micMissing",
            ErrorKind::MicBlocked => "micBlocked",
            ErrorKind::MicLost => "micLost",
            ErrorKind::MicSilent => "micSilent",
            ErrorKind::NoOutput => "meetingNoSound",
            ErrorKind::NothingHeard => "nothingHeard",
            ErrorKind::TooShort => "tooShort",
            ErrorKind::ModelMissing => "modelMissing",
            ErrorKind::ModelFailed => "modelFailed",
            ErrorKind::Busy => "busy",
            _ => "internal",
        }
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)?;
        if let Some(detail) = &self.detail {
            write!(f, " ({detail})")?;
        }
        Ok(())
    }
}

impl std::error::Error for EngineError {}

pub type Result<T, E = EngineError> = std::result::Result<T, E>;
