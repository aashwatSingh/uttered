//! Every speech model the app offers, pinned to exact files.
//!
//! Sizes and hashes come from archives that were downloaded and tested. If the
//! publisher replaces an archive, its hash no longer matches and the download
//! stops with a clear message rather than running something unknown.

pub(crate) struct FileSpec {
    pub name: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

/// How to run a model, and which files play which part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// NVIDIA Parakeet.
    Parakeet,
    Whisper { prefix: &'static str, multilingual: bool },
    /// Writes the notes of a meeting. Runs in another program, see `writers`.
    Writer,
}

pub(crate) struct ModelSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub languages: &'static [&'static str],
    /// Where to get the archive, best first. All must be byte for byte the same.
    pub urls: &'static [&'static str],
    pub archive_bytes: u64,
    pub archive_sha256: &'static str,
    /// Folder inside the archive. Empty: the download is no archive but the one
    /// file of the model.
    pub root: &'static str,
    /// The files that are needed. Everything else in the archive is skipped.
    /// `bpe.vocab` is no longer read, but version 0.2.0 and older ask for it.
    pub files: &'static [FileSpec],
    pub kind: Kind,
    /// Longest clip in seconds to decode in one go.
    pub max_seconds: f32,
    pub speed: u8,
    pub accuracy: u8,
    /// Who made it and under which terms. `scripts/make-notices.mjs` reads it
    /// from this source for the About page.
    #[allow(dead_code)]
    pub credit: &'static str,
}

impl ModelSpec {
    pub fn disk_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }
}

macro_rules! release {
    ($name:literal) => {
        concat!(
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/",
            $name,
            ".tar.bz2"
        )
    };
}

const EUROPEAN: &[&str] = &[
    "en", "bg", "cs", "da", "de", "el", "es", "et", "fi", "fr", "hr", "hu", "it", "lt", "lv",
    "mt", "nl", "pl", "pt", "ro", "ru", "sk", "sl", "sv", "uk",
];

const WHISPER: &[&str] = &[
    "en", "af", "ar", "az", "be", "bg", "bn", "bs", "ca", "cs", "cy", "da", "de", "el", "es",
    "et", "fa", "fi", "fr", "gl", "he", "hi", "hr", "hu", "hy", "id", "is", "it", "ja", "kk",
    "kn", "ko", "lt", "lv", "mi", "mk", "mr", "ms", "ne", "nl", "no", "pl", "pt", "ro", "ru",
    "sk", "sl", "sr", "sv", "sw", "ta", "th", "tl", "tr", "uk", "ur", "vi", "zh",
];

pub(crate) const ENGLISH: &str = "parakeet-v2";
pub(crate) const ENGLISH_SMALL: &str = "parakeet-small";
pub(crate) const MULTILINGUAL: &str = "parakeet-ultra";

pub(crate) static MODELS: &[ModelSpec] = &[
    ModelSpec {
        id: ENGLISH,
        name: "Parakeet English",
        description: "The most accurate for English. Punctuation and capitals included.",
        languages: &["en"],
        urls: &[release!("sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8")],
        archive_bytes: 482_423_982,
        archive_sha256: "32138e576b4f074155bb3c51f3a7c242c741948b5fce2c6e670cfbf43ccd4775",
        root: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8",
        files: &[
            FileSpec { name: "encoder.int8.onnx", bytes: 42_502_569, sha256: "742e2e690c0e3c4196a7563c78152828e6c11a8c91f8c9152844ea8541355837" },
            FileSpec { name: "encoder.int8.weights", bytes: 609_820_416, sha256: "b6678f0e972a038eb45f0f891c3a6be4a810131570e1d4b4702112a7b5aacfbb" },
            FileSpec { name: "decoder.int8.onnx", bytes: 7_257_753, sha256: "4d097bae3bac5c96018d5293ba39f1b657296102b142affda40378f38b020f41" },
            FileSpec { name: "joiner.int8.onnx", bytes: 1_739_080, sha256: "77a29f3e5ac7d37074e0af465391b80f314015d5b97f0f90c6c7767f1d56f428" },
            FileSpec { name: "tokens.txt", bytes: 9_384, sha256: "ec182b70dd42113aff6c5372c75cac58c952443eb22322f57bbd7f53977d497d" },
            FileSpec { name: "bpe.vocab", bytes: 12_441, sha256: "23286427234a08393da0a6511bbccaf8edab3dc77378279d8b129137a235dbbb" },
            FileSpec { name: "README.md", bytes: 4_846, sha256: "3f1f55af0ee1ad7063debee7c4d5581e6cf7963554e9a126032943947ebd7d00" },
        ],
        kind: Kind::Parakeet,
        max_seconds: 20.0,
        speed: 4,
        accuracy: 5,
        credit: "Parakeet TDT 0.6b v2 by NVIDIA, CC BY 4.0, converted by the sherpa-onnx project",
    },
    ModelSpec {
        id: MULTILINGUAL,
        name: "Parakeet Multilingual",
        description: "25 European languages, detected as you speak.",
        languages: EUROPEAN,
        urls: &[release!("sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8")],
        archive_bytes: 487_805_035,
        archive_sha256: "daf0c8a415d98707b4d0815387d9fce02449725710f7447062578a5dd823d50b",
        root: "sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8",
        files: &[
            FileSpec { name: "encoder.int8.onnx", bytes: 42_455_741, sha256: "8acac1919699fbb0e1d10bb60fd502e41929e3850c739534cbc5a6a451720c22" },
            FileSpec { name: "encoder.int8.weights", bytes: 610_897_920, sha256: "db43529de7127784ec7caddc94e1fe59bedd9571ac27efbd249d6ffb14e9b53d" },
            FileSpec { name: "decoder.int8.onnx", bytes: 11_845_274, sha256: "1fab98fe6c12aded87d2da66272cc9e148d0a0044ce3850a12fe56302ec4a922" },
            FileSpec { name: "joiner.int8.onnx", bytes: 6_355_277, sha256: "8a71aaccfdba3d451775507a889afd2257d2e754463fd81095a8c8f290f924c2" },
            FileSpec { name: "tokens.txt", bytes: 93_939, sha256: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d" },
            FileSpec { name: "bpe.vocab", bytes: 117_408, sha256: "41d5e71b3591642eff088151efd7acd4e750124cc0054c8ba9fa3245187a4804" },
            FileSpec { name: "README.md", bytes: 5_413, sha256: "07fe66f513dc10fc625640a264d2bdc1b7b494d564910aebf187eea48bdb777b" },
        ],
        kind: Kind::Parakeet,
        max_seconds: 20.0,
        speed: 4,
        accuracy: 4,
        credit: "Parakeet Ultra by Moondream, based on Parakeet TDT 0.6b v3 by NVIDIA, CC BY 4.0, converted by the sherpa-onnx project",
    },
    ModelSpec {
        id: ENGLISH_SMALL,
        name: "Parakeet Small",
        description: "English. A quarter of the download and several times faster. Good for older computers.",
        languages: &["en"],
        urls: &[release!("sherpa-onnx-nemo-parakeet_tdt_transducer_110m-en-36000-int8")],
        archive_bytes: 108_035_095,
        archive_sha256: "f628312e9fdf8686374cb01a69425c41732529d540860311f16f37cbc32cfe9b",
        root: "sherpa-onnx-nemo-parakeet_tdt_transducer_110m-en-36000-int8",
        files: &[
            FileSpec { name: "encoder.int8.onnx", bytes: 131_113_202, sha256: "0f35509ddeb9b39002fb077d979a9fe74f06eb0bc4dd5c34f512f82e5111d657" },
            FileSpec { name: "decoder.int8.onnx", bytes: 3_955_863, sha256: "f7c331c5504c2e593c76ed22b728e3f554af6c4a383dde862e719ced08b1da19" },
            FileSpec { name: "joiner.int8.onnx", bytes: 1_411_403, sha256: "bf7dff69e9f2cdbe9943d70da358f38b361c115ba0105bae7e908e0d6ec782f6" },
            FileSpec { name: "tokens.txt", bytes: 9_953, sha256: "450e56bd2f036fe5b6aa821865838cc5aa9d8b0106134ce9a9ba0664abe6cd10" },
        ],
        kind: Kind::Parakeet,
        max_seconds: 20.0,
        speed: 5,
        accuracy: 4,
        credit: "Parakeet TDT-CTC 110m by NVIDIA, CC BY 4.0, converted by the sherpa-onnx project",
    },
    ModelSpec {
        id: "whisper-turbo",
        name: "Whisper Turbo",
        description: "More languages, including Chinese, Japanese, Hindi and Arabic. Slow without a fast computer.",
        languages: WHISPER,
        urls: &[release!("sherpa-onnx-whisper-turbo")],
        archive_bytes: 563_790_207,
        archive_sha256: "b11acbbcd660b44a8e0df33724feb5aaa709cf65668f2823d59f656312544f22",
        root: "sherpa-onnx-whisper-turbo",
        files: &[
            FileSpec { name: "turbo-encoder.int8.onnx", bytes: 674_716_297, sha256: "b02dcdf54f348741e93fe732b67d933c8dcb6735655f710640143081db38878b" },
            FileSpec { name: "turbo-decoder.int8.onnx", bytes: 361_080_764, sha256: "20accd02388482eb3a46bd615631adfdc85e1eb2c7db9ea3f02a40ffe6b81547" },
            FileSpec { name: "turbo-tokens.txt", bytes: 816_730, sha256: "b34b360dbb493e781e479794586d661700670d65564001f23024971d1f2fa126" },
        ],
        kind: Kind::Whisper { prefix: "turbo", multilingual: true },
        max_seconds: 26.0,
        speed: 1,
        accuracy: 4,
        credit: "Whisper large-v3-turbo by OpenAI, MIT, converted by the sherpa-onnx project",
    },
    ModelSpec {
        id: "whisper-base-en",
        name: "Whisper Base",
        description: "English. An older model for computers that cannot run the others.",
        languages: &["en"],
        urls: &[release!("sherpa-onnx-whisper-base.en")],
        archive_bytes: 208_576_005,
        archive_sha256: "475bc7052ce299c007f6d5d5407ba8601f819a2867f6eecee510ed17df581542",
        root: "sherpa-onnx-whisper-base.en",
        files: &[
            FileSpec { name: "base.en-encoder.int8.onnx", bytes: 29_120_534, sha256: "ef6b936f4c9b1d90a3b68634b60c4ed8576b26172b33c2535ec0e933c9edb823" },
            FileSpec { name: "base.en-decoder.int8.onnx", bytes: 130_669_978, sha256: "f7162ad6db2dbef16cfaeaa7f945b9d7dd9c1b8d472f6aca82f2273d185e4d41" },
            FileSpec { name: "base.en-tokens.txt", bytes: 835_554, sha256: "306cd27f03c1a714eca7108e03d66b7dc042abe8c258b44c199a7ed9838dd930" },
        ],
        kind: Kind::Whisper { prefix: "base.en", multilingual: false },
        max_seconds: 26.0,
        speed: 3,
        accuracy: 2,
        credit: "Whisper base.en by OpenAI, MIT, converted by the sherpa-onnx project",
    },
];

pub(crate) fn find(id: &str) -> Option<&'static ModelSpec> {
    MODELS.iter().find(|m| m.id == id)
}

/// The best model for somebody who speaks `language` (BCP-47, any region) on a
/// computer with `cores` processor cores. `None` or an unknown language gets the
/// multilingual one.
pub(crate) fn recommended(language: Option<&str>, cores: usize) -> &'static str {
    let code = language.unwrap_or("").split(['-', '_']).next().unwrap_or("").to_lowercase();
    if code == "en" {
        // With fewer cores, the large model makes people wait after every sentence.
        return if cores < 4 { ENGLISH_SMALL } else { ENGLISH };
    }
    let speaks = |id| find(id).is_some_and(|m| m.languages.contains(&code.as_str()));
    if !speaks(MULTILINGUAL) && speaks("whisper-turbo") {
        return "whisper-turbo";
    }
    MULTILINGUAL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_is_complete() {
        for (i, model) in MODELS.iter().enumerate() {
            assert!(MODELS[..i].iter().all(|m| m.id != model.id), "{} twice", model.id);
            assert!((1..=5).contains(&model.speed) && (1..=5).contains(&model.accuracy));
            assert!(model.urls.iter().all(|u| u.starts_with("https://")));
            assert!(!model.languages.is_empty() && !model.credit.is_empty());
            let hashes = model.files.iter().map(|f| f.sha256).chain([model.archive_sha256]);
            for hash in hashes {
                assert!(hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
            }
            for file in model.files {
                // Names become paths on the user's disk.
                assert!(!file.name.contains(['/', '\\', ':']) && file.bytes > 0);
            }
        }
    }

    #[test]
    fn recommends_by_language_and_computer() {
        for (language, cores, id) in [
            (Some("en-GB"), 8, ENGLISH),
            (Some("en_US"), 4, ENGLISH),
            (Some("en"), 2, ENGLISH_SMALL),
            (Some("de"), 2, MULTILINGUAL),
            (Some("ja-JP"), 8, "whisper-turbo"),
            (Some("xx"), 8, MULTILINGUAL),
            (Some("auto"), 8, MULTILINGUAL),
            (None, 8, MULTILINGUAL),
        ] {
            assert_eq!(recommended(language, cores), id, "{language:?} on {cores} cores");
        }
    }
}
