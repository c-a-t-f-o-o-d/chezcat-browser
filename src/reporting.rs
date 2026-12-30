//! In-memory Reporting API and Network Error Logging. Times are milliseconds.
#![allow(dead_code)]
use std::collections::BTreeMap as Map;
#[path = "reporting_fields.rs"]
mod fields;
use fields::Id;
pub const MEDIA_TYPE: &str = "application/reports+json";
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Syntax,
    Type,
    Range,
    Duplicate,
    Url,
    Limit,
    Cancelled,
    State,
}
type Result<T> = std::result::Result<T, Error>;
pub struct Limits<'a> {
    pub work: usize,
    pub bytes: usize,
    pub items: usize,
    pub depth: usize,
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
    fn size(&self, n: usize) -> Result<()> {
        if n > self.bytes {
            Err(Error::Limit)
        } else {
            Ok(())
        }
    }
    fn input(&mut self, s: &str) -> Result<()> {
        self.step()?;
        self.size(s.len())?;
        for x in s.bytes() {
            self.step()?;
            if matches!(x, 0 | 10 | 13) {
                return Err(Error::Syntax);
            }
        }
        Ok(())
    }
}
fn expires(now: u64, seconds: u64) -> Result<u64> {
    seconds
        .checked_mul(1000)
        .and_then(|x| x.checked_add(now))
        .ok_or(Error::Range)
}
fn random(v: f64) -> Result<()> {
    if (0.0..1.0).contains(&v) {
        Ok(())
    } else {
        Err(Error::Range)
    }
}
fn required(m: &Map<String, Id>, key: &str) -> Result<Id> {
    m.get(key).copied().ok_or(Error::Type)
}
fn quote(s: &str, b: &mut Limits) -> Result<String> {
    let mut out = String::from("\"");
    for c in s.chars() {
        b.step()?;
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            '\t' => out += "\\t",
            '\0'..='\x1f' => out += &format!("\\u{:04x}", c as u32),
            _ => out.push(c),
        }
        b.size(out.len())?
    }
    out.push('"');
    b.size(out.len())?;
    Ok(out)
}
/// Input is a serialized HTTPS URL from the caller's URL parser.
fn clean(s: &str, origin_only: bool) -> Result<(String, String)> {
    if s.bytes().any(|c| c <= 32 || c == 127 || c == b'\\') {
        return Err(Error::Url);
    }
    let url = s
        .split('#')
        .next()
        .ok_or(Error::Url)?
        .strip_prefix("https://")
        .ok_or(Error::Url)?;
    let i = url.find(['/', '?']).unwrap_or(url.len());
    let host = url[..i]
        .rsplit('@')
        .next()
        .filter(|v| !v.is_empty())
        .ok_or(Error::Url)?;
    let origin = format!("https://{}", host.to_ascii_lowercase());
    let path = &url[i..];
    let v = if origin_only || path.is_empty() {
        format!("{origin}/")
    } else if path.starts_with('?') {
        format!("{origin}/{path}")
    } else {
        format!("{origin}{path}")
    };
    Ok((origin, v))
}
#[derive(Debug, Clone)]
pub struct Endpoint {
    pub url: String,
    pub priority: u64,
    pub weight: u64,
    failures: u32,
    retry: u64,
    pending: Option<u64>,
}
impl Endpoint {
    fn new(url: &str, priority: u64, weight: u64) -> Result<Self> {
        if url.contains('@')
            && url.strip_prefix("https://").is_some_and(|v| {
                v.split(['/', '?', '#'])
                    .next()
                    .is_some_and(|x| x.contains('@'))
            })
        {
            return Err(Error::Url);
        }
        Ok(Self {
            url: clean(url, false)?.1,
            priority,
            weight,
            failures: 0,
            retry: 0,
            pending: None,
        })
    }
}
#[derive(Debug)]
pub struct Group {
    pub name: String,
    pub expires: Option<u64>,
    pub subdomains: bool,
    pub endpoints: Vec<Endpoint>,
}
/// Resolve relative targets against the response URL in the caller's URL layer.
pub fn endpoints(
    s: &str,
    resolve: impl Fn(&str) -> Option<String>,
    b: &mut Limits,
) -> Result<Vec<Group>> {
    let mut groups = vec![];
    for (name, value) in fields::dictionary(s, b)? {
        b.step()?;
        let Some(url) = resolve(&value) else { continue };
        b.size(url.len())?;
        if let Ok(endpoint) = Endpoint::new(&url, 1, 1) {
            groups.push(Group {
                name,
                expires: None,
                subdomains: false,
                endpoints: vec![endpoint],
            })
        }
    }
    Ok(groups)
}
pub fn report_to(s: &str, now: u64, b: &mut Limits) -> Result<Vec<Group>> {
    let (j, roots) = fields::json(s, true, b)?;
    let mut groups = Map::new();
    for i in roots {
        b.step()?;
        let m = j.obj(i)?;
        let name = m
            .get("group")
            .map(|&k| j.text(k))
            .transpose()?
            .unwrap_or("default")
            .to_owned();
        let age = j.uint(required(m, "max_age")?)?;
        let mut endpoints = vec![];
        if age > 0 {
            for &k in j.list(required(m, "endpoints")?)? {
                b.step()?;
                let one = (|| {
                    let d = j.obj(k)?;
                    let attr = |key: &str| {
                        d.get(key)
                            .map(|&i| j.uint(i))
                            .transpose()
                            .map(|v| v.unwrap_or(1))
                    };
                    Endpoint::new(
                        j.text(required(d, "url")?)?,
                        attr("priority")?,
                        attr("weight")?,
                    )
                })();
                if let Ok(ep) = one {
                    endpoints.push(ep)
                }
            }
        }
        let g = Group {
            name: name.clone(),
            expires: Some(expires(now, age)?),
            subdomains: j.flag(m)?,
            endpoints,
        };
        if groups.insert(name, g).is_some() {
            return Err(Error::Duplicate);
        }
    }
    Ok(groups.into_values().collect())
}
impl Group {
    pub fn choose(&self, now: u64, draw: f64, b: &mut Limits) -> Result<Option<usize>> {
        random(draw)?;
        b.step()?;
        if self.expires.is_some_and(|t| t <= now) {
            return Ok(None);
        }
        let mut priority = u64::MAX;
        let mut total = 0u64;
        let mut candidates = vec![];
        for (i, e) in self.endpoints.iter().enumerate() {
            b.step()?;
            if e.pending.is_some() || e.retry > now || e.priority > priority {
                continue;
            }
            if e.priority < priority {
                priority = e.priority;
                total = 0;
                candidates.clear()
            }
            total = total.checked_add(e.weight).ok_or(Error::Range)?;
            candidates.push((i, e.weight))
        }
        if total == 0 {
            return Ok(None);
        }
        let mut n = ((total as f64 * draw) as u64).min(total - 1);
        for (i, w) in candidates {
            b.step()?;
            if n < w {
                return Ok(Some(i));
            }
            n -= w
        }
        Err(Error::State)
    }
}
#[derive(Debug)]
pub struct Report {
    group: String,
    created: u64,
    origin: String,
    url: String,
    agent: String,
    kind: String,
    body: String,
    attempts: u32,
    pending: bool,
    id: u64,
}
impl Report {
    pub fn new(
        group: &str,
        kind: &str,
        url: &str,
        agent: &str,
        body: &str,
        now: u64,
        b: &mut Limits,
    ) -> Result<Self> {
        if kind.is_empty() {
            return Err(Error::Type);
        }
        for s in [group, kind, url, agent] {
            b.input(s)?
        }
        let (j, roots) = fields::json(body, false, b)?;
        j.obj(*roots.first().ok_or(Error::Type)?)?;
        let (origin, url) = clean(url, false)?;
        Ok(Self {
            group: group.into(),
            created: now,
            origin,
            url,
            agent: agent.into(),
            kind: kind.into(),
            body: body.into(),
            attempts: 0,
            pending: false,
            id: 0,
        })
    }
    pub fn test(
        group: &str,
        url: &str,
        agent: &str,
        message: &str,
        now: u64,
        b: &mut Limits,
    ) -> Result<Self> {
        let body = format!("{{\"body_message\":{}}}", quote(message, b)?);
        Self::new(group, "test", url, agent, &body, now, b)
    }
    pub fn json(&self, now: u64, b: &mut Limits) -> Result<String> {
        let age = now.checked_sub(self.created).ok_or(Error::Range)?;
        let s = format!(
            "{{\"age\":{age},\"type\":{},\"url\":{},\"user_agent\":{},\"body\":{}}}",
            quote(&self.kind, b)?,
            quote(&self.url, b)?,
            quote(&self.agent, b)?,
            self.body
        );
        b.size(s.len())?;
        Ok(s)
    }
    pub fn body(&self) -> &str {
        &self.body
    }
}
#[derive(Clone, Copy)]
pub struct Config {
    pub capacity: usize,
    pub batch: usize,
    pub attempts: u32,
    pub max_age: u64,
    pub base_delay: u64,
    pub max_delay: u64,
}
/// Use a separate queue for each reporting context and network partition.
pub struct Queue {
    cfg: Config,
    next: u64,
    reports: Vec<Report>,
}
#[derive(Debug)]
pub struct Delivery {
    pub url: String,
    pub body: String,
    pub origin: String,
    group: String,
    ids: Vec<u64>,
    ticket: u64,
}
impl Queue {
    pub fn new(cfg: Config) -> Result<Self> {
        if cfg.capacity == 0
            || cfg.attempts == 0
            || cfg.batch == 0
            || cfg.base_delay == 0
            || cfg.max_delay < cfg.base_delay
        {
            return Err(Error::Range);
        }
        Ok(Self {
            cfg,
            next: 0,
            reports: vec![],
        })
    }
    pub fn push(&mut self, mut r: Report) -> Result<()> {
        if self.reports.len() >= self.cfg.capacity {
            return Err(Error::Limit);
        }
        self.next = self.next.checked_add(1).ok_or(Error::Limit)?;
        r.id = self.next;
        self.reports.push(r);
        Ok(())
    }
    pub fn purge(&mut self, now: u64, b: &mut Limits) -> Result<usize> {
        let before = self.reports.len();
        for _ in &self.reports {
            b.step()?
        }
        self.reports.retain(|r| {
            r.pending
                || r.attempts < self.cfg.attempts
                    && now.saturating_sub(r.created) < self.cfg.max_age
        });
        Ok(before - self.reports.len())
    }
    pub fn begin(
        &mut self,
        g: &mut Group,
        now: u64,
        draw: f64,
        b: &mut Limits,
    ) -> Result<Option<Delivery>> {
        self.purge(now, b)?;
        let Some(i) = g.choose(now, draw, b)? else {
            return Ok(None);
        };
        let mut origin = None;
        let mut body = String::from("[");
        let mut ids = vec![];
        let mut positions = vec![];
        for (j, r) in self.reports.iter().enumerate() {
            b.step()?;
            if r.pending || r.group != g.name || origin.as_ref().is_some_and(|o| o != &r.origin) {
                continue;
            }
            let item = r.json(now, b)?;
            let length = body
                .len()
                .checked_add(item.len())
                .and_then(|n| n.checked_add(1 + usize::from(!ids.is_empty())))
                .ok_or(Error::Limit)?;
            if length > b.bytes {
                if ids.is_empty() {
                    return Err(Error::Limit);
                }
                break;
            }
            origin.get_or_insert_with(|| r.origin.clone());
            if !ids.is_empty() {
                body.push(',')
            }
            body += &item;
            ids.push(r.id);
            positions.push(j);
            if ids.len() == self.cfg.batch {
                break;
            }
        }
        let Some(origin) = origin else {
            return Ok(None);
        };
        body.push(']');
        self.next = self.next.checked_add(1).ok_or(Error::Limit)?;
        for j in positions {
            let r = &mut self.reports[j];
            r.pending = true;
            r.attempts += 1
        }
        g.endpoints[i].pending = Some(self.next);
        Ok(Some(Delivery {
            url: g.endpoints[i].url.clone(),
            body,
            origin,
            group: g.name.clone(),
            ids,
            ticket: self.next,
        }))
    }
    pub fn finish(
        &mut self,
        g: &mut Group,
        d: &Delivery,
        status: u16,
        now: u64,
        b: &mut Limits,
    ) -> Result<()> {
        if d.group != g.name {
            return Err(Error::State);
        }
        let mut index = None;
        for (i, e) in g.endpoints.iter().enumerate() {
            b.step()?;
            if e.pending == Some(d.ticket) && e.url == d.url {
                index = Some(i);
                break;
            }
        }
        let i = index.ok_or(Error::State)?;
        let mut count = 0;
        for r in &self.reports {
            b.step()?;
            if r.pending && d.ids.binary_search(&r.id).is_ok() {
                count += 1
            }
        }
        if count != d.ids.len() {
            return Err(Error::State);
        }
        let success = (200..300).contains(&status);
        let e = &mut g.endpoints[i];
        if status == 410 {
            g.endpoints.remove(i);
        } else if success {
            e.pending = None;
            e.retry = 0;
            e.failures = 0
        } else {
            let factor = 1u64.checked_shl(e.failures).unwrap_or(u64::MAX);
            let delay = self
                .cfg
                .base_delay
                .saturating_mul(factor)
                .min(self.cfg.max_delay);
            let retry = now.checked_add(delay).ok_or(Error::Range)?;
            e.retry = retry;
            e.failures = e.failures.saturating_add(1);
            e.pending = None
        }
        self.reports.retain_mut(|r| {
            if d.ids.binary_search(&r.id).is_err() {
                return true;
            }
            r.pending = false;
            !success && r.attempts < self.cfg.attempts
        });
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Dns,
    Connection,
    Application,
}
impl Phase {
    fn name(self) -> &'static str {
        match self {
            Self::Dns => "dns",
            Self::Connection => "connection",
            Self::Application => "application",
        }
    }
}
macro_rules! events{($($v:ident $phase:ident $name:literal),*)=>{
#[derive(Debug,PartialEq,Eq,Clone,Copy)]pub enum Event{$($v),*}
impl Event{pub fn fields(self)->(Phase,&'static str){match self{$(Self::$v=>(Phase::$phase,$name)),*}}}
}}
events! {
Ok Application "ok",Unreachable Dns "dns.unreachable",Unresolved Dns "dns.name_not_resolved",DnsFailed Dns "dns.failed",Changed Dns "dns.address_changed",
Timeout Connection "tcp.timed_out",Closed Connection "tcp.closed",Reset Connection "tcp.reset",Refused Connection "tcp.refused",Aborted Connection "tcp.aborted",InvalidAddress Connection "tcp.address_invalid",UnreachableAddress Connection "tcp.address_unreachable",TcpFailed Connection "tcp.failed",
Mismatch Connection "tls.version_or_cipher_mismatch",BadClient Connection "tls.bad_client_auth_cert",NameInvalid Connection "tls.cert.name_invalid",DateInvalid Connection "tls.cert.date_invalid",AuthorityInvalid Connection "tls.cert.authority_invalid",CertificateInvalid Connection "tls.cert.invalid",Revoked Connection "tls.cert.revoked",PinnedKey Connection "tls.cert.pinned_key_not_in_cert_chain",Protocol Connection "tls.protocol.error",TlsFailed Connection "tls.failed",
HttpError Application "http.error",HttpProtocol Application "http.protocol.error",ResponseInvalid Application "http.response.invalid",RedirectLoop Application "http.response.redirect_loop",HttpFailed Application "http.failed",Abandoned Application "abandoned",Unknown Application "unknown"}
pub type Headers<'a> = &'a [(&'a str, &'a str)];
pub struct Request<'a> {
    pub url: &'a str,
    pub agent: &'a str,
    pub referrer: &'a str,
    pub server_ip: &'a str,
    pub protocol: &'a str,
    pub method: &'a str,
    pub request: Headers<'a>,
    pub response: Headers<'a>,
    pub status: u16,
    pub elapsed: u64,
    pub event: Event,
}
#[derive(Debug)]
pub struct Policy {
    pub origin: String,
    pub group: String,
    pub subdomains: bool,
    pub expires: u64,
    pub created: u64,
    pub ip: String,
    pub success: f64,
    pub failure: f64,
    pub request: Vec<String>,
    pub response: Vec<String>,
}
/// A zero max_age removes the origin's prior policy.
pub fn nel(s: &str, url: &str, ip: &str, now: u64, b: &mut Limits) -> Result<Option<Policy>> {
    b.input(ip)?;
    b.input(url)?;
    let origin = clean(url, true)?.0;
    let (j, roots) = fields::json(s, false, b)?;
    let m = j.obj(*roots.first().ok_or(Error::Syntax)?)?;
    let age = j.uint(required(m, "max_age")?)?;
    if age == 0 {
        return Ok(None);
    }
    let group = j.text(required(m, "report_to")?)?.to_owned();
    let fraction = |k: &str, default| {
        m.get(k)
            .map(|&i| j.fraction(i))
            .transpose()
            .map(|v| v.unwrap_or(default))
    };
    let mut names = |key: &str| -> Result<Vec<String>> {
        let mut out = vec![];
        if let Some(&i) = m.get(key) {
            for &n in j.list(i)? {
                b.step()?;
                let s = j.text(n)?;
                if s.is_empty()
                    || !s
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_\x60|~".contains(&c))
                {
                    return Err(Error::Syntax);
                }
                if !out.iter().any(|v: &String| v.eq_ignore_ascii_case(s)) {
                    out.push(s.to_string())
                }
            }
        }
        Ok(out)
    };
    Ok(Some(Policy {
        origin,
        group,
        subdomains: j.flag(m)?,
        expires: expires(now, age)?,
        created: now,
        ip: ip.to_owned(),
        success: fraction("success_fraction", 0.)?,
        failure: fraction("failure_fraction", 1.)?,
        request: names("request_headers")?,
        response: names("response_headers")?,
    }))
}
fn selected(names: &[String], h: Headers, b: &mut Limits) -> Result<String> {
    let mut s = String::from("{");
    for name in names {
        b.step()?;
        let mut first = true;
        for &(k, v) in h {
            b.step()?;
            if !k.eq_ignore_ascii_case(name) {
                continue;
            }
            if first {
                if s.len() > 1 {
                    s.push(',')
                }
                s += &quote(name, b)?;
                s += ":[";
                first = false
            } else {
                s.push(',')
            }
            s += &quote(v, b)?;
            b.size(s.len())?
        }
        if !first {
            s.push(']')
        }
    }
    s.push('}');
    Ok(s)
}
impl Policy {
    pub fn stale(&self, now: u64) -> bool {
        now.saturating_sub(self.created) > 172800000
    }
    fn applies(&self, origin: &str, now: u64) -> bool {
        if self.created > now || self.expires <= now {
            return false;
        }
        if origin == self.origin {
            return true;
        }
        let Some(parent) = self.origin.strip_prefix("https://") else {
            return false;
        };
        let Some(child) = origin.strip_prefix("https://") else {
            return false;
        };
        self.subdomains
            && !parent.starts_with('[')
            && parent
                .split(':')
                .next()
                .is_some_and(|h| h.parse::<std::net::Ipv4Addr>().is_err())
            && child
                .strip_suffix(parent)
                .is_some_and(|v| v.ends_with('.') && v.len() > 1)
    }
    pub fn generate(
        &self,
        r: &Request,
        now: u64,
        draw: f64,
        b: &mut Limits,
    ) -> Result<Option<Report>> {
        b.input(r.url)?;
        random(draw)?;
        let origin = clean(r.url, false)?.0;
        let rate = if r.event == Event::Ok {
            self.success
        } else {
            self.failure
        };
        if !self.applies(&origin, now) || draw >= rate {
            return Ok(None);
        }
        let (mut phase, mut kind) = r.event.fields();
        if phase != Phase::Dns && origin != self.origin {
            return Ok(None);
        }
        let changed = phase != Phase::Dns && !r.server_ip.is_empty() && self.ip != r.server_ip;
        if changed {
            (phase, kind) = Event::Changed.fields()
        }
        let mut body = format!(
            "{{\"sampling_fraction\":{rate},\"phase\":\"{}\",\"type\":\"{kind}\"",
            phase.name()
        );
        if !changed {
            body += &format!(",\"elapsed_time\":{}", r.elapsed)
        }
        if phase != Phase::Dns {
            body += &format!(
                ",\"server_ip\":{},\"protocol\":{}",
                quote(r.server_ip, b)?,
                quote(r.protocol, b)?
            )
        }
        if phase == Phase::Application {
            let referrer = if r.referrer.is_empty() {
                String::new()
            } else {
                clean(r.referrer, false).map(|x| x.1).unwrap_or_default()
            };
            body+=&format!(",\"referrer\":{},\"method\":{},\"status_code\":{},\"request_headers\":{},\"response_headers\":{}",quote(&referrer,b)?,quote(r.method,b)?,r.status,selected(&self.request,r.request,b)?,selected(&self.response,r.response,b)?)
        }
        body.push('}');
        Ok(Some(Report::new(
            &self.group,
            "network-error",
            &clean(r.url, phase != Phase::Application)?.1,
            r.agent,
            &body,
            now,
            b,
        )?))
    }
}
pub fn policy_for<'a>(
    policies: &'a [Policy],
    url: &str,
    now: u64,
    b: &mut Limits,
) -> Result<Option<&'a Policy>> {
    b.input(url)?;
    let origin = clean(url, true)?.0;
    let mut best = None;
    for p in policies {
        b.step()?;
        if p.applies(&origin, now)
            && best.is_none_or(|old: &Policy| p.origin.len() > old.origin.len())
        {
            best = Some(p)
        }
    }
    Ok(best)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Limits<'static> {
        Limits {
            bytes: 5000,
            items: 200,
            depth: 20,
            work: 100000,
            cancel: &|| false,
        }
    }
    const URL: &str = "https://example.com/upload-reports";
    const IP: &str = "192.0.2.1";
    fn group() -> Group {
        report_to(r#"{"group":"g","max_age":600,"endpoints":[{"url":"https://example.com/a"},{"url":"https://example.com/b","weight":3},{"url":"https://example.com/c","priority":2}]}"#,0,&mut b()).unwrap().remove(0)
    }
    fn queue() -> Queue {
        Queue::new(Config {
            capacity: 2,
            batch: 2,
            attempts: 4,
            max_age: 500,
            base_delay: 10,
            max_delay: 20,
        })
        .unwrap()
    }
    fn req() -> Request<'static> {
        Request {
            url: "https://user:pass@example.com/x?q=1#anchor",
            agent: "Browser",
            referrer: "https://origin.example/test",
            server_ip: IP,
            protocol: "http/1.1",
            method: "GET",
            request: &[("x", "1")],
            response: &[("etag", "a"), ("ETag", "b"), ("other", "secret")],
            status: 200,
            elapsed: 1392,
            event: Event::Ok,
        }
    }
    #[test]
    fn structured_dictionary() {
        let h = r#"default="https://example.com/u";x=?1, x=("a" 2), y=token, default="/new";ok, bad="http://example.com", z=:YWJj:"#;
        let v = endpoints(
            h,
            |s| {
                Some(if s.starts_with('/') {
                    format!("https://example.com{s}")
                } else {
                    s.into()
                })
            },
            &mut b(),
        )
        .unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].endpoints[0].url, "https://example.com/new");
        for s in [
            "Key=1",
            "a=\"bad\\x\"",
            "x=2,",
            "x=?2",
            "a=\"a\"\r\n",
            "a=(x,y)",
        ] {
            assert!(
                endpoints(s, |x| Some(x.to_owned()), &mut b()).is_err(),
                "{s}"
            )
        }
    }
    #[test]
    fn priority_weights_and_expiry() {
        let mut g = group();
        assert_eq!(g.choose(0, 0.249, &mut b()), Ok(Some(0)));
        assert_eq!(g.choose(0, 0.25, &mut b()), Ok(Some(1)));
        g.endpoints[0].pending = Some(1);
        g.endpoints[1].retry = 100;
        assert_eq!(g.choose(99, 0., &mut b()), Ok(Some(2)));
        assert_eq!(g.choose(600000, 0., &mut b()), Ok(None));
        assert!(g.choose(0, 1., &mut b()).is_err());
        let v=report_to(r#"{"max_age":0},{"group":"new","max_age":1,"endpoints":[{"url":"https:\/\/example.com\/\u0061"}]}"#,100,&mut b()).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].endpoints[0].url, "https://example.com/a")
    }
    #[test]
    fn queue_scope_backoff_and_removal() {
        let mut q = queue();
        let mut g = group();
        let b = &mut b();
        for url in [URL, "https://other.example/"] {
            q.push(Report::test("g", url, "a", "one\n\"two\"", 1, b).unwrap())
                .unwrap()
        }
        assert_eq!(
            q.push(Report::test("g", URL, "a", "x", 1, b).unwrap()),
            Err(Error::Limit)
        );
        let d = q.begin(&mut g, 3, 0., b).unwrap().unwrap();
        assert!(!d.body.contains("other.example"));
        assert!(d.body.contains("\"age\":2"));
        fields::json(&d.body, false, b).unwrap();
        q.finish(&mut g, &d, 503, 4, b).unwrap();
        assert_eq!(g.endpoints[0].retry, 14);
        let second = q.begin(&mut g, 5, 0., b).unwrap().unwrap();
        assert_ne!(d.url, second.url);
        q.finish(&mut g, &second, 410, 6, b).unwrap();
        assert_eq!(g.endpoints.len(), 2);
        let again = q.begin(&mut g, 15, 0., b).unwrap().unwrap();
        assert_eq!(q.finish(&mut g, &d, 200, 15, b), Err(Error::State));
        q.finish(&mut g, &again, 204, 16, b).unwrap();
        assert_eq!(q.purge(501, b), Ok(1))
    }
    #[test]
    fn nel_and_headers() {
        let p=nel(r#"{"report_to":"network-errors","max_age":2592000,"success_fraction":0.5,"response_headers":["ETag"]}"#,URL,IP,0,&mut b()).unwrap().unwrap();
        assert!(p.generate(&req(), 5, 0.5, &mut b()).unwrap().is_none());
        let r = p.generate(&req(), 5, 0.49, &mut b()).unwrap().unwrap();
        assert!(r.body().contains(r#""ETag":["a","b"]"#));
        assert!(!r.body().contains("secret"));
        assert_eq!(r.url, "https://example.com/x?q=1");
        assert!(r.json(12, &mut b()).unwrap().contains("\"age\":7"));
        assert!(p.stale(172800001));
        assert!(nel(r#"{"max_age":0}"#, URL, IP, 0, &mut b())
            .unwrap()
            .is_none())
    }
    #[test]
    fn privacy_and_phase() {
        let p = nel(
            r#"{"report_to":"g","max_age":10,"include_subdomains":true}"#,
            URL,
            IP,
            0,
            &mut b(),
        )
        .unwrap()
        .unwrap();
        let mut r = req();
        r.event = Event::Refused;
        let v = p.generate(&r, 0, 0.1, &mut b()).unwrap().unwrap();
        assert_eq!(v.url, "https://example.com/");
        assert!(!v.body().contains("status_code"));
        r.server_ip = "192.0.2.2";
        let downgraded = p.generate(&r, 0, 0., &mut b()).unwrap().unwrap();
        assert!(downgraded.body().contains("dns.address_changed"));
        assert!(!downgraded.body().contains("elapsed_time"));
        r.url = "https://sub.example.com/sensitive";
        assert!(p.generate(&r, 0, 0., &mut b()).unwrap().is_none());
        r.event = Event::Unresolved;
        assert!(p.generate(&r, 0, 0., &mut b()).unwrap().is_some());
        assert!(p.generate(&r, 10000, 0., &mut b()).unwrap().is_none());
        assert!(policy_for(&[p], "https://notexample.com", 0, &mut b())
            .unwrap()
            .is_none())
    }
    #[test]
    fn malformed_json_and_limits() {
        for v in [
            r#"{"max_age":0,"max_age":1}"#,
            r#"{"max_age":1,"report_to":"x","failure_fraction":1.5}"#,
            r#"{"max_age":1,"report_to":"\uD800"}"#,
            r#"{"max_age":-1}"#,
            r#"{"max_age":0,}"#,
            "[1,]",
            "1e",
            "[true]",
        ] {
            assert!(nel(v, URL, IP, 0, &mut b()).is_err(), "{v}")
        }
        assert!(matches!(
            fields::json("[[[0]]]", false, &mut Limits { depth: 2, ..b() }),
            Err(Error::Limit)
        ));
        assert!(matches!(
            fields::json(
                "{}",
                false,
                &mut Limits {
                    cancel: &|| true,
                    ..b()
                }
            ),
            Err(Error::Cancelled)
        ));
        assert_eq!(expires(u64::MAX, 1), Err(Error::Range))
    }
}
