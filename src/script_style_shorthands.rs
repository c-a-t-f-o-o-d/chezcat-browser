//! Shorthands and their longhands in one declaration block. The block keeps a
//! shorthand as it was written until a script changes one of its longhands.
//! Every read and change sees the longhands that it stands for.
//! https://drafts.csswg.org/cssom/#css-declaration-blocks
use super::*;
use crate::css::supports::parts::{join, parts, shorthands, split};

/// These are named as they are written by the reader of style sheets.
const WHOLE: [&str; 6] = ["grid-column", "list-style", "marker", "text-align", "vertical-align", "white-space"];
/// The priority of these is not known to it either.
const UNRANKED: [&str; 3] = ["grid-column", "list-style", "marker"];

pub(super) fn unranked(name: &str) -> bool { UNRANKED.iter().any(|whole| *whole == name || parts(whole).is_some_and(|parts| parts.contains(&name))) }

/// A valid declaration that counts against others of its own name.
struct Winner { name: &'static str, parts: &'static [&'static str], index: usize, important: bool, text: String }

/// The declaration that decides about a longhand.
struct Part { value: Option<String>, important: bool, from: Option<&'static str>, index: usize }

fn longhands<'a>(name: &'a &'static str) -> &'a [&'static str] { parts(name).unwrap_or(std::slice::from_ref(name)) }

fn clean(raw: &str, state: &mut State) -> Result<(String, bool), String> {
    state.work(raw.len())?;
    state.copies(raw.len().saturating_mul(2))?;
    let text = crate::css::without_comments(raw);
    let (value, important) = crate::css::declaration_priority(&text);
    Ok((crate::css::syntax::plain(value.trim()).into_owned(), important))
}

/// The name of the list that a declaration has, when it is a part of a
/// shorthand or has parts.
fn known(name: &str) -> Option<&'static str> { PROPERTIES.binary_search(&name).ok().map(|at| PROPERTIES[at]) }

/// The valid declarations of other names that set a longhand of this one.
fn others(style: &str, name: &'static str, state: &mut State) -> Result<Vec<Winner>, String> {
    let own = longhands(&name);
    // Most names are in no shorthand.
    if own.len() == 1 && !shorthands().iter().any(|(_, parts)| parts.contains(&name)) { return Ok(Vec::new()); }
    state.work(style.len().saturating_mul(2).saturating_add(1))?;
    let mut found: Vec<&'static str> = Vec::new();
    for item in crate::css::declaration_items(style) {
        let Some((key, _)) = declaration(item) else { continue; };
        if key.len() > 64 || key.starts_with("--") { continue; }
        let key = crate::css::syntax::name(key).trim().to_ascii_lowercase();
        let Some(key) = known(&key).filter(|key| *key != name && !found.contains(key)) else { continue; };
        if longhands(&key).iter().any(|part| own.contains(part)) { found.push(key); }
    }
    let mut winners = Vec::new();
    for name in found { winners.extend(winner_of(style, name, state)?); }
    Ok(winners)
}

fn winner_of(style: &str, name: &'static str, state: &mut State) -> Result<Option<Winner>, String> {
    let Some((index, raw, _)) = raw_winner_with_priority(style, name, state)? else { return Ok(None); };
    let (text, important) = clean(raw, state)?;
    Ok(Some(Winner { name, parts: parts(name).unwrap_or(&[]), index, important, text }))
}

/// What the block says about one longhand.
fn part(name: &'static str, winners: &[Winner]) -> Option<Part> {
    let own = winners.iter().filter(|winner| winner.name == name || winner.parts.contains(&name)).max_by_key(|winner| (winner.important, winner.index))?;
    let (value, from) = match own.parts.iter().position(|part| *part == name) {
        Some(at) => (split(own.name, &own.text).map(|mut values| values.swap_remove(at)), Some(own.name)),
        None => (Some(own.text.clone()), None),
    };
    Some(Part { value, important: own.important, from, index: own.index })
}

/// The value and priority of a name that other declarations of the block set
/// too. Nothing if its own declaration decides alone.
pub(in super::super) fn read(style: &str, name: &str, state: &mut State) -> Result<Option<(String, bool)>, String> {
    let Some(name) = known(name) else { return Ok(None); };
    let mut winners = others(style, name, state)?;
    if winners.is_empty() { return Ok(None); }
    winners.extend(winner_of(style, name, state)?);
    let Some(names) = parts(name) else {
        let Some(part) = part(name, &winners) else { return Ok(None); };
        if part.from.is_none() { return Ok(None); }
        return Ok(Some((part.value.unwrap_or_default(), part.important)));
    };
    state.work(names.len().saturating_mul(winners.len()).saturating_mul(8))?;
    let mut found = Vec::new();
    for longhand in names {
        let Some(part) = part(longhand, &winners) else { return Ok(Some((String::new(), false))); };
        found.push(part);
    }
    // The whole shorthand is still there as it was written.
    if found.iter().all(|part| part.from == Some(name)) { return Ok(None); }
    if found.iter().any(|part| part.important != found[0].important) { return Ok(Some((String::new(), false))); }
    let important = found[0].important;
    let Some(values) = found.iter().map(|part| part.value.as_deref()).collect::<Option<Vec<_>>>() else {
        // Longhands that wait for the variables of one declaration.
        let (from, index) = (found[0].from, found[0].index);
        let text = winners.iter().find(|winner| Some(winner.name) == from && winner.name != name && winner.parts.len() == names.len());
        return Ok(Some((text.filter(|_| found.iter().all(|part| part.index == index)).map_or_else(String::new, |winner| winner.text.clone()), important)));
    };
    Ok(Some((join(name, &values).unwrap_or_default(), important)))
}

/// Whether a declaration of this name can have this value.
fn admitted(name: &str, value: &str, state: &mut State) -> Result<bool, String> {
    state.copies(name.len().saturating_add(value.len()).saturating_add(1))?;
    Ok(raw_winner_with_priority(&format!("{name}:{value}"), name, state)?.is_some())
}

/// The declarations that a shorthand leaves for its other longhands. Nothing
/// if they cannot say the same.
fn rest(name: &str, parts: &[&'static str], text: &str, important: bool, without: &[&str], state: &mut State) -> Result<Option<String>, String> {
    let Some(values) = split(name, text) else { return Ok(None); };
    let mut result = String::new();
    for (part, value) in parts.iter().zip(values).filter(|(part, _)| !without.contains(part)) {
        // No style has this longhand, and only its first value can go.
        if known(part).is_none() {
            if value.split(", ").all(|value| value == "scroll") { continue; }
            return Ok(None);
        }
        if !admitted(part, &value, state)? { return Ok(None); }
        for text in [*part, ":", &*value, if important { " !important;" } else { ";" }] { result.push_str(text); }
    }
    state.copies(result.len())?;
    Ok(Some(result))
}

/// The block after a name got a value, or lost it when the value is empty.
/// The outer nothing leaves the change to the own declaration of the name,
/// and the inner one says that the block stays the same.
pub(super) fn replace(existing: &str, name: &str, value: &str, important: bool, limit: usize, state: &mut State) -> Result<Option<Option<String>>, String> {
    let Some(name) = known(name) else { return Ok(None); };
    let winners = others(existing, name, state)?;
    if winners.is_empty() { return Ok(None); }
    let own = longhands(&name);
    let inside = |winner: &Winner| longhands(&winner.name).iter().all(|part| own.contains(part));
    // The shorthands of boxes replace their own sides.
    if boxed(name) && winners.iter().all(inside) { return Ok(None); }
    if !value.is_empty() {
        let prior = winner_of(existing, name, state)?;
        // A declaration that stays must not count more than the new one.
        let needed = winners.iter().any(|winner| inside(winner) || winner.important && !important || prior.as_ref().is_some_and(|prior| prior.index < winner.index));
        if !needed { return Ok(None); }
        if read(existing, name, state)?.is_some_and(|(text, priority)| text == value && priority == important) { return Ok(Some(None)); }
    }
    state.work(existing.len().saturating_mul(4).saturating_add(1))?;
    let mut result = String::new();
    let mut append = |text: &str, state: &mut State| -> Result<(), String> {
        if result.len().saturating_add(text.len()).saturating_add(1) > limit { return Err("Inline style exceeds the host string limit.".into()); }
        state.work(text.len())?;
        state.copies(text.len())?;
        result.try_reserve(text.len().saturating_add(1)).map_err(|_| "Inline style allocation failed.")?;
        result.push_str(text);
        if !text.ends_with(';') { result.push(';'); }
        Ok(())
    };
    for item in crate::css::declaration_items(existing) {
        if item.trim().is_empty() { continue; }
        let winner = declaration(item).and_then(|(key, raw)| winners.iter().find(|winner| same_name(key, winner.name)).map(|winner| (winner, raw)));
        if declaration(item).is_some_and(|(key, _)| same_name(key, name)) { continue; }
        if let Some((winner, raw)) = winner {
            if inside(winner) { continue; }
            let (text, priority) = clean(raw, state)?;
            if (value.is_empty() || priority && !important) && admitted(winner.name, &text, state)? {
                match rest(winner.name, winner.parts, &text, priority, own, state)? {
                    Some(text) => { if !text.is_empty() { append(&text, state)?; } continue; }
                    // What waits for its variables cannot be taken apart.
                    None if value.is_empty() => return Ok(Some(None)),
                    None => {}
                }
            }
        }
        append(item, state)?;
    }
    if !value.is_empty() {
        state.copies(name.len().saturating_add(value.len()).saturating_add(13))?;
        append(&format!("{name}:{value}{};", if important { " !important" } else { "" }), state)?;
    }
    Ok(Some(Some(result)))
}

/// The names of a block with the longhands of every shorthand, each at the
/// declaration that decides about it.
pub(super) fn listed(style: &str, names: Vec<String>, state: &mut State) -> Result<Vec<String>, String> {
    let wholes: Vec<&'static str> = names.iter().filter_map(|name| WHOLE.into_iter().find(|whole| whole == name)).collect();
    if wholes.is_empty() { return Ok(names); }
    let mut deciding = Vec::new();
    for whole in &wholes {
        let mut winners = others(style, whole, state)?;
        winners.extend(winner_of(style, whole, state)?);
        for longhand in parts(whole).unwrap_or(&[]) { deciding.extend(part(longhand, &winners).map(|part| (*longhand, part.from))); }
    }
    let mut result = Vec::with_capacity(names.len() + deciding.len());
    for name in names {
        if wholes.iter().any(|whole| *whole == name) {
            result.extend(deciding.iter().filter(|(_, from)| from.is_some_and(|from| from == name)).map(|(longhand, _)| (*longhand).to_owned()));
        } else if deciding.iter().all(|(longhand, from)| *longhand != name || from.is_none()) { result.push(name); }
    }
    state.copies(result.iter().map(|name| name.len().saturating_add(24)).sum())?;
    Ok(result)
}

#[cfg(test)]
#[path = "script_style_shorthands_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "script_style_drawing_tests.rs"]
mod drawing_tests;
