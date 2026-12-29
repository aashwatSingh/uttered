//! Keys on Windows, through a low-level keyboard hook.
//!
//! The hook lives on its own thread at the highest priority, because Windows
//! silently removes hooks that answer slowly, and until then every key press on
//! the computer waits for them. The callback only runs the [`Matcher`] and puts
//! the result in a queue; a second thread does everything else.
//!
//! Raw input is registered as a witness: it reports that a key was pressed even
//! when the hook has been removed. Keys that raw input saw and the hook did not
//! mean the hook is gone, and it is installed again.
//!
//! Windows does not call the hook at all while a window of our own process is in
//! front, although raw input keeps coming. Then the shortcut is read from raw
//! input, or it would be dead exactly where people set it up. Raw input cannot
//! keep a key from others, but in our own window nobody else is listening.

use super::matcher::{Input, Matcher, Out};
use super::{Bindings, Group, Held, Key, KeyNews, KeySink, ModKey};
use crate::session::presence::{Change, Person, Presence};
use crate::session::{Event, Slot};
use parking_lot::Mutex;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::UI::Accessibility::{
    SetWinEventHook, HWINEVENTHOOK, SKF_STICKYKEYSON, STICKYKEYS,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY,
};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RIM_TYPEKEYBOARD, RID_INPUT, RIDEV_INPUTSINK,
};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Marks key events that Uttered sends itself, so the hook lets them pass.
pub const OUR_KEYS: usize = 0x5554_5452;
/// An unassigned key code that apps ignore.
const NOTHING_KEY: u16 = 0xE8;

const WM_CONFIG: u32 = WM_APP + 1;
const EVENT_DESKTOP_SWITCH: u32 = 0x0020;

enum News {
    Out(Out),
    Mask,
    Away,
    Back,
}

struct Shared {
    bindings: Mutex<Bindings>,
    session: AtomicBool,
    capturing: AtomicBool,
    /// `capturing` or `bindings` changed.
    thread: AtomicU32,
}

pub struct Keyboard {
    shared: Arc<Shared>,
}

/// State of the hook thread. Only that thread touches it.
struct Hook {
    matcher: Matcher,
    news: Sender<News>,
    shared: Arc<Shared>,
    handle: Option<HHOOK>,
    /// Key events the hook saw minus those raw input saw. Every event reaches
    /// the hook first, so below zero means that the hook is gone.
    lead: i32,
    last_seen: u32,
    last_install: u32,
    presence: Presence,
    /// What the hook saw in the last second and raw input has not brought yet.
    seen: VecDeque<(Input, bool, u32)>,
}

thread_local! {
    static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
}

impl Keyboard {
    pub fn start(bindings: Bindings, sink: KeySink) -> Self {
        let shared = Arc::new(Shared {
            bindings: Mutex::new(bindings),
            session: AtomicBool::new(false),
            capturing: AtomicBool::new(false),
            thread: AtomicU32::new(0),
        });
        let (tx, rx) = mpsc::channel();
        let (ready, is_ready) = mpsc::channel();
        let theirs = shared.clone();
        std::thread::Builder::new()
            .name("keyboard hook".into())
            .spawn(move || unsafe { hook_thread(theirs, tx, ready) })
            .expect("the hook thread starts");
        std::thread::Builder::new()
            .name("keys".into())
            .spawn(move || {
                for news in rx {
                    match news {
                        News::Mask => mask(),
                        News::Back => sink(KeyNews::Back),
                        News::Away => sink(KeyNews::Session(Event::Away)),
                        News::Out(Out::Captured(s)) => sink(KeyNews::Captured(s.to_string())),
                        News::Out(out) => {
                            if let Some(e) = out.event() {
                                sink(KeyNews::Session(e));
                            }
                        }
                    }
                }
                sink(KeyNews::Unavailable(
                    "Windows did not let Uttered listen for shortcuts. Restart Uttered, or click the bar to dictate.".into(),
                ));
            })
            .expect("the keys thread starts");
        let _ = is_ready.recv_timeout(std::time::Duration::from_secs(5));
        Self { shared }
    }

    pub fn set_bindings(&self, bindings: Bindings) {
        *self.shared.bindings.lock() = bindings;
        self.poke();
    }

    pub fn set_session(&self, on: bool) {
        // Read by the callback itself, so Escape is ours from the next key on.
        self.shared.session.store(on, SeqCst);
    }

    pub fn set_capturing(&self, on: bool) {
        self.shared.capturing.store(on, SeqCst);
        self.poke();
    }

    fn poke(&self) {
        let thread = self.shared.thread.load(SeqCst);
        let _ = unsafe { PostThreadMessageW(thread, WM_CONFIG, WPARAM(0), LPARAM(0)) };
    }

    /// Whether the keys of `slot` are still down. Unknown for shortcuts with a
    /// normal key: we swallow it, so Windows believes it is up.
    pub fn still_held(&self, slot: Slot) -> Option<bool> {
        let shortcut = self.shared.bindings.lock().get(slot)?;
        shortcut.only_mods().then(|| shortcut.mods_held(modifiers_down()))
    }

    /// The hook sees keys before anyone else, so nobody can take a shortcut away.
    pub fn taken(&self, _shortcut: &str) -> bool {
        false
    }
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        let thread = self.shared.thread.load(SeqCst);
        let _ = unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

/// Side-specific key codes of the modifiers.
pub const MOD_KEYS: [(u16, ModKey); 8] = [
    (0xA2, ModKey { group: Group::Ctrl, right: false }),
    (0xA3, ModKey { group: Group::Ctrl, right: true }),
    (0xA4, ModKey { group: Group::Alt, right: false }),
    (0xA5, ModKey { group: Group::Alt, right: true }),
    (0xA0, ModKey { group: Group::Shift, right: false }),
    (0xA1, ModKey { group: Group::Shift, right: true }),
    (0x5B, ModKey { group: Group::Meta, right: false }),
    (0x5C, ModKey { group: Group::Meta, right: true }),
];

fn is_down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk.into()) as u16 & 0x8000 != 0 }
}

/// The modifiers Windows says are down right now.
pub fn modifiers_down() -> Held {
    let mut held = Held::default();
    for (vk, key) in MOD_KEYS {
        if is_down(vk) {
            held.insert(key);
        }
    }
    held
}

/// One key event that our own hook ignores.
pub fn key_event(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OUR_KEYS,
            },
        },
    }
}

/// Returns how many events Windows accepted.
pub fn send(events: &[INPUT]) -> usize {
    unsafe { SendInput(events, std::mem::size_of::<INPUT>() as i32) as usize }
}

/// The Start menu opens when the Windows key goes down and up with nothing in
/// between, and Alt does the same to menu bars. This puts something in between.
pub fn mask() {
    send(&[
        key_event(NOTHING_KEY, 0, KEYBD_EVENT_FLAGS(0)),
        key_event(NOTHING_KEY, 0, KEYEVENTF_KEYUP),
    ]);
}

unsafe fn hook_thread(shared: Arc<Shared>, news: Sender<News>, ready: Sender<()>) {
    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    shared.thread.store(GetCurrentThreadId(), SeqCst);
    // Creates the message queue, so that `poke` works from here on.
    let mut msg = MSG::default();
    let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);

    let mut matcher = Matcher::new(&shared.bindings.lock());
    matcher.set_sticky(sticky_keys());
    HOOK.with(|h| {
        *h.borrow_mut() = Some(Hook {
            matcher,
            news,
            shared,
            handle: None,
            lead: 0,
            last_seen: 0,
            last_install: 0,
            presence: Presence::default(),
            seen: VecDeque::new(),
        })
    });
    if !install() {
        HOOK.with(|h| *h.borrow_mut() = None);
        return;
    }
    let window = watcher_window();
    let _ = SetWinEventHook(
        EVENT_SYSTEM_FOREGROUND,
        EVENT_SYSTEM_FOREGROUND,
        None,
        Some(front_changed),
        0,
        0,
        WINEVENT_OUTOFCONTEXT,
    );
    let _ = SetWinEventHook(
        EVENT_DESKTOP_SWITCH,
        EVENT_DESKTOP_SWITCH,
        None,
        Some(desktop_switched),
        0,
        0,
        WINEVENT_OUTOFCONTEXT,
    );
    let _ = ready.send(());

    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        if msg.message == WM_CONFIG && msg.hwnd.is_invalid() {
            configure();
            continue;
        }
        #[cfg(test)]
        if msg.message == WM_CONFIG + 1 && msg.hwnd.is_invalid() {
            // What Windows does to a hook that was too slow once.
            with_hook(|h| drop(h.handle.map(|h| UnhookWindowsHookEx(h))));
            continue;
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    // Dropping the state ends the news too.
    if let Some(h) = HOOK.with(|h| h.borrow_mut().take()).and_then(|h| h.handle) {
        let _ = UnhookWindowsHookEx(h);
    }
    if let Some(w) = window {
        let _ = DestroyWindow(w);
    }
}

/// Installs the hook, or replaces it. The new one goes in before the old one
/// comes out, so no key press is missed.
unsafe fn install() -> bool {
    let module = GetModuleHandleW(None).ok().map(Into::into);
    let new = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0);
    with_hook(|h| match new {
        Ok(new) => {
            if let Some(old) = h.handle.replace(new) {
                let _ = UnhookWindowsHookEx(old);
            }
            true
        }
        Err(e) => {
            log::error!("keys: could not install the keyboard hook: {e}");
            h.handle.is_some()
        }
    })
    .unwrap_or(false)
}

/// Does nothing if the state is in use further up the stack.
fn with_hook<T>(f: impl FnOnce(&mut Hook) -> T) -> Option<T> {
    HOOK.with(|h| h.try_borrow_mut().ok()?.as_mut().map(f))
}

impl Hook {
    fn with_matcher(&mut self, f: impl FnOnce(&mut Matcher, &mut dyn FnMut(Out))) {
        let news = &self.news;
        f(&mut self.matcher, &mut |o| drop(news.send(News::Out(o))));
    }
}

fn configure() {
    with_hook(|h| {
        let bindings = h.shared.bindings.lock().clone();
        let capturing = h.shared.capturing.load(SeqCst);
        h.with_matcher(|m, mut out| {
            m.set_bindings(&bindings, &mut out);
            m.set_capturing(capturing, &mut out);
        });
        h.matcher.set_sticky(sticky_keys());
    });
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let e = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
    let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
    let swallow = with_hook(|h| {
        let now = GetTickCount();
        if now.wrapping_sub(h.last_seen) > 1_000 {
            h.lead = 0;
        }
        h.last_seen = now;
        h.lead += 1;
        if e.dwExtraInfo == OUR_KEYS {
            return false;
        }
        let (vk, extended) = (e.vkCode as u16, e.flags.contains(LLKHF_EXTENDED));
        if let Some(input) = meaning(vk, e.scanCode, extended).filter(|_| ours_in_front()) {
            h.seen.push_back((input, down, now));
            if h.seen.len() > 32 {
                h.seen.pop_front();
            }
        }
        h.key(vk, e.scanCode, extended, down)
    });
    if swallow == Some(true) {
        LRESULT(1)
    } else {
        CallNextHookEx(None, code, wparam, lparam)
    }
}

impl Hook {
    /// Returns true to keep the key from everyone else.
    fn key(&mut self, vk: u16, scan: u32, extended: bool, down: bool) -> bool {
        let Some(input) = meaning(vk, scan, extended) else { return false };
        self.matcher.set_session(self.shared.session.load(SeqCst));
        if down && self.matcher.typing() {
            // The low half of a code is the key's number for Windows.
            self.matcher.drop_released(|code| is_down(code as u16));
        }
        if down && !matches!(input, Input::Mod(_)) && !self.matcher.held().is_empty() {
            // A modifier whose key-up went to the lock screen or an elevated
            // window must not turn typing into a shortcut.
            let mut really = modifiers_down();
            let alt_gr = ModKey { group: Group::Alt, right: true };
            if really.contains(alt_gr) {
                // AltGr brings a Ctrl of its own that nobody pressed.
                let ctrl = ModKey { group: Group::Ctrl, right: false };
                if !self.matcher.held().contains(ctrl) {
                    really.remove(ctrl);
                }
            }
            self.with_matcher(|m, mut out| m.resync(really, &mut out));
        }
        let code = u32::from(vk) | u32::from(extended) << 16;
        let news = &self.news;
        let verdict =
            self.matcher.input(input, code, down, &mut |o| drop(news.send(News::Out(o))));
        if verdict.mask {
            let _ = self.news.send(News::Mask);
        }
        verdict.swallow
    }

    /// A key that raw input brought while our own window is in front. Counts
    /// unless the hook had it first.
    fn raw(&mut self, vk: u16, scan: u32, extended: bool, down: bool) {
        self.lead = 0;
        let Some(input) = meaning(vk, scan, extended) else { return };
        let now = unsafe { GetTickCount() };
        self.seen.retain(|(_, _, at)| now.wrapping_sub(*at) < 1_000);
        if let Some(i) = self.seen.iter().position(|(k, d, _)| *k == input && *d == down) {
            self.seen.remove(i);
        } else {
            self.key(vk, scan, extended, down);
        }
    }

    fn forget_keys(&mut self) {
        self.with_matcher(|m, mut out| m.reset(&mut out));
    }
}

/// `None` for keys that must never matter: volume and media keys, keys made up
/// by input methods, and the Ctrl that AltGr sends along.
fn meaning(vk: u16, scan: u32, extended: bool) -> Option<Input> {
    let vk = match vk {
        0x10 => if scan == 0x36 { 0xA1 } else { 0xA0 },
        0x11 => if extended { 0xA3 } else { 0xA2 },
        0x12 => if extended { 0xA5 } else { 0xA4 },
        other => other,
    };
    if vk == 0xA2 && scan & 0x200 != 0 {
        return None;
    }
    if let Some((_, m)) = MOD_KEYS.iter().find(|(k, _)| *k == vk) {
        return Some(Input::Mod(*m));
    }
    match vk {
        0 | 0xE5 | 0xE7 | NOTHING_KEY | 0xFF => None,
        0xA6..=0xB7 => None,
        _ => Some(Key::from_vk(vk).map_or(Input::Unknown, Input::Key)),
    }
}

fn sticky_keys() -> bool {
    let mut s = STICKYKEYS { cbSize: std::mem::size_of::<STICKYKEYS>() as u32, ..Default::default() };
    unsafe {
        SystemParametersInfoW(
            SPI_GETSTICKYKEYS,
            s.cbSize,
            Some((&raw mut s).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok()
        && s.dwFlags.contains(SKF_STICKYKEYSON)
}

/// A hidden window that hears about locking, sleep, remote desktop and raw
/// input. Not a message-only one: those do not get sleep messages.
unsafe fn watcher_window() -> Option<HWND> {
    let class = w!("UtteredKeyWatcher");
    let module = GetModuleHandleW(None).ok()?;
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(watcher),
        hInstance: module.into(),
        lpszClassName: class,
        ..Default::default()
    });
    let window = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class,
        PCWSTR::null(),
        WS_POPUP,
        0,
        0,
        0,
        0,
        None,
        None,
        Some(module.into()),
        None,
    )
    .inspect_err(|e| log::warn!("keys: no window for system messages: {e}"))
    .ok()?;
    let _ = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
    let keyboards = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: window,
    };
    if let Err(e) =
        RegisterRawInputDevices(&[keyboards], std::mem::size_of::<RAWINPUTDEVICE>() as u32)
    {
        log::warn!("keys: cannot watch over the hook: {e}");
    }
    Some(window)
}

/// Whether the window in front belongs to this process.
pub fn ours_in_front() -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    pid == unsafe { GetCurrentProcessId() }
}

/// The key event behind a `WM_INPUT`: key code, scan code, extended, down, ours.
unsafe fn raw_key(input: LPARAM) -> Option<(u16, u32, bool, bool, bool)> {
    let mut raw = RAWINPUT::default();
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    let header = std::mem::size_of::<RAWINPUTHEADER>() as u32;
    let handle = HRAWINPUT(input.0 as _);
    let got = GetRawInputData(handle, RID_INPUT, Some((&raw mut raw).cast()), &mut size, header);
    if got == 0 || got == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD.0 {
        return None;
    }
    let k = raw.data.keyboard;
    let flags = u32::from(k.Flags);
    Some((
        k.VKey,
        k.MakeCode.into(),
        flags & RI_KEY_E0 != 0,
        flags & RI_KEY_BREAK == 0,
        k.ExtraInformation == OUR_KEYS as u32,
    ))
}

unsafe extern "system" fn watcher(
    window: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_INPUT => {
            if ours_in_front() {
                if let Some((vk, scan, extended, down, false)) = raw_key(lparam) {
                    with_hook(|h| h.raw(vk, scan, extended, down));
                }
                return DefWindowProcW(window, msg, wparam, lparam);
            }
            // Only that something happened matters, so the key is not read.
            let lost = with_hook(|h| {
                let now = GetTickCount();
                if now.wrapping_sub(h.last_seen) > 1_000 {
                    h.lead = h.lead.min(0);
                }
                h.lead -= 1;
                // An elevated window hides keys from the hook too, so do not
                // try again and again.
                let lost = h.lead <= -3 && now.wrapping_sub(h.last_install) > 10_000;
                if lost {
                    h.lead = 0;
                    h.last_install = now;
                }
                lost
            });
            if lost == Some(true) {
                log::warn!("keys: Windows removed the keyboard hook; installing it again");
                install();
                let really = modifiers_down();
                with_hook(|h| h.with_matcher(|m, mut out| m.resync(really, &mut out)));
            }
        }
        WM_WTSSESSION_CHANGE => changed(Change::Session(wparam.0 as u32)),
        WM_POWERBROADCAST => match wparam.0 as u32 {
            PBT_APMSUSPEND => changed(Change::Sleep),
            PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => changed(Change::Wake),
            _ => {}
        },
        WM_SETTINGCHANGE => {
            with_hook(|h| h.matcher.set_sticky(sticky_keys()));
        }
        _ => {}
    }
    DefWindowProcW(window, msg, wparam, lparam)
}

/// Someone locked the screen or the computer woke up, and so on.
fn changed(change: Change) {
    let person = with_hook(|h| {
        let person = h.presence.change(change);
        match person {
            Some(Person::Away) => {
                let _ = h.news.send(News::Away);
                h.forget_keys();
            }
            Some(Person::Back) => drop(h.news.send(News::Back)),
            Some(Person::NotYet) | None => {}
        }
        person
    });
    if matches!(person, Some(Some(Person::Back | Person::NotYet))) {
        back();
    }
}

/// This desktop is in use again. Windows may have dropped the hook.
fn back() {
    unsafe { install() };
    with_hook(Hook::forget_keys);
}

/// While an elevated window has the keyboard we are not told about any key, so
/// whatever is held now counts as let go.
unsafe extern "system" fn front_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    window: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if crate::windows::hides_keys(window) {
        with_hook(Hook::forget_keys);
    }
}

/// The administrator prompt has its own desktop, where key-ups are lost.
unsafe extern "system" fn desktop_switched(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _window: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    back();
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn sides_and_alt_gr() {
        let m = |vk, scan, ext| meaning(vk, scan, ext);
        assert_eq!(m(0x11, 0x1D, true), Some(Input::Mod(MOD_KEYS[1].1)));
        assert_eq!(m(0xA2, 0x1D, false), Some(Input::Mod(MOD_KEYS[0].1)));
        assert_eq!(m(0xA2, 0x21D, false), None, "the Ctrl of AltGr");
        assert_eq!(m(0xAF, 0, true), None, "volume");
        assert_eq!(m(0xE7, 0, false), None, "typed by a program");
        assert_eq!(m(0x20, 0x39, false), Some(Input::Key(Key::from_name("Space").unwrap())));
    }

    // The tests below press real keys, so they need a desktop and take turns.
    pub(crate) static TURN: Mutex<()> = Mutex::new(());

    pub(crate) fn press(vk: u16, down: bool) {
        let mut e = key_event(vk, 0, if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP });
        // As if from the keyboard, not from us.
        e.Anonymous.ki.dwExtraInfo = 0;
        assert_eq!(send(&[e]), 1);
        std::thread::sleep(std::time::Duration::from_millis(15));
    }

    fn keyboard() -> (Keyboard, mpsc::Receiver<KeyNews>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let bindings = Bindings::new(&crate::model::Shortcuts::default());
        (Keyboard::start(bindings, Arc::new(move |n| drop(tx.lock().send(n)))), rx)
    }

    fn news(rx: &mpsc::Receiver<KeyNews>) -> Vec<Event> {
        let mut all = vec![];
        while let Ok(n) = rx.recv_timeout(std::time::Duration::from_millis(250)) {
            if let KeyNews::Session(e) = n {
                all.push(e);
            }
        }
        all
    }

    pub(crate) const CTRL: u16 = 0xA2;
    pub(crate) const WIN: u16 = 0x5B;

    #[test]
    fn real_keys_start_stop_and_pass_through() {
        let _turn = TURN.lock();
        let (k, rx) = keyboard();
        press(CTRL, true);
        press(WIN, true);
        assert_eq!(k.still_held(Slot::Hold), Some(true));
        press(0x20, true);
        assert!(!is_down(0x20), "Space is swallowed");
        press(0x20, false);
        press(WIN, false);
        press(CTRL, false);
        assert_eq!(
            news(&rx),
            [
                Event::Press(Slot::Hold),
                Event::Press(Slot::HandsFree),
                Event::Release(Slot::HandsFree),
                Event::Release(Slot::Hold)
            ]
        );
        assert_eq!(k.still_held(Slot::Hold), Some(false));

        // F13 stands for any key that is not ours.
        press(CTRL, true);
        press(WIN, true);
        press(0x7C, true);
        assert!(is_down(0x7C), "other keys reach the apps");
        press(0x7C, false);
        press(WIN, false);
        press(CTRL, false);
        assert_eq!(news(&rx), [Event::Press(Slot::Hold), Event::OtherKey, Event::Release(Slot::Hold)]);

        press(0x1B, true);
        press(0x1B, false);
        assert_eq!(news(&rx), [], "Escape is not ours outside a session");
        k.set_session(true);
        press(0x1B, true);
        assert!(!is_down(0x1B));
        press(0x1B, false);
        assert_eq!(news(&rx), [Event::Press(Slot::Cancel), Event::Release(Slot::Cancel)]);
    }

    /// The messages that Windows sends when the screen is locked and when the
    /// computer goes to sleep and wakes up.
    #[test]
    fn locking_and_sleep_end_what_is_held() {
        let _turn = TURN.lock();
        let (_k, rx) = keyboard();
        let window = unsafe { FindWindowW(w!("UtteredKeyWatcher"), PCWSTR::null()) }.unwrap();
        for (message, away, home) in
            [(WM_WTSSESSION_CHANGE, 7, 8), (WM_POWERBROADCAST, PBT_APMSUSPEND, PBT_APMRESUMEAUTOMATIC)]
        {
            press(CTRL, true);
            press(WIN, true);
            unsafe { SendMessageW(window, message, Some(WPARAM(away as usize)), Some(LPARAM(0))) };
            // The person lets go on the lock screen, where nobody tells us.
            assert_eq!(news(&rx), [Event::Press(Slot::Hold), Event::Away, Event::Release(Slot::Hold)]);
            send(&[key_event(WIN, 0, KEYEVENTF_KEYUP), key_event(CTRL, 0, KEYEVENTF_KEYUP)]);
            unsafe { SendMessageW(window, message, Some(WPARAM(home as usize)), Some(LPARAM(0))) };
            press(CTRL, true);
            press(WIN, true);
            press(WIN, false);
            press(CTRL, false);
            assert_eq!(news(&rx), [Event::Press(Slot::Hold), Event::Release(Slot::Hold)], "works again");
        }
    }

    #[test]
    fn our_own_keys_are_ignored() {
        let _turn = TURN.lock();
        let (_k, rx) = keyboard();
        for down in [true, false] {
            let flags = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
            send(&[key_event(CTRL, 0, flags), key_event(WIN, 0, flags), key_event(NOTHING_KEY, 0, flags)]);
        }
        assert_eq!(news(&rx), []);
    }

    #[test]
    fn a_hook_that_windows_removed_comes_back() {
        let _turn = TURN.lock();
        let (k, rx) = keyboard();
        let thread = k.shared.thread.load(SeqCst);
        unsafe { PostThreadMessageW(thread, WM_CONFIG + 1, WPARAM(0), LPARAM(0)) }.unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1_100));
        for _ in 0..4 {
            press(0x7C, true);
            press(0x7C, false);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        press(CTRL, true);
        press(WIN, true);
        press(WIN, false);
        press(CTRL, false);
        assert_eq!(news(&rx), [Event::Press(Slot::Hold), Event::Release(Slot::Hold)]);
    }

    /// The setup page and the shortcut fields: nothing else tests the keys
    /// while the window in front is our own.
    #[test]
    fn shortcuts_work_in_our_own_window() {
        let _turn = TURN.lock();
        let (_k, rx) = keyboard();
        let chord = || {
            press(CTRL, true);
            press(WIN, true);
            press(WIN, false);
            press(CTRL, false);
        };
        let pump = || unsafe {
            let mut msg = MSG::default();
            for _ in 0..30 {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!("Uttered key test"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                100,
                100,
                400,
                200,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        // Windows lets a process take the front right after a key press.
        press(0x7C, true);
        press(0x7C, false);
        let _ = unsafe { SetForegroundWindow(window) };
        pump();
        assert!(ours_in_front(), "the test window did not come to the front");
        news(&rx);
        // More often than it takes to notice a lost hook.
        for _ in 0..3 {
            chord();
            pump();
            assert_eq!(news(&rx), [Event::Press(Slot::Hold), Event::Release(Slot::Hold)]);
        }
        for flags in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
            send(&[key_event(CTRL, 0, flags), key_event(WIN, 0, flags)]);
        }
        pump();
        assert_eq!(news(&rx), [], "keys that Uttered sends itself");
        unsafe { DestroyWindow(window) }.unwrap();
        pump();
        chord();
        assert_eq!(news(&rx), [Event::Press(Slot::Hold), Event::Release(Slot::Hold)], "and after it closed");
    }
}
