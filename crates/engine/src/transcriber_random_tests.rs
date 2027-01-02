//! Random talk and silence, and a decoder that is slow, behind or quick again:
//! whatever happens, all that was said is in a piece whose text is used.
//!
//! Every 32 ms of the sound is numbered, so that the pretend decoder can tell
//! which of it it was given.

use super::*;
use crate::native::VAD_WINDOW;
use crate::transcriber_tests::{hush, noise, speech};
use std::collections::BTreeSet;

const SECOND: usize = SAMPLE_RATE as usize;

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Remarks, pauses, a long stretch without a pause, and here and there loud
/// sound that the detector does not take for speech, as it does with words on a
/// bad line. Also returns where that is.
fn talk(dice: &mut Dice, speech: &[f32]) -> (Vec<f32>, BTreeSet<usize>) {
    let mut pcm = Vec::new();
    let mut missed = BTreeSet::new();
    for _ in 0..4 + dice.below(12) {
        match dice.below(10) {
            0..=3 => {
                let from = dice.below(speech.len() / 2);
                let length = SECOND / 5 + dice.below(speech.len() - from - SECOND / 5);
                let gain = [1.0, 0.5, 0.1][dice.below(3)];
                pcm.extend(speech[from..from + length].iter().map(|s| s * gain));
            }
            4 => (0..3 + dice.below(8)).for_each(|_| pcm.extend(&speech[SECOND..2 * SECOND])),
            5 | 6 => {
                // A breath first, often enough for a guess, then the bad line.
                pcm.extend(hush(SECOND / 10 + dice.below(SECOND / 2)));
                let start = pcm.len().div_ceil(VAD_WINDOW);
                pcm.extend(noise(SECOND / 8 + dice.below(SECOND), 0.3));
                missed.extend(start..pcm.len() / VAD_WINDOW);
            }
            _ => pcm.extend(hush(SECOND / 50 + dice.below(2 * SECOND))),
        }
    }
    for (number, window) in pcm.chunks_mut(VAD_WINDOW).enumerate() {
        if let [first, second, ..] = window {
            (*first, *second) = (1e-6 * (number + 1) as f32, 1e-6);
        }
    }
    (pcm, missed)
}

/// The windows in which the detector hears somebody speak.
fn voiced(pcm: &[f32]) -> BTreeSet<usize> {
    let mut gate = SpeechGate::new().unwrap();
    let mut pcm = pcm.to_vec();
    pcm.resize(pcm.len().next_multiple_of(VAD_WINDOW), 0.0);
    pcm.chunks(VAD_WINDOW).enumerate().filter(|(_, w)| gate.is_speech(w)).map(|(i, _)| i).collect()
}

/// The windows in the pieces whose text ends up in the transcript. `live`: as
/// from a microphone, with guesses; without it, the clip is decoded at once.
fn used(gate: &Transcriber, pcm: &[f32], max_seconds: f32, mut live: Option<&mut Dice>) -> BTreeSet<usize> {
    // No decoder thread: the jobs are answered here, when the dice say so.
    let (jobs, inbox) = channel();
    let pace = Arc::new(AtomicU64::new(0));
    let gates = Mutex::new(vec![lock(&gate.shared.gates).pop().unwrap()]);
    let shared = Arc::new(Shared { jobs, gates, max_seconds, pace: pace.clone() });
    let dictation = Transcriber { shared: shared.clone() }.begin(Hints::default());
    let mut given: Vec<Vec<usize>> = Vec::new();
    let mut waiting: Vec<Job> = Vec::new();
    let mut answer = |job: Job| {
        // As in `decode_all`: dropping a job answers it.
        if !job.answer.unwanted.load(Ordering::SeqCst) {
            let numbers = job.audio.chunks_exact(VAD_WINDOW).map(|w| (w[0] / w[1]).round() as usize - 1);
            given.push(numbers.collect());
            job.answer.set(Ok(Transcript { text: format!("j{}", given.len() - 1), ..Transcript::default() }));
        }
    };
    let mut at = 0;
    while at < pcm.len() {
        let size = live.as_mut().map_or(SECOND, |dice| 1 + dice.below(3_000));
        let block = &pcm[at..(at + size).min(pcm.len())];
        at += block.len();
        if let Some(dice) = live.as_mut().filter(|d| d.0 % 16 == 0) {
            // Nothing measured, quick, slow, hopeless.
            pace.store([0, 20_000, 300_000, 3_000_000][dice.below(4)], Ordering::Relaxed);
        }
        lock(&dictation.inner).take_in(block, live.is_some());
        waiting.extend(inbox.try_iter());
        if live.as_mut().is_none_or(|dice| dice.below(3) == 0) {
            waiting.drain(..).for_each(&mut answer);
        }
    }
    // The keys are let go, at any moment of what was going on.
    lock(&dictation.inner).close().unwrap();
    waiting.extend(inbox.try_iter());
    waiting.drain(..).for_each(&mut answer);
    let text = match dictation.finish() {
        Ok(transcript) => transcript.text,
        Err(error) => {
            assert_eq!(error.kind(), ErrorKind::NothingHeard);
            String::new()
        }
    };
    lock(&gate.shared.gates).push(lock(&shared.gates).pop().unwrap());
    text.split_whitespace().flat_map(|word| given[word[1..].parse::<usize>().unwrap()].clone()).collect()
}

struct Deaf;

impl Recognizer for Deaf {
    fn transcribe(&mut self, _: &[f32], _: &Hints) -> Result<Transcript> {
        Ok(Transcript::default())
    }
}

#[test]
fn all_that_was_said_is_in_a_piece_that_is_used() {
    let speech = speech();
    // Only lends its detector: loading one takes a moment.
    let gate = Transcriber::new(Box::new(Deaf)).unwrap();
    let runs = std::env::var("UTTERED_RUNS").ok().and_then(|n| n.parse().ok()).unwrap_or(60u64);
    let mut failed = Vec::new();
    for seed in 1..=runs {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let (pcm, missed) = talk(&mut dice, &speech);
        let max_seconds = 5.0 + dice.below(5) as f32;
        let said: BTreeSet<usize> = voiced(&pcm).union(&missed).copied().collect();
        // What is decoded when nobody guesses is what there is to decode.
        let whole = used(&gate, &pcm, max_seconds, None);
        let live = used(&gate, &pcm, max_seconds, Some(&mut dice));
        let lost: Vec<usize> = said.intersection(&whole).filter(|w| !live.contains(w)).copied().collect();
        // Nothing that was heard may go. Of the loud sound that was not, a
        // click's worth at the end may: four windows, 128 ms, would be a word.
        let a_word = lost.windows(4).any(|w| w[3] - w[0] == 3);
        if a_word || lost.iter().any(|w| !missed.contains(w)) {
            let bad_line = lost.iter().filter(|w| missed.contains(w)).count();
            failed.push(format!("seed {seed}: {} windows lost, {bad_line} of them loud but unheard: {lost:?}", lost.len()));
        }
    }
    assert!(failed.is_empty(), "{} of {runs} runs:\n{}", failed.len(), failed.join("\n"));
}
