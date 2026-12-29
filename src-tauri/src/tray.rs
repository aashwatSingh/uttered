//! The icon next to the clock and its menu.
use crate::model::*;
use crate::shell::{show_main, Shell};
use std::sync::Arc;
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};
use uttered_core::session::{Event, Slot};

const ID: &str = "uttered";

pub fn create(shell: &Arc<Shell>) -> tauri::Result<()> {
    let menu = build_menu(shell, uttered_engine::list_microphones().unwrap_or_default())?;
    let mut tray = TrayIconBuilder::with_id(ID)
        .tooltip("Uttered")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_click(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => {
                show_main(tray.app_handle(), None)
            }
            // The list of microphones is looked up again before the menu opens.
            TrayIconEvent::Enter { .. } => refresh_soon(tray.app_handle()),
            _ => {}
        });
    if let Some(icon) = shell.app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(&shell.app)?;
    Ok(())
}

fn refresh_soon(app: &AppHandle) {
    if let Some(shell) = shell(app) {
        refresh(&shell);
    }
}

fn shell(app: &AppHandle) -> Option<Arc<Shell>> {
    use tauri::Manager;
    app.try_state::<Arc<Shell>>().map(|s| s.inner().clone())
}

pub fn refresh(shell: &Arc<Shell>) {
    let shell = shell.clone();
    std::thread::spawn(move || {
        // Asking for microphones can take a while; menus belong to the main thread.
        let mics = uttered_engine::list_microphones().unwrap_or_default();
        let app = shell.app.clone();
        let _ = app.clone().run_on_main_thread(move || match build_menu(&shell, mics) {
            Ok(menu) => {
                if let Some(tray) = app.tray_by_id(ID) {
                    let _ = tray.set_menu(Some(menu));
                }
            }
            Err(e) => log::warn!("tray: {e}"),
        });
    });
}

pub fn on_session(shell: &Arc<Shell>, state: &SessionState) {
    // The session must not wait for the main thread, and the main thread may
    // be building a new menu.
    let (text, theirs) = (toggle_text(state), shell.clone());
    let _ = shell.app.run_on_main_thread(move || {
        if let Some(item) = theirs.toggle.lock().as_ref() {
            let _ = item.set_text(text);
        }
    });
}

fn toggle_text(state: &SessionState) -> &'static str {
    match state {
        SessionState::Arming { .. } | SessionState::Listening { .. } => "Stop dictating",
        _ => "Start dictating",
    }
}

fn build_menu(shell: &Arc<Shell>, microphones: Vec<uttered_engine::Microphone>) -> tauri::Result<Menu<Wry>> {
    let app = &shell.app;
    let settings = shell.core.settings();
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let line = || PredefinedMenuItem::separator(app);

    let mut mics = vec![CheckMenuItem::with_id(app, "mic:", "System default", true, settings.microphone_id.is_none(), None::<&str>)?];
    for m in microphones {
        let chosen = settings.microphone_id.as_deref() == Some(&m.id);
        mics.push(CheckMenuItem::with_id(app, format!("mic:{}", m.id), m.name, true, chosen, None::<&str>)?);
    }
    let mics: Vec<&dyn IsMenuItem<Wry>> = mics.iter().map(|m| m as _).collect();

    let mut codes = shell.core.models.fits_language(&settings.model_id);
    if settings.language != "auto" && !codes.contains(&settings.language) {
        codes.push(settings.language.clone());
    }
    let mut names: Vec<(String, String)> = codes.into_iter().map(|c| (language_name(&c), c)).collect();
    names.sort();
    names.insert(0, ("Detect it".into(), "auto".into()));
    let mut languages = Vec::new();
    for (name, code) in names {
        let chosen = settings.language == code;
        languages.push(CheckMenuItem::with_id(app, format!("lang:{code}"), name, true, chosen, None::<&str>)?);
    }
    let languages: Vec<&dyn IsMenuItem<Wry>> = languages.iter().map(|m| m as _).collect();

    let toggle = item("toggle", toggle_text(&shell.core.session().state()))?;
    *shell.toggle.lock() = Some(toggle.clone());
    Menu::with_items(
        app,
        &[
            &toggle,
            &item("paste", "Paste last")?,
            &line()?,
            &Submenu::with_items(app, "Microphone", true, &mics)?,
            &Submenu::with_items(app, "Language", true, &languages)?,
            &line()?,
            &item("open", "Open Uttered")?,
            &item("settings", "Settings")?,
            &item("updates", "Check for updates")?,
            &line()?,
            &item("quit", "Quit Uttered")?,
        ],
    )
}

fn on_click(app: &AppHandle, id: &str) {
    let Some(shell) = shell(app) else { return };
    let session = shell.core.session();
    match id {
        "toggle" => match session.state() {
            SessionState::Arming { .. } | SessionState::Listening { .. } => session.send(Event::Finish),
            _ => session.send(Event::Start(Mode::HandsFree)),
        },
        "paste" => {
            // The menu had the keyboard; give it back to the app first.
            let session = session.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(250));
                session.send(Event::Press(Slot::PasteLast));
            });
        }
        "open" => show_main(app, None),
        "settings" => show_main(app, Some("settings")),
        "updates" => {
            show_main(app, Some("settings"));
            std::thread::spawn(move || {
                if let Ok(info) = uttered_core::update::check() {
                    shell.emit("updateAvailable", &info);
                }
            });
        }
        "quit" => {
            shell.core.shut_down();
            app.exit(0);
        }
        other => {
            let patch = if let Some(mic) = other.strip_prefix("mic:") {
                serde_json::json!({ "microphoneId": (!mic.is_empty()).then_some(mic) })
            } else if let Some(code) = other.strip_prefix("lang:") {
                serde_json::json!({ "language": code })
            } else {
                return;
            };
            std::thread::spawn(move || {
                let _ = shell.core.update_settings(&patch);
                refresh(&shell);
            });
        }
    }
}

/// Languages the speech models know, by their own names.
fn language_name(code: &str) -> String {
    const NAMES: &[(&str, &str)] = &[
        ("bg", "Български"), ("cs", "Čeština"), ("da", "Dansk"), ("de", "Deutsch"), ("el", "Ελληνικά"),
        ("en", "English"), ("es", "Español"), ("et", "Eesti"), ("fi", "Suomi"), ("fr", "Français"),
        ("hr", "Hrvatski"), ("hu", "Magyar"), ("it", "Italiano"), ("ja", "日本語"), ("ko", "한국어"),
        ("lt", "Lietuvių"), ("lv", "Latviešu"), ("mt", "Malti"), ("nl", "Nederlands"), ("no", "Norsk"),
        ("pl", "Polski"), ("pt", "Português"), ("ro", "Română"), ("ru", "Русский"), ("sk", "Slovenčina"),
        ("sl", "Slovenščina"), ("sv", "Svenska"), ("tr", "Türkçe"), ("uk", "Українська"), ("zh", "中文"),
    ];
    let base = code.split('-').next().unwrap_or(code);
    NAMES.iter().find(|(c, _)| *c == base).map_or_else(|| code.to_string(), |(_, n)| n.to_string())
}
