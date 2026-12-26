//! Glyphs with colors of their own: the layers and paint graphs of `COLR`
//! with the colors of `CPAL`.
//! https://learn.microsoft.com/en-us/typography/opentype/spec/colr
use super::color_paint::{Area, Extend, Fill, Gradient, Line, Mask, Mode, Surface};
use super::*;
use std::collections::HashMap;
use std::rc::Rc;

/// The palette entry that stands for the color of the text.
const FOREGROUND: u16 = 0xffff;
/// Paints of one glyph, counted each time that the graph comes to them.
const MAX_PAINTS: usize = 1 << 16;
/// Paints above a paint. The graph is walked on the native stack.
const MAX_NESTING: usize = 128;
/// What all paints of one glyph may cost: pixels that they touch, rows that
/// each point of a shape takes part in, and data that is read.
const MAX_WORK: usize = 1 << 28;
/// The part of it for a glyph of any size, and for each pixel of the square of
/// the font size. The glyphs of a large emoji font need less than half of it.
const GLYPH_WORK: usize = 1 << 22;
const PIXEL_WORK: usize = 1 << 11;

/// The picture of a glyph with its own colors.
#[derive(Debug, Default)]
pub struct ColorBitmap {
    pub left: i32,
    /// From the baseline, downward.
    pub top: i32,
    pub width: usize,
    pub height: usize,
    /// Alpha, red, green and blue, where the alpha is not part of the others.
    pub pixels: Vec<u32>,
    /// Whether the picture has the color of the text in it.
    pub foreground: bool,
}

impl ColorBitmap {
    /// The same picture with other sides, at the same corner.
    pub(crate) fn resized(&self, columns: usize, rows: usize) -> Self {
        let pixels = super::color_paint::resized(&self.pixels, [self.width, self.height], [columns, rows]);
        Self { left: self.left, top: self.top, width: columns, height: rows, pixels, foreground: self.foreground }
    }
}

/// The color tables of a font, as far as their heads are in order.
#[derive(Debug)]
pub(super) struct Colors {
    table: Table,
    /// The colors of the first palette.
    palette: Table,
}

impl Colors {
    /// Layers need a palette, so that a font without a usable one has no
    /// color glyphs. Its outlines stay.
    pub fn read(source: &[u8], tables: &BTreeMap<[u8; 4], Table>) -> Option<Self> {
        let table = *tables.get(b"COLR")?;
        let data = bytes(source, table.start, table.len).ok()?;
        match u16_at(data, 0).ok()? { 0 => bytes(data, 0, 14), 1 => bytes(data, 0, 34), _ => return None }.ok()?;
        Some(Self { table, palette: palette(source, tables)? })
    }
}

/// The colors of the first palette.
pub(super) fn palette(source: &[u8], tables: &BTreeMap<[u8; 4], Table>) -> Option<Table> {
    let cpal = *tables.get(b"CPAL")?;
    let data = bytes(source, cpal.start, cpal.len).ok()?;
    let word = |at| u16_at(data, at).ok().map(usize::from);
    let (count, palettes, records, start, first) = (word(2)?, word(4)?, word(6)?, u32_at(data, 8).ok()? as usize, word(12)?);
    if count == 0 || palettes == 0 || first + count > records { return None; }
    let start = start.checked_add(4 * first)?;
    bytes(data, start, 4 * count).ok()?;
    Some(Table { start: cpal.start + start, len: 4 * count })
}

/// The paint graph is too large. Everything else that is wrong in a graph
/// leaves out one part of it.
struct Stop;
type Step<T = ()> = std::result::Result<T, Stop>;

/// From design units to other ones: `x' = ax + cy + e` and `y' = bx + dy + f`.
pub(super) type Matrix = [f64; 6];

/// The matrix that does the inner step first.
fn joined([a, b, c, d, e, f]: Matrix, [g, h, i, j, k, l]: Matrix) -> Matrix {
    [a * g + c * h, b * g + d * h, a * i + c * j, b * i + d * j, a * k + c * l + e, b * k + d * l + f]
}

pub(super) fn moved([a, b, c, d, e, f]: Matrix, [x, y]: [f64; 2]) -> [f64; 2] { [a * x + c * y + e, b * x + d * y + f] }

fn around(matrix: Matrix, [x, y]: [f64; 2]) -> Matrix {
    joined(joined([1.0, 0.0, 0.0, 1.0, x, y], matrix), [1.0, 0.0, 0.0, 1.0, -x, -y])
}

/// One table of a graph, with the values of this instance.
enum Paint {
    Layers(std::ops::Range<usize>),
    Fill(Fill),
    Glyph { child: usize, glyph: u16 },
    Color(u16),
    Moved { child: usize, matrix: Matrix },
    Joined { source: usize, mode: Mode, backdrop: usize },
}

/// What a variable font adds to the values of the table.
struct Deltas<'a> {
    store: &'a [u8],
    weights: Vec<f64>,
    map: Option<&'a [u8]>,
}

impl Deltas<'_> {
    /// Values without data in the store keep what the table says.
    fn value(&self, first: u32, index: u32) -> f64 {
        if first == u32::MAX { return 0.0; }
        let Some(index) = first.checked_add(index) else { return 0.0 };
        let place = match self.map { Some(map) => variations::map_entry(map, index), None => Ok(((index >> 16) as u16, index as u16)) };
        place.and_then(|(outer, inner)| variations::item_delta(self.store, &self.weights, outer, inner)).unwrap_or(0.0)
    }
}

struct Painter<'a> {
    font: &'a Font,
    data: &'a [u8],
    palette: &'a [u8],
    deltas: Option<Deltas<'a>>,
    text: [f64; 4],
    /// Whether a paint has asked for the color of the text.
    foreground: bool,
    outlines: HashMap<u16, Rc<Outline>>,
    paints: usize,
    work: usize,
    /// The paints from the root to the one in work.
    path: Vec<usize>,
}

/// The value of a signed number with 14 bits after the point.
const SMALL: f64 = 16384.0;

impl<'a> Painter<'a> {
    fn new(font: &'a Font, colors: &Colors, text: u32) -> Self {
        let data = font.table(&colors.table);
        let deltas = font.instance.as_ref().and_then(|instance| {
            let at = |at| u32_at(data, at).ok().filter(|offset| *offset != 0).and_then(|offset| data.get(offset as usize..));
            if u16_at(data, 0).ok()? == 0 { return None; }
            let store = at(30)?;
            Some(Deltas { store, weights: variations::regions(store, &instance.place).ok()?, map: at(26) })
        });
        Self {
            font, data, palette: font.table(&colors.palette), deltas, text: color_paint::linear(text | 0xff00_0000), foreground: false,
            outlines: HashMap::new(), paints: MAX_PAINTS, work: MAX_WORK, path: Vec::new(),
        }
    }

    fn word(&self, at: usize) -> Option<u16> { u16_at(self.data, at).ok() }
    fn long(&self, at: usize) -> Option<u32> { u32_at(self.data, at).ok() }

    /// The table that an offset of a paint points to.
    fn child(&self, paint: usize, at: usize) -> Option<usize> {
        let offset = bytes(self.data, paint + at, 3).ok()?.iter().fold(0, |all, byte| all << 8 | usize::from(*byte));
        (offset != 0).then(|| paint + offset).filter(|child| *child < self.data.len())
    }

    /// Signed words in a row, and what the instance adds. Its first index
    /// stands behind them.
    fn words<const COUNT: usize>(&self, at: usize, variable: bool) -> Option<[f64; COUNT]> {
        let mut values = [0.0; COUNT];
        for (index, value) in values.iter_mut().enumerate() { *value = f64::from(i16_at(self.data, at + 2 * index).ok()?); }
        if variable { self.vary(&mut values, at + 2 * COUNT)?; }
        Some(values)
    }

    fn vary(&self, values: &mut [f64], at: usize) -> Option<()> {
        let first = self.long(at)?;
        if let Some(deltas) = &self.deltas {
            for (index, value) in values.iter_mut().enumerate() { *value += deltas.value(first, index as u32); }
        }
        Some(())
    }

    /// A color in linear light. Its alpha is not part of the others.
    fn color(&mut self, entry: u16, alpha: f64) -> Option<[f64; 4]> {
        let mut color = if entry == FOREGROUND { self.foreground = true; self.text } else {
            let &[blue, green, red, alpha] = self.palette.as_chunks::<4>().0.get(usize::from(entry))?;
            color_paint::linear(u32::from_be_bytes([alpha, red, green, blue]))
        };
        color[3] *= alpha.clamp(0.0, 1.0);
        Some(color)
    }

    fn line(&mut self, at: usize, variable: bool) -> Option<Line> {
        let extend = match *self.data.get(at)? { 1 => Extend::Repeat, 2 => Extend::Reflect, _ => Extend::Pad };
        let (count, size) = (usize::from(self.word(at + 1)?), if variable { 10 } else { 6 });
        bytes(self.data, at + 3, count * size).ok()?;
        self.work = self.work.saturating_sub(32 * count);
        let mut stops = Vec::with_capacity(count);
        for at in (0..count).map(|index| at + 3 + index * size) {
            let mut values = [f64::from(i16_at(self.data, at).ok()?), f64::from(i16_at(self.data, at + 4).ok()?)];
            if variable { self.vary(&mut values, at + 6)?; }
            stops.push((values[0] / SMALL, self.color(self.word(at + 2)?, values[1] / SMALL)?));
        }
        Some(Line::new(stops, extend))
    }

    /// Read the table of a paint. Damaged and unknown ones have none.
    fn paint(&mut self, at: usize) -> Option<Paint> {
        let format = *self.data.get(at)?;
        let variable = matches!(format, 2..=9 | 12..=31) && format % 2 == 1;
        let turn = |value: f64| value / SMALL * std::f64::consts::PI;
        Some(match format {
            1 => {
                let first = self.long(at + 2)? as usize;
                Paint::Layers(first..first.checked_add(usize::from(self.data[at + 1]))?)
            }
            2 | 3 => {
                let [alpha] = self.words(at + 3, variable)?;
                Paint::Fill(Fill::Solid(self.color(self.word(at + 1)?, alpha / SMALL)?))
            }
            4..=9 => {
                let gradient = match format {
                    4 | 5 => {
                        let [x0, y0, x1, y1, x2, y2] = self.words(at + 4, variable)?;
                        Gradient::Linear([[x0, y0], [x1, y1], [x2, y2]])
                    }
                    6 | 7 => {
                        let mut circles: [f64; 6] = self.words(at + 4, variable)?;
                        // The radii have no sign in the file.
                        for index in [2, 5] { if i16_at(self.data, at + 4 + 2 * index).ok()? < 0 { circles[index] += 65536.0; } }
                        let [x0, y0, r0, x1, y1, r1] = circles;
                        Gradient::Radial([[x0, y0, r0], [x1, y1, r1]])
                    }
                    _ => {
                        let [x, y, start, end] = self.words(at + 4, variable)?;
                        Gradient::Sweep([x, y], [start, end].map(|angle| (angle / SMALL + 1.0) * 180.0))
                    }
                };
                let line = self.child(at, 1)?;
                Paint::Fill(Fill::Gradient(gradient, self.line(line, variable)?))
            }
            10 => Paint::Glyph { child: self.child(at, 1)?, glyph: self.word(at + 4)? },
            11 => Paint::Color(self.word(at + 1)?),
            12..=31 => {
                let matrix = match format {
                    12 | 13 => {
                        let table = self.child(at, 4)?;
                        let mut values = [0.0; 6];
                        for (index, value) in values.iter_mut().enumerate() { *value = f64::from(self.long(table + 4 * index)? as i32); }
                        if variable { self.vary(&mut values, table + 24)?; }
                        values.map(|value| value / 65536.0)
                    }
                    14 | 15 => { let [x, y] = self.words(at + 4, variable)?; [1.0, 0.0, 0.0, 1.0, x, y] }
                    16 | 17 => { let [x, y] = self.words(at + 4, variable)?; [x / SMALL, 0.0, 0.0, y / SMALL, 0.0, 0.0] }
                    18 | 19 => { let [x, y, center @ ..] = self.words::<4>(at + 4, variable)?; around([x / SMALL, 0.0, 0.0, y / SMALL, 0.0, 0.0], center) }
                    20 | 21 => { let [scale] = self.words(at + 4, variable)?; [scale / SMALL, 0.0, 0.0, scale / SMALL, 0.0, 0.0] }
                    22 | 23 => { let [scale, center @ ..] = self.words::<3>(at + 4, variable)?; around([scale / SMALL, 0.0, 0.0, scale / SMALL, 0.0, 0.0], center) }
                    24..=27 => {
                        let (angle, center) = if format < 26 { let [angle] = self.words(at + 4, variable)?; (angle, [0.0; 2]) }
                            else { let [angle, center @ ..] = self.words::<3>(at + 4, variable)?; (angle, center) };
                        let (sin, cos) = turn(angle).sin_cos();
                        around([cos, sin, -sin, cos, 0.0, 0.0], center)
                    }
                    _ => {
                        let (angles, center) = if format < 30 { (self.words(at + 4, variable)?, [0.0; 2]) }
                            else { let [x, y, center @ ..] = self.words::<4>(at + 4, variable)?; ([x, y], center) };
                        let [x, y] = angles.map(|angle| turn(angle).tan());
                        around([1.0, y, -x, 1.0, 0.0, 0.0], center)
                    }
                };
                Paint::Moved { child: self.child(at, 1)?, matrix }
            }
            32 => Paint::Joined { source: self.child(at, 1)?, mode: Mode::numbered(*self.data.get(at + 4)?), backdrop: self.child(at, 5)? },
            _ => return None,
        })
    }

    /// The paints of a slice of the list of layers, if it has all of them.
    fn layers(&self, slice: std::ops::Range<usize>) -> Option<Vec<usize>> {
        let list = self.long(18).filter(|offset| *offset != 0)? as usize;
        if slice.end > self.long(list)? as usize { return None; }
        slice.map(|index| list.checked_add(self.long(list + 4 + 4 * index)? as usize)).collect()
    }

    /// The root of the graph for a glyph.
    fn root(&self, glyph: u16) -> Option<usize> {
        let list = self.long(14).filter(|offset| *offset != 0)? as usize;
        let count = self.long(list)? as usize;
        let record = find(self.data.get(list + 4..)?, count, glyph)?;
        list.checked_add(u32_at(record, 2).ok()? as usize)
    }

    fn outline(&mut self, glyph: u16) -> Option<Rc<Outline>> {
        if let Some(outline) = self.outlines.get(&glyph) { return Some(outline.clone()); }
        let outline = Rc::new(self.font.outline(glyph, &mut Vec::new(), &mut Budget::default()).ok()?);
        self.work = self.work.saturating_sub(32 * outline.points.len());
        self.outlines.insert(glyph, outline.clone());
        Some(outline)
    }

    /// Go to a paint, unless it is one of those above it.
    fn enter(&mut self, at: usize) -> Step<Option<Paint>> {
        if self.path.contains(&at) { return Ok(None); }
        if self.paints == 0 || self.work == 0 || self.path.len() >= MAX_NESTING { return Err(Stop); }
        self.paints -= 1;
        Ok(self.paint(at))
    }

    /// What the paints below this one can reach.
    fn area(&mut self, at: usize, matrix: Matrix) -> Step<Area> {
        let Some(paint) = self.enter(at)? else { return Ok(Area::Nothing) };
        self.path.push(at);
        let area = match paint {
            Paint::Fill(_) => Area::All,
            Paint::Glyph { glyph, .. } => match self.outline(glyph) {
                Some(outline) => { self.work(outline.points.len())?; Area::of(&outline, matrix) }
                None => Area::Nothing,
            },
            Paint::Layers(slice) => {
                let mut all = Area::Nothing;
                for layer in self.layers(slice).unwrap_or_default() { all = all.with(self.area(layer, matrix)?); }
                all
            }
            Paint::Color(glyph) => match self.root(glyph) { Some(root) => self.area(root, matrix)?, None => Area::Nothing },
            Paint::Moved { child, matrix: inner } => self.area(child, joined(matrix, inner))?,
            Paint::Joined { source, mode, backdrop } => {
                let (source, backdrop) = (self.area(source, matrix)?, self.area(backdrop, matrix)?);
                mode.area(source, backdrop)
            }
        };
        self.path.pop();
        Ok(area)
    }

    fn work(&mut self, amount: usize) -> Step {
        self.work = self.work.checked_sub(amount).ok_or(Stop)?;
        Ok(())
    }

    fn draw(&mut self, at: usize, matrix: Matrix, clip: &Mask, surface: &mut Surface) -> Step {
        let Some(paint) = self.enter(at)? else { return Ok(()) };
        self.path.push(at);
        match paint {
            Paint::Fill(fill) => {
                self.work(clip.pixels())?;
                surface.fill(&fill, matrix, clip);
            }
            Paint::Glyph { child, glyph } => {
                if let Some(clip) = self.shape(glyph, matrix, clip)? { self.draw(child, matrix, &clip, surface)?; }
            }
            Paint::Layers(slice) => for layer in self.layers(slice).unwrap_or_default() { self.draw(layer, matrix, clip, surface)?; },
            Paint::Color(glyph) => if let Some(root) = self.root(glyph) { self.draw(root, matrix, clip, surface)?; },
            Paint::Moved { child, matrix: inner } => self.draw(child, joined(matrix, inner), clip, surface)?,
            Paint::Joined { source, mode, backdrop } => self.join(source, mode, backdrop, matrix, clip, surface)?,
        }
        self.path.pop();
        Ok(())
    }

    /// Both sides have a surface of their own. The clip counts for the result.
    fn join(&mut self, source: usize, mode: Mode, backdrop: usize, matrix: Matrix, clip: &Mask, surface: &mut Surface) -> Step {
        self.work(4 * clip.pixels())?;
        let whole = clip.whole();
        let (mut above, mut below) = (Surface::new(&whole), Surface::new(&whole));
        self.draw(backdrop, matrix, &whole, &mut below)?;
        self.draw(source, matrix, &whole, &mut above)?;
        below.join(&above, mode);
        surface.lay(&below, clip);
        Ok(())
    }

    /// The part of the clip that is inside of an outline.
    fn shape(&mut self, glyph: u16, matrix: Matrix, clip: &Mask) -> Step<Option<Mask>> {
        let Some(outline) = self.outline(glyph) else { return Ok(None) };
        self.work(clip.pixels() + clip.window.height() * outline.points.len())?;
        Ok(clip.inside(&outline, matrix))
    }

    fn finish(&self, surface: Surface) -> ColorBitmap {
        let mask = surface.window;
        ColorBitmap { left: mask.0[0], top: mask.0[1], width: mask.width(), height: mask.height(), pixels: surface.encoded(), foreground: self.foreground }
    }

    /// The picture by the graph of version 1.
    fn graph(&mut self, glyph: u16, root: usize, matrix: Matrix) -> Step<Option<ColorBitmap>> {
        let area = self.area(root, matrix)?;
        let clip = self.clip(glyph);
        // A graph that goes on without an end needs a clip.
        let area = match (&clip, area) {
            (None, Area::All) => return Ok(None),
            (None, area) => area,
            (Some(clip), area) => Area::of(clip, matrix).within(area),
        };
        let Some(whole) = area.pixels().ok_or(Stop)? else { return Ok(Some(ColorBitmap::default())) };
        let mut surface = Surface::new(&whole);
        let clip = match &clip { Some(clip) => whole.inside(clip, matrix), None => Some(whole) };
        self.paints = MAX_PAINTS;
        self.path.clear();
        if let Some(clip) = clip { self.draw(root, matrix, &clip, &mut surface)?; }
        Ok(Some(self.finish(surface)))
    }

    /// The box that a font may give for the picture of a glyph.
    fn clip(&self, glyph: u16) -> Option<Outline> {
        let list = self.long(22).filter(|offset| *offset != 0)? as usize;
        let count = self.long(list.checked_add(1)?)? as usize;
        let records = self.data.get(list + 5..)?.as_chunks::<7>().0;
        let records = &records[..count.min(records.len())];
        let word = |record: &[u8; 7], at: usize| u16::from_be_bytes([record[at], record[at + 1]]);
        let record = records[..records.partition_point(|record| word(record, 0) <= glyph)].last().filter(|record| glyph <= word(record, 2))?;
        let at = list + record[4..].iter().fold(0, |all, byte| all << 8 | usize::from(*byte));
        let format = *self.data.get(at)?;
        if !matches!(format, 1 | 2) { return None; }
        let [left, bottom, right, top] = self.words(at + 1, format == 2)?;
        let [left, bottom, right, top] = [left.floor(), bottom.floor(), right.ceil(), top.ceil()].map(|edge| edge as f32);
        let points = [[left, bottom], [left, top], [right, top], [right, bottom]].map(|[x, y]| Point { x, y, on: true });
        Some(Outline { points: points.to_vec(), ends: vec![3] })
    }

    /// The picture by the layers of version 0. The first one is the lowest.
    fn stack(&mut self, glyph: u16, matrix: Matrix) -> Step<Option<ColorBitmap>> {
        let slice = || {
            let records = self.data.get(self.long(4)? as usize..)?;
            let record = find(records, self.word(2)?.into(), glyph)?;
            let (first, count) = (usize::from(u16_at(record, 2).ok()?), usize::from(u16_at(record, 4).ok()?));
            if first + count > usize::from(self.word(12)?) { return None; }
            bytes(self.data, (self.long(8)? as usize).checked_add(4 * first)?, 4 * count).ok()
        };
        let Some(slice) = slice() else { return Ok(None) };
        let layers: Vec<_> = slice.as_chunks::<4>().0.iter().map(|&[a, b, c, d]| (u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d]))).collect();
        let mut area = Area::Nothing;
        for (glyph, _) in &layers { area = area.with(self.outline(*glyph).map_or(Area::Nothing, |outline| Area::of(&outline, matrix))); }
        let Some(whole) = area.pixels().ok_or(Stop)? else { return Ok(Some(ColorBitmap::default())) };
        let mut surface = Surface::new(&whole);
        for (glyph, entry) in layers {
            let (Some(color), Some(clip)) = (self.color(entry, 1.0), self.shape(glyph, matrix, &whole)?) else { continue };
            self.work(clip.pixels())?;
            surface.fill(&Fill::Solid(color), matrix, &clip);
        }
        Ok(Some(self.finish(surface)))
    }
}

/// The record of a glyph in a sorted list of records with six bytes.
fn find(records: &[u8], count: usize, glyph: u16) -> Option<&[u8; 6]> {
    let records = records.as_chunks::<6>().0;
    let records = &records[..count.min(records.len())];
    let index = records.binary_search_by_key(&glyph, |record| u16::from_be_bytes([record[0], record[1]])).ok()?;
    Some(&records[index])
}

/// The edges of glyphs by glyph and units.
pub(super) type Edges = Arc<std::sync::Mutex<HashMap<(u16, u64), Option<[f64; 4]>>>>;

impl Font {
    pub(crate) fn has_colors(&self) -> bool { self.colors.is_some() || self.pictures.as_ref().is_some_and(|pictures| pictures.have_colors()) || self.documents.is_some() }

    /// Whether glyphs can be anything else than outlines.
    pub(crate) fn has_pictures(&self) -> bool { self.has_colors() || self.pictures.is_some() }

    /// The shades of a glyph in the color of the text.
    pub(crate) fn shades(&self, glyph: u16, size: f32, text: u32) -> Option<ColorBitmap> {
        let image = [false, true].into_iter().find_map(|scaled| self.shaded_picture(glyph, size, scaled))?;
        let pixels = image.coverage.iter().map(|cover| u32::from(*cover) << 24 | text & 0xff_ffff).collect();
        Some(ColorBitmap { left: image.left, top: image.top, width: image.width, height: image.height, pixels, foreground: true })
    }

    /// What stands for a glyph in place of its outline.
    pub(crate) fn picture(&self, glyph: u16, size: f32, text: u32) -> Option<ColorBitmap> {
        self.color_glyph(glyph, size, text).or_else(|| if self.outline_bounds(glyph).is_none() { self.shades(glyph, size, text) } else { None })
    }

    /// Left, bottom, right and top edge of a glyph without an outline, for a
    /// font size of one.
    pub(super) fn picture_bounds(&self, glyph: u16) -> Option<[f64; 4]> {
        const SIZE: f32 = 64.0;
        if !self.has_pictures() { return None; }
        let key = (glyph, self.units.to_bits());
        if let Some(edges) = self.edges.lock().ok()?.get(&key) { return *edges; }
        let image = self.color_glyph(glyph, SIZE, 0).or_else(|| self.shades(glyph, SIZE, 0)).filter(|image| image.width * image.height > 0);
        let edges = image.map(|image| {
            let (left, top) = (f64::from(image.left), f64::from(-image.top));
            [left, top - image.height as f64, left + image.width as f64, top].map(|side| side / f64::from(SIZE))
        });
        self.edges.lock().ok()?.insert(key, edges);
        edges
    }

    /// The picture of a glyph that the font gives colors, next to text of this
    /// color. Other glyphs have none, and their shades or outline count. A size
    /// that the font has comes first, then others, then layers of color, and then
    /// documents.
    pub(crate) fn color_glyph(&self, glyph: u16, size: f32, text: u32) -> Option<ColorBitmap> {
        if !size.is_finite() || !(0.25..=512.0).contains(&size) || usize::from(glyph) >= self.advances.len() { return None; }
        for scaled in [false, true] {
            if let Some(picture) = self.colored_picture(glyph, size, text, scaled) { return Some(picture); }
            if self.shaded_picture(glyph, size, scaled).is_some() { return None; }
        }
        self.layered(glyph, size, text).or_else(|| self.described_picture(glyph, size, text))
    }

    /// A glyph with layers or with a paint graph.
    fn layered(&self, glyph: u16, size: f32, text: u32) -> Option<ColorBitmap> {
        let colors = self.colors.as_ref()?;
        let mut painter = Painter::new(self, colors, text);
        painter.work = MAX_WORK.min(GLYPH_WORK + PIXEL_WORK * (size * size) as usize);
        let scale = f64::from(size) / self.units;
        let matrix = [scale, 0.0, 0.0, -scale, 0.0, 0.0];
        // A graph counts before the layers for older readers.
        let root = if painter.word(0) == Some(1) { painter.root(glyph) } else { None };
        match root { Some(root) => painter.graph(glyph, root, matrix), None => painter.stack(glyph, matrix) }.ok().flatten()
    }
}

#[cfg(test)]
#[path = "font_color_tests.rs"]
mod tests;
