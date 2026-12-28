//! Turns audio into the numbers behind the moving bars.

use crate::recorder::{Level, BANDS};
use crate::SAMPLE_RATE;
use realfft::{num_complex::Complex32, RealFftPlanner, RealToComplex};
use std::sync::Arc;

const FFT: usize = 512;
/// New level every 533 samples: 30 a second.
const HOP: usize = SAMPLE_RATE as usize / 30;
const LOW_HZ: f32 = 90.0;
const HIGH_HZ: f32 = 7_200.0;
/// Loudness that maps to 0, and the span up to 1, in dB.
const FLOOR_DB: f32 = -58.0;
const SPAN_DB: f32 = 44.0;
/// The most a quiet microphone is helped.
const MAX_BOOST_DB: f32 = 18.0;

pub(crate) struct LevelMeter {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    /// The last `FFT` samples, oldest first.
    recent: Vec<f32>,
    since_last: usize,
    input: Vec<f32>,
    spectrum: Vec<Complex32>,
    scratch: Vec<Complex32>,
    /// First FFT bin of each band, plus the end of the last.
    edges: [usize; BANDS + 1],
    smooth: [f32; BANDS],
    smooth_rms: f32,
    /// Slowly falling peak, so quiet microphones still move the bars.
    peak_db: f32,
}

impl LevelMeter {
    pub fn new() -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(FFT);
        let window = (0..FFT)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos())
            .collect();
        let mut edges = [0; BANDS + 1];
        let bin = SAMPLE_RATE as f32 / FFT as f32;
        for (i, edge) in edges.iter_mut().enumerate() {
            let hz = LOW_HZ * (HIGH_HZ / LOW_HZ).powf(i as f32 / BANDS as f32);
            *edge = (hz / bin).round() as usize;
        }
        // Every band needs at least one bin of its own.
        for i in 1..=BANDS {
            edges[i] = edges[i].max(edges[i - 1] + 1);
        }
        Self {
            input: fft.make_input_vec(),
            spectrum: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            window,
            recent: vec![0.0; FFT],
            since_last: 0,
            edges,
            smooth: [0.0; BANDS],
            smooth_rms: 0.0,
            peak_db: FLOOR_DB,
        }
    }

    /// Feeds audio and calls `emit` for every finished level.
    pub fn push(&mut self, mut pcm: &[f32], mut emit: impl FnMut(Level)) {
        while !pcm.is_empty() {
            let take = (HOP - self.since_last).min(pcm.len());
            let (now, later) = pcm.split_at(take);
            self.recent.extend_from_slice(now);
            self.recent.drain(..take);
            self.since_last += take;
            pcm = later;
            if self.since_last == HOP {
                self.since_last = 0;
                emit(self.measure());
            }
        }
    }

    fn measure(&mut self) -> Level {
        let fresh = &self.recent[FFT.saturating_sub(HOP)..];
        let power = fresh.iter().map(|s| s * s).sum::<f32>() / fresh.len() as f32;
        let db = 10.0 * (power + 1e-12).log10();
        self.peak_db = (self.peak_db - 0.15).max(db).max(FLOOR_DB);
        // Speech usually peaks near -18 dB. Lift quieter microphones part of the way.
        let boost = ((-18.0 - self.peak_db) * 0.7).clamp(0.0, MAX_BOOST_DB);
        let scale = |db: f32| ((db + boost - FLOOR_DB) / SPAN_DB).clamp(0.0, 1.0);

        for ((slot, sample), window) in self.input.iter_mut().zip(&self.recent).zip(&self.window) {
            *slot = sample * window;
        }
        // Only fails when buffer sizes are wrong, and they come from the plan.
        let _ = self.fft.process_with_scratch(&mut self.input, &mut self.spectrum, &mut self.scratch);

        for band in 0..BANDS {
            let bins = &self.spectrum[self.edges[band]..self.edges[band + 1]];
            let energy: f32 = bins.iter().map(|c| c.norm_sqr()).sum();
            // Hann window: a full-scale tone gives (FFT / 4)^2.
            let db = 10.0 * (energy / (FFT as f32 / 4.0).powi(2) + 1e-12).log10();
            // Voices carry less energy up high; tilt so all bars take part.
            let tilt = 14.0 * band as f32 / (BANDS - 1) as f32;
            self.smooth[band] = follow(self.smooth[band], scale(db + tilt));
        }
        self.smooth_rms = follow(self.smooth_rms, scale(db));
        Level { rms: self.smooth_rms, bands: self.smooth }
    }
}

/// Rises fast and falls slower, which reads as natural movement.
fn follow(old: f32, new: f32) -> f32 {
    old + (new - old) * if new > old { 0.65 } else { 0.28 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(pcm: &[f32]) -> Vec<Level> {
        let mut levels = Vec::new();
        LevelMeter::new().push(pcm, |l| levels.push(l));
        levels
    }

    fn tone(hz: f32, gain: f32) -> Vec<f32> {
        (0..16_000).map(|i| gain * (std::f32::consts::TAU * hz * i as f32 / 16_000.0).sin()).collect()
    }

    #[test]
    fn thirty_a_second_and_always_in_range() {
        let levels = run(&tone(300.0, 1.0));
        assert_eq!(levels.len(), 30);
        for level in &levels {
            assert!((0.0..=1.0).contains(&level.rms));
            assert!(level.bands.iter().all(|b| (0.0..=1.0).contains(b)));
        }
    }

    #[test]
    fn silence_is_flat_and_speech_level_is_high() {
        assert!(run(&vec![0.0; 16_000]).iter().all(|l| l.rms == 0.0 && l.bands == [0.0; BANDS]));
        assert!(run(&tone(300.0, 0.2)).last().unwrap().rms > 0.75);
        // A whisper-level signal still moves the bar.
        assert!(run(&tone(300.0, 0.01)).last().unwrap().rms > 0.4);
    }

    #[test]
    fn a_tone_lights_up_its_own_band() {
        let peak = |hz| {
            let last = *run(&tone(hz, 0.05)).last().unwrap();
            (0..BANDS).max_by(|a, b| last.bands[*a].total_cmp(&last.bands[*b])).unwrap()
        };
        let (low, mid, high) = (peak(150.0), peak(1_000.0), peak(6_000.0));
        assert!(low < mid && mid < high, "{low} {mid} {high}");
    }

    #[test]
    fn broken_samples_do_not_break_the_meter() {
        let mut meter = LevelMeter::new();
        meter.push(&[f32::MAX; 1024], |_| {});
        meter.push(&vec![0.0; 16_000], |l| assert!(!l.rms.is_nan()));
    }
}
