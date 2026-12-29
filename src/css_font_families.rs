//! Lists of font families: names of families, and keywords that stand for a
//! kind of font. A keyword in quotes is a name.
//! https://www.w3.org/TR/css-fonts-4/#font-family-prop
use super::{css_function, css_list, css_string, syntax};

/// https://www.w3.org/TR/css-fonts-4/#generic-font-families
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Generic {
    Serif, SansSerif, SystemUi, Cursive, Fantasy, Math, Monospace, UiSerif, UiSansSerif, UiMonospace, UiRounded,
    /// Kinds for one script, which are written as `generic(fangsong)`.
    Fangsong, Kai, KhmerMul, Nastaliq,
}

const WORDS: [(Generic, &str); 11] = [
    (Generic::Serif, "serif"), (Generic::SansSerif, "sans-serif"), (Generic::SystemUi, "system-ui"), (Generic::Cursive, "cursive"), (Generic::Fantasy, "fantasy"),
    (Generic::Math, "math"), (Generic::Monospace, "monospace"), (Generic::UiSerif, "ui-serif"), (Generic::UiSansSerif, "ui-sans-serif"),
    (Generic::UiMonospace, "ui-monospace"), (Generic::UiRounded, "ui-rounded"),
];
const SCRIPTS: [(Generic, &str); 4] = [(Generic::Fangsong, "fangsong"), (Generic::Kai, "kai"), (Generic::KhmerMul, "khmer-mul"), (Generic::Nastaliq, "nastaliq")];

/// Words for the fonts of the system, which only the `font` property has. As
/// the name of a family they need quotes.
const SYSTEM: [&str; 6] = ["caption", "icon", "menu", "message-box", "small-caption", "status-bar"];

fn known(words: &[(Generic, &str)], name: &str) -> Option<Generic> { words.iter().find(|(_, word)| word.eq_ignore_ascii_case(name)).map(|known| known.0) }

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FontFamily { Named(String), Generic(Generic) }

impl FontFamily {
    pub(crate) fn asked(&self) -> Asked<'_> {
        match self { Self::Named(name) => Asked::Named(name), Self::Generic(generic) => Asked::Generic(*generic) }
    }

    /// The name, if it is no kind of font.
    pub(crate) fn named(&self) -> Option<&str> { match self { Self::Named(name) => Some(name), Self::Generic(_) => None } }

    /// What it takes in memory.
    pub(crate) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>().saturating_add(match self { Self::Named(name) => name.len(), Self::Generic(_) => 0 })
    }
}

/// A family that a text asks for.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Asked<'n> { Named(&'n str), Generic(Generic) }

/// As in a style sheet, so that it can be read again.
impl std::fmt::Display for FontFamily {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use std::fmt::Write;
        let name = match self {
            Self::Named(name) => name,
            Self::Generic(generic) => {
                let word = |words: &[(Generic, &'static str)]| words.iter().find(|known| known.0 == *generic).map(|known| known.1);
                return match word(&WORDS) { Some(word) => out.write_str(word), None => write!(out, "generic({})", word(&SCRIPTS).unwrap_or_default()) };
            }
        };
        out.write_char('"')?;
        for letter in name.chars() {
            match letter {
                '"' | '\\' => write!(out, "\\{letter}")?,
                letter if letter.is_ascii_control() => write!(out, "\\{:x} ", u32::from(letter))?,
                letter => out.write_char(letter)?,
            }
        }
        out.write_char('"')
    }
}

impl From<Generic> for FontFamily {
    fn from(generic: Generic) -> Self { Self::Generic(generic) }
}

/// A word without quotes: a keyword, or else a name.
impl From<&str> for FontFamily {
    fn from(word: &str) -> Self { known(&WORDS, word).map_or_else(|| Self::Named(word.into()), Self::Generic) }
}

#[cfg(test)]
impl PartialEq<str> for FontFamily {
    fn eq(&self, word: &str) -> bool { *self == Self::from(word) }
}
#[cfg(test)]
impl PartialEq<&str> for FontFamily {
    fn eq(&self, word: &&str) -> bool { *self == **word }
}
#[cfg(test)]
impl PartialEq<String> for FontFamily {
    fn eq(&self, word: &String) -> bool { *self == **word }
}

/// The words of a family without quotes, with one space between them. Each is a
/// name, and none is a word that every property has.
/// https://www.w3.org/TR/css-fonts-4/#family-name-syntax
fn unquoted(text: &str) -> Option<FontFamily> {
    let mut family = String::new();
    let mut at = 0;
    while at < text.len() {
        let (word, end) = syntax::name_at(text, at)?;
        if ["inherit", "initial", "unset", "revert", "revert-layer", "default"].iter().any(|wide| word.eq_ignore_ascii_case(wide)) { return None; }
        if !family.is_empty() { family.push(' '); }
        family.push_str(&word);
        let rest = text[end..].trim_ascii_start();
        at = text.len() - rest.len();
        // White space stands between two words.
        if at == end && !rest.is_empty() { return None; }
    }
    if SYSTEM.iter().any(|word| family.eq_ignore_ascii_case(word)) { return None; }
    Some(FontFamily::from(family.as_str()))
}

fn entry(text: &str) -> Option<FontFamily> {
    let family = if text.starts_with(['\'', '"']) { FontFamily::Named(css_string(text)?) }
        else if let Some((name, argument, rest)) = css_function(text) {
            if !name.eq_ignore_ascii_case("generic") || !rest.trim().is_empty() { return None; }
            FontFamily::Generic(known(&SCRIPTS, &syntax::only_name(argument.trim())?)?)
        } else { unquoted(text)? };
    Some(family).filter(|family| !matches!(family, FontFamily::Named(name) if name.is_empty() || name.len() > 256))
}

/// The value of `font-family`.
pub(crate) fn read(value: &str) -> Option<Vec<FontFamily>> {
    let mut families = Vec::new();
    for text in css_list(value)? {
        // Lists have at least 20 items.
        // https://www.w3.org/TR/css-values-4/#component-multipliers
        if families.len() == 64 { return None; }
        families.push(entry(text)?);
    }
    Some(families)
}

/// Names alone, for rules. A keyword is none.
pub(super) fn names(value: &str) -> Option<Vec<String>> { read(value)?.into_iter().map(|family| match family { FontFamily::Named(name) => Some(name), FontFamily::Generic(_) => None }).collect() }

/// One name alone.
pub(super) fn name(value: &str) -> Option<String> { names(value).filter(|names| names.len() == 1)?.pop() }

#[cfg(test)]
#[path = "css_font_families_tests.rs"]
mod tests;
