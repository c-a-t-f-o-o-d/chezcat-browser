//! RFC 9110 §§6.5 and 10.2.3.
#![allow(dead_code)]
use crate::http_cache::{http_date, ows, token, Budget, Error, Result};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Retry {
    Delay(u64),
    Date(i64),
}
impl Retry {
    pub fn parse(value: &str, year: u16, b: &mut Budget<'_>) -> Result<Self> {
        b.spend(value.len().saturating_add(1))?;
        let s = ows(value);
        if !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()) {
            return Ok(Self::Delay(s.parse().map_err(|_| Error::Overflow)?));
        }
        http_date(s, year).map(Self::Date)
    }
    pub fn delay(self, now: i64) -> u64 {
        match self {
            Self::Delay(s) => s,
            Self::Date(t) if t > now => t.abs_diff(now),
            Self::Date(_) => 0,
        }
    }
}
pub fn trailer(lines: &[&str], max: usize, b: &mut Budget<'_>) -> Result<Vec<String>> {
    let mut names = vec![];
    b.spend(1)?;
    for line in lines {
        b.spend(line.len().saturating_add(1))?;
        for n in line.split(',').map(ows).filter(|s| !s.is_empty()) {
            if !token(n) {
                return Err(Error::Syntax);
            }
            if names.len() >= max {
                return Err(Error::Limit);
            }
            names.push(n.to_ascii_lowercase())
        }
    }
    Ok(names)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    Forbidden,
    Separate,
    MergeByDefinition,
}
/// Unknown names require an explicit rule supplied by their field definition.
pub fn disposition(
    name: &str,
    framing: bool,
    definition: Option<Disposition>,
    b: &mut Budget<'_>,
) -> Result<Disposition> {
    b.spend(name.len().saturating_add(1))?;
    if !token(name) {
        return Err(Error::Syntax);
    }
    use Disposition::*;
    let n = name.to_ascii_lowercase();
    if !framing
        || matches!(
            n.as_str(),
            "connection"
                | "keep-alive"
                | "proxy-connection"
                | "transfer-encoding"
                | "content-length"
                | "te"
                | "trailer"
                | "upgrade"
                | "host"
                | "via"
                | "authorization"
                | "proxy-authorization"
                | "proxy-authenticate"
                | "www-authenticate"
                | "cookie"
                | "set-cookie"
                | "cache-control"
                | "pragma"
                | "vary"
                | "age"
                | "date"
                | "expires"
                | "location"
                | "retry-after"
                | "referrer-policy"
                | "content-encoding"
                | "content-type"
                | "content-range"
                | "content-disposition"
                | "content-location"
                | "expect"
                | "range"
                | "if-range"
                | "if-match"
                | "if-none-match"
                | "if-modified-since"
                | "if-unmodified-since"
                | "max-forwards"
                | "accept"
                | "accept-encoding"
                | "accept-language"
                | "origin"
                | "referer"
                | "strict-transport-security"
                | "content-security-policy"
        )
    {
        return Ok(Forbidden);
    }
    Ok(definition.unwrap_or(Forbidden))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            work: 500,
            stop: &|| false,
        }
    }
    #[test]
    fn seconds_and_dates() {
        for (s, want) in [
            ("120", 120),
            (" 000 ", 0),
            ("Fri, 31 Dec 1999 23:59:59 GMT", 59),
            ("Friday, 31-Dec-99 23:59:59 GMT", 59),
            ("Fri Dec 31 23:59:59 1999", 59),
        ] {
            assert_eq!(
                Retry::parse(s, 2026, &mut b()).unwrap().delay(946684740),
                want
            )
        }
        for s in ["-1", "1.5", "+2", "1e4", ""] {
            assert!(Retry::parse(s, 2026, &mut b()).is_err())
        }
        assert_eq!(
            Retry::parse("18446744073709551616", 2026, &mut b()),
            Err(Error::Overflow)
        );
        assert_eq!(Retry::Date(0).delay(1), 0)
    }
    #[test]
    fn announcement_is_not_permission() {
        use Disposition::*;
        assert_eq!(
            trailer(&["Foo, , BAR", "foo"], 3, &mut b()).unwrap(),
            ["foo", "bar", "foo"]
        );
        for n in [
            "Transfer-Encoding",
            "HOST",
            "Content-Length",
            "Authorization",
            "If-Range",
            "Content-Type",
            "Retry-After",
        ] {
            assert_eq!(
                disposition(n, true, Some(Separate), &mut b()),
                Ok(Forbidden)
            )
        }
        assert_eq!(disposition("X", true, None, &mut b()), Ok(Forbidden));
        assert_eq!(
            disposition("Content-Digest", true, Some(Separate), &mut b()),
            Ok(Separate)
        );
        assert_eq!(trailer(&["x y"], 2, &mut b()), Err(Error::Syntax));
        assert_eq!(trailer(&["a,b"], 1, &mut b()), Err(Error::Limit));
        assert_eq!(
            trailer(
                &[],
                0,
                &mut Budget {
                    stop: &|| true,
                    ..b()
                }
            ),
            Err(Error::Cancelled)
        );
    }
}
