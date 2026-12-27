//! HTTP/1.1 opening handshake for a caller-approved target and origin.

use super::{Client, Error, Limits, Result};
use crate::{csp::base64, random::sha1::sha1};
use std::collections::HashSet;

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

pub struct Request<'a> {
    pub authority: &'a str,
    pub target: &'a str,
    pub origin: &'a str,
    pub protocols: &'a [&'a str],
}

pub struct Handshake<'a> {
    limits: Limits,
    protocols: &'a [&'a str],
    accept: String,
    head: Vec<u8>,
    finished: bool,
}

fn token(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| {
        b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_\x60|~".contains(&b)
    })
}

fn authority(value: &str) -> bool {
    let port = if let Some(rest) = value.strip_prefix('[') {
        let Some((host, rest)) = rest.split_once(']') else { return false };
        if host.parse::<std::net::Ipv6Addr>().is_err() { return false; }
        if rest.is_empty() { return true; }
        let Some(port) = rest.strip_prefix(':') else { return false };
        port
    } else {
        let (host, port) = value.split_once(':').map_or((value, None), |(h, p)| (h, Some(p)));
        if host.len() > 253 || !host.strip_suffix('.').unwrap_or(host).split('.').all(|label| {
            !label.is_empty() && label.len() <= 63 && !label.starts_with('-') && !label.ends_with('-')
                && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }) {
            return false;
        }
        let Some(port) = port else { return true };
        port
    };
    port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok()
}

fn resource(value: &str, stop: &mut impl FnMut() -> bool) -> Result<()> {
    if !value.starts_with('/') { return Err(Error::Request); }
    let mut escape = 0;
    for (i, b) in value.bytes().enumerate() {
        if i % 4096 == 0 && stop() { return Err(Error::Cancelled); }
        if escape != 0 {
            if !b.is_ascii_hexdigit() { return Err(Error::Request); }
            escape -= 1;
        } else if b == b'%' {
            escape = 2;
        } else if !b.is_ascii_alphanumeric() && !b"-._~!$&'()*+,;=:@/?".contains(&b) {
            return Err(Error::Request);
        }
    }
    if escape != 0 { return Err(Error::Request); }
    Ok(())
}

fn append(out: &mut Vec<u8>, maximum: usize, value: &str) -> Result<()> {
    if value.len() > maximum.saturating_sub(out.len()) { return Err(Error::Limit); }
    out.try_reserve(value.len()).map_err(|_| Error::Limit)?;
    out.extend_from_slice(value.as_bytes());
    Ok(())
}

impl<'a> Handshake<'a> {
    /// Supply fresh, cryptographically random bytes for every request.
    /// The caller must check URL, origin policy, and transport security first.
    pub fn start(request: Request<'a>, limits: Limits, mut random: impl FnMut(&mut [u8]) -> bool,
        mut stop: impl FnMut() -> bool) -> Result<(Self, Vec<u8>)>
    {
        if stop() { return Err(Error::Cancelled); }
        let Request { authority: host, target, origin, protocols } = request;
        let max = limits.handshake.min(limits.output);
        if host.len() > max || target.len() > max || origin.len() > max
            || protocols.len() > limits.protocols.min(max)
        {
            return Err(Error::Limit);
        }
        if !authority(host) || (origin != "null" && !origin.strip_prefix("https://")
            .or_else(|| origin.strip_prefix("http://")).is_some_and(authority))
        {
            return Err(Error::Request);
        }
        resource(target, &mut stop)?;
        let mut out = Vec::new();
        for part in [
            "GET ", target, " HTTP/1.1\r\nHost: ", host,
            "\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nOrigin: ", origin, "\r\n",
        ] {
            append(&mut out, max, part)?;
        }
        let mut unique = HashSet::new();
        for (i, &p) in protocols.iter().enumerate() {
            if stop() { return Err(Error::Cancelled); }
            append(&mut out, max, if i == 0 { "Sec-WebSocket-Protocol: " } else { ", " })?;
            append(&mut out, max, p)?;
            unique.try_reserve(1).map_err(|_| Error::Limit)?;
            if !token(p) || !unique.insert(p) { return Err(Error::Subprotocol); }
        }
        if !protocols.is_empty() { append(&mut out, max, "\r\n")?; }
        let mut nonce = [0; 16];
        if !random(&mut nonce) { return Err(Error::Random); }
        let key = base64(&nonce);
        for part in ["Sec-WebSocket-Key: ", &key, "\r\nSec-WebSocket-Version: 13\r\n\r\n"] {
            append(&mut out, max, part)?;
        }
        let digest = sha1((key + GUID).as_bytes()).map_err(|_| Error::Handshake)?;
        Ok((Self { protocols, limits, accept: base64(&digest), head: Vec::new(), finished: false }, out))
    }

    /// Consume only the response head. The next byte belongs to framing.
    pub fn receive(&mut self, input: &mut &[u8], mut stop: impl FnMut() -> bool)
        -> Result<Option<Client>>
    {
        if self.finished { return Err(Error::Closed); }
        self.finished = true;
        if stop() { return Err(Error::Cancelled); }
        while let Some((&b, rest)) = input.split_first() {
            if self.head.len() >= self.limits.handshake { return Err(Error::Limit); }
            if self.head.len() % 4096 == 0 && stop() { return Err(Error::Cancelled); }
            let cr = self.head.last() == Some(&b'\r');
            if cr != (b == b'\n') || !(matches!(b, b'\t' | b'\r' | b'\n') || (32..=126).contains(&b)) {
                return Err(Error::Handshake);
            }
            self.head.try_reserve(1).map_err(|_| Error::Limit)?;
            self.head.push(b);
            *input = rest;
            if self.head.ends_with(b"\r\n\r\n") {
                let selected = self.validate(&mut stop)?;
                return Ok(Some(Client::new(self.limits, selected)));
            }
        }
        self.finished = false;
        Ok(None)
    }

    pub fn finish(&mut self) -> Result<()> {
        if self.finished { return Err(Error::Closed); }
        self.finished = true;
        Err(Error::Truncated)
    }

    fn validate(&self, stop: &mut impl FnMut() -> bool) -> Result<Option<String>> {
        let text = std::str::from_utf8(&self.head).map_err(|_| Error::Handshake)?;
        let mut lines = text.trim_end_matches("\r\n").split("\r\n");
        let status = lines.next().and_then(|s| s.strip_prefix("HTTP/1.1 ")).ok_or(Error::Handshake)?;
        let (code, _) = status.split_once(' ').ok_or(Error::Handshake)?;
        if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Handshake);
        }
        if code != "101" { return Err(Error::Status(code.parse().map_err(|_| Error::Handshake)?)); }
        let mut upgrade = false;
        let mut connection = false;
        let mut accept = false;
        let mut selected = None;
        for (i, line) in lines.enumerate() {
            if stop() { return Err(Error::Cancelled); }
            if i >= self.limits.headers { return Err(Error::Limit); }
            let (name, value) = line.split_once(':').ok_or(Error::Handshake)?;
            if !token(name) { return Err(Error::Handshake); }
            let value = value.trim_matches([' ', '\t']);
            if name.eq_ignore_ascii_case("upgrade") {
                if upgrade || !value.eq_ignore_ascii_case("websocket") { return Err(Error::Handshake); }
                upgrade = true;
            } else if name.eq_ignore_ascii_case("connection") {
                for t in value.split(',') {
                    let t = t.trim_matches([' ', '\t']);
                    if !token(t) || t.eq_ignore_ascii_case("close") { return Err(Error::Handshake); }
                    connection |= t.eq_ignore_ascii_case("upgrade");
                }
            } else if name.eq_ignore_ascii_case("sec-websocket-accept") {
                if accept || value != self.accept { return Err(Error::Handshake); }
                accept = true;
            } else if name.eq_ignore_ascii_case("sec-websocket-protocol") {
                if selected.is_some() || !self.protocols.contains(&value) {
                    return Err(Error::Subprotocol);
                }
                selected = Some(value.to_owned());
            } else if name.eq_ignore_ascii_case("sec-websocket-extensions") {
                return Err(Error::Extension);
            } else if name.eq_ignore_ascii_case("content-length")
                || name.eq_ignore_ascii_case("transfer-encoding")
            {
                return Err(Error::Handshake);
            }
        }
        if !(upgrade && connection && accept) { return Err(Error::Handshake); }
        if !self.protocols.is_empty() && selected.is_none() { return Err(Error::Subprotocol); }
        Ok(selected)
    }
}
