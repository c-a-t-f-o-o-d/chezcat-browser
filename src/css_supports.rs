//! What the browser supports: the conditions of `@supports`, of imports and of
//! `CSS.supports()`. A declaration counts when the page follows it, and a
//! selector or a font when the browser knows every part of it.
//! https://www.w3.org/TR/css-conditional-3/#at-supports
//! https://www.w3.org/TR/css-conditional-4/#at-supports-ext
use super::{selector_names::Namespaces, syntax, CssBudget};

/// The properties that a declaration can set, in the order of their bytes.
pub(crate) const PROPERTIES: &[&str] = &[
    "align-content",
    "align-items",
    "align-self",
    "alignment-baseline",
    "all",
    "animation-timing-function",
    "background",
    "background-clip",
    "background-color",
    "background-image",
    "background-origin",
    "background-position",
    "background-repeat",
    "background-size",
    "baseline-shift",
    "baseline-source",
    "block-size",
    "border",
    "border-block",
    "border-block-color",
    "border-block-end",
    "border-block-end-color",
    "border-block-end-style",
    "border-block-end-width",
    "border-block-start",
    "border-block-start-color",
    "border-block-start-style",
    "border-block-start-width",
    "border-block-style",
    "border-block-width",
    "border-bottom",
    "border-bottom-color",
    "border-bottom-left-radius",
    "border-bottom-right-radius",
    "border-bottom-style",
    "border-bottom-width",
    "border-color",
    "border-end-end-radius",
    "border-end-start-radius",
    "border-inline",
    "border-inline-color",
    "border-inline-end",
    "border-inline-end-color",
    "border-inline-end-style",
    "border-inline-end-width",
    "border-inline-start",
    "border-inline-start-color",
    "border-inline-start-style",
    "border-inline-start-width",
    "border-inline-style",
    "border-inline-width",
    "border-left",
    "border-left-color",
    "border-left-style",
    "border-left-width",
    "border-radius",
    "border-right",
    "border-right-color",
    "border-right-style",
    "border-right-width",
    "border-spacing",
    "border-start-end-radius",
    "border-start-start-radius",
    "border-style",
    "border-top",
    "border-top-color",
    "border-top-left-radius",
    "border-top-right-radius",
    "border-top-style",
    "border-top-width",
    "border-width",
    "bottom",
    "box-sizing",
    "caption-side",
    "clear",
    "color",
    "column-gap",
    "contain",
    "content",
    "content-visibility",
    "counter-increment",
    "counter-reset",
    "counter-set",
    "direction",
    "display",
    "dominant-baseline",
    "fill",
    "flex",
    "flex-basis",
    "flex-direction",
    "flex-flow",
    "flex-grow",
    "flex-shrink",
    "flex-wrap",
    "float",
    "font",
    "font-family",
    "font-feature-settings",
    "font-kerning",
    "font-language-override",
    "font-size",
    "font-stretch",
    "font-style",
    "font-synthesis",
    "font-synthesis-position",
    "font-synthesis-small-caps",
    "font-synthesis-style",
    "font-synthesis-weight",
    "font-variant",
    "font-variant-alternates",
    "font-variant-caps",
    "font-variant-east-asian",
    "font-variant-ligatures",
    "font-variant-numeric",
    "font-variant-position",
    "font-variation-settings",
    "font-weight",
    "font-width",
    "gap",
    "grid-column",
    "grid-column-end",
    "grid-column-start",
    "grid-template-columns",
    "hanging-punctuation",
    "height",
    "hyphens",
    "image-rendering",
    "initial-letter",
    "initial-letter-align",
    "initial-letter-wrap",
    "inline-size",
    "inset",
    "inset-block",
    "inset-block-end",
    "inset-block-start",
    "inset-inline",
    "inset-inline-end",
    "inset-inline-start",
    "justify-content",
    "justify-items",
    "justify-self",
    "left",
    "letter-spacing",
    "line-break",
    "line-height",
    "list-style",
    "list-style-image",
    "list-style-position",
    "list-style-type",
    "margin",
    "margin-block",
    "margin-block-end",
    "margin-block-start",
    "margin-bottom",
    "margin-inline",
    "margin-inline-end",
    "margin-inline-start",
    "margin-left",
    "margin-right",
    "margin-top",
    "marker-side",
    "math-depth",
    "math-shift",
    "math-style",
    "max-block-size",
    "max-height",
    "max-inline-size",
    "max-width",
    "min-block-size",
    "min-height",
    "min-inline-size",
    "min-width",
    "object-fit",
    "object-position",
    "opacity",
    "order",
    "overflow",
    "overflow-wrap",
    "overflow-x",
    "overflow-y",
    "padding",
    "padding-block",
    "padding-block-end",
    "padding-block-start",
    "padding-bottom",
    "padding-inline",
    "padding-inline-end",
    "padding-inline-start",
    "padding-left",
    "padding-right",
    "padding-top",
    "place-content",
    "place-items",
    "place-self",
    "pointer-events",
    "position",
    "quotes",
    "right",
    "row-gap",
    "ruby-align",
    "ruby-merge",
    "ruby-overhang",
    "ruby-position",
    "scroll-margin",
    "scroll-margin-block",
    "scroll-margin-block-end",
    "scroll-margin-block-start",
    "scroll-margin-bottom",
    "scroll-margin-inline",
    "scroll-margin-inline-end",
    "scroll-margin-inline-start",
    "scroll-margin-left",
    "scroll-margin-right",
    "scroll-margin-top",
    "scroll-padding",
    "scroll-padding-block",
    "scroll-padding-block-end",
    "scroll-padding-block-start",
    "scroll-padding-bottom",
    "scroll-padding-inline",
    "scroll-padding-inline-end",
    "scroll-padding-inline-start",
    "scroll-padding-left",
    "scroll-padding-right",
    "scroll-padding-top",
    "stroke",
    "tab-size",
    "text-align",
    "text-align-all",
    "text-align-last",
    "text-combine-upright",
    "text-decoration",
    "text-decoration-color",
    "text-decoration-line",
    "text-decoration-skip-ink",
    "text-decoration-style",
    "text-decoration-thickness",
    "text-emphasis",
    "text-emphasis-color",
    "text-emphasis-position",
    "text-emphasis-style",
    "text-indent",
    "text-justify",
    "text-orientation",
    "text-overflow",
    "text-shadow",
    "text-transform",
    "text-underline-offset",
    "text-underline-position",
    "text-wrap-mode",
    "top",
    "touch-action",
    "transform",
    "translate",
    "unicode-bidi",
    "vertical-align",
    "visibility",
    "white-space",
    "white-space-collapse",
    "white-space-trim",
    "width",
    "word-break",
    "word-spacing",
    "word-wrap",
    "writing-mode",
    "z-index",
];

/// The properties that only the shapes and texts of drawings have. Others
/// that drawings follow and the boxes of a page do not, such as `clip-path`,
/// `filter` and `mask`, are not here, since a page would leave out its
/// replacement for them.
const DRAWING: &[&str] = &[
    "clip-rule", "color-interpolation", "color-interpolation-filters", "cx", "cy", "d", "fill-opacity", "fill-rule", "flood-color",
    "flood-opacity", "lighting-color", "marker", "marker-end", "marker-mid", "marker-start", "paint-order", "r", "rx", "ry", "stop-color", "stop-opacity",
    "stroke-dasharray", "stroke-dashoffset", "stroke-linecap", "stroke-linejoin", "stroke-miterlimit", "stroke-opacity", "stroke-width", "text-anchor",
    "vector-effect", "x", "y",
];

/// The properties that the style object of a script has: both lists, in the
/// order of their bytes.
pub(crate) const STYLED: &[&str] = &joined::<{ PROPERTIES.len() + DRAWING.len() }>();

const fn joined<const ALL: usize>() -> [&'static str; ALL] {
    let (mut all, mut page, mut drawing) = ([""; ALL], 0, 0);
    while page + drawing < ALL {
        let next = drawing == DRAWING.len() || page < PROPERTIES.len() && before(PROPERTIES[page].as_bytes(), DRAWING[drawing].as_bytes());
        all[page + drawing] = if next { PROPERTIES[page] } else { DRAWING[drawing] };
        if next { page += 1; } else { drawing += 1; }
    }
    all
}

const fn before(one: &[u8], other: &[u8]) -> bool {
    let mut at = 0;
    while at < one.len() && at < other.len() {
        if one[at] != other[at] { return one[at] < other[at]; }
        at += 1;
    }
    one.len() < other.len()
}

/// Whether only drawings have this property.
pub(crate) fn of_drawings(name: &str) -> bool { DRAWING.binary_search(&name).is_ok() }

#[path = "css_shorthand_parts.rs"]
pub(crate) mod parts;

/// A condition, or the part of one between two brackets.
struct Level { not: bool, value: bool, /** Whether `and` joins the terms, or `or`. */ all: Option<bool>, /** Whether a term has to come next. */ waits: bool, broken: bool }

impl Level {
    fn new() -> Self { Self { not: false, value: false, all: None, waits: true, broken: false } }
    fn take(&mut self, term: bool) {
        self.value = match self.all {
            Some(true) => self.value && term,
            Some(false) => self.value || term,
            None => term != self.not,
        };
        self.waits = false;
    }
    /// What does not follow the grammar is free for later standards. It does
    /// not hold, and what is around it still counts.
    fn holds(&self) -> bool { self.value && !self.waits && !self.broken }
}

/// What a condition asks for.
#[derive(Clone, Copy)]
pub(crate) enum Feature<'a> {
    /// A name and a value.
    Declaration(&'a str, &'a str),
    /// A function and what is between its brackets.
    Function(&'a str, &'a str),
}

impl Feature<'_> {
    pub(crate) fn bytes(self) -> usize {
        let (Self::Declaration(name, value) | Self::Function(name, value)) = self;
        name.len().saturating_add(value.len())
    }
    /// Scripts have no namespaces.
    pub(crate) fn supported(self) -> bool { self.supported_in(&Namespaces::default()) }
    fn supported_in(self, names: &Namespaces) -> bool {
        match self { Self::Declaration(name, value) => declaration(name, value), Self::Function(name, content) => function(name, content, names) }
    }
}

/// The place behind white space and comments.
fn gap(text: &str, mut at: usize) -> usize {
    while let Some(&byte) = text.as_bytes().get(at) {
        match syntax::comment_end(text.as_bytes(), at) {
            Some(end) => at = end,
            None if syntax::space(byte) => at += 1,
            None => break,
        }
    }
    at
}

fn has(text: &str, sign: u8) -> bool { syntax::find(text, 0, |byte| byte == sign) < text.len() }

/// Whether the condition of a rule holds. One that does not follow the grammar
/// takes its rule with it, which is the same.
pub(crate) fn rule(condition: &str) -> bool { rule_in(condition, &Namespaces::default()) }
/// The same in a sheet with these namespaces.
pub(super) fn rule_in(condition: &str, names: &Namespaces) -> bool { holds(condition, &mut |feature| Ok(feature.supported_in(names))).unwrap_or(false) }

/// A condition, or one declaration without brackets, as imports have it.
pub(crate) fn either(text: &str) -> bool { rule(text) || rule(&format!("({text})")) }

/// Nesting costs no stack, so that it needs no limit.
pub(crate) fn holds(text: &str, ask: &mut dyn FnMut(Feature<'_>) -> Result<bool, String>) -> Result<bool, String> {
    if !syntax::whole(text) { return Ok(false); }
    let (bytes, mut at) = (text.as_bytes(), 0);
    let mut levels = vec![Level::new()];
    loop {
        at = gap(text, at);
        let inside = levels.len() > 1;
        let level = levels.last_mut().expect("the last level returns");
        if level.broken { at = syntax::find(text, at, |byte| byte == b')'); }
        if at >= bytes.len() || inside && bytes[at] == b')' {
            let value = level.holds();
            levels.pop();
            let Some(outer) = levels.last_mut() else { return Ok(value) };
            outer.take(value);
            at += 1;
            continue;
        }
        let word = syntax::name_at(text, at);
        let call = word.as_ref().is_some_and(|(_, end)| bytes.get(*end) == Some(&b'('));
        if !level.waits {
            let all = match &word {
                Some((word, _)) if !call && word.eq_ignore_ascii_case("and") => true,
                Some((word, _)) if !call && word.eq_ignore_ascii_case("or") => false,
                _ => { level.broken = true; continue; }
            };
            // Both words in one condition need brackets.
            if level.not || level.all.is_some_and(|other| other != all) { level.broken = true; continue; }
            (level.all, level.waits) = (Some(all), true);
            at = word.expect("one of the two words").1;
            continue;
        }
        match word {
            Some((name, open)) if call && !syntax::address(text, open) => {
                let (end, behind) = syntax::block(text, open);
                let value = ask(Feature::Function(&name, &text[open + 1..end]))?;
                level.take(value);
                at = behind;
            }
            Some((word, end)) if !call && word.eq_ignore_ascii_case("not") && !level.not && level.all.is_none() => { level.not = true; at = end; }
            None if bytes[at] == b'(' => {
                let first = gap(text, at + 1);
                let nested = match syntax::name_at(text, first) {
                    Some((_, end)) if bytes.get(end) == Some(&b'(') => true,
                    Some((word, end)) => word.eq_ignore_ascii_case("not") && bytes.get(gap(text, end)) != Some(&b':'),
                    None => bytes.get(first) == Some(&b'('),
                };
                if nested { levels.push(Level::new()); at += 1; continue; }
                let (end, behind) = syntax::block(text, at);
                let value = match syntax::declaration_parts(&text[at + 1..end]) {
                    Some((name, value)) => ask(Feature::Declaration(&syntax::name(name), syntax::priority(value).0))?,
                    None => false,
                };
                level.take(value);
                at = behind;
            }
            _ => level.broken = true,
        }
    }
}

/// Whether the page follows a declaration.
pub(crate) fn declaration(name: &str, value: &str) -> bool {
    if !syntax::whole(value) || has(value, b';') || has(value, b'!') { return false; }
    if super::custom_property_name(name) { return super::inline_custom_value(value); }
    // A number of siblings is valid where any other whole number is.
    if super::tree_counting::contains(value) && !syntax::replaced(value) { return super::tree_counting::valid(name, value); }
    let name = name.to_ascii_lowercase();
    let name = name.as_str();
    if DRAWING.binary_search(&name).is_ok() {
        if syntax::substituted(value) { return super::inline_custom_value(value); }
        let text = super::without_comments(value);
        let text = syntax::plain(syntax::trim(&text));
        return ["inherit", "initial", "unset", "revert", "revert-layer"].iter().any(|word| text.eq_ignore_ascii_case(word)) || crate::image::svg_follows(name, &text);
    }
    // A style keeps this one as text, and nothing on the page follows it.
    if PROPERTIES.binary_search(&name).is_err() || name == "animation-timing-function" { return false; }
    // What a value with a use of a custom property or of an environment
    // variable means is only known when it is used, so every property takes it.
    // https://www.w3.org/TR/css-variables-1/#using-variables
    if syntax::substituted(value) { return super::inline_custom_value(value); }
    let text = super::without_comments(value);
    // Words have the same meaning with and without escapes.
    let text = syntax::plain(syntax::trim(&text));
    let text = &*text;
    if text.is_empty() || matches!(name, "text-decoration" | "text-decoration-line") && !lines(text) { return false; }
    let wide = ["inherit", "initial", "unset", "revert", "revert-layer"].iter().any(|word| text.eq_ignore_ascii_case(word));
    // The reader of declarations takes this shorthand with every value.
    if name == "list-style" { return wide || super::list_style::shorthand(text).is_some(); }
    // Who asks pays for the length of the text.
    let (mut work, mut copies) = (usize::MAX, usize::MAX);
    let mut meter = CssBudget::new(&mut work, &mut copies);
    // The longhands are there only when the whole value of a shorthand is valid.
    let read = super::inline_text_declarations(&format!("{name}:{text}"), PROPERTIES, &mut meter);
    if !read.is_ok_and(|read| !read.is_empty()) { return false; }
    if wide { return true; }
    match name {
        // An opaque color needs no closer look.
        "color" | "background-color" | "background" => opaque(text) || replaces(name, text),
        "background-image" => text.eq_ignore_ascii_case("none") || super::background_image_url(text).is_some(),
        "transform" => super::normalize_transform(text).is_ok(),
        "translate" => super::normalize_individual_translate(text).is_ok(),
        "opacity" => super::specified_opacity(text).is_some_and(|value| !matches!(value, super::SpecifiedOpacity::Unsupported)),
        "fill" | "stroke" => paint(text),
        "z-index" => super::z_index::specified(text).is_some(),
        "order" => super::order::specified(text).is_some(),
        "grid-template-columns" => super::grid_tracks::specified(text, &mut meter).is_ok_and(|value| value.is_some()),
        "visibility" | "pointer-events" | "float" | "clear" => super::specified_interaction_value(name, text).is_some(),
        _ => true,
    }
}

fn opaque(value: &str) -> bool { matches!(super::parse_solid_color(value), Some(super::ParsedColor::Solid(color)) if color >> 24 == 0xff) }

/// Whether a color or a background replaces an earlier one. The reader of whole
/// styles also names the parts of values that the page does not show, such as
/// layers, gradients and translucent colors.
fn replaces(name: &str, value: &str) -> bool {
    let value = value.replace('&', "&amp;").replace('"', "&quot;");
    ["#010203", "#040506"].iter().zip([0x010203, 0x040506]).any(|(earlier, kept)| {
        let doc = crate::html::parse(&format!("<body><p style=\"{name}:{earlier};{name}:{value}\">"));
        let styles = super::compute(&doc, &std::collections::HashMap::new());
        styles.last().is_some_and(|style| if name == "color" { style.color != kept } else { style.background != Some(kept) })
    })
}

/// Whether the text gets the lines of a value. It does not blink.
fn lines(value: &str) -> bool {
    !value.split(|sign: char| sign.is_ascii_whitespace()).any(|item|
        item.eq_ignore_ascii_case("blink"))
}

/// A color, a word, or an element of the page with what to use without it.
/// Paints of other files are not loaded, so no property takes them.
/// https://www.w3.org/TR/SVG2/painting.html#SpecifyingPaint
pub(crate) fn paint(value: &str) -> bool {
    if value.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("url(")) {
        return syntax::whole(value) && !value.contains(['{', '}', '\\'])
            && crate::svg_reference::leading_url(value).is_some_and(|(id, rest)| !id.is_empty()
            && (rest.is_empty() || rest.eq_ignore_ascii_case("none") || super::parse_solid_color(rest).is_some()));
    }
    ["none", "context-fill", "context-stroke"].iter().any(|word| value.eq_ignore_ascii_case(word))
        || super::parse_solid_color(value).is_some()
}

fn function(name: &str, content: &str, names: &Namespaces) -> bool {
    let known = |list: &[&str]| syntax::only_name(content).is_some_and(|word| list.iter().any(|name| word.eq_ignore_ascii_case(name)));
    match name.to_ascii_lowercase().as_str() {
        "selector" => selector(content, names),
        "font-format" => known(&["collection", "opentype", "truetype", "woff", "woff2"]),
        "font-tech" => syntax::only_name(content).is_some_and(|word| crate::font::known_technology(&word) == Some(true)),
        _ => false,
    }
}

/// Whether the browser knows every part of one selector. A list in `:is()` or
/// `:where()` leaves out what it does not know, so it is read as the list of
/// `:not()`, which takes the same members and leaves out none.
fn selector(source: &str, names: &Namespaces) -> bool {
    if has(source, b',') { return false; }
    let bytes = source.as_bytes();
    let (mut strict, mut at) = (String::with_capacity(source.len() + 8), 0);
    while at < bytes.len() {
        let start = at;
        let end = if let Some(end) = syntax::comment_end(bytes, at) { end }
            else if let Some((_, end)) = if matches!(bytes[at], b'"' | b'\'') { syntax::string_at(source, at) } else { syntax::name_at(source, at) } { end }
            else { at + source[at..].chars().next().map_or(1, char::len_utf8) };
        at = end;
        if bytes[start] == b':' {
            let element = bytes.get(at) == Some(&b':');
            if let Some((name, end)) = syntax::name_at(source, at + usize::from(element)) {
                let is = |names: &[&str]| names.iter().any(|known| name.eq_ignore_ascii_case(known));
                if !element && bytes.get(end) == Some(&b'(') && is(&["is", "where"]) { strict.push_str(":not"); at = end; continue; }
                // A pseudo-element is the end of a selector, where a query for
                // elements has no use for it.
                let end = if is(&["before", "after"]) { super::pseudo_elements::marker_at(source, end).unwrap_or(end) } else if is(&["first-letter"]) { super::pseudo_elements::part_at(source, end).map_or(end, |part| part.1) } else { end };
                if is(&["before", "after", "first-letter", "first-line", "marker"]) && gap(source, end) == bytes.len() { strict.push_str(":hover"); at = bytes.len(); continue; }
            }
        }
        strict.push_str(&source[start..end]);
    }
    super::valid_selector_in(&strict, names)
}

#[cfg(test)]
#[path = "css_supports_tests.rs"]
mod tests;
