//! From live audio to text, with most of the work done before the key goes up.
//!
//! Audio is cut at pauses while the person speaks. Each finished piece is
//! decoded in the background at once, and every pause starts a guess that the
//! person is done. Usually only the last sentence, or nothing, is left to do
//! when recording stops.

use crate::gate::{Chunker, Piece, SpeechGate, Step};
use crate::{AudioTap, EngineError, ErrorKind, Hints, Recognizer, Result, Transcript, SAMPLE_RATE};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Shorter recordings cannot hold a word.
const TOO_SHORT: usize = SAMPLE_RATE as usize / 4;
/// Longest guess worth making. A longer one could still be running when the key
/// goes up, and would then cost time instead of saving it.
const MAX_GUESS: Duration = Duration::from_millis(900);

/// A loaded model plus speech detection, ready to use from any thread. Clones
/// share the same model. Requests run one after another.
///
/// The model stays in memory until the last clone and the last [`Live`] are
/// gone, so switching models never disturbs a dictation that is under way.
#[derive(Clone)]
pub struct Transcriber {
    shared: Arc<Shared>,
}

struct Shared {
    jobs: Sender<Job>,
    /// Detectors that are not in use. Loading one takes a moment.
    gates: Mutex<Vec<SpeechGate>>,
    max_seconds: f32,
    /// Decode time per second of audio, in microseconds, from recent work.
    pace: Arc<AtomicU64>,
}

struct Job {
    audio: Vec<f32>,
    /// Longest text that is believable for this audio.
    max_words: usize,
    session: Arc<Session>,
    answer: Arc<Answer>,
}

/// What the pieces of one recording have in common.
struct Session {
    hints: Hints,
    /// Set by the first piece that tells, so that one dictation does not hop
    /// between languages.
    language: Mutex<Option<String>>,
    cancelled: AtomicBool,
}

/// A result that arrives later.
#[derive(Default)]
struct Answer {
    value: Mutex<Option<Result<Transcript>>>,
    ready: Condvar,
    /// Nobody needs this any more. Skipped if it has not started.
    unwanted: AtomicBool,
}

/// A panic elsewhere must not take the text down with it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Answer {
    fn set(&self, result: Result<Transcript>) {
        *lock(&self.value) = Some(result);
        self.ready.notify_all();
    }

    fn wait(&self) -> Result<Transcript> {
        let mut value = lock(&self.value);
        loop {
            if let Some(result) = &*value {
                return result.clone();
            }
            value = self.ready.wait(value).unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    fn peek(&self) -> Option<Result<Transcript>> {
        lock(&self.value).clone()
    }
}

/// Answers even when the decoder thread dies, so that nobody waits for ever.
impl Drop for Job {
    fn drop(&mut self) {
        if lock(&self.answer.value).is_none() {
            self.answer.set(Err(EngineError::new(ErrorKind::Cancelled, "Cancelled.")));
        }
    }
}

impl Transcriber {
    /// Starts the decoder thread. Fails only when speech detection cannot load.
    pub fn new(recognizer: Box<dyn Recognizer>) -> Result<Self> {
        let gates = Mutex::new(vec![SpeechGate::new()?]);
        let max_seconds = recognizer.max_seconds();
        let (jobs, inbox) = channel();
        let pace = Arc::new(AtomicU64::new(0));
        let measured = pace.clone();
        std::thread::Builder::new()
            .name("uttered-decoder".into())
            .spawn(move || decode_all(recognizer, &inbox, &measured))
            .map_err(|e| {
                EngineError::new(ErrorKind::Internal, "Speech recognition could not start.")
                    .with_detail(e)
            })?;
        Ok(Self { shared: Arc::new(Shared { jobs, gates, max_seconds, pace }) })
    }

    /// Runs the model once on a short clip so that the first real dictation is
    /// not slower than the rest. Returns at once; the work is in the background.
    pub fn warm_up(&self) {
        let session = Arc::new(Session::new(Hints::default()));
        // One second of quiet noise. The text is thrown away.
        let audio = (0..SAMPLE_RATE).map(|i| ((i * 7_919) % 101) as f32 * 1e-5).collect();
        self.shared.submit(audio, 0, &session);
    }

    /// Starts a live transcription. Feed it through [`Live::tap`].
    pub fn begin(&self, hints: Hints) -> Live {
        let gate = lock(&self.shared.gates).pop().map_or_else(SpeechGate::new, Ok);
        let (chunker, broken) = match gate {
            Ok(gate) => (Some(Chunker::new(gate, self.shared.max_seconds)), None),
            Err(e) => (None, Some(e)),
        };
        Live {
            inner: Arc::new(Mutex::new(Inner {
                shared: self.shared.clone(),
                session: Arc::new(Session::new(hints)),
                chunker,
                broken,
                samples: 0,
                pieces: Vec::new(),
                guess: None,
            })),
        }
    }

    /// Transcribes a whole 16 kHz mono clip. Blocks.
    pub fn transcribe(&self, pcm16k: &[f32], hints: &Hints) -> Result<Transcript> {
        let live = self.begin(hints.clone());
        {
            let mut inner = lock(&live.inner);
            for part in pcm16k.chunks(SAMPLE_RATE as usize) {
                inner.take_in(part, false);
            }
        }
        live.finish()
    }

    /// Transcribes a WAV file, for retry, undo and recovery. Blocks.
    pub fn transcribe_file(&self, path: impl AsRef<Path>, hints: &Hints) -> Result<Transcript> {
        self.transcribe(&crate::read_wav(path)?, hints)
    }
}

impl Session {
    fn new(hints: Hints) -> Self {
        Self {
            hints,
            language: Mutex::new(None),
            cancelled: AtomicBool::new(false),
        }
    }
}

impl Shared {
    fn submit(
        &self,
        audio: Vec<f32>,
        max_words: usize,
        session: &Arc<Session>,
    ) -> Arc<Answer> {
        let answer = Arc::new(Answer::default());
        let job = Job { audio, max_words, session: session.clone(), answer: answer.clone() };
        // When the thread is gone, the job is dropped and answers itself.
        let _ = self.jobs.send(job);
        answer
    }

    fn submit_piece(&self, piece: Piece, session: &Arc<Session>) -> Arc<Answer> {
        // Fast talkers reach 5 words a second. A model that writes far more is
        // making it up.
        let max_words = 6 + (piece.speech_seconds * 9.0) as usize;
        self.submit(piece.audio, max_words, session)
    }

    /// How long a clip will take, or zero when nothing was measured yet.
    fn estimate(&self, samples: usize) -> Duration {
        let micros = self.pace.load(Ordering::Relaxed) as f64;
        Duration::from_secs_f64(samples as f64 / f64::from(SAMPLE_RATE) * micros / 1e6)
    }
}

/// The decoder thread: owns the model and does one job at a time.
fn decode_all(mut recognizer: Box<dyn Recognizer>, inbox: &Receiver<Job>, pace: &AtomicU64) {
    while let Ok(job) = inbox.recv() {
        if job.answer.unwanted.load(Ordering::SeqCst) || job.session.cancelled.load(Ordering::SeqCst) {
            continue; // Dropping the job answers it.
        }
        let mut hints = job.session.hints.clone();
        if hints.language.is_none() {
            hints.language = lock(&job.session.language).clone();
        }
        let started = Instant::now();
        let result = catch_unwind(AssertUnwindSafe(|| recognizer.transcribe(&job.audio, &hints)))
            .unwrap_or_else(|_| {
                Err(EngineError::new(
                    ErrorKind::ModelFailed,
                    "The speech model stopped while working. Your recording is saved, so you can try again.",
                )
                .with_detail("panic in the recogniser"))
            });
        // Short clips say little about the pace of long ones. The warm-up, the
        // one job of which no words are expected, is slow for its own reasons.
        let seconds = job.audio.len() as f64 / f64::from(SAMPLE_RATE);
        if result.is_ok() && seconds >= 1.0 && job.max_words > 0 {
            let now = started.elapsed().as_micros() as f64 / seconds;
            let old = pace.load(Ordering::Relaxed) as f64;
            let mixed = if old == 0.0 { now } else { old * 0.6 + now * 0.4 };
            pace.store(mixed as u64, Ordering::Relaxed);
        }
        let result = result.map(|mut transcript| {
            transcript.text = believable(&transcript.text, job.max_words);
            if !transcript.text.is_empty() && seconds >= 3.0 {
                let mut language = lock(&job.session.language);
                if language.is_none() {
                    language.clone_from(&transcript.language);
                }
            }
            transcript
        });
        job.answer.set(result);
    }
}

/// Empties text that cannot have been said in the time there was.
fn believable(text: &str, max_words: usize) -> String {
    let text = text.trim();
    let spoken = text.chars().any(char::is_alphanumeric);
    if !spoken || text.split_whitespace().count() > max_words {
        return String::new();
    }
    text.to_string()
}

/// One dictation being decoded while it is spoken. Dropping it cancels it.
pub struct Live {
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    shared: Arc<Shared>,
    session: Arc<Session>,
    chunker: Option<Chunker>,
    broken: Option<EngineError>,
    samples: usize,
    pieces: Vec<Part>,
    /// The guess for the piece that is still open.
    guess: Option<Arc<Answer>>,
}

/// A finished piece of the recording.
struct Part {
    answer: Arc<Answer>,
    overlaps_previous: bool,
}

impl Inner {
    fn take_in(&mut self, pcm: &[f32], guess: bool) {
        self.samples += pcm.len();
        let Some(mut chunker) = self.chunker.take() else { return };
        chunker.push(pcm, |step| match step {
            Step::Cut { piece, as_reported } => self.close_piece(piece, as_reported),
            Step::Pause(piece) => {
                // The old guess does not hold what was said since, so it goes
                // even when no new one is made.
                self.drop_guess();
                if guess && self.shared.estimate(piece.audio.len()) <= MAX_GUESS {
                    self.guess = Some(self.shared.submit_piece(piece, &self.session));
                }
            }
        });
        self.chunker = Some(chunker);
    }

    /// Files a finished piece. `guess_holds`: the guess says the same.
    fn close_piece(&mut self, piece: Option<Piece>, guess_holds: bool) {
        let guess = if guess_holds { self.guess.take() } else { None };
        self.drop_guess();
        if let Some(piece) = piece {
            let overlaps_previous = piece.overlaps_previous;
            let answer = guess.unwrap_or_else(|| self.shared.submit_piece(piece, &self.session));
            self.pieces.push(Part { answer, overlaps_previous });
        }
    }

    /// Tells the decoder not to bother with a guess it has not started.
    fn drop_guess(&mut self) {
        if let Some(guess) = self.guess.take() {
            guess.unwanted.store(true, Ordering::SeqCst);
        }
    }

    /// Hands out the last piece.
    fn close(&mut self) -> Result<()> {
        if let Some(error) = self.broken.take() {
            return Err(error);
        }
        let Some(mut chunker) = self.chunker.take() else { return Ok(()) };
        let last = chunker.finish();
        let guess_holds = chunker.is_unchanged_since_pause();
        lock(&self.shared.gates).push(chunker.into_gate());
        self.close_piece(last, guess_holds);
        Ok(())
    }
}

impl Live {
    /// Hand this to [`crate::Recorder::start`].
    pub fn tap(&self) -> AudioTap {
        let inner = self.inner.clone();
        Box::new(move |pcm| lock(&inner).take_in(pcm, true))
    }

    /// Text decoded so far, for a live preview. Grows in steps at pauses.
    pub fn partial(&self) -> String {
        let inner = lock(&self.inner);
        let mut text = String::new();
        for part in &inner.pieces {
            if let Some(Ok(transcript)) = part.answer.peek() {
                append(&mut text, &transcript.text, part.overlaps_previous);
            }
        }
        if let Some(Ok(transcript)) = inner.guess.as_ref().and_then(|g| g.peek()) {
            append(&mut text, &transcript.text, false);
        }
        text
    }

    /// Decodes what is left and returns the whole text. Call it after
    /// [`crate::Recorder::stop`]. Blocks.
    ///
    /// Fails with `NothingHeard` when there was no speech and `TooShort` when
    /// the clip cannot hold a word.
    pub fn finish(self) -> Result<Transcript> {
        let (pieces, samples) = {
            let mut inner = lock(&self.inner);
            inner.close()?;
            (std::mem::take(&mut inner.pieces), inner.samples)
        };
        if samples < TOO_SHORT {
            return Err(EngineError::new(
                ErrorKind::TooShort,
                "That was too short. Hold the key while you speak.",
            ));
        }
        let mut whole = Transcript {
            audio_ms: samples as u64 * 1000 / u64::from(SAMPLE_RATE),
            ..Transcript::default()
        };
        for part in pieces {
            let transcript = part.answer.wait()?;
            append(&mut whole.text, &transcript.text, part.overlaps_previous);
            whole.decode_ms += transcript.decode_ms;
            if whole.language.is_none() {
                whole.language = transcript.language;
            }
        }
        if whole.text.is_empty() {
            return Err(EngineError::new(ErrorKind::NothingHeard, "No speech was heard."));
        }
        Ok(whole)
    }

    /// Drops the work.
    pub fn cancel(self) {}
}

impl Drop for Live {
    fn drop(&mut self) {
        let mut inner = lock(&self.inner);
        // After `finish` there is nothing left to cancel.
        inner.session.cancelled.store(true, Ordering::SeqCst);
        if let Some(chunker) = inner.chunker.take() {
            lock(&inner.shared.gates).push(chunker.into_gate());
        }
    }
}

/// Adds the text of the next piece.
fn append(text: &mut String, next: &str, overlaps: bool) {
    let next = next.trim();
    if next.is_empty() {
        return;
    }
    if text.is_empty() {
        text.push_str(next);
        return;
    }
    if overlaps {
        merge(text, next);
        return;
    }
    let spaceless = |c: Option<char>| c.is_some_and(writes_without_spaces);
    if !(spaceless(text.chars().next_back()) && spaceless(next.chars().next())) {
        text.push(' ');
    }
    text.push_str(next);
}

/// Chinese and Japanese put no spaces between sentences.
fn writes_without_spaces(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{FF00}'..='\u{FF60}')
}

/// Words on each side of a cut that may be the same audio.
const MAX_SHARED: usize = 9;

/// Joins two texts whose audio overlaps by about a second and a half: finds the
/// words both have and keeps them once.
fn merge(text: &mut String, next: &str) {
    let bare = |word: &str| {
        word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>()
    };
    let old: Vec<&str> = text.split_whitespace().collect();
    let new: Vec<&str> = next.split_whitespace().collect();
    let old_tail = old.len().saturating_sub(MAX_SHARED);
    let old_bare: Vec<String> = old[old_tail..].iter().map(|w| bare(w)).collect();
    let new_bare: Vec<String> = new.iter().take(MAX_SHARED).map(|w| bare(w)).collect();

    // Longest run of equal words. The later one in the old text wins a tie,
    // because words near its very end are often cut in half. In the new text
    // the earlier one wins, or a repeated small word would cut what is between.
    let (mut best, mut best_old, mut best_new) = (0, 0, 0);
    for i in 0..old_bare.len() {
        for j in 0..new_bare.len() {
            let run = old_bare[i..]
                .iter()
                .zip(&new_bare[j..])
                .take_while(|(a, b)| a == b && !a.is_empty())
                .count();
            if run > 0 && (run > best || (run == best && i > best_old)) {
                (best, best_old, best_new) = (run, i, j);
            }
        }
    }
    let (keep_old, skip_new) = if best > 0 {
        (old_tail + best_old, best_new)
    } else {
        // Nothing in common. Keep everything: a doubled word is easier to fix
        // than a missing one.
        (old.len(), 0)
    };
    let joined: Vec<&str> =
        old[..keep_old].iter().chain(&new[skip_new..]).copied().collect();
    let mut joined = joined.join(" ");
    // The recogniser starts every piece with a capital. In the middle of a
    // sentence, the spelling of the first piece is the right one.
    if let (true, Some(first_old)) = (best > 0, old.get(keep_old)) {
        let at: usize = old[..keep_old].iter().map(|w| w.len() + 1).sum();
        let end = at + new[skip_new].len();
        // Only what follows the word: it may have marks inside, like "3.5".
        let ending = &new[skip_new][new[skip_new].trim_end_matches(|c: char| !c.is_alphanumeric()).len()..];
        let word = first_old.trim_end_matches(|c: char| !c.is_alphanumeric());
        joined.replace_range(at..end, &format!("{word}{ending}"));
    }
    *text = joined;
}

#[cfg(test)]
#[path = "transcriber_random_tests.rs"]
mod random;

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(parts: &[(&str, bool)]) -> String {
        let mut text = String::new();
        for (part, overlaps) in parts {
            append(&mut text, part, *overlaps);
        }
        text
    }

    #[test]
    fn pieces_join_with_one_space() {
        assert_eq!(joined(&[("Hello there.", false), (" How are you?", false)]), "Hello there. How are you?");
        assert_eq!(joined(&[("", false), ("One.", false), ("  ", false), ("Two.", false)]), "One. Two.");
        assert_eq!(joined(&[("你好。", false), ("今天好吗", false)]), "你好。今天好吗");
        assert_eq!(joined(&[("你好。", false), ("Hello", false)]), "你好。 Hello");
    }

    #[test]
    fn overlapping_pieces_neither_double_nor_lose_words() {
        // Clean overlap, and the last word of the first piece cut in half.
        assert_eq!(
            joined(&[("we should meet on Tuesday after", false), ("Meet on Tuesday afternoon at three.", true)]),
            "we should meet on Tuesday afternoon at three."
        );
        // The second piece begins with a word it only half heard.
        assert_eq!(
            joined(&[("send the report to Anna and", false), ("Port to Anna and then call me.", true)]),
            "send the report to Anna and then call me."
        );
        assert_eq!(
            joined(&[("I like it.", false), ("It, really.", true)]),
            "I like it, really."
        );
        // Nothing in common: keep it all.
        assert_eq!(joined(&[("one two", false), ("three four", true)]), "one two three four");
    }

    #[test]
    fn a_repeated_small_word_at_a_cut_costs_nothing() {
        for (one, two, whole) in [
            ("and then we", "we can talk about what we saw", "and then we can talk about what we saw"),
            ("I will send it to", "to Anna and then to Ben", "I will send it to Anna and then to Ben"),
            ("call me when you get to the", "the office and the shop", "call me when you get to the office and the shop"),
        ] {
            assert_eq!(joined(&[(one, false), (two, true)]), whole);
        }
    }

    #[test]
    fn a_word_with_marks_inside_is_written_once() {
        for (one, two, whole) in [
            ("it went up 3.5", "3.5 percent", "it went up 3.5 percent"),
            ("meet at 10:30", "10:30 sharp.", "meet at 10:30 sharp."),
            ("it costs $5", "$5 per seat", "it costs $5 per seat"),
            ("a well-known", "Well-known method.", "a well-known method."),
            ("in the U.S.", "U.S. office", "in the U.S. office"),
        ] {
            assert_eq!(joined(&[(one, false), (two, true)]), whole);
        }
    }

    #[test]
    fn impossible_text_is_dropped() {
        assert_eq!(believable(" Yes. ", 6), "Yes.");
        assert_eq!(believable("...", 6), "");
        assert_eq!(believable("Thank you for watching and please subscribe to my channel", 6), "");
    }
}
