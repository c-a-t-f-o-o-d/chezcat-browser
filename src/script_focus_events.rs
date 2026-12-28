//! Moves of the focus: their steps and events, and elements with `autofocus`.
//! https://html.spec.whatwg.org/multipage/interaction.html#focus-processing-model
use super::*;
use crate::javascript::FocusOptions;

/// What a page knows about its focus besides the element that holds it.
#[derive(Default)]
pub(super) struct FocusState {
    /// The page moved the focus itself, and the window has yet to follow.
    moved: bool,
    changes: Vec<Change>,
    /// The control that gets the focus from a validation report.
    pub(super) invalid: Option<usize>,
    /// A control and its text before the user edited it.
    edited: Option<(usize, String)>,
    /// Elements with `autofocus` in the order of their insertion.
    candidates: Vec<usize>,
    /// The page has used its one chance to place the focus by itself.
    placed: bool,
    due: Option<Instant>,
}

/// A move of the focus between two elements, and the number of its next step.
struct Change { previous: Option<usize>, next: Option<usize>, step: u8, by_script: bool }

/// An event of a move. A focus event names the other element, if there is one.
struct Fired { target: usize, name: &'static str, related: Option<Option<usize>> }

impl Fired {
    fn focus(target: usize, name: &'static str, related: Option<usize>) -> Self { Self { target, name, related: Some(related) } }
    fn bubbles(&self) -> bool { !matches!(self.name, "blur" | "focus") }
}

impl State {
    pub(super) fn focus_moved(&self) -> bool { self.dom.focus.moved }

    /// The element left the document, which has no events.
    pub(super) fn drop_focus(&mut self, doc: &Document) {
        doc.release_key();
        doc.native_focus.set(None);
        self.dom.focus.moved = true;
    }

    fn set_focus(&mut self, doc: &Document, node: Option<usize>) {
        if doc.native_focus.get() == node { return; }
        doc.release_key();
        doc.native_focus.set(node);
        self.dom.focus.moved = true;
        self.layout_changed();
    }

    /// Take the next step of a move, up to an event. The element that loses
    /// the focus hears of it while no element has it. A listener that moves
    /// the focus itself has the last word.
    fn next_focus_event(&mut self, doc: &Document, forms: &Forms, change: &mut Change) -> Result<Option<Fired>, String> {
        loop {
            self.rebuild(doc)?;
            let now = doc.native_focus.get();
            let step = change.step;
            change.step += 1;
            let fired = match step {
                0 => change.previous.filter(|&node| self.take_edit(forms, node))
                    .map(|target| Fired { target, name: "change", related: None }),
                1 => {
                    if now.is_some() && now != change.previous { return Ok(None); }
                    doc.fragment_focus_start.set(None);
                    self.set_focus(doc, None);
                    change.previous.map(|node| Fired::focus(node, "blur", change.next))
                }
                2 => change.previous.map(|node| Fired::focus(node, "focusout", change.next)),
                3 => {
                    let next = change.next.filter(|&node| now.is_none() && doc.active(node) && crate::focusable::holds(doc, forms, node));
                    let Some(node) = next else { return Ok(None) };
                    crate::focusable::show(doc, forms, node, change.by_script && change.previous.is_some());
                    self.set_focus(doc, next);
                    Some(Fired::focus(node, "focus", change.previous))
                }
                4 if now == change.next => change.next.map(|node| Fired::focus(node, "focusin", change.previous)),
                _ => return Ok(None),
            };
            if let Some(mut fired) = fired.filter(|fired| doc.active(fired.target)) {
                fired.related = fired.related.map(|related| related.filter(|&node| doc.active(node)));
                return Ok(Some(fired));
            }
        }
    }

    /// Whether the user changed the text of a control since the last time
    /// that the page heard of it. A text that a script set does not count.
    fn take_edit(&mut self, forms: &Forms, node: usize) -> bool {
        let Some((edited, before)) = self.dom.focus.edited.take() else { return false };
        edited == node && forms.controls.get(&node).is_some_and(|control| control.last_value_change_user && control.value.text() != before)
    }

    /// An element is hidden only if the page has a layout that says so.
    pub(super) fn shows(&mut self, doc: &Document, forms: &Forms, node: usize) -> bool {
        let Some(geometry) = self.geometry.as_mut() else { return true };
        geometry.shown(doc, forms, node, &mut self.host_work, &mut self.copy_work).unwrap_or(true)
    }

    /// An element came into the document.
    pub(super) fn note_autofocus(&mut self, doc: &Document, node: usize) {
        if self.dom.focus.placed || doc.attr(node, "autofocus").is_none() { return; }
        let candidates = &mut self.dom.focus.candidates;
        candidates.retain(|&candidate| candidate != node);
        candidates.push(node);
        self.arm_autofocus();
    }

    /// The first turn after the parser is the first one that draws the page.
    pub(super) fn arm_autofocus(&mut self) {
        let focus = &mut self.dom.focus;
        if self.startup_complete && !focus.placed && !focus.candidates.is_empty() { focus.due.get_or_insert_with(Instant::now); }
    }

    pub(super) fn autofocus_due(&self) -> Option<Instant> { self.dom.focus.due }
}

impl Page {
    /// Whether the page moved the focus itself since the last call.
    pub(crate) fn take_focus_move(&mut self) -> bool { std::mem::take(&mut self.state.dom.focus.moved) }

    /// Whether an element that can hold the focus is shown.
    pub(crate) fn shows(&mut self, doc: &Document, forms: &Forms, node: usize) -> bool { self.state.shows(doc, forms, node) }

    /// The user edited a control. It had this text before, and a script or
    /// the user had written it.
    pub(crate) fn note_edit(&mut self, node: usize, before: String, by_user: bool) {
        let edited = &mut self.state.dom.focus.edited;
        if !by_user || edited.as_ref().is_none_or(|(edited, _)| *edited != node) { *edited = Some((node, before)); }
    }

    /// Tell the page about an edit that is complete, as Enter makes it.
    pub(crate) fn commit_edit(&mut self, doc: &mut Document, forms: &mut Forms, node: usize) -> Option<Outcome> {
        self.state.take_edit(forms, node).then(|| self.dispatch(doc, forms, node, "change", false))
    }

    /// Move the focus for the user or for `autofocus`, outside of a script.
    pub(crate) fn focus_transition(&mut self, doc: &mut Document, forms: &mut Forms, previous: Option<usize>, next: Option<usize>) -> Outcome {
        let before = self.state.errors;
        doc.fragment_focus_start.set(None);
        if previous == next || !self.state.enabled || !doc.scripting_enabled {
            let before = (doc.native_focus.get(), doc.user_action.followed());
            crate::focusable::place(doc, forms, next);
            if before != (next, doc.user_action.followed()) { self.state.layout_changed(); }
            self.state.dom.focus.moved = false;
            return Outcome::default();
        }
        // The window can have drawn the new focus already.
        doc.native_focus.set(previous);
        let mut change = Change { previous, next, step: 0, by_script: false };
        loop {
            let fired = match self.state.next_focus_event(doc, forms, &mut change) {
                Ok(Some(fired)) => fired,
                Ok(None) => break,
                Err(error) => { self.state.error("Focus transition", &error); break; }
            };
            let related = fired.related.map(|related| related.map(node_handle));
            let (_, complete) = self.dispatch_composed_status(doc, forms, node_handle(fired.target), fired.name,
                false, fired.bubbles(), related.is_some(), None, related, None);
            if !complete { break; }
        }
        // A listener that never ends does not keep the user from moving on.
        if change.step <= 3 && doc.native_focus.get().is_none_or(|node| Some(node) == previous) {
            if let Some(node) = next { crate::focusable::show(doc, forms, node, false); }
            self.state.set_focus(doc, next);
        }
        self.state.dom.focus.moved = doc.native_focus.get() != next;
        Outcome {
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
            ..Outcome::default()
        }
    }

    /// Give the focus to the first element with `autofocus` that can hold it.
    /// https://html.spec.whatwg.org/multipage/interaction.html#flush-autofocus-candidates
    pub(super) fn place_autofocus(&mut self, doc: &mut Document, forms: &mut Forms) -> Outcome {
        self.begin_job();
        self.state.dom.focus.due = None;
        if let Err(error) = self.state.rebuild(doc) {
            self.state.error("autofocus", &error);
            return Outcome { errors: 1, ..Outcome::default() };
        }
        let mut candidates = std::mem::take(&mut self.state.dom.focus.candidates).into_iter();
        // The user, a script or the address has chosen a place already.
        if doc.native_focus.get().is_some() || self.has_target_element(doc) {
            self.state.dom.focus.placed = true;
            return Outcome::default();
        }
        let chosen = candidates.find(|&node| doc.active(node) && doc.nodes.connected(node)
            && crate::focusable::holds(doc, forms, node) && self.state.shows(doc, forms, node));
        if chosen.is_none() { return Outcome::default(); }
        self.state.dom.focus.placed = true;
        let outcome = self.focus_transition(doc, forms, None, chosen);
        self.state.dom.focus.moved = true;
        outcome
    }

    fn has_target_element(&self, doc: &Document) -> bool {
        crate::focusable::has_target(doc, self.state.location.as_ref().and_then(|location| location.source.fragment.as_deref()))
    }
}

impl Bridge<'_> {
    /// An element of the page itself. Those of other documents have no focus.
    fn focus_node(&self, object: u32) -> Option<usize> {
        if self.inert_node_type(object).is_some() || self.is_frame_handle(object) { return None; }
        node_index(object).filter(|&node| node < self.doc.nodes.len() && self.doc.active(node) && self.doc.nodes.connected(node))
    }

    /// Start to give the focus to an element or to take it away. There is no
    /// number when nothing changes.
    pub(super) fn begin_native_focus_change(&mut self, object: u32, gain: bool) -> Result<Option<usize>, String> {
        self.state.rebuild(self.doc)?;
        let Some(node) = self.focus_node(object) else { return Ok(None) };
        let previous = self.doc.native_focus.get();
        let held = previous == Some(node);
        let moves = if gain { !held && crate::focusable::holds(self.doc, self.forms, node) && self.state.shows(self.doc, self.forms, node) }
            else { held && !crate::focusable::is_inert(self.doc, node) };
        if !moves { return Ok(None); }
        let changes = &mut self.state.dom.focus.changes;
        changes.push(Change { previous, next: gain.then_some(node), step: 0, by_script: true });
        Ok(Some(changes.len() - 1))
    }

    /// The next event of a move, ready to be dispatched.
    pub(super) fn next_native_focus_event(&mut self, token: usize) -> Result<Option<usize>, String> {
        let change = self.state.dom.focus.changes.get_mut(token).ok_or("The focus change has ended.")?;
        let mut change = std::mem::replace(change, Change { previous: None, next: None, step: u8::MAX, by_script: true });
        let fired = self.state.next_focus_event(self.doc, self.forms, &mut change);
        self.state.dom.focus.changes[token] = change;
        let Some(fired) = fired? else { return Ok(None) };
        let name = [Value::String(fired.name.into())];
        let bubbles = ("bubbles", Value::Bool(fired.bubbles()));
        let event = match fired.related {
            None => self.construct_base_event(WINDOW, &name, Some(&[bubbles]))?,
            Some(related) => self.construct_focus_event(WINDOW, &name, Some(&[bubbles, ("composed", Value::Bool(true)),
                ("view", Value::Host(WINDOW)), ("relatedTarget", related.map_or(Value::Null, |node| Value::Host(node_handle(node))))]))?,
        };
        self.begin_trusted_dispatch(fired.target, event).map(Some)
    }

    /// Send a new event of the browser itself to an element.
    pub(super) fn begin_trusted_dispatch(&mut self, target: usize, event: Value) -> Result<usize, String> {
        let Value::Host(event) = event else { unreachable!() };
        match self.begin_synthetic_dispatch(node_handle(target), &[Value::Host(event)]) {
            Ok(dispatch) => {
                let index = self.created_event_index(event).unwrap();
                self.state.created_events[index].trusted = true;
                Ok(dispatch)
            }
            Err(error) => { self.rollback_base_event(event)?; Err(error) }
        }
    }

    pub(super) fn finish_native_focus_change(&mut self, token: usize) { self.state.dom.focus.changes.truncate(token); }

    /// The end of `focus()`: show the element that has the focus.
    pub(super) fn show_native_focus(&mut self, object: u32, options: FocusOptions) -> Result<(), String> {
        let Some(node) = self.focus_node(object).filter(|&node| self.doc.native_focus.get() == Some(node)) else { return Ok(()) };
        if let Some(shown) = options.visible {
            self.doc.user_action.show_focus(shown);
            self.state.layout_changed();
        }
        if options.prevent_scroll || self.state.geometry.is_none() { return Ok(()); }
        self.state.work(1)?;
        // A box that cannot be measured stays where it is.
        let _ = self.scroll_to_focus(node_handle(node));
        Ok(())
    }

    pub(super) fn note_inserted_autofocus(&mut self, nodes: &[usize]) {
        for &node in nodes { self.state.note_autofocus(self.doc, node); }
    }
}

#[cfg(test)]
#[path = "script_focus_method_tests.rs"]
mod tests;
