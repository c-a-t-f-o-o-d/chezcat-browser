//! One store per profile. Strings preserve unpaired UTF-16 surrogates.
#![allow(dead_code)]
use crate::storage_key::{Environment, Key, Origin};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Area {
    Local,
    Session(u64),
}
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Namespace {
    pub origin: Key,
    pub area: Area,
}
pub type Text = Vec<u16>;
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Quota,
    Limit,
    Cancelled,
    Malformed,
    Security,
    Occupied,
}
type Result<T> = std::result::Result<T, Error>;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Limits {
    pub areas: usize,
    pub pairs: usize,
    pub bytes_per_area: usize,
    pub total_bytes: usize,
    pub wire_bytes: usize,
    pub recipients: usize,
    pub origin_bytes: usize,
    pub url_bytes: usize,
}
#[derive(Default, Clone, Debug, PartialEq, Eq)]
struct Map {
    pairs: Vec<(Text, Text)>,
    bytes: usize,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Store {
    limits: Limits,
    maps: BTreeMap<Namespace, Map>,
    used: usize,
}
pub struct Holder<'a> {
    pub id: u64,
    pub namespace: &'a Namespace,
    pub active: bool,
}
pub struct Source<'a> {
    pub holder: Holder<'a>,
    pub url: &'a str,
    pub others: &'a [Holder<'a>],
}
#[derive(Debug, Eq, PartialEq)]
pub struct Target {
    pub storage_area: u64,
    pub deferred: bool,
}
#[derive(Debug, Eq, PartialEq)]
pub struct Event {
    pub key: Option<Text>,
    pub old: Option<Text>,
    pub new: Option<Text>,
    pub url: String,
    pub targets: Vec<Target>,
}
pub enum Edit<'a> {
    Set(&'a [u16], &'a [u16]),
    Remove(&'a [u16]),
    Clear,
}
fn check(stop: &dyn Fn() -> bool) -> Result<()> {
    if stop() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}
fn size(k: &[u16], v: &[u16]) -> Result<usize> {
    k.len()
        .checked_add(v.len())
        .and_then(|n| n.checked_mul(2))
        .ok_or(Error::Quota)
}
impl Store {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            maps: BTreeMap::new(),
            used: 0,
        }
    }
    pub fn length(&self, n: &Namespace) -> usize {
        self.maps.get(n).map_or(0, |m| m.pairs.len())
    }
    pub fn key(&self, n: &Namespace, index: u32) -> Option<&[u16]> {
        Some(&self.maps.get(n)?.pairs.get(index as usize)?.0)
    }
    pub fn get(&self, n: &Namespace, k: &[u16], stop: &dyn Fn() -> bool) -> Result<Option<&[u16]>> {
        check(stop)?;
        if let Some(m) = self.maps.get(n) {
            for (key, value) in &m.pairs {
                check(stop)?;
                if k == key {
                    return Ok(Some(value));
                }
            }
        }
        Ok(None)
    }
    pub fn edit(
        &mut self,
        source: &Source<'_>,
        edit: Edit<'_>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<Event>> {
        check(stop)?;
        let n = source.holder.namespace;
        let Origin::Tuple { scheme, host, .. } = n.origin.origin() else {
            return Err(Error::Security);
        };
        if scheme.len().saturating_add(host.len()) > self.limits.origin_bytes {
            return Err(Error::Limit);
        }
        let original = self.maps.get(n);
        let before = original.map_or(0, |m| m.bytes);
        let (key, new) = match edit {
            Edit::Clear => (None, None),
            Edit::Remove(k) => (Some(k), None),
            Edit::Set(k, v) => (Some(k), Some(v)),
        };
        let mut index = None;
        let mut old = None;
        if let Some(k) = key {
            if let Some(m) = original {
                for (i, (name, value)) in m.pairs.iter().enumerate() {
                    check(stop)?;
                    if k == name {
                        index = Some(i);
                        old = Some(value.as_slice());
                        break;
                    }
                }
            }
            if old == new {
                return Ok(None);
            }
        } else if original.is_none() {
            return Ok(None);
        }
        let after = if let Some(k) = key {
            let removed = old.map_or(Ok(0), |v| size(k, v))?;
            let added = new.map_or(Ok(0), |v| size(k, v))?;
            before
                .checked_sub(removed)
                .and_then(|v| v.checked_add(added))
                .ok_or(Error::Quota)?
        } else {
            0
        };
        let total = self
            .used
            .checked_sub(before)
            .and_then(|v| v.checked_add(after))
            .ok_or(Error::Quota)?;
        if after > self.limits.bytes_per_area || total > self.limits.total_bytes {
            return Err(Error::Quota);
        }
        if (original.is_none() && self.maps.len() >= self.limits.areas)
            || (index.is_none() && new.is_some() && self.length(n) >= self.limits.pairs)
            || source.url.len() > self.limits.url_bytes
            || source.others.len() > self.limits.recipients
        {
            return Err(Error::Limit);
        }
        let mut seen = BTreeSet::new();
        let mut targets = vec![];
        for h in source.others {
            check(stop)?;
            if h.id != source.holder.id && h.namespace == n && seen.insert(h.id) {
                targets.push(Target {
                    storage_area: h.id,
                    deferred: !h.active,
                })
            }
        }
        let event = Event {
            key: key.map(<[_]>::to_vec),
            old: old.map(<[_]>::to_vec),
            new: new.map(<[_]>::to_vec),
            url: source.url.to_owned(),
            targets,
        };
        check(stop)?;
        match (key, new, index) {
            (Some(k), Some(v), i) => {
                let m = self.maps.entry(n.clone()).or_default();
                if let Some(i) = i {
                    m.pairs[i].1 = v.to_vec()
                } else {
                    m.pairs.push((k.to_vec(), v.to_vec()))
                }
                m.bytes = after;
            }
            (_, None, Some(i)) => {
                let m = self.maps.get_mut(n).ok_or(Error::Malformed)?;
                m.pairs.remove(i);
                m.bytes = after;
                if m.pairs.is_empty() {
                    self.maps.remove(n);
                }
            }
            _ => {
                self.maps.remove(n);
            }
        }
        self.used = total;
        Ok(Some(event))
    }
    pub fn clone_session(&mut self, from: u64, to: u64, stop: &dyn Fn() -> bool) -> Result<()> {
        check(stop)?;
        if from == to {
            return Err(Error::Occupied);
        }
        let mut staged = vec![];
        let mut total = self.used;
        for (ns, map) in &self.maps {
            check(stop)?;
            if ns.area == Area::Session(to) {
                return Err(Error::Occupied);
            }
            if ns.area != Area::Session(from) {
                continue;
            }
            if staged.len() >= self.limits.areas.saturating_sub(self.maps.len()) {
                return Err(Error::Limit);
            }
            total = total
                .checked_add(map.bytes)
                .filter(|&n| n <= self.limits.total_bytes)
                .ok_or(Error::Quota)?;
            let mut copy = Map {
                pairs: vec![],
                bytes: map.bytes,
            };
            for p in &map.pairs {
                check(stop)?;
                copy.pairs.push(p.clone())
            }
            staged.push((
                Namespace {
                    area: Area::Session(to),
                    origin: ns.origin.clone(),
                },
                copy,
            ));
        }
        self.maps.extend(staged);
        self.used = total;
        Ok(())
    }
}

struct Writer {
    data: Vec<u8>,
    max: usize,
}
impl Writer {
    fn add(&mut self, b: &[u8]) -> Result<()> {
        if b.len() > self.max.saturating_sub(self.data.len()) {
            return Err(Error::Limit);
        }
        self.data.try_reserve(b.len()).map_err(|_| Error::Limit)?;
        self.data.extend_from_slice(b);
        Ok(())
    }
    fn len(&mut self, n: usize) -> Result<()> {
        self.add(&u32::try_from(n).map_err(|_| Error::Limit)?.to_le_bytes())
    }
}
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or(Error::Malformed)?;
        self.0 = b;
        Ok(a)
    }
    fn num<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| Error::Malformed)
    }
    fn len(&mut self, max: usize) -> Result<usize> {
        let n = u32::from_le_bytes(self.num()?) as usize;
        if n > max {
            Err(Error::Limit)
        } else {
            Ok(n)
        }
    }
    fn string(&mut self, max: usize) -> Result<String> {
        let n = self.len(max)?;
        std::str::from_utf8(self.take(n)?)
            .map(str::to_owned)
            .map_err(|_| Error::Malformed)
    }
    fn text(&mut self, max: usize) -> Result<Text> {
        let n = self.len(max / 2)?;
        Ok(self
            .take(n * 2)?
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect())
    }
}
impl Store {
    pub fn encode(&self, stop: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        check(stop)?;
        let mut w = Writer {
            data: vec![],
            max: self.limits.wire_bytes,
        };
        w.add(b"WS1")?;
        w.len(self.maps.len())?;
        for (ns, m) in &self.maps {
            check(stop)?;
            let Origin::Tuple { scheme, host, port } = ns.origin.origin() else {
                return Err(Error::Security);
            };
            for s in [scheme, host] {
                w.len(s.len())?;
                w.add(s.as_bytes())?
            }
            match port {
                Some(p) => {
                    w.add(&[1])?;
                    w.add(&p.to_le_bytes())?
                }
                None => w.add(&[0])?,
            }
            match ns.area {
                Area::Local => w.add(&[0])?,
                Area::Session(id) => {
                    w.add(&[1])?;
                    w.add(&id.to_le_bytes())?
                }
            }
            w.len(m.pairs.len())?;
            for (k, v) in &m.pairs {
                for t in [k, v] {
                    check(stop)?;
                    w.len(t.len())?;
                    for u in t {
                        w.add(&u.to_le_bytes())?
                    }
                }
            }
        }
        Ok(w.data)
    }
    pub fn decode(data: &[u8], l: Limits, stop: &dyn Fn() -> bool) -> Result<Self> {
        check(stop)?;
        if data.len() > l.wire_bytes {
            return Err(Error::Limit);
        }
        let mut r = Reader(data);
        if r.take(3)? != b"WS1" {
            return Err(Error::Malformed);
        }
        let mut result = Self::new(l);
        for _ in 0..r.len(l.areas)? {
            check(stop)?;
            let scheme = r.string(l.origin_bytes)?;
            let host = r.string(l.origin_bytes - scheme.len())?;
            let port = match r.num()? {
                [0] => None,
                [1] => Some(u16::from_le_bytes(r.num()?)),
                _ => return Err(Error::Malformed),
            };
            let area = match r.num()? {
                [0] => Area::Local,
                [1] => Area::Session(u64::from_le_bytes(r.num()?)),
                _ => return Err(Error::Malformed),
            };
            let o = Origin::Tuple { scheme, host, port };
            let origin = Key::obtain(Environment::Settings(&o), true, l.origin_bytes, stop)
                .map_err(|_| Error::Cancelled)?;
            let ns = Namespace { origin, area };
            let count = r.len(l.pairs)?;
            if count == 0 || result.maps.contains_key(&ns) {
                return Err(Error::Malformed);
            }
            let mut m = Map::default();
            let mut seen = BTreeSet::new();
            for _ in 0..count {
                check(stop)?;
                let k = r.text(l.bytes_per_area)?;
                let v = r.text(l.bytes_per_area)?;
                if !seen.insert(k.clone()) {
                    return Err(Error::Malformed);
                }
                let n = size(&k, &v)?;
                m.bytes = m
                    .bytes
                    .checked_add(n)
                    .filter(|&n| n <= l.bytes_per_area)
                    .ok_or(Error::Quota)?;
                result.used = result
                    .used
                    .checked_add(n)
                    .filter(|&n| n <= l.total_bytes)
                    .ok_or(Error::Quota)?;
                m.pairs.push((k, v))
            }
            result.maps.insert(ns, m);
        }
        if !r.0.is_empty() {
            return Err(Error::Malformed);
        }
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const L: Limits = Limits {
        areas: 10,
        pairs: 5,
        bytes_per_area: 12,
        total_bytes: 24,
        wire_bytes: 1024,
        recipients: 8,
        origin_bytes: 40,
        url_bytes: 100,
    };
    fn ns(area: Area) -> Namespace {
        Namespace {
            area,
            origin: Key::obtain(
                Environment::Settings(&Origin::Tuple {
                    scheme: "https".into(),
                    host: "example.com".into(),
                    port: None,
                }),
                true,
                40,
                &|| false,
            )
            .unwrap(),
        }
    }
    fn src(n: &Namespace) -> Source<'_> {
        Source {
            holder: Holder {
                id: 1,
                namespace: n,
                active: true,
            },
            url: "https://example.com/a",
            others: &[],
        }
    }
    #[test]
    fn order_and_noops() {
        let n = ns(Area::Local);
        let mut s = Store::new(L);
        let mut apply = |e| s.edit(&src(&n), e, &|| false).unwrap();
        assert_eq!(apply(Edit::Clear), None);
        assert_eq!(apply(Edit::Remove(&[])), None);
        for k in [&[2][..], &[1]] {
            apply(Edit::Set(k, &[]));
        }
        assert_eq!(apply(Edit::Set(&[2], &[])), None);
        assert_eq!(apply(Edit::Set(&[2], &[1])).unwrap().old, Some(vec![]));
        assert_eq!(s.key(&n, 0), Some(&[2][..]));
        assert_eq!(s.key(&n, 2), None);
        let e = s
            .edit(&src(&n), Edit::Remove(&[2]), &|| false)
            .unwrap()
            .unwrap();
        assert_eq!(e.new, None);
        s.edit(&src(&n), Edit::Set(&[2], &[]), &|| false).unwrap();
        assert_eq!(s.key(&n, 1), Some(&[2][..]));
        let e = s.edit(&src(&n), Edit::Clear, &|| false).unwrap().unwrap();
        assert_eq!((e.key, e.old, e.new), (None, None, None))
    }
    #[test]
    fn routing_and_session_copy() {
        let a = ns(Area::Session(1));
        let b = ns(Area::Session(2));
        let l = ns(Area::Local);
        let mut s = Store::new(L);
        let other = |id, n| Holder {
            id,
            namespace: n,
            active: false,
        };
        let send = Source {
            others: &[other(1, &a), other(2, &a), other(3, &b), other(4, &l)],
            ..src(&a)
        };
        let e = s
            .edit(&send, Edit::Set(&[], &[0xd800]), &|| false)
            .unwrap()
            .unwrap();
        assert_eq!(
            e.targets,
            [Target {
                storage_area: 2,
                deferred: true
            }]
        );
        assert_eq!(e.url, send.url);
        s.clone_session(1, 2, &|| false).unwrap();
        assert_eq!(s.clone_session(1, 2, &|| false), Err(Error::Occupied));
        s.edit(&send, Edit::Clear, &|| false).unwrap();
        assert_eq!(s.get(&b, &[], &|| false), Ok(Some(&[0xd800][..])))
    }
    #[test]
    fn quota_cancel_and_wire() {
        let n = ns(Area::Local);
        let mut s = Store::new(L);
        s.edit(&src(&n), Edit::Set(&[0xd800], &[0xffff; 5]), &|| false)
            .unwrap();
        assert_eq!(
            s.edit(&src(&n), Edit::Set(&[], &[1]), &|| false),
            Err(Error::Quota)
        );
        assert_eq!(
            s.edit(&src(&n), Edit::Clear, &|| true),
            Err(Error::Cancelled)
        );
        let mut b = s.encode(&|| false).unwrap();
        assert_eq!(Store::decode(&b, L, &|| false), Ok(s));
        for i in 0..b.len() {
            assert!(Store::decode(&b[..i], L, &|| false).is_err())
        }
        assert_eq!(
            Store::decode(&b, Limits { areas: 0, ..L }, &|| false),
            Err(Error::Limit)
        );
        b.push(0);
        assert_eq!(Store::decode(&b, L, &|| false), Err(Error::Malformed));
        let mut s = Store::new(L);
        let o = Origin::Opaque(0);
        let a = Namespace {
            origin: Key::non_storage(Environment::Settings(&o), 0, &|| false).unwrap(),
            area: Area::Local,
        };
        assert_eq!(
            s.edit(&src(&a), Edit::Clear, &|| false),
            Err(Error::Security)
        )
    }
}
