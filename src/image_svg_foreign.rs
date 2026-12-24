//! HTML inside `foreignObject` elements. The page lays the content out and
//! paints it on its own; a drawing only knows where the pixels belong.
//! https://www.w3.org/TR/SVG2/embedded.html#ForeignObjectElement
use super::*;

/// Where a drawing puts the content of one element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slot {
    /// The place of the element among the elements of the source.
    pub(crate) element: usize,
    /// User space, starting at the corner of the box, to pixels of the drawing.
    matrix: Matrix,
    /// The box in user space.
    pub(crate) size: Point,
    /// Whether content outside of the box shows.
    pub(crate) overflow: bool,
}

impl Slot {
    /// Pixels of the drawing along one unit of the user space.
    pub(crate) fn scale(&self) -> f64 {
        let Matrix([a, b, c, d, ..]) = self.matrix;
        (a * d - b * c).abs().sqrt()
    }

    /// Content pixels at a scale to pixels of the drawing.
    pub(crate) fn placed(&self, scale: f64) -> Option<Placed> { Placed::new(self.matrix, scale) }
}

/// The way between the pixels of laid out content and those of a drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed { forward: Matrix, inverse: Matrix }

impl Placed {
    fn new(space: Matrix, scale: f64) -> Option<Self> {
        let mut forward = space.multiply(Matrix([1. / scale, 0., 0., 1. / scale, 0., 0.])).ok()?;
        let [a, b, c, d, x, y] = forward.0;
        // Content that is drawn pixel by pixel stays as sharp as in the page.
        if [a - 1., b, c, d - 1.].iter().all(|part| part.abs() < 1e-6) {
            forward = Matrix([1., 0., 0., 1., x.round(), y.round()]);
        }
        Some(Self { forward, inverse: forward.inverse()? })
    }

    pub(crate) fn out(&self, point: Point) -> Point { self.forward.point(point) }

    pub(crate) fn back(&self, point: Point) -> Point { self.inverse.point(point) }

    /// The smallest area around a rectangle, given by two corners, on the other side.
    pub(crate) fn around(&self, back: bool, from: Point, to: Point) -> (Point, Point) {
        let matrix = if back { self.inverse } else { self.forward };
        let corners = [from, (to.0, from.1), to, (from.0, to.1)].map(|point| matrix.point(point));
        corners.iter().fold((corners[0], corners[0]), |(low, high), point| {
            ((low.0.min(point.0), low.1.min(point.1)), (high.0.max(point.0), high.1.max(point.1)))
        })
    }
}

/// The pixels of the content of one element.
#[derive(Clone, Debug)]
pub(crate) struct Inset {
    pub(crate) bitmap: Arc<Bitmap>,
    /// Pixels along one unit of the user space.
    pub(crate) scale: f64,
    /// The sample at the corner of the box.
    pub(crate) corner: (i32, i32),
}

impl PartialEq for Inset {
    fn eq(&self, other: &Self) -> bool {
        self.scale == other.scale && self.corner == other.corner && (Arc::ptr_eq(&self.bitmap, &other.bitmap)
            || self.bitmap.width == other.bitmap.width && self.bitmap.pixels == other.bitmap.pixels)
    }
}

/// By the place of the element among the elements of the source.
pub(crate) type Insets = HashMap<usize, Inset>;

/// Find the boxes of the elements that a source draws at a size.
pub(crate) fn slots(text: &str, geometry: &[ComputedValues], size: (usize, usize), check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Vec<Slot>> {
    let (mut renderer, matrix) = match prepare(text.as_bytes(), Target { used: Some(size), ..Target::default() }, Some(geometry), check)? {
        Prepared::Ready(renderer, matrix) => (*renderer, matrix),
        Prepared::Done(_) => return Ok(Vec::new()),
    };
    let numbers = numbered(&renderer.nodes);
    let mut found = Vec::new();
    renderer.slots(0, &Style::default(), matrix, &numbers, &mut found)?;
    Ok(found)
}

/// Draw a source with the content of its foreign elements.
pub(crate) fn decode(data: &[u8], used: (usize, usize), geometry: &[ComputedValues], insets: &Insets, check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Bitmap> {
    match rasterize(data, Target { used: Some(used), insets: Some(insets), ..Target::default() }, Some(geometry), check)? {
        SvgRaster::Painted(bitmap) => Ok(bitmap),
        SvgRaster::Empty(..) => Err("SVG image dimensions must be positive.".into()),
    }
}

/// The element that each node is, or that contains its characters.
pub(super) fn numbered(nodes: &[Node]) -> Vec<usize> {
    let mut next = 0;
    nodes.iter().map(|node| {
        next += usize::from(node.name != "#text");
        next - 1
    }).collect()
}

impl Renderer<'_> {
    /// The box of the element: left, top, width and height.
    pub(super) fn foreign_area(&self, style: &Style) -> ImageResult<[f64; 4]> {
        let (width, height) = self.viewport;
        let read = |key, reference| geometry::resolve(style, key, reference).map(|value| value.unwrap_or(0.));
        Ok([read("x", width)?, read("y", height)?, read("width", width)?.max(0.), read("height", height)?.max(0.)])
    }

    /// The pixels of an element, with the matrix from them to the canvas.
    pub(super) fn inset(&self, index: usize, style: &Style, matrix: Matrix) -> ImageResult<Option<(Inset, Matrix)>> {
        let Some(inset) = self.insets.as_ref().and_then(|(insets, numbers)| insets.get(&numbers[index])) else { return Ok(None) };
        let [x, y, ..] = self.foreign_area(style)?;
        let Some(placed) = Placed::new(matrix.multiply(Matrix([1., 0., 0., 1., x, y]))?, inset.scale) else { return Ok(None) };
        let (left, top) = (f64::from(inset.corner.0), f64::from(inset.corner.1));
        Ok(Some((inset.clone(), placed.forward.multiply(Matrix([1., 0., 0., 1., -left, -top]))?)))
    }

    pub(super) fn foreign(&mut self, index: usize, style: &Style, matrix: Matrix, pixels: &mut [u32]) -> ImageResult<()> {
        let Some((inset, samples)) = self.inset(index, style, matrix)? else { return Ok(()) };
        let Some(inverse) = samples.inverse() else { return Ok(()) };
        let path = outline(&inset.bitmap);
        for _ in 0..4 {
            self.work.segment()?;
        }
        let brush = Brush::Picture(picture::Picture::new(inverse, inset.bitmap, true));
        fill(&path, samples, false, &brush, 1., self.width, pixels, &mut self.work)
    }

    /// Collect the boxes in the order of the drawing. Reused elements show the
    /// content of the original.
    fn slots(&mut self, index: usize, parent: &Style, matrix: Matrix, numbers: &[usize], found: &mut Vec<Slot>) -> ImageResult<()> {
        if self.active.len() >= MAX_DEPTH {
            return Err("SVG rendering/reference nesting limit reached.".into());
        }
        self.work.tick(1)?;
        if index != 0 && (document::inert(&self.nodes[index].name) || !document::admitted(&self.nodes[index])) {
            return Ok(());
        }
        let style = self.style(index, parent)?;
        if !style.display {
            return Ok(());
        }
        let matrix = if index == 0 { matrix } else {
            matrix.multiply(self.placement(index, &style, matrix, &mut Vec::new(), None)?)?
        };
        let children = match self.nodes[index].name.as_str() {
            "foreignObject" => {
                let [x, y, width, height] = self.foreign_area(&style)?;
                found.push(Slot {
                    element: numbers[index],
                    matrix: matrix.multiply(Matrix([1., 0., 0., 1., x, y]))?,
                    size: (width, height),
                    overflow: style.overflow_visible,
                });
                return Ok(());
            }
            "switch" => self.selected(index).into_iter().collect(),
            "svg" | "g" | "a" => self.nodes[index].children.clone(),
            _ => return Ok(()),
        };
        self.active.push(index);
        let mut inside = matrix;
        let outer = self.viewport;
        if self.viewport_element(index, None) {
            let Some(inner) = self.nested_viewport(index, &style, matrix, UseSize::default())? else {
                self.active.pop();
                return Ok(());
            };
            (inside, self.viewport) = (inner.matrix, inner.size);
        }
        for child in children {
            self.slots(child, &style, inside, numbers, found)?;
        }
        self.viewport = outer;
        self.active.pop();
        Ok(())
    }
}

/// The border of a picture, in its samples.
pub(super) fn outline(bitmap: &Bitmap) -> Path {
    let (width, height) = (bitmap.width as f64, bitmap.height as f64);
    vec![Contour { points: vec![(0., 0.), (width, 0.), (width, height), (0., height)], closed: true }]
}
