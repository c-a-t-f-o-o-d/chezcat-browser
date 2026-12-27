//! Values of the style object that need a check of their own, before a script
//! sets them and when it reads them back.
//! https://drafts.csswg.org/cssom/#dom-cssstyledeclaration-setproperty
use super::*;
use crate::css::syntax;

/// Whether the property takes a value that is not empty. True for properties
/// that are checked elsewhere.
pub(super) fn takes(name: &str, value: &str, state: &mut State) -> Result<bool, String> {
    match name {
        "background" | "text-decoration" | "text-decoration-line" => script_inline_style::finite_value_valid(name, value, state),
        "fill" | "stroke" | "vertical-align" => {
            state.work(value.len().saturating_mul(4))?;
            state.copies(value.len().saturating_mul(3))?;
            let value = crate::css::without_comments(value);
            let value = syntax::plain(syntax::trim(&value));
            if wide(&value) { return Ok(true); }
            if syntax::function(&value, 0, "var").is_some() { return Ok(crate::css::inline_custom_value(&value)); }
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

/// A color, a word, or an element of the page with what to use without it.
/// Paints of other files are not loaded, so no property takes them.
/// https://www.w3.org/TR/SVG2/painting.html#SpecifyingPaint
pub(super) fn paint(value: &str) -> bool {
    if value.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("url(")) {
        return script_inline_style::one_value(value) && !value.contains('\\')
            && crate::svg_reference::leading_url(value).is_some_and(|(id, rest)| !id.is_empty()
            && (rest.is_empty() || rest.eq_ignore_ascii_case("none") || crate::css::parse_solid_color(rest).is_some()));
    }
    ["none", "context-fill", "context-stroke"].iter().any(|word| value.eq_ignore_ascii_case(word))
        || crate::css::parse_solid_color(value).is_some()
}

#[cfg(test)]
#[path = "script_style_values_tests.rs"]
mod tests;
