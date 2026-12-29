//! Table-driven cases. The tables live in `tests/corpus`; the format is explained there.

use uttered_text::*;

fn unescape(s: &str) -> String {
    s.replace("\\n", "\n").replace("\\s", " ").replace("\\u202f", "\u{202f}")
}

fn entry(word: &str, sounds: &[&str]) -> DictionaryEntry {
    DictionaryEntry { word: word.into(), sounds_like: sounds.iter().map(|s| s.to_string()).collect() }
}

/// Options from a section line such as `[tone=casual lang=de dict=Supabase|John<jon,jhon]`.
fn options(line: &str) -> CleanOptions {
    let mut o = CleanOptions::default();
    for part in line.trim_matches(['[', ']']).split_whitespace() {
        let (k, v) = part.split_once('=').unwrap_or((part, ""));
        let off = v == "off";
        let v = v.replace('_', " ");
        match k {
            "tone" => {
                o.tone = match v.as_str() {
                    "formal" => Tone::Formal,
                    "casual" => Tone::Casual,
                    "veryCasual" => Tone::VeryCasual,
                    _ => panic!("tone {v}"),
                }
            }
            "category" => {
                o.category = match v.as_str() {
                    "code" => Category::Code,
                    "email" => Category::Email,
                    _ => panic!("category {v}"),
                }
            }
            "level" => {
                o.cleanup.level = match v.as_str() {
                    "none" => Level::None,
                    "light" => Level::Light,
                    "high" => Level::High,
                    _ => panic!("level {v}"),
                }
            }
            "lang" => o.language = v.clone(),
            "default" => {}
            "terminal" => o.terminal = true,
            "enter" => o.cleanup.press_enter_command = true,
            "fillers" => o.cleanup.remove_fillers = !off,
            "backtrack" => o.cleanup.backtrack = !off,
            "lists" => o.cleanup.lists = !off,
            "punctuation" => o.cleanup.spoken_punctuation = !off,
            "numbers" => o.cleanup.numbers = !off,
            "dict" => {
                for e in v.split('|') {
                    let (w, s) = e.split_once('<').unwrap_or((e, ""));
                    o.dictionary.push(entry(w, &s.split(',').filter(|x| !x.is_empty()).collect::<Vec<_>>()));
                }
            }
            "snip" => {
                for e in v.split('|') {
                    let (t, x) = e.split_once('<').unwrap_or((e, ""));
                    o.snippets.push(Snippet { trigger: t.into(), expansion: unescape(x) });
                }
            }
            _ => panic!("unknown option {k}"),
        }
    }
    o
}

/// The edits must rebuild the written text from the raw text, apart from plain spaces.
fn check_edits(raw: &str, r: &CleanResult) -> Result<(), String> {
    let even = |s: &str| {
        s.split('\n').map(|l| l.split([' ', '\t']).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n")
    };
    let (a, b) = (even(&replay(raw, &r.edits)), even(&r.text));
    if a.trim() != b.trim() {
        return Err(format!("edits rebuild {a:?}, text is {b:?}"));
    }
    let mut at = 0;
    for e in &r.edits {
        if e.at < at {
            return Err(format!("edit out of order: {e:?}"));
        }
        at = e.at + e.from.encode_utf16().count();
        let units: Vec<u16> = raw.encode_utf16().skip(e.at).take(e.from.encode_utf16().count()).collect();
        if String::from_utf16_lossy(&units) != e.from {
            return Err(format!("edit does not match the raw text: {e:?}"));
        }
    }
    Ok(())
}

fn report(name: &str, count: usize, fails: Vec<String>) {
    assert!(fails.is_empty(), "{name}: {} of {count} failed\n{}", fails.len(), fails.join("\n"));
    println!("{name}: {count} cases");
}

#[test]
fn unchanged() {
    let table = include_str!("corpus/unchanged.txt");
    let mut fails = Vec::new();
    let mut count = 0;
    for line in table.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
        count += 1;
        let raw = unescape(line);
        let r = clean(&raw, &CleanOptions::default());
        if r.text != raw || !r.edits.is_empty() || r.press_enter {
            fails.push(format!("  {raw:?}\n    -> {:?}", r.text));
        }
    }
    assert!(count >= 150, "only {count} cases");
    report("unchanged", count, fails);
}

#[test]
fn changed() {
    run("changed", include_str!("corpus/changed.txt"), 300);
}

/// Everyday sentences written before the rules had seen anything like them.
#[test]
fn everyday() {
    run("everyday", include_str!("corpus/everyday.txt"), 200);
}

fn run(name: &str, table: &str, least: usize) {
    let mut fails = Vec::new();
    let mut count = 0;
    let mut opts = CleanOptions::default();
    for (n, line) in table.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            opts = options(line);
            continue;
        }
        count += 1;
        let Some((raw, want)) = line.split_once("=>") else { panic!("line {}: no arrow", n + 1) };
        let (raw, mut want) = (unescape(raw.trim()), unescape(want.trim_start_matches(' ')));
        let enter = want.ends_with("<enter>");
        if enter {
            want.truncate(want.len() - "<enter>".len());
        }
        let r = clean(&raw, &opts);
        if r.text != want || r.press_enter != enter {
            fails.push(format!("  {}: {raw:?}\n    want {want:?}\n    got  {:?}{}", n + 1, r.text, if r.press_enter { " <enter>" } else { "" }));
        } else if let Err(e) = check_edits(&raw, &r) {
            fails.push(format!("  {}: {raw:?}\n    {e}", n + 1));
        }
    }
    assert!(count >= least, "only {count} cases");
    report(name, count, fails);
}
