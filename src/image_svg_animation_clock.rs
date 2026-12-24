//! When animation elements are active.
//! https://www.w3.org/TR/SMIL3/smil-timing.html
use super::super::*;
use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;

/// Intervals that one drawing may begin or end between two frames.
const MAX_EVENTS: usize = 65_536;
/// Conditions in one attribute.
const MAX_CONDITIONS: usize = 256;

#[derive(Clone, Copy, PartialEq)]
enum Restart {
    Always,
    WhenNotActive,
    Never,
}

/// A begin or end condition that waits for another animation element.
struct Link {
    /// The element that has the condition.
    target: usize,
    at_end: bool,
    offset: f64,
    /// Whether the condition ends the element that has it.
    ends: bool,
}

/// The time since an element began, in terms of its simple duration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Moment {
    /// From 0 to 1.
    pub(super) phase: f64,
    /// Completed repetitions.
    pub(super) iteration: f64,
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
    Begin(usize),
}

/// Events in time order. Ends come before begins, then the older event.
struct Entry(f64, bool, u64, Event);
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
pub(super) struct Schedule {
    clocks: Vec<Clock>,
    /// Conditions by the element that they wait for.
    links: Vec<Vec<Link>>,
    queue: BinaryHeap<Reverse<Entry>>,
    added: u64,
    now: f64,
}

/// A clock value such as `02:30.5`, `1.5s` or `200ms`, in seconds.
pub(super) fn clock_value(text: &str) -> Option<f64> {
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
    Link(&'a str, bool, f64),
    /// Events and `indefinite`, whose time is not known.
    Unknown,
}

fn condition(text: &str) -> Option<Condition<'_>> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(time) = clock_value(text).or_else(|| offset(text)) {
        return Some(Condition::At(time));
    }
    for (word, at_end) in [(".begin", false), (".end", true)] {
        if let Some(at) = text.rfind(word) {
            if let Some(offset) = offset(&text[at + word.len()..]) {
                return Some(Condition::Link(&text[..at], at_end, offset));
            }
        }
    }
    Some(Condition::Unknown)
}

impl Clock {
    fn new(node: &Node) -> Self {
        let known = |key: &str| node.attr(key).map(str::trim);
        let positive = |key: &str| known(key).and_then(clock_value).filter(|value| *value > 0.);
        // A set element or one without a duration lasts until something ends it.
        let duration = positive("dur");
        let count = known("repeatCount").and_then(|text| match text {
            "indefinite" => Some(f64::INFINITY),
            text => presentation::number(text).ok()?.filter(|value| *value > 0.),
        });
        let total = if known("repeatDur") == Some("indefinite") { Some(f64::INFINITY) } else { positive("repeatDur") };
        let repeated = count.map(|count| duration.map_or(f64::INFINITY, |duration| duration * count));
        let active = match (repeated, total) {
            (None, None) => duration.unwrap_or(f64::INFINITY),
            (repeated, total) => repeated.unwrap_or(f64::INFINITY).min(total.unwrap_or(f64::INFINITY)),
        };
        let shortest = positive("min").unwrap_or(0.);
        let longest = positive("max").unwrap_or(f64::INFINITY);
        let (shortest, longest) = if shortest > longest { (0., f64::INFINITY) } else { (shortest, longest) };
        Self {
            duration,
            active,
            shortest,
            longest,
            restart: match known("restart") {
                Some("never") => Restart::Never,
                Some("whenNotActive") => Restart::WhenNotActive,
                _ => Restart::Always,
            },
            freeze: known("fill") == Some("freeze"),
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
}

impl Schedule {
    /// Clocks of the given elements. A condition names an element by its
    /// position in the list, which `find` returns for an identifier.
    pub(super) fn new<'a>(elements: impl Iterator<Item = &'a Node>, find: &dyn Fn(&str) -> Option<usize>) -> Self {
        let mut out = Self::default();
        for (at, node) in elements.enumerate() {
            let mut clock = Clock::new(node);
            for (key, ends) in [("begin", false), ("end", true)] {
                let Some(text) = node.attr(key) else {
                    if !ends { clock.begins.push(0.); }
                    continue;
                };
                clock.limited |= ends;
                for condition in text.split(';').take(MAX_CONDITIONS).filter_map(condition) {
                    match condition {
                        Condition::At(time) => if ends { &mut clock.ends } else { &mut clock.begins }.push(time),
                        Condition::Link(id, at_end, offset) => {
                            clock.open |= ends;
                            if let Some(source) = find(id) {
                                out.links.resize_with(out.links.len().max(source + 1), Vec::new);
                                out.links[source].push(Link { target: at, at_end, offset, ends });
                            }
                        }
                        Condition::Unknown => clock.open |= ends,
                    }
                }
            }
            out.clocks.push(clock);
        }
        out.links.resize_with(out.clocks.len().max(out.links.len()), Vec::new);
        out.rewind();
        out
    }

    fn rewind(&mut self) {
        self.queue.clear();
        self.now = f64::NEG_INFINITY;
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
        self.queue.push(Reverse(Entry(time, matches!(event, Event::Begin(_)), self.added, event)));
    }

    /// Move to a document time, forward or back.
    pub(super) fn advance(&mut self, time: f64, work: &mut Work<'_>) -> ImageResult<()> {
        if time < self.now {
            self.rewind();
        }
        let mut events = 0;
        while self.queue.peek().is_some_and(|Reverse(entry)| entry.0 <= time) {
            let Some(Reverse(entry)) = self.queue.pop() else { break };
            events += 1;
            work.tick(1)?;
            if events > MAX_EVENTS {
                return Err("SVG animation interval limit reached.".into());
            }
            match entry.3 {
                Event::Begin(at) => self.begin(at, entry.0),
                Event::Finish(at, serial) if self.clocks[at].live && self.clocks[at].serial == serial => self.end(at, entry.0),
                Event::Finish(..) => {}
            }
        }
        self.now = time;
        Ok(())
    }

    fn begin(&mut self, at: usize, time: f64) {
        let clock = &self.clocks[at];
        let blocked = match clock.restart {
            Restart::Always => clock.live && clock.interval.is_some_and(|(begin, _)| begin >= time),
            Restart::WhenNotActive => clock.live,
            Restart::Never => clock.begun,
        };
        let Some(end) = clock.finish(time).filter(|_| !blocked) else { return };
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
        self.tell(at, false, time);
    }

    fn end(&mut self, at: usize, time: f64) {
        let clock = &mut self.clocks[at];
        clock.live = false;
        if let Some(interval) = &mut clock.interval {
            interval.1 = time;
        }
        self.tell(at, true, time);
    }

    /// Resolve the conditions that wait for a begin or an end.
    fn tell(&mut self, source: usize, at_end: bool, time: f64) {
        for link in 0..self.links[source].len() {
            let Link { target, at_end: wanted, offset, ends } = self.links[source][link];
            if wanted != at_end {
                continue;
            }
            let time = time + offset;
            if !ends {
                self.push(time, Event::Begin(target));
                continue;
            }
            let clock = &mut self.clocks[target];
            // Older ends cannot matter to a later interval.
            let since = clock.interval.map_or(f64::NEG_INFINITY, |(begin, _)| begin);
            clock.known.retain(|end| *end >= since);
            clock.known.push(time);
            let Some((begin, end)) = clock.interval.filter(|_| clock.live) else { continue };
            if time > begin && time < end {
                clock.interval = Some((begin, time));
                clock.serial += 1;
                let serial = clock.serial;
                self.push(time, Event::Finish(target, serial));
            }
        }
    }

    /// Where an element is now, and when it began. None has no effect.
    pub(super) fn moment(&self, at: usize) -> Option<(f64, Moment)> {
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
    pub(super) fn upcoming(&self) -> Option<f64> {
        self.queue.peek().map(|Reverse(entry)| entry.0)
    }

    /// When an element reaches the next of the given parts of its simple
    /// duration. None is a new value at every moment.
    pub(super) fn step(&self, at: usize, parts: Option<&[f64]>) -> Option<f64> {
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
