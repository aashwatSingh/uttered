//! Settings in one JSON file. A bad value costs that one value, not the file.
use crate::files;
use crate::model::{AppError, Keep, Result, Settings};
use crate::{keychain, keys, polish};
use serde_json::Value;
use std::path::{Path, PathBuf};

type DropKey = Box<dyn Fn() -> Result<()> + Send>;

pub struct SettingsFile {
    path: PathBuf,
    current: Settings,
    drop_key: DropKey,
    loaded: Loaded,
    /// The file in place could not be read. It must be kept before writing.
    unkept: bool,
    unknown: Unknown,
    /// Written by a version that knew nothing of meetings.
    before_meetings: bool,
}

/// What was lost, and not chosen again yet. Nothing is deleted because of a
/// default that takes the place of a choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Unknown {
    /// How long history may be kept.
    history: bool,
    /// How long the sound of meetings is to be kept.
    sound: bool,
}

/// What happened while reading the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    Fine,
    /// The file made no sense. It was moved aside and defaults are used.
    Damaged,
    /// The file is there but cannot be read now. It stays, and defaults are used.
    Unreadable,
}

/// Written next to the settings while that is unknown.
const PAUSED: &str = "historyPaused";
const SOUND_PAUSED: &str = "meetingSoundPaused";

impl SettingsFile {
    pub fn open(path: impl Into<PathBuf>) -> (Self, Loaded) {
        Self::open_with(path, Box::new(|| keychain::set(None)))
    }

    fn open_with(path: impl Into<PathBuf>, drop_key: DropKey) -> (Self, Loaded) {
        let path = path.into();
        let mut waits = [50, 150, 300, 500].into_iter();
        let found = loop {
            let found = load(&path);
            match waits.next().filter(|_| found.loaded == Loaded::Unreadable) {
                Some(ms) => std::thread::sleep(std::time::Duration::from_millis(ms)),
                None => break found,
            }
        };
        let Found { settings, loaded, unkept, unknown, before_meetings } = found;
        (Self { path, current: settings, drop_key, loaded: loaded.clone(), unkept, unknown, before_meetings }, loaded)
    }

    /// After damage nobody knows how long history may be kept. Then nothing new
    /// is kept until the person has chosen again. Returns what to tell them.
    ///
    /// What is in history already was kept with their consent, so the caller
    /// must not tidy or clear anything while [`Self::history_paused`] is true.
    pub fn pause_history(&mut self) -> Option<String> {
        if !self.unknown.history {
            return None;
        }
        self.current.history.keep = Keep::Never;
        let why = match self.loaded {
            Loaded::Fine => "",
            Loaded::Damaged => "The settings file was damaged, so Uttered went back to the defaults. The old file was kept. ",
            Loaded::Unreadable => "Uttered could not read its settings file, so it uses the defaults for now. ",
        };
        Some(format!("{why}Nothing new is saved to History until you choose in settings how long to keep it."))
    }

    pub fn history_paused(&self) -> bool {
        self.unknown.history
    }

    /// Nobody knows how long the sound of meetings is to be kept, so it stays
    /// until somebody says so.
    pub fn sound_paused(&self) -> bool {
        self.unknown.sound
    }

    /// There is sound already. If an older version has written the settings
    /// since, it has dropped what was chosen for it.
    pub fn there_is_sound(&mut self) {
        self.unknown.sound |= self.before_meetings;
    }

    pub fn get(&self) -> &Settings {
        &self.current
    }

    /// Applies a partial change and saves it. Nothing changes if any part is wrong.
    /// If AI polish would go to somebody else, it is turned off and the key is
    /// removed first, so the new host never gets the old one's key (V7).
    pub fn patch(&mut self, patch: &Value) -> Result<Settings> {
        self.look_again();
        let mut next = self.current.clone();
        overlay(&mut next, patch).map_err(|path| {
            AppError::new("badSetting", format!("The setting \"{path}\" cannot have that value."))
        })?;
        // Only `set_has_key` may change this: it mirrors the keychain.
        next.polish.has_key = self.current.polish.has_key;
        check_shortcuts(&next)?;
        let new_provider = next.polish.provider != self.current.polish.provider;
        if new_provider && patch.pointer("/polish/baseUrl").is_none() {
            next.polish.base_url = polish::own_address(next.polish.provider).into();
        }
        tidy(&mut next);
        let moves = polish::moves(&self.current.polish, &next.polish);
        if moves {
            next.polish.enabled = false;
            next.polish.has_key = false;
        }
        let new_address = !next.polish.base_url.is_empty() && next.polish.base_url != self.current.polish.base_url;
        if new_address || (next.polish.enabled && !self.current.polish.enabled) {
            polish::check_address(&next.polish).map_err(|e| AppError::new("badSetting", e.0))?;
        }
        if moves {
            (self.drop_key)()?;
            // Even if saving fails: the key is gone.
            self.current.polish.has_key = false;
        }
        let unknown = Unknown {
            history: self.unknown.history && patch.pointer("/history/keep").is_none(),
            sound: self.unknown.sound && patch.pointer("/meetings/keepAudioDays").is_none(),
        };
        self.store(next, unknown)
    }

    pub fn set_has_key(&mut self, has_key: bool) -> Result<Settings> {
        self.look_again();
        let mut next = self.current.clone();
        next.polish.has_key = has_key;
        self.store(next, self.unknown)
    }

    /// The file may only have been blocked for a while. Then it counts after all.
    fn look_again(&mut self) {
        if !self.unkept {
            return;
        }
        let found = load(&self.path);
        if found.loaded == Loaded::Fine && self.path.exists() {
            log::info!("settings: the file can be read again");
            let has_key = self.current.polish.has_key;
            (self.current, self.unknown, self.unkept) = (found.settings, found.unknown, false);
            self.current.polish.has_key = has_key;
        }
    }

    fn store(&mut self, next: Settings, unknown: Unknown) -> Result<Settings> {
        if next != self.current || unknown != self.unknown {
            if self.unkept {
                match files::set_aside(&self.path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        log::error!("settings: cannot keep the old file: {e}");
                        return Err(AppError::new("disk", "The settings file cannot be used right now, so nothing was saved. Restart Uttered, then try again."));
                    }
                    _ => self.unkept = false,
                }
            }
            let mut json = serde_json::to_value(&next).expect("settings are plain data");
            for (is_so, name) in [(unknown.history, PAUSED), (unknown.sound, SOUND_PAUSED)] {
                if is_so {
                    json[name] = true.into();
                }
            }
            let json = serde_json::to_vec_pretty(&json).expect("settings are plain data");
            files::write_atomic(&self.path, &json).map_err(|e| {
                log::error!("settings: {e}");
                AppError::new("disk", "The settings could not be saved. Check that the disk is not full.")
            })?;
            (self.current, self.unknown, self.before_meetings) = (next, unknown, false);
        }
        Ok(self.current.clone())
    }
}

fn check_shortcuts(s: &Settings) -> Result<()> {
    for (slot, name) in keys::SLOTS {
        let check = keys::validate(keys::slot_text(&s.shortcuts, slot), name, &s.shortcuts);
        if !check.ok {
            return Err(AppError::new("badShortcut", check.message.unwrap_or_default()));
        }
    }
    Ok(())
}

struct Found {
    settings: Settings,
    loaded: Loaded,
    unkept: bool,
    unknown: Unknown,
    before_meetings: bool,
}

fn load(path: &Path) -> Found {
    let nothing = |loaded, unkept, lost| Found {
        settings: Settings::default(),
        loaded,
        unkept,
        unknown: Unknown { history: lost, sound: lost },
        before_meetings: false,
    };
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // Either new, or nothing was written since the last one was damaged.
            return nothing(Loaded::Fine, false, was_set_aside(path));
        }
        Err(e) => {
            log::error!("settings: cannot read: {e}");
            return nothing(Loaded::Unreadable, true, true);
        }
    };
    let mut value = match serde_json::from_slice::<Value>(&bytes) {
        Ok(v) if v.is_object() => v,
        _ => {
            log::error!("settings: the file is damaged");
            return nothing(Loaded::Damaged, files::set_aside(path).is_err(), true);
        }
    };
    let before_meetings = value.get("meetings").is_none();
    let mut marked = |name| value.as_object_mut().and_then(|v| v.remove(name)).is_some_and(|p| p != false);
    let mut unknown = Unknown { history: marked(PAUSED), sound: marked(SOUND_PAUSED) };
    let mut settings = Settings::default();
    for (key, bad) in leaves(&value) {
        let before = settings.clone();
        if overlay(&mut settings, &wrap(&key, bad)).is_err() {
            log::warn!("settings: ignored a bad value for {}", key.join("."));
            settings = before;
            // The defaults keep everything, which may not be what was chosen.
            unknown.history |= matches!(key.join(".").as_str(), "history" | "history.keep" | "history.keepAudio");
            unknown.sound |= matches!(key.join(".").as_str(), "meetings" | "meetings.keepAudioDays");
        }
    }
    tidy(&mut settings);
    Found { settings, loaded: Loaded::Fine, unkept: false, unknown, before_meetings }
}

fn was_set_aside(path: &Path) -> bool {
    let Some(name) = path.file_name().map(|n| format!("{}.damaged-", n.to_string_lossy())) else { return false };
    let files = path.parent().and_then(|folder| std::fs::read_dir(folder).ok());
    files.is_some_and(|all| all.flatten().any(|f| f.file_name().to_string_lossy().starts_with(&name)))
}

/// Every value in the file with its path. Lists count as one value.
fn leaves(v: &Value) -> Vec<(Vec<String>, Value)> {
    match v {
        Value::Object(map) => map
            .iter()
            .flat_map(|(k, v)| {
                leaves(v).into_iter().map(move |(mut path, v)| {
                    path.insert(0, k.clone());
                    (path, v)
                })
            })
            .collect(),
        other => vec![(vec![], other.clone())],
    }
}

fn wrap(path: &[String], value: Value) -> Value {
    path.iter().rev().fold(value, |v, key| {
        Value::Object([(key.clone(), v)].into_iter().collect())
    })
}

/// Puts `patch` on top of `settings`. Fails with the path of the first value
/// that does not fit, and then changes nothing.
fn overlay(settings: &mut Settings, patch: &Value) -> Result<(), String> {
    let mut all = serde_json::to_value(&*settings).expect("settings are plain data");
    for (path, value) in leaves(patch) {
        let name = path.join(".");
        let mut at = &mut all;
        for key in &path {
            at = at.get_mut(key).ok_or_else(|| name.clone())?;
        }
        *at = value;
        serde_json::from_value::<Settings>(all.clone()).map_err(|_| name)?;
    }
    *settings = serde_json::from_value(all).expect("checked after every value");
    Ok(())
}

/// Brings values into range.
fn tidy(s: &mut Settings) {
    s.sound_volume = if s.sound_volume.is_finite() { s.sound_volume.clamp(0.0, 1.0) } else { 0.5 };
    s.polish.timeout_ms = s.polish.timeout_ms.clamp(1_000, 60_000);
    s.polish.base_url = s.polish.base_url.trim().trim_end_matches('/').to_string();
    s.polish.model = s.polish.model.trim().to_string();
    if s.language.trim().is_empty() {
        s.language = "auto".into();
    }
    s.app_overrides.retain(|o| !o.app.trim().is_empty());
    keys::repair(&mut s.shortcuts);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Keep, MeetingSettings, Shortcuts, Theme};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::sync::Arc;

    fn file(content: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, content).unwrap();
        (dir, path)
    }

    #[test]
    fn missing_file_gives_defaults_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let (s, l) = SettingsFile::open(&path);
        assert_eq!((s.get(), l), (&Settings::default(), Loaded::Fine));
        assert!(!path.exists());
    }

    #[test]
    fn each_bad_value_falls_back_alone() {
        let (_d, path) = file(
            r#"{"theme":"dark","soundVolume":"loud","bar":{"visible":"sometimes","position":"top"},
                "polish":{"timeoutMs":5},"fromTheFuture":1,"shortcuts":{"hold":"F8","command":"???"},
                "history":7,"microphoneId":"usb"}"#,
        );
        let (s, l) = SettingsFile::open(&path);
        let s = s.get();
        assert_eq!(l, Loaded::Fine);
        assert_eq!(s.theme, Theme::Dark);
        assert_eq!(s.sound_volume, Settings::default().sound_volume);
        assert_eq!(s.bar.visible, Settings::default().bar.visible);
        assert_eq!(s.bar.position, crate::model::BarPosition::Top);
        assert_eq!(s.polish.timeout_ms, 1_000);
        assert_eq!(s.shortcuts.hold, "F8");
        assert_eq!(s.shortcuts.command, Shortcuts::default().command);
        assert_eq!(s.microphone_id.as_deref(), Some("usb"));
    }

    /// A file from before meetings, and values that no version ever offered.
    #[test]
    fn settings_for_meetings_have_defaults_and_known_choices() {
        let (_d, path) = file(r#"{"theme":"dark","onboarded":true}"#);
        let (mut s, l) = SettingsFile::open(&path);
        assert_eq!((l, s.get().onboarded, s.get().meetings.clone()), (Loaded::Fine, true, MeetingSettings::default()));
        assert_eq!(s.patch(&json!({ "meetings": { "keepAudioDays": 7 } })).unwrap().meetings.keep_audio_days, 7);
        for bad in [json!({ "keepAudioDays": 8 }), json!({ "maxHours": 24 }), json!({ "maxHours": -1 }), json!({ "told": "yes" })] {
            assert_eq!(s.patch(&json!({ "meetings": bad })).unwrap_err().code, "badSetting");
        }
        drop(s);
        let (s, _) = SettingsFile::open(&path);
        assert_eq!(s.get().meetings, MeetingSettings { keep_audio_days: 7, ..Default::default() });
        let (_d, path) = file(r#"{"meetings":{"told":true,"maxHours":9,"keepAudioDays":30}}"#);
        let (s, _) = SettingsFile::open(&path);
        assert_eq!(s.get().meetings, MeetingSettings { told: true, keep_audio_days: 30, ..Default::default() });
    }

    /// The default is to delete the sound at once. It must not take the place of
    /// a choice that was lost.
    #[test]
    fn how_long_sound_is_kept_is_unknown_until_it_is_chosen_again() {
        let choose = |s: &mut SettingsFile| s.patch(&json!({ "meetings": { "keepAudioDays": 0 } })).unwrap();
        for lost in [r#"{"theme":"da"#, r#"{"meetings":{"keepAudioDays":31}}"#, r#"{"meetings":7}"#] {
            let (_d, path) = file(lost);
            let (mut s, _) = SettingsFile::open(&path);
            assert!(s.sound_paused(), "{lost}");
            s.patch(&json!({ "theme": "dark" })).unwrap();
            drop(s);
            let (mut s, _) = SettingsFile::open(&path);
            assert!(s.sound_paused(), "{lost}: also after another start");
            choose(&mut s);
            assert!(!s.sound_paused());
            drop(s);
            assert!(!SettingsFile::open(&path).0.sound_paused(), "{lost}");
        }
        // From a version without meetings. That says something only if there is
        // sound, which that version cannot have made.
        let (_d, path) = file(r#"{"theme":"dark"}"#);
        let (mut s, _) = SettingsFile::open(&path);
        assert!(!s.sound_paused());
        s.there_is_sound();
        assert!(s.sound_paused() && !s.history_paused());
        choose(&mut s);
        assert!(!s.sound_paused());
        let dir = tempfile::tempdir().unwrap();
        let (mut s, _) = SettingsFile::open(dir.path().join("settings.json"));
        s.there_is_sound();
        assert!(!s.sound_paused(), "a new one has nothing to lose");
    }

    /// Older versions wrote `showInDock`, which is gone.
    #[test]
    fn a_setting_that_no_longer_exists_does_not_stop_the_file_from_loading() {
        let (_d, path) = file(r#"{"theme":"dark","showInDock":false,"sounds":false,"history":{"keep":"24h"}}"#);
        let (mut s, l) = SettingsFile::open(&path);
        assert_eq!((l, s.get().theme, s.get().sounds, s.get().history.keep), (Loaded::Fine, Theme::Dark, false, Keep::Hours24));
        assert!(!s.history_paused() && !s.sound_paused());
        s.patch(&json!({ "theme": "light" })).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("showInDock"));
        assert_eq!(SettingsFile::open(&path).0.get(), s.get());
    }

    #[test]
    fn a_damaged_file_is_set_aside() {
        let (dir, path) = file(r#"{"theme":"da"#);
        let (s, l) = SettingsFile::open(&path);
        assert_eq!((s.get(), l), (&Settings::default(), Loaded::Damaged));
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert!(names.len() == 1 && names[0].starts_with("settings.json.damaged-"), "{names:?}");
    }

    #[test]
    fn patches_are_saved_or_refused_as_a_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let (mut s, _) = SettingsFile::open(&path);
        s.patch(&json!({"theme":"dark","history":{"keepAudio":false}})).unwrap();
        assert_eq!(SettingsFile::open(&path).0.get(), s.get());
        assert!(!s.get().history.keep_audio);
        let e = s.patch(&json!({"theme":"light","history":{"keep":"a while"}})).unwrap_err();
        assert!(e.message.contains("history.keep"));
        assert!(s.patch(&json!({"nope":1})).is_err());
        assert_eq!(s.get().theme, Theme::Dark);
        assert!(s.patch(&json!({"microphoneId":null})).is_ok());
        let e = s.patch(&json!({"shortcuts":{"hold":"Ctrl+V"}})).unwrap_err();
        assert_eq!(e.code, "badShortcut");
        s.patch(&json!({"polish":{"hasKey":true}})).unwrap();
        assert!(!s.get().polish.has_key, "only the keychain decides this");
    }

    /// Settings with polish in use, and a count of how often the key was removed.
    fn with_polish(polish: Value) -> (tempfile::TempDir, SettingsFile, Arc<AtomicUsize>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, json!({ "polish": polish }).to_string()).unwrap();
        let dropped = Arc::new(AtomicUsize::new(0));
        let count = dropped.clone();
        let (mut s, _) = SettingsFile::open_with(path, Box::new(move || {
            count.fetch_add(1, SeqCst);
            Ok(())
        }));
        s.set_has_key(true).unwrap();
        (dir, s, dropped)
    }

    const CLAUDE: &str = r#"{"enabled":true,"provider":"anthropic","baseUrl":"https://api.anthropic.com","model":"m"}"#;

    #[test]
    fn a_new_provider_or_host_turns_polish_off_and_removes_the_key() {
        for patch in [
            json!({"provider":"custom","baseUrl":"","model":""}),
            json!({"provider":"openai"}),
            json!({"provider":"openai","baseUrl":"https://api.openai.com/v1","enabled":true}),
            json!({"baseUrl":"https://api.anthropic.com.example.org"}),
            json!({"baseUrl":"https://api.anthropic.com:8443"}),
            json!({"baseUrl":"http://localhost:11434"}),
        ] {
            let (_d, mut s, dropped) = with_polish(serde_json::from_str(CLAUDE).unwrap());
            let now = s.patch(&json!({ "polish": patch.clone() })).unwrap().polish;
            assert!(!now.enabled && !now.has_key, "{patch}");
            assert_eq!(dropped.load(SeqCst), 1, "{patch}");
            assert_eq!(SettingsFile::open(&s.path).0.get(), s.get(), "saved as well");
        }
        for patch in [
            json!({"polish":{"baseUrl":"https://API.anthropic.com:443/v1/"}}),
            json!({"polish":{"model":"n","timeoutMs":2000}}),
            json!({"theme":"dark"}),
        ] {
            let (_d, mut s, dropped) = with_polish(serde_json::from_str(CLAUDE).unwrap());
            let now = s.patch(&patch).unwrap().polish;
            assert!(now.enabled && now.has_key && dropped.load(SeqCst) == 0, "{patch}");
        }
    }

    #[test]
    fn a_new_provider_without_an_address_gets_its_own() {
        let (_d, mut s, _) = with_polish(serde_json::from_str(CLAUDE).unwrap());
        let mut to = |provider: &str| s.patch(&json!({"polish":{"provider":provider}})).unwrap().polish.base_url;
        assert_eq!(to("openai"), "https://api.openai.com/v1");
        assert_eq!(to("custom"), "");
        assert_eq!(to("ollama"), "http://localhost:11434");
        assert_eq!(to("anthropic"), "https://api.anthropic.com");
    }

    #[test]
    fn a_key_that_cannot_be_removed_keeps_everything_as_it_was() {
        let (_d, path) = file(&format!(r#"{{"polish":{CLAUDE}}}"#));
        let (mut s, _) = SettingsFile::open_with(path, Box::new(|| Err(AppError::new("keychain", "no"))));
        let before = s.set_has_key(true).unwrap();
        let patch = json!({"theme":"dark","polish":{"provider":"openai"}});
        assert_eq!(s.patch(&patch).unwrap_err().code, "keychain");
        assert_eq!(s.get(), &before);
    }

    #[test]
    fn polish_cannot_be_turned_on_without_a_safe_address() {
        let (_d, mut s, _) = with_polish(json!({"provider":"custom","baseUrl":"","model":"m"}));
        let e = s.patch(&json!({"polish":{"enabled":true}})).unwrap_err();
        assert!(e.message.contains("address"), "{e}");
        for bad in ["http://192.168.1.4:11434", "http://api.example.com", "nonsense", "https://a@b.example"] {
            assert!(s.patch(&json!({"polish":{"baseUrl":bad}})).is_err(), "{bad}");
        }
        s.patch(&json!({"polish":{"baseUrl":"https://ai.example.com/v1/"}})).unwrap();
        assert!(s.patch(&json!({"polish":{"enabled":true}})).unwrap().polish.enabled);
        // An address from an older version is refused when it is used. Other settings still work.
        let (_d, mut s, _) = with_polish(json!({"enabled":true,"provider":"custom","baseUrl":"http://10.0.0.1","model":"m"}));
        s.patch(&json!({"theme":"dark"})).unwrap();
    }

    const THEIRS: &str = r#"{"theme":"dark","sounds":false,"history":{"keep":"24h","keepAudio":false}}"#;

    /// A folder in its place cannot be read as a file, whoever tries.
    fn blocked() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::create_dir(&path).unwrap();
        (dir, path)
    }

    fn unblock(path: &Path) {
        std::fs::remove_dir(path).unwrap();
        std::fs::write(path, THEIRS).unwrap();
    }

    fn set_aside(dir: &Path) -> Vec<PathBuf> {
        let all = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
        all.filter(|p| p.to_string_lossy().contains(".damaged-")).collect()
    }

    #[test]
    fn a_file_that_is_blocked_for_a_moment_is_read_after_all() {
        let (dir, path) = blocked();
        let later = path.clone();
        let other = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(120));
            unblock(&later);
        });
        let (s, l) = SettingsFile::open(&path);
        other.join().unwrap();
        assert_eq!((l, s.get().theme, s.get().history.keep), (Loaded::Fine, Theme::Dark, Keep::Hours24));
        assert!(set_aside(dir.path()).is_empty());
    }

    #[test]
    fn a_file_that_can_be_read_again_is_not_overwritten_with_defaults() {
        let (dir, path) = blocked();
        let (mut s, l) = SettingsFile::open(&path);
        assert_ne!(l, Loaded::Fine);
        unblock(&path);
        s.patch(&json!({"soundVolume":0.25})).unwrap();
        let (now, _) = SettingsFile::open(&path);
        assert_eq!(now.get(), s.get());
        assert_eq!((now.get().theme, now.get().sounds, now.get().sound_volume), (Theme::Dark, false, 0.25));
        assert_eq!(now.get().history.keep, Keep::Hours24);
        assert!(set_aside(dir.path()).is_empty());
    }

    #[test]
    fn a_file_that_stays_unreadable_is_kept_before_anything_is_written() {
        let (dir, path) = blocked();
        std::fs::write(path.join("theirs"), "x").unwrap();
        let (mut s, _) = SettingsFile::open(&path);
        assert!(path.is_dir(), "reading changes nothing");
        s.patch(&json!({"theme":"dark"})).unwrap();
        assert_eq!(SettingsFile::open(&path).0.get().theme, Theme::Dark);
        let kept = set_aside(dir.path());
        assert!(kept.len() == 1 && kept[0].join("theirs").exists(), "{kept:?}");
    }

    fn keep(s: &SettingsFile) -> (Keep, bool) {
        (s.get().history.keep, s.history_paused())
    }

    #[test]
    fn after_damage_nothing_is_kept_until_the_person_has_chosen() {
        let (_d, path) = file(r#"{"history":{"keep":"never"},"theme":"da"#);
        // Also when nothing was changed before the next start.
        for _ in 0..2 {
            let (mut s, _) = SettingsFile::open(&path);
            assert!(s.pause_history().unwrap().contains("until you choose"));
            assert_eq!(keep(&s), (Keep::Never, true));
        }
        // Another setting is no answer to this question.
        let (mut s, _) = SettingsFile::open(&path);
        s.pause_history();
        s.patch(&json!({"theme":"dark","history":{"keepAudio":false}})).unwrap();
        let (mut s, l) = SettingsFile::open(&path);
        assert!(l == Loaded::Fine && s.pause_history().is_some());
        assert_eq!(keep(&s), (Keep::Never, true));

        s.patch(&json!({"history":{"keep":"forever"}})).unwrap();
        assert_eq!(keep(&s), (Keep::Forever, false));
        let (mut s, _) = SettingsFile::open(&path);
        assert_eq!((s.pause_history(), keep(&s)), (None, (Keep::Forever, false)));
    }

    #[test]
    fn choosing_never_is_a_choice_too() {
        let (_d, path) = file("");
        let (mut s, _) = SettingsFile::open(&path);
        s.pause_history();
        s.patch(&json!({"history":{"keep":"never"}})).unwrap();
        assert_eq!(keep(&s), (Keep::Never, false));
        assert_eq!(keep(&SettingsFile::open(&path).0), (Keep::Never, false));
    }

    #[test]
    fn only_a_lost_choice_pauses_history() {
        for (text, lost) in [
            ("{}", false),
            (r#"{"theme":"purple"}"#, false),
            (THEIRS, false),
            (r#"{"history":{"keep":"24h","fromTheFuture":1}}"#, false),
            (r#"{"history":7}"#, true),
            (r#"{"history":{"keep":"a while"}}"#, true),
            (r#"{"history":{"keep":"24h","keepAudio":"no"}}"#, true),
            ("\0\0\0\0", true),
        ] {
            let (_d, path) = file(text);
            assert_eq!(SettingsFile::open(&path).0.pause_history().is_some(), lost, "{text:?}");
        }
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(SettingsFile::open(dir.path().join("settings.json")).0.pause_history(), None, "the first start ever");
    }
}
