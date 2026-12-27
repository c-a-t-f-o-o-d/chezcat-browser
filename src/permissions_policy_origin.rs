use super::{Budget, Result};
use std::net::IpAddr;

/// Opaque identities are supplied by the document owner and must never be
/// reused for unrelated documents. Tuple hosts are canonical ASCII names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Opaque(u64),
    Tuple {
        scheme: String,
        host: String,
        port: u16,
        domain: Option<String>,
    },
}

fn default_port(scheme: &str) -> Option<u16> {
    match scheme {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        "ftp" => Some(21),
        _ => None,
    }
}

impl Origin {
    /// Parse a standalone network URL for an iframe directive. Strip the
    /// path, query and fragment only after the browser parser accepts them.
    pub fn network(text: &str) -> Option<Self> {
        let (scheme, rest) = text.split_once("://")?;
        let scheme = scheme.to_ascii_lowercase();
        let default = default_port(&scheme)?;
        let authority = rest.split(['/', '?', '#']).next()?;
        let explicit = authority.rsplit_once(':').is_some_and(|(_, p)| {
            !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())
        });
        let (address, _) = crate::url::parse(&format!("http://{rest}")).ok()?;
        Some(Self::Tuple {
            scheme, host: address.host, port: if explicit { address.port } else { default },
            domain: None,
        })
    }

    pub(super) fn bytes(&self) -> usize {
        match self {
            Self::Opaque(_) => 8,
            Self::Tuple { scheme, host, domain, .. } => {
                scheme.len() + host.len() + domain.as_ref().map_or(0, String::len) + 2
            }
        }
    }

    pub(super) fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Opaque(a), Self::Opaque(b)) => a == b,
            (Self::Tuple { scheme: a, host: h, port: p, .. },
                Self::Tuple { scheme: b, host: k, port: q, .. }) => a == b && h == k && p == q,
            _ => false,
        }
    }

    fn same_domain(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Tuple { scheme: a, domain: Some(x), .. },
                Self::Tuple { scheme: b, domain: Some(y), .. }) => a == b && x == y,
            (Self::Tuple { domain: Some(_), .. }, _) | (_, Self::Tuple { domain: Some(_), .. }) => false,
            _ => self.same(other),
        }
    }

    pub(super) fn serialize(&self) -> Option<String> {
        let Self::Tuple { scheme, host, port, .. } = self else { return None };
        let mut s = if host.contains(':') { format!("{scheme}://[{host}]") }
            else { format!("{scheme}://{host}") };
        if default_port(scheme) != Some(*port) {
            s.push_str(&format!(":{port}"));
        }
        Some(s)
    }
}

fn scheme_valid(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
}

fn scheme_matches(a: &str, b: &str) -> bool {
    a == b || matches!((a, b),
        ("http", "https") | ("ws", "http" | "https" | "wss") | ("wss", "https"))
}

fn path_valid(s: &str) -> bool {
    if s.starts_with("//") { return false; }
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            if !(bytes.next().is_some_and(|c| c.is_ascii_hexdigit())
                && bytes.next().is_some_and(|c| c.is_ascii_hexdigit()))
            {
                return false;
            }
        } else if !b.is_ascii_alphanumeric() && !b"/-._~!$&'()*+=:@".contains(&b) {
            return false;
        }
    }
    true
}

#[derive(Debug)]
struct Source {
    text: String,
    scheme: Option<String>,
    host: Option<String>,
    port: Option<String>,
    root: bool,
}

impl Source {
    fn parse(text: &str) -> Option<Self> {
        if !text.is_ascii() || text.is_empty() { return None; }
        if let Some(s) = text.strip_suffix(':').filter(|s| scheme_valid(s)) {
            return Some(Self {
                text: text.into(), scheme: Some(s.to_ascii_lowercase()), host: None,
                port: None, root: true,
            });
        }
        let (scheme, rest) = match text.split_once("://") {
            Some((s, tail)) if scheme_valid(s) => (Some(s.to_ascii_lowercase()), tail),
            Some(_) => return None,
            None => (None, text),
        };
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        if !path_valid(path) { return None; }
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) if port == "*" || (!port.is_empty()
                && port.bytes().all(|b| b.is_ascii_digit())) => (host, Some(port.into())),
            Some(_) => return None,
            None => (authority, None),
        };
        let domain = host.strip_prefix("*.").unwrap_or(host);
        if host != "*" && !domain.strip_suffix('.').unwrap_or(domain).split('.').all(|s| {
            !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }) {
            return None;
        }
        Some(Self { text: text.into(), scheme, host: Some(host.to_ascii_lowercase()),
            port, root: path.is_empty() || path == "/" })
    }

    fn matches(&self, origin: &Origin) -> bool {
        let Origin::Tuple { scheme, host, port, .. } = origin else { return false };
        if !self.root || self.scheme.as_ref().is_some_and(|s| !scheme_matches(s, scheme)) {
            return false;
        }
        let Some(pattern) = &self.host else { return true };
        if host.parse::<IpAddr>().is_ok() { return false; }
        let matched = pattern == "*" || pattern == host
            || (pattern.starts_with("*.") && host.ends_with(&pattern[1..]));
        matched && match self.port.as_deref() {
            None => Some(*port) == default_port(scheme),
            Some("*") => true,
            Some(s) => s.parse::<u16>().ok() == Some(*port),
        }
    }
}

#[derive(Debug, Default)]
pub struct Allowlist {
    pub(super) wildcard: bool,
    pub(super) own: Option<Origin>,
    pub(super) src: Option<Origin>,
    expressions: Vec<Source>,
}

impl Allowlist {
    pub(super) fn all() -> Self { Self { wildcard: true, ..Self::default() } }

    pub(super) fn append(&mut self, s: &str, budget: &mut Budget<'_>) -> Result<bool> {
        budget.spend(1 + s.len())?;
        let Some(source) = Source::parse(s) else { return Ok(false) };
        for current in &self.expressions {
            budget.spend(1 + current.text.len().min(s.len()))?;
            if current.text == source.text { return Ok(true); }
        }
        self.expressions.push(source);
        Ok(true)
    }

    pub fn expressions(&self) -> impl Iterator<Item = &str> {
        self.expressions.iter().map(|s| s.text.as_str())
    }

    pub fn matches(&self, origin: &Origin, budget: &mut Budget<'_>) -> Result<bool> {
        budget.spend(1 + origin.bytes())?;
        if self.wildcard || self.own.as_ref().is_some_and(|o| o.same_domain(origin))
            || self.src.as_ref().is_some_and(|o| o.same_domain(origin))
        {
            return Ok(true);
        }
        if matches!(origin, Origin::Opaque(_)) { return Ok(false); }
        for source in &self.expressions {
            budget.spend(1 + source.text.len() + origin.bytes())?;
            if source.matches(origin) { return Ok(true); }
        }
        Ok(false)
    }
}
