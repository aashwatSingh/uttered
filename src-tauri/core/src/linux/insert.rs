//! Inserting text through X11.
use super::clipboard::Clipboard;
use super::x11::XError;
use crate::desktop::*;
use crate::model::CopiedReason;
use parking_lot::Mutex;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{ConnectionExt as _, *};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

const SHIFT: u32 = 0xffe1;
const CTRL: u32 = 0xffe3;
const ENTER: u32 = 0xff0d;
const INSERT: u32 = 0xff63;
/// Every modifier key: Shift, Ctrl, Meta, Alt, Super, Hyper and AltGr.
const MODIFIERS: [u32; 13] = [
    0xffe1, 0xffe2, 0xffe3, 0xffe4, 0xffe7, 0xffe8, 0xffe9, 0xffea, 0xffeb, 0xffec, 0xffed, 0xffee, 0xfe03,
];

pub struct X11Desktop {
    conn: RustConnection,
    root: Window,
    clipboard: Clipboard,
    /// One paste at a time.
    busy: Mutex<()>,
    in_use: OnceLock<KeysInUse>,
}

fn failed(e: impl std::fmt::Display) -> PasteError {
    PasteError::new(CopiedReason::InsertFailed, e.to_string())
}

struct Keyboard {
    min: u8,
    per: usize,
    syms: Vec<u32>,
}

impl Keyboard {
    fn at(&self, code: u8, column: usize) -> u32 {
        let i = usize::from(code - self.min) * self.per + column;
        if column < self.per { self.syms.get(i).copied().unwrap_or(0) } else { 0 }
    }
    fn codes(&self) -> impl Iterator<Item = u8> {
        self.min..=255
    }
    fn find(&self, sym: u32, column: usize) -> Option<u8> {
        self.codes().find(|c| self.at(*c, column) == sym)
    }
}

impl X11Desktop {
    pub fn open() -> Result<Self, XError> {
        let (conn, screen) = RustConnection::connect(None)?;
        let root = conn.setup().roots[screen].root;
        conn.xkb_use_extension(1, 0)?.reply()?;
        conn.xtest_get_version(2, 2)?.reply()?;
        Ok(Self { conn, root, clipboard: Clipboard::open()?, busy: Mutex::new(()), in_use: OnceLock::new() })
    }

    fn atom(&self, name: &str) -> Result<Atom, XError> {
        Ok(self.conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
    }

    fn property(&self, window: Window, name: &str) -> Result<Vec<u8>, XError> {
        let atom = self.atom(name)?;
        Ok(self.conn.get_property(false, window, atom, AtomEnum::ANY, 0, 1024)?.reply()?.value)
    }

    fn look(&self) -> Result<Option<FrontApp>, XError> {
        let number = |v: Vec<u8>| v.get(..4).map_or(0, |b| u32::from_ne_bytes(b.try_into().unwrap()));
        let window = number(self.property(self.root, "_NET_ACTIVE_WINDOW")?);
        if window == 0 {
            return Ok(Some(FrontApp { shell: true, ..Default::default() }));
        }
        let class = self.property(window, "WM_CLASS")?;
        let class = class.split(|b| *b == 0).nth(1).unwrap_or_default();
        let kind = number(self.property(window, "_NET_WM_WINDOW_TYPE")?);
        Ok(Some(FrontApp {
            id: String::from_utf8_lossy(class).to_lowercase(),
            title: String::from_utf8_lossy(&self.property(window, "_NET_WM_NAME")?).into_owned(),
            pid: number(self.property(window, "_NET_WM_PID")?),
            window: window as usize,
            elevated: false,
            console: false,
            shell: kind != 0
                && (kind == self.atom("_NET_WM_WINDOW_TYPE_DESKTOP")?
                    || kind == self.atom("_NET_WM_WINDOW_TYPE_DOCK")?),
        }))
    }

    fn keyboard(&self) -> Result<Keyboard, XError> {
        let (min, max) = (self.conn.setup().min_keycode, self.conn.setup().max_keycode);
        let r = self.conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        Ok(Keyboard { min, per: r.keysyms_per_keycode.into(), syms: r.keysyms })
    }

    fn fake(&self, code: u8, down: bool) -> Result<(), XError> {
        let kind = if down { KEY_PRESS_EVENT } else { KEY_RELEASE_EVENT };
        self.conn.xtest_fake_input(kind, code, x11rb::CURRENT_TIME, self.root, 0, 0, 0)?;
        Ok(())
    }

    /// I3: waits up to a second for the shortcut keys to come up, then lets go
    /// of them, but never while a recording depends on them.
    fn release_modifiers(&self, k: &Keyboard) -> Result<(), PasteError> {
        self.let_go(k).map_err(failed)?.then_some(()).ok_or(PasteError::KeysInUse)
    }

    /// False if the keys are needed.
    fn let_go(&self, k: &Keyboard) -> Result<bool, XError> {
        let codes: Vec<u8> = k.codes().filter(|c| MODIFIERS.contains(&k.at(*c, 0))).collect();
        let end = Instant::now() + Duration::from_secs(1);
        loop {
            let bits = self.conn.query_keymap()?.reply()?.keys;
            let held: Vec<u8> =
                codes.iter().copied().filter(|c| bits[usize::from(c / 8)] >> (c % 8) & 1 != 0).collect();
            if held.is_empty() {
                return Ok(true);
            }
            if self.in_use.get().is_some_and(|k| k.load(SeqCst)) {
                return Ok(false);
            }
            if Instant::now() >= end {
                for c in held {
                    self.fake(c, false)?;
                }
                self.conn.sync()?;
                return Ok(true);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Presses `mods` + `sym` so that every app understands it, whatever
    /// layout is active: the key is looked up in the current layout, then in
    /// the other loaded ones, and at last put on an unused key for a moment.
    fn chord(&self, k: &Keyboard, mods: &[u32], sym: u32) -> Result<(), XError> {
        let device = xkb::ID::USE_CORE_KBD.into();
        let state = self.conn.xkb_get_state(device)?.reply()?;
        let group = usize::from(u8::from(state.group));
        // The core map has groups 1 and 2 in columns 0 and 2, 3 and 4 in 4 and 6.
        let here = k.find(sym, group * 2);
        let elsewhere = || (0..4).find_map(|g| k.find(sym, g * 2).map(|c| (g, c)));
        let mods: Vec<u8> = mods.iter().filter_map(|m| k.find(*m, 0)).collect();
        let press = |code: u8| -> Result<(), XError> {
            for m in &mods {
                self.fake(*m, true)?;
            }
            self.fake(code, true)?;
            self.fake(code, false)?;
            for m in mods.iter().rev() {
                self.fake(*m, false)?;
            }
            self.conn.sync()?;
            Ok(())
        };
        if let Some(code) = here {
            return press(code);
        }
        if let Some((g, code)) = elsewhere() {
            let lock = |g: usize| -> Result<(), XError> {
                let none = ModMask::from(0u16);
                self.conn.xkb_latch_lock_state(device, none, none, true, (g as u8).into(), none, false, 0)?;
                self.conn.sync()?;
                Ok(())
            };
            lock(g)?;
            press(code)?;
            std::thread::sleep(Duration::from_millis(40));
            return lock(group);
        }
        let code = k
            .codes()
            .find(|c| (0..k.per).all(|i| k.at(*c, i) == 0))
            .ok_or("no unused key for the shortcut")?;
        let row = vec![sym; k.per];
        self.conn.change_keyboard_mapping(1, code, k.per as u8, &row)?;
        self.conn.sync()?;
        std::thread::sleep(Duration::from_millis(80));
        press(code)?;
        std::thread::sleep(Duration::from_millis(80));
        self.conn.change_keyboard_mapping(1, code, k.per as u8, &vec![0; k.per])?;
        self.conn.sync()?;
        Ok(())
    }

    fn client_of(&self, window: usize) -> u32 {
        window as u32 & !self.conn.setup().resource_id_mask
    }

    fn try_paste(&self, text: &str, o: PasteOptions) -> Result<(), PasteError> {
        let k = self.keyboard().map_err(failed)?;
        self.release_modifiers(&k)?;
        let front = self.look().map_err(failed)?.filter(|f| !f.shell);
        let Some(front) = front else {
            return Err(PasteError::new(CopiedReason::NoTextField, "no window has the keyboard"));
        };
        let primary = o.keys == PasteKeys::ShiftInsert;
        if !self.clipboard.lend(text, primary) {
            return Err(failed("the clipboard is taken"));
        }
        // Saving the old clipboard took a moment, in which the keys may have
        // gone down again.
        self.release_modifiers(&k).inspect_err(|_| self.clipboard.return_now())?;
        let v = u32::from(b'v');
        let sent = match o.keys {
            PasteKeys::CtrlV | PasteKeys::ConsoleMenu => self.chord(&k, &[CTRL], v),
            PasteKeys::CtrlShiftV => self.chord(&k, &[CTRL, SHIFT], v),
            PasteKeys::ShiftInsert => self.chord(&k, &[SHIFT], INSERT),
        };
        let chord_at = Instant::now();
        sent.map_err(failed)?;
        let wait = Duration::from_millis(if o.remote { 6_000 } else { 2_500 });
        if !self.clipboard.wait_taken(self.client_of(front.window), wait) {
            self.clipboard.return_now();
            return Err(PasteError::new(CopiedReason::NoTextField, "nothing took the text"));
        }
        if o.enter {
            std::thread::sleep(Duration::from_millis(80));
            self.chord(&k, &[], ENTER).map_err(failed)?;
        }
        // I4: no sooner than 500 ms after the paste keys.
        let hold = Duration::from_millis(if o.remote { 2_000 } else { 500 });
        if o.restore {
            self.clipboard.return_in(hold.saturating_sub(chord_at.elapsed()).max(Duration::from_millis(250)));
        } else {
            self.clipboard.own(text);
        }
        Ok(())
    }
}

impl Desktop for X11Desktop {
    fn watch_keys(&self, in_use: KeysInUse) {
        let _ = self.in_use.set(in_use);
    }

    fn front(&self) -> Option<FrontApp> {
        self.look().inspect_err(|e| log::warn!("desktop: {e}")).ok().flatten()
    }

    fn field(&self, _patience: Duration) -> Option<Field> {
        // Whether the app takes the text is noticed when it asks for it.
        Some(Field::default())
    }

    fn paste(&self, text: &str, options: PasteOptions) -> Result<(), PasteError> {
        let _one = self.busy.lock();
        self.try_paste(text, options)
    }

    fn press_enter(&self) -> Result<(), PasteError> {
        let _one = self.busy.lock();
        let k = self.keyboard().map_err(failed)?;
        self.release_modifiers(&k)?;
        self.chord(&k, &[], ENTER).map_err(failed)
    }

    fn selection(&self, app: &FrontApp, terminal: bool) -> Result<String, PasteError> {
        let _one = self.busy.lock();
        if terminal {
            // Ctrl+C would stop the program in it. Terminals share what is
            // selected through the middle-click selection.
            let ours = self.client_of(self.clipboard.owner(true) as usize) == self.client_of(app.window);
            return Ok(if ours { self.clipboard.read(true).unwrap_or_default() } else { String::new() });
        }
        let k = self.keyboard().map_err(failed)?;
        self.release_modifiers(&k)?;
        if !self.clipboard.lend("", false) {
            return Err(failed("the clipboard is taken"));
        }
        self.chord(&k, &[CTRL], u32::from(b'c')).map_err(failed)?;
        let end = Instant::now() + Duration::from_millis(500);
        let mut text = String::new();
        while Instant::now() < end {
            if self.clipboard.owner(false) != self.clipboard.window() {
                text = self.clipboard.read(false).unwrap_or_default();
                // Take it back, so that the old content can be returned.
                self.clipboard.lend("", false);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.clipboard.return_now();
        Ok(text)
    }

    fn copy(&self, text: &str) -> Result<(), PasteError> {
        if self.clipboard.own(text) { Ok(()) } else { Err(failed("the clipboard is taken")) }
    }

    fn settle(&self) {
        self.clipboard.return_now();
    }
}
