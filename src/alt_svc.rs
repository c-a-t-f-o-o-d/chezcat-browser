//! RFC 7838 field values and HTTP/2 ALTSVC payloads.
#![allow(dead_code)]
use crate::http_cache::{ows, token, Budget, Error, Result};
#[derive(Debug, Eq, PartialEq)]
pub struct Service {
    pub protocol: Vec<u8>,
    pub host: Option<String>,
    pub port: u16,
    pub max_age: u64,
    pub persist: bool,
}
impl Service {
    pub fn remaining(&self, age: u64, network_changed: bool) -> u64 {
        if network_changed && !self.persist {
            0
        } else {
            self.max_age.saturating_sub(age)
        }
    }
}
#[derive(Debug, Eq, PartialEq)]
pub enum Advertisement {
    Clear,
    Services(Vec<Service>),
}
fn split(value: &str, sep: char) -> Result<Vec<&str>> {
    let (mut quoted, mut escape, mut start) = (false, false, 0);
    let mut out = vec![];
    for (i, c) in value.char_indices() {
        if c.is_ascii_control() && c != '\t' {
            return Err(Error::Syntax);
        }
        if escape {
            escape = false
        } else if quoted && c == '\\' {
            escape = true
        } else if c == '"' {
            quoted = !quoted
        } else if !quoted && c == sep {
            out.push(ows(&value[start..i]));
            start = i + 1
        }
    }
    if quoted {
        return Err(Error::Syntax);
    }
    out.push(ows(&value[start..]));
    Ok(out)
}
fn unquote(v: &str) -> Result<String> {
    let inner = v
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .ok_or(Error::Syntax)?;
    let mut s = String::new();
    let mut chars = inner.chars();
    while let Some(mut c) = chars.next() {
        if c == '"' {
            return Err(Error::Syntax);
        }
        if c == '\\' {
            c = chars.next().ok_or(Error::Syntax)?
        }
        s.push(c)
    }
    Ok(s)
}
fn protocol(v: &str) -> Result<Vec<u8>> {
    if !token(v) {
        return Err(Error::Syntax);
    }
    let mut out = vec![];
    let mut chars = v.chars();
    while let Some(ch) = chars.next() {
        if ch == '%' {
            let mut digit = || {
                chars
                    .next()
                    .and_then(|v| v.to_digit(16))
                    .ok_or(Error::Syntax)
            };
            out.push((digit()? * 16 + digit()?) as u8)
        } else {
            out.push(ch as u8)
        }
    }
    if out.len() > 255 {
        return Err(Error::Syntax);
    }
    Ok(out)
}
pub fn parse(value: &str, max: usize, b: &mut Budget<'_>) -> Result<Advertisement> {
    b.spend(value.len().saturating_add(1))?;
    if ows(value) == "clear" {
        return Ok(Advertisement::Clear);
    }
    let mut list = vec![];
    for item in split(value, ',')?.into_iter().filter(|v| !v.is_empty()) {
        b.spend(1)?;
        if list.len() >= max {
            return Err(Error::Limit);
        }
        let parts = split(item, ';')?;
        let (id, a) = parts[0].split_once('=').ok_or(Error::Syntax)?;
        let authority = unquote(ows(a))?;
        let (host, port) = authority.rsplit_once(':').ok_or(Error::Syntax)?;
        if !port.bytes().all(|c| c.is_ascii_digit())
            || host
                .bytes()
                .any(|x| !x.is_ascii_graphic() || b"/?#@\\\"".contains(&x))
        {
            return Err(Error::Syntax);
        }
        if host.starts_with('[') {
            host.strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .and_then(|s| s.parse::<std::net::Ipv6Addr>().ok())
                .ok_or(Error::Syntax)?;
        } else if host.contains([':', '[', ']']) {
            return Err(Error::Syntax);
        }
        let mut service = Service {
            protocol: protocol(ows(id))?,
            host: (!host.is_empty()).then(|| host.to_ascii_lowercase()),
            port: port.parse().map_err(|_| Error::Syntax)?,
            max_age: 86400,
            persist: false,
        };
        for p in &parts[1..] {
            let (k, v) = p.split_once('=').ok_or(Error::Syntax)?;
            let k = ows(k);
            let v = ows(v);
            if !token(k) {
                return Err(Error::Syntax);
            }
            let v = if token(v) { v.to_owned() } else { unquote(v)? };
            if k.eq_ignore_ascii_case("ma") {
                if !v.bytes().all(|x| x.is_ascii_digit()) {
                    return Err(Error::Syntax);
                }
                service.max_age = v.parse().map_err(|_| Error::Syntax)?
            } else if k.eq_ignore_ascii_case("persist") {
                service.persist = v == "1"
            }
        }
        list.push(service)
    }
    if list.is_empty() {
        return Err(Error::Syntax);
    }
    Ok(Advertisement::Services(list))
}
pub fn frame(
    stream: u32,
    payload: &[u8],
    max: usize,
    b: &mut Budget<'_>,
) -> Result<Option<(Option<String>, Advertisement)>> {
    b.spend(payload.len())?;
    let (n, body) = payload.split_at_checked(2).ok_or(Error::Syntax)?;
    let len = u16::from_be_bytes([n[0], n[1]]) as usize;
    let (origin, data) = body.split_at_checked(len).ok_or(Error::Syntax)?;
    if (stream == 0) == origin.is_empty() {
        return Ok(None);
    }
    let origin = std::str::from_utf8(origin).map_err(|_| Error::Syntax)?;
    let alt = parse(
        std::str::from_utf8(data).map_err(|_| Error::Syntax)?,
        max,
        b,
    )?;
    Ok(Some(((!origin.is_empty()).then(|| origin.into()), alt)))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            work: 1024,
            stop: &|| false,
        }
    }
    #[test]
    fn alternatives_and_freshness() {
        let Advertisement::Services(s) = parse(
            r#"h2=":8000"; ma=60; persist=1, h%33="[::1]:443""#,
            2,
            &mut b(),
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(s[0].remaining(10, true), 50);
        assert_eq!(s[1].protocol, b"h3");
        assert_eq!(s[1].remaining(1, true), 0);
        assert_eq!(parse("clear", 1, &mut b()), Ok(Advertisement::Clear));
        for s in ["h3=:443", "x=\"host:65536\"", "x=\"a@b:2\"", "%zz=\":9\""] {
            assert_eq!(parse(s, 1, &mut b()), Err(Error::Syntax))
        }
    }
    #[test]
    fn frame_origin_rules() {
        assert_eq!(frame(0, b"\0\0clear", 3, &mut b()), Ok(None));
        assert_eq!(
            frame(3, b"\0\0clear", 3, &mut b()),
            Ok(Some((None, Advertisement::Clear)))
        );
        assert_eq!(frame(0, b"\0\x10x", 3, &mut b()), Err(Error::Syntax));
        assert_eq!(parse("h3=\":9\"", 0, &mut b()), Err(Error::Limit))
    }
}
