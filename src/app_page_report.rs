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

/// What an input script aims at, beside the places in the shown page.
pub(crate) struct InputNotes {
    /// For each text its node, its link, and whether a pointer in its middle
    /// meets an element around it.
    pub(super) texts: Vec<(usize, Option<String>, bool)>,
    /// Each drawn control with its name and its value.
    pub(super) controls: Vec<(usize, Option<String>, Option<String>)>,
}

wire!(struct InputNotes { texts, controls });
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

impl InputNotes {
    pub(super) fn of(page: &ViewportLayout, document: &crate::html::Document, forms: &crate::forms::Forms) -> Self {
        let links: Vec<&str> = page.link_targets().collect();
        Self {
            texts: page.runs.iter().map(|run| {
                let hit = page.element_node_at(run.x + (run.width() / 2).max(1), run.y + (run.height() / 2).max(1));
                (run.node, run.link.and_then(|index| links.get(index)).map(|link| (*link).to_owned()), hit.is_some_and(|hit| document.nodes.ancestors(run.node).any(|node| node == hit)))
            }).collect(),
            controls: page.controls.iter().map(|place| (place.node, document.attr(place.node, "name").map(str::to_owned),
                forms.controls.get(&place.node).map(|control| control.value.text()))).collect(),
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

    /// The timers run for so long, or until none is left, and rest again.
    pub(crate) fn run_page_timers(&mut self, time: std::time::Duration) {
        if time.is_zero() { return; }
        self.rest_page_timers(false);
        self.wait_for_script_timers(time);
        self.rest_page_timers(true);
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
