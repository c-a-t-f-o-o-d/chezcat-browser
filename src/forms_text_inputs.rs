//! Prepared native INPUT admission and reflection. Existing editors are
//! updated in place; DOM callers publish these plans only after preflight.
use super::*;

pub(crate) enum InputPlan {
    TextType { node: usize, password: bool, state: TextInputState, value: Option<Editor> },
    Admit { controls: BTreeMap<usize, Control>, retained_bytes: usize },
    Name { node: usize, name: String },
    RadioName { node: usize, name: String, uncheck: Vec<usize> },
    Live { node: usize, value: Option<Editor> },
    CheckableValue { node: usize, initial: String, value: Editor, transition: Option<(Kind, Vec<usize>)>, native_growth: usize },
    CheckableType { node: usize, kind: Kind, uncheck: Vec<usize> },
    CheckableText { node: usize, initial: String, value: Editor, state: TextInputState, password: bool },
    CheckableHidden { node: usize, initial: String, value: Editor },
    Default(TextDefaultPlan),
    Checked { node: usize, present: bool, synchronize: bool },
}
impl InputPlan {
    pub(crate) fn retained_bytes(&self) -> usize {
        match self { Self::CheckableHidden { initial, value, .. } => initial.capacity().saturating_add(value.chars.capacity().saturating_mul(std::mem::size_of::<char>())), Self::CheckableType { uncheck, .. } => uncheck.capacity().saturating_mul(std::mem::size_of::<usize>()), Self::CheckableText { initial, value, .. } => initial.capacity().saturating_add(value.chars.capacity().saturating_mul(std::mem::size_of::<char>())), Self::Admit { retained_bytes, .. } => *retained_bytes, Self::CheckableValue { initial, value, transition: Some((_, peers)), .. } => initial.capacity().saturating_add(value.chars.capacity().saturating_mul(std::mem::size_of::<char>())).saturating_add(peers.capacity().saturating_mul(std::mem::size_of::<usize>())), Self::CheckableValue { native_growth, .. } => *native_growth, _ => 0 }
    }
    pub(crate) fn commit(self, forms: &mut Forms) {
        match self {
            Self::TextType { node, password, state, value } => {
                let control = forms.controls.get_mut(&node).expect("Prepared text INPUT");
                control.password = password; control.text_state = state;
                control.caption.clear();
                if let Some(value) = value { control.value = value; }
            },
            Self::Admit { mut controls, .. } => forms.controls.append(&mut controls),
            Self::Name { node, name } => forms.controls.get_mut(&node).expect("Prepared INPUT").name = name,
            Self::RadioName { node, name, uncheck } => {
                forms.controls.get_mut(&node).expect("Prepared radio INPUT").name = name;
                for other in uncheck { forms.controls.get_mut(&other).expect("Prepared radio peer").checked = false; }
            }
            Self::Live { node, value } => {
                let control = forms.controls.get_mut(&node).expect("Prepared text INPUT");
                if let Some(value) = value { control.value = value; }
                control.dirty_value = true;
                control.last_value_change_user=false;
            }
            Self::CheckableValue { node, initial, value, transition, .. } => {
                let control = forms.controls.get_mut(&node).expect("Prepared checkable INPUT");
                control.initial = initial;
                control.value = value;
                control.caption.clear();
                if let Some((kind, uncheck)) = transition {
                    control.kind = kind; control.password = false;
                    for peer in uncheck { forms.controls.get_mut(&peer).expect("Prepared radio transition peer").checked = false; }
                }
            }
            Self::CheckableType { node, kind, uncheck } => {
                forms.controls.get_mut(&node).expect("Prepared checkable INPUT kind").kind = kind;
                for peer in uncheck { forms.controls.get_mut(&peer).expect("Prepared radio transition peer").checked = false; }
            },
            Self::CheckableText { node, initial, value, state, password } => {
                let control = forms.controls.get_mut(&node).expect("Prepared checkable-to-text INPUT");
                control.kind = Kind::Text; control.text_state = state; control.password = password;
                control.initial = initial; control.value = value; control.caption.clear();
                control.dirty_value = false; control.last_value_change_user = false;
            },
            Self::CheckableHidden { node, initial, value } => {
                let control = forms.controls.get_mut(&node).expect("Prepared checkable-to-hidden INPUT");
                control.kind = Kind::Hidden; control.password = false; control.text_state = TextInputState::Plain;
                control.initial = initial; control.value = value; control.caption.clear();
                // Default/on to default changes neither dirty flag nor checkedness.
            },
            Self::Default(plan) => plan.commit(forms),
            Self::Checked { node, present, synchronize } => {
                let control = forms.controls.get_mut(&node).expect("Prepared INPUT checkedness");
                control.initially_checked = present;
                if synchronize && !control.dirty_checked {
                    control.checked = present;
                    if present && control.kind == Kind::Radio { forms.check_radio(node); }
                }
            }
        }
    }

    pub(crate) fn set_created_indeterminate(&mut self, indeterminate: bool) -> Result<(), String> {
        let Self::Admit { controls, .. } = self else { return Err("Indeterminate admission requires a prepared new INPUT.".into()); };
        if controls.len() != 1 { return Err("Indeterminate admission requires exactly one new INPUT.".into()); }
        controls.values_mut().next().unwrap().indeterminate = indeterminate;
        Ok(())
    }

    pub(crate) fn set_created_checked(&mut self, checked: bool) -> Result<(), String> {
        let Self::Admit { controls, .. } = self else {
            return Err("Checkedness admission requires a prepared new INPUT.".into());
        };
        if controls.len() != 1 { return Err("Checkedness admission requires exactly one new INPUT.".into()); }
        let control = controls.values_mut().next().unwrap();
        control.checked = checked;
        control.dirty_checked = true;
        Ok(())
    }
}

fn copy_text(text: &str) -> Result<String, String> {
    let mut copy = String::new();
    copy.try_reserve(text.len()).map_err(|_| "Text INPUT string reservation failed.")?;
    copy.push_str(text);
    Ok(copy)
}
/// Shared constructor for parsed fragments and fresh created inputs. The
/// bridge separately validates prospective ancestry and created-node ownership.
pub(super) fn text_control(doc: &Document, node: usize, name: &str, initial: &str,
    live: Option<&str>) -> Result<(Control, usize), String> {
    if !fragment_text_input(doc, node) || doc.attr(node, "form").is_some() || !doc.nodes[node].children.is_empty() {
        return Err("Text INPUT admission requires an empty HTML default/text input without explicit form association.".into());
    }
    let text = live.unwrap_or(initial);
    if name.len() > MAX_QUERY || initial.encode_utf16().count() > MAX_VALUE_UNITS {
        return Err("Text INPUT name/default/value limit reached; no control was admitted.".into());
    }
    let text_state = TextInputState::from_document(doc, node);
    if text_state.sanitized_lengths(text).0 > MAX_VALUE_UNITS {
        return Err("Text INPUT name/default/value limit reached; no control was admitted.".into());
    }
    let value = text_state.editor(text)?;
    let password = doc.attr(node, "type").is_some_and(|value| value.eq_ignore_ascii_case("password"));

    let retained = name.len().checked_add(initial.len())
        .and_then(|bytes| bytes.checked_add(value.chars.len().checked_mul(std::mem::size_of::<char>())?))
        .ok_or("Text INPUT retained payload overflow.")?;
    Ok((Control { owner: None, group_root: node, kind: Kind::Text, value, password, text_state, dirty_value: live.is_some(), last_value_change_user: false,
        name: copy_text(name)?, caption: String::new(), disabled: doc.attr(node, "disabled").is_some(),
        readonly: doc.attr(node, "readonly").is_some(), required: doc.attr(node, "required").is_some(),
        checked: doc.attr(node, "checked").is_some(), indeterminate: false, dirty_checked: false,
        max_length: input_max_length(doc.attr(node,"maxlength")),
        tab_index: doc.attr(node, "tabindex").and_then(parse_tab_index).unwrap_or(0), select: None,
        button_element: false, initial: copy_text(initial)?, initially_checked: doc.attr(node, "checked").is_some(), image_point: (0, 0) }, retained))
}

pub(super) fn control_payload(control: &Control) -> Result<usize, String> {
    let live = control.value.chars.iter().map(|ch| ch.len_utf8()).sum::<usize>();
    let mut bytes = control.name.len().checked_add(control.initial.len().max(live)).ok_or("Native form payload overflow.")?;
    if let Some(select) = &control.select {
        for option in &select.options {
            bytes = bytes.checked_add(option.value.len()).and_then(|bytes| bytes.checked_add(option.label.len()))
                .ok_or("Native option payload overflow.")?;
        }
        for row in &select.rows { if let SelectRow::Group { label, .. } = row {
            bytes = bytes.checked_add(label.len()).ok_or("Native group payload overflow.")?;
        } }
    }
    Ok(bytes)
}

impl Forms {
    // Prepared mutations supply both default and live byte lengths. Replacing
    // an old default must not leave its larger length in the aggregate bound.
    pub(super) fn text_payload(&self, changed: Option<(usize, &str, usize, usize)>) -> Result<usize, String> {
        if self.limited || self.controls.len() > MAX_CONTROLS {
            return Err("Native form limits already exceeded; no text INPUT was changed.".into());
        }
        let mut bytes = 0usize;
        for (&node, control) in &self.controls {
            let payload = if let Some((_, name, initial, live)) = changed.filter(|(changed, _, _, _)| *changed == node) {
                if name.len() > MAX_QUERY { return Err("A text INPUT name is limited to 8192 bytes.".into()); }
                name.len().checked_add(initial.max(live)).ok_or("Text INPUT payload overflow.")?
            } else {
                if control.name.len() > MAX_QUERY { return Err("A form control name exceeds 8192 bytes.".into()); }
                control_payload(control)?
            };
            bytes = bytes.checked_add(payload).ok_or("Native form payload overflow.")?;
            if bytes > MAX_TOTAL_VALUE_BYTES { return Err("Combined form names, values and defaults exceed 128 KiB.".into()); }
        }
        Ok(bytes)
    }

    pub(crate) fn prepare_input_name(&self, node: usize, name: Option<&str>) -> Result<InputPlan, String> {
        let control = self.controls.get(&node).filter(|control| matches!(control.kind, Kind::Text | Kind::Checkbox | Kind::Radio))
            .ok_or("Name update requires a native text or checkable INPUT.")?;
        let name = name.unwrap_or("");
        let live = control.value.chars.iter().map(|ch| ch.len_utf8()).sum();
        self.text_payload(Some((node, name, control.initial.len(), live)))?;
        if control.kind == Kind::Radio {
            let mut uncheck = Vec::new();
            if control.checked && !name.is_empty() && control.name != name {
                uncheck.try_reserve(self.controls.len()).map_err(|_| "Radio name group reservation failed.")?;
                uncheck.extend(self.controls.iter().filter_map(|(&other,c)|
                    (other != node && c.kind == Kind::Radio && c.group_root == control.group_root
                        && c.owner == control.owner && c.name == name).then_some(other)));
            }
            return Ok(InputPlan::RadioName { node, name: copy_text(name)?, uncheck });
        }
        Ok(InputPlan::Name { node, name: copy_text(name)? })
    }

    pub(crate) fn prepare_text_live(&self, node: usize, text: &str) -> Result<InputPlan, String> {
        let control = self.controls.get(&node).filter(|control| control.kind == Kind::Text)
            .ok_or("Value update requires a native text INPUT.")?;
        let (units, bytes) = control.text_state.sanitized_lengths(text);
        if units > MAX_VALUE_UNITS { return Err("A form value is limited to 4096 UTF-16 units.".into()); }
        self.text_payload(Some((node, &control.name, control.initial.len(), bytes)))?;
        let same = control.text_state.sanitized_equals(text, &control.value.chars);
        Ok(InputPlan::Live { node, value: if same { None } else { Some(control.text_state.editor(text)?) } })
    }

    pub(crate) fn prepare_text_state(&self, node: usize, state: TextInputState, password: bool) -> Result<InputPlan, String> {
        let c = self.controls.get(&node).filter(|c| c.kind == Kind::Text).ok_or("Text state requires a native input.")?;
        let value = if c.text_state == state { None } else {
            let mut value = Editor::default();
            value.chars.try_reserve_exact(c.value.chars.len()).map_err(|_| "Could not reserve changed input state.")?;
            value.chars.extend_from_slice(&c.value.chars);
            value.cursor=c.value.cursor; value.anchor=c.value.anchor; value.offset=c.value.offset;
            state.sanitize(&mut value);
            (value.chars != c.value.chars).then_some(value)
        };
        Ok(InputPlan::TextType { node, password, state, value })
    }

    /// Radio and checkbox values use default/on mode: both IDL reflections
    /// update the raw attribute, without changing either dirty flag or checkedness.
    pub(crate) fn prepare_checkable_value(&self, node: usize, attribute: Option<&str>) -> Result<InputPlan, String> {
        let control = self.controls.get(&node).filter(|control| matches!(control.kind, Kind::Checkbox | Kind::Radio))
            .ok_or("Default/on value update requires a native radio or checkbox INPUT.")?;
        self.prepare_checkable_contents(node, control, attribute, None)
    }

    /// Default/on to default/on changes preserve the existing editor and both
    /// dirty flags. Only kind and checked radio peers are committed.
    pub(crate) fn prepare_checkable_type(&self, node: usize, kind: Kind) -> Result<InputPlan, String> {
        let control = self.controls.get(&node).filter(|c| matches!(c.kind, Kind::Checkbox | Kind::Radio))
            .ok_or("Kind transition requires a native checkable INPUT.")?;
        if !matches!(kind, Kind::Checkbox | Kind::Radio) { return Err("Expected checkable INPUT state.".into()); }
        let uncheck = self.checkable_transition_peers(node, control, kind)?;
        Ok(InputPlan::CheckableType { node, kind, uncheck })
    }

    fn checkable_transition_peers(&self, node: usize, control: &Control, kind: Kind) -> Result<Vec<usize>, String> {
        let mut uncheck = Vec::new();
        if kind == Kind::Radio && control.checked && !control.name.is_empty() {
            uncheck.try_reserve(self.controls.len()).map_err(|_| "Radio transition peer reservation failed.")?;
            uncheck.extend(self.controls.iter().filter_map(|(&other, c)|
                (other != node && c.kind == Kind::Radio && c.owner == control.owner
                    && c.group_root == control.group_root && c.name == control.name).then_some(other)));
        }
        Ok(uncheck)
    }

    pub(crate) fn prepare_default_text(&self, node: usize, attribute: Option<&str>, state: TextInputState, password: bool) -> Result<InputPlan, String> {
        let c = self.controls.get(&node).filter(|c| matches!(c.kind,Kind::Hidden|Kind::Checkbox|Kind::Radio))
            .ok_or("Text transition requires a native default-mode INPUT.")?;
        let text = attribute.unwrap_or("");
        if text.encode_utf16().count() > MAX_VALUE_UNITS { return Err("Text transition default exceeds the native INPUT value allowance.".into()); }
        let (units, bytes) = state.sanitized_lengths(text);
        if units > MAX_VALUE_UNITS { return Err("Text transition value exceeds the native INPUT value allowance.".into()); }
        self.text_payload(Some((node,&c.name,text.len(),bytes)))?;
        let initial = copy_text(text)?;
        let mut value = state.editor(text)?;
        if state == TextInputState::Plain { value.cursor = 0; value.anchor = 0; }
        Ok(InputPlan::CheckableText { node, initial, value, state, password })
    }

    pub(crate) fn prepare_checkable_hidden(&self, node: usize, attribute: Option<&str>) -> Result<InputPlan, String> {
        let control = self.controls.get(&node).filter(|c| matches!(c.kind,Kind::Checkbox|Kind::Radio))
            .ok_or("Hidden transition requires a native checkable INPUT.")?;
        // Hidden uses the content default, not the absent default/on value.
        let text = attribute.unwrap_or("");
        if text.encode_utf16().count() > MAX_VALUE_UNITS { return Err("Hidden transition value exceeds the native INPUT allowance.".into()); }
        self.text_payload(Some((node,&control.name,text.len(),text.len())))?;
        let initial = copy_text(text)?;
        let mut value = Editor::default();
        value.chars.try_reserve(text.chars().count()).map_err(|_| "Hidden transition editor reservation failed.")?;
        value.chars.extend(text.chars());
        Ok(InputPlan::CheckableHidden { node, initial, value })
    }

    pub(crate) fn prepare_noncheckable_checkable(&self, node: usize, kind: Kind, attribute: Option<&str>) -> Result<InputPlan, String> {
        let control = self.controls.get(&node).filter(|c| matches!(c.kind,Kind::Text|Kind::Hidden))
            .ok_or("Checkable transition requires a native text or hidden INPUT.")?;
        if !matches!(kind, Kind::Checkbox | Kind::Radio) { return Err("Expected checkable INPUT state.".into()); }
        let uncheck = self.checkable_transition_peers(node, control, kind)?;
        self.prepare_checkable_contents(node, control, attribute, Some((kind, uncheck)))
    }

    fn prepare_checkable_contents(&self, node: usize, control: &Control, attribute: Option<&str>, transition: Option<(Kind, Vec<usize>)>) -> Result<InputPlan, String> {
        let text = attribute.unwrap_or("on");
        if text.encode_utf16().count() > MAX_VALUE_UNITS {
            return Err("A checkable INPUT value is limited to 4096 UTF-16 units.".into());
        }
        self.text_payload(Some((node, &control.name, text.len(), text.len())))?;
        let mut initial = copy_text(text)?;
        let mut value = Editor::default();
        value.chars.try_reserve(text.chars().count()).map_err(|_| "Checkable INPUT editor reservation failed.")?;
        value.chars.extend(text.chars());
        if transition.is_none() {
            // Replacements reuse at least the old capacity. A shorter value
            // cannot make a later regrowth consume the same allowance twice.
            initial.try_reserve(control.initial.capacity().saturating_sub(initial.len()))
                .map_err(|_| "Checkable INPUT initial reservation failed.")?;
            value.chars.try_reserve(control.value.chars.capacity().saturating_sub(value.chars.len()))
                .map_err(|_| "Checkable INPUT editor reservation failed.")?;
        }
        value.cursor = value.chars.len();
        value.anchor = value.cursor;
        // An existing checkable value can grow its native editor even when
        // the replacement attribute occupies the same UTF-8 bytes. Charge
        // only positive native capacity growth to the DOM preflight.
        let native_growth = if transition.is_none() {
            let previous = control.initial.capacity().saturating_add(control.value.chars.capacity().saturating_mul(std::mem::size_of::<char>()));
            let prepared = initial.capacity().saturating_add(value.chars.capacity().saturating_mul(std::mem::size_of::<char>()));
            prepared.saturating_sub(previous)
        } else { 0 };
        Ok(InputPlan::CheckableValue { node, initial, value, transition, native_growth })
    }

    pub(crate) fn prepare_created_input(&self, doc: &Document, node: usize,
        kind: Kind, name: &str, initial: &str, live: Option<&str>) -> Result<InputPlan, String> {
        if self.controls.contains_key(&node) || self.controls.len() >= MAX_CONTROLS {
            return Err("Native form control limit reached or INPUT identity already admitted.".into());
        }
        let bytes = self.text_payload(None)?;
        let (control, retained_bytes) = match kind {
            Kind::Checkbox | Kind::Radio if live.is_none() => select_fragments::fragment_editor_control(doc, node, kind, name, initial)?,
            Kind::Text => text_control(doc, node, name, initial, live)?,
            _ => return Err("Unsupported created INPUT admission.".into()),
        };
        if bytes.checked_add(control_payload(&control)?).is_none_or(|bytes| bytes > MAX_TOTAL_VALUE_BYTES) {
            return Err("Combined form names, values and defaults exceed 128 KiB.".into());
        }
        let mut controls = BTreeMap::new(); controls.insert(node, control);
        Ok(InputPlan::Admit { controls, retained_bytes })
    }

    pub(crate) fn add_created_inputs(&self, doc: &Document, nodes: &[usize], plan: &mut SelectFormPlan) -> Result<(), String> {
        if self.controls.len().saturating_add(plan.additions.len()).saturating_add(nodes.len()) > MAX_CONTROLS {
            return Err("Native form control limit reached before created INPUT insertion.".into());
        }
        let mut bytes = self.text_payload(None)?;
        for control in plan.additions.values() { bytes = bytes.checked_add(control_payload(control)?).ok_or("Native form payload overflow.")?; }
        for &node in nodes {
            if self.controls.contains_key(&node) || plan.additions.contains_key(&node) { return Err("Created INPUT native identity is already owned.".into()); }
            let name = doc.attr(node, "name").unwrap_or("");
            let (mut control, retained) = if doc.attr(node, "type").is_some_and(|s| s.eq_ignore_ascii_case("file")) {
                if doc.nodes[node].namespace != crate::html::Namespace::Html || tag(doc, node) != "input"
                    || !doc.nodes[node].children.is_empty() || doc.attr(node, "form").is_some() {
                    return Err("File INPUT admission requires an empty HTML input without explicit form association.".into());
                }
                // The native unsupported kind is non-focusable and refuses
                // submission of a named control. Never copy a filename from markup.
                select_fragments::fragment_editor_control(doc, node, Kind::Unsupported, name, "")?
            } else {
                text_control(doc, node, name, doc.attr(node, "value").unwrap_or(""), None)?
            };
            // An untouched input starts with its caret at the beginning,
            // regardless of whether a script read its value before insertion.
            control.value.cursor = 0;
            control.value.anchor = 0;
            bytes = bytes.checked_add(control_payload(&control)?).ok_or("Native form payload overflow.")?;
            if bytes > MAX_TOTAL_VALUE_BYTES { return Err("Combined form names, values and defaults exceed 128 KiB.".into()); }
            plan.retained_bytes = plan.retained_bytes.checked_add(retained).ok_or("Text INPUT retained payload overflow.")?;
            plan.additions.insert(node, control);
        }
        plan.metadata.try_reserve(nodes.len()).map_err(|_| "Text INPUT owner plan reservation failed.")?;
        Ok(())
    }
}
