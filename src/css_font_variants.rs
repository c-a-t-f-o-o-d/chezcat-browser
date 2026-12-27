//! `font-variant` with its longhands, and `font-kerning`: forms of letters
//! by their meaning, not by the names of features in a font.
//! https://www.w3.org/TR/2026/WD-css-fonts-4-20261112/#font-rend-props
use super::*;
use super::font_settings::Tag;
use crate::font_shaping::capitals::Caps;
use crate::font_shaping::Shift;

pub(crate) const WHOLE: &str = "font-variant";
pub(crate) const LONGHANDS: [&str; 6] = ["font-variant-ligatures", "font-variant-caps", "font-variant-alternates",
    "font-variant-numeric", "font-variant-east-asian", "font-variant-position"];
const KERNING: &str = "font-kerning";
/// The place of `font-kerning` after the longhands.
const KERNED: usize = LONGHANDS.len();

/// A word of a value: its longhand, the choice that it belongs to, and the
/// features that it turns on or off.
struct Word { text: &'static str, longhand: usize, choice: u8, features: &'static [(&'static Tag, u32)] }

const fn word(text: &'static str, longhand: usize, choice: u8, features: &'static [(&'static Tag, u32)]) -> Word { Word { text, longhand, choice, features } }

/// All words in the order in which a value is written. One with a bracket is
/// a function with names of the author. `@font-feature-values` gives them
/// their numbers, and names without a number choose nothing.
const WORDS: &[Word] = &[
    word("none", 0, 0, &[(b"liga", 0), (b"clig", 0), (b"dlig", 0), (b"hlig", 0), (b"calt", 0)]),
    word("common-ligatures", 0, 1, &[(b"liga", 1), (b"clig", 1)]),
    word("no-common-ligatures", 0, 1, &[(b"liga", 0), (b"clig", 0)]),
    word("discretionary-ligatures", 0, 2, &[(b"dlig", 1)]),
    word("no-discretionary-ligatures", 0, 2, &[(b"dlig", 0)]),
    word("historical-ligatures", 0, 3, &[(b"hlig", 1)]),
    word("no-historical-ligatures", 0, 3, &[(b"hlig", 0)]),
    word("contextual", 0, 4, &[(b"calt", 1)]),
    word("no-contextual", 0, 4, &[(b"calt", 0)]),
    // The shaper chooses the features of these.
    word("small-caps", 1, 5, &[]),
    word("all-small-caps", 1, 5, &[]),
    word("petite-caps", 1, 5, &[]),
    word("all-petite-caps", 1, 5, &[]),
    word("unicase", 1, 5, &[]),
    word("titling-caps", 1, 5, &[]),
    word("stylistic(", 2, 6, &[]),
    word("historical-forms", 2, 7, &[(b"hist", 1)]),
    word("styleset(", 2, 8, &[]),
    word("character-variant(", 2, 9, &[]),
    word("swash(", 2, 10, &[]),
    word("ornaments(", 2, 11, &[]),
    word("annotation(", 2, 12, &[]),
    word("lining-nums", 3, 13, &[(b"lnum", 1)]),
    word("oldstyle-nums", 3, 13, &[(b"onum", 1)]),
    word("proportional-nums", 3, 14, &[(b"pnum", 1)]),
    word("tabular-nums", 3, 14, &[(b"tnum", 1)]),
    word("diagonal-fractions", 3, 15, &[(b"frac", 1)]),
    word("stacked-fractions", 3, 15, &[(b"afrc", 1)]),
    word("ordinal", 3, 16, &[(b"ordn", 1)]),
    word("slashed-zero", 3, 17, &[(b"zero", 1)]),
    word("jis78", 4, 18, &[(b"jp78", 1)]),
    word("jis83", 4, 18, &[(b"jp83", 1)]),
    word("jis90", 4, 18, &[(b"jp90", 1)]),
    word("jis04", 4, 18, &[(b"jp04", 1)]),
    word("simplified", 4, 18, &[(b"smpl", 1)]),
    word("traditional", 4, 18, &[(b"trad", 1)]),
    word("full-width", 4, 19, &[(b"fwid", 1)]),
    word("proportional-width", 4, 19, &[(b"pwid", 1)]),
    word("ruby", 4, 20, &[(b"ruby", 1)]),
    word("sub", 5, 21, &[]),
    word("super", 5, 21, &[]),
    // The usual value of `font-kerning` is "auto". The direction of the line
    // chooses one of the two features.
    word("normal", KERNED, 22, &[(b"kern", 1), (b"vkrn", 1)]),
    word("none", KERNED, 22, &[(b"kern", 0), (b"vkrn", 0)]),
];

/// A word of the list, and the names in its brackets.
type Item = (u8, Vec<String>);

/// The values that are not the usual ones, in the order of the list.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Variants {
    words: Vec<Item>,
    /// What follows from the words, for the shaper.
    pub(crate) features: Vec<(Tag, u32)>,
    pub(crate) caps: Caps,
    pub(crate) shift: Shift,
}

pub(crate) fn property(name: &str) -> bool { name == WHOLE || place(name).is_some() }

/// Whether a property is the shorthand or one of its longhands.
pub(crate) fn grouped(name: &str) -> bool { name == WHOLE || LONGHANDS.contains(&name) }

fn place(name: &str) -> Option<usize> { if name == KERNING { Some(KERNED) } else { LONGHANDS.iter().position(|own| *own == name) } }

/// Whether a word belongs to a property, which can be the shorthand.
fn belongs(word: u8, name: &str) -> bool {
    let own = WORDS[usize::from(word)].longhand;
    if name == WHOLE { own != KERNED } else { place(name) == Some(own) }
}

/// A name of the author, which can have any letters.
fn name(text: &str) -> bool {
    text.len() <= 256 && !text.contains('\\') && syntax::name_at(text, 0).is_some_and(|(_, end)| end == text.len())
}

/// The words of a value, each once. The usual value has none.
fn read(property: &str, value: &str) -> Option<Vec<Item>> {
    let value = without_comments(value);
    let mut rest = value.trim();
    let usual = if property == KERNING { "auto" } else { "normal" };
    if rest.eq_ignore_ascii_case(usual) { return Some(Vec::new()); }
    let mut items: Vec<Item> = Vec::new();
    while !rest.is_empty() {
        let end = rest.find(|character: char| character == '(' || character.is_ascii_whitespace()).unwrap_or(rest.len());
        let call = rest[end..].starts_with('(');
        let own = &rest[..end + usize::from(call)];
        let at = (0..WORDS.len() as u8).find(|&at| belongs(at, property) && WORDS[usize::from(at)].text.eq_ignore_ascii_case(own))?;
        rest = &rest[own.len()..];
        let mut names = Vec::new();
        if call {
            let inner = &rest[..rest.find(')')?];
            rest = &rest[inner.len() + 1..];
            names = inner.split(',').map(|own| Some(own.trim()).filter(|own| name(own)).map(str::to_owned)).collect::<Option<_>>()?;
            if names.len() > 1 && !matches!(own.to_ascii_lowercase().as_str(), "styleset(" | "character-variant(") { return None; }
        }
        if items.iter().any(|item| WORDS[usize::from(item.0)].choice == WORDS[usize::from(at)].choice) { return None; }
        items.push((at, names));
        rest = rest.trim_start();
    }
    // "none" stands alone.
    if items.is_empty() || items.len() > 1 && items.iter().any(|item| WORDS[usize::from(item.0)].text == "none") { return None; }
    items.sort_by_key(|item| item.0);
    Some(items)
}

fn write<'a>(items: impl Iterator<Item = &'a Item>) -> String {
    items.map(|(at, names)| match WORDS[usize::from(*at)].text {
        call if call.ends_with('(') => format!("{call}{})", names.join(", ")),
        word => word.to_owned(),
    }).collect::<Vec<_>>().join(" ")
}

/// The value of a property with these words. The shorthand has none for a
/// "none" next to other words.
fn text(property: &str, items: &[Item]) -> String {
    let own: Vec<&Item> = items.iter().filter(|item| belongs(item.0, property)).collect();
    if own.len() > 1 && WORDS[usize::from(own[0].0)].text == "none" { return String::new(); }
    if own.is_empty() { return if property == KERNING { "auto" } else { "normal" }.into(); }
    write(own.into_iter())
}

/// A value in the form that scripts read, without the words that all
/// properties share.
pub(crate) fn specified(property: &str, value: &str) -> Option<String> { read(property, value).map(|items| text(property, &items)) }

/// The longhands of a value of the shorthand.
pub(crate) fn split(value: &str) -> Option<Vec<String>> {
    let items = read(WHOLE, value)?;
    Some(LONGHANDS.iter().map(|name| text(name, &items)).collect())
}

/// The value of the shorthand for its longhands, and nothing if one of them
/// is not a value of its own.
pub(crate) fn join(values: &[&str]) -> Option<String> {
    let items: Vec<Vec<Item>> = LONGHANDS.iter().zip(values).map(|(name, value)| read(name, value)).collect::<Option<_>>()?;
    Some(text(WHOLE, &items.concat()))
}

impl Variants {
    pub(crate) const USUAL: Self = Self { words: Vec::new(), features: Vec::new(), caps: Caps::Usual, shift: Shift::None };

    pub(crate) fn shared(self) -> Option<std::sync::Arc<Self>> { (!self.words.is_empty()).then(|| std::sync::Arc::new(self)) }

    /// Read one of the properties. Another value changes nothing.
    pub(crate) fn read(&mut self, name: &str, value: &str) -> bool {
        let Some(items) = read(name, value) else { return false };
        self.set(name, items.into_iter());
        true
    }

    pub(crate) fn take(&mut self, name: &str, from: &Self) { self.set(name, from.words.iter().filter(|item| belongs(item.0, name)).cloned()); }

    /// The capitals of the `font` shorthand, which resets all others.
    pub(crate) fn small() -> Self {
        let mut own = Self::default();
        own.read(LONGHANDS[1], "small-caps");
        own
    }

    fn set(&mut self, name: &str, items: impl Iterator<Item = Item>) {
        self.words.retain(|item| !belongs(item.0, name));
        self.words.extend(items);
        self.words.sort_by_key(|item| item.0);
        (self.features, self.caps, self.shift) = Default::default();
        for (at, _) in &self.words {
            let word = &WORDS[usize::from(*at)];
            self.features.extend(word.features.iter().map(|&(tag, value)| (*tag, value)));
            match word.text {
                "small-caps" => self.caps = Caps::Small,
                "all-small-caps" => self.caps = Caps::AllSmall,
                "petite-caps" => self.caps = Caps::Petite,
                "all-petite-caps" => self.caps = Caps::AllPetite,
                "unicase" => self.caps = Caps::Unicase,
                "titling-caps" => self.caps = Caps::Titling,
                "sub" => self.shift = Shift::Sub,
                "super" => self.shift = Shift::Super,
                _ => {}
            }
        }
    }

    /// The computed value of one of the properties.
    pub(crate) fn text(&self, name: &str) -> String { text(name, &self.words) }

    /// The memory that the lists take.
    pub(crate) fn bytes(&self) -> usize {
        self.words.iter().map(|(_, names)| std::mem::size_of::<Item>() + names.iter().map(|name| name.len() + std::mem::size_of::<String>()).sum::<usize>()).sum::<usize>() + 8 * self.features.len()
    }
}

#[cfg(test)]
#[path = "css_font_variants_tests.rs"]
mod tests;
