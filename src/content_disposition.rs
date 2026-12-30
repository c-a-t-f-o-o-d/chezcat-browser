//! Parse advisory response filenames without deriving a destination path.
#![allow(dead_code)]
use std::collections::BTreeMap;
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Syntax,
    Duplicate,
    Charset,
    Encoding,
    Limit,
    Cancelled,
}
type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub bytes: usize,
    pub parameters: usize,
    pub cancel: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    fn check(&self) -> Result<()> {
        if (self.cancel)() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}
#[derive(Debug)]
pub struct Disposition {
    pub kind: String,
    pub parameters: BTreeMap<String, String>,
    pub extended: Option<String>,
    pub language: Option<String>,
}
impl Disposition {
    pub fn filename(&self) -> Option<&str> {
        self.extended
            .as_deref()
            .or_else(|| self.parameters.get("filename").map(String::as_str))
    }
    pub fn attachment(&self) -> bool {
        self.kind != "inline"
    }
}
fn token(x: u8) -> bool {
    x.is_ascii_alphanumeric() || b"!#$%&'*+-.^_\x60|~".contains(&x)
}
fn attr(x: u8) -> bool {
    token(x) && !matches!(x, b'*' | b'\'' | b'%')
}
fn extended(s: &str, b: &Budget) -> Result<(String, Option<String>)> {
    let mut p = s.splitn(3, '\'');
    let cs = p.next().ok_or(Error::Syntax)?;
    let lang = p.next().ok_or(Error::Syntax)?;
    let x = p.next().ok_or(Error::Syntax)?;
    if !lang.is_empty()
        && !lang
            .split('-')
            .all(|v| !v.is_empty() && v.len() <= 8 && v.bytes().all(|c| c.is_ascii_alphanumeric()))
    {
        return Err(Error::Syntax);
    }
    let mut data = vec![];
    let mut bytes = x.bytes();
    while let Some(c) = bytes.next() {
        b.check()?;
        if c == b'%' {
            let mut hex = || {
                bytes
                    .next()
                    .and_then(|x| (x as char).to_digit(16))
                    .ok_or(Error::Encoding)
            };
            data.push((hex()? * 16 + hex()?) as u8)
        } else if attr(c) {
            data.push(c)
        } else {
            return Err(Error::Syntax);
        }
    }
    let v = match cs.to_ascii_lowercase().as_str() {
        "utf-8" => String::from_utf8(data).map_err(|_| Error::Encoding)?,
        "iso-8859-1" => data.into_iter().map(char::from).collect(),
        "us-ascii" if data.is_ascii() => data.into_iter().map(char::from).collect(),
        _ => return Err(Error::Charset),
    };
    Ok((v, (!lang.is_empty()).then(|| lang.to_owned())))
}
fn trim(v: &[u8]) -> &[u8] {
    let n = v.iter().take_while(|&&x| matches!(x, b' ' | b'\t')).count();
    &v[n..]
}
fn take<'a>(v: &mut &'a [u8]) -> Result<&'a str> {
    let n = v.iter().take_while(|&&x| token(x)).count();
    if n == 0 {
        return Err(Error::Syntax);
    }
    let s = std::str::from_utf8(&v[..n]).map_err(|_| Error::Syntax)?;
    *v = trim(&v[n..]);
    Ok(s)
}
pub fn parse(mut v: &[u8], b: &Budget) -> Result<Disposition> {
    b.check()?;
    if v.len() > b.bytes {
        return Err(Error::Limit);
    }
    for &x in v {
        b.check()?;
        if x < 32 && x != 9 || x == 127 {
            return Err(Error::Syntax);
        }
    }
    v = trim(v);
    let mut d = Disposition {
        kind: take(&mut v)?.to_ascii_lowercase(),
        parameters: BTreeMap::new(),
        extended: None,
        language: None,
    };
    while !v.is_empty() {
        b.check()?;
        if d.parameters.len() >= b.parameters {
            return Err(Error::Limit);
        }
        v = trim(v.strip_prefix(b";").ok_or(Error::Syntax)?);
        let key = take(&mut v)?.to_ascii_lowercase();
        if d.parameters.contains_key(&key) {
            return Err(Error::Duplicate);
        }
        v = trim(v.strip_prefix(b"=").ok_or(Error::Syntax)?);
        let value = if let Some(mut remaining) = v.strip_prefix(b"\"") {
            if key.ends_with('*') {
                return Err(Error::Syntax);
            }
            let mut text = String::new();
            loop {
                b.check()?;
                let (&x, rest) = remaining.split_first().ok_or(Error::Syntax)?;
                remaining = rest;
                if x == b'"' {
                    break;
                }
                if x == b'\\' {
                    let (&c, rest) = remaining.split_first().ok_or(Error::Syntax)?;
                    remaining = rest;
                    text.push(c.into())
                } else {
                    text.push(x.into())
                }
            }
            v = trim(remaining);
            text
        } else {
            take(&mut v)?.to_owned()
        };
        if key == "filename*" {
            let (name, lang) = extended(&value, b)?;
            d.extended = Some(name);
            d.language = lang
        }
        d.parameters.insert(key, value);
    }
    Ok(d)
}
fn reserved(s: &str) -> bool {
    let stem = s
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || ["COM", "LPT"].iter().any(|p| {
        stem.strip_prefix(p).is_some_and(|v| {
            matches!(
                v,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}
pub fn safe_name(name: &str, max_units: usize, b: &Budget) -> Result<String> {
    b.check()?;
    if name.len() > b.bytes || max_units == 0 {
        return Err(Error::Limit);
    }
    let leaf = name.rsplit(['\\', '/']).next().unwrap_or("");
    let mut s = String::new();
    let mut n = 0usize;
    for c in leaf.trim().chars() {
        b.check()?;
        if c.is_control()
            || "<>:\"/\\|?*".contains(c)
            || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200e}'|'\u{200f}'|'\u{feff}')
        {
            continue;
        }
        n = n.checked_add(c.len_utf16()).ok_or(Error::Limit)?;
        if n > max_units.min(255) {
            return Err(Error::Limit);
        }
        s.push(c)
    }
    let v = s.trim().trim_end_matches(['.', ' ']);
    if v.is_empty() || reserved(v) || v == "~" {
        if max_units < 8 {
            return Err(Error::Limit);
        }
        Ok("download".into())
    } else {
        Ok(v.to_owned())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            bytes: 1024,
            parameters: 10,
            cancel: &|| false,
        }
    }
    #[test]
    fn preferred_and_legacy() {
        let d = parse(
            b"Attachment; filename=\"EURO rates\"; filename*=utf-8'en'%e2%82%ac%20rates",
            &b(),
        )
        .unwrap();
        assert_eq!(d.filename(), Some("€ rates"));
        assert_eq!(d.language.as_deref(), Some("en"));
        assert!(d.attachment());
        assert_eq!(
            parse(b"inline; filename*=ISO-8859-1''caf%E9", &b())
                .unwrap()
                .filename(),
            Some("café")
        );
        assert_eq!(
            parse(b"inline; filename=\"a;\\\"b\"", &b())
                .unwrap()
                .filename(),
            Some("a;\"b")
        )
    }
    #[test]
    fn unsafe_names() {
        for s in [
            "NUL.txt",
            "aux .bin",
            "C:\\Temp\\COM¹.log",
            "..",
            "~",
            "CONOUT$",
            "../prn. ",
        ] {
            assert_eq!(safe_name(s, 255, &b()).unwrap(), "download")
        }
        assert_eq!(
            safe_name("../dir/test?:\u{202e}.png. ", 255, &b()).unwrap(),
            "test.png"
        );
        assert_eq!(safe_name("📷", 1, &b()), Err(Error::Limit))
    }
    #[test]
    fn invalid_headers() {
        for v in [
            "inline; filename=a; FILENAME=b",
            "x; filename*=utf-8''%FF",
            "x;filename*=xx''v",
            "x; filename*=utf-8''a%",
            "x;filename=\"oops",
            "x;\ny=2",
            "x; filename*=utf-8''a*b",
        ] {
            assert!(parse(v.as_bytes(), &b()).is_err(), "{v}")
        }
        assert_eq!(
            parse(
                b"x",
                &Budget {
                    cancel: &|| true,
                    ..b()
                }
            )
            .unwrap_err(),
            Error::Cancelled
        )
    }
}
