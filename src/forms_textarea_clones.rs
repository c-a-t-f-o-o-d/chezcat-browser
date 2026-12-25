//! Native text-editor copies remain private until the detached DOM plan commits.
use super::*;

impl Forms {
    pub(crate) fn prepare_text_editor_clones(
        &self,
        doc: &Document,
        sources: &[(usize, usize)],
        deep: bool,
        retained_limit: usize,
        mut charge: impl FnMut(usize, usize) -> Result<(), String>,
    ) -> Result<SelectFormPlan, String> {
        if self.controls.len().saturating_add(sources.len()) > MAX_CONTROLS {
            return Err("Native form control limit reached before textarea cloning.".into());
        }
        charge(self.default_scan_work(), 0)?;
        let mut payload = self.text_payload(None)?;
        let mut plan = SelectFormPlan {
            additions: BTreeMap::new(),
            metadata: Vec::new(),
            radio_checked: Vec::new(),
            retained_bytes: 0,
        };
        for &(source, destination) in sources {
            let original = self
                .controls
                .get(&source)
                .filter(|control| matches!(control.kind,Kind::TextArea|Kind::Text))
                .ok_or("Cloning requires an existing native HTML text editor.")?;
            let input=original.kind==Kind::Text;
            let written;
            let child_text=if input {
                if !fragment_text_input(doc,source)||!doc.nodes[source].children.is_empty(){return Err("Cloning requires an empty default/text INPUT.".into());}
                doc.attr(source,"value").unwrap_or("")
            }else{
                // The default value is the text of the children.
                written=doc.nodes[source].children.iter().filter_map(|&child|match &doc.nodes[child].kind{
                    NodeKind::Text(text)|NodeKind::Cdata(text)=>Some(&**text),_=>None}).collect::<String>();
                written.as_str()
            };
            if destination < doc.nodes.len()
                || self.controls.contains_key(&destination)
                || plan.additions.contains_key(&destination)
            {
                return Err("Textarea clone native identity is already owned.".into());
            }
            let raw_default = if input || deep { child_text } else { "" };
            let name = doc.attr(source, "name").unwrap_or("");
            let caption = doc.attr(source, "value").unwrap_or("");
            let scan = raw_default
                .len()
                .saturating_mul(2)
                .saturating_add(
                    original
                        .value
                        .chars
                        .len()
                        .saturating_mul(std::mem::size_of::<char>()),
                )
                .saturating_add(name.len())
                .saturating_add(caption.len())
                .saturating_add(doc.attr(source, "maxlength").map_or(0, str::len))
                .saturating_add(doc.attr(source, "tabindex").map_or(0, str::len))
                .saturating_add(1);
            charge(scan, 0)?;
            if name.len() > MAX_QUERY || raw_default.encode_utf16().count() > MAX_VALUE_UNITS {
                return Err("Textarea clone name/default limit reached.".into());
            }
            let (units, live_bytes) =
                original
                    .value
                    .chars
                    .iter()
                    .fold((0usize, 0usize), |(units, bytes), ch| {
                        (
                            units.saturating_add(ch.len_utf16()),
                            bytes.saturating_add(ch.len_utf8()),
                        )
                    });
            if !input && units > MAX_VALUE_UNITS {
                return Err("Textarea clone live value exceeds the native editor limit.".into());
            }
            let initial_bytes = if input {raw_default.len()}else{normalized_chars(raw_default).map(char::len_utf8).sum::<usize>()};
            payload = payload
                .checked_add(name.len())
                .and_then(|bytes| bytes.checked_add(initial_bytes.max(live_bytes)))
                .ok_or("Textarea clone form payload overflow.")?;
            if payload > MAX_TOTAL_VALUE_BYTES {
                return Err(
                    "Combined form names, values and defaults exceed 128 KiB during cloning."
                        .into(),
                );
            }
            let caption_bytes = caption.chars().take(256).map(char::len_utf8).sum::<usize>();
            let editor_bytes = original
                .value
                .chars
                .len()
                .checked_mul(std::mem::size_of::<char>())
                .ok_or("Textarea clone editor size overflow.")?;
            let retained = name
                .len()
                .checked_add(initial_bytes)
                .and_then(|bytes| bytes.checked_add(caption_bytes))
                .and_then(|bytes| bytes.checked_add(editor_bytes))
                .ok_or("Textarea clone retained payload overflow.")?;
            plan.retained_bytes = plan
                .retained_bytes
                .checked_add(retained)
                .ok_or("Textarea clone retained payload overflow.")?;
            if plan.retained_bytes > retained_limit {
                return Err(
                    "DOM retained text/attribute growth limit reached during textarea cloning."
                        .into(),
                );
            }
            charge(0, retained)?;

            let mut initial = String::new();
            initial
                .try_reserve(initial_bytes)
                .map_err(|_| "Textarea clone default reservation failed.")?;
            if input {initial.push_str(raw_default);}else{initial.extend(normalized_chars(raw_default));}
            let mut value = Editor::default();
            value
                .chars
                .try_reserve(original.value.chars.len())
                .map_err(|_| "Textarea clone editor reservation failed.")?;
            value.chars.extend_from_slice(&original.value.chars);
            value.cursor = value.chars.len();
            value.anchor = value.cursor;
            let (control, actual_retained) = select_fragments::fragment_editor_control_with_value(
                doc,
                source,
                original.kind,
                name,
                initial,
                value,
                original.dirty_value,
            )?;
            debug_assert_eq!(actual_retained, retained);
            plan.additions.insert(destination, control);
        }
        Ok(plan)
    }

    /// Give an unpublished imported control the changed state of its inert copy.
    pub(crate) fn restore_copied_state(
        &self,
        plan: &mut SelectFormPlan,
        node: usize,
        value: Option<&Editor>,
        checked: Option<bool>,
        retained_limit: usize,
        mut charge: impl FnMut(usize, usize) -> Result<(), String>,
    ) -> Result<(), String> {
        let Some(control) = plan.additions.get_mut(&node) else { return Ok(()); };
        if let Some(checked) = checked.filter(|_| matches!(control.kind, Kind::Checkbox | Kind::Radio)) {
            control.checked = checked;
            control.dirty_checked = true;
        }
        let Some(value) = value.filter(|_| matches!(control.kind, Kind::Text | Kind::TextArea)) else { return Ok(()); };
        let bytes = value.chars.len().checked_mul(std::mem::size_of::<char>()).ok_or("Imported control value overflow.")?;
        charge(self.default_scan_work().saturating_add(value.chars.len()), bytes)?;
        let mut chars = Vec::new();
        chars.try_reserve_exact(value.chars.len()).map_err(|_| "Imported control value reservation failed.")?;
        chars.extend_from_slice(&value.chars);
        plan.retained_bytes = plan.retained_bytes
            .saturating_sub(control.value.chars.capacity() * std::mem::size_of::<char>())
            .checked_add(chars.capacity() * std::mem::size_of::<char>())
            .filter(|bytes| *bytes <= retained_limit)
            .ok_or("Imported control value exceeds the retained allowance.")?;
        control.value.cursor = chars.len();
        control.value.anchor = chars.len();
        control.value.offset = 0;
        control.value.chars = chars;
        control.dirty_value = true;
        let payload = plan.additions.values().try_fold(self.text_payload(None)?, |total, control|
            total.checked_add(text_inputs::control_payload(control)?).ok_or_else(|| String::from("Native form payload overflow.")))?;
        if payload > MAX_TOTAL_VALUE_BYTES {
            return Err("Combined form names, values and defaults exceed 128 KiB during import.".into());
        }
        Ok(())
    }
}
