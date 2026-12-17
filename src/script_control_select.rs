//! Native select-all for admitted form editors, with user-interaction tasks.
use super::*;
use std::collections::VecDeque;
pub(super) const INPUT: &str = "\0HTMLInputElement.select";
pub(super) const AREA: &str = "\0HTMLTextAreaElement.select";
pub(super) const INPUT_RANGE: &str = "\0HTMLInputElement.setSelectionRange";
pub(super) const AREA_RANGE: &str = "\0HTMLTextAreaElement.setSelectionRange";
pub(super) fn range_method(method: &str) -> bool { matches!(method, INPUT_RANGE | AREA_RANGE) }
fn unsigned_long(value: &Value) -> Result<usize, (Option<&'static str>, String)> {
    let Value::Number(value) = value else { return Err((None, "Control range requires converted numeric arguments.".into())); };
    Ok(if !value.is_finite() || *value == 0.0 { 0 } else { value.trunc().rem_euclid(4294967296.0) as usize })
}

pub(super) fn interface(method: &str) -> Option<&'static str> {
    match method { INPUT | INPUT_RANGE => Some("HTMLInputElement"), AREA | AREA_RANGE => Some("HTMLTextAreaElement"), _ => None }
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
        matches!(property, "select" | "setSelectionRange") && self.control_select_class(object).is_some()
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
        if range_method(method) { return Err("Range selection requires its converted native range operation.".into()); }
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
        self.commit_control_selection(node, 0, end)
    }
    // Both public operations admit the complete queue/editor update before
    // changing either. No shared Editor representation or signature changes.
    fn commit_control_selection(&mut self, node: usize, anchor: usize, cursor: usize) -> Result<Value, String> {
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
        control.value.anchor = anchor;
        control.value.cursor = cursor;
        self.state.control_selects.0.push_back((node, Instant::now()));
        self.state.layout_changed();
        Ok(Value::Undefined)
    }

    // Attribute writes share the same admitted native range/event commit.
    // Runtime numeric conversion must finish before this host entry is called.
    pub(super) fn control_endpoint(&mut self, object: u32, property: &str, value: &Value) -> Result<Value, (Option<&'static str>, String)> {
        let method = match self.control_select_class(object) {
            Some("HTMLInputElement") => INPUT_RANGE,
            Some("HTMLTextAreaElement") => AREA_RANGE,
            _ => return Err((Some("TypeError"), "Selection endpoints require a genuine form control.".into())),
        };
        self.validate_control_select(object, method).map_err(|(kind, text)| (Some(kind), text))?;
        let offset = unsigned_long(value)?;
        let node = self.node(object).map_err(|text| (None, text))?;
        let (start, end, backward) = if let Some(control) = self.forms.controls.get(&node) {
            self.state.work(control.value.chars.len().saturating_mul(2)).map_err(|text| (None, text))?;
            let range = control.value.range();
            let start: usize = control.value.chars[..range.start].iter().map(|ch|ch.len_utf16()).sum();
            let end: usize = control.value.chars[..range.end].iter().map(|ch|ch.len_utf16()).sum();
            (start, end, control.value.anchor > control.value.cursor)
        } else { (0, 0, false) };
        let (start, end) = match property {
            "selectionStart" => (offset, end.max(offset)),
            "selectionEnd" => (start, offset),
            _ => return Err((None, "Unknown selection endpoint.".into())),
        };
        self.control_range(object, method, &[Value::Number(start as f64), Value::Number(end as f64),
            Value::String(if backward { "backward" } else { "forward" }.into())])
    }

    // Windows selection direction denotes the active caret end. The existing
    // scalar editor represents forward/backward nonempty ranges directly;
    // Windows maps none (and invalid strings) to forward, not separate state.
    fn control_direction(&mut self, object: u32, method: &str, args: &[Value]) -> Result<Value, (Option<&'static str>, String)> {
        let (range, setter) = match method {
            "\0HTMLInputElement.get.selectionDirection" => (INPUT_RANGE,false),
            "\0HTMLInputElement.set.selectionDirection" => (INPUT_RANGE,true),
            "\0HTMLTextAreaElement.get.selectionDirection" => (AREA_RANGE,false),
            "\0HTMLTextAreaElement.set.selectionDirection" => (AREA_RANGE,true),
            _ => return Err((None,"Unknown native selection direction operation.".into())),
        };
        self.validate_control_select(object,range).map_err(|(kind,text)|(Some(kind),text))?;
        self.state.work(1).map_err(|text|(None,text))?;
        script_text_content::deadline(self.state).map_err(|text|(None,text))?;
        let node=self.node(object).map_err(|text|(None,text))?;
        if range==INPUT_RANGE && (forms::input_kind(self.doc.attr(node,"type").unwrap_or(""))!=Kind::Text
            || self.doc.attr(node,"type").is_some_and(|v|v.eq_ignore_ascii_case("email"))) {
            return if setter { Err((Some("InvalidStateError"),"This input state has no text selection direction.".into())) } else { Ok(Value::Null) };
        }
        let control=self.forms.controls.get(&node);
        if !setter {
            let backward=if let Some(control)=control { control.value.anchor>control.value.cursor }
                else if range==INPUT_RANGE && self.fresh_text_input(node) { false }
                else { return Err((Some("NotSupportedError"),"Control direction requires an admitted native editor.".into())); };
            let direction=if backward {"backward"} else {"forward"};
            self.state.copies(direction.len()).map_err(|text|(None,text))?;
            return Ok(Value::String(direction.into()));
        }
        let backward=match args.first() {
            Some(Value::String(value))=>value=="backward",
            Some(Value::StringUnits(value))=>value.iter().copied().eq("backward".encode_utf16()),
            _=>return Err((None,"Native direction setter requires a converted DOMString.".into())),
        };
        let (start,end)=if let Some(control)=control {
            self.state.work(control.value.chars.len().saturating_mul(2)).map_err(|text|(None,text))?;
            let range=control.value.range();
            (control.value.chars[..range.start].iter().map(|ch|ch.len_utf16()).sum::<usize>(),
             control.value.chars[..range.end].iter().map(|ch|ch.len_utf16()).sum::<usize>())
        } else { (0,0) };
        self.control_range(object,range,&[Value::Number(start as f64),Value::Number(end as f64),
            Value::String(if backward {"backward"} else {"forward"}.into())])
    }

    pub(super) fn control_range(&mut self, object: u32, method: &str, args: &[Value]) -> Result<Value, (Option<&'static str>, String)> {
        if matches!(method,"\0HTMLInputElement.get.selectionDirection"|"\0HTMLInputElement.set.selectionDirection"
            |"\0HTMLTextAreaElement.get.selectionDirection"|"\0HTMLTextAreaElement.set.selectionDirection") {
            return self.control_direction(object,method,args);
        }
        let endpoint = match method {
            "\0HTMLInputElement.set.selectionStart" => Some((INPUT_RANGE,"selectionStart")),
            "\0HTMLInputElement.set.selectionEnd" => Some((INPUT_RANGE,"selectionEnd")),
            "\0HTMLTextAreaElement.set.selectionStart" => Some((AREA_RANGE,"selectionStart")),
            "\0HTMLTextAreaElement.set.selectionEnd" => Some((AREA_RANGE,"selectionEnd")),
            _ => None,
        };
        if let Some((range,property)) = endpoint {
            self.validate_control_select(object,range).map_err(|(kind,text)|(Some(kind),text))?;
            return self.control_endpoint(object,property,args.first().ok_or_else(||(None,"Selection endpoint requires a converted value.".into()))?);
        }
        self.validate_control_select(object, method).map_err(|(kind, text)| (Some(kind), text))?;
        self.state.work(1).map_err(|text| (None, text))?;
        script_text_content::deadline(self.state).map_err(|text| (None, text))?;
        let node = self.node(object).map_err(|text| (None, text))?;
        if method == INPUT_RANGE && (forms::input_kind(self.doc.attr(node,"type").unwrap_or("")) != Kind::Text
            || self.doc.attr(node,"type").is_some_and(|kind|kind.eq_ignore_ascii_case("email"))) {
            return Err((Some("InvalidStateError"), "This input state has no text selection range.".into()));
        }
        if args.len() < 2 { return Err((Some("TypeError"), "setSelectionRange requires two arguments.".into())); }
        let start = unsigned_long(&args[0])?;
        let end = unsigned_long(&args[1])?;
        // DOMString conversion has already run in argument order. Unpaired
        // surrogate direction strings simply fail to match, like any other word.
        let backward = match args.get(2) {
            Some(Value::String(direction)) => direction == "backward",
            Some(Value::StringUnits(direction)) => direction.iter().copied().eq("backward".encode_utf16()),
            _ => false,
        };
        let Some(control) = self.forms.controls.get(&node) else {
            if method == INPUT_RANGE && self.fresh_text_input(node) && !backward { return Ok(Value::Undefined); }
            return Err((Some("NotSupportedError"), "Control range requires an admitted native editor.".into()));
        };
        if !matches!(control.kind, Kind::Text | Kind::TextArea) {
            return Err((Some("InvalidStateError"), "This control has no text selection range.".into()));
        }
        // One complete UTF-16 length scan and one boundary scan. Charge both,
        // including failing split-surrogate requests, before examining contents.
        self.state.work(control.value.chars.len().saturating_mul(2)).map_err(|text| (None, text))?;
        let total: usize = control.value.chars.iter().map(|ch|ch.len_utf16()).sum();
        let end = end.min(total);
        let start = start.min(end);
        let (mut a, mut b, mut units) = (None, None, 0);
        for index in 0..=control.value.chars.len() {
            if units == start { a = Some(index); }
            if units == end { b = Some(index); break; }
            if units > end || index == control.value.chars.len() { break; }
            units += control.value.chars[index].len_utf16();
        }
        let (Some(start), Some(end)) = (a, b) else {
            return Err((Some("NotSupportedError"), "Native scalar editors cannot select a boundary inside a UTF-16 surrogate pair.".into()));
        };
        // Equal anchor/cursor positions cannot retain a backward direction.
        // Refuse rather than silently losing a direction change/select event.
        if backward && start == end {
            return Err((Some("NotSupportedError"), "Native scalar editors cannot retain a collapsed backward selection direction.".into()));
        }
        script_text_content::deadline(self.state).map_err(|text| (None, text))?;
        let (anchor, cursor) = if backward { (end, start) } else { (start, end) };
        if control.value.anchor == anchor && control.value.cursor == cursor { return Ok(Value::Undefined); }
        self.commit_control_selection(node, anchor, cursor).map_err(|text| (None, text))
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
