//! Any sample rate to 16 kHz with a windowed-sinc filter.
//!
//! The filter removes everything above 8 kHz before the rate drops, so high
//! tones do not fold back into the speech band.

use crate::SAMPLE_RATE;
use std::f64::consts::PI;

/// Zero crossings of the sinc on each side, counted at the lower rate.
const HALF_WIDTH: f64 = 32.0;
/// Kaiser window shape: about 85 dB of stop band.
const BETA: f64 = 8.5;
/// Pass band edge as a share of the lower Nyquist rate.
const ROLLOFF: f64 = 0.94;
/// Above this many phases the closest one is used instead of the exact one.
const MAX_PHASES: u64 = 2048;

/// Mono streaming resampler. Feed it any block sizes.
pub(crate) struct Resampler {
    /// Output sample `n` sits at input position `n * step_num / step_den`.
    step_num: u64,
    step_den: u64,
    phases: u64,
    taps: usize,
    /// `phases` rows of `taps` coefficients.
    table: Vec<f32>,
    /// Input that later output still needs. `history[0]` is input `base`.
    history: Vec<f32>,
    base: u64,
    next_out: u64,
    fed: u64,
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// Modified Bessel function of the first kind, order zero.
fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
    while term > sum * 1e-12 {
        term *= (x / (2.0 * k)).powi(2);
        sum += term;
        k += 1.0;
    }
    sum
}

impl Resampler {
    /// `None` when the input already is 16 kHz.
    pub fn new(input_rate: u32) -> Option<Self> {
        if input_rate == SAMPLE_RATE || input_rate == 0 {
            return None;
        }
        let (input, output) = (u64::from(input_rate), u64::from(SAMPLE_RATE));
        let divisor = gcd(input, output);
        let (step_num, step_den) = (input / divisor, output / divisor);
        let phases = step_den.min(MAX_PHASES);

        // Cut-off relative to the input rate; 1.0 means its Nyquist frequency.
        let ratio = (output as f64 / input as f64).min(1.0);
        let cutoff = ratio * ROLLOFF;
        let half = HALF_WIDTH / ratio;
        let taps = 2 * half.ceil() as usize;
        let norm = bessel_i0(BETA);

        let mut table = Vec::with_capacity(phases as usize * taps);
        for phase in 0..phases {
            let frac = phase as f64 / phases as f64;
            let start = table.len();
            let mut sum = 0.0;
            for tap in 0..taps {
                // Distance from this input sample to the output position.
                let x = tap as f64 - (taps as f64 / 2.0 - 1.0) - frac;
                let window = if x.abs() < half {
                    bessel_i0(BETA * (1.0 - (x / half).powi(2)).sqrt()) / norm
                } else {
                    0.0
                };
                let sinc = if x == 0.0 { 1.0 } else { (PI * cutoff * x).sin() / (PI * cutoff * x) };
                let value = cutoff * sinc * window;
                sum += value;
                table.push(value as f32);
            }
            // Exact unity gain at 0 Hz for every phase.
            for value in &mut table[start..] {
                *value = (f64::from(*value) / sum) as f32;
            }
        }

        let lead = taps / 2 - 1;
        Some(Self {
            step_num,
            step_den,
            phases,
            taps,
            table,
            // Silence before the first sample, so output starts right away.
            history: vec![0.0; lead],
            base: 0,
            next_out: 0,
            fed: 0,
        })
    }

    /// Adds input and appends whatever output is complete.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.history.extend_from_slice(input);
        self.fed += input.len() as u64;
        self.drain(out, u64::MAX);
    }

    /// Appends the tail. The resampler must not be used afterwards.
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        let total = (self.fed * self.step_den).div_ceil(self.step_num);
        self.history.extend(std::iter::repeat_n(0.0, self.taps));
        self.drain(out, total);
    }

    fn drain(&mut self, out: &mut Vec<f32>, limit: u64) {
        while self.next_out < limit {
            let position = self.next_out * self.step_num;
            let whole = position / self.step_den;
            let phase = (position % self.step_den) * self.phases / self.step_den;
            // `history[whole - base]` is the first input under the filter.
            let from = (whole - self.base) as usize;
            let Some(input) = self.history.get(from..from + self.taps) else { break };
            let row = phase as usize * self.taps;
            let filter = &self.table[row..row + self.taps];
            out.push(input.iter().zip(filter).map(|(a, b)| a * b).sum());
            self.next_out += 1;
        }
        let whole = self.next_out * self.step_num / self.step_den;
        let used = ((whole - self.base) as usize).min(self.history.len());
        // Moving memory on every call would be wasteful for tiny blocks.
        if used > 4096 {
            self.history.drain(..used);
            self.base += used as u64;
        }
    }
}

/// Converts a whole clip.
pub(crate) fn to_16k(input: Vec<f32>, rate: u32) -> Vec<f32> {
    let Some(mut resampler) = Resampler::new(rate) else { return input };
    let mut out = Vec::with_capacity(input.len() * SAMPLE_RATE as usize / rate as usize + 1);
    resampler.process(&input, &mut out);
    resampler.finish(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hz: f64, seconds: f64) -> Vec<f32> {
        (0..(f64::from(rate) * seconds) as usize)
            .map(|i| (2.0 * PI * hz * i as f64 / f64::from(rate)).sin() as f32 * 0.5)
            .collect()
    }

    fn rms(samples: &[f32]) -> f64 {
        (samples.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
    }

    /// Error against an ideal 16 kHz tone, edges left out, in dB.
    fn error_db(rate: u32, hz: f64) -> f64 {
        let out = to_16k(tone(rate, hz, 0.5), rate);
        let ideal = tone(SAMPLE_RATE, hz, 0.5);
        let mid = 800..out.len() - 800;
        let difference: Vec<f32> =
            out[mid.clone()].iter().zip(&ideal[mid.clone()]).map(|(a, b)| a - b).collect();
        20.0 * (rms(&difference) / rms(&ideal[mid])).log10()
    }

    #[test]
    fn length_is_right_for_every_rate() {
        for rate in [8_000, 11_025, 12_000, 22_050, 24_000, 32_000, 44_100, 48_000, 88_200, 96_000, 192_000] {
            let out = to_16k(vec![0.1; rate as usize], rate);
            assert_eq!(out.len(), 16_000, "{rate} Hz");
        }
    }

    #[test]
    fn speech_band_passes_unchanged() {
        for rate in [22_050, 44_100, 48_000, 96_000, 192_000, 47_999] {
            for hz in [100.0, 1_000.0, 3_500.0, 7_000.0] {
                let db = error_db(rate, hz);
                assert!(db < -55.0, "{hz} Hz at {rate}: error {db:.1} dB");
            }
        }
        assert!(error_db(8_000, 3_000.0) < -55.0);
    }

    #[test]
    fn high_tones_do_not_fold_back() {
        for (rate, hz) in [(44_100, 9_000.0), (48_000, 9_000.0), (48_000, 15_000.0), (96_000, 40_000.0)] {
            let out = to_16k(tone(rate, hz, 0.5), rate);
            let db = 20.0 * (rms(&out[800..out.len() - 800]) / (0.5 / 2f64.sqrt())).log10();
            assert!(db < -75.0, "{hz} Hz at {rate} leaks {db:.1} dB");
        }
    }

    #[test]
    fn block_size_does_not_matter() {
        let input = tone(44_100, 440.0, 0.3);
        let whole = to_16k(input.clone(), 44_100);
        for block in [1, 7, 441, 4_097] {
            let mut resampler = Resampler::new(44_100).unwrap();
            let mut out = Vec::new();
            for part in input.chunks(block) {
                resampler.process(part, &mut out);
            }
            resampler.finish(&mut out);
            assert_eq!(out, whole, "blocks of {block}");
        }
    }

    #[test]
    fn sixteen_kilohertz_is_left_alone() {
        assert!(Resampler::new(16_000).is_none());
        assert_eq!(to_16k(vec![0.25; 10], 16_000), vec![0.25; 10]);
        assert!(to_16k(Vec::new(), 48_000).is_empty());
    }
}
