//! The slots of event handlers that come from attributes: HTML, "event
//! handler content attributes".
use super::*;
use crate::dom_string::DomString;
use crate::javascript::ContentHandler;

/// The bytes that a slot holds for text without a function.
pub(super) fn text_bytes(callback: &Value) -> usize {
    if let Value::String(source) = callback { source.capacity() } else { 0 }
}

/// The event of an attribute that is an event handler of this element.
pub(super) fn content_event<'a>(doc: &Document, node: usize, name: &'a crate::html::AttributeName) -> Option<&'a str> {
    if !name.namespace.is_empty() || !name.qualified.starts_with("on") { return None; }
    if doc.is_animation(node) {
        if let Some(event) = script_svg_time::handler_attribute(&name.qualified) { return Some(event); }
    }
    let tag = match doc.nodes[node].namespace {
        crate::html::Namespace::Html => tag(doc, node),
        crate::html::Namespace::Svg => "",
        // The elements of formulas have the same handlers.
        crate::html::Namespace::Other if crate::html::is_mathml(&doc.nodes[node]) => "",
        _ => return None,
    };
    script_element_properties::event_handler_content_attribute(tag, name).then(|| &name.qualified[2..])
}

/// The object that has the handler of an attribute. Some handlers of a body or
/// a frameset belong to the window.
pub(super) fn handler_owner(doc: &Document, node: usize, event: &str) -> u32 {
    let window = matches!(event, "error" | "unhandledrejection" | "rejectionhandled" | "load" | "pageshow" | "pagehide" | "beforeunload" | "unload" | "popstate" | "hashchange" | "resize");
    if window && html_window_error_element(doc, node) { WINDOW } else { node_handle(node) }
}

impl Bridge<'_> {
    /// The scopes of the function that a handler attribute becomes, the
    /// outermost first. A handler of the window has only the global scope.
    /// https://html.spec.whatwg.org/multipage/webappapis.html#getting-the-current-value-of-the-event-handler
    pub(super) fn handler_scopes(&mut self, slot: usize) -> Vec<u32> {
        let Some(node) = self.state.listeners.iter().find(|listener| listener.serial == slot).and_then(|listener| node_index(listener.target)) else { return Vec::new() };
        let form = self.forms.controls.get(&node).and_then(|control| control.owner);
        [Some(DOCUMENT), form.map(node_handle), Some(node_handle(node))].into_iter().flatten().collect()
    }

    fn content_handler_event<'a>(&self, node: usize, name: &'a crate::html::AttributeName) -> Option<&'a str> { content_event(self.doc, node, name) }

    /// Follow a change of an attribute. New text keeps the place of the old
    /// handler among the listeners. A removed attribute removes the handler.
    pub(super) fn handler_attribute_changed(&mut self, node: usize, name: &crate::html::AttributeName, value: Option<&DomString>) -> Result<(), String> {
        let Some(event) = self.content_handler_event(node, name) else { return Ok(()) };
        let target = self.handler_target(node_handle(node), event);
        let Some(source) = value.map(DomString::as_str) else {
            return self.state.retain_listeners(|listener| !(listener.target == target && listener.property && listener.event == event));
        };
        let label = format!("Event handler attribute {}", name.qualified);
        if source.len() > MAX_HANDLER_BYTES {
            self.state.error(&label, "Inline event handler exceeds 8 KiB.");
            return Ok(());
        }
        if let Err(error) = self.state.dynamic.policy.allows_attribute(source) {
            self.state.error(&label, &error);
            return Ok(());
        }
        self.state.copies(source.len())?;
        self.state.add_listener(target, event, Value::String(source.to_owned()), true, ListenerOptions::default())
    }

    /// Set the handlers of elements that were copied into the page. An element
    /// that only `moved` keeps those that it has. What is inside of a template
    /// waits for its own copy.
    pub(super) fn copied_handlers(&mut self, nodes: impl IntoIterator<Item = usize>, moved: bool) {
        for node in nodes {
            let NodeKind::Element { attrs, .. } = &self.doc.nodes[node].kind else { continue };
            let handlers = attrs.iter().filter(|attr| self.content_handler_event(node, &attr.name).is_some())
                .map(|attr| Ok((attr.name.copy()?, attr.value.view().try_owned()?))).collect::<Result<Vec<_>, String>>();
            let handlers = match handlers {
                Ok(handlers) => handlers,
                Err(error) => { self.state.error("Event handler attributes", &error); continue }
            };
            if handlers.is_empty() || self.doc.nodes.ancestors(node).skip(1).any(|at| self.doc.is_template(at)) { continue; }
            for (name, value) in handlers {
                if moved {
                    let Some(event) = self.content_handler_event(node, &name) else { continue };
                    let target = self.handler_target(node_handle(node), event);
                    if self.state.listeners.iter().any(|listener| listener.target == target && listener.property && listener.event == event) { continue; }
                }
                if let Err(error) = self.handler_attribute_changed(node, &name, Some(&value)) {
                    self.state.error(&format!("Event handler attribute {}", name.qualified), &error);
                }
            }
        }
    }

    pub(super) fn waiting_handler(&mut self, object: u32, property: &str) -> Result<Option<ContentHandler>, String> {
        let Some(node) = node_index(object).filter(|_| property.starts_with("on")).or((object == WINDOW).then_some(0)) else { return Ok(None) };
        let event = if object != WINDOW && self.doc.nodes.get(node).is_some() && self.doc.is_animation(node) { script_svg_time::handler_attribute(property) } else { None };
        let Some(event) = event.or_else(|| property.strip_prefix("on")) else { return Ok(None) };
        let target = self.handler_target(object, event);
        self.state.work(self.state.listeners.len())?;
        Ok(self.state.listeners.iter().find(|listener| listener.target == target && listener.property && listener.event == event)
            .and_then(Listener::waiting))
    }
}

impl Page {
    /// Keep the text of the handlers of a parsed element. False means that no
    /// more handlers fit.
    pub(super) fn install_content_handlers(&mut self, doc: &Document, policy: &crate::csp::PolicySet, node: usize, only: Option<&str>) -> bool {
        let NodeKind::Element { attrs, .. } = &doc.nodes[node].kind else { return true };
        for attr in attrs {
            let Some(event) = content_event(doc, node, &attr.name) else { continue };
            let name = attr.name.qualified.as_str();
            if only.is_some_and(|only| only != name) { continue; }
            let label = format!("inline {name} on node {node}");
            let source = attr.value.as_str();
            if source.len() > MAX_HANDLER_BYTES { self.state.error(&label, "Inline event handler exceeds 8 KiB."); continue; }
            if let Err(error) = policy.allows_attribute(source) { self.state.error(&label, &error); continue; }
            if self.state.listener_limit_reached() { self.state.error(&label, "Event listener limit reached (64 per document)."); return false; }
            if let Err(error) = self.state.add_listener(handler_owner(doc, node, event), event, Value::String(source.to_owned()), true, ListenerOptions::default()) { self.state.error(&label, &error); }
        }
        true
    }
}

impl Listener {
    pub(super) fn waiting(&self) -> Option<ContentHandler> {
        match &self.callback {
            Value::String(source) if self.property => Some(ContentHandler {
                slot: self.serial, source: source.clone(), window_error: self.target == WINDOW && self.event == "error",
            }),
            _ => None,
        }
    }
}

impl State {
    /// The function of a slot is ready, or null for text with an error.
    pub(super) fn handler_made(&mut self, slot: usize, function: Value) {
        let Some(listener) = self.listeners.iter_mut().find(|listener| listener.serial == slot && listener.content) else { return };
        self.retained -= text_bytes(&listener.callback);
        listener.callback = function;
    }
}
