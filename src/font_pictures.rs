//! Glyphs that a font has as pictures: `CBDT` with `CBLC`, `sbix`, and `EBDT`
//! with `EBLC` and `EBSC`.
//! https://learn.microsoft.com/en-us/typography/opentype/spec/eblc
//! https://learn.microsoft.com/en-us/typography/opentype/spec/sbix
use super::color::ColorBitmap;
use super::color_paint::resized;
use super::*;

/// What one glyph may cost: records that are read, and pixels of parts.
const MAX_WORK: usize = 1 << 28;
/// Sizes of one table that count.
const MAX_SIZES: usize = 4096;
/// The cost of a compressed picture next to that of its bytes.
const DECODING: usize = 1 << 23;
/// The density of a display whose pixels are those of the page.
const PIXELS_PER_INCH: u16 = 96;
/// Composites above a part. They are walked on the native stack.
const MAX_NESTING: usize = 32;

/// The tables of a font that have pictures, as far as their heads are in order.
#[derive(Debug, Default)]
pub(super) struct Pictures {
    /// Places and data.
    color: Option<[Table; 2]>,
    gray: Option<[Table; 2]>,
    /// Sizes that are made from others in `gray`.
    scales: Option<Table>,
    own: Option<Table>,
}

/// A picture as the font has it, with its place in pixels of its size.
#[derive(Debug)]
struct Picture {
    left: i32,
    /// From the baseline up to the upper edge.
    top: i32,
    width: usize,
    height: usize,
    /// Alpha, red, green and blue, where the alpha is not part of the others.
    pixels: Vec<u32>,
}

/// One size of a locator table.
#[derive(Clone, Copy)]
struct Strike { list: usize, count: usize, glyphs: [u16; 2], size: [u8; 2], depth: u8, flags: u8 }

struct Metrics { height: usize, width: usize, left: i32, top: i32 }

/// The best sizes for a wanted one first: those that are large enough, then the
/// nearest, then the larger one. Others keep the order of the file.
fn sorted<T>(mut sizes: Vec<([f64; 2], u16, T)>, wanted: f64) -> Vec<([f64; 2], u16, T)> {
    sizes.retain(|(size, ..)| size.iter().all(|side| *side > 0.0));
    let distance = |size: [f64; 2]| size.iter().map(|side| (side / wanted).max(wanted / side)).fold(1.0, f64::max);
    let small = |size: [f64; 2]| size.iter().any(|side| *side < wanted);
    sizes.sort_by(|(a, dense, _), (b, other, _)| {
        small(*a).cmp(&small(*b)).then(distance(*a).total_cmp(&distance(*b))).then((b[0] * b[1]).total_cmp(&(a[0] * a[1])))
            .then(dense.abs_diff(PIXELS_PER_INCH).cmp(&other.abs_diff(PIXELS_PER_INCH)))
    });
    sizes
}

/// Sizes are kept in steps of 1/64 pixel.
fn exact(size: [f64; 2], wanted: f64) -> bool { size.iter().all(|side| (side - wanted).abs() < 1.0 / 128.0) }

impl Pictures {
    pub fn have_colors(&self) -> bool { self.color.is_some() || self.own.is_some() }

    pub fn read(source: &[u8], tables: &BTreeMap<[u8; 4], Table>) -> Option<Self> {
        let table = |tag: &[u8; 4], major: u16, head: usize| {
            let table = *tables.get(tag)?;
            let data = bytes(source, table.start, table.len).ok()?;
            (data.len() >= head && u16_at(data, 0).ok()? == major).then_some(table)
        };
        let pair = |places, data, major| Some([table(places, major, 8)?, table(data, major, 4)?]);
        let gray = pair(b"EBLC", b"EBDT", 2);
        let all = Self { color: pair(b"CBLC", b"CBDT", 3), gray, scales: gray.and_then(|_| table(b"EBSC", 2, 8)), own: table(b"sbix", 1, 8) };
        (all.color.is_some() || all.gray.is_some() || all.own.is_some()).then_some(all)
    }
}

/// The sizes of a locator table in their order.
fn strikes(places: &[u8]) -> impl Iterator<Item = Strike> + '_ {
    let count = (u32_at(places, 4).unwrap_or(0) as usize).min(MAX_SIZES);
    places.get(8..).unwrap_or_default().chunks_exact(48).take(count).map(|record| {
        let long = |at| u32_at(record, at).unwrap_or(0) as usize;
        let word = |at| u16_at(record, at).unwrap_or(0);
        Strike { list: long(0), count: long(8), glyphs: [word(40), word(42)], size: [record[44], record[45]], depth: record[46], flags: record[47] }
    })
}

/// The first four bytes of metrics, which are for horizontal lines.
fn metrics(data: &[u8]) -> Option<Metrics> {
    let data = data.get(..4)?;
    Some(Metrics { height: data[0].into(), width: data[1].into(), left: i32::from(data[2] as i8), top: i32::from(data[3] as i8) })
}

/// The format of the data of a glyph, the data, and metrics that all glyphs of
/// a range share.
fn place<'a>([places, data]: [&'a [u8]; 2], strike: &Strike, glyph: u16, walk: &mut Walk) -> Option<(u16, &'a [u8], Option<Metrics>)> {
    if !(strike.glyphs[0]..=strike.glyphs[1]).contains(&glyph) { return None; }
    let list = places.get(strike.list..)?;
    // Overlapping ranges are possible, and so are ranges that never end.
    walk.pay(8 * strike.count.min(list.len() / 8))?;
    list.chunks_exact(8).take(strike.count).find_map(|record| {
        let (first, last) = (u16_at(record, 0).ok()?, u16_at(record, 2).ok()?);
        if !(first..=last).contains(&glyph) { return None; }
        let table = list.get(u32_at(record, 4).ok()? as usize..)?;
        walk.pay(table.len().min(1 << 18))?;
        let index = usize::from(glyph - first);
        let long = |at| u32_at(table, at).ok().map(|value| value as usize);
        let word = |at| u16_at(table, at).ok().map(usize::from);
        let (range, metrics) = match u16_at(table, 0).ok()? {
            1 => (long(8 + 4 * index)?..long(12 + 4 * index)?, None),
            3 => (word(8 + 2 * index)?..word(10 + 2 * index)?, None),
            2 => (long(8)?.checked_mul(index)?..long(8)?.checked_mul(index + 1)?, Some(metrics(bytes(table, 12, 8).ok()?)?)),
            4 => {
                let pairs = bytes(table, 12, long(8)?.checked_add(1)?.checked_mul(4)?).ok()?;
                let at = 4 * pairs.chunks_exact(4).take(pairs.len() / 4 - 1).position(|pair| u16_at(pair, 0) == Ok(glyph))?;
                (u16_at(pairs, at + 2).ok()?.into()..u16_at(pairs, at + 6).ok()?.into(), None)
            }
            5 => {
                let glyphs = bytes(table, 24, long(20)?.checked_mul(2)?).ok()?;
                let index = glyphs.chunks_exact(2).position(|pair| u16_at(pair, 0) == Ok(glyph))?;
                (long(8)?.checked_mul(index)?..long(8)?.checked_mul(index + 1)?, Some(metrics(bytes(table, 12, 8).ok()?)?))
            }
            _ => return None,
        };
        let data = data.get(long(4)?..)?.get(range)?;
        (!data.is_empty()).then_some((u16_at(table, 2).ok()?, data, metrics))
    })
}

/// What composites may still cost, and the glyphs that are above a part.
struct Walk { work: usize, path: Vec<u16> }

impl Walk {
    fn new() -> Self { Self { work: MAX_WORK, path: Vec::new() } }

    fn pay(&mut self, amount: usize) -> Option<()> {
        self.work = self.work.checked_sub(amount)?;
        Some(())
    }

    fn decode(&mut self, data: &[u8]) -> Option<crate::image::Bitmap> {
        self.pay(DECODING.saturating_add(data.len().saturating_mul(16)))?;
        crate::image::decode_checked(data, &|| Ok(())).ok()
    }
}

/// The picture of a glyph in one size of a locator table.
fn read(tables: [&[u8]; 2], strike: &Strike, glyph: u16, text: u32, color: bool, walk: &mut Walk) -> Option<Picture> {
    let (format, data, shared) = place(tables, strike, glyph, walk)?;
    let (own, data) = match format {
        // Small metrics are for one direction, and these pictures are for
        // horizontal lines.
        1 | 2 | 8 | 17 => {
            if strike.flags & 3 == 2 { return None; }
            let (small, rest) = data.split_at_checked(5)?;
            (metrics(small)?, rest)
        }
        6 | 7 | 9 | 18 => {
            let (large, rest) = data.split_at_checked(8)?;
            (metrics(large)?, rest)
        }
        5 | 19 => (shared?, data),
        _ => return None,
    };
    let Metrics { height, width, left, top } = own;
    let pixels = match format {
        17..=19 if color => {
            let data = bytes(data, 4, u32_at(data, 0).ok()? as usize).ok()?;
            let picture = plain_png(data).then(|| walk.decode(data))??;
            if (picture.width, picture.height) != (width, height) { return None; }
            picture.pixels
        }
        8 | 9 => parts(tables, strike, glyph, text, color, walk, [width, height], if format == 8 { data.get(1..)? } else { data })?,
        1 | 2 | 5 | 6 | 7 => samples(data, [width, height], strike.depth, matches!(format, 1 | 6), text, color)?,
        _ => return None,
    };
    Some(Picture { left, top, width, height, pixels })
}

/// Pixels with some bits each. A new row begins with a byte or goes on in the
/// one of the row before.
fn samples(data: &[u8], [width, height]: [usize; 2], depth: u8, aligned: bool, text: u32, color: bool) -> Option<Vec<u32>> {
    let depth = usize::from(depth);
    if !matches!(depth, 1 | 2 | 4 | 8) && !(depth == 32 && color) { return None; }
    let row = if aligned { (width * depth).div_ceil(8) * 8 } else { width * depth };
    let data = data.get(..(row * height).div_ceil(8))?;
    Some((0..height).flat_map(|y| (0..width).map(move |x| y * row + x * depth)).map(|bit| {
        let at = bit / 8;
        if depth == 32 {
            // Blue, green, red and alpha, where the alpha is part of the others.
            let alpha = u32::from(data[at + 3]);
            let channel = |at: usize| if alpha == 0 { 0 } else { ((u32::from(data[at]) * 255 + alpha / 2) / alpha).min(255) };
            return alpha << 24 | channel(at + 2) << 16 | channel(at + 1) << 8 | channel(at);
        }
        let highest = (1u32 << depth) - 1;
        let value = u32::from(data[at]) >> (8 - depth - bit % 8) & highest;
        (value * 255 / highest) << 24 | text & 0xffffff
    }).collect())
}

/// The parts of a composite, each with the place of its upper left corner.
#[allow(clippy::too_many_arguments)]
fn parts(tables: [&[u8]; 2], strike: &Strike, glyph: u16, text: u32, color: bool, walk: &mut Walk, [width, height]: [usize; 2], data: &[u8]) -> Option<Vec<u32>> {
    if walk.path.contains(&glyph) || walk.path.len() >= MAX_NESTING { return None; }
    let list = bytes(data, 2, 4 * usize::from(u16_at(data, 0).ok()?)).ok()?;
    let mut pixels = vec![0; width * height];
    walk.path.push(glyph);
    for part in list.chunks_exact(4) {
        let picture = read(tables, strike, u16_at(part, 0).ok()?, text, color, walk)?;
        walk.pay(1 + picture.pixels.len())?;
        let (left, top) = (isize::from(part[2] as i8), isize::from(part[3] as i8));
        for (row, line) in picture.pixels.chunks_exact(picture.width.max(1)).enumerate() {
            let Some(y) = top.checked_add_unsigned(row).and_then(|y| usize::try_from(y).ok()).filter(|y| *y < height) else { continue };
            for (column, pixel) in line.iter().enumerate() {
                let Some(x) = left.checked_add_unsigned(column).and_then(|x| usize::try_from(x).ok()).filter(|x| *x < width) else { continue };
                pixels[y * width + x] = crate::image::source_over(*pixel, pixels[y * width + x]);
            }
        }
    }
    walk.path.pop();
    Some(pixels)
}

/// A PNG without the bytes after its last chunk, which only fill up the data of
/// a glyph. Other pictures stay as they are.
fn ended(data: &[u8]) -> &[u8] {
    let mut at = 8;
    while let (Ok(length), Some(name)) = (u32_at(data, at), data.get(at + 4..at + 8)) {
        let Some(end) = (length as usize).checked_add(at + 12).filter(|end| data.starts_with(b"\x89PNG") && *end <= data.len()) else { break };
        if name == b"IEND" { return &data[..end]; }
        at = end;
    }
    data
}

/// Whether a PNG has only the chunks that a font may use.
/// https://learn.microsoft.com/en-us/typography/opentype/spec/cbdt#compressed-color-bitmaps
fn plain_png(data: &[u8]) -> bool {
    let Some(mut rest) = data.strip_prefix(b"\x89PNG\r\n\x1a\n") else { return false };
    while !rest.is_empty() {
        let Ok(length) = u32_at(rest, 0) else { return false };
        let Some(name) = rest.get(4..8) else { return false };
        if ![b"IHDR", b"PLTE", b"tRNS", b"sRGB", b"IDAT", b"IEND"].iter().any(|known| name == *known) { return false; }
        let Some(next) = (length as usize).checked_add(12).and_then(|end| rest.get(end..)) else { return false };
        rest = next;
    }
    true
}

/// A picture of `sbix` with its corner, which counts from the lower left one
/// of the outline.
fn own(table: &[u8], strike: usize, glyph: u16, glyphs: usize, walk: &mut Walk) -> Option<Picture> {
    let strike = table.get(strike..)?;
    let entry = |glyph: u16| {
        if usize::from(glyph) >= glyphs { return None; }
        let at = 4 + 4 * usize::from(glyph);
        strike.get(u32_at(strike, at).ok()? as usize..u32_at(strike, at + 4).ok()? as usize).filter(|data| data.len() > 8)
    };
    let mut data = entry(glyph)?;
    let mut path = vec![glyph];
    while &data[4..8] == b"dupe" {
        let other = u16_at(data, 8).ok()?;
        if path.contains(&other) || path.len() >= MAX_NESTING { return None; }
        path.push(other);
        data = entry(other)?;
    }
    let picture = &data[8..];
    // The name has to be the one of the data, so that no other kind of picture
    // comes in.
    let named = match &data[4..8] {
        b"png " => picture.starts_with(b"\x89PNG\r\n\x1a\n"),
        b"jpg " => picture.starts_with(b"\xff\xd8"),
        b"tiff" => matches!(picture.get(..4), Some(b"II*\0" | b"MM\0*")),
        _ => false,
    };
    let image = named.then(|| walk.decode(ended(picture)))??;
    let (left, bottom) = (i16_at(data, 0).ok()?, i16_at(data, 2).ok()?);
    let top = i32::from(bottom) + image.height as i32;
    Some(Picture { left: left.into(), top, width: image.width, height: image.height, pixels: image.pixels })
}

/// Where a size of `sbix` is, with its pixels for the font size and per inch.
fn own_strikes(table: &[u8]) -> Vec<([f64; 2], u16, usize)> {
    let count = (u32_at(table, 4).unwrap_or(0) as usize).min(MAX_SIZES);
    table[8..].chunks_exact(4).take(count).filter_map(|entry| {
        let at = u32_at(entry, 0).ok()? as usize;
        let head = table.get(at..)?;
        Some(([f64::from(u16_at(head, 0).ok()?); 2], u16_at(head, 2).ok()?, at))
    }).collect()
}

impl Picture {
    /// The picture for another size, with whole pixels at its edges.
    fn scaled(self, [x, y]: [f64; 2], [left, bottom]: [f64; 2], foreground: bool) -> Option<ColorBitmap> {
        let place = |value: f64| value.round() as i32;
        let side = |count: usize, scale: f64| if count == 0 { 0 } else { ((count as f64 * scale).round() as usize).max(1) };
        let (width, height) = (side(self.width, x), side(self.height, y));
        // Far more than any glyph of the largest size needs.
        if width.checked_mul(height).is_none_or(|count| count > 1 << 24) { return None; }
        let pixels = if (width, height) == (self.width, self.height) { self.pixels } else { resized(&self.pixels, [self.width, self.height], [width, height]) };
        Some(ColorBitmap { left: place(f64::from(self.left) * x + left), top: -place(f64::from(self.top) * y + bottom), width, height, pixels, foreground })
    }
}

impl Font {
    /// Pixels of the font size. A page rule can make glyphs larger or smaller.
    fn pixels_per_em(&self, size: f32) -> Option<f64> {
        Some(f64::from(size) * f64::from(self.file_units) / self.units).filter(|size| (0.25..=4096.0).contains(size))
    }

    fn pair(&self, tables: &[Table; 2]) -> [&[u8]; 2] { [self.table(&tables[0]), self.table(&tables[1])] }

    /// A glyph that the font has as shades for exactly this size, or for a size
    /// that it wants to be made from another one.
    pub(super) fn shaded_picture(&self, glyph: u16, size: f32, scaled: bool) -> Option<GlyphBitmap> {
        let pictures = self.pictures.as_ref()?;
        let (tables, em) = (self.pair(pictures.gray.as_ref()?), self.pixels_per_em(size)?);
        let mut walk = Walk::new();
        // Black and white next to sizes with shades would look like another font.
        let smooth = self.wish(em).gray && self.outline_bounds(glyph).is_some();
        let mut find = |wanted: [u8; 2]| strikes(tables[0]).filter(|strike| strike.size == wanted && !(smooth && strike.depth == 1)).find_map(|strike| read(tables, &strike, glyph, 0, false, &mut walk));
        let (picture, scale) = if scaled {
            self.table(pictures.scales.as_ref()?)[8..].chunks_exact(28).take(u32_at(self.table(pictures.scales.as_ref()?), 4).ok()? as usize).find_map(|record| {
                let [target, other] = [[record[24], record[25]], [record[26], record[27]]];
                if !exact(target.map(f64::from), em) || other.contains(&0) { return None; }
                Some((find(other)?, std::array::from_fn(|at| f64::from(target[at]) / f64::from(other[at]))))
            })?
        } else {
            let side = Some(em.round()).filter(|side| exact([*side; 2], em) && *side < 256.0)? as u8;
            (find([side; 2])?, [1.0; 2])
        };
        let picture = picture.scaled(scale, [0.0; 2], false)?;
        let coverage = picture.pixels.iter().map(|pixel| (pixel >> 24) as u8).collect();
        Some(GlyphBitmap { left: picture.left, top: picture.top, width: picture.width, height: picture.height, coverage, advance: self.advance(glyph, size), ink: self.sides(glyph, size).map(|sides| [sides; 2]) })
    }

    /// A glyph that the font has as a picture with colors, at exactly this size
    /// or made from another one.
    pub(super) fn colored_picture(&self, glyph: u16, size: f32, text: u32, scaled: bool) -> Option<ColorBitmap> {
        let (pictures, em) = (self.pictures.as_ref()?, self.pixels_per_em(size)?);
        let mut walk = Walk::new();
        if let Some(tables) = &pictures.color {
            let tables = self.pair(tables);
            let sizes = strikes(tables[0]).map(|strike| (strike.size.map(f64::from), 0, strike)).filter(|strike| exact(strike.0, em) != scaled).collect();
            for (own, _, strike) in sorted(sizes, em) {
                if let Some(picture) = read(tables, &strike, glyph, text, true, &mut walk) {
                    return picture.scaled(if scaled { own.map(|side| em / side) } else { [1.0; 2] }, [0.0; 2], strike.depth <= 8);
                }
            }
        }
        let table = self.table(pictures.own.as_ref()?);
        let sizes = own_strikes(table).into_iter().filter(|strike| exact(strike.0, em) != scaled).collect();
        for (side, _, strike) in sorted(sizes, em) {
            let Some(picture) = own(table, strike, glyph, self.advances.len(), &mut walk) else { continue };
            // The corner of an outline is where the picture begins.
            let corner = match &*self.outlines {
                Outlines::TrueType(..) => self.outline(glyph, &mut Vec::new(), &mut Budget::default()).ok().and_then(|outline| outline.edges()),
                Outlines::Cff(..) => None,
            };
            let corner = corner.map_or([0.0; 2], |edges| [edges[0], edges[1]].map(|edge| f64::from(edge) * f64::from(size) / self.units));
            let picture = picture.scaled(if scaled { side.map(|side| em / side) } else { [1.0; 2] }, corner, false)?;
            // The second flag asks for the outline on top.
            let outline = (u16_at(table, 2).ok()? & 2 != 0).then(|| self.drawn(glyph, size).ok()).flatten().filter(|outline| !outline.coverage.is_empty());
            return Some(match outline { Some(outline) => below(picture, &outline, text), None => picture });
        }
        None
    }
}

/// A picture with an outline in the color of the text on it.
fn below(picture: ColorBitmap, outline: &GlyphBitmap, text: u32) -> ColorBitmap {
    let end = |start: i32, count: usize| start + count as i32;
    let (left, top) = (picture.left.min(outline.left), picture.top.min(outline.top));
    let width = (end(picture.left, picture.width).max(end(outline.left, outline.width)) - left) as usize;
    let height = (end(picture.top, picture.height).max(end(outline.top, outline.height)) - top) as usize;
    let mut pixels = vec![0; width * height];
    let mut lay = |start: [i32; 2], count: usize, colors: &mut dyn Iterator<Item = u32>| {
        let [x, y] = [(start[0] - left) as usize, (start[1] - top) as usize];
        for (index, color) in colors.enumerate() {
            let pixel = &mut pixels[(y + index / count) * width + x + index % count];
            *pixel = crate::image::source_over(color, *pixel);
        }
    };
    lay([picture.left, picture.top], picture.width.max(1), &mut picture.pixels.iter().copied());
    lay([outline.left, outline.top], outline.width.max(1), &mut outline.coverage.iter().map(|cover| u32::from(*cover) << 24 | text & 0xffffff));
    ColorBitmap { left, top, width, height, pixels, foreground: true }
}

#[cfg(test)]
#[path = "font_pictures_tests.rs"]
pub(crate) mod tests;
