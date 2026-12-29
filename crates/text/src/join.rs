//! Fitting finished text in at the cursor (I13, I14).

use crate::lang::{detect, Lang};
use crate::token::*;
use crate::{Category, CleanOptions};

/// Scripts written without spaces between words.
fn spaceless(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}' | '\u{0e00}'..='\u{0eff}' | '\u{20000}'..='\u{2fa1f}')
}

/// `- `, `1. `, `> ` and the like: an empty line as far as writing is concerned.
fn only_marker(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return true;
    }
    let numbered = t.strip_suffix(['.', ')']).is_some_and(|d| !d.is_empty() && d.len() <= 3 && d.bytes().all(|b| b.is_ascii_digit()));
    numbered || t.chars().all(|c| matches!(c, '-' | '*' | '•' | '>' | '#' | '[' | ']' | 'x' | '–')) && !t.chars().all(|c| c == 'x')
}

pub fn join(before: Option<&str>, text: &str, after: Option<&str>, opts: &CleanOptions) -> String {
    // A dictation that was only a snippet goes in exactly as stored (N2).
    if text.is_empty() || opts.snippets.iter().any(|s| s.expansion == text) {
        return text.to_string();
    }
    let code = opts.category == Category::Code || opts.terminal;
    let mut s = text.to_string();
    let mut lead = false;

    if let Some(b) = before {
        let tail_start = b.char_indices().rev().nth(400).map_or(0, |(i, _)| i);
        let b = &b[tail_start..];
        let line = b.rsplit(['\n', '\r']).next().unwrap_or("");
        let last = line.chars().next_back();
        let first = s.chars().next().unwrap_or(' ');
        if let Some(c) = last {
            // Straight quotes open and close; count them on this line.
            let quote_open = matches!(c, '"' | '\'') && {
                let odd = line.chars().filter(|x| *x == c).count() % 2 == 1;
                odd && !(c == '\'' && line.chars().rev().nth(1).is_some_and(char::is_alphanumeric))
            };
            let closing = matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '"' | '\'' | '”' | '’' | '»' | '%' | '…');
            let wants = c.is_alphanumeric() || closing && !quote_open || is_emoji(c);
            let sticks = first.is_whitespace() || matches!(first, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '%' | '…' | '”' | '’');
            // In code, "foo." and "foo:" are followed by a name, not a new sentence.
            let member = code && matches!(c, '.' | ':');
            lead = wants && !sticks && !member && !spaceless(c) && !spaceless(first);

            // Does the text carry on a sentence?
            let solid = line.trim_end().chars().next_back();
            let carries = !only_marker(line) && solid.is_some_and(|c| c.is_alphanumeric() || matches!(c, ',' | ';' | '(' | '-' | '–' | '—' | '&' | '/'));
            if carries && !code {
                let doc = Doc::new(&s);
                if detect(&opts.language, &doc.toks) == Lang::En {
                    if let Some(t) = doc.toks.first() {
                        let entry = |w: &str| opts.dictionary.iter().any(|e| e.word.split_whitespace().next().is_some_and(|x| x == w));
                        if t.first_upper() && crate::style::plain_word(t, doc.toks.get(1)) && !entry(&t.text) {
                            if let Some(low) = decapitalise(&t.text) {
                                let at = t.start + t.pre.len();
                                let end = at + t.text.len();
                                s = format!("{}{low}{}", &s[..at], &s[end..]);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut trail = false;
    match after {
        Some(a) => {
            let line = a.split(['\n', '\r']).next().unwrap_or("");
            if let Some(next) = line.trim_start().chars().next() {
                let touching = line.chars().next().unwrap_or(' ');
                let mid = next.is_lowercase() || next.is_numeric() || matches!(next, ',' | ';' | ':' | '.' | '!' | '?' | '…' | ')' | ']' | '"' | '”') || next.is_alphabetic() && !next.is_uppercase();
                if mid && s.ends_with('.') && !s.ends_with("..") && !ends_in_abbreviation(&s) {
                    s.pop();
                }
                if matches!(touching, '.' | '!' | '?') && s.ends_with(['!', '?']) && s.ends_with(touching) {
                    s.pop();
                }
                let end = s.chars().next_back().unwrap_or(' ');
                trail = (touching.is_alphanumeric() || matches!(touching, '(' | '[' | '“' | '‘' | '$' | '#' | '@')) && !end.is_whitespace() && !matches!(end, '(' | '[' | '“' | '‘' | '/' | '@') && !spaceless(touching) && !spaceless(end);
            }
        }
        None if before.is_none() && !code => {
            // Always, or casual messages dictated in a row run together.
            let end = s.chars().next_back().unwrap_or(' ');
            trail = !end.is_whitespace() && !matches!(end, '(' | '[' | '“' | '‘' | '/' | '@') && !spaceless(end);
        }
        None => {}
    }

    let mut out = String::with_capacity(s.len() + 2);
    if lead {
        out.push(' ');
    }
    out.push_str(&s);
    if trail {
        out.push(' ');
    }
    out
}

fn ends_in_abbreviation(s: &str) -> bool {
    Doc::new(s.rsplit(char::is_whitespace).next().unwrap_or("")).toks.last().is_some_and(|t| t.has(ABBR))
}

pub fn is_emoji(c: char) -> bool {
    matches!(c, '\u{1f000}'..='\u{1faff}' | '\u{2600}'..='\u{27bf}' | '\u{fe0f}' | '\u{2b00}'..='\u{2bff}')
}
