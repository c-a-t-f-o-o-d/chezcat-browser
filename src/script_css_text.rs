//! Native whole declaration serialization and atomic attribute replacement.
use super::*;

/// These shorthands also set properties that the bridge does not list, so a
/// block keeps each one as a single declaration instead of expanding it.
fn whole_shorthand(item: &str) -> Option<(&'static str, &str)> {
    let (key, raw) = script_inline_style::declaration(item)?;
    ["background", "font", "text-decoration"].into_iter()
        .find(|name| key.eq_ignore_ascii_case(name)).map(|name| (name, raw))
}

impl Bridge<'_> {
    fn css_text_declarations(&mut self, source: &str) -> Result<Vec<(String, String, bool)>, String> {
        let mut result = Vec::new();
        let (mut start, mut offset) = (0, 0);
        let plain = |state: &mut State, text: &str, result: &mut Vec<(String, String, bool)>| -> Result<(), String> {
            let mut meter = crate::css::CssBudget::new(&mut state.host_work, &mut state.copy_work);
            result.extend(crate::css::inline_text_declarations(text, script_inline_style::PROPERTIES, &mut meter)?);
            Ok(())
        };
        for item in crate::css::declaration_items(source) {
            let begin = offset;
            offset = (offset + item.len() + 1).min(source.len());
            let Some((name, raw)) = whole_shorthand(item) else { continue; };
            plain(self.state, &source[start..begin], &mut result)?;
            start = offset;
            self.state.work(raw.len())?;
            self.state.copies(raw.len())?;
            let clean = crate::css::without_comments(raw);
            let (value, important) = crate::css::declaration_priority(&clean);
            let value = value.trim();
            if value.is_empty() || name == "font" && !script_inline_style::font_shorthand_valid(value, self.state)? { continue; }
            result.push((name.to_owned(), value.to_owned(), important));
        }
        plain(self.state, &source[start..], &mut result)?;
        Ok(result)
    }
    fn css_text_block(&mut self, source: &str, cssom: bool) -> Result<String, String> {
        if source.len() > self.state.limits.host.string_bytes {
            return Err("Inline CSS exceeds the string limit.".into());
        }
        self.state.work(1 + source.len().saturating_mul(16))?;
        self.state.copies(source.len().saturating_mul(64))?;
        let declarations = self.css_text_declarations(source)?;
        let mut winners: Vec<(String, String, bool)> = Vec::new();
        winners
            .try_reserve_exact(declarations.len())
            .map_err(|_| "Cannot reserve CSSOM declaration winners.")?;
        for (name, raw, important) in declarations {
            if validate_css_value(&name, &raw, self.state.limits.host.string_bytes).is_err() { continue; }
            let value = if matches!(name.as_str(), "transform" | "translate") {
                match if name == "translate" { script_transform::normalize_property(&raw, self.state, &name)? } else { script_transform::normalize(&raw, self.state)? } {
                    Ok(value) => value,
                    Err(_) => continue,
                }
            } else if name=="z-index"{let Some(value)=crate::css::z_index::specified(&raw)else{continue;};value
            } else if name=="order"{let Some(value)=script_inline_style::normalize_order(&raw,self.state)?else{continue;};value
            } else if crate::css::grid_alignment_property(&name){let Some(value)=script_inline_style::normalize_grid_alignment(&name,&raw,self.state)?else{continue;};value
            } else if name=="grid-template-columns"{let Some(value)=script_inline_style::normalize_grid_columns(&raw,self.state)?else{continue;};value
            } else if matches!(name.as_str(),"visibility"|"pointer-events"){
                let Some(value)=crate::css::specified_interaction_value(&name,&raw)else{continue;};value
            } else if name == "opacity" {
                let Some(value) = metered_opacity(&raw, self.state)? else {
                    continue;
                };
                value.serialize()?
            } else if name == "animation-timing-function" {
                let Some(value) = script_inline_style::normalize_easing(
                    &raw,
                    self.state,
                    if cssom {
                        script_inline_style::EasingText::Cssom
                    } else {
                        script_inline_style::EasingText::Specified
                    },
                )?
                else {
                    continue;
                };
                value
            } else {
                raw
            };
            self.state.work(winners.len())?;
            if let Some(index) = winners.iter().position(|(key, _, _)| key == &name) {
                if winners[index].2 && !important {
                    continue;
                }
                winners.remove(index);
                winners.push((name, value, important));
            } else {
                winners.push((name, value, important));
            }
        }
        let bytes = winners
            .iter()
            .try_fold(0usize, |n, (name, value, important)| {
                n.checked_add(name.len())?
                    .checked_add(value.len())?
                    .checked_add(if *important { 15 } else { 4 })
            })
            .ok_or("CSSOM serialized length overflow.")?;
        if bytes > self.state.limits.host.string_bytes {
            return Err("CSSOM serialization exceeds the string limit.".into());
        }
        self.state.copies(bytes)?;
        let mut result = String::new();
        result
            .try_reserve_exact(bytes)
            .map_err(|_| "Cannot reserve CSSOM serialization.")?;
        for (name, value, important) in winners {
            if !result.is_empty() {
                result.push(' ');
            }
            result.push_str(&name);
            result.push_str(": ");
            result.push_str(&value);
            if important {
                result.push_str(" !important");
            }
            result.push(';');
        }
        Ok(result)
    }
    pub(super) fn get_css_text(&mut self, node: usize) -> Result<Value, String> {
        let raw = self.doc.attr(node, "style").unwrap_or("");
        self.state.copies(raw.len())?;
        let raw = script_clone_node::copy_text(raw)?;
        if let Some(records) = self.doc.pending_scroll_styles.get(&node) {
            let records = crate::css::pending_scroll::copy_records(records, &mut |work, copies| { self.state.work(work)?; self.state.copies(copies) })?;
            let view = crate::css::pending_scroll::source(&raw, &records, false, |work, copies| { self.state.work(work)?; self.state.copies(copies) })?;
            let text = self.css_text_block(&view, true)?;
            let text = crate::css::pending_scroll::source(&text, &records, true, |work, copies| { self.state.work(work)?; self.state.copies(copies) })?;
            return self.string(&text);
        }
        let text = self.css_text_block(&raw, true)?;
        self.string(&text)
    }
    pub(super) fn set_css_text(&mut self, node: usize, source: &str) -> Result<(), String> {
        let text = self.css_text_block(source, false)?;
        self.attribute(node, "style", Some(text))
    }
}
