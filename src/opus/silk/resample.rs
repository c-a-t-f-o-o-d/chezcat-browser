//! Conversion of SILK output to 48 kHz (section 4.2.9).
//!
//! The filter is this decoder's own choice. Only its delay is normative (Table
//! 54). That delay is too short for a sharp filter with linear phase, so this
//! one has the least phase its magnitude allows. Low frequencies have exactly
//! the normative delay and those near the band edge a little more.

use super::Rate;
use std::f64::consts::PI;
use std::sync::OnceLock;

/// Steepness: the magnitude is that of a Butterworth filter of this order at
/// twice the input rate, 3 dB down at the band edge. Tuned so that the band
/// stays flat as close to the edge as the delay permits.
const ORDER: i32 = 21;
/// Rejection far from the band as a natural logarithm, about 120 dB.
const FLOOR: f64 = -13.8;
/// Size of the transforms that design the filter.
const DESIGN: usize = 4096;
/// Filter length in input samples.
const LENGTH: usize = 64;

#[derive(Debug, Clone)]
pub struct Resampler {
    factor: usize,
    /// One filter per output phase, oldest input first.
    phases: &'static [Vec<f32>],
    /// Earlier input, oldest first.
    history: Vec<f32>,
}

/// Delay in samples at 48 kHz.
fn delay(rate: Rate) -> f64 {
    48.0 * [0.538, 0.692, 0.706][rate as usize]
}

type Complex = (f64, f64);

/// Unscaled Fourier transform of a power of two.
fn fft(x: &[Complex]) -> Vec<Complex> {
    let n = x.len();
    if n == 1 {
        return x.to_vec();
    }
    let half = |odd: usize| fft(&x.iter().skip(odd).step_by(2).copied().collect::<Vec<_>>());
    let (even, odd) = (half(0), half(1));
    let mut out = vec![(0.0, 0.0); n];
    for k in 0..n / 2 {
        let (sin, cos) = (2.0 * PI * k as f64 / n as f64).sin_cos();
        let (a, b) = (even[k], odd[k]);
        let t = (b.0 * cos + b.1 * sin, b.1 * cos - b.0 * sin);
        out[k] = (a.0 + t.0, a.1 + t.1);
        out[k + n / 2] = (a.0 - t.0, a.1 - t.1);
    }
    out
}

/// Sum of products in eight independent lanes, which compilers vectorize.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [0.0f32; 8];
    for (a, b) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        for (sum, (a, b)) in sums.iter_mut().zip(a.iter().zip(b)) {
            *sum += a * b;
        }
    }
    sums.iter().sum()
}

fn design(rate: Rate) -> Vec<Vec<f32>> {
    let factor = 48 / rate.khz();
    let n = DESIGN;
    // Logarithm of the magnitude on the whole circle.
    let edge = n as f64 / (2 * factor) as f64;
    let log: Vec<Complex> = (0..n)
        .map(|k| {
            let ratio = k.min(n - k) as f64 / edge;
            let log = if ratio < 2.0 {
                -0.5 * (PI / 4.0 * ratio).tan().powi(2 * ORDER).ln_1p()
            } else {
                FLOOR
            };
            (log.max(FLOOR), 0.0)
        })
        .collect();
    // Folding the cepstrum onto positive times gives the least phase.
    let mut cepstrum = fft(&log);
    for (i, c) in cepstrum.iter_mut().enumerate() {
        let weight = match i {
            0 => 1.0,
            i if i < n / 2 => 2.0,
            i if i == n / 2 => 1.0,
            _ => 0.0,
        };
        *c = (weight * c.0 / n as f64, 0.0);
    }
    // Delay at zero frequency, and how much is missing.
    let own: f64 = cepstrum
        .iter()
        .enumerate()
        .map(|(i, c)| i as f64 * c.0)
        .sum();
    let missing = delay(rate) - own;
    // Conjugate, so that the same transform goes back to time.
    let spectrum: Vec<Complex> = fft(&cepstrum)
        .iter()
        .enumerate()
        .map(|(k, &(log, phase))| {
            let k = if k > n / 2 {
                k as f64 - n as f64
            } else {
                k as f64
            };
            let phase = phase - 2.0 * PI * k * missing / n as f64;
            (log.exp() * phase.cos(), -log.exp() * phase.sin())
        })
        .collect();
    let response = fft(&spectrum);
    (0..factor)
        .map(|p| {
            let h: Vec<f64> = (p..LENGTH * factor)
                .step_by(factor)
                .map(|i| response[i].0)
                .collect();
            // Unit gain at DC in every phase leaves no tone at the input rate.
            let sum: f64 = h.iter().sum();
            h.iter().rev().map(|x| (x / sum) as f32).collect()
        })
        .collect()
}

impl Resampler {
    pub fn new(rate: Rate) -> Self {
        static FILTERS: [OnceLock<Vec<Vec<f32>>>; 3] = [const { OnceLock::new() }; 3];
        let phases = FILTERS[rate as usize].get_or_init(|| design(rate));
        Self {
            factor: phases.len(),
            phases,
            history: vec![0.0; phases[0].len() - 1],
        }
    }

    /// Appends `48 / khz` output samples per input sample.
    pub fn process(&mut self, input: &[f32], output: &mut Vec<f32>) {
        let past = self.history.len();
        self.history.extend_from_slice(input);
        output.reserve(input.len() * self.factor);
        for window in self.history.windows(past + 1) {
            for phase in self.phases {
                output.push(dot(phase, window));
            }
        }
        self.history.drain(..input.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATES: [Rate; 3] = [Rate::Nb, Rate::Mb, Rate::Wb];

    /// Response to `exp(i w n)` at the output, and the strongest image.
    fn response(rate: Rate, hz: f64) -> (f64, f64, f64) {
        let mut r = Resampler::new(rate);
        let mut out = Vec::new();
        let mut impulse = vec![0.0; 256];
        impulse[0] = 1.0;
        r.process(&impulse, &mut out);
        let at = |hz: f64| {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, &x) in out.iter().enumerate() {
                let w = 2.0 * PI * hz / 48_000.0 * n as f64;
                re += f64::from(x) * w.cos();
                im -= f64::from(x) * w.sin();
            }
            let scale = r.factor as f64;
            ((re * re + im * im).sqrt() / scale, im.atan2(re))
        };
        let (gain, phase) = at(hz);
        let input = 1000.0 * rate.khz() as f64;
        let image = (1..r.factor)
            .map(|k| at(k as f64 * input - hz).0)
            .fold(0.0, f64::max);
        (gain, phase, image)
    }

    #[test]
    fn passband_delay_and_images() {
        for rate in RATES {
            let edge = 500.0 * rate.khz() as f64;
            for step in 1..=9 {
                let hz = edge * 0.1 * f64::from(step);
                let (gain, phase, image) = response(rate, hz);
                let db = 20.0 * gain.log10();
                assert!(db.abs() < 0.05, "{rate:?} {hz}: {db} dB");
                assert!(image < 0.06, "{rate:?} {hz}: image {image}");
                if step <= 2 {
                    let turns = (phase / (2.0 * PI) + hz * delay(rate) / 48_000.0).fract();
                    let error = turns.abs().min(1.0 - turns.abs());
                    assert!(error < 0.005, "{rate:?} {hz}: phase off by {error} turns");
                }
            }
        }
    }

    #[test]
    fn chunking_does_not_matter() {
        let input: Vec<f32> = (0..480).map(|i| (i as f32 * 0.7).sin()).collect();
        for rate in RATES {
            let (mut a, mut b) = (Resampler::new(rate), Resampler::new(rate));
            let (mut whole, mut parts) = (Vec::new(), Vec::new());
            a.process(&input, &mut whole);
            for part in input.chunks(77) {
                b.process(part, &mut parts);
            }
            assert_eq!(whole, parts);
            assert_eq!(whole.len(), input.len() * 48 / rate.khz());
        }
    }
}
