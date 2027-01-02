//! Whole meetings through the real core: the tracks, the files, the cutting,
//! the database and the threads are real. Both sides play a file, and the
//! recogniser writes a word for every quarter of a second in which there is
//! sound, so that what is silent leaves no word.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};
use uttered_core::app::{Core, Options, Paths, Ui};
use uttered_core::desktop::*;
use uttered_core::meeting::{Pen, Pretend};
use uttered_core::model::*;
use uttered_core::session::{Event, Slot};
use uttered_core::writing::{self, WriteError};
use uttered_engine::{
    read_wav, EngineError, ErrorKind, Hints, Recognizer, Transcriber, Transcript, WavSource, Word, SAMPLE_RATE,
};

const S: usize = SAMPLE_RATE as usize;
/// A word for each of these.
const STEP: usize = S / 4;

/// What the pretended model does.
#[derive(Default)]
struct Model {
    /// Milliseconds for each piece.
    slow: AtomicU32,
    /// It fails on every piece.
    fails: AtomicBool,
    /// It fails on the piece that comes as this one, whenever that is tried.
    bad: AtomicU32,
    /// After so many different pieces nothing works any more. 0: never.
    fail_after: AtomicU32,
    /// The sound of each piece so far.
    pieces: Mutex<Vec<u64>>,
    /// It takes the whole program with it, as a fault in the speech library can.
    crashes: AtomicBool,
    /// It cannot be loaded.
    missing: AtomicBool,
    loads: AtomicU32,
    /// Pieces begun.
    begun: AtomicU32,
    /// "Them" and "you" say the same, as with loudspeakers.
    same: AtomicBool,
    /// Said with every piece.
    says: Mutex<String>,
}

struct Writes(Arc<Model>);

impl Recognizer for Writes {
    fn transcribe(&mut self, _: &[f32], _: &Hints) -> Result<Transcript, EngineError> {
        Ok(Transcript::default())
    }

    fn transcribe_timed(&mut self, pcm: &[f32], _: &Hints) -> Result<Vec<Word>, EngineError> {
        let m = &self.0;
        m.begun.fetch_add(1, SeqCst);
        if m.crashes.load(SeqCst) {
            std::process::abort();
        }
        std::thread::sleep(Duration::from_millis(m.slow.load(SeqCst).into()));
        if m.fails.load(SeqCst) {
            return Err(EngineError::new(ErrorKind::ModelFailed, "It broke."));
        }
        let sound = pcm.iter().fold(0u64, |h, s| h.wrapping_mul(31).wrapping_add(s.to_bits().into()));
        let number = {
            let mut all = m.pieces.lock();
            let known = all.iter().position(|p| *p == sound);
            known.unwrap_or_else(|| {
                all.push(sound);
                all.len() - 1
            }) + 1
        };
        let last = m.fail_after.load(SeqCst) as usize;
        if number == m.bad.load(SeqCst) as usize || (last > 0 && m.pieces.lock().len() > last) {
            return Err(EngineError::new(ErrorKind::Internal, "A bad piece."));
        }
        // A twentieth of the loudest.
        let loud = pcm.iter().map(|s| s.abs()).fold(0.0, f32::max) * 0.05;
        // "Them" is recorded with an offset, so the sound itself says who it is.
        let mean = |w: &[f32]| w.iter().sum::<f32>() / w.len() as f32;
        let who = if m.same.load(SeqCst) || mean(pcm) < loud { "mine" } else { "theirs" };
        let said = m.says.lock().clone();
        let words = pcm
            .chunks(STEP)
            .enumerate()
            .filter(|(_, w)| w.iter().any(|s| (s - mean(w)).abs() > loud))
            .map(|(i, _)| {
                let at_ms = (i * STEP * 1000 / S) as u64;
                Word { text: if said.is_empty() { format!("{who}{}", i % 7) } else { said.clone() }, at_ms, end_ms: at_ms + 200 }
            })
            .collect();
        Ok(words)
    }
}

struct NoText;

impl Recognizer for NoText {
    fn transcribe(&mut self, _: &[f32], _: &Hints) -> Result<Transcript, EngineError> {
        Ok(Transcript { text: "hello there".into(), ..Default::default() })
    }
}

#[derive(Default)]
struct Room {
    pasted: Mutex<Vec<String>>,
}

impl Desktop for Room {
    fn watch_keys(&self, _: KeysInUse) {}
    fn front(&self) -> Option<FrontApp> {
        Some(FrontApp { id: "notepad".into(), window: 7, ..Default::default() })
    }
    fn field(&self, _: Duration) -> Option<Field> {
        Some(Field::default())
    }
    fn paste(&self, text: &str, _: PasteOptions) -> Result<(), PasteError> {
        self.pasted.lock().push(text.into());
        Ok(())
    }
    fn press_enter(&self) -> Result<(), PasteError> {
        Ok(())
    }
    fn selection(&self, _: &FrontApp, _: bool) -> Result<String, PasteError> {
        Ok(String::new())
    }
    fn copy(&self, _: &str) -> Result<(), PasteError> {
        Ok(())
    }
}

#[derive(Default)]
struct Seen {
    meetings: Mutex<Vec<MeetingState>>,
    lines: Mutex<Vec<MeetingLines>>,
    levels: AtomicU64,
    loudest: Mutex<MeetingLevel>,
    dictation: Mutex<Vec<SessionState>>,
}

impl Ui for Seen {
    fn session(&self, s: &SessionState) {
        self.dictation.lock().push(s.clone());
    }
    fn level(&self, _: &uttered_engine::Level) {}
    fn history_changed(&self) {}
    fn settings_changed(&self, _: &Settings) {}
    fn shortcut_captured(&self, _: &str) {}
    fn meeting(&self, s: &MeetingState) {
        self.meetings.lock().push(s.clone());
    }
    fn meeting_level(&self, l: &MeetingLevel) {
        self.levels.fetch_add(1, SeqCst);
        let mut top = self.loudest.lock();
        *top = MeetingLevel { you: top.you.max(l.you), them: top.them.max(l.them) };
    }
    fn meeting_lines(&self, l: &MeetingLines) {
        self.lines.lock().push(l.clone());
    }
}

fn now() -> i64 {
    std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as i64
}

/// Speech at these seconds, three seconds each, in a file that long.
fn track(path: &Path, at: &[f64], seconds: f64, offset: f32) {
    let speech = read_wav(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/engine/tests/data/speech.wav")).unwrap();
    let mut pcm = vec![0.0f32; (seconds * S as f64) as usize];
    for at in at {
        let from = (at * S as f64) as usize;
        for (i, s) in speech.iter().enumerate() {
            pcm[from + i] = s * 0.8 + offset;
        }
    }
    let data = pcm.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend(b"RIFF");
    out.extend((data + 36).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1, 0, 1, 0]);
    out.extend((S as u32).to_le_bytes());
    out.extend((S as u32 * 2).to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    for s in pcm {
        out.extend(((s * 32_767.0) as i16).to_le_bytes());
    }
    std::fs::write(path, out).unwrap();
}

/// Where a test has its files. Gone afterwards, if it is the test's own.
struct Home(PathBuf, #[allow(dead_code)] Option<tempfile::TempDir>); // kept until the end, then it deletes the folder

impl Home {
    fn path(&self) -> &Path {
        &self.0
    }
}

fn home() -> Arc<Home> {
    let dir = tempfile::tempdir().unwrap();
    Arc::new(Home(dir.path().into(), Some(dir)))
}

/// One that another process works in too.
fn home_in(path: &Path) -> Arc<Home> {
    Arc::new(Home(path.into(), None))
}

struct Stage {
    core: Arc<Core>,
    room: Arc<Room>,
    seen: Arc<Seen>,
    model: Arc<Model>,
    dir: Arc<Home>,
    /// Of each meeting: how much was recorded when it began to play.
    late: Mutex<HashMap<String, u64>>,
    /// The meeting that started last, or is looked at.
    note: Mutex<String>,
}

/// You speak at 1, 11 and 21 seconds, they at 6, 16 and 26.
const YOU: [f64; 3] = [1.0, 11.0, 21.0];
const THEM: [f64; 3] = [6.0, 16.0, 26.0];
const LONG: f64 = 30.0;

fn stage() -> Stage {
    stage_in(home(), 8.0, &YOU, &THEM, LONG)
}

/// For a meeting that is stopped before the files are over: each side says so many things and
/// then nothing. Otherwise a computer that stalls for a moment, which is seconds of the
/// recording, would hear the next one too.
fn stage_until(times: usize) -> Stage {
    stage_in(home(), 8.0, &YOU[..times], &THEM[..times], LONG)
}

fn stage_at(speed: f64) -> Stage {
    stage_in(home(), speed, &YOU, &THEM, LONG)
}

fn stage_in(dir: Arc<Home>, speed: f64, you: &[f64], them: &[f64], seconds: f64) -> Stage {
    stage_with(dir, speed, (you, them, seconds), |_| {})
}

/// `prepare` changes the model before anything can use it.
fn stage_with(dir: Arc<Home>, speed: f64, tracks: (&[f64], &[f64], f64), prepare: impl FnOnce(&Model)) -> Stage {
    let (you, them, seconds) = tracks;
    uttered_core::keychain::use_memory_only();
    let sound = dir.path().join("sound");
    std::fs::create_dir_all(&sound).unwrap();
    let (a, b) = (sound.join("a.wav"), sound.join("b.wav"));
    track(&a, you, seconds, 0.0);
    track(&b, them, seconds, 0.1);
    let (room, seen, model) = (Arc::<Room>::default(), Arc::<Seen>::default(), Arc::<Model>::default());
    prepare(&model);
    let speech = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/engine/tests/data/speech.wav");
    let options = Options {
        desktop: room.clone(),
        fake_audio: Arc::new(move || Some(Box::new(WavSource::new(&speech, 1.0).unwrap()) as _)),
        keyboard: false,
    };
    let core = Core::start(Paths::in_folder(&dir.path().join("data")), seen.clone(), options).unwrap();
    core.models.preload(Transcriber::new(Box::new(NoText)).unwrap());
    let theirs = model.clone();
    core.models.pretend_second(move || {
        theirs.loads.fetch_add(1, SeqCst);
        assert!(!theirs.missing.load(SeqCst), "the model cannot be loaded");
        Box::new(Writes(theirs.clone()))
    });
    core.pretend_meetings(Some(Pretend { you: a, them: b, speed }));
    core.update_settings(&serde_json::json!({ "sounds": false })).unwrap();
    Stage { core, room, seen, model, dir, late: Mutex::default(), note: Mutex::default() }
}

fn until(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(40);
    while !f() {
        assert!(Instant::now() < end, "never {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Stage {
    fn start(&self) -> String {
        let id = self.core.start_meeting(None).unwrap();
        self.started(&id);
        id
    }

    fn started(&self, id: &str) {
        let MeetingState::Recording { recorded_ms, .. } = self.core.meeting_state() else { panic!("it does not record") };
        self.late.lock().insert(id.into(), recorded_ms);
        *self.note.lock() = id.into();
    }

    /// Waits until the files have played for so long.
    fn record(&self, ms: u64) {
        let ms = ms + self.late.lock().get(&*self.note.lock()).copied().unwrap_or(0);
        until("recorded", || match self.core.meeting_state() {
            MeetingState::Recording { recorded_ms, .. } => recorded_ms >= ms,
            other => panic!("it stopped: {other:?}"),
        });
    }

    fn finish(&self, note: &str) -> Meeting {
        self.core.stop_meeting();
        self.written(note)
    }

    fn written(&self, note: &str) -> Meeting {
        until("written down", || matches!(self.core.get_meeting(note).unwrap().unwrap().status, MeetingStatus::Ready | MeetingStatus::Failed));
        self.core.get_meeting(note).unwrap().unwrap()
    }

    fn lines(&self, note: &str) -> Vec<Line> {
        self.core.get_meeting_lines(note, 0).unwrap()
    }

    fn said(&self, note: &str, side: LineSide) -> Vec<Line> {
        self.lines(note).into_iter().filter(|l| l.side == side).collect()
    }

    fn folder(&self, note: &str) -> PathBuf {
        self.dir.path().join("data/meetings").join(note)
    }

    fn sound(&self, note: &str, side: &str) -> Vec<f32> {
        read_wav(self.folder(note).join(format!("{side}.wav"))).unwrap()
    }

    /// Keeps the sound for so many days.
    fn keep(&self, days: u32) {
        self.core.update_settings(&serde_json::json!({ "meetings": { "keepAudioDays": days } })).unwrap();
    }

    fn notes(&self) -> Vec<Note> {
        self.core.store().unwrap().notes().unwrap()
    }

    /// So that the note stays when its meeting is deleted.
    fn type_into(&self, id: &str) {
        let note = self.notes().into_iter().find(|n| n.id == id).unwrap();
        self.core.store().unwrap().save_note(Note { body: "mine".into(), ..note }).unwrap();
    }

    /// A file for a side that says these things, or nothing.
    fn says_at(&self, name: &str, at: &[f64]) -> PathBuf {
        let file = self.dir.path().join("sound").join(name);
        track(&file, at, 10.0, 0.0);
        file
    }
}

impl Stage {
    /// The files play from the moment the devices are open. In a fast test that
    /// is seconds of the recording later.
    fn late(&self, note: &str) -> u64 {
        // After a new start nobody knows, but you always speak first.
        let first = || self.said(note, LineSide::You).iter().map(|l| l.start_ms).min().unwrap() as u64 - 1_000;
        self.late.lock().get(note).copied().unwrap_or_else(first)
    }

    /// This side speaks at each of these seconds and at no other. Counted from
    /// the first one, because the devices open when the computer finds time. How
    /// exact the times are is tested in the engine; here they are 5 s apart.
    fn check(&self, note: &str, side: LineSide, at: &[f64]) {
        let lines = self.said(note, side);
        let first = lines.iter().map(|l| l.start_ms).min().unwrap_or_else(|| panic!("nothing of {side:?}"));
        let second = |l: &Line| (l.start_ms - first) as f64 / 1000.0 + at[0];
        let is_at = |l: &Line, a: f64| (second(l) - a).abs() < 2.0 && l.end_ms - l.start_ms < 4_500;
        assert!(lines.iter().all(|l| at.iter().any(|a| is_at(l, *a))), "{side:?} at another time than {at:?}: {lines:?}");
        for want in at {
            assert!(lines.iter().any(|l| is_at(l, *want)), "nothing of {side:?} at {want} s: {lines:?}");
        }
    }
}

fn loudest(pcm: &[f32], from_ms: u64, to_ms: u64) -> f32 {
    let at = |ms: u64| (ms as usize * S / 1000).min(pcm.len());
    pcm[at(from_ms)..at(to_ms)].iter().fold(0.0, |a, s| a.max(s.abs()))
}

#[test]
fn both_sides_become_lines_with_their_times() {
    let s = stage();
    let id = s.start();
    assert!(s.notes()[0].title.starts_with("Meeting ") && s.notes()[0].id == id);
    s.record(LONG as u64 * 1000);
    until("live words", || !s.lines(&id).is_empty());
    assert!(matches!(s.core.meeting_state(), MeetingState::Recording { .. }), "they come while it records");
    let m = s.finish(&id);
    assert_eq!((m.status, m.ended, m.error.clone(), m.speakers), (MeetingStatus::Ready, Some(Ended::Stopped), None, false));
    assert!((29_900..45_000).contains(&m.duration_ms), "{}", m.duration_ms);
    let (you, them) = (s.said(&id, LineSide::You), s.said(&id, LineSide::Them));
    assert!(you.iter().all(|l| l.text.contains("ine")) && them.iter().all(|l| l.text.contains("heirs")), "{you:?} {them:?}");
    s.check(&id, LineSide::You, &YOU);
    s.check(&id, LineSide::Them, &THEM);
    assert!(m.missing.is_empty(), "{:?}", m.missing);
    // N26: nobody needs the sound any more.
    assert!(!m.has_audio);
    until("without its sound", || !s.folder(&id).exists());
    until("idle, and told so", || s.seen.meetings.lock().last() == Some(&MeetingState::Idle));
    let kinds: Vec<String> = s.seen.meetings.lock().iter().map(|m| serde_json::to_value(m).unwrap()["kind"].as_str().unwrap().into()).collect();
    let mut order = kinds.clone();
    order.dedup();
    assert_eq!(order, ["starting", "recording", "finishing", "idle"]);
    assert!(s.seen.levels.load(SeqCst) > 10);
    let top = *s.seen.loudest.lock();
    assert!(top.you > 0.2 && top.them > 0.2, "{top:?}");
    // Every line was announced.
    let told = s.seen.lines.lock().iter().map(|l| l.after).min().unwrap();
    assert_eq!(told, 0);
}

/// N14. The password is said between 11 and 14 seconds.
#[test]
fn what_is_dictated_is_neither_heard_nor_kept() {
    // They say nothing after the second time, however late Stop comes.
    let s = stage_in(home(), 2.0, &YOU, &THEM[..2], LONG);
    s.keep(7);
    let id = s.start();
    // Well before your second sentence, also on a computer that stalls.
    s.record(8_000);
    s.core.session().send(Event::Press(Slot::Hold));
    s.record(15_000);
    s.core.session().send(Event::Release(Slot::Hold));
    s.record(25_000);
    let m = s.finish(&id);
    assert_eq!(m.status, MeetingStatus::Ready);
    s.check(&id, LineSide::You, &[1.0, 21.0]);
    s.check(&id, LineSide::Them, &[6.0, 16.0]);
    let (you, late) = (s.sound(&id, "you"), s.late(&id));
    assert!(loudest(&you, 1_000 + late, 4_000 + late) > 0.1 && loudest(&you, 21_000 + late, 24_000 + late) > 0.1, "there is sound in the file");
    assert_eq!(loudest(&you, 10_500 + late, 15_000 + late), 0.0, "the dictation is on the disk");
    let marks = s.said(&id, LineSide::Mark);
    assert_eq!((marks.len(), marks[0].text.as_str()), (1, "dictated"));
    assert!((7_500..10_800).contains(&(marks[0].start_ms - late as i64)), "{marks:?}");
    until("inserted", || !s.room.pasted.lock().is_empty());
    assert!(s.room.pasted.lock()[0].contains("Hello there"), "and the dictation works as always: {:?}", s.room.pasted.lock());
}

/// N15: dictation has the processor for itself.
#[test]
fn no_piece_begins_during_a_dictation() {
    let s = stage();
    s.model.slow.store(120, SeqCst);
    let id = s.start();
    s.record(3_000);
    s.core.session().send(Event::Press(Slot::Hold));
    std::thread::sleep(Duration::from_millis(300));
    let before = s.model.begun.load(SeqCst);
    std::thread::sleep(Duration::from_millis(1_500));
    assert!(matches!(s.core.meeting_state(), MeetingState::Recording { dictating: true, recorded_ms, .. } if recorded_ms > 10_000 + s.late(&id)));
    assert_eq!(s.model.begun.load(SeqCst), before);
    s.core.session().send(Event::Release(Slot::Hold));
    let m = s.finish(&id);
    assert_eq!(m.status, MeetingStatus::Ready);
    assert!(s.model.begun.load(SeqCst) > before);
}

/// N6, with a program that really dies.
#[test]
fn after_a_crash_the_rest_is_written_down() {
    const CHILD: &str = "UTTERED_TEST_CRASH_IN";
    const NAME: &str = "after_a_crash_the_rest_is_written_down";
    if let Some(dir) = std::env::var_os(CHILD) {
        let s = stage_in(home_in(Path::new(&dir)), 2.0, &YOU, &THEM[..2], LONG);
        s.model.slow.store(150, SeqCst);
        let id = s.start();
        s.record(23_500);
        until("two lines", || s.lines(&id).len() >= 2);
        std::process::abort();
    }
    let dir = tempfile::tempdir().unwrap();
    let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", NAME]).env(CHILD, dir.path()).output().unwrap();
    assert!(!out.status.success(), "it should have crashed");

    let before = {
        let (store, _) = uttered_core::store::Store::open(&dir.path().join("data/uttered.db")).unwrap();
        let all = store.meetings().unwrap();
        assert_eq!((all.len(), all[0].status, all[0].ended), (1, MeetingStatus::Recording, None));
        store.meeting_lines(&all[0].note_id, 0).unwrap()
    };
    assert!(!before.is_empty());
    let s = stage_in(home_in(dir.path()), 8.0, &YOU, &THEM, LONG);
    let id = s.core.list_meetings().unwrap()[0].note_id.clone();
    let m = s.written(&id);
    assert_eq!((m.status, m.ended), (MeetingStatus::Ready, Some(Ended::CutOff)));
    // Twice as fast as real time, so this is one second.
    assert!(m.duration_ms as u64 >= 22_500 + s.late(&id) - 1_000, "more than a second is lost: {}", m.duration_ms);
    let now = s.lines(&id);
    assert_eq!(now[..before.len()], before[..], "what was there stays as it was");
    let mut times: Vec<i64> = now.iter().map(|l| l.start_ms).collect();
    times.sort();
    times.dedup();
    assert_eq!(times.len(), now.len(), "nothing is there twice: {now:?}");
    s.check(&id, LineSide::Them, &THEM[..2]);
    s.check(&id, LineSide::You, &YOU[..s.said(&id, LineSide::You).len()]);
    until("without its sound", || !s.folder(&id).exists());
}

/// A disk that fills at once, or a drive that fails: the track ends without
/// handing out what it wrote last, which is still in the file.
#[test]
#[cfg(target_os = "linux")]
fn what_was_written_before_a_write_error_is_written_down() {
    const CHILD: &str = "UTTERED_TEST_WRITE_FAILS";
    const NAME: &str = "what_was_written_before_a_write_error_is_written_down";
    /// No file of the process grows beyond so many seconds of sound. That is
    /// more than the voice detector writes to a temporary file, 2.3 MB.
    const FULL: u64 = 75;
    if std::env::var_os(CHILD).is_some() {
        extern "C" {
            fn signal(signal: i32, handler: usize) -> usize;
            fn setrlimit(resource: i32, limit: *const [u64; 2]) -> i32;
        }
        // "Them" talk without a pause from 70 s on, so nothing of it has been
        // handed out when the disk is full.
        let them = [2.0, 70.0, 73.0, 76.0, 79.0];
        let s = stage_in(home(), 8.0, &[8.0], &them, 100.0);
        let id = s.core.start_meeting(None).unwrap();
        // SAFETY: both only take numbers. SIGXFSZ is ignored, then RLIMIT_FSIZE set.
        unsafe {
            signal(25, 1);
            assert_eq!(setrlimit(1, &[44 + FULL * 32_000, u64::MAX]), 0);
        }
        let m = s.written(&id);
        assert_eq!((m.status, m.ended), (MeetingStatus::Ready, Some(Ended::DiskFull)), "{m:?}");
        let last = s.said(&id, LineSide::Them).iter().map(|l| l.end_ms).max().unwrap();
        assert!(last + 1_500 > m.duration_ms, "recorded to {} ms, written down to {last} ms", m.duration_ms);
        return;
    }
    let me = std::env::current_exe().unwrap();
    let out = std::process::Command::new(me).args(["--exact", NAME]).env(CHILD, "1").output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
}

/// N6 and N27a: nobody knows what is in a file that cannot be opened.
#[test]
fn a_recording_that_cannot_be_opened_is_kept_for_the_next_start() {
    let (s, id) = left_behind_with(&[1.0], &[6.1], 12.0, |folder| {
        // A folder in its place cannot be opened either, whoever asks.
        std::fs::rename(folder.join("you.wav"), folder.join("kept")).unwrap();
        std::fs::remove_file(folder.join("them.wav")).unwrap();
        std::fs::create_dir(folder.join("you.wav")).unwrap();
        // Long ago: what cannot be written down stays for a week, this for longer.
        let db = rusqlite::Connection::open(folder.join("../../uttered.db")).unwrap();
        db.execute("UPDATE meetings SET started_at = started_at - 8*86400000", []).unwrap();
    }, |_| {});
    let m = s.core.get_meeting(&id).unwrap().unwrap();
    assert_eq!((m.status, m.unwritten_from_ms, m.has_audio), (MeetingStatus::Failed, Some(0), true), "{m:?}");
    // Whatever the setting says. A change of it looks at all sound at once.
    s.keep(30);
    s.keep(0);
    let m = s.core.get_meeting(&id).unwrap().unwrap();
    assert!(m.has_audio && m.audio_until.is_some_and(|until| until > now()), "{m:?}");
    assert!(m.error.is_some() && s.folder(&id).join("kept").is_file());
    s.core.shut_down();
    let folder = s.folder(&id);
    std::fs::remove_dir(folder.join("you.wav")).unwrap();
    std::fs::rename(folder.join("kept"), folder.join("you.wav")).unwrap();
    let s = stage_in(s.dir.clone(), 8.0, &YOU, &THEM, LONG);
    assert_eq!(s.written(&id).status, MeetingStatus::Ready);
    assert_eq!(s.lines(&id).len(), 1);
}

/// Trying again keeps the speech model only if there is something to do with it.
#[test]
fn trying_again_in_vain_lets_go_of_the_model() {
    let (s, id) = left_behind_with(&[1.0], &[6.1], 12.0, |folder| {
        std::fs::remove_file(folder.join("you.wav")).unwrap();
        std::fs::create_dir(folder.join("you.wav")).unwrap();
    }, |_| {});
    assert_eq!(s.status(&id), MeetingStatus::Failed);
    s.core.write_meeting(&id).unwrap();
    assert_eq!(s.status(&id), MeetingStatus::Failed);
    assert_ne!(s.core.models.delete("test").map_err(|e| e.code), Err("meetingBusy".into()));
}

/// A crash inside the speech library would otherwise come back at every start.
#[test]
fn two_attempts_that_crash_are_enough() {
    const CHILD: &str = "UTTERED_TEST_CRASHES_IN";
    const NAME: &str = "two_attempts_that_crash_are_enough";
    if let Some(dir) = std::env::var_os(CHILD) {
        let s = stage_with(home_in(Path::new(&dir)), 8.0, (&YOU, &THEM, LONG), |m| m.crashes.store(true, SeqCst));
        until("crashed, or given up", || s.core.list_meetings().unwrap()[0].status == MeetingStatus::Failed);
        std::process::exit(0);
    }
    let (s, id) = left_behind(&[1.0, 11.3], &[6.1], 20.0, |m| m.slow.store(60_000, SeqCst));
    // Before it has done anything, as if the computer had gone off.
    let home = tempfile::tempdir().unwrap();
    copy(&s.dir.path().join("data"), &home.path().join("data"));
    std::fs::remove_file(home.path().join("data/meetings").join(&id).join("tries")).unwrap();
    let run = || {
        let me = std::env::current_exe().unwrap();
        std::process::Command::new(me).args(["--exact", NAME]).env(CHILD, home.path()).output().unwrap()
    };
    for (attempt, comes_back) in [(1, false), (2, false), (3, true), (4, true)] {
        let out = run();
        let said = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.success(), comes_back, "{attempt}: {:?} {said}", out.status);
    }
    // The person may try again, and then it may work.
    let s = stage_in(home_in(home.path()), 8.0, &YOU, &THEM, LONG);
    let m = s.core.get_meeting(&id).unwrap().unwrap();
    assert!(m.status == MeetingStatus::Failed && m.error.unwrap().contains("twice") && m.has_audio);
    s.core.write_meeting(&id).unwrap();
    assert_eq!(s.written(&id).status, MeetingStatus::Ready);
    assert_eq!(s.lines(&id).len(), 3);
}

/// A deletion that the database refuses must not be reported as done.
#[test]
fn a_deletion_that_fails_says_so_and_is_finished_later() {
    let (s, id) = left_behind(&[1.0], &[6.1], 12.0, |_| {});
    s.written(&id);
    s.keep(7);
    let db = rusqlite::Connection::open(s.dir.path().join("data/uttered.db")).unwrap();
    db.execute_batch("CREATE TRIGGER no BEFORE DELETE ON meetings BEGIN SELECT raise(ABORT,'full'); END").unwrap();
    // Usually the sound is long gone, and the next start still has to know.
    assert!(!s.folder(&id).exists());
    assert!(s.core.discard_meeting(&id).is_err());
    assert!(s.folder(&id).join("discard").exists());
    // As a recording that is still there.
    std::fs::create_dir_all(s.folder(&id)).unwrap();
    std::fs::write(s.folder(&id).join("you.wav"), b"sound").unwrap();
    assert!(s.core.discard_meeting(&id).is_err());
    // The next start deletes the meeting, but no note that was written in, so it
    // may not be promised that the note goes.
    let e = s.core.delete_note(&id).unwrap_err();
    assert!(e.message.contains("keeps what you typed"), "{e}");
    assert_eq!(s.lines(&id).len(), 2);
    assert!(!s.folder(&id).join("you.wav").exists() && s.folder(&id).join("discard").exists());
    s.core.shut_down();
    let again = stage_in(s.dir.clone(), 8.0, &YOU, &THEM, LONG);
    assert!(again.folder(&id).join("discard").exists(), "the database still refuses");
    again.core.shut_down();
    db.execute_batch("DROP TRIGGER no").unwrap();
    let again = stage_in(s.dir.clone(), 8.0, &YOU, &THEM, LONG);
    assert!(again.core.get_meeting(&id).unwrap().is_none() && again.notes().is_empty() && !again.folder(&id).exists());
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let to = to.join(e.file_name());
        if e.path().is_dir() {
            copy(&e.path(), &to);
        } else {
            std::fs::copy(e.path(), to).unwrap();
        }
    }
}

/// N26a, the strict half: nothing that was said after that moment is left.
fn check_gone_after(s: &Stage, id: &str, ms: i64) {
    let after: Vec<Line> = s.lines(id).into_iter().filter(|l| l.start_ms >= ms).collect();
    assert!(after.is_empty(), "{after:?}");
    for side in ["you", "them"] {
        assert!(loudest(&s.sound(id, side), ms as u64, u64::MAX / 32_000) == 0.0, "{side} still has sound");
    }
    assert!(s.core.get_meeting(id).unwrap().unwrap().written.is_none());
}

#[test]
fn deleting_from_a_line_to_the_end_leaves_nothing_of_it_anywhere() {
    let s = stage();
    s.keep(7);
    // Slow, so that pieces wait and one is being recognised.
    s.model.slow.store(700, SeqCst);
    let id = s.start();
    s.record(28_000);
    s.core.stop_meeting();
    until("two lines", || s.said(&id, LineSide::You).len() + s.said(&id, LineSide::Them).len() >= 2);
    s.core.save_written(&id, Written { summary: vec!["A secret.".into()], ..Default::default() }).unwrap();
    let first = s.lines(&id).into_iter().find(|l| l.start_ms as u64 > 5_000 + s.late(&id)).unwrap();
    let begun = s.model.begun.load(SeqCst);
    until("another piece under way", || s.model.begun.load(SeqCst) > begun);
    let m = s.core.delete_meeting_lines(&id, first.n, None).unwrap();
    assert_eq!(m.duration_ms, first.start_ms);
    check_gone_after(&s, &id, first.start_ms);
    let m = s.written(&id);
    assert_eq!(m.status, MeetingStatus::Ready);
    std::thread::sleep(Duration::from_millis(900));
    check_gone_after(&s, &id, first.start_ms);
    s.check(&id, LineSide::You, &YOU[..1]);
    assert_eq!(s.seen.lines.lock().last().map(|l| l.after < first.n), Some(true));
}

#[test]
fn deleting_to_the_end_works_while_it_records_and_the_rest_goes_on() {
    let s = stage_at(3.0);
    s.keep(7);
    let id = s.start();
    until("their line", || !s.said(&id, LineSide::Them).is_empty());
    let first = s.said(&id, LineSide::Them).remove(0);
    // In the middle of your second sentence, so that it is still on its way.
    s.record(12_500);
    s.core.delete_meeting_lines(&id, first.n, None).unwrap();
    let MeetingState::Recording { recorded_ms: now, .. } = s.core.meeting_state() else { panic!() };
    s.record(24_500);
    let m = s.finish(&id);
    assert_eq!(m.status, MeetingStatus::Ready);
    let between: Vec<Line> = s.lines(&id).into_iter().filter(|l| l.start_ms >= first.start_ms && (l.start_ms as u64) < 12_000 + s.late(&id)).collect();
    assert!(between.is_empty(), "{between:?}");
    for side in ["you", "them"] {
        assert_eq!(loudest(&s.sound(&id, side), first.start_ms as u64, 12_400 + s.late(&id)), 0.0, "{side}");
    }
    assert!(now >= 12_000 + s.late(&id));
    // What came later is there. The end of your second sentence came after it too.
    let you = s.said(&id, LineSide::You);
    let near = |l: &Line, ms: i64| (l.start_ms - ms).abs() < 2_500;
    assert!(you.iter().any(|l| near(l, you[0].start_ms + 20_000)), "{you:?}");
    assert!(s.said(&id, LineSide::Them).iter().any(|l| near(l, first.start_ms + 10_000)), "{:?}", s.lines(&id));
}

#[test]
fn deleting_one_line_silences_its_sound_and_no_other() {
    let s = stage_until(2);
    s.keep(7);
    let id = s.start();
    s.record(20_000);
    s.finish(&id);
    let [line, other] = &s.said(&id, LineSide::Them)[..] else { panic!("{:?}", s.lines(&id)) };
    let own = s.said(&id, LineSide::You).remove(0);
    s.core.delete_meeting_lines(&id, line.n, Some(line.n)).unwrap();
    assert!(s.lines(&id).iter().all(|l| l.n != line.n));
    let them = s.sound(&id, "them");
    assert_eq!(loudest(&them, line.start_ms as u64, line.end_ms as u64), 0.0);
    assert!(loudest(&them, other.start_ms as u64, other.end_ms as u64) > 0.1);
    assert!(loudest(&s.sound(&id, "you"), own.start_ms as u64, own.end_ms as u64) > 0.1);
}

#[test]
fn a_model_that_fails_costs_no_sound_and_can_be_tried_again() {
    let s = stage_until(2);
    s.model.fails.store(true, SeqCst);
    let id = s.start();
    s.record(15_000);
    let m = s.finish(&id);
    assert_eq!(m.status, MeetingStatus::Failed);
    assert!(m.error.is_some() && m.has_audio && s.folder(&id).join("them.wav").is_file());
    const DAY: i64 = 86_400_000;
    let ended = m.started_at + m.duration_ms;
    assert_eq!((m.unwritten_from_ms, m.audio_until), (Some(0), Some(ended + 7 * DAY)));
    assert_eq!(m.auto_title, s.notes()[0].title, "so the note would go with the meeting");
    s.keep(30);
    assert_eq!(s.core.get_meeting(&id).unwrap().unwrap().audio_until, Some(ended + 30 * DAY), "not sooner than what is not needed");
    assert!(m.missing.is_empty(), "nothing is given up yet: {:?}", m.missing);
    // A day later it is still there, and trying again works.
    s.keep(7);
    s.keep(0);
    assert!(s.core.get_meeting(&id).unwrap().unwrap().has_audio);
    s.model.fails.store(false, SeqCst);
    s.core.write_meeting(&id).unwrap();
    let m = s.written(&id);
    assert_eq!((m.status, m.error.clone(), m.has_audio), (MeetingStatus::Ready, None, false));
    s.check(&id, LineSide::You, &YOU[..2]);
}

/// N15: then it is written down after Stop, also if Stop comes while the model is
/// still being tried.
#[test]
fn a_model_that_cannot_be_loaded_does_not_stop_the_recording() {
    let s = stage_until(1);
    s.model.missing.store(true, SeqCst);
    let id = s.start();
    s.record(9_000);
    until("tried", || s.model.loads.load(SeqCst) >= 1);
    s.core.stop_meeting();
    until("given up", || s.model.loads.load(SeqCst) >= 3);
    s.model.missing.store(false, SeqCst);
    let m = s.written(&id);
    assert_eq!(m.status, MeetingStatus::Ready, "after the end it is tried again");
    s.check(&id, LineSide::You, &YOU[..1]);
}

/// A recording that an earlier run left behind. Everything about it is exact,
/// while live tracks open when the computer finds time.
fn left_behind(you: &[f64], them: &[f64], seconds: f64, model: impl FnOnce(&Model)) -> (Stage, String) {
    left_behind_with(you, them, seconds, |_| {}, model)
}

fn left_behind_with(you: &[f64], them: &[f64], seconds: f64, change: impl FnOnce(&Path), model: impl FnOnce(&Model)) -> (Stage, String) {
    let dir = home();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let id = {
        let (store, _) = uttered_core::store::Store::open(&data.join("uttered.db")).unwrap();
        store.create_meeting(None, now()).unwrap()
    };
    let folder = data.join("meetings").join(&id);
    std::fs::create_dir_all(&folder).unwrap();
    track(&folder.join("you.wav"), you, seconds, 0.0);
    track(&folder.join("them.wav"), them, seconds, 0.1);
    change(&folder);
    let s = stage_with(dir, 8.0, (&YOU, &THEM, LONG), model);
    (s, id)
}

/// One slow or broken part must never lose the others, wherever it is.
#[test]
fn one_bad_piece_loses_only_itself() {
    // The sound is cut every 32 ms. No two of these begin at the same place in
    // such a window, or they would be the same sound and both be bad.
    let (you, them) = ([1.0, 11.3, 21.6], [6.1, 16.6]);
    for (bad, side, at) in [(3, Side::You, 11_300), (4, Side::Them, 16_600), (5, Side::You, 21_600)] {
        let (s, id) = left_behind(&you, &them, LONG, |m| m.bad.store(bad, SeqCst));
        let m = s.written(&id);
        assert_eq!((m.status, m.missing.len()), (MeetingStatus::Ready, 1), "{bad}: {m:?}");
        let gap = m.missing[0];
        assert!(gap.unwritten && gap.side == side && (gap.from_ms - at).abs() < 1_500 && gap.to_ms > at + 2_000, "{bad}: {gap:?}");
        assert_eq!(s.lines(&id).len(), 4, "{bad}: {:?}", s.lines(&id));
    }
}

/// The same when it is the only one that an earlier attempt left over.
#[test]
fn a_bad_piece_at_the_end_does_not_fail_every_attempt() {
    let (s, id) = left_behind(&[1.0, 11.3], &[6.1], 20.0, |m| {
        m.bad.store(3, SeqCst);
        m.fail_after.store(2, SeqCst);
    });
    assert_eq!(s.written(&id).status, MeetingStatus::Failed, "now it is the model");
    assert_eq!(s.lines(&id).len(), 2);
    s.model.fail_after.store(0, SeqCst);
    s.core.write_meeting(&id).unwrap();
    let m = s.written(&id);
    assert_eq!((m.status, m.missing.len(), m.has_audio), (MeetingStatus::Ready, 1, false), "{m:?}");
}

/// N1.
#[test]
fn a_second_meeting_starts_while_the_first_is_being_finished() {
    let s = stage();
    s.model.slow.store(400, SeqCst);
    let first = s.start();
    assert_eq!(s.core.start_meeting(None).unwrap_err().code, "meetingBusy");
    s.record(28_000);
    s.core.stop_meeting();
    until("closed", || matches!(s.core.meeting_state(), MeetingState::Finishing { .. }));
    let end = Instant::now() + Duration::from_secs(5);
    let second = loop {
        match s.core.start_meeting(None) {
            Ok(id) => {
                s.started(&id);
                break id;
            }
            Err(e) => assert!(e.code == "meetingBusy" && Instant::now() < end, "{e}"),
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_ne!(s.core.get_meeting(&first).unwrap().unwrap().status, MeetingStatus::Ready, "too early for this test");
    s.record(9_000);
    s.core.stop_meeting();
    let (a, b) = (s.written(&first), s.written(&second));
    assert_eq!((a.status, b.status), (MeetingStatus::Ready, MeetingStatus::Ready));
    s.check(&first, LineSide::Them, &THEM);
    s.check(&first, LineSide::You, &YOU);
    // A busy computer presses Stop late, and then there is more of it.
    s.check(&second, LineSide::You, &YOU[..s.said(&second, LineSide::You).len()]);
}

/// What is being recognised when a meeting is deleted belongs to nothing, also
/// when the next recording into the same note has begun by then.
#[test]
fn nothing_of_a_deleted_recording_turns_up_in_the_next_one() {
    let s = stage_until(1);
    s.model.slow.store(1_500, SeqCst);
    let id = s.start();
    s.type_into(&id);
    until("one is being recognised", || s.model.begun.load(SeqCst) > 0);
    s.core.discard_meeting(&id).unwrap();
    // Nobody says anything in the second one.
    let silent = s.says_at("silent.wav", &[]);
    s.core.pretend_meetings(Some(Pretend { you: silent.clone(), them: silent, speed: 8.0 }));
    s.core.start_meeting(Some(&id)).unwrap();
    s.started(&id);
    std::thread::sleep(Duration::from_millis(2_000));
    s.finish(&id);
    assert_eq!(s.lines(&id), []);
}

/// Here a piece that was put aside, which the next one would list as its own.
#[test]
fn the_next_recording_into_a_note_knows_nothing_of_the_one_before() {
    let (s, id) = left_behind(&[1.0], &[6.1], 12.0, |m| {
        m.bad.store(1, SeqCst);
        m.slow.store(1_000, SeqCst);
    });
    s.type_into(&id);
    until("the next one is being recognised", || s.model.begun.load(SeqCst) >= 4);
    s.core.discard_meeting(&id).unwrap();
    s.model.bad.store(0, SeqCst);
    s.core.start_meeting(Some(&id)).unwrap();
    s.started(&id);
    s.record(9_000);
    let m = s.finish(&id);
    assert_eq!((m.status, m.missing.as_slice()), (MeetingStatus::Ready, &[][..]), "{m:?}");
}

#[test]
fn a_meeting_deleted_while_it_is_completed_leaves_the_next_one_alone() {
    // The last piece is bad, so another is tried to see whether the model still works.
    let (s, id) = left_behind(&[1.0, 11.3], &[6.1], 20.0, |m| {
        m.bad.store(3, SeqCst);
        m.slow.store(300, SeqCst);
    });
    s.type_into(&id);
    until("the last try of the bad one", || s.model.begun.load(SeqCst) == 5);
    s.model.slow.store(1_500, SeqCst);
    until("another is tried", || s.model.begun.load(SeqCst) == 6);
    s.core.discard_meeting(&id).unwrap();
    s.model.bad.store(0, SeqCst);
    s.core.start_meeting(Some(&id)).unwrap();
    s.started(&id);
    std::thread::sleep(Duration::from_millis(2_500));
    assert_eq!(s.status(&id), MeetingStatus::Recording);
    assert!(s.folder(&id).join("you.wav").is_file(), "its sound is gone while it records");
    s.model.slow.store(0, SeqCst);
    s.record(9_000);
    assert_eq!(s.finish(&id).status, MeetingStatus::Ready);
    assert!(!s.lines(&id).is_empty());
}

/// A read can fail for a moment, just when a recording is to be cut.
#[test]
fn a_database_that_cannot_be_read_for_a_moment_does_not_stop_the_writing_down() {
    let (s, id) = left_behind(&[1.0], &[6.1], 12.0, |m| m.fails.store(true, SeqCst));
    assert_eq!(s.written(&id).status, MeetingStatus::Failed);
    s.model.fails.store(false, SeqCst);
    // A recording with one sentence keeps the words thread busy.
    s.model.slow.store(1_500, SeqCst);
    let begun = s.model.begun.load(SeqCst);
    s.core.pretend_meetings(Some(Pretend { you: s.says_at("one.wav", &[1.0]), them: s.says_at("silent.wav", &[]), speed: 8.0 }));
    let other = s.start();
    until("busy", || s.model.begun.load(SeqCst) > begun);
    s.core.write_meeting(&id).unwrap();
    // A column under another name: no meeting can be read.
    let db = rusqlite::Connection::open(s.dir.path().join("data/uttered.db")).unwrap();
    db.execute_batch("ALTER TABLE meetings RENAME COLUMN started_at TO hidden").unwrap();
    s.model.slow.store(0, SeqCst);
    // The other recording's line is saved, and then this one is cut.
    until("its line", || !s.lines(&other).is_empty());
    std::thread::sleep(Duration::from_millis(500));
    db.execute_batch("ALTER TABLE meetings RENAME COLUMN hidden TO started_at").unwrap();
    assert_eq!(s.written(&id).status, MeetingStatus::Ready);
    s.finish(&other);
}

/// N27 and N27a.
#[test]
fn deleting_the_note_of_a_running_meeting_stops_it_and_leaves_nothing() {
    let s = stage();
    let id = s.start();
    s.record(7_000);
    assert!(s.folder(&id).join("you.wav").is_file());
    assert!(s.core.delete_note(&id).unwrap().is_empty());
    assert!(!s.folder(&id).exists());
    assert!(s.core.get_meeting(&id).unwrap().is_none() && s.lines(&id).is_empty());
    until("idle", || s.core.meeting_state() == MeetingState::Idle);
    std::thread::sleep(Duration::from_millis(300));
    assert!(s.lines(&id).is_empty() && s.core.list_meetings().unwrap().is_empty());
    let again = s.start();
    s.record(2_000);
    s.core.discard_meeting(&again).unwrap();
    assert!(s.notes().is_empty() && !s.folder(&again).exists());
}

#[test]
fn discarding_keeps_a_note_with_something_in_it() {
    let s = stage();
    let id = s.start();
    let note = Note { body: "Ask for the price".into(), ..s.notes().remove(0) };
    s.core.store().unwrap().save_note(note).unwrap();
    s.record(2_000);
    s.core.discard_meeting(&id).unwrap();
    assert_eq!(s.notes()[0].body, "Ask for the price");
    assert!(s.core.get_meeting(&id).unwrap().is_none() && !s.folder(&id).exists());
    // And it can have a meeting again.
    assert_eq!(s.core.start_meeting(Some(&id)).unwrap(), id);
    s.started(&id);
    s.record(1_000);
    s.finish(&id);
}

/// The person deleted it, and then the computer went off.
#[test]
fn a_deletion_that_was_cut_off_is_finished_at_the_next_start() {
    let dir = home();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let ids = {
        let (store, _) = uttered_core::store::Store::open(&data.join("uttered.db")).unwrap();
        [(); 2].map(|()| store.create_meeting(None, now()).unwrap())
    };
    for id in &ids {
        let folder = data.join("meetings").join(id);
        std::fs::create_dir_all(&folder).unwrap();
        track(&folder.join("you.wav"), &[1.0], 5.0, 0.0);
    }
    for mark in ["delete", "discard"] {
        std::fs::write(data.join("meetings").join(&ids[0]).join(mark), b"").unwrap();
    }
    let s = stage_in(dir, 8.0, &YOU, &THEM, LONG);
    assert!(s.core.get_meeting(&ids[0]).unwrap().is_none() && !s.folder(&ids[0]).exists());
    assert_eq!(s.written(&ids[1]).status, MeetingStatus::Ready, "the other one is as good as ever");
    assert_eq!(s.notes().len(), 1);
}

/// N27a.
#[test]
fn the_model_in_use_can_be_neither_changed_nor_deleted() {
    let s = stage();
    let choose = |id: &str| s.core.update_settings(&serde_json::json!({ "modelId": id }));
    // Which one a first start chooses depends on the processor.
    for (mine, other) in [("parakeet-v2", "parakeet-small"), ("parakeet-small", "parakeet-v2")] {
        until("free to choose", || choose(mine).is_ok());
        let id = s.start();
        assert_eq!(choose(other).unwrap_err().code, "meetingBusy");
        assert_eq!(s.core.settings().model_id, mine);
        assert_eq!(s.core.models.delete("test").unwrap_err().code, "meetingBusy");
        choose(mine).expect("nothing changes");
        s.core.update_settings(&serde_json::json!({ "theme": "dark" })).unwrap();
        s.record(3_000);
        s.finish(&id);
        until("let go", || choose(other).is_ok());
        until("idle", || s.core.meeting_state() == MeetingState::Idle);
    }
}

/// N27a: a clean end of the program, and the next start.
#[test]
fn closing_uttered_keeps_the_recording_for_the_next_start() {
    let s = stage_until(2);
    s.model.slow.store(300, SeqCst);
    let id = s.start();
    s.record(20_000);
    let began = Instant::now();
    s.core.shut_down();
    assert!(began.elapsed() < Duration::from_secs(3), "{:?}", began.elapsed());
    let m = s.core.get_meeting(&id).unwrap().unwrap();
    assert_eq!((m.status, m.ended), (MeetingStatus::Transcribing, Some(Ended::CutOff)));
    let s = stage_in(s.dir.clone(), 8.0, &YOU, &THEM, LONG);
    let m = s.written(&id);
    assert_eq!((m.status, m.ended), (MeetingStatus::Ready, Some(Ended::CutOff)));
    s.check(&id, LineSide::You, &YOU[..2]);
    s.check(&id, LineSide::Them, &THEM[..2]);
}

/// N18 and N19: the microphone hears the loudspeakers. From files that were
/// left behind, because two devices never open at exactly the same moment.
#[test]
fn echoes_are_hidden_once_they_are_proven_and_then_all_of_them() {
    // At 26 seconds only you say something.
    let them = [1.0, 6.0, 11.0, 16.0, 21.0];
    let (s, id) = left_behind(&[1.1, 6.1, 11.1, 16.1, 21.1, 26.0], &them, LONG, |m| m.same.store(true, SeqCst));
    let m = s.written(&id);
    assert_eq!((m.status, m.speakers, m.ended), (MeetingStatus::Ready, true, Some(Ended::CutOff)));
    let you = s.said(&id, LineSide::You);
    let echo = |l: &Line| (l.echo, l.start_ms < 25_000);
    assert!(you.len() == 6 && you.iter().all(|l| echo(l).0 == echo(l).1), "{you:?}");
    assert!(s.said(&id, LineSide::Them).iter().all(|l| !l.echo));
    assert!(s.seen.lines.lock().iter().filter(|l| l.after == 0).count() >= 2, "the windows read all lines again");
    let text = s.core.meeting_markdown(&id, MeetingPart::Transcript).unwrap();
    assert_eq!((text.matches("**Them**").count(), text.matches("**You**").count()), (5, 1), "{text}");
}

/// N18: without it the echoes would show, and deleting their lines would leave them.
#[test]
fn proven_loudspeakers_are_saved_once_the_database_can() {
    let at = [1.0, 6.0, 11.0, 16.0, 21.0];
    let (s, id) = left_behind_with(&at.map(|a| a + 0.1), &at, LONG, |folder| {
        let db = rusqlite::Connection::open(folder.join("../../uttered.db")).unwrap();
        db.execute_batch("CREATE TRIGGER no BEFORE UPDATE ON meetings WHEN new.speakers AND NOT old.speakers BEGIN SELECT raise(ABORT,'full'); END").unwrap();
    }, |m| m.same.store(true, SeqCst));
    // The third line of each proves it.
    until("proven", || s.model.begun.load(SeqCst) >= 6);
    std::thread::sleep(Duration::from_millis(500));
    let db = rusqlite::Connection::open(s.dir.path().join("data/uttered.db")).unwrap();
    db.busy_timeout(Duration::from_secs(5)).unwrap();
    db.execute_batch("DROP TRIGGER no").unwrap();
    assert!(s.written(&id).speakers);
    assert!(s.said(&id, LineSide::You).iter().all(|l| l.echo), "{:?}", s.lines(&id));
}

/// N26a with loudspeakers: what they said is in your recording too, and may be
/// recognised there after their line was deleted.
#[test]
fn a_deleted_line_does_not_come_back_as_its_echo() {
    let at = [1.0, 6.0, 11.0, 16.0, 21.0];
    let heard = at.map(|a| a + 0.1);
    let (s, id) = left_behind(&heard, &at, LONG, |m| {
        m.same.store(true, SeqCst);
        m.slow.store(700, SeqCst);
    });
    s.keep(7);
    let theirs = |ms: i64| s.said(&id, LineSide::Them).into_iter().find(|l| (l.start_ms - ms).abs() < 1_000);
    // Before its echo is written down, and one whose echo is there already.
    for ms in [16_000, 6_000] {
        until("their line", || theirs(ms).is_some());
        let line = theirs(ms).unwrap();
        s.core.delete_meeting_lines(&id, line.n, Some(line.n)).unwrap();
    }
    assert!(s.written(&id).speakers);
    let left: Vec<i64> = s.lines(&id).iter().map(|l| (l.start_ms + 500) / 1_000).collect();
    assert!(left.iter().all(|second| [1, 11, 21].contains(second)) && left.len() == 6, "{:?}", s.lines(&id));
    for side in ["you", "them"] {
        let sound = s.sound(&id, side);
        for gone in [6_100, 16_100] {
            assert_eq!(loudest(&sound, gone, gone + 2_500), 0.0, "{side} {gone}");
        }
        assert!(loudest(&sound, 11_000, 14_000) > 0.1, "{side}");
    }
}

/// N10 and N20.
#[test]
fn a_pause_is_not_recorded_and_the_dictionary_applies() {
    let s = stage();
    let word = |w: &str, h: &str| DictionaryEntry { id: "".into(), word: w.into(), sounds_like: vec![h.into()], starred: false, source: Source::Manual, created_at: 0 };
    s.core.store().unwrap().save_dictionary(word("Zoë", "zoey")).unwrap();
    *s.model.says.lock() = "um I think zoey will send it".into();
    let id = s.start();
    s.record(5_000);
    s.core.pause_meeting();
    until("paused", || matches!(s.core.meeting_state(), MeetingState::Recording { paused: true, .. }));
    let recorded = || match s.core.meeting_state() {
        MeetingState::Recording { recorded_ms, .. } => recorded_ms,
        other => panic!("{other:?}"),
    };
    // The tracks stop a moment after it says so. Then the clock stands still.
    std::thread::sleep(Duration::from_millis(500));
    let paused_at = recorded();
    std::thread::sleep(Duration::from_millis(1_000));
    assert_eq!(recorded(), paused_at);
    s.core.resume_meeting();
    s.record(8_500);
    assert_eq!(s.core.extend_meeting(), Ok(()));
    assert_eq!(s.core.extend_meeting().unwrap_err().code, "invalid");
    let m = s.finish(&id);
    // The 12 s of the pause are not in it, even if Stop came late.
    assert!((m.duration_ms as u64) < paused_at + 11_000, "{}", m.duration_ms);
    let lines = s.lines(&id);
    assert!(lines.iter().any(|l| l.side == LineSide::Mark && l.text == "paused"));
    let text = &lines.iter().find(|l| l.side == LineSide::You).unwrap().text;
    assert!(text.contains("Zoë") && !text.to_lowercase().contains("um") && !text.contains("zoey"), "{text}");
}

/// Here is no microphone, and no computer sound outside Windows.
#[test]
fn a_meeting_that_cannot_start_says_why_and_leaves_nothing() {
    let s = stage();
    s.core.pretend_meetings(None);
    let e = s.core.start_meeting(None).unwrap_err();
    assert!(["micMissing", "micBlocked", "micLost", "meetingNoSound", "internal"].contains(&e.code.as_str()), "{e}");
    assert!(s.notes().is_empty() && s.core.list_meetings().unwrap().is_empty());
    assert_eq!(std::fs::read_dir(s.dir.path().join("data/meetings")).unwrap().count(), 0);
    until("idle", || s.core.meeting_state() == MeetingState::Idle);
    // A note that was there stays as it was.
    let note = s.core.store().unwrap().save_note(Note { id: "".into(), title: "".into(), body: "".into(), updated_at: 0, pinned: false }).unwrap().remove(0);
    s.core.start_meeting(Some(&note.id)).unwrap_err();
    assert_eq!(s.notes().len(), 1, "it was there before, so it stays, empty as it is");
    assert!(s.core.get_meeting(&note.id).unwrap().is_none());
}

/// N26: how long sound is kept.
#[test]
fn old_sound_is_deleted_and_what_it_held_is_listed_as_missing() {
    let s = stage();
    s.keep(7);
    let good = s.start();
    s.record(3_000);
    assert!(s.finish(&good).has_audio);
    s.model.fails.store(true, SeqCst);
    until("idle", || s.core.meeting_state() == MeetingState::Idle);
    let bad = s.start();
    s.record(9_000);
    assert_eq!(s.finish(&bad).status, MeetingStatus::Failed);
    until("idle", || s.core.meeting_state() == MeetingState::Idle);
    s.keep(0);
    assert!(!s.core.get_meeting(&good).unwrap().unwrap().has_audio && !s.folder(&good).exists());
    assert!(s.core.get_meeting(&bad).unwrap().unwrap().has_audio, "seven days for what could not be written down");
    let db = rusqlite::Connection::open(s.dir.path().join("data/uttered.db")).unwrap();
    db.execute("UPDATE meetings SET started_at = started_at - 8*86400000", []).unwrap();
    s.keep(7);
    let m = s.core.get_meeting(&bad).unwrap().unwrap();
    assert_eq!((m.status, m.has_audio, m.missing.len()), (MeetingStatus::Ready, false, 2), "{m:?}");
    assert!(m.missing.iter().all(|gap| gap.unwritten), "it was recorded: {m:?}");
    assert_eq!((m.unwritten_from_ms, m.audio_until), (None, None));
    assert!(!s.folder(&bad).exists());
}

/// The settings were lost, and the default is to delete sound at once.
#[test]
fn sound_that_was_to_be_kept_survives_damaged_settings() {
    let s = stage();
    s.keep(30);
    let id = s.start();
    s.record(3_000);
    assert!(s.finish(&id).has_audio);
    s.core.shut_down();
    std::fs::write(s.dir.path().join("data/settings.json"), b"{\"theme\":").unwrap();
    let s = stage_in(s.dir.clone(), 8.0, &YOU, &THEM, LONG);
    let new = s.start();
    s.record(3_000);
    s.finish(&new);
    s.core.update_settings(&serde_json::json!({ "theme": "dark" })).unwrap();
    for id in [&id, &new] {
        let m = s.core.get_meeting(id).unwrap().unwrap();
        assert!(m.has_audio && m.audio_until.is_none() && s.folder(id).join("you.wav").is_file(), "{m:?}");
    }
    until("told", || s.seen.dictation.lock().iter().any(|d| matches!(d, SessionState::Notice(n) if n.message.contains("sound of your meetings") && n.action == Some(NoticeAction::OpenMeetings))));
    // The same value as the default is a choice like any other.
    until("idle", || s.core.meeting_state() == MeetingState::Idle);
    s.keep(0);
    for id in [&id, &new] {
        assert!(!s.core.get_meeting(id).unwrap().unwrap().has_audio && !s.folder(id).exists());
    }
}

/// The settings page says "now".
#[test]
fn a_shorter_time_deletes_older_sound_at_once() {
    let s = stage();
    s.keep(30);
    let [old, new] = [(); 2].map(|()| {
        let id = s.start();
        s.record(2_000);
        assert!(s.finish(&id).has_audio);
        until("idle", || s.core.meeting_state() == MeetingState::Idle);
        id
    });
    let db = rusqlite::Connection::open(s.dir.path().join("data/uttered.db")).unwrap();
    for (id, days) in [(&old, 8), (&new, 6)] {
        db.execute("UPDATE meetings SET started_at = started_at - ?2*86400000 WHERE note_id=?1", rusqlite::params![id, days]).unwrap();
    }
    s.keep(7);
    let has = |id: &str| (s.core.get_meeting(id).unwrap().unwrap().has_audio, s.folder(id).exists());
    assert_eq!((has(&old), has(&new)), ((false, false), (true, true)));
    s.keep(30);
    assert_eq!(has(&new), (true, true));
}

/// A writing model that needs a number of steps, and writes what it was given.
#[derive(Default)]
struct Desk {
    /// 10 ms each.
    steps: AtomicU32,
    done: AtomicU32,
    fails: AtomicBool,
    /// What it was given, each time.
    given: Mutex<Vec<Vec<writing::Line>>>,
}

struct Notes {
    desk: Arc<Desk>,
    lines: Vec<writing::Line>,
    paused: AtomicBool,
    cancelled: AtomicBool,
    heard: Mutex<Box<dyn Fn(f32) + Send>>,
}

impl Pen for Notes {
    fn pause(&self) {
        self.paused.store(true, SeqCst);
    }
    fn resume(&self) {
        self.paused.store(false, SeqCst);
    }
    fn cancel(&self) {
        self.cancelled.store(true, SeqCst);
    }
    fn wait(&self) -> Result<writing::Written, WriteError> {
        let all = self.desk.steps.load(SeqCst);
        let mut step = 0;
        while step < all {
            if self.cancelled.load(SeqCst) {
                return Err(WriteError { cancelled: true, message: "Cancelled.".into() });
            }
            if !self.paused.load(SeqCst) {
                step += 1;
                self.desk.done.fetch_add(1, SeqCst);
                (self.heard.lock())(step as f32 / all as f32);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if self.desk.fails.load(SeqCst) {
            return Err(WriteError { cancelled: false, message: "Too little memory.".into() });
        }
        let text = self.lines.iter().map(|l| l.text.clone()).collect::<Vec<_>>().join(" ");
        let item = writing::Item { text: "Do it.".into(), owner: Some("You".into()), due: None, from: vec![self.lines[0].n] };
        Ok(writing::Written { summary: vec![text], actions: vec![item], ..Default::default() })
    }
}

impl Stage {
    fn writes(&self, steps: u32) -> Arc<Desk> {
        let desk = Arc::new(Desk { steps: AtomicU32::new(steps), ..Default::default() });
        let theirs = desk.clone();
        self.core.pretend_writer(Arc::new(move |lines, heard| {
            theirs.given.lock().push(lines.to_vec());
            Arc::new(Notes {
                desk: theirs.clone(),
                lines: lines.to_vec(),
                paused: AtomicBool::default(),
                cancelled: AtomicBool::default(),
                heard: Mutex::new(heard),
            }) as Arc<dyn Pen>
        }));
        desk
    }

    fn status(&self, note: &str) -> MeetingStatus {
        self.core.get_meeting(note).unwrap().unwrap().status
    }

    /// A short meeting with a line of each side, which is being written about.
    fn short(&self) -> String {
        let id = self.start();
        self.record(10_000);
        self.core.stop_meeting();
        until("writing", || self.status(&id) == MeetingStatus::Writing);
        id
    }
}

/// N24.
#[test]
fn notes_are_written_from_the_lines_and_wait_for_dictation() {
    let s = stage();
    let desk = s.writes(60);
    let id = s.short();
    until("half way", || s.core.get_meeting(&id).unwrap().unwrap().progress.is_some_and(|p| p > 0.3));
    s.core.session().send(Event::Press(Slot::Hold));
    std::thread::sleep(Duration::from_millis(300));
    let before = desk.done.load(SeqCst);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(desk.done.load(SeqCst), before, "it stands still");
    s.core.session().send(Event::Release(Slot::Hold));
    let m = s.written(&id);
    let w = m.written.unwrap();
    assert_eq!((m.status, m.written_by.as_deref(), m.edited), (MeetingStatus::Ready, Some("test"), false));
    assert!(w.summary[0].contains("ine1") && w.summary[0].contains("heirs1"), "{w:?}");
    assert_eq!((w.actions[0].owner.as_deref(), w.actions[0].from.as_slice()), (Some("You"), &[desk.given.lock()[0][0].n][..]));
    assert!(s.core.list_meetings().unwrap()[0].written.is_none(), "the list does not carry it");
}

#[test]
fn a_new_recording_goes_before_writing() {
    let s = stage();
    let desk = s.writes(200);
    let first = s.short();
    desk.steps.store(20, SeqCst);
    let second = s.start();
    until("back in the queue", || s.status(&first) == MeetingStatus::Waiting);
    let before = desk.done.load(SeqCst);
    s.record(9_000);
    assert_eq!((desk.done.load(SeqCst), s.status(&first)), (before, MeetingStatus::Waiting));
    s.core.stop_meeting();
    for id in [&first, &second] {
        until("written", || s.core.get_meeting(id).unwrap().unwrap().written.is_some());
    }
}

/// N23.
#[test]
fn a_failed_attempt_keeps_the_last_good_notes() {
    let s = stage();
    let desk = s.writes(1);
    let id = s.start();
    s.record(10_000);
    let good = s.finish(&id).written;
    assert!(good.is_some());
    desk.fails.store(true, SeqCst);
    s.core.write_meeting(&id).unwrap();
    until("failed", || s.status(&id) == MeetingStatus::Failed);
    let m = s.core.get_meeting(&id).unwrap().unwrap();
    assert_eq!((m.written.clone(), m.error.as_deref()), (good.clone(), Some("Too little memory.")));
    assert_eq!(m.unwritten_from_ms, None, "only the summary failed");
    // Trying again means writing, for the words are all there.
    desk.fails.store(false, SeqCst);
    desk.steps.store(500, SeqCst);
    s.core.write_meeting(&id).unwrap();
    until("writing", || s.status(&id) == MeetingStatus::Writing);
    s.core.cancel_writing(&id).unwrap();
    until("stopped", || s.status(&id) == MeetingStatus::Ready);
    let m = s.core.get_meeting(&id).unwrap().unwrap();
    assert_eq!((m.written, m.error), (good, None));
    // Deleting a line takes the summary, and it is written again, also after an
    // attempt that failed (N26a).
    desk.fails.store(true, SeqCst);
    desk.steps.store(1, SeqCst);
    s.core.write_meeting(&id).unwrap();
    until("failed again", || s.status(&id) == MeetingStatus::Failed);
    desk.fails.store(false, SeqCst);
    let first = s.lines(&id).remove(0);
    s.core.delete_meeting_lines(&id, first.n, Some(first.n)).unwrap();
    until("written again", || s.core.get_meeting(&id).unwrap().unwrap().written.is_some());
}

/// N26a: what was deleted must not come back in the notes.
#[test]
fn notes_from_lines_that_were_deleted_meanwhile_are_thrown_away() {
    let s = stage();
    let desk = s.writes(40);
    let id = s.short();
    let theirs = s.said(&id, LineSide::Them).remove(0);
    s.core.delete_meeting_lines(&id, theirs.n, None).unwrap();
    until("written again", || s.core.get_meeting(&id).unwrap().unwrap().written.is_some());
    let w = s.core.get_meeting(&id).unwrap().unwrap().written.unwrap();
    assert!(!w.summary[0].contains("heirs") && w.summary[0].contains("ine1"), "{w:?}");
    assert!(desk.given.lock().len() >= 2);
    // The same when it was ready already: the summary goes at once and is written again.
    s.core.update_settings(&serde_json::json!({ "theme": "dark" })).unwrap();
    let mine = s.said(&id, LineSide::You).remove(0);
    let m = s.core.delete_meeting_lines(&id, mine.n, Some(mine.n)).unwrap();
    assert!(m.written.is_none());
    until("nothing left to write about", || s.status(&id) == MeetingStatus::Ready);
}

/// What was being written when Uttered closed is written at the next start.
#[test]
fn writing_goes_on_after_a_restart() {
    let s = stage();
    s.writes(1_000);
    let id = s.short();
    s.core.shut_down();
    until("stopped", || s.status(&id) == MeetingStatus::Waiting);
    // And if it had no time even for that:
    let db = rusqlite::Connection::open(s.dir.path().join("data/uttered.db")).unwrap();
    db.execute("UPDATE meetings SET status='writing'", []).unwrap();
    drop(db);
    let s = stage_in(s.dir.clone(), 8.0, &YOU, &THEM, LONG);
    s.writes(2);
    s.core.update_settings(&serde_json::json!({ "meetings": { "writer": "other" } })).unwrap();
    until("written or passed on", || s.status(&id) == MeetingStatus::Ready);
    if s.core.get_meeting(&id).unwrap().unwrap().written.is_none() {
        // The start found no writing model, because this test brings its own later.
        s.core.write_meeting(&id).unwrap();
        until("written", || s.core.get_meeting(&id).unwrap().unwrap().written.is_some());
    }
}

/// A folder whose data has the model of `UTTERED_TEST_MODEL`.
fn with_real_model() -> tempfile::TempDir {
    let model = PathBuf::from(std::env::var_os("UTTERED_TEST_MODEL").expect("UTTERED_TEST_MODEL"));
    let dir = tempfile::tempdir().unwrap();
    let models = dir.path().join("data/models/parakeet-v2");
    std::fs::create_dir_all(&models).unwrap();
    for file in std::fs::read_dir(model).unwrap().flatten().filter(|f| f.path().is_file()) {
        let to = models.join(file.file_name());
        std::fs::hard_link(file.path(), &to).or_else(|_| std::fs::copy(file.path(), &to).map(drop)).unwrap();
    }
    uttered_core::keychain::use_memory_only();
    dir
}

/// With a real speech model, which is not in the repository. Run by hand:
/// `UTTERED_TEST_MODEL=<folder of parakeet-v2> cargo test -p uttered-core --test meeting -- --ignored real_model`
#[test]
#[ignore]
fn a_real_model_writes_down_both_sides() {
    let dir = with_real_model();
    let (you, them) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
    track(&you, &[2.0, 12.0], 20.0, 0.0);
    track(&them, &[7.0], 20.0, 0.0);
    let speech = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/engine/tests/data/speech.wav");
    let options = Options {
        desktop: Arc::<Room>::default(),
        fake_audio: Arc::new(move || Some(Box::new(WavSource::new(&speech, 1.0).unwrap()) as _)),
        keyboard: false,
    };
    let core = Core::start(Paths::in_folder(&dir.path().join("data")), Arc::<Seen>::default(), options).unwrap();
    core.update_settings(&serde_json::json!({ "sounds": false, "modelId": "parakeet-v2" })).unwrap();
    core.pretend_meetings(Some(Pretend { you, them, speed: 1.0 }));
    let id = core.start_meeting(None).unwrap();
    std::thread::sleep(Duration::from_secs(18));
    let live = core.get_meeting_lines(&id, 0).unwrap().len();
    core.stop_meeting();
    let stopped = Instant::now();
    until("written down", || core.get_meeting(&id).unwrap().unwrap().status == MeetingStatus::Ready);
    let lines = core.get_meeting_lines(&id, 0).unwrap();
    println!("{live} lines live, done {} ms after Stop: {lines:#?}", stopped.elapsed().as_millis());
    for (side, count) in [(LineSide::You, 2), (LineSide::Them, 1)] {
        let said: Vec<&Line> = lines.iter().filter(|l| l.side == side).collect();
        assert_eq!(said.len(), count);
        assert!(said.iter().all(|l| l.text.to_lowercase().contains("young man")), "{said:?}");
    }
    // The model is free again when nobody needs it.
    until("let go", || core.models.delete("parakeet-v2").is_ok());
}

/// Two hours and more in one go, until the limit ends it. Run by hand:
/// `UTTERED_TEST_MODEL=<folder of parakeet-v2> UTTERED_LONG_MEETING=<folder with you.wav and them.wav>
/// cargo test --release -p uttered-core --test meeting -- --ignored --nocapture long_meeting`
/// `UTTERED_LONG_STOP=<minutes>` presses Stop earlier, for a quick look.
#[test]
#[ignore]
fn a_long_meeting_ends_at_its_limit_with_every_word() {
    let sound = PathBuf::from(std::env::var_os("UTTERED_LONG_MEETING").expect("UTTERED_LONG_MEETING"));
    let speed: f64 = std::env::var("UTTERED_LONG_SPEED").ok().and_then(|s| s.parse().ok()).unwrap_or(4.0);
    let dir = with_real_model();
    let options = Options { desktop: Arc::<Room>::default(), fake_audio: Arc::new(|| None), keyboard: false };
    let core = Core::start(Paths::in_folder(&dir.path().join("data")), Arc::<Seen>::default(), options).unwrap();
    core.update_settings(&serde_json::json!({ "sounds": false, "modelId": "parakeet-v2" })).unwrap();
    core.pretend_meetings(Some(Pretend { you: sound.join("you.wav"), them: sound.join("them.wav"), speed }));
    // In megabytes, where the system says so.
    let memory = || {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        status.lines().find_map(|l| l.strip_prefix("VmRSS:")?.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()).map_or(0, |kb| kb / 1024)
    };
    let stop = std::env::var("UTTERED_LONG_STOP").ok().and_then(|s| s.parse::<u64>().ok());
    let wanted = stop.map_or(7_200_000, |minutes| minutes * 60_000);
    let id = core.start_meeting(None).unwrap();
    let began = Instant::now();
    let mut next = 0;
    loop {
        let state = core.meeting_state();
        let MeetingState::Recording { recorded_ms, warning, .. } = state else { break };
        if recorded_ms >= next {
            let lines = core.get_meeting_lines(&id, 0).unwrap();
            let last = lines.iter().map(|l| l.end_ms).max().unwrap_or(0) as u64;
            println!("{:>3} min: {} lines, {} s behind, {} MB, {warning:?}", recorded_ms / 60_000, lines.len(), recorded_ms.saturating_sub(last) / 1000, memory());
            next += 600_000;
        }
        if stop.is_some() && recorded_ms >= wanted {
            core.stop_meeting();
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    println!("ended after {} s", began.elapsed().as_secs());
    let ended = Instant::now();
    while core.get_meeting(&id).unwrap().unwrap().status != MeetingStatus::Ready {
        assert!(ended.elapsed() < Duration::from_secs(1800), "{:?}", core.get_meeting(&id));
        std::thread::sleep(Duration::from_millis(200));
    }
    // The files go right after the last word is saved. That many take a moment.
    let folder = dir.path().join("data/meetings").join(&id);
    let ready = Instant::now();
    until("the sound is gone", || !folder.exists());
    println!("the sound is gone {} ms after that", ready.elapsed().as_millis());
    let m = core.get_meeting(&id).unwrap().unwrap();
    let lines = core.get_meeting_lines(&id, 0).unwrap();
    println!("ready {} s after that: {} ms, {:?}, {} lines, missing {:?}, {} MB", ended.elapsed().as_secs(), m.duration_ms, m.ended, lines.len(), m.missing, memory());
    assert_eq!(m.ended, Some(if stop.is_some() { Ended::Stopped } else { Ended::Limit }));
    assert!(m.missing.is_empty() && !m.has_audio, "{m:?}");
    assert!((m.duration_ms as u64).abs_diff(wanted) < 10_000, "{}", m.duration_ms);
    for side in [LineSide::You, LineSide::Them] {
        // They take turns, a minute for both: no hole may be longer than that.
        let mut times: Vec<(i64, i64)> = lines.iter().filter(|l| l.side == side).map(|l| (l.start_ms, l.end_ms)).collect();
        times.sort();
        let hole = times.windows(2).map(|w| w[1].0 - w[0].1).max().unwrap();
        println!("{side:?}: {} lines, longest hole {} s, last at {} s", times.len(), hole / 1000, times.last().unwrap().1 / 1000);
        assert!(hole < 60_000 && times.last().unwrap().1 as u64 + 80_000 > wanted);
    }
}

/// Nothing can be saved, as on a full disk, until the test says so.
fn refuse(s: &Stage, what: &str) -> rusqlite::Connection {
    let db = rusqlite::Connection::open(s.dir.path().join("data/uttered.db")).unwrap();
    db.busy_timeout(Duration::from_secs(5)).unwrap();
    db.execute_batch(&format!("CREATE TRIGGER no BEFORE {what} BEGIN SELECT raise(ABORT,'full'); END")).unwrap();
    db
}

/// A full disk for a few seconds is no reason to lose what was said in them.
#[test]
fn words_wait_for_a_database_that_cannot_save() {
    let s = stage();
    let id = s.start();
    s.record(3_000);
    let db = refuse(&s, "INSERT ON meeting_lines");
    s.record(20_000);
    std::thread::sleep(Duration::from_millis(1_500));
    assert!(s.lines(&id).is_empty());
    db.execute_batch("DROP TRIGGER no; CREATE TRIGGER no BEFORE UPDATE ON meetings BEGIN SELECT raise(ABORT,'full'); END").unwrap();
    s.core.stop_meeting();
    std::thread::sleep(Duration::from_millis(1_500));
    assert!(s.folder(&id).join("you.wav").is_file(), "the sound is needed as long as the words are not saved");
    db.execute_batch("DROP TRIGGER no").unwrap();
    let m = s.written(&id);
    assert_eq!((m.status, m.missing.len(), m.ended), (MeetingStatus::Ready, 0, Some(Ended::Stopped)), "{m:?}");
    // The files have come to their end meanwhile.
    s.check(&id, LineSide::You, &YOU);
    s.check(&id, LineSide::Them, &THEM);
}

/// And it is not taken for a bad piece when the next one can be saved again.
#[test]
fn a_piece_is_not_to_blame_for_a_database_that_could_not_save() {
    let (s, id) = left_behind_with(&[1.0, 11.3], &[6.1], 20.0, |folder| {
        let db = rusqlite::Connection::open(folder.join("../../uttered.db")).unwrap();
        db.execute_batch("CREATE TRIGGER no BEFORE INSERT ON meeting_lines BEGIN SELECT raise(ABORT,'full'); END").unwrap();
    }, |_| {});
    // Longer than a piece is tried for, and not so long that the next one fails too.
    std::thread::sleep(Duration::from_millis(1_700));
    let db = rusqlite::Connection::open(s.dir.path().join("data/uttered.db")).unwrap();
    db.busy_timeout(Duration::from_secs(5)).unwrap();
    db.execute_batch("DROP TRIGGER no").unwrap();
    let m = s.written(&id);
    assert_eq!((m.status, m.missing.len(), s.lines(&id).len()), (MeetingStatus::Ready, 0, 3), "{m:?}");
}

/// A model of some gigabytes must not be started again and again for nothing.
#[test]
fn nothing_is_written_while_the_database_cannot_save_that_it_is() {
    let s = stage();
    let id = s.start();
    s.record(10_000);
    s.finish(&id);
    let desk = s.writes(1);
    let db = rusqlite::Connection::open(s.dir.path().join("data/uttered.db")).unwrap();
    // Both at once, or it could be written in between.
    db.execute_batch(
        "BEGIN; UPDATE meetings SET status='waiting';
         CREATE TRIGGER no BEFORE UPDATE ON meetings BEGIN SELECT raise(ABORT,'full'); END; COMMIT",
    )
    .unwrap();
    s.core.update_settings(&serde_json::json!({ "meetings": { "writer": "other" } })).unwrap();
    std::thread::sleep(Duration::from_millis(1_000));
    assert_eq!(desk.given.lock().len(), 0);
    db.execute_batch("DROP TRIGGER no").unwrap();
    until("written", || s.core.get_meeting(&id).unwrap().unwrap().written.is_some());
    assert_eq!(desk.given.lock().len(), 1);
}

/// What took minutes to write is not thrown away because of a moment.
#[test]
fn notes_wait_for_a_database_that_cannot_save() {
    let s = stage();
    let desk = s.writes(60);
    let id = s.short();
    let db = refuse(&s, "UPDATE ON meetings");
    until("finished writing", || desk.done.load(SeqCst) == 60);
    std::thread::sleep(Duration::from_millis(300));
    assert!(s.core.get_meeting(&id).unwrap().unwrap().written.is_none());
    db.execute_batch("DROP TRIGGER no").unwrap();
    until("saved", || s.core.get_meeting(&id).unwrap().unwrap().written.is_some());
    assert_eq!(desk.given.lock().len(), 1, "written once");
}

/// On a full disk deleting a writing model, which is gigabytes, makes room.
#[test]
fn a_writing_model_can_be_deleted_while_notes_wait_to_be_saved() {
    let s = stage();
    let desk = s.writes(20);
    let id = s.short();
    let db = refuse(&s, "UPDATE ON meetings");
    until("finished writing", || desk.done.load(SeqCst) == 20);
    let core = s.core.clone();
    let deleting = std::thread::spawn(move || drop(core.delete_writer("writer-small")));
    until("deleted", || deleting.is_finished());
    db.execute_batch("DROP TRIGGER no").unwrap();
    until("saved", || s.core.get_meeting(&id).unwrap().unwrap().written.is_some());
}
