//! RFC 9460 HTTPS and SVCB RDATA. The DNS layer supplies the exact RDLENGTH slice.
#![allow(dead_code)]
use std::collections::BTreeMap;
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Type,
    Length,
    Name,
    Order,
    Value,
    Mandatory,
    Limit,
    Cancelled,
}
type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, PartialEq, Eq)]
pub struct Record<'a> {
    pub https: bool,
    pub priority: u16,
    pub labels: Vec<&'a [u8]>,
    pub params: BTreeMap<u16, &'a [u8]>,
    pub usable: bool,
    pub alpn: Vec<&'a [u8]>,
    pub port: Option<u16>,
}
fn take<'a>(r: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (a, rest) = r.split_at_checked(n).ok_or(Error::Length)?;
    *r = rest;
    Ok(a)
}
fn u16be(r: &mut &[u8]) -> Result<u16> {
    let p = take(r, 2)?;
    Ok(u16::from_be_bytes([p[0], p[1]]))
}
fn label<'a>(r: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = take(r, 1)?[0];
    take(r, n as usize)
}
pub fn parse<'a>(
    kind: u16,
    mut r: &'a [u8],
    max_bytes: usize,
    items: usize,
    supports: impl Fn(u16) -> bool,
    stop: &dyn Fn() -> bool,
) -> Result<Record<'a>> {
    if !matches!(kind, 64 | 65) {
        return Err(Error::Type);
    }
    if r.len() > max_bytes || r.len() > 65535 {
        return Err(Error::Limit);
    }
    let mut left = items;
    let mut step = || {
        if stop() {
            return Err(Error::Cancelled);
        }
        left = left.checked_sub(1).ok_or(Error::Limit)?;
        Ok(())
    };
    let priority = u16be(&mut r)?;
    let mut labels = vec![];
    let start = r.len();
    loop {
        step()?;
        if r.first().is_some_and(|&n| n > 63) {
            return Err(Error::Name);
        }
        let part = label(&mut r)?;
        if start - r.len() > 255 {
            return Err(Error::Name);
        }
        if part.is_empty() {
            break;
        }
        labels.push(part)
    }
    let mut params = BTreeMap::new();
    let mut alpn = vec![];
    let mut port = None;
    let mut mandatory = vec![];
    while !r.is_empty() {
        step()?;
        let k = u16be(&mut r)?;
        if k == 65535 || params.last_key_value().is_some_and(|(&old, _)| k <= old) {
            return Err(Error::Order);
        }
        let len = u16be(&mut r)?;
        let mut v = take(&mut r, len as usize)?;
        params.insert(k, v);
        if priority == 0 {
            continue;
        }
        match k {
            0 => {
                if v.is_empty() || v.len() % 2 != 0 {
                    return Err(Error::Mandatory);
                }
                while !v.is_empty() {
                    step()?;
                    let key = u16be(&mut v)?;
                    if key == 0 || mandatory.last().is_some_and(|&old| key <= old) {
                        return Err(Error::Mandatory);
                    }
                    mandatory.push(key)
                }
            }
            1 => {
                if v.is_empty() {
                    return Err(Error::Value);
                }
                while !v.is_empty() {
                    step()?;
                    let a = label(&mut v)?;
                    if a.is_empty() {
                        return Err(Error::Value);
                    }
                    alpn.push(a)
                }
            }
            2 if len != 0 => return Err(Error::Value),
            3 => {
                if len != 2 {
                    return Err(Error::Value);
                }
                port = Some(u16be(&mut v)?)
            }
            4 if len == 0 || len % 4 != 0 => return Err(Error::Value),
            6 if len == 0 || len % 16 != 0 => return Err(Error::Value),
            _ => {}
        }
    }
    let mut usable = true;
    if priority == 0 {
        params.clear();
        usable = !labels.is_empty()
    } else {
        if params.contains_key(&2) && !params.contains_key(&1) {
            return Err(Error::Value);
        }
        for k in mandatory {
            if !params.contains_key(&k) {
                return Err(Error::Mandatory);
            }
            usable &= supports(k)
        }
        if kind == 65 {
            for k in [2, 3] {
                if params.contains_key(&k) {
                    usable &= supports(k)
                }
            }
        }
    }
    Ok(Record {
        https: kind == 65,
        priority,
        labels,
        params,
        usable,
        alpn,
        port,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn p(r: &[u8]) -> Result<Record<'_>> {
        parse(65, r, 100, 30, |k| k < 7, &|| false)
    }
    #[test]
    fn service_and_alias() {
        let r = p(&[
            0, 1, 0, 0, 1, 0, 3, 2, 104, 51, 0, 2, 0, 0, 0, 3, 0, 2, 1, 187,
        ])
        .unwrap();
        assert!(r.usable);
        assert_eq!(r.port, Some(443));
        assert_eq!(r.alpn, [b"h3"]);
        let a = parse(64, &[0, 0, 1, 97, 0], 20, 2, |_| false, &|| false).unwrap();
        assert_eq!(a.labels, [b"a"]);
        assert!(!p(&[0, 0, 0]).unwrap().usable);
        assert!(!p(&[0, 1, 0, 0, 0, 0, 2, 0, 9, 0, 9, 0, 0]).unwrap().usable)
    }
    #[test]
    fn rejects_bad_wire() {
        for (r, e) in [
            (&[0, 1, 192, 0][..], Error::Name),
            (&[0, 1, 0, 0], Error::Length),
            (&[0, 1, 0, 0, 0, 0, 2, 0, 1], Error::Mandatory),
            (&[0, 1, 0, 0, 2, 0, 0], Error::Value),
            (&[0, 1, 0, 0, 9, 0, 0, 0, 9, 0, 0], Error::Order),
        ] {
            assert_eq!(p(r), Err(e))
        }
        assert_eq!(parse(1, &[], 0, 0, |_| false, &|| false), Err(Error::Type));
        assert_eq!(
            parse(64, &[0, 1, 0], 3, 0, |_| false, &|| false),
            Err(Error::Limit)
        );
        assert_eq!(
            parse(64, &[0, 1, 0], 3, 1, |_| false, &|| true),
            Err(Error::Cancelled)
        )
    }
}
