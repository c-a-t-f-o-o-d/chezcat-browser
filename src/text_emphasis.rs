//! Draw the marks at the characters of emphasized text.
//! https://www.w3.org/TR/css-text-decor-4/#emphasis-marks
use super::Shape;
use crate::paint::Canvas;
use crate::javascript::regexp::in_categories;
use std::sync::Arc;

/// Punctuation that has marks like letters, in all its widths.
const SYMBOLS: &[char] = &[
    '#', '%', '\u{2030}', '\u{2031}', '\u{66a}', '\u{609}', '\u{60a}', '&', '\u{204a}', '@', '\u{a7}', '\u{b6}', '\u{204b}', '\u{2053}', '\u{303d}',
    '\u{fe5f}', '\u{fe60}', '\u{fe6a}', '\u{fe6b}', '\u{ff03}', '\u{ff05}', '\u{ff06}', '\u{ff20}',
];

/// Whether a whole character has a mark. A space has none, unless something
/// stands on it, and neither have punctuation and characters without a picture.
/// https://www.w3.org/TR/css-text-decor-4/#text-emphasis-style-property
pub(crate) fn marked(character: &[char]) -> bool {
    let Some(&first) = character.first() else { return false };
    if first.is_ascii_alphanumeric() { return true; }
    if in_categories(first, &["Z"]) { return character[1..].iter().any(|&other| in_categories(other, &["M"])); }
    // Signs at the beginning go with a character of another text.
    !in_categories(first, &["Cc", "Cf", "Cn", "M"]) && (SYMBOLS.contains(&first) || !in_categories(first, &["P"]))
}

/// The marks of one text. Places count from its left upper corner, as if it
/// ran to the right.
#[derive(Clone, Debug)]
pub(crate) struct Marks {
    pub(crate) shape: Arc<Shape>,
    /// The upper side of the room of the marks.
    pub(crate) top: i32,
    pub(crate) middles: Box<[i32]>,
    /// Straight, as 0xAARRGGBB.
    pub(crate) color: u32,
    /// They change with the color of a link.
    pub(crate) linked: bool,
}

impl Marks {
    fn left(&self, middle: i32) -> i32 { middle.saturating_sub(self.shape.width() / 2) }

    /// What they can paint: the left, upper, right and lower side.
    pub(crate) fn bounds(&self) -> [i32; 4] {
        let ink = self.shape.paint_bounds();
        let (first, last) = (self.middles.iter().min().copied().unwrap_or(0), self.middles.iter().max().copied().unwrap_or(0));
        [self.left(first).saturating_add(ink.left.min(0)), self.top.saturating_add(ink.top.min(0)),
            self.left(last).saturating_add(ink.right.max(self.shape.width())), self.top.saturating_add(ink.bottom.max(self.shape.height()))]
    }

    /// Draw them for a text that stands at `at`.
    pub(crate) fn draw(&self, canvas: &mut Canvas, at: [i32; 2], color: u32) {
        let clip = canvas.clip();
        let [near, _, far, _] = self.bounds();
        let reach = far.saturating_sub(near).min(self.shape.width().saturating_mul(4)).max(self.shape.width());
        for &middle in &self.middles {
            let left = at[0].saturating_add(self.left(middle));
            if left.saturating_add(reach) < clip.left || left.saturating_sub(reach) > clip.right { continue; }
            self.shape.draw_faint(canvas, left, at[1].saturating_add(self.top), color & 0xff_ffff, (color >> 24) as u8);
        }
    }
}
