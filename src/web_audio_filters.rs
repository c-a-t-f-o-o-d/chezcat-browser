//! Stateful Web Audio filters and analysis. One IIR or shaper per channel.
#![allow(dead_code)]
use crate::web_audio::*;
use std::f64::consts::{SQRT_2, TAU};
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Lowpass,
    Highpass,
    Bandpass,
    LowShelf,
    HighShelf,
    Peaking,
    Notch,
    Allpass,
}
#[derive(Clone)]
pub struct Iir {
    a: Vec<f64>,
    b: Vec<f64>,
    x: [f64; 20],
    y: [f64; 20],
}
impl Iir {
    pub fn new(feed: &[f64], back: &[f64]) -> Result<Self> {
        if !(1..=20).contains(&feed.len())
            || !(1..=20).contains(&back.len())
            || back[0] == 0.0
            || feed.iter().all(|&v| v == 0.0)
            || feed.iter().chain(back).any(|x| !x.is_finite())
        {
            return Err(Error::Coefficients);
        }
        Ok(Self {
            a: back.to_vec(),
            b: feed.to_vec(),
            x: [0.0; 20],
            y: [0.0; 20],
        })
    }
    pub fn process(
        &mut self,
        input: &[f32],
        output: &mut [f32],
        budget: &mut Budget<'_>,
    ) -> Result<()> {
        if input.len() != output.len() {
            return Err(Error::Length);
        }
        for (&sample, dst) in input.iter().zip(output) {
            budget.spend(self.a.len() + self.b.len())?;
            self.x.rotate_right(1);
            self.x[0] = sample as f64;
            let ff: f64 = self.b.iter().zip(self.x).map(|(k, x)| k * x).sum();
            let fb: f64 = self.a.iter().skip(1).zip(self.y).map(|(k, y)| k * y).sum();
            let y = (ff - fb) / self.a[0];
            self.y.rotate_right(1);
            self.y[0] = y;
            *dst = y as f32
        }
        Ok(())
    }
    pub fn response(&self, hz: f64, rate: f64) -> (f64, f64) {
        if !(0.0..=rate / 2.0).contains(&hz) || sample_rate(rate).is_err() {
            return (f64::NAN, f64::NAN);
        }
        let at = |coeff: &[f64]| {
            let mut re = 0.0;
            let mut im = 0.0;
            for (j, v) in coeff.iter().enumerate() {
                let (s, c) = (-TAU * (hz / rate) * j as f64).sin_cos();
                re += v * c;
                im += v * s
            }
            (re, im)
        };
        let (a, b) = at(&self.b);
        let (c, d) = at(&self.a);
        (
            a.hypot(b) / c.hypot(d),
            (b * c - a * d).atan2(a * c + b * d),
        )
    }
    pub fn biquad(
        kind: Kind,
        frequency: f64,
        detune: f64,
        q: f64,
        gain: f64,
        sr: f64,
    ) -> Result<Self> {
        use Kind::*;
        sample_rate(sr)?;
        if [frequency, detune, q, gain].iter().any(|v| !v.is_finite()) {
            return Err(Error::Range);
        }
        let f = (frequency / sr * (detune / 1200.0).exp2()).clamp(0.0, 0.5);
        let (s, c) = (TAU * f).sin_cos();
        let a = 10.0f64.powf(gain / 40.0);
        let flat = |k: f64| -> Result<Self> {
            let mut filter = Self::new(&[1.0], &[1.0])?;
            filter.b[0] = k;
            Ok(filter)
        };
        if f == 0.0 || f == 0.5 {
            let high = f == 0.5;
            return flat(match kind {
                Lowpass => u8::from(high) as f64,
                Highpass => u8::from(!high) as f64,
                Bandpass => 0.0,
                LowShelf if high => a * a,
                HighShelf if !high => a * a,
                _ => 1.0,
            });
        }
        if q <= 0.0 && !matches!(kind, Lowpass | Highpass | LowShelf | HighShelf) {
            return flat(match kind {
                Notch => 0.0,
                Allpass => -1.0,
                Peaking => a * a,
                _ => 1.0,
            });
        }
        let alpha = match kind {
            Lowpass | Highpass => s / (2.0 * 10.0f64.powf(q / 20.0)),
            _ => s / (2.0 * q),
        };
        let mid = -2.0 * c;
        let mut den = [1.0 + alpha, mid, 1.0 - alpha];
        let num = match kind {
            Lowpass => [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0],
            Highpass => [(1.0 + c) / 2.0, -1.0 - c, (1.0 + c) / 2.0],
            Bandpass => [alpha, 0.0, -alpha],
            Notch => [1.0, mid, 1.0],
            Allpass => [den[2], mid, den[0]],
            Peaking => {
                den = [1.0 + alpha / a, mid, 1.0 - alpha / a];
                [1.0 + alpha * a, mid, 1.0 - alpha * a]
            }
            LowShelf | HighShelf => {
                let k = if matches!(kind, LowShelf) { 1.0 } else { -1.0 };
                let p = a + 1.0;
                let m = a - 1.0;
                let t = SQRT_2 * s * a.sqrt();
                den = [p + k * m * c + t, -2.0 * (k * m + p * c), p + k * m * c - t];
                [
                    a * (p - k * m * c + t),
                    2.0 * a * (k * m - p * c),
                    a * (p - k * m * c - t),
                ]
            }
        };
        Self::new(&num, &den)
    }
    pub fn retune(&mut self, other: &Self) {
        self.a.clone_from(&other.a);
        self.b.clone_from(&other.b)
    }
}
#[derive(Clone, Copy)]
pub enum Oversample {
    None,
    Two,
    Four,
}
pub struct Shaper {
    curve: Vec<f32>,
    factor: usize,
    previous: f32,
}
impl Shaper {
    pub fn new(curve: Vec<f32>, mode: Oversample, b: &mut Budget<'_>) -> Result<Self> {
        b.spend(curve.len())?;
        if curve.len() < 2 {
            return Err(Error::Length);
        }
        if curve.iter().any(|v| !v.is_finite()) {
            return Err(Error::Range);
        }
        Ok(Self {
            curve,
            factor: match mode {
                Oversample::None => 1,
                Oversample::Two => 2,
                Oversample::Four => 4,
            },
            previous: 0.0,
        })
    }
    fn at(&self, x: f64) -> f64 {
        if x.is_nan() {
            return 0.0;
        }
        let u = (x.clamp(-1.0, 1.0) + 1.0) * 0.5 * (self.curve.len() - 1) as f64;
        let i = (u as usize).min(self.curve.len() - 2);
        let f = u - i as f64;
        (1.0 - f) * self.curve[i] as f64 + f * self.curve[i + 1] as f64
    }
    /// Linear upsampling followed by a box low-pass before decimation.
    pub fn process(&mut self, x: &mut [f32], b: &mut Budget<'_>) -> Result<()> {
        for v in x {
            b.spend(self.factor)?;
            let mut sum = 0.0;
            for k in 1..=self.factor {
                let f = k as f64 / self.factor as f64;
                sum += self.at((1.0 - f) * self.previous as f64 + f * *v as f64)
            }
            self.previous = *v;
            *v = (sum / self.factor as f64) as f32
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
pub struct Dynamics {
    pub threshold: f64,
    pub knee: f64,
    pub ratio: f64,
    pub attack: f64,
    pub release: f64,
}
impl Default for Dynamics {
    fn default() -> Self {
        Self {
            threshold: -24.0,
            knee: 30.0,
            ratio: 12.0,
            attack: 0.003,
            release: 0.25,
        }
    }
}
impl Dynamics {
    /// Quadratic soft knee in dB, tangent to the unity and ratio lines.
    pub fn curve(self, db: f64) -> f64 {
        let start = self.threshold - self.knee / 2.0;
        let x = db - start;
        if x <= 0.0 {
            db
        } else if x >= self.knee {
            self.threshold + (db - self.threshold) / self.ratio
        } else {
            db + (self.ratio.recip() - 1.0) * x * x / (2.0 * self.knee)
        }
    }
    fn validate(self) -> Result<()> {
        for (v, min, max) in [
            (self.threshold, -100.0, 0.0),
            (self.knee, 0.0, 40.0),
            (self.ratio, 1.0, 20.0),
            (self.attack, 0.0, 1.0),
            (self.release, 0.0, 1.0),
        ] {
            if !(min..=max).contains(&v) {
                return Err(Error::Range);
            }
        }
        Ok(())
    }
}
pub struct Compressor {
    delay: crate::web_audio_sources::Delay,
    detector: f64,
    gain: f64,
    pub reduction: f64,
}
impl Compressor {
    pub fn new(channels: usize, sr: f64, b: &mut Budget<'_>) -> Result<Self> {
        if channels > 2 {
            return Err(Error::Channels);
        }
        Ok(Self {
            delay: crate::web_audio_sources::Delay::new(channels, sr, 0.006, b)?,
            detector: 0.0,
            gain: 1.0,
            reduction: 0.0,
        })
    }
    /// Linked peak detection, instant detector attack, exponential release and
    /// an envelope that travels 10 dB in the selected attack or release time.
    pub fn process(&mut self, x: &Buffer, d: Dynamics, b: &mut Budget<'_>) -> Result<Buffer> {
        d.validate()?;
        b.spend(QUANTUM)?;
        let mut out = self.delay.process(x, &[0.006; QUANTUM], b)?;
        let sr = x.rate();
        let makeup = 10.0f64.powf(-0.6 * d.curve(0.0) / 20.0);
        let step = |t: f64| {
            if t == 0.0 {
                0.0
            } else {
                10.0f64.powf(-0.5 / (t * sr))
            }
        };
        for i in 0..QUANTUM {
            let mut peak = 0.0f64;
            for ch in 0..x.channels() {
                peak = peak.max((x.channel(ch)?[i] as f64).abs())
            }
            let db = 20.0 * peak.log10();
            let target = if peak < 0.0001 {
                1.0
            } else {
                10.0f64.powf((d.curve(db) - db) / 20.0)
            };
            let releasing = target > self.gain;
            let detector_rate = if releasing {
                1.0 - step(d.release * 0.2)
            } else {
                1.0
            };
            self.detector = (self.detector + detector_rate * (target - self.detector)).min(1.0);
            if releasing {
                let rise = step(d.release);
                self.gain = if rise == 0.0 {
                    target
                } else {
                    (self.gain / rise).min(target)
                }
            } else {
                self.gain += (self.detector - self.gain) * (1.0 - step(d.attack))
            }
            let applied = self.gain * makeup;
            self.reduction = 20.0 * applied.log10();
            for ch in 0..x.channels() {
                out.channel_mut(ch)?[i] *= applied as f32
            }
        }
        Ok(out)
    }
}
pub struct Convolver {
    ir: Buffer,
    history: Buffer,
    index: usize,
    scale: f64,
}
impl Convolver {
    pub fn new(ir: Buffer, inputs: usize, normalize: bool, b: &mut Budget<'_>) -> Result<Self> {
        if !matches!(ir.channels(), 1 | 2 | 4) || !matches!(inputs, 1 | 2) {
            return Err(Error::Channels);
        }
        let mut scale = 1.0;
        if normalize {
            let mut sum = 0.0;
            for ch in 0..ir.channels() {
                b.spend(ir.frames())?;
                for &x in ir.channel(ch)? {
                    sum += (x as f64).powi(2)
                }
            }
            let rms = (sum / (ir.frames() * ir.channels()) as f64).sqrt();
            let power = if rms.is_finite() {
                rms.max(0.000125)
            } else {
                0.000125
            };
            scale = 0.00125 * 44100.0 / (ir.rate() * power);
            if ir.channels() == 4 {
                scale *= 0.5
            }
        }
        let history = Buffer::new(inputs, ir.frames(), ir.rate(), b)?;
        Ok(Self {
            ir,
            history,
            index: 0,
            scale,
        })
    }
    pub fn tail(&self) -> usize {
        self.ir.frames() - 1
    }
    pub fn process(&mut self, x: &Buffer, b: &mut Budget<'_>) -> Result<Buffer> {
        if x.channels() != self.history.channels() || x.rate() != self.ir.rate() {
            return Err(Error::Channels);
        }
        let n = self.ir.frames();
        let inputs = x.channels();
        let kernels = self.ir.channels();
        let outputs = inputs.max(kernels.min(2));
        let mut out = Buffer::new(outputs, x.frames(), x.rate(), b)?;
        for i in 0..x.frames() {
            for ch in 0..inputs {
                self.history.channel_mut(ch)?[self.index] = x.channel(ch)?[i]
            }
            for ch in 0..outputs {
                let mut sum = 0.0;
                for side in 0..if kernels == 4 { 2 } else { 1 } {
                    let source = if kernels == 4 { side } else { ch };
                    let kernel = if kernels == 4 {
                        side * 2 + ch
                    } else {
                        ch.min(kernels - 1)
                    };
                    let samples = self.history.channel(source.min(inputs - 1))?;
                    let taps = self.ir.channel(kernel)?;
                    b.spend(n)?;
                    for (j, &v) in taps.iter().enumerate() {
                        sum += v as f64 * samples[(self.index + n - j) % n] as f64
                    }
                }
                out.channel_mut(ch)?[i] = (sum * self.scale) as f32
            }
            self.index = (self.index + 1) % n
        }
        Ok(out)
    }
}
pub struct Analyser {
    ring: Vec<f32>,
    next: usize,
    smoothed: Vec<f64>,
    tau: f64,
    min: f64,
    max: f64,
    dirty: bool,
}
impl Analyser {
    pub fn new(n: usize, tau: f64, min: f64, max: f64, b: &mut Budget<'_>) -> Result<Self> {
        if !(32..=32768).contains(&n) || !n.is_power_of_two() {
            return Err(Error::Length);
        }
        if !(0.0..=1.0).contains(&tau) || !min.is_finite() || !max.is_finite() || min >= max {
            return Err(Error::Range);
        }
        b.allocate(2 * n)?;
        Ok(Self {
            ring: vec![0.0; n],
            next: 0,
            smoothed: vec![0.0; n / 2],
            tau,
            min,
            max,
            dirty: true,
        })
    }
    pub fn push(&mut self, x: &Buffer, b: &mut Budget<'_>) -> Result<()> {
        let mono = mix(x, 1, Interpretation::Speakers, b)?;
        for &v in mono.channel(0)? {
            self.ring[self.next] = v;
            self.next = (self.next + 1) % self.ring.len()
        }
        self.dirty = true;
        Ok(())
    }
    pub fn time(&self) -> Vec<f32> {
        self.ring[self.next..]
            .iter()
            .chain(&self.ring[..self.next])
            .copied()
            .collect()
    }
    pub fn time_bytes(&self) -> Vec<u8> {
        self.time()
            .iter()
            .map(|&v| (128.0 * (1.0 + v)).floor() as u8)
            .collect()
    }
    pub fn spectrum(&mut self, b: &mut Budget<'_>) -> Result<Vec<f32>> {
        let n = self.ring.len();
        b.allocate(n / 2)?;
        if self.dirty {
            b.allocate(2 * n)?;
            let mut bins = vec![(0.0f64, 0.0f64); n];
            for i in 0..n {
                b.spend(1)?;
                let theta = TAU * i as f64 / n as f64;
                let w = 0.42 - 0.5 * theta.cos() + 0.08 * (2.0 * theta).cos();
                let rev = i.reverse_bits() >> (usize::BITS - n.trailing_zeros());
                bins[rev].0 = self.ring[(i + self.next) % n] as f64 * w
            }
            let mut len = 2;
            while len <= n {
                for group in bins.chunks_exact_mut(len) {
                    b.spend(len)?;
                    for k in 0..len / 2 {
                        let (s, c) = (-TAU * k as f64 / len as f64).sin_cos();
                        let (x, y) = group[k];
                        let (a, d) = group[k + len / 2];
                        let (re, im) = (a * c - d * s, a * s + d * c);
                        group[k] = (x + re, y + im);
                        group[k + len / 2] = (x - re, y - im)
                    }
                }
                len *= 2
            }
            for (v, (x, y)) in self.smoothed.iter_mut().zip(bins) {
                let next = self.tau * *v + (1.0 - self.tau) * x.hypot(y) / n as f64;
                *v = if next.is_finite() { next } else { 0.0 }
            }
            self.dirty = false
        }
        Ok(self
            .smoothed
            .iter()
            .map(|v| (20.0 * v.log10()) as f32)
            .collect())
    }
    pub fn frequency_bytes(&mut self, b: &mut Budget<'_>) -> Result<Vec<u8>> {
        Ok(self
            .spectrum(b)?
            .into_iter()
            .map(|v| (255.0 * (v as f64 - self.min) / (self.max - self.min)).floor() as u8)
            .collect())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            samples: 100000,
            work: 1000000,
            stop: &|| false,
        }
    }
    #[test]
    fn biquad_response() {
        use Kind::*;
        for kind in [
            Lowpass, Highpass, Bandpass, LowShelf, HighShelf, Peaking, Notch, Allpass,
        ] {
            let f = Iir::biquad(kind, 1000.0, 0.0, 1.0, 6.0, 48000.0).unwrap();
            let (v, phase) = f.response(1000.0, 48000.0);
            assert!(phase.is_finite());
            assert!(f.response(24001.0, 48000.0).0.is_nan());
            match kind {
                Bandpass | Allpass => assert!((v - 1.0).abs() < 1e-8),
                Notch => assert!(v < 1e-8),
                Peaking => assert!((v - 10.0f64.powf(0.3)).abs() < 1e-7),
                LowShelf | HighShelf => assert!((v - 10.0f64.powf(0.15)).abs() < 1e-7),
                _ => assert!((v - 10.0f64.powf(0.05)).abs() < 1e-7),
            }
        }
    }
    #[test]
    fn feedback_and_shapes() {
        let mut f = Iir::new(&[2.0], &[2.0, -1.0]).unwrap();
        let mut y = [0.0; 3];
        f.process(&[1.0, 0.0, 0.0], &mut y, &mut b()).unwrap();
        assert_eq!(y, [1.0, 0.5, 0.25]);
        assert!(matches!(Iir::new(&[0.0], &[1.0]), Err(Error::Coefficients)));
        for (mode, want) in [
            (Oversample::None, 1.0),
            (Oversample::Two, 0.75),
            (Oversample::Four, 0.625),
        ] {
            let mut s = Shaper::new(vec![-1.0, 0.0, 1.0], mode, &mut b()).unwrap();
            let mut x = [1.0, 1.0];
            s.process(&mut x, &mut b()).unwrap();
            assert_eq!(x, [want, 1.0])
        }
    }
    #[test]
    fn knee_and_lookahead() {
        let d = Dynamics {
            attack: 0.0,
            ..Dynamics::default()
        };
        assert_eq!(d.curve(-40.0), -40.0);
        let mut c = Compressor::new(1, 1000.0, &mut b()).unwrap();
        let mut x = Buffer::new(1, 128, 1000.0, &mut b()).unwrap();
        x.channel_mut(0).unwrap().fill(1.0);
        let y = c.process(&x, d, &mut b()).unwrap();
        assert_eq!(&y.channel(0).unwrap()[..6], &[0.0; 6]);
        assert!(c.reduction < 0.0);
        assert!(y.channel(0).unwrap()[6] > 0.0)
    }
    #[test]
    fn convolution_and_tail() {
        let mut ir = Buffer::new(1, 2, 44100.0, &mut b()).unwrap();
        ir.copy_to(0, 0, &[1.0, 0.5]).unwrap();
        let mut c = Convolver::new(ir, 1, false, &mut b()).unwrap();
        let mut x = Buffer::new(1, 1, 44100.0, &mut b()).unwrap();
        x.channel_mut(0).unwrap()[0] = 1.0;
        assert_eq!(c.process(&x, &mut b()).unwrap().channel(0).unwrap(), [1.0]);
        x.channel_mut(0).unwrap()[0] = 0.0;
        assert_eq!(c.process(&x, &mut b()).unwrap().channel(0).unwrap(), [0.5]);
        assert_eq!(c.tail(), 1);
    }
    #[test]
    fn blackman_dc_and_smoothing() {
        let mut a = Analyser::new(32, 0.5, -100.0, 0.0, &mut b()).unwrap();
        assert_eq!(a.frequency_bytes(&mut b()).unwrap(), [0; 16]);
        assert_eq!(a.time_bytes(), [128; 32]);
        let mut x = Buffer::new(1, 128, 48000.0, &mut b()).unwrap();
        x.channel_mut(0).unwrap().fill(1.0);
        a.push(&x, &mut b()).unwrap();
        let v = a.spectrum(&mut b()).unwrap();
        assert!((v[0] - 20.0 * 0.21f32.log10()).abs() < 1e-5);
        assert_eq!(v, a.spectrum(&mut b()).unwrap());
        assert_eq!(a.time_bytes(), [255; 32]);
        assert!(matches!(
            Analyser::new(33, 0.0, -1.0, 1.0, &mut b()),
            Err(Error::Length)
        ));
        assert!(matches!(
            Analyser::new(32, 1.1, -1.0, 1.0, &mut b()),
            Err(Error::Range)
        ));
        assert_eq!(
            a.spectrum(&mut Budget { samples: 0, ..b() }),
            Err(Error::Limit)
        );
        assert_eq!(
            a.spectrum(&mut Budget {
                stop: &|| true,
                ..b()
            }),
            Err(Error::Cancelled)
        )
    }
}
#[test]
fn normalization_and_stereo_routing() {
    let mut b = Budget {
        samples: 1024,
        work: 1024,
        stop: &|| false,
    };
    let mut ir = Buffer::new(4, 1, 44100.0, &mut b).unwrap();
    for (i, value) in [1.0, 2.0, 3.0, 4.0].into_iter().enumerate() {
        ir.channel_mut(i).unwrap()[0] = value;
    }
    let mut c = Convolver::new(ir, 2, true, &mut b).unwrap();
    let mut x = Buffer::new(2, 1, 44100.0, &mut b).unwrap();
    x.channel_mut(0).unwrap()[0] = 1.0;
    x.channel_mut(1).unwrap()[0] = 2.0;
    let y = c.process(&x, &mut b).unwrap();
    let scale = 0.00125 * 0.5 / 7.5f32.sqrt();
    assert!((y.channel(0).unwrap()[0] - 7.0 * scale).abs() < 1e-8);
    assert!((y.channel(1).unwrap()[0] - 10.0 * scale).abs() < 1e-8);
}
