//! Frame envelopes, masking, and message boundaries.

use super::{Error, Limits, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Continuation = 0,
    Text = 1,
    Binary = 2,
    Close = 8,
    Ping = 9,
    Pong = 10,
}

impl Kind {
    fn parse(first: u8) -> Result<Self> {
        if first & 0x70 != 0 { return Err(Error::Protocol); }
        let kind = match first & 15 {
            0 => Self::Continuation,
            1 => Self::Text,
            2 => Self::Binary,
            8 => Self::Close,
            9 => Self::Ping,
            10 => Self::Pong,
            _ => return Err(Error::Protocol),
        };
        if kind.control() && first & 128 == 0 { return Err(Error::Protocol); }
        Ok(kind)
    }

    pub(super) fn control(self) -> bool { self as u8 >= 8 }
}

// A UTF-8 character can straddle a fragment or a work chunk.
#[derive(Default, Clone, Copy)]
struct Text {
    bytes: [u8; 4],
    used: usize,
}

impl Text {
    fn accept(&mut self, mut bytes: &[u8]) -> Result<()> {
        while self.used != 0 {
            let Some((&next, rest)) = bytes.split_first() else { return Ok(()) };
            self.bytes[self.used] = next;
            self.used += 1;
            match std::str::from_utf8(&self.bytes[..self.used]) {
                Ok(_) => self.used = 0,
                Err(e) if e.error_len().is_none() && self.used < 4 => {}
                Err(_) => return Err(Error::Utf8),
            }
            bytes = rest;
        }
        if let Err(e) = std::str::from_utf8(bytes) {
            if e.error_len().is_some() { return Err(Error::Utf8); }
            let tail = &bytes[e.valid_up_to()..];
            if tail.len() >= 4 { return Err(Error::Utf8); }
            self.bytes[..tail.len()].copy_from_slice(tail);
            self.used = tail.len();
        }
        Ok(())
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Parts {
    kind: Option<Kind>,
    size: usize,
    count: usize,
    text: Text,
}

impl Parts {
    fn check(&self, limits: &Limits, kind: Kind, n: usize) -> Result<Kind> {
        if n > limits.frame { return Err(Error::Limit); }
        if kind.control() {
            if n > 125 || (kind == Kind::Close && n == 1) { return Err(Error::Protocol); }
            return Ok(kind);
        }
        let message = match (self.kind, kind) {
            (Some(current), Kind::Continuation) => current,
            (None, Kind::Text | Kind::Binary) => kind,
            _ => return Err(Error::Protocol),
        };
        if self.count >= limits.fragments || n > limits.message.saturating_sub(self.size) {
            return Err(Error::Limit);
        }
        Ok(message)
    }

    pub(super) fn add(&mut self, limits: &Limits, kind: Kind, fin: bool, data: &[u8],
        stop: &mut impl FnMut() -> bool) -> Result<Kind>
    {
        let message = self.check(limits, kind, data.len())?;
        if kind.control() {
            return if fin { Ok(kind) } else { Err(Error::Protocol) };
        }
        if message == Kind::Text {
            for chunk in data.chunks(4096) {
                if stop() { return Err(Error::Cancelled); }
                self.text.accept(chunk)?;
            }
            if fin && self.text.used != 0 { return Err(Error::Utf8); }
        }
        if fin {
            *self = Self::default();
        } else {
            self.kind = Some(message);
            self.size += data.len();
            self.count += 1;
        }
        Ok(message)
    }
}

pub(super) struct Frame {
    pub kind: Kind,
    pub fin: bool,
    pub data: Vec<u8>,
}

#[derive(Default)]
pub(super) struct Reader {
    header: [u8; 10],
    used: usize,
    size: Option<usize>,
    data: Vec<u8>,
}

impl Reader {
    fn length(&self) -> Result<usize> {
        let length = match self.header[1] {
            126 => {
                let n = u16::from_be_bytes([self.header[2], self.header[3]]);
                if n < 126 { return Err(Error::Protocol); }
                u64::from(n)
            }
            127 => {
                let mut bytes = [0; 8];
                bytes.copy_from_slice(&self.header[2..]);
                let n = u64::from_be_bytes(bytes);
                if n < 65536 || n >> 63 != 0 { return Err(Error::Protocol); }
                n
            }
            n => u64::from(n),
        };
        usize::try_from(length).map_err(|_| Error::Limit)
    }

    pub(super) fn read(&mut self, input: &mut &[u8], limits: &mut Limits, parts: &Parts,
        stop: &mut impl FnMut() -> bool) -> Result<Option<Frame>>
    {
        if self.size.is_none() {
            while let Some((&b, rest)) = input.split_first() {
                if limits.frames == 0 || limits.wire_bytes == 0 { return Err(Error::Limit); }
                limits.wire_bytes -= 1;
                self.header[self.used] = b;
                self.used += 1;
                *input = rest;
                let kind = Kind::parse(self.header[0])?;
                if self.used == 1 { continue; }
                let tag = self.header[1];
                if tag >= 128 || (kind.control() && tag > 125) { return Err(Error::Protocol); }
                let needed = match tag { 126 => 4, 127 => 10, _ => 2 };
                if self.used < needed { continue; }
                let n = self.length()?;
                parts.check(limits, kind, n)?;
                if n > limits.wire_bytes { return Err(Error::Limit); }
                if kind.control() {
                    limits.controls = limits.controls.checked_sub(1).ok_or(Error::Limit)?;
                }
                limits.frames -= 1;
                limits.wire_bytes -= n;
                self.size = Some(n);
                break;
            }
        }
        let Some(n) = self.size else { return Ok(None) };
        while self.data.len() < n {
            if stop() { return Err(Error::Cancelled); }
            if input.is_empty() { return Ok(None); }
            let take = (n - self.data.len()).min(input.len()).min(4096);
            self.data.try_reserve(take).map_err(|_| Error::Limit)?;
            self.data.extend_from_slice(&input[..take]);
            *input = &input[take..];
        }
        let first = self.header[0];
        self.used = 0;
        self.size = None;
        Ok(Some(Frame {
            kind: Kind::parse(first)?, fin: first & 128 != 0, data: std::mem::take(&mut self.data),
        }))
    }
}

/// Commit a complete masked frame or leave the queue unchanged.
pub(super) fn write(out: &mut Vec<u8>, maximum: usize, kind: Kind, fin: bool, data: &[u8],
    random: &mut impl FnMut(&mut [u8]) -> bool, stop: &mut impl FnMut() -> bool) -> Result<()>
{
    let n = data.len();
    let extra = match n { 0..=125 => 0, 126..=65535 => 2, _ => 8 };
    let size = n.checked_add(6 + extra).ok_or(Error::Output)?;
    if size > maximum.saturating_sub(out.len()) { return Err(Error::Output); }
    if stop() { return Err(Error::Cancelled); }
    out.try_reserve(size).map_err(|_| Error::Output)?;
    let mut mask = [0; 4];
    if !random(&mut mask) { return Err(Error::Random); }
    let start = out.len();
    out.push((u8::from(fin) << 7) | kind as u8);
    match extra {
        0 => out.push(128 | n as u8),
        2 => {
            out.push(254);
            out.extend_from_slice(&(n as u16).to_be_bytes());
        }
        _ => {
            out.push(255);
            out.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    out.extend_from_slice(&mask);
    for chunk in data.chunks(4096) {
        if stop() {
            out.truncate(start);
            return Err(Error::Cancelled);
        }
        out.extend(chunk.iter().enumerate().map(|(i, &b)| b ^ mask[i % 4]));
    }
    Ok(())
}
