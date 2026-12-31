//! Letters side by side in the room of one letter of a line that runs down.
//! https://www.w3.org/TR/css-writing-modes-4/#text-combine-upright
use super::*;
use crate::font::GlyphBitmap;

/// Stands beside a digit whose row does not combine, because the row goes on in
/// another element. Unicode keeps both characters free, and nobody sees them.
pub(crate) const APART: char = '\u{fff0}';
/// The same where a line divides the row.
pub(crate) const CUT: char = '\u{fff1}';

impl Combine {
    /// Whether a character can share its room.
    pub(super) fn takes(self, character: char) -> bool {
        match self { Self::None => false, Self::All => true, Self::Digits(_) => character.is_ascii_digit() || matches!(character, APART | CUT) }
    }

    /// The parts of a word that share the room of a letter each.
    pub(crate) fn parts(self, word: &[char]) -> Vec<std::ops::Range<usize>> {
        match self {
            Self::None => Vec::new(),
            Self::All => std::iter::once(0..word.len()).filter(|_| !word.iter().all(|&character| unseen(character))).collect(),
            Self::Digits(most) => {
                let (mut parts, mut at) = (Vec::new(), 0);
                for part in word.chunk_by(|one, other| one.is_ascii_digit() == other.is_ascii_digit()) {
                    let end = at + part.len();
                    let apart = |at: Option<&char>| at.is_some_and(|character| matches!(*character, APART | CUT));
                    if part[0].is_ascii_digit() && part.len() <= usize::from(most) && !apart(at.checked_sub(1).and_then(|at| word.get(at))) && !apart(word.get(end)) { parts.push(at..end); }
                    at = end;
                }
                parts
            }
        }
    }
}

/// Finds out where `letter-spacing` has no place, because the digits before and
/// after it share a room. More digits than can do so get theirs back.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Shared { digits: u8, held: i32 }

impl Shared {
    pub(super) fn room(&mut self, combine: Combine, character: char, room: i32) -> i32 {
        let Combine::Digits(most) = combine else { return room };
        if !character.is_ascii_digit() { *self = Self::default(); return room; }
        self.digits = self.digits.saturating_add(1);
        if self.digits == 1 { return room; }
        if self.digits <= most { self.held = self.held.saturating_add(room); return 0; }
        std::mem::take(&mut self.held).saturating_add(room)
    }
}

/// The usual form of a letter that is as wide as an ideograph.
/// https://www.w3.org/TR/css-writing-modes-4/#text-combine-fullwidth
fn usual_width(character: char) -> char {
    match character {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(character as u32 - 0xfee0).unwrap_or(character),
        '\u{3000}' => ' ',
        '\u{ffe0}' => '\u{a2}', '\u{ffe1}' => '\u{a3}', '\u{ffe2}' => '\u{ac}', '\u{ffe3}' => '\u{af}',
        '\u{ffe4}' => '\u{a6}', '\u{ffe5}' => '\u{a5}', '\u{ffe6}' => '\u{20a9}',
        _ => character,
    }
}

/// A picture with this part of its width.
fn narrowed(bitmap: &GlyphBitmap, part: f32) -> GlyphBitmap {
    let left = (bitmap.left as f32 * part).floor() as i32;
    let right = ((bitmap.left + bitmap.width as i32) as f32 * part).ceil() as i32;
    let width = (right - left).max(0) as usize;
    let mut coverage = vec![0; width * bitmap.height];
    // Each column gathers those that lie in it now.
    let spans: Vec<(usize, usize, f32)> = (0..bitmap.width).flat_map(|column| {
        let start = (bitmap.left + column as i32) as f32 * part - left as f32;
        let end = start + part;
        (start as usize..(end.ceil() as usize).min(width)).map(move |own| (column, own, (end.min(own as f32 + 1.0) - start.max(own as f32)).max(0.0)))
    }).collect();
    let mut sums = vec![0.0f32; width];
    for (row, out) in bitmap.coverage.chunks_exact(bitmap.width.max(1)).zip(coverage.chunks_exact_mut(width.max(1))) {
        sums.fill(0.0);
        for &(column, own, share) in &spans { sums[own] += f32::from(row[column]) * share; }
        for (out, sum) in out.iter_mut().zip(&sums) { *out = sum.round().clamp(0.0, 255.0) as u8; }
    }
    GlyphBitmap { left, top: bitmap.top, width, height: bitmap.height, coverage, advance: bitmap.advance * part, ink: None }
}

impl FontSpec {
    /// The same font with the forms for so many letters in one room.
    fn with_forms(&self, tag: [u8; 4]) -> Self {
        let mut settings = self.settings.as_deref().cloned().unwrap_or_default();
        if let Err(at) = settings.features.binary_search_by_key(&tag, |own| own.0) { settings.features.insert(at, (tag, 1)); }
        self.clone().with_settings(Some(Arc::new(settings)))
    }

    /// The glyphs of a line of its own from left to right, and its width.
    fn composed(&self, text: &str) -> (Vec<Glyph>, f32) {
        let characters: Vec<char> = text.chars().collect();
        let mut parts = vec![(0..characters.len(), 0)];
        if crate::bidi::needed(&characters) {
            let rtl = crate::bidi::begins_right_to_left(&characters);
            parts = crate::text_line::parts(&characters, &crate::bidi::levels(&characters, Some(rtl)), rtl);
            let levels: Vec<u8> = parts.iter().map(|part| part.1).collect();
            parts = crate::bidi::order(&levels).into_iter().map(|at| parts[at].clone()).collect();
        }
        let (mut glyphs, mut x) = (Vec::new(), 0.0);
        for (range, level) in parts {
            let shape = self.clone().with_right_to_left(level % 2 == 1).shape(&characters[range].iter().collect::<String>());
            let places: Vec<f32> = shape.glyphs.iter().map(|glyph| x + shape.pen(glyph)).collect();
            x += if shape.rtl { shape.width() as f32 } else { shape.units.last().map_or(0.0, |last| last.x + last.advance) };
            glyphs.extend(shape.glyphs.into_iter().zip(places).map(|(glyph, x)| Glyph { x, ..glyph }));
        }
        (glyphs, x)
    }

    /// Add letters that share the room of one, and give the place after it.
    pub(super) fn place_combined(&self, shape: &mut Shape, letters: &[char], start: f32) -> f32 {
        let first = shape.units.len();
        for (at, &character) in letters.iter().enumerate() {
            // The room is that of the first one, as with a letter and its marks.
            let (x, advance) = if at == 0 { (start, self.size) } else { (start + self.size, 0.0) };
            shape.units.push(Unit { character, x, advance });
            shape.positions.push((start + self.size).min(1_000_000.0).round() as i32);
        }
        let Some(level) = &self.level else { return start + self.size };
        let units = crate::text_graphemes::starts(letters).count();
        let text: String = letters.iter().map(|&character| if units > 1 { usual_width(character) } else { character }).collect();
        let (mut own, mut wide) = level.composed(&text);
        if wide > self.size {
            // Narrow forms count only if the font has them for every letter.
            let forms = match units { 2 => Some(*b"hwid"), 3 => Some(*b"twid"), 4 => Some(*b"qwid"), _ => None };
            if let Some((other, width)) = forms.map(|tag| level.with_forms(tag).composed(&text)) {
                let all = other.len() == own.len() && other.iter().zip(&own).all(|(new, old)| new.id != old.id);
                if all && width < wide { (own, wide) = (other, width); }
            }
        }
        let narrow = if wide > self.size { self.size / wide } else { 1.0 };
        // The room is in the middle between the upper and the lower side of the
        // text, and the letters are in the middle of the room.
        let metrics = self.primary.metrics(self.size);
        let middle = (metrics.ascent - metrics.descent) / 2.0;
        shape.glyphs.extend(own.into_iter().map(|glyph| Glyph {
            upright: Some([(glyph.x - wide / 2.0) * narrow + middle - self.central() as f32, self.size / 2.0 + middle - glyph.y]),
            first, count: letters.len(), x: start, y: 0.0, narrow, ..glyph
        }));
        start + self.size
    }
}

impl Shape {
    /// Which letters are in the room of the one before them.
    pub(super) fn shared(&self) -> Vec<bool> {
        let mut shared = vec![false; self.units.len()];
        for glyph in self.glyphs.iter().filter(|glyph| glyph.upright.is_some()) {
            let end = (glyph.first + glyph.count).min(shared.len());
            for at in glyph.first + 1..end { shared[at] |= self.units[at].advance == 0.0; }
        }
        shared
    }

    /// The same text without the marks beside digits, which have no width.
    pub(crate) fn without_marks(mut self) -> Self {
        let kept: Vec<bool> = self.units.iter().map(|unit| !matches!(unit.character, APART | CUT)).collect();
        let mut places = vec![0];
        for &kept in &kept { places.push(places[places.len() - 1] + usize::from(kept)); }
        self.glyphs.retain_mut(|glyph| {
            let [first, end] = [glyph.first, glyph.first + glyph.count].map(|at| places[at.min(kept.len())]);
            (glyph.first, glyph.count) = (first, end - first);
            end > first
        });
        let mut own = kept.iter();
        self.units.retain(|_| own.next() == Some(&true));
        let mut own = kept.iter();
        self.positions.retain(|_| own.next() != Some(&false));
        self.places = Default::default();
        self
    }

    /// The picture of a glyph at its size and width.
    pub(super) fn picture(&self, face: &Face, glyph: &Glyph) -> Option<Arc<GlyphBitmap>> {
        let bitmap = face.glyph(glyph.id, self.size * glyph.scale).ok()?;
        Some(if glyph.narrow < 1.0 { Arc::new(narrowed(&bitmap, glyph.narrow)) } else { bitmap })
    }
}

#[cfg(test)]
#[path = "text_combine_tests.rs"]
mod tests;
