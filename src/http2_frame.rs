//! RFC 9113 frame envelope. A reader retains at most one incomplete frame.

use super::{Code, Error, Result};

pub const DATA: u8 = 0;
pub const HEADERS: u8 = 1;
pub const PRIORITY: u8 = 2;
pub const RESET: u8 = 3;
pub const SETTINGS: u8 = 4;
pub const PROMISE: u8 = 5;
pub const PING: u8 = 6;
pub const GOAWAY: u8 = 7;
pub const WINDOW: u8 = 8;
pub const CONTINUATION: u8 = 9;
pub const END_STREAM: u8 = 1;
pub const ACK: u8 = 1;
pub const END_HEADERS: u8 = 4;
pub const PADDED: u8 = 8;
pub const DEPENDENCY: u8 = 32;
pub const MAX: u32 = 0x7fff_ffff;

pub(super) fn word(data: &[u8]) -> Result<u32> {
    let bytes = data.first_chunk::<4>().ok_or(Error::Connection(Code::FrameSize))?;
    Ok(u32::from_be_bytes(*bytes))
}

#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    pub kind: u8,
    pub flags: u8,
    pub id: u32,
    pub payload: Vec<u8>,
}

fn shape(kind: u8, flags: u8, id: u32, n: usize) -> Result<()> {
    match kind {
        DATA | HEADERS | PRIORITY | RESET | PROMISE | CONTINUATION if id == 0 => {
            return Err(Error::Connection(Code::Protocol));
        }
        SETTINGS | PING | GOAWAY if id != 0 => return Err(Error::Connection(Code::Protocol)),
        _ => {}
    }
    let bad = match kind {
        PRIORITY if n != 5 => return Err(Error::Stream(id, Code::FrameSize)),
        RESET | WINDOW => n != 4,
        PING => n != 8,
        GOAWAY => n < 8,
        SETTINGS => n % 6 != 0 || (flags & ACK != 0 && n != 0),
        PROMISE => n < 4,
        HEADERS => flags & DEPENDENCY != 0 && n < 5,
        _ => false,
    };
    if bad { Err(Error::Connection(Code::FrameSize)) } else { Ok(()) }
}

pub(super) fn write(out: &mut Vec<u8>, kind: u8, flags: u8, id: u32, data: &[u8],
    maximum: usize, capacity: usize) -> Result<()>
{
    if id > MAX || data.len() > maximum.min(0xff_ffff) {
        return Err(Error::Invalid);
    }
    shape(kind, flags, id, data.len()).map_err(|_| Error::Invalid)?;
    if matches!(kind, DATA | HEADERS | PROMISE) {
        fragment(kind, flags, data).map_err(|_| Error::Invalid)?;
    }
    let size = 9 + data.len();
    if size > capacity.saturating_sub(out.len()) {
        return Err(Error::Output);
    }
    out.try_reserve_exact(size).map_err(|_| Error::Output)?;
    out.extend_from_slice(&(data.len() as u32).to_be_bytes()[1..]);
    out.extend_from_slice(&[kind, flags]);
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(data);
    Ok(())
}

// Return the promised stream, when present, and only the application bytes.
pub(super) fn fragment(kind: u8, flags: u8, mut data: &[u8]) -> Result<(Option<u32>, &[u8])> {
    if flags & PADDED != 0 {
        let (&pad, rest) = data.split_first().ok_or(Error::Connection(Code::FrameSize))?;
        let n = rest.len().checked_sub(pad as usize).ok_or(Error::Connection(Code::Protocol))?;
        let (content, padding) = rest.split_at(n);
        if padding.iter().any(|&b| b != 0) {
            return Err(Error::Connection(Code::Protocol));
        }
        data = content;
    }
    let mut promise = None;
    if kind == HEADERS && flags & DEPENDENCY != 0 {
        data = data.get(5..).ok_or(Error::Connection(Code::FrameSize))?;
    } else if kind == PROMISE {
        promise = Some(word(data)? & MAX);
        data = &data[4..];
    }
    Ok((promise, data))
}

#[derive(Default)]
pub(super) struct Reader {
    header: [u8; 9],
    used: usize,
    payload: Vec<u8>,
}

impl Reader {
    pub(super) fn pending(&self) -> bool { self.used != 0 }

    pub(super) fn read(&mut self, input: &mut &[u8], maximum: usize, budget: usize,
        stop: &mut impl FnMut() -> bool)
        -> Result<Option<Frame>>
    {
        let header = 9 - self.used;
        if budget < header && !input.is_empty() { return Err(Error::Connection(Code::Calm)); }
        let n = header.min(input.len());
        self.header[self.used..self.used + n].copy_from_slice(&input[..n]);
        self.used += n;
        *input = &input[n..];
        if self.used < 9 { return Ok(None); }
        let [a, b, c, kind, flags, ..] = self.header;
        let size = u32::from_be_bytes([0, a, b, c]) as usize;
        if size > maximum {
            return Err(Error::Connection(Code::FrameSize));
        }
        if size - self.payload.len() > budget.saturating_sub(header) {
            return Err(Error::Connection(Code::Calm));
        }
        let id = word(&self.header[5..])? & MAX;
        if self.payload.capacity() < size {
            self.payload.try_reserve_exact(size - self.payload.len())
                .map_err(|_| Error::Connection(Code::Calm))?;
        }
        while self.payload.len() < size {
            if stop() { return Err(Error::Cancelled); }
            if input.is_empty() { return Ok(None); }
            let n = (size - self.payload.len()).min(input.len()).min(4096);
            self.payload.extend_from_slice(&input[..n]);
            *input = &input[n..];
        }
        self.used = 0;
        Ok(Some(Frame { kind, flags, id, payload: std::mem::take(&mut self.payload) }))
    }
}

impl Frame {
    pub(super) fn validate(&self) -> Result<()> {
        shape(self.kind, self.flags, self.id, self.payload.len())
    }
}
