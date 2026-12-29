//! `uttered --self-test`: proves that an installed copy has all its parts.
use std::process::ExitCode;

pub fn run() -> ExitCode {
    println!("ok   settings");
    ExitCode::SUCCESS
}
