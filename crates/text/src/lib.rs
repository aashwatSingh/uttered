//! Deterministic clean-up of dictated text. No I/O, no async, no platform code.

mod types;

pub use types::*;

/// Clean up one utterance.
pub fn clean(raw: &str, _opts: &CleanOptions) -> CleanResult {
    CleanResult { text: raw.trim().to_string(), edits: Vec::new(), press_enter: false }
}

/// Fit cleaned text into the place it is about to be inserted (I13, I14).
///
/// `before` and `after` are the text on each side of the cursor; a few dozen characters is
/// plenty. `None` means it could not be read, `Some("")` means there is nothing there.
pub fn join(_before: Option<&str>, text: &str, _after: Option<&str>, _opts: &CleanOptions) -> String {
    text.to_string()
}
