//! DNS wire messages, address-independent resolution and DNS over HTTPS bodies.
#![allow(dead_code)]
use crate::svcb;
use std::collections::BTreeSet;
pub const CONTENT_TYPE: &str = "application/dns-message";
#[derive(PartialEq, Eq, Debug)]
pub enum Error {
    Length,
    Name,
    Pointer,
    Cycle,
    Limit,
    Cancelled,
    Header,
    Question,
    Record,
    Opt,
    Truncated,
    Status(u16),
    Media,
    Service(svcb::Error),
}
type Result<T> = std::result::Result<T, Error>;
pub struct Limits<'a> {
    pub bytes: usize,
    pub items: usize,
    pub jumps: usize,
    pub aliases: usize,
    pub work: usize,
    pub supports: &'a dyn Fn(u16) -> bool,
    pub cancel: &'a dyn Fn() -> bool,
}
impl Limits<'_> {
    fn step(&mut self) -> Result<()> {
        if (self.cancel)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(1).ok_or(Error::Limit)?;
        Ok(())
    }
    fn size(&self, n: usize) -> Result<()> {
        if n > self.bytes.min(65535) {
            Err(Error::Limit)
        } else {
            Ok(())
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Name(Vec<Vec<u8>>);
impl Name {
    pub fn ascii(s: &str, b: &mut Limits) -> Result<Self> {
        b.step()?;
        if s == "." {
            return Ok(Self(vec![]));
        }
        if s.len() > 254 || !s.is_ascii() {
            return Err(Error::Name);
        }
        let mut v = vec![];
        let mut size = 1;
        for label in s.strip_suffix('.').unwrap_or(s).split('.') {
            b.step()?;
            size += 1 + label.len();
            if label.is_empty() || label.len() > 63 || size > 255 {
                return Err(Error::Name);
            }
            v.push(label.as_bytes().to_ascii_lowercase())
        }
        Ok(Self(v))
    }
    pub fn labels(&self) -> &[Vec<u8>] {
        &self.0
    }
    fn emit(&self, v: &mut Vec<u8>, b: &mut Limits) -> Result<()> {
        for x in &self.0 {
            b.step()?;
            v.push(x.len() as u8);
            v.extend(x)
        }
        v.push(0);
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub name: Name,
    pub kind: u16,
    pub class: u16,
}
pub struct Edns<'a> {
    pub payload: u16,
    pub flags: u16,
    pub options: &'a [(u16, &'a [u8])],
}
pub fn query(
    id: u16,
    q: &Question,
    recursive: bool,
    edns: Option<Edns>,
    b: &mut Limits,
) -> Result<Vec<u8>> {
    b.step()?;
    let mut v = id.to_be_bytes().to_vec();
    v.extend([
        u8::from(recursive),
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        u8::from(edns.is_some()),
    ]);
    q.name.emit(&mut v, b)?;
    v.extend(q.kind.to_be_bytes());
    v.extend(q.class.to_be_bytes());
    if let Some(e) = edns {
        if e.options.len() > b.items {
            return Err(Error::Limit);
        }
        v.extend([0, 0, 41]);
        v.extend(e.payload.max(512).to_be_bytes());
        v.extend([0, 0]);
        v.extend(e.flags.to_be_bytes());
        let p = v.len();
        v.extend([0, 0]);
        for &(k, data) in e.options {
            b.step()?;
            let n = u16::try_from(data.len()).map_err(|_| Error::Length)?;
            b.size(v.len() + 4 + data.len())?;
            v.extend(k.to_be_bytes());
            v.extend(n.to_be_bytes());
            v.extend(data)
        }
        let n = u16::try_from(v.len() - p - 2).map_err(|_| Error::Length)?;
        v[p..p + 2].copy_from_slice(&n.to_be_bytes())
    }
    b.size(v.len())?;
    Ok(v)
}
#[derive(Debug)]
pub enum Data<'a> {
    A([u8; 4]),
    Aaaa([u8; 16]),
    Cname(Name),
    Ns(Name),
    Soa {
        primary: Name,
        mailbox: Name,
        serial: u32,
        refresh: u32,
        retry: u32,
        expire: u32,
        minimum: u32,
    },
    Txt(Vec<&'a [u8]>),
    Mx(u16, Name),
    Srv(u16, u16, u16, Name),
    Opt {
        payload: u16,
        version: u8,
        flags: u16,
        options: Vec<(u16, &'a [u8])>,
    },
    Service(svcb::Record<'a>),
    Other(&'a [u8]),
}
#[derive(Debug)]
pub struct Record<'a> {
    pub name: Name,
    pub class: u16,
    pub kind: u16,
    pub ttl: u32,
    pub data: Data<'a>,
}
#[derive(Debug)]
pub struct Response<'a> {
    pub id: u16,
    pub flags: u16,
    pub rcode: u16,
    pub question: Option<Question>,
    pub answers: Vec<Record<'a>>,
    pub authority: Vec<Record<'a>>,
    pub additional: Vec<Record<'a>>,
}
struct Reader<'a> {
    wire: &'a [u8],
    p: usize,
    end: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .p
            .checked_add(n)
            .filter(|&x| x <= self.end)
            .ok_or(Error::Length)?;
        let v = &self.wire[self.p..end];
        self.p = end;
        Ok(v)
    }
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| Error::Length)
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.bytes()?))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.bytes()?))
    }
    fn name(&mut self, compress: bool, b: &mut Limits) -> Result<Name> {
        let mut labels = vec![];
        let mut r = Reader {
            wire: self.wire,
            p: self.p,
            end: self.end,
        };
        let mut size = 1;
        let mut seen = BTreeSet::new();
        let mut next = None;
        loop {
            b.step()?;
            let p = r.p;
            let n = usize::from(r.take(1)?[0]);
            if n == 0 {
                self.p = next.unwrap_or(r.p);
                return Ok(Name(labels));
            }
            if n >= 192 && compress {
                let offset = ((n & 63) << 8) | usize::from(r.take(1)?[0]);
                if offset < 12 || offset >= p {
                    return Err(Error::Pointer);
                }
                if !seen.insert(offset) {
                    return Err(Error::Cycle);
                }
                if seen.len() > b.jumps {
                    return Err(Error::Limit);
                }
                next.get_or_insert(r.p);
                r.p = offset;
                r.end = p;
                continue;
            }
            if n > 63 {
                return Err(Error::Name);
            }
            size += n + 1;
            if size > 255 {
                return Err(Error::Name);
            }
            labels.push(r.take(n)?.to_ascii_lowercase())
        }
    }
    fn rr(
        &mut self,
        section: usize,
        extended: &mut Option<u8>,
        b: &mut Limits,
    ) -> Result<Record<'a>> {
        let p = self.p;
        let name = self.name(true, b)?;
        let simple = self.p == p + 1;
        let kind = self.u16()?;
        let class = self.u16()?;
        let ttl = self.u32()?;
        let n = usize::from(self.u16()?);
        let start = self.p;
        let raw = self.take(n)?;
        let mut r = Reader {
            wire: self.wire,
            p: start,
            end: self.p,
        };
        let data = match kind {
            1 => Data::A(r.bytes()?),
            28 => Data::Aaaa(r.bytes()?),
            2 => Data::Ns(r.name(true, b)?),
            5 => Data::Cname(r.name(true, b)?),
            6 => Data::Soa {
                primary: r.name(true, b)?,
                mailbox: r.name(true, b)?,
                serial: r.u32()?,
                refresh: r.u32()?,
                retry: r.u32()?,
                expire: r.u32()?,
                minimum: r.u32()?,
            },
            15 => Data::Mx(r.u16()?, r.name(true, b)?),
            33 => Data::Srv(r.u16()?, r.u16()?, r.u16()?, r.name(false, b)?),
            16 => {
                let mut v = vec![];
                while r.p < r.end {
                    b.step()?;
                    if v.len() >= b.items {
                        return Err(Error::Limit);
                    }
                    let n = usize::from(r.take(1)?[0]);
                    v.push(r.take(n)?)
                }
                if v.is_empty() {
                    return Err(Error::Record);
                }
                Data::Txt(v)
            }
            41 => {
                if section != 2 || !simple || extended.replace((ttl >> 24) as u8).is_some() {
                    return Err(Error::Opt);
                }
                let mut options = vec![];
                while r.p < r.end {
                    b.step()?;
                    if options.len() >= b.items {
                        return Err(Error::Limit);
                    }
                    let k = r.u16()?;
                    let n = usize::from(r.u16()?);
                    options.push((k, r.take(n)?))
                }
                Data::Opt {
                    payload: class.max(512),
                    version: (ttl >> 16) as u8,
                    flags: ttl as u16,
                    options,
                }
            }
            64 | 65 => {
                let bytes = r.take(n)?;
                let v = svcb::parse(kind, bytes, b.bytes, b.items, b.supports, b.cancel).map_err(
                    |e| match e {
                        svcb::Error::Cancelled => Error::Cancelled,
                        svcb::Error::Limit => Error::Limit,
                        e => Error::Service(e),
                    },
                )?;
                Data::Service(v)
            }
            _ => Data::Other(r.take(raw.len())?),
        };
        if r.p != r.end {
            return Err(Error::Length);
        }
        Ok(Record {
            name,
            kind,
            class,
            ttl: if kind == 41 || ttl > 0x7fff_ffff {
                0
            } else {
                ttl
            },
            data,
        })
    }
}
pub fn response<'a>(
    wire: &'a [u8],
    expected: Option<(u16, &Question)>,
    b: &mut Limits,
) -> Result<Response<'a>> {
    b.step()?;
    b.size(wire.len())?;
    let mut r = Reader {
        wire,
        p: 0,
        end: wire.len(),
    };
    let id = r.u16()?;
    let flags = r.u16()?;
    if flags & 0xf840 != 0x8000 {
        return Err(Error::Header);
    }
    let counts = [r.u16()?, r.u16()?, r.u16()?, r.u16()?];
    if counts[0] > 1 {
        return Err(Error::Question);
    }
    let q = if counts[0] == 1 {
        Some(Question {
            name: r.name(true, b)?,
            kind: r.u16()?,
            class: r.u16()?,
        })
    } else {
        None
    };
    if let Some((want, question)) = expected {
        if id != want || q.as_ref() != Some(question) {
            return Err(Error::Question);
        }
    }
    let mut out = Response {
        id,
        flags,
        rcode: flags & 15,
        question: q,
        answers: vec![],
        authority: vec![],
        additional: vec![],
    };
    if out.truncated() {
        return Ok(out);
    }
    if counts[1..].iter().map(|&x| usize::from(x)).sum::<usize>() > b.items {
        return Err(Error::Limit);
    }
    let mut extended = None;
    for (j, dest) in [&mut out.answers, &mut out.authority, &mut out.additional]
        .into_iter()
        .enumerate()
    {
        for _ in 0..counts[j + 1] {
            b.step()?;
            dest.push(r.rr(j, &mut extended, b)?)
        }
    }
    out.rcode |= u16::from(extended.unwrap_or(0)) << 4;
    if r.p != wire.len() {
        return Err(Error::Length);
    }
    Ok(out)
}
pub struct Resolution<'a> {
    pub name: Name,
    pub records: Vec<&'a Record<'a>>,
    pub ttl: Option<u32>,
}
impl<'a> Response<'a> {
    pub fn truncated(&self) -> bool {
        self.flags & 512 != 0
    }
    pub fn resolve(&'a self, age: u32, b: &mut Limits) -> Result<Resolution<'a>> {
        if self.truncated() {
            return Err(Error::Truncated);
        }
        let q = self.question.as_ref().ok_or(Error::Question)?;
        let mut name = q.name.clone();
        let mut seen = BTreeSet::new();
        let mut ttl = u32::MAX;
        loop {
            b.step()?;
            if !seen.insert(name.clone()) {
                return Err(Error::Cycle);
            }
            if seen.len() - 1 > b.aliases {
                return Err(Error::Limit);
            }
            let mut alias = None;
            let mut records = vec![];
            for r in &self.answers {
                b.step()?;
                if r.name != name || r.class != q.class {
                    continue;
                }
                if r.kind == q.kind || q.kind == 255 {
                    ttl = ttl.min(r.ttl);
                    records.push(r)
                } else if let Data::Cname(n) = &r.data {
                    if alias.replace(n).is_some_and(|old| old != n) {
                        return Err(Error::Record);
                    }
                    ttl = ttl.min(r.ttl)
                }
            }
            if let Some(n) = alias {
                if !records.is_empty() {
                    return Err(Error::Record);
                }
                name = n.clone();
                continue;
            }
            let seconds = if self.rcode == 0 && !records.is_empty() {
                Some(ttl)
            } else if matches!(self.rcode, 0 | 3) {
                let mut negative = None;
                for r in &self.authority {
                    b.step()?;
                    if let Data::Soa { minimum, .. } = &r.data {
                        if q.class == r.class && name.0.ends_with(&r.name.0) {
                            negative = Some(negative.unwrap_or(ttl).min(r.ttl).min(*minimum))
                        }
                    }
                }
                negative
            } else {
                None
            };
            return Ok(Resolution {
                name,
                records,
                ttl: seconds.map(|n| n.saturating_sub(age)),
            });
        }
    }
}
pub struct Http<'a> {
    pub method: &'static str,
    pub parameter: Option<String>,
    pub body: &'a [u8],
    pub headers: Vec<(&'static str, &'static str)>,
}
pub fn doh<'a>(wire: &'a [u8], get: bool, b: &mut Limits) -> Result<Http<'a>> {
    b.step()?;
    b.size(wire.len())?;
    if wire.len() < 12 {
        return Err(Error::Length);
    }
    let mut headers = vec![("Accept", CONTENT_TYPE)];
    if !get {
        headers.push(("Content-Type", CONTENT_TYPE));
        return Ok(Http {
            method: "POST",
            parameter: None,
            body: wire,
            headers,
        });
    }
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut s = String::from("dns=");
    for v in wire.chunks(3) {
        b.step()?;
        let n = u32::from_be_bytes([
            0,
            v[0],
            v.get(1).copied().unwrap_or(0),
            v.get(2).copied().unwrap_or(0),
        ]);
        for i in 0..=v.len() {
            s.push(alphabet[((n >> (18 - 6 * i)) & 63) as usize] as char)
        }
    }
    Ok(Http {
        method: "GET",
        parameter: Some(s),
        body: &[],
        headers,
    })
}
pub fn doh_response<'a>(
    status: u16,
    media: &str,
    body: &'a [u8],
    id: u16,
    q: &Question,
    b: &mut Limits,
) -> Result<Response<'a>> {
    if !(200..300).contains(&status) {
        return Err(Error::Status(status));
    }
    if !media.trim().eq_ignore_ascii_case(CONTENT_TYPE) {
        return Err(Error::Media);
    }
    response(body, Some((id, q)), b)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Limits<'static> {
        Limits {
            bytes: 2000,
            items: 50,
            jumps: 8,
            aliases: 5,
            work: 20000,
            supports: &|_| true,
            cancel: &|| false,
        }
    }
    fn q(kind: u16) -> Question {
        Question {
            name: Name::ascii("www.example.com.", &mut b()).unwrap(),
            class: 1,
            kind,
        }
    }
    fn reply(kind: u16, answers: u8) -> Vec<u8> {
        let mut v = query(0, &q(kind), true, None, &mut b()).unwrap();
        v[2] = 129;
        v[3] = 128;
        v[7] = answers;
        v
    }
    fn rr(v: &mut Vec<u8>, name: &[u8], kind: u16, ttl: u32, data: &[u8]) {
        v.extend(name);
        v.extend(kind.to_be_bytes());
        v.extend([0, 1]);
        v.extend(ttl.to_be_bytes());
        v.extend((data.len() as u16).to_be_bytes());
        v.extend(data)
    }
    #[test]
    fn https_examples() {
        let wire = query(0, &q(1), true, None, &mut b()).unwrap();
        assert_eq!(
            doh(&wire, true, &mut b()).unwrap().parameter.unwrap(),
            "dns=AAABAAABAAAAAAAAA3d3dwdleGFtcGxlA2NvbQAAAQAB"
        );
        assert_eq!(doh(&wire, false, &mut b()).unwrap().body, wire);
        let mut v = reply(28, 1);
        let a = [32, 1, 13, 184, 171, 205, 0, 18, 0, 1, 0, 2, 0, 3, 0, 4];
        rr(&mut v, &[192, 12], 28, 3709, &a);
        let r = doh_response(200, CONTENT_TYPE, &v, 0, &q(28), &mut b()).unwrap();
        assert!(matches!(r.answers[0].data,Data::Aaaa(x)if x==a));
        assert_eq!(r.resolve(9, &mut b()).unwrap().ttl, Some(3700));
        assert_eq!(
            doh_response(500, CONTENT_TYPE, &v, 0, &q(28), &mut b()).unwrap_err(),
            Error::Status(500)
        );
        assert_eq!(
            doh_response(200, "text/plain", &v, 0, &q(28), &mut b()).unwrap_err(),
            Error::Media
        );
        assert_eq!(
            response(&v, Some((1, &q(28))), &mut b()).unwrap_err(),
            Error::Question
        )
    }
    #[test]
    fn cname_and_expiry() {
        let mut v = reply(1, 2);
        let other = [1, b'a', 192, 16];
        rr(&mut v, &[192, 12], 5, 60, &other);
        rr(&mut v, &other, 1, 300, &[192, 0, 2, 1]);
        let r = response(&v, None, &mut b()).unwrap();
        let a = r.resolve(80, &mut b()).unwrap();
        assert_eq!(a.ttl, Some(0));
        assert_eq!(a.records.len(), 1);
        assert_eq!(a.name, Name::ascii("A.example.COM", &mut b()).unwrap());
        assert!(matches!(
            r.resolve(0, &mut Limits { aliases: 0, ..b() }),
            Err(Error::Limit)
        ));
        let mut v = reply(1, 1);
        rr(&mut v, &[192, 12], 5, 60, &[192, 12]);
        assert!(matches!(
            response(&v, None, &mut b()).unwrap().resolve(0, &mut b()),
            Err(Error::Cycle)
        ))
    }
    #[test]
    fn soa_negative_cache() {
        let mut v = reply(1, 0);
        v[9] = 1;
        v[3] |= 3;
        let mut soa = vec![192, 16, 192, 16];
        soa.extend([0; 16]);
        soa.extend(100u32.to_be_bytes());
        rr(&mut v, &[192, 16], 6, 120, &soa);
        let r = response(&v, None, &mut b()).unwrap();
        assert_eq!(r.rcode, 3);
        assert_eq!(r.resolve(1, &mut b()).unwrap().ttl, Some(99))
    }
    #[test]
    fn service_and_opt() {
        let mut v = reply(65, 2);
        let data = [0, 1, 0, 0, 3, 0, 2, 1, 187];
        for t in [64, 65] {
            rr(&mut v, &[192, 12], t, 5, &data)
        }
        v[11] = 1;
        rr(&mut v, &[0], 41, 0x01008000, &[0, 12, 0, 2, 0, 0]);
        let r = response(&v, None, &mut b()).unwrap();
        assert_eq!(r.rcode, 16);
        assert!(matches!(&r.answers[1].data,Data::Service(s) if s.https&&s.port==Some(443)));
        assert!(matches!(
            r.additional[0].data,
            Data::Opt { flags: 32768, .. }
        ));
        let mut v = query(
            22,
            &q(1),
            false,
            Some(Edns {
                payload: 1232,
                flags: 0,
                options: &[(12, &[0, 0])],
            }),
            &mut b(),
        )
        .unwrap();
        v[2] = 128;
        assert_eq!(response(&v, None, &mut b()).unwrap().additional.len(), 1)
    }
    #[test]
    fn mail_service_text_and_ns() {
        let mut v = reply(255, 4);
        for (t, data) in [
            (15, &[0, 1, 192, 16][..]),
            (33, &[0, 1, 0, 2, 0, 53, 0]),
            (16, b"\x01a\0"),
            (2, &[192, 16]),
        ] {
            rr(&mut v, &[192, 12], t, 10, data)
        }
        assert_eq!(
            response(&v, None, &mut b())
                .unwrap()
                .resolve(0, &mut b())
                .unwrap()
                .records
                .len(),
            4
        )
    }
    #[test]
    fn bad_pointers_and_truncation() {
        let mut v = reply(1, 1);
        rr(&mut v, &[192, 33], 1, 1, &[0; 4]);
        assert_eq!(response(&v, None, &mut b()).unwrap_err(), Error::Pointer);
        v[2] |= 2;
        v.truncate(35);
        assert!(response(&v, None, &mut b()).unwrap().truncated());
        v[2] &= !2;
        v[34] = 12;
        assert!(response(&v, None, &mut b()).is_err());
        assert!(Name::ascii(&"x".repeat(64), &mut b()).is_err());
        assert!(Name::ascii("a..b", &mut b()).is_err());
        assert_eq!(
            response(
                &[],
                None,
                &mut Limits {
                    cancel: &|| true,
                    ..b()
                }
            )
            .unwrap_err(),
            Error::Cancelled
        )
    }
}
