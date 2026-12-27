//! RFC 8941 dictionaries. Keep tokens distinct from quoted strings.
//! Values with no policy meaning must still pass their wire grammar.

use super::{Budget, Error, Result};
use std::collections::HashMap;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Item {
    Token(String),
    Text(String),
    Other,
}

pub(super) struct Member {
    pub list: bool,
    pub items: Vec<Item>,
    pub endpoint: Option<String>,
}

struct Parser<'a, 'b, 'c> {
    data: &'a [u8],
    pos: usize,
    budget: &'b mut Budget<'c>,
}

impl Parser<'_, '_, '_> {
    fn peek(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }

    fn next(&mut self) -> Result<u8> {
        self.budget.spend(1)?;
        let b = self.peek().ok_or(Error::Syntax)?;
        self.pos += 1;
        Ok(b)
    }

    fn eat(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn skip(&mut self, tab: bool) -> Result<()> {
        while self.peek() == Some(b' ') || (tab && self.peek() == Some(b'\t')) {
            self.next()?;
        }
        Ok(())
    }

    fn slice(&self, start: usize) -> Result<String> {
        String::from_utf8(self.data[start..self.pos].to_vec()).map_err(|_| Error::Syntax)
    }

    fn key(&mut self) -> Result<String> {
        let start = self.pos;
        if !matches!(self.next()?, b'a'..=b'z' | b'*') {
            return Err(Error::Syntax);
        }
        while matches!(self.peek(), Some(b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.' | b'*')) {
            self.next()?;
        }
        self.slice(start)
    }

    fn digits(&mut self, max: usize) -> Result<usize> {
        let start = self.pos;
        while self.peek().is_some_and(|b| b.is_ascii_digit()) {
            self.next()?;
        }
        let len = self.pos - start;
        if len == 0 || len > max { Err(Error::Syntax) } else { Ok(len) }
    }

    fn bare(&mut self) -> Result<Item> {
        let start = self.pos;
        match self.peek().ok_or(Error::Syntax)? {
            b'"' => {
                self.next()?;
                let mut text = String::new();
                loop {
                    match self.next()? {
                        b'"' => return Ok(Item::Text(text)),
                        b'\\' => match self.next()? {
                            b @ (b'"' | b'\\') => text.push(b as char),
                            _ => return Err(Error::Syntax),
                        },
                        b @ 32..=126 => text.push(b as char),
                        _ => return Err(Error::Syntax),
                    }
                }
            }
            b'A'..=b'Z' | b'a'..=b'z' | b'*' => {
                while self.peek().is_some_and(|b| b.is_ascii_alphanumeric()
                    || b"!#$%&'*+-.^_`|~:/".contains(&b))
                {
                    self.next()?;
                }
                return Ok(Item::Token(self.slice(start)?));
            }
            b'?' => {
                self.next()?;
                if !matches!(self.next()?, b'0' | b'1') { return Err(Error::Syntax); }
            }
            b'-' | b'0'..=b'9' => {
                self.eat(b'-');
                let digits = self.digits(15)?;
                if self.eat(b'.') {
                    if digits > 12 { return Err(Error::Syntax); }
                    self.digits(3)?;
                }
            }
            b':' => {
                self.next()?;
                let mut digits = 0;
                while self.peek().is_some_and(|b| b.is_ascii_alphanumeric() || b"+/".contains(&b)) {
                    self.next()?;
                    digits += 1;
                }
                let mut pad = 0;
                while self.eat(b'=') { pad += 1; }
                if !self.eat(b':') || digits % 4 == 1 || pad > 2
                    || (pad > 0 && (digits + pad) % 4 != 0)
                {
                    return Err(Error::Syntax);
                }
            }
            _ => return Err(Error::Syntax),
        }
        Ok(Item::Other)
    }

    fn parameters(&mut self, depth: usize) -> Result<Option<String>> {
        let mut endpoint = None;
        while self.eat(b';') {
            self.budget.depth(depth)?;
            self.skip(false)?;
            let key = self.key()?;
            let item = if self.eat(b'=') { self.bare()? } else { Item::Other };
            if key == "report-to" {
                endpoint = match item {
                    Item::Token(value) => Some(value),
                    _ => None,
                };
            }
        }
        Ok(endpoint)
    }

    fn member(&mut self) -> Result<Member> {
        let mut items = Vec::new();
        let explicit = self.eat(b'=');
        let list = explicit && self.eat(b'(');
        if list {
            self.budget.depth(2)?;
            loop {
                self.skip(false)?;
                if self.eat(b')') { break; }
                items.push(self.bare()?);
                self.parameters(3)?;
                if !matches!(self.peek(), Some(b' ' | b')')) {
                    return Err(Error::Syntax);
                }
            }
        } else {
            items.push(if explicit { self.bare()? } else { Item::Other });
        }
        let endpoint = self.parameters(2)?;
        Ok(Member { list, items, endpoint })
    }

    fn dictionary(&mut self) -> Result<Vec<(String, Member)>> {
        let mut ordered = Vec::new();
        let mut positions = HashMap::new();
        self.skip(false)?;
        if self.peek().is_none() { return Ok(ordered); }
        self.budget.depth(1)?;
        loop {
            let key = self.key()?;
            let member = self.member()?;
            let pos = *positions.entry(key.clone()).or_insert(ordered.len());
            if pos == ordered.len() {
                ordered.push((key, member));
            } else {
                ordered[pos] = (key, member);
            }
            self.skip(true)?;
            if self.peek().is_none() { return Ok(ordered); }
            if !self.eat(b',') { return Err(Error::Syntax); }
            self.skip(true)?;
        }
    }
}

pub(super) fn parse(lines: &[&[u8]], budget: &mut Budget<'_>) -> Result<Vec<(String, Member)>> {
    let mut joined = Vec::new();
    for (i, &line) in lines.iter().enumerate() {
        let extra = if i == 0 { 0 } else { 2 };
        budget.input(line.len().saturating_add(extra))?;
        if i > 0 { joined.extend_from_slice(b", "); }
        joined.extend_from_slice(line);
    }
    let mut parser = Parser { data: &joined, pos: 0, budget };
    match parser.dictionary() {
        Err(Error::Syntax) => Ok(Vec::new()),
        result => result,
    }
}
