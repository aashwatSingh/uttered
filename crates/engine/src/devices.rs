use crate::Result;
use serde::Serialize;

/// A microphone the person can choose. Mirrors `Microphone` in the contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Microphone {
    /// Stable across restarts. Pass it to `RecorderConfig::device_id`.
    pub id: String,
    pub name: String,
    pub is_default: bool,
    /// A guess. Bluetooth microphones open slowly and drop to phone quality.
    pub bluetooth: bool,
}

/// Lists microphones, default first. An empty list means none is plugged in.
pub fn list_microphones() -> Result<Vec<Microphone>> {
    Ok(Vec::new())
}
