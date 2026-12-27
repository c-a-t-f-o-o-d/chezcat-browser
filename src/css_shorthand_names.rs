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
pub(super) fn items(value: &str) -> Option<Vec<&str>> {
    if value.len() > value_limit("background", value) { return None; }
    let mut result = Vec::new();
    let (mut start, mut depth, mut quote) = (None, 0usize, None);
    let mut address = 0;
    for (index, ch) in value.char_indices() {
        if index < address { continue; }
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
            '(' if syntax::address(value, index) => address = syntax::block(value, index).1,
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
pub(super) fn function(item: &str) -> Option<&str> {
    item.strip_suffix(')')?.split_once('(').map(|(name, _)| name)
}

fn color(item: &str) -> bool {
    parse_solid_color(item).is_some()
}

/// A background by its form, with several layers and with images that are not
/// painted here. Only the last layer can have a color.
fn background(source: &str) -> bool {
    let value = source.to_ascii_lowercase();
    let Some(items) = items(&value) else { return false; };
    let mut layers = items.split(|item| *item == ",").peekable();
    while let Some(layer) = layers.next() {
        let last = layers.peek().is_none();
        if background_layer(layer, last).is_none() { return false; }
    }
    true
}

/// Each part of a layer stands once, in any order. The words of a part stand
/// together, and a size only behind a position.
/// https://www.w3.org/TR/css-backgrounds-3/#background
fn background_layer(layer: &[&str], last: bool) -> Option<()> {
    let measure = |item: &str| item != "auto" && box_spacing::length(item, true).is_some()
        || function(item).is_some_and(|name| name == "env" || math::is_function(name) && (item.contains("env(") || math::is_length(item)));
    // Lengths of every kind have the same places.
    let form = |items: &[&str]| items.iter().map(|item| if measure(item) { "1px" } else { *item }).collect::<Vec<_>>().join(" ");
    let run = |at: usize, most: usize, fits: &dyn Fn(&str) -> bool| layer[at..].iter().take(most).take_while(|item| fits(item)).count();
    let (mut paint, mut image, mut repeat, mut attachment, mut position, mut boxes) = (false, false, false, false, false, 0);
    let mut at = 0;
    while let Some(&item) = layer.get(at) {
        at += 1;
        let seen = if color(item) {
            if !last { return None; }
            &mut paint
        } else if item == "none" || function(item).is_some_and(|name| name.ends_with("-gradient")
            || matches!(name, "url" | "src" | "image" | "image-set" | "-webkit-image-set" | "cross-fade" | "element")) {
            &mut image
        } else if matches!(item, "scroll" | "fixed" | "local") {
            &mut attachment
        } else if matches!(item, "border-box" | "padding-box" | "content-box" | "text") {
            boxes += 1;
            if boxes > 2 { return None; }
            continue;
        } else if matches!(item, "repeat-x" | "repeat-y") {
            &mut repeat
        } else if matches!(item, "repeat" | "no-repeat" | "space" | "round") {
            at += run(at, 1, &|item| matches!(item, "repeat" | "no-repeat" | "space" | "round"));
            &mut repeat
        } else {
            let start = at - 1;
            at = start + run(start, 5, &|item| matches!(item, "left" | "center" | "right" | "top" | "bottom") || measure(item));
            image_placement::position(&form(&layer[start..at]), true)?;
            if layer.get(at) == Some(&"/") {
                let start = at + 1;
                at = start + run(start, 3, &|item| matches!(item, "auto" | "cover" | "contain") || measure(item));
                image_placement::size(&form(&layer[start..at]))?;
            }
            &mut position
        };
        if std::mem::replace(seen, true) { return None; }
    }
    (at > 0).then_some(())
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
