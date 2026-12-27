//! Origin-private, memory-only storage. The caller supplies storage authority,
//! permission results, modification timestamps and a serial order of calls.
#![allow(dead_code)]

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

#[path = "private_file_system_directory.rs"]
pub mod directory;
#[path = "private_file_system_io.rs"]
pub mod io;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Type,
    TypeMismatch,
    InvalidState,
    InvalidModification,
    NoModificationAllowed,
    NotFound,
    NotAllowed,
    DataClone,
    Security,
    QuotaExceeded,
    Abort,
    Unknown,
    NotReadable,
    Cancelled,
    Limit,
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Directory, File }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access { QueryRead, RequestReadWrite, QueryReadWrite }

#[derive(Clone, Copy)]
pub enum Permission { Granted, Denied(Option<Error>), Failed }

#[derive(Clone, Copy)]
pub struct Limits {
    pub partitions: usize,
    pub key_bytes: usize,
    pub entries: usize,
    pub depth: usize,
    pub name_bytes: usize,
    pub path_bytes: usize,
    pub file_bytes: usize,
    pub quota: usize,
    pub open_files: usize,
    pub staged_bytes: usize,
    pub seen_names: usize,
}

pub struct Work<'a> {
    remaining: usize,
    stop: &'a dyn Fn() -> bool,
    permission: &'a dyn Fn(Access) -> Permission,
    modified_ms: i64,
}

impl<'a> Work<'a> {
    pub fn new(remaining: usize, stop: &'a dyn Fn() -> bool,
        permission: &'a dyn Fn(Access) -> Permission, modified_ms: i64) -> Self
    {
        Self { remaining, stop, permission, modified_ms }
    }

    fn charge(&mut self, n: usize) -> Result<()> {
        if (self.stop)() { return Err(Error::Cancelled); }
        self.remaining = self.remaining.checked_sub(n).ok_or(Error::Limit)?;
        Ok(())
    }

    fn check(&mut self, access: Access) -> Result<()> {
        self.charge(1)?;
        match (self.permission)(access) {
            Permission::Granted => Ok(()),
            Permission::Denied(e) => Err(e.unwrap_or(Error::NotAllowed)),
            Permission::Failed => Err(Error::Unknown),
        }
    }
}

fn sum(a: usize, b: usize) -> Result<usize> { a.checked_add(b).ok_or(Error::Limit) }

#[derive(Clone)]
pub struct Handle {
    root: Rc<()>,
    path: Vec<String>,
    kind: Kind,
}

impl Handle {
    pub fn kind(&self) -> Kind { self.kind }

    pub fn name(&self) -> &str { self.path.last().map_or("", String::as_str) }

    pub fn same_entry(&self, other: &Handle) -> bool {
        Rc::ptr_eq(&self.root, &other.root) && self.kind == other.kind && self.path == other.path
    }

    /// Compare saved components even if an entry no longer exists.
    pub fn resolve(&self, other: &Handle, work: &mut Work) -> Result<Option<Vec<String>>> {
        if self.kind != Kind::Directory { return Err(Error::TypeMismatch); }
        work.charge(1)?;
        if !Rc::ptr_eq(&self.root, &other.root) || self.path.len() > other.path.len() {
            return Ok(None);
        }
        for (a, b) in self.path.iter().zip(&other.path) {
            work.charge(sum(1, a.len())?)?;
            if a != b { return Ok(None); }
        }
        let mut out = Vec::new();
        for component in &other.path[self.path.len()..] {
            work.charge(sum(1, component.len())?)?;
            out.push(component.clone());
        }
        Ok(Some(out))
    }

    fn path_bytes(&self) -> Result<usize> {
        self.path.iter().try_fold(0, |total, item| sum(total, item.len()))
    }
}

/// A transfer within this storage instance carries no file data.
pub struct Serialized {
    origin: String,
    locator: Handle,
}

type Id = u64;
type Children = BTreeMap<String, Id>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lock { Open, Shared(usize), Exclusive }

struct File {
    bytes: Vec<u8>,
    modified_ms: i64,
    lock: Rc<Cell<Lock>>,
}

enum Entry { Directory(Children), File(File) }

impl Entry {
    fn kind(&self) -> Kind {
        match self { Self::Directory(_) => Kind::Directory, Self::File(_) => Kind::File }
    }
}

#[derive(Default)]
struct Resources {
    active: Cell<usize>,
    staged: Cell<usize>,
}

pub struct Bucket {
    root: Rc<()>,
    origin: String,
    limits: Limits,
    next: Id,
    entries: BTreeMap<Id, Entry>,
    used: usize,
    resources: Rc<Resources>,
}

pub struct Storage {
    limits: Limits,
    buckets: BTreeMap<Vec<u8>, Bucket>,
}

impl Storage {
    pub fn new(limits: Limits) -> Self { Self { limits, buckets: BTreeMap::new() } }

    /// A missing key means the caller could not obtain storage authority.
    pub fn bucket(&mut self, key: Option<&[u8]>, origin: &str, work: &mut Work)
        -> Result<&mut Bucket>
    {
        let key = key.ok_or(Error::Security)?;
        if origin.is_empty() || origin == "null" { return Err(Error::Security); }
        if key.len() > self.limits.key_bytes || origin.len() > self.limits.key_bytes {
            return Err(Error::Limit);
        }
        work.charge(sum(1, sum(key.len(), origin.len())?)?)?;
        if !self.buckets.contains_key(key) {
            if self.buckets.len() >= self.limits.partitions || self.limits.entries == 0 {
                return Err(Error::Limit);
            }
            let bucket = Bucket {
                root: Rc::new(()), origin: origin.into(), limits: self.limits, next: 0,
                entries: BTreeMap::from([(0, Entry::Directory(Children::new()))]),
                used: 0, resources: Rc::new(Resources::default()),
            };
            self.buckets.insert(key.to_vec(), bucket);
        }
        let bucket = self.buckets.get_mut(key).ok_or(Error::InvalidState)?;
        if bucket.origin != origin { return Err(Error::Security); }
        Ok(bucket)
    }
}

impl Bucket {
    pub fn root(&self) -> Handle {
        Handle { root: self.root.clone(), path: vec![String::new()], kind: Kind::Directory }
    }

    pub fn usage(&self) -> usize { self.used }
    pub fn staged(&self) -> usize { self.resources.staged.get() }

    fn owns(&self, root: &Rc<()>) -> Result<()> {
        if Rc::ptr_eq(&self.root, root) { Ok(()) } else { Err(Error::Security) }
    }

    pub fn serialize(&self, handle: &Handle, work: &mut Work) -> Result<Serialized> {
        self.owns(&handle.root)?;
        work.charge(sum(self.origin.len(), handle.path_bytes()?)?)?;
        Ok(Serialized { origin: self.origin.clone(), locator: handle.clone() })
    }

    pub fn deserialize(&self, saved: &Serialized, work: &mut Work) -> Result<Handle> {
        if saved.origin != self.origin || !Rc::ptr_eq(&self.root, &saved.locator.root) {
            return Err(Error::DataClone);
        }
        work.charge(sum(1, saved.locator.path_bytes()?)?)?;
        Ok(saved.locator.clone())
    }

    fn children(&self, id: Id) -> Result<&Children> {
        match self.entries.get(&id) {
            Some(Entry::Directory(c)) => Ok(c),
            _ => Err(Error::NotFound),
        }
    }

    fn locate(&self, h: &Handle, kind: Kind, work: &mut Work) -> Result<Id> {
        self.owns(&h.root)?;
        if h.kind != kind { return Err(Error::TypeMismatch); }
        work.charge(1)?;
        let mut id = 0;
        for component in h.path.iter().skip(1) {
            work.charge(sum(1, component.len())?)?;
            id = *self.children(id)?.get(component).ok_or(Error::NotFound)?;
        }
        if self.entries.get(&id).map(Entry::kind) != Some(kind) { return Err(Error::NotFound); }
        Ok(id)
    }
}

#[cfg(test)]
#[path = "private_file_system_tests.rs"]
mod tests;
