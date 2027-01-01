//! Unpacks a model archive while it still arrives, and trusts nothing in it.
//!
//! Only files that the catalogue names are written, each to a name we chose,
//! and each must have the size and SHA-256 we expect. An archive that holds
//! links, device files or paths that point elsewhere is refused as a whole.

use crate::store::CancelToken;
use crate::catalogue::ModelSpec;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

const BLOCK: usize = 128 * 1024;
/// More entries than any real model archive has.
const MAX_ENTRIES: usize = 1_000;

/// How far the download has come. The unpacker waits on it.
#[derive(Default)]
pub(crate) struct Arrival {
    state: Mutex<(u64, bool)>,
    changed: Condvar,
}

impl Arrival {
    /// Never goes back: after a server had to start over, the first bytes come
    /// a second time, and the unpacker may be past them already.
    pub fn advance(&self, bytes: u64) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.0 = state.0.max(bytes);
        drop(state);
        self.changed.notify_all();
    }

    /// Makes the unpacker stop.
    pub fn abandon(&self) {
        self.state.lock().unwrap_or_else(|p| p.into_inner()).1 = true;
        self.changed.notify_all();
    }

    /// Waits until more than `position` bytes are there. `None` when abandoned.
    fn wait_beyond(&self, position: u64) -> Option<u64> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        while !state.1 && state.0 <= position {
            state = self
                .changed
                .wait_timeout(state, Duration::from_millis(500))
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
        (!state.1).then_some(state.0)
    }
}

/// Reads the archive file as it grows and hashes everything that passes.
struct GrowingFile<'a> {
    file: File,
    position: u64,
    total: u64,
    arrival: &'a Arrival,
    hash: Sha256,
    seen: &'a (dyn Fn(u64) + Sync),
}

impl Read for GrowingFile<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.position >= self.total || buffer.is_empty() {
            return Ok(0);
        }
        let there = self
            .arrival
            .wait_beyond(self.position)
            .ok_or_else(|| io::Error::new(io::ErrorKind::Interrupted, Abandoned))?;
        let most = (there.min(self.total) - self.position).min(buffer.len() as u64) as usize;
        let read = self.file.read(&mut buffer[..most])?;
        if read == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the download shrank"));
        }
        self.hash.update(&buffer[..read]);
        self.position += read as u64;
        (self.seen)(self.position);
        Ok(read)
    }
}

#[derive(Debug)]
struct Abandoned;

impl std::fmt::Display for Abandoned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("abandoned")
    }
}

impl std::error::Error for Abandoned {}

#[derive(Debug)]
pub(crate) enum UnpackError {
    /// The archive is not the one we know, or it is hostile.
    Bad(String),
    /// The disk is full or not writable.
    Disk(io::Error),
    /// The download gave up.
    Abandoned,
}

/// Unpacks the archive at `archive` into the new folder `staging`, or moves it
/// there if it is not an archive but the model itself.
///
/// Returns only when the whole archive was read and its hash is right, so the
/// folder can be used as it is.
pub(crate) fn unpack(
    spec: &ModelSpec,
    archive: &Path,
    arrival: &Arrival,
    staging: &Path,
    seen: &(dyn Fn(u64) + Sync),
) -> Result<(), UnpackError> {
    crate::files::remove_dir_patiently(staging).map_err(UnpackError::Disk)?;
    fs::create_dir_all(staging).map_err(UnpackError::Disk)?;
    let file = File::open(archive).map_err(UnpackError::Disk)?;
    let source = GrowingFile {
        file,
        position: 0,
        total: spec.archive_bytes,
        arrival,
        hash: Sha256::new(),
        seen,
    };
    if spec.root.is_empty() {
        return take_file(spec, source, archive, staging);
    }
    let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(source));
    let outcome = write_files(spec, &mut tar, staging);
    let mut source = tar.into_inner().into_inner();
    outcome?;

    // Whatever comes after the last file counts for the hash too.
    let mut rest = vec![0u8; BLOCK];
    while source.read(&mut rest).map_err(classify)? > 0 {}
    let hash = hex(&source.hash.finalize());
    if hash != spec.archive_sha256 {
        return Err(UnpackError::Bad(format!("the archive has hash {hash}")));
    }
    Ok(())
}

/// The download is the one file of the model. It is hashed as it arrives and then
/// moved, not copied: it can be larger than what is left on the disk.
fn take_file(spec: &ModelSpec, mut source: GrowingFile<'_>, download: &Path, staging: &Path) -> Result<(), UnpackError> {
    let mut buffer = vec![0u8; BLOCK];
    while source.read(&mut buffer).map_err(classify)? > 0 {}
    let hash = hex(&source.hash.finalize());
    if hash != spec.archive_sha256 {
        return Err(UnpackError::Bad(format!("the file has hash {hash}")));
    }
    drop(source.file);
    // After a power cut, a file of the right size full of zeros would look fine.
    fs::OpenOptions::new().write(true).open(download).and_then(|f| f.sync_all()).map_err(UnpackError::Disk)?;
    crate::files::rename_patiently(download, &staging.join(spec.files[0].name)).map_err(UnpackError::Disk)
}

fn write_files<R: Read>(
    spec: &ModelSpec,
    tar: &mut tar::Archive<R>,
    staging: &Path,
) -> Result<(), UnpackError> {
    let mut found = vec![false; spec.files.len()];
    let mut buffer = vec![0u8; BLOCK];
    let mut budget = spec.disk_bytes() * 4 + 64_000_000;
    for (count, entry) in tar.entries().map_err(classify)?.enumerate() {
        let mut entry = entry.map_err(classify)?;
        if count >= MAX_ENTRIES {
            return Err(UnpackError::Bad("too many files".into()));
        }
        budget = budget
            .checked_sub(entry.size())
            .ok_or_else(|| UnpackError::Bad("the contents are far too large".into()))?;
        let path = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        let kind = entry.header().entry_type();
        if !(kind.is_file() || kind.is_dir()) {
            return Err(UnpackError::Bad(format!("{path} is not a plain file")));
        }
        if escapes(&path) {
            return Err(UnpackError::Bad(format!("{path} points outside the archive")));
        }
        let inner = path.trim_start_matches("./").strip_prefix(spec.root);
        let Some(name) = inner.and_then(|p| p.strip_prefix('/')) else { continue };
        let Some(at) = spec.files.iter().position(|f| f.name == name) else { continue };
        if !kind.is_file() {
            return Err(UnpackError::Bad(format!("{path} should be a file")));
        }
        let wanted = &spec.files[at];
        if std::mem::replace(&mut found[at], true) {
            return Err(UnpackError::Bad(format!("{path} is there twice")));
        }
        if entry.size() != wanted.bytes {
            return Err(UnpackError::Bad(format!("{path} has {} bytes", entry.size())));
        }

        // The name comes from the catalogue, never from the archive.
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(staging.join(wanted.name))
            .map_err(UnpackError::Disk)?;
        let mut hash = Sha256::new();
        let mut written = 0;
        loop {
            let read = entry.read(&mut buffer).map_err(classify)?;
            if read == 0 {
                break;
            }
            hash.update(&buffer[..read]);
            out.write_all(&buffer[..read]).map_err(UnpackError::Disk)?;
            written += read as u64;
        }
        if written != wanted.bytes || hex(&hash.finalize()) != wanted.sha256 {
            return Err(UnpackError::Bad(format!("{path} is not the file we expect")));
        }
        // After a power cut, a file of the right size full of zeros would look fine.
        out.sync_all().map_err(UnpackError::Disk)?;
    }
    match found.iter().position(|f| !f) {
        Some(missing) => {
            Err(UnpackError::Bad(format!("{} is missing", spec.files[missing].name)))
        }
        None => Ok(()),
    }
}

/// Reading fails because the archive is damaged, or because we were told to stop.
fn classify(error: io::Error) -> UnpackError {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(&error);
    while let Some(e) = source {
        if e.is::<Abandoned>() {
            return UnpackError::Abandoned;
        }
        let inner = e.downcast_ref::<io::Error>().and_then(|io| io.get_ref());
        source = match inner {
            Some(inner) => Some(inner),
            None => e.source(),
        };
    }
    UnpackError::Bad(error.to_string())
}

/// True for names that would leave the folder on any system.
fn escapes(path: &str) -> bool {
    path.starts_with(['/', '\\'])
        || path.contains(['\\', ':', '\0'])
        || path.split('/').any(|part| part == "..")
}

pub(crate) fn hash_file(path: &Path) -> io::Result<String> {
    let hash = hash_file_unless(path, &CancelToken::new(), &|| {})?;
    hash.ok_or_else(|| io::ErrorKind::Interrupted.into())
}

/// Like [`hash_file`], but gives up with `None` as soon as `cancel` says so.
/// `between` runs before each block, so that tests can step in.
pub(crate) fn hash_file_unless(
    path: &Path,
    cancel: &CancelToken,
    between: &dyn Fn(),
) -> io::Result<Option<String>> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; BLOCK];
    loop {
        between();
        if cancel.is_cancelled() {
            return Ok(None);
        }
        match file.read(&mut buffer)? {
            0 => return Ok(Some(hex(&hash.finalize()))),
            read => hash.update(&buffer[..read]),
        }
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
