//! HTTP authentication over parsed fields. Callers supply NFC credentials,
//! canonical request targets, fresh client nonces, and hash implementations.
#![allow(dead_code)]
#[path = "http_auth_md5.rs"]
pub mod legacy;
#[cfg(test)]
#[path = "http_auth_tests.rs"]
mod tests;
use crate::http_cache::{ows, token};
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Syntax,
    Duplicate,
    Unsupported,
    Limit,
    Cancelled,
    Count,
    Proof,
    Hash,
    Invalid,
}
pub type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub remaining: usize,
    pub stop: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    fn take(&mut self, n: usize) -> Result<()> {
        if (self.stop)() {
            return Err(Error::Cancelled);
        }
        self.remaining = self.remaining.checked_sub(n).ok_or(Error::Limit)?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    Origin,
    Proxy,
}
impl Side {
    pub fn challenge(status: u16) -> Option<Self> {
        match status {
            401 => Some(Self::Origin),
            407 => Some(Self::Proxy),
            _ => None,
        }
    }
    pub fn names(self) -> [&'static str; 3] {
        match self {
            Self::Origin => ["WWW-Authenticate", "Authorization", "Authentication-Info"],
            Self::Proxy => [
                "Proxy-Authenticate",
                "Proxy-Authorization",
                "Proxy-Authentication-Info",
            ],
        }
    }
}
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Challenge {
    pub scheme: String,
    pub token68: Option<String>,
    pub params: BTreeMap<String, String>,
}
impl Challenge {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.params.get(name).map(String::as_str)
    }
    fn required(&self, name: &str) -> Result<&str> {
        self.get(name).ok_or(Error::Invalid)
    }
    fn flag(&self, name: &str) -> Result<bool> {
        match self.get(name) {
            None => Ok(false),
            Some(v) if v.eq_ignore_ascii_case("true") => Ok(true),
            Some(v) if v.eq_ignore_ascii_case("false") => Ok(false),
            _ => Err(Error::Invalid),
        }
    }
    fn charset(&self) -> Result<()> {
        if self
            .get("charset")
            .is_some_and(|v| !v.eq_ignore_ascii_case("utf-8"))
        {
            return Err(Error::Unsupported);
        }
        Ok(())
    }
}
fn safe(c: char) -> bool {
    !c.is_ascii_control()
}
fn param(c: &mut Challenge, s: &str) -> Result<()> {
    let (name, v) = s.split_once('=').ok_or(Error::Syntax)?;
    let name = ows(name).to_ascii_lowercase();
    let v = ows(v);
    if !token(&name) || c.token68.is_some() {
        return Err(Error::Syntax);
    }
    let value = if let Some(inner) = v.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        let mut out = String::new();
        let mut chars = inner.chars();
        while let Some(mut ch) = chars.next() {
            if ch == '"' {
                return Err(Error::Syntax);
            }
            if ch == '\\' {
                ch = chars.next().ok_or(Error::Syntax)?
            }
            if !safe(ch) && ch != '\t' {
                return Err(Error::Syntax);
            }
            out.push(ch)
        }
        out
    } else if token(v) {
        v.into()
    } else {
        return Err(Error::Syntax);
    };
    if c.params.insert(name, value).is_some() {
        return Err(Error::Duplicate);
    }
    Ok(())
}
fn pieces<'a>(s: &'a str, b: &mut Budget<'_>) -> Result<Vec<&'a str>> {
    b.take(s.len().saturating_add(1))?;
    let (mut quoted, mut escaped, mut start) = (false, false, 0);
    let mut list = vec![];
    for (i, ch) in s.char_indices() {
        if !safe(ch) && ch != '\t' {
            return Err(Error::Syntax);
        }
        if escaped {
            escaped = false;
            continue;
        }
        if quoted && ch == '\\' {
            escaped = true
        } else if ch == '"' {
            quoted = !quoted
        } else if !quoted && ch == ',' {
            list.push(ows(&s[start..i]));
            start = i + 1;
        }
    }
    if quoted {
        return Err(Error::Syntax);
    }
    list.push(ows(&s[start..]));
    Ok(list)
}
fn is68(s: &str) -> bool {
    let v = s.trim_end_matches('=');
    !v.is_empty()
        && v.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._~+/".contains(&c))
}
pub fn parse(fields: &[&str], b: &mut Budget<'_>) -> Result<Vec<Challenge>> {
    let mut out: Vec<Challenge> = vec![];
    b.take(1)?;
    for s in fields {
        for piece in pieces(s, b)?.into_iter().filter(|p| !p.is_empty()) {
            b.take(1)?;
            if piece.split_once('=').is_some_and(|(k, _)| token(ows(k))) {
                param(out.last_mut().ok_or(Error::Syntax)?, piece)?;
                continue;
            }
            let (scheme, tail) = piece.split_once(' ').unwrap_or((piece, ""));
            if !token(scheme) {
                return Err(Error::Syntax);
            }
            let mut ch = Challenge {
                scheme: scheme.to_ascii_lowercase(),
                ..Challenge::default()
            };
            let rest = tail.trim_start_matches(' ');
            if !rest.is_empty() {
                if is68(rest) {
                    ch.token68 = Some(rest.into())
                } else {
                    param(&mut ch, rest)?
                }
            }
            out.push(ch)
        }
    }
    if out.is_empty() {
        return Err(Error::Syntax);
    }
    Ok(out)
}
pub fn credentials(s: &str, b: &mut Budget<'_>) -> Result<Challenge> {
    let mut list = parse(&[s], b)?;
    if list.len() != 1 {
        return Err(Error::Syntax);
    }
    let c = list.pop().ok_or(Error::Syntax)?;
    if c.get("username").is_some() && c.get("username*").is_some() {
        return Err(Error::Invalid);
    }
    if c.scheme == "basic" && c.token68.is_none() || c.scheme == "digest" && c.token68.is_some() {
        return Err(Error::Invalid);
    }
    Ok(c)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Algorithm {
    Md5,
    Sha256,
    Sha512_256,
}
impl Algorithm {
    fn parse(name: &str) -> Result<(Self, bool)> {
        let name = name.to_ascii_lowercase();
        let base = name.strip_suffix("-sess");
        let a = match base.unwrap_or(&name) {
            "md5" => Self::Md5,
            "sha-256" => Self::Sha256,
            "sha-512-256" => Self::Sha512_256,
            _ => return Err(Error::Unsupported),
        };
        Ok((a, base.is_some()))
    }
    fn name(self) -> &'static str {
        match self {
            Self::Md5 => "MD5",
            Self::Sha256 => "SHA-256",
            Self::Sha512_256 => "SHA-512-256",
        }
    }
}
pub trait Hashes {
    fn hash(&self, a: Algorithm, bytes: &[u8]) -> Result<Vec<u8>>;
}
fn hex(input: &[u8]) -> String {
    input.iter().map(|b| format!("{b:02x}")).collect()
}
fn hash(h: &dyn Hashes, a: Algorithm, data: &[u8], b: &mut Budget<'_>) -> Result<String> {
    b.take(data.len().saturating_add(1))?;
    let out = h.hash(a, data)?;
    if out.len() != if a == Algorithm::Md5 { 16 } else { 32 } {
        return Err(Error::Hash);
    }
    Ok(hex(&out))
}
fn qop(c: &Challenge, entity: bool) -> Result<Option<&'static str>> {
    let Some(list) = c.get("qop") else {
        return Ok(None);
    };
    let has = |n: &str| list.split(',').any(|v| ows(v).eq_ignore_ascii_case(n));
    if entity && has("auth-int") {
        Ok(Some("auth-int"))
    } else if has("auth") {
        Ok(Some("auth"))
    } else {
        Err(Error::Unsupported)
    }
}
pub fn strongest<'a>(
    list: &'a [Challenge],
    entity: bool,
    supported: impl Fn(Algorithm) -> bool,
    b: &mut Budget<'_>,
) -> Result<&'a Challenge> {
    let mut best = None;
    for c in list {
        b.take(1)?;
        if c.get("realm").is_none() || c.charset().is_err() || c.token68.is_some() {
            continue;
        }
        let score = match c.scheme.as_str() {
            "basic" => 0,
            "digest"
                if c.get("nonce").is_some_and(|v| !v.is_empty())
                    && c.flag("stale").is_ok()
                    && c.flag("userhash").is_ok() =>
            {
                let Ok((a, sess)) = Algorithm::parse(c.get("algorithm").unwrap_or("MD5")) else {
                    continue;
                };
                if !supported(a) {
                    continue;
                }
                let Ok(q) = qop(c, entity) else { continue };
                1 + 8 * (a as u8)
                    + u8::from(sess)
                    + match q {
                        Some("auth-int") => 4,
                        Some(_) => 2,
                        None => 0,
                    }
            }
            _ => continue,
        };
        if best.is_none_or(|(n, _)| score > n) {
            best = Some((score, c))
        }
    }
    best.map(|(_, c)| c).ok_or(Error::Unsupported)
}
pub struct Login<'a> {
    pub username: &'a str,
    pub password: &'a str,
}
fn validate(login: &Login<'_>, b: &mut Budget<'_>) -> Result<()> {
    b.take(login.username.len())?;
    b.take(login.password.len())?;
    if login.username.contains(':')
        || !login
            .username
            .chars()
            .chain(login.password.chars())
            .all(safe)
    {
        return Err(Error::Invalid);
    }
    Ok(())
}
pub fn basic(c: &Challenge, login: Login<'_>, b: &mut Budget<'_>) -> Result<String> {
    if c.scheme != "basic" {
        return Err(Error::Invalid);
    }
    c.required("realm")?;
    c.charset()?;
    validate(&login, b)?;
    let raw = format!("{}:{}", login.username, login.password);
    let alpha = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::from("Basic ");
    for chunk in raw.as_bytes().chunks(3) {
        b.take(4)?;
        let n = chunk.iter().fold(0u32, |n, &x| n << 8 | u32::from(x)) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            out.push(if i > chunk.len() {
                '='
            } else {
                alpha[((n >> (18 - 6 * i)) & 63) as usize] as char
            })
        }
    }
    Ok(out)
}
fn quote(s: &str) -> Result<String> {
    if !s.chars().all(safe) {
        return Err(Error::Invalid);
    }
    Ok(format!(
        "\"{}\"",
        s.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}
fn extended(s: &str) -> String {
    let mut value = String::from("UTF-8''");
    for c in s.bytes() {
        if c.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&c) {
            value.push(c as char)
        } else {
            value.push_str(&format!("%{c:02X}"))
        }
    }
    value
}
/// Use one counter per protection space, user and server nonce.
#[derive(Default)]
pub struct Nonce {
    value: String,
    count: u32,
}
impl Nonce {
    pub fn next(&self, c: &Challenge) -> Result<u32> {
        let value = c.required("nonce")?;
        if value.is_empty() {
            return Err(Error::Invalid);
        }
        if value == self.value {
            self.count.checked_add(1).ok_or(Error::Count)
        } else {
            Ok(1)
        }
    }
    pub fn stale(&self, c: &Challenge) -> Result<bool> {
        Ok(c.flag("stale")? && c.required("nonce")? != self.value)
    }
    pub fn rotate(&mut self, next: String) {
        if self.value != next {
            self.value = next;
            self.count = 0
        }
    }
}
pub struct Request<'a> {
    pub method: &'a str,
    pub uri: &'a str,
    pub entity: Option<&'a [u8]>,
    pub cnonce: &'a str,
    pub userhash: bool,
}
pub struct Proof {
    algorithm: Algorithm,
    a1: String,
    uri: String,
    qop: Option<&'static str>,
    nonce: String,
    cnonce: String,
    nc: String,
}
impl Proof {
    fn response(
        &self,
        h: &dyn Hashes,
        method: &str,
        body: Option<&[u8]>,
        b: &mut Budget<'_>,
    ) -> Result<String> {
        let a = self.algorithm;
        let mut a2 = format!("{}:{}", method, self.uri);
        if self.qop == Some("auth-int") {
            a2.push(':');
            a2.push_str(&hash(h, a, body.ok_or(Error::Invalid)?, b)?)
        }
        let ha2 = hash(h, a, a2.as_bytes(), b)?;
        let tail = match self.qop {
            Some(q) => format!("{}:{}:{}:{}:{}", self.nonce, self.nc, self.cnonce, q, ha2),
            None => format!("{}:{}", self.nonce, ha2),
        };
        hash(h, a, format!("{}:{}", self.a1, tail).as_bytes(), b)
    }
    /// Require a server proof before accepting a new nonce.
    pub fn verify(
        &self,
        fields: &[&str],
        entity: Option<&[u8]>,
        h: &dyn Hashes,
        b: &mut Budget<'_>,
    ) -> Result<Option<String>> {
        let mut info = Challenge::default();
        for s in fields {
            for p in pieces(s, b)? {
                if !p.is_empty() {
                    param(&mut info, p)?
                }
            }
        }
        if self.qop != info.get("qop")
            || self.qop.is_some()
                && (info.get("cnonce") != Some(&self.cnonce) || info.get("nc") != Some(&self.nc))
        {
            return Err(Error::Proof);
        }
        let want = self.response(h, "", entity, b)?;
        let actual = info.get("rspauth").ok_or(Error::Proof)?;
        if actual.len() != want.len()
            || actual
                .bytes()
                .zip(want.bytes())
                .fold(0u8, |diff, (x, y)| diff | (x ^ y))
                != 0
        {
            return Err(Error::Proof);
        }
        if info.get("nextnonce") == Some("") {
            return Err(Error::Invalid);
        }
        Ok(info.params.remove("nextnonce"))
    }
}
pub fn digest(
    c: &Challenge,
    login: Login<'_>,
    r: Request<'_>,
    counter: &mut Nonce,
    h: &dyn Hashes,
    b: &mut Budget<'_>,
) -> Result<(String, Proof)> {
    validate(&login, b)?;
    c.charset()?;
    for s in [r.method, r.uri, r.cnonce] {
        b.take(s.len())?
    }
    if c.scheme != "digest" || !token(r.method) || r.uri.is_empty() {
        return Err(Error::Invalid);
    }
    let realm = c.required("realm")?;
    let nonce = c.required("nonce")?;
    let count = counter.next(c)?;
    let (algorithm, sess) = Algorithm::parse(c.get("algorithm").unwrap_or("MD5"))?;
    let q = qop(c, r.entity.is_some())?;
    if (sess || q.is_some()) && r.cnonce.is_empty() {
        return Err(Error::Invalid);
    }
    let username = login.username;
    let userhash = c.flag("userhash")? && r.userhash;
    let sum = |s: &str, b: &mut Budget<'_>| hash(h, algorithm, s.as_bytes(), b);
    let mut a1 = sum(&format!("{}:{}:{}", username, realm, login.password), b)?;
    if sess {
        a1 = sum(&format!("{}:{}:{}", a1, nonce, r.cnonce), b)?
    }
    let proof = Proof {
        algorithm,
        a1,
        uri: r.uri.into(),
        qop: q,
        nonce: nonce.into(),
        cnonce: r.cnonce.into(),
        nc: format!("{count:08x}"),
    };
    let result = proof.response(h, r.method, r.entity, b)?;
    let identity = if userhash {
        format!(
            "username={}",
            quote(&sum(&format!("{username}:{realm}"), b)?)?
        )
    } else if !username.is_ascii() {
        format!("username*={}", extended(username))
    } else {
        format!("username={}", quote(username)?)
    };
    let mut header = format!(
        "Digest {identity}, realm={}, nonce={}, uri={}, algorithm={}{}, response={}",
        quote(realm)?,
        quote(nonce)?,
        quote(r.uri)?,
        algorithm.name(),
        if sess { "-sess" } else { "" },
        quote(&result)?
    );
    if let Some(q) = q {
        header.push_str(&format!(", qop={q}, nc={}", proof.nc))
    }
    if sess || q.is_some() {
        header.push_str(&format!(", cnonce={}", quote(r.cnonce)?))
    }
    if let Some(s) = c.get("opaque") {
        header.push_str(&format!(", opaque={}", quote(s)?))
    }
    if c.get("userhash").is_some() {
        header.push_str(if userhash {
            ", userhash=true"
        } else {
            ", userhash=false"
        })
    }
    b.take(header.len())?;
    counter.value = nonce.into();
    counter.count = count;
    Ok((header, proof))
}
#[derive(PartialEq, Eq)]
pub struct Space {
    pub side: Side,
    pub scheme: String,
    pub authority: String,
    pub realm: String,
}
impl Space {
    /// Digest prefixes are canonical absolute references resolved by the caller.
    pub fn covers(
        &self,
        target: &Space,
        base_path: &str,
        path: &str,
        absolute: &str,
        prefixes: &[&str],
        b: &mut Budget<'_>,
    ) -> Result<bool> {
        b.take(1)?;
        if self != target {
            return Ok(false);
        }
        if self.side == Side::Proxy {
            return Ok(true);
        }
        if self.scheme == "basic" {
            return Ok(path.starts_with(
                base_path
                    .rsplit_once('/')
                    .map_or("/", |(d, _)| &base_path[..=d.len()]),
            ));
        }
        if prefixes.is_empty() {
            return Ok(true);
        }
        for prefix in prefixes {
            b.take(prefix.len())?;
            if !prefix.is_empty() && absolute.starts_with(prefix) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
