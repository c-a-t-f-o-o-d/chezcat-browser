//! AVIF item and sequence descriptions. Byte ranges are relative to the input file.
#![allow(dead_code)]
use crate::{
    av1::{
        self,
        frame::{frame_header, Kind, State},
    },
    isobmff::*,
    isobmff_fragments::{self as fragments, Meta},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};
fn check(ok: bool, k: &Four) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::Invalid(*k))
    }
}
fn av<T>(b: &mut Budget<'_>, f: impl FnOnce(&mut av1::Limits<'_>) -> av1::Result<T>) -> Result<T> {
    let mut l = av1::Limits {
        count: b.count,
        work: b.work,
        bytes: b.bytes,
        stop: b.stop,
    };
    let v = f(&mut l);
    b.work = l.work;
    v.map_err(|e| match e {
        av1::Error::Limit => Error::Limit,
        av1::Error::Cancelled => Error::Cancelled,
        _ => Error::Invalid(*b"av01"),
    })
}
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Auxiliary {
    Alpha,
    Depth,
    Other,
}
#[derive(Debug)]
pub enum Colour<'a> {
    Icc(&'a [u8]),
    Nclx([u16; 3], bool),
}
#[derive(Debug, Default)]
pub struct Properties<'a> {
    pub size: [u32; 2],
    pub channels: &'a [u8],
    pub config: Option<av1::Config<'a>>,
    pub colour: Vec<Colour<'a>>,
    pub rotation: u8,
    pub mirror: Option<u8>,
    pub aperture: Option<[u32; 4]>,
    pub aux: Option<Auxiliary>,
    pub layer: Option<u16>,
    pub op: u8,
    pub layer_sizes: Option<[u32; 3]>,
}
#[derive(Debug)]
pub struct Grid {
    pub rows: u32,
    pub columns: u32,
    pub tiles: Vec<u32>,
}
#[derive(Debug)]
pub struct Image<'a> {
    pub properties: Properties<'a>,
    pub data: Vec<Range<usize>>,
    pub grid: Option<Grid>,
    pub master: Option<u32>,
    pub hidden: bool,
    pub full_range: bool,
}
#[derive(Debug)]
pub struct Sequence<'a> {
    pub track: u32,
    pub scale: u32,
    pub config: av1::Config<'a>,
    pub samples: Vec<(Sample, Range<usize>)>,
    pub auxiliary: Option<Auxiliary>,
}
#[derive(Debug, Default)]
pub struct Description<'a> {
    pub primary: Option<u32>,
    pub images: BTreeMap<u32, Image<'a>>,
    pub sequences: Vec<Sequence<'a>>,
}
fn auxiliary(s: &[u8]) -> Option<Auxiliary> {
    match s {
        b"urn:mpeg:mpegB:cicp:systems:auxiliary:alpha" => Some(Auxiliary::Alpha),
        b"urn:mpeg:mpegB:cicp:systems:auxiliary:depth" => Some(Auxiliary::Depth),
        _ => Some(Auxiliary::Other),
    }
}
fn aux_type(mut r: Reader<'_>, b: &mut Budget<'_>) -> Result<Option<Auxiliary>> {
    r.version(0)?;
    let bytes = r.bytes();
    for (i, &v) in bytes.iter().enumerate() {
        b.tick()?;
        if v == 0 {
            return Ok(auxiliary(&bytes[..i]));
        }
    }
    Err(Error::Short)
}
fn crop(mut r: Reader<'_>, size: [u32; 2]) -> Result<[u32; 4]> {
    let mut raw = [0u32; 8];
    for v in &mut raw {
        *v = r.int()?
    }
    r.end()?;
    let mut rect = [0; 4];
    for i in 0..2 {
        let n = raw[i * 2];
        let d = raw[i * 2 + 1];
        let offset = i64::from(raw[4 + i * 2] as i32);
        let denom = i64::from(raw[5 + i * 2]);
        check(d > 0 && n > 0 && n % d == 0 && denom > 0, b"clap")?;
        let length = n / d;
        let room = size[i].checked_sub(length).ok_or(Error::Size)?;
        let numerator = i128::from(room) * i128::from(denom) + 2 * i128::from(offset);
        let divisor = 2 * i128::from(denom);
        check(
            numerator >= 0 && numerator % divisor == 0 && numerator / divisor <= i128::from(room),
            b"clap",
        )?;
        rect[i] = (numerator / divisor) as u32;
        rect[2 + i] = length
    }
    Ok(rect)
}
fn properties<'a>(m: &Meta<'a>, id: u32, b: &mut Budget<'_>) -> Result<Properties<'a>> {
    let mut out = Properties::default();
    let mut seen = BTreeSet::new();
    let mut phase = 0;
    let mut colours = [false; 2];
    for assoc in m.associations.get(&id).ok_or(Error::Missing(*b"ipma"))? {
        b.tick()?;
        if assoc.index == 0 {
            continue;
        }
        let a = m.properties.get(assoc.index - 1).ok_or(Error::Reference)?;
        let mut r = a.body;
        let step = match &a.kind {
            b"clap" => 1,
            b"irot" => 2,
            b"imir" => 3,
            _ => 0,
        };
        if step > 0 {
            check(
                phase < step && seen.contains(b"ispe") && assoc.essential,
                &a.kind,
            )?;
            phase = step
        }
        if a.kind != *b"colr" && !seen.insert(a.kind) {
            return Err(Error::Duplicate(a.kind));
        }
        match &a.kind {
            b"ispe" => {
                r.version(0)?;
                out.size = [r.int()?, r.int()?];
                check(!out.size.contains(&0), &a.kind)?
            }
            b"pixi" => {
                r.version(0)?;
                let n = r.byte()?;
                check(matches!(n, 1 | 3), &a.kind)?;
                out.channels = r.take(n as usize)?;
                check(
                    out.channels.iter().all(|&x| matches!(x, 8 | 10 | 12)),
                    &a.kind,
                )?
            }
            b"av1C" => {
                out.config = Some(av(b, |l| av1::config(r.bytes(), l))?);
                continue;
            }
            b"irot" => {
                out.rotation = r.byte()?;
                check(out.rotation < 4, &a.kind)?
            }
            b"imir" => {
                let dir = r.byte()?;
                check(dir < 2, &a.kind)?;
                out.mirror = Some(dir)
            }
            b"auxC" => {
                out.aux = aux_type(r, b)?;
                continue;
            }
            b"clap" => {
                out.aperture = Some(crop(r, out.size)?);
                continue;
            }
            b"colr" => {
                let c = match &r.four()? {
                    b"nclx" => {
                        let p = [r.word()?, r.word()?, r.word()?];
                        let flags = r.byte()?;
                        check(flags & 127 == 0, &a.kind)?;
                        r.end()?;
                        Colour::Nclx(p, flags != 0)
                    }
                    b"prof" | b"rICC" => {
                        check(r.len() != 0, &a.kind)?;
                        Colour::Icc(r.bytes())
                    }
                    _ if !assoc.essential => continue,
                    _ => return Err(Error::Invalid(a.kind)),
                };
                let i = usize::from(matches!(c, Colour::Icc(_)));
                check(!colours[i], &a.kind)?;
                colours[i] = true;
                b.add(&mut out.colour, c)?;
                continue;
            }
            b"a1op" => {
                check(assoc.essential, &a.kind)?;
                out.op = r.byte()?
            }
            b"lsel" => {
                let x = r.word()?;
                check(x < 4 || x == 65535, &a.kind)?;
                out.layer = Some(x)
            }
            b"a1lx" => {
                let f = r.byte()?;
                check(f <= 1 && !assoc.essential, &a.kind)?;
                let mut sizes = [0; 3];
                let mut zero = false;
                for n in &mut sizes {
                    *n = r.num(2 << f)? as u32;
                    check(!zero || *n == 0, &a.kind)?;
                    zero = *n == 0
                }
                out.layer_sizes = Some(sizes)
            }
            b"pasp" => {
                let x = r.int()?;
                let y = r.int()?;
                check(x != 0 && x == y, &a.kind)?
            }
            _ if assoc.essential => return Err(Error::Invalid(a.kind)),
            _ => continue,
        }
        r.end()?
    }
    check(out.size != [0, 0], b"ispe")?;
    if let Some(c) = &out.config {
        check(
            out.channels.is_empty()
                || out.channels.len() == if c.mono { 1 } else { 3 }
                    && out.channels.iter().all(|&x| x == c.depth),
            b"pixi",
        )?
    }
    Ok(out)
}
fn range(pos: u64, len: u64, limit: usize) -> Result<Range<usize>> {
    let start = usize::try_from(pos).map_err(|_| Error::Overflow)?;
    let end = if len == 0 {
        limit
    } else {
        usize::try_from(pos.checked_add(len).ok_or(Error::Overflow)?)
            .map_err(|_| Error::Overflow)?
    };
    if start >= end || end > limit {
        return Err(Error::Size);
    }
    Ok(start..end)
}
fn ranges(
    m: &Meta<'_>,
    id: u32,
    media: &[Range<usize>],
    b: &mut Budget<'_>,
) -> Result<Vec<Range<usize>>> {
    let loc = m.locations.get(&id).ok_or(Error::Missing(*b"iloc"))?;
    if loc.source != 0 || loc.method > 1 {
        return Err(Error::Reference);
    }
    let mut v = vec![];
    for e in &loc.extents {
        let at = loc.base.checked_add(e.offset).ok_or(Error::Overflow)?;
        let p = if loc.method == 1 {
            let d = m.data.ok_or(Error::Missing(*b"idat"))?;
            let p = range(at, e.length, d.len())?;
            let start = d.position();
            start.checked_add(p.start).ok_or(Error::Overflow)?
                ..start.checked_add(p.end).ok_or(Error::Overflow)?
        } else {
            let j = media.partition_point(|p| (p.end as u64) <= at);
            let target = media.get(j).ok_or(Error::Reference)?;
            if at < target.start as u64 {
                return Err(Error::Reference);
            }
            range(at, e.length, target.end)?
        };
        b.add(&mut v, p)?
    }
    check(!v.is_empty(), b"iloc")?;
    Ok(v)
}
fn grid(raw: &[u8], size: [u32; 2], ids: &[u32], b: &mut Budget<'_>) -> Result<Grid> {
    let mut r = Reader::new(raw);
    check(r.byte()? == 0, b"grid")?;
    let flags = r.byte()?;
    check(flags <= 1, b"grid")?;
    let rows = u32::from(r.byte()?) + 1;
    let columns = u32::from(r.byte()?) + 1;
    let n = 2 << flags;
    check(
        size == [r.num(n)? as u32, r.num(n)? as u32] && ids.len() == (rows * columns) as usize,
        b"grid",
    )?;
    r.end()?;
    let mut tiles = vec![];
    for &id in ids {
        b.add(&mut tiles, id)?
    }
    Ok(Grid {
        rows,
        columns,
        tiles,
    })
}
fn matches_config(c: &av1::Config<'_>, s: &av1::Sequence) -> Result<()> {
    let first = s.points.first().ok_or(Error::Reference)?;
    check(
        s.profile == c.profile as u32
            && s.depth == c.depth as u32
            && s.mono == c.mono
            && s.x == c.x
            && s.y == c.y
            && s.position == c.position as u32
            && first.level == c.level as u32
            && first.high_tier == c.tier,
        b"av1C",
    )
}
fn payload(raw: &[u8], p: &Properties<'_>, intra: bool, b: &mut Budget<'_>) -> Result<bool> {
    let c = p.config.as_ref().ok_or(Error::Missing(*b"av1C"))?;
    let obus = av(b, |l| av1::units(raw, true, l))?;
    let mut header = false;
    let mut first = true;
    for o in &obus {
        b.tick()?;
        if o.kind == 1 {
            check(!header, b"av01")?;
            header = true;
        }
        if matches!(o.kind, 3 | 6) {
            check(header, b"av01")?;
        }
    }
    check(header, b"av01")?;
    let mut seq = None;
    let mut state = State::default();
    let mut found = false;
    let mut last = [0; 2];
    let mut layers = BTreeSet::new();
    let mut pos = 0usize;
    for o in c.obus.iter().chain(obus.iter()) {
        b.tick()?;
        match o.kind {
            1 => {
                if let Some((_, prior)) = &seq {
                    check(*prior == o.payload, b"av01")?
                } else {
                    let s = av(b, |l| av1::sequence(o.payload, l))?;
                    matches_config(c, &s)?;
                    seq = Some((s, o.payload))
                }
            }
            3 | 6 => {
                let s = &seq.as_ref().ok_or(Error::Missing(*b"av01"))?.0;
                let op = s.points.get(p.op as usize).ok_or(Error::Reference)?;
                if op.id != 0 && (op.id & (1 << o.temporal) == 0 || op.id & (256 << o.spatial) == 0)
                {
                    continue;
                }
                let (h, next) = av(b, |l| frame_header(*o, s, &state, l))?;
                if first {
                    check(h.kind == Kind::Key && h.show, b"av01")?;
                    first = false;
                }
                state = next;
                check(
                    !intra || matches!(h.kind, Kind::Key | Kind::IntraOnly),
                    b"avio",
                )?;
                if h.show {
                    layers.insert(o.spatial);
                    if p.layer
                        .is_none_or(|x| x == 65535 || x == u16::from(o.spatial))
                    {
                        last = [h.upscaled, h.height];
                        found = true
                    }
                }
            }
            2 => return Err(Error::Invalid(*b"av01")),
            _ => (),
        }
    }
    if let Some(sizes) = p.layer_sizes {
        let mut count = 1;
        for n in sizes {
            if n > 0 {
                pos = pos.checked_add(n as usize).ok_or(Error::Overflow)?;
                count += 1
            }
        }
        check(pos < raw.len() && count == layers.len(), b"a1lx")?
    }
    check(found && p.size == last, b"ispe")?;
    let s = seq.ok_or(Error::Reference)?.0;
    check(p.aux.is_none() || s.mono && s.full, b"auxC")?;
    Ok(s.full)
}
fn validate(images: &BTreeMap<u32, Image<'_>>, b: &mut Budget<'_>) -> Result<()> {
    let mut aux = BTreeSet::new();
    for (&id, img) in images {
        b.tick()?;
        let p = &img.properties;
        if let Some(master) = img.master {
            let m = &images.get(&master).ok_or(Error::Reference)?.properties;
            check(id != master && m.aux.is_none() && p.aux.is_some(), b"auxl")?;
            if p.aux == Some(Auxiliary::Alpha) {
                check(
                    aux.insert(master) && p.size == m.size && depth(p) == depth(m),
                    b"auxl",
                )?
            }
        }
        if let Some(g) = &img.grid {
            let mut first = None;
            for i in &g.tiles {
                b.tick()?;
                let tile = images.get(i).ok_or(Error::Reference)?;
                let t = &tile.properties;
                check(tile.grid.is_none() && t.config.is_some(), b"dimg")?;
                let info = (
                    t.size,
                    depth(t),
                    t.config.as_ref().map(|c| (c.mono, c.x, c.y)),
                );
                if let Some(f) = first {
                    check(f == info, b"grid")?
                } else {
                    first = Some(info)
                }
                for (axis, n) in [g.columns, g.rows].into_iter().enumerate() {
                    let size = t.size[axis] as u64;
                    let target = p.size[axis] as u64;
                    check(
                        size * (n as u64) >= target && size * u64::from(n - 1) < target,
                        b"grid",
                    )?
                }
                if let Some(c) = &t.config {
                    check(
                        (!c.x || t.size[0] % 2 == 0 && p.size[0] % 2 == 0)
                            && (!c.y || t.size[1] % 2 == 0 && p.size[1] % 2 == 0),
                        b"grid",
                    )?
                }
            }
        }
    }
    Ok(())
}
fn depth(p: &Properties<'_>) -> Option<u8> {
    p.config
        .as_ref()
        .map(|x| x.depth)
        .or_else(|| p.channels.first().copied())
}
pub fn describe<'a>(bytes: &'a [u8], b: &mut Budget<'_>) -> Result<Description<'a>> {
    let f = parse(bytes, b)?;
    let brands = f.brands.as_ref().ok_or(Error::Missing(*b"ftyp"))?;
    let mut types = BTreeSet::from([brands.major]);
    for &c in &brands.compatible {
        b.tick()?;
        types.insert(c);
    }
    let still = types.contains(b"avif");
    let sequence = types.contains(b"avis");
    let intra = types.contains(b"avio");
    check((still || sequence) && types.contains(b"miaf"), b"ftyp")?;
    let mut media = vec![];
    for a in &f.atoms {
        b.tick()?;
        if a.kind == *b"mdat" {
            b.add(
                &mut media,
                a.body.position()..a.start.checked_add(a.size).ok_or(Error::Overflow)?,
            )?
        }
    }
    let mut out = Description::default();
    let mut total = 0usize;
    if still {
        let m = fragments::meta(need(&f.atoms, b"meta", b)?, b)?;
        check(m.handler == Some(*b"pict"), b"hdlr")?;
        let primary = m.primary.ok_or(Error::Missing(*b"pitm"))?;
        out.primary = Some(primary);
        for (&id, item) in &m.items {
            b.tick()?;
            if !matches!(&item.kind, b"av01" | b"grid") {
                continue;
            }
            check(item.protection == 0, b"infe")?;
            let mut p = properties(&m, id, b)?;
            let data = ranges(&m, id, &media, b)?;
            let mut joined = vec![];
            for part in &data {
                b.tick()?;
                total = total.checked_add(part.len()).ok_or(Error::Overflow)?;
                if total > b.bytes {
                    return Err(Error::Limit);
                }
                if data.len() > 1 {
                    joined.try_reserve(part.len()).map_err(|_| Error::Limit)?;
                    joined.extend_from_slice(bytes.get(part.clone()).ok_or(Error::Size)?)
                }
            }
            let raw = if data.len() == 1 {
                bytes.get(data[0].clone()).ok_or(Error::Size)?
            } else {
                joined.as_slice()
            };
            let master = if let Some(ids) = m.references.get(&(id, *b"auxl")) {
                check(ids.len() == 1, b"auxl")?;
                ids.first().copied()
            } else {
                None
            };
            check(master.is_some() == p.aux.is_some(), b"auxC")?;
            if p.aux == Some(Auxiliary::Alpha) {
                p.colour.clear()
            }
            let (g, full_range) = if item.kind == *b"grid" {
                let refs = m.references.get(&(id, *b"dimg")).ok_or(Error::Reference)?;
                check(p.config.is_none(), b"grid")?;
                (Some(grid(raw, p.size, refs, b)?), false)
            } else {
                (None, payload(raw, &p, intra, b)?)
            };
            out.images.insert(
                id,
                Image {
                    properties: p,
                    data,
                    grid: g,
                    master,
                    hidden: item.hidden,
                    full_range,
                },
            );
        }
        let img = out.images.get(&primary).ok_or(Error::Reference)?;
        check(!img.hidden && img.master.is_none(), b"pitm")?;
        validate(&out.images, b)?
    }
    if sequence {
        let mut sync_track = false;
        let mut master = false;
        let mut profile_ok = false;
        for t in &f.movie.as_ref().ok_or(Error::Missing(*b"moov"))?.tracks {
            b.tick()?;
            if !matches!(&t.handler, b"pict" | b"auxv") {
                continue;
            }
            check(t.entries.len() == 1 && !t.samples.is_empty(), b"stsd")?;
            let entry = &t.entries[0];
            check(entry.codec == Codec::Av1, b"stsd")?;
            let raw = entry.configuration.ok_or(Error::Missing(*b"av1C"))?;
            let config = av(b, |l| av1::config(raw, l))?;
            let auxiliary = select(&entry.boxes, b"auxi", b)?
                .map(|a| aux_type(a.body, b))
                .transpose()?
                .flatten();
            if auxiliary.is_none() {
                check(t.handler == *b"pict", b"hdlr")?;
                master = true;
                profile_ok |= profile(&config, &types)
            } else {
                check(config.mono, b"auxi")?
            }
            let mut samples = vec![];
            let mut all_sync = true;
            let mut prior = None;
            for s in &t.samples {
                b.tick()?;
                let p = range(s.offset, s.size as u64, bytes.len())?;
                let i = media.partition_point(|v| v.end <= p.start);
                check(
                    s.size != 0
                        && media
                            .get(i)
                            .is_some_and(|v| v.start <= p.start && p.end <= v.end),
                    b"mdat",
                )?;
                for o in av(b, |l| av1::units(&bytes[p.clone()], true, l))? {
                    b.tick()?;
                    if o.kind == 1 {
                        if let Some(old) = prior {
                            check(old == o.payload, b"av01")?
                        } else {
                            let seq = av(b, |l| av1::sequence(o.payload, l))?;
                            matches_config(&config, &seq)?;
                            check(auxiliary.is_none() || seq.full, b"auxi")?;
                            prior = Some(o.payload)
                        }
                    }
                }
                all_sync &= s.sync;
                b.add(&mut samples, (*s, p))?
            }
            sync_track |= all_sync && auxiliary.is_none();
            b.add(
                &mut out.sequences,
                Sequence {
                    track: t.id,
                    scale: t.media.scale,
                    config,
                    samples,
                    auxiliary,
                },
            )?
        }
        check(master && profile_ok && (!intra || sync_track), b"avis")?
    }
    if let Some(id) = out.primary {
        let primary = out.images.get(&id).ok_or(Error::Reference)?;
        if let Some(c) = &primary.properties.config {
            check(profile(c, &types), b"ftyp")?
        }
    }
    Ok(out)
}
fn profile(c: &av1::Config<'_>, brands: &BTreeSet<Four>) -> bool {
    let base = brands.contains(b"MA1B");
    let advanced = brands.contains(b"MA1A");
    !base && !advanced
        || base && c.profile == 0 && c.level <= 13
        || advanced && c.profile == 1 && c.level <= 16
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            stop: &|| false,
            depth: 16,
            count: 100,
            work: 20000,
            bytes: 4096,
        }
    }
    fn u(x: &[u32]) -> Vec<u8> {
        x.iter().flat_map(|v| v.to_be_bytes()).collect()
    }
    fn bx(k: &Four, s: &[u8]) -> Vec<u8> {
        [u(&[8 + s.len() as u32]), k.to_vec(), s.to_vec()].concat()
    }
    fn packed(bits: &str) -> Vec<u8> {
        let mut out = vec![];
        for (i, c) in bits
            .bytes()
            .filter(|c| matches!(c, b'0' | b'1'))
            .chain([b'1'])
            .enumerate()
        {
            if i % 8 == 0 {
                out.push(0)
            }
            out[i / 8] |= (c - b'0') << (7 - i % 8)
        }
        out
    }
    fn payload_bytes() -> Vec<u8> {
        let s = packed("000 1 1 00000 0101 0101 111111 111111 000 000 0 1 0 1 0");
        let h = packed("0 0 0 1 00000000 000 0");
        [
            vec![10, s.len() as u8],
            s,
            vec![26, h.len() as u8],
            h,
            vec![34, 1, 128],
        ]
        .concat()
    }
    fn image(size: u32, depth: u8) -> Vec<u8> {
        let data = payload_bytes();
        let ftyp = bx(b"ftyp", b"avif\0\0\0\0miafmif1avif");
        let item = bx(
            b"infe",
            &[u(&[2 << 24, 1 << 16]), b"av01\0".to_vec()].concat(),
        );
        let info = bx(b"iinf", &[u(&[0]), vec![0, 1], item].concat());
        let iloc = bx(
            b"iloc",
            &u(&[1 << 24, 0x44000001, 0x10001, 1, 0, data.len() as u32]),
        );
        let props = bx(
            b"ipco",
            &[
                bx(b"ispe", &u(&[0, size, 64])),
                bx(b"pixi", &[0, 0, 0, 0, 1, depth]),
                bx(b"av1C", &[129, 0, 28, 0]),
                bx(b"irot", &[1]),
                bx(b"imir", &[0]),
            ]
            .concat(),
        );
        let ipma = bx(
            b"ipma",
            &[u(&[0, 1]), vec![0, 1, 5, 1, 2, 131, 132, 133]].concat(),
        );
        let h = bx(
            b"hdlr",
            &[u(&[0, 0]), b"pict".to_vec(), vec![0; 13]].concat(),
        );
        let meta = bx(
            b"meta",
            &[
                u(&[0]),
                h,
                info,
                iloc,
                bx(b"pitm", &[0, 0, 0, 0, 0, 1]),
                bx(b"iprp", &[props, ipma].concat()),
                bx(b"idat", &data),
            ]
            .concat(),
        );
        [ftyp, meta].concat()
    }
    #[test]
    fn primary_and_range() {
        let raw = image(64, 8);
        let v = describe(&raw, &mut b()).unwrap();
        let i = &v.images[&1];
        assert_eq!(v.primary, Some(1));
        assert_eq!(&raw[i.data[0].clone()], payload_bytes());
        assert_eq!((i.properties.rotation, i.properties.mirror), (1, Some(0)));
        assert!(i.full_range)
    }
    #[test]
    fn reject_conflicting_fields() {
        for raw in [image(63, 8), image(64, 10)] {
            assert!(describe(&raw, &mut b()).is_err())
        }
        let mut raw = image(64, 8);
        raw[16] = 0;
        assert!(describe(&raw, &mut b()).is_err());
        let raw = image(64, 8);
        assert!(matches!(
            describe(
                &raw,
                &mut Budget {
                    stop: &|| true,
                    ..b()
                }
            ),
            Err(Error::Cancelled)
        ));
        for n in 0..raw.len() {
            assert!(describe(&raw[..n], &mut b()).is_err())
        }
    }
    #[test]
    fn exactly_one_payload_header() {
        let raw = payload_bytes();
        let end = 2 + raw[1] as usize;
        let cfg = [vec![129, 0, 28, 0], raw[..end].to_vec()].concat();
        let p = Properties {
            size: [64, 64],
            config: Some(
                av1::config(
                    &cfg,
                    &mut av1::Limits {
                        work: 1000,
                        count: 10,
                        bytes: 1000,
                        stop: &|| false,
                    },
                )
                .unwrap(),
            ),
            ..Properties::default()
        };
        assert!(payload(&raw, &p, false, &mut b()).is_ok());
        assert!(payload(&raw[end..], &p, false, &mut b()).is_err());
        assert!(payload(&[&raw[..end], &raw].concat(), &p, false, &mut b()).is_err())
    }
    #[test]
    fn crop_and_grid() {
        let v = u(&[32, 1, 64, 1, (-16i32) as u32, 1, 0, 1]);
        assert_eq!(crop(Reader::new(&v), [64, 64]), Ok([0, 0, 32, 64]));
        assert!(crop(Reader::new(&[0; 32]), [1, 1]).is_err());
        let grid_bytes = [0, 0, 0, 1, 0, 120, 0, 64];
        assert_eq!(
            grid(&grid_bytes, [120, 64], &[1, 2], &mut b())
                .unwrap()
                .columns,
            2
        );
        assert!(grid(&grid_bytes, [120, 64], &[1], &mut b()).is_err());
        assert_eq!(
            auxiliary(b"urn:mpeg:mpegB:cicp:systems:auxiliary:alpha"),
            Some(Auxiliary::Alpha)
        );
        assert_eq!(
            auxiliary(b"urn:mpeg:mpegB:cicp:systems:auxiliary:depth"),
            Some(Auxiliary::Depth)
        )
    }
}
