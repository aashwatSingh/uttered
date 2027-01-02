//! What stands between a model and the person who trusts the notes.
//!
//! 1. Place: a point names lines of the part it was made from, and is about what they say.
//! 2. Facts: every number, date and name in it was said in those lines. If not, the words as
//!    they were said stand in its place. A quote cannot be made up.
//! 3. Kind: what was put off, a joke, done already or only a maybe is no decision and no
//!    task, and a question is open only if somebody says so.
//! 4. Second thoughts: the model is asked about each point that is left, and must be sure.
//!
//! No part is enough alone. On real meetings, words like "let's" and "we will" found 48
//! decisions of which one or two were real, and the model's first answer calls half of what
//! is said a task.

use crate::lang::{Cues, Lang};
use crate::prompt::{Answer, Kind, Point};
use crate::turns::Turn;
use crate::{Item, Side, Written};
use std::collections::HashSet;
use std::ops::Range;

#[derive(Debug, Clone)]
struct Kept {
    text: String,
    owner: Option<String>,
    due: Option<String>,
    at: Vec<usize>,
}

#[derive(Debug, Default)]
pub struct Found {
    about: Vec<String>,
    decisions: Vec<Kept>,
    actions: Vec<Kept>,
    questions: Vec<Kept>,
}

/// Lower case words with a blank on both sides of each, apostrophes kept.
fn plain(text: &str) -> String {
    let mut out = String::from(" ");
    for c in text.chars().map(|c| if c == '\u{2019}' { '\'' } else { c }).flat_map(char::to_lowercase) {
        if c.is_alphanumeric() || c == '\'' {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

fn has(text: &str, cues: &[&str]) -> bool {
    let text = plain(text);
    cues.iter().any(|c| if c.starts_with('\'') || c.ends_with('\'') { text.contains(c) } else { text.contains(&format!(" {c} ")) })
}

/// Scripts that put no blanks between words.
fn unspaced(c: char) -> bool {
    matches!(c as u32, 0x0E00..=0x0E7F | 0x3040..=0x30FF | 0x3400..=0x9FFF | 0xAC00..=0xD7AF)
}

/// What a text is about: the beginnings of its words, so "refund" meets "refunds".
fn gist(text: &str, cues: &Cues) -> HashSet<String> {
    let mut out = HashSet::new();
    for w in plain(text).split_whitespace() {
        let letters: Vec<char> = w.chars().collect();
        if letters.iter().any(|c| unspaced(*c)) {
            out.extend(letters.windows(2).map(|p| p.iter().collect()));
        } else if letters.len() >= 3 && !cues.common.contains(&w) && !w.contains('\'') && !letters[0].is_ascii_digit() {
            out.insert(letters.iter().take(5).collect());
        }
    }
    out
}

fn share(of: &HashSet<String>, in_: &HashSet<String>) -> f32 {
    if of.is_empty() { 1.0 } else { of.intersection(in_).count() as f32 / of.len() as f32 }
}

/// Nobody settles something or takes a task in more words than this. Longer ones are retellings.
const LONGEST: usize = 170;

const SMALL: &[&str] = &[
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen",
    "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
];
const ORDINAL: &[&str] = &[
    "zeroth", "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth", "eleventh", "twelfth",
    "thirteenth", "fourteenth", "fifteenth", "sixteenth", "seventeenth", "eighteenth", "nineteenth",
];
const TENS: &[(&str, &str)] = &[
    ("twenty", "twentieth"), ("thirty", "thirtieth"), ("forty", "fortieth"), ("fifty", "fiftieth"), ("sixty", "sixtieth"),
    ("seventy", "seventieth"), ("eighty", "eightieth"), ("ninety", "ninetieth"),
];

/// The number a text begins with, in one way of writing, and its length: "2,500" is "2500"
/// and "12,50" is "12.5". The comma and the dot are both used for both.
fn figure(text: &str) -> Option<(String, usize)> {
    let digits = |t: &str| t.bytes().take_while(u8::is_ascii_digit).count();
    let mut len = digits(text);
    let mut parts = vec![text.get(..len).filter(|d| !d.is_empty())?];
    let mut marks = vec![];
    while let Some(mark) = text[len..].chars().next().filter(|c| matches!(c, '.' | ',')) {
        let more = digits(&text[len + 1..]);
        if more == 0 {
            break;
        }
        parts.push(&text[len + 1..][..more]);
        marks.push(mark);
        len += 1 + more;
    }
    // Groups of three are thousands, whatever is between them. Another mark after them, or
    // another length, begins what is behind the point.
    let thousands = |upto: usize| parts[0].len() <= 3 && parts[0] != "0" && parts[1..upto].iter().all(|p| p.len() == 3) && marks[..upto - 1].iter().all(|m| *m == marks[0]);
    let n = parts.len();
    let whole = match n {
        1 => parts[0].to_string(),
        _ if thousands(n) => parts.concat(),
        _ if n == 2 || thousands(n - 1) && marks[n - 2] != marks[0] => {
            let behind = parts[n - 1].trim_end_matches('0');
            parts[..n - 1].concat() + if behind.is_empty() { "" } else { "." } + behind
        }
        // "1.2.3" is a version or a date.
        _ => parts.join("."),
    };
    Some((whole, len))
}

/// Every number in a text, however it is written. Words are read in English only;
/// in other languages a number spelt in another way ends in a quote, which is fine.
fn numbers(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut words = String::new();
    let (mut rest, mut in_word) = (text, false);
    while let Some(c) = rest.chars().next() {
        let found = if in_word { None } else { figure(rest) };
        let len = found.as_ref().map_or(c.len_utf8(), |f| f.1);
        words.push_str(&rest[..len]);
        out.extend(found.map(|f| f.0));
        in_word = c.is_alphanumeric();
        rest = &rest[len..];
    }
    let mut tens = None::<u64>;
    let mut before = None::<String>;
    let mut point = false;
    for w in plain(&words).split_whitespace() {
        let small = SMALL.iter().chain(ORDINAL).position(|s| *s == w).map(|i| (i % SMALL.len()) as u64);
        let ten = TENS.iter().position(|(a, b)| *a == w || *b == w).map(|i| (i as u64 + 2) * 10);
        let big = match w {
            "hundred" | "hundreds" => Some(100),
            "thousand" | "thousands" => Some(1_000),
            "million" | "millions" => Some(1_000_000),
            _ => None,
        };
        let now = match (tens, small) {
            (Some(t), Some(s @ 1..=9)) => {
                out.remove(&t.to_string());
                Some((t + s).to_string())
            }
            _ => small.or(ten).or(big).map(|n| n.to_string()),
        };
        // "three point five"
        let now = match (now, before.take()) {
            (Some(n), Some(whole)) if point => {
                out.remove(&whole);
                Some(format!("{whole}{}{n}", if whole.contains('.') { "" } else { "." }))
            }
            (None, Some(whole)) if w == "point" => {
                (before, point, tens) = (Some(whole), true, None);
                continue;
            }
            (now, _) => now,
        };
        point = point && now.is_some();
        out.extend(now.clone());
        (before, tens) = (now, ten);
    }
    // "one" and "first" are hardly ever numbers.
    out.remove("1");
    out
}

/// Numbers, dates and names in `text` that `said` does not have.
fn made_up(text: &str, said: &str, lang: Lang) -> Vec<String> {
    let cues = lang.cues();
    let mut bad: Vec<String> = numbers(text).difference(&numbers(said)).cloned().collect();
    bad.extend(cues.dates.iter().filter(|d| has(text, &[d]) && !has(said, &[d])).map(|d| d.to_string()));
    if lang != Lang::German {
        // A capital inside a sentence is a name. (In German it is any noun.)
        let known = plain(said) + &spelt_out(said);
        let mut start = true;
        for w in text.split_whitespace() {
            let bare = w.trim_matches(|c: char| !c.is_alphanumeric());
            let first = bare.chars().next();
            if !start && first.is_some_and(char::is_uppercase) && !matches!(bare, "You" | "Them" | "I") {
                let low: String = bare.to_lowercase().chars().take(5).collect();
                if !known.contains(&format!(" {low}")) && !bare.to_lowercase().starts_with("i'") {
                    bad.push(bare.into());
                }
            }
            start = w.ends_with(['.', '!', '?', ':']);
        }
    }
    bad
}

/// "T V" as "tv": a recogniser writes letters apart, a model puts them together.
fn spelt_out(text: &str) -> String {
    let mut out = String::from(" ");
    for w in plain(text).split_whitespace() {
        if w.chars().count() > 1 && !out.ends_with(' ') {
            out.push(' ');
        } else if w.chars().count() == 1 {
            out.push_str(w);
        }
    }
    out.push(' ');
    out
}

/// A dot does not end a sentence inside a number, after a title or a single letter, or, where
/// that is how "19th" is written, after a small number.
fn sentences(text: &str, lang: Lang) -> impl Iterator<Item = &str> {
    const SHORT: &[&str] = &["dr", "mr", "mrs", "ms", "prof", "st", "vs", "approx", "bzw", "ca", "nr", "hr", "fr", "sra", "sr", "mme"];
    let ordinal = matches!(lang, Lang::German | Lang::Other);
    let (mut out, mut from) = (vec![], 0);
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        let ends = match c {
            '?' | '!' | '。' | '？' | '！' => true,
            '.' if end == text.len() => true,
            '.' if text[end..].starts_with(char::is_whitespace) => {
                let word = text[..i].rsplit(|c: char| !c.is_alphanumeric()).next().unwrap_or_default().to_lowercase();
                let letter = word.chars().count() == 1 && word.chars().all(char::is_alphabetic) && word != "i";
                let small = ordinal && word.len() <= 2 && word.parse::<u8>().is_ok();
                !letter && !small && !SHORT.contains(&word.as_str())
            }
            _ => false,
        };
        if ends {
            out.push(&text[from..end]);
            from = end;
        }
    }
    out.push(&text[from..]);
    out.into_iter().map(str::trim).filter(|s| !s.is_empty())
}

/// The sentence nearest to the point, and how many of its words it has.
fn nearest<'a>(text: &str, at: &[usize], turns: &'a [Turn], lang: Lang) -> (&'a str, usize) {
    let cues = lang.cues();
    let want = gist(text, cues);
    let mut best = ("", 0);
    for s in at.iter().flat_map(|i| sentences(&turns[*i].text, lang)) {
        let n = gist(s, cues).intersection(&want).count();
        if n > best.1 || best.0.is_empty() {
            best = (s, n);
        }
    }
    best
}

fn alike(a: &str, b: &str, cues: &Cues) -> bool {
    let (a, b) = (gist(a, cues), gist(b, cues));
    let (small, large) = if a.len() < b.len() { (&a, &b) } else { (&b, &a) };
    !small.is_empty() && share(small, large) >= 0.7
}

fn near(a: &[usize], b: &[usize]) -> bool {
    a.iter().any(|i| b.contains(i))
}

fn claim(k: &Kept) -> String {
    let due = k.due.as_deref().map(|d| format!(" ({d})")).unwrap_or_default();
    format!("{}: {}{due}", k.owner.as_deref().unwrap_or("Nobody took it yet"), k.text)
}

fn starts_big(text: &str) -> String {
    let mut c = text.trim().chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

impl Found {
    /// `sure` asks the model about one point again. It is asked last: it takes the longest.
    pub fn take(&mut self, answer: Answer, turns: &[Turn], part: Range<usize>, lang: Lang, sure: &mut dyn FnMut(Kind, &str, &[usize]) -> bool) {
        let cues = lang.cues();
        if !answer.about.trim().is_empty() {
            let all: String = turns[part.clone()].iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ");
            // What a part is about can be told in other words, but not with other facts.
            if made_up(&answer.about, &all, lang).is_empty() {
                self.about.push(answer.about.trim().to_string());
            }
        }
        // Each of these says why it refuses a point, for whoever reads the code.
        for p in answer.actions {
            let Ok(k) = task(&p, turns, &part, lang) else { continue };
            let twice = self.actions.iter().any(|o| alike(&o.text, &k.text, cues));
            if !twice && sure(Kind::Task, &claim(&k), &k.at) {
                self.actions.push(k);
            }
        }
        let mut questions = answer.questions;
        for p in answer.decisions {
            match decision(&p, turns, &part, lang) {
                Ok(k) => {
                    let a_task = self.actions.iter().any(|o| near(&o.at, &k.at) && alike(&o.text, &k.text, cues));
                    if !a_task && sure(Kind::Decision, &k.text, &k.at) {
                        // The same thing settled again in other numbers: the later word counts.
                        self.decisions.retain(|o| !alike(&o.text, &k.text, cues));
                        self.decisions.push(k);
                    }
                }
                Err("put off") => questions.push(p),
                Err(_) => {}
            }
        }
        for p in questions {
            let Ok(k) = question(&p, turns, &part, lang) else { continue };
            let twice = self.questions.iter().any(|o| near(&o.at, &k.at) || alike(&o.text, &k.text, cues));
            if !twice && sure(Kind::Question, &k.text, &k.at) {
                self.questions.push(k);
            }
        }
    }

    /// The points the summary may use, and nothing else.
    pub fn points(&self) -> Vec<String> {
        let mut out: Vec<String> = self.decisions.iter().map(|k| format!("- decided: {}", k.text)).collect();
        out.extend(self.actions.iter().map(|k| {
            let due = k.due.as_deref().map(|d| format!(" ({d})")).unwrap_or_default();
            format!("- task for {}: {}{due}", k.owner.as_deref().unwrap_or("nobody yet"), k.text)
        }));
        out.extend(self.questions.iter().map(|k| format!("- still open: {}", k.text)));
        out.extend(self.about.iter().map(|a| format!("- talked about: {a}")));
        // Three hours of meeting still have to fit.
        let mut room = 9_000usize;
        out.retain(|p| {
            room = room.saturating_sub(p.len());
            room > 0
        });
        out
    }

    pub fn written(self, summary: Vec<String>, turns: &[Turn], lang: Lang) -> Written {
        let cues = lang.cues();
        let item = |k: Kept| {
            let want = gist(&k.text, cues);
            let all: Vec<&(i64, String)> = k.at.iter().flat_map(|i| &turns[*i].lines).collect();
            let hits: Vec<i64> = all.iter().filter(|l| !gist(&l.1, cues).is_disjoint(&want)).map(|l| l.0).collect();
            let from = if hits.is_empty() { all.iter().map(|l| l.0).collect() } else { hits };
            Item { text: k.text, owner: k.owner, due: k.due, from }
        };
        let list = |mut v: Vec<Kept>| {
            v.sort_by_key(|k| k.at[0]);
            v.into_iter().map(item).collect()
        };
        Written { summary, decisions: list(self.decisions), actions: list(self.actions), questions: list(self.questions) }
    }
}

/// Check 1 and 2. The lines, and the wording that they bear out.
fn stands(p: &Point, turns: &[Turn], part: &Range<usize>, lang: Lang) -> Result<(Vec<usize>, String, String), &'static str> {
    let cues = lang.cues();
    let mut at = p.lines.clone();
    at.sort_unstable();
    at.dedup();
    if at.is_empty() || at.iter().any(|i| !part.contains(i)) {
        return Err("no such line");
    }
    if at[at.len() - 1] - at[0] > 40 {
        return Err("lines far apart");
    }
    let text = p.text.trim();
    let said = at.iter().map(|i| turns[*i].text.as_str()).collect::<Vec<_>>().join(" ");
    let around = turns[at[0].saturating_sub(3).max(part.start)..(at[at.len() - 1] + 4).min(part.end)].iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ");
    if gist(text, cues).is_empty() || share(&gist(text, cues), &gist(&around, cues)) < 0.34 {
        return Err("not what the lines say");
    }
    let (quote, hits) = nearest(text, &at, turns, lang);
    if hits == 0 {
        return Err("not what the lines say");
    }
    if turns[at[0]..(at[at.len() - 1] + 3).min(part.end)].iter().any(|t| has(&t.text, cues.joke)) {
        return Err("a joke");
    }
    let strange = gist(text, cues).difference(&gist(&around, cues)).count();
    let text = if made_up(text, &said, lang).is_empty() && strange <= 3 {
        starts_big(text)
    } else if share(&gist(text, cues), &gist(quote, cues)) < 0.4 {
        return Err("no words to show for it");
    } else {
        format!("\u{201c}{}\u{201d}", starts_big(quote))
    };
    Ok((at, text, quote.to_string()))
}

fn decision(p: &Point, turns: &[Turn], part: &Range<usize>, lang: Lang) -> Result<Kept, &'static str> {
    let cues = lang.cues();
    let (at, text, quote) = stands(p, turns, part, lang)?;
    if text.chars().count() > LONGEST {
        return Err("too long");
    }
    if has(&p.text, cues.put_off) || has(&quote, cues.put_off) || has(&p.text, cues.open) && lang != Lang::Other && quote.ends_with('?') {
        return Err("put off");
    }
    if has(&quote, cues.maybe) || has(&p.text, cues.maybe) {
        return Err("only a maybe");
    }
    if p.text.trim_end().ends_with('?') || quote.ends_with('?') && at[at.len() - 1] + 1 >= part.end && at.len() == 1 {
        return Err("a question");
    }
    if has(&quote, cues.now) || has(&p.text, cues.now) {
        return Err("part of the meeting");
    }
    Ok(Kept { text, owner: None, due: None, at })
}

fn task(p: &Point, turns: &[Turn], part: &Range<usize>, lang: Lang) -> Result<Kept, &'static str> {
    let cues = lang.cues();
    let (at, text, quote) = stands(p, turns, part, lang)?;
    let said = at.iter().map(|i| turns[*i].text.as_str()).collect::<Vec<_>>().join(" ");
    if has(&quote, cues.done) || has(&p.text, cues.done) {
        return Err("done already");
    }
    if has(&quote, cues.maybe) || has(&p.text, cues.maybe) {
        return Err("only a maybe");
    }
    if has(&quote, cues.now) || has(&p.text, cues.now) {
        return Err("part of the meeting");
    }
    if has(&p.text, cues.put_off) {
        return Err("put off");
    }
    if text.chars().count() > LONGEST {
        return Err("too long");
    }
    // Who says "I'll" is known from the track, so the model is not asked to be right about it.
    let mut takers: Vec<Side> = at.iter().filter(|i| has(&turns[**i].text, cues.i)).map(|i| turns[*i].side).collect();
    takers.dedup();
    let owner = match (p.who.trim(), takers[..] == [Side::You], takers[..] == [Side::Them]) {
        ("You" | "Them", true, _) => Some("You".into()),
        ("You" | "Them", _, true) => Some("Them".into()),
        (who @ ("You" | "Them"), ..) => Some(who.into()),
        ("" | "nobody" | "Nobody", ..) => None,
        // A name only if it was said close by.
        (name, ..) => {
            let near = turns[at[0].saturating_sub(6).max(part.start)..(at[at.len() - 1] + 4).min(part.end)].iter().any(|t| has(&t.text, &[plain(name).trim()]));
            near.then(|| name.to_string())
        }
    };
    let due = Some(p.when.trim()).filter(|w| !w.is_empty() && plain(&said).contains(plain(w).as_str())).map(str::to_string);
    Ok(Kept { text, owner, due, at })
}

fn question(p: &Point, turns: &[Turn], part: &Range<usize>, lang: Lang) -> Result<Kept, &'static str> {
    let cues = lang.cues();
    let (at, text, _) = stands(p, turns, part, lang)?;
    let said = at.iter().map(|i| turns[*i].text.as_str()).collect::<Vec<_>>().join(" ");
    if text.chars().count() > LONGEST {
        return Err("too long");
    }
    // Most questions in a meeting are answered, or need no answer. It is open when somebody says so.
    let after = turns[at[at.len() - 1]..(at[at.len() - 1] + 3).min(part.end)].iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ");
    let told = has(&said, cues.open) || has(&said, cues.put_off) || has(&after, cues.open) || has(&after, cues.put_off);
    if !cues.open.is_empty() && !told || cues.open.is_empty() && !said.contains(['?', '？']) {
        return Err("nobody leaves it open");
    }
    // "We leave that open then" does not say what.
    let hollow = gist(&[cues.open, cues.put_off].concat().join(" "), cues);
    if gist(&text, cues).is_subset(&hollow) {
        return Err("does not say what");
    }
    Ok(Kept { text, owner: None, due: None, at })
}

/// Sentences of the summary that say nothing the points do not.
pub fn summary(text: &str, points: &[String], lang: Lang) -> Vec<String> {
    let cues = lang.cues();
    let all = points.join(" ");
    let known = gist(&all, cues);
    sentences(text, lang)
        .filter(|s| {
            let g = gist(s, cues);
            g.len() >= 2 && made_up(s, &all, lang).is_empty() && share(&g, &known) >= 0.6
        })
        .take(4)
        .map(str::to_string)
        .collect()
}
