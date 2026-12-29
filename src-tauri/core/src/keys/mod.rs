//! Global shortcuts: what they look like ([`Shortcut`]), when they fire
//! ([`matcher`]), and where key presses come from (one module per system).

pub mod matcher;
mod table;

#[cfg(target_os = "windows")]
pub mod windows;
#[cfg(target_os = "windows")]
use self::windows as backend;
#[cfg(target_os = "linux")]
#[path = "x11.rs"]
mod backend;
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
#[path = "none.rs"]
mod backend;

pub use backend::Keyboard;
pub use matcher::{Input, Matcher};
pub use table::Key;

use crate::model::{ShortcutCheck, Shortcuts};
use crate::session::{Event, Slot};
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

/// What the keyboard tells the rest of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyNews {
    Session(Event),
    /// A shortcut was pressed while the settings page was listening for one.
    Captured(String),
    /// The person has unlocked the screen or woken the computer.
    Back,
    /// The system will not let us see keys, and why.
    Unavailable(String),
}

pub type KeySink = Arc<dyn Fn(KeyNews) + Send + Sync>;

/// Modifier groups in the order the contract writes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Group {
    Fn,
    Ctrl,
    Alt,
    Shift,
    Meta,
}

pub const GROUPS: [Group; 5] = [Group::Fn, Group::Ctrl, Group::Alt, Group::Shift, Group::Meta];

impl Group {
    const fn name(self) -> &'static str {
        match self {
            Group::Fn => "Fn",
            Group::Ctrl => "Ctrl",
            Group::Alt => "Alt",
            Group::Shift => "Shift",
            Group::Meta => "Meta",
        }
    }
}

/// One physical modifier key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ModKey {
    pub group: Group,
    pub right: bool,
}

/// The modifier keys that are down: two bits for each group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Held(u16);

impl Held {
    const fn bit(key: ModKey) -> u16 {
        1 << (key.group as u16 * 2 + key.right as u16)
    }
    pub fn insert(&mut self, key: ModKey) {
        self.0 |= Self::bit(key);
    }
    pub fn remove(&mut self, key: ModKey) {
        self.0 &= !Self::bit(key);
    }
    pub fn contains(self, key: ModKey) -> bool {
        self.0 & Self::bit(key) != 0
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    /// (left, right)
    fn sides(self, group: Group) -> (bool, bool) {
        let shift = group as u16 * 2;
        (self.0 >> shift & 1 != 0, self.0 >> shift & 2 != 0)
    }
    pub fn has(self, group: Group) -> bool {
        self.sides(group) != (false, false)
    }
    pub fn keys(self) -> impl Iterator<Item = ModKey> {
        GROUPS
            .into_iter()
            .flat_map(|group| [false, true].map(|right| ModKey { group, right }))
            .filter(move |k| self.contains(*k))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
enum Need {
    #[default]
    No,
    Either,
    Left,
    Right,
}

/// A shortcut such as `Ctrl+Meta+Space`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Shortcut {
    needs: [Need; 5],
    pub key: Option<Key>,
}

impl Shortcut {
    /// Exactly these modifiers are down and no others.
    pub fn mods_match(&self, held: Held) -> bool {
        GROUPS.iter().all(|g| match (self.needs[*g as usize], held.sides(*g)) {
            (Need::No, (l, r)) => !l && !r,
            (Need::Either, (l, r)) => l || r,
            (Need::Left, (l, r)) => l && !r,
            (Need::Right, (l, r)) => r && !l,
        })
    }

    /// At least these modifiers are down.
    pub fn mods_held(&self, held: Held) -> bool {
        GROUPS.iter().all(|g| match (self.needs[*g as usize], held.sides(*g)) {
            (Need::No, _) => true,
            (Need::Either, (l, r)) => l || r,
            (Need::Left, (l, _)) => l,
            (Need::Right, (_, r)) => r,
        })
    }

    pub fn uses(&self, group: Group) -> bool {
        self.needs[group as usize] != Need::No
    }

    pub fn group_count(&self) -> usize {
        self.needs.iter().filter(|n| **n != Need::No).count()
    }

    pub fn only_mods(&self) -> bool {
        self.key.is_none()
    }

    /// Pressing `other` passes through `self` on the way.
    fn is_prefix_of(&self, other: &Shortcut) -> bool {
        self.only_mods()
            && self != other
            && GROUPS.iter().all(|g| {
                let (a, b) = (self.needs[*g as usize], other.needs[*g as usize]);
                a == Need::No || a == b || (b != Need::No && (a == Need::Either || b == Need::Either))
            })
            && (other.key.is_some() || other.group_count() > self.group_count())
    }

    /// Builds the shortcut for keys that were pressed in capture mode.
    pub fn from_pressed(held: Held, key: Option<Key>) -> Self {
        let mut needs = [Need::No; 5];
        for g in GROUPS {
            if held.has(g) {
                needs[g as usize] = Need::Either;
            }
        }
        let mut s = Self { needs, key };
        // A single modifier on its own is only useful on the right-hand side,
        // so keep which one it was.
        if s.only_mods() && s.group_count() == 1 {
            for g in GROUPS {
                if held.sides(g) == (false, true) {
                    s.needs[g as usize] = Need::Right;
                }
            }
        }
        s
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for g in GROUPS {
            let side = match self.needs[g as usize] {
                Need::No => continue,
                Need::Either => "",
                Need::Left => "Left",
                Need::Right => "Right",
            };
            if !std::mem::take(&mut first) {
                f.write_str("+")?;
            }
            write!(f, "{}{side}", g.name())?;
        }
        if let Some(key) = self.key {
            if !first {
                f.write_str("+")?;
            }
            f.write_str(key.name())?;
        }
        Ok(())
    }
}

impl FromStr for Shortcut {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let mut out = Shortcut::default();
        for part in s.split('+').map(str::trim) {
            if part.is_empty() {
                return Err("Press at least one key.".into());
            }
            if let Some((group, need)) = parse_modifier(part) {
                if out.needs[group as usize] != Need::No {
                    return Err(format!("{part} is in there twice."));
                }
                out.needs[group as usize] = need;
            } else if let Some(key) = Key::from_name(part) {
                if out.key.replace(key).is_some() {
                    return Err("Use one key plus Ctrl, Alt, Shift or the Windows key.".into());
                }
            } else {
                return Err(format!("Uttered does not know the key \"{part}\"."));
            }
        }
        Ok(out)
    }
}

fn parse_modifier(part: &str) -> Option<(Group, Need)> {
    let lower = part.to_ascii_lowercase();
    let (stem, need) = if let Some(s) = lower.strip_suffix("left") {
        (s, Need::Left)
    } else if let Some(s) = lower.strip_suffix("right") {
        (s, Need::Right)
    } else {
        (lower.as_str(), Need::Either)
    };
    let group = match stem {
        "fn" => Group::Fn,
        "ctrl" | "control" => Group::Ctrl,
        "alt" | "option" => Group::Alt,
        "shift" => Group::Shift,
        "meta" | "win" | "super" | "cmd" => Group::Meta,
        _ => return None,
    };
    if group == Group::Fn && need != Need::Either {
        return None;
    }
    Some((group, need))
}

/// The shortcuts in use, parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bindings {
    pub list: Vec<(Slot, Shortcut)>,
}

pub const SLOTS: [(Slot, &str); 5] = [
    (Slot::Hold, "hold"),
    (Slot::HandsFree, "handsFree"),
    (Slot::Command, "command"),
    (Slot::PasteLast, "pasteLast"),
    (Slot::Cancel, "cancel"),
];

pub fn slot_text<'a>(s: &'a Shortcuts, slot: Slot) -> &'a str {
    match slot {
        Slot::Hold => &s.hold,
        Slot::HandsFree => &s.hands_free,
        Slot::Command => &s.command,
        Slot::PasteLast => &s.paste_last,
        Slot::Cancel => &s.cancel,
    }
}

pub fn slot_text_mut<'a>(s: &'a mut Shortcuts, slot: Slot) -> &'a mut String {
    match slot {
        Slot::Hold => &mut s.hold,
        Slot::HandsFree => &mut s.hands_free,
        Slot::Command => &mut s.command,
        Slot::PasteLast => &mut s.paste_last,
        Slot::Cancel => &mut s.cancel,
    }
}

fn slot_label(slot: Slot) -> &'static str {
    match slot {
        Slot::Hold => "hold to talk",
        Slot::HandsFree => "hands-free",
        Slot::Command => "command mode",
        Slot::PasteLast => "paste last",
        Slot::Cancel => "cancel",
    }
}

impl Bindings {
    /// Bad ones are left out; [`crate::settings`] has already replaced them.
    pub fn new(shortcuts: &Shortcuts) -> Self {
        let list = SLOTS
            .iter()
            .filter_map(|(slot, _)| Some((*slot, slot_text(shortcuts, *slot).parse().ok()?)))
            .collect();
        Self { list }
    }

    pub fn get(&self, slot: Slot) -> Option<Shortcut> {
        self.list.iter().find(|(s, _)| *s == slot).map(|(_, k)| *k)
    }
}

/// Checks a shortcut the person wants for `slot` against the rules and against
/// the other slots.
pub fn validate(text: &str, slot: &str, current: &Shortcuts) -> ShortcutCheck {
    let no = |message: String| ShortcutCheck { ok: false, message: Some(message) };
    let Some((slot, _)) = SLOTS.iter().find(|(_, name)| *name == slot).copied() else {
        return no("Unknown shortcut.".into());
    };
    let shortcut: Shortcut = match text.parse() {
        Ok(s) => s,
        Err(e) => return no(e),
    };
    if let Err(e) = check(&shortcut, slot) {
        return no(e);
    }
    for (other, _) in SLOTS.iter().filter(|(o, _)| *o != slot) {
        let Ok(theirs) = slot_text(current, *other).parse::<Shortcut>() else { continue };
        let label = slot_label(*other);
        if theirs == shortcut {
            return no(format!("This is already the shortcut for {label}. Choose another."));
        }
        // Hold may be the start of the others: the session changes mode then.
        if (*other != Slot::Hold && theirs.is_prefix_of(&shortcut))
            || (slot != Slot::Hold && shortcut.is_prefix_of(&theirs))
        {
            return no(format!(
                "Pressing one of these would also set off {label}. Choose keys that do not overlap."
            ));
        }
    }
    let hint = (shortcut.only_mods()
        && shortcut.group_count() == 2
        && shortcut.uses(Group::Shift)
        && (shortcut.uses(Group::Alt) || shortcut.uses(Group::Ctrl)))
    .then(|| "Windows can use these keys to switch the keyboard language.".to_string());
    ShortcutCheck { ok: true, message: hint }
}

fn check(s: &Shortcut, slot: Slot) -> Result<(), String> {
    if s.uses(Group::Fn) && !cfg!(target_os = "macos") {
        return Err("The Fn key is handled by the keyboard itself, so apps cannot see it. Choose another key.".into());
    }
    let strong = s.uses(Group::Ctrl) || s.uses(Group::Alt) || s.uses(Group::Meta) || s.uses(Group::Fn);
    let Some(key) = s.key else {
        if slot == Slot::Cancel {
            return Err("Cancel needs a key, such as Escape.".into());
        }
        if s.group_count() == 0 {
            return Err("Press at least one key.".into());
        }
        if s.group_count() == 1 && !s.uses(Group::Fn) {
            let right = s.needs.contains(&Need::Right) && !s.uses(Group::Shift);
            if !right {
                return Err("One of these alone would get in the way of normal typing. Add another key, or use the one on the right side.".into());
            }
        }
        return Ok(());
    };
    if key.name() == "Escape" && !strong && slot != Slot::Cancel {
        return Err("Escape is needed to cancel. Choose another key.".into());
    }
    if !strong && !key.stands_alone() && !(slot == Slot::Cancel && key.name() == "Escape") {
        return Err(format!(
            "{} alone is needed for typing. Add Ctrl, Alt or the Windows key.",
            key.name()
        ));
    }
    const TAKEN: &[&str] = &[
        "Ctrl+A", "Ctrl+C", "Ctrl+F", "Ctrl+S", "Ctrl+V", "Ctrl+X", "Ctrl+Y", "Ctrl+Z", "Ctrl+Enter",
        "Ctrl+Backspace", "Ctrl+Shift+V", "Ctrl+Alt+Delete", "Alt+F4", "Alt+Tab", "Alt+Escape",
        "Ctrl+Escape", "Ctrl+Shift+Escape", "Meta+L", "Meta+Tab",
    ];
    let text = s.to_string();
    if TAKEN.contains(&text.as_str()) {
        return Err(format!("{text} already does something in most apps. Choose another."));
    }
    Ok(())
}

/// Replaces shortcuts that cannot work with their defaults, one by one.
pub fn repair(shortcuts: &mut Shortcuts) {
    let defaults = Shortcuts::default();
    for (slot, _) in SLOTS {
        let fixed = match slot_text(shortcuts, slot).parse::<Shortcut>() {
            Ok(s) if check(&s, slot).is_ok() => s.to_string(),
            _ => slot_text(&defaults, slot).to_string(),
        };
        *slot_text_mut(shortcuts, slot) = fixed;
    }
    let clash = SLOTS.iter().any(|(slot, name)| {
        !validate(slot_text(shortcuts, *slot), name, shortcuts).ok
    });
    if clash {
        *shortcuts = defaults;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Shortcut {
        s.parse().unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    #[test]
    fn text_goes_both_ways_in_the_contract_order() {
        for s in [
            "Ctrl+Meta", "Ctrl+Meta+Space", "Ctrl+Alt+Meta", "Alt+Shift+V", "Escape", "Fn+Space",
            "AltRight", "Ctrl+Shift+F13", "Ctrl+ArrowLeft", "CtrlLeft+Numpad0", "Ctrl+Backquote",
        ] {
            assert_eq!(parse(s).to_string(), s);
        }
        assert_eq!(parse("space + win+control").to_string(), "Ctrl+Meta+Space");
    }

    #[test]
    fn bad_text_is_refused() {
        for s in ["", "+", "Ctrl+", "Ctrl+Ctrl", "A+B", "Hyper+A", "FnRight", "Ctrl+CtrlRight"] {
            assert!(s.parse::<Shortcut>().is_err(), "{s:?}");
        }
    }

    #[test]
    fn defaults_are_valid_for_their_slots() {
        let d = Shortcuts::default();
        for (slot, name) in SLOTS {
            let check = validate(slot_text(&d, slot), name, &d);
            assert!(check.ok, "{name}: {:?}", check.message);
        }
    }

    #[test]
    fn typing_keys_and_common_shortcuts_are_refused_with_a_reason() {
        let d = Shortcuts::default();
        for bad in ["A", "Shift+A", "Space", "Enter", "Ctrl+V", "Ctrl+C", "Alt+F4", "Ctrl", "ShiftRight", "Fn", "Escape", "Meta+L"] {
            let c = validate(bad, "hold", &d);
            assert!(!c.ok, "{bad} should be refused");
            assert!(c.message.is_some_and(|m| m.ends_with('.')));
        }
        for good in ["F8", "AltRight", "CtrlRight", "Ctrl+Alt", "Meta+Space", "Pause", "Ctrl+Shift+D"] {
            let c = validate(good, "hold", &d);
            assert!(c.ok, "{good}: {:?}", c.message);
        }
        assert!(validate("Escape", "cancel", &d).ok);
        assert!(!validate("Ctrl+Alt", "cancel", &d).ok);
    }

    #[test]
    fn duplicates_and_harmful_overlaps_are_refused() {
        let d = Shortcuts::default();
        assert!(!validate(&d.hold, "command", &d).ok, "same as hold");
        // Hands-free on Ctrl+Alt would fire on the way to command (Ctrl+Alt+Meta).
        assert!(!validate("Ctrl+Alt", "handsFree", &d).ok);
        // Hold may be the start of the others.
        assert!(validate("Ctrl+Meta", "hold", &d).ok);
    }

    #[test]
    fn repair_keeps_what_works() {
        let mut s = Shortcuts { hold: "F8".into(), command: "nonsense".into(), ..Shortcuts::default() };
        repair(&mut s);
        assert_eq!(s.hold, "F8");
        assert_eq!(s.command, Shortcuts::default().command);
        let mut clash = Shortcuts { hold: "F8".into(), command: "F8".into(), ..Shortcuts::default() };
        repair(&mut clash);
        assert_eq!(clash, Shortcuts::default());
    }
}
