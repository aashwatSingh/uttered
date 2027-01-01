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
    /// Why points were left out. For tests.
    pub dropped: Vec<String>,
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

/// Every number in a text, however it is written. Words are read in English only;
/// in other languages a number spelt in another way ends in a quote, which is fine.
fn numbers(text: &str) -> HashSet<u64> {
    let text = plain(text).replace('-', " ");
    let (mut out, mut tens) = (HashSet::new(), None::<u64>);
    for w in text.split_whitespace() {
        let digits: String = w.chars().take_while(char::is_ascii_digit).collect();
        let small = SMALL.iter().chain(ORDINAL).position(|s| *s == w).map(|i| (i % SMALL.len()) as u64);
        let ten = TENS.iter().position(|(a, b)| *a == w || *b == w).map(|i| (i as u64 + 2) * 10);
        let big = match w {
            "hundred" | "hundreds" => Some(100),
            "thousand" | "thousands" => Some(1_000),
            "million" | "millions" => Some(1_000_000),
            _ => None,
        };
        if let (Some(t), Some(s @ 1..=9)) = (tens, small) {
            out.remove(&t);
            out.insert(t + s);
        } else if let Some(n) = digits.parse().ok().or(small).or(ten).or(big) {
            out.insert(n);
        }
        tens = ten;
    }
    // "one" and "first" are hardly ever numbers.
    out.remove(&1);
    out
}

/// Numbers, dates and names in `text` that `said` does not have.
fn made_up(text: &str, said: &str, lang: Lang) -> Vec<String> {
    let cues = lang.cues();
    let mut bad: Vec<String> = numbers(text).difference(&numbers(said)).map(u64::to_string).collect();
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

fn sentences(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive(['.', '?', '!', '。', '？', '！']).map(str::trim).filter(|s| !s.is_empty())
}

/// The sentence nearest to the point, and how many of its words it has.
fn nearest<'a>(text: &str, at: &[usize], turns: &'a [Turn], cues: &Cues) -> (&'a str, usize) {
    let want = gist(text, cues);
    let mut best = ("", 0);
    for s in at.iter().flat_map(|i| sentences(&turns[*i].text)) {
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
        for p in answer.actions {
            match task(&p, turns, &part, lang) {
                Ok(k) if self.actions.iter().any(|o| alike(&o.text, &k.text, cues)) => self.dropped.push(format!("twice: {}", k.text)),
                Ok(k) if !sure(Kind::Task, &claim(&k), &k.at) => self.dropped.push(format!("not sure: {}", k.text)),
                Ok(k) => self.actions.push(k),
                Err(why) => self.dropped.push(format!("{why}: {}", p.text)),
            }
        }
        let mut questions = answer.questions;
        for p in answer.decisions {
            match decision(&p, turns, &part, lang) {
                Ok(k) if self.actions.iter().any(|o| near(&o.at, &k.at) && alike(&o.text, &k.text, cues)) => {
                    self.dropped.push(format!("a task: {}", k.text));
                }
                Ok(k) if !sure(Kind::Decision, &k.text, &k.at) => self.dropped.push(format!("not sure: {}", k.text)),
                Ok(k) => {
                    // The same thing settled again in other numbers: the later word counts.
                    self.decisions.retain(|o| !alike(&o.text, &k.text, cues));
                    self.decisions.push(k);
                }
                Err("put off") => {
                    self.dropped.push(format!("put off: {}", p.text));
                    questions.push(p);
                }
                Err(why) => self.dropped.push(format!("{why}: {}", p.text)),
            }
        }
        for p in questions {
            match question(&p, turns, &part, lang) {
                Ok(k) if self.questions.iter().any(|o| near(&o.at, &k.at) || alike(&o.text, &k.text, cues)) => {
                    self.dropped.push(format!("twice: {}", k.text));
                }
                Ok(k) if !sure(Kind::Question, &k.text, &k.at) => self.dropped.push(format!("not sure: {}", k.text)),
                Ok(k) => self.questions.push(k),
                Err(why) => self.dropped.push(format!("{why}: {}", p.text)),
            }
        }
    }

    /// The points the summary may use, and nothing else.
    pub fn points(&self, _lang: Lang) -> Vec<String> {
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

    pub fn written(self, summary: Vec<String>, turns: &[Turn]) -> Written {
        let item = |k: Kept| {
            let want = gist(&k.text, &Cues::default());
            let all: Vec<&(i64, String)> = k.at.iter().flat_map(|i| &turns[*i].lines).collect();
            let hits: Vec<i64> = all.iter().filter(|l| share(&gist(&l.1, &Cues::default()), &want) > 0.0 && !gist(&l.1, &Cues::default()).is_empty()).map(|l| l.0).collect();
            let from = if hits.is_empty() { all.iter().map(|l| l.0).collect() } else { hits };
            Item { text: k.text, owner: k.owner, due: k.due, from }
        };
        let list = |v: Vec<Kept>| {
            let mut v = v;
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
    let (quote, hits) = nearest(text, &at, turns, cues);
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
    sentences(text)
        .filter(|s| {
            let g = gist(s, cues);
            g.len() >= 2 && made_up(s, &all, lang).is_empty() && share(&g, &known) >= 0.6
        })
        .take(4)
        .map(str::to_string)
        .collect()
}
