//! What stands around a number in the marker of a list item.
use crate::css::ListStyle;

pub(super) fn marker(style: ListStyle, count: i32) -> Option<String> {
    let text = crate::css::representation(style, count);
    match style {
        ListStyle::None => None,
        ListStyle::Disc | ListStyle::Circle | ListStyle::Square => Some(text),
        _ => Some(text + "."),
    }
}
