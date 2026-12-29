//! Units of length that are as large as letters or lines of a font.
//! https://www.w3.org/TR/css-values-4/#font-relative-lengths
use super::*;
use crate::fonts::{Book, Face, Wanted};
use crate::paint::{GLYPH_ADVANCE, GLYPH_HEIGHT};
use std::cell::{Cell, OnceCell, RefCell};
use std::sync::Arc;

/// What the styles of a document take from outside of it.
#[derive(Clone, Copy, Default)]
pub(crate) struct Surroundings<'f> {
    pub(crate) window: Option<MediaEnvironment>,
    pub(crate) fonts: Option<&'f Book>,
}

impl From<Option<MediaEnvironment>> for Surroundings<'_> {
    fn from(window: Option<MediaEnvironment>) -> Self { Self { window, fonts: None } }
}

/// The first font of an element. Its parts are looked up when a unit needs them.
struct Entry {
    families: Vec<FontFamily>,
    wanted: Wanted,
    settings: Option<Arc<FontSettings>>,
    /// The letters x and 0, the capitals and the ideograph for water, for a
    /// size of one pixel. Nothing, if there is no font.
    letters: [OnceCell<Option<f64>>; 4],
}

/// Elements before the current one whose fonts are compared.
const RECENT: usize = 16;

/// The fonts of the elements of a document, each of them once.
pub(super) struct Fonts<'f> { book: Option<&'f Book>, entries: RefCell<Vec<Entry>>, asked: Cell<bool> }

/// The font and the line of an element.
#[derive(Clone, Copy)]
pub(super) struct Own { entry: usize, size: f32, line: Line }

/// The height of a line: in pixels, or as the font with this size has it.
#[derive(Clone, Copy)]
enum Line { Pixels(f32), Usual(usize, f32) }

/// What the units of an element refer to.
#[derive(Clone, Copy, Default)]
pub(super) struct Units<'a> {
    window: Option<MediaEnvironment>,
    fonts: Option<&'a Fonts<'a>>,
    own: Option<Own>,
    root: Option<Own>,
    /// The size of the text where no element has a font.
    outside: Option<f64>,
}

impl From<Option<MediaEnvironment>> for Units<'_> {
    fn from(window: Option<MediaEnvironment>) -> Self { Self { window, ..Self::default() } }
}

impl<'f> Fonts<'f> {
    pub(super) fn new(book: Option<&'f Book>) -> Self { Self { book, entries: RefCell::default(), asked: Cell::default() } }

    /// Whether a style has a size from a font.
    pub(super) fn asked(&self) -> bool { self.asked.get() }

    /// A font of the page that nothing else uses is fetched for a unit.
    fn want(&self, entry: &Entry, letter: char) {
        if let Some(book) = self.book { book.want(&entry.families, &entry.wanted, letter.encode_utf8(&mut [0; 4])); }
    }

    pub(super) fn own(&self, style: &Style) -> Own {
        let mut entries = self.entries.borrow_mut();
        let wanted = style.wanted_font();
        let known = entries.iter().enumerate().rev().take(RECENT)
            .find(|(_, entry)| entry.wanted == wanted && entry.families == style.font_families && entry.settings == style.font_settings).map(|known| known.0);
        let entry = known.unwrap_or_else(|| {
            entries.push(Entry { families: style.font_families.clone(), wanted, settings: style.font_settings.clone(), letters: Default::default() });
            entries.len() - 1
        });
        let line = match style.line_height {
            LineHeight::Normal => None,
            LineHeight::Factor(factor) => Some(style.font_size * factor),
            LineHeight::Length(ref length) => length.resolve(style.font_size, style.font_size, style.root_font_size),
        }.map_or(Line::Usual(entry, style.font_size), Line::Pixels);
        Own { entry, size: style.font_size, line }
    }

    /// How large one of these units is.
    fn size(&self, own: Own, unit: u8) -> f64 {
        self.asked.set(true);
        let entries = self.entries.borrow();
        if unit == math::LH {
            return match own.line { Line::Pixels(line) => f64::from(line), Line::Usual(entry, size) => self.usual_line(&entries[entry], size) };
        }
        let entry = &entries[own.entry];
        // Without a font the letters are those of the browser.
        let plain = f64::from(plain_scale(own.size) * match unit { math::EX => 5, math::CH => GLYPH_ADVANCE, _ => GLYPH_HEIGHT });
        entry.letters[usize::from(unit - math::EX)].get_or_init(|| self.letter(entry, unit)).map_or(plain, |letter| letter * f64::from(own.size))
    }

    /// The height of a line whose style leaves it to the font.
    fn usual_line(&self, entry: &Entry, size: f32) -> f64 {
        self.want(entry, ' ');
        let font = self.book.and_then(|book| crate::text::FontSpec::matching(book, &entry.families, entry.wanted, size));
        font.map_or_else(|| f64::from((GLYPH_HEIGHT + 3) * plain_scale(size)), |font| f64::from(font.with_settings(entry.settings.clone()).line_height()))
    }

    fn letter(&self, entry: &Entry, unit: u8) -> Option<f64> {
        let face = |letter: Option<char>| -> Option<Arc<Face>> {
            self.want(entry, letter.unwrap_or(' '));
            Some(self.book?.find(&entry.families, &entry.wanted, letter)?.varied(entry.settings.as_ref()))
        };
        // The advance in the font that draws the letter.
        let advance = |letter: char| {
            let face = face(Some(letter))?;
            Some(face.font.glyph_index(letter)).filter(|glyph| *glyph != 0).map(|glyph| f64::from(face.font.advance(glyph, 1.0)))
        };
        if unit == math::IC { return Some(advance('\u{6c34}').unwrap_or(1.0)); }
        let first = face(None)?;
        let field = |at: usize| first.font.os2(at).filter(|height| *height > 0.0);
        Some(match unit {
            math::EX => field(86).or_else(|| {
                let glyph = Some(first.font.glyph_index('x')).filter(|glyph| *glyph != 0)?;
                first.font.bounds(glyph).map(|edges| edges[3]).filter(|height| *height > 0.0)
            }).unwrap_or(0.5),
            math::CH => advance('0').unwrap_or(0.5),
            _ => field(88).unwrap_or_else(|| f64::from(first.metrics(1.0).ascent)),
        })
    }
}

/// How large the letters of the browser are for this size of text.
fn plain_scale(size: f32) -> i32 { (size / 8.0).round().clamp(1.0, 16.0) as i32 }

impl<'a> Units<'a> {
    pub(super) fn new(window: Option<MediaEnvironment>, fonts: &'a Fonts<'a>) -> Self { Self { window, fonts: Some(fonts), own: None, root: None, outside: None } }

    /// The units of a condition, which belongs to no element.
    pub(super) fn outside(window: Option<MediaEnvironment>, size: f64) -> Self { Self { window, outside: Some(size), ..Self::default() } }

    /// The same for an element with this font, or for a part of its style that
    /// refers to the parent.
    pub(super) fn of(self, own: Own) -> Self { Self { own: Some(own), ..self } }

    /// With the font of the element that is the root, or with the initial one.
    pub(super) fn below(self, root: Own) -> Self { Self { root: Some(root), ..self } }

    /// With this line, where the element does not have its own yet.
    pub(super) fn with_line_of(self, other: Own) -> Self { Self { own: self.own.map(|own| Own { line: other.line, ..own }), ..self } }

    pub(super) fn window(self) -> Option<MediaEnvironment> { self.window }

    /// The sizes with these bits that are known.
    pub(super) fn sizes(self, needed: u16) -> math::Sizes {
        let mut sizes = [None; math::SIZES];
        if let Some(window) = self.window.filter(|window| [window.width, window.height].iter().all(|side| side.is_finite() && *side >= 0.0)) {
            (sizes[usize::from(math::WIDTH)], sizes[usize::from(math::HEIGHT)]) = (Some(window.width), Some(window.height));
        }
        for unit in (math::EX..=math::LH).filter(|unit| needed & (1 << unit | 1 << (unit + math::OF_ROOT)) != 0) {
            for (at, own) in [(unit, self.own), (unit + math::OF_ROOT, self.root)] {
                if needed & 1 << at != 0 { sizes[usize::from(at)] = self.fonts.zip(own).map(|(fonts, own)| fonts.size(own, unit)); }
            }
        }
        if let Some(size) = self.outside {
            for (unit, share) in [(math::EX, 0.5), (math::CH, 0.5), (math::IC, 1.0)] {
                for at in [unit, unit + math::OF_ROOT] { sizes[usize::from(at)] = Some(size * share); }
            }
        }
        sizes
    }

    /// The sizes of ex, ch, cap, ic and lh, and then of the root, for which the
    /// bit is set.
    pub(super) fn letters(self, needed: u16) -> [Option<f64>; 10] {
        let sizes = if needed == 0 { [None; math::SIZES] } else { self.sizes(needed << math::EX) };
        std::array::from_fn(|letter| sizes[usize::from(math::EX) + letter])
    }
}

#[cfg(test)]
#[path = "css_glyph_units_tests.rs"]
mod tests;
