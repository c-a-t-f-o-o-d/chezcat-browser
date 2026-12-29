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
        "all" | "fill" | "stroke" | "vertical-align" => {
            state.work(value.len().saturating_mul(4))?;
            state.copies(value.len().saturating_mul(3))?;
            let value = crate::css::without_comments(value);
            let value = syntax::plain(syntax::trim(&value));
            if wide(&value) { return Ok(true); }
            if syntax::substituted(&value) { return Ok(crate::css::inline_custom_value(&value)); }
            // It has the words that every property has, and no other value.
            if name == "all" { return Ok(false); }
            if name != "vertical-align" { return Ok(paint(&value)); }
            // CSS 2, section 10.8.1: a word, a length or a percentage.
            let words = ["baseline", "sub", "super", "text-top", "text-bottom", "middle", "top", "bottom"];
            Ok(words.iter().any(|word| value.eq_ignore_ascii_case(word))
                || !value.eq_ignore_ascii_case("auto") && script_inline_style::finite_value_valid("margin-top", &value, state)?)
        }
        _ => Ok(true),
    }
}

/// Properties that the reader of style sheets names with every value, or with
/// calculations that are none for them.
pub(super) const LOOSE: [&str; 4] = ["fill", "opacity", "stroke", "vertical-align"];

fn wide(value: &str) -> bool {
    ["inherit", "initial", "unset", "revert", "revert-layer"].iter().any(|word| value.eq_ignore_ascii_case(word))
}

pub(super) use crate::css::supports::paint;

#[cfg(test)]
#[path = "script_style_values_tests.rs"]
mod tests;
