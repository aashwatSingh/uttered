//! From a piece of a track to sentences with times.

use super::pieces::Piece;
use super::wavfile::{to_ms, WavFile};
use crate::recognizer::{load_with, LoadOptions, Recognizer, Word};
use crate::{gate, gives_word_times, EngineError, ErrorKind, Hints, InstalledModel, Result};

/// Who is heard on a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// The microphone.
    You,
    /// What the computer plays.
    Them,
}

/// One sentence, or as much of it as was said before a long pause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpokenLine {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub words: Vec<Word>,
}

/// A pause this long ends a line, whatever the recogniser makes of it.
const PAUSE_MS: u64 = 1_500;
/// The same word heard from both sides of a cut differs by less than this.
const SAME_WORD_MS: u64 = 350;

/// The meeting's own copy of the speech model, with one thread. It lives on the
/// thread that recognises, which should call [`lowest_priority`] first.
pub struct LineMaker {
    recognizer: Box<dyn Recognizer>,
    /// The last word of each side: you, them.
    last: [Option<Word>; 2],
}

impl LineMaker {
    /// Loads the model. Blocks for a second or two. Its large files are shared
    /// with the copy that dictation uses.
    pub fn load(model: &InstalledModel) -> Result<Self> {
        if !gives_word_times(&model.id) {
            return Err(EngineError::new(
                ErrorKind::ModelMissing,
                "Recording a meeting needs one of the Parakeet speech models.",
            )
            .with_detail(&model.id));
        }
        let options = LoadOptions { threads: Some(1), ..LoadOptions::default() };
        Ok(Self::new(load_with(model, &options)?))
    }

    /// With any recogniser that has [`Recognizer::transcribe_timed`].
    pub fn new(recognizer: Box<dyn Recognizer>) -> Self {
        Self { recognizer, last: [None, None] }
    }

    /// Forgets the meeting so far and keeps the model. For another meeting, and
    /// when going on somewhere else in the same one.
    pub fn start_over(&mut self) {
        self.last = [None, None];
    }

    /// Recognises a piece. `wav` is the file of its track. Blocks for about a
    /// fifth of its length. Pieces of one side have to come in order; after an
    /// error the same one can be tried again.
    ///
    /// Takes no lock that another thread may wait for: a thread of the lowest
    /// priority can stand still for seconds in the middle of this.
    pub fn lines(&mut self, side: Side, wav: &mut WavFile, piece: &Piece, hints: &Hints) -> Result<Vec<SpokenLine>> {
        let mut audio = Vec::new();
        // Where each span begins in `audio`.
        let mut starts = Vec::new();
        for (from, to) in &piece.spans {
            starts.push(audio.len() as u64);
            audio.extend(wav.samples(*from..*to)?);
        }
        // The sound may be gone: the person deleted it, or it was a dictation.
        if audio.iter().all(|s| *s == 0.0) {
            return Ok(Vec::new());
        }
        gate::normalise(&mut audio);
        let mut words = self.recognizer.transcribe_timed(&audio, hints)?;
        // A model that writes far more than can be said is making it up.
        if words.len() > 6 + (piece.speech_seconds * 9.0) as usize {
            return Ok(Vec::new());
        }
        for word in &mut words {
            word.at_ms = in_recording(word.at_ms, &piece.spans, &starts);
            word.end_ms = in_recording(word.end_ms, &piece.spans, &starts).max(word.at_ms);
        }
        self.keep_own(side, piece, &mut words);
        if let Some(word) = words.last() {
            self.last[side as usize] = Some(word.clone());
        }
        Ok(sentences(words))
    }

    /// Leaves out the words that belong to the piece before or after.
    fn keep_own(&self, side: Side, piece: &Piece, words: &mut Vec<Word>) {
        // Near the cut the two pieces may disagree on which side a word is. Take
        // it twice rather than not at all, and then drop the second.
        let slack = SAME_WORD_MS / 3;
        if let Some(cut) = piece.cut.0 {
            words.retain(|w| w.at_ms + slack >= to_ms(cut));
            let bare = |w: &Word| w.text.to_lowercase().replace(|c: char| !c.is_alphanumeric(), "");
            let twice = |w: &Word| {
                self.last[side as usize]
                    .as_ref()
                    .is_some_and(|l| l.at_ms.abs_diff(w.at_ms) < SAME_WORD_MS && bare(l) == bare(w))
            };
            if words.first().is_some_and(twice) {
                words.remove(0);
            }
        }
        if let Some(cut) = piece.cut.1 {
            words.retain(|w| w.at_ms < to_ms(cut) + slack);
        }
    }
}

/// A time in the sound that the recogniser got, as a time in the recording.
fn in_recording(ms: u64, spans: &[(u64, u64)], starts: &[u64]) -> u64 {
    let at = super::wavfile::to_samples(ms);
    let i = starts.partition_point(|start| *start <= at).saturating_sub(1);
    match spans.get(i) {
        Some((from, to)) => to_ms((from + at - starts[i]).min(*to)),
        None => ms,
    }
}

fn sentences(words: Vec<Word>) -> Vec<SpokenLine> {
    let mut lines: Vec<SpokenLine> = Vec::new();
    let mut open = false;
    for word in words {
        let goes_on = open && lines.last().is_some_and(|l| word.at_ms < l.end_ms + PAUSE_MS);
        // "3.5" and "e.g." go on; a name like "Yahoo!" does not, which is fine.
        open = !word.text.ends_with(['.', '?', '!', '\u{3002}', '\u{ff1f}', '\u{ff01}']);
        match lines.last_mut().filter(|_| goes_on) {
            Some(line) => {
                line.text.push(' ');
                line.text.push_str(&word.text);
                line.end_ms = line.end_ms.max(word.end_ms);
                line.words.push(word);
            }
            None => lines.push(SpokenLine {
                start_ms: word.at_ms,
                end_ms: word.end_ms,
                text: word.text.clone(),
                words: vec![word],
            }),
        }
    }
    lines.retain(|l| l.text.chars().any(char::is_alphanumeric));
    lines
}

/// Lets the calling thread run only when nobody else wants the processor, so
/// that dictation never waits for a meeting. The model of a [`LineMaker`] does
/// all its work on the thread that calls it.
pub fn lowest_priority() {
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_IDLE};
        // SAFETY: the handle stands for this thread and needs no closing. When it
        // fails, the thread just keeps its priority.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_IDLE) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting::cut_recording;
    use crate::meeting::wavfile::{silence_recording, TrackWriter};
    use crate::transcriber_tests::{hush, speech};
    use crate::{Transcript, SAMPLE_RATE};

    const S: usize = SAMPLE_RATE as usize;

    /// Hears a word every half second of what it is given.
    struct Pretend(Vec<&'static str>);

    impl Recognizer for Pretend {
        fn transcribe(&mut self, _: &[f32], _: &Hints) -> Result<Transcript> {
            Ok(Transcript::default())
        }
        fn transcribe_timed(&mut self, pcm: &[f32], _: &Hints) -> Result<Vec<Word>> {
            let count = pcm.len() / (S / 2);
            Ok((0..count as u64)
                .map(|i| Word {
                    text: self.0[i as usize % self.0.len()].into(),
                    at_ms: i * 500,
                    end_ms: i * 500 + 400,
                })
                .collect())
        }
    }

    fn recorded(pcm: &[f32]) -> (tempfile::TempDir, std::path::PathBuf, Vec<Piece>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("them.wav");
        let mut writer = TrackWriter::create(&path).unwrap();
        writer.write(pcm).unwrap();
        writer.sync().unwrap();
        let mut pieces = Vec::new();
        cut_recording(&path, 0, 20.0, &mut |p| pieces.push(p)).unwrap();
        (dir, path, pieces)
    }

    #[test]
    fn words_get_their_time_in_the_recording() {
        let pcm = [hush(10 * S), speech(), hush(5 * S)].concat();
        let (_dir, path, pieces) = recorded(&pcm);
        let mut wav = WavFile::open(&path).unwrap();
        let mut maker = LineMaker::new(Box::new(Pretend(vec!["one", "two.", "three"])));
        let lines = maker.lines(Side::Them, &mut wav, &pieces[0], &Hints::default()).unwrap();
        assert_eq!((lines[0].text.as_str(), lines[1].text.as_str()), ("one two.", "three one two."));
        let start = pieces[0].from_ms;
        assert!((9_500..10_500).contains(&start));
        assert_eq!((lines[0].start_ms, lines[0].end_ms), (start, start + 900));
        assert_eq!((lines[1].start_ms, lines[1].words[2].at_ms), (start + 1_000, start + 2_000));
    }

    #[test]
    fn a_long_pause_inside_a_piece_is_counted() {
        // Three spans, with 2 s and 1 s of nothing between them.
        let spans = [(16_000, 32_000), (64_000, 72_000), (88_000, 96_000)];
        let starts = [0, 16_000, 24_000];
        let at = |ms| in_recording(ms, &spans, &starts);
        assert_eq!((at(0), at(999), at(1_000), at(1_499)), (1_000, 1_999, 4_000, 4_499));
        assert_eq!((at(1_500), at(1_999), at(5_000)), (5_500, 5_999, 6_000));
        assert_eq!(in_recording(70, &[], &[]), 70);
    }

    #[test]
    fn a_line_ends_at_a_full_stop_or_a_long_pause() {
        let word = |text: &str, at_ms| Word { text: text.into(), at_ms, end_ms: at_ms + 300 };
        let lines = sentences(vec![
            word("It", 0),
            word("costs", 400),
            word("3.5", 800),
            word("million.", 1_200),
            word("Right?", 1_500),
            word("So", 2_000),
            word("we", 4_000),
            word("wait", 4_300),
            word("...", 9_000),
        ]);
        let text: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(text, ["It costs 3.5 million.", "Right?", "So", "we wait"]);
        assert_eq!((lines[0].start_ms, lines[0].end_ms, lines[3].end_ms), (0, 1_500, 4_600));
    }

    #[test]
    fn a_word_on_a_cut_comes_once() {
        let word = |text: &str, at_ms| Word { text: text.into(), at_ms, end_ms: at_ms + 200 };
        let piece = |before, after| Piece {
            from_ms: 0,
            to_ms: 0,
            spans: vec![],
            speech_seconds: 5.0,
            cut: (before, after),
        };
        // The cut is at 10 s, in samples.
        let cut = Some(160_000);
        let mut maker = LineMaker::new(Box::new(Pretend(vec![])));
        for (ends, begins) in [(9_950, 10_050), (10_080, 9_930), (9_990, 9_990)] {
            let mut before = vec![word("on", 9_000), word("Tuesday", ends), word("after", 10_500)];
            maker.start_over();
            maker.keep_own(Side::You, &piece(None, cut), &mut before);
            maker.last[0] = before.last().cloned();
            let mut after = vec![word("on", 9_050), word("tuesday,", begins), word("afternoon", 10_480)];
            maker.keep_own(Side::You, &piece(cut, None), &mut after);
            let all: Vec<&str> = before.iter().chain(&after).map(|w| w.text.as_str()).collect();
            assert_eq!(all, ["on", "Tuesday", "afternoon"]);
        }
        // Said twice for real, in one piece or at a pause: both stay.
        let mut twice = vec![word("no", 9_000), word("no", 9_200)];
        maker.keep_own(Side::You, &piece(None, None), &mut twice);
        assert_eq!(twice.len(), 2);
    }

    #[test]
    fn deleted_sound_and_nonsense_give_no_lines() {
        let pcm = [speech(), hush(5 * S)].concat();
        let (_dir, path, pieces) = recorded(&pcm);
        let mut wav = WavFile::open(&path).unwrap();
        // A model that writes forty words in three seconds.
        struct Babble;
        impl Recognizer for Babble {
            fn transcribe(&mut self, _: &[f32], _: &Hints) -> Result<Transcript> {
                Ok(Transcript::default())
            }
            fn transcribe_timed(&mut self, _: &[f32], _: &Hints) -> Result<Vec<Word>> {
                Ok(vec![Word { text: "blah".into(), at_ms: 0, end_ms: 1 }; 40])
            }
        }
        let none = LineMaker::new(Box::new(Babble)).lines(Side::You, &mut wav, &pieces[0], &Hints::default());
        assert!(none.unwrap().is_empty());
        silence_recording(&path, 0, 60_000).unwrap();
        let mut maker = LineMaker::new(Box::new(Pretend(vec!["ghost"])));
        assert!(maker.lines(Side::You, &mut wav, &pieces[0], &Hints::default()).unwrap().is_empty());
        crate::meeting::cut_off_recording(&path, 0).unwrap();
        assert!(maker.lines(Side::You, &mut wav, &pieces[0], &Hints::default()).unwrap().is_empty());
    }

    #[test]
    fn a_whisper_model_is_refused_with_words_for_a_person() {
        let model = InstalledModel { id: "whisper-turbo".into(), dir: "/nowhere".into() };
        let error = LineMaker::load(&model).err().unwrap();
        assert_eq!(error.kind(), ErrorKind::ModelMissing);
        assert!(error.message().contains("Parakeet"));
    }
}
