//! The descriptors of a FontFace, read with the grammars of the @font-face rule
//! and written again for its attributes.
//! https://drafts.csswg.org/css-font-loading/#fontface-interface
use crate::css::{font_faces_for, FontFace, StylesheetLimits};
use crate::fonts::{Display, Slants, USUAL_ANGLE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Descriptor { Family, Style, Weight, Stretch, UnicodeRange, Display }

impl Descriptor {
    pub(crate) const COUNT: usize = 6;
    pub(crate) const ALL: [Self; Self::COUNT] = [Self::Family, Self::Style, Self::Weight, Self::Stretch, Self::UnicodeRange, Self::Display];

    /// The name in the rule, and two values that differ.
    fn rule(self) -> (&'static str, [&'static str; 2]) {
        match self {
            Self::Family => ("font-family", ["a", "b"]),
            Self::Style => ("font-style", ["normal", "italic"]),
            Self::Weight => ("font-weight", ["1", "2"]),
            Self::Stretch => ("font-stretch", ["50%", "200%"]),
            Self::UnicodeRange => ("unicode-range", ["U+1", "U+2"]),
            Self::Display => ("font-display", ["block", "swap"]),
        }
    }

    pub(crate) fn initial(self) -> &'static str {
        match self { Self::Family => "", Self::Style | Self::Weight | Self::Stretch => "normal", Self::UnicodeRange => "U+0-10FFFF", Self::Display => "auto" }
    }
}

/// Whether a text stays the value of one declaration.
fn plain(text: &str) -> bool {
    let (mut quote, mut depth) = (None, 0usize);
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match (quote, character) {
            (_, '\\') => if characters.next().is_none() { return false; },
            (Some(open), _) => if character == open { quote = None } else if matches!(character, '\n' | '\r' | '\u{c}') { return false; },
            (None, '"' | '\'') => quote = Some(character),
            (None, '(') => depth += 1,
            (None, ')') => match depth.checked_sub(1) { Some(outer) => depth = outer, None => return false },
            (None, '{' | '}') => return false,
            (None, ';' | '!') if depth == 0 => return false,
            (None, '/') if characters.peek() == Some(&'*') => {
                characters.next();
                let mut star = false;
                if !characters.by_ref().any(|next| { let ends = star && next == '/'; star = next == '*'; ends }) { return false; }
            }
            _ => {}
        }
    }
    quote.is_none() && depth == 0
}

/// Read one descriptor. A value that the rule drops leaves the one before it,
/// so it gives a different face after each of the two others.
fn read(name: &str, before: [&str; 2], text: &str) -> Option<FontFace> {
    if !plain(text) { return None; }
    let read = |before: &str| {
        let rest = if name == "src" { "" } else { "src:local(a);" };
        let family = if name == "font-family" { "" } else { "font-family:a;" };
        let mut faces = font_faces_for(&format!("@font-face{{{family}{rest}{name}:{before};{name}:{text}}}"), StylesheetLimits::default(), None);
        if faces.len() == 1 { faces.pop().filter(|face| face.error.is_none()) } else { None }
    };
    let face = read(before[0])?;
    (read(before[1])? == face).then_some(face)
}

/// Set a descriptor from the text of a script. False if it does not match the
/// grammar.
pub(crate) fn set(face: &mut FontFace, descriptor: Descriptor, text: &str) -> bool {
    let (name, before) = descriptor.rule();
    let read = read(name, before, text);
    if descriptor == Descriptor::Family {
        // Browsers take a name that is no CSS name, such as one that begins
        // with a digit, as it is.
        let name = read.map_or_else(|| text.trim().to_owned(), |read| read.family);
        if name.is_empty() || name.len() > 256 { return false; }
        face.family = name;
        return true;
    }
    let Some(read) = read else { return false };
    match descriptor {
        Descriptor::Family => unreachable!("handled above"),
        Descriptor::Style => face.slants = read.slants,
        Descriptor::Weight => (face.weight, face.heaviest) = (read.weight, read.heaviest),
        Descriptor::Stretch => face.widths = read.widths,
        Descriptor::UnicodeRange => face.ranges = read.ranges,
        Descriptor::Display => face.display = read.display,
    }
    true
}

/// A face with the sources of a script and no other descriptors.
pub(crate) fn from_source(text: &str) -> Option<FontFace> { read("src", ["local(a)", "local(b)"], text) }

/// A face whose file the script has.
pub(crate) fn from_bytes() -> FontFace {
    let mut face = from_source("local(a)").expect("a local source is valid");
    face.sources.clear();
    face
}

/// A descriptor as its attribute shows it.
pub(crate) fn text(face: &FontFace, descriptor: Descriptor) -> String {
    let tenths = |value: i32| if value % 10 == 0 { (value / 10).to_string() } else { format!("{}.{}", value / 10, (value % 10).abs()) };
    match descriptor {
        Descriptor::Family => face.family.clone(),
        Descriptor::Style => match face.slants {
            Slants::Italic => "italic".into(),
            Slants::Oblique(0, 0) => "normal".into(),
            Slants::Oblique(USUAL_ANGLE, USUAL_ANGLE) => "oblique".into(),
            Slants::Oblique(one, two) if one == two => format!("oblique {}deg", tenths(one.into())),
            Slants::Oblique(one, two) => format!("oblique {}deg {}deg", tenths(one.into()), tenths(two.into())),
        },
        Descriptor::Weight => match (face.weight, face.heaviest) {
            (400, 400) => "normal".into(),
            (one, two) if one == two => one.to_string(),
            (one, two) => format!("{one} {two}"),
        },
        Descriptor::Stretch => match face.widths {
            (1000, 1000) => "normal".into(),
            (one, two) if one == two => format!("{}%", tenths(one.into())),
            (one, two) => format!("{}% {}%", tenths(one.into()), tenths(two.into())),
        },
        Descriptor::UnicodeRange if face.ranges.is_empty() => Descriptor::UnicodeRange.initial().into(),
        Descriptor::UnicodeRange => face.ranges.iter().map(|&(first, last)| if first == last { format!("U+{first:X}") } else { format!("U+{first:X}-{last:X}") })
            .collect::<Vec<_>>().join(", "),
        Descriptor::Display => match face.display {
            Display::Auto => "auto", Display::Block => "block", Display::Swap => "swap", Display::Fallback => "fallback", Display::Optional => "optional",
        }.into(),
    }
}

/// The value of a script as the attribute keeps it. Keywords stay keywords.
pub(crate) fn kept(face: &FontFace, descriptor: Descriptor, given: &str) -> String {
    match descriptor {
        Descriptor::Weight | Descriptor::Stretch | Descriptor::Style | Descriptor::Display if !given.contains(['/', '\\', '(']) =>
            given.split_ascii_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase(),
        _ => text(face, descriptor),
    }
}
