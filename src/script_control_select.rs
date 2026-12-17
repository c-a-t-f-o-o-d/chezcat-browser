//! Native select-all for admitted form editors, with user-interaction tasks.
use super::*;
use std::collections::VecDeque;
pub(super) const INPUT: &str = "\0HTMLInputElement.select";
pub(super) const AREA: &str = "\0HTMLTextAreaElement.select";
pub(super) const INPUT_RANGE: &str = "\0HTMLInputElement.setSelectionRange";
pub(super) const AREA_RANGE: &str = "\0HTMLTextAreaElement.setSelectionRange";
pub(super) const INPUT_REPLACE: &str = "\0HTMLInputElement.setRangeText";
pub(super) const AREA_REPLACE: &str = "\0HTMLTextAreaElement.setRangeText";
pub(super) fn range_method(method: &str) -> bool { matches!(method, INPUT_RANGE | AREA_RANGE | INPUT_REPLACE | AREA_REPLACE) }
fn unsigned_long(value: &Value) -> Result<usize, (Option<&'static str>, String)> {
    let Value::Number(value) = value else { return Err((None, "Control range requires converted numeric arguments.".into())); };
    Ok(if !value.is_finite() || *value == 0.0 { 0 } else { value.trunc().rem_euclid(4294967296.0) as usize })
}

pub(super) fn interface(method: &str) -> Option<&'static str> {
    match method { INPUT | INPUT_RANGE | INPUT_REPLACE => Some("HTMLInputElement"), AREA | AREA_RANGE | AREA_REPLACE => Some("HTMLTextAreaElement"), _ => None }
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
        matches!(property, "select" | "setSelectionRange" | "setRangeText") && self.control_select_class(object).is_some()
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
    // Stage task allocation and retained accounting before any native mutation.
    fn prepare_control_select_task(&mut self) -> Result<Option<VecDeque<(usize,Instant)>>,String> {
        let queue=&self.state.control_selects.0;let len=queue.len();let capacity=queue.capacity();
        let slot=size_of::<(usize,Instant)>();self.state.copies(slot)?;
        let mut replacement=None;let mut backing=0;
        if len==capacity {
            let available=self.state.retained_limit.saturating_sub(self.state.retained);
            let slots=available/slot;if slots==0{return Err("Control select task retained allowance exhausted.".into());}
            self.state.copies(len.saturating_mul(slot))?;
            let desired=capacity.saturating_mul(2).min(capacity.saturating_add(slots)).max(len+1);
            let mut queue=VecDeque::new();queue.try_reserve_exact(desired).map_err(|_|"Cannot reserve control select tasks.")?;
            backing=queue.capacity().checked_mul(slot).and_then(|bytes|bytes.checked_sub(self.state.control_selects.bytes()))
                .filter(|bytes|*bytes<=available).ok_or("Control select task allocation exceeds its retained allowance.")?;
            replacement=Some(queue);
        }
        script_text_content::deadline(self.state)?;self.state.replace_bytes(0,backing)?;
        Ok(replacement)
    }
    fn publish_control_select_task(&mut self,node:usize,replacement:Option<VecDeque<(usize,Instant)>>) {
        if let Some(mut queue)=replacement {queue.append(&mut self.state.control_selects.0);self.state.control_selects.0=queue;}
        self.state.control_selects.0.push_back((node,Instant::now()));
    }
    fn commit_control_selection(&mut self,node:usize,anchor:usize,cursor:usize)->Result<Value,String> {
        let task=self.prepare_control_select_task()?;
        let control=self.forms.controls.get_mut(&node).unwrap();control.value.anchor=anchor;control.value.cursor=cursor;
        self.publish_control_select_task(node,task);self.state.layout_changed();Ok(Value::Undefined)
    }

    fn control_range_text(&mut self,object:u32,method:&str,args:&[Value])->Result<Value,(Option<&'static str>,String)> {
        let range=if method==INPUT_REPLACE {INPUT_RANGE}else{AREA_RANGE};
        self.validate_control_select(object,range).map_err(|(k,s)|(Some(k),s))?;
        self.state.work(1).map_err(|s|(None,s))?;script_text_content::deadline(self.state).map_err(|s|(None,s))?;
        let node=self.node(object).map_err(|s|(None,s))?;
        if range==INPUT_RANGE && (forms::input_kind(self.doc.attr(node,"type").unwrap_or(""))!=Kind::Text
            || self.doc.attr(node,"type").is_some_and(|v|v.eq_ignore_ascii_case("email"))) {
            return Err((Some("InvalidStateError"),"This input state has no text range replacement.".into()));
        }
        // Admit the same aggregate native-form scan/copy work as value writes.
        self.state.work(self.forms.controls.len()).map_err(|s|(None,s))?;
        let existing_bytes=self.forms.controls.values().fold(0usize,|bytes,c|bytes
            .saturating_add(c.name.len()).saturating_add(c.value.chars.len().saturating_mul(4)));
        self.state.copies(existing_bytes).map_err(|s|(None,s))?;
        let control=self.forms.controls.get(&node).filter(|c|matches!(c.kind,Kind::Text|Kind::TextArea))
            .ok_or_else(||(Some("NotSupportedError"),"Range replacement requires an admitted native editor.".into()))?;
        self.state.work(control.value.chars.len().saturating_mul(5)).map_err(|s|(None,s))?;
        let old_range=control.value.range();
        let old_start=control.value.chars[..old_range.start].iter().map(|c|c.len_utf16()).sum::<usize>();
        let old_end=control.value.chars[..old_range.end].iter().map(|c|c.len_utf16()).sum::<usize>();
        let total=control.value.chars.iter().map(|c|c.len_utf16()).sum::<usize>();
        let (start,end)=if args.len()==1 {(old_start,old_end)}else{
            if args.len()!=4{return Err((Some("TypeError"),"Range replacement requires converted overload arguments.".into()));}
            (unsigned_long(&args[1])?,unsigned_long(&args[2])?)
        };
        if start>end {
            // HTML deliberately dirties an applicable control before IndexSizeError.
            self.forms.controls.get_mut(&node).unwrap().dirty_value=true;
            return Err((Some("IndexSizeError"),"setRangeText start exceeds end.".into()));
        }
        let (start,end)=(start.min(total),end.min(total));
        let mode=if args.len()==1 {"preserve"}else{match &args[3] {Value::String(s) if matches!(s.as_str(),"select"|"start"|"end"|"preserve")=>s.as_str(),_=>return Err((Some("TypeError"),"Invalid converted SelectionMode.".into()))}};
        let replacement=args.first().ok_or_else(||(Some("TypeError"),"setRangeText requires replacement.".into()))?;
        self.state.work(replacement.bytes().saturating_mul(8)).map_err(|s|(None,s))?;
        self.state.copies(replacement.bytes().saturating_mul(4).saturating_add(control.value.chars.len().saturating_mul(24))).map_err(|s|(None,s))?;
        let replacement=match replacement {
            Value::String(s)=>s.clone(),Value::StringUnits(s)=>String::from_utf16(s).map_err(|_|(Some("NotSupportedError"),"Native scalar editors cannot store an unpaired UTF-16 surrogate.".into()))?,
            _=>return Err((None,"Range replacement requires a converted DOMString.".into())),
        };
        let mut units=0;let(mut a,mut b)=(None,None);
        for i in 0..=control.value.chars.len(){if units==start{a=Some(i);}if units==end{b=Some(i);break;}if i==control.value.chars.len(){break;}units+=control.value.chars[i].len_utf16();}
        let(Some(a),Some(b))=(a,b)else{return Err((Some("NotSupportedError"),"Native scalar editors cannot replace inside a UTF-16 surrogate pair.".into()));};
        let new_length=replacement.encode_utf16().count();let new_end=start.checked_add(new_length).ok_or_else(||(None,"Replacement size overflow.".into()))?;
        let capacity=control.value.chars.len().checked_mul(4).and_then(|n|n.checked_add(replacement.len())).ok_or_else(||(None,"Replacement allocation overflow.".into()))?;
        let mut text=String::new();text.try_reserve_exact(capacity).map_err(|_|(None,"Cannot reserve native replacement text.".into()))?;
        text.extend(control.value.chars[..a].iter());text.push_str(&replacement);text.extend(control.value.chars[b..].iter());
        // Reuse the same input-state sanitization as the existing native value setter.
        let text=if control.kind==Kind::Text {control.text_state.editor(&text).map_err(|s|(None,s))?.text()}
            else {let mut previous_cr=false;text.chars().filter_map(|ch|{if ch=='\r'{previous_cr=true;Some('\n')}else if ch=='\n'&&previous_cr{previous_cr=false;None}else{previous_cr=false;Some(ch)}}).collect::<String>()};
        let new_total=text.encode_utf16().count();
        if new_total>forms::MAX_VALUE_UNITS{return Err((None,"A form value is limited to 4096 UTF-16 units.".into()));}
        let shift=|position:usize,is_end:bool|if position>end {position-(end-start)+new_length}else if position>start {if is_end{new_end}else{start}}else{position};
        let (sel_start,sel_end)=match mode {"select"=>(start,new_end),"start"=>(start,start),"end"=>(new_end,new_end),_=>(shift(old_start,false),shift(old_end,true))};
        let sel_end=sel_end.min(new_total);let sel_start=sel_start.min(sel_end);
        let(mut anchor,mut cursor,mut units)=(None,None,0);
        for (index,ch) in text.chars().map(Some).chain(std::iter::once(None)).enumerate(){if units==sel_start{anchor=Some(index);}if units==sel_end{cursor=Some(index);break;}if let Some(ch)=ch{units+=ch.len_utf16();}}
        let(Some(anchor),Some(cursor))=(anchor,cursor)else{return Err((Some("NotSupportedError"),"Replacement selection cannot split a native UTF-16 surrogate pair.".into()));};
        let prior_start=old_start.min(new_total);let prior_end=old_end.min(new_total);
        let changed=prior_start!=sel_start||prior_end!=sel_end||control.value.anchor>control.value.cursor&&prior_start!=prior_end;
        script_text_content::deadline(self.state).map_err(|s|(None,s))?;
        let retained=self.state.retained;
        let task=if changed{Some(self.prepare_control_select_task().map_err(|s|(None,s))?)}else{None};
        if let Err(error)=self.forms.script_set_value(node,&text){self.state.retained=retained;return Err((None,error));}
        // Existing setter enforces aggregate form limits and dirties without user input/change.
        // Every remaining operation is infallible and publishes this editor/task pair.
        let control=self.forms.controls.get_mut(&node).unwrap();control.value.anchor=anchor;control.value.cursor=cursor;
        if let Some(task)=task{self.publish_control_select_task(node,task);}
        self.state.layout_changed();Ok(Value::Undefined)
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
        if matches!(method,INPUT_REPLACE|AREA_REPLACE){return self.control_range_text(object,method,args);}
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
