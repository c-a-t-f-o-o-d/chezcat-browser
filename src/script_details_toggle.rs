//! Coalesced DOM-manipulation tasks for connected HTML disclosures.
use super::*;
use std::collections::VecDeque;

#[derive(Clone, Copy)]
pub(super) struct ToggleTask {
    pub(super) node: usize,
    pub(super) old_open: bool,
    pub(super) new_open: bool,
    queued: Instant,
}

#[derive(Default)]
pub(super) struct ToggleTasks(VecDeque<ToggleTask>);

impl ToggleTasks {
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.0.front().map(|task| task.queued)
    }

    fn retained_bytes(&self) -> usize {
        self.0.capacity() * size_of::<ToggleTask>()
    }
}

pub(super) struct PreparedToggle {
    task: ToggleTask,
    previous: Option<usize>,
    replacement: Option<VecDeque<ToggleTask>>,
    pub(super) backing: usize,
}

impl State {
    pub(super) fn prepare_details_toggle(
        &mut self, node: usize, old_open: bool, new_open: bool, available: usize,
    ) -> Result<PreparedToggle, String> {
        let len = self.details_toggles.0.len();
        self.work(len.saturating_add(1))?;
        let previous = self.details_toggles.0.iter().position(|task| task.node == node);
        let old_open = previous.map_or(old_open, |index| self.details_toggles.0[index].old_open);
        let task = ToggleTask { node, old_open, new_open, queued: Instant::now() };
        let mut replacement = None;
        let mut backing = 0;
        if let Some(index) = previous {
            self.copies(index.min(len - index - 1) * size_of::<ToggleTask>())?;
        } else if len == self.details_toggles.0.capacity() {
            let count = len.checked_add(1).ok_or("Details toggle queue size overflow.")?;
            let slot = size_of::<ToggleTask>();
            let retained = self.details_toggles.retained_bytes();
            let slots = available / slot;
            if slots == 0 {
                return Err("Details toggle queue retained allowance exhausted.".into());
            }
            self.copies(len.saturating_mul(slot))?;
            let desired = len.saturating_mul(2).min(len.saturating_add(slots)).max(count);
            let mut queue = VecDeque::new();
            queue.try_reserve_exact(desired).map_err(|_| "Could not reserve details toggle tasks.")?;
            backing = queue.capacity().checked_mul(slot).and_then(|bytes| bytes.checked_sub(retained))
                .filter(|bytes| *bytes <= available)
                .ok_or("Details toggle queue allocation exceeds the retained allowance.")?;
            replacement = Some(queue);
        }
        self.copies(size_of::<ToggleTask>())?;
        Ok(PreparedToggle { task, previous, replacement, backing })
    }

    pub(super) fn commit_details_toggle(&mut self, plan: PreparedToggle) {
        if let Some(mut queue) = plan.replacement {
            queue.append(&mut self.details_toggles.0);
            self.details_toggles.0 = queue;
        }
        if let Some(index) = plan.previous {
            self.details_toggles.0.remove(index);
        }
        // A replacement goes to the tail, even when its final and initial
        // states agree. The original old state is preserved during preparation.
        self.details_toggles.0.push_back(plan.task);
    }
}

impl Page {
    pub(crate) fn clear_details_toggles(&mut self) {
        let queue = std::mem::take(&mut self.state.details_toggles);
        self.state.retained -= queue.retained_bytes();
    }

    pub(super) fn poll_details_toggle(&mut self, doc: &mut Document, forms: &mut Forms) -> Option<Outcome> {
        if self.state.retiring || self.execution_interrupted() {
            return None;
        }
        let task = self.state.details_toggles.0.pop_front()?;
        if self.state.details_toggles.0.is_empty() {
            self.clear_details_toggles();
        }
        self.begin_job();
        let before = self.state.errors;
        self.dispatch_retained_event(doc, forms, "toggle", |bridge| bridge.begin_trusted_details_toggle(task));
        Some(Outcome {
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
            ..Outcome::default()
        })
    }
}

pub(super) fn event_getter(method: &str) -> Option<&'static str> {
    match method {
        "\0ToggleEvent.get.oldState" => Some("oldState"),
        "\0ToggleEvent.get.newState" => Some("newState"),
        "\0ToggleEvent.get.source" => Some("source"),
        _ => None,
    }
}

#[cfg(test)]
#[path = "script_details_toggle_tests.rs"]
mod tests;
