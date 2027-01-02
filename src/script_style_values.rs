//! Values of the style object that need a check of their own, before a script
//! sets them and when it reads them back.
//! https://drafts.csswg.org/cssom/#dom-cssstyledeclaration-setproperty
use super::*;
use crate::css::syntax;

/// Whether the property takes a value that is not empty. True for properties
/// that are checked elsewhere.
pub(super) fn takes(name: &str, value: &str, state: &mut State) -> Result<bool, String> {
    match name {
        "font" | "background" | "text-decoration" | "text-decoration-line" => script_inline_style::finite_value_valid(name, value, state),
        "all" | "fill" | "stroke" => {
            state.work(value.len().saturating_mul(4))?;
            state.copies(value.len().saturating_mul(3))?;
            let value = crate::css::without_comments(value);
            let value = syntax::plain(syntax::trim(&value));
            if wide(&value) { return Ok(true); }
            if syntax::substituted(&value) { return Ok(crate::css::inline_custom_value(&value)); }
            // It has the words that every property has, and no other value.
            if name == "all" { return Ok(false); }
            Ok(paint(&value))
        }
        _ if name == "list-style" || crate::css::supports::of_drawings(name) => {
            state.work(value.len().saturating_mul(4))?;
            state.copies(value.len().saturating_mul(3))?;
            Ok(crate::css::supports::declaration(name, &crate::css::without_comments(value)))
        }
        _ => Ok(true),
    }
}

/// Whether the reader of style sheets names this property with every value, or
/// with calculations that are none for it.
pub(super) fn loose(name: &str) -> bool { matches!(name, "fill" | "opacity" | "stroke" | "list-style") || crate::css::supports::of_drawings(name) }

fn wide(value: &str) -> bool {
    ["inherit", "initial", "unset", "revert", "revert-layer"].iter().any(|word| value.eq_ignore_ascii_case(word))
}

pub(super) use crate::css::supports::paint;

#[cfg(test)]
#[path = "script_style_values_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "script_style_strings_tests.rs"]
mod strings_tests;
