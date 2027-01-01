//! Records a meeting from two WAV files as if it were live, and writes down what
//! was said. For measurements.
//!
//! ```text
//! UTTERED_MODELS=/path cargo run --release -p uttered-engine --example meeting -- \
//!   --you you.wav --them them.wav [--model parakeet-v2] [--speed 4] [--out lines.json]
//! ```
//!
//! Each side is a mono WAV of its own, both from the same moment on. At a speed
//! of 1 it takes as long as the meeting did.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uttered_engine::*;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let speed = option("--speed").map_or(1.0, |s| s.parse().expect("--speed takes a number"));
    let id = option("--model").unwrap_or("parakeet-v2".into());
    let root = PathBuf::from(std::env::var("UTTERED_MODELS").unwrap_or_else(|_| "models".into()));
    let dir = tempfile::tempdir().expect("a temporary folder");
    let sides = [(Side::You, option("--you").expect("--you FILE")), (Side::Them, option("--them").expect("--them FILE"))];

    let clock = MeetingClock::at_speed(speed);
    // Pieces with the moment at which they were handed out.
    let queue = Arc::<Mutex<VecDeque<(Side, Piece, u64)>>>::default();
    let mut tracks = Vec::new();
    let mut length = 0;
    for (side, path) in &sides {
        length = length.max(WavFile::open(path)?.duration_ms());
        let (queue, clock2, side) = (queue.clone(), clock.clone(), *side);
        let events: TrackEvents = Arc::new(move |event| match event {
            TrackEvent::Piece(piece) => queue.lock().unwrap().push_back((side, piece, clock2.now_ms())),
            other => println!("{side:?}: {other:?}"),
        });
        let config = TrackConfig::new(dir.path().join(format!("{side:?}.wav")));
        tracks.push(Track::start(TrackSource::File { path: path.into() }, &clock, config, events)?);
    }

    let began = Instant::now();
    let mut maker = LineMaker::load(&InstalledModel { dir: model(&root, &id), id })?;
    println!("model loaded in {} ms", began.elapsed().as_millis());
    let mut files = [WavFile::open(dir.path().join("You.wav"))?, WavFile::open(dir.path().join("Them.wav"))?];
    let (mut lines, mut waits, mut busy) = (Vec::new(), Vec::new(), Duration::ZERO);
    let mut tracks = Some(tracks);
    loop {
        if clock.now_ms() > length + 2_000 {
            for track in tracks.take().into_iter().flatten() {
                println!("{:?}", track.stop()?);
            }
        }
        let Some((side, piece, out)) = queue.lock().unwrap().pop_front() else {
            if tracks.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        let started = Instant::now();
        for line in maker.lines(side, &mut files[side as usize], &piece, &Hints::default())? {
            lines.push((side, line));
        }
        busy += started.elapsed();
        waits.push(clock.now_ms().saturating_sub(out));
    }

    lines.sort_by_key(|(_, line)| line.start_ms);
    let mut check = EchoCheck::default();
    lines.iter().filter(|(side, _)| *side == Side::Them).for_each(|(_, line)| check.them(line));
    let echoes = lines.iter().filter(|(side, line)| *side == Side::You && check.you(line)).count();
    waits.sort_unstable();
    println!(
        "{} lines from {} pieces of {} s; recognition took {:.1} s; longest wait {} ms; {echoes} lines match the other side, loudspeakers: {}; {}",
        lines.len(),
        waits.len(),
        length / 1_000,
        busy.as_secs_f64(),
        waits.last().copied().unwrap_or(0),
        check.proven(),
        memory(),
    );
    if let Some(out) = option("--out") {
        let all: Vec<_> = lines
            .iter()
            .map(|(side, l)| {
                let side = if *side == Side::You { "you" } else { "them" };
                serde_json::json!({ "side": side, "start_ms": l.start_ms, "end_ms": l.end_ms, "text": l.text })
            })
            .collect();
        std::fs::write(out, serde_json::to_string_pretty(&all).expect("JSON")).expect("cannot write --out");
    }
    Ok(())
}

/// The app's own folder, or the one of the original archive.
fn model(root: &Path, id: &str) -> PathBuf {
    let archive = match id {
        "parakeet-v2" => "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8",
        "parakeet-ultra" => "sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8",
        _ => "sherpa-onnx-nemo-parakeet_tdt_transducer_110m-en-36000-int8",
    };
    [root.join(id), root.join(archive)].into_iter().find(|d| d.is_dir()).expect("the model is not there")
}

/// Memory of this process, where the system says so.
fn memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let of = |key: &str| status.lines().find_map(|l| l.strip_prefix(key)).unwrap_or("").trim().to_string();
    format!("own memory {}, of files {}", of("RssAnon:"), of("RssFile:"))
}
