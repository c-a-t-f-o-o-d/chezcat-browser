//! Test-only writer of SILK packets with chosen flags and random contents. It
//! follows the order of symbols in RFC 6716 sections 4.2.2 to 4.2.7 (Table 5)
//! and shares only the probability tables with the decoder.

use super::super::celt::{Encoder, Random};
use super::super::{Icdf, RangeDecoder};
use super::tables::*;
use super::Rate;

type Symbols = Vec<[u32; 3]>;

/// Which SILK frames of one Opus frame are coded: by time, then mid and side.
#[derive(Debug, Clone, Copy)]
pub struct Layout<'a> {
    pub rate: Rate,
    pub milliseconds: usize,
    pub channels: usize,
    /// Regular frames. An uncoded side is inactive and marked mid-only.
    pub regular: &'a [[bool; 2]],
    /// LBRR frames, empty for none.
    pub redundant: &'a [[bool; 2]],
    /// Seeds. An LBRR layer has the symbols of the regular layer that has the
    /// same seed and the same coded frames.
    pub seeds: [u64; 2],
    /// Whether an LBRR mid frame without a side frame marks it as mid-only.
    pub mid_only: bool,
}

struct Writer {
    random: Random,
    symbols: Symbols,
}

impl Writer {
    /// A symbol with its own probability.
    fn any(&mut self, table: Icdf<'_>) -> usize {
        let total = table.interval(0)[2];
        let at = self.random.below(total as usize) as u32;
        let symbol = (0..).find(|&s| at < table.interval(s)[1]).unwrap();
        self.symbols.push(table.interval(symbol));
        symbol
    }

    fn weights(&mut self) {
        self.any(STEREO_STAGE1);
        for _ in 0..2 {
            self.any(THIRDS);
            self.any(FIFTHS);
        }
    }

    /// One active frame. `voiced` is that of the frame before it in the same
    /// layer, channel and Opus frame.
    fn frame(&mut self, rate: Rate, subframes: usize, before: Option<bool>, scale: bool) -> bool {
        let wide = rate == Rate::Wb;
        let kind = 2 + self.any(TYPE_ACTIVE);
        let voiced = kind >= 4;
        if before.is_none() {
            self.any(GAIN_MSB[kind / 2]);
            self.any(EIGHTHS);
        } else {
            self.any(GAIN_DELTA);
        }
        for _ in 1..subframes {
            self.any(GAIN_DELTA);
        }
        let stage1 = self.any(LSF_STAGE1[usize::from(wide) * 2 + usize::from(voiced)]);
        let books: &[u8] = if wide {
            &LSF_BOOK_WB[stage1]
        } else {
            &LSF_BOOK_NB[stage1]
        };
        for &book in books {
            if matches!(self.any(LSF_STAGE2[usize::from(book)]), 0 | 8) {
                self.any(LSF_EXTENSION);
            }
        }
        if subframes == 4 {
            self.any(LSF_INTERPOLATION);
        }
        if voiced {
            if before != Some(true) || self.any(LAG_DELTA) == 0 {
                self.any(LAG_HIGH);
                self.any(LAG_LOW[rate as usize]);
            }
            let narrow = rate == Rate::Nb;
            self.any(CONTOUR[usize::from(!narrow) * 2 + usize::from(subframes == 4)]);
            let periodicity = self.any(PERIODICITY);
            for _ in 0..subframes {
                self.any(LTP_FILTER[periodicity]);
            }
            if scale {
                self.any(LTP_SCALE);
            }
        }
        self.any(QUARTERS);
        self.excitation(kind, (rate.khz() * 5 * subframes).div_ceil(16));
        voiced
    }

    fn excitation(&mut self, kind: usize, blocks: usize) {
        let level = self.any(RATE_LEVEL[usize::from(kind >= 4)]);
        let mut counts = Vec::new();
        for _ in 0..blocks {
            let mut bits = 0;
            let mut pulses = self.any(PULSE_COUNT[level]);
            while pulses == 17 {
                bits += 1;
                pulses = self.any(PULSE_COUNT[if bits < 10 { 9 } else { 10 }]);
            }
            counts.push((pulses, bits));
        }
        let mut values = Vec::new();
        for &(pulses, _) in &counts {
            self.split(16, pulses, &mut values);
        }
        for (block, &(_, bits)) in values.chunks_mut(16).zip(&counts) {
            for x in block {
                for _ in 0..bits {
                    *x = 2 * *x + self.any(LSB);
                }
            }
        }
        for (block, &(pulses, _)) in values.chunks(16).zip(&counts) {
            for _ in block.iter().filter(|&&x| x != 0) {
                self.any(SIGN[kind * 7 + pulses.min(6)]);
            }
        }
    }

    fn split(&mut self, len: usize, pulses: usize, out: &mut Vec<usize>) {
        if pulses == 0 || len == 1 {
            out.push(pulses);
            out.resize(out.len() + len - 1, 0);
            return;
        }
        let table = match len {
            16 => &SPLIT_16,
            8 => &SPLIT_8,
            4 => &SPLIT_4,
            _ => &SPLIT_2,
        };
        let left = self.any(table[pulses - 1]);
        self.split(len / 2, left, out);
        self.split(len / 2, pulses - left, out);
    }
}

/// Bit `i` of the result is set if channel `c` codes frame `i`.
fn mask(coded: &[[bool; 2]], c: usize) -> usize {
    let bits = coded.iter().enumerate();
    bits.map(|(i, f)| usize::from(f[c]) << i).sum()
}

fn layer(x: &Layout<'_>, coded: &[[bool; 2]], seed: u64, regular: bool, only: bool) -> Symbols {
    let mut w = Writer {
        random: Random::new(seed),
        symbols: vec![],
    };
    let subframes = if x.milliseconds == 10 { 2 } else { 4 };
    let mut before = [None; 2];
    for (i, frame) in coded.iter().enumerate() {
        for c in 0..x.channels {
            if !frame[c] {
                before[c] = None;
                continue;
            }
            if c == 0 && x.channels == 2 {
                w.weights();
                if !frame[1] {
                    w.symbols.push(MID_ONLY.interval(usize::from(only)));
                }
            }
            let scale = i == 0 || !regular && !coded[i - 1][c];
            before[c] = Some(w.frame(x.rate, subframes, before[c], scale));
        }
    }
    w.symbols
}

/// Everything from the header bits to the last SILK frame.
fn silk_symbols(x: &Layout<'_>) -> Symbols {
    let frames = x.milliseconds.div_ceil(20);
    assert_eq!(x.regular.len(), frames);
    assert!(x.redundant.is_empty() || x.redundant.len() == frames);
    let mut symbols = Symbols::new();
    let bit = |b: bool| if b { [1, 2, 2] } else { [0, 1, 2] };
    for c in 0..x.channels {
        symbols.extend((0..frames).map(|i| bit(x.regular[i][c])));
        symbols.push(bit(mask(x.redundant, c) != 0));
    }
    for c in 0..x.channels {
        let mask = mask(x.redundant, c);
        if frames > 1 && mask != 0 {
            symbols.push(LBRR_FLAGS[frames - 2].interval(mask - 1));
        }
    }
    symbols.extend(layer(x, x.redundant, x.seeds[1], false, x.mid_only));
    symbols.extend(layer(x, x.regular, x.seeds[0], true, true));
    symbols
}

/// Whole bits that a decoder has used after `symbols`, if it reads them all.
fn read(symbols: &Symbols, data: &[u8]) -> Option<u32> {
    let mut dec = RangeDecoder::new(data);
    for &[low, high, total] in symbols {
        dec.update(low, high, total).ok()?;
    }
    Some(dec.tell())
}

/// Coded symbols, zeros behind them, and the number of whole bits in use.
fn write(symbols: &Symbols) -> (Vec<u8>, u32) {
    let mut encoder = Encoder::new();
    for &[low, high, total] in symbols {
        encoder.encode(low, high, total);
    }
    let data = encoder.finish(4 * symbols.len() + 16);
    let used = read(symbols, &data).unwrap();
    (data, used)
}

/// A Hybrid packet of one frame, 10 or 20 ms, with a redundant CELT frame at
/// the beginning or the end. Both CELT frames have random contents.
pub fn hybrid_packet(x: &Layout<'_>, beginning: bool, full_band: bool) -> Vec<u8> {
    assert!(x.rate == Rate::Wb && x.milliseconds <= 20);
    let mut random = Random::new(!x.seeds[0]);
    let size = 10 + random.below(150);
    let mut symbols = silk_symbols(x);
    symbols.push([4095, 4096, 4096]);
    symbols.push([u32::from(beginning), 1 + u32::from(beginning), 2]);
    symbols.push([size as u32 - 2, size as u32 - 1, 256]);
    let (mut data, used) = write(&symbols);
    // The flushed value stays below its bound whatever follows.
    data.truncate(used as usize / 8 + 6);
    let rest = 20 + random.below(120) + size;
    data.extend((0..rest).map(|_| random.below(256) as u8));
    assert_eq!(read(&symbols, &data), Some(used));
    let config = 12 + 2 * usize::from(full_band) + x.milliseconds / 20;
    let mut packet = vec![(config << 3 | (x.channels - 1) << 2) as u8];
    packet.extend(data);
    packet
}

/// A SILK-only packet of one frame without room for a redundant CELT frame.
pub fn packet(x: &Layout<'_>) -> Vec<u8> {
    let symbols = silk_symbols(x);
    // The writer flushes more than necessary. Fewer than 17 bits may remain
    // unread, so end early at a value that still decodes the same.
    let (long, used) = write(&symbols);
    let data = (used.div_ceil(8) as usize..)
        .take_while(|len| used + 17 > 8 * *len as u32)
        .flat_map(|len| {
            let short = long[..len].to_vec();
            let mut above = short.clone();
            for byte in above.iter_mut().rev() {
                *byte = byte.wrapping_add(1);
                if *byte != 0 {
                    break;
                }
            }
            [short, above]
        })
        .find(|data| read(&symbols, data).is_some())
        .unwrap();
    let duration = [10, 20, 40, 60].iter().position(|&m| m == x.milliseconds);
    let config = 4 * x.rate as usize + duration.unwrap();
    let mut packet = vec![(config << 3 | (x.channels - 1) << 2) as u8];
    packet.extend(data);
    packet
}
