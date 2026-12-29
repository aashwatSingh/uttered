//! Capitals and final punctuation, by tone.

use crate::lang::Lang;
use crate::lexicon::*;
use crate::token::*;
use crate::EditKind::Style;
use crate::Tone;

pub struct Look {
    pub lang: Lang,
    pub tone: Tone,
    pub code: bool,
    /// The raw text had capitals, so the recogniser's choices mean something.
    pub cased: bool,
    /// The raw text had punctuation.
    pub marked: bool,
}

/// May the capital go when this word is no longer at the start of a sentence?
pub fn plain_word(t: &Tok, next: Option<&Tok>) -> bool {
    if t.has(LOCK) || t.low == "i" || t.low.starts_with("i'") || t.text.chars().skip(1).any(char::is_uppercase) {
        return false;
    }
    if name_or_word(&t.low) {
        // "Will is here", "Mark said".
        let n = next.map_or("", |n| n.low.as_str());
        return !matches!(n, "is" | "was" | "has" | "said" | "says" | "and" | "will" | "can" | "went" | "wants" | "asked") || matches!(t.low.as_str(), "will" | "may" | "can") && matches!(n, "and" | "can" | "will");
    }
    if weekday(&t.low) || month(&t.low).is_some() {
        return false;
    }
    let base = t.low.strip_suffix("'s").unwrap_or(&t.low);
    common(base) && proper(base).is_none() || t.low.contains('\'') && subject(&t.low) || t.low.contains('-') && t.low.split('-').all(|p| common(p) && proper(p).is_none())
}

pub fn apply(doc: &mut Doc, look: &Look) {
    let en = look.lang == Lang::En;
    let turkish = look.lang == Lang::Tr;
    let n = doc.toks.len();
    for t in doc.toks.iter_mut().filter(|t| !t.has(LOCK) && crate::address::written(&t.low)) {
        t.flags |= LOCK | NOCAP;
    }
    // 1. Words that always have a capital.
    if en && !look.code {
        for i in 0..n {
            if doc.toks[i].has(LOCK | SYM) {
                continue;
            }
            if let Some(s) = always_capital(View(&doc.toks), i, look) {
                // "npm" and "iPhone" keep their small first letter everywhere.
                if s.starts_with(char::is_lowercase) {
                    doc.toks[i].flags |= NOCAP;
                }
                doc.toks[i].text = s;
            }
        }
    }
    // 2. Sentence starts.
    let mut start = true;
    let mut after_dots = false;
    for i in 0..n {
        let brk = doc.toks[i].gap.is_break();
        if brk && i > 0 {
            start = true;
            after_dots = false;
        }
        let next = doc.toks.get(i + 1).cloned();
        let t = &mut doc.toks[i];
        if t.has(ITEM) || (t.has(SYM) && !t.text.chars().any(char::is_alphanumeric)) {
            // A dash inside a sentence changes nothing; an emoji or a marker leaves the start open.
            continue;
        }
        if !t.has(LOCK) || t.has(DICT) {
            let lower_tone = look.tone == Tone::VeryCasual && !look.code;
            if start && !after_dots {
                if lower_tone {
                    if en && t.first_upper() && plain_word(t, next.as_ref()) {
                        if let Some(s) = decapitalise(&t.text) {
                            t.text = s;
                        }
                    }
                } else if !look.code && !t.has(NOCAP) && !(look.cased && t.text.chars().any(char::is_uppercase)) {
                    if let Some(s) = capitalise(&t.text, turkish) {
                        t.text = s;
                    }
                }
            } else if en && t.has(RAWSTART) && t.first_upper() && !after_dots && plain_word(t, next.as_ref()) {
                // It only had a capital because the words before it are gone.
                if let Some(s) = decapitalise(&t.text) {
                    t.text = s;
                }
            }
        }
        start = false;
        after_dots = false;
        if t.ends_sentence() {
            start = true;
            after_dots = t.post.contains("...") || t.post.contains('…');
        }
    }
    finish(doc, look);
}

fn always_capital(v: View, i: usize, look: &Look) -> Option<String> {
    let t = &v.0[i];
    let w = t.low.as_str();
    if t.text == "i" || w.starts_with("i'") && t.text.starts_with('i') && matches!(w, "i'm" | "i'll" | "i've" | "i'd") {
        // "i" as a list label or a variable is rare in speech.
        return capitalise(&t.text, false);
    }
    if t.text.chars().any(char::is_uppercase) {
        return None;
    }
    if weekday(w) {
        return capitalise(&t.text, false);
    }
    let base = w.strip_suffix("'s").unwrap_or(w);
    if let Some(m) = month(base) {
        let sure = !matches!(base, "may" | "march" | "august" | "jan" | "mar" | "dec" | "sept");
        let next = v.w(i + 1);
        let verb = subject(v.back(i, 1)) && v.back(i, 1) != "this" || aux(v.back(i, 1)) || v.back(i, 1) == "to";
        let dated = !verb && (matches!(v.back(i, 1), "in" | "of" | "since" | "by" | "until" | "last" | "next" | "this" | "early" | "late" | "mid" | "on" | "before" | "after" | "through") && (v.ends(i) || !aux(next)) && !(base == "march" && matches!(v.back(i, 1), "on" | "the")) || next.starts_with(|c: char| c.is_ascii_digit()));
        let day_of = v.back(i, 1) == "of" && v.back(i, 2).starts_with(|c: char| c.is_ascii_digit());
        if sure && base.len() > 3 || day_of || dated && (base.len() > 3 || base == "may") {
            return Some(format!("{m}{}", &w[base.len()..]));
        }
    }
    if look.cased {
        return None;
    }
    // Two-word places.
    let pair = |a: &str, b: &str| matches!((a, b), ("new", "york") | ("new", "zealand") | ("new", "jersey") | ("new", "delhi") | ("new", "orleans") | ("san", "francisco") | ("san", "diego") | ("san", "jose") | ("los", "angeles") | ("las", "vegas") | ("hong", "kong") | ("united", "states") | ("united", "kingdom") | ("south", "africa") | ("south", "korea") | ("north", "korea") | ("saudi", "arabia") | ("sri", "lanka") | ("costa", "rica") | ("puerto", "rico") | ("north", "carolina") | ("south", "carolina") | ("north", "dakota") | ("south", "dakota") | ("new", "hampshire") | ("new", "mexico") | ("rhode", "island") | ("west", "virginia") | ("new", "england") | ("middle", "east") | ("white", "house") | ("google", "docs") | ("google", "drive") | ("microsoft", "word") | ("microsoft", "teams"));
    if pair(w, v.w(i + 1)) && v.flows(i) || i > 0 && v.flows(i - 1) && pair(v.back(i, 1), w) {
        return capitalise(&t.text, false);
    }
    if name_or_word(base) {
        return None;
    }
    proper(base).map(|p| format!("{p}{}", &w[base.len()..]))
}

/// The last line is a list item, a heading that ends in a colon, or similar.
fn in_list(doc: &Doc) -> bool {
    for t in doc.toks.iter().rev() {
        if t.has(ITEM) || t.has(SYM) && matches!(t.text.as_str(), "-" | "•" | "*") && t.gap.is_break() {
            return true;
        }
        if t.gap.is_break() {
            return t.text.bytes().all(|b| b.is_ascii_digit()) && t.post == ".";
        }
    }
    false
}

/// A question that lost its mark: "can you send it", "what time is it".
fn asks(v: View) -> bool {
    let skip = v.0.iter().take(3).take_while(|t| matches!(t.low.as_str(), "hey" | "hi" | "so" | "ok" | "okay" | "and" | "but" | "well" | "also" | "oh")).count();
    let v = View(&v.0[skip..]);
    let (a, b, c) = (v.w(0), v.w(1), v.w(2));
    let person = |w: &str| matches!(w, "you" | "we" | "i" | "he" | "she" | "they" | "anyone" | "someone" | "everyone" | "there");
    let inverted = |a: &str, b: &str| aux(a) && (person(b) || (matches!(b, "it" | "this" | "that" | "the" | "your" | "my" | "our" | "these" | "those") && !matches!(a, "do" | "have" | "may" | "had")));
    let named = v.0.get(1).is_some_and(|t| t.first_upper()) && matches!(a, "is" | "are" | "was" | "did" | "does" | "can" | "will" | "has" | "could" | "would" | "should");
    if inverted(a, b) || named {
        return true;
    }
    match a {
        "what" | "who" | "where" | "when" | "why" | "how" | "which" => {
            (aux(b) && !(a == "what" && matches!(c, "a"))) || matches!(a, "how" | "what" | "which") && (3..=5).any(|k| inverted(v.w(k - 1), v.w(k)))
        }
        "what's" | "who's" | "where's" | "how's" | "when's" => true,
        _ => false,
    }
}

fn finish(doc: &mut Doc, look: &Look) {
    if doc.toks.is_empty() || doc.tail.is_break() || in_list(doc) {
        return;
    }
    let words: usize = doc.toks.iter().filter(|t| !t.has(SYM)).map(|t| doc.raw[t.start..t.end].split_whitespace().count().max(1)).sum();
    let sentences = doc.toks.iter().filter(|t| t.ends_sentence()).count() + usize::from(!doc.toks[doc.toks.len() - 1].ends_sentence());
    // "Best regards,\nSam": the last line decides whether this is a sentence at all.
    let line = doc.toks.iter().rposition(|t| t.gap.is_break()).unwrap_or(0);
    let words = if line == 0 { words } else { doc.toks[line..].iter().filter(|t| !t.has(SYM)).count() };
    let titled = words <= 3 && doc.toks[line..].iter().all(|t| t.first_upper()) && words > 1 && doc.toks[line..].iter().skip(1).all(|t| !common(&t.low) || proper(&t.low).is_some());
    let question = look.lang == Lang::En && !look.marked && words <= 15 && sentences == 1 && asks(View(&doc.toks));
    let Some(t) = doc.toks.last_mut() else { return };
    if t.has(SNIP) && t.post.is_empty() || t.has(SYM) {
        return;
    }
    let spoken = t.has(SPOKEN);
    if t.post == "," && !spoken {
        t.post.clear();
    }
    let bare = !t.post.chars().any(is_mark);
    if look.code {
        if t.post == "." && !spoken {
            t.post.clear();
        }
        return;
    }
    if bare {
        let ends_open = t.text.ends_with(['.', '-', '/']) || t.has(NOCAP) && !t.has(DICT);
        if look.lang != Lang::En || ends_open || words < 3 && !question {
            return;
        }
        if question {
            t.post.push('?');
        } else if look.tone == Tone::Formal || look.tone == Tone::Casual && sentences > 2 {
            t.post.push('.');
        }
        return;
    }
    if spoken || !matches!(t.post.as_str(), "." | "。") {
        return;
    }
    let short = (words == 1 || titled) && t.post == ".";
    let drop = match look.tone {
        Tone::Formal => short && (sentences == 1 || line > 0),
        Tone::Casual => sentences <= 2,
        Tone::VeryCasual => true,
    };
    if drop {
        t.post.clear();
    }
    let _ = Style;
}
