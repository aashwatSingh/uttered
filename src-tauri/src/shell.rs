//! Connects the core to the windows and the tray.
use crate::{bar, tray};
use parking_lot::Mutex;
use serde::Serialize;
use std::sync::{Arc, OnceLock};
use tauri::{AppHandle, Emitter, Manager};
use uttered_core::app::{Core, Ui};
use uttered_core::model::*;

pub struct Shell {
    pub app: AppHandle,
    pub core: Arc<Core>,
    pub bar: Mutex<bar::Bar>,
}

impl Shell {
    pub fn emit<T: Serialize + Clone>(&self, event: &str, payload: T) {
        emit(&self.app, event, payload);
    }

    /// Passes a result on, telling the windows if something changed.
    pub fn changed<T>(&self, event: &str, result: Result<T>) -> Result<T> {
        if result.is_ok() {
            self.emit(event, ());
        }
        result
    }

    pub fn models(&self) -> Vec<uttered_engine::ModelInfo> {
        let s = self.core.settings();
        self.core.models.list(&s.model_id, &s.language)
    }
}

pub fn emit<T: Serialize + Clone>(app: &AppHandle, event: &str, payload: T) {
    if let Err(e) = app.emit(event, payload) {
        log::warn!("could not send {event} to the windows: {e}");
    }
}

/// Shows the main window, and `page` in it.
pub fn show_main(app: &AppHandle, page: Option<&str>) {
    let Some(w) = app.get_webview_window("main") else { return };
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
    if let Some(page) = page {
        let _ = app.emit_to("main", "navigate", Navigate { page: page.into() });
    }
}

/// Hands the core's news to the windows.
pub struct Windows {
    pub app: AppHandle,
    /// Set once everything is up.
    pub shell: Arc<OnceLock<Arc<Shell>>>,
}

impl Ui for Windows {
    fn session(&self, state: &SessionState) {
        emit(&self.app, "session", state);
        if let Some(shell) = self.shell.get() {
            bar::on_session(shell, state);
            tray::on_session(shell, state);
        }
    }
    fn level(&self, level: &uttered_engine::Level) {
        emit(&self.app, "level", level);
    }
    fn partial(&self, text: &str) {
        emit(&self.app, "partial", Partial { text: text.into() });
    }
    fn history_changed(&self) {
        emit(&self.app, "historyChanged", ());
    }
    fn settings_changed(&self, settings: &Settings) {
        emit(&self.app, "settingsChanged", settings);
        if let Some(shell) = self.shell.get() {
            crate::follow_settings(shell, settings);
        }
    }
    fn shortcut_captured(&self, shortcut: &str) {
        emit(&self.app, "shortcutCaptured", ShortcutCaptured { shortcut: shortcut.into() });
    }
}
