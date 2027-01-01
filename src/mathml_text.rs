//! The text of the token elements of a formula. It has the order and the
//! glyphs that a line of the page would have.
//! https://www.w3.org/TR/mathml-core/#layout-of-mtext
use super::*;
use crate::bidi;
use crate::css::FontSettings;
use crate::font::layout::Tag;
use crate::font_shaping::Word as Shaped;
use crate::text::{transform::{changed, Part as Change}, FontSpec};

/// Neighbors of one direction from left to right, each with the place of its
/// first character and of the one after it.
struct Part { range: std::ops::Range<usize>, right: bool, pieces: Vec<(std::ops::Range<usize>, Piece)> }

/// What stands next to each other on the line.
enum Piece {
    /// A word with the rules of its font, and its characters.
    Word { face: Arc<Face>, word: Arc<Shaped>, made: crate::text::Made, characters: Vec<char> },
    /// A character with one glyph, or without a font.
    Letter { found: Option<(Arc<Face>, u16)>, character: char },
}

/// What a token asks of its font.
pub(super) type Settings = Option<Arc<FontSettings>>;

pub(super) fn features(settings: &Settings) -> std::borrow::Cow<'_, [(Tag, u32)]> { settings.as_ref().map_or_else(Default::default, |settings| settings.all()) }

/// Invisible operators have neither a glyph nor a width.
fn invisible(character: char) -> bool { matches!(character as u32, 0x200b..=0x200f | 0x2060..=0x2064 | 0xfe00..=0xfe0f | 0xfeff) }

impl Formula<'_> {
    /// The settings of the page for a token, and the forms that its place in
    /// the formula needs. The page has the last word.
    pub(super) fn settings(&self, node: usize) -> Settings {
        let style = self.style(node);
        let level = style.math.depth.clamp(0, 2) as u32;
        let forms: Vec<(Tag, u32)> = (level > 0).then_some((*b"ssty", level)).into_iter().chain(self.forms.get(&node).map(|&tag| (tag, 1))).collect();
        if forms.is_empty() { return style.font_settings.clone(); }
        let mut settings = style.font_settings.as_deref().cloned().unwrap_or_default();
        for form in forms { if settings.features.iter().all(|own| own.0 != form.0) { settings.features.push(form); } }
        settings.features.sort_unstable_by_key(|feature| feature.0);
        Some(Arc::new(settings))
    }

    /// The only token of an element, if it has a single character.
    pub(super) fn sole(&self, mut node: usize) -> Option<usize> {
        for _ in 0..super::MAX_NESTING {
            if super::token(self.tag(node)) { return (self.text(node).chars().filter(|&character| !invisible(character)).count() == 1).then_some(node); }
            let ("mrow" | "mstyle" | "mpadded" | "mphantom" | "merror", [only]) = (self.tag(node), &self.children(node)[..]) else { return None };
            node = *only;
        }
        None
    }

    pub(super) fn line_of_text(&mut self, text: &str, node: usize) -> Frame {
        let style = self.style(node);
        let settings = self.settings(node);
        let metrics = self.metrics(style);
        let size = metrics.size;
        let color = self.color(style);
        let (own, change) = (text, style.math.transform);
        let shown = (change != crate::css::TextTransform::NONE).then(|| {
            let text: Vec<char> = own.chars().collect();
            let tongue = crate::font_shaping::capitals::Tongue::of(style.language);
            changed(&text, &[Change { range: 0..text.len(), change, tongue, spaces: false, digits: 0 }])
        });
        let changed: Option<String> = shown.as_ref().map(|shown| shown.iter().map(|letter| letter.0).collect());
        let text = changed.as_deref().unwrap_or(own);
        let characters: Vec<char> = text.chars().collect();
        let count = characters.iter().filter(|&&character| !invisible(character)).count();
        let waits = self.fonts.want(&style.font_families, &style.wanted_font(), text);
        let mut frame = Frame::default();
        let mut previous: Option<(Arc<Face>, u16)> = None;
        for part in self.parts(&characters, count, style, size, &settings) {
            let left = frame.width;
            // The left side of each piece, and where its characters end.
            let mut ends: Vec<(std::ops::Range<usize>, f64, Vec<f64>)> = Vec::with_capacity(part.pieces.len());
            for (range, piece) in part.pieces {
                let own = match piece {
                    Piece::Word { face, word, made, characters } => {
                        previous = None;
                        let (line, size) = (f64::from(made.up) * size, f64::from(made.scale) * size);
                        for placed in &word.glyphs {
                            let (x, y) = (frame.width + f64::from(placed.x) * size, -f64::from(placed.y) * size - line);
                            let mut drawn = self.shape(&face, &MathFont::new(&face.font).single(placed.glyph), size, true, color);
                            drawn.hold(characters.get(placed.first).and_then(|character| waits.get(character)));
                            if let Some([above, below]) = drawn.ink { frame.cover([above - y, below + y]); }
                            for mut mark in drawn.marks {
                                (mark.x, mark.y) = (mark.x + x, mark.y + y);
                                frame.marks.push(mark);
                            }
                        }
                        let from = frame.width;
                        frame.width += f64::from(word.width()) * size;
                        (from, word.edges.iter().map(|&edge| f64::from(edge) * size).collect())
                    }
                    Piece::Letter { found: None, character } => {
                        previous = None;
                        let from = frame.width;
                        self.missing(&mut frame, character, size, color);
                        (from, vec![frame.width - from])
                    }
                    Piece::Letter { found: Some((face, glyph)), character } => {
                        if let Some((last, left)) = &previous {
                            if Arc::ptr_eq(last, &face) { frame.width += f64::from(face.font.kerning(*left, glyph, 1.0)) * size; }
                        }
                        let shape = MathFont::new(&face.font).single(glyph);
                        let accent = MathFont::new(&face.font).accent(glyph);
                        let mut drawn = self.shape(&face, &shape, size, true, color);
                        drawn.hold(waits.get(&character));
                        frame.italic = shape.italic * size;
                        frame.accent = accent.map(|at| at * size);
                        if let Some(ink) = drawn.ink { frame.cover(ink); }
                        for mut mark in drawn.marks { mark.x += frame.width; frame.marks.push(mark); }
                        let from = frame.width;
                        frame.width += drawn.width;
                        previous = Some((face, glyph));
                        (from, vec![drawn.width])
                    }
                };
                ends.push((range, own.0, own.1));
            }
            // Characters without a picture end where the one before them does.
            if part.right { ends.reverse(); }
            let mut places = vec![0.0];
            for (range, from, own) in ends {
                let from = if part.right { frame.width - from - own.last().copied().unwrap_or(0.0) } else { from - left };
                let before = places[places.len() - 1];
                places.resize(range.start - part.range.start + 1, before);
                places.extend(own.iter().map(|end| from + end));
            }
            places.resize(part.range.len() + 1, frame.width - left);
            frame.marks.push(Mark { ink: Ink::Letters(Letters { first: part.range.start, right: part.right, places }), x: left, y: 0.0, color: 0 });
        }
        if let Some(shown) = shown {
            let count = own.chars().count();
            for mark in &mut frame.marks { if let Ink::Letters(letters) = &mut mark.ink { letters.stand_for(&shown, count); } }
        }
        if count != 1 { frame.italic = 0.0; frame.accent = None; }
        // Text that could wrap is a block with the height of its line. All
        // other text is as high as its ink.
        let wraps = text.contains(' ') || count > 1 && characters.iter().any(|&c| matches!(c as u32, 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0x20000..=0x3ffff));
        [frame.ascent, frame.descent] = if wraps { metrics.line() } else { frame.ink.unwrap_or([0.0; 2]) };
        frame
    }

    /// The text from left to right.
    fn parts(&self, characters: &[char], count: usize, style: &Style, size: f64, settings: &Settings) -> Vec<Part> {
        let levels = if style.spacing_rtl || bidi::needed(characters) { bidi::levels(characters, Some(style.spacing_rtl)) } else { vec![0; characters.len()] };
        let mut parts: Vec<(std::ops::Range<usize>, u8)> = Vec::new();
        for (at, &level) in levels.iter().enumerate() {
            match parts.last_mut() {
                Some((part, own)) if *own == level => part.end = at + 1,
                _ => parts.push((at..at + 1, level)),
            }
        }
        // The rules for one letter are those of the mathematical font.
        let families: Vec<crate::css::FontFamily> = style.font_families.iter().cloned().chain([crate::css::font_families::Generic::Math.into()]).collect();
        let formed = settings.as_ref().is_some_and(|settings| settings.variants().caps != Default::default() || settings.variants().shift != Default::default());
        let font = (count > 1 || formed).then(|| FontSpec::matching(self.fonts, &families, style.wanted_font(), 1.0)).flatten()
            .map(|font| font.with_language(style.language).with_settings(settings.clone())
                .with_synthesis(style.font_choice.small_caps, style.font_choice.position).painted_at(size));
        let mut line = Vec::with_capacity(parts.len());
        for at in bidi::order(&parts.iter().map(|part| part.1).collect::<Vec<_>>()) {
            let (part, level) = parts[at].clone();
            let right = level % 2 == 1;
            let font = font.clone().map(|font| font.with_right_to_left(right));
            let mut own = Vec::new();
            let mut start = part.start;
            for word in characters[part.clone()].split_inclusive(|character| *character == ' ') {
                let letters = word.strip_suffix(&[' ']).unwrap_or(word);
                match &font {
                    Some(font) => for run in font.runs(letters, [false; 2]) {
                        let letters = &letters[run.first..run.end];
                        match (run.face, run.word) {
                            (Some(face), Some(word)) => own.push((start + run.first..start + run.end, Piece::Word { face, word, made: run.made, characters: letters.to_vec() })),
                            _ => self.letters(letters, start + run.first, right, style, settings, &mut own),
                        }
                    },
                    None => self.letters(letters, start, right, style, settings, &mut own),
                }
                self.letters(&word[letters.len()..], start + letters.len(), right, style, settings, &mut own);
                start += word.len();
            }
            if right { own.reverse(); }
            line.push(Part { range: part, right, pieces: own });
        }
        line
    }

    fn letters(&self, letters: &[char], start: usize, right: bool, style: &Style, settings: &Settings, line: &mut Vec<(std::ops::Range<usize>, Piece)>) {
        for (at, &character) in letters.iter().enumerate().filter(|(_, character)| !invisible(**character)) {
            let shown = self.turned(character, right, style);
            let found = self.face(style, shown).map(|face| {
                let glyph = face.font.glyph_before(shown, letters.get(at + 1).copied());
                let glyph = face.shaper.letter(&face.font, shown, glyph, &features(settings));
                (face, glyph)
            });
            line.push((start + at..start + at + 1, Piece::Letter { found, character: shown }));
        }
    }

    /// A bracket is turned around in text from right to left, if there is a
    /// font with its partner.
    pub(super) fn turned(&self, character: char, right: bool, style: &Style) -> char {
        if !right { return character; }
        Some(bidi::mirrored(character)).filter(|&other| other != character && self.face(style, other).is_some()).unwrap_or(character)
    }
}

impl Letters {
    /// The same places for the letters of a text that shows others, which come
    /// with the places that they stand for. The text has `count` letters.
    fn stand_for(&mut self, shown: &[(char, usize)], count: usize) {
        let end = self.first + self.places.len() - 1;
        let own = &shown[self.first..end];
        let Some(first) = own.first().map(|letter| letter.1) else { return };
        let last = shown.get(end).map_or(count, |next| next.1);
        self.places = (first..=last).map(|at| self.places[own.partition_point(|letter| letter.1 < at)]).collect();
        self.first = first;
    }
}

impl Frame {
    /// Make room for more ink above and below the baseline.
    fn cover(&mut self, ink: [f64; 2]) { self.ink = Some(self.ink.map_or(ink, |own| [own[0].max(ink[0]), own[1].max(ink[1])])); }
}
