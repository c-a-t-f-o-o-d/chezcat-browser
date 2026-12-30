//! In-memory FLAC metadata and lossless audio reconstruction (RFC 9639).
#![allow(dead_code)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Truncated,
    Marker,
    Metadata,
    Number,
    Format,
    Range,
    HeaderCrc,
    FrameCrc,
    Checksum,
    Limit,
    Cancelled,
}
pub type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub bytes: usize,
    pub records: usize,
    pub samples: usize,
    pub work: usize,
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
    fn add<T>(&mut self, v: &mut Vec<T>, item: T) -> Result<()> {
        self.step()?;
        if v.len() >= self.records {
            return Err(Error::Limit);
        }
        v.try_reserve(1).map_err(|_| Error::Limit)?;
        v.push(item);
        Ok(())
    }
    fn input(&mut self, v: &[u8]) -> Result<()> {
        self.step()?;
        if v.len() > self.bytes || v.len() > usize::MAX / 8 {
            Err(Error::Limit)
        } else {
            Ok(())
        }
    }
}
fn check(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::Format)
    }
}
struct Bytes<'a>(&'a [u8]);
impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or(Error::Truncated)?;
        self.0 = b;
        Ok(a)
    }
    fn n(&mut self, n: usize) -> Result<u64> {
        Ok(self
            .take(n)?
            .iter()
            .fold(0, |x, &y| (x << 8) | u64::from(y)))
    }
    fn u(&mut self) -> Result<u32> {
        Ok(self.n(4)? as u32)
    }
    fn le(&mut self) -> Result<usize> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| Error::Truncated)?) as usize)
    }
    fn text(&mut self) -> Result<&'a str> {
        let n = self.le()?;
        std::str::from_utf8(self.take(n)?).map_err(|_| Error::Metadata)
    }
    fn blob(&mut self) -> Result<&'a [u8]> {
        let n = self.u()? as usize;
        self.take(n)
    }
    fn zeros(&mut self, n: usize, b: &mut Budget<'_>) -> Result<()> {
        for &x in self.take(n)? {
            b.step()?;
            if x != 0 {
                return Err(Error::Metadata);
            }
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Info {
    pub min_block: usize,
    pub max_block: usize,
    pub min_frame: usize,
    pub max_frame: usize,
    pub rate: u32,
    pub channels: usize,
    pub bits: u32,
    pub total: u64,
    pub md5: [u8; 16],
}
#[derive(Debug, Clone, Copy)]
pub struct Point {
    pub sample: u64,
    pub offset: u64,
    pub count: u16,
}
#[derive(Debug)]
pub struct Cue<'a> {
    pub offset: u64,
    pub number: u8,
    pub isrc: &'a [u8],
    pub flags: u8,
    pub indices: Vec<(u64, u8)>,
}
#[derive(Debug)]
pub enum Block<'a> {
    Info(Info),
    Padding(usize),
    Application([u8; 4], &'a [u8]),
    Seek(Vec<Point>),
    Comments(&'a str, Vec<&'a str>),
    Sheet {
        catalog: &'a [u8],
        lead: u64,
        cd: bool,
        tracks: Vec<Cue<'a>>,
    },
    Picture {
        kind: u32,
        mime: &'a str,
        description: &'a str,
        dimensions: [u32; 4],
        data: &'a [u8],
    },
    Reserved(u8, &'a [u8]),
}
#[derive(Debug)]
pub struct Stream<'a> {
    pub info: Info,
    pub blocks: Vec<Block<'a>>,
    pub start: usize,
}
fn block<'a>(ty: u8, data: &'a [u8], b: &mut Budget<'_>) -> Result<Block<'a>> {
    let mut d = Bytes(data);
    let result = match ty {
        0 => {
            let min_block = d.n(2)? as usize;
            let max_block = d.n(2)? as usize;
            let min_frame = d.n(3)? as usize;
            let max_frame = d.n(3)? as usize;
            let x = d.n(8)?;
            let rate = (x >> 44) as u32;
            let bits = ((x >> 36) & 31) as u32 + 1;
            let channels = ((x >> 41) & 7) as usize + 1;
            let total = x & 0xfffffffff;
            if min_block < 16
                || max_block < min_block
                || max_frame != 0 && min_frame > max_frame
                || bits < 4
            {
                return Err(Error::Metadata);
            }
            Block::Info(Info {
                min_block,
                max_block,
                min_frame,
                max_frame,
                rate,
                channels,
                bits,
                total,
                md5: d.take(16)?.try_into().map_err(|_| Error::Truncated)?,
            })
        }
        1 => {
            d.zeros(data.len(), b)?;
            Block::Padding(data.len())
        }
        2 => {
            return Ok(Block::Application(
                d.take(4)?.try_into().map_err(|_| Error::Truncated)?,
                d.0,
            ))
        }
        3 => {
            let mut v = vec![];
            let mut last = None;
            while !d.0.is_empty() {
                let sample = d.n(8)?;
                let offset = d.n(8)?;
                let count = d.n(2)? as u16;
                if sample != u64::MAX && last.is_some_and(|n| n >= sample) {
                    return Err(Error::Metadata);
                }
                last = Some(sample);
                b.add(
                    &mut v,
                    Point {
                        sample,
                        offset,
                        count,
                    },
                )?
            }
            Block::Seek(v)
        }
        4 => {
            let vendor = d.text()?;
            let mut v = vec![];
            for _ in 0..d.le()? {
                b.step()?;
                let text = d.text()?;
                let (key, _) = text.split_once('=').ok_or(Error::Metadata)?;
                for c in key.bytes() {
                    b.step()?;
                    if !(32..=125).contains(&c) {
                        return Err(Error::Metadata);
                    }
                }
                b.add(&mut v, text)?
            }
            Block::Comments(vendor, v)
        }
        5 => {
            let catalog = d.take(128)?;
            let lead = d.n(8)?;
            let flag = d.n(1)?;
            let cd = flag == 128;
            check(flag & 127 == 0 && (!cd || lead >= 88200 && lead % 588 == 0))?;
            d.zeros(258, b)?;
            let mut tracks = vec![];
            let count = d.n(1)?;
            check(count > 0 && (!cd || count <= 100))?;
            for i in 0..count {
                let offset = d.n(8)?;
                let number = d.n(1)? as u8;
                let isrc = d.take(12)?;
                let flags = d.n(1)? as u8;
                let last = i + 1 == count;
                check(
                    number != 0
                        && flags & 63 == 0
                        && (!cd
                            || offset % 588 == 0
                                && if last { number == 170 } else { number < 100 }),
                )?;
                d.zeros(13, b)?;
                let mut indices = vec![];
                let n = d.n(1)?;
                check((n == 0) == last && (!cd || n <= 100))?;
                let mut previous = None;
                for _ in 0..n {
                    let at = d.n(8)?;
                    let index = d.n(1)? as u8;
                    check(!cd || at % 588 == 0)?;
                    check(previous.map_or(index <= 1, |p: u8| p.checked_add(1) == Some(index)))?;
                    previous = Some(index);
                    d.zeros(3, b)?;
                    b.add(&mut indices, (at, index))?
                }
                b.add(
                    &mut tracks,
                    Cue {
                        offset,
                        number,
                        isrc,
                        flags,
                        indices,
                    },
                )?
            }
            Block::Sheet {
                catalog,
                lead,
                cd,
                tracks,
            }
        }
        6 => {
            let kind = d.u()?;
            let mime = std::str::from_utf8(d.blob()?).map_err(|_| Error::Metadata)?;
            for x in mime.bytes() {
                b.step()?;
                check((32..=126).contains(&x))?
            }
            let description = std::str::from_utf8(d.blob()?).map_err(|_| Error::Metadata)?;
            let dimensions = [d.u()?, d.u()?, d.u()?, d.u()?];
            let data = d.blob()?;
            Block::Picture {
                kind,
                mime,
                description,
                dimensions,
                data,
            }
        }
        127 => return Err(Error::Metadata),
        _ => return Ok(Block::Reserved(ty, data)),
    };
    if !d.0.is_empty() {
        return Err(Error::Metadata);
    }
    Ok(result)
}
fn next<'a>(d: &mut Bytes<'a>, b: &mut Budget<'_>) -> Result<(u8, bool, Block<'a>)> {
    let tag = d.n(1)? as u8;
    let n = d.n(3)? as usize;
    Ok((tag & 127, tag & 128 != 0, block(tag & 127, d.take(n)?, b)?))
}
fn stream<'a>(data: &'a [u8], mp4: bool, b: &mut Budget<'_>) -> Result<Stream<'a>> {
    b.input(data)?;
    let mut d = Bytes(data);
    if d.take(4)? != if mp4 { &[0; 4] } else { b"fLaC" } {
        return Err(Error::Marker);
    }
    let mut seen = [false; 128];
    let mut blocks = vec![];
    let mut icons = [false; 3];
    loop {
        b.step()?;
        let (tag, last, v) = next(&mut d, b)?;
        if blocks.is_empty() && tag != 0 || seen[tag as usize] && matches!(tag, 0 | 3 | 4 | 5) {
            return Err(Error::Metadata);
        }
        seen[tag as usize] = true;
        if let Block::Picture {
            kind: kind @ (1 | 2),
            ..
        } = v
        {
            if std::mem::replace(&mut icons[kind as usize], true) {
                return Err(Error::Metadata);
            }
        }
        b.add(&mut blocks, v)?;
        if last {
            break;
        }
    }
    if mp4 {
        check(d.0.is_empty())?
    }
    let Some(Block::Info(info)) = blocks.first() else {
        return Err(Error::Metadata);
    };
    Ok(Stream {
        info: *info,
        blocks,
        start: data.len() - d.0.len(),
    })
}
pub fn metadata<'a>(data: &'a [u8], b: &mut Budget<'_>) -> Result<Stream<'a>> {
    stream(data, false, b)
}
pub fn dfla<'a>(payload: &'a [u8], b: &mut Budget<'_>) -> Result<Stream<'a>> {
    stream(payload, true, b)
}
pub fn ogg_headers<'a>(packets: &[&'a [u8]], b: &mut Budget<'_>) -> Result<Stream<'a>> {
    let mut d = Bytes(packets.first().copied().ok_or(Error::Truncated)?);
    b.input(d.0)?;
    if d.take(7)? != b"\x7fFLAC\x01\x00" {
        return Err(Error::Marker);
    }
    let n = d.n(2)? as usize;
    check(packets.len() >= 2 && (n == 0 || n == packets.len() - 1) && d.take(4)? == b"fLaC")?;
    let (_, last, first) = next(&mut d, b)?;
    let Block::Info(info) = first else {
        return Err(Error::Metadata);
    };
    check(!last && d.0.is_empty())?;
    let mut blocks = vec![];
    b.add(&mut blocks, first)?;
    for (i, &packet) in packets.iter().enumerate().skip(1) {
        b.input(packet)?;
        let mut d = Bytes(packet);
        let (tag, last, item) = next(&mut d, b)?;
        check(
            (tag == 4) == (i == 1)
                && tag != 0
                && last == (i == packets.len() - 1)
                && d.0.is_empty(),
        )?;
        b.add(&mut blocks, item)?
    }
    Ok(Stream {
        info,
        blocks,
        start: 0,
    })
}
impl Stream<'_> {
    pub fn seek(&self, target: u64, b: &mut Budget<'_>) -> Result<(u64, usize)> {
        if self.info.total != 0 && target >= self.info.total {
            return Err(Error::Range);
        }
        for block in &self.blocks {
            b.step()?;
            if let Block::Seek(points) = block {
                let i = points.partition_point(|p| p.sample != u64::MAX && p.sample <= target);
                if i > 0 {
                    let p = points[i - 1];
                    return Ok((
                        p.sample,
                        self.start
                            .checked_add(usize::try_from(p.offset).map_err(|_| Error::Range)?)
                            .ok_or(Error::Range)?,
                    ));
                }
            }
        }
        Ok((0, self.start))
    }
}
fn crc(data: &[u8], wide: bool, b: &mut Budget<'_>) -> Result<u16> {
    let (mut x, poly, top) = (0u16, if wide { 0x8005 } else { 0x0700 }, 0x8000);
    for &y in data {
        b.step()?;
        x ^= u16::from(y) << 8;
        for _ in 0..8 {
            x = if x & top != 0 {
                (x << 1) ^ poly
            } else {
                x << 1
            }
        }
    }
    Ok(if wide { x } else { x >> 8 })
}
fn number(d: &mut Bytes<'_>, variable: bool) -> Result<u64> {
    let h = d.n(1)? as u8;
    let size = h.leading_ones();
    if size == 0 {
        return Ok(u64::from(h));
    }
    if !(2..=7).contains(&size) || !variable && size == 7 {
        return Err(Error::Number);
    }
    let mut v = u64::from(h & ((1 << (7 - size)) - 1));
    for _ in 1..size {
        let x = d.n(1)?;
        if x & 192 != 128 {
            return Err(Error::Number);
        }
        v = (v << 6) | (x & 63)
    }
    if v < [0, 0, 128, 2048, 65536, 1 << 21, 1 << 26, 1 << 31][size as usize] {
        return Err(Error::Number);
    }
    Ok(v)
}
struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
}
impl Bits<'_> {
    fn n(&mut self, n: u32) -> Result<u64> {
        if n > 63 {
            return Err(Error::Range);
        }
        let mut y = 0;
        for _ in 0..n {
            let byte = self.data.get(self.pos / 8).ok_or(Error::Truncated)?;
            y = (y << 1) | u64::from(byte >> (7 - self.pos % 8) & 1);
            self.pos += 1
        }
        Ok(y)
    }
    fn signed(&mut self, n: u32) -> Result<i64> {
        if n == 0 {
            return Ok(0);
        }
        Ok(((self.n(n)? << (64 - n)) as i64) >> (64 - n))
    }
    fn unary(&mut self, b: &mut Budget<'_>) -> Result<u64> {
        let mut n = 0;
        while self.n(1)? == 0 {
            b.step()?;
            n += 1;
            if n > u32::MAX as u64 {
                return Err(Error::Range);
            }
        }
        Ok(n)
    }
    fn residual(&mut self, out: &mut [i64], order: usize, b: &mut Budget<'_>) -> Result<()> {
        let coding = self.n(2)?;
        check(coding <= 1)?;
        let width = 4 + coding as u32;
        let parts = 1usize << self.n(4)?;
        let size = out.len() / parts;
        check(out.len() % parts == 0 && size > order)?;
        for (i, values) in out.chunks_exact_mut(size).enumerate() {
            let k = self.n(width)? as u32;
            let escape = k == (1 << width) - 1;
            let raw = if escape { self.n(5)? as u32 } else { 0 };
            for v in values.iter_mut().skip(if i == 0 { order } else { 0 }) {
                b.step()?;
                *v = if escape {
                    self.signed(raw)?
                } else {
                    let code = (self.unary(b)? << k) | self.n(k)?;
                    if code >= u32::MAX as u64 {
                        return Err(Error::Range);
                    }
                    ((code >> 1) as i64) ^ -((code & 1) as i64)
                }
            }
        }
        Ok(())
    }
    fn sub(&mut self, n: usize, depth: u32, b: &mut Budget<'_>) -> Result<Vec<i64>> {
        check(self.n(1)? == 0)?;
        let ty = self.n(6)? as usize;
        let wasted = if self.n(1)? != 0 {
            1 + self.unary(b)?
        } else {
            0
        };
        check(wasted < depth as u64)?;
        let bits = depth - wasted as u32;
        let mut out = vec![0i64; n];
        match ty {
            0 => out.fill(self.signed(bits)?),
            1 => {
                for x in &mut out {
                    b.step()?;
                    *x = self.signed(bits)?
                }
            }
            8..=12 | 32..=63 => {
                let order = if ty < 32 { ty - 8 } else { ty - 31 };
                check(order < n)?;
                for x in &mut out[..order] {
                    b.step()?;
                    *x = self.signed(bits)?
                }
                let mut coeff = [0i64; 32];
                let mut shift = 0;
                if ty < 32 {
                    let rows: [&[i64]; 5] = [&[], &[1], &[2, -1], &[3, -3, 1], &[4, -6, 4, -1]];
                    coeff[..order].copy_from_slice(rows[order])
                } else {
                    let precision = self.n(4)? as u32 + 1;
                    check(precision <= 15)?;
                    shift = self.signed(5)?;
                    check(shift >= 0)?;
                    for c in &mut coeff[..order] {
                        *c = self.signed(precision)?
                    }
                }
                self.residual(&mut out, order, b)?;
                for i in order..n {
                    b.step()?;
                    let mut sum = 0i64;
                    for (c, x) in coeff[..order].iter().zip(out[i - order..i].iter().rev()) {
                        sum = sum
                            .checked_add(c.checked_mul(*x).ok_or(Error::Range)?)
                            .ok_or(Error::Range)?
                    }
                    out[i] = out[i].checked_add(sum >> shift).ok_or(Error::Range)?;
                    fits(out[i], bits)?
                }
            }
            _ => return Err(Error::Format),
        }
        for x in &mut out {
            b.step()?;
            *x <<= wasted
        }
        Ok(out)
    }
}
fn fits(x: i64, n: u32) -> Result<()> {
    let bound = 1i64 << (n - 1);
    if (-bound..bound).contains(&x) {
        Ok(())
    } else {
        Err(Error::Range)
    }
}
#[derive(Debug)]
pub struct Frame {
    pub number: u64,
    pub variable: bool,
    pub rate: u32,
    pub bits: u32,
    pub channels: usize,
    pub count: usize,
    pub bytes: usize,
    pub samples: Vec<i32>,
}
pub fn frame(data: &[u8], info: &Info, b: &mut Budget<'_>) -> Result<Frame> {
    b.input(data)?;
    let mut d = Bytes(data);
    let sync = d.n(2)?;
    check(sync & !1 == 0xfff8)?;
    let variable = sync & 1 == 1;
    let code = d.n(1)? as u8;
    let mode = d.n(1)? as u8;
    check(mode & 1 == 0)?;
    let assignment = mode >> 4;
    check(assignment <= 10)?;
    let channels = if assignment < 8 {
        assignment as usize + 1
    } else {
        2
    };
    let bits = [info.bits, 8, 12, 0, 16, 20, 24, 32][(mode as usize >> 1) & 7];
    check((4..=32).contains(&bits))?;
    let number = number(&mut d, variable)?;
    let count = match code >> 4 {
        0 => return Err(Error::Format),
        1 => 192,
        c @ 2..=5 => 576usize << (c - 2),
        6 => d.n(1)? as usize + 1,
        7 => d.n(2)? as usize + 1,
        c => 256usize << (c - 8),
    };
    check(count < 65536 && count <= info.max_block)?;
    let rate = match code & 15 {
        0 => info.rate,
        c @ 1..=11 => [
            0, 88200, 176400, 192000, 8000, 16000, 22050, 24000, 32000, 44100, 48000, 96000,
        ][c as usize],
        12 => d.n(1)? as u32 * 1000,
        13 => d.n(2)? as u32,
        14 => d.n(2)? as u32 * 10,
        _ => return Err(Error::Format),
    };
    let covered = data.len() - d.0.len();
    if u64::from(crc(&data[..covered], false, b)?) != d.n(1)? {
        return Err(Error::HeaderCrc);
    }
    let samples = count * channels;
    if samples > b.samples {
        return Err(Error::Limit);
    }
    let mut r = Bits { data: d.0, pos: 0 };
    let mut planes = vec![];
    for i in 0..channels {
        b.step()?;
        let extra = matches!((assignment, i), (8 | 10, 1) | (9, 0));
        planes.push(r.sub(count, bits + u32::from(extra), b)?)
    }
    while r.pos % 8 != 0 {
        check(r.n(1)? == 0)?
    }
    let covered = data.len() - d.0.len() + r.pos / 8;
    let expected = r.n(16)?;
    if crc(&data[..covered], true, b)? as u64 != expected {
        return Err(Error::FrameCrc);
    }
    let bytes = covered + 2;
    let mut pcm = Vec::with_capacity(samples);
    for j in 0..count {
        b.step()?;
        if assignment >= 8 {
            let (a, c) = (planes[0][j], planes[1][j]);
            let (left, right) = match assignment {
                8 => (a, a - c),
                9 => (a + c, c),
                _ => {
                    let x = 2 * a + (c & 1);
                    ((x + c) >> 1, (x - c) >> 1)
                }
            };
            planes[0][j] = left;
            planes[1][j] = right
        }
        for p in &planes {
            fits(p[j], bits)?;
            pcm.push(p[j] as i32)
        }
    }
    Ok(Frame {
        number,
        variable,
        rate,
        bits,
        channels,
        count,
        bytes,
        samples: pcm,
    })
}
pub fn mapped_frame(packet: &[u8], info: &Info, b: &mut Budget<'_>) -> Result<Frame> {
    let f = frame(packet, info, b)?;
    check(
        f.bytes == packet.len()
            && f.rate == info.rate
            && f.bits == info.bits
            && f.channels == info.channels,
    )?;
    Ok(f)
}
pub trait AudioMd5 {
    fn update(&mut self, le: &[u8]);
    fn finish(&mut self) -> [u8; 16];
}
pub fn decode(
    data: &[u8],
    mut digest: Option<&mut dyn AudioMd5>,
    b: &mut Budget<'_>,
) -> Result<Vec<Frame>> {
    let stream = metadata(data, b)?;
    let info = stream.info;
    let mut bytes = &data[stream.start..];
    let mut samples = 0u64;
    let mut strategy = None;
    let mut out = vec![];
    let mut remaining = b.samples;
    while !bytes.is_empty() {
        let f = frame(bytes, &info, b)?;
        check(strategy.is_none_or(|x| x == f.variable))?;
        strategy = Some(f.variable);
        check(
            f.number
                == if f.variable {
                    samples
                } else {
                    out.len() as u64
                },
        )?;
        bytes = &bytes[f.bytes..];
        check(bytes.is_empty() || f.count >= info.min_block)?;
        if !f.variable && !bytes.is_empty() {
            check(f.count == info.max_block)?
        }
        check(f.bytes >= info.min_frame && (info.max_frame == 0 || f.bytes <= info.max_frame))?;
        remaining = remaining.checked_sub(f.samples.len()).ok_or(Error::Limit)?;
        if let Some(hash) = digest.as_deref_mut() {
            let width = f.bits.div_ceil(8) as usize;
            for x in &f.samples {
                b.step()?;
                hash.update(&x.to_le_bytes()[..width])
            }
        }
        samples = samples.checked_add(f.count as u64).ok_or(Error::Range)?;
        b.add(&mut out, f)?
    }
    check(info.total == 0 || info.total == samples)?;
    if let Some(hash) = digest {
        if info.md5 != [0; 16] && hash.finish() != info.md5 {
            return Err(Error::Checksum);
        }
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            bytes: 10000,
            records: 100,
            samples: 10000,
            work: 50000,
            stop: &|| false,
        }
    }
    fn hex(s: &str) -> Vec<u8> {
        let digits: String = s.split_whitespace().collect();
        (0..digits.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&digits[i..i + 2], 16).unwrap())
            .collect()
    }
    const ONE: &str = "664c 6143 8000 0022 1000 1000 0000 0f00 000f 0ac4 42f0 0000
0001 3e84 b418 07dc 6903 0758 6a3d ad1a 2e0f fff8 6918 0000 bf03 58fd 0312 8baa 9a";
    const TWO: &str = "664c 6143 0000 0022 0010 0010 0000 1700 0044 0ac4 42f0 0000
0013 d5b0 5649 75e9 8b8d 8b93 0422 757b 8103 0300 0012 0000
0000 0000 0000 0000 0000 0000 0000 0010 0400 003a 2000 0000
7265 6665 7265 6e63 6520 6c69 6246 4c41 4320 312e 332e 3320
3230 3139 3038 3034 0100 0000 0e00 0000 5449 544c 453d d7a9
d79c d795 d79d 8100 0006 0000 0000 0000 fff8 6998 000f 9912
0867 0162 3d14 4299 8f5d f70d 6fe0 0c17 caeb 2100 0ee7 a77a
24a1 590c 1217 b603 097b 784f aa9a 33d2 85e0 70ad 5b1b 4851
b401 0d99 d2cd 1a68 f1e6 b810 fff8 6918 0102 a402 c382 c40b
c14a 03ee 48dd 03b6 7c13 30";
    const THREE: &str = "664c 6143 8000 0022 1000 1000 0000 1f00 001f 07d0 0070 0000
0018 f8f9 e396 f5cb cfc6 dc80 7f99 7790 6b32 fff8 6802 0017
e944 004f 6f31 3d10 47d2 27cb 6d09 0831 452b dc28 2222 8057 a3";
    struct Capture(Vec<u8>);
    impl AudioMd5 for Capture {
        fn update(&mut self, x: &[u8]) {
            self.0.extend(x)
        }
        fn finish(&mut self) -> [u8; 16] {
            [0; 16]
        }
    }
    #[test]
    fn rfc9639_d1() {
        let data = hex(ONE);
        let f = decode(&data, None, &mut b()).unwrap();
        assert_eq!(f[0].samples, [25588, 10416]);
        let mut c = Capture(vec![]);
        assert_eq!(
            decode(&data, Some(&mut c), &mut b()).unwrap_err(),
            Error::Checksum
        );
        assert_eq!(c.0, hex("f463 b028"))
    }
    #[test]
    fn rfc9639_d2() {
        let data = hex(TWO);
        let s = metadata(&data, &mut b()).unwrap();
        assert_eq!(s.seek(17, &mut b()), Ok((0, 136)));
        assert_eq!(s.blocks.len(), 4);
        let f = decode(&data, None, &mut b()).unwrap();
        assert_eq!(f.len(), 2);
        let pcm: Vec<u8> = f
            .iter()
            .flat_map(|f| f.samples.iter().flat_map(|&x| (x as i16).to_le_bytes()))
            .collect();
        assert_eq!(
            pcm,
            hex("8428 B617 7946 3129 5E3A 2722 D445 D128 0B3D B723 EB45 DF28
723f 1E25 9D46 4929 B841 7026 5747 B829 8F43 8127 AEC7 14DF
9FC4 41DD 54C7 E4DE A5C4 40DD 1EC6 33DE 82C3 90DC 0BC4 02DD 4AC1 3EDB")
        )
    }
    #[test]
    fn rfc9639_d3() {
        let f = decode(&hex(THREE), None, &mut b()).unwrap();
        let pcm: Vec<_> = f[0].samples.iter().map(|&x| x as u8).collect();
        assert_eq!(
            pcm,
            hex("004F 6F4E 08C3 A6BC F32A 4335 0DE5 D2DA F40E 1813 06FC FB00")
        )
    }
    #[test]
    fn checksums_truncation_and_limits() {
        let mut f = hex(ONE);
        for n in 0..f.len() {
            assert!(decode(&f[..n], None, &mut b()).is_err())
        }
        f[48] ^= 1;
        assert_eq!(decode(&f, None, &mut b()).unwrap_err(), Error::HeaderCrc);
        f[48] ^= 1;
        f[56] ^= 1;
        assert_eq!(decode(&f, None, &mut b()).unwrap_err(), Error::FrameCrc);
        assert_eq!(
            decode(
                &f,
                None,
                &mut Budget {
                    stop: &|| true,
                    ..b()
                }
            )
            .unwrap_err(),
            Error::Cancelled
        );
        assert_eq!(
            decode(&f, None, &mut Budget { samples: 1, ..b() }).unwrap_err(),
            Error::Limit
        );
        f[0] = 0;
        assert_eq!(metadata(&f, &mut b()).unwrap_err(), Error::Marker)
    }
    #[test]
    fn numbers_and_partition_escape() {
        assert_eq!(number(&mut Bytes(&[0xc0, 128]), false), Err(Error::Number));
        assert_eq!(
            number(&mut Bytes(&[254, 191, 191, 191, 191, 191, 191]), true),
            Ok((1u64 << 36) - 1)
        );
        for (bytes, expected) in [
            (&[0x43, 0xe2, 0xc0][..], [-1, 0]),
            (&[0x03, 0xc0][..], [0, 0]),
        ] {
            let mut r = Bits {
                data: bytes,
                pos: 0,
            };
            let mut x = [0; 2];
            r.residual(&mut x, 0, &mut b()).unwrap();
            assert_eq!(x, expected)
        }
    }
    #[test]
    fn mappings_and_blocks() {
        let data = hex(ONE);
        let df = [&[0; 4][..], &data[4..42]].concat();
        let stream = dfla(&df, &mut b()).unwrap();
        assert_eq!(
            mapped_frame(&data[42..], &stream.info, &mut b())
                .unwrap()
                .count,
            1
        );
        let d = hex(TWO);
        let first = [&b"\x7fFLAC\x01\0\0\x01"[..], &d[..42]].concat();
        let comment = [132, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(
            ogg_headers(&[&first, &comment], &mut b())
                .unwrap()
                .info
                .rate,
            44100
        );
        assert!(matches!(
            block(2, b"abcde", &mut b()),
            Ok(Block::Application(_, b"e"))
        ));
        assert!(matches!(
            block(6, &[0; 32], &mut b()),
            Ok(Block::Picture { .. })
        ));
        let mut cue = vec![0; 432];
        cue[395] = 1;
        cue[404] = 170;
        assert!(matches!(block(5, &cue, &mut b()), Ok(Block::Sheet { .. })));
        assert!(matches!(block(127, &[], &mut b()), Err(Error::Metadata)))
    }
}
#[cfg(test)]
#[test]
fn variable_mid_side_and_mapping_mismatch() {
    let mut b = Budget {
        bytes: 512,
        records: 8,
        samples: 128,
        work: 5000,
        stop: &|| false,
    };
    let mut data = vec![0xff, 0xf9, 0x69, 0xae, 0xc2, 0x80, 0];
    data.push(crc(&data, false, &mut b).unwrap() as u8);
    data.extend([0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 128]);
    data.extend(crc(&data, true, &mut b).unwrap().to_be_bytes());
    let mut info = Info {
        min_block: 16,
        max_block: 16,
        min_frame: 0,
        max_frame: 0,
        rate: 44100,
        channels: 2,
        bits: 32,
        total: 0,
        md5: [0; 16],
    };
    let f = mapped_frame(&data, &info, &mut b).unwrap();
    assert!(f.variable);
    assert_eq!(f.number, 128);
    assert_eq!(f.samples, [2, 1]);
    info.bits = 16;
    assert!(mapped_frame(&data, &info, &mut b).is_err())
}
