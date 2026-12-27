//! Ordered storage and index operations used by a transaction.

use super::*;
use keys::{Key, Path, Range, Value};

const MAX_GENERATED: u64 = 1 << 53;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexSpec {
    pub name: String,
    pub path: Path,
    pub unique: bool,
    pub multi_entry: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schema {
    pub name: String,
    pub path: Option<Path>,
    pub auto_increment: bool,
    pub indexes: BTreeMap<u64, IndexSpec>,
}

impl Schema {
    pub(super) fn new(name: String, path: Option<Path>, auto_increment: bool) -> Result<Self> {
        if auto_increment && path.as_ref().is_some_and(|p| !p.injectable()) {
            return Err(Error::InvalidAccess);
        }
        Ok(Self { name, path, auto_increment, indexes: BTreeMap::new() })
    }

    pub(super) fn validate_index(&self, spec: &IndexSpec) -> Result<()> {
        if self.indexes.values().any(|i| i.name == spec.name) { return Err(Error::Constraint); }
        if spec.multi_entry && spec.path.compound() { return Err(Error::InvalidAccess); }
        Ok(())
    }

    pub(super) fn size(&self) -> Result<usize> {
        let mut bytes = sum(32, self.name.len())?;
        for path in self.path.iter().chain(self.indexes.values().map(|index| &index.path)) {
            for name in path.names() { bytes = sum(bytes, sum(8, name.len())?)?; }
        }
        for index in self.indexes.values() { bytes = sum(bytes, sum(32, index.name.len())?)?; }
        Ok(bytes)
    }

    pub(super) fn prepare(&self, explicit: Option<Key>, value: &Value, work: &mut Work)
        -> Result<Option<Key>>
    {
        if (explicit.is_some() && self.path.is_some())
            || (explicit.is_none() && self.path.is_none() && !self.auto_increment)
        {
            return Err(Error::Data);
        }
        value.storable(work)?;
        let Some(path) = &self.path else { return Ok(explicit) };
        let key = path.extract(value, work)?;
        if key.is_none() {
            if !self.auto_increment { return Err(Error::Data); }
            path.inject(value, 1.0, work)?;
        }
        Ok(key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction { Next, NextUnique, Prev, PrevUnique }

impl Direction {
    pub(super) fn reverse(self) -> bool { matches!(self, Self::Prev | Self::PrevUnique) }
    pub(super) fn unique(self) -> bool { matches!(self, Self::NextUnique | Self::PrevUnique) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection { Key, Value, Record }

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub key: Key,
    pub primary: Key,
    pub value: Option<Value>,
}

impl Record {
    pub fn key_value(&self, work: &mut Work) -> Result<Value> { self.key.value(work) }

    pub fn primary_value(&self, work: &mut Work) -> Result<Value> { self.primary.value(work) }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item { Key(Key), Value(Value), Record(Record) }

type Index = BTreeMap<Key, BTreeSet<Key>>;

#[derive(Clone)]
pub(super) struct Store {
    records: BTreeMap<Key, Value>,
    indexes: BTreeMap<u64, Index>,
    generator: u64,
    bytes: usize,
}

fn pair_size(key: &Key, primary: &Key) -> Result<usize> {
    sum(16, sum(key.size(), primary.size())?)
}

fn record_size(key: &Key, value: &Value) -> Result<usize> {
    sum(16, sum(key.size(), value.size())?)
}

impl Store {
    pub(super) fn new() -> Self {
        Self { records: BTreeMap::new(), indexes: BTreeMap::new(), generator: 1, bytes: 0 }
    }

    pub(super) fn size(&self) -> usize { self.bytes }

    pub(super) fn create_index(&mut self, id: u64, spec: &IndexSpec, work: &mut Work) -> Result<()> {
        if self.indexes.contains_key(&id) { return Err(Error::Constraint); }
        if spec.multi_entry && spec.path.compound() { return Err(Error::InvalidAccess); }
        let mut index = Index::new();
        let mut bytes = self.bytes;
        for (primary, value) in &self.records {
            work.charge(1)?;
            for key in spec.path.index_keys(value, spec.multi_entry, work)? {
                bytes = sum(bytes, pair_size(&key, primary)?)?;
                if bytes > work.limits.bytes { return Err(Error::Limit); }
                let group = index.entry(key).or_default();
                if spec.unique && !group.is_empty() { return Err(Error::Constraint); }
                group.insert(primary.clone());
            }
        }
        self.indexes.insert(id, index);
        self.bytes = bytes;
        Ok(())
    }

    pub(super) fn drop_index(&mut self, id: u64, work: &mut Work) -> Result<()> {
        let index = self.indexes.get(&id).ok_or(Error::NotFound)?;
        let mut bytes = self.bytes;
        for (key, group) in index {
            work.items(group.len())?;
            for primary in group {
                bytes = bytes.checked_sub(pair_size(key, primary)?).ok_or(Error::InvalidState)?;
            }
        }
        self.indexes.remove(&id);
        self.bytes = bytes;
        Ok(())
    }

    // Resolve the generator and every index delta before changing any tree.
    pub(super) fn write(&mut self, schema: &Schema, key: Option<Key>, mut value: Value,
        add: bool, work: &mut Work) -> Result<Key>
    {
        value.storable(work)?;
        let mut next = self.generator;
        let primary = if let Some(key) = key {
            if schema.auto_increment {
                if let Some(n) = key.numeric() {
                    if n >= next as f64 && next <= MAX_GENERATED {
                        next = n.min(MAX_GENERATED as f64).floor() as u64 + 1;
                    }
                }
            }
            key
        } else {
            if !schema.auto_increment { return Err(Error::Data); }
            if next > MAX_GENERATED { return Err(Error::Constraint); }
            let n = next as f64;
            next += 1;
            if let Some(path) = &schema.path { value = path.inject(&value, n, work)?; }
            Key::number(n)?
        };
        let prior = self.records.get(&primary);
        if add && prior.is_some() { return Err(Error::Constraint); }
        if prior.is_none() && self.records.len() >= work.limits.items { return Err(Error::Limit); }
        let mut bytes = self.bytes;
        if let Some(v) = prior {
            bytes = bytes.checked_sub(record_size(&primary, v)?).ok_or(Error::InvalidState)?;
        }
        bytes = sum(bytes, record_size(&primary, &value)?)?;
        let mut changes = Vec::new();
        for (id, index) in &mut self.indexes {
            work.charge(1)?;
            let spec = schema.indexes.get(id).ok_or(Error::InvalidState)?;
            let old = match prior {
                Some(v) => spec.path.index_keys(v, spec.multi_entry, work)?,
                None => BTreeSet::new(),
            };
            let new = spec.path.index_keys(&value, spec.multi_entry, work)?;
            for key in &old {
                bytes = bytes.checked_sub(pair_size(key, &primary)?).ok_or(Error::InvalidState)?;
            }
            for key in &new {
                if spec.unique && index.get(key).is_some_and(|g| !g.contains(&primary)) {
                    return Err(Error::Constraint);
                }
                bytes = sum(bytes, pair_size(key, &primary)?)?;
            }
            changes.push((index, old, new));
        }
        work.bytes(bytes)?;
        for (index, old, new) in changes {
            for key in old {
                if let Some(group) = index.get_mut(&key) {
                    group.remove(&primary);
                    if group.is_empty() { index.remove(&key); }
                }
            }
            for key in new { index.entry(key).or_default().insert(primary.clone()); }
        }
        self.generator = next;
        self.records.insert(primary.clone(), value);
        self.bytes = bytes;
        Ok(primary)
    }

    pub(super) fn delete(&mut self, range: &Range, work: &mut Work) -> Result<()> {
        let mut bytes = self.bytes;
        work.items(self.records.len())?;
        for (key, value) in &self.records {
            if range.includes(key) {
                bytes = bytes.checked_sub(record_size(key, value)?).ok_or(Error::InvalidState)?;
            }
        }
        for index in self.indexes.values() {
            for (key, group) in index {
                work.items(group.len())?;
                for primary in group {
                    if range.includes(primary) {
                        bytes = bytes.checked_sub(pair_size(key, primary)?).ok_or(Error::InvalidState)?;
                    }
                }
            }
        }
        work.charge(1)?;
        self.records.retain(|key, _| !range.includes(key));
        for index in self.indexes.values_mut() {
            index.retain(|_, group| {
                group.retain(|key| !range.includes(key));
                !group.is_empty()
            });
        }
        self.bytes = bytes;
        Ok(())
    }

    pub(super) fn scan(&self, index: Option<u64>, range: &Range, direction: Direction,
        work: &mut Work, mut visit: impl FnMut(&Key, &Key, &mut Work) -> Result<bool>) -> Result<()>
    {
        self.scan_from(index, range, direction, None, work, &mut visit)
    }

    pub(super) fn scan_from(&self, index: Option<u64>, range: &Range, direction: Direction,
        start: Option<(&Key, Option<&Key>, bool)>, work: &mut Work,
        mut visit: impl FnMut(&Key, &Key, &mut Work) -> Result<bool>) -> Result<()>
    {
        use std::ops::Bound::{Excluded, Included, Unbounded};
        let bounds = |position| {
            let edge = match position {
                None => Unbounded,
                Some((k, true)) => Included(k),
                Some((k, false)) => Excluded(k),
            };
            if direction.reverse() { (Unbounded, edge) } else { (edge, Unbounded) }
        };
        // A pair may resume within the group containing its index key.
        let outer = bounds(start.map(|(k, p, inclusive)| (k, inclusive || p.is_some())));
        let mut accept = |k: &Key, p: &Key| -> Result<bool> {
            work.charge(1)?;
            if !range.includes(k) { return Ok(true); }
            visit(k, p, work)
        };
        if let Some(id) = index {
            let tree = self.indexes.get(&id).ok_or(Error::NotFound)?;
            let mut groups = tree.range::<Key, _>(outer);
            while let Some((key, group)) = if direction.reverse() { groups.next_back() } else { groups.next() } {
                // Both unique directions select the lowest primary key.
                let inner = start.and_then(|(k, p, inclusive)| {
                    p.filter(|_| k == key).map(|p| (p, inclusive))
                });
                let mut values = group.range::<Key, _>(bounds(inner));
                let descending = direction == Direction::Prev;
                while let Some(primary) = if descending { values.next_back() } else { values.next() } {
                    if !accept(key, primary)? { return Ok(()); }
                    if direction.unique() { break; }
                }
            }
        } else {
            let mut keys = self.records.range::<Key, _>(outer);
            while let Some((key, _)) = if direction.reverse() { keys.next_back() } else { keys.next() } {
                if !accept(key, key)? { break; }
            }
        }
        Ok(())
    }

    pub(super) fn value(&self, key: &Key) -> Result<Value> {
        self.records.get(key).cloned().ok_or(Error::InvalidState)
    }

    pub(super) fn select(&self, index: Option<u64>, range: &Range, direction: Direction,
        projection: Projection, count: u32, work: &mut Work) -> Result<Vec<Item>>
    {
        let mut out = Vec::new();
        let mut size = 0;
        self.scan(index, range, direction, work, |k, p, work| {
            if out.len() >= work.limits.items { return Err(Error::Limit); }
            let item = match projection {
                Projection::Key => { size = sum(size, p.size())?; Item::Key(p.clone()) }
                Projection::Value => {
                    let v = self.value(p)?;
                    size = sum(size, v.size())?;
                    Item::Value(v)
                }
                Projection::Record => {
                    let v = self.value(p)?;
                    size = sum(size, sum(pair_size(k, p)?, v.size())?)?;
                    Item::Record(Record { key: k.clone(), primary: p.clone(), value: Some(v) })
                }
            };
            if size > work.limits.bytes { return Err(Error::Limit); }
            out.push(item);
            Ok(count == 0 || out.len() < count as usize)
        })?;
        Ok(out)
    }

    pub(super) fn count(&self, index: Option<u64>, range: &Range, work: &mut Work) -> Result<u64> {
        let mut count = 0u64;
        self.scan(index, range, Direction::Next, work, |_, _, _| {
            count = count.checked_add(1).ok_or(Error::Limit)?;
            Ok(true)
        })?;
        Ok(count)
    }
}
