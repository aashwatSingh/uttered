//! Meetings and their lines. A meeting belongs to a note and goes with it.
//!
//! Everything here is one small transaction: dictation saves its history
//! through the same connection and must never wait for a meeting (N16).
use super::{deleted, empty_log, fail, name_from, new_id, now, text_of, Store};
use crate::model::*;
use rusqlite::{params, Connection, OptionalExtension, Row};

/// The second step of [`super::MIGRATIONS`]. New tables only: version 0.1.4
/// fills `notes` without naming its columns, so a new column there would stop
/// it from saving.
pub(super) const TABLES: &str = "
CREATE TABLE meetings (
  note_id TEXT PRIMARY KEY REFERENCES notes(id) ON DELETE CASCADE,
  started_at INTEGER NOT NULL, duration_ms INTEGER NOT NULL, status TEXT NOT NULL, error TEXT,
  audio INTEGER NOT NULL, written TEXT, written_by TEXT, edited INTEGER NOT NULL,
  done_you INTEGER NOT NULL, done_them INTEGER NOT NULL, ended TEXT, speakers INTEGER NOT NULL,
  missing TEXT NOT NULL, lines INTEGER NOT NULL
);
CREATE TABLE meeting_lines (
  note_id TEXT NOT NULL REFERENCES meetings(note_id) ON DELETE CASCADE,
  n INTEGER NOT NULL, side TEXT NOT NULL, start_ms INTEGER NOT NULL, end_ms INTEGER NOT NULL, text TEXT NOT NULL,
  echo INTEGER NOT NULL,
  PRIMARY KEY (note_id, n)
) WITHOUT ROWID;
";

/// A meeting as it is stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    pub note_id: String,
    pub started_at: i64,
    pub duration_ms: i64,
    pub status: MeetingStatus,
    pub error: Option<String>,
    pub audio: bool,
    pub written: Option<Written>,
    pub written_by: Option<String>,
    pub edited: bool,
    /// Everything said before this moment is in the lines, for each side.
    pub done_you: i64,
    pub done_them: i64,
    pub ended: Option<Ended>,
    pub speakers: bool,
    pub missing: Vec<Missing>,
}

impl Stored {
    pub fn done(&self, side: Side) -> i64 {
        match side {
            Side::You => self.done_you,
            Side::Them => self.done_them,
        }
    }

    /// The recording is not written down completely, and nobody is at it.
    pub fn is_unfinished(&self) -> bool {
        // Without a length nobody has been able to open it yet.
        self.status == MeetingStatus::Failed && (self.done_you.min(self.done_them) < self.duration_ms || self.duration_ms == 0)
    }

    /// What the windows see, except for what only the settings and the
    /// database know.
    pub fn shown(self, progress: Option<f64>) -> Meeting {
        Meeting {
            unwritten_from_ms: self.is_unfinished().then(|| self.done_you.min(self.done_them)),
            audio_until: None,
            auto_title: String::new(),
            note_id: self.note_id,
            started_at: self.started_at,
            duration_ms: self.duration_ms,
            status: self.status,
            progress,
            error: self.error,
            has_audio: self.audio,
            written: self.written,
            written_by: self.written_by,
            edited: self.edited,
            ended: self.ended,
            speakers: self.speakers,
            missing: self.missing,
        }
    }
}

/// Whether the microphone heard the loudspeakers in a line (N18). The number is
/// what the database has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Echo {
    No = 0,
    Yes = 1,
    /// Not known yet, because "them" is not written down so far. Such a line is
    /// held back once echoes have been proven in this meeting.
    Open = 2,
}

/// A line that has no number yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLine {
    pub side: LineSide,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub echo: Echo,
}

/// What [`Store::delete_meeting_lines`] took away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    /// The last number before the first line that is gone.
    pub after: i64,
    /// Everything from this moment on, or only the stretches below.
    pub from_ms: Option<i64>,
    pub stretches: Vec<(Side, i64, i64)>,
    /// Where the microphone may have heard what "them" said in these lines. A
    /// line of "you" from there that turns out to be an echo has to go too.
    pub echoes: Vec<(i64, i64)>,
}

/// An echo is heard between so long before and so long after the words it
/// repeats, in milliseconds. The times are those of `echo.rs` in the engine.
const ECHO_BEFORE: i64 = 300;
const ECHO_AFTER: i64 = 500;

/// Whether the microphone heard this line from the loudspeakers in one of these
/// stretches.
fn repeats(l: &Line, stretches: &[(i64, i64)]) -> bool {
    l.echo && stretches.iter().any(|(from, to)| l.start_ms <= *to && l.end_ms >= *from)
}

impl Store {
    /// Starts a meeting in a note, or in a new one. Returns the id of the note.
    pub fn create_meeting(&self, note_id: Option<&str>, started_at: i64) -> Result<String> {
        let mut db = self.db.lock();
        let tx = db.transaction().map_err(fail)?;
        let id = match note_id {
            Some(id) => {
                let found: Option<bool> = tx
                    .query_row(
                        "SELECT EXISTS (SELECT 1 FROM meetings WHERE note_id=?1) FROM notes WHERE id=?1",
                        [id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(fail)?;
                match found {
                    None => return Err(deleted("note")),
                    Some(true) => {
                        return Err(AppError::new("invalid", "This note has a meeting already. Record the next one into a new note."))
                    }
                    Some(false) => id.to_string(),
                }
            }
            None => {
                let id = new_id();
                tx.execute("INSERT INTO notes VALUES (?1,?2,'',?3,0)", params![id, title(&tx, started_at)?, now()]).map_err(fail)?;
                id
            }
        };
        tx.execute(
            "INSERT INTO meetings VALUES (?1,?2,0,'recording',NULL,1,NULL,NULL,0,0,0,NULL,0,'[]',0)",
            params![id, started_at],
        )
        .map_err(fail)?;
        tx.commit().map_err(fail)?;
        Ok(id)
    }

    pub fn meeting(&self, note_id: &str) -> Result<Option<Stored>> {
        get(&self.db.lock(), note_id).map_err(fail)
    }

    /// The title that a meeting of this moment gives to a new note.
    pub fn meeting_title(&self, started_at: i64) -> Result<String> {
        title(&self.db.lock(), started_at)
    }

    /// The newest first.
    pub fn meetings(&self) -> Result<Vec<Stored>> {
        let db = self.db.lock();
        let mut stmt = db.prepare_cached("SELECT * FROM meetings ORDER BY started_at DESC").map_err(fail)?;
        let rows = stmt.query_map([], stored);
        rows.and_then(|r| r.collect()).map_err(fail)
    }

    /// Changes a meeting, and says what it is now, or `None` if it was deleted
    /// in the meantime.
    pub fn change_meeting(&self, note_id: &str, change: impl FnOnce(&mut Stored)) -> Result<Option<Stored>> {
        let mut db = self.db.lock();
        let tx = db.transaction().map_err(fail)?;
        let Some(mut m) = get(&tx, note_id).map_err(fail)? else { return Ok(None) };
        let before = m.clone();
        change(&mut m);
        if m != before {
            put(&tx, &m).map_err(fail)?;
            tx.commit().map_err(fail)?;
        }
        Ok(Some(m))
    }

    /// Adds lines. `done`: everything this side said before that moment is in
    /// now. Both or neither are saved, so that after a crash no word is missing
    /// and none is there twice. Returns the last number before the new ones, or
    /// `None` if the meeting was deleted in the meantime.
    pub fn add_meeting_lines(&self, note_id: &str, new: &[NewLine], done: Option<(Side, i64)>) -> Result<Option<i64>> {
        let mut db = self.db.lock();
        let tx = db.transaction().map_err(fail)?;
        let before: Option<i64> = tx
            .query_row("SELECT lines FROM meetings WHERE note_id=?1", [note_id], |r| r.get(0))
            .optional()
            .map_err(fail)?;
        let Some(before) = before else { return Ok(None) };
        {
            let mut stmt = tx.prepare_cached("INSERT INTO meeting_lines VALUES (?1,?2,?3,?4,?5,?6,?7)").map_err(fail)?;
            for (n, l) in (before + 1..).zip(new) {
                stmt.execute(params![note_id, n, text_of(l.side), l.start_ms, l.end_ms, l.text, l.echo as i64]).map_err(fail)?;
            }
        }
        // Counted here and not by the lines that are there, because the number
        // of a deleted line must not come back.
        tx.execute("UPDATE meetings SET lines=?2 WHERE note_id=?1", params![note_id, before + new.len() as i64]).map_err(fail)?;
        if let Some((side, ms)) = done {
            let sql = match side {
                Side::You => "UPDATE meetings SET done_you=max(done_you,?2) WHERE note_id=?1",
                Side::Them => "UPDATE meetings SET done_them=max(done_them,?2) WHERE note_id=?1",
            };
            tx.execute(sql, params![note_id, ms]).map_err(fail)?;
        }
        tx.commit().map_err(fail)?;
        Ok(Some(before))
    }

    /// Says of lines that were open whether they are echoes.
    pub fn judge_lines(&self, note_id: &str, judged: &[(i64, bool)]) -> Result<()> {
        let mut db = self.db.lock();
        let tx = db.transaction().map_err(fail)?;
        for (n, echo) in judged {
            tx.execute("UPDATE meeting_lines SET echo=?3 WHERE note_id=?1 AND n=?2", params![note_id, n, echo]).map_err(fail)?;
        }
        tx.commit().map_err(fail)
    }

    /// Shows what was still open when Uttered closed. Nobody can tell any more.
    pub fn judge_the_rest(&self, note_id: &str) -> Result<()> {
        let sql = "UPDATE meeting_lines SET echo=0 WHERE note_id=?1 AND echo=2";
        self.db.lock().execute(sql, [note_id]).map(drop).map_err(fail)
    }

    /// The lines after number `after`, in the order of their numbers. An echo
    /// only counts as one in a meeting where that has been proven (N18). A line
    /// that waits to be compared is held back only while that can still happen.
    pub fn meeting_lines(&self, note_id: &str, after: i64) -> Result<Vec<Line>> {
        let held = "NOT (echo=2 AND speakers AND status IN ('recording','transcribing'))";
        lines(&self.db.lock(), note_id, after, held).map_err(fail)
    }

    /// `to` is a number, or `None` for everything from that moment on, whoever
    /// said it. Then nothing later may stay, so the summary goes too.
    pub fn delete_meeting_lines(&self, note_id: &str, from: i64, to: Option<i64>) -> Result<Removed> {
        let mut db = self.db.lock();
        let tx = db.transaction().map_err(fail)?;
        let mut m = get(&tx, note_id).map_err(fail)?.ok_or_else(|| deleted("meeting"))?;
        // Also those that nobody can see yet.
        let all = lines(&tx, note_id, 0, "1").map_err(fail)?;
        let from_ms = match to {
            None => Some(all.iter().find(|l| l.n == from).ok_or_else(|| deleted("line"))?.start_ms),
            Some(_) => None,
        };
        let meant = |l: &Line| match (from_ms, to) {
            (Some(ms), _) => l.start_ms >= ms,
            (None, to) => l.n >= from && to.is_some_and(|to| l.n <= to),
        };
        let echoes: Vec<(i64, i64)> = all
            .iter()
            .filter(|l| meant(l) && l.side == LineSide::Them)
            .map(|l| ((l.start_ms - ECHO_BEFORE).max(0), l.end_ms + ECHO_AFTER))
            .collect();
        // The same words are in the hidden echo, one click away and in every export.
        let out: Vec<&Line> = all.iter().filter(|l| meant(l) || repeats(l, &echoes)).collect();
        let first = out.iter().map(|l| l.n).min().ok_or_else(|| deleted("line"))?;
        for l in &out {
            tx.execute("DELETE FROM meeting_lines WHERE note_id=?1 AND n=?2", params![note_id, l.n]).map_err(fail)?;
        }
        forget(&mut m, &out.iter().map(|l| l.n).collect::<Vec<_>>(), from_ms.is_some());
        put(&tx, &m).map_err(fail)?;
        tx.commit().map_err(fail)?;
        empty_log(&db);
        // Also where no line was made of an echo so far.
        let heard = echoes.iter().filter(|_| m.speakers).map(|(from, to)| (Side::You, *from, *to));
        let stretches = out
            .iter()
            .filter_map(|l| match l.side {
                LineSide::You => Some((Side::You, l.start_ms, l.end_ms)),
                LineSide::Them => Some((Side::Them, l.start_ms, l.end_ms)),
                LineSide::Mark => None,
            })
            .chain(heard)
            .collect();
        Ok(Removed { after: first - 1, from_ms, stretches, echoes })
    }

    /// Deletes the echoes of lines that were deleted before anybody knew that
    /// these are echoes. Returns the last number before the first, if any went.
    pub fn delete_echoes(&self, note_id: &str, stretches: &[(i64, i64)]) -> Result<Option<i64>> {
        let mut db = self.db.lock();
        let tx = db.transaction().map_err(fail)?;
        let all = lines(&tx, note_id, 0, "1").map_err(fail)?;
        let gone: Vec<i64> = all.iter().filter(|l| repeats(l, stretches)).map(|l| l.n).collect();
        let Some(first) = gone.iter().min() else { return Ok(None) };
        for n in &gone {
            tx.execute("DELETE FROM meeting_lines WHERE note_id=?1 AND n=?2", params![note_id, n]).map_err(fail)?;
        }
        tx.commit().map_err(fail)?;
        empty_log(&db);
        Ok(Some(first - 1))
    }

    /// Deletes the meeting and keeps the note, unless nobody wrote anything in
    /// it. With `keep_note` it stays in any case, because it was there before.
    /// Returns whether it is still there.
    pub fn discard_meeting(&self, note_id: &str, keep_note: bool) -> Result<bool> {
        let mut db = self.db.lock();
        let tx = db.transaction().map_err(fail)?;
        if let Some(m) = get(&tx, note_id).map_err(fail)? {
            tx.execute("DELETE FROM meetings WHERE note_id=?1", [note_id]).map_err(fail)?;
            let sql = "DELETE FROM notes WHERE id=?1 AND NOT ?3 AND NOT pinned AND title IN ('',?2) AND trim(body, char(9,10,13,32))=''";
            tx.execute(sql, params![note_id, title(&tx, m.started_at)?, keep_note]).map_err(fail)?;
        }
        let there = tx.query_row("SELECT EXISTS (SELECT 1 FROM notes WHERE id=?1)", [note_id], |r| r.get(0)).map_err(fail)?;
        tx.commit().map_err(fail)?;
        empty_log(&db);
        Ok(there)
    }

    /// Meetings with their lines, for `export_data`.
    pub(super) fn exported_meetings(&self) -> Result<Vec<serde_json::Value>> {
        self.meetings()?
            .into_iter()
            .map(|m| {
                let lines = self.meeting_lines(&m.note_id, 0)?;
                let mut v = serde_json::to_value(m.shown(None)).unwrap_or_default();
                v["lines"] = serde_json::to_value(lines).unwrap_or_default();
                // These say what this Uttered is going to do, which is no data.
                for key in ["progress", "audioUntil", "autoTitle"] {
                    v.as_object_mut().map(|v| v.remove(key));
                }
                Ok(v)
            })
            .collect()
    }
}

/// Takes out of the summary what came from lines that are gone.
fn forget(m: &mut Stored, gone: &[i64], everything: bool) {
    // The sentences of a summary do not say where they came from, so it goes
    // as a whole. Only what the person wrote there stays when one line goes.
    if everything || !m.edited {
        (m.written, m.written_by, m.edited) = (None, None, false);
        return;
    }
    let Some(w) = &mut m.written else { return };
    for items in [&mut w.decisions, &mut w.actions, &mut w.questions] {
        items.retain_mut(|i| {
            let had = !i.from.is_empty();
            i.from.retain(|n| !gone.contains(n));
            !(had && i.from.is_empty())
        });
    }
}

/// "Meeting 1 Jan 2027, 14:05", in the time of this computer.
fn title(db: &Connection, started_at: i64) -> Result<String> {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (year, month, day, time): (i64, i64, i64, String) = db
        .query_row(
            "SELECT strftime('%Y',t)+0, strftime('%m',t)+0, strftime('%d',t)+0, strftime('%H:%M',t)
             FROM (SELECT datetime(?1/1000,'unixepoch','localtime') AS t)",
            [started_at],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(fail)?;
    let month = MONTHS.get((month - 1).max(0) as usize).unwrap_or(&"");
    Ok(format!("Meeting {day} {month} {year}, {time}"))
}

fn get(db: &Connection, note_id: &str) -> rusqlite::Result<Option<Stored>> {
    db.prepare_cached("SELECT * FROM meetings WHERE note_id=?1")?.query_row([note_id], stored).optional()
}

fn put(db: &Connection, m: &Stored) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE meetings SET duration_ms=?2,status=?3,error=?4,audio=?5,written=?6,written_by=?7,edited=?8,
           done_you=?9,done_them=?10,ended=?11,speakers=?12,missing=?13 WHERE note_id=?1",
        params![
            m.note_id,
            m.duration_ms,
            text_of(m.status),
            m.error,
            m.audio,
            m.written.as_ref().and_then(|w| serde_json::to_string(w).ok()),
            m.written_by,
            m.edited,
            m.done_you,
            m.done_them,
            m.ended.map(text_of),
            m.speakers,
            serde_json::to_string(&m.missing).unwrap_or_else(|_| "[]".into()),
        ],
    )
    .map(drop)
}

fn stored(r: &Row<'_>) -> rusqlite::Result<Stored> {
    Ok(Stored {
        note_id: r.get("note_id")?,
        started_at: r.get("started_at")?,
        duration_ms: r.get("duration_ms")?,
        status: name_from(r.get("status")?, MeetingStatus::Failed),
        error: r.get("error")?,
        audio: r.get("audio")?,
        written: r.get::<_, Option<String>>("written")?.and_then(|w| serde_json::from_str(&w).ok()),
        written_by: r.get("written_by")?,
        edited: r.get("edited")?,
        done_you: r.get("done_you")?,
        done_them: r.get("done_them")?,
        ended: r.get::<_, Option<String>>("ended")?.map(|e| name_from(e, Ended::Stopped)),
        speakers: r.get("speakers")?,
        missing: serde_json::from_str(&r.get::<_, String>("missing")?).unwrap_or_default(),
    })
}

fn lines(db: &Connection, note_id: &str, after: i64, which: &str) -> rusqlite::Result<Vec<Line>> {
    let mut stmt = db.prepare_cached(&format!(
        "SELECT n, side, start_ms, end_ms, text, echo=1 AND speakers FROM meeting_lines JOIN meetings USING (note_id)
         WHERE note_id=?1 AND n>?2 AND {which} ORDER BY n"
    ))?;
    let rows = stmt.query_map(params![note_id, after], |r| {
        Ok(Line {
            n: r.get(0)?,
            side: name_from(r.get(1)?, LineSide::Them),
            start_ms: r.get(2)?,
            end_ms: r.get(3)?,
            text: r.get(4)?,
            echo: r.get(5)?,
        })
    })?;
    rows.collect()
}

#[cfg(test)]
#[path = "meetings_tests.rs"]
mod tests;
