//! What stands at the end of a line that goes over the edge of its block.
//! https://www.w3.org/TR/css-overflow-4/#text-overflow
use super::*;
use std::sync::Arc;

pub(crate) const NAME: &str = "text-overflow";

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LineEnd {
    Clip,
    Ellipsis,
    Text(Arc<str>),
    /// Without a length it is as long as one em. Lengths of computed styles
    /// are pixels or parts of the line.
    Fade(Option<Length>),
}

/// One value is for the end of the lines, and two are for their left and
/// their right side.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LineEnds { End(LineEnd), Sides([LineEnd; 2]) }

/// Nothing if the lines are clipped and no more.
pub(crate) type TextOverflow = Option<Arc<LineEnds>>;

fn one(item: &str) -> Option<LineEnd> {
    if item.starts_with(['"', '\'']) { return syntax::string_at(item, 0).map(|(text, _)| LineEnd::Text(text.into())); }
    let word = item.to_ascii_lowercase();
    Some(match word.as_str() {
        "clip" => LineEnd::Clip,
        "ellipsis" => LineEnd::Ellipsis,
        "fade" => LineEnd::Fade(None),
        _ => {
            let length = word.strip_prefix("fade(")?.strip_suffix(')')?.trim();
            if length.is_empty() { return Some(LineEnd::Fade(None)); }
            LineEnd::Fade(Some(box_spacing::length(length, true).filter(|length| *length != Length::Auto)?))
        }
    })
}

/// A valid value as it is written.
pub(super) fn read(text: &str) -> Option<TextOverflow> {
    let ends = match text_emphasis::items(text)?[..] {
        [end] => LineEnds::End(one(end)?),
        [left, right] => LineEnds::Sides([one(left)?, one(right)?]),
        _ => return None,
    };
    Some((ends != LineEnds::End(LineEnd::Clip)).then(|| Arc::new(ends)))
}

/// Set a value as it is written. The content of a string keeps its letters.
pub(super) fn literal(style: &mut Style, parent: Option<&Style>, text: &str) -> bool {
    let text = text.trim();
    let word = |word: &str| text.eq_ignore_ascii_case(word);
    let value = if word("initial") || word("unset") { None }
        else if word("inherit") { parent.and_then(|parent| parent.line_ends.clone()) }
        else if let Some(value) = read(text) { value }
        else { return false };
    style.line_ends = value;
    true
}

/// Lengths of a font and of the window become pixels.
pub(super) fn computed<'a>(style: &mut Style, units: impl Into<glyph_units::Units<'a>> + Copy) {
    fn all(ends: &mut LineEnds) -> &mut [LineEnd] { match ends { LineEnds::End(end) => std::slice::from_mut(end), LineEnds::Sides(ends) => ends } }
    let Some(mut ends) = style.line_ends.as_deref().cloned() else { return };
    let mut open = false;
    for end in all(&mut ends) {
        let LineEnd::Fade(Some(length)) = end else { continue };
        if matches!(length, Length::Px(_) | Length::Percent(_)) { continue; }
        *length = custom_properties::inherited_layout_length(sizing_math::resolve_viewport(length.clone(), units), style);
        open = true;
    }
    if open { style.line_ends = Some(Arc::new(ends)); }
}

/// The value that scripts read. Nothing, if a length is not known.
pub(super) fn text(own: Option<&LineEnds>) -> Option<String> {
    let one = |end: &LineEnd| Some(match end {
        LineEnd::Clip => "clip".into(),
        LineEnd::Ellipsis => "ellipsis".into(),
        LineEnd::Text(text) => text_emphasis::written(text),
        LineEnd::Fade(None) => "fade".into(),
        LineEnd::Fade(Some(length)) => format!("fade({})", vertical_align::length_text(length)?),
    });
    match own {
        None => one(&LineEnd::Clip),
        Some(LineEnds::End(end)) => one(end),
        Some(LineEnds::Sides([left, right])) => Some(format!("{} {}", one(left)?, one(right)?)),
    }
}

#[cfg(test)]
#[path = "css_text_overflow_tests.rs"]
mod tests;
