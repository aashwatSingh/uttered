//! The Windows clipboard: lent for one paste, then given back.
//!
//! One thread with a hidden window does all of it. The window owns what Uttered
//! puts there, and the thread answers the messages that other programs send to
//! the owner, so nobody waits for us.

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

const CF_TEXT: u32 = 1;
const CF_BITMAP: u32 = 2;
const CF_METAFILEPICT: u32 = 3;
const CF_OEMTEXT: u32 = 7;
const CF_DIB: u32 = 8;
const CF_PALETTE: u32 = 9;
const CF_UNICODETEXT: u32 = 13;
const CF_ENHMETAFILE: u32 = 14;
const CF_DIBV5: u32 = 17;

/// How much of an old clipboard is kept.
const KEEP_BYTES: usize = 64 * 1024 * 1024;
const KEEP_TIME: Duration = Duration::from_millis(1_500);
/// Another program may have the clipboard open for a moment.
const OPEN_TIME: Duration = Duration::from_millis(600);
const WAKE: u32 = WM_APP + 1;

type Content = Vec<(u32, Vec<u8>)>;

enum Command {
    Lend { text: String, reply: Sender<bool> },
    /// Empty it, to see what a copy puts there.
    Clear { reply: Sender<bool> },
    ReturnIn(Duration),
    Return { reply: Sender<()> },
    /// Same, after a copy that we asked the app to make.
    ReturnCopied { reply: Sender<()> },
    Own { text: String, reply: Sender<bool> },
    Read { reply: Sender<Option<Copied>> },
}

/// What a program put on the clipboard.
#[derive(Default)]
pub struct Copied {
    pub text: String,
    /// Editors copy the whole line when nothing is selected, and say so.
    pub nothing_selected: bool,
}

pub struct Clipboard {
    tx: Sender<Command>,
    thread: u32,
}

impl Clipboard {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let (ready, is_ready) = mpsc::channel();
        std::thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || unsafe { work(rx, ready) })
            .expect("the clipboard thread starts");
        let thread = is_ready.recv_timeout(Duration::from_secs(5)).unwrap_or(0);
        Self { tx, thread }
    }

    fn send(&self, c: Command) {
        let _ = self.tx.send(c);
        let _ = unsafe { PostThreadMessageW(self.thread, WAKE, WPARAM(0), LPARAM(0)) };
    }

    fn ask<T>(&self, limit: u64, make: impl FnOnce(Sender<T>) -> Command) -> Option<T> {
        let (reply, answer) = mpsc::channel();
        self.send(make(reply));
        answer.recv_timeout(Duration::from_millis(limit)).ok()
    }

    pub fn lend(&self, text: &str) -> bool {
        self.ask(3_000, |reply| Command::Lend { text: text.into(), reply }).unwrap_or(false)
    }
    pub fn clear(&self) -> bool {
        self.ask(3_000, |reply| Command::Clear { reply }).unwrap_or(false)
    }
    pub fn return_in(&self, delay: Duration) {
        self.send(Command::ReturnIn(delay));
    }
    pub fn return_now(&self) {
        self.ask(1_500, |reply| Command::Return { reply });
    }
    pub fn return_copied(&self) {
        self.ask(1_500, |reply| Command::ReturnCopied { reply });
    }
    pub fn own(&self, text: &str) -> bool {
        self.ask(1_500, |reply| Command::Own { text: text.into(), reply }).unwrap_or(false)
    }
    pub fn read(&self) -> Option<Copied> {
        self.ask(1_500, |reply| Command::Read { reply }).flatten()
    }
    /// Changes whenever anyone writes to the clipboard.
    pub fn number() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }
}

struct Worker {
    window: HWND,
    marks: [u32; 3],
    /// What was there before, while something is lent (I6: the person's own
    /// content, never an earlier dictation).
    before: Option<Content>,
    /// The clipboard's number after our last write.
    ours: u32,
}

unsafe fn work(rx: Receiver<Command>, ready: Sender<u32>) {
    let module = GetModuleHandleW(None).ok().map(Into::into);
    let class = w!("UtteredClipboard");
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: module.unwrap_or_default(),
        lpszClassName: class,
        ..Default::default()
    });
    let window = CreateWindowExW(
        WINDOW_EX_STYLE(0), class, PCWSTR::null(), WINDOW_STYLE(0), 0, 0, 0, 0,
        Some(HWND_MESSAGE), None, module, None,
    );
    let Ok(window) = window else {
        log::error!("clipboard: no window");
        return;
    };
    let mut worker = Worker {
        window,
        marks: [
            RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
            RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
            RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
        ],
        before: None,
        ours: 0,
    };
    let mut msg = MSG::default();
    let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
    let _ = ready.send(GetCurrentThreadId());
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        match msg.message {
            WAKE if msg.hwnd.is_invalid() => {
                while let Ok(c) = rx.try_recv() {
                    worker.command(c);
                }
            }
            WM_TIMER => worker.give_back(),
            _ => {
                DispatchMessageW(&msg);
            }
        }
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    DefWindowProcW(window, msg, wparam, lparam)
}

/// Closes the clipboard when it goes out of scope.
struct Open;

impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

impl Worker {
    unsafe fn open(&self) -> Option<Open> {
        let end = Instant::now() + OPEN_TIME;
        loop {
            if OpenClipboard(Some(self.window)).is_ok() {
                return Some(Open);
            }
            if Instant::now() >= end {
                log::warn!("clipboard: another program keeps it open");
                return None;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    unsafe fn command(&mut self, c: Command) {
        match c {
            Command::Lend { text, reply } => {
                let _ = reply.send(self.lend(Some(&text)));
            }
            Command::Clear { reply } => {
                let _ = reply.send(self.lend(None));
            }
            Command::ReturnIn(delay) => {
                SetTimer(Some(self.window), 1, delay.as_millis() as u32, None);
            }
            Command::Return { reply } => {
                self.give_back();
                let _ = reply.send(());
            }
            Command::ReturnCopied { reply } => {
                self.ours = GetClipboardSequenceNumber();
                self.give_back();
                let _ = reply.send(());
            }
            Command::Own { text, reply } => {
                let _ = KillTimer(Some(self.window), 1);
                self.before = None;
                let _ = reply.send(self.write(&[(CF_UNICODETEXT, wide(&text))], false));
            }
            Command::Read { reply } => {
                let _ = reply.send(self.open().map(|_open| self.copied()));
            }
        }
    }

    unsafe fn lend(&mut self, text: Option<&str>) -> bool {
        let _ = KillTimer(Some(self.window), 1);
        // If someone copied since the last dictation, that is what to give back.
        if self.before.is_some() && GetClipboardSequenceNumber() != self.ours {
            self.before = None;
        }
        if self.before.is_none() {
            let Some(_open) = self.open() else { return false };
            self.before = Some(self.save());
        }
        let content: Content = text.map(|t| (CF_UNICODETEXT, wide(t))).into_iter().collect();
        let ok = self.write(&content, true);
        if !ok {
            self.before = None;
        }
        ok
    }

    /// Puts the old content back, unless something else was copied meanwhile (I5).
    unsafe fn give_back(&mut self) {
        let _ = KillTimer(Some(self.window), 1);
        let Some(before) = self.before.take() else { return };
        if GetClipboardSequenceNumber() != self.ours {
            return;
        }
        // Marked too: it is in the clipboard history already.
        if !self.write(&before, true) {
            log::warn!("clipboard: the old content could not be put back");
        }
    }

    unsafe fn write(&mut self, content: &[(u32, Vec<u8>)], marked: bool) -> bool {
        let Some(open) = self.open() else { return false };
        if EmptyClipboard().is_err() {
            return false;
        }
        let mut ok = true;
        for (format, bytes) in content {
            ok &= put(*format, bytes);
        }
        if marked && !content.is_empty() {
            for mark in self.marks.iter().filter(|m| **m != 0) {
                put(*mark, &0u32.to_ne_bytes());
            }
        }
        drop(open);
        self.ours = GetClipboardSequenceNumber();
        ok
    }

    /// Copies what can be copied: text, HTML, RTF, pictures, lists of files and
    /// any other plain data. The clipboard must be open.
    unsafe fn save(&self) -> Content {
        let started = Instant::now();
        let mut formats = Vec::new();
        let mut format = 0;
        loop {
            format = EnumClipboardFormats(format);
            if format == 0 {
                break;
            }
            formats.push(format);
        }
        let mut content = Content::new();
        let mut total = 0;
        for f in &formats {
            let made_from_another = match *f {
                CF_TEXT | CF_OEMTEXT => formats.contains(&CF_UNICODETEXT),
                CF_DIB => content.iter().any(|c| c.0 == CF_DIBV5),
                CF_DIBV5 => content.iter().any(|c| c.0 == CF_DIB),
                _ => false,
            };
            if made_from_another || !is_plain_data(*f) || self.marks.contains(f) {
                continue;
            }
            if started.elapsed() > KEEP_TIME || total > KEEP_BYTES {
                log::warn!("clipboard: only part of the old content could be kept");
                break;
            }
            if let Some(bytes) = get(*f, KEEP_BYTES) {
                total += bytes.len();
                content.push((*f, bytes));
            }
        }
        content
    }

    unsafe fn copied(&self) -> Copied {
        let text = get(CF_UNICODETEXT, KEEP_BYTES).map_or(String::new(), |b| {
            let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
            String::from_utf16_lossy(&units[..end]).replace("\r\n", "\n")
        });
        // VS Code and editors built on it.
        let nothing_selected = ["vscode-editor-data", "Chromium Web Custom MIME Data Format"].iter().any(|name| {
            let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let format = RegisterClipboardFormatW(PCWSTR(name.as_ptr()));
            format != 0
                && IsClipboardFormatAvailable(format).is_ok()
                && get(format, 1024 * 1024).is_some_and(|b| {
                    let plain: Vec<u8> = b.into_iter().filter(|b| *b != 0).collect();
                    let sign = b"isFromEmptySelection\":true";
                    plain.windows(sign.len()).any(|w| w == sign)
                })
        });
        Copied { text, nothing_selected }
    }
}

/// UTF-16 with Windows line ends and a final zero.
fn wide(text: &str) -> Vec<u8> {
    let text = text.replace("\r\n", "\n").replace('\n', "\r\n").replace('\0', "");
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// False for formats that are handles or belong to a program's own objects.
unsafe fn is_plain_data(format: u32) -> bool {
    if matches!(format, CF_BITMAP | CF_METAFILEPICT | CF_PALETTE | CF_ENHMETAFILE | 0x80..=0x8E | 0x200..=0x3FF) {
        return false;
    }
    if format < 0xC000 {
        return true;
    }
    let mut name = [0u16; 128];
    let n = GetClipboardFormatNameW(format, &mut name).max(0) as usize;
    let name = String::from_utf16_lossy(&name[..n]);
    !matches!(
        name.as_str(),
        "DataObject" | "Ole Private Data" | "Embed Source" | "Embedded Object" | "Link Source" | "Link Source Descriptor"
            | "Object Descriptor" | "ObjectLink" | "OwnerLink" | "Native" | "FileContents" | "FileGroupDescriptor" | "FileGroupDescriptorW"
    )
}

unsafe fn get(format: u32, limit: usize) -> Option<Vec<u8>> {
    let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
    let size = GlobalSize(memory);
    if size == 0 || size > limit {
        return None;
    }
    let data = GlobalLock(memory);
    if data.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts(data.cast::<u8>(), size).to_vec();
    let _ = GlobalUnlock(memory);
    Some(bytes)
}

unsafe fn put(format: u32, bytes: &[u8]) -> bool {
    let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) else { return false };
    let data = GlobalLock(memory);
    if data.is_null() {
        let _ = GlobalFree(Some(memory));
        return false;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast::<u8>(), bytes.len());
    let _ = GlobalUnlock(memory);
    // From here on the memory belongs to Windows, unless it refuses it.
    if SetClipboardData(format, Some(HANDLE(memory.0))).is_err() {
        let _ = GlobalFree(Some(memory));
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All in one test: there is only one clipboard.
    #[test]
    fn lends_and_gives_back() {
        let c = Clipboard::new();
        if !c.own("mine") {
            eprintln!("no clipboard here");
            return;
        }
        assert!(c.lend("first\nline"));
        assert_eq!(c.read().unwrap().text, "first\nline");
        assert!(c.lend("second"));
        c.return_now();
        assert_eq!(c.read().unwrap().text, "mine", "the first dictation is not the old clipboard");

        assert!(c.lend("third"));
        let other = Clipboard::new();
        assert!(other.own("copied by the person"));
        c.return_now();
        assert_eq!(c.read().unwrap().text, "copied by the person");

        let html = unsafe { RegisterClipboardFormatW(w!("HTML Format")) };
        assert!(unsafe { is_plain_data(html) && is_plain_data(CF_UNICODETEXT) && is_plain_data(15) });
        assert!(!unsafe { is_plain_data(CF_BITMAP) });

        // Another program holds the clipboard open for a while.
        let (held, is_held) = mpsc::channel();
        let holder = std::thread::spawn(move || unsafe {
            let ok = OpenClipboard(None).is_ok();
            let _ = held.send(ok);
            std::thread::sleep(Duration::from_millis(200));
            if ok {
                let _ = CloseClipboard();
            }
        });
        if is_held.recv().unwrap() {
            assert!(c.lend("after waiting"));
            c.return_now();
        }
        holder.join().unwrap();
    }
}
