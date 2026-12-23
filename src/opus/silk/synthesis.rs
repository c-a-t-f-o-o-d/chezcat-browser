//! Reconstruction of one channel (sections 4.2.7.4, 4.2.7.5.5 and 4.2.7.9).

use super::indices::{Gain, Indices};
use super::lsf::{self, Lpc, Lsf};
use super::Rate;

/// Output needed before a subframe: 18 ms at 16 kHz, 16 predictor and 2 LTP
/// samples.
const HISTORY: usize = 306;

/// State that survives from one SILK frame to the next. Cleared by a decoder
/// reset and, in the side channel, by an uncoded frame.
#[derive(Debug, Clone)]
pub struct Channel {
    log_gain: Option<i32>,
    lsf: Option<Lsf>,
    /// Predictor output before and after clamping, newest last.
    unclamped: [f32; HISTORY],
    clamped: [f32; HISTORY],
    /// Predictor of the last frame, for concealment.
    predictor: Lpc,
    /// Pitch lag of the last subframe. `None` if it was not voiced.
    lag: Option<usize>,
    noise: u32,
}

impl Default for Channel {
    fn default() -> Self {
        Self {
            log_gain: None,
            lsf: None,
            unclamped: [0.0; HISTORY],
            clamped: [0.0; HISTORY],
            predictor: [0; 16],
            lag: None,
            noise: 0,
        }
    }
}

/// `2^(x / 128)`, approximately, for the Q7 range that gains use.
fn log2lin(x: i32) -> i32 {
    let (i, f) = (x >> 7, x & 127);
    (1 << i) + (((-174 * f * (128 - f)) >> 16) + f) * ((1 << i) >> 7)
}

impl Channel {
    fn gain_q16(&mut self, gain: Gain) -> i32 {
        let log = match (gain, self.log_gain) {
            (Gain::Absolute(g), Some(previous)) => g.max(previous - 16),
            (Gain::Absolute(g), None) => g,
            (Gain::Delta(d), previous) => {
                (2 * d - 16).max(previous.unwrap_or(0) + d - 4).clamp(0, 63)
            }
        };
        self.log_gain = Some(log);
        log2lin(((0x1D_1C71 * log) >> 16) + 2090)
    }

    /// Returns the clamped output of one frame.
    pub fn synthesize(&mut self, rate: Rate, subframes: usize, x: &Indices) -> Vec<f32> {
        let order = rate.order();
        let n = 5 * rate.khz();
        let lsf = lsf::dequantize(rate, x.lsf_stage1, &x.lsf_stage2);
        let late = lsf::to_lpc(rate, &lsf);
        // The weight is ignored when there is nothing to interpolate from.
        let interpolated = x.interpolation < 4 && self.lsf.is_some();
        let early = match &self.lsf {
            Some(previous) if interpolated => {
                lsf::to_lpc(rate, &lsf::interpolate(previous, &lsf, x.interpolation))
            }
            _ => late,
        };
        self.lsf = Some(lsf);
        self.predictor = late;
        self.lag = x.ltp.as_ref().map(|l| l.lags[subframes - 1]);

        let total = HISTORY + subframes * n;
        let mut lpc = vec![0.0f32; total];
        let mut out = vec![0.0f32; total];
        let mut residual = vec![0.0f32; total];
        lpc[..HISTORY].copy_from_slice(&self.unclamped);
        out[..HISTORY].copy_from_slice(&self.clamped);
        for s in 0..subframes {
            let gain = self.gain_q16(x.gains[s]) as f32 / 65536.0;
            let a = coefficients(if s < 2 { &early } else { &late });
            let a = &a[..order];
            let predict = |signal: &[f32], i: usize| -> f32 {
                a.iter()
                    .zip(signal[i - order..i].iter().rev())
                    .map(|(a, y)| a * y)
                    .sum()
            };
            let start = HISTORY + s * n;
            if let Some(ltp) = &x.ltp {
                let lag = ltp.lags[s];
                let (end, scale) = if s >= 2 && interpolated {
                    (start - (s - 2) * n, 1.0)
                } else {
                    (start - s * n, ltp.scale_q14 as f32 / 16384.0)
                };
                // Whiten earlier output again, with the current predictor.
                let first = start - lag - 2;
                for i in first..end {
                    let r = (out[i] - predict(&out, i)).clamp(-1.0, 1.0);
                    residual[i] = scale / gain * r;
                }
                for i in first.max(end)..start {
                    residual[i] = (lpc[i] - predict(&lpc, i)) / gain;
                }
                let taps = ltp.taps[s].map(|b| b as f32 / 128.0);
                for i in start..start + n {
                    let past: f32 = taps
                        .iter()
                        .enumerate()
                        .map(|(k, b)| b * residual[i - lag + 2 - k])
                        .sum();
                    residual[i] = excitation(x, i) + past;
                }
            } else {
                for (i, r) in residual[start..start + n].iter_mut().enumerate() {
                    *r = excitation(x, start + i);
                }
            }
            for i in start..start + n {
                lpc[i] = gain * residual[i] + predict(&lpc, i);
                out[i] = lpc[i].clamp(-1.0, 1.0);
            }
        }
        self.unclamped.copy_from_slice(&lpc[total - HISTORY..]);
        self.clamped.copy_from_slice(&out[total - HISTORY..]);
        out.split_off(HISTORY)
    }
}

impl Channel {
    /// Replaces `samples` lost samples. This is not normative: the last pitch
    /// period of the residual repeats, or noise of the same level follows an
    /// unvoiced frame, with a gain that falls by a tenth every 5 ms.
    pub fn conceal(&mut self, rate: Rate, samples: usize) -> Vec<f32> {
        if samples == 0 {
            return Vec::new();
        }
        let order = rate.order();
        let n = 5 * rate.khz();
        // Pull the poles inward so that long gaps cannot ring.
        let mut a = coefficients(&self.predictor);
        let mut chirp = 1.0;
        for a in &mut a {
            chirp *= 0.98;
            *a *= chirp;
        }
        let a = &a[..order];
        let predict = |signal: &[f32], i: usize| -> f32 {
            a.iter()
                .zip(signal[i - order..i].iter().rev())
                .map(|(a, y)| a * y)
                .sum()
        };
        let total = HISTORY + samples;
        let mut lpc = vec![0.0f32; total];
        lpc[..HISTORY].copy_from_slice(&self.unclamped);
        let period = self.lag.unwrap_or(n);
        let mut residual: Vec<f32> = (HISTORY - period..HISTORY)
            .map(|i| lpc[i] - predict(&lpc, i))
            .collect();
        if self.lag.is_none() {
            let power = residual.iter().map(|r| r * r).sum::<f32>() / n as f32;
            let level = (3.0 * power).sqrt();
            for r in &mut residual {
                self.noise = self
                    .noise
                    .wrapping_mul(196_314_165)
                    .wrapping_add(907_633_515);
                *r = level * (self.noise as i32 as f32 / (1u32 << 31) as f32);
            }
        }
        for i in 0..samples {
            // The residual already includes the fade of earlier lost frames.
            let gain = 0.9f32.powi((i / n) as i32 + 1);
            let at = HISTORY + i;
            lpc[at] = gain * residual[i % period] + predict(&lpc, at);
        }
        self.unclamped.copy_from_slice(&lpc[samples..]);
        for x in &mut lpc {
            *x = x.clamp(-1.0, 1.0);
        }
        self.clamped.copy_from_slice(&lpc[samples..]);
        lpc.split_off(HISTORY)
    }
}

fn coefficients(a: &Lpc) -> [f32; 16] {
    a.map(|x| x as f32 / 4096.0)
}

fn excitation(x: &Indices, i: usize) -> f32 {
    x.excitation_q23[i - HISTORY] as f32 / (1 << 23) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gains_span_the_published_range() {
        let mut c = Channel::default();
        assert_eq!(c.gain_q16(Gain::Absolute(0)), 81920);
        assert_eq!(c.gain_q16(Gain::Absolute(63)), 1_686_110_208);
        // An absolute gain falls at most 16 steps. A delta moves -4 to +36,
        // with double steps from index 12 up.
        c.gain_q16(Gain::Absolute(0));
        assert_eq!(c.log_gain, Some(47));
        c.gain_q16(Gain::Delta(0));
        assert_eq!(c.log_gain, Some(43));
        c.gain_q16(Gain::Delta(40));
        assert_eq!(c.log_gain, Some(63));
        c.log_gain = Some(0);
        c.gain_q16(Gain::Delta(20));
        assert_eq!(c.log_gain, Some(24));
    }
}
