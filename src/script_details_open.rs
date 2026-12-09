//! HTMLDetailsElement.open reflects the null-namespace content attribute.
use super::*;

pub(super) const GET: &str = "\0HTMLDetailsElement.get.open";
pub(super) const SET: &str = "\0HTMLDetailsElement.set.open";

pub(super) fn operation(method: &str) -> bool {
    matches!(method, GET | SET)
}

impl Bridge<'_> {
    pub(super) fn details_open_receiver(&self, object: u32) -> bool {
        self.concrete_html_interface(object).or_else(|| self.inert_interface(object))
            == Some("HTMLDetailsElement")
    }

    pub(super) fn details_open_member(&self, object: u32, property: &str) -> bool {
        property == "open" && self.details_open_receiver(object)
    }

    pub(super) fn validate_details_reflection(&self, object: u32) -> Result<(), (&'static str, String)> {
        if !self.details_open_receiver(object) {
            return Err(("TypeError", "Details reflection requires a genuine HTML details element.".into()));
        }
        self.native_node_access(object)?;
        if self.is_frame_handle(object) {
            return Err(("NotSupportedError", "Initial child details reflection requires document lifecycle support.".into()));
        }
        Ok(())
    }

    pub(super) fn details_open_get(&mut self, object: u32) -> Result<Value, String> {
        self.validate_details_reflection(object).map_err(|(_, message)| message)?;
        script_text_content::deadline(self.state)?;
        let count = self.element_attribute_source(object).ok_or("Details attributes are unavailable.")?.len();
        self.state.work(count.saturating_add(1))?;
        let mut present = false;
        for index in 0..count {
            let name = &self.element_attribute_source(object).unwrap()[index].name;
            let matched = name.html_is("open");
            self.state.work(name.bytes().saturating_add(1))?;
            if matched {
                present = true;
                break;
            }
        }
        script_text_content::deadline(self.state)?;
        Ok(Value::Bool(present))
    }

    pub(super) fn details_open_set(&mut self, object: u32, value: &Value) -> Result<(), String> {
        self.validate_details_reflection(object).map_err(|(_, message)| message)?;
        self.state.work(1)?;
        script_text_content::deadline(self.state)?;
        self.state.copies("open".len())?;
        let name = crate::html::AttributeName::unqualified(script_clone_node::copy_text("open")?);
        if self.inert_node_type(object) == Some(1) {
            self.write_inert_dom_attribute_ns(object, name, value.truthy().then(DomString::new))
        } else {
            let node = self.node(object)?;
            self.public_attribute(node, name, value.truthy().then(String::new))
        }
    }
}
