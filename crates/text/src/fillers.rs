//! Hesitations, filler phrases, stutters and doubled words.

use crate::lang::{is_hesitation, needs_pause, Lang};
use crate::lexicon::*;
use crate::token::*;
use crate::EditKind::Filler;

/// Hand the punctuation of removed words to their neighbours.
///
/// `last` is the final removed token. Its full stop moves to the word before it; a comma that
/// was only there to fence off the removed words goes away.
pub fn heal(out: &mut [Tok], last: &Tok, next: Option<&mut Tok>, keep_comma: bool) {
    let last_mark = last.mark();
    let terminal: String = last_mark.chars().filter(|c| is_terminal(*c)).collect();
    if let Some(p) = out.last_mut() {
        if !terminal.is_empty() {
            if !p.ends_sentence() {
                p.put_mark(&terminal);
                p.flags |= last.flags & SPOKEN;
            }
        } else if p.post == "," && !keep_comma && last.pre.is_empty() {
            if next.is_some() {
                p.post.clear();
            }
        } else if p.post.is_empty() && !last_mark.is_empty() && keep_comma {
            p.post.push_str(&last_mark);
        }
        // A closing quote or bracket on a removed word still closes something.
        let close: String = last.post.chars().filter(|c| !is_mark(*c)).collect();
        if !close.is_empty() && !p.has(LOCK) {
            p.post.push_str(&close);
        }
    }
    if let Some(n) = next {
        n.flags |= CUT;
        if last.gap > n.gap {
            n.gap = last.gap;
        }
        if !last.pre.is_empty() && last.post.chars().all(is_mark) {
            n.pre.insert_str(0, &last.pre);
        }
        if last.has(RAWSTART) && !n.has(RAWSTART) && out.last().is_none_or(Tok::ends_sentence) {
            n.flags |= RAWSTART;
        }
    }
}

/// Should the comma before removed words stay? `v` is the raw run, `a..b` the removed words.
fn comma_stays(v: View, sent: usize, a: usize, b: usize) -> bool {
    let (prev, next) = (v.back(a, 1), v.w(b));
    // "So, um, I think"
    if a == sent + 1 && matches!(prev, "so" | "well" | "okay" | "ok" | "yes" | "no" | "yeah" | "hey" | "hi" | "hello" | "oh" | "anyway" | "sorry" | "thanks" | "right" | "now" | "sure" | "please") {
        return true;
    }
    // "Hey Leo, um, are you around?"
    if matches!(v.w(sent), "hey" | "hi" | "hello" | "dear" | "okay" | "ok" | "thanks" | "sorry") && a - sent <= 3 {
        return true;
    }
    // Inside a list: "eggs, um, milk, and bread"
    let ahead = (b..(b + 5).min(v.0.len())).any(|k| v.0[k].has_comma() && matches!(v.w(k + 1), "and" | "or")) || (matches!(next, "and" | "or") && (sent..a.saturating_sub(1)).rev().take(4).any(|k| v.0[k].has_comma()));
    if ahead {
        return true;
    }
    // After an opening clause: "When I got home, um, he left"
    if matches!(v.w(sent), "when" | "if" | "because" | "although" | "though" | "after" | "before" | "while" | "since" | "once" | "unless" | "as") && a - sent >= 3 {
        return true;
    }
    // "In my opinion, um, the second one", "On Tuesday, um, we met"
    if (prep(v.w(sent)) || matches!(v.w(sent), "yesterday" | "today" | "tomorrow" | "however" | "meanwhile" | "honestly" | "personally" | "later")) && a - sent <= 5 && (det(next) || subject(next)) && !(prep(prev) || det(prev)) {
        return true;
    }
    // Two full clauses: "I went home, um, I was tired"
    (subject(next) || matches!(next, "what" | "what's" | "who" | "who's" | "how" | "why" | "where" | "when"))
        && a - sent >= 3
        && !matches!(prev, "think" | "know" | "guess" | "believe" | "hope" | "said" | "mean" | "say" | "feel" | "suppose" | "wish" | "sure" | "that" | "and" | "but" | "because" | "if" | "when" | "so" | "is" | "was" | "where" | "what" | "thought" | "told")
}

pub fn hesitations(doc: &mut Doc, lang: Lang) -> bool {
    let toks = std::mem::take(&mut doc.toks);
    let v = View(&toks);
    if !toks.iter().any(|t| !t.has(LOCK) && is_hesitation(lang, &t.low)) {
        doc.toks = toks;
        return false;
    }
    let shouting = toks.iter().filter(|t| t.low.len() > 2).all(|t| !t.text.chars().any(char::is_lowercase));
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut i = 0;
    let mut sent = 0;
    let mut carry: Option<(Tok, bool)> = None;
    while i < toks.len() {
        if v.at_start(i) {
            sent = i;
        }
        let gone = |k: usize| {
            let t = &toks[k];
            if t.has(LOCK) || !is_hesitation(lang, &t.low) {
                return false;
            }
            let quoted = !t.pre.is_empty() && t.post.chars().any(|c| !is_mark(c)) && !t.pre.starts_with('(');
            if quoted {
                return false;
            }
            if needs_pause(lang) {
                return !t.post.is_empty() || k + 1 == toks.len() || v.at_break(k);
            }
            if lang == Lang::En {
                let prev = v.back(k, 1);
                if t.all_caps() && !shouting {
                    return false;
                }
                if prev == "word" || matches!(prev, "say" | "saying" | "says" | "words") && t.post.is_empty() {
                    return false;
                }
                if t.low == "err" && (matches!(prev, "to" | "would" | "will" | "must") || v.w(k + 1) == "on") {
                    return false;
                }
                // "uh huh", "uh oh", "mm hmm" are answers.
                let (next, alone) = (v.w(k + 1), t.post.is_empty());
                if matches!((t.low.as_str(), next), ("uh", "huh" | "oh") | ("mm" | "mmm" | "hm", "hmm" | "hm")) && alone || matches!((prev, t.low.as_str()), ("mm" | "mmm" | "hm", "hmm" | "hm")) && !v.at_break(k) {
                    return false;
                }
                // Millimetres, and "3 er" style leftovers.
                if t.low.starts_with("mm") && prev.ends_with(|c: char| c.is_ascii_digit()) {
                    return false;
                }
            }
            true
        };
        if gone(i) {
            let a = i;
            let mut mark = String::new();
            while i < toks.len() && gone(i) {
                doc.cut(&toks[i], Filler);
                let m = toks[i].mark();
                if m.chars().any(is_terminal) || mark.is_empty() {
                    mark = m;
                }
                i += 1;
                if i < toks.len() && v.at_start(i) && !v.at_start(a) {
                    break;
                }
            }
            let mut last = toks[i - 1].clone();
            last.gap = toks[a].gap;
            last.pre = toks[a].pre.clone();
            last.flags |= toks[a].flags & RAWSTART;
            last.post = format!("{mark}{}", last.post.chars().filter(|c| !is_mark(*c)).collect::<String>());
            // "Um. I think" loses its own full stop.
            if v.at_start(a) {
                last.strip_marks();
            }
            let keep = comma_stays(v, sent, a, i);
            carry = Some((last, keep));
            continue;
        }
        let mut t = toks[i].clone();
        if let Some((last, keep)) = carry.take() {
            heal(&mut out, &last, Some(&mut t), keep);
        }
        out.push(t);
        i += 1;
    }
    if let Some((last, keep)) = carry {
        heal(&mut out, &last, None, keep);
        if let Some(p) = out.last_mut() {
            if p.post == "," {
                p.post.clear();
            }
        }
    }
    doc.toks = out;
    true
}

/// "you know", "I mean" and "like", only where they plainly carry nothing.
pub fn phrases(doc: &mut Doc) {
    let toks = std::mem::take(&mut doc.toks);
    let v = View(&toks);
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut i = 0;
    let mut sent = 0;
    let mut carry: Option<(Tok, bool)> = None;
    while i < toks.len() {
        if v.at_start(i) {
            sent = i;
        }
        let n = match toks[i].low.as_str() {
            "you" => you_know(v, i, sent),
            "i" => i_mean(v, i),
            "like" => like(v, i),
            _ => 0,
        };
        if n > 0 {
            for t in &toks[i..i + n] {
                doc.cut(t, Filler);
            }
            let mut last = toks[i + n - 1].clone();
            last.gap = toks[i].gap;
            last.pre = toks[i].pre.clone();
            last.flags |= toks[i].flags & RAWSTART;
            if last.post.starts_with('?') {
                // The question was only "you know?".
                last.post = if aux(v.w(sent)) || matches!(v.w(sent), "what" | "why" | "how" | "who" | "where" | "when") { "?".into() } else { ".".into() };
            }
            if v.at_start(i) {
                last.strip_marks();
            }
            let keep = comma_stays(v, sent, i, i + n);
            carry = Some((last, keep));
            i += n;
            continue;
        }
        let mut t = toks[i].clone();
        if let Some((last, keep)) = carry.take() {
            heal(&mut out, &last, Some(&mut t), keep);
        }
        out.push(t);
        i += 1;
    }
    if let Some((last, keep)) = carry {
        heal(&mut out, &last, None, keep);
    }
    doc.toks = out;
}

fn free(v: View, i: usize, n: usize) -> bool {
    i + n <= v.0.len() && v.0[i..i + n].iter().all(|t| !t.has(LOCK) && t.pre.is_empty() && t.post.chars().all(is_mark))
}

fn you_know(v: View, i: usize, sent: usize) -> usize {
    if v.w(i + 1) != "know" || !free(v, i, 2) || !v.flows(i) {
        return 0;
    }
    let know = &v.0[i + 1];
    let last = i + 2 >= v.0.len();
    if v.at_break(i) && know.breaks() {
        // A sentence of its own, or "if you know, you know".
        if v.at_start(i) && (know.ends_sentence() || last) {
            return 0;
        }
        if know.ends_sentence() && (matches!(v.w(sent), "if" | "when" | "once") || v.back(i, 1) == "know") {
            return 0;
        }
        return 2;
    }
    if last || know.breaks() {
        return 0;
    }
    let next = v.w(i + 2);
    let open = matches!(v.back(i, 1), "a" | "an" | "the" | "was" | "were" | "is" | "it's" | "that's" | "he's" | "she's" | "they're" | "we're" | "i'm");
    let object = det(next) || matches!(next, "who" | "what" | "how" | "when" | "where" | "why" | "which" | "whether" | "if" | "it" | "him" | "them" | "me" | "us" | "about" | "everything" | "everyone" | "nothing" | "better" | "best" | "all" | "everybody" | "anything");
    if open && !object && !v.at_break(i) {
        2
    } else {
        0
    }
}

fn i_mean(v: View, i: usize) -> usize {
    if v.w(i + 1) != "mean" || !free(v, i, 2) || !v.flows(i) || i + 2 >= v.0.len() || !v.at_break(i) {
        return 0;
    }
    let mean = &v.0[i + 1];
    if mean.ends_sentence() {
        return 0;
    }
    if mean.breaks() || v.at_start(i) && nominative(v.w(i + 2)) {
        2
    } else {
        0
    }
}

fn like(v: View, i: usize) -> usize {
    if !free(v, i, 1) || i + 1 >= v.0.len() {
        return 0;
    }
    let t = &v.0[i];
    let (prev, next) = (v.back(i, 1), v.w(i + 1));
    if !v.0[i + 1].pre.is_empty() {
        return 0;
    }
    let number = next.starts_with(|c: char| c.is_ascii_digit()) || crate::numbers::is_number_word(next) || matches!(next, "a" | "an" | "half" | "hundreds" | "thousands" | "dozens") && matches!(v.w(i + 2), "hundred" | "thousand" | "million" | "dozen" | "couple");
    if t.post == "," && v.at_break(i) {
        if v.at_start(i) {
            return if subject(next) || matches!(next, "yeah" | "what" | "why" | "how" | "really") { 1 } else { 0 };
        }
        // "something, like, a hammer" means "for example".
        let example = matches!(prev, "something" | "someone" | "somebody" | "things" | "stuff" | "people" | "places" | "somewhere" | "anything" | "ones") || (prev.len() > 3 && prev.ends_with('s') && !be(prev) && !matches!(prev, "always" | "this" | "yes" | "does" | "guess"));
        // "He was, like, no way" reports speech.
        let speech = be(prev) && matches!(next, "oh" | "no" | "what" | "wow" | "hey" | "ok" | "okay" | "yeah" | "yes" | "why" | "i" | "whoa" | "dude" | "wait" | "are" | "do" | "can" | "how" | "you" | "we" | "nope" | "um");
        return usize::from(!example && !speech && !number);
    }
    // "it was like really hard"
    if t.post.is_empty() && be(prev) && v.flows(i) && v.flows(i + 1) && matches!(next, "really" | "super" | "totally" | "literally" | "extremely" | "completely" | "pretty") {
        return 1;
    }
    0
}

/// Words that are never doubled on purpose.
fn never_doubled(v: View, i: usize) -> bool {
    let (prev, w, next) = (v.back(i, 1), v.w(i), v.w(i + 2));
    match w {
        "the" | "a" | "an" | "i" | "we" | "he" | "she" | "they" | "to" | "of" | "for" | "and" | "or" | "but" | "with" | "at" | "from" | "if" | "my" | "your" | "our" | "their" | "this" | "these"
        | "those" | "i'm" | "i'll" | "i've" | "i'd" | "we're" | "we'll" | "you're" | "they're" | "it's" | "he's" | "she's" | "that's" | "there's" | "because" | "when" | "would" | "should" | "could"
        | "what" | "where" | "how" | "who" | "why" | "be" | "as" | "than" | "into" | "about" | "between" | "let's" | "its" | "some" | "then" | "which" | "since" | "until" | "while" => true,
        // "What it is is a problem", "the way he was was"
        "is" | "was" | "are" | "were" => !subject(prev) && !matches!(prev, "it" | "who" | "what" | "where"),
        "have" | "has" => next != "been" && !subject(prev) || matches!(next, "to"),
        // "log in in the morning", "walked in in a red coat": too often right, so only with a pause.
        "in" | "on" | "by" => v.at_start(i) || !v.0[i].post.is_empty(),
        // "I told you you should"
        "you" => i == 0 || matches!(prev, "and" | "but" | "so" | "if" | "when" | "because" | "can" | "do" | "are" | "will" | "would" | "could" | "should") || v.at_start(i),
        "it" => v.at_start(i) || matches!(prev, "and" | "but" | "so" | "because" | "that"),
        "can" => (v.at_start(i) || matches!(prev, "how" | "what" | "where" | "when")) && subject(next),
        _ => false,
    }
}

/// A phrase that ends here is unfinished, so saying it twice was a stumble.
fn dangling(w: &str, next: &str) -> bool {
    matches!(
        w,
        "the" | "a" | "an" | "to" | "of" | "in" | "on" | "at" | "for" | "with" | "was" | "is" | "are" | "were" | "want" | "need" | "should" | "would" | "could" | "can" | "will" | "have"
            | "had" | "my" | "your" | "our" | "their" | "and" | "that" | "if" | "just" | "don't" | "going" | "trying" | "about" | "from" | "be" | "wanted" | "needed" | "i'm" | "it's" | "we're" | "didn't"
            | "can't" | "has" | "gonna" | "actually" | "really" | "also" | "still"
    ) || (matches!(w, "think" | "thought" | "guess" | "said") && (subject(next) || det(next)))
}

fn phrase_starts(w: &str) -> bool {
    subject(w)
        || det(w)
        || prep(w)
        || aux(w)
        || matches!(w, "if" | "when" | "what" | "how" | "because" | "so" | "where" | "why" | "who")
}

pub fn stutters(doc: &mut Doc) {
    let toks = std::mem::take(&mut doc.toks);
    let v = View(&toks);
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut i = 0;
    let mut owed: Option<(Gap, String, u16)> = None;
    while i < toks.len() {
        let n = stumble(v, i);
        if n > 0 {
            for t in &toks[i..i + n] {
                doc.cut(t, Filler);
            }
            if owed.is_none() {
                owed = Some((toks[i].gap, toks[i].pre.clone(), toks[i].flags & (RAWSTART | CUT)));
            }
            i += n;
            continue;
        }
        let mut t = toks[i].clone();
        if let Some((gap, pre, flags)) = owed.take() {
            t.gap = gap;
            t.pre.insert_str(0, &pre);
            t.flags |= flags;
        }
        if t.low.len() > 4 && t.low.contains('-') && !t.has(LOCK) {
            if let Some(w) = inner_stutter(&t.text) {
                t.set(w, Filler);
            }
        }
        out.push(t);
        i += 1;
    }
    doc.toks = out;
}

/// How many tokens at `i` are a false start of what comes right after them.
fn stumble(v: View, i: usize) -> usize {
    let t = &v.0[i];
    if t.has(LOCK | SYM) || i + 1 >= v.0.len() {
        return 0;
    }
    let soft = |k: usize| {
        let p = &v.0[k].post;
        (p.is_empty() || p == "," || p == "..." || p == "…" || p == "—" || p == "–") && v.0[k + 1].pre.is_empty() && !v.0[k + 1].has(LOCK) && !v.0[k + 1].gap.is_break()
    };
    // "wh- what", "th- the"
    if let Some(part) = t.low.strip_suffix('-') {
        let next = v.w(i + 1).trim_end_matches('-');
        if !part.is_empty() && part.chars().all(char::is_alphabetic) && next.starts_with(part) && soft(i) {
            return 1;
        }
    }
    if v.w(i + 1) == t.low && soft(i) {
        if t.post.is_empty() || t.post == "," || t.low == "i" {
            // "My my, look at you."
            let exclaimed = t.low == "my" && (t.post == "," || v.at_start(i) && v.0[i + 1].breaks());
            return usize::from(never_doubled(v, i) && !exclaimed);
        }
        return usize::from(never_doubled(v, i));
    }
    if !phrase_starts(&t.low) {
        return 0;
    }
    for n in 2..=4 {
        if i + 2 * n >= v.0.len() {
            break;
        }
        if v.w(i + n) != t.low || !(0..n).all(|k| v.w(i + k) == v.w(i + n + k)) {
            continue;
        }
        let inner = (0..n - 1).all(|k| v.flows(i + k)) && soft(i + n - 1) && (0..n).all(|k| v.flows(i + n + k));
        let asked = n == 2 && aux(&t.low) && subject(v.w(i + 1));
        if inner && (asked || dangling(v.w(i + n - 1), v.w(i + 2 * n))) && v.w(i + n) != v.w(i + 1) && v.w(i + 2 * n) != t.low {
            return n;
        }
    }
    0
}

/// "b-b-but" to "but". Needs two broken pieces, so "t-shirt" and "x-ray" are safe.
fn inner_stutter(w: &str) -> Option<String> {
    let parts: Vec<&str> = w.split('-').collect();
    let (last, heads) = parts.split_last()?;
    let first = lower(heads.first()?);
    if heads.len() < 2 || first.is_empty() || first.len() > 2 || !first.chars().all(|c| c.is_ascii_alphabetic()) || first == "x" {
        return None;
    }
    let full = lower(last);
    if full.len() <= first.len() || !full.starts_with(&first) || !heads.iter().all(|h| lower(h) == first) || !full.chars().all(char::is_alphabetic) {
        return None;
    }
    let mut s = last.to_string();
    if heads[0].starts_with(char::is_uppercase) {
        s = capitalise(&s, false).unwrap_or(s);
    }
    Some(s)
}
