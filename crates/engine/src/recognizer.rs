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

/// A loaded speech model. Give it 16 kHz mono audio of up to about 20 seconds;
/// [`crate::Transcriber`] handles longer clips and silence.
pub trait Recognizer: Send {
    fn transcribe(&mut self, pcm16k: &[f32], hints: &Hints) -> Result<Transcript, EngineError>;

    /// Longest clip in seconds this model handles well in one go.
    fn max_seconds(&self) -> f32 {
        20.0
    }
}

/// Loads a model into memory. Blocks for one to a few seconds.
///
/// Fails with `ModelFailed` when files are damaged. Tell the store with
/// [`crate::ModelStore::mark_broken`], so that settings offers a new download.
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
    };
    let native = NativeRecognizer::load(&NativeModel {
        family,
        threads: options.threads.map_or_else(system::decode_threads, |n| n.max(1) as i32),
        hotwords: options.word_hints,
        hotword_score: 1.5,
        save_memory: true,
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

impl Recognizer for Loaded {
    fn transcribe(&mut self, pcm16k: &[f32], hints: &Hints) -> Result<Transcript> {
        let audio_ms = pcm16k.len() as u64 * 1000 / u64::from(SAMPLE_RATE);
        // Models need a few frames to work with.
        if pcm16k.len() < SAMPLE_RATE as usize / 10 {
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

    fn max_seconds(&self) -> f32 {
        self.max_seconds
    }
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
    fn unknown_and_absent_models_are_errors() {
        let missing = |id: &str| {
            load(&InstalledModel { id: id.into(), dir: "/nowhere".into() }).err().unwrap().kind()
        };
        assert_eq!(missing("no-such-model"), ErrorKind::ModelMissing);
        assert_eq!(missing("whisper-base-en"), ErrorKind::ModelFailed);
    }
}
