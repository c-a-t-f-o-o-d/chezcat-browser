//! Browser-owned preflight for top-level replacement before the loader starts.
use super::{App, Location, NavigationKind};
use super::page_worker::{Command, Origin, Refusal, Ticket};
use crate::javascript::ExecutionInterrupt;
use crate::http::{FetchMode, Request};
use crate::session_history::{Traversal, TraversalTarget};

pub(super) struct NavigationRequest {
    pub(super) location: Location,
    pub(super) kind: NavigationKind,
    pub(super) mode: FetchMode,
    pub(super) request: Request,
    pub(super) form_policy: Option<crate::csp::PolicySet>,
    pub(super) link_origin: Option<Option<crate::url::HttpUrl>>,
    pub(super) local: bool,
}

enum Stage {
    Waiting,
    Checking(Ticket),
    Prompt { owner: Option<Origin>, offered: bool },
    ValidateHistory(Traversal),
    ValidatingHistory(Ticket),
}

pub(super) struct BeforeUnload {
    id: u64,
    document: u64,
    request: NavigationRequest,
    stage: Stage,
    signal: ExecutionInterrupt,
    history: Option<Traversal>,
    history_revision: Option<u64>,
    restore_stop: bool,
    pub(super) password_candidate: Option<crate::password_forms::Candidate>,
}

impl App {
    pub(super) fn navigation_restores_stop(&self) -> bool {
        self.native_page_stopped()
            || self.beforeunload.as_ref().is_some_and(|check| check.document == self.script_epoch && check.restore_stop)
            || self.resubmission.as_ref().is_some_and(|question| question.restore_stop)
            || self.history_selection_restores_stop()
    }

    pub(super) fn cancel_beforeunload(&mut self) {
        if let Some(check) = self.beforeunload.take() {
            check.signal.cancel();
        }
    }

    pub(super) fn retire_hidden_beforeunload_prompt(&mut self) {
        if self.beforeunload.as_ref().is_some_and(|check| matches!(check.stage, Stage::Prompt { .. })) {
            self.decline_checked_navigation();
        }
    }

    fn decline_checked_navigation(&mut self) {
        let Some(check) = self.beforeunload.take() else { return };
        check.signal.cancel();
        if check.restore_stop && check.document == self.script_epoch {
            self.stop_native_page();
        }
        self.apply_history_replacement();
        self.address.set(&self.location.display());
        self.failed = false;
        self.status.clear();
        (self.wake)();
    }

    fn continue_checked_navigation(&mut self, check: BeforeUnload) {
        if check.history_revision != self.inline_traversal_revision(check.request.kind) {
            self.beforeunload = Some(check);
            self.decline_checked_navigation();
            return;
        }
        if let Some(selection) = check.history {
            self.beforeunload = Some(BeforeUnload { stage: Stage::ValidateHistory(selection), history: None, ..check });
            self.pump_beforeunload();
            return;
        }
        self.start_checked_request(check.request);
        if check.password_candidate.is_some() {
            self.queue_password_offer(check.password_candidate);
        }
    }

    pub(super) fn start_checked_navigation(&mut self, request: NavigationRequest, restore_stop: bool) {
        let restore_stop = restore_stop || self.navigation_restores_stop() || self.history_traversal_restores_stop(request.kind);
        self.cancel_provisional_navigation();
        if !self.scripts_enabled || !self.document.scripting_enabled {
            self.start_checked_request(request);
            return;
        }
        let native = self.native_page_active();
        let history = match self.native_history_navigation(request.kind) {
            Some(super::page_worker_history::Navigation::Traverse(selection)) => Some(selection),
            _ if native && matches!(request.kind, NavigationKind::History(..)) => return,
            _ => None,
        };
        let history_revision = self.inline_traversal_revision(request.kind);
        let result = if native {
            Ok(true)
        } else if let Some(page) = &mut self.scripting {
            page.dispatch_beforeunload(&mut self.document, &mut self.forms)
        } else {
            Ok(false)
        };
        if history_revision != self.inline_traversal_revision(request.kind) {
            self.apply_history_replacement();
            self.address.set(&self.location.display());
            return;
        }
        match result {
            Ok(true) if native || self.visibility.visible => {}
            Ok(_) => {
                self.start_checked_request(request);
                return;
            }
            Err(error) => {
                self.error(error);
                return;
            }
        }
        let Some(id) = self.next_confirmation.checked_add(1) else {
            self.error("Navigation confirmation identity exhausted.".into());
            return;
        };
        self.next_confirmation = id;
        self.beforeunload = Some(BeforeUnload {
            id,
            document: self.script_epoch,
            request,
            stage: if native { Stage::Waiting } else { Stage::Prompt { owner: None, offered: false } },
            signal: ExecutionInterrupt::new(),
            history,
            history_revision,
            restore_stop,
            password_candidate: None,
        });
        if native { self.pump_beforeunload(); }
        (self.wake)();
    }

    pub(super) fn pump_beforeunload(&mut self) -> bool {
        let Some(check) = &self.beforeunload else { return false };
        let selection = match check.stage {
            Stage::Waiting => None,
            Stage::ValidateHistory(selection) => Some(selection),
            _ => return false,
        };
        if self.native_navigation_pending() {
            return false;
        }
        if check.document != self.script_epoch {
            // An independent address-bar GET can still run against the newly
            // committed document. A link, POST, history selection or script
            // request keeps its initiating document and cannot be retargeted.
            if selection.is_some() || !matches!(check.request.kind, NavigationKind::New)
                || check.request.link_origin.is_some() || check.request.request.is_post()
            {
                self.cancel_beforeunload();
                return true;
            }
            self.beforeunload.as_mut().unwrap().document = self.script_epoch;
        }
        let signal = self.beforeunload.as_ref().unwrap().signal.clone();
        let Some(owner) = self.resume_for_native_input().filter(|owner| owner.document == self.script_epoch) else {
            if self.native_page_origin().is_some_and(|owner| owner.document == self.script_epoch)
                && self.native_page_busy()
            {
                return false;
            }
            self.cancel_beforeunload();
            return true;
        };
        let command = match selection {
            Some(selection) => Command::ValidateBeforeUnloadHistory(owner, selection),
            None => Command::BeforeUnload(owner, signal),
        };
        match self.try_native_page_command(command) {
            Ok(ticket) => {
                self.beforeunload.as_mut().unwrap().stage = if selection.is_some() {
                    Stage::ValidatingHistory(ticket)
                } else {
                    Stage::Checking(ticket)
                };
                true
            }
            Err((Refusal::Busy | Refusal::Stopped, _)) => false,
            Err((error, _)) => {
                self.cancel_beforeunload();
                self.error(format!("The navigation preflight could not start: {error:?}"));
                true
            }
        }
    }

    pub(super) fn complete_beforeunload(&mut self, ticket: Ticket, result: Option<Result<bool, String>>) -> bool {
        if !self.beforeunload.as_ref().is_some_and(|check|
            matches!(check.stage, Stage::Checking(active) | Stage::ValidatingHistory(active) if active == ticket))
        {
            return false;
        }
        if self.native_page_origin() != Some(ticket.origin) || self.script_epoch != ticket.origin.document {
            self.cancel_beforeunload();
            return true;
        }
        match result {
            Some(Ok(true)) if self.visibility.visible => {
                self.beforeunload.as_mut().unwrap().stage = Stage::Prompt { owner: Some(ticket.origin), offered: false };
            }
            Some(Ok(_)) => {
                let check = self.beforeunload.take().unwrap();
                self.continue_checked_navigation(check);
            }
            Some(Err(error)) => {
                self.decline_checked_navigation();
                self.error(error);
            }
            None => self.decline_checked_navigation(),
        }
        true
    }

    pub(super) fn complete_beforeunload_history(&mut self, ticket: Ticket, target: Option<TraversalTarget>) {
        if !self.beforeunload.as_ref().is_some_and(|check|
            matches!(check.stage, Stage::ValidatingHistory(active) if active == ticket))
        {
            return;
        }
        let check = self.beforeunload.as_ref().unwrap();
        if self.native_page_origin() == Some(ticket.origin) && self.script_epoch == ticket.origin.document
            && target.is_some_and(|target| {
                matches!(check.request.kind, NavigationKind::History(index, _) if target.index == index)
                    && target.location == check.request.location && target.request == check.request.request
            })
        {
            let check = self.beforeunload.take().unwrap();
            self.continue_checked_navigation(check);
        } else {
            self.decline_checked_navigation();
        }
    }

    pub(crate) fn take_beforeunload_prompt(&mut self) -> Option<u64> {
        if !self.visibility.visible {
            return None;
        }
        let check = self.beforeunload.as_ref()?;
        let Stage::Prompt { owner, offered: false } = check.stage else { return None };
        if check.document != self.script_epoch || owner != self.native_page_origin() {
            self.cancel_beforeunload();
            return None;
        }
        let check = self.beforeunload.as_mut()?;
        check.stage = Stage::Prompt { owner, offered: true };
        Some(check.id)
    }

    pub(crate) fn confirm_beforeunload(&mut self, id: u64, accepted: bool) {
        let Some(check) = &self.beforeunload else { return };
        let Stage::Prompt { owner, offered: true } = check.stage else { return };
        if check.id != id {
            return;
        }
        if accepted && self.visibility.visible && check.document == self.script_epoch && owner == self.native_page_origin() {
            let check = self.beforeunload.take().unwrap();
            self.continue_checked_navigation(check);
        } else {
            self.decline_checked_navigation();
        }
    }
}
