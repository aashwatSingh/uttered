//! Decides what a key press means. Runs inside the system's keyboard hook on
//! Windows, so it does no waiting, no locking and no input or output.

use super::{Bindings, Held, Key, ModKey, Shortcut};
use crate::model::Mode;
use crate::session::{Event, Slot};

/// What a physical key is to us.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Mod(ModKey),
    Key(Key),
    /// A key without a name here, such as one of an input method.
    Unknown,
}

/// What to tell the rest of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Out {
    Press(Slot),
    Release(Slot),
    Start(Mode),
    OtherKey,
    Captured(Shortcut),
}

impl Out {
    pub fn event(self) -> Option<Event> {
        Some(match self {
            Out::Press(s) => Event::Press(s),
            Out::Release(s) => Event::Release(s),
            Out::Start(m) => Event::Start(m),
            Out::OtherKey => Event::OtherKey,
            Out::Captured(_) => return None,
        })
    }
}

/// What the hook should do with the key event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Verdict {
    /// Keep it from reaching any app.
    pub swallow: bool,
    /// A shortcut used Alt or the Windows key: do something so that letting go
    /// of it does not open a menu.
    pub mask: bool,
}

#[derive(Debug, Clone, Copy)]
struct Down {
    code: u32,
    swallowed: bool,
    slot: Option<Slot>,
}

#[derive(Debug, Default)]
struct Capturing {
    /// The most keys that were down together, until something is let go.
    held: Held,
    /// Reported already; wait until every key is up.
    done: bool,
}

pub struct Matcher {
    bindings: Vec<(Slot, Shortcut)>,
    held: Held,
    down: Vec<Down>,
    /// Shortcuts made of modifiers only that are held right now.
    active: Vec<Slot>,
    /// A session is running: the cancel key is ours, and other keys matter.
    session: bool,
    capturing: Option<Capturing>,
    /// The Sticky Keys setting: modifiers are pressed one after another.
    sticky: bool,
    latched: Held,
    /// No other key since the last modifier went down.
    clean_tap: bool,
}

impl Matcher {
    pub fn new(bindings: &Bindings) -> Self {
        Self {
            bindings: bindings.list.clone(),
            held: Held::default(),
            down: Vec::with_capacity(16),
            active: Vec::with_capacity(5),
            session: false,
            capturing: None,
            sticky: false,
            latched: Held::default(),
            clean_tap: false,
        }
    }

    pub fn set_bindings(&mut self, bindings: &Bindings, out: &mut impl FnMut(Out)) {
        self.reset(out);
        self.bindings = bindings.list.clone();
    }

    pub fn set_session(&mut self, on: bool) {
        self.session = on;
    }

    pub fn set_sticky(&mut self, on: bool) {
        self.sticky = on;
        if !on {
            self.latched = Held::default();
        }
    }

    pub fn set_capturing(&mut self, on: bool, out: &mut impl FnMut(Out)) {
        self.reset(out);
        self.capturing = on.then(Capturing::default);
    }

    pub fn held(&self) -> Held {
        self.held
    }

    /// Forget every key: the desktop changed and key-ups may have been missed.
    pub fn reset(&mut self, out: &mut impl FnMut(Out)) {
        for down in std::mem::take(&mut self.down) {
            if let Some(slot) = down.slot {
                out(Out::Release(slot));
            }
        }
        for slot in std::mem::take(&mut self.active) {
            out(Out::Release(slot));
        }
        self.held = Held::default();
        self.latched = Held::default();
    }

    /// An app is in the middle of a key press, as far as we know.
    pub fn typing(&self) -> bool {
        self.down.iter().any(|d| !d.swallowed)
    }

    /// Drops keys that are up again although nobody told us: their key-up went
    /// to an elevated window or another desktop. The system does not know about
    /// the keys that we swallowed, so those stay; [`Matcher::reset`] is for them.
    pub fn drop_released(&mut self, is_down: impl Fn(u32) -> bool) {
        self.down.retain(|d| d.swallowed || is_down(d.code));
    }

    /// Corrects the modifiers with what the system says is really down.
    pub fn resync(&mut self, really: Held, out: &mut impl FnMut(Out)) {
        if really == self.held {
            return;
        }
        for key in self.held.keys() {
            if !really.contains(key) {
                self.held.remove(key);
            }
        }
        self.let_go(out);
        self.held = really;
    }

    /// Takes one key event. `code` tells physical keys apart.
    pub fn input(&mut self, input: Input, code: u32, down: bool, out: &mut impl FnMut(Out)) -> Verdict {
        match (input, down) {
            (Input::Mod(m), true) => self.mod_down(m, out),
            (Input::Mod(m), false) => self.mod_up(m, out),
            (Input::Key(k), true) => self.key_down(Some(k), code, out),
            (Input::Unknown, true) => self.key_down(None, code, out),
            (_, false) => self.key_up(code, out),
        }
    }

    fn mod_down(&mut self, m: ModKey, out: &mut impl FnMut(Out)) -> Verdict {
        if self.held.contains(m) {
            return Verdict::default(); // Auto-repeat.
        }
        self.held.insert(m);
        self.clean_tap = true;
        if let Some(c) = &mut self.capturing {
            c.held = c.held.union(self.held);
            return Verdict { swallow: false, mask: true };
        }
        // Keys typed before the modifiers belong to the app. Those we swallowed
        // are our own, and their key-up may have been lost.
        if self.typing() {
            return Verdict::default();
        }
        let all = self.held.union(self.latched);
        let hit = self
            .bindings
            .iter()
            .find(|(slot, s)| *slot != Slot::Cancel && s.only_mods() && s.mods_match(all))
            .copied();
        // The other Alt on top of the first is still the same shortcut.
        let Some((slot, _)) = hit.filter(|(slot, _)| !self.active.contains(slot)) else {
            return Verdict::default();
        };
        if self.latched.is_empty() {
            self.active.push(slot);
            out(Out::Press(slot));
        } else {
            self.latched = Held::default();
            self.clean_tap = false;
            self.toggle(slot, out);
        }
        Verdict { swallow: false, mask: self.opens_menus() }
    }

    /// With Sticky Keys nothing can be held, so a shortcut starts and stops.
    fn toggle(&mut self, slot: Slot, out: &mut impl FnMut(Out)) {
        match slot {
            Slot::Hold | Slot::HandsFree if self.session => out(Out::Press(Slot::HandsFree)),
            Slot::Hold | Slot::HandsFree => out(Out::Start(Mode::HandsFree)),
            Slot::Command if self.session => out(Out::Press(Slot::Command)),
            Slot::Command => out(Out::Start(Mode::Command)),
            _ => out(Out::Press(slot)),
        }
    }

    fn mod_up(&mut self, m: ModKey, out: &mut impl FnMut(Out)) -> Verdict {
        self.held.remove(m);
        if let Some(c) = &mut self.capturing {
            if !c.done && !c.held.is_empty() && self.down.is_empty() {
                c.done = true;
                out(Out::Captured(Shortcut::from_pressed(c.held, None)));
            }
            self.capture_reset();
            return Verdict::default();
        }
        if self.sticky && self.clean_tap {
            self.latched.insert(m);
        }
        self.let_go(out);
        Verdict::default()
    }

    /// Reports shortcuts whose keys are no longer all down.
    fn let_go(&mut self, out: &mut impl FnMut(Out)) {
        let (held, bindings) = (self.held, &self.bindings);
        let still = |slot: Slot| {
            bindings.iter().any(|(s, k)| *s == slot && k.mods_held(held))
        };
        self.active.retain(|slot| {
            let keep = still(*slot);
            if !keep {
                out(Out::Release(*slot));
            }
            keep
        });
        for down in &mut self.down {
            if let Some(slot) = down.slot.filter(|s| !still(*s)) {
                down.slot = None;
                out(Out::Release(slot));
            }
        }
    }

    fn key_down(&mut self, key: Option<Key>, code: u32, out: &mut impl FnMut(Out)) -> Verdict {
        if let Some(d) = self.down.iter().find(|d| d.code == code) {
            return Verdict { swallow: d.swallowed, mask: false }; // Auto-repeat.
        }
        // A key-up that was missed must not fill the list for ever.
        if self.down.len() >= 12 {
            if let Some(slot) = self.down.remove(0).slot {
                out(Out::Release(slot));
            }
        }
        self.clean_tap = false;
        if let Some(c) = &mut self.capturing {
            if let (Some(key), false) = (key, c.done) {
                c.done = true;
                out(Out::Captured(Shortcut::from_pressed(self.held, Some(key))));
            }
            self.down.push(Down { code, swallowed: true, slot: None });
            return Verdict { swallow: true, mask: self.opens_menus() };
        }
        let all = self.held.union(self.latched);
        self.latched = Held::default();
        let hit = key.and_then(|key| {
            self.bindings.iter().find(|(slot, s)| {
                s.key == Some(key)
                    && match slot {
                        // Works with the hold keys still down.
                        Slot::Cancel => self.session && s.mods_held(all),
                        _ => s.mods_match(all),
                    }
            })
        });
        match hit.copied() {
            Some((slot, _)) => {
                self.down.push(Down { code, swallowed: true, slot: Some(slot) });
                out(Out::Press(slot));
                Verdict { swallow: true, mask: self.opens_menus() }
            }
            None => {
                self.down.push(Down { code, swallowed: false, slot: None });
                if self.session || !self.active.is_empty() {
                    out(Out::OtherKey);
                }
                Verdict::default()
            }
        }
    }

    fn key_up(&mut self, code: u32, out: &mut impl FnMut(Out)) -> Verdict {
        let Some(at) = self.down.iter().position(|d| d.code == code) else {
            return Verdict::default();
        };
        let down = self.down.remove(at);
        if let Some(slot) = down.slot {
            out(Out::Release(slot));
        }
        if self.capturing.is_some() {
            self.capture_reset();
        }
        // The app sees a key's whole press or none of it.
        Verdict { swallow: down.swallowed, mask: false }
    }

    fn capture_reset(&mut self) {
        if self.held.is_empty() && self.down.is_empty() {
            self.capturing = Some(Capturing::default());
        }
    }

    fn opens_menus(&self) -> bool {
        self.held.has(super::Group::Meta) || self.held.has(super::Group::Alt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Group;
    use crate::model::Shortcuts;
    use proptest::prelude::*;

    const CTRL: ModKey = ModKey { group: Group::Ctrl, right: false };
    const META: ModKey = ModKey { group: Group::Meta, right: false };
    const ALT: ModKey = ModKey { group: Group::Alt, right: false };
    const ALT_R: ModKey = ModKey { group: Group::Alt, right: true };
    const SHIFT: ModKey = ModKey { group: Group::Shift, right: false };

    struct Board {
        m: Matcher,
        out: Vec<Out>,
    }

    impl Board {
        fn new() -> Self {
            Self::with(Shortcuts {
                hold: "Ctrl+Meta".into(),
                hands_free: "Ctrl+Meta+Space".into(),
                command: "Ctrl+Alt+Meta".into(),
                paste_last: "Alt+Shift+V".into(),
                cancel: "Escape".into(),
            })
        }
        fn with(s: Shortcuts) -> Self {
            Self { m: Matcher::new(&Bindings::new(&s)), out: vec![] }
        }
        fn m(&mut self, key: ModKey, down: bool) -> Verdict {
            let out = &mut self.out;
            self.m.input(Input::Mod(key), 0, down, &mut |o| out.push(o))
        }
        fn k(&mut self, name: &str, down: bool) -> Verdict {
            let key = Key::from_name(name).unwrap();
            let out = &mut self.out;
            self.m.input(Input::Key(key), key.vk().into(), down, &mut |o| out.push(o))
        }
        fn take(&mut self) -> Vec<Out> {
            std::mem::take(&mut self.out)
        }
    }

    #[test]
    fn hold_fires_on_the_last_modifier_and_ends_on_the_first_release() {
        let mut b = Board::new();
        assert_eq!(b.m(CTRL, true), Verdict::default());
        assert_eq!(b.m(META, true), Verdict { swallow: false, mask: true });
        assert_eq!(b.take(), [Out::Press(Slot::Hold)]);
        b.m(META, true);
        b.m(CTRL, true);
        assert_eq!(b.take(), [], "auto-repeat");
        b.m(META, false);
        assert_eq!(b.take(), [Out::Release(Slot::Hold)]);
        b.m(CTRL, false);
        assert_eq!(b.take(), []);
    }

    #[test]
    fn space_is_swallowed_with_its_release_even_if_the_modifiers_go_first() {
        let mut b = Board::new();
        b.m(CTRL, true);
        b.m(META, true);
        assert!(b.k("Space", true).swallow);
        assert!(b.k("Space", true).swallow, "repeat");
        assert_eq!(b.take(), [Out::Press(Slot::Hold), Out::Press(Slot::HandsFree)]);
        b.m(META, false);
        b.m(CTRL, false);
        assert!(b.k("Space", false).swallow);
        assert_eq!(b.take(), [Out::Release(Slot::Hold), Out::Release(Slot::HandsFree)]);
        assert!(!b.k("Space", true).swallow, "plain Space types a space");
        assert!(!b.k("Space", false).swallow);
    }

    #[test]
    fn letting_go_of_alt_does_not_press_hold() {
        let mut b = Board::new();
        b.m(CTRL, true);
        b.m(ALT, true);
        b.m(META, true);
        assert_eq!(b.take(), [Out::Press(Slot::Command)]);
        b.m(ALT, false);
        assert_eq!(b.take(), [Out::Release(Slot::Command)]);
        b.m(META, false);
        b.m(CTRL, false);
        assert_eq!(b.take(), []);
    }

    #[test]
    fn other_windows_shortcuts_pass_through_and_are_reported() {
        for key in ["ArrowLeft", "ArrowRight", "D", "F4", "Enter"] {
            let mut b = Board::new();
            b.m(CTRL, true);
            b.m(META, true);
            assert!(!b.k(key, true).swallow, "{key}");
            assert!(!b.k(key, false).swallow, "{key}");
            assert_eq!(b.take(), [Out::Press(Slot::Hold), Out::OtherKey], "{key}");
        }
    }

    #[test]
    fn escape_is_ours_only_during_a_session() {
        let mut b = Board::new();
        assert!(!b.k("Escape", true).swallow);
        assert!(!b.k("Escape", false).swallow);
        assert_eq!(b.take(), []);
        b.m.set_session(true);
        b.m(CTRL, true);
        b.m(META, true);
        assert!(b.k("Escape", true).swallow, "also with the hold keys down");
        b.m.set_session(false);
        assert!(b.k("Escape", false).swallow, "its release belongs to the same press");
        assert_eq!(
            b.take(),
            [Out::Press(Slot::Hold), Out::Press(Slot::Cancel), Out::Release(Slot::Cancel)]
        );
    }

    #[test]
    fn typing_is_never_reported_outside_a_session() {
        let mut b = Board::new();
        for k in ["H", "I", "Space", "Enter"] {
            assert_eq!(b.k(k, true), Verdict::default());
            b.k(k, false);
        }
        b.m(SHIFT, true);
        b.k("A", true);
        assert_eq!(b.take(), []);
    }

    #[test]
    fn modifiers_added_while_typing_do_not_start_a_session() {
        let mut b = Board::new();
        b.k("A", true);
        b.m(CTRL, true);
        b.m(META, true);
        assert_eq!(b.take(), []);
    }

    #[test]
    fn extra_modifiers_do_not_match() {
        let mut b = Board::new();
        b.m(SHIFT, true);
        b.m(CTRL, true);
        b.m(META, true);
        assert_eq!(b.take(), []);
        assert!(!b.k("Space", true).swallow);
    }

    #[test]
    fn right_alt_alone_is_not_left_alt() {
        let mut b = Board::with(Shortcuts { hold: "AltRight".into(), ..Shortcuts::default() });
        b.m(ALT, true);
        b.m(ALT, false);
        assert_eq!(b.take(), []);
        b.m(ALT_R, true);
        b.m(ALT_R, false);
        assert_eq!(b.take(), [Out::Press(Slot::Hold), Out::Release(Slot::Hold)]);
    }

    #[test]
    fn a_key_as_the_hold_shortcut_is_swallowed() {
        let mut b = Board::with(Shortcuts { hold: "F8".into(), ..Shortcuts::default() });
        assert!(b.k("F8", true).swallow);
        assert!(b.k("F8", true).swallow);
        assert!(b.k("F8", false).swallow);
        assert_eq!(b.take(), [Out::Press(Slot::Hold), Out::Release(Slot::Hold)]);
    }

    #[test]
    fn capture_reports_the_whole_chord_once_and_starts_nothing() {
        let mut b = Board::new();
        b.m.set_capturing(true, &mut |_| {});
        b.m(CTRL, true);
        b.m(META, true);
        b.m(META, false);
        b.m(CTRL, false);
        assert_eq!(b.take(), [Out::Captured("Ctrl+Meta".parse().unwrap())]);
        b.m(CTRL, true);
        assert!(b.k("K", true).swallow);
        b.k("K", false);
        b.m(CTRL, false);
        assert_eq!(b.take(), [Out::Captured("Ctrl+K".parse().unwrap())]);
        b.m(ALT_R, true);
        b.m(ALT_R, false);
        assert_eq!(b.take(), [Out::Captured("AltRight".parse().unwrap())]);
        b.m.set_capturing(false, &mut |_| {});
        b.m(CTRL, true);
        b.m(META, true);
        assert_eq!(b.take(), [Out::Press(Slot::Hold)]);
    }

    #[test]
    fn a_missed_key_up_is_corrected() {
        let mut b = Board::new();
        b.m(CTRL, true);
        b.m(META, true);
        b.take();
        let mut out = vec![];
        b.m.resync(Held::default(), &mut |o| out.push(o));
        assert_eq!(out, [Out::Release(Slot::Hold)]);
        b.m(CTRL, true);
        b.m(META, true);
        assert_eq!(b.take(), [Out::Press(Slot::Hold)]);
    }

    #[test]
    fn a_swallowed_key_whose_release_was_lost_does_not_block_the_shortcut() {
        let mut b = Board::new();
        b.m(CTRL, true);
        b.m(META, true);
        b.k("Space", true);
        // The administrator prompt takes the keyboard; Space comes up there.
        b.m(META, false);
        b.m(CTRL, false);
        b.take();
        b.m(CTRL, true);
        b.m(META, true);
        assert_eq!(b.take(), [Out::Press(Slot::Hold)]);
    }

    #[test]
    fn making_room_for_new_keys_still_reports_the_release() {
        let mut b = Board::with(Shortcuts { hold: "F8".into(), ..Shortcuts::default() });
        b.k("F8", true);
        for k in ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L"] {
            b.k(k, true);
        }
        let out = b.take();
        assert!(out.contains(&Out::Release(Slot::Hold)), "{out:?}");
    }

    #[test]
    fn sticky_keys_make_the_shortcut_a_switch() {
        let mut b = Board::new();
        b.m.set_sticky(true);
        for k in [CTRL, META] {
            b.m(k, true);
            b.m(k, false);
        }
        assert_eq!(b.take(), [Out::Start(Mode::HandsFree)]);
        b.m.set_session(true);
        for k in [CTRL, META] {
            b.m(k, true);
            b.m(k, false);
        }
        assert_eq!(b.take(), [Out::Press(Slot::HandsFree)]);
        // A sticky Shift followed by a letter is typing.
        b.m.set_session(false);
        b.m(SHIFT, true);
        b.m(SHIFT, false);
        assert!(!b.k("A", true).swallow);
        b.k("A", false);
        assert_eq!(b.take(), []);
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 2_000, ..Default::default() })]

        /// Whatever is pressed, and whichever key-ups are lost: every press is
        /// released in the end, an app never sees half of a key press, and the
        /// shortcut still works afterwards.
        #[test]
        fn presses_and_releases_pair_up(
            steps in prop::collection::vec((0usize..10, 0u8..5), 0..80),
            session in any::<bool>(),
        ) {
            let mods = [CTRL, META, ALT, ALT_R, SHIFT];
            let names = ["Space", "V", "Escape", "ArrowLeft", "A"];
            let code = |i: usize| u32::from(Key::from_name(names[i - 5]).unwrap().vk());
            let mut b = Board::new();
            b.m.set_session(session);
            // What the person really holds, and what we did with each key.
            let mut real = [false; 10];
            let mut seen = [None::<bool>; 10];
            let last = (0..10).map(|i| (i, 0));
            for (i, act) in steps.into_iter().chain(last) {
                let down = act >= 2;
                let lost = act == 1;
                if !down && !real[i] {
                    continue;
                }
                real[i] = down;
                if lost {
                    // What the hook does about it: ask the system, and start
                    // over if it cannot know.
                    let mut held = Held::default();
                    for (m, _) in mods.iter().zip(real).filter(|(_, d)| *d) {
                        held.insert(*m);
                    }
                    let still = |c: u32| (5..10).any(|k| real[k] && code(k) == c);
                    let ours = seen[i] == Some(true);
                    let out = &mut b.out;
                    if ours {
                        b.m.reset(&mut |o| out.push(o));
                    } else {
                        b.m.resync(held, &mut |o| out.push(o));
                        b.m.drop_released(still);
                    }
                    seen[i] = None;
                    if ours {
                        seen = [None; 10];
                    }
                } else if i < 5 {
                    b.m(mods[i], down);
                } else {
                    let v = b.k(names[i - 5], down);
                    if let Some(swallowed) = seen[i] {
                        prop_assert_eq!(v.swallow, swallowed, "split press of {}", names[i - 5]);
                    }
                    seen[i] = down.then_some(v.swallow);
                }
            }
            let all = b.take();
            for slot in [Slot::Hold, Slot::HandsFree, Slot::Command, Slot::PasteLast, Slot::Cancel] {
                let mut open = false;
                for o in &all {
                    if *o == Out::Press(slot) { prop_assert!(!open); open = true; }
                    if *o == Out::Release(slot) { prop_assert!(open); open = false; }
                }
                prop_assert!(!open, "{:?} left pressed", slot);
            }
            b.m(CTRL, true);
            b.m(META, true);
            prop_assert_eq!(b.take(), [Out::Press(Slot::Hold)], "the shortcut is dead");
        }
    }
}
