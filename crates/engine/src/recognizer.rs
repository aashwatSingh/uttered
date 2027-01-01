//! Loading and running a speech model.

use crate::catalogue::{self, Kind};
use crate::native::{utf8, Family, NativeModel, NativeRecognizer};
use crate::{system, EngineError, ErrorKind, InstalledModel, Result, SAMPLE_RATE};
use std::time::Instant;

/// Things the recogniser should know about the speaker.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hints {
    /// Names and jargon to listen for. Models that cannot use them ignore them.
    pub words: Vec<String>,
    /// BCP-47 code such as `en` or `de`, or `None` to detect it.
    pub language: Option<String>,
}

/// What the recogniser heard, before any clean-up.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Transcript {
    pub text: String,
    /// Language the model reports, when it does.
    pub language: Option<String>,
    /// Length of the audio.
    pub audio_ms: u64,
    /// Time spent in the recogniser.
    pub decode_ms: u64,
}

/// A word and when it was said, in milliseconds from the start of the sound it
/// was found in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    /// With the punctuation that follows it.
    pub text: String,
    pub at_ms: u64,
    pub end_ms: u64,
}

/// A loaded speech model. Give it 16 kHz mono audio of up to about 20 seconds;
/// [`crate::Transcriber`] handles longer clips and silence.
pub trait Recognizer: Send {
    fn transcribe(&mut self, pcm16k: &[f32], hints: &Hints) -> Result<Transcript, EngineError>;

    /// The same words, each with its time. Not every model can tell, see
    /// [`gives_word_times`].
    fn transcribe_timed(&mut self, _pcm16k: &[f32], _hints: &Hints) -> Result<Vec<Word>, EngineError> {
        Err(no_times())
    }

    /// Longest clip in seconds this model handles well in one go.
    fn max_seconds(&self) -> f32 {
        20.0
    }
}

fn no_times() -> EngineError {
    EngineError::new(
        ErrorKind::ModelMissing,
        "This speech model cannot tell when words were said. Recording a meeting needs one of the Parakeet models.",
    )
}

/// Whether a model can tell when each word was said. The Whisper models cannot.
pub fn gives_word_times(model_id: &str) -> bool {
    catalogue::find(model_id).is_some_and(|m| matches!(m.kind, Kind::Parakeet { .. }))
}

/// Loads a model into memory. Blocks for one to a few seconds.
///
/// Fails with `ModelFailed` when files are damaged, but also for passing
/// reasons such as low memory. [`crate::ModelStore::check`] tells them apart.
pub fn load(model: &InstalledModel) -> Result<Box<dyn Recognizer>, EngineError> {
    load_with(model, &LoadOptions::default())
}

/// Settings for measurements. The defaults are right for the app.
#[derive(Debug, Clone, Default)]
pub struct LoadOptions {
    /// `None` picks by the number of processor cores.
    pub threads: Option<u32>,
    /// Listen for [`Hints::words`] with models that can. Slower.
    pub word_hints: bool,
}

pub fn load_with(
    model: &InstalledModel,
    options: &LoadOptions,
) -> Result<Box<dyn Recognizer>, EngineError> {
    if let Some(feature) = system::missing_cpu_feature() {
        return Err(EngineError::new(
            ErrorKind::ModelFailed,
            "This computer's processor is too old for speech recognition.",
        )
        .with_detail(format!("no {feature}")));
    }
    let spec = catalogue::find(&model.id).ok_or_else(|| {
        EngineError::new(ErrorKind::ModelMissing, "This speech model is no longer offered. Choose another one in settings.")
            .with_detail(&model.id)
    })?;
    let _opening = crate::store::Opening::begin(spec, &model.dir)?;

    let path = |name: &str| utf8(&model.dir.join(name));
    let (family, multilingual) = match spec.kind {
        Kind::Parakeet { hotwords } => (
            Family::Transducer {
                encoder: path("encoder.int8.onnx")?,
                decoder: path("decoder.int8.onnx")?,
                joiner: path("joiner.int8.onnx")?,
                tokens: path("tokens.txt")?,
                vocab: hotwords.then(|| path("bpe.vocab")).transpose()?,
            },
            false,
        ),
        Kind::Whisper { prefix, multilingual } => (
            Family::Whisper {
                encoder: path(&format!("{prefix}-encoder.int8.onnx"))?,
                decoder: path(&format!("{prefix}-decoder.int8.onnx"))?,
                tokens: path(&format!("{prefix}-tokens.txt"))?,
                language: if multilingual { String::new() } else { "en".into() },
            },
            multilingual,
        ),
        // Not in the list that `find` looks in.
        Kind::Writer => return Err(EngineError::new(ErrorKind::ModelFailed, "This model cannot recognise speech.")),
    };
    let native = NativeRecognizer::load(&NativeModel {
        family,
        threads: options.threads.map_or_else(system::decode_threads, |n| n.max(1) as i32),
        hotwords: options.word_hints,
        hotword_score: 1.5,
    })?;
    Ok(Box::new(Loaded {
        native,
        languages: if multilingual { spec.languages } else { &[] },
        max_seconds: spec.max_seconds,
    }))
}

struct Loaded {
    native: NativeRecognizer,
    /// Languages that may be asked for. Empty when the model decides itself.
    languages: &'static [&'static str],
    max_seconds: f32,
}

/// Models need a few frames to work with.
const SHORTEST: usize = SAMPLE_RATE as usize / 10;

impl Recognizer for Loaded {
    fn transcribe(&mut self, pcm16k: &[f32], hints: &Hints) -> Result<Transcript> {
        let audio_ms = pcm16k.len() as u64 * 1000 / u64::from(SAMPLE_RATE);
        if pcm16k.len() < SHORTEST {
            return Ok(Transcript { audio_ms, ..Transcript::default() });
        }
        let language = hints
            .language
            .as_deref()
            .and_then(|l| l.split(['-', '_']).next())
            .map(str::to_lowercase)
            .filter(|l| self.languages.contains(&l.as_str()));
        let words = hint_list(&hints.words);
        let started = Instant::now();
        let result = self.native.decode(pcm16k, words.as_deref(), language.as_deref())?;
        Ok(Transcript {
            text: result.text.trim().to_string(),
            language: Some(result.lang)
                .map(|l| l.trim_matches(['<', '|', '>']).to_string())
                .filter(|l| !l.is_empty())
                .or(language),
            audio_ms,
            decode_ms: started.elapsed().as_millis() as u64,
        })
    }

    fn transcribe_timed(&mut self, pcm16k: &[f32], hints: &Hints) -> Result<Vec<Word>> {
        if pcm16k.len() < SHORTEST {
            return Ok(Vec::new());
        }
        let result = self.native.decode(pcm16k, hint_list(&hints.words).as_deref(), None)?;
        if result.timestamps.len() != result.tokens.len() {
            return Err(no_times());
        }
        Ok(words_of(&result.tokens, &result.timestamps, &result.durations))
    }

    fn max_seconds(&self) -> f32 {
        self.max_seconds
    }
}

/// The library gives parts of words. One that begins with a space begins a word.
fn words_of(tokens: &[String], starts: &[f32], lengths: &[f32]) -> Vec<Word> {
    let ms = |seconds: f32| (f64::from(seconds.max(0.0)) * 1000.0).round() as u64;
    let mut words: Vec<Word> = Vec::new();
    for (i, (token, start)) in tokens.iter().zip(starts).enumerate() {
        let text = token.trim_start_matches([' ', '\u{2581}']);
        // A model step is 80 ms.
        let end_ms = ms(start + lengths.get(i).copied().unwrap_or(0.0).max(0.08));
        match words.last_mut() {
            Some(word) if text.len() == token.len() => {
                word.text.push_str(text);
                word.end_ms = word.end_ms.max(end_ms);
            }
            _ => words.push(Word { text: text.to_string(), at_ms: ms(*start), end_ms }),
        }
    }
    words.retain(|w| !w.text.is_empty());
    words
}

/// The library takes words separated by `/`.
fn hint_list(words: &[String]) -> Option<String> {
    let list: Vec<String> = words
        .iter()
        .map(|w| w.replace(['/', '\n', '\r', '\0', ':', '#', '@'], " ").trim().to_string())
        .filter(|w| !w.is_empty())
        .take(500)
        .collect();
    (!list.is_empty()).then(|| list.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_words_cannot_break_the_list() {
        assert_eq!(hint_list(&[]), None);
        assert_eq!(hint_list(&["  ".into(), "/".into()]), None);
        let words = ["Zoë".to_string(), "and/or".into(), "a\0b".into()];
        assert_eq!(hint_list(&words).unwrap(), "Zoë/and or/a b");
    }

    #[test]
    fn parts_of_words_become_words_with_times() {
        // From Parakeet v2: "Well, I don't wish to see".
        let tokens = [" Well", ",", " I", " don", "'", "t", " w", "ish", " to", " see", "."].map(String::from);
        let starts = [0.40, 0.64, 0.72, 0.88, 0.96, 1.04, 1.04, 1.20, 1.28, 1.44, 1.60];
        let lengths = [0.24, 0.08, 0.16, 0.08, 0.08, 0.00, 0.16, 0.08, 0.16, 0.16, 0.08];
        let words = words_of(&tokens, &starts, &lengths);
        let text: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(text, ["Well,", "I", "don't", "wish", "to", "see."]);
        assert_eq!((words[2].at_ms, words[2].end_ms), (880, 1_120));
        assert_eq!((words[5].at_ms, words[5].end_ms), (1_440, 1_680));
        // Another mark for the start of a word, no lengths, and a stray space.
        let words = words_of(&["\u{2581}Hi", " ", "\u{2581}you"].map(String::from), &[0.0, 0.1, 0.2], &[]);
        assert_eq!(words.len(), 2);
        assert_eq!((words[1].at_ms, words[1].end_ms), (200, 280));
    }

    #[test]
    fn only_parakeet_tells_when_words_were_said() {
        assert!(["parakeet-v2", "parakeet-ultra", "parakeet-small"].into_iter().all(gives_word_times));
        assert!(!["whisper-turbo", "whisper-base-en", "nonsense", ""].into_iter().any(gives_word_times));
    }

    #[test]
    fn unknown_and_absent_models_are_errors() {
        let missing = |id: &str| {
            load(&InstalledModel { id: id.into(), dir: "/nowhere".into() }).err().unwrap().kind()
        };
        assert_eq!(missing("no-such-model"), ErrorKind::ModelMissing);
        assert_eq!(missing("whisper-base-en"), ErrorKind::ModelFailed);
    }
}
