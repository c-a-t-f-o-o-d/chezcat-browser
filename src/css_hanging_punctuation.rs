//! Which signs at the edges of a line can hang over them.
//! https://www.w3.org/TR/css-text-4/#hanging-punctuation-property
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum HangingStops {
    #[default]
    None,
    /// A stop or comma at the end of a line hangs.
    Force,
    /// It hangs where it would not fit.
    Allow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct HangingPunctuation {
    /// An opening sign at the start of the first line.
    pub(crate) first: bool,
    /// A closing sign at the end of the last line.
    pub(crate) last: bool,
    pub(crate) stops: HangingStops,
}

pub(crate) const NAME: &str = "hanging-punctuation";

impl HangingPunctuation {
    pub(crate) const NONE: Self = Self { first: false, last: false, stops: HangingStops::None };

    /// A value in small letters. Its words have no order.
    pub(super) fn read(value: &str) -> Option<Self> {
        if value.trim() == "none" { return Some(Self::NONE); }
        let mut read = Self::NONE;
        for word in value.split_ascii_whitespace() {
            let again = match word {
                "first" => std::mem::replace(&mut read.first, true),
                "last" => std::mem::replace(&mut read.last, true),
                "force-end" => std::mem::replace(&mut read.stops, HangingStops::Force) != HangingStops::None,
                "allow-end" => std::mem::replace(&mut read.stops, HangingStops::Allow) != HangingStops::None,
                _ => true,
            };
            if again { return None; }
        }
        (read != Self::NONE).then_some(read)
    }

    pub(super) fn text(self) -> String {
        let stops = match self.stops { HangingStops::None => "", HangingStops::Force => "force-end", HangingStops::Allow => "allow-end" };
        let words: Vec<&str> = [if self.first { "first" } else { "" }, stops, if self.last { "last" } else { "" }].into_iter().filter(|word| !word.is_empty()).collect();
        if words.is_empty() { "none".into() } else { words.join(" ") }
    }
}
