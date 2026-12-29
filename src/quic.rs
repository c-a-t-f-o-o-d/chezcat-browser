#![allow(dead_code)]
use std::collections::BTreeMap;
#[path = "quic_stream.rs"]
pub mod stream;

pub const MAX: u64 = (1 << 62) - 1;
const STREAMS: u64 = 1 << 60;
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub bytes: usize,
    pub items: usize,
    pub datagram: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Truncated,
    Integer,
    Limit,
    Cancelled,
    FrameType,
    Length,
    Ack,
    ConnectionId,
    Protocol,
    StreamLimit,
    Parameter,
    Duplicate,
    Header,
    FlowControl,
    FinalSize,
    State,
}
use Error::*;
type Result<T> = std::result::Result<T, Error>;
fn check(ok: bool, e: Error) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(e)
    }
}
fn poll(c: &dyn Fn() -> bool) -> Result<()> {
    check(!c(), Cancelled)
}
fn width(n: u64) -> Result<usize> {
    Ok(match n {
        0..=63 => 1,
        64..=16383 => 2,
        16384..=1073741823 => 4,
        1073741824..=MAX => 8,
        _ => return Err(Integer),
    })
}
pub fn varint(n: u64) -> Result<Vec<u8>> {
    let w = width(n)?;
    let mut b = n.to_be_bytes()[8 - w..].to_vec();
    b[0] |= (w.trailing_zeros() as u8) << 6;
    Ok(b)
}
pub fn integer(b: &[u8]) -> Result<(u64, usize)> {
    let first = *b.first().ok_or(Truncated)?;
    let w = 1usize << (first >> 6);
    let mut n = u64::from(first & 63);
    for &x in b.get(1..w).ok_or(Truncated)? {
        n = (n << 8) | u64::from(x)
    }
    Ok((n, w))
}
struct Input<'a>(&'a [u8]);
impl<'a> Input<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or(Truncated)?;
        self.0 = b;
        Ok(a)
    }
    fn fixed<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| Truncated)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn int(&mut self) -> Result<u64> {
        let (n, w) = integer(self.0)?;
        self.take(w)?;
        Ok(n)
    }
    fn size(&mut self) -> Result<usize> {
        usize::try_from(self.int()?).map_err(|_| Length)
    }
    fn blob(&mut self) -> Result<&'a [u8]> {
        let n = self.size()?;
        self.take(n)
    }
    fn cid(&mut self, max: u8) -> Result<&'a [u8]> {
        let n = self.byte()?;
        check(n <= max, ConnectionId)?;
        self.take(n as usize)
    }
    fn rest(&mut self) -> &'a [u8] {
        std::mem::take(&mut self.0)
    }
}
struct Output {
    bytes: Vec<u8>,
    max: usize,
}
impl Output {
    fn new(l: Limits) -> Self {
        Self {
            bytes: vec![],
            max: l.bytes,
        }
    }
    fn put(&mut self, b: &[u8]) -> Result<()> {
        check(b.len() <= self.max - self.bytes.len(), Limit)?;
        self.bytes.try_reserve(b.len()).map_err(|_| Limit)?;
        self.bytes.extend(b);
        Ok(())
    }
    fn int(&mut self, x: u64) -> Result<()> {
        self.put(&varint(x)?)
    }
    fn ints(&mut self, v: &[u64]) -> Result<()> {
        for &n in v {
            self.int(n)?
        }
        Ok(())
    }
    fn blob(&mut self, b: &[u8]) -> Result<()> {
        self.int(b.len() as u64)?;
        self.put(b)
    }
    fn cid(&mut self, c: &[u8]) -> Result<()> {
        self.put(&[u8::try_from(c.len()).map_err(|_| ConnectionId)?])?;
        self.put(c)
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame<'a> {
    Padding,
    Ping,
    Ack {
        delay: u64,
        ranges: Vec<(u64, u64)>,
        ecn: Option<[u64; 3]>,
    },
    Reset(u64, u64, u64),
    Stop(u64, u64),
    Crypto(u64, &'a [u8]),
    Token(&'a [u8]),
    Stream {
        id: u64,
        offset: Option<u64>,
        length: bool,
        fin: bool,
        data: &'a [u8],
    },
    MaxData(u64),
    MaxStreamData(u64, u64),
    MaxStreams(bool, u64),
    DataBlocked(u64),
    StreamBlocked(u64, u64),
    StreamsBlocked(bool, u64),
    NewId {
        sequence: u64,
        retire: u64,
        cid: &'a [u8],
        token: [u8; 16],
    },
    Retire(u64),
    Challenge([u8; 8]),
    Response([u8; 8]),
    Close {
        code: u64,
        trigger: Option<u64>,
        reason: &'a [u8],
    },
    HandshakeDone,
    Datagram(bool, &'a [u8]),
}
fn extent(offset: u64, n: usize) -> Result<()> {
    check(n as u64 <= MAX - offset, Length)
}
pub fn frames<'a>(bytes: &'a [u8], l: Limits, c: &dyn Fn() -> bool) -> Result<Vec<Frame<'a>>> {
    use Frame::*;
    poll(c)?;
    check(bytes.len() <= l.bytes, Limit)?;
    check(!bytes.is_empty(), Protocol)?;
    let mut r = Input(bytes);
    let mut out = vec![];
    while !r.0.is_empty() {
        poll(c)?;
        check(out.len() < l.items, Limit)?;
        let start = r.0.len();
        let tag = r.int()?;
        check(width(tag)? == start - r.0.len(), FrameType)?;
        out.push(match tag {
            0 => Padding,
            1 => Ping,
            2 | 3 => {
                let largest = r.int()?;
                let delay = r.int()?;
                let n = r.size()?;
                check(n < l.items, Limit)?;
                let mut low = largest.checked_sub(r.int()?).ok_or(Error::Ack)?;
                let mut ranges = vec![(low, largest)];
                for _ in 0..n {
                    poll(c)?;
                    let high = low.checked_sub(r.int()? + 2).ok_or(Error::Ack)?;
                    low = high.checked_sub(r.int()?).ok_or(Error::Ack)?;
                    ranges.push((low, high))
                }
                Ack {
                    delay,
                    ranges,
                    ecn: if tag == 3 {
                        Some([r.int()?, r.int()?, r.int()?])
                    } else {
                        None
                    },
                }
            }
            4 => Reset(r.int()?, r.int()?, r.int()?),
            5 => Stop(r.int()?, r.int()?),
            6 => {
                let x = r.int()?;
                let b = r.blob()?;
                extent(x, b.len())?;
                Crypto(x, b)
            }
            7 => {
                let b = r.blob()?;
                check(!b.is_empty(), Length)?;
                Token(b)
            }
            8..=15 => {
                let id = r.int()?;
                let offset = if tag & 4 != 0 { Some(r.int()?) } else { None };
                let length = tag & 2 != 0;
                let data = if length { r.blob()? } else { r.rest() };
                extent(offset.unwrap_or(0), data.len())?;
                Stream {
                    id,
                    offset,
                    length,
                    fin: tag & 1 != 0,
                    data,
                }
            }
            16 => MaxData(r.int()?),
            17 => MaxStreamData(r.int()?, r.int()?),
            18 | 19 | 22 | 23 => {
                let n = r.int()?;
                check(n <= STREAMS, StreamLimit)?;
                if tag <= 19 {
                    MaxStreams(tag == 19, n)
                } else {
                    StreamsBlocked(tag == 23, n)
                }
            }
            20 => DataBlocked(r.int()?),
            21 => StreamBlocked(r.int()?, r.int()?),
            24 => {
                let sequence = r.int()?;
                let retire = r.int()?;
                check(retire <= sequence, Protocol)?;
                let cid = r.cid(20)?;
                check(!cid.is_empty(), ConnectionId)?;
                NewId {
                    sequence,
                    retire,
                    cid,
                    token: r.fixed()?,
                }
            }
            25 => Retire(r.int()?),
            26 => Challenge(r.fixed()?),
            27 => Response(r.fixed()?),
            28 | 29 => Close {
                code: r.int()?,
                trigger: if tag == 28 { Some(r.int()?) } else { None },
                reason: r.blob()?,
            },
            30 => HandshakeDone,
            48 | 49 => {
                let data = if tag == 49 { r.blob()? } else { r.rest() };
                check((start - r.0.len()) as u64 <= l.datagram, Protocol)?;
                Datagram(tag == 49, data)
            }
            _ => return Err(FrameType),
        })
    }
    Ok(out)
}
pub fn write_frames(fs: &[Frame], l: Limits, c: &dyn Fn() -> bool) -> Result<Vec<u8>> {
    use Frame::*;
    poll(c)?;
    check(fs.len() <= l.items, Limit)?;
    let mut w = Output::new(l);
    for (i, f) in fs.iter().enumerate() {
        poll(c)?;
        match *f {
            Padding => w.int(0)?,
            Ping => w.int(1)?,
            Ack {
                delay,
                ref ranges,
                ecn,
            } => {
                check(ranges.len() <= l.items, Limit)?;
                let &(mut low, high) = ranges.first().ok_or(Error::Ack)?;
                w.ints(&[
                    2 + u64::from(ecn.is_some()),
                    high,
                    delay,
                    (ranges.len() - 1) as u64,
                    high.checked_sub(low).ok_or(Error::Ack)?,
                ])?;
                for &(a, b) in &ranges[1..] {
                    poll(c)?;
                    let gap = low
                        .checked_sub(b)
                        .and_then(|d| d.checked_sub(2))
                        .ok_or(Error::Ack)?;
                    w.ints(&[gap, b.checked_sub(a).ok_or(Error::Ack)?])?;
                    low = a
                }
                if let Some(ns) = ecn {
                    w.ints(&ns)?
                }
            }
            Reset(a, b, d) => w.ints(&[4, a, b, d])?,
            Stop(a, b) => w.ints(&[5, a, b])?,
            Crypto(x, b) => {
                w.ints(&[6, x])?;
                w.blob(b)?
            }
            Token(b) => {
                w.int(7)?;
                w.blob(b)?
            }
            Stream {
                id,
                offset,
                length,
                fin,
                data,
            } => {
                check(length || i + 1 == fs.len(), Length)?;
                w.ints(&[
                    8 + 4 * offset.is_some() as u64 + 2 * length as u64 + fin as u64,
                    id,
                ])?;
                if let Some(x) = offset {
                    w.int(x)?
                }
                if length {
                    w.blob(data)?
                } else {
                    w.put(data)?
                }
            }
            MaxData(n) => w.ints(&[16, n])?,
            MaxStreamData(a, b) => w.ints(&[17, a, b])?,
            MaxStreams(uni, n) => w.ints(&[18 + uni as u64, n])?,
            DataBlocked(n) => w.ints(&[20, n])?,
            StreamBlocked(a, b) => w.ints(&[21, a, b])?,
            StreamsBlocked(uni, n) => w.ints(&[22 + uni as u64, n])?,
            NewId {
                sequence,
                retire,
                cid,
                token,
            } => {
                w.ints(&[24, sequence, retire])?;
                w.cid(cid)?;
                w.put(&token)?
            }
            Retire(n) => w.ints(&[25, n])?,
            Challenge(b) | Response(b) => {
                w.int(if matches!(f, Challenge(_)) { 26 } else { 27 })?;
                w.put(&b)?
            }
            Close {
                code,
                trigger,
                reason,
            } => {
                w.ints(&[if trigger.is_some() { 28 } else { 29 }, code])?;
                if let Some(x) = trigger {
                    w.int(x)?
                }
                w.blob(reason)?
            }
            HandshakeDone => w.int(30)?,
            Datagram(length, b) => {
                check(length || i + 1 == fs.len(), Length)?;
                w.int(48 + length as u64)?;
                if length {
                    w.blob(b)?
                } else {
                    w.put(b)?
                }
            }
        }
    }
    frames(&w.bytes, l, c)?;
    Ok(w.bytes)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Client,
    Server,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterValue<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Flag,
    Preferred {
        addresses: [u8; 24],
        cid: &'a [u8],
        token: [u8; 16],
    },
}
pub type Parameters<'a> = BTreeMap<u64, ParameterValue<'a>>;
pub fn parameters<'a>(
    b: &'a [u8],
    sender: Role,
    l: Limits,
    c: &dyn Fn() -> bool,
) -> Result<Parameters<'a>> {
    use ParameterValue::*;
    poll(c)?;
    check(b.len() <= l.bytes, Limit)?;
    let mut r = Input(b);
    let mut p = Parameters::new();
    while !r.0.is_empty() {
        poll(c)?;
        check(p.len() < l.items, Limit)?;
        let k = r.int()?;
        let bytes = r.blob()?;
        let mut v = Input(bytes);
        check(!p.contains_key(&k), Duplicate)?;
        check(
            sender == Role::Server || !matches!(k, 0 | 2 | 13 | 16),
            Parameter,
        )?;
        let value = match k {
            0 | 15 | 16 => {
                check(bytes.len() <= 20, Parameter)?;
                Bytes(bytes)
            }
            2 => {
                check(bytes.len() == 16, Parameter)?;
                Bytes(bytes)
            }
            1 | 3..=11 | 14 | 32 => {
                let n = v.int()?;
                check(v.0.is_empty(), Parameter)?;
                check(
                    match k {
                        3 => n >= 1200,
                        8 | 9 => n <= STREAMS,
                        10 => n <= 20,
                        11 => n < 16384,
                        14 => n >= 2,
                        _ => true,
                    },
                    Parameter,
                )?;
                Number(n)
            }
            12 => {
                check(bytes.is_empty(), Parameter)?;
                Flag
            }
            13 => {
                let addresses = v.fixed()?;
                let cid = v.cid(20)?;
                let token = v.fixed()?;
                check(!cid.is_empty() && v.0.is_empty(), Parameter)?;
                Preferred {
                    addresses,
                    cid,
                    token,
                }
            }
            _ => Bytes(bytes),
        };
        p.insert(k, value);
    }
    if matches!(p.get(&15), Some(Bytes([]))) {
        check(!p.contains_key(&13) && !p.contains_key(&2), Parameter)?
    }
    Ok(p)
}
pub fn write_parameters(
    p: &Parameters,
    sender: Role,
    l: Limits,
    c: &dyn Fn() -> bool,
) -> Result<Vec<u8>> {
    use ParameterValue::*;
    poll(c)?;
    check(p.len() <= l.items, Limit)?;
    let mut w = Output::new(l);
    for (&k, v) in p {
        poll(c)?;
        w.int(k)?;
        match v {
            Number(n) => w.blob(&varint(*n)?)?,
            Bytes(b) => w.blob(b)?,
            Flag => w.int(0)?,
            Preferred {
                addresses,
                cid,
                token,
            } => {
                check(cid.len() <= 20, ConnectionId)?;
                w.int(41 + cid.len() as u64)?;
                w.put(addresses)?;
                w.cid(cid)?;
                w.put(token)?
            }
        }
    }
    check(parameters(&w.bytes, sender, l, c)? == *p, Parameter)?;
    Ok(w.bytes)
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Long<'a> {
    Initial(&'a [u8]),
    ZeroRtt,
    Handshake,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Packet<'a> {
    Versions {
        bits: u8,
        dst: &'a [u8],
        src: &'a [u8],
        versions: Vec<u32>,
    },
    Retry {
        bits: u8,
        dst: &'a [u8],
        src: &'a [u8],
        token: &'a [u8],
        tag: [u8; 16],
    },
    Long {
        kind: Long<'a>,
        dst: &'a [u8],
        src: &'a [u8],
        number: &'a [u8],
        payload: &'a [u8],
    },
    Short {
        spin: bool,
        phase: bool,
        dst: &'a [u8],
        number: &'a [u8],
        payload: &'a [u8],
    },
}
pub fn packet<'a>(
    b: &'a [u8],
    short_id: usize,
    l: Limits,
    c: &dyn Fn() -> bool,
) -> Result<(Packet<'a>, usize)> {
    poll(c)?;
    check(b.len() <= l.bytes, Limit)?;
    let mut r = Input(b);
    let h = r.byte()?;
    let n = (h as usize & 3) + 1;
    let packet = if h & 128 == 0 {
        check(h & 0x58 == 0x40, Header)?;
        check(short_id <= 20, ConnectionId)?;
        Packet::Short {
            spin: h & 32 != 0,
            phase: h & 4 != 0,
            dst: r.take(short_id)?,
            number: r.take(n)?,
            payload: r.rest(),
        }
    } else {
        let version = u32::from_be_bytes(r.fixed()?);
        check(version <= 1, Header)?;
        let max = if version == 0 { 255 } else { 20 };
        let dst = r.cid(max)?;
        let src = r.cid(max)?;
        if version == 0 {
            let mut versions = vec![];
            check(!r.0.is_empty() && r.0.len() % 4 == 0, Header)?;
            while !r.0.is_empty() {
                poll(c)?;
                check(versions.len() < l.items, Limit)?;
                let v = u32::from_be_bytes(r.fixed()?);
                check(v != 0, Header)?;
                versions.push(v)
            }
            Packet::Versions {
                bits: h & 127,
                dst,
                src,
                versions,
            }
        } else {
            check(h & 64 != 0, Header)?;
            if h & 48 == 48 {
                check(r.0.len() > 16, Header)?;
                Packet::Retry {
                    bits: h & 15,
                    dst,
                    src,
                    token: r.take(r.0.len() - 16)?,
                    tag: r.fixed()?,
                }
            } else {
                check(h & 12 == 0, Header)?;
                let kind = match h & 48 {
                    0 => Long::Initial(r.blob()?),
                    16 => Long::ZeroRtt,
                    _ => Long::Handshake,
                };
                let mut body = Input(r.blob()?);
                Packet::Long {
                    kind,
                    dst,
                    src,
                    number: body.take(n)?,
                    payload: body.rest(),
                }
            }
        }
    };
    Ok((packet, b.len() - r.0.len()))
}
pub fn write_packet(p: &Packet, l: Limits, c: &dyn Fn() -> bool) -> Result<Vec<u8>> {
    poll(c)?;
    let mut w = Output::new(l);
    let size = |n: usize| {
        if (1..=4).contains(&n) {
            Ok(n as u8 - 1)
        } else {
            Err(Header)
        }
    };
    let mut short = 0;
    match *p {
        Packet::Versions {
            bits,
            dst,
            src,
            ref versions,
        } => {
            check(bits < 128, Header)?;
            check(versions.len() <= l.items, Limit)?;
            w.put(&[128 | bits, 0, 0, 0, 0])?;
            w.cid(dst)?;
            w.cid(src)?;
            for v in versions {
                poll(c)?;
                w.put(&v.to_be_bytes())?
            }
        }
        Packet::Retry {
            bits,
            dst,
            src,
            token,
            tag,
        } => {
            check(bits < 16, Header)?;
            w.put(&[240 | bits, 0, 0, 0, 1])?;
            w.cid(dst)?;
            w.cid(src)?;
            w.put(token)?;
            w.put(&tag)?
        }
        Packet::Long {
            kind,
            dst,
            src,
            number,
            payload,
        } => {
            let tag = match kind {
                Long::Initial(_) => 192,
                Long::ZeroRtt => 208,
                Long::Handshake => 224,
            };
            w.put(&[tag | size(number.len())?, 0, 0, 0, 1])?;
            w.cid(dst)?;
            w.cid(src)?;
            if let Long::Initial(t) = kind {
                w.blob(t)?
            }
            w.int(number.len() as u64 + payload.len() as u64)?;
            w.put(number)?;
            w.put(payload)?
        }
        Packet::Short {
            spin,
            phase,
            dst,
            number,
            payload,
        } => {
            short = dst.len();
            w.put(&[64 | 32 * spin as u8 | 4 * phase as u8 | size(number.len())?])?;
            w.put(dst)?;
            w.put(number)?;
            w.put(payload)?
        }
    }
    packet(&w.bytes, short, l, c)?;
    Ok(w.bytes)
}

/// Expand a truncated packet number relative to the next expected value.
pub fn expand_number(bytes: &[u8], expected: u64) -> Result<u64> {
    check((1..=4).contains(&bytes.len()) && expected <= MAX, Integer)?;
    let window = 1u64 << (8 * bytes.len());
    let half = window / 2;
    let low = bytes.iter().fold(0u64, |x, &b| (x << 8) | u64::from(b));
    let candidate = (expected & !(window - 1)) | low;
    Ok(
        if candidate + half <= expected && candidate + window <= MAX {
            candidate + window
        } else if candidate > expected + half && candidate >= window {
            candidate - window
        } else {
            candidate
        },
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    const L: Limits = Limits {
        bytes: 4096,
        items: 100,
        datagram: 100,
    };
    const C: &dyn Fn() -> bool = &|| false;
    #[test]
    fn rfc_integers() {
        for (b, n) in [
            (&[0x25][..], 37),
            (&[0x7b, 0xbd], 15293),
            (&[0x9d, 0x7f, 0x3e, 0x7d], 494878333),
            (
                &[0xc2, 0x19, 0x7c, 0x5e, 0xff, 0x14, 0xe8, 0x8c],
                151288809941952652,
            ),
        ] {
            assert_eq!(integer(b), Ok((n, b.len())));
            assert_eq!(varint(n).unwrap(), b);
            for j in 0..b.len() {
                assert_eq!(integer(&b[..j]), Err(Truncated))
            }
        }
        for n in [0, 63, 64, 16383, 16384, (1 << 30) - 1, 1 << 30, MAX] {
            assert_eq!(integer(&varint(n).unwrap()).unwrap().0, n)
        }
        assert_eq!(varint(MAX + 1), Err(Integer));
        assert_eq!(integer(&[64, 37]), Ok((37, 2)));
        assert_eq!(expand_number(&[0x9b, 0x32], 0xa82f30eb), Ok(0xa82f9b32));
    }
    #[test]
    fn every_frame() {
        use Frame::*;
        let all = vec![
            Padding,
            Ping,
            Ack {
                delay: 2,
                ranges: vec![(9, 10), (4, 5), (0, 1)],
                ecn: Some([1, 2, 3]),
            },
            Ack {
                delay: 0,
                ranges: vec![(0, 0)],
                ecn: None,
            },
            Reset(4, 1, 8),
            Stop(2, 0),
            Crypto(0, b"c"),
            Token(b"t"),
            MaxData(8),
            MaxStreamData(9, 1),
            MaxStreams(false, 4),
            MaxStreams(true, 5),
            DataBlocked(2),
            StreamBlocked(0, 1),
            StreamsBlocked(false, 0),
            StreamsBlocked(true, 3),
            NewId {
                sequence: 3,
                retire: 2,
                cid: b"id",
                token: [2; 16],
            },
            Retire(1),
            Challenge([1; 8]),
            Response([2; 8]),
            Close {
                code: 2,
                trigger: Some(6),
                reason: b"x",
            },
            Close {
                code: 1,
                trigger: None,
                reason: b"",
            },
            HandshakeDone,
            Datagram(true, b"hello"),
            Datagram(false, b"tail"),
        ];
        let b = write_frames(&all, L, C).unwrap();
        assert_eq!(frames(&b, L, C).unwrap(), all);
        for tag in 8..=15 {
            let fs = [Stream {
                id: 1,
                offset: (tag & 4 != 0).then_some(3),
                length: tag & 2 != 0,
                fin: tag & 1 != 0,
                data: b"abc",
            }];
            let b = write_frames(&fs, L, C).unwrap();
            assert_eq!(b[0], tag);
            assert_eq!(frames(&b, L, C).unwrap(), fs)
        }
        for i in 0..b.len() {
            let _ = frames(&b[..i], L, C);
        }
    }
    #[test]
    fn malformed() {
        for (b, e) in [
            (&[64, 1][..], FrameType),
            (&[31], FrameType),
            (&[2, 0, 0, 0, 1], Error::Ack),
            (&[2, 1, 0, 1, 0, 0, 0], Error::Ack),
            (&[7, 0], Length),
            (&[24, 1, 2], Protocol),
            (&[24, 1, 0, 0], ConnectionId),
            (&[49, 2, 1], Truncated),
            (&[18, 0xd0, 0, 0, 0, 0, 0, 0, 1], StreamLimit),
        ] {
            assert_eq!(frames(b, L, C), Err(e))
        }
        assert_eq!(frames(&[48], Limits { datagram: 0, ..L }, C), Err(Protocol));
        assert_eq!(frames(&[1], L, &|| true), Err(Cancelled));
        assert_eq!(frames(&[0, 1], Limits { items: 1, ..L }, C), Err(Limit))
    }
    #[test]
    fn transport() {
        let b = [1, 1, 0, 3, 2, 68, 176, 12, 0, 32, 1, 9, 31, 1, 255];
        let p = parameters(&b, Role::Client, L, C).unwrap();
        assert_eq!(
            parameters(
                &write_parameters(&p, Role::Client, L, C).unwrap(),
                Role::Client,
                L,
                C
            ),
            Ok(p)
        );
        for b in [
            &[3, 1, 0][..],
            &[10, 1, 21],
            &[11, 4, 128, 0, 64, 0],
            &[12, 1, 0],
            &[14, 1, 1],
            &[0, 0],
            &[4, 2, 0, 0],
        ] {
            assert_eq!(parameters(b, Role::Client, L, C), Err(Parameter))
        }
        assert_eq!(
            parameters(&[29, 0, 29, 0], Role::Server, L, C),
            Err(Duplicate)
        );
        let p = Parameters::from([(
            13,
            ParameterValue::Preferred {
                addresses: [0; 24],
                cid: b"id",
                token: [1; 16],
            },
        )]);
        assert!(write_parameters(&p, Role::Server, L, C).is_ok())
    }
    #[test]
    fn headers() {
        let mut ps = vec![
            Packet::Versions {
                bits: 1,
                dst: b"d",
                src: b"s",
                versions: vec![1, 2],
            },
            Packet::Retry {
                bits: 9,
                dst: b"d",
                src: b"s",
                token: b"x",
                tag: [2; 16],
            },
            Packet::Short {
                spin: true,
                phase: true,
                dst: b"d",
                number: &[1],
                payload: b"z",
            },
        ];
        for kind in [Long::Initial(b"tok"), Long::Handshake, Long::ZeroRtt] {
            ps.push(Packet::Long {
                kind,
                dst: b"d",
                src: b"s",
                number: &[0, 1],
                payload: b"a",
            })
        }
        for p in ps {
            let mut b = write_packet(&p, L, C).unwrap();
            let n = b.len();
            if matches!(p, Packet::Long { .. }) {
                b.push(1)
            }
            assert_eq!(packet(&b, 1, L, C).unwrap(), (p, n))
        }
        assert_eq!(packet(&[0x48], 0, L, C), Err(Header));
        assert_eq!(packet(&[192, 0, 0, 0, 1, 21], 0, L, C), Err(ConnectionId))
    }
    #[test]
    fn streams() {
        use stream::{Connection, Credit, Event::*, Receive, Send};
        let credit = Credit {
            connection: 10,
            local_bidi: 9,
            remote_bidi: 9,
            uni: 9,
            streams: [3, 2],
        };
        let mut s = Connection::new(Role::Client, credit, credit, L).unwrap();
        let data = ReceiveData {
            offset: 5,
            len: 3,
            fin: true,
        };
        s.event(1, data, C).unwrap();
        s.event(1, data, C).unwrap();
        assert_eq!(s.totals(), (0, 8));
        assert_eq!(s.states(1).unwrap().1, Some(Receive::SizeKnown));
        assert_eq!(s.event(1, PeerReset(9), C), Err(FinalSize));
        assert_eq!(s.event(3, PeerReset(3), C), Err(FlowControl));
        s.event(
            1,
            ReceiveData {
                offset: 0,
                len: 5,
                fin: false,
            },
            C,
        )
        .unwrap();
        s.event(1, Read, C).unwrap();
        s.grant(false, 11).unwrap();
        s.event(3, PeerReset(3), C).unwrap();
        s.event(3, Read, C).unwrap();
        assert_eq!(s.totals(), (0, 11));
        assert_eq!(s.event(2, data, C), Err(State));
        assert_eq!(s.event(11, data, C), Err(StreamLimit));
        s.event(
            0,
            SendData {
                offset: 0,
                len: 7,
                fin: true,
            },
            C,
        )
        .unwrap();
        s.event(
            0,
            Ack {
                offset: 4,
                len: 3,
                fin: true,
            },
            C,
        )
        .unwrap();
        s.event(
            0,
            Ack {
                offset: 0,
                len: 4,
                fin: false,
            },
            C,
        )
        .unwrap();
        assert_eq!(s.states(0).unwrap().0, Some(Send::DataReceived));
        assert_eq!(s.event(0, Reset, C), Err(State));
        s.event(2, Blocked, C).unwrap();
        s.event(2, StopSending, C).unwrap();
        s.event(2, ResetAck, C).unwrap();
        assert_eq!(s.states(2), Some((Some(Send::ResetReceived), None)));
        assert_eq!(s.event(0, Read, &|| true), Err(Cancelled))
    }
}

/// Cross-check connection IDs when the caller has the corresponding packet headers.
pub fn check_ids(
    p: &Parameters,
    sender: Role,
    initial: &[u8],
    original: &[u8],
    retry: Option<&[u8]>,
) -> Result<()> {
    use ParameterValue::Bytes;
    check(p.get(&15) == Some(&Bytes(initial)), Parameter)?;
    if sender == Role::Server {
        check(p.get(&0) == Some(&Bytes(original)), Parameter)?;
        check(p.get(&16).copied() == retry.map(Bytes), Parameter)?;
    }
    Ok(())
}
#[test]
fn authenticated_parameter_context() {
    let p = Parameters::from([
        (15, ParameterValue::Bytes(b"x")),
        (0, ParameterValue::Bytes(b"y")),
    ]);
    assert_eq!(check_ids(&p, Role::Server, b"x", b"y", None), Ok(()));
    assert_eq!(
        check_ids(&p, Role::Server, b"x", b"y", Some(b"z")),
        Err(Parameter)
    )
}
