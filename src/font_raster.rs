//! Pictures of outlines, in shades of gray or in plain black.
use super::*;

/// How the pixels of a glyph are filled.
#[derive(Clone, Copy, Debug)]
pub(super) enum Ink {
    /// By the part of the pixel that is inside.
    Gray,
    /// Whole pixels, and which rule brings back lost ones.
    Plain(Option<Dropouts>),
}

/// The rules for strokes so thin that no center of a pixel is inside. Without
/// them only the first two rules of the scan converter count.
/// https://learn.microsoft.com/en-us/typography/opentype/spec/tt_instructions#scantype
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Dropouts {
    /// The pixel nearer to the middle of the stroke, not the one at the left
    /// or below.
    pub middle: bool,
    /// Also the ends of strokes that do not go on in both directions.
    pub stubs: bool,
}

impl Dropouts {
    /// From the operands of `SCANCTRL` and `SCANTYPE`, for a glyph that is
    /// neither turned nor stretched.
    pub fn new([control, kind]: [i32; 2], ppem: i32) -> Option<Self> {
        let bit = |bit: i32| control >> bit & 1 != 0;
        let small = control & 0xff == 0xff || ppem <= control & 0xff;
        let wanted = bit(8) && small;
        let blocked = bit(11) && !small || bit(12) || bit(13);
        if !wanted || blocked { return None; }
        match kind {
            0 | 1 => Some(Self { middle: false, stubs: kind == 0 }),
            4 | 5 => Some(Self { middle: true, stubs: kind == 4 }),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
struct Edge {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}
fn line(edges: &mut Vec<Edge>, a: Point, b: Point) -> Result<()> {
    if edges.len() >= MAX_EDGES {
        return Err("Flattened glyph edges exceed their limit.".into());
    }
    edges.push(Edge {
        x0: a.x,
        y0: a.y,
        x1: b.x,
        y1: b.y,
    });
    Ok(())
}
fn middle(a: Point, b: Point) -> Point {
    Point {
        x: (a.x + b.x) * 0.5,
        y: (a.y + b.y) * 0.5,
        on: true,
    }
}
/// The curve is never farther from its lines than a quarter of the limit here.
fn quadratic(edges: &mut Vec<Edge>, a: Point, b: Point, c: Point, depth: u8) -> Result<()> {
    if depth >= 12 || (a.x - 2.0 * b.x + c.x).abs() + (a.y - 2.0 * b.y + c.y).abs() <= 0.35 {
        return line(edges, a, c);
    }
    let ab = middle(a, b);
    let bc = middle(b, c);
    let split = middle(ab, bc);
    quadratic(edges, a, ab, split, depth + 1)?;
    quadratic(edges, split, bc, c, depth + 1)
}

pub(super) fn draw(mut outline: Outline, scale: [f32; 2], origin: [f32; 2], advance: f32, ink: Ink) -> Result<GlyphBitmap> {
    let empty = || GlyphBitmap {
        left: 0,
        top: 0,
        width: 0,
        height: 0,
        coverage: Vec::new(),
        advance,
        ink: None,
    };
    if outline.points.is_empty() {
        return Ok(empty());
    }
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    );
    for point in &mut outline.points {
        point.x = point.x * scale[0] + origin[0];
        point.y = point.y * -scale[1] + origin[1];
        min_x = min_x.min(point.x);
        min_y = min_y.min(point.y);
        max_x = max_x.max(point.x);
        max_y = max_y.max(point.y);
    }
    if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
        return Err("Invalid scaled glyph coordinates.".into());
    }
    let left = min_x.floor() as i32 - 1;
    let top = min_y.floor() as i32 - 1;
    let width = (max_x.ceil() as i32 - left + 1) as usize;
    let height = (max_y.ceil() as i32 - top + 1) as usize;
    if width > 2048
        || height > 2048
        || width
            .checked_mul(height)
            .is_none_or(|pixels| pixels > MAX_PIXELS)
    {
        return Err("Glyph raster dimensions exceed their limit.".into());
    }
    let mut edges = lines(&outline)?;
    // Level lines have no part in shades, but in the rules for whole pixels.
    if matches!(ink, Ink::Gray) { edges.retain(|edge| edge.y0 != edge.y1); }
    if edges.iter().all(|edge| edge.y0 == edge.y1) {
        return Ok(empty());
    }
    if height * 4 > MAX_SCAN_WORK / edges.len() {
        return Err("Glyph raster work exceeds its limit.".into());
    }
    let coverage = match ink {
        Ink::Gray => shades(&edges, left, top, width, height),
        Ink::Plain(dropouts) => {
            for edge in &mut edges {
                *edge = Edge { x0: edge.x0 - left as f32, x1: edge.x1 - left as f32, y0: edge.y0 - top as f32, y1: edge.y1 - top as f32 };
            }
            whole(&edges, width, height, dropouts)
        }
    };
    Ok(GlyphBitmap {
        left,
        top,
        width,
        height,
        coverage,
        advance,
        ink: None,
    })
}

/// The shades of an outline in a part of the picture. The outline has pixels as
/// its unit, with y downward.
pub(super) fn part(outline: &Outline, left: i32, top: i32, width: usize, height: usize) -> Result<Vec<u8>> {
    let mut edges = lines(outline)?;
    edges.retain(|edge| edge.y0 != edge.y1);
    if height * 4 > MAX_SCAN_WORK / edges.len().max(1) { return Err("Glyph raster work exceeds its limit.".into()); }
    Ok(shades(&edges, left, top, width, height))
}

/// The contours as closed lines.
fn lines(outline: &Outline) -> Result<Vec<Edge>> {
    let mut edges = Vec::new();
    let mut first = 0;
    for &end in &outline.ends {
        let contour = &outline.points[first..=end];
        first = end + 1;
        let a = contour[0];
        let last = contour[contour.len() - 1];
        let start = if a.on {
            a
        } else if last.on {
            last
        } else {
            middle(last, a)
        };
        let mut current = start;
        let mut control: Option<Point> = None;
        for &point in contour {
            if point.on {
                if let Some(off) = control.take() {
                    quadratic(&mut edges, current, off, point, 0)?;
                } else {
                    line(&mut edges, current, point)?;
                }
                current = point;
            } else if let Some(off) = control.replace(point) {
                let implied = middle(off, point);
                quadratic(&mut edges, current, off, implied, 0)?;
                current = implied;
            }
        }
        if let Some(off) = control {
            quadratic(&mut edges, current, off, start, 0)?;
        } else {
            line(&mut edges, current, start)?;
        }
    }
    Ok(edges)
}

/// The part of each pixel that is inside, from four lines through it.
fn shades(edges: &[Edge], left: i32, top: i32, width: usize, height: usize) -> Vec<u8> {
    let mut accumulation = vec![0u16; width * height];
    let mut crossings = Vec::with_capacity(edges.len());
    for row in 0..height {
        for sample in 0..4 {
            let y = top as f32 + row as f32 + (sample as f32 + 0.5) / 4.0;
            spans(edges, y, false, &mut crossings, &mut |previous, x| {
                let from = (previous - left as f32).clamp(0.0, width as f32);
                let to = (x - left as f32).clamp(from, width as f32);
                for column in from.floor() as usize..to.ceil() as usize {
                    let cover = (to.min(column as f32 + 1.0) - from.max(column as f32)).max(0.0);
                    let amount = (cover * 256.0).round() as u16;
                    let pixel = &mut accumulation[row * width + column];
                    *pixel = pixel.saturating_add(amount);
                }
            });
        }
    }
    accumulation
        .into_iter()
        .map(|value| ((u32::from(value) * 255 + 512) / 1024).min(255) as u8)
        .collect()
}

/// The parts of a level line that are inside, and where contours cross it. A
/// point on the line belongs to what is below it, or above it.
fn spans(edges: &[Edge], y: f32, above: bool, crossings: &mut Vec<(f32, i32)>, each: &mut dyn FnMut(f32, f32)) {
    crossings.clear();
    for edge in edges {
        let (low, high) = (edge.y0.min(edge.y1), edge.y0.max(edge.y1));
        if if above { y > low && y <= high } else { y >= low && y < high } {
            let x = edge.x0 + (y - edge.y0) * (edge.x1 - edge.x0) / (edge.y1 - edge.y0);
            crossings.push((x, if edge.y1 > edge.y0 { 1i32 } else { -1i32 }));
        }
    }
    crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut winding = 0;
    let mut previous = 0.0;
    for &(x, direction) in crossings.iter() {
        if winding != 0 { each(previous, x); }
        winding += direction;
        previous = x;
    }
}

/// Pixels whose center is inside or on a contour, and those that the rule for
/// dropouts adds. The picture starts at the origin, with y downward.
fn whole(edges: &[Edge], width: usize, height: usize, dropouts: Option<Dropouts>) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height];
    let mut crossings = Vec::new();
    // The first center at or after a place, and the last one before it.
    let from = |place: f32| (place - 0.5).ceil().max(0.0) as usize;
    let lost = |a: f32, b: f32| (a - 0.5).floor() == (b - 0.5).floor() && (a - 0.5).fract() != 0.0 && a >= 0.5;
    // Lost strokes on lines through the centers, first level and then upright
    // ones, and how often contours cross each piece between two centers.
    let mut strokes: [Vec<(usize, usize, f32)>; 2] = Default::default();
    let mut cuts = [vec![0u16; width * height], vec![0u16; width * height]];
    for row in 0..height {
        let y = row as f32 + 0.5;
        for above in [false, true] {
            spans(edges, y, above, &mut crossings, &mut |a, b| {
                for column in from(a)..((b - 0.5).floor() + 1.0).clamp(0.0, width as f32) as usize { pixels[row * width + column] = 255; }
                if !above && lost(a, b) { strokes[0].push((row, (a - 0.5) as usize, (a + b) / 2.0)); }
            });
            if !above { cut(&crossings, &mut cuts[0], width, |place| row * width + place); }
        }
    }
    let Some(rule) = dropouts else { return pixels };
    let turned: Vec<Edge> = edges.iter().map(|edge| Edge { x0: edge.y0, y0: edge.x0, x1: edge.y1, y1: edge.x1 }).collect();
    for column in 0..width {
        spans(&turned, column as f32 + 0.5, false, &mut crossings, &mut |a, b| {
            if lost(a, b) { strokes[1].push(((a - 0.5) as usize, column, (a + b) / 2.0)); }
        });
        cut(&crossings, &mut cuts[1], height, |place| place * width + column);
    }
    let count = |level: usize, row: Option<usize>, column: Option<usize>| match (row, column) {
        (Some(row), Some(column)) if row < height && column < width => cuts[level][row * width + column],
        _ => 0,
    };
    let mut found = Vec::new();
    for (upright, strokes) in strokes.iter().enumerate() {
        for &(row, column, center) in strokes {
            let (next_row, next_column) = if upright == 1 { (row + 1, column) } else { (row, column + 1) };
            if next_row >= height || next_column >= width || pixels[row * width + column] | pixels[next_row * width + next_column] != 0 { continue; }
            // The stroke goes on when contours cross the other three sides of
            // both squares at this piece.
            let (r, c) = (Some(row), Some(column));
            let sides = if upright == 1 {
                let square = |at: Option<usize>, far: Option<usize>| count(0, r, at) + count(0, Some(row + 1), at) + count(1, r, far);
                [square(column.checked_sub(1), column.checked_sub(1)), square(c, Some(column + 1))]
            } else {
                let square = |at: Option<usize>, far: Option<usize>| count(1, at, c) + count(1, at, Some(column + 1)) + count(0, far, c);
                [square(row.checked_sub(1), row.checked_sub(1)), square(r, Some(row + 1))]
            };
            if !rule.stubs && sides.iter().any(|&count| count < 2) { continue; }
            // Y goes downward here, so that the lower pixel is the next one.
            let place = center - 0.5 - if upright == 1 { row } else { column } as f32;
            let next = if rule.middle { if upright == 1 { place >= 0.5 } else { place > 0.5 } } else { upright == 1 };
            found.push(if next { next_row * width + next_column } else { row * width + column });
        }
    }
    for at in found { pixels[at] = 255; }
    pixels
}

/// Counts the crossings between each two centers of a line.
fn cut(crossings: &[(f32, i32)], cuts: &mut [u16], length: usize, at: impl Fn(usize) -> usize) {
    for &(place, _) in crossings {
        if place >= 0.5 && place < length as f32 - 0.5 {
            let cut = &mut cuts[at((place - 0.5) as usize)];
            *cut = cut.saturating_add(1).min(1000);
        }
    }
}

#[cfg(test)]
#[path = "font_raster_tests.rs"]
mod tests;
