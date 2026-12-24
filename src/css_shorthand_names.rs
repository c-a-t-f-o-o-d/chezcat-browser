//! The longhands of `background`, `font` and `text-decoration`.
//!
//! A declaration block names every longhand that a shorthand sets or resets,
//! also those that nothing here lays out or paints.
use super::*;

/// CSS Backgrounds 3, section 2.10, in the order of the grammar.
pub(super) const BACKGROUND: &[&str] = &["background-image", "background-position", "background-size", "background-repeat",
    "background-attachment", "background-origin", "background-clip", "background-color"];

/// CSS Fonts 4, section 2.7: first the longhands the shorthand can set, then
/// those it only resets.
pub(super) const FONT: &[&str] = &["font-style", "font-variant-ligatures", "font-variant-caps", "font-variant-alternates",
    "font-variant-numeric", "font-variant-east-asian", "font-variant-position", "font-variant-emoji", "font-weight", "font-width",
    "font-size", "line-height", "font-family", "font-size-adjust", "font-kerning", "font-feature-settings",
    "font-language-override", "font-optical-sizing", "font-variation-settings"];

/// CSS Text Decoration 4, section 2.6.
pub(super) const DECORATION: &[&str] = &["text-decoration-line", "text-decoration-thickness", "text-decoration-style", "text-decoration-color"];

pub(super) fn components(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "background" => Some(BACKGROUND),
        "font" => Some(FONT),
        "text-decoration" => Some(DECORATION),
        _ => None,
    }
}

/// Whether a declaration of one of the three shorthands is valid. CSS-wide
/// keywords and well-formed variables are valid whatever they lead to.
pub(super) fn valid(name: &str, source: &str) -> bool {
    let value = source.trim().to_ascii_lowercase();
    if matches!(value.as_str(), "inherit" | "initial" | "unset" | "revert" | "revert-layer") { return true; }
    if custom_properties::has_var(source) { return custom_properties::valid_syntax(source); }
    match name {
        "background" => background(source),
        "font" => font_shorthand(source.trim(), 400).is_some(),
        _ => line(name, &value).is_some(),
    }
}

/// Split at white space, and at `/` and `,`, which are items of their own.
/// Text in brackets or quotes stays whole.
fn items(value: &str) -> Option<Vec<&str>> {
    if value.len() > MAX_GROUPED_BOX_BYTES { return None; }
    let mut result = Vec::new();
    let (mut start, mut depth, mut quote) = (None, 0usize, None);
    for (index, ch) in value.char_indices() {
        if let Some(delimiter) = quote {
            if ch == delimiter { quote = None; }
            continue;
        }
        if depth == 0 && (ch.is_ascii_whitespace() || matches!(ch, '/' | ',')) {
            if let Some(begin) = start.take() { result.push(&value[begin..index]); }
            if !ch.is_ascii_whitespace() { result.push(&value[index..index + 1]); }
            continue;
        }
        start.get_or_insert(index);
        match ch {
            '\'' | '"' => quote = Some(ch),
            '(' => { depth += 1; if depth > 8 { return None; } }
            ')' => depth = depth.checked_sub(1)?,
            '[' | ']' | '{' | '}' | '\\' => return None,
            _ => {}
        }
    }
    if quote.is_some() || depth != 0 { return None; }
    if let Some(begin) = start { result.push(&value[begin..]); }
    (!result.is_empty()).then_some(result)
}

/// The name of a whole function such as `rgb(1 2 3)`.
fn function(item: &str) -> Option<&str> {
    item.strip_suffix(')')?.split_once('(').map(|(name, _)| name)
}

/// A color by its form. Some of these cannot be painted here.
fn color(item: &str) -> bool {
    match function(item) {
        Some(name) => matches!(name, "rgb" | "rgba" | "hsl" | "hsla" | "hwb" | "lab" | "lch" | "oklab" | "oklch" | "color" | "color-mix" | "light-dark"),
        None => parse_solid_color(item).is_some() || matches!(item, "canvas" | "canvastext" | "linktext" | "visitedtext" | "activetext"
            | "buttonface" | "buttontext" | "buttonborder" | "field" | "fieldtext" | "highlight" | "highlighttext" | "selecteditem"
            | "selecteditemtext" | "mark" | "marktext" | "graytext" | "accentcolor" | "accentcolortext"),
    }
}

/// A background by its form, with several layers and with images that are not
/// painted here. Only the last layer can have a color.
fn background(source: &str) -> bool {
    let value = source.to_ascii_lowercase();
    let Some(items) = items(&value) else { return false; };
    let mut layers = items.split(|item| *item == ",").peekable();
    while let Some(layer) = layers.next() {
        let last = layers.peek().is_none();
        if layer.is_empty() || layer.first() == Some(&"/") || layer.last() == Some(&"/") { return false; }
        let (mut colors, mut images) = (0, 0);
        for item in layer {
            if color(item) { colors += 1; continue; }
            let image = *item == "none" || function(item).is_some_and(|name| name.ends_with("-gradient")
                || matches!(name, "url" | "src" | "image" | "image-set" | "-webkit-image-set" | "cross-fade" | "element"));
            if image { images += 1; continue; }
            let word = matches!(*item, "/" | "left" | "center" | "right" | "top" | "bottom" | "auto" | "cover" | "contain"
                | "repeat" | "repeat-x" | "repeat-y" | "no-repeat" | "space" | "round" | "scroll" | "fixed" | "local"
                | "border-box" | "padding-box" | "content-box" | "text");
            if !word && box_spacing::length(item, true).is_none()
                && !function(item).is_some_and(|name| matches!(name, "calc" | "min" | "max" | "clamp" | "env")) { return false; }
        }
        if images > 1 || colors > usize::from(last) { return false; }
    }
    true
}

/// Whether a valid `text-decoration` or `text-decoration-line` in lower case
/// underlines. Like every part, the line is reset when the shorthand omits it.
pub(super) fn line(name: &str, value: &str) -> Option<bool> {
    let items = items(value)?;
    let (mut lines, mut thickness, mut style, mut paint) = (Vec::new(), false, false, false);
    let mut closed = false;
    for item in items {
        if matches!(item, "none" | "underline" | "overline" | "line-through" | "blink" | "spelling-error" | "grammar-error") {
            // The words of one part stand together, each once. Three of them
            // stand alone.
            let alone = |word: &str| matches!(word, "none" | "spelling-error" | "grammar-error");
            if closed || lines.contains(&item) || !lines.is_empty() && (alone(item) || alone(lines[0])) { return None; }
            lines.push(item);
            continue;
        }
        closed = !lines.is_empty();
        let seen = if name == "text-decoration-line" { return None; }
            else if matches!(item, "solid" | "double" | "dotted" | "dashed" | "wavy") { &mut style }
            else if color(item) { &mut paint }
            else if item == "from-font" || box_spacing::length(item, true).is_some() { &mut thickness }
            else { return None; };
        if std::mem::replace(seen, true) { return None; }
    }
    Some(lines.contains(&"underline"))
}

#[cfg(test)]
#[path = "css_shorthand_names_tests.rs"]
mod tests;
