//! Punctuation and layout said out loud: "comma", "new line", "open quote", "thumbs up emoji".
//! Every one of these is also an ordinary noun, so each has its own test for that.

use crate::lexicon::*;
use crate::token::*;
use crate::EditKind::{List, Punctuation};

#[derive(Clone, Copy, PartialEq)]
enum Cmd {
    /// Goes after the word before.
    Mark(&'static str),
    Dash,
    Hyphen,
    Break(Gap),
    Open(&'static str),
    Close(&'static str),
    /// A symbol with a space on both sides.
    Symbol(&'static str),
    Bullet,
}

/// The command at token `i`, and how many tokens it takes. Says nothing yet about nouns.
fn command(v: View, i: usize) -> Option<(Cmd, usize)> {
    let two = if v.flows(i) || matches!(v.0[i].post.as_str(), "") { v.w(i + 1) } else { "" };
    let three = if v.run(i, 3) { v.w(i + 2) } else { "" };
    Some(match (v.w(i), two) {
        ("comma", _) => (Cmd::Mark(","), 1),
        ("period", _) => (Cmd::Mark("."), 1),
        ("full", "stop") => (Cmd::Mark("."), 2),
        ("question", "mark") => (Cmd::Mark("?"), 2),
        ("exclamation", "mark" | "point") => (Cmd::Mark("!"), 2),
        ("semicolon", _) => (Cmd::Mark(";"), 1),
        ("semi", "colon") => (Cmd::Mark(";"), 2),
        ("colon", _) => (Cmd::Mark(":"), 1),
        ("ellipsis", _) => (Cmd::Mark("..."), 1),
        ("dot", "dot") if three == "dot" => (Cmd::Mark("..."), 3),
        ("em", "dash") => (Cmd::Symbol("—"), 2),
        ("en", "dash") => (Cmd::Symbol("–"), 2),
        ("dash", _) => (Cmd::Dash, 1),
        ("hyphen", _) => (Cmd::Hyphen, 1),
        ("newline", _) => (Cmd::Break(Gap::Line), 1),
        ("new", "line") => (Cmd::Break(Gap::Line), 2),
        ("new", "paragraph") => (Cmd::Break(Gap::Para), 2),
        ("open", "quote" | "quotes") => (Cmd::Open("\""), 2),
        ("close" | "end", "quote" | "quotes") => (Cmd::Close("\""), 2),
        ("unquote", _) => (Cmd::Close("\""), 1),
        ("open", "paren" | "parenthesis" | "parentheses" | "parens") => (Cmd::Open("("), 2),
        ("close", "paren" | "parenthesis" | "parentheses" | "parens") => (Cmd::Close(")"), 2),
        ("open", "bracket" | "brackets") => (Cmd::Open("["), 2),
        ("close", "bracket" | "brackets") => (Cmd::Close("]"), 2),
        ("ampersand", _) => (Cmd::Symbol("&"), 1),
        ("bullet", "point") => (Cmd::Bullet, 2),
        ("bullet", _) => (Cmd::Bullet, 1),
        _ => return None,
    })
}

fn trigger(w: &str) -> bool {
    matches!(
        w,
        "comma" | "period" | "full" | "question" | "exclamation" | "semicolon" | "semi" | "colon" | "ellipsis" | "dot" | "em" | "en" | "dash" | "hyphen" | "newline" | "new" | "open" | "close"
            | "end" | "unquote" | "ampersand" | "bullet" | "quote" | "emoji" | "slash" | "percent"
    )
}

/// Words that make the next word a noun: "the comma", "missing comma".
fn names_it(w: &str) -> bool {
    det(w) || matches!(w, "word" | "of" | "per" | "with" | "missing" | "extra" | "oxford" | "serial" | "trailing" | "second" | "last" | "first" | "next" | "add" | "remove" | "delete" | "insert" | "use" | "using" | "type" | "called" | "say" | "one" | "two" | "three" | "single" | "double" | "big" | "huge" | "little" | "and" | "or" | "as" | "than" | "without" | "need" | "needs" | "forgot" | "put" | "misplaced")
}

fn compound_after(w: &str) -> bool {
    matches!(w, "separated" | "delimited" | "key" | "splice" | "splices" | "character" | "symbol" | "button" | "keys" | "operator" | "usage" | "placement")
}

/// Is the command word at `i` (taking `n` tokens) an ordinary noun or verb here?
fn is_noun(v: View, i: usize, n: usize, cmd: Cmd, active: bool) -> bool {
    let prev = v.back(i, 1);
    let next = if v.flows(i + n - 1) { v.w(i + n) } else { "" };
    let alone = n == v.0.len();
    if alone {
        return false;
    }
    // A pause on both sides: the recogniser heard it as its own phrase.
    let fenced = v.at_break(i) && v.0[i + n - 1].breaks();
    match cmd {
        Cmd::Mark(m) => {
            if i == 0 {
                return true;
            }
            if compound_after(next) {
                return true;
            }
            match v.w(i) {
                "period" => period_is_noun(v, i, next, active),
                "colon" => names_it(prev) || matches!(next, "cancer" | "cleanse" | "surgery" | "polyps" | "health" | "screening" | "infection") || matches!(prev, "ascending" | "transverse" | "descending" | "sigmoid" | "irritable" | "human" | "his" | "her" | "upper" | "lower"),
                "full" => det(prev) || matches!(prev, "complete" | "sudden" | "screeching"),
                "dot" => false,
                _ => names_it(prev) && !fenced || matches!(m, "?" | "!") && matches!(next, "over" | "hanging" | "above" | "about") && det(v.back(i, 2)),
            }
        }
        Cmd::Dash => {
            i == 0
                || i + n >= v.0.len()
                || names_it(prev)
                || matches!(prev, "to" | "must" | "gotta" | "will" | "i" | "we" | "they" | "he" | "she" | "you" | "mad" | "meter" | "metre" | "yard" | "quick" | "should" | "can" | "could" | "then" | "let's" | "mrs" | "pebble" | "final")
                || matches!(next, "of" | "cam" | "cams" | "off" | "to" | "away" | "out" | "across" | "through" | "board" | "lights" | "home" | "into")
        }
        Cmd::Hyphen => {
            // "state hyphen of hyphen the hyphen art"
            let chain = v.back(i, 2) == "hyphen" || v.w(i + 2) == "hyphen";
            i == 0 || i + n >= v.0.len() || !chain && (names_it(prev) || compound_after(next))
        }
        Cmd::Break(g) => {
            let noun = det(prev) || matches!(prev, "brand" | "whole" | "entire" | "exciting" | "add" | "insert" | "start" | "begin" | "press" | "launch" | "launching" | "launched" | "of" | "with" | "for" | "per" | "announce" | "announced" | "create" | "is" | "are");
            noun && !fenced || (g == Gap::Line && matches!(next, "of" | "item" | "items" | "manager" | "character" | "characters" | "cinema")) || (g == Gap::Para && matches!(next, "about" | "of" | "for" | "in" | "should"))
        }
        // Brackets and quotes are checked in pairs.
        Cmd::Open(_) | Cmd::Close(_) => false,
        Cmd::Symbol("&") => i == 0 || i + n >= v.0.len() || names_it(prev),
        Cmd::Symbol(_) => i == 0 || i + n >= v.0.len() || names_it(prev),
        Cmd::Bullet => {
            let noun = det(prev) && !v.at_break(i)
                || matches!(prev, "bite" | "biting" | "bit" | "silver" | "magic" | "with" | "of" | "add" | "use" | "using" | "as" | "first" | "second" | "third" | "last" | "next" | "each" | "in" | "like" | "faster" | "to" | "rubber")
                || matches!(next, "train" | "trains" | "hole" | "holes" | "wound" | "wounds" | "journal" | "proof" | "points" | "list" | "lists" | "journaling" | "to" | "from" | "hit" | "was" | "is" | "format" | "form" | "missed");
            i + n >= v.0.len() || noun
        }
    }
}

fn period_is_noun(v: View, i: usize, next: &str, active: bool) -> bool {
    let prev = v.back(i, 1);
    if det(prev) {
        // "I like that period" ends a sentence; "during that period" does not.
        let span = matches!(v.back(i, 2), "during" | "over" | "in" | "within" | "throughout" | "from" | "after" | "before" | "since");
        return !matches!(prev, "that" | "this") || span || !active && (!v.ends(i) || prep(v.back(i, 2)));
    }
    // Kinds of period.
    let kind = matches!(
        prev,
        "time" | "trial" | "grace" | "notice" | "waiting" | "cooling" | "cooling-off" | "incubation" | "probation" | "probationary" | "transition" | "transitional" | "victorian" | "edwardian" | "medieval" | "modern" | "classical"
            | "romantic" | "colonial" | "historical" | "holding" | "vesting" | "gestation" | "rest" | "reporting" | "pay" | "billing" | "accounting" | "menstrual" | "long" | "short" | "brief" | "entire" | "whole" | "given"
            | "certain" | "particular" | "specific" | "extended" | "busy" | "quiet" | "difficult" | "rough" | "tough" | "dark" | "golden" | "interwar" | "postwar" | "tudor" | "georgian" | "renaissance" | "baroque"
            | "jurassic" | "cretaceous" | "triassic" | "permian" | "edo" | "meiji" | "regency" | "roman" | "byzantine" | "ottoman" | "year" | "month" | "week" | "day" | "hour" | "minute" | "study" | "free" | "lunch" | "class"
            | "prep" | "exam" | "lock-in" | "warranty" | "guarantee" | "retention" | "coverage" | "payment" | "enrollment" | "return" | "refund" | "subscription" | "contract" | "growth" | "recovery" | "adjustment"
            | "settling" | "test" | "testing" | "review" | "comment" | "blackout" | "off-peak" | "peak" | "holiday" | "honeymoon" | "observation" | "heavy" | "late" | "missed" | "first" | "second" | "third" | "fourth" | "last"
            | "next" | "previous" | "same" | "one" | "stone" | "ice" | "neolithic" | "stressful" | "fixed" | "limited" | "initial" | "financial" | "fiscal" | "tax" | "bronze" | "sample" | "forecast" | "of" | "per" | "another" | "every"
    ) || prev.ends_with("-day") || prev.ends_with("-week") || prev.ends_with("-month") || prev.ends_with("-year") || prev.ends_with("-hour");
    if kind {
        // "see you next week period" is the mark; "a two week period" and "the first period" are not.
        let bare_time = matches!(prev, "week" | "month" | "year" | "day" | "hour" | "minute" | "time" | "first" | "second" | "third" | "last" | "next" | "lunch" | "class" | "test" | "review" | "return" | "free" | "late" | "contract" | "payment" | "one" | "same" | "holiday" | "long");
        let led = (2..=4).any(|k| i >= k && (det(v.w(i - k)) && !matches!(v.w(i - k), "this" | "that" | "no") || crate::numbers::is_number_word(v.w(i - k)) || v.w(i - k).bytes().all(|b| b.is_ascii_digit()) && !v.w(i - k).is_empty()));
        return !bare_time || (led && !(active && v.ends(i)));
    }
    if matches!(next, "of" | "when" | "where" | "during" | "in" | "drama" | "dramas" | "piece" | "pieces" | "pain" | "pains" | "cramps" | "furniture" | "costume" | "costumes" | "instruments" | "between" | "from" | "is" | "was" | "ended" | "ends" | "has" | "lasted" | "will" | "begins" | "began" | "tracker" | "that" | "which" | "to" | "for") {
        // A noun phrase before it: "the lockdown period was", not "call me tomorrow period is".
        return (2..=4).any(|k| i >= k && det(v.w(i - k))) || matches!(next, "of" | "drama" | "dramas" | "piece" | "pieces" | "cramps" | "pains" | "tracker" | "costume" | "ended" | "lasted" | "began");
    }
    // "during the lockdown period"
    for k in 2..=5 {
        if i < k + 1 || v.0[i - k + 1..i].iter().any(|t| t.breaks()) {
            break;
        }
        if det(v.w(i - k)) {
            return matches!(v.w(i - k - 1), "during" | "over" | "throughout" | "within") || (k == 2 && v.0[i - 1].first_upper()) || (k == 2 && prev.ends_with("ian") && !active);
        }
    }
    false
}

/// Emoji by the names people use for them. The word "emoji" must follow.
fn emoji(name: &str) -> Option<&'static str> {
    Some(match name {
        "smiley" | "smiley face" | "smiling" | "smiling face" | "smile" | "happy" | "happy face" => "😊",
        "laughing" | "laugh" | "crying laughing" | "laughing crying" | "tears of joy" | "lol" => "😂",
        "rolling on the floor laughing" | "rofl" => "🤣",
        "crying" | "sobbing" => "😭",
        "sad" | "sad face" | "frowning" => "😢",
        "heart" | "red heart" | "love" => "❤️",
        "broken heart" => "💔",
        "heart eyes" => "😍",
        "kiss" | "kissing" | "blowing a kiss" => "😘",
        "wink" | "winking" | "winky face" | "winking face" => "😉",
        "thumbs up" | "thumb up" => "👍",
        "thumbs down" => "👎",
        "clapping" | "clapping hands" | "clap" | "applause" => "👏",
        "praying" | "praying hands" | "prayer hands" | "folded hands" | "prayer" => "🙏",
        "raised hands" | "raising hands" => "🙌",
        "wave" | "waving" | "waving hand" => "👋",
        "ok" | "okay" | "ok hand" => "👌",
        "muscle" | "flexed bicep" | "strong" | "flex" => "💪",
        "handshake" => "🤝",
        "fingers crossed" | "crossed fingers" => "🤞",
        "fire" | "flame" => "🔥",
        "party" | "party popper" | "tada" | "celebration" | "confetti" => "🎉",
        "rocket" | "rocket ship" => "🚀",
        "star" => "⭐",
        "sparkles" | "sparkle" => "✨",
        "check mark" | "checkmark" | "check" | "tick" | "green check" => "✅",
        "cross mark" | "red x" => "❌",
        "warning" => "⚠️",
        "hundred" | "one hundred" | "100" => "💯",
        "eyes" => "👀",
        "thinking" | "thinking face" => "🤔",
        "shrug" | "shrugging" => "🤷",
        "facepalm" => "🤦",
        "sunglasses" | "cool" => "😎",
        "angry" | "angry face" | "mad" => "😠",
        "surprised" | "shocked" => "😮",
        "skull" => "💀",
        "coffee" => "☕",
        "pizza" => "🍕",
        "beer" => "🍺",
        "cake" | "birthday cake" => "🎂",
        "sun" => "☀️",
        "light bulb" | "lightbulb" | "idea" => "💡",
        "money" | "money bag" => "💰",
        "dog" => "🐶",
        "cat" => "🐱",
        "poop" | "poo" => "💩",
        "clown" => "🤡",
        "robot" => "🤖",
        "brain" => "🧠",
        "pin" | "pushpin" => "📌",
        "calendar" => "📅",
        _ => return None,
    })
}

pub fn apply(doc: &mut Doc, code: bool) {
    if !doc.toks.iter().any(|t| trigger(&t.low)) {
        return;
    }
    let toks = std::mem::take(&mut doc.toks);
    let v = View(&toks);

    // First pass: find commands. `plan[i]` is what happens at token i.
    let mut plan: Vec<Option<(Cmd, usize)>> = vec![None; toks.len()];
    let mut active = false;
    for round in 0..2 {
        let mut i = 0;
        while i < toks.len() {
            if !trigger(&toks[i].low) || toks[i].has(LOCK) {
                i += 1;
                continue;
            }
            match command(v, i) {
                Some((c, n)) if (i..i + n).all(|k| k < toks.len() && !toks[k].has(LOCK) && (k == i || toks[k].pre.is_empty())) && !is_noun(v, i, n, c, active) => {
                    // "period" is the doubtful one; other commands nearby tip the balance.
                    if round == 0 && (v.w(i) != "period" || i + 1 == toks.len()) && !matches!(c, Cmd::Bullet) {
                        active = true;
                    }
                    plan[i] = Some((c, n));
                    i += n;
                }
                _ => {
                    plan[i] = None;
                    i += 1;
                }
            }
        }
    }
    pair_up(v, &mut plan);
    let bullets = plan.iter().flatten().filter(|(c, _)| *c == Cmd::Bullet).count();

    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut open: Option<(String, usize)> = None;
    let mut gap: Option<Gap> = None;
    let mut glue: Option<String> = None;
    let mut lower_next = false;
    let mut i = 0;
    while i < toks.len() {
        if let Some((c, n)) = plan[i] {
            let last = &toks[i + n - 1];
            match c {
                Cmd::Bullet if bullets < 2 && !(v.at_break(i) || gap.is_some()) => {}
                Cmd::Mark(m) => {
                    if out.is_empty() {
                        // Nothing to hang the mark on. A lone "comma" types one; otherwise keep the words.
                        if n == toks.len() {
                            let mut t = Doc::merge(&toks, i, n, m, Punctuation);
                            t.post.clear();
                            t.flags |= SYM | SPOKEN;
                            doc.toks = vec![t];
                            return;
                        }
                    } else {
                        for t in &toks[i..i + n] {
                            doc.cut(t, Punctuation);
                        }
                        if let Some(p) = out.last_mut() {
                            if p.has(ITEM) {
                                // "bullet comma" makes no sense; drop it.
                            } else {
                                // Two marks in a row: "question mark exclamation mark" keeps both.
                                if p.has(SPOKEN) && p.ends_sentence() && matches!(m, "!" | "?") {
                                    p.post.push_str(m);
                                } else {
                                    p.put_mark(m);
                                }
                                p.flags |= SPOKEN;
                            }
                        }
                        carry_close(&mut out, last);
                        lower_next = !matches!(m, "." | "?" | "!");
                        i += n;
                        continue;
                    }
                }
                Cmd::Break(g) => {
                    for t in &toks[i..i + n] {
                        doc.cut(t, Punctuation);
                    }
                    // "Dear team," and "Best regards," keep theirs.
                    let line = out.iter().rposition(|t| t.gap.is_break()).unwrap_or(0).max(out.len().saturating_sub(5));
                    let greeting = out.get(line).is_some_and(|t| matches!(t.low.as_str(), "dear" | "hi" | "hello" | "hey" | "best" | "kind" | "regards" | "thanks" | "cheers" | "sincerely" | "yours" | "warm" | "good" | "many"));
                    let g = match gap {
                        Some(x) if x.is_break() => Gap::Para,
                        _ => g,
                    };
                    gap = Some(g);
                    if let Some(p) = out.last_mut() {
                        // "First point. New line." The recogniser's comma before the break goes.
                        if p.post == "," && !p.has(SPOKEN) && !greeting {
                            p.post.clear();
                        }
                    }
                    lower_next = false;
                    i += n;
                    continue;
                }
                Cmd::Open(q) => {
                    let (s, from) = open.take().unwrap_or((String::new(), toks[i].start));
                    open = Some((s + q, from));
                    if let Some(p) = out.last_mut() {
                        // The recogniser's pause before a quote: keep a comma, drop a full stop it invented.
                        if q == "(" && p.post == "," && !p.has(SPOKEN) {
                            p.post.clear();
                        }
                    }
                    // The words join the next token, so they are covered by its range.
                    i += n;
                    continue;
                }
                Cmd::Close(q) => {
                    if let Some(p) = out.last_mut() {
                        for t in &toks[i..i + n] {
                            doc.cut(t, Punctuation);
                        }
                        // A pause before "close quote" is not part of the quotation.
                        if !p.has(SPOKEN) && matches!(p.post.as_str(), "," | ".") {
                            p.post.clear();
                        }
                        p.post.push_str(q);
                        let after = last.mark();
                        if !after.is_empty() && !p.ends_sentence() {
                            p.post.push_str(&after);
                        }
                        i += n;
                        continue;
                    }
                }
                Cmd::Hyphen if joins(&plan, &toks, i + n, &out) && gap.is_none() && open.is_none() => {
                    glue = Some("-".to_string());
                    i += n;
                    continue;
                }
                Cmd::Dash | Cmd::Symbol(_) => {
                    let s = match c {
                        Cmd::Symbol(s) => s,
                        _ if code => "-",
                        _ => "–",
                    };
                    if let Some(p) = out.last_mut() {
                        if !p.has(SPOKEN) && matches!(p.post.as_str(), "," | ".") {
                            p.post.clear();
                        }
                    }
                    let mut t = Doc::merge(&toks, i, n, s, Punctuation);
                    t.post.clear();
                    t.flags |= SYM | SPOKEN;
                    t.gap = gap.take().unwrap_or(t.gap);
                    out.push(t);
                    lower_next = true;
                    i += n;
                    continue;
                }
                Cmd::Bullet => {
                    let mut t = Doc::merge(&toks, i, n, "-", List);
                    t.post.clear();
                    t.flags |= ITEM | SYM;
                    t.gap = gap.take().unwrap_or(Gap::Line).max(Gap::Line);
                    out.push(t);
                    lower_next = false;
                    i += n;
                    continue;
                }
                _ => {}
            }
        }
        let mut t = toks[i].clone();
        let mut used = 1;
        if t.low == "emoji" && !t.has(LOCK) {
            if let Some((n, e)) = emoji_before(v, i, &out) {
                for _ in 1..n {
                    out.pop();
                }
                let first = out.pop();
                let mut e = Doc::merge(&toks, i + 1 - n - 1, n + 1, e, Punctuation);
                if let Some(f) = first {
                    e.gap = f.gap;
                    e.start = f.start;
                }
                e.flags |= SYM;
                // "thumbs up emoji." needs no full stop of its own.
                e.post.retain(|c| !matches!(c, '.' | ','));
                if t.post.contains('.') {
                    if let Some(p) = out.last_mut() {
                        if !p.has(SYM) && p.post.is_empty() && !n_is_all(&out) {
                            e.flags |= CUT;
                        }
                    }
                }
                out.push(e);
                i += 1;
                continue;
            }
        }
        if let Some((s, used_words)) = quote_unquote(v, i) {
            // "quote unquote expert"
            for x in &toks[i..i + used_words] {
                doc.cut(x, Punctuation);
            }
            t = toks[i + used_words].clone();
            t.gap = toks[i].gap;
            t.pre.insert_str(0, s);
            let at = t.post.find(is_mark).unwrap_or(t.post.len());
            t.post.insert_str(at, s);
            t.kind = Some(Punctuation);
            used += used_words;
        } else if t.low == "slash" && !t.has(LOCK) && joins(&plan, &toks, i + 1, &out) && gap.is_none() && open.is_none() && slash_pair(v.back(i, 1), v.w(i + 1)) && v.run(i - 1, 3) {
            glue = Some("/".to_string());
            i += 1;
            continue;
        } else if t.low == "percent" && v.flows(i) && v.w(i + 1) == "sign" && v.back(i, 1).ends_with(|c: char| c.is_ascii_digit()) {
            // A suffix: no following word is joined.
            if let Some(p) = out.last_mut() {
                p.end = toks[i + 1].end;
                p.text.push('%');
                p.low.push('%');
                p.post = toks[i + 1].post.clone();
                p.flags |= LOCK;
                p.kind = Some(Punctuation);
            }
            i += 2;
            continue;
        }
        if let Some(g) = glue.take() {
            if let Some(p) = out.last_mut() {
                p.text = format!("{}{g}{}", p.text, t.text);
                p.low = lower(&p.text);
                p.end = t.end;
                p.post = t.post.clone();
                p.kind = Some(Punctuation);
                i += used;
                continue;
            }
        }
        if let Some(g) = gap.take() {
            t.gap = g.max(if t.gap.is_break() { t.gap } else { Gap::None });
            t.flags |= CUT;
        }
        if let Some((q, from)) = open.take() {
            t.pre.insert_str(0, &q);
            t.start = from;
            t.kind = Some(Punctuation);
        }
        if std::mem::take(&mut lower_next) && t.has(RAWSTART) && !t.has(LOCK) {
            t.flags |= CUT;
        }
        out.push(t);
        i += used;
    }
    doc.tail = gap.unwrap_or(Gap::None);
    if out.is_empty() && doc.tail.is_break() {
        // Only "new line" was said.
        doc.toks = out;
        return;
    }
    doc.toks = out;
}

/// Can a hyphen or slash join the last word to token `next`? Both must be plain words.
fn joins(plan: &[Option<(Cmd, usize)>], toks: &[Tok], next: usize, out: &[Tok]) -> bool {
    let word = |t: &Tok| !t.has(SYM | ITEM | SNIP);
    out.last().is_some_and(|p| word(p) && p.post.is_empty()) && toks.get(next).is_some_and(|t| word(t) && t.pre.is_empty() && plan[next].is_none())
}

fn n_is_all(out: &[Tok]) -> bool {
    out.is_empty()
}

/// Closing quotes or brackets stuck to a command word move to the word before it.
fn carry_close(out: &mut [Tok], last: &Tok) {
    let close: String = last.post.chars().filter(|c| !is_mark(*c)).collect();
    if let (false, Some(p)) = (close.is_empty(), out.last_mut()) {
        p.post.push_str(&close);
    }
}

/// Opening and closing commands only count in pairs; "open quotes" alone stays as words.
fn pair_up(v: View, plan: &mut [Option<(Cmd, usize)>]) {
    let mut stack: Vec<(usize, &'static str)> = Vec::new();
    let mut keep = vec![false; plan.len()];
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    // "quote ... unquote" opens with the bare word.
    let mut bare: Option<usize> = None;
    let mut found: Vec<usize> = Vec::new();
    for i in 0..plan.len() {
        if v.w(i) == "quote" && plan[i].is_none() && (i == 0 || !matches!(v.w(i - 1), "open" | "close" | "end")) && v.w(i + 1) != "unquote" {
            bare = Some(i);
        }
        match plan[i] {
            Some((Cmd::Open(q), n)) if i + n < plan.len() => stack.push((i, q)),
            Some((Cmd::Close(q), _)) => {
                let want = match q {
                    ")" => "(",
                    "]" => "[",
                    q => q,
                };
                if let Some((o, _)) = stack.pop().filter(|(o, x)| *x == want && i > o + 2 && i - o < 200) {
                    pairs.push((o, i));
                } else if let Some(b) = bare.take().filter(|b| q == "\"" && i > b + 1 && i - b < 40) {
                    found.push(b);
                    pairs.push((b, i));
                }
            }
            _ => {}
        }
    }
    for b in found {
        plan[b] = Some((Cmd::Open("\""), 1));
    }
    // Inner pairs come first, so an opening may be followed by one already accepted.
    for (o, c) in pairs {
        let next = o + plan[o].map_or(1, |p| p.1);
        let word = v.0.get(next).is_some_and(|t| !t.has(SYM | ITEM));
        if next < c && word && (plan[next].is_none() || matches!(plan[next], Some((Cmd::Open(_), _))) && keep[next]) {
            keep[o] = true;
            keep[c] = true;
        }
    }
    for (i, p) in plan.iter_mut().enumerate() {
        if matches!(p, Some((Cmd::Open(_) | Cmd::Close(_), _))) && !keep[i] {
            *p = None;
        }
    }
}

fn quote_unquote(v: View, i: usize) -> Option<(&'static str, usize)> {
    (v.w(i) == "quote" && v.w(i + 1) == "unquote" && i + 2 < v.0.len() && !v.0[i + 2].has(LOCK | SYM)).then_some(("\"", 2))
}

fn slash_pair(a: &str, b: &str) -> bool {
    matches!((a, b), ("and", "or") | ("he", "she") | ("his", "her") | ("him", "her") | ("she", "he") | ("yes", "no") | ("on", "off") | ("true", "false") | ("either", "or") | ("she", "her") | ("he", "him") | ("they", "them") | ("24", "7"))
}

/// The longest emoji name that ends right before token `i`, if the words are still in `out`.
fn emoji_before(v: View, i: usize, out: &[Tok]) -> Option<(usize, &'static str)> {
    let mut best = None;
    let mut name = String::new();
    for n in 1..=5 {
        if n > i || n > out.len() || !v.flows(i - n) || out[out.len() - n].start != v.0[i - n].start || v.0[i - n].has(LOCK) {
            break;
        }
        name = if n == 1 { v.w(i - 1).to_string() } else { format!("{} {name}", v.w(i - n)) };
        if let Some(e) = emoji(&name) {
            best = Some((n, e));
        }
    }
    let (n, e) = best?;
    // "I love the heart emoji", "send a thumbs up emoji"
    let lead = v.back(i - n, 1);
    if n < i + 1 && i > n && (det(lead) || matches!(lead, "with" | "of" | "use" | "using" | "called" | "add" | "or" | "and" | "red" | "blue" | "green")) && v.flows(i - n - 1) {
        return None;
    }
    Some((n, e))
}
