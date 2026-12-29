//! The floating bar: a small window that never takes the keyboard.
//!
//! On Windows it is shown, hidden, moved and made click-through only by the
//! code in `native`. The window library keeps its own idea of whether a window
//! is visible, and hides one that it did not show itself as soon as it changes
//! any style.
use crate::model::*;
use crate::shell::Shell;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager, Monitor, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// Space between the bar and the edge of the work area, in logical pixels.
const GAP: f64 = 12.0;
const MIN: (f64, f64) = (80.0, 24.0);
const MAX: (f64, f64) = (560.0, 360.0);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

pub struct Bar {
    size: (f64, f64),
    placed: Option<Rect>,
    shown: bool,
    busy: bool,
}

impl Default for Bar {
    fn default() -> Self {
        Self { size: (120.0, 40.0), placed: None, shown: false, busy: false }
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, "bar", WebviewUrl::App("bar.html".into()));
    let window = crate::for_tests(window)
        .title("Uttered bar")
        .inner_size(120.0, 40.0)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        // GTK never makes a fixed window smaller than 200 pixels.
        .resizable(cfg!(target_os = "linux"))
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .accept_first_mouse(true)
        .on_page_load(|_, load| log::info!("bar: page {:?}", load.event()))
        .visible(false)
        .build()?;
    native::prepare(&window);
    Ok(window)
}

/// Where the bar goes on a screen, in physical pixels. `scale` is the screen's own.
fn place_on(work: Rect, scale: f64, size: (f64, f64), position: BarPosition) -> Rect {
    let px = |v: f64| (v * scale).round() as i32;
    let w = px(size.0).clamp(1, work.w as i32);
    let h = px(size.1).clamp(1, work.h as i32);
    Rect {
        x: work.x + (work.w as i32 - w) / 2,
        y: match position {
            BarPosition::Bottom => work.y + work.h as i32 - h - px(GAP),
            BarPosition::Top => work.y + px(GAP),
        },
        w: w as u32,
        h: h as u32,
    }
}

fn work_area(m: &Monitor) -> Rect {
    let a = m.work_area();
    Rect { x: a.position.x, y: a.position.y, w: a.size.width, h: a.size.height }
}

/// F2: the screen with the focused window, or else the one with the pointer.
fn screen(window: &WebviewWindow) -> Option<Monitor> {
    let at = native::focus_point()
        .or_else(|| window.cursor_position().ok().map(|p| (p.x, p.y)))
        .and_then(|(x, y)| window.monitor_from_point(x, y).ok().flatten());
    at.or_else(|| window.primary_monitor().ok().flatten())
        .or_else(|| window.available_monitors().ok()?.into_iter().next())
}

/// Puts the bar where it belongs and shows or hides it.
fn update(shell: &Arc<Shell>) {
    let Some(window) = shell.app.get_webview_window("bar") else { return };
    let settings = shell.core.settings();
    let mut bar = shell.bar.lock();
    let show = bar.busy || (settings.bar.visible == BarVisible::Always && settings.onboarded);
    if !show {
        if std::mem::take(&mut bar.shown) {
            bar.placed = None;
            native::hide(&window);
        }
        return;
    }
    let Some(monitor) = screen(&window) else { return };
    let rect = place_on(work_area(&monitor), monitor.scale_factor(), bar.size, settings.bar.position);
    if bar.placed != Some(rect) || !bar.shown || native::is_lost(&window) {
        bar.placed = Some(rect);
        bar.shown = true;
        native::show_at(&window, rect);
        if cfg!(feature = "e2e") {
            log::info!("bar: {}", native::describe(&window));
        }
    }
}

pub fn on_session(shell: &Arc<Shell>, state: &SessionState) {
    let busy = *state != SessionState::Idle;
    let starts = matches!(state, SessionState::Arming { .. });
    {
        let mut bar = shell.bar.lock();
        bar.busy = busy;
        if starts {
            // Another window may have come on top since.
            bar.placed = None;
        }
    }
    if busy {
        update(shell);
    } else {
        // Leave the page a moment to shrink the bar.
        let shell = shell.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(260));
            update(&shell);
        });
    }
}

pub fn refresh(shell: &Arc<Shell>) {
    shell.bar.lock().placed = None;
    update(shell);
}

pub fn resize(shell: &Arc<Shell>, width: f64, height: f64) {
    if !width.is_finite() || !height.is_finite() {
        return;
    }
    shell.bar.lock().size = (width.clamp(MIN.0, MAX.0), height.clamp(MIN.1, MAX.1));
    update(shell);
}

pub fn set_interactive(shell: &Shell, on: bool) {
    if let Some(w) = shell.app.get_webview_window("bar") {
        native::set_interactive(&w, on);
    }
}

/// Follows the person to another screen, and taskbars that move.
pub fn follow(shell: Arc<Shell>) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(1));
        if shell.bar.lock().shown {
            update(&shell);
        }
    });
}

#[cfg(not(target_os = "windows"))]
mod native {
    use super::*;
    use tauri::{PhysicalPosition, PhysicalSize};

    pub fn prepare(_window: &WebviewWindow) {}

    pub fn focus_point() -> Option<(f64, f64)> {
        None
    }

    pub fn hide(window: &WebviewWindow) {
        let _ = window.hide();
    }

    pub fn is_lost(_window: &WebviewWindow) -> bool {
        false
    }

    pub fn set_interactive(window: &WebviewWindow, on: bool) {
        let _ = window.set_ignore_cursor_events(!on);
    }

    pub fn describe(window: &WebviewWindow) -> String {
        format!("at {:?} size {:?}", window.outer_position().ok(), window.outer_size().ok())
    }

    pub fn show_at(window: &WebviewWindow, r: Rect) {
        let _ = window.set_size(PhysicalSize::new(r.w, r.h));
        let _ = window.set_position(PhysicalPosition::new(r.x, r.y));
        let _ = window.show();
        let _ = window.set_always_on_top(true);
    }
}

#[cfg(target_os = "windows")]
mod native {
    use super::*;
    use windows::Win32::Foundation::{COLORREF, HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::*;

    fn handle(window: &WebviewWindow) -> Option<HWND> {
        window.hwnd().ok().map(|h| HWND(h.0 as _))
    }

    fn change(h: HWND, add: WINDOW_EX_STYLE, remove: WINDOW_EX_STYLE) {
        unsafe {
            let old = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let new = (old | add.0 as isize) & !(remove.0 as isize);
            if new != old {
                SetWindowLongPtrW(h, GWL_EXSTYLE, new);
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS;
                let _ = SetWindowPos(h, None, 0, 0, 0, 0, flags);
            }
        }
    }

    pub fn prepare(window: &WebviewWindow) {
        if let Some(h) = handle(window) {
            change(h, WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, WS_EX_APPWINDOW);
        }
    }

    /// Off lets clicks through to the app below. The layered style is part of
    /// that; it is given full opacity, or Windows would not draw the window.
    pub fn set_interactive(window: &WebviewWindow, on: bool) {
        let Some(h) = handle(window) else { return };
        if on {
            change(h, WINDOW_EX_STYLE(0), WS_EX_TRANSPARENT | WS_EX_LAYERED);
        } else {
            change(h, WS_EX_TRANSPARENT | WS_EX_LAYERED, WINDOW_EX_STYLE(0));
            let _ = unsafe { SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA) };
        }
    }

    pub fn hide(window: &WebviewWindow) {
        if let Some(h) = handle(window) {
            let _ = unsafe { ShowWindowAsync(h, SW_HIDE) };
        }
    }

    /// It should be on the screen, and something took it away.
    pub fn is_lost(window: &WebviewWindow) -> bool {
        handle(window).is_some_and(|h| !unsafe { IsWindowVisible(h) }.as_bool())
    }

    /// For the log of test builds.
    pub fn describe(window: &WebviewWindow) -> String {
        let Some(h) = handle(window) else { return "no window".into() };
        // The move is asynchronous.
        std::thread::sleep(Duration::from_millis(30));
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(h, &mut r);
            format!(
                "window {:?} at {},{} size {}x{} visible {} styles {:#x}",
                h.0,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                IsWindowVisible(h).as_bool(),
                GetWindowLongPtrW(h, GWL_EXSTYLE)
            )
        }
    }

    /// The middle of the window the person is working in.
    pub fn focus_point() -> Option<(f64, f64)> {
        unsafe {
            let front = GetForegroundWindow();
            if front.is_invalid() || IsIconic(front).as_bool() {
                return None;
            }
            let mut r = RECT::default();
            GetWindowRect(front, &mut r).ok()?;
            if r.right <= r.left || r.bottom <= r.top {
                return None;
            }
            Some((f64::from(r.left + r.right) / 2.0, f64::from(r.top + r.bottom) / 2.0))
        }
    }

    /// Moves, sizes and shows in one step, on top of everything, without
    /// taking the keyboard from anyone.
    pub fn show_at(window: &WebviewWindow, r: Rect) {
        let Some(h) = handle(window) else { return };
        // The styles come back when other code changes the window.
        prepare(window);
        let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
        unsafe {
            // Moving to a screen with another scale makes Windows resize the
            // window once, so the size is set again at the new place.
            for _ in 0..2 {
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), r.x, r.y, r.w as i32, r.h as i32, flags);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sits_in_the_middle_above_the_taskbar() {
        // 1920x1080 with a 48 px taskbar at the bottom.
        let r = place_on(Rect { x: 0, y: 0, w: 1920, h: 1032 }, 1.0, (200.0, 40.0), BarPosition::Bottom);
        assert_eq!(r, Rect { x: 860, y: 980, w: 200, h: 40 });
        // Second screen to the left at 150 %, taskbar on its left edge.
        let r = place_on(Rect { x: -2500, y: 0, w: 2440, h: 1440 }, 1.5, (200.0, 40.0), BarPosition::Top);
        assert_eq!(r, Rect { x: -2500 + 1070, y: 18, w: 300, h: 60 });
    }

    #[test]
    fn growing_keeps_the_edge_in_place() {
        let work = Rect { x: 0, y: 0, w: 1920, h: 1032 };
        for (position, edge) in [(BarPosition::Bottom, 1020), (BarPosition::Top, 12)] {
            for h in [24.0, 40.0, 320.0] {
                let r = place_on(work, 1.0, (520.0, h), position);
                let got = if position == BarPosition::Bottom { r.y + r.h as i32 } else { r.y };
                assert_eq!(got, edge);
            }
        }
    }

    #[test]
    fn never_wider_than_a_tiny_screen() {
        let r = place_on(Rect { x: 0, y: 0, w: 320, h: 200 }, 2.0, (560.0, 360.0), BarPosition::Bottom);
        assert!(r.w <= 320 && r.h <= 200);
    }
}
