//! Test-only range encoder written from RFC 6716 section 5.1, with verified
//! erratum 4853 applied.

pub struct Encoder {
    out: Vec<u8>,
    raw: Vec<bool>,
    val: u32,
    rng: u32,
    rem: Option<u32>,
    ext: usize,
}

impl Encoder {
    pub fn new() -> Self {
        Self {
            out: vec![],
            raw: vec![],
            val: 0,
            rng: 1 << 31,
            rem: None,
            ext: 0,
        }
    }

    pub fn encode(&mut self, low: u32, high: u32, total: u32) {
        let r = self.rng / total;
        if low > 0 {
            self.val += self.rng - r * (total - low);
            self.rng = r * (high - low);
        } else {
            self.rng -= r * (total - high);
        }
        while self.rng <= 1 << 23 {
            self.carry(self.val >> 23);
            self.val = (self.val << 8) & 0x7fff_ffff;
            self.rng <<= 8;
        }
    }

    fn carry(&mut self, c: u32) {
        if c == 255 {
            self.ext += 1;
            return;
        }
        let b = c >> 8;
        if let Some(rem) = self.rem {
            self.out.push((rem + b) as u8);
        }
        for _ in 0..self.ext {
            self.out.push((255 + b) as u8);
        }
        self.ext = 0;
        self.rem = Some(c & 255);
    }

    pub fn raw(&mut self, value: u32, bits: u32) {
        self.raw.extend((0..bits).map(|i| value >> i & 1 != 0));
    }

    /// Only for totals of at most 256.
    pub fn uint(&mut self, value: u32, total: u32) {
        assert!(total <= 256);
        self.encode(value, value + 1, total);
    }

    /// Range bytes at the front, raw bits from the back, zeros between.
    pub fn finish(mut self, size: usize) -> Vec<u8> {
        for _ in 0..4 {
            self.carry(self.val >> 23);
            self.val = (self.val << 8) & 0x7fff_ffff;
        }
        self.carry(0);
        assert!(self.out.len() + self.raw.len().div_ceil(8) <= size);
        let mut data = self.out;
        data.resize(size, 0);
        for (i, &bit) in self.raw.iter().enumerate() {
            data[size - 1 - i / 8] |= u8::from(bit) << (i % 8);
        }
        data
    }
}
