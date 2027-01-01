//! The recorder with sources that fail in the ways real microphones do.

use crate::devices::lost;
use crate::source::{AudioSource, Opened, SourceReporter, SourceSink};
use crate::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RATE: usize = SAMPLE_RATE as usize;

/// Runs a script on its own thread each time it is opened.
struct Scripted {
    about: Opened,
    script: Arc<dyn Fn(&mut SourceSink, &SourceReporter, &AtomicBool) + Send + Sync>,
    /// Answers for the first calls of `open`.
    refusals: Vec<EngineError>,
    opened: Arc<AtomicUsize>,
    running: Option<(Arc<AtomicBool>, std::thread::JoinHandle<()>)>,
}

impl Scripted {
    fn new(
        script: impl Fn(&mut SourceSink, &SourceReporter, &AtomicBool) + Send + Sync + 'static,
    ) -> Self {
        Self {
            about: Opened {
                sample_rate: SAMPLE_RATE,
                name: "Desk mic".into(),
                bluetooth: false,
                fallback: false,
            },
            script: Arc::new(script),
            refusals: Vec::new(),
            opened: Arc::default(),
            running: None,
        }
    }
}

impl AudioSource for Scripted {
    fn open(&mut self, mut sink: SourceSink, reporter: SourceReporter) -> Result<Opened> {
        self.close();
        self.opened.fetch_add(1, Ordering::SeqCst);
        if !self.refusals.is_empty() {
            return Err(self.refusals.remove(0));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (script, stopped) = (self.script.clone(), stop.clone());
        let thread = std::thread::spawn(move || script(&mut sink, &reporter, &stopped));
        self.running = Some((stop, thread));
        Ok(self.about.clone())
    }
    fn close(&mut self) {
        if let Some((stop, thread)) = self.running.take() {
            stop.store(true, Ordering::SeqCst);
            thread.join().unwrap();
        }
    }
    fn is_bluetooth(&self) -> bool {
        self.about.bluetooth
    }
}

/// Plays `value` in blocks of 10 ms at normal speed.
fn play(sink: &mut SourceSink, stop: &AtomicBool, value: f32, blocks: usize) {
    play_each(sink, stop, blocks, |_| value);
}

/// The same with a value for each block. It keeps to the clock, as a real
/// microphone does: Windows may take 16 ms for a sleep of 10, and then 400 ms
/// would bring only 250 ms of sound.
fn play_each(sink: &mut SourceSink, stop: &AtomicBool, blocks: usize, value: impl Fn(usize) -> f32) {
    let mut due = Instant::now();
    for i in 0..blocks {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        sink.audio(&[value(i); RATE / 100], 1);
        due += Duration::from_millis(10);
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
    }
}

/// The tests here measure milliseconds. Those of the tracks of a meeting keep
/// threads, timers and files busy for seconds, in the same program. So the two
/// kinds never run at the same moment, and each waits for the other.
#[derive(Default)]
struct Turns {
    /// Tests that measure, and whether one that keeps busy is running.
    state: Mutex<(usize, bool)>,
    changed: std::sync::Condvar,
}

static TURNS: std::sync::LazyLock<Turns> = std::sync::LazyLock::new(Turns::default);

/// Held by a test for as long as it runs.
pub(crate) struct Turn {
    busy: bool,
}

impl Turn {
    /// For a test that measures. Many can run together, and one may ask twice.
    fn measuring() -> Self {
        Self::take(false)
    }

    /// For a test that keeps the computer busy. It runs alone.
    pub(crate) fn busy() -> Self {
        Self::take(true)
    }

    fn take(busy: bool) -> Self {
        let state = TURNS.state.lock().unwrap_or_else(|failed| failed.into_inner());
        let wait = |now: &mut (usize, bool)| now.1 || (busy && now.0 > 0);
        let mut state = TURNS.changed.wait_while(state, wait).unwrap_or_else(|failed| failed.into_inner());
        if busy {
            state.1 = true;
        } else {
            state.0 += 1;
        }
        Self { busy }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut state = TURNS.state.lock().unwrap_or_else(|failed| failed.into_inner());
        if self.busy {
            state.1 = false;
        } else {
            state.0 -= 1;
        }
        TURNS.changed.notify_all();
    }
}

struct Rig {
    recorder: Recorder,
    events: Arc<Mutex<Vec<RecorderEvent>>>,
    heard: Arc<Mutex<Vec<f32>>>,
    dir: tempfile::TempDir,
    _turn: Turn,
}

fn rig(source: impl AudioSource + 'static, change: impl FnOnce(&mut RecorderConfig)) -> Rig {
    let turn = Turn::measuring();
    let dir = tempfile::tempdir().unwrap();
    let mut config = RecorderConfig::new(dir.path().join("recordings"));
    change(&mut config);
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    let recorder = Recorder::with_source(
        Box::new(source),
        config,
        Arc::new(move |event| sink.lock().unwrap().push(event)),
    );
    Rig { recorder, events, heard: Arc::default(), dir, _turn: turn }
}

impl Rig {
    fn start(&mut self) -> Result<()> {
        self.heard.lock().unwrap().clear();
        let heard = self.heard.clone();
        self.recorder.start(Some(Box::new(move |pcm| heard.lock().unwrap().extend_from_slice(pcm))))
    }

    /// Everything but the levels.
    fn names(&self) -> Vec<String> {
        let events = self.events.lock().unwrap();
        events
            .iter()
            .filter(|e| !matches!(e, RecorderEvent::Level(_)))
            .map(|e| format!("{e:?}").split([' ', '(']).next().unwrap().to_string())
            .collect()
    }

    #[track_caller]
    fn wait_for(&self, name: &str, patience: Duration) -> Duration {
        let started = Instant::now();
        while !self.names().iter().any(|n| n == name) {
            assert!(started.elapsed() < patience, "no {name} in {:?}", self.names());
            std::thread::sleep(Duration::from_millis(5));
        }
        started.elapsed()
    }
}

fn ms(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}

#[test]
fn file_and_tap_get_the_same_audio() {
    // Stereo at 48 kHz, played ten times faster.
    let tone: Vec<f32> = (0..96_000 * 2).map(|i| ((i / 2) as f32 * 0.03).sin() * 0.4).collect();
    let mut rig = rig(WavSource::from_samples(tone, 48_000, 2, 10.0), |_| {});
    rig.start().unwrap();
    assert!(rig.recorder.is_recording());
    std::thread::sleep(ms(300));
    let recording = rig.recorder.stop().unwrap();
    assert!(!rig.recorder.is_recording());

    let heard = rig.heard.lock().unwrap().clone();
    let saved = read_wav(&recording.path).unwrap();
    assert_eq!(heard.len(), saved.len());
    assert!(heard.iter().zip(&saved).all(|(a, b)| (a - b).abs() < 1e-4));
    assert!(recording.duration >= ms(2_000), "{:?}", recording.duration);
    assert_eq!(recording.duration, rig.recorder.elapsed());
    assert!(!recording.silent && recording.interrupted.is_none() && recording.not_saved.is_none());
    assert_eq!(recording.missed, Duration::ZERO);
    let peak = heard[1_600..16_000].iter().fold(0.0f32, |p, s| p.max(*s));
    assert!((peak - 0.4).abs() < 0.01, "{peak}");

    let events = rig.events.lock().unwrap();
    assert!(matches!(events[0], RecorderEvent::Started), "{:?}", events[0]);
    let levels = events.iter().filter(|e| matches!(e, RecorderEvent::Level(_))).count();
    assert!(levels >= 55, "{levels} levels for two seconds");
    recording.delete();
    assert_eq!(std::fs::read_dir(rig.dir.path().join("recordings")).unwrap().count(), 0);
}

#[test]
fn an_open_microphone_gives_the_moment_before_the_key() {
    // The value tells how many blocks have been played.
    let source = Scripted::new(|sink, _, stop| {
        play_each(sink, stop, usize::MAX, |i| (i + 1) as f32 / 10_000.0);
    });
    let opened = source.opened.clone();
    let mut rig = rig(source, |_| {});
    rig.recorder.open().unwrap();
    std::thread::sleep(ms(600));
    assert!(rig.names().is_empty(), "nothing is recorded yet: {:?}", rig.names());
    let started = Instant::now();
    rig.start().unwrap();
    assert!(started.elapsed() < ms(60), "{:?}", started.elapsed());
    let first = {
        let heard = rig.heard.lock().unwrap();
        assert!((4_000..=5_600).contains(&heard.len()), "{} samples of pre-roll", heard.len());
        heard[0]
    };
    assert!(first > 0.001, "the oldest audio must be gone");
    std::thread::sleep(ms(100));
    let recording = rig.recorder.stop().unwrap();
    assert!(recording.duration >= ms(450), "{:?}", recording.duration);

    // Still open, and the next recording starts with fresh audio only.
    std::thread::sleep(ms(50));
    let last = *rig.heard.lock().unwrap().last().unwrap();
    rig.start().unwrap();
    assert!(rig.heard.lock().unwrap()[0] > last, "old audio came back");
    rig.recorder.cancel().unwrap();
    assert_eq!(opened.load(Ordering::SeqCst), 1);
}

#[test]
fn a_bluetooth_microphone_is_not_held_open() {
    let mut source = Scripted::new(|sink, _, stop| {
        play(sink, stop, 0.0, 40); // switching profile
        play(sink, stop, 0.2, 500);
    });
    source.about.bluetooth = true;
    let opened = source.opened.clone();
    let mut rig = rig(source, |_| {});
    rig.recorder.open().unwrap();
    assert_eq!(opened.load(Ordering::SeqCst), 0);

    // `Started` waits for sound: the zeros are the headset waking up.
    rig.start().unwrap();
    let waited = rig.wait_for("Started", ms(2_000));
    assert!(waited > ms(300), "{waited:?}");
    rig.recorder.stop().unwrap();
}

#[test]
fn stop_records_a_little_more_and_cancel_does_not() {
    let mut rig = rig(Scripted::new(|sink, _, stop| play(sink, stop, 0.2, 500)), |_| {});
    let mut lengths = Vec::new();
    for tail in [true, false] {
        rig.start().unwrap();
        std::thread::sleep(ms(300));
        let before = rig.recorder.elapsed();
        let asked = Instant::now();
        let recording =
            if tail { rig.recorder.stop() } else { rig.recorder.cancel() }.unwrap();
        assert!(asked.elapsed() < ms(400), "{:?}", asked.elapsed());
        assert!(recording.path.exists(), "a cancelled recording is kept for undo");
        lengths.push(recording.duration - before);
    }
    assert!(lengths[0] >= ms(140), "{lengths:?}");
    assert!(lengths[1] < ms(80), "{lengths:?}");
}

#[test]
fn an_unplugged_microphone_keeps_what_was_said() {
    let source = Scripted::new(|sink, reporter, stop| {
        play(sink, stop, 0.2, 50);
        reporter.lost(lost("Desk mic"));
    });
    let mut rig = rig(source, |_| {});
    rig.start().unwrap();
    rig.wait_for("MicLost", ms(2_000));
    assert!(rig.recorder.is_recording(), "until it is collected");
    let recording = rig.recorder.stop().unwrap();
    assert!((ms(450)..=ms(520)).contains(&recording.duration), "{:?}", recording.duration);
    assert_eq!(recording.interrupted.unwrap().kind(), ErrorKind::MicLost);
    assert_eq!(read_wav(&recording.path).unwrap().len(), rig.heard.lock().unwrap().len());
    // Plugged in again.
    rig.start().unwrap();
    rig.recorder.cancel().unwrap();
}

#[test]
fn a_microphone_that_goes_quiet_without_a_word_is_noticed() {
    let mut rig = rig(Scripted::new(|sink, _, stop| play(sink, stop, 0.2, 20)), |_| {});
    rig.start().unwrap();
    let noticed = rig.wait_for("MicLost", ms(3_500));
    assert!(noticed > ms(1_500), "{noticed:?}");
    assert!(rig.recorder.stop().unwrap().interrupted.is_some());
}

#[test]
fn a_microphone_that_never_delivers_is_an_error() {
    let mut rig = rig(Scripted::new(|_, _, _| {}), |_| {});
    rig.start().unwrap();
    let waited = rig.wait_for("MicLost", ms(5_500));
    assert!(waited < ms(5_000), "{waited:?}");
    assert!(!rig.names().contains(&"Started".to_string()));
    let recording = rig.recorder.stop().unwrap();
    assert_eq!(recording.interrupted.unwrap().kind(), ErrorKind::MicBlocked);
    assert_eq!(recording.duration, Duration::ZERO);
}

#[test]
fn a_driver_warning_alone_does_not_end_the_recording() {
    let source = Scripted::new(|sink, reporter, stop| {
        play(sink, stop, 0.2, 10);
        // What Windows reports when another default device appears.
        reporter.shaky(lost("Desk mic"));
        play(sink, stop, 0.2, 500);
    });
    let mut rig = rig(source, |_| {});
    rig.start().unwrap();
    std::thread::sleep(ms(1_200));
    assert!(rig.recorder.stop().unwrap().interrupted.is_none());

    // The same warning, and then nothing: gone, and sooner than without it.
    let source = Scripted::new(|sink, reporter, stop| {
        play(sink, stop, 0.2, 10);
        reporter.shaky(lost("Desk mic"));
    });
    let mut rig = self::rig(source, |_| {});
    rig.start().unwrap();
    assert!(rig.wait_for("MicLost", ms(3_000)) < ms(1_300));
}

#[test]
fn a_muted_microphone_is_reported_once_and_sound_ends_it() {
    let source = Scripted::new(|sink, _, stop| {
        play(sink, stop, 1.0 / 32_768.0, 80); // flickering last bit
        play(sink, stop, 0.1, 500);
    });
    let mut rig = rig(source, |c| c.silent_after = ms(400));
    rig.start().unwrap();
    rig.wait_for("SoundBack", ms(3_000));
    std::thread::sleep(ms(600));
    let recording = rig.recorder.stop().unwrap();
    assert!(!recording.silent);
    assert_eq!(rig.names(), ["Started", "MicSilent", "SoundBack"]);
}

#[test]
fn the_longest_recording_ends_by_itself_and_loses_nothing() {
    let mut rig = rig(Scripted::new(|sink, _, stop| play(sink, stop, 0.2, 500)), |c| {
        c.max_duration = ms(1_000);
        c.warn_at = ms(600);
    });
    rig.start().unwrap();
    rig.wait_for("LimitReached", ms(3_000));
    std::thread::sleep(ms(200));
    let recording = rig.recorder.stop().unwrap();
    assert_eq!(recording.duration, ms(1_000));
    assert_eq!(read_wav(&recording.path).unwrap().len(), RATE);
    assert_eq!(rig.heard.lock().unwrap().len(), RATE);
    assert_eq!(rig.names(), ["Started", "NearLimit", "LimitReached"]);
}

#[test]
fn a_busy_microphone_is_tried_again() {
    let blocked = || EngineError::new(ErrorKind::MicBlocked, "in use");
    let mut source = Scripted::new(|sink, _, stop| play(sink, stop, 0.2, 500));
    source.refusals = vec![blocked(), blocked()];
    let mut rig = rig(source, |_| {});
    let asked = Instant::now();
    rig.start().unwrap();
    assert!(asked.elapsed() < ms(2_000));
    rig.recorder.cancel().unwrap();

    let mut source = Scripted::new(|sink, _, stop| play(sink, stop, 0.2, 500));
    source.refusals = vec![EngineError::new(ErrorKind::MicMissing, "none")];
    let mut rig = self::rig(source, |_| {});
    assert_eq!(rig.start().unwrap_err().kind(), ErrorKind::MicMissing);
    assert!(!rig.recorder.is_recording());
    rig.start().unwrap(); // plugged in meanwhile
    rig.recorder.cancel().unwrap();
}

#[test]
fn a_driver_that_hangs_does_not_hang_the_app() {
    struct Hanging;
    impl AudioSource for Hanging {
        fn open(&mut self, _: SourceSink, _: SourceReporter) -> Result<Opened> {
            std::thread::sleep(Duration::from_secs(30));
            Err(EngineError::new(ErrorKind::Internal, ""))
        }
        fn close(&mut self) {}
    }
    let mut rig = rig(Hanging, |_| {});
    let asked = Instant::now();
    assert_eq!(rig.start().unwrap_err().kind(), ErrorKind::MicBlocked);
    assert!(asked.elapsed() < ms(5_500));
    assert!(!rig.recorder.is_recording());
}

#[test]
fn a_disk_that_cannot_be_written_does_not_stop_the_dictation() {
    let mut rig = rig(Scripted::new(|sink, _, stop| play(sink, stop, 0.2, 500)), |c| {
        // A file is in the place of the folder.
        std::fs::write(&c.spool_dir, b"").unwrap();
    });
    rig.start().unwrap();
    std::thread::sleep(ms(200));
    let recording = rig.recorder.stop().unwrap();
    assert!(recording.not_saved.is_some());
    assert!(recording.duration >= ms(300));
    assert_eq!(rig.heard.lock().unwrap().len(), (recording.duration.as_secs_f64() * 16_000.0).round() as usize);
    assert_eq!(rig.names(), ["NotSaved", "Started"]);
}

#[test]
fn audio_that_a_busy_computer_missed_is_counted() {
    let source = Scripted::new(|sink, _, stop| {
        play(sink, stop, 0.2, 10);
        // A minute in one go: more than the buffer holds at this rate.
        sink.audio(&vec![0.2; RATE * 60], 1);
        play(sink, stop, 0.2, 500);
    });
    let mut rig = rig(source, |_| {});
    rig.start().unwrap();
    std::thread::sleep(ms(400));
    let recording = rig.recorder.stop().unwrap();
    assert!(recording.missed > Duration::from_secs(5), "{:?}", recording.missed);
    assert!(recording.duration + recording.missed >= Duration::from_secs(60));
}

#[test]
fn a_stand_in_microphone_is_announced() {
    let mut source = Scripted::new(|sink, _, stop| play(sink, stop, 0.2, 500));
    source.about.fallback = true;
    let mut rig = rig(source, |_| {});
    rig.start().unwrap();
    rig.wait_for("Started", ms(1_000));
    let recording = rig.recorder.cancel().unwrap();
    assert_eq!(rig.names(), ["Fallback", "Started"]);
    assert_eq!(recording.microphone, "Desk mic");
}

#[test]
fn calls_in_the_wrong_order_are_errors() {
    let mut rig = rig(Scripted::new(|sink, _, stop| play(sink, stop, 0.2, 500)), |_| {});
    assert!(rig.recorder.stop().is_err());
    rig.recorder.close();
    rig.start().unwrap();
    assert!(rig.recorder.stop().is_ok());
    assert!(rig.recorder.stop().is_err());
    rig.start().unwrap();
    assert_eq!(rig.recorder.start(None).unwrap_err().kind(), ErrorKind::Busy);
    assert!(rig.recorder.is_recording(), "the first one goes on");
    rig.recorder.cancel().unwrap();
}

#[test]
fn an_app_that_quits_while_recording_keeps_the_recording() {
    let mut rig = rig(Scripted::new(|sink, _, stop| play(sink, stop, 0.2, 500)), |_| {});
    rig.start().unwrap();
    std::thread::sleep(ms(400));
    let Rig { recorder, dir, .. } = rig;
    drop(recorder);
    std::thread::sleep(ms(300));
    let found = recover_recordings(dir.path().join("recordings")).unwrap();
    assert_eq!(found.len(), 1);
    assert!(found[0].duration >= ms(300), "{:?}", found[0].duration);
}

#[test]
fn from_microphone_to_text() {
    struct Echo;
    impl Recognizer for Echo {
        fn transcribe(&mut self, pcm: &[f32], _: &Hints) -> Result<Transcript> {
            Ok(Transcript { text: format!("{} ms", pcm.len() / 16), ..Transcript::default() })
        }
    }
    let speech = crate::transcriber_tests::speech();
    let length = speech.len();
    let mut rig = rig(WavSource::from_samples(speech, SAMPLE_RATE, 1, 1.0), |_| {});
    let transcriber = Transcriber::new(Box::new(Echo)).unwrap();
    let live = transcriber.begin(Hints::default());
    rig.recorder.start(Some(live.tap())).unwrap();
    std::thread::sleep(Duration::from_micros(length as u64 * 1_000_000 / 16_000) + ms(50));
    let recording = rig.recorder.stop().unwrap();
    let live = live.finish().unwrap();
    // The saved file gives the same speech as the live recording, give or take
    // the silence at its end.
    let again = transcriber.transcribe_file(&recording.path, &Hints::default()).unwrap();
    let length = |t: Transcript| t.text.trim_end_matches(" ms").parse::<i64>().unwrap();
    let (live, again) = (length(live), length(again));
    assert!(live > 2_400 && (live - again).abs() < 200, "{live} ms live, {again} ms from the file");
}
