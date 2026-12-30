//! STUN and TURN wire records, transaction arithmetic and ICE pair ordering.
#![allow(dead_code)]
use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
const COOKIE: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];
pub type Id = [u8; 12];
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Header,
    Length,
    Attribute,
    Address,
    Integrity,
    Fingerprint,
    Range,
    State,
    Limit,
    Cancelled,
}
type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub bytes: usize,
    pub count: usize,
    pub work: usize,
    pub cancel: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    fn step(&mut self) -> Result<()> {
        if (self.cancel)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(1).ok_or(Error::Limit)?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Request,
    Indication,
    Success,
    Failure,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub method: u16,
    pub class: Class,
    pub id: Id,
}
impl Header {
    fn kind(self) -> Result<u16> {
        let m = self.method;
        if m > 4095
            || matches!(m, 6 | 7) && self.class != Class::Indication
            || matches!(m, 3 | 4 | 8 | 9) && self.class == Class::Indication
        {
            return Err(Error::Header);
        }
        let c = self.class as u16;
        Ok(m & 15 | (m & 0x70) << 1 | (m & 0xf80) << 2 | (c & 1) << 4 | (c & 2) << 7)
    }
    pub fn matches(self, response: Header) -> bool {
        self.class == Class::Request
            && matches!(response.class, Class::Success | Class::Failure)
            && self.method == response.method
            && self.id == response.id
    }
}
pub trait Integrity {
    fn sign(&self, algorithm: u16, adjusted_prefix: &[u8], len: usize) -> Result<Vec<u8>>;
    fn verify(&self, algorithm: u16, adjusted_prefix: &[u8], tag: &[u8]) -> bool;
}
#[derive(Debug, PartialEq, Eq)]
pub enum Value<'a> {
    Address(IpAddr, u16),
    Text(&'a str),
    Number(u32),
    Tie(u64),
    Flag,
    Error(Option<u8>, u16, &'a str),
    Unknown(Vec<u16>),
    Algorithms(Vec<(u16, &'a [u8])>),
    Channel(u16),
    Family(u8),
    Transport(u8),
    Even(bool),
    Icmp(u8, u8, u32),
    Token(&'a [u8]),
    Data(&'a [u8]),
    Integrity(&'a [u8]),
    Fingerprint(u32),
    Extension(&'a [u8]),
}
#[derive(Debug)]
pub struct Attribute<'a> {
    pub kind: u16,
    pub value: Value<'a>,
    pub raw: &'a [u8],
    pub padding: &'a [u8],
}
#[derive(Debug)]
pub struct Message<'a> {
    pub header: Header,
    pub attributes: Vec<Attribute<'a>>,
    pub unknown_required: BTreeSet<u16>,
    pub verified: Vec<u16>,
}
fn read<const N: usize>(v: &[u8]) -> Result<[u8; N]> {
    v.try_into().map_err(|_| Error::Length)
}
fn short(v: &[u8]) -> Result<u16> {
    Ok(u16::from_be_bytes(read(v)?))
}
fn long(v: &[u8]) -> Result<u32> {
    Ok(u32::from_be_bytes(read(v)?))
}
fn fingerprint(data: &[u8], b: &mut Budget) -> Result<u32> {
    let mut crc = u32::MAX;
    for &x in data {
        b.step()?;
        crc ^= u32::from(x);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb88320
            } else {
                crc >> 1
            }
        }
    }
    Ok(!crc ^ 0x5354554e)
}
fn mask(v: &mut [u8], id: Id) {
    for (x, y) in v[2..4].iter_mut().zip(COOKIE) {
        *x ^= y
    }
    for (x, y) in v[4..].iter_mut().zip(COOKIE.into_iter().chain(id)) {
        *x ^= y
    }
}
pub fn address(ip: IpAddr, port: u16, xor: bool, id: Id) -> Vec<u8> {
    let mut v = vec![0, if ip.is_ipv4() { 1 } else { 2 }];
    v.extend(port.to_be_bytes());
    match ip {
        IpAddr::V4(x) => v.extend(x.octets()),
        IpAddr::V6(x) => v.extend(x.octets()),
    }
    if xor {
        mask(&mut v, id)
    }
    v
}
fn family(x: u8) -> Result<u8> {
    if matches!(x, 1 | 2) {
        Ok(x)
    } else {
        Err(Error::Address)
    }
}
fn string(v: &[u8], max: usize) -> Result<&str> {
    let s = std::str::from_utf8(v).map_err(|_| Error::Attribute)?;
    if s.chars().count() > max {
        return Err(Error::Length);
    }
    Ok(s)
}
fn channel(n: u16) -> Result<u16> {
    if (0x4000..=0x4fff).contains(&n) {
        Ok(n)
    } else {
        Err(Error::Range)
    }
}
fn value<'a>(k: u16, v: &'a [u8], id: Id, b: &mut Budget) -> Result<Value<'a>> {
    let n = v.len();
    let require = |ok: bool| if ok { Ok(()) } else { Err(Error::Length) };
    Ok(match k {
        1 | 0x12 | 0x16 | 0x20 | 0x8023 => {
            require(n == 8 || n == 20)?;
            let mut a = v.to_vec();
            if !matches!(k, 1 | 0x8023) {
                mask(&mut a, id)
            }
            let ip = match (a[1], n) {
                (1, 8) => IpAddr::from(read::<4>(&a[4..])?),
                (2, 20) => IpAddr::from(read::<16>(&a[4..])?),
                _ => return Err(Error::Address),
            };
            Value::Address(ip, short(&a[2..4])?)
        }
        6 => {
            require(n <= 508)?;
            Value::Text(string(v, 508)?)
        }
        0x14 | 0x15 | 0x8022 | 0x8003 => Value::Text(string(v, 127)?),
        8 | 0x1c => {
            require(if k == 8 {
                n == 20
            } else {
                (16..=32).contains(&n) && n % 4 == 0
            })?;
            Value::Integrity(v)
        }
        9 | 0x8001 => {
            require(n >= 4)?;
            let class = v[2] & 7;
            if !(3..=6).contains(&class) || v[3] > 99 {
                return Err(Error::Attribute);
            }
            Value::Error(
                if k == 9 { None } else { Some(family(v[0])?) },
                u16::from(class) * 100 + u16::from(v[3]),
                string(&v[4..], 127)?,
            )
        }
        10 => {
            require(n % 2 == 0)?;
            Value::Unknown(v.chunks_exact(2).map(short).collect::<Result<_>>()?)
        }
        0x0c => {
            require(n == 4)?;
            Value::Channel(channel(short(&v[..2])?)?)
        }
        0x0d | 0x24 => Value::Number(long(v)?),
        0x13 => Value::Data(v),
        0x17 | 0x8000 => {
            require(n == 4)?;
            Value::Family(family(v[0])?)
        }
        0x18 => {
            require(n == 1)?;
            Value::Even(v[0] & 128 != 0)
        }
        0x19 => {
            require(n == 4)?;
            Value::Transport(v[0])
        }
        0x1a | 0x25 => {
            require(n == 0)?;
            Value::Flag
        }
        0x1e | 0x22 => {
            require(n == if k == 0x22 { 8 } else { 32 })?;
            Value::Token(v)
        }
        0x1d | 0x8002 => {
            let mut list = vec![];
            let mut a = v;
            while !a.is_empty() {
                b.step()?;
                require(a.len() >= 4)?;
                let alg = short(&a[..2])?;
                let len = usize::from(short(&a[2..4])?);
                list.push((alg, a.get(4..4 + len).ok_or(Error::Length)?));
                if list.len() > b.count {
                    return Err(Error::Limit);
                }
                a = a.get(4 + len.next_multiple_of(4)..).ok_or(Error::Length)?
            }
            require(!list.is_empty() && (k != 0x1d || list.len() == 1))?;
            Value::Algorithms(list)
        }
        0x8004 => {
            require(n == 8)?;
            Value::Icmp(v[2], v[3], long(&v[4..])?)
        }
        0x8028 => Value::Fingerprint(long(v)?),
        0x8029 | 0x802a => Value::Tie(u64::from_be_bytes(read(v)?)),
        _ => Value::Extension(v),
    })
}
fn length(prefix: &mut [u8], end: usize) -> Result<()> {
    let len =
        u16::try_from(end.checked_sub(20).ok_or(Error::Length)?).map_err(|_| Error::Length)?;
    prefix[2..4].copy_from_slice(&len.to_be_bytes());
    Ok(())
}
pub fn parse<'a>(
    data: &'a [u8],
    integrity: Option<&dyn Integrity>,
    b: &mut Budget,
) -> Result<Message<'a>> {
    b.step()?;
    if data.len() > b.bytes {
        return Err(Error::Limit);
    }
    if data.len() < 20 || data[4..8] != COOKIE || data[0] & 192 != 0 {
        return Err(Error::Header);
    }
    if data.len() % 4 != 0 || usize::from(short(&data[2..4])?) + 20 != data.len() {
        return Err(Error::Length);
    }
    let t = short(&data[..2])?;
    let header = Header {
        method: t & 15 | (t >> 1) & 0x70 | (t >> 2) & 0xf80,
        class: [
            Class::Request,
            Class::Indication,
            Class::Success,
            Class::Failure,
        ][usize::from((t >> 4) & 1 | (t >> 7) & 2)],
        id: read(&data[8..20])?,
    };
    header.kind()?;
    let mut msg = Message {
        header,
        attributes: vec![],
        unknown_required: BTreeSet::new(),
        verified: vec![],
    };
    let mut start = 20;
    let mut auth = 0;
    while start < data.len() {
        b.step()?;
        if msg.attributes.len() >= b.count {
            return Err(Error::Limit);
        }
        let k = short(&data[start..start + 2])?;
        let n = usize::from(short(&data[start + 2..start + 4])?);
        let end = start + 4 + n;
        let next = start + 4 + n.next_multiple_of(4);
        if next > data.len() {
            return Err(Error::Length);
        }
        let raw = &data[start + 4..end];
        let v = value(k, raw, header.id, b)?;
        match v {
            Value::Integrity(tag) => {
                if auth >= k {
                    return Err(Error::Integrity);
                }
                auth = k;
                if let Some(check) = integrity {
                    let mut input = data[..start].to_vec();
                    length(&mut input, next)?;
                    if !check.verify(k, &input, tag) {
                        return Err(Error::Integrity);
                    }
                    msg.verified.push(k)
                }
            }
            Value::Fingerprint(crc) => {
                if next != data.len() || fingerprint(&data[..start], b)? != crc {
                    return Err(Error::Fingerprint);
                }
            }
            _ if auth != 0 => {
                start = next;
                continue;
            }
            Value::Extension(_) if k < 0x8000 => {
                msg.unknown_required.insert(k);
            }
            _ => {}
        }
        msg.attributes.push(Attribute {
            kind: k,
            value: v,
            raw,
            padding: &data[end..next],
        });
        start = next
    }
    Ok(msg)
}
pub enum Part<'a> {
    Raw(u16, &'a [u8]),
    Integrity(u16, usize),
    Fingerprint,
}
pub fn encode(
    header: Header,
    parts: &[Part],
    auth: Option<&dyn Integrity>,
    b: &mut Budget,
) -> Result<Vec<u8>> {
    if parts.len() > b.count || b.bytes < 20 {
        return Err(Error::Limit);
    }
    let mut out = header.kind()?.to_be_bytes().to_vec();
    out.extend([0, 0]);
    out.extend(COOKIE);
    out.extend(header.id);
    let mut previous = 0;
    for p in parts {
        b.step()?;
        let (k, n) = match p {
            Part::Raw(k, v) if !matches!(*k, 8 | 0x1c | 0x8028) && previous == 0 => (*k, v.len()),
            Part::Integrity(k, n)
                if (*k == 8 && *n == 20 || *k == 0x1c && (16..=32).contains(n) && n % 4 == 0)
                    && *k > previous =>
            {
                previous = *k;
                (*k, *n)
            }
            Part::Fingerprint if previous != 0x8028 => {
                previous = 0x8028;
                (0x8028, 4)
            }
            _ => return Err(Error::Attribute),
        };
        let len = u16::try_from(n).map_err(|_| Error::Length)?;
        let end = out.len() + 4 + n.next_multiple_of(4);
        if end > b.bytes {
            return Err(Error::Limit);
        }
        length(&mut out, end)?;
        let v = match p {
            Part::Raw(_, x) => {
                value(k, x, header.id, b)?;
                x.to_vec()
            }
            Part::Integrity(..) => auth.ok_or(Error::Integrity)?.sign(k, &out, n)?,
            Part::Fingerprint => fingerprint(&out, b)?.to_be_bytes().to_vec(),
        };
        if v.len() != n {
            return Err(Error::Integrity);
        }
        out.extend(k.to_be_bytes());
        out.extend(len.to_be_bytes());
        out.extend(v);
        out.resize(end, 0)
    }
    Ok(out)
}
pub fn channel_data(data: &[u8], stream: bool, b: &mut Budget) -> Result<(u16, usize, usize)> {
    b.step()?;
    if data.len() < 4 {
        return Err(Error::Length);
    }
    let n = usize::from(short(&data[2..4])?);
    let used = 4 + if stream { n.next_multiple_of(4) } else { n };
    if used > data.len() || used > b.bytes {
        return Err(Error::Length);
    }
    Ok((channel(short(&data[..2])?)?, n, used))
}
#[derive(Debug)]
pub struct Timer {
    pub deadline: u64,
    pub sent: u8,
    pub rto: u64,
    pub attempts: u8,
    pub final_factor: u32,
}
#[derive(PartialEq, Eq, Debug)]
pub enum Action {
    Wait,
    Send,
    Timeout,
}
impl Timer {
    pub fn default_at(start_ms: u64) -> Self {
        Self {
            deadline: start_ms,
            sent: 0,
            rto: 500,
            attempts: 7,
            final_factor: 16,
        }
    }
    pub fn poll(&mut self, now: u64) -> Result<Action> {
        if now < self.deadline {
            return Ok(Action::Wait);
        }
        if self.sent >= self.attempts {
            return Ok(Action::Timeout);
        }
        let factor = if self.sent + 1 == self.attempts {
            u64::from(self.final_factor)
        } else {
            1u64.checked_shl(self.sent.into()).ok_or(Error::Range)?
        };
        let delay = self
            .rto
            .checked_mul(factor)
            .filter(|&n| n != 0)
            .ok_or(Error::Range)?;
        self.deadline = now.checked_add(delay).ok_or(Error::Range)?;
        self.sent += 1;
        Ok(Action::Send)
    }
}
pub fn priority(kind: u8, local: u16, component: u16) -> Result<u32> {
    if kind > 126 || !(1..=256).contains(&component) {
        return Err(Error::Range);
    }
    let n = u32::from(kind) << 24 | u32::from(local) << 8 | u32::from(256 - component);
    if n == 0 {
        return Err(Error::Range);
    }
    Ok(n)
}
pub fn pair_priority(controlling: u32, controlled: u32) -> Result<u64> {
    let lo = controlling.min(controlled);
    let hi = controlling.max(controlled);
    if lo == 0 || hi > 0x7fffffff {
        return Err(Error::Range);
    }
    Ok((u64::from(lo) << 32) + 2 * u64::from(hi) + u64::from(controlling > controlled))
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Host,
    ServerReflexive,
    PeerReflexive,
    Relayed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Foundation {
    pub kind: Kind,
    pub base: IpAddr,
    pub server: Option<IpAddr>,
    pub protocol: u8,
}
pub fn foundations(input: &[Foundation], b: &mut Budget) -> Result<Vec<usize>> {
    if input.len() > b.count {
        return Err(Error::Limit);
    }
    let mut map = BTreeMap::new();
    let mut ids = vec![];
    for &mut_key in input {
        b.step()?;
        let mut key = mut_key;
        if key.kind == Kind::Host {
            key.server = None
        }
        let n = map.len();
        ids.push(*map.entry(key).or_insert(n))
    }
    Ok(ids)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Frozen,
    Waiting,
    InProgress,
    Succeeded,
    Failed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Running,
    Completed,
    Failed,
}
#[derive(Debug, Clone)]
pub struct Pair {
    pub component: u16,
    pub foundation: (usize, usize),
    pub priority: u64,
    pub state: State,
    pub nominated: bool,
}
#[derive(Debug)]
pub struct Checklist {
    pub pairs: Vec<Pair>,
}
impl Checklist {
    pub fn new(mut pairs: Vec<Pair>, b: &mut Budget) -> Result<Self> {
        if pairs.len() > b.count {
            return Err(Error::Limit);
        }
        let mut sorted = BTreeMap::new();
        for (i, mut p) in pairs.drain(..).enumerate() {
            b.step()?;
            if !(1..=256).contains(&p.component) {
                return Err(Error::Range);
            }
            p.state = State::Frozen;
            p.nominated = false;
            sorted.insert((std::cmp::Reverse(p.priority), i), p);
        }
        let mut best = BTreeMap::new();
        for p in sorted.into_values() {
            b.step()?;
            let i = pairs.len();
            let entry = best.entry(p.foundation).or_insert((p.component, i));
            if p.component < entry.0 {
                *entry = (p.component, i)
            }
            pairs.push(p)
        }
        for (_, i) in best.into_values() {
            b.step()?;
            pairs[i].state = State::Waiting
        }
        Ok(Self { pairs })
    }
    pub fn next(&mut self, b: &mut Budget) -> Result<Option<usize>> {
        let mut frozen = None;
        let mut busy = BTreeSet::new();
        for (i, p) in self.pairs.iter().enumerate() {
            b.step()?;
            if p.state == State::Waiting {
                return Ok(Some(i));
            }
            if p.state == State::InProgress {
                busy.insert(p.foundation);
            }
        }
        for (i, p) in self.pairs.iter().enumerate() {
            b.step()?;
            if p.state == State::Frozen && !busy.contains(&p.foundation) {
                frozen = Some(i);
                break;
            }
        }
        if let Some(i) = frozen {
            self.pairs[i].state = State::Waiting
        }
        Ok(frozen)
    }
    pub fn update(&mut self, i: usize, state: State, b: &mut Budget) -> Result<()> {
        use State::*;
        let p = self.pairs.get(i).ok_or(Error::Range)?;
        if !matches!(
            (p.state, state),
            (Frozen | Failed | InProgress, Waiting)
                | (Waiting, InProgress)
                | (InProgress, Succeeded | Failed)
        ) {
            return Err(Error::State);
        }
        let f = p.foundation;
        let mut thaw = vec![];
        if state == Succeeded {
            for (j, q) in self.pairs.iter().enumerate() {
                b.step()?;
                if q.foundation == f && q.state == Frozen {
                    thaw.push(j)
                }
            }
        }
        self.pairs[i].state = state;
        for j in thaw {
            self.pairs[j].state = Waiting
        }
        Ok(())
    }
    pub fn nominate(&mut self, i: usize) -> Result<()> {
        let p = self.pairs.get_mut(i).ok_or(Error::Range)?;
        if p.state != State::Succeeded {
            return Err(Error::State);
        }
        p.nominated = true;
        Ok(())
    }
    pub fn status(&self, b: &mut Budget) -> Result<Status> {
        let mut states = BTreeMap::new();
        for p in &self.pairs {
            b.step()?;
            let v = states.entry(p.component).or_insert((false, false));
            v.0 |= p.nominated && p.state == State::Succeeded;
            v.1 |= p.state != State::Failed
        }
        Ok(if states.is_empty() || states.values().any(|v| !v.1) {
            Status::Failed
        } else if states.values().all(|v| v.0) {
            Status::Completed
        } else {
            Status::Running
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            bytes: 5000,
            count: 60,
            work: 50000,
            cancel: &|| false,
        }
    }
    fn h() -> Header {
        Header {
            method: 1,
            class: Class::Request,
            id: [7; 12],
        }
    }
    #[test]
    fn binding_vector() {
        let mut v = vec![0, 1, 0, 88];
        v.extend(COOKIE);
        v.extend([
            0xb7, 0xe7, 0xa7, 1, 0xbc, 0x34, 0xd6, 0x86, 0xfa, 0x87, 0xdf, 0xae,
        ]);
        v.extend([128, 34, 0, 16]);
        v.extend(b"STUN test client");
        v.extend([
            0, 36, 0, 4, 110, 0, 1, 255, 128, 41, 0, 8, 0x93, 0x2f, 0xf9, 0xb1, 0x51, 0x26, 0x3b,
            0x36, 0, 6, 0, 9,
        ]);
        v.extend(b"evtj:h6vY   ");
        v.extend([
            0, 8, 0, 20, 0x9a, 0xea, 0xa7, 12, 0xbf, 0xd8, 0xcb, 0x56, 0x78, 0x1e, 0xf2, 0xb5,
            0xb2, 0xd3, 0xf2, 0x49, 0xc1, 0xb5, 0x71, 0xa2, 128, 40, 0, 4, 0xe5, 0x7a, 0x3b, 0xcf,
        ]);
        let m = parse(&v, None, &mut b()).unwrap();
        assert!(m.verified.is_empty());
        assert_eq!(m.attributes[3].padding, b"   ");
        v[28] ^= 1;
        assert_eq!(parse(&v, None, &mut b()).unwrap_err(), Error::Fingerprint)
    }
    struct Probe;
    impl Integrity for Probe {
        fn sign(&self, _: u16, p: &[u8], n: usize) -> Result<Vec<u8>> {
            assert_eq!(usize::from(short(&p[2..4])?) + 20, p.len() + 4 + n);
            Ok(vec![p[3]; n])
        }
        fn verify(&self, k: u16, p: &[u8], tag: &[u8]) -> bool {
            self.sign(k, p, tag.len()).unwrap() == tag
        }
    }
    #[test]
    fn integrity_boundaries_and_match() {
        let header = Header {
            method: 0xb21,
            ..h()
        };
        let mut v = encode(
            header,
            &[
                Part::Raw(6, b"abc"),
                Part::Integrity(8, 20),
                Part::Integrity(28, 32),
                Part::Fingerprint,
            ],
            Some(&Probe),
            &mut b(),
        )
        .unwrap();
        let m = parse(&v, Some(&Probe), &mut b()).unwrap();
        assert_eq!(m.header, header);
        assert_eq!(m.verified, [8, 28]);
        assert!(header.matches(Header {
            class: Class::Success,
            ..header
        }));
        assert!(!header.matches(h()));
        v[32] ^= 1;
        assert_eq!(
            parse(&v, Some(&Probe), &mut b()).unwrap_err(),
            Error::Integrity
        )
    }
    #[test]
    fn address_and_turn() {
        for ip in ["192.0.2.1", "2001:db8::7"] {
            let ip = ip.parse().unwrap();
            let a = address(ip, 3478, true, h().id);
            let v = encode(
                h(),
                &[
                    Part::Raw(0x20, &a),
                    Part::Raw(0x12, &a),
                    Part::Raw(0x16, &a),
                    Part::Raw(9, b"\0\0\x04\0Bad Request"),
                    Part::Raw(0x7777, &[]),
                    Part::Raw(0x8002, &[0, 1, 0, 0, 0, 2, 0, 0]),
                ],
                None,
                &mut b(),
            )
            .unwrap();
            let m = parse(&v, None, &mut b()).unwrap();
            assert_eq!(m.attributes[0].value, Value::Address(ip, 3478));
            assert_eq!(
                m.attributes[3].value,
                Value::Error(None, 400, "Bad Request")
            );
            assert!(m.unknown_required.contains(&0x7777))
        }
        assert_eq!(
            channel_data(&[64, 0, 0, 1, 7, 0, 0, 0], true, &mut b()),
            Ok((16384, 1, 8))
        )
    }
    #[test]
    fn retransmission_example() {
        let mut t = Timer::default_at(0);
        for n in [0, 500, 1500, 3500, 7500, 15500, 31500] {
            assert_eq!(t.deadline, n);
            assert_eq!(t.poll(n), Ok(Action::Send))
        }
        assert_eq!(t.poll(39499), Ok(Action::Wait));
        assert_eq!(t.poll(39500), Ok(Action::Timeout));
        assert_eq!(
            Timer::default_at(u64::MAX).poll(u64::MAX),
            Err(Error::Range)
        )
    }
    #[test]
    fn pair_order_and_foundation() {
        assert_eq!(priority(126, 65535, 1), Ok(2130706431));
        assert_eq!(
            pair_priority(7, 3).unwrap(),
            pair_priority(3, 7).unwrap() + 1
        );
        let k = Foundation {
            kind: Kind::Host,
            base: IpAddr::from([127, 0, 0, 1]),
            server: None,
            protocol: 17,
        };
        assert_eq!(
            foundations(&[k, Foundation { protocol: 6, ..k }, k], &mut b()).unwrap(),
            [0, 1, 0]
        );
        let p = |component, priority| Pair {
            component,
            priority,
            foundation: (1, 1),
            state: State::Frozen,
            nominated: false,
        };
        let mut c = Checklist::new(vec![p(1, 2), p(2, 3)], &mut b()).unwrap();
        assert_eq!(c.next(&mut b()), Ok(Some(1)));
        assert_eq!(c.nominate(0), Err(Error::State));
        for i in [1, 0] {
            c.update(i, State::InProgress, &mut b()).unwrap();
            c.update(i, State::Succeeded, &mut b()).unwrap();
            c.nominate(i).unwrap()
        }
        assert_eq!(c.status(&mut b()), Ok(Status::Completed))
    }
    #[test]
    fn bad_lengths_and_limits() {
        for (k, n) in [
            (1, 4),
            (0x18, 0),
            (0x19, 1),
            (0x802a, 9),
            (0x20, 20),
            (9, 3),
            (10, 3),
            (0x1e, 31),
            (0x8004, 1),
        ] {
            assert!(encode(h(), &[Part::Raw(k, &vec![0; n])], None, &mut b()).is_err())
        }
        assert!(parse(&[0; 20], None, &mut b()).is_err());
        assert!(priority(127, 0, 1).is_err());
        assert_eq!(
            parse(
                &[],
                None,
                &mut Budget {
                    cancel: &|| true,
                    ..b()
                }
            )
            .unwrap_err(),
            Error::Cancelled
        );
        assert_eq!(
            encode(
                h(),
                &[Part::Fingerprint],
                None,
                &mut Budget { count: 0, ..b() }
            )
            .unwrap_err(),
            Error::Limit
        )
    }
}
