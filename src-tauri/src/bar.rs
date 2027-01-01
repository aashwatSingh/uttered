//! The floating bar: a small window that never takes the keyboard.
//!
//! On Windows it is shown, hidden, moved and made click-through only by the
//! code in `native`. The window library keeps its own idea of whether a window
//! is visible, and hides one that it did not show itself as soon as it changes
//! any style.
use crate::model::*;
use crate::shell::Shell;
use uttered_core::app::Core;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, Monitor, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// Space between the bar and the edge of the work area, in logical pixels.
const GAP: f64 = 12.0;
const MIN: (f64, f64) = (80.0, 24.0);
const MAX: (f64, f64) = (560.0, 360.0);

/// What the page needs to make the bar small again.
const MOMENT: Duration = Duration::from_millis(260);
/// The page says for 10 seconds why a recording ended by itself.
const SAYS_WHY: Duration = Duration::from_millis(10_500);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

/// What the bar thread is told.
pub enum News {
    Size(f64, f64),
    /// A session is running or has something to show. `true` when one starts.
    Busy(bool),
    Idle,
    /// A meeting is being recorded, so the bar stays whatever the settings say.
    Meeting,
    /// It is not any more. The bar may still say why for this long.
    MeetingOver(Duration),
    /// Settings changed, or something else that may matter.
    Look,
}

/// Tells the bar what happens. Never waits, whoever calls.
pub struct Bar(Sender<News>);

impl Bar {
    pub fn on_session(&self, state: &SessionState) {
        self.tell(match state {
            SessionState::Idle => News::Idle,
            SessionState::Arming { .. } => News::Busy(true),
            _ => News::Busy(false),
        });
    }

    /// N2: while anything is recorded, its mark and Stop are on the screen.
    /// `before` is the state until now. Most changes are only a clock that goes on.
    pub fn on_meeting(&self, before: &MeetingState, now: &MeetingState) {
        let busy = |s: &MeetingState| !matches!(s, MeetingState::Idle);
        match (busy(before), busy(now)) {
            (false, true) => self.tell(News::Meeting),
            (true, false) => self.tell(News::MeetingOver(match before {
                MeetingState::Finishing { ended: Some(Ended::Stopped), .. } => MOMENT,
                MeetingState::Finishing { ended: Some(_), .. } => SAYS_WHY,
                _ => MOMENT,
            })),
            _ => {}
        }
    }

    pub fn refresh(&self) {
        self.tell(News::Look);
    }

    pub fn resize(&self, width: f64, height: f64) {
        if width.is_finite() && height.is_finite() {
            self.tell(News::Size(width.clamp(MIN.0, MAX.0), height.clamp(MIN.1, MAX.1)));
        }
    }

    fn tell(&self, news: News) {
        let _ = self.0.send(news);
    }

    /// Starts the thread that owns the bar. It alone moves, shows and hides the
    /// window, and most of that waits for the main thread. So nothing here may
    /// be shared through a lock: whoever held it would wait for the other.
    fn start(screen: impl Screen, rx: Receiver<News>) {
        let mut owner = Owner { screen, size: (120.0, 40.0), placed: None, busy: false, rest_at: None, meeting: false, over_at: None };
        std::thread::Builder::new()
            .name("bar".into())
            .spawn(move || loop {
                // Once a second, to follow the person to another screen.
                let mut wait = Duration::from_secs(1);
                for t in [owner.rest_at, owner.over_at].into_iter().flatten() {
                    wait = wait.min(t.saturating_duration_since(Instant::now()));
                }
                match rx.recv_timeout(wait) {
                    Ok(news) => {
                        owner.hear(news);
                        while let Ok(news) = rx.try_recv() {
                            owner.hear(news);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                owner.update();
            })
            .expect("the bar thread starts");
    }

    /// The bar can be told things before its window exists: [`create`] takes the other end.
    pub fn new() -> (Self, Receiver<News>) {
        let (tx, rx) = mpsc::channel();
        (Self(tx), rx)
    }
}

/// What the bar thread needs from the outside.
trait Screen: Send + 'static {
    /// Where a bar of this size goes now, or `None` if there is no screen.
    fn place(&self, size: (f64, f64)) -> Option<Rect>;
    /// Whether the bar rests on the screen between sessions.
    fn rests(&self) -> bool;
    fn show_at(&self, rect: Rect);
    fn hide(&self);
    /// It should be visible and is not.
    fn is_lost(&self) -> bool;
}

struct Owner<S> {
    screen: S,
    size: (f64, f64),
    /// Where it is shown. `None` while it is hidden.
    placed: Option<Rect>,
    busy: bool,
    /// When a finished session lets go of the bar: the page needs a moment to
    /// make it small again.
    rest_at: Option<Instant>,
    /// A meeting is being recorded, or the bar still says why it ended.
    meeting: bool,
    over_at: Option<Instant>,
}

impl<S: Screen> Owner<S> {
    fn hear(&mut self, news: News) {
        match news {
            News::Size(w, h) => self.size = (w, h),
            News::Busy(starts) => {
                self.busy = true;
                self.rest_at = None;
                if starts {
                    // Another window may have come on top since.
                    self.placed = None;
                }
            }
            News::Idle => self.rest_at = Some(Instant::now() + MOMENT),
            News::Meeting => {
                self.meeting = true;
                self.over_at = None;
                // On top of whatever came since.
                self.placed = None;
            }
            News::MeetingOver(after) => self.over_at = Some(Instant::now() + after),
            News::Look => {}
        }
    }

    fn update(&mut self) {
        if self.rest_at.is_some_and(|t| t <= Instant::now()) {
            self.rest_at = None;
            self.busy = false;
        }
        if self.over_at.is_some_and(|t| t <= Instant::now()) {
            self.over_at = None;
            self.meeting = false;
        }
        if !self.busy && !self.meeting && !self.screen.rests() {
            if self.placed.take().is_some() {
                self.screen.hide();
            }
            return;
        }
        let Some(rect) = self.screen.place(self.size) else { return };
        if self.placed != Some(rect) || self.screen.is_lost() {
            self.placed = Some(rect);
            self.screen.show_at(rect);
        }
    }
}

/// The real window.
struct Window {
    window: WebviewWindow,
    core: Arc<Core>,
}

impl Screen for Window {
    fn place(&self, size: (f64, f64)) -> Option<Rect> {
        let monitor = screen(&self.window)?;
        Some(place_on(work_area(&monitor), monitor.scale_factor(), size, self.core.settings().bar.position))
    }
    fn rests(&self) -> bool {
        let s = self.core.settings();
        s.onboarded && s.bar.visible == BarVisible::Always
    }
    fn show_at(&self, rect: Rect) {
        native::show_at(&self.window, rect);
        if cfg!(feature = "e2e") {
            log::info!("bar: {}", native::describe(&self.window));
        }
    }
    fn hide(&self) {
        native::hide(&self.window);
    }
    fn is_lost(&self) -> bool {
        native::is_lost(&self.window)
    }
}

pub fn create(app: &AppHandle, core: Arc<Core>, news: Receiver<News>) -> tauri::Result<()> {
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
    Bar::start(Window { window, core }, news);
    Ok(())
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

pub fn set_interactive(shell: &Shell, on: bool) {
    if let Some(w) = shell.app.get_webview_window("bar") {
        native::set_interactive(&w, on);
    }
}

#[cfg(not(target_os = "windows"))]
mod native {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use tauri::{PhysicalPosition, PhysicalSize};

    static THROUGH: AtomicBool = AtomicBool::new(false);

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

    /// GTK stops with an error when this is asked of a window that was never
    /// shown, so it waits until the bar is.
    pub fn set_interactive(window: &WebviewWindow, on: bool) {
        THROUGH.store(!on, SeqCst);
        if window.is_visible().unwrap_or(false) {
            let _ = window.set_ignore_cursor_events(!on);
        }
    }

    pub fn describe(window: &WebviewWindow) -> String {
        format!("at {:?} size {:?}", window.outer_position().ok(), window.outer_size().ok())
    }

    pub fn show_at(window: &WebviewWindow, r: Rect) {
        let _ = window.set_size(PhysicalSize::new(r.w, r.h));
        let _ = window.set_position(PhysicalPosition::new(r.x, r.y));
        let _ = window.show();
        let _ = window.set_always_on_top(true);
        let _ = window.set_ignore_cursor_events(THROUGH.load(SeqCst));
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

    /// Writes down what it is asked to do, slowly if told so.
    struct Fake {
        log: Sender<String>,
        rests: bool,
        slow: Duration,
        lost: Arc<std::sync::atomic::AtomicBool>,
    }

    impl Screen for Fake {
        fn place(&self, size: (f64, f64)) -> Option<Rect> {
            Some(place_on(Rect { x: 0, y: 0, w: 1920, h: 1032 }, 1.0, size, BarPosition::Bottom))
        }
        fn rests(&self) -> bool {
            self.rests
        }
        fn show_at(&self, r: Rect) {
            std::thread::sleep(self.slow);
            let _ = self.log.send(format!("show {}x{}", r.w, r.h));
        }
        fn hide(&self) {
            let _ = self.log.send("hide".into());
        }
        fn is_lost(&self) -> bool {
            self.lost.swap(false, std::sync::atomic::Ordering::SeqCst)
        }
    }

    fn fake(rests: bool, slow: u64) -> (Bar, mpsc::Receiver<String>, Arc<std::sync::atomic::AtomicBool>) {
        let (log, seen) = mpsc::channel();
        let lost = Arc::<std::sync::atomic::AtomicBool>::default();
        let (bar, news) = Bar::new();
        Bar::start(Fake { log, rests, slow: Duration::from_millis(slow), lost: lost.clone() }, news);
        (bar, seen, lost)
    }

    fn next(seen: &mpsc::Receiver<String>) -> Option<String> {
        seen.recv_timeout(Duration::from_millis(700)).ok()
    }

    #[test]
    fn shows_for_a_session_and_hides_a_moment_later() {
        let (bar, seen, _) = fake(false, 0);
        bar.refresh();
        assert_eq!(next(&seen), None, "hidden between sessions");
        bar.resize(200.0, 40.0);
        bar.on_session(&SessionState::Arming { mode: Mode::Hold });
        assert_eq!(next(&seen).as_deref(), Some("show 200x40"));
        bar.on_session(&SessionState::Transcribing { mode: Mode::Hold });
        assert_eq!(next(&seen), None, "nothing to move");
        let t = Instant::now();
        bar.on_session(&SessionState::Idle);
        assert_eq!(next(&seen).as_deref(), Some("hide"));
        assert!(t.elapsed() >= Duration::from_millis(250));
    }

    #[test]
    fn a_new_session_right_after_the_last_keeps_it_visible() {
        let (bar, seen, _) = fake(false, 0);
        bar.on_session(&SessionState::Arming { mode: Mode::Hold });
        assert!(next(&seen).unwrap().starts_with("show"));
        bar.on_session(&SessionState::Idle);
        bar.on_session(&SessionState::Arming { mode: Mode::Hold });
        while let Some(did) = next(&seen) {
            assert_ne!(did, "hide");
        }
    }

    fn recording() -> MeetingState {
        MeetingState::Recording {
            note_id: "n".into(),
            started_at: 0,
            recorded_ms: 0,
            paused: false,
            dictating: false,
            talking: Talking::default(),
            warning: None,
            ends_at: None,
        }
    }

    /// N2, with the bar set to show only while dictating.
    #[test]
    fn stays_for_a_meeting_whatever_the_setting_says() {
        let (bar, seen, _) = fake(false, 0);
        bar.on_meeting(&MeetingState::Idle, &recording());
        assert_eq!(next(&seen).as_deref(), Some("show 120x40"));
        // A dictation comes and goes meanwhile.
        bar.on_session(&SessionState::Arming { mode: Mode::Hold });
        assert!(next(&seen).unwrap().starts_with("show"));
        bar.on_session(&SessionState::Idle);
        bar.on_meeting(&recording(), &recording());
        assert_eq!(next(&seen), None, "it stays");
        let last = MeetingState::Finishing { note_id: "n".into(), done: 0.5, ended: Some(Ended::Stopped) };
        bar.on_meeting(&recording(), &last);
        assert_eq!(next(&seen), None, "also for the last words");
        bar.on_meeting(&last, &MeetingState::Idle);
        assert_eq!(next(&seen).as_deref(), Some("hide"));
    }

    #[test]
    fn leaves_time_to_say_why_a_meeting_ended() {
        let (bar, seen, _) = fake(false, 0);
        let last = MeetingState::Finishing { note_id: "n".into(), done: 1.0, ended: Some(Ended::Quiet) };
        bar.on_meeting(&MeetingState::Idle, &recording());
        assert!(next(&seen).unwrap().starts_with("show"));
        bar.on_meeting(&last, &MeetingState::Idle);
        assert_eq!(seen.recv_timeout(Duration::from_secs(3)).ok(), None, "still there");
        // The next one begins before that time is over, and is not taken away by it.
        bar.on_meeting(&MeetingState::Idle, &recording());
        assert!(next(&seen).unwrap().starts_with("show"));
        assert_eq!(seen.recv_timeout(Duration::from_secs(9)).ok(), None);
    }

    #[test]
    fn comes_back_when_something_hides_it() {
        let (_bar, seen, lost) = fake(true, 0);
        assert_eq!(seen.recv_timeout(Duration::from_secs(3)).as_deref(), Ok("show 120x40"));
        lost.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(seen.recv_timeout(Duration::from_secs(3)).as_deref(), Ok("show 120x40"));
    }

    /// Placing the window waits for the main thread, so the main thread, the
    /// page and the session must never wait for the bar.
    #[test]
    fn nobody_waits_for_the_bar() {
        let (bar, seen, _) = fake(true, 300);
        let t = Instant::now();
        for i in 0..200 {
            bar.resize(100.0 + f64::from(i), 40.0);
            bar.on_session(&SessionState::Listening { mode: Mode::Hold, started_at: 0, warn_limit: false });
        }
        assert!(t.elapsed() < Duration::from_millis(50), "{:?}", t.elapsed());
        let mut all = vec![];
        while let Ok(did) = seen.recv_timeout(Duration::from_millis(900)) {
            all.push(did);
        }
        assert_eq!(all.last().map(String::as_str), Some("show 299x40"), "ends at the last size");
        assert!(all.len() < 10, "and skips what is out of date: {}", all.len());
    }

    #[test]
    fn never_wider_than_a_tiny_screen() {
        let r = place_on(Rect { x: 0, y: 0, w: 320, h: 200 }, 2.0, (560.0, 360.0), BarPosition::Bottom);
        assert!(r.w <= 320 && r.h <= 200);
    }
}
