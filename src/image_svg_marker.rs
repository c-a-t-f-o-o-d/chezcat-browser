//! Markers on the vertices of paths, lines and polygons.
//! https://www.w3.org/TR/SVG2/painting.html#Markers
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Vertex {
    point: Point,
    incoming: Option<Point>,
    outgoing: Option<Point>,
}

/// The box of a marker in the space of `port`, and its content in that of `fit`.
pub(super) struct MarkerPlace {
    pub(super) port: Matrix,
    pub(super) fit: Matrix,
    pub(super) size: Point,
    pub(super) viewport: Point,
}

/// Vertices with the exact directions of their neighboring segments.
#[derive(Default)]
pub(super) struct Vertices {
    list: Vec<Vertex>,
    first: usize,
}

fn direction(from: Point, to: Point) -> Option<Point> {
    let (x, y) = (to.0 - from.0, to.1 - from.1);
    let length = x.hypot(y);
    (length > 0. && length.is_finite()).then(|| (x / length, y / length))
}

impl Vertices {
    pub(super) fn points(&self) -> impl Iterator<Item = Point> + '_ { self.list.iter().map(|vertex| vertex.point) }
    pub(super) fn start(&mut self, point: Point) {
        self.first = self.list.len();
        self.list.push(Vertex { point, incoming: None, outgoing: None });
    }
    fn join(&mut self, to: Point, outgoing: Option<Point>, incoming: Option<Point>) {
        let Some(last) = self.list.last_mut() else { return };
        // A zero-length segment continues in the direction that reached it.
        let outgoing = outgoing.or(last.incoming);
        last.outgoing = outgoing;
        self.list.push(Vertex { point: to, incoming: incoming.or(outgoing), outgoing: None });
    }
    pub(super) fn line(&mut self, from: Point, to: Point) {
        let direction = direction(from, to);
        self.join(to, direction, direction);
    }
    pub(super) fn cubic(&mut self, [from, a, b, to]: [Point; 4]) {
        let outgoing = [a, b, to].into_iter().find_map(|point| direction(from, point));
        let incoming = [b, a, from].into_iter().find_map(|point| direction(point, to));
        self.join(to, outgoing, incoming);
    }
    pub(super) fn arc(&mut self, to: Point, (outgoing, incoming): (Point, Point)) {
        self.join(to, direction((0., 0.), outgoing), direction((0., 0.), incoming));
    }
    pub(super) fn close(&mut self) {
        let (Some(&start), Some(&last)) = (self.list.get(self.first), self.list.last()) else { return };
        self.line(last.point, start.point);
        let end = self.list.len() - 1;
        self.list[end].outgoing = start.outgoing;
        self.list[self.first].incoming = self.list[end].incoming;
        // A following segment without a moveto starts at the closing vertex.
        self.first = end;
    }
}

impl Vertex {
    /// The bisector of the neighboring directions, in radians.
    fn angle(self) -> f64 {
        let (x, y) = match (self.incoming, self.outgoing) {
            (Some(a), Some(b)) if (a.0 + b.0).hypot(a.1 + b.1) > 1e-9 => (a.0 + b.0, a.1 + b.1),
            (a, b) => b.or(a).unwrap_or((1., 0.)),
        };
        y.atan2(x)
    }
}

fn angle(text: &str) -> Option<f64> {
    let text = text.trim();
    let number = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let value = presentation::number(number).ok()??;
    Some(match text[number.len()..].to_ascii_lowercase().as_str() {
        "" | "deg" => value.to_radians(),
        "grad" => (value * 0.9).to_radians(),
        "rad" => value,
        "turn" => value * std::f64::consts::TAU,
        _ => return None,
    })
}

/// A marker property value: a local target or none. None is invalid.
/// A resource of another document is never requested and paints no marker.
pub(super) fn reference(text: &str) -> Option<Option<Arc<str>>> {
    if text.eq_ignore_ascii_case("none") {
        return Some(None);
    }
    let (id, rest) = crate::svg_reference::leading_url(text)?;
    rest.is_empty().then(|| (!id.is_empty()).then(|| id.into()))
}

impl Renderer<'_> {
    fn vertices(&mut self, index: usize, style: &Style, matrix: Matrix) -> ImageResult<Vec<Vertex>> {
        let mut vertices = Vertices::default();
        // The caller already built this path within the segment limit.
        let segments = std::mem::take(&mut self.work.segments);
        let node = &self.nodes[index];
        if node.name == "path" {
            trace_path(presentation::path_of(node, style), matrix, &mut self.work, Some(&mut vertices))?;
        } else {
            for contour in shape(node, style, matrix, self.viewport, &mut self.work)? {
                let mut points = contour.points.iter().copied();
                let Some(mut last) = points.next() else { continue };
                vertices.start(last);
                for point in points {
                    vertices.line(last, point);
                    last = point;
                }
                if contour.closed {
                    vertices.close();
                }
            }
        }
        self.work.segments = segments;
        Ok(vertices.list)
    }

    pub(super) fn markers(&mut self, index: usize, style: &Style, matrix: Matrix, bounds: Bounds, pixels: &mut [u32]) -> ImageResult<()> {
        let Some((spots, width)) = self.marker_spots(index, style, matrix)? else { return Ok(()) };
        // Each instance may use the author path limit again. The shared work
        // allowance still bounds repeated markers.
        let segments = self.work.segments;
        self.enter_context(style, matrix, bounds)?;
        for (marker, vertex, start) in spots {
            self.work.tick(1)?;
            self.work.segments = segments;
            self.marker(marker, vertex, start, width, matrix, pixels)?;
        }
        self.contexts.pop();
        Ok(())
    }

    /// The markers of a shape with their vertices in paint order, and the
    /// stroke width that scales them.
    pub(super) fn marker_spots(&mut self, index: usize, style: &Style, matrix: Matrix) -> ImageResult<Option<(Vec<(usize, Vertex, bool)>, f64)>> {
        if !matches!(self.nodes[index].name.as_str(), "path" | "line" | "polyline" | "polygon") {
            return Ok(None);
        }
        let targets = style.markers.each_ref().map(|id| {
            let at = id.as_ref().and_then(|id| self.ids.get(id.as_ref())).copied()?;
            // A marker's own content cannot draw the same marker again.
            (self.nodes[at].name == "marker" && !self.active.contains(&at)).then_some(at)
        });
        if targets.iter().all(Option::is_none) {
            return Ok(None);
        }
        if self.active.len() >= MAX_DEPTH {
            return Err("SVG marker nesting limit reached.".into());
        }
        // Markers follow the width that is painted, which a non-scaling stroke
        // keeps while the element's own space is scaled.
        let mut width = style.width;
        if style.non_scaling_stroke {
            let [a, b, c, d, _, _] = matrix.0;
            let scale = (a * d - b * c).abs().sqrt();
            if scale == 0. {
                return Ok(None);
            }
            width /= scale;
        }
        let vertices = self.vertices(index, style, matrix)?;
        let [start, middle, end] = targets;
        let last = vertices.len().saturating_sub(1);
        let mut spots = Vec::new();
        for (at, vertex) in vertices.into_iter().enumerate() {
            self.work.tick(1)?;
            spots.extend(start.filter(|_| at == 0).map(|marker| (marker, vertex, true)));
            spots.extend(middle.filter(|_| at > 0 && at < last).map(|marker| (marker, vertex, false)));
            spots.extend(end.filter(|_| at == last).map(|marker| (marker, vertex, false)));
        }
        Ok(Some((spots, width)))
    }

    /// Where one marker stands. None is not drawn.
    pub(super) fn marker_place(&self, index: usize, vertex: Vertex, start: bool, stroke: f64, matrix: Matrix) -> ImageResult<Option<MarkerPlace>> {
        let node = &self.nodes[index];
        // A negative size is an error and leaves the initial one.
        let units = self.styles[index].units();
        let size = |key, reference| size_attr(node, key, 3., reference, units);
        let width = size("markerWidth", self.viewport.0)?;
        let height = size("markerHeight", self.viewport.1)?;
        let view_box = parse_view_box(node)?;
        if width <= 0. || height <= 0. || view_box.is_some_and(|[_, _, w, h]| w == 0. || h == 0.) {
            return Ok(None);
        }
        let (fit, viewport) = viewbox(node, view_box, width, height)?;
        let origin = view_box.map_or((0., 0.), |[x, y, _, _]| (x, y));
        let anchor = |key: &str, words: [&str; 3], origin: f64, size: f64| -> ImageResult<f64> {
            let value = node.attr(key).unwrap_or("0").trim();
            match words.iter().position(|word| *word == value) {
                Some(at) => Ok(origin + size * at as f64 / 2.),
                None => number_attr(node, key, 0., size, units),
            }
        };
        let anchor = fit.point((
            anchor("refX", ["left", "center", "right"], origin.0, viewport.0)?,
            anchor("refY", ["top", "center", "bottom"], origin.1, viewport.1)?,
        ));
        let turn = match node.attr("orient").unwrap_or("0").trim() {
            "auto" => vertex.angle(),
            "auto-start-reverse" => vertex.angle() + if start { std::f64::consts::PI } else { 0. },
            value => angle(value).unwrap_or(0.),
        };
        let unit = if node.attr("markerUnits") == Some("userSpaceOnUse") { 1. } else { stroke };
        if unit <= 0. {
            return Ok(None);
        }
        let (sin, cos) = turn.sin_cos();
        let port = matrix
            .multiply(Matrix([cos * unit, sin * unit, -sin * unit, cos * unit, vertex.point.0, vertex.point.1]))?
            .multiply(Matrix([1., 0., 0., 1., -anchor.0, -anchor.1]))?;
        Ok(Some(MarkerPlace { port, fit, size: (width, height), viewport }))
    }

    fn marker(&mut self, index: usize, vertex: Vertex, start: bool, stroke: f64, matrix: Matrix, pixels: &mut [u32]) -> ImageResult<()> {
        let Some(MarkerPlace { port, fit, size, viewport }) = self.marker_place(index, vertex, start, stroke, matrix)? else { return Ok(()) };
        // Content inherits from the marker's own ancestors.
        let style = self.styles[index].clone();
        let children = self.nodes[index].children.clone();
        let outer = std::mem::replace(&mut self.viewport, viewport);
        self.active.push(index);
        if style.overflow_visible {
            for child in children {
                self.element(child, &style, port.multiply(fit)?, pixels, None)?;
            }
        } else {
            self.marker_region(&style, children, port, fit, size, pixels)?;
        }
        self.active.pop();
        self.viewport = outer;
        Ok(())
    }

    /// Paint clipped marker content through a copy of only the pixels that it
    /// can reach. The backdrop stays visible, so blending is not isolated.
    fn marker_region(&mut self, style: &Style, children: Vec<usize>, port: Matrix, fit: Matrix, size: Point, pixels: &mut [u32]) -> ImageResult<()> {
        let corners = [(0., 0.), (size.0, 0.), (size.0, size.1), (0., size.1)];
        let path = vec![Contour { points: corners.to_vec(), closed: true }];
        let Some(area) = bounds(&vec![Contour { points: corners.map(|point| port.point(point)).to_vec(), closed: true }]) else {
            return Ok(());
        };
        let area = self.work.scissor.touched(area);
        if area.is_empty() {
            return Ok(());
        }
        let move_to = Matrix([1., 0., 0., 1., -(area.left as f64), -(area.top as f64)]);
        let backdrop = copied(pixels, area, self.width)?;
        self.work.tick(area.area() / 4 + 1)?;
        let mut region = backdrop.clone();
        let outer = self.enter(area.width(), area.height(), move_to)?;
        let port = move_to.multiply(port)?;
        for child in children {
            self.element(child, style, port.multiply(fit)?, &mut region, None)?;
        }
        let mut clip = Clip::geometry(&path, port, false, &mut self.work)?;
        let inner = Rect::sized(area.width(), area.height());
        restore_outside(&mut clip, inner, self.width, &backdrop, &mut region, &mut self.work)?;
        self.leave(outer);
        self.work.damage.include(area);
        for (row, source) in region.chunks(area.width()).enumerate() {
            let at = (area.top + row) * self.width;
            pixels[at + area.left..at + area.right].copy_from_slice(source);
        }
        Ok(())
    }
}
