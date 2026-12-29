#![allow(dead_code)]
use crate::{
    qpack::{self, Field},
    quic::{self, Role},
};
use std::collections::{BTreeMap, BTreeSet};
#[path = "http3_message.rs"]
pub mod message;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub bytes: usize,
    pub frames: usize,
    pub settings: usize,
    pub fields: usize,
    pub section_bytes: usize,
    pub content: u64,
    pub pushes: usize,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u64)]
pub enum Code {
    NoError = 0x100,
    GeneralProtocol,
    Internal,
    StreamCreation,
    ClosedCriticalStream,
    FrameUnexpected,
    FrameError,
    ExcessiveLoad,
    IdError,
    SettingsError,
    MissingSettings,
    RequestRejected,
    RequestCancelled,
    RequestIncomplete,
    MessageError,
    ConnectError,
    VersionFallback,
    DecompressionFailed = 0x200,
    EncoderStreamError,
    DecoderStreamError,
}
use Code::*;
impl Code {
    pub fn from_wire(n: u64) -> Option<Code> {
        const ALL: [Code; 17] = [
            NoError,
            GeneralProtocol,
            Internal,
            StreamCreation,
            ClosedCriticalStream,
            FrameUnexpected,
            FrameError,
            ExcessiveLoad,
            IdError,
            SettingsError,
            MissingSettings,
            RequestRejected,
            RequestCancelled,
            RequestIncomplete,
            MessageError,
            ConnectError,
            VersionFallback,
        ];
        match n {
            0x100..=0x110 => Some(ALL[(n - 0x100) as usize]),
            0x200 => Some(DecompressionFailed),
            0x201 => Some(EncoderStreamError),
            0x202 => Some(DecoderStreamError),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    Connection(Code),
    Stream(Code),
    Limit,
    Cancelled,
}
use Error::*;
type Result<T> = std::result::Result<T, Error>;
type Cancel<'a> = &'a dyn Fn() -> bool;
impl From<qpack::Error> for Error {
    fn from(e: qpack::Error) -> Self {
        match e {
            qpack::Error::Cancelled => Cancelled,
            qpack::Error::Limit => Limit,
            qpack::Error::EncoderStream => Connection(EncoderStreamError),
            qpack::Error::DecoderStream => Connection(DecoderStreamError),
            _ => Connection(DecompressionFailed),
        }
    }
}
fn require(ok: bool, e: Error) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(e)
    }
}
fn poll(c: Cancel) -> Result<()> {
    require(!c(), Cancelled)
}
fn int(b: &mut &[u8]) -> Result<u64> {
    let (n, w) = quic::integer(b).map_err(|_| Connection(FrameError))?;
    *b = &b[w..];
    Ok(n)
}
fn put(v: &mut Vec<u8>, b: &[u8], l: Limits) -> Result<()> {
    require(b.len() <= l.bytes.saturating_sub(v.len()), Limit)?;
    v.try_reserve(b.len()).map_err(|_| Limit)?;
    v.extend(b);
    Ok(())
}
fn number(v: &mut Vec<u8>, n: u64, l: Limits) -> Result<()> {
    put(v, &quic::varint(n).map_err(|_| Connection(IdError))?, l)
}
pub type Settings = BTreeMap<u64, u64>;
fn setting(id: u64) -> Result<()> {
    require(!matches!(id, 0 | 2..=5), Connection(SettingsError))
}
pub fn grease(id: u64) -> bool {
    id >= 33 && (id - 33) % 31 == 0
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame<'a> {
    Data(&'a [u8]),
    Headers(&'a [u8]),
    CancelPush(u64),
    Settings(Settings),
    PushPromise(u64, &'a [u8]),
    Goaway(u64),
    MaxPushId(u64),
    Unknown(u64, &'a [u8]),
}
fn unknown(tag: u64) -> Result<()> {
    require(!matches!(tag, 0..=9 | 13), Connection(FrameUnexpected))
}
/// Validate a local configuration that may not use any reserved identifier,
/// including extension probes. Peer probes have no semantics under RFC 9114.
pub fn strict_settings(payload: &[u8], l: Limits, c: Cancel) -> Result<Settings> {
    poll(c)?;
    require(payload.len() <= l.bytes, Limit)?;
    let Frame::Settings(s) = parse(4, payload, l, c)? else {
        return Err(Connection(SettingsError));
    };
    require(!s.keys().any(|&n| grease(n)), Connection(SettingsError))?;
    Ok(s)
}
fn parse<'a>(tag: u64, mut p: &'a [u8], l: Limits, c: Cancel) -> Result<Frame<'a>> {
    Ok(match tag {
        0 => Frame::Data(p),
        1 => Frame::Headers(p),
        3 | 7 | 13 => {
            let n = int(&mut p)?;
            require(p.is_empty(), Connection(FrameError))?;
            match tag {
                3 => Frame::CancelPush(n),
                7 => Frame::Goaway(n),
                _ => Frame::MaxPushId(n),
            }
        }
        4 => {
            let mut settings = Settings::new();
            while !p.is_empty() {
                poll(c)?;
                require(settings.len() < l.settings, Limit)?;
                let key = int(&mut p)?;
                setting(key)?;
                let value = int(&mut p)?;
                require(
                    settings.insert(key, value).is_none(),
                    Connection(SettingsError),
                )?
            }
            Frame::Settings(settings)
        }
        5 => Frame::PushPromise(int(&mut p)?, p),
        _ => {
            unknown(tag)?;
            Frame::Unknown(tag, p)
        }
    })
}
/// Read one complete frame, returning the consumed length. Retain an incomplete suffix until FIN.
pub fn next<'a>(
    b: &'a [u8],
    fin: bool,
    l: Limits,
    c: Cancel,
) -> Result<Option<(Frame<'a>, usize)>> {
    poll(c)?;
    if b.is_empty() {
        return Ok(None);
    }
    let mut r = b;
    let (tag, n) = match (int(&mut r), int(&mut r)) {
        (Ok(t), Ok(n)) => (t, usize::try_from(n).map_err(|_| Limit)?),
        _ if !fin => return Ok(None),
        _ => return Err(Connection(FrameError)),
    };
    let len = (b.len() - r.len()).checked_add(n).ok_or(Limit)?;
    require(len <= l.bytes, Limit)?;
    if r.len() < n {
        return if fin {
            Err(Connection(FrameError))
        } else {
            Ok(None)
        };
    }
    Ok(Some((parse(tag, &r[..n], l, c)?, len)))
}
pub fn frames<'a>(mut b: &'a [u8], l: Limits, c: Cancel) -> Result<Vec<Frame<'a>>> {
    poll(c)?;
    require(b.len() <= l.bytes, Limit)?;
    let mut out = vec![];
    while !b.is_empty() {
        require(out.len() < l.frames, Limit)?;
        let (frame, n) = next(b, true, l, c)?.ok_or(Connection(FrameError))?;
        out.push(frame);
        b = &b[n..]
    }
    Ok(out)
}
pub fn write(f: &Frame, l: Limits, c: Cancel) -> Result<Vec<u8>> {
    poll(c)?;
    let mut p = vec![];
    let tag = match f {
        Frame::Data(b) => {
            put(&mut p, b, l)?;
            0
        }
        Frame::Headers(b) => {
            put(&mut p, b, l)?;
            1
        }
        Frame::CancelPush(n) => {
            number(&mut p, *n, l)?;
            3
        }
        Frame::Settings(s) => {
            require(s.len() <= l.settings, Limit)?;
            for (&k, &v) in s {
                poll(c)?;
                setting(k)?;
                number(&mut p, k, l)?;
                number(&mut p, v, l)?
            }
            4
        }
        Frame::PushPromise(n, b) => {
            number(&mut p, *n, l)?;
            put(&mut p, b, l)?;
            5
        }
        Frame::Goaway(n) => {
            number(&mut p, *n, l)?;
            7
        }
        Frame::MaxPushId(n) => {
            number(&mut p, *n, l)?;
            13
        }
        Frame::Unknown(n, b) => {
            unknown(*n)?;
            put(&mut p, b, l)?;
            *n
        }
    };
    let mut out = vec![];
    number(&mut out, tag, l)?;
    number(&mut out, p.len() as u64, l)?;
    put(&mut out, &p, l)?;
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uni {
    Control,
    Push(u64),
    Encoder,
    Decoder,
    Ignore(u64),
}
impl Uni {
    pub fn read(b: &[u8]) -> Result<(Self, usize)> {
        let mut r = b;
        let kind = match int(&mut r)? {
            0 => Self::Control,
            1 => Self::Push(int(&mut r)?),
            2 => Self::Encoder,
            3 => Self::Decoder,
            n => Self::Ignore(n),
        };
        Ok((kind, b.len() - r.len()))
    }
    pub fn write(self, l: Limits) -> Result<Vec<u8>> {
        let mut v = vec![];
        let n = match self {
            Self::Control => 0,
            Self::Push(_) => 1,
            Self::Encoder => 2,
            Self::Decoder => 3,
            Self::Ignore(n) => {
                require(n >= 4, Connection(StreamCreation))?;
                n
            }
        };
        number(&mut v, n, l)?;
        if let Self::Push(id) = self {
            number(&mut v, id, l)?
        }
        Ok(v)
    }
    pub fn close(self) -> Result<()> {
        require(
            matches!(self, Self::Push(_) | Self::Ignore(_)),
            Connection(ClosedCriticalStream),
        )
    }
}
pub fn request_stream(id: u64) -> Result<()> {
    require(id <= quic::MAX && id & 3 == 0, Connection(StreamCreation))
}
#[derive(Default)]
struct Side {
    critical: [bool; 3],
    settings: Option<Settings>,
    goaway: Option<u64>,
}
#[derive(Default)]
pub struct ConnectionState {
    client: Side,
    server: Side,
    max_push: Option<u64>,
    push_streams: BTreeSet<u64>,
    promises: BTreeMap<u64, Vec<Field>>,
}
impl ConnectionState {
    fn side(&self, sender: Role) -> &Side {
        if sender == Role::Client {
            &self.client
        } else {
            &self.server
        }
    }
    fn side_mut(&mut self, sender: Role) -> &mut Side {
        if sender == Role::Client {
            &mut self.client
        } else {
            &mut self.server
        }
    }
    pub fn goaway(&self, sender: Role) -> Option<u64> {
        self.side(sender).goaway
    }
    pub fn settings(&self, sender: Role) -> Option<&Settings> {
        self.side(sender).settings.as_ref()
    }
    /// Existing streams below a GOAWAY cutoff may still complete.
    pub fn may_initiate(&self, initiator: Role) -> bool {
        match initiator {
            Role::Client => self.server.goaway.is_none(),
            Role::Server => self.client.goaway.is_none(),
        }
    }
    pub fn rejected(&self, initiator: Role, id: u64) -> Result<bool> {
        require(
            id <= quic::MAX && (initiator != Role::Client || id & 3 == 0),
            Connection(IdError),
        )?;
        let cutoff = match initiator {
            Role::Client => self.server.goaway,
            Role::Server => self.client.goaway,
        };
        Ok(cutoff.is_some_and(|n| id >= n))
    }
    fn push_allowed(&self, n: u64) -> Result<()> {
        require(
            self.max_push.is_some_and(|max| n <= max),
            Connection(IdError),
        )
    }
    pub fn open(&mut self, sender: Role, stream: Uni, l: Limits) -> Result<()> {
        let slot = match stream {
            Uni::Control => 0,
            Uni::Encoder => 1,
            Uni::Decoder => 2,
            Uni::Ignore(n) => {
                return require((4..=quic::MAX).contains(&n), Connection(StreamCreation))
            }
            Uni::Push(n) => {
                require(sender == Role::Server, Connection(StreamCreation))?;
                self.push_allowed(n)?;
                require(!self.push_streams.contains(&n), Connection(IdError))?;
                require(self.push_streams.len() < l.pushes, Limit)?;
                self.push_streams.insert(n);
                return Ok(());
            }
        };
        let flag = &mut self.side_mut(sender).critical[slot];
        require(!*flag, Connection(StreamCreation))?;
        *flag = true;
        Ok(())
    }
    pub fn control(&mut self, sender: Role, f: &Frame, l: Limits, c: Cancel) -> Result<()> {
        poll(c)?;
        let side = self.side(sender);
        require(side.critical[0], Connection(StreamCreation))?;
        if side.settings.is_none() {
            let Frame::Settings(s) = f else {
                return Err(Connection(MissingSettings));
            };
            require(s.len() <= l.settings, Limit)?;
            let mut known = Settings::new();
            for (&k, &v) in s {
                poll(c)?;
                setting(k)?;
                require(k <= quic::MAX && v <= quic::MAX, Connection(SettingsError))?;
                if matches!(k, 1 | 6 | 7) {
                    known.insert(k, v);
                }
            }
            self.side_mut(sender).settings = Some(known);
            return Ok(());
        }
        match *f {
            Frame::Goaway(id) => {
                require(
                    id <= quic::MAX
                        && (sender != Role::Server || id & 3 == 0)
                        && side.goaway.is_none_or(|prev| id <= prev),
                    Connection(IdError),
                )?;
                self.side_mut(sender).goaway = Some(id)
            }
            Frame::MaxPushId(n) => {
                require(sender == Role::Client, Connection(FrameUnexpected))?;
                require(
                    n <= quic::MAX && self.max_push.is_none_or(|max| n >= max),
                    Connection(IdError),
                )?;
                self.max_push = Some(n)
            }
            Frame::CancelPush(n) => {
                self.push_allowed(n)?;
                require(
                    sender != Role::Client || self.promises.contains_key(&n),
                    Connection(IdError),
                )?
            }
            Frame::Unknown(n, _) => unknown(n)?,
            _ => return Err(Connection(FrameUnexpected)),
        }
        Ok(())
    }
    pub fn promise(&mut self, n: u64, fields: &[Field], l: Limits, c: Cancel) -> Result<()> {
        self.push_allowed(n)?;
        message::inspect(message::Section::Request, fields, l, c)?;
        if let Some(prev) = self.promises.get(&n) {
            require(
                prev.len() == fields.len()
                    && prev
                        .iter()
                        .zip(fields)
                        .all(|(a, b)| a.name == b.name && a.value == b.value),
                Connection(GeneralProtocol),
            )?
        } else {
            require(self.promises.len() < l.pushes, Limit)?;
            self.promises.insert(n, fields.to_vec());
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "http3_tests.rs"]
mod tests;
