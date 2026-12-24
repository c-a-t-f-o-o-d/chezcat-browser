//! Drawings of the page that animation elements change over time. A new frame
//! replaces pixels only, and never parses, scripts or reflows the page.
use super::*;
use crate::image::{Drawing, SvgTimeline};
use crate::paint::ClipRect;
use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

type Images = HashMap<usize, Arc<Bitmap>>;

/// The shortest time between two frames.
const PACE: Duration = Duration::from_millis(16);
/// A drawing that needs more for one frame stops at its last one.
const PATIENCE: Duration = Duration::from_millis(250);
/// New frames start until this time has passed. The others wait a turn.
const TURN: Duration = Duration::from_millis(12);

struct Motion {
    drawing: Arc<Drawing>,
    timeline: RefCell<Option<SvgTimeline>>,
    shown: Option<Arc<Bitmap>>,
    due: Option<Instant>,
}

/// The moving drawings of one document.
#[derive(Default)]
pub(super) struct Motions {
    nodes: HashMap<usize, Motion>,
    /// Frames leave most of the time to the rest of the page.
    rest: Option<Instant>,
}

impl Motion {
    fn draw(&mut self, now: Instant) -> Result<Arc<Bitmap>, String> {
        let (started, begun) = (self.drawing.started(), Instant::now());
        let time = now.saturating_duration_since(started).as_secs_f64();
        let bitmap = Arc::new(self.drawing.frame(time, &self.timeline, &|| {
            if begun.elapsed() > PATIENCE { Err("SVG animation frame time limit reached.".into()) } else { Ok(()) }
        })?);
        self.shown = Some(bitmap.clone());
        self.due = self.timeline.borrow().as_ref().and_then(SvgTimeline::next)
            .and_then(|next| started.checked_add(Duration::try_from_secs_f64(next.max(0.)).ok()?))
            .map(|due| due.max(now + PACE));
        Ok(bitmap)
    }
}

impl Motions {
    pub(super) fn has(&self, node: usize) -> bool { self.nodes.contains_key(&node) }

    pub(super) fn is_empty(&self) -> bool { self.nodes.is_empty() }

    /// Follow the drawings of a new layout. They go on from where they were.
    pub(super) fn sync(&mut self, drawings: &HashMap<usize, Arc<Drawing>>, images: &mut Images, now: Instant) {
        let mut old = std::mem::take(&mut self.nodes);
        for (&node, drawing) in drawings.iter().filter(|(_, drawing)| drawing.moves()) {
            let Some(image) = images.get_mut(&node) else { continue };
            let motion = match old.remove(&node) {
                Some(motion) if motion.drawing.same(drawing) => {
                    if let Some(shown) = &motion.shown { *image = shown.clone(); }
                    motion
                }
                _ => Motion { drawing: drawing.clone(), timeline: RefCell::new(None), shown: None, due: Some(now) },
            };
            self.nodes.insert(node, motion);
        }
        self.rest = None;
    }

    pub(super) fn stop(&mut self) {
        for motion in self.nodes.values_mut() { motion.due = None; }
    }

    /// When one of the visible drawings changes.
    pub(super) fn next(&self, visible: &HashMap<usize, ClipRect>) -> Option<Instant> {
        let due = visible.keys().filter_map(|node| self.nodes.get(node)?.due).min()?;
        Some(self.rest.map_or(due, |rest| due.max(rest)))
    }

    /// Draw the visible drawings that are due, and return them. An error
    /// stops its drawing.
    pub(super) fn draw(&mut self, visible: &HashMap<usize, ClipRect>, images: &mut Images, now: Instant) -> (Vec<usize>, Option<String>) {
        let mut changed = Vec::new();
        let mut failed = None;
        if self.rest.is_some_and(|rest| now < rest) { return (changed, failed); }
        let mut due: Vec<(Instant, usize)> = visible.keys()
            .filter_map(|node| self.nodes.get(node)?.due.filter(|due| *due <= now).map(|due| (due, *node))).collect();
        due.sort_unstable();
        let begun = Instant::now();
        for (_, node) in due {
            if begun.elapsed() > TURN { break; }
            let Some(motion) = self.nodes.get_mut(&node) else { continue };
            match motion.draw(now) {
                Ok(bitmap) => {
                    images.insert(node, bitmap);
                    changed.push(node);
                }
                Err(error) => {
                    motion.due = None;
                    failed = Some(format!("Inline SVG animation stopped: {error}"));
                }
            }
        }
        self.rest_since(begun);
        (changed, failed)
    }

    /// Wait four times as long as the frame took.
    pub(super) fn rest_since(&mut self, begun: Instant) {
        self.rest = Some(Instant::now() + begun.elapsed() * 4);
    }
}

/// The wanted images that a window shows a part of, and that part in page
/// coordinates.
pub(super) fn visible_images(page: &layout::ViewportLayout, window: ClipRect, wanted: impl Fn(usize) -> bool) -> HashMap<usize, ClipRect> {
    let mut nodes: HashMap<usize, ClipRect> = HashMap::new();
    for (index, item) in page.items.iter().enumerate() {
        let (node, rectangle) = match *item {
            PaintItem::Image { node, x, y, width, height, .. } => (node, ClipRect::new(x, y, width, height)),
            PaintItem::Control(control) => {
                let rect = &page.controls[control];
                let icon = page.button_icons.get(&rect.node).map(|icon| icon.node);
                (icon.filter(|&icon| wanted(icon)).unwrap_or(rect.node), ClipRect::new(rect.x, rect.y, rect.width, rect.height))
            }
            _ => continue,
        };
        if !wanted(node) { continue; }
        let rectangle = rectangle.intersect(window);
        let rectangle = page.paint_clip(index).map_or(rectangle, |clip| rectangle.intersect(clip));
        if rectangle.right > rectangle.left && rectangle.bottom > rectangle.top {
            nodes.entry(node).and_modify(|old| *old = old.join(rectangle)).or_insert(rectangle);
        }
    }
    nodes
}

impl App {
    /// The images of the shown page that match, with the part in the window.
    pub(super) fn visible_images(&self, wanted: impl Fn(usize) -> bool) -> HashMap<usize, ClipRect> {
        if !self.images_enabled
            || self.view != View::Page
            || self.browser_panel.is_some()
            || self.resubmission.is_some()
            || self.pending.as_ref().is_some_and(|load| !load.committed)
        {
            return HashMap::new();
        }
        self.input_viewport().map_or_else(HashMap::new, |page|
            visible_images(page, ClipRect::new(0, self.scroll, self.width, self.viewport_height()), wanted))
    }

    pub(super) fn sync_svg_motions(&mut self) {
        let now = Instant::now();
        self.svg_motions.sync(&self.page.drawings, &mut self.images, now);
        self.poll_svg_motions(now);
    }

    pub(super) fn next_svg_frame(&self) -> Option<Instant> {
        if self.svg_motions.is_empty() { return None; }
        self.svg_motions.next(&self.visible_images(|node| self.svg_motions.has(node)))
    }

    pub(super) fn poll_svg_motions(&mut self, now: Instant) -> bool {
        if self.svg_motions.is_empty() { return false; }
        let visible = self.visible_images(|node| self.svg_motions.has(node));
        let (changed, failed) = self.svg_motions.draw(&visible, &mut self.images, now);
        self.note_motion_failure(failed);
        !changed.is_empty()
    }

    pub(super) fn note_motion_failure(&mut self, failed: Option<String>) {
        if let Some(error) = failed.filter(|_| self.events.try_reserve(1).is_ok()) { self.events.push(error); }
    }
}

#[cfg(test)]
#[path = "app_svg_animation_tests.rs"]
mod tests;
