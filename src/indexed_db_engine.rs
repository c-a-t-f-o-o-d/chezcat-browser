//! The owner calls poll for one database task, then responds after dispatch.
//! Cleanup ends a transaction's creation turn. No time source is needed.

use super::*;
use keys::{Key, Path, Range, Value};
use store::{Direction, IndexSpec, Item, Projection, Schema, Store};
use std::collections::VecDeque;

#[path = "indexed_db_transactions.rs"]
mod transactions;
#[path = "indexed_db_cursor.rs"]
pub mod cursor;
use cursor::{Cursor, Movement};
#[cfg(test)]
#[path = "indexed_db_cursor_tests.rs"]
mod cursor_tests;

pub type Id = u64;
type Scope = BTreeMap<Id, Schema>;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Database {
    pub storage_key: Vec<u8>,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { ReadOnly, ReadWrite, VersionChange }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Durability { Default, Strict, Relaxed }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State { Active, Inactive, Committing, Finished }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dispatch { Normal, PreventDefault, Threw }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle {
    tx: Id,
    store: Id,
    index: Option<Id>,
}

impl Handle {
    pub fn transaction(self) -> Id { self.tx }
    pub fn object_store(self) -> Self { Self { index: None, ..self } }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Undefined,
    Connection(Id),
    Key(Key),
    Value(Value),
    List(Vec<Item>),
    Count(u64),
    Cursor(Option<Id>),
}

#[derive(Debug)]
pub struct Request {
    pub source: Option<Handle>,
    pub cursor_source: Option<Id>,
    pub transaction: Option<Id>,
    outcome: Option<Result<Reply>>,
}

impl Request {
    pub fn done(&self) -> bool { self.outcome.is_some() }

    pub fn result(&self) -> Result<&Reply> {
        match &self.outcome {
            None => Err(Error::InvalidState),
            Some(Ok(value)) => Ok(value),
            Some(Err(_)) => Ok(&Reply::Undefined),
        }
    }

    pub fn error(&self) -> Result<Option<Error>> {
        self.outcome.as_ref().map(|r| r.as_ref().err().copied()).ok_or(Error::InvalidState)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    VersionChange { connection: Id, old: u64, new: Option<u64> },
    Blocked { request: Id, old: u64, new: Option<u64> },
    Upgrade { request: Id, connection: Id, transaction: Id, old: u64, new: u64 },
    Deleted { request: Id, old: u64 },
    Success(Id),
    Failure(Id, Error),
    Complete(Id),
    Abort(Id),
    Close(Id),
}

impl Event {
    pub fn bubbles(self) -> bool { matches!(self, Self::Failure(..) | Self::Abort(_)) }
    pub fn cancelable(self) -> bool { matches!(self, Self::Failure(..)) }
}

#[derive(Debug)]
pub enum Operation {
    Add(Option<Key>, Value),
    Put(Option<Key>, Value),
    Delete(Range),
    Clear,
    Get(Range),
    GetKey(Range),
    All(Range, Direction, Projection, u32),
    Count(Range),
}

enum Job {
    Cursor(Id, Movement),
    Request(Id, Handle, Operation),
    Create(Id, Schema),
    Delete(Id),
    Index(Id, Id, IndexSpec),
    DropIndex(Id, Id),
}

#[derive(Clone, Default)]
struct Image {
    version: u64,
    schema: Scope,
    stores: BTreeMap<Id, Rc<Store>>,
}

impl Image {
    fn size(&self, db: &Database) -> Result<usize> {
        let mut size = sum(32, sum(db.name.len(), db.storage_key.len())?)?;
        for def in self.schema.values() { size = sum(size, def.size()?)?; }
        for store in self.stores.values() { size = sum(size, store.size())?; }
        Ok(size)
    }
}

pub struct Connection {
    pub database: Database,
    pub version: u64,
    pub closing: bool,
    pub closed: bool,
    upgrade: Option<Id>,
    schema: Scope,
}

pub struct Transaction {
    pub connection: Id,
    pub mode: Mode,
    pub durability: Durability,
    pub state: State,
    pub error: Option<Error>,
    scope: Scope,
    open: Option<Id>,
    image: Option<Image>,
    jobs: VecDeque<Job>,
}

impl Transaction {
    fn active(&self) -> Result<()> {
        if self.state != State::Active { return Err(Error::TransactionInactive); }
        Ok(())
    }

    fn check(&self, handle: Handle) -> Result<&Schema> {
        let schema = self.scope.get(&handle.store).ok_or(Error::InvalidState)?;
        if handle.index.is_some_and(|id| !schema.indexes.contains_key(&id)) {
            return Err(Error::InvalidState);
        }
        Ok(schema)
    }

    fn upgrade(&self) -> Result<()> {
        if self.mode != Mode::VersionChange { return Err(Error::InvalidState); }
        self.active()
    }

    pub fn names(&self) -> Vec<String> { names(&self.scope) }
}

fn names(scope: &Scope) -> Vec<String> {
    let mut out: Vec<_> = scope.values().map(|s| s.name.clone()).collect();
    out.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    out
}

struct Open {
    db: Database,
    delete: bool,
    version: Option<u64>,
    notified: Id,
    blocked: bool,
    upgrading: bool,
}

pub struct Engine {
    quota: usize,
    available: usize,
    next: Id,
    databases: BTreeMap<Database, Image>,
    opens: BTreeMap<Id, Open>,
    connections: BTreeMap<Id, Connection>,
    transactions: BTreeMap<Id, Transaction>,
    requests: BTreeMap<Id, Request>,
    events: VecDeque<Event>,
    dispatch: Option<Event>,
    cursors: BTreeMap<Id, Cursor>,
}

impl Engine {
    /// The operation allowance bounds retained handles and queued work for
    /// this instance. Quota is charged independently to each storage key.
    pub fn new(quota: usize, operations: usize) -> Self {
        Self {
            cursors: BTreeMap::new(), quota, available: operations, next: 0, databases: BTreeMap::new(),
            opens: BTreeMap::new(), connections: BTreeMap::new(), transactions: BTreeMap::new(),
            requests: BTreeMap::new(), events: VecDeque::new(), dispatch: None,
        }
    }

    fn reserve(&mut self, count: usize) -> Result<Id> {
        let id = self.next.checked_add(1).ok_or(Error::Limit)?;
        let next = self.next.checked_add(count as u64).ok_or(Error::Limit)?;
        self.available = self.available.checked_sub(count).ok_or(Error::Limit)?;
        self.next = next;
        Ok(id)
    }

    pub fn connection(&self, id: Id) -> Result<&Connection> {
        self.connections.get(&id).ok_or(Error::InvalidState)
    }

    pub fn transaction(&self, id: Id) -> Result<&Transaction> {
        self.transactions.get(&id).ok_or(Error::InvalidState)
    }

    pub fn request(&self, id: Id) -> Result<&Request> {
        self.requests.get(&id).ok_or(Error::InvalidState)
    }

    pub fn databases(&self, key: &[u8]) -> Vec<(String, u64)> {
        self.databases.iter().filter(|(db, _)| db.storage_key == key)
            .map(|(db, image)| (db.name.clone(), image.version)).collect()
    }

    pub fn usage(&self, key: &[u8]) -> Result<usize> {
        self.databases.iter().filter(|(db, _)| db.storage_key == key)
            .try_fold(0, |n, (db, image)| sum(n, image.size(db)?))
    }

    pub fn names(&self, connection: Id) -> Result<Vec<String>> {
        let c = self.connection(connection)?;
        if let Some(tx) = c.upgrade { return Ok(self.transaction(tx)?.names()); }
        Ok(names(&c.schema))
    }

    pub fn open(&mut self, db: Database, version: Option<u64>, work: &mut Work) -> Result<Id> {
        if version == Some(0) { return Err(Error::Type); }
        self.enqueue(db, version, false, work)
    }

    pub fn delete_database(&mut self, db: Database, work: &mut Work) -> Result<Id> {
        self.enqueue(db, None, true, work)
    }

    fn enqueue(&mut self, db: Database, version: Option<u64>, delete: bool, work: &mut Work)
        -> Result<Id>
    {
        work.bytes(sum(db.storage_key.len(), db.name.len())?)?;
        let id = self.reserve(1)?;
        self.requests.insert(id, Request { cursor_source: None, source: None, transaction: None, outcome: None });
        self.opens.insert(id, Open { db, delete, version, notified: 0, blocked: false, upgrading: false });
        Ok(id)
    }

    fn complete_request(&mut self, id: Id, outcome: Result<Reply>) -> Event {
        let event = match &outcome { Ok(_) => Event::Success(id), Err(e) => Event::Failure(id, *e) };
        if let Some(request) = self.requests.get_mut(&id) { request.outcome = Some(outcome); }
        event
    }

    fn open_step(&mut self, work: &mut Work) -> Result<Option<Event>> {
        let mut seen = BTreeSet::new();
        for (&id, open) in &mut self.opens {
            work.charge(1)?;
            if !seen.insert(open.db.clone()) || open.upgrading { continue; }
            let db = &open.db;
            let old = self.databases.get(db).map_or(0, |d| d.version);
            let new = if open.delete { None } else { Some(open.version.unwrap_or(old.max(1))) };
            if new.is_some_and(|n| n < old) {
                self.opens.remove(&id);
                return Ok(Some(self.complete_request(id, Err(Error::Version))));
            }
            if new != Some(old) {
                let mut waiting = false;
                for (&connection, c) in &self.connections {
                    work.charge(1)?;
                    if c.closed || c.database != *db { continue; }
                    waiting = true;
                    if !c.closing && connection > open.notified {
                        open.notified = connection;
                        return Ok(Some(Event::VersionChange { connection, old, new }));
                    }
                }
                if waiting {
                    if open.blocked { continue; }
                    open.blocked = true;
                    return Ok(Some(Event::Blocked { request: id, old, new }));
                }
            }
            let Some(version) = new else {
                self.databases.remove(db);
                self.opens.remove(&id);
                self.complete_request(id, Ok(Reply::Undefined));
                return Ok(Some(Event::Deleted { request: id, old }));
            };
            let mut image = self.databases.get(db).cloned().unwrap_or_default();
            let database = db.clone();
            let connection = match self.reserve(if old < version { 2 } else { 1 }) {
                Ok(cid) => cid,
                Err(e) => {
                    self.opens.remove(&id);
                    return Ok(Some(self.complete_request(id, Err(e))));
                }
            };
            let upgrade = if old < version { Some(connection + 1) } else { None };
            self.connections.insert(connection, Connection {
                database, version, schema: image.schema.clone(), upgrade, closing: false, closed: false,
            });
            self.complete_request(id, Ok(Reply::Connection(connection)));
            if let Some(transaction) = upgrade {
                if let Some(open) = self.opens.get_mut(&id) { open.upgrading = true; }
                if let Some(r) = self.requests.get_mut(&id) { r.transaction = Some(transaction); }
                image.version = version;
                self.transactions.insert(transaction, Transaction {
                    connection, mode: Mode::VersionChange, durability: Durability::Default,
                    state: State::Active, error: None, scope: image.schema.clone(),
                    open: Some(id), image: Some(image), jobs: VecDeque::new(),
                });
                return Ok(Some(Event::Upgrade { request: id, connection, transaction, old, new: version }));
            }
            self.opens.remove(&id);
            return Ok(Some(Event::Success(id)));
        }
        Ok(None)
    }
}
