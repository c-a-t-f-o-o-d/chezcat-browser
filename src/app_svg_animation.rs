//! Drawings and picture files of the page that change over time. A new frame
//! replaces pixels only, and never parses, scripts or reflows the page.
use super::document_paint::sharp::Prints;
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

impl Layer {
    /// Where the picture of a box is kept. Those that style sheets name are
    /// loaded like backgrounds.
    pub(super) fn of_image(node: usize) -> Self { if crate::css::generated_content::shown(node) { Self::Background } else { Self::Image } }
}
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
    /// What painting has drawn of the files at the sizes of their places.
    pub(super) prints: Prints,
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

    fn draw(&mut self, prints: &Prints, now: Instant) -> Result<Arc<Bitmap>, String> {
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
                (clock, Arc::new(drawing.frame(time, &self.timeline, &check)?))
            }
            Reel::File(animation, started) => {
                let film = animation.film.as_ref().ok_or("The SVG file has no source.")?;
                let time = since(*started);
                let picture = Arc::new(film.frame(time, &self.timeline, &check)?);
                // Painting draws this frame at the size of its place.
                prints.shows(animation, &picture, time);
                (Clock::new(*started), picture)
            }
        };
        self.due = self.timeline.borrow().as_ref().and_then(SvgTimeline::next)
            .and_then(|next| clock.reaches(next))
            .map(|due| due.max(now + PACE));
        Ok(self.shown.insert(bitmap).clone())
    }
}

impl Motion {
    /// When the next frame is due. Painting may have had much to do for the
    /// last one.
    fn due(&self, prints: &Prints) -> Option<Instant> {
        let rest = match &self.reel { Reel::File(animation, _) => prints.rest(animation), _ => None };
        self.due.map(|due| rest.map_or(due, |rest| due.max(rest)))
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
        // Painting draws the files that do not move.
        let moves = |animation: &Animation| animation.film.as_ref().is_none_or(crate::image::Film::moves);
        let files = films.iter().filter(|(_, (animation, _))| moves(animation)).map(|(&key, (animation, started))| (key, if animation.film.is_some() {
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
        self.prints.sweep();
        self.rest = None;
    }

    pub(super) fn stop(&mut self) {
        for motion in self.nodes.values_mut() { motion.due = None; }
    }

    /// When one of the visible pictures changes.
    pub(super) fn next(&self, visible: &HashMap<Key, ClipRect>) -> Option<Instant> {
        let due = visible.keys().filter_map(|key| self.nodes.get(key)?.due(&self.prints)).min()?;
        Some(self.rest.map_or(due, |rest| due.max(rest)))
    }

    /// Draw the visible pictures that are due. An error stops its picture.
    pub(super) fn draw(&mut self, visible: &HashMap<Key, ClipRect>, pictures: &mut Pictures<'_>, now: Instant) -> Drawn {
        let mut drawn = Drawn::default();
        if self.rest.is_some_and(|rest| now < rest) { return drawn; }
        let mut due: Vec<(Instant, Key)> = visible.keys()
            .filter_map(|key| self.nodes.get(key)?.due(&self.prints).filter(|due| *due <= now).map(|due| (due, *key))).collect();
        due.sort_unstable();
        let begun = Instant::now();
        for (_, key) in due {
            if begun.elapsed() > TURN { break; }
            let Some(motion) = self.nodes.get_mut(&key) else { continue };
            match motion.draw(&self.prints, now) {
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
pub(super) fn visible_pictures(page: &dyn ShownContent, window: ClipRect, wanted: impl Fn(Key) -> bool) -> HashMap<Key, ClipRect> {
    let mut nodes: HashMap<Key, ClipRect> = HashMap::new();
    for part in page.parts() {
        let keys = match part.kind {
            PartKind::Image(node) => [Some((node, Layer::of_image(node))), None],
            PartKind::Background(node) => [Some((node, Layer::Background)), None],
            PartKind::Control(node, icon) => {
                let icon = icon.map(|icon| (icon, Layer::Image));
                [icon.filter(|&icon| wanted(icon)).or(Some((node, Layer::Image))), Some((node, Layer::Background))]
            }
            _ => continue,
        };
        for key in keys.into_iter().flatten().filter(|&key| wanted(key)) {
            let rectangle = part.area.intersect(window);
            let rectangle = part.clip.map_or(rectangle, |clip| rectangle.intersect(clip));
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

    /// The picture files that are drawings, and backgrounds that move. The
    /// browser plays images with all their frames itself.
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
