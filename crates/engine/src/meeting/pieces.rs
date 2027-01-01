//! Cuts a track at its pauses into pieces for the recogniser.

use super::wavfile::{to_ms, to_samples, WavFile};
use crate::gate::{self, Chunker, SpeechGate, Step};
use crate::{Result, SAMPLE_RATE};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// A stretch with speech in it: where it is in the recording, and no sound. A
/// queue of these stays small however long recognition takes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub from_ms: u64,
    /// Everything said before this moment is in this piece or in an earlier one.
    pub to_ms: u64,
    /// What to read, in samples. Long pauses are left out.
    pub(super) spans: Vec<(u64, u64)>,
    pub(super) speech_seconds: f32,
    /// Words that begin before the first or after the second of these belong to
    /// the piece before or after this one. Set where the cut went through
    /// running speech.
    pub(super) cut: (Option<u64>, Option<u64>),
}

/// Words on both sides of a cut through running speech are heard twice, so that
/// none is heard only in part.
const SHARED: u64 = SAMPLE_RATE as u64 * 8 / 10;

/// A piece goes on for so long after the last word in it.
const AFTERWARDS_MS: u64 = 300;

/// Cuts sound as it comes.
pub(super) struct Cutter {
    /// `None` only between two pieces of sound.
    chunker: Option<Chunker>,
    /// Where the chunker's sound begins in the recording.
    origin: u64,
    /// How much sound there was.
    until: u64,
    longest: f32,
    last_speech: Option<u64>,
}

impl Cutter {
    /// Sound begins at sample `origin` of the recording.
    pub fn new(longest: f32, origin: u64) -> Result<Self> {
        let chunker = Some(Chunker::new(SpeechGate::new()?, longest));
        Ok(Self { chunker, origin, until: origin, longest, last_speech: None })
    }

    pub fn push(&mut self, pcm: &[f32], out: &mut Vec<Piece>) {
        self.until += pcm.len() as u64;
        let (origin, until) = (self.origin, self.until);
        let Some(chunker) = &mut self.chunker else { return };
        chunker.push(pcm, |step| {
            if let Step::Cut { piece: Some(piece), .. } = step {
                out.push(Piece::new(piece, origin, until));
            }
        });
        if let Some(at) = chunker.last_speech() {
            self.last_speech = Some(origin + at);
        }
    }

    /// Hands out what is left. Sound goes on at the same place afterwards.
    pub fn flush(&mut self, out: &mut Vec<Piece>) {
        let Some(mut chunker) = self.chunker.take() else { return };
        if let Some(piece) = chunker.finish() {
            out.push(Piece::new(piece, self.origin, self.until));
        }
        self.origin = self.until;
        self.chunker = Some(Chunker::new(chunker.into_gate(), self.longest));
    }

    pub fn is_talking(&self) -> bool {
        self.chunker.as_ref().is_some_and(Chunker::is_talking)
    }

    /// End of the last speech, in samples of the recording.
    pub fn last_speech(&self) -> Option<u64> {
        self.last_speech
    }

    /// Everything said before this sample has been handed out.
    pub fn settled(&self) -> u64 {
        self.origin + self.chunker.as_ref().map_or(0, Chunker::settled)
    }
}

impl Piece {
    /// `until`: no sound after this was ever there. The last piece is filled up
    /// with silence.
    fn new(piece: gate::Piece, origin: u64, until: u64) -> Self {
        let spans: Vec<(u64, u64)> = piece
            .spans
            .iter()
            .map(|s| (origin + s.start, (origin + s.end).min(until)))
            .filter(|(from, to)| from < to)
            .collect();
        let cut = (piece.cut.0.map(|at| origin + at), piece.cut.1.map(|at| origin + at));
        let from = cut.0.unwrap_or_else(|| spans.first().map_or(origin, |s| s.0));
        let to = cut.1.unwrap_or_else(|| spans.last().map_or(origin, |s| s.1));
        Self { from_ms: to_ms(from), to_ms: to_ms(to), spans, speech_seconds: piece.speech_seconds, cut }
    }
}

/// Cuts a recording that is on disk already, from a moment on: after a crash, or
/// when the speech model was not there in time. Give it the `to_ms` of the last
/// piece that is done, and no word comes twice or is left out.
pub fn cut_recording(
    path: impl AsRef<Path>,
    from_ms: u64,
    longest_piece: f32,
    each: &mut dyn FnMut(Piece),
) -> Result<()> {
    let mut file = WavFile::open(path)?;
    let from = to_samples(from_ms);
    // A word may have been under way at that moment.
    let mut at = from.saturating_sub(SHARED);
    let mut cutter = Cutter::new(longest_piece, at)?;
    if let Some(chunker) = cutter.chunker.as_mut().filter(|_| from > 0) {
        chunker.begin_after(from - at);
    }
    let mut pieces = Vec::new();
    loop {
        let pcm = file.samples(at..at + u64::from(SAMPLE_RATE) * 10)?;
        if pcm.is_empty() {
            cutter.flush(&mut pieces);
        } else {
            cutter.push(&pcm, &mut pieces);
        }
        // The end of what was said before is heard again. It was done already.
        pieces.drain(..).filter(|p| p.to_ms > from_ms + AFTERWARDS_MS).for_each(&mut *each);
        if pcm.is_empty() {
            return Ok(());
        }
        at += pcm.len() as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting::wavfile::TrackWriter;
    use crate::transcriber_tests::{hush, speech};

    const S: usize = SAMPLE_RATE as usize;

    fn cut(pcm: &[f32], from_ms: u64) -> Vec<Piece> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("you.wav");
        let mut writer = TrackWriter::create(&path).unwrap();
        writer.write(pcm).unwrap();
        writer.sync().unwrap();
        let mut pieces = Vec::new();
        cut_recording(&path, from_ms, 20.0, &mut |p| pieces.push(p)).unwrap();
        pieces
    }

    /// Ten seconds of quiet, three of speech, ten of quiet, three of speech.
    fn two_remarks() -> Vec<f32> {
        [hush(10 * S), speech(), hush(10 * S), speech(), hush(S)].concat()
    }

    #[test]
    fn a_piece_knows_where_it_was_said() {
        let pcm = two_remarks();
        let pieces = cut(&pcm, 0);
        assert_eq!(pieces.len(), 2, "{pieces:?}");
        let second = (10 * S + speech().len() + 10 * S) as u64 * 1_000 / S as u64;
        for (piece, start) in pieces.iter().zip([10_000, second]) {
            assert!((start - 500..start + 500).contains(&piece.from_ms), "{piece:?}");
            let length = piece.to_ms - piece.from_ms;
            assert!((2_000..4_500).contains(&length), "{piece:?}");
            assert_eq!(piece.cut, (None, None));
        }
    }

    #[test]
    fn live_and_later_give_the_same_pieces() {
        let pcm = two_remarks();
        let mut live = Vec::new();
        let mut cutter = Cutter::new(20.0, 0).unwrap();
        for part in pcm.chunks(320) {
            cutter.push(part, &mut live);
        }
        cutter.flush(&mut live);
        assert_eq!(live, cut(&pcm, 0));
        // And going on after the first one gives exactly the second.
        let rest = cut(&pcm, live[0].to_ms);
        assert_eq!(rest.len(), 1);
        assert!(rest[0].from_ms.abs_diff(live[1].from_ms) < 100, "{rest:?} {live:?}");
    }

    #[test]
    fn running_speech_is_cut_with_both_sides_shared() {
        // Half a minute without a pause worth the name.
        let words = speech();
        let words = &words[S / 2..words.len() - S / 2];
        let pcm: Vec<f32> = words.iter().copied().cycle().take(45 * S).collect();
        let pieces = cut(&pcm, 0);
        assert!(pieces.len() >= 3, "{pieces:?}");
        for pair in pieces.windows(2) {
            assert!(pair[0].to_ms <= pair[1].from_ms, "{pair:?}");
            if let Some(at) = pair[0].cut.1 {
                assert_eq!(pair[1].cut.0, Some(at));
                assert_eq!((pair[0].to_ms, pair[1].from_ms), (to_ms(at), to_ms(at)));
                assert!(pair[0].spans.last().unwrap().1 > at && pair[1].spans[0].0 < at, "{pair:?}");
            }
        }
        // Going on in the middle of it: the sound before is there for the word
        // that is under way, but its words are not.
        let rest = cut(&pcm, 12_345);
        assert_eq!((rest[0].from_ms, rest[0].cut.0), (12_345, Some(to_samples(12_345))));
        assert!(rest[0].spans[0].0 < to_samples(12_345));
    }

    #[test]
    fn a_flush_in_the_middle_keeps_the_places_right() {
        let pcm = two_remarks();
        let mut cutter = Cutter::new(20.0, 1_000).unwrap();
        let mut pieces = Vec::new();
        cutter.push(&pcm[..12 * S + 77], &mut pieces);
        assert!(pieces.is_empty() && cutter.is_talking());
        // In the middle of a remark, all before it is settled and no more.
        let settled = cutter.settled();
        cutter.flush(&mut pieces);
        assert_eq!(pieces.len(), 1);
        assert!((9 * S as u64..=pieces[0].spans[0].0).contains(&settled), "{settled} {pieces:?}");
        assert!(!cutter.is_talking());
        assert_eq!(cutter.settled(), 1_000 + 12 * S as u64 + 77);
        cutter.push(&pcm[12 * S + 77..], &mut pieces);
        cutter.flush(&mut pieces);
        let whole = cut(&pcm, 0);
        let moved = to_ms(1_000);
        assert!(pieces.last().unwrap().from_ms.abs_diff(whole[1].from_ms + moved) < 100);
    }

    #[test]
    fn a_piece_survives_the_database() {
        let pieces = cut(&two_remarks(), 0);
        let text = serde_json::to_string(&pieces).unwrap();
        assert_eq!(serde_json::from_str::<Vec<Piece>>(&text).unwrap(), pieces);
        assert!(text.len() < 400, "a piece has no sound in it");
    }
}
