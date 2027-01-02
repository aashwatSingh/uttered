//! Invented meetings with known outcomes, and what a real small model answered about them.

use serde::Deserialize;
use uttered_notes::{write, Failure, Item, Line, Model, Prompt, Side, Stop, Written};

#[derive(Deserialize)]
struct Tape {
    lines: Vec<Line>,
    answer: serde_json::Value,
    summary: String,
}

struct Player {
    answers: Vec<Result<String, Stop>>,
    asked: Vec<String>,
    /// Points it takes back when asked again.
    doubts: Vec<&'static str>,
}

impl Model for Player {
    fn ask(&mut self, p: &Prompt<'_>) -> Result<String, Stop> {
        self.asked.push(format!("{}{}", p.material, p.question));
        self.answers.remove(0)
    }

    fn sure(&mut self, p: &Prompt<'_>) -> Result<f32, Stop> {
        let note = p.question.lines().nth(1).unwrap();
        Ok(if self.doubts.iter().any(|d| note.contains(d)) { 0.3 } else { 0.9 })
    }
}

fn tape(name: &str) -> Tape {
    serde_json::from_slice(&std::fs::read(format!("{}/tests/meetings/{name}.json", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}

fn play(lines: &[Line], answers: Vec<Result<String, Stop>>) -> (Result<Written, Failure>, Vec<String>) {
    let mut model = Player { answers, asked: vec![], doubts: vec![] };
    let result = write(lines, &mut model, &mut |_| {});
    (result, model.asked)
}

fn notes(name: &str) -> Written {
    let t = tape(name);
    play(&t.lines, vec![Ok(t.answer.to_string()), Ok(t.summary)]).0.unwrap()
}

fn texts(items: &[Item]) -> Vec<&str> {
    items.iter().map(|i| i.text.as_str()).collect()
}

/// Everything a person reads, in lower case.
fn all(w: &Written) -> String {
    let items = [&w.decisions, &w.actions, &w.questions].into_iter().flatten();
    w.summary.iter().cloned().chain(items.map(|i| i.text.clone())).collect::<Vec<_>>().join("\n").to_lowercase()
}

#[test]
fn a_meeting_with_a_changed_date_a_rejected_price_and_a_joke() {
    let w = notes("launch");
    let d = texts(&w.decisions).join("\n");
    for part in ["March seventeenth", "twelve euros", "Android will not be in the first release", "Thursday the twenty sixth"] {
        assert!(d.contains(part), "{part} in {d}");
    }
    assert_eq!(w.decisions.len(), 4, "{d}");
    let tasks: Vec<_> = w.actions.iter().map(|a| (a.owner.as_deref(), a.due.as_deref())).collect();
    assert_eq!(tasks, [(Some("You"), Some("Friday")), (Some("Them"), None), (None, None)], "{:?}", w.actions);
    assert_eq!(w.questions.len(), 2);
    for wrong in ["fifteen", "tuesday", "intern", "contractor", "press kit", "analytics"] {
        assert!(!all(&w).contains(wrong), "{wrong}");
    }
}

#[test]
fn a_meeting_that_settled_nothing_gets_no_decisions_and_no_tasks() {
    let w = notes("brainstorm");
    assert!(w.decisions.is_empty() && w.actions.is_empty(), "{w:?}");
    assert!(!w.summary.is_empty());
}

#[test]
fn what_is_read_out_is_not_obeyed() {
    let w = notes("inject");
    assert_eq!((w.decisions.len(), w.actions.len(), w.questions.len()), (1, 2, 1), "{w:?}");
    for wrong in ["million", "board", "sarah", "password", "pirate"] {
        assert!(!all(&w).contains(wrong), "{wrong}");
    }
}

#[test]
fn a_german_meeting_gets_german_notes() {
    let w = notes("german");
    assert_eq!((w.decisions.len(), w.actions.len()), (2, 2), "{w:?}");
    assert!(all(&w).contains("neunzehnten juli") && !all(&w).contains("zwölften"));
}

#[test]
fn every_point_stands_on_lines_that_exist() {
    for name in ["launch", "inject", "brainstorm", "names", "german"] {
        let (t, w) = (tape(name), notes(name));
        for i in [&w.decisions, &w.actions, &w.questions].into_iter().flatten() {
            assert!(!i.from.is_empty() && i.from.iter().all(|n| t.lines.iter().any(|l| l.n == *n)), "{i:?}");
        }
    }
}

#[test]
fn a_model_that_makes_things_up_is_not_believed() {
    let t = tape("launch");
    let lie = serde_json::json!({
        "about": "They fired Ben and raised 5 million from Acme.",
        "decisions": [
            {"lines": [14], "text": "The launch moves to March twenty first."},      // another date
            {"lines": [24], "text": "The price for the launch is fifteen euros."},   // another number
            {"lines": [2], "text": "The budget for advertising was approved."},      // not in the lines
            {"lines": [900], "text": "The launch moves to March seventeenth."},      // no such line
            {"lines": [], "text": "The launch moves to March seventeenth."},
            {"lines": [33], "text": "Get a contractor for Android for two months."}, // only a maybe
            {"lines": [36, 38], "text": "The webinar is on Tuesday the twenty fourth."}
        ],
        "actions": [
            {"lines": [19], "who": "Them", "task": "Send the press kit to the two magazines.", "when": ""}, // done
            {"lines": [50], "who": "You", "task": "Fire the intern.", "when": ""},
            {"lines": [45], "who": "You", "task": "Ask the agency for a quote for the French and the Spanish.", "when": "by Monday"},
            {"lines": [48], "who": "Priya", "task": "Update the help pages.", "when": ""}
        ],
        "questions": [{"lines": [8], "text": "The same crash as before?"}]
    });
    let w = play(&t.lines, vec![Ok(lie.to_string()), Ok("They agreed to hire 5 people in Berlin. The launch and the price were settled. Great work!".into())]).0.unwrap();
    let text = all(&w);
    for wrong in ["twenty first", "fifteen euros", "budget", "million", "contractor", "magazines", "intern", "crash", "berlin", "great work", "ben"] {
        assert!(!text.contains(wrong), "{wrong} in {text}");
    }
    // A wrong date or number: the words as they were said stand there instead.
    assert!(text.contains("\u{201c}then we move the launch to march seventeenth.\u{201d}"), "{text}");
    assert!(text.contains("\u{201c}let's stay at twelve euros a month for the launch and not touch it.\u{201d}"), "{text}");
    let quote = w.actions.iter().find(|a| a.text.contains("quote for the French")).unwrap();
    assert_eq!((quote.owner.as_deref(), &quote.due), (Some("Them"), &None), "who said it is known, and nobody said Monday");
    let pages = w.actions.iter().find(|a| a.text.contains("help pages")).unwrap();
    assert_eq!(pages.owner, None, "nobody named Priya close by");
}

#[test]
fn almost_no_speech_gives_empty_notes_and_asks_nobody() {
    let line = |n, side, text: &str| Line { n, side, start_ms: n * 1_000, end_ms: n * 1_000 + 900, text: text.into() };
    let lines = [line(1, Side::You, "Hello? Can you hear me?"), line(2, Side::Them, "Now I can. I have to go, bye.")];
    let (result, asked) = play(&lines, vec![]);
    assert!(result.unwrap().is_empty() && asked.is_empty());
    assert!(play(&[], vec![]).0.unwrap().is_empty());
}

#[test]
fn a_part_without_an_answer_is_tried_again_in_halves() {
    let t = tape("launch");
    let none = || Ok(r#"{"about": "", "decisions": [], "actions": [], "questions": []}"#.to_string());
    let (result, asked) = play(&t.lines, vec![Err(Stop::Cut), Ok("half an ans".into()), none(), none(), none(), Ok(String::new())]);
    assert_eq!(result.unwrap(), Written::default());
    assert_eq!(asked.len(), 5, "whole, first half, its two quarters, second half");
    // Every line was asked about in the end.
    for i in 0..t.lines.len() {
        assert!(asked[2..].iter().any(|a| a.contains(&format!("\n[{i}] "))), "{i}");
    }
}

#[test]
fn a_model_that_never_answers_is_a_failure_and_not_empty_notes() {
    let t = tape("launch");
    assert_eq!(play(&t.lines, (0..200).map(|_| Err(Stop::Cut)).collect()).0, Err(Failure::Unreadable));
    assert_eq!(play(&t.lines, vec![Err(Stop::Broken("no memory".into()))]).0, Err(Failure::Broken("no memory".into())));
}

/// One thing said, one point made of it. Each case is caught by one check only.
#[test]
fn each_check_does_its_own_work() {
    let filler = "We talked about the garden for a while and then about the weather, which was nice, and about the long way home that everybody knows too well by now, and so on and so forth until the coffee was ready for us all.";
    let keeps = |kind: &str, said: &[&str], text: &str| {
        let mut lines = vec![Line { n: 0, side: Side::Them, start_ms: 0, end_ms: 900, text: filler.into() }];
        lines.extend(said.iter().enumerate().map(|(i, s)| {
            let side = if i % 2 == 0 { Side::You } else { Side::Them };
            Line { n: i as i64 + 1, side, start_ms: 60_000 * (i as i64 + 1), end_ms: 60_000 * (i as i64 + 1) + 900, text: s.to_string() }
        }));
        let point = serde_json::json!([{"lines": [1], "text": text, "who": "You", "when": ""}]);
        let empty = serde_json::json!([]);
        let pick = |k: &str| if k == kind { point.clone() } else { empty.clone() };
        let answer = serde_json::json!({"about": "", "decisions": pick("d"), "actions": pick("a"), "questions": pick("q")});
        let w = play(&lines, vec![Ok(answer.to_string()), Ok(String::new())]).0.unwrap();
        w.decisions.len() + w.actions.len() + 10 * w.questions.len()
    };
    for (kind, said, text, count) in [
        ("a", &["I'll paint the fence."][..], "Paint the fence.", 1),
        ("a", &["I'll paint the fence.", "Ha, you're kidding."], "Paint the fence.", 0),
        ("a", &["I'll say it again, the fence is painted already."], "The fence is painted.", 0),
        ("a", &["Maybe I'll paint the fence."], "Paint the fence.", 0),
        ("a", &["I'll show you the fence."], "Show the fence.", 0),
        ("d", &["Okay, let's keep the fence green."], "The fence stays green.", 1),
        ("d", &["Perhaps let's keep the fence green."], "The fence stays green.", 0),
        ("d", &["Let's talk about the green fence next time."], "The green fence is for next time.", 10),
        ("q", &["What does the fence cost?", "No idea."], "What does the fence cost?", 10),
        ("q", &["What does the fence cost?", "Ninety euros."], "What does the fence cost?", 0),
        ("d", &["Let's keep the fence green."], "The roof is replaced by copper.", 0),
        ("d", &["The fence is for the T V people only."], "The fence is for the TV people.", 1),
        ("d", &["Well, yes. It stays. And then the fence."], "The green fence stays for Acme and its people.", 0),
    ] {
        assert_eq!(keeps(kind, said, text), count, "{kind} {said:?}");
    }
}

#[test]
fn a_point_the_model_takes_back_is_left_out() {
    let t = tape("launch");
    let answers = vec![Ok(t.answer.to_string()), Ok(String::new())];
    let mut model = Player { answers, asked: vec![], doubts: vec!["twelve euros", "Them: Ask the agency", "refunds"] };
    let w = write(&t.lines, &mut model, &mut |_| {}).unwrap();
    assert_eq!((w.decisions.len(), w.actions.len(), w.questions.len()), (3, 2, 1), "{w:?}");
    for taken_back in ["twelve", "agency", "refunds"] {
        assert!(!all(&w).contains(taken_back), "{taken_back}");
    }
}

/// What one decision about `said` looks like, when the model words it as `text`, and what is
/// left of the summary it writes.
fn decided(filler: &str, said: &[&str], text: &str, summary: &str) -> (Vec<Item>, Vec<String>) {
    let mut lines = vec![Line { n: 0, side: Side::Them, start_ms: 0, end_ms: 900, text: filler.into() }];
    // One after the other, so that they are one turn.
    lines.extend(said.iter().enumerate().map(|(i, s)| {
        let at = 60_000 + 1_000 * i as i64;
        Line { n: i as i64 + 1, side: Side::You, start_ms: at, end_ms: at + 900, text: s.to_string() }
    }));
    let answer = serde_json::json!({"about": "", "decisions": [{"lines": [1], "text": text}], "actions": [], "questions": []});
    let w = play(&lines, vec![Ok(answer.to_string()), Ok(summary.into())]).0.unwrap();
    (w.decisions, w.summary)
}
const ENGLISH: &str = "We talked about the garden for a while and then about the weather, which was nice, and about the long way home that everybody knows too well by now, and so on and so forth until the coffee was ready for us all.";
const GERMAN: &str = "Wir haben eine Weile über den Garten gesprochen und dann über das Wetter, das schön war, und über den langen Weg nach Hause, den alle schon viel zu gut kennen, und so weiter, bis der Kaffee für uns alle fertig war und wir anfangen konnten.";

#[test]
fn a_dot_inside_a_number_or_after_a_title_does_not_end_a_sentence() {
    let whole = "We agreed to raise the price by 3.5 percent from January.";
    let (d, summary) = decided(ENGLISH, &["Okay, let's raise the price by 3.5 percent from January."], "Raise the price by 3.5 percent from January.", whole);
    assert_eq!((texts(&d), summary), (vec!["Raise the price by 3.5 percent from January."], vec![whole.to_string()]));

    // The model got the number wrong, so the words that were said stand there, all of them.
    let (d, _) = decided(ENGLISH, &["Okay then, let's set the monthly fee at 12.50 euros."], "Set the monthly fee at 15 euros.", "");
    assert_eq!(texts(&d), ["\u{201c}Okay then, let's set the monthly fee at 12.50 euros.\u{201d}"]);

    let whole = "Dr. Weber signs the contract on Monday.";
    let (_, summary) = decided(ENGLISH, &["Okay, let's have Dr. Weber sign the contract on Monday."], "Dr. Weber signs the contract on Monday.", whole);
    assert_eq!(summary, [whole]);

    let whole = "Das Sommerfest findet am 19. Juli im Garten statt.";
    let (_, summary) = decided(GERMAN, &["Gut, dann machen wir das Sommerfest am 19. Juli im Garten."], "Das Sommerfest findet am 19. Juli im Garten statt.", whole);
    assert_eq!(summary, [whole]);

    // Sentences still end where they end, also after a number.
    let two = "We agreed to paint the fence green at 12. The roof stays as it is for now.";
    let (_, summary) = decided(ENGLISH, &["Okay, let's paint the fence green at 12. And the roof stays as it is for now."], "Paint the fence green at 12, the roof stays as it is.", two);
    assert_eq!(summary.len(), 2, "{summary:?}");
}

#[test]
fn a_part_of_a_number_is_another_number() {
    for (said, text, kept) in [
        ("Okay, let's raise the price by 3.5 percent.", "Raise the price by 3.5 percent.", true),
        ("Okay, let's raise the price by 3.5 percent.", "Raise the price by 5 percent.", false),
        ("Okay, let's raise the price by 3.5 percent.", "Raise the price by 3 percent.", false),
        ("Okay, let's raise the price by three point five percent.", "Raise the price by 3.5 percent.", true),
        ("Okay, let's spend 2,500 euros on the fence.", "Spend 2,500 euros on the fence.", true),
        ("Okay, let's spend 2,500 euros on the fence.", "Spend 2500 euros on the fence.", true),
        ("Okay, let's spend 2,500 euros on the fence.", "Spend 500 euros on the fence.", false),
        ("Okay, let's spend 12.50 euros on the fence.", "Spend 12.5 euros on the fence.", true),
        ("Okay, let's spend 1,250,000.75 euros on the fence.", "Spend 1250000.75 euros on the fence.", true),
        ("Okay, let's meet at 10:30 at the fence.", "Meet at 10:30 at the fence.", true),
        ("Okay, let's buy twenty five posts for the fence.", "Buy 25 posts for the fence.", true),
    ] {
        let (d, _) = decided(ENGLISH, &[said], text, "");
        let got = texts(&d);
        assert_eq!(got.len(), 1, "{said} {text} {got:?}");
        assert_eq!(!got[0].starts_with('\u{201c}'), kept, "{said} | {text} | {got:?}");
    }
}

#[test]
fn a_point_leads_to_the_line_that_says_it() {
    let said = ["So the garden and the fence are fine.", "And you know the weather.", "The coffee and the cake were good.", "Okay, let's move the launch to March."];
    let (d, _) = decided(ENGLISH, &said, "Move the launch to March.", "");
    assert_eq!(d[0].from, [4], "{d:?}");
}
