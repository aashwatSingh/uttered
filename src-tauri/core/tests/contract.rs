//! Compares the JSON of every type with docs/CONTRACT.md itself, name by name,
//! so that neither side can change alone.

use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;
use uttered_core::model::*;

const CONTRACT: &str = include_str!("../../../docs/CONTRACT.md");

type Names = BTreeSet<String>;

/// The text between the braces after `start`.
fn body(start: &str) -> &'static str {
    let at = CONTRACT.find(start).unwrap_or_else(|| panic!("the contract has no {start}")) + start.len();
    let open = at + CONTRACT[at..].find('{').unwrap();
    let mut depth = 0;
    for (i, c) in CONTRACT[open..].char_indices() {
        depth += i32::from(c == '{') - i32::from(c == '}');
        if depth == 0 {
            return &CONTRACT[open + 1..open + i];
        }
    }
    panic!("unbalanced braces after {start}");
}

/// Field names of a TypeScript object body. Optional ones end in `?`, nested
/// ones are written `outer.inner`.
fn fields(body: &str) -> Names {
    let plain: String = body.lines().map(|l| l.split("//").next().unwrap()).collect::<Vec<_>>().join(" ");
    let (mut depth, mut parts) = (0, vec![String::new()]);
    for c in plain.chars() {
        depth += i32::from(c == '{') - i32::from(c == '}');
        if matches!(c, ';' | ',') && depth == 0 {
            parts.push(String::new());
        } else {
            parts.last_mut().unwrap().push(c);
        }
    }
    let mut out = Names::new();
    for p in parts.iter().filter(|p| !p.trim().is_empty()) {
        let (name, kind) = p.split_once(':').unwrap_or_else(|| panic!("no field in {p:?}"));
        let (name, kind) = (name.trim(), kind.trim());
        if kind.starts_with('{') && kind.ends_with('}') {
            out.extend(fields(&kind[1..kind.len() - 1]).iter().map(|f| format!("{name}.{f}")));
        } else {
            out.insert(name.to_string());
        }
    }
    out
}

fn json_fields(v: &Value, nested: &Names) -> Names {
    let mut out = Names::new();
    for (k, v) in v.as_object().expect("an object") {
        let inner = format!("{k}.");
        if nested.iter().any(|n| n.starts_with(&inner)) {
            out.extend(json_fields(v, &Names::new()).iter().map(|f| format!("{inner}{f}")));
        } else {
            out.insert(k.clone());
        }
    }
    out
}

fn check(name: &str, value: impl Serialize) {
    let want: Names =
        fields(body(&format!("interface {name} "))).iter().map(|f| f.replace('?', "")).collect();
    let got = json_fields(&serde_json::to_value(value).unwrap(), &want);
    assert_eq!(got, want, "{name}");
}

fn words(s: &str) -> Names {
    s.split('"').skip(1).step_by(2).map(str::to_string).collect()
}

/// Every `"word"` in the definition of a union type.
fn union(name: &str) -> Names {
    let at = CONTRACT.find(&format!("type {name} = ")).unwrap_or_else(|| panic!("the contract has no {name}"));
    words(CONTRACT[at..].split(';').next().unwrap())
}

fn all<T: Serialize>(list: &[T]) -> Names {
    list.iter().map(|v| serde_json::to_value(v).unwrap().as_str().unwrap().to_string()).collect()
}

/// The words allowed for one field of an interface.
fn choices(interface: &str, field: &str) -> Names {
    let b = body(&format!("interface {interface} "));
    let at = b.find(&format!("{field}: ")).unwrap_or_else(|| panic!("no {field}"));
    words(b[at..].split([';', '}']).next().unwrap())
}

#[test]
fn unions_have_the_same_words() {
    assert_eq!(all(Mode::ALL), union("Mode"));
    assert_eq!(all(NoticeCode::ALL), union("NoticeCode"));
    assert_eq!(all(CopiedReason::ALL), union("CopiedReason"));
    assert_eq!(all(Tone::ALL), union("Tone"));
    assert_eq!(all(Category::ALL), union("Category"));
    assert_eq!(all(EditKind::ALL), choices("Edit", "kind"));
    assert_eq!(all(Status::ALL), choices("HistoryEntry", "status"));
    assert_eq!(all(Source::ALL), choices("DictionaryEntry", "source"));
    assert_eq!(all(Theme::ALL), choices("Settings", "theme"));
    assert_eq!(all(CleanupLevel::ALL), choices("Settings", "level"));
    assert_eq!(all(Provider::ALL), choices("Settings", "provider"));
    assert_eq!(all(Keep::ALL), choices("Settings", "keep"));
    assert_eq!(all(BarVisible::ALL), choices("Settings", "visible"));
    assert_eq!(all(BarPosition::ALL), choices("Settings", "position"));
    assert_eq!(all(MicPermission::ALL), choices("Permissions", "microphone"));
    assert_eq!(all(AccessPermission::ALL), choices("Permissions", "accessibility"));
    assert_eq!(all(Platform::ALL), choices("Permissions", "platform"));
    assert_eq!(all(DisplayServer::ALL), choices("Permissions", "displayServer"));
}

#[test]
fn session_states_have_the_same_shape() {
    let start = CONTRACT.find("type SessionState =").unwrap();
    let text = &CONTRACT[start..start + CONTRACT[start..].find("type CopiedReason").unwrap()];
    let mut want = std::collections::BTreeMap::new();
    let mut actions = Names::new();
    for part in text.split('{').skip(1) {
        let inner = part.split('}').next().unwrap();
        let kind = words(inner.split(';').next().unwrap()).pop_first().unwrap();
        if kind == "notice" {
            actions = words(&inner[inner.find("action").unwrap()..]);
        }
        want.insert(kind, fields(inner));
    }
    assert_eq!(all(NoticeAction::ALL), actions);
    let entry_id = || "e".to_string();
    let states = [
        SessionState::Idle,
        SessionState::Arming { mode: Mode::Hold },
        SessionState::Listening { mode: Mode::HandsFree, started_at: 1, warn_limit: false },
        SessionState::Transcribing { mode: Mode::Command },
        SessionState::Polishing { mode: Mode::Hold },
        SessionState::Inserted { words: 1, entry_id: entry_id() },
        SessionState::Copied { text: "t".into(), entry_id: entry_id(), reason: CopiedReason::NoTextField },
        SessionState::Cancelled { can_undo: true },
        SessionState::Notice(Notice::new(NoticeCode::Busy, "m").action(NoticeAction::Retry).entry("e")),
    ];
    assert_eq!(states.len(), want.len());
    for s in states {
        let v = serde_json::to_value(&s).unwrap();
        let kind = v["kind"].as_str().unwrap().to_string();
        let want: Names = want[&kind].iter().map(|f| f.trim_end_matches('?').to_string()).collect();
        assert_eq!(json_fields(&v, &Names::new()), want, "{kind}");
        assert_eq!(serde_json::from_value::<SessionState>(v).unwrap(), s);
    }
    let bare = serde_json::to_value(SessionState::Notice(Notice::new(NoticeCode::Busy, "m"))).unwrap();
    assert!(bare.get("action").is_none() && bare.get("entryId").is_none());
}

#[test]
fn account_states_have_the_same_shape() {
    assert_eq!(all(AccountProvider::ALL), union("Provider"));
    let start = CONTRACT.find("type Account =").unwrap();
    let text = CONTRACT[start..].split("\ninterface").next().unwrap();
    let mut want = std::collections::BTreeMap::new();
    for part in text.split('{').skip(1) {
        let inner = part.split('}').next().unwrap();
        want.insert(words(inner.split(';').next().unwrap()).pop_first().unwrap(), fields(inner));
    }
    let provider = AccountProvider::Github;
    let states = [
        Account::Unavailable,
        Account::SignedOut,
        Account::InBrowser { provider },
        Account::CodeSent { provider, email: "e".into(), resend_at: 1, expires_at: 2, tries_left: 5 },
        Account::SignedIn { provider, email: "e".into(), name: "n".into(), since: 1 },
    ];
    assert_eq!(states.len(), want.len());
    for s in states {
        let v = serde_json::to_value(&s).unwrap();
        let state = v["state"].as_str().unwrap().to_string();
        assert_eq!(json_fields(&v, &Names::new()), want[&state], "{state}");
    }
}

#[test]
fn interfaces_have_the_same_fields() {
    check("Settings", Settings::default());
    check("Edit", Edit { kind: EditKind::Filler, from: "a".into(), to: "b".into(), at: Some(0) });
    check("Note", Note { id: "".into(), title: "".into(), body: "".into(), updated_at: 0, pinned: false });
    check("Snippet", Snippet { id: "".into(), trigger: "".into(), expansion: "".into(), created_at: 0 });
    check("AppError", AppError::new("a", "b"));
    check("UpdateInfo", UpdateInfo { current: "".into(), latest: None, newer: false, url: "".into() });
    let entry = r#"{"word":"x"}"#;
    check("DictionaryEntry", serde_json::from_str::<DictionaryEntry>(entry).unwrap());
    check(
        "Permissions",
        Permissions {
            microphone: MicPermission::Unknown,
            accessibility: AccessPermission::NotNeeded,
            platform: Platform::Windows,
            display_server: None,
        },
    );
    check(
        "Stats",
        Stats { total_words: 0, words_today: 0, average_wpm: 0, day_streak: 0, minutes_saved: 0, per_day: vec![] },
    );
    check(
        "HistoryEntry",
        HistoryEntry {
            id: "".into(), created_at: 0, raw: "".into(), text: "".into(), app: None, category: Category::Other,
            mode: Mode::Hold, duration_ms: 0, words: 0, model_id: "".into(), polished: false, status: Status::Ok,
            error: None, has_audio: false, edits: vec![],
        },
    );
    check(
        "Microphone",
        uttered_engine::Microphone { id: "".into(), name: "".into(), is_default: false, bluetooth: false },
    );
    let dir = tempfile::tempdir().unwrap();
    let models = uttered_engine::ModelStore::open(dir.path()).unwrap();
    check("ModelInfo", &models.list(None, None)[0]);
}

#[test]
fn the_default_shortcuts_are_those_of_the_contract() {
    let d = Shortcuts::default();
    for s in [&d.hold, &d.hands_free, &d.command, &d.paste_last, &d.cancel] {
        assert!(CONTRACT.contains(&format!("`{s}`")), "{s}");
    }
}
