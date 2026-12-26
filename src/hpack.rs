#![allow(dead_code)] // Not connected to the HTTP connection yet.

#[path = "hpack_huffman.rs"]
mod huffman;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const LOCAL_TABLE_SETTING: (u16, u32) = (1, 0);
const INITIAL: usize = 4096;
const STRING: usize = 16 * 1024;
const SECTION: usize = 64 * 1024;
const FIELDS: usize = 1024;
const BLOCK: usize = 256 * 1024;
const FRAMES: usize = 256;

type Pair<'a> = (&'a [u8], &'a [u8]);
const STATIC: [Pair<'static>; 61] = [
    (b":authority", b""),
    (b":method", b"GET"),
    (b":method", b"POST"),
    (b":path", b"/"),
    (b":path", b"/index.html"),
    (b":scheme", b"http"),
    (b":scheme", b"https"),
    (b":status", b"200"),
    (b":status", b"204"),
    (b":status", b"206"),
    (b":status", b"304"),
    (b":status", b"400"),
    (b":status", b"404"),
    (b":status", b"500"),
    (b"accept-charset", b""),
    (b"accept-encoding", b"gzip, deflate"),
    (b"accept-language", b""),
    (b"accept-ranges", b""),
    (b"accept", b""),
    (b"access-control-allow-origin", b""),
    (b"age", b""),
    (b"allow", b""),
    (b"authorization", b""),
    (b"cache-control", b""),
    (b"content-disposition", b""),
    (b"content-encoding", b""),
    (b"content-language", b""),
    (b"content-length", b""),
    (b"content-location", b""),
    (b"content-range", b""),
    (b"content-type", b""),
    (b"cookie", b""),
    (b"date", b""),
    (b"etag", b""),
    (b"expect", b""),
    (b"expires", b""),
    (b"from", b""),
    (b"host", b""),
    (b"if-match", b""),
    (b"if-modified-since", b""),
    (b"if-none-match", b""),
    (b"if-range", b""),
    (b"if-unmodified-since", b""),
    (b"last-modified", b""),
    (b"link", b""),
    (b"location", b""),
    (b"max-forwards", b""),
    (b"proxy-authenticate", b""),
    (b"proxy-authorization", b""),
    (b"range", b""),
    (b"referer", b""),
    (b"refresh", b""),
    (b"retry-after", b""),
    (b"server", b""),
    (b"set-cookie", b""),
    (b"strict-transport-security", b""),
    (b"transfer-encoding", b""),
    (b"user-agent", b""),
    (b"vary", b""),
    (b"via", b""),
    (b"www-authenticate", b""),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidPrefix, IntegerOverflow, IntegerValue, IntegerOctets, TruncatedInteger,
    MissingString, TruncatedString, EndSymbol, LongPadding, InvalidPadding,
    ZeroIndex, UnknownIndex, LateUpdate, TooManyUpdates, ReversedUpdates,
    UpdateAboveCeiling, MissingReduction, InsufficientReduction,
    StringLimit, SectionLimit, FieldLimit, BlockLimit, FrameLimit,
    ConnectionLimit, AggregateLimit, Allocation, Retired, NotAdmitted,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn section_only(self) -> bool {
        matches!(self, Self::StringLimit | Self::SectionLimit | Self::FieldLimit)
    }
}

#[derive(Clone, Copy)]
pub struct Bound {
    pub value: u64,
    pub octets: usize,
}

#[derive(Clone, Copy)]
pub struct Limits {
    pub field_index: Bound,
    pub name_index: Bound,
    pub encoded_length: Bound,
    pub table_update: Bound,
    pub table: usize,
    pub section: usize,
    pub string: usize,
    pub fields: usize,
    pub block: usize,
    pub frames: usize,
}

// The caller supplies a shared connection account and a shared aggregate account.
// Reserve the worst case up front, including vector slots, scratch and borrowed output.
pub struct Account(AtomicUsize);

impl Account {
    pub fn new(bytes: usize) -> Self {
        Self(AtomicUsize::new(bytes))
    }

    fn take(&self, bytes: usize, error: Error) -> Result<Lease<'_>> {
        self.0.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(bytes))
            .map_err(|_| error)?;
        Ok(Lease(self, bytes))
    }
}

struct Lease<'a>(&'a Account, usize);

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        self.0.0.fetch_add(self.1, Ordering::Relaxed);
    }
}

impl Limits {
    fn bounded(mut self) -> Self {
        self.section = self.section.min(SECTION);
        self.string = self.string.min(STRING);
        self.fields = self.fields.min(FIELDS);
        self.block = self.block.min(BLOCK);
        self.frames = self.frames.min(FRAMES);
        self.encoded_length.value = self.encoded_length.value.min(65536);
        self.table = self.table.min(u32::MAX as usize);
        self
    }

    fn reserve<'a>(&self, connection: &'a Account, aggregate: &'a Account)
        -> Result<[Lease<'a>; 2]>
    {
        // Two tables during transactional encoding. Each 32 bytes of table
        // accounting can require one pair of vector descriptors.
        let slots = std::mem::size_of::<Field>();
        let bytes = (self.table as u64) * 2 * (1 + slots.div_ceil(32) as u64)
            + (self.fields * slots + self.section + 2 * BLOCK + 2 * STRING) as u64
            + std::mem::size_of::<Decoder>() as u64 + std::mem::size_of::<Encoder>() as u64;
        let bytes = usize::try_from(bytes).map_err(|_| Error::ConnectionLimit)?;
        Ok([connection.take(bytes, Error::ConnectionLimit)?,
            aggregate.take(bytes, Error::AggregateLimit)?])
    }
}

fn mask(width: u8) -> Result<u8> {
    if !(1..=8).contains(&width) {
        return Err(Error::InvalidPrefix);
    }
    Ok(u8::MAX >> (8 - width))
}

fn integer(input: &mut &[u8], width: u8, bound: Bound) -> Result<u64> {
    let prefix = mask(width)?;
    let mut value = 0;
    let mut shift = 0u32;
    let mut count = 0;
    loop {
        if count == bound.octets {
            return Err(Error::IntegerOctets);
        }
        let (&byte, rest) = input.split_first().ok_or(Error::TruncatedInteger)?;
        *input = rest;
        count += 1;
        let more = if count == 1 {
            value = u64::from(byte & prefix);
            byte & prefix == prefix
        } else {
            let group = u64::from(byte & 127);
            if group > (u64::MAX - value).checked_shr(shift).unwrap_or(0) {
                return Err(Error::IntegerOverflow);
            }
            value += group.checked_shl(shift).unwrap_or(0);
            shift = shift.saturating_add(7);
            byte >= 128
        };
        if value > bound.value {
            return Err(Error::IntegerValue);
        }
        if !more {
            return Ok(value);
        }
    }
}

fn write_integer(out: &mut Vec<u8>, tag: u8, width: u8, mut n: u64, bound: Bound) -> Result<()> {
    let prefix = mask(width)?;
    if n > bound.value {
        return Err(Error::IntegerValue);
    }
    let mut bytes = [0; 11];
    bytes[0] = tag | n.min(prefix as u64) as u8;
    let mut used = 1;
    if n >= u64::from(prefix) {
        n -= u64::from(prefix);
        loop {
            bytes[used] = (n & 127) as u8 | if n >= 128 { 128 } else { 0 };
            used += 1;
            n >>= 7;
            if n == 0 {
                break;
            }
        }
    }
    if used > bound.octets {
        return Err(Error::IntegerOctets);
    }
    out.try_reserve_exact(used).map_err(|_| Error::Allocation)?;
    out.extend_from_slice(&bytes[..used]);
    Ok(())
}

fn copy(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    out.try_reserve_exact(data.len()).map_err(|_| Error::Allocation)?;
    out.extend_from_slice(data);
    Ok(out)
}

fn string(input: &mut &[u8], limits: Limits, refused: &mut Option<Error>) -> Result<Vec<u8>> {
    let coded = *input.first().ok_or(Error::MissingString)? >= 128;
    let len = integer(input, 7, limits.encoded_length)? as usize;
    let (bytes, rest) = input.split_at_checked(len).ok_or(Error::TruncatedString)?;
    *input = rest;
    // Even a refused field can still contribute to the dynamic table.
    let mut size = bytes.len();
    if coded {
        size = 0;
        huffman::decode(bytes, |_| { size += 1; Ok(()) })?;
    }
    if size > limits.string {
        refused.get_or_insert(Error::StringLimit);
    }
    if !coded {
        return copy(bytes);
    }
    let mut out = Vec::new();
    out.try_reserve_exact(size).map_err(|_| Error::Allocation)?;
    huffman::decode(bytes, |b| { out.push(b); Ok(()) })?;
    Ok(out)
}

fn write_string(out: &mut Vec<u8>, bytes: &[u8], coded: bool, limits: Limits) -> Result<()> {
    let len = if coded {
        bytes.iter().map(|&b| huffman::CODES[b as usize].1 as usize).sum::<usize>().div_ceil(8)
    } else {
        bytes.len()
    };
    write_integer(out, if coded { 128 } else { 0 }, 7, len as u64, limits.encoded_length)?;
    if out.len() + len > limits.block {
        return Err(Error::BlockLimit);
    }
    out.try_reserve_exact(len).map_err(|_| Error::Allocation)?;
    if coded {
        huffman::encode(bytes, out);
    } else {
        out.extend_from_slice(bytes);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Indexed, Incremental, Without, Never,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Field {
    pub name: Vec<u8>,
    pub value: Vec<u8>,
    pub form: Form,
}

impl Field {
    fn pair(&self) -> Pair<'_> {
        (&self.name, &self.value)
    }

    fn size(&self) -> usize {
        self.name.len() + self.value.len() + 32
    }

    fn duplicate(&self) -> Result<Self> {
        Ok(Self { name: copy(&self.name)?, value: copy(&self.value)?, form: self.form })
    }
}

#[derive(Default)]
struct Table {
    entries: VecDeque<Field>,
    size: usize,
    capacity: usize,
}

impl Table {
    fn get(&self, index: u64) -> Result<Pair<'_>> {
        let i = usize::try_from(index.checked_sub(1).ok_or(Error::ZeroIndex)?)
            .map_err(|_| Error::UnknownIndex)?;
        if let Some(&pair) = STATIC.get(i) {
            return Ok(pair);
        }
        self.entries.get(i - STATIC.len()).map(Field::pair).ok_or(Error::UnknownIndex)
    }

    fn find(&self, field: &Field, exact: bool) -> Option<u64> {
        STATIC.iter().copied().chain(self.entries.iter().map(Field::pair))
            .position(|(n, v)| n == field.name && (!exact || v == field.value))
            .map(|i| i as u64 + 1)
    }

    fn evict(&mut self, keep: usize) {
        while self.size > keep {
            if let Some(entry) = self.entries.pop_back() {
                self.size -= entry.size();
            } else {
                break;
            }
        }
    }

    fn resize(&mut self, size: usize) {
        self.capacity = size;
        self.evict(size);
    }

    fn insert(&mut self, field: &Field) -> Result<()> {
        let size = field.size();
        self.evict(self.capacity.saturating_sub(size));
        if size <= self.capacity {
            self.entries.try_reserve_exact(1).map_err(|_| Error::Allocation)?;
            self.entries.push_front(field.duplicate()?);
            self.size += size;
        }
        Ok(())
    }

    fn duplicate(&self) -> Result<Self> {
        let mut result = Self { capacity: self.capacity, ..Self::default() };
        for field in self.entries.iter().rev() {
            result.insert(field)?;
        }
        Ok(result)
    }
}

pub struct Decoder<'a> {
    limits: Limits,
    table: Table,
    ceiling: usize,
    reduction: Option<usize>,
    retired: bool,
    output: Vec<Field>,
    _leases: [Lease<'a>; 2],
}

impl<'a> Decoder<'a> {
    pub fn new(limits: Limits, connection: &'a Account, aggregate: &'a Account) -> Result<Self> {
        let limits = limits.bounded();
        let ceiling = INITIAL.min(limits.table);
        Ok(Self {
            limits, table: Table { capacity: ceiling, ..Table::default() }, ceiling,
            reduction: None, retired: false, output: Vec::new(),
            _leases: limits.reserve(connection, aggregate)?,
        })
    }

    pub fn acknowledged(&mut self, ceiling: usize) -> Result<()> {
        if ceiling > self.limits.table {
            return Err(Error::UpdateAboveCeiling);
        }
        self.ceiling = ceiling;
        if self.table.capacity > ceiling {
            self.reduction = Some(self.reduction.unwrap_or(ceiling).min(ceiling));
        }
        Ok(())
    }

    /// Supply one complete contiguous block, even for a discarded stream.
    pub fn decode(&mut self, block: &[u8], frames: usize) -> Result<&[Field]> {
        if self.retired {
            return Err(Error::Retired);
        }
        self.output.clear();
        if let Err(error) = self.read(block, frames) {
            self.output.clear();
            self.retired = !error.section_only();
            return Err(error);
        }
        Ok(&self.output)
    }

    fn read(&mut self, mut input: &[u8], frames: usize) -> Result<()> {
        if input.len() > self.limits.block {
            return Err(Error::BlockLimit);
        }
        if frames == 0 || frames > self.limits.frames {
            return Err(Error::FrameLimit);
        }
        let mut updates = 0;
        while input.first().is_some_and(|b| b & 0xe0 == 0x20) {
            if updates == 2 {
                return Err(Error::TooManyUpdates);
            }
            let n = integer(&mut input, 5, self.limits.table_update)?;
            if n > self.ceiling as u64 {
                return Err(Error::UpdateAboveCeiling);
            }
            if self.reduction.is_some_and(|min| n > min as u64) {
                return Err(Error::InsufficientReduction);
            }
            if updates == 1 && n < self.table.capacity as u64 {
                return Err(Error::ReversedUpdates);
            }
            self.reduction = None;
            self.table.resize(n as usize);
            updates += 1;
        }
        if self.reduction.is_some() {
            return Err(Error::MissingReduction);
        }
        let mut refused = None;
        let mut total = 0usize;
        let mut count = 0;
        while let Some(&tag) = input.first() {
            let field = if tag >= 128 {
                let index = integer(&mut input, 7, self.limits.field_index)?;
                let (name, value) = self.table.get(index)?;
                if refused.is_some() {
                    continue;
                }
                Field { name: copy(name)?, value: copy(value)?, form: Form::Indexed }
            } else {
                let (form, width) = match tag {
                    64.. => (Form::Incremental, 6),
                    32.. => return Err(Error::LateUpdate),
                    16.. => (Form::Never, 4),
                    _ => (Form::Without, 4),
                };
                let index = integer(&mut input, width, self.limits.name_index)?;
                let name = if index == 0 {
                    string(&mut input, self.limits, &mut refused)?
                } else {
                    copy(self.table.get(index)?.0)?
                };
                let value = string(&mut input, self.limits, &mut refused)?;
                Field { name, value, form }
            };
            if field.form == Form::Incremental {
                self.table.insert(&field)?;
            }
            count += 1;
            total = total.saturating_add(field.size());
            if field.name.len().max(field.value.len()) > self.limits.string {
                refused.get_or_insert(Error::StringLimit);
            }
            if count > self.limits.fields {
                refused.get_or_insert(Error::FieldLimit);
            }
            if total > self.limits.section {
                refused.get_or_insert(Error::SectionLimit);
            }
            if refused.is_none() {
                self.output.try_reserve_exact(1).map_err(|_| Error::Allocation)?;
                self.output.push(field);
            }
        }
        refused.map_or(Ok(()), Err)
    }
}

// Generic wire encoder. Only Requests selects the outgoing browser policy.
pub struct Encoder<'a> {
    limits: Limits,
    table: Table,
    ceiling: usize,
    smallest: Option<usize>,
    bytes: Vec<u8>,
    _leases: [Lease<'a>; 2],
}

impl<'a> Encoder<'a> {
    pub fn new(limits: Limits, connection: &'a Account, aggregate: &'a Account) -> Result<Self> {
        let limits = limits.bounded();
        let ceiling = INITIAL.min(limits.table);
        Ok(Self {
            limits, table: Table { capacity: ceiling, ..Table::default() }, ceiling,
            smallest: None, bytes: Vec::new(),
            _leases: limits.reserve(connection, aggregate)?,
        })
    }

    pub fn peer_setting(&mut self, ceiling: u32) {
        self.ceiling = self.limits.table.min(ceiling as usize);
        if self.table.capacity > self.ceiling {
            self.select(self.ceiling);
        }
    }

    pub fn capacity(&mut self, n: usize) -> Result<()> {
        if n > self.ceiling {
            return Err(Error::UpdateAboveCeiling);
        }
        self.select(n);
        Ok(())
    }

    fn select(&mut self, n: usize) {
        self.smallest = Some(self.smallest.unwrap_or(n).min(n));
        self.table.resize(n);
    }

    pub fn encode(&mut self, fields: &[Field], coded: bool) -> Result<&[u8]> {
        self.build(fields, coded, false)
    }

    fn build(&mut self, fields: &[Field], coded: bool, requests: bool) -> Result<&[u8]> {
        let limits = self.limits;
        if fields.len() > limits.fields {
            return Err(Error::FieldLimit);
        }
        let mut total = 0;
        for f in fields {
            if f.name.len().max(f.value.len()) > limits.string {
                return Err(Error::StringLimit);
            }
            total += f.size();
            if total > limits.section {
                return Err(Error::SectionLimit);
            }
        }
        // Commit the table only once the complete block can be returned.
        self.bytes.clear();
        let mut table = self.table.duplicate()?;
        let out = &mut self.bytes;
        if let Some(min) = self.smallest {
            write_integer(out, 32, 5, min as u64, limits.table_update)?;
            if min != table.capacity {
                write_integer(out, 32, 5, table.capacity as u64, limits.table_update)?;
            }
        }
        for f in fields {
            let form = if requests { Form::Never } else { f.form };
            let (tag, width) = match form {
                Form::Indexed => {
                    let index = table.find(f, true).ok_or(Error::UnknownIndex)?;
                    write_integer(out, 128, 7, index, limits.field_index)?;
                    continue;
                }
                Form::Incremental => (64, 6),
                Form::Never => (16, 4),
                Form::Without => (0, 4),
            };
            let name = table.find(f, false).unwrap_or(0);
            write_integer(out, tag, width, name, limits.name_index)?;
            if name == 0 {
                write_string(out, &f.name, coded, limits)?;
            }
            write_string(out, &f.value, coded, limits)?;
            if form == Form::Incremental {
                table.insert(f)?;
            }
        }
        if out.len() > limits.block {
            return Err(Error::BlockLimit);
        }
        self.table = table;
        self.smallest = None;
        Ok(out)
    }
}

pub struct Requests<'a>(Encoder<'a>);

impl<'a> Requests<'a> {
    pub fn new(limits: Limits, connection: &'a Account, aggregate: &'a Account) -> Result<Self> {
        let mut encoder = Encoder::new(limits, connection, aggregate)?;
        encoder.select(0);
        Ok(Self(encoder))
    }

    pub fn peer_setting(&mut self, ceiling: u32) {
        self.0.peer_setting(ceiling);
    }

    pub fn encode(&mut self, admitted: bool, fields: &[Field], coded: bool) -> Result<&[u8]> {
        if !admitted {
            return Err(Error::NotAdmitted);
        }
        self.0.build(fields, coded, true)
    }
}

#[cfg(test)]
#[path = "hpack_tests.rs"]
mod tests;
