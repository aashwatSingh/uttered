//! Speech models on disk: which exist, downloading, checking, deleting.
//!
//! ```text
//! models/parakeet-v2/...                 ready to use
//! models/.downloads/parakeet-v2-1a2b.part   half a download, picked up later
//! models/.unpack-parakeet-v2/            being unpacked, renamed when it is right
//! ```

use crate::catalogue::{self, ModelSpec, MODELS};
use crate::download::{self, Fetch};
use crate::files::{remove_dir_patiently, remove_file_patiently, rename_patiently};
use crate::unpack::hash_file;
use crate::{EngineError, ErrorKind, Result};
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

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
    /// Files are missing or damaged. Download it again.
    Broken,
}

/// A model that is on disk and complete.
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
    /// Bytes done in this phase.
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

/// Room left on the disk after an installation.
const SPARE_BYTES: u64 = 100_000_000;
/// Written next to damaged files, and while a model is being opened.
const BROKEN_MARK: &str = ".broken";
const OPENING_MARK: &str = ".opening";

/// Knows which models exist, downloads them and keeps them healthy. Clones
/// share the same folder and state.
#[derive(Clone)]
pub struct ModelStore {
    inner: Arc<Inner>,
}

struct Inner {
    dir: PathBuf,
    models: &'static [ModelSpec],
    downloading: Mutex<HashSet<&'static str>>,
    patience: download::Patience,
}

impl ModelStore {
    /// Opens (and creates) the folder that holds the models. Clears away what
    /// an interrupted installation left behind.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self> {
        Self::with_catalogue(dir.into(), MODELS, download::Patience::default())
    }

    pub(crate) fn with_catalogue(
        dir: PathBuf,
        models: &'static [ModelSpec],
        patience: download::Patience,
    ) -> Result<Self> {
        fs::create_dir_all(&dir).map_err(|e| disk_error(&e))?;
        for entry in fs::read_dir(&dir).map_err(|e| disk_error(&e))?.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(".unpack-") || name.starts_with(".old-") {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        let inner = Inner { dir, models, downloading: Mutex::default(), patience };
        Ok(Self { inner: Arc::new(inner) })
    }

    /// Id of the model to offer first to somebody who speaks `language`: a
    /// BCP-47 code such as `en-GB`, the system language if the person chose
    /// none. `None` when it is not known. Computers with few processor cores get
    /// a smaller model where there is one.
    pub fn recommended_id(&self, language: Option<&str>) -> &'static str {
        catalogue::recommended(language, crate::system::cores())
    }

    /// Every known model with its state. `active_id` sets the `active` flag and
    /// `language` the `recommended` one, as in [`ModelStore::recommended_id`].
    pub fn list(&self, active_id: Option<&str>, language: Option<&str>) -> Vec<ModelInfo> {
        let recommended = self.recommended_id(language);
        self.inner
            .models
            .iter()
            .map(|spec| ModelInfo {
                id: spec.id.into(),
                name: spec.name.into(),
                description: spec.description.into(),
                languages: spec.languages.iter().map(|l| l.to_string()).collect(),
                download_bytes: spec.archive_bytes,
                disk_bytes: spec.disk_bytes(),
                speed: spec.speed,
                accuracy: spec.accuracy,
                recommended: spec.id == recommended,
                state: self.state(spec),
                active: active_id == Some(spec.id),
            })
            .collect()
    }

    /// Who made each model and under which licence, for the About page.
    pub fn credits(&self) -> Vec<&'static str> {
        self.inner.models.iter().map(|m| m.credit).collect()
    }

    fn state(&self, spec: &ModelSpec) -> ModelState {
        if self.downloading().contains(spec.id) {
            return ModelState::Downloading;
        }
        let dir = self.model_dir(spec);
        if !dir.is_dir() {
            ModelState::Absent
        } else if check_files(spec, &dir).is_ok() {
            ModelState::Ready
        } else {
            ModelState::Broken
        }
    }

    /// A model that is ready to load. Fails with `ModelMissing` or `ModelFailed`.
    pub fn installed(&self, id: &str) -> Result<InstalledModel> {
        let spec = self.find(id)?;
        let dir = self.model_dir(spec);
        if !dir.is_dir() {
            return Err(EngineError::new(
                ErrorKind::ModelMissing,
                "This speech model is not downloaded yet. Download it in settings.",
            ));
        }
        check_files(spec, &dir)?;
        Ok(InstalledModel { id: spec.id.into(), dir })
    }

    /// Remembers that a model could not be loaded, so that it shows as broken
    /// and can be downloaded again.
    pub fn mark_broken(&self, id: &str) {
        if let Ok(spec) = self.find(id) {
            let _ = fs::write(self.model_dir(spec).join(BROKEN_MARK), b"");
        }
    }

    /// Downloads, checks and unpacks a model. Blocks until done, on any thread.
    /// Picks up where an earlier attempt stopped, also after a restart.
    ///
    /// Progress arrives at most ten times a second and always ends with `Done`,
    /// `Failed` or `Cancelled`. A model that is already there is `Done` at once.
    pub fn download(
        &self,
        id: &str,
        cancel: &CancelToken,
        progress: &(dyn Fn(DownloadProgress) + Sync),
    ) -> Result<InstalledModel> {
        let result = self.find(id).and_then(|spec| {
            if !self.downloading().insert(spec.id) {
                return Err(EngineError::new(ErrorKind::Busy, "This model is already being downloaded."));
            }
            let _busy = Busy(self, spec.id);
            self.install(spec, cancel, progress)
        });
        // A second request for a running download must not end the first one's bar.
        if !matches!(&result, Err(e) if e.kind() == ErrorKind::Busy) {
            let (phase, error) = match &result {
                Ok(_) => (Phase::Done, None),
                Err(e) if e.kind() == ErrorKind::Cancelled => (Phase::Cancelled, None),
                Err(e) => (Phase::Failed, Some(e.message().to_string())),
            };
            let total = self.find(id).map_or(0, |m| m.archive_bytes);
            progress(DownloadProgress {
                id: id.into(),
                received_bytes: if phase == Phase::Done { total } else { 0 },
                total_bytes: total,
                phase,
                error,
            });
        }
        result
    }

    fn install(
        &self,
        spec: &'static ModelSpec,
        cancel: &CancelToken,
        progress: &(dyn Fn(DownloadProgress) + Sync),
    ) -> Result<InstalledModel> {
        let target = self.model_dir(spec);
        if check_files(spec, &target).is_ok() {
            return Ok(InstalledModel { id: spec.id.into(), dir: target });
        }
        let downloads = self.inner.dir.join(".downloads");
        fs::create_dir_all(&downloads).map_err(|e| disk_error(&e))?;
        let partial = self.partial(spec);
        self.drop_outdated_downloads(spec, &partial);

        let have = fs::metadata(&partial).map_or(0, |m| m.len());
        let needed = spec.archive_bytes.saturating_sub(have) + spec.disk_bytes() + SPARE_BYTES;
        // When the system cannot tell, just try.
        if let Ok(free) = crate::system::free_bytes(&self.inner.dir) {
            if free < needed {
                return Err(EngineError::new(
                    ErrorKind::DiskFull,
                    format!(
                        "Not enough disk space. This model needs {} and {} are free.",
                        human_bytes(needed),
                        human_bytes(free)
                    ),
                ));
            }
        }

        let staging = self.inner.dir.join(format!(".unpack-{}", spec.id));
        let fetch = Fetch {
            spec,
            partial: &partial,
            staging: &staging,
            cancel,
            progress,
            patience: self.inner.patience,
        };
        let fetched = fetch.run();
        if fetched.is_err() {
            let _ = remove_dir_patiently(&staging);
        }
        fetched?;

        self.replace(&staging, &target).map_err(|e| disk_error(&e))?;
        let _ = remove_file_patiently(&partial);
        Ok(InstalledModel { id: spec.id.into(), dir: target })
    }

    /// Puts a finished folder in place of an older, damaged one.
    fn replace(&self, staging: &Path, target: &Path) -> io::Result<()> {
        if target.exists() {
            let name = target.file_name().unwrap_or_default().to_string_lossy();
            let old = self.inner.dir.join(format!(".old-{name}"));
            remove_dir_patiently(&old)?;
            rename_patiently(target, &old)?;
            let _ = fs::remove_dir_all(&old);
        }
        rename_patiently(staging, target)
    }

    /// Removes a model and any half-finished download of it. Drop the
    /// [`crate::Transcriber`] that uses the model first: Windows does not delete
    /// files that are in use.
    pub fn delete(&self, id: &str) -> Result<()> {
        let spec = self.find(id)?;
        if self.downloading().contains(spec.id) {
            return Err(EngineError::new(
                ErrorKind::Busy,
                "This model is being downloaded. Cancel the download first.",
            ));
        }
        let in_use = |e: io::Error| {
            EngineError::new(
                ErrorKind::Io,
                "The model could not be deleted because it is in use. Try again in a moment.",
            )
            .with_detail(e)
        };
        remove_file_patiently(&self.partial(spec)).map_err(in_use)?;
        remove_dir_patiently(&self.model_dir(spec)).map_err(in_use)
    }

    fn find(&self, id: &str) -> Result<&'static ModelSpec> {
        self.inner.models.iter().find(|m| m.id == id).ok_or_else(|| {
            EngineError::new(
                ErrorKind::ModelMissing,
                "This speech model does not exist. Choose another one in settings.",
            )
            .with_detail(id)
        })
    }

    fn model_dir(&self, spec: &ModelSpec) -> PathBuf {
        self.inner.dir.join(spec.id)
    }

    /// The name carries the hash, so a new version never continues an old file.
    fn partial(&self, spec: &ModelSpec) -> PathBuf {
        let name = format!("{}-{}.part", spec.id, &spec.archive_sha256[..12]);
        self.inner.dir.join(".downloads").join(name)
    }

    fn drop_outdated_downloads(&self, spec: &ModelSpec, keep: &Path) {
        let Some(entries) = keep.parent().and_then(|dir| fs::read_dir(dir).ok()) else { return };
        let ours = |name: &str| {
            let rest = name.strip_prefix(spec.id).and_then(|r| r.strip_prefix('-'));
            rest.is_some_and(|r| r.len() == 12 + ".part".len() && r.ends_with(".part"))
        };
        for entry in entries.flatten() {
            if entry.path() != keep && ours(&entry.file_name().to_string_lossy()) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    fn downloading(&self) -> MutexGuard<'_, HashSet<&'static str>> {
        self.inner.downloading.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Frees the download slot, also after a panic.
struct Busy<'a>(&'a ModelStore, &'static str);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.downloading().remove(self.1);
    }
}

fn damaged(detail: impl std::fmt::Display) -> EngineError {
    EngineError::new(
        ErrorKind::ModelFailed,
        "The files of this speech model are damaged. Download it again in settings.",
    )
    .with_detail(detail)
}

/// Quick check: every file is there, with the right size.
pub(crate) fn check_files(spec: &ModelSpec, dir: &Path) -> Result<()> {
    if dir.join(BROKEN_MARK).exists() {
        return Err(damaged("marked as broken"));
    }
    for file in spec.files {
        match fs::metadata(dir.join(file.name)) {
            Ok(meta) if meta.is_file() && meta.len() == file.bytes => {}
            Ok(meta) => {
                return Err(damaged(format!("{}: {} of {} bytes", file.name, meta.len(), file.bytes)));
            }
            Err(e) => return Err(damaged(format!("{}: {e}", file.name))),
        }
    }
    Ok(())
}

/// Leaves a mark while a model is being opened.
///
/// Some kinds of damage make the speech library end the whole process. The mark
/// then is still there at the next start, and every file is checked in full
/// before it is opened again. Without that, the app could never start.
pub(crate) struct Opening(PathBuf);

impl Opening {
    pub fn begin(spec: &ModelSpec, dir: &Path) -> Result<Self> {
        check_files(spec, dir)?;
        let mark = dir.join(OPENING_MARK);
        if mark.exists() {
            for file in spec.files {
                let hash = hash_file(&dir.join(file.name)).map_err(|e| damaged(e))?;
                if hash != file.sha256 {
                    let _ = fs::write(dir.join(BROKEN_MARK), b"");
                    let _ = fs::remove_file(&mark);
                    return Err(damaged(format!("{} changed", file.name)));
                }
            }
        }
        // On a read-only disk there is no mark, and that is fine.
        let _ = fs::write(&mark, b"");
        Ok(Self(mark))
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub(crate) fn disk_error(error: &io::Error) -> EngineError {
    if error.kind() == io::ErrorKind::StorageFull {
        EngineError::new(ErrorKind::DiskFull, "The disk is full. Free some space and try again.")
    } else {
        EngineError::new(ErrorKind::Io, "The folder for speech models cannot be written to.")
    }
    .with_detail(error)
}

fn human_bytes(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else {
        format!("{} MB", bytes.div_ceil(1_000_000))
    }
}
