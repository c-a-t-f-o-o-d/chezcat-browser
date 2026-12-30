//! HTTP/3 endpoint above ordered QUIC stream events. Push stays disabled.
#![allow(dead_code)]
use crate::{
    http3::{
        self as h,
        message::{self, Direction, Message, Method},
        Code::*,
        Error, Frame, Uni,
    },
    qpack,
    quic::{self, Role},
    quic_connection::StreamEvent,
};
use std::collections::{BTreeMap, BTreeSet};
use Error::{Cancelled, Connection as Conn, Limit, Stream};
type Result<T> = std::result::Result<T, Error>;
type Stop<'a> = &'a dyn Fn() -> bool;
fn poll(c: Stop) -> Result<()> {
    if c() {
        Err(Cancelled)
    } else {
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Priority {
    pub urgency: u8,
    pub incremental: bool,
}
impl Default for Priority {
    fn default() -> Self {
        Self {
            urgency: 3,
            incremental: false,
        }
    }
}
impl Priority {
    pub fn parse(input: &[u8], max: usize, c: Stop) -> Result<Self> {
        if input.len() > max {
            return Err(Limit);
        }
        let mut p = Self::default();
        let mut start = 0;
        let mut quote = false;
        let mut escaped = false;
        let mut group = false;
        for (i, &v) in input.iter().chain([&b',']).enumerate() {
            poll(c)?;
            if !matches!(v, 32..=126 | 9) {
                return Err(Conn(FrameError));
            }
            if escaped {
                escaped = false;
                continue;
            }
            if v == b'"' {
                quote = !quote;
                continue;
            }
            if quote {
                escaped = v == b'\\';
                continue;
            }
            if v == b'(' {
                if group {
                    return Err(Conn(FrameError));
                }
                group = true
            }
            if v == b')' {
                if !group {
                    return Err(Conn(FrameError));
                }
                group = false
            }
            if v != b',' || group {
                continue;
            }
            let text = std::str::from_utf8(&input[start..i])
                .map_err(|_| Conn(FrameError))?
                .trim();
            start = i + 1;
            if text.is_empty() && input.is_empty() {
                continue;
            }
            let item = text.split(';').next().ok_or(Conn(FrameError))?;
            let (name, value) = item.split_once('=').unwrap_or((item, "?1"));
            if !name
                .as_bytes()
                .first()
                .is_some_and(|v| v.is_ascii_lowercase() || *v == b'*')
                || !name
                    .bytes()
                    .all(|v| v.is_ascii_lowercase() || v.is_ascii_digit() || b"_-.*".contains(&v))
                || value.is_empty()
            {
                return Err(Conn(FrameError));
            }
            match name {
                "u" => p.urgency = value.parse::<u8>().ok().filter(|&n| n <= 7).unwrap_or(3),
                "i" => p.incremental = value == "?1",
                _ => {}
            }
        }
        if group || quote {
            return Err(Conn(FrameError));
        }
        Ok(p)
    }
    pub fn frame(self, id: u64, l: h::Limits, c: Stop) -> Result<Vec<u8>> {
        h::request_stream(id)?;
        if self.urgency > 7 {
            return Err(Conn(FrameError));
        }
        let mut data = quic::varint(id).map_err(|_| Conn(IdError))?;
        data.extend_from_slice(
            format!("u={}, i=?{}", self.urgency, u8::from(self.incremental)).as_bytes(),
        );
        h::write(&Frame::Unknown(0xf0700, &data), l, c)
    }
}
#[derive(Debug)]
pub enum Event {
    Settings(h::Settings),
    Goaway(u64),
    Priority(u64, Priority),
    Message(message::Event),
    Body(Vec<u8>),
    Finished(u64),
    Aborted(u64),
    Feedback(Vec<u8>),
}
#[derive(Default)]
struct Input {
    bytes: Vec<u8>,
    kind: Option<Uni>,
    message: Option<Message>,
    blocked: bool,
    fin: bool,
    closed: bool,
}
pub struct Endpoint {
    role: Role,
    pub state: h::ConnectionState,
    l: h::Limits,
    max_streams: usize,
    bidi_limit: u64,
    inputs: BTreeMap<u64, Input>,
    critical: BTreeSet<u64>,
    priorities: BTreeMap<u64, Priority>,
    updates: BTreeSet<u64>,
    pub decoder: qpack::Decoder,
    pub encoder: qpack::Encoder,
    q: qpack::Limits,
}
impl Endpoint {
    pub fn new(
        role: Role,
        mut l: h::Limits,
        q: qpack::Limits,
        max_streams: usize,
        bidi_limit: u64,
    ) -> Self {
        l.pushes = 0;
        let mut zero = q;
        zero.capacity = 0;
        zero.blocked = 0;
        Self {
            role,
            state: h::ConnectionState::default(),
            l,
            max_streams,
            bidi_limit,
            inputs: BTreeMap::new(),
            critical: BTreeSet::new(),
            priorities: BTreeMap::new(),
            updates: BTreeSet::new(),
            decoder: qpack::Decoder::new(q),
            encoder: qpack::Encoder::new(zero),
            q,
        }
    }
    fn peer(&self) -> Role {
        if self.role == Role::Client {
            Role::Server
        } else {
            Role::Client
        }
    }
    /// First bytes to send on the local control, encoder and decoder streams.
    pub fn start(&mut self, local_ids: [u64; 3], c: Stop) -> Result<[Vec<u8>; 3]> {
        poll(c)?;
        let expected = if self.role == Role::Client { 2 } else { 3 };
        if local_ids
            .iter()
            .any(|&id| id > quic::MAX || id & 3 != expected)
            || BTreeSet::from(local_ids).len() != 3
        {
            return Err(Conn(StreamCreation));
        }
        let settings = h::Settings::from([
            (1, self.q.capacity as u64),
            (6, self.l.section_bytes as u64),
            (7, self.q.blocked as u64),
        ]);
        let frame = Frame::Settings(settings);
        let mut data = Uni::Control.write(self.l)?;
        data.extend(h::write(&frame, self.l, c)?);
        if data.len() > self.l.bytes {
            return Err(Limit);
        }
        let result = [
            data,
            Uni::Encoder.write(self.l)?,
            Uni::Decoder.write(self.l)?,
        ];
        for kind in [Uni::Control, Uni::Encoder, Uni::Decoder] {
            self.state.open(self.role, kind, self.l)?
        }
        self.state.control(self.role, &frame, self.l, c)?;
        self.critical.extend(local_ids);
        Ok(result)
    }
    pub fn goaway(&mut self, id: u64, c: Stop) -> Result<Vec<u8>> {
        let f = Frame::Goaway(id);
        let data = h::write(&f, self.l, c)?;
        self.state.control(self.role, &f, self.l, c)?;
        Ok(data)
    }
    pub fn request(&mut self, id: u64, method: Method) -> Result<()> {
        h::request_stream(id)?;
        if self.role != Role::Client || self.inputs.contains_key(&id) {
            return Err(Conn(StreamCreation));
        }
        if !self.state.may_initiate(Role::Client) {
            return Err(Stream(RequestRejected));
        }
        if self.inputs.len() >= self.max_streams || id / 4 >= self.bidi_limit {
            return Err(Limit);
        }
        let message = Message::new(
            id,
            Direction::Response {
                method,
                pushed: false,
            },
            self.l,
        )?;
        self.inputs.insert(
            id,
            Input {
                message: Some(message),
                ..Input::default()
            },
        );
        Ok(())
    }
    pub fn priority(&self, id: u64) -> Priority {
        self.priorities.get(&id).copied().unwrap_or_default()
    }
    fn control(&mut self, f: Frame<'_>, events: &mut Vec<Event>, c: Stop) -> Result<()> {
        let peer = self.peer();
        if self.state.settings(peer).is_none() && !matches!(f, Frame::Settings(_)) {
            return Err(Conn(MissingSettings));
        }
        if matches!(f, Frame::MaxPushId(_) | Frame::CancelPush(_)) {
            return Err(Conn(IdError));
        }
        self.state.control(peer, &f, self.l, c)?;
        match f {
            Frame::Settings(s) => {
                let mut q = self.q;
                let setting = |n| usize::try_from(*s.get(&n).unwrap_or(&0)).unwrap_or(usize::MAX);
                q.capacity = q.capacity.min(setting(1));
                q.blocked = q.blocked.min(setting(7));
                if s.contains_key(&6) {
                    q.section_bytes = q.section_bytes.min(setting(6))
                }
                self.encoder = qpack::Encoder::new(q);
                events.push(Event::Settings(s))
            }
            Frame::Goaway(id) => events.push(Event::Goaway(id)),
            Frame::Unknown(tag @ (0xf0700 | 0xf0701), data) => {
                if peer != Role::Client {
                    return Err(Conn(FrameUnexpected));
                }
                let (id, n) = quic::integer(data).map_err(|_| Conn(FrameError))?;
                if tag == 0xf0701 || id & 3 != 0 || id / 4 >= self.bidi_limit {
                    return Err(Conn(IdError));
                }
                if !self.priorities.contains_key(&id) && self.priorities.len() >= self.max_streams {
                    return Err(Limit);
                }
                let p = Priority::parse(&data[n..], self.l.bytes, c)?;
                self.priorities.insert(id, p);
                self.updates.insert(id);
                events.push(Event::Priority(id, p))
            }
            _ => {}
        }
        Ok(())
    }
    pub fn receive(&mut self, event: StreamEvent<'_>, c: Stop) -> Result<Vec<Event>> {
        poll(c)?;
        let (id, data, fin) = match event {
            StreamEvent::Data { id, bytes, fin } => (id, bytes, fin),
            StreamEvent::Reset { id, code } | StreamEvent::Stop { id, code } => {
                if self.critical.contains(&id) {
                    return Err(Conn(ClosedCriticalStream));
                }
                let mut out = vec![Event::Aborted(code)];
                if matches!(event, StreamEvent::Reset { .. }) {
                    if let Some(input) = self.inputs.get_mut(&id) {
                        input.closed = true;
                        input.bytes.clear();
                        if input.blocked {
                            out.push(Event::Feedback(self.decoder.cancel(id)?))
                        }
                    }
                }
                return Ok(out);
            }
        };
        if id > quic::MAX || id & 3 == 1 {
            return Err(Conn(StreamCreation));
        }
        if id & 2 != 0 && id & 1 != u64::from(self.role == Role::Client) {
            return Err(Conn(StreamCreation));
        }
        if !self.inputs.contains_key(&id) {
            if self.inputs.len() >= self.max_streams {
                return Err(Limit);
            }
            let mut input = Input::default();
            if id & 2 == 0 {
                if self.role != Role::Server {
                    return Err(Conn(StreamCreation));
                }
                if self.state.rejected(Role::Client, id)? {
                    return Err(Stream(RequestRejected));
                }
                if id / 4 >= self.bidi_limit {
                    return Err(Conn(IdError));
                }
                input.message = Some(Message::new(id, Direction::Request, self.l)?)
            }
            self.inputs.insert(id, input);
        }
        let input = self.inputs.get_mut(&id).ok_or(Conn(Internal))?;
        if input.closed || input.fin {
            return Err(Stream(RequestCancelled));
        }
        if data.len() > self.l.bytes.saturating_sub(input.bytes.len()) {
            return Err(Limit);
        }
        input.bytes.extend_from_slice(data);
        input.fin = fin;
        self.resume(id, c)
    }
    /// Resume blocked requests after encoder instructions make their fields available.
    pub fn resume(&mut self, id: u64, c: Stop) -> Result<Vec<Event>> {
        poll(c)?;
        let mut input = self.inputs.remove(&id).ok_or(Conn(IdError))?;
        let result = self.process(id, &mut input, c);
        self.inputs.insert(id, input);
        result
    }
    fn process(&mut self, id: u64, s: &mut Input, c: Stop) -> Result<Vec<Event>> {
        let mut out = vec![];
        let peer = self.peer();
        if s.closed {
            return Ok(out);
        }
        if id & 2 != 0 {
            if s.kind.is_none() {
                let (tag, n) = match quic::integer(&s.bytes) {
                    Ok(v) => v,
                    Err(_) if !s.fin => return Ok(out),
                    Err(_) => {
                        s.closed = true;
                        return Ok(out);
                    }
                };
                if tag == 1 {
                    return Err(Conn(if peer == Role::Client {
                        StreamCreation
                    } else {
                        IdError
                    }));
                }
                let (kind, _) = Uni::read(&s.bytes)?;
                self.state.open(peer, kind, self.l)?;
                if !matches!(kind, Uni::Ignore(_)) {
                    self.critical.insert(id);
                }
                s.kind = Some(kind);
                s.bytes.drain(..n);
            }
            if s.fin && self.critical.contains(&id) {
                return Err(Conn(ClosedCriticalStream));
            }
            match s.kind {
                Some(Uni::Encoder) => {
                    self.decoder.instructions(&s.bytes, c)?;
                    s.bytes.clear();
                    return Ok(out);
                }
                Some(Uni::Decoder) => {
                    self.encoder.feedback(&s.bytes, c)?;
                    s.bytes.clear();
                    return Ok(out);
                }
                Some(Uni::Ignore(_)) => {
                    s.bytes.clear();
                    s.closed = s.fin;
                    return Ok(out);
                }
                _ => {}
            }
        }
        let mut offset = 0;
        let mut count = 0;
        loop {
            poll(c)?;
            let ev = if s.blocked {
                s.message.as_mut().ok_or(Conn(Internal))?.resume(
                    &mut self.decoder,
                    &mut self.state,
                    c,
                )?
            } else {
                let Some((f, n)) = h::next(&s.bytes[offset..], s.fin, self.l, c)? else {
                    break;
                };
                if count >= self.l.frames {
                    return Err(Limit);
                }
                count += 1;
                offset += n;
                if s.kind == Some(Uni::Control) {
                    self.control(f, &mut out, c)?;
                    continue;
                }
                if matches!(f, Frame::Unknown(0xf0700 | 0xf0701, _)) {
                    return Err(Conn(FrameUnexpected));
                }
                if matches!(f, Frame::PushPromise(..)) {
                    return Err(Conn(IdError));
                }
                let ev = s.message.as_mut().ok_or(Conn(Internal))?.accept(
                    &f,
                    &mut self.decoder,
                    &mut self.state,
                    c,
                )?;
                if let Frame::Data(d) = f {
                    out.push(Event::Body(d.to_vec()));
                    continue;
                }
                ev
            };
            if let message::Event::Fields {
                kind: message::Section::Request,
                decoded,
                ..
            } = &ev
            {
                if !self.updates.contains(&id) {
                    let mut raw = vec![];
                    for f in &decoded.fields {
                        if f.name == b"priority" {
                            if !raw.is_empty() {
                                raw.push(b',')
                            }
                            raw.extend(&f.value)
                        }
                    }
                    if !raw.is_empty() {
                        if let Ok(p) = Priority::parse(&raw, self.l.section_bytes, c) {
                            self.priorities.insert(id, p);
                        }
                        poll(c)?
                    }
                }
            }
            s.blocked = ev == message::Event::Blocked;
            out.push(Event::Message(ev));
            if s.blocked {
                break;
            }
        }
        s.bytes.drain(..offset);
        if s.fin && !s.blocked {
            if let Some(msg) = &mut s.message {
                out.push(Event::Finished(msg.finish()?))
            }
            s.closed = true
        }
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn endpoint(role: Role) -> Endpoint {
        Endpoint::new(
            role,
            h::Limits {
                bytes: 1024,
                frames: 16,
                settings: 12,
                fields: 20,
                section_bytes: 900,
                content: 300,
                pushes: 0,
            },
            qpack::Limits {
                capacity: 128,
                blocked: 2,
                outstanding: 16,
                fields: 20,
                section_bytes: 900,
                wire_bytes: 1024,
                string_bytes: 512,
                instructions: 32,
            },
            20,
            16,
        )
    }
    fn data(id: u64, bytes: &[u8], fin: bool) -> StreamEvent<'_> {
        StreamEvent::Data { id, bytes, fin }
    }
    #[test]
    fn settings_goaway_and_critical_streams() {
        let (mut a, mut b) = (endpoint(Role::Client), endpoint(Role::Server));
        let ac = a.start([2, 6, 10], &|| false).unwrap();
        let bc = b.start([3, 7, 11], &|| false).unwrap();
        for i in 0..3 {
            a.receive(data(i as u64 * 4 + 3, &bc[i], false), &|| false)
                .unwrap();
            b.receive(data(i as u64 * 4 + 2, &ac[i], false), &|| false)
                .unwrap();
        }
        assert!(a.state.settings(Role::Server).is_some());
        assert_eq!(
            a.receive(StreamEvent::Stop { id: 6, code: 0 }, &|| false)
                .unwrap_err(),
            Conn(ClosedCriticalStream)
        );
        let g = b.goaway(4, &|| false).unwrap();
        a.receive(data(3, &g, false), &|| false).unwrap();
        assert_eq!(a.request(8, Method::Other), Err(Stream(RequestRejected)));
        assert_eq!(b.goaway(8, &|| false), Err(Conn(IdError)));
        let g = a.goaway(0, &|| false).unwrap();
        b.receive(data(2, &g, false), &|| false).unwrap();
        for id in [3, 7, 11] {
            assert_eq!(
                a.receive(data(id, &[], true), &|| false).unwrap_err(),
                Conn(ClosedCriticalStream)
            )
        }
    }
    #[test]
    fn fragmented_response_and_fin() {
        let mut a = endpoint(Role::Client);
        a.request(0, Method::Other).unwrap();
        assert!(a
            .receive(data(0, &[1, 3, 0], false), &|| false)
            .unwrap()
            .is_empty());
        let events = a
            .receive(data(0, &[0, 0xd9, 0, 2, 65, 66], true), &|| false)
            .unwrap();
        assert!(
            matches!(&events[..],[Event::Message(message::Event::Fields{..}),Event::Body(bytes),Event::Finished(2)]if bytes==b"AB")
        );
    }
    #[test]
    fn priority_and_push_refusal() {
        let mut s = endpoint(Role::Server);
        let p = Priority::parse(b"u=1, i, future=\"a,b\"", 100, &|| false).unwrap();
        assert_eq!(
            p,
            Priority {
                urgency: 1,
                incremental: true
            }
        );
        let mut bytes = vec![0, 4, 0];
        bytes.extend(p.frame(0, s.l, &|| false).unwrap());
        s.receive(data(2, &bytes, false), &|| false).unwrap();
        assert_eq!(s.priority(0), p);
        assert_eq!(
            s.receive(data(6, &[0], false), &|| false).unwrap_err(),
            Conn(StreamCreation)
        );
        assert_eq!(
            s.receive(data(2, &[13, 1, 1], false), &|| false)
                .unwrap_err(),
            Conn(IdError)
        );
        let mut a = endpoint(Role::Client);
        assert_eq!(
            a.receive(data(3, &[1, 0], false), &|| false).unwrap_err(),
            Conn(IdError)
        );
        assert_eq!(
            a.receive(data(7, &[0, 7, 1, 0], false), &|| false)
                .unwrap_err(),
            Conn(MissingSettings)
        );
        assert_eq!(
            Priority::parse(b"u=8, i=?0", 20, &|| false).unwrap(),
            Priority::default()
        );
        assert_eq!(Priority::parse(b"u=1", 2, &|| false), Err(Limit));
        assert_eq!(
            s.receive(data(0, &[], false), &|| true).unwrap_err(),
            Cancelled
        )
    }
}
