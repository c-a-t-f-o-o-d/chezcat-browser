//! Bounded ICC v2 and v4 profile reader. Shared payloads are parsed only once.
#![allow(dead_code)]
use std::collections::{BTreeMap, BTreeSet};
pub type Sig = [u8; 4];
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Error {
    Size,
    Header,
    Offset,
    Overlap,
    Duplicate,
    Type,
    Curve,
    Grid,
    Text,
    Limit,
    Cancelled,
    Unsupported,
    Singular,
    Range,
}
pub type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub bytes: usize,
    pub tags: usize,
    pub values: usize,
    pub work: usize,
    pub stop: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    pub fn step(&mut self) -> Result<()> {
        if (self.stop)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(1).ok_or(Error::Limit)?;
        Ok(())
    }
    pub fn charge(&mut self, n: usize) -> Result<()> {
        self.step()?;
        self.values = self.values.checked_sub(n).ok_or(Error::Limit)?;
        Ok(())
    }
}
struct Read<'a>(&'a [u8]);
impl<'a> Read<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (x, r) = self.0.split_at_checked(n).ok_or(Error::Size)?;
        self.0 = r;
        Ok(x)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| Error::Size)
    }
    fn byte(&mut self) -> Result<usize> {
        Ok(usize::from(self.take(1)?[0]))
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.array()?))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.array()?))
    }
    fn fixed(&mut self) -> Result<f64> {
        Ok(self.u32()? as i32 as f64 / 65536.)
    }
    fn xyz(&mut self) -> Result<[f64; 3]> {
        Ok([self.fixed()?, self.fixed()?, self.fixed()?])
    }
    fn zero(&mut self, n: usize) -> Result<()> {
        if self.take(n)?.iter().any(|&x| x != 0) {
            Err(Error::Type)
        } else {
            Ok(())
        }
    }
    fn end(&self) -> Result<()> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Error::Size)
        }
    }
    fn padding(&mut self) -> Result<()> {
        if self.0.len() > 3 {
            return Err(Error::Size);
        }
        self.zero(self.0.len())
    }
    fn signature(&mut self) -> Result<Sig> {
        let s = self.array()?;
        self.zero(4)?;
        Ok(s)
    }
    fn date(&mut self) -> Result<[u16; 6]> {
        let mut v = [0; 6];
        for n in &mut v {
            *n = self.u16()?
        }
        let [y, m, d, h, i, s] = v;
        let days = match m {
            4 | 6 | 9 | 11 => 30,
            2 => 28 + u16::from(y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)),
            1..=12 => 31,
            _ => 0,
        };
        if d == 0 || d > days || h > 23 || i > 59 || s > 59 {
            return Err(Error::Header);
        }
        Ok(v)
    }
}
fn end(start: usize, n: usize) -> Result<usize> {
    start.checked_add(n).ok_or(Error::Offset)
}
fn product(a: usize, c: usize) -> Result<usize> {
    a.checked_mul(c).ok_or(Error::Size)
}
fn align(n: usize) -> Result<usize> {
    Ok(end(n, 3)? & !3)
}
#[derive(Debug)]
pub struct Header {
    pub size: usize,
    pub cmm: Sig,
    pub version: u32,
    pub class: Sig,
    pub space: Sig,
    pub pcs: Sig,
    pub created: [u16; 6],
    pub platform: Sig,
    pub flags: u32,
    pub manufacturer: Sig,
    pub model: Sig,
    pub attributes: u64,
    pub intent: u32,
    pub illuminant: [f64; 3],
    pub creator: Sig,
    pub id: [u8; 16],
}
#[derive(Debug, Clone)]
pub enum Curve {
    Identity,
    Gamma(f64),
    Samples(Vec<f64>),
    Parametric(u16, [f64; 7]),
}
#[derive(Debug)]
pub struct Grid {
    pub axes: Vec<usize>,
    pub outputs: usize,
    pub data: Vec<f64>,
}
#[derive(Debug)]
pub struct Lut {
    pub kind: Sig,
    pub inputs: usize,
    pub outputs: usize,
    pub a: Vec<Curve>,
    pub grid: Option<Grid>,
    pub middle: Vec<Curve>,
    pub matrix: Option<[[f64; 3]; 3]>,
    pub offset: [f64; 3],
    pub b: Vec<Curve>,
}
#[derive(Debug)]
pub enum Tag<'a> {
    Xyz(Vec<[f64; 3]>),
    Curve(Curve),
    Fixed(Vec<f64>),
    Lut(Box<Lut>),
    Localized(Vec<(Sig, String)>),
    Text(String),
    Measurement {
        observer: u32,
        backing: [f64; 3],
        geometry: u32,
        flare: f64,
        illuminant: u32,
    },
    Cicp(Sig),
    Chromaticity(u16, Vec<[f64; 2]>),
    Viewing([f64; 3], [f64; 3], u32),
    Date([u16; 6]),
    Signature(Sig),
    Raw(Sig, &'a [u8]),
}
#[derive(Debug)]
pub struct Profile<'a> {
    pub header: Header,
    entries: BTreeMap<Sig, usize>,
    payloads: BTreeMap<usize, Tag<'a>>,
}
impl<'a> Profile<'a> {
    pub fn tag(&self, s: &Sig) -> Option<&Tag<'a>> {
        self.payloads.get(self.entries.get(s)?)
    }
    pub fn tags(&self) -> impl Iterator<Item = &Sig> {
        self.entries.keys()
    }
}
fn samples(r: &mut Read<'_>, n: usize, size: usize, b: &mut Budget<'_>) -> Result<Vec<f64>> {
    if product(n, size)? > r.0.len() {
        return Err(Error::Size);
    }
    b.charge(n)?;
    let mut out = vec![];
    out.try_reserve_exact(n).map_err(|_| Error::Limit)?;
    for _ in 0..n {
        b.step()?;
        out.push(match size {
            1 => r.byte()? as f64 / 255.,
            2 => r.u16()? as f64 / 65535.,
            _ => return Err(Error::Grid),
        })
    }
    Ok(out)
}
fn curve(ty: &Sig, r: &mut Read<'_>, b: &mut Budget<'_>) -> Result<Curve> {
    match ty {
        b"curv" => match r.u32()? as usize {
            0 => Ok(Curve::Identity),
            1 => {
                let g = r.u16()?;
                if g == 0 {
                    return Err(Error::Curve);
                }
                Ok(Curve::Gamma(g as f64 / 256.))
            }
            n => Ok(Curve::Samples(samples(r, n, 2, b)?)),
        },
        b"para" => {
            let k = r.u16()?;
            r.zero(2)?;
            let n = *[1, 3, 4, 5, 7].get(k as usize).ok_or(Error::Curve)?;
            let mut p = [0.; 7];
            for x in &mut p[..n] {
                *x = r.fixed()?
            }
            if p[0] <= 0. || matches!(k, 1 | 2) && p[1] == 0. {
                return Err(Error::Curve);
            }
            Ok(Curve::Parametric(k, p))
        }
        _ => Err(Error::Curve),
    }
}
fn grid(
    axes: Vec<usize>,
    outputs: usize,
    size: usize,
    r: &mut Read<'_>,
    b: &mut Budget<'_>,
) -> Result<Grid> {
    if axes.iter().any(|&n| n < 2) || !matches!(size, 1 | 2) {
        return Err(Error::Grid);
    }
    let n = axes.iter().try_fold(outputs, |a, &c| product(a, c))?;
    Ok(Grid {
        axes,
        outputs,
        data: samples(r, n, size, b)?,
    })
}
fn curves(raw: &[u8], n: usize, b: &mut Budget<'_>) -> Result<Vec<Curve>> {
    let mut r = Read(raw);
    let mut list = vec![];
    for i in 0..n {
        b.step()?;
        let ty = r.signature()?;
        list.push(curve(&ty, &mut r, b)?);
        let pos = raw.len() - r.0.len();
        if i + 1 < n {
            r.zero(align(pos)? - pos)?
        }
    }
    r.padding()?;
    Ok(list)
}
fn lookup(ty: Sig, raw: &[u8], r: &mut Read<'_>, b: &mut Budget<'_>) -> Result<Lut> {
    let inputs = r.byte()?;
    let outputs = r.byte()?;
    if !(1..=15).contains(&inputs) || !(1..=15).contains(&outputs) {
        return Err(Error::Grid);
    }
    let mut lut = Lut {
        kind: ty,
        inputs,
        outputs,
        a: vec![],
        grid: None,
        middle: vec![],
        matrix: None,
        offset: [0.; 3],
        b: vec![],
    };
    if matches!(&ty, b"mft1" | b"mft2") {
        let dim = r.byte()?;
        r.zero(1)?;
        lut.matrix = Some([r.xyz()?, r.xyz()?, r.xyz()?]);
        let (n, m, width) = if ty == *b"mft1" {
            (256, 256, 1)
        } else {
            (r.u16()? as usize, r.u16()? as usize, 2)
        };
        if !(2..=4096).contains(&n) || !(2..=4096).contains(&m) {
            return Err(Error::Grid);
        }
        for _ in 0..inputs {
            lut.a.push(Curve::Samples(samples(r, n, width, b)?))
        }
        lut.grid = Some(grid(vec![dim; inputs], outputs, width, r, b)?);
        for _ in 0..outputs {
            lut.b.push(Curve::Samples(samples(r, m, width, b)?))
        }
        r.end()?;
        return Ok(lut);
    }
    r.zero(2)?;
    let mut pos = [0usize; 5];
    let mut offsets = BTreeSet::new();
    for p in &mut pos {
        *p = r.u32()? as usize;
        if *p != 0 {
            if *p < 32 || *p % 4 != 0 || *p >= raw.len() {
                return Err(Error::Offset);
            }
            if !offsets.insert(*p) {
                return Err(Error::Overlap);
            }
        }
    }
    let [bc, matrix, mc, clut, ac] = pos;
    let (a, bn) = if ty == *b"mAB " {
        (inputs, outputs)
    } else {
        (outputs, inputs)
    };
    if bc == 0
        || (matrix == 0) != (mc == 0)
        || (ac == 0) != (clut == 0)
        || matrix != 0 && bn != 3
        || clut == 0 && inputs != outputs
    {
        return Err(Error::Grid);
    }
    let part = |p: usize| -> Result<&[u8]> {
        let last = offsets
            .range((p + 1)..)
            .next()
            .copied()
            .unwrap_or(raw.len());
        raw.get(p..last).ok_or(Error::Offset)
    };
    lut.b = curves(part(bc)?, bn, b)?;
    if matrix != 0 {
        let mut z = Read(part(matrix)?);
        lut.matrix = Some([z.xyz()?, z.xyz()?, z.xyz()?]);
        lut.offset = z.xyz()?;
        z.end()?;
        lut.middle = curves(part(mc)?, bn, b)?
    }
    if clut != 0 {
        let mut z = Read(part(clut)?);
        let mut axes = vec![];
        for _ in 0..inputs {
            axes.push(z.byte()?)
        }
        z.zero(16 - inputs)?;
        let width = z.byte()?;
        z.zero(3)?;
        lut.grid = Some(grid(axes, outputs, width, &mut z, b)?);
        z.padding()?;
        lut.a = curves(part(ac)?, a, b)?
    }
    r.take(r.0.len())?;
    Ok(lut)
}
fn utf16(data: &[u8], b: &mut Budget<'_>) -> Result<String> {
    if data.len() % 2 != 0 {
        return Err(Error::Text);
    }
    b.charge(data.len() / 2)?;
    let mut value = String::new();
    for ch in char::decode_utf16(
        data.chunks_exact(2)
            .map(|p| u16::from_be_bytes([p[0], p[1]])),
    ) {
        b.step()?;
        value.push(ch.map_err(|_| Error::Text)?)
    }
    Ok(value)
}
fn tag<'a>(raw: &'a [u8], b: &mut Budget<'_>) -> Result<Tag<'a>> {
    let mut r = Read(raw);
    let ty = r.signature()?;
    let value = match &ty {
        b"XYZ " => {
            let mut values = vec![];
            while !r.0.is_empty() {
                b.charge(3)?;
                values.push(r.xyz()?)
            }
            if values.is_empty() {
                return Err(Error::Size);
            }
            Tag::Xyz(values)
        }
        b"sf32" => {
            let mut values = vec![];
            while !r.0.is_empty() {
                b.charge(1)?;
                values.push(r.fixed()?)
            }
            Tag::Fixed(values)
        }
        b"curv" | b"para" => Tag::Curve(curve(&ty, &mut r, b)?),
        b"mft1" | b"mft2" | b"mAB " | b"mBA " => Tag::Lut(Box::new(lookup(ty, raw, &mut r, b)?)),
        b"mluc" => {
            let n = r.u32()? as usize;
            let record = r.u32()? as usize;
            let first = end(16, product(n, record)?)?;
            if first > raw.len() || record != 12 {
                return Err(Error::Offset);
            }
            b.charge(n)?;
            let mut names = vec![];
            let mut seen = BTreeSet::new();
            for _ in 0..n {
                b.step()?;
                let locale = r.array()?;
                let len = r.u32()? as usize;
                let offset = r.u32()? as usize;
                if offset < first || offset % 2 != 0 || !seen.insert(locale) {
                    return Err(Error::Offset);
                }
                let data = raw.get(offset..end(offset, len)?).ok_or(Error::Offset)?;
                names.push((locale, utf16(data, b)?))
            }
            return Ok(Tag::Localized(names));
        }
        b"text" | b"desc" => {
            let length = if ty == *b"desc" {
                r.u32()? as usize
            } else {
                r.0.len()
            };
            let ascii = r.take(length)?.strip_suffix(&[0]).ok_or(Error::Text)?;
            b.charge(length)?;
            if !ascii.is_ascii() {
                return Err(Error::Text);
            }
            if ty == *b"desc" {
                r.take(4)?;
                let n = product(r.u32()? as usize, 2)?;
                utf16(r.take(n)?, b)?;
                r.take(2)?;
                if r.byte()? > 67 {
                    return Err(Error::Text);
                }
                r.take(67)?;
            }
            Tag::Text(std::str::from_utf8(ascii).map_err(|_| Error::Text)?.into())
        }
        b"meas" => Tag::Measurement {
            observer: r.u32()?,
            backing: r.xyz()?,
            geometry: r.u32()?,
            flare: r.u32()? as f64 / 65536.,
            illuminant: r.u32()?,
        },
        b"cicp" => {
            let v: Sig = r.array()?;
            if v[3] > 1 {
                return Err(Error::Type);
            }
            Tag::Cicp(v)
        }
        b"chrm" => {
            let n = r.u16()?;
            let code = r.u16()?;
            let mut xy = vec![];
            for _ in 0..n {
                b.charge(2)?;
                xy.push([r.u32()? as f64 / 65536., r.u32()? as f64 / 65536.])
            }
            Tag::Chromaticity(code, xy)
        }
        b"view" => Tag::Viewing(r.xyz()?, r.xyz()?, r.u32()?),
        b"dtim" => Tag::Date(r.date()?),
        b"sig " => Tag::Signature(r.array()?),
        _ => return Ok(Tag::Raw(ty, r.0)),
    };
    r.end()?;
    Ok(value)
}
fn validate(name: &Sig, t: &Tag<'_>) -> Result<()> {
    let ok = match name {
        b"rXYZ" | b"gXYZ" | b"bXYZ" | b"wtpt" | b"bkpt" | b"lumi" => {
            matches!(t,Tag::Xyz(v)if v.len()==1)
        }
        b"rTRC" | b"gTRC" | b"bTRC" | b"kTRC" => matches!(t, Tag::Curve(_)),
        b"chad" => matches!(t,Tag::Fixed(v)if v.len()==9),
        b"A2B0" | b"A2B1" | b"A2B2" => matches!(t,Tag::Lut(v)if v.kind!=*b"mBA "),
        b"B2A0" | b"B2A1" | b"B2A2" => matches!(t,Tag::Lut(v)if v.kind!=*b"mAB "),
        b"cicp" => matches!(t, Tag::Cicp(_)),
        b"meas" => matches!(t, Tag::Measurement { .. }),
        _ => true,
    };
    if ok {
        Ok(())
    } else {
        Err(Error::Type)
    }
}
pub fn parse<'a>(data: &'a [u8], b: &mut Budget<'_>) -> Result<Profile<'a>> {
    b.step()?;
    if data.len() > b.bytes {
        return Err(Error::Limit);
    }
    let mut r = Read(data);
    let size = r.u32()? as usize;
    let cmm = r.array()?;
    let version = r.u32()?;
    let class = r.array()?;
    let space = r.array()?;
    let pcs = r.array()?;
    let created = r.date()?;
    if size != data.len()
        || !matches!(version >> 24, 2 | 4)
        || version & 65535 != 0
        || r.take(4)? != b"acsp"
        || !matches!(
            &class,
            b"scnr" | b"mntr" | b"spac" | b"prtr" | b"abst" | b"link" | b"nmcl"
        )
    {
        return Err(Error::Header);
    }
    let header = Header {
        size,
        cmm,
        version,
        class,
        space,
        pcs,
        created,
        platform: r.array()?,
        flags: r.u32()?,
        manufacturer: r.array()?,
        model: r.array()?,
        attributes: u64::from_be_bytes(r.array()?),
        intent: r.u32()?,
        illuminant: r.xyz()?,
        creator: r.array()?,
        id: r.array()?,
    };
    r.zero(28)?;
    if header.intent > 3 {
        return Err(Error::Header);
    }
    let n = r.u32()? as usize;
    if n > b.tags {
        return Err(Error::Limit);
    }
    let mut cursor = end(132, product(n, 12)?)?;
    if cursor > size {
        return Err(Error::Size);
    }
    let mut entries = BTreeMap::new();
    let mut spans = BTreeMap::new();
    for _ in 0..n {
        b.step()?;
        let sig = r.array()?;
        let start = r.u32()? as usize;
        let len = r.u32()? as usize;
        if start < cursor || start % 4 != 0 || len < 8 || end(start, len)? > size {
            return Err(Error::Offset);
        }
        if entries.insert(sig, start).is_some() {
            return Err(Error::Duplicate);
        }
        if spans.insert(start, len).is_some_and(|v| v != len) {
            return Err(Error::Overlap);
        }
    }
    let mut payloads = BTreeMap::new();
    for (start, len) in spans {
        b.step()?;
        if start < cursor {
            return Err(Error::Overlap);
        }
        if version >> 24 == 4 && start != cursor {
            return Err(Error::Offset);
        }
        let last = end(start, len)?;
        cursor = align(last)?;
        if version >> 24 == 4
            && data
                .get(last..cursor)
                .is_none_or(|s| s.iter().any(|&x| x != 0))
        {
            return Err(Error::Size);
        }
        payloads.insert(start, tag(&data[start..last], b)?);
    }
    if version >> 24 == 4 && cursor != size {
        return Err(Error::Size);
    }
    for (name, at) in &entries {
        b.step()?;
        validate(name, payloads.get(at).ok_or(Error::Offset)?)?
    }
    Ok(Profile {
        header,
        entries,
        payloads,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            bytes: 4096,
            tags: 32,
            values: 10000,
            work: 10000,
            stop: &|| false,
        }
    }
    fn u(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_be_bytes()).collect()
    }
    fn body(k: &Sig, v: &[u8]) -> Vec<u8> {
        [&k[..], &[0; 4], v].concat()
    }
    fn profile() -> Vec<u8> {
        let mut p = vec![0; 128];
        p[..4].copy_from_slice(&172u32.to_be_bytes());
        p[8] = 4;
        p[9] = 64;
        p[12..24].copy_from_slice(b"mntrRGB XYZ ");
        p[24..30].copy_from_slice(&[7, 232, 0, 2, 0, 29]);
        p[36..40].copy_from_slice(b"acsp");
        p.extend(u(&[2]));
        for name in [b"rTRC", b"gTRC"] {
            p.extend(name);
            p.extend(u(&[156, 14]))
        }
        p.extend(body(b"curv", &[0, 0, 0, 1, 2, 0]));
        p.extend([0; 2]);
        p
    }
    #[test]
    fn shared_payload_and_versions() {
        let mut p = profile();
        for major in [2, 4] {
            p[8] = major;
            let v = parse(&p, &mut b()).unwrap();
            assert_eq!(v.payloads.len(), 1);
            assert!(matches!(v.tag(b"gTRC"),Some(Tag::Curve(Curve::Gamma(x)))if *x==2.0))
        }
    }
    #[test]
    fn malformed_table() {
        let p = profile();
        for i in 0..p.len() {
            assert!(parse(&p[..i], &mut b()).is_err())
        }
        for (i, value, error) in [
            (144, b'r', Error::Duplicate),
            (151, 157, Error::Offset),
            (155, 12, Error::Overlap),
            (8, 5, Error::Header),
            (156, b'?', Error::Type),
        ] {
            let mut raw = p.clone();
            raw[i] = value;
            assert_eq!(parse(&raw, &mut b()).unwrap_err(), error)
        }
        let mut overlap = p.clone();
        overlap[151] = 160;
        overlap[155] = 12;
        assert_eq!(parse(&overlap, &mut b()).unwrap_err(), Error::Overlap);
        assert_eq!(
            parse(&p, &mut Budget { tags: 1, ..b() }).unwrap_err(),
            Error::Limit
        );
        assert_eq!(
            parse(
                &p,
                &mut Budget {
                    stop: &|| true,
                    ..b()
                }
            )
            .unwrap_err(),
            Error::Cancelled
        )
    }
    #[test]
    fn parametric_and_sampled() {
        for (k, n) in [1, 3, 4, 5, 7].into_iter().enumerate() {
            let mut raw = body(b"para", &u(&[(k as u32) << 16]));
            raw.extend(u(&vec![65536; n]));
            assert!(matches!(
                tag(&raw, &mut b()),
                Ok(Tag::Curve(Curve::Parametric(_, _)))
            ));
            raw.pop();
            assert!(tag(&raw, &mut b()).is_err())
        }
        assert!(
            matches!(tag(&body(b"curv",&u(&[2,65535])),&mut b()),Ok(Tag::Curve(Curve::Samples(v))) if v==[0.,1.])
        )
    }
    #[test]
    fn lut_variants_and_limits() {
        for ty in [b"mft1", b"mft2"] {
            let mut raw = body(ty, &[1, 1, 2, 0]);
            raw.extend([0; 36]);
            if ty == b"mft2" {
                raw.extend([0, 2, 0, 2]);
                raw.extend([0; 12])
            } else {
                raw.extend([0; 514])
            }
            assert!(matches!(tag(&raw, &mut b()), Ok(Tag::Lut(_))));
            raw[10] = 1;
            assert!(matches!(tag(&raw, &mut b()), Err(Error::Grid)))
        }
        for ty in [b"mAB ", b"mBA "] {
            let mut raw = body(ty, &u(&[0x03030000, 32, 0, 0, 0, 0]));
            for _ in 0..3 {
                raw.extend(body(b"curv", &[0; 4]))
            }
            assert!(matches!(tag(&raw,&mut b()),Ok(Tag::Lut(x)) if x.b.len()==3));
            raw[19] = 32;
            assert!(matches!(tag(&raw, &mut b()), Err(Error::Overlap)))
        }
    }
    #[test]
    fn localized_names_and_color_tags() {
        let mut raw = body(
            b"mluc",
            &u(&[1, 12, u32::from_be_bytes(*b"enUS"), 4, 28, 0x00410042]),
        );
        assert!(matches!(tag(&raw,&mut b()),Ok(Tag::Localized(v)) if v[0].1=="AB"));
        raw[28] = 0xd8;
        assert!(matches!(tag(&raw, &mut b()), Err(Error::Text)));
        assert!(matches!(
            tag(&body(b"meas", &[0; 28]), &mut b()),
            Ok(Tag::Measurement { .. })
        ));
        assert!(matches!(
            tag(&body(b"cicp", &[1, 13, 0, 1]), &mut b()),
            Ok(Tag::Cicp(_))
        ));
        assert!(matches!(tag(&body(b"sf32",&[0;36]),&mut b()),Ok(Tag::Fixed(v)) if v.len()==9))
    }
}
