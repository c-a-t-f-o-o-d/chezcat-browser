//! Finite HTML hidden-input attributes and retained native form state.
//! Other existing input-type transitions remain explicitly refused.
//! https://html.spec.whatwg.org/multipage/input.html#hidden-state-(type=hidden)
use super::*;

fn type_keyword(raw: &str) -> Option<&'static str> {
    ["hidden", "text", "search", "tel", "url", "email", "password", "date", "month", "week",
     "time", "datetime-local", "number", "range", "color", "checkbox", "radio", "file", "submit",
     "image", "reset", "button"].into_iter().find(|value| raw.eq_ignore_ascii_case(value))
}

impl Bridge<'_> {
    pub(super) fn input_receiver(&self, object: u32) -> bool {
        self.attr_element_receiver(object) && node_index(object).is_some_and(|node|
            self.doc.nodes[node].namespace == crate::html::Namespace::Html
            && tag(self.doc,node) == "input")
    }
    pub(super) fn hidden_input(&self, node: usize) -> bool {
        self.doc.nodes.get(node).is_some_and(|item| item.namespace == crate::html::Namespace::Html)
            && tag(self.doc,node) == "input"
            && self.doc.attr(node,"type").is_some_and(|value| value.eq_ignore_ascii_case("hidden"))
            && self.forms.controls.get(&node).is_some_and(|control| control.kind == Kind::Hidden)
    }
    pub(super) fn hidden_input_property(&self, object: u32, property: &str) -> bool {
        self.input_receiver(object) && (property == "type" || node_index(object).is_some_and(|node|
            self.hidden_input(node) && matches!(property,"name"|"value"|"defaultValue")))
    }
    pub(super) fn hidden_input_get(&mut self, object: u32, property: &str) -> Result<Option<Value>, String> {
        if !self.hidden_input_property(object,property) { return Ok(None); }
        let node = self.node(object)?;
        let text = if property == "type" {
            let raw = self.doc.attr(node,"type").unwrap_or("text");
            type_keyword(raw).unwrap_or("text").to_owned()
        } else { self.doc.attr(node,if property=="name" {"name"} else {"value"}).unwrap_or("").to_owned() };
        self.string(&text).map(Some)
    }
    pub(super) fn hidden_input_set(&mut self, object: u32, property: &str, value: &Value) -> Result<bool, String> {
        if !self.hidden_input_property(object,property) { return Ok(false); }
        let node = self.node(object)?;
        let key = match property { "defaultValue"|"value"=>"value", "name"=>"name", _=>"type" };
        let text = if property=="value" && matches!(value,Value::Null) { String::new() } else { self.text(value)? };
        if key == "type" && ((self.native_text_input(node) || self.fresh_text_input(node) || self.hidden_input(node)) && forms::input_kind(&text) == Kind::Text || self.hidden_checkable_transition(node,Some(&text))) {
            // Move the once-converted value into the shared transaction.
            // No extra uncharged copy is needed for a type-only update.
            self.public_attribute(node,crate::html::AttributeName::unqualified(key.into()),Some(text))?;
            return Ok(true);
        }
        self.hidden_input_attribute(node,&crate::html::AttributeName::unqualified(key.into()),&Some(text.into()))
    }
    /// A hidden type for an input that is hidden already or has no state yet.
    pub(super) fn plain_hidden_type(&self, node: usize, value: Option<&str>) -> bool {
        value.is_some_and(|value| value.eq_ignore_ascii_case("hidden")) && match self.forms.controls.get(&node) {
            Some(control) => control.kind == Kind::Hidden,
            None => self.state.dom.created.contains(&node) && !self.doc.nodes.connected(node),
        }
    }
    /// Every change of the type that has no plan of its own.
    pub(super) fn change_input_type(&mut self, node: usize, name: crate::html::AttributeName, value: Option<DomString>, input: script_attr::InputPreparation) -> Result<(), String> {
        let before = self.doc.attr(node, "type").map(str::to_owned);
        let live = self.forms.value_for_new_type(self.doc, node, value.as_deref());
        self.state.work(self.forms.default_scan_work().saturating_add(live.as_ref().map_or(0, String::len)))?;
        self.state.copies(live.as_ref().map_or(0, String::len).saturating_mul(6))?;
        self.attribute_dom_named_prepared(node, name, value, input)?;
        if live.is_some() { self.attribute(node, "value", live)?; }
        self.forms.input_type_changed(self.doc, node, before.as_deref());
        self.state.dirty = true;
        Ok(())
    }
    pub(super) fn hidden_input_attribute(&mut self, node: usize, name: &crate::html::AttributeName,
        value: &Option<DomString>) -> Result<bool, String> {
        if self.doc.nodes[node].namespace != crate::html::Namespace::Html || tag(self.doc,node)!="input" { return Ok(false); }
        let key = name.qualified.as_str();
        if !name.namespace.is_empty() || !matches!(key,"type"|"name"|"value") { return Ok(false); }
        if key == "type" && (self.default_mode_text_transition(node,value.as_deref()) || self.hidden_checkable_transition(node,value.as_deref())) { return Ok(false); }
        if key == "type" {
            if !self.plain_hidden_type(node, value.as_deref()) {
                let stored = value.as_ref().map(|value| value.view().try_owned()).transpose()?;
                self.change_input_type(node, name.copy()?, stored, script_attr::InputPreparation::Pending)?;
                return Ok(true);
            }
        } else if !self.hidden_input(node) { return Ok(false); }
        self.state.work(self.forms.controls.len().saturating_add(self.doc.nodes.len()))?;
        let scanned = self.forms.controls.values().fold(0usize, |bytes, control| {
            let bytes = bytes.saturating_add(control.name.len()).saturating_add(control.value.chars.len().saturating_mul(std::mem::size_of::<char>()));
            control.select.as_ref().map_or(bytes, |select| select.options.iter().fold(bytes,
                |bytes, option| bytes.saturating_add(option.label.len()).saturating_add(option.value.len())))
        });
        self.state.copies(scanned)?;
        let plan = self.forms.prepare_hidden_input(self.doc,node,key,value.as_deref())?;
        // Native form payload has its own finite control/value limits. The
        // existing attribute transaction owns DOM retained-byte accounting.
        self.state.copies(plan.copy_bytes)?;
        let stored = value.as_ref().map(|value| value.view().try_owned()).transpose()?;
        self.attribute_dom_named(node, name.copy()?, stored)?;
        plan.commit(self.forms);
        self.state.dirty = true;
        Ok(true)
    }
}
