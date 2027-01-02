//! The timing members of SVG elements, begins and ends by events, and the
//! events of animation elements.
//! https://svgwg.org/specs/animations/#InterfaceSVGAnimationElement
use super::script_interface_tables::{Act, Behavior, ChildDocuments, Handles};
use super::*;
use crate::image::svg_timing::{Cue, Schedule, Timing};
use crate::interface_description::{Argument, Exposure, Interface, LiveProperties, Member, Parent, Signature, Type};
use crate::javascript::ScriptedOperation;
use std::collections::{BTreeMap, VecDeque};

/// The events of animation elements, with the properties of their handlers.
const EVENTS: [(&str, &str); 3] = [("onbegin", "beginEvent"), ("onend", "endEvent"), ("onrepeat", "repeatEvent")];

type Method = fn(&mut Bridge<'_>, u32, &[Value]) -> Result<Value, String>;

const fn method(act: Method) -> Behavior {
    Behavior { child_documents: ChildDocuments::Refused, check: |bridge, object, _| bridge.native_node_access(object), act: Act::Native(act) }
}

const fn scripted(operation: ScriptedOperation) -> Behavior {
    Behavior { child_documents: ChildDocuments::Refused, check: |bridge, object, _| bridge.native_node_access(object), act: Act::Scripted(operation) }
}

const FLOAT: Type = Type::Float { single: true, unrestricted: false };
const HANDLER: Type = Type::Nullable(&Type::CallbackFunction);
const READ_FLOAT: Signature = Signature::new(&[], FLOAT);
const PLAIN: Signature = Signature::new(&[], Type::Undefined);
const OFFSET: Signature = Signature::new(&[Argument::new("offset", FLOAT)], Type::Undefined);

const fn handler(index: usize) -> Member<Handles> {
    let set: Method = match index {
        0 => |bridge, object, args| bridge.set_time_handler(object, 0, &args[0]),
        1 => |bridge, object, args| bridge.set_time_handler(object, 1, &args[0]),
        _ => |bridge, object, args| bridge.set_time_handler(object, 2, &args[0]),
    };
    Member::attribute(EVENTS[index].0, HANDLER, scripted(ScriptedOperation::ANIMATION_HANDLERS[index]), method(set)).converts_itself()
}

pub(super) static ANIMATION: Interface<Handles> = Interface {
    name: "SVGAnimationElement",
    parent: Parent::Described(&script_foreign_element::SVG),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.svg_element(object).is_some_and(|node| bridge.doc.is_animation(node)),
    constructor: None,
    mixins: &[],
    members: &[
        Member::read_only("targetElement", Type::Nullable(&Type::Interface("SVGElement")), method(|bridge, object, _| {
            let node = bridge.node(object)?;
            let target = bridge.animation_target(node)?;
            Ok(target.map_or(Value::Null, |node| Value::Host(node_handle(node))))
        })),
        handler(0), handler(1), handler(2),
        Member::operation("getStartTime", &[READ_FLOAT], scripted(ScriptedOperation::ANIMATION_START)),
        Member::operation("getCurrentTime", &[READ_FLOAT], method(|bridge, object, _| bridge.drawing_time(object))),
        Member::operation("getSimpleDuration", &[READ_FLOAT], scripted(ScriptedOperation::ANIMATION_DURATION)),
        Member::operation("beginElement", &[PLAIN], method(|bridge, object, _| bridge.time_animation(object, false, 0.))),
        Member::operation("beginElementAt", &[OFFSET], method(|bridge, object, args| bridge.time_animation(object, false, args[0].to_number()))),
        Member::operation("endElement", &[PLAIN], method(|bridge, object, _| bridge.time_animation(object, true, 0.))),
        Member::operation("endElementAt", &[OFFSET], method(|bridge, object, args| bridge.time_animation(object, true, args[0].to_number()))),
    ],
    live: LiveProperties::NONE,
};

/// Further members of SVGSVGElement have no description yet.
pub(super) static ROOT: Interface<Handles> = Interface {
    name: "SVGSVGElement",
    parent: Parent::Described(&script_svg_shape::GRAPHICS),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.svg_element(object).is_some_and(|node| tag(bridge.doc, node) == "svg"),
    constructor: None,
    mixins: &[],
    members: &[
        Member::operation("pauseAnimations", &[PLAIN], method(|bridge, object, _| bridge.pause_drawing(object, true))),
        Member::operation("unpauseAnimations", &[PLAIN], method(|bridge, object, _| bridge.pause_drawing(object, false))),
        Member::operation("animationsPaused", &[Signature::new(&[], Type::Boolean)], method(|bridge, object, _| {
            let root = bridge.drawing(object)?;
            Ok(Value::Bool(bridge.doc.svg_times.clock(root).paused()))
        })),
        Member::operation("getCurrentTime", &[READ_FLOAT], method(|bridge, object, _| bridge.drawing_time(object))),
        Member::operation("setCurrentTime", &[Signature::new(&[Argument::new("seconds", FLOAT)], Type::Undefined)],
            method(|bridge, object, args| bridge.seek_drawing(object, args[0].to_number()))),
        script_svg_shape::NEW_POINT, script_svg_shape::NEW_MATRIX, script_svg_shape::NEW_RECT,
    ],
    live: LiveProperties::NONE,
};

/// https://svgwg.org/specs/animations/#InterfaceTimeEvent
pub(super) static TIME_EVENT: Interface<Handles> = Interface {
    name: "TimeEvent",
    parent: Parent::Named("Event"),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.time_event(object).is_some(),
    constructor: None,
    mixins: &[],
    members: &[
        Member::read_only("view", Type::Nullable(&Type::Interface("Window")), READ_EVENT_VIEW),
        Member::read_only("detail", Type::LONG, READ_EVENT_DETAIL),
    ],
    live: LiveProperties::NONE,
};

const READ_EVENT_VIEW: Behavior = Behavior { child_documents: ChildDocuments::Refused, check: |_, _, _| Ok(()), act: Act::Native(|_, _, _| Ok(Value::Host(WINDOW))) };
const READ_EVENT_DETAIL: Behavior = Behavior { child_documents: ChildDocuments::Refused, check: |_, _, _| Ok(()),
    act: Act::Native(|bridge, object, _| Ok(Value::Number(f64::from(bridge.time_event(object).unwrap_or(0))))) };

/// A begin or end that waits for an event of an element.
struct Trigger {
    base: usize,
    name: String,
    animation: usize,
    offset: f64,
    ends: bool,
}

/// The animation elements of one drawing.
struct Drawing {
    schedule: Schedule,
    elements: Vec<usize>,
}

/// What the script side knows about the drawings of a document. It is read
/// again after every change of the tree.
#[derive(Default)]
pub(super) struct Timelines {
    /// The commits and the size of the tree that it was read from, and the
    /// count of changes to its clocks.
    read: Option<(u64, usize, u64)>,
    drawings: BTreeMap<usize, Drawing>,
    /// The drawing of each animation element, and its place there.
    places: HashMap<usize, (usize, usize)>,
    triggers: Vec<Trigger>,
    /// Since when anyone listens to the events of animation elements.
    listened: Option<Instant>,
    waiting: VecDeque<(usize, Cue)>,
    due: Option<Instant>,
}

impl Timelines {
    pub(super) fn deadline(&self) -> Option<Instant> { self.due }

    pub(super) fn listen(&mut self, event: crate::dom_string::DomStringRef<'_>) {
        if self.listened.is_none() && EVENTS.iter().any(|(_, name)| event.equals(name)) { self.listened = Some(Instant::now()); }
    }

    pub(super) fn clear(&mut self) { *self = Self::default(); }
}

/// The time as a script sees it.
fn seconds(time: f64) -> Value { Value::Number(f64::from(time as f32)) }

impl Bridge<'_> {
    pub(super) fn svg_element(&self, object: u32) -> Option<usize> {
        node_index(object).filter(|&node| self.doc.nodes.get(node).is_some_and(|record| record.namespace == crate::html::Namespace::Svg
            && matches!(record.kind, NodeKind::Element { .. })) && self.dom_accessible(node))
    }

    /// The element that an animation element changes.
    fn animation_target(&mut self, node: usize) -> Result<Option<usize>, String> {
        let NodeKind::Element { attrs, .. } = &self.doc.nodes[node].kind else { return Ok(None) };
        let address = attrs.iter().find(|attr| attr.name.html_is("href"))
            .or_else(|| attrs.iter().find(|attr| attr.name.matches(Some("http://www.w3.org/1999/xlink"), "href"))).map(|attr| attr.value.to_string());
        let target = match address {
            Some(address) => match crate::svg_reference::fragment(address.trim()) {
                Some(id) => self.doc.element_by_id(crate::dom_string::DomStringRef::Scalar(id), &mut |work| self.state.work(work))?,
                None => None,
            },
            None => self.doc.nodes.parent(node),
        };
        Ok(target.filter(|&target| self.doc.nodes[target].namespace == crate::html::Namespace::Svg))
    }

    /// The outermost `svg` element around an SVG element.
    fn drawing(&self, object: u32) -> Result<usize, String> {
        self.svg_element(object).and_then(|node| self.doc.drawing_root(node)).ok_or_else(|| "The element is in no drawing.".into())
    }

    fn drawing_time(&mut self, object: u32) -> Result<Value, String> {
        let root = self.svg_element(object).filter(|&node| self.doc.nodes.connected(node)).and_then(|node| self.doc.drawing_root(node));
        Ok(seconds(root.map_or(0., |root| self.doc.svg_times.clock(root).at(Instant::now()))))
    }

    fn pause_drawing(&mut self, object: u32, paused: bool) -> Result<Value, String> {
        let root = self.drawing(object)?;
        self.read_timelines()?;
        let mut clock = self.doc.svg_times.clock(root);
        if clock.paused() != paused {
            clock.pause(paused, Instant::now());
            self.doc.svg_times.set_clock(root, clock);
            self.know_changes();
            self.state.layout_changed();
        }
        Ok(Value::Undefined)
    }

    /// Events between the old and the new time are not sent.
    fn seek_drawing(&mut self, object: u32, time: f64) -> Result<Value, String> {
        let root = self.drawing(object)?;
        self.read_timelines()?;
        let (now, time) = (Instant::now(), f64::from(time as f32).max(0.));
        let mut clock = self.doc.svg_times.clock(root);
        clock.seek(time, now);
        self.doc.svg_times.set_clock(root, clock);
        self.know_changes();
        if let Some(drawing) = self.state.svg_timelines.drawings.get_mut(&root) { drawing.schedule.log_after(time); }
        self.state.layout_changed();
        Ok(Value::Undefined)
    }

    /// The timelines follow a change that a script has made. They have to be
    /// read before it, since a key that the user presses changes the clocks too.
    fn know_changes(&mut self) {
        if let Some(read) = &mut self.state.svg_timelines.read { read.2 = self.doc.svg_times.changes(); }
    }

    /// Read the animation elements of the document if it has changed.
    fn read_timelines(&mut self) -> Result<(), String> {
        let state = self.state.dom_commits.map(|commits| (commits, self.doc.nodes.len(), self.doc.svg_times.changes()));
        if state.is_some() && self.state.svg_timelines.read == state { return Ok(()); }
        self.state.work(self.doc.nodes.len())?;
        let mut old = std::mem::take(&mut self.state.svg_timelines.drawings);
        let mut drawings: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for node in (0..self.doc.nodes.len()).filter(|&node| self.doc.is_animation(node)) {
            if !self.doc.nodes.connected(node) { continue; }
            if let Some(root) = self.doc.drawing_root(node) { drawings.entry(root).or_default().push(node); }
        }
        let (mut places, mut triggers) = (HashMap::new(), Vec::new());
        for (root, elements) in drawings {
            let mut ids: HashMap<&str, usize> = HashMap::new();
            for (at, &node) in elements.iter().enumerate() {
                self.state.work(8)?;
                places.insert(node, (root, at));
                if let Some(id) = self.doc.attr(node, "id") { ids.entry(id).or_insert(at); }
            }
            let schedule = Schedule::new(elements.iter().map(|&node| (Timing::read(|key| self.doc.svg_attr(node, key)), self.doc.svg_times.given(node))), &|id| ids.get(id).copied(),
                self.doc.svg_times.clock(root).begun());
            let mut found = Vec::new();
            for &node in &elements {
                found.extend(Timing::read(|key| self.doc.svg_attr(node, key)).events()
                    .map(|event| (node, event.base.map(str::to_owned), event.name.to_owned(), event.offset, event.ends)));
            }
            for (animation, base, name, offset, ends) in found {
                let base = match base {
                    Some(id) => self.doc.element_by_id(crate::dom_string::DomStringRef::Scalar(&id), &mut |work| self.state.work(work))?,
                    None => self.animation_target(animation)?,
                };
                if let Some(base) = base { triggers.push(Trigger { base, name, animation, offset, ends }); }
            }
            let mut drawing = Drawing { schedule, elements };
            drawing.schedule.log_after(old.remove(&root).map_or(f64::NEG_INFINITY, |old| old.schedule.told()));
            self.state.svg_timelines.drawings.insert(root, drawing);
        }
        let timelines = &mut self.state.svg_timelines;
        (timelines.places, timelines.triggers, timelines.read) = (places, triggers, state);
        Ok(())
    }

    /// Bring a drawing to the present, and return its time. None is a drawing
    /// without animation, or one with too many intervals.
    fn advance_drawing(&mut self, root: usize) -> Result<Option<f64>, String> {
        self.state.work(1)?;
        let now = self.doc.svg_times.clock(root).at(Instant::now());
        let Some(drawing) = self.state.svg_timelines.drawings.get_mut(&root) else { return Ok(None) };
        if let Err(error) = drawing.schedule.advance(now, &mut || Ok(())) {
            self.state.svg_timelines.drawings.remove(&root);
            self.state.error("SVG animation", &error);
            return Ok(None);
        }
        let log = drawing.schedule.take_log();
        if let Some(since) = self.state.svg_timelines.listened {
            // Nobody heard of what happened before someone listened.
            let since = self.doc.svg_times.clock(root).passed(since);
            for (_, at, cue) in log.into_iter().filter(|(time, ..)| since.is_none_or(|since| *time > since)) {
                let node = self.state.svg_timelines.drawings[&root].elements[at];
                if self.hears(node, cue)? { self.state.svg_timelines.waiting.push_back((node, cue)); }
            }
        }
        Ok(Some(now))
    }

    /// Whether an event of an animation element has a listener. It does not
    /// bubble, but others can capture it.
    fn hears(&mut self, node: usize, cue: Cue) -> Result<bool, String> {
        self.state.work(self.state.listeners.len())?;
        let name = event_name(cue);
        Ok(self.state.listeners.iter().any(|listener| listener.event == name && (listener.options.capture || listener.target == node_handle(node))))
    }

    /// The begin of the current or next interval. None is no such interval.
    pub(super) fn animation_start(&mut self, object: u32) -> Result<Option<f64>, String> {
        let node = self.node(object)?;
        self.read_timelines()?;
        let Some(&(root, at)) = self.state.svg_timelines.places.get(&node) else { return Ok(None) };
        if self.advance_drawing(root)?.is_none() { return Ok(None); }
        Ok(self.state.svg_timelines.drawings[&root].schedule.start(at).map(|time| f64::from(time as f32)))
    }

    pub(super) fn animation_duration(&self, object: u32) -> Option<f64> {
        let node = self.svg_element(object)?;
        Timing::read(|key| self.doc.svg_attr(node, key)).duration().map(|time| f64::from(time as f32))
    }

    fn time_animation(&mut self, object: u32, ends: bool, offset: f64) -> Result<Value, String> {
        let node = self.node(object)?;
        self.read_timelines()?;
        self.give_time(node, ends, f64::from(offset as f32), false)?;
        Ok(Value::Undefined)
    }

    /// Begin or end an animation element at some time from now.
    fn give_time(&mut self, node: usize, ends: bool, offset: f64, by_event: bool) -> Result<(), String> {
        let Some(&(root, at)) = self.state.svg_timelines.places.get(&node) else { return Ok(()) };
        let Some(now) = self.advance_drawing(root)? else { return Ok(()) };
        let schedule = &mut self.state.svg_timelines.drawings.get_mut(&root).expect("a drawing that advanced").schedule;
        let time = match schedule.time_from(at, ends, now, offset) {
            Some(time) => time,
            None if by_event => return Ok(()),
            None => now + offset,
        };
        if schedule.give(at, ends, time) {
            self.doc.svg_times.give(node, ends, time);
            self.know_changes();
            self.advance_drawing(root)?;
            // An event without listeners is no job that would look for it.
            if self.state.svg_timelines.listened.is_some() { self.state.svg_timelines.due = Some(Instant::now()); }
            self.state.layout_changed();
        }
        Ok(())
    }

    /// An event has reached the listeners of an element that do not capture.
    pub(super) fn time_by_event(&mut self, current: u32, named: &dyn Fn(&str) -> bool) -> Result<(), String> {
        if !self.doc.nodes.animated() { return Ok(()); }
        let Some(node) = node_index(current) else { return Ok(()) };
        self.read_timelines()?;
        self.state.work(self.state.svg_timelines.triggers.len())?;
        let found: Vec<_> = self.state.svg_timelines.triggers.iter().filter(|trigger| trigger.base == node && named(&trigger.name))
            .map(|trigger| (trigger.animation, trigger.ends, trigger.offset)).collect();
        for (animation, ends, offset) in found { self.give_time(animation, ends, offset, true)?; }
        Ok(())
    }

    /// Collect the events that are due, and find the time of the next one.
    fn collect_time_events(&mut self) -> Result<(), String> {
        if self.state.svg_timelines.listened.is_none() || !self.doc.nodes.animated() { return Ok(()); }
        self.read_timelines()?;
        let roots: Vec<usize> = self.state.svg_timelines.drawings.keys().copied().collect();
        let mut due: Option<Instant> = None;
        for root in roots {
            if self.advance_drawing(root)?.is_none() { continue; }
            let next = self.state.svg_timelines.drawings[&root].schedule.upcoming().and_then(|next| self.doc.svg_times.clock(root).reaches(next));
            due = due.into_iter().chain(next).min();
        }
        self.state.svg_timelines.due = if self.state.svg_timelines.waiting.is_empty() { due } else { Some(Instant::now()) };
        Ok(())
    }

    fn begin_time_event(&mut self, node: usize, cue: Cue) -> Result<Option<usize>, String> {
        self.state.rebuild(self.doc)?;
        if !self.doc.nodes.connected(node) || !self.hears(node, cue)? { return Ok(None); }
        let detail = if let Cue::Repeat(count) = cue { count.min(i32::MAX as u32) as i32 } else { 0 };
        let event = self.construct_time_event(event_name(cue), detail)?;
        self.begin_trusted_event(node_handle(node), event).map(Some)
    }

    pub(super) fn time_handler(&mut self, object: u32, index: usize) -> Result<Value, String> {
        self.state.work(self.state.listeners.len())?;
        Ok(self.state.listeners.iter().find(|listener| listener.target == object && listener.property && listener.event == EVENTS[index].1)
            .map_or(Value::Null, |listener| listener.callback.clone()))
    }

    fn set_time_handler(&mut self, object: u32, index: usize, value: &Value) -> Result<Value, String> {
        let event = EVENTS[index].1;
        match value {
            Value::Function(_) => self.state.add_listener(object, event, value.clone(), true, ListenerOptions::default())?,
            _ => self.state.retain_listeners(|listener| !(listener.target == object && listener.property && listener.event == event))?,
        }
        Ok(Value::Undefined)
    }
}

fn event_name(cue: Cue) -> &'static str {
    match cue { Cue::Begin => "beginEvent", Cue::End => "endEvent", Cue::Repeat(_) => "repeatEvent" }
}

/// The interface of an SVG element, or the nearest one that is implemented.
pub(super) fn interface(tag: &str) -> &'static str {
    match tag {
        "svg" => "SVGSVGElement",
        "animate" => "SVGAnimateElement",
        "set" => "SVGSetElement",
        "animateMotion" => "SVGAnimateMotionElement",
        "animateTransform" => "SVGAnimateTransformElement",
        "discard" => "SVGDiscardElement",
        "a" | "defs" | "foreignObject" | "g" | "image" | "switch" | "symbol" | "unknown" | "use" => "SVGGraphicsElement",
        "text" => "SVGTextElement",
        "tspan" => "SVGTSpanElement",
        "textPath" => "SVGTextPathElement",
        _ => script_svg_shape::shape(tag).unwrap_or("SVGElement"),
    }
}

/// The event of a handler attribute of an animation element.
pub(super) fn handler_attribute(name: &str) -> Option<&'static str> { EVENTS.iter().find(|(attribute, _)| *attribute == name).map(|(_, event)| *event) }

impl Page {
    /// Called after every job, which may have changed what is due. A drawing
    /// does not begin before the scripts of its page have added listeners.
    pub(super) fn schedule_time_events(&mut self, doc: &mut Document, forms: &mut Forms) {
        if self.state.svg_timelines.listened.is_none() || !self.state.startup_complete { return; }
        if let Err(error) = (Bridge { doc, forms, state: &mut self.state }).collect_time_events() {
            self.state.svg_timelines.due = None;
            self.state.error("SVG animation", &error);
        }
    }

    pub(super) fn poll_time_event(&mut self, doc: &mut Document, forms: &mut Forms) -> Outcome {
        self.begin_job();
        let before = self.state.errors;
        self.schedule_time_events(doc, forms);
        if let Some((node, cue)) = self.state.svg_timelines.waiting.pop_front() {
            self.dispatch_retained_event(doc, forms, event_name(cue), |bridge| bridge.begin_time_event(node, cue));
            self.schedule_time_events(doc, forms);
        }
        Outcome { layout_changed: std::mem::take(&mut self.state.changed), errors: self.state.errors.saturating_sub(before), ..Outcome::default() }
    }
}

#[cfg(test)]
#[path = "script_svg_time_tests.rs"]
mod tests;
