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

/// The value that a rule gives to a family.
pub(super) struct FamilyDisplay { family: String, display: Display, pub(super) layer: usize }

/// Add the values that a rule gives to its families.
pub(super) fn read(prelude: &str, body: &str, layer: usize, found: &mut Vec<FamilyDisplay>) {
    if !prelude.starts_with('@') || found.len() >= MAX_FAMILIES { return; }
    let prelude = without_comments(prelude);
    let Some((name, families)) = prelude.split_once(|character: char| character.is_ascii_whitespace() || matches!(character, '"' | '\''))
        .map(|(name, _)| (name, prelude[name.len()..].trim())) else { return };
    if !name.eq_ignore_ascii_case("@font-feature-values") { return; }
    let Some(display) = parse_declarations(&own_declarations(&without_comments(body))).into_iter()
        .filter(|declaration| declaration.name == "font-display" && !declaration.important)
        .filter_map(|declaration| Display::named(declaration.value.trim())).next_back() else { return };
    found.extend(font_families(families).into_iter().flatten().map(|family| FamilyDisplay { family, display, layer }));
}

/// Give the faces without a value the one of their family that wins.
pub(super) fn apply<'f>(faces: impl Iterator<Item = &'f mut FontFace>, displays: &[FamilyDisplay]) {
    for face in faces.filter(|face| face.family_display.is_none()) {
        face.family_display = displays.iter().filter(|rule| rule.family.eq_ignore_ascii_case(&face.family))
            .max_by_key(|rule| rule.layer).map(|rule| rule.display);
    }
}

#[cfg(test)]
#[path = "css_font_displays_tests.rs"]
mod tests;
