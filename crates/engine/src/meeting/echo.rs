//! Finds lines that the microphone heard from the loudspeakers.
//!
//! Without headphones, the other side comes out of the loudspeakers and into
//! the microphone, and would be written twice. An echo is the same words at the
//! same moment, a fixed short time later. Somebody who repeats what was said
//! does it after it was said.

use super::SpokenLine;
use crate::Word;
use std::collections::VecDeque;

/// How long after the sound card played a word the microphone may hear it, and
/// how much before, because the times are not exact.
const BEFORE_MS: u64 = 300;
const AFTER_MS: u64 = 500;
/// So much of a line has to be the same.
const SHARE: f32 = 0.6;
/// Shorter lines must be the same in every word, and prove nothing.
const LONG: usize = 4;
/// So many long lines prove that loudspeakers are on.
const PROOFS: usize = 3;
/// Words of the other side are kept for so long.
const KEEP_MS: u64 = 5 * 60_000;

/// A word without what two recognitions of it may disagree on.
fn bare(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn bare_words<'a>(words: impl IntoIterator<Item = &'a Word>) -> Vec<(u64, String)> {
    words.into_iter().map(|w| (w.at_ms, bare(&w.text))).filter(|(_, w)| !w.is_empty()).collect()
}

/// Number of words of `you`, and how many of them `them` said in the same order
/// at the same time.
fn shared(you: &[Word], them: &[(u64, String)]) -> (usize, usize) {
    let you = bare_words(you);
    let (Some(first), Some(last)) = (you.first(), you.last()) else { return (0, 0) };
    let near: Vec<&(u64, String)> =
        them.iter().filter(|t| t.0 + AFTER_MS >= first.0 && t.0 <= last.0 + BEFORE_MS).collect();
    // The longest common order, where only words at the same time are equal.
    let mut best = vec![0usize; near.len() + 1];
    for (at, word) in &you {
        let mut diagonal = 0;
        for (j, (said, other)) in near.iter().map(|t| (t.0, &t.1)).enumerate() {
            let same = word == other && said <= at + BEFORE_MS && *at <= said + AFTER_MS;
            let above = best[j + 1];
            best[j + 1] = if same { diagonal + 1 } else { above.max(best[j]) };
            diagonal = above;
        }
    }
    (you.len(), best[near.len()])
}

fn matches(you: &[Word], them: &[(u64, String)]) -> Option<usize> {
    let (words, same) = shared(you, them);
    let enough = if words < LONG { same == words } else { same as f32 >= SHARE * words as f32 };
    (words > 0 && enough).then_some(words)
}

/// Whether `you` is `them` heard from the loudspeakers. The times of both are in
/// the same recording.
pub fn is_echo(you: &[Word], them: &[Word]) -> bool {
    matches(you, &bare_words(them)).is_some()
}

/// Judges the lines of one meeting.
///
/// Store the answer of [`EchoCheck::you`] with the line. It counts only once
/// [`EchoCheck::proven`] is true, and then for all lines of the meeting: with
/// headphones it never is, and a short answer that happens to be the same is
/// not lost.
#[derive(Debug, Default)]
pub struct EchoCheck {
    them: VecDeque<(u64, String)>,
    proofs: usize,
}

impl EchoCheck {
    /// For a meeting that goes on after a crash and was proven before.
    pub fn proven_before() -> Self {
        Self { proofs: PROOFS, ..Self::default() }
    }

    /// Takes in a line of the other side.
    pub fn them(&mut self, line: &SpokenLine) {
        self.them.extend(bare_words(&line.words));
        let old = line.end_ms.saturating_sub(KEEP_MS);
        while self.them.front().is_some_and(|w| w.0 < old) {
            self.them.pop_front();
        }
    }

    /// Whether this line of the microphone matches. Ask when the other side is
    /// known up to half a second after its end.
    pub fn you(&mut self, line: &SpokenLine) -> bool {
        let words = matches(&line.words, self.them.make_contiguous());
        if words.is_some_and(|n| n >= LONG) {
            self.proofs += 1;
        }
        words.is_some()
    }

    /// Loudspeakers are on.
    pub fn proven(&self) -> bool {
        self.proofs >= PROOFS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One word every 300 ms.
    fn said(text: &str, from_ms: u64) -> SpokenLine {
        let words: Vec<Word> = text
            .split_whitespace()
            .enumerate()
            .map(|(i, w)| {
                let at_ms = from_ms + i as u64 * 300;
                Word { text: w.into(), at_ms, end_ms: at_ms + 250 }
            })
            .collect();
        let end_ms = words.last().map_or(from_ms, |w| w.end_ms);
        SpokenLine { start_ms: from_ms, end_ms, text: text.into(), words }
    }

    fn echo(you: &str, at: u64, them: &str, then: u64) -> bool {
        is_echo(&said(you, at).words, &said(them, then).words)
    }

    #[test]
    fn the_same_words_at_the_same_time_are_an_echo() {
        assert!(echo("We should ship it on Friday.", 10_120, "we should ship it on Friday", 10_000));
        // Heard badly, a little early, or late like a wireless loudspeaker.
        assert!(echo("we could ship it Friday", 10_100, "We should ship it on Friday.", 10_000));
        assert!(echo("ship it on Friday then", 9_750, "ship it on Friday then", 10_000));
        assert!(echo("ship it on Friday then", 10_480, "ship it on Friday then", 10_000));
        // Only a part of a long line of theirs, and a short one that is all theirs.
        assert!(echo("the whole thing again", 11_250, "and then we do the whole thing again tomorrow", 10_000));
        assert!(echo("Okay.", 10_100, "okay", 10_000));
    }

    /// Product's objection: a promise repeated back must never be lost.
    #[test]
    fn somebody_who_repeats_it_is_not_an_echo() {
        for them in ["We should ship it on Friday.", "Friday works", "Yes, Friday works for me."] {
            let end = said(them, 10_000).end_ms;
            for pause in [300, 500, 1_000] {
                assert!(!echo(them, end + pause, them, 10_000), "{them} after {pause} ms");
            }
        }
        // And both at once, but not the same.
        assert!(!echo("No, Monday is better", 10_000, "So Friday it is then", 10_000));
        assert!(!echo("Okay, next", 10_000, "okay", 10_000));
        assert!(!echo("on Friday ship it should we", 10_000, "we should ship it on Friday", 10_000));
        assert!(!is_echo(&[], &said("hello", 0).words));
        assert!(!is_echo(&said("...", 0).words, &said("...", 0).words));
    }

    #[test]
    fn it_counts_only_when_three_long_lines_prove_it() {
        let mut check = EchoCheck::default();
        for i in 0..5 {
            let at = i * 10_000;
            check.them(&said("Right.", at));
            assert!(check.you(&said("Right.", at + 100)), "the line is marked");
            assert!(!check.proven(), "short ones prove nothing");
        }
        for i in 5..8 {
            assert!(!check.proven());
            check.them(&said("this is a long line", i * 10_000));
            assert!(check.you(&said("this is a long line", i * 10_000 + 100)));
        }
        assert!(check.proven() && EchoCheck::proven_before().proven());
        assert!(!check.you(&said("and this one is mine", 80_000)));
    }

    /// Lines of a real meeting, see tests/data/README.txt.
    fn meeting(track: &str) -> Vec<SpokenLine> {
        include_str!("../../tests/data/echo.tsv")
            .lines()
            .filter_map(|line| line.strip_prefix(track)?.strip_prefix('\t'))
            .map(|line| {
                let words: Vec<Word> = line
                    .split(' ')
                    .map(|w| {
                        let (at, text) = w.split_once(':').unwrap();
                        let at_ms = at.parse().unwrap();
                        Word { text: text.into(), at_ms, end_ms: at_ms + 200 }
                    })
                    .collect();
                let text = words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
                SpokenLine { start_ms: words[0].at_ms, end_ms: words[words.len() - 1].end_ms, text, words }
            })
            .collect()
    }

    /// Judges a track of the real meeting: the check, the echoes, and the rest.
    fn judged(track: &str) -> (EchoCheck, Vec<SpokenLine>, Vec<SpokenLine>) {
        let mut check = EchoCheck::default();
        meeting("them").iter().for_each(|line| check.them(line));
        let (echoes, kept) = meeting(track).into_iter().partition(|line| check.you(line));
        (check, echoes, kept)
    }

    #[test]
    fn in_a_real_meeting_headphones_lose_nothing() {
        let (check, echoes, kept) = judged("headphones");
        assert!(!check.proven(), "{echoes:#?}");
        assert!(kept.len() >= 15, "there is something to lose");
    }

    #[test]
    fn in_a_real_meeting_loudspeakers_are_found_and_the_person_stays() {
        let (check, echoes, kept) = judged("loudspeakers");
        assert!(check.proven());
        // What the other side said is gone, but for a few short words.
        let words = |lines: &[SpokenLine]| lines.iter().map(|l| l.words.len()).sum::<usize>();
        let them = meeting("them");
        let all: Vec<Word> = them.iter().flat_map(|l| l.words.clone()).collect();
        let doubled: Vec<SpokenLine> = kept
            .iter()
            .filter(|line| {
                let (words, same) = shared(&line.words, &bare_words(&all));
                same * 2 > words
            })
            .cloned()
            .collect();
        assert!(words(&echoes) * 10 > words(&them) * 8, "{} of {}", words(&echoes), words(&them));
        assert!(words(&doubled) * 20 < words(&them), "{doubled:#?}");
        // Nothing that was hidden is what the person said at that moment. (Some
        // of that is missing all the same: the recogniser cannot hear it under
        // loudspeakers that are as loud.)
        let own: Vec<Word> = meeting("headphones").iter().flat_map(|l| l.words.clone()).collect();
        for line in &echoes {
            let (words, same) = shared(&line.words, &bare_words(&own));
            assert!(same * 2 <= words, "hidden: {}", line.text);
        }
    }

    #[test]
    fn old_words_are_forgotten() {
        let mut check = EchoCheck::default();
        for minute in 0..120 {
            check.them(&said("nothing but the same old words", minute * 60_000));
        }
        assert!(check.them.len() <= 7 * 6, "{}", check.them.len());
    }
}
