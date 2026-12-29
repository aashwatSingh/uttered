//! Measures speech models on this computer.
//!
//! ```text
//! UTTERED_MODELS=/path cargo run --release -p uttered-engine --example bench -- [options]
//!   --models a,b      model ids (default: every one that is there)
//!   --speech FILE     lines of: set <tab> WAV path <tab> what is said
//!   --sets a,b        only these sets
//!   --conditions a,b  clean, noise, whisper, clipped, 8k, 44k, 48k, 96k, stereo
//!   --threads N       processor threads for the model
//!   --hints a,b       listen for these words
//!   --live a,b        time from key release to text for dictations of so many seconds
//!   --out FILE        writes every result as: model, condition, set, said, heard
//! ```
//!
//! `UTTERED_MODELS` holds either the folders the app makes or the folders of the
//! original archives.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use uttered_engine::*;

const MODELS: &[(&str, &str)] = &[
    ("parakeet-v2", "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8"),
    ("parakeet-ultra", "sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8"),
    ("parakeet-small", "sherpa-onnx-nemo-parakeet_tdt_transducer_110m-en-36000-int8"),
    ("whisper-turbo", "sherpa-onnx-whisper-turbo"),
    ("whisper-base-en", "sherpa-onnx-whisper-base.en"),
];

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| {
        args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
    };
    let list = |name: &str| -> Option<Vec<String>> {
        option(name).map(|v| v.split(',').map(str::to_string).collect())
    };
    let root = PathBuf::from(std::env::var("UTTERED_MODELS").unwrap_or_else(|_| "models".into()));
    let options = LoadOptions {
        threads: option("--threads").and_then(|n| n.parse().ok()),
        word_hints: option("--hints").is_some(),
    };
    let hints = Hints { words: list("--hints").unwrap_or_default(), language: None };
    let speech = option("--speech").map(|file| read_speech(Path::new(&file), list("--sets")));
    let conditions = list("--conditions").unwrap_or_else(|| {
        // Asking for times only should not take minutes.
        if option("--live").is_some() { vec![] } else { vec!["clean".into()] }
    });
    let mut out = option("--out").map(|p| std::fs::File::create(p).expect("cannot write --out"));

    for (id, folder) in MODELS {
        if list("--models").is_some_and(|wanted| !wanted.iter().any(|w| w == id)) {
            continue;
        }
        let Some(dir) = [root.join(id), root.join(folder)].into_iter().find(|d| d.is_dir()) else {
            continue;
        };
        let before = memory_mb();
        let started = Instant::now();
        let recognizer = load_with(&InstalledModel { id: id.to_string(), dir }, &options)?;
        let load = started.elapsed();
        let transcriber = Transcriber::new(recognizer)?;
        // The first run is slower. Do not count it.
        let _ = transcriber.transcribe(&vec![0.0; 16_000], &hints);
        transcriber.warm_up();
        println!("{id}: loaded in {} ms, {} MB of memory", load.as_millis(), memory_mb() - before);

        if let Some(speech) = &speech {
            for condition in &conditions {
                measure_accuracy(id, &transcriber, speech, condition, &hints, out.as_mut())?;
            }
            for seconds in list("--live").unwrap_or_default() {
                let seconds: f32 = seconds.parse().expect("--live takes seconds");
                for mid_word in [false, true] {
                    measure_live(&transcriber, speech, seconds, mid_word, &hints)?;
                }
            }
        }
    }
    Ok(())
}

struct Clip {
    set: String,
    path: PathBuf,
    said: String,
}

fn read_speech(file: &Path, sets: Option<Vec<String>>) -> Vec<Clip> {
    let text = std::fs::read_to_string(file).expect("cannot read --speech");
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            Some(Clip {
                set: parts.next()?.into(),
                path: parts.next()?.into(),
                said: parts.next()?.into(),
            })
        })
        .filter(|clip| sets.as_ref().is_none_or(|sets| sets.contains(&clip.set)))
        .collect()
}

fn measure_accuracy(
    id: &str,
    transcriber: &Transcriber,
    speech: &[Clip],
    condition: &str,
    hints: &Hints,
    mut out: Option<&mut std::fs::File>,
) -> Result<()> {
    let mut sets: BTreeMap<&str, (usize, usize, f64, f64)> = BTreeMap::new();
    for clip in speech {
        let pcm = spoil(read_wav(&clip.path)?, condition);
        let started = Instant::now();
        let heard = match transcriber.transcribe(&pcm, hints) {
            Ok(transcript) => transcript.text,
            Err(e) if e.kind() == ErrorKind::NothingHeard => String::new(),
            Err(e) => return Err(e),
        };
        let took = started.elapsed().as_secs_f64();
        let (wrong, words) = word_errors(&clip.said, &heard);
        let set = sets.entry(&clip.set).or_default();
        *set = (set.0 + wrong, set.1 + words, set.2 + pcm.len() as f64 / 16_000.0, set.3 + took);
        if let Some(out) = &mut out {
            let _ = writeln!(out, "{id}\t{condition}\t{}\t{}\t{heard}", clip.set, clip.said);
        }
    }
    for (set, (wrong, words, audio, took)) in sets {
        println!(
            "  {condition:8} {set:8} {:5.2}% of {words} words wrong, {:.0} s of audio at {:.3} of real time",
            100.0 * wrong as f64 / words as f64,
            audio,
            took / audio
        );
    }
    Ok(())
}

/// Plays speech into a real recorder at normal speed and times what comes after
/// the key goes up: just after the last word, as people do, or in the middle of
/// a word, which is the worst moment.
fn measure_live(
    transcriber: &Transcriber,
    speech: &[Clip],
    seconds: f32,
    mid_word: bool,
    hints: &Hints,
) -> Result<()> {
    let dir = std::env::temp_dir().join("uttered-bench");
    let mut waits = Vec::new();
    let mut clips = speech.iter().cycle();
    for _ in 0..5 {
        // Whole sentences with a short breath between them, until it is long enough.
        let mut pcm = Vec::new();
        while (pcm.len() as f32) < seconds * 16_000.0 {
            let Some(clip) = clips.next() else { return Ok(()) };
            pcm.extend(read_wav(&clip.path)?);
            pcm.extend((0..4_000).map(|i| ((i * 7_919) % 101) as f32 * 1e-5));
        }
        if mid_word {
            pcm.truncate((seconds * 16_000.0) as usize);
        }
        let length = Duration::from_secs_f32(pcm.len() as f32 / 16_000.0);
        let source = WavSource::from_samples(pcm, 16_000, 1, 1.0);
        let mut recorder =
            Recorder::with_source(Box::new(source), RecorderConfig::new(&dir), Arc::new(|_| {}));
        let live = transcriber.begin(hints.clone());
        recorder.start(Some(live.tap()))?;
        std::thread::sleep(length);
        let released = Instant::now();
        let recording = recorder.stop()?;
        let stopped = released.elapsed();
        let _ = live.finish();
        waits.push((released.elapsed(), stopped));
        recording.delete();
    }
    waits.sort();
    println!(
        "  {seconds:.0} s dictation, released {}: text after {} ms (best {}, worst {}), {} of them still recording",
        if mid_word { "in mid word" } else { "after the last word" },
        waits[2].0.as_millis(),
        waits[0].0.as_millis(),
        waits[4].0.as_millis(),
        waits[2].1.as_millis()
    );
    Ok(())
}

/// Makes good audio worse, the way real rooms and microphones do.
fn spoil(pcm: Vec<f32>, condition: &str) -> Vec<f32> {
    let gain = |pcm: Vec<f32>, by: f32| -> Vec<f32> {
        // As it would come back from a 16-bit microphone.
        pcm.iter().map(|s| (s * by * 32_768.0).round().clamp(-32_768.0, 32_767.0) / 32_768.0).collect()
    };
    let peak = pcm.iter().fold(1e-4f32, |p, s| p.max(s.abs()));
    match condition {
        "clean" => pcm,
        // Steady noise 15 dB below the speech.
        "noise" => {
            let rms = (pcm.iter().map(|s| s * s).sum::<f32>() / pcm.len().max(1) as f32).sqrt();
            let mut x = 1u32;
            let mut last = 0.0;
            pcm.iter()
                .map(|s| {
                    x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let white = (x >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
                    last = last * 0.7 + white * 0.3; // darker, like a fan
                    s + last * rms * 0.178 * 4.1
                })
                .collect()
        }
        // Peaks at -44 dB.
        "whisper" => gain(pcm, 0.006 / peak),
        // Twelve dB too loud.
        "clipped" => gain(pcm, 4.0 / peak),
        "8k" | "44k" | "48k" | "96k" | "stereo" => through_a_file(&pcm, condition),
        other => panic!("unknown condition {other}"),
    }
}

/// Writes a WAV in another format and reads it back, as a device would give it.
fn through_a_file(pcm: &[f32], condition: &str) -> Vec<f32> {
    let (rate, channels) = match condition {
        "8k" => (8_000u32, 1u16),
        "44k" => (44_100, 1),
        "48k" => (48_000, 1),
        "96k" => (96_000, 1),
        _ => (48_000, 2),
    };
    // Straight lines between samples are good enough here.
    let frames = (pcm.len() as f64 * f64::from(rate) / 16_000.0) as usize;
    let at = |i: usize| {
        let position = i as f64 * 16_000.0 / f64::from(rate);
        let (whole, part) = (position as usize, position.fract() as f32);
        let next = |k: usize| pcm.get(k).copied().unwrap_or(0.0);
        next(whole) * (1.0 - part) + next(whole + 1) * part
    };
    let mut wav = Vec::new();
    let size = (frames * 2 * usize::from(channels)) as u32;
    wav.extend(b"RIFF");
    wav.extend((size + 36).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(channels.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 2 * u32::from(channels)).to_le_bytes());
    wav.extend((2 * channels).to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(size.to_le_bytes());
    for i in 0..frames {
        for channel in 0..channels {
            // The second channel is half as loud, as in many headsets.
            let sample = at(i) / f32::from(channel + 1);
            wav.extend(((sample * 32_767.0) as i16).to_le_bytes());
        }
    }
    let path = std::env::temp_dir().join(format!("uttered-bench-{}.wav", std::process::id()));
    std::fs::write(&path, wav).expect("cannot write a temporary file");
    let pcm = read_wav(&path).expect("cannot read it back");
    let _ = std::fs::remove_file(&path);
    pcm
}

/// Words that were wrong, missing or added, and the number of words said.
fn word_errors(said: &str, heard: &str) -> (usize, usize) {
    let words = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .replace(['-', '/'], " ")
            .split_whitespace()
            .map(|w| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>())
            .filter(|w| !w.is_empty())
            .map(|w| if w == "mr" { "mister".into() } else { w })
            .collect()
    };
    let (said, heard) = (words(said), words(heard));
    let mut row: Vec<usize> = (0..=heard.len()).collect();
    for (i, a) in said.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, b) in heard.iter().enumerate() {
            let change = diagonal + usize::from(a != b);
            diagonal = row[j + 1];
            row[j + 1] = change.min(row[j] + 1).min(row[j + 1] + 1);
        }
    }
    (row[heard.len()], said.len())
}

/// Memory of this process that is not backed by a file.
fn memory_mb() -> i64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|l| l.strip_prefix("RssAnon:")).unwrap_or("0");
    line.split_whitespace().next().and_then(|n| n.parse::<i64>().ok()).unwrap_or(0) / 1024
}
