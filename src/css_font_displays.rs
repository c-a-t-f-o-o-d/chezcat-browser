//! The usual value of font-display for all faces of a family.
//! https://www.w3.org/TR/css-fonts-4/#font-display-font-feature-values
use super::*;
use crate::fonts::Display;

/// Later rules of a page are not used.
const MAX_FAMILIES: usize = 128;

/// Whether a style sheet can have a rule with this name.
pub(super) fn names_rule(source: &str, rule: &[u8]) -> bool {
    source.match_indices('@').any(|(at, _)| source.as_bytes().get(at..at + rule.len()).is_some_and(|name| name.eq_ignore_ascii_case(rule)))
}

/// The declarations of a rule without the blocks inside of it.
fn own_declarations(body: &str) -> String {
    let (mut out, mut start, mut depth, mut at) = (String::new(), 0, 0usize, 0);
    let bytes = body.as_bytes();
    let mut quote = None;
    while at < bytes.len() {
        match (quote, bytes[at]) {
            (_, b'\\') => at += 1,
            (Some(open), byte) => if byte == open || byte == b'\n' { quote = None; },
            (None, byte @ (b'"' | b'\'')) => quote = Some(byte),
            // A block belongs to the words since the declaration before it.
            (None, b'{') => depth += 1,
            (None, b'}') => {
                depth = depth.saturating_sub(1);
                if depth == 0 { start = at + 1; }
            }
            (None, b';') if depth == 0 => {
                out.push_str(&body[start..=at]);
                start = at + 1;
            }
            _ => {}
        }
        at += 1;
    }
    if depth == 0 { out.push_str(&body[start..]); }
    out
}

/// Add the values that a style sheet gives to its families.
pub(super) fn read(source: &str, limits: StylesheetLimits, environment: Option<MediaEnvironment>, found: &mut Vec<(String, Display)>) {
    if !names_rule(source, b"@font-feature-values") || limits.accept(source, StylesheetUsage::default()).is_err() { return; }
    let _ = media::walk(source, limits.rules, environment, |prelude, body, active| {
        if !active || !prelude.starts_with('@') { return true; }
        let prelude = without_comments(prelude);
        let Some((name, families)) = prelude.split_once(|character: char| character.is_ascii_whitespace() || matches!(character, '"' | '\''))
            .map(|(name, _)| (name, prelude[name.len()..].trim())) else { return true };
        if !name.eq_ignore_ascii_case("@font-feature-values") { return true; }
        let display = parse_declarations(&own_declarations(&without_comments(body))).into_iter()
            .filter(|declaration| declaration.name == "font-display" && !declaration.important)
            .filter_map(|declaration| Display::named(declaration.value.trim())).next_back();
        for (family, display) in font_families(families).into_iter().flatten().zip(std::iter::repeat(display)) {
            if let Some(display) = display { found.push((family, display)); }
        }
        found.len() < MAX_FAMILIES
    });
}

/// Give the faces without a value the last one of their family.
pub(super) fn apply(faces: &mut [(usize, FontFace)], displays: &[(String, Display)]) {
    for (_, face) in faces.iter_mut().filter(|(_, face)| face.family_display.is_none()) {
        face.family_display = displays.iter().rfind(|(family, _)| family.eq_ignore_ascii_case(&face.family)).map(|found| found.1);
    }
}

#[cfg(test)]
#[path = "css_font_displays_tests.rs"]
mod tests;
