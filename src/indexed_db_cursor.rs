//! Cursors retain a request and a logical position. Each move reads the
//! transaction's current trees, including any intervening writes.

use super::*;
use store::Record;

#[derive(Debug)]
pub enum Movement {
    Advance(u32),
    Continue(Option<Key>),
    ContinuePrimaryKey(Key, Key),
}

pub struct Cursor {
    pub source: Handle,
    pub request: Id,
    pub direction: Direction,
    pub key_only: bool,
    range: Range,
    current: Option<Record>,
    ready: bool,
}

impl Cursor {
    fn record(&self) -> Result<&Record> {
        if !self.ready { return Err(Error::InvalidState); }
        self.current.as_ref().ok_or(Error::InvalidState)
    }

    pub fn key(&self) -> Result<&Key> { Ok(&self.record()?.key) }

    pub fn primary_key(&self) -> Result<&Key> { Ok(&self.record()?.primary) }

    pub fn key_value(&self, work: &mut Work) -> Result<Value> { self.record()?.key_value(work) }

    pub fn primary_value(&self, work: &mut Work) -> Result<Value> { self.record()?.primary_value(work) }

    pub fn value(&self) -> Result<&Value> {
        self.record()?.value.as_ref().ok_or(Error::InvalidState)
    }

    fn check(&self, movement: &Movement) -> Result<()> {
        if matches!(movement, Movement::ContinuePrimaryKey(..))
            && (self.source.index.is_none() || self.direction.unique())
        {
            return Err(Error::InvalidAccess);
        }
        let record = self.record()?;
        let order = match movement {
            Movement::Continue(Some(key)) => key.cmp(&record.key),
            Movement::ContinuePrimaryKey(key, primary) => {
                (key, primary).cmp(&(&record.key, &record.primary))
            }
            _ => return Ok(()),
        };
        if order.is_eq() || order.is_lt() != self.direction.reverse() { return Err(Error::Data); }
        Ok(())
    }

    pub(super) fn iterate(&mut self, image: &Image, movement: Movement, work: &mut Work)
        -> Result<Reply>
    {
        let data = image.stores.get(&self.source.store).ok_or(Error::InvalidState)?;
        let mut left = match movement { Movement::Advance(n) => n, _ => 1 };
        let start = match &movement {
            Movement::Continue(Some(k)) => Some((k, None, true)),
            Movement::ContinuePrimaryKey(k, p) => Some((k, Some(p), true)),
            _ => self.current.as_ref().map(|r| {
                let pair = self.source.index.is_some() && !self.direction.unique();
                (&r.key, pair.then_some(&r.primary), false)
            }),
        };
        let mut found = None;
        data.scan_from(self.source.index, &self.range, self.direction, start, work, |k, p, work| {
            left = left.checked_sub(1).ok_or(Error::Type)?;
            if left != 0 { return Ok(true); }
            let value = if self.key_only { None } else {
                let v = data.value(p)?;
                work.bytes(v.size())?;
                Some(v)
            };
            found = Some(Record { key: k.clone(), primary: p.clone(), value });
            Ok(false)
        })?;
        self.current = found;
        self.ready = self.current.is_some();
        Ok(Reply::Cursor(self.ready.then_some(self.request)))
    }
}

impl Engine {
    pub fn open_cursor(&mut self, h: Handle, range: Range, direction: Direction, key_only: bool,
        work: &mut Work) -> Result<Id>
    {
        self.schema(h)?;
        self.transaction(h.tx)?.active()?;
        work.charge(1)?;
        let id = self.reserve(1)?;
        let tx = self.transactions.get_mut(&h.tx).ok_or(Error::InvalidState)?;
        tx.jobs.push_back(Job::Cursor(id, Movement::Advance(1)));
        self.requests.insert(id, Request {
            source: Some(h), cursor_source: None, transaction: Some(h.tx), outcome: None,
        });
        self.cursors.insert(id, Cursor {
            source: h, request: id, direction, key_only, range, current: None, ready: false,
        });
        Ok(id)
    }

    pub fn cursor(&self, id: Id) -> Result<&Cursor> {
        self.cursors.get(&id).ok_or(Error::InvalidState)
    }

    pub fn move_cursor(&mut self, id: Id, movement: Movement, work: &mut Work) -> Result<()> {
        if matches!(movement, Movement::Advance(0)) { return Err(Error::Type); }
        let cursor = self.cursor(id)?;
        let h = cursor.source;
        self.transaction(h.tx)?.active()?;
        self.schema(h)?;
        cursor.check(&movement)?;
        work.charge(1)?;
        self.reserve(1)?;
        self.cursors.get_mut(&id).ok_or(Error::InvalidState)?.ready = false;
        self.requests.get_mut(&id).ok_or(Error::InvalidState)?.outcome = None;
        self.transactions.get_mut(&h.tx).ok_or(Error::InvalidState)?.jobs
            .push_back(Job::Cursor(id, movement));
        Ok(())
    }

    fn cursor_write(&mut self, id: Id, value: Option<Value>, work: &mut Work) -> Result<Id> {
        let cursor = self.cursor(id)?;
        let h = cursor.source;
        let tx = self.transaction(h.tx)?;
        tx.active()?;
        if tx.mode == Mode::ReadOnly { return Err(Error::ReadOnly); }
        let schema = tx.check(h)?;
        let key = cursor.primary_key()?.clone();
        if cursor.key_only { return Err(Error::InvalidState); }
        work.charge(1)?;
        let operation = if let Some(value) = value {
            value.storable(work)?;
            if let Some(path) = &schema.path {
                if path.extract(&value, work)?.as_ref() != Some(&key) { return Err(Error::Data); }
            }
            Operation::Put(Some(key), value)
        } else {
            Operation::Delete(Range::only(key))
        };
        let request = self.queue_request(h.object_store(), operation)?;
        let r = self.requests.get_mut(&request).ok_or(Error::InvalidState)?;
        r.source = None;
        r.cursor_source = Some(id);
        Ok(request)
    }

    pub fn update_cursor(&mut self, id: Id, value: Value, work: &mut Work) -> Result<Id> {
        self.cursor_write(id, Some(value), work)
    }

    pub fn delete_cursor(&mut self, id: Id, work: &mut Work) -> Result<Id> {
        self.cursor_write(id, None, work)
    }
}
