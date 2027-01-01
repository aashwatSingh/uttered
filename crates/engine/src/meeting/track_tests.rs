//! Tracks with devices that the tests drive, on a clock that runs four times as
//! fast.

use super::super::inputs::{ByHand, Found};
use super::super::{cut_off_recording, WavFile};
use super::*;
use crate::source::{SourceReporter, SourceSink};
use crate::transcriber_tests::speech;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

const SPEED: f64 = 4.0;

/// One at a time: other tests in this program measure time, too, and a busy
/// computer would fail them.
static ALONE: Mutex<()> = Mutex::new(());

type Ends = Arc<Mutex<Option<(SourceSink, SourceReporter)>>>;

/// Devices by name. A test adds them, takes them away and plays on them.
#[derive(Default)]
struct Bench {
    found: Mutex<Found>,
    ends: Mutex<HashMap<String, Ends>>,
    /// Names in the order they were opened.
    opened: Mutex<Vec<String>>,
    hangs: AtomicBool,
}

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

    /// Plays one loudness on a device until the clock shows this, 10 ms of real
    /// time after 10 ms.
    fn play(&self, name: &str, loudness: f32, clock: &MeetingClock, until_ms: u64) {
        let mut given = clock.now_ms();
        while given < until_ms {
            std::thread::sleep(Duration::from_millis(10));
            let now = clock.now_ms().min(until_ms);
            let block = vec![loudness; (now - given) as usize * 16];
            given = now;
            let ends = self.ends.lock().unwrap().get(name).cloned();
            let Some(ends) = ends else { continue };
            let mut ends = ends.lock().unwrap();
            if let Some((sink, _)) = ends.as_mut() {
                sink.audio(&block, 1);
            }
        }
    }
}

struct Running {
    track: Track,
    clock: MeetingClock,
    events: Arc<Mutex<Vec<TrackEvent>>>,
    path: PathBuf,
    _dir: tempfile::TempDir,
    _alone: std::sync::MutexGuard<'static, ()>,
}

fn start(inputs: Box<dyn Inputs>, blank: Option<Blanker>) -> Running {
    let alone = ALONE.lock().unwrap_or_else(|failed| failed.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("meeting").join("track.wav");
    let clock = MeetingClock::at_speed(SPEED);
    let events = Arc::<Mutex<Vec<TrackEvent>>>::default();
    let log = events.clone();
    let config = TrackConfig { blank, ..TrackConfig::new(&path) };
    let track = Track::with(inputs, &clock, config, Arc::new(move |e| log.lock().unwrap().push(e))).unwrap();
    Running { track, clock, events, path, _dir: dir, _alone: alone }
}

impl Running {
    fn wait_until(&self, ms: u64) {
        while self.clock.now_ms() < ms {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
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

/// A tenth of a second of this computer is four of the meeting.
#[track_caller]
fn about(got: u64, wanted: u64) {
    assert!(got.abs_diff(wanted) <= 400, "{got} is not about {wanted}");
}

#[test]
fn what_was_said_is_in_the_file_and_in_a_piece() {
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/speech.wav");
    let inputs = FileInput::new(Path::new(source), SPEED).unwrap();
    let run = start(Box::new(inputs), None);
    // The file is half a real second behind, which is two on this clock.
    run.wait_until(12_000);
    let status = run.track.status();
    assert!(status.heard && !status.talking && !status.lost, "{status:?}");
    assert!((2_500..4_500).contains(&status.last_speech_ms.unwrap()), "{status:?}");
    assert!(status.settled_ms > 5_000, "{status:?}");
    let now = run.clock.now_ms();
    let end = run.track.stop().unwrap();
    about(end.duration_ms, now);
    let wav = WavFile::open(&run.path).unwrap();
    assert_eq!(wav.duration_ms(), end.duration_ms);
    let events = run.events.lock().unwrap();
    let [TrackEvent::Piece(piece)] = &events[..] else { panic!("{events:?}") };
    // Opening the device took a moment, and the file has that moment too.
    assert!(piece.from_ms < 1_500, "{piece:?}");
    about(piece.to_ms - piece.from_ms, speech().len() as u64 / 16);
}

#[test]
fn silence_of_an_output_is_as_long_as_it_was() {
    let bench = Bench::with(&["speakers"]);
    let run = start(Box::new(Fake(bench.clone(), false)), None);
    bench.play("speakers", 0.3, &run.clock, 3_000);
    // Nothing at all comes, as from Windows when nothing plays.
    run.wait_until(8_000);
    bench.play("speakers", 0.3, &run.clock, 11_000);
    run.track.stop().unwrap();
    let parts = loud(&run.path, 0.2);
    assert_eq!(parts.len(), 2, "{parts:?}");
    about(parts[0].1, 3_000);
    about(parts[1].0, 8_000);
    assert!(run.events.lock().unwrap().is_empty(), "nobody has to hear about a silence");
}

#[test]
fn another_output_is_added_as_soon_as_somebody_plays_on_it() {
    let bench = Bench::with(&["speakers"]);
    let run = start(Box::new(Fake(bench.clone(), false)), None);
    bench.plug_in(&["speakers", "headset"]);
    while !bench.is_open("headset") {
        std::thread::sleep(Duration::from_millis(5));
    }
    let from = run.clock.now_ms();
    std::thread::scope(|s| {
        s.spawn(|| bench.play("speakers", 0.2, &run.clock, from + 3_000));
        s.spawn(|| bench.play("headset", 0.3, &run.clock, from + 3_000));
    });
    // The speakers are unplugged. The headset goes on, so nothing is missing.
    bench.plug_in(&["headset"]);
    while bench.is_open("speakers") {
        std::thread::sleep(Duration::from_millis(5));
    }
    run.track.stop().unwrap();
    let both = loud(&run.path, 0.45);
    assert_eq!(both.len(), 1, "{both:?}");
    about(both[0].1 - both[0].0, 3_000);
    assert!(run.events.lock().unwrap().is_empty());
}

/// Windows restarts its sound service, and says nothing about it.
#[test]
fn a_dead_stream_is_opened_again_when_somebody_plays() {
    let bench = Bench::with(&["speakers"]);
    let run = start(Box::new(Fake(bench.clone(), false)), None);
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
    let run = start(Box::new(Fake(bench.clone(), true)), None);
    bench.play("desk", 0.3, &run.clock, 5_000);
    // Unplugged without a word from the driver, and another one is there later.
    bench.plug_in(&[]);
    while !run.track.status().lost {
        std::thread::sleep(Duration::from_millis(5));
        assert!(run.clock.now_ms() < 120_000);
    }
    bench.plug_in(&["laptop"]);
    while !bench.is_open("laptop") {
        std::thread::sleep(Duration::from_millis(5));
    }
    let back = run.clock.now_ms();
    bench.play("laptop", 0.3, &run.clock, back + 5_000);
    assert!(!run.track.status().lost);
    run.track.stop().unwrap();
    let parts = loud(&run.path, 0.2);
    assert_eq!(parts.len(), 2, "{parts:?}");
    let events = run.events.lock().unwrap();
    let [TrackEvent::Lost { at_ms, error }, TrackEvent::Gap { from_ms, to_ms }] = &events[..] else {
        panic!("{events:?}")
    };
    about(*at_ms, 5_000);
    assert_eq!((at_ms, error.kind()), (from_ms, ErrorKind::MicLost));
    about(*to_ms, back);
    about(parts[1].0, back);
}

#[test]
fn a_new_headset_takes_over_without_a_gap() {
    let bench = Bench::with(&["laptop"]);
    let run = start(Box::new(Fake(bench.clone(), true)), None);
    bench.play("laptop", 0.3, &run.clock, 3_000);
    bench.plug_in(&["headset"]);
    while !bench.is_open("headset") {
        bench.play("laptop", 0.3, &run.clock, run.clock.now_ms() + 100);
    }
    let from = run.clock.now_ms();
    bench.play("headset", 0.3, &run.clock, from + 3_000);
    assert!(!bench.is_open("laptop"));
    run.track.stop().unwrap();
    assert!(run.events.lock().unwrap().is_empty());
    assert_eq!(*bench.opened.lock().unwrap(), ["laptop", "headset"]);
}

/// N14. A password that is dictated must not reach the disk.
#[test]
fn a_dictation_is_silent_in_the_track() {
    let bench = Bench::with(&["desk"]);
    let blanker = Blanker::default();
    let run = start(Box::new(Fake(bench.clone(), true)), Some(blanker.clone()));
    bench.play("desk", 0.3, &run.clock, 10_000);
    let from = run.clock.now_ms();
    blanker.set(true);
    bench.play("desk", 0.3, &run.clock, from + 5_000);
    assert_eq!(run.track.status().level, 0.0);
    // Nothing of it is on the disk now, or later.
    let so_far = loud(&run.path, 0.2);
    let to = run.clock.now_ms();
    blanker.set(false);
    bench.play("desk", 0.3, &run.clock, to + 15_000);
    run.track.stop().unwrap();
    let parts = loud(&run.path, 0.2);
    assert_eq!(parts.len(), 2, "{parts:?}");
    // 300 ms on each side, at four times the speed.
    assert!(parts[0].1 <= from - 1_150 && parts[0].1 > from - 1_700, "{parts:?} {from}");
    assert!(parts[1].0 >= to + 1_150 && parts[1].0 < to + 1_700, "{parts:?} {to}");
    assert_eq!(so_far.len(), 1);
    assert!(so_far[0].1 <= parts[0].1);
}

#[test]
fn a_dictation_that_began_before_the_meeting_is_silent_too() {
    let bench = Bench::with(&["desk"]);
    let blanker = Blanker::default();
    blanker.set(true);
    let run = start(Box::new(Fake(bench.clone(), true)), Some(blanker));
    bench.play("desk", 0.3, &run.clock, 8_000);
    run.track.stop().unwrap();
    assert!(loud(&run.path, 0.0001).is_empty());
}

#[test]
fn a_pause_closes_the_device_and_takes_no_time() {
    let bench = Bench::with(&["desk"]);
    let run = start(Box::new(Fake(bench.clone(), true)), None);
    bench.play("desk", 0.3, &run.clock, 4_000);
    run.clock.pause();
    while bench.is_open("desk") {
        std::thread::sleep(Duration::from_millis(2));
    }
    let paused = run.clock.now_ms();
    std::thread::sleep(Duration::from_millis(60));
    // Everything so far is out, without the half second of delay.
    about(WavFile::open(&run.path).unwrap().duration_ms(), paused);
    about(run.track.status().settled_ms, paused);
    std::thread::sleep(Duration::from_millis(300));
    run.clock.resume();
    while !bench.is_open("desk") {
        std::thread::sleep(Duration::from_millis(2));
    }
    bench.play("desk", 0.3, &run.clock, 8_000);
    let end = run.track.stop().unwrap();
    about(end.duration_ms, 8_000);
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
    let run = start(Box::new(Fake(bench.clone(), false)), None);
    bench.play("desk", 0.3, &run.clock, 5_000);
    bench.hangs.store(true, SeqCst);
    std::thread::sleep(LOOK_EVERY + Duration::from_millis(200));
    let asked = Instant::now();
    let end = run.track.stop().unwrap();
    assert!(asked.elapsed() < PATIENCE + Duration::from_secs(1));
    assert!(end.duration_ms > 4_000, "{end:?}");
    // It wakes up later and must not touch the file again.
    cut_off_recording(&run.path, 1_000).unwrap();
    bench.hangs.store(false, SeqCst);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(WavFile::open(&run.path).unwrap().duration_ms(), 1_000);
}
