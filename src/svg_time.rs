//! The clocks of the SVG drawings in a document, and the times at which calls
//! and events begin or end their animation elements. Scripts change them and
//! the painter reads them, on the thread that owns the document.
use super::{Document, Namespace, NodeKind};
use crate::image::svg_timing::{wallclock, Given};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Times that one element keeps of each kind. The oldest go first.
const MAX_GIVEN: usize = 1024;

/// The document time of one drawing, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Clock {
    /// The time that it had at a moment of the system clock.
    time: f64,
    since: Instant,
    paused: bool,
    /// When it began, in milliseconds since 1970. Pauses do not move it.
    begun: f64,
}

impl Clock {
    pub(crate) fn new(since: Instant) -> Self { Self { time: 0., since, paused: false, begun: wallclock::now() - since.elapsed().as_secs_f64() * 1000. } }

    pub(crate) fn at(&self, now: Instant) -> f64 {
        if self.paused { self.time } else { self.time + now.saturating_duration_since(self.since).as_secs_f64() }
    }

    /// When it reaches a time. None is never.
    pub(crate) fn reaches(&self, time: f64) -> Option<Instant> {
        if self.paused { return None; }
        self.since.checked_add(Duration::try_from_secs_f64((time - self.time).max(0.)).ok()?)
    }

    /// The time at a moment, or None if the clock began later.
    pub(crate) fn passed(&self, moment: Instant) -> Option<f64> { (moment > self.since).then(|| self.at(moment)) }

    pub(crate) fn begun(&self) -> f64 { self.begun }

    pub(crate) fn paused(&self) -> bool { self.paused }

    pub(crate) fn pause(&mut self, paused: bool, now: Instant) { *self = Self { time: self.at(now), since: now, paused, ..*self }; }

    pub(crate) fn seek(&mut self, time: f64, now: Instant) { *self = Self { time, since: now, ..*self }; }
}

#[derive(Debug, Default)]
struct Times {
    clocks: HashMap<usize, Clock>,
    given: HashMap<usize, Given>,
    changes: u64,
}

#[derive(Debug, Default)]
pub(crate) struct Store(Mutex<Times>);

impl Store {
    fn times(&self) -> MutexGuard<'_, Times> { self.0.lock().unwrap_or_else(PoisonError::into_inner) }

    /// The clock of the drawing with this outermost element. It begins when it
    /// is first asked for, by the painter or by a script.
    pub(crate) fn clock(&self, root: usize) -> Clock { *self.times().clocks.entry(root).or_insert_with(|| Clock::new(Instant::now())) }

    pub(crate) fn set_clock(&self, root: usize, clock: Clock) {
        let mut times = self.times();
        times.clocks.insert(root, clock);
        times.changes += 1;
    }

    pub(crate) fn given(&self, element: usize) -> Given { self.times().given.get(&element).cloned().unwrap_or_default() }

    pub(crate) fn give(&self, element: usize, ends: bool, time: f64) {
        let mut times = self.times();
        let given = times.given.entry(element).or_default();
        let list = if ends { &mut given.ends } else { &mut given.begins };
        if list.len() == MAX_GIVEN { list.remove(0); }
        list.push(time);
        times.changes += 1;
    }

    /// A number that differs after every change by a script or an event.
    pub(crate) fn changes(&self) -> u64 { self.times().changes }
}

impl Document {
    /// The outermost `svg` element of the drawing around an SVG element.
    pub(crate) fn drawing_root(&self, node: usize) -> Option<usize> {
        self.nodes.ancestors(node).take_while(|&node| self.nodes[node].namespace == Namespace::Svg)
            .filter(|&node| matches!(&self.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "svg")).last()
    }

    /// An attribute of an SVG element, whose names can have capital letters.
    pub(crate) fn svg_attr(&self, node: usize, name: &str) -> Option<&str> {
        let NodeKind::Element { attrs, .. } = &self.nodes.get(node)?.kind else { return None };
        attrs.iter().find(|attr| attr.name.html_is(name)).map(|attr| attr.value.render_projection())
    }

    /// Whether a node is an SVG element that animates another one.
    pub(crate) fn is_animation(&self, node: usize) -> bool { self.nodes.get(node).is_some_and(|node| super::animation_record(&node.kind, node.namespace)) }
}

#[path = "svg_access_keys.rs"]
mod access_keys;

#[cfg(test)]
#[path = "svg_time_tests.rs"]
mod tests;
