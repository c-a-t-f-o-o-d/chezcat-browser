//! Line spectral frequencies to prediction coefficients (section 4.2.7.5),
//! in the fixed-point arithmetic that the RFC asks decoders to match.

use super::tables::*;
use super::Rate;

/// Normalized frequencies, Q15. Only the first `order` entries are used.
pub type Lsf = [i32; 16];
/// Prediction coefficients, Q12.
pub type Lpc = [i32; 16];

/// Position of the highest set bit plus one.
fn ilog(x: i64) -> u32 {
    64 - x.leading_zeros()
}

/// Sections 4.2.7.5.2 to 4.2.7.5.4.
pub fn dequantize(rate: Rate, stage1: usize, stage2: &[i32; 16]) -> Lsf {
    let d = rate.order();
    let (codebook, lists, step): (&[i32], &[u8], i32) = if rate == Rate::Wb {
        (&LSF_CODEBOOK_WB[stage1], &LSF_PRED_WB[stage1], 9830)
    } else {
        (&LSF_CODEBOOK_NB[stage1], &LSF_PRED_NB[stage1], 11796)
    };
    let mut lsf = [0; 16];
    let mut residual = 0;
    for k in (0..d).rev() {
        let predicted = if k + 1 < d {
            (residual * i32::from(LSF_PREDICTION[usize::from(lists[k])][k])) >> 8
        } else {
            0
        };
        let i = stage2[k];
        residual = predicted + ((((i << 10) - i.signum() * 102) * step) >> 16);

        let below = if k > 0 { codebook[k - 1] } else { 0 };
        let above = codebook.get(k + 1).copied().unwrap_or(256);
        let w2 = (1024 / (codebook[k] - below) + 1024 / (above - codebook[k])) << 16;
        let n = ilog(i64::from(w2));
        let f = (w2 >> (n - 8)) & 127;
        let y = (if n & 1 == 1 { 32768 } else { 46214 }) >> ((32 - n) >> 1);
        let weight = y + ((213 * f * y) >> 16);
        lsf[k] = ((codebook[k] << 7) + (residual << 14) / weight).clamp(0, 32767);
    }
    stabilize(&mut lsf[..d], spacing(rate));
    lsf
}

fn spacing(rate: Rate) -> &'static [i32] {
    if rate == Rate::Wb {
        &LSF_SPACING_WB
    } else {
        &LSF_SPACING_NB
    }
}

/// Enforces the minimum spacing (section 4.2.7.5.4). `i32` leaves room for the
/// sums that wrapped in the original code (RFC 8251 section 7).
fn stabilize(lsf: &mut [i32], min: &[i32]) {
    let d = lsf.len();
    for _ in 0..20 {
        let gap = |i: usize| {
            let below = if i > 0 { lsf[i - 1] } else { 0 };
            lsf.get(i).copied().unwrap_or(32768) - below - min[i]
        };
        // `min_by_key` returns the first of equal minima.
        let Some(i) = (0..=d).min_by_key(|&i| gap(i)) else {
            return;
        };
        if gap(i) >= 0 {
            return;
        }
        if i == 0 {
            lsf[0] = min[0];
        } else if i == d {
            lsf[d - 1] = 32768 - min[d];
        } else {
            let half = min[i] >> 1;
            let low = half + min[..i].iter().sum::<i32>();
            let high = 32768 - half - min[i + 1..].iter().sum::<i32>();
            let center = ((lsf[i - 1] + lsf[i] + 1) >> 1).clamp(low, high);
            lsf[i - 1] = center - half;
            lsf[i] = lsf[i - 1] + min[i];
        }
    }
    lsf.sort_unstable();
    let mut below = 0;
    for (x, m) in lsf.iter_mut().zip(min) {
        *x = (*x).max(below + m);
        below = *x;
    }
    let mut above = 32768;
    for (x, m) in lsf.iter_mut().zip(&min[1..]).rev() {
        *x = (*x).min(above - m);
        above = *x;
    }
}

/// `previous` moved toward `current` by a Q2 weight (section 4.2.7.5.5).
pub fn interpolate(previous: &Lsf, current: &Lsf, weight: i32) -> Lsf {
    std::array::from_fn(|k| previous[k] + ((weight * (current[k] - previous[k])) >> 2))
}

/// Sections 4.2.7.5.6 to 4.2.7.5.8.
pub fn to_lpc(rate: Rate, lsf: &Lsf) -> Lpc {
    let d = rate.order();
    let mut a = polynomial(rate, lsf);
    limit_range(&mut a[..d]);
    for round in 0..16 {
        let q12 = to_q12(&a);
        if is_stable(&q12[..d]) {
            return q12;
        }
        expand(&mut a[..d], 65536 - (2 << round));
    }
    [0; 16]
}

fn to_q12(a: &[i64; 16]) -> Lpc {
    a.map(|x| ((x + 16) >> 5) as i32)
}

/// Q17 coefficients from the products of root pairs.
fn polynomial(rate: Rate, lsf: &Lsf) -> [i64; 16] {
    let d = rate.order();
    let order: &[usize] = if rate == Rate::Wb {
        &LSF_ORDER_WB
    } else {
        &LSF_ORDER_NB
    };
    let mut cosine = [0i64; 16];
    for (&x, &at) in lsf.iter().zip(order) {
        let (i, f) = ((x >> 8) as usize, x & 255);
        let c = COSINE[i] * 256 + (COSINE[i + 1] - COSINE[i]) * f;
        cosine[at] = i64::from((c + 4) >> 3);
    }
    let half = d / 2;
    // Coefficients 0 to `half` of a symmetric product of `half` factors
    // `1 - c z^-1 + z^-2`.
    let product = |first: usize| {
        let mut p = [0i64; 10];
        p[0] = 1 << 16;
        p[1] = -cosine[first];
        for k in 1..half {
            let c = cosine[first + 2 * k];
            p[k + 1] = p[k - 1];
            for j in (1..=k + 1).rev() {
                let two = if j >= 2 { p[j - 2] } else { 0 };
                p[j] += two - ((c * p[j - 1] + 32768) >> 16);
            }
        }
        p
    };
    let (p, q) = (product(0), product(1));
    let mut a = [0; 16];
    for k in 0..half {
        let (sum, difference) = (p[k + 1] + p[k], q[k + 1] - q[k]);
        a[k] = -difference - sum;
        a[d - 1 - k] = difference - sum;
    }
    a
}

/// Bandwidth expansion by a Q16 chirp factor.
fn expand(a: &mut [i64], chirp: i64) {
    let mut factor = chirp;
    for x in a {
        *x = (*x * factor) >> 16;
        factor = (chirp * factor + 32768) >> 16;
    }
}

/// Makes the coefficients fit 16 bits in Q12 (section 4.2.7.5.7).
fn limit_range(a: &mut [i64]) {
    for _ in 0..10 {
        let (mut k, mut largest) = (0, 0);
        for (i, x) in a.iter().enumerate() {
            if x.abs() > largest {
                (k, largest) = (i as i64, x.abs());
            }
        }
        let largest = ((largest + 16) >> 5).min(163_838);
        if largest <= 32767 {
            return;
        }
        let chirp = 65470 - ((largest - 32767) << 14) / ((largest * (k + 1)) >> 2);
        expand(a, chirp);
    }
    for x in a {
        *x = ((*x + 16) >> 5).clamp(-32768, 32767) << 5;
    }
}

/// Fixed-point stability test (section 4.2.7.5.8). A coefficient that leaves
/// 32 bits also counts as unstable (RFC 8251 section 6).
fn is_stable(q12: &[i32]) -> bool {
    if q12.iter().sum::<i32>() > 4096 {
        return false;
    }
    let mut a = [0i64; 16];
    for (a, &x) in a.iter_mut().zip(q12) {
        *a = i64::from(x) << 12;
    }
    let mut inverse_gain = 1i64 << 30;
    for k in (0..q12.len()).rev() {
        if a[k].abs() > 16_773_022 {
            return false;
        }
        let rc = -a[k] << 7;
        let div = (1i64 << 30) - ((rc * rc) >> 32);
        inverse_gain = ((inverse_gain * div) >> 32) << 2;
        if inverse_gain < 107_374 {
            return false;
        }
        let b1 = ilog(div);
        let b2 = b1 - 16;
        let inverse = ((1i64 << 29) - 1) / (div >> (b2 + 1));
        let error = (1i64 << 29) - (((div << (15 - b2)) * inverse) >> 16);
        let gain = (inverse << 16) + ((error * inverse) >> 13);
        let row = a;
        for n in 0..k {
            let numerator = row[n] - ((row[k - n - 1] * rc + (1 << 30)) >> 31);
            a[n] = (numerator * gain + (1 << (b1 - 1))) >> b1;
            if i32::try_from(a[n]).is_err() {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    const RATES: [Rate; 3] = [Rate::Nb, Rate::Mb, Rate::Wb];

    /// A(z) from the exact root products in section 4.2.7.5.6.
    fn exact(lsf: &[i32]) -> Vec<f64> {
        let multiply = |a: &[f64], b: &[f64]| {
            let mut out = vec![0.0; a.len() + b.len() - 1];
            for (i, x) in a.iter().enumerate() {
                for (j, y) in b.iter().enumerate() {
                    out[i + j] += x * y;
                }
            }
            out
        };
        let (mut p, mut q) = (vec![1.0, 1.0], vec![1.0, -1.0]);
        for (k, &x) in lsf.iter().enumerate() {
            let pair = [1.0, -2.0 * (PI * f64::from(x) / 32768.0).cos(), 1.0];
            let side = if k % 2 == 0 { &mut p } else { &mut q };
            *side = multiply(side, &pair);
        }
        (1..=lsf.len()).map(|k| -(p[k] + q[k]) / 2.0).collect()
    }

    fn weight_range(codebooks: &[&[i32]]) -> (i32, i32) {
        // The printed weights, recovered from a residual of known size.
        let mut range = (i32::MAX, 0);
        for c in codebooks {
            for k in 0..c.len() {
                let below = if k > 0 { c[k - 1] } else { 0 };
                let above = c.get(k + 1).copied().unwrap_or(256);
                let w2 = (1024 / (c[k] - below) + 1024 / (above - c[k])) << 16;
                let n = ilog(i64::from(w2));
                let y = (if n & 1 == 1 { 32768 } else { 46214 }) >> ((32 - n) >> 1);
                let w = y + ((213 * ((w2 >> (n - 8)) & 127) * y) >> 16);
                range = (range.0.min(w), range.1.max(w));
            }
        }
        range
    }

    #[test]
    fn codebook_weights_span_the_published_range() {
        let books: Vec<&[i32]> = LSF_CODEBOOK_NB
            .iter()
            .map(|c| &c[..])
            .chain(LSF_CODEBOOK_WB.iter().map(|c| &c[..]))
            .collect();
        // The RFC gives 1819 to 5227. The printed codebooks reach 1838.
        assert_eq!(weight_range(&books), (1838, 5227));
    }

    #[test]
    fn codebook_vectors_convert_to_the_exact_filter() {
        for rate in RATES {
            for i in 0..32 {
                let d = rate.order();
                let lsf = dequantize(rate, i, &[0; 16]);
                let a = to_q12(&polynomial(rate, &lsf));
                let want = exact(&lsf[..d]);
                let size = want.iter().fold(1.0f64, |m, x| m.max(x.abs()));
                for (x, want) in a.iter().zip(want) {
                    let error = (f64::from(*x) / 4096.0 - want).abs();
                    assert!(error < 2e-3 * size, "{rate:?} {i}: {error} of {size}");
                }
            }
        }
    }

    #[test]
    fn extreme_indices_give_ordered_frequencies_and_bounded_filters() {
        let mut state = 1u32;
        for rate in RATES {
            let d = rate.order();
            for round in 0..800 {
                let stage2 = std::array::from_fn(|_| {
                    state = state.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
                    let i = (state >> 16) as i32 % 21 - 10;
                    if round % 4 == 0 {
                        10 * i.signum()
                    } else {
                        i
                    }
                });
                let lsf = dequantize(rate, round % 32, &stage2);
                let mut below = 0;
                for (x, m) in lsf[..d].iter().chain([&32768]).zip(spacing(rate)) {
                    assert!(x - below >= *m);
                    below = *x;
                }
                let a = to_lpc(rate, &lsf);
                assert!(a.iter().all(|x| i16::try_from(*x).is_ok()));
                // Impulse response energy is at most the 10^4 gain limit.
                let mut y = vec![0.0f64; 2048];
                for n in 0..y.len() {
                    let past: f64 = (0..d.min(n))
                        .map(|k| f64::from(a[k]) / 4096.0 * y[n - 1 - k])
                        .sum();
                    y[n] = past + f64::from(u8::from(n == 0));
                }
                let energy: f64 = y.iter().map(|x| x * x).sum();
                assert!(energy < 1.05e4, "{rate:?} {round}: {energy}");
            }
        }
    }

    #[test]
    fn stabilizer_handles_collapsed_input() {
        for rate in RATES {
            let min = spacing(rate);
            for value in [0, 1, 16384, 32767] {
                let mut lsf = vec![value; rate.order()];
                stabilize(&mut lsf, min);
                let mut below = 0;
                for (x, m) in lsf.iter().chain([&32768]).zip(min) {
                    assert!(x - below >= *m, "{rate:?} {value}");
                    below = *x;
                }
            }
        }
    }
}
