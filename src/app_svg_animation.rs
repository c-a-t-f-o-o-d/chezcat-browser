//! Drawings and picture files of the page that change over time. A new frame
//! replaces pixels only, and never parses, scripts or reflows the page.
use super::*;
use crate::image::{Animation, Drawing, SvgTimeline};
use crate::html::svg_time::Clock;
use crate::paint::ClipRect;
use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

type Images = HashMap<usize, Arc<Bitmap>>;

/// Where a page shows a picture of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Layer { Image, Background }
pub(super) type Key = (usize, Layer);

/// Moving picture files and when they began.
pub(super) type Films = HashMap<Key, (Arc<Animation>, Instant)>;

/// The shortest time between two frames.
const PACE: Duration = Duration::from_millis(16);
/// A drawing that needs more for one frame stops at its last one.
const PATIENCE: Duration = Duration::from_millis(250);
/// New frames start until this time has passed. The others wait a turn.
const TURN: Duration = Duration::from_millis(12);

enum Reel {
    Drawing(Arc<Drawing>),
    File(Arc<Animation>, Instant),
    /// A file with all its frames.
    Frames(animation::Playback),
}

struct Motion {
    reel: Reel,
    timeline: RefCell<Option<SvgTimeline>>,
    /// The time of the frame, for drawings.
    time: Option<f64>,
    shown: Option<Arc<Bitmap>>,
    due: Option<Instant>,
}

/// The moving pictures of one document.
#[derive(Default)]
pub(super) struct Motions {
    nodes: HashMap<Key, Motion>,
    /// Frames leave most of the time to the rest of the page.
    rest: Option<Instant>,
}

/// The current pictures of a page.
pub(super) struct Pictures<'a> {
    pub(super) images: &'a mut Images,
    pub(super) backgrounds: &'a mut Images,
}

impl Pictures<'_> {
    fn layer(&mut self, layer: Layer) -> &mut Images {
        match layer { Layer::Image => self.images, Layer::Background => self.backgrounds }
    }
}

/// What a turn has drawn.
#[derive(Default)]
pub(super) struct Drawn {
    pub(super) changed: Vec<Key>,
    /// The times of drawings, for the pointer.
    pub(super) times: Vec<(usize, f64)>,
    pub(super) failed: Option<String>,
}

/// Tell the drawings of a page which frames it shows.
pub(super) fn show(page: &layout::ViewportLayout, times: &[(usize, f64)]) {
    for (node, time) in times {
        if let Some(drawing) = page.drawings.get(node) { drawing.show(*time); }
    }
}

impl Motion {
    fn new(reel: Reel, now: Instant) -> Self { Self { reel, timeline: RefCell::new(None), time: None, shown: None, due: Some(now) } }

    fn draw(&mut self, now: Instant) -> Result<Arc<Bitmap>, String> {
        let begun = Instant::now();
        let check = || if begun.elapsed() > PATIENCE { Err("SVG animation frame time limit reached.".into()) } else { Ok(()) };
        let since = |started: Instant| now.saturating_duration_since(started).as_secs_f64();
        let (clock, bitmap) = match &mut self.reel {
            Reel::Frames(player) => {
                player.advance(now);
                self.due = player.deadline();
                return Ok(self.shown.insert(player.shown()).clone());
            }
            Reel::Drawing(drawing) => {
                let clock = drawing.clock();
                let time = clock.at(now);
                self.time = Some(time);
                (clock, drawing.frame(time, &self.timeline, &check)?)
            }
            Reel::File(animation, started) => {
                let film = animation.film.as_ref().ok_or("The SVG file has no source.")?;
                (Clock::new(*started), film.frame(since(*started), &self.timeline, &check)?)
            }
        };
        self.due = self.timeline.borrow().as_ref().and_then(SvgTimeline::next)
            .and_then(|next| clock.reaches(next))
            .map(|due| due.max(now + PACE));
        Ok(self.shown.insert(Arc::new(bitmap)).clone())
    }
}

impl Motions {
    pub(super) fn has(&self, key: Key) -> bool { self.nodes.contains_key(&key) }

    pub(super) fn is_empty(&self) -> bool { self.nodes.is_empty() }

    /// Follow the pictures of a new layout. They go on from where they were.
    pub(super) fn sync(&mut self, page: &layout::ViewportLayout, films: &Films, pictures: &mut Pictures<'_>, now: Instant) {
        let mut old = std::mem::take(&mut self.nodes);
        let drawings = page.drawings.iter().filter(|(_, drawing)| drawing.moves())
            .map(|(&node, drawing)| ((node, Layer::Image), Reel::Drawing(drawing.clone())));
        let files = films.iter().map(|(&key, (animation, started))| (key, if animation.film.is_some() {
            Reel::File(animation.clone(), *started)
        } else { Reel::Frames(animation::Playback::new(animation.clone(), *started, now)) }));
        for (key, reel) in drawings.chain(files) {
            let Some(picture) = pictures.layer(key.1).get_mut(&key.0) else { continue };
            let kept = old.remove(&key).filter(|motion| match (&motion.reel, &reel) {
                (Reel::Drawing(old), Reel::Drawing(new)) => old.same(new),
                (Reel::File(old, begun), Reel::File(new, started)) => Arc::ptr_eq(old, new) && begun == started,
                (Reel::Frames(old), Reel::Frames(new)) => old.same(new),
                _ => false,
            });
            let motion = match kept {
                Some(mut motion) => {
                    if let Some(shown) = &motion.shown { *picture = shown.clone(); }
                    if let (Reel::Drawing(drawing), Some(time)) = (&reel, motion.time) { drawing.show(time); }
                    motion.reel = reel;
                    motion
                }
                None => Motion::new(reel, now),
            };
            self.nodes.insert(key, motion);
        }
        self.rest = None;
    }

    pub(super) fn stop(&mut self) {
        for motion in self.nodes.values_mut() { motion.due = None; }
    }

    /// When one of the visible pictures changes.
    pub(super) fn next(&self, visible: &HashMap<Key, ClipRect>) -> Option<Instant> {
        let due = visible.keys().filter_map(|key| self.nodes.get(key)?.due).min()?;
        Some(self.rest.map_or(due, |rest| due.max(rest)))
    }

    /// Draw the visible pictures that are due. An error stops its picture.
    pub(super) fn draw(&mut self, visible: &HashMap<Key, ClipRect>, pictures: &mut Pictures<'_>, now: Instant) -> Drawn {
        let mut drawn = Drawn::default();
        if self.rest.is_some_and(|rest| now < rest) { return drawn; }
        let mut due: Vec<(Instant, Key)> = visible.keys()
            .filter_map(|key| self.nodes.get(key)?.due.filter(|due| *due <= now).map(|due| (due, *key))).collect();
        due.sort_unstable();
        let begun = Instant::now();
        for (_, key) in due {
            if begun.elapsed() > TURN { break; }
            let Some(motion) = self.nodes.get_mut(&key) else { continue };
            match motion.draw(now) {
                Ok(bitmap) => {
                    pictures.layer(key.1).insert(key.0, bitmap);
                    drawn.changed.push(key);
                    drawn.times.extend(motion.time.map(|time| (key.0, time)));
                }
                Err(error) => {
                    motion.due = None;
                    drawn.failed = Some(format!("SVG animation stopped: {error}"));
                }
            }
        }
        self.rest_since(begun);
        drawn
    }

    /// Wait four times as long as the frame took.
    pub(super) fn rest_since(&mut self, begun: Instant) {
        self.rest = Some(Instant::now() + begun.elapsed() * 4);
    }
}

/// The wanted pictures that a window shows a part of, and that part in page
/// coordinates.
pub(super) fn visible_pictures(page: &layout::ViewportLayout, window: ClipRect, wanted: impl Fn(Key) -> bool) -> HashMap<Key, ClipRect> {
    let mut nodes: HashMap<Key, ClipRect> = HashMap::new();
    for (index, item) in page.items.iter().enumerate() {
        let (keys, rectangle) = match *item {
            PaintItem::Image { node, x, y, width, height, .. } => ([Some((node, Layer::Image)), None], ClipRect::new(x, y, width, height)),
            PaintItem::Background { node, x, y, width, height, .. } => ([Some((node, Layer::Background)), None], ClipRect::new(x, y, width, height)),
            PaintItem::Control(control) => {
                let rect = &page.controls[control];
                let icon = page.button_icons.get(&rect.node).map(|icon| (icon.node, Layer::Image));
                ([icon.filter(|&icon| wanted(icon)).or(Some((rect.node, Layer::Image))), Some((rect.node, Layer::Background))],
                    ClipRect::new(rect.x, rect.y, rect.width, rect.height))
            }
            _ => continue,
        };
        for key in keys.into_iter().flatten().filter(|&key| wanted(key)) {
            let rectangle = rectangle.intersect(window);
            let rectangle = page.paint_clip(index).map_or(rectangle, |clip| rectangle.intersect(clip));
            if rectangle.right > rectangle.left && rectangle.bottom > rectangle.top {
                nodes.entry(key).and_modify(|old| *old = old.join(rectangle)).or_insert(rectangle);
            }
        }
    }
    nodes
}

impl App {
    /// The pictures of the shown page that match, with the part in the window.
    pub(super) fn visible_pictures(&self, wanted: impl Fn(Key) -> bool) -> HashMap<Key, ClipRect> {
        if !self.images_enabled
            || self.view != View::Page
            || self.browser_panel.is_some()
            || self.resubmission.is_some()
            || self.pending.as_ref().is_some_and(|load| !load.committed)
        {
            return HashMap::new();
        }
        self.input_viewport().map_or_else(HashMap::new, |page|
            visible_pictures(page, ClipRect::new(0, self.scroll, self.width, self.viewport_height()), wanted))
    }

    /// The picture files that move, except images with all their frames, which
    /// the browser plays itself.
    pub(super) fn films(&self) -> Films {
        let images = self.animations.iter().filter_map(|(&node, player)| player.film().map(|film| ((node, Layer::Image), film)));
        let backgrounds = self.background_animations.iter().filter(|(node, _)| self.backgrounds.contains_key(node))
            .map(|(&node, film)| ((node, Layer::Background), film.clone()));
        images.chain(backgrounds).collect()
    }

    pub(super) fn sync_svg_motions(&mut self) {
        // The document worker moves the pictures of its own pages.
        if self.native_page_active() { return; }
        let (now, films) = (Instant::now(), self.films());
        self.svg_motions.sync(&self.page, &films, &mut Pictures { images: &mut self.images, backgrounds: &mut self.backgrounds }, now);
        self.poll_svg_motions(now);
    }

    pub(super) fn next_svg_frame(&self) -> Option<Instant> {
        if self.svg_motions.is_empty() || self.native_page_active() { return None; }
        self.svg_motions.next(&self.visible_pictures(|key| self.svg_motions.has(key)))
    }

    pub(super) fn poll_svg_motions(&mut self, now: Instant) -> bool {
        if self.svg_motions.is_empty() || self.native_page_active() { return false; }
        let visible = self.visible_pictures(|key| self.svg_motions.has(key));
        let drawn = self.svg_motions.draw(&visible, &mut Pictures { images: &mut self.images, backgrounds: &mut self.backgrounds }, now);
        show(&self.page, &drawn.times);
        self.note_motion_failure(drawn.failed);
        !drawn.changed.is_empty()
    }

    pub(super) fn note_motion_failure(&mut self, failed: Option<String>) {
        if let Some(error) = failed.filter(|_| self.events.try_reserve(1).is_ok()) { self.events.push(error); }
    }
}

#[cfg(test)]
#[path = "app_svg_animation_tests.rs"]
mod tests;
