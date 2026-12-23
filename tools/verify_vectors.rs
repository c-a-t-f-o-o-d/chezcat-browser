//! Standalone check against the official Opus test vectors (RFC 8251).
//! Build with rustc --edition 2021 -O tools/verify_vectors.rs
//! Run with the directory that holds testvector01.bit and the other files.
//!
//! Each packet in a .bit file carries the range coder state that an encoder
//! ended with. Equality after decoding shows that every symbol was parsed as
//! intended. The audio is compared sample by sample without any alignment or
//! gain correction. References named "m" have no phase inversion. Their mean
//! over both channels is the reference for mono output.
#![forbid(unsafe_code)]

#[path = "../src/opus/mod.rs"]
mod opus;
mod quality;

use opus::{Decoder, Mode, Packet, Toc};
use std::collections::BTreeMap;
use std::fmt::Write;

/// CELT-only audio may differ from the 16-bit reference by rounding only,
/// which is 0.29 on average. The mean of two channels that round alike has the
/// same error, so this holds for mono as well.
const MAX_CELT_ERROR: f64 = 0.31;
const MAX_CELT_PEAK: f64 = 1.0;
/// For SILK and Hybrid audio in dB. The reference is in fixed point and uses
/// another resampler.
const MIN_SNR: f64 = 30.0;
const MIN_QUALITY: f64 = 65.0;
/// For vectors with CELT-only audio alone.
const MIN_CELT_QUALITY: f64 = 95.0;
/// Over the first 3 ms after SILK or Hybrid changes between mono and stereo.
/// A wrong filter history gives several hundred.
const MAX_CHANGE_ERROR: f64 = 12.0;
const CHANGE: usize = 144;
/// Concealment cannot follow noise, where an equally loud guess doubles the
/// error of muting.
const MAX_LOSS_RATIO: f64 = 1.5;

fn word(data: &[u8]) -> u32 {
    data.iter().take(4).fold(0, |a, &b| a << 8 | u32::from(b))
}

fn read(path: &str) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Reference samples by channel, in 16-bit units.
fn reference(path: &str) -> [Vec<f64>; 2] {
    let data = read(path);
    let samples = data.as_chunks().0;
    [0, 1].map(|c| {
        let channel = samples.iter().skip(c).step_by(2);
        channel.map(|&b| i16::from_le_bytes(b).into()).collect()
    })
}

/// The 16-bit sample for a decoded one.
fn quantize(x: f32) -> f64 {
    (f64::from(x) * 32768.0)
        .round_ties_even()
        .clamp(-32768.0, 32767.0)
}

#[derive(Default)]
struct Count {
    packets: usize,
    after_change: usize,
    samples: usize,
    signal: f64,
    noise: f64,
    peak: f64,
}

impl Count {
    fn add(&mut self, got: &[f32], want: &[f64]) {
        for (&a, b) in got.iter().zip(want) {
            let e = (f64::from(a) * 32768.0).clamp(-32768.0, 32767.0) - b;
            self.samples += 1;
            self.signal += b * b;
            self.noise += e * e;
            self.peak = self.peak.max(e.abs());
        }
    }

    /// Whether the audio is as close to the reference as `mode` permits.
    fn passes(&self, mode: Mode) -> bool {
        if mode == Mode::Celt {
            self.error() < MAX_CELT_ERROR && self.peak < MAX_CELT_PEAK
        } else {
            self.snr() > MIN_SNR
        }
    }

    fn error(&self) -> f64 {
        (self.noise / self.samples as f64).sqrt()
    }

    fn snr(&self) -> f64 {
        10.0 * (self.signal / self.noise).log10()
    }
}

/// Energy of the error from losing every tenth packet, relative to muting.
fn loss(packets: &[(Packet<'_>, u32)], clean: &[Vec<f32>; 2]) -> f64 {
    let mut decoder = Decoder::new(2).unwrap();
    let mut out = [Vec::new(), Vec::new()];
    let (mut concealed, mut muted) = (0.0, 0.0);
    for (i, (packet, _)) in packets.iter().enumerate() {
        let start = out[0].len();
        if i % 10 == 9 {
            let samples = packet.samples() as usize;
            decoder.conceal(samples, &mut out).unwrap();
            for (a, b) in out.iter().zip(clean) {
                for (a, b) in a[start..].iter().zip(&b[start..]) {
                    concealed += f64::from(a - b).powi(2);
                    muted += f64::from(*b).powi(2);
                }
            }
        } else {
            decoder.decode(packet, &mut out).unwrap();
        }
    }
    concealed / muted
}

fn min_quality(packets: &[(Packet<'_>, u32)]) -> f64 {
    if packets.iter().all(|(p, _)| p.toc.mode() == Mode::Celt) {
        MIN_CELT_QUALITY
    } else {
        MIN_QUALITY
    }
}

const MODES: [Mode; 3] = [Mode::Silk, Mode::Hybrid, Mode::Celt];

/// Compares mono output with the mean of the official stereo reference, which
/// does not depend on this decoder's own stereo output.
fn mono(
    number: usize,
    packets: &[(Packet<'_>, u32)],
    stereo: &[Vec<f64>; 2],
    report: &mut String,
) -> Vec<f32> {
    let [left, right] = stereo;
    let want: Vec<f64> = left.iter().zip(right).map(|(l, r)| (l + r) / 2.0).collect();
    let mut decoder = Decoder::new(1).unwrap();
    let mut out = [Vec::new()];
    let mut counts = [(); 3].map(|()| Count::default());
    // The loudest frame of 20 ms, to prove that the limits detect its loss.
    let mut control = (0.0, 0..0, 0);
    for (packet, range) in packets {
        let start = out[0].len();
        decoder.decode(packet, &mut out).unwrap();
        assert_eq!(decoder.final_range(), Some(*range));
        let mode = packet.toc.mode() as usize;
        let count = &mut counts[MODES.iter().position(|m| *m as usize == mode).unwrap()];
        count.packets += 1;
        let end = out[0].len();
        assert!(end <= want.len(), "vector {number}: mono too long");
        count.add(&out[0][start..], &want[start..end]);
        let span = start..end.min(start + 960);
        let power: f64 = want[span.clone()].iter().map(|x| x * x).sum();
        if power > control.0 {
            control = (power, span, mode);
        }
    }
    let out = out[0].clone();
    assert_eq!(out.len(), want.len(), "vector {number}: mono length");
    for (mode, c) in MODES.iter().zip(&counts).filter(|(_, c)| c.packets > 0) {
        let _ = writeln!(
            report,
            "{number:02}  mono {mode:?}: {} packets, rms error {:.2} LSB, peak {:.1}, SNR {:.1} dB",
            c.packets,
            c.error(),
            c.peak,
            c.snr(),
        );
        assert!(c.passes(*mode), "{report}");
    }
    let want = [want];
    let quality = |x: &[f32]| quality::score(&[x.iter().map(|&x| quantize(x)).collect()], &want);
    let score = quality(&out);
    let _ = writeln!(report, "{number:02}  mono quality {score:.1}");
    assert!(score > min_quality(packets), "{report}");
    let mut damaged = out.clone();
    damaged[control.1].fill(0.0);
    let score = quality(&damaged);
    let _ = writeln!(
        report,
        "{number:02}  mono quality {score:.1} with 20 ms muted"
    );
    assert!(score < 0.0, "{report}");
    out
}

fn verify(dir: &str, number: usize) -> String {
    let mut report = String::new();
    let data = read(&format!("{dir}/testvector{number:02}.bit"));
    let mut rest = &data[..];
    let mut packets = Vec::new();
    while rest.len() >= 8 {
        let (len, range) = (word(rest) as usize, word(&rest[4..]));
        let (packet, tail) = rest[8..].split_at(len);
        packets.push((Packet::parse(packet).expect("valid packet"), range));
        rest = tail;
    }

    for suffix in ["", "m"] {
        let want = reference(&format!("{dir}/testvector{number:02}{suffix}.dec"));
        let mut decoder = Decoder::new(2).unwrap();
        decoder.set_phase_inversion(suffix.is_empty());
        let mut out = [Vec::new(), Vec::new()];
        let mut counts: BTreeMap<String, (Mode, Count)> = BTreeMap::new();
        let (mut changes, mut worst_change) = (0, 0.0f64);
        let mut previous = None;
        for (i, (packet, range)) in packets.iter().enumerate() {
            let mode = packet.toc.mode();
            let start = out[0].len();
            decoder.decode(packet, &mut out).unwrap();
            assert_eq!(
                decoder.final_range(),
                Some(*range),
                "vector {number}, packet {i}, {mode:?}"
            );
            let (_, count) = counts
                .entry(format!("{mode:?}"))
                .or_insert_with(|| (mode, Count::default()));
            count.packets += 1;
            let before: Option<Toc> = previous.replace(packet.toc);
            count.after_change += usize::from(before.is_some_and(|t| t.mode() != mode));
            for (got, want) in out.iter().zip(&want) {
                assert!(got.len() <= want.len(), "vector {number}: too long");
                count.add(&got[start..], &want[start..got.len()]);
            }
            let change = before.is_some_and(|t| {
                t.is_stereo() != packet.toc.is_stereo()
                    && t.mode() != Mode::Celt
                    && mode != Mode::Celt
                    && t.bandwidth() == packet.toc.bandwidth()
            });
            if change {
                changes += 1;
                for (got, want) in out.iter().zip(&want) {
                    let mut near = Count::default();
                    near.add(&got[start..start + CHANGE], &want[start..start + CHANGE]);
                    let error = near.error();
                    worst_change = error.max(worst_change);
                }
            }
        }
        assert_eq!(out[0].len(), want[0].len(), "vector {number}: length");
        for (name, (mode, c)) in &counts {
            let _ = writeln!(
                report,
                "{number:02}{suffix:<1} {name:<6} {:>4} packets, {} after a mode change, ranges equal, rms error {:.2} LSB, peak {:.1}, SNR {:.1} dB",
                c.packets, c.after_change, c.error(), c.peak, c.snr(),
            );
            assert!(c.passes(*mode), "{report}");
        }
        if changes > 0 {
            let _ = writeln!(
                report,
                "{number:02}{suffix:<1} rms error {worst_change:.1} LSB or less after {changes} changes of channels"
            );
            assert!(worst_change < MAX_CHANGE_ERROR, "{report}");
        }
        let quantized: [Vec<f64>; 2] =
            [0, 1].map(|c| out[c].iter().map(|&x| quantize(x)).collect());
        let score = quality::score(&quantized, &want);
        let _ = writeln!(report, "{number:02}{suffix:<1} quality {score:.1}");
        assert!(score > min_quality(&packets), "{report}");

        if suffix.is_empty() {
            let ratio = loss(&packets, &out);
            let _ = writeln!(
                report,
                "{number:02}  losing every tenth packet leaves {ratio:.2} of the error of muting"
            );
            assert!(ratio < MAX_LOSS_RATIO, "{report}");
        } else {
            let mono = mono(number, &packets, &want, &mut report);
            // It is also the mean of this decoder's own channels.
            let peak = mono.iter().enumerate().fold(0.0f64, |peak, (i, &x)| {
                let mean = f64::from(out[0][i] + out[1][i]) / 2.0;
                peak.max((f64::from(x) - mean).abs() * 32768.0)
            });
            let _ = writeln!(
                report,
                "{number:02}  mono output within {peak:.3} LSB of the mean"
            );
            assert!(peak < 0.05, "{report}");
        }
    }
    report
}

fn main() {
    let dir = std::env::args().nth(1).expect("vector directory");
    let threads: Vec<_> = (1..=12)
        .map(|number| {
            let dir = dir.clone();
            std::thread::spawn(move || verify(&dir, number))
        })
        .collect();
    let mut failed = false;
    for thread in threads {
        match thread.join() {
            Ok(report) => print!("{report}"),
            Err(_) => failed = true,
        }
    }
    assert!(!failed);
    println!("all vectors passed");
}
