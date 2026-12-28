use crate::{EngineError, ErrorKind, Result};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// A model as the settings page shows it. Mirrors `ModelInfo` in the contract.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    /// BCP-47 codes.
    pub languages: Vec<String>,
    pub download_bytes: u64,
    pub disk_bytes: u64,
    /// 1 to 5, higher is better.
    pub speed: u8,
    pub accuracy: u8,
    pub recommended: bool,
    pub state: ModelState,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelState {
    Absent,
    Downloading,
    Ready,
    /// Files are missing or have the wrong size. Download it again.
    Broken,
}

/// A model that is on disk and passed its checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledModel {
    pub id: String,
    pub dir: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Downloading,
    Verifying,
    Unpacking,
    Done,
    Failed,
    Cancelled,
}

/// Payload of the `modelProgress` event.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub id: String,
    pub received_bytes: u64,
    pub total_bytes: u64,
    pub phase: Phase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Stops a download. Clones share the same switch.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Knows which models exist, downloads them and keeps them healthy. Clones
/// share the same folder and state.
#[derive(Clone)]
pub struct ModelStore {
    _dir: PathBuf,
}

impl ModelStore {
    /// Opens (and creates) the folder that holds the models.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self> {
        Ok(Self { _dir: dir.into() })
    }

    /// Id of the model to offer first.
    pub fn recommended_id(&self) -> &'static str {
        "parakeet-v3"
    }

    /// Every known model with its state. `active_id` sets the `active` flag.
    pub fn list(&self, _active_id: Option<&str>) -> Vec<ModelInfo> {
        Vec::new()
    }

    /// A model that is ready to load. Fails with `ModelMissing` or `ModelFailed`.
    pub fn installed(&self, _id: &str) -> Result<InstalledModel> {
        Err(EngineError::new(
            ErrorKind::ModelMissing,
            "This speech model is not downloaded yet. Download it in settings.",
        ))
    }

    /// Downloads, checks and unpacks a model. Blocks until done. Picks up where
    /// an earlier attempt stopped. Progress arrives at most ten times a second
    /// and always ends with `Done`, `Failed` or `Cancelled`.
    pub fn download(
        &self,
        _id: &str,
        _cancel: &CancelToken,
        _progress: &(dyn Fn(DownloadProgress) + Sync),
    ) -> Result<InstalledModel> {
        Err(EngineError::new(ErrorKind::Internal, "Downloads are not built yet."))
    }

    /// Removes a model and any half-finished download of it.
    pub fn delete(&self, _id: &str) -> Result<()> {
        Ok(())
    }
}
