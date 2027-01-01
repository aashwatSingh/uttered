//! Shows what the checks make of an answer a model gave before.
//!   cargo run -p uttered-notes --example replay <file.json>...   {"lines": [Line], "answer": {...}}
use serde::Deserialize;
use uttered_notes::{judge, Line};

#[derive(Deserialize)]
struct Tape {
    lines: Vec<Line>,
    answer: serde_json::Value,
}

fn main() {
    for path in std::env::args().skip(1) {
        let tape: Tape = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let (w, left_out) = judge(&tape.lines, &tape.answer.to_string());
        println!("== {path}");
        for (kind, list) in [("decided", &w.decisions), ("task", &w.actions), ("open", &w.questions)] {
            for i in list {
                println!("{kind} {:?} {} | {} | {}", i.from, i.text, i.owner.as_deref().unwrap_or("-"), i.due.as_deref().unwrap_or("-"));
            }
        }
        left_out.iter().for_each(|d| println!("  left out, {d}"));
    }
}
