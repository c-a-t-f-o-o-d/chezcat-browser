//! `font-synthesis` and its longhands in a declaration block. The block keeps
//! the shorthand as written until a script changes one of its parts.
//! https://drafts.csswg.org/css-fonts-4/#font-synthesis
use super::*;
use crate::css::{synthesis_text, synthesis_words, SYNTHESIS_NAMES};

pub(super) fn property(name: &str) -> bool { name == "font-synthesis" || SYNTHESIS_NAMES.contains(&name) }

/// The declaration that counts for a longhand.
#[derive(Clone)]
struct Part {
    value: String,
    important: bool,
    /// The position of a shorthand whose variables are not known yet.
    pending: Option<usize>,
}

fn wide(value: &str) -> bool { matches!(value, "inherit" | "initial" | "unset" | "revert" | "revert-layer") }

fn parts(style: &str, state: &mut State) -> Result<[Option<Part>; 4], String> {
    state.work(style.len().saturating_mul(4).saturating_add(1))?;
    let mut parts = [None, None, None, None];
    for (index, item) in crate::css::declaration_items(style).enumerate() {
        let Some((key, raw)) = declaration(item) else { continue; };
        let whole = same_name(key, "font-synthesis");
        let own = SYNTHESIS_NAMES.iter().position(|name| same_name(key, name));
        if !whole && own.is_none() { continue; }
        state.work(raw.len())?;
        state.copies(raw.len().saturating_mul(5))?;
        let clean = crate::css::without_comments(raw);
        let (value, important) = crate::css::declaration_priority(&clean);
        let name = own.map_or("font-synthesis", |own| SYNTHESIS_NAMES[own]);
        if !finite_value_valid(name, value, state)? { continue; }
        let variable = value.to_ascii_lowercase().contains("var(");
        let value = if variable { value.trim().to_owned() } else { value.trim().to_ascii_lowercase() };
        let words = synthesis_words(&value);
        for (at, part) in parts.iter_mut().enumerate().filter(|(at, _)| whole || own == Some(*at)) {
            if part.as_ref().is_some_and(|part: &Part| part.important && !important) { continue; }
            let value = match words.filter(|_| whole) {
                Some(words) => if words[at] { "auto" } else { "none" }.to_owned(),
                None => value.clone(),
            };
            *part = Some(Part { value, important, pending: (whole && variable).then_some(index) });
        }
    }
    Ok(parts)
}

/// The value and priority of one of the names. A shorthand has a value if one
/// can say the same as its longhands.
pub(super) fn read(style: &str, name: &str, state: &mut State) -> Result<Option<(String, bool)>, String> {
    let parts = parts(style, state)?;
    if let Some(at) = SYNTHESIS_NAMES.iter().position(|known| *known == name) {
        return Ok(parts[at].clone().map(|part| (if part.pending.is_some() { String::new() } else { part.value }, part.important)));
    }
    let [Some(first), Some(_), Some(_), Some(_)] = &parts else { return Ok(None); };
    let parts = parts.iter().flatten();
    if parts.clone().any(|part| part.important != first.important || part.pending != first.pending) { return Ok(None); }
    let value = if first.pending.is_some() || wide(&first.value) {
        parts.clone().all(|part| part.value == first.value).then(|| first.value.clone())
    } else {
        parts.map(|part| match part.value.as_str() { "auto" => Some(true), "none" => Some(false), _ => None })
            .collect::<Option<Vec<bool>>>().map(|words| synthesis_text([words[0], words[1], words[2], words[3]]))
    };
    Ok(value.map(|value| (value, first.important)))
}

/// The block after one of the names got a value or lost it, and nothing when
/// it stays the same.
pub(super) fn replace(existing: &str, name: &str, value: &str, important: bool, limit: usize, state: &mut State) -> Result<Option<String>, String> {
    let parts = parts(existing, state)?;
    let own = SYNTHESIS_NAMES.iter().position(|known| *known == name);
    if value.is_empty() && parts.iter().enumerate().all(|(at, part)| part.is_none() || own.is_some_and(|own| own != at)) { return Ok(None); }
    let value = match synthesis_words(value).filter(|_| own.is_none()) {
        Some(words) => synthesis_text(words),
        None => value.to_owned(),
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
            same_name(key, "font-synthesis") || SYNTHESIS_NAMES.iter().any(|name| same_name(key, name))
        });
        if gone || item.trim().is_empty() { continue; }
        if !ended { append(";", state)?; }
        append(item, state)?;
        ended = false;
    }
    let kept = parts.into_iter().enumerate().filter(|(at, _)| !pending && own.is_some_and(|own| own != *at))
        .filter_map(|(at, part)| part.map(|part| (SYNTHESIS_NAMES[at], part.value, part.important)));
    for (name, value, important) in kept.chain((!value.is_empty()).then(|| (name, value.clone(), important))) {
        if !ended { append(";", state)?; }
        for text in [name, ":", &value, if important { " !important" } else { "" }, ";"] { append(text, state)?; }
        ended = true;
    }
    Ok(Some(result))
}
