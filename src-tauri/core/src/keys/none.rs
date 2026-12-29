//! Systems without a keyboard backend. The bar and the tray still work.
use super::{Bindings, KeyNews, KeySink};
use crate::session::Slot;

pub struct Keyboard;

impl Keyboard {
    pub fn start(_bindings: Bindings, sink: KeySink) -> Self {
        sink(KeyNews::Unavailable(
            "Shortcuts are not supported on this system yet. Click the bar to dictate.".into(),
        ));
        Self
    }
    pub fn set_bindings(&self, _bindings: Bindings) {}
    pub fn set_session(&self, _on: bool) {}
    pub fn set_capturing(&self, _on: bool) {}
    pub fn still_held(&self, _slot: Slot) -> Option<bool> {
        None
    }
    pub fn taken(&self, _shortcut: &str) -> bool {
        false
    }
}
