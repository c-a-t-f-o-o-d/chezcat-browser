//! Live HTML link relationship tokens, including feature detection on detached links.
//! https://html.spec.whatwg.org/multipage/semantics.html#dom-link-rellist
use super::*;

pub(super) const GET: &str = "\0HTMLLinkElement.get.relList";
pub(super) const SET: &str = "\0HTMLLinkElement.set.relList";

pub(super) fn operation(method: &str) -> bool {
    matches!(method, GET | SET)
}

impl Bridge<'_> {
    pub(super) fn link_rel_receiver(&self, object: u32) -> bool {
        self.concrete_html_interface(object).or_else(|| self.inert_interface(object))
            == Some("HTMLLinkElement")
    }

    pub(super) fn link_rel_list_member(&self, object: u32, property: &str) -> bool {
        property == "relList" && self.link_rel_receiver(object)
    }

    pub(super) fn validate_link_rel_list(&self, object: u32) -> Result<(), (&'static str, String)> {
        if !self.link_rel_receiver(object) {
            return Err(("TypeError", "HTMLLinkElement.relList requires an HTML link.".into()));
        }
        self.native_node_access(object)?;
        if self.is_frame_handle(object) {
            return Err(("NotSupportedError", "Initial child link token lists require their lifecycle hooks.".into()));
        }
        Ok(())
    }

    pub(super) fn link_rel_list_get(&mut self, object: u32) -> Result<Value, String> {
        self.validate_link_rel_list(object).map_err(|(_, message)| message)?;
        Ok(Value::Host(script_class_list::area_rel_handle(object)))
    }

    pub(super) fn link_rel_value_set(&mut self, object: u32, value: &Value) -> Result<(), String> {
        self.validate_link_rel_list(object).map_err(|(_, message)| message)?;
        if self.inert_node_type(object) == Some(1) {
            let value = self.dom_text(value)?;
            self.state.copies(3)?;
            let name = crate::html::AttributeName::unqualified(script_clone_node::copy_text("rel")?);
            return self.write_inert_dom_attribute_ns(object, name, Some(value));
        }
        let node = self.node(object)?;
        if !self.stylesheet_set(node, "rel", value)? {
            return Err("Link relationship update requires a native HTML link.".into());
        }
        Ok(())
    }
}
