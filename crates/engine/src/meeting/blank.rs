//! Keeps what is said during a dictation out of the meeting.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

/// Changes that a track has not looked at yet. It looks fifty times a second.
const KEEP: usize = 256;

/// The switch. Made once, kept for as long as the app runs, and given to every
/// microphone track. Clones are the same switch.
///
/// The track is silent from 300 ms before it goes on until 300 ms after it goes
/// off, on disk and for the recogniser.
#[derive(Debug, Clone, Default)]
pub struct Blanker(Arc<Mutex<Inner>>);

#[derive(Debug, Default)]
struct Inner {
    on: bool,
    /// Number of changes so far; `changes` holds the last of them.
    count: u64,
    changes: VecDeque<(Instant, bool)>,
}

impl Blanker {
    /// Saying the same again changes nothing. Returns at once: the lock inside
    /// is only ever held to copy a few numbers.
    pub fn set(&self, on: bool) {
        let mut inner = self.inner();
        if inner.on != on {
            inner.on = on;
            inner.count += 1;
            inner.changes.push_back((Instant::now(), on));
            if inner.changes.len() > KEEP {
                inner.changes.pop_front();
            }
        }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Whether it is on, and a mark for [`Blanker::since`].
    pub(super) fn now(&self) -> (bool, u64) {
        let inner = self.inner();
        (inner.on, inner.count)
    }

    /// The changes after `mark`, which is moved on.
    pub(super) fn since(&self, mark: &mut u64) -> Vec<(Instant, bool)> {
        let inner = self.inner();
        let new = (inner.count - *mark).min(inner.changes.len() as u64) as usize;
        *mark = inner.count;
        inner.changes.iter().skip(inner.changes.len() - new).copied().collect()
    }
}

/// The silent stretches of a track, in samples of the recording.
#[derive(Debug, Default)]
pub(super) struct Blanks {
    /// Finished ones that are still ahead of what was written.
    done: Vec<(u64, u64)>,
    open: Option<u64>,
}

impl Blanks {
    pub fn start(&mut self, at: u64) {
        self.open.get_or_insert(at);
    }

    /// A dictation is going on.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn end(&mut self, at: u64) {
        if let Some(from) = self.open.take() {
            self.done.push((from, at));
        }
    }

    /// Silences `pcm`, which begins at `base`.
    pub fn apply(&mut self, base: u64, pcm: &mut [f32]) {
        let end = base + pcm.len() as u64;
        for (from, to) in self.done.iter().copied().chain(self.open.map(|from| (from, u64::MAX))) {
            let (from, to) = (from.max(base), to.min(end));
            if from < to {
                pcm[(from - base) as usize..(to - base) as usize].fill(0.0);
            }
        }
        self.done.retain(|(_, to)| *to > end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saying_it_twice_does_not_move_the_start() {
        let blanker = Blanker::default();
        let (_, mut mark) = blanker.now();
        blanker.set(true);
        let first = blanker.clone().since(&mut 0)[0];
        std::thread::sleep(std::time::Duration::from_millis(5));
        blanker.set(true);
        assert_eq!(blanker.since(&mut mark), [first]);
        blanker.set(false);
        blanker.set(false);
        let more = blanker.since(&mut mark);
        assert_eq!((more.len(), more[0].1), (1, false));
        assert!(blanker.since(&mut mark).is_empty());
        assert_eq!(blanker.now(), (false, 2));
    }

    #[test]
    fn more_changes_than_are_kept_do_no_harm() {
        let blanker = Blanker::default();
        for i in 0..1_001 {
            blanker.set(i % 2 == 0);
        }
        let all = blanker.since(&mut 0);
        assert_eq!((all.len(), all.last().unwrap().1), (KEEP, true));
    }

    #[test]
    fn stretches_are_silent_across_blocks() {
        let mut blanks = Blanks::default();
        blanks.start(3);
        blanks.start(5);
        let mut pcm = [1.0; 4];
        blanks.apply(0, &mut pcm);
        assert_eq!(pcm, [1.0, 1.0, 1.0, 0.0]);
        blanks.end(6);
        blanks.start(7);
        let mut pcm = [1.0; 5];
        blanks.apply(4, &mut pcm);
        assert_eq!(pcm, [0.0, 0.0, 1.0, 0.0, 0.0]);
        blanks.end(9);
        let mut pcm = [1.0; 3];
        blanks.apply(9, &mut pcm);
        assert_eq!(pcm, [1.0; 3]);
        assert!(blanks.done.is_empty());
    }
}
