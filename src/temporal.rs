//! ISO 8601 calendar and exact Temporal plain-value arithmetic.
#![allow(dead_code)]
pub const SECOND: i128 = 1_000_000_000;
pub const DAY: i128 = 86400 * SECOND;
pub const LIMIT: i128 = 100_000_000 * DAY;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Range,
    Increment,
    Unit,
    Sign,
    Syntax,
    Calendar,
    Offset,
    Zone,
    Ambiguous,
    Limit,
    Cancelled,
}
pub type Result<T> = std::result::Result<T, Error>;
pub struct Budget<'a> {
    pub work: usize,
    pub cancel: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    pub fn step(&mut self) -> Result<()> {
        if (self.cancel)() {
            return Err(Error::Cancelled);
        }
        self.work = self.work.checked_sub(1).ok_or(Error::Limit)?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overflow {
    Constrain,
    Reject,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unit {
    Year,
    Month,
    Week,
    Day,
    Hour,
    Minute,
    Second,
    Millisecond,
    Microsecond,
    Nanosecond,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Ceil,
    Floor,
    Expand,
    Trunc,
    HalfCeil,
    HalfFloor,
    HalfExpand,
    HalfTrunc,
    HalfEven,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    Time,
    DateTime,
    Instant,
    Duration,
}
impl Unit {
    pub fn ns(self) -> Result<i128> {
        use Unit::*;
        Ok(match self {
            Day => DAY,
            Hour => 3600 * SECOND,
            Minute => 60 * SECOND,
            Second => SECOND,
            Millisecond => 1_000_000,
            Microsecond => 1000,
            Nanosecond => 1,
            _ => return Err(Error::Unit),
        })
    }
    pub fn validate(self, n: i128, context: Context) -> Result<()> {
        use Unit::*;
        if !(1..=1_000_000_000).contains(&n) {
            return Err(Error::Increment);
        }
        if self <= Day {
            return match context {
                Context::Duration => Ok(()),
                Context::DateTime if self == Day && n == 1 => Ok(()),
                _ => Err(Error::Unit),
            };
        }
        let max = if context == Context::Instant {
            DAY / self.ns()?
        } else {
            match self {
                Hour => 24,
                Minute | Second => 60,
                _ => 1000,
            }
        };
        if max % n != 0 || (max == n && context != Context::Instant) {
            Err(Error::Increment)
        } else {
            Ok(())
        }
    }
}
pub fn round(x: i128, increment: i128, mode: Mode) -> Result<i128> {
    if increment <= 0 {
        return Err(Error::Increment);
    }
    let q = x / increment;
    let r = (x % increment).abs();
    if r == 0 {
        return Ok(x);
    }
    use Mode::*;
    let away = match mode {
        Ceil => x > 0,
        Floor => x < 0,
        Trunc => false,
        Expand => true,
        _ if r != increment - r => r > increment - r,
        HalfCeil => x > 0,
        HalfFloor => x < 0,
        HalfTrunc => false,
        HalfExpand => true,
        HalfEven => q % 2 != 0,
    };
    q.checked_add(if away { x.signum() } else { 0 })
        .and_then(|v| v.checked_mul(increment))
        .ok_or(Error::Range)
}
fn regulate(n: i64, lo: i64, hi: i64, o: Overflow) -> Result<i64> {
    if o == Overflow::Reject && !(lo..=hi).contains(&n) {
        Err(Error::Range)
    } else {
        Ok(n.clamp(lo, hi))
    }
}
pub fn leap(y: i32) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}
pub fn days(y: i32, m: u8) -> u8 {
    match m {
        2 => 28 + u8::from(leap(y)),
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    }
}
fn jan(y: i32) -> i64 {
    let t = i64::from(y) - 1;
    t * 365 + t.div_euclid(4) - t.div_euclid(100) + t.div_euclid(400) - 719162
}
fn weekday(n: i64) -> u8 {
    ((n + 3).rem_euclid(7) + 1) as u8
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Time(i128);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DateTime {
    date: Date,
    time: Time,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct YearMonth(i32, u8, u8);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MonthDay(Date);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Span {
    pub years: i64,
    pub months: i64,
    pub weeks: i64,
    pub days: i64,
    pub nanos: i128,
}
impl Date {
    pub fn new(y: i32, m: i64, d: i64, o: Overflow) -> Result<Self> {
        let month = regulate(m, 1, 12, o)? as u8;
        let day = regulate(d, 1, i64::from(days(y, month)), o)? as u8;
        let date = Self {
            year: y,
            month,
            day,
        };
        if !(-100000001..=100000000).contains(&date.epoch()) {
            return Err(Error::Range);
        }
        Ok(date)
    }
    pub fn ymd(self) -> (i32, u8, u8) {
        (self.year, self.month, self.day)
    }
    pub fn ordinal(self) -> u16 {
        let mut n = u16::from(self.day);
        for m in 1..self.month {
            n += u16::from(days(self.year, m))
        }
        n
    }
    pub fn epoch(self) -> i64 {
        jan(self.year) + i64::from(self.ordinal()) - 1
    }
    pub fn weekday(self) -> u8 {
        weekday(self.epoch())
    }
    pub fn week(self) -> (i32, u8) {
        let thursday = self.epoch() + 4 - i64::from(self.weekday());
        let mut y = self.year;
        if thursday < jan(y) {
            y -= 1
        } else if thursday >= jan(y + 1) {
            y += 1
        }
        (y, ((thursday - jan(y)) / 7 + 1) as u8)
    }
    pub fn from_epoch(n: i64) -> Result<Self> {
        if !(-100000001..=100000000).contains(&n) {
            return Err(Error::Range);
        }
        let (mut lo, mut hi) = (-271821, 275761);
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if jan(mid) > n {
                hi = mid
            } else {
                lo = mid
            }
        }
        let mut offset = n - jan(lo);
        for m in 1..=12 {
            let length = i64::from(days(lo, m));
            if offset < length {
                return Self::new(lo, i64::from(m), offset + 1, Overflow::Reject);
            }
            offset -= length
        }
        Err(Error::Range)
    }
    pub fn add(self, s: Span, o: Overflow) -> Result<Self> {
        let months = (i128::from(self.year) + i128::from(s.years)) * 12 + i128::from(self.month)
            - 1
            + i128::from(s.months);
        let y = i32::try_from(months.div_euclid(12)).map_err(|_| Error::Range)?;
        let m = months.rem_euclid(12) as u8 + 1;
        let d = regulate(i64::from(self.day), 1, i64::from(days(y, m)), o)? as u8;
        let n = i128::from(
            Self {
                year: y,
                month: m,
                day: d,
            }
            .epoch(),
        ) + i128::from(s.weeks) * 7
            + i128::from(s.days)
            + s.nanos / DAY;
        Self::from_epoch(n.try_into().map_err(|_| Error::Range)?)
    }
    pub fn until(self, end: Self, largest: Unit) -> Result<Span> {
        if largest > Unit::Day {
            return Err(Error::Unit);
        }
        let mut s = Span::default();
        if largest <= Unit::Month {
            let mut n =
                i64::from(end.year - self.year) * 12 + i64::from(end.month) - i64::from(self.month);
            if n > 0 && self.day > end.day {
                n -= 1
            } else if n < 0 && self.day < end.day {
                n += 1
            }
            if largest == Unit::Year {
                s.years = n / 12;
                n %= 12
            }
            s.months = n
        }
        s.days = end.epoch() - self.add(s, Overflow::Constrain)?.epoch();
        if largest == Unit::Week {
            s.weeks = s.days / 7;
            s.days %= 7
        }
        Ok(s)
    }
}
impl YearMonth {
    pub fn new(y: i32, m: i64, reference: i64, o: Overflow) -> Result<Self> {
        let m = regulate(m, 1, 12, o)? as u8;
        if !((-271821, 4)..=(275760, 9)).contains(&(y, m)) {
            return Err(Error::Range);
        }
        Ok(Self(
            y,
            m,
            regulate(reference, 1, i64::from(days(y, m)), o)? as u8,
        ))
    }
    pub fn fields(self) -> (i32, u8, u8) {
        (self.0, self.1, self.2)
    }
    pub fn date(self, d: i64, o: Overflow) -> Result<Date> {
        Date::new(self.0, self.1.into(), d, o)
    }
    pub fn add(self, s: Span, o: Overflow) -> Result<Self> {
        let negative = [s.years, s.months, s.weeks, s.days].iter().any(|&v| v < 0) || s.nanos < 0;
        let start = Date {
            year: self.0,
            month: self.1,
            day: if negative { days(self.0, self.1) } else { 1 },
        };
        if s.weeks == 0 && s.days == 0 && s.nanos / DAY == 0 {
            let n = (i128::from(self.0) + i128::from(s.years)) * 12 + i128::from(self.1) - 1
                + i128::from(s.months);
            let y = n.div_euclid(12).try_into().map_err(|_| Error::Range)?;
            let m = n.rem_euclid(12) as u8 + 1;
            if o == Overflow::Reject && start.day > days(y, m) {
                return Err(Error::Range);
            }
            return Self::new(y, m.into(), 1, o);
        }
        let d = start.add(s, o)?;
        Self::new(d.year, d.month.into(), 1, o)
    }
    pub fn until(self, other: Self, unit: Unit) -> Result<Span> {
        let n = i64::from(other.0 - self.0) * 12 + i64::from(other.1) - i64::from(self.1);
        let mut s = Span::default();
        match unit {
            Unit::Year => {
                s.years = n / 12;
                s.months = n % 12
            }
            Unit::Month => s.months = n,
            _ => return Err(Error::Unit),
        }
        Ok(s)
    }
}
impl MonthDay {
    pub fn new(m: i64, d: i64, y: i32, o: Overflow) -> Result<Self> {
        Ok(Self(Date::new(y, m, d, o)?))
    }
    pub fn reference(self) -> Date {
        self.0
    }
    pub fn in_year(self, y: i32, o: Overflow) -> Result<Date> {
        Date::new(y, self.0.month.into(), self.0.day.into(), o)
    }
}
impl Time {
    pub const ZERO: Self = Self(0);
    pub fn new(fields: [i64; 6], o: Overflow) -> Result<Self> {
        let mut n = 0i128;
        for (value, base) in fields.into_iter().zip([24, 60, 60, 1000, 1000, 1000]) {
            n = n * i128::from(base) + i128::from(regulate(value, 0, base - 1, o)?)
        }
        Ok(Self(n))
    }
    pub fn fields(self) -> [i64; 6] {
        let mut n = self.0;
        let mut values = [0; 6];
        for (i, base) in [24, 60, 60, 1000, 1000, 1000].into_iter().enumerate().rev() {
            values[i] = (n % base) as i64;
            n /= base
        }
        values
    }
    pub fn ns(self) -> i128 {
        self.0
    }
    pub fn add(self, n: i128) -> (i128, Self) {
        let t = self.0 + n.rem_euclid(DAY);
        (n.div_euclid(DAY) + t / DAY, Self(t % DAY))
    }
    pub fn until(self, end: Self) -> i128 {
        end.0 - self.0
    }
    pub fn rounded(self, u: Unit, n: i128, mode: Mode) -> Result<Self> {
        u.validate(n, Context::Time)?;
        Ok(Self(round(self.0, n * u.ns()?, mode)? % DAY))
    }
}
impl DateTime {
    pub fn new(date: Date, time: Time) -> Result<Self> {
        let dt = Self { date, time };
        if dt.epoch() <= -LIMIT - DAY || dt.epoch() >= LIMIT + DAY {
            return Err(Error::Range);
        }
        Ok(dt)
    }
    pub fn date(self) -> Date {
        self.date
    }
    pub fn time(self) -> Time {
        self.time
    }
    pub fn epoch(self) -> i128 {
        i128::from(self.date.epoch()) * DAY + self.time.0
    }
    pub fn from_epoch(n: i128) -> Result<Self> {
        let d = n.div_euclid(DAY).try_into().map_err(|_| Error::Range)?;
        Self::new(Date::from_epoch(d)?, Time(n.rem_euclid(DAY)))
    }
    pub fn add(self, mut s: Span, o: Overflow) -> Result<Self> {
        let (carry, t) = self.time.add(s.nanos);
        s.days = i64::try_from(i128::from(s.days) + carry).map_err(|_| Error::Range)?;
        s.nanos = 0;
        Self::new(self.date.add(s, o)?, t)
    }
    pub fn until(self, end: Self, largest: Unit) -> Result<Span> {
        if largest > Unit::Day {
            return Ok(Span {
                nanos: end.epoch() - self.epoch(),
                ..Default::default()
            });
        }
        let mut n = self.time.until(end.time);
        let mut target = end.date;
        if n.signum() == i128::from((self.date.epoch() - end.date.epoch()).signum()) && n != 0 {
            target = Date::from_epoch(target.epoch() + n.signum() as i64)?;
            n -= n.signum() * DAY
        }
        Ok(Span {
            nanos: n,
            ..self.date.until(target, largest)?
        })
    }
    pub fn rounded(self, u: Unit, n: i128, mode: Mode) -> Result<Self> {
        u.validate(n, Context::DateTime)?;
        Self::from_epoch(
            i128::from(self.date.epoch()) * DAY + round(self.time.0, n * u.ns()?, mode)?,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use Overflow::*;
    fn date(y: i32, m: i64, d: i64) -> Date {
        Date::new(y, m, d, Reject).unwrap()
    }
    #[test]
    fn boundaries_and_epoch() {
        assert_eq!(date(1970, 1, 1).epoch(), 0);
        assert_eq!(
            Date::from_epoch(-100000001).unwrap().ymd(),
            (-271821, 4, 19)
        );
        assert_eq!(Date::from_epoch(100000000).unwrap().ymd(), (275760, 9, 13));
        for n in [-LIMIT - DAY + 1, -LIMIT, -1, 0, 1, LIMIT, LIMIT + DAY - 1] {
            assert_eq!(DateTime::from_epoch(n).unwrap().epoch(), n)
        }
        for n in [i128::MIN, -LIMIT - DAY, LIMIT + DAY, i128::MAX] {
            assert!(DateTime::from_epoch(n).is_err())
        }
        assert_eq!(
            DateTime::from_epoch(-1).unwrap().time.fields(),
            [23, 59, 59, 999, 999, 999]
        );
        assert!(YearMonth::new(-271821, 4, 1, Reject).is_ok());
        assert!(YearMonth::new(275760, 10, 1, Reject).is_err())
    }
    #[test]
    fn gregorian_cycle_and_week() {
        for y in -400..=400 {
            for m in 1..=12 {
                let v = date(y, m.into(), days(y, m).into());
                assert_eq!(Date::from_epoch(v.epoch()).unwrap(), v)
            }
        }
        assert_eq!(date(2021, 1, 1).week(), (2020, 53));
        assert_eq!(date(2019, 12, 30).week(), (2020, 1));
        assert_eq!(date(2000, 12, 31).ordinal(), 366);
        assert_eq!(date(1900, 12, 31).ordinal(), 365)
    }
    #[test]
    fn month_boundaries() {
        let jan = date(2023, 1, 31);
        let feb = date(2023, 2, 28);
        let m = Span {
            months: 1,
            ..Span::default()
        };
        assert_eq!(jan.add(m, Constrain), Ok(feb));
        assert_eq!(jan.add(m, Reject), Err(Error::Range));
        assert_eq!(jan.until(feb, Unit::Month).unwrap().days, 28);
        assert_eq!(jan.until(date(2023, 3, 30), Unit::Month).unwrap().days, 30);
        let md = MonthDay::new(2, 29, 1972, Reject).unwrap();
        assert_eq!(md.in_year(2023, Constrain), Ok(feb));
        assert!(md.in_year(2023, Reject).is_err());
        assert!(jan
            .add(
                Span {
                    months: i64::MAX,
                    ..m
                },
                Reject
            )
            .is_err())
    }
    #[test]
    fn signed_differences() {
        let a = DateTime::from_epoch(-1).unwrap();
        let z = DateTime::new(date(2024, 3, 1), Time::ZERO).unwrap();
        for (start, end) in [(a, z), (z, a)] {
            for unit in [Unit::Year, Unit::Month, Unit::Week, Unit::Day, Unit::Hour] {
                let s = start.until(end, unit).unwrap();
                assert_eq!(start.add(s, Constrain).unwrap(), end)
            }
        }
        assert_eq!(a.rounded(Unit::Day, 1, Mode::HalfEven).unwrap().epoch(), 0)
    }
    #[test]
    fn ties_and_increments() {
        use Mode::*;
        for (m, a, b) in [
            (Ceil, 4, -2),
            (Floor, 2, -4),
            (Expand, 4, -4),
            (Trunc, 2, -2),
            (HalfExpand, 4, -4),
            (HalfTrunc, 2, -2),
            (HalfCeil, 4, -2),
            (HalfFloor, 2, -4),
            (HalfEven, 4, -4),
        ] {
            assert_eq!(round(3, 2, m), Ok(a));
            assert_eq!(round(-3, 2, m), Ok(b))
        }
        assert_eq!(round(-5, 2, HalfEven), Ok(-4));
        assert!(round(i128::MAX, 2, Ceil).is_err());
        assert!(round(i128::MIN, 3, Floor).is_err());
        assert!(Unit::Hour.validate(24, Context::Time).is_err());
        assert!(Unit::Hour.validate(24, Context::Instant).is_ok());
        assert!(Unit::Minute.validate(7, Context::Time).is_err());
        assert!(Unit::Day.validate(2, Context::DateTime).is_err());
        assert!(Unit::Microsecond.validate(250, Context::Duration).is_ok())
    }
    #[test]
    fn constrained_fields_and_carry() {
        assert_eq!(
            Time::new([30, -1, 60, 0, 0, 0], Constrain)
                .unwrap()
                .fields(),
            [23, 0, 59, 0, 0, 0]
        );
        assert!(Time::new([0, 60, 0, 0, 0, 0], Reject).is_err());
        let t = Time::ZERO.add(-1);
        assert_eq!(t.0, -1);
        assert_eq!(t.1.rounded(Unit::Minute, 15, Mode::Ceil), Ok(Time::ZERO));
        for n in [i128::MAX, i128::MIN] {
            assert_eq!(Time::ZERO.add(n).1.ns(), n.rem_euclid(DAY))
        }
    }
}
