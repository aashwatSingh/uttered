//! Deterministic clean-up of dictated text. No I/O, no async, no platform code.
//!
//! ```
//! use uttered_text::{clean, CleanOptions};
//! let r = clean("um let's meet at 2, actually 3", &CleanOptions::default());
//! assert_eq!(r.text, "Let's meet at 3.");
//! ```
//!
//! The rules run in a fixed order over a list of words that remember where they came from:
//! snippets and dictionary words first (nothing later may touch them), then hesitations,
//! stutters, addresses, spoken punctuation, self-corrections, filler phrases, lists, numbers,
//! near misses of dictionary words, and last of all capitals and the final mark.
//!
//! When a rule is not sure, it leaves the words alone.

mod address;
mod backtrack;
mod fillers;
mod join;
mod lang;
mod lexicon;
mod lists;
mod numbers;
mod phrases;
mod sound;
mod spoken;
mod style;
mod token;
mod types;

pub use types::*;

use lang::Lang;
use token::{Doc, Gap, View};

/// Clean up one utterance.
///
/// The text is empty only when nothing but hesitations was said, or when the speaker removed
/// everything ("scratch that").
pub fn clean(raw: &str, opts: &CleanOptions) -> CleanResult {
    let mut doc = Doc::new(raw);
    if doc.toks.is_empty() {
        return CleanResult::default();
    }
    let on = opts.cleanup.level != Level::None;
    let c = &opts.cleanup;
    let lang = lang::detect(&opts.language, &doc.toks);
    let en = lang == Lang::En;
    let code = opts.category == Category::Code || opts.terminal;
    let cased = raw.chars().any(char::is_uppercase);
    let marked = doc.toks.iter().any(|t| t.ends_sentence() || t.has_comma());

    // "Press enter" is a command only as the very last words.
    let press_enter = c.press_enter_command && take_press_enter(&mut doc);

    // The user's own words come first and win over every rule.
    if let Some(whole) = phrases::snippets(&mut doc, &opts.snippets) {
        let (_, edits) = doc.finish(false);
        return CleanResult { text: whole_snippet(whole, opts), edits, press_enter };
    }
    let dict = (!opts.dictionary.is_empty()).then(|| phrases::Dictionary::new(&opts.dictionary, &doc.toks));
    if let Some(d) = &dict {
        d.apply(&mut doc);
    }

    if on {
        if c.remove_fillers {
            let cut = fillers::hesitations(&mut doc, lang);
            if en {
                fillers::stutters(&mut doc);
            }
            if cut {
                // "my, uh, calendar link" is a trigger too, now that the pause is gone.
                if let Some(whole) = phrases::snippets(&mut doc, &opts.snippets) {
                    let (_, edits) = doc.finish(false);
                    return CleanResult { text: whole_snippet(whole, opts), edits, press_enter };
                }
                if let Some(d) = &dict {
                    d.apply(&mut doc);
                }
            }
        }
        if en {
            if c.spoken_punctuation || c.numbers {
                address::apply(&mut doc);
            }
            if c.spoken_punctuation {
                spoken::apply(&mut doc, code);
            }
            if c.backtrack {
                backtrack::apply(&mut doc, cased);
            }
            if c.remove_fillers {
                fillers::phrases(&mut doc);
            }
            if c.lists && opts.category != Category::Code {
                lists::apply(&mut doc);
            }
            if c.numbers {
                let british = opts.language.eq_ignore_ascii_case("en-gb");
                numbers::apply(&mut doc, &numbers::Ctx { code, british });
            }
        }
    }
    if let Some(d) = &dict {
        d.fuzzy(&mut doc);
    }
    if on {
        style::apply(&mut doc, &style::Look { lang, tone: opts.tone, code, cased, marked });
    }
    if press_enter {
        doc.tail = Gap::None;
    }
    let (mut text, edits) = doc.finish(opts.terminal);
    if opts.terminal {
        // A snippet may end in a line break, which would run the command (I10).
        text.truncate(text.trim_end_matches(['\n', '\r']).len());
    }
    CleanResult { text, edits, press_enter }
}

/// An expansion goes in byte for byte, except that a terminal never gets a line break at the end,
/// which would run the command (I10).
fn whole_snippet(expansion: String, opts: &CleanOptions) -> String {
    if opts.terminal { expansion.trim_end_matches(['\n', '\r']).to_string() } else { expansion }
}

fn take_press_enter(doc: &mut Doc) -> bool {
    let mut found = false;
    loop {
        let v = View(&doc.toks);
        let n = v.0.len();
        if n < 2 || v.w(n - 1) != "enter" || v.w(n - 2) != "press" {
            return found;
        }
        // "tell them to press enter" is a sentence, and a stray Return can send a message.
        let prose = n > 2 && !v.at_break(n - 2) && matches!(v.back(n - 2, 1), "to" | "you" | "don't" | "not" | "never" | "should" | "must" | "can" | "could" | "would" | "will" | "i" | "they" | "we" | "he" | "she" | "or" | "didn't" | "just" | "always" | "if" | "when");
        if prose {
            return found;
        }
        for _ in 0..2 {
            if let Some(t) = doc.toks.pop() {
                doc.cut(&t, EditKind::Punctuation);
            }
        }
        if let Some(p) = doc.toks.last_mut() {
            if p.post == "," {
                p.post.clear();
            }
        }
        found = true;
    }
}

/// Fit cleaned text into the place it is about to be inserted (I13, I14).
///
/// `before` and `after` are the text on each side of the cursor; a few dozen characters is
/// plenty. `None` means it could not be read, `Some("")` means there is nothing there.
pub fn join(before: Option<&str>, text: &str, after: Option<&str>, opts: &CleanOptions) -> String {
    join::join(before, text, after, opts)
}

/// Rebuild the written text from the raw text and the edits, with plain spaces evened out.
/// Mostly for tests and for checking a stored history entry.
pub fn replay(raw: &str, edits: &[Edit]) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut unit = 0;
    let mut rest = raw;
    for e in edits {
        let mut cut = 0;
        for c in rest.chars() {
            if unit >= e.at {
                break;
            }
            unit += c.len_utf16();
            cut += c.len_utf8();
        }
        out.push_str(&rest[..cut]);
        rest = rest[cut..].strip_prefix(e.from.as_str()).unwrap_or(&rest[cut..]);
        unit += e.from.encode_utf16().count();
        out.push_str(&e.to);
    }
    out.push_str(rest);
    out
}
