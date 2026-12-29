//! `uttered --self-test`: proves that an installed copy has all its parts.
//! Opens no window. Installer builds run it.
use std::process::ExitCode;
use uttered_core::model::*;
use uttered_core::store::{Opened, Store};

type Check = Result<String, String>;

pub fn run() -> ExitCode {
    attach_console();
    let checks: [(&str, fn() -> Check); 4] = [
        ("speech library", speech),
        ("database", database),
        ("clean-up", clean_up),
        ("settings", settings),
    ];
    let mut failed = false;
    println!("Uttered {} self-test", env!("CARGO_PKG_VERSION"));
    for (name, check) in checks {
        let result = std::panic::catch_unwind(check).unwrap_or_else(|_| Err("it crashed".into()));
        match result {
            Ok(detail) => println!("ok    {name}: {detail}"),
            Err(e) => {
                failed = true;
                println!("FAIL  {name}: {e}");
            }
        }
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn temp() -> Result<std::path::PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("uttered-self-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Loads the native library and runs speech detection on a sound without speech.
fn speech() -> Check {
    let mut gate = uttered_engine::SpeechGate::new().map_err(|e| e.to_string())?;
    let hum: Vec<f32> = (0..16_000).map(|i| (i as f32 * 0.04).sin() * 0.05).collect();
    let n = gate.spans(&hum).len();
    if n > 0 {
        return Err(format!("heard speech in a hum ({n} times)"));
    }
    match std::env::var_os("UTTERED_FAKE_AUDIO") {
        None => Ok("loaded".into()),
        Some(path) => {
            let pcm = uttered_engine::read_wav(path).map_err(|e| e.to_string())?;
            let n = gate.spans(&pcm).len();
            if n == 0 { Err("no speech found in the test sound".into()) } else { Ok(format!("found speech {n} times")) }
        }
    }
}

fn database() -> Check {
    let dir = temp()?;
    let check = || -> Result<(), String> {
        let (store, opened) = Store::open(&dir.join("test.db")).map_err(|e| e.message)?;
        if opened != Opened::Fine {
            return Err("a new file was damaged".into());
        }
        store.add_to_stats(3, 1_000).map_err(|e| e.message)?;
        let stats = store.stats().map_err(|e| e.message)?;
        if stats.total_words == 3 { Ok(()) } else { Err("it forgot what was written".into()) }
    };
    let result = check();
    let _ = std::fs::remove_dir_all(&dir);
    result.map(|()| "written and read".into())
}

fn clean_up() -> Check {
    let r = uttered_text::clean("um so this works", &uttered_text::CleanOptions::default());
    if r.text.to_lowercase().contains("um") || !r.text.contains("works") {
        return Err(format!("unexpected result \"{}\"", r.text));
    }
    Ok(format!("\"{}\"", r.text))
}

fn settings() -> Check {
    let text = serde_json::to_string(&Settings::default()).map_err(|e| e.to_string())?;
    let back: Settings = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if back == Settings::default() { Ok("defaults read back".into()) } else { Err("they changed".into()) }
}

/// The Windows build has no console of its own; borrow the caller's.
fn attach_console() {
    #[cfg(target_os = "windows")]
    unsafe {
        use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
