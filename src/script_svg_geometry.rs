//! What the layout knows about the elements of a drawing in the page.
use super::*;
use crate::image::{DrawingView, DrawnSource, PlacedText, SvgBoxParts, SvgOutline, SvgPlace};

/// Points of all outlines that are kept between calls.
const MAX_POINTS: usize = 500_000;

/// The drawing that a script measured last, in the current layout.
#[derive(Default)]
pub(super) struct Measured {
    root: Option<usize>,
    source: Option<Arc<DrawnSource>>,
    texts: Answers<Arc<PlacedText>>,
    places: Answers<SvgPlace>,
    outlines: HashMap<(usize, bool), Option<Arc<SvgOutline>>>,
    points: usize,
}

/// The first request measures one element. A script that asks for another one
/// before it changes the page probably reads them all.
struct Answers<T> { known: HashMap<usize, T>, asked: bool, complete: bool }

impl<T> Default for Answers<T> {
    fn default() -> Self { Self { known: HashMap::new(), asked: false, complete: false } }
}

/// A drawing as the page shows it at 100 percent.
struct Shown { root: usize, source: Arc<DrawnSource>, view: DrawingView, time: Option<f64> }

type Check = Box<dyn Fn() -> Result<(), String>>;

impl Geometry {
    fn svg_check(&self) -> Check {
        let (deadline, interrupt) = (self.execution_deadline, self.execution_interrupt.clone());
        Box::new(move || if interrupt.as_ref().is_some_and(|signal| signal.is_cancelled()) || deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            Err("The time to measure SVG content is over.".into())
        } else { Ok(()) })
    }

    /// The drawing around an element. None is not rendered.
    fn svg_drawing(&mut self, doc: &Document, forms: &Forms, node: usize, host_work: &mut usize, copy_work: &mut usize) -> Result<Option<Shown>, String> {
        let Some(root) = doc.drawing_root(node).filter(|_| doc.nodes.connected(node)) else { return Ok(None) };
        self.ensure_layout(doc, forms, host_work, copy_work)?;
        let size = match self.nodes.border_rects.get(root).copied().flatten() {
            Some(rect) => {
                // A drawing without an area still has text of a certain length.
                let css = |pixels: i32| (f64::from(pixels) / f64::from(self.zoom)).round().max(1.) as usize;
                (css(rect.width), css(rect.height))
            }
            None if self.nodes.offset_unavailable.get(root).copied().unwrap_or(true) => (300, 150),
            None => return Ok(None),
        };
        if self.drawing.root != Some(root) { self.drawing = Measured { root: Some(root), ..Measured::default() }; }
        let source = match &self.drawing.source {
            Some(source) => source.clone(),
            None => {
                let computed = self.computed_properties.as_ref().ok_or("Missing computed style snapshot.")?;
                Arc::new(crate::app::page_presentation::drawn_source(doc, root, computed, self.execution_interrupt.as_ref())?)
            }
        };
        let time = source.moves.then(|| doc.svg_times.clock(root).at(Instant::now()));
        // The content of a moving drawing stands elsewhere the next time.
        if time.is_none() { self.drawing.source = Some(source.clone()); }
        Ok(Some(Shown { root, source, view: DrawingView { size, zoom: 1., fonts: self.fonts.of_page() }, time }))
    }

    /// Reading a drawing has a cost that grows with its source.
    fn charge_svg(source: &DrawnSource, host_work: &mut usize) -> Result<(), String> {
        *host_work = host_work.checked_sub(source.elements.len() + source.text.len() / 16).ok_or("DOM work limit reached while measuring SVG content.")?;
        Ok(())
    }

    /// The placed characters of an SVG `text` element. None is not rendered.
    pub(crate) fn svg_text(&mut self, doc: &Document, forms: &Forms, text: usize, host_work: &mut usize, copy_work: &mut usize) -> Result<Option<Arc<PlacedText>>, String> {
        let Some(Shown { source, view, time, .. }) = self.svg_drawing(doc, forms, text, host_work, copy_work)? else { return Ok(None) };
        let answers = &mut self.drawing.texts;
        if let Some(placed) = answers.known.get(&text) { return Ok(Some(placed.clone())); }
        if answers.complete { return Ok(None); }
        let first = !std::mem::replace(&mut answers.asked, true) || time.is_some();
        Self::charge_svg(&source, host_work)?;
        let placed = crate::image::placed_text(&source, &view, time, first.then_some(text), &self.svg_check())?;
        let units: usize = placed.iter().map(|placed| placed.len()).sum();
        *host_work = host_work.checked_sub(units).ok_or("DOM work limit reached while measuring SVG content.")?;
        let mut placed: HashMap<usize, Arc<_>> = placed.into_iter().map(|placed| (placed.node(), Arc::new(placed))).collect();
        if time.is_some() { return Ok(placed.remove(&text)); }
        let answers = &mut self.drawing.texts;
        answers.complete = !first;
        answers.known.extend(placed);
        Ok(answers.known.get(&text).cloned())
    }

    /// Where an element stands in its drawing and in the window. `far` leads to
    /// the CSS pixels of the window. None is not rendered.
    pub(crate) fn svg_place(&mut self, doc: &Document, forms: &Forms, node: usize, host_work: &mut usize, copy_work: &mut usize) -> Result<Option<SvgPlace>, String> {
        let Some(Shown { root, source, view, time }) = self.svg_drawing(doc, forms, node, host_work, copy_work)? else { return Ok(None) };
        let answers = &mut self.drawing.places;
        let mut place = answers.known.get(&node).copied();
        if place.is_none() && !answers.complete {
            let first = !std::mem::replace(&mut answers.asked, true) || time.is_some();
            Self::charge_svg(&source, host_work)?;
            let places = crate::image::svg_places(&source, &view, time, first.then_some(node), &self.svg_check())?;
            place = places.iter().find(|place| place.node == node).copied();
            if time.is_none() {
                self.drawing.places.complete = !first;
                self.drawing.places.known.extend(places.into_iter().map(|place| (place.node, place)));
            }
        }
        let Some(mut place) = place else { return Ok(None) };
        let [left, top, width, height] = self.bounding_rect(doc, forms, root, host_work, copy_work)?;
        // Transforms of the page around the drawing can change its size.
        let (x, y) = (width / view.size.0 as f64, height / view.size.1 as f64);
        let [a, b, c, d, e, f] = place.far;
        place.far = [a * x, b * y, c * x, d * y, e * x + left, f * y + top];
        Ok(Some(place))
    }

    /// The box around the chosen parts of an element, in its own space.
    pub(crate) fn svg_box(&mut self, doc: &Document, forms: &Forms, node: usize, parts: SvgBoxParts, host_work: &mut usize, copy_work: &mut usize) -> Result<Option<[f64; 4]>, String> {
        if parts == SvgBoxParts::FILL { return Ok(self.svg_place(doc, forms, node, host_work, copy_work)?.and_then(|place| place.area)); }
        let Some(Shown { source, view, time, .. }) = self.svg_drawing(doc, forms, node, host_work, copy_work)? else { return Ok(None) };
        Self::charge_svg(&source, host_work)?;
        crate::image::svg_box(&source, &view, time, node, parts, &self.svg_check())
    }

    /// The path of a shape, also of one that no drawing shows. None is another
    /// element. `stroke` adds the outline of its stroke.
    pub(crate) fn svg_outline(&mut self, doc: &Document, forms: &Forms, node: usize, stroke: bool, host_work: &mut usize, copy_work: &mut usize) -> Result<Option<Arc<SvgOutline>>, String> {
        let shown = self.svg_drawing(doc, forms, node, host_work, copy_work)?;
        if let Some(known) = self.drawing.outlines.get(&(node, stroke)).filter(|_| shown.is_some()) { return Ok(known.clone()); }
        let check = self.svg_check();
        let Some(Shown { source, view, time, .. }) = shown else {
            let crate::html::NodeKind::Element { tag, .. } = &doc.nodes[node].kind else { return Ok(None) };
            if doc.nodes[node].namespace != crate::html::Namespace::Svg { return Ok(None); }
            let size: usize = crate::image::SVG_SHAPE_ATTRIBUTES.iter().filter_map(|name| doc.svg_attr(node, name)).map(str::len).sum();
            *host_work = host_work.checked_sub(size / 16 + 1).ok_or("DOM work limit reached while measuring SVG content.")?;
            return Ok(crate::image::svg_own_shape(tag, &|name| doc.svg_attr(node, name), stroke, &check)?.map(Arc::new));
        };
        Self::charge_svg(&source, host_work)?;
        let outline = crate::image::svg_shape(&source, &view, time, node, stroke, &check)?.map(Arc::new);
        let size = outline.as_ref().map_or(0, |outline| outline.size());
        *host_work = host_work.checked_sub(size).ok_or("DOM work limit reached while measuring SVG content.")?;
        if time.is_none() && self.drawing.points + size <= MAX_POINTS {
            self.drawing.points += size;
            self.drawing.outlines.insert((node, stroke), outline.clone());
        }
        Ok(outline)
    }
}

#[cfg(test)]
#[path = "script_svg_geometry_tests.rs"]
mod tests;
