//! The working form of an utterance: words with their punctuation, each tied to the bytes of
//! the raw text it came from. That link is what makes the list of edits exact.

use crate::{Edit, EditKind};

/// White space before a token in the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Gap {
    None,
    Space,
    Line,
    Para,
}

impl Gap {
    pub fn as_str(self) -> &'static str {
        match self {
            Gap::None => "",
            Gap::Space => " ",
            Gap::Line => "\n",
            Gap::Para => "\n\n",
        }
    }
    pub fn is_break(self) -> bool {
        self >= Gap::Line
    }
}

/// Finished text: no later rule may change its spelling or capitals.
pub const LOCK: u16 = 1;
/// Never capitalise at the start of a sentence (addresses, file names).
pub const NOCAP: u16 = 1 << 1;
/// Started a sentence in the raw text, so its capital may not mean anything.
pub const RAWSTART: u16 = 1 << 2;
/// A snippet expansion.
pub const SNIP: u16 = 1 << 3;
/// The punctuation after it was spoken, so tone must not take it away.
pub const SPOKEN: u16 = 1 << 4;
/// Something was cut just before it. Counts as a pause.
pub const CUT: u16 = 1 << 5;
/// A list marker such as `1.` or `-`.
pub const ITEM: u16 = 1 << 6;
/// Only punctuation or symbols.
pub const SYM: u16 = 1 << 7;
/// Digits written by the number rules.
pub const NUM: u16 = 1 << 8;
/// An abbreviation whose full stop does not end a sentence.
pub const ABBR: u16 = 1 << 9;
/// A dictionary word.
pub const DICT: u16 = 1 << 10;

#[derive(Debug, Clone)]
pub struct Tok {
    /// Byte range in the raw text, punctuation included.
    pub start: usize,
    pub end: usize,
    pub gap: Gap,
    /// Opening punctuation.
    pub pre: String,
    pub text: String,
    /// Closing punctuation.
    pub post: String,
    /// `text` in lower case with straight apostrophes.
    pub low: String,
    pub flags: u16,
    /// The rule that last changed it.
    pub kind: Option<EditKind>,
}

impl Tok {
    pub fn has(&self, f: u16) -> bool {
        self.flags & f != 0
    }
    pub fn set(&mut self, text: impl Into<String>, kind: EditKind) {
        self.text = text.into();
        self.low = lower(&self.text);
        self.kind = Some(kind);
    }
    pub fn ends_sentence(&self) -> bool {
        self.post.chars().any(is_terminal)
    }
    pub fn has_comma(&self) -> bool {
        self.post.contains([',', ';', ':', '，', '、', '—', '–'])
    }
    /// Any pause after this word.
    pub fn breaks(&self) -> bool {
        !self.post.is_empty()
    }
    pub fn first_upper(&self) -> bool {
        self.text.chars().next().is_some_and(char::is_uppercase)
    }
    /// Two or more letters, all capitals.
    pub fn all_caps(&self) -> bool {
        let mut n = 0;
        for c in self.text.chars() {
            if c.is_lowercase() {
                return false;
            }
            if c.is_uppercase() {
                n += 1;
            }
        }
        n >= 2
    }
    /// Take the light and sentence punctuation off the end, keeping closing quotes and brackets.
    pub fn strip_marks(&mut self) {
        if !self.post.is_empty() {
            self.post.retain(|c| !is_mark(c));
        }
    }
    /// Set the mark that follows the word, inside any closing quote or bracket already there.
    pub fn put_mark(&mut self, mark: &str) {
        self.strip_marks();
        // `word)` takes the mark outside the bracket, `word"` outside too: plain and predictable.
        self.post.push_str(mark);
    }
    pub fn mark(&self) -> String {
        self.post.chars().filter(|c| is_mark(*c)).collect()
    }
}

pub fn is_terminal(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '…' | '。' | '！' | '？' | '؟' | '۔' | '।')
}

pub fn is_mark(c: char) -> bool {
    is_terminal(c) || matches!(c, ',' | ';' | ':' | '，' | '、' | '；' | '：' | '—' | '–')
}

pub fn lower(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    s.chars().flat_map(|c| if matches!(c, '’' | 'ʼ') { '\''.to_lowercase() } else { c.to_lowercase() }).collect()
}

fn is_space(c: char) -> bool {
    // No-break spaces belong to the word they hold on to ("Bonjour !" in French).
    (c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{202f}')) || c.is_control() || c == '\u{feff}'
}

fn is_opener(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '"' | '\'' | '“' | '‘' | '«' | '„' | '‚' | '¿' | '¡' | '「' | '『' | '（')
}

fn is_closer(c: char) -> bool {
    is_mark(c) || matches!(c, ')' | ']' | '}' | '"' | '\'' | '”' | '’' | '»' | '“' | '」' | '』' | '）')
}

/// Words that keep their full stop.
fn is_abbreviation(s: &str) -> bool {
    let b = s.as_bytes();
    // p.m. U.S. e.g.
    if b.len() >= 4 && b.len().is_multiple_of(2) && b.chunks(2).all(|p| p[0].is_ascii_alphabetic() && p[1] == b'.') {
        return true;
    }
    matches!(
        s,
        "Mr." | "Mrs." | "Ms." | "Dr." | "Prof." | "St." | "Jr." | "Sr." | "vs." | "etc." | "Inc." | "Ltd." | "Co." | "approx." | "dept." | "est."
            | "mr." | "mrs." | "ms." | "dr." | "prof."
    )
}

/// The utterance being worked on.
pub struct Doc<'a> {
    pub raw: &'a str,
    pub toks: Vec<Tok>,
    /// Raw ranges that were removed, and why.
    pub cuts: Vec<(usize, usize, EditKind)>,
    /// Line break after the last word (a spoken "new line" at the end).
    pub tail: Gap,
}

impl<'a> Doc<'a> {
    pub fn new(raw: &'a str) -> Doc<'a> {
        let mut toks: Vec<Tok> = Vec::with_capacity(raw.len() / 5 + 1);
        let mut start_of_sentence = true;
        let mut lines = 0;
        let mut it = raw.char_indices().peekable();
        while let Some(&(s, c)) = it.peek() {
            if is_space(c) {
                if c == '\n' {
                    lines += 1;
                }
                it.next();
                continue;
            }
            let mut e = s;
            while let Some(&(i, c)) = it.peek() {
                if is_space(c) {
                    break;
                }
                e = i + c.len_utf8();
                it.next();
            }
            let mut gap = match lines {
                _ if toks.is_empty() => Gap::None,
                0 => Gap::Space,
                1 => Gap::Line,
                _ => Gap::Para,
            };
            lines = 0;
            for (a, b) in split_chunk(&raw[s..e]) {
                let t = make(&raw[s + a..s + b], s + a, gap, start_of_sentence || gap.is_break());
                start_of_sentence = t.ends_sentence();
                toks.push(t);
                gap = Gap::None;
            }
        }
        // An abbreviation that ends the text or comes before a new sentence is left as it is:
        // "3 p.m." needs no second full stop.
        Doc { raw, toks, cuts: Vec::new(), tail: Gap::None }
    }

    pub fn cut(&mut self, t: &Tok, kind: EditKind) {
        if t.end > t.start {
            self.cuts.push((t.start, t.end, kind));
        }
    }

    /// Replace `n` tokens from `i` with one, covering the same raw bytes.
    pub fn merge(toks: &[Tok], i: usize, n: usize, text: impl Into<String>, kind: EditKind) -> Tok {
        let (a, z) = (&toks[i], &toks[i + n - 1]);
        let text = text.into();
        Tok {
            start: a.start,
            end: z.end,
            gap: a.gap,
            pre: a.pre.clone(),
            low: lower(&text),
            text,
            post: z.post.clone(),
            flags: LOCK | (a.flags & (RAWSTART | CUT)) | (z.flags & SPOKEN),
            kind: Some(kind),
        }
    }

    /// The finished text and the edits that lead to it.
    pub fn finish(mut self, terminal: bool) -> (String, Vec<Edit>) {
        let brk = |g: Gap| if terminal && g.is_break() { Gap::Space } else { g };
        self.cuts.sort_unstable_by_key(|c| (c.0, c.1));
        let mut out = String::with_capacity(self.raw.len() + 16);
        let mut edits: Vec<(usize, usize, EditKind, String)> = Vec::new();
        let mut cuts = self.cuts.iter().peekable();
        let mut pos = 0;
        let add = |edits: &mut Vec<(usize, usize, EditKind, String)>, s: usize, e: usize, k: EditKind, to: &str| {
            if s == e && to.is_empty() {
                return;
            }
            if let Some(l) = edits.last_mut() {
                // Join neighbours made by the same rule into one change.
                if l.2 == k && self.raw.get(l.1..s).is_some_and(|g| g.chars().all(is_space)) {
                    if !l.3.is_empty() && !to.is_empty() && !l.3.ends_with('\n') && !to.starts_with('\n') {
                        l.3.push(' ');
                    }
                    l.3.push_str(to);
                    l.1 = e;
                    return;
                }
            }
            // The second word of a value that replaced a shorter one: "3" to "4 pm" is one change.
            if let Some(l) = edits.last_mut().filter(|l| s == e && l.1 == s && !l.3.is_empty() && !to.starts_with('\n')) {
                l.3.push(' ');
                l.3.push_str(to);
                if k == EditKind::Backtrack {
                    l.2 = k;
                }
                return;
            }
            edits.push((s, e, k, to.to_string()));
        };
        for t in &self.toks {
            let gap = if out.is_empty() { t.gap.max(Gap::None) } else { t.gap };
            // A leading break only exists when it was asked for ("new line" as the first words).
            let gap = if out.is_empty() && !gap.is_break() { Gap::None } else { brk(gap) };
            let raw_gap_has_break = self.raw.get(pos..t.start).is_some_and(|g| g.contains('\n'));
            let mut owed = if gap.is_break() && !raw_gap_has_break { gap.as_str() } else { "" };
            // Cuts before this token.
            let mut last_cut: Option<usize> = None;
            while let Some(&&(s, e, k)) = cuts.peek() {
                if s >= t.start && s >= pos && !(s == t.start && e <= t.start) {
                    break;
                }
                cuts.next();
                if s >= pos {
                    add(&mut edits, s, e, k, "");
                    last_cut = Some(edits.len() - 1);
                    pos = e;
                }
            }
            if let (Some(ix), false) = (last_cut, owed.is_empty()) {
                if matches!(edits[ix].2, EditKind::Punctuation | EditKind::List) {
                    edits[ix].3.push_str(owed);
                    owed = "";
                }
            }
            if !(out.is_empty() && gap == Gap::Space) {
                out.push_str(gap.as_str());
            }
            let from = out.len();
            out.push_str(&t.pre);
            out.push_str(&t.text);
            out.push_str(&t.post);
            let now = &out[from..];
            let was = self.raw.get(t.start..t.end).unwrap_or("");
            if now != was || !owed.is_empty() {
                let kind = t.kind.unwrap_or_else(|| {
                    if now.trim_matches(is_closer) != was.trim_matches(is_closer) { EditKind::Style } else { EditKind::Punctuation }
                });
                let to = format!("{owed}{now}");
                add(&mut edits, t.start, t.end, kind, &to);
            }
            pos = pos.max(t.end);
            // Cuts swallowed by a merged token say nothing new.
            while cuts.peek().is_some_and(|c| c.0 < pos) {
                cuts.next();
            }
        }
        for &(s, e, k) in cuts {
            if s >= pos {
                add(&mut edits, s, e, k, "");
                pos = e;
            }
        }
        if self.tail.is_break() && !terminal {
            out.push_str(self.tail.as_str());
            match edits.last_mut() {
                Some(l) if l.1 == pos && matches!(l.2, EditKind::Punctuation) => l.3.push_str(self.tail.as_str()),
                _ => edits.push((pos, pos, EditKind::Punctuation, self.tail.as_str().to_string())),
            }
        }
        // Byte offsets to UTF-16 offsets in one walk.
        let (mut byte, mut unit) = (0, 0);
        let edits = edits
            .into_iter()
            .map(|(s, e, kind, to)| {
                unit += self.raw[byte..s].chars().map(char::len_utf16).sum::<usize>();
                byte = s;
                Edit { kind, from: self.raw[s..e].to_string(), to, at: unit }
            })
            .collect();
        (out, edits)
    }
}

/// Split where punctuation joins two words without a space: "so...um", "Tuesday—no",
/// and after full-width marks in Chinese and Japanese.
fn split_chunk(chunk: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut from = 0;
    std::iter::from_fn(move || {
        if from >= chunk.len() {
            return None;
        }
        let rest = &chunk[from..];
        let mut seen_word = false;
        let mut marked = false;
        let mut dots = 0;
        for (i, c) in rest.char_indices() {
            let splitter = matches!(c, '—' | '…' | '，' | '。' | '、' | '？' | '！' | '；' | '：');
            if c == '.' {
                dots += 1;
                if dots >= 3 && seen_word {
                    marked = true;
                }
                continue;
            }
            if dots > 0 && !(marked && c.is_alphanumeric()) {
                dots = 0;
            }
            if splitter {
                marked = seen_word;
            } else if marked && (c.is_alphanumeric() || is_opener(c)) {
                let r = (from, from + i);
                from += i;
                return Some(r);
            } else if c.is_alphanumeric() {
                seen_word = true;
            }
        }
        let r = (from, chunk.len());
        from = chunk.len();
        Some(r)
    })
}

fn make(s: &str, start: usize, gap: Gap, first: bool) -> Tok {
    let end = start + s.len();
    let mut flags = if first { RAWSTART } else { 0 };
    let a = s.find(|c| !is_opener(c)).unwrap_or(s.len());
    let body = &s[a..];
    let mut z = body.trim_end_matches(is_closer).len();
    if z == 0 {
        // Nothing but punctuation.
        return Tok { start, end, gap, pre: String::new(), text: s.to_string(), post: String::new(), low: s.to_string(), flags: flags | SYM, kind: None };
    }
    if body[z..].starts_with('.') && is_abbreviation(&body[..z + 1]) {
        z += 1;
        flags |= ABBR;
    }
    let text = &body[..z];
    if !text.chars().any(char::is_alphanumeric) {
        flags |= SYM;
    }
    Tok { start, end, gap, pre: s[..a].to_string(), text: text.to_string(), post: body[z..].to_string(), low: lower(text), flags, kind: None }
}

/// Read-only helpers over a run of tokens.
#[derive(Clone, Copy)]
pub struct View<'a>(pub &'a [Tok]);

impl<'a> View<'a> {
    pub fn w(&self, i: usize) -> &'a str {
        self.0.get(i).map_or("", |t| t.low.as_str())
    }
    /// The word `n` places before `i`, or "".
    pub fn back(&self, i: usize, n: usize) -> &'a str {
        if i >= n { self.w(i - n) } else { "" }
    }
    /// Token `i` runs straight on into the next one: no punctuation, no break.
    pub fn flows(&self, i: usize) -> bool {
        match (self.0.get(i), self.0.get(i + 1)) {
            (Some(a), Some(b)) => a.post.is_empty() && b.pre.is_empty() && !b.gap.is_break(),
            _ => false,
        }
    }
    /// Tokens `i..i+n` exist and run on without a pause.
    pub fn run(&self, i: usize, n: usize) -> bool {
        i + n <= self.0.len() && (i..i + n.saturating_sub(1)).all(|k| self.flows(k))
    }
    /// Words `i..` equal `words`, ignoring pauses.
    pub fn is(&self, i: usize, words: &[&str]) -> bool {
        i + words.len() <= self.0.len() && words.iter().enumerate().all(|(k, w)| self.0[i + k].low == *w)
    }
    /// Nothing before token `i` in its clause.
    pub fn at_break(&self, i: usize) -> bool {
        i == 0 || self.0.get(i).is_some_and(|t| t.gap.is_break() || t.has(CUT)) || self.0[i - 1].breaks()
    }
    /// Nothing before token `i` in its sentence.
    pub fn at_start(&self, i: usize) -> bool {
        i == 0 || self.0.get(i).is_some_and(|t| t.gap.is_break()) || self.0[i - 1].ends_sentence()
    }
    /// Token `i` is the last of its clause.
    pub fn ends(&self, i: usize) -> bool {
        i + 1 >= self.0.len() || self.0[i].breaks() || self.0[i + 1].gap.is_break()
    }
}

/// Upper-case the first letter, in scripts where that is right and one letter stays one letter.
pub fn capitalise(s: &str, turkish: bool) -> Option<String> {
    let c = s.chars().next()?;
    if !c.is_lowercase() || !matches!(c, 'a'..='z' | '\u{c0}'..='\u{52f}') {
        return None;
    }
    if turkish && c == 'i' {
        return Some(format!("İ{}", &s[1..]));
    }
    let mut up = c.to_uppercase();
    let first = up.next()?;
    if up.next().is_some() {
        return None;
    }
    Some(format!("{first}{}", &s[c.len_utf8()..]))
}

pub fn decapitalise(s: &str) -> Option<String> {
    let c = s.chars().next()?;
    if !c.is_uppercase() {
        return None;
    }
    let mut lo = c.to_lowercase();
    let first = lo.next()?;
    if lo.next().is_some() {
        return None;
    }
    Some(format!("{first}{}", &s[c.len_utf8()..]))
}
