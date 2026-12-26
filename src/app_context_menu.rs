//! Browser-owned page commands. A native popup retains this snapshot, never a
//! reference to a page or a newly selected tab across its modal message loop.
use super::*;
use super::anchor::AnchorContextOrigin;
use crate::session_history::Traversal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PageCommand { Back, Forward, Reload, Stop, ViewSource }

pub(crate) struct PageContext {
    origin: AnchorContextOrigin,
    document: u64,
    location: Location,
    worker: Option<page_worker::PageKey>,
    back: Option<Traversal>,
    forward: Option<Traversal>,
    loading: bool,
}

impl PageContext {
    pub(crate) fn entries(&self) -> Vec<(PageCommand, bool)> {
        let mut entries = vec![
            (PageCommand::Back, self.back.is_some()),
            (PageCommand::Forward, self.forward.is_some()),
            (PageCommand::Reload, true),
        ];
        if self.loading { entries.push((PageCommand::Stop, true)); }
        entries.push((PageCommand::ViewSource, true));
        entries
    }
}

impl App {
    pub(crate) fn page_context_from_origin(&self, origin: AnchorContextOrigin, x: i32, y: i32, loading: bool) -> Option<PageContext> {
        if !self.anchor_context_origin_valid(&origin) || self.view != View::Page
            || self.menu || self.browser_panel.is_some() || self.downloads_open()
            || self.bookmark_popup_open() || self.select_popup.is_some()
            || x < 0 || x >= self.width || y < self.content_top() || y >= self.content_bottom()
            || (x >= self.width - 12 && self.max_scroll() != 0)
            || self.scripting.as_ref().is_some_and(|page| page.has_navigation_request()) {
            return None;
        }
        // During a scroll the previous frame or its shifted preview may be
        // visible. Only offer browser commands on background common to both.
        let (viewport, scroll) = self.displayed_pointer_layout(y)?;
        let frame = self.native_page_frame();
        let over_target = |offset| {
            let page_y = y - self.content_top() + offset;
            viewport.link_at(x, page_y).is_some() || viewport.control_at(x, page_y).is_some()
                || frame.and_then(|frame| frame.media_controls)
                    .is_some_and(|node| viewport.element_node_at(x, page_y) == Some(node))
        };
        if over_target(scroll) || frame.is_some_and(|frame| frame.scroll != scroll && over_target(frame.scroll))
            || self.media_hit(x, y).is_some() {
            return None;
        }
        let history = self.history_controls();
        Some(PageContext { origin, document: self.script_epoch, location: self.location.clone(),
            worker: self.native_page_key(), back: history.select(-1), forward: history.select(1),
            loading })
    }

    pub(crate) fn run_page_context(&mut self, context: PageContext, command: PageCommand) -> bool {
        if !self.anchor_context_origin_valid(&context.origin) || self.script_epoch != context.document
            || self.location != context.location || self.native_page_key() != context.worker
            || self.view != View::Page || self.menu || self.browser_panel.is_some()
            || self.downloads_open() || self.bookmark_popup_open() || self.select_popup.is_some() {
            return false;
        }
        match command {
            PageCommand::Back | PageCommand::Forward => {
                let selection = if command == PageCommand::Back { context.back } else { context.forward };
                let Some(selection) = selection.filter(|selection| selection.resolve(self.history_controls()).is_some()) else {
                    return false;
                };
                self.apply_history_traversal(selection);
            },
            PageCommand::Reload => self.reload(),
            PageCommand::Stop if context.loading && self.is_navigation_loading() => {
                self.invalidate_platform_requests();
                self.stop_loading();
            },
            PageCommand::Stop => return false,
            PageCommand::ViewSource => {
                self.invalidate_platform_requests();
                self.show_source();
            },
        }
        true
    }
}
