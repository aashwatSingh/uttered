//! Real models on real speech. Needs downloaded models:
//!
//! ```text
//! UTTERED_MODELS=/path cargo test --release -p uttered-engine --test models
//! ```
//!
//! Without the variable every test here passes without doing anything. The folder
//! holds the models as the app stores them, or as their archives unpack.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};
use uttered_engine::*;

const SMALL: (&str, &str) =
    ("parakeet-small", "sherpa-onnx-nemo-parakeet_tdt_transducer_110m-en-36000-int8");
const ENGLISH: (&str, &str) = ("parakeet-v2", "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8");
const MULTILINGUAL: (&str, &str) =
    ("parakeet-ultra", "sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8");
const WHISPER: (&str, &str) = ("whisper-base-en", "sherpa-onnx-whisper-base.en");

/// One model at a time, or the memory runs out.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: OnceLock<Mutex<()>> = OnceLock::new();
    TURN.get_or_init(Mutex::default).lock().unwrap_or_else(|p| p.into_inner())
}

fn model((id, folder): (&str, &str)) -> Option<InstalledModel> {
    let root = PathBuf::from(std::env::var_os("UTTERED_MODELS")?);
    let dir = [root.join(id), root.join(folder)].into_iter().find(|d| d.is_dir())?;
    Some(InstalledModel { id: id.into(), dir })
}

fn speech() -> Vec<f32> {
    read_wav(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/speech.wav")).unwrap()
}

/// Lower case letters only.
fn plain(text: &str) -> String {
    let words: String =
        text.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

const SAID: &str = "he was not an ill disposed young man";

#[test]
fn every_model_hears_the_sentence() {
    let _turn = turn();
    for which in [SMALL, ENGLISH, MULTILINGUAL, WHISPER] {
        let Some(model) = model(which) else { continue };
        let transcriber = Transcriber::new(load(&model).unwrap()).unwrap();
        let text = transcriber.transcribe(&speech(), &Hints::default()).unwrap().text;
        assert_eq!(plain(&text), SAID, "{}: {text}", which.0);
        // Capitals and a full stop come from the model.
        assert!(text.starts_with('H') && text.ends_with('.'), "{}: {text}", which.0);
    }
}

#[test]
fn whispered_loud_and_noisy_speech_is_understood() {
    let _turn = turn();
    let Some(model) = model(ENGLISH) else { return };
    let transcriber = Transcriber::new(load(&model).unwrap()).unwrap();
    let hear = |pcm: Vec<f32>| {
        plain(&transcriber.transcribe(&pcm, &Hints::default()).map(|t| t.text).unwrap_or_default())
    };
    for gain in [0.003, 0.03, 0.3, 8.0] {
        let pcm = speech().iter().map(|s| (s * gain).clamp(-1.0, 1.0)).collect();
        assert_eq!(hear(pcm), SAID, "gain {gain}");
    }
    let mut x = 1u32;
    let noisy = speech()
        .iter()
        .map(|s| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            s + (x as f32 / u32::MAX as f32 - 0.5) * 0.02
        })
        .collect();
    assert_eq!(hear(noisy), SAID);
}

#[test]
fn a_long_dictation_loses_and_doubles_nothing() {
    let _turn = turn();
    let Some(model) = model(SMALL) else { return };
    let transcriber = Transcriber::new(load(&model).unwrap()).unwrap();
    let mut pcm = Vec::new();
    for i in 0..60 {
        pcm.extend(speech());
        // Pauses from none to one second.
        pcm.extend(vec![1e-4; (i % 6) * 3_200]);
    }
    let text = plain(&transcriber.transcribe(&pcm, &Hints::default()).unwrap().text);
    let heard = text.matches(SAID).count();
    let words = text.split(' ').count();
    assert!(heard >= 58, "{heard} of 60 sentences");
    assert!((475..=485).contains(&words), "{words} words, expected 480");
}

#[test]
fn a_damaged_model_is_an_error_and_not_the_end_of_the_app() {
    let _turn = turn();
    let Some(model) = model(SMALL) else { return };
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path().join("Zoë");
    std::fs::create_dir(&dir).unwrap();
    for entry in std::fs::read_dir(&model.dir).unwrap().flatten() {
        if entry.metadata().unwrap().is_file() {
            std::fs::copy(entry.path(), dir.join(entry.file_name())).unwrap();
        }
    }
    let copy = InstalledModel { id: model.id, dir: dir.clone() };
    assert!(load(&copy).is_ok(), "the folder name must not matter");

    // Right size, wrong contents.
    let encoder = dir.join("encoder.int8.onnx");
    let mut bytes = std::fs::read(&encoder).unwrap();
    bytes[..200_000].fill(0xAA);
    std::fs::write(&encoder, bytes).unwrap();
    assert_eq!(load(&copy).err().unwrap().kind(), ErrorKind::ModelFailed);
    std::fs::write(&encoder, b"short").unwrap();
    assert_eq!(load(&copy).err().unwrap().kind(), ErrorKind::ModelFailed);
}

/// For meetings: the same words as in a dictation, each with its time.
#[test]
fn parakeet_tells_when_each_word_was_said() {
    let _turn = turn();
    for model in [SMALL, ENGLISH, MULTILINGUAL].into_iter().filter_map(model) {
        // Two seconds of quiet first, so that a time of zero cannot pass.
        let pcm = [vec![0.0; 32_000], speech()].concat();
        let mut recognizer = load_with(&model, &LoadOptions { threads: Some(1), word_hints: false }).unwrap();
        let text = recognizer.transcribe(&pcm, &Hints::default()).unwrap().text;
        let words = recognizer.transcribe_timed(&pcm, &Hints::default()).unwrap();
        let joined: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(joined.join(" "), text, "{}", model.id);
        assert!(words.len() >= 7, "{}: {text}", model.id);
        assert!(words.windows(2).all(|w| w[0].at_ms <= w[1].at_ms), "{}: {words:?}", model.id);
        assert!((1_800..3_000).contains(&words[0].at_ms), "{}: {words:?}", model.id);
        let end = words.last().unwrap().end_ms;
        assert!((4_000..=5_200).contains(&end), "{}: {words:?}", model.id);
    }
}
