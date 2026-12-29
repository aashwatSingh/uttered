// No console window next to the app on Windows. `--self-test` attaches to the
// caller's console by itself.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    if std::env::args().any(|a| a == "--self-test") {
        return uttered_lib::selftest::run();
    }
    uttered_lib::run()
}
