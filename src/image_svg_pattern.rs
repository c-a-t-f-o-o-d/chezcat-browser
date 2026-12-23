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
    /// Render a pattern for a shape. None paints nothing.
    pub(super) fn pattern(&mut self, index: usize, matrix: Matrix, bounds: Bounds) -> ImageResult<Option<Brush>> {
        // Attributes and content come from the first template that has them.
        let mut attrs = Attributes::new();
        let mut content = None;
        let mut visited = Vec::new();
        let mut next = Some(index);
        while let Some(at) = next.filter(|at| !visited.contains(at) && visited.len() < 16) {
            visited.push(at);
            let node = &self.nodes[at];
            self.work.tick(node.attrs.len() + node.children.len() + 1)?;
            for (key, value) in &node.attrs {
                if !attrs.iter().any(|(old, _)| old == key) {
                    attrs.push((key.clone(), value.clone()));
                }
            }
            if content.is_none() && !node.children.is_empty() {
                content = Some(at);
            }
            next = match node.attr("href").or_else(|| node.attr("xlink:href")) {
                Some(href) => {
                    let id = crate::svg_reference::fragment(href).ok_or("SVG patterns cannot fetch external references.")?;
                    self.ids.get(id).copied().filter(|&at| self.nodes[at].name == "pattern")
                }
                None => None,
            };
        }
        // A pattern used by its own content paints nothing there.
        let Some(content) = content.filter(|at| !self.active.contains(at) && self.active.len() < MAX_DEPTH) else {
            return Ok(None);
        };
        let pattern = Node { name: "pattern".into(), attrs, children: Vec::new(), parent: None, text: String::new() };
        let object = |key: &str, default: &str| match pattern.attr(key).unwrap_or(default) {
            "objectBoundingBox" => true,
            "userSpaceOnUse" => false,
            _ => default == "objectBoundingBox",
        };
        let object_tile = object("patternUnits", "objectBoundingBox");
        let object_content = object("patternContentUnits", "userSpaceOnUse");
        let view_box = parse_view_box(&pattern)?;
        let units = bounds.units();
        if units.is_none() && (object_tile || object_content && view_box.is_none()) {
            return Ok(None);
        }
        let reference = if object_tile { (1., 1.) } else { self.viewport };
        let read = |key, reference| number_attr(&pattern, key, 0., reference);
        let (mut x, mut y) = (read("x", reference.0)?, read("y", reference.1)?);
        let (mut width, mut height) = (read("width", reference.0)?, read("height", reference.1)?);
        if let Some(Matrix([w, _, _, h, left, top])) = units.filter(|_| object_tile) {
            (x, y) = (left + x * w, top + y * h);
            (width, height) = (width * w, height * h);
        }
        if width <= 0. || height <= 0. || view_box.is_some_and(|[_, _, w, h]| w == 0. || h == 0.) {
            return Ok(None);
        }
        let space = matrix.multiply(transform(pattern.attr("patternTransform"))?)?.multiply(Matrix([1., 0., 0., 1., x, y]))?;
        let Some(inverse) = space.inverse() else {
            return Ok(None);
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
        // The tile is a separate canvas. Its edges clip the content.
        let canvas = (self.width, self.height, self.viewport);
        (self.width, self.height, self.viewport) = (columns as usize, rows as usize, viewport);
        let mut pixels = self.layer()?;
        self.active.push(content);
        let style = self.styles[content].clone();
        for child in self.nodes[content].children.clone() {
            self.element(child, &style, raster, &mut pixels, None)?;
        }
        self.active.pop();
        self.work.layers -= pixels.len();
        let tile = Tile { inverse, size: (width, height), columns: self.width, rows: self.height, pixels };
        (self.width, self.height, self.viewport) = canvas;
        Ok(Some(Brush::Pattern(tile)))
    }
}
