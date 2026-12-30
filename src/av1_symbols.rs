//! AV1 tile entropy reader. A context stores only rows that diverge from defaults.
#![allow(dead_code)]
use std::collections::BTreeMap;
#[path = "av1_distributions.rs"]
pub mod distributions;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Limit,
    Cancelled,
    Distribution,
    Index,
    Exhausted,
    Padding,
    Missing,
    Width,
}
pub type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub bytes: usize,
    pub work: usize,
    pub rows: usize,
    pub stop: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    fn step(&mut self) -> Result<()> {
        if (self.stop)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(1).ok_or(Error::Limit)?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cdf {
    values: [u16; 16],
    n: usize,
    count: u8,
}
impl Cdf {
    /// Supply interior thresholds, without the fixed terminal or the adaptation count.
    pub fn new(values: &[u16]) -> Result<Self> {
        if !(1..=15).contains(&values.len())
            || values[0] == 0
            || values.iter().any(|&x| x >= 32768)
            || values.windows(2).any(|w| w[0] >= w[1])
        {
            return Err(Error::Distribution);
        }
        let mut table = [32768; 16];
        table[..values.len()].copy_from_slice(values);
        Ok(Self {
            values: table,
            n: values.len() + 1,
            count: 0,
        })
    }
    pub fn cumulative(&self) -> &[u16] {
        &self.values[..self.n]
    }
    pub fn count(&self) -> u8 {
        self.count
    }
    fn update(&mut self, symbol: usize) {
        let shift =
            3 + u32::from(self.count >= 16) + u32::from(self.count >= 32) + self.n.ilog2().min(2);
        for (i, v) in self.values[..self.n - 1].iter_mut().enumerate() {
            if i < symbol {
                *v -= *v >> shift
            } else {
                *v += (32768 - *v) >> shift
            }
        }
        self.count = (self.count + 1).min(32)
    }
}
pub struct Table {
    pub name: &'static str,
    pub axes: &'static [usize],
    pub symbols: usize,
    pub coefficients: bool,
    thresholds: &'static [u16],
}
impl Table {
    pub fn rows(&self) -> usize {
        self.thresholds.len() / self.symbols.saturating_sub(1).max(1)
    }
    pub fn row(&self, i: usize) -> Result<Cdf> {
        if i >= self.rows() || !(2..=16).contains(&self.symbols) {
            return Err(Error::Index);
        }
        let w = self.symbols - 1;
        Cdf::new(&self.thresholds[i * w..(i + 1) * w])
    }
    fn coordinates(&self, q: u8, indices: &[usize]) -> Result<usize> {
        let mut start = 0;
        let mut axes = self.axes;
        if self.coefficients {
            start = match q {
                0..=20 => 0,
                21..=60 => 1,
                61..=120 => 2,
                _ => 3,
            };
            axes = axes.get(1..).ok_or(Error::Index)?
        }
        if indices.len() != axes.len() {
            return Err(Error::Index);
        }
        indices
            .iter()
            .zip(axes)
            .try_fold(start, |a: usize, (&x, &max)| {
                if x >= max {
                    return Err(Error::Index);
                }
                a.checked_mul(max)
                    .and_then(|v| v.checked_add(x))
                    .ok_or(Error::Index)
            })
    }
    fn copies(&self) -> usize {
        match self.name {
            "Mv_Class0_Bit" | "Mv_Class0_Hp" | "Mv_Sign" | "Mv_Bit" | "Mv_Hp" => 4,
            "Mv_Joint" | "Mv_Class" | "Mv_Fr" | "Mv_Class0_Fr" => 2,
            "Delta_Lf" => 5,
            _ => 1,
        }
    }
}
pub fn table(name: &str) -> Result<usize> {
    if name.len() > 96 {
        return Err(Error::Index);
    }
    distributions::TABLES
        .iter()
        .position(|t| t.name == name)
        .ok_or(Error::Index)
}
pub struct Decoder<'a> {
    bytes: &'a [u8],
    bits: usize,
    consumed: usize,
    range: u32,
    value: u32,
    adapt: bool,
}
impl<'a> Decoder<'a> {
    pub fn new(bytes: &'a [u8], adapt: bool, b: &mut Budget<'_>) -> Result<Self> {
        b.step()?;
        if bytes.len() > b.bytes {
            return Err(Error::Limit);
        }
        let bits = bytes.len().checked_mul(8).ok_or(Error::Limit)?;
        if bits == 0 {
            return Err(Error::Exhausted);
        }
        let first =
            (u32::from(bytes[0]) << 7) | (u32::from(bytes.get(1).copied().unwrap_or(0)) >> 1);
        Ok(Self {
            bytes,
            bits,
            consumed: 0,
            range: 32768,
            value: 32767 - first,
            adapt,
        })
    }
    pub fn state(&self) -> (u32, u32, usize) {
        (self.range, self.value, self.consumed)
    }
    fn bit(&self, i: usize) -> u32 {
        self.bytes
            .get(i / 8)
            .map_or(0, |v| u32::from((v >> (7 - i % 8)) & 1))
    }
    pub fn symbol(&mut self, c: &mut Cdf, b: &mut Budget<'_>) -> Result<usize> {
        b.step()?;
        let mut high = self.range;
        for (i, &threshold) in c.cumulative().iter().enumerate() {
            let tail = (32768 - u32::from(threshold)) >> 6;
            let low = ((self.range >> 8) * tail >> 1) + 4 * (c.n - 1 - i) as u32;
            if low >= high {
                return Err(Error::Distribution);
            }
            if self.value < low {
                high = low;
                continue;
            }
            let span = high - low;
            let shift = 15 - span.ilog2();
            let end = self
                .consumed
                .checked_add(shift as usize)
                .ok_or(Error::Limit)?;
            if end >= self.bits {
                return Err(Error::Exhausted);
            }
            let mut v = self.value - low;
            for pos in self.consumed..end {
                v = (v << 1) | (1 - self.bit(pos.checked_add(15).ok_or(Error::Limit)?))
            }
            self.consumed = end;
            self.range = span << shift;
            self.value = v;
            if self.adapt {
                c.update(i)
            }
            return Ok(i);
        }
        Err(Error::Distribution)
    }
    pub fn boolean(&mut self, b: &mut Budget<'_>) -> Result<bool> {
        Ok(self.symbol(&mut Cdf::new(&[16384])?, b)? != 0)
    }
    pub fn literal(&mut self, n: u32, b: &mut Budget<'_>) -> Result<u32> {
        if n > 32 {
            return Err(Error::Width);
        }
        let mut x = 0;
        for _ in 0..n {
            x = (x << 1) | u32::from(self.boolean(b)?)
        }
        Ok(x)
    }
    pub fn finish(self, b: &mut Budget<'_>) -> Result<()> {
        b.step()?;
        if self.consumed >= self.bits || self.bit(self.consumed) != 1 {
            return Err(Error::Padding);
        }
        for i in self.consumed + 1..self.bits {
            if i % 8 == 0 {
                b.step()?
            }
            if self.bit(i) != 0 {
                return Err(Error::Padding);
            }
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Ord, PartialOrd, Eq, PartialEq)]
pub struct Key {
    family: usize,
    copy: usize,
    row: usize,
}
pub struct Context {
    q: u8,
    changes: BTreeMap<Key, Cdf>,
}
impl Context {
    pub fn new(q: u8) -> Self {
        Self {
            q,
            changes: BTreeMap::new(),
        }
    }
    pub fn key(&self, family: usize, copy: usize, indices: &[usize]) -> Result<Key> {
        let t = distributions::TABLES.get(family).ok_or(Error::Index)?;
        if copy >= t.copies() {
            return Err(Error::Index);
        }
        Ok(Key {
            family,
            copy,
            row: t.coordinates(self.q, indices)?,
        })
    }
    pub fn distribution(&self, key: Key) -> Result<Cdf> {
        if let Some(x) = self.changes.get(&key) {
            Ok(*x)
        } else {
            distributions::TABLES
                .get(key.family)
                .ok_or(Error::Index)?
                .row(key.row)
        }
    }
    pub fn read(&mut self, d: &mut Decoder<'_>, key: Key, b: &mut Budget<'_>) -> Result<usize> {
        if d.adapt && self.changes.len() >= b.rows && !self.changes.contains_key(&key) {
            return Err(Error::Limit);
        }
        let mut c = self.distribution(key)?;
        let x = d.symbol(&mut c, b)?;
        if d.adapt {
            self.changes.insert(key, c);
        }
        Ok(x)
    }
    fn copy(&self, reset: bool, b: &mut Budget<'_>) -> Result<Self> {
        let mut other = Self::new(self.q);
        for (&k, &v) in &self.changes {
            b.step()?;
            if distributions::TABLES[k.family].name == "Intra_Frame_Y_Mode" {
                continue;
            }
            if other.changes.len() >= b.rows {
                return Err(Error::Limit);
            }
            other
                .changes
                .insert(k, if reset { Cdf { count: 0, ..v } } else { v });
        }
        Ok(other)
    }
    pub fn tile(&self, b: &mut Budget<'_>) -> Result<Self> {
        self.copy(false, b)
    }
    pub fn finish_tile(
        &mut self,
        d: Decoder<'_>,
        tile: Self,
        number: usize,
        update: usize,
        disabled: bool,
        b: &mut Budget<'_>,
    ) -> Result<()> {
        d.finish(b)?;
        if !disabled && number == update {
            *self = tile.copy(false, b)?
        }
        Ok(())
    }
}
#[derive(Default)]
pub struct Frames([Option<Context>; 8]);
impl Frames {
    pub fn save(&mut self, index: usize, context: &Context, b: &mut Budget<'_>) -> Result<()> {
        b.step()?;
        let slot = self.0.get_mut(index).ok_or(Error::Index)?;
        *slot = Some(context.copy(false, b)?);
        Ok(())
    }
    pub fn load(&self, index: usize, b: &mut Budget<'_>) -> Result<Context> {
        b.step()?;
        self.0
            .get(index)
            .ok_or(Error::Index)?
            .as_ref()
            .ok_or(Error::Missing)?
            .copy(true, b)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            bytes: 4096,
            work: 9999,
            rows: 128,
            stop: &|| false,
        }
    }
    #[test]
    fn defaults_are_valid() {
        assert_eq!(distributions::TABLES.len(), 96);
        let mut n = 0;
        for t in distributions::TABLES {
            assert_eq!(t.rows(), t.axes.iter().product());
            for i in 0..t.rows() {
                let c = t.row(i).unwrap();
                assert_eq!(c.cumulative().last(), Some(&32768));
                assert_eq!(c.count(), 0);
                n += 1
            }
        }
        assert_eq!(n, 4011);
        assert_eq!(
            distributions::TABLES[table("Intrabc").unwrap()]
                .row(0)
                .unwrap()
                .cumulative(),
            [30531, 32768]
        )
    }
    #[test]
    fn manual_half_probability() {
        let mut d = Decoder::new(&[0x20, 0], true, &mut b()).unwrap();
        let mut c = Cdf::new(&[16384]).unwrap();
        assert_eq!(d.state(), (32768, 28671, 0));
        assert_eq!(d.symbol(&mut c, &mut b()), Ok(0));
        assert_eq!(d.state(), (65520, 49135, 2));
        assert_eq!(c.cumulative(), [17408, 32768]);
        assert_eq!(d.finish(&mut b()), Ok(()));
        let mut d = Decoder::new(&[0xc0], false, &mut b()).unwrap();
        assert_eq!(d.literal(1, &mut b()), Ok(1));
        assert_eq!(d.state(), (32776, 16383, 1));
        d.finish(&mut b()).unwrap()
    }
    #[test]
    fn adaptation_and_counters() {
        let mut c = Cdf::new(&[8192, 16384, 24576]).unwrap();
        c.update(1);
        assert_eq!(c.cumulative(), [7936, 16896, 24832, 32768]);
        for _ in 0..500 {
            c.update(3)
        }
        assert_eq!(c.count(), 32);
        assert!(c.cumulative().windows(2).all(|w| w[0] <= w[1]))
    }
    #[test]
    fn context_selection_and_storage() {
        let mut ctx = Context::new(100);
        let k = ctx.key(table("Mv_Sign").unwrap(), 1, &[]).unwrap();
        let mut tile = ctx.tile(&mut b()).unwrap();
        let mut d = Decoder::new(&[0x20], true, &mut b()).unwrap();
        tile.read(&mut d, k, &mut b()).unwrap();
        ctx.finish_tile(d, tile, 2, 2, false, &mut b()).unwrap();
        assert_eq!(ctx.distribution(k).unwrap().count(), 1);
        let mut frames = Frames::default();
        frames.save(3, &ctx, &mut b()).unwrap();
        let loaded = frames.load(3, &mut b()).unwrap();
        assert_eq!(loaded.distribution(k).unwrap().count(), 0);
        assert_eq!(loaded.distribution(k).unwrap().cumulative(), [17408, 32768]);
        let t = table("Txb_Skip").unwrap();
        for (q, i) in [(20, 0), (21, 1), (60, 1), (61, 2), (120, 2), (121, 3)] {
            assert_eq!(Context::new(q).key(t, 0, &[0, 0]).unwrap().row, i * 65)
        }
    }
    #[test]
    fn bounds_and_bad_trailing_bits() {
        for v in [&[][..], &[0], &[32768], &[3, 2], &[1; 16]] {
            assert_eq!(Cdf::new(v), Err(Error::Distribution))
        }
        let mut d = Decoder::new(&[0x81], true, &mut b()).unwrap();
        assert_eq!(d.literal(33, &mut b()), Err(Error::Width));
        assert_eq!(d.finish(&mut b()), Err(Error::Padding));
        let mut d = Decoder::new(&[0], true, &mut b()).unwrap();
        assert_eq!(d.literal(16, &mut b()), Err(Error::Exhausted));
        assert!(matches!(
            Frames::default().load(1, &mut b()),
            Err(Error::Missing)
        ));
        assert!(matches!(
            Decoder::new(
                &[0],
                true,
                &mut Budget {
                    stop: &|| true,
                    ..b()
                }
            ),
            Err(Error::Cancelled)
        ));
        assert!(matches!(
            Decoder::new(&[0], true, &mut Budget { bytes: 0, ..b() }),
            Err(Error::Limit)
        ))
    }
}
