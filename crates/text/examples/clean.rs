//! Reads text on stdin and prints it cleaned, one utterance per line.
//!
//! `echo "um hello" | cargo run -p uttered-text --example clean -- [--casual|--very-casual] [--code] [--terminal] [--lang de] [--edits] [--all]`

use std::io::{BufRead, Read};
use uttered_text::*;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let mut o = CleanOptions::default();
    o.cleanup.press_enter_command = true;
    if has("--casual") {
        o.tone = Tone::Casual;
    }
    if has("--very-casual") {
        o.tone = Tone::VeryCasual;
    }
    if has("--code") {
        o.category = Category::Code;
    }
    o.terminal = has("--terminal");
    if let Some(l) = args.iter().position(|a| a == "--lang").and_then(|i| args.get(i + 1)) {
        o.language = l.clone();
    }
    let show = |raw: &str| {
        let r = clean(raw, &o);
        println!("{}{}", r.text, if r.press_enter { " [enter]" } else { "" });
        if has("--edits") {
            for e in &r.edits {
                println!("    {:?} @{}: {:?} -> {:?}", e.kind, e.at, e.from, e.to);
            }
        }
    };
    let stdin = std::io::stdin();
    if has("--all") {
        let mut s = String::new();
        if stdin.lock().read_to_string(&mut s).is_ok() {
            show(&s);
        }
    } else {
        for line in stdin.lock().lines().map_while(Result::ok) {
            show(&line);
        }
    }
}
