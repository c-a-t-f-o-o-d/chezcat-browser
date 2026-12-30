//! PDF object arena, cross-reference resolution and bounded stream decoding.
#![allow(dead_code)]
use std::collections::{BTreeMap as Map, BTreeSet};
#[path = "pdf_filters.rs"]
pub mod filters;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Syntax,
    End,
    Range,
    Limit,
    Cancelled,
    Type,
    Reference,
    Cycle,
    Xref,
    Filter,
    Encrypted,
    Operator,
    State,
}
pub type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub depth: usize,
    pub objects: usize,
    pub bytes: usize,
    pub work: usize,
    pub cancel: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    pub fn step(&mut self) -> Result<()> {
        self.charge(1)
    }
    pub fn charge(&mut self, n: usize) -> Result<()> {
        if (self.cancel)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(n).ok_or(Error::Limit)?;
        Ok(())
    }
    pub fn size(&self, n: usize) -> Result<()> {
        if n > self.bytes {
            Err(Error::Limit)
        } else {
            Ok(())
        }
    }
}
pub type Id = usize;
pub type Dict = Map<Vec<u8>, Id>;
pub type Ref = (u32, u16);
#[derive(Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Real(f64),
    Name(Vec<u8>),
    String(Vec<u8>),
    Array(Vec<Id>),
    Dict(Dict),
    Stream(Dict, Vec<u8>),
    Ref(Ref),
}
#[derive(Debug, Default)]
pub struct Document {
    pub version: (u8, u8),
    pub values: Vec<Value>,
    pub objects: Map<Ref, Id>,
    pub trailer: Dict,
    pub repaired: bool,
}
impl Document {
    pub fn put(&mut self, v: Value, b: &mut Budget) -> Result<Id> {
        b.step()?;
        let i = self.values.len();
        if i >= b.objects {
            return Err(Error::Limit);
        }
        self.values.push(v);
        Ok(i)
    }
    pub fn resolve(&self, mut i: Id, b: &mut Budget) -> Result<Id> {
        let mut seen = BTreeSet::new();
        while let Some(Value::Ref(r)) = self.values.get(i) {
            b.step()?;
            if !seen.insert(i) {
                return Err(Error::Cycle);
            }
            if seen.len() > b.depth {
                return Err(Error::Limit);
            }
            i = *self.objects.get(r).ok_or(Error::Reference)?
        }
        self.values.get(i).ok_or(Error::Reference)?;
        Ok(i)
    }
    pub fn value(&self, i: Id) -> Result<&Value> {
        self.values.get(i).ok_or(Error::Reference)
    }
    pub fn dict(&self, i: Id) -> Result<&Dict> {
        match self.value(i)? {
            Value::Dict(d) | Value::Stream(d, _) => Ok(d),
            _ => Err(Error::Type),
        }
    }
    pub fn array(&self, i: Id) -> Result<&[Id]> {
        match self.value(i)? {
            Value::Array(a) => Ok(a),
            _ => Err(Error::Type),
        }
    }
    pub fn name(&self, i: Id) -> Result<&[u8]> {
        match self.value(i)? {
            Value::Name(n) => Ok(n),
            _ => Err(Error::Type),
        }
    }
    pub fn number(&self, i: Id) -> Result<f64> {
        match self.value(i)? {
            Value::Int(n) => Ok(*n as f64),
            Value::Real(x) if x.is_finite() => Ok(*x),
            _ => Err(Error::Type),
        }
    }
    pub fn uint(&self, i: Id) -> Result<usize> {
        match self.value(i)? {
            Value::Int(n) => usize::try_from(*n).map_err(|_| Error::Range),
            _ => Err(Error::Type),
        }
    }
    pub fn get(&self, d: &Dict, key: &[u8], b: &mut Budget) -> Result<Option<Id>> {
        match d.get(key) {
            Some(&i) => match self.resolve(i, b) {
                Ok(k) if self.value(k)? != &Value::Null => Ok(Some(k)),
                Err(Error::Reference) | Ok(_) => Ok(None),
                Err(e) => Err(e),
            },
            None => Ok(None),
        }
    }
    pub fn need(&self, d: &Dict, k: &[u8], b: &mut Budget) -> Result<Id> {
        self.get(d, k, b)?.ok_or(Error::Reference)
    }
    pub fn stream(&self, i: Id, b: &mut Budget) -> Result<Vec<u8>> {
        let Value::Stream(d, raw) = self.value(i)? else {
            return Err(Error::Type);
        };
        filters::decode(self, d, raw, b)
    }
}
pub fn white(x: u8) -> bool {
    matches!(x, 0 | 9 | 10 | 12 | 13 | 32)
}
fn delim(x: u8) -> bool {
    white(x) || b"()<>[]{}/%".contains(&x)
}
fn digit(x: u8) -> Result<u8> {
    (x as char)
        .to_digit(16)
        .map(|v| v as u8)
        .ok_or(Error::Syntax)
}
pub struct Lexer<'a> {
    pub data: &'a [u8],
    pub p: usize,
}
#[derive(Debug)]
pub enum Token<'a> {
    Atom(Value),
    Word(&'a [u8]),
    Array,
    Dict,
    EndArray,
    EndDict,
}
impl<'a> Lexer<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, p: 0 }
    }
    pub fn peek(&self) -> Option<u8> {
        self.data.get(self.p).copied()
    }
    fn byte(&mut self) -> Result<u8> {
        let x = self.peek().ok_or(Error::End)?;
        self.p += 1;
        Ok(x)
    }
    pub fn eat(&mut self, s: &[u8]) -> bool {
        if self.data.get(self.p..).is_some_and(|d| d.starts_with(s)) {
            self.p += s.len();
            true
        } else {
            false
        }
    }
    pub fn skip(&mut self, b: &mut Budget) -> Result<()> {
        while let Some(x) = self.peek() {
            b.step()?;
            if white(x) {
                self.p += 1
            } else if x == b'%' {
                while self.peek().is_some_and(|x| x != 10 && x != 13) {
                    b.step()?;
                    self.p += 1
                }
            } else {
                break;
            }
        }
        Ok(())
    }
    pub fn word(&mut self, b: &mut Budget) -> Result<&'a [u8]> {
        self.skip(b)?;
        let s = self.p;
        while self.peek().is_some_and(|x| !delim(x)) {
            b.step()?;
            self.p += 1
        }
        if s == self.p {
            return Err(Error::Syntax);
        }
        Ok(&self.data[s..self.p])
    }
    fn unsigned(&mut self, b: &mut Budget) -> Result<usize> {
        let w = self.word(b)?;
        if !w.iter().all(u8::is_ascii_digit) {
            return Err(Error::Syntax);
        }
        std::str::from_utf8(w)
            .map_err(|_| Error::Syntax)?
            .parse()
            .map_err(|_| Error::Range)
    }
    fn string(&mut self, b: &mut Budget) -> Result<Vec<u8>> {
        let mut v = vec![];
        let mut depth = 1usize;
        loop {
            b.step()?;
            if depth > b.depth {
                return Err(Error::Limit);
            }
            let x = match self.byte()? {
                b'(' => {
                    depth += 1;
                    b'('
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(v);
                    }
                    b')'
                }
                13 => {
                    self.eat(b"\n");
                    10
                }
                b'\\' => match self.byte()? {
                    b'n' => 10,
                    b'r' => 13,
                    b't' => 9,
                    b'b' => 8,
                    b'f' => 12,
                    13 => {
                        self.eat(b"\n");
                        continue;
                    }
                    10 => continue,
                    c @ b'0'..=b'7' => {
                        let mut n = c - 48;
                        for _ in 0..2 {
                            if let Some(d @ b'0'..=b'7') = self.peek() {
                                self.p += 1;
                                n = (n << 3) | (d - 48)
                            } else {
                                break;
                            }
                        }
                        n
                    }
                    c => c,
                },
                c => c,
            };
            v.push(x);
            b.size(v.len())?
        }
    }
    pub fn token(&mut self, b: &mut Budget) -> Result<Token<'a>> {
        self.skip(b)?;
        let v = match self.byte()? {
            b'[' => return Ok(Token::Array),
            b']' => return Ok(Token::EndArray),
            b'<' if self.eat(b"<") => return Ok(Token::Dict),
            b'>' if self.eat(b">") => return Ok(Token::EndDict),
            b'<' => {
                let (s, n) = filters::hex(self.data.get(self.p..).ok_or(Error::End)?, b)?;
                self.p += n;
                Value::String(s)
            }
            b'(' => Value::String(self.string(b)?),
            b'/' => {
                let mut v = vec![];
                while self.peek().is_some_and(|x| !delim(x)) {
                    b.step()?;
                    let x = if self.eat(b"#") {
                        digit(self.byte()?)? << 4 | digit(self.byte()?)?
                    } else {
                        self.byte()?
                    };
                    if x == 0 {
                        return Err(Error::Syntax);
                    }
                    v.push(x);
                    b.size(v.len())?
                }
                Value::Name(v)
            }
            _ => {
                self.p -= 1;
                let w = self.word(b)?;
                match w {
                    b"true" => Value::Bool(true),
                    b"false" => Value::Bool(false),
                    b"null" => Value::Null,
                    _ if matches!(w[0], b'0'..=b'9' | b'+' | b'-' | b'.') => {
                        let s = std::str::from_utf8(w).map_err(|_| Error::Syntax)?;
                        if s.contains('.') && !s.contains(['e', 'E']) {
                            Value::Real(
                                s.parse::<f64>()
                                    .ok()
                                    .filter(|x| x.is_finite())
                                    .ok_or(Error::Syntax)?,
                            )
                        } else {
                            Value::Int(s.parse().map_err(|_| Error::Range)?)
                        }
                    }
                    _ => return Ok(Token::Word(w)),
                }
            }
        };
        Ok(Token::Atom(v))
    }
    pub fn object(&mut self, d: &mut Document, b: &mut Budget, refs: bool) -> Result<Id> {
        enum Frame {
            A(Vec<Id>),
            D(Dict, Option<Vec<u8>>),
        }
        let mut stack = vec![];
        loop {
            b.step()?;
            let t = self.token(b)?;
            if let Some(Frame::D(_, k @ None)) = stack.last_mut() {
                if let Token::Atom(Value::Name(n)) = t {
                    *k = Some(n);
                    continue;
                }
                if !matches!(t, Token::EndDict) {
                    return Err(Error::Syntax);
                }
            }
            let v = match t {
                Token::Array | Token::Dict => {
                    if stack.len() >= b.depth {
                        return Err(Error::Limit);
                    }
                    stack.push(if matches!(t, Token::Array) {
                        Frame::A(vec![])
                    } else {
                        Frame::D(Map::new(), None)
                    });
                    continue;
                }
                Token::EndArray => match stack.pop() {
                    Some(Frame::A(a)) => Value::Array(a),
                    _ => return Err(Error::Syntax),
                },
                Token::EndDict => match stack.pop() {
                    Some(Frame::D(d, None)) => Value::Dict(d),
                    _ => return Err(Error::Syntax),
                },
                Token::Atom(Value::Int(n)) if refs && n > 0 => {
                    let save = self.p;
                    let attempt = (|| -> Result<Ref> {
                        let g = self.unsigned(b)?;
                        if self.word(b)? != b"R" {
                            return Err(Error::Syntax);
                        }
                        Ok((
                            n.try_into().map_err(|_| Error::Range)?,
                            g.try_into().map_err(|_| Error::Range)?,
                        ))
                    })();
                    match attempt {
                        Ok(r) => Value::Ref(r),
                        Err(e @ (Error::Limit | Error::Cancelled)) => return Err(e),
                        _ => {
                            self.p = save;
                            Value::Int(n)
                        }
                    }
                }
                Token::Atom(v) => v,
                _ => return Err(Error::Syntax),
            };
            let i = d.put(v, b)?;
            match stack.last_mut() {
                None => return Ok(i),
                Some(Frame::A(a)) => a.push(i),
                Some(Frame::D(m, k)) => {
                    if m.insert(k.take().ok_or(Error::Syntax)?, i).is_some() {
                        return Err(Error::Syntax);
                    }
                }
            }
        }
    }
}
#[derive(Clone, Copy, Debug)]
enum Entry {
    Free,
    At(usize, u16),
    Packed(u32, usize),
}
type Index = Map<u32, Entry>;
fn narrow<T: TryFrom<usize>>(v: usize) -> Result<T> {
    v.try_into().map_err(|_| Error::Range)
}
fn expect(l: &mut Lexer, s: &[u8], b: &mut Budget) -> Result<()> {
    if l.word(b)? != s {
        return Err(Error::Syntax);
    }
    Ok(())
}
fn indirect(l: &mut Lexer, d: &mut Document, b: &mut Budget) -> Result<(Ref, Id)> {
    let r = (narrow(l.unsigned(b)?)?, narrow(l.unsigned(b)?)?);
    if r.0 == 0 {
        return Err(Error::Reference);
    }
    expect(l, b"obj", b)?;
    let i = l.object(d, b, true)?;
    if matches!(d.value(i)?, Value::Ref(_)) {
        return Err(Error::Syntax);
    }
    l.skip(b)?;
    if l.eat(b"stream") {
        if !l.eat(b"\r\n") && !l.eat(b"\n") {
            return Err(Error::Syntax);
        }
        let dict = d.dict(i)?;
        let n = d.uint(d.need(dict, b"Length", b)?)?;
        b.size(n)?;
        b.charge(n)?;
        let end = l.p.checked_add(n).ok_or(Error::Range)?;
        let raw = l.data.get(l.p..end).ok_or(Error::End)?.to_vec();
        l.p = end;
        expect(l, b"endstream", b)?;
        let Value::Dict(m) = std::mem::replace(&mut d.values[i], Value::Null) else {
            return Err(Error::Type);
        };
        d.values[i] = Value::Stream(m, raw)
    }
    expect(l, b"endobj", b)?;
    Ok((r, i))
}
fn no_encryption(d: &Document, m: &Dict) -> Result<()> {
    if let Some(i) = m.get(&b"Encrypt"[..]) {
        if d.value(*i)? != &Value::Null {
            return Err(Error::Encrypted);
        }
    }
    Ok(())
}
fn xstream(mut l: Lexer, d: &mut Document, b: &mut Budget, index: &mut Index) -> Result<Dict> {
    let (_, i) = indirect(&mut l, d, b)?;
    let m = d.dict(i)?;
    no_encryption(d, m)?;
    if d.name(d.need(m, b"Type", b)?)? != b"XRef" {
        return Err(Error::Xref);
    }
    let size = d.uint(d.need(m, b"Size", b)?)?;
    let widths = d.array(d.need(m, b"W", b)?)?;
    if widths.len() != 3 {
        return Err(Error::Xref);
    }
    let w = [d.uint(widths[0])?, d.uint(widths[1])?, d.uint(widths[2])?];
    if w == [0; 3] || w.iter().any(|n| *n > 8) {
        return Err(Error::Xref);
    }
    let ranges = if let Some(id) = d.get(m, b"Index", b)? {
        d.array(id)?
            .iter()
            .map(|&i| {
                b.step()?;
                d.uint(i)
            })
            .collect::<Result<Vec<_>>>()?
    } else {
        vec![0, size]
    };
    if ranges.len() % 2 != 0 {
        return Err(Error::Xref);
    }
    let raw = d.stream(i, b)?;
    let mut s = Lexer::new(&raw);
    let mut last = 0;
    for pair in ranges.chunks_exact(2) {
        let end = pair[0].checked_add(pair[1]).ok_or(Error::Range)?;
        if end > size || pair[0] < last {
            return Err(Error::Xref);
        }
        last = end;
        for k in pair[0]..end {
            b.step()?;
            let mut v = [usize::from(w[0] == 0), 0, 0];
            for (t, n) in v.iter_mut().zip(w) {
                for _ in 0..n {
                    let x = usize::from(s.byte()?);
                    *t = t
                        .checked_mul(256)
                        .and_then(|z| z.checked_add(x))
                        .ok_or(Error::Range)?
                }
            }
            index.insert(
                narrow(k)?,
                match v[0] {
                    1 => Entry::At(v[1], narrow(v[2])?),
                    2 => Entry::Packed(narrow(v[1])?, v[2]),
                    _ => Entry::Free,
                },
            );
            if index.len() > b.objects {
                return Err(Error::Limit);
            }
        }
    }
    if s.peek().is_some() {
        return Err(Error::Xref);
    }
    Ok(m.clone())
}
fn tables(data: &[u8], d: &mut Document, b: &mut Budget) -> Result<Index> {
    let mut start = None;
    for (i, w) in data.windows(9).enumerate().rev() {
        b.step()?;
        if w == b"startxref" {
            start = Some(i + 9);
            break;
        }
    }
    let mut pos = Lexer {
        data,
        p: start.ok_or(Error::Xref)?,
    }
    .unsigned(b)?;
    let mut seen = BTreeSet::new();
    let mut index = Index::new();
    loop {
        b.step()?;
        if !seen.insert(pos) {
            return Err(Error::Cycle);
        }
        if seen.len() > b.depth {
            return Err(Error::Limit);
        }
        let mut l = Lexer { data, p: pos };
        let mut current = Index::new();
        let m = if l.eat(b"xref") {
            loop {
                l.skip(b)?;
                if l.eat(b"trailer") {
                    break;
                }
                let first = l.unsigned(b)?;
                let count = l.unsigned(b)?;
                for k in first..first.checked_add(count).ok_or(Error::Range)? {
                    b.step()?;
                    let offset = l.unsigned(b)?;
                    let g = narrow(l.unsigned(b)?)?;
                    let e = match l.word(b)? {
                        b"n" => Entry::At(offset, g),
                        b"f" => Entry::Free,
                        _ => return Err(Error::Xref),
                    };
                    if current.insert(narrow(k)?, e).is_some() {
                        return Err(Error::Xref);
                    }
                    if current.len() > b.objects {
                        return Err(Error::Limit);
                    }
                }
            }
            let id = l.object(d, b, true)?;
            let mut m = d.dict(id)?.clone();
            no_encryption(d, &m)?;
            if let Some(&x) = m.get(&b"XRefStm"[..]) {
                let extra = xstream(
                    Lexer {
                        data,
                        p: d.uint(x)?,
                    },
                    d,
                    b,
                    &mut current,
                )?;
                for (k, i) in extra {
                    if k != b"Prev" {
                        m.entry(k).or_insert(i);
                    }
                }
            }
            m
        } else {
            xstream(l, d, b, &mut current)?
        };
        let prev = m.get(&b"Prev"[..]).copied();
        for (k, v) in current {
            b.step()?;
            index.entry(k).or_insert(v);
            if index.len() > b.objects {
                return Err(Error::Limit);
            }
        }
        for (k, v) in m {
            b.step()?;
            d.trailer.entry(k).or_insert(v);
        }
        match prev {
            Some(i) => pos = d.uint(i)?,
            None => return Ok(index),
        }
    }
}
fn unpack(
    d: &mut Document,
    b: &mut Budget,
    container: Id,
    selected: Option<&Map<usize, u32>>,
) -> Result<()> {
    let m = d.dict(container)?;
    if d.name(d.need(m, b"Type", b)?)? != b"ObjStm" {
        return Err(Error::Xref);
    }
    let count = d.uint(d.need(m, b"N", b)?)?;
    let first = d.uint(d.need(m, b"First", b)?)?;
    let raw = d.stream(container, b)?;
    let mut l = Lexer::new(raw.get(..first).ok_or(Error::Range)?);
    let mut list = vec![];
    if count > b.objects {
        return Err(Error::Limit);
    }
    for j in 0..count {
        b.step()?;
        let n = narrow::<u32>(l.unsigned(b)?)?;
        let off = l.unsigned(b)?;
        if n == 0 || (j == 0 && off != 0) || list.last().is_some_and(|&(_, prev)| off <= prev) {
            return Err(Error::Xref);
        }
        list.push((n, off))
    }
    l.skip(b)?;
    if l.peek().is_some()
        || selected.is_some_and(|m| m.keys().next_back().is_some_and(|&k| k >= count))
    {
        return Err(Error::Xref);
    }
    let data = &raw[first..];
    for (j, &(n, start)) in list.iter().enumerate() {
        b.step()?;
        let end = list.get(j + 1).map_or(data.len(), |a| a.1);
        let mut s = Lexer::new(data.get(start..end).ok_or(Error::Range)?);
        if let Some(map) = selected {
            match map.get(&j) {
                Some(x) if *x == n => {}
                None => continue,
                _ => return Err(Error::Xref),
            }
        }
        let id = s.object(d, b, true)?;
        s.skip(b)?;
        if s.peek().is_some() || matches!(d.value(id)?, Value::Ref(_)) {
            return Err(Error::Syntax);
        }
        d.objects.entry((n, 0)).or_insert(id);
    }
    Ok(())
}
fn indexed(data: &[u8], d: &mut Document, b: &mut Budget) -> Result<()> {
    let index = tables(data, d, b)?;
    let mut groups = Map::<u32, Map<usize, u32>>::new();
    let mut pending = vec![];
    for (n, e) in index {
        b.step()?;
        match e {
            Entry::At(p, g) => {
                let mark = d.values.len();
                match indirect(&mut Lexer { data, p }, d, b) {
                    Ok((r, i)) if r == (n, g) => {
                        d.objects.insert(r, i);
                    }
                    Err(Error::Reference) => {
                        d.values.truncate(mark);
                        pending.push(((n, g), p))
                    }
                    Err(e) => return Err(e),
                    _ => return Err(Error::Xref),
                }
            }
            Entry::Packed(c, j) => {
                if groups.entry(c).or_default().insert(j, n).is_some() {
                    return Err(Error::Xref);
                }
            }
            Entry::Free => {}
        }
    }
    for pass in 0..2 {
        for &(r, p) in &pending {
            b.step()?;
            if groups.contains_key(&r.0) != (pass == 0) {
                continue;
            }
            let (key, i) = indirect(&mut Lexer { data, p }, d, b)?;
            if r != key {
                return Err(Error::Xref);
            }
            d.objects.insert(key, i);
        }
        if pass == 0 {
            for (&c, map) in &groups {
                b.step()?;
                let id = *d.objects.get(&(c, 0)).ok_or(Error::Reference)?;
                unpack(d, b, id, Some(map))?
            }
        }
    }
    d.need(&d.trailer, b"Root", b)?;
    Ok(())
}
fn repair(data: &[u8], d: &mut Document, b: &mut Budget) -> Result<()> {
    d.repaired = true;
    let mut streams = vec![];
    let mut l = Lexer::new(data);
    let mut root = None;
    while let Some(c) = l.peek() {
        b.step()?;
        let p = l.p;
        let mark = d.values.len();
        let trial = (|| -> Result<()> {
            if l.eat(b"trailer") {
                let i = l.object(d, b, true)?;
                let m = d.dict(i)?;
                no_encryption(d, m)?;
                d.trailer.extend(m.clone());
                return Ok(());
            }
            if !c.is_ascii_digit() {
                return Err(Error::Syntax);
            }
            let (r, i) = indirect(&mut l, d, b)?;
            if let Ok(m) = d.dict(i) {
                match m.get(&b"Type"[..]).and_then(|&k| d.name(k).ok()) {
                    Some(b"Catalog") => root = Some(i),
                    Some(b"XRef") => {
                        no_encryption(d, m)?;
                        d.trailer.extend(m.clone())
                    }
                    Some(b"ObjStm") => streams.push(i),
                    _ => {}
                }
            }
            d.objects.insert(r, i);
            Ok(())
        })();
        match trial {
            Err(e @ (Error::Encrypted | Error::Cancelled | Error::Limit)) => return Err(e),
            Err(_) => {
                d.values.truncate(mark);
                l.p = p + 1
            }
            Ok(()) => {}
        }
    }
    for i in streams.into_iter().rev() {
        unpack(d, b, i, None)?
    }
    if d.get(&d.trailer, b"Root", b)?.is_none() {
        d.trailer.insert(b"Root".to_vec(), root.ok_or(Error::Xref)?);
    }
    Ok(())
}
pub fn parse(data: &[u8], allow_repair: bool, b: &mut Budget) -> Result<Document> {
    b.step()?;
    b.size(data.len())?;
    let version = match data.get(..8) {
        Some([b'%', b'P', b'D', b'F', b'-', b'1', b'.', n @ b'0'..=b'7']) => (1, n - 48),
        Some(b"%PDF-2.0") => (2, 0),
        _ => return Err(Error::Syntax),
    };
    let mut d = Document {
        version,
        ..Document::default()
    };
    match indexed(data, &mut d, b) {
        Ok(()) => {}
        Err(e @ (Error::Limit | Error::Cancelled | Error::Encrypted)) => return Err(e),
        Err(_) if allow_repair => {
            d = Document {
                version,
                ..Document::default()
            };
            repair(data, &mut d, b)?
        }
        Err(e) => return Err(e),
    }
    Ok(d)
}
#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn budget() -> Budget<'static> {
        Budget {
            depth: 20,
            objects: 1000,
            bytes: 50000,
            work: 100000,
            cancel: &|| false,
        }
    }
    #[test]
    fn strings_names_and_references() {
        let mut d = Document::default();
        let i = Lexer::new(b"% header\r[ /A#20B (a(b)\\053\\\r\nc) <abc> 1 0 R true -.5 null ]")
            .object(&mut d, &mut budget(), true)
            .unwrap();
        let a = d.array(i).unwrap();
        assert_eq!(d.name(a[0]).unwrap(), b"A B");
        assert_eq!(d.values[a[1]], Value::String(b"a(b)+c".to_vec()));
        assert_eq!(d.values[a[2]], Value::String(vec![171, 192]));
        assert_eq!(d.values[a[3]], Value::Ref((1, 0)));
        assert_eq!(d.number(a[5]).unwrap(), -0.5)
    }
    fn classic() -> (String, usize) {
        let mut s = "%PDF-1.2\n1 0 obj << /Type /Catalog /A 2 0 R >> endobj\n".to_string();
        let p = s.len();
        s.push_str("2 0 obj 4 endobj\n");
        let x = s.len();
        s.push_str(&format!("xref\n0 3\n0000000000 65535 f \n0000000009 00000 n \n{p:010} 00000 n \ntrailer << /Size 3 /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n"));
        (s, x)
    }
    #[test]
    fn incremental_and_free() {
        let (mut s, x) = classic();
        let y = s.len();
        s.push_str(&format!("xref\n2 1\n0000000000 00001 f \ntrailer << /Size 3 /Prev {x} >>\nstartxref\n{y}\n%%EOF"));
        let d = parse(s.as_bytes(), false, &mut budget()).unwrap();
        assert_eq!(d.objects.len(), 1);
        assert!(d.objects.contains_key(&(1, 0)));
        assert_eq!(
            parse(
                s.replace(&format!("Prev {x}"), &format!("Prev {y}"))
                    .as_bytes(),
                false,
                &mut budget()
            )
            .unwrap_err(),
            Error::Cycle
        )
    }
    #[test]
    fn repair_only_when_allowed() {
        let (s, x) = classic();
        let t = s.replace(&format!("startxref\n{x}"), "startxref\n1");
        assert!(parse(t.as_bytes(), false, &mut budget()).is_err());
        assert!(parse(t.as_bytes(), true, &mut budget()).unwrap().repaired);
        for text in [s, t] {
            let enc = text.replace("/Size", "/Encrypt 2 0 R /Size");
            assert_eq!(
                parse(enc.as_bytes(), true, &mut budget()).unwrap_err(),
                Error::Encrypted
            )
        }
    }
    #[test]
    fn stream_xref_and_hybrid() {
        let body = "1 0 << /Type /Catalog >>";
        let prefix=format!("%PDF-2.0\n2 0 obj << /Type /ObjStm /N 1 /First 4 /Length {} >> stream\n{body}\nendstream endobj\n",body.len());
        let x = prefix.len();
        let mut s = format!(
            "{prefix}3 0 obj << /Type /XRef /W [1 2 1] /Size 4 /Root 1 0 R /Length 16 >> stream\n"
        )
        .into_bytes();
        s.extend([0, 0, 0, 0, 2, 0, 2, 0, 1, 0, 9, 0, 1, 0, x as u8, 0]);
        s.extend(b"\nendstream endobj\n");
        for hybrid in [false, true] {
            let mut v = s.clone();
            let p = v.len();
            if hybrid {
                v.extend(format!("xref\n3 1\n{x:010} 00000 n \ntrailer << /Size 4 /Root 1 0 R /XRefStm {x} >>\n").bytes())
            }
            v.extend(format!("startxref\n{}\n%%EOF", if hybrid { p } else { x }).bytes());
            let d = parse(&v, false, &mut budget()).unwrap();
            assert!(d.objects.contains_key(&(1, 0)))
        }
    }
    #[test]
    fn indirect_length_and_flate() {
        let mut v = b"%PDF-1.4\n1 0 obj << /Length 2 0 R /Filter /FlateDecode >> stream\n".to_vec();
        v.extend([120, 1, 1, 1, 0, 254, 255, 65, 0, 66, 0, 66]);
        v.extend(b"\nendstream endobj\n");
        let p = v.len();
        v.extend(b"2 0 obj 12 endobj\n");
        let x = v.len();
        v.extend(format!("xref\n1 2\n0000000009 00000 n \n{p:010} 00000 n \ntrailer << /Size 3 /Root 1 0 R >>\nstartxref\n{x}\n%%EOF").bytes());
        let d = parse(&v, false, &mut budget()).unwrap();
        assert_eq!(d.stream(d.objects[&(1, 0)], &mut budget()).unwrap(), b"A")
    }
    #[test]
    fn malformed_depth_and_cancel() {
        for s in [
            "[1",
            "/a#zz",
            "(a",
            "<< /X 1 /X 2 >>",
            "<0q>",
            "[>>",
            "<< /A >>",
            "1e9",
        ] {
            assert!(Lexer::new(s.as_bytes())
                .object(&mut Document::default(), &mut budget(), true)
                .is_err())
        }
        assert_eq!(
            Lexer::new(&[b'['; 25]).object(&mut Document::default(), &mut budget(), true),
            Err(Error::Limit)
        );
        assert_eq!(
            parse(
                b"",
                true,
                &mut Budget {
                    cancel: &|| true,
                    ..budget()
                }
            )
            .unwrap_err(),
            Error::Cancelled
        )
    }
}
