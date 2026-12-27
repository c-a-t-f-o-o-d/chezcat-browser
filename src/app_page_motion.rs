//! Moving pictures of a page that a document worker paints. The worker paints
//! their part of the last frame again, without a layout and without a new
//! view for input.
use super::page_document::PageDocument;
use super::page_presentation::RasterInputs;
use super::page_worker::{Command, PageKey, Refusal, Ticket};
use super::svg_animation::{show, visible_pictures, Films, Layer, Motions, Pictures};
use super::*;
use crate::drawing_targets::Targets;
use crate::javascript::ExecutionInterrupt;
use crate::paint::ClipRect;
use std::sync::Arc;
use std::time::{Duration, Instant};

type Images = HashMap<usize, Arc<Bitmap>>;

/// Separate areas of one repaint. More become one area around all.
const MAX_AREAS: usize = 4;

/// What it takes to paint the last frame again.
pub(super) struct Stage {
    pub(super) revision: u64,
    pub(super) raster: Arc<RasterInputs<'static>>,
    pub(super) viewport: Arc<layout::ViewportLayout>,
    pub(super) scroll: i32,
    pub(super) links: HashMap<usize, u32>,
    pub(super) images: Images,
    pub(super) backgrounds: Images,
    pub(super) matches: Vec<Selection>,
    pub(super) match_index: usize,
    pub(super) focus_ring: Option<usize>,
}

/// The moving drawings of a document, and its last frame if it has any.
#[derive(Default)]
pub(super) struct PageMotion {
    pub(super) motions: Motions,
    pub(super) stage: Option<Stage>,
}

pub(crate) struct Request {
    revision: u64,
    /// Pictures with a new frame, which the browser decodes and times. They
    /// are copies, so that a request stays plain data.
    pictures: Vec<(usize, Bitmap)>,
}
#[cfg(test)]
crate::wire::wire!(struct Request { revision, pictures });

/// New pixels of a frame.
#[derive(Default)]
pub(crate) struct Moved {
    revision: u64,
    areas: Vec<(ClipRect, Vec<u32>)>,
    /// What the pointer can meet in drawings with a new frame.
    targets: Vec<(usize, Option<Arc<Targets>>)>,
    due: Option<Instant>,
    failed: Option<String>,
}
#[cfg(test)]
crate::wire::wire!(struct Moved { revision, areas, targets, due, failed });

impl std::fmt::Debug for Moved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Moved").field("revision", &self.revision).field("areas", &self.areas.len()).finish_non_exhaustive()
    }
}

/// One area for each picture, joined where they meet.
fn areas(parts: impl Iterator<Item = ClipRect>) -> Vec<ClipRect> {
    let mut out: Vec<ClipRect> = Vec::new();
    for mut part in parts {
        while let Some(at) = out.iter().position(|other| {
            let both = other.intersect(part);
            both.right > both.left && both.bottom > both.top
        }) {
            part = part.join(out.swap_remove(at));
        }
        out.push(part);
    }
    if out.len() > MAX_AREAS {
        let all = out.iter().copied().reduce(ClipRect::join);
        out = all.into_iter().collect();
    }
    out
}

impl PageMotion {
    /// Bring the drawings of a new layout to the current time. Returns when
    /// the next one changes, and what stopped.
    pub(super) fn begin(&mut self, viewport: &layout::ViewportLayout, window: ClipRect, films: &Films, mut pictures: Pictures<'_>) -> (Option<Instant>, Option<String>) {
        let now = Instant::now();
        self.motions.sync(viewport, films, &mut pictures, now);
        if self.motions.is_empty() { return (None, None); }
        let visible = visible_pictures(viewport, window, |key| self.motions.has(key));
        let drawn = self.motions.draw(&visible, &mut pictures, now);
        show(viewport, &drawn.times);
        (self.motions.next(&visible), drawn.failed)
    }
}

impl PageDocument {
    pub(super) fn move_pictures(&mut self, request: Request, interrupt: &ExecutionInterrupt) -> Moved {
        let mut moved = Moved { revision: request.revision, ..Moved::default() };
        let Some(stage) = self.motion.stage.as_mut().filter(|stage| stage.revision == request.revision) else { return moved };
        let begun = Instant::now();
        let raster = stage.raster.clone();
        let window = raster.window(stage.scroll);
        let sent: Vec<_> = request.pictures.iter().map(|(node, _)| (*node, Layer::Image)).collect();
        stage.images.extend(request.pictures.into_iter().map(|(node, bitmap)| (node, Arc::new(bitmap))));
        let motions = &mut self.motion.motions;
        let visible = visible_pictures(&*stage.viewport, window, |key| motions.has(key) || sent.contains(&key));
        let drawn = motions.draw(&visible, &mut Pictures { images: &mut stage.images, backgrounds: &mut stage.backgrounds }, begun);
        moved.failed = drawn.failed;
        show(&stage.viewport, &drawn.times);
        moved.targets = drawn.times.iter().filter_map(|(node, _)| Some((*node, stage.viewport.drawings.get(node)?.targets()))).collect();
        let mut changed = drawn.changed;
        changed.extend(sent);
        for area in areas(changed.iter().filter_map(|key| visible.get(key)).map(|part| raster.on_canvas(*part, stage.scroll))) {
            let Some(paint) = raster.paint(&self.document, &self.forms, self.scripting.as_ref(), &stage.viewport, stage.scroll,
                &stage.links, &stage.images, &stage.backgrounds, &stage.matches, stage.match_index, stage.focus_ring, &motions.prints, Some(interrupt), Some(area)) else { break };
            if paint.refused { break; }
            let area = area.intersect(ClipRect::new(0, 0, paint.canvas.width as i32, paint.canvas.height as i32));
            let mut pixels = Vec::new();
            if area.right <= area.left || pixels.try_reserve_exact((area.right - area.left) as usize * (area.bottom - area.top) as usize).is_err() { continue; }
            for row in area.top as usize..area.bottom as usize {
                let start = row * paint.canvas.width;
                pixels.extend_from_slice(&paint.canvas.pixels[start + area.left as usize..start + area.right as usize]);
            }
            moved.areas.push((area, pixels));
        }
        if !changed.is_empty() { motions.rest_since(begun); }
        moved.due = motions.next(&visible);
        moved
    }
}

/// The side of the window, for one document worker.
#[derive(Default)]
pub(super) struct NativeMotion {
    due: Option<Instant>,
    ticket: Option<Ticket>,
    pictures: Images,
}

impl NativeMotion {
    pub(super) fn in_flight(&self) -> bool { self.ticket.is_some() }

    /// A new frame shows every picture as it was when the frame was requested.
    /// A request to an earlier worker or document is not waited for.
    pub(super) fn follow(&mut self, due: Option<Instant>, page_key: PageKey, continued: bool) {
        if !continued { self.pictures.clear(); }
        if self.ticket.is_some_and(|ticket| ticket.page_key != page_key) { self.ticket = None; }
        self.wait(due);
    }

    fn wait(&mut self, due: Option<Instant>) {
        self.due = if self.pictures.is_empty() { due } else { Some(Instant::now()) };
    }
}

impl App {
    /// When the worker has to paint a moving picture.
    pub(super) fn native_motion_due(&self) -> Option<Instant> {
        let motion = &self.native_page.motion;
        // The next complete frame shows them as well.
        if motion.ticket.is_some() || !self.visibility.visible || self.native_scroll_waiting() || self.native_page_stopped()
            || self.view != View::Page || !self.images_enabled {
            return None;
        }
        self.native_page_frame()?;
        motion.due
    }

    pub(super) fn native_picture_changed(&mut self, node: usize, now: Instant) {
        if !self.native_page_active() { return; }
        let Some(bitmap) = self.images.get(&node) else { return };
        let motion = &mut self.native_page.motion;
        motion.pictures.insert(node, bitmap.clone());
        motion.due = Some(motion.due.map_or(now, |due| due.min(now)));
    }

    pub(super) fn poll_native_motion(&mut self, now: Instant) {
        if self.native_motion_due().is_none_or(|due| due > now) { return; }
        let Some((page_key, frame)) = self.native_page_key().zip(self.native_page_frame()) else { return };
        let pictures = self.native_page.motion.pictures.iter().map(|(node, shown)| {
            (*node, Bitmap { width: shown.width, height: shown.height, pixels: shown.pixels.clone() })
        }).collect();
        let request = Request { revision: frame.revision, pictures };
        match self.try_native_page_command(Command::Animate(page_key, Box::new(request))) {
            Ok(ticket) => {
                self.native_page.motion.pictures.clear();
                self.native_page.motion.ticket = Some(ticket);
            }
            Err((reason, _)) => {
                self.native_page.motion.due = (reason == Refusal::Busy).then(|| now + Duration::from_millis(16));
            }
        }
    }

    /// Whatever became of it, a finished request allows the next one.
    pub(super) fn retire_native_motion(&mut self, ticket: Ticket) {
        if self.native_page.motion.ticket == Some(ticket) { self.native_page.motion.ticket = None; }
    }

    pub(super) fn accept_native_motion(&mut self, ticket: Ticket, moved: Moved) {
        let Some(frame) = self.native_page.shown_frame(ticket.page_key).filter(|frame| frame.revision == moved.revision) else { return };
        let (width, height) = (frame.canvas.width, frame.canvas.height);
        for (area, pixels) in moved.areas {
            let (left, right) = (area.left as usize, area.right as usize);
            if right > width || area.bottom as usize > height { continue; }
            for (row, line) in (area.top as usize..).zip(pixels.chunks_exact(right - left)) {
                frame.canvas.pixels[row * width + left..row * width + right].copy_from_slice(line);
            }
        }
        for (node, targets) in moved.targets {
            match targets {
                Some(targets) => { frame.shown.aims.drawings.insert(node, targets); }
                None => { frame.shown.aims.drawings.remove(&node); }
            }
        }
        self.native_page.motion.wait(moved.due);
        self.note_motion_failure(moved.failed);
    }
}
