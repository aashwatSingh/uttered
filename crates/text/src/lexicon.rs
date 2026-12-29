//! Word lists. The two large ones are data files, the small closed classes are `matches!`.

use std::collections::HashMap;
use std::sync::OnceLock;

static WORDS: &str = include_str!("../data/words.txt");
static NAMES: &str = include_str!("../data/names.txt");

/// A common English word (lower case).
pub fn common(w: &str) -> bool {
    listed(WORDS, w.strip_suffix("'s").unwrap_or(w))
}

/// Binary search over a sorted list with one word per line, so there is nothing to build.
/// Line ends may be LF or CRLF: a checkout on Windows can turn one into the other.
fn listed(list: &str, w: &str) -> bool {
    let (mut lo, mut hi) = (0, list.len());
    let b = list.as_bytes();
    while lo < hi {
        let mut s = (lo + hi) / 2;
        while s > lo && b[s - 1] != b'\n' {
            s -= 1;
        }
        let e = list[s..].find('\n').map_or(list.len(), |n| s + n);
        match list[s..e].trim_end_matches('\r').cmp(w) {
            std::cmp::Ordering::Equal => return !w.is_empty(),
            std::cmp::Ordering::Less => lo = e + 1,
            std::cmp::Ordering::Greater => hi = s,
        }
    }
    false
}

/// The usual spelling of a proper noun, from its lower-case form.
pub fn proper(w: &str) -> Option<&'static str> {
    static MAP: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| entries(NAMES).map(|l| (l.to_lowercase(), l)).collect()).get(w).copied()
}

fn entries(list: &str) -> impl Iterator<Item = &str> {
    list.split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.is_empty())
}

/// Names that are also everyday words. Never capitalised on spelling alone.
pub fn name_or_word(w: &str) -> bool {
    matches!(
        w,
        "will" | "mark" | "bill" | "grace" | "rose" | "hope" | "faith" | "joy" | "may" | "march" | "april" | "june" | "august" | "art" | "frank" | "grant" | "drew"
            | "gene" | "pat" | "rob" | "sue" | "jack" | "dawn" | "eve" | "ivy" | "lily" | "violet" | "olive" | "ruby" | "pearl" | "crystal" | "summer" | "autumn"
            | "chase" | "hunter" | "miles" | "dean" | "earl" | "duke" | "nick" | "ray" | "wade" | "cliff" | "glen" | "heath" | "reed" | "chip" | "rusty" | "sandy"
            | "penny" | "ginger" | "iris" | "daisy" | "robin" | "jay" | "max" | "terry" | "randy" | "harry" | "rich" | "sunny" | "buddy" | "turkey" | "polish"
            | "swift" | "bush" | "ford" | "apple" | "slack" | "notion" | "zoom" | "teams" | "word" | "excel" | "windows" | "stripe" | "linear" | "victor" | "ed" | "dick"
    )
}

pub fn det(w: &str) -> bool {
    matches!(
        w,
        "a" | "an" | "the" | "this" | "that" | "these" | "those" | "my" | "your" | "his" | "her" | "its" | "our" | "their" | "every" | "each" | "any" | "some" | "no"
            | "another" | "which" | "whose" | "both" | "either" | "neither"
    )
}

pub fn prep(w: &str) -> bool {
    matches!(
        w,
        "at" | "on" | "in" | "by" | "for" | "to" | "from" | "with" | "of" | "about" | "around" | "after" | "before" | "until" | "till" | "since" | "during" | "over" | "under"
            | "near" | "into" | "onto" | "through" | "between" | "within" | "without" | "per" | "via"
    )
}

/// Subject pronouns, alone or with a short verb attached.
pub fn subject(w: &str) -> bool {
    let base = w.split('\'').next().unwrap_or(w);
    matches!(base, "i" | "we" | "he" | "she" | "they" | "you" | "it" | "there" | "that" | "this" | "let") && (base == w && base != "let" || w.contains('\''))
}

/// Cannot be the object of a verb: I, we, he, she, they, and "it's", "that's".
pub fn nominative(w: &str) -> bool {
    matches!(w, "i" | "we" | "he" | "she" | "they") || (w.contains('\'') && subject(w))
}

pub fn be(w: &str) -> bool {
    matches!(
        w,
        "is" | "are" | "was" | "were" | "be" | "been" | "am" | "it's" | "that's" | "he's" | "she's" | "they're" | "we're" | "you're" | "i'm" | "isn't" | "wasn't" | "there's"
    )
}

pub fn aux(w: &str) -> bool {
    matches!(
        w,
        "is" | "are" | "was" | "were" | "am" | "do" | "does" | "did" | "can" | "could" | "would" | "should" | "will" | "shall" | "may" | "might" | "must" | "has" | "have"
            | "had" | "isn't" | "aren't" | "wasn't" | "weren't" | "don't" | "doesn't" | "didn't" | "can't" | "couldn't" | "wouldn't" | "shouldn't" | "won't" | "hasn't"
            | "haven't" | "hadn't"
    )
}

/// Verbs that tell us the words before them were a subject, not a correction.
pub fn verbish(w: &str) -> bool {
    aux(w)
        || matches!(
            w,
            "works" | "work" | "suits" | "sounds" | "seems" | "needs" | "wants" | "says" | "said" | "came" | "went" | "comes" | "goes" | "makes" | "feels" | "looks" | "knows"
                | "thinks" | "told" | "asked" | "called" | "got" | "gets" | "took" | "gave" | "showed" | "left" | "never" | "always" | "also" | "too" | "either" | "already" | "still"
                | "wasn't" | "being" | "became"
        )
}

pub fn conj(w: &str) -> bool {
    matches!(w, "and" | "but" | "or" | "so" | "because" | "then" | "if" | "when" | "while" | "although" | "though" | "unless" | "since" | "that" | "which" | "who")
}

pub fn month(w: &str) -> Option<&'static str> {
    Some(match w {
        "january" | "jan" => "January",
        "february" | "feb" => "February",
        "march" => "March",
        "april" => "April",
        "may" => "May",
        "june" => "June",
        "july" => "July",
        "august" | "aug" => "August",
        "september" | "sept" => "September",
        "october" | "oct" => "October",
        "november" | "nov" => "November",
        "december" | "dec" => "December",
        _ => return None,
    })
}

pub fn weekday(w: &str) -> bool {
    matches!(w, "monday" | "tuesday" | "wednesday" | "thursday" | "friday" | "saturday" | "sunday" | "mondays" | "tuesdays" | "wednesdays" | "thursdays" | "fridays" | "saturdays" | "sundays")
}

pub fn colour(w: &str) -> bool {
    matches!(w, "red" | "blue" | "green" | "yellow" | "orange" | "purple" | "pink" | "black" | "white" | "grey" | "gray" | "brown" | "beige" | "navy" | "teal")
}

/// Common top-level domains, leaving out those that are everyday words.
pub fn tld(w: &str) -> bool {
    matches!(
        w,
        "com" | "org" | "net" | "io" | "co" | "edu" | "gov" | "ai" | "app" | "dev" | "info" | "biz" | "uk" | "ca" | "au" | "de" | "fr" | "nl" | "eu" | "ch" | "se" | "jp" | "br"
            | "tv" | "gg" | "xyz" | "tech" | "cloud" | "site" | "online" | "store" | "blog" | "me" | "ly" | "nz" | "ie" | "es" | "pl" | "page"
    )
}

pub fn file_ext(w: &str) -> bool {
    matches!(
        w,
        "md" | "py" | "js" | "ts" | "tsx" | "jsx" | "html" | "css" | "scss" | "json" | "txt" | "pdf" | "csv" | "xls" | "xlsx" | "doc" | "docx" | "ppt" | "pptx" | "png" | "jpg"
            | "jpeg" | "gif" | "svg" | "exe" | "zip" | "yaml" | "yml" | "toml" | "rs" | "sh" | "sql" | "xml" | "env" | "log" | "mp3" | "mp4" | "wav" | "java" | "cpp" | "php" | "rb"
            | "swift" | "lock" | "ini" | "conf" | "vue"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picks(list: &str) -> [&str; 3] {
        let all: Vec<&str> = entries(list).collect();
        [all[0], all[all.len() / 2], all[all.len() - 1]]
    }

    /// A damaged list makes no noise: rules just stop working. So check the lists themselves.
    #[test]
    fn lists_are_clean() {
        for (name, list, least) in [("words", WORDS, 40_000), ("names", NAMES, 800)] {
            let all: Vec<&str> = entries(list).collect();
            assert!(all.len() >= least, "{name}: only {} entries", all.len());
            for w in &all {
                assert!(!w.chars().any(|c| c.is_whitespace() || c.is_control()), "{name}: {w:?}");
            }
        }
        assert!(entries(WORDS).zip(entries(WORDS).skip(1)).all(|(a, b)| a < b), "words.txt must be sorted by byte, without repeats");
    }

    #[test]
    fn first_middle_and_last_are_found() {
        for w in picks(WORDS) {
            assert!(common(w), "{w:?}");
        }
        for n in picks(NAMES) {
            assert_eq!(proper(&n.to_lowercase()), Some(n));
        }
        assert!(common("every") && common("everyday") && common("we") && common("dog's"));
        assert!(!common("") && !common("supabase") && !common("zzzz") && !common("every\r"));
    }

    /// The same list as Git may check it out on Windows.
    #[test]
    fn windows_line_ends_change_nothing() {
        let unix: String = entries(WORDS).flat_map(|w| [w, "\n"]).collect();
        let windows = unix.replace('\n', "\r\n");
        for w in entries(&unix).step_by(97).chain(picks(&unix)) {
            assert!(listed(&unix, w) && listed(&windows, w) && listed(windows.trim_end(), w), "{w:?}");
        }
        for w in ["", "\r", "supabase", "zzzz", "aaaa"] {
            assert!(!listed(&unix, w) && !listed(&windows, w), "{w:?}");
        }
        assert_eq!(entries(&unix).collect::<Vec<_>>(), entries(&windows).collect::<Vec<_>>());
    }
}
