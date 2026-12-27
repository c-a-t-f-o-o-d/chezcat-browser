//! Picture files that are drawings. Painting draws them at the size that the
//! page shows, so that they are sharp. The pictures of the page stay as they
//! are, and so do the sizes that layout and scripts read.
use crate::app::svg_animation::{Films, Layer};
use crate::css::{BackgroundSize, Length};
use crate::image::natural_size::Extent;
use crate::image::{Bitmap, Film, MAX_ANIMATION_PIXELS, MAX_DIMENSION, MAX_PIXELS};
use crate::javascript::ExecutionInterrupt;
use std::cell::Cell;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A drawing that needs more stays as it is.
const PATIENCE: Duration = Duration::from_secs(1);
/// All new drawings of one frame.
const TURN: Duration = Duration::from_secs(2);
/// The drawings of files that move, in one frame. One that needs more is
/// enlarged from then on, and goes on moving.
const MOVING: Duration = Duration::from_millis(250);

/// The drawings of one frame.
pub(in crate::app) struct Sharp<'a> {
    films: &'a Films,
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
    pub(in crate::app) fn new(films: &'a Films, zoom: f32, interrupt: Option<&'a ExecutionInterrupt>) -> Self {
        Self { films, zoom, interrupt, spent: Cell::new(Duration::ZERO), moving: Cell::new(Duration::ZERO), left: Cell::new(MAX_ANIMATION_PIXELS) }
    }

    /// Whether a picture comes from a drawing that can be drawn again.
    pub(super) fn has(&self, node: usize, layer: Layer) -> bool { self.film(node, layer).is_some() }

    fn film(&self, node: usize, layer: Layer) -> Option<&'a Film> {
        if self.films.is_empty() { return None; }
        self.films.get(&(node, layer))?.0.film.as_ref()
    }

    /// The size of a background whose file has only a shape, or no size.
    /// https://www.w3.org/TR/css-backgrounds-3/#the-background-size
    pub(super) fn background_size(&self, node: usize, size: BackgroundSize) -> BackgroundSize {
        let whole = Length::Percent(100.0);
        let Some((file, film)) = self.films.get(&(node, Layer::Background)).and_then(|(file, _)| Some((file, file.film.as_ref()?))) else { return size };
        let none = BackgroundSize::Dimensions([Length::Auto; 2]);
        let size = if size == BackgroundSize::Auto { none } else { size };
        match (film.extent(), size) {
            (Extent::Shape(_), _) if size == none => BackgroundSize::Contain,
            (Extent::Sides(given), BackgroundSize::Dimensions(sides)) => {
                let own = file.frames.first().map_or([0; 2], |frame| [frame.bitmap.width, frame.bitmap.height]);
                BackgroundSize::Dimensions([0, 1].map(|axis| match sides[axis] {
                    Length::Auto if given[axis] => Length::Px(own[axis] as f32),
                    Length::Auto => whole,
                    side => side,
                }))
            }
            (Extent::Sides(_), _) => BackgroundSize::Dimensions([whole; 2]),
            _ => size,
        }
    }

    /// The picture of a node for a place of this size. None leaves the one
    /// that the page has.
    pub(super) fn picture(&self, node: usize, layer: Layer, bitmap: &Bitmap, size: (f64, f64)) -> Option<Arc<Bitmap>> {
        let film = self.film(node, layer)?;
        let whole = (size.0.round().max(1.0), size.1.round().max(1.0));
        if !(whole.0 * whole.1).is_finite() || (bitmap.width as f64, bitmap.height as f64) == whole { return None; }
        // A very large place gets the largest picture that is allowed.
        let part = (MAX_PIXELS as f64 / (whole.0 * whole.1)).sqrt().min(MAX_DIMENSION as f64 / whole.0.max(whole.1)).min(1.0);
        let side = |side: f64| if part < 1.0 { (side * part).floor().max(1.0) as usize } else { side as usize };
        let size = (side(whole.0), side(whole.1));
        let left = self.left.get().checked_sub(size.0 * size.1)?;
        let zoom = f64::from(self.zoom) * part;
        let (moves, time) = (film.moves(), if film.moves() { film.time_of(bitmap) } else { 0.0 });
        if moves && !film.keeps_up(size.0 * size.1) { return None; }
        let picture = match film.drawn(size, zoom, time) {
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
                    if picture.is_none() { film.too_large(size.0 * size.1); }
                }
                film.keep(size, zoom, time, picture.clone());
                picture?
            }
        };
        self.left.set(left);
        Some(picture)
    }

    /// Forget what no longer shows, when the drawings of the page hold more
    /// than one frame can use.
    pub(in crate::app) fn finish(self) {
        let films = || self.films.values().filter_map(|(animation, _)| animation.film.as_ref());
        let held: usize = films().map(Film::held).sum();
        // Wait four times as long as the frame took.
        let rest = Some(self.moving.get()).filter(|spent| !spent.is_zero()).map(|spent| Instant::now() + spent * 4);
        for film in films() {
            film.settle(held > MAX_ANIMATION_PIXELS);
            if let Some(rest) = rest.filter(|_| film.moves()) { film.rest_until(rest); }
        }
    }
}

#[cfg(test)]
#[path = "app_sharp_drawings_tests.rs"]
mod tests;
