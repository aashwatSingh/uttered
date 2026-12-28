//! Where audio comes from: a microphone, or a file in tests.

use crate::spool::{read_wav_data, WavData};
use crate::{EngineError, Result, SAMPLE_RATE};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How much audio fits between the source and the recorder, in seconds.
/// Generous, so that a busy computer does not cost any words.
const BUFFER_SECONDS: usize = 4;

/// What an opened source turned out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    pub sample_rate: u32,
    /// Name to show, such as `Headset (WH-1000XM4)`.
    pub name: String,
    /// Bluetooth microphones deliver zeros while they switch profile.
    pub bluetooth: bool,
    /// Set when the chosen microphone is missing and the default took over.
    pub fallback: bool,
}

/// Something the source noticed besides audio.
#[derive(Debug, Clone)]
pub(crate) enum SourceNote {
    /// The source is gone. No more audio will come.
    Lost(EngineError),
    /// Something changed. It only matters if audio stops too.
    Shaky(EngineError),
}

/// Where a source puts its audio.
///
/// Every method is safe on a real-time audio thread: no locks, no memory
/// allocation, no waiting.
pub struct SourceSink {
    ring: rtrb::Producer<f32>,
    dropped: Arc<AtomicU64>,
}

impl SourceSink {
    /// Adds interleaved samples in -1..1 and mixes them down to mono.
    pub fn audio(&mut self, interleaved: &[f32], channels: u16) {
        self.frames(interleaved.iter().copied(), interleaved.len(), channels);
    }

    /// Same, for any sample type that converts on the fly.
    pub(crate) fn frames(
        &mut self,
        mut samples: impl Iterator<Item = f32>,
        count: usize,
        channels: u16,
    ) {
        let channels = usize::from(channels.max(1));
        let frames = count / channels;
        let fits = frames.min(self.ring.slots());
        let scale = 1.0 / channels as f32;
        if let Ok(chunk) = self.ring.write_chunk_uninit(fits) {
            chunk.fill_from_iter((0..fits).map(|_| {
                let sum: f32 = samples.by_ref().take(channels).sum();
                // A driver bug must not spread: NaN would stick in every filter.
                if sum.is_finite() {
                    (sum * scale).clamp(-1.0, 1.0)
                } else {
                    0.0
                }
            }));
        }
        if fits < frames {
            self.dropped.fetch_add((frames - fits) as u64, Ordering::Relaxed);
        }
    }

    /// Free room in samples. For sources that can wait, such as files.
    pub fn room(&self) -> usize {
        self.ring.slots()
    }
}

/// Tells the recorder that something is wrong. Not for the audio thread.
#[derive(Clone)]
pub struct SourceReporter(Sender<SourceNote>);

impl SourceReporter {
    /// The source is gone and will not deliver any more audio.
    pub fn lost(&self, error: EngineError) {
        let _ = self.0.send(SourceNote::Lost(error));
    }

    /// Something changed. It only matters if the audio stops as well.
    pub(crate) fn shaky(&self, error: EngineError) {
        let _ = self.0.send(SourceNote::Shaky(error));
    }
}

/// The recorder's end of the pipe.
pub(crate) struct SourceOutput {
    pub ring: rtrb::Consumer<f32>,
    pub notes: Receiver<SourceNote>,
    pub dropped: Arc<AtomicU64>,
}

/// Makes a pipe. The rate is not known yet, so it has room for the fastest.
pub(crate) fn pipe() -> (SourceSink, SourceReporter, SourceOutput) {
    let (producer, consumer) = rtrb::RingBuffer::new(BUFFER_SECONDS * 192_000);
    let (sender, receiver) = channel();
    let dropped = Arc::new(AtomicU64::new(0));
    (
        SourceSink { ring: producer, dropped: dropped.clone() },
        SourceReporter(sender),
        SourceOutput { ring: consumer, notes: receiver, dropped },
    )
}

/// Something that produces audio.
///
/// The recorder calls `open` and `close` from one thread of its own. `close`
/// may be followed by another `open`.
pub trait AudioSource: Send {
    /// Opens the source and starts delivering to `sink`, on any thread.
    fn open(&mut self, sink: SourceSink, reporter: SourceReporter) -> Result<Opened>;

    /// Stops delivery and lets go of the device.
    fn close(&mut self);

    /// Picks another device. `None` is the system default.
    fn select(&mut self, _device_id: Option<String>) {}

    /// True when `open` would now give a different device than the open one,
    /// for instance because the system default changed.
    fn is_stale(&self) -> bool {
        false
    }

    /// True when the device `open` would use is Bluetooth. Such a microphone is
    /// never held open between recordings.
    fn is_bluetooth(&self) -> bool {
        false
    }
}

/// Plays a WAV file as if it were a microphone. After the last sample it gives
/// quiet room noise, as a real microphone would, until it is closed. Opening it
/// again starts over.
pub struct WavSource {
    audio: Arc<WavData>,
    speed: f32,
    running: Option<(Arc<AtomicBool>, JoinHandle<()>)>,
}

impl WavSource {
    /// `speed` 1.0 plays in real time, 4.0 is four times faster, 0 means as
    /// fast as the recorder can take it.
    pub fn new(path: impl AsRef<Path>, speed: f32) -> Result<Self> {
        Ok(Self::from_data(read_wav_data(path.as_ref())?, speed))
    }

    /// Interleaved samples from memory.
    pub fn from_samples(interleaved: Vec<f32>, sample_rate: u32, channels: u16, speed: f32) -> Self {
        Self::from_data(WavData { sample_rate, channels: channels.max(1), interleaved }, speed)
    }

    fn from_data(audio: WavData, speed: f32) -> Self {
        Self { audio: Arc::new(audio), speed, running: None }
    }
}

impl AudioSource for WavSource {
    fn open(&mut self, sink: SourceSink, _reporter: SourceReporter) -> Result<Opened> {
        self.close();
        let stop = Arc::new(AtomicBool::new(false));
        let (audio, speed, stopped) = (self.audio.clone(), self.speed, stop.clone());
        let thread = std::thread::spawn(move || play(&audio, speed, sink, &stopped));
        self.running = Some((stop, thread));
        Ok(Opened {
            sample_rate: self.audio.sample_rate,
            name: "Audio file".into(),
            bluetooth: false,
            fallback: false,
        })
    }

    fn close(&mut self) {
        if let Some((stop, thread)) = self.running.take() {
            stop.store(true, Ordering::SeqCst);
            let _ = thread.join();
        }
    }
}

impl Drop for WavSource {
    fn drop(&mut self) {
        self.close();
    }
}

fn play(audio: &WavData, speed: f32, mut sink: SourceSink, stop: &AtomicBool) {
    // 10 ms at a time, like most sound cards.
    let frames = (audio.sample_rate as usize / 100).max(1);
    let block = frames * usize::from(audio.channels);
    let mut noise = 1u32;
    let mut hiss: Vec<f32> = Vec::with_capacity(block);
    let mut blocks = audio.interleaved.chunks(block);
    let mut due = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        let (data, pace) = match blocks.next() {
            Some(data) => (data, speed),
            None => {
                hiss.clear();
                hiss.extend((0..block).map(|_| {
                    noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    // About -70 dB: more than a muted microphone, less than a voice.
                    (noise as f32 / u32::MAX as f32 - 0.5) * 0.001
                }));
                (&hiss[..], speed.max(1.0))
            }
        };
        if pace > 0.0 {
            due += Duration::from_secs_f32(0.01 / pace);
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
        } else {
            due = Instant::now();
        }
        while sink.room() < frames && !stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        sink.audio(data, audio.channels);
    }
}

/// Guards against sources that report nonsense.
pub(crate) fn sane_rate(rate: u32) -> u32 {
    if (4_000..=768_000).contains(&rate) {
        rate
    } else {
        SAMPLE_RATE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(output: &mut SourceOutput) -> Vec<f32> {
        let n = output.ring.slots();
        output.ring.read_chunk(n).unwrap().into_iter().collect()
    }

    #[test]
    fn mixes_any_channel_count_to_mono() {
        for channels in 1..=8u16 {
            let (mut sink, _reporter, mut output) = pipe();
            let frame: Vec<f32> = (0..channels).map(|c| if c == 0 { 0.8 } else { 0.0 }).collect();
            sink.audio(&frame.repeat(10), channels);
            let got = drain(&mut output);
            assert_eq!(got.len(), 10);
            assert!(got.iter().all(|s| (s - 0.8 / f32::from(channels)).abs() < 1e-6));
        }
    }

    #[test]
    fn a_full_buffer_drops_audio_instead_of_blocking() {
        let (mut sink, _reporter, output) = pipe();
        let second = vec![0.1; 192_000];
        for _ in 0..BUFFER_SECONDS + 1 {
            sink.audio(&second, 1);
        }
        assert_eq!(output.dropped.load(Ordering::Relaxed), 192_000);
    }

    #[test]
    fn broken_samples_become_silence() {
        let (mut sink, _reporter, mut output) = pipe();
        sink.audio(&[f32::NAN, f32::INFINITY, 3.0, -0.5], 1);
        assert_eq!(drain(&mut output), [0.0, 0.0, 1.0, -0.5]);
    }

    #[test]
    fn a_file_plays_whole_then_goes_on_quietly() {
        let input: Vec<f32> = (0..48_000).map(|i| (i % 100) as f32 / 200.0).collect();
        let mut source = WavSource::from_samples(input.clone(), 48_000, 1, 0.0);
        let (sink, reporter, mut output) = pipe();
        assert_eq!(source.open(sink, reporter).unwrap().sample_rate, 48_000);
        std::thread::sleep(Duration::from_millis(200));
        source.close();
        let got = drain(&mut output);
        assert!(got.len() > input.len());
        assert_eq!(got[..input.len()], input[..]);
        assert!(got[input.len()..].iter().all(|s| s.abs() <= 0.0005));
    }
}
