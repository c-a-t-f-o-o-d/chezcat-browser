//! Synchronize displayed App metadata after already committed same-document history changes.
use super::*;
use super::page_worker::{Command, FragmentFocusRequest, HistoryCommit, HistoryReturn, InitialFragmentCommit, PageKey, Refusal, Ticket};
use super::page_worker_history::Navigation;
use super::session::TabId;
use crate::session_history::{HistoryPresentation, Shared, Stack, Traversal, TraversalTarget, TraversalView};

pub(super) enum HistorySlot {
    Local(Shared),
    Worker(RemoteHistory),
}

pub(super) struct RemoteHistory {
    tab: TabId,
    handover: u64,
    page_key: Option<PageKey>,
    controls: TraversalView,
    action: Option<HistoryAction>,
    selection: Option<(Ticket, bool)>,
    /// The place of the entry that the user chose last.
    chosen: Option<usize>,
    destination: Option<(PageKey, usize, Traversal, bool)>,
    scroll_when_laid_out: Option<(u64, DeferredScroll)>,
    initial_fragment: Option<InitialFragment>,
    fragment_focus: Option<FragmentFocus>,
}

enum DeferredScroll { Offset(i32), Fragment(String, Option<IndicatedPart>) }

struct FragmentFocus {
    page_key: PageKey,
    location: Location,
    entry_revision: u64,
    node: usize,
    stage: FocusStage,
}

enum FocusStage {
    AwaitingScroll,
    Ready { focusable: bool, previous_focus: Option<usize>, dom_generation: Option<u64> },
    Submitted(Ticket),
}

enum InitialFragment {
    Waiting(Location),
    /// `again` when loading went on meanwhile, so that the answer can be for
    /// an older layout.
    Submitted { ticket: Ticket, location: Location, again: bool },
    Selected(String, IndicatedPart),
    /// The page has gone to this fragment itself.
    Shown(String),
    Retired,
}

#[derive(Clone)]
enum HistoryAction { Select(Traversal, bool), Traverse(Traversal, i32), Fragment(TraversalView, Location, bool, i32) }

impl HistorySlot {
    pub(super) fn local(&self) -> Option<&Shared> {
        match self { Self::Local(history) => Some(history), Self::Worker(_) => None }
    }
}

// Direct App tests inspect the standalone stack. Native code must handle the worker owner.
#[cfg(test)]
impl std::ops::Deref for HistorySlot {
    type Target = Shared;
    fn deref(&self) -> &Shared { self.local().expect("test requires an inline history owner") }
}

impl App {
    pub(super) fn inline_traversal_revision(&self, kind: NavigationKind) -> Option<u64> {
        if matches!(kind, NavigationKind::History(..)) && self.history.local().is_some() {
            Some(self.history_controls().revision())
        } else {
            None
        }
    }

    /// The stack goes to a page thread under the number of this handover.
    pub(crate) fn take_history_for_worker(&mut self, tab: TabId, handover: u64) -> Result<Stack, String> {
        let history = self.history.local().ok_or("Session history already belongs to a page worker.")?;
        let state = history.borrow();
        let current = state.current().filter(|entry| entry.document == self.script_epoch)
            .ok_or("The installed document does not own the current session entry.")?;
        let controls = state.traversal_view(current.document, None, None);
        let remote = RemoteHistory { tab, handover, page_key: None, controls, action: None,
            selection: None, chosen: None, destination: None, scroll_when_laid_out: None, initial_fragment: None, fragment_focus: None };
        drop(state);
        let HistorySlot::Local(local) = std::mem::replace(&mut self.history, HistorySlot::Worker(remote)) else {
            unreachable!("local history was checked");
        };
        let mut stack = local.try_into_stack().map_err(|owned| {
            self.history = HistorySlot::Local(owned);
            String::from("An installed realm still owns session history.")
        })?;
        stack.hand_over(handover);
        Ok(stack)
    }

    pub(crate) fn restore_worker_history(&mut self, tab: TabId, stack: Stack) -> Result<(), Stack> {
        if !matches!(&self.history, HistorySlot::Worker(remote)
            if remote.tab == tab && remote.handover == stack.handover()) {
            return Err(stack);
        }
        self.history_index = stack.index();
        self.history = HistorySlot::Local(Shared::from_stack(stack));
        Ok(())
    }

    pub(crate) fn poll_history_return(&mut self, tab: TabId, returned: &HistoryReturn) -> Result<bool, String> {
        if !matches!(&self.history, HistorySlot::Worker(remote) if remote.tab == tab && returned.owns(tab, remote.handover)) {
            return Err("The history return belongs to another tab.".into());
        }
        let Some(stack) = returned.try_take().map_err(|_| "The worker closed without returning its history.")? else {
            return Ok(false);
        };
        self.restore_worker_history(tab, stack).map_err(|_| "The returned stack belongs to a different history.")?;
        Ok(true)
    }

    pub(crate) fn set_history_worker_key(&mut self, page_key: PageKey) -> bool {
        let HistorySlot::Worker(remote) = &mut self.history else { return false; };
        if remote.tab != page_key.tab || page_key.document != self.script_epoch ||
            remote.page_key.is_some_and(|old| old != page_key && old.generation >= page_key.generation) {
            return false;
        }
        if remote.page_key.is_none_or(|old| old.document != page_key.document) {
            Self::retire_initial_fragment(remote, &self.native_page);
            remote.action = None;
            remote.selection = None;
            remote.destination = None;
            remote.scroll_when_laid_out = None;
            remote.initial_fragment = None;
        } else if remote.page_key != Some(page_key) && matches!(remote.initial_fragment, Some(InitialFragment::Submitted { .. })) {
            Self::retire_initial_fragment(remote, &self.native_page);
        }
        if remote.page_key != Some(page_key) { Self::retire_fragment_focus(remote, &self.native_page); }
        remote.page_key = Some(page_key);
        true
    }

    pub(crate) fn observe_worker_history(&mut self, page_key: PageKey, view: HistoryPresentation) -> bool {
        let HistorySlot::Worker(remote) = &mut self.history else { return false; };
        if remote.page_key != Some(page_key) || self.script_epoch != page_key.document
            || view.controls.revision() < remote.controls.revision() { return false; }
        let old = self.location.display();
        if !view.update_location(&mut self.location) { return false; }
        remote.controls = view.controls;
        self.history_index = view.controls.index();
        if self.base_is_document_url { self.base_location = self.location.clone(); }
        if let Some(pending) = self.pending.as_mut().filter(|p| p.committed) { pending.location = self.location.clone(); }
        // The outgoing page can still publish history while its replacement
        // loads. Keep that committed history without overwriting the new URL.
        if self.pending.as_ref().is_none_or(|pending| pending.committed)
            && (self.focus != Focus::Address || self.address.text() == old)
        {
            self.address.set(&view.address);
        }
        self.inspector.invalidate();
        true
    }

    pub(crate) fn observe_history_controls(&mut self, page_key: PageKey, controls: TraversalView) -> bool {
        let HistorySlot::Worker(remote) = &mut self.history else { return false; };
        if remote.page_key != Some(page_key) || self.script_epoch != page_key.document
            || controls.revision() < remote.controls.revision() { return false; }
        remote.controls = controls;
        true
    }

    pub(crate) fn poll_native_history_input(&mut self) -> bool {
        let HistorySlot::Worker(remote) = &self.history else { return false };
        let (Some(page_key), Some(action)) = (remote.page_key, &remote.action) else { return false };
        if self.native_page_key() != Some(page_key) { return false; }
        let restore_stop = match action {
            HistoryAction::Select(_, stopped) => Some(*stopped),
            _ => None,
        };
        let traversing = matches!(action, HistoryAction::Traverse(..));
        let command = match action {
            HistoryAction::Select(selection, _) => Command::SelectHistory(page_key, *selection),
            HistoryAction::Traverse(selection, scroll) => Command::TraverseSameDocument(page_key, *selection, *scroll),
            HistoryAction::Fragment(observed, location, replace, scroll) =>
                Command::Fragment(page_key, *observed, location.clone(), *replace, *scroll),
        };
        let accepted = match self.try_native_page_command(command) {
            Ok(ticket) => Some(ticket),
            Err((Refusal::Busy, _)) => return false,
            Err((Refusal::Stopped, _)) => return self.resume_for_native_input().is_some(),
            Err((reason, _)) => {
                self.error(format!("Cannot send the history action: {reason:?}"));
                None
            }
        };
        if let HistorySlot::Worker(remote) = &mut self.history {
            remote.action = None;
            if let Some(stopped) = restore_stop {
                remote.selection = accepted.map(|ticket| (ticket, stopped));
            }
        }
        if traversing && accepted.is_some() {
            // The worker validates the observed pending token. Enqueue the
            // traversal before cancelling that token, and retire the older
            // provisional load now so the reply cannot cancel a newer one.
            self.cancel_provisional_navigation();
        }
        true
    }

    pub(super) fn retire_queued_fragment(&mut self) {
        // A full page queue can leave an unsent fragment in the UI. Retrying
        // that old input after Stop would resume the cancelled document.
        if let HistorySlot::Worker(remote) = &mut self.history {
            if matches!(remote.action, Some(HistoryAction::Fragment(..))) {
                remote.action = None;
            }
        }
    }

    pub(super) fn retire_history_selection(&mut self) {
        if let HistorySlot::Worker(remote) = &mut self.history {
            remote.selection = None;
            if matches!(remote.action, Some(HistoryAction::Select(..) | HistoryAction::Traverse(..))) {
                remote.action = None;
            }
        }
    }

    pub(super) fn native_history_selection_pending(&self) -> bool {
        let HistorySlot::Worker(remote) = &self.history else { return false };
        let Some(owner) = remote.page_key else { return false };
        owner.document == self.script_epoch && self.native_page_key() == Some(owner)
            && (matches!(remote.action, Some(HistoryAction::Select(..)))
                || remote.selection.is_some_and(|(ticket, _)| ticket.page_key == owner))
    }

    /// Whether the way to another entry waits for the page. Its place, if so.
    pub(super) fn history_choice_waits_for_page(&self) -> Option<usize> {
        let HistorySlot::Worker(remote) = &self.history else { return None };
        remote.chosen.filter(|_| self.native_history_selection_pending() || matches!(remote.action, Some(HistoryAction::Traverse(..))))
    }

    /// Goes to the entry that the user chose while the page did not answer.
    pub(super) fn go_to_entry(&mut self, place: usize) {
        self.history_move(place as isize - self.history_controls().index() as isize);
    }

    pub(super) fn history_selection_restores_stop(&self) -> bool {
        matches!(&self.history, HistorySlot::Worker(remote) if
            remote.page_key.is_some_and(|page_key| page_key.document == self.script_epoch)
                && (remote.selection.is_some_and(|(ticket, stopped)| stopped && Some(ticket.page_key) == remote.page_key)
                    || matches!(remote.action, Some(HistoryAction::Select(_, true)))))
    }

    pub(super) fn route_worker_history_selection(&mut self, selection: Traversal) -> bool {
        let restore_stop = self.navigation_restores_stop();
        let HistorySlot::Worker(remote) = &mut self.history else { return false; };
        if let Some(page_key) = remote.page_key {
            if let Some(chosen) = selection.resolve(remote.controls).filter(|_| page_key.document == self.script_epoch) {
                if remote.action.is_none() {
                    remote.selection = None;
                    remote.chosen = Some(chosen);
                    remote.action = Some(HistoryAction::Select(selection, restore_stop));
                    self.cancel_beforeunload();
                    self.resubmission = None;
                    // Back and Forward must reach the worker's authoritative
                    // target selection before deciding whether to leave.
                    if !self.native_navigation_pending() { self.preempt_native_navigation(); }
                }
                else { self.status = "A browser history action is pending.".into(); }
            }
        }
        self.poll_native_history_input();
        true
    }

    pub(crate) fn native_history_navigation(&self, kind: NavigationKind) -> Option<Navigation> {
        let HistorySlot::Worker(remote) = &self.history else { return None };
        Some(match kind {
            NavigationKind::New | NavigationKind::ScriptNew => Navigation::New,
            NavigationKind::ScriptReplace(_) => Navigation::Replace,
            NavigationKind::Reload { .. } => Navigation::Reload,
            NavigationKind::History(index, _) => {
                let (page_key, selected, selection, _) = remote.destination?;
                if remote.page_key != Some(page_key) || page_key.document != self.script_epoch || selected != index { return None; }
                Navigation::Traverse(selection)
            }
        })
    }

    pub(super) fn history_traversal_restores_stop(&self, kind: NavigationKind) -> bool {
        matches!((&self.history, kind),
            (HistorySlot::Worker(remote), NavigationKind::History(index, _))
            if remote.destination.is_some_and(|(page_key, selected, _, restore_stop)|
                restore_stop && selected == index && remote.page_key == Some(page_key) && page_key.document == self.script_epoch))
    }

    pub(super) fn route_native_fragment(&mut self, location: &Location, replace: bool) -> bool {
        let HistorySlot::Worker(remote) = &mut self.history else { return false };
        if remote.action.is_some() { self.status = "A browser history action is pending.".into(); return true; }
        Self::retire_initial_fragment(remote, &self.native_page);
        Self::retire_fragment_focus(remote, &self.native_page);
        remote.scroll_when_laid_out = None;
        remote.action = Some(HistoryAction::Fragment(remote.controls, location.clone(), replace, self.scroll));
        self.poll_native_history_input();
        true
    }

    fn accept_history_commit(&mut self, page_key: PageKey, commit: HistoryCommit) -> Option<(TraversalTarget, Result<Option<IndicatedPart>, String>)> {
        let HistorySlot::Worker(remote) = &self.history else { return None };
        let HistoryCommit { target, controls, updated, fragment_target, .. } = commit;
        if remote.page_key != Some(page_key) || self.script_epoch != page_key.document
            || !target.is_same_document(page_key.document, &self.location)
        {
            return None;
        }
        if let Some(updated) = updated {
            self.observe_worker_history(page_key, updated);
        }
        if self.observe_history_controls(page_key, controls) {
            self.location = target.location.clone();
            self.history_index = controls.index();
            if self.base_is_document_url { self.base_location = self.location.clone(); }
        }
        // The committed scroll and chrome updates still apply when an author
        // handler has already published a newer entry in this document.
        Some((target, fragment_target))
    }

    pub(crate) fn accept_native_fragment(&mut self, page_key: PageKey, commit: HistoryCommit) {
        let entry_revision = commit.controls.active_entry_revision();
        let moved = commit.moved;
        if let Some((target, part)) = self.accept_history_commit(page_key, commit) {
            if moved {
                self.show_moved_page(false, true);
                // A listener can have given the entry another address.
                if let (Some(fragment), Ok(Some(part))) = (self.location.fragment.clone(), part) { self.follow_page_to(fragment, part); }
                self.request_native_presentation();
                return;
            }
            if let (Some(fragment), Ok(Some(selected))) = (&target.location.fragment, &part) {
                if let Some(pending) = self.pending.as_mut().filter(|pending| pending.committed
                    && pending.location == target.location && matches!(pending.scroll_target, Some(LoadingScroll::Fragment)))
                {
                    pending.scroll_target = Some(LoadingScroll::NamedFragment(fragment.clone(), Some(*selected)));
                }
            }
            if let Ok(Some(IndicatedPart::Element(node))) = &part {
                self.arm_native_fragment_focus(page_key, &target.location, entry_revision, *node);
            }
            if !self.another_document_loads() {
                self.show_fragment(target.location.fragment, false, part);
            } else if let (Some(fragment), Ok(part)) = (target.location.fragment, part) {
                self.apply_loading_scroll(Some(LoadingScroll::NamedFragment(fragment, part)));
            }
        }
    }

    pub(super) fn defer_native_scroll(&mut self, target: &LoadingScroll) -> bool {
        if self.view != View::Page { return false; }
        let has_frame = matches!(target, LoadingScroll::Offset(_)) && self.native_page_frame().is_some();
        let stopped = self.native_page_stopped();
        let HistorySlot::Worker(remote) = &mut self.history else { return false };
        let target = match target {
            LoadingScroll::Fragment if stopped => {
                Self::retire_initial_fragment(remote, &self.native_page);
                return true;
            }
            LoadingScroll::Fragment => match &mut remote.initial_fragment {
                Some(InitialFragment::Submitted { location, again, .. }) if self.location == *location => {
                    *again = true;
                    return true;
                }
                None | Some(InitialFragment::Selected(_, IndicatedPart::Missing)) => {
                    remote.initial_fragment = Some(InitialFragment::Waiting(self.location.clone()));
                    return true;
                }
                // Its place may be another one now. The page knows it.
                Some(InitialFragment::Shown(name)) if self.location.fragment.as_ref() == Some(name) => {
                    remote.initial_fragment = Some(InitialFragment::Waiting(self.location.clone()));
                    return true;
                }
                Some(InitialFragment::Selected(name, part)) if self.location.fragment.as_ref() == Some(name) => {
                    DeferredScroll::Fragment(name.clone(), Some(*part))
                }
                _ => return true,
            },
            LoadingScroll::NamedFragment(name, part) => DeferredScroll::Fragment(name.clone(), *part),
            LoadingScroll::Offset(offset) => {
                Self::retire_initial_fragment(remote, &self.native_page);
                Self::retire_fragment_focus(remote, &self.native_page);
                if has_frame {
                    remote.scroll_when_laid_out = None;
                    return false;
                }
                DeferredScroll::Offset(*offset)
            }
        };
        let fragment = matches!(&target, DeferredScroll::Fragment(..));
        remote.scroll_when_laid_out = Some((self.script_epoch, target));
        if fragment && !self.request_native_presentation() { self.discard_deferred_native_scroll(); }
        true
    }

    /// A script moved the page to a fragment. The address, the scroll position
    /// and the focus arrive as those of other scripts do.
    pub(super) fn follow_fragment_move(&mut self, moved: crate::scripting::FragmentMoved) {
        self.apply_history_replacement();
        // The window may still be on its way to an earlier target.
        self.user_changed_loading_position();
        if moved == crate::scripting::FragmentMoved::Done { return; }
        if let HistorySlot::Worker(remote) = &mut self.history { remote.initial_fragment = None; }
        if self.document_readiness().is_some_and(|ready| ready != Some("complete")) {
            self.opening_scroll = Some((LoadingScroll::Fragment, Some("loading")));
        }
        self.apply_loading_scroll(Some(LoadingScroll::Fragment));
    }

    pub(super) fn initial_fragment_pending(&self) -> bool {
        self.view == View::Page && matches!(&self.history, HistorySlot::Worker(RemoteHistory {
            initial_fragment: Some(InitialFragment::Waiting(_) | InitialFragment::Submitted { .. }), ..
        }))
    }

    pub(super) fn pump_native_initial_fragment(&mut self, page_key: PageKey) -> bool {
        if self.view != View::Page { return false; }
        let HistorySlot::Worker(remote) = &self.history else { return false; };
        let Some(InitialFragment::Waiting(location)) = &remote.initial_fragment else { return false };
        if remote.page_key != Some(page_key) { return false; }
        if self.location != *location {
            if let HistorySlot::Worker(remote) = &mut self.history { Self::retire_initial_fragment(remote, &self.native_page); }
            return true;
        }
        let location = location.clone();
        if location.fragment.is_none() { return false; }
        let Ok(ticket) = self.try_native_page_command(Command::InitialFragment(page_key, location.clone())) else {
            return false;
        };
        if let HistorySlot::Worker(remote) = &mut self.history {
            remote.initial_fragment = Some(InitialFragment::Submitted { ticket, location, again: false });
        }
        true
    }

    pub(super) fn complete_native_initial_fragment(&mut self, ticket: Ticket, result: Option<InitialFragmentCommit>) {
        let HistorySlot::Worker(remote) = &mut self.history else { return };
        if remote.page_key != Some(ticket.page_key) || ticket.page_key.document != self.script_epoch
            || !matches!(&remote.initial_fragment, Some(InitialFragment::Submitted { ticket: sent, .. }) if *sent == ticket)
        {
            return;
        }
        let Some(InitialFragment::Submitted { location, again, .. }) = remote.initial_fragment.replace(InitialFragment::Retired) else {
            return;
        };
        let Some(InitialFragmentCommit { target, history, selection_entry_revision, moved }) = result else { return; };
        let Some(name) = location.fragment.clone() else { return; };
        if !self.observe_worker_history(ticket.page_key, history) { return; }
        match target {
            Ok(part) if moved => {
                self.follow_page_to(name, part);
                self.request_native_presentation();
            }
            Ok(part) => {
                if let HistorySlot::Worker(remote) = &mut self.history {
                    remote.initial_fragment = Some(InitialFragment::Selected(name.clone(), part));
                }
                if self.view == View::Page {
                    if let IndicatedPart::Element(node) = part {
                        self.arm_native_fragment_focus(ticket.page_key, &location, selection_entry_revision, node);
                    }
                    self.apply_loading_scroll(Some(LoadingScroll::NamedFragment(name, Some(part))));
                }
            }
            Err(error) => self.error(error),
        }
        // Someone asked for the place while this answer was on its way.
        if let HistorySlot::Worker(remote) = &mut self.history {
            if again && matches!(&remote.initial_fragment, Some(InitialFragment::Shown(_) | InitialFragment::Selected(_, IndicatedPart::Missing))) {
                remote.initial_fragment = Some(InitialFragment::Waiting(location));
            }
        }
    }

    /// Whether another document loads. The address, the status and the menus
    /// belong to it then, and a late answer of the page before it leaves them
    /// alone.
    fn another_document_loads(&self) -> bool { self.pending.as_ref().is_some_and(|pending| !pending.committed) }

    /// The page went to a fragment for the user. Ask it again when loading can
    /// have changed the place or brought the target.
    fn follow_page_to(&mut self, name: String, part: IndicatedPart) {
        if part == IndicatedPart::Missing && self.view == View::Page { self.status = format!("No anchor named {name}"); }
        if let HistorySlot::Worker(remote) = &mut self.history {
            remote.initial_fragment = Some(if part == IndicatedPart::Missing { InitialFragment::Selected(name, part) } else { InitialFragment::Shown(name) });
        }
    }

    /// Where the window owns the page, the page makes the moves of the user
    /// too: to the fragment of a link, or to the one it opens with.
    pub(super) fn page_moves(&mut self, link: Option<(&Location, bool)>) -> bool {
        self.update_script_geometry();
        let scroll = self.scroll;
        let Some(page) = self.scripting.as_mut().filter(|page| page.makes_moves(&self.document)) else { return false };
        let begun = match link {
            Some((target, replace)) => page.begin_user_move(&mut self.document, &mut self.forms, target, replace, scroll),
            None => page.begin_first_move(&self.document),
        };
        if let Err(error) = begun { self.error(error); return true; }
        let (outcome, part) = self.scripting.as_mut().unwrap().finish_user_move(&mut self.document, &mut self.forms);
        self.apply_history_replacement();
        if link.is_some() { self.show_moved_page(outcome.layout_changed, false); } else if outcome.layout_changed { self.reflow(); }
        self.apply_script_scroll();
        self.follow_page_focus();
        if let (Some(IndicatedPart::Missing), Some(name)) = (part, &self.location.fragment) { self.status = format!("No anchor named {name}"); }
        true
    }

    fn arm_native_fragment_focus(&mut self, page_key: PageKey, location: &Location, entry_revision: u64, node: usize) {
        if self.location != *location { return; }
        let HistorySlot::Worker(remote) = &mut self.history else { return; };
        if remote.page_key != Some(page_key) || remote.controls.active_entry_revision() != entry_revision { return; }
        Self::retire_fragment_focus(remote, &self.native_page);
        remote.fragment_focus = Some(FragmentFocus {
            page_key, location: location.clone(), entry_revision, node,
            stage: FocusStage::AwaitingScroll,
        });
    }

    fn retire_fragment_focus(remote: &mut RemoteHistory, page: &super::native_page::NativePage) {
        if let Some(FragmentFocus { stage: FocusStage::Submitted(ticket), .. }) = remote.fragment_focus.take() {
            page.withdraw(ticket);
        }
    }

    pub(super) fn native_fragment_focus_pending(&self) -> bool {
        matches!(&self.history, HistorySlot::Worker(remote) if remote.fragment_focus.is_some())
    }

    pub(super) fn pump_native_fragment_focus(&mut self, page_key: PageKey) -> bool {
        let HistorySlot::Worker(remote) = &mut self.history else { return false; };
        let Some(focus) = &remote.fragment_focus else { return false; };
        if self.view != View::Page || self.location != focus.location || focus.page_key != page_key
            || remote.controls.active_entry_revision() != focus.entry_revision
        {
            Self::retire_fragment_focus(remote, &self.native_page);
            return true;
        }
        let FocusStage::Ready { focusable, previous_focus, dom_generation } = focus.stage else { return false; };
        let request = FragmentFocusRequest {
            location: focus.location.clone(), entry_revision: focus.entry_revision,
            node: focus.node,
            focusable, previous_focus, dom_generation,
        };
        let result = self.try_native_page_command(Command::FocusFragment(page_key, request));
        let HistorySlot::Worker(remote) = &mut self.history else { return false; };
        match result {
            Ok(ticket) => {
                if let Some(focus) = &mut remote.fragment_focus { focus.stage = FocusStage::Submitted(ticket); }
                true
            }
            Err((Refusal::Busy, _)) => false,
            Err(_) => { Self::retire_fragment_focus(remote, &self.native_page); true }
        }
    }

    pub(super) fn complete_native_fragment_focus(&mut self, ticket: Ticket) -> bool {
        let HistorySlot::Worker(remote) = &mut self.history else { return false; };
        if remote.fragment_focus.as_ref().is_some_and(|focus| {
            matches!(focus.stage, FocusStage::Submitted(expected) if expected == ticket)
        }) {
            Self::retire_fragment_focus(remote, &self.native_page);
            return true;
        }
        false
    }

    pub(super) fn native_scroll_fragment(&self) -> Option<(&str, Option<IndicatedPart>)> {
        let HistorySlot::Worker(remote) = &self.history else { return None; };
        let (document, DeferredScroll::Fragment(fragment, part)) = remote.scroll_when_laid_out.as_ref()? else { return None; };
        (self.view == View::Page && *document == self.script_epoch).then_some((fragment.as_str(), *part))
    }

    pub(super) fn discard_deferred_native_scroll(&mut self) {
        if let HistorySlot::Worker(remote) = &mut self.history {
            remote.scroll_when_laid_out = None;
            Self::retire_initial_fragment(remote, &self.native_page);
            Self::retire_fragment_focus(remote, &self.native_page);
        }
    }

    fn retire_initial_fragment(remote: &mut RemoteHistory, page: &super::native_page::NativePage) {
        if let Some(InitialFragment::Submitted { ticket, .. }) = remote.initial_fragment.replace(InitialFragment::Retired) {
            page.withdraw(ticket);
        }
    }

    pub(super) fn accept_native_frame_scroll(&mut self) -> bool {
        if self.view != View::Page || self.native_page_stopped() { return false; }
        let Some(frame) = self.native_page_frame().filter(|frame| !frame.held) else { return false };
        let rendered_scroll = frame.scroll;
        let rendered_scroll_x = frame.scroll_x;
        let dom_generation = frame.dom_generation;
        let previous_focus = frame.native_focus;
        let focusable = frame.fragment_scroll.as_ref().and_then(|(_, part, _)| match part {
            Some(IndicatedPart::Element(node)) => Some((*node, frame.shown.control(*node).is_some())),
            _ => None,
        });
        let targeted = frame.fragment_scroll.as_ref().and_then(|(fragment, part, result)|
            (self.native_scroll_fragment() == Some((fragment.as_str(), *part))).then_some(*result));
        let HistorySlot::Worker(remote) = &mut self.history else { return false };
        self.scroll = rendered_scroll;
        self.scroll_x = rendered_scroll_x;
        let Some((document, target)) = remote.scroll_when_laid_out.as_ref() else { return false; };
        if *document != self.script_epoch {
            remote.scroll_when_laid_out = None;
            return false;
        }
        match target {
            DeferredScroll::Offset(offset) => {
                let offset = *offset;
                remote.scroll_when_laid_out = None;
                self.set_scroll(offset);
            }
            DeferredScroll::Fragment(fragment, _) => {
                let Some(result) = targeted else { return false };
                let fragment = fragment.clone();
                remote.scroll_when_laid_out = None;
                if let Some((node, focusable)) = focusable {
                    if let Some(focus) = &mut remote.fragment_focus {
                        if focus.node == node && matches!(focus.stage, FocusStage::AwaitingScroll) {
                            focus.stage = FocusStage::Ready { focusable, previous_focus, dom_generation };
                        }
                    }
                }
                if result != layout::FragmentScroll::Missing || !self.another_document_loads() { self.apply_fragment_scroll(&fragment, result); }
                if self.scroll != rendered_scroll { return true; }
                self.request_native_presentation();
            }
        }
        false
    }

    pub(super) fn complete_native_history_selection(&mut self, ticket: Ticket, target: Option<TraversalTarget>) {
        let HistorySlot::Worker(remote) = &mut self.history else { return; };
        let Some((expected, restore_stop)) = remote.selection else { return; };
        if expected != ticket { return; }
        remote.selection = None;
        if let Some(target) = target {
            self.apply_native_history_selection(ticket.page_key, target, restore_stop);
        } else if restore_stop && self.native_page_key() == Some(ticket.page_key) {
            self.stop_native_page();
        }
    }

    pub(crate) fn apply_native_history_target(&mut self, page_key: PageKey, target: TraversalTarget) {
        self.apply_native_history_selection(page_key, target, false);
    }

    fn apply_native_history_selection(&mut self, page_key: PageKey, target: TraversalTarget, restore_stop: bool) {
        let HistorySlot::Worker(remote) = &mut self.history else { return };
        if remote.page_key != Some(page_key) || self.script_epoch != page_key.document
            || target.selection.resolve(remote.controls) != Some(target.index) { return; }
        if target.is_same_document(page_key.document, &self.location) {
            remote.action = Some(HistoryAction::Traverse(target.selection, self.scroll));
            self.poll_native_history_input();
        } else {
            remote.destination = Some((page_key, target.index, target.selection, restore_stop));
            self.invalidate_platform_requests();
            self.open_history_destination(target.index, target.location, target.request, target.restored_scroll);
        }
    }

    pub(crate) fn accept_native_history_traversal(&mut self, page_key: PageKey, commit: HistoryCommit) {
        let Some((target, _)) = self.accept_history_commit(page_key, commit) else { return };
        // A Home/address request can start between traversal and delivery.
        // Apply the outgoing document's history, leaving the newer check,
        // provisional loader and browser controls alone.
        let replacing = self.beforeunload.is_some() || self.another_document_loads();
        if let Some(pending) = self.pending.as_mut().filter(|p| p.committed) {
            pending.location = self.location.clone();
            pending.scroll_target = target.restored_scroll.map(LoadingScroll::Offset);
        }
        if !replacing {
            self.invalidate_platform_requests();
            self.address.set(&self.location.display());
            self.view = View::Page;
            self.alternate = None;
            self.selection = None;
            self.focus = Focus::Page;
            self.status.clear();
            self.failed = false;
        }
        self.discard_deferred_native_scroll();
        self.apply_loading_scroll(target.restored_scroll.map(LoadingScroll::Offset));
    }

    pub(crate) fn history_controls(&self) -> crate::session_history::TraversalView {
        let pending = self.pending.as_ref().filter(|request| !request.committed);
        let pending_index = pending.and_then(|request| match request.kind {
            NavigationKind::History(index, _) => Some(index),
            _ => None,
        });
        let local = match &self.history {
            HistorySlot::Worker(remote) => return remote.controls,
            HistorySlot::Local(history) => history,
        };
        local.borrow().traversal_view(
            self.script_epoch,
            pending.map(|request| request.id),
            pending_index,
        )
    }

    /// Follows the base elements of the page. Returns whether links lead
    /// elsewhere than before.
    pub(super) fn observe_document_base(&mut self, base: Option<(Location, bool)>) -> bool {
        let Some((address, own)) = base else { return false };
        self.base_is_document_url = own;
        let address = if own { self.location.clone() } else { address };
        if self.base_location == address { return false; }
        self.base_location = address;
        true
    }

    pub(super) fn apply_history_replacement(&mut self) -> bool {
        let Some(page) = &mut self.scripting else {
            return false;
        };
        let Some(local) = self.history.local() else { return false; };
        let history = local.borrow();
        let Some(entry) = history
            .current()
            .filter(|entry| entry.document == self.script_epoch)
        else {
            return false;
        };
        if !page.take_history_change() {
            return false;
        }
        let location = entry.location.clone();
        let index = history.index();
        drop(history);
        let old = self.location.display();
        self.location = location;
        self.history_index = index;
        if self.base_is_document_url {
            self.base_location = self.location.clone();
        }
        if let Some(pending) = self.pending.as_mut().filter(|pending| pending.committed) {
            pending.location = self.location.clone();
        }
        if self.focus != Focus::Address || self.address.text() == old {
            self.address.set(&self.location.display());
        }
        self.inspector.invalidate();
        true
    }
}

#[cfg(test)]
mod native_history_tests {
    use super::*;
    use std::sync::Arc;
    use crate::app::session::{Limits, Session};
    use crate::http::Request;
    use crate::session_history::{Data, Entry, BYTE_ALLOWANCE};
    use std::sync::mpsc::{channel, Receiver};
    use std::time::{Duration, Instant};

    fn tabs() -> (TabId, TabId) {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, e)| e).unwrap();
        let window = session.window_ids().next().unwrap();
        (session.active(window).unwrap().unwrap(), session.new_tab(window).unwrap())
    }

    fn settle(app: &mut App, wake: &Receiver<()>, ready: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            let progressed = app.poll_native_page();
            if ready(app) && !app.native_page_busy() && app.native_page_frame().is_some() { return; }
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "navigation did not settle: {:?}, {}", app.document.title, app.status);
            if !progressed {
                wake.recv_timeout(remaining).unwrap_or_else(|e| panic!("no page wake: {e}; {:?}, {}", app.document.title, app.status));
            }
        }
    }

    #[test]
    fn native_history_transfer_guards_stack_identity_stale_destination_and_post_confirmation() {
        let (tab, other) = tabs();
        let mut app = App::new();
        let saved = navigation::address("https://history.test/saved", &Location::home()).unwrap();
        let current = navigation::address("https://history.test/now", &Location::home()).unwrap();
        let post = Request::FormPost { encoding: crate::http::FormPostEncoding::UrlEncoded, body: b"form=retained".to_vec(), origin: saved.url.clone() };
        let mut stack = Stack::new(BYTE_ALLOWANCE);
        stack.update(Entry { scroll_restoration: Default::default(), location: saved.clone(), request: post.clone(), document: 2, scroll: 9, data: Data::Null }, false).unwrap();
        stack.update(Entry { scroll_restoration: Default::default(), location: current.clone(), request: Request::Get, document: 3, scroll: 18, data: Data::Null }, false).unwrap();
        app.history = HistorySlot::Local(Shared::from_stack(stack));
        app.location = current.clone();
        app.script_epoch = 3;
        let alias = app.history.local().unwrap().clone();
        assert!(app.take_history_for_worker(tab, 6).is_err());
        assert!(app.history.local().is_some());
        drop(alias);
        let stack = app.take_history_for_worker(tab, 7).unwrap();
        let controls = stack.presentation(3).unwrap().controls;
        let back = controls.select(-1).unwrap();
        let target = || stack.traversal_target(back, controls).unwrap().unwrap();
        let page_key = PageKey { tab, document: 3, generation: 5 };
        assert!(app.set_history_worker_key(page_key));
        app.apply_native_history_target(PageKey { tab: other, ..page_key }, target());
        assert!(app.take_resubmission_prompt().is_none());
        app.apply_native_history_target(page_key, target());
        let (token, destination) = app.take_resubmission_prompt().unwrap();
        assert_eq!(destination, saved.display());
        assert!(app.pending.is_none());
        assert_eq!(app.location, current);
        app.confirm_resubmission(token, false);
        assert!(app.pending.is_none());
        assert!(app.restore_worker_history(tab, Stack::new(BYTE_ALLOWANCE)).is_err());
        let mut stack = app.restore_worker_history(other, stack).unwrap_err();
        // The same tab can have handed over a history before this one.
        stack.hand_over(6);
        let mut stack = app.restore_worker_history(tab, stack).unwrap_err();
        stack.hand_over(7);
        assert!(app.restore_worker_history(tab, stack).is_ok());
        let restored = app.history.local().unwrap().borrow();
        assert_eq!((restored.len(), restored.index()), (2, 1));
        assert_eq!(restored.entry(0).unwrap().request, post);
    }

    #[test]
    fn native_script_history_resolves_fifo_after_microtasks_and_preserves_post_guard() {
        let (tab, _) = tabs();
        let mut app = App::new();
        let (send, wake) = channel();
        app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
        app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
        let previous = navigation::address("https://history.test/prior", &Location::home()).unwrap();
        let location = navigation::address("https://history.test/page", &Location::home()).unwrap();
        let post = Request::FormPost { encoding: crate::http::FormPostEncoding::UrlEncoded, body: b"history=retained".to_vec(), origin: previous.url.clone() };
        app.history.local().unwrap().borrow_mut().update(Entry {
            scroll_restoration: Default::default(),
            location: previous.clone(), request: post, document: 1, scroll: 0, data: Data::Null,
        }, false).unwrap();
        app.script_epoch = 1;
        let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
        loaded.location = location.clone();
        loaded.base = location.clone();
        loaded.base_is_document_url = true;
        loaded.request = Request::FormPost { encoding: crate::http::FormPostEncoding::UrlEncoded, body: b"history=current".to_vec(), origin: location.url.clone() };
        let raw = "<title>History</title>";
        loaded.document = html::parse_loaded_document_with_scripting(raw, true, &|| Ok(())).unwrap();
        loaded.raw = raw.into();
        loaded.scripts = vec![loader::Script { node: 0, label: "ordered history".into(), source: r#"
            var trace='';
            history.pushState(1,'','#one');history.pushState(2,'','#two');
            window.onpopstate=function(e){
                trace+=':'+e.state+location.hash;
                Promise.resolve().then(function(){trace+='!';document.title=trace;});
            };
            history.go(99);history.back();history.back();history.forward();
            Promise.resolve().then(function(){trace='initial';});
        "#.into() }];
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        settle(&mut app, &wake, |app| app.document.title == "initial:1#one!:null!:1#one!");
        assert_eq!(app.location.fragment.as_deref(), Some("one"));
        assert_eq!(app.history_index, 3);
        assert!(app.pending.is_none());
        let page_key = app.native_page_key().unwrap();
        app.try_native_page_command(Command::Inspector(page_key, page_worker::InspectorCommand::Evaluate(
            "history.go(-2);history.forward();".into(),
        ))).map_err(|(reason, _)| reason).unwrap();
        let (token, destination) = history_resubmission(&mut app, &wake);
        assert_eq!(destination, previous.display());
        assert!(app.pending.is_none());
        assert_eq!(app.native_page_key(), Some(page_key));
        assert_eq!(app.location.fragment.as_deref(), Some("one"));
        app.confirm_resubmission(token, false);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("two"));
        assert_eq!(app.history_index, 4);
        assert_eq!(app.document.title, "initial:1#one!:null!:1#one!:2#two!");

        app.try_native_page_command(Command::Inspector(page_key, page_worker::InspectorCommand::Evaluate(
            "history.go();".into(),
        ))).map_err(|(reason, _)| reason).unwrap();
        let (token, destination) = history_resubmission(&mut app, &wake);
        assert_eq!(destination, format!("{}#two", location.display()));
        assert!(app.pending.is_none());
        assert_eq!(app.native_page_key(), Some(page_key));
        app.confirm_resubmission(token, false);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("two"));
        assert_eq!(app.history_index, 4);
    }

    fn history_resubmission(app: &mut App, wake: &Receiver<()>) -> (u64, String) {
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            let changed = app.poll_native_page();
            if let Some(prompt) = app.take_resubmission_prompt() { return prompt; }
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "Missing History.go POST confirmation: {}", app.status);
            if !changed { wake.recv_timeout(remaining).unwrap(); }
        }
    }

    #[test]
    fn native_history_scroll_restoration_uses_destination_mode_after_popstate() {
        let (tab, _) = tabs();
        let mut app = App::new();
        let (send, wake) = channel();
        app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
        app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
        let location = navigation::address("https://history.test/scroll", &Location::home()).unwrap();
        let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
        loaded.location = location.clone();
        loaded.base = location.clone();
        loaded.base_is_document_url = true;
        let raw = "<title>Scroll History</title><div style='height:2000px'>Long page</div>";
        loaded.document = html::parse_loaded_document_with_scripting(raw, true, &|| Ok(())).unwrap();
        loaded.raw = raw.into();
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        settle(&mut app, &wake, |app| app.document.title == "Scroll History");
        let page_key = app.native_page_key().unwrap();
        let inspect = |app: &mut App, source: &str| {
            let command = page_worker::InspectorCommand::Evaluate(source.into());
            app.try_native_page_command(Command::Inspector(page_key, command)).map_err(|(reason, _)| reason).unwrap();
        };
        app.set_scroll(120);
        settle(&mut app, &wake, |app| app.native_page_frame().is_some_and(|frame| frame.scroll == 120));
        inspect(&mut app, "history.pushState(1,'','#second');history.scrollRestoration='manual';");
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("second"));
        app.set_scroll(310);
        settle(&mut app, &wake, |app| app.native_page_frame().is_some_and(|frame| frame.scroll == 310));
        inspect(&mut app, "history.back();");
        settle(&mut app, &wake, |app| app.location.fragment.is_none() && app.scroll == 120);

        app.set_scroll(240);
        settle(&mut app, &wake, |app| app.native_page_frame().is_some_and(|frame| frame.scroll == 240));
        inspect(&mut app, "history.forward();");
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("second"));
        assert_eq!(app.scroll, 240);
        inspect(&mut app, r#"
            window.onpopstate=function(e){
                history.scrollRestoration='manual';
                history.replaceState('rewritten','','#updated');
                document.title=(e.isTrusted && e.state===null) ? 'Manual during event' : 'Wrong event';
            };
            history.back();
        "#);
        settle(&mut app, &wake, |app| app.document.title == "Manual during event");
        assert_eq!(app.scroll, 240);
        assert_eq!(app.location.fragment.as_deref(), Some("updated"));
        assert_eq!(app.native_page_key(), Some(page_key));

        inspect(&mut app, "window.onpopstate=null;history.scrollRestoration='auto';history.forward();");
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("second"));
        app.set_scroll(360);
        settle(&mut app, &wake, |app| app.native_page_frame().is_some_and(|frame| frame.scroll == 360));
        inspect(&mut app, r#"
            window.onpopstate=function(){
                history.pushState(null,'','#branch');
                history.scrollRestoration='manual';
            };
            history.back();
        "#);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("branch"));
        assert_eq!(app.scroll, 240, "the pushed entry controlled the traversal's restoration");
    }

    #[test]
    fn native_history_stop_back_forward_and_fragment_use_the_committed_page_owner() {
        let (tab, _) = tabs();
        let mut app = App::new();
        let (send, wake) = channel();
        app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
        app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
        let location = navigation::address("https://history.test/page", &Location::home()).unwrap();
        let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
        loaded.location = location.clone();
        loaded.base = location.clone();
        loaded.base_is_document_url = true;
        let raw = "<title>History</title><div style='height:1800px'>Long page</div><p id='tail'>Tail</p><p id='renamed'>Renamed</p>";
        loaded.document = html::parse_loaded_document_with_scripting(raw, true, &|| Ok(())).unwrap();
        loaded.raw = raw.into();
        loaded.scripts = vec![loader::Script { node: 0, label: "offline navigation".into(),
            source: r#"
                history.pushState(1,'','#one');history.pushState(2,'','#two');
                window.onpopstate=function(e){
                    if(location.hash==='#tail')history.replaceState(3,'','#renamed');
                };
                window.onhashchange=function(e){
                    document.title=e.oldURL+'>'+e.newURL;
                };
            "#.into() }];
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("two"));
        let first = app.native_page_key().unwrap();
        let epoch = app.script_epoch;
        app.stop_loading();
        app.history_move(-1);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("one"));
        assert_ne!(app.native_page_key().unwrap().generation, first.generation);
        app.history_move(1);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("two"));
        let mut target = location;
        target.fragment = Some("tail".into());
        app.navigate_location(target, true);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("renamed") && app.scroll > 0);
        assert_eq!(app.history_index, app.history_controls().index());
        assert!(app.address.text().ends_with("#renamed"));
        // The target follows the address that the listener has written.
        assert_eq!(app.test_page_read(|doc, _, _| doc.fragment_target.get().and_then(|node| doc.attr(node, "id").map(str::to_owned))).as_deref(), Some("renamed"));
        let deadline = Instant::now() + Duration::from_secs(12);
        while !app.document.title.ends_with("#two>https://history.test/page#tail") {
            let polled = app.poll_native_page() | app.poll_script_timer();
            if !polled {
                wake.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap();
            }
            assert!(Instant::now() < deadline, "missing captured hashchange: {}", app.document.title);
        }
        assert_eq!(app.script_epoch, epoch);
        assert_eq!(app.scroll, app.native_page_frame().unwrap().scroll);
        assert!(app.max_scroll() > 0);
    }

    #[test]
    fn standalone_fragment_reveals_only_until_found_ancestors_without_scripting() {
        let mut app = App::new();
        app.scripts_enabled = false;
        let base = navigation::address("https://history.test/reveal", &Location::home()).unwrap();
        let raw = "<!doctype html><title>Reveal</title><div style='height:1500px'></div>
            <section id='parent' hidden='until-found'><p id='target' hidden='until-found'>Target</p></section>
            <p id='always-hidden' hidden>Ordinary hidden</p><div style='height:1000px'></div>";
        let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
        loaded.location = base.clone();
        loaded.base = base.clone();
        loaded.base_is_document_url = true;
        loaded.document = html::parse_loaded_document_with_scripting(raw, false, &|| Ok(())).unwrap();
        loaded.raw = raw.into();
        loaded.initial_viewport = None;
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        assert!(app.scripting.is_none());
        let document = app.script_epoch;
        let node = |app: &App, id| app.document.indicated_fragment_element(id, || Ok(())).unwrap().unwrap();
        assert_eq!(app.document.attr(node(&app, "target"), "hidden"), Some("until-found"));
        app.navigate_location(navigation::resolve("#target", &base).unwrap(), true);
        assert_eq!(app.script_epoch, document);
        assert_eq!(app.document.attr(node(&app, "target"), "hidden"), None);
        assert_eq!(app.document.attr(node(&app, "parent"), "hidden"), None);
        assert!(app.document.attr(node(&app, "always-hidden"), "hidden").is_some());
        assert_eq!(app.document.fragment_target.get(), Some(node(&app, "target")));
        assert!(app.scroll > 1200);
        app.navigate_location(base, true);
        assert_eq!(app.document.fragment_target.get(), None);
        app.history_move(-1);
        assert_eq!(app.document.fragment_target.get(), Some(node(&app, "target")));
    }

    #[test]
    fn native_initial_fragment_reveals_after_content_ready_once_and_respects_manual_scroll() {
        for (scripting, withdraw, title) in [
            (true, false, "Initial ready reveal"),
            (true, true, "Initial ready"),
            (false, false, "Initial"),
        ] {
            let (tab, _) = tabs();
            let mut app = App::new();
            app.scripts_enabled = scripting;
            let (send, wake) = channel();
            app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
            app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
            let base = navigation::address("https://history.test/initial#target", &Location::home()).unwrap();
            let raw = "<!doctype html><title>Initial</title><div style='height:1500px'></div>
                <div id='target' hidden='until-found'>Reveal this</div><div style='height:1000px'></div>";
            let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
            loaded.location = base.clone();
            loaded.base = base;
            loaded.base_is_document_url = true;
            loaded.document = html::parse_loaded_document_with_scripting(raw, scripting, &|| Ok(())).unwrap();
            loaded.raw = raw.into();
            loaded.scripts = vec![loader::Script {
                node: 0,
                label: "initial fragment ordering".into(),
                source: r#"
document.addEventListener('DOMContentLoaded',function(){document.title+=' ready';});
document.addEventListener('beforematch',function(e){
    if (e.isTrusted && e.target.id==='target' && e.target.hasAttribute('hidden')) document.title+=' reveal';
});
"#.into(),
            }];
            loaded.initial_viewport = None;
            assert!(app.finish_navigation(NavigationKind::New, loaded, false));
            assert_eq!(app.document.scripting_enabled, scripting);
            if withdraw { app.scroll_by(50); }
            settle(&mut app, &wake, |app| !app.initial_fragment_pending());
            assert_eq!(app.document.title, title, "scripting={scripting}, withdraw={withdraw}");
            if withdraw {
                assert!(app.scroll < 1200);
            } else {
                assert!(app.scroll > 1200);
            }

            // Progressive loading can request the initial scroll again. The
            // accepted target can be projected again without another event.
            app.apply_loading_scroll(Some(LoadingScroll::Fragment));
            settle(&mut app, &wake, |app| !app.initial_fragment_pending());
            assert_eq!(app.document.title, title);
            assert_eq!(app.scroll > 1200, !withdraw);
        }
    }

    #[test]
    fn a_first_fragment_is_asked_for_again_when_loading_goes_on_before_its_answer() {
        for withdraw in [false, true] {
            let (tab, _) = tabs();
            let mut app = App::new();
            app.scripts_enabled = true;
            let (send, wake) = channel();
            app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
            app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
            let base = navigation::address("https://history.test/again#target", &Location::home()).unwrap();
            let raw = "<!doctype html><title>Page</title><div id=space style='height:600px'></div><p id=target>target</p><div style='height:3000px'></div>";
            let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
            loaded.location = base.clone();
            loaded.base = base.clone();
            loaded.base_is_document_url = true;
            loaded.document = html::parse_loaded_document_with_scripting(raw, true, &|| Ok(())).unwrap();
            loaded.raw = raw.into();
            loaded.initial_viewport = None;
            assert!(app.finish_navigation(NavigationKind::New, loaded, false));
            settle(&mut app, &wake, |app| !app.initial_fragment_pending() && app.scroll > 500);
            app.test_wait_for_native_page();
            assert!(app.scroll < 800, "{}", app.scroll);
            let page_key = app.native_page_key().unwrap();

            // The page answers for the old layout, and has a new one before
            // the window takes the answer.
            let HistorySlot::Worker(remote) = &mut app.history else { panic!("the page thread owns the history") };
            remote.initial_fragment = Some(InitialFragment::Waiting(base));
            assert!(app.pump_native_initial_fragment(page_key));
            app.try_native_page_command(Command::Inspector(page_key, page_worker::InspectorCommand::Evaluate(
                "document.getElementById('space').style.height='1600px'".into()))).map_err(|(reason, _)| reason).unwrap();
            app.apply_loading_scroll(Some(LoadingScroll::Fragment));
            if withdraw { app.set_scroll(50); app.discard_deferred_native_scroll(); }
            settle(&mut app, &wake, |app| !app.initial_fragment_pending());
            app.test_wait_for_native_page();
            assert_eq!(app.scroll > 1500, !withdraw, "withdraw={withdraw}: {}", app.scroll);
            assert!(app.scroll < 1800, "{}", app.scroll);
        }
    }

    #[test]
    fn a_first_fragment_is_measured_in_the_newest_view() {
        let (tab, _) = tabs();
        let mut app = App::new();
        app.scripts_enabled = true;
        let (send, wake) = channel();
        app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
        app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
        let base = navigation::address("https://history.test/view#target", &Location::home()).unwrap();
        let raw = "<!doctype html><title>Page</title><style>#space{height:600px}@media(max-width:500px){#space{height:1600px}}</style>\
            <div id=space></div><p id=target>target</p><div style='height:3000px'></div>";
        let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
        loaded.location = base.clone();
        loaded.base = base;
        loaded.base_is_document_url = true;
        loaded.document = html::parse_loaded_document_with_scripting(raw, true, &|| Ok(())).unwrap();
        loaded.raw = raw.into();
        loaded.initial_viewport = None;
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        settle(&mut app, &wake, |app| !app.initial_fragment_pending() && app.scroll > 500);
        app.test_wait_for_native_page();
        assert!(app.scroll < 800, "{}", app.scroll);
        // The page does not know the new size yet when the window asks.
        app.resize(400, 480);
        app.apply_loading_scroll(Some(LoadingScroll::Fragment));
        settle(&mut app, &wake, |app| !app.initial_fragment_pending());
        app.test_wait_for_native_page();
        assert!(app.scroll > 1500 && app.scroll < 1800, "{}", app.scroll);
    }

    #[test]
    fn requests_that_the_window_drops_are_withdrawn_from_the_page() {
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Kind { Leave, Reveal, Focus }
        for (kind, withdraw) in [Kind::Leave, Kind::Reveal, Kind::Focus].into_iter().flat_map(|kind| [(kind, false), (kind, true)]) {
            let (tab, _) = tabs();
            let mut app = App::new();
            app.scripts_enabled = true;
            let (send, wake) = channel();
            app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
            app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
            let base = navigation::address("https://history.test/drop#target", &Location::home()).unwrap();
            let raw = "<!doctype html><title>Page</title><div style='height:1500px'></div>
                <div id='target' hidden='until-found'>Reveal this</div><div style='height:1000px'></div>";
            let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
            loaded.location = base.clone();
            loaded.base = base.clone();
            loaded.base_is_document_url = true;
            loaded.document = html::parse_loaded_document_with_scripting(raw, true, &|| Ok(())).unwrap();
            loaded.raw = raw.into();
            loaded.scripts = vec![loader::Script { node: 0, label: "dropped requests".into(), source:
                "document.addEventListener('beforematch',function(){document.title+=' revealed';});\
                 window.onbeforeunload=function(){document.title+=' asked';};".into() }];
            loaded.initial_viewport = None;
            assert!(app.finish_navigation(NavigationKind::New, loaded, false));
            // The first attempt ends before it starts.
            app.scroll_by(50);
            settle(&mut app, &wake, |app| !app.initial_fragment_pending());
            app.test_wait_for_native_page();
            let page_key = app.native_page_key().unwrap();
            let (node, generation) = app.test_page_read(|doc, _, page| {
                doc.fragment_focus_start.set(None);
                let node = (0..doc.nodes.len()).find(|node| doc.attr(*node, "id") == Some("target")).unwrap();
                (node, page.and_then(crate::scripting::Page::dom_commit_generation))
            });

            // The page is busy while the window asks and changes its mind.
            let (entered, running) = channel();
            let (release, wait) = channel();
            app.try_native_page_command(Command::ObserveDocument(page_key, Box::new(move |doc| {
                doc.document.fragment_target.set(Some(node));
                entered.send(()).unwrap();
                wait.recv_timeout(Duration::from_secs(10)).unwrap();
            }))).map_err(|(reason, _)| reason).unwrap();
            running.recv_timeout(Duration::from_secs(10)).unwrap();
            match kind {
                Kind::Leave => { app.start_close_preflight().unwrap(); }
                Kind::Reveal => {
                    let HistorySlot::Worker(remote) = &mut app.history else { panic!("the page thread owns the history") };
                    remote.initial_fragment = Some(InitialFragment::Waiting(base));
                    assert!(app.pump_native_initial_fragment(page_key));
                }
                Kind::Focus => {
                    let HistorySlot::Worker(remote) = &mut app.history else { panic!("the page thread owns the history") };
                    remote.fragment_focus = Some(FragmentFocus {
                        page_key, location: base, entry_revision: remote.controls.active_entry_revision(), node,
                        stage: FocusStage::Ready { focusable: false, previous_focus: None, dom_generation: generation },
                    });
                    assert!(app.pump_native_fragment_focus(page_key));
                }
            }
            if withdraw {
                app.cancel_beforeunload();
                app.discard_deferred_native_scroll();
            }
            release.send(()).unwrap();
            // The answer comes after everything that was asked before it.
            let (title, start) = app.test_page_read(|doc, _, _| (doc.title.clone(), doc.fragment_focus_start.get()));
            let done = match kind {
                Kind::Leave => title == "Page asked",
                Kind::Reveal => title == "Page revealed",
                Kind::Focus => start == Some(node),
            };
            assert_eq!(done, !withdraw, "{kind:?}: {title}, {start:?}");
            if withdraw { assert_eq!((title.as_str(), start), ("Page", None)); }
        }
    }

    #[test]
    fn native_fragment_reveals_closed_details_in_ancestor_order() {
        let (tab, _) = tabs();
        let mut app = App::new();
        let (send, wake) = channel();
        app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
        app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
        let base = navigation::address("https://history.test/disclosure", &Location::home()).unwrap();
        let raw = "<!doctype html><title>Details</title><div style='height:1500px'></div>
            <section id='outer' hidden='until-found'><details id='main' style='display:grid'>
            <summary>Outer summary</summary><details id='nested' style='display:flex'>
            <summary>Inner summary</summary><div id='inner' hidden='until-found'>
            <button id='target' style='transform:translate(3px,4px)'>Reveal</button></div>
            </details></details></section>
            <details id='kept'><summary><button id='summaryTarget'>First summary</button></summary>
            <summary><button id='laterSummary'>Second summary</button></summary></details>
            <section id='stop' hidden='until-found'><details id='opened'><summary>Already open</summary>
            <div id='trigger' hidden='until-found'><div id='blocked'>Stop here</div></div>
            </details></section><div style='height:1000px'></div>";
        let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
        loaded.location = base.clone();
        loaded.base = base.clone();
        loaded.base_is_document_url = true;
        loaded.document = html::parse_loaded_document_with_scripting(raw, true, &|| Ok(())).unwrap();
        loaded.raw = raw.into();
        loaded.scripts = vec![loader::Script {
            node: 0,
            label: "disclosure fragment order".into(),
            source: r#"
const byId = id => document.getElementById(id);
const target=byId('target'), later=byId('laterSummary');
if (later.offsetHeight===0 && later.offsetParent===null &&
    later.getBoundingClientRect().height===0 && byId('summaryTarget').offsetHeight>0) {
    document.title+=' closed';
}
document.addEventListener('beforematch',function(e){
    const bothOpen=byId('main').hasAttribute('open') && byId('nested').hasAttribute('open');
    const bothClosed=!byId('main').hasAttribute('open') && !byId('nested').hasAttribute('open');
    if (e.target===byId('inner') && bothClosed && target.offsetHeight===0) document.title+=' inner';
    else if (e.target===byId('outer') && bothOpen && !byId('inner').hasAttribute('hidden')) document.title+=' outer';
    else if (e.target===byId('trigger')) {
        byId('opened').setAttribute('open','');
        document.title+=' stopped';
    } else document.title+=' unexpected';
});
"#.into(),
        }];
        loaded.initial_viewport = None;
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        settle(&mut app, &wake, |app| app.document.title == "Details closed");
        assert_eq!(app.native_page_frame().unwrap().viewport.controls.len(), 1);

        app.navigate_location(navigation::resolve("#summaryTarget", &base).unwrap(), true);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("summaryTarget") && app.native_scroll_fragment().is_none());
        assert_eq!(app.document.title, "Details closed");
        assert_eq!(app.native_page_frame().unwrap().viewport.controls.len(), 1);

        app.navigate_location(navigation::resolve("#target", &base).unwrap(), true);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("target") && app.native_scroll_fragment().is_none());
        assert_eq!(app.document.title, "Details closed inner outer");
        assert_eq!(app.native_page_frame().unwrap().viewport.controls.len(), 2);
        assert!(app.scroll > 1200);

        app.navigate_location(navigation::resolve("#blocked", &base).unwrap(), true);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("blocked") && app.native_scroll_fragment().is_none());
        assert_eq!(app.document.title, "Details closed inner outer stopped", "{}", app.status);
        let inspect = page_worker::InspectorCommand::Evaluate(r#"
const openedDetails = byId('opened');
const stillHidden = byId('stop').hasAttribute('hidden');
const triggerRevealed = !byId('trigger').hasAttribute('hidden');
const wasOpened = openedDetails.hasAttribute('open');
openedDetails.removeAttribute('open');
if (stillHidden && triggerRevealed && wasOpened && !openedDetails.hasAttribute('open')) {
    document.title+=' checked';
}
"#.into());
        let owner = app.native_page_key().unwrap();
        app.try_native_page_command(Command::Inspector(owner, inspect)).map_err(|(reason, _)| reason).unwrap();
        settle(&mut app, &wake, |app| app.document.title.ends_with(" checked"));
    }

    #[test]
    fn native_fragment_reveals_ancestors_before_scroll_and_rechecks_after_author_code() {
        let (tab, _) = tabs();
        let mut app = App::new();
        let (send, wake) = channel();
        app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
        app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
        let base = navigation::address("https://history.test/reveal", &Location::home()).unwrap();
        let raw = "<!doctype html><title>Reveal</title><p id='decoy'>Near the top</p>
            <div style='height:1500px'></div>
            <section id='outer' hidden='UNTIL-FOUND' style='height:90px;padding:4px;border:2px solid red;background:#123456'>
            <div id='inner' hidden='until-found'><p id='target' style='transform:translate(3px,4px)'>Reveal this</p>
            <button id='revealControl'>Revealed control</button></div></section>
            <section id='kept' hidden='until-found'><p id='blocked' hidden='until-found'>Keep hidden</p></section>
            <style>p { color: rgb(16, 30, 45); } p:target { color: rgb(80, 120, 160); }</style>
            <div style='height:1000px'></div>";
        let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
        loaded.location = base.clone();
        loaded.base = base.clone();
        loaded.base_is_document_url = true;
        loaded.document = html::parse_loaded_document_with_scripting(raw, true, &|| Ok(())).unwrap();
        loaded.raw = raw.into();
        loaded.scripts = vec![loader::Script {
            node: 0,
            label: "beforematch author mutations".into(),
            source: r#"
const inner=document.getElementById('inner'), outer=document.getElementById('outer');
const target=document.getElementById('target'), decoy=document.getElementById('decoy');
document.addEventListener('beforematch',function(e){
  if (!e.isTrusted || !e.bubbles || e.cancelable || e.composed) {
    document.title='event flags'; return;
  }
  if (e.target===inner && inner.hasAttribute('hidden') && outer.hasAttribute('hidden')) {
    if (outer.offsetHeight!==102 || target.offsetHeight!==0 || target.scrollHeight!==0 ||
        target.offsetParent!==null || target.getBoundingClientRect().height!==0) {
      document.title='until-found geometry'; return;
    }
    document.title+=' inner';
    target.removeAttribute('id');
    decoy.id='target';
    if (document.querySelector('p:target')!==target || !target.matches(':target') || decoy.matches(':target')) {
      document.title='target changed with id'; return;
    }
  } else if (e.target===outer && !inner.hasAttribute('hidden') && outer.hasAttribute('hidden')) {
    document.title+=' outer';
  } else if (e.target.id==='blocked') {
    e.target.setAttribute('hidden','hidden');
    document.title+=' blocked';
  } else {
    document.title+=' unexpected';
  }
});
"#.into(),
        }];
        loaded.initial_viewport = None;
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        settle(&mut app, &wake, |app| app.document.title == "Reveal");
        let owner = app.native_page_key().unwrap();
        assert!(app.native_page_frame().unwrap().viewport.controls.is_empty());

        app.navigate_location(navigation::resolve("#target", &base).unwrap(), true);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("target") && app.native_scroll_fragment().is_none());
        assert_eq!(app.document.title, "Reveal inner outer");
        assert_eq!(app.native_page_frame().unwrap().viewport.controls.len(), 1);
        assert!(app.scroll > 1200, "Scroll must use the original target instead of the new matching ID");
        let scroll = app.scroll;

        app.navigate_location(navigation::resolve("#blocked", &base).unwrap(), true);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("blocked") && app.native_scroll_fragment().is_none());
        assert_eq!(app.document.title, "Reveal inner outer blocked");
        assert_eq!(app.scroll, scroll);
        assert_eq!(app.native_page_key(), Some(owner));

        let inspect = |app: &mut App, source: &str| {
            let command = page_worker::InspectorCommand::Evaluate(source.into());
            app.try_native_page_command(Command::Inspector(owner, command)).map_err(|(reason, _)| reason).unwrap();
        };
        inspect(&mut app, r#"
          try {
            const blocked=document.getElementById('blocked');
            const selected=document.querySelector(':target')===blocked;
            const targetColor=getComputedStyle(blocked).color;
            const decoyColor=getComputedStyle(document.getElementById('target')).color;
            const retained=document.getElementById('kept');
            const retainedStyle=getComputedStyle(retained);
            if (retainedStyle.getPropertyValue('content-visibility')!=='hidden' || getComputedStyle(blocked).display!=='none')
              throw 'retained ancestor and ordinary hidden target';
            if (getComputedStyle(document.getElementById('outer')).contentVisibility!=='visible') throw 'revealed outer style';
            retained.style.setProperty('content-visibility','visible');
            if (getComputedStyle(retained).contentVisibility!=='visible') throw 'inline visibility override';
            if (!selected || targetColor!=='rgb(80, 120, 160)' || decoyColor!=='rgb(16, 30, 45)') {
              throw 'selection and colors '+selected+' '+targetColor+' '+decoyColor;
            }
            const inert=document.implementation.createHTMLDocument('isolated');
            const inertChild=inert.createElement('p');
            inertChild.id='blocked';
            inert.body.appendChild(inertChild);
            if (inert.querySelector(':target')!==null || inertChild.matches(':target')) throw 'inert target alias';
            document.title='Target verified';
          } catch (error) {
            document.title='Target check failed: '+error;
          }
        "#);
        settle(&mut app, &wake, |app| app.document.title.starts_with("Target "));
        assert_eq!(app.document.title, "Target verified");
        let top = navigation::resolve("#", &base).unwrap();
        app.navigate_location(top.clone(), true);
        settle(&mut app, &wake, |app| app.location == top && app.scroll == 0);
        inspect(&mut app, r#"
          if (document.querySelector(':target')!==null ||
              document.getElementById('blocked').matches(':target')) throw 'top did not clear target';
          document.title='Target cleared';
        "#);
        settle(&mut app, &wake, |app| app.document.title == "Target cleared");

        app.history_move(-1);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("blocked"));
        inspect(&mut app, r#"
          if (document.querySelector(':target')!==document.getElementById('blocked')) throw 'traversal target';
          history.pushState(null,'','#target');
          if (document.querySelector(':target')!==document.getElementById('blocked')) throw 'URL-only update changed target';
          document.title='Traversal target verified';
        "#);
        settle(&mut app, &wake, |app| app.document.title == "Traversal target verified");
    }

    #[test]
    fn native_fragment_focus_follows_scroll_and_tab_starts_at_an_unfocusable_anchor() {
        let (tab, _) = tabs();
        let mut app = App::new();
        let (send, wake) = channel();
        app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
        app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
        let base = navigation::address("https://history.test/fragment-focus", &Location::home()).unwrap();
        let raw = "<!doctype html><title>Focus sequence</title><button id=earlier>Earlier</button>
            <div style='height:1400px'></div><h2 id=anchor>Anchor</h2><button id=later>Later</button>
            <button id=direct>Direct</button><button id=detached hidden=until-found>Detached</button>
            <button id=hidePrior hidden=until-found>Hide prior focus</button><div style='height:1200px'></div>";
        let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
        loaded.location = base.clone();
        loaded.base = base.clone();
        loaded.base_is_document_url = true;
        loaded.document = html::parse_loaded_document_with_scripting(raw, true, &|| Ok(())).unwrap();
        loaded.raw = raw.into();
        loaded.scripts = vec![loader::Script {
            node: 0,
            label: "fragment focus order".into(),
            source: r#"
var focus=document.getElementById('direct');
var focusCount=0;
focus.addEventListener('focus',function(e) {
  if(e.isTrusted && document.documentElement.scrollTop>1200) focusCount++;
});
window.addEventListener('hashchange',function() {
  var active=document.activeElement;
  document.title='Settled '+(active===document.body?'body':active.id)+' '+focusCount+(location.hash==='#detached'?' detached':'');
});
document.getElementById('later').addEventListener('focus',function(){document.title='Tab found later';});
document.getElementById('earlier').addEventListener('focus',function(){document.title='Tab found earlier';});
var detached=document.getElementById('detached');
detached.addEventListener('beforematch',function(){detached.parentNode.removeChild(detached);});
document.getElementById('hidePrior').addEventListener('beforematch',function(){
  focus.setAttribute('style','display:none');
  history.scrollRestoration='manual';
});
"#.into(),
        }];
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        settle(&mut app, &wake, |app| app.location == base);
        let owner = app.native_page_key().unwrap();
        let settle_timers = |app: &mut App, expected: &str| {
            let deadline = Instant::now() + Duration::from_secs(12);
            while app.document.title != expected || app.native_page_busy() {
                let progressed = app.poll_native_page() | app.poll_script_timer();
                let remaining = deadline.saturating_duration_since(Instant::now());
                assert!(!remaining.is_zero(), "Expected {expected:?}, got {:?}", app.document.title);
                if !progressed && (app.document.title != expected || app.native_page_busy()) {
                    wake.recv_timeout(remaining)
                        .unwrap_or_else(|error| panic!("Expected {expected:?}, got {:?}: {error}", app.document.title));
                }
            }
        };
        app.navigate_location(navigation::resolve("#direct", &base).unwrap(), true);
        settle_timers(&mut app, "Settled direct 1");
        assert!(!app.native_fragment_focus_pending());

        for (count, shift) in [(1, false), (2, true)] {
            app.navigate_location(navigation::resolve("#anchor", &base).unwrap(), true);
            settle_timers(&mut app, &format!("Settled body {count}"));
            app.key_event(crate::scripting::KeyboardInput {
                down: true, key: "Tab".into(), code: "Tab".into(), key_code: 0x09, shift,
                ..Default::default()
            });
            let expected = if shift { "Tab found earlier" } else { "Tab found later" };
            settle(&mut app, &wake, |app| app.document.title == expected);
            app.navigate_location(navigation::resolve("#direct", &base).unwrap(), true);
            settle_timers(&mut app, &format!("Settled direct {}", count + 1));
        }
        app.navigate_location(navigation::resolve("#detached", &base).unwrap(), true);
        settle_timers(&mut app, "Settled direct 3 detached");
        assert!(!app.native_fragment_focus_pending());
        app.navigate_location(navigation::resolve("#hidePrior", &base).unwrap(), true);
        settle_timers(&mut app, "Settled hidePrior 3");
        assert_eq!(app.native_page_key(), Some(owner));
    }

    #[test]
    fn a_page_without_a_body_shows_nothing_until_a_script_gives_it_a_new_one() {
        let (tab, _) = tabs();
        let mut app = App::new();
        let (send, wake) = channel();
        app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
        app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
        let own = navigation::address("https://history.test/page", &Location::home()).unwrap();
        let raw = "<!doctype html><title>Body</title><body onclick='1'><p>Before</p><input value=field>";
        let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
        loaded.location = own.clone();
        loaded.base = own;
        loaded.base_is_document_url = true;
        loaded.document = html::parse_loaded_document_with_scripting(raw, true, &|| Ok(())).unwrap();
        loaded.raw = raw.into();
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        let painted = |app: &App| app.native_page_frame().map(|frame| frame.viewport.items.iter()
            .filter(|item| matches!(item, crate::layout::PaintItem::Text { .. })).count());
        settle(&mut app, &wake, |app| painted(app).is_some_and(|count| count > 0));
        for (source, title, empty) in [
            ("document.body.remove();document.title='Gone';", "Gone", true),
            ("var body=document.createElement('body');body.textContent='After';document.documentElement.append(body);document.title='New';", "New", false),
            ("document.documentElement.textContent='';", "", true),
        ] {
            let page_key = app.native_page_key().unwrap();
            app.try_native_page_command(Command::Inspector(page_key, page_worker::InspectorCommand::Evaluate(source.into()))).unwrap_or_else(|_| panic!("{source}"));
            settle(&mut app, &wake, |app| app.document.title == title && painted(app).is_some_and(|count| (count == 0) == empty));
            assert_eq!(app.native_page_frame().unwrap().script_errors, 0, "{source}");
        }
    }

    #[test]
    fn the_window_follows_the_text_of_a_style_element() {
        let (tab, _) = tabs();
        let mut app = App::new();
        let (send, wake) = channel();
        app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
        app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
        let own = navigation::address("https://history.test/style", &Location::home()).unwrap();
        let raw = "<!doctype html><title>Style</title><style>b{}</style><p>Text";
        let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
        loaded.location = own.clone();
        loaded.base = own;
        loaded.base_is_document_url = true;
        loaded.document = html::parse_loaded_document_with_scripting(raw, true, &|| Ok(())).unwrap();
        loaded.raw = raw.into();
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        let painted = |app: &App| app.native_page_frame().is_some_and(|frame| frame.viewport.items.iter()
            .any(|item| matches!(item, crate::layout::PaintItem::Text { .. })));
        settle(&mut app, &wake, painted);
        for (source, shown) in [
            ("var style=document.querySelector('style');style.appendChild(document.createTextNode('p{display:none}'));", false),
            ("style.lastChild.data='i{}';", true),
            ("style.insertAdjacentText('beforeend','p{display:none}');", false),
            ("style.textContent='';", true),
            ("var added=document.createElement('style');document.head.append(added);added.append('p{display:none}');", false),
            ("document.body.append(added.firstChild);", true),
        ] {
            let page_key = app.native_page_key().unwrap();
            app.try_native_page_command(Command::Inspector(page_key, page_worker::InspectorCommand::Evaluate(source.into()))).unwrap_or_else(|_| panic!("{source}"));
            settle(&mut app, &wake, |app| painted(app) == shown);
            assert_eq!(app.native_page_frame().unwrap().script_errors, 0, "{source}");
        }
    }

    #[test]
    fn the_window_follows_the_base_element_of_a_script() {
        let (tab, _) = tabs();
        let mut app = App::new();
        let (send, wake) = channel();
        app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
        app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
        let own = navigation::address("https://history.test/dir/page", &Location::home()).unwrap();
        let raw = "<!doctype html><title>Base</title><base href=/one/><p>Text";
        let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
        loaded.location = own.clone();
        loaded.base = navigation::resolve("/one/", &own).unwrap();
        loaded.base_is_document_url = false;
        loaded.document = html::parse_loaded_document_with_scripting(raw, true, &|| Ok(())).unwrap();
        loaded.raw = raw.into();
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        settle(&mut app, &wake, |app| app.base_location.display() == "https://history.test/one/");
        let run = |app: &mut App, source: &str, base: &str| {
            let page_key = app.native_page_key().unwrap();
            app.try_native_page_command(Command::Inspector(page_key, page_worker::InspectorCommand::Evaluate(source.into()))).unwrap_or_else(|_| panic!("{source}"));
            settle(app, &wake, |app| app.base_location.display() == base);
        };
        run(&mut app, "document.querySelector('base').setAttribute('href','two/');", "https://history.test/dir/two/");
        assert!(!app.base_is_document_url);
        run(&mut app, "document.querySelector('base').remove();", "https://history.test/dir/page");
        assert!(app.base_is_document_url);
        // The address of the page counts again, so the base moves with it.
        run(&mut app, "history.replaceState(null,'','/moved/page');", "https://history.test/moved/page");
        assert_eq!(app.location, app.base_location);
        run(&mut app, "var base=document.createElement('base');base.setAttribute('href','late/');document.head.append(base);", "https://history.test/moved/late/");
        run(&mut app, "history.replaceState(null,'','/again/page');", "https://history.test/moved/late/");
    }

    #[test]
    fn native_empty_fragment_has_a_url_and_hashchange_and_scrolls_to_top() {
        let (tab, _) = tabs();
        let mut app = App::new();
        let (send, wake) = channel();
        app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
        app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
        let base = navigation::address("https://history.test/empty", &Location::home()).unwrap();
        let empty = navigation::resolve("#", &base).unwrap();
        let raw = "<!doctype html><title>Fragments</title><div style='height:2000px'></div>";
        let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
        loaded.location = base.clone();
        loaded.base = base.clone();
        loaded.base_is_document_url = true;
        loaded.document = html::parse_loaded_document_with_scripting(raw, true, &|| Ok(())).unwrap();
        loaded.raw = raw.into();
        loaded.scripts = vec![loader::Script {
            node: 0,
            label: "empty fragment observation".into(),
            source: r#"
window.onhashchange=function(e) {
    var empty=location.hash==='' && new URL(location.href).hash==='';
    document.title=e.oldURL+'>'+e.newURL+' '+empty+' '+document.documentElement.scrollTop;
};
"#.into(),
        }];
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        settle(&mut app, &wake, |app| app.location == base);
        let owner = app.native_page_key();

        for (location, scroll) in [(empty.clone(), 0), (base.clone(), 400)] {
            app.scroll_by(400 - app.scroll);
            settle(&mut app, &wake, |app| app.scroll == 400);
            let expected = format!("{}>{} true {scroll}", app.location.display(), location.display());
            app.navigate_location(location.clone(), true);
            let deadline = Instant::now() + Duration::from_secs(12);
            while app.document.title != expected {
                let progressed = app.poll_native_page() | app.poll_script_timer();
                assert!(Instant::now() < deadline, "hashchange did not reach {expected:?}: {:?}", app.document.title);
                if !progressed {
                    wake.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                        .unwrap_or_else(|error| panic!("Expected {expected:?}; got {:?}: {error}", app.document.title));
                }
            }
            assert_eq!(app.location, location);
            assert_eq!(app.address.text(), location.display());
            assert_eq!(app.scroll, scroll);
            assert_eq!(app.native_page_key(), owner);
        }
    }

    #[test]
    fn native_fragment_scroll_selects_document_targets_before_layout() {
        let (tab, _) = tabs();
        let mut app = App::new();
        let (send, wake) = channel();
        app.set_load_wake(Arc::new(move || { let _ = send.send(()); }));
        app.attach_native_page_owner(tab, page_worker::PageWorkers::new(1).unwrap());
        let base = navigation::address("https://history.test/page", &Location::home()).unwrap();
        let raw = "<!doctype html><title>Fragments</title><a name='choice'>Early name</a>
            <div style='height:800px'></div><a name='legacy' id='other'>Legacy</a>
            <div style='height:800px'></div><p id='choice'>Later ID</p><p id='blocked' hidden>Hidden ID</p>
            <div style='height:1000px'></div><a name='blocked'>Visible name</a><p id='%63hoice'>Literal ID</p>
            <div style='height:1200px'></div>";
        let mut loaded = loader::local_with_options(&Location::home(), app.load_options()).unwrap();
        loaded.location = navigation::resolve("#legacy", &base).unwrap();
        loaded.base = loaded.location.clone();
        loaded.base_is_document_url = true;
        loaded.document = html::parse_loaded_document_with_scripting(raw, true, &|| Ok(())).unwrap();
        loaded.raw = raw.into();
        loaded.scripts = vec![loader::Script {
            node: 0,
            label: "fragment scroll ordering".into(),
            source: "window.onhashchange=function(){document.title='scroll '+document.documentElement.scrollTop;};".into(),
        }];
        loaded.initial_viewport = None;
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("legacy") && (700..1000).contains(&app.scroll));
        let owner = app.native_page_key().unwrap();

        app.navigate_location(navigation::resolve("#choice", &base).unwrap(), true);
        let deadline = Instant::now() + Duration::from_secs(12);
        while !app.document.title.starts_with("scroll ") {
            let progressed = app.poll_native_page() | app.poll_script_timer();
            assert!(Instant::now() < deadline, "missing hashchange: {}", app.status);
            if !progressed {
                wake.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap();
            }
        }
        assert_eq!(app.location.fragment.as_deref(), Some("choice"));
        assert!(app.scroll > 1400);
        assert_eq!(app.document.title, format!("scroll {}", app.scroll));
        let id_scroll = app.scroll;

        app.navigate_location(navigation::resolve("#%63hoice", &base).unwrap(), true);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("%63hoice") && app.scroll > id_scroll + 500);
        assert!(app.address.text().ends_with("#%63hoice"));
        app.navigate_location(navigation::resolve("#%63%68oice", &base).unwrap(), true);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("%63%68oice") && app.scroll == id_scroll);

        app.navigate_location(navigation::resolve("#blocked", &base).unwrap(), true);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("blocked"));
        assert_eq!(app.scroll, id_scroll, "A selected hidden ID cannot fall back to a visible anchor name");
        assert_eq!(app.native_page_key(), Some(owner));

        app.navigate_location(navigation::resolve("#ToP", &base).unwrap(), true);
        settle(&mut app, &wake, |app| app.location.fragment.as_deref() == Some("ToP") && app.scroll == 0);
        app.apply_loading_scroll(Some(LoadingScroll::NamedFragment("choice".into(), None)));
        assert_eq!(app.native_scroll_fragment(), Some(("choice", None)));
        let mut home = crate::app::page_input::InputResult::default();
        home.effect = Some(crate::app::page_input::Effect::Scroll { key: 0x24, ctrl: false, shift: false });
        app.apply_native_input_result(Ticket { page_key: owner, sequence: 0 }, home);
        assert_eq!(app.native_scroll_fragment(), None);
        settle(&mut app, &wake, |app| app.scroll == 0);

        app.apply_loading_scroll(Some(LoadingScroll::NamedFragment("choice".into(), None)));
        app.scroll_by(50);
        settle(&mut app, &wake, |app| app.scroll == 50);
        assert_eq!(app.native_scroll_fragment(), None);
        assert_eq!(app.native_page_key(), Some(owner));
    }
}
