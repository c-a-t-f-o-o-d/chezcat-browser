//! Dates and times of day at which animations begin or end.
//! https://www.w3.org/TR/SMIL3/smil-timing.html#Timing-WallclockSyncValueSyntax
use std::time::{SystemTime, UNIX_EPOCH};

const MINUTE: f64 = 60_000.;
const DAY: f64 = 1440. * MINUTE;

/// What stands in `wallclock(…)`, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WallTime {
    /// The begin of the day. None is the day on which the document begins.
    day: Option<f64>,
    time: f64,
    /// How far its clock is ahead of UTC. None is the clock of the user.
    zone: Option<f64>,
}

/// The present, in milliseconds since 1970.
pub(crate) fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0., |time| (time.as_secs_f64() * 1000.).floor())
}

/// A number of exactly two digits below a limit.
fn two(text: &str, limit: u32) -> Option<f64> {
    (text.len() == 2 && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse::<u32>().ok())?.filter(|value| *value < limit).map(f64::from)
}

/// The day of a date, counted from 1970 in the Gregorian calendar.
fn date(text: &str) -> Option<f64> {
    let (year, rest) = text.split_once('-')?;
    let (month, day) = rest.split_once('-')?;
    if year.len() != 4 || !year.bytes().all(|b| b.is_ascii_digit()) { return None; }
    let (year, month, day) = (year.parse::<i64>().ok()?, two(month, 13)? as i64, two(day, 32)? as i64);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let longest = match month { 2 => 28 + i64::from(leap), 4 | 6 | 9 | 11 => 30, 1..=12 => 31, _ => return None };
    if !(1..=longest).contains(&day) { return None; }
    // Years that begin in March have their leap day at the end.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let before = year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    Some((before + (153 * month + 2) / 5 + day - 1 - 719_468) as f64)
}

/// A time of day and its zone.
fn clock(text: &str) -> Option<(f64, Option<f64>)> {
    let hours_and_minutes = |text: &str| text.split_once(':').and_then(|(hours, minutes)| Some((two(hours, 24)? * 60. + two(minutes, 60)?) * MINUTE));
    let (text, zone) = match text.find(['Z', '+', '-']) {
        Some(at) if &text[at..] == "Z" => (&text[..at], Some(0.)),
        Some(at) => {
            let sign = match text.as_bytes()[at] { b'+' => 1., b'-' => -1., _ => return None };
            (&text[..at], Some(sign * hours_and_minutes(&text[at + 1..])?))
        }
        None => (text, None),
    };
    let Some((minutes, seconds)) = text.get(..5).zip(text.get(5..)) else { return None };
    let mut time = hours_and_minutes(minutes)?;
    if !seconds.is_empty() {
        let (whole, fraction) = seconds.strip_prefix(':')?.split_once('.').map_or((seconds.get(1..)?, None), |(whole, fraction)| (whole, Some(fraction)));
        time += two(whole, 60)? * 1000.;
        if let Some(fraction) = fraction {
            if fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()) { return None; }
            time += format!("0.{fraction}").parse::<f64>().ok()? * 1000.;
        }
    }
    Some((time, zone))
}

impl WallTime {
    /// The text between the parentheses, with white space at its ends.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let (day, clock) = match text.split_once('T') {
            Some((day, time)) => (Some(date(day)?), clock(time)?),
            None if text.contains(':') => (None, clock(text)?),
            None => (Some(date(text)?), (0., None)),
        };
        Some(Self { day: day.map(|day| day * DAY), time: clock.0, zone: clock.1 })
    }

    /// The seconds from the begin of a document, which is in milliseconds since
    /// 1970, to this time. None is a time that the clock of the user has not.
    pub(crate) fn after(self, begin: f64) -> Option<f64> { self.seconds(begin, &crate::scripting::script_timezone::to_local, &crate::scripting::script_timezone::to_utc) }

    fn seconds(self, begin: f64, local: &dyn Fn(f64) -> Result<f64, String>, utc: &dyn Fn(f64) -> Result<f64, String>) -> Option<f64> {
        let day = match self.day { Some(day) => day, None => (local(begin).ok()? / DAY).floor() * DAY };
        // The conversion knows whole milliseconds.
        let (whole, rest) = ((day + self.time).floor(), (day + self.time).fract());
        let time = match self.zone { Some(zone) => whole - zone, None => utc(whole).ok()? };
        Some((time - begin + rest) / 1000.)
    }
}

#[cfg(test)]
#[path = "image_svg_wallclock_tests.rs"]
mod tests;
