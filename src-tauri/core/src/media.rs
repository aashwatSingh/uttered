//! Pausing music while the microphone is on, and starting again only what was paused.
#[derive(Default)]
pub struct Media {
    paused: bool,
}

impl Media {
    pub fn pause(&mut self) {
        self.paused = true;
    }
    pub fn resume(&mut self) {
        self.paused = false;
    }
}
