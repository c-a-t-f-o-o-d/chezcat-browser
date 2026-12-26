//! Glyph outlines of the `CFF ` and CFF2 tables.
//! Adobe Technical Notes #5176, The Compact Font Format Specification, and
//! #5177, The Type 2 Charstring Format, and
//! https://learn.microsoft.com/en-us/typography/opentype/spec/cff2
//!
//! Hints count only for the pixels of a size, in `fitted`.
use super::{bytes, u16_at, u32_at, variations, Outline, Point, Result, MAX_CONTOURS, MAX_POINTS};

#[path = "font_cff_hints.rs"]
mod hints;
use hints::{Hints, Values};

/// Numbers and operators that one glyph may take. Subroutines can call each
/// other, so that the size of the table is no bound.
const MAX_STEPS: usize = 1 << 20;
const MAX_CALLS: usize = 10;
/// Bytes of a dictionary that is read for each fitted glyph.
const MAX_VALUES: usize = 4096;
const MAX_STACK: usize = 513;
const MAX_COORDINATE: f64 = 1_048_576.0;

/// Operators of dictionaries. Those of two bytes start with 12.
const CHARSET: u16 = 15;
const CHAR_STRINGS: u16 = 17;
const PRIVATE: u16 = 18;
const SUBROUTINES: u16 = 19;
const VARIATION: u16 = 22;
const BLEND: u16 = 23;
const VARIATIONS: u16 = 24;
const CHAR_STRING_TYPE: u16 = 12 << 8 | 6;
const FONT_MATRIX: u16 = 12 << 8 | 7;
const COLLECTION: u16 = 12 << 8 | 30;
const PARTS: u16 = 12 << 8 | 36;
const SELECT: u16 = 12 << 8 | 37;

/// A list of objects of any size.
#[derive(Clone, Copy, Debug, Default)]
struct Index {
    count: usize,
    /// Where the offsets start, and how many bytes each has.
    offsets: usize,
    width: usize,
}

impl Index {
    /// The list at a place and the place after it.
    fn parse(table: &[u8], at: usize, two: bool) -> Result<(Self, usize)> {
        let (count, at) = if two { (u32_at(table, at)? as usize, at + 4) } else { (usize::from(u16_at(table, at)?), at + 2) };
        if count == 0 { return Ok((Self::default(), at)); }
        let width = usize::from(bytes(table, at, 1)?[0]);
        if !(1..=4).contains(&width) { return Err("Invalid CFF offset size.".into()); }
        let out = Self { count, offsets: at + 1, width };
        bytes(table, out.offsets, count.checked_add(1).and_then(|count| count.checked_mul(width)).ok_or("Font offset overflow.")?)?;
        let end = out.offset(table, count)?;
        if out.offset(table, 0)? != out.data() + 1 || end > table.len() { return Err("Invalid CFF index.".into()); }
        Ok((out, end))
    }
    /// Offsets count from the byte before the first object.
    fn data(&self) -> usize { self.offsets + (self.count + 1) * self.width - 1 }
    fn offset(&self, table: &[u8], index: usize) -> Result<usize> {
        let value = bytes(table, self.offsets + index * self.width, self.width)?.iter().fold(0, |value, byte| value << 8 | usize::from(*byte));
        Ok(self.data() + value)
    }
    fn get<'a>(&self, table: &'a [u8], index: usize) -> Result<&'a [u8]> {
        if index >= self.count { return Err("A CFF object is missing.".into()); }
        let (start, end) = (self.offset(table, index)?, self.offset(table, index + 1)?);
        if start <= self.data() { return Err("Invalid CFF offsets.".into()); }
        bytes(table, start, end.checked_sub(start).ok_or("Invalid CFF offsets.")?)
    }
}

/// The integer that starts with this byte, and how many bytes follow it. Both
/// dictionaries and charstrings have these forms.
fn integer(first: u8, rest: &[u8]) -> Result<Option<(f64, usize)>> {
    let second = || bytes(rest, 0, 1).map(|byte| f64::from(byte[0]));
    let first_value = f64::from(first);
    Ok(Some(match first {
        28 => (f64::from(u16_at(rest, 0)? as i16), 2),
        32..=246 => (first_value - 139.0, 0),
        247..=250 => ((first_value - 247.0) * 256.0 + second()? + 108.0, 1),
        251..=254 => (-(first_value - 251.0) * 256.0 - second()? - 108.0, 1),
        _ => return Ok(None),
    }))
}

/// The entries of a dictionary: operators and the numbers before them.
struct Dict(Vec<(u16, Vec<f64>)>);

impl Dict {
    fn parse(data: &[u8]) -> Result<Self> { Self::varied(data, None) }

    /// The entries in an instance, with the weights of the regions of a part of
    /// the variation store.
    fn varied(data: &[u8], weights: Option<&dyn Fn(usize) -> Result<Vec<f64>>>) -> Result<Self> {
        let (mut part, mut regions) = (0, None);
        let (mut out, mut operands, mut at) = (Vec::new(), Vec::new(), 0);
        while let Some(&first) = data.get(at) {
            at += 1;
            if let Some((value, size)) = integer(first, &data[at..])? {
                operands.push(value);
                at += size;
            } else if first == 29 {
                operands.push(f64::from(u32_at(data, at)? as i32));
                at += 4;
            } else if first == 30 {
                let mut text = String::new();
                'number: loop {
                    let byte = bytes(data, at, 1)?[0];
                    at += 1;
                    for digit in [byte >> 4, byte & 15] {
                        match digit {
                            0..=9 => text.push(char::from(b'0' + digit)),
                            10 => text.push('.'),
                            11 => text.push('E'),
                            12 => text.push_str("E-"),
                            14 => text.push('-'),
                            15 => break 'number,
                            _ => return Err("Invalid number in a CFF dictionary.".into()),
                        }
                    }
                }
                operands.push(text.parse().map_err(|_| "Invalid number in a CFF dictionary.")?);
            } else if first < 28 {
                let mut operator = u16::from(first);
                if first == 12 {
                    operator = 12 << 8 | u16::from(bytes(data, at, 1)?[0]);
                    at += 1;
                }
                if let (Some(weights), BLEND) = (weights, operator) {
                    if regions.is_none() { regions = Some(weights(part)?); }
                    blend(&mut operands, regions.as_deref().unwrap_or_default())?;
                    continue;
                }
                if operator == VARIATION { part = operands.last().map_or(0, |part| *part as usize); }
                out.push((operator, std::mem::take(&mut operands)));
            } else {
                return Err("Invalid CFF dictionary.".into());
            }
            if operands.len() > MAX_STACK { return Err("Too many numbers in a CFF dictionary.".into()); }
        }
        Ok(Self(out))
    }
    fn get(&self, operator: u16) -> Option<&[f64]> {
        self.0.iter().find(|entry| entry.0 == operator).map(|entry| entry.1.as_slice())
    }
    /// The offset or size at the end of the numbers, or one before it.
    fn place(&self, operator: u16, from_end: usize) -> Result<Option<usize>> {
        let Some(values) = self.get(operator) else { return Ok(None) };
        let value = values.len().checked_sub(from_end + 1).map(|at| values[at]).filter(|value| *value >= 0.0 && value.fract() == 0.0);
        value.map(|value| Some(value as usize)).ok_or_else(|| "Invalid offset in a CFF dictionary.".into())
    }
    fn matrix(&self) -> Result<Option<[f64; 6]>> {
        self.get(FONT_MATRIX).map(|values| values.try_into().map_err(|_| "Invalid CFF font matrix.".into())).transpose()
    }
}

/// What a group of glyphs has in common.
#[derive(Debug)]
struct Part {
    subroutines: Index,
    /// The part of the variation store that the glyphs use at first.
    variation: usize,
    /// To units of the font, unless these are the same.
    matrix: Option<[f64; 6]>,
    /// The dictionary with the values for hints.
    private: std::ops::Range<usize>,
}

#[derive(Debug)]
enum Select {
    First,
    /// One byte for each glyph.
    Glyphs(usize),
    /// Records of the first glyph and the part, of three or six bytes.
    Ranges { at: usize, count: usize, wide: bool },
}

#[derive(Debug)]
pub(super) struct Face {
    two: bool,
    glyphs: Index,
    subroutines: Index,
    parts: Vec<Part>,
    select: Select,
    charset: usize,
    /// Where the regions of a variable font are.
    store: Option<usize>,
    /// How far a curve may be from its cubic original.
    tolerance: f64,
}

impl Face {
    pub(super) fn parse(table: &[u8], two: bool, glyphs: usize, units: u16) -> Result<Self> {
        let header = bytes(table, 0, 4)?;
        if header[0] != if two { 2 } else { 1 } { return Err("Unknown CFF version.".into()); }
        let start = usize::from(header[2]);
        let (top, subroutines) = if two {
            let size = usize::from(u16_at(table, 3)?);
            (bytes(table, start, size)?, start + size)
        } else {
            let (names, next) = Index::parse(table, start, false)?;
            let (tops, next) = Index::parse(table, next, false)?;
            if names.count != 1 || tops.count != 1 { return Err("A CFF table must have exactly one font.".into()); }
            (tops.get(table, 0)?, Index::parse(table, next, false)?.1)
        };
        let top = Dict::parse(top)?;
        let subroutines = Index::parse(table, subroutines, two)?.0;
        if !two && top.get(CHAR_STRING_TYPE).is_some_and(|kind| kind != [2.0]) { return Err("Unknown kind of CFF charstrings.".into()); }
        let list = Index::parse(table, top.place(CHAR_STRINGS, 0)?.ok_or("Missing CFF charstrings.")?, two)?.0;
        if list.count != glyphs { return Err("CFF glyph count does not match the font.".into()); }
        let part = |dict: &Dict, outer: Option<[f64; 6]>| -> Result<Part> {
            let (mut subroutines, mut variation, mut values) = (Index::default(), 0, 0..0);
            if let (Some(size), Some(at)) = (dict.place(PRIVATE, 1)?, dict.place(PRIVATE, 0)?) {
                let private = Dict::parse(bytes(table, at, size)?)?;
                values = at..at + size;
                if two { variation = private.place(VARIATION, 0)?.unwrap_or(0); }
                if let Some(offset) = private.place(SUBROUTINES, 0)? {
                    subroutines = Index::parse(table, at.checked_add(offset).ok_or("Font offset overflow.")?, two)?.0;
                }
            }
            let own = if two { None } else { dict.matrix()? };
            let matrix = match (own, outer) { (Some(own), Some(outer)) => Some(product(own, outer)), (own, outer) => own.or(outer) };
            Ok(Part { subroutines, variation, private: values, matrix: matrix.map(|matrix| matrix.map(|value| value * f64::from(units))).filter(|matrix| !is_identity(matrix)) })
        };
        let (parts, select) = if two || top.get(COLLECTION).is_some() {
            let list = Index::parse(table, top.place(PARTS, 0)?.ok_or("Missing CFF font dictionaries.")?, two)?.0;
            let outer = top.matrix()?;
            let parts = (0..list.count).map(|index| part(&Dict::parse(list.get(table, index)?)?, outer)).collect::<Result<Vec<_>>>()?;
            let select = match top.place(SELECT, 0)? {
                Some(at) => Select::parse(table, at, glyphs, parts.len(), two)?,
                None if parts.len() == 1 => Select::First,
                None => return Err("Missing CFF font dictionary selection.".into()),
            };
            (parts, select)
        } else {
            (vec![part(&top, None)?], Select::First)
        };
        Ok(Self { two, glyphs: list, subroutines, parts, select, charset: if two { 0 } else { top.place(CHARSET, 0)?.unwrap_or(0) },
            // The size of the store comes before it.
            store: if two { top.place(VARIATIONS, 0)?.map(|at| at + 2) } else { None }, tolerance: f64::from(units) / 20_000.0 })
    }

    /// The variation store of the table, which has all regions of the font.
    pub(super) fn store<'a>(&self, table: &'a [u8]) -> Option<&'a [u8]> { table.get(self.store?..) }

    /// The weights are those of the regions in this instance, or none for the
    /// default one.
    pub(super) fn outline(&self, table: &[u8], glyph: u16, weights: &[f64]) -> Result<Outline> {
        let mut out = Outline::default();
        let mut steps = MAX_STEPS;
        self.draw(table, usize::from(glyph), [0.0; 2], &mut out, &mut steps, None, weights, false)?;
        Ok(out)
    }

    /// The outline with its hints for this many pixels for each unit.
    pub(super) fn fitted(&self, table: &[u8], glyph: u16, weights: &[f64], scale: f64) -> Result<Outline> {
        let part = &self.parts[self.select.part(table, glyph.into())?];
        // Turned or slanted glyphs have no horizontal stems.
        let [_, turn, _, height, _, up] = part.matrix.unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        if turn != 0.0 || height <= 0.0 || up != 0.0 || part.private.len() > MAX_VALUES { return self.outline(table, glyph, weights); }
        let regions = |part: usize| variations::part_weights(self.store(table).ok_or("Missing CFF variation store.")?, weights, part);
        let values = Values::read(&Dict::varied(&table[part.private.clone()], self.two.then_some(&regions))?);
        let mut out = Outline::default();
        self.draw(table, usize::from(glyph), [0.0; 2], &mut out, &mut { MAX_STEPS }, Some((&values, scale * height)), weights, false)?;
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(&self, table: &[u8], glyph: usize, from: [f64; 2], out: &mut Outline, steps: &mut usize, fit: Option<(&Values, f64)>, weights: &[f64], inside: bool) -> Result<()> {
        let part = &self.parts[self.select.part(table, glyph)?];
        let first = out.points.len();
        let mut pen = Pen { face: self, table, local: part.subroutines, stack: Vec::new(), stems: 0, at: from, open: false, store: [0.0; 32], out, steps, inside, weights, variation: part.variation, blend: None, fit,
            hints: fit.map(|(values, scale)| Hints::new(values.clone(), scale, from[1])), last: from };
        pen.run(self.glyphs.get(table, glyph)?, 0)?;
        pen.close();
        if let Some([a, b, c, d, e, f]) = part.matrix.filter(|_| !inside) {
            for point in &mut out.points[first..] {
                let (x, y) = (f64::from(point.x), f64::from(point.y));
                (point.x, point.y) = ((a * x + c * y + e) as f32, (b * x + d * y + f) as f32);
            }
        }
        Ok(())
    }

    /// The glyph of a character in the standard encoding, by its name.
    fn standard(&self, table: &[u8], code: f64) -> Result<usize> {
        let name = standard_name(code as u8).filter(|_| (0.0..256.0).contains(&code));
        let glyph = name.and_then(|name| match self.charset {
            // The names of the first predefined set are in glyph order.
            0 => Some(usize::from(name)),
            1 | 2 => None,
            at => named(table, at, self.glyphs.count, name),
        });
        glyph.filter(|glyph| *glyph < self.glyphs.count).ok_or_else(|| "A CFF accent names a missing glyph.".into())
    }
}

fn product(inner: [f64; 6], outer: [f64; 6]) -> [f64; 6] {
    let [a, b, c, d, e, f] = inner;
    let [g, h, i, j, k, l] = outer;
    [a * g + b * i, a * h + b * j, c * g + d * i, c * h + d * j, e * g + f * i + k, e * h + f * j + l]
}
fn is_identity(matrix: &[f64; 6]) -> bool {
    matrix.iter().zip([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]).all(|(value, want)| (value - want).abs() < 1e-6)
}

/// The names of the standard encoding are numbered in the order of its codes.
fn standard_name(code: u8) -> Option<u16> {
    let ranges = [(32, 126), (161, 175), (177, 180), (182, 189), (191, 191), (193, 200), (202, 203), (205, 208), (225, 225), (227, 227),
        (232, 235), (241, 241), (245, 245), (248, 251)];
    let mut name = 1;
    for (first, last) in ranges {
        if (first..=last).contains(&code) { return Some(name + u16::from(code - first)); }
        name += u16::from(last - first) + 1;
    }
    None
}

/// The glyph with a name in the character set at this place.
fn named(table: &[u8], at: usize, glyphs: usize, name: u16) -> Option<usize> {
    let format = *table.get(at)?;
    let (mut at, mut glyph) = (at + 1, 1);
    while glyph < glyphs {
        let first = u16_at(table, at).ok()?;
        let more = match format { 0 => 0, 1 => usize::from(*table.get(at + 2)?), 2 => usize::from(u16_at(table, at + 2).ok()?), _ => return None };
        if let Some(offset) = name.checked_sub(first).map(usize::from).filter(|offset| *offset <= more) { return Some(glyph + offset); }
        at += 2 + usize::from(format);
        glyph += more + 1;
    }
    None
}

impl Select {
    fn parse(table: &[u8], at: usize, glyphs: usize, parts: usize, two: bool) -> Result<Self> {
        let invalid = "Invalid CFF font dictionary selection.";
        let format = bytes(table, at, 1)?[0];
        let wide = match format {
            0 => {
                if bytes(table, at + 1, glyphs)?.iter().any(|part| usize::from(*part) >= parts) { return Err(invalid.into()); }
                return Ok(Self::Glyphs(at + 1));
            }
            3 => false,
            4 if two => true,
            _ => return Err(invalid.into()),
        };
        let count = if wide { u32_at(table, at + 1)? as usize } else { usize::from(u16_at(table, at + 1)?) };
        let (at, size) = if wide { (at + 5, 6) } else { (at + 3, 3) };
        bytes(table, at, count.checked_mul(size).ok_or("Font offset overflow.")?)?;
        for index in 0..count {
            let (first, part) = Self::record(table, at, index, wide)?;
            // After the last range comes the number of glyphs.
            let next = if wide { u32_at(table, at + size * (index + 1))? as usize } else { usize::from(u16_at(table, at + size * (index + 1))?) };
            if part >= parts || next <= first || index == 0 && first != 0 || index + 1 == count && next != glyphs { return Err(invalid.into()); }
        }
        if count == 0 { return Err(invalid.into()); }
        Ok(Self::Ranges { at, count, wide })
    }
    fn record(table: &[u8], at: usize, index: usize, wide: bool) -> Result<(usize, usize)> {
        Ok(if wide {
            (u32_at(table, at + 6 * index)? as usize, usize::from(u16_at(table, at + 6 * index + 4)?))
        } else {
            (usize::from(u16_at(table, at + 3 * index)?), usize::from(bytes(table, at + 3 * index + 2, 1)?[0]))
        })
    }
    fn part(&self, table: &[u8], glyph: usize) -> Result<usize> {
        match *self {
            Self::First => Ok(0),
            Self::Glyphs(at) => Ok(usize::from(bytes(table, at + glyph, 1)?[0])),
            Self::Ranges { at, count, wide } => {
                let (mut low, mut high) = (0, count);
                while high - low > 1 {
                    let middle = low + (high - low) / 2;
                    if Self::record(table, at, middle, wide)?.0 <= glyph { low = middle; } else { high = middle; }
                }
                Self::record(table, at, low, wide).map(|record| record.1)
            }
        }
    }
}

/// The state of one charstring.
struct Pen<'a> {
    face: &'a Face,
    table: &'a [u8],
    local: Index,
    stack: Vec<f64>,
    stems: usize,
    at: [f64; 2],
    open: bool,
    store: [f64; 32],
    out: &'a mut Outline,
    steps: &'a mut usize,
    /// Whether this glyph is a part of another one.
    inside: bool,
    weights: &'a [f64],
    variation: usize,
    /// The weights of the regions that this glyph uses, once they are needed.
    blend: Option<Vec<f64>>,
    fit: Option<(&'a Values, f64)>,
    hints: Option<Hints>,
    /// The last point of the contour, where the hints of its time have put it.
    last: [f64; 2],
}

/// Some values, and then for each of them a delta for every region, with their
/// number at the end. Returns how many deltas there were.
fn blend(stack: &mut Vec<f64>, weights: &[f64]) -> Result<usize> {
    let count = stack.pop().filter(|count| *count >= 0.0 && count.fract() == 0.0 && *count <= MAX_STACK as f64).ok_or(ARGUMENTS)? as usize;
    let first = stack.len().checked_sub(count * (weights.len() + 1)).ok_or(ARGUMENTS)?;
    for at in 0..count {
        let deltas = &stack[first + count + at * weights.len()..][..weights.len()];
        let change: f64 = deltas.iter().zip(weights).map(|(delta, weight)| delta * weight).sum();
        stack[first + at] += change;
    }
    stack.truncate(first + count);
    Ok(count * weights.len())
}

const ARGUMENTS: &str = "Wrong number of arguments in a CFF charstring.";

impl Pen<'_> {
    /// Returns whether the glyph has ended.
    fn run(&mut self, code: &[u8], depth: usize) -> Result<bool> {
        let mut at = 0;
        while let Some(&first) = code.get(at) {
            at += 1;
            *self.steps = self.steps.checked_sub(1).ok_or("A CFF charstring exceeds its limit.")?;
            if let Some((value, size)) = integer(first, &code[at..])? {
                self.push(value)?;
                at += size;
                continue;
            }
            match first {
                255 => {
                    self.push(f64::from(u32_at(code, at)? as i32) / 65536.0)?;
                    at += 4;
                }
                10 | 29 => {
                    let list = if first == 10 { self.local } else { self.face.subroutines };
                    let bias = match list.count { 0..=1239 => 107.0, 1240..=33_899 => 1131.0, _ => 32_768.0 };
                    let number = self.pop()? + bias;
                    if depth >= MAX_CALLS { return Err("CFF subroutines are nested too deeply.".into()); }
                    if number < 0.0 || number.fract() != 0.0 { return Err("Invalid CFF subroutine number.".into()); }
                    if self.run(list.get(self.table, number as usize)?, depth + 1)? { return Ok(true); }
                }
                1 | 18 => {
                    if let Some(hints) = &mut self.hints { hints.stems(&self.stack[self.stack.len() % 2..]); }
                    self.stems();
                }
                3 | 23 => self.stems(),
                19 | 20 => {
                    // Numbers before a mask are vertical stems.
                    self.stems();
                    let mask = code.get(at..at + self.stems.div_ceil(8)).ok_or("Truncated CFF charstring.")?;
                    at += mask.len();
                    if let Some(hints) = &mut self.hints {
                        *self.steps = self.steps.checked_sub(self.stems).ok_or("A CFF charstring exceeds its limit.")?;
                        hints.mask(mask, first == 20);
                    }
                }
                12 => {
                    let second = bytes(code, at, 1)?[0];
                    at += 1;
                    self.escaped(second)?;
                }
                11 if !self.face.two => return Ok(false),
                14 if !self.face.two => {
                    self.close();
                    if let [.., x, y, base, accent] = self.stack[..] { self.accent([x, y], base, accent)?; }
                    return Ok(true);
                }
                15 if self.face.two => {
                    let part = self.pop()?;
                    if part < 0.0 || part.fract() != 0.0 { return Err(ARGUMENTS.into()); }
                    (self.variation, self.blend) = (part as usize, None);
                }
                16 if self.face.two => self.blend()?,
                _ => self.path(first)?,
            }
        }
        Ok(false)
    }

    fn blend(&mut self) -> Result<()> {
        if self.blend.is_none() {
            let store = self.face.store(self.table).ok_or("Missing CFF variation store.")?;
            self.blend = Some(variations::part_weights(store, self.weights, self.variation)?);
        }
        let used = blend(&mut self.stack, self.blend.as_deref().unwrap_or_default())?;
        *self.steps = self.steps.checked_sub(used).ok_or("A CFF charstring exceeds its limit.")?;
        Ok(())
    }

    fn push(&mut self, value: f64) -> Result<()> {
        if self.stack.len() >= MAX_STACK || !value.is_finite() { return Err("Invalid number in a CFF charstring.".into()); }
        self.stack.push(value);
        Ok(())
    }
    fn pop(&mut self) -> Result<f64> { self.stack.pop().ok_or_else(|| ARGUMENTS.into()) }
    /// Each stem has two numbers. The first operator can have a width too.
    fn stems(&mut self) {
        self.stems += self.stack.len() / 2;
        self.stack.clear();
    }

    /// The operators that draw. All of them take the whole stack. A width can
    /// come before the numbers of the first one.
    fn path(&mut self, operator: u8) -> Result<()> {
        let stack = std::mem::take(&mut self.stack);
        let count = stack.len();
        let check = |valid: bool| if valid { Ok(()) } else { Err(String::from(ARGUMENTS)) };
        match operator {
            21 => { let [.., x, y] = stack[..] else { return Err(ARGUMENTS.into()) }; self.go([x, y])?; }
            22 => { let [.., x] = stack[..] else { return Err(ARGUMENTS.into()) }; self.go([x, 0.0])?; }
            4 => { let [.., y] = stack[..] else { return Err(ARGUMENTS.into()) }; self.go([0.0, y])?; }
            5 => { check(count > 0 && count % 2 == 0)?; self.lines(&stack)?; }
            6 | 7 => {
                check(count > 0)?;
                for (index, &step) in stack.iter().enumerate() { self.line(if (index % 2 == 0) == (operator == 6) { [step, 0.0] } else { [0.0, step] })?; }
            }
            8 => { check(count > 0 && count % 6 == 0)?; self.curves(&stack)?; }
            24 => {
                check(count >= 8 && count % 6 == 2)?;
                self.curves(&stack[..count - 2])?;
                self.lines(&stack[count - 2..])?;
            }
            25 => {
                check(count >= 8 && count % 2 == 0)?;
                self.lines(&stack[..count - 6])?;
                self.curves(&stack[count - 6..])?;
            }
            26 | 27 => {
                check(count >= 4 && count % 4 < 2)?;
                let (extra, rest) = stack.split_at(count % 4);
                let mut side = extra.first().copied().unwrap_or(0.0);
                for part in rest.as_chunks::<4>().0 {
                    let &[a, b, c, d] = part;
                    if operator == 26 { self.curve([side, a, b, c, 0.0, d])?; } else { self.curve([a, side, b, c, d, 0.0])?; }
                    side = 0.0;
                }
            }
            30 | 31 => {
                check(count >= 4 && count % 4 < 2)?;
                let parts = count / 4;
                for index in 0..parts {
                    let [a, b, c, d] = stack[4 * index..4 * index + 4] else { unreachable!() };
                    let last = if index + 1 == parts && count % 4 == 1 { stack[count - 1] } else { 0.0 };
                    if (index % 2 == 0) == (operator == 31) { self.curve([a, 0.0, b, c, last, d])?; } else { self.curve([0.0, a, b, c, d, last])?; }
                }
            }
            // An unknown operator of CFF2 does nothing.
            _ => check(self.face.two)?,
        }
        Ok(())
    }

    fn escaped(&mut self, operator: u8) -> Result<()> {
        if (34..=37).contains(&operator) {
            let stack = std::mem::take(&mut self.stack);
            match (operator, &stack[..]) {
                (34, &[a, b, c, d, e, f, g]) => {
                    self.curve([a, 0.0, b, c, d, 0.0])?;
                    self.curve([e, 0.0, f, -c, g, 0.0])?;
                }
                (35, [curves @ .., _]) if curves.len() == 12 => self.curves(curves)?,
                (36, &[a, b, c, d, e, f, g, h, i]) => {
                    self.curve([a, b, c, d, e, 0.0])?;
                    self.curve([f, 0.0, g, h, i, -(b + d + h)])?;
                }
                (37, &[a, b, c, d, e, f, g, h, i, j, last]) => {
                    let (x, y) = (a + c + e + g + i, b + d + f + h + j);
                    self.curve([a, b, c, d, e, f])?;
                    if x.abs() > y.abs() { self.curve([g, h, i, j, last, -y])?; } else { self.curve([g, h, i, j, -x, last])?; }
                }
                _ => return Err(ARGUMENTS.into()),
            }
            return Ok(());
        }
        if self.face.two || operator == 0 {
            // The rest does not exist in CFF2, and the first one does nothing.
            self.stack.clear();
            return Ok(());
        }
        let truth = |value: bool| f64::from(u8::from(value));
        let place = |value: f64| Some(value as usize).filter(|at| value >= 0.0 && *at < 32).ok_or("Invalid place in a CFF charstring.");
        match operator {
            // One value for one value.
            5 | 9 | 14 | 21 | 26 => {
                let value = self.pop()?;
                self.push(match operator { 5 => truth(value == 0.0), 9 => value.abs(), 14 => -value, 21 => self.store[place(value)?], _ => value.sqrt() })
            }
            // One value for two values.
            3 | 4 | 10 | 11 | 12 | 15 | 24 => {
                let (b, a) = (self.pop()?, self.pop()?);
                self.push(match operator {
                    3 => truth(a != 0.0 && b != 0.0),
                    4 => truth(a != 0.0 || b != 0.0),
                    10 => a + b,
                    11 => a - b,
                    12 => a / b,
                    15 => truth(a == b),
                    _ => a * b,
                })
            }
            18 => self.pop().map(|_| ()),
            20 => {
                let (at, value) = (self.pop()?, self.pop()?);
                self.store[place(at)?] = value;
                Ok(())
            }
            22 => {
                let (d, c, b, a) = (self.pop()?, self.pop()?, self.pop()?, self.pop()?);
                self.push(if c <= d { a } else { b })
            }
            // A picture of a glyph must not change from one drawing to the next.
            23 => self.push(0.5),
            27 => {
                let value = self.pop()?;
                self.push(value)?;
                self.push(value)
            }
            28 => {
                let (b, a) = (self.pop()?, self.pop()?);
                self.push(b)?;
                self.push(a)
            }
            29 => {
                let back = self.pop()?.max(0.0) as usize;
                let value = self.stack.len().checked_sub(back.saturating_add(1)).map(|at| self.stack[at]).ok_or(ARGUMENTS)?;
                self.push(value)
            }
            30 => {
                let (by, count) = (self.pop()?, self.pop()?);
                let start = Some(count as usize).filter(|_| count >= 0.0).and_then(|count| self.stack.len().checked_sub(count)).ok_or(ARGUMENTS)?;
                let part = &mut self.stack[start..];
                if !part.is_empty() { part.rotate_right((by as i64).rem_euclid(part.len() as i64) as usize); }
                Ok(())
            }
            _ => Err("Unknown CFF operator.".into()),
        }
    }

    /// Two glyphs of the standard encoding, the second one moved.
    fn accent(&mut self, by: [f64; 2], base: f64, accent: f64) -> Result<()> {
        if self.inside { return Err("CFF accents are nested.".into()); }
        let fit = self.fit;
        for (code, from) in [(base, [0.0; 2]), (accent, by)] {
            let glyph = self.face.standard(self.table, code)?;
            self.face.draw(self.table, glyph, from, self.out, self.steps, fit, self.weights, true)?;
        }
        Ok(())
    }

    fn close(&mut self) {
        if std::mem::take(&mut self.open) { self.out.ends.push(self.out.points.len() - 1); }
    }
    fn step(&mut self, by: [f64; 2]) -> Result<()> {
        self.at = [self.at[0] + by[0], self.at[1] + by[1]];
        if self.at.iter().any(|value| value.abs() > MAX_COORDINATE) { return Err("Glyph coordinate exceeds its limit.".into()); }
        Ok(())
    }
    /// Where the hints move a point.
    fn placed(&mut self, [x, y]: [f64; 2]) -> Result<[f64; 2]> {
        let Some(hints) = &mut self.hints else { return Ok([x, y]) };
        *self.steps = self.steps.checked_sub(hints.cost()).ok_or("A CFF charstring exceeds its limit.")?;
        Ok([x, hints.height(y)])
    }
    fn point(&mut self, [x, y]: [f64; 2], on: bool) -> Result<()> {
        if self.out.points.len() >= MAX_POINTS { return Err("Glyph points exceed their limit.".into()); }
        self.out.points.push(Point { x: x as f32, y: y as f32, on });
        self.last = [x, y];
        Ok(())
    }
    fn go(&mut self, by: [f64; 2]) -> Result<()> {
        self.close();
        self.step(by)
    }
    /// The first line or curve after a move starts a contour.
    fn start(&mut self) -> Result<()> {
        if self.open { return Ok(()); }
        if self.out.ends.len() >= MAX_CONTOURS { return Err("Glyph contours exceed their limit.".into()); }
        self.open = true;
        let at = self.placed(self.at)?;
        self.point(at, true)
    }
    fn line(&mut self, by: [f64; 2]) -> Result<()> {
        self.start()?;
        self.step(by)?;
        let at = self.placed(self.at)?;
        self.point(at, true)
    }
    fn lines(&mut self, steps: &[f64]) -> Result<()> { steps.as_chunks::<2>().0.iter().try_for_each(|step| self.line(*step)) }
    fn curves(&mut self, steps: &[f64]) -> Result<()> { steps.as_chunks::<6>().0.iter().try_for_each(|step| self.curve(*step)) }

    /// A cubic curve as quadratic ones. The distance between the two falls
    /// with the third power of the number of parts.
    fn curve(&mut self, [a, b, c, d, e, f]: [f64; 6]) -> Result<()> {
        self.start()?;
        let from = self.at;
        let mut corners = [from; 4];
        for (corner, by) in [[a, b], [c, d], [e, f]].into_iter().enumerate() {
            self.step(by)?;
            corners[corner + 1] = self.at;
        }
        // Other hints can have come since the last point, which stays.
        corners[0] = self.last;
        for corner in &mut corners[1..] { *corner = self.placed(*corner)?; }
        // The curve is ((s t + r) t + q) t + p.
        let part = |axis: usize| {
            let [p, one, two, end] = corners.map(|corner| corner[axis]);
            [p, 3.0 * (one - p), 3.0 * (p - 2.0 * one + two), end - 3.0 * two + 3.0 * one - p]
        };
        let axes = [part(0), part(1)];
        let distance = axes[0][3].hypot(axes[1][3]) * 3f64.sqrt() / 36.0;
        let parts = (distance / self.face.tolerance).cbrt().ceil().max(1.0);
        let step = 1.0 / parts;
        for index in 1..=parts as usize {
            let start = (index - 1) as f64 * step;
            // The control point lies between those of the part of the cubic.
            let control = axes.map(|[p, q, r, s]| {
                let value = |t: f64| ((s * t + r) * t + q) * t + p;
                let slope = |t: f64| (3.0 * s * t + 2.0 * r) * t + q;
                let end = start + step;
                (value(start) + value(end)) / 2.0 + (slope(start) - slope(end)) * step / 4.0
            });
            self.point(control, false)?;
            let end = if index == parts as usize { corners[3] } else { axes.map(|[p, q, r, s]| { let t = index as f64 * step; ((s * t + r) * t + q) * t + p }) };
            self.point(end, true)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "font_cff_tests.rs"]
pub(super) mod tests;
