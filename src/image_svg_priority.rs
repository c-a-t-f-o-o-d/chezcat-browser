//! Which properties of an element an important declaration sets. Such a value
//! stays above animated values, as in the order of
//! https://www.w3.org/TR/css-cascade-5/#cascade-sort
use super::stylesheet::SvgDeclaration;
use super::*;

/// One bit for each property that this renderer knows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Pinned(u128);

const PAINTS: [&str; 4] = ["color", "fill", "stroke", "font-size"];
const GEOMETRY: usize = 9;

fn bit(key: &str) -> Option<u128> {
    let paint = || PAINTS.iter().position(|name| *name == key);
    let geometry = || geometry::property(key).map(|at| at + PAINTS.len());
    let place = paint().or_else(geometry).or_else(|| presentation::index(key).map(|at| at + PAINTS.len() + GEOMETRY))?;
    1u128.checked_shl(place as u32)
}

/// Whether a value has an effect on its property. One with a custom property
/// always does, even if only by taking the inherited or initial value.
fn valid(key: &str, value: &str) -> bool {
    let value = value.trim();
    let lower = value.to_ascii_lowercase();
    if crate::css::syntax::substituted(value) || matches!(lower.as_str(), "inherit" | "initial" | "unset" | "revert" | "currentcolor") { return !value.is_empty(); }
    match key {
        "color" => presentation::color(value).is_some(),
        "fill" | "stroke" => presentation::paint(value).is_some(),
        "font-size" => matches!(geometry::computed_font_size(value, &Style::default(), true), Ok(Some(_))),
        _ if geometry::property(key).is_some() => ComputedValues::valid("", key, value, false).unwrap_or(true),
        _ => matches!(presentation::validity(key, value), presentation::Validity::Valid),
    }
}

impl Pinned {
    /// Add an important declaration.
    pub(super) fn add(&mut self, key: &str, value: &str) {
        let parts: &[&str] = match key {
            "font" => &["font", "font-size", "font-family", "font-weight", "font-style", "font-width", "font-stretch", "font-feature-settings", "font-variation-settings", "font-language-override",
                "font-variant", "font-variant-ligatures", "font-variant-caps", "font-variant-alternates", "font-variant-numeric", "font-variant-east-asian", "font-variant-position", "font-kerning"],
            "font-variant" => &["font-variant", "font-variant-ligatures", "font-variant-caps", "font-variant-alternates", "font-variant-numeric", "font-variant-east-asian", "font-variant-position"],
            // Two names of one property.
            "font-width" | "font-stretch" => &["font-width", "font-stretch"],
            "font-synthesis" => &["font-synthesis", "font-synthesis-weight", "font-synthesis-style"],
            "marker" => &["marker", "marker-start", "marker-mid", "marker-end"],
            "mask" => &["mask", "mask-image", "mask-mode", "mask-composite"],
            _ => &[key],
        };
        if bit(key).is_none() || !valid(key, value) { return; }
        for part in parts { self.0 |= bit(part).unwrap_or(0); }
    }

    pub(super) fn has(self, key: &str) -> bool { bit(key).is_some_and(|bit| self.0 & bit != 0) }
}

impl ComputedValues {
    /// Note a declaration of the page that no animation changes.
    pub(crate) fn pin(&mut self, key: &str, value: &str) { self.pinned.add(key, value); }

    pub(super) fn is_pinned(&self, key: &str) -> bool { self.pinned.has(key) }
}

/// The value that the declarations of an element give a property, and whether
/// it is important. Later declarations have more weight.
pub(super) fn winner<'a>(declared: impl Iterator<Item = &'a SvgDeclaration>, key: &str) -> (Option<&'a str>, bool) {
    let mut found: (Option<&str>, bool) = (None, false);
    let mut pinned = Pinned::default();
    for d in declared {
        if d.important { pinned.add(&d.key, &d.value); }
        if d.key == key && (d.important || !found.1) && valid(key, &d.value) { found = (Some(&d.value), d.important); }
    }
    (found.0, pinned.has(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_covers_every_property_and_ignores_invalid_values() {
        let mut names: Vec<&str> = PAINTS.to_vec();
        names.extend(["x", "y", "cx", "cy", "r", "rx", "ry", "width", "height"]);
        names.extend((0..).map_while(|at| (at < presentation::count()).then(|| presentation::name(at))));
        let mut seen = 0u128;
        for name in names {
            let bit = bit(name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(seen & bit, 0, "{name}");
            seen |= bit;
        }
        let mut pinned = Pinned::default();
        for (key, value) in [("fill", "bogus"), ("width", "wide"), ("opacity", "x"), ("unknown", "1"), ("font-size", "?")] { pinned.add(key, value); }
        assert_eq!(pinned, Pinned::default());
        for (key, value) in [("fill", "red"), ("width", "3px"), ("opacity", "var(--a)"), ("marker", "none")] { pinned.add(key, value); }
        assert!(["fill", "width", "opacity", "marker-end"].iter().all(|key| pinned.has(key)));
        assert!(!pinned.has("stroke") && !pinned.has("d"));
    }
}
