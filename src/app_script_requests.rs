//! App integration for the shared asynchronous script request worker.
use super::*;
use crate::script_request_core::{Completion, Delivery, Failure, Worker};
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
            let Some(request) = page.take_native_request() else {
                break;
            };
            let (used, limit) = page.native_request_storage();
            changed |= self.submit_page_network_request(request, used, limit);
        }
        changed
    }

    pub(super) fn submit_page_network_request(
        &mut self, request: std::sync::Arc<crate::script_request_core::Request>,
        used: std::sync::Arc<std::sync::atomic::AtomicUsize>, limit: usize,
    ) -> bool {
            if request.cancel.load(std::sync::atomic::Ordering::Acquire) { return false; }
            if self.script_requests.is_none() {
                match Worker::new(
                    self.wake.clone(),
                    self.trust.clone(),
                    self.cookies.clone(),
                    used,
                    limit,
                ) {
                    Ok(worker) => self.script_requests = Some(worker),
                    Err(error) => {
                        self.events
                            .push(format!("Script request worker refused: {error}"));
                        self.finish_native_script_request(Completion {
                            epoch: self.script_epoch,
                            request,
                            delivery: Delivery::Finished(Err(Failure::Storage), None),
                        });
                        return true;
                    }
                }
            }
            let result = self.script_requests.as_ref().unwrap().submit(
                self.script_epoch,
                request.clone(),
                std::sync::Arc::new(crate::blocking::Policy::new(
                    &self.profile.data().settings.blocking,
                )),
                self.resource_network.clone(),
            );
            if let Err(error) = result {
                self.events
                    .push(format!("Script request queue refused: {error}"));
                self.finish_native_script_request(Completion {
                    epoch: self.script_epoch,
                    request,
                    delivery: Delivery::Finished(Err(Failure::Storage), None),
                });
            }
        true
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
        self.finish_native_script_request(completion);
        true
    }
    fn finish_native_script_request(&mut self, completion: Completion) {
        if let Some(page_key) = self.native_page_key() {
            self.queue_native_completion(page_worker::Command::NetworkResult(page_key, completion));
            return;
        }
        let Some(page) = &mut self.scripting else {
            return;
        };
        let outcome = page.complete_native_request(&mut self.document, &mut self.forms, completion);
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
