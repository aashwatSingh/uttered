//! Live transcription with a pretend model, so that no download is needed.
//! The speech detector is the real one.

use crate::{
    EngineError, ErrorKind, Hints, Live, Recognizer, Result, Transcriber, Transcript, SAMPLE_RATE,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SECOND: usize = SAMPLE_RATE as usize;

/// "He was not an ill disposed young man", three seconds.
pub(crate) fn speech() -> Vec<f32> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/speech.wav");
    crate::read_wav(path).unwrap()
}

/// Room noise at about -66 dB.
pub(crate) fn hush(samples: usize) -> Vec<f32> {
    noise(samples, 0.001)
}

pub(crate) fn noise(samples: usize, loudness: f32) -> Vec<f32> {
    let mut x = 7u32;
    (0..samples)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x as f32 / u32::MAX as f32 - 0.5) * loudness
        })
        .collect()
}

/// Says `text`, or `piece 1`, `piece 2`, ... and remembers what it was given.
#[derive(Default)]
struct Pretend {
    log: Arc<Mutex<Vec<(usize, Hints)>>>,
    text: Option<&'static str>,
    /// Work per second of audio.
    pace: Duration,
    language: Option<&'static str>,
    fail: Option<fn() -> Result<Transcript>>,
}

impl Recognizer for Pretend {
    fn transcribe(&mut self, pcm: &[f32], hints: &Hints) -> Result<Transcript> {
        let number = {
            let mut log = self.log.lock().unwrap();
            log.push((pcm.len(), hints.clone()));
            log.len()
        };
        std::thread::sleep(self.pace.mul_f64(pcm.len() as f64 / SECOND as f64));
        if let Some(fail) = self.fail {
            return fail();
        }
        Ok(Transcript {
            text: self.text.map_or_else(|| format!("piece {number}"), str::to_string),
            language: self.language.map(str::to_string),
            ..Transcript::default()
        })
    }
}

type Log = Arc<Mutex<Vec<(usize, Hints)>>>;

fn pretend(change: impl FnOnce(&mut Pretend)) -> (Transcriber, Log) {
    let mut model = Pretend::default();
    change(&mut model);
    let log = model.log.clone();
    (Transcriber::new(Box::new(model)).unwrap(), log)
}

fn feed(live: &Live, pcm: &[f32]) {
    let mut tap = live.tap();
    for block in pcm.chunks(SECOND / 100) {
        tap(block);
    }
}

fn kind(result: Result<Transcript>) -> ErrorKind {
    result.unwrap_err().kind()
}

#[test]
fn silence_and_noise_never_reach_the_model() {
    let (transcriber, log) = pretend(|_| {});
    let mut clicks = hush(5 * SECOND);
    for at in (0..5 * SECOND - 80).step_by(SECOND / 3) {
        for i in 0..80 {
            clicks[at + i] += if i % 2 == 0 { 0.5 } else { -0.5 } * (1.0 - i as f32 / 80.0);
        }
    }
    let hum: Vec<f32> = (0..5 * SECOND)
        .map(|i| (i as f32 * 100.0 * std::f32::consts::TAU / SECOND as f32).sin() * 0.05)
        .collect();
    let cases = [
        ("zeros", vec![0.0; 5 * SECOND]),
        ("quiet room", hush(5 * SECOND)),
        ("loud hiss", noise(5 * SECOND, 0.3)),
        ("typing", clicks),
        ("mains hum", hum),
    ];
    for (name, pcm) in cases {
        let result = transcriber.transcribe(&pcm, &Hints::default());
        assert_eq!(kind(result), ErrorKind::NothingHeard, "{name}");
        assert_eq!(log.lock().unwrap().len(), 0, "{name} reached the model");
    }
}

#[test]
fn a_tap_is_too_short() {
    let (transcriber, log) = pretend(|_| {});
    assert_eq!(kind(transcriber.transcribe(&speech()[..3_000], &Hints::default())), ErrorKind::TooShort);
    assert_eq!(kind(transcriber.transcribe(&[], &Hints::default())), ErrorKind::TooShort);
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn quiet_and_whispered_speech_gets_through() {
    // Peaks from -6 dB down to -56 dB, as 16-bit audio.
    for gain in [1.0, 0.1, 0.03, 0.01, 0.003] {
        let (transcriber, log) = pretend(|_| {});
        let quiet: Vec<f32> =
            speech().iter().map(|s| (s * gain * 32_768.0).round() / 32_768.0).collect();
        let result = transcriber.transcribe(&quiet, &Hints::default());
        assert!(result.is_ok(), "gain {gain}: {result:?}");
        // Nearly all of it: the clip has little silence at its ends.
        let heard: usize = log.lock().unwrap().iter().map(|(n, _)| n).sum();
        assert!(heard > quiet.len() * 7 / 10, "gain {gain}: {heard} of {}", quiet.len());
    }
}

#[test]
fn long_speech_is_split_at_pauses_and_keeps_its_order() {
    let (transcriber, log) = pretend(|_| {});
    let mut pcm = Vec::new();
    for _ in 0..40 {
        pcm.extend(speech());
        pcm.extend(hush(SECOND / 2));
    }
    let transcript = transcriber.transcribe(&pcm, &Hints::default()).unwrap();
    let log = log.lock().unwrap();
    let expected: Vec<String> = (1..=log.len()).map(|n| format!("piece {n}")).collect();
    assert_eq!(transcript.text, expected.join(" "));
    assert!((6..=20).contains(&log.len()), "{} pieces", log.len());
    assert!(log.iter().all(|(n, _)| *n <= 21 * SECOND), "a piece is too long for the model");
    let given: usize = log.iter().map(|(n, _)| n).sum();
    // Every sentence went in. Only pauses may be shorter.
    assert!(given > 40 * speech().len() * 9 / 10, "{given} of {}", pcm.len());
}

#[test]
fn speech_without_any_pause_is_still_split() {
    let (transcriber, log) = pretend(|_| {});
    // The loudest second of the clip, over and over.
    let clip = speech();
    let from = (0..clip.len() - SECOND)
        .step_by(SECOND / 10)
        .max_by(|a, b| {
            let loud = |at: usize| crate::gate::rms(&clip[at..at + SECOND]);
            loud(*a).total_cmp(&loud(*b))
        })
        .unwrap();
    let pcm = clip[from..from + SECOND].repeat(60);
    transcriber.transcribe(&pcm, &Hints::default()).unwrap();
    let log = log.lock().unwrap();
    assert!(log.len() >= 3);
    assert!(log.iter().all(|(n, _)| *n <= 22 * SECOND));
    assert!(log.iter().map(|(n, _)| n).sum::<usize>() >= 59 * SECOND);
}

#[test]
fn a_pause_before_release_leaves_nothing_to_wait_for() {
    // A slow computer: a quarter of a second of work for each second of audio.
    let (transcriber, log) = pretend(|m| m.pace = Duration::from_millis(250));
    let live = transcriber.begin(Hints::default());
    feed(&live, &speech());
    feed(&live, &hush(SECOND * 4 / 10));
    std::thread::sleep(Duration::from_millis(1_500)); // the person hesitates
    assert_eq!(log.lock().unwrap().len(), 1, "decoded before the keys are let go");
    let released = Instant::now();
    assert_eq!(live.finish().unwrap().text, "piece 1");
    assert!(released.elapsed() < Duration::from_millis(100), "{:?}", released.elapsed());
    assert_eq!(log.lock().unwrap().len(), 1, "nothing may be decoded twice");
}

#[test]
fn a_guess_is_replaced_when_the_person_goes_on() {
    let (transcriber, log) = pretend(|_| {});
    let live = transcriber.begin(Hints::default());
    feed(&live, &speech());
    feed(&live, &hush(SECOND * 4 / 10));
    std::thread::sleep(Duration::from_millis(200));
    feed(&live, &speech());
    let transcript = live.finish().unwrap();
    // One piece with both sentences, not two and not the first one twice.
    let log = log.lock().unwrap();
    assert_eq!(transcript.text, format!("piece {}", log.len()));
    assert!(log.last().unwrap().0 > 2 * speech().len() * 9 / 10);
}

/// A slower computer: the first guess is cheap enough to make, the next one is
/// not. The first one must then not stand for both sentences.
#[test]
fn a_guess_too_costly_to_replace_is_not_used() {
    let (transcriber, log) = pretend(|m| m.pace = Duration::from_millis(250));
    let live = transcriber.begin(Hints::default());
    feed(&live, &speech());
    feed(&live, &hush(SECOND * 4 / 10));
    std::thread::sleep(Duration::from_millis(1_500)); // the guess is decoded
    feed(&live, &speech());
    feed(&live, &hush(SECOND * 4 / 10));
    let text = live.finish().unwrap().text;
    let heard: Vec<usize> = log.lock().unwrap().iter().map(|(n, _)| *n).collect();
    assert!(*heard.last().unwrap() > 2 * speech().len() * 9 / 10, "text {text:?}, model was given {heard:?}");
}

/// The detector misses words on bad lines. They are loud, so they are kept, and
/// a guess made before them must not stand for them. A click must not cost it.
#[test]
fn loud_sound_after_a_guess_is_not_left_out() {
    let click: Vec<f32> = (0..SECOND / 100).map(|i| if i % 2 == 0 { 0.5 } else { -0.5 }).collect();
    for (after, decoded) in [(noise(SECOND / 2, 0.3), 2), (click, 1)] {
        let (transcriber, log) = pretend(|_| {});
        let live = transcriber.begin(Hints::default());
        feed(&live, &speech());
        feed(&live, &hush(SECOND * 4 / 10));
        feed(&live, &after);
        live.finish().unwrap();
        let log = log.lock().unwrap();
        assert_eq!(log.len(), decoded, "{log:?}");
    }
}

/// The first run of a model is slow for reasons of its own. Counted into the
/// pace, it would leave the first dictation without guesses.
#[test]
fn the_warm_up_does_not_count_into_the_pace() {
    let (transcriber, log) = pretend(|m| m.pace = Duration::from_millis(400));
    transcriber.warm_up();
    std::thread::sleep(Duration::from_millis(800)); // it is done
    let live = transcriber.begin(Hints::default());
    feed(&live, &speech());
    feed(&live, &hush(SECOND * 4 / 10));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(log.lock().unwrap().len(), 2, "the warm-up and a guess");
}

#[test]
fn a_failing_model_is_an_error_and_the_next_try_works() {
    let failures: [fn() -> Result<Transcript>; 2] = [
        || Err(EngineError::new(ErrorKind::ModelFailed, "no")),
        || panic!("a bug in the model"),
    ];
    for fail in failures {
        let (transcriber, log) = pretend(|m| m.fail = Some(fail));
        for tries in 1..=2 {
            let result = transcriber.transcribe(&speech(), &Hints::default());
            assert_eq!(kind(result), ErrorKind::ModelFailed);
            assert_eq!(log.lock().unwrap().len(), tries);
        }
    }
}

#[test]
fn two_dictations_at_once_do_not_mix() {
    let (transcriber, log) = pretend(|m| m.pace = Duration::from_millis(30));
    let hints = |language: &str| Hints { language: Some(language.into()) };
    let (first, second) = (transcriber.begin(hints("en")), transcriber.begin(hints("de")));
    for block in speech().chunks(SECOND / 10) {
        feed(&first, block);
        feed(&second, block);
    }
    let one = std::thread::spawn(move || first.finish().unwrap().text);
    let two = second.finish().unwrap().text;
    let one = one.join().unwrap();
    assert_ne!(one, two);
    let log = log.lock().unwrap();
    for (text, language) in [(one, "en"), (two, "de")] {
        let number: usize = text.strip_prefix("piece ").unwrap().parse().unwrap();
        assert_eq!(log[number - 1].1.language.as_deref(), Some(language));
    }
}

#[test]
fn a_dropped_dictation_stops_working() {
    let (transcriber, log) = pretend(|m| m.pace = Duration::from_millis(100));
    let live = transcriber.begin(Hints::default());
    let mut long = Vec::new();
    for _ in 0..20 {
        long.extend(speech());
        long.extend(hush(SECOND));
    }
    feed(&live, &long);
    live.cancel();
    let started = log.lock().unwrap().len();
    // The next dictation does not wait behind the cancelled one.
    transcriber.transcribe(&speech(), &Hints::default()).unwrap();
    assert!(log.lock().unwrap().len() <= started + 2);
}

#[test]
fn the_model_outlives_its_transcriber_until_the_text_is_there() {
    let (transcriber, _) = pretend(|m| m.pace = Duration::from_millis(50));
    let live = transcriber.begin(Hints::default());
    drop(transcriber); // the person switches models in settings
    feed(&live, &speech());
    assert_eq!(live.finish().unwrap().text, "piece 1");
}

#[test]
fn the_language_of_the_first_piece_holds_for_the_rest() {
    let (transcriber, log) = pretend(|m| m.language = Some("de"));
    let mut pcm = Vec::new();
    for _ in 0..12 {
        pcm.extend(speech());
        pcm.extend(hush(SECOND));
    }
    let transcript = transcriber.transcribe(&pcm, &Hints::default()).unwrap();
    assert_eq!(transcript.language.as_deref(), Some("de"));
    let log = log.lock().unwrap();
    assert!(log.len() > 2);
    assert_eq!(log[0].1.language, None);
    assert_eq!(log.last().unwrap().1.language.as_deref(), Some("de"));
}

#[test]
fn an_impossible_answer_is_not_believed() {
    let (transcriber, _) = pretend(|m| {
        m.text = Some("Thank you so much for watching this video and please do not forget to like and subscribe to our channel for many more videos like this one every single week of the year so see you next time");
    });
    assert_eq!(kind(transcriber.transcribe(&speech(), &Hints::default())), ErrorKind::NothingHeard);
}

#[test]
fn broken_files_are_errors() {
    let (transcriber, _) = pretend(|_| {});
    let missing = transcriber.transcribe_file("/no/such/file.wav", &Hints::default());
    assert_eq!(kind(missing), ErrorKind::Io);
}

/// Right after a start nobody knows how fast this computer is, so a long guess
/// is not made: it could still be running when the key goes up.
#[test]
fn before_anything_was_measured_only_short_guesses_are_made() {
    // A stretch of it without a pause, which would be guessed at and measured.
    let words = &speech()[SECOND / 2..SECOND * 5 / 4];
    for (times, guessed) in [(4, true), (14, false)] {
        let (transcriber, log) = pretend(|_| {});
        let live = transcriber.begin(Hints::default());
        (0..times).for_each(|_| feed(&live, words));
        feed(&live, &hush(SECOND * 4 / 10));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(!log.lock().unwrap().is_empty(), guessed, "{times}: {:?}", log.lock().unwrap());
        live.finish().unwrap();
        assert_eq!(log.lock().unwrap().len(), 1, "read once and as a whole");
    }
}
