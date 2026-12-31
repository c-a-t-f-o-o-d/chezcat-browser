//! The direction of lines and blocks, and how letters stand in vertical lines.
//! https://www.w3.org/TR/css-writing-modes-4/
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum WritingMode { #[default] HorizontalTb, VerticalRl, VerticalLr, SidewaysRl, SidewaysLr }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum TextOrientation { #[default] Mixed, Upright, Sideways }

/// What stands side by side in the room of one letter of a vertical line.
/// https://www.w3.org/TR/css-writing-modes-4/#text-combine-upright
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Combine {
    #[default] None,
    /// All text of an element that nothing divides.
    All,
    /// Digits, if no more than so many are in a row.
    Digits(u8),
}

/// The inherited properties of an element for its lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Writing { pub(crate) mode: WritingMode, pub(crate) orientation: TextOrientation, pub(crate) combine: Combine }

/// What the logical sides of a box depend on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Axes { pub(crate) mode: WritingMode, pub(crate) rtl: bool }

impl From<bool> for Axes { fn from(rtl: bool) -> Self { Self { mode: WritingMode::HorizontalTb, rtl } } }

const NAMES: [&str; 3] = ["writing-mode", "text-orientation", "text-combine-upright"];
const MODES: [(&str, WritingMode); 5] = [("horizontal-tb", WritingMode::HorizontalTb), ("vertical-rl", WritingMode::VerticalRl),
    ("vertical-lr", WritingMode::VerticalLr), ("sideways-rl", WritingMode::SidewaysRl), ("sideways-lr", WritingMode::SidewaysLr)];
const ORIENTATIONS: [(&str, TextOrientation); 3] = [("mixed", TextOrientation::Mixed), ("upright", TextOrientation::Upright), ("sideways", TextOrientation::Sideways)];
/// The first name of a value is the one that it is written with.
const COMBINATIONS: [(&str, Combine); 6] = [("none", Combine::None), ("all", Combine::All), ("digits 2", Combine::Digits(2)), ("digits 3", Combine::Digits(3)),
    ("digits 4", Combine::Digits(4)), ("digits", Combine::Digits(2))];

pub(crate) fn property(name: &str) -> bool { NAMES.contains(&name) }

fn named<T: Copy>(list: &[(&str, T)], word: &str) -> Option<T> { list.iter().find(|(name, _)| word.eq_ignore_ascii_case(name)).map(|entry| entry.1) }

/// Whether the word is a value of the property.
pub(super) fn valid(name: &str, word: &str) -> bool {
    if name == NAMES[0] { named(&MODES, word).is_some() } else if name == NAMES[1] { named(&ORIENTATIONS, word).is_some() } else { combination(word).is_some() }
}

fn combination(text: &str) -> Option<Combine> {
    if let Some(found) = named(&COMBINATIONS, text) { return Some(found); }
    let (word, number) = text.split_once(|character: char| character.is_ascii_whitespace())?;
    if !word.eq_ignore_ascii_case("digits") { return None; }
    let number = number.trim_ascii();
    let number = number.strip_prefix('+').unwrap_or(number);
    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) { return None; }
    number.parse().ok().filter(|count| (2..=4).contains(count)).map(Combine::Digits)
}

impl WritingMode {
    pub(crate) fn vertical(self) -> bool { self != Self::HorizontalTb }

    /// Whether letters can stand upright in the lines.
    pub(crate) fn typographic(self) -> bool { matches!(self, Self::VerticalRl | Self::VerticalLr) }

    /// The physical sides of the first and the last block, and of the left and
    /// the right end of a line, in the order of the sides of a horizontal box.
    pub(crate) fn sides(self) -> [usize; 4] {
        match self {
            Self::HorizontalTb => [0, 1, 2, 3],
            Self::VerticalRl | Self::SidewaysRl => [1, 2, 3, 0],
            Self::VerticalLr => [3, 2, 1, 0],
            Self::SidewaysLr => [3, 0, 1, 2],
        }
    }
}

impl Axes {
    /// The physical sides of the block start, the inline end, the block end
    /// and the inline start.
    /// https://www.w3.org/TR/css-writing-modes-4/#logical-to-physical
    pub(crate) fn sides(self) -> [usize; 4] {
        let [top, right, bottom, left] = self.mode.sides();
        if self.rtl { [top, left, bottom, right] } else { [top, right, bottom, left] }
    }
}

impl Writing {
    /// Upright letters run from top to bottom, whatever the direction says.
    /// https://www.w3.org/TR/css-writing-modes-4/#valdef-text-orientation-upright
    pub(crate) fn upright(self) -> bool { self.mode.typographic() && self.orientation == TextOrientation::Upright }

    /// What combines in these lines.
    pub(crate) fn combining(self) -> Combine { if self.mode.typographic() { self.combine } else { Combine::None } }

    pub(super) fn text(self, name: &str) -> &'static str {
        if name == NAMES[0] { MODES.iter().find(|(_, mode)| *mode == self.mode).map_or("", |entry| entry.0) }
        else if name == NAMES[1] { ORIENTATIONS.iter().find(|(_, own)| *own == self.orientation).map_or("", |entry| entry.0) }
        else { COMBINATIONS.iter().find(|(_, own)| *own == self.combine).map_or("", |entry| entry.0) }
    }

    /// Set one of the properties. False for a value that it does not have.
    fn set(&mut self, inherited: Self, name: &str, text: &str, variables: &custom_properties::Variables, budget: &mut custom_properties::Budget) -> bool {
        let variable = custom_properties::has_var(text);
        let resolved = if variable { variables.substitute(text, budget).ok().flatten().unwrap_or_default() } else { String::new() };
        let word = if variable { resolved.trim_ascii() } else { text.trim_ascii() };
        let from = if word.eq_ignore_ascii_case("initial") { Some(Self::default()) }
            else if word.eq_ignore_ascii_case("inherit") || word.eq_ignore_ascii_case("unset") || variable && !valid(name, word) { Some(inherited) }
            else { None };
        if name == NAMES[0] {
            let Some(mode) = from.map(|from| from.mode).or_else(|| named(&MODES, word)) else { return false };
            self.mode = mode;
        } else if name == NAMES[1] {
            let Some(orientation) = from.map(|from| from.orientation).or_else(|| named(&ORIENTATIONS, word)) else { return false };
            self.orientation = orientation;
        } else {
            let Some(combine) = from.map(|from| from.combine).or_else(|| combination(word)) else { return false };
            self.combine = combine;
        }
        true
    }

    /// The values of an element from all its declarations, in ascending
    /// priority. `resets` tells that some of them take others back.
    pub(super) fn cascade(inherited: Self, rules: &[Rule], entries: &[defaulting::Entry<'_>], resets: bool, variables: &custom_properties::Variables,
        budget: &mut custom_properties::Budget) -> Self {
        let mut own = inherited;
        for name in NAMES {
            let set = |own: &mut Self, value: &str, budget: &mut custom_properties::Budget| own.set(inherited, name, value, variables, budget);
            if resets {
                // `all` is a declaration of each of them.
                let named: Vec<(defaulting::Priority, Declaration)> = entries.iter().filter(|(_, declaration)| declaration.name == name || declaration.name == "all")
                    .map(|&(priority, from)| (priority, Declaration { name: name.into(), value: from.value.clone(), important: from.important, stylesheet: from.stylesheet })).collect();
                let entries: Vec<defaulting::Entry<'_>> = named.iter().map(|(priority, declaration)| (*priority, declaration)).collect();
                for (_, declaration) in defaulting::left(rules, &entries, name, &[]).iter().rev() { if set(&mut own, &declaration.value, budget) { break; } }
            } else {
                for (_, declaration) in entries.iter().rev().filter(|(_, declaration)| declaration.name == name) { if set(&mut own, &declaration.value, budget) { break; } }
            }
        }
        own
    }
}

impl Style {
    /// What the logical sides of this element depend on.
    pub(crate) fn axes(&self) -> Axes { Axes { mode: self.writing.mode, rtl: self.spacing_rtl && !self.writing.upright() } }

    /// Turn the room that the browser itself gives an element, which belongs
    /// to its logical sides.
    pub(super) fn turn_own_room(&mut self) {
        let sides = self.axes().sides();
        for room in [&mut self.margin, &mut self.padding] {
            let own = room.clone();
            for (value, side) in own.into_iter().zip(sides) { room[side] = value; }
        }
    }
}

#[cfg(test)]
#[path = "css_writing_mode_tests.rs"]
mod tests;
