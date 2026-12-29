//! HTML inside `foreignObject` elements. The page lays the content out and
//! paints it on its own; a drawing only knows where the pixels belong. An SVG
//! file has no page, so its elements are copied into an inert document.
//! https://www.w3.org/TR/SVG2/embedded.html#ForeignObjectElement
use super::*;
use crate::html::{Attribute, AttributeName, AttributeNamespace, Document, ElementNamespaceValue, ExpandedElementName, Namespace, NodeKind};
use crate::javascript::ExecutionInterrupt;
use std::borrow::Cow;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::Duration;

const XHTML: &str = "http://www.w3.org/1999/xhtml";
const SVG: &str = "http://www.w3.org/2000/svg";
const PREFIXED: [&str; 2] = ["http://www.w3.org/1999/xlink", "http://www.w3.org/XML/1998/namespace"];
/// Layout uses more stack than threads that read files have.
const STACK: usize = 8 * 1024 * 1024;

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
#[cfg(test)]
crate::wire::wire!(struct Placed { forward, inverse });
#[cfg(test)]
crate::wire::wire!(struct Matrix(parts));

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

/// An element of a file that shows foreign content.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    /// The element in the copied document.
    pub(crate) node: usize,
    pub(crate) slot: Slot,
}

/// The document of an SVG file with the elements of all namespaces. Nothing in
/// it runs or loads: it only takes part in the cascade and in layout.
pub(super) struct Tree {
    document: Document,
    open: Vec<usize>,
    /// The node of each element that the drawing itself knows.
    drawn: Vec<usize>,
    /// Open elements that are foreign content.
    inside: usize,
}

impl Tree {
    fn new() -> Self {
        let mut document = crate::html::parse("");
        // A drawing is XML, which has no quirks.
        document.mode = crate::html::DocumentMode::NoQuirks;
        Self { document, open: vec![0], drawn: Vec::new(), inside: 0 }
    }

    fn add(&mut self, kind: NodeKind, namespace: Namespace) -> ImageResult<usize> {
        if self.document.nodes.len() >= 2 * MAX_NODES { return Err("SVG element or nesting limit reached.".into()); }
        let node = self.document.nodes.create(kind, namespace)?;
        self.document.nodes.insert(node, self.open[self.open.len() - 1], None, &mut |_| Ok(()))?;
        Ok(node)
    }

    pub(super) fn open<'a>(&mut self, name: &str, namespace: Option<&str>, attrs: &[(&str, String)], scope: &dyn Fn(&str) -> Option<&'a str>, drawn: bool) -> ImageResult<()> {
        let mut own = Vec::with_capacity(attrs.len());
        for (key, value) in attrs {
            let mut attribute = Attribute::unqualified((*key).into(), value.clone());
            if let Some((prefix, local)) = key.split_once(':') {
                let uri = if prefix == "xml" { Some(PREFIXED[1]) } else { scope(prefix) };
                let Some(uri) = uri.filter(|uri| PREFIXED.contains(uri)) else { continue };
                attribute.name.namespace = AttributeName::namespace_storage(Some(AttributeNamespace {
                    uri: uri.into(), prefix: Some(prefix.into()), local: local.into(),
                }))?;
            } else if *key == "xmlns" { continue; }
            own.push(attribute);
        }
        let plain = |name: &str| attrs.iter().find(|(key, _)| *key == name).map(|(_, value)| value.clone());
        let (class, names) = match namespace {
            Some(XHTML) => (Namespace::Html, Vec::new()),
            Some(SVG) => (Namespace::Svg, Vec::new()),
            other => (Namespace::Other, vec![ExpandedElementName {
                namespace: other.map_or(ElementNamespaceValue::Null, |uri| ElementNamespaceValue::Other(uri.into())), prefix: None, local: None,
            }]),
        };
        let kind = NodeKind::Element { tag: name.into(), expanded_name: names, id: plain("id"), href: plain("href"), attrs: own };
        let node = self.add(kind, class)?;
        if drawn { self.drawn.push(node); }
        self.open.push(node);
        if self.inside > 0 || class == Namespace::Svg && name == "foreignObject" { self.inside += 1; }
        Ok(())
    }

    pub(super) fn close(&mut self) {
        self.open.pop();
        self.inside = self.inside.saturating_sub(1);
    }

    /// Only foreign content and style sheets need their characters.
    pub(super) fn text(&mut self, text: &str) -> ImageResult<()> {
        let parent = self.open[self.open.len() - 1];
        let sheet = matches!(&self.document.nodes[parent].kind, NodeKind::Element { tag, .. } if tag == "style");
        if self.inside > 0 || sheet { self.add(NodeKind::Text(text.into()), Namespace::None)?; }
        Ok(())
    }
}

/// The picture of an address inside a file. Only the file itself is a source.
/// https://www.w3.org/TR/SVG2/conform.html#secure-static-mode
fn own_picture(address: &str, depth: usize, work: &std::cell::Cell<usize>, check: &dyn Fn() -> ImageResult<()>) -> Option<Bitmap> {
    if !crate::image_data::is_data(address) { return None; }
    work.set(work.get().checked_sub(address.len() / 16 + 1)?);
    let bytes = crate::image_data::prepare(address).ok()?.bytes(check).ok()?;
    if !looks_like(&bytes) { return super::super::decode_checked(&bytes, check).ok(); }
    if depth + 1 >= picture::MAX_EMBEDDED { return None; }
    match rasterize(&bytes, Target { depth: depth + 1, work: Some(work), ..Target::default() }, None, check).ok()? {
        SvgRaster::Painted(bitmap) => Some(bitmap),
        SvgRaster::Empty(..) => None,
    }
}

/// Run work on a thread with enough stack, and stop it when the check fails.
fn apart<T: Send>(check: &dyn Fn() -> ImageResult<()>, work: impl FnOnce(&ExecutionInterrupt) -> ImageResult<T> + Send) -> ImageResult<T> {
    let stop = ExecutionInterrupt::new();
    std::thread::scope(|scope| {
        let (done, wait) = channel();
        let inner = &stop;
        std::thread::Builder::new().name("svg-content".into()).stack_size(STACK)
            .spawn_scoped(scope, move || { let _ = done.send(work(inner)); })
            .map_err(|_| "Cannot start the layout of SVG foreign content.")?;
        loop {
            match wait.recv_timeout(Duration::from_millis(10)) {
                Ok(result) => { check()?; return result; }
                Err(RecvTimeoutError::Timeout) => check().inspect_err(|_| stop.cancel())?,
                Err(RecvTimeoutError::Disconnected) => return Err("The layout of SVG foreign content stopped.".into()),
            }
        }
    })
}

/// Find the boxes of the elements that a source draws at a size.
pub(crate) fn slots(text: &str, geometry: &[ComputedValues], view: &View, check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Vec<Slot>> {
    let (mut renderer, matrix) = match prepare(text.as_bytes(), view.target(), Some(geometry), check)? {
        Prepared::Ready(renderer, matrix) => (*renderer, matrix),
        Prepared::Done(_) => return Ok(Vec::new()),
    };
    let numbers = numbered(&renderer.nodes);
    let mut found = Vec::new();
    renderer.slots(0, &Style::default(), matrix, &numbers, &mut found)?;
    Ok(found)
}

/// Draw a source with the content of its foreign elements.
pub(crate) fn decode(data: &[u8], view: &View, geometry: &[ComputedValues], insets: &Insets, check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Bitmap> {
    match rasterize(data, Target { insets: Some(insets), ..view.target() }, Some(geometry), check)? {
        SvgRaster::Painted(bitmap) => Ok(bitmap),
        SvgRaster::Empty(..) => Err("SVG image dimensions must be positive.".into()),
    }
}

/// The element that each node is, or that contains its characters.
pub(super) fn numbered(nodes: &[Node]) -> Vec<usize> {
    let mut next = 0;
    nodes.iter().map(|node| {
        next += usize::from(node.name != "#text" && !node.name.contains('|'));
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
        let Some(inset) = self.insets.as_ref().and_then(|(insets, numbers)| insets.get(numbers.get(index)?)) else { return Ok(None) };
        let [x, y, ..] = self.foreign_area(style)?;
        let Some(placed) = Placed::new(matrix.multiply(Matrix([1., 0., 0., 1., x, y]))?, inset.scale) else { return Ok(None) };
        let (left, top) = (f64::from(inset.corner.0), f64::from(inset.corner.1));
        Ok(Some((inset.clone(), placed.forward.multiply(Matrix([1., 0., 0., 1., -left, -top]))?)))
    }

    /// Lay out the foreign content of a file and keep its pixels for drawing.
    pub(super) fn lay_out_file(&mut self, data: &[u8], used: Option<(usize, usize)>, initial: &Style, matrix: Matrix) -> ImageResult<()> {
        if !self.nodes.iter().any(|node| node.name == "foreignObject") { return Ok(()); }
        let numbers = numbered(&self.nodes);
        let mut slots = Vec::new();
        self.slots(0, initial, matrix, &numbers, &mut slots)?;
        if slots.is_empty() { return Ok(()); }
        if let Some(insets) = self.playhead.and_then(|playhead| playhead.foreign(&slots)) {
            self.insets = Some((Cow::Owned(insets), numbers));
            return Ok(());
        }
        let text = std::str::from_utf8(data).map_err(|_| "SVG images must use UTF-8.")?;
        let mut tree = Tree::new();
        read_xml(text, true, Some(&mut tree), &mut self.work)?;
        let Tree { mut document, drawn, .. } = tree;
        document.media_environment = Some(surroundings(&self.nodes[0], used.map(|(width, height)| (width as f64, height as f64)), None)?);
        self.work.tick(document.nodes.len().saturating_mul(64))?;
        let places = slots.iter().map(|slot| Some(Place { node: *drawn.get(slot.element)?, slot: *slot })).collect::<Option<Vec<_>>>()
            .ok_or("SVG foreign content does not match the source tree.")?;
        let (size, depth, left) = ((self.width, self.height), self.depth, self.work.left);
        let fonts = self.fonts.as_deref();
        let (insets, left) = apart(self.work.check, move |stop| {
            let work = std::cell::Cell::new(left);
            let check = || if stop.is_cancelled() { Err(String::from("SVG image decoding stopped.")) } else { Ok(()) };
            let insets = crate::app::page_presentation::file_insets(&document, &places, size, fonts, &|address| own_picture(address, depth, &work, &check), stop)?;
            Ok((insets, work.get()))
        })?;
        self.work.left = left;
        for inset in insets.values() { self.work.tick(inset.bitmap.pixels.len())?; }
        if let Some(playhead) = self.playhead { playhead.keep_foreign(slots, &insets); }
        self.insets = Some((Cow::Owned(insets), numbers));
        Ok(())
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
