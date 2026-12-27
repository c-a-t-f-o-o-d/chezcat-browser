//! In-memory Cache and CacheStorage operations on internal Fetch records.
//! The caller resolves URLs, controls fetching and checks response authority.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::rc::Rc;

#[path = "cache_storage_query.rs"]
mod query;
#[path = "cache_storage_batch.rs"]
mod batch;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Type, InvalidState, QuotaExceeded, Abort, Body, Cancelled, Limit,
}

pub type Result<T> = std::result::Result<T, Error>;
pub type Headers = Vec<(String, Vec<u8>)>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// Absolute serialized Fetch URL, including any query and fragment.
    pub url: String,
    pub method: String,
    pub headers: Headers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Basic, Cors, Opaque, OpaqueRedirect, NetworkError }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    None,
    Bytes(Vec<u8>),
    Locked,
    Disturbed,
    Failed,
    Aborted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub kind: Kind,
    pub headers: Headers,
    pub body: Body,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub request: Request,
    pub response: Response,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub ignore_search: bool,
    pub ignore_method: bool,
    pub ignore_vary: bool,
}

pub enum Action { Put, Delete }

pub struct Operation {
    pub action: Action,
    pub request: Request,
    pub response: Option<Response>,
    pub options: Option<Options>,
}

/// Start all fetches before collecting their completed bodies in input order.
/// Tickets remain owned by the caller's fetch implementation.
pub trait Fetch {
    type Ticket;
    fn start(&mut self, request: &Request, bypass_service_worker: bool) -> Result<Self::Ticket>;
    fn finish(&mut self, ticket: &mut Self::Ticket) -> Result<Response>;
    fn abort(&mut self, ticket: Self::Ticket);
}

#[derive(Clone, Copy)]
pub struct Limits {
    pub partitions: usize,
    pub key_bytes: usize,
    pub caches: usize,
    pub name_bytes: usize,
    pub entries: usize,
    pub record_bytes: usize,
    pub headers: usize,
    pub batch: usize,
    pub quota: usize,
}

pub struct Work<'a> {
    remaining: usize,
    stop: &'a dyn Fn() -> bool,
}

impl<'a> Work<'a> {
    pub fn new(remaining: usize, stop: &'a dyn Fn() -> bool) -> Self { Self { remaining, stop } }

    fn charge(&mut self, amount: usize) -> Result<()> {
        if (self.stop)() { return Err(Error::Cancelled); }
        self.remaining = self.remaining.checked_sub(amount).ok_or(Error::Limit)?;
        Ok(())
    }
}

fn sum(a: usize, b: usize) -> Result<usize> { a.checked_add(b).ok_or(Error::Limit) }

/// Identity belongs to the list, independent of its current name.
#[derive(Clone)]
pub struct Cache(Rc<()>);

struct List {
    token: Cache,
    name: Option<String>,
    entries: Vec<Rc<Pair>>,
    bytes: usize,
}

impl List {
    fn live(&self) -> bool {
        self.name.is_some() || Rc::strong_count(&self.token.0) > 1
    }
}

pub struct Storage {
    limits: Limits,
    buckets: BTreeMap<Vec<u8>, Bucket>,
}

pub struct Bucket {
    limits: Limits,
    lists: Vec<List>,
}

impl Storage {
    pub fn new(limits: Limits) -> Self { Self { limits, buckets: BTreeMap::new() } }

    /// Retire the entire storage endpoint on an explicit owner clear.
    /// Previously issued tokens cannot address a newly created bucket.
    pub fn clear_partition(&mut self, storage_key: &[u8], work: &mut Work) -> Result<bool> {
        if storage_key.len() > self.limits.key_bytes { return Err(Error::Limit); }
        work.charge(sum(1, storage_key.len())?)?;
        Ok(self.buckets.remove(storage_key).is_some())
    }

    pub fn partition(&mut self, storage_key: &[u8], work: &mut Work) -> Result<&mut Bucket> {
        if storage_key.len() > self.limits.key_bytes { return Err(Error::Limit); }
        work.charge(sum(1, storage_key.len())?)?;
        if !self.buckets.contains_key(storage_key) {
            if self.buckets.len() >= self.limits.partitions { return Err(Error::Limit); }
            self.buckets.insert(storage_key.to_vec(), Bucket { limits: self.limits, lists: Vec::new() });
        }
        self.buckets.get_mut(storage_key).ok_or(Error::InvalidState)
    }
}

impl Bucket {
    fn locate(&self, cache: &Cache, work: &mut Work) -> Result<usize> {
        for (i, list) in self.lists.iter().enumerate() {
            work.charge(1)?;
            if Rc::ptr_eq(&list.token.0, &cache.0) { return Ok(i); }
        }
        Err(Error::InvalidState)
    }

    fn named(&self, name: &str, work: &mut Work) -> Result<Option<usize>> {
        if name.len() > self.limits.name_bytes { return Err(Error::Limit); }
        work.charge(sum(1, name.len())?)?;
        for (i, list) in self.lists.iter().enumerate() {
            work.charge(1)?;
            if list.name.as_deref() == Some(name) { return Ok(Some(i)); }
        }
        Ok(None)
    }

    pub fn usage(&self, work: &mut Work) -> Result<usize> {
        let mut bytes = 0;
        for list in &self.lists {
            work.charge(1)?;
            if list.live() { bytes = sum(bytes, list.bytes)?; }
        }
        Ok(bytes)
    }

    pub fn has(&self, name: &str, work: &mut Work) -> Result<bool> {
        Ok(self.named(name, work)?.is_some())
    }

    pub fn names(&self, work: &mut Work) -> Result<Vec<String>> {
        let mut out = Vec::new();
        work.charge(1)?;
        for list in &self.lists {
            work.charge(1)?;
            if let Some(name) = &list.name {
                work.charge(name.len())?;
                out.push(name.clone());
            }
        }
        Ok(out)
    }

    pub fn open(&mut self, name: &str, work: &mut Work) -> Result<Cache> {
        if let Some(i) = self.named(name, work)? { return Ok(self.lists[i].token.clone()); }
        self.lists.retain(List::live);
        if self.lists.len() >= self.limits.caches { return Err(Error::Limit); }
        let bytes = sum(16, name.len())?;
        if sum(self.usage(work)?, bytes)? > self.limits.quota { return Err(Error::QuotaExceeded); }
        let token = Cache(Rc::new(()));
        self.lists.push(List {
            token: token.clone(), name: Some(name.to_owned()), entries: Vec::new(), bytes,
        });
        Ok(token)
    }

    pub fn remove(&mut self, name: &str, work: &mut Work) -> Result<bool> {
        let Some(i) = self.named(name, work)? else { return Ok(false) };
        let list = &mut self.lists[i];
        list.bytes = list.bytes.checked_sub(name.len()).ok_or(Error::InvalidState)?;
        list.name = None;
        self.lists.retain(List::live);
        Ok(true)
    }
}

#[cfg(test)]
#[path = "cache_storage_tests.rs"]
mod tests;
