//! The `list-style` shorthand.
//! https://www.w3.org/TR/css-lists-3/#list-style-property
use super::*;

/// The kind of marker that a whole value in lower case gives. Its parts stand
/// in any order, each once, and a part that is left out has its first value.
/// Pictures are not loaded, so the marker behind them is used as for a file
/// that is missing.
pub(super) fn shorthand(value: &str) -> Option<ListStyle> {
    let (mut kind, mut image, mut position, mut nones) = (None, false, false, 0);
    for item in shorthand_names::items(value)? {
        if item == "none" {
            nones += 1;
        } else if matches!(item, "inside" | "outside") {
            if std::mem::replace(&mut position, true) { return None; }
        } else if let Some(found) = list_style_type_value(item) {
            if kind.replace(found).is_some() { return None; }
        } else if shorthand_names::function(item).is_some_and(|name| matches!(name, "url" | "src")) {
            if std::mem::replace(&mut image, true) { return None; }
        } else {
            return None;
        }
    }
    // Each `none` is for the kind or for the picture, whichever is not given.
    if nones > usize::from(kind.is_none()) + usize::from(!image) { return None; }
    Some(kind.unwrap_or(if nones > 0 { ListStyle::None } else { ListStyle::Disc }))
}
