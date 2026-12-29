//! Records one dictation at a time, from any source to 16 kHz mono.
//!
//! ```text
//! audio thread        recorder thread                          decoder
//! source --ring--> resample -> pre-roll -> WAV on disk
//!                                      \-> tap ---------------> Live
//!                                      \-> level meter -> events
//! ```
//!
//! The audio thread only copies samples into a ring buffer. Everything that can
//! wait or allocate happens on the recorder thread.

use crate::devices::{lost, MicrophoneSource};
use crate::level::LevelMeter;
use crate::resample::Resampler;
use crate::source::{pipe, sane_rate, AudioSource, Opened, SourceNote, SourceOutput};
use crate::spool::SpoolWriter;
use crate::{EngineError, ErrorKind, Result, SAMPLE_RATE};
use serde::Serialize;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Number of bars in [`Level::bands`].
pub const BANDS: usize = 16;

/// Loudness for the bar on screen, about 30 times a second. Values are 0..1
/// and already scaled so that normal speech fills most of the range.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Level {
    pub rms: f32,
    pub bands: [f32; BANDS],
}

#[derive(Debug, Clone)]
pub enum RecorderEvent {
    /// Audio is arriving: play the start sound and show `listening`. Comes once
    /// per recording. A Bluetooth headset can take a second or two to get here.
    Started,
    /// The chosen microphone is missing, so the default one is used. Comes
    /// before `Started`. `using` is the name of the microphone in use.
    Fallback { using: String },
    Level(Level),
    /// The recording gets close to its longest length.
    NearLimit { remaining: Duration },
    /// The longest length was reached. Recording has stopped by itself; call
    /// [`Recorder::stop`] to collect it.
    LimitReached,
    /// The microphone is open but has given nothing but silence so far. It is
    /// usually muted, or the wrong one is chosen. Recording goes on, and
    /// [`RecorderEvent::SoundBack`] follows if sound appears.
    MicSilent { name: String },
    SoundBack,
    /// The microphone went away or never delivered anything. Audio up to here
    /// is safe; call [`Recorder::stop`] to collect it.
    MicLost(EngineError),
    /// The recording cannot be saved, usually because the disk is full. It goes
    /// on in memory and can still be transcribed.
    NotSaved(EngineError),
}

/// Gets recorder events on a background thread. Return quickly, and do not call
/// the recorder from inside it.
pub type EventSink = Arc<dyn Fn(RecorderEvent) + Send + Sync>;

/// Gets 16 kHz mono audio as it is recorded, on a background thread.
pub type AudioTap = Box<dyn FnMut(&[f32]) + Send>;

#[derive(Debug, Clone)]
pub struct RecorderConfig {
    /// `Microphone::id`, or `None` for the system default.
    pub device_id: Option<String>,
    /// Folder for the WAV files. Created if missing.
    pub spool_dir: PathBuf,
    /// Longest recording. Default 20 minutes.
    pub max_duration: Duration,
    /// When to send [`RecorderEvent::NearLimit`]. Default 19 minutes.
    pub warn_at: Duration,
    /// How much audio from before [`Recorder::start`] to keep when the
    /// microphone was already open through [`Recorder::open`]. Default 300 ms.
    pub pre_roll: Duration,
    /// How long [`Recorder::stop`] goes on recording, so that the last syllable
    /// is not cut. Default 150 ms.
    pub tail: Duration,
    /// Silence before [`RecorderEvent::MicSilent`]. Default 4 seconds.
    pub silent_after: Duration,
}

impl RecorderConfig {
    pub fn new(spool_dir: impl Into<PathBuf>) -> Self {
        Self {
            device_id: None,
            spool_dir: spool_dir.into(),
            max_duration: Duration::from_secs(20 * 60),
            warn_at: Duration::from_secs(19 * 60),
            pre_roll: Duration::from_millis(300),
            tail: Duration::from_millis(150),
            silent_after: Duration::from_secs(4),
        }
    }
}

/// A finished recording. The WAV stays on disk until [`Recording::delete`].
#[derive(Debug, Clone)]
pub struct Recording {
    /// 16 kHz mono 16-bit WAV.
    pub path: PathBuf,
    pub duration: Duration,
    /// Name of the microphone that was used.
    pub microphone: String,
    /// The microphone never gave anything but silence.
    pub silent: bool,
    /// Audio that got lost because the computer was too busy to take it in.
    /// Zero on any healthy computer; worth a line in the log otherwise.
    pub missed: Duration,
    /// Set when the microphone went away before `stop`. What was said up to
    /// then is in the recording, so transcribe it as usual.
    pub interrupted: Option<EngineError>,
    /// Set when the file is missing or incomplete, usually because the disk is
    /// full. The live transcription still has all of the audio.
    pub not_saved: Option<EngineError>,
}

impl Recording {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn delete(self) {
        let _ = crate::files::remove_file_patiently(&self.path);
    }
}

/// `start` never takes longer than this, whatever the driver does.
const START_TIMEOUT: Duration = Duration::from_secs(5);
/// An open source that gives no audio for this long is gone. Real microphones
/// deliver 50 to 100 blocks a second, silent or not.
const STALL: Duration = Duration::from_millis(1_500);
/// The first block may take longer, because headsets switch profile first. This
/// counts from the moment the recording was asked for.
const FIRST_AUDIO: Duration = Duration::from_millis(4_800);
/// But an open source gets at least this long, however slowly it opened.
const FIRST_AUDIO_AT_LEAST: Duration = Duration::from_millis(1_500);
/// After a warning from the driver, audio has this long to prove it wrong.
const SHAKY: Duration = Duration::from_millis(500);
/// A Bluetooth headset that gives zeros counts as ready after this long.
const ZEROS_GRACE: Duration = Duration::from_millis(1_500);
/// Peak below this is a muted microphone. Even a quiet room is louder.
const SILENT_PEAK: f32 = 4.0 / 32_768.0;
/// How often the recorder thread looks for audio.
const POLL: Duration = Duration::from_millis(8);
/// The same while the microphone is only held open.
const POLL_IDLE: Duration = Duration::from_millis(40);

enum Command {
    Open(Sender<Result<()>>),
    Close,
    Start(Option<AudioTap>, Sender<Result<()>>),
    Stop { tail: Duration, reply: Sender<Result<Recording>> },
    Select(Option<String>),
}

#[derive(Default)]
struct Shared {
    recording: AtomicBool,
    samples: AtomicU64,
}

/// Records one dictation at a time.
///
/// The methods block, so call them from a background thread. `start` returns
/// when the device is open, usually after 20 to 200 ms; audio is there when
/// [`RecorderEvent::Started`] arrives.
pub struct Recorder {
    config: RecorderConfig,
    events: EventSink,
    make_source: Box<dyn Fn() -> Option<Box<dyn AudioSource>> + Send + Sync>,
    worker: Option<Sender<Command>>,
    shared: Arc<Shared>,
}

impl Recorder {
    /// Records from a real microphone. Does not touch the device yet.
    pub fn microphone(config: RecorderConfig, events: EventSink) -> Self {
        Self::build(
            config,
            events,
            Box::new(|| Some(Box::new(MicrophoneSource::default()) as Box<dyn AudioSource>)),
        )
    }

    /// Records from any source, for tests and for `UTTERED_FAKE_AUDIO`.
    pub fn with_source(
        source: Box<dyn AudioSource>,
        config: RecorderConfig,
        events: EventSink,
    ) -> Self {
        let slot = std::sync::Mutex::new(Some(source));
        Self::build(
            config,
            events,
            Box::new(move || slot.lock().ok().and_then(|mut slot| slot.take())),
        )
    }

    fn build(
        config: RecorderConfig,
        events: EventSink,
        make_source: Box<dyn Fn() -> Option<Box<dyn AudioSource>> + Send + Sync>,
    ) -> Self {
        Self { config, events, make_source, worker: None, shared: Arc::default() }
    }

    /// Opens the microphone ahead of time and keeps the last 300 ms in memory,
    /// so that `start` is instant. Nothing is written to disk. The system shows
    /// its microphone light from here on.
    ///
    /// Does nothing for a Bluetooth microphone: holding it open would keep the
    /// headset in phone quality for everything else.
    pub fn open(&mut self) -> Result<()> {
        self.ask(Command::Open, START_TIMEOUT).unwrap_or_else(|| Err(no_answer()))
    }

    /// Lets go of the microphone. A running recording is not affected.
    pub fn close(&mut self) {
        if let Some(worker) = &self.worker {
            let _ = worker.send(Command::Close);
        }
    }

    /// Starts a recording, opening the microphone first if needed. `tap` gets
    /// the audio as it comes in.
    ///
    /// Fails within 5 seconds at the latest. A failed start leaves nothing
    /// behind, so it can be tried again.
    pub fn start(&mut self, tap: Option<AudioTap>) -> Result<()> {
        self.ask(|reply| Command::Start(tap, reply), START_TIMEOUT).unwrap_or_else(|| {
            // The thread hangs inside a driver. Leave it behind; it cleans up
            // after itself if it ever comes back.
            self.worker = None;
            self.shared = Arc::default();
            Err(no_answer())
        })
    }

    /// Ends the recording after [`RecorderConfig::tail`]. All audio has gone
    /// through the tap when this returns. Also works after `LimitReached` and
    /// `MicLost`.
    pub fn stop(&mut self) -> Result<Recording> {
        self.finish(self.config.tail)
    }

    /// Ends the recording at once. The WAV is kept so that the cancel can be
    /// undone; delete it when that is no longer possible.
    pub fn cancel(&mut self) -> Result<Recording> {
        self.finish(Duration::ZERO)
    }

    fn finish(&mut self, tail: Duration) -> Result<Recording> {
        if self.worker.is_none() {
            return Err(not_recording());
        }
        // Longer than any virus scanner holds the file for the rename.
        self.ask(|reply| Command::Stop { tail, reply }, Duration::from_secs(15))
            .unwrap_or_else(|| Err(no_answer()))
    }

    /// True from a successful `start` until `stop` or `cancel`, also after the
    /// limit was reached or the microphone was lost.
    pub fn is_recording(&self) -> bool {
        self.shared.recording.load(Ordering::SeqCst)
    }

    /// Length of the current or last recording.
    pub fn elapsed(&self) -> Duration {
        samples_to_time(self.shared.samples.load(Ordering::Relaxed))
    }

    /// Switches microphone. Takes effect at the next `open` or `start`.
    pub fn set_device(&mut self, device_id: Option<String>) {
        self.config.device_id = device_id.clone();
        if let Some(worker) = &self.worker {
            let _ = worker.send(Command::Select(device_id));
        }
    }

    /// Sends a command and waits for its answer. `None` when none came in time.
    fn ask<T>(
        &mut self,
        command: impl FnOnce(Sender<Result<T>>) -> Command,
        patience: Duration,
    ) -> Option<Result<T>> {
        let (reply, answer) = channel();
        if self.worker.is_none() {
            let Some(mut source) = (self.make_source)() else {
                return Some(Err(no_answer()));
            };
            source.select(self.config.device_id.clone());
            let (sender, receiver) = channel();
            let worker = Worker {
                config: self.config.clone(),
                events: self.events.clone(),
                shared: self.shared.clone(),
                source,
                open: None,
                hold: false,
                take: None,
            };
            let spawned = std::thread::Builder::new()
                .name("uttered-recorder".into())
                .spawn(move || worker.run(&receiver));
            if let Err(e) = spawned {
                return Some(Err(no_answer().with_detail(e)));
            }
            self.worker = Some(sender);
        }
        let sent = self.worker.as_ref()?.send(command(reply)).is_ok();
        let result = answer.recv_timeout(patience);
        if !sent || matches!(result, Err(RecvTimeoutError::Disconnected)) {
            // The thread is gone, which only a panic can do. Start a new one next time.
            self.worker = None;
            self.shared = Arc::default();
        }
        result.ok()
    }
}

fn samples_to_time(samples: u64) -> Duration {
    Duration::from_micros(samples * 1_000_000 / u64::from(SAMPLE_RATE))
}

fn time_to_samples(time: Duration) -> u64 {
    (time.as_secs_f64() * f64::from(SAMPLE_RATE)).round() as u64
}

fn no_answer() -> EngineError {
    EngineError::new(
        ErrorKind::MicBlocked,
        "The microphone did not answer. Unplug it and plug it in again, or choose another one in settings.",
    )
}

fn not_recording() -> EngineError {
    EngineError::new(ErrorKind::Internal, "Nothing is being recorded.")
}

/// The recorder thread and everything it owns.
struct Worker {
    config: RecorderConfig,
    events: EventSink,
    shared: Arc<Shared>,
    source: Box<dyn AudioSource>,
    open: Option<OpenSource>,
    /// Keep the source open between recordings.
    hold: bool,
    take: Option<Take>,
}

struct OpenSource {
    about: Opened,
    output: SourceOutput,
    resampler: Option<Resampler>,
    meter: LevelMeter,
    /// The most recent audio while nothing is being recorded.
    recent: VecDeque<f32>,
    opened_at: Instant,
    /// When to stop hoping for the first block.
    give_up_at: Instant,
    last_audio: Option<Instant>,
    /// The driver complained at this time and may be right.
    shaky: Option<(Instant, EngineError)>,
    gone: Option<EngineError>,
}

/// One recording in progress.
struct Take {
    tap: Option<AudioTap>,
    spool: Option<SpoolWriter>,
    path: PathBuf,
    not_saved: Option<EngineError>,
    microphone: String,
    samples: u64,
    /// Count of the source's lost samples when this recording began.
    dropped_before: u64,
    missed: Duration,
    /// Loudest sample so far.
    peak: f32,
    announced: bool,
    warned: bool,
    silent_reported: bool,
    /// Set when no more audio is taken: limit reached or microphone lost.
    ended: bool,
    interrupted: Option<EngineError>,
    stopping: Option<Stopping>,
}

struct Stopping {
    until_samples: u64,
    until: Instant,
    reply: Sender<Result<Recording>>,
}

impl Worker {
    fn run(mut self, commands: &Receiver<Command>) {
        loop {
            let command = if self.open.is_some() || self.take.is_some() {
                let poll = if self.take.is_some() { POLL } else { POLL_IDLE };
                commands.recv_timeout(poll)
            } else {
                commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match command {
                Ok(command) => self.obey(command),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.pump();
            self.finish_if_due();
        }
        // The app is going away. Keep what was said.
        self.source.close();
        if let Some(spool) = self.take.take().and_then(|t| t.spool) {
            let _ = spool.finish();
        }
    }

    fn emit(&self, event: RecorderEvent) {
        (self.events)(event);
    }

    fn obey(&mut self, command: Command) {
        match command {
            Command::Open(reply) => {
                let result = if self.source.is_bluetooth() {
                    Ok(())
                } else {
                    self.hold = true;
                    self.ensure_open()
                };
                if result.is_err() {
                    self.hold = false;
                }
                if reply.send(result).is_err() {
                    self.hold = false;
                    self.close_if_idle();
                }
            }
            Command::Close => {
                self.hold = false;
                self.close_if_idle();
            }
            Command::Select(device) => {
                self.config.device_id = device.clone();
                self.source.select(device);
            }
            Command::Start(tap, reply) => {
                let result = self.start(tap);
                if reply.send(result).is_err() {
                    // The caller gave up waiting. Nobody will ever stop this one.
                    if let Some(spool) = self.take.take().and_then(|t| t.spool) {
                        spool.discard();
                    }
                    self.shared.recording.store(false, Ordering::SeqCst);
                    self.close_source();
                }
            }
            Command::Stop { tail, reply } => match &mut self.take {
                None => {
                    let _ = reply.send(Err(not_recording()));
                }
                Some(take) => {
                    let now = Instant::now();
                    take.stopping = Some(Stopping {
                        until_samples: take.samples + time_to_samples(tail),
                        // Audio arrives a little late, but never wait for long.
                        until: now + tail + tail.min(Duration::from_millis(120)),
                        reply,
                    });
                }
            },
        }
    }

    fn close_source(&mut self) {
        self.source.close();
        self.open = None;
    }

    fn close_if_idle(&mut self) {
        if self.take.is_none() {
            self.close_source();
        }
    }

    /// Opens the source, or checks that the open one still is the right one.
    fn ensure_open(&mut self) -> Result<()> {
        // Notice a device that vanished while nobody was looking.
        self.pump();
        let healthy = self.open.as_ref().is_some_and(|open| {
            open.gone.is_none()
                && open.shaky.is_none()
                && open.last_audio.unwrap_or(open.opened_at).elapsed() < STALL
        });
        if healthy && !self.source.is_stale() {
            return Ok(());
        }
        self.close_source();
        let mut attempt = 0;
        loop {
            let (sink, reporter, output) = pipe();
            match self.source.open(sink, reporter) {
                Ok(about) => {
                    let rate = sane_rate(about.sample_rate);
                    self.open = Some(OpenSource {
                        about,
                        output,
                        resampler: Resampler::new(rate),
                        meter: LevelMeter::new(),
                        recent: VecDeque::new(),
                        opened_at: Instant::now(),
                        give_up_at: Instant::now() + FIRST_AUDIO,
                        last_audio: None,
                        shaky: None,
                        gone: None,
                    });
                    return Ok(());
                }
                // Another app may be letting go of it right now.
                Err(e) if e.kind() == ErrorKind::MicBlocked && attempt < 2 => {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(250));
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn start(&mut self, tap: Option<AudioTap>) -> Result<()> {
        if self.take.is_some() {
            return Err(EngineError::new(ErrorKind::Busy, "A recording is already running."));
        }
        let asked = Instant::now();
        self.ensure_open()?;
        let Some(open) = &mut self.open else { return Err(no_answer()) };

        let mut take = Take {
            tap,
            spool: None,
            path: self.config.spool_dir.clone(),
            not_saved: None,
            microphone: open.about.name.clone(),
            samples: 0,
            dropped_before: open.output.dropped.load(Ordering::Relaxed),
            missed: Duration::ZERO,
            peak: 0.0,
            announced: false,
            warned: false,
            silent_reported: false,
            ended: false,
            interrupted: None,
            stopping: None,
        };
        let mut events = Vec::new();
        if open.about.fallback {
            events.push(RecorderEvent::Fallback { using: open.about.name.clone() });
        }
        match SpoolWriter::create(&self.config.spool_dir) {
            Ok(spool) => {
                take.path = spool.path().to_path_buf();
                take.spool = Some(spool);
            }
            Err(e) => events.push(take.save_failed(&e)),
        }
        self.shared.samples.store(0, Ordering::Relaxed);
        self.shared.recording.store(true, Ordering::SeqCst);

        // The pre-roll: what was said just before the key went down.
        let keep = time_to_samples(self.config.pre_roll) as usize;
        let skip = open.recent.len().saturating_sub(keep);
        let before: Vec<f32> = open.recent.drain(..).skip(skip).collect();
        open.opened_at = Instant::now();
        open.give_up_at = (asked + FIRST_AUDIO).max(open.opened_at + FIRST_AUDIO_AT_LEAST);
        self.take = Some(take);
        for event in events {
            self.emit(event);
        }
        self.record(&before);
        Ok(())
    }

    /// Moves audio from the ring to wherever it belongs, and watches over the
    /// source.
    fn pump(&mut self) {
        let Some(open) = &mut self.open else { return };

        let available = open.output.ring.slots();
        let mut pcm = Vec::new();
        if available > 0 {
            if let Ok(chunk) = open.output.ring.read_chunk(available) {
                let (first, second) = chunk.as_slices();
                match &mut open.resampler {
                    Some(resampler) => {
                        resampler.process(first, &mut pcm);
                        resampler.process(second, &mut pcm);
                    }
                    None => {
                        pcm.extend_from_slice(first);
                        pcm.extend_from_slice(second);
                    }
                }
                chunk.commit_all();
            }
            open.last_audio = Some(Instant::now());
            if open.shaky.as_ref().is_some_and(|(since, _)| since.elapsed() > SHAKY) {
                // Audio went on long after the complaint.
                open.shaky = None;
            }
        }
        while let Ok(note) = open.output.notes.try_recv() {
            match note {
                SourceNote::Lost(error) => open.gone = Some(error),
                SourceNote::Shaky(error) => {
                    open.shaky.get_or_insert((Instant::now(), error));
                }
            }
        }
        if open.gone.is_none() {
            open.gone = open.trouble();
        }
        let gone = open.gone.clone();

        if !pcm.is_empty() {
            self.record(&pcm);
        }
        if let Some(error) = gone {
            self.source_gone(error);
        }
    }

    /// Takes finished 16 kHz audio: into the recording, or into the pre-roll.
    fn record(&mut self, pcm: &[f32]) {
        let Some(open) = &mut self.open else { return };
        let mut events = Vec::new();
        open.meter.push(pcm, |level| events.push(RecorderEvent::Level(level)));

        let Some(take) = self.take.as_mut().filter(|t| !t.ended) else {
            let keep = time_to_samples(self.config.pre_roll) as usize;
            open.recent.extend(pcm);
            let extra = open.recent.len().saturating_sub(keep);
            open.recent.drain(..extra);
            return;
        };

        let limit = time_to_samples(self.config.max_duration);
        let room = (limit - take.samples.min(limit)) as usize;
        let pcm = &pcm[..pcm.len().min(room)];
        take.samples += pcm.len() as u64;
        let dropped = open.output.dropped.load(Ordering::Relaxed) - take.dropped_before;
        take.missed = Duration::from_secs_f64(dropped as f64 / f64::from(open.about.sample_rate.max(1)));
        take.peak = pcm.iter().fold(take.peak, |peak, s| peak.max(s.abs()));
        self.shared.samples.store(take.samples, Ordering::Relaxed);

        if let Some(spool) = &mut take.spool {
            if let Err(e) = spool.write(pcm) {
                // Keep what is on disk; it is still a readable recording.
                if let Some(spool) = take.spool.take() {
                    let _ = spool.finish();
                }
                events.push(take.save_failed(&e));
            }
        }
        if let Some(tap) = &mut take.tap {
            if !pcm.is_empty() {
                tap(pcm);
            }
        }

        if !take.announced {
            // A headset that switches profile sends zeros first. Do not tell the
            // person to speak while nothing is heard.
            let waking = open.about.bluetooth
                && take.peak == 0.0
                && open.opened_at.elapsed() < ZEROS_GRACE;
            if !pcm.is_empty() && !waking {
                take.announced = true;
                // First the start, then the levels that belong to it.
                events.insert(0, RecorderEvent::Started);
            }
        }
        if take.samples >= time_to_samples(self.config.silent_after)
            && take.peak < SILENT_PEAK
            && !take.silent_reported
        {
            take.silent_reported = true;
            events.push(RecorderEvent::MicSilent { name: take.microphone.clone() });
        }
        if take.silent_reported && take.peak >= SILENT_PEAK {
            take.silent_reported = false;
            events.push(RecorderEvent::SoundBack);
        }
        if !take.warned && take.samples >= time_to_samples(self.config.warn_at) {
            take.warned = true;
            let remaining = samples_to_time(limit - take.samples);
            events.push(RecorderEvent::NearLimit { remaining });
        }
        if take.samples >= limit {
            take.ended = true;
            events.push(RecorderEvent::LimitReached);
        }
        for event in events {
            self.emit(event);
        }
    }

    fn source_gone(&mut self, error: EngineError) {
        self.close_source();
        self.hold = false;
        if let Some(take) = self.take.as_mut().filter(|t| !t.ended) {
            take.ended = true;
            take.interrupted = Some(error.clone());
            self.emit(RecorderEvent::MicLost(error));
        }
    }

    fn finish_if_due(&mut self) {
        let due = self.take.as_ref().is_some_and(|take| {
            take.stopping.as_ref().is_some_and(|s| {
                take.ended || take.samples >= s.until_samples || Instant::now() >= s.until
            })
        });
        if !due {
            return;
        }
        let Some(mut take) = self.take.take() else { return };
        // Release the tap first: the live transcription waits for that.
        take.tap = None;
        if self.hold {
            // Audio from here on is the pre-roll of the next recording.
        } else {
            self.close_source();
        }
        if let Some(spool) = take.spool.take() {
            match spool.finish() {
                Ok(path) => take.path = path,
                Err(e) => {
                    let event = take.save_failed(&e);
                    self.emit(event);
                }
            }
        }
        self.shared.recording.store(false, Ordering::SeqCst);
        if let Some(stopping) = take.stopping.take() {
            let _ = stopping.reply.send(Ok(Recording {
                path: take.path,
                duration: samples_to_time(take.samples),
                microphone: take.microphone,
                silent: take.peak < SILENT_PEAK,
                missed: take.missed,
                interrupted: take.interrupted,
                not_saved: take.not_saved,
            }));
        }
    }
}

impl OpenSource {
    /// Decides whether the source is gone although it did not say so.
    fn trouble(&self) -> Option<EngineError> {
        let quiet = self.last_audio.unwrap_or(self.opened_at).elapsed();
        if let Some((since, error)) = &self.shaky {
            if since.elapsed() > SHAKY && quiet > SHAKY {
                return Some(error.clone());
            }
        }
        if self.last_audio.is_some() {
            (quiet > STALL).then(|| lost(&self.about.name).with_detail("the audio stopped"))
        } else {
            (Instant::now() > self.give_up_at)
                .then(|| no_answer().with_detail("no audio after opening"))
        }
    }
}

impl Take {
    fn save_failed(&mut self, error: &std::io::Error) -> RecorderEvent {
        let full = error.kind() == std::io::ErrorKind::StorageFull;
        let error = if full {
            EngineError::new(
                ErrorKind::DiskFull,
                "The disk is full, so this recording cannot be saved. Your words are still transcribed.",
            )
        } else {
            EngineError::new(
                ErrorKind::Io,
                "This recording cannot be saved. Your words are still transcribed.",
            )
        }
        .with_detail(error);
        self.not_saved = Some(error.clone());
        RecorderEvent::NotSaved(error)
    }
}
