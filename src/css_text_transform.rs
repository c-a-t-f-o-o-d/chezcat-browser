//! `text-transform`: other forms of letters for the picture of a text.
//! https://www.w3.org/TR/css-text-4/#text-transform-property

/// Which capitals a text shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Case { #[default] Own, Capitalize, Uppercase, Lowercase }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TextTransform {
    pub(crate) case: Case,
    /// Letters as wide as ideographs.
    pub(crate) wide: bool,
    /// Small kana in their full size.
    pub(crate) kana: bool,
}

pub(crate) const NAME: &str = "text-transform";

impl TextTransform {
    pub(crate) const NONE: Self = Self { case: Case::Own, wide: false, kana: false };

    /// A value in small letters. Its words have no order. `math-auto` stands
    /// alone and belongs to the math properties.
    pub(super) fn read(value: &str) -> Option<Self> {
        if value.trim() == "none" { return Some(Self::NONE); }
        let mut read = Self::NONE;
        for word in value.split_ascii_whitespace() {
            let case = match word { "capitalize" => Case::Capitalize, "uppercase" => Case::Uppercase, "lowercase" => Case::Lowercase, _ => Case::Own };
            let again = match word {
                _ if case != Case::Own => std::mem::replace(&mut read.case, case) != Case::Own,
                "full-width" => std::mem::replace(&mut read.wide, true),
                "full-size-kana" => std::mem::replace(&mut read.kana, true),
                _ => true,
            };
            if again { return None; }
        }
        (read != Self::NONE).then_some(read)
    }

    pub(super) fn text(self) -> String {
        let case = match self.case { Case::Own => "", Case::Capitalize => "capitalize", Case::Uppercase => "uppercase", Case::Lowercase => "lowercase" };
        let words = [case, if self.wide { "full-width" } else { "" }, if self.kana { "full-size-kana" } else { "" }];
        let words: Vec<&str> = words.into_iter().filter(|word| !word.is_empty()).collect();
        if words.is_empty() { "none".into() } else { words.join(" ") }
    }
}
