//! Tracks with devices that the tests drive, on a clock that runs four times as
//! fast.
//!
//! The clock itself brings the sound: whoever looks at it finds everything that
//! the devices have played until then. And it never runs further ahead of the
//! track than a few polls, so when this computer does something else for a while,
//! sound and time stand still together, and no test depends on how busy it is.
//! What a test cannot know exactly, it knows as a range.

use super::super::clock::Look;
use super::super::inputs::{ByHand, Found};
use super::super::{cut_off_recording, WavFile};
use super::*;
use crate::recorder_tests::Turn;
use crate::source::{SourceReporter, SourceSink};
use crate::transcriber_tests::speech;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

const SPEED: f64 = 4.0;

type Ends = Arc<Mutex<Option<(SourceSink, SourceReporter)>>>;

/// Devices by name. A test adds them, takes them away and plays on them.
#[derive(Default)]
struct Bench {
    found: Mutex<Found>,
    ends: Mutex<HashMap<String, Ends>>,
    /// Names in the order they were opened.
    opened: Mutex<Vec<String>>,
    hangs: AtomicBool,
    /// What each device plays now.
    playing: Mutex<HashMap<String, Sound>>,
}

enum Sound {
    Loudness(f32),
    /// These samples, once, and then nothing.
    Once(std::vec::IntoIter<f32>),
}

/// From when to when something happened, as exactly as a test can know.
type Span = std::ops::RangeInclusive<u64>;

struct Fake(Arc<Bench>, bool);

impl Inputs for Fake {
    fn find(&mut self) -> Option<Found> {
        while self.0.hangs.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Some(self.0.found.lock().unwrap().clone())
    }
    fn open(&mut self, name: &str) -> Result<Input> {
        let ends = Ends::default();
        self.0.opened.lock().unwrap().push(name.into());
        self.0.ends.lock().unwrap().insert(name.into(), ends.clone());
        Input::open(Box::new(ByHand(ends)))
    }
    fn never_silent(&self) -> bool {
        self.1
    }
    fn nothing(&self) -> EngineError {
        EngineError::new(ErrorKind::NoOutput, "Nothing there.")
    }
}

impl Bench {
    fn with(names: &[&str]) -> Arc<Self> {
        let bench = Arc::new(Self::default());
        bench.plug_in(names);
        bench
    }

    fn plug_in(&self, names: &[&str]) {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        *self.found.lock().unwrap() = Found { wanted: names.clone(), there: names, playing: vec![] };
    }

    fn is_open(&self, name: &str) -> bool {
        self.ends.lock().unwrap().get(name).is_some_and(|e| e.lock().unwrap().is_some())
    }

    /// The clock that brings the sound of this bench. `waits`: for the track.
    fn clock(self: &Arc<Self>, waits: bool) -> MeetingClock {
        struct Hands {
            real: Duration,
            shown: Duration,
            /// How much further it may go before the track has looked at it.
            left: Duration,
            given: u64,
        }
        let (bench, origin) = (self.clone(), Instant::now());
        let hands = Mutex::new(Hands { real: Duration::ZERO, shown: Duration::ZERO, left: POLL * 3, given: 0 });
        MeetingClock::with(SPEED, move || {
            let mut h = hands.lock().unwrap();
            let real = origin.elapsed();
            let passed = real - std::mem::replace(&mut h.real, real);
            let passed = if waits { passed.min(h.left) } else { passed };
            h.left = h.left.saturating_sub(passed);
            if std::thread::current().name() == Some("uttered-track") {
                h.left = POLL * 3;
            }
            h.shown += passed;
            let exact = h.shown;
            let now = (exact.as_secs_f64() * SPEED * f64::from(SAMPLE_RATE)) as u64;
            let count = (now - std::mem::replace(&mut h.given, now)) as usize;
            let ends = bench.ends.lock().unwrap();
            for (name, sound) in bench.playing.lock().unwrap().iter_mut() {
                let block: Vec<f32> = match sound {
                    Sound::Loudness(l) => vec![*l; count],
                    Sound::Once(pcm) => pcm.by_ref().take(count).collect(),
                };
                let Some(end) = ends.get(name) else { continue };
                if let Some((sink, _)) = end.lock().unwrap().as_mut() {
                    sink.audio(&block, 1);
                }
            }
            Look { exact, wall: exact, awake: exact }
        })
    }

    fn begin(&self, name: &str, sound: Sound, clock: &MeetingClock) -> Span {
        during(clock, || self.playing.lock().unwrap().insert(name.into(), sound))
    }

    /// Plays on a device until the clock shows this. Says when it began and when
    /// it ended.
    fn play(&self, name: &str, loudness: f32, clock: &MeetingClock, until_ms: u64) -> (Span, Span) {
        let began = self.begin(name, Sound::Loudness(loudness), clock);
        wait_until(clock, until_ms);
        (began, during(clock, || self.playing.lock().unwrap().remove(name)))
    }
}

/// Does it, and says when.
fn during<T>(clock: &MeetingClock, act: impl FnOnce() -> T) -> Span {
    let before = clock.now_ms();
    act();
    before..=clock.now_ms()
}

fn wait_until(clock: &MeetingClock, ms: u64) {
    while clock.now_ms() < ms {
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Waits for something that the track does by itself.
#[track_caller]
fn until(what: &str, is_so: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !is_so() {
        assert!(Instant::now() < end, "never {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct Running {
    track: Track,
    clock: MeetingClock,
    events: Arc<Mutex<Vec<TrackEvent>>>,
    path: PathBuf,
    _dir: tempfile::TempDir,
    /// One at a time, and never while a dictation test measures.
    _turn: Turn,
}

/// `never_silent`: the devices are microphones.
fn start(bench: &Arc<Bench>, never_silent: bool, blank: Option<Blanker>) -> Running {
    let turn = Turn::busy();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("meeting").join("track.wav");
    // What is switched by a dictation goes by the clock on the wall.
    let clock = bench.clock(blank.is_none());
    let events = Arc::<Mutex<Vec<TrackEvent>>>::default();
    let log = events.clone();
    let config = TrackConfig { blank, ..TrackConfig::new(&path) };
    let inputs = Box::new(Fake(bench.clone(), never_silent));
    let track = Track::with(inputs, &clock, config, Arc::new(move |e| log.lock().unwrap().push(e))).unwrap();
    Running { track, clock, events, path, _dir: dir, _turn: turn }
}

/// The stretches that are louder than `floor`, in milliseconds.
fn loud(path: &Path, floor: f32) -> Vec<(u64, u64)> {
    let mut wav = WavFile::open(path).unwrap();
    let pcm = wav.read(0, 10_000_000).unwrap();
    let mut found: Vec<(u64, u64)> = Vec::new();
    for (i, block) in pcm.chunks(160).enumerate() {
        let at = i as u64 * 10;
        if block.iter().all(|s| s.abs() > floor) {
            match found.last_mut() {
                // A block on an edge is half loud.
                Some(last) if at <= last.1 + 20 => last.1 = at + 10,
                _ => found.push((at, at + 10)),
            }
        }
    }
    found
}

/// Blocks of 10 ms, an edge that is half loud, and rounding.
const GRAIN: u64 = 30;

#[track_caller]
fn within(got: u64, span: &Span) {
    assert!(got + GRAIN >= *span.start() && got <= span.end() + GRAIN, "{got} is not in {span:?}");
}

#[test]
fn what_was_said_is_in_the_file_and_in_a_piece() {
    let bench = Bench::with(&["desk"]);
    let run = start(&bench, false, None);
    let began = bench.begin("desk", Sound::Once(speech().into_iter()), &run.clock);
    // The file is half a real second behind, which is two on this clock.
    wait_until(&run.clock, began.end() + 9_000);
    // And then it may still be busy.
    until("settled", || run.track.status().settled_ms > began.end() + 4_000);
    let status = run.track.status();
    assert!(status.heard && !status.talking && !status.lost, "{status:?}");
    within(status.last_speech_ms.unwrap(), &(began.start() + 2_400..=began.end() + 3_200));
    let mut end = None;
    let stopped = during(&run.clock, || end = Some(run.track.stop().unwrap()));
    let end = end.unwrap();
    assert!(!end.cut_short, "the last piece was handed out");
    let duration_ms = end.duration_ms;
    within(duration_ms, &stopped);
    assert_eq!(WavFile::open(&run.path).unwrap().duration_ms(), duration_ms);
    let events = run.events.lock().unwrap();
    let [TrackEvent::Piece(piece)] = &events[..] else { panic!("{events:?}") };
    // A piece has up to 300 ms around what was said.
    within(piece.from_ms, &(began.start().saturating_sub(350)..=began.end() + 350));
    let length = speech().len() as u64 / 16;
    within(piece.to_ms - piece.from_ms, &(length - 350..=length + 650));
}

#[test]
fn silence_of_an_output_is_as_long_as_it_was() {
    let bench = Bench::with(&["speakers"]);
    let run = start(&bench, false, None);
    let (began, ended) = bench.play("speakers", 0.3, &run.clock, 3_000);
    // Nothing at all comes, as from Windows when nothing plays.
    wait_until(&run.clock, 8_000);
    let (again, over) = bench.play("speakers", 0.3, &run.clock, 11_000);
    run.track.stop().unwrap();
    let parts = loud(&run.path, 0.2);
    assert_eq!(parts.len(), 2, "{parts:?}");
    for (got, span) in [(parts[0].0, began), (parts[0].1, ended), (parts[1].0, again), (parts[1].1, over)] {
        within(got, &span);
    }
    assert!(run.events.lock().unwrap().is_empty(), "nobody has to hear about a silence");
}

#[test]
fn another_output_is_added_as_soon_as_somebody_plays_on_it() {
    let bench = Bench::with(&["speakers"]);
    let run = start(&bench, false, None);
    bench.plug_in(&["speakers", "headset"]);
    until("open", || bench.is_open("headset"));
    bench.begin("speakers", Sound::Loudness(0.2), &run.clock);
    let (began, ended) = bench.play("headset", 0.3, &run.clock, run.clock.now_ms() + 3_000);
    // The speakers are unplugged. The headset goes on, so nothing is missing.
    bench.plug_in(&["headset"]);
    until("closed", || !bench.is_open("speakers"));
    run.track.stop().unwrap();
    let both = loud(&run.path, 0.45);
    assert_eq!(both.len(), 1, "{both:?}");
    within(both[0].0, &began);
    within(both[0].1, &ended);
    assert!(run.events.lock().unwrap().is_empty());
}

/// Windows restarts its sound service, and says nothing about it.
#[test]
fn a_dead_stream_is_opened_again_when_somebody_plays() {
    let bench = Bench::with(&["speakers"]);
    let run = start(&bench, false, None);
    bench.play("speakers", 0.3, &run.clock, 2_000);
    // Silent for a while, and nobody plays: it is left alone.
    std::thread::sleep(LOOK_EVERY * 5 / 2);
    assert_eq!(bench.opened.lock().unwrap().len(), 1);
    bench.found.lock().unwrap().playing = vec!["speakers".into()];
    let asked = Instant::now();
    while bench.opened.lock().unwrap().len() < 2 {
        std::thread::sleep(Duration::from_millis(5));
        assert!(asked.elapsed() < LOOK_EVERY * 3, "still dead");
    }
    // While it gives sound, it is not opened again and again.
    bench.play("speakers", 0.3, &run.clock, run.clock.now_ms() + 12_000);
    assert_eq!(bench.opened.lock().unwrap().len(), 2);
    run.track.stop().unwrap();
    assert!(run.events.lock().unwrap().is_empty());
}

#[test]
fn a_microphone_that_goes_away_leaves_a_gap_and_the_track_goes_on() {
    let bench = Bench::with(&["desk"]);
    let run = start(&bench, true, None);
    let (_, ended) = bench.play("desk", 0.3, &run.clock, 5_000);
    // Unplugged without a word from the driver, and another one is there later.
    bench.plug_in(&[]);
    until("lost", || run.track.status().lost);
    bench.plug_in(&["laptop"]);
    until("open", || bench.is_open("laptop"));
    let began = bench.begin("laptop", Sound::Loudness(0.3), &run.clock);
    until("back", || run.events.lock().unwrap().len() > 1);
    let noticed = run.clock.now_ms();
    wait_until(&run.clock, noticed + 3_000);
    assert!(!run.track.status().lost);
    run.track.stop().unwrap();
    let parts = loud(&run.path, 0.2);
    assert_eq!(parts.len(), 2, "{parts:?}");
    let events = run.events.lock().unwrap();
    let [TrackEvent::Lost { at_ms, error }, TrackEvent::Gap { from_ms, to_ms }] = &events[..] else {
        panic!("{events:?}")
    };
    within(*at_ms, &ended);
    assert_eq!((at_ms, error.kind()), (from_ms, ErrorKind::MicLost));
    within(*to_ms, &(*began.start()..=noticed));
    within(parts[1].0, &began);
}

#[test]
fn a_new_headset_takes_over_without_a_gap() {
    let bench = Bench::with(&["laptop"]);
    let run = start(&bench, true, None);
    bench.begin("laptop", Sound::Loudness(0.3), &run.clock);
    bench.begin("headset", Sound::Loudness(0.3), &run.clock);
    wait_until(&run.clock, 3_000);
    bench.plug_in(&["headset"]);
    until("open", || bench.is_open("headset"));
    wait_until(&run.clock, run.clock.now_ms() + 3_000);
    until("closed", || !bench.is_open("laptop"));
    run.track.stop().unwrap();
    assert!(run.events.lock().unwrap().is_empty());
    assert_eq!(*bench.opened.lock().unwrap(), ["laptop", "headset"]);
}

/// N14. A password that is dictated must not reach the disk.
#[test]
fn a_dictation_is_silent_in_the_track() {
    let bench = Bench::with(&["desk"]);
    let blanker = Blanker::default();
    let run = start(&bench, true, Some(blanker.clone()));
    bench.begin("desk", Sound::Loudness(0.3), &run.clock);
    wait_until(&run.clock, 10_000);
    let from = during(&run.clock, || blanker.set(true));
    wait_until(&run.clock, from.end() + 5_000);
    until("silent", || run.track.status().level == 0.0);
    // Nothing of it is on the disk now, or later.
    let so_far = loud(&run.path, 0.2);
    let to = during(&run.clock, || blanker.set(false));
    wait_until(&run.clock, to.end() + 15_000);
    run.track.stop().unwrap();
    let parts = loud(&run.path, 0.2);
    assert_eq!(parts.len(), 2, "{parts:?}");
    // 300 ms on each side, at four times the speed. It may be silent for longer
    // when this computer was busy just then, but never for less.
    let around = 1_200;
    within(parts[0].1, &(from.start() - around - 2_000..=from.end() - around));
    within(parts[1].0, &(to.start() + around..=to.end() + around + 2_000));
    assert_eq!(so_far.len(), 1);
    assert!(so_far[0].1 <= parts[0].1);
}

/// The computer does something else just before or after the clock is asked.
#[test]
fn a_silence_never_ends_too_early() {
    let samples = |t: Duration| t.as_millis() as u64;
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    for stalled in [0, 400] {
        // Asked at 1000, and answered later.
        let now = 1_000 + stalled;
        assert!(not_before(now, at(1_000), at(700), samples) >= 700);
        // Switched after the question, before or after the answer.
        for when in [1_100, 1_500] {
            assert!(not_before(now, at(1_000), at(when), samples) >= when, "{stalled} {when}");
        }
    }
    assert_eq!(not_before(1_000, at(1_000), at(700), samples), 700, "and no later than it must");
}

#[test]
fn a_dictation_that_began_before_the_meeting_is_silent_too() {
    let bench = Bench::with(&["desk"]);
    let blanker = Blanker::default();
    blanker.set(true);
    let run = start(&bench, true, Some(blanker));
    bench.play("desk", 0.3, &run.clock, 8_000);
    run.track.stop().unwrap();
    assert!(loud(&run.path, 0.0001).is_empty());
}

#[test]
fn a_pause_closes_the_device_and_takes_no_time() {
    let bench = Bench::with(&["desk"]);
    let run = start(&bench, true, None);
    bench.begin("desk", Sound::Loudness(0.3), &run.clock);
    wait_until(&run.clock, 4_000);
    run.clock.pause();
    let paused = run.clock.now_ms();
    // Everything so far is out, without the half second of delay.
    until("settled", || run.track.status().settled_ms + GRAIN >= paused);
    assert!(!bench.is_open("desk"));
    within(WavFile::open(&run.path).unwrap().duration_ms(), &(paused..=paused));
    within(run.track.status().settled_ms, &(paused..=paused));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(run.clock.now_ms(), paused);
    run.clock.resume();
    until("open", || bench.is_open("desk"));
    wait_until(&run.clock, 8_000);
    let mut end = None;
    let stopped = during(&run.clock, || end = Some(run.track.stop().unwrap()));
    within(end.unwrap().duration_ms, &stopped);
    assert!(run.events.lock().unwrap().is_empty(), "a pause is no gap");
}

#[test]
fn without_a_device_nothing_starts_and_no_file_is_left() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("them.wav");
    let clock = MeetingClock::start();
    let fake = Box::new(Fake(Bench::with(&[]), false));
    let error = Track::with(fake, &clock, TrackConfig::new(&path), Arc::new(|_| {})).err().unwrap();
    assert_eq!(error.kind(), ErrorKind::NoOutput);
    assert!(!path.exists());
    // A file that is there is never written over.
    std::fs::write(&path, b"mine").unwrap();
    let fake = Box::new(Fake(Bench::with(&["speakers"]), false));
    assert!(Track::with(fake, &clock, TrackConfig::new(&path), Arc::new(|_| {})).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"mine");
}

#[test]
fn a_driver_that_hangs_cannot_hold_up_the_end() {
    let bench = Bench::with(&["desk"]);
    let run = start(&bench, false, None);
    bench.play("desk", 0.3, &run.clock, 5_000);
    bench.hangs.store(true, SeqCst);
    std::thread::sleep(LOOK_EVERY + Duration::from_millis(200));
    let asked = Instant::now();
    let end = run.track.stop().unwrap();
    assert!(asked.elapsed() < PATIENCE + Duration::from_secs(1));
    assert!(end.duration_ms > 4_000 && end.cut_short, "{end:?}");
    // It wakes up later and must not touch the file again.
    cut_off_recording(&run.path, 1_000).unwrap();
    bench.hangs.store(false, SeqCst);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(WavFile::open(&run.path).unwrap().duration_ms(), 1_000);
}
