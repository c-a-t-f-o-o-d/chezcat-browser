//! Double-precision model of CELT synthesis for tests, written from the
//! defining sums. It shares no code, tables or structure with the decoder:
//! blocks are evaluated directly over their full padded length and summed on
//! one absolute timeline, then each filter runs over the whole signal.

use std::f64::consts::{FRAC_PI_2, PI};

/// Period, gain and three taps.
pub type Comb = (usize, f64, [f64; 3]);

pub const TAPS: [[f64; 3]; 3] = [
    [0.306_640_625_0, 0.217_041_015_6, 0.129_638_671_9],
    [0.463_867_187_5, 0.268_066_406_2, 0.0],
    [0.799_804_687_5, 0.100_097_656_2, 0.0],
];

pub struct Frame {
    /// Length of each block and how many blocks are interleaved.
    pub block: usize,
    pub blocks: usize,
    pub spectrum: Vec<f32>,
    /// The post-filter that the frame signals.
    pub target: Option<Comb>,
}

/// Window over all `2 * n` samples: zeros, slope, ones, slope, zeros.
fn window(n: usize, i: usize) -> f64 {
    let i = i.min(2 * n - 1 - i);
    let zeros = (n - 120) / 2;
    if i < zeros {
        0.0
    } else if i < zeros + 120 {
        let s = (PI * ((i - zeros) as f64 + 0.5) / 240.0).sin();
        (FRAC_PI_2 * s * s).sin()
    } else {
        1.0
    }
}

/// `cos(pi / n * (i + 1/2 + n/2) * (k + 1/2))`, reduced in integers first.
fn cosines(n: usize) -> impl Fn(usize, usize) -> f64 {
    let table: Vec<f64> = (0..8 * n)
        .map(|i| (PI * i as f64 / (4 * n) as f64).cos())
        .collect();
    move |i, k| table[(2 * i + 1 + n) * (2 * k + 1) % (8 * n)]
}

/// Windowed inverse of one block, without the zero padding.
pub fn inverse(spectrum: &[f32]) -> Vec<f64> {
    let n = spectrum.len();
    let cos = cosines(n);
    let zeros = (n - 120) / 2;
    let nonzero: Vec<_> = (0..n).filter(|&k| spectrum[k] != 0.0).collect();
    (zeros..2 * n - zeros)
        .map(|i| {
            let sum: f64 = nonzero
                .iter()
                .map(|&k| f64::from(spectrum[k]) * cos(i, k))
                .sum();
            window(n, i) * sum
        })
        .collect()
}

/// Forward transform of `signal` for the block whose output starts at `start`.
/// The factor `2 / n` is the one that makes `inverse` reconstruct exactly.
pub fn forward(signal: &[f64], start: usize, n: usize) -> Vec<f64> {
    let cos = cosines(n);
    let zeros = (n - 120) / 2;
    (0..n)
        .map(|k| {
            let sum: f64 = (zeros..2 * n - zeros)
                .map(|i| {
                    let x = signal.get(start + i - zeros).copied().unwrap_or(0.0);
                    x * window(n, i) * cos(i, k)
                })
                .sum();
            2.0 / n as f64 * sum
        })
        .collect()
}

/// One channel, every frame, from a cleared state.
pub fn synthesize(frames: &[Frame]) -> Vec<f64> {
    let total: usize = frames.iter().map(|f| f.block * f.blocks).sum();
    let mut signal = vec![0.0; total + 120];
    let mut old = vec![None; total];
    let mut new = vec![None; total];
    let mut mix = vec![1.0; total];
    // Ramps on one timeline: position, and the filters before and after.
    let mut ramps: Vec<(usize, Option<Comb>, Option<Comb>)> = Vec::new();
    let mut start = 0;
    for f in frames {
        let len = f.block * f.blocks;
        for b in 0..f.blocks {
            let part: Vec<f32> = (0..f.block).map(|k| f.spectrum[k * f.blocks + b]).collect();
            for (i, y) in inverse(&part).into_iter().enumerate() {
                signal[start + b * f.block + i] += y;
            }
        }
        // A target takes effect 120 samples into its frame. A frame that short
        // leaves it to the start of the next one.
        ramps.push((start + 120, None, f.target));
        start += len;
    }
    for i in 1..ramps.len() {
        ramps[i].1 = ramps[i - 1].2;
    }
    for (r, &(at, from, to)) in ramps.iter().enumerate() {
        let next = ramps.get(r + 1).map_or(total, |r| r.0);
        for i in at..next {
            (old[i], new[i]) = (from, to);
            mix[i] = if i < at + 120 {
                window(120, i - at).powi(2)
            } else {
                1.0
            };
        }
    }
    signal.truncate(total);
    for i in 0..total {
        let wet = |c: Option<Comb>| {
            c.map_or(0.0, |(t, g, taps)| {
                let y = |d: usize| if i >= d { signal[i - d] } else { 0.0 };
                g * (taps[0] * y(t)
                    + taps[1] * (y(t - 1) + y(t + 1))
                    + taps[2] * (y(t - 2) + y(t + 2)))
            })
        };
        let add = (1.0 - mix[i]) * wet(old[i]) + mix[i] * wet(new[i]);
        signal[i] += add;
    }
    let mut last = 0.0;
    for s in &mut signal {
        last = *s + 0.850_006_103_5 * last;
        *s = last;
    }
    signal
}

/// Small deterministic generator.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }

    /// Uniform in [-1, 1).
    pub fn signed(&mut self) -> f32 {
        self.below(1 << 24) as f32 / (1 << 23) as f32 - 1.0
    }
}
