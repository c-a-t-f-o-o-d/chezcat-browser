//! PCM, IEEE float and G.711 audio from RIFF, RF64 and AIFF containers.
#![allow(dead_code)]
use std::collections::{BTreeMap, VecDeque};
type Tag = [u8; 4];
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Short,
    Size,
    Format,
    Unsupported,
    Duplicate,
    Missing,
    Rate,
    Limit,
    Cancelled,
}
pub type Result<T> = std::result::Result<T, Error>;
pub struct Limits<'a> {
    pub bytes: usize,
    pub channels: usize,
    pub frames: usize,
    pub samples: usize,
    pub chunks: usize,
    pub stop: &'a dyn Fn() -> bool,
}
impl Limits<'_> {
    fn check(&self) -> Result<()> {
        if (self.stop)() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Signed,
    Unsigned,
    Float,
    ALaw,
    MuLaw,
}
#[derive(Debug)]
pub struct Format {
    pub codec: Codec,
    pub rate: f64,
    pub channels: u16,
    pub mask: u32,
    pub valid_bits: u16,
    pub bytes: u16,
    pub little: bool,
}
#[derive(Debug)]
pub struct Audio {
    pub format: Format,
    pub frames: usize,
    pub interleaved: Vec<f32>,
}
struct Data<'a> {
    s: &'a [u8],
    le: bool,
}
impl<'a> Data<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (a, b) = self.s.split_at_checked(n).ok_or(Error::Short)?;
        self.s = b;
        Ok(a)
    }
    fn arr<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| Error::Short)
    }
    fn word(&mut self) -> Result<u16> {
        let x = self.arr()?;
        Ok(if self.le {
            u16::from_le_bytes(x)
        } else {
            u16::from_be_bytes(x)
        })
    }
    fn int(&mut self) -> Result<u32> {
        let x = self.arr()?;
        Ok(if self.le {
            u32::from_le_bytes(x)
        } else {
            u32::from_be_bytes(x)
        })
    }
    fn wide(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.arr()?))
    }
    fn chunk(&mut self, size: u64) -> Result<&'a [u8]> {
        let bytes = self.take(usize::try_from(size).map_err(|_| Error::Size)?)?;
        self.take((size & 1) as usize)?;
        Ok(bytes)
    }
}
fn riff_format(s: &[u8]) -> Result<Format> {
    let mut d = Data { s, le: true };
    let mut tag = d.word()?;
    let channels = d.word()?;
    let hz = d.int()?;
    let average = d.int()?;
    let align = d.word()?;
    let bits = d.word()?;
    let size = if !d.s.is_empty() {
        d.word()? as usize
    } else {
        0
    };
    if size != d.s.len() {
        return Err(Error::Size);
    }
    let mut valid_bits = bits;
    let mut mask = 0;
    if tag == 65534 {
        if size < 22 || bits % 8 != 0 {
            return Err(Error::Format);
        }
        valid_bits = d.word()?;
        mask = d.int()?;
        tag = d.word()?;
        if d.take(14)? != [0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113] {
            return Err(Error::Unsupported);
        }
        if mask != 0 && (mask.count_ones() != channels as u32 || mask & !0x3ffff != 0) {
            return Err(Error::Format);
        }
    }
    let bytes = bits.div_ceil(8);
    if channels == 0
        || hz == 0
        || channels.checked_mul(bytes) != Some(align)
        || hz.checked_mul(align as u32) != Some(average)
        || valid_bits == 0
        || valid_bits > bits
    {
        return Err(Error::Format);
    }
    let codec = match tag {
        1 if (8..=32).contains(&bits) => {
            if bits == 8 {
                Codec::Unsigned
            } else {
                Codec::Signed
            }
        }
        3 if matches!(bits, 32 | 64) && bits == valid_bits => Codec::Float,
        6 if bits == 8 && valid_bits == 8 => Codec::ALaw,
        7 if bits == 8 && valid_bits == 8 => Codec::MuLaw,
        _ => return Err(Error::Unsupported),
    };
    Ok(Format {
        codec,
        rate: hz as f64,
        channels,
        mask,
        valid_bits,
        bytes,
        little: true,
    })
}
pub fn extended(bytes: [u8; 10]) -> Result<f64> {
    let e = u16::from_be_bytes([bytes[0], bytes[1]]);
    let m = u64::from_be_bytes(bytes[2..].try_into().map_err(|_| Error::Short)?);
    if e == 0 || e >= 32767 || m >> 63 != 1 {
        return Err(Error::Rate);
    }
    let rate = (m as f64 / 9223372036854775808.0) * 2f64.powi(i32::from(e) - 16383);
    if rate.is_finite() && rate > 0.0 {
        Ok(rate)
    } else {
        Err(Error::Rate)
    }
}
fn aiff_format(s: &[u8], compressed: bool) -> Result<(Format, u64)> {
    let mut d = Data { s, le: false };
    let channels = d.word()?;
    let frames = u64::from(d.int()?);
    let bits = d.word()?;
    let rate = extended(d.arr()?)?;
    if channels == 0 {
        return Err(Error::Format);
    }
    let kind = if compressed {
        let k = d.arr()?;
        let n = usize::from(d.take(1)?[0]);
        d.take(n)?;
        if n % 2 == 0 {
            d.take(1)?;
        }
        k
    } else {
        *b"NONE"
    };
    if !d.s.is_empty() {
        return Err(Error::Size);
    }
    let (codec, bytes) = match &kind {
        b"NONE" | b"twos" | b"sowt" if (1..=32).contains(&bits) => {
            (Codec::Signed, bits.div_ceil(8))
        }
        b"raw " if bits == 8 => (Codec::Unsigned, 1),
        b"fl32" | b"FL32" if bits == 32 => (Codec::Float, 4),
        b"fl64" | b"FL64" if bits == 64 => (Codec::Float, 8),
        b"ulaw" | b"ULAW" if matches!(bits, 8 | 16) => (Codec::MuLaw, 1),
        b"alaw" | b"ALAW" if matches!(bits, 8 | 16) => (Codec::ALaw, 1),
        _ => return Err(Error::Unsupported),
    };
    Ok((
        Format {
            codec,
            rate,
            channels,
            mask: 0,
            valid_bits: bits,
            bytes,
            little: kind == *b"sowt",
        },
        frames,
    ))
}
fn compand(code: u8, a: bool) -> f32 {
    let v = if a { code ^ 0x55 } else { !code };
    let exp = (v >> 4) & 7;
    let q = i32::from(v & 15);
    let magnitude = if a {
        if exp == 0 {
            16 * q + 8
        } else {
            (16 * q + 264) << (exp - 1)
        }
    } else {
        ((8 * q + 132) << exp) - 132
    };
    let negative = (v & 128 != 0) != a;
    (if negative { -magnitude } else { magnitude }) as f32 / 32768.0
}
fn convert(bytes: &[u8], f: &Format) -> Result<f32> {
    let mut raw = 0u64;
    for (i, &v) in bytes.iter().enumerate() {
        let place = if f.little { i } else { bytes.len() - 1 - i };
        raw |= u64::from(v) << (place * 8)
    }
    Ok(match f.codec {
        Codec::Signed | Codec::Unsigned => {
            let bits = f.bytes * 8;
            let slack = bits - f.valid_bits;
            if raw & ((1u64 << slack) - 1) != 0 {
                return Err(Error::Format);
            }
            let x = if f.codec == Codec::Unsigned {
                raw as i64 - 128
            } else {
                ((raw << (64 - bits)) as i64) >> (64 - bits)
            };
            x as f32 / (1u64 << (bits - 1)) as f32
        }
        Codec::Float if f.bytes == 4 => f32::from_bits(raw as u32),
        Codec::Float => f64::from_bits(raw) as f32,
        Codec::ALaw | Codec::MuLaw => compand(raw as u8, f.codec == Codec::ALaw),
    })
}
fn once<T>(slot: &mut Option<T>, value: T) -> Result<()> {
    if slot.replace(value).is_some() {
        Err(Error::Duplicate)
    } else {
        Ok(())
    }
}
pub fn decode(bytes: &[u8], l: &Limits<'_>) -> Result<Audio> {
    l.check()?;
    if bytes.len() > l.bytes {
        return Err(Error::Limit);
    }
    let mut d = Data { s: bytes, le: true };
    let root: Tag = d.arr()?;
    let rf = matches!(&root, b"RF64" | b"BW64");
    let form = root == *b"FORM";
    if !rf && !form && root != *b"RIFF" {
        return Err(Error::Unsupported);
    }
    d.le = !form;
    let declared = d.int()?;
    let ty: Tag = d.arr()?;
    let aifc = ty == *b"AIFC";
    if if form {
        !aifc && ty != *b"AIFF"
    } else {
        ty != *b"WAVE"
    } {
        return Err(Error::Format);
    }
    let mut table: BTreeMap<Tag, VecDeque<u64>> = BTreeMap::new();
    let mut data64 = None;
    let mut expected = None;
    let mut count = 0;
    let length = if rf {
        if declared != u32::MAX || d.arr::<4>()? != *b"ds64" {
            return Err(Error::Format);
        }
        let n = d.int()?;
        let mut ds = Data {
            s: d.chunk(u64::from(n))?,
            le: true,
        };
        let size = ds.wide()?;
        data64 = Some(ds.wide()?);
        let frames = ds.wide()?;
        if frames != 0 {
            expected = Some(frames)
        }
        let entries = ds.int()? as usize;
        if entries > l.chunks {
            return Err(Error::Limit);
        }
        for _ in 0..entries {
            l.check()?;
            let tag = ds.arr()?;
            table.entry(tag).or_default().push_back(ds.wide()?)
        }
        if !ds.s.is_empty() {
            return Err(Error::Size);
        }
        count = 1;
        size
    } else {
        u64::from(declared)
    };
    if length.checked_add(8) != Some(bytes.len() as u64) {
        return Err(Error::Size);
    }
    let mut fmt = None;
    let mut audio = None;
    let mut version = false;
    let mut fact = None;
    let mut block = 0;
    if count > l.chunks {
        return Err(Error::Limit);
    }
    while !d.s.is_empty() {
        l.check()?;
        if count >= l.chunks {
            return Err(Error::Limit);
        }
        count += 1;
        let name: Tag = d.arr()?;
        let n = d.int()?;
        let size = if rf && n == u32::MAX {
            if name == *b"data" {
                data64.take()
            } else {
                table.get_mut(&name).and_then(VecDeque::pop_front)
            }
            .ok_or(Error::Missing)?
        } else {
            u64::from(n)
        };
        let part = d.chunk(size)?;
        match (&name, form) {
            (b"fmt ", false) => once(&mut fmt, riff_format(part)?)?,
            (b"data", false) => {
                if fmt.is_none() {
                    return Err(Error::Missing);
                }
                once(&mut audio, part)?
            }
            (b"fact", false) => {
                let n = Data { s: part, le: true }.int()?;
                once(&mut fact, n)?
            }
            (b"ds64", false) if rf => return Err(Error::Duplicate),
            (b"COMM", true) => {
                let (f, n) = aiff_format(part, aifc)?;
                once(&mut fmt, f)?;
                expected = Some(n)
            }
            (b"FVER", true) if aifc => {
                if version || part != [0xa2, 0x80, 0x51, 0x40] {
                    return Err(Error::Format);
                }
                version = true
            }
            (b"SSND", true) => {
                let mut a = Data { s: part, le: false };
                let offset = a.int()? as usize;
                block = a.int()? as usize;
                a.take(offset)?;
                once(&mut audio, a.s)?
            }
            _ => (),
        }
    }
    if aifc && !version || rf && data64.is_some() {
        return Err(Error::Missing);
    }
    let format = fmt.ok_or(Error::Missing)?;
    let channels = format.channels as usize;
    if channels > l.channels {
        return Err(Error::Limit);
    }
    let width = usize::from(format.bytes);
    let stride = channels.checked_mul(width).ok_or(Error::Limit)?;
    let mut raw = match audio {
        None if form && expected == Some(0) => &[][..],
        Some(raw) => raw,
        _ => return Err(Error::Missing),
    };
    if form && block != 0 {
        let size = usize::try_from(expected.ok_or(Error::Missing)?)
            .map_err(|_| Error::Limit)?
            .checked_mul(stride)
            .ok_or(Error::Limit)?;
        if raw.len().saturating_sub(size) >= block {
            return Err(Error::Size);
        }
        raw = raw.get(..size).ok_or(Error::Short)?
    }
    let frames = raw.len() / stride;
    if raw.len() % stride != 0
        || expected.is_some_and(|n| n != frames as u64)
        || fact.is_some_and(|n| n != u32::MAX && n as usize != frames)
    {
        return Err(Error::Size);
    }
    let samples = raw.len() / width;
    if frames > l.frames || samples > l.samples {
        return Err(Error::Limit);
    }
    let mut interleaved = vec![];
    interleaved
        .try_reserve_exact(samples)
        .map_err(|_| Error::Limit)?;
    for s in raw.chunks_exact(width) {
        l.check()?;
        interleaved.push(convert(s, &format)?)
    }
    Ok(Audio {
        format,
        frames,
        interleaved,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn l() -> Limits<'static> {
        Limits {
            bytes: 2048,
            channels: 8,
            frames: 100,
            samples: 128,
            chunks: 12,
            stop: &|| false,
        }
    }
    fn part(tag: &Tag, p: &[u8], le: bool) -> Vec<u8> {
        let n = p.len() as u32;
        let size = if le { n.to_le_bytes() } else { n.to_be_bytes() };
        [tag.as_slice(), &size, p, &[0][..p.len() % 2]].concat()
    }
    fn fmt(tag: u16, bits: u16) -> Vec<u8> {
        let w = bits.div_ceil(8);
        [
            &tag.to_le_bytes()[..],
            &1u16.to_le_bytes(),
            &8000u32.to_le_bytes(),
            &(8000 * u32::from(w)).to_le_bytes(),
            &w.to_le_bytes(),
            &bits.to_le_bytes(),
        ]
        .concat()
    }
    fn wave(f: &[u8], data: &[u8]) -> Vec<u8> {
        part(
            b"RIFF",
            &[
                b"WAVE".to_vec(),
                part(b"JUNK", &[9], true),
                part(b"fmt ", f, true),
                part(b"data", data, true),
            ]
            .concat(),
            true,
        )
    }
    #[test]
    fn linear_widths_padding_and_floats() {
        for bits in 8u16..=32 {
            let mut bytes = vec![0; bits.div_ceil(8) as usize];
            if bits != 8 {
                *bytes.last_mut().unwrap() = 128
            }
            let audio = decode(&wave(&fmt(1, bits), &bytes), &l()).unwrap();
            assert_eq!(audio.interleaved, [-1.0])
        }
        for raw in [
            0.625f32.to_le_bytes().to_vec(),
            0.625f64.to_le_bytes().to_vec(),
        ] {
            assert_eq!(
                decode(&wave(&fmt(3, raw.len() as u16 * 8), &raw), &l())
                    .unwrap()
                    .interleaved,
                [0.625]
            )
        }
    }
    #[test]
    fn g711() {
        for (code, values, expected) in
            [(6, [0xd5, 0x55], [8, -8]), (7, [0x80, 0], [32124, -32124])]
        {
            let audio = decode(&wave(&fmt(code, 8), &values), &l()).unwrap();
            assert_eq!(audio.interleaved, expected.map(|x| x as f32 / 32768.0))
        }
    }
    #[test]
    fn extensible_left_alignment() {
        let mut f = fmt(65534, 24);
        f.extend([
            22, 0, 20, 0, 4, 0, 0, 0, 1, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113,
        ]);
        let bytes = wave(&f, &[0, 0, 64]);
        let a = decode(&bytes, &l()).unwrap();
        assert_eq!(a.format.mask, 4);
        assert_eq!(a.interleaved, [0.5]);
        assert!(decode(&wave(&f, &[1, 0, 64]), &l()).is_err());
        f[20] = 3;
        assert!(decode(&wave(&f, &[0; 3]), &l()).is_err())
    }
    #[test]
    fn rf64_substitution() {
        let mut bytes = wave(&fmt(1, 16), &[0, 128]);
        let n = (bytes.len() + 36 - 8) as u64;
        bytes[..8].copy_from_slice(b"RF64\xff\xff\xff\xff");
        let end = bytes.len();
        bytes[end - 6..end - 2].fill(255);
        let ds = [
            n.to_le_bytes().to_vec(),
            2u64.to_le_bytes().to_vec(),
            1u64.to_le_bytes().to_vec(),
            vec![0; 4],
        ]
        .concat();
        bytes.splice(12..12, part(b"ds64", &ds, true));
        assert_eq!(decode(&bytes, &l()).unwrap().interleaved, [-1.0]);
        bytes[28] = 8;
        assert!(decode(&bytes, &l()).is_err())
    }
    #[test]
    fn apple_extended_and_sound_offset() {
        for compressed in [false, true] {
            let mut common = vec![0, 1, 0, 0, 0, 1, 0, 16, 64, 14, 172, 68, 0, 0, 0, 0, 0, 0];
            let mut body = if compressed {
                b"AIFC".to_vec()
            } else {
                b"AIFF".to_vec()
            };
            if compressed {
                body.extend(part(b"FVER", &[162, 128, 81, 64], false));
                common.extend(b"sowt\0\0")
            }
            body.extend(part(b"COMM", &common, false));
            let mut sound = vec![0, 0, 0, 1, 0, 0, 0, 0, 42];
            sound.extend(if compressed { [0, 64] } else { [64, 0] });
            body.extend(part(b"SSND", &sound, false));
            let file = part(b"FORM", &body, false);
            let a = decode(&file, &l()).unwrap();
            assert_eq!(a.format.rate, 44100.0);
            assert_eq!(a.interleaved, [0.5])
        }
        assert_eq!(extended([255; 10]), Err(Error::Rate))
    }
    #[test]
    fn malformed_and_bounded() {
        let x = wave(&fmt(1, 8), &[1, 2, 3]);
        for i in 0..x.len() {
            assert!(decode(&x[..i], &l()).is_err())
        }
        assert_eq!(
            decode(&x, &Limits { frames: 1, ..l() }).unwrap_err(),
            Error::Limit
        );
        assert_eq!(
            decode(
                &x,
                &Limits {
                    stop: &|| true,
                    ..l()
                }
            )
            .unwrap_err(),
            Error::Cancelled
        );
        assert_eq!(
            decode(&wave(&fmt(8, 8), &[1]), &l()).unwrap_err(),
            Error::Unsupported
        );
        assert_eq!(
            decode(&wave(&fmt(1, 16), &[1]), &l()).unwrap_err(),
            Error::Size
        );
        assert_eq!(
            decode(&part(b"RIFF", b"WAVE", true), &l()).unwrap_err(),
            Error::Missing
        )
    }
}
