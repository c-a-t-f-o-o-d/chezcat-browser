//! Presentation value parsing shared by SVG images and the page cascade.
//! Each parser returns `Ok(None)` for an invalid value, which the cascade
//! ignores, and an error for valid syntax that is not implemented.
use super::*;

/// Properties that page rules supply to inline SVG besides color, fill and
/// stroke. The flag marks inherited properties.
const PROPERTIES: [(&str, bool); 22] = [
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
];

pub(super) fn index(key: &str) -> Option<usize> {
    PROPERTIES.iter().position(|(name, _)| *name == key)
}
pub(super) fn name(index: usize) -> &'static str {
    PROPERTIES[index].0
}
pub(super) fn inherited(key: &str) -> bool {
    matches!(key, "color" | "fill" | "stroke" | "marker" | "marker-start" | "marker-mid" | "marker-end" | "color-interpolation-filters" | "image-rendering") || index(key).is_some_and(|index| PROPERTIES[index].1)
}

fn function(text: &str) -> bool {
    text.contains('(')
}

pub(super) fn length(text: &str, reference: f64, (font, root): (f64, f64)) -> ImageResult<Option<f64>> {
    let text = text.trim();
    let number = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let unit = text[number.len()..].to_ascii_lowercase();
    if function(text)
        || number.parse::<f64>().is_ok()
            && matches!(unit.as_str(), "ex" | "ch" | "cap" | "ic" | "lh" | "rlh" | "vw" | "vh" | "vi" | "vb" | "vmin" | "vmax")
    {
        return Err("SVG length unit or expression is not implemented.".into());
    }
    // The shared number reader skips separators that are invalid here.
    if text.starts_with(',') {
        return Ok(None);
    }
    match geometry::parse(text, false, false)? {
        Some(value) => value.font(font, root).resolve(reference),
        None => Ok(None),
    }
}

pub(super) fn number(text: &str) -> ImageResult<Option<f64>> {
    if function(text) {
        return Err("SVG numeric expressions are not implemented.".into());
    }
    let mut reader = Numbers::new(text);
    let value = reader.raw_number().ok().filter(|value| value.is_finite());
    Ok(value.filter(|_| !text.starts_with(',') && reader.at == text.len()))
}

pub(super) fn alpha(text: &str) -> ImageResult<Option<f64>> {
    let value = match text.strip_suffix('%') {
        Some(percent) => number(percent)?.map(|value| value / 100.),
        None => number(text)?,
    };
    Ok(value.map(|value| value.clamp(0., 1.)))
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
    if function(text) || SYSTEM.iter().any(|name| text.eq_ignore_ascii_case(name)) {
        return Err(error);
    }
    Ok(None)
}

pub(super) fn paint(text: &str) -> ImageResult<Option<Paint>> {
    let text = text.trim();
    if text.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("url(")) {
        let end = text.find(')').ok_or("Invalid SVG paint URL.")?;
        let inner = text[4..end].trim().trim_matches(['\'', '"']);
        let id = crate::svg_reference::fragment(inner)
            .filter(|id| !id.is_empty() && !id.contains(char::is_whitespace))
            .ok_or("SVG paint servers must be local fragment references.")?;
        let rest = text[end + 1..].trim();
        let fallback = if rest.is_empty() || rest.eq_ignore_ascii_case("none") {
            Fallback::None
        } else if rest.eq_ignore_ascii_case("currentcolor") {
            Fallback::Current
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
        "context-fill" | "context-stroke" => return Err("SVG context paint is not implemented.".into()),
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

/// Check a cascaded value without knowing the element that will use it.
pub(super) fn validity(key: &str, text: &str) -> Validity {
    let initial = Style::default();
    match style_property(&mut Style::default(), &initial, key, text, (1., 1.)) {
        Ok(true) => Validity::Valid,
        Ok(false) => Validity::Invalid,
        Err(_) => Validity::Unsupported,
    }
}
