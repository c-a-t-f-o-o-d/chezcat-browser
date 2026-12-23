//! Band shapes (section 4.3.4 and sections 5 to 7 of the CELT specification):
//! budgets, splitting, pulses, spreading, folding, stereo and the repair of
//! empty short blocks.
//!
//! A mask has one bit per short block, set where the block may be or is
//! populated. Budgets are in 1/8 bit.

use super::super::{Icdf, OpusError, RangeDecoder};
use super::alloc::{width, Allocation};
use super::energy::Energy;
use super::pvq::{costs, log2_frac, pulses, Codebook, MAX_DIMENSIONS};
use super::tables::BAND_EDGES;
use super::{FrameConfig, BANDS};
use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_4, SQRT_2};

/// Coefficients per channel in the longest frame, coded or not.
const LONGEST: usize = 960;
pub type Shapes = [[f32; LONGEST]; 2];

/// How strongly pulses are smeared over their neighbors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spread {
    None,
    Light,
    Normal,
    Aggressive,
}

impl Spread {
    /// `total` is the size of the frame in bits.
    pub fn decode(dec: &mut RangeDecoder<'_>, total: u32) -> Self {
        let symbol = match Icdf::new(&[25, 23, 2, 0], 5) {
            Some(table) if dec.tell() + 4 <= total => dec.icdf(table),
            _ => 2,
        };
        [Self::None, Self::Light, Self::Normal, Self::Aggressive][symbol]
    }
}

/// What the shapes of a frame depend on besides the bitstream.
pub struct Plan<'a> {
    pub config: &'a FrameConfig,
    pub transient: bool,
    pub spread: Spread,
    pub tf: &'a [i8; BANDS],
    pub allocation: &'a Allocation,
    /// Bits of the frame that shapes may use, in 1/8 bit.
    pub total: i32,
    /// Whether intensity stereo may invert the right channel.
    pub inversion: bool,
}

/// Populated short blocks by band and channel.
pub type Masks = [[u32; 2]; BANDS];

pub fn next_noise(seed: u32) -> u32 {
    seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223)
}

/// Decodes unit shapes for all coded bands. `seed` drives the noise that fills
/// bands without pulses.
pub fn decode_shapes(
    dec: &mut RangeDecoder<'_>,
    plan: &Plan<'_>,
    seed: &mut u32,
    shapes: &mut Shapes,
) -> Result<Masks, OpusError> {
    let config = plan.config;
    let a = plan.allocation;
    let lm = config.size.lm();
    let edge = |b: usize| usize::from(BAND_EDGES[b]) << lm;
    let (start, end) = (config.start, config.end);
    let blocks = if plan.transient { 1usize << lm } else { 1 };
    let every = (1u32 << blocks) - 1;
    let first = edge(start);

    // Decoded shapes scaled by the square root of their length.
    let mut history = [[0.0f32; LONGEST]; 2];
    let mut masks = [[0; 2]; BANDS];
    let mut dual = a.dual_stereo;
    let mut balance = a.balance;
    let mut anchor = None;
    let mut advance = true;
    let mut coder = Coder {
        dec,
        left: 0,
        seed: *seed,
        spread: plan.spread,
        tf: 0,
        log_width: 0,
        intensity: false,
        inversion: plan.inversion,
    };
    for band in config.coded_bands() {
        let range = edge(band)..edge(band + 1);
        let n = range.len();
        let before = coder.dec.tell_frac() as i32;
        coder.left = plan.total - before - 1;
        coder.tf = plan.tf[band].into();
        coder.log_width = log2_frac(width(band));
        coder.intensity = band >= a.intensity;
        let mut budget = 0;
        if band < a.coded_end {
            let part = balance / (a.coded_end - band).min(3) as i32;
            budget = (a.shape[band] + part).min(coder.left + 1).clamp(0, 16383);
        }

        if band == start + 1 {
            // RFC 8251 section 9: the second band can be wider than the first.
            let extra = n - (range.start - first).min(n);
            for h in &mut history {
                h.copy_within(range.start - extra..range.start, range.start);
            }
        }
        if (range.start >= first + n || band == start + 1) && (advance || anchor.is_none()) {
            anchor = Some(range.start);
        }
        advance = budget > 8 * n as i32;
        if dual && band == a.intensity {
            dual = false;
            let [left, right] = &mut history;
            for (l, r) in left.iter_mut().zip(right).take(range.start).skip(first) {
                *l = 0.5 * (*l + *r);
            }
        }

        let useful = plan.spread != Spread::Aggressive || blocks > 1 || coder.tf < 0;
        let source = anchor
            .filter(|_| useful)
            .map(|at| at.saturating_sub(n).max(first));
        let eligible = source.map_or([every; 2], |from| {
            let mut out = [0; 2];
            for b in (start..band).filter(|&b| edge(b + 1) > from && edge(b) < from + n) {
                out[0] |= masks[b][0];
                out[1] |= masks[b][1];
            }
            out
        });
        let mut fold = [[0.0; MAX_DIMENSIONS]; 2];
        if let Some(from) = source {
            for (f, h) in fold.iter_mut().zip(&history) {
                f[..n].copy_from_slice(&h[from..from + n]);
            }
        }
        let [f0, f1] = &mut fold;
        let f0 = source.map(|_| &mut f0[..n]);
        let f1 = source.map(|_| &mut f1[..n]);

        let [x, y] = shapes;
        let (x, y) = (&mut x[range.clone()], &mut y[range.clone()]);
        let [hx, hy] = &mut history;
        let save = |h: &mut [f32; LONGEST], x: &[f32]| {
            let scale = (n as f32).sqrt();
            for (h, x) in h[range.clone()].iter_mut().zip(x) {
                *h = scale * x;
            }
        };
        if dual {
            let half = budget / 2;
            masks[band][0] = coder.vector(x, half, blocks, f0, lm, 1.0, eligible[0])?;
            masks[band][1] = coder.vector(y, half, blocks, f1, lm, 1.0, eligible[1])?;
            save(hx, x);
            save(hy, y);
        } else {
            let mask = eligible[0] | eligible[1];
            let mask = if config.channels == 2 {
                coder.joint(x, y, budget, blocks, f0, lm, mask, |x| save(hx, x))?
            } else {
                let mask = coder.vector(x, budget, blocks, f0, lm, 1.0, eligible[0])?;
                save(hx, x);
                mask
            };
            masks[band] = [mask; 2];
        }
        balance += a.shape[band] - (coder.dec.tell_frac() as i32 - before);
    }
    debug_assert!(end <= BANDS);
    *seed = coder.seed;
    Ok(masks)
}

struct Coder<'a, 'd> {
    dec: &'a mut RangeDecoder<'d>,
    /// What all shapes together may still use.
    left: i32,
    seed: u32,
    spread: Spread,
    /// Time-frequency adjustment of the band.
    tf: i32,
    log_width: i32,
    intensity: bool,
    inversion: bool,
}

/// The division of a vector in two.
struct Split {
    /// 0 to 16384 for a quarter turn from the first half to the second.
    angle: i32,
    gains: [f32; 2],
    /// Budget moved from the second half to the first.
    delta: i32,
    inverted: bool,
}

impl Split {
    fn new(angle: i32, n: usize, inverted: bool) -> Self {
        let (u, v, delta) = match angle {
            0 => (32767, 0, -16384),
            16384 => (0, 32767, 16384),
            _ => {
                let (u, v) = (cosine(angle), cosine(16384 - angle));
                let delta = round_mul((n as i32 - 1) << 7, log_gain(v) - log_gain(u));
                (u, v, delta)
            }
        };
        Self {
            angle,
            gains: [u as f32 / 32768.0, v as f32 / 32768.0],
            delta,
            inverted,
        }
    }

    fn first(&self, budget: i32) -> i32 {
        ((budget - self.delta) / 2).clamp(0, budget)
    }
}

/// Rounded product of fractions of 32768.
fn round_mul(a: i32, b: i32) -> i32 {
    (a * b + 16384) >> 15
}

fn cosine(angle: i32) -> i32 {
    let z = (angle * angle + 4096) >> 13;
    let poly = 8277 + round_mul(-626, z);
    32768 - z + round_mul(z, -7651 + round_mul(z, poly))
}

/// Base 2 logarithm in units of 1/2048, up to a constant.
fn log_gain(x: i32) -> i32 {
    let bits = 32 - x.leading_zeros() as i32;
    let w = x << (15 - bits);
    2048 * bits + round_mul(w, 7932 + round_mul(w, -2597))
}

/// Number of steps between the end points of a split angle.
fn resolution(n: usize, log: i32, budget: i32, stereo: bool) -> i32 {
    const STEPS: [i32; 8] = [16384, 17866, 19483, 21247, 23170, 25267, 27554, 30048];
    let pair = stereo && n == 2;
    let freedom = if pair { 2 } else { 2 * n as i32 - 1 };
    let offset = (log >> 1) - if pair { 16 } else { 4 };
    let r = ((budget + freedom * offset) / freedom)
        .min(budget - log - 32)
        .min(64);
    if r < 4 {
        1
    } else {
        ((STEPS[r as usize % 8] >> (14 - r / 8)) + 1) >> 1 << 1
    }
}

impl Coder<'_, '_> {
    /// Reads how a vector divides into halves of `n` samples and deducts the
    /// cost from `budget`.
    fn split(
        &mut self,
        n: usize,
        budget: &mut i32,
        blocks: usize,
        level: i32,
        stereo: bool,
    ) -> Result<Split, OpusError> {
        let before = self.dec.tell_frac();
        let steps = if stereo && self.intensity {
            1
        } else {
            resolution(n, self.log_width + 8 * level, *budget, stereo)
        };
        let half = steps / 2;
        let mut inverted = false;
        let index = if steps == 1 {
            if stereo && *budget > 16 && self.left > 16 {
                inverted = self.dec.bit_logp(2)?;
            }
            0
        } else if stereo && n > 2 {
            // Three times as likely up to the middle as above it.
            let knee = 3 * (half + 1);
            let total = (knee + half) as u32;
            let v = self.dec.decode(total)? as i32;
            let (j, low, high) = if v < knee {
                (v / 3, v / 3 * 3, v / 3 * 3 + 3)
            } else {
                (v - knee + half + 1, v, v + 1)
            };
            self.dec.update(low as u32, high as u32, total)?;
            j
        } else if stereo || blocks > 1 {
            self.dec.uint(steps as u32 + 1)? as i32
        } else {
            let total = (half + 1) * (half + 1);
            let v = self.dec.decode(total as u32)? as i32;
            let (mut j, mut low, mut width) = (0, 0, 1);
            while v >= low + width {
                low += width;
                j += 1;
                width = 1 + j.min(steps - j);
            }
            self.dec
                .update(low as u32, (low + width) as u32, total as u32)?;
            j
        };
        let cost = (self.dec.tell_frac() - before) as i32;
        *budget -= cost;
        self.left -= cost;
        Ok(Split::new(16384 * index / steps, n, inverted))
    }

    /// One coefficient per channel: only a sign.
    fn sign(&mut self, x: &mut [f32]) -> Result<(), OpusError> {
        let negative = self.left >= 8 && {
            self.left -= 8;
            self.dec.raw_bits(1)? == 1
        };
        x[0] = if negative { -1.0 } else { 1.0 };
        Ok(())
    }

    /// One whole vector with its time-frequency change. `fold` is scratch
    /// space that holds the samples to fill gaps from.
    #[allow(clippy::too_many_arguments)]
    fn vector(
        &mut self,
        x: &mut [f32],
        budget: i32,
        blocks: usize,
        mut fold: Option<&mut [f32]>,
        lm: u32,
        gain: f32,
        mut mask: u32,
    ) -> Result<u32, OpusError> {
        let n = x.len();
        if n == 1 {
            self.sign(x)?;
            return Ok(1);
        }
        let mut parts = blocks;
        let up = self.tf.max(0) as u32;
        for level in 0..up {
            if let Some(f) = fold.as_deref_mut() {
                haar(f, 1 << level);
            }
            mask = (0..parts / 2).fold(0, |m, j| m | u32::from(mask >> (2 * j) & 3 != 0) << j);
            parts /= 2;
        }
        let mut down = 0;
        while down < -self.tf && (n / parts).is_multiple_of(2) {
            if let Some(f) = fold.as_deref_mut() {
                haar(f, parts);
            }
            mask |= mask << parts;
            parts *= 2;
            down += 1;
        }
        let lanes = parts << up;
        let mut scratch = [0.0; MAX_DIMENSIONS];
        let scratch = &mut scratch[..n];
        if parts > 1 {
            if let Some(f) = fold.as_deref_mut() {
                scratch.copy_from_slice(f);
                for (i, &x) in scratch.iter().enumerate() {
                    f[lane(lanes, blocks == 1, i % lanes) * (n / lanes) + i / lanes] = x;
                }
            }
        }
        mask = self.partition(x, budget, parts, fold.as_deref(), lm as i32, gain, mask)?;
        if parts > 1 {
            scratch.copy_from_slice(x);
            for (i, x) in x.iter_mut().enumerate() {
                *x = scratch[lane(lanes, blocks == 1, i % lanes) * (n / lanes) + i / lanes];
            }
        }
        for _ in 0..down {
            parts /= 2;
            mask |= mask >> parts;
            haar(x, parts);
        }
        for level in 0..up {
            mask = (0..parts).fold(0, |m, j| m | ((mask >> j & 1) * 3) << (2 * j));
            parts *= 2;
            haar(x, 1 << level);
        }
        Ok(mask & ((1 << blocks) - 1))
    }

    /// Splits a vector until each piece can be one codeword.
    #[allow(clippy::too_many_arguments)]
    fn partition(
        &mut self,
        x: &mut [f32],
        mut budget: i32,
        blocks: usize,
        fold: Option<&[f32]>,
        level: i32,
        gain: f32,
        mut mask: u32,
    ) -> Result<u32, OpusError> {
        let n = x.len();
        if level < 0 || n <= 2 || budget <= costs(n).max() + 11 {
            return self.leaf(x, budget, blocks, fold, gain, mask);
        }
        let (half, level) = (n / 2, level - 1);
        if blocks == 1 {
            mask = (mask & 1) * 3;
        }
        let parts = blocks.div_ceil(2);
        let mut split = self.split(half, &mut budget, blocks, level, false)?;
        if blocks > 1 && split.angle % 16384 != 0 {
            split.delta = if split.angle > 8192 {
                split.delta - (split.delta >> (4 - level))
            } else {
                (split.delta + ((half as i32) << 3 >> (5 - level))).min(0)
            };
        }
        let every = (1u32 << parts) - 1;
        let mut masks = [mask & every, mask >> parts & every];
        if split.angle == 0 {
            masks[1] = 0;
        } else if split.angle == 16384 {
            masks[0] = 0;
        }
        let first = split.first(budget);
        let mut budgets = [first, budget - first];
        let (x0, x1) = x.split_at_mut(half);
        let halves = [x0, x1];
        let folds = match fold.map(|f| f.split_at(half)) {
            Some((a, b)) => [Some(a), Some(b)],
            None => [None; 2],
        };
        let order = if budgets[0] >= budgets[1] {
            [0, 1]
        } else {
            [1, 0]
        };
        let mut result = 0;
        for (turn, i) in order.into_iter().enumerate() {
            let before = self.left;
            let gain = gain * split.gains[i];
            let m = self.partition(
                halves[i], budgets[i], parts, folds[i], level, gain, masks[i],
            )?;
            result |= m << (i * (blocks / 2));
            // Pass on what the first piece left unused.
            let unused = budgets[i] - (before - self.left);
            if turn == 0 && unused > 24 && split.gains[1 - i] > 0.0 {
                budgets[1 - i] += unused - 24;
            }
        }
        Ok(result)
    }

    /// One codeword, or folded samples or noise when there are no pulses.
    fn leaf(
        &mut self,
        x: &mut [f32],
        budget: i32,
        blocks: usize,
        fold: Option<&[f32]>,
        gain: f32,
        mask: u32,
    ) -> Result<u32, OpusError> {
        let n = x.len();
        let costs = costs(n);
        let mut index = costs.nearest(budget);
        while index > 0 && costs.of(index) > self.left {
            index -= 1;
        }
        self.left -= costs.of(index);
        let every = (1u32 << blocks) - 1;
        if index > 0 {
            let k = pulses(index);
            let mut y = [0i16; MAX_DIMENSIONS];
            let y = &mut y[..n];
            Codebook::new(n, k)?.decode(self.dec, y)?;
            let power: i32 = y.iter().map(|&y| i32::from(y) * i32::from(y)).sum();
            let scale = gain / (power as f32).sqrt();
            for (x, &y) in x.iter_mut().zip(&*y) {
                *x = scale * f32::from(y);
            }
            let mut mask = 0;
            for (j, group) in y.chunks(n / blocks).enumerate() {
                mask |= u32::from(group.iter().any(|&y| y != 0)) << j;
            }
            unspread(x, k, self.spread, blocks);
            return Ok(mask & every);
        }
        let mask = mask & every;
        if mask == 0 {
            x.fill(0.0);
            return Ok(0);
        }
        for (i, x) in x.iter_mut().enumerate() {
            self.seed = next_noise(self.seed);
            *x = match fold {
                None => (self.seed as i32 >> 20) as f32,
                Some(f) if self.seed & 0x8000 != 0 => f[i] + 1.0 / 256.0,
                Some(f) => f[i] - 1.0 / 256.0,
            };
        }
        normalize(x, gain);
        Ok(if fold.is_none() { every } else { mask })
    }

    /// Two channels coded as mid and side, or as one of them alone. `save`
    /// receives the vector to fold from later.
    #[allow(clippy::too_many_arguments)]
    fn joint(
        &mut self,
        x: &mut [f32],
        y: &mut [f32],
        mut budget: i32,
        blocks: usize,
        fold: Option<&mut [f32]>,
        lm: u32,
        mask: u32,
        save: impl FnOnce(&[f32]),
    ) -> Result<u32, OpusError> {
        let n = x.len();
        if n == 1 {
            self.sign(x)?;
            self.sign(y)?;
            save(x);
            return Ok(1);
        }
        let split = self.split(n, &mut budget, blocks, lm as i32, true)?;
        let [mid, side] = split.gains;
        let result;
        if n == 2 {
            // The weaker vector is the other one turned by 90 degrees.
            let mut turn = 1.0;
            if split.angle % 16384 != 0 {
                budget -= 8;
                self.left -= 8;
                if self.dec.raw_bits(1)? == 1 {
                    turn = -1.0;
                }
            }
            let (a, b) = if split.angle > 8192 {
                (&mut *y, &mut *x)
            } else {
                (&mut *x, &mut *y)
            };
            result = self.vector(a, budget, blocks, fold, lm, 1.0, mask)?;
            save(a);
            b[0] = -turn * a[1];
            b[1] = turn * a[0];
            for (x, y) in x.iter_mut().zip(&mut *y) {
                let (m, s) = (mid * *x, side * *y);
                (*x, *y) = (m - s, m + s);
            }
        } else {
            let mid_mask = if split.angle == 16384 { 0 } else { mask };
            let first = split.first(budget);
            let mut budgets = [first, budget - first];
            let before = self.left;
            if budgets[0] >= budgets[1] {
                let m = self.vector(x, budgets[0], blocks, fold, lm, 1.0, mid_mask)?;
                let unused = budgets[0] - (before - self.left);
                if unused > 24 && split.angle != 0 {
                    budgets[1] += unused - 24;
                }
                result = m | self.vector(y, budgets[1], blocks, None, lm, side, 0)?;
            } else {
                let m = self.vector(y, budgets[1], blocks, None, lm, side, 0)?;
                let unused = budgets[1] - (before - self.left);
                if unused > 24 && split.angle != 16384 {
                    budgets[0] += unused - 24;
                }
                result = m | self.vector(x, budgets[0], blocks, fold, lm, 1.0, mid_mask)?;
            }
            save(x);
            merge(x, y, mid);
        }
        if split.inverted && self.inversion {
            y.iter_mut().for_each(|y| *y = -*y);
        }
        Ok(result)
    }
}

/// Unit mid and scaled side to unit left and right.
fn merge(x: &mut [f32], y: &mut [f32], mid: f32) {
    let dot: f32 = x.iter().zip(&*y).map(|(x, y)| x * y).sum();
    let side: f32 = y.iter().map(|y| y * y).sum();
    let power = [-2.0, 2.0].map(|sign| mid * mid + side + sign * mid * dot);
    if power[0] < 6e-4 || power[1] < 6e-4 {
        y.copy_from_slice(x);
        return;
    }
    let [left, right] = power.map(|p| 1.0 / p.sqrt());
    for (x, y) in x.iter_mut().zip(y) {
        let (m, s) = (mid * *x, *y);
        (*x, *y) = (left * (m - s), right * (m + s));
    }
}

fn normalize(x: &mut [f32], gain: f32) {
    let power: f32 = x.iter().map(|x| x * x).sum();
    let scale = gain / (power + 1e-15).sqrt();
    x.iter_mut().for_each(|x| *x *= scale);
}

/// Sums and differences of neighbors in each of `stride` interleaved lanes.
fn haar(x: &mut [f32], stride: usize) {
    for group in x.chunks_exact_mut(2 * stride) {
        let (a, b) = group.split_at_mut(stride);
        for (a, b) in a.iter_mut().zip(b) {
            (*a, *b) = (FRAC_1_SQRT_2 * (*a + *b), FRAC_1_SQRT_2 * (*a - *b));
        }
    }
}

/// Where lane `i` goes when interleaved blocks become contiguous. Lanes that
/// came from splitting a long block in time are in order of frequency.
fn lane(lanes: usize, long: bool, i: usize) -> usize {
    const ORDER: [u8; 30] = [
        1, 0, //
        3, 0, 2, 1, //
        7, 0, 4, 3, 6, 1, 5, 2, //
        15, 0, 8, 7, 12, 3, 11, 4, 14, 1, 9, 6, 13, 2, 10, 5,
    ];
    if long {
        ORDER[lanes - 2 + i].into()
    } else {
        i
    }
}

/// Undoes the rotation that spread `pulses` pulses over their neighbors.
fn unspread(x: &mut [f32], pulses: usize, spread: Spread, blocks: usize) {
    let factor = match spread {
        Spread::None => return,
        Spread::Light => 15.0,
        Spread::Normal => 10.0,
        Spread::Aggressive => 5.0,
    };
    if 2 * pulses >= x.len() {
        return;
    }
    let n = x.len() as f32;
    let ratio = n / (n + factor * pulses as f32);
    let (sin, cos) = (FRAC_PI_4 * ratio * ratio).sin_cos();
    let len = x.len() / blocks;
    // The square root of the length, rounded.
    let stride = (1..).find(|s| s * s + s >= len).unwrap_or(1);
    for block in x.chunks_mut(len) {
        if len >= 8 {
            rotate(block, stride, sin, cos);
        }
        rotate(block, 1, cos, sin);
    }
}

/// Rotates neighbors at distance `stride`, first pair to last and back again.
fn rotate(x: &mut [f32], stride: usize, cos: f32, sin: f32) {
    let len = x.len();
    let mut pair = |i: usize| {
        let (a, b) = (x[i], x[i + stride]);
        x[i] = cos * a - sin * b;
        x[i + stride] = sin * a + cos * b;
    };
    (0..len.saturating_sub(stride)).for_each(&mut pair);
    (0..len.saturating_sub(2 * stride)).rev().for_each(pair);
}

/// Puts noise into short blocks that received nothing. `previous` holds the
/// energies of the last two frames.
pub fn fill_collapsed(
    config: &FrameConfig,
    allocation: &Allocation,
    masks: &Masks,
    energy: &Energy,
    previous: [&Energy; 2],
    mut seed: u32,
    shapes: &mut Shapes,
) {
    let lm = config.size.lm();
    let blocks = 1usize << lm;
    for band in config.coded_bands() {
        let start = usize::from(BAND_EDGES[band]) << lm;
        let n = (width(band) as usize) << lm;
        let depth = (1 + allocation.shape[band]) / n as i32;
        let limit = 0.5 * (-0.125 * depth as f32).exp2();
        for (c, shapes) in shapes.iter_mut().enumerate().take(config.channels) {
            let [a, b] = previous.map(|e| {
                if config.channels == 1 {
                    e[0][band].max(e[1][band])
                } else {
                    e[c][band]
                }
            });
            let drop = (energy[c][band] - a.min(b)).max(0.0);
            let scale = if lm == 3 { SQRT_2 } else { 1.0 };
            let level = limit.min(2.0 * scale * (-drop).exp2()) / (n as f32).sqrt();
            let x = &mut shapes[start..start + n];
            let mut changed = false;
            for block in (0..blocks).filter(|k| masks[band][c] >> k & 1 == 0) {
                for x in x.iter_mut().skip(block).step_by(blocks) {
                    seed = next_noise(seed);
                    *x = if seed & 0x8000 != 0 { level } else { -level };
                }
                changed = true;
            }
            if changed {
                normalize(x, 1.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_oracle::Random;
    use super::*;

    #[test]
    fn specified_angles_and_noise() {
        assert_eq!(resolution(8, 24, 128, true), 4);
        assert_eq!(resolution(2, 8, 128, true), 90);
        assert_eq!((cosine(4096), cosine(12288)), (30274, 12540));
        assert_eq!(log_gain(12540) - log_gain(30274), -2611);
        assert_eq!(Split::new(4096, 8, false).delta, -71);
        let states = [1_013_904_223, 1_196_435_762, 3_519_870_697, 2_868_466_484];
        let mut seed = 0;
        for (state, high) in states.into_iter().zip([966, 1141, -740, -1361]) {
            seed = next_noise(seed);
            assert_eq!((seed, seed as i32 >> 20), (state, high));
        }
    }

    #[test]
    fn haar_undoes_itself_and_lanes_are_permutations() {
        let mut random = Random::new(1);
        for stride in [1, 2, 4, 8] {
            let x: Vec<f32> = (0..48).map(|_| random.signed()).collect();
            let mut y = x.clone();
            haar(&mut y, stride);
            haar(&mut y, stride);
            assert!(x.iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-6));
        }
        for lanes in [2, 4, 8, 16] {
            let mut seen: Vec<_> = (0..lanes).map(|i| lane(lanes, true, i)).collect();
            seen.sort_unstable();
            assert!(seen.into_iter().eq(0..lanes));
        }
    }

    #[test]
    fn spreading_matches_the_printed_sweeps() {
        let mut random = Random::new(2);
        for n in [2, 3, 4, 7, 8, 16, 22, 48, 88, 176] {
            for blocks in [1, 2, 4, 8] {
                if n % blocks != 0 {
                    continue;
                }
                let x: Vec<f32> = (0..n).map(|_| random.signed()).collect();
                let mut got = x.clone();
                unspread(&mut got, 1, Spread::Light, blocks);
                let len = n / blocks;
                let ratio = n as f64 / (n as f64 + 15.0);
                let phi = std::f64::consts::FRAC_PI_4 * ratio * ratio;
                let mut want: Vec<f64> = x.iter().map(|&x| x.into()).collect();
                let long = (len as f64).sqrt().round() as usize;
                let sweeps = [(long, phi.sin(), phi.cos()), (1, phi.cos(), phi.sin())];
                for block in want.chunks_mut(len) {
                    for &(d, p, q) in &sweeps[usize::from(len < 8)..] {
                        let up = 0..len.saturating_sub(d);
                        let down = (0..len.saturating_sub(2 * d)).rev();
                        for j in up.chain(down) {
                            let (a, b) = (block[j], block[j + d]);
                            block[j] = p * a - q * b;
                            block[j + d] = q * a + p * b;
                        }
                    }
                }
                if n <= 2 {
                    want = x.iter().map(|&x| x.into()).collect();
                }
                for (a, b) in got.iter().zip(&want) {
                    assert!((f64::from(*a) - b).abs() < 1e-5, "{n} {blocks}");
                }
            }
        }
    }

    #[test]
    fn stereo_merge_restores_unit_channels() {
        let mut random = Random::new(3);
        for n in [4, 8, 96] {
            let mut unit = || {
                let mut x: Vec<f32> = (0..n).map(|_| random.signed()).collect();
                normalize(&mut x, 1.0);
                x
            };
            let (left, right) = (unit(), unit());
            let norm = |x: &[f32]| x.iter().map(|x| x * x).sum::<f32>().sqrt();
            let mut mid: Vec<f32> = left.iter().zip(&right).map(|(l, r)| l + r).collect();
            let mut side: Vec<f32> = left.iter().zip(&right).map(|(l, r)| r - l).collect();
            let angle = norm(&side).atan2(norm(&mid));
            normalize(&mut mid, 1.0);
            normalize(&mut side, angle.sin());
            merge(&mut mid, &mut side, angle.cos());
            for (a, b) in mid.iter().zip(&left).chain(side.iter().zip(&right)) {
                assert!((a - b).abs() < 1e-5);
            }
        }
    }
}
