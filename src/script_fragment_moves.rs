//! Moves of a page to a fragment: those of a script, which waits for them, and
//! those of the user.
//! https://html.spec.whatwg.org/multipage/browsing-the-web.html#navigate-fragid
use super::*;
use crate::html::AncestorReveal;
use crate::javascript::FragmentStep;
use crate::navigation::{IndicatedPart, Location};

/// What the window has to do for a page that moved to a fragment itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FragmentMoved {
    /// Follow the address, the scroll position and the focus of the page.
    Done,
    /// Look for the target again. The page has no layout yet, or the parser
    /// may still find the element.
    Again,
}

#[cfg(test)]
crate::wire::wire!(enum FragmentMoved { Done, Again });

#[derive(Default)]
pub(super) struct FragmentMoves {
    /// A member of `location` began this move. The engine takes it from here.
    begun: Option<usize>,
    moves: Vec<Move>,
    told: Option<FragmentMoved>,
    /// The address whose target the page has shown for the user.
    shown: Option<String>,
}

struct Move {
    old: String,
    new: String,
    target: Option<usize>,
    stage: Stage,
    /// A script made it, so the window has to be told.
    told: bool,
    /// Which part the fragment names, once it is selected.
    part: Option<IndicatedPart>,
}

enum Stage {
    PopState,
    Select,
    /// Elements that hide the target, from the inside to the outside.
    Reveal { steps: std::collections::VecDeque<AncestorReveal>, asked: bool },
    Scroll,
    Focus,
    End,
    /// Only show the target at its place.
    Again,
}

impl FragmentMoves {
    pub(super) fn waits(&self) -> bool { self.told.is_some() }
    pub(super) fn take(&mut self) -> Option<FragmentMoved> { self.told.take() }
}

/// Whether a move to this address stays in the document.
pub(super) fn stays(current: &Location, target: &Location) -> bool {
    target.fragment.is_some() && target.url == current.url && target.path == current.path && target.root == current.root
}

impl Bridge<'_> {
    /// Commit the entry and the address. Everything that can run a script
    /// comes after that, step by step.
    pub(super) fn begin_fragment_move(&mut self, target: Location, replace: bool) -> Result<(), String> {
        // A document that is no longer shown goes nowhere.
        if self.validate_history_active().is_err() { return Ok(()); }
        let moves = &mut self.state.fragments;
        // A script that was ended between the two halves of a move left it here.
        if let Some(left) = moves.begun.take() { moves.moves.truncate(left); }
        moves.moves.try_reserve(1).map_err(|_| "Could not reserve a move to a fragment.")?;
        let old = self.state.location.as_ref().ok_or("Location requires a committed document URL.")?.href.clone();
        self.enter_history_location(target, replace)?;
        let new = self.state.location.as_ref().unwrap().href.clone();
        let moves = &mut self.state.fragments;
        moves.moves.push(Move { old, new, target: None, stage: Stage::PopState, told: true, part: None });
        moves.begun = Some(moves.moves.len() - 1);
        moves.told.get_or_insert(FragmentMoved::Done);
        Ok(())
    }

    pub(super) fn take_begun_fragment_move(&mut self) -> Option<usize> { self.state.fragments.begun.take() }

    pub(super) fn finish_native_fragment_move(&mut self, token: usize) { self.state.fragments.moves.truncate(token); }

    /// Take the steps of a move up to one that the engine has to make.
    pub(super) fn next_native_fragment_step(&mut self, token: usize) -> Result<FragmentStep, String> {
        let step = self.state.fragments.moves.get_mut(token).ok_or("The move to the fragment has ended.")?;
        let mut step = Move { old: std::mem::take(&mut step.old), new: std::mem::take(&mut step.new), stage: std::mem::replace(&mut step.stage, Stage::End), ..*step };
        let result = self.fragment_step(&mut step);
        self.state.fragments.moves[token] = step;
        result
    }

    fn fragment_step(&mut self, step: &mut Move) -> Result<FragmentStep, String> {
        loop {
            self.state.rebuild(self.doc)?;
            match &mut step.stage {
                Stage::PopState => {
                    step.stage = Stage::Select;
                    if self.has_window_event_listeners("popstate")? { return self.begin_native_pop_state(None).map(FragmentStep::Dispatch); }
                }
                Stage::Select => {
                    // The event is a task, which comes after this script.
                    if step.old.split_once('#') != step.new.split_once('#') {
                        self.state.queue_hash_change(std::mem::take(&mut step.old), std::mem::take(&mut step.new))?;
                    }
                    step.stage = self.select_fragment(step)?;
                }
                Stage::Reveal { steps, asked } => {
                    let Some(&reveal) = steps.front() else { step.stage = Stage::Scroll; continue };
                    let node = reveal.node();
                    let hides = self.doc.nodes.connected(node) && match reveal {
                        AncestorReveal::UntilFound(_) => self.doc.is_hidden_until_found(node),
                        AncestorReveal::Details(_) => self.doc.is_closed_details(node),
                    };
                    // A listener has changed the tree. The rest stays as it is.
                    if !hides { step.stage = Stage::Scroll; continue; }
                    if matches!(reveal, AncestorReveal::UntilFound(_)) && !std::mem::replace(asked, true) {
                        let event = self.construct_base_event(WINDOW, &[Value::String("beforematch".into())], Some(&[("bubbles", Value::Bool(true))]))?;
                        return self.begin_trusted_dispatch(node, event).map(FragmentStep::Dispatch);
                    }
                    steps.pop_front();
                    *asked = false;
                    return Ok(match reveal {
                        AncestorReveal::UntilFound(_) => FragmentStep::Show(node_handle(node)),
                        AncestorReveal::Details(_) => FragmentStep::Open(node_handle(node)),
                    });
                }
                Stage::Scroll => {
                    step.stage = Stage::Focus;
                    if self.state.geometry.is_none() && step.told {
                        self.state.fragments.told = Some(FragmentMoved::Again);
                    } else if let Some(node) = step.target {
                        // A box that cannot be measured stays where it is.
                        let _ = self.element_scroll_into_view(node_handle(node), &[]);
                    }
                }
                Stage::Focus => {
                    step.stage = Stage::End;
                    let Some(node) = step.target.filter(|&node| self.doc.active(node) && self.doc.nodes.connected(node)) else { continue };
                    let previous = self.doc.native_focus.get();
                    if previous == Some(node) { continue; }
                    if crate::focusable::holds(self.doc, self.forms, node) && self.state.shows(self.doc, self.forms, node) {
                        return Ok(FragmentStep::Focus(node_handle(node), true));
                    }
                    // Otherwise the document itself has the focus.
                    if let Some(previous) = previous { return Ok(FragmentStep::Focus(node_handle(previous), false)); }
                }
                Stage::Again => {
                    if let Some(node) = step.target.filter(|&node| self.doc.nodes.connected(node)) { let _ = self.element_scroll_into_view(node_handle(node), &[]); }
                    return Ok(FragmentStep::Done);
                }
                Stage::End => {
                    if let Some(node) = step.target.filter(|&node| self.doc.nodes.connected(node)) { self.doc.fragment_focus_start.set(Some(node)); }
                    return Ok(FragmentStep::Done);
                }
            }
        }
    }

    /// Find the element that the address of the document names now, which a
    /// listener can have changed, and make it the target of the document.
    fn select_fragment(&mut self, step: &mut Move) -> Result<Stage, String> {
        let Some(fragment) = self.state.location.as_ref().and_then(|location| location.source.fragment.clone()) else { return Ok(Stage::End) };
        self.state.work(self.doc.nodes.len())?;
        let part = crate::navigation::indicated_part(self.doc, &fragment, || Ok(()))?;
        step.part = Some(part);
        step.target = match part { IndicatedPart::Element(node) => Some(node), IndicatedPart::Top | IndicatedPart::Missing => None };
        if self.doc.fragment_target.get() != step.target {
            self.doc.fragment_target.set(step.target);
            self.state.layout_changed();
        }
        if step.told { self.state.fragments.told = Some(if part == IndicatedPart::Missing && !self.state.document_complete { FragmentMoved::Again } else { FragmentMoved::Done }); }
        match part {
            IndicatedPart::Element(node) => {
                let steps = self.doc.fragment_reveal_steps(node, || Ok(()))?;
                self.state.work(steps.len())?;
                Ok(Stage::Reveal { steps: steps.into(), asked: false })
            }
            IndicatedPart::Top if self.state.geometry.is_some() => {
                if let Some(root) = self.doc.root_element() { let _ = self.scroll_to_beginning(node_handle(root)); }
                Ok(Stage::End)
            }
            IndicatedPart::Top => Ok(Stage::Scroll),
            IndicatedPart::Missing => Ok(Stage::End),
        }
    }
}

impl Page {
    /// Whether this page makes the moves of the user itself. Without scripts
    /// the window does it.
    pub(crate) fn makes_moves(&self, doc: &Document) -> bool {
        self.state.enabled && doc.scripting_enabled && !self.state.retiring && self.state.geometry.is_some() && self.state.history.active.is_some()
    }

    /// The user goes to a fragment of this document with a link or the address
    /// bar. This commits the entry. `finish_user_move` does the rest.
    pub(crate) fn begin_user_move(&mut self, doc: &mut Document, forms: &mut Forms, target: &Location, replace: bool, scroll: i32) -> Result<(), String> {
        self.begin_job();
        self.set_geometry_scroll(scroll);
        let replace = replace || self.same_committed_location(target);
        let told = self.state.fragments.told;
        (Bridge { doc, forms, state: &mut self.state }).begin_fragment_move(target.clone(), replace)?;
        let moves = &mut self.state.fragments;
        moves.told = told;
        if let Some(step) = moves.moves.last_mut() { step.told = false; }
        Ok(())
    }

    /// The page opens at the fragment of its address. After that this only shows
    /// the target at its place, which may have moved while the page was loading.
    pub(crate) fn begin_first_move(&mut self, doc: &Document) -> Result<(), String> {
        self.begin_job();
        let href = self.state.location.as_ref().ok_or("A fragment requires a committed document URL.")?.href.clone();
        let again = self.state.fragments.shown.as_ref() == Some(&href);
        let moves = &mut self.state.fragments;
        if let Some(left) = moves.begun.take() { moves.moves.truncate(left); }
        moves.moves.try_reserve(1).map_err(|_| "Could not reserve a move to a fragment.")?;
        let target = doc.fragment_target.get().filter(|_| again);
        let stage = if target.is_some() { Stage::Again } else { Stage::Select };
        moves.moves.push(Move { old: href.clone(), new: href, target, stage, told: false, part: target.map(IndicatedPart::Element) });
        moves.begun = Some(moves.moves.len() - 1);
        Ok(())
    }

    /// Take the steps of the move that has begun. Nothing else runs meanwhile
    /// except the listeners of the page.
    pub(crate) fn finish_user_move(&mut self, doc: &mut Document, forms: &mut Forms) -> (Outcome, Option<IndicatedPart>) {
        let before = self.state.errors;
        let Some(token) = self.state.fragments.begun.take() else { return Default::default() };
        // The entry has no state.
        self.runtime.clear_history_graph_cache();
        loop {
            let step = (Bridge { doc, forms, state: &mut self.state }).next_native_fragment_step(token);
            let result = match step {
                Ok(FragmentStep::Done) => break,
                Ok(FragmentStep::Dispatch(event)) => { self.run_retained_event(doc, forms, "fragment", event); Ok(()) }
                Ok(FragmentStep::Open(details)) => node_index(details).ok_or_else(|| "The details element is gone.".into())
                    .and_then(|details| self.write_connected_details_open(doc, forms, details, true)),
                Ok(FragmentStep::Show(element)) => self.runtime.show_hidden_element(element, &mut Bridge { doc, forms, state: &mut self.state }),
                Ok(FragmentStep::Focus(element, gain)) => {
                    let previous = doc.native_focus.get();
                    self.focus_transition(doc, forms, previous, node_index(element).filter(|_| gain));
                    self.state.layout_changed();
                    Ok(())
                }
                Err(error) => Err(error),
            };
            if let Err(error) = result { self.state.error("Fragment navigation", &error); break; }
            if self.execution_interrupted() { break; }
            self.microtask_checkpoint(doc, forms);
        }
        let part = self.state.fragments.moves.get(token).and_then(|step| step.part);
        self.state.fragments.shown = self.state.location.as_ref().filter(|_| matches!(part, Some(IndicatedPart::Element(_)))).map(|location| location.href.clone());
        self.state.fragments.moves.truncate(token);
        let outcome = Outcome {
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
            ..Outcome::default()
        };
        (outcome, part)
    }
}

#[cfg(test)]
#[path = "script_fragment_moves_tests.rs"]
mod tests;
