//! Connects the core to the windows and the tray.
use crate::{bar, tray};
use parking_lot::Mutex;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, OnceLock};
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager};
use uttered_core::app::{Core, Ui};
use uttered_core::model::*;

pub struct Shell {
    pub app: AppHandle,
    pub core: Arc<Core>,
    pub bar: bar::Bar,
    /// The tray line that starts and stops a dictation. Only the main thread
    /// may lock this: changing a menu waits for that thread.
    pub toggle: Mutex<Option<tauri::menu::MenuItem<tauri::Wry>>>,
    /// The line that starts and stops the recording of a meeting. The same rule.
    pub meeting_item: Mutex<Option<tauri::menu::MenuItem<tauri::Wry>>>,
    /// What was told last, because most news of a meeting is only its clock.
    pub meeting: Mutex<MeetingState>,
    /// Whether Uttered was last told to open at sign-in. `None` until the start is over.
    pub login: Mutex<Option<bool>>,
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

    /// Whether the person is in one of Uttered's own windows. Asks the system:
    /// what a page believes about its focus is not always true.
    pub fn in_front(&self) -> bool {
        #[cfg(windows)]
        return uttered_core::keys::windows::ours_in_front();
        #[cfg(not(windows))]
        self.app.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false))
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
    if let Some(page) = page {
        if PAGE_READY.load(SeqCst) {
            let _ = app.emit_to("main", "navigate", Navigate { page: page.into() });
        } else if let Ok(mut url) = w.url() {
            // An event would be lost, so the page starts there instead.
            url.set_fragment(Some(&format!("/{page}")));
            let _ = w.navigate(url);
        }
    }
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
}

/// The main window's page has loaded and listens for events.
pub static PAGE_READY: AtomicBool = AtomicBool::new(false);

/// Colours of an empty page, so that the window does not flash white.
pub fn background(theme: tauri::Theme) -> Color {
    match theme {
        tauri::Theme::Dark => Color(17, 14, 20, 255),
        _ => Color(255, 255, 255, 255),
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
            shell.bar.on_session(state);
            tray::on_session(shell, state);
        }
    }
    fn level(&self, level: &uttered_engine::Level) {
        emit(&self.app, "level", level);
    }
    fn partial(&self, text: &str) {
        emit(&self.app, "partial", Partial { text: text.into() });
    }
    fn meeting(&self, state: &MeetingState) {
        emit(&self.app, "meeting", state);
        if let Some(shell) = self.shell.get() {
            let before = std::mem::replace(&mut *shell.meeting.lock(), state.clone());
            shell.bar.on_meeting(&before, state);
            tray::on_meeting(shell, &before, state);
        }
    }
    fn meeting_level(&self, level: &MeetingLevel) {
        emit(&self.app, "meetingLevel", level);
    }
    fn meeting_lines(&self, lines: &MeetingLines) {
        emit(&self.app, "meetingLines", lines);
    }
    fn meetings_changed(&self) {
        emit(&self.app, "meetingsChanged", ());
    }
    fn notes_changed(&self) {
        emit(&self.app, "notesChanged", ());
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
