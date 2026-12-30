//! Bounded ISO base media box views and non-fragmented sample indexing.
#![allow(dead_code)]
use std::collections::{BTreeMap, BTreeSet};
pub type Four = [u8; 4];
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Short,
    Size,
    Overflow,
    Version,
    Count,
    Limit,
    Depth,
    Cancelled,
    Missing(Four),
    Duplicate(Four),
    Invalid(Four),
    Reference,
}
pub type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub depth: usize,
    pub count: usize,
    pub work: usize,
    pub bytes: usize,
    pub stop: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    pub fn tick(&mut self) -> Result<()> {
        if (self.stop)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(1).ok_or(Error::Limit)?;
        Ok(())
    }
    pub fn limit(&self, n: usize) -> Result<usize> {
        if n > self.count {
            Err(Error::Limit)
        } else {
            Ok(n)
        }
    }
    pub fn add<T>(&mut self, v: &mut Vec<T>, item: T) -> Result<()> {
        self.tick()?;
        if v.len() >= self.count {
            return Err(Error::Limit);
        }
        v.try_reserve(1).map_err(|_| Error::Limit)?;
        v.push(item);
        Ok(())
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Reader<'a> {
    rest: &'a [u8],
    at: usize,
}
impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { rest: data, at: 0 }
    }
    pub fn position(&self) -> usize {
        self.at
    }
    pub fn len(&self) -> usize {
        self.rest.len()
    }
    pub fn bytes(&self) -> &'a [u8] {
        self.rest
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (s, rest) = self.rest.split_at_checked(n).ok_or(Error::Short)?;
        self.at = self.at.checked_add(n).ok_or(Error::Overflow)?;
        self.rest = rest;
        Ok(s)
    }
    pub fn skip(&mut self, n: usize) -> Result<()> {
        self.take(n).map(|_| ())
    }
    pub fn num(&mut self, n: usize) -> Result<u64> {
        if n > 8 {
            return Err(Error::Size);
        }
        Ok(self
            .take(n)?
            .iter()
            .fold(0, |a, &x| (a << 8) | u64::from(x)))
    }
    pub fn byte(&mut self) -> Result<u8> {
        Ok(self.num(1)? as u8)
    }
    pub fn word(&mut self) -> Result<u16> {
        Ok(self.num(2)? as u16)
    }
    pub fn int(&mut self) -> Result<u32> {
        Ok(self.num(4)? as u32)
    }
    pub fn four(&mut self) -> Result<Four> {
        self.take(4)?.try_into().map_err(|_| Error::Short)
    }
    pub fn wide(&mut self, v: u8) -> Result<u64> {
        match v {
            0 => self.num(4),
            1 => self.num(8),
            _ => Err(Error::Version),
        }
    }
    pub fn end(&self) -> Result<()> {
        if self.len() == 0 {
            Ok(())
        } else {
            Err(Error::Size)
        }
    }
    pub fn full(&mut self, max: u8) -> Result<(u8, u32)> {
        let v = self.byte()?;
        if v > max {
            return Err(Error::Version);
        }
        Ok((v, self.num(3)? as u32))
    }
    pub fn version(&mut self, max: u8) -> Result<u8> {
        let (v, f) = self.full(max)?;
        if f != 0 {
            return Err(Error::Version);
        }
        Ok(v)
    }
    pub fn count(&mut self, b: &Budget<'_>) -> Result<usize> {
        b.limit(self.int()? as usize)
    }
    pub fn children(mut self, depth: usize, b: &mut Budget<'_>) -> Result<Vec<Atom<'a>>> {
        if depth > b.depth {
            return Err(Error::Depth);
        }
        if self.len() > b.bytes {
            return Err(Error::Limit);
        }
        let mut out = vec![];
        while self.len() > 0 {
            b.tick()?;
            let start = self.at;
            let available = self.len();
            let raw = self.int()?;
            let kind = self.four()?;
            let size = match raw {
                0 if depth == 0 => available,
                0 => return Err(Error::Size),
                1 => usize::try_from(self.num(8)?).map_err(|_| Error::Overflow)?,
                n => n as usize,
            };
            let uuid = if kind == *b"uuid" {
                Some(self.take(16)?.try_into().map_err(|_| Error::Short)?)
            } else {
                None
            };
            let at = self.at;
            let rest = self.take(size.checked_sub(at - start).ok_or(Error::Size)?)?;
            b.add(
                &mut out,
                Atom {
                    kind,
                    uuid,
                    start,
                    size,
                    depth,
                    body: Reader { rest, at },
                },
            )?;
        }
        Ok(out)
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Atom<'a> {
    pub kind: Four,
    pub uuid: Option<[u8; 16]>,
    pub start: usize,
    pub size: usize,
    pub depth: usize,
    pub body: Reader<'a>,
}
impl<'a> Atom<'a> {
    pub fn children(self, b: &mut Budget<'_>) -> Result<Vec<Self>> {
        self.body
            .children(self.depth.checked_add(1).ok_or(Error::Depth)?, b)
    }
    pub fn fields(self, max: u8) -> Result<(u8, Reader<'a>)> {
        let mut r = self.body;
        let v = r.version(max)?;
        Ok((v, r))
    }
}
pub fn select<'a>(atoms: &[Atom<'a>], kind: &Four, b: &mut Budget<'_>) -> Result<Option<Atom<'a>>> {
    let mut result = None;
    for &a in atoms {
        b.tick()?;
        if a.kind == *kind && result.replace(a).is_some() {
            return Err(Error::Duplicate(*kind));
        }
    }
    Ok(result)
}
pub fn need<'a>(atoms: &[Atom<'a>], kind: &Four, b: &mut Budget<'_>) -> Result<Atom<'a>> {
    select(atoms, kind, b)?.ok_or(Error::Missing(*kind))
}
#[derive(Debug)]
pub struct Brands {
    pub major: Four,
    pub minor: u32,
    pub compatible: Vec<Four>,
}
pub fn brands(mut r: Reader<'_>, b: &mut Budget<'_>) -> Result<Brands> {
    let major = r.four()?;
    let minor = r.int()?;
    let mut compatible = vec![];
    while r.len() != 0 {
        b.add(&mut compatible, r.four()?)?
    }
    Ok(Brands {
        major,
        minor,
        compatible,
    })
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Av1,
    Vp9,
    Opus,
    Flac,
    Avc,
    Hevc,
    Aac,
    Protected,
    Unknown,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Video {
        width: u16,
        height: u16,
        depth: u16,
    },
    Audio {
        channels: u16,
        bits: u16,
        rate_fixed: u32,
    },
    Other,
}
#[derive(Debug)]
pub struct Entry<'a> {
    pub kind: Four,
    pub reference: u16,
    pub codec: Codec,
    pub format: Format,
    pub configuration: Option<&'a [u8]>,
    pub boxes: Vec<Atom<'a>>,
    pub raw: &'a [u8],
}
fn entry<'a>(a: Atom<'a>, version: u8, b: &mut Budget<'_>) -> Result<Entry<'a>> {
    let mut r = a.body;
    r.skip(6)?;
    let reference = r.word()?;
    if reference == 0 {
        return Err(Error::Reference);
    }
    let (codec, config) = match &a.kind {
        b"av01" => (Codec::Av1, Some(b"av1C")),
        b"vp09" => (Codec::Vp9, Some(b"vpcC")),
        b"Opus" => (Codec::Opus, Some(b"dOps")),
        b"fLaC" => (Codec::Flac, Some(b"dfLa")),
        b"avc1" | b"avc2" | b"avc3" | b"avc4" => (Codec::Avc, Some(b"avcC")),
        b"hvc1" | b"hev1" => (Codec::Hevc, Some(b"hvcC")),
        b"mp4a" => (Codec::Aac, Some(b"esds")),
        b"encv" | b"enca" => (Codec::Protected, None),
        _ => (Codec::Unknown, None),
    };
    let format = match &a.kind {
        b"av01" | b"vp09" | b"avc1" | b"avc2" | b"avc3" | b"avc4" | b"hvc1" | b"hev1" | b"encv" => {
            r.skip(16)?;
            let width = r.word()?;
            let height = r.word()?;
            r.skip(46)?;
            let depth = r.word()?;
            r.skip(2)?;
            Format::Video {
                width,
                height,
                depth,
            }
        }
        b"Opus" | b"fLaC" | b"mp4a" | b"enca" => {
            let v = r.word()?;
            if v > u16::from(version) {
                return Err(Error::Version);
            }
            r.skip(6)?;
            let channels = r.word()?;
            let bits = r.word()?;
            r.skip(4)?;
            let rate_fixed = r.int()?;
            Format::Audio {
                channels,
                bits,
                rate_fixed,
            }
        }
        _ => Format::Other,
    };
    let boxes = if format == Format::Other {
        vec![]
    } else {
        r.children(a.depth.checked_add(1).ok_or(Error::Depth)?, b)?
    };
    let configuration = match config {
        Some(k) => Some(need(&boxes, k, b)?.body.bytes()),
        None => None,
    };
    Ok(Entry {
        kind: a.kind,
        codec,
        format,
        reference,
        configuration,
        boxes,
        raw: a.body.bytes(),
    })
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    pub offset: u64,
    pub size: u32,
    pub dts: u64,
    pub duration: u32,
    pub composition: i64,
    pub sync: bool,
    pub description: u32,
}
#[derive(Debug)]
pub struct Edit {
    pub duration: u64,
    pub time: i64,
    pub rate_fixed: i32,
}
#[derive(Debug)]
pub struct Timing {
    pub created: u64,
    pub modified: u64,
    pub scale: u32,
    pub duration: u64,
}
#[derive(Debug)]
pub struct Track<'a> {
    pub id: u32,
    pub flags: u32,
    pub duration: u64,
    pub width_fixed: u32,
    pub height_fixed: u32,
    pub matrix: [i32; 9],
    pub language: u16,
    pub media: Timing,
    pub handler: Four,
    pub name: &'a [u8],
    pub edits: Vec<Edit>,
    pub entries: Vec<Entry<'a>>,
    pub samples: Vec<Sample>,
}
#[derive(Debug)]
pub struct Movie<'a> {
    pub timing: Timing,
    pub rate_fixed: i32,
    pub volume_fixed: i16,
    pub matrix: [i32; 9],
    pub next_id: u32,
    pub tracks: Vec<Track<'a>>,
}
#[derive(Debug)]
pub struct File<'a> {
    pub brands: Option<Brands>,
    pub movie: Option<Movie<'a>>,
    pub atoms: Vec<Atom<'a>>,
}
fn timing(r: &mut Reader<'_>, v: u8) -> Result<Timing> {
    let created = r.wide(v)?;
    let modified = r.wide(v)?;
    let scale = r.int()?;
    if scale == 0 {
        return Err(Error::Size);
    }
    Ok(Timing {
        created,
        modified,
        scale,
        duration: r.wide(v)?,
    })
}
fn matrix(r: &mut Reader<'_>) -> Result<[i32; 9]> {
    let mut m = [0; 9];
    for x in &mut m {
        *x = r.int()? as i32
    }
    Ok(m)
}
fn edits(a: Atom<'_>, b: &mut Budget<'_>) -> Result<Vec<Edit>> {
    let mut out = vec![];
    let boxes = a.children(b)?;
    if let Some(e) = select(&boxes, b"elst", b)? {
        let (v, mut r) = e.fields(1)?;
        for _ in 0..r.count(b)? {
            let duration = r.wide(v)?;
            let raw = r.wide(v)?;
            let time = if v == 0 {
                raw as i32 as i64
            } else {
                raw as i64
            };
            let rate_fixed = r.int()? as i32;
            b.add(
                &mut out,
                Edit {
                    duration,
                    time,
                    rate_fixed,
                },
            )?
        }
        r.end()?
    }
    Ok(out)
}
fn exclusive<'a>(t: &[Atom<'a>], a: &Four, c: &Four, b: &mut Budget<'_>) -> Result<Atom<'a>> {
    match (select(t, a, b)?, select(t, c, b)?) {
        (Some(x), None) | (None, Some(x)) => Ok(x),
        (None, None) => Err(Error::Missing(*a)),
        _ => Err(Error::Duplicate(*a)),
    }
}
fn sizes(a: Atom<'_>, b: &mut Budget<'_>) -> Result<Vec<u32>> {
    let (_, mut r) = a.fields(0)?;
    let raw = r.int()?;
    let compact = a.kind == *b"stz2";
    if compact && !matches!(raw, 4 | 8 | 16) {
        return Err(Error::Invalid(a.kind));
    }
    let n = r.count(b)?;
    let mut v = vec![];
    let mut pair = 0;
    for i in 0..n {
        let size = match (compact, raw) {
            (true, 4) => {
                if i % 2 == 0 {
                    pair = r.byte()?;
                    u32::from(pair >> 4)
                } else {
                    u32::from(pair & 15)
                }
            }
            (true, n) => r.num((n / 8) as usize)? as u32,
            (false, 0) => r.int()?,
            _ => raw,
        };
        b.add(&mut v, size)?
    }
    if compact && raw == 4 && n % 2 == 1 && pair & 15 != 0 {
        return Err(Error::Invalid(a.kind));
    }
    r.end()?;
    Ok(v)
}
fn times(a: Atom<'_>, s: &mut [Sample], b: &mut Budget<'_>) -> Result<()> {
    let comp = a.kind == *b"ctts";
    let (v, mut r) = a.fields(u8::from(comp))?;
    let mut index = 0usize;
    let mut dts = 0u64;
    for _ in 0..r.count(b)? {
        b.tick()?;
        let n = r.count(b)?;
        if n == 0 {
            return Err(Error::Count);
        }
        let value = r.int()?;
        let end = index.checked_add(n).ok_or(Error::Overflow)?;
        for x in s.get_mut(index..end).ok_or(Error::Count)? {
            b.tick()?;
            if comp {
                x.composition = if v == 1 {
                    value as i32 as i64
                } else {
                    value as i64
                }
            } else {
                x.dts = dts;
                x.duration = value;
                dts = dts.checked_add(value as u64).ok_or(Error::Overflow)?
            }
        }
        index = end
    }
    if index != s.len() {
        return Err(Error::Count);
    }
    r.end()
}
fn samples(t: &[Atom<'_>], descriptions: usize, b: &mut Budget<'_>) -> Result<Vec<Sample>> {
    let sizes = sizes(exclusive(t, b"stsz", b"stz2", b)?, b)?;
    let offsets = exclusive(t, b"stco", b"co64", b)?;
    let (_, mut off) = offsets.fields(0)?;
    let chunks = off.count(b)?;
    let (_, mut map) = need(t, b"stsc", b)?.fields(0)?;
    let mut rules = BTreeMap::new();
    let mut prior = 0;
    for _ in 0..map.count(b)? {
        b.tick()?;
        let first = map.int()? as usize;
        let per = map.count(b)?;
        let desc = map.int()?;
        if first <= prior || first > chunks || per == 0 || desc == 0 || desc as usize > descriptions
        {
            return Err(Error::Reference);
        }
        prior = first;
        rules.insert(first, (per, desc));
    }
    map.end()?;
    let mut result = vec![];
    for chunk in 1..=chunks {
        b.tick()?;
        let mut offset = off.wide(u8::from(offsets.kind == *b"co64"))?;
        let &(_, (per, description)) = &rules
            .range(..=chunk)
            .next_back()
            .map(|(a, c)| (*a, *c))
            .ok_or(Error::Reference)?;
        for _ in 0..per {
            let size = *sizes.get(result.len()).ok_or(Error::Count)?;
            b.add(
                &mut result,
                Sample {
                    offset,
                    size,
                    dts: 0,
                    duration: 0,
                    composition: 0,
                    sync: true,
                    description,
                },
            )?;
            offset = offset.checked_add(size as u64).ok_or(Error::Overflow)?
        }
    }
    off.end()?;
    if sizes.len() != result.len() {
        return Err(Error::Count);
    }
    times(need(t, b"stts", b)?, &mut result, b)?;
    if let Some(a) = select(t, b"ctts", b)? {
        times(a, &mut result, b)?
    }
    if let Some(a) = select(t, b"stss", b)? {
        let (_, mut r) = a.fields(0)?;
        for x in &mut result {
            b.tick()?;
            x.sync = false
        }
        let mut last = 0;
        for _ in 0..r.count(b)? {
            b.tick()?;
            let i = r.int()? as usize;
            if i <= last {
                return Err(Error::Reference);
            }
            last = i;
            result.get_mut(i - 1).ok_or(Error::Reference)?.sync = true
        }
        r.end()?
    }
    Ok(result)
}
fn track<'a>(a: Atom<'a>, b: &mut Budget<'_>) -> Result<Track<'a>> {
    let boxes = a.children(b)?;
    let mut r = need(&boxes, b"tkhd", b)?.body;
    let (v, flags) = r.full(1)?;
    r.wide(v)?;
    r.wide(v)?;
    let id = r.int()?;
    if id == 0 {
        return Err(Error::Reference);
    }
    r.skip(4)?;
    let duration = r.wide(v)?;
    r.skip(16)?;
    let matrix = matrix(&mut r)?;
    let width_fixed = r.int()?;
    let height_fixed = r.int()?;
    r.end()?;
    let edits = match select(&boxes, b"edts", b)? {
        Some(e) => edits(e, b)?,
        None => vec![],
    };
    let md = need(&boxes, b"mdia", b)?.children(b)?;
    let (v, mut m) = need(&md, b"mdhd", b)?.fields(1)?;
    let media = timing(&mut m, v)?;
    let language = m.word()?;
    m.skip(2)?;
    m.end()?;
    let (_, mut h) = need(&md, b"hdlr", b)?.fields(0)?;
    h.skip(4)?;
    let handler = h.four()?;
    h.skip(12)?;
    let name = h.bytes().strip_suffix(&[0]).unwrap_or(h.bytes());
    let minf = need(&md, b"minf", b)?.children(b)?;
    let stbl = need(&minf, b"stbl", b)?.children(b)?;
    let stsd = need(&stbl, b"stsd", b)?;
    let (v, mut sd) = stsd.fields(1)?;
    let count = sd.count(b)?;
    let mut entries = vec![];
    for a in sd.children(stsd.depth.checked_add(1).ok_or(Error::Depth)?, b)? {
        let item = entry(a, v, b)?;
        b.add(&mut entries, item)?
    }
    if entries.len() != count {
        return Err(Error::Count);
    }
    let samples = samples(&stbl, entries.len(), b)?;
    Ok(Track {
        id,
        flags,
        duration,
        width_fixed,
        height_fixed,
        matrix,
        language,
        media,
        handler,
        name,
        edits,
        entries,
        samples,
    })
}
fn movie<'a>(a: Atom<'a>, b: &mut Budget<'_>) -> Result<Movie<'a>> {
    let items = a.children(b)?;
    let (v, mut r) = need(&items, b"mvhd", b)?.fields(1)?;
    let timing = timing(&mut r, v)?;
    let rate_fixed = r.int()? as i32;
    let volume_fixed = r.word()? as i16;
    r.skip(10)?;
    let matrix = matrix(&mut r)?;
    r.skip(24)?;
    let next_id = r.int()?;
    r.end()?;
    let mut tracks = vec![];
    let mut ids = BTreeSet::new();
    for a in items {
        b.tick()?;
        if a.kind == *b"trak" {
            let t = track(a, b)?;
            if !ids.insert(t.id) {
                return Err(Error::Reference);
            }
            b.add(&mut tracks, t)?
        }
    }
    Ok(Movie {
        timing,
        rate_fixed,
        volume_fixed,
        matrix,
        next_id,
        tracks,
    })
}
pub fn parse<'a>(bytes: &'a [u8], b: &mut Budget<'_>) -> Result<File<'a>> {
    b.tick()?;
    let atoms = Reader::new(bytes).children(0, b)?;
    let brands = select(&atoms, b"ftyp", b)?
        .map(|a| brands(a.body, b))
        .transpose()?;
    let movie = select(&atoms, b"moov", b)?
        .map(|a| movie(a, b))
        .transpose()?;
    Ok(File {
        brands,
        movie,
        atoms,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn budget() -> Budget<'static> {
        Budget {
            depth: 12,
            count: 100,
            work: 10000,
            bytes: 4096,
            stop: &|| false,
        }
    }
    fn atom(kind: &Four, p: &[u8]) -> Vec<u8> {
        [&((8 + p.len()) as u32).to_be_bytes()[..], kind, p].concat()
    }
    fn ints(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|n| n.to_be_bytes()).collect()
    }
    fn table(first: u32) -> Vec<u8> {
        let mut desc = vec![0; 78];
        desc[7] = 1;
        desc[25] = 64;
        desc[27] = 48;
        desc.extend(atom(b"av1C", &[129, 1, 2, 3]));
        [
            atom(b"stsd", &[ints(&[0, 1]), atom(b"av01", &desc)].concat()),
            atom(b"stz2", &[ints(&[0, 4, 3]), vec![0x43, 0x20]].concat()),
            atom(b"co64", &ints(&[0, 2, 1, 5, 1, 16])),
            atom(b"stsc", &ints(&[0, 2, first, 2, 1, 2, 1, 1])),
            atom(b"stts", &ints(&[0, 2, 2, 10, 1, 11])),
            atom(b"ctts", &ints(&[1 << 24, 1, 3, u32::MAX])),
            atom(b"stss", &ints(&[0, 2, 1, 3])),
        ]
        .concat()
    }
    fn file() -> Vec<u8> {
        let mut mv = vec![0; 100];
        mv[15] = 50;
        let mut tk = vec![0; 84];
        tk[15] = 2;
        let mut md = vec![0; 24];
        md[15] = 100;
        let media = [
            atom(b"mdhd", &md),
            atom(b"hdlr", &[&[0; 8][..], b"vide", &[0; 13]].concat()),
            atom(b"minf", &atom(b"stbl", &table(1))),
        ]
        .concat();
        let track = [
            atom(b"tkhd", &tk),
            atom(b"edts", &atom(b"elst", &ints(&[0, 1, 30, u32::MAX, 65536]))),
            atom(b"mdia", &media),
        ]
        .concat();
        [
            atom(b"ftyp", b"isom\0\0\0\x01av01"),
            atom(b"free", b"ignored"),
            atom(
                b"moov",
                &[atom(b"mvhd", &mv), atom(b"trak", &track)].concat(),
            ),
        ]
        .concat()
    }
    #[test]
    fn track_index() {
        let bytes = file();
        let f = parse(&bytes, &mut budget()).unwrap();
        assert_eq!(f.brands.unwrap().compatible, [*b"av01"]);
        let m = f.movie.unwrap();
        let t = &m.tracks[0];
        assert_eq!(
            (m.timing.scale, t.id, t.media.scale, t.edits[0].time),
            (50, 2, 100, -1)
        );
        assert_eq!(t.entries[0].configuration, Some([129, 1, 2, 3].as_slice()));
        assert_eq!(t.samples.len(), 3);
        assert_eq!(
            t.samples[1],
            Sample {
                offset: (1 << 32) + 9,
                size: 3,
                dts: 10,
                duration: 10,
                composition: -1,
                sync: false,
                description: 1
            }
        );
        assert!(t.samples[2].sync);
        assert_eq!(t.samples[2].dts, 20)
    }
    #[test]
    fn size_forms_and_extended_type() {
        let raw = [
            ints(&[1]),
            b"uuid".to_vec(),
            ints(&[0, 32]),
            vec![7; 16],
            ints(&[0]),
            b"mdatabc".to_vec(),
        ]
        .concat();
        let f = parse(&raw, &mut budget()).unwrap();
        assert_eq!(f.atoms[0].uuid, Some([7; 16]));
        assert_eq!(f.atoms[1].body.bytes(), b"abc");
        assert_eq!(
            parse(&ints(&[7, 0]), &mut budget()).unwrap_err(),
            Error::Size
        );
        assert_eq!(
            parse(&ints(&[1, 0, 0, 200]), &mut budget()).unwrap_err(),
            Error::Short
        );
        assert_eq!(
            parse(&atom(b"moov", &ints(&[0, 0])), &mut budget()).unwrap_err(),
            Error::Size
        )
    }
    #[test]
    fn sample_entry_configuration() {
        for (kind, config, len, codec) in [
            (b"vp09", b"vpcC", 78, Codec::Vp9),
            (b"Opus", b"dOps", 28, Codec::Opus),
            (b"fLaC", b"dfLa", 28, Codec::Flac),
            (b"mp4a", b"esds", 28, Codec::Aac),
            (b"hvc1", b"hvcC", 78, Codec::Hevc),
            (b"avc3", b"avcC", 78, Codec::Avc),
        ] {
            let mut payload = vec![0; len];
            payload[7] = 1;
            payload.extend(atom(config, &[0, 42, 255]));
            let raw = atom(kind, &payload);
            let a = Reader::new(&raw).children(0, &mut budget()).unwrap()[0];
            let e = entry(a, 0, &mut budget()).unwrap();
            assert_eq!(e.codec, codec);
            assert_eq!(e.configuration.unwrap(), &[0, 42, 255])
        }
    }
    #[test]
    fn malformed_tables() {
        let raw = table(2);
        let t = Reader::new(&raw).children(0, &mut budget()).unwrap();
        assert_eq!(samples(&t, 1, &mut budget()), Err(Error::Reference));
        let raw = table(1);
        let mut t = Reader::new(&raw).children(0, &mut budget()).unwrap();
        let a = t[4];
        t.push(a);
        assert_eq!(
            samples(&t, 1, &mut budget()),
            Err(Error::Duplicate(*b"stts"))
        );
        let raw = atom(b"stts", &ints(&[0, 1, 3, 2]));
        let a = Reader::new(&raw).children(0, &mut budget()).unwrap()[0];
        assert_eq!(times(a, &mut [], &mut budget()), Err(Error::Count));
        assert_eq!(Reader::new(&[2, 0, 0, 0]).full(1), Err(Error::Version));
        assert_eq!(
            parse(&atom(b"moov", &[]), &mut budget()).unwrap_err(),
            Error::Missing(*b"mvhd")
        )
    }
    #[test]
    fn bounds_and_cancellation() {
        let bytes = file();
        for end in 0..bytes.len() {
            let _ = parse(&bytes[..end], &mut budget());
        }
        assert_eq!(
            parse(
                &bytes,
                &mut Budget {
                    depth: 2,
                    ..budget()
                }
            )
            .unwrap_err(),
            Error::Depth
        );
        assert_eq!(
            parse(
                &bytes,
                &mut Budget {
                    count: 1,
                    ..budget()
                }
            )
            .unwrap_err(),
            Error::Limit
        );
        assert_eq!(
            parse(
                &bytes,
                &mut Budget {
                    stop: &|| true,
                    ..budget()
                }
            )
            .unwrap_err(),
            Error::Cancelled
        );
        assert_eq!(
            parse(
                &bytes,
                &mut Budget {
                    bytes: 9,
                    ..budget()
                }
            )
            .unwrap_err(),
            Error::Limit
        );
    }
}
