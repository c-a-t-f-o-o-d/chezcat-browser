//! Antialiased coverage of paths and clips. Each row costs the edges that
//! cross it and the pixels it paints, not the size of the path or the canvas.
use super::*;

/// Whole pixels from left and top up to right and bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Rect {
    pub(super) left: usize,
    pub(super) top: usize,
    pub(super) right: usize,
    pub(super) bottom: usize,
}

impl Rect {
    pub(super) fn sized(width: usize, height: usize) -> Self {
        Self { left: 0, top: 0, right: width, bottom: height }
    }
    pub(super) fn is_empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }
    pub(super) fn width(self) -> usize {
        self.right.saturating_sub(self.left)
    }
    pub(super) fn height(self) -> usize {
        self.bottom.saturating_sub(self.top)
    }
    pub(super) fn area(self) -> usize {
        self.width() * self.height()
    }
    pub(super) fn intersect(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }
    pub(super) fn include(&mut self, other: Self) {
        if other.is_empty() {
            return;
        }
        if self.is_empty() {
            *self = other;
            return;
        }
        *self = Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        };
    }
    /// The same pixels on a canvas around this one that starts further out.
    pub(super) fn moved(self, x: usize, y: usize) -> Self {
        if self.is_empty() {
            return Self::default();
        }
        Self { left: self.left + x, top: self.top + y, right: self.right + x, bottom: self.bottom + y }
    }
    /// The pixels within this area that a box in device space can touch.
    pub(super) fn touched(self, bounds: Bounds) -> Self {
        let clamp = |value: f64, low: usize, high: usize| value.clamp(low as f64, high.max(low) as f64) as usize;
        Self {
            left: clamp(bounds.left.floor(), self.left, self.right),
            top: clamp(bounds.top.floor(), self.top, self.bottom),
            right: clamp(bounds.right.ceil(), self.left, self.right),
            bottom: clamp(bounds.bottom.ceil(), self.top, self.bottom),
        }
    }
}

struct Edge {
    from: Point,
    to: Point,
}
impl Edge {
    fn top(&self) -> f64 {
        self.from.1.min(self.to.1)
    }
    fn bottom(&self) -> f64 {
        self.from.1.max(self.to.1)
    }
    fn at(&self, y: f64) -> (f64, i32) {
        let (a, b) = (self.from, self.to);
        (a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1), if b.1 > a.1 { 1 } else { -1 })
    }
}

/// The edges of a path in rows from top to bottom.
pub(super) struct Scan {
    /// Ordered by their upper ends.
    edges: Vec<Edge>,
    next: usize,
    /// Edges that the last line crossed or that start after it.
    active: Vec<usize>,
    line: f64,
    bounds: Option<Bounds>,
    even_odd: bool,
    crosses: Vec<(f64, i32)>,
}

impl Scan {
    fn new(path: &Path, matrix: Matrix, even_odd: bool, work: &mut Work<'_>) -> ImageResult<Self> {
        let mut edges = Vec::new();
        let mut bounds: Option<Bounds> = None;
        for contour in path {
            let count = contour.points.len();
            if count < 3 {
                continue;
            }
            work.tick(count)?;
            let mut last = matrix.point(contour.points[count - 1]);
            for &point in &contour.points {
                let point = matrix.point(point);
                if !point.0.is_finite() || !point.1.is_finite() {
                    return Err("Nonfinite transformed SVG path.".into());
                }
                let here = Bounds { left: point.0, top: point.1, right: point.0, bottom: point.1 };
                match &mut bounds {
                    Some(bounds) => bounds.include(here),
                    None => bounds = Some(here),
                }
                let edge = Edge { from: last, to: point };
                if edge.from.1 != edge.to.1 {
                    edges.push(edge);
                }
                last = point;
            }
        }
        work.tick(edges.len() * (edges.len().max(1).ilog2() as usize / 4 + 1))?;
        edges.sort_by(|a, b| a.top().total_cmp(&b.top()));
        Ok(Self { edges, next: 0, active: Vec::new(), line: f64::NEG_INFINITY, bounds, even_odd, crosses: Vec::new() })
    }

    /// Report the filled spans of one line from left to right.
    fn spans(&mut self, y: f64, work: &mut Work<'_>, mut span: impl FnMut(f64, f64)) -> ImageResult<()> {
        if y < self.line {
            (self.next, self.line) = (0, f64::NEG_INFINITY);
            self.active.clear();
        }
        self.line = y;
        let first = self.next;
        while self.edges.get(self.next).is_some_and(|edge| edge.top() <= y) {
            self.active.push(self.next);
            self.next += 1;
        }
        work.tick(self.next - first + self.active.len() / 2)?;
        self.crosses.clear();
        let (edges, crosses) = (&self.edges, &mut self.crosses);
        self.active.retain(|&at| {
            let edge = &edges[at];
            let crossed = edge.bottom() > y;
            if crossed {
                crosses.push(edge.at(y));
            }
            crossed
        });
        crosses.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut winding, mut previous) = (0i32, 0.);
        for &(x, delta) in crosses.iter() {
            let inside = if self.even_odd { winding & 1 != 0 } else { winding != 0 };
            if inside && x > previous {
                span(previous, x);
            }
            winding += if self.even_odd { 1 } else { delta };
            previous = x;
        }
        Ok(())
    }
}

/// The covered part of each pixel in one row.
struct Row {
    left: usize,
    right: usize,
    /// Parts of pixels at the ends of spans.
    parts: Vec<f64>,
    /// Changes in the number of samples that cover complete pixels.
    changes: Vec<i32>,
    /// The first and last changed column.
    from: usize,
    to: usize,
}

impl Row {
    fn new(left: usize, right: usize) -> Self {
        let width = right - left;
        Self { left, right, parts: vec![0.; width], changes: vec![0; width], from: width, to: 0 }
    }
    fn add(&mut self, start: f64, end: f64) {
        let start = start.max(self.left as f64) - self.left as f64;
        let end = end.min(self.right as f64) - self.left as f64;
        if start >= end {
            return;
        }
        let (first, last) = (start as usize, end.ceil() as usize);
        self.from = self.from.min(first);
        self.to = self.to.max(last);
        if last - first == 1 {
            self.parts[first] += (end - start) / SAMPLES as f64;
            return;
        }
        self.parts[first] += ((first + 1) as f64 - start) / SAMPLES as f64;
        self.parts[last - 1] += (end - (last - 1) as f64) / SAMPLES as f64;
        self.changes[first + 1] += 1;
        self.changes[last - 1] -= 1;
    }
    /// Report each covered column and forget the row.
    fn finish(&mut self, mut pixel: impl FnMut(usize, f64)) {
        let mut full = 0;
        for at in self.from..self.to {
            full += self.changes[at];
            let amount = self.parts[at] + f64::from(full) / SAMPLES as f64;
            (self.parts[at], self.changes[at]) = (0., 0);
            if amount > 0. {
                pixel(self.left + at, amount.min(1.));
            }
        }
        (self.from, self.to) = (self.right - self.left, 0);
    }
}

fn samples(y: usize) -> impl Iterator<Item = f64> {
    (0..SAMPLES).map(move |sample| y as f64 + (sample as f64 + 0.5) / SAMPLES as f64)
}

/// Paint a path within the scissor of the current canvas.
#[allow(clippy::too_many_arguments)]
pub(super) fn fill(path: &Path, matrix: Matrix, even_odd: bool, paint: &Brush, alpha: f64, width: usize, pixels: &mut [u32], work: &mut Work<'_>) -> ImageResult<()> {
    if alpha == 0. {
        return Ok(());
    }
    let mut scan = Scan::new(path, matrix, even_odd, work)?;
    let Some(bounds) = scan.bounds else { return Ok(()) };
    let area = work.scissor.touched(bounds);
    if area.is_empty() {
        return Ok(());
    }
    work.damage.include(area);
    let solid = if let Brush::Solid(color) = paint { Some(*color) } else { None };
    let opaque = solid.filter(|color| color >> 24 == 255 && alpha >= 1.);
    let mut row = Row::new(area.left, area.right);
    for y in area.top..area.bottom {
        for line in samples(y) {
            scan.spans(line, work, |start, end| row.add(start, end))?;
        }
        let covered = row.to.saturating_sub(row.from);
        work.tick(if solid.is_some() { covered / 4 } else { covered } + 1)?;
        let pixels = &mut pixels[y * width..(y + 1) * width];
        row.finish(|x, amount| match opaque {
            Some(color) if amount >= 1. => pixels[x] = color,
            _ => {
                let color = solid.unwrap_or_else(|| paint.color((x as f64 + 0.5, y as f64 + 0.5)));
                blend(&mut pixels[x], color, amount * alpha);
            }
        });
    }
    Ok(())
}

// A clip is a union of child silhouettes, intersected with any referenced clip.
// Combining scanline intervals BEFORE antialiasing is important: painting white
// shapes into an alpha image would give incorrect coverage along shared edges.
pub(super) enum Clip {
    Empty,
    Shape(Scan),
    Union(Vec<Clip>),
    Intersection(Box<Clip>, Box<Clip>),
}

impl Clip {
    pub(super) fn geometry(path: &Path, matrix: Matrix, even_odd: bool, work: &mut Work<'_>) -> ImageResult<Self> {
        Ok(Self::Shape(Scan::new(path, matrix, even_odd, work)?))
    }

    pub(super) fn intersect(self, other: Self) -> Self {
        Self::Intersection(Box::new(self), Box::new(other))
    }

    /// A box around everything that the clip shows.
    pub(super) fn bounds(&self) -> Option<Bounds> {
        match self {
            Self::Empty => None,
            Self::Shape(scan) => scan.bounds,
            Self::Union(children) => children.iter().filter_map(Self::bounds).reduce(|mut all, next| {
                all.include(next);
                all
            }),
            Self::Intersection(a, b) => {
                let (a, b) = (a.bounds()?, b.bounds()?);
                let both = Bounds { left: a.left.max(b.left), top: a.top.max(b.top), right: a.right.min(b.right), bottom: a.bottom.min(b.bottom) };
                (both.left <= both.right && both.top <= both.bottom).then_some(both)
            }
        }
    }

    /// Whether the clip shows a point.
    pub(super) fn contains(&self, (x, y): Point) -> bool {
        match self {
            Self::Empty => false,
            Self::Shape(scan) => {
                if !scan.bounds.is_some_and(|b| x >= b.left && x < b.right && y >= b.top && y < b.bottom) {
                    return false;
                }
                let above = scan.edges.partition_point(|edge| edge.top() <= y);
                let (mut winding, mut count) = (0, 0);
                for edge in scan.edges[..above].iter().filter(|edge| edge.bottom() > y) {
                    let (at, delta) = edge.at(y);
                    if at <= x {
                        winding += delta;
                        count += 1;
                    }
                }
                if scan.even_odd { count % 2 != 0 } else { winding != 0 }
            }
            Self::Union(children) => children.iter().any(|child| child.contains((x, y))),
            Self::Intersection(a, b) => a.contains((x, y)) && b.contains((x, y)),
        }
    }

    /// How many edges the clip holds.
    pub(super) fn edges(&self) -> usize {
        match self {
            Self::Empty => 0,
            Self::Shape(scan) => scan.edges.len(),
            Self::Union(children) => children.iter().map(Self::edges).sum(),
            Self::Intersection(a, b) => a.edges() + b.edges(),
        }
    }

    /// Whether the clip is a box whose sides lie between pixels.
    pub(super) fn aligned(&self) -> bool {
        let Self::Shape(Scan { edges, bounds: Some(bounds), .. }) = self else { return false };
        let whole = |value: f64| (value - value.round()).abs() < 1e-9;
        edges.len() == 2
            && edges.iter().all(|edge| edge.from.0 == edge.to.0)
            && [bounds.left, bounds.top, bounds.right, bounds.bottom].into_iter().all(whole)
    }

    /// Move the clip onto a canvas that starts at another pixel.
    pub(super) fn shift(&mut self, x: f64, y: f64) {
        match self {
            Self::Empty => {}
            Self::Shape(scan) => {
                for edge in &mut scan.edges {
                    for point in [&mut edge.from, &mut edge.to] {
                        *point = (point.0 - x, point.1 - y);
                    }
                }
                if let Some(bounds) = &mut scan.bounds {
                    *bounds = Bounds { left: bounds.left - x, top: bounds.top - y, right: bounds.right - x, bottom: bounds.bottom - y };
                }
            }
            Self::Union(children) => children.iter_mut().for_each(|child| child.shift(x, y)),
            Self::Intersection(a, b) => {
                a.shift(x, y);
                b.shift(x, y);
            }
        }
    }

    fn intervals(&mut self, y: f64, work: &mut Work<'_>) -> ImageResult<Vec<(f64, f64)>> {
        work.tick(1)?;
        let mut out = Vec::new();
        match self {
            Self::Empty => {}
            Self::Shape(scan) => {
                if scan.bounds.is_some_and(|bounds| y >= bounds.top && y < bounds.bottom) {
                    scan.spans(y, work, |start, end| out.push((start, end)))?;
                }
            }
            Self::Union(children) => {
                let mut intervals = Vec::new();
                for child in children {
                    intervals.extend(child.intervals(y, work)?);
                }
                work.tick(intervals.len())?;
                intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
                for (left, right) in intervals {
                    if let Some(last) = out.last_mut().filter(|last: &&mut (f64, f64)| last.1 >= left) {
                        last.1 = last.1.max(right);
                    } else {
                        out.push((left, right));
                    }
                }
            }
            Self::Intersection(left, right) => {
                let a = left.intervals(y, work)?;
                let b = right.intervals(y, work)?;
                work.tick(a.len() + b.len())?;
                let (mut i, mut j) = (0, 0);
                while i < a.len() && j < b.len() {
                    let start = a[i].0.max(b[j].0);
                    let end = a[i].1.min(b[j].1);
                    if end > start {
                        out.push((start, end));
                    }
                    if a[i].1 < b[j].1 {
                        i += 1;
                    } else {
                        j += 1;
                    }
                }
            }
        }
        Ok(out)
    }
}

fn multiply_alpha(color: &mut u32, factor: f64) {
    let alpha = ((*color >> 24) as f64 * factor).round().clamp(0., 255.) as u32;
    *color = if alpha == 0 {
        0
    } else {
        (*color & 0x00ff_ffff) | (alpha << 24)
    };
}

/// Visit an area with the part of each pixel that lies inside the clip.
fn clip_rows(clip: &mut Clip, area: Rect, width: usize, pixels: &mut [u32], work: &mut Work<'_>, mut change: impl FnMut(usize, usize, &mut u32, f64)) -> ImageResult<()> {
    if area.is_empty() {
        return Ok(());
    }
    let mut row = Row::new(area.left, area.right);
    let mut amounts = vec![0.; area.width()];
    for y in area.top..area.bottom {
        for line in samples(y) {
            for (start, end) in clip.intervals(line, work)? {
                row.add(start, end);
            }
        }
        work.tick(area.width() / 2 + 1)?;
        amounts.fill(0.);
        row.finish(|x, amount| amounts[x - area.left] = amount);
        let pixels = &mut pixels[y * width + area.left..y * width + area.right];
        for (x, (pixel, &amount)) in pixels.iter_mut().zip(&amounts).enumerate() {
            change(x, y - area.top, pixel, amount);
        }
    }
    Ok(())
}

pub(super) fn clip_pixels(clip: &mut Clip, area: Rect, width: usize, pixels: &mut [u32], work: &mut Work<'_>) -> ImageResult<()> {
    clip_rows(clip, area, width, pixels, work, |_, _, pixel, amount| {
        if amount < 1. {
            multiply_alpha(pixel, amount);
        }
    })
}

/// Keep painted pixels inside the clip and the original backdrop outside it.
/// The backdrop holds the pixels of the area only.
pub(super) fn restore_outside(clip: &mut Clip, area: Rect, width: usize, backdrop: &[u32], pixels: &mut [u32], work: &mut Work<'_>) -> ImageResult<()> {
    clip_rows(clip, area, width, pixels, work, |x, y, painted, amount| {
        let original = backdrop[y * area.width() + x];
        if *painted != original && amount < 1. {
            *painted = mix(original, *painted, amount);
        }
    })
}

/// Multiply an area by the alpha or luminance of a mask on the same canvas.
/// Decode one sRGB channel.
pub(super) fn linear_light(value: f64) -> f64 {
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

pub(super) fn mask_pixels(mask: &[u32], alpha: bool, linear: bool, area: Rect, width: usize, pixels: &mut [u32], work: &mut Work<'_>) -> ImageResult<()> {
    for y in area.top..area.bottom {
        work.tick(area.width() / 2 + 1)?;
        let row = y * width + area.left..y * width + area.right;
        for (pixel, mask) in pixels[row.clone()].iter_mut().zip(&mask[row]) {
            let luminance = if alpha {
                1.
            } else {
                // CSS Masking 1 / Filter Effects luminanceToAlpha, in the color
                // space that color-interpolation of the mask selects.
                let channel = |shift: u32| {
                    let value = f64::from(mask >> shift & 255) / 255.;
                    if linear { linear_light(value) } else { value }
                };
                0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
            };
            multiply_alpha(pixel, (mask >> 24) as f64 / 255. * luminance);
        }
    }
    Ok(())
}

/// Copy the pixels of an area.
pub(super) fn copied(pixels: &[u32], area: Rect, width: usize) -> ImageResult<Vec<u32>> {
    let mut out = reserved(area.area())?;
    for y in area.top..area.bottom {
        out.extend_from_slice(&pixels[y * width + area.left..y * width + area.right]);
    }
    Ok(out)
}

// Interpolate in premultiplied space so transparent colors carry no weight.
fn mix(from: u32, to: u32, amount: f64) -> u32 {
    let weight = |color: u32, amount: f64| (color >> 24) as f64 * amount;
    let (a, b) = (weight(from, 1. - amount), weight(to, amount));
    let alpha = a + b;
    if alpha.round() == 0. {
        return 0;
    }
    let channel = |shift: u32| {
        let value = (((from >> shift) & 255) as f64 * a + ((to >> shift) & 255) as f64 * b) / alpha;
        (value.round().clamp(0., 255.) as u32) << shift
    };
    ((alpha.round().clamp(0., 255.) as u32) << 24) | channel(16) | channel(8) | channel(0)
}

/// Canvas state around a nested canvas.
pub(super) struct Outer {
    width: usize,
    height: usize,
    scissor: Rect,
    damage: Rect,
    origin: Matrix,
}

impl Renderer<'_> {
    /// Continue on another canvas, which starts without damage. `place` maps
    /// the current canvas to it.
    pub(super) fn enter(&mut self, width: usize, height: usize, place: Matrix) -> ImageResult<Outer> {
        let origin = place.multiply(self.origin)?;
        let outer = Outer { origin: std::mem::replace(&mut self.origin, origin), width: self.width, height: self.height, scissor: self.work.scissor, damage: self.work.damage };
        (self.width, self.height) = (width, height);
        (self.work.scissor, self.work.damage) = (Rect::sized(width, height), Rect::default());
        Ok(outer)
    }
    /// Return to the outer canvas and report the damage of the nested one.
    pub(super) fn leave(&mut self, outer: Outer) -> Rect {
        (self.width, self.height) = (outer.width, outer.height);
        self.work.scissor = outer.scissor;
        self.origin = outer.origin;
        std::mem::replace(&mut self.work.damage, outer.damage)
    }

    /// A transparent canvas of the current size.
    pub(super) fn layer(&mut self) -> ImageResult<Vec<u32>> {
        let count = self.width * self.height;
        self.work.layers = self
            .work
            .layers
            .checked_add(count)
            .filter(|&n| n <= MAX_LAYERS)
            .ok_or("SVG temporary-layer pixel budget reached (opacity, clips and masks).")?;
        if let Some(at) = self.spare.iter().position(|layer| layer.len() == count) {
            self.work.tick(1)?;
            return Ok(self.spare.swap_remove(at));
        }
        self.work.tick(count / 8 + 1)?;
        let mut layer = reserved(count)?;
        layer.resize(count, 0);
        Ok(layer)
    }

    /// Keep a layer for later use. Only the damaged area can hold color.
    pub(super) fn retire(&mut self, mut layer: Vec<u32>, width: usize, damage: Rect) -> ImageResult<()> {
        self.work.layers -= layer.len();
        self.work.tick(damage.area() / 8 + 1)?;
        for y in damage.top..damage.bottom {
            layer[y * width + damage.left..y * width + damage.right].fill(0);
        }
        if self.spare.len() >= 4 {
            self.spare.remove(0);
        }
        self.spare.push(layer);
        Ok(())
    }

    /// Paint an element on a canvas of its own and composite the result.
    pub(super) fn grouped(&mut self, index: usize, style: &Style, matrix: Matrix, pixels: &mut [u32], size: Option<UseSize>) -> ImageResult<()> {
        let bounds = if style.clip.is_some() || style.mask.is_some() { self.object_bounds(index, style, matrix, size)? } else { None };
        let mut clip = match &style.clip {
            Some(id) => self.clip_reference(id, bounds, matrix)?,
            None => None,
        };
        // Nothing outside of the clip can appear.
        let mut area = self.work.scissor;
        if let Some(clip) = &clip {
            area = clip.bounds().map_or(Rect::default(), |bounds| area.touched(bounds));
        }
        if area.is_empty() {
            return Ok(());
        }
        let (left, top) = (area.left as f64, area.top as f64);
        let place = Matrix([1., 0., 0., 1., -left, -top]);
        let matrix = place.multiply(matrix)?;
        let outer = self.enter(area.width(), area.height(), place)?;
        let mut layer = self.layer()?;
        self.body(index, style, matrix, &mut layer, size)?;
        if let Some(clip) = &mut clip {
            clip.shift(left, top);
            clip_pixels(clip, self.work.damage, self.width, &mut layer, &mut self.work)?;
        }
        if let Some(id) = &style.mask {
            self.apply_mask(id, style.mask_mode, bounds, matrix, &mut layer)?;
        }
        let damage = self.leave(outer);
        let target = damage.moved(area.left, area.top);
        for y in damage.top..damage.bottom {
            self.work.tick(damage.width() / 2 + 1)?;
            let from = y * area.width();
            let to = (y + area.top) * self.width;
            for (pixel, &color) in pixels[to + target.left..to + target.right].iter_mut().zip(&layer[from + damage.left..from + damage.right]) {
                if color >> 24 != 0 {
                    style.blend_mode.composite(pixel, color, style.opacity);
                }
            }
        }
        self.work.damage.include(target);
        self.retire(layer, area.width(), damage)
    }
}
