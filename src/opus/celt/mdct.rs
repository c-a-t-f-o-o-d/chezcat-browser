//! Inverse MDCT with the low-overlap window (RFC 6716 section 4.3.7).
//!
//! The output is the plain cosine sum. The factor 1/2 in the RFC text belongs to
//! a different normalization of the sum (CELT specification section 8).

use super::super::OpusError;
use super::filter::window;
use std::f64::consts::PI;

/// Samples shared by adjacent blocks. The same for every frame size.
pub const OVERLAP: usize = 120;

type Complex = [f32; 2];

fn mul(a: Complex, b: Complex) -> Complex {
    [a[0] * b[0] - a[1] * b[1], a[0] * b[1] + a[1] * b[0]]
}

/// `exp(-2 * pi * i * turns)`
fn unit(turns: f64) -> Complex {
    let (sin, cos) = (2.0 * PI * turns).sin_cos();
    [cos as f32, -sin as f32]
}

/// Transform for one block of `n` coefficients, `n` being 120, 240, 480 or 960.
#[derive(Debug, Clone)]
pub struct InverseMdct {
    n: usize,
    /// Radices whose product is `n / 2`.
    radices: Vec<usize>,
    /// Roots of unity of order `n / 2`.
    roots: Vec<Complex>,
    /// Applied before and after the FFT.
    rotation: Vec<Complex>,
    window: [f32; OVERLAP],
    work: Vec<Complex>,
    spare: Vec<Complex>,
}

impl InverseMdct {
    /// Fails for any size that CELT does not use.
    pub fn new(n: usize) -> Result<Self, OpusError> {
        if !matches!(n, 120 | 240 | 480 | 960) {
            return Err(OpusError::CoderParameter);
        }
        let half = n / 2;
        let mut radices = Vec::new();
        let mut rest = half;
        for radix in [4, 2, 3, 5] {
            while rest.is_multiple_of(radix) {
                radices.push(radix);
                rest /= radix;
            }
        }
        debug_assert_eq!(rest, 1);
        Ok(Self {
            n,
            radices,
            roots: (0..half).map(|i| unit(i as f64 / half as f64)).collect(),
            rotation: (0..half)
                .map(|i| unit((i as f64 + 0.125) / (2 * n) as f64))
                .collect(),
            window: window(),
            work: vec![[0.0; 2]; half],
            spare: vec![[0.0; 2]; half],
        })
    }

    /// Adds one windowed block to `out`, which holds `n + OVERLAP` samples and
    /// starts where the window becomes nonzero. Coefficient `k` is
    /// `spectrum[first + stride * k]`.
    pub fn add_block(&mut self, spectrum: &[f32], first: usize, stride: usize, out: &mut [f32]) {
        let n = self.n;
        debug_assert_eq!(out.len(), n + OVERLAP);
        // The 2n outputs are a DCT-IV of the input, extended by its symmetries.
        // The DCT-IV pairs even inputs with reversed odd ones as n/2 complex
        // values.
        let x = |k: usize| spectrum[first + stride * k];
        for (i, (z, &r)) in self.work.iter_mut().zip(&self.rotation).enumerate() {
            *z = mul([x(2 * i), x(n - 1 - 2 * i)], r);
        }
        self.fft();
        for (z, &r) in self.work.iter_mut().zip(&self.rotation) {
            *z = mul(*z, r);
        }
        let dct = |m: usize| {
            if m.is_multiple_of(2) {
                self.work[m / 2][0]
            } else {
                -self.work[(n - 1 - m) / 2][1]
            }
        };
        let edge = OVERLAP / 2;
        for (i, out) in out.iter_mut().enumerate() {
            let value = if i < edge {
                dct(n - edge + i)
            } else if i < n + edge {
                -dct(n + edge - 1 - i)
            } else {
                -dct(i - n - edge)
            };
            let gain = if i < OVERLAP {
                self.window[i]
            } else if i >= n {
                self.window[n + OVERLAP - 1 - i]
            } else {
                1.0
            };
            *out += gain * value;
        }
    }

    /// Mixed-radix self-sorting FFT of `work`.
    fn fft(&mut self) {
        let total = self.work.len();
        let mut stride = 1;
        for &radix in &self.radices {
            let groups = total / stride / radix;
            for p in 0..groups {
                for q in 0..stride {
                    for k in 0..radix {
                        let mut sum = [0.0f32; 2];
                        for j in 0..radix {
                            let root = self.roots[j * k % radix * (total / radix)];
                            let term = mul(self.work[q + stride * (p + groups * j)], root);
                            sum = [sum[0] + term[0], sum[1] + term[1]];
                        }
                        self.spare[q + stride * (radix * p + k)] =
                            mul(sum, self.roots[stride * p * k]);
                    }
                }
            }
            std::mem::swap(&mut self.work, &mut self.spare);
            stride *= radix;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_oracle::{inverse, Random};
    use super::*;

    const SIZES: [usize; 4] = [120, 240, 480, 960];

    fn block(transform: &mut InverseMdct, spectrum: &[f32]) -> Vec<f32> {
        let mut out = vec![0.0; spectrum.len() + OVERLAP];
        transform.add_block(spectrum, 0, 1, &mut out);
        out
    }

    #[test]
    fn every_isolated_bin_matches_the_definition() {
        for n in SIZES {
            let mut transform = InverseMdct::new(n).unwrap();
            for k in 0..n {
                let mut spectrum = vec![0.0f32; n];
                spectrum[k] = 1.0;
                let got = block(&mut transform, &spectrum);
                for (i, (&a, b)) in got.iter().zip(inverse(&spectrum)).enumerate() {
                    assert!((f64::from(a) - b).abs() < 8e-7, "{n} {k} {i}: {a} {b}");
                }
            }
        }
    }

    #[test]
    fn random_blocks_match_the_definition() {
        let mut random = Random::new(1);
        for n in SIZES {
            let mut transform = InverseMdct::new(n).unwrap();
            for _ in 0..8 {
                let spectrum: Vec<f32> = (0..n).map(|_| random.signed()).collect();
                let got = block(&mut transform, &spectrum);
                for (&a, b) in got.iter().zip(inverse(&spectrum)) {
                    assert!((f64::from(a) - b).abs() < 4e-5, "{n}: {a} {b}");
                }
            }
        }
    }

    #[test]
    fn other_sizes_are_refused() {
        for n in [0, 1, 2, 60, 119, 121, 360, 1920, usize::MAX] {
            assert!(InverseMdct::new(n).is_err(), "{n}");
        }
    }

    #[test]
    fn absolute_scale() {
        // cos(pi / 960 * (540 + 960 - 59.5) * 0.5), worked separately.
        let mut spectrum = [0.0; 960];
        spectrum[0] = 1.0;
        let got = block(&mut InverseMdct::new(960).unwrap(), &spectrum)[540];
        assert!((got + 0.707_685_04).abs() < 1e-6, "{got}");
        // One unit bin has an energy of n / 2 over its whole block.
        for n in SIZES {
            let mut spectrum = vec![0.0; n];
            spectrum[n / 3] = 1.0;
            let out = block(&mut InverseMdct::new(n).unwrap(), &spectrum);
            let energy: f32 = out.iter().map(|x| x * x).sum();
            assert!(
                (2.0 * energy / n as f32 - 1.0).abs() < 1e-5,
                "{n}: {energy}"
            );
        }
    }

    #[test]
    fn stride_selects_one_interleaved_block() {
        let mut random = Random::new(2);
        let mixed: Vec<f32> = (0..960).map(|_| random.signed()).collect();
        let mut transform = InverseMdct::new(120).unwrap();
        for b in 0..8 {
            let plain: Vec<f32> = mixed.iter().skip(b).step_by(8).copied().collect();
            let mut out = vec![0.0; 240];
            transform.add_block(&mixed, b, 8, &mut out);
            assert_eq!(out, block(&mut transform, &plain));
        }
    }
}
