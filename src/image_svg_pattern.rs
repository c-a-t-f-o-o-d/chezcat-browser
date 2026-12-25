//! Pattern paint servers rendered once as a tile and sampled with repetition.
//! https://www.w3.org/TR/SVG2/pservers.html#Patterns
use super::*;

const MAX_TILE_SIDE: f64 = 4096.;

pub(super) struct Tile {
    /// Device space to pattern space with the tile's corner at the origin.
    inverse: Matrix,
    size: Point,
    columns: usize,
    rows: usize,
    pixels: Vec<u32>,
}

impl Tile {
    pub(super) fn color(&self, point: Point) -> u32 {
        let point = self.inverse.point(point);
        let locate = |value: f64, size: f64, count: usize| {
            let at = (value / size).rem_euclid(1.) * count as f64 - 0.5;
            // Rounding can land just beside a sample. Keep aligned tiles exact.
            let near = at.round();
            let at = if (at - near).abs() < 1e-6 { near } else { at };
            let low = at.floor();
            let wrap = |value: f64| (value as i64).rem_euclid(count as i64) as usize;
            (wrap(low), wrap(low + 1.), at - low)
        };
        let (x0, x1, fx) = locate(point.0, self.size.0, self.columns);
        let (y0, y1, fy) = locate(point.1, self.size.1, self.rows);
        let at = |x: usize, y: usize| self.pixels[y * self.columns + x];
        if fx == 0. && fy == 0. {
            return at(x0, y0);
        }
        let samples = [
            (at(x0, y0), (1. - fx) * (1. - fy)),
            (at(x1, y0), fx * (1. - fy)),
            (at(x0, y1), (1. - fx) * fy),
            (at(x1, y1), fx * fy),
        ];
        let mut alpha = 0.;
        let mut channels = [0.; 3];
        for (color, weight) in samples {
            let weight = weight * f64::from(color >> 24);
            alpha += weight;
            for (channel, shift) in channels.iter_mut().zip([16, 8, 0]) {
                *channel += weight * f64::from(color >> shift & 255);
            }
        }
        if alpha <= 0. {
            return 0;
        }
        let [r, g, b] = channels.map(|channel| (channel / alpha).round().clamp(0., 255.) as u8);
        super::pixel(r, g, b, alpha.round().clamp(0., 255.) as u8)
    }
}

impl Renderer<'_> {
    /// Render a pattern for a shape. The outer None leaves the fallback of the
    /// paint and the inner one paints nothing.
    pub(super) fn pattern(&mut self, index: usize, matrix: Matrix, bounds: Bounds) -> ImageResult<Option<Option<Brush>>> {
        // Attributes and content come from the first template that has them.
        let mut attrs = Attributes::new();
        let mut content = None;
        let mut placed = None;
        // A reference that is missing, circular or of another kind ends the chain.
        let mut visited = std::collections::HashSet::new();
        let mut next = Some(index);
        while let Some(at) = next.filter(|at| self.nodes[*at].name == "pattern" && !visited.contains(at)) {
            visited.insert(at);
            let node = &self.nodes[at];
            self.work.tick(node.attrs.len() + node.children.len() + 1)?;
            for (key, value) in &node.attrs {
                if !attrs.iter().any(|(old, _)| old == key) {
                    attrs.push((key.clone(), value.clone()));
                }
            }
            // Text and descriptions are no content.
            let content_here = |&child: &usize| !matches!(self.nodes[child].name.as_str(), "#text" | "title" | "desc" | "metadata");
            if content.is_none() && node.children.iter().any(content_here) {
                content = Some(at);
            }
            if placed.is_none() && self.has_transform(at, "patternTransform") {
                placed = Some(at);
            }
            next = self.template(at);
        }
        let Some(content) = content else {
            return Ok(Some(None));
        };
        if self.active.contains(&content) {
            // The reference from a pattern's own content is circular.
            return Ok(None);
        }
        if self.active.len() >= MAX_DEPTH {
            return Err("SVG pattern nesting limit reached.".into());
        }
        let pattern = Node { name: "pattern".into(), attrs, children: Vec::new(), parent: None, text: String::new() };
        let object = |key: &str, default: &str| match pattern.attr(key).unwrap_or(default) {
            "objectBoundingBox" => true,
            "userSpaceOnUse" => false,
            _ => default == "objectBoundingBox",
        };
        let object_tile = object("patternUnits", "objectBoundingBox");
        let object_content = object("patternContentUnits", "userSpaceOnUse");
        let view_box = parse_view_box(&pattern)?;
        let lengths = self.styles[index].units();
        let units = bounds.units();
        if units.is_none() && (object_tile || object_content && view_box.is_none()) {
            // Without a box in both directions the paint has no effect.
            return Ok(None);
        }
        let reference = if object_tile { (1., 1.) } else { self.viewport };
        let read = |key, reference| number_attr(&pattern, key, 0., reference, lengths);
        let (mut x, mut y) = (read("x", reference.0)?, read("y", reference.1)?);
        let (mut width, mut height) = (read("width", reference.0)?, read("height", reference.1)?);
        if let Some(Matrix([w, _, _, h, left, top])) = units.filter(|_| object_tile) {
            (x, y) = (left + x * w, top + y * h);
            (width, height) = (width * w, height * h);
        }
        if width <= 0. || height <= 0. || view_box.is_some_and(|[_, _, w, h]| w == 0. || h == 0.) {
            return Ok(Some(None));
        }
        let size = units.filter(|_| object_tile).map_or(self.viewport, |Matrix([w, _, _, h, _, _])| (w, h));
        let space = matrix.multiply(self.server_transform(placed, "patternTransform", size)?)?.multiply(Matrix([1., 0., 0., 1., x, y]))?;
        let Some(inverse) = space.inverse() else {
            return Ok(Some(None));
        };
        let side = |length: f64, a: f64, b: f64| (length * a.hypot(b)).round().clamp(1., MAX_TILE_SIDE);
        let columns = side(width, space.0[0], space.0[1]);
        let rows = side(height, space.0[2], space.0[3]);
        let (inner, viewport) = if view_box.is_some() {
            viewbox(&pattern, view_box, width, height)?
        } else if let Some(Matrix([w, _, _, h, _, _])) = units.filter(|_| object_content) {
            (Matrix([w, 0., 0., h, 0., 0.]), (1., 1.))
        } else {
            (Matrix::ID, self.viewport)
        };
        let raster = Matrix([columns / width, 0., 0., rows / height, 0., 0.]).multiply(inner)?;
        let (columns, rows) = (columns as usize, rows as usize);
        // The tile is a separate canvas. Its edges clip the content, unless the
        // overflow is visible and other tiles receive it.
        let mut reach = usize::from(self.styles[index].overflow_visible);
        let pixels = loop {
            let count = 2 * reach + 1;
            let size = columns.checked_mul(count).zip(rows.checked_mul(count)).filter(|(w, h)| w.checked_mul(*h).is_some_and(|area| area <= MAX_LAYERS));
            let (width, height) = size.ok_or("SVG pattern overflow limit reached (8 million pixels).")?;
            let place = Matrix([1., 0., 0., 1., (columns * reach) as f64, (rows * reach) as f64]).multiply(raster)?;
            let outer = (self.enter(width, height, Matrix::ID)?, std::mem::replace(&mut self.viewport, viewport));
            let mut pixels = self.layer()?;
            self.active.push(content);
            // The content inherits as if it were in the pattern itself.
            let style = self.styles[index].clone();
            for child in self.nodes[content].children.clone() {
                self.element(child, &style, place, &mut pixels, None)?;
            }
            self.active.pop();
            self.work.layers -= pixels.len();
            let painted = self.leave(outer.0);
            self.viewport = outer.1;
            if reach == 0 {
                break pixels;
            }
            let open = !painted.is_empty() && (painted.left == 0 || painted.top == 0 || painted.right == width || painted.bottom == height);
            if !open {
                break self.overlapped(&pixels, (columns, rows), count)?;
            }
            reach = reach * 2 + 1;
        };
        let tile = Tile { inverse, size: (width, height), columns, rows, pixels };
        Ok(Some(Some(Brush::Pattern(tile))))
    }

    /// One tile with the overflow of its neighbors. Tiles paint from left to
    /// right in rows from top to bottom, so later ones cover earlier ones.
    fn overlapped(&mut self, content: &[u32], (columns, rows): (usize, usize), count: usize) -> ImageResult<Vec<u32>> {
        self.work.tick(content.len() / 2 + 1)?;
        let mut tile = reserved(columns * rows)?;
        tile.resize(columns * rows, 0);
        for row in (0..count).rev() {
            for column in (0..count).rev() {
                for y in 0..rows {
                    let from = (row * rows + y) * columns * count + column * columns;
                    for (pixel, source) in tile[y * columns..].iter_mut().zip(&content[from..from + columns]) {
                        if source >> 24 != 0 {
                            blend(pixel, *source, 1.);
                        }
                    }
                }
            }
        }
        Ok(tile)
    }
}
