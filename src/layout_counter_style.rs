//! The text of the marker of a list item.
use crate::css::{ComputedProperties, ListStyle, Style};

pub(super) fn marker(page: &ComputedProperties, node: usize, style: &Style) -> Option<String> {
    // An arrow that is closed points to where the text goes on.
    if style.spacing_rtl && style.list_style.name() == Some("disclosure-closed") { return Some("\u{25c2} ".into()); }
    let number = if style.list_style.is_fixed() { 1 } else { page.ordinal(node) };
    page.counter_styles().marker(&style.list_style, number).filter(|text| !text.is_empty() && style.list_style != ListStyle::None)
}
