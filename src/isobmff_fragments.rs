//! Movie fragments, media segment boundaries, protection records and item metadata.
#![allow(dead_code)]
use crate::isobmff::*;
use std::{collections::BTreeMap, ops::Range};
fn deeper(a: Atom<'_>) -> Result<usize> {
    a.depth.checked_add(1).ok_or(Error::Depth)
}
fn plus(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b).ok_or(Error::Overflow)
}
fn id(r: &mut Reader<'_>, wide: bool) -> Result<u32> {
    let n = if wide { r.int()? } else { r.word()? as u32 };
    if n == 0 {
        return Err(Error::Reference);
    }
    Ok(n)
}
fn optional(r: &mut Reader<'_>, present: bool, d: u32) -> Result<u32> {
    if present {
        r.int()
    } else {
        Ok(d)
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Defaults {
    pub description: u32,
    pub duration: u32,
    pub size: u32,
    pub flags: u32,
}
#[derive(Default, Debug)]
pub struct Extends {
    pub duration: Option<u64>,
    pub tracks: BTreeMap<u32, Defaults>,
}
pub fn extends(mvex: Atom<'_>, b: &mut Budget<'_>) -> Result<Extends> {
    let mut out = Extends::default();
    for a in mvex.children(b)? {
        b.tick()?;
        match &a.kind {
            b"mehd" => {
                let (v, mut r) = a.fields(1)?;
                if out.duration.replace(r.wide(v)?).is_some() {
                    return Err(Error::Duplicate(a.kind));
                }
                r.end()?
            }
            b"trex" => {
                let (_, mut r) = a.fields(0)?;
                let track = id(&mut r, true)?;
                let d = Defaults {
                    description: id(&mut r, true)?,
                    duration: r.int()?,
                    size: r.int()?,
                    flags: r.int()?,
                };
                r.end()?;
                if out.tracks.insert(track, d).is_some() {
                    return Err(Error::Duplicate(a.kind));
                }
            }
            _ => (),
        }
    }
    Ok(out)
}
#[derive(Debug)]
pub struct Run {
    pub data_offset: Option<i32>,
    pub first_flags: Option<u32>,
    pub samples: Vec<(Sample, u32)>,
}
#[derive(Debug)]
pub struct FragmentTrack<'a> {
    pub track: u32,
    pub base: u64,
    pub defaults: Defaults,
    pub header_flags: u32,
    pub decode_time: Option<u64>,
    pub end_time: u64,
    pub runs: Vec<Run>,
    pub boxes: Vec<Atom<'a>>,
}
#[derive(Debug)]
pub struct Fragment<'a> {
    pub sequence: u32,
    pub tracks: Vec<FragmentTrack<'a>>,
    pub boxes: Vec<Atom<'a>>,
}
fn run(
    a: Atom<'_>,
    d: Defaults,
    base: u64,
    at: &mut u64,
    time: &mut u64,
    b: &mut Budget<'_>,
) -> Result<Run> {
    let mut r = a.body;
    let (v, f) = r.full(1)?;
    if f & !0xf05 != 0 || f & 0x404 == 0x404 {
        return Err(Error::Invalid(a.kind));
    }
    let n = r.count(b)?;
    let data_offset = if f & 1 != 0 {
        let diff = r.int()? as i32;
        *at = base
            .checked_add_signed(diff as i64)
            .ok_or(Error::Overflow)?;
        Some(diff)
    } else {
        None
    };
    let first_flags = if f & 4 != 0 {
        if n == 0 {
            return Err(Error::Count);
        }
        Some(r.int()?)
    } else {
        None
    };
    let mut samples = vec![];
    for i in 0..n {
        let duration = optional(&mut r, f & 256 != 0, d.duration)?;
        let size = optional(&mut r, f & 512 != 0, d.size)?;
        let flags = optional(
            &mut r,
            f & 1024 != 0,
            if i == 0 {
                first_flags.unwrap_or(d.flags)
            } else {
                d.flags
            },
        )?;
        let c = optional(&mut r, f & 2048 != 0, 0)?;
        let composition = if v == 1 { c as i32 as i64 } else { c as i64 };
        let s = Sample {
            offset: *at,
            size,
            dts: *time,
            duration,
            composition,
            sync: flags & 0x10000 == 0,
            description: d.description,
        };
        *at = plus(*at, u64::from(size))?;
        *time = plus(*time, u64::from(duration))?;
        b.add(&mut samples, (s, flags))?
    }
    r.end()?;
    Ok(Run {
        data_offset,
        first_flags,
        samples,
    })
}
pub fn fragment<'a>(
    moof: Atom<'a>,
    defaults: &Extends,
    previous: &BTreeMap<u32, u64>,
    mse: bool,
    b: &mut Budget<'_>,
) -> Result<Fragment<'a>> {
    let boxes = moof.children(b)?;
    let (_, mut mf) = need(&boxes, b"mfhd", b)?.fields(0)?;
    let sequence = mf.int()?;
    mf.end()?;
    let mut tracks = vec![];
    let mut next = moof.start as u64;
    let mut ends = BTreeMap::new();
    for &a in &boxes {
        b.tick()?;
        if a.kind != *b"traf" {
            continue;
        }
        let nodes = a.children(b)?;
        let mut h = need(&nodes, b"tfhd", b)?.body;
        let (_, f) = h.full(0)?;
        if f & !0x3003b != 0 {
            return Err(Error::Invalid(*b"tfhd"));
        }
        let track = id(&mut h, true)?;
        let mut d = *defaults.tracks.get(&track).ok_or(Error::Reference)?;
        let base = if f & 1 != 0 {
            h.num(8)?
        } else if f & 0x20000 != 0 {
            moof.start as u64
        } else {
            next
        };
        d.description = optional(&mut h, f & 2 != 0, d.description)?;
        if d.description == 0 {
            return Err(Error::Reference);
        }
        d.duration = optional(&mut h, f & 8 != 0, d.duration)?;
        d.size = optional(&mut h, f & 16 != 0, d.size)?;
        d.flags = optional(&mut h, f & 32 != 0, d.flags)?;
        h.end()?;
        let decode_time = match select(&nodes, b"tfdt", b)? {
            Some(dt) => {
                let (v, mut r) = dt.fields(1)?;
                let time = r.wide(v)?;
                r.end()?;
                Some(time)
            }
            None => None,
        };
        let mut time = decode_time
            .or_else(|| ends.get(&track).copied())
            .or_else(|| previous.get(&track).copied())
            .unwrap_or(0);
        let mut runs = vec![];
        let mut at = base;
        for &child in &nodes {
            b.tick()?;
            if child.kind == *b"trun" {
                if f & 0x10000 != 0 {
                    return Err(Error::Invalid(*b"tfhd"));
                }
                let data = run(child, d, base, &mut at, &mut time, b)?;
                b.add(&mut runs, data)?
            }
        }
        if mse
            && (decode_time.is_none()
                || f & 1 != 0
                || runs.first().is_none_or(|r| r.data_offset.is_none()))
        {
            return Err(Error::Invalid(a.kind));
        }
        next = at;
        ends.insert(track, time);
        b.add(
            &mut tracks,
            FragmentTrack {
                track,
                base,
                defaults: d,
                header_flags: f,
                decode_time,
                end_time: time,
                runs,
                boxes: nodes,
            },
        )?
    }
    if mse {
        if tracks.is_empty() {
            return Err(Error::Missing(*b"traf"));
        }
        if tracks.len() > 1 {
            for t in &tracks {
                b.tick()?;
                if t.header_flags & 0x20000 == 0 {
                    return Err(Error::Invalid(*b"tfhd"));
                }
            }
        }
    }
    Ok(Fragment {
        sequence,
        tracks,
        boxes,
    })
}
#[derive(Debug)]
pub struct Reference {
    pub index: bool,
    pub start: u64,
    pub size: u32,
    pub time: u64,
    pub duration: u32,
    pub starts_with_sap: bool,
    pub sap_type: u8,
    pub sap_delta: u32,
}
#[derive(Debug)]
pub struct Index {
    pub id: u32,
    pub scale: u32,
    pub earliest: u64,
    pub first_offset: u64,
    pub entries: Vec<Reference>,
}
pub fn index(a: Atom<'_>, b: &mut Budget<'_>) -> Result<Index> {
    let (v, mut r) = a.fields(1)?;
    let id = r.int()?;
    let scale = r.int()?;
    if scale == 0 {
        return Err(Error::Invalid(a.kind));
    }
    let earliest = r.wide(v)?;
    let first_offset = r.wide(v)?;
    let mut at = plus(plus(a.start as u64, a.size as u64)?, first_offset)?;
    let mut t = earliest;
    r.skip(2)?;
    let mut entries = vec![];
    for _ in 0..b.limit(r.word()? as usize)? {
        let raw = r.int()?;
        let size = raw & 0x7fffffff;
        let duration = r.int()?;
        let sap = r.int()?;
        b.add(
            &mut entries,
            Reference {
                index: raw >> 31 != 0,
                start: at,
                size,
                time: t,
                duration,
                starts_with_sap: sap >> 31 != 0,
                sap_type: ((sap >> 28) & 7) as u8,
                sap_delta: sap & 0xfffffff,
            },
        )?;
        at = plus(at, size as u64)?;
        t = plus(t, duration as u64)?
    }
    r.end()?;
    Ok(Index {
        id,
        scale,
        earliest,
        first_offset,
        entries,
    })
}
pub fn initialization(file: &File<'_>, b: &mut Budget<'_>) -> Result<(Range<usize>, Extends)> {
    let f = need(&file.atoms, b"ftyp", b)?;
    let m = need(&file.atoms, b"moov", b)?;
    if f.start >= m.start {
        return Err(Error::Invalid(m.kind));
    }
    for a in &file.atoms {
        b.tick()?;
        if a.start < m.start && matches!(&a.kind, b"mdat" | b"moof" | b"styp") {
            return Err(Error::Invalid(a.kind));
        }
    }
    let ex = extends(need(&m.children(b)?, b"mvex", b)?, b)?;
    for t in &file.movie.as_ref().ok_or(Error::Missing(*b"moov"))?.tracks {
        b.tick()?;
        if !t.samples.is_empty() || !ex.tracks.contains_key(&t.id) {
            return Err(Error::Invalid(*b"trak"));
        }
    }
    Ok((
        f.start..m.start.checked_add(m.size).ok_or(Error::Overflow)?,
        ex,
    ))
}
pub struct Segment<'a> {
    pub range: Range<usize>,
    pub brands: Option<Brands>,
    pub fragment: Fragment<'a>,
    pub payloads: Vec<Range<u64>>,
}
pub fn segments<'a>(
    atoms: &[Atom<'a>],
    d: &Extends,
    b: &mut Budget<'_>,
) -> Result<Vec<Segment<'a>>> {
    let mut out = vec![];
    let mut i = 0;
    while let Some(&first) = atoms.get(i) {
        b.tick()?;
        i += 1;
        let (brand, m) = match &first.kind {
            b"styp" => {
                let brand = brands(first.body, b)?;
                let m = *atoms.get(i).ok_or(Error::Missing(*b"moof"))?;
                if m.kind != *b"moof" {
                    return Err(Error::Missing(*b"moof"));
                }
                i += 1;
                (Some(brand), m)
            }
            b"moof" => (None, first),
            b"mdat" => return Err(Error::Invalid(first.kind)),
            _ => continue,
        };
        let frag = fragment(m, d, &BTreeMap::new(), true, b)?;
        let mut payloads = vec![];
        let mut end = 0;
        while let Some(a) = atoms.get(i) {
            b.tick()?;
            if a.kind != *b"mdat" {
                break;
            }
            end = a.start.checked_add(a.size).ok_or(Error::Overflow)?;
            b.add(&mut payloads, a.body.position() as u64..end as u64)?;
            i += 1
        }
        if payloads.is_empty() {
            return Err(Error::Missing(*b"mdat"));
        }
        for t in &frag.tracks {
            b.tick()?;
            for r in &t.runs {
                b.tick()?;
                for (s, _) in &r.samples {
                    b.tick()?;
                    let finish = plus(s.offset, s.size as u64)?;
                    let j = payloads.partition_point(|p| p.end <= s.offset);
                    if payloads
                        .get(j)
                        .is_none_or(|p| p.start > s.offset || finish > p.end)
                    {
                        return Err(Error::Reference);
                    }
                }
            }
        }
        b.add(
            &mut out,
            Segment {
                range: first.start..end,
                brands: brand,
                fragment: frag,
                payloads,
            },
        )?
    }
    Ok(out)
}
#[derive(Debug)]
pub struct ProtectedSample<'a> {
    pub iv: &'a [u8],
    pub parts: Vec<(u16, u32)>,
}
#[derive(Debug)]
pub enum Protection<'a> {
    System {
        system: &'a [u8],
        keys: Vec<&'a [u8]>,
        data: &'a [u8],
    },
    Track {
        pattern: u8,
        protected: bool,
        iv_size: u8,
        key: &'a [u8],
        constant: &'a [u8],
    },
    Samples(Vec<ProtectedSample<'a>>),
    Sizes {
        kind: Option<(Four, u32)>,
        sizes: Vec<u8>,
    },
    Offsets {
        kind: Option<(Four, u32)>,
        offsets: Vec<u64>,
    },
    Original(Four),
    Scheme(Four, u32, &'a [u8]),
}
pub fn protection<'a>(a: Atom<'a>, iv_size: u8, b: &mut Budget<'_>) -> Result<Protection<'a>> {
    let mut r = a.body;
    b.tick()?;
    let record = match &a.kind {
        b"pssh" => {
            let v = r.version(1)?;
            let system = r.take(16)?;
            let mut keys = vec![];
            if v == 1 {
                for _ in 0..r.count(b)? {
                    b.add(&mut keys, r.take(16)?)?
                }
            }
            let n = r.int()? as usize;
            Protection::System {
                system,
                keys,
                data: r.take(n)?,
            }
        }
        b"tenc" => {
            let v = r.version(1)?;
            r.skip(1)?;
            let pattern = r.byte()?;
            let flag = r.byte()?;
            let size = r.byte()?;
            let key = r.take(16)?;
            if (v == 0 && pattern != 0)
                || flag > 1
                || !matches!(size, 0 | 8 | 16)
                || flag == 0 && size != 0
            {
                return Err(Error::Invalid(a.kind));
            }
            let constant = if flag == 1 && size == 0 {
                let n = r.byte()?;
                if !matches!(n, 8 | 16) {
                    return Err(Error::Size);
                }
                r.take(n as usize)?
            } else {
                &[]
            };
            Protection::Track {
                pattern,
                protected: flag == 1,
                iv_size: size,
                key,
                constant,
            }
        }
        b"senc" => {
            let (_, f) = r.full(0)?;
            if f & !2 != 0 || !matches!(iv_size, 0 | 8 | 16) {
                return Err(Error::Invalid(a.kind));
            }
            let mut samples = vec![];
            for _ in 0..r.count(b)? {
                let iv = r.take(iv_size as usize)?;
                let mut parts = vec![];
                if f & 2 != 0 {
                    for _ in 0..b.limit(r.word()? as usize)? {
                        b.add(&mut parts, (r.word()?, r.int()?))?
                    }
                }
                b.add(&mut samples, ProtectedSample { iv, parts })?
            }
            Protection::Samples(samples)
        }
        b"saiz" | b"saio" => {
            let offsets = a.kind == *b"saio";
            let (v, f) = r.full(u8::from(offsets))?;
            if f > 1 {
                return Err(Error::Version);
            }
            let kind = if f == 1 {
                Some((r.four()?, r.int()?))
            } else {
                None
            };
            if offsets {
                let mut offsets = vec![];
                for _ in 0..r.count(b)? {
                    b.add(&mut offsets, r.wide(v)?)?
                }
                Protection::Offsets { kind, offsets }
            } else {
                let fixed = r.byte()?;
                let mut sizes = vec![];
                for _ in 0..r.count(b)? {
                    b.add(&mut sizes, if fixed == 0 { r.byte()? } else { fixed })?
                }
                Protection::Sizes { kind, sizes }
            }
        }
        b"frma" => Protection::Original(r.four()?),
        b"schm" => {
            let (_, f) = r.full(0)?;
            if f > 1 {
                return Err(Error::Version);
            }
            let kind = r.four()?;
            let v = r.int()?;
            let uri = if f == 1 { string(&mut r, b)? } else { &[] };
            Protection::Scheme(kind, v, uri)
        }
        _ => return Err(Error::Invalid(a.kind)),
    };
    r.end()?;
    Ok(record)
}
fn string<'a>(r: &mut Reader<'a>, b: &mut Budget<'_>) -> Result<&'a [u8]> {
    for (i, &x) in r.bytes().iter().enumerate() {
        b.tick()?;
        if x == 0 {
            let s = r.take(i)?;
            r.skip(1)?;
            return Ok(s);
        }
    }
    Err(Error::Short)
}
#[derive(Debug)]
pub struct Item<'a> {
    pub kind: Four,
    pub hidden: bool,
    pub protection: u16,
    pub name: &'a [u8],
    pub extra: &'a [u8],
}
#[derive(Debug)]
pub struct Location {
    pub method: u16,
    pub source: u16,
    pub base: u64,
    pub extents: Vec<Extent>,
}
#[derive(Debug)]
pub struct Extent {
    pub index: u64,
    pub offset: u64,
    pub length: u64,
}
#[derive(Debug)]
pub struct Association {
    pub essential: bool,
    pub index: usize,
}
#[derive(Debug, Default)]
pub struct Meta<'a> {
    pub handler: Option<Four>,
    pub primary: Option<u32>,
    pub items: BTreeMap<u32, Item<'a>>,
    pub locations: BTreeMap<u32, Location>,
    pub properties: Vec<Atom<'a>>,
    pub associations: BTreeMap<u32, Vec<Association>>,
    pub references: BTreeMap<(u32, Four), Vec<u32>>,
    pub data: Option<Reader<'a>>,
}
fn locations(a: Atom<'_>, out: &mut Meta<'_>, b: &mut Budget<'_>) -> Result<()> {
    let (v, mut r) = a.fields(2)?;
    let x = r.byte()?;
    let y = r.byte()?;
    let (off, len, base, index) = (
        (x >> 4) as usize,
        (x & 15) as usize,
        (y >> 4) as usize,
        (y & 15) as usize,
    );
    if ![off, len, base, index]
        .iter()
        .all(|n| matches!(n, 0 | 4 | 8))
        || v == 0 && index != 0
    {
        return Err(Error::Size);
    }
    let n = if v < 2 {
        b.limit(r.word()? as usize)?
    } else {
        r.count(b)?
    };
    for _ in 0..n {
        b.tick()?;
        let item = id(&mut r, v == 2)?;
        let method = if v == 0 { 0 } else { r.word()? };
        if method > 2 {
            return Err(Error::Invalid(a.kind));
        }
        let source = r.word()?;
        let base = r.num(base)?;
        let mut extents = vec![];
        for _ in 0..b.limit(r.word()? as usize)? {
            let index = r.num(index)?;
            let offset = r.num(off)?;
            let length = r.num(len)?;
            plus(plus(base, offset)?, length)?;
            b.add(
                &mut extents,
                Extent {
                    index,
                    offset,
                    length,
                },
            )?
        }
        if out
            .locations
            .insert(
                item,
                Location {
                    method,
                    source,
                    base,
                    extents,
                },
            )
            .is_some()
        {
            return Err(Error::Reference);
        }
    }
    r.end()
}
fn properties<'a>(a: Atom<'a>, out: &mut Meta<'a>, b: &mut Budget<'_>) -> Result<()> {
    let parts = a.children(b)?;
    out.properties = need(&parts, b"ipco", b)?.children(b)?;
    for p in parts {
        b.tick()?;
        if p.kind != *b"ipma" {
            continue;
        }
        let mut r = p.body;
        let (v, f) = r.full(1)?;
        if f > 1 {
            return Err(Error::Version);
        }
        let mut last = 0;
        for _ in 0..r.count(b)? {
            b.tick()?;
            let item = id(&mut r, v == 1)?;
            if item <= last {
                return Err(Error::Reference);
            }
            last = item;
            let list = out.associations.entry(item).or_default();
            if !list.is_empty() {
                return Err(Error::Duplicate(p.kind));
            }
            for _ in 0..b.limit(r.byte()? as usize)? {
                let (n, mask) = if f == 0 {
                    (r.byte()? as usize, 128)
                } else {
                    (r.word()? as usize, 32768)
                };
                let essential = n & mask != 0;
                let index = n & (mask - 1);
                if index > out.properties.len() || index == 0 && essential {
                    return Err(Error::Reference);
                }
                b.add(list, Association { essential, index })?
            }
        }
        r.end()?
    }
    Ok(())
}
pub fn meta<'a>(a: Atom<'a>, b: &mut Budget<'_>) -> Result<Meta<'a>> {
    let (_, r) = a.fields(0)?;
    let children = r.children(deeper(a)?, b)?;
    let mut out = Meta::default();
    if let Some(h) = select(&children, b"hdlr", b)? {
        let (_, mut r) = h.fields(0)?;
        r.skip(4)?;
        out.handler = Some(r.four()?)
    }
    out.data = select(&children, b"idat", b)?.map(|a| a.body);
    if let Some(p) = select(&children, b"pitm", b)? {
        let (v, mut r) = p.fields(1)?;
        out.primary = Some(id(&mut r, v == 1)?);
        r.end()?
    }
    if let Some(info) = select(&children, b"iinf", b)? {
        let (v, mut r) = info.fields(1)?;
        let n = if v == 0 {
            b.limit(r.word()? as usize)?
        } else {
            r.count(b)?
        };
        let entries = r.children(deeper(info)?, b)?;
        if n != entries.len() {
            return Err(Error::Count);
        }
        for e in entries {
            b.tick()?;
            if e.kind != *b"infe" {
                return Err(Error::Invalid(e.kind));
            }
            let mut r = e.body;
            let (v, flags) = r.full(3)?;
            let item = id(&mut r, v == 3)?;
            let protection = r.word()?;
            let kind = if v >= 2 { r.four()? } else { *b"mime" };
            let name = string(&mut r, b)?;
            let extra = r.bytes();
            if out
                .items
                .insert(
                    item,
                    Item {
                        kind,
                        hidden: flags & 1 != 0,
                        protection,
                        name,
                        extra,
                    },
                )
                .is_some()
            {
                return Err(Error::Reference);
            }
        }
    }
    if let Some(loc) = select(&children, b"iloc", b)? {
        locations(loc, &mut out, b)?
    }
    if let Some(p) = select(&children, b"iprp", b)? {
        properties(p, &mut out, b)?
    }
    if let Some(rels) = select(&children, b"iref", b)? {
        let (v, r) = rels.fields(1)?;
        for e in r.children(deeper(rels)?, b)? {
            b.tick()?;
            let mut r = e.body;
            let from = id(&mut r, v == 1)?;
            let targets = out.references.entry((from, e.kind)).or_default();
            for _ in 0..b.limit(r.word()? as usize)? {
                b.add(targets, id(&mut r, v == 1)?)?
            }
            r.end()?
        }
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            bytes: 4000,
            depth: 8,
            count: 100,
            work: 5000,
            stop: &|| false,
        }
    }
    fn u(x: &[u32]) -> Vec<u8> {
        x.iter().flat_map(|i| i.to_be_bytes()).collect()
    }
    fn bx(k: &Four, data: &[u8]) -> Vec<u8> {
        [u(&[8 + data.len() as u32]), k.to_vec(), data.to_vec()].concat()
    }
    fn atom(data: &[u8]) -> Atom<'_> {
        Reader::new(data).children(0, &mut b()).unwrap()[0]
    }
    fn defaults() -> Extends {
        let raw = bx(
            b"mvex",
            &[
                bx(b"mehd", &u(&[0, 40])),
                bx(b"trex", &u(&[0, 1, 2, 8, 3, 65536])),
            ]
            .concat(),
        );
        extends(atom(&raw), &mut b()).unwrap()
    }
    fn moof(offset: u32, tfdt: bool) -> Vec<u8> {
        let head = bx(b"tfhd", &u(&[0x20008, 1, 10]));
        let dt = if tfdt {
            bx(b"tfdt", &u(&[1 << 24, 1, 2]))
        } else {
            vec![]
        };
        let first = bx(b"trun", &u(&[0x01000805, 2, offset, 0, u32::MAX, 1]));
        let last = bx(b"trun", &u(&[0x700, 1, 20, 1, 4]));
        bx(
            b"moof",
            &[
                bx(b"mfhd", &u(&[0, 8])),
                bx(b"traf", &[head, dt, first, last].concat()),
            ]
            .concat(),
        )
    }
    #[test]
    fn inherited_and_explicit_fields() {
        let n = moof(0, true).len() as u32 + 8;
        let bytes = [moof(n, true), bx(b"mdat", &[0; 7])].concat();
        let atoms = Reader::new(&bytes).children(0, &mut b()).unwrap();
        let result = segments(&atoms, &defaults(), &mut b()).unwrap();
        let t = &result[0].fragment.tracks[0];
        let s = &t.runs[0].samples;
        assert!(s[0].0.sync && !s[1].0.sync);
        assert_eq!((s[0].0.composition, s[1].0.offset), (-1, n as u64 + 3));
        assert_eq!(t.runs[1].samples[0].0.offset, n as u64 + 6);
        assert_eq!(t.end_time, (1 << 32) + 42);
        assert_eq!(result[0].range, 0..bytes.len())
    }
    #[test]
    fn reject_missing_decode_time_and_outside_data() {
        let d = defaults();
        let raw = moof(0, false);
        assert!(fragment(atom(&raw), &d, &BTreeMap::new(), false, &mut b()).is_ok());
        assert!(fragment(atom(&raw), &d, &BTreeMap::new(), true, &mut b()).is_err());
        let raw = [moof(0, true), bx(b"mdat", &[0; 7])].concat();
        assert!(matches!(
            segments(
                &Reader::new(&raw).children(0, &mut b()).unwrap(),
                &d,
                &mut b()
            ),
            Err(Error::Reference)
        ))
    }
    #[test]
    fn run_errors_and_signed_base() {
        for (flags, offset) in [(0x405, 0), (1, u32::MAX), (2, 0)] {
            let data = bx(b"trun", &u(&[flags, 1, offset]));
            assert!(run(
                atom(&data),
                Defaults::default(),
                0,
                &mut 0,
                &mut 0,
                &mut b()
            )
            .is_err())
        }
        let raw = bx(b"trun", &u(&[1, 1, u32::MAX]));
        assert_eq!(
            run(
                atom(&raw),
                Defaults::default(),
                20,
                &mut 0,
                &mut 0,
                &mut b()
            )
            .unwrap()
            .samples[0]
                .0
                .offset,
            19
        );
        assert!(matches!(
            run(
                atom(&raw),
                Defaults::default(),
                20,
                &mut 0,
                &mut 0,
                &mut Budget {
                    stop: &|| true,
                    ..b()
                }
            ),
            Err(Error::Cancelled)
        ))
    }
    #[test]
    fn index_ranges() {
        let raw = bx(b"sidx", &u(&[0, 8, 100, 20, 4, 1, 64, 10, 0x90000000]));
        let s = index(atom(&raw), &mut b()).unwrap();
        assert_eq!(
            (s.entries[0].start, s.entries[0].sap_type),
            (raw.len() as u64 + 4, 1)
        )
    }
    #[test]
    fn item_properties_and_ranges() {
        let infe = bx(
            b"infe",
            &[u(&[2 << 24, 1 << 16]), b"av01a\0".to_vec()].concat(),
        );
        let info = bx(b"iinf", &[u(&[0]), vec![0, 1], infe].concat());
        let loc = bx(
            b"iloc",
            &[u(&[0, 0x44000001, 0x10000]), vec![0, 1], u(&[128, 64])].concat(),
        );
        let props = bx(
            b"iprp",
            &[
                bx(b"ipco", &bx(b"ispe", &u(&[0, 2, 4]))),
                bx(b"ipma", &u(&[0, 1, 0x10181])),
            ]
            .concat(),
        );
        let raw = bx(
            b"meta",
            &[
                u(&[0]),
                info,
                loc,
                props,
                bx(b"pitm", &[0, 0, 0, 0, 0, 1]),
                bx(
                    b"iref",
                    &[u(&[0]), bx(b"dimg", &[0, 1, 0, 1, 0, 2])].concat(),
                ),
            ]
            .concat(),
        );
        let m = meta(atom(&raw), &mut b()).unwrap();
        assert_eq!(m.primary, Some(1));
        assert_eq!(m.items[&1].kind, *b"av01");
        assert_eq!(m.locations[&1].extents[0].offset, 128);
        assert!(m.associations[&1][0].essential);
        assert_eq!(m.references[&(1, *b"dimg")], [2])
    }
    #[test]
    fn protection_is_only_metadata() {
        let data = bx(
            b"pssh",
            &[
                u(&[1 << 24]),
                vec![1; 16],
                u(&[1]),
                vec![2; 16],
                u(&[1]),
                vec![3],
            ]
            .concat(),
        );
        assert!(
            matches!(protection(atom(&data),8,&mut b()),Ok(Protection::System{keys,data,..})if keys.len()==1&&data==[3])
        );
        let raw = bx(
            b"senc",
            &[u(&[2, 1]), vec![8; 8], vec![0, 1, 0, 5], u(&[20])].concat(),
        );
        assert!(
            matches!(protection(atom(&raw),8,&mut b()),Ok(Protection::Samples(samples))if samples[0].parts==[(5,20)])
        );
        assert!(protection(atom(&raw), 16, &mut b()).is_err())
    }
}
