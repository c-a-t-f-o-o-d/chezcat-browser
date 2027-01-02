//! Layout and painting of MathML formulas after MathML Core. One math element
//! becomes one inline or block picture with a baseline. Lengths are device
//! pixels; positions grow right and down from the left end of a baseline.
#[path = "mathml_action.rs"]
pub(crate) mod action;
#[path = "mathml_enclose.rs"]
mod enclose;
#[path = "mathml_font.rs"]
mod font;
#[path = "mathml_made.rs"]
mod made;
#[path = "mathml_operators.rs"]
mod operators;
#[path = "mathml_row.rs"]
mod row;
#[path = "mathml_scripts.rs"]
mod scripts;
#[path = "mathml_table.rs"]
mod table;
#[path = "mathml_text.rs"]
mod text;

use crate::css::{Display, Length, Position, Style};
use crate::font::{ColorBitmap, Font};
use crate::fonts::{Book, Face, Wait};
use crate::html::{Document, Namespace, NodeKind};
use crate::image::Bitmap;
use font::{Constant, MathFont, Shape};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

const NAMESPACE: &str = "http://www.w3.org/1998/Math/MathML";
const MAX_NESTING: usize = 96;
const MAX_MARKS: usize = 32_768;
const MAX_TEXT: usize = 4_096;
const MAX_SIDE: f64 = 8_192.0;
/// Single precision font units may land just above a whole pixel.
const ROUNDING: f64 = 1.0 / 1024.0;
const MAX_PIXELS: usize = 16 * 1024 * 1024;
/// Room on each side of a formula for the parts that rules move out of it.
const MAX_OVER: f64 = 4_096.0;

/// The local name of a MathML element.
pub(crate) fn element(doc: &Document, node: usize) -> Option<&str> {
    let node = doc.nodes.get(node).filter(|node| node.namespace == Namespace::Other)?;
    let NodeKind::Element { tag, expanded_name, .. } = &node.kind else { return None };
    match crate::html::element_names::namespace(node.namespace, expanded_name).ok()? {
        crate::html::element_names::NamespaceRef::Owned(uri) if *uri == *NAMESPACE => Some(tag),
        _ => None,
    }
}


/// Script sizes of the system math font, when it is the first of these
/// families. The usual sizes apply to every other font.
pub(crate) fn script_scales(families: &[crate::css::FontFamily]) -> Option<[f32; 2]> {
    static SCALES: std::sync::OnceLock<Option<[f32; 2]>> = std::sync::OnceLock::new();
    let first = families.first()?;
    if !crate::fonts::is_math(first.asked()) { return None; }
    *SCALES.get_or_init(|| MathFont::new(&Book::system().math()?.font).script_scales())
}

pub(crate) fn is_root(doc: &Document, node: usize) -> bool { element(doc, node) == Some("math") }

/// The margin box of an element that the page lays out inside of a formula.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PageBox { pub(crate) width: f64, pub(crate) ascent: f64, pub(crate) descent: f64 }

fn token(tag: &str) -> bool { matches!(tag, "mi" | "mn" | "mo" | "ms" | "mtext") }

fn shown(doc: &Document, styles: &[Arc<Style>], node: usize) -> bool {
    matches!(doc.nodes[node].kind, NodeKind::Element { .. }) && styles.get(node).is_some_and(|style| style.display != Display::None)
}

fn placed(style: &Style) -> bool { matches!(style.position, Position::Absolute | Position::Fixed) }

/// Whether style rules make an element something else than a part of a
/// formula. A math element and the parts of a table stay what they are.
pub(crate) fn plain_box(doc: &Document, styles: &[Arc<Style>], node: usize) -> bool {
    let style = &styles[node];
    element(doc, node).is_some_and(|tag| !matches!(tag, "math" | "mtr" | "mlabeledtr" | "mtd")
        && !(tag == "mtable" && style.display == Display::Table)
        && !matches!(style.display_alias, Some("block math" | "inline math")))
}

/// Whether a token element holds more than text.
fn mixed(doc: &Document, styles: &[Arc<Style>], node: usize) -> bool {
    element(doc, node).is_some_and(token) && doc.nodes[node].children.iter().any(|&child| shown(doc, styles, child) && !placed(&styles[child]))
}

/// What a formula leaves to the page, in document order.
#[derive(Default)]
pub(crate) struct Left {
    /// Tokens with more than text, elements of other languages, and elements
    /// with another display value.
    /// https://www.w3.org/TR/mathml-core/#layout-of-mtext
    pub(crate) boxes: Vec<usize>,
    /// Absolutely positioned elements.
    pub(crate) placed: Vec<usize>,
}

pub(crate) fn left_to_page(doc: &Document, styles: &[Arc<Style>], root: usize) -> Left {
    let mut left = Left::default();
    let mut stack: Vec<usize> = Vec::new();
    let enter = |node: usize, stack: &mut Vec<usize>| stack.extend(doc.nodes[node].children.iter().rev().copied().filter(|&child| shown(doc, styles, child)));
    enter(root, &mut stack);
    while let Some(node) = stack.pop() {
        if placed(&styles[node]) { left.placed.push(node); }
        else if element(doc, node).is_none() || plain_box(doc, styles, node) || mixed(doc, styles, node) { left.boxes.push(node); }
        else { enter(node, &mut stack); }
    }
    left
}

/// Elements other than math that start a formula of their own, since their
/// parent is no part of one or since they are positioned.
pub(crate) fn starts(doc: &Document, styles: &[Arc<Style>], parents: &[Option<usize>]) -> std::collections::HashSet<usize> {
    (0..doc.nodes.len().min(styles.len()).min(parents.len())).filter(|&node| {
        element(doc, node).is_some_and(|tag| tag != "math") && shown(doc, styles, node)
            && !plain_box(doc, styles, node) && !mixed(doc, styles, node)
            && (placed(&styles[node]) || parents[node].is_some_and(|parent| parent != 0
                && (element(doc, parent).is_none() || plain_box(doc, styles, parent) || mixed(doc, styles, parent))))
    }).collect()
}

/// Ink of one formula at its final size.
#[derive(Debug)]
pub(crate) struct Picture {
    pub(crate) width: i32,
    pub(crate) height: i32,
    /// Rows above the baseline.
    pub(crate) ascent: i32,
    /// Room for moved parts above, right of, below and left of the box. The
    /// line does not know about it.
    pub(crate) over: [i32; 4],
    marks: Vec<Mark>,
    /// Characters of the formula in document order, for find and selection.
    pub(crate) words: Vec<Word>,
    /// The boxes of all elements that have one, each before the boxes in it.
    pub(crate) parts: Vec<Part>,
    /// Pixels made on demand, for formulas inside of other formulas.
    pixels: OnceLock<Option<Arc<Bitmap>>>,
}

/// The border box of one element, from the top left corner of the picture.
#[derive(Clone, Debug)]
pub(crate) struct Part {
    pub(crate) node: usize,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) border: [f64; 4],
    pub(crate) padding: [f64; 4],
    /// Whether the pointer can meet it.
    target: bool,
}

/// The original text of one token and its line box inside of the picture.
#[derive(Debug)]
pub(crate) struct Word {
    pub(crate) node: usize,
    pub(crate) text: String,
    pub(crate) x: i32,
    pub(crate) y: i32,
    /// Where each character starts and the last one ends, from the side where
    /// the text begins.
    pub(crate) places: Vec<i32>,
    pub(crate) right_to_left: bool,
    pub(crate) ascent: i32,
    pub(crate) descent: i32,
    /// The page lays out this element itself. The place is its margin box.
    pub(crate) page: bool,
}

/// Letters of one direction beside each other, with the first one of them in
/// the text of the token. The places count from the side where they begin.
#[derive(Clone, Debug)]
struct Letters { first: usize, right: bool, places: Vec<f64> }

#[derive(Clone, Debug)]
enum Ink {
    /// A glyph scaled on each axis. The tie is the distance down to the rule
    /// that this glyph joins, so both move to the same pixel row.
    Glyph { font: Arc<Font>, glyph: u16, size: [f64; 2], tie: Option<f64>, wait: Option<Wait> },
    Rule { width: f64, height: f64 },
    /// A line of some thickness through points, with round ends.
    Stroke { points: Vec<[f64; 2]>, line: f64 },
    /// The place of a token, and of its letters. It paints nothing.
    Token { node: usize, width: f64, line: [f64; 2], page: bool, letters: Vec<(f64, Letters)> },
    /// The letters of a token until its place is known.
    Letters(Letters),
    /// The border box of an element. It paints nothing either.
    Part(Box<Part>),
    /// Everything up to the end mark moves by the offsets of this element.
    Moved { node: usize, end: bool },
}

#[derive(Clone, Debug)]
struct Mark { ink: Ink, x: f64, y: f64, color: u32 }

impl Mark {
    /// Horizontal ink edges.
    fn extent(&self) -> (f64, f64) {
        match &self.ink {
            Ink::Rule { width, .. } | Ink::Token { width, .. } => (self.x, self.x + width),
            Ink::Part(_) | Ink::Moved { .. } | Ink::Letters(_) => (f64::INFINITY, f64::NEG_INFINITY),
            Ink::Stroke { points, line } => points.iter().fold((f64::INFINITY, f64::NEG_INFINITY),
                |(from, to), point| (from.min(self.x + point[0] - line / 2.0), to.max(self.x + point[0] + line / 2.0))),
            Ink::Glyph { font, glyph, size, .. } => font.bounds(*glyph).map_or((self.x, self.x), |edges| {
                let (a, b) = (self.x + edges[0] * size[0], self.x + edges[2] * size[0]);
                (a.min(b), a.max(b))
            }),
        }
    }
}

impl PartialEq for Mark {
    fn eq(&self, other: &Self) -> bool {
        self.x == other.x && self.y == other.y && self.color == other.color && match (&self.ink, &other.ink) {
            (Ink::Glyph { font: a, glyph: b, size: c, tie: d, .. }, Ink::Glyph { font: e, glyph: f, size: g, tie: h, .. }) =>
                Arc::ptr_eq(a, e) && (b, c, d) == (f, g, h),
            (Ink::Rule { width: a, height: b }, Ink::Rule { width: c, height: d }) => a == c && b == d,
            (Ink::Stroke { points: a, line: b }, Ink::Stroke { points: c, line: d }) => a == c && b == d,
            _ => false,
        }
    }
}

/// Equal pictures paint the same pixels.
impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        (self.width, self.height, self.ascent, self.over) == (other.width, other.height, other.ascent, other.over) && self.marks == other.marks
    }
}

/// Move a rule edge to a whole pixel. Every visible rule keeps one pixel.
fn snapped(start: f64, size: f64) -> (f64, f64) { (start.round(), if size > 0.0 { size.round().max(1.0) } else { 0.0 }) }

impl Picture {
    /// What it does not paint yet.
    pub(crate) fn unseen(&self) -> Vec<Wait> {
        let mut unseen: Vec<Wait> = Vec::new();
        for mark in &self.marks {
            if let Ink::Glyph { wait: Some(wait), .. } = &mark.ink {
                if wait.hides() && !unseen.iter().any(|known| known.same(wait)) { unseen.push(wait.clone()); }
            }
        }
        unseen
    }

    /// The innermost element at a pixel of the picture.
    pub(crate) fn hit(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        self.parts.iter().rev().find(|part| part.target && x >= part.x && y >= part.y && x < part.x + part.width && y < part.y + part.height)
            .map(|part| part.node)
    }

    /// The boxes of the elements that the pointer can meet, inner ones last:
    /// left, top, width and height.
    pub(crate) fn targets(&self) -> impl Iterator<Item = (usize, [f64; 4])> + '_ {
        self.parts.iter().filter(|part| part.target).map(|part| (part.node, [part.x, part.y, part.width, part.height]))
    }

    /// The painted formula, kept for the next frame. A cancelled attempt is
    /// not kept, and neither is one with text that waits.
    pub(crate) fn pixels(&self, active: &dyn Fn() -> bool) -> Option<Arc<Bitmap>> {
        if !self.unseen().is_empty() { return self.paint(active).ok().map(Arc::new); }
        if self.pixels.get().is_none() {
            let painted = self.paint(active);
            if painted.is_err() && !active() { return None; }
            let _ = self.pixels.set(painted.ok().map(Arc::new));
        }
        self.pixels.get()?.clone()
    }

    pub(crate) fn paint(&self, active: &dyn Fn() -> bool) -> Result<Bitmap, String> {
        let [above, right, below, left] = self.over;
        let side = |size: i32, more: i32| if size > 0 { size.saturating_add(more) as usize } else { 0 };
        let (width, height) = (side(self.width, left + right), side(self.height, above + below));
        let count = width.checked_mul(height).filter(|count| *count <= MAX_PIXELS).ok_or("Formula exceeds the image allowance.")?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(count).map_err(|_| "Formula pixel reservation failed.")?;
        pixels.resize(count, 0u32);
        let mut bitmap = Bitmap { width, height, pixels };
        for mark in &self.marks {
            if !active() { return Err("Formula painting cancelled.".into()); }
            let (x, y) = (mark.x + f64::from(left), mark.y + f64::from(self.ascent + above));
            match &mark.ink {
                Ink::Token { .. } | Ink::Part(_) | Ink::Moved { .. } | Ink::Letters(_) => {}
                Ink::Rule { width, height } => rule(&mut bitmap, x, y, *width, *height, mark.color),
                Ink::Stroke { points, line } => enclose::stroke(points, *line, [x, y], [width, height],
                    |x, y, cover| blend(&mut bitmap, x as i64, y as i64, mark.color, cover)),
                // Text that waits for its font keeps its place unseen.
                Ink::Glyph { wait: Some(wait), .. } if wait.hides() => {}
                Ink::Glyph { font, glyph, size, tie, .. } => {
                    let y = y + tie.map_or(0.0, |tie| (y + tie).round() - (y + tie));
                    if let Some(picture) = colored(font, *glyph, *size, mark.color) {
                        let (left, top) = (x.round() as i64 + i64::from(picture.left), y.round() as i64 + i64::from(picture.top));
                        for (index, &pixel) in picture.pixels.iter().enumerate().filter(|(_, pixel)| **pixel >> 24 != 0) {
                            blend(&mut bitmap, left + (index % picture.width) as i64, top + (index / picture.width) as i64,
                                pixel, f64::from(pixel >> 24) / 255.0);
                        }
                        continue;
                    }
                    // A damaged or oversized outline leaves out one glyph only.
                    let Ok(image) = font.coverage(*glyph, *size, [x.fract(), y.fract()]) else { continue };
                    let (left, top) = (x.trunc() as i64 + i64::from(image.left), y.trunc() as i64 + i64::from(image.top));
                    for (index, &cover) in image.coverage.iter().enumerate().filter(|(_, cover)| **cover != 0) {
                        blend(&mut bitmap, left + (index % image.width) as i64, top + (index / image.width) as i64,
                            mark.color, f64::from(cover) / 255.0);
                    }
                }
            }
        }
        Ok(bitmap)
    }
}

/// A glyph with colors, or one that is a picture only. Stretched signs take a
/// scaled picture, and mirrored ones have a negative width.
fn colored(font: &Font, glyph: u16, [width, height]: [f64; 2], color: u32) -> Option<ColorBitmap> {
    if !font.has_pictures() { return None; }
    let size = width.abs().max(height.abs()).clamp(0.25, 512.0);
    let picture = font.picture(glyph, size as f32, color)?;
    if width == size && height == size { return Some(picture); }
    let [across, down] = [width.abs() / size, height.abs() / size];
    let place = |from: i32, count: usize, scale: f64| {
        let count = (count as f64 * scale).round().max(f64::from(u8::from(count > 0)));
        ((f64::from(from) * scale).round() as i32, count as usize)
    };
    let ((left, columns), (top, rows)) = (place(picture.left, picture.width, across), place(picture.top, picture.height, down));
    if columns.checked_mul(rows).is_none_or(|count| count > MAX_PIXELS) { return None; }
    let mut out = picture.resized(columns, rows);
    (out.left, out.top) = (left, top);
    if width < 0.0 {
        out.left = -(left + columns as i32);
        out.pixels.chunks_exact_mut(columns.max(1)).for_each(<[u32]>::reverse);
    }
    Some(out)
}

fn blend(bitmap: &mut Bitmap, x: i64, y: i64, color: u32, cover: f64) {
    if x < 0 || y < 0 || x >= bitmap.width as i64 || y >= bitmap.height as i64 { return; }
    let pixel = &mut bitmap.pixels[y as usize * bitmap.width + x as usize];
    let alpha = (cover * 255.0).round() as u32;
    *pixel = crate::image::source_over(alpha << 24 | color & 0xff_ffff, *pixel);
}

/// The long edges of a rule are sharp. Its ends keep their exact position.
fn rule(bitmap: &mut Bitmap, x: f64, y: f64, width: f64, height: f64, color: u32) {
    let ((x, width), (y, height)) = if width >= height { ((x, width), snapped(y, height)) } else { (snapped(x, width), (y, height)) };
    let cover = |start: f64, size: f64, at: i64| ((start + size).min(at as f64 + 1.0) - start.max(at as f64)).clamp(0.0, 1.0);
    for row in (y.floor() as i64).max(0)..((y + height).ceil() as i64).min(bitmap.height as i64) {
        for column in (x.floor() as i64).max(0)..((x + width).ceil() as i64).min(bitmap.width as i64) {
            blend(bitmap, column, row, color, cover(x, width, column) * cover(y, height, row));
        }
    }
}

/// A laid out box around a baseline. Ink edges may lie inside or outside.
#[derive(Clone, Debug, Default)]
struct Frame {
    width: f64,
    ascent: f64,
    descent: f64,
    /// Ink above and below the baseline. Accents have ink only far above.
    ink: Option<[f64; 2]>,
    italic: f64,
    accent: Option<f64>,
    marks: Vec<Mark>,
}

impl Frame {
    /// Its glyphs are not painted before the font is there or the time is over.
    fn hold(&mut self, wait: Option<&Wait>) {
        let Some(wait) = wait else { return };
        for mark in &mut self.marks {
            if let Ink::Glyph { wait: own, .. } = &mut mark.ink { *own = Some(wait.clone()); }
        }
    }

    fn above(&self) -> f64 { self.ink.map_or(0.0, |ink| ink[0]) }
    fn below(&self) -> f64 { self.ink.map_or(0.0, |ink| ink[1]) }

    /// Place boxes at x and at y below the common baseline. In right-to-left
    /// formulas the same positions count from the right end.
    fn compose(items: Vec<(Frame, f64, f64)>, width: f64, rtl: bool) -> Frame {
        let mut result = Frame { width, ascent: f64::NEG_INFINITY, descent: f64::NEG_INFINITY, ..Frame::default() };
        for (mut frame, x, y) in items {
            let x = if rtl { width - x - frame.width } else { x };
            result.ascent = result.ascent.max(frame.ascent - y);
            result.descent = result.descent.max(frame.descent + y);
            if let Some([above, below]) = frame.ink {
                let ink = result.ink.get_or_insert([f64::NEG_INFINITY; 2]);
                *ink = [ink[0].max(above - y), ink[1].max(below + y)];
            }
            for mark in &mut frame.marks { mark.x += x; mark.y += y; }
            if result.marks.is_empty() { result.marks = frame.marks; } else { result.marks.append(&mut frame.marks); }
        }
        if result.ascent == f64::NEG_INFINITY { result.ascent = 0.0; result.descent = 0.0; }
        result
    }

    /// A box filled by one rule that starts `top` below the baseline.
    fn rule(width: f64, height: f64, top: f64, color: Option<u32>) -> Frame {
        Frame { width, ascent: -top, descent: top + height, ink: Some([-top, top + height]),
            marks: color.filter(|_| width > 0.0 && height > 0.0).map(|color| Mark { ink: Ink::Rule { width, height }, x: 0.0, y: top, color }).into_iter().collect(),
            ..Frame::default() }
    }

    fn flip(&mut self) {
        for mark in &mut self.marks {
            mark.x = self.width - mark.x;
            match &mut mark.ink {
                Ink::Glyph { size, .. } => size[0] = -size[0],
                Ink::Rule { width, .. } | Ink::Token { width, .. } => mark.x -= *width,
                Ink::Part(part) => mark.x -= part.width,
                Ink::Stroke { points, .. } => for point in points { point[0] = -point[0]; },
                Ink::Moved { .. } | Ink::Letters(_) => {}
            }
        }
    }
}

/// The size that a stretchy operator should cover.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stretch { None, Block(f64, f64), Inline(f64) }

/// The first available font of an element and its size.
struct Metrics { face: Option<Arc<Face>>, size: f64 }

impl Metrics {
    fn px(&self, constant: Constant) -> f64 {
        self.size * self.face.as_ref().map_or_else(|| font::fallback(constant, 0.45, 0.05, [0.2, 0.35]),
            |face| MathFont::new(&face.font).constant(constant))
    }
    fn x_height(&self) -> f64 { self.size * self.face.as_ref().map_or(0.45, |face| MathFont::new(&face.font).x_height()) }
    fn degree_raise(&self) -> f64 { self.face.as_ref().map_or(0.6, |face| MathFont::new(&face.font).degree_raise()) }
    fn axis(&self) -> f64 { self.px(Constant::AxisHeight) }

    /// Height and depth of a text line.
    fn line(&self) -> [f64; 2] {
        let Some(face) = &self.face else { return [0.8 * self.size, 0.2 * self.size] };
        let metrics = face.font.metrics(1.0);
        face.math_line().unwrap_or([f64::from(metrics.ascent), f64::from(metrics.descent)]).map(|value| value * self.size)
    }
}

/// A length attribute. A percentage has a reference that depends on its use.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Measure { px: f64, percent: Option<f64> }

impl Measure {
    fn px(self, reference: f64) -> f64 { self.px + self.percent.map_or(0.0, |value| reference * value / 100.0) }
}

#[derive(Clone, Copy, Debug)]
struct Operator {
    entry: operators::Entry,
    /// Spaces in pixels.
    space: [f64; 2],
    minimum: Measure,
    maximum: Option<Measure>,
}

struct Formula<'a> {
    doc: &'a Document,
    styles: &'a [Arc<Style>],
    fonts: &'a Book,
    zoom: f64,
    cores: HashMap<usize, Option<usize>>,
    blanks: HashMap<usize, bool>,
    operators: HashMap<usize, Operator>,
    /// Tokens below or above others that need a form of their own.
    forms: HashMap<usize, crate::font::layout::Tag>,
    page: &'a HashMap<usize, PageBox>,
    parts: made::Parts,
    marks: usize,
    nesting: usize,
}

pub(crate) fn layout(doc: &Document, styles: &[Arc<Style>], fonts: &Book, zoom: f32, root: usize, page: &HashMap<usize, PageBox>) -> Picture {
    let mut formula = Formula { doc, styles, fonts, zoom: f64::from(zoom), cores: HashMap::new(), blanks: HashMap::new(),
        operators: HashMap::new(), forms: HashMap::new(), page, parts: made::Parts::default(), marks: 0, nesting: 0 };
    formula.make_parts(root);
    let frame = formula.content(root, Stretch::None);
    // Slanted letters and large operators can reach outside of their box.
    let (left, right) = frame.marks.iter().map(Mark::extent).fold((0.0f64, frame.width), |(a, b), (c, d)| (a.min(c), b.max(d)));
    let side = |value: f64| if value.is_finite() { (value.clamp(0.0, MAX_SIDE) - ROUNDING).ceil().max(0.0) } else { 0.0 };
    let (ascent, descent) = (side(frame.ascent.max(frame.above())), side(frame.descent.max(frame.below())));
    let shift = (-left - ROUNDING).max(0.0).ceil();
    let (width, height) = (side(right + shift), ascent + descent);
    let mut frame = frame;
    let over = formula.move_parts(root, &mut frame, [-ascent, width - shift, descent, -shift]);
    let (mut tokens, mut marks, mut parts) = (Vec::new(), Vec::new(), Vec::new());
    for mut mark in frame.marks {
        mark.x += shift;
        match mark.ink {
            Ink::Part(part) => parts.push(Part { x: mark.x, y: mark.y + ascent, ..*part }),
            Ink::Token { .. } => tokens.push(mark),
            Ink::Moved { .. } | Ink::Letters(_) => {}
            _ => marks.push(mark),
        }
    }
    let words = formula.words(root, &tokens, ascent);
    Picture { words, parts, width: width as i32, height: height as i32, ascent: ascent as i32, over, marks, pixels: Default::default() }
}

impl<'a> Formula<'a> {
    fn tag(&self, node: usize) -> &'a str { self.parts.tag(node).or_else(|| element(self.doc, node)).unwrap_or("") }
    fn style(&self, node: usize) -> &'a Style { &self.styles[self.parts.owner(node)] }

    fn children(&self, node: usize) -> Vec<usize> {
        if let Some(made) = self.parts.children(node) { return made.to_vec(); }
        self.doc.nodes[node].children.iter().copied().filter(|&child| (element(self.doc, child).is_some() || self.page.contains_key(&child))
            && self.style(child).display != Display::None
            && !matches!(self.style(child).position, Position::Absolute | Position::Fixed)).collect()
    }

    fn metrics(&self, style: &Style) -> Metrics {
        Metrics { face: self.fonts.select_math(&style.font_families, &style.wanted_font(), None).map(|face| face.varied(style.font_settings.as_ref())),
            size: f64::from(style.font_size) * self.zoom }
    }

    fn color(&self, style: &Style) -> Option<u32> { style.visible.then_some(style.color) }

    fn attribute(&self, node: usize, name: &str) -> Option<Measure> {
        self.simple_length(node, name).or_else(|| {
            // Calculations and lengths relative to the window or to a font.
            let style = self.style(node);
            let html = self.doc.nodes[0].children.iter().find(|&&child| crate::html::html_name(&self.doc.nodes[child]) == "html");
            let value = crate::css::math_attribute_length(self.doc.attr(node, name)?, self.doc.media_environment, self.fonts, style, html.map(|&root| self.style(root)))?;
            let at = |reference| value.resolve(reference, style.font_size, style.root_font_size).map(f64::from);
            let px = at(0.0)?;
            let percent = if value.has_percentage() { Some(at(100.0)? - px) } else { None };
            Some(Measure { px: px * self.zoom, percent })
        })
    }

    fn simple_length(&self, node: usize, name: &str) -> Option<Measure> {
        self.measured(node, &self.doc.attr(node, name)?.trim().to_ascii_lowercase())
    }

    /// A number with a unit, in lower case.
    fn measured(&self, node: usize, text: &str) -> Option<Measure> {
        let end = text.char_indices().find(|&(at, c)| !(c.is_ascii_digit() || c == '.' || at == 0 && matches!(c, '+' | '-')))
            .map_or(text.len(), |(at, _)| at);
        let number = text[..end].parse::<f64>().ok().filter(|value| value.is_finite() && value.abs() <= 1.0e6)?;
        let style = self.style(node);
        let em = f64::from(style.font_size);
        let unit = match &text[end..] {
            "%" => return Some(Measure { px: 0.0, percent: Some(number) }),
            "" if number == 0.0 => 0.0,
            "px" => 1.0,
            "em" => em,
            "rem" => f64::from(style.root_font_size),
            "ex" => return Some(Measure { px: number * self.metrics(style).x_height(), percent: None }),
            "pt" => 4.0 / 3.0,
            "pc" => 16.0,
            "in" => 96.0,
            "cm" => 96.0 / 2.54,
            "mm" => 96.0 / 25.4,
            "q" => 96.0 / 101.6,
            _ => return None,
        };
        Some(Measure { px: number * unit * self.zoom, percent: None })
    }

    /// A length attribute whose percentages are invalid or have no effect.
    fn length(&self, node: usize, name: &str) -> Option<f64> {
        self.attribute(node, name).filter(|value| value.percent.is_none()).map(|value| value.px)
    }

    /// The width or height of a content box. Style rules win over the natural
    /// size. Percentages have no reference in a formula and count as unset.
    fn fixed(&self, style: &Style, vertical: bool, natural: f64) -> f64 {
        let (size, least, most) = if vertical { (style.height.clone(), style.min_height.clone(), style.max_height.clone()) }
            else { (style.width.clone(), style.min_width.clone(), style.max_width.clone()) };
        if matches!((size.clone(), least.clone(), most.clone()), (Length::Auto, Length::Auto | Length::Px(0.0), None)) { return natural; }
        let [_, border, padding] = self.edges(style);
        let sides = if vertical { [0, 2] } else { [1, 3] };
        let around = if style.border_box { sides.map(|side| border[side] + padding[side]).iter().sum() } else { 0.0 };
        let resolve = |value: Length| if value.has_percentage() { None }
            else { value.resolve(0.0, style.font_size, style.root_font_size).map(|value| (f64::from(value) * self.zoom - around).max(0.0)) };
        let value = resolve(size).unwrap_or(natural);
        let value = most.and_then(resolve).map_or(value, |most| value.min(most));
        resolve(least).map_or(value, |least| value.max(least))
    }

    /// Give a content box the size of its style rules. The content keeps to the
    /// start of the box, or to the middle where parts are centered anyway.
    fn sized(&self, node: usize, frame: &mut Frame, centered: bool) {
        let style = self.style(node);
        let width = self.fixed(style, false, frame.width);
        if width != frame.width {
            let spare = width - frame.width;
            let shift = if centered { spare / 2.0 } else if style.spacing_rtl { spare } else { 0.0 };
            for mark in &mut frame.marks { mark.x += shift; }
            frame.accent = frame.accent.map(|at| at + shift);
            frame.width = width;
        }
        let natural = frame.ascent + frame.descent;
        let height = self.fixed(style, true, natural);
        if height != natural { frame.descent = height - frame.ascent; }
    }

    fn truth(&self, node: usize, name: &str) -> Option<bool> {
        let value = self.doc.attr(node, name)?;
        ["false", "true"].iter().position(|word| value.eq_ignore_ascii_case(word)).map(|index| index == 1)
    }

    /// Put a frame between the marks of a relatively positioned element.
    fn movable(&self, node: usize, frame: &mut Frame) {
        let style = self.style(node);
        if style.position != Position::Relative || style.inset.iter().all(|inset| matches!(inset, Length::Auto)) { return; }
        let mark = |end| Mark { ink: Ink::Moved { node, end }, x: 0.0, y: 0.0, color: 0 };
        frame.marks.insert(0, mark(false));
        frame.marks.push(mark(true));
    }

    /// Move the relatively positioned parts once every box has its size. The
    /// result is the room that they need around the box, given as its top,
    /// right, bottom and left edge.
    fn move_parts(&self, root: usize, frame: &mut Frame, edges: [f64; 4]) -> [i32; 4] {
        if !frame.marks.iter().any(|mark| matches!(mark.ink, Ink::Moved { .. })) { return [0; 4]; }
        // Percentages refer to the content box around the element.
        let mut sizes = HashMap::from([(root, [frame.width, frame.ascent + frame.descent])]);
        for mark in &frame.marks {
            if let Ink::Part(part) = &mark.ink {
                let inner = |size: f64, a: usize, b: usize| (size - part.border[a] - part.border[b] - part.padding[a] - part.padding[b]).max(0.0);
                sizes.insert(part.node, [inner(part.width, 1, 3), inner(part.height, 0, 2)]);
            }
        }
        let (mut parents, mut stack) = (HashMap::new(), vec![root]);
        while let Some(parent) = stack.pop() {
            for &child in &self.doc.nodes[parent].children { parents.insert(child, parent); stack.push(child); }
        }
        let [mut top, mut right, mut bottom, mut left] = edges;
        let mut moves = vec![[0.0f64; 2]];
        for mark in &mut frame.marks {
            let [dx, dy] = moves[moves.len() - 1];
            if let Ink::Moved { node, end } = mark.ink {
                if end { moves.pop(); continue; }
                let parent = parents.get(&node).copied().unwrap_or(root);
                let [x, y] = self.offsets(node, parent, sizes.get(&parent).copied().unwrap_or_default());
                moves.push([dx + x, dy + y]);
                continue;
            }
            if moves.len() == 1 { continue; }
            mark.x += dx;
            mark.y += dy;
            let [above, below] = match &mark.ink {
                Ink::Glyph { font, glyph, size, .. } => font.bounds(*glyph).map_or([0.0; 2], |edges| [-edges[3] * size[1], -edges[1] * size[1]]),
                Ink::Rule { height, .. } => [0.0, *height],
                Ink::Part(part) => [0.0, part.height],
                Ink::Stroke { points, line } => points.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[above, below], point| [above.min(point[1] - line / 2.0), below.max(point[1] + line / 2.0)]),
                _ => continue,
            };
            let (from, to) = if let Ink::Part(part) = &mark.ink { (mark.x, mark.x + part.width) } else { mark.extent() };
            // Soft edges reach into the next pixel.
            (top, bottom) = (top.min(mark.y + above - 1.0), bottom.max(mark.y + below + 1.0));
            (left, right) = (left.min(from - 1.0), right.max(to + 1.0));
        }
        let room = [edges[0] - top, right - edges[1], bottom - edges[2], edges[3] - left].map(|room| room.clamp(0.0, MAX_OVER).ceil());
        // Parts that are far away are hidden on purpose. They need no pixels.
        let size = (edges[1] - edges[3] + room[1] + room[3]) * (edges[2] - edges[0] + room[0] + room[2]);
        if size <= MAX_PIXELS as f64 { room.map(|room| room as i32) } else { [0; 4] }
    }

    /// The offsets of a relatively positioned element. The start side wins
    /// over the end side, and the top over the bottom.
    fn offsets(&self, node: usize, parent: usize, [width, height]: [f64; 2]) -> [f64; 2] {
        let (style, around) = (self.style(node), self.style(parent));
        let definite = !around.height.has_percentage() && !matches!(around.height, Length::Auto);
        let resolve = |value: Length, reference: Option<f64>| {
            if value.has_percentage() && reference.is_none() { return None; }
            let reference = reference.unwrap_or(0.0) / self.zoom;
            value.resolve(reference as f32, style.font_size, style.root_font_size).map(|value| (f64::from(value) * self.zoom).clamp(-100_000.0, 100_000.0))
        };
        let [top, right, bottom, left] = style.inset.clone();
        let (left, right) = (resolve(left, Some(width)), resolve(right, Some(width)).map(|value| -value));
        let x = if around.spacing_rtl { right.or(left) } else { left.or(right) };
        let height = definite.then_some(height);
        let y = resolve(top, height).or_else(|| resolve(bottom, height).map(|value| -value));
        [x.unwrap_or(0.0), y.unwrap_or(0.0)]
    }

    fn frame(&mut self, node: usize, stretch: Stretch) -> Frame {
        // The box of a made part is the one of the element that it is made for.
        if self.parts.holds(node) { return self.content(node, stretch); }
        let mut frame = self.still(node, stretch);
        self.movable(node, &mut frame);
        frame
    }

    fn still(&mut self, node: usize, stretch: Stretch) -> Frame {
        if let Some(&PageBox { width, ascent, descent }) = self.page.get(&node) {
            let ink = Ink::Token { node, width, line: [ascent, descent], page: true, letters: Vec::new() };
            return Frame { width, ascent, descent, ink: Some([ascent, descent]), marks: vec![Mark { ink, x: 0.0, y: 0.0, color: 0 }], ..Frame::default() };
        }
        let content = self.content(node, stretch);
        self.boxed(node, content)
    }

    fn content(&mut self, node: usize, stretch: Stretch) -> Frame {
        if self.nesting >= MAX_NESTING || self.marks >= MAX_MARKS { return Frame::default(); }
        self.nesting += 1;
        let mut frame = match self.tag(node) {
            "mi" | "mn" | "ms" | "mtext" => self.token(node),
            "mo" => self.operator(node, stretch),
            "mspace" => self.space(node),
            "mfrac" => self.fraction(node, stretch),
            "msqrt" | "mroot" => self.radical(node),
            "msub" | "msup" | "msubsup" | "mmultiscripts" => self.attached(node, stretch),
            "munder" | "mover" | "munderover" => self.stacked(node, stretch),
            "mtable" => self.table(node),
            "menclose" => self.enclosed(node),
            "mpadded" => self.padded(node, stretch),
            _ => { let children = self.children(node); self.row(node, &children, stretch) }
        };
        self.nesting -= 1;
        if self.parts.holds(node) {
            // No text of the document stands behind it.
            frame.marks.retain(|mark| !matches!(mark.ink, Ink::Letters(_)));
            return frame;
        }
        // The page decides the box of the whole formula, and a table its own.
        if !matches!(self.tag(node), "math" | "mtable") {
            self.sized(node, &mut frame, matches!(self.tag(node), "mfrac" | "munder" | "mover" | "munderover"));
        }
        let style = self.style(node);
        if token(self.tag(node)) && style.visible && !self.text(node).is_empty() {
            let line = self.metrics(style).line();
            let mut letters = Vec::new();
            frame.marks.retain_mut(|mark| {
                let Ink::Letters(own) = &mut mark.ink else { return true };
                letters.push((mark.x, Letters { places: std::mem::take(&mut own.places), ..*own }));
                false
            });
            letters.sort_by_key(|own| own.1.first);
            frame.marks.push(Mark { ink: Ink::Token { node, width: frame.width, line, page: false, letters }, x: 0.0, y: 0.0, color: 0 });
        }
        frame
    }

    fn edges(&self, style: &Style) -> [[f64; 4]; 3] {
        let resolve = |value: Length| value.resolve(0.0, style.font_size, style.root_font_size).map_or(0.0, |value| f64::from(value) * self.zoom);
        let border = std::array::from_fn(|side| if style.border_solid[side] {
            let width = resolve(style.border_width[side].clone());
            if width > 0.0 { width.round().max(1.0) } else { 0.0 }
        } else { 0.0 });
        [style.margin.clone().map(resolve), border, style.padding.clone().map(|value| resolve(value).max(0.0))]
    }

    /// Add the margin, border, padding and background of an element.
    fn boxed(&self, node: usize, mut content: Frame) -> Frame {
        let style = self.style(node);
        let [margin, border, padding] = self.edges(style);
        if style.background.is_none() && [margin, border, padding].iter().flatten().all(|edge| *edge == 0.0) {
            let part = self.part(node, border, padding, content.width, content.ascent, content.descent);
            content.marks.insert(0, part);
            return content;
        }
        let inner: [f64; 4] = std::array::from_fn(|side| border[side] + padding[side]);
        let (italic, accent) = (content.italic, content.accent.map(|at| at + inner[3] + margin[3]));
        let width = content.width + inner[1] + inner[3];
        let (ascent, descent) = (content.ascent + inner[0], content.descent + inner[2]);
        let mut decoration = self.decoration(style, border, width, ascent, descent);
        decoration.marks.insert(0, self.part(node, border, padding, width, ascent, descent));
        content.ascent = ascent;
        content.descent = descent;
        // A border is ink. Padding and a background are not.
        if style.visible && (border[0] > 0.0 || border[2] > 0.0) {
            let own = content.ink.unwrap_or([content.ascent - inner[0], content.descent - inner[2]]);
            content.ink = Some([if border[0] > 0.0 { ascent } else { own[0] }, if border[2] > 0.0 { descent } else { own[1] }]);
        }
        for mark in &mut content.marks { mark.x += inner[3]; }
        decoration.marks.append(&mut content.marks);
        content.marks = decoration.marks;
        for mark in &mut content.marks { mark.x += margin[3]; }
        content.width = (width + margin[1] + margin[3]).max(0.0);
        content.ascent += margin[0];
        content.descent += margin[2];
        content.italic = italic;
        content.accent = accent;
        content
    }

    /// The place of a border box around the baseline.
    fn part(&self, node: usize, border: [f64; 4], padding: [f64; 4], width: f64, ascent: f64, descent: f64) -> Mark {
        let style = self.style(node);
        let part = Part { node, x: 0.0, y: 0.0, width, height: ascent + descent, border, padding,
            target: style.visible && style.pointer_events != crate::css::PointerEvents::None };
        Mark { ink: Ink::Part(Box::new(part)), x: 0.0, y: -ascent, color: 0 }
    }

    /// Background and borders of a border box around the baseline.
    fn decoration(&self, style: &Style, border: [f64; 4], width: f64, ascent: f64, descent: f64) -> Frame {
        let mut items = Vec::new();
        if style.visible {
            let height = ascent + descent;
            if let Some(color) = style.background { items.push((Frame::rule(width, height, -ascent, Some(color)), 0.0, 0.0)); }
            for (side, (x, top, w, h)) in [(0.0, -ascent, width, border[0]), (width - border[1], -ascent, border[1], height),
                (0.0, descent - border[2], width, border[2]), (0.0, -ascent, border[3], height)].into_iter().enumerate() {
                if border[side] > 0.0 && style.border_alpha[side] > 0 {
                    items.push((Frame::rule(w, h, top, Some(style.border_color[side].unwrap_or(style.color))), x, 0.0));
                }
            }
        }
        Frame::compose(items, width, false)
    }

    /// Characters of a token element with collapsed white space.
    fn text(&self, node: usize) -> String {
        if let Some(made) = self.parts.text(node) { return made.to_string(); }
        let mut text = String::new();
        let mut stack: Vec<usize> = self.doc.nodes[node].children.iter().rev().copied().collect();
        while let Some(at) = stack.pop() {
            match &self.doc.nodes[at].kind {
                NodeKind::Text(part) | NodeKind::Cdata(part) => {
                    for c in part.chars() {
                        if text.len() >= MAX_TEXT { return text; }
                        if !matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}') { text.push(c); }
                        else if !text.is_empty() && !text.ends_with(' ') { text.push(' '); }
                    }
                }
                NodeKind::Element { .. } if self.styles.get(at).is_some_and(|style| style.display != Display::None) => {
                    stack.extend(self.doc.nodes[at].children.iter().rev());
                }
                _ => {}
            }
        }
        if text.ends_with(' ') { text.pop(); }
        text
    }

    fn face(&self, style: &Style, character: char) -> Option<Arc<Face>> {
        self.fonts.select_math(&style.font_families, &style.wanted_font(), Some(character)).map(|face| face.varied(style.font_settings.as_ref()))
    }

    fn token(&mut self, node: usize) -> Frame {
        let style = self.style(node);
        let mut text = self.text(node);
        let mut chars = text.chars();
        if let (Some(letter), None, true) = (chars.next(), chars.next(), style.math.auto) {
            if let Some(italic) = italic_letter(letter) {
                if self.face(style, italic).is_some() { text = italic.to_string(); }
            }
        }
        self.line_of_text(&text, node)
    }

    /// Remember where the text of a token is. Scripts and table cells may be
    /// laid out in another order than the document has them.
    fn words(&self, root: usize, tokens: &[Mark], above: f64) -> Vec<Word> {
        let places: HashMap<usize, &Mark> = tokens.iter().filter_map(|mark| match mark.ink { Ink::Token { node, .. } => Some((node, mark)), _ => None }).collect();
        let (mut words, mut stack) = (Vec::with_capacity(tokens.len()), vec![root]);
        while let Some(at) = stack.pop() {
            let Some(Mark { ink: Ink::Token { width, line: [ascent, descent], page, letters, .. }, x, y, .. }) = places.get(&at) else {
                stack.extend(self.doc.nodes[at].children.iter().rev());
                continue;
            };
            let pixel = |value: f64| value.round().clamp(-MAX_SIDE, MAX_SIDE) as i32;
            let node = self.doc.nodes[at].children.iter().copied().find(|&child| matches!(self.doc.nodes[child].kind, NodeKind::Text(_) | NodeKind::Cdata(_)));
            let (node, text) = if *page { (at, String::new()) } else { (node.unwrap_or(at), self.text(at)) };
            let count = text.chars().count();
            // One large operator covers its place evenly.
            let even = [(0.0, Letters { first: 0, right: false, places: (0..=count).map(|at| width * at as f64 / count.max(1) as f64).collect() })];
            for (from, own) in if letters.is_empty() { &even[..] } else { &letters[..] } {
                let all = own.places.last().copied().unwrap_or(0.0);
                let (left, right) = (pixel(x + from), pixel(x + from + all));
                let place = |&at: &f64| if own.right { right - pixel(x + from + all - at) } else { pixel(x + from + at) - left };
                words.push(Word { node, text: text.chars().skip(own.first).take(own.places.len().saturating_sub(1)).collect(), x: left, y: pixel(above + y - ascent),
                    places: own.places.iter().map(place).collect(), right_to_left: own.right, ascent: pixel(*ascent), descent: pixel(*descent), page: *page });
            }
        }
        words
    }

    /// A hollow box stands for a character that no font has.
    fn missing(&mut self, frame: &mut Frame, character: char, size: f64, color: Option<u32>) {
        let advance = if character.is_whitespace() { 0.25 } else { 0.6 } * size;
        if !character.is_whitespace() {
            let (left, wide, high, pen) = (frame.width + 0.05 * size, 0.5 * size, 0.65 * size, (0.05 * size).max(1.0));
            if let Some(color) = color {
                for (x, y, width, height) in [(left, -high, wide, pen), (left, -pen, wide, pen), (left, -high, pen, high), (left + wide - pen, -high, pen, high)] {
                    frame.marks.push(Mark { ink: Ink::Rule { width, height }, x, y, color });
                }
            }
            self.marks += 4;
            frame.ink = Some(frame.ink.map_or([high, 0.0], |own| [own[0].max(high), own[1].max(0.0)]));
        }
        frame.width += advance;
    }

    fn shape(&mut self, face: &Face, shape: &Shape, size: f64, vertical: bool, color: Option<u32>) -> Frame {
        let ink = (shape.ascent + shape.descent > 0.0).then_some([shape.ascent * size, shape.descent * size]);
        let mut marks = Vec::new();
        if let (Some(color), true) = (color, ink.is_some()) {
            self.marks += shape.parts.len();
            for &(glyph, at) in &shape.parts {
                let (x, y) = if vertical { (0.0, -at * size) } else { (at * size, 0.0) };
                marks.push(Mark { ink: Ink::Glyph { font: face.font.clone(), glyph, size: [size; 2], tie: None, wait: None }, x, y, color });
            }
        }
        Frame { width: shape.width * size, ascent: shape.ascent * size, descent: shape.descent * size, ink, italic: shape.italic * size, accent: None, marks }
    }

    /// Stretch one character. A font without larger forms, here or in the
    /// mathematical font, gives a scaled glyph.
    fn stretched(&mut self, character: char, node: usize, vertical: bool, target: f64) -> Option<Frame> {
        let style = self.style(node);
        let settings = self.settings(node);
        // Flat accents replace the form that has the right size.
        let flat = self.forms.get(&node) == Some(b"flac") && text::features(&settings).contains(&(*b"flac", 1));
        let usual: Vec<_> = text::features(&settings).iter().copied().filter(|feature| feature.0 != *b"flac").collect();
        let size = f64::from(style.font_size) * self.zoom;
        if size <= 0.0 { return None; }
        let color = self.color(style);
        let own = self.face(style, character)?;
        let waits = self.fonts.want(&style.font_families, &style.wanted_font(), character.encode_utf8(&mut [0; 4]));
        for face in std::iter::once(own.clone()).chain(self.fonts.math()) {
            let glyph = face.font.glyph_index(character);
            if glyph == 0 { continue; }
            let math = MathFont::new(&face.font);
            let form = face.shaper.letter(&face.font, character, glyph, &usual);
            let own = (form != glyph).then(|| math.stretch(form, vertical, target / size).or_else(|| Some(math.single(form)).filter(|shape| shape.extent(vertical) * size >= target))).flatten();
            if let Some(mut shape) = own.or_else(|| math.stretch(glyph, vertical, target / size)) {
                if let (true, [(part, _)]) = (flat, &shape.parts[..]) {
                    let other = face.shaper.letter(&face.font, character, *part, &[(*b"flac", 1)]);
                    if other != *part { shape = math.single(other); }
                }
                let mut frame = self.shape(&face, &shape, size, vertical, color);
                frame.hold(waits.get(&character));
                return Some(frame);
            }
        }
        let glyph = own.shaper.letter(&own.font, character, own.font.glyph_index(character), &text::features(&settings));
        let shape = MathFont::new(&own.font).single(glyph);
        let mut frame = self.shape(&own, &shape, size, vertical, color);
        frame.hold(waits.get(&character));
        let natural = if vertical { frame.above() + frame.below() } else { frame.width };
        if natural > 0.0 && target > natural {
            let scale = target / natural;
            for mark in &mut frame.marks {
                if let Ink::Glyph { size, .. } = &mut mark.ink { size[usize::from(vertical)] *= scale; }
            }
            if vertical {
                frame.ascent *= scale;
                frame.descent *= scale;
                frame.ink = frame.ink.map(|ink| ink.map(|edge| edge * scale));
            } else { frame.width *= scale; }
        }
        Some(frame)
    }

    fn space(&mut self, node: usize) -> Frame {
        let style = self.style(node);
        let size = |name| self.length(node, name).unwrap_or(0.0).max(0.0);
        let ascent = size("height");
        let (width, descent) = (self.fixed(style, false, size("width")), self.fixed(style, true, ascent + size("depth")) - ascent);
        Frame { width, ascent, descent, ink: Some([ascent, descent]), ..Frame::default() }
    }
}

/// text-transform: math-auto.
pub(crate) fn italic_letter(letter: char) -> Option<char> {
    let code = letter as u32;
    char::from_u32(match code {
        0x41..=0x5a => code + 0x1d3f3,
        0x68 => 0x210e,
        0x61..=0x7a => code + 0x1d3ed,
        0x131 => 0x1d6a4,
        0x237 => 0x1d6a5,
        0x391..=0x3a1 | 0x3a3..=0x3a9 => code - 0x391 + 0x1d6e2,
        0x3b1..=0x3c9 => code - 0x3b1 + 0x1d6fc,
        0x3d1 => 0x1d717,
        0x3d5 => 0x1d719,
        0x3d6 => 0x1d71b,
        0x3f0 => 0x1d718,
        0x3f1 => 0x1d71a,
        0x3f4 => 0x1d6f3,
        0x3f5 => 0x1d716,
        0x2202 => 0x1d715,
        0x2207 => 0x1d6fb,
        _ => return None,
    })
}

#[cfg(test)]
#[path = "mathml_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "mathml_made_tests.rs"]
mod made_tests;

#[cfg(test)]
#[path = "mathml_older_tests.rs"]
mod older_tests;

#[cfg(test)]
#[path = "mathml_layout_tests.rs"]
mod layout_tests;
