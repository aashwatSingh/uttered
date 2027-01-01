//! History, dictionary, snippets, notes and totals, in one SQLite file.
use crate::files;
use crate::model::*;
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::{Path, PathBuf};
use std::time::Duration;

mod meetings;
pub use meetings::{Echo, NewLine, Removed, Stored};

/// Each entry brings the file one version further. Never change one that shipped.
const MIGRATIONS: &[&str] = &[FIRST, meetings::TABLES];

const FIRST: &str = "
CREATE TABLE history (
  id TEXT PRIMARY KEY, created_at INTEGER NOT NULL, raw TEXT NOT NULL, text TEXT NOT NULL,
  app TEXT, category TEXT NOT NULL, mode TEXT NOT NULL, duration_ms INTEGER NOT NULL,
  words INTEGER NOT NULL, model_id TEXT NOT NULL, polished INTEGER NOT NULL,
  status TEXT NOT NULL, error TEXT, audio TEXT, edits TEXT NOT NULL
);
CREATE UNIQUE INDEX history_time ON history (created_at);
CREATE TABLE daily (day TEXT PRIMARY KEY, words INTEGER NOT NULL, ms INTEGER NOT NULL);
CREATE TABLE dictionary (
  id TEXT PRIMARY KEY, word TEXT NOT NULL UNIQUE COLLATE NOCASE, sounds_like TEXT NOT NULL,
  starred INTEGER NOT NULL, source TEXT NOT NULL, created_at INTEGER NOT NULL
);
CREATE TABLE snippets (
  id TEXT PRIMARY KEY, trigger TEXT NOT NULL UNIQUE COLLATE NOCASE, expansion TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE TABLE notes (
  id TEXT PRIMARY KEY, title TEXT NOT NULL, body TEXT NOT NULL, updated_at INTEGER NOT NULL,
  pinned INTEGER NOT NULL
);
";

pub const MAX_FIELD: usize = 60;
pub const MAX_EXPANSION: usize = 4_000;
const TYPING_WPM: f64 = 40.0;
const AUDIO_DAYS: i64 = 14;
/// How long recordings are kept at most (H5).
pub const AUDIO_AGE: Duration = Duration::from_secs(AUDIO_DAYS as u64 * 24 * 3600);
const AUDIO_BYTES: u64 = 500 * 1024 * 1024;
const DAY_MS: i64 = 86_400_000;

pub struct Store {
    db: Mutex<Connection>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    Fine,
    /// The old file was damaged. It is kept here and a new one was started.
    Damaged(PathBuf),
}

fn fail(e: rusqlite::Error) -> AppError {
    log::error!("store: {}", redact(&e));
    AppError::new("storage", "Uttered could not read or write its data. Check that the disk is not full, then try again.")
}

/// SQLite messages can quote statements, but never values. Conversion errors can.
fn redact(e: &rusqlite::Error) -> String {
    match e {
        rusqlite::Error::SqliteFailure(code, _) => format!("{code}"),
        other => std::any::type_name_of_val(other).to_string(),
    }
}

fn now() -> i64 {
    crate::session::runner::unix_ms() as i64
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

pub fn count_words(text: &str) -> u32 {
    text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count() as u32
}

fn text_of<T: serde::Serialize>(v: T) -> String {
    match serde_json::to_value(v) {
        Ok(serde_json::Value::String(s)) => s,
        Ok(other) => other.to_string(),
        Err(_) => String::new(),
    }
}

fn name_from<T: serde::de::DeserializeOwned>(s: String, or: T) -> T {
    serde_json::from_value(serde_json::Value::String(s)).unwrap_or(or)
}

impl Store {
    /// Opens the file. Only real damage makes it start a new one: a full disk
    /// or a scanner in the way is an error, and the file stays where it is.
    pub fn open(path: &Path) -> Result<(Self, Opened)> {
        bring_back(path);
        let mut waits = [50, 150, 300, 500].into_iter();
        loop {
            match Self::connect(path) {
                Ok(db) => return Ok((Self { db: Mutex::new(db) }, Opened::Fine)),
                Err(e) if is_damage(&e) => {
                    log::error!("store: starting a new file: {}", redact(&e));
                    return Self::start_again(path, Self::connect);
                }
                // SQLite has already waited for a lock. Others may let go soon.
                Err(e) => match waits.next().filter(|_| !is_locked(&e)) {
                    Some(ms) => std::thread::sleep(Duration::from_millis(ms)),
                    None => return Err(fail(e)),
                },
            }
        }
    }

    /// Sets a damaged file aside and starts a new one, or changes nothing.
    fn start_again(
        path: &Path,
        make: impl FnOnce(&Path) -> rusqlite::Result<Connection>,
    ) -> Result<(Self, Opened)> {
        let kept = part(path, &format!("{ASIDE}{}", now()));
        move_all(path, &kept).map_err(|e| {
            log::error!("store: could not set the file aside: {e}");
            AppError::new("storage", "Uttered could not open its data folder.")
        })?;
        match make(path) {
            Ok(db) => Ok((Self { db: Mutex::new(db) }, Opened::Damaged(kept))),
            Err(e) => {
                // Nothing has been saved in the new one yet.
                remove_all(path);
                if let Err(e) = move_all(&kept, path) {
                    log::error!("store: could not put the file back: {e}");
                }
                Err(fail(e))
            }
        }
    }

    fn connect(path: &Path) -> rusqlite::Result<Connection> {
        // Create it with the right permissions before SQLite does.
        let _ = files::open_append(path);
        let mut db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(3))?;
        db.pragma_update(None, "journal_mode", "wal")?;
        db.pragma_update(None, "synchronous", "normal")?;
        db.pragma_update(None, "secure_delete", "on")?;
        // A note takes its meeting with it.
        db.pragma_update(None, "foreign_keys", "on")?;
        let healthy: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if healthy != "ok" {
            return Err(check_failed(&healthy));
        }
        let version: usize = db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let tx = db.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
        }
        // Proves that the tables are there, whatever the version number says.
        db.prepare("SELECT id FROM history LIMIT 1")?.exists([])?;
        Ok(db)
    }

    // --- history --------------------------------------------------------

    /// Adds or replaces an entry. `audio` is the recording to keep with it.
    pub fn put_history(&self, e: &mut HistoryEntry, audio: Option<&Path>) -> Result<()> {
        let db = self.db.lock();
        let exists: bool = db
            .query_row("SELECT 1 FROM history WHERE id=?1", [&e.id], |_| Ok(true))
            .optional()
            .map_err(fail)?
            .unwrap_or(false);
        if !exists {
            // Paging goes by time, so no two entries may share one.
            let latest: Option<i64> = db
                .query_row("SELECT max(created_at) FROM history WHERE created_at BETWEEN ?1 AND ?1+1000", [e.created_at], |r| r.get(0))
                .map_err(fail)?;
            if let Some(latest) = latest {
                e.created_at = latest + 1;
            }
        }
        e.has_audio = audio.is_some();
        db.execute(
            "INSERT INTO history (id,created_at,raw,text,app,category,mode,duration_ms,words,model_id,polished,status,error,audio,edits)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
             ON CONFLICT(id) DO UPDATE SET raw=?3,text=?4,app=?5,category=?6,mode=?7,duration_ms=?8,words=?9,
               model_id=?10,polished=?11,status=?12,error=?13,audio=?14,edits=?15",
            params![
                e.id, e.created_at, e.raw, e.text, e.app, text_of(e.category), text_of(e.mode), e.duration_ms,
                e.words, e.model_id, e.polished, text_of(e.status), e.error,
                audio.map(|p| p.to_string_lossy().into_owned()),
                serde_json::to_string(&e.edits).unwrap_or_else(|_| "[]".into()),
            ],
        )
        .map_err(fail)?;
        Ok(())
    }

    /// Changes an entry that is still there. Returns false, and writes nothing,
    /// if it was deleted in the meantime. A recording can be let go of here,
    /// but one that is gone does not come back.
    pub fn update_history(&self, e: &mut HistoryEntry, keep_audio: bool) -> Result<bool> {
        let has_audio = self
            .db
            .lock()
            .query_row(
                "UPDATE history SET raw=?2,text=?3,app=?4,category=?5,mode=?6,duration_ms=?7,words=?8,model_id=?9,
                   polished=?10,status=?11,error=?12,edits=?13,audio=CASE WHEN ?14 THEN audio END
                 WHERE id=?1 RETURNING audio IS NOT NULL",
                params![
                    e.id, e.raw, e.text, e.app, text_of(e.category), text_of(e.mode), e.duration_ms, e.words, e.model_id,
                    e.polished, text_of(e.status), e.error, serde_json::to_string(&e.edits).unwrap_or_else(|_| "[]".into()),
                    keep_audio,
                ],
                |r| r.get(0),
            )
            .optional()
            .map_err(fail)?;
        e.has_audio = has_audio.unwrap_or(false);
        Ok(has_audio.is_some())
    }

    /// Recordings in `folder` that no entry names and that are older than `age`.
    /// Nobody can reach them from History, so nothing else ever deletes them.
    ///
    /// After a damaged file was replaced this is true of all recordings, and
    /// the old file may still be saved. So give [`AUDIO_AGE`], unless the person
    /// has just asked for everything to go.
    pub fn unnamed_audio(&self, folder: &Path, age: Duration) -> Result<Vec<PathBuf>> {
        // The files first: an entry is always written before its file arrives.
        let Ok(files) = std::fs::read_dir(folder) else { return Ok(vec![]) };
        let mut found: Vec<PathBuf> = files
            .flatten()
            .filter(|f| {
                let old = |m: std::fs::Metadata| m.is_file() && m.modified().is_ok_and(|t| t.elapsed().unwrap_or_default() >= age);
                f.metadata().is_ok_and(old)
            })
            .map(|f| f.path())
            .filter(|p| p.extension().is_some_and(|e| e == "wav"))
            .collect();
        // By name alone, because the same folder can be written in many ways.
        let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
        let named: std::collections::HashSet<_> =
            audio_of(&self.db.lock(), "1=1", &[]).map_err(fail)?.iter().map(|(_, p)| name(p)).collect();
        found.retain(|p| !named.contains(&name(p)));
        Ok(found)
    }

    pub fn list_history(&self, query: &str, before: Option<i64>, limit: u32) -> Result<HistoryPage> {
        let limit = limit.clamp(1, 500);
        let like = format!("%{}%", escape_like(query.trim()));
        let db = self.db.lock();
        let mut stmt = db
            .prepare_cached(
                "SELECT * FROM history WHERE created_at < ?1
                 AND (?2 = '%%' OR text LIKE ?2 ESCAPE '\\' OR raw LIKE ?2 ESCAPE '\\' OR app LIKE ?2 ESCAPE '\\')
                 ORDER BY created_at DESC LIMIT ?3",
            )
            .map_err(fail)?;
        let mut entries = stmt
            .query_map(params![before.unwrap_or(i64::MAX), like, limit + 1], entry)
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(fail)?;
        let more = entries.len() > limit as usize;
        entries.truncate(limit as usize);
        Ok(HistoryPage { entries, more })
    }

    pub fn history_entry(&self, id: &str) -> Result<Option<(HistoryEntry, Option<PathBuf>)>> {
        self.db
            .lock()
            .query_row("SELECT * FROM history WHERE id=?1", [id], |r| {
                Ok((entry(r)?, r.get::<_, Option<String>>("audio")?.map(PathBuf::from)))
            })
            .optional()
            .map_err(fail)
    }

    pub fn last_text(&self) -> Result<Option<String>> {
        self.db
            .lock()
            .query_row(
                "SELECT text FROM history WHERE status='ok' AND text<>'' ORDER BY created_at DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(fail)
    }

    pub fn delete_history(&self, ids: &[String]) -> Result<()> {
        let mut db = self.db.lock();
        let tx = db.transaction().map_err(fail)?;
        let mut audio = vec![];
        for id in ids {
            audio.extend(delete_entries(&tx, "id=?1", params![id]).map_err(fail)?);
        }
        tx.commit().map_err(fail)?;
        for (_, path) in &audio {
            remove(path);
        }
        empty_log(&db);
        Ok(())
    }

    pub fn clear_history(&self) -> Result<()> {
        let mut db = self.db.lock();
        let tx = db.transaction().map_err(fail)?;
        let audio = delete_entries(&tx, "1=1", &[]).map_err(fail)?;
        tx.commit().map_err(fail)?;
        for (_, path) in &audio {
            remove(path);
        }
        empty_log(&db);
        Ok(())
    }

    /// Removes what the settings no longer allow to be kept (H4, H5).
    /// Returns true if entries went away.
    pub fn tidy(&self, keep: Keep, keep_audio: bool) -> Result<bool> {
        let oldest = match keep {
            Keep::Forever => 0,
            Keep::Days30 => now() - 30 * DAY_MS,
            Keep::Hours24 => now() - DAY_MS,
            Keep::Never => i64::MAX,
        };
        let mut db = self.db.lock();
        let tx = db.transaction().map_err(fail)?;
        let audio = delete_entries(&tx, "created_at < ?1", params![oldest]).map_err(fail)?;
        let gone = tx.changes() > 0;
        tx.commit().map_err(fail)?;
        for (_, path) in &audio {
            remove(path);
        }
        if gone {
            empty_log(&db);
        }

        // A recording that did not become text is all there is of it, so it
        // stays for the two weeks even if recordings are not kept otherwise.
        let filter = "(created_at < ?1 OR (?2 AND status = 'ok'))";
        let mut audio = audio_of(&db, filter, params![now() - AUDIO_DAYS * DAY_MS, !keep_audio]).map_err(fail)?;
        let mut total = 0;
        for (id, path) in audio_of(&db, "1=1 ORDER BY created_at DESC", &[]).map_err(fail)? {
            total += std::fs::metadata(&path).map_or(0, |m| m.len());
            if total > AUDIO_BYTES {
                audio.push((id, path));
            }
        }
        // One that cannot be deleted now keeps its place, and its turn comes again.
        for (id, _) in audio.iter().filter(|(_, p)| remove(p)) {
            db.execute("UPDATE history SET audio=NULL WHERE id=?1", [id]).map_err(fail)?;
        }
        Ok(gone)
    }

    // --- totals ---------------------------------------------------------

    /// Counts a finished dictation. Kept apart from history, so the numbers
    /// survive when texts are deleted or never stored.
    pub fn add_to_stats(&self, words: u32, ms: u64) -> Result<()> {
        self.db
            .lock()
            .execute(
                "INSERT INTO daily VALUES (date('now','localtime'),?1,?2)
                 ON CONFLICT(day) DO UPDATE SET words=words+?1, ms=ms+?2",
                params![words, ms as i64],
            )
            .map(drop)
            .map_err(fail)
    }

    pub fn stats(&self) -> Result<Stats> {
        let db = self.db.lock();
        let (total, ms): (i64, i64) = db
            .query_row("SELECT coalesce(sum(words),0), coalesce(sum(ms),0) FROM daily", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map_err(fail)?;
        let mut stmt = db
            .prepare_cached(
                "WITH RECURSIVE d(n) AS (SELECT 83 UNION ALL SELECT n-1 FROM d WHERE n>0)
                 SELECT date('now','localtime','-'||n||' days') AS day, coalesce(daily.words,0)
                 FROM d LEFT JOIN daily ON daily.day = date('now','localtime','-'||n||' days') ORDER BY n DESC",
            )
            .map_err(fail)?;
        let per_day: Vec<DayWords> = stmt
            .query_map([], |r| Ok(DayWords { day: r.get(0)?, words: r.get(1)? }))
            .and_then(|r| r.collect())
            .map_err(fail)?;
        // A streak still counts today if nothing was said yet today.
        let streak: i64 = db
            .query_row(
                "WITH RECURSIVE s(day, n) AS (
                   SELECT CASE WHEN EXISTS (SELECT 1 FROM daily WHERE day=date('now','localtime') AND words>0)
                     THEN date('now','localtime') ELSE date('now','localtime','-1 day') END, 0
                   UNION ALL
                   SELECT date(s.day,'-1 day'), n+1 FROM s JOIN daily d ON d.day=s.day WHERE d.words>0)
                 SELECT max(n) FROM s",
                [],
                |r| r.get(0),
            )
            .map_err(fail)?;
        let minutes = ms as f64 / 60_000.0;
        Ok(Stats {
            total_words: total,
            words_today: per_day.last().map_or(0, |d| d.words),
            average_wpm: if minutes > 0.05 { (total as f64 / minutes).round() as i64 } else { 0 },
            day_streak: streak,
            minutes_saved: (total as f64 / TYPING_WPM - minutes).max(0.0).round() as i64,
            per_day,
        })
    }

    fn delete_from(&self, table: &str, id: &str) -> Result<()> {
        let db = self.db.lock();
        db.execute(&format!("DELETE FROM {table} WHERE id=?1"), [id]).map_err(fail)?;
        empty_log(&db);
        Ok(())
    }

    // --- dictionary -----------------------------------------------------

    pub fn dictionary(&self) -> Result<Vec<DictionaryEntry>> {
        let db = self.db.lock();
        let mut stmt = db
            .prepare_cached("SELECT * FROM dictionary ORDER BY starred DESC, created_at DESC, word COLLATE NOCASE")
            .map_err(fail)?;
        let rows = stmt.query_map([], |r| {
            Ok(DictionaryEntry {
                id: r.get("id")?,
                word: r.get("word")?,
                sounds_like: serde_json::from_str(&r.get::<_, String>("sounds_like")?).unwrap_or_default(),
                starred: r.get("starred")?,
                source: name_from(r.get("source")?, Source::Manual),
                created_at: r.get("created_at")?,
            })
        });
        rows.and_then(|r| r.collect()).map_err(fail)
    }

    pub fn save_dictionary(&self, mut e: DictionaryEntry) -> Result<Vec<DictionaryEntry>> {
        e.word = clean_field(&e.word);
        check_field(&e.word, "word")?;
        let mut seen = Vec::<String>::new();
        for s in &e.sounds_like {
            let s = clean_field(s);
            if s.is_empty() || seen.iter().any(|t| t.eq_ignore_ascii_case(&s)) || s == e.word {
                continue;
            }
            check_field(&s, "spoken form")?;
            seen.push(s);
        }
        let list = serde_json::to_string(&seen).unwrap_or_default();
        let db = self.db.lock();
        // With an id it was there before, so if it is missing it was deleted.
        let done = if e.id.is_empty() {
            let new = params![new_id(), e.word, list, e.starred, text_of(e.source), now()];
            db.execute("INSERT INTO dictionary VALUES (?1,?2,?3,?4,?5,?6)", new)
        } else {
            db.execute("UPDATE dictionary SET word=?2, sounds_like=?3, starred=?4 WHERE id=?1", params![e.id, e.word, list, e.starred])
        };
        if done.map_err(|err| duplicate(err, &format!("\"{}\" is already in your dictionary.", e.word)))? == 0 {
            return Err(deleted("word"));
        }
        drop(db);
        self.dictionary()
    }

    pub fn delete_dictionary(&self, id: &str) -> Result<Vec<DictionaryEntry>> {
        self.delete_from("dictionary", id)?;
        self.dictionary()
    }

    /// One word on each line, or `misheard,correct` (D4).
    pub fn import_words(&self, text: &str) -> Result<ImportResult> {
        let (mut added, mut skipped) = (0, 0);
        let mut db = self.db.lock();
        let tx = db.transaction().map_err(fail)?;
        for line in text.trim_start_matches('\u{feff}').lines().take(20_000) {
            let cells = csv_cells(line);
            let (heard, word) = match cells.as_slice() {
                [] => continue,
                [word] => (None, clean_field(word)),
                [heard, word, ..] => (Some(clean_field(heard)), clean_field(word)),
            };
            if word.is_empty() && heard.as_deref().unwrap_or("").is_empty() {
                continue;
            }
            let heard: Vec<String> = heard.into_iter().filter(|h| !h.is_empty() && *h != word).collect();
            let fits = check_field(&word, "word").is_ok()
                && heard.iter().all(|h| check_field(h, "spoken form").is_ok());
            let known: Option<(String, String)> = tx
                .query_row("SELECT id, sounds_like FROM dictionary WHERE word=?1", [&word], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()
                .map_err(fail)?;
            let changed = match (fits, known) {
                (false, _) => false,
                (true, None) => {
                    let list = serde_json::to_string(&heard).unwrap_or_default();
                    tx.execute("INSERT INTO dictionary VALUES (?1,?2,?3,0,'manual',?4)", params![new_id(), word, list, now()])
                        .map_err(fail)?;
                    true
                }
                (true, Some((id, list))) => {
                    let mut list: Vec<String> = serde_json::from_str(&list).unwrap_or_default();
                    let new: Vec<_> = heard.into_iter().filter(|h| !list.iter().any(|l| l.eq_ignore_ascii_case(h))).collect();
                    let any = !new.is_empty();
                    if any {
                        list.extend(new);
                        tx.execute("UPDATE dictionary SET sounds_like=?2 WHERE id=?1", params![id, serde_json::to_string(&list).unwrap_or_default()])
                            .map_err(fail)?;
                    }
                    any
                }
            };
            *if changed { &mut added } else { &mut skipped } += 1;
        }
        tx.commit().map_err(fail)?;
        Ok(ImportResult { added, skipped })
    }

    // --- snippets -------------------------------------------------------

    pub fn snippets(&self) -> Result<Vec<Snippet>> {
        let db = self.db.lock();
        let mut stmt = db.prepare_cached("SELECT * FROM snippets ORDER BY created_at DESC").map_err(fail)?;
        let rows = stmt.query_map([], |r| {
            Ok(Snippet { id: r.get(0)?, trigger: r.get(1)?, expansion: r.get(2)?, created_at: r.get(3)? })
        });
        rows.and_then(|r| r.collect()).map_err(fail)
    }

    pub fn save_snippet(&self, mut s: Snippet) -> Result<Vec<Snippet>> {
        s.trigger = clean_field(&s.trigger);
        check_field(&s.trigger, "trigger")?;
        s.expansion = s.expansion.replace("\r\n", "\n");
        if s.expansion.trim().is_empty() {
            return Err(AppError::new("invalid", "Write the text this snippet should insert."));
        }
        if s.expansion.chars().count() > MAX_EXPANSION {
            return Err(AppError::new("invalid", "Snippets can have up to 4,000 characters."));
        }
        let db = self.db.lock();
        let done = if s.id.is_empty() {
            db.execute("INSERT INTO snippets VALUES (?1,?2,?3,?4)", params![new_id(), s.trigger, s.expansion, now()])
        } else {
            db.execute("UPDATE snippets SET trigger=?2, expansion=?3 WHERE id=?1", params![s.id, s.trigger, s.expansion])
        };
        if done.map_err(|e| duplicate(e, &format!("You already have a snippet for \"{}\".", s.trigger)))? == 0 {
            return Err(deleted("snippet"));
        }
        drop(db);
        self.snippets()
    }

    pub fn delete_snippet(&self, id: &str) -> Result<Vec<Snippet>> {
        self.delete_from("snippets", id)?;
        self.snippets()
    }

    // --- notes ----------------------------------------------------------

    pub fn notes(&self) -> Result<Vec<Note>> {
        let db = self.db.lock();
        let mut stmt = db.prepare_cached("SELECT * FROM notes ORDER BY pinned DESC, updated_at DESC").map_err(fail)?;
        let rows = stmt.query_map([], |r| {
            Ok(Note { id: r.get(0)?, title: r.get(1)?, body: r.get(2)?, updated_at: r.get(3)?, pinned: r.get(4)? })
        });
        rows.and_then(|r| r.collect()).map_err(fail)
    }

    /// A page saves as the person types, so a save can arrive after the note was
    /// deleted. It stays deleted then.
    pub fn save_note(&self, n: Note) -> Result<Vec<Note>> {
        if n.title.len() + n.body.len() > 4_000_000 {
            return Err(AppError::new("invalid", "This note is too long to save. Split it into two."));
        }
        let (sql, id) = if n.id.is_empty() {
            ("INSERT INTO notes VALUES (?1,?2,?3,?4,?5)", new_id())
        } else {
            (
                "UPDATE notes SET title=?2, body=?3, updated_at=CASE WHEN title=?2 AND body=?3 THEN updated_at ELSE ?4 END, pinned=?5
                 WHERE id=?1",
                n.id,
            )
        };
        self.db.lock().execute(sql, params![id, n.title, n.body, now(), n.pinned]).map_err(fail)?;
        self.notes()
    }

    pub fn delete_note(&self, id: &str) -> Result<Vec<Note>> {
        self.delete_from("notes", id)?;
        self.notes()
    }

    /// Everything the person made, for `export_data`. No keys, no audio.
    pub fn export(&self, settings: &Settings) -> Result<serde_json::Value> {
        let mut history = Vec::new();
        let mut before = None;
        loop {
            let page = self.list_history("", before, 500)?;
            before = page.entries.last().map(|e| e.created_at);
            history.extend(page.entries);
            if !page.more {
                break;
            }
        }
        Ok(serde_json::json!({
            "app": "Uttered", "format": 1, "exportedAt": now(), "settings": settings,
            "dictionary": self.dictionary()?, "snippets": self.snippets()?, "notes": self.notes()?,
            "history": history, "meetings": self.exported_meetings()?,
        }))
    }
}

/// The files that make up one database.
const PARTS: [&str; 4] = ["", "-wal", "-shm", "-journal"];
const ASIDE: &str = ".damaged-";

fn part(path: &Path, tail: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(tail);
    name.into()
}

/// Moves a database with all its parts, or nothing.
fn move_all(from: &Path, to: &Path) -> std::io::Result<()> {
    for (i, tail) in PARTS.iter().enumerate() {
        match std::fs::rename(part(from, tail), part(to, tail)) {
            Err(e) if i == 0 || e.kind() != std::io::ErrorKind::NotFound => {
                for tail in &PARTS[..i] {
                    let _ = std::fs::rename(part(to, tail), part(from, tail));
                }
                return Err(e);
            }
            _ => {}
        }
    }
    Ok(())
}

fn remove_all(path: &Path) {
    for tail in PARTS {
        let _ = std::fs::remove_file(part(path, tail));
    }
}

/// Early builds took a full disk for damage. They set the good database aside
/// and left an empty file in its place.
fn bring_back(path: &Path) {
    let empty = match std::fs::metadata(path) {
        Ok(m) => m.len() == 0,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    };
    let (Some(folder), Some(name)) = (path.parent(), path.file_name().map(|n| n.to_string_lossy().into_owned())) else {
        return;
    };
    let Some(files) = empty.then(|| std::fs::read_dir(folder).ok()).flatten() else { return };
    let (mut kept, mut logs) = (Vec::new(), Vec::new());
    for file in files.flatten() {
        let theirs = file.file_name().to_string_lossy().into_owned();
        let stamp = |start: String| theirs.strip_prefix(&start)?.parse::<i64>().ok();
        if file.metadata().is_ok_and(|m| m.len() > 0) {
            kept.extend(stamp(format!("{name}{ASIDE}")).map(|t| (t, file.path())));
            logs.extend(stamp(format!("{name}-wal{ASIDE}")).map(|t| (t, file.path())));
        }
    }
    let Some((when, kept)) = kept.into_iter().max() else { return };
    // They gave the log a name of its own, a few milliseconds later.
    if let Some((_, log)) = logs.into_iter().filter(|(t, _)| (when..when + 2_000).contains(t)).min() {
        if let Err(e) = std::fs::rename(log, part(&kept, "-wal")) {
            return log::error!("store: could not bring the file back: {e}");
        }
    }
    remove_all(path);
    match move_all(&kept, path) {
        Ok(()) => log::info!("store: brought back the file that was set aside"),
        Err(e) => log::error!("store: could not bring the file back: {e}"),
    }
}

/// The file itself is bad, as opposed to: it cannot be used right now.
fn is_damage(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
    )
}

/// What a failed check means. A page that the disk did not give is in the
/// report as well, and says nothing about the file.
fn check_failed(report: &str) -> rusqlite::Error {
    use rusqlite::ffi;
    let code = match report.split_once("unable to get the page. error code=") {
        Some((_, code)) => code.trim().parse().unwrap_or(ffi::SQLITE_IOERR),
        None if report.contains("failed to get page") => ffi::SQLITE_IOERR,
        None => ffi::SQLITE_CORRUPT,
    };
    rusqlite::Error::SqliteFailure(ffi::Error::new(code), None)
}

fn is_locked(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

fn duplicate(e: rusqlite::Error, message: &str) -> AppError {
    if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
        AppError::new("duplicate", message)
    } else {
        fail(e)
    }
}

/// The ids and recordings of the entries that match.
fn audio_of(db: &Connection, filter: &str, params: &[&dyn rusqlite::ToSql]) -> rusqlite::Result<Vec<(String, PathBuf)>> {
    let mut stmt = db.prepare(&format!("SELECT id, audio FROM history WHERE audio IS NOT NULL AND {filter}"))?;
    let rows = stmt.query_map(params, |r| Ok((r.get(0)?, r.get::<_, String>(1)?.into())))?;
    rows.collect()
}

/// Deletes entries and returns their recordings, to be removed once the
/// entries are really gone.
fn delete_entries(db: &Connection, filter: &str, params: &[&dyn rusqlite::ToSql]) -> rusqlite::Result<Vec<(String, PathBuf)>> {
    let audio = audio_of(db, filter, params)?;
    db.execute(&format!("DELETE FROM history WHERE {filter}"), params)?;
    Ok(audio)
}

/// Returns true if the file is gone.
fn remove(path: &Path) -> bool {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            log::warn!("store: could not delete a recording: {e}");
            false
        }
        _ => true,
    }
}

/// Deleted text stays readable in the write-ahead log until that is emptied.
fn empty_log(db: &Connection) {
    if let Err(e) = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())) {
        log::warn!("store: could not empty the log: {}", redact(&e));
    }
}

fn deleted(what: &str) -> AppError {
    AppError::new("notFound", format!("This {what} was deleted in the meantime."))
}

fn entry(r: &Row<'_>) -> rusqlite::Result<HistoryEntry> {
    Ok(HistoryEntry {
        id: r.get("id")?,
        created_at: r.get("created_at")?,
        raw: r.get("raw")?,
        text: r.get("text")?,
        app: r.get("app")?,
        category: name_from(r.get("category")?, Category::Other),
        mode: name_from(r.get("mode")?, Mode::Hold),
        duration_ms: r.get("duration_ms")?,
        words: r.get("words")?,
        model_id: r.get("model_id")?,
        polished: r.get("polished")?,
        status: name_from(r.get("status")?, Status::Failed),
        error: r.get("error")?,
        has_audio: r.get::<_, Option<String>>("audio")?.is_some(),
        edits: serde_json::from_str(&r.get::<_, String>("edits")?).unwrap_or_default(),
    })
}

fn escape_like(q: &str) -> String {
    let mut out = String::with_capacity(q.len());
    for c in q.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn clean_field(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn check_field(s: &str, what: &str) -> Result<()> {
    let problem = if s.is_empty() {
        format!("Write a {what} first.")
    } else if !s.chars().any(char::is_alphanumeric) {
        format!("A {what} needs at least one letter or number.")
    } else if s.chars().count() > MAX_FIELD {
        format!("A {what} can have up to {MAX_FIELD} characters.")
    } else {
        return Ok(());
    };
    Err(AppError::new("invalid", problem))
}

fn csv_cells(line: &str) -> Vec<String> {
    let mut cells = vec![String::new()];
    let mut quoted = false;
    let mut chars = line.trim().chars().peekable();
    while let Some(c) = chars.next() {
        let cell = cells.last_mut().expect("never empty");
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted || cell.trim().is_empty() => quoted = !quoted,
            ',' | ';' | '\t' if !quoted => cells.push(String::new()),
            c => cell.push(c),
        }
    }
    if cells.iter().all(|c| c.trim().is_empty()) {
        cells.clear();
    }
    cells
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
