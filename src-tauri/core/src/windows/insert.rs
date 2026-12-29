//! Inserting text on Windows: borrow the clipboard, press the paste keys, give
//! the clipboard back.
use super::clipboard::Clipboard;
use super::uia::Uia;
use crate::desktop::*;
use crate::keys::windows::{key_event, mask, modifiers_down, send, MOD_KEYS};
use crate::keys::Group;
use crate::model::CopiedReason;
use parking_lot::Mutex;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, INPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetClassNameW, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, PostMessageW, WM_COMMAND,
};

const CTRL: u16 = 0x11;
const SHIFT: u16 = 0x10;
const ENTER: u16 = 0x0D;
const INSERT: u16 = 0x2D;
const V: u16 = 0x56;
const C: u16 = 0x43;

/// How long an app has to fetch the text before the old clipboard comes back.
/// The rule is at least 500 ms (I4); slow apps have been seen to need 700.
const HOLD: Duration = Duration::from_millis(1_000);
const HOLD_REMOTE: Duration = Duration::from_millis(2_500);
/// Typing letter by letter, when the clipboard cannot be used, has a limit.
const TYPE_LIMIT: usize = 2_000;

pub struct WindowsDesktop {
    clipboard: Clipboard,
    uia: Uia,
    busy: Mutex<()>,
    in_use: OnceLock<KeysInUse>,
}

fn failed(detail: &str) -> PasteError {
    PasteError::new(CopiedReason::InsertFailed, detail)
}

impl WindowsDesktop {
    pub fn new() -> Self {
        Self {
            clipboard: Clipboard::new(),
            uia: Uia::default(),
            busy: Mutex::new(()),
            in_use: OnceLock::new(),
        }
    }

    /// I3: waits up to a second for the shortcut keys to come up, then lets go
    /// of them, but never while a recording depends on them.
    fn release_modifiers(&self) -> Result<(), PasteError> {
        let end = Instant::now() + Duration::from_secs(1);
        let held = loop {
            let held = modifiers_down();
            if held.is_empty() {
                return Ok(());
            }
            if self.in_use.get().is_some_and(|k| k.load(SeqCst)) {
                return Err(PasteError::KeysInUse);
            }
            if Instant::now() >= end {
                break held;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        if held.has(Group::Meta) || held.has(Group::Alt) {
            mask();
        }
        let ups: Vec<INPUT> = MOD_KEYS
            .iter()
            .filter(|(_, k)| held.contains(*k))
            .map(|(vk, _)| event(*vk, false))
            .collect();
        send(&ups);
        Ok(())
    }

    /// Presses a key with modifiers. Programs that read positions, such as
    /// Remote Desktop, get the right scan codes for the active layout too.
    fn chord(&self, mods: &[u16], key: u16) -> Result<(), PasteError> {
        let mut events: Vec<INPUT> = mods.iter().map(|m| event(*m, true)).collect();
        events.push(event(key, true));
        events.push(event(key, false));
        events.extend(mods.iter().rev().map(|m| event(*m, false)));
        let sent = send(&events);
        if sent == events.len() {
            return Ok(());
        }
        // Never leave Ctrl down behind us.
        let ups: Vec<INPUT> = mods.iter().map(|m| event(*m, false)).collect();
        send(&ups);
        Err(PasteError::new(CopiedReason::ElevatedWindow, format!("Windows took {sent} of {} keys", events.len())))
    }

    fn type_out(&self, text: &str) -> Result<(), PasteError> {
        if text.contains('\n') || text.chars().count() > TYPE_LIMIT {
            return Err(failed("the clipboard is in use and the text is too long to type"));
        }
        for units in text.encode_utf16().collect::<Vec<_>>().chunks(32) {
            let events: Vec<INPUT> = units
                .iter()
                .flat_map(|u| [key_event(0, *u, KEYEVENTF_UNICODE), key_event(0, *u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)])
                .collect();
            if send(&events) != events.len() {
                return Err(failed("Windows did not take the keys"));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    fn press_enter_now(&self) -> Result<(), PasteError> {
        self.chord(&[], ENTER)
    }
}

/// Chooses Edit, Paste in the menu of the console in front.
fn console_paste() -> Result<(), PasteError> {
    const PASTE: usize = 0xFFF1;
    unsafe { PostMessageW(Some(GetForegroundWindow()), WM_COMMAND, WPARAM(PASTE), LPARAM(0)) }
        .map_err(|e| failed(&format!("the console did not take it: {e}")))
}

fn event(vk: u16, down: bool) -> INPUT {
    let scan = unsafe { MapVirtualKeyW(vk.into(), MAPVK_VK_TO_VSC) } as u16;
    let mut flags = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
    // Right Ctrl, right Alt, the Windows keys and Insert are "extended".
    if matches!(vk, 0xA3 | 0xA5 | 0x5B | 0x5C | INSERT) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    key_event(vk, scan, flags)
}

impl Desktop for WindowsDesktop {
    fn watch_keys(&self, in_use: KeysInUse) {
        let _ = self.in_use.set(in_use);
    }

    fn front(&self) -> Option<FrontApp> {
        unsafe {
            // For a moment between two windows there is none.
            let window = (0..6)
                .map(|i| {
                    if i > 0 {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    GetForegroundWindow()
                })
                .find(|w| !w.is_invalid())
                .unwrap_or_default();
            if window.is_invalid() {
                return Some(FrontApp { shell: true, ..Default::default() });
            }
            let class = class_name(window);
            let mut pid = process_of(window);
            if class == "ApplicationFrameWindow" {
                // Store apps live in a frame that belongs to someone else.
                pid = inner_process(window, pid).unwrap_or(pid);
            }
            let mut title = [0u16; 512];
            let n = GetWindowTextW(window, &mut title).max(0) as usize;
            let (path, _) = about(pid);
            let exe = path.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
            Some(FrontApp {
                id: exe.strip_suffix(".exe").unwrap_or(&exe).to_string(),
                title: String::from_utf16_lossy(&title[..n]),
                pid,
                window: window.0 as usize,
                console: class == "ConsoleWindowClass",
                elevated: is_above_us(window),
                shell: matches!(
                    class.as_str(),
                    "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "NotifyIconOverflowWindow"
                        | "TopLevelWindowForOverflowXamlIsland"
                ),
            })
        }
    }

    fn field(&self, patience: Duration) -> Option<Field> {
        self.uia.field(patience)
    }

    fn paste(&self, text: &str, o: PasteOptions) -> Result<(), PasteError> {
        let _one = self.busy.lock();
        self.release_modifiers()?;
        if !self.clipboard.lend(text) {
            self.type_out(text)?;
        } else {
            // Clipboard watchers look first; Remote Desktop has to announce it
            // to the other side.
            std::thread::sleep(Duration::from_millis(if o.remote { 200 } else { 20 }));
            // The keys may have gone down again meanwhile.
            self.release_modifiers().inspect_err(|_| self.clipboard.return_now())?;
            let pressed = match o.keys {
                PasteKeys::CtrlV => self.chord(&[CTRL], V),
                PasteKeys::CtrlShiftV => self.chord(&[CTRL, SHIFT], V),
                PasteKeys::ShiftInsert => self.chord(&[SHIFT], INSERT),
                PasteKeys::ConsoleMenu => console_paste(),
            };
            if let Err(e) = pressed {
                self.clipboard.return_now();
                return Err(e);
            }
            if o.restore {
                self.clipboard.return_in(if o.remote { HOLD_REMOTE } else { HOLD });
            }
        }
        if o.enter {
            std::thread::sleep(Duration::from_millis(if o.remote { 700 } else { 150 }));
            self.press_enter_now()?;
        }
        Ok(())
    }

    fn press_enter(&self) -> Result<(), PasteError> {
        let _one = self.busy.lock();
        self.release_modifiers()?;
        self.press_enter_now()
    }

    fn selection(&self, _app: &FrontApp, terminal: bool) -> Result<String, PasteError> {
        let _one = self.busy.lock();
        // Asking the app needs no keys.
        if let Some(text) = self.uia.selection() {
            if !text.is_empty() || terminal {
                return Ok(text);
            }
        }
        self.release_modifiers()?;
        if terminal {
            // Ctrl+C without a selection stops the program in it.
            return Ok(String::new());
        }
        // Many apps tell nothing or not the truth, so ask by copying.
        if !self.clipboard.clear() {
            return Err(failed("the clipboard is in use"));
        }
        let before = Clipboard::number();
        let result = self.chord(&[CTRL], C).map(|()| {
            let end = Instant::now() + Duration::from_millis(400);
            while Clipboard::number() == before && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
            if Clipboard::number() == before {
                return String::new();
            }
            // Give the app time to finish writing all formats.
            std::thread::sleep(Duration::from_millis(30));
            self.clipboard.read().filter(|c| !c.nothing_selected).map_or(String::new(), |c| c.text)
        });
        self.clipboard.return_copied();
        result
    }

    fn copy(&self, text: &str) -> Result<(), PasteError> {
        let _one = self.busy.lock();
        if self.clipboard.own(text) { Ok(()) } else { Err(failed("the clipboard is in use")) }
    }

    fn settle(&self) {
        self.clipboard.return_now();
    }
}

unsafe fn process_of(window: HWND) -> u32 {
    let mut pid = 0;
    GetWindowThreadProcessId(window, Some(&mut pid));
    pid
}

unsafe fn class_name(window: HWND) -> String {
    let mut name = [0u16; 128];
    let n = GetClassNameW(window, &mut name).max(0) as usize;
    String::from_utf16_lossy(&name[..n])
}

unsafe fn inner_process(window: HWND, frame: u32) -> Option<u32> {
    unsafe extern "system" fn look(child: HWND, state: LPARAM) -> BOOL {
        let state = &mut *(state.0 as *mut (u32, Option<u32>));
        let pid = process_of(child);
        if pid != state.0 && class_name(child) == "Windows.UI.Core.CoreWindow" {
            state.1 = Some(pid);
            return false.into();
        }
        true.into()
    }
    let mut state = (frame, None::<u32>);
    let _ = EnumChildWindows(Some(window), Some(look), LPARAM(&raw mut state as isize));
    state.1
}

/// Path of a program, and whether it runs as administrator.
unsafe fn about(pid: u32) -> (String, bool) {
    let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
        return (String::new(), false);
    };
    let mut path = [0u16; 1024];
    let mut n = path.len() as u32;
    let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).is_ok();
    let elevated = match is_elevated(process) {
        Ok(e) => e,
        // Only a more powerful program hides this from us.
        Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult(),
    };
    let _ = CloseHandle(process);
    (if ok { String::from_utf16_lossy(&path[..n as usize]) } else { String::new() }, elevated)
}

unsafe fn is_elevated(process: HANDLE) -> windows::core::Result<bool> {
    let mut token = HANDLE::default();
    OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
    let mut info = TOKEN_ELEVATION::default();
    let mut size = 0;
    let result = GetTokenInformation(
        token,
        TokenElevation,
        Some((&raw mut info).cast()),
        std::mem::size_of::<TOKEN_ELEVATION>() as u32,
        &mut size,
    );
    let _ = CloseHandle(token);
    result.map(|()| info.TokenIsElevated != 0)
}

pub fn is_above_us(window: HWND) -> bool {
    use std::sync::OnceLock;
    static OURS: OnceLock<bool> = OnceLock::new();
    unsafe {
        let ours = *OURS.get_or_init(|| is_elevated(GetCurrentProcess()).unwrap_or(false));
        !ours && !window.is_invalid() && about(process_of(window)).1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::windows::tests::{press, CTRL, TURN, WIN};

    #[test]
    fn keys_that_a_recording_needs_are_left_alone() {
        let _turn = TURN.lock();
        let d = WindowsDesktop::new();
        let in_use = KeysInUse::default();
        d.watch_keys(in_use.clone());
        press(CTRL, true);
        press(WIN, true);

        in_use.store(true, SeqCst);
        let started = Instant::now();
        assert_eq!(d.paste("text", PasteOptions::default()), Err(PasteError::KeysInUse));
        assert_eq!(d.press_enter(), Err(PasteError::KeysInUse));
        assert!(started.elapsed() < Duration::from_millis(500), "at once, not after a second");
        assert!(modifiers_down().has(Group::Ctrl) && modifiers_down().has(Group::Meta), "still down");

        // Without a recording they are let go after a second.
        in_use.store(false, SeqCst);
        d.release_modifiers().unwrap();
        assert!(modifiers_down().is_empty());
        press(WIN, false);
        press(CTRL, false);
    }

    /// A classic console with a program that is not on any list, waiting for a line.
    #[test]
    fn a_console_takes_the_text_through_its_menu() {
        let _turn = TURN.lock();
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("line.txt");
        let script = format!("$x = Read-Host; Set-Content -LiteralPath '{}' -Value $x", out.display());
        let mut console = std::process::Command::new("conhost.exe")
            .args(["powershell.exe", "-NoProfile", "-Command", &script])
            .spawn()
            .unwrap();
        let d = WindowsDesktop::new();
        let front = |what: &str| {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                let f = d.front().unwrap();
                if f.console {
                    return f;
                }
                assert!(Instant::now() < end, "{what}: in front is {f:?}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let f = front("the console opens");
        let known = crate::apps::look_up(&f, &[]);
        assert!(known.terminal, "{f:?}");
        // PowerShell needs a moment until it reads.
        std::thread::sleep(Duration::from_secs(4));
        assert_eq!(d.selection(&f, known.terminal).unwrap(), "");
        d.copy("the old clipboard").unwrap();
        d.paste("said out loud", PasteOptions { keys: known.keys, restore: true, remote: false, enter: true }).unwrap();
        let end = Instant::now() + Duration::from_secs(15);
        while !out.exists() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(300));
        let _ = console.kill();
        assert_eq!(std::fs::read_to_string(&out).unwrap_or_default().trim(), "said out loud");
    }
}
