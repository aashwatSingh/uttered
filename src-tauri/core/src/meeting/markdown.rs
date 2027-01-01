//! A meeting as text to paste somewhere else.

use crate::model::*;

/// What [`markdown`] is made from. Echoes are left out.
pub(super) struct Page<'a> {
    pub note: &'a Note,
    pub meeting: &'a Meeting,
    pub lines: &'a [Line],
}

/// The heading of a summary that a model wrote, also when it is copied alone.
const DRAFT: &str = "Summary (draft)";

fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1_000;
    if s >= 3_600 {
        format!("{}:{:02}:{:02}", s / 3_600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// The same words as on the page.
fn missing(m: &Missing, length: i64) -> String {
    let who = match m.side {
        Side::You => "Your side",
        Side::Them => "The other side",
    };
    let what = if m.unwritten { "was recorded but not written down" } else { "was not recorded" };
    if m.from_ms <= 1_000 && m.to_ms >= length - 1_000 {
        return format!("{who} {what}.");
    }
    format!("{who} {what} from {} to {}.", clock(m.from_ms), clock(m.to_ms))
}

fn items(out: &mut String, title: &str, items: &[WrittenItem]) {
    if items.is_empty() {
        return;
    }
    out.push_str(&format!("### {title}\n\n"));
    for i in items {
        let about: Vec<&str> = [&i.owner, &i.due].into_iter().flatten().map(String::as_str).filter(|s| !s.is_empty()).collect();
        let about = if about.is_empty() { String::new() } else { format!(" ({})", about.join(", ")) };
        out.push_str(&format!("- {}{about}\n", i.text));
    }
    out.push('\n');
}

fn summary(out: &mut String, w: &Written) {
    for s in &w.summary {
        out.push_str(&format!("- {s}\n"));
    }
    if !w.summary.is_empty() {
        out.push('\n');
    }
    items(out, "Decisions", &w.decisions);
    items(out, "Action items", &w.actions);
    items(out, "Open questions", &w.questions);
}

fn transcript(out: &mut String, lines: &[Line]) {
    let mut lines: Vec<&Line> = lines.iter().filter(|l| !l.echo).collect();
    lines.sort_by_key(|l| (l.start_ms, l.n));
    for l in lines {
        let at = clock(l.start_ms);
        match l.side {
            LineSide::You => out.push_str(&format!("**You** ({at}): {}\n\n", l.text)),
            LineSide::Them => out.push_str(&format!("**Them** ({at}): {}\n\n", l.text)),
            LineSide::Mark => {
                let what = match l.text.as_str() {
                    "paused" => "Paused here",
                    "dictated" => "You dictated something here. It is not part of the meeting.",
                    "asleep" => "The computer was asleep",
                    "device" => "A device changed, and nothing was recorded",
                    _ => continue,
                };
                out.push_str(&format!("*{what} ({at})*\n\n"));
            }
        }
    }
}

/// `None` if there is nothing of that kind.
pub(super) fn markdown(p: &Page<'_>, what: MeetingPart) -> Option<String> {
    let mut out = String::new();
    // Whoever reads this has to know that something is not there (N11).
    for m in &p.meeting.missing {
        out.push_str(&format!("*{}*\n\n", missing(m, p.meeting.duration_ms)));
    }
    if let Some(ms) = p.meeting.unwritten_from_ms {
        out.push_str(&format!("*The recording is only written down up to {}.*\n\n", clock(ms)));
    }
    let all = what == MeetingPart::All;
    // A model leaves things out and can be wrong, and that has to go wherever
    // its text goes.
    let draft = p.meeting.written_by.is_some();
    let mut part = |title: &str, body: String| {
        let body = body.trim();
        if body.is_empty() {
            return false;
        }
        out.push_str(&if all || title == DRAFT { format!("## {title}\n\n{body}\n\n") } else { format!("{body}\n\n") });
        true
    };
    let mut any = false;
    if what != MeetingPart::Transcript {
        let mut body = String::new();
        p.meeting.written.iter().for_each(|w| summary(&mut body, w));
        // Whoever gets this has not seen the page, which says the same.
        if !body.is_empty() && draft {
            body.push_str("*Written by a model on this computer, which can be wrong. The transcript is what counts.*\n");
        }
        any |= part(if draft { DRAFT } else { "Summary" }, body);
    }
    if all {
        any |= part("My notes", p.note.body.clone());
    }
    if what != MeetingPart::Summary {
        let mut body = String::new();
        transcript(&mut body, p.lines);
        any |= part("Transcript", body);
    }
    any.then(|| {
        let title = p.note.title.trim();
        let title = if title.is_empty() { "Meeting" } else { title };
        format!("# {title}\n\n{}\n", out.trim_end())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meeting() -> (Note, Meeting, Vec<Line>) {
        let line = |n, side, start_ms, text: &str, echo| Line { n, side, start_ms, end_ms: start_ms + 1, text: text.into(), echo };
        let note = Note { id: "n".into(), title: "Budget".into(), body: "ask Kim\n".into(), updated_at: 0, pinned: false };
        let action = WrittenItem { text: "Send the numbers.".into(), owner: Some("Kim".into()), due: Some("Friday".into()), from: vec![1] };
        let m = Meeting {
            note_id: "n".into(), started_at: 0, duration_ms: 4_000_000, status: MeetingStatus::Ready, progress: None, error: None,
            has_audio: false, written_by: None, edited: false, ended: Some(Ended::Stopped), speakers: true,
            written: Some(Written { summary: vec!["They met.".into()], actions: vec![action], ..Default::default() }),
            missing: vec![Missing { side: Side::Them, from_ms: 61_000, to_ms: 3_725_000, unwritten: false }],
            unwritten_from_ms: None, audio_until: None, auto_title: "Meeting".into(),
        };
        let lines = vec![
            line(1, LineSide::You, 65_000, "Hello.", false),
            line(2, LineSide::Them, 3_000, "Hi.", false),
            line(3, LineSide::You, 3_100, "Hi.", true),
            line(4, LineSide::Mark, 4_000, "paused", false),
        ];
        (note, m, lines)
    }

    #[test]
    fn everything_goes_in_order_and_echoes_stay_out() {
        let (note, m, lines) = meeting();
        let text = markdown(&Page { note: &note, meeting: &m, lines: &lines }, MeetingPart::All).unwrap();
        assert_eq!(
            text,
            "# Budget\n\n*The other side was not recorded from 1:01 to 1:02:05.*\n\n## Summary\n\n- They met.\n\n### Action items\n\n\
             - Send the numbers. (Kim, Friday)\n\n## My notes\n\nask Kim\n\n## Transcript\n\n**Them** (0:03): Hi.\n\n\
             *Paused here (0:04)*\n\n**You** (1:05): Hello.\n"
        );
    }

    #[test]
    fn one_part_has_no_heading_and_an_empty_one_is_nothing() {
        let (note, mut m, lines) = meeting();
        let text = |m: &Meeting, what| markdown(&Page { note: &note, meeting: m, lines: &lines }, what);
        let summary = text(&m, MeetingPart::Summary).unwrap();
        assert!(summary.starts_with("# Budget\n\n*The other side") && !summary.contains("\n## "), "{summary}");
        assert!(!summary.contains("Hello.") && !summary.contains("ask Kim"));
        let transcript = text(&m, MeetingPart::Transcript).unwrap();
        assert!(transcript.contains("**You**") && !transcript.contains("They met"));
        m.written = None;
        assert_eq!(text(&m, MeetingPart::Summary), None);
    }

    /// Not recorded and not written down are two things.
    #[test]
    fn what_is_missing_is_called_by_its_name() {
        let (note, mut m, lines) = meeting();
        let text = |m: &Meeting| markdown(&Page { note: &note, meeting: m, lines: &lines }, MeetingPart::Transcript).unwrap();
        m.missing[0].unwritten = true;
        m.unwritten_from_ms = Some(61_000);
        let t = text(&m);
        assert!(t.contains("*The other side was recorded but not written down from 1:01 to 1:02:05.*"), "{t}");
        assert!(t.contains("*The recording is only written down up to 1:01.*") && !t.contains("was not recorded"), "{t}");
        m.missing[0] = Missing { from_ms: 0, to_ms: m.duration_ms, ..m.missing[0] };
        assert!(text(&m).contains("*The other side was recorded but not written down.*"));
    }

    #[test]
    fn a_summary_says_that_a_model_wrote_it() {
        let (note, mut m, lines) = meeting();
        let text = |m: &Meeting, what| markdown(&Page { note: &note, meeting: m, lines: &lines }, what);
        let says = |t: Option<String>| t.is_some_and(|t| t.contains("Written by a model"));
        assert!(!says(text(&m, MeetingPart::All)), "the person did");
        assert!(text(&m, MeetingPart::All).unwrap().contains("## Summary\n"));
        m.written_by = Some("Gemma".into());
        assert!(says(text(&m, MeetingPart::All)) && says(text(&m, MeetingPart::Summary)));
        for what in [MeetingPart::All, MeetingPart::Summary] {
            assert_eq!(text(&m, what).unwrap().matches("## Summary (draft)\n\n- They met.").count(), 1, "{what:?}");
        }
        assert!(!says(text(&m, MeetingPart::Transcript)) && !text(&m, MeetingPart::Transcript).unwrap().contains("draft"));
        m.written = Some(Written::default());
        assert_eq!(text(&m, MeetingPart::Summary), None, "nothing to copy is nothing");
    }
}
