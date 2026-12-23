//! Perceptual quality score of 48 kHz mono or stereo audio against a reference,
//! from section 11 of the project's CELT specification. 100 is identical and zero
//! is the threshold. It is a diagnostic and not the comparison tool of the
//! RFC.

use std::f64::consts::PI;

const WINDOW: usize = 480;
const HOP: usize = 120;
const BINS: usize = 200;
const BANDS: usize = 21;
const EDGES: [usize; BANDS + 1] = [
    0, 2, 4, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32, 40, 48, 56, 68, 80, 96, 120, 156, 200,
];

type Complex = (f64, f64);

/// Transform of `x[0], x[stride], ...`, by halves down to an odd length.
fn fft(x: &[Complex], stride: usize, n: usize, roots: &[Complex; WINDOW], out: &mut [Complex]) {
    let step = WINDOW / n;
    let mul = |a: Complex, b: Complex| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
    if n % 2 == 1 {
        for (k, out) in out.iter_mut().enumerate() {
            *out = (0..n).fold((0.0, 0.0), |sum, j| {
                let t = mul(x[j * stride], roots[j * k % n * step]);
                (sum.0 + t.0, sum.1 + t.1)
            });
        }
        return;
    }
    let (even, odd) = out.split_at_mut(n / 2);
    fft(x, 2 * stride, n / 2, roots, even);
    fft(&x[stride..], 2 * stride, n / 2, roots, odd);
    for (k, (a, b)) in even.iter_mut().zip(odd).enumerate() {
        let t = mul(*b, roots[k * step]);
        (*a, *b) = ((a.0 + t.0, a.1 + t.1), (a.0 - t.0, a.1 - t.1));
    }
}

type Power = [[f64; BINS]; 2];

/// Both signals hold samples in 16-bit units by channel.
pub fn score(test: &[Vec<f64>], reference: &[Vec<f64>]) -> f64 {
    let n = reference[0].len();
    let channels = reference.len();
    assert!(n >= WINDOW && matches!(channels, 1 | 2) && test.len() == channels);
    assert!(test.iter().chain(reference).all(|x| x.len() == n));
    let roots: [Complex; WINDOW] = std::array::from_fn(|i| {
        let (sin, cos) = (2.0 * PI * i as f64 / WINDOW as f64).sin_cos();
        (cos, -sin)
    });
    let hann: [f64; WINDOW] =
        std::array::from_fn(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / (WINDOW - 1) as f64).cos());
    let mut last_mask = [[0.0; BANDS]; 2];
    let mut last: Option<[Power; 2]> = None;
    let mut total = 0.0;
    let count = (n - WINDOW) / HOP + 1;
    for w in 0..count {
        // Powers of the test and the reference by channel.
        let mut power = [[[0.0; BINS]; 2]; 2];
        let mut mask = [[0.0; BANDS]; 2];
        for c in 0..channels {
            // One complex transform holds both real signals.
            let x: [Complex; WINDOW] = std::array::from_fn(|i| {
                let at = w * HOP + i;
                (hann[i] * test[c][at], hann[i] * reference[c][at])
            });
            let mut y = [(0.0, 0.0); WINDOW];
            fft(&x, 1, WINDOW, &roots, &mut y);
            for k in 0..BINS {
                let (a, b) = (y[k], y[(WINDOW - k) % WINDOW]);
                let t = ((a.0 + b.0) / 2.0, (a.1 - b.1) / 2.0);
                let r = ((a.1 + b.1) / 2.0, (b.0 - a.0) / 2.0);
                power[0][c][k] = t.0 * t.0 + t.1 * t.1 + 1e5;
                power[1][c][k] = r.0 * r.0 + r.1 * r.1 + 1e5;
            }
            for b in 0..BANDS {
                let bins = &power[1][c][EDGES[b]..EDGES[b + 1]];
                mask[c][b] = bins.iter().sum::<f64>() / bins.len() as f64;
            }
            for b in 1..BANDS {
                mask[c][b] += 0.1 * mask[c][b - 1];
            }
            for b in (0..BANDS - 1).rev() {
                mask[c][b] += 0.03 * mask[c][b + 1];
            }
            for b in 0..BANDS {
                mask[c][b] += 0.5 * last_mask[c][b];
            }
        }
        let [left, right] = &mut mask;
        if channels == 2 {
            for (l, r) in left.iter_mut().zip(right) {
                (*l, *r) = (*l + 0.01 * *r, *r + 0.01 * *l);
            }
        }
        last_mask = mask;
        for signal in &mut power {
            for (signal, mask) in signal.iter_mut().zip(&mask) {
                for b in 0..BANDS {
                    let bins = &mut signal[EDGES[b]..EDGES[b + 1]];
                    bins.iter_mut().for_each(|x| *x += 0.1 * mask[b]);
                }
            }
        }
        let add = last.replace(power);
        let mut window = 0.0;
        for b in 0..BANDS {
            let mut sum = 0.0;
            for c in 0..channels {
                for k in EDGES[b]..EDGES[b + 1] {
                    let [t, r] = [0, 1]
                        .map(|s| power[s][c][k] + add.map_or(0.0, |a: [Power; 2]| a[s][c][k]));
                    let weight = match k {
                        80 => 0.01,
                        79 | 81 => 0.1,
                        _ => 1.0,
                    };
                    sum += weight * (t / r - (t / r).ln() - 1.0);
                }
            }
            window += (sum / (channels * (EDGES[b + 1] - EDGES[b])) as f64).powi(2);
        }
        total += (window / BANDS as f64).powi(4);
    }
    let error = (total / count as f64).powf(1.0 / 16.0);
    100.0 * (1.0 - error.ln_1p() / (2.0 * 1.13f64.ln()))
}
