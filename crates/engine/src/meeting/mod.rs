//! Recording a meeting: both sides of a call, each in a file of its own, and
//! the words in them with their times.
//!
//! ```text
//! microphone -> Track -> you.wav  -> Piece -\
//! outputs ----> Track -> them.wav -> Piece --> LineMaker -> SpokenLine -> EchoCheck
//! ```
//!
//! A [`Piece`] is a place in the file and holds no sound. Recognition reads the
//! file, so it makes no difference whether it happens at once, much later or
//! after a crash.

mod blank;
mod clock;
mod echo;
mod inputs;
mod lines;
#[cfg(windows)]
mod outputs;
mod pieces;
mod timeline;
mod track;
mod wavfile;

#[cfg(all(test, windows))]
mod real_windows_tests;

pub use blank::Blanker;
pub use clock::{MeetingClock, Sleep, WallClock};
pub use echo::{is_echo, EchoCheck};
pub use lines::{lowest_priority, LineMaker, Side, SpokenLine};
pub use pieces::{cut_recording, Piece};
pub use track::{Track, TrackConfig, TrackEnd, TrackEvent, TrackEvents, TrackSource, TrackStatus};
pub use wavfile::{cut_off_recording, free_space, repair_recording, silence_recording, WavFile};
