//! Presentation value parsing shared by SVG images and the page cascade.
//! Each parser returns `Ok(None)` for an invalid value, which the cascade
//! ignores, and an error for valid syntax that is not implemented.
use super::*;
use crate::css::{MathKind, Percentages};

/// Properties that page rules supply to inline SVG besides color, fill and
/// stroke. The flag marks inherited properties.
const PROPERTIES: [(&str, bool); 57] = [
    ("d", false),
    ("opacity", false),
    ("fill-opacity", true),
    ("stroke-opacity", true),
    ("stop-opacity", false),
    ("stop-color", false),
    ("stroke-width", true),
    ("stroke-dasharray", true),
    ("stroke-dashoffset", true),
    ("stroke-linecap", true),
    ("stroke-linejoin", true),
    ("stroke-miterlimit", true),
    ("paint-order", true),
    ("fill-rule", true),
    ("clip-rule", true),
    ("clip-path", false),
    ("mask", false),
    ("mask-image", false),
    ("mask-type", false),
    ("mask-mode", false),
    ("display", false),
    ("overflow", false),
    ("visibility", true),
    ("transform", false),
    ("transform-origin", false),
    ("transform-box", false),
    ("filter", false),
    ("mix-blend-mode", false),
    ("isolation", false),
    ("image-rendering", true),
    ("marker", true),
    ("marker-start", true),
    ("marker-mid", true),
    ("marker-end", true),
    ("color-interpolation", true),
    ("color-interpolation-filters", true),
    ("flood-color", false),
    ("flood-opacity", false),
    ("lighting-color", false),
    ("font", true),
    ("font-family", true),
    ("font-weight", true),
    ("font-style", true),
    ("letter-spacing", true),
    ("word-spacing", true),
    ("white-space", true),
    ("direction", true),
    ("writing-mode", true),
    ("unicode-bidi", false),
    ("text-orientation", true),
    ("glyph-orientation-vertical", true),
    ("text-anchor", true),
    ("dominant-baseline", true),
    ("alignment-baseline", false),
    ("baseline-shift", false),
    ("text-decoration", false),
    ("text-decoration-line", false),
];

/// Properties whose inherited page values arrive already computed.
pub(super) fn page_text(key: &str) -> bool {
    matches!(key, "font" | "font-family" | "font-weight" | "font-style" | "letter-spacing" | "word-spacing" | "white-space" | "direction")
}

pub(super) fn index(key: &str) -> Option<usize> {
    PROPERTIES.iter().position(|(name, _)| *name == key)
}
#[cfg(test)]
pub(super) fn count() -> usize { PROPERTIES.len() }
pub(super) fn name(index: usize) -> &'static str {
    PROPERTIES[index].0
}
pub(super) fn inherited(key: &str) -> bool {
    matches!(key, "color" | "fill" | "stroke") || index(key).is_some_and(|index| PROPERTIES[index].1)
}

pub(super) fn length(text: &str, reference: f64, units: length::Units) -> ImageResult<Option<f64>> {
    length::parse(text, false, units)?.map(|value| value.resolve(reference)).transpose()
}

/// A length that cannot be negative.
pub(super) fn size(text: &str, reference: f64, units: length::Units) -> ImageResult<Option<f64>> {
    length::parse(text, false, units)?.and_then(length::Length::nonnegative).map(|value| value.resolve(reference)).transpose()
}

pub(super) fn number(text: &str) -> ImageResult<Option<f64>> { number_with(text, None) }

/// A number of an element whose font size is known.
pub(super) fn number_with(text: &str, units: Option<length::Units>) -> ImageResult<Option<f64>> {
    if text.contains('(') {
        let math = length::calculation(text, Percentages::Invalid, units)?;
        return Ok(math.filter(|math| math.kind() == MathKind::NUMBER).map(|math| length::finite(&math)));
    }
    let mut reader = Numbers::new(text);
    let value = reader.raw_number().ok().filter(|value| value.is_finite());
    Ok(value.filter(|_| !text.starts_with(',') && reader.at == text.len()))
}

/// A number, where 100% is one.
pub(super) fn ratio(text: &str, units: Option<length::Units>) -> ImageResult<Option<f64>> {
    if text.contains('(') {
        return Ok(length::calculation(text, Percentages::Separate, units)?.and_then(|math| match math.kind() {
            MathKind::NUMBER => Some(length::finite(&math)),
            MathKind::PERCENT => Some(length::finite(&math) / 100.),
            _ => None,
        }));
    }
    match text.strip_suffix('%') {
        Some(percent) => Ok(number(percent)?.map(|value| value / 100.)),
        None => number(text),
    }
}

pub(super) fn alpha(text: &str, units: Option<length::Units>) -> ImageResult<Option<f64>> {
    Ok(ratio(text, units)?.map(|value| value.clamp(0., 1.)))
}

pub(super) fn color(text: &str) -> ImageResult<Option<u32>> {
    let text = text.trim();
    let error = match super::color(text) {
        Ok(color) => return Ok(Some(color)),
        Err(error) => error,
    };
    const SYSTEM: [&str; 19] = [
        "accentcolor", "accentcolortext", "activetext", "buttonborder", "buttonface", "buttontext", "canvas",
        "canvastext", "field", "fieldtext", "graytext", "highlight", "highlighttext", "linktext", "mark",
        "marktext", "selecteditem", "selecteditemtext", "visitedtext",
    ];
    // Valid colors outside the supported syntax stay unavailable, never invalid.
    if crate::css::color_function(text) == Some(crate::css::ColorFunction::Unsupported) || SYSTEM.iter().any(|name| text.eq_ignore_ascii_case(name)) {
        return Err(error);
    }
    Ok(None)
}

pub(super) fn paint(text: &str) -> ImageResult<Option<Paint>> {
    let text = text.trim();
    if text.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("url(")) {
        // Other resources are never requested. Like a missing element, they
        // leave the fallback, and no element has an empty identifier.
        let Some((id, rest)) = crate::svg_reference::leading_url(text) else {
            return Ok(None);
        };
        let fallback = if rest.is_empty() || rest.eq_ignore_ascii_case("none") {
            Fallback::None
        } else if rest.eq_ignore_ascii_case("currentcolor") {
            Fallback::Current
        } else if rest.to_ascii_lowercase().starts_with("url(") {
            return Ok(None);
        } else {
            match color(rest)? {
                Some(color) => Fallback::Solid(color),
                None => return Ok(None),
            }
        };
        return Ok(Some(Paint::Server(id.into(), fallback)));
    }
    Ok(match text.to_ascii_lowercase().as_str() {
        "none" => Some(Paint::None),
        "currentcolor" => Some(Paint::Current),
        "context-fill" => Some(Paint::Context(false)),
        "context-stroke" => Some(Paint::Context(true)),
        _ => color(text)?.map(Paint::Solid),
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Layer {
    Fill,
    Stroke,
    Markers,
}
pub(super) const NORMAL_ORDER: [Layer; 3] = [Layer::Fill, Layer::Stroke, Layer::Markers];

/// Paint layers from first to last. Omitted layers follow the listed ones in
/// their normal order.
pub(super) fn paint_order(text: &str) -> Option<[Layer; 3]> {
    if text == "normal" {
        return Some(NORMAL_ORDER);
    }
    let mut order = Vec::new();
    for word in text.split_ascii_whitespace() {
        let layer = match word {
            "fill" => Layer::Fill,
            "stroke" => Layer::Stroke,
            "markers" => Layer::Markers,
            _ => return None,
        };
        if order.contains(&layer) {
            return None;
        }
        order.push(layer);
    }
    if order.is_empty() {
        return None;
    }
    for layer in NORMAL_ORDER {
        if !order.contains(&layer) {
            order.push(layer);
        }
    }
    order.try_into().ok()
}

pub(super) fn overflow_visible(text: &str) -> Option<bool> {
    let mut words = text.split_ascii_whitespace();
    let known = |word: &str| matches!(word, "visible" | "auto" | "hidden" | "scroll" | "clip");
    let open = |word: &str| matches!(word, "visible" | "auto");
    match (words.next(), words.next(), words.next()) {
        (Some(one), None, None) if known(one) => Some(open(one)),
        (Some(one), Some(two), None) if known(one) && known(two) => Some(open(one) && open(two)),
        _ => None,
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Validity {
    Valid,
    Invalid,
    Unsupported,
}

/// The data of the `d` property. The outer None is invalid, and the inner one
/// is `none`, which draws nothing.
/// https://www.w3.org/TR/SVG2/paths.html#TheDProperty
pub(super) fn path_data(text: &str) -> Option<Option<Arc<str>>> {
    if text.eq_ignore_ascii_case("none") {
        return Some(None);
    }
    let inner = match text.get(..5).filter(|name| name.eq_ignore_ascii_case("path(")) {
        // The end of a value closes its open function.
        Some(_) => text[5..].strip_suffix(')').unwrap_or(&text[5..]).trim(),
        None => text,
    };
    let data = crate::css::css_string(inner)?;
    // Unlike the attribute, a value with an error is invalid as a whole.
    whole_path(&data).then(|| Some(data.into()))
}

/// The path data of an element.
pub(super) fn path_of<'a>(node: &'a Node, style: &'a Style) -> &'a str {
    match &style.path {
        Some(data) => data.as_deref().unwrap_or(""),
        None => node.attr("d").unwrap_or(""),
    }
}

/// The target of clip-path, mask or mask-image. The outer None is invalid. A
/// resource of another document is never requested and names no element.
pub(super) fn effect(key: &str, text: &str) -> ImageResult<Option<Option<Arc<str>>>> {
    if text.eq_ignore_ascii_case("none") {
        return Ok(Some(None));
    }
    if let Some((id, "")) = crate::svg_reference::leading_url(text) {
        return Ok(Some(Some(id.into())));
    }
    let lower = text.to_ascii_lowercase();
    let known: &[&str] = if key == "clip-path" {
        &["inset(", "circle(", "ellipse(", "polygon(", "path(", "rect(", "xywh(", "shape("]
    } else {
        &["gradient(", "image(", "image-set(", "cross-fade(", "element(", "paint("]
    };
    let boxes = ["border-box", "padding-box", "content-box", "margin-box", "fill-box", "stroke-box", "view-box"];
    let boxed = key == "clip-path" && lower.split_ascii_whitespace().all(|word| boxes.contains(&word)) && !lower.is_empty();
    let layered = key != "clip-path" && crate::svg_reference::leading_url(text).is_some();
    if known.iter().any(|name| lower.contains(name)) && lower.ends_with(|c: char| c == ')' || c.is_ascii_alphanumeric() || c == '%') || boxed || layered {
        return Err(format!("SVG {key} shapes, boxes and further layers are not implemented."));
    }
    Ok(None)
}

/// Whether a value refers to a resource of another document. A page keeps the
/// content of an element whose effect it cannot load.
fn external(key: &str, text: &str) -> bool {
    matches!(key, "clip-path" | "mask" | "mask-image" | "filter")
        && text.to_ascii_lowercase().contains("url(")
        && crate::svg_reference::leading_url(text).is_some_and(|(id, _)| id.is_empty())
}

/// Check a cascaded value without knowing the element that will use it.
pub(super) fn validity(key: &str, text: &str) -> Validity {
    if external(key, text) {
        return Validity::Unsupported;
    }
    let initial = Style::default();
    match style_property(&mut Style::default(), &initial, key, text, (1., 1.)) {
        Ok(true) => Validity::Valid,
        Ok(false) => Validity::Invalid,
        Err(_) => Validity::Unsupported,
    }
}
