//! Browser-owned preflight before replacing or closing a top-level document.
use super::{App, Location, NavigationKind};
use super::page_worker::{Command, PageKey, Refusal, Ticket};
use crate::http::{FetchMode, Request};
use crate::session_history::{Traversal, TraversalTarget};

pub(super) struct NavigationRequest {
    pub(super) location: Location,
    pub(super) kind: NavigationKind,
    pub(super) mode: FetchMode,
    pub(super) request: Request,
    pub(super) form_policy: Option<crate::csp::PolicySet>,
    pub(super) link_origin: Option<Option<crate::url::HttpUrl>>,
    pub(super) link_policy: Option<crate::csp::PolicySet>,
    /// Captured source URL for an accepted native input form default action.
    /// The outer option distinguishes activation from an opaque source.
    pub(super) native_form_origin: Option<Option<crate::url::HttpUrl>>,
    pub(super) local: bool,
}

enum Stage {
    Waiting,
    AwaitingCloseAdmission(Ticket),
    Checking(Ticket),
    Prompt { owner: Option<PageKey>, offered: bool },
    ValidateHistory(Traversal),
    ValidatingHistory(Ticket),
    /// The page has ended before its answer, so nobody can object. The history
    /// of the tab has to be here again.
    Ended,
    CloseReady(Option<PageKey>),
}

enum Intent {
    Navigate(NavigationRequest),
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CloseCheck {
    Pending,
    Allowed,
    Invalid,
}

pub(super) struct BeforeUnload {
    id: u64,
    document: u64,
    intent: Intent,
    stage: Stage,
    history: Option<Traversal>,
    history_revision: Option<u64>,
    restore_stop: bool,
    pub(super) password_candidate: Option<crate::password_forms::Candidate>,
}

impl BeforeUnload {
    fn is_close(&self) -> bool {
        matches!(self.intent, Intent::Close)
    }
}

impl App {
    pub(super) fn navigation_restores_stop(&self) -> bool {
        self.native_page_stopped()
            || self.beforeunload.as_ref().is_some_and(|check| check.document == self.script_epoch && check.restore_stop)
            || self.resubmission.as_ref().is_some_and(|question| question.restore_stop)
            || self.history_selection_restores_stop()
    }

    /// The page need not finish a check whose answer nobody waits for.
    fn withdraw_leave_check(&self, check: &BeforeUnload) {
        if let Stage::Checking(ticket) = &check.stage { self.native_page.withdraw(*ticket); }
    }

    /// Whether the leave check waits for the page, and not for the user.
    pub(super) fn leave_check_waits_for_page(&self) -> bool {
        self.beforeunload.as_ref().is_some_and(|check| matches!(check.stage, Stage::Waiting
            | Stage::AwaitingCloseAdmission(_) | Stage::Checking(_) | Stage::ValidateHistory(_) | Stage::ValidatingHistory(_)))
    }

    /// The check of a page that has ended, if it was all that the tab waited for.
    pub(super) fn take_unanswered_leave_check(&mut self) -> Option<BeforeUnload> {
        if !self.leave_check_waits_for_page() || self.native_navigation_pending() { return None; }
        self.beforeunload.take().map(|check| BeforeUnload { stage: Stage::Ended, ..check })
    }

    /// Goes on with what the user wanted from a page that has ended.
    pub(super) fn leave_ended_page(&mut self) -> bool {
        if self.native_page_active() || self.waiting_for_native_history()
            || !self.beforeunload.as_ref().is_some_and(|check| matches!(check.stage, Stage::Ended)) { return false; }
        let check = self.beforeunload.take().unwrap();
        match check.intent {
            Intent::Close => self.beforeunload = Some(BeforeUnload { document: self.script_epoch, stage: Stage::CloseReady(None), ..check }),
            Intent::Navigate(request) => {
                self.start_checked_request(request);
                if check.password_candidate.is_some() { self.queue_password_offer(check.password_candidate); }
            }
        }
        (self.wake)();
        true
    }

    pub(super) fn cancel_beforeunload(&mut self) {
        if let Some(check) = self.beforeunload.take() { self.withdraw_leave_check(&check); }
    }

    pub(super) fn retire_hidden_beforeunload_prompt(&mut self) {
        if self.beforeunload.as_ref().is_some_and(|check| !check.is_close() && matches!(check.stage, Stage::Prompt { .. })) {
            self.decline_checked_navigation();
        }
    }

    fn decline_checked_navigation(&mut self) {
        let Some(check) = self.beforeunload.take() else { return };
        self.withdraw_leave_check(&check);
        if check.restore_stop && check.document == self.script_epoch {
            self.stop_native_page();
        }
        if !check.is_close() {
            self.apply_history_replacement();
            self.address.set(&self.location.display());
            self.failed = false;
            self.status.clear();
        }
        (self.wake)();
    }

    fn continue_checked_navigation(&mut self, check: BeforeUnload) {
        let Intent::Navigate(request) = &check.intent else {
            self.beforeunload = Some(BeforeUnload { stage: Stage::CloseReady(self.native_page_key()), ..check });
            (self.wake)();
            return;
        };
        if check.history_revision != self.inline_traversal_revision(request.kind) {
            self.beforeunload = Some(check);
            self.decline_checked_navigation();
            return;
        }
        if let Some(selection) = check.history {
            self.beforeunload = Some(BeforeUnload { stage: Stage::ValidateHistory(selection), history: None, ..check });
            self.pump_beforeunload();
            return;
        }
        let Intent::Navigate(request) = check.intent else { unreachable!() };
        self.start_checked_request(request);
        if check.password_candidate.is_some() {
            self.queue_password_offer(check.password_candidate);
        }
    }

    pub(super) fn start_checked_navigation(&mut self, request: NavigationRequest, restore_stop: bool) {
        let restore_stop = restore_stop || self.navigation_restores_stop() || self.history_traversal_restores_stop(request.kind);
        self.cancel_provisional_navigation();
        // The address bar and Home can retire a busy layout even when
        // scripting is disabled and there is no beforeunload to dispatch.
        if !self.native_navigation_pending()
            && matches!(request.kind, NavigationKind::New) && matches!(request.request, Request::Get)
            && request.link_origin.is_none() && request.form_policy.is_none()
        {
            self.preempt_native_navigation();
        }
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
            intent: Intent::Navigate(request),
            stage: if native { Stage::Waiting } else { Stage::Prompt { owner: None, offered: false } },
            history,
            history_revision,
            restore_stop,
            password_candidate: None,
        });
        if native { self.pump_beforeunload(); }
        (self.wake)();
    }

    pub(super) fn start_close_preflight(&mut self) -> Result<u64, String> {
        let restore_stop = self.navigation_restores_stop();
        self.cancel_beforeunload();
        self.resubmission = None;
        self.retire_history_selection();
        let id = self.next_confirmation.checked_add(1).ok_or("Close confirmation identity exhausted.")?;
        self.next_confirmation = id;
        let stage = if let Some(admission) = self.prepare_navigation_for_close() {
            Stage::AwaitingCloseAdmission(admission)
        } else if !self.scripts_enabled || !self.document.scripting_enabled {
            Stage::CloseReady(self.native_page_key())
        } else if self.native_page_active() {
            // Close must reach the unsaved-work check even when the page
            // is busy. Interrupt the old turn, keeping the document and
            // its beforeunload handler alive if the user elects to stay.
            self.preempt_native_navigation();
            Stage::Waiting
        } else if let Some(page) = &mut self.scripting {
            if page.dispatch_beforeunload(&mut self.document, &mut self.forms)? {
                Stage::Prompt { owner: None, offered: false }
            } else {
                Stage::CloseReady(None)
            }
        } else {
            Stage::CloseReady(None)
        };
        self.beforeunload = Some(BeforeUnload {
            id,
            document: self.script_epoch,
            intent: Intent::Close,
            stage,
            history: None,
            history_revision: None,
            restore_stop,
            password_candidate: None,
        });
        self.pump_beforeunload();
        (self.wake)();
        Ok(id)
    }

    pub(super) fn close_preflight_state(&self, id: u64) -> CloseCheck {
        let Some(check) = self.beforeunload.as_ref().filter(|check|
            check.is_close() && check.id == id && check.document == self.script_epoch) else {
            return CloseCheck::Invalid;
        };
        match check.stage {
            Stage::CloseReady(owner) if owner == self.native_page_key() && !self.native_navigation_pending() => CloseCheck::Allowed,
            Stage::CloseReady(_) => CloseCheck::Invalid,
            Stage::Prompt { owner, .. } if owner != self.native_page_key() => CloseCheck::Invalid,
            _ => CloseCheck::Pending,
        }
    }

    pub(super) fn release_close_preflight(&mut self, id: u64) {
        if self.beforeunload.as_ref().is_some_and(|check| check.is_close() && check.id == id) {
            self.decline_checked_navigation();
        }
    }

    pub(super) fn holding_close_preflight(&self) -> bool {
        self.beforeunload.as_ref().is_some_and(BeforeUnload::is_close)
    }

    pub(super) fn take_close_after_rejected_admission(&mut self, ticket: Ticket) -> Option<BeforeUnload> {
        // The worker restores the old owner before delivering a rejection.
        // Keep only the undispatched close waiting for this exact ticket.
        let owner = self.native_page_key()?;
        let check = self.beforeunload.as_ref()?;
        if !check.is_close() || check.document != self.script_epoch || owner.document != check.document
            || owner.tab != ticket.page_key.tab || owner.generation >= ticket.page_key.generation
            || !matches!(check.stage, Stage::AwaitingCloseAdmission(expected) if expected == ticket)
        {
            return None;
        }
        let mut check = self.beforeunload.take()?;
        check.stage = Stage::Waiting;
        Some(check)
    }

    pub(super) fn pump_beforeunload(&mut self) -> bool {
        if self.native_navigation_pending() {
            return false;
        }
        if let Some(BeforeUnload { stage: Stage::AwaitingCloseAdmission(ticket), .. }) = &self.beforeunload {
            // No check was dispatched on the old document. Only the exact
            // irrevocable replacement may receive this fresh close check.
            let owner = ticket.page_key;
            if owner.document != self.script_epoch || self.native_page_key() != Some(owner) {
                self.cancel_beforeunload();
                return true;
            }
            let stopped = self.native_page_stopped();
            let check = self.beforeunload.as_mut().unwrap();
            check.document = owner.document;
            check.restore_stop = stopped;
            if !self.scripts_enabled || !self.document.scripting_enabled {
                check.stage = Stage::CloseReady(Some(owner));
                return true;
            }
            check.stage = Stage::Waiting;
        }
        let Some(check) = &self.beforeunload else { return false };
        let selection = match check.stage {
            Stage::Waiting => None,
            Stage::ValidateHistory(selection) => Some(selection),
            _ => return false,
        };
        if check.document != self.script_epoch {
            // An independent address-bar GET can still run against the newly
            // committed document. A link, POST, history selection or script
            // request keeps its initiating document and cannot be retargeted.
            if selection.is_some() || !matches!(&check.intent, Intent::Navigate(request)
                if matches!(request.kind, NavigationKind::New) && request.link_origin.is_none() && !request.request.is_post()) {
                self.cancel_beforeunload();
                return true;
            }
            self.beforeunload.as_mut().unwrap().document = self.script_epoch;
        }
        let Some(owner) = self.resume_for_native_input().filter(|owner| owner.document == self.script_epoch) else {
            if self.native_page_key().is_some_and(|owner| owner.document == self.script_epoch)
                && self.native_page_busy()
            {
                return false;
            }
            self.cancel_beforeunload();
            return true;
        };
        let command = match selection {
            Some(selection) => Command::ValidateBeforeUnloadHistory(owner, selection),
            None => Command::BeforeUnload(owner),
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
        if self.native_page_key() != Some(ticket.page_key) || self.script_epoch != ticket.page_key.document {
            self.cancel_beforeunload();
            return true;
        }
        match result {
            Some(Ok(true)) if self.visibility.visible || self.holding_close_preflight() => {
                self.beforeunload.as_mut().unwrap().stage = Stage::Prompt { owner: Some(ticket.page_key), offered: false };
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
        if self.native_page_key() == Some(ticket.page_key) && self.script_epoch == ticket.page_key.document
            && target.is_some_and(|target| matches!(&check.intent, Intent::Navigate(request)
                if matches!(request.kind, NavigationKind::History(index, _) if target.index == index)
                    && target.location == request.location && target.request == request.request)
            )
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
        let id = self.beforeunload.as_ref().filter(|check| !check.is_close())?.id;
        self.offer_beforeunload_prompt(id)
    }

    pub(super) fn take_close_preflight_prompt(&mut self, id: u64) -> bool {
        self.beforeunload.as_ref().is_some_and(BeforeUnload::is_close) && self.offer_beforeunload_prompt(id).is_some()
    }

    pub(super) fn close_preflight_prompt_current(&self, id: u64) -> bool {
        self.beforeunload.as_ref().is_some_and(|check| check.is_close() && check.id == id
            && check.document == self.script_epoch
            && matches!(check.stage, Stage::Prompt { owner, offered: true } if owner == self.native_page_key()))
    }

    fn offer_beforeunload_prompt(&mut self, id: u64) -> Option<u64> {
        let check = self.beforeunload.as_ref()?;
        if check.id != id { return None; }
        let Stage::Prompt { owner, offered: false } = check.stage else { return None };
        if check.document != self.script_epoch || owner != self.native_page_key() {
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
        if accepted && (self.visibility.visible || check.is_close())
            && check.document == self.script_epoch && owner == self.native_page_key() {
            let check = self.beforeunload.take().unwrap();
            self.continue_checked_navigation(check);
        } else {
            self.decline_checked_navigation();
        }
    }
}
