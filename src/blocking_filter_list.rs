//! Borrowed network filters. A decision applies only to this list.
#![allow(dead_code)]

use super::host_matches;
use crate::url::HttpUrl;
use std::mem::size_of;

/// Includes the input and reserved element storage, excluding allocator overhead.
pub const MAX_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum ReadError {
    Stopped,
    Limit(usize),
    Allocation,
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stopped => f.write_str("Filter list reading stopped"),
            Self::Limit(n) => write!(f, "Filter list input and storage exceed {n} bytes"),
            Self::Allocation => f.write_str("Cannot allocate filter list storage"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    Script, Image, Stylesheet, Font, Media, XmlHttpRequest,
    Subdocument, Document, WebSocket, Ping, Other,
}

impl Resource {
    fn bit(self) -> u16 {
        1 << self as u8
    }

    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "script" => Self::Script,
            "image" => Self::Image,
            "stylesheet" => Self::Stylesheet,
            "font" => Self::Font,
            "media" => Self::Media,
            "xmlhttprequest" => Self::XmlHttpRequest,
            "subdocument" => Self::Subdocument,
            "document" => Self::Document,
            "websocket" => Self::WebSocket,
            "ping" => Self::Ping,
            "other" => Self::Other,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source<'a> {
    pub line: usize,
    pub text: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Decision<'a> {
    Refused(Source<'a>),
    Exception(Source<'a>),
    NoMatch,
}

pub struct Hidden<'a> {
    pub line: usize,
    pub domains: &'a str,
    pub selector: &'a str,
    pub exception: bool,
}

pub struct Skipped {
    pub line: usize,
    pub reason: &'static str,
}

#[derive(Default)]
struct Options<'a> {
    domains: Option<&'a str>,
    third_party: Option<bool>,
    include: u16,
    exclude: u16,
    sensitive: bool,
    important: bool,
}

type Parsed<T> = Result<T, &'static str>;

fn valid_domain(name: &str) -> bool {
    !name.is_empty() && name.len() <= 253 && name.split('.').all(|label| {
        !label.is_empty() && label.len() <= 63
            && !label.starts_with('-') && !label.ends_with('-')
            && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

fn positive(name: &str) -> &str {
    name.strip_prefix('~').unwrap_or(name)
}

impl<'a> Options<'a> {
    fn parse(text: &'a str) -> Parsed<Self> {
        let mut opts = Self::default();
        for option in text.split(',') {
            match option {
                "match-case" if !opts.sensitive => opts.sensitive = true,
                "important" if !opts.important => opts.important = true,
                "third-party" | "~third-party" if opts.third_party.is_none() => {
                    opts.third_party = Some(!option.starts_with('~'));
                }
                _ if option.starts_with("domain=") && opts.domains.is_none() => {
                    let names = &option[7..];
                    if !names.split('|').all(|name| valid_domain(positive(name))) {
                        return Err("invalid domain option");
                    }
                    opts.domains = Some(names);
                }
                _ => {
                    let kind = Resource::parse(positive(option))
                        .ok_or("unknown, repeated or invalid option")?;
                    if (opts.include | opts.exclude) & kind.bit() != 0 {
                        return Err("repeated resource type");
                    }
                    if option.starts_with('~') {
                        opts.exclude |= kind.bit();
                    } else {
                        opts.include |= kind.bit();
                    }
                }
            }
        }
        Ok(opts)
    }

    fn accepts(&self, host: &str, third: bool, kind: Resource) -> bool {
        if self.exclude & kind.bit() != 0
            || (self.include != 0 && self.include & kind.bit() == 0)
            || self.third_party.is_some_and(|want| want != third)
        {
            return false;
        }
        let Some(names) = self.domains else { return true };
        let mut included = false;
        let mut best = None;
        for entry in names.split('|') {
            let allow = !entry.starts_with('~');
            included |= allow;
            let name = positive(entry);
            if host_matches(&name.to_ascii_lowercase(), host) {
                best = best.max(Some((name.len(), !allow)));
            }
        }
        best.map_or(!included, |(_, excluded)| !excluded)
    }
}

#[derive(Clone, Copy)]
enum Anchor {
    Anywhere,
    Start,
    Domain,
    ExactHost,
}

struct Rule<'a> {
    source: Source<'a>,
    pattern: &'a str,
    anchor: Anchor,
    end: bool,
    exception: bool,
    options: Options<'a>,
}

impl<'a> Rule<'a> {
    fn parse(source: Source<'a>) -> Parsed<Self> {
        let text = source.text;
        let mut fields = text.split_ascii_whitespace();
        let first = fields.next().unwrap_or_default();
        if first.parse::<std::net::IpAddr>().is_ok() && first != text {
            if !matches!(first, "0.0.0.0" | "127.0.0.1" | "::" | "::1") {
                return Err("unsupported hosts address");
            }
            let name = fields.next().ok_or("missing host")?;
            if !valid_domain(name) || fields.next().is_some_and(|s| !s.starts_with('#')) {
                return Err("invalid or multiple hosts");
            }
            return Ok(Self {
                source, pattern: name, anchor: Anchor::ExactHost, end: false,
                exception: false, options: Options::default(),
            });
        }
        let exception = text.starts_with("@@");
        let body = text.strip_prefix("@@").unwrap_or(text);
        if body.starts_with('/') && body.len() > 1
            && (body.ends_with('/') || body.contains("/$"))
        {
            return Err("regular expression");
        }
        if !body.is_ascii() || body.bytes().any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
            || body.contains(['\\', '#']) || body.starts_with("@@")
        {
            return Err("unsupported network syntax");
        }
        let (pattern, options) = match body.split_once('$') {
            Some((p, opts)) => (p, Options::parse(opts)?),
            None => (body, Options::default()),
        };
        let (anchor, pattern) = if let Some(p) = pattern.strip_prefix("||") {
            (Anchor::Domain, p)
        } else if let Some(p) = pattern.strip_prefix('|') {
            (Anchor::Start, p)
        } else {
            (Anchor::Anywhere, pattern)
        };
        let end = pattern.ends_with('|');
        let pattern = pattern.strip_suffix('|').unwrap_or(pattern);
        if pattern.contains('|') || (pattern.is_empty() && (!body.starts_with('$') || end)) {
            return Err("invalid anchor or empty pattern");
        }
        Ok(Self { source, pattern, anchor, end, exception, options })
    }

    fn matches(&self, address: &str, host: &str) -> bool {
        let test = |s: &str, anywhere| {
            glob(self.pattern.as_bytes(), s.as_bytes(), anywhere, self.end, self.options.sensitive)
        };
        match self.anchor {
            Anchor::ExactHost => self.pattern.eq_ignore_ascii_case(host.trim_end_matches('.')),
            Anchor::Anywhere => test(address, true),
            Anchor::Start => test(address, false),
            Anchor::Domain => {
                let Some((_, rest)) = address.split_once("://") else { return false };
                test(rest, false) || (!host.contains(':') && host.match_indices('.').any(|(i, _)| {
                    i + 1 < host.len() && rest.get(i + 1..).is_some_and(|s| test(s, false))
                }))
            }
        }
    }
}

// Only the latest star needs to grow. An unanchored search starts with an implicit star.
fn glob(p: &[u8], s: &[u8], anywhere: bool, end: bool, sensitive: bool) -> bool {
    let (mut i, mut j) = (0, 0);
    let mut star = anywhere.then_some((0, 0));
    loop {
        match (p.get(i), s.get(j)) {
            (None, _) if !end || j == s.len() => return true,
            (Some(b'*'), _) => {
                i += 1;
                star = Some((i, j));
            }
            (Some(b'^'), None) if i + 1 == p.len() => return true,
            (Some(&a), Some(&b)) if if a == b'^' {
                !b.is_ascii_alphanumeric() && !b"_-.%".contains(&b)
            } else {
                a == b || (!sensitive && a.eq_ignore_ascii_case(&b))
            } => {
                i += 1;
                j += 1;
            }
            _ => match star {
                Some((resume, consumed)) if consumed < s.len() => {
                    i = resume;
                    j = consumed + 1;
                    star = Some((resume, j));
                }
                _ => return false,
            },
        }
    }
}

// Index one required literal per rule. Prefer less crowded buckets over common suffixes.
fn key(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |n, b| (n << 8) | u64::from(b.to_ascii_lowercase()))
}

#[derive(Clone, Copy)]
struct Bucket {
    head: usize,
    count: usize,
}

fn literal<'a>(pattern: &'a str, buckets: &[Bucket]) -> &'a [u8] {
    let bytes = pattern.split(['*', '^']).max_by_key(|s| s.len()).unwrap_or("").as_bytes();
    if bytes.len() <= 8 {
        return bytes;
    }
    bytes.windows(8).min_by_key(|w| buckets[bucket(key(w))].count).unwrap_or_default()
}

const BUCKETS: usize = 65536;

fn bucket(key: u64) -> usize {
    (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 48) as usize
}

struct Entry<'a> {
    key: u64,
    next: usize,
    rule: Rule<'a>,
}

pub struct FilterList<'a> {
    entries: Vec<Entry<'a>>,
    buckets: Vec<Bucket>,
    lengths: [bool; 9],
    pub hidden: Vec<Hidden<'a>>,
    pub skipped: Vec<Skipped>,
}

fn append<T>(items: &mut Vec<T>, value: T, remaining: &mut usize) -> Result<(), ReadError> {
    if items.len() == items.capacity() {
        let extra = items.len().max(16).min(*remaining / size_of::<T>());
        if extra == 0 {
            return Err(ReadError::Limit(MAX_BYTES));
        }
        let old = items.capacity();
        items.try_reserve_exact(extra).map_err(|_| ReadError::Allocation)?;
        *remaining = remaining.checked_sub((items.capacity() - old) * size_of::<T>())
            .ok_or(ReadError::Limit(MAX_BYTES))?;
    }
    items.push(value);
    Ok(())
}

impl<'a> FilterList<'a> {
    pub fn read(input: &'a [u8], mut stop: impl FnMut() -> bool) -> Result<Self, ReadError> {
        if stop() {
            return Err(ReadError::Stopped);
        }
        let mut remaining = MAX_BYTES.checked_sub(input.len())
            .and_then(|n| n.checked_sub(BUCKETS * size_of::<Bucket>()))
            .ok_or(ReadError::Limit(MAX_BYTES))?;
        let mut buckets = Vec::new();
        buckets.try_reserve_exact(BUCKETS).map_err(|_| ReadError::Allocation)?;
        buckets.resize(BUCKETS, Bucket { head: usize::MAX, count: 0 });
        let mut list = Self {
            entries: Vec::new(), buckets, lengths: [false; 9],
            hidden: Vec::new(), skipped: Vec::new(),
        };
        let mut conditional = 0usize;
        let mut start = 0;
        let mut line = 0;
        let input = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
        for i in 0..=input.len() {
            if i % 4096 == 0 && stop() {
                return Err(ReadError::Stopped);
            }
            if i < input.len() && input[i] != b'\n' {
                continue;
            }
            line += 1;
            let raw = input[start..i].strip_suffix(b"\r").unwrap_or(&input[start..i]);
            start = i + 1;
            if line % 256 == 0 && stop() {
                return Err(ReadError::Stopped);
            }
            let directive = raw.trim_ascii_start();
            if raw.len() > 65536 && stop() {
                return Err(ReadError::Stopped);
            }
            if directive.starts_with(b"!#if") {
                conditional += 1;
            }
            let result = if conditional > 0 || directive.starts_with(b"!#") {
                if directive.starts_with(b"!#endif") {
                    conditional = conditional.saturating_sub(1);
                }
                Err("unsupported directive or conditional content")
            } else if raw.len() > 65536 {
                Err("line exceeds 65536 bytes")
            } else {
                match std::str::from_utf8(raw) {
                    Ok(text) => list.parse_line(Source { line, text: text.trim() }, &mut remaining)?,
                    Err(_) => Err("invalid UTF-8"),
                }
            };
            if let Err(reason) = result {
                append(&mut list.skipped, Skipped { line, reason }, &mut remaining)?;
            }
        }
        if stop() { Err(ReadError::Stopped) } else { Ok(list) }
    }

    fn parse_line(&mut self, source: Source<'a>, remaining: &mut usize)
        -> Result<Parsed<()>, ReadError>
    {
        let text = source.text;
        if text.is_empty() || text.starts_with('!') || text == "#" || text.starts_with("# ") {
            return Ok(Ok(()));
        }
        if text.contains('\r') {
            return Ok(Err("embedded carriage return"));
        }
        if text.starts_with('[') {
            return Ok(if text == "[Adblock]" || text == "[Adblock Plus]"
                || text.strip_prefix("[Adblock Plus ").and_then(|s| s.strip_suffix(']'))
                    .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
            {
                Ok(())
            } else {
                Err("unsupported header")
            });
        }
        if let Some((domains, rest)) = text.split_once('#') {
            let (exception, selector) = if let Some(selector) = rest.strip_prefix("@#") {
                (true, selector)
            } else if let Some(selector) = rest.strip_prefix('#') {
                (false, selector)
            } else if domains.contains(char::is_whitespace) {
                return self.add_rule(source, remaining);
            } else {
                return Ok(Err("unsupported element syntax"));
            };
            if selector.trim().is_empty() || selector.starts_with("+js(")
                || (!domains.is_empty() && !domains.split(',').all(|d| valid_domain(positive(d))))
            {
                return Ok(Err("invalid or unsupported element rule"));
            }
            append(&mut self.hidden, Hidden {
                line: source.line, domains, selector, exception,
            }, remaining)?;
            return Ok(Ok(()));
        }
        self.add_rule(source, remaining)
    }

    fn add_rule(&mut self, source: Source<'a>, remaining: &mut usize)
        -> Result<Parsed<()>, ReadError>
    {
        let rule = match Rule::parse(source) {
            Ok(rule) => rule,
            Err(reason) => return Ok(Err(reason)),
        };
        let token = literal(rule.pattern, &self.buckets);
        self.lengths[token.len()] = true;
        let key = key(token);
        let slot = &mut self.buckets[bucket(key)];
        append(&mut self.entries, Entry { key, next: slot.head, rule }, remaining)?;
        slot.head = self.entries.len() - 1;
        slot.count += 1;
        Ok(Ok(()))
    }

    /// WebSocket targets use the corresponding HTTP(S) transport address.
    pub fn decide(&self, request: &HttpUrl, document: &HttpUrl, kind: Resource) -> Decision<'a> {
        let mut address = request.display();
        if kind == Resource::WebSocket {
            address.replace_range(..4, "ws");
        }
        let third = !crate::cookies::one_site(request.parts(), document.parts());
        let mut winner = None;
        let mut visit = |token| {
            let mut index = self.buckets[bucket(token)].head;
            while let Some(entry) = self.entries.get(index) {
                index = entry.next;
                let r = &entry.rule;
                let rank = (r.options.important, r.exception, std::cmp::Reverse(r.source.line));
                if entry.key == token && winner.is_none_or(|(prev, _)| rank > prev)
                    && r.options.accepts(&document.host, third, kind)
                    && r.matches(&address, &request.host)
                {
                    winner = Some((rank, r.source));
                }
            }
        };
        if self.lengths[0] {
            visit(0);
        }
        for length in 1..=8 {
            if self.lengths[length] {
                for window in address.as_bytes().windows(length) {
                    visit(key(window));
                }
            }
        }
        match winner {
            Some(((_, true, _), source)) => Decision::Exception(source),
            Some((_, source)) => Decision::Refused(source),
            None => Decision::NoMatch,
        }
    }
}

#[cfg(test)]
#[path = "blocking_filter_list_tests.rs"]
mod tests;
