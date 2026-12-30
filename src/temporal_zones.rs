//! Instants and ISO zoned arithmetic with caller-provided transition data.
#![allow(dead_code)]
use crate::temporal::*;
use crate::temporal_durations::{parse_offset, Duration, Parsed};
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Instant(i128);
#[derive(Clone, Copy, Debug)]
pub struct Change {
    pub at: i128,
    pub after: i128,
}
#[derive(Clone, Copy, Debug)]
pub struct Table<'a> {
    pub initial: i128,
    pub changes: &'a [Change],
}
pub trait Zones {
    fn transitions(&self, name: &str) -> Option<Table<'_>>;
}
#[derive(Clone, Copy, Debug)]
pub struct Zone<'a>(Table<'a>);
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Disambiguation {
    Earlier,
    Later,
    Compatible,
    Reject,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Offset {
    Use,
    Prefer,
    Ignore,
    Reject,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Match {
    Exact,
    Minutes,
}
fn offset(n: i128) -> Result<i128> {
    if n.unsigned_abs() >= DAY as u128 {
        Err(Error::Offset)
    } else {
        Ok(n)
    }
}
impl Instant {
    pub fn new(n: i128) -> Result<Self> {
        if !(-LIMIT..=LIMIT).contains(&n) {
            return Err(Error::Range);
        }
        Ok(Self(n))
    }
    pub fn epoch(self) -> i128 {
        self.0
    }
    pub fn add(self, n: i128) -> Result<Self> {
        Self::new(self.0.checked_add(n).ok_or(Error::Range)?)
    }
    pub fn until(self, end: Self) -> i128 {
        end.0 - self.0
    }
    pub fn rounded(self, u: Unit, n: i128, mode: Mode) -> Result<Self> {
        u.validate(n, Context::Instant)?;
        let m = match mode {
            Mode::Trunc => Mode::Floor,
            Mode::Expand => Mode::Ceil,
            Mode::HalfExpand => Mode::HalfCeil,
            Mode::HalfTrunc => Mode::HalfFloor,
            x => x,
        };
        Self::new(round(self.0, u.ns()? * n, m)?)
    }
}
impl<'a> Zone<'a> {
    pub fn fixed(n: i128) -> Result<Self> {
        if offset(n)? % (60 * SECOND) != 0 {
            return Err(Error::Offset);
        }
        Ok(Self(Table {
            initial: n,
            changes: &[],
        }))
    }
    pub fn lookup(name: &str, z: &'a dyn Zones, b: &mut Budget) -> Result<Self> {
        b.step()?;
        if name.starts_with(['+', '-']) {
            return Self::fixed(parse_offset(name, false)?);
        }
        if name.eq_ignore_ascii_case("UTC") {
            return Self::fixed(0);
        }
        let table = z.transitions(name).ok_or(Error::Zone)?;
        Self::new(table, b)
    }
    pub fn new(t: Table<'a>, b: &mut Budget) -> Result<Self> {
        b.step()?;
        let mut last = None;
        let mut old = offset(t.initial)?;
        for c in t.changes {
            b.step()?;
            Instant::new(c.at)?;
            if last.is_some_and(|n| n >= c.at) || (offset(c.after)? - old).abs() > DAY {
                return Err(Error::Zone);
            }
            last = Some(c.at);
            old = c.after
        }
        Ok(Self(t))
    }
    pub fn at(self, t: Instant) -> i128 {
        let i = self.0.changes.partition_point(|c| c.at <= t.0);
        if i == 0 {
            self.0.initial
        } else {
            self.0.changes[i - 1].after
        }
    }
    pub fn local(self, t: Instant) -> Result<DateTime> {
        DateTime::from_epoch(t.0 + self.at(t))
    }
    pub fn transition(self, t: Instant, next: bool) -> Option<Change> {
        let a = self.0.changes;
        let i = a.partition_point(|x| if next { x.at <= t.0 } else { x.at < t.0 });
        a.get(if next { i } else { i.checked_sub(1)? }).copied()
    }
    fn candidates(
        self,
        wall: i128,
        b: &mut Budget,
    ) -> Result<(Vec<Instant>, Option<(i128, i128, i128)>)> {
        let mut found = vec![];
        let mut gap = None;
        let mut old = self.0.initial;
        let mut start = None;
        for c in self.0.changes {
            b.step()?;
            let n = wall - old;
            if n < c.at && start.is_none_or(|v| n >= v) {
                found.push(Instant::new(n)?)
            }
            if (c.at + old..c.at + c.after).contains(&wall) {
                gap = Some((c.at, old, c.after))
            }
            old = c.after;
            start = Some(c.at)
        }
        let n = wall - old;
        if start.is_none_or(|v| n >= v) {
            found.push(Instant::new(n)?)
        }
        Ok((found, gap))
    }
    pub fn resolve(
        self,
        dt: DateTime,
        dis: Disambiguation,
        hint: Option<i128>,
        choice: Offset,
        precision: Match,
        b: &mut Budget,
    ) -> Result<Instant> {
        b.step()?;
        let wall = dt.epoch();
        if let Some(x) = hint {
            offset(x)?;
            if choice == Offset::Use {
                return Instant::new(wall - x);
            }
        }
        let (v, gap) = self.candidates(wall, b)?;
        if let Some(x) = hint.filter(|_| matches!(choice, Offset::Prefer | Offset::Reject)) {
            for &t in &v {
                b.step()?;
                let y = wall - t.0;
                if y == x
                    || precision == Match::Minutes && round(y, 60 * SECOND, Mode::HalfExpand)? == x
                {
                    return Ok(t);
                }
            }
            if choice == Offset::Reject {
                return Err(Error::Offset);
            }
        }
        if v.len() != 1 && dis == Disambiguation::Reject {
            return Err(Error::Ambiguous);
        }
        if !v.is_empty() {
            return Ok(if dis == Disambiguation::Later {
                v[v.len() - 1]
            } else {
                v[0]
            });
        }
        let (_, old, new) = gap.ok_or(Error::Zone)?;
        let delta = new - old;
        let earlier = dis == Disambiguation::Earlier;
        let adjusted = wall + if earlier { -delta } else { delta };
        let (a, _) = self.candidates(adjusted, b)?;
        if earlier { a.first() } else { a.last() }
            .copied()
            .ok_or(Error::Zone)
    }
    pub fn from_text(
        self,
        p: &Parsed,
        dis: Disambiguation,
        o: Offset,
        b: &mut Budget,
    ) -> Result<Instant> {
        if p.time.is_none() {
            return self.start(p.date.ok_or(Error::Syntax)?, b);
        }
        if p.z {
            return Instant::new(p.instant()?);
        }
        self.resolve(p.local()?, dis, p.offset, o, Match::Minutes, b)
    }
    pub fn start(self, date: Date, b: &mut Budget) -> Result<Instant> {
        b.step()?;
        let (v, gap) = self.candidates(i128::from(date.epoch()) * DAY, b)?;
        if let Some(t) = v.first() {
            return Ok(*t);
        }
        Instant::new(gap.ok_or(Error::Zone)?.0)
    }
    pub fn hours(self, date: Date, b: &mut Budget) -> Result<f64> {
        let a = self.start(date, b)?;
        let z = self.start(Date::from_epoch(date.epoch() + 1)?, b)?;
        Ok(a.until(z) as f64 / (3600 * SECOND) as f64)
    }
    pub fn add(self, t: Instant, d: Duration, o: Overflow, b: &mut Budget) -> Result<Instant> {
        b.step()?;
        let mut s = d.span();
        let elapsed = s.nanos;
        s.nanos = 0;
        if s == Span::default() {
            return t.add(elapsed);
        }
        let dt = self.local(t)?.add(s, o)?;
        self.resolve(
            dt,
            Disambiguation::Compatible,
            None,
            Offset::Ignore,
            Match::Exact,
            b,
        )?
        .add(elapsed)
    }
    pub fn until(
        self,
        t: Instant,
        end: Instant,
        largest: Unit,
        b: &mut Budget,
    ) -> Result<Duration> {
        b.step()?;
        let elapsed = t.until(end);
        let a = self.local(t)?;
        let z = self.local(end)?;
        if largest > Unit::Day || a.date() == z.date() {
            return Duration::balanced(
                Span {
                    nanos: elapsed,
                    ..Default::default()
                },
                largest.max(Unit::Hour),
            );
        }
        let sign = elapsed.signum();
        for correction in 0..=if sign > 0 { 2 } else { 1 } {
            let day = Date::from_epoch(z.date().epoch() - sign as i64 * correction)?;
            let anchor = if day == a.date() {
                t
            } else {
                self.resolve(
                    DateTime::new(day, a.time())?,
                    Disambiguation::Compatible,
                    None,
                    Offset::Ignore,
                    Match::Exact,
                    b,
                )?
            };
            let rem = anchor.until(end);
            if rem.signum() == sign || rem == 0 {
                let span = a.date().until(day, largest)?;
                let mut v = Duration::balanced(
                    Span {
                        nanos: rem,
                        ..Default::default()
                    },
                    Unit::Hour,
                )?
                .fields();
                v[..4].copy_from_slice(&[
                    span.years.into(),
                    span.months.into(),
                    span.weeks.into(),
                    span.days.into(),
                ]);
                return Duration::new(v);
            }
        }
        Err(Error::Zone)
    }
    pub fn rounded(
        self,
        t: Instant,
        u: Unit,
        n: i128,
        mode: Mode,
        b: &mut Budget,
    ) -> Result<Instant> {
        b.step()?;
        let local = self.local(t)?;
        u.validate(n, Context::DateTime)?;
        if u == Unit::Day {
            let day = local.date();
            let a = self.start(day, b)?;
            let z = self.start(Date::from_epoch(day.epoch() + 1)?, b)?;
            return a.add(round(a.until(t), a.until(z), mode)?);
        }
        self.resolve(
            local.rounded(u, n, mode)?,
            Disambiguation::Compatible,
            Some(self.at(t)),
            Offset::Prefer,
            Match::Exact,
            b,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::temporal_durations::{duration, parse, Kind};
    const H: i128 = 3600 * SECOND;
    struct Test;
    impl Zones for Test {
        fn transitions(&self, name: &str) -> Option<Table<'_>> {
            if name != "Test/City" {
                return None;
            }
            Some(Table {
                initial: 0,
                changes: &[
                    Change {
                        at: 2 * H,
                        after: H,
                    },
                    Change {
                        at: DAY + H,
                        after: 0,
                    },
                ],
            })
        }
    }
    fn b() -> Budget<'static> {
        Budget {
            work: 1000,
            cancel: &|| false,
        }
    }
    fn zone() -> Zone<'static> {
        Zone::lookup("Test/City", &Test, &mut b()).unwrap()
    }
    fn local(t: i128) -> DateTime {
        DateTime::from_epoch(t).unwrap()
    }
    fn resolve(n: i128, dis: Disambiguation) -> Result<i128> {
        zone()
            .resolve(local(n), dis, None, Offset::Ignore, Match::Exact, &mut b())
            .map(Instant::epoch)
    }
    #[test]
    fn gap_and_fold() {
        use Disambiguation::*;
        let gap = 5 * H / 2;
        let fold = DAY + 3 * H / 2;
        for (d, x, y) in [
            (Earlier, gap - H, fold - H),
            (Later, gap, fold),
            (Compatible, gap, fold - H),
        ] {
            assert_eq!(resolve(gap, d), Ok(x));
            assert_eq!(resolve(fold, d), Ok(y))
        }
        for n in [gap, fold] {
            assert_eq!(resolve(n, Reject), Err(Error::Ambiguous))
        }
    }
    #[test]
    fn day_vs_elapsed() {
        let z = zone();
        let a = Instant(0);
        let day = z
            .add(
                a,
                duration("P1D", &mut b()).unwrap(),
                Overflow::Reject,
                &mut b(),
            )
            .unwrap();
        assert_eq!(day.0, 23 * H);
        assert_eq!(z.hours(local(0).date(), &mut b()), Ok(23.));
        assert_eq!(z.hours(local(DAY).date(), &mut b()), Ok(25.));
        let later = z
            .add(
                a,
                duration("PT24H", &mut b()).unwrap(),
                Overflow::Reject,
                &mut b(),
            )
            .unwrap();
        assert_eq!(later.0, DAY);
        assert_eq!(
            z.until(a, later, Unit::Day, &mut b()).unwrap().iso(),
            "P1DT1H"
        );
        assert_eq!(z.until(day, a, Unit::Day, &mut b()).unwrap().iso(), "-P1D");
        assert_eq!(
            z.rounded(Instant(12 * H), Unit::Day, 1, Mode::HalfExpand, &mut b()),
            Ok(day)
        )
    }
    #[test]
    fn offset_options() {
        let p = parse("1970-01-02T01:30+00:00[Test/City]", Kind::Zoned, &mut b()).unwrap();
        for (o, n) in [
            (Offset::Use, 3),
            (Offset::Ignore, 1),
            (Offset::Reject, 3),
            (Offset::Prefer, 3),
        ] {
            assert_eq!(
                zone().from_text(&p, Disambiguation::Compatible, o, &mut b()),
                Ok(Instant(DAY + n * H / 2))
            )
        }
        let z = Zone::new(
            Table {
                initial: 90 * SECOND,
                changes: &[],
            },
            &mut b(),
        )
        .unwrap();
        for (precision, ok) in [(Match::Minutes, true), (Match::Exact, false)] {
            assert_eq!(
                z.resolve(
                    local(0),
                    Disambiguation::Reject,
                    Some(120 * SECOND),
                    Offset::Reject,
                    precision,
                    &mut b()
                )
                .is_ok(),
                ok
            )
        }
    }
    #[test]
    fn midnight_and_skipped_day() {
        let z = Zone::new(
            Table {
                initial: -H,
                changes: &[Change {
                    at: H,
                    after: 23 * H,
                }],
            },
            &mut b(),
        )
        .unwrap();
        assert_eq!(z.hours(local(0).date(), &mut b()), Ok(0.));
        assert_eq!(z.start(local(0).date(), &mut b()), Ok(Instant(H)));
        assert_eq!(z.transition(Instant(0), true).unwrap().at, H);
        assert!(z.transition(Instant(H), false).is_none())
    }
    #[test]
    fn fixed_zones_and_instant_rounding() {
        let z = Zone::lookup("-05:30", &Test, &mut b()).unwrap();
        assert_eq!(z.at(Instant(0)), -11 * H / 2);
        assert_eq!(
            Instant(-1).rounded(Unit::Hour, 1, Mode::Trunc),
            Ok(Instant(-H))
        );
        assert_eq!(
            Instant(-H / 2).rounded(Unit::Hour, 1, Mode::HalfExpand),
            Ok(Instant(0))
        );
        assert!(Instant::new(LIMIT + 1).is_err());
        assert!(Instant(LIMIT).add(i128::MAX).is_err())
    }
    #[test]
    fn bad_zone_and_cancel() {
        assert!(Zone::lookup("City", &Test, &mut b()).is_err());
        assert!(Zone::fixed(DAY).is_err());
        assert!(Zone::fixed(SECOND).is_err());
        assert!(Zone::new(
            Table {
                initial: 0,
                changes: &[Change { at: 1, after: 0 }, Change { at: 0, after: 1 }]
            },
            &mut b()
        )
        .is_err());
        assert_eq!(
            zone().start(
                local(0).date(),
                &mut Budget {
                    cancel: &|| true,
                    ..b()
                }
            ),
            Err(Error::Cancelled)
        )
    }
}
