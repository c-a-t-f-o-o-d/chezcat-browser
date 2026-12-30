//! Temporal durations, relative arithmetic and ISO / RFC 9557 text.
#![allow(dead_code)]
use crate::temporal::*;
const UNITS: [Unit; 10] = [
    Unit::Year,
    Unit::Month,
    Unit::Week,
    Unit::Day,
    Unit::Hour,
    Unit::Minute,
    Unit::Second,
    Unit::Millisecond,
    Unit::Microsecond,
    Unit::Nanosecond,
];
const SCALES: [i128; 7] = [DAY, 3600 * SECOND, 60 * SECOND, SECOND, 1_000_000, 1000, 1];
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Duration([i128; 10]);
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub largest: Unit,
    pub smallest: Unit,
    pub increment: i128,
    pub mode: Mode,
}
impl Options {
    pub fn validate(self) -> Result<Self> {
        if self.largest > self.smallest {
            return Err(Error::Unit);
        }
        self.smallest.validate(self.increment, Context::Duration)?;
        Ok(self)
    }
}
pub fn unit(s: &str) -> Result<Unit> {
    let s = s.strip_suffix('s').unwrap_or(s);
    [
        "year",
        "month",
        "week",
        "day",
        "hour",
        "minute",
        "second",
        "millisecond",
        "microsecond",
        "nanosecond",
    ]
    .iter()
    .position(|&v| s == v)
    .map(|i| UNITS[i])
    .ok_or(Error::Unit)
}
pub fn mode(s: &str) -> Result<Mode> {
    use Mode::*;
    Ok(match s {
        "ceil" => Ceil,
        "floor" => Floor,
        "expand" => Expand,
        "trunc" => Trunc,
        "halfCeil" => HalfCeil,
        "halfFloor" => HalfFloor,
        "halfExpand" => HalfExpand,
        "halfTrunc" => HalfTrunc,
        "halfEven" => HalfEven,
        _ => return Err(Error::Range),
    })
}
pub fn overflow(s: &str) -> Result<Overflow> {
    match s {
        "reject" => Ok(Overflow::Reject),
        "constrain" => Ok(Overflow::Constrain),
        _ => Err(Error::Range),
    }
}
fn part(i: usize, n: i128) -> Span {
    let mut s = Span::default();
    match i {
        0 => s.years = n as i64,
        1 => s.months = n as i64,
        2 => s.weeks = n as i64,
        _ => s.days = n as i64,
    }
    s
}
impl Duration {
    pub fn new(v: [i128; 10]) -> Result<Self> {
        let mut sign = 0;
        let mut norm = 0i128;
        for (i, &x) in v.iter().enumerate() {
            if x == 0 {
                continue;
            }
            if sign != 0 && sign != x.signum() {
                return Err(Error::Sign);
            }
            sign = x.signum();
            if i < 3 {
                if x.unsigned_abs() >= 1 << 32 {
                    return Err(Error::Range);
                }
            } else {
                norm = x
                    .checked_mul(SCALES[i - 3])
                    .and_then(|v| norm.checked_add(v))
                    .ok_or(Error::Range)?;
                if norm.unsigned_abs() >= (SECOND as u128) << 53 {
                    return Err(Error::Range);
                }
            }
        }
        Ok(Self(v))
    }
    pub fn fields(self) -> [i128; 10] {
        self.0
    }
    pub fn span(self) -> Span {
        let a = self.0;
        Span {
            years: a[0] as i64,
            months: a[1] as i64,
            weeks: a[2] as i64,
            days: a[3] as i64,
            nanos: a[4..].iter().zip(&SCALES[1..]).map(|(x, y)| x * y).sum(),
        }
    }
    pub fn sign(self) -> i128 {
        self.0
            .iter()
            .copied()
            .find(|&x| x != 0)
            .unwrap_or(0)
            .signum()
    }
    pub fn negate(self) -> Self {
        Self(self.0.map(|n| -n))
    }
    pub fn balanced(s: Span, largest: Unit) -> Result<Self> {
        let mut a = [0; 10];
        a[0] = s.years.into();
        a[1] = s.months.into();
        a[2] = s.weeks.into();
        if a.iter().take((largest as usize).min(3)).any(|&x| x != 0) {
            return Err(Error::Unit);
        }
        let mut n = s
            .nanos
            .checked_add(i128::from(s.days) * DAY)
            .ok_or(Error::Range)?;
        for j in (largest as usize).max(3)..10 {
            a[j] = n / SCALES[j - 3];
            n %= SCALES[j - 3]
        }
        Self::new(a)
    }
    pub fn add_to(self, r: DateTime) -> Result<DateTime> {
        r.add(self.span(), Overflow::Constrain)
    }
    fn window(self, relative: DateTime, unit: Unit, inc: i128) -> Result<(i128, i128, i128)> {
        let end = self.add_to(relative)?;
        let s = relative.until(end, unit)?;
        let j = unit as usize;
        if j > 3 {
            return Err(Error::Unit);
        }
        let q = i128::from([s.years, s.months, s.weeks, s.days][j]) / inc;
        let at = |n: i128| {
            relative
                .add(part(j, n * inc), Overflow::Constrain)
                .map(|dt| dt.epoch())
        };
        let a = at(q)?;
        let rem = end.epoch() - a;
        if rem == 0 {
            return Ok((q, 0, 1));
        }
        let z = at(q + rem.signum())?;
        Ok((q, rem, (z - a).abs()))
    }
    fn fixed(self, r: Option<DateTime>) -> Result<i128> {
        if self.0[..3].iter().all(|&x| x == 0) {
            let s = self.span();
            Ok(i128::from(s.days) * DAY + s.nanos)
        } else {
            let start = r.ok_or(Error::Calendar)?;
            Ok(self.add_to(start)?.epoch() - start.epoch())
        }
    }
    pub fn total(self, unit: Unit, relative: Option<DateTime>) -> Result<f64> {
        if unit >= Unit::Day {
            return Ok(self.fixed(relative)? as f64 / unit.ns()? as f64);
        }
        let (q, rem, den) = self.window(relative.ok_or(Error::Calendar)?, unit, 1)?;
        Ok(q as f64 + rem as f64 / den as f64)
    }
    pub fn rounded(self, opt: Options, r: Option<DateTime>) -> Result<Self> {
        let o = opt.validate()?;
        if o.smallest < Unit::Day {
            let start = r.ok_or(Error::Calendar)?;
            let (q, rem, den) = self.window(start, o.smallest, o.increment)?;
            let count = round(q * den + rem, den, o.mode)? / den * o.increment;
            let span = part(o.smallest as usize, count);
            let end = start.add(span, Overflow::Constrain)?;
            if o.smallest == Unit::Week {
                return Self::balanced(span, o.largest);
            }
            return Self::balanced(start.until(end, o.largest)?, o.largest);
        }
        let n = round(self.fixed(r)?, o.increment * o.smallest.ns()?, o.mode)?;
        let span = Span {
            nanos: n,
            ..Default::default()
        };
        if o.largest < Unit::Day {
            let start = r.ok_or(Error::Calendar)?;
            return Self::balanced(
                start.until(start.add(span, Overflow::Constrain)?, o.largest)?,
                o.largest,
            );
        }
        Self::balanced(span, o.largest)
    }
    pub fn iso(self) -> String {
        let mut s = String::from(if self.sign() < 0 { "-P" } else { "P" });
        let v = self.0.map(i128::abs);
        for (i, c) in ['Y', 'M', 'W', 'D'].into_iter().enumerate() {
            if v[i] != 0 {
                s += &format!("{}{c}", v[i])
            }
        }
        if v[4..].iter().any(|&x| x != 0) || self.sign() == 0 {
            s.push('T');
            if v[4] != 0 {
                s += &format!("{}H", v[4])
            }
            if v[5] != 0 {
                s += &format!("{}M", v[5])
            }
            let n = v[6] * SECOND + v[7] * 1_000_000 + v[8] * 1000 + v[9];
            if n != 0 || self.sign() == 0 {
                s += &format!("{}{}S", n / SECOND, fraction(n % SECOND))
            }
        }
        s
    }
}
fn fraction(n: i128) -> String {
    if n == 0 {
        String::new()
    } else {
        format!(".{n:09}").trim_end_matches('0').to_owned()
    }
}
fn scan(s: &str, b: &mut Budget) -> Result<()> {
    b.step()?;
    for x in s.bytes() {
        b.step()?;
        if !x.is_ascii() {
            return Err(Error::Syntax);
        }
    }
    Ok(())
}
struct Cursor<'a>(&'a str);
impl Cursor<'_> {
    fn take(&mut self, c: u8) -> bool {
        if self.0.as_bytes().first() == Some(&c) {
            self.0 = &self.0[1..];
            true
        } else {
            false
        }
    }
    fn digits(&mut self, n: usize) -> Result<i64> {
        let v = self.0.get(..n).ok_or(Error::Syntax)?;
        if !v.bytes().all(|x| x.is_ascii_digit()) {
            return Err(Error::Syntax);
        }
        self.0 = &self.0[n..];
        v.parse().map_err(|_| Error::Range)
    }
    fn digit(&self) -> bool {
        self.0.as_bytes().first().is_some_and(u8::is_ascii_digit)
    }
    fn fraction(&mut self) -> Result<Option<i128>> {
        if !self.take(b'.') && !self.take(b',') {
            return Ok(None);
        }
        let mut n = 0;
        for i in 0..9 {
            n *= 10;
            if self.digit() {
                n += i128::from(self.digits(1)?)
            } else if i == 0 {
                return Err(Error::Syntax);
            }
        }
        if self.digit() {
            return Err(Error::Syntax);
        }
        Ok(Some(n))
    }
    fn sign(&mut self) -> i64 {
        if self.take(b'-') {
            -1
        } else if self.take(b'+') {
            1
        } else {
            0
        }
    }
    fn end(&self) -> Result<()> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Error::Syntax)
        }
    }
}
pub fn duration(s: &str, b: &mut Budget) -> Result<Duration> {
    scan(s, b)?;
    let mut c = Cursor(s);
    let sign = if c.sign() == -1 { -1 } else { 1 };
    if !(c.take(b'P') || c.take(b'p')) {
        return Err(Error::Syntax);
    }
    let mut v = [0; 10];
    let mut last = None;
    let mut time = false;
    while !c.0.is_empty() {
        b.step()?;
        if !time && (c.take(b'T') || c.take(b't')) {
            time = true
        }
        if !c.digit() {
            return Err(Error::Syntax);
        }
        let mut n = 0i128;
        while c.digit() {
            b.step()?;
            n = n
                .checked_mul(10)
                .and_then(|v| v.checked_add(i128::from(c.digits(1).ok()?)))
                .ok_or(Error::Range)?
        }
        let frac = c.fraction()?;
        let x =
            c.0.bytes()
                .next()
                .ok_or(Error::Syntax)?
                .to_ascii_uppercase();
        c.0 = &c.0[1..];
        let j = match (time, x) {
            (false, b'Y') => 0,
            (false, b'M') => 1,
            (false, b'W') => 2,
            (false, b'D') => 3,
            (true, b'H') => 4,
            (true, b'M') => 5,
            (true, b'S') => 6,
            _ => return Err(Error::Syntax),
        };
        if last.is_some_and(|k| k >= j) {
            return Err(Error::Syntax);
        }
        last = Some(j);
        v[j] = n;
        if let Some(f) = frac {
            if !time || !c.0.is_empty() {
                return Err(Error::Syntax);
            }
            let mut rem = f * (SCALES[j - 3] / SECOND);
            for k in j + 1..10 {
                v[k] = rem / SCALES[k - 3];
                rem %= SCALES[k - 3]
            }
        }
    }
    if last.is_none() {
        return Err(Error::Syntax);
    }
    Duration::new(v.map(|x| x * sign))
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Date,
    Time,
    DateTime,
    MonthDay,
    YearMonth,
    Instant,
    Zoned,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub kind: Kind,
    pub date: Option<Date>,
    pub month_day: Option<MonthDay>,
    pub year_month: Option<YearMonth>,
    pub time: Option<Time>,
    pub offset: Option<i128>,
    pub z: bool,
    pub zone: Option<String>,
    pub zone_critical: bool,
    pub calendar: Option<String>,
    pub calendar_critical: bool,
}
fn year(y: i32) -> String {
    if (0..=9999).contains(&y) {
        format!("{y:04}")
    } else {
        format!("{y:+07}")
    }
}
pub fn date_text(d: Date) -> String {
    let (y, m, v) = d.ymd();
    format!("{}-{m:02}-{v:02}", year(y))
}
pub fn time_text(t: Time) -> String {
    let [h, m, s, _, _, _] = t.fields();
    format!("{h:02}:{m:02}:{s:02}{}", fraction(t.ns() % SECOND))
}
pub fn offset_text(n: i128) -> Result<String> {
    if n.unsigned_abs() >= DAY as u128 {
        return Err(Error::Offset);
    }
    let a = n.abs();
    let mut s = format!(
        "{}{:02}:{:02}",
        if n < 0 { '-' } else { '+' },
        a / (3600 * SECOND),
        a / (60 * SECOND) % 60
    );
    if a % (60 * SECOND) != 0 {
        s += &format!(":{:02}{}", a / SECOND % 60, fraction(a % SECOND))
    }
    Ok(s)
}
impl Parsed {
    pub fn local(&self) -> Result<DateTime> {
        DateTime::new(
            self.date.ok_or(Error::Syntax)?,
            self.time.unwrap_or(Time::ZERO),
        )
    }
    pub fn instant(&self) -> Result<i128> {
        let n = self
            .local()?
            .epoch()
            .checked_sub(self.offset.ok_or(Error::Offset)?)
            .ok_or(Error::Range)?;
        if !(-LIMIT..=LIMIT).contains(&n) {
            return Err(Error::Range);
        }
        Ok(n)
    }
    pub fn iso(&self) -> Result<String> {
        let mut s = match self.kind {
            Kind::YearMonth => {
                let (y, m, _) = self.year_month.ok_or(Error::Syntax)?.fields();
                format!("{}-{m:02}", year(y))
            }
            Kind::MonthDay => {
                let (_, m, d) = self.month_day.ok_or(Error::Syntax)?.reference().ymd();
                format!("{m:02}-{d:02}")
            }
            Kind::Time => time_text(self.time.ok_or(Error::Syntax)?),
            Kind::Instant => {
                let t = DateTime::from_epoch(self.instant()?)?;
                return Ok(format!("{}T{}Z", date_text(t.date()), time_text(t.time())));
            }
            _ => {
                let mut s = date_text(self.date.ok_or(Error::Syntax)?);
                if self.kind != Kind::Date && (self.time.is_some() || self.kind == Kind::DateTime) {
                    s.push('T');
                    s += &time_text(self.time.unwrap_or(Time::ZERO))
                }
                if self.kind == Kind::Zoned {
                    if self.z {
                        s.push('Z')
                    } else if let Some(n) = self.offset {
                        s += &offset_text(n)?
                    }
                }
                s
            }
        };
        if self.kind == Kind::Zoned {
            s += &format!(
                "[{}{}]",
                if self.zone_critical { "!" } else { "" },
                self.zone.as_ref().ok_or(Error::Zone)?
            )
        }
        if let Some(c) = &self.calendar {
            s += &format!(
                "[{}u-ca={c}]",
                if self.calendar_critical { "!" } else { "" }
            )
        }
        Ok(s)
    }
}
fn clock(c: &mut Cursor, offset: bool, sub: bool) -> Result<Time> {
    let h = c.digits(2)?;
    let (mut m, mut s, mut f) = (0, 0, 0);
    let colon = c.take(b':');
    if colon || c.digit() {
        m = c.digits(2)?;
        if sub && if colon { c.take(b':') } else { c.digit() } {
            s = c.digits(2)?;
            if s == 60 && !offset {
                s = 59
            }
            f = c.fraction()?.unwrap_or(0) as i64
        }
    }
    Time::new(
        [h, m, s, f / 1_000_000, f / 1000 % 1000, f % 1000],
        Overflow::Reject,
    )
}
pub fn parse_offset(s: &str, sub: bool) -> Result<i128> {
    let mut c = Cursor(s);
    let sign = c.sign();
    if sign == 0 {
        return Err(Error::Offset);
    }
    let t = clock(&mut c, true, sub)?;
    c.end()?;
    Ok(i128::from(sign) * t.ns())
}
fn date_fields(c: &mut Cursor, short: bool) -> Result<(i32, i64, Option<i64>)> {
    let sign = c.sign();
    let y = if sign == 0 {
        c.digits(4)?
    } else {
        let n = c.digits(6)?;
        if sign < 0 && n == 0 {
            return Err(Error::Syntax);
        }
        n * sign
    };
    let dash = c.take(b'-');
    let m = c.digits(2)?;
    let d = if short && c.0.is_empty() {
        None
    } else {
        if dash && !c.take(b'-') {
            return Err(Error::Syntax);
        }
        Some(c.digits(2)?)
    };
    Ok((y as i32, m, d))
}
fn md(s: &str) -> Result<MonthDay> {
    let mut c = Cursor(s.strip_prefix("--").unwrap_or(s));
    let m = c.digits(2)?;
    c.take(b'-');
    let d = c.digits(2)?;
    c.end()?;
    MonthDay::new(m, d, 1972, Overflow::Reject)
}
fn ambiguous(s: &str) -> bool {
    md(s).is_ok() || matches!(date_fields(&mut Cursor(s), true), Ok((_, 1..=12, None)))
}
fn annotations(p: &mut Parsed, mut tail: &str, b: &mut Budget) -> Result<()> {
    let mut tags = false;
    while !tail.is_empty() {
        b.step()?;
        let (item, rest) = tail
            .strip_prefix('[')
            .and_then(|s| s.split_once(']'))
            .ok_or(Error::Syntax)?;
        tail = rest;
        let critical = item.starts_with('!');
        let v = item.strip_prefix('!').unwrap_or(item);
        if let Some((key, value)) = v.split_once('=') {
            tags = true;
            if key.is_empty()
                || !key.bytes().enumerate().all(|(i, x)| {
                    x.is_ascii_lowercase()
                        || x == b'_'
                        || i > 0 && (x.is_ascii_digit() || x == b'-')
                })
                || !value
                    .split('-')
                    .all(|x| !x.is_empty() && x.bytes().all(|c| c.is_ascii_alphanumeric()))
            {
                return Err(Error::Syntax);
            }
            if key == "u-ca" {
                if p.calendar.is_some() {
                    if critical || p.calendar_critical {
                        return Err(Error::Calendar);
                    }
                } else {
                    p.calendar = Some(value.to_ascii_lowercase());
                    p.calendar_critical = critical
                }
            } else if critical {
                return Err(Error::Syntax);
            }
        } else {
            if tags || p.zone.is_some() {
                return Err(Error::Zone);
            }
            if v.starts_with(['+', '-']) {
                parse_offset(v, false)?;
            } else {
                for part in v.split('/') {
                    b.step()?;
                    if matches!(part, "" | "." | "..")
                        || !part.bytes().enumerate().all(|(i, x)| {
                            x.is_ascii_alphabetic()
                                || matches!(x, b'_' | b'.')
                                || i > 0 && (x.is_ascii_digit() || matches!(x, b'-' | b'+'))
                        })
                    {
                        return Err(Error::Zone);
                    }
                }
            }
            p.zone = Some(v.to_owned());
            p.zone_critical = critical
        }
    }
    Ok(())
}
pub fn parse(s: &str, kind: Kind, b: &mut Budget) -> Result<Parsed> {
    scan(s, b)?;
    let (base, tail) = s.split_at(s.find('[').unwrap_or(s.len()));
    let mut p = Parsed {
        kind,
        date: None,
        month_day: None,
        year_month: None,
        time: None,
        offset: None,
        z: false,
        zone: None,
        zone_critical: false,
        calendar: None,
        calendar_critical: false,
    };
    annotations(&mut p, tail, b)?;
    if kind == Kind::Zoned && p.zone.is_none() {
        return Err(Error::Zone);
    }
    let iso = p.calendar.as_ref().is_none_or(|s| s == "iso8601");
    if kind == Kind::MonthDay {
        if let Ok(v) = md(base) {
            if !iso {
                return Err(Error::Calendar);
            }
            p.month_day = Some(v);
            return Ok(p);
        }
    }
    let mut c = Cursor(base);
    let standalone = kind == Kind::Time
        && !base
            .bytes()
            .enumerate()
            .any(|(j, x)| j >= 8 && matches!(x, b'T' | b't' | b' '));
    if standalone {
        if !c.take(b'T') && !c.take(b't') && ambiguous(base) {
            return Err(Error::Ambiguous);
        }
    } else {
        let (y, m, day) = date_fields(&mut c, kind == Kind::YearMonth)?;
        if kind == Kind::YearMonth {
            if day.is_none() && !iso {
                return Err(Error::Calendar);
            }
            p.year_month = Some(YearMonth::new(y, m, 1, Overflow::Reject)?);
            if day.is_none() {
                return Ok(p);
            }
        }
        let v = day.ok_or(Error::Syntax)?;
        let date = Date::new(y, m, v, Overflow::Reject)?;
        p.date = Some(date);
        if kind == Kind::MonthDay {
            p.month_day = Some(MonthDay::new(m, v, 1972, Overflow::Reject)?)
        }
        if !c.0.is_empty() && !(c.take(b'T') || c.take(b't') || c.take(b' ')) {
            return Err(Error::Syntax);
        } else if c.0.is_empty()
            && (base.ends_with(['T', 't', ' ']) || matches!(kind, Kind::Time | Kind::Instant))
        {
            return Err(Error::Syntax);
        }
    }
    if standalone || !c.0.is_empty() {
        p.time = Some(clock(&mut c, false, true)?);
        if c.take(b'z') || c.take(b'Z') {
            if !matches!(kind, Kind::Zoned | Kind::Instant) {
                return Err(Error::Offset);
            }
            p.z = true;
            p.offset = Some(0);
            c.end()?
        } else if !c.0.is_empty() {
            p.offset = Some(parse_offset(c.0, true)?)
        }
    }
    match kind {
        Kind::Instant => {
            p.instant()?;
        }
        Kind::DateTime => {
            p.local()?;
        }
        Kind::Zoned if p.time.is_some() => {
            p.local()?;
        }
        _ => {}
    }
    Ok(p)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            work: 1000,
            cancel: &|| false,
        }
    }
    fn dur(s: &str) -> Duration {
        duration(s, &mut b()).unwrap()
    }
    #[test]
    fn decimal_durations_and_signs() {
        assert_eq!(dur("-P1Y2M3W4DT1,5H").iso(), "-P1Y2M3W4DT1H30M");
        assert_eq!(dur("pt1.000000001m").iso(), "PT1M0.00000006S");
        assert_eq!(dur("PT0S").sign(), 0);
        assert_eq!(dur("PT0.1S").negate().iso(), "-PT0.1S");
        for s in [
            "P",
            "PT",
            "P1DT",
            "P1.1D",
            "PT1.5H1M",
            "P1M1Y",
            "PT1.0000000000S",
            "P4294967296Y",
            "PT9007199254740992S",
            "P1M1M",
        ] {
            assert!(duration(s, &mut b()).is_err(), "{s}")
        }
        assert_eq!(
            Duration::new([1, -1, 0, 0, 0, 0, 0, 0, 0, 0]),
            Err(Error::Sign)
        );
        assert!(Duration::new([i128::MIN; 10]).is_err())
    }
    #[test]
    fn relative_month_and_balancing() {
        let dt = parse("2024-02-01", Kind::DateTime, &mut b())
            .unwrap()
            .local()
            .unwrap();
        assert_eq!(dur("P1M").total(Unit::Day, Some(dt)).unwrap(), 29.);
        assert_eq!(dur("P1M").total(Unit::Day, None), Err(Error::Calendar));
        let opt = Options {
            largest: Unit::Month,
            smallest: Unit::Month,
            increment: 1,
            mode: Mode::HalfEven,
        };
        assert_eq!(
            dur("P14DT12H").rounded(opt, Some(dt)).unwrap().iso(),
            "PT0S"
        );
        assert_eq!(dur("P15D").rounded(opt, Some(dt)).unwrap().iso(), "P1M");
        assert_eq!(
            Duration::balanced(dur("-PT26H").span(), Unit::Day)
                .unwrap()
                .iso(),
            "-P1DT2H"
        )
    }
    #[test]
    fn annotated_dates() {
        let p = parse(
            "1996-12-19T16:39:57-08:00[!America/Los_Angeles][!u-ca=iso8601][x=ok]",
            Kind::Zoned,
            &mut b(),
        )
        .unwrap();
        assert!(p.calendar_critical && p.zone_critical);
        assert_eq!(
            p.iso().unwrap(),
            "1996-12-19T16:39:57-08:00[!America/Los_Angeles][!u-ca=iso8601]"
        );
        assert_eq!(
            parse("19700101 00:00:60,55+00:00:59.55", Kind::Instant, &mut b())
                .unwrap()
                .iso()
                .unwrap(),
            "1970-01-01T00:00:00Z"
        );
        assert_eq!(
            parse("-000001-02-03", Kind::Date, &mut b())
                .unwrap()
                .iso()
                .unwrap(),
            "-000001-02-03"
        )
    }
    #[test]
    fn short_forms_and_ambiguity() {
        for s in ["1231", "12-31", "202012", "2020-12"] {
            assert_eq!(
                parse(s, Kind::Time, &mut b()).unwrap_err(),
                Error::Ambiguous
            )
        }
        for (s, k, out) in [
            ("T1231", Kind::Time, "12:31:00"),
            ("202012", Kind::YearMonth, "2020-12"),
            ("--0229", Kind::MonthDay, "02-29"),
            ("2020-01-01T12", Kind::Time, "12:00:00"),
            ("20200601", Kind::DateTime, "2020-06-01T00:00:00"),
        ] {
            assert_eq!(parse(s, k, &mut b()).unwrap().iso().unwrap(), out)
        }
    }
    #[test]
    fn disallowed_forms() {
        for s in [
            "-000000-01-01",
            "2020-0101",
            "2020-04-31",
            "20200101T",
            "20200101T00Z",
            "20200101T01:0203",
            "20200101T12:34.5",
            "20200101[!x=y]",
            "20200101[u-ca=iso8601][!u-ca=iso8601]",
            "20200101[XX=abc]",
            "20200101[+00:00:01]",
            "20200101[America//West]",
        ] {
            assert!(parse(s, Kind::DateTime, &mut b()).is_err(), "{s}")
        }
        assert!(parse("12-31[u-ca=chinese]", Kind::MonthDay, &mut b()).is_err());
        assert!(parse("20200101T00", Kind::Instant, &mut b()).is_err());
        assert!(parse("20200101", Kind::Zoned, &mut b()).is_err())
    }
    #[test]
    fn options_and_limits() {
        assert_eq!(unit("microseconds"), Ok(Unit::Microsecond));
        assert!(unit("Years").is_err());
        assert!(mode("up").is_err());
        assert!(overflow("balance").is_err());
        assert!(Options {
            largest: Unit::Second,
            smallest: Unit::Hour,
            increment: 1,
            mode: Mode::HalfFloor
        }
        .validate()
        .is_err());
        assert_eq!(
            duration("P1D", &mut Budget { work: 1, ..b() }),
            Err(Error::Limit)
        );
        assert_eq!(
            duration(
                "P1D",
                &mut Budget {
                    cancel: &|| true,
                    ..b()
                }
            ),
            Err(Error::Cancelled)
        )
    }
}
