//! Large letters at the beginning of a block that reach over several lines:
//! the values of the three properties for them.
//! https://www.w3.org/TR/2024/WD-css-inline-3-20241218/#initial-letter-styling
use super::*;

/// How many lines the letter is high, and how many it stands deep.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lines { pub(crate) size: f32, pub(crate) sink: i32 }

/// The lines of the text that the edges of the letter meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Points { Alphabetic, Ideographic, Hanging, Leading }

/// How the lines beside the letter follow its shape.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Wrap { #[default] None, First, All, Grid, Length(Length) }

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct InitialLetter {
    /// Only this part is not inherited.
    pub(crate) lines: Option<Lines>,
    /// Nothing stands for a value that names no points, which takes the first.
    points: Option<Points>,
    /// The border of the letter meets the lines, and not its ink.
    pub(crate) border: bool,
    pub(crate) wrap: Wrap,
}

const LETTER: &str = "initial-letter";
const ALIGN: &str = "initial-letter-align";
const WRAP: &str = "initial-letter-wrap";
const POINTS: [(&str, Points); 4] = [("alphabetic", Points::Alphabetic), ("ideographic", Points::Ideographic), ("hanging", Points::Hanging), ("leading", Points::Leading)];

pub(crate) fn property(name: &str) -> bool { matches!(name, LETTER | ALIGN | WRAP) }

fn points(word: &str) -> Option<Points> { POINTS.iter().find(|entry| entry.0 == word).map(|entry| entry.1) }

/// A number that is not below one. A calculated one is brought into range.
fn size(word: &str) -> Option<f32> {
    if math::starts(word) { return sizing_math::any_number(word).map(|value| value.max(1.0) as f32); }
    let (number, unit) = syntax::number(word)?;
    let number = number as f32;
    (unit.is_empty() && number.is_finite() && number >= 1.0).then_some(number)
}

fn sink(word: &str) -> Option<i32> {
    if math::starts(word) { return sizing_math::integer(word).map(|value| value.max(1)); }
    let digits = word.strip_prefix('+').unwrap_or(word);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) { return None; }
    digits.bytes().fold(0i32, |sum, digit| sum.saturating_mul(10).saturating_add(i32::from(digit - b'0'))).checked_sub(1).filter(|rest| *rest >= 0).map(|rest| rest + 1)
}

/// The value without `normal`.
fn lines(value: &str) -> Option<Lines> {
    let words = border_parts(value)?;
    let dropped = |size: f32| Lines { size, sink: (size.floor() as i32).max(1) };
    let named = |size: f32, word: &str| match word { "drop" => Some(dropped(size)), "raise" => Some(Lines { size, sink: 1 }), _ => None };
    match words[..] {
        [one] => size(one).map(dropped),
        [first, second] => match size(first) {
            Some(size) => named(size, second).or_else(|| sink(second).map(|sink| Lines { size, sink })),
            None => named(size(second)?, first),
        },
        _ => None,
    }
}

/// The edge of the box goes before the name of the points.
fn align(value: &str) -> Option<(bool, Option<Points>)> {
    let words: Vec<&str> = value.split_ascii_whitespace().collect();
    match words[..] {
        ["border-box"] => Some((true, None)),
        ["border-box", word] => points(word).map(|points| (true, Some(points))),
        [word] => points(word).map(|points| (false, Some(points))),
        _ => None,
    }
}

fn wrap(value: &str) -> Option<Wrap> {
    Some(match value.trim() {
        "none" => Wrap::None,
        "first" => Wrap::First,
        "all" => Wrap::All,
        "grid" => Wrap::Grid,
        value => match box_spacing::length(value, true)? {
            Length::Auto | Length::Keyword(_) => return None,
            length => Wrap::Length(length),
        },
    })
}

impl InitialLetter {
    pub(crate) fn points(&self) -> Points { self.points.unwrap_or(Points::Alphabetic) }

    /// What an element gets from the one around it.
    pub(super) fn inherited(&self) -> Self { Self { lines: None, ..self.clone() } }

    /// Read a value in small letters for one of the properties.
    pub(super) fn set(&mut self, name: &str, value: &str) -> bool {
        match name {
            LETTER if value.trim() == "normal" => { self.lines = None; true }
            LETTER => lines(value).map(|lines| self.lines = Some(lines)).is_some(),
            ALIGN => align(value).map(|(border, points)| (self.border, self.points) = (border, points)).is_some(),
            WRAP => wrap(value).map(|wrap| self.wrap = wrap).is_some(),
            _ => false,
        }
    }

    pub(super) fn take(&mut self, name: &str, other: &Self) {
        match name {
            LETTER => self.lines = other.lines,
            ALIGN => (self.border, self.points) = (other.border, other.points),
            WRAP => self.wrap = other.wrap.clone(),
            _ => {}
        }
    }

    /// The value that scripts read, or nothing if a length is not known.
    pub(super) fn text(&self, name: &str) -> Option<String> {
        Some(match name {
            LETTER => self.lines.map_or_else(|| "normal".into(), |lines| format!("{} {}", lines.size, lines.sink)),
            ALIGN => {
                let points = self.points.and_then(|own| POINTS.iter().find(|entry| entry.1 == own)).map(|entry| entry.0);
                match (self.border, points) {
                    (true, Some(points)) => format!("border-box {points}"),
                    (true, None) => "border-box".into(),
                    (false, points) => points.unwrap_or("alphabetic").into(),
                }
            }
            _ => match &self.wrap {
                Wrap::None => "none".into(),
                Wrap::First => "first".into(),
                Wrap::All => "all".into(),
                Wrap::Grid => "grid".into(),
                Wrap::Length(length) => vertical_align::length_text(length)?,
            },
        })
    }
}

/// Lengths of a font and of the window become pixels. A percentage waits for
/// the width of the letter.
pub(super) fn computed<'a>(style: &mut Style, units: impl Into<glyph_units::Units<'a>>) {
    let Wrap::Length(length) = &style.initial.wrap else { return };
    if matches!(length, Length::Px(_) | Length::Percent(_)) { return; }
    style.initial.wrap = Wrap::Length(custom_properties::inherited_layout_length(sizing_math::resolve_viewport(length.clone(), units), style));
}

/// Give a style the size that its text is drawn with. Lengths that follow the
/// font keep the size that it had.
pub(crate) fn resize(style: &mut Style, size: f32) {
    let own = style.clone();
    let fixed = |length: &mut Length| *length = custom_properties::inherited_layout_length(std::mem::replace(length, Length::Auto), &own);
    for length in style.margin.iter_mut().chain(&mut style.padding).chain(&mut style.border_width).chain(&mut style.inset).chain(&mut style.max_width).chain(&mut style.max_height)
        .chain(style.border_radius.iter_mut().flatten()).chain([&mut style.width, &mut style.height, &mut style.min_width, &mut style.min_height,
            &mut style.letter_spacing, &mut style.word_spacing, &mut style.text_indent.length]) { fixed(length); }
    if let BackgroundSize::Dimensions(sizes) = &mut style.background_size { sizes.iter_mut().for_each(fixed); }
    if let vertical_align::BaselineShift::Length(length) = &mut style.baseline_shift { fixed(length); }
    if let TabSize::Length(length) = &mut style.tab_size { fixed(length); }
    style.font_size = size;
}

/// The points that a language asks for where an attribute names it.
/// https://www.w3.org/TR/2024/WD-css-inline-3-20241218/#initial-letter-align-defaults
pub(super) fn defaults(style: &mut Style, language: &str) {
    let mut parts = language.split('-').map(|part| part.trim().to_ascii_lowercase());
    let found = parts.next().and_then(|first| match first.as_str() {
        "zh" | "ja" | "ko" | "ii" => Some(Points::Ideographic),
        "hi" | "mr" | "ne" | "pi" | "kok" | "brx" | "mai" | "sd" | "sa" => Some(Points::Hanging),
        _ => None,
    });
    // A script counts more. What follows a single letter is an extension.
    let script = parts.take_while(|part| part.len() > 1).filter_map(|part| match part.as_str() {
        "latn" | "cyrl" => Some(Points::Alphabetic),
        "hani" | "hant" | "hans" => Some(Points::Ideographic),
        _ => None,
    }).last();
    if let Some(points) = script.or(found) { (style.initial.points, style.initial.border) = (Some(points), false); }
}

#[cfg(test)]
#[path = "css_initial_letter_tests.rs"]
mod tests;
