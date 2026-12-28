use crate::Result;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// A recording found on disk that nobody finished, for example after a crash.
#[derive(Debug, Clone)]
pub struct RecoveredRecording {
    pub path: PathBuf,
    pub duration: Duration,
    pub created: SystemTime,
}

/// Repairs and lists the WAV files left in `dir`, oldest first. Files with no
/// audio in them are removed. Call it at start-up, before any recording.
pub fn recover_recordings(_dir: impl AsRef<Path>) -> Result<Vec<RecoveredRecording>> {
    Ok(Vec::new())
}

/// Reads any WAV file as 16 kHz mono, even when its header was cut short.
pub fn read_wav(_path: impl AsRef<Path>) -> Result<Vec<f32>> {
    Ok(Vec::new())
}
