//! Native text and checkbox INPUT admission and finite control metadata.
//! Attribute updates stage native state before the shared DOM commit; existing
//! edited editors and neighboring controls retain their identity and selection.
use super::*;

pub(super) struct PreparedTypeValue {
    pub(super) slot: Option<usize>,
    pub(super) attribute: crate::html::Attribute,
    pub(super) old_bytes: usize,
    pub(super) new_bytes: usize,
    pub(super) work: usize,
}



impl Bridge<'_> {
    pub(super) fn native_text_input(&self, node: usize) -> bool {
        self.doc.nodes.get(node).is_some_and(|entry| entry.namespace == crate::html::Namespace::Html)
            && tag(self.doc,node) == "input"
            && self.forms.controls.get(&node).is_some_and(|control| control.kind == Kind::Text)
    }

    pub(super) fn text_input_default_property(&self, object: u32, property: &str) -> bool {
        matches!(property, "name" | "defaultValue" | "value") && self.input_receiver(object)
            && node_index(object).is_some_and(|node| self.native_text_input(node) || self.fresh_text_input(node)
                || self.owned_native_checkbox(node) || self.owned_native_radio(node)
                || property == "defaultValue" && self.created_file_input(node))
    }

    pub(super) fn fresh_text_input(&self, node: usize) -> bool {
        forms::fragment_text_input(self.doc, node) && !self.forms.controls.contains_key(&node)
            && self.state.dom.created.contains(&node)
            && !self.state.dom.connected.get(node).copied().unwrap_or(true)
    }

    // Created file inputs carry metadata only. On connection they acquire
    // ordinary form ownership, never a file selection or editable filename.
    pub(super) fn created_file_input(&self, node: usize) -> bool {
        self.doc.nodes.get(node).is_some_and(|entry| entry.namespace == crate::html::Namespace::Html
            && entry.children.is_empty())
            && tag(self.doc, node) == "input"
            && self.doc.attr(node, "type").is_some_and(|s| s.eq_ignore_ascii_case("file"))
            && self.state.dom.created.contains(&node)
            && self.inert_node_document(node_handle(node)).is_none()
            && self.forms.controls.get(&node).map_or_else(
                || self.state.dom.connected.get(node) == Some(&false),
                |control| control.kind == Kind::Unsupported)
    }

    pub(super) fn detached_file_input(&self, node: usize) -> bool {
        self.created_file_input(node) && !self.forms.controls.contains_key(&node)
    }

    fn detached_file_type_change(&self, node: usize, raw: &str) -> bool {
        let file = raw.eq_ignore_ascii_case("file");
        (file && self.fresh_text_input(node)
            || (file || forms::input_kind(raw) == Kind::Text) && self.detached_file_input(node))
            && self.state.tree.parents.get(node) == Some(&None)
            && self.doc.nodes[node].children.is_empty()
            && self.doc.attr(node, "form").is_none()
            && self.inert_node_document(node_handle(node)).is_none()
    }

    pub(super) fn unadmitted_parentless_input_form(&self, object: u32) -> bool {
        self.input_receiver(object) && node_index(object).is_some_and(|node|
            (self.fresh_text_input(node) || self.detached_file_input(node))
                && self.state.tree.parents.get(node) == Some(&None)
                && self.doc.attr(node,"form").is_none())
    }

    fn created_input_admission_guard(&mut self, node: usize) -> Result<usize, String> {
        if !self.fresh_text_input(node) || self.doc.attr(node, "form").is_some() || !self.doc.nodes[node].children.is_empty() {
            return Err("Native INPUT admission requires a fresh detached empty default/text input without explicit form association.".into());
        }
        let mut ancestor = Some(node);
        let mut root = node;
        for _ in 0..128 {
            let Some(index) = ancestor else { return Ok(root); };
            root = index;
            self.state.work(1)?;
            let fragment = self.doc.nodes.get(index).is_some_and(|entry|
                entry.namespace == crate::html::Namespace::None && matches!(entry.kind,NodeKind::DocumentFragment))
                && self.fragment_receiver(node_handle(index));
            if index == 0 || self.doc.nodes.get(index).is_none_or(|entry| entry.namespace != crate::html::Namespace::Html) && !fragment
                || index != node && (matches!(tag(self.doc,index), "head" | "script" | "style" | "template" | "iframe" | "object" | "datalist" | "select" | "option" | "optgroup")
                    || tag(self.doc,index) == "noscript" && self.doc.scripting_enabled) {
                return Err("Native INPUT admission requires detached known HTML ancestry outside inert/native interiors.".into());
            }
            ancestor = self.state.tree.parents.get(index).copied().flatten();
        }
        Err("Native INPUT admission ancestry limit reached.".into())
    }

    fn prepare_created_input_plan(&mut self, node: usize, attribute: Option<(&str, Option<&str>)>,
        live: Option<&str>) -> Result<forms::InputPlan, String> {
        let root = self.created_input_admission_guard(node)?;
        let kind = match attribute {
            Some(("type", Some(value))) if value.eq_ignore_ascii_case("checkbox") => Kind::Checkbox,
            Some(("type", Some(value))) if value.eq_ignore_ascii_case("radio") => Kind::Radio,
            _ => Kind::Text,
        };
        let name = match attribute { Some(("name", value)) => value.unwrap_or(""), _ => self.doc.attr(node,"name").unwrap_or("") };
        let initial = match attribute { Some(("value", value)) => value.unwrap_or(""), _ => self.doc.attr(node,"value").unwrap_or(if matches!(kind,Kind::Checkbox|Kind::Radio) { "on" } else { "" }) };
        let input = name.len().saturating_add(initial.len()).saturating_add(live.map_or(0,str::len));
        self.state.work(self.forms.default_scan_work().saturating_add(input).saturating_add(self.doc.nodes[node].children.len()))?;
        // Name/default copies, one sanitized four-byte editor, and the bounded
        // caption all precede allocation. Retained growth is committed with DOM.
        self.state.copies(name.len().saturating_add(initial.len().saturating_mul(6)).saturating_add(live.map_or(0,str::len).saturating_mul(4)))?;
        let mut plan = self.forms.prepare_created_input(self.doc,node,kind,name,initial,live)?;
        if let forms::InputPlan::Admit { controls, .. } = &mut plan {
            let control = controls.get_mut(&node).ok_or("Missing prepared INPUT identity.")?;
            control.group_root = root;
            let type_value = match attribute { Some(("type",value)) => value, _ => self.doc.attr(node,"type") };
            control.password = kind == Kind::Text && type_value.is_some_and(|value|value.eq_ignore_ascii_case("password"));
            if kind == Kind::Text {
                control.text_state = forms::TextInputState::from_type(type_value, self.doc.attr(node,"multiple").is_some());
                control.text_state.sanitize(&mut control.value);
                if live.is_none() && !matches!(attribute, Some(("value", _))) {
                    control.value.cursor = 0;
                    control.value.anchor = 0;
                }
            }
        }
        Ok(plan)
    }

    pub(super) fn checkable_hidden_transition(&self, node: usize, raw: Option<&str>) -> bool {
        raw.is_some_and(|v|v.eq_ignore_ascii_case("hidden"))
            && (self.owned_native_checkbox(node) || self.owned_native_radio(node))
            && self.inert_node_document(node_handle(node)).is_none()
            && self.doc.nodes[node].children.is_empty()
            && self.state.dom.connected.get(node).is_some()
    }

    pub(super) fn hidden_checkable_transition(&self, node: usize, raw: Option<&str>) -> bool {
        raw.is_some_and(|v|v.eq_ignore_ascii_case("checkbox") || v.eq_ignore_ascii_case("radio"))
            && self.hidden_input(node) && self.inert_node_document(node_handle(node)).is_none()
            && self.doc.nodes[node].children.is_empty()
            && self.state.dom.connected.get(node).is_some()
    }

    pub(super) fn checkable_kind_transition(&self, node: usize, raw: Option<&str>) -> bool {
        let changing = raw.is_some_and(|value|
            value.eq_ignore_ascii_case("radio") && self.owned_native_checkbox(node)
                || value.eq_ignore_ascii_case("checkbox") && self.owned_native_radio(node));
        changing && self.inert_node_document(node_handle(node)).is_none()
            && self.doc.nodes[node].children.is_empty()
            && self.state.dom.connected.get(node).is_some()
    }

    pub(super) fn default_mode_text_transition(&self, node: usize, raw: Option<&str>) -> bool {
        forms::input_kind(raw.unwrap_or("")) == Kind::Text
            && (self.hidden_input(node) || self.owned_native_checkbox(node) || self.owned_native_radio(node))
            && self.inert_node_document(node_handle(node)).is_none()
            && self.doc.nodes[node].children.is_empty()
            && self.state.dom.connected.get(node).is_some()
    }

    pub(super) fn text_checkable_transition(&self, node: usize, raw: Option<&str>) -> bool {
        raw.is_some_and(|s| s.eq_ignore_ascii_case("checkbox") || s.eq_ignore_ascii_case("radio"))
            && self.native_text_input(node) && self.inert_node_document(node_handle(node)).is_none()
            && self.doc.nodes[node].children.is_empty()
            && self.state.dom.connected.get(node).is_some()
    }

    pub(super) fn prepare_input_type_value(&mut self, node: usize, name: &crate::html::AttributeName, raw: Option<&str>) -> Result<Option<PreparedTypeValue>, String> {
        if !name.html_is("type") || !self.text_checkable_transition(node,raw) { return Ok(None); }
        let c=&self.forms.controls[&node];
        if c.value.chars.is_empty() { return Ok(None); }
        let bytes=c.value.chars.iter().map(|ch|ch.len_utf8()).sum::<usize>();
        self.state.work(c.value.chars.len().saturating_add(self.doc.nodes[node].children.len()))?;
        self.state.copies(bytes.saturating_mul(2).saturating_add(5))?;
        script_text_content::deadline(self.state)?;
        let value=DomString::from(self.forms.controls[&node].value.text());
        let name=crate::html::AttributeName::unqualified(script_clone_node::copy_text("value")?);
        let NodeKind::Element{attrs,..}=&self.doc.nodes[node].kind else{unreachable!()};
        self.state.work(attrs.len())?;
        let slot=attrs.iter().position(|a|a.name.html_is("value"));
        let old_bytes=slot.map_or(0,|i|attrs[i].owned_bytes());
        let new_bytes=value.capacity()+slot.map_or_else(||name.owned_bytes(),|i|attrs[i].name.owned_bytes());
        Ok(Some(PreparedTypeValue{slot,attribute:crate::html::Attribute{name,value},old_bytes,new_bytes,work:bytes+5}))
    }

    pub(super) fn input_type_followup_observation(&mut self, target: u32, change: &crate::javascript::NativeAttributeChange, input: crate::javascript::NativeAttributeInput<'_>) -> Result<Option<(u32,crate::javascript::NativeAttributeChange)>,String> {
        use crate::javascript::NativeAttributeInput;
        let Some(node)=node_index(target).filter(|&n|self.native_text_input(n)) else{return Ok(None)};
        if change.namespace.is_some() || !change.local_name.view().equals("type") || self.forms.controls[&node].value.chars.is_empty(){return Ok(None);}
        let value=match input {
            NativeAttributeInput::Content(value)=>self.dom_text(value)?,
            NativeAttributeInput::Attribute(handle)=>{
                let Some(id)=script_attr::index(handle).filter(|&id|self.state.attributes.get(id).is_some())else{return Ok(None)};
                self.state.copies(self.state.attributes[id].value.used_bytes())?;
                self.state.attributes[id].value.try_clone()?
            },
            NativeAttributeInput::Presence=>return Ok(None),
        };
        if !self.text_checkable_transition(node,Some(value.as_str())){return Ok(None);}
        self.state.copies(5)?;
        let name=crate::html::AttributeName::unqualified(script_clone_node::copy_text("value")?);
        self.attribute_change_for_name(target,&name).map(|c|Some((target,c)))
    }

    pub(super) fn accepts_input_type(&self, node: usize, name: &crate::html::AttributeName, value: Option<&str>) -> bool {
        if !name.html_is("type") { return false; }
        let raw = value.unwrap_or("");
        if self.detached_file_type_change(node, raw) || raw.eq_ignore_ascii_case("file") && self.created_file_input(node) { return true; }
        if self.checkable_hidden_transition(node,value) || self.text_checkable_transition(node,value) || self.default_mode_text_transition(node,value) || self.checkable_kind_transition(node,value) || self.hidden_checkable_transition(node,value) { return true; }
        if (self.native_text_input(node) || self.fresh_text_input(node)) && forms::input_kind(raw) == Kind::Text { return true; }
        if raw.eq_ignore_ascii_case("checkbox") {
            self.fresh_text_input(node) || self.owned_native_checkbox(node)
        } else if raw.eq_ignore_ascii_case("radio") {
            self.fresh_text_input(node) || self.owned_native_radio(node)
        } else {
            (raw.is_empty() || raw.eq_ignore_ascii_case("text")) && (self.fresh_text_input(node) || self.owned_fragment_text_input(node))
        }
    }

    pub(super) fn text_input_set(&mut self, object: u32, property: &str, value: &Value) -> Result<bool, String> {
        if matches!(property, "checked" | "indeterminate") && self.input_receiver(object) {
            let node = self.node(object)?;
            if self.fresh_text_input(node) {
                let mut plan = self.prepare_created_input_plan(node,None,None)?;
                if property == "checked" { plan.set_created_checked(value.truthy())?; }
                else { plan.set_created_indeterminate(value.truthy())?; }
                self.state.replace_bytes(0,plan.retained_bytes())?;
                plan.commit(self.forms);
                self.state.layout_changed();
                return Ok(true);
            }
        }
        if property == "type" && self.input_receiver(object) {
            let node = self.node(object)?;
            let text = self.text(value)?;
            let name = crate::html::AttributeName::unqualified("type".into());
            let converted = Some(text);
            if self.accepts_input_type(node, &name, converted.as_deref()) {
                self.attribute_named(node, name, converted)?;
                return Ok(true);
            }
            // The hidden path owns the remaining finite type policy. Pass the
            // already-converted DOMString, rather than revisiting its setter.
            return self.hidden_input_attribute(node,&name,&converted);
        }
        if matches!(property, "value" | "defaultValue") && self.input_receiver(object) {
            let node = self.node(object)?;
            if self.created_file_input(node) {
                if property == "defaultValue" {
                    let text = self.text(value)?;
                    self.attribute(node, "value", Some(text))?;
                } else if !matches!(value, Value::Null) && !self.text(value)?.is_empty() {
                    return Err("A file input value can only be cleared.".into());
                }
                return Ok(true);
            }
        }
        if !self.text_input_default_property(object,property) { return Ok(false); }
        let node = self.node(object)?;
        let text = if property == "value" && matches!(value,Value::Null) { String::new() } else { self.text(value)? };
        if property != "value" || self.owned_native_checkbox(node) || self.owned_native_radio(node) {
            self.attribute(node,if property == "name" { "name" } else { "value" },Some(text))?;
        } else {
            let plan = if self.fresh_text_input(node) { self.prepare_created_input_plan(node,None,Some(&text))? } else {
                self.state.work(self.forms.default_scan_work().saturating_add(text.len()))?;
                self.state.copies(text.len().saturating_mul(4))?;
                self.forms.prepare_text_live(node,&text)?
            };
            self.state.replace_bytes(0,plan.retained_bytes())?;
            plan.commit(self.forms);
            self.state.layout_changed();
        }
        Ok(true)
    }

    pub(super) fn button_type_property(&self, object: u32, property: &str) -> bool {
        property == "type" && self.attr_element_receiver(object)
            && node_index(object).is_some_and(|node|
                self.doc.nodes[node].namespace == crate::html::Namespace::Html && tag(self.doc,node) == "button")
    }

    pub(super) fn text_input_metadata_get(&mut self, object: u32, property: &str) -> Result<Option<Value>, String> {
        if property == "form" && self.unadmitted_parentless_input_form(object) {
            // With neither an ancestor nor an explicit association, the owner
            // is known without allocating native value/checkedness state.
            return Ok(Some(Value::Null));
        }
        if matches!(property, "checked" | "indeterminate") && self.input_receiver(object) {
            let node = self.node(object)?;
            if self.fresh_text_input(node) || self.detached_file_input(node) {
                // An untouched detached INPUT has no dirty state to retain.
                // Observing its default must not admit a text editor or make
                // its otherwise supported initial type selection unavailable.
                return Ok(Some(Value::Bool(property == "checked" && self.doc.attr(node,"checked").is_some())));
            }
        }
        if matches!(property, "value" | "defaultValue") && self.input_receiver(object) {
            let node = self.node(object)?;
            if self.created_file_input(node) {
                return if property == "value" { Ok(Some(Value::String(String::new()))) }
                    else { Ok(Some(self.element_optional_attribute_string_get(object, "value")?
                        .unwrap_or_else(|| Value::String(String::new())))) };
            }
        }
        if self.text_input_default_property(object,property) {
            let node=self.node(object)?;
            let fresh = self.fresh_text_input(node);
            let checkable = self.owned_native_checkbox(node) || self.owned_native_radio(node);
            let live_editor = property == "value" && !fresh && !checkable;
            let raw = self.doc.attr(node, if property == "name" { "name" } else { "value" })
                .unwrap_or(if checkable && property == "value" { "on" } else { "" });
            let size = if live_editor {
                self.forms.controls[&node].value.chars.iter().map(|ch| ch.len_utf8()).sum()
            } else { raw.len() };
            if size>self.state.limits.host.string_bytes {return Err("Text INPUT result exceeds the DOM string allowance.".into());}
            // A read may materialize native state, but a failed result-copy or
            // admission check must never publish that state.
            self.state.copies(size)?;
            let plan = if fresh { Some(self.prepare_created_input_plan(node,None,None)?) } else { None };
            let text = if live_editor {
                self.forms.controls[&node].value.text()
            } else if fresh && property == "value" {
                let Some(forms::InputPlan::Admit { controls, .. }) = &plan else { unreachable!() };
                controls[&node].value.text()
            } else {
                // Admission only stages form state; reborrow the unchanged DOM
                // default after preparing it. The result copy was charged above.
                self.doc.attr(node, if property == "name" { "name" } else { "value" })
                    .unwrap_or(if checkable && property == "value" { "on" } else { "" }).to_owned()
            };
            if let Some(plan) = plan { self.state.replace_bytes(0,plan.retained_bytes())?; plan.commit(self.forms); }
            return Ok(Some(Value::String(text)));
        }
        if self.button_type_property(object,property) {
            let node=self.node(object)?;
            let raw=self.doc.attr(node,"type").unwrap_or("");
            let explicit=["submit","reset","button"].into_iter().find(|kind|raw.eq_ignore_ascii_case(kind));
            // HTML's Auto state is a submit button except command buttons and
            // a button whose immediate parent is SELECT. This is metadata only;
            // command activation and type mutation retain their own boundaries.
            let text=explicit.unwrap_or_else(|| if self.doc.attr(node,"command").is_none()
                && self.doc.attr(node,"commandfor").is_none()
                && !self.state.tree.parents.get(node).copied().flatten().is_some_and(|parent|
                    self.doc.nodes[parent].namespace == crate::html::Namespace::Html && tag(self.doc,parent)=="select")
                {"submit"} else {"button"});
            return self.string(text).map(Some);
        }
        Ok(None)
    }

    pub(super) fn prepare_input_attribute(&mut self, node: usize, name: &crate::html::AttributeName,
        value: Option<&str>) -> Result<Option<forms::InputPlan>, String> {
        if name.html_is("type") && self.detached_file_type_change(node, value.unwrap_or("")) {
            return Ok(None);
        }
        if name.html_is("type") && self.checkable_hidden_transition(node,value) {
            let attribute = self.doc.dom_attr(node,"value").map(|v|v.scalar()).transpose()?;
            let bytes = attribute.map_or(0,str::len);
            self.state.work(self.forms.default_scan_work().saturating_add(bytes))?;
            self.state.copies(bytes.checked_mul(6).ok_or("Checkable hidden transition copy overflow.")?)?;
            script_text_content::deadline(self.state)?;
            return self.forms.prepare_checkable_hidden(node,attribute).map(Some);
        }
        if name.html_is("type") && self.hidden_checkable_transition(node,value) {
            let attribute = self.doc.dom_attr(node,"value").map(|v|v.scalar()).transpose()?;
            let bytes = attribute.map_or(2,str::len);
            self.state.work(self.forms.default_scan_work().saturating_mul(2).saturating_add(bytes))?;
            self.state.copies(bytes.checked_mul(6).and_then(|n|n.checked_add(self.forms.controls.len().saturating_mul(std::mem::size_of::<usize>()))).ok_or("Hidden checkable transition copy overflow.")?)?;
            script_text_content::deadline(self.state)?;
            let kind = if value.is_some_and(|v|v.eq_ignore_ascii_case("radio")) { Kind::Radio } else { Kind::Checkbox };
            return self.forms.prepare_noncheckable_checkable(node,kind,attribute).map(Some);
        }
        if name.html_is("type") && self.checkable_kind_transition(node,value) {
            self.state.work(self.forms.default_scan_work().saturating_add(self.forms.controls.len()))?;
            self.state.copies(self.forms.controls.len().checked_mul(std::mem::size_of::<usize>()).ok_or("Checkable transition copy overflow.")?)?;
            script_text_content::deadline(self.state)?;
            let kind = if value.is_some_and(|v|v.eq_ignore_ascii_case("radio")) { Kind::Radio } else { Kind::Checkbox };
            return self.forms.prepare_checkable_type(node,kind).map(Some);
        }
        if name.html_is("type") && self.default_mode_text_transition(node,value) {
            let attribute = self.doc.dom_attr(node,"value").map(|v|v.scalar()).transpose()?;
            let bytes = attribute.map_or(0,str::len);
            self.state.work(self.forms.default_scan_work().saturating_add(bytes).saturating_add(value.map_or(1,str::len)))?;
            self.state.copies(bytes.checked_mul(6).ok_or("Text transition copy accounting overflow.")?)?;
            script_text_content::deadline(self.state)?;
            let state = forms::TextInputState::from_type(value,self.doc.attr(node,"multiple").is_some());
            return self.forms.prepare_default_text(node,attribute,state,value.is_some_and(|s|s.eq_ignore_ascii_case("password"))).map(Some);
        }
        if name.html_is("type") && self.text_checkable_transition(node,value) {
            let c=&self.forms.controls[&node];
            let live_bytes=c.value.chars.iter().map(|ch|ch.len_utf8()).sum::<usize>();
            let copy=live_bytes.max(self.doc.attr(node,"value").map_or(2,str::len));
            self.state.work(self.forms.default_scan_work().saturating_mul(2).saturating_add(copy))?;
            self.state.copies(copy.checked_mul(8).and_then(|n|n.checked_add(self.forms.controls.len().saturating_mul(std::mem::size_of::<usize>()))).ok_or("INPUT transition copy overflow.")?)?;
            script_text_content::deadline(self.state)?;
            let live=self.forms.controls[&node].value.text();
            let attribute=if live.is_empty(){self.doc.attr(node,"value")}else{Some(live.as_str())};
            let kind=if value.is_some_and(|s|s.eq_ignore_ascii_case("radio")){Kind::Radio}else{Kind::Checkbox};
            return self.forms.prepare_noncheckable_checkable(node,kind,attribute).map(Some);
        }
        if self.native_text_input(node) && (name.html_is("type") && forms::input_kind(value.unwrap_or("")) == Kind::Text
            || name.html_is("multiple") && self.doc.attr(node,"type").is_some_and(|kind|kind.eq_ignore_ascii_case("email"))) {
            let c = &self.forms.controls[&node];
            let copy = c.value.chars.len().checked_mul(std::mem::size_of::<char>()).ok_or("Input state storage overflow.")?;
            self.state.work(value.map_or(1, |value|value.len().saturating_add(1)).saturating_add(c.value.chars.len()))?;
            self.state.copies(copy)?;
            script_text_content::deadline(self.state)?;
            let kind = if name.html_is("type") { value } else { self.doc.attr(node,"type") };
            let multiple = if name.html_is("multiple") { value.is_some() } else { self.doc.attr(node,"multiple").is_some() };
            let state = forms::TextInputState::from_type(kind,multiple);
            return self.forms.prepare_text_state(node,state,kind.is_some_and(|value|value.eq_ignore_ascii_case("password"))).map(Some);
        }
        if name.html_is("checked") && self.input_receiver(node_handle(node)) {
            if let Some(control) = self.forms.controls.get(&node) {
                let present = value.is_some();
                let synchronize = self.doc.attr(node,"checked").is_some() != present;
                if control.kind == Kind::Radio && !control.dirty_checked && synchronize && present {
                    self.state.work(self.forms.controls.len())?;
                    self.state.copies(self.forms.controls.values().map(|c| c.name.len()).sum())?;
                } else { self.state.work(1)?; }
                return Ok(Some(forms::InputPlan::Checked { node, present, synchronize }));
            }
            return Ok(None);
        }
        if !(name.html_is("value") || name.html_is("name") || name.html_is("type")) { return Ok(None); }
        if name.html_is("type") && value.is_some_and(|value| forms::input_kind(value) != Kind::Text && !value.eq_ignore_ascii_case("checkbox") && !value.eq_ignore_ascii_case("radio")) { return Ok(None); }
        if self.fresh_text_input(node) { return self.prepare_created_input_plan(node,Some((&name.qualified,value)),None).map(Some); }
        if name.html_is("type") { return Ok(None); }
        if name.html_is("value") && (self.owned_native_checkbox(node) || self.owned_native_radio(node)) {
            let bytes = value.map_or(2,str::len);
            self.state.work(self.forms.default_scan_work().saturating_add(bytes).saturating_add(self.forms.controls.len()))?;
            // Raw initial text, the four-byte editor, and the bounded caption
            // are prepared privately before the attribute's own preflight.
            self.state.copies(bytes.checked_mul(6).ok_or("Checkable INPUT value copy accounting overflow.")?)?;
            return self.forms.prepare_checkable_value(node,value).map(Some);
        }
        if !(self.native_text_input(node) || name.html_is("name") && (self.owned_native_checkbox(node) || self.owned_native_radio(node))) { return Ok(None); }
        let scanned=self.forms.default_scan_work();
        let input=value.map_or(0,str::len);
        self.state.work(scanned.saturating_add(input).saturating_add(self.forms.controls.len()))?;
        // One raw default plus at most one four-byte-per-character editor;
        // charge this upper bound before prepare makes the first allocation.
        self.state.copies(input.checked_mul(5).ok_or("Text INPUT default copy accounting overflow.")?)?;
        let plan=if name.html_is("name") { self.forms.prepare_input_name(node,value)? }
            else { forms::InputPlan::Default(self.forms.prepare_text_default(node,value)?) };
        // Native values have their own finite form payload allowance. DOM
        // retained-byte accounting continues to cover the content attribute;
        // native bytes that were never charged are never subtracted from it.
        Ok(Some(plan))
    }
}

#[cfg(test)]
#[path="script_text_input_tests.rs"]
mod tests;

#[cfg(test)]
#[path="script_created_text_input_tests.rs"]
mod created_tests;

#[cfg(test)]
#[path="script_email_url_input_tests.rs"]
mod email_url_tests;

#[cfg(test)]
#[path="script_input_checkable_transition_tests.rs"]
mod checkable_transition_tests;

#[cfg(test)]
#[path="script_connected_input_transition_tests.rs"]
mod connected_input_transition_tests;

#[cfg(test)]
#[path="script_checkable_text_transition_tests.rs"]
mod checkable_text_transition_tests;

#[cfg(test)]
#[path="script_checkable_kind_transition_tests.rs"]
mod checkable_kind_transition_tests;

#[cfg(test)]
#[path="script_hidden_text_transition_tests.rs"]
mod hidden_text_transition_tests;

#[cfg(test)]
#[path="script_hidden_checkable_transition_tests.rs"]
mod hidden_checkable_transition_tests;

#[cfg(test)]
#[path="script_checkable_hidden_transition_tests.rs"]
mod checkable_hidden_transition_tests;
