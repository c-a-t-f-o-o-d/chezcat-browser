//! Browser-owned visibility and one task per admitted top-level transition.
use super::App;

pub(super) struct DocumentVisibility {
    pub(super) visible: bool,
    next: bool,
    pending: u64,
}

impl Default for DocumentVisibility {
    fn default() -> Self {
        Self { visible: true, next: true, pending: 0 }
    }
}

impl DocumentVisibility {
    fn push(&mut self, visible: bool) {
        // Successive host edges alternate, so an arbitrarily busy worker does
        // not cause the UI to allocate a queue or discard intervening edges.
        if self.pending == 0 {
            self.next = visible;
        }
        self.pending = self.pending.checked_add(1).unwrap_or_else(|| {
            self.next = visible;
            1
        });
    }

    pub(super) fn front(&self) -> Option<bool> {
        (self.pending != 0).then_some(self.next)
    }

    pub(super) fn advance(&mut self) {
        self.pending -= 1;
        self.next = !self.next;
    }

    pub(super) fn clear(&mut self) {
        self.pending = 0;
    }

    pub(super) fn resynchronize(&mut self) {
        self.clear();
        self.push(self.visible);
    }
}

impl App {
    pub(super) fn set_host_document_visibility(&mut self, visible: bool) {
        if self.visibility.visible != visible {
            self.visibility.visible = visible;
            if !visible {
                self.retire_hidden_beforeunload_prompt();
            }
            self.visibility.push(visible);
            (self.wake)();
        }
    }

    pub(super) fn poll_inline_visibility(&mut self) -> bool {
        if self.native_page_active() || self.script_jobs_paused() {
            return false;
        }
        let (Some(visible), Some(page)) = (self.visibility.front(), &mut self.scripting) else {
            return false;
        };
        self.visibility.advance();
        let outcome = page.update_document_visibility(&mut self.document, &mut self.forms, visible);
        self.apply_native_event_outcome(outcome);
        if self.visibility.front().is_some() {
            (self.wake)();
        }
        true
    }
}
