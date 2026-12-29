//! A small phonetic key and a bounded edit distance, for spotting misheard dictionary words.

use crate::token::lower;

/// How a word sounds, roughly: consonants by sound, vowels dropped except at the front.
/// Written for English spellings. Two spellings of one name usually share a key.
pub fn key(w: &str) -> String {
    let c: Vec<char> = w.chars().filter(|c| c.is_alphanumeric()).collect();
    let mut out = String::with_capacity(c.len());
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let vowel = |x: char| matches!(x, 'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'é' | 'è' | 'á' | 'í' | 'ó' | 'ú' | 'ö' | 'ü' | 'ä');
    let mut i = 0;
    if matches!((at(0), at(1)), ('k', 'n') | ('g', 'n') | ('w', 'r') | ('p', 's') | ('p', 'n')) {
        i = 1;
    }
    let start = i;
    while i < c.len() {
        let (x, y) = (at(i), at(i + 1));
        let mut step = 1;
        let code = match x {
            _ if vowel(x) => {
                if i == start { Some('A') } else { None }
            }
            'p' if y == 'h' => {
                step = 2;
                Some('F')
            }
            's' if y == 'h' => {
                step = 2;
                Some('X')
            }
            's' if y == 'c' && at(i + 2) == 'h' => {
                step = 3;
                Some('X')
            }
            'c' if y == 'h' => {
                step = 2;
                Some('C')
            }
            't' if y == 'c' && at(i + 2) == 'h' => {
                step = 3;
                Some('C')
            }
            't' if y == 'h' => {
                step = 2;
                Some('0')
            }
            'g' if y == 'h' => {
                step = 2;
                None
            }
            'c' if matches!(y, 'e' | 'i' | 'y') => Some('S'),
            'c' if y == 'k' => {
                step = 2;
                Some('K')
            }
            'c' | 'q' | 'k' => Some('K'),
            'x' => {
                out.push('K');
                Some('S')
            }
            's' | 'z' => Some('S'),
            'g' if matches!(y, 'e' | 'i') => Some('J'),
            'j' => Some('J'),
            'h' => {
                // Silent after a vowel or before a consonant ("John", "Sarah").
                if vowel(y) && (i == start || !vowel(at(i.wrapping_sub(1)))) && i == start { Some('H') } else { None }
            }
            'w' => {
                if vowel(y) { Some('W') } else { None }
            }
            _ => Some(x.to_ascii_uppercase()),
        };
        if let Some(k) = code {
            let doubled = x == at(i.wrapping_sub(1)) && i > 0;
            if !doubled || !out.ends_with(k) {
                out.push(k);
            }
        }
        i += step;
    }
    // "Ann" and "Anna" differ only in the last sound.
    let open = c.last().is_some_and(|x| matches!(x, 'a' | 'i' | 'o' | 'u' | 'y')) || matches!((at(c.len().wrapping_sub(2)), at(c.len().wrapping_sub(1))), ('a', 'h') | ('i', 'e') | ('e', 'e') | ('o', 'e'));
    if open && c.len() > 2 {
        out.push('A');
    }
    out
}

/// The first sound, merged the same way as `loosen`. Two words with different heads never match.
pub fn head(w: &str) -> Option<char> {
    let mut end = 0;
    for (n, (i, c)) in w.char_indices().enumerate() {
        if n == 4 {
            break;
        }
        end = i + c.len_utf8();
    }
    let start = lower(&w[..end]);
    loosen(&key(&start)).chars().next()
}

/// Merge sounds that recognisers mix up: b/p, d/t, g/k, v/f.
pub fn loosen(key: &str) -> String {
    let c: Vec<char> = key.chars().collect();
    (0..c.len())
        // Many speakers drop the r in "super".
        .filter(|&i| !(c[i] == 'R' && i > 0 && c.get(i + 1).is_some_and(|n| !matches!(n, 'A' | 'W' | 'L'))))
        .map(|i| match c[i] {
            'B' => 'P',
            'D' => 'T',
            'G' => 'K',
            'V' => 'F',
            'C' | 'J' => 'X',
            x => x,
        })
        .collect()
}

/// Edit distance with swaps, giving up (returning `limit + 1`) once it exceeds `limit`.
pub fn distance(a: &[char], b: &[char], limit: usize) -> usize {
    if a.len().abs_diff(b.len()) > limit {
        return limit + 1;
    }
    let mut two: Vec<usize> = Vec::new();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        let mut low = i;
        for j in 1..=b.len() {
            let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            let mut d = sub.min(prev[j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(two[j - 2] + 1);
            }
            row[j] = d;
            low = low.min(d);
        }
        if low > limit {
            return limit + 1;
        }
        two = std::mem::replace(&mut prev, row);
    }
    prev[b.len()]
}
