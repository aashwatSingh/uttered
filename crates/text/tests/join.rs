//! I13 and I14: spacing, capitals and the final stop at the cursor. Also the JSON shape.

use uttered_text::*;

fn check(o: &CleanOptions, cases: &[(Option<&str>, &str, Option<&str>, &str)]) {
    let bad: Vec<String> = cases
        .iter()
        .filter_map(|(b, t, a, want)| {
            let got = join(*b, t, *a, o);
            (got != *want).then(|| format!("  {b:?} + {t:?} + {a:?}\n    want {want:?}\n    got  {got:?}"))
        })
        .collect();
    assert!(bad.is_empty(), "{} failed\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn readable_field() {
    let o = CleanOptions { dictionary: vec![DictionaryEntry { word: "Notion".into(), sounds_like: vec![] }], ..CleanOptions::default() };
    check(
        &o,
        &[
            // Start of a field or line.
            (Some(""), "Hello there.", Some(""), "Hello there."),
            (Some("Dear Sam,\n"), "Thanks for coming.", Some(""), "Thanks for coming."),
            (Some("- "), "Buy milk", Some(""), "Buy milk"),
            (Some("1. "), "Buy milk", Some(""), "Buy milk"),
            // After a finished sentence.
            (Some("I'm here."), "Where are you?", Some(""), " Where are you?"),
            (Some("I'm here. "), "Where are you?", Some(""), "Where are you?"),
            (Some("Really?"), "Yes", Some(""), " Yes"),
            (Some("(see above)"), "And then.", Some(""), " And then."),
            // Carrying on a sentence.
            (Some("I think"), "The plan works.", Some(""), " the plan works."),
            (Some("I think "), "The plan works.", Some(""), "the plan works."),
            (Some("Well,"), "We tried.", Some(""), " we tried."),
            // Capitals that must stay.
            (Some("I think "), "I should go.", Some(""), "I should go."),
            (Some("I think "), "I'm late.", Some(""), "I'm late."),
            (Some("she works at "), "NASA now.", Some(""), "NASA now."),
            (Some("we met in "), "Paris last year.", Some(""), "Paris last year."),
            (Some("see you on "), "Monday.", Some(""), "Monday."),
            (Some("open "), "Notion please.", Some(""), "Notion please."),
            (Some("ask "), "Siobhan about it.", Some(""), "Siobhan about it."),
            // Brackets and quotes.
            (Some("we (mostly) agree ("), "More or less", Some(")"), "more or less"),
            (Some("she said \""), "Hello", Some("\""), "Hello"),
            (Some("she said \"hi\""), "And left.", Some(""), " And left."),
            (Some("she said “"), "Hello", Some("”"), "Hello"),
            (Some("it's the dogs'"), "Dinner.", Some(""), " Dinner."),
            // Text follows.
            (Some("I went to "), "The shop.", Some(" and came back"), "the shop"),
            (Some("I went to "), "The shop.", Some("and came back"), "the shop "),
            (Some("I like"), "Green apples.", Some(", pears and plums"), " green apples"),
            (Some("It works"), "Very well.", Some("."), " very well"),
            (Some("Is it"), "Ready?", Some("?"), " ready"),
            (Some("One. "), "Two.", Some(" Three."), "Two."),
            (Some("One. "), "Two.", Some("Three."), "Two. "),
            (Some("One. "), "Two.", Some("\nthree"), "Two."),
            (Some("open at 9 "), "Until 5 p.m.", Some(" on weekdays"), "until 5 p.m."),
            // The text brings its own punctuation or break.
            (Some("I came"), ", I saw.", Some(""), ", I saw."),
            (Some("I came"), "\nI saw.", Some(""), "\nI saw."),
            (Some("I came"), "", Some(""), ""),
            // Symbols that hold on to the next word.
            (Some("cc @"), "Sam", Some(""), "Sam"),
            (Some("and/"), "Or", Some(""), "or"),
            // Scripts without spaces.
            (Some("今日は"), "いい天気です。", Some(""), "いい天気です。"),
            // A nearby emoji.
            (Some("nice 👍"), "Thanks", Some(""), " Thanks"),
        ],
    );
}

#[test]
fn unreadable_field() {
    let o = CleanOptions::default();
    check(
        &o,
        &[
            (None, "Hello there.", None, "Hello there. "),
            (None, "Really?", None, "Really? "),
            (None, "She said \"no.\"", None, "She said \"no.\" "),
            // Casual messages have no final stop and must not run together either.
            (None, "see you there", None, "see you there "),
            (None, "Yes", None, "Yes "),
            (None, "Lunch? \u{1f35c}", None, "Lunch? \u{1f35c} "),
            (None, "see (", None, "see ("),
            (None, "\u{4f60}\u{597d}", None, "\u{4f60}\u{597d}"),
            (None, "Dear Sam,\n", None, "Dear Sam,\n"),
            (None, "The shop.", Some(" and back"), "The shop"),
            (Some("I think"), "The plan works.", None, " the plan works."),
        ],
    );
    let code = CleanOptions { category: Category::Code, ..CleanOptions::default() };
    check(&code, &[(None, "Run the tests.", None, "Run the tests."), (Some("let x = "), "Foo", Some(""), "Foo"), (Some("self."), "name", Some(""), "name")]);
    let term = CleanOptions { terminal: true, ..CleanOptions::default() };
    check(&term, &[(None, "git status.", None, "git status."), (Some("$ "), "git status", Some(""), "git status")]);
}

#[test]
fn snippet_only_goes_in_as_stored() {
    let o = CleanOptions { snippets: vec![Snippet { trigger: "sig".into(), expansion: "Sam.".into() }], ..CleanOptions::default() };
    check(&o, &[(None, "Sam.", None, "Sam."), (Some("Thanks"), "Sam.", Some("x"), "Sam.")]);
}

/// German nouns keep their capital: only English words are lowered.
#[test]
fn other_languages_keep_capitals() {
    let o = CleanOptions { language: "de".into(), ..CleanOptions::default() };
    check(&o, &[(Some("das ist die "), "Hand von Peter.", Some(""), "Hand von Peter.")]);
}

#[test]
fn json_matches_the_contract() {
    let stored = r#"{
        "cleanup": {"level":"high","removeFillers":true,"backtrack":true,"lists":false,"spokenPunctuation":true,"numbers":true,"pressEnterCommand":true},
        "tone":"veryCasual","category":"email","language":"en-GB",
        "dictionary":[{"id":"1","word":"Anya","soundsLike":["onya"],"starred":true,"source":"manual","createdAt":1}],
        "snippets":[{"id":"2","trigger":"sig","expansion":"Sam","createdAt":1}]
    }"#;
    let o: CleanOptions = serde_json::from_str(stored).expect("options");
    assert_eq!((o.tone, o.category, o.cleanup.level), (Tone::VeryCasual, Category::Email, Level::High));
    assert!(!o.cleanup.lists && !o.terminal && o.dictionary[0].sounds_like == ["onya"]);
    let r = clean("um hello onya press enter", &o);
    let json = serde_json::to_value(&r).expect("result");
    assert_eq!(
        json,
        serde_json::json!({
            "text": "hello Anya",
            "edits": [
                {"kind": "filler", "from": "um", "to": "", "at": 0},
                {"kind": "dictionary", "from": "onya", "to": "Anya", "at": 9},
                {"kind": "punctuation", "from": "press enter", "to": "", "at": 14}
            ],
            "pressEnter": true
        })
    );
    // Edits stored before `at` existed still load.
    let old: Edit = serde_json::from_str(r#"{"kind":"polish","from":"a","to":"b"}"#).expect("edit");
    assert_eq!((old.kind, old.at), (EditKind::Polish, 0));
}

/// I10: a snippet's own line break must not run a command, however the trigger was heard.
#[test]
fn terminals_never_get_a_line_break_at_the_end() {
    let o = CleanOptions { terminal: true, snippets: vec![Snippet { trigger: "deploy it".into(), expansion: "make a\nmake b\n".into() }], ..CleanOptions::default() };
    for raw in ["deploy it", "Deploy it.", "deploy, um, it", "um deploy it", "please deploy it"] {
        let text = clean(raw, &o).text;
        assert!(text.ends_with("make a\nmake b"), "{raw:?} -> {text:?}");
    }
    let field = CleanOptions { terminal: false, ..o };
    assert_eq!(clean("deploy, um, it", &field).text, "make a\nmake b\n");
}
