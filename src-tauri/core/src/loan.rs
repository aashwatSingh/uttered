//! The rules for borrowing the clipboard: put a dictation there for one paste
//! and give the person's own content back, without ever losing it. Apart from
//! the Windows calls, so that every unlucky order of events can be tested.

use std::sync::atomic::{AtomicU8, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const TEXT: u32 = 13;

/// How long an app has to fetch the text before the old clipboard comes back.
/// The rule is at least 500 ms (I4); slow apps have been seen to need 700.
const HOLD: Duration = Duration::from_millis(1_000);
const HOLD_REMOTE: Duration = Duration::from_millis(2_500);

/// What becomes of the clipboard once the paste keys are sent: the old content
/// comes back after this long, or, with `None`, the text stays for good.
pub fn give_back_after(restore: bool, remote: bool) -> Option<Duration> {
    restore.then_some(if remote { HOLD_REMOTE } else { HOLD })
}

/// Formats and their bytes.
pub type Content = Vec<(u32, Vec<u8>)>;

/// The clipboard itself.
pub trait Board {
    /// Waits a moment if another program has it open. Everything below needs
    /// it open, and while it is open nobody else can change it.
    fn open(&self) -> bool;
    fn close(&self);
    /// Everything on it was put there by us.
    fn is_ours(&self) -> bool;
    /// Changes with every change of the content.
    fn number(&self) -> u32;
    fn save(&self) -> Content;
    /// Replaces everything. `marked` keeps it out of clipboard histories.
    fn write(&self, content: &[(u32, Vec<u8>)], marked: bool) -> bool;
}

/// How to tell that nobody has copied anything since.
#[derive(Clone, Copy)]
enum Untouched {
    Ours,
    /// An app copied because we asked it to, up to this number.
    Number(u32),
}

pub struct Loan<B> {
    pub board: B,
    /// The person's own content, while something of ours is in its place (I6).
    before: Option<Content>,
    untouched: Untouched,
}

/// Closes the clipboard at the end of a block.
struct Open<'a, B: Board>(&'a B);

impl<B: Board> Drop for Open<'_, B> {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl<B: Board> Loan<B> {
    pub fn new(board: B) -> Self {
        Self { board, before: None, untouched: Untouched::Ours }
    }

    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.before.is_some()
    }

    fn is_untouched(&self) -> bool {
        match self.untouched {
            Untouched::Ours => self.board.is_ours(),
            Untouched::Number(n) => self.board.number() == n,
        }
    }

    /// Puts `text` there, or empties it. If this fails and [`Loan::is_open`],
    /// the person's content still has to be given back.
    pub fn lend(&mut self, text: Option<&[u8]>) -> bool {
        if !self.board.open() {
            return false;
        }
        let _open = Open(&self.board);
        // If someone copied since the last dictation, that is what to keep.
        if self.before.is_none() || !self.is_untouched() {
            self.before = Some(self.board.save());
        }
        let content: Content = text.map(|t| (TEXT, t.to_vec())).into_iter().collect();
        let ok = self.board.write(&content, true);
        self.untouched = Untouched::Ours;
        ok
    }

    /// Puts the person's content back, unless something else was copied
    /// meanwhile (I5). False if it has to be tried again.
    pub fn give_back(&mut self) -> bool {
        let Some(before) = &self.before else { return true };
        if !self.board.open() {
            return false;
        }
        let _open = Open(&self.board);
        // Marked too: it is in the clipboard history already.
        if self.is_untouched() && !self.board.write(before, true) {
            // It is ours now, however little of it there is.
            self.untouched = Untouched::Ours;
            return false;
        }
        self.before = None;
        true
    }

    /// What was lent stays: the old content is not to come back any more, not
    /// even at the end of the program.
    pub fn keep(&mut self) {
        self.before = None;
    }

    /// The app has copied what we asked for, so this is not the person's.
    pub fn asked_for(&mut self) {
        self.untouched = Untouched::Number(self.board.number());
    }

    /// An ordinary copy.
    pub fn own(&mut self, text: &[u8]) -> bool {
        if !self.board.open() {
            return false;
        }
        let _open = Open(&self.board);
        let ok = self.board.write(&[(TEXT, text.to_vec())], false);
        if ok {
            self.before = None;
        }
        ok
    }
}

const WAITING: u8 = 0;
const DONE: u8 = 1;
const ABANDONED: u8 = 2;

/// A question to the clipboard thread. Either the asker gets the answer, or
/// the thread learns that nobody wants it any more; never both and never neither.
pub struct Ticket<T> {
    reply: Sender<T>,
    state: Arc<AtomicU8>,
    until: Instant,
}

pub struct Answer<T> {
    answer: Receiver<T>,
    state: Arc<AtomicU8>,
    until: Instant,
}

pub fn ticket<T>(limit: Duration) -> (Ticket<T>, Answer<T>) {
    let (reply, answer) = mpsc::channel();
    let state = Arc::new(AtomicU8::new(WAITING));
    let until = Instant::now() + limit;
    (Ticket { reply, state: state.clone(), until }, Answer { answer, state, until })
}

impl<T> Ticket<T> {
    /// Nobody waits any more, so do not even start.
    pub fn is_late(&self) -> bool {
        Instant::now() >= self.until || self.state.load(SeqCst) == ABANDONED
    }

    /// False if the asker has given up, and what was done has to be undone.
    pub fn answer(self, value: T) -> bool {
        // Mark first, then send. The other way round, a quick asker could see
        // the answer before the mark and take it for one that came too late.
        let wanted = self.state.compare_exchange(WAITING, DONE, SeqCst, SeqCst).is_ok();
        if wanted {
            let _ = self.reply.send(value);
        }
        wanted
    }
}

impl<T> Answer<T> {
    pub fn wait(self) -> Option<T> {
        let left = self.until.saturating_duration_since(Instant::now());
        match self.answer.recv_timeout(left) {
            // Only an answer that is marked as given is ever sent.
            Ok(v) => Some(v),
            Err(_) => match self.state.compare_exchange(WAITING, ABANDONED, SeqCst, SeqCst) {
                Ok(_) => None,
                Err(_) => self.answer.recv().ok(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct Fake {
        content: RefCell<Content>,
        ours: Cell<bool>,
        number: Cell<u32>,
        is_open: Cell<bool>,
        /// Times it cannot be opened, and cannot be written.
        locked: Cell<u32>,
        broken: Cell<u32>,
        /// Copied by the person while we wait for the clipboard to be free.
        meanwhile: Cell<Option<&'static str>>,
    }

    impl Fake {
        fn copy(&self, text: &str) {
            assert!(!self.is_open.get());
            *self.content.borrow_mut() = vec![(TEXT, text.into())];
            self.ours.set(false);
            self.number.set(self.number.get() + 1);
        }
        fn text(&self) -> String {
            self.content.borrow().first().map_or(String::new(), |c| String::from_utf8(c.1.clone()).unwrap())
        }
    }

    impl Board for Fake {
        fn open(&self) -> bool {
            if self.locked.get() > 0 {
                self.locked.set(self.locked.get() - 1);
                return false;
            }
            if let Some(text) = self.meanwhile.take() {
                self.copy(text);
            }
            assert!(!self.is_open.replace(true), "opened twice");
            true
        }
        fn close(&self) {
            assert!(self.is_open.replace(false));
        }
        fn is_ours(&self) -> bool {
            assert!(self.is_open.get());
            self.ours.get()
        }
        fn number(&self) -> u32 {
            self.number.get()
        }
        fn save(&self) -> Content {
            assert!(self.is_open.get());
            self.content.borrow().clone()
        }
        fn write(&self, content: &[(u32, Vec<u8>)], _marked: bool) -> bool {
            assert!(self.is_open.get());
            self.ours.set(true);
            self.number.set(self.number.get() + 1);
            if self.broken.get() > 0 {
                self.broken.set(self.broken.get() - 1);
                self.content.borrow_mut().clear();
                return false;
            }
            *self.content.borrow_mut() = content.to_vec();
            true
        }
    }

    fn with(text: &str) -> Loan<Fake> {
        let l = Loan::new(Fake::default());
        l.board.copy(text);
        l
    }

    #[test]
    fn two_dictations_give_back_the_original_once() {
        let mut l = with("mine");
        assert!(l.lend(Some(b"one")));
        assert!(l.lend(Some(b"two")));
        assert_eq!(l.board.text(), "two");
        assert!(l.give_back());
        assert_eq!(l.board.text(), "mine");
        assert!(!l.is_open());
    }

    /// With "restore clipboard" off the dictation stays, also when Uttered ends.
    #[test]
    fn with_restore_off_nothing_comes_back_later() {
        assert_eq!((give_back_after(false, false), give_back_after(false, true)), (None, None));
        assert!(give_back_after(true, false) >= Some(Duration::from_millis(500)), "I4");
        assert!(give_back_after(true, true) >= Some(Duration::from_secs(2)), "I4, remote");
        let mut l = with("mine");
        l.lend(Some(b"dictated"));
        l.keep();
        assert!(!l.is_open());
        assert!(l.give_back());
        assert_eq!(l.board.text(), "dictated");
        // The next dictation borrows from the one before.
        l.lend(Some(b"and more"));
        assert!(l.give_back());
        assert_eq!(l.board.text(), "dictated");
    }

    #[test]
    fn an_ordinary_copy_ends_the_loan() {
        let mut l = with("mine");
        l.lend(Some(b"dictated"));
        assert!(l.own(b"kept for the person"));
        assert!(l.give_back());
        assert_eq!(l.board.text(), "kept for the person");
    }

    #[test]
    fn a_copy_made_while_we_wait_to_give_back_survives() {
        let mut l = with("mine");
        l.lend(Some(b"dictated"));
        l.board.meanwhile.set(Some("copied just now"));
        assert!(l.give_back());
        assert_eq!(l.board.text(), "copied just now");
    }

    #[test]
    fn a_copy_made_while_we_wait_to_lend_is_what_comes_back() {
        for already_lent in [false, true] {
            let mut l = with("mine");
            if already_lent {
                l.lend(Some(b"one"));
            }
            l.board.meanwhile.set(Some("copied just now"));
            assert!(l.lend(Some(b"two")));
            assert!(l.give_back());
            assert_eq!(l.board.text(), "copied just now");
        }
    }

    #[test]
    fn a_failed_write_does_not_forget_the_original() {
        let mut l = with("mine");
        l.lend(Some(b"one"));
        l.board.broken.set(1);
        assert!(!l.lend(Some(b"two")));
        assert!(l.is_open(), "still to be given back");
        assert!(l.give_back());
        assert_eq!(l.board.text(), "mine");

        // The same when giving back fails at first, or cannot start.
        l.lend(Some(b"three"));
        l.board.broken.set(1);
        assert!(!l.give_back());
        l.board.locked.set(2);
        assert!(!l.give_back() && !l.give_back());
        assert!(l.give_back());
        assert_eq!(l.board.text(), "mine");
    }

    #[test]
    fn what_an_app_copied_for_us_is_not_the_persons() {
        let mut l = with("mine");
        l.lend(None);
        l.board.copy("the selection");
        l.asked_for();
        assert!(l.give_back());
        assert_eq!(l.board.text(), "mine");

        l.lend(None);
        l.board.copy("the selection");
        l.asked_for();
        l.board.meanwhile.set(Some("copied just now"));
        assert!(l.give_back());
        assert_eq!(l.board.text(), "copied just now");
    }

    #[test]
    fn a_late_question_is_dropped_and_a_late_answer_is_undone() {
        let (t, a) = ticket::<bool>(Duration::from_millis(10));
        assert_eq!(a.wait(), None);
        assert!(t.is_late());
        assert!(!t.answer(true), "nobody got it");

        let (t, a) = ticket::<bool>(Duration::from_secs(5));
        assert!(!t.is_late());
        assert!(t.answer(true));
        assert_eq!(a.wait(), Some(true));
    }

    /// Whoever wins the race, both sides know the same.
    #[test]
    fn asker_and_thread_always_agree() {
        for i in 0..400 {
            let (t, a) = ticket::<u32>(Duration::from_micros(300));
            let worker = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_micros(200 + i % 7 * 30));
                t.answer(1)
            });
            let got = a.wait().is_some();
            assert_eq!(worker.join().unwrap(), got);
        }
    }

    /// The answer often arrives within microseconds. It must count every time,
    /// whichever thread runs first (second review, N1).
    #[test]
    fn a_quick_answer_is_never_lost() {
        let (tx, rx) = mpsc::channel::<Ticket<u32>>();
        let thread = std::thread::spawn(move || {
            for (i, t) in rx.into_iter().enumerate() {
                for _ in 0..(i % 7) * 40 {
                    std::hint::spin_loop();
                }
                assert!(t.answer(i as u32), "nobody gave up on {i}");
            }
        });
        let mut lost = 0;
        for i in 0..20_000u32 {
            let (ticket, answer) = ticket(Duration::from_secs(5));
            tx.send(ticket).unwrap();
            lost += u32::from(answer.wait() != Some(i));
        }
        drop(tx);
        thread.join().unwrap();
        assert_eq!(lost, 0);
    }
}
