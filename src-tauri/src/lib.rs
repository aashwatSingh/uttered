//! Uttered: the desktop app around the speech engine.
pub mod model;
pub mod selftest;

use std::process::ExitCode;

pub fn run() -> ExitCode {
    let result = tauri::Builder::default().run(tauri::generate_context!());
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Uttered could not start: {e}");
            ExitCode::FAILURE
        }
    }
}
