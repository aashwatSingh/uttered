//! The X11 clipboard. Here the owner of the clipboard hands out its content on
//! request, so Uttered knows when an app has really taken the text.

use super::x11::XError;
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

x11rb::atom_manager! {
    pub Atoms: AtomsCookie {
        CLIPBOARD, TARGETS, MULTIPLE, TIMESTAMP, SAVE_TARGETS, INCR, ATOM, INTEGER,
        UTF8_STRING, STRING, TEXT, COMPOUND_TEXT,
        TEXT_PLAIN: b"text/plain", TEXT_PLAIN_UTF8: b"text/plain;charset=utf-8",
        SECRET: b"x-kde-passwordManagerHint",
        UTTERED_DATA, UTTERED_WAKE,
    }
}

/// How much of an old clipboard is kept, in bytes.
const KEEP_LIMIT: usize = 64 * 1024 * 1024;

/// What a selection offers: format, type and bytes.
type Offer = Vec<(Atom, Atom, Vec<u8>)>;

enum Command {
    /// Offer `text` for one paste. `primary` also takes the middle-click selection.
    Lend { text: String, primary: bool, reply: Sender<bool> },
    /// Give back what was there before, if nobody else has copied since.
    Return { reply: Sender<()> },
    ReturnAt(Instant),
    /// An ordinary copy.
    Own { text: String, reply: Sender<bool> },
    Read { primary: bool, reply: Sender<Option<String>> },
}

#[derive(Default)]
struct Taken {
    /// Set when a client asks for the text: its id.
    by: Option<(u32, Instant)>,
}

pub struct Clipboard {
    conn: Arc<RustConnection>,
    window: Window,
    atoms: Atoms,
    tx: Sender<Command>,
    taken: Arc<Mutex<Taken>>,
}

impl Clipboard {
    pub fn open() -> Result<Self, XError> {
        let (conn, screen) = RustConnection::connect(None)?;
        let atoms = Atoms::new(&conn)?.reply()?;
        let root = conn.setup().roots[screen].root;
        let window = conn.generate_id()?;
        conn.create_window(
            0,
            window,
            root,
            -10,
            -10,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?
        .check()?;
        let conn = Arc::new(conn);
        let taken = Arc::<Mutex<Taken>>::default();
        let (tx, rx) = mpsc::channel();
        let mut worker = Worker {
            conn: conn.clone(),
            window,
            atoms,
            rx,
            taken: taken.clone(),
            offers: HashMap::new(),
            before: None,
            return_at: None,
            sending: Vec::new(),
            waiting: VecDeque::new(),
        };
        std::thread::Builder::new().name("clipboard".into()).spawn(move || {
            if let Err(e) = worker.run() {
                log::error!("clipboard: {e}");
            }
        })?;
        Ok(Self { conn, window, atoms, tx, taken })
    }

    fn send(&self, c: Command) {
        let _ = self.tx.send(c);
        // Wake the worker, which waits for X events.
        let wake = ClientMessageEvent::new(32, self.window, self.atoms.UTTERED_WAKE, [0u32; 5]);
        let _ = self.conn.send_event(false, self.window, EventMask::NO_EVENT, wake);
        let _ = self.conn.flush();
    }

    pub fn lend(&self, text: &str, primary: bool) -> bool {
        let (reply, answer) = mpsc::channel();
        self.taken.lock().by = None;
        self.send(Command::Lend { text: text.into(), primary, reply });
        answer.recv_timeout(Duration::from_secs(3)).unwrap_or(false)
    }

    /// Waits until the app with the X client id `client` has taken the text.
    /// Another program, such as a clipboard manager, does not count.
    pub fn wait_taken(&self, client: u32, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        while Instant::now() < end {
            if self.taken.lock().by.is_some_and(|(by, _)| by == client) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    pub fn return_in(&self, delay: Duration) {
        self.send(Command::ReturnAt(Instant::now() + delay));
    }

    pub fn return_now(&self) {
        let (reply, answer) = mpsc::channel();
        self.send(Command::Return { reply });
        let _ = answer.recv_timeout(Duration::from_secs(1));
    }

    pub fn own(&self, text: &str) -> bool {
        let (reply, answer) = mpsc::channel();
        self.send(Command::Own { text: text.into(), reply });
        answer.recv_timeout(Duration::from_secs(1)).unwrap_or(false)
    }

    pub fn read(&self, primary: bool) -> Option<String> {
        let (reply, answer) = mpsc::channel();
        self.send(Command::Read { primary, reply });
        answer.recv_timeout(Duration::from_secs(2)).ok().flatten()
    }

    pub fn owner(&self, primary: bool) -> Window {
        let selection = if primary { AtomEnum::PRIMARY.into() } else { self.atoms.CLIPBOARD };
        self.conn.get_selection_owner(selection).ok().and_then(|c| c.reply().ok()).map_or(0, |r| r.owner)
    }

    pub fn window(&self) -> Window {
        self.window
    }
}

/// A large value on its way to another client, piece by piece.
struct Sending {
    to: Window,
    property: Atom,
    kind: Atom,
    data: Vec<u8>,
    at: usize,
}

struct Worker {
    conn: Arc<RustConnection>,
    window: Window,
    atoms: Atoms,
    rx: Receiver<Command>,
    taken: Arc<Mutex<Taken>>,
    /// What we offer, for each selection we own.
    offers: HashMap<Atom, Offer>,
    /// What was there before we lent something. `None` when nothing is lent.
    before: Option<Vec<(Atom, Offer)>>,
    return_at: Option<Instant>,
    sending: Vec<Sending>,
    /// Events that arrived while waiting for a particular one.
    waiting: VecDeque<Event>,
}

impl Worker {
    fn run(&mut self) -> Result<(), XError> {
        loop {
            while let Ok(c) = self.rx.try_recv() {
                self.command(c)?;
            }
            if self.return_at.is_some_and(|t| t <= Instant::now()) {
                self.give_back()?;
            }
            let event = match self.waiting.pop_front() {
                Some(e) => e,
                None if self.return_at.is_some() => match self.conn.poll_for_event()? {
                    Some(e) => e,
                    None => {
                        std::thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                },
                None => self.conn.wait_for_event()?,
            };
            self.event(event)?;
        }
    }

    fn primary() -> Atom {
        AtomEnum::PRIMARY.into()
    }

    fn command(&mut self, c: Command) -> Result<(), XError> {
        match c {
            Command::Lend { text, primary, reply } => {
                let mut selections = vec![self.atoms.CLIPBOARD];
                if primary {
                    selections.push(Self::primary());
                }
                // A second dictation before the first was given back must not
                // take our own text for the person's.
                let mut before = self.before.take().unwrap_or_default();
                for s in &selections {
                    if !before.iter().any(|(b, _)| b == s) {
                        let old = match self.offers.get(s) {
                            Some(ours) => ours.clone(),
                            None => self.fetch_all(*s)?,
                        };
                        before.push((*s, old));
                    }
                }
                self.before = Some(before);
                self.return_at = None;
                let mut ok = true;
                for s in selections {
                    let mut offer = self.text_offer(&text);
                    offer.push((self.atoms.SECRET, self.atoms.STRING, b"secret".to_vec()));
                    ok &= self.take(s, offer)?;
                }
                let _ = reply.send(ok);
            }
            Command::Return { reply } => {
                self.give_back()?;
                let _ = reply.send(());
            }
            Command::ReturnAt(t) => self.return_at = self.before.is_some().then_some(t),
            Command::Own { text, reply } => {
                self.before = None;
                self.return_at = None;
                let offer = self.text_offer(&text);
                let ok = self.take(self.atoms.CLIPBOARD, offer)?;
                let _ = reply.send(ok);
            }
            Command::Read { primary, reply } => {
                let s = if primary { Self::primary() } else { self.atoms.CLIPBOARD };
                let text = match self.offers.get(&s) {
                    Some(o) => o.first().map(|(_, _, d)| d.clone()),
                    None => match self.fetch(s, self.atoms.UTF8_STRING)? {
                        Some((_, data)) => Some(data),
                        None => self.fetch(s, self.atoms.STRING)?.map(|(_, d)| d),
                    },
                };
                let _ = reply.send(text.map(|t| String::from_utf8_lossy(&t).into_owned()));
            }
        }
        Ok(())
    }

    fn text_offer(&self, text: &str) -> Offer {
        let a = &self.atoms;
        let bytes = text.as_bytes().to_vec();
        vec![
            (a.UTF8_STRING, a.UTF8_STRING, bytes.clone()),
            (a.TEXT_PLAIN_UTF8, a.TEXT_PLAIN_UTF8, bytes.clone()),
            (a.TEXT_PLAIN, a.TEXT_PLAIN, bytes.clone()),
            (a.TEXT, a.UTF8_STRING, bytes.clone()),
            (a.STRING, a.STRING, text.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect()),
        ]
    }

    fn take(&mut self, selection: Atom, offer: Offer) -> Result<bool, XError> {
        self.conn.set_selection_owner(self.window, selection, x11rb::CURRENT_TIME)?;
        let ok = self.conn.get_selection_owner(selection)?.reply()?.owner == self.window;
        if ok {
            self.offers.insert(selection, offer);
        }
        Ok(ok)
    }

    /// Puts back what was there, unless something else was copied meanwhile (I5).
    fn give_back(&mut self) -> Result<(), XError> {
        self.return_at = None;
        for (selection, old) in self.before.take().unwrap_or_default() {
            if !self.offers.contains_key(&selection)
                || self.conn.get_selection_owner(selection)?.reply()?.owner != self.window
            {
                self.offers.remove(&selection);
                continue;
            }
            if old.is_empty() {
                self.offers.remove(&selection);
                self.conn.set_selection_owner(x11rb::NONE, selection, x11rb::CURRENT_TIME)?;
            } else {
                self.take(selection, old)?;
            }
        }
        self.conn.flush()?;
        Ok(())
    }

    /// Copies everything the current owner offers.
    fn fetch_all(&mut self, selection: Atom) -> Result<Offer, XError> {
        if self.conn.get_selection_owner(selection)?.reply()?.owner == x11rb::NONE {
            return Ok(vec![]);
        }
        let Some((_, targets)) = self.fetch(selection, self.atoms.TARGETS)? else { return Ok(vec![]) };
        let a = self.atoms;
        let skip = [a.TARGETS, a.MULTIPLE, a.TIMESTAMP, a.SAVE_TARGETS, a.INCR, a.COMPOUND_TEXT];
        let mut offer = Offer::new();
        let mut total = 0;
        let started = Instant::now();
        for target in targets.chunks_exact(4).map(|c| u32::from_ne_bytes(c.try_into().unwrap())) {
            if skip.contains(&target) || offer.iter().any(|(t, _, _)| *t == target) {
                continue;
            }
            if started.elapsed() > Duration::from_millis(1_500) || total > KEEP_LIMIT {
                log::warn!("clipboard: only part of the old content could be kept");
                break;
            }
            if let Some((kind, data)) = self.fetch(selection, target)? {
                total += data.len();
                offer.push((target, kind, data));
            }
        }
        Ok(offer)
    }

    /// Asks the owner for one format and waits up to 600 ms.
    fn fetch(&mut self, selection: Atom, target: Atom) -> Result<Option<(Atom, Vec<u8>)>, XError> {
        let property = self.atoms.UTTERED_DATA;
        self.conn.delete_property(self.window, property)?;
        self.conn.convert_selection(self.window, selection, target, property, x11rb::CURRENT_TIME)?;
        self.conn.flush()?;
        let window = self.window;
        let Some(Event::SelectionNotify(n)) = self.wait_for(|e| {
            matches!(e, Event::SelectionNotify(n) if n.requestor == window && n.target == target)
        })?
        else {
            return Ok(None);
        };
        if n.property == x11rb::NONE {
            return Ok(None);
        }
        let first = self.read_property(property)?;
        if first.0 != self.atoms.INCR {
            return Ok(Some(first));
        }
        // Large content comes in pieces until an empty one.
        let (mut kind, mut all) = (x11rb::NONE, Vec::new());
        loop {
            if self
                .wait_for(|e| {
                    matches!(e, Event::PropertyNotify(p)
                        if p.window == window && p.atom == property && p.state == Property::NEW_VALUE)
                })?
                .is_none()
            {
                return Ok(None);
            }
            let (k, piece) = self.read_property(property)?;
            if piece.is_empty() {
                return Ok(Some((kind, all)));
            }
            kind = k;
            all.extend(piece);
            if all.len() > KEEP_LIMIT {
                return Ok(None);
            }
        }
    }

    fn read_property(&self, property: Atom) -> Result<(Atom, Vec<u8>), XError> {
        let r = self
            .conn
            .get_property(true, self.window, property, AtomEnum::ANY, 0, u32::MAX / 4)?
            .reply()?;
        Ok((r.type_, r.value))
    }

    fn wait_for(&mut self, want: impl Fn(&Event) -> bool) -> Result<Option<Event>, XError> {
        let end = Instant::now() + Duration::from_millis(600);
        while Instant::now() < end {
            match self.conn.poll_for_event()? {
                Some(e) if want(&e) => return Ok(Some(e)),
                Some(e) => self.waiting.push_back(e),
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        Ok(None)
    }

    fn event(&mut self, e: Event) -> Result<(), XError> {
        match e {
            Event::SelectionRequest(r) => self.answer(r)?,
            Event::SelectionClear(c) => {
                self.offers.remove(&c.selection);
            }
            Event::PropertyNotify(p) if p.state == Property::DELETE => self.send_next(p.window, p.atom)?,
            _ => {}
        }
        Ok(())
    }

    fn answer(&mut self, r: SelectionRequestEvent) -> Result<(), XError> {
        let a = self.atoms;
        let property = if r.property == x11rb::NONE { r.target } else { r.property };
        let offer = self.offers.get(&r.selection).cloned().unwrap_or_default();
        let mut done = true;
        if r.target == a.TARGETS {
            let mut list = vec![a.TARGETS];
            list.extend(offer.iter().map(|o| o.0));
            self.conn.change_property32(PropMode::REPLACE, r.requestor, property, AtomEnum::ATOM, &list)?;
        } else if let Some((target, kind, data)) = offer.into_iter().find(|o| o.0 == r.target) {
            let room = self.conn.maximum_request_bytes().min(256 * 1024) - 256;
            if data.len() > room {
                self.conn.change_window_attributes(
                    r.requestor,
                    &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
                )?;
                self.conn.change_property32(PropMode::REPLACE, r.requestor, property, a.INCR, &[data.len() as u32])?;
                self.sending.push(Sending { to: r.requestor, property, kind, data, at: 0 });
            } else {
                self.conn.change_property8(PropMode::REPLACE, r.requestor, property, kind, &data)?;
            }
            if self.before.is_some() && target != a.SECRET {
                let client = r.requestor & !self.conn.setup().resource_id_mask;
                self.taken.lock().by = Some((client, Instant::now()));
            }
        } else {
            done = false;
        }
        let reply = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: r.time,
            requestor: r.requestor,
            selection: r.selection,
            target: r.target,
            property: if done { property } else { x11rb::NONE },
        };
        self.conn.send_event(false, r.requestor, EventMask::NO_EVENT, reply)?;
        self.conn.flush()?;
        Ok(())
    }

    fn send_next(&mut self, window: Window, property: Atom) -> Result<(), XError> {
        let Some(i) = self.sending.iter().position(|s| s.to == window && s.property == property) else {
            return Ok(());
        };
        let room = self.conn.maximum_request_bytes().min(256 * 1024) - 256;
        let s = &mut self.sending[i];
        let end = (s.at + room).min(s.data.len());
        self.conn.change_property8(PropMode::REPLACE, s.to, s.property, s.kind, &s.data[s.at..end])?;
        let last = s.at == end;
        s.at = end;
        if last {
            self.sending.remove(i);
        }
        self.conn.flush()?;
        Ok(())
    }
}
