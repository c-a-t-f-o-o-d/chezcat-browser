//! Pointer targets of a drawing, from the outlines, transforms and clips that
//! the painter uses. They are collected when a pointer first meets the drawing.
//! https://www.w3.org/TR/SVG2/interact.html#PointerEventsProperty
use super::*;
use crate::css::PointerEvents;
use std::cell::RefCell;
use std::sync::{Mutex, MutexGuard, PoisonError};
use crate::html::svg_time::Clock;
use std::time::{Duration, Instant};

/// Edges of all outlines and clips that one drawing keeps for its targets.
const MAX_EDGES: usize = MAX_SEGMENTS;
/// Time to collect the targets. The pointer waits for the first answer.
const PATIENCE: Duration = Duration::from_millis(500);
/// The same for a moving drawing, whose targets change with its frames.
const MOVING_PATIENCE: Duration = Duration::from_millis(50);

/// The page element behind one element of the source, in source order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DrawnElement {
    pub(crate) node: usize,
    pub(crate) events: PointerEvents,
    /// The innermost link around it, as an index into the links of the source.
    pub(crate) link: Option<usize>,
}

/// Everything that decides the content of a drawing.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct DrawnSource {
    pub(crate) text: String,
    pub(crate) geometry: Vec<ComputedValues>,
    pub(crate) elements: Vec<DrawnElement>,
    /// Link elements with their addresses.
    pub(crate) links: Vec<(usize, String)>,
    /// Whether it has animation elements.
    pub(crate) moves: bool,
    /// Begins and ends that scripts and events gave to them, by element.
    pub(crate) given: Vec<(usize, timing::Given)>,
}

/// How the page shows a drawing: its size in pixels, the pixels for one CSS
/// pixel, and the fonts of the page, if it has its own.
#[derive(Clone, Debug)]
pub(crate) struct View {
    pub(crate) size: (usize, usize),
    pub(crate) zoom: f32,
    pub(crate) fonts: Option<Arc<crate::fonts::Book>>,
}

impl PartialEq for View {
    fn eq(&self, other: &Self) -> bool {
        self.size == other.size && self.zoom == other.zoom && match (&self.fonts, &other.fonts) {
            (Some(one), Some(two)) => Arc::ptr_eq(one, two) || one.same_faces(two),
            (one, two) => one.is_none() && two.is_none(),
        }
    }
}

impl View {
    /// Whether a drawing looks the same as on its own.
    pub(crate) fn plain(&self) -> bool { self.zoom == 1. && self.fonts.is_none() }

    pub(super) fn target(&self) -> Target<'_> {
        Target { used: Some(self.size), zoom: Some(f64::from(self.zoom)), fonts: self.fonts.as_deref(), ..Target::default() }
    }
}

/// A source with its view.
pub(crate) struct Drawing {
    source: Arc<DrawnSource>,
    view: View,
    /// The content of its foreign elements.
    insets: Arc<Insets>,
    /// Its document time.
    clock: Clock,
    /// The time of the frame that the page shows, if it moves.
    shown: Mutex<Option<f64>>,
    /// How often waiting text has got its glyphs since.
    turn: u32,
    aim: Mutex<Option<Aim>>,
}

/// The targets of one frame.
struct Aim {
    time: Option<f64>,
    /// None if the drawing exceeds the limits above.
    targets: Option<Targets>,
    timeline: RefCell<Option<Timeline>>,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> { value.lock().unwrap_or_else(PoisonError::into_inner) }

impl Drawing {
    pub(crate) fn new(source: Arc<DrawnSource>, view: View, clock: Clock, insets: Arc<Insets>) -> Self {
        Self { source, view, insets, clock, shown: Mutex::new(None), turn: 0, aim: Mutex::new(None) }
    }

    /// The same drawing, after text that waited for a font can be painted.
    pub(crate) fn turned(self: &Arc<Self>) -> Arc<Self> {
        let next = Self::new(self.source.clone(), self.view.clone(), self.clock, self.insets.clone());
        Arc::new(Self { shown: Mutex::new(*lock(&self.shown)), turn: self.turn.wrapping_add(1), ..next })
    }

    pub(crate) fn moves(&self) -> bool { self.source.moves }

    /// Whether two drawings have the same frames.
    pub(crate) fn same(&self, other: &Self) -> bool {
        self.turn == other.turn && self.view == other.view && self.clock == other.clock
            && (Arc::ptr_eq(&self.insets, &other.insets) || self.insets == other.insets) && (Arc::ptr_eq(&self.source, &other.source) || self.source == other.source)
    }

    pub(crate) fn clock(&self) -> Clock { self.clock }

    /// The page shows the frame of this time from now on.
    pub(crate) fn show(&self, time: f64) { *lock(&self.shown) = Some(time); }

    /// The pixels at a document time in seconds. The timeline belongs to this
    /// drawing and keeps its place between calls.
    pub(crate) fn frame(&self, time: f64, timeline: &RefCell<Option<Timeline>>, check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Bitmap> {
        let playhead = Some(animation::Playhead { timeline, time });
        match rasterize(self.source.text.as_bytes(), Target { playhead, given: &self.source.given, insets: Some(&self.insets), ..self.view.target() }, Some(&self.source.geometry), check)? {
            SvgRaster::Painted(bitmap) => Ok(bitmap),
            SvgRaster::Empty(..) => Err("SVG image dimensions must be positive.".into()),
        }
    }

    /// Whether this drawing answers for a source at a size.
    pub(crate) fn matches(&self, source: &Arc<DrawnSource>, view: &View, clock: Clock, insets: &Arc<Insets>) -> bool {
        self.clock == clock && Arc::ptr_eq(&self.source, source) && self.view == *view && Arc::ptr_eq(&self.insets, insets)
    }

    #[cfg(test)]
    pub(crate) fn at(&self, x: i32, y: i32) -> Option<(usize, Option<(usize, &str)>)> { self.hit(x, y, &|_| false) }

    /// The page element that is hit at a pixel of the drawing, and the link
    /// element around it with its address. `inside` tells whether the content of
    /// a foreign element is hit there.
    pub(crate) fn hit(&self, x: i32, y: i32, inside: &dyn Fn(usize) -> bool) -> Option<(usize, Option<(usize, &str)>)> {
        let time = *lock(&self.shown);
        let mut aim = lock(&self.aim);
        if aim.as_ref().is_none_or(|aim| aim.time != time) {
            let timeline = aim.take().map_or_else(|| RefCell::new(None), |aim| aim.timeline);
            let collected = |playhead: Option<animation::Playhead<'_>>, patience: Duration| {
                let started = Instant::now();
                let check = || if started.elapsed() > patience { Err("SVG pointer target time limit reached.".into()) } else { Ok(()) };
                collect(&self.source, &self.view, &self.insets, playhead, &check).ok()
            };
            // Shapes that take too long to follow are found where they began.
            let targets = time.and_then(|time| collected(Some(animation::Playhead { timeline: &timeline, time }), MOVING_PATIENCE))
                .or_else(|| collected(None, PATIENCE));
            *aim = Some(Aim { time, targets, timeline });
        }
        let targets = aim.as_ref()?.targets.as_ref()?;
        let element = &self.source.elements[targets.at((f64::from(x) + 0.5, f64::from(y) + 0.5), &|element| inside(self.source.elements[element].node))?];
        let link = element.link.map(|link| &self.source.links[link]);
        Some((element.node, link.map(|(node, address)| (*node, address.as_str()))))
    }
}

struct Shape {
    /// The index of its element in the source.
    element: usize,
    silhouette: Clip,
    /// The innermost clip around it.
    clip: Option<usize>,
    /// The content of a foreign element, which decides about its own hits.
    foreign: bool,
}

/// Shapes in paint order. Each clip names the clip around it.
#[derive(Default)]
struct Targets {
    shapes: Vec<Shape>,
    clips: Vec<(Clip, Option<usize>)>,
    edges: usize,
}

impl Targets {
    fn at(&self, point: Point, inside: &dyn Fn(usize) -> bool) -> Option<usize> {
        self.shapes.iter().rev().find(|shape| {
            shape.silhouette.contains(point)
                && std::iter::successors(shape.clip, |&at| self.clips[at].1).all(|at| self.clips[at].0.contains(point))
                && (!shape.foreign || inside(shape.element))
        }).map(|shape| shape.element)
    }

    fn keep(&mut self, silhouette: &Clip) -> ImageResult<()> {
        self.edges += silhouette.edges();
        if self.edges > MAX_EDGES { Err("SVG pointer target limit reached.".into()) } else { Ok(()) }
    }

    fn clip(&mut self, clip: Clip, around: Option<usize>) -> ImageResult<Option<usize>> {
        self.keep(&clip)?;
        self.clips.push((clip, around));
        Ok(Some(self.clips.len() - 1))
    }

    fn shape(&mut self, element: usize, silhouette: Clip, clip: Option<usize>, foreign: bool) -> ImageResult<()> {
        self.keep(&silhouette)?;
        self.shapes.push(Shape { element, silhouette, clip, foreign });
        Ok(())
    }
}

fn collect<'a>(source: &'a DrawnSource, view: &'a View, insets: &'a Insets, playhead: Option<animation::Playhead<'a>>, check: &'a dyn Fn() -> ImageResult<()>) -> ImageResult<Targets> {
    let target = Target { playhead, given: &source.given, insets: Some(insets), ..view.target() };
    let (mut renderer, matrix) = match prepare(source.text.as_bytes(), target, Some(&source.geometry), check)? {
        Prepared::Ready(renderer, matrix) => (*renderer, matrix),
        // A document without a scale draws nothing.
        Prepared::Done(_) => return Ok(Targets::default()),
    };
    // Characters have no record of their own.
    let elements = foreign::numbered(&renderer.nodes);
    if elements.last().map_or(0, |last| last + 1) != source.elements.len() {
        return Err("SVG elements do not match the source tree.".into());
    }
    let mut collector = Collector { renderer: &mut renderer, source, elements, targets: Targets::default() };
    let first = Context { events: source.elements[0].events, instance: None, clip: None };
    collector.element(0, &Style::default(), matrix, None, first)?;
    check()?;
    Ok(collector.targets)
}

/// What the surroundings of an element decide for it.
#[derive(Clone, Copy)]
struct Context {
    events: PointerEvents,
    /// The outermost `use` element. Its content is not in the page tree, so
    /// events that hit it go to the `use` element.
    instance: Option<usize>,
    clip: Option<usize>,
}

struct Collector<'a, 'b> {
    renderer: &'a mut Renderer<'b>,
    source: &'a DrawnSource,
    /// The record of each node.
    elements: Vec<usize>,
    targets: Targets,
}

impl Collector<'_, '_> {
    /// The value of an element inside a context. Reused content inherits from
    /// the `use` element, so a value equal to that of the original parent is
    /// taken from the context.
    fn events(&self, index: usize, context: PointerEvents) -> PointerEvents {
        let own = |index: usize| self.source.elements[self.elements[index]].events;
        match self.renderer.nodes[index].parent {
            Some(parent) if own(parent) == own(index) => context,
            _ => own(index),
        }
    }

    fn element(&mut self, index: usize, parent: &Style, matrix: Matrix, size: Option<UseSize>, mut context: Context) -> ImageResult<()> {
        let renderer = &mut *self.renderer;
        if renderer.active.contains(&index) {
            return Ok(());
        }
        if renderer.active.len() >= MAX_DEPTH {
            return Err("SVG rendering/reference nesting limit reached.".into());
        }
        renderer.work.tick(1)?;
        if index != 0 && (document::inert(&renderer.nodes[index].name) || !document::admitted(&renderer.nodes[index])) {
            return Ok(());
        }
        let style = renderer.style(index, parent)?;
        let instance = size.is_some() && renderer.nodes[index].name == "symbol";
        if !(style.display || instance) {
            return Ok(());
        }
        let matrix = if index == 0 {
            matrix
        } else {
            matrix.multiply(renderer.placement(index, &style, matrix, &mut Vec::new(), size)?)?
        };
        renderer.active.push(index);
        if style.clip.is_some() {
            let bounds = renderer.object_bounds(index, &style, matrix, size)?;
            if let Some(clip) = renderer.clip_of(index, &style, bounds, matrix, size)? {
                context.clip = self.targets.clip(clip, context.clip)?;
            }
        }
        context.events = self.events(index, context.events);
        self.body(index, &style, matrix, size, context)?;
        self.renderer.active.pop();
        Ok(())
    }

    fn children(&mut self, index: usize, style: &Style, matrix: Matrix, context: Context) -> ImageResult<()> {
        for child in self.renderer.nodes[index].children.clone() {
            self.element(child, style, matrix, None, context)?;
        }
        Ok(())
    }

    fn shape(&mut self, index: usize, path: &Path, matrix: Matrix, even_odd: bool, context: Context) -> ImageResult<()> {
        let silhouette = Clip::geometry(path, matrix, even_odd, &mut self.renderer.work)?;
        let (width, height) = (self.renderer.width as f64, self.renderer.height as f64);
        // Nothing outside of the drawing can be hit.
        if silhouette.bounds().is_none_or(|b| b.right <= 0. || b.bottom <= 0. || b.left >= width || b.top >= height) {
            return Ok(());
        }
        self.targets.shape(context.instance.unwrap_or(self.elements[index]), silhouette, context.clip, false)
    }

    fn area(&mut self, index: usize, [x, y, w, h]: [f64; 4], matrix: Matrix, context: Context) -> ImageResult<()> {
        let path = vec![Contour { points: vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)], closed: true }];
        self.shape(index, &path, matrix, false, context)
    }

    fn body(&mut self, index: usize, style: &Style, matrix: Matrix, size: Option<UseSize>, context: Context) -> ImageResult<()> {
        let name = self.renderer.nodes[index].name.clone();
        if context.events == PointerEvents::BoundingBox && index != 0 && name != "symbol" {
            // The content of a container paints above its box.
            if let Some(b) = self.renderer.object_bounds(index, style, matrix, size)? {
                self.area(index, [b.left, b.top, b.right - b.left, b.bottom - b.top], matrix, context)?;
            }
        }
        if self.renderer.viewport_element(index, size) {
            let Some(inner) = self.renderer.nested_viewport(index, style, matrix, size.unwrap_or_default())? else {
                return Ok(());
            };
            let mut context = context;
            if let Some(clip) = inner.clip {
                context.clip = self.targets.clip(clip, context.clip)?;
            }
            let outer = std::mem::replace(&mut self.renderer.viewport, inner.size);
            self.children(index, style, inner.matrix, context)?;
            self.renderer.viewport = outer;
            return Ok(());
        }
        match name.as_str() {
            "svg" | "g" | "a" => self.children(index, style, matrix, context),
            "switch" => match self.renderer.selected(index) {
                Some(child) => self.element(child, style, matrix, None, context),
                None => Ok(()),
            },
            "use" => {
                let Some(instance) = self.renderer.local_use(index, style)?.filter(|i| !self.renderer.active.contains(&i.target)) else {
                    return Ok(());
                };
                let context = Context { instance: context.instance.or(Some(self.elements[index])), ..context };
                self.element(instance.target, style, matrix.multiply(instance.translation)?, Some(instance.size), context)
            }
            "rect" | "circle" | "ellipse" | "line" | "polygon" | "polyline" | "path" => {
                let (fill, stroke) = areas(context.events, style);
                if !fill && !stroke {
                    return Ok(());
                }
                let renderer = &mut *self.renderer;
                let path = shape(&renderer.nodes[index], style, matrix, renderer.viewport, &mut renderer.work)?;
                if fill {
                    self.shape(index, &path, matrix, style.even_odd, context)?;
                }
                if stroke {
                    if let Some((outline, matrix)) = self.renderer.outline(index, &path, style, matrix)? {
                        self.shape(index, &outline, matrix, false, context)?;
                    }
                }
                Ok(())
            }
            "image" => {
                // A picture has no fill or stroke. Only visibility matters.
                let hidden = !style.visible && !matches!(context.events,
                    PointerEvents::Painted | PointerEvents::Fill | PointerEvents::Stroke | PointerEvents::All);
                if hidden || matches!(context.events, PointerEvents::None | PointerEvents::BoundingBox) {
                    return Ok(());
                }
                match self.renderer.picture_area(index, style)? {
                    Some(area) => self.area(index, area, matrix, context),
                    None => Ok(()),
                }
            }
            "foreignObject" => {
                if style.visible && !matches!(context.events, PointerEvents::None | PointerEvents::BoundingBox) {
                    let area = self.renderer.foreign_area(style)?;
                    self.area(index, area, matrix, context)?;
                }
                // The content of a reused element is not in the page tree.
                let Some((inset, samples)) = self.renderer.inset(index, style, matrix)?.filter(|_| context.instance.is_none()) else { return Ok(()) };
                let silhouette = Clip::geometry(&foreign::outline(&inset.bitmap), samples, false, &mut self.renderer.work)?;
                self.targets.shape(self.elements[index], silhouette, context.clip, true)
            }
            "text" => self.text(index, style, matrix, context),
            _ => Ok(()),
        }
    }

    /// Text is hit in its character cells, not only on the glyphs.
    fn text(&mut self, index: usize, style: &Style, matrix: Matrix, context: Context) -> ImageResult<()> {
        let layout = self.renderer.text(index, style, matrix)?;
        let events: Vec<PointerEvents> = layout.spans.iter().map(|(element, _)| {
            // The nearest value of its own, up to the text element.
            let mut at = *element;
            while at != index {
                let Some(parent) = self.renderer.nodes[at].parent else { break };
                if self.source.elements[self.elements[at]].events != self.source.elements[self.elements[parent]].events {
                    return self.source.elements[self.elements[at]].events;
                }
                at = parent;
            }
            context.events
        }).collect();
        let mut cells = layout.cells.into_iter().zip(layout.owners).peekable();
        while let Some((cell, span)) = cells.next() {
            let mut path = vec![cell];
            while let Some((cell, _)) = cells.next_if(|(_, owner)| *owner == span) {
                path.push(cell);
            }
            let (element, style) = &layout.spans[span];
            if areas(events[span], style) != (false, false) {
                self.shape(*element, &path, matrix, false, context)?;
            }
        }
        Ok(())
    }
}

/// Whether the interior and the perimeter of a shape can be hit.
fn areas(events: PointerEvents, style: &Style) -> (bool, bool) {
    use PointerEvents::*;
    let painted = |paint: &Paint| !matches!(style.available(paint), Paint::None);
    let (fill, stroke) = match events {
        Auto | VisiblePainted | Painted => (painted(&style.fill), painted(&style.stroke)),
        VisibleFill | Fill => (true, false),
        VisibleStroke | Stroke => (false, true),
        Visible | All => (true, true),
        BoundingBox | None => (false, false),
    };
    let shown = style.visible || matches!(events, Painted | Fill | Stroke | All);
    (shown && fill, shown && stroke && style.width > 0.)
}
