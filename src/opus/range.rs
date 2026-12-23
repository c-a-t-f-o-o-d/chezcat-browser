//! Entropy (range) decoder shared by SILK and CELT: RFC 6716 section 4.1.
//!
//! Range-coded symbols are read from the front of a frame and raw bits from
//! the back. The two regions may overlap, and both read zeros once exhausted,
//! so a short or damaged frame still decodes deterministically.

use super::OpusError;

/// `rng` is renormalized until it exceeds this.
const RANGE_BOTTOM: u32 = 1 << 23;
// General RFC 6716 contexts go up to 65535. Also support a
// power-of-two total of 65536 for a full 16-bit binary context.
const MAX_TOTAL: u32 = 1 << 16;
const MAX_RAW_BITS: u32 = 25;

/// A validated inverse cumulative distribution with a total of `1 << ftb`.
///
/// Entry `k` is the total minus the cumulative frequency through symbol `k`.
#[derive(Debug, Clone, Copy)]
pub struct Icdf<'a> {
    table: &'a [u8],
    ftb: u32,
}

impl<'a> Icdf<'a> {
    /// Requires `ftb <= 8`, a first entry below `1 << ftb` (symbol 0 must be
    /// possible, as it absorbs the rounding remainder), no increasing step and
    /// a final zero.
    pub const fn new(table: &'a [u8], ftb: u32) -> Option<Self> {
        if ftb > 8 || table.is_empty() || table[table.len() - 1] != 0 {
            return None;
        }
        if table[0] as u32 >= 1 << ftb {
            return None;
        }
        let mut i = 1;
        while i < table.len() {
            if table[i] > table[i - 1] {
                return None;
            }
            i += 1;
        }
        Some(Self { table, ftb })
    }

    /// Low and high cumulative frequency of a symbol, and the total.
    #[cfg(test)]
    pub fn interval(self, symbol: usize) -> [u32; 3] {
        let total = 1 << self.ftb;
        let low = symbol
            .checked_sub(1)
            .map_or(total, |i| self.table[i].into());
        [total - low, total - u32::from(self.table[symbol]), total]
    }
}

#[derive(Debug, Clone)]
pub struct RangeDecoder<'a> {
    data: &'a [u8],
    /// Next byte for the range coder.
    front: usize,
    /// Bytes already taken from the end for raw bits.
    back: usize,
    /// Buffered raw bits, least significant first.
    window: u64,
    window_bits: u32,
    nbits_total: u32,
    rng: u32,
    val: u32,
    /// Low bit of the last range coder byte, not yet used.
    rem: u32,
    corrupt: bool,
}

impl<'a> RangeDecoder<'a> {
    /// Initialization, section 4.1.1. An empty frame is valid.
    pub fn new(data: &'a [u8]) -> Self {
        let mut dec = Self {
            data,
            front: 0,
            back: 0,
            window: 0,
            window_bits: 0,
            nbits_total: 9,
            rng: 128,
            val: 0,
            rem: 0,
            corrupt: false,
        };
        let first = dec.next_byte();
        dec.val = 127 - (first >> 1);
        dec.rem = first & 1;
        dec.normalize();
        dec
    }

    fn next_byte(&mut self) -> u32 {
        match self.data.get(self.front) {
            Some(&b) => {
                self.front += 1;
                u32::from(b)
            }
            None => 0,
        }
    }

    /// Renormalization, section 4.1.2.1.
    fn normalize(&mut self) {
        while self.rng <= RANGE_BOTTOM {
            let next = self.next_byte();
            let sym = (self.rem << 7) | (next >> 1);
            self.rem = next & 1;
            // `val < rng <= 2^23`, so the shift cannot overflow.
            self.val = ((self.val << 8) + (255 - sym)) & 0x7fff_ffff;
            self.rng <<= 8;
            self.nbits_total = self.nbits_total.saturating_add(8);
        }
    }

    /// First half of symbol decoding (section 4.1.2): returns a value in
    /// `0..total`. The caller finds the symbol whose `[low, high)` contains it
    /// and must then call [`Self::update`] with the same `total`.
    pub fn decode(&self, total: u32) -> Result<u32, OpusError> {
        if total == 0 || total > MAX_TOTAL {
            return Err(OpusError::CoderParameter);
        }
        let scale = self.rng / total;
        Ok(total - (self.val / scale + 1).min(total))
    }

    /// `decode` for a total of `1 << bits` (section 4.1.3.1).
    pub fn decode_bin(&self, bits: u32) -> Result<u32, OpusError> {
        if bits > 16 {
            return Err(OpusError::CoderParameter);
        }
        self.decode(1 << bits)
    }

    /// Consumes a symbol whose interval contains `decode(total)` in this state.
    /// The caller must reuse the same total. No earlier query is stored.
    pub fn update(&mut self, low: u32, high: u32, total: u32) -> Result<(), OpusError> {
        let value = self.decode(total)?;
        if value < low || value >= high || high > total {
            return Err(OpusError::CoderParameter);
        }
        self.consume(low, high, total);
        Ok(())
    }

    /// Requires bounds that contain `decode(total)`.
    fn consume(&mut self, low: u32, high: u32, total: u32) {
        let scale = self.rng / total;
        let above = scale * (total - high);
        self.val -= above;
        self.rng = if low > 0 {
            scale * (high - low)
        } else {
            self.rng - above
        };
        self.normalize();
    }

    /// One bit that is set with probability `1 / 2^logp` (section 4.1.3.2).
    pub fn bit_logp(&mut self, logp: u32) -> Result<bool, OpusError> {
        if !(1..=16).contains(&logp) {
            return Err(OpusError::CoderParameter);
        }
        let split = self.rng >> logp;
        let bit = self.val < split;
        if bit {
            self.rng = split;
        } else {
            self.val -= split;
            self.rng -= split;
        }
        self.normalize();
        Ok(bit)
    }

    /// Table-driven symbol decoding (section 4.1.3.3).
    pub fn icdf(&mut self, icdf: Icdf<'_>) -> usize {
        let scale = self.rng >> icdf.ftb;
        let mut upper = self.rng;
        let mut symbol = 0;
        // Terminates: `Icdf` ends in zero and `val >= 0`.
        let mut lower = scale * u32::from(icdf.table[0]);
        while self.val < lower {
            symbol += 1;
            upper = lower;
            lower = scale * u32::from(icdf.table[symbol]);
        }
        self.val -= lower;
        self.rng = upper - lower;
        self.normalize();
        symbol
    }

    /// Raw bits from the end of the frame, at most 25 (section 4.1.4).
    pub fn raw_bits(&mut self, count: u32) -> Result<u32, OpusError> {
        if count > MAX_RAW_BITS {
            return Err(OpusError::CoderParameter);
        }
        while self.window_bits < count {
            let byte = if self.back < self.data.len() {
                self.back += 1;
                self.data[self.data.len() - self.back]
            } else {
                0
            };
            self.window |= u64::from(byte) << self.window_bits;
            self.window_bits += 8;
        }
        let bits = (self.window & ((1u64 << count) - 1)) as u32;
        self.window >>= count;
        self.window_bits -= count;
        self.nbits_total = self.nbits_total.saturating_add(count);
        Ok(bits)
    }

    /// A uniformly distributed integer in `0..total`, `total >= 2`
    /// (section 4.1.5). An out-of-range coding saturates to `total - 1` and
    /// marks the frame corrupt.
    pub fn uint(&mut self, total: u32) -> Result<u32, OpusError> {
        if total < 2 {
            return Err(OpusError::CoderParameter);
        }
        let max = total - 1;
        let bits = ilog(max);
        let low_bits = bits.saturating_sub(8);
        let high_total = (max >> low_bits) + 1;
        let high = self.decode(high_total)?;
        self.consume(high, high + 1, high_total);
        if low_bits == 0 {
            return Ok(high);
        }
        let value = (high << low_bits) | self.raw_bits(low_bits)?;
        if value > max {
            self.corrupt = true;
            return Ok(max);
        }
        Ok(value)
    }

    /// Drops bytes after the first `len` from the frame, which moves the start
    /// of the raw bits. Only valid before the first raw bit is read.
    pub fn truncate(&mut self, len: usize) -> Result<(), OpusError> {
        if self.back > 0 || len > self.data.len() {
            return Err(OpusError::CoderParameter);
        }
        self.data = &self.data[..len];
        Ok(())
    }

    /// Whether any decoded integer was out of range.
    pub fn is_corrupt(&self) -> bool {
        self.corrupt
    }

    /// Whole bits used so far, rounded up (section 4.1.6.1).
    pub fn tell(&self) -> u32 {
        self.nbits_total.saturating_sub(ilog(self.rng))
    }

    /// Bits used in units of 1/8 bit (section 4.1.6.2).
    pub fn tell_frac(&self) -> u32 {
        let mut log = ilog(self.rng);
        let mut r = self.rng >> (log - 16);
        for _ in 0..3 {
            r = (r * r) >> 15;
            let bit = r >> 16;
            log = 2 * log + bit;
            r >>= bit;
        }
        self.nbits_total.saturating_mul(8).saturating_sub(log)
    }

    /// The range size, used by CELT as a noise seed and by conformance checks.
    pub fn final_range(&self) -> u32 {
        self.rng
    }
}

/// Position of the highest set bit plus one; zero for zero.
fn ilog(x: u32) -> u32 {
    32 - x.leading_zeros()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Result, `tell`, `tell_frac` and range after an operation. All constants
    /// in the fixed vectors were produced with the Xiph reference coder.
    /// The standalone arithmetic cross-check in tools/verify_range.rs uses
    /// only Rust and independently computes its expected values.
    fn check(d: &RangeDecoder<'_>, out: u32, expected: (u32, u32, u32, u32)) {
        assert_eq!((out, d.tell(), d.tell_frac(), d.final_range()), expected);
    }

    const TABLE: [u8; 4] = [25, 23, 2, 0];

    #[test]
    fn reference_vector_all_operations() {
        let data = [0xa2, 0x26, 0x04, 0, 0, 0, 0, 0, 0x01, 0xab, 0xc2, 0x40];
        let mut d = RangeDecoder::new(&data);
        check(&d, 0, (0, 1, 8, 1 << 31));
        let v = d.decode(11).unwrap();
        d.update(3, 7, 11).unwrap();
        check(&d, v, (6, 3, 20, 780_903_144));
        let v = u32::from(d.bit_logp(3).unwrap());
        check(&d, v, (1, 6, 44, 97_612_893));
        let v = d.icdf(Icdf::new(&TABLE, 5).unwrap()) as u32;
        check(&d, v, (2, 7, 49, 64_058_442));
        let v = d.uint(201).unwrap();
        check(&d, v, (200, 14, 110, 81_586_688));
        let v = d.uint(1_000_000).unwrap();
        check(&d, v, (123_456, 34, 270, 85_249_536));
        let v = d.raw_bits(13).unwrap();
        check(&d, v, (0x1abc, 47, 374, 85_249_536));
        assert!(!d.is_corrupt());
    }

    #[test]
    fn out_of_range_integer_saturates() {
        let mut d = RangeDecoder::new(&[0xff, 0xff]);
        let v = d.uint(998).unwrap();
        check(&d, v, (997, 11, 88, 8_589_934));
        assert!(d.is_corrupt());
    }

    #[test]
    fn empty_frame_reads_zeros() {
        let mut d = RangeDecoder::new(&[]);
        let v = u32::from(d.bit_logp(1).unwrap());
        check(&d, v, (0, 2, 16, 1 << 30));
        let v = d.raw_bits(25).unwrap();
        check(&d, v, (0, 27, 216, 1 << 30));
    }

    #[test]
    fn raw_bits_run_backwards_lsb_first() {
        let mut d = RangeDecoder::new(&[0x12, 0x34, 0xab]);
        assert_eq!(d.raw_bits(4).unwrap(), 0xb);
        assert_eq!(d.raw_bits(8).unwrap(), 0x4a);
        assert_eq!(d.raw_bits(0).unwrap(), 0);
        // Overlaps the range coder's bytes, then runs out and pads with zeros.
        assert_eq!(d.raw_bits(20).unwrap(), 0x0123);
        assert_eq!(d.raw_bits(25).unwrap(), 0);
    }

    #[test]
    fn invalid_parameters_leave_state_unchanged() {
        let mut d = RangeDecoder::new(&[0x55; 4]);
        let before = (d.tell_frac(), d.final_range(), d.val);
        assert!(d.decode(0).is_err() && d.decode(MAX_TOTAL + 1).is_err());
        assert!(d.decode_bin(17).is_err() && d.raw_bits(26).is_err());
        assert!(d.bit_logp(0).is_err() && d.bit_logp(17).is_err());
        assert!(d.uint(1).is_err());
        let v = d.decode(100).unwrap();
        assert!(d.update(v + 1, v + 2, 100).is_err());
        assert!(d.update(v, 101, 100).is_err());
        assert_eq!((d.tell_frac(), d.final_range(), d.val), before);
    }

    #[test]
    fn icdf_validation() {
        assert!(Icdf::new(&[], 8).is_none());
        assert!(Icdf::new(&[1], 8).is_none());
        assert!(Icdf::new(&[3, 4, 0], 8).is_none());
        assert!(Icdf::new(&[32, 0], 5).is_none());
        assert!(Icdf::new(&[0], 9).is_none());
        assert!(Icdf::new(&[4, 4, 0], 8).is_some());
    }

    #[test]
    fn arbitrary_input_keeps_invariants() {
        let table = Icdf::new(&TABLE, 5).unwrap();
        let mut seed = 0x2545_f491u32;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for _ in 0..5_000 {
            let data: Vec<u8> = (0..next() % 16).map(|_| next() as u8).collect();
            let mut d = RangeDecoder::new(&data);
            for _ in 0..100 {
                match next() % 4 {
                    0 => assert!(d.icdf(table) < 4),
                    1 => assert!(d.bit_logp(1 + next() % 16).is_ok()),
                    2 => {
                        let total = 2 + next() % (u32::MAX - 2);
                        assert!(d.uint(total).unwrap() < total);
                    }
                    _ => assert!(d.raw_bits(next() % 26).is_ok()),
                }
                assert!(d.val < d.rng && d.rng > RANGE_BOTTOM);
            }
        }
    }
}
