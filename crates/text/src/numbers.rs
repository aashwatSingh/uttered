//! Spoken numbers to written ones: counts, money, percentages, times, dates, phone numbers.
//! Small counts in prose stay words.

use crate::lexicon::*;
use crate::token::*;
use crate::EditKind::Number;

pub fn unit(w: &str) -> Option<u64> {
    Some(match w {
        "zero" => 0,
        "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        _ => return None,
    })
}

fn teen(w: &str) -> Option<u64> {
    Some(match w {
        "ten" => 10,
        "eleven" => 11,
        "twelve" => 12,
        "thirteen" => 13,
        "fourteen" => 14,
        "fifteen" => 15,
        "sixteen" => 16,
        "seventeen" => 17,
        "eighteen" => 18,
        "nineteen" => 19,
        _ => return None,
    })
}

fn tens(w: &str) -> Option<u64> {
    Some(match w {
        "twenty" => 20,
        "thirty" => 30,
        "forty" => 40,
        "fifty" => 50,
        "sixty" => 60,
        "seventy" => 70,
        "eighty" => 80,
        "ninety" => 90,
        _ => return None,
    })
}

fn scale(w: &str) -> Option<u64> {
    Some(match w {
        "thousand" => 1_000,
        "million" => 1_000_000,
        "billion" => 1_000_000_000,
        "trillion" => 1_000_000_000_000,
        _ => return None,
    })
}

pub fn is_number_word(w: &str) -> bool {
    unit(w).is_some() || teen(w).is_some() || tens(w).is_some() || hyphenated(w).is_some()
}

fn hyphenated(w: &str) -> Option<u64> {
    let (a, b) = w.split_once('-')?;
    Some(tens(a)? + unit(b).filter(|u| *u > 0)?)
}

/// Plain digits, with or without thousands commas.
pub fn digits(w: &str) -> Option<u64> {
    if w.is_empty() || w.len() > 15 || !w.as_bytes()[0].is_ascii_digit() || !w.bytes().all(|b| b.is_ascii_digit() || b == b',') {
        return None;
    }
    if w.contains(',') && !w.split(',').skip(1).all(|g| g.len() == 3) {
        return None;
    }
    w.replace(',', "").parse().ok()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Num {
    pub val: u64,
    /// Tokens used.
    pub len: usize,
    /// Already in digits in the raw text.
    pub digits: bool,
    /// Written with a scale word: hundred, thousand, ...
    pub scaled: bool,
}

/// One word below a hundred, or two ("twenty three").
fn below_100(v: View, i: usize) -> Option<(u64, usize)> {
    let w = v.w(i);
    if let Some(t) = tens(w) {
        if v.flows(i) {
            if let Some(u) = unit(v.w(i + 1)).filter(|u| *u > 0) {
                return Some((t + u, 2));
            }
        }
        return Some((t, 1));
    }
    unit(w).or_else(|| teen(w)).or_else(|| hyphenated(w)).map(|n| (n, 1))
}

fn below_10000(v: View, i: usize, may_and: bool) -> Option<(u64, usize, bool)> {
    let (a, mut n) = match below_100(v, i) {
        Some(x) => x,
        None => (digits(v.w(i)).filter(|d| *d < 1000 && !v.w(i).contains(','))?, 1),
    };
    if a == 0 || !v.flows(i + n - 1) || v.w(i + n) != "hundred" {
        return Some((a, n, false));
    }
    n += 1;
    let mut val = a * 100;
    if v.flows(i + n - 1) {
        let and = usize::from(v.w(i + n) == "and" && may_and);
        if and == 0 || v.flows(i + n) {
            if let Some((b, m)) = below_100(v, i + n + and) {
                let after = if v.flows(i + n + and + m - 1) { v.w(i + n + and + m) } else { "" };
                if b > 0 && after != "hundred" {
                    val += b;
                    n += and + m;
                }
            }
        }
    }
    Some((val, n, true))
}

/// A whole number at token `i`: "twenty three", "two hundred and five thousand", "5 million", "1,200".
pub fn cardinal(v: View, i: usize) -> Option<Num> {
    let w = v.w(i);
    let c = *w.as_bytes().first()?;
    // Quick refusal for the great majority of words.
    if !(c.is_ascii_digit() || matches!(c, b'o' | b't' | b'f' | b's' | b'e' | b'n' | b'z')) || v.0[i].has(LOCK) {
        return None;
    }
    let may_and = v.back(i, 1) != "between";
    if let Some(d) = digits(w) {
        if !v.flows(i) || (scale(v.w(i + 1)).is_none() && v.w(i + 1) != "hundred") {
            return Some(Num { val: d, len: 1, digits: true, scaled: false });
        }
        if d >= 1000 {
            return Some(Num { val: d, len: 1, digits: true, scaled: false });
        }
    }
    let (mut total, mut n) = (0u64, 0);
    let mut below = u64::MAX;
    let mut scaled = false;
    while let Some((g, m, h)) = below_10000(v, i + n, may_and) {
        let after = if v.flows(i + n + m - 1) { v.w(i + n + m) } else { "" };
        match scale(after) {
            Some(s) if s < below && g > 0 => {
                total = total.saturating_add(g.saturating_mul(s));
                n += m + 1;
                below = s;
                scaled = true;
                if !v.flows(i + n - 1) {
                    break;
                }
                // "two thousand and five"
                if v.w(i + n) == "and" {
                    if !may_and || !v.flows(i + n) {
                        break;
                    }
                    match below_10000(v, i + n + 1, false) {
                        Some((r, k, h)) if r < 100 && !h && r > 0 && !(v.flows(i + n + k) && (scale(v.w(i + n + 1 + k)).is_some() || v.w(i + n + 1 + k) == "hundred")) => {
                            total += r;
                            n += 1 + k;
                        }
                        _ => {}
                    }
                    break;
                }
            }
            Some(_) => {
                break;
            }
            None => {
                if n > 0 && (g == 0 || g >= below) {
                    break;
                }
                total = total.saturating_add(g);
                n += m;
                scaled |= h;
                break;
            }
        }
    }
    (n > 0).then_some(Num { val: total, len: n, digits: false, scaled })
}

/// "a hundred and fifty", "a million". The article counts as one.
fn article(v: View, i: usize) -> Option<Num> {
    if !matches!(v.w(i), "a" | "an") || !v.flows(i) || v.0[i].has(LOCK) || matches!(v.back(i, 1), "half" | "quarter" | "such" | "many" | "of") {
        return None;
    }
    let s = match v.w(i + 1) {
        "hundred" => 100,
        w => scale(w)?,
    };
    let mut val = s;
    let mut n = 2;
    if s == 100 && v.flows(i + 1) {
        if let Some(k) = scale(v.w(i + 2)) {
            return Some(Num { val: 100 * k, len: 3, digits: false, scaled: true });
        }
    }
    if v.flows(i + 1) {
        let and = usize::from(v.w(i + 2) == "and");
        if and == 0 || v.flows(i + 2) {
            if let Some(c) = cardinal(v, i + 2 + and).filter(|c| c.val < s && c.val > 0 && !c.digits) {
                // "a thousand and one", but "a hundred and two thousand" is unclear.
                if !(and == 1 && c.scaled) {
                    val += c.val;
                    n += and + c.len;
                }
            }
        }
    }
    Some(Num { val, len: n, digits: false, scaled: true })
}

pub struct Ord1 {
    pub val: u64,
    pub len: usize,
    pub digits: bool,
}

fn ordinal_word(w: &str) -> Option<u64> {
    Some(match w {
        "first" => 1,
        "second" => 2,
        "third" => 3,
        "fourth" => 4,
        "fifth" => 5,
        "sixth" => 6,
        "seventh" => 7,
        "eighth" => 8,
        "ninth" => 9,
        "tenth" => 10,
        "eleventh" => 11,
        "twelfth" => 12,
        "thirteenth" => 13,
        "fourteenth" => 14,
        "fifteenth" => 15,
        "sixteenth" => 16,
        "seventeenth" => 17,
        "eighteenth" => 18,
        "nineteenth" => 19,
        "twentieth" => 20,
        "thirtieth" => 30,
        "fortieth" => 40,
        "fiftieth" => 50,
        "sixtieth" => 60,
        "seventieth" => 70,
        "eightieth" => 80,
        "ninetieth" => 90,
        _ => return None,
    })
}

pub fn ordinal(v: View, i: usize) -> Option<Ord1> {
    let w = v.w(i);
    if w.is_empty() || v.0[i].has(LOCK) {
        return None;
    }
    if let Some(n) = ordinal_word(w) {
        return Some(Ord1 { val: n, len: 1, digits: false });
    }
    if let Some(t) = tens(w) {
        if v.flows(i) {
            if let Some(u) = ordinal_word(v.w(i + 1)).filter(|u| *u < 10) {
                return Some(Ord1 { val: t + u, len: 2, digits: false });
            }
        }
        return None;
    }
    if let Some((a, b)) = w.split_once('-') {
        if let (Some(t), Some(u)) = (tens(a), ordinal_word(b).filter(|u| *u < 10)) {
            return Some(Ord1 { val: t + u, len: 1, digits: false });
        }
    }
    if w.as_bytes()[0].is_ascii_digit() {
        let d = w.strip_suffix("st").or_else(|| w.strip_suffix("nd")).or_else(|| w.strip_suffix("rd")).or_else(|| w.strip_suffix("th"))?;
        return digits(d).map(|val| Ord1 { val, len: 1, digits: true });
    }
    None
}

pub fn suffixed(n: u64) -> String {
    let s = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{s}")
}

pub fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (k, c) in s.chars().enumerate() {
        if k > 0 && (s.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A count as it should read: 23, 1,200, 5 million, 2.5 million.
fn count(n: u64, code: bool) -> String {
    if code {
        return n.to_string();
    }
    for (s, name) in [(1_000_000_000_000u64, "trillion"), (1_000_000_000, "billion"), (1_000_000, "million")] {
        if n >= s && n.is_multiple_of(s / 10) {
            let (a, b) = (n / s, n % s / (s / 10));
            return if b == 0 { format!("{a} {name}") } else { format!("{a}.{b} {name}") };
        }
    }
    grouped(n)
}

/// A decimal at token `i`: text and tokens used. "three point one four", "zero point five", "two point oh".
fn decimal(v: View, i: usize) -> Option<(String, usize, usize)> {
    let c = cardinal(v, i).filter(|c| !c.scaled)?;
    // "at one point five people"
    if c.val == 1 && matches!(v.back(i, 1), "at" | "the" | "that" | "this" | "any" | "some") {
        return None;
    }
    let mut n = c.len;
    let mut s = c.val.to_string();
    let mut points = 0;
    while v.run(i, n + 2) && v.w(i + n) == "point" {
        let (part, m) = fraction(v, i + n + 1)?;
        s.push('.');
        s.push_str(&part);
        n += 1 + m;
        points += 1;
    }
    (points > 0).then_some((s, n, points))
}

/// Digits after a point: read one by one, or as one small number ("three point fourteen").
fn fraction(v: View, i: usize) -> Option<(String, usize)> {
    let mut s = String::new();
    let mut n = 0;
    while n == 0 || v.flows(i + n - 1) {
        match v.w(i + n) {
            "oh" | "o" => s.push('0'),
            w => match unit(w) {
                Some(u) => s.push_str(&u.to_string()),
                None => break,
            },
        }
        n += 1;
    }
    if n > 0 {
        // "three point five hundred"? Not a decimal we understand.
        if v.flows(i + n - 1) && v.w(i + n) == "hundred" {
            return None;
        }
        return Some((s, n));
    }
    if let Some((b, m)) = below_100(v, i) {
        return Some((b.to_string(), m));
    }
    let w = v.w(i);
    (!w.is_empty() && w.bytes().all(|b| b.is_ascii_digit())).then(|| (w.to_string(), 1))
}

fn am_pm(v: View, i: usize) -> Option<(String, usize)> {
    match v.w(i) {
        "am" | "pm" | "a.m." | "p.m." | "a.m" | "p.m" => Some((v.0[i].text.clone(), 1)),
        "a" | "p" if v.flows(i) && v.w(i + 1) == "m" => Some((format!("{}m", v.w(i)), 2)),
        _ => None,
    }
}

/// Words that show the number before them was a clock time, not a count.
fn after_time(v: View, i: usize) -> bool {
    matches!(
        v.w(i),
        "" | "on" | "in" | "from" | "already" | "now" | "here" | "there" | "tomorrow" | "today" | "tonight" | "and" | "to" | "for" | "with" | "at" | "but" | "so" | "then" | "if" | "or" | "sharp" | "this" | "next" | "we" | "i" | "because"
            | "instead" | "please" | "until" | "till" | "eastern" | "pacific" | "central" | "est" | "pst" | "gmt" | "utc" | "cet" | "exactly" | "every" | "works" | "is" | "just" | "when" | "before"
            | "after" | "it" | "he" | "she" | "they" | "you" | "the" | "my" | "our" | "his" | "her" | "a"
    ) || weekday(v.w(i))
}

fn hour(v: View, i: usize) -> Option<u64> {
    let w = v.w(i);
    unit(w).or_else(|| teen(w)).or_else(|| (w.len() <= 2).then(|| digits(w)).flatten()).filter(|h| (1..=12).contains(h))
}

/// Minutes after an hour: "thirty", "forty five", "oh five".
fn minutes(v: View, i: usize) -> Option<(u64, usize)> {
    if matches!(v.w(i), "oh" | "o") && v.flows(i) {
        return unit(v.w(i + 1)).filter(|u| *u > 0).map(|u| (u, 2));
    }
    if let Some((m, n)) = below_100(v, i).filter(|(m, _)| (10..60).contains(m)) {
        return Some((m, n));
    }
    let w = v.w(i);
    (w.len() == 2).then(|| digits(w)).flatten().filter(|m| *m < 60).map(|m| (m, 1))
}

fn time(v: View, i: usize) -> Option<(usize, String)> {
    let h = hour(v, i)?;
    if v.0[i].has(LOCK) {
        return None;
    }
    let prev = v.back(i, 1);
    if v.flows(i) {
        // "five pm", "7 a m"
        if am_pm(v, i + 1).is_some() {
            return Some((1, h.to_string()));
        }
        if v.w(i + 1) == "o'clock" {
            return Some((1, h.to_string()));
        }
        if let Some((m, n)) = minutes(v, i + 1) {
            let text = format!("{h}:{m:02}");
            if v.flows(i + n) && am_pm(v, i + 1 + n).is_some() {
                return Some((1 + n, text));
            }
            let raw_digits = digits(v.w(i)).is_some();
            let end = i + n;
            let moved = prev == "to" && (2..=7).any(|k| matches!(v.back(i, k), "move" | "moved" | "moving" | "push" | "pushed" | "change" | "changed" | "reschedule" | "rescheduled" | "shift" | "shifted" | "delay" | "delayed" | "postponed" | "brought"));
            let from_to = moved || matches!(prev, "to" | "and") && (3..=5).any(|k| matches!(v.back(i, k), "from" | "between"));
            let context = matches!(prev, "at" | "by" | "around" | "until" | "till" | "before" | "after" | "since" | "past" | "from" | "between" | "tomorrow" | "tonight" | "today") || weekday(prev) || (matches!(prev, "it's" | "for") && v.ends(end)) || prev == "it's" && matches!(v.w(end + 1), "already" | "now" | "here" | "there" | "and" | "so") || from_to;
            if !raw_digits && context && (v.ends(end) || after_time(v, end + 1)) {
                return Some((1 + n, text));
            }
            return None;
        }
    }
    // "meet at five", "at 5 tomorrow"
    if digits(v.w(i)).is_none() && prev == "at" && !matches!(v.back(i, 2), "look" | "looking" | "looked" | "good" | "bad" | "only" | "capped" | "starting" | "priced") {
        let clock = v.ends(i) || matches!(v.w(i + 1), "tomorrow" | "today" | "tonight" | "sharp" | "on" | "this") || weekday(v.w(i + 1)) || (v.w(i + 1) == "in" && v.w(i + 2) == "the" && matches!(v.w(i + 3), "morning" | "afternoon" | "evening"));
        if clock && !(h == 1 && !v.ends(i) && v.w(i + 1) == "in") {
            return Some((1, h.to_string()));
        }
    }
    None
}

/// A year at token `i`: value and tokens used.
fn year(v: View, i: usize) -> Option<(u64, usize)> {
    let w = v.w(i);
    if let Some(d) = digits(w).filter(|d| w.len() == 4 && (1500..2200).contains(d)) {
        return Some((d, 1));
    }
    if !v.flows(i) {
        return None;
    }
    let next = v.w(i + 1);
    if w == "two" && next == "thousand" {
        let mut n = 2;
        let mut val = 2000;
        if v.flows(i + 1) {
            let and = usize::from(v.w(i + 2) == "and");
            if and == 0 || v.flows(i + 2) {
                if let Some((b, m)) = below_100(v, i + 2 + and).filter(|b| b.0 > 0) {
                    if !(v.flows(i + 1 + and + m) && v.w(i + 2 + and + m) == "hundred") {
                        val += b;
                        n += and + m;
                    }
                }
            }
        }
        return Some((val, n));
    }
    let c = match w {
        "nineteen" => 1900,
        "twenty" => 2000,
        "eighteen" => 1800,
        "seventeen" => 1700,
        "sixteen" => 1600,
        "fifteen" => 1500,
        _ => return None,
    };
    if next == "hundred" && c != 2000 {
        return (!v.flows(i + 1) || below_100(v, i + 2).is_none()).then_some((c, 2));
    }
    if matches!(next, "oh" | "o") && v.flows(i + 1) {
        return unit(v.w(i + 2)).filter(|u| *u > 0).map(|u| (c + u, 3));
    }
    let (b, m) = below_100(v, i + 1).filter(|(b, _)| *b >= 10)?;
    if v.flows(i + m) && (matches!(v.w(i + m + 1), "hundred" | "percent" | "point") || scale(v.w(i + m + 1)).is_some()) {
        return None;
    }
    Some((c + b, 1 + m))
}

fn year_context(v: View, i: usize) -> bool {
    let p = v.back(i, 1);
    matches!(p, "in" | "since" | "by" | "until" | "till" | "from" | "before" | "after" | "during" | "year" | "of" | "circa" | "around" | "early" | "late" | "mid" | "summer" | "winter" | "spring" | "fall" | "autumn" | "through" | "q1" | "q2" | "q3" | "q4") || month(p).is_some()
}

/// Nouns that a number labels: "page five", "version two".
fn labelled(w: &str) -> bool {
    matches!(w, "page" | "chapter" | "section" | "step" | "version" | "figure" | "slide" | "episode" | "season" | "exhibit" | "phase" | "gate" | "room" | "apartment" | "unit" | "appendix" | "level" | "flight" | "platform" | "table" | "line" | "track" | "volume" | "channel" | "route" | "highway" | "ticket" | "issue")
}

/// Measures that take digits even for small amounts.
fn measure(w: &str) -> bool {
    matches!(
        w,
        "km" | "kg" | "cm" | "mm" | "ml" | "mg" | "gb" | "mb" | "kb" | "tb" | "mph" | "kph" | "fps" | "dpi" | "px" | "ghz" | "mhz" | "khz" | "hz" | "db" | "kw" | "kwh" | "psi" | "rpm" | "kilometers"
            | "kilometres" | "kilograms" | "milligrams" | "centimeters" | "centimetres" | "millimeters" | "millimetres" | "milliliters" | "millilitres" | "degrees" | "gigabytes" | "megabytes" | "terabytes"
            | "kilobytes" | "megahertz" | "gigahertz" | "hertz" | "volts" | "watts" | "amps" | "pixels" | "milliseconds"
    )
}

fn currency(w: &str) -> Option<&'static str> {
    Some(match w {
        "dollars" | "dollar" => "$",
        "euros" | "euro" => "€",
        "yen" => "¥",
        "rupees" | "rupee" => "₹",
        _ => return None,
    })
}

pub struct Ctx {
    pub code: bool,
    pub british: bool,
}

struct Hit {
    len: usize,
    text: String,
}

fn hit(len: usize, text: impl Into<String>) -> Option<Hit> {
    Some(Hit { len, text: text.into() })
}

pub fn apply(doc: &mut Doc, ctx: &Ctx) {
    let toks = std::mem::take(&mut doc.toks);
    let v = View(&toks);
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    // Recent talk of a phone makes a run of digits a phone number.
    let mut phone_until = 0;
    let mut i = 0;
    while i < toks.len() {
        if matches!(v.w(i), "phone" | "call" | "text" | "mobile" | "cell" | "number" | "fax" | "dial" | "reach" | "whatsapp" | "ring") {
            phone_until = i + 10;
        }
        if toks[i].has(LOCK) {
            out.push(toks[i].clone());
            i += 1;
            continue;
        }
        if let Some(h) = find(v, i, ctx, i < phone_until) {
            let mut t = Doc::merge(&toks, i, h.len, h.text, Number);
            t.flags |= NUM;
            out.push(t);
            i += h.len;
            // Keep the "pm" that follows a time tidy and safe from later rules.
            if i < toks.len() && toks[i - 1].post.is_empty() {
                if let Some((s, n)) = am_pm(v, i).filter(|_| hour(v, i - h.len).is_some()) {
                    if n == 2 {
                        out.push(Doc::merge(&toks, i, 2, s, Number));
                    } else {
                        let mut t = toks[i].clone();
                        t.flags |= LOCK;
                        out.push(t);
                    }
                    i += n;
                }
            }
            continue;
        }
        out.push(toks[i].clone());
        i += 1;
    }
    even_out(&mut out);
    out_of(&mut out);
    doc.toks = out;
}

fn find(v: View, i: usize, ctx: &Ctx, phone: bool) -> Option<Hit> {
    let w = v.w(i);
    let b = *w.as_bytes().first()?;
    if !(b.is_ascii_digit() || matches!(b, b'o' | b't' | b'f' | b's' | b'e' | b'n' | b'z' | b'a' | b'd' | b'p' | b'm' | b'h')) {
        return None;
    }
    let prev = v.back(i, 1);

    if w == "a" || w == "an" {
        let n = article(v, i)?;
        return amount(v, i, n, ctx, true);
    }
    if w == "half" {
        // "half a million" and friends stay words.
        return None;
    }
    if w == "minus" || w == "negative" {
        let n = cardinal(v, i + 1)?;
        let end = i + n.len;
        let temperature = v.flows(i) && v.flows(end) && matches!(v.w(end + 1), "degrees" | "percent");
        let sum = i > 0 && (v.back(i, 1).ends_with(|c: char| c.is_ascii_digit()) || is_number_word(prev));
        return if temperature && !sum { hit(1 + n.len, format!("-{}{}", n.val, "")) } else { None };
    }
    if matches!(w, "point") {
        // "point five percent"
        if !(v.at_break(i) || matches!(prev, "of" | "by" | "about" | "around" | "only" | "just" | "is" | "was" | "to")) || !v.flows(i) {
            return None;
        }
        let (f, m) = fraction(v, i + 1)?;
        if !v.flows(i + m) {
            return None;
        }
        return match v.w(i + m + 1) {
            "percent" => hit(m + 2, format!("0.{f}%")),
            u if measure(u) => hit(m + 1, format!("0.{f}")),
            _ => None,
        };
    }
    // "half past ten" is all words.
    if matches!(prev, "past" | "to" | "after" | "before") && matches!(v.back(i, 2), "half" | "quarter") {
        return None;
    }
    if let Some(h) = time(v, i) {
        return hit(h.0, h.1);
    }
    if let Some(h) = digit_run(v, i, phone) {
        return Some(h);
    }
    if w == "twenty" {
        if v.run(i, 3) && v.w(i + 1) == "four" && v.w(i + 2) == "seven" && !(v.flows(i + 2) && (scale(v.w(i + 3)).is_some() || v.w(i + 3) == "hundred")) {
            return hit(3, "24/7");
        }
        if v.run(i, 2) && v.w(i + 1) == "twenty" && (v.w(i + 2) == "vision" || v.back(i, 2) == "hindsight" || prev == "hindsight") {
            return hit(2, "20/20");
        }
    }
    if let Some(h) = calendar(v, i) {
        return Some(h);
    }
    if let Some((s, n, points)) = decimal(v, i) {
        if points > 1 {
            return hit(n, s);
        }
        return after_decimal(v, i, n, s);
    }
    if let Some(o) = ordinal(v, i) {
        if o.digits || o.val < 10 || (o.val == 11 && v.w(i + 1) == "hour") {
            return None;
        }
        // "one twentieth" is a fraction.
        if matches!(prev, "one" | "a") && o.len == 1 && !v.0.get(i + 1).is_some_and(|_| v.flows(i)) {
            return None;
        }
        return hit(o.len, suffixed(o.val));
    }
    let n = cardinal(v, i)?;
    amount(v, i, n, ctx, false)
}

fn after_decimal(v: View, i: usize, n: usize, s: String) -> Option<Hit> {
    if v.flows(i + n - 1) {
        let w = v.w(i + n);
        if w == "percent" {
            return hit(n + 1, format!("{s}%"));
        }
        if w == "per" && v.flows(i + n) && v.w(i + n + 1) == "cent" {
            return hit(n + 2, format!("{s}%"));
        }
        if let Some(c) = currency(w) {
            return hit(n + 1, format!("{c}{s}"));
        }
        if scale(w).is_some() {
            if v.flows(i + n) {
                if let Some(c) = currency(v.w(i + n + 1)) {
                    return hit(n + 2, format!("{c}{s} {w}"));
                }
            }
            return hit(n + 1, format!("{s} {w}"));
        }
    }
    // Digits already joined by the recogniser ("3 point 5") and words alike.
    hit(n, s)
}

/// Everything that follows from a plain number and the words around it.
fn amount(v: View, i: usize, n: Num, ctx: &Ctx, article: bool) -> Option<Hit> {
    let end = i + n.len - 1;
    let next = if v.flows(end) { v.w(end + 1) } else { "" };
    let next2 = if v.run(end, 3) { v.w(end + 2) } else { "" };
    let prev = v.back(i, 1);
    let text = count(n.val, ctx.code);
    let bare_article = article && (n.len == 2 || n.len == 3 && scale(v.w(i + 2)).is_some());

    if next == "percent" || (next == "per" && next2 == "cent") {
        return hit(n.len + if next == "per" { 2 } else { 1 }, format!("{text}%"));
    }
    // "two and a half million", "ten and a half percent"
    if next == "and" && next2 == "a" && v.run(i, n.len + 4) && v.w(end + 3) == "half" {
        let k = v.w(end + 4);
        if k == "percent" {
            return hit(n.len + 4, format!("{}.5%", n.val));
        }
        if scale(k).is_some() && k != "thousand" && !n.scaled {
            if v.flows(end + 4) {
                if let Some(c) = currency(v.w(end + 5)) {
                    return hit(n.len + 5, format!("{c}{}.5 {k}", n.val));
                }
            }
            return hit(n.len + 4, format!("{}.5 {k}", n.val));
        }
    }
    if let Some(c) = currency(next) {
        let one = matches!(next, "dollar" | "euro" | "rupee");
        // "a million dollar idea", "feel like a million dollars"
        if (one && n.val != 1 && bare_article) || (bare_article && prev == "like") {
            return None;
        }
        // "five dollars and fifty cents", "five dollars fifty cents"
        let k = end + 2;
        if v.flows(end + 1) && c != "¥" {
            let and = usize::from(v.w(k) == "and");
            if let Some(cents) = cardinal(v, k + and).filter(|c| c.val < 100 && !c.scaled) {
                let z = k + and + cents.len;
                if v.run(end + 1, 2 + and + cents.len) && matches!(v.w(z), "cents" | "cent") {
                    return hit(z + 1 - i, format!("{c}{}.{:02}", if ctx.code { n.val.to_string() } else { grouped(n.val) }, cents.val));
                }
            }
        }
        return hit(n.len + 1, format!("{c}{text}"));
    }
    if next == "pounds" && (next2 == "sterling" || ctx.british && v.flows(end + 1) && (next2 == "each" || matches!(v.back(i, 1), "costs" | "cost" | "paid" | "pay" | "for" | "owe" | "charge"))) {
        return hit(n.len + if next2 == "sterling" { 2 } else { 1 }, format!("£{text}"));
    }
    if n.digits {
        return None;
    }
    if article {
        // "a hundred people" is a manner of speaking; "a hundred and fifty" is a number.
        return if bare_article { None } else { hit(n.len, text) };
    }
    // Two numbers in a row that are not a year, a time or a phone number: "about twenty twenty five
    // minutes". Any digits would be a guess.
    let after_number = i > 0 && v.flows(i - 1) && is_number_word(prev) && unit(prev).is_none();
    if after_number {
        return None;
    }
    if let Some((y, m)) = year(v, i).filter(|(y, m)| *m > n.len || *m == n.len && *y >= 2000 && *y < 2100) {
        let tail = if v.flows(i + m - 1) { v.w(i + m) } else { "" };
        let count_noun = tail.ends_with('s') && !be(tail) && !aux(tail) || tail == "people";
        if !count_noun && (m > n.len || y > 2000 || year_context(v, i) && !v.flows(i + m - 1)) {
            return hit(m, y.to_string());
        }
    }
    if next == "hundred" || scale(next).is_some() || !n.scaled && v.flows(end) && n.val >= 10 && is_number_word(next) {
        return None;
    }
    if n.val < 10 {
        let label = labelled(prev) || (prev == "number" && n.val > 1);
        let strong = !(n.val == 1 && matches!(next, "of" | "would" | "could" | "should" | "can" | "must" | "might" | "has" | "needs" | "does" | "by") && !matches!(prev, "page" | "chapter" | "step" | "version"));
        if label && strong && !(prev == "line" && n.val == 1) {
            return hit(n.len, text);
        }
        if (measure(next) && !(n.val == 1)) || (next == "x" && n.val > 1) || (n.val > 0 && matches!(next, "k")) {
            if matches!(next, "x" | "k") {
                return hit(n.len + 1, format!("{text}{next}"));
            }
            return hit(n.len, text);
        }
        return None;
    }
    if matches!(next, "x" | "k") {
        return hit(n.len + 1, format!("{text}{next}"));
    }
    // "four thirty" that was not clearly a time: half of it in digits would be worse than none.
    if i > 0 && v.flows(i - 1) && !n.scaled && n.val < 60 && unit(prev).is_some_and(|u| u > 0) && !matches!(next, "minute" | "second" | "hour" | "day" | "week" | "month" | "year" | "page" | "dollar" | "person" | "foot" | "inch" | "mile") {
        return None;
    }
    // "fifty fifty", "twenty twenty" and other pairs we do not understand stay as they are.
    if !n.scaled && v.flows(end) && cardinal(v, end + 1).is_some_and(|m| m.val == n.val) || (i > 0 && v.flows(i - 1) && cardinal(v, i - 1).is_some_and(|m| m.val == n.val && m.len == 1)) {
        return None;
    }
    if n.val < 10_000 && (1..=3).any(|k| matches!(v.w(end + k), "street" | "road" | "avenue" | "lane" | "drive" | "boulevard" | "way")) {
        return hit(n.len, n.val.to_string());
    }
    hit(n.len, text)
}

/// Dates and years.
fn calendar(v: View, i: usize) -> Option<Hit> {
    let prev = v.back(i, 1);
    let after_month = i > 0 && v.flows(i - 1) && month(prev).is_some() && (!matches!(prev, "may" | "march") || v.0[i - 1].first_upper() && !v.at_start(i - 1) || matches!(v.back(i, 2), "on" | "in" | "by" | "of" | "until" | "since" | "from" | "before" | "after" | "for" | "this" | "last" | "next" | "through" | "to") || v.at_start(i - 1));
    // "the nineteen nineties"
    if let (Some(c), true) = (matches!(v.w(i), "nineteen" | "eighteen").then(|| if v.w(i) == "nineteen" { 19 } else { 18 }), v.flows(i)) {
        let d = match v.w(i + 1) {
            "twenties" => 20,
            "thirties" => 30,
            "forties" => 40,
            "fifties" => 50,
            "sixties" => 60,
            "seventies" => 70,
            "eighties" => 80,
            "nineties" => 90,
            _ => 0,
        };
        if d > 0 {
            return hit(2, format!("{c}{d}s"));
        }
    }
    if after_month {
        let day = ordinal(v, i).filter(|o| (1..=31).contains(&o.val)).map(|o| (o.val, o.len, !o.digits, true));
        let day = day.or_else(|| {
            // "december twenty twenty four" is a month and a year.
            if let Some((_, n)) = year(v, i) {
                if n > 1 {
                    return None;
                }
            }
            cardinal(v, i).filter(|c| (1..=31).contains(&c.val) && !c.scaled).map(|c| (c.val, c.len, !c.digits, false))
        });
        if let Some((d, n, words, ordinal)) = day {
            let end = i + n - 1;
            let y = (end + 1 < v.0.len() && (v.flows(end) || v.0[end].post == ",") && v.0[end + 1].pre.is_empty()).then(|| year(v, end + 1)).flatten().filter(|y| y.0 >= 1500 && (y.1 > 1 || digits(v.w(end + 1)).is_none() || words));
            if let Some((y, m)) = y {
                return hit(n + m, format!("{d}, {y}"));
            }
            // "march two people arrived"
            let next = if v.flows(end) { v.w(end + 1) } else { "" };
            if words && (ordinal || v.ends(end) || prep(next) || matches!(next, "and" | "or" | "if" | "is" | "we" | "i" | "works" | "because" | "so" | "but") || weekday(next)) && !(ordinal && matches!(next, "be" | "time")) {
                return hit(n, if ordinal { suffixed(d) } else { d.to_string() });
            }
        }
    }
    // "april the second"
    if prev == "the" && month(v.back(i, 2)).is_some() && v.back(i, 3) != "we" {
        if let Some(o) = ordinal(v, i).filter(|o| !o.digits && o.val <= 31 && v.ends(i + o.len - 1)) {
            return hit(o.len, suffixed(o.val));
        }
    }
    // "the third of march", "twenty first of december"
    if let Some(o) = ordinal(v, i).filter(|o| !o.digits && o.val <= 31) {
        let end = i + o.len - 1;
        if v.run(end, 3) && v.w(end + 1) == "of" && month(v.w(end + 2)).is_some() {
            return hit(o.len, suffixed(o.val));
        }
    }
    let (y, n) = year(v, i)?;
    if digits(v.w(i)).is_some() {
        return None;
    }
    let end = i + n - 1;
    let next = if v.flows(end) { v.w(end + 1) } else { "" };
    let counted = next.ends_with('s') && !be(next) && !aux(next) || measure(next) || matches!(next, "minute" | "year" | "day" | "people" | "hour" | "week" | "month" | "percent" | "point" | "dollar");
    let ok = match v.w(i) {
        "two" => return None,
        "twenty" => {
            if n == 2 && !matches!(v.w(i + 1), "ten") && !v.w(i + 1).contains('-') {
                (year_context(v, i) || v.ends(end)) && !counted
            } else {
                !counted || year_context(v, i)
            }
        }
        // "nineteen eighty five" can hardly be anything else.
        "nineteen" => !counted || year_context(v, i),
        _ => year_context(v, i) && !counted,
    };
    if ok { hit(n, y.to_string()) } else { None }
}

/// Digits read out one at a time: phone numbers, codes, and "four oh four".
fn digit_run(v: View, i: usize, phone: bool) -> Option<Hit> {
    let plus = v.w(i) == "plus";
    let from = i + usize::from(plus);
    if plus && !v.flows(i) {
        return None;
    }
    let mut all = String::new();
    let mut groups: Vec<usize> = Vec::new();
    let mut n = from;
    let mut open = 0;
    let mut spoken = false;
    let mut oh = false;
    let mut pause = false;
    let mut singles = 0;
    // Where the last complete group ended, in case a later one does not fit.
    while n < v.0.len() && all.len() < 24 {
        let t = &v.0[n];
        if t.has(LOCK) || (n > from && (t.gap.is_break() || !t.pre.is_empty())) {
            break;
        }
        let mut used = 1;
        let w = t.low.as_str();
        let part = if let Some(u) = unit(w) {
            if v.flows(n) && v.w(n + 1) == "hundred" && (all.is_empty() || all == "1" || phone && all.len() >= 3) {
                used = 2;
                format!("{u}00")
            } else {
                singles += 1;
                u.to_string()
            }
        } else if matches!(w, "oh" | "o") && (!all.is_empty() || unit(v.w(n + 1)).is_some() && phone) {
            oh = true;
            '0'.to_string()
        } else if matches!(w, "double" | "triple") && v.flows(n) {
            let Some(u) = unit(v.w(n + 1)).or_else(|| (v.w(n + 1) == "oh").then_some(0)) else { break };
            used = 2;
            u.to_string().repeat(if w == "double" { 2 } else { 3 })
        } else if !w.is_empty() && w.len() <= 4 && w.bytes().all(|b| b.is_ascii_digit()) {
            w.to_string()
        } else if phone && !all.is_empty() && all.len() >= 3 {
            match below_100(v, n) {
                Some((x, m)) if x >= 10 => {
                    used = m;
                    x.to_string()
                }
                _ => break,
            }
        } else {
            break;
        };
        spoken |= !w.as_bytes()[0].is_ascii_digit();
        open += part.len();
        all.push_str(&part);
        n += used;
        if !v.flows(n - 1) {
            groups.push(open);
            open = 0;
            // A comma is only a breath between groups of three or four digits.
            let last = &v.0[n - 1];
            let next_digit = n < v.0.len() && (unit(v.w(n)).is_some() || matches!(v.w(n), "oh" | "double" | "triple") || v.w(n).starts_with(|c: char| c.is_ascii_digit()));
            if !matches!(last.post.as_str(), "," | "-") || !next_digit || !matches!(groups.last(), Some(1 | 3 | 4)) {
                break;
            }
            pause = true;
        }
    }
    if open > 0 {
        groups.push(open);
    }
    let len = n - from;
    if len < 2 {
        return None;
    }
    // What comes next may show this was not a run of digits after all.
    let next = if v.flows(n - 1) { v.w(n) } else { "" };
    let bad_next = matches!(next, "hundred" | "point" | "percent" | "am" | "pm" | "o'clock" | "dollars" | "euros") || scale(next).is_some() || teen(next).is_some() || tens(next).is_some();
    let prev = v.back(i, 1);
    if !spoken {
        // "555 123 4567" from the recogniser.
        let sizes: Vec<usize> = (from..n).map(|k| v.w(k).len()).collect();
        let ok = matches!(sizes.as_slice(), [3, 3, 4] | [1, 3, 3, 4]) || (phone && sizes == [3, 4]);
        return if ok { hit(n - i, dashed(&all, plus)) } else { None };
    }
    let counting = matches!(prev, "count" | "counting" | "testing" | "test" | "check");
    let ascending = singles >= 3 && all.as_bytes().windows(2).all(|p| p[1] == p[0] + 1);
    if pause && !(all.len() >= 7 && groups.iter().all(|g| matches!(g, 1 | 3 | 4 | 7))) {
        return None;
    }
    if bad_next && all.len() < 7 {
        return None;
    }
    match all.len() {
        7 | 10 => hit(n - i, dashed(&all, plus)),
        11 if all.starts_with('1') => hit(n - i, dashed(&all, plus)),
        8..=16 => hit(n - i, format!("{}{all}", if plus { "+" } else { "" })),
        _ if plus => None,
        3 if len == 3 && (matches!(all.as_str(), "911" | "411") || oh && unit(v.w(i)).is_some()) => hit(len, all),
        3 if len == 3 && (matches!(prev, "code" | "pin" | "extension" | "room" | "flight" | "ext") || prev == "is" && matches!(v.back(i, 2), "code" | "pin" | "extension" | "room" | "flight")) => hit(len, all),
        4..=6 if singles + usize::from(oh) >= 3 && !counting && (!ascending || code_word(v, i)) => hit(len, all),
        _ => None,
    }
}

fn code_word(v: View, i: usize) -> bool {
    (1..=3).any(|k| matches!(v.back(i, k), "code" | "pin" | "number" | "id" | "extension" | "password" | "passcode" | "order" | "zip" | "postcode" | "room"))
}

fn dashed(d: &str, plus: bool) -> String {
    match d.len() {
        7 => format!("{}-{}", &d[..3], &d[3..]),
        10 => format!("{}{}-{}-{}", if plus { "+" } else { "" }, &d[..3], &d[3..6], &d[6..]),
        11 if plus => format!("+1 {}-{}-{}", &d[1..4], &d[4..7], &d[7..]),
        11 => format!("1-{}-{}-{}", &d[1..4], &d[4..7], &d[7..]),
        _ => d.to_string(),
    }
}

/// "between five and 10" reads better as "between 5 and 10"; "five to 10 thousand" likewise.
fn even_out(toks: &mut [Tok]) {
    let small = |t: &Tok| if t.has(LOCK) { None } else { unit(&t.low).filter(|u| *u > 0) };
    let plain = |t: &Tok| t.has(NUM) && t.text.bytes().all(|b| b.is_ascii_digit()) && t.text.len() <= 3;
    for i in 0..toks.len().saturating_sub(2) {
        let link = toks[i + 1].low.as_str();
        let joined = toks[i].post.is_empty() && toks[i + 1].post.is_empty() && !toks[i + 1].gap.is_break() && !toks[i + 2].gap.is_break();
        if !joined || !(matches!(link, "to" | "or") || (link == "and" && i > 0 && toks[i - 1].low == "between")) {
            continue;
        }
        // "give one to 20 people" is not a range: only treat "to" as one after a preposition or before a noun it shares.
        if link == "to" && i > 0 && verbs_giving(&toks[i - 1].low) {
            continue;
        }
        if let (Some(a), true) = (small(&toks[i]), plain(&toks[i + 2])) {
            toks[i].set(a.to_string(), Number);
            toks[i].flags |= LOCK | NUM;
        } else if let (true, Some(b)) = (plain(&toks[i]), small(&toks[i + 2])) {
            toks[i + 2].set(b.to_string(), Number);
            toks[i + 2].flags |= LOCK | NUM;
        }
    }
}

/// "nine out of 10" as "9 out of 10".
fn out_of(toks: &mut [Tok]) {
    for i in 0..toks.len().saturating_sub(3) {
        if toks[i + 1].low == "out" && toks[i + 2].low == "of" && toks[i + 3].has(NUM) && !toks[i].has(LOCK) && toks[i].post.is_empty() {
            if let Some(u) = unit(&toks[i].low).filter(|u| *u > 0) {
                toks[i].set(u.to_string(), Number);
                toks[i].flags |= LOCK | NUM;
            }
        }
    }
}

fn verbs_giving(w: &str) -> bool {
    matches!(w, "give" | "gave" | "send" | "sent" | "show" | "add" | "added" | "assign" | "the" | "this" | "that" | "which" | "no")
}
