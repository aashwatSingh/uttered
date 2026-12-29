//! The types of docs/CONTRACT.md, exactly as the interface sees them.
//! TypeScript mirror: `src/lib/types.ts`.

use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! names {
    ($(#[$m:meta])* $name:ident { $($(#[$v:meta])* $variant:ident),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub enum $name { $($(#[$v])* $variant),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];
        }
    };
}

names!(Mode { Hold, HandsFree, Command });
names!(NoticeCode {
    NothingHeard, TooShort, MicMissing, MicBlocked, MicLost, MicSilent, ModelMissing, ModelFailed,
    Accessibility, PolishFailed, PolishNotSetUp, MicFallback, NoSelection, Busy, Internal,
});
names!(NoticeAction { OpenSettings, OpenPolish, OpenModels, OpenPermissions, Retry });
names!(CopiedReason {
    NoTextField, InsertFailed, PasswordField, ElevatedWindow, FocusChanged, SelectionChanged,
    MicLost, NoPasteTool,
});
names!(Tone { Formal, Casual, VeryCasual });
names!(Category { Personal, Work, Email, Code, Other });
names!(Status { Ok, Failed, Cancelled });
names!(EditKind { Filler, Backtrack, Punctuation, Dictionary, Snippet, List, Number, Style, Polish });
names!(Source { Manual, Learned });
names!(BarVisible { Always, WhileDictating });
names!(BarPosition { Bottom, Top });
names!(Theme { System, Light, Dark });
names!(CleanupLevel { None, Light, Medium, High });
names!(Provider { Ollama, Openai, Anthropic, Custom });
names!(Keep {
    Forever,
    #[serde(rename = "30d")] Days30,
    #[serde(rename = "24h")] Hours24,
    Never,
});
names!(AccountProvider { Github, Google });
names!(MicPermission { Granted, Denied, Unknown });
names!(AccessPermission { Granted, Denied, NotNeeded });
names!(Platform { Macos, Windows, Linux });
names!(DisplayServer { X11, Wayland });

impl Platform {
    pub const fn current() -> Self {
        if cfg!(target_os = "windows") {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::Macos
        } else {
            Platform::Linux
        }
    }
}

/// Something to tell the person: what happened and what to do next.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub code: NoticeCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<NoticeAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_id: Option<String>,
}

impl Notice {
    pub fn new(code: NoticeCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), action: None, entry_id: None }
    }
    pub fn action(mut self, action: NoticeAction) -> Self {
        self.action = Some(action);
        self
    }
    pub fn entry(mut self, id: impl Into<String>) -> Self {
        self.entry_id = Some(id.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SessionState {
    Idle,
    Arming { mode: Mode },
    Listening { mode: Mode, started_at: u64, warn_limit: bool },
    Transcribing { mode: Mode },
    Polishing { mode: Mode },
    Inserted { words: u32, entry_id: String },
    Copied { text: String, entry_id: String, reason: CopiedReason },
    Cancelled { can_undo: bool },
    Notice(Notice),
}

impl SessionState {
    /// Name without any content, for logs.
    pub fn label(&self) -> String {
        match self {
            Self::Idle => "idle".into(),
            Self::Arming { mode } => format!("arming {mode:?}"),
            Self::Listening { mode, .. } => format!("listening {mode:?}"),
            Self::Transcribing { mode } => format!("transcribing {mode:?}"),
            Self::Polishing { mode } => format!("polishing {mode:?}"),
            Self::Inserted { words, .. } => format!("inserted words={words}"),
            Self::Copied { reason, .. } => format!("copied {reason:?}"),
            Self::Cancelled { can_undo } => format!("cancelled undo={can_undo}"),
            Self::Notice(n) => format!("notice {:?}", n.code),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shortcuts {
    pub hold: String,
    pub hands_free: String,
    pub command: String,
    pub paste_last: String,
    pub cancel: String,
}

impl Default for Shortcuts {
    fn default() -> Self {
        let (hold, hands_free, command, paste_last) = if cfg!(target_os = "macos") {
            ("Fn", "Fn+Space", "Fn+Ctrl", "Ctrl+Meta+V")
        } else {
            ("Ctrl+Meta", "Ctrl+Meta+Space", "Ctrl+Alt+Meta", "Alt+Shift+V")
        };
        Self {
            hold: hold.into(),
            hands_free: hands_free.into(),
            command: command.into(),
            paste_last: paste_last.into(),
            cancel: "Escape".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BarSettings {
    pub visible: BarVisible,
    pub position: BarPosition,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cleanup {
    pub level: CleanupLevel,
    pub remove_fillers: bool,
    pub backtrack: bool,
    pub lists: bool,
    pub spoken_punctuation: bool,
    pub numbers: bool,
    pub press_enter_command: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PolishSettings {
    pub enabled: bool,
    pub provider: Provider,
    pub base_url: String,
    pub model: String,
    pub has_key: bool,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Styles {
    pub personal: Tone,
    pub work: Tone,
    pub email: Tone,
    pub other: Tone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppOverride {
    pub app: String,
    pub category: Category,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySettings {
    pub keep: Keep,
    pub keep_audio: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub shortcuts: Shortcuts,
    pub double_tap_hands_free: bool,
    pub microphone_id: Option<String>,
    pub model_id: String,
    pub language: String,
    pub bar: BarSettings,
    pub sounds: bool,
    pub sound_volume: f64,
    pub pause_media: bool,
    pub launch_at_login: bool,
    pub show_in_dock: bool,
    pub theme: Theme,
    pub cleanup: Cleanup,
    pub polish: PolishSettings,
    pub styles: Styles,
    pub app_overrides: Vec<AppOverride>,
    pub history: HistorySettings,
    pub restore_clipboard: bool,
    pub keep_mic_ready: bool,
    pub check_for_updates: bool,
    pub onboarded: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcuts: Shortcuts::default(),
            double_tap_hands_free: true,
            microphone_id: None,
            model_id: "parakeet-v2".into(),
            language: "auto".into(),
            bar: BarSettings { visible: BarVisible::Always, position: BarPosition::Bottom },
            sounds: true,
            sound_volume: 0.5,
            pause_media: false,
            launch_at_login: false,
            show_in_dock: true,
            theme: Theme::System,
            cleanup: Cleanup {
                level: CleanupLevel::Light,
                remove_fillers: true,
                backtrack: true,
                lists: true,
                spoken_punctuation: true,
                numbers: true,
                press_enter_command: false,
            },
            polish: PolishSettings {
                enabled: false,
                provider: Provider::Ollama,
                base_url: "http://localhost:11434".into(),
                model: "llama3.2".into(),
                has_key: false,
                timeout_ms: 8000,
            },
            styles: Styles {
                personal: Tone::Casual,
                work: Tone::Formal,
                email: Tone::Formal,
                other: Tone::Formal,
            },
            app_overrides: Vec::new(),
            history: HistorySettings { keep: Keep::Forever, keep_audio: true },
            restore_clipboard: true,
            keep_mic_ready: false,
            check_for_updates: true,
            onboarded: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    pub kind: EditKind,
    pub from: String,
    pub to: String,
    /// Where `from` starts in the raw text, as a JavaScript string index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub created_at: i64,
    pub raw: String,
    pub text: String,
    pub app: Option<String>,
    pub category: Category,
    pub mode: Mode,
    pub duration_ms: i64,
    pub words: i64,
    pub model_id: String,
    pub polished: bool,
    pub status: Status,
    pub error: Option<String>,
    pub has_audio: bool,
    pub edits: Vec<Edit>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryPage {
    pub entries: Vec<HistoryEntry>,
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayWords {
    pub day: String,
    pub words: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub total_words: i64,
    pub words_today: i64,
    pub average_wpm: i64,
    pub day_streak: i64,
    pub minutes_saved: i64,
    pub per_day: Vec<DayWords>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryEntry {
    #[serde(default)]
    pub id: String,
    pub word: String,
    #[serde(default)]
    pub sounds_like: Vec<String>,
    #[serde(default)]
    pub starred: bool,
    #[serde(default = "manual")]
    pub source: Source,
    #[serde(default)]
    pub created_at: i64,
}

fn manual() -> Source {
    Source::Manual
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snippet {
    #[serde(default)]
    pub id: String,
    pub trigger: String,
    pub expansion: String,
    #[serde(default)]
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    #[serde(default)]
    pub id: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Permissions {
    pub microphone: MicPermission,
    pub accessibility: AccessPermission,
    pub platform: Platform,
    pub display_server: Option<DisplayServer>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub latest: Option<String>,
    pub newer: bool,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub platform: Platform,
    pub data_dir: String,
    pub log_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolishTest {
    pub ok: bool,
    pub ms: u64,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutCheck {
    pub ok: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportResult {
    pub added: u32,
    pub skipped: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupPreview {
    pub text: String,
    pub edits: Vec<Edit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Partial {
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Navigate {
    pub page: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutCaptured {
    pub shortcut: String,
}

/// The optional account (docs/BEHAVIOUR.md, section 14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Account {
    /// Built without a sign-in service.
    Unavailable,
    SignedOut,
    InBrowser { provider: AccountProvider },
    CodeSent { provider: AccountProvider, email: String, resend_at: u64, expires_at: u64, tries_left: u32 },
    SignedIn { provider: AccountProvider, email: String, name: String, since: u64 },
}

/// Every command rejects with this.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppError {
    pub code: String,
    pub message: String,
}

impl AppError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into() }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for AppError {}

impl From<uttered_engine::EngineError> for AppError {
    fn from(e: uttered_engine::EngineError) -> Self {
        Self::new(e.notice_code(), e.message())
    }
}

pub type Result<T, E = AppError> = std::result::Result<T, E>;
