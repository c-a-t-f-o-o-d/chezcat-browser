//! Specified transform values in an inline CSS declaration block.
//! https://drafts.csswg.org/cssom/#dom-cssstyledeclaration-setproperty
use super::*;
use crate::css::TransformSyntax;

pub(super) enum Declaration {
    Absent,
    Value(String),
    Unsupported,
}

fn finite_plain_rotate(value: &str) -> bool {
    let value = value.trim();
    let Some(open) = value.find('(') else { return false; };
    if !value[..open].eq_ignore_ascii_case("rotate") || !value.ends_with(')') { return false; }
    let angle = value[open + 1..value.len() - 1].trim();
    if angle.contains(['(', ')']) { return false; }
    let number = ["deg", "grad", "rad", "turn"].iter()
        .find_map(|unit| angle.get(..angle.len().saturating_sub(unit.len()))
            .filter(|_| angle.get(angle.len().saturating_sub(unit.len())..)
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(unit))));
    number.is_some_and(|number| number.parse::<f64>().is_ok_and(f64::is_finite))
        || angle.parse::<f64>().is_ok_and(|number| number == 0.0)
}

fn finite_plain_scale_x(value: &str) -> bool {
    let Some((name, arguments)) = value.split_once('(') else { return false; };
    name.eq_ignore_ascii_case("scaleX")
        && arguments.strip_suffix(')').is_some_and(|argument| {
            argument.trim().parse::<f64>().is_ok_and(f64::is_finite)
        })
}

pub(super) fn normalize(value: &str, state: &mut State) -> Result<Result<String, TransformSyntax>, String> {
    normalize_property(value, state, "transform")
}

pub(super) fn normalize_property(value: &str, state: &mut State, name: &str) -> Result<Result<String, TransformSyntax>, String> {
    let (work, copies) = crate::css::transform_source_cost(value.len());
    state.work(work)?;
    state.copies(copies)?;
    let parsed = if name == "translate" { crate::css::normalize_individual_translate(value) } else { crate::css::normalize_transform(value) };
    // Keep bounded specified CSSOM values for plain rotation and horizontal
    // scale. The CSS parser has already validated the syntax and the paint
    // path independently applies its translation grammar.
    if name == "transform" && value.len() <= 2048
        && matches!(&parsed, Err(TransformSyntax::Unsupported)) {
        let trimmed = value.trim();
        if finite_plain_rotate(trimmed) || finite_plain_scale_x(trimmed)
            || trimmed.eq_ignore_ascii_case("scale(1)") {
            state.copies(trimmed.len())?;
            return Ok(Ok(trimmed.to_owned()));
        }
    }
    Ok(parsed)
}

/// Retain an unsupported winning declaration so a later removal can still
/// distinguish it from an absent declaration.
#[cfg(test)]
fn declaration(style: &str, state: &mut State) -> Result<Declaration, String> {
    declaration_property(style, state, "transform")
}

pub(super) fn declaration_property(style: &str, state: &mut State, property: &str) -> Result<Declaration, String> {
    let mut winner = Declaration::Absent;
    let mut important = false;
    for item in crate::css::declaration_items(style) {
        let Some((name, raw)) = script_inline_style::declaration(item) else {
            continue;
        };
        if !name.eq_ignore_ascii_case(property) {
            continue;
        }
        let (value, priority) = crate::css::declaration_priority(raw);
        if value.trim().is_empty() || important && !priority {
            continue;
        }
        winner = match normalize_property(value, state, property)? {
            Ok(value) => Declaration::Value(value),
            Err(TransformSyntax::Unsupported) => Declaration::Unsupported,
            Err(TransformSyntax::Invalid) => continue,
        };
        important = priority;
    }
    Ok(winner)
}

pub(super) fn specified_property(style: &str, state: &mut State, name: &str) -> Result<String, String> {
    match declaration_property(style, state, name)? {
        Declaration::Value(value) => Ok(value),
        Declaration::Unsupported => {
            Err("The specified transform exceeds the supported translation grammar.".into())
        }
        Declaration::Absent => Ok(String::new()),
    }
}

#[cfg(test)]
#[path = "script_css_transform_trivia_tests.rs"]
mod css_transform_trivia_tests;
