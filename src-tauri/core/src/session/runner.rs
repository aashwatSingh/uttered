//! Runs the [`Machine`] on its own thread: takes events from anywhere, wakes up
//! when a timer is due, and hands the effects to [`Ports`].

use super::machine::{Effect, Event, Machine, Now};
use crate::model::SessionState;
use parking_lot::Mutex;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The outside of a session. Calls come one at a time and must return at once:
/// slow work belongs on another thread, which answers through the [`Handle`].
pub trait Ports: Send + 'static {
    fn run(&mut self, effect: Effect);
}

enum Message {
    Event(Event),
    DoubleTap(bool),
    Skip(Duration),
    Quit,
}

/// Sends events to the session. Cheap to clone.
#[derive(Clone)]
pub struct Handle {
    tx: Sender<Message>,
    state: Arc<Mutex<SessionState>>,
}

impl Handle {
    pub fn send(&self, event: Event) {
        let _ = self.tx.send(Message::Event(event));
    }
    pub fn state(&self) -> SessionState {
        self.state.lock().clone()
    }
    pub fn set_double_tap(&self, on: bool) {
        let _ = self.tx.send(Message::DoubleTap(on));
    }
    /// Lets time pass, so that tests need not wait for the watchdogs.
    #[doc(hidden)]
    pub fn skip_ahead(&self, by: Duration) {
        let _ = self.tx.send(Message::Skip(by));
    }
    pub fn quit(&self) {
        let _ = self.tx.send(Message::Quit);
    }
}

/// While something is going on, wake up at least this often to notice that the
/// computer was asleep.
const HEARTBEAT: Duration = Duration::from_secs(2);
/// A wait that took this much longer than asked for means it slept.
const ASLEEP: Duration = Duration::from_secs(8);
/// Keys and the microphone wait in line while an effect runs; this long is worth a line in the log.
const HELD_UP: Duration = Duration::from_millis(500);

/// Starts the session thread. `ports` is built with the handle so that its
/// workers can answer.
pub fn spawn<P: Ports>(double_tap: bool, ports: impl FnOnce(Handle) -> P) -> Handle {
    let (tx, rx) = mpsc::channel();
    let handle = Handle { tx, state: Arc::new(Mutex::new(SessionState::Idle)) };
    let mut ports = ports(handle.clone());
    let state = handle.state.clone();
    std::thread::Builder::new()
        .name("session".into())
        .spawn(move || {
            let origin = Instant::now();
            let mut skipped = Duration::ZERO;
            let mut machine = Machine::new(double_tap);
            loop {
                let ahead = skipped;
                let now = move || Now { ms: (origin.elapsed() + ahead).as_millis() as u64, unix: unix_ms() };
                let wait = machine.deadline().map(|t| {
                    Duration::from_millis(t.saturating_sub(now().ms)).min(HEARTBEAT)
                });
                let before = SystemTime::now();
                let message = match wait {
                    Some(d) => rx.recv_timeout(d),
                    None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                let mut events = Vec::with_capacity(2);
                if wait.is_some_and(|d| before.elapsed().is_ok_and(|e| e > d + ASLEEP)) {
                    events.push(Event::Away);
                }
                match message {
                    Ok(Message::Event(e)) => events.push(e),
                    Ok(Message::DoubleTap(on)) => machine.double_tap = on,
                    Ok(Message::Skip(by)) => skipped += by,
                    Err(RecvTimeoutError::Timeout) => events.push(Event::Tick),
                    Ok(Message::Quit) | Err(RecvTimeoutError::Disconnected) => return,
                }
                for event in events {
                    for effect in machine.step(now(), event) {
                        let began = Instant::now();
                        if let Effect::Show(s) = &effect {
                            log::info!("session: {}", s.label());
                            *state.lock() = s.clone();
                        }
                        let logged = began.elapsed();
                        // Only a shown state carries what was said, and it is left out.
                        let what = (!matches!(effect, Effect::Show(_))).then(|| effect.clone());
                        ports.run(effect);
                        let all = began.elapsed();
                        if all > HELD_UP {
                            log::warn!(
                                "session: held up for {} ms, {} of them writing the log, by {}",
                                all.as_millis(),
                                logged.as_millis(),
                                what.map_or("showing the state".into(), |e| format!("{e:?}")),
                            );
                        }
                    }
                }
            }
        })
        .expect("the session thread starts");
    handle
}

pub fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Mode;
    use crate::session::machine::{Delivery, Outcome, Slot};

    /// Answers every request straight away, the way the real one does from its threads.
    struct Echo {
        handle: Handle,
        shown: Sender<SessionState>,
    }

    impl Ports for Echo {
        fn run(&mut self, effect: Effect) {
            let answer = match effect {
                Effect::Open { id, .. } => Event::MicOpen { id },
                Effect::Stop { id } => Event::Clip { id, ms: 1_000 },
                Effect::Process { tag, .. } => Event::Ready { tag },
                Effect::Deliver { tag, how: Delivery::Insert } => Event::Delivered {
                    tag,
                    outcome: Outcome::Inserted { words: 2, entry_id: "e".into() },
                    after: vec![],
                },
                Effect::Show(s) => return drop(self.shown.send(s)),
                _ => return,
            };
            self.handle.send(answer);
        }
    }

    #[test]
    fn a_whole_session_runs_and_goes_idle_by_itself() {
        let (shown, seen) = mpsc::channel();
        let h = spawn(true, |handle| Echo { handle, shown });
        h.send(Event::Press(Slot::Hold));
        std::thread::sleep(Duration::from_millis(350));
        assert!(matches!(h.state(), SessionState::Listening { mode: Mode::Hold, .. }));
        h.send(Event::Release(Slot::Hold));
        let mut labels = vec![];
        loop {
            let s = seen.recv_timeout(Duration::from_secs(5)).expect("it keeps moving");
            labels.push(s.label());
            if s == SessionState::Idle {
                break;
            }
        }
        assert_eq!(
            labels,
            ["arming Hold", "listening Hold", "transcribing Hold", "inserted words=2", "idle"]
        );
        h.quit();
    }
}
