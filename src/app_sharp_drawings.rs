//! Picture files that are drawings. Painting draws them at the size that the
//! page shows, so that they are sharp. The pictures of the page stay as they
//! are, and so do the sizes that layout and scripts read.
use crate::app::svg_animation::{Films, Layer};
use crate::css::{BackgroundSize, Length};
use crate::image::natural_size::Extent;
use crate::image::{Animation, Bitmap, Film, MAX_ANIMATION_PIXELS, MAX_DIMENSION, MAX_PIXELS};
use crate::javascript::ExecutionInterrupt;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// A drawing that needs more stays as it is.
const PATIENCE: Duration = Duration::from_secs(1);
/// All new drawings of one frame.
const TURN: Duration = Duration::from_secs(2);
/// The drawings of files that move, in one frame. One that needs more is
/// enlarged from then on, and goes on moving.
const MOVING: Duration = Duration::from_millis(250);

/// The sizes of one file that are kept while nothing shows them.
const UNSEEN: usize = 2;

/// What one page has drawn of its files. Another page with the same file has
/// its own, and the window of a page with a thread of its own has none. The
/// address of a file is its key.
#[derive(Default)]
pub(in crate::app) struct Prints(RefCell<HashMap<usize, Print>>);

struct Print {
    /// Keeps the address from being used again.
    file: Weak<Animation>,
    /// The frames that places show, and their times. A file can be in several
    /// places, which began at different times.
    frames: Vec<(Weak<Bitmap>, f64)>,
    /// The pixels of a frame that took too long. Larger ones are not tried.
    too_large: Option<usize>,
    /// Frames leave most of the time to the rest of the page.
    rest: Option<Instant>,
    drawn: Vec<Drawn>,
}

/// A file at another size.
struct Drawn {
    size: (usize, usize),
    zoom: f64,
    time: f64,
    /// None if it cannot be drawn.
    picture: Option<Arc<Bitmap>>,
    /// Whether the last frame showed it.
    seen: bool,
}

impl Prints {
    fn read<T>(&self, file: &Arc<Animation>, look: impl FnOnce(&Print) -> Option<T>) -> Option<T> {
        self.0.borrow().get(&(Arc::as_ptr(file) as usize)).and_then(look)
    }

    /// Without memory for a file, nothing about it is kept.
    fn change<T>(&self, file: &Arc<Animation>, change: impl FnOnce(&mut Print) -> T) -> Option<T> {
        let mut prints = self.0.borrow_mut();
        prints.try_reserve(1).ok()?;
        Some(change(prints.entry(Arc::as_ptr(file) as usize).or_insert_with(||
            Print { file: Arc::downgrade(file), frames: Vec::new(), too_large: None, rest: None, drawn: Vec::new() })))
    }

    /// Forget the files that the page no longer has.
    pub(in crate::app) fn sweep(&self) { self.0.borrow_mut().retain(|_, print| print.file.strong_count() > 0); }

    /// A place shows this picture as the frame of a time.
    pub(in crate::app) fn shows(&self, file: &Arc<Animation>, picture: &Arc<Bitmap>, time: f64) {
        self.change(file, |print| {
            print.frames.retain(|(picture, _)| picture.strong_count() > 0);
            if print.frames.try_reserve(1).is_ok() { print.frames.push((Arc::downgrade(picture), time)); }
        });
    }

    /// The time of a picture that a place shows. The first frame has none.
    fn time_of(&self, file: &Arc<Animation>, picture: &Bitmap) -> f64 {
        // A frame in the list keeps its address from being used again.
        self.read(file, |print| print.frames.iter().find(|(frame, _)| std::ptr::eq(frame.as_ptr(), picture)).map(|&(_, time)| time)).unwrap_or(0.0)
    }

    /// Whether frames of so many pixels are drawn in time.
    fn keeps_up(&self, file: &Arc<Animation>, pixels: usize) -> bool { self.read(file, |print| print.too_large).is_none_or(|large| pixels < large) }

    fn too_large(&self, file: &Arc<Animation>, pixels: usize) {
        self.change(file, |print| print.too_large = Some(print.too_large.map_or(pixels, |large| large.min(pixels))));
    }

    /// The next frame of a file waits until then.
    pub(in crate::app) fn rest(&self, file: &Arc<Animation>) -> Option<Instant> { self.read(file, |print| print.rest) }

    fn rest_until(&self, file: &Arc<Animation>, rest: Instant) { self.change(file, |print| print.rest = Some(rest)); }

    /// The kept picture of a size, if it was drawn before.
    fn drawn(&self, file: &Arc<Animation>, size: (usize, usize), zoom: f64, time: f64) -> Option<Option<Arc<Bitmap>>> {
        self.change(file, |print| {
            let found = print.drawn.iter_mut().find(|drawn| drawn.size == size && drawn.zoom == zoom && drawn.time == time)?;
            found.seen = true;
            Some(found.picture.clone())
        })?
    }

    /// Keep a picture. Later frames that no place shows any more go.
    fn keep(&self, file: &Arc<Animation>, size: (usize, usize), zoom: f64, time: f64, picture: Option<Arc<Bitmap>>) {
        self.change(file, |print| {
            let frames = &print.frames;
            print.drawn.retain(|drawn| drawn.time == 0.0 || frames.iter().any(|(frame, time)| *time == drawn.time && frame.strong_count() > 0));
            if print.drawn.try_reserve(1).is_ok() { print.drawn.push(Drawn { size, zoom, time, picture, seen: true }); }
        });
    }

    /// The pixels of all kept pictures.
    fn held(&self) -> usize {
        self.0.borrow().values().flat_map(|print| &print.drawn).filter_map(|drawn| Some(drawn.picture.as_ref()?.pixels.len())).sum()
    }

    /// After a frame, forget what it did not show, except the newest few.
    fn settle(&self, all: bool) {
        for print in self.0.borrow_mut().values_mut() {
            let mut extra = print.drawn.iter().filter(|drawn| !drawn.seen).count().saturating_sub(if all { 0 } else { UNSEEN });
            print.drawn.retain(|drawn| {
                let goes = !drawn.seen && extra > 0;
                extra -= usize::from(goes);
                !goes
            });
            for drawn in &mut print.drawn { drawn.seen = false; }
        }
    }
}

/// The drawings of one frame.
pub(in crate::app) struct Sharp<'a> {
    films: &'a Films,
    prints: &'a Prints,
    zoom: f32,
    interrupt: Option<&'a ExecutionInterrupt>,
    /// The time that new drawings have taken.
    spent: Cell<Duration>,
    /// The part of it for files that move.
    moving: Cell<Duration>,
    /// The pixels that the frame can still use.
    left: Cell<usize>,
}

impl<'a> Sharp<'a> {
    pub(in crate::app) fn new(films: &'a Films, prints: &'a Prints, zoom: f32, interrupt: Option<&'a ExecutionInterrupt>) -> Self {
        Self { films, prints, zoom, interrupt, spent: Cell::new(Duration::ZERO), moving: Cell::new(Duration::ZERO), left: Cell::new(MAX_ANIMATION_PIXELS) }
    }

    /// Whether a picture comes from a drawing that can be drawn again.
    pub(super) fn has(&self, node: usize, layer: Layer) -> bool { self.film(node, layer).is_some() }

    fn film(&self, node: usize, layer: Layer) -> Option<(&'a Arc<Animation>, &'a Film)> {
        if self.films.is_empty() { return None; }
        let (file, _) = self.films.get(&(node, layer))?;
        Some((file, file.film.as_ref()?))
    }

    /// The size of a background whose file has only a shape, or no size.
    /// https://www.w3.org/TR/css-backgrounds-3/#the-background-size
    pub(super) fn background_size(&self, node: usize, size: BackgroundSize) -> BackgroundSize {
        let whole = Length::Percent(100.0);
        let Some((file, film)) = self.film(node, Layer::Background) else { return size };
        let none = BackgroundSize::Dimensions([const { Length::Auto }; 2]);
        let size = if size == BackgroundSize::Auto { none.clone() } else { size };
        match (film.extent(), size.clone()) {
            (Extent::Shape(_), _) if size == none => BackgroundSize::Contain,
            (Extent::Sides(given), BackgroundSize::Dimensions(sides)) => {
                let own = file.frames.first().map_or([0; 2], |frame| [frame.bitmap.width, frame.bitmap.height]);
                BackgroundSize::Dimensions([0, 1].map(|axis| match sides[axis].clone() {
                    Length::Auto if given[axis] => Length::Px(own[axis] as f32),
                    Length::Auto => whole.clone(),
                    side => side,
                }))
            }
            (Extent::Sides(_), _) => BackgroundSize::Dimensions([whole.clone(), whole]),
            _ => size,
        }
    }

    /// The picture of a node for a place of this size. None leaves the one
    /// that the page has.
    pub(super) fn picture(&self, node: usize, layer: Layer, bitmap: &Bitmap, size: (f64, f64)) -> Option<Arc<Bitmap>> {
        let ((file, film), prints) = (self.film(node, layer)?, self.prints);
        let whole = (size.0.round().max(1.0), size.1.round().max(1.0));
        if !(whole.0 * whole.1).is_finite() || (bitmap.width as f64, bitmap.height as f64) == whole { return None; }
        // A very large place gets the largest picture that is allowed.
        let part = (MAX_PIXELS as f64 / (whole.0 * whole.1)).sqrt().min(MAX_DIMENSION as f64 / whole.0.max(whole.1)).min(1.0);
        let side = |side: f64| if part < 1.0 { (side * part).floor().max(1.0) as usize } else { side as usize };
        let size = (side(whole.0), side(whole.1));
        let left = self.left.get().checked_sub(size.0 * size.1)?;
        let zoom = f64::from(self.zoom) * part;
        let (moves, time) = (film.moves(), if film.moves() { prints.time_of(file, bitmap) } else { 0.0 });
        if moves && !prints.keeps_up(file, size.0 * size.1) { return None; }
        let picture = match prints.drawn(file, size, zoom, time) {
            Some(picture) => picture?,
            None => {
                if self.spent.get() >= TURN { return None; }
                let begun = Instant::now();
                let patience = if moves { MOVING.saturating_sub(self.moving.get()) } else { PATIENCE };
                let cancelled = || self.interrupt.is_some_and(ExecutionInterrupt::is_cancelled);
                let check = || if cancelled() || begun.elapsed() > patience { Err("SVG drawing time limit reached.".into()) } else { Ok(()) };
                let picture = film.at_size(size, zoom, time, &check).ok().map(Arc::new);
                self.spent.set(self.spent.get() + begun.elapsed());
                if picture.is_none() && cancelled() { return None; }
                if moves {
                    self.moving.set(self.moving.get() + begun.elapsed());
                    if picture.is_none() { prints.too_large(file, size.0 * size.1); }
                }
                prints.keep(file, size, zoom, time, picture.clone());
                picture?
            }
        };
        self.left.set(left);
        Some(picture)
    }

    /// Forget what no longer shows, when the drawings of the page hold more
    /// than one frame can use.
    pub(in crate::app) fn finish(self) {
        self.prints.sweep();
        self.prints.settle(self.prints.held() > MAX_ANIMATION_PIXELS);
        let spent = self.moving.get();
        if spent.is_zero() { return; }
        // Wait four times as long as the frame took.
        let rest = Instant::now() + spent * 4;
        for (file, _) in self.films.values().filter(|(file, _)| file.film.as_ref().is_some_and(Film::moves)) { self.prints.rest_until(file, rest); }
    }
}

#[cfg(test)]
#[path = "app_sharp_drawings_tests.rs"]
mod tests;
