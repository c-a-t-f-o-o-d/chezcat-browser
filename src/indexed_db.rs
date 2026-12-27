//! In-memory indexed storage. Values and keys have flat representations so
//! comparison, cloning, and destruction do not depend on the nesting depth.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

#[path = "indexed_db_identifier.rs"]
mod identifier;
#[path = "indexed_db_keys.rs"]
pub mod keys;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidType, InvalidValue, Data, DataClone, InvalidAccess, InvalidState,
    TransactionInactive, ReadOnly, Syntax, NotFound, Constraint, Version,
    Abort, QuotaExceeded, Limit, Cancelled, Type,
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy)]
pub struct Limits {
    pub bytes: usize,
    pub depth: usize,
    pub items: usize,
}

pub struct Work<'a> {
    limits: Limits,
    remaining: usize,
    cancelled: &'a dyn Fn() -> bool,
}

impl<'a> Work<'a> {
    pub fn new(limits: Limits, steps: usize, cancelled: &'a dyn Fn() -> bool) -> Self {
        Self { limits, remaining: steps, cancelled }
    }

    fn charge(&mut self, n: usize) -> Result<()> {
        if (self.cancelled)() { return Err(Error::Cancelled); }
        self.remaining = self.remaining.checked_sub(n).ok_or(Error::Limit)?;
        Ok(())
    }

    fn bytes(&mut self, n: usize) -> Result<()> {
        if n > self.limits.bytes { return Err(Error::Limit); }
        self.charge(n)
    }

    fn items(&mut self, n: usize) -> Result<()> {
        if n > self.limits.items { return Err(Error::Limit); }
        self.charge(n)
    }

    fn depth(&self, n: usize) -> Result<()> {
        if n > self.limits.depth { Err(Error::Limit) } else { Ok(()) }
    }
}

fn sum(a: usize, b: usize) -> Result<usize> { a.checked_add(b).ok_or(Error::Limit) }

#[cfg(test)]
#[path = "indexed_db_key_tests.rs"]
mod key_tests;

#[path = "indexed_db_store.rs"]
pub mod store;
#[cfg(test)]
#[path = "indexed_db_store_tests.rs"]
mod store_tests;

#[path = "indexed_db_engine.rs"]
pub mod engine;
#[cfg(test)]
#[path = "indexed_db_engine_tests.rs"]
mod engine_tests;
