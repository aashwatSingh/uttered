//! Self-corrections: "at 2, actually 3", "scratch that", "I mean Tuesday".
//!
//! A wrong guess here deletes words the speaker wanted, so a correction needs proof: the words
//! after the cue must be the same kind of thing as the words before it (a day for a day, a
//! number for a number), or repeat how the abandoned phrase began.

use crate::lexicon::*;
use crate::numbers::{cardinal, ordinal, unit};
use crate::token::*;
use crate::EditKind::Backtrack;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Number,
    Ordinal,
    Day,
    Month,
    DayPart,
    Colour,
    Side,
    Person,
    Name,
}

/// A typed stretch of tokens. `core` is the part that carries the value; the rest is a unit.
#[derive(Debug, Clone, Copy)]
struct Span {
    kind: Kind,
    from: usize,
    core: usize,
    len: usize,
}

fn unit_word(w: &str) -> bool {
    matches!(w, "pm" | "am" | "p.m." | "a.m." | "p.m" | "a.m" | "o'clock" | "percent" | "dollars" | "euros" | "pounds" | "cents" | "bucks")
}

/// Is token `i` a proper noun? Trusts the recogniser's capitals, or the name list when there are none.
fn name(v: View, i: usize, cased: bool) -> bool {
    let Some(t) = v.0.get(i) else { return false };
    if t.has(DICT) && t.first_upper() {
        return true;
    }
    if t.has(LOCK | SYM) || t.low == "i" || t.low.starts_with("i'") || weekday(&t.low) || month(&t.low).is_some() {
        return false;
    }
    if cased {
        t.first_upper() && (!t.has(RAWSTART) || proper(&t.low).is_some() && !name_or_word(&t.low))
    } else {
        proper(&t.low).is_some() && !name_or_word(&t.low)
    }
}

/// The typed span starting at token `i`.
fn span(v: View, i: usize, cased: bool) -> Option<Span> {
    let w = v.w(i);
    if w.is_empty() || v.0[i].has(LOCK) && !v.0[i].has(DICT) {
        return None;
    }
    let one = |kind| Some(Span { kind, from: i, core: 1, len: 1 });
    if weekday(w) || matches!(w, "today" | "tomorrow" | "tonight" | "yesterday") {
        return one(Kind::Day);
    }
    if matches!(w, "next" | "this" | "last") && v.flows(i) && (weekday(v.w(i + 1)) || matches!(v.w(i + 1), "week" | "month" | "year" | "quarter")) {
        return Some(Span { kind: Kind::Day, from: i, core: 2, len: 2 });
    }
    if matches!(w, "morning" | "afternoon" | "evening") {
        return one(Kind::DayPart);
    }
    if matches!(w, "noon" | "midnight") {
        return one(Kind::Number);
    }
    // Digits the recogniser already dressed: $20, 20%, 3:30, 3:30pm.
    let c = w.as_bytes()[0];
    if (c.is_ascii_digit() || (matches!(c, b'$') || w.starts_with(['€', '£'])) && w.len() > 1) && w.trim_start_matches(['$', '€', '£']).chars().all(|c| c.is_ascii_digit() || matches!(c, ':' | '.' | ',' | '%' | 'p' | 'a' | 'm' | 'k')) {
        let sign = !c.is_ascii_digit();
        let len = if v.flows(i) && (unit_word(v.w(i + 1)) && !sign || matches!(v.w(i + 1), "million" | "billion" | "thousand")) { 2 } else { 1 };
        return Some(Span { kind: Kind::Number, from: i, core: 1, len });
    }
    if let Some(m) = month(w) {
        if !(matches!(w, "may" | "march") && cased && !v.0[i].first_upper()) {
            let _ = m;
            let day = if v.flows(i) { ordinal(v, i + 1).map(|o| o.len).or_else(|| cardinal(v, i + 1).filter(|c| c.val <= 31).map(|c| c.len)) } else { None };
            return Some(Span { kind: Kind::Month, from: i, core: 1, len: 1 + day.unwrap_or(0) });
        }
    }
    if let Some(n) = cardinal(v, i) {
        let mut core = n.len;
        // "two thirty" is one time.
        if n.len == 1 && (1..=12).contains(&n.val) && v.flows(i) {
            if let Some(m) = cardinal(v, i + 1).filter(|m| (10..60).contains(&m.val) && !m.scaled && !m.digits && !n.digits) {
                core += m.len;
            }
        }
        if n.val == 1 && core == 1 && matches!(v.back(i, 1), "this" | "that" | "the" | "which" | "each" | "no" | "any" | "another" | "every" | "good" | "last" | "first" | "next" | "only") {
            return None;
        }
        let end = i + core - 1;
        // "thirty pm" is no time of day.
        let clock = matches!(v.w(end + 1), "am" | "pm" | "a.m." | "p.m." | "a.m" | "p.m" | "o'clock");
        let len = if v.flows(end) && unit_word(v.w(end + 1)) && !(clock && n.val > 12) { core + 1 } else { core };
        return Some(Span { kind: Kind::Number, from: i, core, len });
    }
    if let Some(o) = ordinal(v, i) {
        // "wait a second", "at first"
        if !o.digits && o.len == 1 && matches!(v.back(i, 1), "a" | "one" | "at" | "per") {
            return None;
        }
        return Some(Span { kind: Kind::Ordinal, from: i, core: o.len, len: o.len });
    }
    if colour(w) {
        return one(Kind::Colour);
    }
    if matches!(w, "left" | "right" | "north" | "south" | "east" | "west" | "upstairs" | "downstairs") {
        return one(Kind::Side);
    }
    if matches!(w, "him" | "her" | "them") {
        return one(Kind::Person);
    }
    if name(v, i, cased) {
        let mut n = 1;
        while n < 3 && v.flows(i + n - 1) && name(v, i + n, cased) {
            n += 1;
        }
        return Some(Span { kind: Kind::Name, from: i, core: n, len: n });
    }
    None
}

/// The typed span that ends exactly at token `j`, looking no further back than `floor`.
fn span_ending(v: View, j: usize, floor: usize, cased: bool) -> Option<Span> {
    let lo = floor.max(j.saturating_sub(4));
    (lo..=j).filter_map(|k| span(v, k, cased)).find(|s| s.from + s.len == j + 1)
}

fn agree(a: Kind, b: Kind) -> bool {
    a == b
}

/// How sure we can be that a cue announces a correction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Force {
    /// "wait", "no": only when fenced off by pauses.
    Weak,
    /// "actually", "sorry".
    Mild,
    /// "no wait", "I mean", "or rather".
    Strong,
    /// "scratch that".
    Command,
}

/// A correction cue at token `i`: tokens used, and its force.
fn cue(v: View, i: usize) -> Option<(usize, Force)> {
    // Quick refusal.
    if !matches!(v.w(i), "actually" | "no" | "wait" | "sorry" | "i" | "or" | "scratch" | "strike" | "delete" | "make" | "oh" | "correction" | "rather" | "hold" | "hang" | "my" | "well") {
        return None;
    }
    let mut n = 0;
    let mut atoms = 0;
    let mut force = Force::Weak;
    while atoms < 6 {
        let k = i + n;
        if k >= v.0.len() || v.0[k].has(LOCK) || (n > 0 && v.0[k].gap.is_break()) {
            break;
        }
        let joined = v.flows(k) || v.w(k + 1) == "wait";
        let (m, f) = match (v.w(k), if joined { v.w(k + 1) } else { "" }) {
            ("i", "mean" | "meant") => (2, Force::Strong),
            ("or", "rather") => (2, Force::Strong),
            ("make", "that") => (2, Force::Mild),
            ("scratch" | "strike" | "delete", "that") => (2, Force::Command),
            ("my", "mistake" | "bad") => (2, Force::Mild),
            ("hold" | "hang", "on") => (2, Force::Weak),
            ("actually", _) => (1, Force::Mild),
            ("sorry", _) => (1, Force::Mild),
            ("correction", _) => (1, Force::Mild),
            ("rather", _) => (1, Force::Weak),
            ("no" | "wait", _) => (1, Force::Weak),
            ("oh" | "well", _) if n == 0 => (1, Force::Weak),
            _ => break,
        };
        if f == Force::Command {
            if !is_command(v, k, i) {
                break;
            }
            n += m;
            force = Force::Command;
            break;
        }
        let light = matches!(v.w(k), "oh" | "well");
        n += m;
        if !light {
            atoms += 1;
            force = if atoms >= 2 { Force::Strong } else { f };
        }
        // "I told them no. Wait, ...": that "no" was the end of a sentence, not a cue.
        if v.0[k + m - 1].ends_sentence() && !v.at_break(i) {
            break;
        }
        // "No wait time": a cue word that runs on into its noun is judged by what follows, not here.
    }
    if atoms == 0 && force != Force::Command {
        return None;
    }
    Some((n, force))
}

/// "scratch that" as an instruction, not "scratch that itch".
fn is_command(v: View, k: usize, first: usize) -> bool {
    let prev = v.back(k, 1);
    let that = &v.0[k + 1];
    let last = k + 2 >= v.0.len();
    let next = v.w(k + 2);
    let quiet = v.at_break(k) || k > first;
    if !v.at_break(k) && matches!(prev, "to" | "don't" | "not" | "never" | "can" | "could" | "you" | "please" | "should" | "would" | "will" | "i" | "we" | "they" | "let's" | "must" | "and" | "just" | "then" | "didn't" | "won't" | "can't" | "i'll" | "we'll" | "gonna" | "gotta" | "may" | "might" | "he" | "she" | "or" | "if") {
        return false;
    }
    if v.w(k) == "delete" {
        // A common real instruction ("delete that file"), so it must stand alone.
        let alone = that.breaks() || last;
        let plain = !v.0.iter().take(500).any(Tok::breaks);
        let hedged = v.0[..k].iter().rev().take(20).any(|t| matches!(t.low.as_str(), "if" | "when" | "find" | "see"));
        return alone && (v.at_start(k) && k > 0 || quiet && k > 0 && last || (plain && last && !hedged && k >= 3));
    }
    if last || that.breaks() {
        return true;
    }
    if matches!(next, "itch" | "off" | "from" | "out" | "surface" | "part" | "idea" | "line" | "one" | "last" | "balance" | "deal" | "chord" | "match" | "car" | "record" | "card" | "ticket" | "spot" | "area" | "with" | "item" | "section" | "word" | "sentence" | "name" | "bit" | "against" | "for" | "down" | "pose" | "tone") {
        return false;
    }
    // Without a pause we need something that can start over.
    quiet || subject(next) || det(next) || prep(next) || weekday(next) || crate::numbers::is_number_word(next) || next.starts_with(|c: char| c.is_ascii_digit()) || aux(next) || matches!(next, "let's" | "what" | "how" | "why" | "please" | "just" | "tomorrow" | "today" | "tonight" | "make" | "send" | "tell" | "ask" | "say" | "meet" | "call" | "go" | "get" | "put" | "come" | "thanks" | "hi" | "hello")
}

/// The replacement may be followed by more of the old sentence, but not by its own verb:
/// "I like Monday, actually Tuesday is better" corrects nothing.
fn settles(v: View, end: usize, kind: Kind) -> bool {
    if v.ends(end) {
        return true;
    }
    let next = v.w(end + 1);
    if matches!(next, "too" | "also" | "either" | "both" | "as") || verbish(next) || next.contains('\'') && !next.ends_with("'s") {
        return false;
    }
    if prep(next) || matches!(next, "and" | "or" | "if" | "because" | "so" | "but" | "instead" | "please" | "tomorrow" | "today" | "tonight" | "then" | "when" | "sharp" | "morning" | "afternoon" | "evening" | "night" | "that" | "next") {
        return true;
    }
    if kind == Kind::Number || kind == Kind::Ordinal || kind == Kind::Colour {
        // "actually 6 people" and then the clause ends or goes on with a small word.
        let e = end + 1;
        return v.ends(e) && !next.ends_with("ed") || matches!(v.w(e + 1), "and" | "at" | "on" | "in" | "for" | "to" | "from" | "with" | "by" | "if" | "or" | "tomorrow" | "today" | "please" | "per" | "each");
    }
    false
}

pub fn apply(doc: &mut Doc, cased: bool) {
    let toks = std::mem::take(&mut doc.toks);
    let v = View(&toks);
    if !(0..toks.len()).any(|i| matches!(v.w(i), "actually" | "wait" | "sorry" | "no" | "mean" | "meant" | "rather" | "scratch" | "strike" | "delete" | "make" | "correction" | "mistake" | "bad" | "on")) {
        doc.toks = toks;
        return;
    }
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut i = 0;
    while i < toks.len() {
        let done = match cue(v, i) {
            Some((n, Force::Command)) => command(doc, &mut out, v, i, n, cased),
            Some((n, force)) => replace(doc, &mut out, v, i, n, force, cased),
            None => None,
        };
        match done {
            Some(next) => i = next,
            None => {
                out.push(toks[i].clone());
                i += 1;
            }
        }
    }
    doc.toks = out;
}

/// Index in `out` where the sentence that is being spoken began. Looks back 80 words at most:
/// nothing here reaches further, and it keeps the work linear.
fn sentence_start(out: &[Tok]) -> usize {
    let mut k = out.len();
    let floor = k.saturating_sub(80);
    while k > floor {
        if k < out.len() && (out[k].gap.is_break() || out[k].has(ITEM)) || out[k - 1].ends_sentence() || out[k - 1].has(ITEM) {
            break;
        }
        k -= 1;
    }
    k
}

fn drop_from(doc: &mut Doc, out: &mut Vec<Tok>, k: usize) {
    for t in out.drain(k..) {
        if t.end > t.start {
            doc.cuts.push((t.start, t.end, Backtrack));
        }
    }
}

/// "Scratch that", "delete that".
fn command(doc: &mut Doc, out: &mut Vec<Tok>, v: View, i: usize, n: usize, cased: bool) -> Option<usize> {
    let after = i + n;
    let delete = v.w(after - 2) == "delete";
    for t in &v.0[i..after] {
        doc.cut(t, Backtrack);
    }
    let start_fresh = |next: usize| next;
    // The words before end in a full stop of their own: that whole sentence is what "that" means.
    let closed = out.last().is_some_and(Tok::ends_sentence);
    if closed {
        if let Some(p) = out.last() {
            let mark = p.mark();
            let len = out.len();
            // See the sentence as still open while looking for its start.
            out[len - 1].post.retain(|c| !is_terminal(c));
            let k = sentence_start(out);
            // "Meet at 2. Scratch that. 3."
            if !delete {
                if let Some(next) = typed(doc, out, v, i, after, Force::Command, cased, k) {
                    // It was a question before the correction, so it still is.
                    if let Some(p) = out.last_mut().filter(|p| mark.contains('?') && p.post == ".") {
                        p.post = "?".into();
                    }
                    return Some(next);
                }
            }
            if let Some(p) = out.last_mut() {
                p.post.push_str(&mark);
            }
            let k = k.min(out.len());
            drop_from(doc, out, k);
        }
        return Some(start_fresh(after));
    }
    let s = sentence_start(out);
    if !delete {
        if let Some(next) = typed(doc, out, v, i, after, Force::Command, cased, s) {
            return Some(next);
        }
        if let Some(k) = align(out, v, after, s, Force::Command, cased) {
            drop_from(doc, out, k);
            return Some(after);
        }
    }
    // Long speech without punctuation: go back one clause, not to the beginning.
    let mut k = s;
    if out.len() - s > 14 {
        let lo = out.len() - 14;
        k = (lo..out.len() - 1)
            .rev()
            .find(|&k| {
                let head = matches!(out[k].low.as_str(), "and" | "but" | "so" | "then" | "because") || k > 0 && out[k - 1].breaks();
                head && out.len() - k >= 3
            })
            .or_else(|| (lo..out.len() - 2).find(|&k| subject(&out[k].low) && out[k].low != "that"))
            .unwrap_or(s.max(lo));
    }
    drop_from(doc, out, k);
    if let Some(p) = out.last_mut() {
        if p.post == "," && after >= v.0.len() {
            p.post.clear();
        }
        // What was removed ended the utterance: let the earlier words keep their stop.
        if p.post.is_empty() && after >= v.0.len() && !p.has(LOCK) {
            p.post.push('.');
        }
    }
    Some(after)
}

fn replace(doc: &mut Doc, out: &mut Vec<Tok>, v: View, i: usize, n: usize, force: Force, cased: bool) -> Option<usize> {
    let after = i + n;
    if out.is_empty() || after >= v.0.len() {
        return None;
    }
    let before = out.last()?;
    let last = &v.0[after - 1];
    // "No wait time", "hold on to it", "wait 3 minutes".
    if force == Force::Weak && !(before.breaks() || v.0[i].has(CUT)) {
        return None;
    }
    if force == Force::Weak && !(last.breaks()) && v.w(i) != "no" {
        return None;
    }
    if matches!(before.low.as_str(), "there's" | "is" | "was" | "are" | "were" | "with" | "had" | "have" | "has" | "to" | "and" | "or" | "the" | "a" | "but" | "it's" | "i'm" | "am" | "so" | "very" | "really" | "can" | "will" | "would" | "that" | "what" | "if" | "when" | "of" | "not" | "say" | "said" | "didn't" | "don't" | "couldn't" | "won't" | "can't") && !before.breaks() {
        return None;
    }
    let trailing_off = |t: &Tok| t.post.contains("...") || t.post.contains('…');
    let closed = before.ends_sentence() && !trailing_off(before);
    // A question or an exclamation is finished; nobody corrects it with "actually".
    if closed && (before.post.contains(['?', '!']) || before.has(SPOKEN)) && force < Force::Strong {
        return None;
    }
    let mark = before.mark();
    let len = out.len();
    if closed {
        out[len - 1].post.retain(|c| !is_terminal(c));
    }
    let s = sentence_start(out);
    // With a full stop in between, only a bare fragment is a correction: "At 2. Actually, 3."
    let fragment = !closed || (after..v.0.len()).take(6).any(|k| v.ends(k) && (v.0[k].ends_sentence() || k + 1 == v.0.len()));
    if fragment {
        if let Some(next) = typed_checked(doc, out, v, i, after, force, cased, s, closed) {
            return Some(next);
        }
        // Across a full stop, or after a plain "no", only "the blue folder" for "the green folder".
        let strict = closed || force == Force::Weak;
        let force = if strict { Force::Mild } else { force };
        if !strict || last.breaks() && (det(v.w(after)) || prep(v.w(after)) || !subject(v.w(after)) && !aux(v.w(after)) && v.ends(after + 1)) {
            if let Some(k) = align(out, v, after, s, force, cased) {
                for t in &v.0[i..after] {
                    doc.cut(t, Backtrack);
                }
                let fenced = !closed && mark == ",";
                drop_from(doc, out, k);
                // "the blue chairs, I mean the green chairs, for the hall": the second comma goes too.
                if let Some(e) = (after..v.0.len().min(after + 6)).find(|&e| v.ends(e)).filter(|&e| fenced && v.0[e].post == "," && e + 1 < v.0.len()) {
                    out.extend(v.0[after..=e].iter().cloned());
                    if let Some(p) = out.last_mut() {
                        p.post.clear();
                    }
                    return Some(e + 1);
                }
                return Some(after);
            }
        }
    }
    if closed {
        let p = &mut out[len - 1];
        p.post.push_str(&mark);
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn typed_checked(doc: &mut Doc, out: &mut Vec<Tok>, v: View, i: usize, after: usize, force: Force, cased: bool, s: usize, closed: bool) -> Option<usize> {
    let before = out.len();
    let cuts = doc.cuts.len();
    let next = typed(doc, out, v, i, after, force, cased, s)?;
    if closed {
        // Undo is not possible here, so `typed` itself refuses anything but a whole fragment.
        debug_assert!(out.len() <= before + 8 && doc.cuts.len() >= cuts);
    }
    for t in &v.0[i..after] {
        doc.cut(t, Backtrack);
    }
    Some(next)
}

/// Same-kind replacement. Returns the next input token to read.
#[allow(clippy::too_many_arguments)]
fn typed(doc: &mut Doc, out: &mut Vec<Tok>, v: View, i: usize, mut after: usize, force: Force, cased: bool, s: usize) -> Option<usize> {
    if after >= v.0.len() || out.len() <= s {
        return None;
    }
    // "..., actually at 3"
    let mut lead = usize::from(matches!(v.w(after), "at" | "on" | "in" | "by" | "for" | "to" | "from" | "around" | "until" | "with" | "the") && v.flows(after));
    let y = span(v, after + lead, cased)?;
    let end = y.from + y.len - 1;
    // "make that 3 inches wide" has no number before it; "make that" wants a count.
    if v.w(i) == "make" && !matches!(y.kind, Kind::Number) {
        return None;
    }
    if v.w(i) == "sorry" && y.kind == Kind::Name && v.ends(end) {
        // "I can't make it, sorry, Sarah" is an apology.
        return None;
    }
    if !settles(v, end, y.kind) {
        return None;
    }
    let closed = i > 0 && v.0[i - 1].ends_sentence() && !v.0[i - 1].post.contains("...");
    if closed && !v.ends(end) {
        return None;
    }
    let o = View(out.as_slice());
    let top = out.len() - 1;
    // Names need more care than closed classes: "actually Sarah knows".
    if y.kind == Kind::Name && force < Force::Mild {
        return None;
    }

    // The old value: right before the cue, or earlier among other times and days.
    let mut old: Option<Span> = None;
    let mut j = top;
    while j > s && matches!(o.w(j), "instead" | "please" | "then" | "maybe" | "though") {
        j -= 1;
    }
    let mut steps = 0;
    loop {
        if let Some(x) = span_ending(o, j, s, cased) {
            if agree(x.kind, y.kind) {
                old = Some(x);
                break;
            }
            if x.from == s || steps > 3 || matches!(y.kind, Kind::Name | Kind::Colour | Kind::Person | Kind::Side) {
                break;
            }
            j = x.from - 1;
            // Step over the small word between two values: "Tuesday at 2".
            if matches!(o.w(j), "at" | "on" | "in" | "by" | "around" | "of" | "the" | "from") && j > s {
                j -= 1;
                if o.w(j) == "in" && j > s {
                    j -= 1;
                }
            }
            steps += 1;
            continue;
        }
        break;
    }
    // "two coffees, make that three": a count with its noun. The noun must be a plural, or the
    // word before the cue is not something that was counted ("one scratch sorry ten") and the
    // new number would not fit it either ("two coffee").
    if old.is_none() && y.kind == Kind::Number && y.len == y.core && v.ends(end) && plural(o.w(top)) && !matches!(v.w(y.from), "one" | "1") {
        for back in 1..=2 {
            if top < s + back || !(0..back).all(|k| noun_like(o.w(top - k))) || !(1..=back).all(|k| o.flows(top - k)) {
                break;
            }
            if let Some(x) = span_ending(o, top - back, s, cased).filter(|x| x.kind == Kind::Number && x.len == x.core && !matches!(o.w(x.from), "noon" | "midnight")) {
                old = Some(x);
                break;
            }
        }
    }
    // "Go right at the lights, I mean left": one side, one day or one colour in the sentence.
    if old.is_none() && force >= Force::Strong && lead == 0 && v.ends(end) && matches!(y.kind, Kind::Side | Kind::Day | Kind::Colour | Kind::Month) {
        let mut seen = (s.max(out.len().saturating_sub(12))..=top).filter_map(|k| span(o, k, cased)).filter(|x| x.kind == y.kind);
        old = seen.next().filter(|_| seen.next().is_none());
    }
    // "5 people, actually 6 people"
    let mut whole = false;
    if old.is_none() && y.kind == Kind::Number && noun_like(o.w(top)) && v.flows(end) && v.w(end + 1) == o.w(top) && top > s {
        old = span_ending(o, top - 1, s, cased).filter(|x| x.kind == Kind::Number);
        whole = old.is_some();
    }
    // "March 3rd, actually the 4th"
    if old.is_none() && y.kind == Kind::Ordinal {
        if let Some(m) = span_ending(o, top, s, cased).filter(|m| m.kind == Kind::Month && m.len > 1) {
            old = Some(Span { kind: Kind::Ordinal, from: m.from + 1, core: m.len - 1, len: m.len - 1 });
            if v.w(after) == "the" {
                doc.cut(&v.0[after], Backtrack);
                after += 1;
                lead = 0;
            }
        }
    }
    let x = old?;
    // "Tuesday at 2, actually Wednesday at 3": the new words cover everything the old ones did.
    if y.kind == Kind::Day && x.from + x.len - 1 < top && v.flows(end) {
        let k = end + 1 + usize::from(prep(v.w(end + 1)));
        if let (Some(a), Some(b)) = (span(v, k, cased), span_ending(o, top, s, cased)) {
            whole |= a.kind == b.kind;
        }
    }
    let same = (0..x.core.max(y.core)).all(|k| (k < x.core && k < y.core) && o.w(x.from + k) == v.w(y.from + k)) && x.len == y.len;
    let before_x = if x.from > s { o.w(x.from - 1) } else { "" };
    // "When I say Monday I mean Monday", "by soon I mean"
    if v.w(i) == "i" && (same || matches!(before_x, "say" | "said" | "says" | "saying")) {
        return None;
    }
    // "one actually two" where "one" is a pronoun, or a range "two or, actually, three"
    if x.kind == Kind::Number && matches!(before_x, "or" | "and" | "plus" | "minus" | "times") && force < Force::Strong {
        return None;
    }
    let adjacent = x.from + x.len - 1 == top;

    // A bare number keeps the old unit: "3 pm, actually 4", "$20, actually 30".
    let bare = y.kind == Kind::Number && y.len == y.core && y.core == 1 && v.w(y.from).bytes().all(|b| b.is_ascii_digit()) || y.kind == Kind::Number && y.len == y.core && cardinal(v, y.from).is_some();
    let mut dressed: Option<String> = None;
    if bare && y.core == 1 && x.core == 1 {
        let xt = &o.0[x.from].text;
        let d = v.0[y.from].text.clone();
        if d.bytes().all(|b| b.is_ascii_digit()) {
            for sign in ["$", "€", "£"] {
                if xt.starts_with(sign) {
                    dressed = Some(format!("{sign}{d}"));
                }
            }
            if xt.ends_with('%') {
                dressed = Some(format!("{d}%"));
            }
        }
    }
    let has_unit = x.len > x.core && bare && !whole;
    let mut from = x.from;
    // "for six, actually eight, at the place": the commas go with the old words.
    let fenced = i > 0 && v.0[i - 1].post == ",";
    let in_place = !whole && (!adjacent || has_unit);

    if !in_place {
        // Drop the old value and carry on with the new one.
        if (lead == 1 || y.kind == Kind::Day && matches!(v.w(y.from), "today" | "tomorrow" | "tonight" | "yesterday" | "next" | "this" | "last"))
            && from > s
            && matches!(o.w(from - 1), "at" | "on" | "in" | "by" | "for" | "to" | "from" | "around" | "until" | "with" | "the")
        {
            let same_lead = lead == 1 && (o.w(from - 1) == v.w(after) || o.w(from - 1) != "the");
            if lead == 0 && o.w(from - 1) == "on" || same_lead {
                from -= 1;
            }
        }
        let gap = out[from].gap;
        let first = out[from].flags & RAWSTART;
        drop_from(doc, out, from);
        // The new words are pushed here, so nothing later reads them twice.
        let to = y.from + y.len;
        for (k, t) in v.0[after..to].iter().enumerate() {
            let mut t = t.clone();
            if k == 0 {
                t.gap = gap;
                t.flags |= CUT | first;
            }
            if k == lead {
                if let Some(d) = &dressed {
                    t.set(d.clone(), Backtrack);
                }
            }
            out.push(t);
        }
        if fenced && v.0[to - 1].post == "," {
            if let Some(p) = out.last_mut() {
                p.post.clear();
            }
        }
        return Some(to);
    }

    // Put the new value where the old one was: "Tuesday at 2, actually Wednesday".
    let mut values: Vec<Tok> = v.0[y.from..y.from + y.core].to_vec();
    if !has_unit && y.len > y.core {
        values = v.0[y.from..y.from + y.len].to_vec();
    }
    let take = if has_unit { x.core } else { x.len };
    let a = out[x.from].clone();
    let z = out[x.from + take - 1].clone();
    let count = values.len();
    for (k, t) in values.iter_mut().enumerate() {
        t.start = if k == 0 { a.start } else { z.end };
        t.end = z.end;
        t.gap = if k == 0 { a.gap } else { Gap::Space };
        t.post.clear();
        t.pre.clear();
        t.kind = Some(Backtrack);
        t.flags &= !RAWSTART;
        if k == 0 {
            t.pre = a.pre.clone();
            t.flags |= a.flags & RAWSTART;
            if let Some(d) = &dressed {
                t.set(d.clone(), Backtrack);
            }
        }
        if k + 1 == count {
            t.post = z.post.clone();
        }
    }
    let last_of_y = &v.0[end];
    out.splice(x.from..x.from + take, values);
    for t in &v.0[after..=end] {
        doc.cut(t, Backtrack);
    }
    // The pause after the new value belongs to the words that stay.
    if let Some(p) = out.last_mut() {
        p.strip_marks();
        if !(fenced && last_of_y.post == ",") {
            p.post.push_str(&last_of_y.post);
        }
        p.flags |= last_of_y.flags & SPOKEN;
    }
    Some(end + 1)
}

/// Could be the thing that was counted.
fn noun_like(w: &str) -> bool {
    !w.is_empty() && !stopper(w) && w.chars().all(char::is_alphabetic) && unit(w).is_none()
}

fn plural(w: &str) -> bool {
    w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") && common(w) && !stopper(w) || matches!(w, "people" | "children" | "men" | "women")
}

fn stopper(w: &str) -> bool {
    det(w) || prep(w) || aux(w) || conj(w) || subject(w) || be(w) || verbish(w) || matches!(w, "not" | "me" | "him" | "us" | "them" | "ago" | "more" | "less" | "of")
}

/// Untyped replacement: the new words begin the way the old phrase did.
/// "at the office, no wait, at the cafe"; "we should go Monday, actually we should go Tuesday".
/// Returns where in `out` the old phrase starts.
fn align(out: &[Tok], v: View, after: usize, s: usize, force: Force, cased: bool) -> Option<usize> {
    if after >= v.0.len() || out.len() <= s {
        return None;
    }
    // The new clause.
    let mut e = after;
    while !v.ends(e) && e - after < 30 {
        e += 1;
    }
    let new = e + 1 - after;
    let adds = (after..=e).any(|k| matches!(v.w(k), "too" | "also" | "both" | "another" | "either"));
    if adds {
        return None;
    }
    let first = v.w(after);
    let lo = s.max(out.len().saturating_sub(25));
    let o = View(out);
    let prefix = |k: usize| {
        let mut n = 0;
        while k + n < out.len() && after + n <= e && o.w(k + n) == v.w(after + n) {
            n += 1;
        }
        n
    };
    let mut best: Option<(usize, usize)> = None;
    for k in (lo..out.len()).rev() {
        if o.w(k) == first && !out[k].has(LOCK) {
            let n = prefix(k);
            if best.is_none_or(|b| n > b.1) {
                best = Some((k, n));
            }
        }
    }
    let (k, n) = best?;
    let old = out.len() - k;
    if n == old && n >= new {
        return None;
    }
    // "day two, sorry, day three": same words, same kinds of value.
    if (2..=4).contains(&old) && after + old - 1 <= e && n < old && settles(v, after + old - 1, Kind::Number) {
        let kind = |w: View, j: usize| span(w, j, cased).map(|s| s.kind);
        if (n..old).all(|j| o.w(k + j) == v.w(after + j) || kind(o, k + j).is_some() && kind(o, k + j) == kind(v, after + j)) {
            return Some(k);
        }
    }
    let fragment = det(first) || prep(first);
    if fragment {
        // Same shape: "the red car" for "the blue car".
        // "the red box, sorry, the blue box on top": same length, same last word.
        if old >= 3 && after + old - 1 <= e && v.w(after + old - 1) == o.w(out.len() - 1) && old <= 5 && force >= Force::Mild {
            return Some(k);
        }
        // "under the mat, no, under the pot"
        if n >= 2 && old == new && old <= 5 && force >= Force::Mild {
            return Some(k);
        }
        // "the best of the lot, or rather the least bad": which "the"?
        if (s.max(out.len().saturating_sub(10))..k).any(|j| o.w(j) == first) {
            return None;
        }
        let shaped = old >= 2 && new >= 2 && old <= 5 && new <= 5 && old.abs_diff(new) <= 1;
        let verbs = (after + 1..=e).any(|k| verbish(v.w(k)) || subject(v.w(k)));
        return (shaped && !verbs && force >= Force::Strong).then_some(k);
    }
    let need = match force {
        Force::Command => 2,
        Force::Strong if v.w(after.saturating_sub(1)) != "mean" => 2,
        Force::Weak => return None,
        _ => 3,
    };
    // A restart must not lose more than it brings back.
    (n >= need && old <= new + 2 && (subject(first) || aux(first) || matches!(first, "let's" | "please" | "send" | "tell" | "ask" | "call" | "meet" | "can" | "could"))).then_some(k)
}
