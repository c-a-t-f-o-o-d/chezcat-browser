use super::*;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Request,
    Response,
    Trailers,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    Head,
    Connect,
    Other,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Metadata {
    pub method: Option<Method>,
    pub status: Option<u16>,
    pub length: Option<u64>,
}
fn valid(ok: bool) -> Result<()> {
    require(ok, Stream(MessageError))
}
fn token(v: &[u8]) -> bool {
    !v.is_empty()
        && v.iter()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(b))
}
fn decimal(v: &[u8]) -> Result<u64> {
    valid(!v.is_empty())?;
    v.iter().try_fold(0u64, |n, &b| {
        valid(b.is_ascii_digit())?;
        n.checked_mul(10)
            .and_then(|x| x.checked_add(u64::from(b - b'0')))
            .ok_or(Stream(MessageError))
    })
}
fn scheme(v: &[u8]) -> bool {
    v.first().is_some_and(u8::is_ascii_alphabetic)
        && v.iter()
            .all(|x| x.is_ascii_alphanumeric() || b".+-".contains(x))
}
fn component(mut v: &[u8], path: bool) -> bool {
    while let Some((&b, rest)) = v.split_first() {
        if b == b'%' {
            if rest.len() < 2 || !rest[0].is_ascii_hexdigit() || !rest[1].is_ascii_hexdigit() {
                return false;
            }
            v = &rest[2..]
        } else {
            if !(b.is_ascii_alphanumeric()
                || b"-._~!$&'()*+,;=".contains(&b)
                || path && b"/?:@".contains(&b))
            {
                return false;
            }
            v = rest
        }
    }
    true
}
fn authority(v: &[u8], connect: bool) -> Result<()> {
    let port = if v.starts_with(b"[") {
        let n = v
            .iter()
            .position(|&b| b == b']')
            .ok_or(Stream(MessageError))?;
        let host = std::str::from_utf8(&v[1..n]).map_err(|_| Stream(MessageError))?;
        let future = host
            .strip_prefix(['v', 'V'])
            .and_then(|h| h.split_once('.'))
            .is_some_and(|(version, addr)| {
                !version.is_empty()
                    && version.bytes().all(|b| b.is_ascii_hexdigit())
                    && !addr.is_empty()
                    && addr
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:".contains(&b))
            });
        valid(future || host.parse::<std::net::Ipv6Addr>().is_ok())?;
        &v[n + 1..]
    } else {
        let n = v.iter().position(|&b| b == b':').unwrap_or(v.len());
        valid(n > 0 && component(&v[..n], false))?;
        &v[n..]
    };
    if port.is_empty() {
        return valid(!connect);
    }
    valid(port[0] == b':')?;
    let p = decimal(&port[1..])?;
    valid(p <= 65535 && (!connect || p > 0))
}
pub fn inspect(kind: Section, fields: &[Field], l: Limits, c: Cancel) -> Result<Metadata> {
    poll(c)?;
    require(fields.len() <= l.fields, Limit)?;
    let mut space = l.section_bytes;
    let mut meta = Metadata::default();
    let mut regular = false;
    let (mut method, mut protocol, mut target, mut auth, mut host) = (None, None, None, None, None);
    for field in fields {
        poll(c)?;
        let n = field.name.as_slice();
        let v = field.value.as_slice();
        space = space
            .checked_sub(32)
            .and_then(|x| x.checked_sub(n.len()))
            .and_then(|x| x.checked_sub(v.len()))
            .ok_or(Limit)?;
        valid(!matches!(v.first(), Some(b' ' | b'\t')) && !matches!(v.last(), Some(b' ' | b'\t')))?;
        valid(v.iter().all(|&b| b == 9 || b >= 32 && b != 127))?;
        if n.first() == Some(&b':') {
            valid(!regular && kind != Section::Trailers)?;
            if kind == Section::Response {
                valid(n == b":status" && meta.status.is_none() && v.len() == 3)?;
                let status = decimal(v)? as u16;
                valid((100..=599).contains(&status) && status != 101)?;
                meta.status = Some(status)
            } else {
                let slot = match n {
                    b":method" => &mut method,
                    b":scheme" => &mut protocol,
                    b":path" => &mut target,
                    b":authority" => &mut auth,
                    _ => return Err(Stream(MessageError)),
                };
                valid(slot.replace(v).is_none())?
            }
        } else {
            regular = true;
            valid(token(n) && !n.iter().any(u8::is_ascii_uppercase))?;
            match n {
                b"connection" | b"keep-alive" | b"proxy-connection" | b"transfer-encoding"
                | b"upgrade" => return Err(Stream(MessageError)),
                b"te" => valid(kind == Section::Request && v.eq_ignore_ascii_case(b"trailers"))?,
                b"host" => {
                    valid(kind != Section::Trailers && host.replace(v).is_none())?;
                    authority(v, false)?
                }
                b"content-length" => {
                    valid(kind != Section::Trailers && meta.length.is_none())?;
                    meta.length = Some(decimal(v)?)
                }
                _ => (),
            }
        }
    }
    match kind {
        Section::Request => {
            let method = method.ok_or(Stream(MessageError))?;
            valid(token(method))?;
            let connect = method == b"CONNECT";
            if let Some(a) = auth {
                authority(a, connect)?;
                valid(host.is_none_or(|h| h == a))?
            }
            if connect {
                valid(
                    auth.is_some()
                        && target.is_none()
                        && protocol.is_none()
                        && meta.length.is_none(),
                )?;
                meta.method = Some(Method::Connect)
            } else {
                let protocol = protocol.ok_or(Stream(MessageError))?;
                valid(scheme(protocol))?;
                let target = target.ok_or(Stream(MessageError))?;
                let web = protocol.eq_ignore_ascii_case(b"http")
                    || protocol.eq_ignore_ascii_case(b"https");
                if web {
                    valid(auth.is_some() || host.is_some())?
                }
                if target == b"*" {
                    valid(method == b"OPTIONS")?
                } else {
                    valid((!web || target.starts_with(b"/")) && component(target, true))?
                }
                meta.method = Some(if method == b"HEAD" {
                    Method::Head
                } else {
                    Method::Other
                })
            }
        }
        Section::Response => {
            let status = meta.status.ok_or(Stream(MessageError))?;
            if status < 200 || status == 204 {
                valid(meta.length.is_none())?
            }
            if status == 205 {
                valid(meta.length.unwrap_or(0) == 0)?
            }
        }
        Section::Trailers => (),
    }
    Ok(meta)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Request,
    Response { method: Method, pushed: bool },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Initial,
    Body,
    Empty,
    Tunnel,
    Trailers,
    Done,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    Headers,
    Promise(u64),
}
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Blocked,
    Ignored,
    Data(usize),
    Fields {
        kind: Section,
        meta: Metadata,
        decoded: qpack::Decoded,
    },
    Promise {
        push: u64,
        decoded: qpack::Decoded,
    },
}
pub struct Message {
    stream: u64,
    direction: Direction,
    phase: Phase,
    expected: Option<u64>,
    total: u64,
    frames: usize,
    pending: Option<Pending>,
    rejected_feedback: Vec<u8>,
    limits: Limits,
}
impl Message {
    pub fn new(stream: u64, direction: Direction, limits: Limits) -> Result<Self> {
        if matches!(direction, Direction::Response { pushed: true, .. }) {
            require(
                stream <= quic::MAX && stream & 3 == 3,
                Connection(StreamCreation),
            )?
        } else {
            request_stream(stream)?
        }
        Ok(Self {
            stream,
            direction,
            phase: Phase::Initial,
            expected: None,
            total: 0,
            frames: 0,
            pending: None,
            rejected_feedback: vec![],
            limits,
        })
    }
    fn section_kind(&self) -> Result<Section> {
        match self.phase {
            Phase::Initial => Ok(if self.direction == Direction::Request {
                Section::Request
            } else {
                Section::Response
            }),
            Phase::Body | Phase::Empty => Ok(Section::Trailers),
            _ => Err(Connection(FrameUnexpected)),
        }
    }
    pub fn fields(&mut self, fields: &[Field], c: Cancel) -> Result<(Section, Metadata)> {
        require(self.pending.is_none(), Connection(FrameUnexpected))?;
        let kind = self.section_kind()?;
        let m = inspect(kind, fields, self.limits, c)?;
        if kind == Section::Trailers {
            valid(self.expected.is_none_or(|n| n == self.total))?;
            self.phase = Phase::Trailers;
        } else {
            let mut phase = Phase::Body;
            if let Direction::Response { method, .. } = self.direction {
                let status = m.status.ok_or(Stream(MessageError))?;
                if status < 200 {
                    return Ok((kind, m));
                }
                if method == Method::Connect && status < 300 {
                    valid(m.length.is_none())?;
                    phase = Phase::Tunnel
                } else if method == Method::Head || matches!(status, 204 | 205 | 304) {
                    phase = Phase::Empty
                }
            } else if m.method == Some(Method::Connect) {
                phase = Phase::Tunnel
            }
            if phase == Phase::Body {
                require(m.length.is_none_or(|n| n <= self.limits.content), Limit)?;
                self.expected = m.length
            }
            self.phase = phase;
        }
        Ok((kind, m))
    }
    pub fn data(&mut self, n: usize) -> Result<()> {
        require(self.pending.is_none(), Connection(FrameUnexpected))?;
        if self.phase == Phase::Empty {
            return valid(n == 0);
        }
        require(
            matches!(self.phase, Phase::Body | Phase::Tunnel),
            Connection(FrameUnexpected),
        )?;
        let next = self.total.checked_add(n as u64).ok_or(Limit)?;
        valid(self.expected.is_none_or(|len| next <= len))?;
        require(next <= self.limits.content, Limit)?;
        self.total = next;
        Ok(())
    }
    /// Even a semantically malformed message can have a successfully decoded field section.
    pub fn take_rejected_feedback(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.rejected_feedback)
    }
    fn decoded(
        &mut self,
        what: Pending,
        d: qpack::Decoded,
        state: &mut ConnectionState,
        c: Cancel,
    ) -> Result<Event> {
        self.rejected_feedback = d.feedback.clone();
        let event = match what {
            Pending::Headers => {
                let (kind, meta) = self.fields(&d.fields, c)?;
                Ok(Event::Fields {
                    kind,
                    meta,
                    decoded: d,
                })
            }
            Pending::Promise(n) => {
                state.promise(n, &d.fields, self.limits, c)?;
                Ok(Event::Promise {
                    push: n,
                    decoded: d,
                })
            }
        };
        if event.is_ok() {
            self.rejected_feedback.clear()
        }
        event
    }
    /// Stop feeding this stream on Blocked. Resume after processing encoder-stream bytes.
    pub fn accept(
        &mut self,
        f: &Frame,
        decoder: &mut qpack::Decoder,
        state: &mut ConnectionState,
        c: Cancel,
    ) -> Result<Event> {
        poll(c)?;
        require(
            self.pending.is_none() && self.phase != Phase::Done,
            Connection(FrameUnexpected),
        )?;
        require(self.frames < self.limits.frames, Limit)?;
        let (what, bytes) = match *f {
            Frame::Unknown(tag, data) => {
                require(data.len() <= self.limits.bytes, Limit)?;
                unknown(tag)?;
                self.frames += 1;
                return Ok(Event::Ignored);
            }
            Frame::Data(b) => {
                require(b.len() <= self.limits.bytes, Limit)?;
                self.data(b.len())?;
                self.frames += 1;
                return Ok(Event::Data(b.len()));
            }
            Frame::Headers(b) => {
                self.section_kind()?;
                (Pending::Headers, b)
            }
            Frame::PushPromise(n, b) => {
                require(
                    matches!(self.direction, Direction::Response { pushed: false, .. })
                        && self.phase != Phase::Tunnel,
                    Connection(FrameUnexpected),
                )?;
                state.push_allowed(n)?;
                (Pending::Promise(n), b)
            }
            _ => return Err(Connection(FrameUnexpected)),
        };
        require(bytes.len() <= self.limits.bytes, Limit)?;
        let d = decoder.section(self.stream, bytes, c)?;
        self.frames += 1;
        if let Some(d) = d {
            self.decoded(what, d, state, c)
        } else {
            self.pending = Some(what);
            Ok(Event::Blocked)
        }
    }
    pub fn resume(
        &mut self,
        decoder: &mut qpack::Decoder,
        state: &mut ConnectionState,
        c: Cancel,
    ) -> Result<Event> {
        let what = self.pending.ok_or(Connection(FrameUnexpected))?;
        let Some(d) = decoder.take(self.stream, c)? else {
            return Ok(Event::Blocked);
        };
        self.pending = None;
        self.decoded(what, d, state, c)
    }
    pub fn finish(&mut self) -> Result<u64> {
        require(
            self.pending.is_none() && self.phase != Phase::Done,
            Connection(FrameUnexpected),
        )?;
        if self.phase == Phase::Initial {
            return Err(Stream(if self.direction == Direction::Request {
                RequestIncomplete
            } else {
                MessageError
            }));
        }
        valid(self.expected.is_none_or(|n| n == self.total))?;
        self.phase = Phase::Done;
        Ok(self.total)
    }
}

#[derive(Clone, Copy)]
pub struct Encoding {
    pub stream: u64,
    pub base: u64,
    pub huffman: bool,
}
impl Encoding {
    /// Stage dynamic references until the complete HEADERS frame fits the output budget.
    pub fn headers(
        self,
        kind: Section,
        fields: &[Field],
        encoder: &mut qpack::Encoder,
        l: Limits,
        c: Cancel,
    ) -> Result<Vec<u8>> {
        inspect(kind, fields, l, c)?;
        if self.stream & 3 == 3 && kind != Section::Request {
            require(self.stream <= quic::MAX, Connection(StreamCreation))?
        } else {
            request_stream(self.stream)?
        }
        let mut next = encoder.clone();
        let block = next.section(self.stream, self.base, fields, self.huffman, c)?;
        let bytes = write(&Frame::Headers(&block), l, c)?;
        *encoder = next;
        Ok(bytes)
    }
}
