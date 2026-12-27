//! `font-synthesis` and `font-variant` with their longhands in a declaration
//! block. The block keeps a shorthand as written until a script changes one of
//! its parts.
//! https://drafts.csswg.org/css-fonts-4/#font-synthesis
//! https://drafts.csswg.org/css-fonts-4/#font-variant-prop
use super::*;
use crate::css::{font_variants, synthesis_text, synthesis_words, SYNTHESIS_NAMES};

/// A shorthand and its longhands in the order of their values.
struct Group { name: &'static str, parts: &'static [&'static str] }

const SYNTHESIS: Group = Group { name: "font-synthesis", parts: &SYNTHESIS_NAMES };
const VARIANTS: Group = Group { name: font_variants::WHOLE, parts: &font_variants::LONGHANDS };

pub(super) fn property(name: &str) -> bool { SYNTHESIS.has(name) || VARIANTS.has(name) }

impl Group {
    fn has(&self, name: &str) -> bool { self.name == name || self.parts.contains(&name) }

    fn of(name: &str) -> &'static Self { if VARIANTS.has(name) { &VARIANTS } else { &SYNTHESIS } }

    /// The longhands of a value, and nothing if it is not one of its own.
    fn split(&self, value: &str) -> Option<Vec<String>> {
        if self.name == VARIANTS.name { return font_variants::split(value); }
        Some(synthesis_words(value)?.iter().map(|&word| if word { "auto" } else { "none" }.to_owned()).collect())
    }

    /// The value for these longhands, which is empty if there is none.
    fn join(&self, values: &[&str]) -> Option<String> {
        if self.name == VARIANTS.name { return font_variants::join(values); }
        let words: Vec<bool> = values.iter().map(|value| match *value { "auto" => Some(true), "none" => Some(false), _ => None }).collect::<Option<_>>()?;
        Some(synthesis_text(words.try_into().ok()?))
    }

    /// A value of one of the names as scripts read it.
    fn text(&self, name: &str, value: &str) -> String {
        if self.name == VARIANTS.name { return font_variants::specified(name, value).unwrap_or_else(|| value.trim().to_ascii_lowercase()); }
        value.trim().to_ascii_lowercase()
    }
}

/// The declaration that counts for a longhand.
#[derive(Clone)]
struct Part {
    value: String,
    important: bool,
    /// The position of a shorthand whose variables are not known yet.
    pending: Option<usize>,
    /// Whether the value comes from the `font` shorthand.
    reset: bool,
}

fn wide(value: &str) -> bool { matches!(value, "inherit" | "initial" | "unset" | "revert" | "revert-layer") }

fn parts(group: &Group, style: &str, state: &mut State) -> Result<Vec<Option<Part>>, String> {
    state.work(style.len().saturating_mul(group.parts.len()).saturating_add(1))?;
    let mut parts = vec![None; group.parts.len()];
    for (index, item) in crate::css::declaration_items(style).enumerate() {
        let Some((key, raw)) = declaration(item) else { continue; };
        // The `font` shorthand resets the variants too.
        let reset = group.name == VARIANTS.name && same_name(key, "font");
        let whole = reset || same_name(key, group.name);
        let own = group.parts.iter().position(|name| same_name(key, name));
        if !whole && own.is_none() { continue; }
        state.work(raw.len())?;
        state.copies(raw.len().saturating_mul(5))?;
        let clean = crate::css::without_comments(raw);
        let (value, important) = crate::css::declaration_priority(&clean);
        let name = own.map_or(group.name, |own| group.parts[own]);
        let from_font;
        let value = if reset {
            let mut meter = crate::css::CssBudget::new(&mut state.host_work, &mut state.copy_work);
            let Some(value) = crate::css::specified_font_component(value, group.name, &mut meter)? else { continue; };
            from_font = value;
            from_font.as_str()
        } else {
            if !finite_value_valid(name, value, state)? { continue; }
            value
        };
        let variable = value.to_ascii_lowercase().contains("var(");
        let value = if variable { value.trim().to_owned() } else { group.text(name, value) };
        let words = group.split(&value).filter(|_| whole);
        for (at, part) in parts.iter_mut().enumerate().filter(|(at, _)| whole || own == Some(*at)) {
            if part.as_ref().is_some_and(|part: &Part| part.important && !important) { continue; }
            let value = words.as_ref().map_or_else(|| value.clone(), |words| words[at].clone());
            *part = Some(Part { value, important, pending: (whole && variable).then_some(index), reset });
        }
    }
    Ok(parts)
}

/// The value and priority of one of the names. A shorthand has a value if one
/// can say the same as its longhands.
pub(super) fn read(style: &str, name: &str, state: &mut State) -> Result<Option<(String, bool)>, String> {
    let group = Group::of(name);
    let parts = parts(group, style, state)?;
    if let Some(at) = group.parts.iter().position(|known| *known == name) {
        return Ok(parts[at].clone().map(|part| (if part.pending.is_some() { String::new() } else { part.value }, part.important)));
    }
    let Some(parts) = parts.iter().map(Option::as_ref).collect::<Option<Vec<&Part>>>() else { return Ok(None); };
    let first = parts[0];
    let parts = parts.iter();
    if parts.clone().any(|part| part.important != first.important || part.pending != first.pending) { return Ok(None); }
    let value = if first.pending.is_some() || first.value.is_empty() || wide(&first.value) {
        parts.clone().all(|part| part.value == first.value).then(|| first.value.clone())
    } else {
        group.join(&parts.map(|part| part.value.as_str()).collect::<Vec<_>>())
    };
    Ok(value.map(|value| (value, first.important)))
}

/// The block after one of the names got a value or lost it, and nothing when
/// it stays the same.
pub(super) fn replace(existing: &str, name: &str, value: &str, important: bool, limit: usize, state: &mut State) -> Result<Option<String>, String> {
    let group = Group::of(name);
    // A value of the `font` shorthand goes away with that one.
    let parts: Vec<Option<Part>> = parts(group, existing, state)?.into_iter().map(|part| part.filter(|part| !part.reset)).collect();
    let own = group.parts.iter().position(|known| *known == name);
    if value.is_empty() && parts.iter().enumerate().all(|(at, part)| part.is_none() || own.is_some_and(|own| own != at)) { return Ok(None); }
    let value = match group.split(value).filter(|_| own.is_none()) {
        Some(words) => group.join(&words.iter().map(String::as_str).collect::<Vec<_>>()).unwrap_or_default(),
        None if value.is_empty() || value.to_ascii_lowercase().contains("var(") => value.to_owned(),
        None => group.text(name, value),
    };
    if !value.is_empty() && read(existing, name, state)?.is_some_and(|current| current == (value.clone(), important)) { return Ok(None); }
    // A shorthand that waits for its variables stays whole. A longhand after
    // it counts more, if it is not less important.
    let pending = own.is_some() && parts.iter().flatten().any(|part| part.pending.is_some());
    if pending && (value.is_empty() || !important && parts.iter().flatten().any(|part| part.pending.is_some() && part.important)) {
        return Err("Individual font removal cannot split a pending-substitution shorthand.".into());
    }
    state.work(existing.len().saturating_mul(2))?;
    let mut result = String::new();
    let mut append = |text: &str, state: &mut State| -> Result<(), String> {
        if result.len().saturating_add(text.len()) > limit { return Err("Inline style exceeds the host string limit.".into()); }
        state.work(text.len())?;
        state.copies(text.len())?;
        result.try_reserve(text.len()).map_err(|_| "Inline style allocation failed.")?;
        result.push_str(text);
        Ok(())
    };
    let mut ended = true;
    for item in crate::css::declaration_items(existing) {
        let gone = declaration(item).is_some_and(|(key, _)| if pending { same_name(key, name) } else {
            same_name(key, group.name) || group.parts.iter().any(|name| same_name(key, name))
        });
        if gone || item.trim().is_empty() { continue; }
        if !ended { append(";", state)?; }
        append(item, state)?;
        ended = false;
    }
    let kept = parts.into_iter().enumerate().filter(|(at, _)| !pending && own.is_some_and(|own| own != *at))
        .filter_map(|(at, part)| part.map(|part| (group.parts[at], part.value, part.important)));
    for (name, value, important) in kept.chain((!value.is_empty()).then(|| (name, value.clone(), important))) {
        if !ended { append(";", state)?; }
        for text in [name, ":", &value, if important { " !important" } else { "" }, ";"] { append(text, state)?; }
        ended = true;
    }
    Ok(Some(result))
}
