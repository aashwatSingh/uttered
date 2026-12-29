//! Every key a shortcut can use: contract name, Windows virtual key, X11 keysym
//! and Linux key code (the position on a US keyboard).

/// A key that is not a modifier.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key(u8);

struct Row(&'static str, u16, u32, u16);

#[rustfmt::skip]
const ROWS: &[Row] = &[
    Row("A",0x41,0x61,30), Row("B",0x42,0x62,48), Row("C",0x43,0x63,46), Row("D",0x44,0x64,32),
    Row("E",0x45,0x65,18), Row("F",0x46,0x66,33), Row("G",0x47,0x67,34), Row("H",0x48,0x68,35),
    Row("I",0x49,0x69,23), Row("J",0x4A,0x6a,36), Row("K",0x4B,0x6b,37), Row("L",0x4C,0x6c,38),
    Row("M",0x4D,0x6d,50), Row("N",0x4E,0x6e,49), Row("O",0x4F,0x6f,24), Row("P",0x50,0x70,25),
    Row("Q",0x51,0x71,16), Row("R",0x52,0x72,19), Row("S",0x53,0x73,31), Row("T",0x54,0x74,20),
    Row("U",0x55,0x75,22), Row("V",0x56,0x76,47), Row("W",0x57,0x77,17), Row("X",0x58,0x78,45),
    Row("Y",0x59,0x79,21), Row("Z",0x5A,0x7a,44),
    Row("0",0x30,0x30,11), Row("1",0x31,0x31,2), Row("2",0x32,0x32,3), Row("3",0x33,0x33,4),
    Row("4",0x34,0x34,5), Row("5",0x35,0x35,6), Row("6",0x36,0x36,7), Row("7",0x37,0x37,8),
    Row("8",0x38,0x38,9), Row("9",0x39,0x39,10),
    Row("F1",0x70,0xffbe,59), Row("F2",0x71,0xffbf,60), Row("F3",0x72,0xffc0,61), Row("F4",0x73,0xffc1,62),
    Row("F5",0x74,0xffc2,63), Row("F6",0x75,0xffc3,64), Row("F7",0x76,0xffc4,65), Row("F8",0x77,0xffc5,66),
    Row("F9",0x78,0xffc6,67), Row("F10",0x79,0xffc7,68), Row("F11",0x7A,0xffc8,87), Row("F12",0x7B,0xffc9,88),
    Row("F13",0x7C,0xffca,183), Row("F14",0x7D,0xffcb,184), Row("F15",0x7E,0xffcc,185), Row("F16",0x7F,0xffcd,186),
    Row("F17",0x80,0xffce,187), Row("F18",0x81,0xffcf,188), Row("F19",0x82,0xffd0,189), Row("F20",0x83,0xffd1,190),
    Row("F21",0x84,0xffd2,191), Row("F22",0x85,0xffd3,192), Row("F23",0x86,0xffd4,193), Row("F24",0x87,0xffd5,194),
    Row("Space",0x20,0x20,57), Row("Enter",0x0D,0xff0d,28), Row("Tab",0x09,0xff09,15), Row("Escape",0x1B,0xff1b,1),
    Row("Backspace",0x08,0xff08,14), Row("Delete",0x2E,0xffff,111), Row("Insert",0x2D,0xff63,110),
    Row("Home",0x24,0xff50,102), Row("End",0x23,0xff57,107), Row("PageUp",0x21,0xff55,104), Row("PageDown",0x22,0xff56,109),
    Row("ArrowLeft",0x25,0xff51,105), Row("ArrowUp",0x26,0xff52,103), Row("ArrowRight",0x27,0xff53,106), Row("ArrowDown",0x28,0xff54,108),
    Row("Pause",0x13,0xff13,119), Row("ScrollLock",0x91,0xff14,70), Row("PrintScreen",0x2C,0xff61,99),
    Row("CapsLock",0x14,0xffe5,58), Row("NumLock",0x90,0xff7f,69), Row("ContextMenu",0x5D,0xff67,127),
    Row("Minus",0xBD,0x2d,12), Row("Equal",0xBB,0x3d,13), Row("BracketLeft",0xDB,0x5b,26), Row("BracketRight",0xDD,0x5d,27),
    Row("Backslash",0xDC,0x5c,43), Row("Semicolon",0xBA,0x3b,39), Row("Quote",0xDE,0x27,40), Row("Backquote",0xC0,0x60,41),
    Row("Comma",0xBC,0x2c,51), Row("Period",0xBE,0x2e,52), Row("Slash",0xBF,0x2f,53),
    Row("Numpad0",0x60,0xffb0,82), Row("Numpad1",0x61,0xffb1,79), Row("Numpad2",0x62,0xffb2,80), Row("Numpad3",0x63,0xffb3,81),
    Row("Numpad4",0x64,0xffb4,75), Row("Numpad5",0x65,0xffb5,76), Row("Numpad6",0x66,0xffb6,77), Row("Numpad7",0x67,0xffb7,71),
    Row("Numpad8",0x68,0xffb8,72), Row("Numpad9",0x69,0xffb9,73),
    Row("NumpadMultiply",0x6A,0xffaa,55), Row("NumpadAdd",0x6B,0xffab,78), Row("NumpadSubtract",0x6D,0xffad,74),
    Row("NumpadDecimal",0x6E,0xffae,83), Row("NumpadDivide",0x6F,0xffaf,98),
];

impl Key {
    fn row(self) -> &'static Row {
        &ROWS[self.0 as usize]
    }

    fn find(f: impl Fn(&Row) -> bool) -> Option<Self> {
        ROWS.iter().position(f).map(|i| Key(i as u8))
    }

    pub fn name(self) -> &'static str {
        self.row().0
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::find(|r| r.0.eq_ignore_ascii_case(name))
    }

    pub fn from_vk(vk: u16) -> Option<Self> {
        Self::find(|r| r.1 == vk)
    }

    pub fn vk(self) -> u16 {
        self.row().1
    }

    pub fn from_keysym(sym: u32) -> Option<Self> {
        // Capital letters are the same key.
        let sym = if (0x41..=0x5a).contains(&sym) { sym + 0x20 } else { sym };
        Self::find(|r| r.2 == sym)
    }

    pub fn from_linux(code: u16) -> Option<Self> {
        Self::find(|r| r.3 == code)
    }

    /// Can be a shortcut without any modifier, because nobody types with it.
    pub fn stands_alone(self) -> bool {
        let n = self.name();
        (n.len() > 1 && n.starts_with('F') && n[1..].bytes().all(|b| b.is_ascii_digit()))
            || matches!(n, "Pause" | "ScrollLock" | "Insert" | "PrintScreen" | "ContextMenu")
    }
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn no_two_keys_share_a_name_or_a_code() {
        assert!(ROWS.len() < 256);
        assert_eq!(ROWS.iter().map(|r| r.0).collect::<HashSet<_>>().len(), ROWS.len());
        assert_eq!(ROWS.iter().map(|r| r.1).collect::<HashSet<_>>().len(), ROWS.len());
        assert_eq!(ROWS.iter().map(|r| r.2).collect::<HashSet<_>>().len(), ROWS.len());
        assert_eq!(ROWS.iter().map(|r| r.3).collect::<HashSet<_>>().len(), ROWS.len());
    }

    #[test]
    fn only_non_typing_keys_stand_alone() {
        for k in ["F1", "F24", "Pause"] {
            assert!(Key::from_name(k).unwrap().stands_alone(), "{k}");
        }
        for k in ["F", "A", "5", "Space", "Numpad1", "Enter", "ArrowLeft"] {
            assert!(!Key::from_name(k).unwrap().stands_alone(), "{k}");
        }
    }
}
