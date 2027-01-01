//! The model store against a server that misbehaves in every way we know.

use crate::catalogue::{FileSpec, Kind, ModelSpec};
use crate::download::Patience;
use crate::store::{CancelToken, DownloadProgress, Health, ModelState, ModelStore, Phase};
use crate::unpack::hex;
use crate::{EngineError, ErrorKind};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FAST: Patience = Patience {
    attempts: 4,
    first_wait: Duration::from_millis(5),
    stall: Duration::from_millis(400),
};

/// Bytes that do not compress, the same every time.
fn noise(length: usize, seed: u32) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761) | 1;
    (0..length)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 24) as u8
        })
        .collect()
}

fn hash(bytes: &[u8]) -> &'static str {
    Box::leak(hex(&Sha256::digest(bytes)).into_boxed_str())
}

/// One archive entry, written byte by byte so that it can be as wrong as we like.
fn entry(path: &str, kind: tar::EntryType, link: &str, data: &[u8]) -> Vec<u8> {
    let mut header = tar::Header::new_ustar();
    header.as_mut_bytes()[..path.len()].copy_from_slice(path.as_bytes());
    header.as_mut_bytes()[157..157 + link.len()].copy_from_slice(link.as_bytes());
    header.set_entry_type(kind);
    header.set_mode(0o644);
    header.set_size(data.len() as u64);
    header.set_cksum();
    let mut out = header.as_bytes().to_vec();
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(512), 0);
    out
}

fn compress(entries: &[Vec<u8>]) -> Vec<u8> {
    let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
    for entry in entries {
        encoder.write_all(entry).unwrap();
    }
    encoder.write_all(&[0; 1024]).unwrap();
    encoder.finish().unwrap()
}

const FILE: tar::EntryType = tar::EntryType::Regular;

fn good_entries() -> Vec<Vec<u8>> {
    vec![
        entry("tiny/", tar::EntryType::Directory, "", b""),
        entry("tiny/weights.bin", FILE, "", &noise(300_000, 1)),
        entry("tiny/test_wavs/en.wav", FILE, "", &noise(5_000, 2)),
        entry("tiny/tokens.txt", FILE, "", b"a 0\nb 1\n"),
    ]
}

/// A catalogue with one model whose archive is `archive`.
fn catalogue(archive: &[u8], urls: &[String]) -> &'static [ModelSpec] {
    let urls: Vec<&'static str> =
        urls.iter().map(|u| &*Box::leak(u.clone().into_boxed_str())).collect();
    let files = vec![
        FileSpec { name: "weights.bin", bytes: 300_000, sha256: hash(&noise(300_000, 1)) },
        FileSpec { name: "tokens.txt", bytes: 8, sha256: hash(b"a 0\nb 1\n") },
    ];
    Box::leak(Box::new([ModelSpec {
        id: "tiny",
        name: "Tiny",
        description: "",
        languages: &["en"],
        urls: Box::leak(urls.into_boxed_slice()),
        archive_bytes: archive.len() as u64,
        archive_sha256: hash(archive),
        root: "tiny",
        files: Box::leak(files.into_boxed_slice()),
        kind: Kind::Parakeet { hotwords: false },
        max_seconds: 20.0,
        speed: 1,
        accuracy: 1,
        credit: "",
    }]))
}

/// What the server saw: the start of each `Range`, or `None` without one.
type Requests = Arc<Mutex<Vec<Option<u64>>>>;

/// Serves each request with `answer(number, range start, connection)`.
fn serve(
    answer: impl Fn(usize, Option<u64>, &mut TcpStream) + Send + Sync + 'static,
) -> (String, Requests) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/tiny.tar.bz2", listener.local_addr().unwrap());
    let requests: Requests = Arc::default();
    let seen = requests.clone();
    let answer = Arc::new(answer);
    std::thread::spawn(move || {
        for connection in listener.incoming() {
            let Ok(mut connection) = connection else { return };
            let mut range = None;
            for line in BufReader::new(connection.try_clone().unwrap()).lines() {
                let line = line.unwrap_or_default().to_lowercase();
                if let Some(value) = line.strip_prefix("range: bytes=") {
                    range = value.trim_end_matches('-').parse().ok();
                }
                if line.is_empty() {
                    break;
                }
            }
            let number = {
                let mut seen = seen.lock().unwrap();
                seen.push(range);
                seen.len()
            };
            let answer = answer.clone();
            std::thread::spawn(move || answer(number, range, &mut connection));
        }
    });
    (url, requests)
}

/// Answers properly, but sends at most `most` bytes before hanging up.
fn send(connection: &mut TcpStream, data: &[u8], range: Option<u64>, most: usize) {
    let from = range.unwrap_or(0) as usize;
    let head = if range.is_some() {
        format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{}\r\nContent-Length: {}\r\n\r\n",
            data.len() - 1,
            data.len(),
            data.len() - from
        )
    } else {
        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", data.len())
    };
    let _ = connection.write_all(head.as_bytes());
    let body = &data[from..];
    let _ = connection.write_all(&body[..body.len().min(most)]);
}

fn say(connection: &mut TcpStream, text: &str) {
    let _ = connection.write_all(text.as_bytes());
}

struct Run {
    store: ModelStore,
    dir: tempfile::TempDir,
    progress: Vec<DownloadProgress>,
    result: Result<(), EngineError>,
}

fn run(models: &'static [ModelSpec]) -> Run {
    run_in(tempfile::tempdir().unwrap(), models)
}

fn run_in(dir: tempfile::TempDir, models: &'static [ModelSpec]) -> Run {
    let store = ModelStore::with_catalogue(dir.path().into(), models, FAST).unwrap();
    let progress = Mutex::new(Vec::new());
    let result = store
        .download("tiny", &CancelToken::new(), &|p| progress.lock().unwrap().push(p))
        .map(|_| ());
    Run { store, dir, progress: progress.into_inner().unwrap(), result }
}

impl Run {
    fn kind(&self) -> Option<ErrorKind> {
        self.result.as_ref().err().map(|e| e.kind())
    }

    fn state(&self) -> ModelState {
        self.store.list(None, None)[0].state
    }

    /// Names in the store folder, without the downloads.
    fn left(&self) -> Vec<String> {
        let names = fs::read_dir(self.dir.path()).unwrap().flatten();
        let mut names: Vec<_> =
            names.map(|e| e.file_name().into_string().unwrap()).filter(|n| n != ".downloads").collect();
        names.sort();
        names
    }

    fn partials(&self) -> Vec<u64> {
        let dir = fs::read_dir(self.dir.path().join(".downloads")).unwrap();
        dir.flatten().map(|e| e.metadata().unwrap().len()).collect()
    }

    #[track_caller]
    fn assert_installed(&self) {
        assert_eq!(self.result, Ok(()));
        assert_eq!(self.state(), ModelState::Ready);
        assert_eq!(self.left(), ["tiny"]);
        assert!(self.partials().is_empty());
        let dir = self.store.installed("tiny").unwrap().dir;
        assert_eq!(fs::read(dir.join("weights.bin")).unwrap(), noise(300_000, 1));
        // Files the catalogue does not name are left out.
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
        assert_eq!(self.progress.last().unwrap().phase, Phase::Done);
    }

    #[track_caller]
    fn assert_nothing_installed(&self, kind: ErrorKind) {
        assert_eq!(self.kind(), Some(kind), "{:?}", self.result);
        assert_eq!(self.state(), ModelState::Absent);
        assert!(self.left().is_empty(), "{:?}", self.left());
        let last = self.progress.last().unwrap();
        assert_eq!(last.phase, Phase::Failed);
        assert!(last.error.is_some());
    }
}

#[test]
fn a_good_server_gives_a_ready_model() {
    let archive = compress(&good_entries());
    let data = archive.clone();
    let (url, requests) = serve(move |_, range, c| send(c, &data, range, usize::MAX));
    let run = run(catalogue(&archive, &[url]));
    run.assert_installed();
    assert_eq!(*requests.lock().unwrap(), [None]);
    let received: Vec<u64> =
        run.progress.iter().filter(|p| p.phase == Phase::Downloading).map(|p| p.received_bytes).collect();
    assert!(received.is_sorted(), "{received:?}");
    assert_eq!(*received.last().unwrap(), archive.len() as u64);

    // Asking again does not download again.
    let again = run.store.download("tiny", &CancelToken::new(), &|_| {});
    assert!(again.is_ok());
    assert_eq!(requests.lock().unwrap().len(), 1);
    run.store.delete("tiny").unwrap();
    assert_eq!(run.state(), ModelState::Absent);
}

#[test]
fn dropped_connections_are_picked_up_where_they_broke() {
    let archive = compress(&good_entries());
    let data = archive.clone();
    let (url, requests) = serve(move |_, range, c| send(c, &data, range, 60_000));
    run(catalogue(&archive, &[url])).assert_installed();
    let requests = requests.lock().unwrap();
    assert!(requests.len() >= 5, "{requests:?}");
    assert!(requests[1..].iter().all(|r| r.is_some_and(|from| from > 0)));
    assert!(requests[1..].is_sorted());
}

#[test]
fn a_server_without_range_support_starts_over() {
    let archive = compress(&good_entries());
    let data = archive.clone();
    let (url, _) = serve(move |n, _, c| send(c, &data, None, if n < 3 { 90_000 } else { usize::MAX }));
    run(catalogue(&archive, &[url])).assert_installed();
}

#[test]
fn a_server_that_sends_the_wrong_part_is_not_trusted() {
    let archive = compress(&good_entries());
    let data = archive.clone();
    let (url, requests) = serve(move |n, range, c| match (n, range) {
        (1, _) => send(c, &data, None, 90_000),
        // Claims to start elsewhere.
        (2, _) => send(c, &data, Some(5), usize::MAX),
        (_, range) => send(c, &data, range, usize::MAX),
    });
    run(catalogue(&archive, &[url])).assert_installed();
    assert_eq!(requests.lock().unwrap()[2], None, "must ask for everything again");
}

#[test]
fn a_changed_file_is_never_installed() {
    let archive = compress(&good_entries());
    let mut other = archive.clone();
    let middle = other.len() / 2;
    other[middle] ^= 0x10;
    let (url, _) = serve(move |_, range, c| send(c, &other, range, usize::MAX));
    let run = run(catalogue(&archive, &[url]));
    run.assert_nothing_installed(ErrorKind::BadDownload);
    assert!(run.partials().is_empty(), "a bad file must not be continued later");
}

#[test]
fn a_valid_archive_with_other_contents_is_never_installed() {
    // The files inside are right, but something else was added to the archive.
    let archive = compress(&good_entries());
    let mut entries = good_entries();
    entries.push(entry("tiny/extra.txt", FILE, "", b"surprise"));
    let other = compress(&entries);
    let mut models_archive = archive.clone();
    models_archive.resize(other.len(), 0); // same size, so only the hash can tell
    let (url, _) = serve(move |_, range, c| send(c, &other, range, usize::MAX));
    run(catalogue(&models_archive, &[url])).assert_nothing_installed(ErrorKind::BadDownload);
}

#[test]
fn a_file_of_another_size_stops_before_the_download() {
    let archive = compress(&good_entries());
    let (url, _) = serve(|_, _, c| {
        say(c, "HTTP/1.1 200 OK\r\nContent-Length: 999999999\r\n\r\n");
        std::thread::sleep(Duration::from_secs(5));
    });
    let started = Instant::now();
    run(catalogue(&archive, &[url])).assert_nothing_installed(ErrorKind::BadDownload);
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_truncated_download_is_kept_and_finished_next_time() {
    let archive = compress(&good_entries());
    let data = archive.clone();
    // Up to 100,000 bytes and never one more.
    let (url, _) = serve(move |_, range, c| {
        send(c, &data, range, 100_000 - range.unwrap_or(0) as usize);
    });
    let first = run(catalogue(&archive, &[url]));
    first.assert_nothing_installed(ErrorKind::Network);
    assert_eq!(first.partials(), [100_000]);

    // The app is restarted and the server is well again.
    let data = archive.clone();
    let (url, requests) = serve(move |_, range, c| send(c, &data, range, usize::MAX));
    run_in(first.dir, catalogue(&archive, &[url])).assert_installed();
    assert_eq!(*requests.lock().unwrap(), [Some(100_000)]);
}

#[test]
fn a_damaged_partial_file_leads_to_one_clean_start() {
    let archive = compress(&good_entries());
    let data = archive.clone();
    let (url, requests) = serve(move |_, range, c| send(c, &data, range, usize::MAX));
    let models = catalogue(&archive, &[url]);
    let dir = tempfile::tempdir().unwrap();
    let partial = format!("tiny-{}.part", &models[0].archive_sha256[..12]);
    fs::create_dir(dir.path().join(".downloads")).unwrap();
    let mut damaged = archive[..50_000].to_vec();
    damaged[20_000] ^= 1;
    fs::write(dir.path().join(".downloads").join(partial), damaged).unwrap();
    // Left by an older version of the app that knew another archive.
    fs::write(dir.path().join(".downloads/tiny-0123456789ab.part"), b"old").unwrap();
    run_in(dir, models).assert_installed();
    assert_eq!(*requests.lock().unwrap(), [Some(50_000), None]);
}

#[test]
fn a_complete_or_oversized_partial_file_is_handled() {
    let archive = compress(&good_entries());
    for extra in [0, 10] {
        let data = archive.clone();
        let (url, requests) = serve(move |_, range, c| send(c, &data, range, usize::MAX));
        let models = catalogue(&archive, &[url]);
        let dir = tempfile::tempdir().unwrap();
        let partial = format!("tiny-{}.part", &models[0].archive_sha256[..12]);
        fs::create_dir(dir.path().join(".downloads")).unwrap();
        let mut contents = archive.clone();
        contents.extend(vec![0; extra]);
        fs::write(dir.path().join(".downloads").join(partial), contents).unwrap();
        run_in(dir, models).assert_installed();
        assert_eq!(requests.lock().unwrap().len(), usize::from(extra > 0));
    }
}

#[test]
fn hostile_archives_are_refused() {
    use tar::EntryType as Type;
    let weights = || entry("tiny/weights.bin", FILE, "", &noise(300_000, 1));
    let tokens = || entry("tiny/tokens.txt", FILE, "", b"a 0\nb 1\n");
    let cases: Vec<(&str, Vec<Vec<u8>>)> = vec![
        ("parent folder", vec![entry("tiny/../../evil.txt", FILE, "", b"x"), weights(), tokens()]),
        ("absolute path", vec![entry("/tmp/uttered-evil.txt", FILE, "", b"x"), weights(), tokens()]),
        ("windows path", vec![entry("C:\\evil.txt", FILE, "", b"x"), weights(), tokens()]),
        ("backslash", vec![entry("tiny\\..\\..\\evil.txt", FILE, "", b"x"), weights(), tokens()]),
        ("symlink", vec![entry("tiny/tokens.txt", Type::Symlink, "/etc/passwd", b""), weights()]),
        ("hard link", vec![entry("tiny/tokens.txt", Type::Link, "../../evil", b""), weights()]),
        ("device", vec![entry("tiny/null", Type::Char, "", b""), weights(), tokens()]),
        ("same file twice", vec![weights(), tokens(), tokens()]),
        ("folder in place of a file", vec![entry("tiny/tokens.txt", Type::Directory, "", b""), weights()]),
        ("missing file", vec![weights()]),
        ("wrong size", vec![weights(), entry("tiny/tokens.txt", FILE, "", b"short")]),
        ("wrong contents", vec![weights(), entry("tiny/tokens.txt", FILE, "", b"a 0\nb 2\n")]),
        ("bomb", vec![entry("tiny/zeros", FILE, "", &vec![0; 80_000_000]), weights(), tokens()]),
        ("thousands of files", (0..1_100).map(|i| entry(&format!("tiny/{i}"), FILE, "", b"")).collect()),
        ("empty", vec![]),
    ];
    for (name, entries) in cases {
        let archive = compress(&entries);
        let data = archive.clone();
        // The archive hash matches: only the checks inside can refuse it.
        let (url, _) = serve(move |_, range, c| send(c, &data, range, usize::MAX));
        let run = run(catalogue(&archive, &[url]));
        assert_eq!(run.kind(), Some(ErrorKind::BadDownload), "{name}");
        assert!(run.left().is_empty(), "{name} left {:?}", run.left());
        let outside = run.dir.path().parent().unwrap();
        assert!(!outside.join("evil.txt").exists() && !Path::new("/tmp/uttered-evil.txt").exists());
    }
    // Not an archive at all.
    let junk = noise(100_000, 4);
    let data = junk.clone();
    let (url, _) = serve(move |_, range, c| send(c, &data, range, usize::MAX));
    run(catalogue(&junk, &[url])).assert_nothing_installed(ErrorKind::BadDownload);
}

#[test]
fn cancel_works_at_once_and_keeps_the_partial_file() {
    let archive = compress(&good_entries());
    let data = archive.clone();
    let (url, _) = serve(move |_, range, c| {
        send(c, &data, range, 50_000);
        std::thread::sleep(Duration::from_secs(20)); // the line goes quiet
    });
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::with_catalogue(
        dir.path().into(),
        catalogue(&archive, &[url]),
        Patience { stall: Duration::from_secs(20), ..FAST },
    )
    .unwrap();
    let cancel = CancelToken::new();
    let phases = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        let download = scope.spawn(|| {
            store.download("tiny", &cancel, &|p| phases.lock().unwrap().push(p.phase))
        });
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(store.list(None, None)[0].state, ModelState::Downloading);

        // Everything else is refused meanwhile and does not disturb it.
        let second = store.download("tiny", &CancelToken::new(), &|_| panic!("no progress here"));
        assert_eq!(second.unwrap_err().kind(), ErrorKind::Busy);
        assert_eq!(store.delete("tiny").unwrap_err().kind(), ErrorKind::Busy);

        let asked = Instant::now();
        cancel.cancel();
        assert_eq!(download.join().unwrap().unwrap_err().kind(), ErrorKind::Cancelled);
        assert!(asked.elapsed() < Duration::from_secs(1), "{:?}", asked.elapsed());
    });
    assert_eq!(*phases.lock().unwrap().last().unwrap(), Phase::Cancelled);
    assert_eq!(store.list(None, None)[0].state, ModelState::Absent);
    let partial = fs::read_dir(dir.path().join(".downloads")).unwrap().next().unwrap().unwrap();
    assert_eq!(partial.metadata().unwrap().len(), 50_000);
}

#[test]
fn a_silent_server_is_given_up_and_tried_again() {
    let archive = compress(&good_entries());
    let data = archive.clone();
    let (url, _) = serve(move |n, range, c| {
        if n == 1 {
            std::thread::sleep(Duration::from_secs(10)); // never answers
        } else {
            send(c, &data, range, usize::MAX);
        }
    });
    let started = Instant::now();
    run(catalogue(&archive, &[url])).assert_installed();
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[test]
fn server_errors_are_retried_and_missing_files_are_not() {
    let archive = compress(&good_entries());
    let data = archive.clone();
    let (flaky, _) = serve(move |n, range, c| match n {
        1 => say(c, "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n"),
        2 => say(c, "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\n\r\n"),
        3 => say(c, "complete nonsense\r\n\r\n"),
        _ => send(c, &data, range, usize::MAX),
    });
    run(catalogue(&archive, &[flaky.clone()])).assert_installed();

    let (gone, requests) =
        serve(|_, _, c| say(c, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"));
    run(catalogue(&archive, &[gone.clone()])).assert_nothing_installed(ErrorKind::Network);
    assert_eq!(requests.lock().unwrap().len(), 1);
    // A second address helps.
    run(catalogue(&archive, &[gone, flaky])).assert_installed();
}

#[test]
fn redirects_are_followed() {
    let archive = compress(&good_entries());
    let data = archive.clone();
    let (real, requests) = serve(move |_, range, c| send(c, &data, range, 150_000));
    let (front, _) = serve(move |_, _, c| {
        say(c, &format!("HTTP/1.1 302 Found\r\nLocation: {real}\r\nContent-Length: 0\r\n\r\n"));
    });
    run(catalogue(&archive, &[front])).assert_installed();
    // GitHub sends every download on to another host; the range must go along.
    assert!(requests.lock().unwrap()[1].is_some());
}

#[test]
fn a_hotel_login_page_is_recognised() {
    let archive = compress(&good_entries());
    let (url, _) = serve(|_, _, c| {
        say(c, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: 5\r\n\r\nhello");
    });
    let run = run(catalogue(&archive, &[url]));
    run.assert_nothing_installed(ErrorKind::Network);
    let error = run.result.unwrap_err();
    assert!(error.message().contains("Sign in to the network"), "{error}");
}

#[test]
fn no_server_at_all_is_a_network_error() {
    let archive = compress(&good_entries());
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let run = run(catalogue(&archive, &[format!("http://127.0.0.1:{port}/x")]));
    run.assert_nothing_installed(ErrorKind::Network);
    let error = run.result.unwrap_err();
    assert!(error.message().contains("internet connection"), "{error}");
}

#[test]
fn an_unknown_host_and_a_silent_one_give_the_same_advice() {
    let archive = compress(&good_entries());
    let (silent, _) = serve(|_, _, _| std::thread::sleep(Duration::from_secs(5)));
    for url in ["http://no-such-host.invalid/x".to_string(), silent] {
        let error = run(catalogue(&archive, &[url])).result.unwrap_err();
        assert!(error.message().contains("internet connection"), "{error}");
    }
}

#[test]
fn works_inside_an_async_runtime() {
    let archive = compress(&good_entries());
    let data = archive.clone();
    let (url, _) = serve(move |_, range, c| send(c, &data, range, usize::MAX));
    let models = catalogue(&archive, &[url]);
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    runtime.block_on(async { run(models).assert_installed() });
}

#[test]
fn damage_is_noticed_and_repaired() {
    let archive = compress(&good_entries());
    let data = archive.clone();
    let (url, _) = serve(move |_, range, c| send(c, &data, range, usize::MAX));
    let models = catalogue(&archive, &[url]);
    let run = run(models);
    run.assert_installed();
    let dir = run.store.installed("tiny").unwrap().dir;
    let repair = |run: &Run| {
        assert_eq!(run.state(), ModelState::Broken);
        assert_eq!(run.store.installed("tiny").unwrap_err().kind(), ErrorKind::ModelFailed);
        run.store.download("tiny", &CancelToken::new(), &|_| {}).unwrap();
        run.assert_installed();
    };

    fs::write(dir.join("weights.bin"), b"cut short").unwrap();
    repair(&run);
    fs::remove_file(dir.join("tokens.txt")).unwrap();
    repair(&run);
    run.store.mark_broken("tiny");
    repair(&run);

    // Same size, other bytes: only seen after the app died while opening it.
    let mut weights = noise(300_000, 1);
    weights[1_000] ^= 1;
    fs::write(dir.join("weights.bin"), &weights).unwrap();
    std::mem::forget(crate::store::Opening::begin(&models[0], &dir).unwrap());
    let error = crate::store::Opening::begin(&models[0], &dir).err().unwrap();
    assert_eq!(error.kind(), ErrorKind::ModelFailed);
    repair(&run);
    drop(crate::store::Opening::begin(&models[0], &dir).unwrap());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "no mark stays behind");
}

#[test]
fn unfinished_installations_are_cleared_at_start() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join(".unpack-tiny/x")).unwrap();
    fs::create_dir_all(dir.path().join(".old-tiny")).unwrap();
    fs::create_dir_all(dir.path().join("something else")).unwrap();
    let models = catalogue(b"", &[]);
    ModelStore::with_catalogue(dir.path().into(), models, FAST).unwrap();
    let left: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, ["something else"]);
}

#[test]
fn works_in_a_folder_with_accents_and_a_long_name() {
    let archive = compress(&good_entries());
    let data = archive.clone();
    let (url, _) = serve(move |_, range, c| send(c, &data, range, usize::MAX));
    let outer = tempfile::tempdir().unwrap();
    let deep = outer.path().join("Zoë Müller 日本").join("x".repeat(120)).join("y".repeat(120));
    let store = ModelStore::with_catalogue(deep, catalogue(&archive, &[url]), FAST).unwrap();
    store.download("tiny", &CancelToken::new(), &|_| {}).unwrap();
    assert_eq!(store.list(Some("tiny"), None)[0].state, ModelState::Ready);
    store.delete("tiny").unwrap();
}

#[test]
fn unknown_models_are_errors_everywhere() {
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::open(dir.path()).unwrap();
    assert_eq!(store.installed("nope").unwrap_err().kind(), ErrorKind::ModelMissing);
    assert!(store.delete("nope").is_err());
    assert!(store.download("nope", &CancelToken::new(), &|_| {}).is_err());
    store.mark_broken("nope");
    let list = store.list(Some("parakeet-v2"), Some("en-US"));
    assert!(list.iter().all(|m| m.state == ModelState::Absent));
    assert_eq!(list.iter().filter(|m| m.recommended).count(), 1);
    assert_eq!(list.iter().filter(|m| m.active).count(), 1);
}

/// A store with the model `tiny` put on disk by hand.
fn on_disk() -> (ModelStore, tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::with_catalogue(dir.path().into(), catalogue(b"", &[]), FAST).unwrap();
    let model = dir.path().join("tiny");
    fs::create_dir(&model).unwrap();
    fs::write(model.join("weights.bin"), noise(300_000, 1)).unwrap();
    fs::write(model.join("tokens.txt"), b"a 0\nb 1\n").unwrap();
    (store, dir, model)
}

fn flip(model: &Path) {
    let mut weights = noise(300_000, 1);
    weights[200_000] ^= 1;
    fs::write(model.join("weights.bin"), weights).unwrap();
}

#[test]
fn a_check_tells_good_damaged_and_missing_files_apart() {
    let (store, _dir, model) = on_disk();
    assert_eq!(store.check("tiny"), Health::Intact);
    assert!(!model.join(".broken").exists());

    flip(&model);
    assert_eq!(store.check("tiny"), Health::Damaged, "same size, other bytes");
    assert_eq!(store.list(None, None)[0].state, ModelState::Broken);

    let (store, _dir, model) = on_disk();
    fs::remove_file(model.join("tokens.txt")).unwrap();
    assert_eq!(store.check("tiny"), Health::Damaged);
    assert!(model.join(".broken").exists());
}

#[test]
fn an_old_mistaken_mark_is_cleared_and_a_real_one_stays() {
    let (store, _dir, model) = on_disk();
    // What version 0.1.0 wrote after any failed load.
    fs::write(model.join(".broken"), b"").unwrap();
    assert_eq!(store.unconfirmed_marks(), ["tiny"]);
    assert_eq!(store.list(None, None)[0].state, ModelState::Broken);
    assert_eq!(store.check("tiny"), Health::Intact);
    assert_eq!(store.list(None, None)[0].state, ModelState::Ready);
    assert!(store.unconfirmed_marks().is_empty());

    flip(&model);
    fs::write(model.join(".broken"), b"").unwrap();
    assert_eq!(store.check("tiny"), Health::Damaged);
    assert_eq!(store.list(None, None)[0].state, ModelState::Broken);
    assert!(store.unconfirmed_marks().is_empty(), "looked at once, not at every start");
}

#[test]
fn a_file_that_crashed_the_library_stays_refused() {
    let (store, _dir, model) = on_disk();
    let spec = &catalogue(b"", &[])[0];
    flip(&model);
    std::mem::forget(crate::store::Opening::begin(spec, &model).unwrap());
    assert!(crate::store::Opening::begin(spec, &model).is_err());
    assert!(store.unconfirmed_marks().is_empty());
    assert_eq!(store.check("tiny"), Health::Damaged);
    assert_eq!(store.installed("tiny").unwrap_err().kind(), ErrorKind::ModelFailed);
}

#[test]
fn unchanged_files_are_hashed_only_once() {
    let (store, _dir, model) = on_disk();
    let blocks = std::cell::Cell::new(0);
    let count = || blocks.set(blocks.get() + 1);
    assert_eq!(store.check_with("tiny", &count), Health::Intact);
    let first = blocks.replace(0);
    assert!(first > 0);
    assert_eq!(store.check_with("tiny", &count), Health::Intact);
    assert_eq!(blocks.get(), 0);
    fs::write(model.join("tokens.txt"), b"a 0\nb 2\n").unwrap();
    let time = std::time::SystemTime::now() + Duration::from_secs(5);
    fs::File::options().write(true).open(model.join("tokens.txt")).unwrap().set_modified(time).unwrap();
    assert_eq!(store.check_with("tiny", &count), Health::Damaged);
}

#[test]
fn only_one_check_runs_at_a_time() {
    let (store, _dir, _model) = on_disk();
    let inner = std::cell::Cell::new(None);
    store.check_with("tiny", &|| {
        assert!(store.checking("tiny"));
        inner.set(Some(store.check("tiny")));
    });
    assert_eq!(inner.get(), Some(Health::Unknown));
    assert!(!store.checking("tiny"));
}

#[test]
fn deleting_stops_a_check_and_nothing_is_written_after() {
    let (store, _dir, model) = on_disk();
    flip(&model);
    let blocks = std::cell::Cell::new(0);
    let health = store.check_with("tiny", &|| {
        blocks.set(blocks.get() + 1);
        if blocks.get() == 1 {
            store.delete("tiny").unwrap();
        }
    });
    assert_eq!(health, Health::Unknown);
    assert_eq!(blocks.get(), 1, "gave up at once");
    assert!(!model.exists());
}

#[test]
fn downloading_again_stops_a_check() {
    let archive = compress(&good_entries());
    let data = archive.clone();
    let (url, _) = serve(move |_, range, c| send(c, &data, range, usize::MAX));
    let run = run(catalogue(&archive, &[url]));
    let dir = run.store.installed("tiny").unwrap().dir;
    // Right sizes, wrong bytes: the check has to read to find out.
    flip(&dir);
    // As in the app, the check has a thread of its own. It holds its file open
    // until the download has stopped it: Windows cannot replace the folder before.
    let (reading, is_reading) = std::sync::mpsc::channel();
    let health = std::thread::scope(|scope| {
        let check = scope.spawn(|| {
            run.store.check_with("tiny", &|| {
                let _ = reading.send(());
                let end = Instant::now() + Duration::from_secs(20);
                while run.store.checking("tiny") && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(1));
                }
            })
        });
        is_reading.recv().unwrap();
        run.store.mark_broken("tiny");
        run.store.download("tiny", &CancelToken::new(), &|_| {}).unwrap();
        check.join().unwrap()
    });
    assert_eq!(health, Health::Unknown);
    assert!(!dir.join(".broken").exists(), "the old check must not mark the new files");
    assert_eq!(fs::read(dir.join("weights.bin")).unwrap(), noise(300_000, 1));
}

#[test]
fn a_marked_model_that_is_fine_is_not_fetched_again() {
    let (store, _dir, model) = on_disk();
    fs::write(model.join(".broken"), b"").unwrap();
    // This catalogue has no address to download from.
    store.download("tiny", &CancelToken::new(), &|_| {}).unwrap();
    assert_eq!(store.list(None, None)[0].state, ModelState::Ready);
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_proves_nothing() {
    let (store, _dir, model) = on_disk();
    let tokens = model.join("tokens.txt");
    fs::remove_file(&tokens).unwrap();
    // A link to itself: opening fails, and not with "not found".
    std::os::unix::fs::symlink(&tokens, &tokens).unwrap();
    assert_eq!(store.check("tiny"), Health::Unknown);
    assert!(!model.join(".broken").exists());
}

/// A model that is one plain file, like those that write meeting notes.
fn plain(data: &[u8], urls: &[String]) -> &'static [ModelSpec] {
    let urls: Vec<&'static str> = urls.iter().map(|u| &*Box::leak(u.clone().into_boxed_str())).collect();
    let bytes = data.len() as u64;
    Box::leak(Box::new([ModelSpec {
        id: "tiny",
        name: "Tiny",
        description: "",
        languages: &["en"],
        urls: Box::leak(urls.into_boxed_slice()),
        archive_bytes: bytes,
        archive_sha256: hash(data),
        root: "",
        files: Box::leak(Box::new([FileSpec { name: crate::writers::WRITER_FILE, bytes, sha256: hash(data) }])),
        kind: Kind::Writer,
        max_seconds: 0.0,
        speed: 1,
        accuracy: 1,
        credit: "",
    }]))
}

#[test]
fn a_plain_file_is_checked_and_put_in_place() {
    let data = noise(700_000, 3);
    let sent = data.clone();
    // The connection breaks on the way.
    let (url, requests) = serve(move |_, range, c| send(c, &sent, range, 300_000));
    let run = run(plain(&data, &[url]));
    assert_eq!(run.result, Ok(()));
    assert_eq!((run.state(), run.left(), run.partials()), (ModelState::Ready, vec!["tiny".into()], vec![]));
    let file = run.store.installed("tiny").unwrap().dir.join(crate::writers::WRITER_FILE);
    assert!(fs::read(&file).unwrap() == data);
    assert!(requests.lock().unwrap().iter().any(Option::is_some), "it went on where it broke");

    // Damage on the disk is found, and the next download repairs it.
    let mut spoilt = data.clone();
    spoilt[500_000] ^= 1;
    fs::write(&file, spoilt).unwrap();
    assert_eq!(run.store.check("tiny"), Health::Damaged);
    assert_eq!(run.state(), ModelState::Broken);
    assert!(run.store.download("tiny", &CancelToken::new(), &|_| {}).is_ok());
    assert_eq!(run.state(), ModelState::Ready);
    fs::OpenOptions::new().write(true).open(&file).unwrap().set_len(1_000).unwrap();
    assert!(run.store.installed("tiny").is_err(), "half a file is no model");
}

#[test]
fn a_plain_file_with_other_contents_is_never_installed() {
    let (data, mut other) = (noise(200_000, 3), noise(200_000, 3));
    other[150_000] ^= 1;
    let (url, _) = serve(move |_, range, c| send(c, &other, range, usize::MAX));
    run(plain(&data, &[url])).assert_nothing_installed(ErrorKind::BadDownload);
}
