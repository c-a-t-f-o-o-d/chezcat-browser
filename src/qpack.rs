#![allow(dead_code)]

#[path = "hpack_huffman.rs"]
mod huffman;
#[path = "qpack_static.rs"]
mod registry;
use registry::STATIC;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const MAX: u64 = (1 << 62) - 1;
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub capacity: usize,
    pub blocked: usize,
    pub outstanding: usize,
    pub fields: usize,
    pub section_bytes: usize,
    pub wire_bytes: usize,
    pub string_bytes: usize,
    pub instructions: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    EncoderStream,
    DecoderStream,
    Decompression,
    Limit,
    Cancelled,
    BlockedLimit,
    Pinned,
    Truncated,
    Overflow,
    EndSymbol,
    LongPadding,
    InvalidPadding,
}
use Error::*;
type Result<T> = std::result::Result<T, Error>;
type Cancel<'a> = &'a dyn Fn() -> bool;
fn poll(c: Cancel) -> Result<()> {
    if c() {
        Err(Cancelled)
    } else {
        Ok(())
    }
}
fn ensure(ok: bool, err: Error) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(err)
    }
}
fn map_error(e: Error, wire: Error) -> Error {
    match e {
        Limit | Cancelled | BlockedLimit | Pinned => e,
        _ => wire,
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: Vec<u8>,
    pub value: Vec<u8>,
    pub never: bool,
}
impl Field {
    pub fn new(name: &[u8], value: &[u8]) -> Self {
        Self {
            name: name.to_vec(),
            value: value.to_vec(),
            never: false,
        }
    }
    fn size(&self, l: Limits) -> Result<usize> {
        ensure(
            self.name.len() <= l.string_bytes && self.value.len() <= l.string_bytes,
            Limit,
        )?;
        self.name
            .len()
            .checked_add(self.value.len())
            .and_then(|v| v.checked_add(32))
            .ok_or(Limit)
    }
}
pub fn static_field(n: u64) -> Result<Field> {
    let (name, value) = STATIC
        .get(usize::try_from(n).map_err(|_| Decompression)?)
        .ok_or(Decompression)?;
    Ok(Field::new(name.as_bytes(), value.as_bytes()))
}
fn index(base: u64, n: u64, post: bool) -> Result<u64> {
    if post {
        base.checked_add(n)
            .filter(|&x| x < MAX)
            .ok_or(Decompression)
    } else {
        base.checked_sub(n)
            .and_then(|x| x.checked_sub(1))
            .ok_or(Decompression)
    }
}
struct Input<'a>(&'a [u8]);
impl Input<'_> {
    fn peek(&self) -> Result<u8> {
        self.0.first().copied().ok_or(Truncated)
    }
    fn int(&mut self, bits: u8) -> Result<u64> {
        let mask = 255u8 >> (8 - bits);
        let mut n = u64::from(self.peek()? & mask);
        self.0 = &self.0[1..];
        if n < mask.into() {
            return Ok(n);
        }
        for shift in (0..=56).step_by(7) {
            let b = self.peek()?;
            self.0 = &self.0[1..];
            let chunk = u64::from(b & 127) << shift;
            ensure(chunk <= MAX - n, Overflow)?;
            n += chunk;
            if b < 128 {
                return Ok(n);
            }
        }
        Err(Overflow)
    }
    fn string(&mut self, bits: u8, l: Limits, c: Cancel) -> Result<Vec<u8>> {
        let h = self.peek()? & (1 << bits) != 0;
        let len = usize::try_from(self.int(bits)?).map_err(|_| Limit)?;
        ensure(len <= l.wire_bytes, Limit)?;
        let (b, rest) = self.0.split_at_checked(len).ok_or(Truncated)?;
        self.0 = rest;
        if !h {
            ensure(len <= l.string_bytes, Limit)?;
            return Ok(b.to_vec());
        }
        let mut out = vec![];
        huffman::decode(b, |x| {
            poll(c)?;
            ensure(out.len() < l.string_bytes, Limit)?;
            out.push(x);
            Ok(())
        })?;
        Ok(out)
    }
}
struct Output {
    b: Vec<u8>,
    l: Limits,
}
impl Output {
    fn new(l: Limits) -> Self {
        Self { b: vec![], l }
    }
    fn put(&mut self, v: &[u8]) -> Result<()> {
        ensure(v.len() <= self.l.wire_bytes - self.b.len(), Limit)?;
        self.b.extend(v);
        Ok(())
    }
    fn int(&mut self, prefix: u8, bits: u8, mut n: u64) -> Result<()> {
        ensure(n <= MAX, Overflow)?;
        let mask = 255u8 >> (8 - bits);
        if n < mask as u64 {
            return self.put(&[prefix | n as u8]);
        }
        self.put(&[prefix | mask])?;
        n -= mask as u64;
        while n >= 128 {
            self.put(&[n as u8 | 128])?;
            n >>= 7
        }
        self.put(&[n as u8])
    }
    fn string(&mut self, prefix: u8, bits: u8, v: &[u8], h: bool, c: Cancel) -> Result<()> {
        ensure(v.len() <= self.l.string_bytes, Limit)?;
        if !h {
            self.int(prefix, bits, v.len() as u64)?;
            return self.put(v);
        }
        let mut size = 0usize;
        for &x in v {
            poll(c)?;
            size = size
                .checked_add(huffman::CODES[x as usize].1 as usize)
                .ok_or(Limit)?
        }
        let n = size.div_ceil(8);
        self.int(prefix | (1 << bits), bits, n as u64)?;
        ensure(n <= self.l.wire_bytes - self.b.len(), Limit)?;
        huffman::encode(v, &mut self.b);
        Ok(())
    }
}
#[derive(Clone, Debug)]
struct Entry {
    field: Field,
    size: usize,
    refs: usize,
}
#[derive(Clone, Default)]
struct Table {
    cap: usize,
    used: usize,
    count: u64,
    rows: VecDeque<Entry>,
}
impl Table {
    fn offset(&self, n: u64) -> Result<usize> {
        let start = self.count - self.rows.len() as u64;
        ensure(n >= start && n < self.count, Decompression)?;
        Ok((n - start) as usize)
    }
    fn get(&self, n: u64) -> Result<&Field> {
        Ok(&self.rows[self.offset(n)?].field)
    }
    fn trim(&mut self, target: usize, known: u64, c: Cancel) -> Result<()> {
        let mut size = self.used;
        let mut drop_count = 0;
        let first = self.count - self.rows.len() as u64;
        for row in &self.rows {
            if size <= target {
                break;
            }
            poll(c)?;
            ensure(row.refs == 0 && first + (drop_count as u64) < known, Pinned)?;
            size -= row.size;
            drop_count += 1
        }
        self.rows.drain(..drop_count);
        self.used = size;
        Ok(())
    }
    fn command(&mut self, cmd: Command, l: Limits, known: u64, c: Cancel) -> Result<()> {
        ensure(l.capacity > 0, EncoderStream)?;
        let field = match cmd {
            Command::Capacity(cap) => {
                ensure(cap <= l.capacity, EncoderStream)?;
                self.trim(cap, known, c)?;
                self.cap = cap;
                return Ok(());
            }
            Command::Insert { name, value } => Field {
                name,
                value,
                never: false,
            },
            Command::InsertName { fixed, n, value } => {
                let name = if fixed {
                    static_field(n)?.name
                } else {
                    self.get(index(self.count, n, false)?)?.name.clone()
                };
                Field {
                    name,
                    value,
                    never: false,
                }
            }
            Command::Duplicate(n) => self.get(index(self.count, n, false)?)?.clone(),
        };
        let size = field.size(l)?;
        ensure(size <= self.cap, EncoderStream)?;
        ensure(self.count < MAX, Overflow)?;
        self.trim(self.cap - size, known, c)?;
        self.used += size;
        self.count += 1;
        self.rows.push_back(Entry {
            field,
            size,
            refs: 0,
        });
        Ok(())
    }
}
#[derive(Debug)]
pub enum Command {
    Capacity(usize),
    Insert { name: Vec<u8>, value: Vec<u8> },
    InsertName { fixed: bool, n: u64, value: Vec<u8> },
    Duplicate(u64),
}
impl Command {
    fn read(r: &mut Input, l: Limits, c: Cancel) -> Result<Self> {
        let b = r.peek()?;
        Ok(if b & 128 != 0 {
            Self::InsertName {
                fixed: b & 64 != 0,
                n: r.int(6)?,
                value: r.string(7, l, c)?,
            }
        } else if b & 64 != 0 {
            Self::Insert {
                name: r.string(5, l, c)?,
                value: r.string(7, l, c)?,
            }
        } else if b & 32 != 0 {
            Self::Capacity(usize::try_from(r.int(5)?).map_err(|_| Limit)?)
        } else {
            Self::Duplicate(r.int(5)?)
        })
    }
    fn write(&self, w: &mut Output, h: bool, c: Cancel) -> Result<()> {
        match self {
            Self::Capacity(n) => w.int(32, 5, *n as u64),
            Self::Duplicate(n) => w.int(0, 5, *n),
            Self::InsertName { fixed, n, value } => {
                w.int(if *fixed { 192 } else { 128 }, 6, *n)?;
                w.string(0, 7, value, h, c)
            }
            Self::Insert { name, value } => {
                w.string(64, 5, name, h, c)?;
                w.string(0, 7, value, h, c)
            }
        }
    }
}
#[derive(Clone)]
struct References {
    required: u64,
    entries: BTreeSet<u64>,
}
#[derive(Clone)]
pub struct Encoder {
    l: Limits,
    table: Table,
    known: u64,
    sent: BTreeMap<u64, VecDeque<References>>,
    partial: Vec<u8>,
}
impl Encoder {
    pub fn new(l: Limits) -> Self {
        Self {
            l,
            table: Table::default(),
            known: 0,
            sent: BTreeMap::new(),
            partial: vec![],
        }
    }
    pub fn command(&mut self, cmd: Command, h: bool, c: Cancel) -> Result<Vec<u8>> {
        poll(c)?;
        let mut w = Output::new(self.l);
        cmd.write(&mut w, h, c)?;
        self.table
            .command(cmd, self.l, self.known, c)
            .map_err(|e| map_error(e, EncoderStream))?;
        Ok(w.b)
    }
    fn blocked(&self, id: u64) -> bool {
        self.sent
            .get(&id)
            .is_some_and(|q| q.iter().any(|s| s.required > self.known))
    }
    fn block_count(&self) -> usize {
        self.sent.keys().filter(|&&id| self.blocked(id)).count()
    }
    pub fn section(
        &mut self,
        stream: u64,
        base: u64,
        fields: &[Field],
        h: bool,
        c: Cancel,
    ) -> Result<Vec<u8>> {
        poll(c)?;
        ensure(stream <= MAX && base <= MAX, Overflow)?;
        ensure(fields.len() <= self.l.fields, Limit)?;
        let mut w = Output::new(self.l);
        let mut refs = BTreeSet::new();
        let mut space = self.l.section_bytes;
        let may_block = self.blocked(stream) || self.block_count() < self.l.blocked;
        for f in fields {
            poll(c)?;
            space = space.checked_sub(f.size(self.l)?).ok_or(Limit)?;
            let fixed = STATIC.iter().position(|x| x.0.as_bytes() == f.name);
            if !f.never {
                if let Some(n) = STATIC
                    .iter()
                    .position(|x| x.0.as_bytes() == f.name && x.1.as_bytes() == f.value)
                {
                    w.int(192, 6, n as u64)?;
                    continue;
                }
            }
            let mut dynamic = None;
            for (distance, row) in self.table.rows.iter().rev().enumerate() {
                poll(c)?;
                let n = self.table.count - 1 - distance as u64;
                if (!may_block && n >= self.known) || row.field.name != f.name {
                    continue;
                }
                if !f.never && row.field.value == f.value {
                    dynamic = Some((n, true));
                    break;
                }
                if fixed.is_none() && dynamic.is_none() {
                    dynamic = Some((n, false))
                }
            }
            if let Some((n, exact)) = dynamic {
                refs.insert(n);
                match (n < base, exact) {
                    (true, true) => w.int(128, 6, base - 1 - n)?,
                    (false, true) => w.int(16, 4, n - base)?,
                    (true, false) => w.int(64 | ((f.never as u8) << 5), 4, base - 1 - n)?,
                    (false, false) => w.int((f.never as u8) << 3, 3, n - base)?,
                }
                if exact {
                    continue;
                }
            } else if let Some(n) = fixed {
                w.int(80 | ((f.never as u8) << 5), 4, n as u64)?
            } else {
                w.string(32 | ((f.never as u8) << 4), 3, &f.name, h, c)?
            }
            w.string(0, 7, &f.value, h, c)?
        }
        let required = refs.last().map_or(0, |n| n + 1);
        let mut out = Output::new(self.l);
        let range = 2 * (self.l.capacity / 32) as u64;
        let encoded = if required == 0 {
            0
        } else {
            required % range + 1
        };
        out.int(0, 8, encoded)?;
        if base < required {
            out.int(128, 7, required - base - 1)?
        } else {
            out.int(0, 7, base - required)?
        }
        out.put(&w.b)?;
        if required > 0 {
            ensure(
                self.sent.values().map(VecDeque::len).sum::<usize>() < self.l.outstanding,
                Limit,
            )?;
            for &n in &refs {
                let k = self.table.offset(n)?;
                self.table.rows[k].refs += 1
            }
            self.sent.entry(stream).or_default().push_back(References {
                required,
                entries: refs,
            })
        }
        Ok(out.b)
    }
    fn release(&mut self, id: u64, ack: bool, c: Cancel) -> Result<()> {
        let Some(q) = self.sent.get_mut(&id) else {
            return ensure(!ack, DecoderStream);
        };
        while let Some(section) = q.pop_front() {
            poll(c)?;
            for n in section.entries {
                let k = self.table.offset(n)?;
                self.table.rows[k].refs = self.table.rows[k]
                    .refs
                    .checked_sub(1)
                    .ok_or(DecoderStream)?
            }
            if ack {
                self.known = self.known.max(section.required);
                break;
            }
        }
        if q.is_empty() {
            self.sent.remove(&id);
        }
        Ok(())
    }
    pub fn feedback(&mut self, b: &[u8], c: Cancel) -> Result<()> {
        poll(c)?;
        let mut next = self.clone();
        fragments(&mut next.partial, b, self.l, DecoderStream, c, |r| {
            let first = r.peek()?;
            let n = r.int(if first & 128 != 0 { 7 } else { 6 })?;
            Ok((first, n))
        })?
        .into_iter()
        .try_for_each(|(first, n)| {
            if first >= 64 {
                next.release(n, first >= 128, c)
            } else {
                ensure(n != 0 && n <= next.table.count - next.known, DecoderStream)?;
                next.known += n;
                Ok(())
            }
        })?;
        *self = next;
        Ok(())
    }
    pub fn pending_bytes(&self) -> usize {
        self.partial.len()
    }
}
fn fragments<T>(
    partial: &mut Vec<u8>,
    b: &[u8],
    l: Limits,
    err: Error,
    c: Cancel,
    mut parse: impl FnMut(&mut Input) -> Result<T>,
) -> Result<Vec<T>> {
    ensure(b.len() <= l.wire_bytes.saturating_sub(partial.len()), Limit)?;
    partial.extend(b);
    let mut r = Input(partial);
    let mut out = vec![];
    while !r.0.is_empty() {
        poll(c)?;
        ensure(out.len() < l.instructions, Limit)?;
        let before = r.0;
        match parse(&mut r) {
            Ok(v) => out.push(v),
            Err(Truncated) => {
                r.0 = before;
                break;
            }
            Err(e) => return Err(map_error(e, err)),
        }
    }
    let n = partial.len() - r.0.len();
    partial.drain(..n);
    Ok(out)
}

fn required(encoded: u64, total: u64, capacity: usize) -> Result<u64> {
    if encoded == 0 {
        return Ok(0);
    }
    let slots = (capacity / 32) as u64;
    let period = slots * 2;
    ensure(encoded <= period, Decompression)?;
    let upper = total + slots;
    let distance = (upper % period + period - (encoded - 1)) % period;
    let n = upper.checked_sub(distance).ok_or(Decompression)?;
    ensure(n != 0 && n <= MAX, Decompression)?;
    Ok(n)
}
#[derive(Clone)]
enum Line {
    Literal(Field),
    Dynamic(u64, Option<Vec<u8>>, bool),
}
#[derive(Clone)]
struct Section {
    required: u64,
    lines: Vec<Line>,
}
impl Section {
    fn parse(b: &[u8], t: &Table, l: Limits, c: Cancel) -> Result<Self> {
        let mut r = Input(b);
        let required = required(r.int(8)?, t.count, l.capacity)?;
        let minus = r.peek()? & 128 != 0;
        let delta = r.int(7)?;
        let base = if minus {
            required.checked_sub(delta + 1).ok_or(Decompression)?
        } else {
            required + delta
        };
        let mut lines = vec![];
        let mut highest = 0;
        let mut space = l.section_bytes;
        while !r.0.is_empty() {
            poll(c)?;
            ensure(lines.len() < l.fields, Limit)?;
            let tag = r.peek()?;
            let (fixed, post, literal, never, bits) = match tag {
                128..=255 => (tag & 64 != 0, false, false, false, 6),
                64..=127 => (tag & 16 != 0, false, true, tag & 32 != 0, 4),
                32..=63 => {
                    let f = Field {
                        name: r.string(3, l, c)?,
                        value: r.string(7, l, c)?,
                        never: tag & 16 != 0,
                    };
                    space = space.checked_sub(f.size(l)?).ok_or(Limit)?;
                    lines.push(Line::Literal(f));
                    continue;
                }
                16..=31 => (false, true, false, false, 4),
                _ => (false, true, true, tag & 8 != 0, 3),
            };
            let n = r.int(bits)?;
            let val = if literal {
                Some(r.string(7, l, c)?)
            } else {
                None
            };
            if fixed {
                let mut f = static_field(n)?;
                if let Some(v) = val {
                    f.value = v;
                    f.never = never
                }
                space = space.checked_sub(f.size(l)?).ok_or(Limit)?;
                lines.push(Line::Literal(f))
            } else {
                let absolute = index(base, n, post)?;
                ensure(
                    absolute < required && absolute >= t.count - t.rows.len() as u64,
                    Decompression,
                )?;
                highest = highest.max(absolute + 1);
                space = space
                    .checked_sub(32)
                    .and_then(|s| s.checked_sub(val.as_ref().map_or(0, Vec::len)))
                    .ok_or(Limit)?;
                lines.push(Line::Dynamic(absolute, val, never))
            }
        }
        ensure(highest == required, Decompression)?;
        Ok(Self { required, lines })
    }
    fn fields(&self, t: &Table, l: Limits, c: Cancel) -> Result<Vec<Field>> {
        let mut space = l.section_bytes;
        let mut out = Vec::new();
        for line in &self.lines {
            poll(c)?;
            let f = match line {
                Line::Literal(f) => f.clone(),
                Line::Dynamic(n, Some(v), never) => Field {
                    name: t.get(*n)?.name.clone(),
                    value: v.clone(),
                    never: *never,
                },
                Line::Dynamic(n, None, _) => t.get(*n)?.clone(),
            };
            space = space.checked_sub(f.size(l)?).ok_or(Limit)?;
            out.push(f)
        }
        Ok(out)
    }
}
#[derive(Debug, PartialEq, Eq)]
pub struct Decoded {
    pub fields: Vec<Field>,
    pub feedback: Vec<u8>,
}
#[derive(Clone)]
pub struct Decoder {
    l: Limits,
    table: Table,
    reported: u64,
    queued: BTreeMap<u64, VecDeque<Section>>,
    partial: Vec<u8>,
}
impl Decoder {
    pub fn new(l: Limits) -> Self {
        Self {
            l,
            table: Table::default(),
            reported: 0,
            queued: BTreeMap::new(),
            partial: vec![],
        }
    }
    pub fn pending_bytes(&self) -> usize {
        self.partial.len()
    }
    pub fn instructions(&mut self, b: &[u8], c: Cancel) -> Result<()> {
        poll(c)?;
        ensure(self.l.capacity != 0 || b.is_empty(), EncoderStream)?;
        let mut next = self.clone();
        for cmd in fragments(&mut next.partial, b, self.l, EncoderStream, c, |r| {
            Command::read(r, self.l, c)
        })? {
            poll(c)?;
            next.table
                .command(cmd, self.l, MAX, c)
                .map_err(|e| match e {
                    Cancelled | Limit => e,
                    _ => EncoderStream,
                })?
        }
        *self = next;
        Ok(())
    }
    pub fn blocked(&self) -> usize {
        self.queued
            .values()
            .filter(|q| q.iter().any(|s| s.required > self.table.count))
            .count()
    }
    pub fn increment(&mut self) -> Result<Vec<u8>> {
        let mut w = Output::new(self.l);
        let n = self.table.count - self.reported;
        if n != 0 {
            w.int(0, 6, n)?;
            self.reported = self.table.count
        }
        Ok(w.b)
    }
    pub fn cancel(&mut self, id: u64) -> Result<Vec<u8>> {
        let mut w = Output::new(self.l);
        w.int(64, 6, id)?;
        self.queued.remove(&id);
        Ok(w.b)
    }
    fn deliver(&mut self, id: u64, s: &Section, c: Cancel) -> Result<Decoded> {
        let fields = s.fields(&self.table, self.l, c)?;
        let mut w = Output::new(self.l);
        if s.required > 0 {
            w.int(128, 7, id)?;
            self.reported = self.reported.max(s.required)
        }
        Ok(Decoded {
            fields,
            feedback: w.b,
        })
    }
    /// A queued section retains its original absolute indices even across insert-count wrap.
    pub fn section(&mut self, id: u64, b: &[u8], c: Cancel) -> Result<Option<Decoded>> {
        poll(c)?;
        ensure(id <= MAX, Overflow)?;
        ensure(b.len() <= self.l.wire_bytes, Limit)?;
        let s =
            Section::parse(b, &self.table, self.l, c).map_err(|e| map_error(e, Decompression))?;
        if s.required <= self.table.count && !self.queued.contains_key(&id) {
            return self.deliver(id, &s, c).map(Some);
        }
        if s.required > self.table.count
            && !self
                .queued
                .get(&id)
                .is_some_and(|q| q.iter().any(|s| s.required > self.table.count))
        {
            ensure(self.blocked() < self.l.blocked, BlockedLimit)?
        }
        ensure(
            self.queued.values().map(VecDeque::len).sum::<usize>() < self.l.outstanding,
            Limit,
        )?;
        self.queued.entry(id).or_default().push_back(s);
        Ok(None)
    }
    pub fn take(&mut self, id: u64, c: Cancel) -> Result<Option<Decoded>> {
        poll(c)?;
        let Some(s) = self.queued.get(&id).and_then(|q| q.front()) else {
            return Ok(None);
        };
        if s.required > self.table.count {
            return Ok(None);
        }
        let v = self.deliver(id, &s.clone(), c)?;
        if let Some(q) = self.queued.get_mut(&id) {
            q.pop_front();
            if q.is_empty() {
                self.queued.remove(&id);
            }
        }
        Ok(Some(v))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const L: Limits = Limits {
        capacity: 220,
        blocked: 1,
        outstanding: 10,
        fields: 128,
        section_bytes: 8192,
        wire_bytes: 8192,
        string_bytes: 1024,
        instructions: 128,
    };
    const C: Cancel = &|| false;
    fn hex(s: &str) -> Vec<u8> {
        s.as_bytes()
            .chunks_exact(2)
            .map(|x| u8::from_str_radix(std::str::from_utf8(x).unwrap(), 16).unwrap())
            .collect()
    }
    #[test]
    fn appendix_b() {
        let mut e = Encoder::new(L);
        let mut d = Decoder::new(L);
        let path = Field::new(b":path", b"/index.html");
        let first = e
            .section(0, 0, std::slice::from_ref(&path), false, C)
            .unwrap();
        assert_eq!(first, hex("0000510b2f696e6465782e68746d6c"));
        assert_eq!(d.section(0, &first, C).unwrap().unwrap().fields, [path]);
        let a = Field::new(b":authority", b"www.example.com");
        let p = Field::new(b":path", b"/sample/path");
        let mut instructions = e.command(Command::Capacity(220), false, C).unwrap();
        for (n, f) in [(0, &a), (1, &p)] {
            instructions.extend(
                e.command(
                    Command::InsertName {
                        fixed: true,
                        n,
                        value: f.value.clone(),
                    },
                    false,
                    C,
                )
                .unwrap(),
            )
        }
        assert_eq!(
            instructions,
            hex("3fbd01c00f7777772e6578616d706c652e636f6dc10c2f73616d706c652f70617468")
        );
        let pair = [a.clone(), p];
        let block = e.section(4, 0, &pair, false, C).unwrap();
        assert_eq!(block, hex("03811011"));
        assert_eq!(e.table.used, 106);
        assert_eq!(e.table.rows[0].refs, 1);
        assert_eq!(d.section(4, &block, C), Ok(None));
        assert_eq!(d.blocked(), 1);
        assert_eq!(d.section(8, &block, C), Err(BlockedLimit));
        for x in instructions {
            d.instructions(&[x], C).unwrap()
        }
        assert_eq!(d.pending_bytes(), 0);
        let decoded = d.take(4, C).unwrap().unwrap();
        assert_eq!(decoded.fields, pair);
        assert_eq!(decoded.feedback, [0x84]);
        e.feedback(&decoded.feedback, C).unwrap();
        assert_eq!(e.known, 2);
        assert_eq!(e.table.rows[0].refs, 0);
        let custom = Field::new(b"custom-key", b"custom-value");
        let literal = e
            .command(
                Command::Insert {
                    name: custom.name.clone(),
                    value: custom.value.clone(),
                },
                false,
                C,
            )
            .unwrap();
        assert_eq!(
            literal,
            hex("4a637573746f6d2d6b65790c637573746f6d2d76616c7565")
        );
        d.instructions(&literal, C).unwrap();
        let inc = d.increment().unwrap();
        assert_eq!(inc, [1]);
        e.feedback(&inc, C).unwrap();
        assert_eq!(e.table.used, 160);
        assert_eq!(e.known, 3);
        let dup = e.command(Command::Duplicate(2), false, C).unwrap();
        assert_eq!(dup, [2]);
        let third = e
            .section(8, 4, &[a, static_field(1).unwrap(), custom], false, C)
            .unwrap();
        assert_eq!(third, hex("050080c181"));
        assert_eq!(e.table.used, 217);
        assert_eq!(d.section(8, &third, C), Ok(None));
        let cancel = d.cancel(8).unwrap();
        assert_eq!(cancel, [0x48]);
        e.feedback(&cancel, C).unwrap();
        assert_eq!(e.known, 3);
        assert_eq!(e.table.rows[3].refs, 0);
        d.instructions(&dup, C).unwrap();
        let last = e
            .command(
                Command::InsertName {
                    fixed: false,
                    n: 1,
                    value: b"custom-value2".to_vec(),
                },
                false,
                C,
            )
            .unwrap();
        assert_eq!(last, hex("810d637573746f6d2d76616c756532"));
        d.instructions(&last, C).unwrap();
        assert_eq!((e.table.used, d.table.used), (215, 215));
        assert!(d.table.get(0).is_err());
        assert_eq!(d.table.get(4).unwrap().name, b"custom-key")
    }
    #[test]
    fn table_and_huffman() {
        let mut e = Encoder::new(L);
        let mut d = Decoder::new(L);
        let all = (0..99)
            .map(|n| static_field(n).unwrap())
            .collect::<Vec<_>>();
        let block = e.section(0, 0, &all, false, C).unwrap();
        assert_eq!(d.section(0, &block, C).unwrap().unwrap().fields, all);
        let mut f = Field::new(b"custom-key", b"www.example.com");
        f.never = true;
        let b = e.section(0, 0, &[f.clone()], true, C).unwrap();
        assert!(b.ends_with(&hex("8cf1e3c2e5f23a6ba0ab90f4ff")));
        assert_eq!(d.section(0, &b, C).unwrap().unwrap().fields, [f.clone()]);
        for cmd in [
            Command::Capacity(120),
            Command::Insert {
                name: f.name.clone(),
                value: b"v".to_vec(),
            },
        ] {
            d.instructions(&e.command(cmd, true, C).unwrap(), C)
                .unwrap()
        }
        for base in [0, 1] {
            let b = e
                .section(400, base, &[f.clone(), f.clone()], true, C)
                .unwrap();
            let v = d.section(400, &b, C).unwrap().unwrap();
            assert_eq!(v.fields, [f.clone(), f.clone()]);
            assert_eq!(e.table.rows[0].refs, 1);
            assert_eq!(e.command(Command::Capacity(0), false, C), Err(Pinned));
            for byte in v.feedback {
                e.feedback(&[byte], C).unwrap()
            }
            assert_eq!(e.table.rows[0].refs, 0);
        }
        e.command(Command::Capacity(0), false, C).unwrap();
        assert_eq!(e.table.used, 0)
    }
    #[test]
    fn prefix_wrap_and_errors() {
        assert_eq!(required(4, 10, 100), Ok(9));
        assert_eq!(required(1, 0, 0), Err(Decompression));
        for bits in 3..=8 {
            for n in [0, 7, 31, 127, 255, MAX] {
                let mut w = Output::new(L);
                w.int(0, bits, n).unwrap();
                assert_eq!(Input(&w.b).int(bits), Ok(n))
            }
        }
        let mut d = Decoder::new(L);
        let mut e = Encoder::new(L);
        for b in [
            &[][..],
            &[0, 128],
            &[0, 0, 128],
            &[0, 0, 255, 36],
            &[0, 0, 16],
            &[2, 0, 193],
            &[0, 0, 0x51, 0x81, 0],
            &[0, 0, 0x51, 129, 255],
            &[0, 0, 0x51, 132, 255, 255, 255, 255],
        ] {
            assert_eq!(d.section(0, b, C), Err(Decompression))
        }
        for b in [&[0][..], &[0xff, 36, 0], &[0x3f, 0xbe, 1], &[64, 0]] {
            assert_eq!(d.instructions(b, C), Err(EncoderStream))
        }
        for b in [&[0][..], &[1], &[128], &[255; 11]] {
            assert_eq!(e.feedback(b, C), Err(DecoderStream))
        }
        assert_eq!(e.section(MAX + 1, 0, &[], false, C), Err(Overflow));
        assert_eq!(e.feedback(&[], &|| true), Err(Cancelled));
        assert_eq!(d.section(1, &[], &|| true), Err(Cancelled));
        let mut tiny = Decoder::new(Limits {
            string_bytes: 1,
            ..L
        });
        assert_eq!(tiny.section(0, &[0, 0, 0xc1], C), Err(Limit));
        assert_eq!(Input(&[]).int(8), Err(Truncated));
        assert_eq!(Input(&[255; 10]).int(8), Err(Overflow))
    }
    #[test]
    fn queues_and_credit() {
        let mut e = Encoder::new(L);
        let mut d = Decoder::new(L);
        let mut cmd = e.command(Command::Capacity(80), false, C).unwrap();
        let x = Field::new(b"x", b"v");
        cmd.extend(
            e.command(
                Command::Insert {
                    name: x.name.clone(),
                    value: x.value.clone(),
                },
                false,
                C,
            )
            .unwrap(),
        );
        for _ in 0..2 {
            let b = e.section(4, 1, std::slice::from_ref(&x), false, C).unwrap();
            assert_eq!(d.section(4, &b, C), Ok(None))
        }
        assert_eq!(e.table.rows[0].refs, 2);
        assert_eq!(d.blocked(), 1);
        let b = e.section(8, 0, &[x], false, C).unwrap();
        assert_eq!(b[0], 0);
        d.instructions(&cmd, C).unwrap();
        for expected in [1, 0] {
            let v = d.take(4, C).unwrap().unwrap();
            e.feedback(&v.feedback, C).unwrap();
            assert_eq!(e.table.rows[0].refs, expected)
        }
        assert_eq!(d.take(4, C), Ok(None));
        assert_eq!(d.increment(), Ok(vec![]));
    }
}
#[cfg(test)]
#[test]
fn invalid_huffman_and_capacity() {
    for (wire, err) in [
        (&[0x81, 0][..], InvalidPadding),
        (&[0x81, 255], LongPadding),
        (&[0x84, 255, 255, 255, 255], EndSymbol),
    ] {
        let l = Limits {
            capacity: 0,
            blocked: 0,
            outstanding: 0,
            fields: 5,
            section_bytes: 40,
            wire_bytes: 10,
            string_bytes: 5,
            instructions: 2,
        };
        assert_eq!(Input(wire).string(7, l, &|| false), Err(err));
        let mut d = Decoder::new(l);
        assert_eq!(d.instructions(&[32], &|| false), Err(EncoderStream));
        assert_eq!(d.section(0, &[0, 0, 0xc1, 0xc1], &|| false), Err(Limit));
    }
}
