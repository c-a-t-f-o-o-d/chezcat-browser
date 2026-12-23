//! Standalone offline accuracy check for CELT synthesis.
//! Run with rustc --edition 2021 -O -C overflow-checks=yes tools/verify_synthesis.rs
//! This compares random coefficients with a double-precision model of the
//! published formulas. It does not show codec conformance.
#![forbid(unsafe_code)]

#[path = "../src/opus/mod.rs"]
mod opus;
// The forward transform in this file serves only the unit tests.
#[allow(dead_code)]
#[path = "../src/opus/celt/test_oracle.rs"]
mod oracle;

use opus::celt::{FrameSize, PostFilter, Synthesis};
use oracle::{synthesize, Frame, Random, TAPS};

const SIZES: [FrameSize; 4] = [
    FrameSize::Ms2_5,
    FrameSize::Ms5,
    FrameSize::Ms10,
    FrameSize::Ms20,
];
const STREAMS: u64 = 40;
const FRAMES: usize = 100;
/// Largest error allowed in any one sample, for coefficients within [-1, 1].
const MAX_ERROR: f64 = 6e-5;

/// Largest error, RMS error and RMS signal of one kind of stream.
fn measure(name: &str, size: Option<FrameSize>, transient: Option<bool>, filtered: bool) {
    let (mut peak, mut error, mut power, mut count) = (0.0f64, 0.0, 0.0, 0usize);
    for seed in 0..STREAMS {
        let mut random = Random::new(seed);
        let mut synthesis = Synthesis::new(1).unwrap();
        let mut frames = Vec::new();
        let mut got = Vec::new();
        for _ in 0..FRAMES {
            let size = size.unwrap_or(SIZES[random.below(4)]);
            let transient = transient.unwrap_or(random.below(2) == 0);
            let n = size.samples();
            let blocks = if transient { n / 120 } else { 1 };
            let spectrum: Vec<f32> = (0..n).map(|_| random.signed()).collect();
            let target = (filtered && random.below(4) > 0).then(|| PostFilter {
                period: 15 + random.below(1008) as u16,
                gain: 3.0 * (1 + random.below(8)) as f32 / 32.0,
                tapset: random.below(3) as u8,
            });
            let mut out = vec![0.0; n];
            synthesis
                .process(size, transient, &[&spectrum], target, &mut out)
                .unwrap();
            got.extend(out);
            frames.push(Frame {
                block: n / blocks,
                blocks,
                spectrum,
                target: target.map(|f| {
                    let taps = TAPS[usize::from(f.tapset)];
                    (usize::from(f.period), f64::from(f.gain), taps)
                }),
            });
        }
        let want = synthesize(&frames);
        assert_eq!(got.len(), want.len(), "{name}: output length");
        for (i, (a, b)) in got.into_iter().zip(want).enumerate() {
            let e = (f64::from(a) - b).abs();
            assert!(e < MAX_ERROR, "{name}: stream {seed} sample {i}: {a} {b}");
            peak = peak.max(e);
            error += e * e;
            power += b * b;
            count += 1;
        }
    }
    let snr = 10.0 * (power / error).log10();
    let rms = |sum: f64| (sum / count as f64).sqrt();
    println!(
        "{name:<16} {count:>8} samples  max error {peak:.2e}  rms error {:.2e}  signal rms {:.2}  SNR {snr:.1} dB",
        rms(error),
        rms(power),
    );
    assert!(snr > 120.0, "{name}");
}

fn main() {
    std::thread::scope(|scope| {
        for size in SIZES {
            let n = size.samples();
            scope.spawn(move || measure(&format!("{n} long"), Some(size), Some(false), false));
            scope.spawn(move || measure(&format!("{n} short"), Some(size), Some(true), false));
        }
        scope.spawn(|| measure("mixed", None, None, false));
        scope.spawn(|| measure("mixed, filtered", None, None, true));
    });
}
