//! The language models that write meeting notes, pinned like the speech models.
//! They are run by another program, never in this one.

use crate::catalogue::{FileSpec, Kind, ModelSpec};

/// The one file of each, whatever its publisher called it.
pub const WRITER_FILE: &str = "model.gguf";

pub(crate) static WRITERS: &[ModelSpec] = &[ModelSpec {
    id: "writer-gemma-e2b",
    name: "Gemma 4 E2B",
    description: "Writes the notes in the language of the meeting.",
    languages: &["en", "de", "fr", "es", "it", "pt", "nl", "pl", "sv", "da", "fi", "cs", "uk", "ru", "ja", "zh", "ko", "hi", "ar"],
    urls: &["https://huggingface.co/google/gemma-4-E2B-it-qat-q4_0-gguf/resolve/675cff42a74c774d6cb76f76d8eacb49b48c9b93/gemma-4-E2B_q4_0-it.gguf"],
    archive_bytes: 3_349_516_256,
    archive_sha256: "fa401b55b07ee70a54c6dae3903c783a6e65064312529ea57175cb5f8dec6634",
    root: "",
    files: &[FileSpec { name: WRITER_FILE, bytes: 3_349_516_256, sha256: "fa401b55b07ee70a54c6dae3903c783a6e65064312529ea57175cb5f8dec6634" }],
    kind: Kind::Writer,
    max_seconds: 0.0,
    speed: 3,
    accuracy: 4,
    credit: "Gemma 4 E2B by Google DeepMind, Apache 2.0",
}];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::{find, MODELS};

    #[test]
    fn every_entry_is_one_pinned_file_that_speech_cannot_find() {
        for (i, w) in WRITERS.iter().enumerate() {
            assert!(w.id.starts_with("writer-") && find(w.id).is_none() && w.kind == Kind::Writer, "{}", w.id);
            assert!(WRITERS[..i].iter().chain(MODELS).all(|m| m.id != w.id && m.archive_sha256 != w.archive_sha256));
            assert!(w.root.is_empty() && w.files.len() == 1 && w.files[0].name == WRITER_FILE);
            assert!(w.files[0].bytes == w.archive_bytes && w.files[0].sha256 == w.archive_sha256);
            assert!(w.archive_sha256.len() == 64 && w.archive_sha256.bytes().all(|b| b.is_ascii_hexdigit()));
            // A branch can move; a commit cannot.
            let pinned = |u: &str| u.split("/resolve/").nth(1).is_some_and(|r| r.len() > 41 && r.as_bytes()[40] == b'/');
            assert!(w.urls.iter().all(|u| u.starts_with("https://") && pinned(u)));
        }
    }
}
