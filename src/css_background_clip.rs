//! Finite single-layer color clipping, using the existing ordered cascade.
//! https://www.w3.org/TR/css-backgrounds-3/#background-clip
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundClip {
    BorderBox,
    PaddingBox,
    ContentBox,
}

fn keyword(value: &str) -> Option<BackgroundClip> {
    if value.eq_ignore_ascii_case("border-box") {
        Some(BackgroundClip::BorderBox)
    } else if value.eq_ignore_ascii_case("padding-box") {
        Some(BackgroundClip::PaddingBox)
    } else if value.eq_ignore_ascii_case("content-box") {
        Some(BackgroundClip::ContentBox)
    } else {
        None
    }
}

/// Existing recognized literals, including unavailable text/layer winners.
/// CSS-wide keywords and variables are handled by the shared declaration path.
pub(super) fn valid(value: &str) -> bool {
    keyword(value).is_some()
        || value.eq_ignore_ascii_case("text")
        || value.split(',').count() > 1
            && value.split(',').all(|part| keyword(part.trim()).is_some())
}

/// Use the same atomic grammar as application, retaining raw URL spelling.
pub(super) fn resets_background(value: &str) -> bool {
    matches!(value.to_ascii_lowercase().as_str(), "inherit" | "initial" | "unset")
        || background_shorthand::parse(value).is_some()
}

pub(super) fn apply(
    style: &mut Style,
    parent: &Style,
    declaration: &Declaration,
    variables: &custom_properties::Variables,
    budget: &mut custom_properties::Budget,
) -> bool {
    if declaration.name != "background-clip" {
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
                style.background_clip = None;
                return true;
            }
        }
    } else {
        &declaration.value
    };
    let value = source.trim();
    let clip = if let Some(clip) = keyword(value) {
        Some(Some(clip))
    } else if value.eq_ignore_ascii_case("inherit") {
        Some(parent.background_clip)
    } else if ["initial", "unset", "revert", "revert-layer"]
        .iter()
        .any(|word| value.eq_ignore_ascii_case(word))
    {
        Some(Some(BackgroundClip::BorderBox))
    } else if valid(value) {
        // Retain a recognized but unsupported winner, rather than resurrecting
        // an earlier supported value. This slice does not clip image/text or
        // multiple background layers.
        Some(None)
    } else if has_var {
        Some(Some(BackgroundClip::BorderBox))
    } else {
        None
    };
    if let Some(clip) = clip {
        style.background_clip = clip;
    }
    true
}

#[cfg(test)]
#[path = "css_background_clip_tests.rs"]
mod tests;
