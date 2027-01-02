//! Live indexed inline CSS declarations and the supported CSSOM member names.
use super::*;
use crate::css::logical_names;

#[path = "script_font_synthesis.rs"]
mod font_synthesis;

#[path = "script_style_shorthands.rs"]
pub(super) mod shorthands;

/// The properties that styles read, which a script can set.
pub(super) const PROPERTIES: &[&str] = crate::css::supports::STYLED;

pub(super) fn handle(object: u32) -> bool {
    (STYLE_BASE..DATASET_BASE).contains(&object)
}

#[cfg(test)]
#[path = "script_css_align_content_tests.rs"]
mod css_align_content_tests;

#[cfg(test)]
#[path = "script_css_object_fit_tests.rs"]
mod css_object_fit_tests;

#[cfg(test)]
#[path = "script_css_image_rendering_tests.rs"]
mod css_image_rendering_tests;

#[cfg(test)]
#[path = "script_css_object_position_tests.rs"]
mod css_object_position_tests;

#[cfg(test)]
#[path = "script_css_place_content_tests.rs"]
mod css_place_content_tests;

#[cfg(test)]
#[path = "script_css_place_items_tests.rs"]
mod css_place_items_tests;

#[cfg(test)]
#[path = "script_css_place_self_tests.rs"]
mod css_place_self_tests;

#[cfg(test)]
#[path = "script_css_flex_flow_tests.rs"]
mod css_flex_flow_tests;

#[cfg(test)]
#[path = "script_css_background_clip_tests.rs"]
mod css_background_clip_tests;

#[cfg(test)]
#[path = "script_css_background_origin_tests.rs"]
mod css_background_origin_tests;

#[cfg(test)]
#[path = "script_css_overflow_axes_tests.rs"]
mod css_overflow_axes_tests;

#[cfg(test)]
#[path = "script_css_overflow_shorthand_tests.rs"]
mod css_overflow_shorthand_tests;

#[cfg(test)]
#[path = "script_css_border_spacing_tests.rs"]
mod css_border_spacing_tests;

#[cfg(test)]
#[path = "script_css_list_style_type_tests.rs"]
mod css_list_style_type_tests;

#[cfg(test)]
#[path = "script_css_border_width_tests.rs"]
mod css_border_width_tests;

#[cfg(test)]
#[path = "script_css_border_channels_tests.rs"]
mod css_border_channels_tests;

#[cfg(test)]
#[path = "script_css_full_border_tests.rs"]
mod css_full_border_tests;

#[cfg(test)]
#[path = "script_css_border_sides_tests.rs"]
mod css_border_sides_tests;

#[cfg(test)]
#[path = "script_css_radius_native_tests.rs"]
mod css_radius_native_tests;

#[cfg(test)]
#[path = "script_style_priority_tests.rs"]
mod style_priority_tests;

#[cfg(test)]
#[path = "script_overflow_priority_tests.rs"]
mod overflow_priority_tests;

#[cfg(test)]
#[path = "script_css_method_names_tests.rs"]
mod css_method_names_tests;

pub(super) fn method(name: &str) -> Option<&'static str> {
    match name {
        "item" => Some("item"),
        "getPropertyValue" => Some("getPropertyValue"),
        "getPropertyPriority" => Some("getPropertyPriority"),
        "setProperty" => Some("setProperty"),
        "removeProperty" => Some("removeProperty"),
        _ => None,
    }
}

/// Whether a declaration names this property. `expected` has no escapes.
pub(super) fn same_name(raw: &str, expected: &str) -> bool {
    let plain;
    let raw = if raw.contains('\\') { plain = crate::css::syntax::name(raw); plain.as_str() } else { raw };
    if ["overflow-wrap", "word-wrap"].iter().any(|name| expected.eq_ignore_ascii_case(name)) {
        return ["overflow-wrap", "word-wrap"].iter().any(|name| raw.trim_ascii().eq_ignore_ascii_case(name));
    }
    if ["font-width", "font-stretch"].iter().any(|name| expected.eq_ignore_ascii_case(name)) {
        return ["font-width", "font-stretch"].iter().any(|name| raw.trim().eq_ignore_ascii_case(name));
    }
    if expected == "animation-timing-function" || crate::css::whitespace_component_property(expected) {
        crate::css::easing_trim(raw).eq_ignore_ascii_case(expected)
    } else if expected.starts_with("--") {
        raw.trim() == expected
    } else {
        raw.trim().eq_ignore_ascii_case(expected)
    }
}

/// The name as it is written, and the value.
pub(super) fn declaration(item: &str) -> Option<(&str, &str)> { crate::css::syntax::declaration_parts(item) }

/// Whether the text can be the value of one declaration: brackets and quotes
/// are closed, and no semicolon, brace or exclamation mark stands outside them.
/// https://drafts.csswg.org/css-syntax-3/#typedef-declaration-value
pub(super) fn one_value(value: &str) -> bool {
    crate::css::syntax::whole(value) && !value.contains(['{', '}'])
}

fn loose_exclamation(value: &str) -> bool {
    let (mut quote, mut depth, mut escaped) = (None, 0usize, false);
    for ch in value.chars() {
        if escaped { escaped = false; continue; }
        match (quote, ch) {
            (_, '\\') => escaped = true,
            (Some(open), _) => if ch == open { quote = None; },
            (None, '\'' | '"') => quote = Some(ch),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => depth = depth.saturating_sub(1),
            (None, '!') if depth == 0 => return true,
            _ => {}
        }
    }
    false
}

/// The existing represented value grammar is shared by mutation and raw readback.
pub(super) fn finite_value_property(name: &str) -> bool {
    matches!(name, "grid-column" | "grid-column-start" | "grid-column-end" | "math-depth" | "math-shift" | "math-style")
        || logical_names::known(name) || font_component(name) || crate::css::font_settings::property(name) || matches!(name, "contain" | "content" | "counter-increment" | "counter-reset" | "counter-set" | "quotes" | "direction" | "unicode-bidi" | "writing-mode" | "text-orientation" | "text-combine-upright") || crate::css::vertical_align::property(name) || crate::css::aligns_text(name) || name == crate::css::HANGING_PUNCTUATION || crate::css::ruby::property(name) || crate::css::initial_letter::property(name) || crate::css::text_decoration::property(name) || crate::css::text_emphasis::property(name) || name == crate::css::TEXT_TRANSFORM || matches!(name, "overflow-wrap" | "word-wrap") || crate::css::word_break::property(name) || matches!(name, "text-shadow" | "text-overflow") || matches!(name, "border" | "width" | "height" | "min-width" | "min-height" | "max-width" | "max-height" | "margin-top" | "margin-right" | "margin-bottom" | "margin-left" | "padding-top" | "padding-right" | "padding-bottom" | "padding-left" | "top" | "right" | "bottom" | "left" | "inset" | "font-family" | "font-style" | "font-weight" | "font-size" | "line-height" | "flex-direction" | "flex-flow" | "flex-wrap" | "flex-grow" | "flex-shrink" | "flex-basis" | "display" | "box-sizing" | "align-content" | "align-items" | "align-self" | "justify-content" | "background-clip" | "background-origin" | "background-position" | "background-repeat" | "background-size" | "gap" | "row-gap" | "column-gap" | "margin" | "padding" | "scroll-margin" | "scroll-margin-top" | "scroll-margin-right" | "scroll-margin-bottom" | "scroll-margin-left" | "scroll-padding" | "scroll-padding-top" | "scroll-padding-right" | "scroll-padding-bottom" | "scroll-padding-left" | "flex" | "text-align" | "text-indent" | "word-spacing" | "letter-spacing" | "position" | "border-style" | "border-color" | "border-top-style" | "border-top-color" | "border-right-style" | "border-right-color" | "border-bottom-style" | "border-bottom-color" | "border-left-style" | "border-left-color" | "border-top" | "border-right" | "border-bottom" | "border-left" | "border-radius" | "border-top-left-radius" | "border-top-right-radius" | "border-bottom-right-radius" | "border-bottom-left-radius" | "border-spacing" | "caption-side" | "border-width" | "border-top-width" | "border-right-width" | "border-bottom-width" | "border-left-width" | "list-style-type" | "list-style-image" | "list-style-position" | "marker-side" | "overflow" | "overflow-x" | "overflow-y" | "object-fit" | "image-rendering" | "object-position" | "place-content" | "place-items" | "place-self")
}

pub(super) fn finite_value_valid(name: &str, value: &str, state: &mut State) -> Result<bool, String> {
    let bytes = name.len().saturating_add(value.len()).saturating_add(2);
    let mut meter = crate::css::CssBudget::new(&mut state.host_work, &mut state.copy_work);
    meter.source(bytes)?;
    let source = format!("{name}:{value};");
    Ok(!crate::css::inline_text_declarations(&source, PROPERTIES, &mut meter)?.is_empty())
}

fn raw_winner_with_priority<'a>(style: &'a str, name: &str, state: &mut State) -> Result<Option<(usize, &'a str, bool)>, String> {
    let mut winner = None;
    let mut important = false;
    for (index, item) in crate::css::declaration_items(style).enumerate() {
        let Some((key, raw)) = declaration(item) else {
            continue;
        };
        if !same_name(key, name) {
            continue;
        }
        if name == "order" { order_source(raw, state)?; }
        let clean;
        let value = if raw.contains("/*") {
            clean = crate::css::without_comments(raw);
            &clean
        } else {
            raw
        };
        let (specified, priority) = if name == "animation-timing-function" || crate::css::whitespace_component_property(name) || crate::css::grid_alignment_property(name) { crate::css::easing_priority(value) } else { crate::css::declaration_priority(value) };
        if important && !priority {
            continue;
        }
        // A value cannot hold a second priority or other loose exclamation mark.
        if specified.contains('!') {
            state.work(specified.len())?;
            if loose_exclamation(specified) { continue; }
        }
        if name == "background-image" {
            let mut meter = crate::css::CssBudget::new(&mut state.host_work, &mut state.copy_work);
            meter.source(name.len().saturating_add(specified.len()))?;
            if !crate::css::inline_background_image_value(specified) { continue; }
        }
        if finite_value_property(name) && !finite_value_valid(name, specified, state)? {
            continue;
        }
        if !style_values::takes(name, specified, state)? { continue; }
        if matches!(name, "color" | "background-color")
            && !crate::css::inline_color_value(specified)
        {
            continue;
        }
        if name == "animation-timing-function" {
            // Validation formats bounded specified numbers even on removal.
            // Charge this actual candidate here, not an unrelated whole style.
            state.work(crate::css::easing_source_cost(specified.len()).0)?;
            if !crate::css::inline_easing_value(specified) { continue; }
        }
        if name=="z-index"{state.work(specified.len())?;if !crate::css::z_index::valid(specified){continue;}}
        if name=="order"&&!crate::css::order::valid(specified){continue;}
        if name == "grid-template-columns" && normalize_grid_columns(specified, state)?.is_none() { continue; }
        if crate::css::grid_alignment_property(name) && normalize_grid_alignment(name, specified, state)?.is_none() { continue; }
        if crate::css::whitespace_component_property(name) {
            if normalize_whitespace(name, specified, state)?.is_none() { continue; }
        }
        if crate::css::interaction_property(name){
            state.work(specified.len())?;state.copies(specified.len())?;
            if !crate::css::inline_interaction_value(name,specified){continue;}
        }
        if name == "touch-action" {
            state.work(specified.len())?;
            if crate::css::specified_touch_action(specified).is_none() {continue;}
        }
        if name == "opacity" && metered_opacity(specified, state)?.is_none() {
            continue;
        }
        let raw = if matches!(name, "overflow-wrap" | "word-wrap") {
            match (crate::css::overflow_wrap_keyword(specified), priority) {
                (Some("normal"), false) => "normal", (Some("normal"), true) => "normal !important",
                (Some("break-word"), false) => "break-word", (Some("break-word"), true) => "break-word !important",
                (Some("anywhere"), false) => "anywhere", (Some("anywhere"), true) => "anywhere !important",
                _ => raw,
            }
        } else { crate::css::word_break::written(name, specified, priority).unwrap_or(raw) };
        winner = Some((index, raw, priority));
        important = priority;
    }
    Ok(winner)
}

// Keep mutation selection on raw declarations. Read-only physical box lookup
// additionally considers the retained shorthand and its declaration priority.
fn raw_winner<'a>(style: &'a str, name: &str, state: &mut State) -> Result<Option<(usize, &'a str)>, String> {
    Ok(raw_winner_with_priority(style, name, state)?.map(|(index, raw, _)| (index, raw)))
}

fn physical_box_component_source<'a>(raw: &'a str, side: usize, state: &mut State) -> Result<&'a str, String> {
    state.work(raw.len().saturating_mul(4).saturating_add(1))?;
    let bytes = raw.as_bytes();
    let mut parts = [(0usize, 0usize); 4];
    let (mut count, mut start, mut depth, mut quote, mut i) = (0usize, None, 0usize, 0u8, 0usize);
    while i < bytes.len() {
        let b = bytes[i];
        if quote != 0 {
            if b == b'\\' { i = i.saturating_add(2); continue; }
            if b == quote { quote = 0; }
            i += 1; continue;
        }
        let comment = bytes.get(i..i.saturating_add(2)) == Some(b"/*");
        if depth == 0 && (b.is_ascii_whitespace() || comment || b == b'!') {
            if let Some(begin) = start.take() {
                if count == 4 { return Ok(""); }
                parts[count] = (begin, i); count += 1;
            }
            if b == b'!' { break; }
        }
        if comment {
            i += 2;
            while i + 1 < bytes.len() && &bytes[i..i+2] != b"*/" { i += 1; }
            i = (i + 2).min(bytes.len()); continue;
        }
        if b.is_ascii_whitespace() && depth == 0 { i += 1; continue; }
        if bytes.get(i..i.saturating_add(4)).is_some_and(|s| s.eq_ignore_ascii_case(b"var(") || s.eq_ignore_ascii_case(b"env(")) {
            // Pending substitution has no specified physical longhand yet.
            return Ok("");
        }
        if start.is_none() { start = Some(i); }
        if b == b'\'' || b == b'"' { quote = b; }
        if b == b'(' { depth += 1; }
        if b == b')' { depth = depth.saturating_sub(1); }
        i += 1;
    }
    if let Some(begin) = start {
        if count == 4 { return Ok(""); }
        parts[count] = (begin, i); count += 1;
    }
    let component = match count {
        1 => 0,
        2 => side % 2,
        3 => if side == 3 { 1 } else { side },
        4 => side,
        _ => return Ok(""),
    };
    let (begin, end) = parts[component];
    Ok(&raw[begin..end])
}

pub(super) fn winner<'a>(style: &'a str, name: &str, state: &mut State) -> Result<Option<(usize, &'a str)>, String> {
    let (shorthand, side) = match name {
        "top" => ("inset", 0), "right" => ("inset", 1),
        "bottom" => ("inset", 2), "left" => ("inset", 3),
        "margin-top" => ("margin", 0), "margin-right" => ("margin", 1),
        "margin-bottom" => ("margin", 2), "margin-left" => ("margin", 3),
        "padding-top" => ("padding", 0), "padding-right" => ("padding", 1),
        "padding-bottom" => ("padding", 2), "padding-left" => ("padding", 3),
        "scroll-margin-top" => ("scroll-margin", 0), "scroll-margin-right" => ("scroll-margin", 1),
        "scroll-margin-bottom" => ("scroll-margin", 2), "scroll-margin-left" => ("scroll-margin", 3),
        "scroll-padding-top" => ("scroll-padding", 0), "scroll-padding-right" => ("scroll-padding", 1),
        "scroll-padding-bottom" => ("scroll-padding", 2), "scroll-padding-left" => ("scroll-padding", 3),
        _ => match logical_names::pair(name) { Some(pair) => pair, None => return raw_winner(style, name, state) },
    };
    state.work(style.len().saturating_mul(4).saturating_add(1))?;
    state.copies(style.len())?;
    let direct = raw_winner_with_priority(style, name, state)?;
    let whole = raw_winner_with_priority(style, shorthand, state)?;
    if let Some((index, raw, priority)) = whole {
        if direct.is_none_or(|(other, _, important)| priority && !important || priority == important && index > other) {
            return Ok(Some((index, physical_box_component_source(raw, side, state)?)));
        }
    }
    Ok(direct.map(|(index, raw, _)| (index, raw)))
}


/// Read a physical corner from a winning retained shorthand. Direct corner
/// reads and all mutation selection keep their existing paths.
pub(super) fn radius_shorthand_component(style: &str, name: &str, state: &mut State) -> Result<Option<String>, String> {
    let corner = match name {
        "border-top-left-radius" => 0, "border-top-right-radius" => 1,
        "border-bottom-right-radius" => 2, "border-bottom-left-radius" => 3,
        _ => return Ok(None),
    };
    state.work(style.len().saturating_mul(4).saturating_add(1))?;
    state.copies(style.len())?;
    let direct = raw_winner_with_priority(style, name, state)?;
    let Some((index, raw, priority)) = raw_winner_with_priority(style, "border-radius", state)? else { return Ok(None); };
    if direct.is_some_and(|(other, _, important)| important && !priority || important == priority && other > index) {
        return Ok(None);
    }
    state.work(raw.len().saturating_mul(4).saturating_add(1))?;
    let clean;
    let raw = if raw.contains("/*") {
        state.copies(raw.len())?;
        clean = crate::css::without_comments(raw); clean.as_str()
    } else { raw };
    let value = crate::css::declaration_priority(raw).0;
    // Admission already checked the radius grammar. Only a top-level slash
    // separates the axes; division inside calc() stays in its source token.
    let mut depth = 0usize;
    let mut slash = None;
    for (index, byte) in value.bytes().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b'/' if depth == 0 => { slash = Some(index); break; }
            _ => {}
        }
    }
    let (x, y) = if let Some(index) = slash {
        (physical_box_component_source(&value[..index], corner, state)?,
         physical_box_component_source(&value[index + 1..], corner, state)?)
    } else {
        let component = physical_box_component_source(value, corner, state)?;
        (component, component)
    };
    // Any pending shorthand substitution leaves all component values empty.
    if x.is_empty() || y.is_empty() { return Ok(Some(String::new())); }
    let length = x.len().saturating_add(if x == y { 0 } else { 1 + y.len() });
    state.copies(length)?;
    Ok(Some(if x == y { x.to_owned() } else { format!("{x} {y}") }))
}

pub(super) fn font_component(name: &str) -> bool {
    name == "font-stretch" || crate::css::FONT_COMPONENT_NAMES.contains(&name) || font_synthesis::property(name)
}

/// A raw font shorthand resets every represented component. Resolve the same
/// winning value and important flag for both CSSOM readback entry points.
pub(super) fn font_declaration(style: &str, name: &str, state: &mut State) -> Result<Option<(String, bool)>, String> {
    if font_synthesis::property(name) { return font_synthesis::read(style, name, state); }
    state.work(style.len().saturating_mul(4).saturating_add(1))?;
    let mut selected = None;
    let mut important = false;
    for item in crate::css::declaration_items(style) {
        let Some((key, raw)) = declaration(item) else { continue; };
        let shorthand = same_name(key, "font");
        if !shorthand && !same_name(key, name) { continue; }
        let clean;
        let raw = if raw.contains("/*") {
            state.work(raw.len())?;
            state.copies(raw.len())?;
            clean = crate::css::without_comments(raw);
            clean.as_str()
        } else { raw };
        let (value, priority) = crate::css::declaration_priority(raw);
        if important && !priority { continue; }
        let specified = if shorthand {
            let mut meter = crate::css::CssBudget::new(&mut state.host_work, &mut state.copy_work);
            crate::css::specified_font_component(value, name, &mut meter)?
        } else if finite_value_valid(name, value, state)? {
            state.copies(value.len())?;
            Some(value.to_owned())
        } else { None };
        if let Some(value) = specified {
            selected = Some((value, priority));
            important = priority;
        }
    }
    Ok(selected)
}


/// Remove the logical longhand, including every retained shorthand reset.
/// Build the complete replacement before the caller commits the attribute.
/// Clear a shorthand and every stored component of it together.
/// No component expansion is needed when the whole shorthand is removed.
fn remove_shorthand(existing: &str, shorthand: &str, components: &[&str], limit: usize, state: &mut State) -> Result<Option<String>, String> {
    let is_part = |item: &str| declaration(item).is_some_and(|(key, _)| {
        same_name(key, shorthand) || components.iter().any(|name| same_name(key, name))
    });
    state.work(existing.len().saturating_mul(8).saturating_add(1))?;
    if !crate::css::declaration_items(existing).any(is_part) { return Ok(None); }
    let mut result = String::new();
    let mut append = |text: &str, state: &mut State| -> Result<(), String> {
        if result.len().saturating_add(text.len()) > limit {
            return Err("Inline style exceeds the host string limit.".into());
        }
        state.work(text.len())?;
        state.copies(text.len())?;
        result.try_reserve(text.len()).map_err(|_| "Inline style allocation failed.")?;
        result.push_str(text);
        Ok(())
    };
    let mut offset = 0;
    for item in crate::css::declaration_items(existing) {
        offset += item.len();
        let separator = offset < existing.len();
        if separator { offset += 1; }
        if is_part(item) { continue; }
        append(item, state)?;
        if separator { append(";", state)?; }
    }
    Ok(Some(result))
}

fn remove_font_component(existing: &str, name: &str, limit: usize, state: &mut State) -> Result<Option<String>, String> {
    if font_declaration(existing, name, state)?.is_none() { return Ok(None); }
    let mut result = String::new();
    let mut append = |text: &str, state: &mut State| -> Result<(), String> {
        if result.len().saturating_add(text.len()) > limit {
            return Err("Inline style exceeds the host string limit.".into());
        }
        state.work(text.len())?;
        state.copies(text.len())?;
        result.try_reserve(text.len()).map_err(|_| "Inline style allocation failed.")?;
        result.push_str(text);
        Ok(())
    };
    let mut offset = 0;
    for item in crate::css::declaration_items(existing) {
        offset += item.len();
        let separator = offset < existing.len();
        if separator { offset += 1; }
        if let Some((key, raw)) = declaration(item) {
            if same_name(key, name) { continue; }
            if same_name(key, "font") {
                let clean;
                let raw = if raw.contains("/*") {
                    state.work(raw.len())?;
                    state.copies(raw.len())?;
                    clean = crate::css::without_comments(raw);
                    clean.as_str()
                } else { raw };
                let (value, important) = crate::css::declaration_priority(raw);
                let mut meter = crate::css::CssBudget::new(&mut state.host_work, &mut state.copy_work);
                if let Some(values) = crate::css::font_components_for_removal(value, &mut meter)? {
                    for (component, value) in &values {
                        if *component == name { continue; }
                        append(component, state)?;
                        append(":", state)?;
                        append(value, state)?;
                        if important { append(" !important", state)?; }
                        append(";", state)?;
                    }
                    continue;
                }
            }
        }
        append(item, state)?;
        if separator { append(";", state)?; }
    }
    Ok(Some(result))
}

/// Normal-priority replacement must remove an important shorthand's target
/// reset, rather than append a declaration which still loses to that reset.
fn important_font_reset(existing: &str, name: &str, state: &mut State) -> Result<bool, String> {
    state.work(existing.len().saturating_mul(4).saturating_add(1))?;
    for item in crate::css::declaration_items(existing) {
        let Some((key, raw)) = declaration(item) else { continue; };
        if !same_name(key, "font") { continue; }
        let clean;
        let raw = if raw.contains("/*") {
            state.work(raw.len())?;
            state.copies(raw.len())?;
            clean = crate::css::without_comments(raw);
            clean.as_str()
        } else { raw };
        let (value, important) = crate::css::declaration_priority(raw);
        if !important { continue; }
        let mut meter = crate::css::CssBudget::new(&mut state.host_work, &mut state.copy_work);
        if crate::css::specified_font_component(value, name, &mut meter)?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Replace the represented font shorthand as one atomic declaration update.
/// A shorthand assignment resets the component values and their priorities.
pub(super) fn font_shorthand_valid(value: &str, state: &mut State) -> Result<bool, String> {
    let mut meter = crate::css::CssBudget::new(&mut state.host_work, &mut state.copy_work);
    Ok(crate::css::specified_font_component(value, "font-style", &mut meter)?.is_some())
}

fn replace_font_shorthand(existing: &str, value: &str, priority: &str, limit: usize, state: &mut State) -> Result<Option<String>, String> {
    let clean;
    let parsed = if value.contains("/*") {
        state.work(value.len())?;
        state.copies(value.len())?;
        clean = crate::css::without_comments(value);
        clean.as_str()
    } else { value };
    let components = crate::css::FONT_COMPONENT_NAMES;
    if !font_shorthand_valid(parsed, state)? { return Ok(None); }
    let important = priority.eq_ignore_ascii_case("important");
    if let Some((_, raw)) = raw_winner(existing, "font", state)? {
        let prior_clean;
        let raw = if raw.contains("/*") {
            state.work(raw.len())?;
            state.copies(raw.len())?;
            prior_clean = crate::css::without_comments(raw);
            prior_clean.as_str()
        } else { raw };
        let (prior, prior_important) = crate::css::declaration_priority(raw);
        if prior == parsed && prior_important == important {
            let mut unchanged = true;
            for name in components {
                let expected = {
                    let mut meter = crate::css::CssBudget::new(&mut state.host_work, &mut state.copy_work);
                    crate::css::specified_font_component(parsed, name, &mut meter)?
                };
                let current = font_declaration(existing, name, state)?;
                if !matches!((current, expected), (Some((current, p)), Some(expected)) if current == expected && p == important) {
                    unchanged = false;
                    break;
                }
            }
            if unchanged { return Ok(None); }
        }
    }
    state.work(existing.len().saturating_mul(8).saturating_add(1))?;
    let mut result = String::new();
    let mut append = |text: &str, state: &mut State| -> Result<(), String> {
        if result.len().saturating_add(text.len()) > limit {
            return Err("Inline style exceeds the host string limit.".into());
        }
        state.work(text.len())?;
        state.copies(text.len())?;
        result.try_reserve(text.len()).map_err(|_| "Inline style allocation failed.")?;
        result.push_str(text);
        Ok(())
    };
    let mut offset = 0;
    for item in crate::css::declaration_items(existing) {
        offset += item.len();
        let separator = offset < existing.len();
        if separator { offset += 1; }
        if declaration(item).is_some_and(|(key, _)| same_name(key, "font") || components.iter().any(|name| same_name(key, name))) {
            continue;
        }
        append(item, state)?;
        if separator { append(";", state)?; }
    }
    drop(append);
    let separator = !result.is_empty() && !result.ends_with(';');
    let extra = value.len().saturating_add("font:;".len())
        .saturating_add(if important { " !important".len() } else { 0 })
        .saturating_add(usize::from(separator));
    if result.len().saturating_add(extra) > limit {
        return Err("Inline style exceeds the host string limit.".into());
    }
    state.work(extra)?;
    state.copies(extra)?;
    result.try_reserve(extra).map_err(|_| "Inline style allocation failed.")?;
    if separator { result.push(';'); }
    result.push_str("font:");
    result.push_str(value);
    if important { result.push_str(" !important"); }
    result.push(';');
    Ok(Some(result))
}

/// Update a whole physical box shorthand and its represented components together.
/// The caller has admitted the value; fund the complete result before commit.
fn replace_physical_box_shorthand(existing: &str, name: &str, value: &str, priority: &str, limit: usize, state: &mut State) -> Result<Option<String>, String> {
    let inside = logical_names::inside(name);
    let sides: &[&str] = match name {
        name if logical_names::known(name) => &inside,
        "margin" => &["margin-top", "margin-right", "margin-bottom", "margin-left"],
        "padding" => &["padding-top", "padding-right", "padding-bottom", "padding-left"],
        "scroll-margin" => &["scroll-margin-top", "scroll-margin-right", "scroll-margin-bottom", "scroll-margin-left"],
        "scroll-padding" => &["scroll-padding-top", "scroll-padding-right", "scroll-padding-bottom", "scroll-padding-left"],
        "inset" => &["top", "right", "bottom", "left"],
        "border-radius" => &["border-top-left-radius", "border-top-right-radius", "border-bottom-right-radius", "border-bottom-left-radius"],
        "border" => &[
            "border-width", "border-style", "border-color",
            "border-top", "border-right", "border-bottom", "border-left",
            "border-top-width", "border-right-width", "border-bottom-width", "border-left-width",
            "border-top-style", "border-right-style", "border-bottom-style", "border-left-style",
            "border-top-color", "border-right-color", "border-bottom-color", "border-left-color",
            "border-image", "border-image-source", "border-image-slice",
            "border-image-width", "border-image-outset", "border-image-repeat",
        ],
        _ => return Err("Unsupported physical shorthand.".into()),
    };
    let logical: &[&str] = match name {
        name if logical_names::known(name) => &[],
        "margin" => &["margin-inline", "margin-inline-start", "margin-inline-end", "margin-block", "margin-block-start", "margin-block-end"],
        "padding" => &["padding-inline", "padding-inline-start", "padding-inline-end", "padding-block", "padding-block-start", "padding-block-end"],
        "scroll-margin" => &["scroll-margin-inline", "scroll-margin-inline-start", "scroll-margin-inline-end", "scroll-margin-block", "scroll-margin-block-start", "scroll-margin-block-end"],
        "scroll-padding" => &["scroll-padding-inline", "scroll-padding-inline-start", "scroll-padding-inline-end", "scroll-padding-block", "scroll-padding-block-start", "scroll-padding-block-end"],
        "inset" => &["inset-inline", "inset-inline-start", "inset-inline-end", "inset-block", "inset-block-start", "inset-block-end"],
        "border-radius" => &["border-start-start-radius", "border-start-end-radius", "border-end-start-radius", "border-end-end-radius"],
        _ => &[
            "border-inline", "border-inline-start", "border-inline-end",
            "border-block", "border-block-start", "border-block-end",
            "border-inline-width", "border-inline-style", "border-inline-color",
            "border-inline-start-width", "border-inline-start-style", "border-inline-start-color",
            "border-inline-end-width", "border-inline-end-style", "border-inline-end-color",
            "border-block-width", "border-block-style", "border-block-color",
            "border-block-start-width", "border-block-start-style", "border-block-start-color",
            "border-block-end-width", "border-block-end-style", "border-block-end-color",
        ],
    };
    let belongs = |key: &str| same_name(key, name) || sides.iter().any(|side| same_name(key, side));
    // Cover both source scans and the larger fixed border reset/name inventory.
    let scan_cost = if name == "border" { 64 } else { 8 };
    state.work(existing.len().saturating_mul(scan_cost).saturating_add(1))?;
    let mut present = false;
    let mut explicit_side = false;
    let mut last_logical = None;
    for (index, item) in crate::css::declaration_items(existing).enumerate() {
        let Some((key, _)) = declaration(item) else { continue; };
        present |= belongs(key);
        explicit_side |= sides.iter().any(|side| same_name(key, side));
        if logical.iter().any(|logical| same_name(key, logical)) || !inside.is_empty() && !belongs(key) && logical_names::meet(&key.to_ascii_lowercase(), name) {
            last_logical = Some(index);
        }
    }
    if value.is_empty() {
        if !present { return Ok(None); }
        // An invalid declaration is not in the block, so it is not removed.
        let mut valid = raw_winner(existing, name, state)?.is_some();
        for side in sides {
            if valid { break; }
            valid = raw_winner(existing, side, state)?.is_some();
        }
        if !valid { return Ok(None); }
    }
    let important = priority.eq_ignore_ascii_case("important");
    if !value.is_empty() && !explicit_side {
        if let Some((index, raw)) = raw_winner(existing, name, state)? {
            let clean;
            let raw = if raw.contains("/*") {
                state.work(raw.len())?;
                state.copies(raw.len())?;
                clean = crate::css::without_comments(raw);
                clean.as_str()
            } else { raw };
            let (prior, prior_important) = crate::css::declaration_priority(raw);
            if prior == value && prior_important == important
                && last_logical.is_none_or(|logical| logical < index) { return Ok(None); }
        }
    }
    let mut result = String::new();
    let mut append = |text: &str, state: &mut State| -> Result<(), String> {
        if result.len().saturating_add(text.len()) > limit {
            return Err("Inline style exceeds the host string limit.".into());
        }
        state.work(text.len())?;
        state.copies(text.len())?;
        result.try_reserve(text.len()).map_err(|_| "Inline style allocation failed.")?;
        result.push_str(text);
        Ok(())
    };
    let mut offset = 0;
    for item in crate::css::declaration_items(existing) {
        offset += item.len();
        let separator = offset < existing.len();
        if separator { offset += 1; }
        if declaration(item).is_some_and(|(key, _)| belongs(key)) { continue; }
        append(item, state)?;
        if separator { append(";", state)?; }
    }
    drop(append);
    if !value.is_empty() {
        let separator = !result.is_empty() && !result.ends_with(';');
        let extra = name.len().saturating_add(value.len()).saturating_add(2)
            .saturating_add(if important { " !important".len() } else { 0 })
            .saturating_add(usize::from(separator));
        if result.len().saturating_add(extra) > limit {
            return Err("Inline style exceeds the host string limit.".into());
        }
        state.work(extra)?;
        state.copies(extra)?;
        result.try_reserve(extra).map_err(|_| "Inline style allocation failed.")?;
        if separator { result.push(';'); }
        result.push_str(name);
        result.push(':');
        result.push_str(value);
        if important { result.push_str(" !important"); }
        result.push(';');
    }
    Ok(Some(result))
}

fn scroll_spacing_side_unchanged(existing: &str, name: &str, family: &str, value: &str, priority: &str, state: &mut State) -> Result<bool, String> {
    state.work(existing.len().saturating_add(1))?;
    let logical = if family == "scroll-margin" {
        ["scroll-margin-inline", "scroll-margin-inline-start", "scroll-margin-inline-end", "scroll-margin-block", "scroll-margin-block-start", "scroll-margin-block-end"]
    } else {
        ["scroll-padding-inline", "scroll-padding-inline-start", "scroll-padding-inline-end", "scroll-padding-block", "scroll-padding-block-start", "scroll-padding-block-end"]
    };
    if !value.is_empty() {
        if let Some((index, raw)) = winner(existing, name, state)? {
            let direct = raw_winner_with_priority(existing, name, state)?;
            let whole = raw_winner_with_priority(existing, family, state)?;
            let important = direct.filter(|(i, _, _)| *i == index).or(whole.filter(|(i, _, _)| *i == index)).is_some_and(|(_, _, important)| important);
            let clean;
            let raw = if raw.contains("/*") {
                state.work(raw.len())?; state.copies(raw.len())?;
                clean = crate::css::without_comments(raw); clean.as_str()
            } else { raw };
            let (prior, _) = crate::css::declaration_priority(raw);
            let later_logical = crate::css::declaration_items(existing).enumerate().any(|(i, item)| i > index && declaration(item).is_some_and(|(key, _)| logical.iter().any(|name| same_name(key, name))));
            if prior == value && important == priority.eq_ignore_ascii_case("important") && !later_logical { return Ok(true); }
        }
    }
    Ok(false)
}

/// Edit a represented side without allowing an old shorthand to reset it.
/// Siblings stay at the parent's source position and keep its priority.
fn replace_scroll_spacing_side(existing: &str, name: &str, family: &str, sides: &[&str; 4], side: usize, value: &str, priority: &str, limit: usize, state: &mut State) -> Result<Option<String>, String> {
    state.work(existing.len().saturating_mul(8).saturating_add(1))?;
    if scroll_spacing_side_unchanged(existing, name, family, value, priority, state)? { return Ok(None); }
    let mut result = String::new();
    let mut append = |text: &str, state: &mut State| -> Result<(), String> {
        if result.len().saturating_add(text.len()) > limit { return Err("Inline style exceeds the host string limit.".into()); }
        state.work(text.len())?; state.copies(text.len())?;
        result.try_reserve(text.len()).map_err(|_| "Inline style allocation failed.")?;
        result.push_str(text); Ok(())
    };
    let mut offset = 0;
    for item in crate::css::declaration_items(existing) {
        offset += item.len(); let separator = offset < existing.len(); if separator { offset += 1; }
        if let Some((key, raw)) = declaration(item) {
            if same_name(key, name) { continue; }
            if same_name(key, family) {
                let clean;
                let raw = if raw.contains("/*") {
                    state.work(raw.len())?; state.copies(raw.len())?;
                    clean = crate::css::without_comments(raw); clean.as_str()
                } else { raw };
                let (specified, important) = crate::css::declaration_priority(raw);
                if finite_value_valid(family, specified, state)? {
                    for (i, component) in sides.iter().enumerate() {
                        if i == side { continue; }
                        let part = physical_box_component_source(specified, i, state)?;
                        // A pending shorthand cannot be decomposed into independent
                        // text values. Preserve the attribute atomically until a
                        // retained declaration representation can carry it.
                        if part.is_empty() { return Err("Pending scroll-spacing shorthand requires retained component substitution.".into()); }
                        append(component, state)?; append(":", state)?; append(part, state)?;
                        if important { append(" !important", state)?; }
                        append(";", state)?;
                    }
                    continue;
                }
            }
        }
        append(item, state)?; if separator { append(";", state)?; }
    }
    drop(append);
    if !value.is_empty() {
        let separator = !result.is_empty() && !result.ends_with(';');
        let extra = name.len().saturating_add(value.len()).saturating_add(2).saturating_add(usize::from(separator)).saturating_add(if priority.eq_ignore_ascii_case("important") { 11 } else { 0 });
        if result.len().saturating_add(extra) > limit { return Err("Inline style exceeds the host string limit.".into()); }
        state.work(extra)?; state.copies(extra)?;
        result.try_reserve(extra).map_err(|_| "Inline style allocation failed.")?;
        if separator { result.push(';'); }
        result.push_str(name); result.push(':'); result.push_str(value);
        if priority.eq_ignore_ascii_case("important") { result.push_str(" !important"); }
        result.push(';');
    }
    Ok(Some(result))
}

/// Capture pending shorthand components before editing their represented side.
/// A native record carries the original shorthand; its serialized value is empty.
pub(super) fn replace_pending_scroll(existing: &str, name: &str, value: &str, priority: &str, old: &[crate::css::pending_scroll::Component], limit: usize, state: &mut State) -> Result<Option<(Option<String>, Vec<crate::css::pending_scroll::Component>)>, String> {
    use crate::css::pending_scroll::{self, Component};
    let side = pending_scroll::side(name);
    if old.is_empty() && side.is_none() { return Ok(None); }
    let mut capture = false;
    if let Some((family, _, _)) = side {
        state.work(existing.len().saturating_mul(4).saturating_add(1))?;
        for item in crate::css::declaration_items(existing) {
            let Some((key, raw)) = declaration(item) else { continue; };
            if !same_name(key, family) { continue; }
            state.work(raw.len())?; state.copies(raw.len())?;
            let clean = crate::css::without_comments(raw); let (specified, _) = crate::css::declaration_priority(&clean);
            if finite_value_valid(family, specified, state)? && physical_box_component_source(specified, 0, state)?.is_empty() { capture = true; }
        }
    }
    if old.is_empty() && !capture { return Ok(None); }
    if let Some((family, _, _)) = side {
        if capture && scroll_spacing_side_unchanged(existing, name, family, value, priority, state)? { return Ok(Some((None, Vec::new()))); }
    }
    let mut records = pending_scroll::copy_records(old, &mut |work, copies| { state.work(work)?; state.copies(copies) })?;
    if capture {
        let (family, names, target) = side.unwrap();
        // Each component keeps the winning declaration's original position.
        let mut components = Vec::new();
        state.copies(4 * std::mem::size_of::<(usize, &'static str, String, bool, bool)>())?;
        components.try_reserve_exact(4).map_err(|_| "Cannot reserve pending scroll winners.")?;
        for (i, component) in names.iter().enumerate() {
            if i == target { continue; }
            let Some((index, specified)) = winner(existing, component, state)? else { continue; };
            let direct = raw_winner_with_priority(existing, component, state)?;
            let whole = raw_winner_with_priority(existing, family, state)?;
            let (_, raw, important) = direct.filter(|(n, _, _)| *n == index).or(whole.filter(|(n, _, _)| *n == index)).ok_or("Missing pending scroll winner.")?;
            let pending = specified.is_empty();
            let source = if pending { raw } else { specified };
            state.work(source.len())?; state.copies(source.len())?;
            let clean = crate::css::without_comments(source); let (source, _) = crate::css::declaration_priority(&clean);
            state.copies(source.len())?;
            let mut copied = String::new(); copied.try_reserve_exact(source.len()).map_err(|_| "Cannot reserve pending scroll value.")?; copied.push_str(source);
            components.push((index, *component, copied, important, pending));
        }
        records.retain(|r| !names.contains(&r.name));
        state.copies(components.len().saturating_mul(std::mem::size_of::<Component>()))?;
        records.try_reserve_exact(components.len()).map_err(|_| "Cannot reserve pending scroll records.")?;
        let mut result = String::new();
        let mut append = |text: &str, state: &mut State| -> Result<(), String> {
            if result.len().saturating_add(text.len()) > limit { return Err("Inline style exceeds the host string limit.".into()); }
            state.work(text.len())?; state.copies(text.len())?;
            result.try_reserve(text.len()).map_err(|_| "Cannot reserve pending scroll declaration text.")?; result.push_str(text); Ok(())
        };
        let mut offset = 0;
        for (index, item) in crate::css::declaration_items(existing).enumerate() {
            offset += item.len(); let separator = offset < existing.len(); if separator { offset += 1; }
            let belongs = declaration(item).is_some_and(|(key, _)| same_name(key, family) || names.iter().any(|n| same_name(key, n)));
            if !belongs { append(item, state)?; if separator { append(";", state)?; } }
            for (_, component, source, important, pending) in components.iter().filter(|(n, _, _, _, _)| *n == index) {
                append(component, state)?; append(": ", state)?; if !pending { append(source, state)?; }
                if *important { append(" !important", state)?; } append(";", state)?;
            }
        }
        drop(append);
        for (_, component, source, important, pending) in components { if pending { records.push(Component { name: component, source, important }); } }
        let style = if value.is_empty() { Some(result) } else { replace(&result, name, value, priority, limit, state)? };
        return Ok(Some((style, records)));
    }
    let tracked = records.iter().any(|r| r.name == name);
    if matches!(name, "scroll-margin" | "scroll-padding") { records.retain(|r| pending_scroll::side(r.name).is_none_or(|(family, _, _)| family != name)); }
    if tracked {
        records.retain(|r| r.name != name);
        state.work(existing.len().saturating_mul(4).saturating_add(1))?;
        let mut result = String::new();
        for item in crate::css::declaration_items(existing) {
            if declaration(item).is_some_and(|(key, _)| same_name(key, name)) { continue; }
            let extra = item.len().saturating_add(1);
            if result.len().saturating_add(extra) > limit { return Err("Inline style exceeds the host string limit.".into()); }
            state.work(extra)?; state.copies(extra)?; result.try_reserve(extra).map_err(|_| "Cannot reserve pending scroll removal.")?; result.push_str(item); result.push(';');
        }
        let style = if value.is_empty() { Some(result) } else { replace(&result, name, value, priority, limit, state)? };
        return Ok(Some((style, records)));
    }
    Ok(Some((replace(existing, name, value, priority, limit, state)?, records)))
}

impl Bridge<'_> {
    pub(super) fn commit_pending_scroll_style(&mut self, node: usize, style: String, records: Vec<crate::css::pending_scroll::Component>) -> Result<(), String> {
        use crate::css::pending_scroll;
        let store = &self.doc.pending_scroll_styles;
        let mut replacement = None;
        let mut backing = 0;
        if !records.is_empty() && !store.contains_key(&node) && store.len() == store.capacity() {
            self.state.copies(pending_scroll::backing_bytes(store.len().saturating_add(1)))?;
            let mut next = pending_scroll::Store::new(); next.try_reserve(store.len().saturating_add(1)).map_err(|_| "Cannot reserve pending scroll owners.")?;
            backing = pending_scroll::backing_bytes(next.capacity()).saturating_sub(pending_scroll::backing_bytes(store.capacity()));
            replacement = Some(next);
        }
        let bytes = if records.is_empty() { 0 } else { pending_scroll::records_bytes(&records) };
        let retained = self.state.retained;
        self.state.replace_storage(0, bytes.saturating_add(backing), bytes.saturating_add(backing))?;
        if let Err(error) = self.attribute(node, "style", Some(style)) { self.state.retained = retained; return Err(error); }
        if let Some(mut next) = replacement { next.extend(self.doc.pending_scroll_styles.drain()); self.doc.pending_scroll_styles = next; }
        if !records.is_empty() { self.doc.pending_scroll_styles.insert(node, records); }
        self.doc.cssom_style_authorized.insert(node);
        Ok(())
    }
}


/// The shorthands whose sides `replace_physical_box_shorthand` knows.
fn boxed(name: &str) -> bool {
    matches!(name, "margin" | "padding" | "inset" | "border" | "border-radius" | "scroll-margin" | "scroll-padding") || logical_names::components(name).is_some()
}

pub(super) fn replace(
    existing: &str,
    name: &str,
    value: &str,
    priority: &str,
    limit: usize,
    state: &mut State,
) -> Result<Option<String>, String> {
    let name = if name == "font-stretch" { "font-width" } else { name };
    // Values of these names are words and numbers.
    let lower;
    let value = if (font_synthesis::property(name) && !crate::css::font_variants::grouped(name) || matches!(name, "font-width" | "direction" | "unicode-bidi" | "writing-mode" | "text-orientation" | "text-combine-upright")) && !crate::css::syntax::substituted(value) {
        state.copies(value.len())?;
        lower = value.trim().to_ascii_lowercase();
        lower.as_str()
    } else if crate::css::font_settings::property(name) && !crate::css::syntax::substituted(value) {
        state.copies(value.len().saturating_mul(2))?;
        lower = crate::css::font_settings::specified(name, value).unwrap_or_else(|| value.trim().to_ascii_lowercase());
        lower.as_str()
    } else { value };
    if font_synthesis::property(name) {
        return font_synthesis::replace(existing, name, value, priority.eq_ignore_ascii_case("important"), limit, state);
    }
    if let Some(changed) = shorthands::replace(existing, name, value, priority.eq_ignore_ascii_case("important"), limit, state)? { return Ok(changed); }
    if boxed(name) {
        return replace_physical_box_shorthand(existing, name, value, priority, limit, state);
    }
    let scroll_side = match name {
        "scroll-margin-top" => Some(("scroll-margin", 0)), "scroll-margin-right" => Some(("scroll-margin", 1)),
        "scroll-margin-bottom" => Some(("scroll-margin", 2)), "scroll-margin-left" => Some(("scroll-margin", 3)),
        "scroll-padding-top" => Some(("scroll-padding", 0)), "scroll-padding-right" => Some(("scroll-padding", 1)),
        "scroll-padding-bottom" => Some(("scroll-padding", 2)), "scroll-padding-left" => Some(("scroll-padding", 3)),
        _ => None,
    };
    if let Some((family, side)) = scroll_side {
        state.work(existing.len().saturating_mul(2).saturating_add(1))?;
        if raw_winner(existing, family, state)?.is_some() {
            let sides = if family == "scroll-margin" { ["scroll-margin-top", "scroll-margin-right", "scroll-margin-bottom", "scroll-margin-left"] }
                else { ["scroll-padding-top", "scroll-padding-right", "scroll-padding-bottom", "scroll-padding-left"] };
            return replace_scroll_spacing_side(existing, name, family, &sides, side, value, priority, limit, state);
        }
    }
    if name == "font" {
        return if value.is_empty() {
            remove_shorthand(existing, name, &crate::css::FONT_COMPONENT_NAMES, limit, state)
        } else {
            replace_font_shorthand(existing, value, priority, limit, state)
        };
    }
    if value.is_empty() && name == "text-decoration" {
        return remove_shorthand(existing, name, crate::css::DECORATION_COMPONENT_NAMES, limit, state);
    }
    if value.is_empty() && name == "text-emphasis" {
        return remove_shorthand(existing, name, crate::css::EMPHASIS_COMPONENT_NAMES, limit, state);
    }
    if value.is_empty() && font_component(name) {
        return remove_font_component(existing, name, limit, state);
    }
    if !value.is_empty() && priority.is_empty() && font_component(name)
        && important_font_reset(existing, name, state)?
    {
        let Some(mut result) = remove_font_component(existing, name, limit, state)? else {
            return Ok(None);
        };
        // Fund the entire temporary result before the single attribute commit.
        let separator = !result.is_empty() && !result.ends_with(';');
        let extra = name.len().saturating_add(value.len()).saturating_add(2)
            .saturating_add(usize::from(separator));
        if result.len().saturating_add(extra) > limit {
            return Err("Inline style exceeds the host string limit.".into());
        }
        state.work(extra)?;
        state.copies(extra)?;
        result.try_reserve(extra).map_err(|_| "Inline style allocation failed.")?;
        if separator { result.push(';'); }
        result.push_str(name);
        result.push(':');
        result.push_str(value);
        result.push(';');
        return Ok(Some(result));
    }
    let name = if name == "word-wrap" { "overflow-wrap" } else { name };
    let value = if name == "overflow-wrap" { crate::css::overflow_wrap_keyword(value).unwrap_or(value) } else { crate::css::word_break::keyword(name, value).unwrap_or(value) };
    let selected=raw_winner(existing,name,state)?;
    // The raw inline representation retains font shorthands. Put an updated
    // component after the last such reset while leaving every other item alone.
    // A matching earlier raw value is not an effective no-op across that reset.
    let after_font = if !value.is_empty() && selected.is_some()
        && font_component(name)
    {
        state.work(existing.len().saturating_add(1))?;
        crate::css::declaration_items(existing).enumerate().filter_map(|(index, item)| {
            declaration(item).and_then(|(key, _)| same_name(key, "font").then_some(index))
        }).last().filter(|&index| selected.is_some_and(|(prior, _)| index > prior))
    } else { None };
    // A later declaration of the same side by its other kind of name would
    // win over the new value, so that goes behind it.
    let after_other = if !value.is_empty() && !name.starts_with("--") && selected.is_some() {
        state.work(existing.len().saturating_mul(8).saturating_add(1))?;
        state.copies(existing.len())?;
        crate::css::declaration_items(existing).enumerate().filter_map(|(index, item)| {
            declaration(item).and_then(|(key, _)| logical_names::meet(&key.to_ascii_lowercase(), name).then_some(index))
        }).last().filter(|&index| selected.is_some_and(|(prior, _)| index > prior))
    } else { None };
    let after_font = after_font.or(after_other);
    if !value.is_empty() && after_font.is_none(){
        if let Some((_,raw))=selected{
            let clean=if !name.starts_with("--") && raw.contains("/*"){state.work(raw.len())?;state.copies(raw.len())?;Some(crate::css::without_comments(raw))}else{None};
            let raw=clean.as_deref().unwrap_or(raw);
            let (prior,important)=if crate::css::whitespace_component_property(name)||crate::css::grid_alignment_property(name){crate::css::easing_priority(raw)}else{crate::css::declaration_priority(raw)};
            let value=if name.starts_with("--"){crate::css::syntax::trim(value)}else{value};
            if prior==value&&important==priority.eq_ignore_ascii_case("important"){return Ok(None);}
        }
    }
    let winning=selected.map(|(index,_)|index);
    if winning.is_none() && value.is_empty() {
        return Ok(None);
    }
    let mut result = String::new();
    let mut append = |text: &str| -> Result<(), String> {
        if result.len().saturating_add(text.len()) > limit {
            return Err("Inline style exceeds the host string limit.".into());
        }
        result
            .try_reserve(text.len())
            .map_err(|_| "Inline style allocation failed.")?;
        result.push_str(text);
        Ok(())
    };
    let serialized = if value.is_empty() {
        String::new()
    } else {
        let plain = !name.starts_with("--") || crate::css::computed_custom_property_name(name);
        let name = if plain { name.into() } else { crate::css::syntax::written_name(name) };
        format!(
            "{name}:{value}{};",
            if priority.is_empty() {
                ""
            } else {
                " !important"
            }
        )
    };
    let mut offset = 0;
    for (index, item) in crate::css::declaration_items(existing).enumerate() {
        offset += item.len();
        let separator = offset < existing.len();
        if separator {
            offset += 1;
        }
        if declaration(item).is_some_and(|(key, _)| same_name(key, name)) {
            if Some(index) == winning && after_font.is_none() {
                append(&serialized)?;
            }
        } else {
            append(item)?;
            if separator {
                append(";")?;
            }
        }
        if Some(index) == after_font {
            if !separator { append(";")?; }
            append(&serialized)?;
        }
    }
    if winning.is_none() {
        if !existing.is_empty() && !existing.trim_end().ends_with(';') {
            append(";")?;
        }
        append(&serialized)?;
    }
    Ok(Some(result))
}

pub(super) fn normalize_whitespace(name: &str, source: &str, state: &mut State) -> Result<Option<String>, String> {
    if source.len() > state.limits.host.string_bytes { return Err("Inline CSS exceeds the string limit.".into()); }
    let (work, copies) = crate::css::whitespace_component_source_cost(name, source);
    state.work(work)?;
    state.copies(copies)?;
    if let Some(word) = ["revert", "revert-layer"].iter().find(|word| crate::css::easing_trim(source).eq_ignore_ascii_case(word)) { return Ok(Some((*word).into())); }
    Ok(crate::css::specified_whitespace_component(name, source))
}

pub(super) fn normalize_grid_alignment(name: &str, source: &str, state: &mut State) -> Result<Option<String>, String> {
    if source.len() > state.limits.host.string_bytes { return Err("Inline CSS exceeds the string limit.".into()); }
    let (work, copies) = crate::css::grid_alignment_source_cost(source.len());
    state.work(work)?;
    state.copies(copies)?;
    Ok(crate::css::specified_grid_alignment(name, source))
}

pub(super) fn normalize_grid_columns(source: &str, state: &mut State) -> Result<Option<String>, String> {
    let mut meter = crate::css::CssBudget::new(&mut state.host_work, &mut state.copy_work);
    crate::css::grid_tracks::specified(source, &mut meter)
}

#[derive(Clone, Copy)]
pub(super) enum EasingText { Specified, Cssom }

pub(super) fn order_source(value: &str, state: &mut State) -> Result<(), String> {
    let (work, copies) = crate::css::order::source_cost(value.len());
    state.work(work)?;
    state.copies(copies)
}

pub(super) fn normalize_order(value: &str, state: &mut State) -> Result<Option<String>, String> {
    if value.len() > state.limits.host.string_bytes {
        return Err("Inline CSS exceeds the string limit.".into());
    }
    order_source(value, state)?;
    Ok(crate::css::order::specified(value))
}

pub(super) fn normalize_easing(value: &str, state: &mut State, kind: EasingText) -> Result<Option<String>, String> {
    let (work, copies) = crate::css::easing_source_cost(value.len());
    state.work(work)?;
    state.copies(copies)?;
    Ok(match kind {
        EasingText::Specified => crate::css::specified_easing(value),
        EasingText::Cssom => crate::css::normalize_easing(value),
    })
}

pub(super) fn easing_declaration(style: &str, state: &mut State, kind: EasingText) -> Result<Option<(String, bool)>, String> {
    state.work(1 + style.len().saturating_mul(4))?;
    state.copies(style.len())?;
    let Some((_, raw)) = raw_winner(style, "animation-timing-function", state)? else { return Ok(None); };
    let clean;
    let raw = if raw.contains("/*") { clean = crate::css::without_comments(raw); clean.as_str() } else { raw };
    let (value, important) = crate::css::easing_priority(raw);
    Ok(normalize_easing(value, state, kind)?.map(|value| (value, important)))
}

impl Bridge<'_> {
    pub(super) fn inline_priority(&mut self, node: usize, name: &str) -> Result<Value, String> {
        self.state.work(name.len().saturating_add(1))?;
        self.state.copies(name.len())?;
        let name = if name.starts_with("--") { name.to_owned() } else { name.to_ascii_lowercase() };
        let name = if name == "word-wrap" { self.state.copies("overflow-wrap".len())?; "overflow-wrap".to_owned() } else if name == "font-stretch" { "font-width".to_owned() } else { name };
        if !name.starts_with("--") && !matches!(name.as_str(), "overflow-x" | "overflow-y") && !crate::css::inline_border_reset_property(&name) && PROPERTIES.binary_search(&name.as_str()).is_err() { return self.string(""); }
        let raw = self.doc.attr(node, "style").unwrap_or("");
        if raw.len() > self.state.limits.host.string_bytes { return Err("Inline CSS exceeds the string limit.".into()); }
        let pending_view;
        let raw = if let Some(records) = self.doc.pending_scroll_styles.get(&node) {
            pending_view = crate::css::pending_scroll::source(raw, records, false, |work, copies| { self.state.work(work)?; self.state.copies(copies) })?;
            pending_view.as_str()
        } else { raw };
        if font_component(&name) {
            let important = font_declaration(raw, &name, self.state)?.is_some_and(|(_, priority)| priority);
            return self.string(if important { "important" } else { "" });
        }
        self.state.work(1 + raw.len().saturating_mul(4))?;
        self.state.copies(raw.len().saturating_mul(4))?;
        if shorthands::unranked(&name) {
            if let Some((_, important)) = shorthands::read(raw, &name, self.state)? { return self.string(if important { "important" } else { "" }); }
        }
        if style_values::loose(&name) {
            let important = raw_winner_with_priority(raw, &name, self.state)?.is_some_and(|(_, _, priority)| priority);
            return self.string(if important { "important" } else { "" });
        }
        let mut meter = crate::css::CssBudget::new(&mut self.state.host_work, &mut self.state.copy_work);
        let important = crate::css::inline_declaration_priority(raw, PROPERTIES, &name, Some(&mut meter))?;
        self.string(if important { "important" } else { "" })
    }


    pub(super) fn inline_names(&mut self, node: usize) -> Result<Vec<String>, String> {
        let raw = self.doc.attr(node, "style").unwrap_or("");
        if raw.len() > self.state.limits.host.string_bytes {
            return Err("Inline CSS exceeds the string limit.".into());
        }
        let pending_view;
        let raw = if let Some(records) = self.doc.pending_scroll_styles.get(&node) {
            pending_view = crate::css::pending_scroll::source(raw, records, false, |work, copies| { self.state.work(work)?; self.state.copies(copies) })?;
            pending_view.as_str()
        } else { raw };
        // The scanner, canonical property names and bounded cascade ordering
        // are temporary per query. Neither a failed parse nor a read mutates the DOM.
        self.state.work(1 + raw.len().saturating_mul(4))?;
        self.state.copies(raw.len().saturating_mul(4))?;
        let mut meter =
            crate::css::CssBudget::new(&mut self.state.host_work, &mut self.state.copy_work);
        let mut names = crate::css::inline_declaration_names(raw, PROPERTIES, Some(&mut meter))?;
        for name in names.iter().filter(|name| style_values::loose(name)).cloned().collect::<Vec<_>>() {
            if raw_winner(raw, &name, self.state)?.is_none() { names.retain(|known| *known != name); }
        }
        shorthands::listed(raw, names, self.state)
    }

    pub(super) fn inline_index(
        &mut self,
        node: usize,
        index: usize,
    ) -> Result<Option<Value>, String> {
        let names = self.inline_names(node)?;
        names.get(index).map(|name| self.string(name)).transpose()
    }

    pub(super) fn inline_keys(
        &mut self,
        object: u32,
        inherited: bool,
    ) -> Result<Vec<String>, String> {
        let node = self.style_node(object)?;
        let count = self.inline_names(node)?.len();
        self.state.work(count)?;
        self.state.copies(count.saturating_mul(4))?; // at most 4096 slots
        let mut keys: Vec<String> = (0..count).map(|index| index.to_string()).collect();
        if inherited {
            keys.extend(self.inline_interface_keys()?);
        }
        Ok(keys)
    }

    pub(super) fn inline_interface_keys(&mut self) -> Result<Vec<String>, String> {
        let mut keys = Vec::new();
        let methods = [
            "length",
            "cssText",
            "parentRule",
            "cssFloat",
            "item",
            "getPropertyValue",
            "getPropertyPriority",
            "setProperty",
            "removeProperty",
        ];
        let bytes = PROPERTIES.iter().map(|name| name.len() * 2).sum::<usize>()
            + methods.iter().map(|name| name.len()).sum::<usize>();
        self.state.work(bytes)?;
        self.state.copies(bytes)?;
        for &name in PROPERTIES {
            keys.push(name.to_owned());
            if name.contains('-') {
                let mut camel = String::with_capacity(name.len());
                let mut upper = false;
                for byte in name.bytes() {
                    if byte == b'-' {
                        upper = true;
                        continue;
                    }
                    camel.push(if upper {
                        byte.to_ascii_uppercase() as char
                    } else {
                        byte as char
                    });
                    upper = false;
                }
                keys.push(camel);
            }
        }
        keys.extend(methods.into_iter().map(str::to_owned));
        Ok(keys)
    }
}

#[cfg(test)]
#[path = "script_style_names_tests.rs"]
mod name_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Document, Forms, Page) {
        let mut doc = crate::html::parse("<html><body><div id=tile style='color:red !important; --Tone:13px; background-color:#204060; color:blue; --tone:9px'></div><span id=empty></span></body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        (doc, forms, page)
    }

    #[test]
    fn inline_style_text_resets_support_detached_measurement_and_live_declarations() {
        let (mut doc, mut forms, mut page) = fixture();
        let outcome = page.console_eval(&mut doc, &mut forms, r#"
            var span = document.createElement('span'), style = span.style;
            style.letterSpacing = 'normal';
            style.lineBreak = 'auto';
            style.textTransform = 'none';
            style.textShadow = 'none';
            style.wordBreak = style.wordSpacing = 'normal';
            if (style.length !== 6 || style.lineBreak !== 'auto' || style.wordSpacing !== 'normal'
                || style.getPropertyValue('text-transform') !== 'none') throw 'detached reset';
            document.body.appendChild(span);
            style.setProperty('letter-spacing', 'normal', 'important');
            style.setProperty('letter-spacing', 'invalid');
            if (style.letterSpacing !== 'normal' || style.getPropertyPriority('letter-spacing') !== 'important')
                throw 'invalid reset';
            if (style.removeProperty('word-break') !== 'normal' || style.wordBreak !== ''
                || style.textShadow !== 'none' || style.length !== 5) throw 'live declarations';
            document.body.removeChild(span);
        "#);
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn inline_style_feature_detection_reports_unsupported_names_as_absent() {
        let (mut doc, mut forms, mut page) = fixture();
        let outcome = page.console_eval(&mut doc, &mut forms, r#"
var tile=document.getElementById('tile'), native=tile.style, original=tile.getAttribute('style');
if(typeof native.scrollSnapType!=='undefined'||'scrollSnapType' in native||
   native['scroll-snap-type']!==undefined||native.originalUnusedName!==undefined||
   native['']!==undefined||native[100]!==undefined)
    throw 'unsupported names must be absent';
if(typeof native.position!=='string'||native.position!==''||
   !('position' in native)||native.color!=='red'||native.backgroundColor!=='#204060'||
   native.getPropertyValue('--Tone')!=='13px'||native.length===0)
    throw 'supported declaration behavior';
"#);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let outcome = page.console_eval(&mut doc, &mut forms, r#"
var keysBefore=Object.keys(native).join(','), count=native.length;
var marker={toString:function(){throw 'unexpected CSS conversion';}};
native.scrollSnapType='none';
native.originalUnusedName=marker;
if(native.scrollSnapType!=='none'||native.originalUnusedName!==marker||
   !Object.hasOwn(native,'originalUnusedName')||!('scrollSnapType' in native)||
   document.getElementById('empty').style.scrollSnapType!==undefined)
    throw 'inline style wrapper identity';
if(tile.getAttribute('style')!==original||native.length!==count||
   native.getPropertyValue('scroll-snap-type')!==''||native.removeProperty('scroll-snap-type')!=='')
    throw 'ordinary property affected CSS';
if(Object.keys(native).join(',')!==keysBefore+',scrollSnapType,originalUnusedName')
    throw 'own indices and wrapper properties';
var names=[];for(var key in native)names.push(key);
if(names.indexOf('scrollSnapType')<0||names.indexOf('backgroundColor')<0||
   names.indexOf('0')!==0)throw 'mixed enumeration';
if(!delete native.scrollSnapType||'scrollSnapType' in native)throw 'ordinary delete';
native.color='blue';
if(native.color!=='blue'||native.originalUnusedName!==marker)throw 'native write';
"#);
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn element_inline_style_property_distinguishes_own_accessors_data_and_native_handles() {
        let (mut doc, mut forms, mut page) = fixture();
        let outcome = page.console_eval(&mut doc, &mut forms, r#"
var root=document.documentElement, detached=document.createElement('div'), neighbor=document.getElementById('tile');
var proto=HTMLElement.prototype, descriptor=Object.getOwnPropertyDescriptor(proto,'style'), get=descriptor.get;
if(!descriptor.enumerable||!descriptor.configurable||get.name!=='get style'||get.length!==0||
   descriptor.set.name!=='set style'||descriptor.set.length!==1||Object.hasOwn(Element.prototype,'style'))
    throw 'HTML interface descriptor';
var rootStyle=root.style, kept=detached.style, other=neighbor.style;
if(detached.ownerDocument!==document||detached.parentNode!==null||rootStyle===kept||kept===other||
   get.call(detached)!==kept||get.call(root)!==rootStyle||Object.hasOwn(detached,'style')||!('style' in root))
    throw 'native declaration identity and owner';
var reads=0,writes=0,memo={};
function ownGet(){if(this!==root)throw 'wrong getter receiver';reads++;return memo;}
function ownSet(value){if(this!==root||value!==memo)throw 'wrong setter receiver';writes++;}
Object.defineProperty(root,'style',{get:ownGet,set:ownSet,enumerable:true,configurable:true});
var own=Object.getOwnPropertyDescriptor(root,'style');
if(own.get!==ownGet||own.set!==ownSet||!own.configurable||!own.enumerable||
   !Object.hasOwn(root,'style')||Object.keys(root).indexOf('style')<0||reads!==0)throw 'inspection invoked getter';
root.style=memo;
if(writes!==1||root.style!==memo||reads!==1||get.call(root)!==rootStyle||neighbor.style!==other)
    throw 'ordinary accessor and saved native getter';
rootStyle.color='red';
if(!delete root.style||Object.hasOwn(root,'style')||root.style!==rootStyle||root.style.color!=='red')
    throw 'delete restores inherited handle and live CSS';
Object.defineProperty(detached,'style',{value:13,writable:true,configurable:true});
detached.style=27;
if(detached.style!==27||Object.getOwnPropertyDescriptor(detached,'style').enumerable||
   get.call(detached)!==kept||detached.getAttribute('style')!==null)throw 'ordinary data storage';
if(!delete detached.style||detached.style!==kept||root.style!==rootStyle||neighbor.style!==other)
    throw 'restored independent declarations';
var getterRuns=0;
Object.defineProperty(proto,'style',{get:function(){getterRuns++;return this;},configurable:true});
if(root.style!==root||detached.style!==detached||getterRuns!==2||get.call(detached)!==kept)
    throw 'replacement prototype and saved getter';
delete proto.style;
if('style' in detached||detached.style!==undefined)throw 'deleted inherited property remained visible';
Object.defineProperty(proto,'style',descriptor);
if(detached.style!==kept||get.call(neighbor)!==other)throw 'restored prototype';
"#);
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn element_inline_style_property_preserves_native_brands_and_protected_names() {
        let (mut doc, mut forms, mut page) = fixture();
        let setup = page.console_eval(&mut doc, &mut forms, r#"
var p=document.getElementById('tile'),native=p.style,keep=p.getAttribute('style');
var desc=Object.getOwnPropertyDescriptor(HTMLElement.prototype,'style'),calls=0;
for(var receiver of [document,document.createTextNode('x'),native,Object.create(HTMLElement.prototype)]){
  var caught=false;try{desc.get.call(receiver);}catch(e){caught=e instanceof TypeError;}
  if(!caught)throw 'getter requires a genuine HTMLElement';
  caught=false;try{desc.set.call(receiver,{toString:function(){calls++;return '';}});}catch(e){caught=e instanceof TypeError;}
  if(!caught||calls!==0)throw 'setter brand must precede conversion';
}
"#);
        assert_eq!(setup.errors, 0, "{}", page.report());
        let outcome = page.console_eval(&mut doc, &mut forms,
            "p.style='color:red;background-image:url(a),url(b)';if(p.getAttribute('style')!=='color: red;')throw 'unsupported images are left out';p.setAttribute('style',keep);");
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let outcome = page.console_eval(&mut doc, &mut forms, "Object.defineProperty(p,'onclick',{value:17});");
        assert_eq!(outcome.errors, 1, "{}", page.report());
        let outcome = page.console_eval(&mut doc, &mut forms, r#"
var owner=Object.getOwnPropertyDescriptor(Node.prototype,'ownerDocument').get;
Object.defineProperty(p,'ownerDocument',{configurable:true,get:function(){return null;}});
if(p.ownerDocument!==null||owner.call(p)!==document||p.style!==native)throw 'author property versus native owner';
delete p.ownerDocument;
if(p.ownerDocument!==document||p.style!==native||Object.hasOwn(p,'style')||p.getAttribute('style')!==keep)throw 'protected native state';
"#);
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn inline_easing_and_opacity_share_checked_writes_without_replacing_each_other() {
        let (mut doc, mut forms, mut page) = fixture();
        let result = page.console_eval(&mut doc, &mut forms, r#"
var mixed=document.createElement('div');
mixed.setAttribute('style','OPACITY:.2;ANIMATION-TIMING-FUNCTION:ease; width:24px');
mixed.style.width='30px';
if(mixed.style.opacity!=='0.2'||mixed.style.animationTimingFunction!=='ease'||mixed.style.width!=='30px')throw 'raw CSS spelling and neighboring write';
mixed.style.animationTimingFunction='cubic-bezier(.1234564,0,1,1)';
var stored=mixed.getAttribute('style');
if(stored.indexOf('0.1234564')<0||mixed.style.opacity!=='0.2')throw 'precise easing and genuine opacity';
mixed.style.opacity=null;
if(mixed.style.opacity!==''||mixed.style.animationTimingFunction!=='cubic-bezier(0.123456, 0, 1, 1)'||mixed.getAttribute('style').indexOf('0.1234564')<0)throw 'opacity legacy null must preserve precise easing';
mixed.style.opacity=.75;mixed.style.animationTimingFunction=null;
if(mixed.style.opacity!=='0.75'||mixed.style.animationTimingFunction!==''||mixed.style.width!=='30px'||mixed.style.length!==2)throw 'easing legacy null must preserve opacity and width';
"#);
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn inline_style_enumeration_inherited_members_and_live_own_indices() {
        let (mut doc, mut forms, mut page) = fixture();
        let result = page.console_eval(&mut doc, &mut forms, r#"
var el=document.getElementById('tile'),s=el.style,empty=document.getElementById('empty').style;
var names=[];for(var key in empty)names.push(key);
for(var key of ['backgroundColor','background-color','width','setProperty','item','length']){
    if(names.indexOf(key)<0||!(key in empty)||Object.hasOwn(empty,key)||Object.getOwnPropertyDescriptor(empty,key)!==undefined)throw 'inherited member '+key;
}
if(names.indexOf('madeUpProperty')>=0||Object.keys(empty).length||empty.length!==0||empty.item(0)!==''||empty[0]!==undefined)throw 'empty declaration list';
if(s.length!==4||s[0]!=='color'||s[1]!=='--Tone'||s[2]!=='background-color'||s[3]!=='--tone'||s.item(5)!==''||s[-0]!=='color')throw 'declaration order and custom case';
if(s.item.call(empty,0)!==''||s.item!==s.item||s.item.length!==1)throw 'real item operation';
var d=Object.getOwnPropertyDescriptor(s,'1');
if(d.value!=='--Tone'||d.writable||!d.enumerable||!d.configurable||!Object.hasOwn(s,'1')||Object.keys(s).join(',')!=='0,1,2,3'||Object.getOwnPropertyNames(s).join(',')!=='0,1,2,3')throw 'own numeric descriptors';
var all=[];for(var name in s)all.push(name);
if(all[0]!=='0'||all[3]!=='3'||all.indexOf('--Tone')!==-1||!('2' in s)||'4' in s)throw 'live for-in';
if(s.color!=='red'||s.getPropertyValue('--Tone')!=='13px'||s.getPropertyValue('--tone')!=='9px')throw 'winning case sensitive declarations';
s.backgroundColor='#a0c0e0';if(s[2]!=='background-color'||s.backgroundColor!=='#a0c0e0')throw 'replacement order';
s.setProperty('--Tone','17px');if(s[1]!=='--Tone'||s.getPropertyValue('--tone')!=='9px')throw 'case-sensitive replacement';
s.setProperty('height','12px');if(s[4]!=='height'||s.length!==5)throw 'append';
if(s.removeProperty('COLOR')!=='red'||s[0]!=='--Tone'||s.length!==4||s.color!=='')throw 'remove and compact';
var prior=s[0];s[0]='bad';if(s[0]!==prior||delete s[0]||!delete s[19])throw 'indexed deletion and write';
var caught=false;try{(function(){'use strict';s[0]='bad';})();}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'readonly strict index';
var seen=[];for(var k in s){seen.push(k);if(k==='0')s.removeProperty('height');}
if(seen.indexOf('3')!==-1||seen.indexOf('backgroundColor')<0||s.length!==3)throw 'removed index must disappear during iteration';
var added=[];for(var k in empty){added.push(k);if(k==='backgroundColor')empty.setProperty('color','red');}
if(added.indexOf('0')!==-1||empty[0]!=='color')throw 'new index must wait for next iteration';
"#);
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn logical_names_are_written_where_they_count_and_read_from_their_shorthand() {
        let (mut document, mut forms, mut page) = fixture();
        page.begin_job();
        let state = &mut page.state;
        for (before, name, value, after) in [
            ("margin-left:1px", "margin-inline-start", "2px", "margin-left:1px;margin-inline-start:2px;"),
            // The other kind of name behind it would win.
            ("margin-inline-start:1px;margin-left:2px;top:0", "margin-inline-start", "3px", "margin-left:2px;margin-inline-start:3px;top:0"),
            ("margin-inline-start:1px;margin-left:2px", "margin-inline-start", "1px", "margin-left:2px;margin-inline-start:1px;"),
            ("width:1px;inline-size:2px", "width", "3px", "inline-size:2px;width:3px;"),
            ("margin-inline-start:1px;margin-inline-end:2px", "margin-inline-start", "3px", "margin-inline-start:3px;margin-inline-end:2px"),
            // In a vertical writing mode both are the same size.
            ("width:1px;block-size:2px", "width", "3px", "block-size:2px;width:3px;"),
            // A shorthand takes the place of all its parts.
            ("inset-inline-start:1px;top:0;inset-inline:2px", "inset-inline", "3px 4px", "top:0;inset-inline:3px 4px;"),
            ("border-inline-start:1px solid;border-inline-color:red;border-block:none", "border-inline", "2px solid", "border-block:none;border-inline:2px solid;"),
            ("inset-inline-start:1px;top:0;inset-inline:2px", "inset-inline", "", "top:0;"),
        ] {
            assert_eq!(replace(before, name, value, "", 1000, state).unwrap().as_deref(), Some(after), "{before} {name}:{value}");
        }
        assert_eq!(replace("inline-size:2px;top:0", "inline-size", "2px", "", 1000, state).unwrap(), None);
        assert_eq!(replace("inset-inline:2px 3px", "inset-inline", "2px 3px", "", 1000, state).unwrap(), None);
        for (style, name, value) in [
            ("margin-inline:1px 2px", "margin-inline-start", Some("1px")), ("margin-inline:1px 2px", "margin-inline-end", Some("2px")),
            ("margin-inline:1px", "margin-inline-end", Some("1px")), ("margin-inline:1px 2px;margin-inline-end:3px", "margin-inline-end", Some("3px")),
            ("margin-inline-end:3px;margin-inline:1px 2px", "margin-inline-end", Some("2px")), ("border-inline-color:red blue", "border-inline-end-color", Some("blue")),
            ("inline-size:red", "inline-size", None), ("inline-size:2px;inline-size:red", "inline-size", Some("2px")),
        ] {
            assert_eq!(winner(style, name, state).unwrap().map(|found| found.1), value, "{style} {name}");
        }
        assert_eq!(crate::css::inline_declaration_names("margin-inline:1px 2px;border-inline-start:2px solid red;inline-size:bad", PROPERTIES, None).unwrap(),
            ["margin-inline-start", "margin-inline-end", "border-inline-start-width", "border-inline-start-style", "border-inline-start-color"]);
        let outcome = page.console_eval(&mut document, &mut forms, "var s=document.createElement('div').style;s.setProperty('margin-inline','1px','important');\
            if(s.getPropertyPriority('margin-inline')!=='important'||s.getPropertyPriority('margin-inline-end')!=='important'||s.length!==2||!('inlineSize' in s))throw s.cssText");
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn inline_style_exposes_scroll_padding_and_expands_shorthand() {
        for name in ["scroll-padding", "scroll-padding-top", "scroll-padding-right",
            "scroll-padding-bottom", "scroll-padding-left"] {
            assert!(PROPERTIES.binary_search(&name).is_ok(), "{name}");
        }
        assert_eq!(crate::css::inline_declaration_names(
            "scroll-padding:80px 3%;scroll-padding-left:auto", PROPERTIES, None).unwrap(),
            ["scroll-padding-top", "scroll-padding-right", "scroll-padding-bottom", "scroll-padding-left"]);
        assert!(crate::css::inline_declaration_names(
            "scroll-padding:-1px;scroll-padding-top:-3%", PROPERTIES, None).unwrap().is_empty());
    }

    #[test]
    fn inline_style_exposes_scroll_margin_and_expands_shorthand() {
        for name in ["scroll-margin", "scroll-margin-top", "scroll-margin-right",
            "scroll-margin-bottom", "scroll-margin-left"] {
            assert!(PROPERTIES.binary_search(&name).is_ok(), "{name}");
        }
        assert_eq!(crate::css::inline_declaration_names(
            "scroll-margin:80px 3px;scroll-margin-left:4px", PROPERTIES, None).unwrap(),
            ["scroll-margin-top", "scroll-margin-right", "scroll-margin-bottom", "scroll-margin-left"]);
        assert!(crate::css::inline_declaration_names(
            "scroll-margin:10%;scroll-margin-top:auto", PROPERTIES, None).unwrap().is_empty());
    }

    #[test]
    fn inline_style_enumeration_uses_parsed_winners_and_bounded_shorthands() {
        let names = crate::css::inline_declaration_names(
            "color:red; width:2px; color:blue; margin:1px 2px; margin-left:4px; gap:3px; unknown-thing:1; color:purple!important; color:green; --X:ok; --x:;",
            PROPERTIES, None).unwrap();
        assert_eq!(
            names,
            [
                "width",
                "margin-top",
                "margin-right",
                "margin-bottom",
                "margin-left",
                "row-gap",
                "column-gap",
                "color",
                "--X",
                "--x"
            ]
        );
        let names = crate::css::inline_declaration_names(
            "color:not-a-color; color:; margin:bad; position:potato; --Test:'one;two';",
            PROPERTIES,
            None,
        )
        .unwrap();
        assert_eq!(names, ["--Test"]);
        assert!(
            crate::css::inline_declaration_names("border:1px solid black", PROPERTIES, None)
                .is_ok_and(|names| names.len() == 17)
        );
    }

    #[test]
    fn inline_style_enumeration_replacement_keeps_unrelated_raw_comments_and_priorities() {
        let (_, _, mut page) = fixture();
        let raw =
            "--Ink: one !important; /* punctuation :; */ color /**/ : red;   width:2px!important;";
        let result = replace(raw, "color", "blue", "", 256, &mut page.state).unwrap().unwrap();
        assert_eq!(
            result,
            "--Ink: one !important;color:blue;   width:2px!important;"
        );
        assert_eq!(
            crate::css::inline_declaration_names(&result, PROPERTIES, None).unwrap(),
            ["--Ink", "color", "width"]
        );
        assert!(replace(raw, "color", "blue", "", 4, &mut page.state).is_err());
        assert!(replace(raw, "--ink", "", "", 256, &mut page.state).unwrap().is_none());
    }

    #[test]
    fn inline_style_enumeration_failed_budget_or_value_keeps_raw_state_and_indices() {
        let (mut doc, mut forms, mut page) = fixture();
        let node = (0..doc.nodes.len())
            .find(|&n| doc.attr(n, "id") == Some("tile"))
            .unwrap();
        let before = doc.attr(node, "style").unwrap().to_owned();
        let commits = page.state.dom_commits;
        assert_eq!(
            page.console_eval(
                &mut doc,
                &mut forms,
                "document.getElementById('tile').style.setProperty('--Tone','url(una vailable)');"
            )
            .errors,
            0
        );
        let mut bridge = Bridge {
            doc: &mut doc,
            forms: &mut forms,
            state: &mut page.state,
        };
        bridge.state.copy_work = 0;
        assert!(bridge.inline_keys(STYLE_BASE + node as u32, true).is_err());
        assert_eq!(bridge.doc.attr(node, "style"), Some(before.as_str()));
        assert_eq!(bridge.state.dom_commits, commits);
        assert_eq!(
            bridge.native_access_owner(STYLE_BASE + node as u32),
            Some(WINDOW)
        );
    }
}

#[cfg(test)]
#[path="script_inline_whitespace_tests.rs"]
mod whitespace_tests;

#[cfg(test)]
#[path="script_inline_tab_size_tests.rs"]
mod tab_size_tests;

#[cfg(test)]
#[path="script_inline_white_space_boundary_tests.rs"]
mod white_space_boundary_tests;

#[cfg(test)]
#[path="script_inline_grid_alignment_tests.rs"]
mod grid_alignment_tests;

#[cfg(test)]
#[path = "script_css_extra_arguments_tests.rs"]
mod css_extra_tests;

#[cfg(test)]
#[path = "script_css_mutation_tests.rs"]
mod css_mutation_tests;

#[cfg(test)]
#[path = "script_css_invalid_priority_tests.rs"]
mod css_invalid_priority_tests;

#[cfg(test)]
#[path = "script_css_whitespace_value_tests.rs"]
mod css_whitespace_value_tests;

#[cfg(test)]
#[path = "script_css_attribute_conversion_tests.rs"]
mod css_attribute_conversion_tests;

#[cfg(test)]
#[path = "script_css_empty_component_tests.rs"]
mod css_empty_component_tests;

#[cfg(test)]
#[path = "script_css_embedded_priority_tests.rs"]
mod css_embedded_priority_tests;

#[cfg(test)]
#[path = "script_css_custom_comments_tests.rs"]
mod css_custom_comments_tests;

#[cfg(test)]
#[path = "script_css_sizing_mutation_tests.rs"]
mod css_sizing_mutation_tests;

#[cfg(test)]
#[path = "script_css_box_spacing_mutation_tests.rs"]
mod css_box_spacing_mutation_tests;

#[cfg(test)]
#[path = "script_css_inset_mutation_tests.rs"]
mod css_inset_mutation_tests;

#[cfg(test)]
#[path = "script_css_font_mutation_tests.rs"]
mod css_font_mutation_tests;

#[cfg(test)]
#[path = "script_css_flex_mutation_tests.rs"]
mod css_flex_mutation_tests;

#[cfg(test)]
#[path = "script_css_box_generation_mutation_tests.rs"]
mod css_box_generation_mutation_tests;

#[cfg(test)]
#[path = "script_css_alignment_mutation_tests.rs"]
mod css_alignment_mutation_tests;

#[cfg(test)]
#[path = "script_css_background_mutation_tests.rs"]
mod css_background_mutation_tests;

#[cfg(test)]
#[path = "script_css_gap_mutation_tests.rs"]
mod css_gap_mutation_tests;

#[cfg(test)]
#[path = "script_css_shorthand_mutation_tests.rs"]
mod css_shorthand_mutation_tests;

#[cfg(test)]
#[path = "script_css_hanging_punctuation_tests.rs"]
mod css_hanging_punctuation_tests;
#[cfg(test)]
#[path = "script_css_text_transform_tests.rs"]
mod css_text_transform_tests;
#[path = "script_css_first_letter_tests.rs"]
mod css_first_letter_tests;
#[cfg(test)]
#[path = "script_css_first_line_tests.rs"]
mod css_first_line_tests;
#[cfg(test)]
#[path = "script_css_decoration_tests.rs"]
mod css_decoration_tests;
#[cfg(test)]
#[path = "script_css_ruby_tests.rs"]
mod css_ruby_tests;
#[cfg(test)]
#[path = "script_css_text_alignment_mutation_tests.rs"]
mod css_text_alignment_mutation_tests;

#[cfg(test)]
#[path = "script_css_raw_admission_tests.rs"]
mod css_raw_admission_tests;

#[cfg(test)]
#[path = "script_font_choice_style_tests.rs"]
mod font_choice_style_tests;

#[cfg(test)]
#[path = "script_css_background_image_raw_tests.rs"]
mod css_background_image_raw_tests;

#[cfg(test)]
#[path = "script_css_position_admission_tests.rs"]
mod css_position_admission_tests;

#[cfg(test)]
#[path="script_css_text_indent_tests.rs"]
mod css_text_indent_tests;

#[cfg(test)]
#[path="script_css_word_spacing_tests.rs"]
mod word_spacing_tests;
