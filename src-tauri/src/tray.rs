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

/// The recording can be seen and stopped from here too (N2).
pub fn on_meeting(shell: &Arc<Shell>, before: &MeetingState, now: &MeetingState) {
    // Most of this is the clock, which the tray does not show.
    if is_recording(before) == is_recording(now) {
        return;
    }
    let theirs = shell.clone();
    let _ = shell.app.run_on_main_thread(move || show_meeting(&theirs));
}

/// On the main thread, and from what is true by then: news can overtake each other.
fn show_meeting(shell: &Shell) {
    let on = is_recording(&shell.meeting.lock());
    if let Some(item) = shell.meeting_item.lock().as_ref() {
        let _ = item.set_text(meeting_text(on));
    }
    let Some(tray) = shell.app.tray_by_id(ID) else { return };
    let _ = tray.set_tooltip(Some(if on { "Uttered is recording a meeting" } else { "Uttered" }));
    if let Some(icon) = shell.app.default_window_icon() {
        let icon = if on { with_mark(icon.rgba(), icon.width(), icon.height()) } else { icon.clone().to_owned() };
        let _ = tray.set_icon(Some(icon));
    }
}

fn is_recording(s: &MeetingState) -> bool {
    matches!(s, MeetingState::Starting { .. } | MeetingState::Recording { .. })
}

fn meeting_text(on: bool) -> &'static str {
    if on { "Stop recording the meeting" } else { "Record a meeting" }
}

/// The icon with the gold dot of the bar in its corner, in a ring that sets it off.
fn with_mark(rgba: &[u8], width: u32, height: u32) -> tauri::image::Image<'static> {
    const GOLD: [f32; 3] = [237.0, 196.0, 92.0];
    const RING: [f32; 3] = [20.0, 20.0, 20.0];
    let mut out = rgba.to_vec();
    let side = width.min(height) as f32;
    let (dot, ring) = (side * 0.24, side * 0.31);
    let (cx, cy) = (width as f32 - ring, height as f32 - ring);
    for (i, px) in out.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i as u32 % width) as f32 + 0.5, (i as u32 / width) as f32 + 0.5);
        let far = (x - cx).hypot(y - cy);
        let cover = (ring - far + 0.5).clamp(0.0, 1.0);
        let gold = (dot - far + 0.5).clamp(0.0, 1.0);
        for c in 0..3 {
            let mark = RING[c] + (GOLD[c] - RING[c]) * gold;
            px[c] = (f32::from(px[c]) * (1.0 - cover) + mark * cover).round() as u8;
        }
        px[3] = px[3].max((cover * 255.0).round() as u8);
    }
    tauri::image::Image::new_owned(out, width, height)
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
    let meeting = item("meeting", meeting_text(is_recording(&shell.meeting.lock())))?;
    *shell.meeting_item.lock() = Some(meeting.clone());
    Menu::with_items(
        app,
        &[
            &toggle,
            &item("paste", "Paste last")?,
            &line()?,
            &meeting,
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
        "meeting" => toggle_meeting(shell),
        "open" => show_main(app, None),
        "settings" => show_main(app, Some("settings")),
        "updates" => {
            // There is the button that says what came of it. A newer version is also announced.
            show_main(app, Some("settings/about"));
            std::thread::spawn(move || {
                if let Ok(info) = uttered_core::update::check() {
                    shell.emit("updateAvailable", &info);
                }
            });
        }
        "quit" => {
            // A meeting that is being recorded takes up to 6 seconds to close
            // its files. Windows calls a program that answers nobody that long broken.
            let app = app.clone();
            std::thread::spawn(move || {
                shell.core.shut_down();
                app.exit(0);
            });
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

fn toggle_meeting(shell: Arc<Shell>) {
    if is_recording(&shell.meeting.lock()) {
        return shell.core.stop_meeting();
    }
    // The page says what a recording means for the others, and starts nothing by itself.
    const EXPLAIN: &str = "notes/record";
    if !shell.core.settings().meetings.told {
        return show_main(&shell.app, Some(EXPLAIN));
    }
    // Opening the devices takes a moment, and this is the main thread.
    std::thread::spawn(move || {
        let page = match shell.core.start_meeting(None) {
            Ok(note) => format!("notes/{note}"),
            Err(e) if e.code == "cancelled" => return,
            Err(e) => {
                log::warn!("meeting: {}", e.code);
                // The page can say what is wrong when it is tried again there.
                EXPLAIN.into()
            }
        };
        let app = shell.app.clone();
        let _ = shell.app.run_on_main_thread(move || show_main(&app, Some(&page)));
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_is_gold_in_one_corner_and_the_rest_stays() {
        for side in [16u32, 32, 128] {
            let plain: Vec<u8> = (0..side * side).flat_map(|i| [(i % 251) as u8, 90, 200, if i % 3 == 0 { 0 } else { 255 }]).collect();
            let marked = with_mark(&plain, side, side);
            assert_eq!((marked.width(), marked.height()), (side, side));
            let at = |rgba: &[u8], x: u32, y: u32| -> [u8; 4] {
                let i = ((y * side + x) * 4) as usize;
                rgba[i..i + 4].try_into().unwrap()
            };
            let middle = side - (side as f32 * 0.31) as u32 - 1;
            assert_eq!(at(marked.rgba(), middle, middle), [237, 196, 92, 255], "{side}");
            for (x, y) in [(0, 0), (side - 1, 0), (0, side - 1), (side / 3, side / 3)] {
                assert_eq!(at(marked.rgba(), x, y), at(&plain, x, y), "{side}: {x},{y}");
            }
        }
    }

    #[test]
    fn the_tray_offers_stop_from_the_first_moment_to_the_last() {
        let note_id = || "n".to_string();
        assert!(is_recording(&MeetingState::Starting { note_id: note_id() }));
        for s in [MeetingState::Idle, MeetingState::Finishing { note_id: note_id(), done: 0.0, ended: None }] {
            assert!(!is_recording(&s));
        }
        assert_ne!(meeting_text(true), meeting_text(false));
    }
}
