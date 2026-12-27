//! RFC 6455 client. The caller supplies a secure source of fresh random
//! bytes, owns the transport, and delivers events in order.
#![allow(dead_code)]

#[path = "websocket_handshake.rs"]
pub mod handshake;
#[path = "websocket_frame.rs"]
mod frame;

pub use frame::Kind;
use frame::{Parts, Reader};

#[derive(Clone, Copy)]
pub struct Limits {
    pub handshake: usize,
    pub headers: usize,
    pub protocols: usize,
    pub frame: usize,
    pub message: usize,
    pub fragments: usize,
    pub output: usize,
    // Cumulative receive allowances, including control traffic.
    pub frames: usize,
    pub controls: usize,
    pub wire_bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Request,
    Status(u16),
    Handshake,
    Subprotocol,
    Extension,
    Limit,
    Output,
    Random,
    Cancelled,
    Protocol,
    Utf8,
    Closed,
    Truncated,
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    NeedInput,
    Fragment,
    Message { kind: Kind, bytes: Vec<u8> },
    Ping(Vec<u8>),
    Pong(Vec<u8>),
    Closing { code: Option<u16>, reason: String },
    Discarded,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Closed {
    pub code: u16,
    pub clean: bool,
}

pub struct Client {
    limits: Limits,
    protocol: Option<String>,
    reader: Reader,
    incoming: Parts,
    outgoing: Parts,
    message: Vec<u8>,
    output: Vec<u8>,
    buffered: usize,
    pending_pong: Option<(usize, usize)>,
    pending_close: Option<(usize, usize)>,
    sent: bool,
    received: Option<u16>,
    failed: bool,
    finished: bool,
}

fn common_code(code: u16) -> bool {
    matches!(code, 1000..=1003 | 1007..=1009 | 3000..=4999)
}

fn peer_close(data: &[u8]) -> Result<(Option<u16>, String)> {
    if data.is_empty() { return Ok((None, String::new())); }
    let code = u16::from_be_bytes(*data.first_chunk::<2>().ok_or(Error::Protocol)?);
    if !common_code(code) && !(1011..=1014).contains(&code) { return Err(Error::Protocol); }
    let reason = std::str::from_utf8(&data[2..]).map_err(|_| Error::Utf8)?;
    Ok((Some(code), reason.to_owned()))
}

impl Client {
    fn new(limits: Limits, protocol: Option<String>) -> Self {
        Self {
            limits, protocol, reader: Reader::default(), incoming: Parts::default(),
            outgoing: Parts::default(), message: Vec::new(), output: Vec::new(), buffered: 0,
            pending_pong: None, pending_close: None,
            sent: false, received: None, failed: false, finished: false,
        }
    }

    pub fn protocol(&self) -> Option<&str> { self.protocol.as_deref() }

    /// Application payload bytes still held here. The transport separately
    /// accounts for transferred bytes that have not reached the wire.
    pub fn buffered(&self) -> usize { self.buffered }

    pub fn take_output(&mut self) -> Vec<u8> {
        self.buffered = 0;
        self.pending_pong = None;
        self.pending_close = None;
        std::mem::take(&mut self.output)
    }

    fn open(&self) -> Result<()> {
        if self.finished || self.failed || self.sent || self.received.is_some() {
            return Err(Error::Closed);
        }
        Ok(())
    }

    /// Send one fragment or control. Close uses its own validated entry point.
    pub fn send(&mut self, kind: Kind, fin: bool, data: &[u8],
        mut random: impl FnMut(&mut [u8]) -> bool, mut stop: impl FnMut() -> bool) -> Result<()>
    {
        self.open()?;
        if stop() { return Err(Error::Cancelled); }
        if kind == Kind::Close { return Err(Error::Protocol); }
        let mut next = self.outgoing;
        next.add(&self.limits, kind, fin, data, &mut stop)?;
        frame::write(&mut self.output, self.limits.output, kind, fin, data, &mut random, &mut stop)?;
        self.outgoing = next;
        if !kind.control() { self.buffered += data.len(); }
        Ok(())
    }

    pub fn close(&mut self, code: Option<u16>, reason: &str,
        mut random: impl FnMut(&mut [u8]) -> bool, mut stop: impl FnMut() -> bool) -> Result<()>
    {
        self.open()?;
        if stop() { return Err(Error::Cancelled); }
        if reason.len() > 123 { return Err(Error::Limit); }
        let mut data = Vec::new();
        if let Some(code) = code {
            if !common_code(code) { return Err(Error::Protocol); }
            data.extend_from_slice(&code.to_be_bytes());
            data.extend_from_slice(reason.as_bytes());
        } else if !reason.is_empty() {
            return Err(Error::Protocol);
        }
        self.control(Kind::Close, &data, &mut random, &mut stop)
    }

    fn control(&mut self, kind: Kind, data: &[u8], random: &mut impl FnMut(&mut [u8]) -> bool,
        stop: &mut impl FnMut() -> bool) -> Result<()>
    {
        if data.len() > self.limits.frame { return Err(Error::Limit); }
        let start = self.output.len();
        frame::write(&mut self.output, self.limits.output, kind, true, data, random, stop)?;
        let queued = Some((start, self.output.len()));
        if kind == Kind::Close {
            self.sent = true;
            self.pending_close = queued;
        } else {
            self.pending_pong = queued;
        }
        Ok(())
    }

    // On shutdown keep only the latest required Pong and any queued Close,
    // in wire order. Each range covers a complete, already masked frame.
    fn keep_replies(&mut self) {
        let mut ranges = [self.pending_pong.take(), self.pending_close.take()];
        ranges.sort_unstable();
        let mut used = 0;
        for (start, end) in ranges.into_iter().flatten() {
            self.output.copy_within(start..end, used);
            used += end - start;
        }
        self.output.truncate(used);
        self.buffered = 0;
    }

    /// Return at most one event. Any receive error ends input processing.
    /// Drain a queued failure Close if possible before retiring the transport.
    pub fn receive(&mut self, input: &mut &[u8], mut random: impl FnMut(&mut [u8]) -> bool,
        mut stop: impl FnMut() -> bool) -> Result<Event>
    {
        if self.finished || self.failed || self.received.is_some() { return Err(Error::Closed); }
        let result = self.read(input, &mut random, &mut stop);
        if let Err(error) = result {
            self.failed = true;
            self.reader = Reader::default();
            self.message = Vec::new();
            if self.sent && error != Error::Cancelled {
                self.keep_replies();
            } else {
                self.output.clear();
                self.buffered = 0;
            }
            let code: Option<u16> = match error {
                Error::Protocol => Some(1002),
                Error::Utf8 => Some(1007),
                Error::Limit => Some(1009),
                _ => None,
            };
            if let Some(code) = code.filter(|_| !self.sent) {
                let _ = self.control(Kind::Close, &code.to_be_bytes(), &mut random, &mut stop);
            }
        }
        result
    }

    fn read(&mut self, input: &mut &[u8], random: &mut impl FnMut(&mut [u8]) -> bool,
        stop: &mut impl FnMut() -> bool) -> Result<Event>
    {
        if stop() { return Err(Error::Cancelled); }
        let Some(f) = self.reader.read(input, &mut self.limits, &self.incoming, stop)? else {
            return Ok(Event::NeedInput);
        };
        let kind = self.incoming.add(&self.limits, f.kind, f.fin, &f.data, stop)?;
        match kind {
            Kind::Ping => {
                self.control(Kind::Pong, &f.data, random, stop)?;
                Ok(Event::Ping(f.data))
            }
            Kind::Pong => Ok(Event::Pong(f.data)),
            Kind::Close => {
                let (code, reason) = peer_close(&f.data)?;
                self.received = Some(code.unwrap_or(1005));
                self.message = Vec::new();
                self.keep_replies();
                if !self.sent {
                    // Server-specific statuses do not describe this client.
                    let reply = if matches!(code, Some(1011..=1014)) { &[] } else { f.data.as_slice() };
                    self.control(Kind::Close, reply, random, stop)?;
                }
                Ok(Event::Closing { code, reason })
            }
            _ if self.sent => Ok(Event::Discarded),
            _ => {
                if self.message.is_empty() {
                    self.message = f.data;
                } else {
                    self.message.try_reserve(f.data.len()).map_err(|_| Error::Limit)?;
                    for chunk in f.data.chunks(4096) {
                        if stop() { return Err(Error::Cancelled); }
                        self.message.extend_from_slice(chunk);
                    }
                }
                if !f.fin { return Ok(Event::Fragment); }
                Ok(Event::Message { kind, bytes: std::mem::take(&mut self.message) })
            }
        }
    }

    /// Report transport closure once. A transferred Close must actually
    /// have been flushed for the handshake to count as clean.
    pub fn finish(&mut self, flushed: bool) -> Result<Closed> {
        if self.finished { return Err(Error::Closed); }
        self.finished = true;
        let clean = self.sent && self.received.is_some() && !self.failed
            && self.output.is_empty() && flushed;
        self.output = Vec::new();
        self.buffered = 0;
        self.reader = Reader::default();
        self.message = Vec::new();
        Ok(Closed { code: self.received.unwrap_or(1006), clean })
    }
}

#[cfg(test)]
#[path = "websocket_tests.rs"]
mod tests;
