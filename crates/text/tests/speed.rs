//! Time limits. The strict ones only apply to optimised builds.

use std::time::{Duration, Instant};
use uttered_text::*;

const STORY: &str = "So, um, I think the the meeting is at three thirty pm on March third, actually March fourth, and we need twenty five chairs. \
Send it to john dot smith at gmail dot com comma please. I mean, it's like really important, you know? We spent five hundred dollars \
on Supabase and Kubernets last week period new line First, buy milk. Second, call Bob. The quick brown dog went over the quiet river. ";

fn best(mut f: impl FnMut()) -> Duration {
    (0..5)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed()
        })
        .min()
        .unwrap_or_default()
}

fn limit(name: &str, took: Duration, ms: u64) {
    println!("{name}: {took:?} (limit {ms} ms)");
    let allowed = if cfg!(debug_assertions) { ms * 40 } else { ms };
    assert!(took < Duration::from_millis(allowed), "{name} took {took:?}, limit {allowed} ms");
}

fn words(n: usize) -> String {
    STORY.split_whitespace().cycle().take(n).collect::<Vec<_>>().join(" ")
}

#[test]
fn ten_thousand_words() {
    let raw = words(10_000);
    let o = CleanOptions::default();
    limit("10,000 words", best(|| drop(clean(&raw, &o))), 50);
    limit("1,000 words", best(|| drop(clean(&words(1_000), &o))), 20);
}

#[test]
fn five_thousand_dictionary_entries() {
    let raw = words(200);
    let mut o = CleanOptions::default();
    let plain = best(|| drop(clean(&raw, &o)));
    for k in 0..5_000 {
        let s: String = (0..7).map(|j| char::from(b'a' + ((k * 7 + j * (k % 23 + 3)) % 26) as u8)).collect();
        o.dictionary.push(DictionaryEntry { word: format!("{}{s}", ["Ka", "Su", "The", "Ma"][k % 4]), sounds_like: vec![format!("{s} {k}")] });
    }
    let full = best(|| drop(clean(&raw, &o)));
    limit("5,000 entries", full.saturating_sub(plain), 20);
}

/// Twice the input should take about twice the time, not four times.
#[test]
fn no_blow_up_on_hostile_text() {
    let o = CleanOptions {
        dictionary: vec![DictionaryEntry { word: "Alpha Alpha Beta".into(), sounds_like: vec!["a a a a a b".into()] }],
        snippets: vec![Snippet { trigger: "no no no no wait".into(), expansion: "x".into() }],
        ..CleanOptions::default()
    };
    // E54 and friends.
    let seeds = [
        "um ", "no ", "scratch that ", "the ", "actually ", "a ", "i mean ", "comma ", "period ", "open quote ", "close quote ", "quote ", "dot ", "w dot ", "a dot com ", "one ", "first ", "one hundred ",
        "at ", "slash ", "hyphen ", "new line ", "bullet ", "emoji ", "fire emoji ", "you know, ", "- ", "\"", ".", "...a", "—", "字", "嗯，", "e\u{301}", "👩‍👩‍👧", "a", "1", "1 ", "twenty ", "1. a ", "double five ", "x-", "'",
        "2, actually 3 ", "wh- ", "five and ", "\n", "\0", "press enter ", "first a second b ",
    ];
    for s in seeds {
        // Small first, so a quadratic rule is named quickly instead of hanging the run.
        let small = s.repeat(100_000 / s.len());
        let t = Instant::now();
        drop(clean(&small, &o));
        let allowed = if cfg!(debug_assertions) { 20_000 } else { 400 };
        assert!(t.elapsed() < Duration::from_millis(allowed), "100 kB of {s:?} took {:?}", t.elapsed());
        let big = s.repeat(1_000_000 / s.len());
        let t = Instant::now();
        let r = clean(&big[..], &o);
        let took = t.elapsed();
        let allowed = if cfg!(debug_assertions) { 60_000 } else { 3_000 };
        assert!(took < Duration::from_millis(allowed), "1 MB of {s:?} took {took:?}");
        drop(join(Some(&big), &r.text, Some(&big), &o));
        if took > Duration::from_millis(700) && !cfg!(debug_assertions) {
            println!("slowest: {s:?} {took:?}");
        }
    }
}
