//! From microphone to raw text.
//!
//! Nothing here knows about windows, shortcuts or the clean-up of text. The
//! crate opens a microphone, keeps the audio safe on disk, finds the speech in
//! it, and hands back what the recogniser heard.
//!
//! All calls are plain blocking Rust. Run the ones marked "blocks" on a
//! background thread.
//!
//! # A whole dictation
//!
//! ```no_run
//! use std::sync::Arc;
//! use uttered_engine::*;
//!
//! # fn main() -> Result<()> {
//! // Once, at start-up. `load` and `warm_up` block for a second or two.
//! let store = ModelStore::open("/path/to/app-data/models")?;
//! let model = store.installed(store.recommended_id(Some("en-GB")))?;
//! let transcriber = Transcriber::new(load(&model)?)?;
//! transcriber.warm_up();
//!
//! let mut config = RecorderConfig::new("/path/to/app-data/recordings");
//! config.device_id = None; // system default
//! let mut recorder = Recorder::microphone(config, Arc::new(|event| match event {
//!     RecorderEvent::Level(level) => println!("{:.2}", level.rms),
//!     RecorderEvent::NearLimit { remaining } => println!("{} s left", remaining.as_secs()),
//!     other => println!("{other:?}"),
//! }));
//!
//! // On key press. Audio is decoded in the background while the person talks.
//! let hints = Hints { words: vec!["Uttered".into()], language: None };
//! let live = transcriber.begin(hints);
//! recorder.start(Some(live.tap()))?;
//!
//! // On key release.
//! let recording = recorder.stop()?;      // closes the WAV on disk
//! let transcript = live.finish()?;       // blocks until the last words are decoded
//! println!("{}", transcript.text);
//!
//! // The WAV stays until you say so. After the text is saved:
//! recording.delete();
//! # Ok(()) }
//! ```
//!
//! # Retrying or undoing a cancel
//!
//! [`Recorder::stop`] and [`Recorder::cancel`] both leave the WAV on disk.
//! [`Transcriber::transcribe_file`] turns any such file into text later. At
//! start-up, [`recover_recordings`] repairs and lists the files that a crash
//! left behind.
//!
//! # Downloading a model
//!
//! ```no_run
//! # use uttered_engine::*;
//! # fn main() -> Result<()> {
//! let store = ModelStore::open("/path/to/app-data/models")?;
//! let cancel = CancelToken::new(); // keep a clone; `cancel.cancel()` stops it
//! store.download("parakeet-v2", &cancel, &|p| {
//!     println!("{:?} {}/{}", p.phase, p.received_bytes, p.total_bytes);
//! })?;
//! # Ok(()) }
//! ```

mod catalogue;
mod devices;
mod download;
mod error;
mod files;
mod gate;
mod level;
mod meeting;
mod native;
#[cfg(test)]
mod native_tests;
mod recognizer;
mod recorder;
#[cfg(test)]
mod recorder_tests;
mod resample;
mod source;
mod spool;
mod store;
#[cfg(test)]
mod store_tests;
mod system;
mod transcriber;
#[cfg(test)]
mod transcriber_tests;
mod unpack;
mod writers;

#[cfg(feature = "test-catalogue")]
pub use store::test_model;
pub use devices::{list_microphones, Microphone};
pub use error::{EngineError, ErrorKind, Result};
pub use gate::{SpeechGate, SpeechSpan};
pub use meeting::{
    cut_off_recording, cut_recording, free_space, is_echo, lowest_priority, repair_recording,
    silence_recording, Blanker, EchoCheck, LineMaker, MeetingClock, Piece, Side, Sleep, SpokenLine,
    Track, TrackConfig, TrackEnd, TrackEvent, TrackEvents, TrackSource, TrackStatus, WallClock, WavFile,
};
pub use recognizer::{
    gives_word_times, load, load_with, Hints, LoadOptions, Recognizer, Transcript, Word,
};
pub use recorder::{
    AudioTap, EventSink, Level, Recorder, RecorderConfig, RecorderEvent, Recording, BANDS,
};
pub use source::{AudioSource, Opened, SourceReporter, SourceSink, WavSource};
pub use spool::{read_wav, recover_recordings, RecoveredRecording};
pub use store::{
    CancelToken, DownloadProgress, Health, InstalledModel, ModelInfo, ModelState, ModelStore, Phase,
    COULD_NOT_OPEN,
};
pub use system::{microphone_access, MicrophoneAccess};
pub use transcriber::{Live, Transcriber};
pub use writers::WRITER_FILE;

/// Sample rate of all audio after the recorder: 16 kHz mono, `f32` in -1..1.
pub const SAMPLE_RATE: u32 = 16_000;
