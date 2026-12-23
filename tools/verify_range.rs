//! Standalone offline arithmetic cross-check for the Opus entropy decoder.
//! Run with rustc --edition 2021 -O -C overflow-checks=yes tools/verify_range.rs
//! This checks synthetic symbol streams, not decoded audio or codec conformance.
#![forbid(unsafe_code)]

#[path = "../src/opus/mod.rs"]
mod opus;

use opus::{Icdf, RangeDecoder};

// Track the offset from the LOW end of the interval. Read individual bits
// directly instead of buffering bytes or reusing the production decoder.
struct Model<'a> {
    bytes: &'a [u8],
    pos: usize,
    reverse: usize,
    offset: u64,
    width: u64,
    corrupt: bool,
}

impl<'a> Model<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        let mut model = Self {
            bytes,
            pos: 0,
            reverse: 0,
            offset: 0,
            width: 1,
            corrupt: false,
        };
        model.extend(31);
        model
    }

    fn extend(&mut self, bits: usize) {
        for _ in 0..bits {
            let byte = self.bytes.get(self.pos / 8).copied().unwrap_or(0);
            let bit = (byte >> (7 - self.pos % 8)) & 1;
            self.offset = self.offset * 2 + u64::from(bit);
            self.width *= 2;
            self.pos += 1;
        }
    }

    fn raw(&mut self, count: u32) -> u32 {
        let mut value = 0;
        for shift in 0..count {
            if self.reverse / 8 < self.bytes.len() {
                let byte = self.bytes[self.bytes.len() - 1 - self.reverse / 8];
                value |= u32::from((byte >> (self.reverse % 8)) & 1) << shift;
            }
            self.reverse += 1;
        }
        value
    }

    fn slot(&self, total: u32) -> u32 {
        let n = u64::from(total);
        (self.offset.saturating_sub(self.width % n) / (self.width / n)) as u32
    }

    fn take(&mut self, lo: u32, hi: u32, n: u32) {
        let step = self.width / u64::from(n);
        let extra = self.width % u64::from(n);
        let left = if lo == 0 {
            0
        } else {
            extra + step * u64::from(lo)
        };
        let right = extra + step * u64::from(hi);
        assert!((left..right).contains(&self.offset));
        self.offset -= left;
        self.width = right - left;
        while self.width <= 8_388_608 {
            self.extend(8);
        }
    }

    fn uniform(&mut self, n: u32) -> u32 {
        let mut groups = n;
        let mut bits = 0;
        while groups > 256 {
            groups = groups.div_ceil(2);
            bits += 1;
        }
        let index = self.slot(groups);
        self.take(index, index + 1, groups);
        let value = (index << bits) + self.raw(bits);
        self.corrupt |= value >= n;
        value.min(n - 1)
    }

    fn check(&self, d: &RangeDecoder<'_>, trial: u32, step: u32) {
        let exponent = self.width.ilog2();
        let whole = (self.pos + self.reverse + 1) as u32 - exponent;
        let scaled = self.width * 32768 / (1 << exponent);
        // Transition points for RFC 6716 section 4.1.6.2. For k=1..7 begin
        // at x=32768 and, for each of k's three bits b (least significant
        // first), replace x by ceil(sqrt(x * 32768 * (1 + b))).
        let thresholds = [35734, 38968, 42496, 46341, 50536, 55110, 60098];
        let frac = whole * 8 - thresholds.partition_point(|&v| v <= scaled) as u32;
        assert_eq!(
            (d.final_range(), d.tell(), d.tell_frac(), d.is_corrupt()),
            (self.width as u32, whole, frac, self.corrupt),
            "trial {trial} step {step}"
        );
    }
}

fn main() {
    let mut seed = 123456789u32;
    let mut draw = || {
        seed = seed.wrapping_mul(747796405).wrapping_add(2891336453);
        seed.rotate_left(13) ^ (seed >> 7)
    };
    let tables: &[(&[u8], u32)] = &[
        (&[0], 0),
        (&[7, 4, 0], 3),
        (&[255, 254, 254, 253, 17, 1, 0], 8),
        (&[4, 0, 0], 4),
    ];
    const TRIALS: u32 = 100_000;
    const STEPS: u32 = 40;
    for trial in 0..TRIALS {
        let size = match trial % 8 {
            0 => 0,
            1 => 1,
            2 => 2,
            3 => 3,
            4 => 1275,
            _ => draw() as usize % 96,
        };
        let frame: Vec<u8> = (0..size).map(|_| draw() as u8).collect();
        let mut model = Model::new(&frame);
        let mut d = RangeDecoder::new(&frame);
        model.check(&d, trial, 0);
        for step in 1..=STEPS {
            let kind = draw() % 6;
            let (actual, expected) = match kind {
                0 | 1 => {
                    let bits = draw() % 17;
                    let n = if kind == 0 {
                        1 + draw() % 65535
                    } else {
                        1 << bits
                    };
                    let want = model.slot(n);
                    let actual = if kind == 0 {
                        d.decode(n)
                    } else {
                        d.decode_bin(bits)
                    }
                    .unwrap();
                    let lo = draw() % (want + 1);
                    let hi = want + 1 + draw() % (n - want);
                    model.take(lo, hi, n);
                    d.update(lo, hi, n).unwrap();
                    (actual, want)
                }
                2 => {
                    let bits = 1 + draw() % 16;
                    let n = 1 << bits;
                    let one = model.slot(n) == n - 1;
                    if one {
                        model.take(n - 1, n, n)
                    } else {
                        model.take(0, n - 1, n)
                    }
                    (u32::from(d.bit_logp(bits).unwrap()), u32::from(one))
                }
                3 => {
                    let (table, bits) = tables[draw() as usize % tables.len()];
                    let n = 1 << bits;
                    let slot = model.slot(n);
                    let index = table.iter().position(|&v| slot < n - u32::from(v)).unwrap();
                    let lo = if index == 0 {
                        0
                    } else {
                        n - u32::from(table[index - 1])
                    };
                    model.take(lo, n - u32::from(table[index]), n);
                    (d.icdf(Icdf::new(table, bits).unwrap()) as u32, index as u32)
                }
                4 => {
                    let sizes = [
                        2,
                        3,
                        255,
                        256,
                        257,
                        511,
                        512,
                        513,
                        65535,
                        65536,
                        65537,
                        u32::MAX,
                        draw().max(2),
                    ];
                    let n = sizes[draw() as usize % sizes.len()];
                    (d.uint(n).unwrap(), model.uniform(n))
                }
                _ => {
                    let bits = draw() % 26;
                    (d.raw_bits(bits).unwrap(), model.raw(bits))
                }
            };
            assert_eq!(actual, expected, "trial {trial} step {step}");
            model.check(&d, trial, step);
        }
    }
    println!(
        "{TRIALS} synthetic frames, {} operations matched",
        TRIALS * STEPS
    );
}
