//! Puts sound where it belongs in time.
//!
//! An output that plays nothing delivers nothing, a device can go away, and no
//! two sound cards run at exactly the same speed. So sound is placed by the
//! clock, and where nothing came there is silence.

use crate::SAMPLE_RATE;
use std::collections::VecDeque;

/// How far sound may be from its time before it is moved there. Less would cut
/// into speech whenever the computer is busy for a moment.
const TOLERANCE: u64 = SAMPLE_RATE as u64 * 150 / 1_000;

/// The last moments of a track, still open for sound that comes late.
#[derive(Default)]
pub(super) struct Timeline {
    /// Place in the recording of the first sample of `mix`.
    base: u64,
    mix: VecDeque<f32>,
}

impl Timeline {
    /// An empty one that goes on at this place.
    pub fn at(base: u64) -> Self {
        Self { base, mix: VecDeque::new() }
    }

    /// Adds sound to what is there already, so several outputs become one
    /// track. What came too late for its time is left out.
    pub fn add(&mut self, at: u64, pcm: &[f32]) {
        let late = self.base.saturating_sub(at).min(pcm.len() as u64) as usize;
        let pcm = &pcm[late..];
        if pcm.is_empty() {
            return;
        }
        let from = (at + late as u64 - self.base) as usize;
        if self.mix.len() < from + pcm.len() {
            self.mix.resize(from + pcm.len(), 0.0);
        }
        for (slot, sample) in self.mix.range_mut(from..from + pcm.len()).zip(pcm) {
            *slot += sample;
        }
    }

    /// Takes out everything before `until`.
    pub fn take(&mut self, until: u64) -> Vec<f32> {
        let count = until.saturating_sub(self.base) as usize;
        let mut out: Vec<f32> = self.mix.drain(..count.min(self.mix.len())).collect();
        out.resize(count, 0.0);
        self.base += count as u64;
        out
    }

    /// Where the next sample of [`Timeline::take`] belongs.
    pub fn base(&self) -> u64 {
        self.base
    }
}

/// Follows one device.
#[derive(Default)]
pub(super) struct Lane {
    /// Where its next sample goes, once it has given any.
    next: Option<u64>,
}

impl Lane {
    /// Where its sound ended so far.
    pub fn next(&self) -> Option<u64> {
        self.next
    }

    /// Says where `count` samples go that have arrived by `now`, and how many of
    /// them to leave out at the front. `speed` is that of the clock.
    pub fn place(&mut self, now: u64, count: usize, speed: f64) -> (u64, usize) {
        let tolerance = (TOLERANCE as f64 * speed) as u64;
        let count = count as u64;
        let just_now = now.saturating_sub(count);
        let (at, skip) = match self.next {
            // The device was silent or away, or it is slower than the clock.
            Some(next) if next + count + tolerance < now => (just_now, 0),
            // It is faster than the clock.
            Some(next) if next + count > now + tolerance => (next, (next + count - now).min(count)),
            Some(next) => (next, 0),
            None => (just_now, 0),
        };
        self.next = Some(at + count - skip);
        (at, skip as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = SAMPLE_RATE as u64 / 1_000;

    #[test]
    fn what_did_not_come_is_silence_and_two_outputs_add_up() {
        let mut line = Timeline::default();
        line.add(2, &[0.5, 0.5]);
        line.add(3, &[0.25, 0.25, 0.25]);
        assert_eq!(line.take(4), [0.0, 0.0, 0.5, 0.75]);
        assert_eq!(line.take(8), [0.25, 0.25, 0.0, 0.0]);
        // Too late, and only the last two samples in time.
        line.add(1, &[1.0; 3]);
        line.add(6, &[0.1, 0.2, 0.3, 0.4]);
        assert_eq!((line.base(), line.take(11)), (8, vec![0.3, 0.4, 0.0]));
        assert!(line.take(5).is_empty(), "never backwards");
    }

    /// Plays blocks of 10 ms at the given times, and returns where they went.
    fn places(arrivals: impl Iterator<Item = u64>) -> Vec<(u64, usize)> {
        let mut lane = Lane::default();
        arrivals.map(|ms| lane.place(ms * MS, 160, 1.0)).map(|(at, skip)| (at / MS, skip)).collect()
    }

    #[test]
    fn steady_sound_stays_in_one_piece_however_it_arrives() {
        // Up to 100 ms late, in bursts.
        let late = [0, 30, 20, 100, 90, 80, 70, 5, 0, 60];
        let got = places((0..200u64).map(|i| 1_010 + i * 10 + late[i as usize % 10]));
        assert_eq!(got, (0..200).map(|i| (1_000 + i * 10, 0)).collect::<Vec<_>>());
    }

    #[test]
    fn after_a_silence_sound_is_back_at_its_own_time() {
        let got = places((1..=50).map(|i| i * 10).chain((1..=50).map(|i| 5_500 + i * 10)));
        assert_eq!(got[49].0, 490);
        assert_eq!(got[50].0, 5_500);
        assert_eq!(got[99].0, 5_990);
    }

    #[test]
    fn a_sound_card_with_its_own_idea_of_a_second_never_gets_far() {
        for per_hour in [-400i64, 400] {
            // Ten hours: 10 ms of sound arrive a little sooner or later each time.
            let mut lane = Lane::default();
            let mut worst = 0i64;
            for i in 1..3_600_000i64 {
                let now = i * 10 * MS as i64 + i * per_hour * MS as i64 / 360_000;
                let (at, skip) = lane.place(now as u64, 160, 1.0);
                worst = worst.max((at as i64 + 160 - skip as i64 - now).abs());
            }
            assert!(worst <= 161 * MS as i64, "{per_hour}: {worst}");
        }
    }
}
