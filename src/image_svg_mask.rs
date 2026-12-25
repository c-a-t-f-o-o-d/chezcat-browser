//! Mask layers and how they combine.
//! https://www.w3.org/TR/css-masking-1/#positioned-masks
use super::clip_shape::{slashes, Words};
use super::*;

/// How a layer combines with the layers below it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Composite {
    #[default]
    Add,
    Subtract,
    Intersect,
    Exclude,
}

impl Composite {
    /// The parts of the layer and of those below it that remain.
    /// https://www.w3.org/TR/compositing-1/#porterduffcompositingoperators
    fn combine(self, layer: f64, below: f64) -> f64 {
        match self {
            Self::Add => layer + below * (1. - layer),
            Self::Subtract => layer * (1. - below),
            Self::Intersect => layer * below,
            Self::Exclude => layer * (1. - below) + below * (1. - layer),
        }
    }
}

/// The mask properties of an element. A list that is absent has its initial
/// value, and a short list repeats.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Masks {
    /// The identifier of the `mask` element of each layer, the top one first.
    /// A layer without one is transparent.
    layers: Option<Arc<[Option<Arc<str>>]>>,
    /// Whether a layer uses its alpha or luminance. None leaves that to the
    /// `mask` element.
    modes: Option<Arc<[Option<bool>]>>,
    composites: Option<Arc<[Composite]>>,
}

const MODES: [&str; 3] = ["match-source", "alpha", "luminance"];
const COMPOSITES: [&str; 4] = ["add", "subtract", "intersect", "exclude"];
const BOXES: [&str; 7] = ["border-box", "padding-box", "content-box", "margin-box", "fill-box", "stroke-box", "view-box"];

fn mode(at: usize) -> Option<bool> {
    [None, Some(true), Some(false)][at]
}

fn composite(at: usize) -> Composite {
    [Composite::Add, Composite::Subtract, Composite::Intersect, Composite::Exclude][at]
}

/// The value for a layer of a list that repeats.
fn turn<T: Copy + Default>(list: &Option<Arc<[T]>>, at: usize) -> T {
    list.as_ref().map_or_else(T::default, |list| list[at % list.len()])
}

/// One value of each layer in a value with commas.
fn each<T>(text: &str, units: length::Units, failure: &mut Option<String>, read: impl Fn(&mut Words) -> Option<T>) -> Option<Vec<T>> {
    length::pieces(text, |c| c == ',')
        .map(|part| {
            let mut words = Words::new(part, units, failure)?;
            let value = read(&mut words)?;
            words.done()?;
            Some(value)
        })
        .collect()
}

/// `none` or the address of a `mask` element.
fn reference(words: &mut Words) -> Option<Option<Arc<str>>> {
    if words.keyword(&["none"]).is_some() {
        return Some(None);
    }
    const IMAGES: [&str; 6] = ["gradient(", "image(", "image-set(", "cross-fade(", "element(", "paint("];
    let word = words.peek()?.to_ascii_lowercase();
    if IMAGES.iter().any(|name| word.split_once('(').is_some_and(|(start, _)| name.strip_suffix('(').is_some_and(|name| start.ends_with(name)))) {
        words.fail("SVG mask images are not implemented.");
        return None;
    }
    let (id, rest) = crate::svg_reference::leading_url(words.peek()?)?;
    rest.is_empty().then(|| Some(id.into())).inspect(|_| words.skip())
}

fn repeat(words: &mut Words) -> Option<()> {
    if words.keyword(&["repeat-x", "repeat-y"]).is_none() {
        const STYLES: [&str; 4] = ["repeat", "space", "round", "no-repeat"];
        words.keyword(&STYLES)?;
        words.keyword(&STYLES);
    }
    Some(())
}

fn size(words: &mut Words) -> Option<()> {
    if words.keyword(&["cover", "contain"]).is_some() {
        return Some(());
    }
    let mut side = || if words.keyword(&["auto"]).is_some() { Some(()) } else { words.length()?.nonnegative().map(|_| ()) };
    side()?;
    side();
    Some(())
}

/// One layer of the shorthand. Its parts can have any order.
fn layer(words: &mut Words) -> Option<(Option<Arc<str>>, Option<bool>, Composite)> {
    let (mut image, mut way, mut operator) = (None, None, None);
    let (mut position, mut repeated, mut boxes) = (false, false, 0);
    while words.peek().is_some() {
        let left = words.left();
        if let Some(at) = words.keyword(&MODES) {
            if way.replace(mode(at)).is_some() { return None; }
        } else if let Some(at) = words.keyword(&COMPOSITES) {
            if operator.replace(composite(at)).is_some() { return None; }
        } else if words.keyword(&BOXES).is_some() || words.keyword(&["no-clip"]).is_some() {
            boxes += 1;
        } else if !position && words.position().is_some() {
            position = true;
            if words.keyword(&["/"]).is_some() { size(words)?; }
        } else if words.left() != left {
            // A position with an error.
            return None;
        } else if !repeated && repeat(words).is_some() {
            repeated = true;
        } else if image.replace(reference(words)?).is_some() {
            return None;
        }
    }
    let empty = image.is_none() && way.is_none() && operator.is_none() && !position && !repeated && boxes == 0;
    (!empty && boxes <= 2).then(|| (image.flatten(), way.flatten(), operator.unwrap_or_default()))
}

impl Masks {
    pub(super) fn used(&self) -> bool {
        self.layers.is_some()
    }

    pub(super) fn copy(&mut self, from: &Self, key: &str) {
        match key {
            "mask" => *self = from.clone(),
            "mask-image" => self.layers = from.layers.clone(),
            "mask-mode" => self.modes = from.modes.clone(),
            "mask-composite" => self.composites = from.composites.clone(),
            _ => {}
        }
    }

    /// Set a property. `Ok(false)` is an invalid value.
    pub(super) fn apply(&mut self, key: &str, text: &str, units: length::Units) -> ImageResult<bool> {
        let text = &slashes(text);
        let mut failure = None;
        // A single `none` does not mask at all.
        let shown = |layers: Vec<Option<Arc<str>>>| (layers.len() > 1 || layers[0].is_some()).then(|| layers.into());
        let known = match key {
            "mask-image" => each(text, units, &mut failure, reference).map(|layers| self.layers = shown(layers)),
            "mask-mode" => each(text, units, &mut failure, |words| words.keyword(&MODES).map(mode)).map(|modes| self.modes = Some(modes.into())),
            "mask-composite" => each(text, units, &mut failure, |words| words.keyword(&COMPOSITES).map(composite))
                .map(|composites| self.composites = Some(composites.into())),
            // A `mask` element decides about its place itself, so that these
            // have no effect on it.
            "mask-position" => each(text, units, &mut failure, |words| words.position()).map(|_| ()),
            "mask-size" => each(text, units, &mut failure, size).map(|_| ()),
            "mask-repeat" => each(text, units, &mut failure, repeat).map(|_| ()),
            "mask-origin" => each(text, units, &mut failure, |words| words.keyword(&BOXES)).map(|_| ()),
            "mask-clip" => each(text, units, &mut failure, |words| words.keyword(&BOXES).or_else(|| words.keyword(&["no-clip"]))).map(|_| ()),
            _ => each(text, units, &mut failure, layer).map(|layers| {
                self.modes = Some(layers.iter().map(|layer| layer.1).collect());
                self.composites = Some(layers.iter().map(|layer| layer.2).collect());
                self.layers = shown(layers.into_iter().map(|layer| layer.0).collect());
            }),
        };
        match failure {
            Some(error) => Err(error),
            None => Ok(known.is_some()),
        }
    }
}

impl Renderer<'_> {
    /// Multiply the painted pixels by the mask layers of an element.
    pub(super) fn apply_masks(&mut self, masks: &Masks, bounds: Option<Bounds>, matrix: Matrix, pixels: &mut [u32]) -> ImageResult<()> {
        let Some(layers) = &masks.layers else { return Ok(()) };
        if let [Some(id)] = &layers[..] {
            return self.apply_mask(id, turn(&masks.modes, 0), bounds, matrix, pixels);
        }
        let area = self.work.damage;
        let rows = |width: usize| (area.top..area.bottom).map(move |y| y * width + area.left..y * width + area.right);
        let mut all: Option<Vec<u32>> = None;
        for (at, id) in layers.iter().enumerate().rev() {
            // The mask of an opaque layer is the layer itself.
            let mut one = self.layer()?;
            self.work.tick(area.area() / 4 + 1)?;
            if let Some(id) = id {
                for row in rows(self.width) { one[row].fill(0xff00_0000); }
                self.apply_mask(id, turn(&masks.modes, at), bounds, matrix, &mut one)?;
            }
            let Some(below) = &mut all else {
                all = Some(one);
                continue;
            };
            let operator = turn(&masks.composites, at);
            for row in rows(self.width) {
                for (below, layer) in below[row.clone()].iter_mut().zip(&one[row]) {
                    let part = |pixel: u32| f64::from(pixel >> 24) / 255.;
                    *below = ((operator.combine(part(*layer), part(*below)) * 255.).round() as u32) << 24;
                }
            }
            self.retire(one, self.width, area)?;
        }
        let Some(all) = all else { return Ok(()) };
        mask_pixels(&all, true, false, area, self.width, pixels, &mut self.work)?;
        self.retire(all, self.width, area)
    }
}
