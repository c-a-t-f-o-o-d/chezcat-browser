//! Trusted native mouse dispatch payload. Created events remain untrusted.
use super::*;

/// Actual host input in CSS viewport coordinates. The App validates rendering
/// and supplies native screen coordinates; this API never queries an OS device.
#[derive(Clone, Copy, Debug, Default)]
pub struct AnchorMouseInput {
    pub button: u8,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
    pub client_x: f64,
    pub client_y: f64,
    pub screen_x: f64,
    pub screen_y: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct NativeMouseEvent {
    pub(crate) input: AnchorMouseInput,
    pub(crate) detail: u8,
}

impl Page {
    /// App begins the native input job before calling. Only primary click and
    /// middle auxclick are admitted. A failed dispatch always vetoes default.
    pub fn anchor_mouse(&mut self, doc: &mut Document, forms: &mut Forms,
        target: usize, input: AnchorMouseInput) -> Outcome {
        self.anchor_mouse_at(doc, forms, target, target, NativeMouseEvent { input, detail: 1 })
    }

    /// The click of a link. `hit` is the element inside the link that the
    /// mouse met.
    pub(crate) fn anchor_mouse_at(&mut self, doc: &mut Document, forms: &mut Forms,
        target: usize, hit: usize, mouse: NativeMouseEvent) -> Outcome {
        let input = mouse.input;
        let before = self.state.errors;
        let invalid = if input.button > 1 {
            Some("Only primary and middle anchor release input is supported.")
        } else if ![input.client_x,input.client_y,input.screen_x,input.screen_y].iter().all(|value|value.is_finite()) {
            Some("Native anchor mouse coordinates must be finite.")
        } else if !doc.nodes.get(target).is_some_and(|node|matches!(node.namespace,crate::html::Namespace::Html|crate::html::Namespace::Svg)
            && matches!(&node.kind,NodeKind::Element{tag,..} if tag=="a")) {
            Some("Native anchor input requires a genuine HTML or SVG anchor.")
        } else { None };
        if let Some(error) = invalid {
            self.state.error("Anchor mouse input", error);
            return Outcome { prevented:true,errors:self.state.errors.saturating_sub(before),..Outcome::default() };
        }
        // No script callback exists when the document policy disabled scripts.
        // The App's independent rendered/connected source guard still applies.
        if !self.state.enabled || !doc.scripting_enabled { return Outcome::default(); }
        if self.runtime.invocation_failed_fatally() {
            self.runtime.cancel_microtasks();self.cancel_media_selection();
            return Outcome { prevented:true,..Outcome::default() };
        }
        if self.state.host_work==0 || self.state.copy_work==0 {
            self.state.error("Anchor mouse input","The native job's host/copy budget is exhausted.");
            return Outcome { prevented:true,errors:self.state.errors.saturating_sub(before),..Outcome::default() };
        }
        if let Err(error)=self.state.rebuild(doc) {
            self.state.error("Anchor mouse input",&error);
            return Outcome { prevented:true,errors:self.state.errors.saturating_sub(before),..Outcome::default() };
        }
        if !doc.active(target)
            || !doc.nodes.connected(target) {
            self.state.error("Anchor mouse input","The anchor is no longer connected.");
            return Outcome { prevented:true,errors:self.state.errors.saturating_sub(before),..Outcome::default() };
        }
        self.notify_user_activation();
        let event=if input.button==0 {"click"} else {"auxclick"};
        let hit=if doc.nodes.ancestors(hit).any(|node|node==target) {hit} else {target};
        let (prevented,complete)=self.dispatch_composed_status(doc,forms,node_handle(hit),event,true,true,true,
            Some(mouse),None,None);
        Outcome {
            prevented:prevented || !complete || self.state.host_work==0 || self.state.copy_work==0,
            layout_changed:std::mem::take(&mut self.state.changed),
            errors:self.state.errors.saturating_sub(before),
        }
    }

    /// A trusted event of the mouse at a connected element. The App begins
    /// the native input job before calling and owns every default.
    pub(crate) fn mouse_event(&mut self, doc: &mut Document, forms: &mut Forms,
        target: usize, name: &str, mouse: NativeMouseEvent) -> Outcome {
        let input = mouse.input;
        if !self.state.enabled || !doc.scripting_enabled || self.state.retiring || self.has_navigation_request()
            || !doc.nodes.connected(target)
            || ![input.client_x, input.client_y, input.screen_x, input.screen_y].iter().all(|value| value.is_finite()) {
            return Outcome::default();
        }
        let before = self.state.errors;
        let (prevented, _) = self.dispatch_composed_status(doc, forms, node_handle(target), name, true, true, true,
            Some(mouse), None, None);
        Outcome {
            prevented,
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
        }
    }
}

impl Bridge<'_> {
    /// The mouse relative to the padding edge of the target.
    fn trusted_mouse_offset(&mut self, target: u32, vertical: bool, client: f64) -> Result<f64, String> {
        let page = |state: &State| state.geometry.as_ref().map_or(0.0, |geometry| {
            if vertical { geometry.css_scroll_y() } else { geometry.css_scroll_x() }
        });
        let Some(rect) = self.bounding_rect_snapshot(target) else { return Ok(client + page(self.state)); };
        let edge = if vertical { "clientTop" } else { "clientLeft" };
        let Value::Number(border) = self.get(target, edge)? else { return Err("The target has no measured border.".into()); };
        Ok(client - rect?[usize::from(vertical)] - border)
    }

    pub(super) fn trusted_mouse_get(&mut self,object:u32,property:&str)->Option<Result<Value,String>> {
        let event = self.state.event.as_ref().filter(|event|event.handle==object)?;
        let NativeMouseEvent { input, detail } = event.mouse?;
        let (pressing, target) = (event.name == "mousedown", event.target);
        let value=match property {
            "view"=>Value::Host(WINDOW),"detail"=>Value::Number(f64::from(detail)),
            "which"=>Value::Number(f64::from(input.button)+1.0),
            "screenX"=>Value::Number(input.screen_x),"screenY"=>Value::Number(input.screen_y),
            "clientX"|"x"=>Value::Number(input.client_x),"clientY"|"y"=>Value::Number(input.client_y),
            "pageX"=>Value::Number(input.client_x+self.state.geometry.as_ref().map_or(0.0,|geometry|geometry.css_scroll_x())),
            "pageY"=>Value::Number(input.client_y+self.state.geometry.as_ref().map_or(0.0,|geometry|geometry.css_scroll_y())),
            "button"=>Value::Number(f64::from(input.button)),"buttons"=>Value::Number(match input.button { _ if !pressing => 0.0, 0 => 1.0, 1 => 4.0, _ => 2.0 }),
            "ctrlKey"=>Value::Bool(input.ctrl),"shiftKey"=>Value::Bool(input.shift),
            "altKey"=>Value::Bool(input.alt),"metaKey"=>Value::Bool(input.meta),
            "relatedTarget"=>Value::Null,
            "offsetX"=>return Some(self.trusted_mouse_offset(target,false,input.client_x).map(Value::Number)),
            "offsetY"=>return Some(self.trusted_mouse_offset(target,true,input.client_y).map(Value::Number)),
            // Do not substitute the undispatched-created-event page aliases.
            "layerX"|"layerY"=>return Some(Err("Trusted mouse layer coordinates are not supported.".into())),
            _=>return None,
        };
        Some(Ok(value))
    }
    pub(super) fn trusted_mouse_call(&mut self,object:u32,method:&str,args:&[Value])->Option<Result<Value,String>> {
        let input=self.state.event.as_ref().filter(|event|event.handle==object)?.mouse?.input;
        match method {
            "initMouseEvent"=>Some(self.validate_created_event_call(object,method,args)
                .map_err(|(_,message)|message).map(|()|Value::Undefined)),
            "getModifierState"=>Some((||{
                let Some(Value::String(name))=args.first() else{return Err("getModifierState requires a converted key.".into());};
                self.state.work(4)?;
                Ok(Value::Bool(match name.as_str(){"Alt"=>input.alt,"Control"=>input.ctrl,"Meta"=>input.meta,"Shift"=>input.shift,_=>false}))
            })()),
            _=>None,
        }
    }
}

#[cfg(test)]
#[path="script_anchor_mouse_tests.rs"]
mod tests;
