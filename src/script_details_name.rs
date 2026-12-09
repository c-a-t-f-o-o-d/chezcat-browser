//! HTMLDetailsElement.name reflects the null-namespace content attribute.
use super::*;

pub(super) const GET: &str = "\0HTMLDetailsElement.get.name";
pub(super) const SET: &str = "\0HTMLDetailsElement.set.name";

pub(super) fn operation(method: &str) -> bool {
    matches!(method, GET | SET)
}

impl Bridge<'_> {
    pub(super) fn details_name_member(&self, object: u32, property: &str) -> bool {
        property == "name" && self.details_open_receiver(object)
    }

    pub(super) fn details_name_get(&mut self, object: u32) -> Result<Value, String> {
        self.validate_details_reflection(object).map_err(|(_, message)| message)?;
        self.state.work(1)?;
        script_text_content::deadline(self.state)?;
        let value = self.element_attribute_string_get(object, "name")?;
        script_text_content::deadline(self.state)?;
        Ok(value)
    }

    pub(super) fn details_name_set(&mut self, object: u32, value: &Value) -> Result<(), String> {
        self.validate_details_reflection(object).map_err(|(_, message)| message)?;
        self.state.work(1)?;
        script_text_content::deadline(self.state)?;
        let value = self.dom_text(value)?;
        self.state.copies("name".len())?;
        let name = crate::html::AttributeName::unqualified(script_clone_node::copy_text("name")?);
        if self.inert_node_type(object) == Some(1) {
            self.write_inert_dom_attribute_ns(object, name, Some(value))
        } else {
            let node = self.node(object)?;
            self.public_dom_attribute(node, name, Some(value), script_attr::InputPreparation::Pending)
        }
    }
}
