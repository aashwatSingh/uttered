//! Pausing music while the microphone is on, and starting again only what was
//! paused. On its own thread: players can be slow to answer.
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

enum News {
    Pause,
    Resume,
    /// Resume, and say when that is done.
    Quit(Sender<()>),
}

#[derive(Default)]
pub struct Media {
    worker: Option<Sender<News>>,
}

/// Something that plays, in the words of one system.
trait Player {
    /// Pauses if it is playing. True if it was.
    fn pause(&self) -> Result<bool, String>;
    /// Plays again, unless the person did something with it meanwhile.
    fn resume(&self) -> Result<(), String>;
}

/// Pauses what plays. One that does not answer costs only itself.
fn pause_all<P: Player>(players: Vec<P>, paused: &mut Vec<P>) {
    for p in players {
        match p.pause() {
            Ok(true) => paused.push(p),
            Ok(false) => {}
            Err(e) => log::info!("media: a player did not pause: {e}"),
        }
    }
}

fn resume_all<P: Player>(paused: &mut Vec<P>) {
    for p in paused.drain(..) {
        if let Err(e) = p.resume() {
            log::info!("media: a player did not resume: {e}");
        }
    }
}

fn start<P: Player + 'static>(find: fn() -> Vec<P>) -> Sender<News> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new().name("media".into()).spawn(move || {
        let mut paused = Vec::new();
        for news in rx {
            match news {
                News::Pause => pause_all(find(), &mut paused),
                News::Resume => resume_all(&mut paused),
                News::Quit(done) => {
                    resume_all(&mut paused);
                    let _ = done.send(());
                }
            }
        }
    });
    tx
}

impl Media {
    pub fn pause(&mut self) {
        let _ = self.worker.get_or_insert_with(|| start(players::find)).send(News::Pause);
    }

    pub fn resume(&mut self) {
        if let Some(w) = &self.worker {
            let _ = w.send(News::Resume);
        }
    }

    /// Resumes and waits for it, because the program ends right after.
    pub fn quit(&mut self) {
        if let Some(w) = self.worker.take() {
            let (done, is_done) = mpsc::channel();
            let _ = w.send(News::Quit(done));
            let _ = is_done.recv_timeout(Duration::from_secs(2));
        }
    }
}

#[cfg(target_os = "windows")]
mod players {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };

    pub fn find() -> Vec<Session> {
        let list = || Manager::RequestAsync()?.join()?.GetSessions();
        match list() {
            Ok(all) => all.into_iter().collect(),
            Err(e) => {
                log::info!("media: no list of players: {e}");
                vec![]
            }
        }
    }

    impl super::Player for Session {
        fn pause(&self) -> Result<bool, String> {
            let go = || -> windows::core::Result<bool> {
                Ok(self.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing && self.TryPauseAsync()?.join()?)
            };
            go().map_err(|e| e.to_string())
        }
        fn resume(&self) -> Result<(), String> {
            let go = || -> windows::core::Result<()> {
                if self.GetPlaybackInfo()?.PlaybackStatus()? == Status::Paused {
                    self.TryPlayAsync()?.join()?;
                }
                Ok(())
            };
            go().map_err(|e| e.to_string())
        }
    }
}

#[cfg(target_os = "linux")]
mod players {
    use zbus::blocking::{fdo::DBusProxy, Connection, Proxy};

    pub struct Mpris(Connection, String);

    pub fn find() -> Vec<Mpris> {
        let list = || -> zbus::Result<Vec<Mpris>> {
            let c = Connection::session()?;
            let names = DBusProxy::new(&c)?.list_names()?;
            Ok(names
                .into_iter()
                .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
                .map(|n| Mpris(c.clone(), n.to_string()))
                .collect())
        };
        list().unwrap_or_default()
    }

    impl Mpris {
        /// Calls `method` if the player is in the state `when`.
        fn call(&self, when: &str, method: &str) -> zbus::Result<bool> {
            let p = Proxy::new(&self.0, self.1.as_str(), "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player")?;
            if p.get_property::<String>("PlaybackStatus")? != when {
                return Ok(false);
            }
            p.call_method(method, &())?;
            Ok(true)
        }
    }

    impl super::Player for Mpris {
        fn pause(&self) -> Result<bool, String> {
            self.call("Playing", "Pause").map_err(|e| e.to_string())
        }
        fn resume(&self) -> Result<(), String> {
            self.call("Paused", "Play").map(drop).map_err(|e| e.to_string())
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod players {
    pub struct None;

    pub fn find() -> Vec<None> {
        vec![]
    }

    impl super::Player for None {
        fn pause(&self) -> Result<bool, String> {
            Ok(false)
        }
        fn resume(&self) -> Result<(), String> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use parking_lot::Mutex;

    static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

    struct Fake(&'static str, Result<bool, String>);

    impl Player for Fake {
        fn pause(&self) -> Result<bool, String> {
            LOG.lock().push(format!("pause {}", self.0));
            self.1.clone()
        }
        fn resume(&self) -> Result<(), String> {
            std::thread::sleep(Duration::from_millis(100));
            LOG.lock().push(format!("resume {}", self.0));
            Err("gone".into())
        }
    }

    /// Review 19: one bad player must not leave the others paused, and
    /// quitting in the middle of a recording must not either.
    #[test]
    fn everything_that_was_paused_plays_again() {
        let find = || {
            vec![Fake("a", Ok(true)), Fake("silent", Ok(false)), Fake("broken", Err("no".into())), Fake("b", Ok(true))]
        };
        let mut m = Media { worker: Some(start(find)) };
        m.pause();
        m.quit();
        assert_eq!(*LOG.lock(), ["pause a", "pause silent", "pause broken", "pause b", "resume a", "resume b"]);
        m.quit();
    }
}
