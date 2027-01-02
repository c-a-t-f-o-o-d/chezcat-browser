//! Native pointer state from the displayed renderer, never synthetic DOM events.
use super::*;
impl App {
    pub(super) fn displayed_pointer_layout(&self, y: i32) -> Option<(&dyn ShownContent, i32)> {
        if self.native_page_active() {
            // Passive hints follow visible pixels while a newer input revision is pending.
            let frame = self.native_page_frame()?;
            if let Some((top, bottom, shift)) = self.native_scroll_preview(frame) {
                // The exposed strip has no pixels from the previous viewport.
                if !(top..bottom).contains(&y.saturating_add(shift)) { return None; }
                return Some((&frame.shown, frame.scroll + shift));
            }
            (!frame.paint_refused).then_some((&frame.shown as &dyn ShownContent, frame.scroll))
        } else {
            Some((&*self.page, self.scroll))
        }
    }
    pub(super) fn content_hover_link(&self, x: i32, y: i32) -> Option<&str> {
        if x < 0 || x >= self.width - 12 || y < self.content_top() || y >= self.content_bottom() {
            return None;
        }
        let (page, scroll) = self.displayed_pointer_layout(y)?;
        page.link_at(x, y - self.content_top() + scroll)
    }
    pub(super) fn content_wants_hand(&self, x: i32, y: i32) -> bool {
        if x < 0 || x >= self.width - 12 || y < self.content_top() || y >= self.content_bottom() {
            return false;
        }
        let Some((page, scroll)) = self.displayed_pointer_layout(y) else { return false };
        let page_y = y - self.content_top() + scroll;
        if self.view == View::Page {
            if let Some(node) = page.control_at(x, page_y) {
                return if self.native_page_active() {
                    self.native_page_frame().is_some_and(|frame| frame.hand_controls.contains(&node))
                } else {
                    self.forms.controls.get(&node).is_some_and(control_wants_hand)
                };
            }
        }
        page.link_at(x, page_y).is_some()
    }
    /// The place of the pointer, if it is on the page and nothing of the
    /// browser lies above.
    pub(super) fn content_pointer(&self) -> Option<(i32, i32)> {
        let (x, y) = self.hover_point?;
        if self.view != View::Page
            || self.alternate.is_some()
            || self.menu
            || self.chrome.pressed.is_some()
            || self.browser_panel.is_some()
            || self.select_popup.is_some()
            || self.downloads_open()
            || self.bookmark_popup_open()
            || self.bookmark_drag_active()
            || x < 0
            || x >= self.width - 12
            || y < self.content_top()
            || y >= self.content_bottom()
        {
            return None;
        }
        Some((x, y))
    }
    fn native_hover_target(&self) -> Option<usize> {
        let (x, y) = self.content_pointer()?;
        let page: &dyn ShownContent = if self.native_page_active() {
            &self.native_input_frame()?.shown
        } else {
            &*self.page
        };
        page
            .element_node_at(x, y - self.content_top() + self.scroll)
            .or(page.root())
    }
    fn set_native_hover(&mut self, next: Option<usize>) -> bool {
        if self.native_page_active() {
            return self.native_content_hover(next);
        }
        if self.document.native_hover.get() == next {
            return false;
        }
        self.document.native_hover.set(next);
        if !self.page.has_hover_styles {
            return false;
        }
        let previous = self.hover_reflow_active;
        self.hover_reflow_active = true;
        self.reflow_preserving_drag();
        self.hover_reflow_active = previous;
        true
    }
    pub(super) fn refresh_native_hover(&mut self) -> bool {
        if self.hover_reflow_active {
            return false;
        }
        let next = self.native_hover_target();
        self.set_native_hover(next)
    }
    pub(super) fn clear_native_hover(&mut self) -> bool {
        self.hover_point = None;
        let hint = self.note_pointer_hint();
        self.set_native_hover(None) || hint
    }
    pub fn pointer_move(&mut self, x: i32, y: i32, dragging: bool) -> bool {
        self.hover_point = Some((x, y));
        let changed = self.refresh_native_hover();
        let hint = self.note_pointer_hint();
        self.pointer_move_impl(x, y, dragging) || changed || hint
    }
    pub fn pointer_down(&mut self, x: i32, y: i32, shift: bool) -> PlatformAction {
        self.hover_point = Some((x, y));
        self.refresh_native_hover();
        let before = self.counted_press();
        let action = self.pointer_down_impl(x, y, shift);
        // A press on something else, as a button, ends the series.
        if self.counted_press() == before { self.end_series(); }
        action
    }
    pub fn pointer_up(&mut self, x: i32, y: i32) -> PlatformAction {
        self.hover_point = Some((x, y));
        self.refresh_native_hover();
        self.pointer_up_impl(x, y)
    }
}

pub(super) fn control_wants_hand(control: &crate::forms::Control) -> bool {
    control.focusable() && !matches!(control.kind, Kind::Text | Kind::TextArea)
}
