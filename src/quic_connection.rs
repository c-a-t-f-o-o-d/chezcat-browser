//! QUIC connection decisions. Paths and timestamps are supplied by the transport.
#![allow(dead_code)]
use crate::quic::{self, Frame, Role, MAX};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Initial,
    Handshake,
    Zero,
    One,
}
pub fn allowed(level: Level, sender: Role, frame: &Frame<'_>) -> bool {
    use Frame::*;
    use Level::*;
    if level == Zero && sender == Role::Server {
        return false;
    }
    match frame {
        Padding
        | Ping
        | Close {
            trigger: Some(_), ..
        } => true,
        Ack { .. } | Crypto(..) => level != Zero,
        Token(_) | HandshakeDone => sender == Role::Server && level == One,
        Response(_) => level == One,
        _ => matches!(level, Zero | One),
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Limit,
    Cancelled,
    Protocol,
    IdLimit,
    Amplification,
    Path,
    State,
    Version,
    Protection,
    Stream(quic::Error),
}
pub type Result<T> = std::result::Result<T, Error>;
fn poll(stop: &dyn Fn() -> bool) -> Result<()> {
    if stop() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}
pub trait Protection {
    fn open(&mut self, level: Level, data: &[u8], max: usize) -> Result<Vec<u8>>;
    fn seal(&mut self, level: Level, number: u64, data: &[u8], max: usize) -> Result<Vec<u8>>;
    fn handshake(&mut self, level: Level, offset: u64, data: &[u8]) -> Result<bool>;
    fn valid_retry(&self, original: &[u8], wire: &[u8]) -> bool;
}
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Id {
    pub sequence: u64,
    pub bytes: Vec<u8>,
    pub reset: Option<[u8; 16]>,
}
pub struct Ids {
    issued: BTreeMap<u64, Id>,
    retired: BTreeSet<u64>,
    floor: u64,
    active: usize,
    history: usize,
    zero: bool,
}
impl Ids {
    pub fn new(first: Id, active: usize, history: usize) -> Result<Self> {
        if first.sequence != 0
            || first.bytes.len() > 20
            || active < 2
            || history == 0
            || first.bytes.is_empty() && first.reset.is_some()
        {
            return Err(Error::Protocol);
        }
        Ok(Self {
            zero: first.bytes.is_empty(),
            issued: BTreeMap::from([(0, first)]),
            retired: BTreeSet::new(),
            floor: 0,
            active,
            history,
        })
    }
    pub fn live(&self, n: u64) -> Option<&Id> {
        self.issued
            .get(&n)
            .filter(|_| n >= self.floor && !self.retired.contains(&n))
    }
    /// Use separate sets for issued and received IDs. Returns RETIRE_CONNECTION_ID sequences.
    pub fn issue(&mut self, id: Id, prior: u64, c: &dyn Fn() -> bool) -> Result<Vec<u64>> {
        poll(c)?;
        let n = id.sequence;
        if self.zero
            || id.bytes.is_empty()
            || id.bytes.len() > 20
            || n > MAX
            || prior > n
            || id.reset.is_none()
        {
            return Err(Error::Protocol);
        }
        if !self.issued.contains_key(&n) && self.issued.len() >= self.history {
            return Err(Error::Limit);
        }
        let floor = prior.max(self.floor);
        let mut retire = vec![];
        let mut live = 0;
        for (&seq, entry) in &self.issued {
            poll(c)?;
            if (seq == n && entry != &id)
                || (seq != n && (entry.bytes == id.bytes || entry.reset == id.reset))
            {
                return Err(Error::Protocol);
            }
            if self.live(seq).is_some() {
                if seq < floor {
                    retire.push(seq)
                } else {
                    live += 1
                }
            }
        }
        if !self.issued.contains_key(&n) {
            if n < floor {
                retire.push(n)
            } else {
                live += 1
            }
        }
        if live > self.active {
            return Err(Error::IdLimit);
        }
        self.issued.insert(n, id);
        self.floor = floor;
        Ok(retire)
    }
    pub fn retire(&mut self, n: u64, packet_destination: &[u8]) -> Result<bool> {
        if self.zero
            || self
                .issued
                .get(&n)
                .is_none_or(|id| id.bytes == packet_destination)
        {
            return Err(Error::Protocol);
        }
        Ok(self.retired.insert(n))
    }
    /// Only after unsuccessful packet processing. The caller supplies its token comparator.
    pub fn reset(
        &self,
        data: &[u8],
        equal: impl Fn(&[u8; 16], &[u8]) -> bool,
        c: &dyn Fn() -> bool,
    ) -> Result<bool> {
        poll(c)?;
        if data.len() < 21 {
            return Ok(false);
        }
        let mut found = false;
        for &seq in self.issued.keys() {
            poll(c)?;
            if let Some(t) = self.live(seq).and_then(|v| v.reset) {
                found |= equal(&t, &data[data.len() - 16..])
            }
        }
        Ok(found)
    }
}
#[derive(Default)]
struct Path {
    received: u64,
    sent: u64,
    valid: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Open,
    Closing(u64),
    Draining(u64),
    Closed,
}
pub struct Connection {
    role: Role,
    paths: BTreeMap<u64, Path>,
    pending: BTreeMap<[u8; 8], u64>,
    limit: usize,
    pub current: u64,
    pub confirmed: bool,
    pub migration_disabled: bool,
    highest: Option<u64>,
    pub phase: Phase,
    last: u64,
    first_send: bool,
    idle: u64,
}
impl Connection {
    pub fn new(
        role: Role,
        path: u64,
        limit: usize,
        now: u64,
        local_idle: u64,
        peer_idle: u64,
    ) -> Result<Self> {
        if limit == 0 {
            return Err(Error::Limit);
        }
        let idle = if local_idle == 0 || peer_idle == 0 {
            local_idle.max(peer_idle)
        } else {
            local_idle.min(peer_idle)
        };
        Ok(Self {
            role,
            paths: BTreeMap::from([(
                path,
                Path {
                    valid: role == Role::Client,
                    ..Path::default()
                },
            )]),
            pending: BTreeMap::new(),
            limit,
            current: path,
            confirmed: false,
            migration_disabled: false,
            highest: None,
            phase: Phase::Open,
            last: now,
            first_send: true,
            idle,
        })
    }
    pub fn receive(&mut self, path: u64, bytes: u64, authenticated: bool, now: u64) -> Result<()> {
        if self.phase != Phase::Open {
            return Err(Error::State);
        }
        if !self.paths.contains_key(&path) && self.paths.len() >= self.limit {
            return Err(Error::Limit);
        }
        let p = self.paths.entry(path).or_default();
        p.received = p.received.checked_add(bytes).ok_or(Error::Limit)?;
        if authenticated {
            self.last = self.last.max(now);
            self.first_send = true
        }
        Ok(())
    }
    pub fn validate(&mut self, path: u64) -> Result<()> {
        self.paths.get_mut(&path).ok_or(Error::Path)?.valid = true;
        Ok(())
    }
    pub fn send(&mut self, path: u64, bytes: u64, eliciting: bool, now: u64) -> Result<()> {
        if !matches!(self.phase, Phase::Open | Phase::Closing(_)) {
            return Err(Error::State);
        }
        let p = self.paths.get_mut(&path).ok_or(Error::Path)?;
        let total = p.sent.checked_add(bytes).ok_or(Error::Limit)?;
        if self.role == Role::Server && !p.valid && total > p.received.saturating_mul(3) {
            return Err(Error::Amplification);
        }
        p.sent = total;
        if eliciting && self.first_send {
            self.last = self.last.max(now);
            self.first_send = false
        }
        Ok(())
    }
    pub fn challenge(&mut self, path: u64, value: [u8; 8]) -> Result<Frame<'static>> {
        if !self.paths.contains_key(&path) || self.pending.contains_key(&value) {
            return Err(Error::Path);
        }
        if self.pending.len() >= self.limit {
            return Err(Error::Limit);
        }
        self.pending.insert(value, path);
        Ok(Frame::Challenge(value))
    }
    pub fn echo(path: u64, value: [u8; 8]) -> (u64, Frame<'static>) {
        (path, Frame::Response(value))
    }
    pub fn response(&mut self, value: [u8; 8]) -> Result<u64> {
        let path = self.pending.remove(&value).ok_or(Error::Protocol)?;
        self.validate(path)?;
        Ok(path)
    }
    pub fn initiate(&mut self, path: u64, preferred: bool) -> Result<()> {
        if self.role != Role::Client
            || !self.confirmed
            || self.migration_disabled && !preferred
            || !self.paths.get(&path).is_some_and(|p| p.valid)
        {
            return Err(Error::Path);
        }
        self.current = path;
        Ok(())
    }
    /// The caller determines whether the address change is only NAT rebinding.
    pub fn peer_path(
        &mut self,
        path: u64,
        pn: u64,
        probing: bool,
        rebinding: bool,
    ) -> Result<bool> {
        if pn > MAX || !self.paths.contains_key(&path) {
            return Err(Error::Path);
        }
        if probing || self.highest.is_some_and(|n| pn <= n) {
            return Ok(false);
        }
        if self.current == path {
            self.highest = Some(pn);
            return Ok(false);
        }
        if !self.confirmed || !rebinding && (self.migration_disabled || self.role == Role::Client) {
            return Err(Error::Path);
        }
        self.highest = Some(pn);
        self.current = path;
        Ok(true)
    }
    pub fn close(&mut self, now: u64, pto: u64, peer: bool) {
        let until = now.saturating_add(pto.saturating_mul(3));
        self.phase = match self.phase {
            Phase::Open if peer => Phase::Draining(until),
            Phase::Open => Phase::Closing(until),
            Phase::Closing(end) if peer => Phase::Draining(end),
            p => p,
        }
    }
    pub fn reset(&mut self, now: u64, pto: u64) {
        self.close(now, pto, true)
    }
    pub fn tick(&mut self, now: u64, pto: u64) -> Phase {
        let expired = match self.phase {
            Phase::Open => {
                self.idle != 0
                    && now.saturating_sub(self.last) >= self.idle.max(pto.saturating_mul(3))
            }
            Phase::Closing(end) | Phase::Draining(end) => now >= end,
            Phase::Closed => true,
        };
        if expired {
            self.phase = Phase::Closed
        }
        self.phase
    }
}
pub struct Attempt {
    pub version: u32,
    pub local: Vec<u8>,
    pub original: Vec<u8>,
    pub accepted_packet: bool,
    pub retry_source: Option<Vec<u8>>,
}
impl Attempt {
    pub fn negotiate(
        &self,
        packet: &quic::Packet<'_>,
        supported: &[u32],
        limit: usize,
        c: &dyn Fn() -> bool,
    ) -> Result<Option<u32>> {
        poll(c)?;
        let quic::Packet::Versions {
            src, dst, versions, ..
        } = packet
        else {
            return Err(Error::Protocol);
        };
        if self.accepted_packet
            || self.retry_source.is_some()
            || *dst != self.local
            || *src != self.original
        {
            return Ok(None);
        }
        if versions.len() > limit || supported.len() > limit {
            return Err(Error::Limit);
        }
        if versions.contains(&self.version) {
            return Ok(None);
        }
        for &v in supported {
            poll(c)?;
            if v != 0 && versions.contains(&v) {
                return Ok(Some(v));
            }
        }
        Err(Error::Version)
    }
    pub fn retry(
        &mut self,
        packet: &quic::Packet<'_>,
        wire: &[u8],
        keys: &dyn Protection,
        limit: usize,
        c: &dyn Fn() -> bool,
    ) -> Result<bool> {
        poll(c)?;
        let quic::Packet::Retry {
            src, dst, token, ..
        } = packet
        else {
            return Err(Error::Protocol);
        };
        if wire.len() > limit || token.len() > limit {
            return Err(Error::Limit);
        }
        if self.accepted_packet
            || self.retry_source.is_some()
            || *dst != self.local
            || *src == self.original
            || src.len() > 20
            || token.is_empty()
            || !keys.valid_retry(&self.original, wire)
        {
            return Ok(false);
        }
        self.retry_source = Some(src.to_vec());
        Ok(true)
    }
}
/// Bytes are already reassembled, contiguous and authenticated.
#[derive(Debug, Clone, Copy)]
pub enum StreamEvent<'a> {
    Data { id: u64, bytes: &'a [u8], fin: bool },
    Reset { id: u64, code: u64 },
    Stop { id: u64, code: u64 },
}
pub fn stream_event<'a>(
    streams: &mut quic::stream::Connection,
    f: &Frame<'a>,
    c: &dyn Fn() -> bool,
) -> Result<StreamEvent<'a>> {
    use quic::stream::Event;
    poll(c)?;
    let (id, action, event) = match *f {
        Frame::Stream {
            id,
            offset,
            fin,
            data,
            ..
        } => (
            id,
            Event::ReceiveData {
                offset: offset.unwrap_or(0),
                len: data.len() as u64,
                fin,
            },
            StreamEvent::Data {
                id,
                bytes: data,
                fin,
            },
        ),
        Frame::Reset(id, code, size) => {
            (id, Event::PeerReset(size), StreamEvent::Reset { id, code })
        }
        Frame::Stop(id, code) => (id, Event::StopSending, StreamEvent::Stop { id, code }),
        _ => return Err(Error::Protocol),
    };
    streams.event(id, action, c).map_err(Error::Stream)?;
    Ok(event)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn id(n: u8) -> Id {
        Id {
            sequence: n.into(),
            bytes: vec![n],
            reset: Some([n; 16]),
        }
    }
    #[test]
    fn rotation_limits_and_reset() {
        let mut ids = Ids::new(id(0), 2, 4).unwrap();
        ids.issue(id(1), 0, &|| false).unwrap();
        assert_eq!(ids.issue(id(2), 0, &|| false), Err(Error::IdLimit));
        assert_eq!(ids.issue(id(2), 1, &|| false), Ok(vec![0]));
        assert_eq!(ids.retire(1, &[1]), Err(Error::Protocol));
        assert_eq!(ids.retire(1, &[2]), Ok(true));
        for (n, yes) in [(1, false), (2, true)] {
            assert_eq!(ids.reset(&[n; 21], |a, b| a == b, &|| false), Ok(yes))
        }
        assert_eq!(ids.reset(&[2; 20], |_, _| true, &|| false), Ok(false));
        assert_eq!(ids.issue(id(3), 0, &|| true), Err(Error::Cancelled))
    }
    #[test]
    fn path_validation_and_migration() {
        let mut x = Connection::new(Role::Server, 1, 2, 0, 0, 0).unwrap();
        x.receive(2, 50, true, 10).unwrap();
        x.send(2, 150, true, 11).unwrap();
        assert_eq!(x.send(2, 1, false, 12), Err(Error::Amplification));
        assert_eq!(x.peer_path(2, 3, false, false), Err(Error::Path));
        x.confirmed = true;
        x.migration_disabled = true;
        assert_eq!(x.peer_path(2, 4, true, true), Ok(false));
        assert_eq!(x.peer_path(2, 4, false, true), Ok(true));
        assert_eq!(x.peer_path(1, 3, false, true), Ok(false));
        x.challenge(2, [4; 8]).unwrap();
        assert_eq!(x.response([4; 8]), Ok(2));
        x.send(2, 2000, true, 13).unwrap();
        assert_eq!(x.response([4; 8]), Err(Error::Protocol));
        assert_eq!(x.receive(3, 1, true, 14), Err(Error::Limit))
    }
    #[test]
    fn idle_and_drain() {
        let mut x = Connection::new(Role::Client, 0, 2, 0, 2, 50).unwrap();
        x.send(0, 1, true, 1).unwrap();
        x.send(0, 1, true, 3).unwrap();
        assert_eq!(x.tick(6, 2), Phase::Open);
        assert_eq!(x.tick(7, 2), Phase::Closed);
        let mut y = Connection::new(Role::Client, 0, 2, 0, 0, 0).unwrap();
        y.close(1, 4, false);
        assert_eq!(y.phase, Phase::Closing(13));
        y.close(2, 4, true);
        assert_eq!(y.send(0, 1, false, 3), Err(Error::State));
        assert_eq!(y.tick(13, 4), Phase::Closed)
    }
    #[test]
    fn frame_matrix() {
        use Level::*;
        for l in [Initial, Handshake, Zero, One] {
            assert_eq!(
                allowed(l, Role::Client, &Frame::Challenge([0; 8])),
                matches!(l, Zero | One)
            );
            assert_eq!(allowed(l, Role::Client, &Frame::Crypto(0, &[])), l != Zero);
            assert_eq!(allowed(l, Role::Server, &Frame::HandshakeDone), l == One);
            assert_eq!(
                allowed(
                    l,
                    Role::Client,
                    &Frame::Close {
                        code: 0,
                        trigger: None,
                        reason: b""
                    }
                ),
                matches!(l, Zero | One)
            )
        }
    }
    struct Keys;
    impl Protection for Keys {
        fn open(&mut self, _: Level, _: &[u8], _: usize) -> Result<Vec<u8>> {
            Err(Error::Protection)
        }
        fn seal(&mut self, _: Level, _: u64, _: &[u8], _: usize) -> Result<Vec<u8>> {
            Err(Error::Protection)
        }
        fn handshake(&mut self, _: Level, _: u64, _: &[u8]) -> Result<bool> {
            Ok(false)
        }
        fn valid_retry(&self, _: &[u8], wire: &[u8]) -> bool {
            wire == [1]
        }
    }
    #[test]
    fn version_and_retry() {
        let mut a = Attempt {
            version: 1,
            local: vec![2],
            original: vec![3],
            accepted_packet: false,
            retry_source: None,
        };
        let v = quic::Packet::Versions {
            bits: 0,
            dst: &[2],
            src: &[3],
            versions: vec![0x6b3343cf],
        };
        assert_eq!(a.negotiate(&v, &[1], 2, &|| false), Err(Error::Version));
        assert_eq!(
            a.negotiate(&v, &[0x6b3343cf], 2, &|| false),
            Ok(Some(0x6b3343cf))
        );
        let r = quic::Packet::Retry {
            bits: 0,
            dst: &[2],
            src: &[4],
            token: b"token",
            tag: [0; 16],
        };
        for (x, want) in [(0, false), (1, true), (1, false)] {
            assert_eq!(a.retry(&r, &[x], &Keys, 100, &|| false), Ok(want))
        }
    }
}

#[cfg(test)]
#[test]
fn delivers_stream_bytes_after_credit_check() {
    let credit = quic::stream::Credit {
        connection: 16,
        local_bidi: 8,
        remote_bidi: 8,
        uni: 8,
        streams: [2, 2],
    };
    let mut state = quic::stream::Connection::new(
        Role::Server,
        credit,
        credit,
        quic::Limits {
            bytes: 32,
            items: 8,
            datagram: 0,
        },
    )
    .unwrap();
    let f = Frame::Stream {
        id: 0,
        offset: Some(0),
        length: true,
        fin: true,
        data: b"hi",
    };
    assert!(matches!(
        stream_event(&mut state, &f, &|| false),
        Ok(StreamEvent::Data {
            id: 0,
            bytes: b"hi",
            fin: true
        })
    ));
    let bad = Frame::Stream {
        id: 4,
        offset: Some(8),
        length: true,
        fin: false,
        data: b"z",
    };
    assert_eq!(
        stream_event(&mut state, &bad, &|| false).unwrap_err(),
        Error::Stream(quic::Error::FlowControl)
    );
}
