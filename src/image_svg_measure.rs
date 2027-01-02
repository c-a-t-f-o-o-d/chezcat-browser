//! What scripts can ask about the geometry of the elements of a drawing.
//! https://www.w3.org/TR/SVG2/types.html#InterfaceSVGGraphicsElement
//! https://www.w3.org/TR/SVG2/types.html#InterfaceSVGGeometryElement
use super::hit::{DrawnSource, View};
use super::text_path::Line;
use super::*;

#[path = "image_svg_path_data.rs"]
mod path_data;

/// Curves are followed as if the drawing or shape had this size in pixels.
const FINE: f64 = 4096.;

/// The parts of an element that its box contains.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct BoxParts {
    pub(crate) fill: bool,
    pub(crate) stroke: bool,
    pub(crate) markers: bool,
    pub(crate) clipped: bool,
}

impl BoxParts {
    pub(crate) const FILL: Self = Self { fill: true, stroke: false, markers: false, clipped: false };
}

/// The parts, and how much finer than the drawing curves are followed.
#[derive(Clone, Copy)]
pub(super) struct Boxes { parts: BoxParts, finer: f64 }

impl Boxes {
    /// Fill and stroke at the precision of the drawing.
    pub(super) fn stroke() -> Self { Self { parts: BoxParts { stroke: true, ..BoxParts::FILL }, finer: 1. } }
}

/// Where an element of the page stands in its drawing. Matrices lead from the
/// space that its content is drawn in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlacedElement {
    pub(crate) node: usize,
    /// To the space around the closest viewport element, or around the drawing.
    pub(crate) near: [f64; 6],
    /// To the CSS pixels of the box of the drawing.
    pub(crate) far: [f64; 6],
    /// The box of the fill: left, top, width and height. None has no geometry.
    pub(crate) area: Option<[f64; 4]>,
}

/// The equivalent path of a shape.
pub(crate) struct ShapeOutline {
    path: Path,
    even_odd: bool,
    line: Option<Line>,
    /// The outline of the stroke, and the matrix from the shape to its space.
    stroke: Option<(Path, Matrix)>,
    /// How far a point can be from an edge and still be on it.
    near: f64,
}

impl ShapeOutline {
    pub(crate) fn length(&self) -> f64 { self.line.as_ref().map_or(0., Line::length) }

    /// The point at a distance, which ends at the ends of the path. A path
    /// without points has none.
    pub(crate) fn point(&self, distance: f64) -> Option<Point> {
        self.line.as_ref().map(|line| line.at(if distance.is_nan() { 0. } else { distance.clamp(0., line.length()) }).0)
    }

    pub(crate) fn in_fill(&self, point: Point) -> bool { covers(&self.path, self.even_odd, point, self.near) }

    /// Only an outline that was made with its stroke can answer this.
    pub(crate) fn in_stroke(&self, point: Point) -> bool {
        self.stroke.as_ref().is_some_and(|(path, matrix)| covers(path, false, matrix.point(point), self.near))
    }

    /// How many points the outline keeps.
    pub(crate) fn size(&self) -> usize { self.path.iter().chain(self.stroke.iter().flat_map(|(path, _)| path)).map(|contour| contour.points.len()).sum() }
}

/// Whether a point is inside a path or on one of its edges.
fn covers(path: &Path, even_odd: bool, (x, y): Point, near: f64) -> bool {
    if !(x.is_finite() && y.is_finite()) { return false; }
    let (mut winding, mut count) = (0, 0);
    for contour in path {
        let Some(&last) = contour.points.last() else { continue };
        // The edge that closes an open subpath belongs to its area as well.
        let mut from = last;
        for &to in &contour.points {
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let length = dx * dx + dy * dy;
            let along = if length > 0. { (((x - from.0) * dx + (y - from.1) * dy) / length).clamp(0., 1.) } else { 0. };
            if (from.0 + dx * along - x).hypot(from.1 + dy * along - y) <= near { return true; }
            if (from.1 <= y) != (to.1 <= y) && from.0 + (y - from.1) / dy * dx < x {
                winding += if dy > 0. { 1 } else { -1 };
                count += 1;
            }
            from = to;
        }
    }
    if even_odd { count % 2 != 0 } else { winding != 0 }
}

/// An element on the way through a drawing.
struct Step {
    index: usize,
    style: Style,
    /// From its content to the canvas.
    matrix: Matrix,
    /// From the space around its closest viewport element to the canvas.
    around: Matrix,
    /// The viewport that its own lengths refer to.
    viewport: Point,
}

/// Visit the elements of the page in a drawing, or the way to one of them.
/// Elements that are not rendered have a place as well.
fn walk<'a>(source: &'a DrawnSource, view: &'a View, playhead: Option<animation::Playhead<'a>>, only: Option<usize>, check: &'a dyn Fn() -> ImageResult<()>,
    visit: &mut dyn FnMut(&mut Renderer<'a>, usize, Step) -> ImageResult<()>) -> ImageResult<()> {
    let target = Target { playhead, given: &source.given, begun: source.begun, ..view.target() };
    let (mut renderer, matrix) = match prepare(source.text.as_bytes(), target, Some(&source.geometry), check)? {
        Prepared::Ready(renderer, matrix) => (*renderer, matrix),
        // A document without a scale has no coordinates.
        Prepared::Done(_) => return Ok(()),
    };
    let records = foreign::numbered(&renderer.nodes);
    if records.last().map_or(0, |last| last + 1) != source.elements.len() { return Err("SVG elements do not match the source tree.".into()); }
    let node = |index: usize| source.elements[records[index]].node;
    let way: Option<Vec<usize>> = match only {
        Some(only) => {
            // Copies of outside elements come after those of the page.
            let Some(at) = (0..renderer.nodes.len()).find(|&at| renderer.nodes[at].name != "#text" && node(at) == only) else { return Ok(()) };
            Some(std::iter::successors(Some(at), |&at| renderer.nodes[at].parent).collect())
        }
        None => None,
    };
    let mut stack = vec![(0, matrix, Matrix::ID, renderer.viewport)];
    while let Some((index, outer, around, viewport)) = stack.pop() {
        renderer.work.tick(1)?;
        if renderer.nodes[index].name == "#text" || way.as_ref().is_some_and(|way| !way.contains(&index)) { continue; }
        renderer.viewport = viewport;
        let style = renderer.styles[index].clone();
        let mut matrix = outer;
        if index != 0 { matrix = matrix.multiply(renderer.placement(index, &style, matrix, &mut Vec::new(), None)?)?; }
        let mut inner = (around, viewport);
        if renderer.viewport_element(index, None) {
            // A viewport without a size has no coordinates inside.
            let Some(port) = renderer.nested_viewport(index, &style, matrix, UseSize::default())? else { continue };
            inner = (outer, port.size);
            matrix = port.matrix;
        }
        if way.as_ref().is_none_or(|way| way[0] == index) {
            visit(&mut renderer, node(index), Step { index, style, matrix, around, viewport })?;
        }
        stack.extend(renderer.nodes[index].children.iter().rev().map(|&child| (child, matrix, inner.0, inner.1)));
    }
    check()
}

/// Run with a playhead for the document time of a drawing that moves.
fn timed<T>(time: Option<f64>, run: impl FnOnce(Option<animation::Playhead<'_>>) -> T) -> T {
    let timeline = std::cell::RefCell::new(None);
    run(time.map(|time| animation::Playhead { timeline: &timeline, time }))
}

/// How much finer curves are followed than in a drawing of this size.
fn finer(view: &View) -> f64 { (FINE / view.size.0.max(view.size.1).max(1) as f64).max(1.) }

fn scale(factor: f64) -> Matrix { Matrix([factor, 0., 0., factor, 0., 0.]) }

/// The places and fill boxes of all elements, or of one.
pub(crate) fn placed_elements(source: &DrawnSource, view: &View, time: Option<f64>, only: Option<usize>, check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Vec<PlacedElement>> {
    timed(time, |playhead| {
        let mut found = Vec::new();
        walk(source, view, playhead, only, check, &mut |renderer, node, step| {
            let near = match step.around.inverse() { Some(back) => back.multiply(step.matrix)?, None => step.matrix };
            let area = renderer.element_bounds(&step, finer(view))?.map(extent);
            found.push(PlacedElement { node, near: near.0, far: step.matrix.0, area });
            Ok(())
        })?;
        Ok(found)
    })
}

/// The box around chosen parts of an element, in its own space.
pub(crate) fn element_box(source: &DrawnSource, view: &View, time: Option<f64>, node: usize, parts: BoxParts, check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Option<[f64; 4]>> {
    timed(time, |playhead| {
        let mut found = None;
        walk(source, view, playhead, Some(node), check, &mut |renderer, _, step| {
            if parts != BoxParts::FILL { renderer.boxes = Some(Boxes { parts, finer: finer(view) }); }
            found = renderer.element_bounds(&step, finer(view))?.map(extent);
            Ok(())
        })?;
        Ok(found)
    })
}

/// The equivalent path of a shape. `stroke` adds the outline of its stroke.
pub(crate) fn element_shape(source: &DrawnSource, view: &View, time: Option<f64>, node: usize, stroke: bool, check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Option<ShapeOutline>> {
    timed(time, |playhead| {
        let mut found = None;
        walk(source, view, playhead, Some(node), check, &mut |renderer, _, step| {
            renderer.viewport = step.viewport;
            found = renderer.shape_outline(step.index, &step.style, step.matrix, stroke)?;
            Ok(())
        })?;
        Ok(found)
    })
}

/// The attributes that decide the path of a shape without a style rule.
pub(crate) const SHAPE_ATTRIBUTES: [&str; 24] = ["d", "points", "x", "y", "width", "height", "rx", "ry", "cx", "cy", "r", "x1", "y1", "x2", "y2", "pathLength",
    "fill-rule", "stroke-width", "stroke-linecap", "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset", "style"];

/// The path of a shape that no drawing shows, from its attributes alone.
pub(crate) fn own_shape<'s>(name: &str, attribute: &dyn Fn(&str) -> Option<&'s str>, stroke: bool, check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Option<ShapeOutline>> {
    if !is_shape(name) { return Ok(None); }
    let mut text = format!("<svg xmlns='http://www.w3.org/2000/svg'><{name}");
    for key in SHAPE_ATTRIBUTES {
        let Some(value) = attribute(key) else { continue };
        text.push_str(&format!(" {key}=\""));
        for c in value.chars() {
            match c {
                '&' => text.push_str("&amp;"),
                '<' => text.push_str("&lt;"),
                '"' => text.push_str("&quot;"),
                // XML has no other control characters, and neither do the values.
                c if c < ' ' && !matches!(c, '\t' | '\n' | '\r') => text.push(' '),
                c => text.push(c),
            }
        }
        text.push('"');
    }
    text.push_str("/></svg>");
    match prepare(text.as_bytes(), Target { used: Some((300, 150)), ..Target::default() }, None, check)? {
        Prepared::Ready(mut renderer, matrix) => {
            let style = renderer.styles[1].clone();
            renderer.shape_outline(1, &style, matrix, stroke)
        }
        Prepared::Done(_) => Ok(None),
    }
}

fn is_shape(name: &str) -> bool { matches!(name, "rect" | "circle" | "ellipse" | "line" | "polygon" | "polyline" | "path") }

fn extent(b: Bounds) -> [f64; 4] { [b.left, b.top, b.right - b.left, b.bottom - b.top] }

fn joined(all: Option<Bounds>, next: Option<Bounds>) -> Option<Bounds> {
    match (all, next) {
        (Some(mut all), Some(next)) => { all.include(next); Some(all) }
        (all, next) => all.or(next),
    }
}

fn common(a: Bounds, b: Bounds) -> Option<Bounds> {
    let both = Bounds { left: a.left.max(b.left), top: a.top.max(b.top), right: a.right.min(b.right), bottom: a.bottom.min(b.bottom) };
    (both.left <= both.right && both.top <= both.bottom).then_some(both)
}

impl Renderer<'_> {
    /// The box of an element in the space of its content.
    fn element_bounds(&mut self, step: &Step, finer: f64) -> ImageResult<Option<Bounds>> {
        let device = scale(finer).multiply(step.matrix)?;
        let (index, style) = (step.index, &step.style);
        if self.nodes[index].name != "svg" {
            self.viewport = step.viewport;
            let bounds = self.object_bounds(index, style, device, None)?;
            return self.clipped_bounds(index, style, Matrix::ID, device, None, bounds);
        }
        if index != 0 {
            self.viewport = step.viewport;
            if let Some(port) = self.nested_viewport(index, style, Matrix::ID, UseSize::default())? { self.viewport = port.size; }
        }
        self.bounds_children(index, style, Matrix::ID, device, &mut vec![index])
    }

    /// The box of a shape with the parts that a script asked for. `path` is in
    /// the space of the shape, and the box in that of `matrix`.
    pub(super) fn painted_bounds(&mut self, index: usize, style: &Style, path: Path, matrix: Matrix, device: Matrix) -> ImageResult<Option<Bounds>> {
        let Some(Boxes { parts, finer }) = self.boxes else { return Ok(None) };
        let moved = |path: &Path, matrix: Matrix| bounds(&path.iter().map(|contour| Contour {
            points: contour.points.iter().map(|&point| matrix.point(point)).collect(), closed: contour.closed,
        }).collect());
        let mut all = if parts.fill { moved(&path, matrix) } else { None };
        let place = scale(1. / finer).multiply(device)?.multiply(matrix)?;
        if parts.stroke && !matches!(style.stroke, Paint::None) && style.width > 0. {
            if let Some((outline, to)) = self.fine_stroke(index, &path, style, place, finer)? {
                if let Some(back) = to.inverse() { all = joined(all, moved(&outline, matrix.multiply(back)?)); }
            }
        }
        if parts.markers {
            if let Some((spots, width)) = self.marker_spots(index, style, place)? {
                for (marker, vertex, start) in spots {
                    self.work.tick(1)?;
                    let Some(spot) = self.marker_place(marker, vertex, start, width, matrix)? else { continue };
                    let style = self.styles[marker].clone();
                    let outer = std::mem::replace(&mut self.viewport, spot.viewport);
                    self.active.push(marker);
                    let mut found = self.bounds_children(marker, &style, spot.port.multiply(spot.fit)?, device, &mut vec![index, marker])?;
                    self.active.pop();
                    self.viewport = outer;
                    if parts.clipped && !style.overflow_visible {
                        let corners = [(0., 0.), (spot.size.0, 0.), spot.size, (0., spot.size.1)].map(|point| spot.port.point(point));
                        let port = bounds(&vec![Contour { points: corners.to_vec(), closed: true }]);
                        found = found.zip(port).and_then(|(found, port)| common(found, port));
                    }
                    all = joined(all, found);
                }
            }
        }
        Ok(all)
    }

    /// Cut a box to the clip of its element, if a script asked for that.
    pub(super) fn clipped_bounds(&mut self, index: usize, style: &Style, matrix: Matrix, device: Matrix, size: Option<UseSize>, found: Option<Bounds>) -> ImageResult<Option<Bounds>> {
        let (Some(boxes), Some(_), Some(all)) = (self.boxes.filter(|boxes| boxes.parts.clipped), &style.clip, found) else { return Ok(found) };
        // The clip refers to the box of the fill.
        self.boxes = None;
        let fill = self.object_bounds(index, style, device.multiply(matrix)?, size);
        let clip = fill.and_then(|fill| self.clip_of(index, style, fill, matrix, size));
        self.boxes = Some(boxes);
        match clip? {
            Some(clip) => Ok(clip.bounds().and_then(|clip| common(all, clip))),
            None => Ok(found),
        }
    }

    /// The outline of a stroke, and the matrix from the shape to its space.
    /// `place` leads from the shape to CSS pixels.
    fn fine_stroke(&mut self, index: usize, path: &Path, style: &Style, place: Matrix, finer: f64) -> ImageResult<Option<(Path, Matrix)>> {
        // A stroke that keeps its width is wide in pixels, and any other one in
        // the space of the shape.
        let matrix = if style.non_scaling_stroke { place } else { scale(finer).multiply(place)? };
        Ok(self.outline(index, path, style, matrix)?.map(|(outline, _)| (outline, if style.non_scaling_stroke { place } else { Matrix::ID })))
    }

    fn shape_outline(&mut self, index: usize, style: &Style, place: Matrix, stroke: bool) -> ImageResult<Option<ShapeOutline>> {
        if !is_shape(&self.nodes[index].name) { return Ok(None); }
        let segments = self.work.segments;
        // The size of the shape decides how finely its curves are followed.
        let read = |renderer: &mut Self, factor: f64| {
            renderer.work.segments = segments;
            shape(&renderer.nodes[index], style, scale(factor), renderer.viewport, &mut renderer.work)
        };
        let path = match read(self, 1.) {
            Ok(path) => path,
            // A shape with a negative size has no path.
            Err(error) if error.ends_with("cannot be negative.") => Vec::new(),
            Err(error) => return Err(error),
        };
        let largest = bounds(&path).map_or(0., |b| (b.right - b.left).max(b.bottom - b.top));
        let mut factor = if largest > 0. { (FINE / largest).min(1e9) } else { 1. };
        let path = match read(self, factor) {
            Ok(fine) if !path.is_empty() => fine,
            // More segments than a drawing may have.
            _ => { factor = 1.; path }
        };
        let stroke = if stroke {
            self.work.segments = segments;
            let place = if place.inverse().is_some() { place } else { Matrix::ID };
            self.fine_stroke(index, &path, style, if style.non_scaling_stroke { place } else { scale(factor) }, 1.)?
        } else { None };
        let line = Line::new(path.clone(), &mut self.work)?;
        Ok(Some(ShapeOutline { path, even_odd: style.even_odd, line, stroke, near: 0.25 / factor }))
    }
}

#[cfg(test)]
#[path = "image_svg_measure_tests.rs"]
mod tests;
