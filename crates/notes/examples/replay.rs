//! Shows what the checks make of an answer a model gave before.
//!   cargo run -p uttered-notes --example replay <file.json>...   {"lines": [Line], "answers": ["..."]}
use serde::Deserialize;
use uttered_notes::{write, Line, Model, Prompt, Stop};

#[derive(Deserialize)]
struct Tape {
    lines: Vec<Line>,
    answers: Vec<String>,
}

struct Player(Vec<String>);
impl Model for Player {
    fn ask(&mut self, p: &Prompt<'_>) -> Result<String, Stop> {
        Ok(if p.grammar.is_none() { String::new() } else { self.0.remove(0) })
    }
}

fn main() {
    for path in std::env::args().skip(1) {
        let tape: Tape = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        println!("== {path}");
        let w = write(&tape.lines, &mut Player(tape.answers.clone()), &mut |_| {}).unwrap();
        for (kind, list) in [("decided", &w.decisions), ("task", &w.actions), ("open", &w.questions)] {
            for i in list {
                println!("{kind} {:?} {} | {} | {}", i.from, i.text, i.owner.as_deref().unwrap_or("-"), i.due.as_deref().unwrap_or("-"));
            }
        }
        if tape.answers.len() == 1 {
            uttered_notes::explain(&tape.lines, &tape.answers[0]).iter().for_each(|d| println!("  left out, {d}"));
        }
    }
}
