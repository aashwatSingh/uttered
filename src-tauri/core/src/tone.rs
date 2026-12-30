//! Two short soft sounds, made here: one rises when Uttered starts to listen,
//! one falls when it stops.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::mpsc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Start,
    Stop,
}

const SECONDS: f32 = 0.16;

/// Two sine notes with a rounded start and end, at most `volume` * 0.25 loud.
pub fn samples(tone: Tone, rate: u32, volume: f32) -> Vec<f32> {
    let (first, second) = match tone {
        Tone::Start => (523.25, 783.99), // C5, G5
        Tone::Stop => (659.26, 440.0),   // E5, A4
    };
    let n = (SECONDS * rate as f32) as usize;
    let half = SECONDS / 2.0;
    let note = |t: f32, freq: f32, len: f32| {
        if !(0.0..len).contains(&t) {
            return 0.0;
        }
        let edge = (t / 0.012).min(1.0) * (1.0 - t / len).powi(2);
        let w = std::f32::consts::TAU * freq * t;
        edge * (w.sin() + 0.18 * (2.0 * w).sin())
    };
    let level = volume.clamp(0.0, 1.0) * 0.21;
    (0..n)
        .map(|i| {
            let t = i as f32 / rate as f32;
            level * (note(t, first, half * 1.4) + note(t - half, second, half))
        })
        .collect()
}

/// Plays in the background. Without a speaker nothing happens. `hush` is asked
/// on the sound's own thread, because it may take a moment.
pub fn play(tone: Tone, volume: f32, hush: impl FnOnce() -> bool + Send + 'static) {
    if volume <= 0.0 {
        return;
    }
    let _ = std::thread::Builder::new().name("sound".into()).spawn(move || {
        if hush() {
            log::info!("sound: not played: another program is using the microphone");
            return;
        }
        if let Err(e) = play_now(tone, volume) {
            log::info!("sound: not played: {e}");
        }
    });
}

fn play_now(tone: Tone, volume: f32) -> Result<(), Box<dyn std::error::Error>> {
    let device = cpal::default_host().default_output_device().ok_or("no speaker")?;
    let config = device.default_output_config()?;
    if config.sample_format() != cpal::SampleFormat::F32 {
        return Err("unusual sample format".into());
    }
    let config: cpal::StreamConfig = config.into();
    let channels = usize::from(config.channels).max(1);
    let sound = samples(tone, config.sample_rate, volume);
    let (done, finished) = mpsc::channel();
    let mut at = 0;
    let stream = device.build_output_stream(
        config,
        move |out: &mut [f32], _: &_| {
            for frame in out.chunks_mut(channels) {
                frame.fill(sound.get(at).copied().unwrap_or(0.0));
                at += 1;
            }
            if at > sound.len() {
                let _ = done.send(());
            }
        },
        |_| {},
        None,
    )?;
    stream.play()?;
    let _ = finished.recv_timeout(Duration::from_secs(2));
    // Let the last buffer reach the speaker.
    std::thread::sleep(Duration::from_millis(60));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// S3: the sound must not be taken for speech when the microphone hears it.
    #[test]
    fn sounds_are_not_speech() {
        let mut gate = uttered_engine::SpeechGate::new().unwrap();
        for tone in [Tone::Start, Tone::Stop] {
            for gain in [1.0, 3.0] {
                let mut heard = vec![0.0; 16_000];
                for (i, s) in samples(tone, 16_000, 1.0).into_iter().enumerate() {
                    heard[4_000 + i] = s * gain;
                }
                assert!(gate.spans(&heard).is_empty(), "{tone:?} at {gain}");
            }
        }
    }

    #[test]
    fn sounds_are_short_soft_and_without_clicks() {
        for tone in [Tone::Start, Tone::Stop] {
            for rate in [16_000, 48_000] {
                let s = samples(tone, rate, 1.0);
                assert!(s.len() < rate as usize / 5);
                let peak = s.iter().fold(0f32, |a, b| a.max(b.abs()));
                assert!((0.05..0.35).contains(&peak), "{peak}");
                assert!(s[0].abs() < 0.001 && s.last().unwrap().abs() < 0.01);
                let jump = s.windows(2).fold(0f32, |a, w| a.max((w[1] - w[0]).abs()));
                assert!(jump < 0.12, "{jump}");
            }
        }
        assert!(samples(Tone::Start, 48_000, 0.0).iter().all(|s| *s == 0.0));
    }
}
