//! Draw the lines under, over and through text.
//! https://www.w3.org/TR/css-text-decor-4/#line-decoration
use super::Shape;
use crate::css::text_decoration::{Pattern, SkipInk};
use crate::paint::Canvas;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind { Under, Over, Through }

/// A part of a line that goes with one piece of text. Places count from the
/// left upper corner of the text, as if it ran to the right.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TextLine {
    pub(crate) kind: Kind,
    pub(crate) from: i32,
    pub(crate) to: i32,
    /// The upper side of a solid line.
    pub(crate) top: i32,
    pub(crate) thick: i32,
    pub(crate) pattern: Pattern,
    /// Straight, as 0xAARRGGBB.
    pub(crate) color: u32,
    /// The link whose color the line has.
    pub(crate) link: Option<usize>,
    pub(crate) ink: SkipInk,
    /// How far the line has come before this text.
    pub(crate) phase: i32,
}

/// How wide a dash is, and the free part behind it, in thicknesses.
const DASH: [i32; 2] = [3, 2];
/// The length of a wave, and how far it goes to each side, in thicknesses.
const WAVE: [f32; 2] = [6.0, 1.25];

impl TextLine {
    /// The rows that the line has, from the first to the one behind the last.
    /// What a line has more than a solid one goes away from the text.
    pub(crate) fn rows(&self) -> [i32; 2] {
        let more = match self.pattern {
            Pattern::Double => 2 * self.thick,
            Pattern::Wavy => (2.0 * WAVE[1] * self.thick as f32).ceil() as i32,
            _ => 0,
        };
        let before = match self.kind { Kind::Under => 0, Kind::Over => more, Kind::Through => more / 2 };
        [self.top.saturating_sub(before), self.top.saturating_add(self.thick).saturating_add(more - before)]
    }

    /// Draw the part between two places. The letters stand at `at`.
    fn draw(&self, canvas: &mut Canvas, at: [i32; 2], color: u32, [from, to]: [i32; 2]) {
        let [first, last] = self.rows();
        let (alpha, color) = ((color >> 24) as u8, color & 0xff_ffff);
        let solid = |canvas: &mut Canvas, row: i32| canvas.fill_rect_alpha(at[0].saturating_add(from), at[1].saturating_add(row), to - from, self.thick, color, alpha);
        match self.pattern {
            Pattern::Solid => return solid(canvas, first),
            Pattern::Double => { solid(canvas, first); return solid(canvas, last - self.thick); }
            _ => {}
        }
        let clip = canvas.clip();
        let (left, right) = (at[0].saturating_add(from).max(clip.left), at[0].saturating_add(to).min(clip.right));
        let (upper, lower) = (at[1].saturating_add(first).max(clip.top), at[1].saturating_add(last).min(clip.bottom));
        let period = self.period();
        // The same picture comes again and again. Only that of a very thick
        // line is not worth keeping.
        let height = last - first;
        let kept: Option<Vec<u8>> = (period.saturating_mul(height) <= 1 << 16 && right - left > period)
            .then(|| (0..height).flat_map(|row| (0..period).map(move |column| (row, column))).map(|(row, column)| self.coverage(column, row)).collect());
        for y in upper..lower {
            let row = y - at[1] - first;
            for x in left..right {
                let column = (x - at[0]).saturating_add(self.phase).rem_euclid(period);
                let covered = kept.as_ref().map_or_else(|| self.coverage(column, row), |kept| kept[(row * period + column) as usize]);
                if covered != 0 { canvas.blend_pixel(x, y, color, (u32::from(covered) * u32::from(alpha) / 255) as u8); }
            }
        }
    }

    fn period(&self) -> i32 {
        match self.pattern { Pattern::Dotted => 2 * self.thick, Pattern::Dashed => (DASH[0] + DASH[1]) * self.thick, _ => WAVE[0] as i32 * self.thick }.max(1)
    }

    /// How much of a pixel the line covers, in one of its rows and behind the
    /// beginning of a part that comes again.
    fn coverage(&self, column: i32, row: i32) -> u8 {
        let thick = self.thick as f32;
        let inside: Box<dyn Fn(f32, f32) -> bool> = match self.pattern {
            Pattern::Dashed => return if column < DASH[0] * self.thick { 255 } else { 0 },
            // Small dots are squares.
            Pattern::Dotted if self.thick < 3 => return if column < self.thick { 255 } else { 0 },
            Pattern::Dotted => Box::new(|x, y| (x - thick / 2.0).hypot(y - thick / 2.0) <= thick / 2.0),
            _ => {
                let (length, reach) = (WAVE[0] * thick, WAVE[1] * thick);
                let turn = std::f32::consts::TAU / length;
                Box::new(move |x, y| {
                    let (sine, cosine) = (x * turn).sin_cos();
                    // Across the line, and not straight down.
                    let slope = reach * turn * cosine;
                    (y - reach - thick / 2.0 + reach * sine).abs() <= thick / 2.0 * (1.0 + slope * slope).sqrt()
                })
            }
        };
        let hits = (0..16).filter(|at| inside(column as f32 + ((at % 4) as f32 + 0.5) / 4.0, row as f32 + ((at / 4) as f32 + 0.5) / 4.0)).count();
        (hits * 255 / 16) as u8
    }
}

/// The parts of a line that letters leave free. Small rests beside them are
/// left out.
fn free(line: &TextLine, letters: Vec<[i32; 2]>, [from, to]: [i32; 2]) -> Vec<[i32; 2]> {
    let room = line.thick.max(1);
    let mut parts = Vec::new();
    let mut start = from;
    let mut cut = false;
    for [left, right] in letters {
        let (left, right) = (left.saturating_sub(room), right.saturating_add(room));
        if right <= start || left >= to { continue; }
        if left - start > room { parts.push([start, left]); }
        (start, cut) = (start.max(right), true);
    }
    if to - start > if cut { room } else { 0 } { parts.push([start, to]); }
    parts
}

/// Draw the lines of a text that are below its letters, or those above. A
/// part of the text has only its part of them.
pub(crate) fn draw(lines: &[TextLine], shape: Option<&Shape>, canvas: &mut Canvas, at: [i32; 2], above: bool, part: Option<[i32; 2]>, color: impl Fn(&TextLine) -> u32) {
    // An overline covers an underline, whatever order they have.
    for kind in if above { &[Kind::Through][..] } else { &[Kind::Under, Kind::Over] } {
        for line in lines.iter().filter(|line| line.kind == *kind) {
            let range = part.map_or([line.from, line.to], |part| [line.from.max(part[0]), line.to.min(part[1])]);
            if range[0] >= range[1] { continue; }
            let crossed = shape.filter(|_| line.ink != SkipInk::None && line.kind != Kind::Through)
                .map_or_else(Vec::new, |shape| shape.crossed(line.rows(), line.ink == SkipInk::All));
            let color = color(line);
            if crossed.is_empty() { line.draw(canvas, at, color, range); continue; }
            // The rests are the same whatever part is drawn.
            for free in free(line, crossed, [line.from, line.to]) {
                let free = [free[0].max(range[0]), free[1].min(range[1])];
                if free[0] < free[1] { line.draw(canvas, at, color, free); }
            }
        }
    }
}
