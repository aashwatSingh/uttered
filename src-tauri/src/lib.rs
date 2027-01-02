//! Uttered: the windows, the tray and the commands around `uttered-core`.
mod bar;
mod commands;
pub mod model;
pub mod selftest;
mod shell;
mod tray;

use shell::{show_main, Shell, Windows};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, DeviceEventFilter, Listener, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
use uttered_core::app::{Core, Options, Paths};
use uttered_core::logfile::LogFile;
use uttered_core::meeting::Pretend;
use uttered_core::model::{MeetingState, Settings, Theme};
use uttered_core::{permissions, update};
use uttered_engine::{AudioSource, WavSource};

/// Given by the system when it starts Uttered at login.
const HIDDEN: &str = "--hidden";
/// Test builds take their sound from a file and may keep their data elsewhere.
const TEST_BUILD: bool = cfg!(any(debug_assertions, feature = "e2e"));

pub fn run() -> ExitCode {
    let shell = Arc::new(OnceLock::<Arc<Shell>>::new());
    let mine = shell.clone();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _dir| show_main(app, None)))
        .plugin(tauri_plugin_autostart::Builder::new().app_name("Uttered").args([HIDDEN]).build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        // The keyboard hook registers for raw input itself; two cannot.
        .device_event_filter(DeviceEventFilter::Always)
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::update_settings,
            commands::set_polish_key,
            commands::test_polish,
            commands::validate_shortcut,
            commands::start_shortcut_capture,
            commands::stop_shortcut_capture,
            commands::list_microphones,
            commands::start_mic_test,
            commands::stop_mic_test,
            commands::get_permissions,
            commands::request_permission,
            commands::list_models,
            commands::download_model,
            commands::cancel_download,
            commands::delete_model,
            commands::activate_model,
            commands::get_session,
            commands::start_session,
            commands::finish_session,
            commands::cancel_session,
            commands::end_shortcut_check,
            commands::undo_cancel,
            commands::dismiss_notice,
            commands::list_history,
            commands::delete_history,
            commands::clear_history,
            commands::retry_history,
            commands::copy_text,
            commands::get_stats,
            commands::list_dictionary,
            commands::save_dictionary_entry,
            commands::delete_dictionary_entry,
            commands::list_snippets,
            commands::save_snippet,
            commands::delete_snippet,
            commands::list_notes,
            commands::save_note,
            commands::delete_note,
            commands::get_meeting_state,
            commands::start_meeting,
            commands::pause_meeting,
            commands::resume_meeting,
            commands::stop_meeting,
            commands::extend_meeting,
            commands::keep_recording,
            commands::discard_meeting,
            commands::list_meetings,
            commands::get_meeting,
            commands::get_meeting_lines,
            commands::delete_meeting_lines,
            commands::write_meeting,
            commands::cancel_writing,
            commands::list_writers,
            commands::download_writer,
            commands::cancel_writer,
            commands::delete_writer,
            commands::save_written,
            commands::delete_meeting_audio,
            commands::copy_meeting,
            commands::import_words,
            commands::export_data,
            commands::preview_cleanup,
            commands::app_info,
            commands::check_for_updates,
            commands::set_bar_size,
            commands::set_bar_interactive,
            commands::open_external,
        ])
        .on_window_event(|window, event| {
            // Closing the window leaves Uttered in the tray (U5).
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if window.label() == "main" {
                    let _ = window.hide();
                }
            }
        })
        .setup(move |app| setup(app.handle(), mine).map_err(Into::into))
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(e) => {
            log::error!("start: {e}");
            log::logger().flush();
            eprintln!("Uttered could not start: {e}");
            return ExitCode::FAILURE;
        }
    };
    app.run(move |_, event| {
        if let (RunEvent::Exit, Some(shell)) = (event, shell.get()) {
            shell.core.shut_down();
            log::logger().flush();
        }
    });
    ExitCode::SUCCESS
}

fn data_folder(app: &AppHandle) -> tauri::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("UTTERED_DATA_DIR").filter(|_| TEST_BUILD) {
        return Ok(dir.into());
    }
    app.path().app_local_data_dir()
}

/// The microphone, or in test builds the file named by `UTTERED_FAKE_AUDIO`.
fn fake_audio() -> Option<Box<dyn AudioSource>> {
    let path = std::env::var_os("UTTERED_FAKE_AUDIO").filter(|_| TEST_BUILD)?;
    match WavSource::new(PathBuf::from(path), 1.0) {
        Ok(s) => Some(Box::new(s)),
        Err(e) => {
            log::error!("test sound: {e}");
            None
        }
    }
}

/// In test builds, `you.wav` and `them.wav` in the folder named by
/// `UTTERED_FAKE_MEETING` are recorded instead of the microphone and what the
/// computer plays, `UTTERED_FAKE_MEETING_SPEED` times faster than life.
fn fake_meeting() -> Option<Pretend> {
    let folder = PathBuf::from(std::env::var_os("UTTERED_FAKE_MEETING").filter(|_| TEST_BUILD)?);
    let speed = std::env::var("UTTERED_FAKE_MEETING_SPEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
    Some(Pretend { you: folder.join("you.wav"), them: folder.join("them.wav"), speed })
}

fn setup(app: &AppHandle, slot: Arc<OnceLock<Arc<Shell>>>) -> Result<(), Box<dyn std::error::Error>> {
    let paths = Paths::in_folder(&data_folder(app)?);
    paths.create()?;
    LogFile::new(&paths.log).install();
    log::info!("Uttered {} starts", env!("CARGO_PKG_VERSION"));

    let ui = Arc::new(Windows { app: app.clone(), shell: slot.clone() });
    let options = Options {
        desktop: uttered_core::desktop::native(),
        fake_audio: Arc::new(fake_audio),
        keyboard: true,
    };
    let core = Core::start(paths, ui, options)?;
    core.pretend_meetings(fake_meeting());
    let (bar, news) = bar::Bar::new();
    let shell = Arc::new(Shell {
        app: app.clone(),
        core,
        bar,
        toggle: Default::default(),
        meeting_item: Default::default(),
        meeting: parking_lot::Mutex::new(MeetingState::Idle),
        login: Default::default(),
    });
    // The pages call commands as soon as they load, which need the shell.
    app.manage(shell.clone());
    let _ = slot.set(shell.clone());

    let settings = shell.core.settings();
    let hidden = std::env::args().any(|a| a == HIDDEN) && settings.onboarded;
    main_window(app, !hidden, settings.theme)?;
    bar::create(app, shell.core.clone(), news)?;
    if let Err(e) = tray::create(&shell) {
        // Without a tray the window is the only way in, so it stays reachable
        // by starting Uttered again.
        log::warn!("tray: {e}");
    }
    follow_settings(&shell, &settings);

    // The bar asks for a page of the main window, which may be hidden.
    let handle = app.clone();
    app.listen_any("navigate", move |_| {
        if let Some(w) = handle.get_webview_window("main") {
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
    });
    watch_permissions(shell.clone());
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(60));
        let stamp = shell.core.paths.data.join("last-update-check");
        if shell.core.settings().check_for_updates && update::is_due(&stamp) {
            match update::check() {
                Ok(info) if info.newer => shell.emit("updateAvailable", &info),
                Ok(_) => {}
                Err(e) => log::info!("updates: {}", e.code),
            }
        }
        std::thread::sleep(Duration::from_secs(3600));
    });
    Ok(())
}

/// Tells the pages when the person changes a switch in the system settings (P2).
fn watch_permissions(shell: Arc<Shell>) {
    std::thread::spawn(move || {
        let read = || permissions::read(shell.core.keys_problem().is_some());
        let mut last = read();
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let visible = shell.app.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(false));
            if visible {
                let now = read();
                if now != last {
                    shell.emit("permissionsChanged", &now);
                    last = now;
                }
            }
        }
    });
}

fn main_window(app: &AppHandle, show: bool, theme: Theme) -> tauri::Result<()> {
    let theme = window_theme(theme);
    // Until the window exists, nobody knows what the system prefers.
    let first = theme.unwrap_or(tauri::Theme::Light);
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()));
    let window = for_tests(window)
        .title("Uttered")
        .inner_size(1080.0, 740.0)
        .min_inner_size(720.0, 520.0)
        .center()
        .theme(theme)
        .background_color(shell::background(first))
        .on_page_load(|_, load| {
            if load.event() == PageLoadEvent::Finished {
                shell::PAGE_READY.store(true, SeqCst);
            }
        })
        .visible(false)
        .build()?;
    if let Ok(real) = window.theme() {
        let _ = window.set_background_color(Some(shell::background(real)));
    }
    if show {
        let window = window.clone();
        // Give the page a moment to draw, so that no empty window flashes up.
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            let _ = window.show();
            let _ = window.set_focus();
        });
    }
    Ok(())
}

/// Lets the end-to-end driver on Windows talk to the pages. Both windows need
/// the same arguments, or WebView2 refuses the second one.
#[cfg(all(target_os = "windows", feature = "e2e"))]
pub(crate) fn for_tests<'a, M: Manager<tauri::Wry>>(
    window: WebviewWindowBuilder<'a, tauri::Wry, M>,
) -> WebviewWindowBuilder<'a, tauri::Wry, M> {
    // Setting any argument replaces the ones the window library uses itself.
    const USUAL: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";
    match std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS") {
        Ok(more) => window.additional_browser_args(&format!("{USUAL} {more}")),
        Err(_) => window,
    }
}

#[cfg(not(all(target_os = "windows", feature = "e2e")))]
pub(crate) fn for_tests<T>(window: T) -> T {
    window
}

fn window_theme(t: Theme) -> Option<tauri::Theme> {
    match t {
        Theme::System => None,
        Theme::Light => Some(tauri::Theme::Light),
        Theme::Dark => Some(tauri::Theme::Dark),
    }
}

/// What to do about opening at sign-in, if anything. `registered`: this copy is in the list
/// of Windows. Windows has a switch of its own for each program in that list (Task Manager,
/// Startup apps), and enabling turns it on again. So that happens only when somebody
/// changes the setting here, or when the list has lost us.
fn login_change(before: Option<bool>, wanted: bool, registered: bool) -> Option<bool> {
    let asked = before.is_some_and(|b| b != wanted);
    (asked && (wanted || registered) || before.is_none() && wanted != registered).then_some(wanted)
}

/// Whether the lists of programs that open at sign-in have Uttered, switched on or not. The
/// one for everybody has it if it was switched on by an administrator. `wanted`: then an entry
/// counts only if it is for this copy, or it has to be written again after a new installation
/// in another folder. To get rid of it any entry counts.
#[cfg(windows)]
fn opens_at_login(app: &AppHandle, wanted: bool) -> bool {
    let here = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    listed(&app.package_info().name, &here, wanted)
}

/// Where Windows keeps the programs that open at sign-in, for one account or for everybody.
#[cfg(windows)]
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// [`opens_at_login`] for the program in the file `program`, listed as `name`.
#[cfg(windows)]
fn listed(name: &str, program: &str, wanted: bool) -> bool {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    let program = program.to_lowercase();
    [CURRENT_USER, LOCAL_MACHINE].iter().any(|root| {
        let entry = root.open(RUN).and_then(|list| list.get_string(name));
        entry.is_ok_and(|e| !wanted || !program.is_empty() && e.to_lowercase().contains(&program))
    })
}
#[cfg(not(windows))]
fn opens_at_login(app: &AppHandle, _wanted: bool) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

/// Applies what the settings say about windows, login and tray.
pub(crate) fn follow_settings(shell: &Arc<Shell>, s: &Settings) {
    if let Some(w) = shell.app.get_webview_window("main") {
        let _ = w.set_theme(window_theme(s.theme));
        if let Ok(real) = w.theme() {
            let _ = w.set_background_color(Some(shell::background(real)));
        }
    }
    // Test runs must not leave the app behind in the login items.
    if !TEST_BUILD {
        let before = shell.login.lock().replace(s.launch_at_login);
        let login = shell.app.autolaunch();
        let result = match login_change(before, s.launch_at_login, opens_at_login(&shell.app, s.launch_at_login)) {
            Some(true) => login.enable(),
            Some(false) => login.disable(),
            None => Ok(()),
        };
        if let Err(e) = result {
            log::warn!("login: {e}");
        }
    }
    shell.bar.refresh();
    tray::refresh(shell);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_windows_has_for_opening_at_sign_in_is_left_alone() {
        for (before, wanted, registered, what) in [
            // At the start, and after a change of some other setting.
            (None, true, true, None),
            (Some(true), true, true, None),
            (Some(true), true, false, None),
            (Some(false), false, true, None),
            // The list has lost us, or has us though nobody wants it.
            (None, true, false, Some(true)),
            (None, false, true, Some(false)),
            (None, false, false, None),
            // Somebody changes it here.
            (Some(false), true, false, Some(true)),
            (Some(false), true, true, Some(true)),
            (Some(true), false, true, Some(false)),
            (Some(true), false, false, None),
        ] {
            assert_eq!(login_change(before, wanted, registered), what, "{before:?} {wanted} {registered}");
        }
    }

    /// On the real registry of the account that runs the tests, under a name of its own.
    #[cfg(windows)]
    #[test]
    fn the_list_of_windows_for_sign_in_is_read_as_it_is() {
        use windows_registry::{Type, CURRENT_USER};
        /// Where Task Manager notes which of the listed programs are switched off.
        const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
        /// Takes the entries of the test away again, also when it fails.
        struct Entries(String);
        impl Drop for Entries {
            fn drop(&mut self) {
                for key in [RUN, APPROVED] {
                    if let Ok(key) = CURRENT_USER.create(key) {
                        let _ = key.remove_value(&self.0);
                    }
                }
            }
        }
        let entries = Entries(format!("uttered-test-{}", std::process::id()));
        let name = entries.0.as_str();
        let program = r"C:\Users\Somebody\AppData\Local\Uttered\uttered.exe";
        let run = CURRENT_USER.create(RUN).unwrap();
        // The way the autostart plugin writes it.
        let list = |file: &str| run.set_string(name, format!("\"{file}\" {HIDDEN}")).unwrap();

        assert!(!listed(name, program, true) && !listed(name, program, false), "not listed");

        // Windows does not tell capitals apart in the names of files.
        list(&program.to_uppercase());
        assert!(listed(name, program, true) && listed(name, program, false), "listed");

        // A copy in another folder is there to be taken out, but not to be left alone.
        list(r"C:\Program Files\Uttered\uttered.exe");
        assert!(!listed(name, program, true) && listed(name, program, false), "another folder");

        // Switched off in Task Manager, and then Uttered starts with the setting on.
        list(program);
        let approved = CURRENT_USER.create(APPROVED).unwrap();
        let off = [3u8, 0, 0, 0, 0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x01];
        approved.set_bytes(name, Type::Bytes, &off).unwrap();
        // What `follow_settings` decides at a start. Enabling would write the mark for "on", as here.
        if login_change(None, true, listed(name, program, true)) == Some(true) {
            approved.set_bytes(name, Type::Bytes, &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
        }
        assert_eq!(*approved.get_value(name).unwrap(), off, "still off");
    }
}
