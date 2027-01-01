//! On a real Windows with one output device, such as a virtual sound card. They
//! are ignored otherwise:
//!
//! ```text
//! cargo test -p uttered-engine --lib -- --ignored --test-threads 1 real_windows_
//! ```
//!
//! Nothing else may play while they run. The two in which the sound goes away
//! need an administrator. They put everything back, also when they fail.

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

const PLAY_FOR: &str = "UTTERED_TEST_PLAY_MS";

/// Another program that plays, for [`play_elsewhere`]. Does nothing by itself.
#[test]
#[ignore]
fn helper_plays() {
    if let Ok(ms) = std::env::var(PLAY_FOR) {
        play(tone, Duration::from_millis(ms.parse().unwrap()));
    }
}

/// Plays from another program, as a meeting app does.
fn play_elsewhere(length: Duration) {
    let done = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "meeting::real_windows_tests::helper_plays"])
        .env(PLAY_FOR, length.as_millis().to_string())
        .status()
        .unwrap();
    assert!(done.success(), "the other program could not play");
}

/// Runs something at the end, whatever happens before.
struct Afterwards<F: Fn()>(F);

impl<F: Fn()> Drop for Afterwards<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

fn wait_for(what: &str, longest: Duration, ready: impl Fn() -> bool) {
    let since = Instant::now();
    while !ready() {
        assert!(since.elapsed() < longest, "{what}: not within {longest:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Ids of the outputs that Windows offers now.
fn outputs() -> Vec<String> {
    super::inputs::Inputs::find(&mut super::outputs::Outputs).expect("Windows says what is there").there
}

/// Checks a recording in which sound was played at these moments, the last time
/// after a trouble.
fn check(run: Running, played: &[u64], late: u64) -> Vec<TrackEvent> {
    std::thread::sleep(Duration::from_secs(1));
    let now = run.clock.now_ms();
    let end = run.track.stop().unwrap();
    let mut parts = loud(&run.path);
    // A card that is switched on or off gives what was left in its buffer,
    // about 50 ms of it. Nothing was played at that moment.
    parts.retain(|(from, to)| to - from >= 200);
    let events = run.events.lock().unwrap().clone();
    eprintln!("played from {played:?}, ended at {now}: {events:?}");
    assert_eq!(parts.len(), played.len(), "{parts:?}");
    for (part, from) in parts.iter().zip(played) {
        assert!((*from..from + late).contains(&part.0), "{parts:?}");
    }
    assert!(end.duration_ms.abs_diff(now) <= 100, "{end:?} for {now} ms");
    events
}

/// Test E: the sound service stops and starts again, and every stream is dead.
#[test]
#[ignore]
fn real_windows_sound_service_restarts() {
    let service = |verb: &str| {
        let script = format!("$ErrorActionPreference = 'Stop'; {verb}-Service Audiosrv");
        let done = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &script]).status().unwrap();
        assert!(done.success(), "{verb} the sound service");
    };
    let _back = Afterwards(|| {
        let _ = std::process::Command::new("net").args(["start", "Audiosrv"]).output();
    });
    let run = record();
    std::thread::sleep(Duration::from_secs(1));
    let first = run.clock.now_ms();
    play_elsewhere(Duration::from_secs(3));
    service("Stop");
    eprintln!("stopped at {}: {:?}", run.clock.now_ms(), run.track.status());
    std::thread::sleep(Duration::from_secs(3));
    service("Start");
    wait_for("the sound is back", Duration::from_secs(20), || {
        cpal::default_host().default_output_device().is_some_and(|d| d.default_output_config().is_ok())
    });
    let again = run.clock.now_ms();
    play_elsewhere(Duration::from_secs(6));
    // The other program needs a moment to start, and a dead stream is noticed
    // after one or two looks.
    check(run, &[first, again], 4_000);
}

/// An output is switched off in the sound settings, as if it was unplugged.
/// While there is another one, it takes over and nothing is missing. Without any
/// output there is a gap.
#[test]
#[ignore]
fn real_windows_output_is_switched_off_and_on() {
    let default = cpal::default_host().default_output_device().and_then(|d| d.id().ok()).expect("an output").id().to_string();
    let mut all = outputs();
    eprintln!("outputs: {all:?}, default {default}");
    assert!(all.contains(&default));
    all.retain(|id| *id != default);
    all.insert(0, default.clone());
    let _back = Afterwards(|| all.iter().for_each(|id| drop(show_output(id, true))));
    let switch_off = |id: &String| {
        show_output(id, false).unwrap();
        wait_for("Windows takes the output off its list", Duration::from_secs(5), || !outputs().contains(id));
    };

    let run = record();
    std::thread::sleep(Duration::from_secs(1));
    let mut played = vec![run.clock.now_ms()];
    play_elsewhere(Duration::from_secs(3));
    switch_off(&default);
    if all.len() > 1 {
        std::thread::sleep(Duration::from_secs(2));
        assert!(!run.track.status().lost, "another output is there");
        played.push(run.clock.now_ms());
        play_elsewhere(Duration::from_secs(3));
        assert!(run.events.lock().unwrap().iter().all(|e| matches!(e, TrackEvent::Piece(_))));
        all[1..].iter().for_each(switch_off);
    }
    wait_for("the loss is noticed", Duration::from_secs(10), || run.track.status().lost);
    all.iter().for_each(|id| show_output(id, true).unwrap());
    wait_for("an output is found again", Duration::from_secs(20), || !run.track.status().lost);
    std::thread::sleep(Duration::from_secs(2));
    played.push(run.clock.now_ms());
    play_elsewhere(Duration::from_secs(4));
    let events = check(run, &played, 3_000);
    assert!(events.iter().any(|e| matches!(e, TrackEvent::Lost { .. })));
    assert!(events.iter().any(|e| matches!(e, TrackEvent::Gap { .. })));
}

/// What "Disable" in the sound control panel does. Windows has no documented way
/// for it, so this calls the panel's own, and only in this test.
fn show_output(id: &str, visible: bool) -> windows::core::Result<()> {
    use std::ffi::c_void;
    use windows::core::{Interface, GUID, HRESULT, HSTRING, PCWSTR};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    const CLASS: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const INTERFACE: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    /// The place of SetEndpointVisibility among the functions of IPolicyConfig.
    const SHOW: usize = 14;
    // SAFETY: the interface has had this shape since Windows 7. A wrong place
    // would end this test program and nothing else.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let object: windows::core::IUnknown = CoCreateInstance(&CLASS, None, CLSCTX_ALL)?;
        let mut policy: *mut c_void = std::ptr::null_mut();
        object.query(&INTERFACE, &mut policy).ok()?;
        let table = *policy.cast::<*const *const c_void>();
        let show: unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT =
            std::mem::transmute(*table.add(SHOW));
        let id = HSTRING::from(id);
        let result = show(policy, PCWSTR(id.as_ptr()), visible.into());
        drop(windows::core::IUnknown::from_raw(policy));
        result.ok()
    }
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

/// Somebody dictates while a meeting is recognised. Needs `UTTERED_TEST_MODEL`,
/// see above, and no sound card.
///
/// In turns, so that a machine that gets slower or faster does not count: alone,
/// with a meeting that is recognised without a break, and as the app does it. The
/// app starts no piece of the meeting from the key going down until the text is
/// there, but one may be under way already. The limits are wide because shared
/// machines are uneven; what it prints matters more.
#[test]
#[ignore]
fn real_windows_dictation_stays_fast_during_a_meeting() {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
    let Some(dir) = std::env::var_os("UTTERED_TEST_MODEL").map(PathBuf::from) else {
        return eprintln!("no model, so nothing was measured");
    };
    let model = InstalledModel { id: dir.file_name().unwrap().to_string_lossy().into_owned(), dir };
    let speech = crate::transcriber_tests::speech();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("them.wav");
    let mut writer = wavfile::TrackWriter::create(&path).unwrap();
    for _ in 0..40 {
        writer.write(&speech).unwrap();
    }
    writer.sync().unwrap();
    let mut pieces = Vec::new();
    cut_recording(&path, 0, 20.0, &mut |p| pieces.push(p)).unwrap();

    let transcriber = crate::Transcriber::new(crate::load(&model).unwrap()).unwrap();
    let mut maker = LineMaker::load(&model).unwrap();
    let (meeting, dictating, over) = (AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false));
    let done = AtomicU32::new(0);
    // Says the clip, and returns how long the text takes after the last word.
    // With `hold`, the meeting knows about it.
    let dictate = |hold: bool| {
        std::thread::sleep(Duration::from_millis(60));
        if hold {
            dictating.store(true, SeqCst);
            std::thread::sleep(Duration::from_secs_f32(speech.len() as f32 / 16_000.0));
        }
        let asked = Instant::now();
        transcriber.transcribe(&speech, &Hints::default()).unwrap();
        let took = asked.elapsed().as_millis();
        dictating.store(false, SeqCst);
        took
    };
    const KINDS: [(&str, bool, bool, usize); 4] = [
        ("alone, at once", false, false, 10),
        ("meeting without a break", true, false, 10),
        ("alone, said first", false, true, 6),
        ("meeting, as the app does it", true, true, 6),
    ];
    let mut times: [Vec<u128>; 4] = Default::default();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            lowest_priority();
            let mut wav = WavFile::open(&path).unwrap();
            for piece in pieces.iter().cycle() {
                while !over.load(SeqCst) && (!meeting.load(SeqCst) || dictating.load(SeqCst)) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                if over.load(SeqCst) {
                    return;
                }
                maker.start_over();
                maker.lines(Side::Them, &mut wav, piece, &Hints::default()).unwrap();
                done.fetch_add(1, SeqCst);
            }
        });
        (0..20).for_each(|_| drop(dictate(false)));
        for _ in 0..4 {
            for (i, (_, with_meeting, hold, count)) in KINDS.into_iter().enumerate() {
                meeting.store(with_meeting, SeqCst);
                // Time for a piece to begin, or for the last one to end.
                std::thread::sleep(Duration::from_millis(1_500));
                times[i].extend((0..count).map(|_| dictate(hold)));
            }
        }
        over.store(true, SeqCst);
    });
    let middle: Vec<u128> = KINDS
        .iter()
        .zip(&mut times)
        .map(|((what, ..), times)| {
            times.sort_unstable();
            let at = |share: usize| times[(times.len() - 1) * share / 10];
            eprintln!("{what}: {} ms, 9 of 10 under {}, worst {} of {}", at(5), at(9), at(10), times.len());
            at(5)
        })
        .collect();
    eprintln!("{} pieces of the meeting meanwhile, {} processors", done.load(SeqCst), num_cpus::get());
    assert!(middle[1] * 2 <= middle[0] * 3, "without a break: {middle:?}");
    assert!(middle[3] * 4 <= middle[2] * 5, "as the app does it: {middle:?}");
}
