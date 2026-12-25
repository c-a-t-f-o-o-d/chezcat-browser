//! Font selection, proportional advances and coverage painting. Browser UI
//! selects its own local font separately from each document's font book.
use crate::fonts::{Book, Face, Slant, Wanted};
use crate::paint::{Canvas, GLYPH_ADVANCE, GLYPH_HEIGHT};
use std::sync::Arc;

pub(crate) const MAX_SHAPED_CHARACTERS: usize = 1_000_000;

/// Word separators eligible for extra spacing after whitespace processing.
/// Fixed-width spaces and punctuation keep their original advances.
pub(crate) fn is_word_separator(character: char) -> bool {
    matches!(character, ' ' | '\u{00a0}' | '\u{1361}' | '\u{10100}' | '\u{10101}' | '\u{1039f}' | '\u{1091f}')
}

/// Joiners, marks for the direction of text and variation selectors. They
/// change other characters and have no picture or width of their own.
fn unseen(character: char) -> bool {
    character >= '\u{61c}' && crate::bidi::ignorable(character)
}

#[derive(Clone, Debug)]
pub struct FontSpec {
    book: Book,
    primary: Arc<Face>,
    families: Vec<String>,
    wanted: Wanted,
    pub size: f32,
    pub scale: i32,
    /// Show the italic letters of mathematics, as text-transform: math-auto.
    math_auto: bool,
}

#[derive(Debug)]
struct Glyph {
    face: Option<Arc<Face>>,
    id: u16,
    character: char,
    x: f32,
    advance: f32,
    bold: bool,
    /// How far the painter moves each row to the right, for a step up.
    shear: f32,
}

#[derive(Debug)]
pub struct Shape {
    glyphs: Vec<Glyph>,
    positions: Vec<i32>,
    size: f32,
    scale: i32,
    pub ascent: i32,
    pub descent: i32,
    non_monotonic: bool,
}

#[derive(Clone, Default)]
pub struct Pen {
    x: f32,
    previous_x: f32,
    previous: Option<(Arc<Face>, u16)>,
    previous_character: char,
    word_spacing_offset: f32,
    letter_spacing_offset: i32,
    previous_letter_unit: bool,
}

impl FontSpec {
    pub fn new(book: &Book, families: &[String], weight: u16, italic: bool, size: f32) -> Option<Self> {
        Self::matching(book, families, Wanted::new(weight, italic), size)
    }

    pub(crate) fn matching(book: &Book, families: &[String], wanted: Wanted, size: f32) -> Option<Self> {
        let primary = book.find(families, &wanted, None)?;
        let size = if size.is_finite() {
            size.clamp(1.0, 512.0)
        } else {
            16.0
        };
        Some(Self {
            book: book.clone(),
            primary,
            families: families.to_vec(),
            wanted,
            size,
            scale: (size / 8.0).round().clamp(1.0, 16.0) as i32,
            math_auto: false,
        })
    }

    pub(crate) fn with_math_auto(mut self, math_auto: bool) -> Self {
        self.math_auto = math_auto;
        self
    }

    /// The character that is drawn. The text itself keeps the original, which
    /// also shows where no font has the italic letter.
    fn shown(&self, character: char) -> char {
        if !self.math_auto { return character; }
        crate::mathml::italic_letter(character).filter(|letter| self.face(*letter).is_some()).unwrap_or(character)
    }

    /// Reuse the selected faces and glyph caches at another text size.
    pub fn resized(&self, size: f32) -> Self {
        let mut font = self.clone();
        font.size = if size.is_finite() {
            size.clamp(1.0, 512.0)
        } else {
            16.0
        };
        font.scale = (font.size / 8.0).round().clamp(1.0, 16.0) as i32;
        font
    }

    fn face(&self, character: char) -> Option<Arc<Face>> {
        if self.primary.supports(character) {
            return Some(self.primary.clone());
        }
        self.book.find(&self.families, &self.wanted, Some(character))
    }

    pub fn metrics(&self) -> (i32, i32) {
        if let Some(face) = self.book.find(&self.families, &self.wanted, None) {
            let metrics = face.metrics(self.size);
            (
                metrics.ascent.ceil().max(1.0) as i32,
                metrics.descent.ceil().max(0.0) as i32,
            )
        } else {
            (GLYPH_HEIGHT * self.scale, 2 * self.scale)
        }
    }

    pub fn height(&self) -> i32 {
        let (ascent, descent) = self.metrics();
        ascent + descent
    }

    pub fn line_height(&self) -> i32 {
        self.height()
            + self
                .primary
                .metrics(self.size)
                .line_gap
                .ceil()
                .max(0.0) as i32
    }

    pub fn advance_pen(&self, pen: &mut Pen, character: char) -> i32 {
        if unseen(character) {
            if let Some((face, glyph)) = &mut pen.previous {
                if let Some(variant) = face.font.variant(pen.previous_character, character) {
                    let width = |glyph| face.font.advance(glyph, self.size).clamp(0.0, 8192.0);
                    pen.x = (pen.x + width(variant) - width(*glyph)).clamp(pen.previous_x, 1_000_000.0);
                    *glyph = variant;
                }
            }
            // A selector only belongs to the character right before it.
            pen.previous_character = character;
            return pen.x.round() as i32;
        }
        let character = self.shown(character);
        pen.previous_character = character;
        if let Some(face) = self.face(character) {
            let id = face.font.glyph_index(character);
            if let Some((before, glyph)) = &pen.previous {
                if Arc::ptr_eq(before, &face) {
                    pen.x = (pen.x + face.font.kerning(*glyph, id, self.size))
                        .clamp(pen.previous_x, 1_000_000.0);
                }
            }
            pen.previous_x = pen.x;
            pen.x += face.font.advance(id, self.size).clamp(0.0, 8192.0);
            pen.previous = Some((face, id));
        } else {
            pen.x += (GLYPH_ADVANCE * self.scale) as f32;
            pen.previous = None;
        }
        pen.x = pen.x.min(1_000_000.0);
        pen.x.round() as i32
    }

    /// Keep spacing separate from the font pen, including its fractional kern.
    pub(crate) fn advance_pen_spaced(&self, pen: &mut Pen, character: char, spacing: i32) -> i32 {
        let width = self.advance_pen(pen, character);
        if spacing == 0 && pen.word_spacing_offset == 0.0 { return width; }
        if spacing != 0 && is_word_separator(character) && self.face(character).is_none_or(|face| {
            face.font.advance(face.font.glyph_index(character), self.size) > 0.0
        }) {
            pen.word_spacing_offset = (pen.word_spacing_offset + spacing as f32).clamp(-1_000_000.0, 1_000_000.0);
        }
        (pen.x + pen.word_spacing_offset).clamp(-1_000_000.0, 1_000_000.0).round() as i32
    }

    /// Add spacing between admitted horizontal units, keeping font kerning separate.
    pub(crate) fn advance_pen_letter_spaced(&self, pen: &mut Pen, character: char, word: i32, letter: i32) -> i32 {
        let width = self.advance_pen_spaced(pen, character, word);
        let unit = letter_unit(character);
        if pen.previous_letter_unit && unit {
            pen.letter_spacing_offset = pen.letter_spacing_offset.saturating_add(letter).clamp(-1_000_000, 1_000_000);
        }
        pen.previous_letter_unit = unit;
        width.saturating_add(pen.letter_spacing_offset).clamp(-1_000_000, 1_000_000)
    }

    pub(crate) fn measure_word_spaced(&self, text: &str, spacing: i32) -> i32 {
        if spacing == 0 { return self.measure(text); }
        let mut pen = Pen::default();
        let mut width = 0;
        for character in text.chars().take(MAX_SHAPED_CHARACTERS) {
            width = self.advance_pen_spaced(&mut pen, character, spacing);
        }
        width
    }

    pub fn measure(&self, text: &str) -> i32 {
        let mut pen = Pen::default();
        for character in text.chars().take(MAX_SHAPED_CHARACTERS) {
            self.advance_pen(&mut pen, character);
        }
        pen.x.round() as i32
    }

    pub fn shape(&self, text: &str) -> Shape {
        let (mut ascent, mut descent) = self.metrics();
        let mut glyphs: Vec<Glyph> = Vec::new();
        let mut positions = vec![0];
        let mut x = 0.0f32;
        for character in text.chars().take(MAX_SHAPED_CHARACTERS) {
            if unseen(character) {
                // The glyph before it can change its form. This one only has
                // places for the caret.
                let mut own = Glyph { face: None, id: 0, character, x, advance: 0.0, bold: false, shear: 0.0 };
                if let Some(last) = glyphs.last_mut() {
                    let base = self.shown(last.character);
                    if let Some((face, variant)) = last.face.as_ref().and_then(|face| Some((face, face.font.variant(base, character)?))) {
                        last.advance = face.font.advance(variant, self.size).clamp(0.0, 8192.0);
                        last.id = variant;
                        x = (last.x + last.advance).min(1_000_000.0);
                        *positions.last_mut().unwrap() = x.round() as i32;
                    }
                    own = Glyph { face: last.face.clone(), id: last.id, x, ..own };
                }
                glyphs.push(own);
                positions.push(x.round() as i32);
                continue;
            }
            let shown = self.shown(character);
            let face = self.face(shown);
            let id = face
                .as_ref()
                .map_or(0, |face| face.font.glyph_index(shown));
            let hidden = glyphs.iter().rev().take_while(|glyph| unseen(glyph.character)).count();
            let place = glyphs.len() - hidden;
            if let (Some(face), Some(previous)) = (&face, place.checked_sub(1).map(|at| &glyphs[at])) {
                if previous
                    .face
                    .as_ref()
                    .is_some_and(|before| Arc::ptr_eq(before, face))
                {
                    // Caret positions stay monotonic even for hostile kern tables.
                    x = (x + face.font.kerning(previous.id, id, self.size))
                        .clamp(previous.x, 1_000_000.0);
                    // Characters without a picture stay between the two.
                    positions[place..].fill(x.round() as i32);
                    glyphs[place..].iter_mut().for_each(|glyph| glyph.x = x);
                }
            }
            let advance = if let Some(face) = &face {
                let metrics = face.metrics(self.size);
                ascent = ascent.max(metrics.ascent.ceil() as i32);
                descent = descent.max(metrics.descent.ceil() as i32);
                face.font.advance(id, self.size).clamp(0.0, 8192.0)
            } else {
                ascent = ascent.max(GLYPH_HEIGHT * self.scale);
                descent = descent.max(2 * self.scale);
                (GLYPH_ADVANCE * self.scale) as f32
            };
            let bold = face.as_ref().map_or_else(|| self.wanted.embolden(400), |face| face.embolden(&self.wanted));
            let shear = face.as_ref().map_or_else(|| self.wanted.shear(Slant::UPRIGHT), |face| face.shear(&self.wanted));
            glyphs.push(Glyph {
                face,
                id,
                character,
                x,
                advance,
                bold,
                shear,
            });
            x = (x + advance).min(1_000_000.0);
            positions.push(x.round() as i32);
        }
        Shape {
            glyphs,
            positions,
            size: self.size,
            scale: self.scale,
            ascent,
            descent,
            non_monotonic: false,
        }
    }

    pub fn fit(&self, text: &str, pixels: i32) -> String {
        let shape = self.shape(text);
        if shape.width() <= pixels {
            return text.to_owned();
        }
        let suffix = "...";
        let allowance = (pixels - self.measure(suffix)).max(0);
        let mut count = shape.fitting_count(0, allowance);
        if pixels < self.measure(suffix) {
            return text
                .chars()
                .take(shape.fitting_count(0, pixels.max(0)))
                .collect();
        }
        // Joining a prefix and an ellipsis introduces a new kerning pair.
        // Reuse the measured prefix pen rather than repeatedly reshaping it.
        while count > 0 {
            let glyph = &shape.glyphs[count - 1];
            let mut pen = Pen {
                x: (glyph.x + glyph.advance).min(1_000_000.0),
                previous_x: glyph.x,
                previous: glyph.face.as_ref().map(|face| (face.clone(), glyph.id)),
                previous_character: glyph.character,
                word_spacing_offset: 0.0,
                letter_spacing_offset: 0,
                previous_letter_unit: false,
            };
            for character in suffix.chars() {
                self.advance_pen(&mut pen, character);
            }
            if pen.x.round() as i32 <= pixels {
                break;
            }
            count -= 1;
        }
        text.chars().take(count).chain(suffix.chars()).collect()
    }
}

// Existing printable ASCII and Latin-1 glyphs (except soft hyphen), and four curly
// quotation glyphs below are independent horizontal typographic units.
// Do not infer grapheme or cursive boundaries from arbitrary Unicode scalars.
pub(crate) fn letter_unit(character: char) -> bool {
    character.is_ascii_graphic() || character == ' '
        || matches!(character, '\u{a0}'..='\u{ac}' | '\u{ae}'..='\u{ff}'
            | '\u{2018}' | '\u{2019}' | '\u{201c}' | '\u{201d}')
}

impl Shape {
    pub(crate) fn with_letter_spacing(mut self, spacing: i32) -> Self {
        if spacing == 0 { return self; }
        let mut offset = 0i32;
        let mut previous = false;
        for (index, glyph) in self.glyphs.iter_mut().enumerate() {
            let unit = letter_unit(glyph.character);
            if previous && unit { offset = offset.saturating_add(spacing).clamp(-1_000_000, 1_000_000); }
            glyph.x = (glyph.x + offset as f32).clamp(-1_000_000.0, 1_000_000.0);
            self.positions[index] = self.positions[index].saturating_add(offset).clamp(-1_000_000, 1_000_000);
            previous = unit;
        }
        if let Some(last) = self.positions.last_mut() { *last = last.saturating_add(offset).clamp(-1_000_000, 1_000_000); }
        self.non_monotonic = self.positions.windows(2).any(|pair| pair[1] < pair[0]);
        self
    }

    /// Preserve original font positions and add spacing only after advancing spaces.
    pub(crate) fn with_word_spacing(mut self, spacing: i32) -> Self {
        if spacing == 0 { return self; }
        let mut offset = 0i32;
        for (index, glyph) in self.glyphs.iter_mut().enumerate() {
            glyph.x = (glyph.x + offset as f32).clamp(-1_000_000.0, 1_000_000.0);
            self.positions[index] = self.positions[index].saturating_add(offset).clamp(-1_000_000, 1_000_000);
            if is_word_separator(glyph.character) && glyph.advance > 0.0 {
                glyph.advance += spacing as f32;
                offset = offset.saturating_add(spacing).clamp(-1_000_000, 1_000_000);
            }
        }
        if let Some(last) = self.positions.last_mut() { *last = last.saturating_add(offset).clamp(-1_000_000, 1_000_000); }
        self.non_monotonic = self.positions.windows(2).any(|pair| pair[1] < pair[0]);
        self
    }

    /// The existing bitmap glyphs also use shaped positions when spaces move.
    pub(crate) fn bitmap_word_spaced(text: &str, scale: i32, spacing: i32, bold: bool, italic: bool) -> Self {
        let mut glyphs = Vec::new();
        let mut positions = vec![0];
        let advance = (GLYPH_ADVANCE * scale) as f32;
        let mut x = 0.0f32;
        for character in text.chars().take(MAX_SHAPED_CHARACTERS) {
            glyphs.push(Glyph { face: None, id: 0, character, x, advance, bold, shear: if italic { 0.2 } else { 0.0 } });
            x = (x + advance).min(1_000_000.0);
            positions.push(x.round() as i32);
        }
        Self { glyphs, positions, size: (8 * scale) as f32, scale,
            ascent: GLYPH_HEIGHT * scale, descent: 2 * scale, non_monotonic: false }.with_word_spacing(spacing)
    }

    /// Conservative actual ink, including synthetic bold/italic and the
    /// existing bitmap fallback if a later glyph cache access is unavailable.
    /// Called only by opacity paint preflight after admitting glyph visits.
    pub(crate) fn paint_bounds(&self) -> crate::paint::ClipRect {
        use crate::paint::ClipRect;
        let mut bounds = ClipRect::new(0, 0, self.width(), self.height());
        let mut include = |rect: ClipRect| {
            if rect.left < rect.right && rect.top < rect.bottom {
                bounds.left = bounds.left.min(rect.left);
                bounds.top = bounds.top.min(rect.top);
                bounds.right = bounds.right.max(rect.right);
                bounds.bottom = bounds.bottom.max(rect.bottom);
            }
        };
        for glyph in self.glyphs.iter().filter(|glyph| !unseen(glyph.character)) {
            let origin = glyph.x.round() as i32;
            if let Some(face) = &glyph.face {
                if let Ok(bitmap) = face.glyph(glyph.id, self.size) {
                    let slant = |row: i32| (-row as f32 * glyph.shear).round() as i32;
                    let first = slant(bitmap.top);
                    let last = slant(bitmap.top.saturating_add(bitmap.height.saturating_sub(1) as i32));
                    include(ClipRect::new(
                        origin.saturating_add(bitmap.left).saturating_add(first.min(last)),
                        self.ascent.saturating_add(bitmap.top),
                        (bitmap.width as i32).saturating_add(first.abs_diff(last) as i32).saturating_add(i32::from(glyph.bold)),
                        bitmap.height as i32,
                    ));
                }
            }
            include(ClipRect::new(origin, self.ascent - GLYPH_HEIGHT * self.scale,
                (crate::paint::GLYPH_WIDTH + if glyph.shear != 0.0 { 2 } else { 0 }) * self.scale + i32::from(glyph.bold),
                GLYPH_HEIGHT * self.scale));
        }
        bounds
    }

    /// Caret positions for text that a picture draws. There is nothing to paint.
    pub(crate) fn placed(characters: usize, width: i32, ascent: i32, descent: i32) -> Self {
        let step = |index: usize| (i64::from(width.max(0)) * index as i64 / characters.max(1) as i64) as i32;
        Self { glyphs: Vec::new(), positions: (0..=characters).map(step).collect(), size: 1.0, scale: 1, ascent, descent, non_monotonic: false }
    }

    pub fn width(&self) -> i32 {
        self.positions.last().copied().unwrap_or(0)
    }
    pub fn height(&self) -> i32 {
        self.ascent + self.descent
    }
    pub fn len(&self) -> usize {
        self.glyphs.len()
    }
    pub fn x(&self, index: usize) -> i32 {
        self.positions
            .get(index)
            .copied()
            .unwrap_or_else(|| self.width())
    }
    pub fn fitting_count(&self, start: usize, pixels: i32) -> usize {
        let start = start.min(self.len());
        let origin = self.glyphs.get(start).map_or(0.0, |glyph| glyph.x);
        // A line break removes kerning with the following character. Caret
        // positions include that adjustment and cannot measure a standalone
        // substring, e.g. the A in AV when V moves to the next line.
        self.glyphs[start..]
            .iter()
            .take_while(|glyph| (glyph.x + glyph.advance - origin).round() as i32 <= pixels.max(0))
            .count()
    }
    pub fn hit(&self, x: i32) -> usize {
        if self.non_monotonic {
            // Signed spacing can move a later caret behind an earlier one.
            let (mut best, mut distance) = (0, i64::MAX);
            for (index, &position) in self.positions.iter().enumerate() {
                let next = (i64::from(x) - i64::from(position)).abs();
                if next <= distance { best = index; distance = next; }
            }
            return best;
        }
        self.positions
            .windows(2)
            .take_while(|pair| x >= pair[0] + (pair[1] - pair[0]) / 2)
            .count()
    }
    pub fn draw(&self, canvas: &mut Canvas, x: i32, y: i32, color: u32) {
        self.draw_range(canvas, x, y, color, 0, self.len());
    }
    pub fn draw_range(
        &self,
        canvas: &mut Canvas,
        x: i32,
        y: i32,
        color: u32,
        start: usize,
        end: usize,
    ) {
        let clip = canvas.clip();
        for glyph in self.glyphs.iter().take(end).skip(start).filter(|glyph| !unseen(glyph.character)) {
            let origin = x.saturating_add(glyph.x.round() as i32);
            if let Some(face) = &glyph.face {
                if let Ok(bitmap) = face.glyph(glyph.id, self.size) {
                    let top = y.saturating_add(self.ascent).saturating_add(bitmap.top);
                    let first = clip.top.saturating_sub(top).max(0) as usize;
                    let last = (clip.bottom.saturating_sub(top).max(0) as usize).min(bitmap.height);
                    for row in first..last {
                        let baseline_y = bitmap.top + row as i32;
                        let slant = (-baseline_y as f32 * glyph.shear).round() as i32;
                        let left = origin.saturating_add(bitmap.left).saturating_add(slant);
                        let first_col = clip
                            .left
                            .saturating_sub(left)
                            .saturating_sub(i32::from(glyph.bold))
                            .max(0) as usize;
                        let last_col =
                            (clip.right.saturating_sub(left).max(0) as usize).min(bitmap.width);
                        for col in first_col..last_col {
                            let alpha = bitmap.coverage[row * bitmap.width + col];
                            if alpha == 0 {
                                continue;
                            }
                            let px = left + col as i32;
                            let py = top + row as i32;
                            canvas.blend_pixel(px, py, color, alpha);
                            if glyph.bold {
                                canvas.blend_pixel(px + 1, py, color, alpha);
                            }
                        }
                    }
                    continue;
                }
            }
            // A missing or rejected outline stays visible through the original
            // bitmap fallback; it cannot remove surrounding page text.
            let mut buffer = [0; 4];
            let character = if glyph.character == '\u{a0}' {
                ' '
            } else {
                glyph.character
            };
            let text = character.encode_utf8(&mut buffer);
            let top = y + self.ascent - GLYPH_HEIGHT * self.scale;
            canvas.styled_text(origin, top, text, self.scale, color, glyph.shear != 0.0);
            if glyph.bold {
                canvas.styled_text(origin + 1, top, text, self.scale, color, glyph.shear != 0.0);
            }
        }
    }
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
