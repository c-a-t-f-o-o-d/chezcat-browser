//! Window (section 4.3.7), post-filter and de-emphasis (section 4.3.7).

use super::PostFilter;
use std::f64::consts::FRAC_PI_2;

const DEEMPHASIS: f32 = 0.850_006_1;
const TAPS: [[f32; 3]; 3] = [
    [0.306_640_63, 0.217_041_02, 0.129_638_67],
    [0.463_867_2, 0.268_066_4, 0.0],
    [0.799_804_7, 0.100_097_656, 0.0],
];

/// Rising half of the 240-sample window at 48 kHz. Squaring the inner
/// sine preserves power complementarity (reported RFC 6716 erratum 8881).
pub fn window() -> [f32; 120] {
    std::array::from_fn(|n| {
        let s = (FRAC_PI_2 * (n as f64 + 0.5) / 120.0).sin();
        (FRAC_PI_2 * s * s).sin() as f32
    })
}

/// The inverse pre-emphasis filter, one instance per channel.
#[derive(Debug, Clone, Default)]
pub struct Deemphasis {
    previous: f32,
}

impl Deemphasis {
    pub fn process(&mut self, samples: &mut [f32]) {
        for s in samples {
            *s += DEEMPHASIS * self.previous;
            self.previous = *s;
        }
    }

    pub fn reset(&mut self) {
        self.previous = 0.0;
    }
}

/// Post-filter parameters that passed the range checks.
///
/// The RFC prints `y(n-T+1)` twice where the symmetric filter needs `y(n-T-1)`
/// (likewise for 2). The codec's authors print the symmetric form in
/// arXiv 1602.04845 equation 12.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Comb {
    period: usize,
    gain: f32,
    taps: [f32; 3],
}

impl Comb {
    /// Samples of earlier output that any valid filter can reach.
    pub const HISTORY: usize = 1024;

    pub fn new(f: PostFilter) -> Option<Self> {
        let period = usize::from(f.period);
        let taps = *TAPS.get(usize::from(f.tapset))?;
        // Section 4.3.7.1 limits gain to 3 * (7 + 1) / 32. Zero disables it.
        ((15..=1022).contains(&period) && (0.0..=0.75).contains(&f.gain)).then_some(Self {
            period,
            gain: f.gain,
            taps,
        })
    }

    fn at(&self, signal: &[f32], n: usize) -> f32 {
        let c = n - self.period;
        let [g0, g1, g2] = self.taps;
        self.gain
            * (g0 * signal[c]
                + g1 * (signal[c + 1] + signal[c - 1])
                + g2 * (signal[c + 2] + signal[c - 2]))
    }

    /// Filters `signal[from..]` in place. `from` must be at least `period + 2`.
    pub fn run(&self, signal: &mut [f32], from: usize) {
        for n in from..signal.len() {
            signal[n] += self.at(signal, n);
        }
    }
}

/// Filters `signal[from..]`, one sample per window value, while moving from
/// `old` to `new` by the squared window. `from` must be at least
/// `Comb::HISTORY`. Later samples see earlier interpolated output.
pub fn crossfade(
    signal: &mut [f32],
    from: usize,
    old: Option<Comb>,
    new: Option<Comb>,
    window: &[f32; 120],
) {
    if old == new {
        if let Some(comb) = new {
            comb.run(signal, from);
        }
        return;
    }
    for (n, w) in (from..signal.len()).zip(window) {
        let mix = w * w;
        let wet = |comb: Option<Comb>| comb.map_or(0.0, |c| c.at(signal, n));
        let add = (1.0 - mix) * wet(old) + mix * wet(new);
        signal[n] += add;
    }
}

/// Steady-state post-filter over `signal[from..]`, using earlier output as
/// history. Returns `false`, leaving the signal unchanged, if the history is
/// too short or a parameter is invalid.
pub fn comb_filter(signal: &mut [f32], from: usize, period: usize, gain: f32, tapset: u8) -> bool {
    let comb = u16::try_from(period).ok().and_then(|period| {
        Comb::new(PostFilter {
            period,
            gain,
            tapset,
        })
    });
    match comb {
        Some(comb) if from >= period + 2 && from <= signal.len() => {
            comb.run(signal, from);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_is_power_complementary() {
        let w = window();
        for n in 0..120 {
            assert!((w[n] * w[n] + w[119 - n] * w[119 - n] - 1.0).abs() < 1e-6);
            assert!(n == 0 || w[n] > w[n - 1] || w[n] == 1.0);
        }
    }

    #[test]
    fn deemphasis_impulse_and_continuity() {
        let mut f = Deemphasis::default();
        let mut a = [1.0, 0.0];
        let mut b = [0.0];
        f.process(&mut a);
        f.process(&mut b);
        assert_eq!(a, [1.0, DEEMPHASIS]);
        assert_eq!(b, [DEEMPHASIS * DEEMPHASIS]);
    }

    #[test]
    fn comb_impulse_response() {
        let mut s = [0.0f32; 40];
        s[17] = 1.0;
        assert!(comb_filter(&mut s, 17, 15, 0.5, 0));
        let [g0, g1, g2] = TAPS[0].map(|v| v * 0.5);
        assert_eq!(&s[30..35], &[g2, g1, g0, g1, g2]);
        assert!(!comb_filter(&mut s, 16, 15, 0.5, 0));
        assert!(!comb_filter(&mut s, 17, 15, 0.5, 3));
    }

    #[test]
    fn reject_invalid_start_and_gain_before_filtering() {
        let mut s = [1.0; 32];
        for (from, gain) in [
            (33, 0.5),
            (17, f32::NAN),
            (17, f32::INFINITY),
            (17, -0.25),
            (17, 0.76),
        ] {
            assert!(!comb_filter(&mut s, from, 15, gain, 0));
            assert_eq!(s, [1.0; 32]);
        }
        assert!(comb_filter(&mut s, 17, 15, 0.75, 2));
    }
}
