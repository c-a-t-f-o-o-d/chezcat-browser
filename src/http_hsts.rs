//! Dynamic HTTP Strict Transport Security policy primitives.
//! This module never accepts policy from page markup or an insecure response.
use crate::url::HttpUrl;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const NANOS_PER_SECOND: u32 = 1_000_000_000;
const MAX_POLICIES: usize = 4096;

// A field is bounded by the HTTP parser, but its finite decimal max-age can
// exceed every native integer. Keep exact seconds instead of capping to u64.
fn decimal_cmp(a: &str, b: &str) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

fn decimal_add_u64(a: &str, b: u64) -> String {
    let rhs = b.to_string();
    let mut left = a.bytes().rev();
    let mut right = rhs.bytes().rev();
    let mut carry = 0u8;
    let mut out = Vec::new();
    loop {
        let l = left.next();
        let r = right.next();
        if l.is_none() && r.is_none() && carry == 0 { break; }
        let sum = l.map_or(0, |v| v - b'0') + r.map_or(0, |v| v - b'0') + carry;
        out.push(b'0' + sum % 10);
        carry = sum / 10;
    }
    out.reverse();
    String::from_utf8(out).expect("decimal digits")
}

fn decimal_sub_u64(a: &str, b: u64) -> Option<String> {
    let rhs = b.to_string();
    if decimal_cmp(a, &rhs) == Ordering::Less { return None; }
    let mut right = rhs.bytes().rev();
    let mut borrow = 0i16;
    let mut out = Vec::with_capacity(a.len());
    for left in a.bytes().rev() {
        let digit = left as i16 - b'0' as i16 - borrow
            - right.next().map_or(0, |v| (v - b'0') as i16);
        if digit < 0 {
            out.push(b'0' + (digit + 10) as u8);
            borrow = 1;
        } else {
            out.push(b'0' + digit as u8);
            borrow = 0;
        }
    }
    while out.len() > 1 && out.last() == Some(&b'0') { out.pop(); }
    out.reverse();
    Some(String::from_utf8(out).expect("decimal digits"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Lifetime {
    seconds: String,
    nanos: u32,
}

impl Lifetime {
    fn zero() -> Self { Self { seconds: "0".into(), nanos: 0 } }
    fn is_zero(&self) -> bool { self.seconds == "0" && self.nanos == 0 }
    fn min(self, other: Self) -> Self {
        match decimal_cmp(&self.seconds, &other.seconds) {
            Ordering::Less => self,
            Ordering::Greater => other,
            Ordering::Equal => if self.nanos <= other.nanos { self } else { other },
        }
    }
    fn subtract(&self, elapsed: Duration) -> Self {
        let borrow = u64::from(elapsed.subsec_nanos() > self.nanos);
        let Some(seconds_to_subtract) = elapsed.as_secs().checked_add(borrow) else {
            return Self::zero();
        };
        let Some(seconds) = decimal_sub_u64(&self.seconds, seconds_to_subtract) else {
            return Self::zero();
        };
        let nanos = if borrow == 0 { self.nanos - elapsed.subsec_nanos() }
            else { NANOS_PER_SECOND + self.nanos - elapsed.subsec_nanos() };
        Self { seconds, nanos }
    }
}

struct Entry {
    deadline_seconds: String,
    deadline_nanos: u32,
    remaining: Lifetime,
    epoch: Instant,
    include_subdomains: bool,
}

impl Entry {
    fn remaining(&self, wall: Duration, steady: Instant) -> Result<Lifetime, String> {
        let elapsed = steady.checked_duration_since(self.epoch)
            .ok_or("The HSTS steady clock moved backward.")?;
        let wall_remaining = Lifetime {
            seconds: self.deadline_seconds.clone(),
            nanos: self.deadline_nanos,
        }.subtract(wall);
        Ok(self.remaining.subtract(elapsed).min(wall_remaining))
    }
}

fn wall_time(wall: SystemTime) -> Result<Duration, String> {
    wall.duration_since(UNIX_EPOCH)
        .map_err(|_| "The HSTS wall clock is before its supported epoch.".into())
}

/// The native owner supplies a distinct instance for each regular profile or
/// ephemeral private session. Policy is never keyed by scheme, port or page.
pub(crate) struct Store {
    entries: Mutex<BTreeMap<String, Entry>>,
}

impl Store {
    pub(crate) fn memory() -> Self {
        Self { entries: Mutex::new(BTreeMap::new()) }
    }

    /// Observe only after the HTTP exchange has authenticated TLS without an
    /// underlying warning. The first STS field governs if duplicates arrive.
    pub(crate) fn observe(
        &self, url: &HttpUrl, fields: &[(String, String)], wall: SystemTime, steady: Instant,
    ) -> Result<bool, String> {
        if !url.secure { return Ok(false); }
        let Some(host) = domain(&url.host) else { return Ok(false); };
        let Some((_, value)) = fields.iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("strict-transport-security"))
        else { return Ok(false); };
        let Some(directive) = parse_field(value) else { return Ok(false); };
        let now = wall_time(wall)?;
        let mut entries = self.entries.lock().map_err(|_| "The HSTS policy lock is unavailable.")?;
        let mut expired = Vec::new();
        for (key, entry) in entries.iter() {
            if entry.remaining(now, steady)?.is_zero() { expired.push(key.clone()); }
        }
        for key in expired { entries.remove(&key); }
        if directive.max_age == "0" {
            return Ok(entries.remove(&host).is_some());
        }
        if !entries.contains_key(&host) && entries.len() >= MAX_POLICIES {
            return Err("The HSTS policy capacity is exhausted.".into());
        }
        entries.insert(host, Entry {
            deadline_seconds: decimal_add_u64(&directive.max_age, now.as_secs()),
            deadline_nanos: now.subsec_nanos(),
            remaining: Lifetime { seconds: directive.max_age, nanos: 0 },
            epoch: steady,
            include_subdomains: directive.include_subdomains,
        });
        Ok(true)
    }

    /// Rewrite the actual transport URI before request guards, DNS and TLS.
    /// A clock or store failure refuses insecure transport instead of treating
    /// uncertain prior policy as absence.
    pub(crate) fn transport_url(
        &self, url: &HttpUrl, wall: SystemTime, steady: Instant,
    ) -> Result<HttpUrl, String> {
        if url.secure { return Ok(url.clone()); }
        let Some(host) = domain(&url.host) else { return Ok(url.clone()); };
        let now = wall_time(wall)?;
        let mut entries = self.entries.lock().map_err(|_| "The HSTS policy lock is unavailable.")?;
        let mut matches = false;
        let mut expired = Vec::new();
        for (policy_host, entry) in entries.iter() {
            let remaining = entry.remaining(now, steady)?;
            if remaining.is_zero() {
                expired.push(policy_host.clone());
            } else if governs(policy_host, entry.include_subdomains, &host) {
                matches = true;
            }
        }
        for host in expired { entries.remove(&host); }
        Ok(if matches { upgrade(url) } else { url.clone() })
    }
}

/// An accepted STS field. Unknown, syntactically valid directives are ignored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Directive {
    pub max_age: String,
    pub include_subdomains: bool,
}

fn token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(byte, b'!' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'*'
            | b'+' | b'-' | b'.' | b'^' | b'_' | b'\x60' | b'|' | b'~')
}

fn trim_lws(mut value: &[u8]) -> &[u8] {
    while value.first().is_some_and(|b| *b == b' ' || *b == b'\t') {
        value = &value[1..];
    }
    while value.last().is_some_and(|b| *b == b' ' || *b == b'\t') {
        value = &value[..value.len() - 1];
    }
    value
}

fn directive_value(value: &[u8]) -> Option<Vec<u8>> {
    if value.first() != Some(&b'"') {
        return value.iter().all(|b| token(*b)).then(|| value.to_vec());
    }
    if value.len() < 2 || value.last() != Some(&b'"') {
        return None;
    }
    let mut decoded = Vec::new();
    let mut index = 1;
    while index < value.len() - 1 {
        let byte = value[index];
        if byte == b'\\' {
            index += 1;
            let escaped = *value.get(index)?;
            if (escaped < b' ' && escaped != b'\t') || escaped == 0x7f {
                return None;
            }
            decoded.push(escaped);
        } else if byte == b'"' || (byte < b' ' && byte != b'\t') || byte == 0x7f {
            return None;
        } else {
            decoded.push(byte);
        }
        index += 1;
    }
    Some(decoded)
}

/// Parse one complete field. Duplicate directives and malformed unknown
/// directives invalidate the whole field rather than selecting a convenient
/// subset. HTTP's response parser already bounds each field to 8 KiB.
pub(super) fn parse_field(field: &str) -> Option<Directive> {
    let mut max_age = None;
    let mut include_subdomains = false;
    let mut seen = std::collections::HashSet::new();
    let mut parts = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let mut escaped = false;
    for (index, byte) in field.bytes().enumerate() {
        if escaped {
            escaped = false;
        } else if quoted && byte == b'\\' {
            escaped = true;
        } else if byte == b'"' {
            quoted = !quoted;
        } else if byte == b';' && !quoted {
            parts.push(&field.as_bytes()[start..index]);
            start = index + 1;
        }
    }
    if quoted || escaped {
        return None;
    }
    parts.push(&field.as_bytes()[start..]);
    for raw in parts {
        let raw = trim_lws(raw);
        if raw.is_empty() {
            return None;
        }
        let (name, value) = match raw.iter().position(|b| *b == b'=') {
            Some(at) => (trim_lws(&raw[..at]), Some(trim_lws(&raw[at + 1..]))),
            None => (raw, None),
        };
        if name.is_empty() || !name.iter().all(|b| token(*b)) {
            return None;
        }
        let lower = name.iter().map(u8::to_ascii_lowercase).collect::<Vec<_>>();
        if !seen.insert(lower.clone()) {
            return None;
        }
        let decoded = match value {
            Some(value) => Some(directive_value(value)?),
            None => None,
        };
        match lower.as_slice() {
            b"max-age" => {
                let digits = decoded?;
                if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
                    return None;
                }
                let first_nonzero = digits.iter().position(|digit| *digit != b'0')
                    .unwrap_or(digits.len() - 1);
                max_age = Some(String::from_utf8(digits[first_nonzero..].to_vec()).ok()?);
            }
            b"includesubdomains" => {
                if decoded.is_some() {
                    return None;
                }
                include_subdomains = true;
            }
            _ => {}
        }
    }
    Some(Directive { max_age: max_age?, include_subdomains })
}

/// The existing URL parser supplies ASCII canonical host syntax. HSTS alone
/// treats one terminal root dot as equivalent; IP literals never enter policy.
pub(super) fn domain(host: &str) -> Option<String> {
    let host = host.strip_suffix('.').unwrap_or(host);
    if host.is_empty() || host.ends_with('.') || host.parse::<IpAddr>().is_ok() {
        return None;
    }
    if !host.is_ascii() || host.split('.').any(|label| label.is_empty()
        || !label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
        return None;
    }
    Some(host.to_ascii_lowercase())
}

pub(super) fn governs(policy_host: &str, include_subdomains: bool, target: &str) -> bool {
    target.eq_ignore_ascii_case(policy_host)
        || include_subdomains
            && target.len() > policy_host.len()
            && target.as_bytes()[target.len() - policy_host.len() - 1] == b'.'
            && target[target.len() - policy_host.len()..].eq_ignore_ascii_case(policy_host)
}

/// Only the URI used for transport changes. The caller retains its authored
/// URL and fragment; an explicit port 80 becomes 443, other ports survive.
pub(super) fn upgrade(url: &HttpUrl) -> HttpUrl {
    let mut next = url.clone();
    if !next.secure {
        next.secure = true;
        if next.port == 80 {
            next.port = 443;
        }
    }
    next
}

#[cfg(test)]
#[path = "http_hsts_tests.rs"]
mod tests;
