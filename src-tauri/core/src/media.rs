//! Pausing music while the microphone is on, and starting again only what was
//! paused. On its own thread: players can be slow to answer.
use std::sync::mpsc::{self, Sender};

#[derive(Default)]
pub struct Media {
    worker: Option<Sender<bool>>,
}

impl Media {
    pub fn pause(&mut self) {
        let worker = self.worker.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let _ = std::thread::Builder::new().name("media".into()).spawn(move || {
                let mut paused = Vec::new();
                for pause in rx {
                    let result = if pause {
                        players::pause().map(|p| paused.extend(p))
                    } else {
                        players::resume(std::mem::take(&mut paused))
                    };
                    if let Err(e) = result {
                        log::info!("media: {e}");
                    }
                }
            });
            tx
        });
        let _ = worker.send(true);
    }

    pub fn resume(&mut self) {
        if let Some(w) = &self.worker {
            let _ = w.send(false);
        }
    }
}

#[cfg(target_os = "windows")]
mod players {
    use windows::core::Result;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };

    pub fn pause() -> Result<Vec<Session>> {
        let mut paused = Vec::new();
        for s in Manager::RequestAsync()?.join()?.GetSessions()? {
            if s.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing && s.TryPauseAsync()?.join()? {
                paused.push(s);
            }
        }
        Ok(paused)
    }

    pub fn resume(paused: Vec<Session>) -> Result<()> {
        for s in paused {
            // Leave it alone if the person did something with it meanwhile.
            if s.GetPlaybackInfo()?.PlaybackStatus()? == Status::Paused {
                s.TryPlayAsync()?.join()?;
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod players {
    use zbus::blocking::{fdo::DBusProxy, Connection, Proxy};
    use zbus::Result;

    fn player<'a>(c: &'a Connection, name: &'a str) -> Result<Proxy<'a>> {
        Proxy::new(c, name, "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player")
    }

    pub fn pause() -> Result<Vec<String>> {
        let c = Connection::session()?;
        let mut paused = Vec::new();
        for name in DBusProxy::new(&c)?.list_names()? {
            if !name.starts_with("org.mpris.MediaPlayer2.") {
                continue;
            }
            let p = player(&c, name.as_str())?;
            if p.get_property::<String>("PlaybackStatus").is_ok_and(|s| s == "Playing")
                && p.call_method("Pause", &()).is_ok()
            {
                paused.push(name.to_string());
            }
        }
        Ok(paused)
    }

    pub fn resume(paused: Vec<String>) -> Result<()> {
        if paused.is_empty() {
            return Ok(());
        }
        let c = Connection::session()?;
        for name in paused {
            let p = player(&c, &name)?;
            if p.get_property::<String>("PlaybackStatus").is_ok_and(|s| s == "Paused") {
                p.call_method("Play", &())?;
            }
        }
        Ok(())
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod players {
    pub fn pause() -> Result<Vec<()>, String> {
        Ok(vec![])
    }
    pub fn resume(_paused: Vec<()>) -> Result<(), String> {
        Ok(())
    }
}
