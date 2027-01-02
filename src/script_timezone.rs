//! Browser host calendar rules on Windows, fixed UTC on the headless host.
//! A page process does not reach the rules of Windows, so its window reads them.
//! No OS settings are changed. UTC Date operations remain independent.
//! https://learn.microsoft.com/en-us/windows/win32/api/timezoneapi/

/// What holds in one year: minutes, and the days on which the time changes,
/// as year, month, day of the week, day, hour, minute, second, millisecond.
/// The offsets are what Windows adds to UTC, each from its instant on.
#[derive(Clone, Debug)]
pub(crate) struct Year { bias: i32, standard: [u16; 8], standard_bias: i32, daylight: [u16; 8], daylight_bias: i32, offsets: Vec<(f64, f64)> }
crate::wire::wire!(struct Year { bias, standard, standard_bias, daylight, daylight_bias, offsets });

/// For a page process: the rules of its window for a year.
#[cfg(windows)]
pub(crate) fn year(year: u16) -> Option<Year> { native::year(year) }
#[cfg(not(windows))]
pub(crate) fn year(_: u16) -> Option<Year> { None }

#[cfg(windows)]
mod native {
    use super::Year;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex, PoisonError};

    const EPOCH_MS: i128 = 11_644_473_600_000;
    const MIN_MS: f64 = -(EPOCH_MS as f64);

    #[repr(C)]
    #[derive(Clone, Copy, Default, PartialEq)]
    struct SystemTime { year: u16, month: u16, weekday: u16, day: u16,
        hour: u16, minute: u16, second: u16, millisecond: u16 }
    #[repr(C)]
    #[derive(Default)]
    struct FileTime { low: u32, high: u32 }
    #[repr(C)]
    #[derive(Clone, Copy, Default, PartialEq)]
    struct Rules { bias: i32, standard_name: [u16;32], standard_date: SystemTime,
        standard_bias: i32, daylight_name: [u16;32], daylight_date: SystemTime, daylight_bias: i32 }
    #[repr(C)]
    #[derive(Clone, Copy, PartialEq)]
    struct Dynamic { rules: Rules, key: [u16;128], disabled: u8 }
    impl Default for Dynamic {
        fn default() -> Self {
            // POD structure: every field is an integer or integer array.
            unsafe { std::mem::zeroed() }
        }
    }
    const _: [();16] = [();std::mem::size_of::<SystemTime>()];
    const _: [();8] = [();std::mem::size_of::<FileTime>()];
    const _: [();172] = [();std::mem::size_of::<Rules>()];
    const _: [();432] = [();std::mem::size_of::<Dynamic>()];

    #[link(name="kernel32")]
    unsafe extern "system" {
        fn GetDynamicTimeZoneInformation(info: *mut Dynamic) -> u32;
        fn GetTimeZoneInformationForYear(year: u16, zone: *const Dynamic, info: *mut Rules) -> i32;
        fn FileTimeToSystemTime(input: *const FileTime, output: *mut SystemTime) -> i32;
        fn SystemTimeToFileTime(input: *const SystemTime, output: *mut FileTime) -> i32;
        fn SystemTimeToTzSpecificLocalTimeEx(zone: *const Dynamic, input: *const SystemTime, output: *mut SystemTime) -> i32;
        #[cfg(test)]
        fn SystemTimeToTzSpecificLocalTime(zone: *const Rules, input: *const SystemTime, output: *mut SystemTime) -> i32;
    }
    #[cfg(test)]
    #[link(name="advapi32")]
    unsafe extern "system" {
        fn EnumDynamicTimeZoneInformation(index: u32, info: *mut Dynamic) -> u32;
    }

    fn system_time(ms: f64) -> Result<SystemTime, String> {
        if !ms.is_finite() || ms.fract() != 0.0 || ms.abs() > 1_000_000_000_000_000.0 {
            return Err("Date is outside the Windows timezone calendar range.".into());
        }
        let ticks = ((ms as i128) + EPOCH_MS).checked_mul(10_000)
            .filter(|ticks| (0..=i64::MAX as i128).contains(ticks))
            .ok_or("Date is outside the Windows timezone calendar range.")? as u64;
        let file = FileTime { low: ticks as u32, high: (ticks >> 32) as u32 };
        let mut value = SystemTime::default();
        if unsafe { FileTimeToSystemTime(&file, &mut value) } == 0 || !(1601..=30827).contains(&value.year) {
            return Err("Windows could not represent this timezone calendar date.".into());
        }
        Ok(value)
    }

    fn wall_time(value: &SystemTime) -> Result<f64, String> {
        if !(1601..=30827).contains(&value.year) { return Err("Date is outside the Windows timezone calendar range.".into()); }
        let mut file = FileTime::default();
        if unsafe { SystemTimeToFileTime(value, &mut file) } == 0 {
            return Err("Windows could not convert this timezone calendar date.".into());
        }
        let ticks = (u64::from(file.high) << 32) | u64::from(file.low);
        if ticks % 10_000 != 0 { return Err("Windows timezone conversion returned a fractional millisecond.".into()); }
        Ok((i128::from(ticks / 10_000) - EPOCH_MS) as f64)
    }

    impl From<SystemTime> for [u16; 8] {
        fn from(time: SystemTime) -> Self { [time.year, time.month, time.weekday, time.day, time.hour, time.minute, time.second, time.millisecond] }
    }
    impl From<[u16; 8]> for SystemTime {
        fn from([year, month, weekday, day, hour, minute, second, millisecond]: [u16; 8]) -> Self { Self { year, month, weekday, day, hour, minute, second, millisecond } }
    }
    impl Year {
        fn rules(&self) -> Rules {
            Rules { bias: self.bias, standard_date: self.standard.into(), standard_bias: self.standard_bias, daylight_date: self.daylight.into(), daylight_bias: self.daylight_bias, ..Rules::default() }
        }

        /// What is added to an instant of this year.
        fn offset(&self, utc: f64) -> Option<f64> {
            let after = self.offsets.partition_point(|(from, _)| *from <= utc);
            Some(self.offsets.get(after.checked_sub(1)?)?.1)
        }
    }

    pub(super) fn year(year: u16) -> Option<Year> { Zone::current().ok()?.year(year).ok() }

    /// The years that the window has told, and the zone that they belong to.
    static TOLD: Mutex<Option<(Dynamic, BTreeMap<u16, Arc<Year>>)>> = Mutex::new(None);

    fn told(zone: &Dynamic, year: u16) -> Result<Arc<Year>, String> {
        let kept = || TOLD.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((of, years)) = &*kept() { if of == zone { if let Some(year) = years.get(&year) { return Ok(year.clone()); } } }
        let new = Arc::new(crate::loader::page_files::year(year).ok_or("Windows year-specific timezone rules are unavailable.")?);
        let mut kept = kept();
        match &mut *kept {
            Some((of, years)) if of == zone => { years.insert(year, new.clone()); }
            other => *other = Some((*zone, BTreeMap::from([(year, new.clone())]))),
        }
        Ok(new)
    }

    struct Zone {
        info: Dynamic, maximum: f64,
        /// Whether the window has the rules.
        away: bool,
        #[cfg(test)]
        fixed_rules_forward: bool,
    }
    impl Zone {
        fn new(info: Dynamic) -> Result<Self, String> {
            let maximum = wall_time(&SystemTime { year:30827, month:12, day:31,
                hour:23, minute:59, second:59, millisecond:999, ..SystemTime::default() })?;
            Ok(Self { info, maximum, away: crate::loader::page_files::away(), #[cfg(test)] fixed_rules_forward:false })
        }
        fn current() -> Result<Self, String> {
            let mut info = Dynamic::default();
            if unsafe { GetDynamicTimeZoneInformation(&mut info) } == u32::MAX {
                return Err("Windows timezone information is unavailable.".into());
            }
            Self::new(info)
        }
        fn in_range(&self, ms: f64) -> bool { ms >= MIN_MS && ms <= self.maximum && ms.fract() == 0.0 }
        fn local(&self, utc: f64) -> Result<f64, String> {
            let input = system_time(utc)?;
            let mut output = SystemTime::default();
            if self.away {
                let offset = told(&self.info, input.year)?.offset(utc).ok_or("Windows UTC-to-local timezone conversion failed.")?;
                return Ok(utc + offset);
            }
            // The Ex API requires a registered timezone key. Explicit synthetic
            // constant-rule fixtures use the real older forward API; production
            // and default-profile tests always use the Ex snapshot path.
            #[cfg(test)]
            let success = if self.fixed_rules_forward {
                unsafe { SystemTimeToTzSpecificLocalTime(&self.info.rules, &input, &mut output) }
            } else { unsafe { SystemTimeToTzSpecificLocalTimeEx(&self.info, &input, &mut output) } };
            #[cfg(not(test))]
            let success = unsafe { SystemTimeToTzSpecificLocalTimeEx(&self.info, &input, &mut output) };
            if success == 0 {
                return Err("Windows UTC-to-local timezone conversion failed.".into());
            }
            wall_time(&output)
        }
        fn rules(&self, year: u16) -> Result<Rules, String> {
            if self.away { return Ok(told(&self.info, year)?.rules()); }
            if self.info.disabled != 0 { return Ok(self.info.rules); }
            let mut rules = Rules::default();
            if unsafe { GetTimeZoneInformationForYear(year, &self.info, &mut rules) } == 0 {
                return Err("Windows year-specific timezone rules are unavailable.".into());
            }
            Ok(rules)
        }
        /// Asks Windows for a whole year, once a day, and looks for the instant
        /// of each change between two days.
        fn year(&self, year: u16) -> Result<Year, String> {
            const DAY: f64 = 86_400_000.0;
            let rules = self.rules(year)?;
            let first = wall_time(&SystemTime { year, month:1, day:1, ..SystemTime::default() })?.max(MIN_MS);
            let last = if year == 30827 { self.maximum } else { wall_time(&SystemTime { year:year+1, month:1, day:1, ..SystemTime::default() })? - 1.0 };
            let mut probes: Vec<f64> = (0..366).map(|day| first + f64::from(day) * DAY).filter(|at| *at < last).collect();
            probes.push(last);
            let offset = |utc: f64| Ok::<_, String>(self.local(utc)? - utc);
            let mut offsets: Vec<(f64, f64)> = Vec::new();
            let mut before = first;
            for at in probes {
                // The time of an instant at the end of the calendar has no form.
                let Ok(new) = offset(at) else { continue };
                if offsets.is_empty() { offsets.push((at, new)); }
                while let Some(&(_, old)) = offsets.last().filter(|(_, old)| *old != new) {
                    let (mut same, mut other) = (before, at);
                    while other - same > 1.0 {
                        let middle = ((same + other) / 2.0).floor();
                        if offset(middle)? == old { same = middle; } else { other = middle; }
                    }
                    offsets.push((other, offset(other)?));
                    before = other;
                }
                before = at;
            }
            Ok(Year { bias: rules.bias, standard: rules.standard_date.into(), standard_bias: rules.standard_bias,
                daylight: rules.daylight_date.into(), daylight_bias: rules.daylight_bias, offsets })
        }
        fn utc(&self, local: f64) -> Result<f64, String> {
            let year = system_time(local)?.year;
            let mut years = Vec::new();
            let mut biases = Vec::new();
            for year in year.saturating_sub(1).max(1601)..=year.saturating_add(1).min(30827) {
                let rules = self.rules(year)?;
                let (standard, daylight) = rule_biases(&rules)?;
                if !biases.contains(&standard) { biases.push(standard); }
                if let Some(daylight) = daylight {
                    if !biases.contains(&daylight) { biases.push(daylight); }
                }
                years.push((year, rules));
            }
            let mut earliest: Option<f64> = None;
            for &bias in &biases {
                let utc = local + bias as f64 * 60_000.0;
                if self.in_range(utc) && self.local(utc)? == local && earliest.is_none_or(|best| utc < best) {
                    earliest = Some(utc);
                }
            }
            if let Some(utc) = earliest { return Ok(utc); }

            // A gap uses the offset immediately BEFORE the transition. Verify
            // every proposed event through the same forward mapping, including
            // year-boundary political changes; never guess from current bias.
            let mut events = Vec::new();
            for (year, rules) in years {
                let (standard, daylight) = rule_biases(&rules)?;
                if let Some(daylight) = daylight {
                    for (rule, before) in [(rules.daylight_date, standard), (rules.standard_date, daylight)] {
                        if let Some(wall) = transition(year, rule)? { events.push(wall + before as f64 * 60_000.0); }
                    }
                }
                let january = wall_time(&SystemTime { year, month:1, day:1, ..SystemTime::default() })?;
                events.push(january);
                for &bias in &biases { events.push(january + bias as f64 * 60_000.0); }
            }
            let mut result = None;
            for event in events {
                if !self.in_range(event-1.0) || !self.in_range(event) { continue; }
                let before = self.local(event-1.0)? - (event-1.0);
                let after = self.local(event)? - event;
                if after > before && local >= event + before && local < event + after {
                    let utc = local - before;
                    if !self.in_range(utc) { continue; }
                    if result.is_some_and(|old| old != utc) { return Err("Windows local-time gap mapping is ambiguous.".into()); }
                    result = Some(utc);
                }
            }
            result.ok_or_else(|| "Windows local-time timezone mapping is unavailable for this date.".into())
        }
    }

    fn rule_biases(rules: &Rules) -> Result<(i64, Option<i64>), String> {
        match (rules.standard_date.month == 0, rules.daylight_date.month == 0) {
            (true,true) => Ok((i64::from(rules.bias), None)),
            (false,false) => Ok((i64::from(rules.bias)+i64::from(rules.standard_bias),
                Some(i64::from(rules.bias)+i64::from(rules.daylight_bias)))),
            _ => Err("Windows timezone has an incomplete transition rule pair.".into()),
        }
    }

    fn transition(year: u16, mut rule: SystemTime) -> Result<Option<f64>, String> {
        if rule.month == 0 { return Ok(None); }
        if rule.year != 0 { return if rule.year == year { wall_time(&rule).map(Some) } else { Ok(None) }; }
        if !(1..=12).contains(&rule.month) || !(1..=5).contains(&rule.day) || rule.weekday > 6 {
            return Err("Windows timezone transition rule is invalid.".into());
        }
        let first = wall_time(&SystemTime { year, month:rule.month, day:1, ..SystemTime::default() })?;
        let first_weekday = system_time(first)?.weekday;
        let mut day = 1 + (rule.weekday + 7 - first_weekday) % 7 + (rule.day-1)*7;
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let last = match rule.month { 2 => if leap {29} else {28}, 4|6|9|11=>30, _=>31 };
        if day > last { day -= 7; }
        rule.year = year; rule.day = day;
        wall_time(&rule).map(Some)
    }

    pub(super) fn to_local(utc: f64) -> Result<f64, String> { Zone::current()?.local(utc) }
    pub(super) fn to_utc(local: f64) -> Result<f64, String> {
        // Every Windows bias is the sum of two signed32-bit minute fields.
        // Beyond this magnitude even the largest representable offset cannot
        // bring the result into ECMAScript's TimeClip range.
        let maximum_bias = 2.0 * 2_147_483_648.0 * 60_000.0;
        if local.is_nan() || local.abs() > 8_640_000_000_000_000.0 + maximum_bias { return Ok(f64::NAN); }
        Zone::current()?.utc(local)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        fn stamp(year:u16, month:u16, day:u16, hour:u16, minute:u16, second:u16, millisecond:u16) -> f64 {
            wall_time(&SystemTime { year, month, day, hour, minute, second, millisecond, ..SystemTime::default() }).unwrap()
        }
        fn annual(month:u16, day:u16, weekday:u16, hour:u16) -> SystemTime {
            SystemTime { month, day, weekday, hour, ..SystemTime::default() }
        }
        fn zone(bias:i32, daylight_bias:i32, daylight:SystemTime, standard:SystemTime) -> Zone {
            let mut zone = Zone::new(Dynamic { rules:Rules { bias, daylight_bias, daylight_date:daylight,
                standard_date:standard, ..Rules::default() }, disabled:1, ..Dynamic::default() }).unwrap();
            zone.fixed_rules_forward = true;
            zone
        }

        #[test]
        fn timezone_fixed_offset_and_windows_calendar_bounds_are_real() {
            let mut zone = zone(-330,0,SystemTime::default(),SystemTime::default());
            zone.info.rules.standard_bias = 123; // Ignored without transition dates.
            let utc = stamp(2024,1,1,0,0,0,7);
            let local = stamp(2024,1,1,5,30,0,7);
            assert_eq!(zone.local(utc).unwrap(), local);
            assert_eq!(zone.utc(local).unwrap(), utc);
            assert!(system_time(-8_640_000_000_000_000.0).is_err());
            assert!(system_time(8_640_000_000_000_000.0).is_err());
            assert!(system_time(0.5).is_err());
            assert!(to_utc(1e100).unwrap().is_nan());
            assert!(to_utc(-1e100).unwrap().is_nan());
        }

        #[test]
        fn timezone_northern_dst_fold_is_earliest_and_gap_uses_prior_offset() {
            let zone = zone(360,-60,annual(3,2,0,2),annual(11,1,0,2));
            let local = stamp(2024,11,3,1,30,0,7);
            let earlier = stamp(2024,11,3,6,30,0,7);
            let later = stamp(2024,11,3,7,30,0,7);
            assert_eq!(zone.local(earlier).unwrap(), local);
            assert_eq!(zone.local(later).unwrap(), local);
            assert_eq!(zone.utc(local).unwrap(), earlier);
            let gap = stamp(2024,3,10,2,30,0,7);
            let utc = stamp(2024,3,10,8,30,0,7);
            assert_eq!(zone.utc(gap).unwrap(), utc);
            assert_eq!(zone.local(utc).unwrap(), stamp(2024,3,10,3,30,0,7));
        }

        #[test]
        fn timezone_southern_and_negative_daylight_rules_keep_fold_gap_semantics() {
            let south = zone(-600,-60,annual(10,1,0,2),annual(4,1,0,3));
            assert_eq!(south.utc(stamp(2024,4,7,2,30,0,0)).unwrap(), stamp(2024,4,6,15,30,0,0));
            assert_eq!(south.utc(stamp(2024,10,6,2,30,0,0)).unwrap(), stamp(2024,10,5,16,30,0,0));
            let negative = zone(-60,60,annual(10,5,0,2),annual(3,5,0,1));
            assert_eq!(negative.utc(stamp(2024,10,27,1,30,0,0)).unwrap(), stamp(2024,10,27,0,30,0,0));
            assert_eq!(negative.utc(stamp(2024,3,31,1,30,0,0)).unwrap(), stamp(2024,3,31,1,30,0,0));
        }

        #[test]
        fn timezone_last_weekday_and_absolute_rules_keep_actual_calendar_dates() {
            assert_eq!(transition(2024,annual(2,5,0,2)).unwrap().unwrap(), stamp(2024,2,25,2,0,0,0));
            assert_eq!(transition(2025,annual(2,5,0,2)).unwrap().unwrap(), stamp(2025,2,23,2,0,0,0));
            let absolute = SystemTime { year:2024,month:3,day:10,hour:2,..SystemTime::default() };
            assert_eq!(transition(2024,absolute).unwrap().unwrap(),stamp(2024,3,10,2,0,0,0));
            assert!(transition(2025,absolute).unwrap().is_none());
        }

        #[test]
        fn timezone_current_windows_snapshot_roundtrips_real_years_without_os_changes() {
            let zone = Zone::current().unwrap();
            for year in [2010,2024,2030] {
                for month in [1,7] {
                    let utc = stamp(year,month,15,12,34,56,789);
                    let local = zone.local(utc).unwrap();
                    let inverse = zone.utc(local).unwrap();
                    assert!(inverse <= utc);
                    assert_eq!(zone.local(inverse).unwrap(),local);
                }
            }
        }

        /// What a page process computes from the rules of a year is what
        /// Windows says, in every zone that it knows.
        #[test]
        fn timezone_rules_of_years_give_the_times_of_windows_in_every_zone() {
            let (mut zones, mut wrong, mut longest) = (0, Vec::new(), std::time::Duration::ZERO);
            for index in 0..1024 {
                let mut info = Dynamic::default();
                if unsafe { EnumDynamicTimeZoneInformation(index, &mut info) } != 0 { break; }
                zones += 1;
                let length = info.key.iter().position(|unit| *unit == 0).unwrap_or(info.key.len());
                let name = String::from_utf16_lossy(&info.key[..length]);
                let (windows, mut page) = (Zone::new(info).unwrap(), Zone::new(info).unwrap());
                page.away = true;
                let start = std::time::Instant::now();
                *TOLD.lock().unwrap() = Some((info, (1999..=2032).map(|year| (year, Arc::new(crate::wire::across(windows.year(year).unwrap())))).collect()));
                longest = longest.max(start.elapsed() / 34);
                let mut instants: Vec<f64> = (0..11_000).step_by(3).map(|day| stamp(2001,1,1,0,30,0,7) + f64::from(day) * 86_400_000.0).collect();
                // The hours around each new year and each change.
                for year in 2001..=2030 {
                    let rules = windows.rules(year).unwrap();
                    let january = stamp(year,1,1,0,0,0,0);
                    for at in [Some(january), transition(year, rules.standard_date).unwrap(), transition(year, rules.daylight_date).unwrap()].into_iter().flatten() {
                        instants.extend((-60..=60).map(|quarter| at + f64::from(quarter) * 900_000.0));
                    }
                }
                // Both directions, and instants that no probe meets.
                let both = instants.iter().enumerate().filter(|(n, utc)| n % 40 == 0 && page.utc(**utc) != windows.utc(**utc)).count();
                if both != 0 { wrong.push(format!("{name}: {both} the other way")); }
                let odd: Vec<f64> = instants.iter().map(|utc| utc + 437_321.0).collect();
                instants.extend(odd);
                let differ: Vec<_> = instants.iter().filter(|utc| page.local(**utc) != windows.local(**utc)).collect();
                if !differ.is_empty() { wrong.push(format!("{name}: {} of {}, first {} here {:?} there {:?}", differ.len(), instants.len(), differ[0], page.local(*differ[0]), windows.local(*differ[0]))); }
            }
            *TOLD.lock().unwrap() = None;
            println!("{zones} zones, a year takes {longest:?} at most");
            assert!(zones > 100, "{zones}");
            assert!(wrong.is_empty(), "{} zones: {wrong:#?}", wrong.len());
        }

        #[test]
        fn timezone_registered_ex_snapshot_obeys_real_central_fold_and_gap() {
            let mut found = None;
            for index in 0..1024 {
                let mut info = Dynamic::default();
                let status = unsafe { EnumDynamicTimeZoneInformation(index, &mut info) };
                if status == 259 { break; }
                assert_eq!(status, 0);
                let length = info.key.iter().position(|unit| *unit == 0).unwrap_or(info.key.len());
                if String::from_utf16(&info.key[..length]).unwrap() == "Central Standard Time" {
                    found = Some(info); break;
                }
            }
            let zone = Zone::new(found.expect("Windows Central Standard Time registry entry")).unwrap();
            let local = stamp(2024,11,3,1,30,0,7);
            assert_eq!(zone.local(stamp(2024,11,3,7,30,0,7)).unwrap(),local);
            assert_eq!(zone.utc(local).unwrap(),stamp(2024,11,3,6,30,0,7));
            assert_eq!(zone.utc(stamp(2024,3,10,2,30,0,7)).unwrap(),stamp(2024,3,10,8,30,0,7));
        }
    }
}

#[cfg(windows)]
pub(super) fn to_local(utc: f64) -> Result<f64, String> { native::to_local(utc) }
#[cfg(windows)]
pub(super) fn to_utc(local: f64) -> Result<f64, String> { native::to_utc(local) }
// The headless host has no configured regional time zone. Use the same
// fixed offset for local calendar construction and the reverse conversion.
#[cfg(not(windows))]
pub(super) fn to_local(utc: f64) -> Result<f64, String> { Ok(utc) }
#[cfg(not(windows))]
pub(super) fn to_utc(local: f64) -> Result<f64, String> { Ok(local) }

/// Local times of many days and back, as this process has them.
#[cfg(test)]
pub(crate) fn times() -> String {
    const DAY: f64 = 86_400_000.0;
    let mut text = String::new();
    for day in (-7_300..25_500).step_by(37) {
        let utc = f64::from(day) * DAY + 1_234_567.0;
        text += &format!("{day} {:?} {:?}\n", to_local(utc), to_utc(utc));
    }
    text
}

#[cfg(all(test, not(windows)))]
#[test]
fn timezone_headless_page_uses_utc_in_both_directions() {
    use super::{Forms, Page, Script};
    let mut doc = crate::html::parse("<title>pending</title>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::default();
    let source = r#"
        var d = new Date(0);
        if (d.getTimezoneOffset() !== 0 || d.getHours() !== 0) throw 'epoch';
        if (d.toTimeString() !== '00:00:00 GMT+0000') throw 'clock';
        if (d.setSeconds(-1, 999) !== -1 || d.getHours() !== 23) throw 'rollover';
        if (new Date(2024, 6, 1, 12).getTime() !== Date.UTC(2024, 6, 1, 12)) throw 'calendar';
        if (!isNaN(new Date(NaN).getTimezoneOffset())) throw 'invalid';
        document.title = 'ready';
    "#;
    let script = Script { node: 0, source: source.into(), label: "calendar".into() };
    let result = page.start(&mut doc, &mut forms, &[script]);
    assert_eq!(result.errors, 0, "{}", page.report());
    assert_eq!(doc.title, "ready");
}
