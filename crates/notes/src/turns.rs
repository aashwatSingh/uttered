//! The transcript as the model reads it: what one side said in one go, numbered.

use crate::{Line, Side};
use std::ops::Range;

#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub side: Side,
    pub text: String,
    /// The lines it is made of.
    pub lines: Vec<(i64, String)>,
    end_ms: i64,
}

/// A longer pause than this begins a new turn.
const PAUSE_MS: i64 = 4_000;
const LONG: usize = 300;
/// What the model reads at once. About seven minutes of talk.
const PART_TOKENS: usize = 2_400;
/// A last part smaller than this goes with the one before.
const SCRAP_TOKENS: usize = 600;

pub fn join(lines: &[Line]) -> Vec<Turn> {
    let mut lines: Vec<&Line> = lines.iter().filter(|l| !only_noise(&l.text)).collect();
    lines.sort_by_key(|l| (l.start_ms, l.n));
    let mut turns: Vec<Turn> = vec![];
    for l in lines {
        let text = l.text.split_whitespace().collect::<Vec<_>>().join(" ");
        match turns.last_mut() {
            Some(t) if t.side == l.side && t.text.len() < LONG && l.start_ms - t.end_ms < PAUSE_MS => {
                t.text.push(' ');
                t.text.push_str(&text);
                t.lines.push((l.n, text));
                t.end_ms = l.end_ms;
            }
            _ => turns.push(Turn { side: l.side, text: text.clone(), lines: vec![(l.n, text)], end_ms: l.end_ms }),
        }
    }
    turns
}

/// "Mm-hmm." says nothing. "Yeah." may be somebody agreeing, so it stays.
fn only_noise(text: &str) -> bool {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .all(|w| matches!(w, "mm" | "hm" | "hmm" | "um" | "uh" | "ah" | "oh" | "er" | "erm" | "äh" | "ähm" | "euh"))
}

/// A guess on the high side: four letters to a token in Latin script, one sign in others.
fn tokens(text: &str) -> usize {
    let (plain, other) = text.chars().fold((0, 0), |(p, o), c| if (c as u32) < 0x250 { (p + 1, o) } else { (p, o + 1) });
    plain / 4 + other + 7
}

pub fn parts(turns: &[Turn]) -> Vec<Range<usize>> {
    let size = |r: Range<usize>| turns[r].iter().map(|t| tokens(&t.text)).sum::<usize>();
    let (mut out, mut from) = (vec![], 0);
    while from < turns.len() {
        let (mut to, mut n) = (from, 0);
        while to < turns.len() && (to == from || n < PART_TOKENS) {
            n += tokens(&turns[to].text);
            to += 1;
        }
        if size(to..turns.len()) < SCRAP_TOKENS {
            to = turns.len();
        }
        out.push(from..to);
        from = to;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(n: i64, side: Side, at: i64, text: &str) -> Line {
        Line { n, side, start_ms: at, end_ms: at + 1_000, text: text.into() }
    }

    #[test]
    fn joins_one_side_until_it_pauses_or_the_other_speaks() {
        use Side::*;
        let t = join(&[
            line(3, You, 9_500, "The third line."),
            line(1, You, 0, "So  we"),
            line(2, You, 1_200, "begin."),
            line(4, Them, 10_600, "Mm-hmm."),
            line(5, You, 10_900, "And on."),
            line(6, Them, 12_000, "Yeah."),
        ]);
        let seen: Vec<_> = t.iter().map(|t| (t.text.as_str(), t.lines.iter().map(|l| l.0).collect::<Vec<_>>())).collect();
        assert_eq!(seen, [("So we begin.", vec![1, 2]), ("The third line. And on.", vec![3, 5]), ("Yeah.", vec![6])]);
    }

    #[test]
    fn parts_cover_every_turn_once_and_stay_small() {
        for (count, text) in [(1, "hello"), (400, "a sentence of a quite usual length for a meeting"), (300, "これは会議でよくある長さの文です")] {
            let lines: Vec<Line> =
                (0..count).map(|i| line(i, if i % 2 == 0 { Side::You } else { Side::Them }, i * 2_000, text)).collect();
            let turns = join(&lines);
            let parts = parts(&turns);
            assert_eq!(parts.iter().cloned().flatten().collect::<Vec<_>>(), (0..turns.len()).collect::<Vec<_>>());
            for p in &parts {
                let size: usize = turns[p.clone()].iter().map(|t| tokens(&t.text)).sum();
                assert!(size < PART_TOKENS + SCRAP_TOKENS + 100, "{size}");
            }
            assert!(count < 300 || parts.len() > 1);
        }
    }
}
