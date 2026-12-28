//! The events of style elements. Each update that gives a connected element a
//! sheet ends in `load`. If it imports others, their answer brings the event,
//! and `error` if one of them is missing.
//! https://html.spec.whatwg.org/multipage/semantics.html#update-a-style-block
use super::*;
use std::collections::VecDeque;

struct Task { node: usize, event: &'static str, queued: Instant }

#[derive(Default)]
pub(super) struct StyleEvents {
    /// Elements that the parser has not reached yet, and those that it has just
    /// made from written text, with the event of their update.
    markup: Vec<(usize, Option<&'static str>)>,
    /// Elements that scripts have changed or added.
    tasks: VecDeque<Task>,
}

impl StyleEvents {
    pub(super) fn deadline(&self) -> Option<Instant> { self.tasks.front().map(|task| task.queued) }
}

impl State {
    /// The parser has finished this element. Its event comes before the next
    /// script, and not as a task of the script that wrote it.
    pub(super) fn parsed_style(&mut self, node: usize) {
        let Some(at) = self.style_events.tasks.iter().position(|task| task.node == node) else { return };
        let event = self.style_events.tasks.remove(at).map(|task| task.event);
        self.style_events.markup.push((node, event));
    }

    fn queue_style_event(&mut self, node: usize, event: &'static str) {
        let slot = std::mem::size_of::<Task>();
        let tasks = &mut self.style_events.tasks;
        if tasks.len() == tasks.capacity() {
            let (before, room) = (tasks.capacity(), self.retained_limit.saturating_sub(self.retained) / slot);
            let more = before.max(4).min(room);
            if more == 0 || tasks.try_reserve_exact(more).is_err() {
                return self.error("Style events", "The events of changed style elements exceed the retained storage.");
            }
            self.retained += (tasks.capacity() - before) * slot;
        }
        tasks.push_back(Task { node, event, queued: Instant::now() });
    }
}

impl Bridge<'_> {
    /// Queue the event of an element whose sheet is new.
    pub(super) fn style_updated(&mut self, node: usize) {
        if !self.state.enabled || !self.doc.scripting_enabled { return; }
        if let Some(event) = self.state.updated_style_event(self.doc, node) { self.state.queue_style_event(node, event); }
    }
}

impl Page {
    /// Remember the style elements of the markup.
    pub(super) fn begin_style_events(&mut self, doc: &Document) {
        self.clear_style_events();
        self.state.style_events.markup = (0..doc.nodes.len()).filter(|&node| crate::html::resource_name(&doc.nodes[node]) == "style").map(|node| (node, None)).collect();
    }

    pub(super) fn clear_style_events(&mut self) {
        let events = std::mem::take(&mut self.state.style_events);
        self.state.retained = self.state.retained.saturating_sub(events.tasks.capacity() * std::mem::size_of::<Task>());
    }

    /// Whether the parser has passed a style element whose event has not come.
    pub(super) fn parsed_style_due(&self, doc: &Document) -> bool {
        self.state.style_events.markup.iter().any(|&(node, _)| doc.nodes.connected(node))
    }

    /// Let the elements that the parser has passed take their turn among the
    /// links whose sheets have arrived.
    pub(super) fn reach_parsed_styles(&mut self, doc: &Document) {
        if self.state.style_events.markup.is_empty() { return; }
        let (reached, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.state.style_events.markup).into_iter().partition(|&(node, _)| doc.nodes.connected(node));
        self.state.style_events.markup = later;
        for (node, event) in reached {
            let event = event.or_else(|| self.state.parsed_style_complete(doc, node).then(|| if doc.styles_missing_imports.contains(&node) { "error" } else { "load" }));
            if let Some(event) = event { self.state.stylesheets.sheet_ended(node, event); }
        }
    }

    /// Send them before the script where the parser stands.
    pub(super) fn report_parsed_styles(&mut self, doc: &mut Document, forms: &mut Forms, script: Option<usize>) {
        self.reach_parsed_styles(doc);
        let point = script.filter(|_| self.state.ready == "loading");
        let writing = self.state.writing.enter(point, false);
        self.report_reached_sheets(doc, forms, false);
        self.state.writing.leave(writing);
    }

    fn next_style_event(&mut self, doc: &mut Document, forms: &mut Forms) -> bool {
        let Some(task) = self.state.style_events.tasks.pop_front() else { return false };
        if self.state.style_events.tasks.is_empty() {
            let markup = std::mem::take(&mut self.state.style_events.markup);
            self.clear_style_events();
            self.state.style_events.markup = markup;
        }
        self.begin_job();
        self.dispatch(doc, forms, task.node, task.event, false);
        true
    }

    /// One change is one task.
    pub(super) fn poll_style_event(&mut self, doc: &mut Document, forms: &mut Forms) -> Option<Outcome> {
        if self.state.retiring || self.execution_interrupted() { return None; }
        let before = self.state.errors;
        if !self.next_style_event(doc, forms) { return None; }
        Some(Outcome { layout_changed: std::mem::take(&mut self.state.changed), errors: self.state.errors.saturating_sub(before), ..Outcome::default() })
    }

    /// The events that wait when the page has loaded come before its own.
    pub(super) fn report_style_events(&mut self, doc: &mut Document, forms: &mut Forms) {
        for _ in 0..self.state.style_events.tasks.len() {
            if self.execution_interrupted() || !self.next_style_event(doc, forms) { return; }
        }
    }
}

#[cfg(test)]
#[path = "script_style_events_tests.rs"]
mod tests;
