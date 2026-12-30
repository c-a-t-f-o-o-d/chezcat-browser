//! Each profile owns a local shed and one session shed per traversable.
#![allow(dead_code)]
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    Opaque(u128),
    /// Canonical URL scheme, serialized host and normalized port.
    Tuple {
        scheme: String,
        host: String,
        port: Option<u16>,
    },
}
#[derive(Clone, Copy)]
pub enum Environment<'a> {
    Settings(&'a Origin),
    CreationUrl(&'a Origin),
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key(Origin);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Opaque,
    Disabled,
    Limit,
    Endpoint,
    Quota,
    Overflow,
    Cancelled,
    Session,
}
pub type Result<T> = std::result::Result<T, Error>;
pub fn check(stop: &dyn Fn() -> bool) -> Result<()> {
    if stop() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}
impl Key {
    pub fn non_storage(env: Environment<'_>, max: usize, stop: &dyn Fn() -> bool) -> Result<Self> {
        check(stop)?;
        let (Environment::Settings(o) | Environment::CreationUrl(o)) = env;
        if let Origin::Tuple { scheme, host, .. } = o {
            if scheme.len().checked_add(host.len()).is_none_or(|n| n > max) {
                return Err(Error::Limit);
            }
        }
        Ok(Self(o.clone()))
    }
    pub fn obtain(
        env: Environment<'_>,
        enabled: bool,
        max: usize,
        stop: &dyn Fn() -> bool,
    ) -> Result<Self> {
        let k = Self::non_storage(env, max, stop)?;
        k.allowed()?;
        if !enabled {
            return Err(Error::Disabled);
        }
        Ok(k)
    }
    pub fn origin(&self) -> &Origin {
        &self.0
    }
    pub fn allowed(&self) -> Result<()> {
        match self.0 {
            Origin::Opaque(_) => Err(Error::Opaque),
            _ => Ok(()),
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Local,
    Session,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Endpoint {
    Caches,
    IndexedDb,
    LocalStorage,
    ServiceWorkerRegistrations,
    SessionStorage,
}
impl Endpoint {
    pub fn kind(self) -> Kind {
        if self == Self::SessionStorage {
            Kind::Session
        } else {
            Kind::Local
        }
    }
    pub fn recommended_bytes(self) -> Option<u64> {
        matches!(self, Self::LocalStorage | Self::SessionStorage).then_some(5 * 1024 * 1024)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    BestEffort,
    Persistent,
}
#[derive(Clone, Copy)]
pub struct Persistence {
    pub granted: bool,
    pub internal_error: bool,
}
pub fn persist(mode: Mode, f: Persistence) -> bool {
    !f.internal_error && (mode == Mode::Persistent || f.granted)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Estimate {
    pub usage: u64,
    pub quota: u64,
}
impl Estimate {
    pub fn change(self, old: u64, new: u64) -> Result<Self> {
        let usage = self
            .usage
            .checked_sub(old)
            .and_then(|n| n.checked_add(new))
            .ok_or(Error::Overflow)?;
        if usage > self.quota {
            return Err(Error::Quota);
        }
        Ok(Self { usage, ..self })
    }
}
#[derive(Clone, Copy)]
pub struct Limits {
    pub shelves: usize,
    pub entries: usize,
    pub shelf_bytes: u64,
    pub shed_bytes: u64,
    pub web_bytes: u64,
}
#[derive(Clone, Default)]
pub struct Bottle {
    // The endpoint owns its payload and supplies the accounted size of each record.
    records: BTreeMap<u64, u64>,
    usage: u64,
    quota: Option<u64>,
}
impl Bottle {
    pub fn record(&self, id: u64) -> Option<u64> {
        self.records.get(&id).copied()
    }
    pub fn usage(&self) -> u64 {
        self.usage
    }
    pub fn quota(&self) -> Option<u64> {
        self.quota
    }
}
#[derive(Clone)]
pub struct Bucket {
    mode: Mode,
    bottles: BTreeMap<Endpoint, Bottle>,
}
impl Bucket {
    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn bottle(&self, e: Endpoint) -> Result<&Bottle> {
        self.bottles.get(&e).ok_or(Error::Endpoint)
    }
}
#[derive(Clone)]
pub struct Shelf {
    default: Bucket,
    estimate: Estimate,
}
impl Shelf {
    fn new(kind: Kind, limits: Limits) -> Self {
        use Endpoint::*;
        let mut bottles = BTreeMap::new();
        for e in [
            Caches,
            IndexedDb,
            LocalStorage,
            ServiceWorkerRegistrations,
            SessionStorage,
        ] {
            if e.kind() == kind {
                bottles.insert(
                    e,
                    Bottle {
                        quota: e.recommended_bytes().map(|_| limits.web_bytes),
                        ..Bottle::default()
                    },
                );
            }
        }
        Self {
            default: Bucket {
                mode: Mode::BestEffort,
                bottles,
            },
            estimate: Estimate {
                usage: 0,
                quota: limits.shelf_bytes,
            },
        }
    }
    pub fn bucket(&self, name: &str) -> Option<&Bucket> {
        (name == "default").then_some(&self.default)
    }
    pub fn estimate(&self) -> Estimate {
        self.estimate
    }
}
pub struct Shed {
    kind: Kind,
    limits: Limits,
    shelves: BTreeMap<Key, Shelf>,
    total: Estimate,
}
impl Shed {
    pub fn new(kind: Kind, limits: Limits) -> Self {
        Self {
            kind,
            limits,
            shelves: BTreeMap::new(),
            total: Estimate {
                usage: 0,
                quota: limits.shed_bytes,
            },
        }
    }
    pub fn estimate(&self) -> Estimate {
        self.total
    }
    pub fn shelf(&self, k: &Key) -> Option<&Shelf> {
        self.shelves.get(k)
    }
    fn acquire(&mut self, k: &Key, stop: &dyn Fn() -> bool) -> Result<&mut Shelf> {
        check(stop)?;
        k.allowed()?;
        if self.shelves.len() >= self.limits.shelves && !self.shelves.contains_key(k) {
            return Err(Error::Limit);
        }
        Ok(self
            .shelves
            .entry(k.clone())
            .or_insert_with(|| Shelf::new(self.kind, self.limits)))
    }
    pub fn obtain(&mut self, k: &Key, stop: &dyn Fn() -> bool) -> Result<&Shelf> {
        Ok(self.acquire(k, stop)?)
    }
    pub fn request(&mut self, k: &Key, f: Persistence, stop: &dyn Fn() -> bool) -> Result<bool> {
        if self.kind == Kind::Session {
            return Err(Error::Session);
        }
        let shelf = self.acquire(k, stop)?;
        let ok = persist(shelf.default.mode, f);
        if ok {
            shelf.default.mode = Mode::Persistent
        }
        Ok(ok)
    }
    pub fn revoke(&mut self, k: &Key, stop: &dyn Fn() -> bool) -> Result<()> {
        check(stop)?;
        if let Some(s) = self.shelves.get_mut(k) {
            s.default.mode = Mode::BestEffort
        }
        Ok(())
    }
    pub fn update(
        &mut self,
        k: &Key,
        e: Endpoint,
        id: u64,
        bytes: Option<u64>,
        stop: &dyn Fn() -> bool,
    ) -> Result<()> {
        check(stop)?;
        k.allowed()?;
        if self.kind != e.kind() {
            return Err(Error::Endpoint);
        }
        let fresh = Shelf::new(self.kind, self.limits);
        let shelf = self.shelves.get(k).unwrap_or(&fresh);
        let b = shelf.default.bottle(e)?;
        let old = b.record(id);
        if bytes == old {
            return Ok(());
        }
        if old.is_none() && b.records.len() >= self.limits.entries {
            return Err(Error::Limit);
        }
        let (before, after) = (old.unwrap_or(0), bytes.unwrap_or(0));
        let usage = Estimate {
            usage: b.usage,
            quota: b.quota.unwrap_or(u64::MAX),
        }
        .change(before, after)?
        .usage;
        let next = shelf.estimate.change(before, after)?;
        let total = self.total.change(before, after)?;
        let shelf = self.acquire(k, stop)?;
        let bottle = shelf.default.bottles.get_mut(&e).ok_or(Error::Endpoint)?;
        if let Some(n) = bytes {
            bottle.records.insert(id, n);
        } else {
            bottle.records.remove(&id);
        }
        bottle.usage = usage;
        shelf.estimate = next;
        self.total = total;
        Ok(())
    }
    pub fn clear(&mut self, k: &Key, pressure: bool, stop: &dyn Fn() -> bool) -> Result<bool> {
        check(stop)?;
        let Some(s) = self.shelves.get(k) else {
            return Ok(false);
        };
        if pressure && (self.kind != Kind::Local || s.default.mode == Mode::Persistent) {
            return Ok(false);
        }
        self.total = self.total.change(s.estimate.usage, 0)?;
        self.shelves.remove(k);
        Ok(true)
    }
    pub fn clone_session(&self, stop: &dyn Fn() -> bool) -> Result<Self> {
        check(stop)?;
        if self.kind != Kind::Session {
            return Err(Error::Session);
        }
        let mut result = Self::new(Kind::Session, self.limits);
        for (k, s) in &self.shelves {
            result.obtain(k, stop)?;
            for (&id, &n) in &s.default.bottle(Endpoint::SessionStorage)?.records {
                result.update(k, Endpoint::SessionStorage, id, Some(n), stop)?;
            }
        }
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use Endpoint::*;
    const L: Limits = Limits {
        shelves: 2,
        entries: 2,
        shelf_bytes: 20,
        shed_bytes: 24,
        web_bytes: 10,
    };
    fn origin(n: u16) -> Origin {
        Origin::Tuple {
            scheme: "https".into(),
            host: "example.org".into(),
            port: Some(n),
        }
    }
    fn key(n: u16) -> Key {
        Key::obtain(Environment::Settings(&origin(n)), true, 100, &|| false).unwrap()
    }
    #[test]
    fn opaque_and_disabled() {
        let a = Origin::Opaque(1);
        let env = Environment::CreationUrl(&a);
        assert_eq!(Key::obtain(env, true, 0, &|| false), Err(Error::Opaque));
        assert_ne!(
            Key::non_storage(env, 0, &|| false),
            Key::non_storage(Environment::Settings(&Origin::Opaque(2)), 0, &|| false)
        );
        assert_eq!(
            Key::obtain(Environment::Settings(&origin(1)), false, 100, &|| false),
            Err(Error::Disabled)
        );
        assert_eq!(
            Key::non_storage(Environment::CreationUrl(&origin(1)), 100, &|| false),
            Ok(key(1))
        );
        assert_ne!(key(1), key(2));
        assert_eq!(Key::non_storage(env, 0, &|| true), Err(Error::Cancelled));
    }
    #[test]
    fn quotas_are_atomic() {
        let mut s = Shed::new(Kind::Local, L);
        let put = |s: &mut Shed, n, e, v| s.update(&key(n), e, 1, Some(v), &|| false);
        assert_eq!(put(&mut s, 1, LocalStorage, 11), Err(Error::Quota));
        assert!(s.shelf(&key(1)).is_none());
        put(&mut s, 1, LocalStorage, 10).unwrap();
        put(&mut s, 1, Caches, 10).unwrap();
        assert_eq!(put(&mut s, 1, Caches, 11), Err(Error::Quota));
        assert_eq!(put(&mut s, 2, IndexedDb, 5), Err(Error::Quota));
        put(&mut s, 2, IndexedDb, 4).unwrap();
        assert_eq!(s.estimate().usage, 24);
        put(&mut s, 1, Caches, 0).unwrap();
        assert_eq!(s.estimate().usage, 14);
        assert_eq!(put(&mut s, 3, Caches, 1), Err(Error::Limit));
        assert_eq!(put(&mut s, 3, SessionStorage, 1), Err(Error::Endpoint));
        assert_eq!(
            Estimate {
                usage: 1,
                quota: u64::MAX
            }
            .change(0, u64::MAX),
            Err(Error::Overflow)
        );
    }
    #[test]
    fn persistence_and_pressure() {
        let mut s = Shed::new(Kind::Local, L);
        let k = key(1);
        let f = Persistence {
            granted: true,
            internal_error: false,
        };
        assert!(!s
            .request(
                &k,
                Persistence {
                    internal_error: true,
                    ..f
                },
                &|| false
            )
            .unwrap());
        assert!(s.request(&k, f, &|| false).unwrap());
        assert!(s
            .request(
                &k,
                Persistence {
                    granted: false,
                    ..f
                },
                &|| false
            )
            .unwrap());
        assert!(!s.clear(&k, true, &|| false).unwrap());
        s.revoke(&k, &|| false).unwrap();
        assert!(s.clear(&k, true, &|| false).unwrap());
        assert!(matches!(s.clone_session(&|| false), Err(Error::Session)));
    }
    #[test]
    fn session_copy_is_independent() {
        let mut s = Shed::new(Kind::Session, L);
        let k = key(2);
        s.update(&k, SessionStorage, 0, Some(8), &|| false).unwrap();
        let copy = s.clone_session(&|| false).unwrap();
        s.clear(&k, false, &|| false).unwrap();
        let b = copy
            .shelf(&k)
            .unwrap()
            .bucket("default")
            .unwrap()
            .bottle(SessionStorage)
            .unwrap();
        assert_eq!(b.record(0), Some(8));
        assert_eq!(SessionStorage.recommended_bytes(), Some(5242880));
    }
}
