//! Moves of a page to a fragment while the calling script waits.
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
}

struct Move { old: String, new: String, target: Option<usize>, stage: Stage }

enum Stage {
    PopState,
    Select,
    /// Elements that hide the target, from the inside to the outside.
    Reveal { steps: std::collections::VecDeque<AncestorReveal>, asked: bool },
    Scroll,
    Focus,
    End,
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
        moves.moves.push(Move { old, new, target: None, stage: Stage::PopState });
        moves.begun = Some(moves.moves.len() - 1);
        moves.told.get_or_insert(FragmentMoved::Done);
        Ok(())
    }

    pub(super) fn take_begun_fragment_move(&mut self) -> Option<usize> { self.state.fragments.begun.take() }

    pub(super) fn finish_native_fragment_move(&mut self, token: usize) { self.state.fragments.moves.truncate(token); }

    /// Take the steps of a move up to one that the engine has to make.
    pub(super) fn next_native_fragment_step(&mut self, token: usize) -> Result<FragmentStep, String> {
        let step = self.state.fragments.moves.get_mut(token).ok_or("The move to the fragment has ended.")?;
        let mut step = Move { old: std::mem::take(&mut step.old), new: std::mem::take(&mut step.new), target: step.target, stage: std::mem::replace(&mut step.stage, Stage::End) };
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
                    step.stage = self.select_fragment(&mut step.target)?;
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
                    if self.state.geometry.is_none() {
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
                Stage::End => {
                    if let Some(node) = step.target.filter(|&node| self.doc.nodes.connected(node)) { self.doc.fragment_focus_start.set(Some(node)); }
                    return Ok(FragmentStep::Done);
                }
            }
        }
    }

    /// Find the element that the address of the document names now, which a
    /// listener can have changed, and make it the target of the document.
    fn select_fragment(&mut self, target: &mut Option<usize>) -> Result<Stage, String> {
        let Some(fragment) = self.state.location.as_ref().and_then(|location| location.source.fragment.clone()) else { return Ok(Stage::End) };
        self.state.work(self.doc.nodes.len())?;
        let part = crate::navigation::indicated_part(self.doc, &fragment, || Ok(()))?;
        *target = match part { IndicatedPart::Element(node) => Some(node), IndicatedPart::Top | IndicatedPart::Missing => None };
        if self.doc.fragment_target.get() != *target {
            self.doc.fragment_target.set(*target);
            self.state.layout_changed();
        }
        self.doc.fragment_focus_start.set(None);
        self.state.fragments.told = Some(if part == IndicatedPart::Missing && !self.state.document_complete { FragmentMoved::Again } else { FragmentMoved::Done });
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

#[cfg(test)]
#[path = "script_fragment_moves_tests.rs"]
mod tests;
