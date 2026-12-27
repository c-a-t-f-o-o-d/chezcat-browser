//! Atomic single-layer background shorthand for the represented image fields.
//! https://www.w3.org/TR/css-backgrounds-3/#background
use super::*;

#[derive(Clone, Debug)]
pub(super) struct Background {
    color: Option<u32>,
    current_color: bool,
    image: Option<String>,
    repeat: [bool; 2],
    position: [ObjectPosition; 2],
    size: BackgroundSize,
    origin: BackgroundOrigin,
    clip: BackgroundClip,
}

impl Background {
    /// The color is the foreground of the element that uses this value.
    pub(super) fn follows_color(&self) -> bool { self.current_color }
}

// Keep URL strings, escapes and function arguments intact. Only top-level
// whitespace and the size slash separate components. The shared declaration
// byte allowance and existing function nesting allowance bound this scanner.
fn parts(value: &str) -> Option<Vec<&str>> {
    if value.len() > value_limit("background", value) { return None; }
    let mut result = Vec::new();
    let (mut start, mut depth, mut quote, mut escaped) = (None, 0usize, None, false);
    let mut address = 0;
    for (index, ch) in value.char_indices() {
        if index < address { continue; }
        if escaped { escaped = false; continue; }
        if ch == '\\' { escaped = true; start.get_or_insert(index); continue; }
        if let Some(delimiter) = quote {
            if ch == delimiter { quote = None; }
            continue;
        }
        if depth == 0 && (ch.is_ascii_whitespace() || ch == '/') {
            if let Some(begin) = start.take() { result.push(&value[begin..index]); }
            if ch == '/' { result.push(&value[index..index + 1]); }
            continue;
        }
        start.get_or_insert(index);
        match ch {
            '\'' | '"' => quote = Some(ch),
            // Every sign counts as itself in an address without quotes.
            '(' if syntax::address(value, index) => address = syntax::block(value, index).1,
            '(' => { depth += 1; if depth > 8 { return None; } },
            ')' => depth = depth.checked_sub(1)?,
            ',' if depth == 0 => return None,
            '[' | ']' | '{' | '}' => return None,
            _ => {},
        }
    }
    if escaped || quote.is_some() || depth != 0 { return None; }
    if let Some(begin) = start { result.push(&value[begin..]); }
    (!result.is_empty()).then_some(result)
}

fn visual_box(value: &str) -> Option<(BackgroundOrigin, BackgroundClip)> {
    match value {
        "border-box" => Some((BackgroundOrigin::BorderBox, BackgroundClip::BorderBox)),
        "padding-box" => Some((BackgroundOrigin::PaddingBox, BackgroundClip::PaddingBox)),
        "content-box" => Some((BackgroundOrigin::ContentBox, BackgroundClip::ContentBox)),
        _ => None,
    }
}

pub(super) fn parse(value: &str) -> Option<Background> {
    let tokens = parts(value)?;
    let mut result = Background { color: None, current_color: false, image: None,
        repeat: [true; 2], position: [ObjectPosition::START; 2], size: BackgroundSize::Auto,
        origin: BackgroundOrigin::PaddingBox, clip: BackgroundClip::BorderBox };
    let (mut image, mut color, mut repeat, mut position) = (false, false, false, false);
    let mut scroll = false;
    let mut boxes = 0;
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        let lower = token.to_ascii_lowercase();
        if let Some((origin, clip)) = visual_box(&lower) {
            // One box sets both fields; the second replaces only the clip.
            // The two components may be separated by other shorthand fields.
            if boxes >= 2 { return None; }
            if boxes == 0 { result.origin = origin; }
            result.clip = clip;
            boxes += 1;
        } else if lower == "none" || lower.starts_with("url(") {
            if image { return None; }
            result.image = if lower == "none" { None } else { Some(background_image_url(token)?) };
            image = true;
        } else if lower == "scroll" {
            // The default attachment already moves with the element.
            if scroll { return None; }
            scroll = true;
        } else if let Some(value) = image_placement::repeat(&lower) {
            if repeat { return None; }
            // A two-axis repeat style is one contiguous component. Consume
            // both keywords together; a later repeat group remains invalid.
            result.repeat = if matches!(lower.as_str(), "repeat" | "no-repeat")
                && tokens.get(index + 1).is_some_and(|word|
                    word.eq_ignore_ascii_case("repeat") || word.eq_ignore_ascii_case("no-repeat")) {
                index += 1;
                image_placement::repeat(&format!("{} {}", lower, tokens[index].to_ascii_lowercase()))?
            } else { value };
            repeat = true;
        } else if lower == "currentcolor" {
            if color { return None; }
            result.current_color = true;
            color = true;
        } else if let Some(value) = background_color_value(&lower) {
            if color { return None; }
            result.color = value;
            color = true;
        } else {
            if position { return None; }
            let mut found = None;
            for count in (1..=4.min(tokens.len() - index)).rev() {
                let value = tokens[index..index + count].join(" ").to_ascii_lowercase();
                if let Some(value) = image_placement::position(&value, true) {
                    found = Some((count, value)); break;
                }
            }
            let (count, value) = found?;
            result.position = value; position = true; index += count;
            if tokens.get(index) == Some(&"/") {
                index += 1;
                let mut size = None;
                for count in (1..=2.min(tokens.len() - index)).rev() {
                    let value = tokens[index..index + count].join(" ").to_ascii_lowercase();
                    if let Some(value) = image_placement::size(&value) {
                        size = Some((count, value)); break;
                    }
                }
                let (count, value) = size?;
                result.size = value; index += count;
            }
            continue;
        }
        index += 1;
    }
    Some(result)
}

pub(super) fn apply(style: &mut Style, value: Background, stylesheet: Option<usize>) {
    style.background = if value.current_color { Some(style.color) } else { value.color };
    style.background_current_color = value.current_color;
    style.background_image = value.image.map(|url| BackgroundImage { url, stylesheet });
    style.background_repeat = value.repeat;
    style.background_position = value.position;
    style.background_size = value.size;
    style.background_clip = Some(value.clip);
    style.background_origin = Some(value.origin);
}
