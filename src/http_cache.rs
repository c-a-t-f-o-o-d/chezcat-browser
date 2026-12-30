//! Private HTTP cache policy. All times and deltas are in seconds.
#![allow(dead_code)]
use std::collections::BTreeMap;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Limit,
    Cancelled,
    Syntax,
    Date,
    Partial,
    Invalid,
    Overflow,
}
pub type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub work: usize,
    pub stop: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    pub fn spend(&mut self, n: usize) -> Result<()> {
        if (self.stop)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(n).ok_or(Error::Limit)?;
        Ok(())
    }
}
pub fn token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
}
pub fn ows(s: &str) -> &str {
    s.trim_matches([' ', '\t'])
}
pub fn delta(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(s.parse().unwrap_or(1 << 31))
}
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Control {
    pub directives: BTreeMap<String, Vec<Option<String>>>,
}
impl Control {
    pub fn parse(lines: &[&str], b: &mut Budget<'_>) -> Result<Self> {
        let mut out = Self::default();
        b.spend(1)?;
        for &line in lines {
            b.spend(line.len().saturating_add(1))?;
            let mut bytes = line.as_bytes().iter().copied().peekable();
            while let Some(&c) = bytes.peek() {
                if matches!(c, b' ' | b'\t' | b',') {
                    bytes.next();
                    continue;
                }
                let mut word = || {
                    let mut v = Vec::new();
                    while let Some(&c) = bytes.peek() {
                        if !c.is_ascii_alphanumeric() && !b"!#$%&'*+-.^_`|~".contains(&c) {
                            break;
                        }
                        v.push(c);
                        bytes.next();
                    }
                    String::from_utf8(v).map_err(|_| Error::Syntax)
                };
                let name = word()?.to_ascii_lowercase();
                if name.is_empty() {
                    return Err(Error::Syntax);
                }
                let value = if bytes.next_if_eq(&b'=').is_some() {
                    if bytes.next_if_eq(&b'"').is_some() {
                        let mut v = Vec::new();
                        loop {
                            let mut ch = bytes.next().ok_or(Error::Syntax)?;
                            if ch == b'"' {
                                break;
                            }
                            if ch == b'\\' {
                                ch = bytes.next().ok_or(Error::Syntax)?
                            }
                            if ch < 32 && ch != 9 || ch == 127 {
                                return Err(Error::Syntax);
                            }
                            v.push(ch)
                        }
                        Some(String::from_utf8(v).map_err(|_| Error::Syntax)?)
                    } else {
                        let mut v = String::new();
                        while let Some(&ch) = bytes.peek() {
                            if matches!(ch, b',' | b' ' | b'\t') {
                                break;
                            }
                            v.push(ch as char);
                            bytes.next();
                        }
                        if !token(&v) {
                            return Err(Error::Syntax);
                        }
                        Some(v)
                    }
                } else {
                    None
                };
                while bytes.next_if(|c| matches!(*c, b' ' | b'\t')).is_some() {}
                if bytes.next().is_some_and(|ch| ch != b',') {
                    return Err(Error::Syntax);
                }
                out.directives.entry(name).or_default().push(value);
            }
        }
        Ok(out)
    }
    pub fn has(&self, n: &str) -> bool {
        self.directives.contains_key(n)
    }
    pub fn values(&self, n: &str) -> &[Option<String>] {
        self.directives.get(n).map_or(&[], Vec::as_slice)
    }
    pub fn seconds(&self, n: &str) -> Option<u64> {
        match self.values(n) {
            [Some(v)] => delta(v),
            _ => None,
        }
    }
    pub fn max_stale(&self) -> Option<u64> {
        match self.values("max-stale") {
            [None] => Some(u64::MAX),
            _ => self.seconds("max-stale"),
        }
    }
    pub fn field_names(&self, n: &str) -> Option<Vec<String>> {
        let [Some(v)] = self.values(n) else {
            return None;
        };
        v.split(',')
            .map(|v| {
                let v = ows(v);
                token(v).then(|| v.to_ascii_lowercase())
            })
            .collect()
    }
}
fn digits(s: &str, n: usize) -> Result<i64> {
    if s.len() != n || !s.bytes().all(|c| c.is_ascii_digit()) {
        return Err(Error::Date);
    }
    s.parse().map_err(|_| Error::Date)
}
fn before(y: i64) -> i64 {
    let a = y - 1;
    365 * a + a.div_euclid(4) - a.div_euclid(100) + a.div_euclid(400)
}
/// The reference year disambiguates obsolete two-digit HTTP dates.
pub fn http_date(s: &str, year: u16) -> Result<i64> {
    if !s.is_ascii() || s.len() > 33 {
        return Err(Error::Date);
    }
    let mut fields = s.split(' ');
    let mut next = || fields.next().ok_or(Error::Date);
    let weekday = next()?;
    let (day, month, y, clock, long) = if let Some(w) = weekday.strip_suffix(',') {
        let date = next()?;
        let result = if w.len() == 3 {
            (
                digits(date, 2)?,
                next()?,
                digits(next()?, 4)?,
                next()?,
                false,
            )
        } else {
            let mut parts = date.split('-');
            let d = digits(parts.next().ok_or(Error::Date)?, 2)?;
            let m = parts.next().ok_or(Error::Date)?;
            let short = digits(parts.next().ok_or(Error::Date)?, 2)?;
            if parts.next().is_some() {
                return Err(Error::Date);
            }
            let end = i64::from(year) + 50;
            let y = end - (end - short).rem_euclid(100);
            (d, m, y, next()?, true)
        };
        if next()? != "GMT" {
            return Err(Error::Date);
        }
        result
    } else {
        let m = next()?;
        let d = next()?;
        let day = if d.is_empty() {
            digits(next()?, 1)?
        } else {
            digits(d, 2)?
        };
        let time = next()?;
        (day, m, digits(next()?, 4)?, time, false)
    };
    if fields.next().is_some() || !(1..=9999).contains(&y) {
        return Err(Error::Date);
    }
    let m = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|&v| v == month)
    .ok_or(Error::Date)?;
    let leap = before(y + 1) - before(y) == 366;
    let months = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if !(1..=months[m]).contains(&day) {
        return Err(Error::Date);
    }
    let days = before(y) - before(1970) + months[..m].iter().sum::<i64>() + day - 1;
    let name = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ][(days + 4).rem_euclid(7) as usize];
    if weekday.strip_suffix(',').unwrap_or(weekday) != if long { name } else { &name[..3] } {
        return Err(Error::Date);
    }
    let mut t = clock.split(':');
    let mut part = || digits(t.next().ok_or(Error::Date)?, 2);
    let (h, min, sec) = (part()?, part()?, part()?);
    if t.next().is_some() || h > 23 || min > 59 || sec > 60 {
        return Err(Error::Date);
    }
    Ok(days * 86400 + h * 3600 + min * 60 + sec)
}

pub fn heuristic_status(s: u16) -> bool {
    matches!(
        s,
        200 | 203 | 204 | 206 | 300 | 301 | 308 | 404 | 405 | 410 | 414 | 501
    )
}
pub struct Storage<'a> {
    pub method: &'a str,
    pub status: u16,
    pub understood: bool,
    pub authorization: bool,
    pub expires: bool,
    pub same_content_location: bool,
    pub complete: bool,
    pub extension_cacheable: bool,
}
/// Authorization imposes a restriction on shared caches only.
pub fn may_store(f: Storage<'_>, req: &Control, res: &Control) -> bool {
    if !f.complete
        || !(200..600).contains(&f.status)
        || matches!(f.status, 206 | 304)
        || req.has("no-store")
    {
        return false;
    }
    let must = res.has("must-understand");
    if must && !f.understood || res.has("no-store") && !must {
        return false;
    }
    let explicit = f.expires || res.has("max-age");
    match f.method {
        "GET" | "HEAD" => {
            explicit
                || heuristic_status(f.status)
                || res.has("private")
                || res.has("public")
                || f.extension_cacheable
        }
        "POST" => explicit && f.same_content_location,
        _ => false,
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Timing {
    pub sent: i64,
    pub received: i64,
    pub date: Option<i64>,
    pub age: u64,
    pub modified: Option<i64>,
    pub expires: Option<std::result::Result<i64, ()>>,
}
fn since(a: i64, b: i64) -> u64 {
    if a > b {
        a.abs_diff(b)
    } else {
        0
    }
}
impl Timing {
    pub fn age(self, now: i64) -> u64 {
        let apparent = since(self.received, self.date.unwrap_or(self.received));
        let corrected = self.age.saturating_add(since(self.received, self.sent));
        apparent
            .max(corrected)
            .saturating_add(since(now, self.received))
    }
    pub fn lifetime(self, res: &Control, status: u16, heuristic_cap: u64) -> u64 {
        if res.has("max-age") {
            return res.seconds("max-age").unwrap_or(0);
        }
        let base = self.date.unwrap_or(self.received);
        if let Some(expires) = self.expires {
            return expires.map_or(0, |end| since(end, base));
        }
        if !heuristic_status(status) && !res.has("public") && !res.has("private") {
            return 0;
        }
        self.modified
            .map_or(0, |d| (since(base, d) / 10).min(heuristic_cap))
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Use {
    Fresh,
    Validate,
    Stale,
    RevalidateInBackground,
    GatewayTimeout,
}
#[derive(Default)]
pub struct Conditions {
    pub age: u64,
    pub lifetime: u64,
    pub disconnected: bool,
    pub reload: bool,
    pub force: bool,
    pub trusted_transport: bool,
    pub failure: Option<u16>,
}
pub fn reuse(req: &Control, res: &Control, f: Conditions) -> Use {
    let validate = if req.has("only-if-cached") {
        Use::GatewayTimeout
    } else {
        Use::Validate
    };
    let fresh = f.age < f.lifetime;
    let immutable = f.trusted_transport && res.has("immutable") && fresh;
    if f.force || res.has("no-cache") || req.has("no-cache") || f.reload && !immutable {
        return validate;
    }
    if req.has("max-age") && req.seconds("max-age").is_none_or(|n| f.age > n)
        || req.has("min-fresh")
            && req
                .seconds("min-fresh")
                .is_none_or(|n| f.lifetime.saturating_sub(f.age) < n)
    {
        return validate;
    }
    if fresh {
        return Use::Fresh;
    }
    if res.has("must-revalidate") {
        return validate;
    }
    let stale = f.age - f.lifetime;
    if f.disconnected || req.max_stale().is_some_and(|n| stale <= n) {
        return Use::Stale;
    }
    if matches!(f.failure, Some(500 | 502 | 503 | 504))
        && req
            .seconds("stale-if-error")
            .or_else(|| res.seconds("stale-if-error"))
            .is_some_and(|n| stale <= n)
    {
        return Use::Stale;
    }
    if !req.has("only-if-cached")
        && res
            .seconds("stale-while-revalidate")
            .is_some_and(|n| stale <= n)
    {
        return Use::RevalidateInBackground;
    }
    validate
}
pub type Fields = Vec<(String, String)>;
pub fn values<'a>(fields: &'a Fields, n: &'a str) -> impl Iterator<Item = &'a str> {
    fields
        .iter()
        .filter(move |(k, _)| k.eq_ignore_ascii_case(n))
        .map(|(_, v)| ows(v))
}
fn normalized(fields: &Fields, n: &str, b: &mut Budget<'_>) -> Result<Vec<String>> {
    let mut out = vec![];
    for (k, v) in fields {
        b.spend(k.len().saturating_add(v.len()).saturating_add(1))?;
        if !k.eq_ignore_ascii_case(n) {
            continue;
        }
        // Only combine and case-fold fields with known token-list semantics.
        if ["accept-encoding", "accept-language"]
            .iter()
            .any(|s| n.eq_ignore_ascii_case(s))
        {
            for item in v.split(',') {
                out.push(ows(item).to_ascii_lowercase())
            }
        } else {
            out.push(ows(v).to_owned())
        }
    }
    Ok(out)
}
pub fn vary_matches(
    vary: &[&str],
    stored: &Fields,
    incoming: &Fields,
    b: &mut Budget<'_>,
) -> Result<bool> {
    b.spend(1)?;
    for s in vary {
        b.spend(s.len().saturating_add(1))?;
        for n in s.split(',').map(ows).filter(|s| !s.is_empty()) {
            if n == "*" || !token(n) || normalized(stored, n, b)? != normalized(incoming, n, b)? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn budget() -> Budget<'static> {
        Budget {
            work: 4096,
            stop: &|| false,
        }
    }
    fn cc(s: &str) -> Control {
        Control::parse(&[s], &mut budget()).unwrap()
    }
    #[test]
    fn cache_control_lists() {
        let c = cc(r#"Max-Age="60", foo="a,\"b", no-cache="ETag, Date", max-stale"#);
        assert_eq!(c.seconds("max-age"), Some(60));
        assert_eq!(c.max_stale(), Some(u64::MAX));
        assert_eq!(c.field_names("no-cache").unwrap(), ["etag", "date"]);
        assert_eq!(c.values("foo"), [Some("a,\"b".to_string())]);
        assert_eq!(cc("max-age=9,MAX-Age=1").seconds("max-age"), None);
        for v in ["x=", "foo=\"", "foo=()", "x y", "x=\"y\"a", "x=\"\r\""] {
            assert_eq!(Control::parse(&[v], &mut budget()), Err(Error::Syntax))
        }
        assert_eq!(
            Control::parse(
                &[],
                &mut Budget {
                    work: 0,
                    ..budget()
                }
            ),
            Err(Error::Limit)
        );
        assert_eq!(
            Control::parse(
                &[],
                &mut Budget {
                    stop: &|| true,
                    ..budget()
                }
            ),
            Err(Error::Cancelled)
        );
    }
    #[test]
    fn rfc9110_dates() {
        for s in [
            "Sun, 06 Nov 1994 08:49:37 GMT",
            "Sunday, 06-Nov-94 08:49:37 GMT",
            "Sun Nov  6 08:49:37 1994",
        ] {
            assert_eq!(http_date(s, 2026), Ok(784111777))
        }
        for s in [
            "Tue, 29 Feb 1900 00:00:00 GMT",
            "Sun, 06 Nov 1994 24:00:00 GMT",
            "Sun Nov 6 08:49:37 1994",
            "Sun, 06 Nov 1994 08:49:37 UTC",
            "",
        ] {
            assert_eq!(http_date(s, 2026), Err(Error::Date))
        }
        assert_eq!(http_date("Thu, 01 Jan 1970 00:00:00 GMT", 2026), Ok(0))
    }
    #[test]
    fn store_gates() {
        let ok = |method, status, s, known| {
            may_store(
                Storage {
                    method,
                    status,
                    understood: known,
                    authorization: true,
                    expires: false,
                    same_content_location: true,
                    complete: true,
                    extension_cacheable: false,
                },
                &cc(""),
                &cc(s),
            )
        };
        assert!(ok("GET", 404, "", true));
        assert!(ok("HEAD", 302, "private", true));
        assert!(ok("POST", 200, "max-age=10", true));
        assert!(!ok("GET", 206, "max-age=50", true));
        assert!(!ok("GET", 200, "no-store", true));
        assert!(!ok("GET", 302, "s-maxage=3", true));
        assert!(!ok("PUT", 200, "public", true));
        assert!(ok("GET", 200, "must-understand,no-store", true));
        assert!(!ok("GET", 200, "must-understand", false));
    }
    #[test]
    fn age_and_fraction() {
        let t = Timing {
            sent: 98,
            received: 100,
            age: 4,
            date: Some(95),
            modified: Some(-1000),
            ..Timing::default()
        };
        assert_eq!(t.age(120), 26);
        assert_eq!(t.lifetime(&cc(""), 200, 100), 100);
        assert_eq!(t.lifetime(&cc("max-age=x"), 200, 100), 0);
        assert_eq!(Timing { age: u64::MAX, ..t }.age(200), u64::MAX)
    }
    #[test]
    fn extensions_and_validation() {
        let decide = |r, s, a| {
            reuse(
                &cc(r),
                &cc(s),
                Conditions {
                    age: a,
                    lifetime: 600,
                    failure: Some(500),
                    trusted_transport: true,
                    ..Conditions::default()
                },
            )
        };
        assert_eq!(
            decide("", "stale-while-revalidate=30", 620),
            Use::RevalidateInBackground
        );
        assert_eq!(decide("", "stale-if-error=1200", 900), Use::Stale);
        assert_eq!(decide("max-stale", "must-revalidate", 601), Use::Validate);
        assert_eq!(decide("only-if-cached", "", 600), Use::GatewayTimeout);
        assert_eq!(decide("no-cache", "immutable", 100), Use::Validate);
        assert_eq!(decide("min-fresh=50", "", 560), Use::Validate);
        assert_eq!(decide("", "", 590), Use::Fresh);
    }
    #[test]
    fn vary_absent_empty_and_token_lists() {
        let a = vec![("Accept-Encoding".into(), "gzip, br".into())];
        let b = vec![
            ("accept-encoding".into(), "GZIP".into()),
            ("accept-encoding".into(), "br".into()),
            ("X".into(), "".into()),
        ];
        assert!(vary_matches(&["Accept-Encoding, Y"], &a, &b, &mut budget()).unwrap());
        for n in ["X", "*"] {
            assert!(!vary_matches(&[n], &a, &b, &mut budget()).unwrap())
        }
    }
}
