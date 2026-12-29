//! Settings in one JSON file. A bad value costs that one value, not the file.
use crate::files;
use crate::keys;
use crate::model::{AppError, Result, Settings};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub struct SettingsFile {
    path: PathBuf,
    current: Settings,
}

/// What happened while reading the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    Fine,
    /// The file could not be read. It was moved aside and defaults are used.
    Damaged,
}

impl SettingsFile {
    pub fn open(path: impl Into<PathBuf>) -> (Self, Loaded) {
        let path = path.into();
        let (current, loaded) = load(&path);
        (Self { path, current }, loaded)
    }

    pub fn get(&self) -> &Settings {
        &self.current
    }

    /// Applies a partial change and saves it. Nothing changes if any part is wrong.
    pub fn patch(&mut self, patch: &Value) -> Result<Settings> {
        let mut next = self.current.clone();
        overlay(&mut next, patch).map_err(|path| {
            AppError::new("badSetting", format!("The setting \"{path}\" cannot have that value."))
        })?;
        // Only `set_has_key` may change this: it mirrors the keychain.
        next.polish.has_key = self.current.polish.has_key;
        check_shortcuts(&next)?;
        tidy(&mut next);
        self.store(next)
    }

    pub fn set_has_key(&mut self, has_key: bool) -> Result<Settings> {
        let mut next = self.current.clone();
        next.polish.has_key = has_key;
        self.store(next)
    }

    fn store(&mut self, next: Settings) -> Result<Settings> {
        if next != self.current {
            let json = serde_json::to_vec_pretty(&next).expect("settings are plain data");
            files::write_atomic(&self.path, &json).map_err(|e| {
                log::error!("settings: {e}");
                AppError::new("disk", "The settings could not be saved. Check that the disk is not full.")
            })?;
            self.current = next;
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

fn load(path: &Path) -> (Settings, Loaded) {
    let mut settings = Settings::default();
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (settings, Loaded::Fine),
        Err(e) => {
            log::error!("settings: cannot read: {e}");
            return (settings, Loaded::Damaged);
        }
    };
    let value = match serde_json::from_slice::<Value>(&bytes) {
        Ok(v) if v.is_object() => v,
        _ => {
            log::error!("settings: the file is damaged");
            let _ = files::set_aside(path);
            return (settings, Loaded::Damaged);
        }
    };
    for (key, bad) in leaves(&value) {
        let before = settings.clone();
        if overlay(&mut settings, &wrap(&key, bad)).is_err() {
            log::warn!("settings: ignored a bad value for {}", key.join("."));
            settings = before;
        }
    }
    tidy(&mut settings);
    (settings, Loaded::Fine)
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
    use crate::model::{Shortcuts, Theme};
    use serde_json::json;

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
        assert_eq!(s.history, Settings::default().history);
        assert_eq!(s.microphone_id.as_deref(), Some("usb"));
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
}
