//! What a style asks of a font besides its family, size and weight: the width,
//! the angle of slanted text, and which faces may be made from other ones.
use super::*;
use math::{Calculation, Kind, Percentages};
use crate::fonts::{Extent, Slant, SlantSynthesis, Slants, Synthesis, Wanted, USUAL_ANGLE};

/// Inherited values. The slant itself is in `Style::italic`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FontChoice {
    /// Tenths of a percent.
    pub(crate) width: u16,
    /// Tenths of a degree for oblique text, and nothing for an italic one.
    pub(crate) angle: Option<i16>,
    pub(crate) synthesis: Synthesis,
    /// Whether small capitals and raised or lowered letters may be made.
    /// No text needs them yet.
    pub(crate) small_caps: bool,
    pub(crate) position: bool,
}

impl Default for FontChoice {
    fn default() -> Self { Self { width: 1000, angle: None, synthesis: Synthesis::default(), small_caps: true, position: true } }
}

impl Style {
    pub(crate) fn wanted_font(&self) -> Wanted {
        let slant = match self.font_choice.angle {
            _ if !self.italic => Slant::UPRIGHT,
            Some(angle) => Slant::Oblique(angle),
            None => Slant::Italic,
        };
        Wanted { weight: self.font_weight, width: self.font_choice.width, slant, synthesis: self.font_choice.synthesis }
    }

    pub(super) fn set_slant(&mut self, slant: Slant) {
        (self.italic, self.font_choice.angle) = match slant {
            Slant::Italic => (true, None),
            Slant::Oblique(angle) => (angle != 0, (angle != 0).then_some(angle)),
        };
    }
}

/// The parts of a value between spaces that are not inside of a function.
fn words(value: &str) -> Vec<&str> {
    let (mut depth, mut start, mut out) = (0i32, None, Vec::new());
    for (at, character) in value.char_indices() {
        depth += i32::from(character == '(') - i32::from(character == ')');
        if character.is_ascii_whitespace() && depth <= 0 {
            if let Some(start) = start.take() { out.push(&value[start..at]); }
        } else if start.is_none() { start = Some(at); }
    }
    if let Some(start) = start { out.push(&value[start..]); }
    out
}

/// The value of a calculation, which has to be of this kind.
pub(super) fn calculated(value: &str, kind: Kind) -> Option<f64> {
    let found = Calculation::parse(value, Percentages::Separate, &|_| None).filter(|found| found.kind() == kind)?;
    Some(found.value(0.0))
}

pub(super) fn plain(source: &str) -> Option<(f64, &str)> {
    let end = translate::number_end(source)?;
    Some((source[..end].parse::<f64>().ok().filter(|value| value.is_finite())?, &source[end..]))
}

/// A width in tenths of a percent. Wider ones than a font can have are cut.
pub(crate) fn width(value: &str) -> Option<u16> {
    const NAMES: [(&str, u16); 9] = [("normal", 1000), ("ultra-condensed", 500), ("extra-condensed", 625), ("condensed", 750), ("semi-condensed", 875),
        ("semi-expanded", 1125), ("expanded", 1250), ("extra-expanded", 1500), ("ultra-expanded", 2000)];
    if let Some(name) = NAMES.iter().find(|name| name.0.eq_ignore_ascii_case(value)) { return Some(name.1); }
    Some((percentage(value)? * 10.0).round().min(f64::from(u16::MAX)) as u16)
}

/// A percentage that is not negative. Calculations outside of the range have
/// its nearest value.
fn percentage(value: &str) -> Option<f64> {
    let (number, unit) = if value.contains('(') { (calculated(value, Kind::PERCENT)?.max(0.0), "%") } else { plain(value)? };
    (unit == "%" && number >= 0.0).then_some(number)
}

/// Read a descriptor for the measures of a font. Another value leaves them as
/// they are, like an unknown descriptor.
pub(crate) fn measure(measures: &mut crate::fonts::Measures, name: &str, value: &str) -> bool {
    let value = without_comments(value);
    let value = value.trim();
    let Some(number) = percentage(value).filter(|number| number.is_finite()).map(Some).or_else(|| value.eq_ignore_ascii_case("normal").then_some(None)) else { return false };
    match (["ascent-override", "descent-override", "line-gap-override"].iter().position(|known| *known == name), number) {
        (Some(at), number) => measures.lines[at] = number,
        (None, Some(size)) => measures.size = size,
        // Only the lines have a usual value with a name.
        (None, None) => return false,
    }
    true
}

/// An angle in tenths of a degree.
fn angle(value: &str) -> Option<i16> {
    if value.contains('(') { return Some((calculated(value, Kind::ANGLE)?.clamp(-90.0, 90.0) * 10.0).round() as i16); }
    let (number, unit) = plain(value)?;
    let degrees = number * match unit.to_ascii_lowercase().as_str() {
        "deg" => 1.0,
        "grad" => 0.9,
        "rad" => 180.0 / std::f64::consts::PI,
        "turn" => 360.0,
        _ => return None,
    };
    (-90.0..=90.0).contains(&degrees).then(|| (degrees * 10.0).round() as i16)
}

/// The value of font-style, without the words that all properties share.
pub(crate) fn slant(value: &str) -> Option<Slant> {
    let lower = value.to_ascii_lowercase();
    Some(match words(&lower)[..] {
        ["normal"] => Slant::UPRIGHT,
        ["italic"] => Slant::Italic,
        ["oblique"] => Slant::Oblique(USUAL_ANGLE),
        ["oblique", word] => Slant::Oblique(angle(word)?),
        _ => return None,
    })
}

/// The slant at the start of the shorthand's text, and how many bytes the
/// angle after the word "oblique" takes.
pub(crate) fn shorthand_angle(rest: &str) -> Option<(i16, usize)> {
    let start = rest.len() - rest.trim_start().len();
    let word = *words(rest).first()?;
    Some((angle(word)?, start + word.len()))
}

/// The longhands of `font-synthesis`.
pub(crate) const SYNTHESIS_NAMES: [&str; 4] = ["font-synthesis-weight", "font-synthesis-style", "font-synthesis-small-caps", "font-synthesis-position"];
const SYNTHESIS_WORDS: [&str; 4] = ["weight", "style", "small-caps", "position"];

/// Which kinds of faces a value of font-synthesis allows, in the order of its
/// longhands.
pub(crate) fn synthesis_words(value: &str) -> Option<[bool; 4]> {
    let mut seen = [false; 4];
    if value == "none" { return Some(seen); }
    for word in value.split_ascii_whitespace() {
        let at = SYNTHESIS_WORDS.iter().position(|name| *name == word)?;
        if std::mem::replace(&mut seen[at], true) { return None; }
    }
    seen.contains(&true).then_some(seen)
}

/// The shortest value with these words.
pub(crate) fn synthesis_text(words: [bool; 4]) -> String {
    let words: Vec<&str> = SYNTHESIS_WORDS.iter().zip(words).filter(|(_, set)| *set).map(|(word, _)| *word).collect();
    if words.is_empty() { "none".into() } else { words.join(" ") }
}

pub(crate) fn synthesis(value: &str) -> Option<Synthesis> {
    let seen = synthesis_words(value)?;
    Some(Synthesis { weight: seen[0], style: if seen[1] { SlantSynthesis::Auto } else { SlantSynthesis::None } })
}

pub(crate) fn synthesis_style(value: &str) -> Option<SlantSynthesis> {
    Some(match value { "auto" => SlantSynthesis::Auto, "none" => SlantSynthesis::None, "oblique-only" => SlantSynthesis::ObliqueOnly, _ => return None })
}

pub(super) fn property(name: &str) -> bool {
    matches!(name, "font-width" | "font-stretch" | "font-synthesis" | "font-synthesis-weight" | "font-synthesis-style"
        | "font-synthesis-small-caps" | "font-synthesis-position") || font_settings::property(name)
}

/// Whether a value in lower case is one of the property's own.
pub(super) fn valid(name: &str, value: &str) -> bool {
    match name {
        "font-width" | "font-stretch" => width(value).is_some(),
        "font-synthesis" => synthesis_words(value).is_some(),
        "font-synthesis-style" => synthesis_style(value).is_some(),
        name if font_settings::property(name) => font_settings::valid(name, value),
        _ => matches!(value, "auto" | "none"),
    }
}

impl FontChoice {
    /// The computed value of one of the properties, and of `font-style`.
    pub(super) fn text(&self, italic: bool, name: &str) -> Option<String> {
        // Tenths, without a zero at the end.
        let tenths = |value: i32| if value % 10 == 0 { (value / 10).to_string() } else { format!("{:.1}", f64::from(value) / 10.0) };
        let word = |allowed| if allowed { "auto" } else { "none" }.to_owned();
        Some(match name {
            "font-style" => match (italic, self.angle) {
                (false, _) => "normal".into(),
                (true, None) => "italic".into(),
                (true, Some(USUAL_ANGLE)) => "oblique".into(),
                (true, Some(angle)) => format!("oblique {}deg", tenths(angle.into())),
            },
            "font-width" => format!("{}%", tenths(self.width.into())),
            "font-synthesis-weight" => word(self.synthesis.weight),
            "font-synthesis-style" => match self.synthesis.style {
                SlantSynthesis::Auto => "auto",
                SlantSynthesis::None => "none",
                SlantSynthesis::ObliqueOnly => "oblique-only",
            }.into(),
            "font-synthesis-small-caps" => word(self.small_caps),
            "font-synthesis-position" => word(self.position),
            // The shorthand has no word for "oblique-only".
            "font-synthesis" => match self.synthesis.style {
                SlantSynthesis::ObliqueOnly => String::new(),
                style => synthesis_text([self.synthesis.weight, style == SlantSynthesis::Auto, self.small_caps, self.position]),
            },
            _ => return None,
        })
    }
}

/// Author declarations in ascending priority. The `font` shorthand sets the
/// width too, so that both have to be read in one order.
pub(super) fn cascade<'a>(style: &mut Style, parent: &Style, declarations: impl Iterator<Item = &'a Declaration> + Clone,
    variables: &custom_properties::Variables, budget: &mut custom_properties::Budget) {
    let base = style.font_choice;
    let own = |declaration: &&Declaration| property(&declaration.name) && !font_settings::property(&declaration.name) || declaration.name == "font";
    for declaration in declarations.clone().filter(own) {
        let substituted;
        let value = if custom_properties::has_var(&declaration.value) {
            match variables.substitute(&declaration.value, budget) {
                Ok(Some(value)) => { substituted = value; substituted.as_str() }
                _ => "unset",
            }
        } else { declaration.value.as_str() };
        let value = value.trim().to_ascii_lowercase();
        let from = match value.as_str() {
            "inherit" | "unset" => Some(parent.font_choice),
            "initial" => Some(FontChoice::default()),
            "revert" | "revert-layer" => Some(base),
            _ => None,
        };
        // A substituted value that is not valid is the inherited one.
        let from = from.or_else(|| {
            let valid = match declaration.name.as_str() {
                "font" => font_shorthand(&value, 400).is_some(),
                name => valid(name, &value),
            };
            (!valid && custom_properties::has_var(&declaration.value)).then_some(parent.font_choice)
        });
        let choice = &mut style.font_choice;
        match declaration.name.as_str() {
            "font-width" | "font-stretch" => if let Some(width) = from.map(|from| from.width).or_else(|| width(&value)) { choice.width = width; },
            "font-synthesis" => {
                let words = synthesis_words(&value).zip(synthesis(&value)).map(|(words, synthesis)| (synthesis, words[2], words[3]));
                if let Some(set) = from.map(|from| (from.synthesis, from.small_caps, from.position)).or(words) {
                    (choice.synthesis, choice.small_caps, choice.position) = set;
                }
            }
            "font-synthesis-small-caps" | "font-synthesis-position" => {
                let small = declaration.name == "font-synthesis-small-caps";
                let allowed = match (from, value.as_str()) {
                    (Some(from), _) => if small { from.small_caps } else { from.position },
                    (_, "auto" | "none") => value == "auto",
                    _ => continue,
                };
                if small { choice.small_caps = allowed; } else { choice.position = allowed; }
            }
            "font-synthesis-weight" => match (from, value.as_str()) {
                (Some(from), _) => choice.synthesis.weight = from.synthesis.weight,
                (_, "auto" | "none") => choice.synthesis.weight = value == "auto",
                _ => {}
            },
            "font-synthesis-style" => if let Some(value) = from.map(|from| from.synthesis.style).or_else(|| synthesis_style(&value)) { choice.synthesis.style = value; },
            _ => if let Some(width) = from.map(|from| from.width).or_else(|| font_shorthand(&value, 400).map(|parsed| parsed.5)) { choice.width = width; },
        }
    }
    font_settings::cascade(style, parent, declarations, variables, budget);
}

/// The width and slant of a `@font-face` rule. "auto" is the usual value.
/// https://www.w3.org/TR/2026/WD-css-fonts-4-20261112/#font-prop-desc
pub(super) fn descriptor(extent: &mut Extent, name: &str, value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let words = words(&lower);
    if name == "font-style" {
        extent.slants = match words[..] {
            ["auto" | "normal"] => Slants::Oblique(0, 0),
            ["italic"] => Slants::Italic,
            ["oblique"] => Slants::Oblique(USUAL_ANGLE, USUAL_ANGLE),
            ["oblique", one] => { let Some(one) = angle(one) else { return false }; Slants::Oblique(one, one) }
            ["oblique", one, two] => {
                let (Some(one), Some(two)) = (angle(one), angle(two)) else { return false };
                Slants::Oblique(one.min(two), one.max(two))
            }
            _ => return false,
        };
        return true;
    }
    extent.widths = match words[..] {
        ["auto"] => (1000, 1000),
        [one] => { let Some(one) = width(one) else { return false }; (one, one) }
        [one, two] => { let (Some(one), Some(two)) = (width(one), width(two)) else { return false }; (one.min(two), one.max(two)) }
        _ => return false,
    };
    true
}

#[cfg(test)]
#[path = "css_font_choice_tests.rs"]
mod tests;
