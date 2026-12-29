//! `white-space-trim`: which white space at the edges of an element goes away.
//! https://www.w3.org/TR/css-text-4/#white-space-trim

/// The keywords of a value, one bit for each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SpaceTrim(u8);

const NAMES: [&str; 3] = ["discard-before", "discard-after", "discard-inner"];

impl SpaceTrim {
    pub(crate) const NONE: Self = Self(0);

    /// The value of keywords in any order, in small letters. Each one can come
    /// once, and `none` comes alone.
    pub(crate) fn read<'a>(words: impl Iterator<Item = &'a str>) -> Option<Self> {
        let (mut found, mut count, mut none) = (0, 0, false);
        for word in words {
            count += 1;
            if word == "none" { none = true; continue; }
            let bit = 1 << NAMES.iter().position(|name| *name == word)?;
            if found & bit != 0 { return None; }
            found |= bit;
        }
        (count == 1 || count > 1 && !none).then_some(Self(found))
    }

    pub(crate) fn keyword(word: &str) -> bool { word == "none" || NAMES.contains(&word) }

    /// The keywords in the order of the grammar.
    pub(crate) fn text(self) -> String {
        if self == Self::NONE { return "none".into(); }
        let names: Vec<&str> = NAMES.iter().enumerate().filter(|(bit, _)| self.0 >> bit & 1 != 0).map(|(_, name)| *name).collect();
        names.join(" ")
    }

    pub(crate) fn before(self) -> bool { self.0 & 1 != 0 }
    pub(crate) fn after(self) -> bool { self.0 & 2 != 0 }
    pub(crate) fn inner(self) -> bool { self.0 & 4 != 0 }
    pub(crate) fn only_inner(self) -> Self { Self(self.0 & 4) }
    pub(crate) fn only_around(self) -> Self { Self(self.0 & 3) }
}
