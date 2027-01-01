//! Draw the shadows of text: its picture, moved, widened, blurred and in one
//! color. https://www.w3.org/TR/css-text-decor-4/#text-shadow-property
use crate::paint::{Canvas, ClipRect};

/// One shadow in pixels.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cast {
    /// How far it is to the right and below the text.
    pub(crate) offset: [i32; 2],
    /// The standard deviation of its blur.
    pub(crate) deviation: f32,
    pub(crate) spread: f32,
    /// Straight, as 0xAARRGGBB.
    pub(crate) color: u32,
    /// It changes with the color of a link.
    pub(crate) linked: bool,
    /// It falls into the letters.
    pub(crate) inset: bool,
}

/// The shadows of a text, the upper ones first.
pub(crate) type Casts = std::sync::Arc<[Cast]>;

impl Cast {
    /// How far the blur can be seen.
    fn soft(&self) -> i32 { if self.deviation > 0.0 { (3.0 * self.deviation).ceil() as i32 + 2 } else { 0 } }
    /// How far the shadow goes out of a letter that it has below it.
    fn out(&self) -> i32 { self.soft().saturating_add(self.spread.ceil() as i32) }
}

/// How far shadows behind a text go out at its left, upper, right and lower side.
pub(crate) fn reach(casts: &[Cast]) -> [i32; 4] {
    casts.iter().filter(|cast| !cast.inset).fold([0; 4], |far, cast| {
        let ([x, y], out) = (cast.offset, cast.out());
        [far[0].max(out - x), far[1].max(out - y), far[2].max(out + x), far[3].max(out + y)]
    })
}

/// Everything that a cell holds.
const FULL: u32 = 65_535;
/// A deviation of this many cells is soft enough to be drawn from cells that
/// are larger than pixels, and so is a spread of this many.
const SOFT: f32 = 8.0;
const WIDE: f32 = 256.0;

/// How much of each cell of a part of the page is covered.
struct Field {
    /// The corner of the first cell.
    left: i32,
    top: i32,
    /// The length of a cell.
    cell: i32,
    width: usize,
    height: usize,
    values: Vec<u16>,
}

/// What casts a shadow.
pub(crate) struct Source<'a> {
    /// Where it can paint.
    pub(crate) ink: ClipRect,
    /// Where the page begins, so that a shadow stays the same when it scrolls.
    pub(crate) origin: [i32; 2],
    /// Some of it has colors of its own.
    pub(crate) colored: bool,
    /// Paints it in a color, as if the page began at a point.
    pub(crate) draw: &'a dyn Fn(&mut Canvas, [i32; 2], u32),
    /// Whether the drawing is not wanted any more.
    pub(crate) stop: &'a dyn Fn() -> bool,
}

fn empty(rect: ClipRect) -> bool { rect.right <= rect.left || rect.bottom <= rect.top }
fn grown(rect: ClipRect, by: i32) -> ClipRect {
    ClipRect { left: rect.left.saturating_sub(by), top: rect.top.saturating_sub(by), right: rect.right.saturating_add(by), bottom: rect.bottom.saturating_add(by) }
}
fn moved(rect: ClipRect, [x, y]: [i32; 2]) -> ClipRect {
    ClipRect { left: rect.left.saturating_add(x), top: rect.top.saturating_add(y), right: rect.right.saturating_add(x), bottom: rect.bottom.saturating_add(y) }
}

impl Source<'_> {
    /// The cover of a part of the page, from 0 to 255 for each pixel.
    fn cover(&self, part: ClipRect) -> Option<Vec<u8>> {
        let (width, height) = ((part.right - part.left) as usize, (part.bottom - part.top) as usize);
        let paint = |back: u32| {
            let mut canvas = Canvas::new(width, height);
            if canvas.pixels.len() != width * height { return None; }
            if back != 0 { canvas.pixels.fill(back); }
            (self.draw)(&mut canvas, [part.left, part.top], 0xff_ffff);
            Some(canvas.pixels)
        };
        let dark = paint(0)?;
        if !self.colored { return Some(dark.into_iter().map(|pixel| pixel as u8).collect()); }
        // What a color hides does not depend on the color, so two grounds
        // tell it.
        let light = paint(0xff_ffff)?;
        Some(dark.into_iter().zip(light).map(|(dark, light)| 255 - (light as u8).saturating_sub(dark as u8)).collect())
    }

    /// The cover of a part of the page in cells.
    fn field(&self, part: ClipRect, cell: i32) -> Option<Field> {
        let cells = |length: i32| ((length + cell - 1) / cell) as usize;
        let (width, height) = (cells(part.right - part.left), cells(part.bottom - part.top));
        let mut values = Vec::new();
        values.try_reserve_exact(width.checked_mul(height)?).ok()?;
        values.resize(width * height, 0u16);
        // A few rows at a time, since cells can stand for many pixels.
        let rows = (256 / cell).max(1);
        for first in (0..height as i32).step_by(rows as usize) {
            if (self.stop)() { return None; }
            let strip = ClipRect { top: part.top + first * cell, bottom: (part.top + (first + rows) * cell).min(part.bottom), ..part };
            let inked = strip.intersect(self.ink);
            if empty(inked) { continue; }
            let cover = self.cover(inked)?;
            let across = (inked.right - inked.left) as usize;
            if cell == 1 {
                for (row, line) in cover.chunks_exact(across).enumerate() {
                    let at = (inked.top - part.top) as usize * width + row * width + (inked.left - part.left) as usize;
                    for (value, &covered) in values[at..at + across].iter_mut().zip(line) { *value = u16::from(covered) * 257; }
                }
                continue;
            }
            let mut sums = vec![0u32; rows as usize * width];
            for (row, line) in cover.chunks_exact(across).enumerate() {
                let down = (inked.top - strip.top) as usize + row;
                let sums = &mut sums[down / cell as usize * width..];
                for (column, &covered) in line.iter().enumerate() { sums[((inked.left - part.left) as usize + column) / cell as usize] += u32::from(covered); }
            }
            for (value, sum) in values[first as usize * width..].iter_mut().zip(sums) { *value = (u64::from(sum) * 257 / (cell as u64 * cell as u64)) as u16; }
        }
        Some(Field { left: part.left, top: part.top, cell, width, height, values })
    }
}

impl Field {
    /// Widen what is covered by a distance in cells, with round corners.
    fn widen(&mut self, by: f32) {
        if by <= 0.0 || self.values.is_empty() { return; }
        // The squared distance of each cell to the next one that is covered,
        // first in its column and then in all.
        let far = (self.width + self.height) as f32 * 2.0;
        let mut near = vec![far; self.values.len()];
        for column in 0..self.width {
            let mut pass = |rows: &mut dyn Iterator<Item = usize>| {
                let mut distance = far;
                for row in rows {
                    let at = row * self.width + column;
                    distance = if self.values[at] >= FULL as u16 / 2 { 0.0 } else { distance + 1.0 };
                    near[at] = near[at].min(distance);
                }
            };
            pass(&mut (0..self.height));
            pass(&mut (0..self.height).rev());
        }
        // The lowest of the parabolas over a row is the distance there.
        let mut hull: Vec<(usize, f32)> = Vec::with_capacity(self.width);
        for (near, values) in near.chunks_exact(self.width).zip(self.values.chunks_exact_mut(self.width)) {
            let height = |at: usize| near[at] * near[at];
            hull.clear();
            for column in 0..near.len() {
                if near[column] >= far { continue; }
                let mut from = f32::NEG_INFINITY;
                while let Some(&(last, start)) = hull.last() {
                    let (one, other) = (last as f32, column as f32);
                    from = ((height(column) + other * other) - (height(last) + one * one)) / (2.0 * (other - one));
                    if from > start { break; }
                    hull.pop();
                    from = f32::NEG_INFINITY;
                }
                hull.push((column, from));
            }
            let mut at = 0;
            for (column, value) in values.iter_mut().enumerate() {
                while hull.get(at + 1).is_some_and(|next| next.1 <= column as f32) { at += 1; }
                let Some(&(source, _)) = hull.get(at) else { break };
                let distance = ((source as f32 - column as f32).powi(2) + height(source)).sqrt();
                *value = (*value).max(((by + 1.0 - distance).clamp(0.0, 1.0) * FULL as f32) as u16);
            }
        }
    }

    /// Blur it. What is around it is covered as `around` says.
    fn blur(&mut self, deviation: f32, around: u16) {
        if deviation <= 0.0 || self.values.is_empty() { return; }
        let soft = Soft::new(deviation);
        let mut line = Vec::new();
        for row in self.values.chunks_exact_mut(self.width) { soft.blur(row, around, &mut line); }
        // Columns are blurred as rows of a turned copy.
        let mut turned = vec![0u16; self.values.len()];
        for (row, values) in self.values.chunks_exact(self.width).enumerate() { for (column, &value) in values.iter().enumerate() { turned[column * self.height + row] = value; } }
        for column in turned.chunks_exact_mut(self.height) { soft.blur(column, around, &mut line); }
        for (column, values) in turned.chunks_exact(self.height).enumerate() { for (row, &value) in values.iter().enumerate() { self.values[row * self.width + column] = value; } }
    }

    fn cell_at(&self, column: i32, row: i32, around: u16) -> u32 {
        if column < 0 || row < 0 || column as usize >= self.width || row as usize >= self.height { return u32::from(around); }
        u32::from(self.values[row as usize * self.width + column as usize])
    }

    /// How much of a pixel of the page is covered. Large cells go over into
    /// each other.
    fn at(&self, x: i32, y: i32, around: u16) -> u32 {
        let (x, y) = (x - self.left, y - self.top);
        if self.cell == 1 { return self.cell_at(x, y, around); }
        let place = |at: i32| { let half = 2 * at + 1 - self.cell; (half.div_euclid(2 * self.cell), half.rem_euclid(2 * self.cell) as i64) };
        let ((column, right), (row, down)) = (place(x), place(y));
        let full = 2 * i64::from(self.cell);
        let mix = |row: i32| i64::from(self.cell_at(column, row, around)) * (full - right) + i64::from(self.cell_at(column + 1, row, around)) * right;
        ((mix(row) * (full - down) + mix(row + 1) * down) / (full * full)) as u32
    }
}

/// How a line of cells is blurred.
enum Soft {
    /// The weight of a cell and of those at each side, for small deviations.
    Weights(Vec<u32>),
    /// Three means over as many cells, which come close to larger ones. An
    /// even count has its middle at either side and then a longer mean.
    Means([[usize; 2]; 3]),
}

impl Soft {
    fn new(deviation: f32) -> Self {
        if deviation < 2.0 {
            let side = (3.0 * deviation).ceil() as i32;
            let own: Vec<f32> = (0..=side).map(|at| (-(at * at) as f32 / (2.0 * deviation * deviation)).exp()).collect();
            let all = 2.0 * own.iter().sum::<f32>() - own[0];
            return Self::Weights(own.into_iter().map(|weight| (weight / all * FULL as f32).round() as u32).collect());
        }
        let count = (deviation * 3.0 * std::f32::consts::TAU.sqrt() / 4.0 + 0.5).floor() as usize;
        let half = count / 2;
        Self::Means(if count % 2 == 1 { [[half; 2]; 3] } else { [[half, half - 1], [half - 1, half], [half; 2]] })
    }

    fn blur(&self, line: &mut [u16], around: u16, copy: &mut Vec<u16>) {
        // Nothing changes where all is the same.
        if line.iter().all(|&value| value == around) { return; }
        let at = |copy: &[u16], index: isize| u64::from(usize::try_from(index).ok().and_then(|index| copy.get(index)).copied().unwrap_or(around));
        match self {
            Self::Weights(weights) => {
                copy.clear();
                copy.extend_from_slice(line);
                let all = 2 * weights.iter().sum::<u32>() - weights[0];
                for (index, value) in line.iter_mut().enumerate() {
                    let index = index as isize;
                    let sum: u64 = weights.iter().enumerate().map(|(far, &weight)| {
                        let far = far as isize;
                        u64::from(weight) * if far == 0 { at(copy, index) } else { at(copy, index - far) + at(copy, index + far) }
                    }).sum();
                    *value = ((sum + u64::from(all) / 2) / u64::from(all)) as u16;
                }
            }
            Self::Means(means) => for &[before, behind] in means {
                copy.clear();
                copy.extend_from_slice(line);
                let (before, behind, count) = (before as isize, behind as isize, (before + behind + 1) as u64);
                let mut sum: u64 = (-before..=behind).map(|index| at(copy, index)).sum();
                for (index, value) in line.iter_mut().enumerate() {
                    *value = ((sum + count / 2) / count) as u16;
                    let index = index as isize;
                    sum = sum + at(copy, index + behind + 1) - at(copy, index - before);
                }
            },
        }
    }
}

/// Draw one shadow in the clip of a page. Nothing, if the memory for it is not
/// there or the drawing has to stop.
pub(crate) fn draw(canvas: &mut Canvas, cast: &Cast, color: u32, source: &Source<'_>) -> Option<()> {
    let strength = color >> 24;
    let behind = grown(moved(source.ink, cast.offset), cast.out());
    let clip = canvas.clip().intersect(if cast.inset { source.ink } else { behind });
    if strength == 0 || empty(clip) { return Some(()); }
    let cell = (cast.deviation / SOFT).max(if cast.deviation > 0.0 { cast.spread / WIDE } else { cast.spread / WIDE - 1.0 }).floor().max(1.0) as i32;
    // What can reach the clip.
    let part = grown(moved(clip, cast.offset.map(|offset| -offset)), cast.out() + 2 * cell);
    let part = if cast.inset { part } else { part.intersect(grown(source.ink, cast.out() + 2 * cell)) };
    // The cells have the same places whatever part of the page is drawn.
    let start = |at: i32, origin: i32| at.saturating_sub(at.saturating_sub(origin).rem_euclid(cell));
    let part = ClipRect { left: start(part.left, source.origin[0]), top: start(part.top, source.origin[1]), ..part };
    let mut field = source.field(part, cell)?;
    if cast.inset { for value in &mut field.values { *value = FULL as u16 - *value; } }
    let around = if cast.inset { FULL as u16 } else { 0 };
    field.widen(cast.spread / cell as f32);
    if (source.stop)() { return None; }
    field.blur(cast.deviation / cell as f32, around);
    if (source.stop)() { return None; }
    // A shadow in the letters ends at their edges.
    let letters = if cast.inset { Some(source.cover(clip)?) } else { None };
    let across = (clip.right - clip.left) as usize;
    for y in clip.top..clip.bottom {
        for x in clip.left..clip.right {
            let mut covered = field.at(x - cast.offset[0], y - cast.offset[1], around) * strength / 255;
            if let Some(letters) = &letters { covered = covered * u32::from(letters[(y - clip.top) as usize * across + (x - clip.left) as usize]) / 255; }
            let alpha = (covered + 128) / 257;
            if alpha != 0 { canvas.blend_pixel(x, y, color & 0xff_ffff, alpha as u8); }
        }
    }
    Some(())
}

#[cfg(test)]
#[path = "text_shadow_tests.rs"]
mod tests;
