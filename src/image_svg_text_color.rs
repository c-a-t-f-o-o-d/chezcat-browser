//! Letters of SVG text that their font has in colors or as pictures.
//! https://www.w3.org/TR/SVG2/text.html
use super::text::{Letter, Outline};
use super::*;
use crate::fonts::Face;

/// Fonts draw their glyphs up to this size. Larger ones are scaled.
const MAX_SIZE: f64 = 512.;

impl Style {
    /// The color that a glyph takes from its text. A gradient or a pattern
    /// cannot be inside a picture. Without a fill there is no picture either,
    /// so that a stroke can still follow the outline.
    pub(super) fn letter_color(&self) -> Option<u32> {
        match self.available(&self.fill) {
            Paint::None | Paint::Unavailable => None,
            Paint::Color(color) => Some(color.resolve(self.color)),
            Paint::Server(..) | Paint::Context(_) => Some(self.color),
        }
    }
}

impl Letter {
    /// The picture of a glyph. `place` leads from the font size, with y
    /// downward, to the space of the text, and `matrix` from there to pixels.
    pub(super) fn of(face: &Face, glyph: u16, outline: &Outline, color: u32, place: Matrix, matrix: Matrix, work: &mut Work<'_>) -> ImageResult<Option<Self>> {
        if !face.font.has_pictures() { return Ok(None); }
        let [a, b, c, d, ..] = matrix.multiply(place)?.0;
        // The larger side decides, so that no part has to grow.
        let size = (a.hypot(b).max(c.hypot(d)).clamp(0.25, MAX_SIZE) * 64.).round() / 64.;
        let text = color & 0xff_ffff;
        let found = face.color_glyph(glyph, size as f32, text).or_else(|| outline.is_empty().then(|| face.font.shades(glyph, size as f32, text)).flatten().map(Arc::new));
        let Some(picture) = found else { return Ok(None) };
        work.tick(picture.pixels.len() / 4 + 16)?;
        let pixel = Matrix([1. / size, 0., 0., 1. / size, f64::from(picture.left) / size, f64::from(picture.top) / size]);
        let bitmap = Arc::new(Bitmap { width: picture.width, height: picture.height, pixels: picture.pixels.clone() });
        Ok(Some(Self { bitmap, place: place.multiply(pixel)? }))
    }
}

impl Renderer<'_> {
    pub(super) fn letter(&mut self, letter: &Letter, style: &Style, matrix: Matrix, pixels: &mut [u32]) -> ImageResult<()> {
        let (width, height) = (letter.bitmap.width, letter.bitmap.height);
        let mut space = matrix.multiply(letter.place)?;
        let [a, b, c, d, e, f] = space.0;
        if width == 0 || height == 0 || space.inverse().is_none() { return Ok(()); }
        // A picture that has the size of its pixels stays sharp.
        let same = |scale: f64, side: usize| (scale - 1.).abs() * (side as f64) < 0.5;
        if b == 0. && c == 0. && same(a, width) && same(d, height) { space = Matrix([1., 0., 0., 1., e.round(), f.round()]); }
        let side = |count: usize, scale: f64| ((count as f64 * scale).round().max(1.) as usize).min(count);
        let (columns, rows) = (side(width, space.0[0].hypot(space.0[1])), side(height, space.0[2].hypot(space.0[3])));
        let bitmap = if (columns, rows) == (width, height) { letter.bitmap.clone() } else { Arc::new(picture::shrink(&letter.bitmap, columns, rows, &mut self.work)?) };
        let Some(inverse) = space.multiply(Matrix([width as f64 / columns as f64, 0., 0., height as f64 / rows as f64, 0., 0.]))?.inverse() else { return Ok(()) };
        let (right, bottom) = (width as f64, height as f64);
        let path = vec![Contour { points: vec![(0., 0.), (right, 0.), (right, bottom), (0., bottom)], closed: true }];
        let brush = Brush::Picture(picture::Picture::new(inverse, bitmap, true));
        fill(&path, space, false, &brush, style.fill_alpha, self.width, pixels, &mut self.work)
    }
}

#[cfg(test)]
#[path = "image_svg_text_color_tests.rs"]
mod tests;
