//! The text of the token elements of a formula. It has the order and the
//! glyphs that a line of the page would have.
//! https://www.w3.org/TR/mathml-core/#layout-of-mtext
use super::*;
use crate::bidi;
use crate::font_shaping::Word as Shaped;
use crate::text::FontSpec;

/// What stands next to each other on the line.
enum Piece {
    /// A word with the rules of its font, and its characters.
    Word { face: Arc<Face>, word: Arc<Shaped>, characters: Vec<char> },
    /// A character with one glyph, or without a font.
    Letter { found: Option<(Arc<Face>, u16)>, character: char },
}

/// Invisible operators have neither a glyph nor a width.
fn invisible(character: char) -> bool { matches!(character as u32, 0x200b..=0x200f | 0x2060..=0x2064 | 0xfe00..=0xfe0f | 0xfeff) }

impl Formula<'_> {
    pub(super) fn line_of_text(&mut self, text: &str, style: &Style) -> Frame {
        let metrics = self.metrics(style);
        let size = metrics.size;
        let color = self.color(style);
        let characters: Vec<char> = text.chars().collect();
        let count = characters.iter().filter(|&&character| !invisible(character)).count();
        let waits = self.fonts.want(&style.font_families, &style.wanted_font(), text);
        let mut frame = Frame::default();
        let mut previous: Option<(Arc<Face>, u16)> = None;
        for piece in self.pieces(&characters, count, style) {
            match piece {
                Piece::Word { face, word, characters } => {
                    previous = None;
                    for placed in &word.glyphs {
                        let (x, y) = (frame.width + f64::from(placed.x) * size, -f64::from(placed.y) * size);
                        let mut drawn = self.shape(&face, &MathFont::new(&face.font).single(placed.glyph), size, true, color);
                        drawn.hold(characters.get(placed.first).and_then(|character| waits.get(character)));
                        if let Some([above, below]) = drawn.ink { frame.cover([above - y, below + y]); }
                        for mut mark in drawn.marks {
                            (mark.x, mark.y) = (mark.x + x, mark.y + y);
                            frame.marks.push(mark);
                        }
                    }
                    frame.width += f64::from(word.width()) * size;
                }
                Piece::Letter { found: None, character } => {
                    previous = None;
                    self.missing(&mut frame, character, size, color);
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
                    frame.width += drawn.width;
                    previous = Some((face, glyph));
                }
            }
        }
        if count != 1 { frame.italic = 0.0; frame.accent = None; }
        // Text that could wrap is a block with the height of its line. All
        // other text is as high as its ink.
        let wraps = text.contains(' ') || count > 1 && characters.iter().any(|&c| matches!(c as u32, 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0x20000..=0x3ffff));
        [frame.ascent, frame.descent] = if wraps { metrics.line() } else { frame.ink.unwrap_or([0.0; 2]) };
        frame
    }

    /// The text from left to right.
    fn pieces(&self, characters: &[char], count: usize, style: &Style) -> Vec<Piece> {
        let levels = if style.spacing_rtl || bidi::needed(characters) { bidi::levels(characters, Some(style.spacing_rtl)) } else { vec![0; characters.len()] };
        let mut parts: Vec<(std::ops::Range<usize>, u8)> = Vec::new();
        for (at, &level) in levels.iter().enumerate() {
            match parts.last_mut() {
                Some((part, own)) if *own == level => part.end = at + 1,
                _ => parts.push((at..at + 1, level)),
            }
        }
        // The rules for one letter are those of the mathematical font.
        let families: Vec<String> = style.font_families.iter().cloned().chain(["math".into()]).collect();
        let font = (count > 1).then(|| FontSpec::matching(self.fonts, &families, style.wanted_font(), 1.0)).flatten()
            .map(|font| font.with_language(style.language).with_settings(style.font_settings.clone()));
        let mut line = Vec::with_capacity(characters.len());
        for at in bidi::order(&parts.iter().map(|part| part.1).collect::<Vec<_>>()) {
            let (part, level) = parts[at].clone();
            let right = level % 2 == 1;
            let font = font.clone().map(|font| font.with_right_to_left(right));
            let mut own = Vec::new();
            for word in characters[part].split_inclusive(|character| *character == ' ') {
                let letters = word.strip_suffix(&[' ']).unwrap_or(word);
                match &font {
                    Some(font) => for run in font.runs(letters, [false; 2]) {
                        let letters = &letters[run.first..run.end];
                        match (run.face, run.word) {
                            (Some(face), Some(word)) => own.push(Piece::Word { face, word, characters: letters.to_vec() }),
                            _ => self.letters(letters, right, style, &mut own),
                        }
                    },
                    None => self.letters(letters, right, style, &mut own),
                }
                self.letters(&word[letters.len()..], right, style, &mut own);
            }
            if right { own.reverse(); }
            line.append(&mut own);
        }
        line
    }

    fn letters(&self, letters: &[char], right: bool, style: &Style, line: &mut Vec<Piece>) {
        for (at, &character) in letters.iter().enumerate().filter(|(_, character)| !invisible(**character)) {
            let shown = self.turned(character, right, style);
            let found = self.face(style, shown).map(|face| {
                let glyph = face.font.glyph_before(shown, letters.get(at + 1).copied());
                (face, glyph)
            });
            line.push(Piece::Letter { found, character: shown });
        }
    }

    /// A bracket is turned around in text from right to left, if there is a
    /// font with its partner.
    pub(super) fn turned(&self, character: char, right: bool, style: &Style) -> char {
        if !right { return character; }
        Some(bidi::mirrored(character)).filter(|&other| other != character && self.face(style, other).is_some()).unwrap_or(character)
    }
}

impl Frame {
    /// Make room for more ink above and below the baseline.
    fn cover(&mut self, ink: [f64; 2]) { self.ink = Some(self.ink.map_or(ink, |own| [own[0].max(ink[0]), own[1].max(ink[1])])); }
}
