//! The only unsafe code: a small, checked layer over the sherpa-onnx C API.
//!
//! The library handles UTF-8 paths on every system. Four things need care:
//! it throws C++ exceptions while decoding (caught in `native/guard.cc`), it
//! cannot open a model while the last other one closes (prevented there too), it
//! ends the process when a model file is structurally wrong (so files are
//! checked against pinned hashes before they get here), and it takes sample
//! counts as `i32`.

use crate::files::Temporary;
use crate::{EngineError, ErrorKind, Result};
use sherpa_onnx_sys as sys;
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;

const ERROR_CAPACITY: usize = 512;

extern "C" {
    fn uttered_recognizer_create(
        config: *const sys::OfflineRecognizerConfig,
        error: *mut c_char,
        capacity: i32,
    ) -> *const c_void;
    fn uttered_recognizer_destroy(recognizer: *const c_void);
    fn uttered_recognizer_decode(
        recognizer: *const c_void,
        hotwords: *const c_char,
        language: *const c_char,
        samples: *const f32,
        n: i32,
        sink: extern "C" fn(*mut c_void, *const c_char),
        context: *mut c_void,
        error: *mut c_char,
        capacity: i32,
    ) -> i32;
    fn uttered_vad_create(
        config: *const sys::VadModelConfig,
        buffer_seconds: f32,
        error: *mut c_char,
        capacity: i32,
    ) -> *const c_void;
    fn uttered_vad_accept(vad: *const c_void, samples: *const f32, n: i32) -> i32;
    fn uttered_vad_reset(vad: *const c_void);
}

/// Which files make up a model and how to run them.
#[derive(Debug, Clone, Default)]
pub(crate) struct NativeModel {
    pub family: Family,
    pub threads: i32,
    /// Beam search with word boosting. Slower than the default greedy search.
    pub hotwords: bool,
    pub hotword_score: f32,
}

/// Paths are UTF-8 strings because that is what the library takes.
#[derive(Debug, Clone)]
pub(crate) enum Family {
    /// NVIDIA Parakeet and FastConformer transducers.
    Transducer { encoder: String, decoder: String, joiner: String, tokens: String, vocab: Option<String> },
    Whisper { encoder: String, decoder: String, tokens: String, language: String },
}

impl Default for Family {
    fn default() -> Self {
        Family::Whisper {
            encoder: String::new(),
            decoder: String::new(),
            tokens: String::new(),
            language: String::new(),
        }
    }
}

/// Text plus what else the library reports.
#[derive(Debug, Default, serde::Deserialize)]
pub(crate) struct NativeResult {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub lang: String,
    /// Parts of words, each with its start and its length in seconds. Empty for
    /// models that do not tell.
    #[serde(default)]
    pub tokens: Vec<String>,
    #[serde(default)]
    pub timestamps: Vec<f32>,
    #[serde(default)]
    pub durations: Vec<f32>,
}

/// Keeps the strings behind a config alive until the call is over.
#[derive(Default)]
struct Strings(Vec<CString>);

impl Strings {
    fn ptr(&mut self, text: &str) -> Result<*const c_char> {
        let owned = CString::new(text).map_err(|_| internal("a path contains a zero byte"))?;
        let ptr = owned.as_ptr();
        self.0.push(owned);
        Ok(ptr)
    }
}

fn internal(detail: &str) -> EngineError {
    EngineError::new(ErrorKind::Internal, "Something went wrong inside Uttered.").with_detail(detail)
}

fn read_error(buffer: &[u8; ERROR_CAPACITY]) -> String {
    CStr::from_bytes_until_nul(buffer)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(crate) struct NativeRecognizer {
    ptr: *const c_void,
    hotwords: bool,
}

// SAFETY: the library keeps no thread-local state in a recognizer, and it is
// only used through `&mut self`, so from one thread at a time.
unsafe impl Send for NativeRecognizer {}

impl NativeRecognizer {
    pub fn load(model: &NativeModel) -> Result<Self> {
        let mut keep = Strings::default();
        // SAFETY: the config is plain data in which null pointers and zeros
        // mean "use the default".
        let mut config: sys::OfflineRecognizerConfig = unsafe { std::mem::zeroed() };
        config.feat_config.sample_rate = 16_000;
        config.feat_config.feature_dim = 80;
        config.model_config.num_threads = model.threads;
        // The first line uses the weights straight from the file instead of a
        // rearranged copy: a third of the memory at the same speed. The second
        // lets waiting threads sleep. Spinning is a little faster on an idle
        // computer and several times slower on a busy one.
        let session = b"SessionConfig.session.disable_prepacking=1\n\
                        SessionConfig.session.intra_op.allow_spinning=0\n";
        // Without this file everything still works, only less well.
        let session = Temporary::new("ort.config", session)
            .ok()
            .and_then(|file| Some((utf8(file.path()).ok()?, file)));
        config.model_config.provider = match &session {
            Some((path, _)) => keep.ptr(&format!("cpu:{path}"))?,
            None => keep.ptr("cpu")?,
        };
        config.decoding_method = keep.ptr("greedy_search")?;
        config.max_active_paths = 4;

        match &model.family {
            Family::Transducer { encoder, decoder, joiner, tokens, vocab } => {
                config.model_config.transducer.encoder = keep.ptr(encoder)?;
                config.model_config.transducer.decoder = keep.ptr(decoder)?;
                config.model_config.transducer.joiner = keep.ptr(joiner)?;
                config.model_config.tokens = keep.ptr(tokens)?;
                config.model_config.model_type = keep.ptr("nemo_transducer")?;
                if let (true, Some(vocab)) = (model.hotwords, vocab) {
                    config.decoding_method = keep.ptr("modified_beam_search")?;
                    config.model_config.modeling_unit = keep.ptr("bpe")?;
                    config.model_config.bpe_vocab = keep.ptr(vocab)?;
                    config.hotwords_score = model.hotword_score;
                }
            }
            Family::Whisper { encoder, decoder, tokens, language } => {
                config.model_config.whisper.encoder = keep.ptr(encoder)?;
                config.model_config.whisper.decoder = keep.ptr(decoder)?;
                config.model_config.whisper.language = keep.ptr(language)?;
                config.model_config.whisper.task = keep.ptr("transcribe")?;
                config.model_config.whisper.tail_paddings = -1;
                config.model_config.tokens = keep.ptr(tokens)?;
            }
        }

        let mut error = [0u8; ERROR_CAPACITY];
        // SAFETY: config and its strings outlive the call; the library copies them.
        let ptr = unsafe {
            uttered_recognizer_create(&config, error.as_mut_ptr().cast(), ERROR_CAPACITY as i32)
        };
        if ptr.is_null() {
            return Err(EngineError::new(ErrorKind::ModelFailed, crate::COULD_NOT_OPEN)
                .with_detail(read_error(&error)));
        }
        Ok(Self { ptr, hotwords: model.hotwords })
    }

    /// `hotwords` are separated by `/`. `language` is only used by Whisper.
    pub fn decode(
        &mut self,
        pcm16k: &[f32],
        hotwords: Option<&str>,
        language: Option<&str>,
    ) -> Result<NativeResult> {
        extern "C" fn sink(context: *mut c_void, json: *const c_char) {
            // SAFETY: `context` is the Option below and `json` is a valid C string.
            unsafe {
                *context.cast::<Option<String>>() =
                    Some(CStr::from_ptr(json).to_string_lossy().into_owned());
            }
        }

        let n = i32::try_from(pcm16k.len()).map_err(|_| internal("the clip is too long"))?;
        let hotwords = hotwords
            .filter(|w| self.hotwords && !w.is_empty())
            .map(CString::new)
            .transpose()
            .map_err(|_| internal("a word contains a zero byte"))?;
        let language = language
            .map(CString::new)
            .transpose()
            .map_err(|_| internal("the language contains a zero byte"))?;
        let null = std::ptr::null();
        let mut json: Option<String> = None;
        let mut error = [0u8; ERROR_CAPACITY];
        // SAFETY: all pointers are valid for the length of the call.
        let ok = unsafe {
            uttered_recognizer_decode(
                self.ptr,
                hotwords.as_ref().map_or(null, |s| s.as_ptr()),
                language.as_ref().map_or(null, |s| s.as_ptr()),
                pcm16k.as_ptr(),
                n,
                sink,
                (&mut json as *mut Option<String>).cast(),
                error.as_mut_ptr().cast(),
                ERROR_CAPACITY as i32,
            )
        };
        let failed = |detail: String| {
            EngineError::new(
                ErrorKind::ModelFailed,
                "The speech model stopped while working. Your recording is saved, so you can try again.",
            )
            .with_detail(detail)
        };
        if ok == 0 {
            return Err(failed(read_error(&error)));
        }
        let json = json.ok_or_else(|| failed("no result".into()))?;
        serde_json::from_str(&json).map_err(|e| failed(e.to_string()))
    }
}

impl Drop for NativeRecognizer {
    fn drop(&mut self) {
        // SAFETY: created by `uttered_recognizer_create`, dropped once.
        unsafe { uttered_recognizer_destroy(self.ptr) }
    }
}

/// Samples the voice detector looks at in one go: 32 ms.
pub(crate) const VAD_WINDOW: usize = 512;

/// Says for each 32 ms window whether somebody speaks.
pub(crate) struct NativeVad(*const c_void);

// SAFETY: as for `NativeRecognizer`.
unsafe impl Send for NativeVad {}

impl NativeVad {
    pub fn load(model: &Path, threshold: f32) -> Result<Self> {
        let mut keep = Strings::default();
        let path = utf8(model)?;
        // SAFETY: plain data, zeros mean "use the default".
        let mut config: sys::VadModelConfig = unsafe { std::mem::zeroed() };
        config.silero_vad.model = keep.ptr(&path)?;
        config.silero_vad.threshold = threshold;
        // Smoothing over time happens in `gate.rs`, so ask for raw answers.
        config.silero_vad.min_silence_duration = 0.001;
        config.silero_vad.min_speech_duration = 0.001;
        config.silero_vad.max_speech_duration = 1.0e4;
        config.silero_vad.window_size = VAD_WINDOW as i32;
        config.sample_rate = 16_000;
        config.num_threads = 1;
        config.provider = keep.ptr("cpu")?;
        let mut error = [0u8; ERROR_CAPACITY];
        // SAFETY: as in `NativeRecognizer::load`.
        let ptr = unsafe {
            uttered_vad_create(&config, 60.0, error.as_mut_ptr().cast(), ERROR_CAPACITY as i32)
        };
        if ptr.is_null() {
            return Err(internal(&format!("voice detector: {}", read_error(&error))));
        }
        Ok(Self(ptr))
    }

    /// `window` must hold exactly [`VAD_WINDOW`] samples.
    pub fn is_speech(&mut self, window: &[f32]) -> bool {
        debug_assert_eq!(window.len(), VAD_WINDOW);
        // SAFETY: pointer and length belong together.
        // A failing detector counts as speech: better a stray word than a lost one.
        unsafe { uttered_vad_accept(self.0, window.as_ptr(), window.len() as i32) != 0 }
    }

    pub fn reset(&mut self) {
        // SAFETY: valid until drop.
        unsafe { uttered_vad_reset(self.0) }
    }
}

impl Drop for NativeVad {
    fn drop(&mut self) {
        // SAFETY: created by the library, dropped once.
        unsafe { sys::SherpaOnnxDestroyVoiceActivityDetector(self.0.cast()) }
    }
}

/// The library takes UTF-8. Windows paths can hold text that is not valid
/// Unicode; those are refused with a clear message.
pub(crate) fn utf8(path: &Path) -> Result<String> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        EngineError::new(
            ErrorKind::ModelFailed,
            "The folder that holds the speech models has a name Uttered cannot read.",
        )
        .with_detail(path.to_string_lossy())
    })
}

/// Version of the native library, for logs and the self-test.
pub(crate) fn version() -> String {
    // SAFETY: returns a static C string.
    unsafe { CStr::from_ptr(sys::SherpaOnnxGetVersionStr()) }
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_is_linked() {
        assert_eq!(version(), "2.0.4");
    }

    #[test]
    fn missing_files_are_an_error_not_a_crash() {
        let model = NativeModel {
            family: Family::Whisper {
                encoder: "/nowhere/encoder.onnx".into(),
                decoder: "/nowhere/decoder.onnx".into(),
                tokens: "/nowhere/tokens.txt".into(),
                language: "en".into(),
            },
            threads: 1,
            ..Default::default()
        };
        let error = NativeRecognizer::load(&model).err().expect("must fail");
        assert_eq!(error.kind(), ErrorKind::ModelFailed);
    }

    #[test]
    fn garbage_model_file_is_an_error_not_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("bad.onnx");
        std::fs::write(&bad, vec![0x42u8; 4096]).unwrap();
        let bad = bad.to_str().unwrap().to_string();
        let model = NativeModel {
            family: Family::Whisper {
                encoder: bad.clone(),
                decoder: bad.clone(),
                tokens: bad,
                language: "en".into(),
            },
            threads: 1,
            ..Default::default()
        };
        let error = NativeRecognizer::load(&model).err().expect("must fail");
        assert_eq!(error.kind(), ErrorKind::ModelFailed);
        assert!(error.detail().is_some());
    }
}
