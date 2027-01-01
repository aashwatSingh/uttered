//! Writes the notes of one meeting and ends. Talks in lines of JSON.
//!
//! In, the first line: `{"model": "<path of the .gguf>", "threads": 3, "lines": [Line, ...]}`.
//! Nothing else is read, but when the input closes, the program ends: it never outlives the app.
//!
//! Out, in this order: `{"kind":"reading"}` once the model is loaded, any number of
//! `{"kind":"progress","done":0.42}`, and at the end one of
//! `{"kind":"written","written":Written}` or `{"kind":"failed","code":"..."}` with
//! `request`, `processor`, `memory`, `model`, `unreadable` or `broken`.

mod engine;

use serde::Deserialize;
use serde_json::json;
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use uttered_notes::{Failure, Line};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    model: PathBuf,
    threads: Option<i32>,
    lines: Vec<Line>,
}

fn say(line: serde_json::Value) {
    let mut out = std::io::stdout().lock();
    // Nobody listens any more: the app is gone.
    if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
        std::process::exit(0);
    }
}

fn fail(code: &str) -> ! {
    say(json!({"kind": "failed", "code": code}));
    std::process::exit(1);
}

fn main() {
    let mut first = String::new();
    if std::io::stdin().lock().read_line(&mut first).is_err() {
        fail("request");
    }
    let Ok(request) = serde_json::from_str::<Request>(&first) else { fail("request") };
    drop(first);
    std::thread::spawn(|| {
        let _ = std::io::stdin().lock().read_to_end(&mut vec![]);
        std::process::exit(0);
    });
    if !engine::processor_will_do() {
        fail("processor");
    }
    let mut engine = match engine::Engine::load(&request.model, request.threads.unwrap_or_else(engine::threads)) {
        Ok(e) => e,
        Err(code) => fail(code),
    };
    say(json!({"kind": "reading"}));
    let result = uttered_notes::write(&request.lines, &mut engine, &mut |done| say(json!({"kind": "progress", "done": done})));
    match result {
        Ok(written) => say(json!({"kind": "written", "written": written})),
        Err(Failure::Unreadable) => fail("unreadable"),
        Err(Failure::Broken(why)) => {
            eprintln!("{why}");
            fail("broken")
        }
    }
    // The model is big and the process is ending anyway: leave it to the system.
    std::process::exit(0);
}
