//! Borrowed session descriptions with validated fields and original line endings.
#![allow(dead_code)]
use std::collections::BTreeSet as Set;
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Syntax,
    Order,
    Range,
    Duplicate,
    Missing,
    Attribute,
    Limit,
    Cancelled,
}
type Result<T> = std::result::Result<T, Error>;
pub struct Limits<'a> {
    pub bytes: usize,
    pub lines: usize,
    pub media: usize,
    pub work: usize,
    pub cancel: &'a dyn Fn() -> bool,
}
impl Limits<'_> {
    fn step(&mut self) -> Result<()> {
        if (self.cancel)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(1).ok_or(Error::Limit)?;
        Ok(())
    }
}
#[derive(Debug)]
pub struct Candidate<'a> {
    pub foundation: &'a str,
    pub component: u16,
    pub transport: &'a str,
    pub priority: u32,
    pub address: &'a str,
    pub port: u16,
    pub kind: &'a str,
    pub related: Option<&'a str>,
    pub related_port: Option<u16>,
    pub extensions: Vec<(&'a str, &'a str)>,
}
#[derive(Debug)]
pub struct Simulcast<'a> {
    pub direction: &'a str,
    pub streams: Vec<Vec<(bool, &'a str)>>,
}
#[derive(Debug)]
pub enum Attribute<'a> {
    Candidate(Candidate<'a>),
    Fingerprint(&'a str, Vec<u8>),
    Setup(&'a str),
    Mid(&'a str),
    Group(&'a str, Vec<&'a str>),
    Direction(&'a str),
    RtpMap(u8, &'a str, u32, Option<&'a str>),
    Format(&'a str, &'a str),
    Feedback(Option<u8>, &'a str),
    Extension(u16, Option<&'a str>, &'a str, Option<&'a str>),
    Ssrc(u32, &'a str, Option<&'a str>),
    SsrcGroup(&'a str, Vec<u32>),
    Rid(&'a str, &'a str, Option<&'a str>),
    Simulcast(Vec<Simulcast<'a>>),
    SctpPort(u16),
    MaxMessageSize(u64),
    Flag(&'a str),
    Ice(&'a str, &'a str),
    Other(&'a str, Option<&'a str>),
}
#[derive(Debug)]
pub struct Media<'a> {
    pub kind: &'a str,
    pub port: u16,
    pub count: Option<u16>,
    pub protocol: &'a str,
    pub formats: Vec<&'a str>,
}
#[derive(Debug)]
pub enum Field<'a> {
    Version,
    Origin([&'a str; 6]),
    Name(&'a str),
    Information(&'a str),
    Uri(&'a str),
    Email(&'a str),
    Phone(&'a str),
    Connection([&'a str; 3]),
    Bandwidth(&'a str, u64),
    Time(u64, u64),
    Repeat(Vec<u64>),
    Zones(Vec<(u64, i64)>),
    Key(&'a str),
    Attribute(Attribute<'a>),
    Media(Media<'a>),
}
#[derive(Debug)]
pub struct Line<'a> {
    pub field: Field<'a>,
    pub raw: &'a str,
    pub ending: &'a str,
}
#[derive(Debug, Default)]
pub struct Session<'a> {
    pub session: Vec<Line<'a>>,
    pub media: Vec<Vec<Line<'a>>>,
}
fn token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|x| matches!(x,33|35..=39|42..=43|45..=46|48..=57|65..=90|94..=126))
}
fn check(v: bool) -> Result<()> {
    if v {
        Ok(())
    } else {
        Err(Error::Syntax)
    }
}
fn num<T: std::str::FromStr>(s: &str) -> Result<T> {
    check(!s.is_empty() && s.bytes().all(|x| x.is_ascii_digit()))?;
    s.parse().map_err(|_| Error::Range)
}
fn payload(s: &str) -> Result<u8> {
    let n = num(s)?;
    if n > 127 {
        Err(Error::Range)
    } else {
        Ok(n)
    }
}
fn words(s: &str) -> Result<Vec<&str>> {
    let v: Vec<_> = s.split(' ').collect();
    check(v.iter().all(|x| !x.is_empty() && !x.contains('\t')))?;
    Ok(v)
}
fn split(s: &str, c: char) -> Result<(&str, &str)> {
    s.split_once(c)
        .filter(|(a, b)| !a.is_empty() && !b.is_empty())
        .ok_or(Error::Syntax)
}
fn typed(s: &str) -> Result<u64> {
    let (n, k) = match s.as_bytes().last() {
        Some(b'd') => (&s[..s.len() - 1], 86400),
        Some(b'h') => (&s[..s.len() - 1], 3600),
        Some(b'm') => (&s[..s.len() - 1], 60),
        Some(b's') => (&s[..s.len() - 1], 1),
        _ => (s, 1),
    };
    num::<u64>(n)?.checked_mul(k).ok_or(Error::Range)
}
fn address(s: &str) -> bool {
    s.parse::<std::net::IpAddr>().is_ok()
        || s.len() <= 254
            && s.bytes().any(|x| x.is_ascii_alphabetic())
            && s.trim_end_matches('.').split('.').all(|p| {
                !p.is_empty()
                    && p.len() <= 63
                    && !p.starts_with('-')
                    && !p.ends_with('-')
                    && p.bytes().all(|x| x.is_ascii_alphanumeric() || x == b'-')
            })
}
fn ice(s: &str) -> bool {
    s.bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/'))
}
fn candidate<'a>(v: &'a str, b: &mut Limits) -> Result<Candidate<'a>> {
    let a = words(v)?;
    check(
        a.len() >= 8
            && a.len() % 2 == 0
            && ice(a[0])
            && a[0].len() <= 32
            && a[1].len() <= 3
            && token(a[2])
            && a[3].len() <= 10
            && address(a[4])
            && a[6].eq_ignore_ascii_case("typ")
            && token(a[7]),
    )?;
    let mut c = Candidate {
        foundation: a[0],
        component: num(a[1])?,
        transport: a[2],
        priority: num(a[3])?,
        address: a[4],
        port: num(a[5])?,
        kind: a[7],
        related: None,
        related_port: None,
        extensions: vec![],
    };
    check(
        (1..=256).contains(&c.component) && (1..=0x7fffffff).contains(&c.priority) && c.port > 0,
    )?;
    for pair in a[8..].chunks_exact(2) {
        b.step()?;
        let (k, x) = (pair[0], pair[1]);
        check(token(k))?;
        match k {
            "raddr" => check(address(x) && c.related.replace(x).is_none())?,
            "rport" => check(c.related_port.replace(num(x)?).is_none())?,
            _ => c.extensions.push((k, x)),
        }
    }
    Ok(c)
}
fn rid(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|x| x.is_ascii_alphanumeric() || matches!(x, b'_' | b'-'))
}
fn direction(s: &str) -> bool {
    matches!(s, "sendrecv" | "inactive" | "sendonly" | "recvonly")
}
fn attribute<'a>(s: &'a str, b: &mut Limits) -> Result<Attribute<'a>> {
    use Attribute::*;
    let (k, value) = s.split_once(':').map_or((s, None), |(k, v)| (k, Some(v)));
    check(token(k) && value != Some(""))?;
    let Some(v) = value else {
        return Ok(match k {
            x if direction(x) => Direction(x),
            "rtcp-mux" | "rtcp-mux-only" | "rtcp-rsize" | "bundle-only" | "ice-lite"
            | "end-of-candidates" | "extmap-allow-mixed" => Flag(k),
            "candidate" | "fingerprint" | "setup" | "mid" | "group" | "rtpmap" | "fmtp"
            | "rtcp-fb" | "extmap" | "ssrc" | "rid" | "simulcast" | "sctp-port"
            | "max-message-size" | "ice-ufrag" | "ice-pwd" => return Err(Error::Attribute),
            _ => Other(k, None),
        });
    };
    Ok(match k {
        "candidate" => Candidate(candidate(v, b)?),
        "fingerprint" => {
            let (alg, hex) = split(v, ' ')?;
            check(token(alg))?;
            let mut bytes = vec![];
            for p in hex.split(':') {
                b.step()?;
                check(p.len() == 2 && p.bytes().all(|x| x.is_ascii_hexdigit()))?;
                bytes.push(u8::from_str_radix(p, 16).map_err(|_| Error::Syntax)?)
            }
            let n = match alg.to_ascii_lowercase().as_str() {
                "sha-256" => 32,
                "sha-384" => 48,
                "sha-512" => 64,
                "sha-224" => 28,
                "sha-1" => 20,
                _ => bytes.len(),
            };
            check(n == bytes.len())?;
            Fingerprint(alg, bytes)
        }
        "setup" => {
            check(matches!(v, "active" | "passive" | "actpass" | "holdconn"))?;
            Setup(v)
        }
        "mid" => {
            check(token(v))?;
            Mid(v)
        }
        "group" => {
            let mut a = words(v)?;
            check(a.iter().all(|x| token(x)))?;
            Group(a.remove(0), a)
        }
        "rtpmap" => {
            let (p, x) = split(v, ' ')?;
            let a: Vec<_> = x.split('/').collect();
            check((2..=3).contains(&a.len()) && a.iter().all(|x| token(x)))?;
            let hz = num(a[1])?;
            check(hz > 0)?;
            RtpMap(payload(p)?, a[0], hz, a.get(2).copied())
        }
        "fmtp" => {
            let (p, x) = split(v, ' ')?;
            check(token(p))?;
            Format(p, x)
        }
        "rtcp-fb" => {
            let (p, x) = split(v, ' ')?;
            Feedback(if p == "*" { None } else { Some(payload(p)?) }, x)
        }
        "extmap" => {
            let (h, x) = split(v, ' ')?;
            let (n, dir) = h.split_once('/').map_or((h, None), |(n, v)| (n, Some(v)));
            let (uri, params) = x.split_once(' ').map_or((x, None), |(u, v)| (u, Some(v)));
            let id = num(n)?;
            check(id > 0 && n.len() <= 5 && dir.is_none_or(direction) && uri.contains(':'))?;
            Extension(id, dir, uri, params)
        }
        "ssrc" => {
            let (i, x) = split(v, ' ')?;
            let (n, y) = x.split_once(':').map_or((x, None), |(n, v)| (n, Some(v)));
            check(token(n))?;
            Ssrc(num(i)?, n, y)
        }
        "ssrc-group" => {
            let (n, x) = split(v, ' ')?;
            check(token(n))?;
            SsrcGroup(n, words(x)?.into_iter().map(num).collect::<Result<_>>()?)
        }
        "rid" => {
            let (id, x) = split(v, ' ')?;
            let (dir, params) = x.split_once(' ').map_or((x, None), |(d, p)| (d, Some(p)));
            check(rid(id) && matches!(dir, "send" | "recv") && params != Some(""))?;
            Rid(id, dir, params)
        }
        "simulcast" => {
            let a = words(v)?;
            check(matches!(a.len(), 2 | 4) && (a.len() == 2 || a[0] != a[2]))?;
            let mut out = vec![];
            for pair in a.chunks_exact(2) {
                check(matches!(pair[0], "send" | "recv"))?;
                let mut streams = vec![];
                for stream in pair[1].split(';') {
                    let mut variants = vec![];
                    for x in stream.split(',') {
                        b.step()?;
                        let id = x.strip_prefix('~').unwrap_or(x);
                        check(rid(id))?;
                        variants.push((x != id, id))
                    }
                    streams.push(variants)
                }
                out.push(crate::sdp::Simulcast {
                    direction: pair[0],
                    streams,
                })
            }
            Simulcast(out)
        }
        "ice-ufrag" | "ice-pwd" => {
            check(ice(v) && ((if k == "ice-ufrag" { 4 } else { 22 })..=256).contains(&v.len()))?;
            Ice(k, v)
        }
        "sctp-port" => {
            check(v == "0" || !v.starts_with('0'))?;
            SctpPort(num(v)?)
        }
        "max-message-size" => {
            check(v == "0" || !v.starts_with('0'))?;
            MaxMessageSize(num(v)?)
        }
        "rtcp-mux" | "rtcp-mux-only" | "rtcp-rsize" | "bundle-only" | "ice-lite"
        | "end-of-candidates" | "extmap-allow-mixed" => return Err(Error::Attribute),
        x if direction(x) => return Err(Error::Attribute),
        _ => Other(k, Some(v)),
    })
}
fn field<'a>(k: u8, s: &'a str, b: &mut Limits) -> Result<Field<'a>> {
    use Field::*;
    Ok(match k {
        b'v' => {
            check(s == "0")?;
            Version
        }
        b'o' => {
            let a: [&str; 6] = words(s)?.try_into().map_err(|_| Error::Syntax)?;
            check(
                a[1].bytes().chain(a[2].bytes()).all(|x| x.is_ascii_digit())
                    && token(a[3])
                    && token(a[4])
                    && address(a[5]),
            )?;
            Origin(a)
        }
        b's' => Name(s),
        b'i' => Information(s),
        b'u' => {
            check(!s.contains(' '))?;
            Uri(s)
        }
        b'e' => Email(s),
        b'p' => Phone(s),
        b'c' => {
            let a: [&str; 3] = words(s)?.try_into().map_err(|_| Error::Syntax)?;
            let mut parts = a[2].split('/');
            check(token(a[0]) && token(a[1]) && parts.next().is_some_and(address))?;
            if a[1] == "IP4" {
                if let Some(x) = parts.next() {
                    num::<u8>(x)?;
                }
            }
            if let Some(x) = parts.next() {
                check(num::<u32>(x)? > 0)?
            }
            check(parts.next().is_none())?;
            Connection(a)
        }
        b'b' => {
            let (n, v) = split(s, ':')?;
            check(token(n))?;
            Bandwidth(n, num(v)?)
        }
        b't' => {
            let (x, y) = split(s, ' ')?;
            check(
                [x, y]
                    .iter()
                    .all(|&v| v == "0" || v.len() >= 10 && !v.starts_with('0')),
            )?;
            Time(num(x)?, num(y)?)
        }
        b'r' => {
            let a = words(s)?;
            check(a.len() >= 3 && !a[0].starts_with('0'))?;
            Repeat(a.into_iter().map(typed).collect::<Result<_>>()?)
        }
        b'z' => {
            let a = words(s)?;
            check(a.len() % 2 == 0)?;
            let mut z = vec![];
            for pair in a.chunks_exact(2) {
                b.step()?;
                let n = pair[1];
                let v = i64::try_from(typed(n.strip_prefix('-').unwrap_or(n))?)
                    .map_err(|_| Error::Range)?;
                z.push((num(pair[0])?, if n.starts_with('-') { -v } else { v }))
            }
            Zones(z)
        }
        b'k' => {
            if s != "prompt" {
                let (n, _) = split(s, ':')?;
                check(matches!(n, "clear" | "base64" | "uri"))?
            }
            Key(s)
        }
        b'a' => Attribute(attribute(s, b)?),
        b'm' => {
            let a = words(s)?;
            check(
                a.len() >= 4
                    && token(a[0])
                    && a[2].split('/').all(token)
                    && a[3..].iter().all(|x| token(x)),
            )?;
            let mut port = a[1].split('/');
            let p = num(port.next().ok_or(Error::Syntax)?)?;
            let count = port.next().map(num).transpose()?;
            check(count != Some(0) && port.next().is_none())?;
            Media(crate::sdp::Media {
                kind: a[0],
                port: p,
                count,
                protocol: a[2],
                formats: a[3..].to_vec(),
            })
        }
        _ => return Err(Error::Syntax),
    })
}
pub fn parse<'a>(s: &'a str, b: &mut Limits) -> Result<Session<'a>> {
    if s.len() > b.bytes {
        return Err(Error::Limit);
    }
    b.step()?;
    for x in s.bytes() {
        b.step()?;
        check(x != 0)?
    }
    let mut out = Session::default();
    let mut last = None;
    let mut session_keys = Set::new();
    for (j, row) in s.split_inclusive('\n').enumerate() {
        b.step()?;
        if j >= b.lines {
            return Err(Error::Limit);
        }
        let (raw, ending) = if let Some(x) = row.strip_suffix("\r\n") {
            (x, "\r\n")
        } else if let Some(x) = row.strip_suffix('\n') {
            (x, "\n")
        } else {
            (row, "")
        };
        check(raw.len() >= 3 && !raw.contains('\r') && raw.as_bytes()[1] == b'=')?;
        let k = raw.as_bytes()[0];
        if k == b'm' {
            if out.media.len() >= b.media {
                return Err(Error::Limit);
            }
            out.media.push(vec![]);
            last = None
        }
        let media = !out.media.is_empty();
        let order = if media {
            &b"micbka"[..]
        } else {
            &b"vosiuepcbtrzka"[..]
        };
        let rank = order.iter().position(|&x| x == k).ok_or(Error::Order)?;
        if let Some((prev, n)) = last {
            if rank < n && !(k == b't' && matches!(prev, b'z' | b'r'))
                || k == b'r' && !matches!(prev, b't' | b'r')
                || k == b'z' && prev != b'r'
            {
                return Err(Error::Order);
            }
            if rank == n && !(b"epbtra".contains(&k) || media && k == b'c') {
                return Err(Error::Duplicate);
            }
        }
        last = Some((k, rank));
        let line = Line {
            field: field(k, &raw[2..], b)?,
            raw,
            ending,
        };
        if let Some(m) = out.media.last_mut() {
            m.push(line)
        } else {
            session_keys.insert(k);
            out.session.push(line)
        }
    }
    if !b"vost".iter().all(|k| session_keys.contains(k)) {
        return Err(Error::Missing);
    }
    out.validate(false, b)?;
    Ok(out)
}
impl Session<'_> {
    pub fn write(&self, b: &mut Limits) -> Result<String> {
        write(
            self.session
                .iter()
                .chain(self.media.iter().flatten())
                .map(|l| (l.raw, l.ending)),
            b,
        )
    }
    pub fn validate(&self, browser: bool, b: &mut Limits) -> Result<()> {
        use Attribute::*;
        let mut mids = Set::new();
        let mut groups = Set::new();
        let mut connected = false;
        let mut session_direction = false;
        for l in &self.session {
            b.step()?;
            match &l.field {
                Field::Connection(_) => connected = true,
                Field::Attribute(Group("BUNDLE", ids)) => {
                    for id in ids {
                        b.step()?;
                        if !groups.insert(*id) {
                            return Err(Error::Duplicate);
                        }
                    }
                }
                Field::Attribute(Direction(_)) => {
                    if session_direction {
                        return Err(Error::Duplicate);
                    }
                    session_direction = true
                }
                Field::Attribute(Mid(_) | Candidate(_) | Rid(..) | Simulcast(_) | RtpMap(..)) => {
                    return Err(Error::Attribute)
                }
                _ => {}
            }
        }
        for lines in &self.media {
            b.step()?;
            let Some(Field::Media(m)) = lines.first().map(|l| &l.field) else {
                return Err(Error::Order);
            };
            let mut connection = connected;
            let mut mid = None;
            let mut singleton = Set::new();
            let mut ids = Set::new();
            let mut payloads = Set::new();
            let mut extensions = Set::new();
            let mut sim = None;
            let rtp = m.protocol.split('/').any(|v| v == "RTP");
            let mut fmt = Set::new();
            for &v in &m.formats {
                b.step()?;
                if rtp {
                    fmt.insert(payload(v)?);
                }
            }
            for l in lines {
                b.step()?;
                if matches!(l.field, Field::Connection(_)) {
                    connection = true
                }
                let Field::Attribute(attr) = &l.field else {
                    continue;
                };
                let key = match attr {
                    Mid(id) => {
                        if !mids.insert(*id) {
                            return Err(Error::Duplicate);
                        }
                        mid = Some(*id);
                        "mid"
                    }
                    Direction(_) => "direction",
                    Setup(_) => "setup",
                    Flag(k) => k,
                    Ice(k, _) => k,
                    SctpPort(_) => "sctp-port",
                    MaxMessageSize(_) => "max-message-size",
                    RtpMap(pt, ..) => {
                        check(fmt.contains(pt))?;
                        if !payloads.insert(*pt) {
                            return Err(Error::Duplicate);
                        }
                        continue;
                    }
                    Format(pt, _) if rtp => {
                        check(fmt.contains(&payload(pt)?))?;
                        continue;
                    }
                    Feedback(Some(pt), _) => {
                        check(fmt.contains(pt))?;
                        continue;
                    }
                    Extension(id, ..) => {
                        if !extensions.insert(*id) {
                            return Err(Error::Duplicate);
                        }
                        continue;
                    }
                    Rid(id, dir, _) => {
                        if !ids.insert((*dir, *id)) {
                            return Err(Error::Duplicate);
                        }
                        continue;
                    }
                    Simulcast(v) => {
                        sim = Some(v);
                        "simulcast"
                    }
                    Group(..) => return Err(Error::Attribute),
                    _ => continue,
                };
                if !singleton.insert(key) {
                    return Err(Error::Duplicate);
                }
            }
            if !connection || browser && mid.is_none() {
                return Err(Error::Missing);
            }
            if singleton.contains("bundle-only")
                && (m.port != 0 || !mid.is_some_and(|x| groups.contains(x)))
            {
                return Err(Error::Attribute);
            }
            if singleton.contains("rtcp-mux-only") && !singleton.contains("rtcp-mux") {
                return Err(Error::Missing);
            }
            if browser
                && rtp
                && m.port != 0
                && fmt.iter().any(|pt| *pt >= 96 && !payloads.contains(pt))
            {
                return Err(Error::Missing);
            }
            if m.protocol.ends_with("/DTLS/SCTP")
                && (!singleton.contains("sctp-port") || m.formats.len() != 1)
            {
                return Err(Error::Missing);
            }
            if let Some(v) = sim {
                for a in v {
                    for &(_, id) in a.streams.iter().flatten() {
                        b.step()?;
                        if !ids.contains(&(a.direction, id)) {
                            return Err(Error::Missing);
                        }
                    }
                }
            }
        }
        if !groups.is_subset(&mids) {
            return Err(Error::Missing);
        }
        Ok(())
    }
}
pub fn write<'a>(
    lines: impl IntoIterator<Item = (&'a str, &'a str)>,
    b: &mut Limits,
) -> Result<String> {
    let mut s = String::new();
    let mut ended = true;
    for (i, (line, eol)) in lines.into_iter().enumerate() {
        b.step()?;
        if i >= b.lines
            || line
                .len()
                .checked_add(eol.len())
                .and_then(|n| s.len().checked_add(n))
                .is_none_or(|n| n > b.bytes)
        {
            return Err(Error::Limit);
        }
        check(
            ended
                && matches!(eol, "\n" | "\r\n" | "")
                && line.as_bytes().get(1) == Some(&b'=')
                && !line.contains(['\n', '\r', '\0']),
        )?;
        s += line;
        s += eol;
        ended = !eol.is_empty()
    }
    Ok(s)
}
fn suffix(s: Option<&str>, sep: char) -> String {
    s.map_or_else(String::new, |v| format!("{sep}{v}"))
}
impl Attribute<'_> {
    fn text(&self, b: &mut Limits) -> Result<String> {
        use Attribute::*;
        Ok(match self {
            Candidate(c) => {
                let mut v = format!(
                    "candidate:{} {} {} {} {} {} typ {}",
                    c.foundation, c.component, c.transport, c.priority, c.address, c.port, c.kind
                );
                if let Some(x) = c.related {
                    v += &format!(" raddr {x}")
                }
                if let Some(x) = c.related_port {
                    v += &format!(" rport {x}")
                }
                for (k, x) in &c.extensions {
                    b.step()?;
                    v += &format!(" {k} {x}")
                }
                v
            }
            Fingerprint(alg, v) => format!(
                "fingerprint:{alg} {}",
                v.iter()
                    .map(|x| format!("{x:02X}"))
                    .collect::<Vec<_>>()
                    .join(":")
            ),
            Setup(v) => format!("setup:{v}"),
            Mid(v) => format!("mid:{v}"),
            Group(g, v) => {
                let mut x = format!("group:{g}");
                for id in v {
                    b.step()?;
                    x.push(' ');
                    x += id
                }
                x
            }
            Direction(v) | Flag(v) => v.to_string(),
            RtpMap(n, c, r, p) => format!("rtpmap:{n} {c}/{r}{}", suffix(*p, '/')),
            Format(n, x) => format!("fmtp:{n} {x}"),
            Feedback(n, x) => format!("rtcp-fb:{} {x}", n.map_or("*".into(), |x| x.to_string())),
            Extension(n, d, u, p) => {
                format!("extmap:{n}{} {u}{}", suffix(*d, '/'), suffix(*p, ' '))
            }
            Ssrc(id, k, v) => format!("ssrc:{id} {k}{}", suffix(*v, ':')),
            SsrcGroup(k, v) => format!(
                "ssrc-group:{k} {}",
                v.iter().map(u32::to_string).collect::<Vec<_>>().join(" ")
            ),
            Rid(id, d, p) => format!("rid:{id} {d}{}", suffix(*p, ' ')),
            Simulcast(v) => {
                let mut x = String::from("simulcast:");
                for (i, a) in v.iter().enumerate() {
                    b.step()?;
                    if i > 0 {
                        x.push(' ')
                    }
                    x += a.direction;
                    x.push(' ');
                    for (j, stream) in a.streams.iter().enumerate() {
                        b.step()?;
                        if j > 0 {
                            x.push(';')
                        }
                        for (k, (paused, id)) in stream.iter().enumerate() {
                            b.step()?;
                            if k > 0 {
                                x.push(',')
                            }
                            if *paused {
                                x.push('~')
                            }
                            x += id
                        }
                    }
                }
                x
            }
            SctpPort(n) => format!("sctp-port:{n}"),
            MaxMessageSize(n) => format!("max-message-size:{n}"),
            Ice(k, v) => format!("{k}:{v}"),
            Other(k, v) => format!("{k}{}", suffix(*v, ':')),
        })
    }
}
impl Field<'_> {
    pub fn canonical(&self, b: &mut Limits) -> Result<String> {
        b.step()?;
        use Field::*;
        let s = match self {
            Version => "v=0".to_string(),
            Origin(a) => format!("o={}", a.join(" ")),
            Name(x) => format!("s={x}"),
            Information(x) => format!("i={x}"),
            Uri(x) => format!("u={x}"),
            Email(x) => format!("e={x}"),
            Phone(x) => format!("p={x}"),
            Connection(a) => format!("c={}", a.join(" ")),
            Bandwidth(k, v) => format!("b={k}:{v}"),
            Time(a, z) => format!("t={a} {z}"),
            Repeat(a) => format!(
                "r={}",
                a.iter().map(u64::to_string).collect::<Vec<_>>().join(" ")
            ),
            Zones(a) => format!(
                "z={}",
                a.iter()
                    .map(|(t, x)| format!("{t} {x}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            Key(x) => format!("k={x}"),
            Attribute(a) => format!("a={}", a.text(b)?),
            Media(m) => format!(
                "m={} {}{} {} {}",
                m.kind,
                m.port,
                m.count.map_or_else(String::new, |n| format!("/{n}")),
                m.protocol,
                m.formats.join(" ")
            ),
        };
        if s.len() > b.bytes {
            return Err(Error::Limit);
        }
        check(!s.contains(['\0', '\n', '\r']))?;
        field(s.as_bytes()[0], &s[2..], b)?;
        Ok(s)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn limits() -> Limits<'static> {
        Limits {
            bytes: 10000,
            lines: 100,
            media: 6,
            work: 100000,
            cancel: &|| false,
        }
    }
    const HEAD: &str = "v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nc=IN IP4 0.0.0.0\r\nt=0 0\r\n";
    fn roundtrip(s: &str, browser: bool) {
        let b = &mut limits();
        let d = parse(s, b).unwrap();
        d.validate(browser, b).unwrap();
        assert_eq!(d.write(b).unwrap(), s);
        let mut text = String::new();
        for line in d.session.iter().chain(d.media.iter().flatten()) {
            text += &line.field.canonical(b).unwrap();
            text += "\r\n"
        }
        parse(&text, b).unwrap().validate(browser, b).unwrap()
    }
    #[test]
    fn session_example() {
        roundtrip("v=0\no=jdoe 3724394400 3724394405 IN IP4 198.51.100.1\ns=Call to John Smith\ni=SDP Offer #1\nu=http://www.jdoe.example.com/home.html\ne=Jane Doe <jane@jdoe.example.com>\np=+1 617 555-6011\nc=IN IP4 198.51.100.1\nt=0 0\nm=audio 49170 RTP/AVP 0\nm=audio 49180 RTP/AVP 0\nm=video 51372 RTP/AVP 99\nc=IN IP6 2001:db8::2\na=rtpmap:99 h263-1998/90000\n",false)
    }
    #[test]
    fn browser_and_simulcast() {
        let fp = ["AB"; 32].join(":");
        roundtrip(
            &format!(
                "{HEAD}a=group:BUNDLE a d
m=video 9 UDP/TLS/RTP/SAVPF 96
a=mid:a
a=sendrecv
a=rtcp-mux
a=rtcp-mux-only
a=rtpmap:96 VP9/90000
a=fmtp:96 profile-id=0
a=rtcp-fb:* nack pli
a=extmap:2/sendonly urn:ietf:params:rtp-hdrext:sdes:mid
a=ssrc:42 cname:test
a=ssrc-group:FID 42 43
a=rid:f send pt=96
a=rid:h send
a=simulcast:send f;~h
a=setup:actpass
a=fingerprint:sha-256 {fp}
a=candidate:a+ 1 UDP 123 192.0.2.1 1234 typ srflx raddr 0.0.0.0 rport 0 generation 0
m=application 0 UDP/DTLS/SCTP webrtc-datachannel
a=mid:d
a=bundle-only
a=sctp-port:5000
a=max-message-size:65536"
            ),
            true,
        )
    }
    #[test]
    fn timing_key_and_extensions() {
        roundtrip(&format!("{}r=7d 1h 0 25h\nz=2882844526 -1h 2898848070 0\nk=prompt\na=x-example:opaque value\nm=audio 9000/2 RTP/AVP 0\ni=Audio\nb=AS:64\n",HEAD),false)
    }
    #[test]
    fn malformed_and_missing() {
        for tail in [
            "v=0",
            "a=group:BUNDLE absent",
            "a=setup:neither",
            "m=audio 9 RTP/AVP 0\na=mid:a\na=mid:b",
            "m=video 9 RTP/AVP 96\na=simulcast:send h",
            "m=audio 70000 RTP/AVP 0",
            "a=fingerprint:sha-256 01",
            "m=audio 9 RTP/AVP 0\na=candidate:a 0 UDP 1 127.0.0.1 42 typ host",
            "a=inactive\na=sendrecv",
            "a=a\0",
        ] {
            assert!(
                parse(&format!("{HEAD}{tail}"), &mut limits()).is_err(),
                "{tail}"
            )
        }
        assert!(parse("v=0", &mut limits()).is_err());
        assert!(write([("s=a\nk=b", "\n")], &mut limits()).is_err())
    }
    #[test]
    fn bounds() {
        assert_eq!(
            parse(
                HEAD,
                &mut Limits {
                    lines: 3,
                    ..limits()
                }
            )
            .unwrap_err(),
            Error::Limit
        );
        assert_eq!(
            parse(
                HEAD,
                &mut Limits {
                    cancel: &|| true,
                    ..limits()
                }
            )
            .unwrap_err(),
            Error::Cancelled
        )
    }
}
