//! HTTP/2 client protocol state. The transport owns negotiation, scheduling,
//! timeouts, authentication and delivery. Feed one ordered byte stream.
#![allow(dead_code)]

#[path = "http2_frame.rs"]
mod frame;
#[path = "http2_fields.rs"]
mod fields;
#[path = "http2_receive.rs"]
mod receive;

use crate::hpack::{self, Field};
use fields::Section;
use frame::*;
use std::collections::{HashMap, HashSet};

const PREFACE: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";
const INITIAL: i64 = 65535;
const DEFAULT_FRAME: usize = 16384;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Code {
    NoError = 0, Protocol = 1, Internal = 2, Flow = 3, SettingsTimeout = 4,
    StreamClosed = 5, FrameSize = 6, Refused = 7, Cancel = 8, Compression = 9,
    Connect = 10, Calm = 11, InadequateSecurity = 12, Http11Required = 13,
}

impl Code {
    pub fn interpret(raw: u32) -> Self {
        use Code::*;
        [NoError, Protocol, Internal, Flow, SettingsTimeout, StreamClosed, FrameSize,
            Refused, Cancel, Compression, Connect, Calm, InadequateSecurity, Http11Required]
            .get(raw as usize).copied().unwrap_or(Internal)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Stream(u32, Code), Connection(Code), Closed, Cancelled, Invalid, Output, Limit, Blocked, Truncated,
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    NeedInput,
    Ignored,
    Settings,
    Acknowledged,
    Ping([u8; 8], bool),
    Priority { id: u32, exclusive: bool, dependency: u32, weight: u16 },
    Reset(u32, u32),
    GoAway { last: u32, code: u32, debug: Vec<u8> },
    Window(u32, u32),
    RefusedPush(u32),
    Fields { id: u32, status: Option<u16>, fields: Vec<Field>, end: bool },
    Data { id: u32, bytes: Vec<u8>, charged: u32, end: bool },
    DiscardedData(u32),
}

#[derive(Clone, Copy)]
pub struct Limits {
    pub compression: hpack::Limits,
    pub streams: usize,
    pub frame: usize,
    pub output: usize,
    pub controls: usize,
    pub settings: usize,
    pub frames: usize,
    pub wire_bytes: usize,
    pub body: u64,
    pub interim: usize,
    pub debug: usize,
}

struct Stream {
    local_end: bool,
    remote_end: bool,
    send: i64,
    receive: i64,
    suspended: bool,
    sent: u64,
    received: u64,
    request_length: Option<u64>,
    response_length: Option<u64>,
    response: bool,
    interim: usize,
    head: bool,
    no_body: bool,
    connect: bool,
    tunnel: bool,
    authority: Vec<u8>,
    scheme: Vec<u8>,
}

struct Block {
    id: u32,
    promised: Option<u32>,
    end: bool,
    count: usize,
    bytes: Vec<u8>,
}

pub struct Client<'a> {
    limits: Limits,
    reader: Reader,
    requests: hpack::Requests<'a>,
    decoder: hpack::Decoder<'a>,
    output: Vec<u8>,
    streams: HashMap<u32, Stream>,
    awaiting_push: HashSet<u32>,
    urgent_end: usize,
    last: u32,
    promised: u32,
    peer_frame: usize,
    peer_streams: usize,
    peer_section: usize,
    initial: i64,
    send: i64,
    receive: i64,
    preface: bool,
    acknowledged: bool,
    local_goaway: bool,
    remote_goaway: Option<u32>,
    retired: bool,
    pending: Option<Block>,
}

impl<'a> Client<'a> {
    pub fn new(limits: Limits, connection: &'a hpack::Account, aggregate: &'a hpack::Account)
        -> Result<Self>
    {
        if !(DEFAULT_FRAME..=0xff_ffff).contains(&limits.frame) || limits.compression.table < 4096 {
            return Err(Error::Invalid);
        }
        let requests = hpack::Requests::new(limits.compression, connection, aggregate)
            .map_err(|_| Error::Limit)?;
        let decoder = hpack::Decoder::new(limits.compression, connection, aggregate)
            .map_err(|_| Error::Limit)?;
        let mut payload = Vec::new();
        for (key, value) in [
            hpack::LOCAL_TABLE_SETTING, (2, 0), (3, 0), (5, limits.frame as u32),
            (6, limits.compression.section.min(65536) as u32),
        ] {
            payload.extend_from_slice(&key.to_be_bytes());
            payload.extend_from_slice(&value.to_be_bytes());
        }
        let mut output = PREFACE.to_vec();
        write(&mut output, SETTINGS, 0, 0, &payload, DEFAULT_FRAME, limits.output)?;
        Ok(Self {
            urgent_end: output.len(), awaiting_push: HashSet::new(),
            limits, requests, decoder, output, reader: Reader::default(), streams: HashMap::new(),
            last: 0, promised: 0, peer_frame: DEFAULT_FRAME, peer_streams: usize::MAX,
            peer_section: usize::MAX, initial: INITIAL, send: INITIAL, receive: INITIAL,
            preface: false, acknowledged: false, local_goaway: false, remote_goaway: None,
            retired: false, pending: None,
        })
    }

    pub fn take_output(&mut self) -> Vec<u8> {
        self.urgent_end = 0;
        std::mem::take(&mut self.output)
    }

    fn active(&self) -> Result<()> {
        if self.retired { Err(Error::Closed) } else { Ok(()) }
    }

    fn queue(&mut self, kind: u8, flags: u8, id: u32, data: &[u8]) -> Result<()> {
        self.active()?;
        let before = self.output.len();
        write(&mut self.output, kind, flags, id, data, self.peer_frame, self.limits.output)?;
        if kind == PING && flags == ACK {
            let size = self.output.len() - before;
            self.output[self.urgent_end..].rotate_right(size);
            self.urgent_end += size;
        }
        Ok(())
    }

    fn idle(&self, id: u32) -> bool {
        if id & 1 == 1 { id > self.last } else { id > self.promised }
    }

    fn retire_if_done(&mut self, id: u32) {
        if self.streams.get(&id).is_some_and(|s| s.local_end && s.remote_end) {
            self.streams.remove(&id);
        }
    }

    pub fn ping(&mut self, opaque: [u8; 8]) -> Result<()> { self.queue(PING, 0, 0, &opaque) }

    pub fn priority(&mut self, id: u32, dependency: u32, exclusive: bool, weight: u16) -> Result<()> {
        if dependency > MAX || dependency == id || !(1..=256).contains(&weight) {
            return Err(Error::Invalid);
        }
        let mut bytes = [0; 5];
        bytes[..4].copy_from_slice(&(dependency | (u32::from(exclusive) << 31)).to_be_bytes());
        bytes[4] = (weight - 1) as u8;
        self.queue(PRIORITY, 0, id, &bytes)
    }

    pub fn shutdown(&mut self, code: Code) -> Result<()> {
        let mut bytes = [0; 8];
        // No server-initiated stream is accepted.
        bytes[4..].copy_from_slice(&(code as u32).to_be_bytes());
        self.queue(GOAWAY, 0, 0, &bytes)?;
        self.local_goaway = true;
        Ok(())
    }

    pub fn settings_timeout(&mut self) -> Result<()> {
        self.active()?;
        if !self.acknowledged { return Err(self.fail(Code::SettingsTimeout)); }
        Ok(())
    }

    fn fail(&mut self, code: Code) -> Error {
        let _ = self.shutdown(code);
        self.retired = true;
        self.streams.clear();
        self.pending = None;
        self.reader = Reader::default();
        Error::Connection(code)
    }

    fn note_reset(&mut self, id: u32) -> Result<()> {
        if !self.acknowledged && self.streams.get(&id).is_some_and(|s| !s.remote_end) {
            if self.awaiting_push.len() >= self.limits.streams {
                return Err(Error::Limit);
            }
            self.awaiting_push.insert(id);
        }
        Ok(())
    }

    pub fn reset(&mut self, id: u32, code: Code) -> Result<()> {
        if !self.streams.contains_key(&id) { return Err(Error::Invalid); }
        self.note_reset(id)?;
        self.queue(RESET, 0, id, &(code as u32).to_be_bytes())?;
        self.streams.remove(&id);
        Ok(())
    }

    /// Restore credit only as capacity becomes available to the receiver.
    pub fn grant(&mut self, id: u32, amount: u32) -> Result<()> {
        if amount == 0 || amount > MAX { return Err(Error::Invalid); }
        let credit = if id == 0 { self.receive } else {
            self.streams.get(&id).filter(|s| !s.remote_end).ok_or(Error::Invalid)?.receive
        };
        let updated = credit + i64::from(amount);
        if updated > i64::from(MAX) { return Err(Error::Invalid); }
        self.queue(WINDOW, 0, id, &amount.to_be_bytes())?;
        if id == 0 {
            self.receive = updated;
        } else if let Some(s) = self.streams.get_mut(&id) {
            s.receive = updated;
        }
        Ok(())
    }

    fn section(&mut self, id: u32, fields: &[Field], end: bool, stop: &mut impl FnMut() -> bool)
        -> Result<()>
    {
        let bytes = self.requests.encode(true, fields, false).map_err(|_| Error::Limit)?;
        let count = bytes.len().max(1).div_ceil(self.peer_frame);
        let size = bytes.len() + count * 9;
        // Once compression has advanced, a failed publication must not
        // allow a subsequent block to use a different compression history.
        if count > self.limits.compression.frames.min(256) || bytes.len() > self.limits.compression.block
            || size > self.limits.output.saturating_sub(self.output.len())
            || self.output.try_reserve_exact(size).is_err()
        {
            return Err(self.fail(Code::Calm));
        }
        let before = self.output.len();
        for i in 0..count {
            if stop() {
                self.output.truncate(before);
                self.fail(Code::Cancel);
                return Err(Error::Cancelled);
            }
            let kind = if i == 0 { HEADERS } else { CONTINUATION };
            let mut flags = if end && i == 0 { END_STREAM } else { 0 };
            if i + 1 == count { flags |= END_HEADERS; }
            let start = i * self.peer_frame;
            let chunk = &bytes[start..bytes.len().min(start + self.peer_frame)];
            write(&mut self.output, kind, flags, id, chunk, self.peer_frame, self.limits.output)?;
        }
        Ok(())
    }

    fn admit(&self, fields: &[Field], stop: &mut impl FnMut() -> bool) -> Result<()> {
        self.active()?;
        let limits = self.limits.compression;
        if fields.len() > limits.fields.min(1024) { return Err(Error::Limit); }
        let mut size = 0;
        for f in fields {
            if stop() { return Err(Error::Cancelled); }
            if f.name.len().max(f.value.len()) > limits.string.min(16384) { return Err(Error::Limit); }
            size += f.name.len() + f.value.len() + 32;
            if size > self.peer_section.min(limits.section).min(65536) { return Err(Error::Limit); }
        }
        Ok(())
    }

    pub fn request(&mut self, fields: &[Field], end: bool, mut stop: impl FnMut() -> bool)
        -> Result<u32>
    {
        self.admit(fields, &mut stop)?;
        if self.local_goaway || self.remote_goaway.is_some() { return Err(Error::Closed); }
        if self.streams.len() >= self.limits.streams.min(self.peer_streams) {
            return Err(Error::Blocked);
        }
        let id = if self.last == 0 { 1 } else { self.last + 2 };
        if id > MAX { return Err(Error::Closed); }
        let info = fields::validate(fields, Section::Request).ok_or(Error::Invalid)?;
        if info.length.is_some_and(|n| n > self.limits.body || (end && n != 0)) {
            return Err(Error::Invalid);
        }
        self.streams.try_reserve(1).map_err(|_| Error::Limit)?;
        self.section(id, fields, end, &mut stop)?;
        self.streams.insert(id, Stream {
            local_end: end, remote_end: false, send: self.initial, receive: INITIAL,
            suspended: false, sent: 0, received: 0, request_length: info.length,
            response_length: None, response: false, interim: 0, head: info.method == Some(b"HEAD"),
            no_body: false, connect: info.method == Some(b"CONNECT"), tunnel: false,
            authority: info.authority.unwrap_or_default().to_vec(),
            scheme: info.scheme.unwrap_or_default().to_vec(),
        });
        self.last = id;
        Ok(id)
    }

    pub fn trailers(&mut self, id: u32, fields: &[Field], mut stop: impl FnMut() -> bool)
        -> Result<()>
    {
        self.admit(fields, &mut stop)?;
        let s = self.streams.get(&id).ok_or(Error::Closed)?;
        if s.local_end || s.connect || s.request_length.is_some_and(|n| n != s.sent)
            || fields::validate(fields, Section::Trailers).is_none()
        {
            return Err(Error::Invalid);
        }
        self.section(id, fields, true, &mut stop)?;
        if let Some(s) = self.streams.get_mut(&id) { s.local_end = true; }
        self.retire_if_done(id);
        Ok(())
    }

    /// Submit one DATA frame. A blocked write consumes no credit.
    pub fn data(&mut self, id: u32, data: &[u8], end: bool, mut stop: impl FnMut() -> bool)
        -> Result<()>
    {
        self.active()?;
        if stop() { return Err(Error::Cancelled); }
        if data.len() > self.peer_frame { return Err(Error::Limit); }
        let s = self.streams.get(&id).ok_or(Error::Closed)?;
        if s.local_end { return Err(Error::Closed); }
        let len = data.len() as i64;
        if s.suspended || len > s.send.min(self.send) || (!end && s.send.min(self.send) == 0) {
            return Err(Error::Blocked);
        }
        let sent = s.sent.checked_add(len as u64).ok_or(Error::Limit)?;
        if sent > self.limits.body { return Err(Error::Limit); }
        if s.request_length.is_some_and(|n| sent > n || (end && sent != n)) {
            return Err(Error::Invalid);
        }
        self.queue(DATA, u8::from(end), id, data)?;
        self.send -= len;
        if let Some(s) = self.streams.get_mut(&id) {
            s.send -= len;
            s.sent = sent;
            s.local_end = end;
        }
        self.retire_if_done(id);
        Ok(())
    }
}

#[cfg(test)]
#[path = "http2_tests.rs"]
mod tests;
