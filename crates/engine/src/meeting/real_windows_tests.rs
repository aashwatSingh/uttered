//! On a real Windows with one output device, such as a virtual sound card. They
//! are ignored otherwise:
//!
//! ```text
//! cargo test -p uttered-engine --lib -- --ignored --test-threads 1 real_windows_
//! ```
//!
//! Nothing else may play while they run. `real_windows_device_goes_away` needs
//! an administrator and the name of the device in `UTTERED_TEST_SOUND_CARD`, by
//! default `VB-Audio Virtual Cable`.

use super::*;
use crate::{Hints, InstalledModel};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Running {
    track: Track,
    clock: MeetingClock,
    events: Arc<Mutex<Vec<TrackEvent>>>,
    path: PathBuf,
    _dir: tempfile::TempDir,
}

fn record() -> Running {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("them.wav");
    let clock = MeetingClock::start();
    let events = Arc::<Mutex<Vec<TrackEvent>>>::default();
    let log = events.clone();
    let sink: TrackEvents = Arc::new(move |e| log.lock().unwrap().push(e));
    let track = Track::start(TrackSource::ComputerSound, &clock, TrackConfig::new(&path), sink)
        .unwrap_or_else(|e| panic!("could not record: {e}"));
    Running { track, clock, events, path, _dir: dir }
}

/// Plays samples in the format of the default output. Closes the stream at the
/// end, so that the device has nothing to play.
fn play(mut next: impl FnMut(f32) -> f32 + Send + 'static, length: Duration) {
    let device = cpal::default_host().default_output_device().expect("an output");
    let config = device.default_output_config().expect("its format");
    assert_eq!(config.sample_format(), cpal::SampleFormat::F32, "shared mode is always f32");
    let (channels, rate) = (config.channels() as usize, config.sample_rate() as f32);
    let mut frame = 0u64;
    let stream = device
        .build_output_stream(
            config.config(),
            move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                for samples in out.chunks_mut(channels) {
                    samples.fill(next(frame as f32 / rate));
                    frame += 1;
                }
            },
            |e| eprintln!("playing: {e}"),
            None,
        )
        .unwrap();
    stream.play().unwrap();
    std::thread::sleep(length);
}

fn tone(seconds: f32) -> f32 {
    (seconds * 440.0 * std::f32::consts::TAU).sin() * 0.3
}

/// The stretches with sound in them, in milliseconds.
fn loud(path: &Path) -> Vec<(u64, u64)> {
    let pcm = WavFile::open(path).unwrap().read(0, 1_000_000).unwrap();
    let mut found: Vec<(u64, u64)> = Vec::new();
    for (i, block) in pcm.chunks(160).enumerate() {
        let at = i as u64 * 10;
        if crate::gate::rms(block) > 0.02 {
            match found.last_mut() {
                Some(last) if at <= last.1 + 50 => last.1 = at + 10,
                _ => found.push((at, at + 10)),
            }
        }
    }
    eprintln!("sound at {found:?} of {} ms", pcm.len() / 16);
    found
}

/// Test B: while nothing plays, Windows gives nothing. The track has to be as
/// long as the clock says, on both sides of the silence.
#[test]
#[ignore]
fn real_windows_silence_is_filled() {
    let run = record();
    std::thread::sleep(Duration::from_secs(2));
    let first = run.clock.now_ms();
    play(tone, Duration::from_secs(3));
    std::thread::sleep(Duration::from_secs(5));
    let second = run.clock.now_ms();
    play(tone, Duration::from_secs(3));
    std::thread::sleep(Duration::from_secs(2));
    let now = run.clock.now_ms();
    let end = run.track.stop().unwrap();
    let parts = loud(&run.path);
    assert_eq!(parts.len(), 2, "{parts:?}");
    let (gap, real) = (parts[1].0 - parts[0].0, second - first);
    eprintln!("{real} ms between the two starts, {gap} ms in the file; starts late by {} and {} ms",
        parts[0].0 as i64 - first as i64, parts[1].0 as i64 - second as i64);
    assert!(gap.abs_diff(real) <= 100, "{gap} ms for {real} ms");
    assert!(end.duration_ms.abs_diff(now) <= 100, "{end:?} for {now} ms");
    assert!(run.events.lock().unwrap().iter().all(|e| matches!(e, TrackEvent::Piece(_))));
}

/// Test C: calls in Teams play like this, and recording single programs gives
/// nothing for them.
#[test]
#[ignore]
fn real_windows_sound_of_a_call_is_heard() {
    let run = record();
    std::thread::sleep(Duration::from_secs(1));
    play_as_a_call(Duration::from_secs(3)).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    run.track.stop().unwrap();
    let parts = loud(&run.path);
    let heard: u64 = parts.iter().map(|p| p.1 - p.0).sum();
    assert!((2_500..=3_500).contains(&heard), "{parts:?}");
}

fn play_as_a_call(length: Duration) -> windows::core::Result<()> {
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::*;
    // SAFETY: plain COM calls in the order that Windows asks for. The buffer is
    // only touched between getting and releasing it, in the size it has.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = all.GetDefaultAudioEndpoint(eRender, eCommunications)?;
        let client: IAudioClient2 = device.Activate(CLSCTX_ALL, None)?;
        client.SetClientProperties(&AudioClientProperties {
            cbSize: std::mem::size_of::<AudioClientProperties>() as u32,
            bIsOffload: false.into(),
            eCategory: AudioCategory_Communications,
            Options: AUDCLNT_STREAMOPTIONS_NONE,
        })?;
        let format = client.GetMixFormat()?;
        let (channels, rate, bits) = ((*format).nChannels, (*format).nSamplesPerSec, (*format).wBitsPerSample);
        assert_eq!(bits, 32, "the mix format is f32");
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 2_000_000, 0, format, None)?;
        CoTaskMemFree(Some(format.cast()));
        let render: IAudioRenderClient = client.GetService()?;
        let size = client.GetBufferSize()?;
        client.Start()?;
        let (began, mut frame) = (Instant::now(), 0u32);
        while began.elapsed() < length {
            let room = size - client.GetCurrentPadding()?;
            if room > 0 {
                let buffer = render.GetBuffer(room)?.cast::<f32>();
                let samples = std::slice::from_raw_parts_mut(buffer, room as usize * usize::from(channels));
                for out in samples.chunks_mut(usize::from(channels)) {
                    out.fill(tone(frame as f32 / rate as f32));
                    frame += 1;
                }
                render.ReleaseBuffer(room, 0)?;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        client.Stop()
    }
}

/// Test E: the output is switched off and on again in the middle.
#[test]
#[ignore]
fn real_windows_device_goes_away() {
    let card = std::env::var("UTTERED_TEST_SOUND_CARD").unwrap_or("VB-Audio Virtual Cable".into());
    let switch = |on: bool| {
        let verb = if on { "Enable" } else { "Disable" };
        let script = format!(
            "$ErrorActionPreference = 'Stop'; $d = @(Get-PnpDevice -Class MEDIA | Where-Object FriendlyName -like '*{card}*'); \
             if ($d.Count -eq 0) {{ throw 'no such sound card' }}; $d | {verb}-PnpDevice -Confirm:$false"
        );
        let done = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &script]).status().unwrap();
        assert!(done.success(), "{verb} {card}");
    };
    // Whatever happens, leave the card on.
    struct Restore<F: Fn(bool)>(F);
    impl<F: Fn(bool)> Drop for Restore<F> {
        fn drop(&mut self) {
            if std::thread::panicking() {
                (self.0)(true);
            }
        }
    }
    let restore = Restore(switch);
    let run = record();
    std::thread::sleep(Duration::from_secs(1));
    play(tone, Duration::from_secs(3));
    (restore.0)(false);
    let off = run.clock.now_ms();
    std::thread::sleep(Duration::from_secs(4));
    assert!(run.track.status().lost, "{:?} {:?}", run.track.status(), run.events.lock().unwrap());
    (restore.0)(true);
    let since = Instant::now();
    while run.track.status().lost {
        assert!(since.elapsed() < Duration::from_secs(20), "not found again");
        std::thread::sleep(Duration::from_millis(50));
    }
    let again = run.clock.now_ms();
    play(tone, Duration::from_secs(3));
    std::thread::sleep(Duration::from_secs(1));
    let now = run.clock.now_ms();
    let end = run.track.stop().unwrap();
    let parts = loud(&run.path);
    let events = run.events.lock().unwrap().clone();
    eprintln!("off at {off}, back at {again}: {events:?}");
    assert_eq!(parts.len(), 2, "{parts:?}");
    assert!(parts[1].0 + 500 >= again, "{parts:?}");
    assert!(end.duration_ms.abs_diff(now) <= 100, "{end:?} for {now} ms");
    assert!(events.iter().any(|e| matches!(e, TrackEvent::Lost { .. })));
    assert!(events.iter().any(|e| matches!(e, TrackEvent::Gap { .. })));
}

/// Half a minute of speech, out of the sound card and into words. The words are
/// only looked at when `UTTERED_TEST_MODEL` names the folder of a Parakeet
/// model that is called after its id, such as `parakeet-small`.
#[test]
#[ignore]
fn real_windows_speech_becomes_words() {
    let speech = crate::transcriber_tests::speech();
    let run = record();
    let (length, pause) = (speech.len() as f32 / 16_000.0, 2.0);
    let rounds = (30.0 / (length + pause)).ceil();
    let said = speech.clone();
    play(
        move |seconds| {
            let at = seconds % (length + pause);
            if seconds > rounds * (length + pause) { 0.0 } else { said.get((at * 16_000.0) as usize).copied().unwrap_or(0.0) }
        },
        Duration::from_secs_f32(rounds * (length + pause)),
    );
    std::thread::sleep(Duration::from_secs(1));
    run.track.stop().unwrap();
    let pieces: Vec<Piece> = run
        .events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| if let TrackEvent::Piece(p) = e { Some(p.clone()) } else { None })
        .collect();
    eprintln!("{} pieces: {:?}", pieces.len(), pieces.iter().map(|p| (p.from_ms, p.to_ms)).collect::<Vec<_>>());
    assert!(!pieces.is_empty());
    let Some(dir) = std::env::var_os("UTTERED_TEST_MODEL").map(PathBuf::from) else {
        return eprintln!("no model, so nothing was recognised");
    };
    let id = dir.file_name().unwrap().to_string_lossy().into_owned();
    let mut maker = LineMaker::load(&InstalledModel { id, dir }).unwrap();
    let mut wav = WavFile::open(&run.path).unwrap();
    let (began, mut text) = (Instant::now(), String::new());
    for piece in &pieces {
        for line in maker.lines(Side::Them, &mut wav, piece, &Hints::default()).unwrap() {
            eprintln!("{:>6} {:>6} {}", line.start_ms, line.end_ms, line.text);
            text.push_str(&line.text.to_lowercase());
        }
    }
    eprintln!("recognised in {} ms with one thread", began.elapsed().as_millis());
    let times = text.matches("young man").count();
    assert!(times as f32 >= rounds - 1.0, "{times} of {rounds}: {text}");
}
