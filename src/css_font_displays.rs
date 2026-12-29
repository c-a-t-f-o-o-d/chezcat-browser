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

/// The value that a rule gives to a family.
pub(super) struct FamilyDisplay { family: String, display: Display, pub(super) layer: usize }

/// Add the values that a rule gives to its families.
pub(super) fn read(prelude: &str, body: &str, layer: usize, found: &mut Vec<FamilyDisplay>) {
    if !prelude.starts_with('@') || found.len() >= MAX_FAMILIES { return; }
    let prelude = without_comments(prelude);
    let Some((name, families)) = prelude.split_once(|character: char| character.is_ascii_whitespace() || matches!(character, '"' | '\''))
        .map(|(name, _)| (name, prelude[name.len()..].trim())) else { return };
    if !name.eq_ignore_ascii_case("@font-feature-values") { return; }
    let Some(display) = parse_declarations(body).into_iter()
        .filter(|declaration| declaration.name == "font-display" && !declaration.important)
        .filter_map(|declaration| Display::named(declaration.value.trim())).next_back() else { return };
    found.extend(font_families::names(families).into_iter().flatten().map(|family| FamilyDisplay { family, display, layer }));
}

/// Give the faces without a value the one of their family that wins.
pub(super) fn apply<'f>(faces: impl Iterator<Item = &'f mut FontFace>, displays: &[FamilyDisplay]) {
    for face in faces.filter(|face| face.family_display.is_none()) {
        face.family_display = displays.iter().filter(|rule| crate::font::same_name(&rule.family, &face.family))
            .max_by_key(|rule| rule.layer).map(|rule| rule.display);
    }
}

#[cfg(test)]
#[path = "css_font_displays_tests.rs"]
mod tests;
