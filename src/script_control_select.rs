//! Native select-all for admitted form editors, with user-interaction tasks.
use super::*;
use std::collections::VecDeque;
pub(super) const INPUT: &str = "\0HTMLInputElement.select";
pub(super) const AREA: &str = "\0HTMLTextAreaElement.select";
pub(super) fn interface(method: &str) -> Option<&'static str> {
    match method { INPUT => Some("HTMLInputElement"), AREA => Some("HTMLTextAreaElement"), _ => None }
}
#[derive(Default)]
pub(super) struct SelectTasks(VecDeque<(usize, Instant)>);
impl SelectTasks {
    pub(super) fn deadline(&self) -> Option<Instant> { self.0.front().map(|task| task.1) }
    fn bytes(&self) -> usize { self.0.capacity() * size_of::<(usize, Instant)>() }
}
impl Bridge<'_> {
    pub(super) fn control_select_class(&self, object: u32) -> Option<&'static str> {
        self.concrete_html_interface(object).or_else(|| self.inert_interface(object))
            .filter(|name| matches!(*name, "HTMLInputElement" | "HTMLTextAreaElement"))
    }
    pub(super) fn control_select_member(&self, object: u32, property: &str) -> bool {
        property == "select" && self.control_select_class(object).is_some()
    }
    pub(super) fn validate_control_select(&self, object: u32, method: &str) -> Result<(), (&'static str, String)> {
        if self.control_select_class(object) != interface(method) || interface(method).is_none() {
            return Err(("TypeError", "select requires its genuine form-control interface.".into()));
        }
        self.native_node_access(object)?;
        if self.is_frame_handle(object) || self.inert_interface(object).is_some() {
            return Err(("NotSupportedError", "This form control has no admitted native selection backend.".into()));
        }
        Ok(())
    }
    pub(super) fn select_control(&mut self, object: u32, method: &str) -> Result<Value, String> {
        self.validate_control_select(object, method).map_err(|(_, reason)| reason)?;
        self.state.work(1)?;
        script_text_content::deadline(self.state)?;
        let node = self.node(object)?;
        let Some(control) = self.forms.controls.get(&node) else {
            // An untouched fresh INPUT is empty, so has no selectable text.
            if method == INPUT && self.fresh_text_input(node) { return Ok(Value::Undefined); }
            return Err("Control selection requires an admitted native editor.".into());
        };
        if !matches!(control.kind, Kind::Text | Kind::TextArea) { return Ok(Value::Undefined); }
        let end = control.value.chars.len();
        self.state.work(end)?;
        if end == 0 || control.value.anchor == 0 && control.value.cursor == end { return Ok(Value::Undefined); }
        let queue = &self.state.control_selects.0;
        let len = queue.len();
        let capacity = queue.capacity();
        let slot = size_of::<(usize, Instant)>();
        self.state.copies(slot)?;
        let mut replacement = None;
        let mut backing = 0;
        if len == capacity {
            let available = self.state.retained_limit.saturating_sub(self.state.retained);
            let slots = available / slot;
            if slots == 0 { return Err("Control select task retained allowance exhausted.".into()); }
            self.state.copies(len.saturating_mul(slot))?;
            let desired = capacity.saturating_mul(2).min(capacity.saturating_add(slots)).max(len + 1);
            let mut queue = VecDeque::new();
            queue.try_reserve_exact(desired).map_err(|_| "Cannot reserve control select tasks.")?;
            backing = queue.capacity().checked_mul(slot)
                .and_then(|bytes| bytes.checked_sub(self.state.control_selects.bytes()))
                .filter(|bytes| *bytes <= available).ok_or("Control select task allocation exceeds its retained allowance.")?;
            replacement = Some(queue);
        }
        script_text_content::deadline(self.state)?;
        self.state.replace_bytes(0, backing)?;
        // No fallible operation follows publication of the editor/queue pair.
        if let Some(mut queue) = replacement {
            queue.append(&mut self.state.control_selects.0);
            self.state.control_selects.0 = queue;
        }
        let control = self.forms.controls.get_mut(&node).unwrap();
        control.value.select_all();
        self.state.control_selects.0.push_back((node, Instant::now()));
        self.state.layout_changed();
        Ok(Value::Undefined)
    }
}
impl Page {
    pub(crate) fn clear_control_selects(&mut self) {
        let queue = std::mem::take(&mut self.state.control_selects);
        self.state.retained -= queue.bytes();
    }
    pub(super) fn poll_control_select(&mut self, doc: &mut Document, forms: &mut Forms) -> Option<Outcome> {
        if self.state.retiring || self.execution_interrupted() { return None; }
        let (node, _) = self.state.control_selects.0.pop_front()?;
        if self.state.control_selects.0.is_empty() { self.clear_control_selects(); }
        self.begin_job();
        let before = self.state.errors;
        self.dispatch_composed_status(doc, forms, node_handle(node), "select", false, true, false, None, None, None);
        Some(Outcome { layout_changed: std::mem::take(&mut self.state.changed), errors: self.state.errors.saturating_sub(before), ..Outcome::default() })
    }
}

#[cfg(test)]
#[path = "script_control_select_tests.rs"]
mod tests;
