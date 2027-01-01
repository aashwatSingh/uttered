//! The time of a recording: how much of the meeting has been recorded so far.
//!
//! Both tracks ask the same clock, so a moment has the same place in both
//! files. Pauses and the time the computer sleeps do not count.

use crate::SAMPLE_RATE;
use std::collections::VecDeque;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The tracks look at the clock about fifty times a second. When nobody looked
/// for this long, the computer was asleep, or as good as.
const ASLEEP: Duration = Duration::from_secs(5);

/// The computer slept during a recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sleep {
    /// Where in the recording.
    pub at_ms: u64,
    pub lasted: Duration,
}

/// Recorded time of one meeting. Clones are the same clock.
#[derive(Clone)]
pub struct MeetingClock(Arc<Shared>);

struct Shared {
    /// 1.0, or more in tests, which then need less time.
    speed: f64,
    look: Box<dyn Fn() -> Look + Send + Sync>,
    state: Mutex<State>,
}

/// What the clocks of this computer say, each since some fixed moment.
#[derive(Debug, Clone, Copy)]
pub(super) struct Look {
    /// The exact one. Whether it goes on during a sleep depends on the computer.
    pub exact: Duration,
    /// Goes on during a sleep. Moves in steps of a few hundredths of a second.
    pub wall: Duration,
    /// Stands still during a sleep. Moves in such steps too.
    pub awake: Duration,
}

/// Less than this is only the steps of the coarse clocks.
const STEPS: Duration = Duration::from_millis(100);

/// How much time is between two looks, and in how much of it the computer was
/// awake. Right whichever way the exact clock behaves.
fn passed(last: Look, now: Look) -> (Duration, Duration) {
    let exact = now.exact.saturating_sub(last.exact);
    let total = exact.max(now.wall.saturating_sub(last.wall));
    let asleep = total.saturating_sub(now.awake.saturating_sub(last.awake));
    (total, if asleep < STEPS { exact } else { total - asleep })
}

/// The time since this was made, with the time in which the computer slept.
#[derive(Debug, Clone, Copy)]
pub struct WallClock(Look);

impl WallClock {
    pub fn start() -> Self {
        Self(look())
    }

    pub fn passed(&self) -> Duration {
        passed(self.0, look()).0
    }
}

struct State {
    recorded: Duration,
    last: Look,
    paused: bool,
    sleeps: VecDeque<Sleep>,
}

impl MeetingClock {
    pub fn start() -> Self {
        Self::at_speed(1.0)
    }

    /// For tests: a clock that runs faster than the one on the wall.
    pub fn at_speed(speed: f64) -> Self {
        Self::with(speed, look)
    }

    pub(super) fn with(speed: f64, look: impl Fn() -> Look + Send + Sync + 'static) -> Self {
        let last = look();
        Self(Arc::new(Shared {
            speed,
            look: Box::new(look),
            state: Mutex::new(State {
                recorded: Duration::ZERO,
                last,
                paused: false,
                sleeps: VecDeque::new(),
            }),
        }))
    }

    /// Brings the recorded time up to now.
    fn state(&self) -> MutexGuard<'_, State> {
        let mut state = self.0.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = (self.0.look)();
        let (total, awake) = passed(state.last, now);
        state.last = now;
        if state.paused {
            // Devices are closed, so a sleep changes nothing.
        } else if total >= ASLEEP {
            // Nothing more is recorded until somebody says so: the laptop may
            // have been opened the next day, in another room.
            let at_ms = state.recorded.as_millis() as u64;
            state.sleeps.push_back(Sleep { at_ms, lasted: total });
            state.paused = true;
        } else {
            state.recorded += awake.mul_f64(self.0.speed);
        }
        state
    }

    /// Recorded so far.
    pub fn now_ms(&self) -> u64 {
        self.state().recorded.as_millis() as u64
    }

    /// The same in samples, and whether the clock stands still.
    pub(super) fn now(&self) -> (u64, bool) {
        let state = self.state();
        ((state.recorded.as_secs_f64() * f64::from(SAMPLE_RATE)) as u64, state.paused)
    }

    /// Stops the time. Both tracks let go of their devices.
    pub fn pause(&self) {
        self.state().paused = true;
    }

    /// Goes on after a pause or a sleep.
    pub fn resume(&self) {
        self.state().paused = false;
    }

    pub fn is_paused(&self) -> bool {
        self.state().paused
    }

    /// The computer slept. The clock has paused itself and waits for
    /// [`MeetingClock::resume`]. Each sleep is handed out once.
    pub fn take_sleep(&self) -> Option<Sleep> {
        self.state().sleeps.pop_front()
    }

    pub(super) fn speed(&self) -> f64 {
        self.0.speed
    }
}

static ORIGIN: LazyLock<Instant> = LazyLock::new(Instant::now);

#[cfg(windows)]
fn look() -> Look {
    use windows::Win32::System::SystemInformation::GetTickCount64;
    use windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime;
    let exact = ORIGIN.elapsed();
    let mut hundred_nanos = 0u64;
    // SAFETY: the second call writes one number.
    let (ticks, known) =
        unsafe { (GetTickCount64(), QueryUnbiasedInterruptTime(&mut hundred_nanos).as_bool()) };
    let wall = Duration::from_millis(ticks);
    let awake = Duration::from_nanos(hundred_nanos.saturating_mul(100));
    Look { exact, wall, awake: if known { awake } else { wall } }
}

/// Here a sleep is only noticed by the time in which nobody looked.
#[cfg(not(windows))]
fn look() -> Look {
    let exact = ORIGIN.elapsed();
    Look { exact, wall: exact, awake: exact }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    /// A clock whose time the test sets: (total, awake) in milliseconds.
    fn by_hand(exact_sleeps_too: bool) -> (MeetingClock, impl Fn(u64, u64)) {
        let hands = Arc::new(Mutex::new((1_000, 1_000)));
        let read = hands.clone();
        let clock = MeetingClock::with(1.0, move || {
            let (total, awake) = *read.lock().unwrap();
            Look { exact: MS(if exact_sleeps_too { awake } else { total }), wall: MS(total), awake: MS(awake) }
        });
        let wait = move |total, awake| {
            let mut hands = hands.lock().unwrap();
            *hands = (hands.0 + total, hands.1 + awake);
        };
        (clock, wait)
    }

    /// Three minutes asleep are three minutes, and not six.
    #[test]
    fn a_sleep_is_as_long_as_it_was_whatever_the_exact_clock_does() {
        let at = |exact, wall, awake| Look { exact: MS(exact), wall: MS(wall), awake: MS(awake) };
        let before = at(500, 90_000, 70_000);
        for (exact, what) in [(180_520, "goes on"), (520, "stands still")] {
            let (total, awake) = passed(before, at(exact, 270_016, 70_015));
            assert_eq!(total.as_secs(), 180, "{what}: {total:?}");
            assert!(awake < MS(30), "{what}: {awake:?}");
        }
        // Awake: the exact clock counts, and not the steps of the others.
        for (wall, awake) in [(0, 0), (16, 0), (0, 16), (16, 16), (32, 16)] {
            let (total, was_awake) = passed(before, at(520, 90_000 + wall, 70_000 + awake));
            assert!((MS(20)..=MS(32)).contains(&total) && was_awake == MS(20), "{wall} {awake}: {total:?} {was_awake:?}");
        }
        // Busy for a while, and asleep for a part of it.
        let (total, awake) = passed(before, at(3_500, 93_000, 71_000));
        assert_eq!((total, awake), (MS(3_000), MS(1_000)));
    }

    #[test]
    fn pauses_do_not_count() {
        let (clock, wait) = by_hand(false);
        wait(3_000, 3_000);
        assert_eq!(clock.now_ms(), 3_000);
        clock.pause();
        wait(60_000, 60_000);
        assert_eq!((clock.now_ms(), clock.is_paused()), (3_000, true));
        clock.resume();
        wait(2_000, 2_000);
        assert_eq!((clock.now_ms(), clock.now()), (5_000, (80_000, false)));
        assert_eq!(clock.take_sleep(), None, "a long pause is not a sleep");
    }

    /// Core, answer 3: a laptop that is opened the next day must not record.
    #[test]
    fn after_a_sleep_the_clock_waits() {
        // Once with an exact clock that stands still while asleep, once with
        // one that goes on.
        for stands_still in [true, false] {
            let (clock, wait) = by_hand(stands_still);
            wait(2_000, 2_000);
            clock.now_ms();
            wait(600_000, 20);
            assert_eq!(clock.clone().now_ms(), 2_000);
            wait(1_000, 1_000);
            assert_eq!((clock.now_ms(), clock.is_paused()), (2_000, true));
            assert_eq!(clock.take_sleep(), Some(Sleep { at_ms: 2_000, lasted: Duration::from_secs(600) }));
            assert_eq!(clock.take_sleep(), None, "told once");
            clock.resume();
            wait(1_000, 1_000);
            assert_eq!(clock.now_ms(), 3_000);
        }
    }

    #[test]
    fn the_real_clock_runs() {
        let clock = MeetingClock::at_speed(10.0);
        std::thread::sleep(Duration::from_millis(50));
        let now = clock.now_ms();
        assert!((500..5_000).contains(&now), "{now}");
        assert!(!clock.is_paused());
        let wall = WallClock::start();
        std::thread::sleep(MS(30));
        assert!((MS(30)..MS(3_000)).contains(&wall.passed()));
    }
}
