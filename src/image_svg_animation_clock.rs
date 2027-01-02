//! When animation elements are active. The painter and the script side of a
//! document read the same rules, so that both see the same begins and ends.
//! https://www.w3.org/TR/SMIL3/smil-timing.html
use super::super::*;
use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;

#[path = "image_svg_wallclock.rs"]
pub(crate) mod wallclock;
use wallclock::WallTime;

/// Intervals that one drawing may begin or end between two frames.
const MAX_EVENTS: usize = 65_536;
/// Elements that wait for each other, as far as their begins are told ahead.
const MAX_CHAIN: usize = 32;
/// Conditions in one attribute.
const MAX_CONDITIONS: usize = 256;

/// The attributes that decide when an element is active.
#[derive(Default)]
pub(crate) struct Timing<'a> {
    pub(crate) begin: Option<&'a str>,
    pub(crate) end: Option<&'a str>,
    dur: Option<&'a str>,
    repeat_count: Option<&'a str>,
    repeat_dur: Option<&'a str>,
    min: Option<&'a str>,
    max: Option<&'a str>,
    restart: Option<&'a str>,
    fill: Option<&'a str>,
}

impl<'a> Timing<'a> {
    pub(crate) fn read(attribute: impl Fn(&str) -> Option<&'a str>) -> Self {
        let read = |key| attribute(key).map(str::trim);
        Self {
            begin: read("begin"), end: read("end"), dur: read("dur"), repeat_count: read("repeatCount"), repeat_dur: read("repeatDur"),
            min: read("min"), max: read("max"), restart: read("restart"), fill: read("fill"),
        }
    }

    /// The simple duration in seconds, if there is one.
    pub(crate) fn duration(&self) -> Option<f64> { self.dur.and_then(clock_value).filter(|value| *value > 0.) }

    /// The events that begin or end the element.
    pub(crate) fn events(&self) -> impl Iterator<Item = EventCondition<'a>> {
        self.conditions().filter_map(|(condition, ends)| match condition {
            Condition::Event { base, name, offset } => Some(EventCondition { base, name, offset, ends }),
            _ => None,
        })
    }

    /// The offsets with which a key that types this character begins the
    /// element, or ends it if the second value is true.
    pub(crate) fn keys(&self, typed: char) -> impl Iterator<Item = (f64, bool)> + use<'a> {
        self.conditions().filter_map(move |(condition, ends)| match condition {
            Condition::Key(key, offset) if key == typed => Some((offset, ends)),
            _ => None,
        })
    }

    fn conditions(&self) -> impl Iterator<Item = (Condition<'a>, bool)> + use<'a> {
        let list = |text: Option<&'a str>, ends| conditions(text.unwrap_or("")).map(move |condition| (condition, ends));
        list(self.begin, false).chain(list(self.end, true))
    }
}

/// A condition such as `button.click + 1s`. Without a base it waits for an
/// event of the animated element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EventCondition<'a> {
    pub(crate) base: Option<&'a str>,
    pub(crate) name: &'a str,
    pub(crate) offset: f64,
    pub(crate) ends: bool,
}

/// Begins and ends of one element that no attribute tells: calls and events.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Given {
    pub(crate) begins: Vec<f64>,
    pub(crate) ends: Vec<f64>,
}

#[derive(Clone, Copy, PartialEq)]
enum Restart {
    Always,
    WhenNotActive,
    Never,
}

/// A moment of another animation element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Cue {
    Begin,
    End,
    /// The begin of a repetition, counted from 1.
    Repeat(u32),
}

/// A begin or end condition that waits for another animation element.
struct Link {
    /// The element that has the condition.
    target: usize,
    point: Cue,
    offset: f64,
    /// Whether the condition ends the element that has it.
    ends: bool,
    /// The last time that it gave, if that is before the moment it waits for.
    given: Option<f64>,
}

/// The time since an element began, in terms of its simple duration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Moment {
    /// From 0 to 1.
    pub(crate) phase: f64,
    /// Completed repetitions.
    pub(crate) iteration: f64,
}

/// The timing attributes and the state of one animation element.
struct Clock {
    duration: Option<f64>,
    /// Without the restrictions by `min`, `max` and `end`.
    active: f64,
    shortest: f64,
    longest: f64,
    restart: Restart,
    freeze: bool,
    begins: Vec<f64>,
    ends: Vec<f64>,
    /// Times when the element has to end that are known so far.
    known: Vec<f64>,
    /// Whether an end can still become known, and whether there is any.
    open: bool,
    limited: bool,
    /// Begin and end of the current or last interval.
    interval: Option<(f64, f64)>,
    live: bool,
    begun: bool,
    serial: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Event {
    /// An interval with this serial number ends.
    Finish(usize, u64),
    /// It begins a repetition.
    Repeat(usize, u64, u32),
    Begin(usize),
}

/// Events in time order. Ends come before repetitions and begins, then the
/// older event.
struct Entry(f64, u8, u64, Event);
impl Entry {
    fn key(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0).then(self.1.cmp(&other.1)).then(self.2.cmp(&other.2))
    }
}
impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool { self.key(other).is_eq() }
}
impl Eq for Entry {}
impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> { Some(self.cmp(other)) }
}
impl Ord for Entry {
    fn cmp(&self, other: &Self) -> Ordering { self.key(other) }
}

/// All animation elements of a drawing on its document time in seconds.
#[derive(Default)]
pub(crate) struct Schedule {
    clocks: Vec<Clock>,
    /// Conditions by the element that they wait for.
    links: Vec<Vec<Link>>,
    /// Those with a time before their moment, by element and place.
    early: Vec<(usize, usize)>,
    queue: BinaryHeap<Reverse<Entry>>,
    added: u64,
    now: f64,
    /// The time that `advance` goes to.
    goal: f64,
    log: Option<Log>,
}

/// Begins, ends and repetitions that nobody has read yet.
struct Log {
    entries: Vec<(f64, usize, Cue)>,
    /// What happened up to this time is known, also when it is counted again,
    told: f64,
    /// except for these begins and ends, which became known later.
    late: Vec<(usize, f64)>,
}

/// A clock value such as `02:30.5`, `1.5s` or `200ms`, in seconds.
pub(crate) fn clock_value(text: &str) -> Option<f64> {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let decimal = |text: &str| -> Option<f64> {
        let (whole, fraction) = text.split_once('.').map_or((text, None), |(whole, fraction)| (whole, Some(fraction)));
        ((digits(whole) || whole.is_empty() && fraction.is_some()) && fraction.is_none_or(digits)).then(|| text.parse().ok())?
    };
    let text = text.trim();
    let value = if text.contains(':') {
        let parts: Vec<&str> = text.split(':').collect();
        let (hours, minutes, seconds) = match parts.as_slice() {
            [minutes, seconds] => ("0", *minutes, *seconds),
            [hours, minutes, seconds] => (*hours, *minutes, *seconds),
            _ => return None,
        };
        let two = |text: &str| digits(text) && text.len() == 2;
        if !digits(hours) || !two(minutes) || !two(seconds.split('.').next()?) {
            return None;
        }
        let (minutes, seconds) = (decimal(minutes)?, decimal(seconds)?);
        if minutes >= 60. || seconds >= 60. {
            return None;
        }
        decimal(hours)? * 3600. + minutes * 60. + seconds
    } else {
        let (number, unit) = text.split_at(text.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(text.len()));
        decimal(number)? * match unit {
            "" | "s" => 1.,
            "ms" => 0.001,
            "min" => 60.,
            "h" => 3600.,
            _ => return None,
        }
    };
    // Far beyond any page, and still exact to a microsecond.
    (value.is_finite() && value <= 1e9).then_some(value)
}

fn offset(text: &str) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() {
        return Some(0.);
    }
    let (sign, rest) = match text.as_bytes()[0] {
        b'-' => (-1., &text[1..]),
        b'+' => (1., &text[1..]),
        _ => return None,
    };
    clock_value(rest).map(|value| sign * value)
}

enum Condition<'a> {
    At(f64),
    Link(&'a str, Cue, f64),
    Event { base: Option<&'a str>, name: &'a str, offset: f64 },
    /// A character that the user types, wherever the focus is.
    Key(char, f64),
    Wall(WallTime),
    /// `indefinite`, or a condition that never comes true.
    Unknown,
}

/// What follows the name of a condition with a key. SMIL 3 writes the name in
/// small letters, and SVG with a capital one.
fn after_key_name(text: &str) -> Option<&str> { text.strip_prefix("accessKey(").or_else(|| text.strip_prefix("accesskey(")) }

/// The conditions of one attribute. The key can be a semicolon too.
fn conditions(text: &str) -> impl Iterator<Item = Condition<'_>> {
    let mut left = Some(text);
    std::iter::from_fn(move || {
        let text = left?;
        let key = after_key_name(text.trim_start()).filter(|rest| rest.starts_with(';')).map_or(0, |rest| text.len() - rest.len() + 1);
        let end = text[key..].find(';').map(|at| at + key);
        left = end.map(|end| &text[end + 1..]);
        Some(&text[..end.unwrap_or(text.len())])
    }).take(MAX_CONDITIONS).filter_map(condition)
}

fn condition(text: &str) -> Option<Condition<'_>> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(time) = clock_value(text).or_else(|| offset(text)) {
        return Some(Condition::At(time));
    }
    if let Some(rest) = after_key_name(text) {
        let mut rest = rest.chars();
        let key = rest.next().zip(rest.as_str().strip_prefix(')').and_then(offset));
        return Some(key.map_or(Condition::Unknown, |(key, offset)| Condition::Key(key, offset)));
    }
    if let Some(rest) = text.strip_prefix("wallclock(") {
        return Some(rest.strip_suffix(')').and_then(WallTime::read).map_or(Condition::Unknown, Condition::Wall));
    }
    // A sign belongs to the offset only if a clock value follows it.
    let (moment, offset) = text.rfind(['+', '-']).and_then(|at| Some((text[..at].trim(), offset(&text[at..])?))).unwrap_or((text, 0.));
    let (base, name) = moment.rsplit_once('.').map_or((None, moment), |(base, name)| (Some(base), name));
    let count = name.strip_prefix("repeat(").and_then(|rest| rest.strip_suffix(')'));
    Some(match (base, name) {
        (Some(id), "begin" | "beginEvent") => Condition::Link(id, Cue::Begin, offset),
        (Some(id), "end" | "endEvent") => Condition::Link(id, Cue::End, offset),
        (Some(id), _) if count.is_some() => match count.and_then(|count| count.trim().parse().ok()) {
            Some(count) if count > 0 => Condition::Link(id, Cue::Repeat(count), offset),
            _ => Condition::Unknown,
        },
        (_, "" | "indefinite") => Condition::Unknown,
        // Other functions are no event.
        _ if name.contains(['(', ')']) || name.contains(char::is_whitespace) => Condition::Unknown,
        _ => Condition::Event { base, name, offset },
    })
}

impl Clock {
    fn new(timing: &Timing<'_>) -> Self {
        let positive = |text: Option<&str>| text.and_then(clock_value).filter(|value| *value > 0.);
        // A set element or one without a duration lasts until something ends it.
        let duration = timing.duration();
        let count = timing.repeat_count.and_then(|text| match text {
            "indefinite" => Some(f64::INFINITY),
            text => presentation::number(text).ok()?.filter(|value| *value > 0.),
        });
        let total = if timing.repeat_dur == Some("indefinite") { Some(f64::INFINITY) } else { positive(timing.repeat_dur) };
        let repeated = count.map(|count| duration.map_or(f64::INFINITY, |duration| duration * count));
        let active = match (repeated, total) {
            (None, None) => duration.unwrap_or(f64::INFINITY),
            (repeated, total) => repeated.unwrap_or(f64::INFINITY).min(total.unwrap_or(f64::INFINITY)),
        };
        let shortest = positive(timing.min).unwrap_or(0.);
        let longest = positive(timing.max).unwrap_or(f64::INFINITY);
        let (shortest, longest) = if shortest > longest { (0., f64::INFINITY) } else { (shortest, longest) };
        Self {
            duration,
            active,
            shortest,
            longest,
            restart: match timing.restart {
                Some("never") => Restart::Never,
                Some("whenNotActive") => Restart::WhenNotActive,
                _ => Restart::Always,
            },
            freeze: timing.fill == Some("freeze"),
            begins: Vec::new(),
            ends: Vec::new(),
            known: Vec::new(),
            open: false,
            limited: false,
            interval: None,
            live: false,
            begun: false,
            serial: 0,
        }
    }

    /// The end of an interval from the ends that are known. None is no interval.
    fn finish(&self, begin: f64) -> Option<f64> {
        let natural = begin + self.active.clamp(self.shortest, self.longest);
        let known = self.known.iter().copied().filter(|end| *end > begin).min_by(f64::total_cmp);
        match known {
            None if self.limited && !self.open => None,
            known => Some(natural.min(known.unwrap_or(f64::INFINITY))),
        }
    }

    /// Whether the element ignores a begin at this time.
    fn blocks(&self, time: f64) -> bool {
        match self.restart {
            Restart::Always => self.live && self.interval.is_some_and(|(begin, _)| begin >= time),
            Restart::WhenNotActive => self.live,
            Restart::Never => self.begun,
        }
    }
}

/// Repetitions that began up to a time.
fn clock_repeats(begin: f64, now: f64, duration: Option<f64>) -> u32 {
    duration.map_or(0, |duration| ((now - begin).max(0.) / duration) as u32)
}

impl Schedule {
    /// Clocks of the given elements. A condition names an element by its
    /// position in the list, which `find` returns for an identifier. The
    /// document time is zero at `begun`, in milliseconds since 1970.
    pub(crate) fn new<'a>(elements: impl Iterator<Item = (Timing<'a>, Given)>, find: &dyn Fn(&str) -> Option<usize>, begun: f64) -> Self {
        let mut out = Self::default();
        for (at, (timing, given)) in elements.enumerate() {
            let mut clock = Clock::new(&timing);
            (clock.begins, clock.ends) = (given.begins, given.ends);
            for (text, ends) in [(timing.begin, false), (timing.end, true)] {
                let Some(text) = text else {
                    if !ends { clock.begins.push(0.); }
                    continue;
                };
                clock.limited |= ends;
                for condition in conditions(text) {
                    match condition {
                        Condition::At(time) => if ends { &mut clock.ends } else { &mut clock.begins }.push(time),
                        Condition::Link(id, point, offset) => {
                            clock.open |= ends;
                            if let Some(source) = find(id) {
                                out.links.resize_with(out.links.len().max(source + 1), Vec::new);
                                // No element begins before itself.
                                if offset < 0. && source != at { out.early.push((source, out.links[source].len())); }
                                out.links[source].push(Link { target: at, point, offset, ends, given: None });
                            }
                        }
                        Condition::Wall(time) => match time.after(begun) {
                            Some(time) => if ends { &mut clock.ends } else { &mut clock.begins }.push(time),
                            None => clock.open |= ends,
                        },
                        Condition::Event { .. } | Condition::Key(..) | Condition::Unknown => clock.open |= ends,
                    }
                }
            }
            out.clocks.push(clock);
        }
        out.links.resize_with(out.clocks.len().max(out.links.len()), Vec::new);
        out.rewind();
        out
    }

    /// Keep what happens after a time for `take_log`.
    pub(crate) fn log_after(&mut self, told: f64) {
        self.log = Some(Log { entries: Vec::new(), told, late: Vec::new() });
        self.now = f64::INFINITY;
    }

    pub(crate) fn take_log(&mut self) -> Vec<(f64, usize, Cue)> { self.log.as_mut().map(|log| std::mem::take(&mut log.entries)).unwrap_or_default() }

    /// The time up to which the log is complete.
    pub(crate) fn told(&self) -> f64 { self.log.as_ref().map_or(f64::NEG_INFINITY, |log| log.told) }

    /// Begin or end an element at a time that no attribute tells. False means
    /// that the element ignores it for good. `advance` has to follow.
    pub(crate) fn give(&mut self, at: usize, ends: bool, time: f64) -> bool {
        let past = time < self.now;
        let clock = &mut self.clocks[at];
        if ends {
            // Such an end concerns the running interval only.
            if !clock.live && time <= self.now { return false; }
            clock.ends.push(time);
        } else {
            if time <= self.now && clock.blocks(time) { return false; }
            clock.begins.push(time);
        }
        if let Some(log) = self.log.as_mut().filter(|log| time <= log.told) { log.late.push((at, time)); }
        if past { self.now = f64::INFINITY; } else if ends { self.limit(at, time); } else { self.push(time, Event::Begin(at)); }
        true
    }

    /// The time at which an event of the present begins or ends an element. An
    /// end has no effect on an element that is not active.
    pub(crate) fn time_from(&self, at: usize, ends: bool, now: f64, offset: f64) -> Option<f64> {
        if ends && !self.live(at) { return None; }
        let time = now + offset;
        // An interval that ends at once still has a begin before its end.
        Some(if ends && self.start(at) == Some(time) { time.next_up() } else { time })
    }

    /// The begin of the running interval, or the next one that is known.
    pub(crate) fn start(&self, at: usize) -> Option<f64> {
        let clock = &self.clocks[at];
        if let Some((begin, _)) = clock.interval.filter(|_| clock.live) { return Some(begin); }
        self.coming(at, &mut vec![false; self.clocks.len()])
    }

    /// The next begin of an element that is known, also through the elements
    /// that it waits for and that have not begun themselves.
    fn coming(&self, at: usize, seen: &mut [bool]) -> Option<f64> {
        let clock = &self.clocks[at];
        // Elements that wait for each other never begin.
        if std::mem::replace(&mut seen[at], true) || clock.begun && clock.restart == Restart::Never { return None; }
        let own = self.queue.iter().map(|Reverse(entry)| entry).filter(|entry| entry.3 == Event::Begin(at)).map(|entry| entry.0);
        let mut times: Vec<f64> = own.collect();
        // A chain that is longer than this is known when it has begun.
        if seen.iter().filter(|seen| **seen).count() <= MAX_CHAIN {
            for (source, links) in self.links.iter().enumerate().take(self.clocks.len()) {
                for link in links.iter().filter(|link| link.target == at && source != at && !link.ends) {
                    times.extend(self.ahead(source, link, seen));
                }
            }
        }
        times.into_iter().filter(|time| clock.finish(*time).is_some()).min_by(f64::total_cmp)
    }

    /// The time that a condition will give if nothing changes. None is a moment
    /// that is not known, or one that is over.
    fn ahead(&self, source: usize, link: &Link, seen: &mut [bool]) -> Option<f64> {
        let clock = &self.clocks[source];
        let live = clock.interval.filter(|_| clock.live);
        let (begin, end) = live.or_else(|| self.coming(source, seen).and_then(|begin| Some((begin, clock.finish(begin)?))))?;
        let time = match link.point {
            Cue::Begin => Some(begin).filter(|_| live.is_none()),
            Cue::End => Some(end),
            Cue::Repeat(count) => clock.duration.map(|duration| begin + duration * f64::from(count)).filter(|time| *time < end && *time > self.now),
        }?;
        Some(time + link.offset).filter(|time| time.is_finite() && link.given != Some(*time))
    }

    /// The first condition whose time is before the moment that it waits for.
    fn first_early(&self) -> Option<(f64, usize, usize)> {
        self.early.iter().filter_map(|&(source, link)| {
            Some((self.ahead(source, &self.links[source][link], &mut vec![false; self.clocks.len()])?, source, link))
        }).min_by(|a, b| a.0.total_cmp(&b.0))
    }

    pub(crate) fn live(&self, at: usize) -> bool { self.clocks[at].live }

    fn rewind(&mut self) {
        self.queue.clear();
        self.now = f64::NEG_INFINITY;
        for &(source, link) in &self.early { self.links[source][link].given = None; }
        for at in 0..self.clocks.len() {
            let clock = &mut self.clocks[at];
            clock.known.clone_from(&clock.ends);
            clock.interval = None;
            clock.live = false;
            clock.begun = false;
            for begin in clock.begins.clone() {
                self.push(begin, Event::Begin(at));
            }
        }
    }

    fn push(&mut self, time: f64, event: Event) {
        self.added += 1;
        let order = match event { Event::Finish(..) => 0, Event::Repeat(..) => 1, Event::Begin(_) => 2 };
        self.queue.push(Reverse(Entry(time, order, self.added, event)));
    }

    /// Move to a document time, forward or back.
    pub(crate) fn advance(&mut self, time: f64, tick: &mut dyn FnMut() -> ImageResult<()>) -> ImageResult<()> {
        if time < self.now {
            self.rewind();
        }
        self.goal = time;
        let mut events = 0;
        loop {
            let head = self.queue.peek().map(|Reverse(entry)| entry.0);
            let early = self.first_early().filter(|early| early.0 <= time && head.is_none_or(|head| early.0 < head));
            if early.is_none() && head.is_none_or(|head| head > time) { break; }
            // Looking for early conditions costs time too.
            events += 1 + self.early.len() / 16;
            tick()?;
            if events > MAX_EVENTS {
                return Err("SVG animation interval limit reached.".into());
            }
            if let Some((time, source, link)) = early {
                let link = &mut self.links[source][link];
                link.given = Some(time);
                let (target, ends) = (link.target, link.ends);
                if ends { self.limit(target, time); } else { self.begin(target, time); }
                continue;
            }
            let Some(Reverse(entry)) = self.queue.pop() else { break };
            match entry.3 {
                Event::Begin(at) => self.begin(at, entry.0),
                Event::Finish(at, serial) if self.clocks[at].live && self.clocks[at].serial == serial => self.end(at, entry.0),
                Event::Repeat(at, serial, count) if self.clocks[at].live && self.clocks[at].serial == serial => {
                    self.tell(at, Cue::Repeat(count), entry.0);
                    self.await_repeat(at, count);
                }
                Event::Finish(..) | Event::Repeat(..) => {}
            }
        }
        self.now = time;
        if let Some(log) = &mut self.log {
            log.told = time;
            log.late.clear();
        }
        Ok(())
    }

    fn begin(&mut self, at: usize, time: f64) {
        let clock = &self.clocks[at];
        let Some(end) = clock.finish(time).filter(|_| !clock.blocks(time)) else { return };
        // An interval that is over when the document begins never existed.
        if time < 0. && end <= 0. {
            return;
        }
        if clock.live {
            self.end(at, time);
        }
        let clock = &mut self.clocks[at];
        clock.interval = Some((time, end));
        clock.live = true;
        clock.begun = true;
        clock.serial += 1;
        let serial = clock.serial;
        if end.is_finite() {
            self.push(end, Event::Finish(at, serial));
        }
        self.tell(at, Cue::Begin, time);
        self.await_repeat(at, 0);
    }

    /// Wait for the next repetition that someone wants to know about.
    fn await_repeat(&mut self, at: usize, done: u32) {
        let clock = &self.clocks[at];
        let (Some((begin, end)), Some(duration)) = (clock.interval, clock.duration) else { return };
        let linked = self.links[at].iter().filter_map(|link| match link.point { Cue::Repeat(count) if count > done => Some(count), _ => None });
        // A reader of the log hears about the last one of those that are over.
        let logged = self.log.as_ref().map(|_| (((self.goal.min(end) - begin) / duration).min(f64::from(u32::MAX)) as u32).max(done + 1));
        let Some(count) = linked.chain(logged).min() else { return };
        let time = begin + f64::from(count) * duration;
        if time < end && time < begin + clock.active { self.push(time, Event::Repeat(at, clock.serial, count)); }
    }

    fn end(&mut self, at: usize, time: f64) {
        let clock = &mut self.clocks[at];
        clock.live = false;
        if let Some(interval) = &mut clock.interval {
            interval.1 = time;
        }
        self.tell(at, Cue::End, time);
    }

    /// Resolve the conditions that wait for a moment of an element.
    fn tell(&mut self, source: usize, point: Cue, time: f64) {
        let mut late = false;
        if let Some(log) = &mut self.log {
            late = time <= log.told && log.late.contains(&(source, time));
            if late || time > log.told { log.entries.push((time, source, point)); }
        }
        for link in 0..self.links[source].len() {
            let Link { target, point: wanted, offset, ends, given } = self.links[source][link];
            if wanted != point || given == Some(time + offset) { continue; }
            self.links[source][link].given = Some(time + offset).filter(|_| offset < 0.);
            if let Some(log) = self.log.as_mut().filter(|_| late) { log.late.push((target, time + offset)); }
            if ends { self.limit(target, time + offset); } else { self.push(time + offset, Event::Begin(target)); }
        }
    }

    /// An end became known.
    fn limit(&mut self, at: usize, time: f64) {
        let clock = &mut self.clocks[at];
        // Older ends cannot matter to a later interval.
        let since = clock.interval.map_or(f64::NEG_INFINITY, |(begin, _)| begin);
        clock.known.retain(|end| *end >= since);
        clock.known.push(time);
        let Some((begin, end)) = clock.interval.filter(|_| clock.live) else { return };
        if time > begin && time < end {
            clock.interval = Some((begin, time));
            clock.serial += 1;
            let serial = clock.serial;
            self.push(time, Event::Finish(at, serial));
            let done = clock_repeats(begin, self.now, self.clocks[at].duration);
            self.await_repeat(at, done);
        }
    }

    /// Where an element is now, and when it began. None has no effect.
    pub(crate) fn moment(&self, at: usize) -> Option<(f64, Moment)> {
        let clock = &self.clocks[at];
        let (begin, end) = clock.interval.filter(|_| clock.live || clock.freeze)?;
        let passed = if clock.live { self.now } else { end } - begin;
        let Some(duration) = clock.duration else { return Some((begin, Moment { phase: 0., iteration: 0. })) };
        let done = passed >= clock.active;
        let turns = passed.min(clock.active) / duration;
        // The last value of the last repetition stays, not the first of the next.
        let whole = (turns - turns.round()).abs() < 1e-9 && turns.round() >= 1.;
        let moment = if whole && (done || !clock.live) {
            Moment { phase: 1., iteration: turns.round() - 1. }
        } else {
            Moment { phase: turns.fract(), iteration: turns.floor() }
        };
        Some((begin, moment))
    }

    /// The time of the next change by an element that begins or ends.
    pub(crate) fn upcoming(&self) -> Option<f64> {
        self.queue.peek().map(|Reverse(entry)| entry.0).into_iter().chain(self.first_early().map(|early| early.0)).min_by(f64::total_cmp)
    }

    /// When an element reaches the next of the given parts of its simple
    /// duration. None is a new value at every moment.
    pub(crate) fn step(&self, at: usize, parts: Option<&[f64]>) -> Option<f64> {
        let clock = &self.clocks[at];
        let (begin, _) = clock.interval.filter(|_| clock.live)?;
        let duration = clock.duration?;
        let passed = self.now - begin;
        if passed >= clock.active {
            return None;
        }
        let Some(parts) = parts else { return Some(self.now) };
        let turn = (passed / duration).floor();
        let within = passed / duration - turn;
        let next = parts.iter().copied().find(|part| *part > within + 1e-9).unwrap_or(1.);
        Some(begin + (turn + next) * duration)
    }
}
