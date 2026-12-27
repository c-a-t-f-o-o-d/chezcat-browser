//! A writable owns private bytes. A synchronous handle operates on the
//! retained file directly. Both hold a lease until close or destruction.

use super::*;

#[derive(Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub name: String,
    pub bytes: Vec<u8>,
    pub modified_ms: i64,
}

struct Lease {
    root: Rc<()>,
    file: Id,
    lock: Rc<Cell<Lock>>,
    resources: Rc<Resources>,
    shared: bool,
    staged: usize,
}

impl Lease {
    fn take(bucket: &Bucket, id: Id, shared: bool) -> Result<Self> {
        let file = bucket.file(id)?;
        let state = match (file.lock.get(), shared) {
            (Lock::Open, true) => Lock::Shared(1),
            (Lock::Shared(n), true) => Lock::Shared(sum(n, 1)?),
            (Lock::Open, false) => Lock::Exclusive,
            _ => return Err(Error::NoModificationAllowed),
        };
        let active = sum(bucket.resources.active.get(), 1)?;
        if active > bucket.limits.open_files { return Err(Error::Limit); }
        file.lock.set(state);
        bucket.resources.active.set(active);
        Ok(Self {
            root: bucket.root.clone(), file: id, lock: file.lock.clone(),
            resources: bucket.resources.clone(), shared, staged: 0,
        })
    }

    fn proposed(&self, size: usize, limits: Limits) -> Result<usize> {
        let other = self.resources.staged.get().checked_sub(self.staged).ok_or(Error::InvalidState)?;
        let next = sum(other, size)?;
        if next > limits.staged_bytes { return Err(Error::Limit); }
        Ok(next)
    }

    // A caller callback during a copy can drop another lease.
    fn account(&mut self, size: usize, limits: Limits) -> Result<()> {
        let total = self.proposed(size, limits)?;
        self.resources.staged.set(total);
        self.staged = size;
        Ok(())
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.lock.set(match (self.lock.get(), self.shared) {
            (Lock::Shared(n), true) if n > 1 => Lock::Shared(n - 1),
            (Lock::Shared(1), true) | (Lock::Exclusive, false) => Lock::Open,
            (other, _) => other,
        });
        self.resources.active.set(self.resources.active.get().saturating_sub(1));
        self.resources.staged.set(self.resources.staged.get().saturating_sub(self.staged));
    }
}

pub enum Data<'a> {
    Bytes(&'a [u8]),
    Text(&'a str),
    Blob(Result<&'a [u8]>),
    Null,
}

pub enum Command<'a> {
    Write { data: Option<Data<'a>>, position: Option<u64> },
    Seek(Option<u64>),
    Truncate(Option<u64>),
}

pub struct Writable {
    lease: Option<Lease>,
    buffer: Vec<u8>,
    cursor: u64,
}

impl Writable {
    pub fn position(&self) -> Result<u64> {
        self.lease.as_ref().map(|_| self.cursor).ok_or(Error::InvalidState)
    }

    pub fn abort(&mut self) {
        self.buffer = Vec::new();
        self.lease = None;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Context { DedicatedWorker, Other }

pub struct SyncAccess {
    lease: Option<Lease>,
    cursor: usize,
}

impl SyncAccess {
    pub fn position(&self) -> Result<usize> {
        self.lease.as_ref().map(|_| self.cursor).ok_or(Error::InvalidState)
    }

    pub fn close(&mut self) { self.lease = None; }
}

#[derive(Clone, Copy)]
pub enum Transfer {
    Complete,
    KnownPrefix(usize),
    Unknown,
}

fn offset(n: u64, max: usize) -> Result<usize> {
    let pos = usize::try_from(n).map_err(|_| Error::Type)?;
    if pos > max || pos > isize::MAX as usize { return Err(Error::Type); }
    Ok(pos)
}

fn resize_copy(old: &[u8], size: usize, work: &mut Work) -> Result<Vec<u8>> {
    work.charge(sum(size, 1)?)?;
    let mut out = Vec::new();
    out.try_reserve_exact(size).map_err(|_| Error::Limit)?;
    for chunk in old[..old.len().min(size)].chunks(4096) {
        work.charge(0)?;
        out.extend_from_slice(chunk);
    }
    while out.len() < size {
        work.charge(0)?;
        out.resize(size.min(out.len().saturating_add(4096)), 0);
    }
    Ok(out)
}

fn replace(old: &[u8], start: usize, data: &[u8], work: &mut Work) -> Result<Vec<u8>> {
    let end = sum(start, data.len())?;
    let mut bytes = resize_copy(old, old.len().max(end), work)?;
    for (part, source) in bytes[start..end].chunks_mut(4096).zip(data.chunks(4096)) {
        work.charge(source.len())?;
        part.copy_from_slice(source);
    }
    Ok(bytes)
}

impl Bucket {
    fn file(&self, id: Id) -> Result<&File> {
        match self.entries.get(&id) {
            Some(Entry::File(file)) => Ok(file),
            _ => Err(Error::NotFound),
        }
    }

    fn projected(&self, id: Id, size: usize) -> Result<usize> {
        if size > self.limits.file_bytes { return Err(Error::Limit); }
        let other = self.used.checked_sub(self.file(id)?.bytes.len()).ok_or(Error::InvalidState)?;
        let next = sum(other, size)?;
        if next > self.limits.quota { return Err(Error::QuotaExceeded); }
        Ok(next)
    }

    fn commit(&mut self, id: Id, bytes: Vec<u8>, work: &mut Work) -> Result<()> {
        let total = self.projected(id, bytes.len())?;
        work.charge(1)?;
        let Some(Entry::File(file)) = self.entries.get_mut(&id) else { return Err(Error::NotFound) };
        file.bytes = bytes;
        file.modified_ms = work.modified_ms;
        self.used = total;
        Ok(())
    }

    pub fn snapshot(&self, handle: &Handle, work: &mut Work) -> Result<Snapshot> {
        let id = self.locate(handle, Kind::File, work)?;
        work.check(Access::QueryRead)?;
        let file = self.file(id)?;
        Ok(Snapshot {
            name: handle.name().into(), modified_ms: file.modified_ms,
            bytes: resize_copy(&file.bytes, file.bytes.len(), work)?,
        })
    }

    pub fn writable(&self, handle: &Handle, keep: bool, work: &mut Work) -> Result<Writable> {
        let id = self.locate(handle, Kind::File, work)?;
        work.check(Access::RequestReadWrite)?;
        let mut lease = Lease::take(self, id, true)?;
        let buffer = if keep {
            let bytes = &self.file(id)?.bytes;
            lease.proposed(bytes.len(), self.limits)?;
            let copy = resize_copy(bytes, bytes.len(), work)?;
            lease.account(copy.len(), self.limits)?;
            copy
        } else { Vec::new() };
        Ok(Writable { lease: Some(lease), cursor: 0, buffer })
    }

    pub fn command(&self, stream: &mut Writable, command: Command<'_>, work: &mut Work) -> Result<()> {
        let lease = stream.lease.as_mut().ok_or(Error::InvalidState)?;
        self.owns(&lease.root)?;
        work.check(Access::QueryReadWrite)?;
        let (bytes, cursor) = match command {
            Command::Seek(position) => {
                stream.cursor = position.ok_or(Error::Type)?;
                return Ok(());
            }
            Command::Truncate(size) => {
                let size = offset(size.ok_or(Error::Type)?, self.limits.file_bytes)?;
                self.projected(lease.file, size)?;
                lease.proposed(size, self.limits)?;
                let bytes = resize_copy(&stream.buffer, size, work)?;
                (bytes, stream.cursor.min(size as u64))
            }
            Command::Write { data, position } => {
                let data = match data.ok_or(Error::Type)? {
                    Data::Bytes(bytes) => bytes,
                    Data::Text(text) => text.as_bytes(),
                    Data::Blob(result) => result?,
                    Data::Null => return Err(Error::Type),
                };
                let start = offset(position.unwrap_or(stream.cursor), self.limits.file_bytes)?;
                let end = sum(start, data.len())?;
                let size = stream.buffer.len().max(end);
                self.projected(lease.file, size)?;
                lease.proposed(size, self.limits)?;
                let bytes = replace(&stream.buffer, start, data, work)?;
                (bytes, end as u64)
            }
        };
        work.charge(1)?;
        lease.account(bytes.len(), self.limits)?;
        stream.buffer = bytes;
        stream.cursor = cursor;
        Ok(())
    }

    pub fn write(&self, stream: &mut Writable, data: Data<'_>, at: Option<u64>, work: &mut Work)
        -> Result<()>
    {
        self.command(stream, Command::Write { data: Some(data), position: at }, work)
    }

    pub fn seek(&self, stream: &mut Writable, position: u64, work: &mut Work) -> Result<()> {
        self.command(stream, Command::Seek(Some(position)), work)
    }

    pub fn truncate(&self, stream: &mut Writable, size: u64, work: &mut Work) -> Result<()> {
        self.command(stream, Command::Truncate(Some(size)), work)
    }

    /// Closing consumes this writer's lease on every outcome. The caller's
    /// final safety decision is made on the exact bytes about to be committed.
    pub fn close(&mut self, stream: &mut Writable, approve: impl FnOnce(&[u8]) -> Result<bool>,
        work: &mut Work) -> Result<()>
    {
        self.owns(&stream.lease.as_ref().ok_or(Error::InvalidState)?.root)?;
        let lease = stream.lease.take().ok_or(Error::InvalidState)?;
        let bytes = std::mem::take(&mut stream.buffer);
        work.check(Access::QueryReadWrite)?;
        if !approve(&bytes)? { return Err(Error::Abort); }
        self.commit(lease.file, bytes, work)
    }

    pub fn sync_access(&self, handle: &Handle, context: Context, work: &mut Work)
        -> Result<SyncAccess>
    {
        if context != Context::DedicatedWorker { return Err(Error::InvalidState); }
        let id = self.locate(handle, Kind::File, work)?;
        work.check(Access::RequestReadWrite)?;
        Ok(SyncAccess { lease: Some(Lease::take(self, id, false)?), cursor: 0 })
    }

    fn retained(&self, access: &SyncAccess) -> Result<Id> {
        let lease = access.lease.as_ref().ok_or(Error::InvalidState)?;
        self.owns(&lease.root)?;
        Ok(lease.file)
    }

    pub fn size(&self, access: &SyncAccess) -> Result<usize> {
        Ok(self.file(self.retained(access)?)?.bytes.len())
    }

    pub fn flush(&self, access: &SyncAccess) -> Result<()> {
        // The retained bytes are already the backing store.
        self.retained(access).map(|_| ())
    }

    pub fn read(&self, access: &mut SyncAccess, dest: &mut [u8], at: Option<u64>, work: &mut Work)
        -> Result<usize>
    {
        self.read_transfer(access, dest, at, Transfer::Complete, work)
    }

    /// Only a known contiguous prefix may be exposed after a partial transfer.
    pub fn read_transfer(&self, access: &mut SyncAccess, dest: &mut [u8], at: Option<u64>,
        transfer: Transfer, work: &mut Work) -> Result<usize>
    {
        let data = &self.file(self.retained(access)?)?.bytes;
        let pos = offset(at.unwrap_or(access.cursor as u64), self.limits.file_bytes)?;
        work.charge(1)?;
        if pos > data.len() {
            access.cursor = data.len();
            return Ok(0);
        }
        let available = (data.len() - pos).min(dest.len());
        let count = match transfer {
            Transfer::Complete => available,
            Transfer::KnownPrefix(n) if n <= available => n,
            _ => 0,
        };
        work.charge(count)?;
        dest[..count].copy_from_slice(&data[pos..pos + count]);
        access.cursor = pos + count;
        Ok(count)
    }

    pub fn write_sync(&mut self, access: &mut SyncAccess, data: &[u8], at: Option<u64>,
        work: &mut Work) -> Result<usize>
    {
        self.write_transfer(access, data, at, Transfer::Complete, work)
    }

    pub fn write_transfer(&mut self, access: &mut SyncAccess, data: &[u8], at: Option<u64>,
        transfer: Transfer, work: &mut Work) -> Result<usize>
    {
        let id = self.retained(access)?;
        let pos = offset(at.unwrap_or(access.cursor as u64), self.limits.file_bytes)?;
        let old = &self.file(id)?.bytes;
        work.charge(1)?;
        self.projected(id, old.len().max(sum(pos, data.len())?))?;
        let count = match transfer {
            Transfer::Complete => data.len(),
            Transfer::KnownPrefix(n) if n <= data.len() => n,
            _ => return Err(Error::InvalidState),
        };
        if count != 0 || matches!(transfer, Transfer::Complete) {
            let bytes = replace(old, pos, &data[..count], work)?;
            self.commit(id, bytes, work)?;
        }
        access.cursor = pos + count;
        Ok(count)
    }

    pub fn truncate_sync(&mut self, access: &mut SyncAccess, size: u64, work: &mut Work) -> Result<()> {
        let id = self.retained(access)?;
        let size = offset(size, self.limits.file_bytes)?;
        self.projected(id, size)?;
        let bytes = resize_copy(&self.file(id)?.bytes, size, work)?;
        self.commit(id, bytes, work)?;
        access.cursor = access.cursor.min(size);
        Ok(())
    }
}
