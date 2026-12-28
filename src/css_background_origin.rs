//! Finite single-layer image positioning boxes, using the existing ordered cascade.
//! https://www.w3.org/TR/css-backgrounds-3/#background-origin
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundOrigin {
    BorderBox,
    PaddingBox,
    ContentBox,
}

fn keyword(value: &str) -> Option<BackgroundOrigin> {
    if value.eq_ignore_ascii_case("border-box") {
        Some(BackgroundOrigin::BorderBox)
    } else if value.eq_ignore_ascii_case("padding-box") {
        Some(BackgroundOrigin::PaddingBox)
    } else if value.eq_ignore_ascii_case("content-box") {
        Some(BackgroundOrigin::ContentBox)
    } else {
        None
    }
}

/// Existing recognized literals, including unavailable layer winners.
/// CSS-wide keywords and variables are handled by the shared declaration path.
pub(super) fn valid(value: &str) -> bool {
    keyword(value).is_some()
        || value.split(',').count() > 1
            && value.split(',').all(|part| keyword(part.trim()).is_some())
}

pub(super) fn apply(
    style: &mut Style,
    parent: &Style,
    declaration: &Declaration,
    variables: &custom_properties::Variables,
    budget: &mut custom_properties::Budget,
) -> bool {
    if declaration.name != "background-origin" {
        return false;
    }
    let has_var = custom_properties::has_var(&declaration.value);
    let substituted;
    let source = if has_var {
        match variables.substitute(&declaration.value, budget) {
            Ok(Some(value)) => {
                substituted = value;
                substituted.as_str()
            }
            Ok(None) => "initial",
            Err(()) => {
                style.background_origin = None;
                return true;
            }
        }
    } else {
        &declaration.value
    };
    let value = source.trim();
    let origin = if let Some(origin) = keyword(value) {
        Some(Some(origin))
    } else if value.eq_ignore_ascii_case("inherit") {
        Some(parent.background_origin)
    } else if ["initial", "unset", "revert", "revert-layer"]
        .iter()
        .any(|word| value.eq_ignore_ascii_case(word))
    {
        Some(Some(BackgroundOrigin::PaddingBox))
    } else if valid(value) {
        // Retain a recognized but unsupported winner, rather than resurrecting
        // an earlier supported value. Multiple-layer positioning remains unavailable in
        // this single-layer slice.
        Some(None)
    } else if has_var {
        Some(Some(BackgroundOrigin::PaddingBox))
    } else {
        None
    };
    if let Some(origin) = origin {
        style.background_origin = origin;
    }
    true
}

#[cfg(test)]
#[path = "css_background_origin_tests.rs"]
mod tests;
