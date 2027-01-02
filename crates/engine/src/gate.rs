//! Finds the speech in a recording and cuts it into pieces for the recogniser.
//!
//! Recognisers make up text when they hear silence or noise, and they lose
//! words in clips much longer than 20 seconds. So only speech goes in, cut at
//! pauses.

use crate::files::Temporary;
use crate::native::{NativeVad, VAD_WINDOW};
use crate::{EngineError, ErrorKind, Result, SAMPLE_RATE};
use std::ops::Range;

/// Silero VAD v5, MIT licence, from the sherpa-onnx model releases.
static VAD_MODEL: &[u8] = include_bytes!("../assets/silero_vad.onnx");

/// Low, because a lost word is worse than a stray noise. Fans, typing, doors
/// and a noisy room still stay below it.
const THRESHOLD: f32 = 0.25;
/// Loudness that quiet voices are lifted to before detection.
const TARGET_RMS: f32 = 0.08;
/// The most a quiet voice is lifted: 32 dB covers whispering at arm's length.
const MAX_GAIN: f32 = 40.0;
/// Peak below which there cannot be speech, about -75 dB.
const DEAD: f32 = 6.0 / 32_768.0;
/// The loudness estimate halves in about 7 seconds of quiet.
const LOUDNESS_DECAY: f32 = 0.997;

/// Windows of 32 ms.
const fn windows(ms: usize) -> usize {
    ms * SAMPLE_RATE as usize / 1000 / VAD_WINDOW
}

/// Kept around speech, because detection starts late and ends early.
const PAD_BEFORE: usize = windows(300);
const PAD_AFTER: usize = windows(300);
/// Pauses up to this stay as they are. Longer ones are shortened to the pads.
const KEEP_GAP: usize = windows(700);
/// Sound this loud compared to the voice stays in, even when the detector does
/// not take it for speech: -16 dB. It misses words on bad lines.
const KEEP_LOUDNESS: f32 = 0.16;
/// Speech shorter than this is a click or a cough.
const MIN_SPEECH: usize = windows(130);

/// A stretch of speech, in samples from the start of the clip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechSpan {
    pub range: Range<usize>,
}

/// Tells speech from silence and noise. Quiet and whispered speech passes.
pub struct SpeechGate {
    vad: NativeVad,
    loudness: f32,
    scratch: Vec<f32>,
}

impl SpeechGate {
    /// Loads the detector. Takes about 20 ms.
    pub fn new() -> Result<Self> {
        // The library only loads from a file.
        let file = Temporary::new("vad.onnx", VAD_MODEL).map_err(|e| {
            EngineError::new(ErrorKind::Io, "Uttered cannot write to the folder for temporary files.")
                .with_detail(e)
        })?;
        let vad = NativeVad::load(file.path(), THRESHOLD);
        Ok(Self { vad: vad?, loudness: 0.0, scratch: Vec::with_capacity(VAD_WINDOW) })
    }

    /// Forgets the last clip.
    pub(crate) fn reset(&mut self) {
        self.vad.reset();
        self.loudness = 0.0;
    }

    /// Judges the next 32 ms.
    pub(crate) fn is_speech(&mut self, window: &[f32]) -> bool {
        let rms = rms(window);
        // Up at once, down slowly, so that pauses are not blown up to speech level.
        self.loudness = (self.loudness * LOUDNESS_DECAY).max(rms);
        let gain = (TARGET_RMS / self.loudness.max(1e-6)).clamp(0.5, MAX_GAIN);
        self.scratch.clear();
        self.scratch.extend(window.iter().map(|s| (s * gain).clamp(-1.0, 1.0)));
        // The detector keeps state, so it has to see dead windows too.
        let speech = self.vad.is_speech(&self.scratch);
        speech && peak(window) > DEAD
    }

    /// Finds the speech in a whole clip. An empty list means there is none.
    pub fn spans(&mut self, pcm16k: &[f32]) -> Vec<SpeechSpan> {
        self.reset();
        let windows = pcm16k.chunks_exact(VAD_WINDOW);
        let voiced: Vec<bool> = windows.clone().map(|window| self.is_speech(window)).collect();
        let loudness: Vec<f32> = windows.map(rms).collect();
        spans_of(&voiced, &loudness)
            .into_iter()
            .map(|r| SpeechSpan {
                range: r.start * VAD_WINDOW..(r.end * VAD_WINDOW).min(pcm16k.len()),
            })
            .collect()
    }
}

pub(crate) fn rms(pcm: &[f32]) -> f32 {
    (pcm.iter().map(|s| s * s).sum::<f32>() / pcm.len().max(1) as f32).sqrt()
}

pub(crate) fn peak(pcm: &[f32]) -> f32 {
    pcm.iter().fold(0.0, |peak, s| peak.max(s.abs()))
}

/// Turns window verdicts into padded, merged stretches worth hearing. Empty when
/// there is too little speech to be a word.
fn spans_of(voiced: &[bool], loudness: &[f32]) -> Vec<Range<usize>> {
    let mut voices = voices(voiced, loudness);
    if voices.len() < MIN_SPEECH {
        return Vec::new();
    }
    let floor = keep_floor(&mut voices);

    let mut spans: Vec<Range<usize>> = Vec::new();
    for (i, _) in voiced.iter().zip(loudness).enumerate().filter(|(_, (v, l))| **v || **l > floor) {
        match spans.last_mut() {
            Some(last) if i - last.end <= KEEP_GAP => last.end = i + 1,
            _ => spans.push(i..i + 1),
        }
    }
    for span in &mut spans {
        span.start = span.start.saturating_sub(PAD_BEFORE);
        span.end = (span.end + PAD_AFTER).min(voiced.len());
    }
    spans
}

/// The loudness of the windows with speech in them.
fn voices(voiced: &[bool], loudness: &[f32]) -> Vec<f32> {
    voiced.iter().zip(loudness).filter(|(v, _)| **v).map(|(_, l)| *l).collect()
}

/// Sound louder than this stays in, whatever the detector says.
fn keep_floor(voices: &mut [f32]) -> f32 {
    upper_level(voices) * KEEP_LOUDNESS
}

/// The loudness that the louder tenth of the windows reaches.
fn upper_level(levels: &mut [f32]) -> f32 {
    levels.sort_by(f32::total_cmp);
    levels.get(levels.len() * 9 / 10).copied().unwrap_or(0.0)
}

/// A piece of the recording that is ready for the recogniser.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Piece {
    /// Speech only, with long pauses shortened and the loudness evened out.
    pub audio: Vec<f32>,
    /// Seconds in which somebody spoke.
    pub speech_seconds: f32,
    /// The cut went through running speech, so this piece repeats the end of
    /// the one before.
    pub overlaps_previous: bool,
    /// Where `audio` was in the recording, in samples, in order.
    pub spans: Vec<Range<u64>>,
    /// The cuts through running speech at its two ends. Sound on both sides of
    /// one is in both pieces.
    pub cut: (Option<u64>, Option<u64>),
}

/// What the chunker wants done after taking in audio.
#[derive(Debug, PartialEq)]
pub(crate) enum Step {
    /// This piece is final. `as_reported`: it says the same as the last `Pause`.
    Cut { piece: Option<Piece>, as_reported: bool },
    /// The person paused. If they are done, this is the last piece; if not, it
    /// will come again with more audio.
    Pause(Piece),
}

/// Splits a live recording into pieces at pauses.
///
/// The longer a piece gets, the shorter the pause that ends it. Cutting early
/// means less work is left when the key is released; cutting late gives the
/// recogniser more context.
pub(crate) struct Chunker {
    gate: SpeechGate,
    /// Audio of the current piece, and one verdict per full window of it.
    pcm: Vec<f32>,
    voiced: Vec<bool>,
    loudness: Vec<f32>,
    first: Option<usize>,
    last: usize,
    /// `last` when a pause was last reported.
    reported: Option<usize>,
    overlaps_previous: bool,
    longest: usize,
    /// Windows that are gone: where `pcm` begins in the recording.
    dropped: usize,
    /// The cut that began this piece, if it went through running speech.
    cut_before: Option<u64>,
}

/// A pause this long is reported: the person may be done.
const PAUSE: usize = windows(200);
/// Speech between two reports, so that slow talkers do not keep the computer busy.
const REPORT_EVERY: usize = windows(500);
/// Kept on both sides of a cut through running speech.
const OVERLAP: usize = windows(800);
/// Quiet before the first word that is worth keeping.
const LEAD: usize = windows(1_000);

impl Chunker {
    /// `max_seconds` is the longest clip the model handles well.
    pub fn new(mut gate: SpeechGate, max_seconds: f32) -> Self {
        gate.reset();
        Self {
            gate,
            pcm: Vec::new(),
            voiced: Vec::new(),
            loudness: Vec::new(),
            first: None,
            last: 0,
            reported: None,
            overlaps_previous: false,
            longest: windows((max_seconds.clamp(5.0, 60.0) * 1000.0) as usize),
            dropped: 0,
            cut_before: None,
        }
    }

    /// Gives the detector back for the next recording.
    pub fn into_gate(self) -> SpeechGate {
        self.gate
    }

    /// Takes in audio and says what to do with it, in order.
    pub fn push(&mut self, pcm: &[f32], mut act: impl FnMut(Step)) {
        self.pcm.extend_from_slice(pcm);
        while self.pcm.len() >= (self.voiced.len() + 1) * VAD_WINDOW {
            let at = self.voiced.len();
            let window = &self.pcm[at * VAD_WINDOW..(at + 1) * VAD_WINDOW];
            let speech = self.gate.is_speech(window);
            self.voiced.push(speech);
            self.loudness.push(rms(window));
            if speech {
                self.first.get_or_insert(at);
                self.last = at;
            }
            if let Some(step) = self.next_step() {
                act(step);
            }
        }
    }

    fn next_step(&mut self) -> Option<Step> {
        let now = self.voiced.len();
        let Some(first) = self.first else {
            // Nothing said yet. Keep a little, in case a word starts softly.
            if now > 2 * LEAD {
                self.drop_front(now - LEAD);
            }
            return None;
        };
        let spoken = self.last + 1 - first;
        let quiet = now - 1 - self.last;

        let enough = match spoken {
            s if s >= self.longest * 2 / 3 => windows(260),
            s if s >= self.longest * 2 / 5 => windows(500),
            s if s >= self.longest / 4 => windows(800),
            // Even a short remark ends some time.
            _ => windows(1_600),
        };
        if quiet >= enough {
            // Half of the pause goes to each side.
            let as_reported = self.is_unchanged_since_pause();
            let piece = self.cut(self.last + 1 + quiet / 2, 0);
            return Some(Step::Cut { piece, as_reported });
        }
        if spoken >= self.longest {
            let (at, overlap) = self.best_cut();
            return Some(Step::Cut { piece: self.cut(at, overlap), as_reported: false });
        }
        if quiet == PAUSE && self.reported.is_none_or(|r| self.last >= r + REPORT_EVERY) {
            self.reported = Some(self.last);
            return self.piece(now).map(Step::Pause);
        }
        None
    }

    /// Where to cut running speech: the longest gap in the last third, or the
    /// quietest spot with some overlap when there is no gap at all.
    fn best_cut(&self) -> (usize, usize) {
        let from = self.voiced.len() - self.longest / 3;
        let (mut best, mut run) = (0..0, from..from);
        for at in from..=self.last {
            if self.voiced[at] {
                run = at + 1..at + 1;
            } else {
                run.end = at + 1;
                if run.len() > best.len() {
                    best = run.clone();
                }
            }
        }
        if best.len() >= 3 {
            return (best.start + best.len() / 2, 0);
        }
        let energy = |at: usize| self.loudness[at];
        // Leave room for the overlap on the right.
        let until = self.voiced.len().saturating_sub(OVERLAP).max(from + 1);
        let at = (from..until).min_by(|a, b| energy(*a).total_cmp(&energy(*b))).unwrap_or(from);
        (at, OVERLAP)
    }

    /// Ends the current piece at window `at` and starts the next one there.
    fn cut(&mut self, at: usize, overlap: usize) -> Option<Piece> {
        let mut piece = self.piece((at + overlap).min(self.voiced.len()));
        self.cut_before = (overlap > 0).then(|| self.place(at));
        if let Some(piece) = &mut piece {
            piece.cut.1 = self.cut_before;
        }
        self.drop_front(at.saturating_sub(overlap));
        self.overlaps_previous = overlap > 0;
        piece
    }

    /// Where a window of this piece begins in the recording, in samples.
    fn place(&self, window: usize) -> u64 {
        ((self.dropped + window) * VAD_WINDOW) as u64
    }

    /// The sound before this sample is only there to help with the first word.
    pub fn begin_after(&mut self, sample: u64) {
        self.cut_before = Some(sample);
        self.overlaps_previous = true;
    }

    /// Somebody spoke a moment ago.
    pub fn is_talking(&self) -> bool {
        self.first.is_some() && self.voiced.len() - self.last <= PAUSE
    }

    /// The end of the last speech in the open piece, in samples.
    pub fn last_speech(&self) -> Option<u64> {
        self.first.map(|_| self.place(self.last + 1))
    }

    /// Everything that was said before this sample has been handed out.
    pub fn settled(&self) -> u64 {
        // Speech is noticed a little after it began, and loud sound just before
        // it counts too. No piece begins longer before than this.
        self.place(self.first.unwrap_or(self.voiced.len()).saturating_sub(LEAD))
    }

    fn drop_front(&mut self, count: usize) {
        self.dropped += count;
        self.pcm.drain(..count * VAD_WINDOW);
        self.voiced.drain(..count);
        self.loudness.drain(..count);
        self.first = self.voiced.iter().position(|v| *v);
        self.last = self.voiced.iter().rposition(|v| *v).unwrap_or(0);
        self.reported = None;
    }

    /// Everything said so far in this piece, up to window `end`.
    fn piece(&self, end: usize) -> Option<Piece> {
        let voiced = &self.voiced[..end];
        let spans = spans_of(voiced, &self.loudness[..end]);
        if spans.is_empty() {
            return None;
        }
        let mut audio = Vec::with_capacity(spans.iter().map(|r| r.len() * VAD_WINDOW).sum());
        let places = spans.iter().map(|r| self.place(r.start)..self.place(r.end)).collect();
        for span in spans {
            audio.extend_from_slice(&self.pcm[span.start * VAD_WINDOW..span.end * VAD_WINDOW]);
        }
        normalise(&mut audio);
        let count = voiced.iter().filter(|v| **v).count();
        Some(Piece {
            audio,
            speech_seconds: (count * VAD_WINDOW) as f32 / SAMPLE_RATE as f32,
            overlaps_previous: self.overlaps_previous,
            spans: places,
            cut: (self.cut_before, None),
        })
    }

    /// The last piece. `None` when nothing was said since the last cut.
    pub fn finish(&mut self) -> Option<Piece> {
        // Fill the last window with silence, so that no sample is left out.
        let missing = (VAD_WINDOW - self.pcm.len() % VAD_WINDOW) % VAD_WINDOW;
        if missing > 0 {
            let filled = self.pcm.len() + missing;
            self.pcm.resize(filled, 0.0);
            let at = self.voiced.len();
            let window = &self.pcm[at * VAD_WINDOW..];
            let speech = self.gate.is_speech(window);
            self.voiced.push(speech);
            self.loudness.push(rms(window));
        }
        self.piece(self.voiced.len())
    }

    /// True when nothing was said after the last reported pause, so its text
    /// is still right.
    pub fn is_unchanged_since_pause(&self) -> bool {
        if self.first.is_none() || self.reported != Some(self.last) {
            return false;
        }
        // The report was made when the pause was `PAUSE` long and held nothing
        // after that. The detector misses words on bad lines, so sound loud
        // enough to be kept counts too, unless it is as short as a click.
        let since = (self.last + 1 + PAUSE).min(self.voiced.len());
        let floor = keep_floor(&mut voices(&self.voiced, &self.loudness));
        self.loudness[since..].iter().filter(|l| **l > floor).count() < MIN_SPEECH
    }
}

/// Lifts quiet speech and lowers loud speech to an even level.
///
/// The level is that of the louder parts, so pauses do not count.
pub(crate) fn normalise(pcm: &mut [f32]) {
    let loud = upper_level(&mut pcm.chunks(VAD_WINDOW).map(rms).collect::<Vec<_>>());
    if loud < 1e-6 {
        return;
    }
    let gain = (0.12 / loud).min(0.95 / peak(pcm).max(1e-6));
    for sample in pcm {
        *sample *= gain;
    }
}
