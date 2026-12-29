//! What Uttered needs from the desktop around it: which app is in front, what
//! has the keyboard, and a way to put text there. One implementation for each
//! system; tests use their own.

use crate::model::CopiedReason;
use std::time::Duration;

/// The app in front.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrontApp {
    /// Lower case program name (`winword`, `chrome`) or window class.
    pub id: String,
    pub title: String,
    pub pid: u32,
    /// Handle of its window, for comparing.
    pub window: usize,
    /// Runs as administrator while Uttered does not: Windows blocks our keys.
    pub elevated: bool,
    /// A classic Windows console, whatever program runs in it.
    pub console: bool,
    /// The desktop, the taskbar or nothing at all.
    pub shell: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FieldKind {
    /// The app did not say. Paste and see.
    #[default]
    Unknown,
    Editable,
    /// Surely something that takes no text, such as a button.
    NotEditable,
    Password,
}

/// What has the keyboard, as far as the app tells.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Field {
    pub kind: FieldKind,
    /// A little text on each side of the cursor. `None` if it could not be read.
    pub before: Option<String>,
    pub after: Option<String>,
}

/// Which keys paste into this app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PasteKeys {
    #[default]
    CtrlV,
    CtrlShiftV,
    ShiftInsert,
    /// The Paste entry of a classic console's own menu. Programs in it can
    /// take Ctrl+V for themselves.
    ConsoleMenu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PasteOptions {
    pub keys: PasteKeys,
    /// Put the previous clipboard back afterwards.
    pub restore: bool,
    /// The clipboard travels to another computer first, so allow more time.
    pub remote: bool,
    /// Press Enter once the text is in.
    pub enter: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasteError {
    /// The person holds the shortcut to talk. Pressing keys now would mix with
    /// theirs and letting go of theirs would end the recording, so nothing was
    /// done. Try again when they let go.
    KeysInUse,
    Failed {
        reason: CopiedReason,
        /// For the log. Never contains text.
        detail: String,
    },
}

impl PasteError {
    pub fn new(reason: CopiedReason, detail: impl Into<String>) -> Self {
        Self::Failed { reason, detail: detail.into() }
    }
    pub fn reason(&self) -> CopiedReason {
        match self {
            Self::KeysInUse => CopiedReason::InsertFailed,
            Self::Failed { reason, .. } => *reason,
        }
    }
}

impl std::fmt::Display for PasteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::KeysInUse => f.write_str("the shortcut keys are in use"),
            Self::Failed { reason, detail } => write!(f, "{reason:?}: {detail}"),
        }
    }
}

/// True while a recording depends on keys that the person holds down.
pub type KeysInUse = std::sync::Arc<std::sync::atomic::AtomicBool>;

/// Calls block for a short, bounded time. Never call them from the session thread.
///
/// The ones that press keys first wait until the person's modifier keys are up.
/// After a second they let go of them, but never while [`KeysInUse`] says that a
/// recording depends on them: then they return [`PasteError::KeysInUse`].
pub trait Desktop: Send + Sync {
    /// Called once, before anything else.
    fn watch_keys(&self, _in_use: KeysInUse) {}
    fn front(&self) -> Option<FrontApp>;
    /// `None` if the app gave no answer in that time. Asking again, with more
    /// patience, often works: browsers prepare their answers on the first question.
    fn field(&self, patience: Duration) -> Option<Field>;
    /// Puts `text` where the cursor is with one paste.
    fn paste(&self, text: &str, options: PasteOptions) -> Result<(), PasteError>;
    fn press_enter(&self) -> Result<(), PasteError>;
    /// The selected text; empty when nothing is selected. Leaves the clipboard as it was.
    fn selection(&self, app: &FrontApp, terminal: bool) -> Result<String, PasteError>;
    /// An ordinary copy, for the person to paste.
    fn copy(&self, text: &str) -> Result<(), PasteError>;
    /// Put back anything that is still waiting to be put back.
    fn settle(&self) {}
}

/// The desktop of the system this was built for.
pub fn native() -> std::sync::Arc<dyn Desktop> {
    #[cfg(target_os = "linux")]
    return crate::linux::desktop();
    #[cfg(target_os = "windows")]
    return crate::windows::desktop();
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    return std::sync::Arc::new(Nowhere);
}

/// A system without an implementation: text is shown, never inserted.
pub struct Nowhere;

impl Desktop for Nowhere {
    fn front(&self) -> Option<FrontApp> {
        None
    }
    fn field(&self, _patience: Duration) -> Option<Field> {
        Some(Field::default())
    }
    fn paste(&self, _text: &str, _options: PasteOptions) -> Result<(), PasteError> {
        self.press_enter()
    }
    fn press_enter(&self) -> Result<(), PasteError> {
        Err(PasteError::new(CopiedReason::NoPasteTool, "no desktop"))
    }
    fn selection(&self, _app: &FrontApp, _terminal: bool) -> Result<String, PasteError> {
        Ok(String::new())
    }
    fn copy(&self, _text: &str) -> Result<(), PasteError> {
        self.press_enter()
    }
}
