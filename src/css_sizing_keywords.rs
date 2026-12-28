//! Sizes of a box that are words.
//! https://www.w3.org/TR/css-sizing-3/#sizing-values
use super::Length;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeKeyword {
    MinContent,
    MaxContent,
    FitContent,
    Stretch,
}

impl SizeKeyword {
    fn parse(value: &str) -> Option<Self> {
        let value = value.trim_ascii();
        [Self::MinContent, Self::MaxContent, Self::FitContent, Self::Stretch]
            .into_iter().find(|word| value.eq_ignore_ascii_case(word.text()))
    }

    pub(crate) const fn text(self) -> &'static str {
        match self {
            Self::MinContent => "min-content",
            Self::MaxContent => "max-content",
            Self::FitContent => "fit-content",
            Self::Stretch => "stretch",
        }
    }
}

impl Length {
    pub(crate) fn keyword(&self) -> Option<SizeKeyword> {
        if let Self::Keyword(word) = self { Some(*word) } else { None }
    }

    /// Whether the content of the box gives this size.
    pub(crate) fn by_content(&self) -> bool {
        self.keyword().is_some_and(|word| word != SizeKeyword::Stretch)
    }
}

/// A value of `width`, `height`, `min-width`, `min-height` or `flex-basis`.
pub(super) fn size(value: &str, parent: Length) -> Option<Length> {
    SizeKeyword::parse(value).map(Length::Keyword).or_else(|| super::sizing_value(value, parent))
}

/// A value of `max-width` or `max-height`.
pub(super) fn maximum(value: &str) -> Option<Option<Length>> {
    SizeKeyword::parse(value).map(|word| Some(Length::Keyword(word))).or_else(|| super::max_sizing_value(value))
}

#[cfg(test)]
#[path = "css_sizing_keywords_tests.rs"]
mod tests;
