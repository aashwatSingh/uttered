//! Matching user phrases (dictionary words and snippet triggers) on whole words.

use crate::token::*;
use crate::{DictionaryEntry, EditKind, Snippet};
use std::collections::{HashMap, HashSet};

/// A user phrase split the way speech is: on spaces and hyphens, digits as digits.
fn parts(low: &str) -> impl Iterator<Item = &str> {
    let whole = low.starts_with('-') || low.ends_with('-') || !low.contains('-');
    let mut once = whole.then_some(low);
    let mut split = (!whole).then(|| low.split('-'));
    std::iter::from_fn(move || match &mut split {
        Some(s) => s.next(),
        None => once.take(),
    })
    .map(digit)
}

fn digit(w: &str) -> &str {
    match w {
        "zero" => "0",
        "one" => "1",
        "two" => "2",
        "three" => "3",
        "four" => "4",
        "five" => "5",
        "six" => "6",
        "seven" => "7",
        "eight" => "8",
        "nine" => "9",
        "ten" => "10",
        _ => w,
    }
}

struct Phrase {
    words: Vec<String>,
    /// Punctuation that belongs to the phrase itself, as in `(a)`.
    pre: String,
    post: String,
    target: usize,
}

/// Phrases by first word, longest first.
struct Phrases {
    by_first: HashMap<String, Vec<Phrase>>,
}

impl Phrases {
    /// `present` holds the words of the utterance: phrases that cannot match are not stored,
    /// which keeps thousands of entries cheap.
    fn new<'s>(items: impl Iterator<Item = (usize, &'s str)>, present: &HashSet<&str>, keep_punctuation: bool) -> Phrases {
        let mut by_first: HashMap<String, Vec<Phrase>> = HashMap::new();
        for (target, text) in items {
            // Cheap refusal before doing any real work.
            let head = text.split(|c: char| c.is_whitespace() || c == '-').find(|s| !s.is_empty()).unwrap_or("");
            if head.is_ascii() && !head.is_empty() && head.bytes().all(|b| b.is_ascii_alphanumeric()) {
                let mut buf = [0u8; 64];
                if head.len() <= 64 {
                    let b = &mut buf[..head.len()];
                    b.copy_from_slice(head.as_bytes());
                    b.make_ascii_lowercase();
                    let s = std::str::from_utf8(b).unwrap_or("");
                    if !present.contains(digit(s)) {
                        continue;
                    }
                }
            }
            let d = Doc::new(text);
            let words: Vec<String> = d.toks.iter().flat_map(|t| parts(&t.low).map(str::to_string).collect::<Vec<_>>()).filter(|w| !w.is_empty()).collect();
            if words.is_empty() || !d.toks.iter().any(|t| !t.has(SYM)) && !text.chars().any(char::is_alphanumeric) {
                continue;
            }
            let (pre, post) = match (d.toks.first(), d.toks.last()) {
                (Some(a), Some(z)) if keep_punctuation => (a.pre.clone(), z.post.clone()),
                _ => Default::default(),
            };
            by_first.entry(words[0].clone()).or_default().push(Phrase { words, pre, post, target });
        }
        for v in by_first.values_mut() {
            v.sort_by_key(|p| std::cmp::Reverse(p.words.len()));
        }
        Phrases { by_first }
    }

    /// The longest phrase starting at token `i`: tokens used, target, possessive ending.
    fn at(&self, toks: &[Tok], i: usize, through_pauses: bool, possessive: bool) -> Option<(usize, &Phrase, &'static str)> {
        let t = &toks[i];
        if t.has(LOCK) {
            return None;
        }
        let ends: &[&'static str] = if possessive { &["", "'s"] } else { &[""] };
        for end in ends {
            // Only the last word can carry the ending, so look the first word up both ways.
            let first = parts(&t.low).next().unwrap_or("");
            for key in [first, first.strip_suffix("'s").unwrap_or("")] {
                if key.is_empty() {
                    continue;
                }
                for p in self.by_first.get(key).into_iter().flatten() {
                    if let Some(n) = matches_at(p, toks, i, through_pauses, end) {
                        return Some((n, p, end));
                    }
                }
                if key == first && !first.ends_with("'s") {
                    break;
                }
            }
        }
        None
    }
}

fn matches_at(p: &Phrase, toks: &[Tok], i: usize, through_pauses: bool, ending: &str) -> Option<usize> {
    let mut k = 0;
    let mut j = i;
    while k < p.words.len() {
        let t = toks.get(j)?;
        if t.has(LOCK) || (j > i && (t.gap.is_break() || (!through_pauses && (!toks[j - 1].post.is_empty() || !t.pre.is_empty())))) {
            return None;
        }
        let mut it = parts(&t.low).peekable();
        while let Some(w) = it.next() {
            let want = p.words.get(k)?;
            let last = k + 1 == p.words.len() && it.peek().is_none();
            let w = if last && !ending.is_empty() { w.strip_suffix(ending)? } else { w };
            if w != want {
                return None;
            }
            k += 1;
        }
        j += 1;
    }
    let (a, z) = (&toks[i], &toks[j - 1]);
    (a.pre.ends_with(&p.pre) && z.post.starts_with(&p.post)).then_some(j - i)
}

fn present(toks: &[Tok]) -> HashSet<&str> {
    let mut s = HashSet::with_capacity(toks.len().min(4096));
    for t in toks {
        for w in parts(&t.low) {
            s.insert(w);
            if let Some(base) = w.strip_suffix("'s") {
                s.insert(base);
            }
        }
    }
    s
}

/// Expand snippet triggers. Returns the expansion when the utterance was nothing but a trigger.
pub fn snippets(doc: &mut Doc, list: &[Snippet]) -> Option<String> {
    if list.is_empty() || doc.toks.is_empty() {
        return None;
    }
    let toks = std::mem::take(&mut doc.toks);
    let set = Phrases::new(list.iter().enumerate().filter(|(_, s)| !s.expansion.is_empty()).map(|(k, s)| (k, s.trigger.as_str())), &present(&toks), false);
    if set.by_first.is_empty() {
        doc.toks = toks;
        return None;
    }
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut i = 0;
    while i < toks.len() {
        let Some((n, p, _)) = set.at(&toks, i, true, false) else {
            out.push(toks[i].clone());
            i += 1;
            continue;
        };
        let expansion = &list[p.target].expansion;
        let mut t = Doc::merge(&toks, i, n, expansion.as_str(), EditKind::Snippet);
        t.flags |= SNIP | NOCAP;
        if n == toks.len() {
            t.pre.clear();
            t.post.clear();
            doc.toks = vec![t];
            return Some(expansion.clone());
        }
        // The expansion brings its own ending: "Regards,\nSam" needs no comma after it.
        if expansion.ends_with(|c: char| c.is_whitespace() || is_mark(c)) {
            t.strip_marks();
        }
        out.push(t);
        i += n;
    }
    doc.toks = out;
    None
}

pub struct Dictionary<'d> {
    list: &'d [DictionaryEntry],
    exact: Phrases,
    /// Letters and digits only, for words the recogniser split: "git hub", "a p i".
    squashed: HashMap<String, usize>,
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

impl<'d> Dictionary<'d> {
    pub fn new(list: &'d [DictionaryEntry], toks: &[Tok]) -> Dictionary<'d> {
        let present = present(toks);
        let forms = list.iter().enumerate().filter(|(_, e)| !e.word.trim().is_empty()).flat_map(|(k, e)| std::iter::once((k, e.word.as_str())).chain(e.sounds_like.iter().map(move |s| (k, s.as_str()))));
        let exact = Phrases::new(forms, &present, true);
        // Two-byte heads of the words present, to skip most entries without allocating.
        let mut squashed = HashMap::new();
        let heads: HashSet<char> = toks.iter().filter_map(|t| t.low.chars().next()).collect();
        for (k, e) in list.iter().enumerate() {
            let Some(c) = e.word.chars().find(|c| c.is_alphanumeric()) else { continue };
            if e.word.len() >= 3 && c.to_lowercase().next().is_some_and(|c| heads.contains(&c)) {
                let s = squash(&e.word);
                if s.len() >= 3 {
                    squashed.entry(s).or_insert(k);
                }
            }
        }
        Dictionary { list, exact, squashed }
    }

    /// Exact words and "sounds like" forms, then words the recogniser split in pieces.
    pub fn apply(&self, doc: &mut Doc) {
        let toks = std::mem::take(&mut doc.toks);
        let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
        let mut i = 0;
        let mut buf = String::new();
        while i < toks.len() {
            if let Some((n, p, end)) = self.exact.at(&toks, i, false, true) {
                let word = self.list[p.target].word.trim();
                // Punctuation inside the entry replaces the same marks around the token.
                let mut t = Doc::merge(&toks, i, n, format!("{word}{end}"), EditKind::Dictionary);
                t.pre.truncate(t.pre.len() - p.pre.len());
                t.post.drain(..p.post.len());
                finish(&mut t);
                out.push(t);
                i += n;
                continue;
            }
            if let Some((n, k, end)) = self.split_word(&toks, i, &mut buf) {
                let mut t = Doc::merge(&toks, i, n, format!("{}{end}", self.list[k].word.trim()), EditKind::Dictionary);
                finish(&mut t);
                out.push(t);
                i += n;
                continue;
            }
            out.push(toks[i].clone());
            i += 1;
        }
        doc.toks = out;
    }

    fn split_word(&self, toks: &[Tok], i: usize, buf: &mut String) -> Option<(usize, usize, &'static str)> {
        if self.squashed.is_empty() || toks[i].has(LOCK | SYM) {
            return None;
        }
        let v = View(toks);
        buf.clear();
        let mut letters = true;
        let mut best = None;
        for n in 1..=6 {
            let Some(t) = toks.get(i + n - 1) else { break };
            if t.has(LOCK | SYM) || buf.len() + t.low.len() > 60 || (n > 1 && !v.flows(i + n - 2)) {
                break;
            }
            letters &= t.low.chars().count() == 1;
            if n > 3 && !letters {
                break;
            }
            let (low, end) = match t.low.strip_suffix("'s") {
                Some(b) if !b.is_empty() => (b, "'s"),
                _ => (t.low.as_str(), ""),
            };
            buf.extend(low.chars().filter(|c| c.is_alphanumeric()));
            let single = n == 1;
            // One word only counts when punctuation inside it differs ("nodejs", "wi-fi").
            if (single || letters || buf.len() >= 5) && buf.len() >= 3 && !crate::lexicon::common(buf) {
                if let Some(&k) = self.squashed.get(buf.as_str()) {
                    best = Some((n, k, end));
                }
            }
            if !end.is_empty() {
                break;
            }
        }
        best
    }

    /// Near misses by sound and spelling, for words that are not English words.
    pub fn fuzzy(&self, doc: &mut Doc) {
        struct Cand {
            low: Vec<char>,
            key: String,
            loose: String,
            k: usize,
        }
        // Only words that begin with sounds present in the unknown words are worth preparing.
        let unknown = |t: &Tok| {
            let base = t.low.strip_suffix("'s").unwrap_or(&t.low);
            !(t.has(LOCK | SYM) || t.low.len() < 3 || t.low.len() > 40 || (t.all_caps() && t.low.len() <= 5) || !base.chars().all(char::is_alphabetic) || crate::lexicon::common(base) && crate::lexicon::proper(base).is_none())
        };
        let heads: HashSet<char> = doc.toks.iter().filter(|t| unknown(t)).filter_map(|t| crate::sound::head(&t.low)).collect();
        if heads.is_empty() {
            return;
        }
        let mut cands: Option<Vec<Cand>> = None;
        let mut seen: HashMap<String, Option<(usize, bool)>> = HashMap::new();
        let mut budget = 3_000_000usize;
        for t in doc.toks.iter_mut() {
            if !unknown(t) {
                continue;
            }
            let (base, end) = match t.low.strip_suffix("'s") {
                Some(b) => (b, "'s"),
                None => (t.low.as_str(), ""),
            };
            let hit = match seen.get(base) {
                Some(h) => *h,
                None => {
                    let cands = cands.get_or_insert_with(|| {
                        self.list
                            .iter()
                            .enumerate()
                            .filter(|(_, e)| {
                                let w = e.word.trim();
                                w.len() >= 3 && crate::sound::head(w).is_some_and(|c| heads.contains(&c)) && w.chars().all(char::is_alphabetic)
                            })
                            .map(|(k, e)| {
                                let s = lower(e.word.trim());
                                let key = crate::sound::key(&s);
                                Cand { low: s.chars().collect(), loose: crate::sound::loosen(&key), key, k }
                            })
                            .collect()
                    });
                    if budget < cands.len() {
                        break;
                    }
                    budget -= cands.len();
                    let word: Vec<char> = base.chars().collect();
                    let key = crate::sound::key(base);
                    let loose = crate::sound::loosen(&key);
                    // A known name is only respelled to something that sounds the same.
                    let known = crate::lexicon::proper(base).is_some();
                    let mut best: Option<(usize, usize, bool)> = None;
                    let mut tie = false;
                    for c in cands.iter() {
                        let (a, b) = (word.len(), c.low.len());
                        if a.abs_diff(b) > 3 || c.low == word {
                            continue;
                        }
                        // Plural of an entry.
                        if a == b + 1 && word[a - 1] == 's' && word[..b] == c.low[..] {
                            best = Some((0, c.k, true));
                            tie = false;
                            break;
                        }
                        let long = a.max(b);
                        let same = key == c.key;
                        if !same && (known || long < 6) {
                            continue;
                        }
                        let limit = if known {
                            1
                        } else if same {
                            (long / 3).max(1)
                        } else if loose == c.loose {
                            (long / 4).max(1)
                        } else if word[0] == c.low[0] && a.min(b) >= 6 {
                            1
                        } else {
                            continue;
                        };
                        let d = crate::sound::distance(&word, &c.low, limit);
                        if d > limit || (long < 4 && d > 1) {
                            continue;
                        }
                        match best {
                            Some((bd, _, _)) if d > bd => {}
                            Some((bd, bk, _)) if d == bd && self.list[bk].word != self.list[c.k].word => tie = true,
                            _ => {
                                best = Some((d, c.k, false));
                                tie = false;
                            }
                        }
                    }
                    let hit = best.filter(|_| !tie).map(|(_, k, plural)| (k, plural));
                    seen.insert(base.to_string(), hit);
                    hit
                }
            };
            if let Some((k, plural)) = hit {
                let text = format!("{}{}{end}", self.list[k].word.trim(), if plural { "s" } else { "" });
                t.set(text, EditKind::Dictionary);
                finish(t);
            }
        }
    }
}

fn finish(t: &mut Tok) {
    t.flags |= LOCK | DICT;
    // An entry in lower case ("npm") stays that way at the start of a sentence.
    if !t.first_upper() && t.text.starts_with(char::is_alphabetic) {
        t.flags |= NOCAP;
    }
}
