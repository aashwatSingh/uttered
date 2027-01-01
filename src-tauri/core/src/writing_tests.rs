use super::*;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::{Duration, Instant};

fn lines() -> Vec<Line> {
    vec![Line { n: 7, side: Side::You, start_ms: 0, end_ms: 900, text: "It isn't \"easy\",\nis it?".into() }]
}

fn model() -> Installed {
    Installed { id: "writer-x".into(), name: "X".into(), file: "/models/x y/model.gguf".into() }
}

/// A program that does what `script` says, in place of the real one.
#[cfg(unix)]
fn pretend(script: &str) -> (tempfile::TempDir, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("writer");
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    (dir, path)
}

#[cfg(unix)]
fn run(script: &str) -> (std::result::Result<Written, WriteError>, Vec<f32>) {
    let (_dir, path) = pretend(script);
    let heard = Arc::new(Mutex::new(vec![]));
    let to = heard.clone();
    let w = start(Some(path), &model(), &lines(), move |p| to.lock().push(p));
    let result = w.wait();
    let heard = heard.lock().clone();
    (result, heard)
}

#[test]
#[cfg(unix)]
fn sends_the_transcript_in_one_line_and_returns_the_notes() {
    let (result, heard) = run(r#"read -r line
case "$line" in *'/models/x y/model.gguf'*'"n":7'*'"side":"you"'*'"startMs":0'*'\n'*) ;; *) exit 3;; esac
echo '{"kind":"reading"}'; echo '{"kind":"progress","done":0.5}'; echo 'nonsense'
echo '{"kind":"written","written":{"summary":["They met."],"decisions":[],"actions":[{"text":"Call","owner":"You","due":null,"from":[7]}],"questions":[]}}'"#);
    let w = result.unwrap();
    assert_eq!((w.summary.as_slice(), w.actions[0].owner.as_deref(), w.actions[0].from.as_slice()), (["They met.".to_string()].as_slice(), Some("You"), [7].as_slice()));
    assert_eq!(heard, [0.0, 0.5]);
}

#[test]
#[cfg(unix)]
fn every_way_to_fail_has_a_sentence() {
    for (script, part) in [
        (r#"read -r l; echo '{"kind":"failed","code":"memory"}'; exit 1"#, "memory"),
        (r#"read -r l; echo '{"kind":"failed","code":"model"}'; exit 1"#, "Download it again"),
        (r#"read -r l; echo '{"kind":"failed","code":"something new"}'"#, "unexpectedly"),
        // Killed by the system, for example for its memory.
        (r#"read -r l; echo '{"kind":"progress","done":0.5}'; kill -9 $$"#, "unexpectedly"),
        ("exit 0", "unexpectedly"),
    ] {
        let e = run(script).0.unwrap_err();
        assert!(!e.cancelled && e.message.contains(part), "{script}: {}", e.message);
    }
    let missing = start(None, &model(), &lines(), |_| {}).wait().unwrap_err();
    assert!(missing.message.contains("missing"));
    let gone = start(Some("/nowhere/writer".into()), &model(), &lines(), |_| {}).wait().unwrap_err();
    assert_eq!(gone.message, STOPPED);
}

#[test]
#[cfg(unix)]
fn cancel_ends_it_at_once_even_while_it_is_paused() {
    let (_dir, path) = pretend("read -r l; while :; do echo '{\"kind\":\"progress\",\"done\":0.1}'; sleep 0.02; done");
    let count = Arc::new(AtomicU32::new(0));
    let to = count.clone();
    let w = start(Some(path), &model(), &lines(), move |_| {
        to.fetch_add(1, SeqCst);
    });
    let moved = |from: u32, within: u64| {
        let end = Instant::now() + Duration::from_millis(within);
        while Instant::now() < end {
            if count.load(SeqCst) > from + 2 {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    };
    assert!(moved(0, 5_000));
    w.pause();
    w.pause();
    std::thread::sleep(Duration::from_millis(150));
    let still = count.load(SeqCst);
    assert!(!moved(still, 400), "halted");
    w.resume();
    assert!(moved(still, 5_000), "goes on");
    w.pause();
    let started = Instant::now();
    w.cancel();
    assert!(w.wait().unwrap_err().cancelled);
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn nothing_is_offered_without_the_program() {
    let dir = tempfile::tempdir().unwrap();
    let w = Writers::open(dir.path()).unwrap();
    if program().is_none() {
        assert!(w.list().is_empty());
    } else {
        assert_eq!(w.list().iter().filter(|w| w.recommended).count(), 1);
    }
    assert_eq!(w.ready("auto"), None);
    assert!(w.download("parakeet-v2", |_| {}, |ok| assert!(!ok)).is_ok(), "speech models are not in this list");
}
