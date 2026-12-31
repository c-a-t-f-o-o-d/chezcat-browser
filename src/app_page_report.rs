//! What a page tells for the modes without a window, which cannot look into it:
//! when it goes on by itself, and its part of an activity report.
use super::*;
use crate::layout::ViewportLayout;
use crate::wire::wire;
#[cfg(test)]
use crate::wire::Pick;

/// The part of an activity report that only the page knows.
pub(crate) struct PageNotes {
    /// What is wrong with its style sheets.
    pub(super) sheets: Vec<String>,
    pub(super) opacity: OpacityNotes,
    /// The areas of links in the visible part.
    pub(super) link_regions: usize,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct OpacityNotes {
    pub(super) root: bool,
    pub(super) unsupported: bool,
    pub(super) refused: bool,
}

wire!(struct PageNotes { sheets, opacity, link_regions });
wire!(struct OpacityNotes { root, unsupported, refused });

impl OpacityNotes {
    pub(super) fn of(page: &ViewportLayout, refused: bool) -> Self {
        Self {
            root: page.opacity_root_background_unsupported,
            unsupported: page.opacity_unsupported,
            refused: refused || page.opacity_unavailable,
        }
    }
}

/// When the page goes on by itself. An answer that it waits for can come at any
/// time, so that is now.
pub(super) fn next_turn(scripting: Option<&crate::scripting::Page>) -> Option<std::time::Instant> {
    let page = scripting?;
    if page.has_native_script_requests() || page.has_host_tasks() { return Some(std::time::Instant::now()); }
    page.next_queued_timer_deadline()
}

impl App {
    pub(super) fn page_notes(&self) -> Option<&PageNotes> { self.native_page_frame()?.notes.as_ref() }

    /// The status counts the script errors of a page elsewhere.
    pub(crate) fn show_page_errors(&mut self) {
        let Some(frame) = self.native_page_frame() else { return };
        if self.failed || frame.start_failure.is_some() { return; }
        self.count_script_errors(frame.script_errors);
    }

    /// Without this, a slow computer would show a page with more timers done.
    pub(crate) fn rest_page_timers(&mut self, rest: bool) {
        self.timers_rest = rest;
        self.settle_page_leave();
    }

    /// A script can start a timer without a change of the picture. So the page
    /// paints once more, and tells with that frame what it still waits for.
    pub(crate) fn ask_for_next_turn(&mut self, deadline: std::time::Instant) -> Option<std::time::Instant> {
        if !self.request_native_presentation() { return None; }
        while self.is_loading() {
            if std::time::Instant::now() >= deadline { return None; }
            if !(self.poll_load() | self.poll_page_timer()) { std::thread::sleep(std::time::Duration::from_millis(1)); }
        }
        self.native_page_frame()?.next_turn
    }
}

#[cfg(test)]
impl App {
    /// The page of the tab that this App gets runs in a real page process.
    pub(crate) fn test_page_elsewhere(&self) { crate::loader::page_process::lines::move_pages(self.page_side); }
}
