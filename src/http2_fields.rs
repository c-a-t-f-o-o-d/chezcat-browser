//! HTTP message constraints applied after HPACK, before delivery.
use crate::hpack::Field;

fn token(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

fn valid_target(path: &[u8]) -> bool {
    for (i, &b) in path.iter().enumerate() {
        if b == b'%' {
            if !path.get(i + 1..i + 3).is_some_and(|pair| pair.iter().all(u8::is_ascii_hexdigit)) {
                return false;
            }
        } else if !b.is_ascii_alphanumeric() && !b"-._~!$&'()*+,;=:@/?".contains(&b) {
            return false;
        }
    }
    true
}

fn valid_authority(bytes: &[u8], require_port: bool) -> bool {
    let Ok(value) = std::str::from_utf8(bytes) else { return false };
    let port = if let Some(rest) = value.strip_prefix('[') {
        let Some((address, suffix)) = rest.split_once(']') else { return false };
        if address.parse::<std::net::Ipv6Addr>().is_err() { return false; }
        if suffix.is_empty() { None } else if let Some(p) = suffix.strip_prefix(':') {
            Some(p)
        } else { return false; }
    } else {
        let (host, port) = value.split_once(':').map_or((value, None), |(h, p)| (h, Some(p)));
        if host.len() > 253 || !host.strip_suffix('.').unwrap_or(host).split('.').all(|label| {
            !label.is_empty() && label.len() <= 63 && !label.starts_with('-') && !label.ends_with('-')
                && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }) {
            return false;
        }
        port
    };
    match port {
        Some(p) => p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u16>().is_ok(),
        None => !require_port,
    }
}

#[derive(Default)]
pub(super) struct Message<'a> {
    pub method: Option<&'a [u8]>,
    pub scheme: Option<&'a [u8]>,
    pub authority: Option<&'a [u8]>,
    pub status: Option<u16>,
    pub length: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section { Request, Response, Trailers }

pub(super) fn validate(fields: &[Field], kind: Section) -> Option<Message<'_>> {
    let mut info = Message::default();
    let mut regular = false;
    let mut path = None;
    let mut host = None;
    for field in fields {
        let name = field.name.as_slice();
        let value = field.value.as_slice();
        if value.iter().any(|&b| (b < 32 && b != 9) || b == 127)
            || matches!(value.first(), Some(b' ' | b'\t'))
            || matches!(value.last(), Some(b' ' | b'\t'))
        {
            return None;
        }
        if name.starts_with(b":") {
            if regular || value.is_empty() { return None; }
            match (kind, name) {
                (Section::Request, b":method") if info.method.is_none() => info.method = Some(value),
                (Section::Request, b":scheme") if info.scheme.is_none() => info.scheme = Some(value),
                (Section::Request, b":path") if path.is_none() => path = Some(value),
                (Section::Request, b":authority") if info.authority.is_none() => info.authority = Some(value),
                (Section::Response, b":status") if info.status.is_none() => {
                    if value.len() != 3 || !value.iter().all(u8::is_ascii_digit) { return None; }
                    let status = std::str::from_utf8(value).ok()?.parse().ok()?;
                    if !(100..=599).contains(&status) || status == 101 { return None; }
                    info.status = Some(status);
                }
                _ => return None,
            }
            continue;
        }
        regular = true;
        if name.is_empty() || !name.iter().all(|&b| token(b) && !b.is_ascii_uppercase()) {
            return None;
        }
        match name {
            b"connection" | b"proxy-connection" | b"keep-alive" | b"transfer-encoding"
            | b"upgrade" | b"http2-settings" => return None,
            b"te" if kind != Section::Request || !value.eq_ignore_ascii_case(b"trailers") => return None,
            b"content-length" => {
                if kind == Section::Trailers || info.length.is_some()
                    || !value.iter().all(u8::is_ascii_digit) { return None; }
                info.length = Some(std::str::from_utf8(value).ok()?.parse().ok()?);
            }
            b"host" => {
                if kind != Section::Request || host.is_some() { return None; }
                host = Some(value);
            }
            b"authorization" | b"proxy-authorization" | b"content-encoding" | b"content-type"
            | b"content-range" | b"trailer" if kind == Section::Trailers => return None,
            _ => {}
        }
    }
    match kind {
        Section::Request => {
            let method = info.method?;
            let authority = info.authority?;
            let connect = method == b"CONNECT";
            if !method.iter().copied().all(token) || !valid_authority(authority, connect)
                || host.is_some_and(|h: &[u8]| !authority.eq_ignore_ascii_case(h))
            {
                return None;
            }
            if connect {
                if info.scheme.is_some() || path.is_some() || info.length.is_some() { return None; }
            } else {
                let path = path?;
                if !matches!(info.scheme?, b"http" | b"https")
                    || !(path.starts_with(b"/") || (method == b"OPTIONS" && path == b"*"))
                    || !valid_target(path)
                {
                    return None;
                }
            }
        }
        Section::Response => {
            let status = info.status?;
            if (status < 200 || status == 204) && info.length.is_some() { return None; }
        }
        Section::Trailers => {}
    }
    Some(info)
}
