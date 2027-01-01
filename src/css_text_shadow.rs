//! The shadows of text.
//! https://www.w3.org/TR/css-text-decor-4/#text-shadow-property
use super::*;
use std::sync::Arc;

pub(super) const NAME: &str = "text-shadow";

/// One shadow. Lengths of computed styles are pixels.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TextShadow {
    /// How far it is to the right and below the text.
    pub(crate) offset: [Length; 2],
    pub(crate) blur: Length,
    /// How much it is wider than the text on each side.
    pub(crate) spread: Length,
    pub(crate) color: ParsedColor,
    /// It falls into the letters, and not behind them.
    pub(crate) inset: bool,
}

/// The shadows of a style, the upper ones first.
pub(crate) type Shadows = Option<Arc<[TextShadow]>>;

/// A length without percentages. Only a calculation can be less than nothing
/// where that is not allowed, and counts as nothing.
fn length(item: &str, negative: bool) -> Option<Length> {
    let length = box_spacing::length(item, negative)?;
    (length != Length::Auto && !length.has_percentage()).then_some(length)
}

/// The lengths stand together, and the color and the word at either side.
/// https://www.w3.org/TR/css-backgrounds-3/#typedef-shadow
fn shadow(items: &[&str]) -> Option<TextShadow> {
    let (mut lengths, mut color, mut inset): (Vec<Length>, _, _) = (Vec::new(), None, false);
    let mut closed = false;
    for item in items {
        // Only the first two lengths can be negative.
        if let Some(length) = length(item, lengths.len() < 2) {
            if closed || lengths.len() == 4 { return None; }
            lengths.push(length);
            continue;
        }
        closed = !lengths.is_empty();
        if *item == "inset" { if std::mem::replace(&mut inset, true) { return None; } }
        else if color.replace(parse_solid_color(item)?).is_some() { return None; }
    }
    let mut lengths = lengths.into_iter();
    Some(TextShadow {
        offset: [lengths.next()?, lengths.next()?],
        blur: lengths.next().unwrap_or(Length::Px(0.0)), spread: lengths.next().unwrap_or(Length::Px(0.0)),
        color: color.unwrap_or(ParsedColor::CurrentColor), inset,
    })
}

/// A valid value in lower case.
pub(super) fn read(text: &str) -> Option<Shadows> {
    if text.trim() == "none" { return Some(None); }
    let items = shorthand_names::items(text)?;
    items.split(|item| *item == ",").map(shadow).collect::<Option<Arc<[TextShadow]>>>().map(Some)
}

/// Lengths of a font and of the window become pixels.
pub(super) fn computed<'a>(style: &mut Style, units: impl Into<glyph_units::Units<'a>> + Copy) {
    let open = |length: &Length| !matches!(length, Length::Px(_));
    if !style.shadows.iter().flat_map(|own| own.iter()).any(|own| own.offset.iter().chain([&own.blur, &own.spread]).any(open)) { return; }
    let Some(mut own) = style.shadows.as_deref().map(<[TextShadow]>::to_vec) else { return };
    for shadow in &mut own {
        let [right, down] = &mut shadow.offset;
        for length in [right, down, &mut shadow.blur, &mut shadow.spread] {
            if open(length) { *length = custom_properties::inherited_layout_length(sizing_math::resolve_viewport(length.clone(), units), style); }
        }
    }
    style.shadows = Some(own.into());
}

/// The value that scripts read. Nothing, if a length is not known.
pub(super) fn text(own: Option<&[TextShadow]>, current: u32) -> Option<String> {
    let Some(own) = own else { return Some("none".into()) };
    let shadows = own.iter().map(|own| {
        let mut parts = vec![text_decoration::color_text(own.color.resolve(current | 0xff00_0000))];
        for length in own.offset.iter().chain([&own.blur]) { parts.push(vertical_align::length_text(length)?); }
        // Few pages know this length, and those that do not should not see it.
        if own.spread != Length::Px(0.0) { parts.push(vertical_align::length_text(&own.spread)?); }
        if own.inset { parts.push("inset".into()); }
        Some(parts.join(" "))
    });
    Some(shadows.collect::<Option<Vec<_>>>()?.join(", "))
}

#[cfg(test)]
#[path = "css_text_shadow_tests.rs"]
mod tests;
