//! Speech models: which are there, and the one that is loaded.
use crate::model::*;
use parking_lot::{Condvar, Mutex};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use uttered_engine as engine;
use uttered_engine::{CancelToken, EngineError, ErrorKind, ModelStore, Transcriber};

enum Loaded {
    Nothing,
    Loading(String),
    Ready(String, Transcriber),
    Failed(String, EngineError),
}

struct Inner {
    store: ModelStore,
    loaded: Mutex<Loaded>,
    changed: Condvar,
    downloads: Mutex<HashMap<String, CancelToken>>,
}

#[derive(Clone)]
pub struct Models(Arc<Inner>);

impl Models {
    pub fn open(dir: &Path) -> Result<Self> {
        Ok(Self(Arc::new(Inner {
            store: ModelStore::open(dir)?,
            loaded: Mutex::new(Loaded::Nothing),
            changed: Condvar::new(),
            downloads: Mutex::default(),
        })))
    }

    /// Uses this recogniser instead of a downloaded model.
    pub fn preload(&self, t: Transcriber) {
        *self.0.loaded.lock() = Loaded::Ready("test".into(), t);
        self.0.changed.notify_all();
    }

    pub fn list(&self, active: &str, language: &str) -> Vec<engine::ModelInfo> {
        self.0.store.list(Some(active), spoken(language).as_deref())
    }

    pub fn recommended(&self, language: &str) -> &'static str {
        self.0.store.recommended_id(spoken(language).as_deref())
    }

    pub fn has(&self, id: &str) -> bool {
        matches!(&*self.0.loaded.lock(), Loaded::Ready(..)) || self.0.store.installed(id).is_ok()
    }

    /// Loads a model in the background, unless it is loaded already. Until then
    /// recordings are kept and transcribed once it is ready.
    pub fn load(&self, id: &str) {
        {
            let mut l = self.0.loaded.lock();
            if matches!(&*l, Loaded::Loading(i) | Loaded::Ready(i, _) if i == id || i == "test") {
                return;
            }
            *l = Loaded::Loading(id.into());
        }
        let (me, id) = (self.clone(), id.to_string());
        let _ = std::thread::Builder::new().name("model".into()).spawn(move || {
            let started = std::time::Instant::now();
            let result = me.0.store.installed(&id).and_then(|m| engine::load(&m)).and_then(Transcriber::new);
            let mut l = me.0.loaded.lock();
            // Another model may have been chosen meanwhile.
            if !matches!(&*l, Loaded::Loading(i) if *i == id) {
                return;
            }
            *l = match result {
                Ok(t) => {
                    t.warm_up();
                    log::info!("model: {id} loaded in {} ms", started.elapsed().as_millis());
                    Loaded::Ready(id, t)
                }
                Err(e) => {
                    log::error!("model: {id} did not load: {:?}", e.kind());
                    if e.kind() == ErrorKind::ModelFailed {
                        me.0.store.mark_broken(&id);
                    }
                    Loaded::Failed(id, e)
                }
            };
            me.0.changed.notify_all();
        });
    }

    fn unload(&self, id: &str) {
        let mut l = self.0.loaded.lock();
        if matches!(&*l, Loaded::Loading(i) | Loaded::Ready(i, _) | Loaded::Failed(i, _) if i == id) {
            *l = Loaded::Nothing;
        }
    }

    /// The loaded model, waiting for it if it is on its way.
    pub fn get(&self, wait: Duration) -> Result<Transcriber, EngineError> {
        let mut l = self.0.loaded.lock();
        let end = std::time::Instant::now() + wait;
        loop {
            match &*l {
                Loaded::Ready(_, t) => return Ok(t.clone()),
                Loaded::Failed(_, e) => return Err(e.clone()),
                Loaded::Nothing => {
                    return Err(EngineError::new(ErrorKind::ModelMissing, "Download a speech model first."))
                }
                Loaded::Loading(_) => {
                    if self.0.changed.wait_until(&mut l, end).timed_out() {
                        return Err(EngineError::new(
                            ErrorKind::ModelFailed,
                            "The speech model is taking too long to load. Restart Uttered, or choose a smaller model.",
                        ));
                    }
                }
            }
        }
    }

    /// The model if it can be used this instant.
    pub fn now(&self) -> Option<Transcriber> {
        match &*self.0.loaded.lock() {
            Loaded::Ready(_, t) => Some(t.clone()),
            _ => None,
        }
    }

    /// Starts a download. `progress` runs on its thread, `done` at the very end.
    pub fn download(
        &self,
        id: &str,
        progress: impl Fn(engine::DownloadProgress) + Send + Sync + 'static,
        done: impl FnOnce(bool) + Send + 'static,
    ) -> Result<()> {
        let cancel = CancelToken::new();
        {
            let mut d = self.0.downloads.lock();
            if d.contains_key(id) {
                return Ok(());
            }
            d.insert(id.into(), cancel.clone());
        }
        let (me, id) = (self.clone(), id.to_string());
        std::thread::Builder::new()
            .name("download".into())
            .spawn(move || {
                let result = me.0.store.download(&id, &cancel, &progress);
                me.0.downloads.lock().remove(&id);
                if let Err(e) = &result {
                    log::warn!("model: download of {id} ended: {:?}", e.kind());
                }
                done(result.is_ok());
            })
            .map(drop)
            .map_err(|_| AppError::new("internal", "The download could not start. Restart Uttered."))
    }

    pub fn cancel_download(&self, id: &str) {
        if let Some(c) = self.0.downloads.lock().get(id) {
            c.cancel();
        }
    }

    pub fn downloading(&self) -> bool {
        !self.0.downloads.lock().is_empty()
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        self.unload(id);
        Ok(self.0.store.delete(id)?)
    }

    pub fn fits_language(&self, id: &str) -> Vec<String> {
        self.0.store.list(None, None).into_iter().find(|m| m.id == id).map_or(vec![], |m| m.languages)
    }
}

/// The language in the settings, or the system's if they say "auto".
fn spoken(setting: &str) -> Option<String> {
    if setting != "auto" {
        return Some(setting.to_string());
    }
    system_language()
}

#[cfg(target_os = "windows")]
fn system_language() -> Option<String> {
    let mut name = [0u16; 85];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut name) };
    (n > 1).then(|| String::from_utf16_lossy(&name[..n as usize - 1]))
}

#[cfg(not(target_os = "windows"))]
fn system_language() -> Option<String> {
    let lang = std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")).ok()?;
    let code = lang.split(['.', '@']).next()?.replace('_', "-");
    (code.len() >= 2 && code != "POSIX").then_some(code).filter(|c| c != "C")
}
