//! Every command of the contract. They run on worker threads, because the main
//! thread draws the windows.
use crate::bar;
use crate::model::*;
use crate::shell::Shell;
use serde_json::Value;
use std::sync::Arc;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use uttered_core::session::Event;
use uttered_core::writing::Writer;
use uttered_core::{permissions, update};

type App<'a> = State<'a, Arc<Shell>>;

#[tauri::command(async)]
pub fn get_settings(app: App<'_>) -> Settings {
    app.core.settings()
}

#[tauri::command(async)]
pub fn update_settings(app: App<'_>, patch: Value) -> Result<Settings> {
    app.core.update_settings(&patch)
}

#[tauri::command(async)]
pub fn set_polish_key(app: App<'_>, key: Option<String>) -> Result<Settings> {
    app.core.set_polish_key(key.as_deref())
}

#[tauri::command(async)]
pub fn test_polish(app: App<'_>) -> PolishTest {
    app.core.test_polish()
}

#[tauri::command(async)]
pub fn validate_shortcut(app: App<'_>, shortcut: String, slot: String) -> ShortcutCheck {
    app.core.validate_shortcut(&shortcut, &slot)
}

#[tauri::command(async)]
pub fn start_shortcut_capture(app: App<'_>) -> Result<()> {
    app.core.capture_shortcut(true)
}

#[tauri::command(async)]
pub fn stop_shortcut_capture(app: App<'_>) -> Result<()> {
    app.core.capture_shortcut(false)
}

#[tauri::command(async)]
pub fn list_microphones() -> Result<Vec<uttered_engine::Microphone>> {
    Ok(uttered_engine::list_microphones()?)
}

#[tauri::command(async)]
pub fn start_mic_test(app: App<'_>) {
    app.core.test_microphone(true);
}

#[tauri::command(async)]
pub fn stop_mic_test(app: App<'_>) {
    app.core.test_microphone(false);
}

#[tauri::command(async)]
pub fn get_permissions(app: App<'_>) -> Permissions {
    permissions::read(app.core.keys_problem().is_some())
}

#[tauri::command(async)]
pub fn request_permission(app: App<'_>, handle: AppHandle, which: String) -> Result<Permissions> {
    if which == "microphone" && cfg!(windows) {
        // Windows has no question to ask desktop apps, only this page.
        handle
            .opener()
            .open_url("ms-settings:privacy-microphone", None::<&str>)
            .map_err(|_| AppError::new("internal", "Open Windows settings, then Privacy, then Microphone."))?;
    }
    Ok(permissions::read(app.core.keys_problem().is_some()))
}

// --- models -------------------------------------------------------------

#[tauri::command(async)]
pub fn list_models(app: App<'_>) -> Vec<uttered_engine::ModelInfo> {
    app.models()
}

#[tauri::command(async)]
pub fn download_model(app: App<'_>, id: String) -> Result<Vec<uttered_engine::ModelInfo>> {
    let (on_progress, on_done) = (app.inner().clone(), app.inner().clone());
    let model = id.clone();
    app.core.models.download(
        &id,
        move |p| on_progress.emit("modelProgress", &p),
        move |ok| {
            // The first model is used straight away.
            let core = &on_done.core;
            if ok {
                if !core.models.has(&core.settings().model_id) {
                    let _ = core.update_settings(&serde_json::json!({ "modelId": model }));
                }
                core.models.load(&core.settings().model_id);
            }
        },
    )?;
    Ok(app.models())
}

#[tauri::command(async)]
pub fn cancel_download(app: App<'_>, id: String) -> Vec<uttered_engine::ModelInfo> {
    app.core.models.cancel_download(&id);
    app.models()
}

#[tauri::command(async)]
pub fn delete_model(app: App<'_>, id: String) -> Result<Vec<uttered_engine::ModelInfo>> {
    app.core.models.delete(&id)?;
    Ok(app.models())
}

#[tauri::command(async)]
pub fn activate_model(app: App<'_>, id: String) -> Result<Vec<uttered_engine::ModelInfo>> {
    if !app.core.models.has(&id) {
        return Err(AppError::new("modelMissing", "Download this model first."));
    }
    app.core.update_settings(&serde_json::json!({ "modelId": id }))?;
    app.core.models.load(&id);
    Ok(app.models())
}

// --- session ------------------------------------------------------------

#[tauri::command(async)]
pub fn get_session(app: App<'_>) -> SessionState {
    app.core.session().state()
}

#[tauri::command(async)]
pub fn start_session(app: App<'_>, mode: Mode) {
    app.core.session().send(Event::Start(mode));
}

#[tauri::command(async)]
pub fn finish_session(app: App<'_>) {
    app.core.session().send(Event::Finish);
}

#[tauri::command(async)]
pub fn cancel_session(app: App<'_>) {
    app.core.session().send(Event::Cancel);
}

/// The shortcut page starts a session just to see whether the keys get through.
/// Ends that, unless another program is in front: then somebody is talking to it.
#[tauri::command(async)]
pub fn end_shortcut_check(app: App<'_>) {
    if app.in_front() {
        app.core.session().send(Event::Cancel);
        // No "Cancelled" left on the bar either.
        app.core.session().send(Event::Dismiss);
    }
}

#[tauri::command(async)]
pub fn undo_cancel(app: App<'_>) {
    app.core.session().send(Event::Undo);
}

#[tauri::command(async)]
pub fn dismiss_notice(app: App<'_>) {
    app.core.session().send(Event::Dismiss);
}

// --- history ------------------------------------------------------------

#[tauri::command(async)]
pub fn list_history(app: App<'_>, query: String, before: Option<i64>, limit: u32) -> Result<HistoryPage> {
    app.core.store_or_error()?.list_history(&query, before, limit)
}

#[tauri::command(async)]
pub fn delete_history(app: App<'_>, ids: Vec<String>) -> Result<()> {
    app.core.store_or_error()?.delete_history(&ids)?;
    app.emit("historyChanged", ());
    Ok(())
}

#[tauri::command(async)]
pub fn clear_history(app: App<'_>) -> Result<()> {
    app.core.store_or_error()?.clear_history()?;
    app.core.sweep(std::time::Duration::ZERO);
    app.emit("historyChanged", ());
    Ok(())
}

#[tauri::command(async)]
pub fn retry_history(app: App<'_>, id: String) -> Result<HistoryEntry> {
    app.core.retry_history(&id)
}

#[tauri::command(async)]
pub fn copy_text(app: App<'_>, text: String) -> Result<()> {
    app.core.desktop.copy(&text).map_err(|_| {
        AppError::new("clipboard", "The clipboard is in use by another program. Try again in a moment.")
    })
}

#[tauri::command(async)]
pub fn paste_last(app: App<'_>) {
    app.core.session().send(Event::Press(uttered_core::session::Slot::PasteLast));
}

#[tauri::command(async)]
pub fn get_stats(app: App<'_>) -> Result<Stats> {
    app.core.store_or_error()?.stats()
}

// --- words, snippets, notes ----------------------------------------------

#[tauri::command(async)]
pub fn list_dictionary(app: App<'_>) -> Result<Vec<DictionaryEntry>> {
    app.core.store_or_error()?.dictionary()
}

#[tauri::command(async)]
pub fn save_dictionary_entry(app: App<'_>, entry: DictionaryEntry) -> Result<Vec<DictionaryEntry>> {
    app.changed("dictionaryChanged", app.core.store_or_error()?.save_dictionary(entry))
}

#[tauri::command(async)]
pub fn delete_dictionary_entry(app: App<'_>, id: String) -> Result<Vec<DictionaryEntry>> {
    app.changed("dictionaryChanged", app.core.store_or_error()?.delete_dictionary(&id))
}

#[tauri::command(async)]
pub fn import_words(app: App<'_>, text: String) -> Result<ImportResult> {
    app.changed("dictionaryChanged", app.core.store_or_error()?.import_words(&text))
}

#[tauri::command(async)]
pub fn list_snippets(app: App<'_>) -> Result<Vec<Snippet>> {
    app.core.store_or_error()?.snippets()
}

#[tauri::command(async)]
pub fn save_snippet(app: App<'_>, snippet: Snippet) -> Result<Vec<Snippet>> {
    app.changed("snippetsChanged", app.core.store_or_error()?.save_snippet(snippet))
}

#[tauri::command(async)]
pub fn delete_snippet(app: App<'_>, id: String) -> Result<Vec<Snippet>> {
    app.changed("snippetsChanged", app.core.store_or_error()?.delete_snippet(&id))
}

#[tauri::command(async)]
pub fn list_notes(app: App<'_>) -> Result<Vec<Note>> {
    app.core.store_or_error()?.notes()
}

#[tauri::command(async)]
pub fn save_note(app: App<'_>, note: Note) -> Result<Vec<Note>> {
    app.changed("notesChanged", app.core.store_or_error()?.save_note(note))
}

#[tauri::command(async)]
pub fn delete_note(app: App<'_>, id: String) -> Result<Vec<Note>> {
    // Through the core: a meeting that is being recorded into it has to stop first.
    app.changed("notesChanged", app.core.delete_note(&id))
}

// --- meetings -----------------------------------------------------------

#[tauri::command(async)]
pub fn get_meeting_state(app: App<'_>) -> MeetingState {
    app.core.meeting_state()
}

#[tauri::command(async)]
pub fn start_meeting(app: App<'_>, note_id: Option<String>) -> Result<String> {
    app.core.start_meeting(note_id.as_deref())
}

#[tauri::command(async)]
pub fn pause_meeting(app: App<'_>) {
    app.core.pause_meeting();
}

#[tauri::command(async)]
pub fn resume_meeting(app: App<'_>) {
    app.core.resume_meeting();
}

#[tauri::command(async)]
pub fn stop_meeting(app: App<'_>) {
    app.core.stop_meeting();
}

#[tauri::command(async)]
pub fn extend_meeting(app: App<'_>) -> Result<()> {
    app.core.extend_meeting()
}

#[tauri::command(async)]
pub fn keep_recording(app: App<'_>) {
    app.core.keep_recording();
}

#[tauri::command(async)]
pub fn discard_meeting(app: App<'_>, note_id: String) -> Result<()> {
    app.core.discard_meeting(&note_id)
}

#[tauri::command(async)]
pub fn list_meetings(app: App<'_>) -> Result<Vec<Meeting>> {
    app.core.list_meetings()
}

#[tauri::command(async)]
pub fn get_meeting(app: App<'_>, note_id: String) -> Result<Option<Meeting>> {
    app.core.get_meeting(&note_id)
}

#[tauri::command(async)]
pub fn get_meeting_lines(app: App<'_>, note_id: String, after: i64) -> Result<Vec<Line>> {
    app.core.get_meeting_lines(&note_id, after)
}

#[tauri::command(async)]
pub fn delete_meeting_lines(app: App<'_>, note_id: String, from: i64, to: Option<i64>) -> Result<Meeting> {
    app.core.delete_meeting_lines(&note_id, from, to)
}

#[tauri::command(async)]
pub fn write_meeting(app: App<'_>, note_id: String) -> Result<()> {
    app.core.write_meeting(&note_id)
}

#[tauri::command(async)]
pub fn cancel_writing(app: App<'_>, note_id: String) -> Result<()> {
    app.core.cancel_writing(&note_id)
}

#[tauri::command(async)]
pub fn list_writers(app: App<'_>) -> Vec<Writer> {
    app.core.list_writers()
}

#[tauri::command(async)]
pub fn download_writer(app: App<'_>, id: String) -> Result<Vec<Writer>> {
    let (on_progress, on_done) = (app.inner().clone(), app.inner().clone());
    app.core.download_writer(
        &id,
        move |p| on_progress.emit("modelProgress", &p),
        // Only now does the list say what became of it, so the pages read it again.
        move |_| on_done.emit("settingsChanged", on_done.core.settings()),
    )?;
    Ok(app.core.list_writers())
}

#[tauri::command(async)]
pub fn cancel_writer(app: App<'_>, id: String) -> Vec<Writer> {
    app.core.cancel_writer(&id);
    app.core.list_writers()
}

#[tauri::command(async)]
pub fn delete_writer(app: App<'_>, id: String) -> Result<Vec<Writer>> {
    app.core.delete_writer(&id)
}

#[tauri::command(async)]
pub fn save_written(app: App<'_>, note_id: String, written: Written) -> Result<Meeting> {
    app.core.save_written(&note_id, written)
}

#[tauri::command(async)]
pub fn delete_meeting_audio(app: App<'_>, note_id: String) -> Result<Meeting> {
    app.core.delete_meeting_audio(&note_id)
}

#[tauri::command(async)]
pub fn copy_meeting(app: App<'_>, note_id: String, what: MeetingPart) -> Result<()> {
    let text = app.core.meeting_markdown(&note_id, what)?;
    copy_text(app, text)
}

// --- the rest -----------------------------------------------------------

#[tauri::command(async)]
pub fn export_data(app: App<'_>, handle: AppHandle) -> Result<Option<String>> {
    let data = app.core.store_or_error()?.export(&app.core.settings())?;
    let Some(path) = handle
        .dialog()
        .file()
        .set_title("Export your data")
        .set_file_name("uttered-export.json")
        .add_filter("JSON", &["json"])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let failed = |_| AppError::new("disk", "The file could not be written there. Choose another folder.");
    let path = path.into_path().map_err(|_| AppError::new("disk", "Choose a folder on this computer."))?;
    let json = serde_json::to_vec_pretty(&data).expect("export is plain data");
    uttered_core::files::write_atomic(&path, &json).map_err(failed)?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command(async)]
pub fn preview_cleanup(app: App<'_>, raw: String, category: Category, tone: Option<Tone>) -> CleanupPreview {
    app.core.preview_cleanup(&raw, category, tone)
}

#[tauri::command(async)]
pub fn app_info(app: App<'_>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").into(),
        platform: Platform::current(),
        data_dir: app.core.paths.data.to_string_lossy().into_owned(),
        log_path: app.core.paths.log.to_string_lossy().into_owned(),
    }
}

#[tauri::command(async)]
pub fn check_for_updates(app: App<'_>) -> Result<UpdateInfo> {
    let info = update::check()?;
    if info.newer {
        app.emit("updateAvailable", &info);
    }
    Ok(info)
}

#[tauri::command(async)]
pub fn set_bar_size(app: App<'_>, width: f64, height: f64) {
    app.bar.resize(width, height);
}

#[tauri::command(async)]
pub fn set_bar_interactive(app: App<'_>, interactive: bool) {
    bar::set_interactive(&app, interactive);
}

/// Hosts that buttons in the interface lead to.
const HOSTS: &[&str] = &[
    "github.com",
    "ollama.com",
    "platform.openai.com",
    "console.anthropic.com",
    "platform.claude.com",
];

#[tauri::command(async)]
pub fn open_external(handle: AppHandle, url: String) -> Result<()> {
    if !may_open(&url) {
        return Err(AppError::new("notAllowed", "Uttered does not open this address."));
    }
    handle
        .opener()
        .open_url(url, None::<&str>)
        .map_err(|_| AppError::new("internal", "No web browser could be opened."))
}

fn may_open(url: &str) -> bool {
    let Ok(u) = tauri::Url::parse(url) else { return false };
    u.scheme() == "https"
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none()
        && u.host_str().is_some_and(|h| HOSTS.contains(&h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_https_addresses_open() {
        assert!(may_open("https://github.com/aashwatSingh/uttered/releases/latest"));
        for bad in [
            "http://github.com/", "https://github.com.evil.com/", "https://github.com@evil.com/", "file:///etc/passwd",
            "ms-settings:privacy", "https://evil.com/github.com", "https://github.com:8443/", "javascript:alert(1)", "",
        ] {
            assert!(!may_open(bad), "{bad}");
        }
    }

    /// The list Tauri checks, the handler and the windows' rights must agree.
    #[test]
    fn every_command_is_listed_handled_and_allowed() {
        let listed: Vec<&str> = include_str!("../commands.txt").split_whitespace().collect();
        let source = include_str!("commands.rs");
        let handler = include_str!("lib.rs");
        let rights = concat!(include_str!("../capabilities/main.json"), include_str!("../capabilities/bar.json"));
        for c in &listed {
            assert!(source.contains(&format!("pub fn {c}(")), "{c} is not written");
            assert!(handler.contains(&format!("commands::{c},")), "{c} is not handled");
            assert!(rights.contains(&format!("\"allow-{}\"", c.replace('_', "-"))), "{c} is not allowed");
        }
        let contract = include_str!("../../docs/CONTRACT.md");
        let table = contract.split("## Commands").nth(1).unwrap().split("\n## ").next().unwrap();
        for line in table.lines().filter(|l| l.starts_with("| `")) {
            let cell = line.split('|').nth(1).unwrap();
            for name in cell.split('`').skip(1).step_by(2) {
                assert!(listed.contains(&name), "the contract has {name}");
            }
        }
    }
}
