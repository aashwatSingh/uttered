//! Public types. JSON is camelCase, as in `docs/CONTRACT.md`.

use serde::{Deserialize, Serialize};

/// How much clean-up to do.
///
/// The rules here have two settings: off (`None`) and on (everything else). `Medium` and `High`
/// only differ from `Light` once the optional AI polish step runs, which is not in this crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    /// The recogniser's words as they are. Only the dictionary and snippets apply.
    None,
    Light,
    #[default]
    Medium,
    High,
}

/// The clean-up switches from the settings file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Cleanup {
    pub level: Level,
    pub remove_fillers: bool,
    pub backtrack: bool,
    pub lists: bool,
    pub spoken_punctuation: bool,
    pub numbers: bool,
    /// Off by default (C7).
    pub press_enter_command: bool,
}

impl Default for Cleanup {
    fn default() -> Self {
        Cleanup {
            level: Level::Medium,
            remove_fillers: true,
            backtrack: true,
            lists: true,
            spoken_punctuation: true,
            numbers: true,
            press_enter_command: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tone {
    /// Capitals and full punctuation.
    #[default]
    Formal,
    /// Capitals, and no final full stop on short messages.
    Casual,
    /// Lower case starts, no final full stop.
    VeryCasual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    Personal,
    Work,
    Email,
    /// Editors and terminals. Tone is ignored, symbols and identifiers are left alone.
    Code,
    #[default]
    Other,
}

/// A word the user wants spelled exactly this way.
/// Unknown JSON fields (id, starred, ...) are ignored, so a stored entry can be passed as is.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DictionaryEntry {
    pub word: String,
    pub sounds_like: Vec<String>,
}

/// A spoken trigger and the text it stands for. The expansion is inserted byte for byte.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Snippet {
    pub trigger: String,
    pub expansion: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CleanOptions {
    pub cleanup: Cleanup,
    pub tone: Tone,
    pub category: Category,
    pub dictionary: Vec<DictionaryEntry>,
    pub snippets: Vec<Snippet>,
    /// `"auto"` or a BCP-47 tag such as `"en"`, `"en-GB"`, `"de"`.
    pub language: String,
    /// The text is going into a terminal: clean-up adds no line breaks and the text never ends
    /// with one (I10).
    pub terminal: bool,
}

impl Default for CleanOptions {
    fn default() -> Self {
        CleanOptions {
            cleanup: Cleanup::default(),
            tone: Tone::default(),
            category: Category::default(),
            dictionary: Vec::new(),
            snippets: Vec::new(),
            language: "auto".to_string(),
            terminal: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditKind {
    Filler,
    Backtrack,
    Punctuation,
    Dictionary,
    Snippet,
    List,
    Number,
    Style,
    /// Never produced here. Reserved for the optional AI polish step.
    Polish,
}

/// One change. Edits are in reading order and never overlap.
///
/// Replacing each `from` with its `to` in the raw text gives the written text, apart from runs
/// of plain spaces. See [`crate::replay`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edit {
    pub kind: EditKind,
    /// What was said. Empty when something was only added.
    pub from: String,
    /// What was written. Empty when something was only removed.
    pub to: String,
    /// Where `from` starts in the raw text, in UTF-16 units (a JavaScript string index).
    #[serde(default)]
    pub at: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanResult {
    /// Empty when nothing but hesitations or commands was said (C9).
    pub text: String,
    pub edits: Vec<Edit>,
    /// The speaker ended with "press enter". The words are not in `text`.
    pub press_enter: bool,
}
