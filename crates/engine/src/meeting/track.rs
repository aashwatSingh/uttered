//! One side of a meeting: from devices that come and go to one file that is as
//! long as the meeting.

use super::blank::{Blanker, Blanks};
use super::clock::MeetingClock;
use super::inputs::{FileInput, Input, Inputs, Microphone};
use super::pieces::{Cutter, Piece};
use super::timeline::{Lane, Timeline};
use super::wavfile::{repair_recording, to_ms, TrackWriter};
use crate::level::LevelMeter;
use crate::resample::Resampler;
use crate::source::{sane_rate, SourceNote};
use crate::{EngineError, ErrorKind, Result, SAMPLE_RATE};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The track is written this long after it was heard. Then it is known whether
/// a dictation was about to begin, and late sound has found its place.
const DELAY: Duration = Duration::from_millis(500);
/// Silent before and after a dictation.
const AROUND: Duration = Duration::from_millis(300);
const POLL: Duration = Duration::from_millis(20);
/// How often to look for devices that came or went.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// A microphone that gives nothing for this long is gone.
const GONE: Duration = Duration::from_millis(1_500);
/// The first sound may take longer, because headsets switch profile first.
const FIRST_SOUND: Duration = Duration::from_millis(4_800);
/// An output that nobody uses any more is closed after this.
const UNUSED: Duration = Duration::from_secs(60);
/// A shorter gap is not worth a word.
const SHORT_GAP: Duration = Duration::from_secs(1);
/// Peak below this is no signal. Even a quiet room is louder.
const SILENT_PEAK: f32 = 4.0 / 32_768.0;
/// Starting and stopping never take longer, whatever a driver does.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 5 });

/// What to record.
#[derive(Debug, Clone)]
pub enum TrackSource {
    /// The microphone with this [`crate::Microphone::id`], or the default one.
    /// Falls back to the default while the chosen one is missing.
    Microphone { device: Option<String> },
    /// Everything that the computer plays, on every output in use. Windows only.
    ComputerSound,
    /// A WAV file, played once at the pace of the clock, then silence. For
    /// tests.
    File { path: PathBuf },
}

#[derive(Debug, Clone)]
pub struct TrackConfig {
    /// The WAV file to write. Must not exist yet.
    pub file: PathBuf,
    /// Silences the track during dictations. `None` for the other side.
    pub blank: Option<Blanker>,
    /// Longest piece for the recogniser.
    pub longest_piece: f32,
}

impl TrackConfig {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self { file: file.into(), blank: None, longest_piece: 20.0 }
    }
}

#[derive(Debug, Clone)]
pub enum TrackEvent {
    /// Ready to be recognised. Its sound is in the file.
    Piece(Piece),
    /// The device went away and nothing has taken its place yet.
    Lost { at_ms: u64, error: EngineError },
    /// Recording again. In between, the file is silent.
    Gap { from_ms: u64, to_ms: u64 },
    /// The file cannot be written any more, and the track has ended. What is on
    /// disk is good.
    NotSaved(EngineError),
}

/// Gets the events of a track on the track's own thread. Return quickly.
pub type TrackEvents = Arc<dyn Fn(TrackEvent) + Send + Sync>;

/// The state of a track. Ask as often as you like.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackStatus {
    /// Loudness for the meter, 0..1.
    pub level: f32,
    pub talking: bool,
    /// When somebody last spoke.
    pub last_speech_ms: Option<u64>,
    /// There was a signal at some time. It need not have been speech.
    pub heard: bool,
    /// The device is gone.
    pub lost: bool,
    /// Everything said before this moment has been handed out in pieces.
    pub settled_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackEnd {
    pub duration_ms: u64,
    /// Sound that was lost because the computer was too busy.
    pub missed: Duration,
    /// The track did not end by itself: its file could not be written, or a
    /// driver hangs. The file may hold more than was handed out in pieces, so
    /// what is to be written down has to be cut from it again.
    pub cut_short: bool,
}

const NEVER: u64 = u64::MAX;

#[derive(Default)]
struct Shared {
    level: AtomicU32,
    talking: AtomicBool,
    last_speech: AtomicU64,
    heard: AtomicBool,
    lost: AtomicBool,
    settled: AtomicU64,
    /// Nobody waits for this track any more. It must leave the file alone.
    left_behind: AtomicBool,
}

/// A track that is being recorded. Dropping it ends it like [`Track::stop`], but
/// without waiting.
pub struct Track {
    shared: Arc<Shared>,
    stop: Sender<Sender<TrackEnd>>,
    file: PathBuf,
}

impl Track {
    /// Opens the device and starts to record. Takes 5 seconds at most. When it
    /// fails, no file is left.
    pub fn start(
        source: TrackSource,
        clock: &MeetingClock,
        config: TrackConfig,
        events: TrackEvents,
    ) -> Result<Self> {
        let inputs: Box<dyn Inputs> = match source {
            TrackSource::Microphone { device } => Box::new(Microphone::new(device)),
            TrackSource::File { path } => Box::new(FileInput::new(&path, clock.speed())?),
            #[cfg(windows)]
            TrackSource::ComputerSound => Box::new(super::outputs::Outputs),
            #[cfg(not(windows))]
            TrackSource::ComputerSound => {
                return Err(EngineError::new(
                    ErrorKind::NoOutput,
                    "The other side can only be recorded on Windows.",
                ))
            }
        };
        Self::with(inputs, clock, config, events)
    }

    pub(super) fn with(
        inputs: Box<dyn Inputs>,
        clock: &MeetingClock,
        config: TrackConfig,
        events: TrackEvents,
    ) -> Result<Self> {
        let shared = Arc::new(Shared::default());
        shared.last_speech.store(NEVER, SeqCst);
        let (stop, commands) = channel();
        let (ready, started) = channel();
        let (file, clock, state) = (config.file.clone(), clock.clone(), shared.clone());
        std::thread::Builder::new()
            .name("uttered-track".into())
            .spawn(move || Worker::start(inputs, clock, config, events, state, &ready, &commands))
            .map_err(|e| internal().with_detail(e))?;
        match started.recv_timeout(PATIENCE) {
            Ok(Ok(())) => Ok(Self { shared, stop, file }),
            Ok(Err(error)) => Err(error),
            Err(_) => {
                shared.left_behind.store(true, SeqCst);
                Err(internal().with_detail("the sound device did not answer"))
            }
        }
    }

    pub fn status(&self) -> TrackStatus {
        let s = &self.shared;
        TrackStatus {
            level: f32::from_bits(s.level.load(SeqCst)),
            talking: s.talking.load(SeqCst),
            last_speech_ms: Some(s.last_speech.load(SeqCst)).filter(|at| *at != NEVER),
            heard: s.heard.load(SeqCst),
            lost: s.lost.load(SeqCst),
            settled_ms: s.settled.load(SeqCst),
        }
    }

    /// Writes what is left, hands out the last piece and closes the file. Takes
    /// 5 seconds at most. Also fine after [`TrackEvent::NotSaved`].
    pub fn stop(self) -> Result<TrackEnd> {
        let (reply, end) = channel();
        let asked = self.stop.send(reply).is_ok();
        match end.recv_timeout(PATIENCE) {
            Ok(end) => return Ok(end),
            // The thread is done already: the file could not be written.
            Err(RecvTimeoutError::Disconnected) if asked => {}
            // It hangs inside a driver. Leave it behind.
            _ => self.shared.left_behind.store(true, SeqCst),
        }
        let duration = repair_recording(&self.file)?;
        Ok(TrackEnd { duration_ms: duration.as_millis() as u64, missed: Duration::ZERO, cut_short: true })
    }
}

/// A place in the recording that is not before the moment `when`. The clock said
/// `now` at `asked` or later; how much later nobody knows.
fn not_before(now: u64, asked: Instant, when: Instant, samples: impl Fn(Duration) -> u64) -> u64 {
    let before = samples(asked.saturating_duration_since(when));
    let after = samples(when.saturating_duration_since(asked));
    (now + after).saturating_sub(before)
}

fn internal() -> EngineError {
    EngineError::new(ErrorKind::Internal, "The recording could not start. Try again.")
}

fn not_saved(error: &std::io::Error) -> EngineError {
    let full = error.kind() == std::io::ErrorKind::StorageFull;
    let (kind, message) = if full {
        (ErrorKind::DiskFull, "The disk is full, so the recording has stopped. What was said before is kept.")
    } else {
        (ErrorKind::Io, "The recording cannot be saved any more, so it has stopped. What was said before is kept.")
    };
    EngineError::new(kind, message).with_detail(error)
}

struct Device {
    name: String,
    input: Input,
    lane: Lane,
    resampler: Option<Resampler>,
    opened: Instant,
    last_sound: Option<Instant>,
    /// Nobody uses it since then.
    unused: Option<Instant>,
    /// Somebody played on it and nothing came. Twice in a row, and the stream is
    /// dead: Windows does not say so when its sound service was restarted.
    suspicious: bool,
}

impl Device {
    fn quiet_for(&self) -> Duration {
        self.last_sound.unwrap_or(self.opened).elapsed()
    }

    fn missed(&self) -> Duration {
        let samples = self.input.output.dropped.load(SeqCst);
        Duration::from_secs_f64(samples as f64 / f64::from(self.input.about.sample_rate.max(1)))
    }
}

/// Since when nothing could be recorded.
struct Loss {
    at: u64,
    since: Instant,
    told: bool,
}

/// The track's thread and everything it owns.
struct Worker {
    inputs: Box<dyn Inputs>,
    clock: MeetingClock,
    events: TrackEvents,
    shared: Arc<Shared>,
    devices: Vec<Device>,
    line: Timeline,
    blanker: Option<Blanker>,
    blank_mark: u64,
    blanks: Blanks,
    writer: TrackWriter,
    cutter: Cutter,
    meter: LevelMeter,
    metered: Instant,
    paused: bool,
    loss: Option<Loss>,
    error: Option<EngineError>,
    next_look: Instant,
    missed: Duration,
}

impl Worker {
    fn start(
        inputs: Box<dyn Inputs>,
        clock: MeetingClock,
        config: TrackConfig,
        events: TrackEvents,
        shared: Arc<Shared>,
        ready: &Sender<Result<()>>,
        commands: &Receiver<Sender<TrackEnd>>,
    ) {
        let worker = match Self::open(inputs, clock, &config, events, shared) {
            Ok(worker) => worker,
            Err(error) => {
                let _ = ready.send(Err(error));
                return;
            }
        };
        if ready.send(Ok(())).is_err() || worker.shared.left_behind.load(SeqCst) {
            // The caller gave up waiting.
            drop(worker);
            let _ = std::fs::remove_file(&config.file);
            return;
        }
        worker.run(commands);
    }

    fn open(
        mut inputs: Box<dyn Inputs>,
        clock: MeetingClock,
        config: &TrackConfig,
        events: TrackEvents,
        shared: Arc<Shared>,
    ) -> Result<Self> {
        let cutter = Cutter::new(config.longest_piece, 0)?;
        let found = inputs.find().unwrap_or_default();
        let mut devices = Vec::new();
        let mut error = None;
        for name in found.wanted {
            match open_device(&mut *inputs, name) {
                Ok(device) => devices.push(device),
                Err(e) => error = Some(e),
            }
        }
        if devices.is_empty() {
            return Err(error.unwrap_or_else(|| inputs.nothing()));
        }
        let writer = TrackWriter::create(&config.file).map_err(|e| not_saved(&e))?;
        let mut blanks = Blanks::default();
        let (on, blank_mark) = config.blank.as_ref().map(Blanker::now).unwrap_or_default();
        if on {
            blanks.start(0);
        }
        let now = Instant::now();
        Ok(Self {
            inputs,
            clock,
            events,
            shared,
            devices,
            line: Timeline::default(),
            blanker: config.blank.clone(),
            blank_mark,
            blanks,
            writer,
            cutter,
            meter: LevelMeter::new(),
            metered: now,
            paused: false,
            loss: None,
            error: None,
            next_look: now + LOOK_EVERY,
            missed: Duration::ZERO,
        })
    }

    fn run(mut self, commands: &Receiver<Sender<TrackEnd>>) {
        loop {
            let command = commands.recv_timeout(POLL);
            if self.shared.left_behind.load(SeqCst) {
                return self.writer.leave();
            }
            let reply = match command {
                Ok(reply) => Some(reply),
                Err(RecvTimeoutError::Timeout) => None,
                // The app is going away. Keep what was said.
                Err(RecvTimeoutError::Disconnected) => {
                    let _ = self.finish();
                    return;
                }
            };
            let result = if reply.is_some() { self.finish() } else { self.turn() };
            if let Err(error) = result {
                self.devices.clear();
                let _ = self.writer.sync();
                (self.events)(TrackEvent::NotSaved(not_saved(&error)));
                return;
            }
            if let Some(reply) = reply {
                let duration_ms = to_ms(self.line.base());
                let _ = reply.send(TrackEnd { duration_ms, missed: self.missed, cut_short: false });
                return;
            }
        }
    }

    /// A real duration, in samples of the recording.
    fn samples(&self, time: Duration) -> u64 {
        (time.as_secs_f64() * self.clock.speed() * f64::from(SAMPLE_RATE)) as u64
    }

    fn turn(&mut self) -> std::io::Result<()> {
        let asked = Instant::now();
        let (now, paused) = self.clock.now();
        self.note_blanks(asked, now);
        if paused {
            if !self.paused {
                self.paused = true;
                self.close(now)?;
            }
            return Ok(());
        }
        if std::mem::take(&mut self.paused) {
            self.next_look = Instant::now();
        }
        self.listen(now);
        if Instant::now() >= self.next_look {
            self.look(now);
        }
        self.watch(now);
        self.write(now.saturating_sub(self.samples(DELAY)))
    }

    fn finish(&mut self) -> std::io::Result<()> {
        let asked = Instant::now();
        let (now, paused) = self.clock.now();
        self.note_blanks(asked, now);
        // After a sleep, what the devices gave since then is not wanted.
        if !paused {
            self.listen(now);
        }
        if !self.paused {
            self.close(now)?;
        }
        self.writer.sync()
    }

    /// Lets go of the devices, and hands out everything up to `now`.
    fn close(&mut self, now: u64) -> std::io::Result<()> {
        self.missed += self.devices.iter().map(Device::missed).sum::<Duration>();
        self.devices.clear();
        self.write(now)?;
        let mut pieces = Vec::new();
        self.cutter.flush(&mut pieces);
        self.hand_out(pieces)?;
        self.shared.level.store(0, SeqCst);
        self.shared.talking.store(false, SeqCst);
        // A little may have been heard ahead of the clock.
        self.line = Timeline::at(self.line.base());
        // What is missing from here on is a pause and no loss.
        self.loss = None;
        self.shared.lost.store(false, SeqCst);
        Ok(())
    }

    /// `asked`: just before the clock said `now`. The computer may do something
    /// else between any two lines here. That may only make a silence longer.
    fn note_blanks(&mut self, asked: Instant, now: u64) {
        let Some(blanker) = &self.blanker else { return };
        for (when, on) in blanker.since(&mut self.blank_mark) {
            let around = self.samples(AROUND);
            if on {
                let at = now.saturating_sub(self.samples(when.elapsed()));
                self.blanks.start(at.saturating_sub(around));
            } else {
                self.blanks.end(not_before(now, asked, when, |t| self.samples(t)) + around);
            }
        }
    }

    /// Takes in what the devices have given.
    fn listen(&mut self, now: u64) {
        let speed = self.clock.speed();
        let mut pcm = Vec::new();
        for device in &mut self.devices {
            let ring = &mut device.input.output.ring;
            let Ok(chunk) = ring.read_chunk(ring.slots()) else { continue };
            let (first, second) = chunk.as_slices();
            pcm.clear();
            match &mut device.resampler {
                Some(resampler) => {
                    resampler.process(first, &mut pcm);
                    resampler.process(second, &mut pcm);
                }
                None => {
                    pcm.extend_from_slice(first);
                    pcm.extend_from_slice(second);
                }
            }
            let came = !first.is_empty();
            chunk.commit_all();
            if came {
                device.last_sound = Some(Instant::now());
            }
            if !pcm.is_empty() {
                let (at, skip) = device.lane.place(now, pcm.len(), speed);
                self.line.add(at, &pcm[skip..]);
                let level = &self.shared.level;
                self.meter.push(&pcm, |l| level.store(l.rms.to_bits(), SeqCst));
                self.metered = Instant::now();
            }
        }
        // Not louder than what is kept, and back to nothing in a silence.
        if self.blanks.is_open() || self.metered.elapsed() > Duration::from_millis(200) {
            self.shared.level.store(0, SeqCst);
        }
    }

    /// Opens devices that should be recorded, and closes others.
    fn look(&mut self, now: u64) {
        self.next_look = Instant::now() + LOOK_EVERY;
        let Some(found) = self.inputs.find() else { return };
        let mut came = false;
        for name in &found.wanted {
            if self.devices.iter().any(|d| d.name == *name) {
                continue;
            }
            match open_device(&mut *self.inputs, name.clone()) {
                Ok(device) => {
                    self.devices.push(device);
                    came = true;
                }
                Err(e) => self.error = Some(e),
            }
        }
        let one_only = self.inputs.never_silent();
        let missed = &mut self.missed;
        let (mut next, mut again) = (None, false);
        self.devices.retain_mut(|device| {
            let wanted = found.wanted.contains(&device.name);
            if wanted {
                device.unused = None;
            } else {
                device.unused.get_or_insert_with(Instant::now);
            }
            let keep = if one_only {
                // The one before stays until the new one is open.
                wanted || !came
            } else {
                let odd = found.playing.contains(&device.name) && device.quiet_for() > LOOK_EVERY / 2;
                let stuck = odd && device.suspicious;
                device.suspicious = odd;
                let unused = device.unused.is_some_and(|since| since.elapsed() > UNUSED);
                found.there.contains(&device.name) && !stuck && !unused
            };
            if !keep && found.playing.contains(&device.name) {
                // Open it again without waiting for the next look.
                again = true;
            }
            if !keep {
                *missed += device.missed();
                next = next.max(device.lane.next());
            }
            keep
        });
        self.note_loss(next, now);
        if again {
            self.next_look = Instant::now();
        }
    }

    /// Notices devices that are gone, and tells about it.
    fn watch(&mut self, now: u64) {
        let never_silent = self.inputs.never_silent();
        let mut next = None;
        let (error, missed) = (&mut self.error, &mut self.missed);
        self.devices.retain(|device| {
            let mut gone = None;
            while let Ok(note) = device.input.output.notes.try_recv() {
                match note {
                    SourceNote::Lost(e) => gone = Some(e),
                    // A microphone shows whether it is true by what it gives. An
                    // output may be silent, so it is opened again to be sure.
                    SourceNote::Shaky(e) if !never_silent => gone = Some(e),
                    SourceNote::Shaky(_) => {}
                }
            }
            let patience = if device.last_sound.is_some() { GONE } else { FIRST_SOUND };
            if gone.is_none() && never_silent && device.quiet_for() > patience {
                gone = Some(crate::devices::lost(&device.input.about.name));
            }
            let Some(e) = gone else { return true };
            *error = Some(e);
            *missed += device.missed();
            next = next.max(device.lane.next());
            false
        });
        if self.note_loss(next, now) {
            self.next_look = Instant::now();
        }
        let Some(loss) = &mut self.loss else { return };
        // A microphone is back when it gives sound, an output when it is open.
        let back = self.devices.iter().any(|d| !never_silent || d.last_sound.is_some());
        let long = loss.since.elapsed() > SHORT_GAP;
        if back {
            let (from_ms, to_ms) = (to_ms(loss.at), to_ms(now));
            let tell = loss.told || long;
            self.loss = None;
            self.error = None;
            self.shared.lost.store(false, SeqCst);
            if tell {
                (self.events)(TrackEvent::Gap { from_ms, to_ms });
            }
        } else if long && !loss.told {
            loss.told = true;
            self.shared.lost.store(true, SeqCst);
            let error = self.error.clone().unwrap_or_else(|| self.inputs.nothing());
            (self.events)(TrackEvent::Lost { at_ms: to_ms(loss.at), error });
        }
    }

    /// `next`: where the sound of the last device that went away ended.
    fn note_loss(&mut self, next: Option<u64>, now: u64) -> bool {
        let new = self.devices.is_empty() && self.loss.is_none();
        if new {
            let at = next.unwrap_or(now).min(now);
            let silent = Duration::from_secs_f64((now - at) as f64 / f64::from(SAMPLE_RATE) / self.clock.speed());
            let since = Instant::now().checked_sub(silent).unwrap_or_else(Instant::now);
            // An output that was silent before it went away was not missing.
            let (at, since) = if self.inputs.never_silent() { (at, since) } else { (now, Instant::now()) };
            self.loss = Some(Loss { at, since, told: false });
        }
        new
    }

    /// Writes everything before `until`.
    fn write(&mut self, until: u64) -> std::io::Result<()> {
        let base = self.line.base();
        let mut pcm = self.line.take(until);
        if pcm.is_empty() || self.shared.left_behind.load(SeqCst) {
            return Ok(());
        }
        self.blanks.apply(base, &mut pcm);
        if pcm.iter().any(|s| s.abs() >= SILENT_PEAK) {
            self.shared.heard.store(true, SeqCst);
        }
        self.writer.write(&pcm)?;
        let mut pieces = Vec::new();
        self.cutter.push(&pcm, &mut pieces);
        self.hand_out(pieces)?;
        self.shared.talking.store(self.cutter.is_talking(), SeqCst);
        if let Some(at) = self.cutter.last_speech() {
            self.shared.last_speech.store(to_ms(at), SeqCst);
        }
        Ok(())
    }

    fn hand_out(&mut self, pieces: Vec<Piece>) -> std::io::Result<()> {
        if !pieces.is_empty() {
            self.writer.flush()?;
        }
        for piece in pieces {
            (self.events)(TrackEvent::Piece(piece));
        }
        // After the pieces: who sees this has them already.
        self.shared.settled.store(to_ms(self.cutter.settled()), SeqCst);
        Ok(())
    }
}

fn open_device(inputs: &mut dyn Inputs, name: String) -> Result<Device> {
    let input = inputs.open(&name)?;
    let resampler = Resampler::new(sane_rate(input.about.sample_rate));
    Ok(Device {
        name,
        input,
        lane: Lane::default(),
        resampler,
        opened: Instant::now(),
        last_sound: None,
        unused: None,
        suspicious: false,
    })
}

#[cfg(test)]
#[path = "track_tests.rs"]
mod tests;
