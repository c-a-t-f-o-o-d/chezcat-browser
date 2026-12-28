//! App integration for the shared asynchronous script request worker.
use super::*;
use crate::script_request_core::{TransferNews, TransferOrder, Worker};
impl App {
    pub(super) fn process_native_script_requests(&mut self) -> bool {
        if self.script_jobs_paused() || self.native_page_stopped() {
            return false;
        }
        let mut changed = false;
        let count = self
            .scripting
            .as_ref()
            .map_or(0, |page| page.native_request_pending_count());
        for _ in 0..count {
            let Some(page) = &mut self.scripting else {
                break;
            };
            let Some(order) = page.take_transfer_order() else {
                break;
            };
            changed |= self.submit_page_network_request(order);
        }
        changed
    }

    /// Send a request of the page. The window counts it with its replies in
    /// an allowance of its own.
    pub(super) fn submit_page_network_request(&mut self, order: TransferOrder) -> bool {
        let number = order.number;
        if self.script_requests.is_none() {
            match Worker::new(self.wake.clone(), self.trust.clone(), self.cookies.clone(),
                Default::default(), order.storage_limit) {
                Ok(worker) => self.script_requests = Some(worker.of(self.page_side)),
                Err(error) => {
                    self.events.push(format!("Script request worker refused: {error}"));
                    self.finish_page_transfer(TransferNews::refused(number));
                    return true;
                }
            }
        }
        let transfers = self.page_transfers();
        let worker = self.script_requests.as_ref().unwrap();
        let result = match worker.admit(order, &transfers) {
            // The page gave it up while it was on its way.
            Ok(request) if request.cancel.load(std::sync::atomic::Ordering::Acquire) => return false,
            Ok(request) => worker.submit(self.script_epoch, request,
                std::sync::Arc::new(crate::blocking::Policy::new(&self.profile.data().settings.blocking)),
                self.resource_network.clone()),
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            self.events.push(format!("Script request queue refused: {error}"));
            self.finish_page_transfer(TransferNews::refused(number));
        }
        true
    }

    /// Where the page reaches its requests by number.
    pub(super) fn page_transfers(&self) -> std::sync::Arc<crate::script_request_core::Transfers> {
        self.native_page.transfers()
            .or_else(|| self.scripting.as_ref().map(|page| page.transfers().window()))
            .unwrap_or_default()
    }

    fn native_script_results_paused(&self) -> bool {
        self.native_page_completion_pending() || self.script_jobs_paused() || self.native_page_stopped()
    }

    pub(super) fn native_script_result_ready(&self) -> bool {
        !self.native_script_results_paused()
            && (self.script_requests.as_ref().is_some_and(Worker::has_completed)
                || self.scripting.as_ref().and_then(crate::scripting::Page::next_fetch_body_read).is_some())
    }

    pub(super) fn poll_native_script_requests(&mut self) -> bool {
        if self.native_script_results_paused() {
            return false;
        }
        let Some(completion) = self.script_requests.as_ref().and_then(Worker::poll) else {
            let Some(page) = &mut self.scripting else { return false };
            let Some(generation) = page.next_fetch_body_read() else { return false };
            let Some(outcome) = page.complete_fetch_body_read(&mut self.document, &mut self.forms, generation) else { return false };
            self.apply_network_script_outcome(outcome);
            return true;
        };
        if completion.epoch != self.script_epoch {
            return false;
        }
        self.finish_page_transfer(completion.into());
        true
    }
    fn finish_page_transfer(&mut self, news: TransferNews) {
        if let Some(page_key) = self.native_page_key() {
            self.queue_native_completion(page_worker::Command::NetworkResult(page_key, news));
            return;
        }
        let Some(page) = &mut self.scripting else {
            return;
        };
        let outcome = page.complete_transfer(&mut self.document, &mut self.forms, news);
        self.apply_network_script_outcome(outcome);
    }

    fn apply_network_script_outcome(&mut self, outcome: crate::scripting::Outcome) {
        self.apply_history_replacement();
        if outcome.layout_changed {
            self.reflow();
        }
        self.apply_script_scroll();
        self.validate_control_focus();
        self.sync_editors();
        self.show_script_errors();
    }
}
