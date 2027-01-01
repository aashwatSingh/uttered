//! Writes the notes of a meeting: a short summary, decisions, tasks and open questions.
//!
//! A small language model proposes, this crate decides. The model reads the meeting part by
//! part and must say on which lines each point stands. A point is kept only if the checks in
//! [`check`] find it there, and if the model, asked about that one point again, is still sure.
//! If the wording says more than the lines do, the person's own words take its place. Fewer
//! points that are true beat more that may not be.
//!
//! No I/O and no model in here: [`write`] is given something that answers a [`Prompt`].

mod check;
mod lang;
mod prompt;
mod turns;

pub use prompt::{Kind, Prompt};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    You,
    Them,
}

/// One line of the transcript. Marks and echoes are left out by the caller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub n: i64,
    pub side: Side,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Written {
    pub summary: Vec<String>,
    pub decisions: Vec<Item>,
    pub actions: Vec<Item>,
    pub questions: Vec<Item>,
}

impl Written {
    pub fn is_empty(&self) -> bool {
        self.summary.is_empty() && self.decisions.is_empty() && self.actions.is_empty() && self.questions.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub text: String,
    /// "You", "Them", a name that was said, or nothing when nobody took it.
    pub owner: Option<String>,
    /// As it was said: "by Friday".
    pub due: Option<String>,
    /// The `n` of the lines this stands on. Never empty.
    pub from: Vec<i64>,
}

/// Something that answers a prompt.
pub trait Model {
    /// The whole answer, or `Cut` if it did not come to its end.
    fn ask(&mut self, prompt: &Prompt<'_>) -> Result<String, Stop>;
    /// How sure it is, 0 to 1, that the answer to a yes or no question is yes.
    fn sure(&mut self, prompt: &Prompt<'_>) -> Result<f32, Stop>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// The answer was too long. A shorter part may work.
    Cut,
    /// The model cannot go on at all.
    Broken(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    Broken(String),
    /// Too much of the meeting got no usable answer to call the rest its notes.
    Unreadable,
}

/// Fewer words than this are not a meeting that can be summed up.
const ENOUGH_WORDS: usize = 40;

/// How sure the model must be of its own point when it is asked again.
const SURE: f32 = 0.5;

/// Writes the notes. `progress` hears 0 to 1. A meeting with almost no speech
/// gives empty notes, which is not a failure.
pub fn write(lines: &[Line], model: &mut dyn Model, progress: &mut dyn FnMut(f32)) -> Result<Written, Failure> {
    let turns = turns::join(lines);
    let words: usize = turns.iter().map(|t| t.text.split_whitespace().count()).sum();
    if words < ENOUGH_WORDS {
        return Ok(Written::default());
    }
    let lang = lang::of(&turns);
    let mut todo: Vec<std::ops::Range<usize>> = turns::parts(&turns);
    todo.reverse();
    let mut found = check::Found::default();
    let (mut lost, mut done) = (0, 0);
    progress(0.0);
    while let Some(part) = todo.pop() {
        let answer = match model.ask(&prompt::points(&turns, part.clone(), lang)) {
            Ok(text) => serde_json::from_str::<prompt::Answer>(&text).ok(),
            Err(Stop::Cut) => None,
            Err(Stop::Broken(why)) => return Err(Failure::Broken(why)),
        };
        match answer {
            Some(a) => {
                let mut broken = None;
                found.take(a, &turns, part.clone(), lang, &mut |kind, point, at| {
                    match model.sure(&prompt::check(&turns, part.clone(), kind, point, at)) {
                        Ok(sure) => sure >= SURE,
                        Err(Stop::Cut) => false,
                        Err(Stop::Broken(why)) => {
                            broken = Some(why);
                            false
                        }
                    }
                });
                if let Some(why) = broken {
                    return Err(Failure::Broken(why));
                }
            }
            None if part.len() >= 8 => {
                let middle = part.start + part.len() / 2;
                todo.push(middle..part.end);
                todo.push(part.start..middle);
                continue;
            }
            None => lost += part.len(),
        }
        done += part.len();
        // The last stretch is the summary.
        progress(0.95 * done as f32 / turns.len() as f32);
    }
    if lost * 4 > turns.len() {
        return Err(Failure::Unreadable);
    }
    let points = found.points(lang);
    let summary = if points.is_empty() {
        vec![]
    } else {
        match model.ask(&prompt::summary(&points, lang)) {
            Ok(text) => check::summary(&text, &points, lang),
            Err(Stop::Cut) => vec![],
            Err(Stop::Broken(why)) => return Err(Failure::Broken(why)),
        }
    };
    progress(1.0);
    Ok(found.written(summary, &turns))
}

/// What the checks make of one answer about all of the lines, and why the rest was left out.
/// For a person who tunes the rules. Not for the app.
#[doc(hidden)]
pub fn judge(lines: &[Line], answer: &str) -> (Written, Vec<String>) {
    let turns = turns::join(lines);
    let lang = lang::of(&turns);
    let mut found = check::Found::default();
    found.take(serde_json::from_str(answer).unwrap_or_default(), &turns, 0..turns.len(), lang, &mut |_, _, _| true);
    let dropped = std::mem::take(&mut found.dropped);
    (found.written(vec![], &turns), dropped)
}
