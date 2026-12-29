//! Properties that must hold for any input at all, and a long random run.
//!
//! The long run takes its size from `UTTERED_FUZZ` (default 60,000 inputs, so a normal test run
//! stays short).

use proptest::prelude::*;
use uttered_text::*;

/// Words that set rules off, so random text hits the interesting paths far more than letters do.
const WORDS: &[&str] = &[
    "um", "uh", "er", "hmm", "you", "know", "I", "i", "mean", "like", "the", "the", "a", "an", "that", "had", "very", "actually", "no", "wait", "sorry", "scratch", "delete", "strike", "that", "make",
    "or", "rather", "comma", "period", "full", "stop", "question", "mark", "exclamation", "point", "new", "line", "paragraph", "open", "close", "quote", "unquote", "paren", "bullet", "dash", "hyphen",
    "colon", "semicolon", "dot", "com", "at", "sign", "slash", "gmail", "john", "John", "Sarah", "monday", "Tuesday", "tomorrow", "march", "may", "third", "first", "second", "one", "two", "three",
    "five", "ten", "twelve", "twenty", "thirty", "hundred", "thousand", "million", "and", "oh", "double", "percent", "dollars", "cents", "pm", "am", "o'clock", "2", "3", "15", "2024", "$20", "3:30",
    "1,200", "20%", "press", "enter", "emoji", "heart", "thumbs", "up", "hashtag", "finally", "number", "things", "list", "is", "are", "to", "in", "of", "it's", "don't", "not", "never", "wh-",
    "b-b-but", "twenty-three", "state", "Supabase", "supabse", "git", "hub", "my", "email", "off", "É", "ß", "İ", "ﬁ", "e\u{301}", "👍", "👩‍👩‍👧", "日本", "嗯，", "مرحبا", "שלום", "\u{202e}", "\u{200d}", "—", "-", "...", "…",
    "\"", "(", ")", "“", "”", "'", "&", "@", "#", "/", "\\", "U.S.", "p.m.", "Dr.", "etc.", "\u{a0}", "\u{feff}", "\0", "\u{1b}[31m", "\r\n", "\n", "\n\n", "\t", "minus", "half", "plus", "point",
];

const MARKS: &[&str] = &["", "", "", "", "", ",", ".", "?", "!", ";", ":", "...", "\"", ")", "-", "—", "’", "。"];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn text(&mut self) -> String {
        let mut s = String::new();
        let n = 1 + self.below(24);
        for _ in 0..n {
            if self.below(40) == 0 {
                // Raw noise.
                for _ in 0..self.below(6) {
                    s.push(char::from_u32(self.next() as u32 % 0x11_0000).unwrap_or('x'));
                }
            }
            s.push_str(WORDS[self.below(WORDS.len())]);
            s.push_str(MARKS[self.below(MARKS.len())]);
            if self.below(30) != 0 {
                s.push(' ');
            }
        }
        s
    }
    fn options(&mut self) -> CleanOptions {
        let mut o = options();
        let b = self.next();
        o.tone = [Tone::Formal, Tone::Casual, Tone::VeryCasual][self.below(3)];
        o.category = [Category::Other, Category::Email, Category::Code][self.below(3)];
        o.terminal = b & 7 == 0;
        o.language = ["auto", "en", "en", "en-GB", "de", "ja", "tr"][self.below(7)].into();
        o.cleanup.level = if b & 0xf0 == 0 { Level::None } else { Level::Medium };
        o.cleanup.press_enter_command = b & 0x100 != 0;
        if b & 0x200 != 0 {
            o.dictionary.clear();
        }
        if b & 0x400 != 0 {
            o.snippets.clear();
        }
        o
    }
}

fn options() -> CleanOptions {
    let d = |w: &str, s: &[&str]| DictionaryEntry { word: w.into(), sounds_like: s.iter().map(|s| s.to_string()).collect() };
    let s = |t: &str, e: &str| Snippet { trigger: t.into(), expansion: e.into() };
    CleanOptions {
        dictionary: vec![d("Supabase", &[]), d("GitHub", &["get hub"]), d("Jon", &["john"]), d("C++", &["see plus plus"]), d("(a)", &[]), d("", &[""]), d("...", &[","]), d("日本", &[])],
        snippets: vec![s("my email", "me@example.com"), s("sign off", "Regards,\nSam\n"), s("", "x"), s("um", "um um"), s("...", "dots")],
        ..CleanOptions::default()
    }
}

fn even(s: &str) -> String {
    s.split('\n').map(|l| l.split([' ', '\t', '\r', '\0']).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n")
}

/// Everything that must be true of any result.
fn check(raw: &str, o: &CleanOptions) -> Result<(), String> {
    let r = clean(raw, o);
    if r != clean(raw, o) {
        return Err("two runs differ".into());
    }
    let mut end = 0;
    let units: Vec<u16> = raw.encode_utf16().collect();
    for e in &r.edits {
        let n = e.from.encode_utf16().count();
        if e.at < end || units.get(e.at..e.at + n).is_none_or(|u| String::from_utf16_lossy(u) != e.from) {
            return Err(format!("edit does not fit the raw text: {e:?}"));
        }
        end = e.at + n;
        if e.kind == EditKind::Polish {
            return Err("polish edit".into());
        }
    }
    if o.terminal && r.text.ends_with(['\n', '\r']) {
        return Err("line break at the end in a terminal".into());
    }
    let j = join(Some("some words"), &r.text, Some("and more"), o);
    let k = join(None, &r.text, None, o);
    if j.chars().count() + 1 < r.text.chars().count() || k.len() < r.text.len() {
        return Err("join lost text".into());
    }
    Ok(())
}

/// Each at most once per utterance, so a word in the output can be traced to its place.
const ORDER: &[&str] = &[
    "actually", "sorry", "no", "wait", "scratch", "that", "i", "mean", "rather", "make", "or", "delete", "at", "on", "the", "a", "in", "to", "two", "ten", "15", "thirty", "3", "$20", "monday", "tomorrow",
    "red", "blue", "left", "right", "coffees", "chairs", "coffee", "people", "meet", "need", "we", "send", "office", "is", "pm", "percent", "um", "third", "march", "him", "her", "instead",
];

/// Words a correction may put in the place of another of their kind.
const VALUES: &[&str] = &["two", "ten", "15", "thirty", "3", "20", "10", "30", "monday", "tomorrow", "red", "blue", "left", "right", "third", "march", "him", "her", "pm", "percent"];

/// An edit that replaces nothing may only add punctuation, spaces and line breaks.
fn no_words_from_nowhere(raw: &str, r: &CleanResult) -> Result<(), TestCaseError> {
    for e in &r.edits {
        prop_assert!(!e.from.is_empty() || !e.to.chars().any(char::is_alphanumeric), "{:?}: {:?}", raw, e);
    }
    Ok(())
}

/// Inputs that once failed.
#[test]
fn past_failures() {
    let o = CleanOptions { language: "en".into(), ..CleanOptions::default() };
    for raw in ["one scratch sorry ten 15", "3 tomorrow actually thirty pm", "3 tomorrow actually four pm", "quote dash you unquote", "quote bullet bullet unquote", "had hyphen dash you"] {
        assert_eq!(check(raw, &options()), Ok(()));
        let r = clean(raw, &o);
        assert_eq!(even(&replay(raw, &r.edits)).trim(), even(&r.text).trim(), "{raw:?}");
        assert!(no_words_from_nowhere(raw, &r).is_ok(), "{raw:?}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: std::env::var("UTTERED_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(4000), failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn any_string_is_safe(s in any::<String>()) {
        prop_assert_eq!(check(&s, &options()), Ok(()));
    }

    #[test]
    fn any_words_are_safe(words in prop::collection::vec(prop::sample::select(WORDS), 0..40)) {
        prop_assert_eq!(check(&words.join(" "), &options()), Ok(()));
    }

    /// Plain words with nothing to fix come through word for word.
    #[test]
    fn plain_words_survive(words in prop::collection::vec("(cat|dog|house|green|garden|walks|runs|table|window|sleeps|river|paper|quiet|stone|bread|slowly)", 1..30)) {
        let raw = words.join(" ");
        let text = clean(&raw, &CleanOptions::default()).text.to_lowercase();
        prop_assert_eq!(text.trim_end_matches(['.', '?']), raw);
    }

    /// Negations are never lost, whatever surrounds them, unless the speaker took the words back.
    #[test]
    fn negations_survive(words in prop::collection::vec("(um|uh|not|never|the|I|we|go|like|you|know|don't|can't|it|is|very|two|comma)", 1..25)) {
        let raw = words.join(" ");
        let text = clean(&raw, &CleanOptions::default()).text.to_lowercase();
        for w in ["not", "never", "don't", "can't"] {
            let count = |s: &str| s.split(|c: char| !(c.is_alphanumeric() || c == '\'')).filter(|x| *x == w).count();
            // Stutter removal may drop a repeated phrase, but at least one copy stays.
            prop_assert!(count(&raw.to_lowercase()) == 0 || count(&text) > 0, "{:?} -> {:?}", raw, text);
        }
    }

    /// The stored edits rebuild the written text.
    #[test]
    fn edits_replay(words in prop::collection::vec(prop::sample::select(&WORDS[..120]), 1..30)) {
        let raw = words.join(" ");
        let o = CleanOptions { language: "en".into(), ..CleanOptions::default() };
        let r = clean(&raw, &o);
        let (a, b) = (even(&replay(&raw, &r.edits)), even(&r.text));
        prop_assert_eq!(a.trim(), b.trim(), "{:?} {:?}", raw, r.edits);
    }

    /// Words stay in the order they were said. The one exception is a value put in the place of
    /// the value it corrects: "Tuesday at 2, actually Wednesday" to "Wednesday at 2".
    #[test]
    fn kept_words_stay_in_order(words in Just(ORDER.to_vec()).prop_shuffle(), n in 1usize..24, commas in any::<u32>()) {
        let words = &words[..n];
        let raw: String = words.iter().enumerate().map(|(i, w)| format!("{w}{} ", if commas >> (i % 32) & 1 == 1 { "," } else { "" })).collect();
        let r = clean(&raw, &CleanOptions { language: "en".into(), ..CleanOptions::default() });
        let mut last = 0;
        for w in r.text.to_lowercase().split(|c: char| !(c.is_alphanumeric() || c == '\'')).filter(|w| !w.is_empty()) {
            if VALUES.contains(&w) {
                continue;
            }
            if let Some(at) = words.iter().position(|x| *x == w) {
                prop_assert!(at >= last, "{:?} moved: {:?} -> {:?}", w, raw, r.text);
                last = at;
            }
        }
        no_words_from_nowhere(&raw, &r)?;
    }

    #[test]
    fn nothing_is_made_up(words in prop::collection::vec(prop::sample::select(&WORDS[..120]), 1..30)) {
        let raw = words.join(" ");
        no_words_from_nowhere(&raw, &clean(&raw, &CleanOptions { language: "en".into(), ..CleanOptions::default() }))?;
    }

    /// Text only disappears when it was hesitation, a command, or taken back.
    #[test]
    fn real_words_never_vanish(words in prop::collection::vec("(um|uh|hmm|like|you|know|I|mean|the|comma|period|new|line|two|dot|com|first|open|quote)", 1..12)) {
        let raw = words.join(" ");
        let real = words.iter().any(|w| !matches!(w.as_str(), "um" | "uh" | "hmm" | "comma" | "period" | "new" | "line" | "open" | "quote"));
        if real {
            prop_assert!(!clean(&raw, &CleanOptions::default()).text.trim().is_empty(), "{:?}", raw);
        }
    }

    #[test]
    fn snippets_are_byte_for_byte(x in "[ -~\n\t]{1,60}") {
        prop_assume!(!x.trim().is_empty());
        let o = CleanOptions { snippets: vec![Snippet { trigger: "insert block".into(), expansion: x.clone() }], ..CleanOptions::default() };
        prop_assert_eq!(&clean("Insert block.", &o).text, &x);
        prop_assert_eq!(&join(None, &x, None, &o), &x);
        let r = clean("please insert block here now", &o).text;
        prop_assert!(r.contains(&x), "{:?} in {:?}", x, r);
    }
}

#[test]
fn long_random_run() {
    let n: u64 = std::env::var("UTTERED_FUZZ").ok().and_then(|s| s.parse().ok()).unwrap_or(60_000);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4) as u64;
    let handles: Vec<_> = (0..threads)
        .map(|t| {
            std::thread::spawn(move || {
                let mut rng = Rng(0x5eed + t * 7919);
                for _ in 0..n / threads {
                    let (raw, o) = (rng.text(), rng.options());
                    let done = std::panic::catch_unwind(|| check(&raw, &o));
                    match done {
                        Ok(Ok(())) => {}
                        Ok(Err(e)) => panic!("{e}\n{raw:?}\n{o:?}"),
                        Err(_) => panic!("panicked on\n{raw:?}\n{o:?}"),
                    }
                }
            })
        })
        .collect();
    for h in handles {
        h.join().expect("a worker failed");
    }
    println!("{n} random inputs");
}

/// Cleaning finished text again changes nothing: checked over every case in the corpus.
#[test]
fn second_pass_is_quiet() {
    let o = CleanOptions::default();
    let mut loud = Vec::new();
    let mut n = 0;
    for table in [include_str!("corpus/changed.txt"), include_str!("corpus/everyday.txt")] {
        for raw in table.lines().filter(|l| !l.starts_with(['#', '['])).filter_map(|l| l.split_once("=>")).map(|l| l.0.trim()) {
            n += 1;
            let once = clean(raw, &o).text;
            let twice = clean(&once, &o).text;
            if once.trim() != twice.trim() {
                loud.push(format!("  {raw:?}\n    once  {once:?}\n    twice {twice:?}"));
            }
        }
    }
    assert!(loud.is_empty(), "{} of {n} changed again\n{}", loud.len(), loud.join("\n"));
}
