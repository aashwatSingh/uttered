//! Keys on Linux, through X11.
//!
//! Raw XInput2 events show every key press whichever window has the keyboard.
//! They cannot be swallowed, so keys that must not reach apps (the Space of
//! `Ctrl+Meta+Space`, or Escape during a session) are also grabbed.

use super::matcher::{Input, Matcher, Out};
use super::{Bindings, Group, Held, Key, KeyNews, KeySink, ModKey, Shortcut};
use crate::linux::x11::{session_is_wayland, XError};
use crate::session::Slot;
use parking_lot::Mutex;
use std::sync::Arc;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xinput::{self, ConnectionExt as _, XIEventMask};
use x11rb::protocol::xproto::{self, ConnectionExt as _, GrabMode, ModMask};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::protocol::Event as X;
use x11rb::rust_connection::RustConnection;

const LOCKS: [u16; 4] = [0, 2, 16, 18]; // none, Caps Lock, Num Lock, both

struct Shared {
    conn: RustConnection,
    root: u32,
    matcher: Mutex<Matcher>,
    bindings: Mutex<Bindings>,
    map: Mutex<KeyMap>,
    grabs: Mutex<Vec<(u8, u16)>>,
    cancel_grabs: Mutex<Vec<(u8, u16)>>,
    sink: KeySink,
}

pub struct Keyboard {
    shared: Option<Arc<Shared>>,
}

impl Keyboard {
    pub fn start(bindings: Bindings, sink: KeySink) -> Self {
        if session_is_wayland() {
            sink(KeyNews::Unavailable(
                "Wayland does not let apps see shortcuts. Click the bar to dictate, or log in with an X11 session.".into(),
            ));
            return Self { shared: None };
        }
        match open(bindings, sink.clone()) {
            Ok(shared) => {
                let reader = shared.clone();
                std::thread::Builder::new()
                    .name("keys".into())
                    .spawn(move || {
                        if let Err(e) = read(&reader) {
                            log::error!("keys: the X connection ended: {e}");
                            (reader.sink)(KeyNews::Unavailable(
                                "Uttered lost the keyboard. Restart Uttered to use shortcuts again.".into(),
                            ));
                        }
                    })
                    .expect("the keys thread starts");
                Self { shared: Some(shared) }
            }
            Err(e) => {
                log::error!("keys: {e}");
                sink(KeyNews::Unavailable(
                    "Uttered could not listen for shortcuts. Click the bar to dictate.".into(),
                ));
                Self { shared: None }
            }
        }
    }

    pub fn set_bindings(&self, bindings: Bindings) {
        let Some(s) = &self.shared else { return };
        s.matcher.lock().set_bindings(&bindings, &mut |o| s.tell(o));
        *s.bindings.lock() = bindings;
        s.regrab();
    }

    pub fn set_session(&self, on: bool) {
        let Some(s) = &self.shared else { return };
        s.matcher.lock().set_session(on);
        s.grab_cancel(on);
    }

    pub fn set_capturing(&self, on: bool) {
        let Some(s) = &self.shared else { return };
        s.matcher.lock().set_capturing(on, &mut |o| s.tell(o));
        if on {
            s.release(&mut s.grabs.lock());
        } else {
            s.regrab();
        }
    }

    /// Whether the keys of `slot` are down right now, as the X server sees it.
    pub fn still_held(&self, slot: Slot) -> Option<bool> {
        let s = self.shared.as_ref()?;
        let shortcut = s.bindings.lock().get(slot)?;
        let bits = s.conn.query_keymap().ok()?.reply().ok()?.keys;
        let (mut held, mut key) = (Held::default(), shortcut.key.is_none());
        let map = s.map.lock();
        for code in 8..=255u8 {
            if bits[usize::from(code / 8)] >> (code % 8) & 1 == 0 {
                continue;
            }
            match map.get(code) {
                Some(Input::Mod(m)) => held.insert(m),
                Some(Input::Key(k)) => key |= shortcut.key == Some(k),
                _ => {}
            }
        }
        Some(key && shortcut.mods_held(held))
    }

    /// Another program owns this shortcut already.
    pub fn taken(&self, shortcut: &str) -> bool {
        let (Some(s), Ok(shortcut)) = (&self.shared, shortcut.parse::<Shortcut>()) else {
            return false;
        };
        if shortcut.key.is_none() || s.bindings.lock().list.iter().any(|(_, b)| *b == shortcut) {
            return false;
        }
        let mut grabs = Vec::new();
        let ok = s.grab(&shortcut, &mut grabs);
        s.release(&mut grabs);
        !ok
    }
}

fn open(bindings: Bindings, sink: KeySink) -> Result<Arc<Shared>, XError> {
    let (conn, screen) = RustConnection::connect(None)?;
    let root = conn.setup().roots[screen].root;
    conn.extension_information(xinput::X11_EXTENSION_NAME)?.ok_or("XInput is missing")?;
    // 2.1 or newer: raw events keep coming while another client holds a grab.
    let version = conn.xinput_xi_query_version(2, 2)?.reply()?;
    if (version.major_version, version.minor_version) < (2, 1) {
        return Err("XInput 2.1 is needed".into());
    }
    let mask = XIEventMask::RAW_KEY_PRESS | XIEventMask::RAW_KEY_RELEASE;
    conn.xinput_xi_select_events(
        root,
        &[xinput::EventMask { deviceid: xinput::Device::ALL_MASTER.into(), mask: vec![mask] }],
    )?
    .check()?;
    let map = KeyMap::load(&conn)?;
    let shared = Arc::new(Shared {
        conn,
        root,
        matcher: Mutex::new(Matcher::new(&bindings)),
        bindings: Mutex::new(bindings),
        map: Mutex::new(map),
        grabs: Mutex::default(),
        cancel_grabs: Mutex::default(),
        sink,
    });
    shared.regrab();
    Ok(shared)
}

fn read(s: &Shared) -> Result<(), XError> {
    loop {
        let (code, down) = match s.conn.wait_for_event()? {
            X::XinputRawKeyPress(e) => (e.detail as u8, true),
            X::XinputRawKeyRelease(e) => (e.detail as u8, false),
            X::MappingNotify(e) if e.request != xproto::Mapping::POINTER => {
                *s.map.lock() = KeyMap::load(&s.conn)?;
                continue;
            }
            _ => continue,
        };
        let Some(input) = s.map.lock().get(code) else { continue };
        let verdict = s.matcher.lock().input(input, code.into(), down, &mut |o| s.tell(o));
        if verdict.mask {
            s.mask();
        }
    }
}

impl Shared {
    fn tell(&self, out: Out) {
        match out {
            Out::Captured(shortcut) => (self.sink)(KeyNews::Captured(shortcut.to_string())),
            other => {
                if let Some(event) = other.event() {
                    (self.sink)(KeyNews::Session(event));
                }
            }
        }
    }

    /// Desktops open their menu when the Windows key goes down and up with
    /// nothing in between. An empty key press in between stops that.
    fn mask(&self) {
        let Some(code) = self.map.lock().unused else { return };
        let _ = self.conn.xtest_fake_input(xproto::KEY_PRESS_EVENT, code, 0, self.root, 0, 0, 0);
        let _ = self.conn.xtest_fake_input(xproto::KEY_RELEASE_EVENT, code, 0, self.root, 0, 0, 0);
        let _ = self.conn.flush();
    }

    fn regrab(&self) {
        let mut grabs = self.grabs.lock();
        self.release(&mut grabs);
        for (slot, shortcut) in self.bindings.lock().list.clone() {
            if slot != Slot::Cancel && shortcut.key.is_some() && !self.grab(&shortcut, &mut grabs) {
                log::warn!("keys: another program also uses the {slot:?} shortcut");
            }
        }
    }

    fn grab_cancel(&self, on: bool) {
        let mut grabs = self.cancel_grabs.lock();
        self.release(&mut grabs);
        if !on {
            return;
        }
        let Some(key) = self.bindings.lock().get(Slot::Cancel).and_then(|s| s.key) else { return };
        for code in self.map.lock().codes(key) {
            // With any modifiers: the hold keys may be down.
            let all = u16::from(ModMask::ANY);
            if self.grab_code(code, all) {
                grabs.push((code, all));
            } else {
                for lock in LOCKS {
                    if self.grab_code(code, lock) {
                        grabs.push((code, lock));
                    }
                }
            }
        }
    }

    /// Adds what it could grab to `grabs`; false if any part was refused.
    fn grab(&self, shortcut: &Shortcut, grabs: &mut Vec<(u8, u16)>) -> bool {
        let Some(key) = shortcut.key else { return true };
        let mut mods = 0;
        for (group, bit) in [(Group::Shift, 1), (Group::Ctrl, 4), (Group::Alt, 8), (Group::Meta, 64)] {
            if shortcut.uses(group) {
                mods |= bit;
            }
        }
        let mut ok = true;
        for code in self.map.lock().codes(key) {
            for lock in LOCKS {
                if self.grab_code(code, mods | lock) {
                    grabs.push((code, mods | lock));
                } else {
                    ok = false;
                }
            }
        }
        ok
    }

    fn grab_code(&self, code: u8, mods: u16) -> bool {
        self.conn
            .grab_key(false, self.root, mods.into(), code, GrabMode::ASYNC, GrabMode::ASYNC)
            .is_ok_and(|c| c.check().is_ok())
    }

    fn release(&self, grabs: &mut Vec<(u8, u16)>) {
        for (code, mods) in grabs.drain(..) {
            let _ = self.conn.ungrab_key(code, self.root, mods.into());
        }
        let _ = self.conn.flush();
    }
}

/// What each key code means on the current layout.
struct KeyMap {
    inputs: Vec<Option<Input>>,
    unused: Option<u8>,
}

impl KeyMap {
    fn load(conn: &RustConnection) -> Result<Self, XError> {
        let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
        let map = conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        let per = usize::from(map.keysyms_per_keycode);
        let mut inputs = vec![None; 256];
        let mut unused = None;
        for (i, syms) in map.keysyms.chunks(per).enumerate() {
            let code = min + i as u8;
            inputs[usize::from(code)] = meaning(code, syms);
            if syms.iter().all(|s| *s == 0) {
                unused = Some(code);
            }
        }
        Ok(Self { inputs, unused })
    }

    fn get(&self, code: u8) -> Option<Input> {
        self.inputs[usize::from(code)]
    }

    fn codes(&self, key: Key) -> Vec<u8> {
        (0..=255u8).filter(|c| self.get(*c) == Some(Input::Key(key))).collect()
    }
}

/// `None` for keys that must never matter: unmapped ones, volume and media.
fn meaning(code: u8, syms: &[u32]) -> Option<Input> {
    let first = *syms.iter().find(|s| **s != 0)?;
    let modifier = |group, right| Some(Input::Mod(ModKey { group, right }));
    match first {
        0xffe1 => return modifier(Group::Shift, false),
        0xffe2 => return modifier(Group::Shift, true),
        0xffe3 => return modifier(Group::Ctrl, false),
        0xffe4 => return modifier(Group::Ctrl, true),
        0xffe7 | 0xffe9 => return modifier(Group::Alt, false),
        0xffe8 | 0xffea | 0xfe03 => return modifier(Group::Alt, true),
        0xffeb => return modifier(Group::Meta, false),
        0xffec => return modifier(Group::Meta, true),
        // XF86 vendor keys: volume, media, brightness.
        0x1008_0000..=0x1008_ffff => return None,
        _ => {}
    }
    // The label on the key, then its place on the board for other scripts.
    let key = Key::from_keysym(first)
        .or_else(|| syms.get(1).and_then(|s| Key::from_keysym(*s)))
        .or_else(|| Key::from_linux(u16::from(code) - 8));
    Some(key.map_or(Input::Unknown, Input::Key))
}
