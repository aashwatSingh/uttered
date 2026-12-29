//! Whether the person can be at the screen, from what Windows says about
//! locking, switching users and sleep.

/// What Windows reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// The code that comes with `WM_WTSSESSION_CHANGE`.
    Session(u32),
    Sleep,
    /// Also at night, when nobody is there.
    Wake,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Person {
    Away,
    Back,
    /// The computer is awake or connected again, but still behind the lock screen.
    NotYet,
}

#[derive(Debug, Default)]
pub struct Presence {
    locked: bool,
    /// Another user, or nobody, has the screen.
    disconnected: bool,
}

impl Presence {
    /// `None` if it has nothing to do with the person.
    pub fn change(&mut self, change: Change) -> Option<Person> {
        match change {
            // Console or remote disconnect, sign-out.
            Change::Session(2 | 4 | 6) => self.disconnected = true,
            Change::Session(7) => self.locked = true,
            // Console or remote connect.
            Change::Session(1 | 3) => self.disconnected = false,
            // Sign-in, unlock: only a person at this screen does that.
            Change::Session(5 | 8) => *self = Self::default(),
            Change::Session(_) => return None,
            Change::Sleep | Change::Wake => {}
        }
        if matches!(change, Change::Session(2 | 4 | 6 | 7) | Change::Sleep) {
            return Some(Person::Away);
        }
        Some(if self.locked || self.disconnected { Person::NotYet } else { Person::Back })
    }
}

#[cfg(test)]
mod tests {
    use super::Change::{Session, Sleep, Wake};
    use super::Person::{Away, Back, NotYet};
    use super::*;

    const DISCONNECT: u32 = 2;
    const LOCK: u32 = 7;

    fn all(changes: &[Change]) -> Vec<Person> {
        let mut p = Presence::default();
        changes.iter().filter_map(|c| p.change(*c)).collect()
    }

    /// Second review, N8 (A8): the microphone is opened when the person is back.
    #[test]
    fn waking_up_behind_the_lock_screen_is_not_being_back() {
        assert_eq!(all(&[Sleep, Session(LOCK), Wake, Wake, Session(8)]), [Away, Away, NotYet, NotYet, Back]);
        assert_eq!(all(&[Session(LOCK), Sleep, Wake, Session(8), Sleep, Wake]), [Away, Away, NotYet, Back, Away, Back]);
        assert_eq!(all(&[Sleep, Wake]), [Away, Back], "without a lock screen");
    }

    #[test]
    fn nor_is_waking_up_while_another_user_has_the_screen() {
        assert_eq!(all(&[Session(DISCONNECT), Sleep, Wake, Session(1)]), [Away, Away, NotYet, Back]);
        // Coming back to a locked session, here or from another computer.
        for connect in [1, 3] {
            assert_eq!(all(&[Session(LOCK), Session(DISCONNECT), Session(connect), Session(8)]), [Away, Away, NotYet, Back]);
        }
    }

    #[test]
    fn unlocking_and_signing_in_always_count() {
        assert_eq!(all(&[Session(LOCK), Session(4), Session(8)]), [Away, Away, Back]);
        assert_eq!(all(&[Session(LOCK), Session(5)]), [Away, Back]);
        assert_eq!(all(&[Session(9)]), []);
    }
}
