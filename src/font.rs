//! Our TrueType outline reader and grayscale rasterizer. Font files are data;
//! no platform text renderer or shaping library runs.
//! Formats: OpenType `head`, `hhea`, `hmtx`, `maxp`, `loca`, `glyf`, `cmap`,
//! CFF and CFF2 outlines, `kern`, font collections, and the W3C WOFF 1.0 and
//! 2.0 containers, and color glyphs of `COLR` and `CPAL`. `name`, `post` and `OS/2` are required and have a few
//! consumers. Other tables are optional and take no part in admission.
//! Variable fonts have an own `Font` for each instance.
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock, Weak};

pub const MAX_FONT_BYTES: usize = 16 * 1024 * 1024;
/// The files of installed fonts for thousands of letters are larger.
pub(crate) const MAX_INSTALLED_BYTES: usize = 32 * 1024 * 1024;
const MAX_POINTS: usize = 65_536;
const MAX_CONTOURS: usize = 4096;
const MAX_COMPONENTS: usize = 256;
const MAX_DEPTH: usize = 16;
const MAX_EDGES: usize = 65_536;
const MAX_PIXELS: usize = 1024 * 1024;
const MAX_SCAN_WORK: usize = 32 * 1024 * 1024;
type Result<T> = std::result::Result<T, String>;

#[path = "font_cff.rs"]
mod cff;
#[path = "font_cmap.rs"]
mod cmap;
#[path = "font_color.rs"]
mod color;
#[path = "font_color_paint.rs"]
mod color_paint;
#[path = "font_documents.rs"]
mod documents;
#[path = "font_fitting.rs"]
mod fitting;
#[path = "font_kern.rs"]
mod kern;
#[path = "font_layout.rs"]
pub(crate) mod layout;
#[path = "font_names.rs"]
mod names;
pub(crate) use names::{folded_name, same_name};
#[path = "font_pictures.rs"]
mod pictures;
#[path = "font_programs.rs"]
mod programs;
#[path = "font_raster.rs"]
mod raster;
#[path = "font_variations.rs"]
mod variations;
#[path = "font_vertical.rs"]
pub(crate) mod vertical;
#[path = "font_woff2.rs"]
mod woff2;
#[cfg(test)]
pub(crate) use woff2::tests::fixture_woff2;
#[cfg(test)]
pub(crate) use cff::tests::hinted_fixture;
#[cfg(test)]
pub(crate) use pictures::tests::{curved_fixture, one_picture, pictures_only};
#[cfg(test)]
pub(crate) use documents::tests::one_document;
#[cfg(test)]
pub(crate) use fitting::tests::{fitted_bars, plain_sizes};

pub(crate) use cmap::Map;
pub(crate) use color::ColorBitmap;

/// Whether `format()` of a style sheet names a container that can be read.
pub(crate) fn known_format(name: &str) -> bool {
    // The longer names are those of earlier drafts, which many pages use.
    matches!(name.strip_suffix("-variations").unwrap_or(name), "woff2" | "woff" | "truetype" | "opentype") || name == "collection"
}

/// Whether text uses this part of a font, for `tech()` and `font-tech()`, or
/// nothing if no part has the name. Case does not matter.
/// https://www.w3.org/TR/css-fonts-4/#font-tech-definitions
pub(crate) fn known_technology(name: &str) -> Option<bool> {
    let is = |names: &[&str]| names.iter().any(|known| name.eq_ignore_ascii_case(known));
    if is(&["variations", "features-opentype", "color-COLRv0", "color-COLRv1", "color-SVG", "color-sbix", "color-CBDT"]) { return Some(true); }
    // Text has the first palette of a font only.
    is(&["features-aat", "features-graphite", "palettes", "incremental"]).then_some(false)
}

/// Whether the data can hold more than one font.
pub(crate) fn is_collection(source: &[u8]) -> bool {
    source.starts_with(b"ttcf") || source.starts_with(b"wOF2") && source.get(4..8) == Some(b"ttcf")
}

/// The font of a collection that the fragment of its address names.
/// An address with a fragment that cannot be a PostScript name is not used.
/// https://www.w3.org/TR/css-fonts-4/#font-face-src-loading
pub(crate) fn fragment(address: &str) -> Result<Option<String>> {
    let text = address.split_once('#').map_or("", |parts| parts.1).as_bytes();
    let hex = |at: usize| text.get(at).and_then(|byte| char::from(*byte).to_digit(16));
    let (mut name, mut at) = (Vec::new(), 0);
    while at < text.len() {
        match (text[at], hex(at + 1), hex(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                name.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, ..) => {
                name.push(byte);
                at += 1;
            }
        }
    }
    if name.len() > 63 || name.iter().any(|byte| !byte.is_ascii_graphic() || b"[](){}<>/%".contains(byte)) {
        return Err("The font address has a fragment that is not a PostScript name.".into());
    }
    Ok(String::from_utf8(name).ok().filter(|name| !name.is_empty()))
}

/// Whether a `name` table gives the font this PostScript name.
fn is_named(table: &[u8], name: &str) -> bool {
    let read = |at| u16_at(table, at).ok().map(usize::from);
    let (Some(count), Some(strings)) = (read(2), read(4)) else { return false };
    (0..count).any(|index| {
        let record = 6 + 12 * index;
        let (Some(platform), Some(6), Some(length), Some(start)) = (read(record), read(record + 6), read(record + 8), read(record + 10)) else { return false };
        let Ok(text) = bytes(table, strings + start, length) else { return false };
        // The names are ASCII. The old Macintosh records have one byte each.
        if platform == 1 { text == name.as_bytes() } else { name.encode_utf16().flat_map(u16::to_be_bytes).eq(text.iter().copied()) }
    })
}

/// Where the directory of one font of a collection starts.
fn collection_face(source: &[u8], name: Option<&str>) -> Result<usize> {
    let damaged = "Truncated or damaged font collection.";
    let count = u32_at(source, 8).map_err(|_| damaged)? as usize;
    for index in 0..count {
        let face = u32_at(source, 12 + 4 * index).map_err(|_| damaged)? as usize;
        let Some(name) = name else { return Ok(face) };
        let count = usize::from(u16_at(source, face.checked_add(4).ok_or(damaged)?).map_err(|_| damaged)?);
        let records = bytes(source, face + 12, 16 * count).map_err(|_| damaged)?;
        let Some(record) = records.as_chunks::<16>().0.iter().find(|record| record.starts_with(b"name")) else { continue };
        if is_named(bytes(source, u32_at(record, 8)? as usize, u32_at(record, 12)? as usize)?, name) { return Ok(face); }
    }
    Err(NO_FACE.into())
}

const CFF: u32 = u32::from_be_bytes(*b"OTTO");
const NO_FACE: &str = "The font collection has no font of this name.";

#[derive(Clone, Copy, Debug)]
struct Table {
    start: usize,
    len: usize,
}

#[derive(Debug)]
enum Outlines {
    /// The glyf table and the offsets of the glyphs in it.
    TrueType(Table, Vec<u32>),
    Cff(Table, cff::Face),
}

/// What one glyph may take with all of its parts.
struct Budget {
    components: usize,
    variations: usize,
}

impl Default for Budget {
    fn default() -> Self { Self { components: MAX_COMPONENTS, variations: variations::MAX_WORK } }
}

/// The axes of a variable font, and `gvar`, `HVAR`, `MVAR` and `cvar` in this
/// order.
#[derive(Debug)]
struct Variable {
    axes: Vec<variations::Axis>,
    tables: [Option<Table>; 4],
    /// `fvar` and `name`, for the instances that have names.
    named: [Option<Table>; 2],
}

/// What differs from the font at the default values of its axes.
#[derive(Debug)]
struct Instance {
    place: Vec<i16>,
    /// Ascent, descent and line gap of the file.
    lines: [i16; 3],
    advances: Vec<f32>,
    /// The weight of each region of CFF2 outlines.
    regions: Vec<f64>,
    /// Table, place and change of metrics, as in `Font::extra` from OS/2 on.
    metrics: Vec<(usize, usize, f64)>,
}

/// All parts that instances share are behind pointers.
#[derive(Clone, Debug)]
pub struct Font {
    bytes: Arc<[u8]>,
    /// Where the font begins in its file, which can have several.
    directory: usize,
    outlines: Arc<Outlines>,
    advances: Arc<[u16]>,
    /// Units of the file for the font size, and the same for text whose
    /// glyphs a page rule makes larger or smaller.
    file_units: u16,
    units: f64,
    /// Ascent, descent and line gap of a page rule, as parts of the font size.
    lines: [Option<f64>; 3],
    ascent: i16,
    descent: i16,
    line_gap: i16,
    cmap: Arc<cmap::Cmap>,
    kern: Arc<kern::Kern>,
    variable: Option<Arc<Variable>>,
    instance: Option<Arc<Instance>>,
    /// MATH, OS/2, post, GDEF, GSUB, GPOS, vhea, vmtx, VORG and VVAR in this order.
    extra: [Option<Table>; 10],
    gasp: Option<Table>,
    programs: Option<Arc<fitting::Programs>>,
    colors: Option<Arc<color::Colors>>,
    pictures: Option<Arc<pictures::Pictures>>,
    documents: Option<Arc<documents::Documents>>,
    /// Ink edges of glyphs that are pictures only.
    edges: color::Edges,
    twin: Twin,
}

/// The same font as another side gets it. Nobody draws with that one. A font
/// that is made from this one is another font and has another twin.
#[derive(Debug, Default)]
struct Twin(OnceLock<Arc<Sealed>>);

/// A font on its way to another side: its file, and what differs from the font
/// there. Only who draws with it reads the file.
#[derive(Debug)]
pub(crate) struct Sealed {
    file: Arc<[u8]>,
    directory: usize,
    units: f64,
    lines: [Option<f64>; 3],
    /// The place of an instance on the axes, and nothing for other fonts.
    place: Vec<i16>,
    /// Without colors, for signs that a text wants in their text form.
    uncolored: bool,
    /// What was read from the file. In one process it comes along.
    read: OnceLock<Option<Font>>,
}

impl Sealed {
    pub(crate) fn size(&self) -> usize { self.file.len() }

    /// Whether this can be the font of a file that was just read. Whoever draws
    /// with it reads the file again and finds everything else.
    pub(crate) fn is_new(&self) -> bool {
        self.file.len() <= MAX_FONT_BYTES && self.directory < self.file.len() && self.units.is_finite() && self.units > 0.0
            && self.place.is_empty() && self.lines == [None; 3]
    }

    /// Where drawing with it would leave something behind.
    #[cfg(test)]
    pub(crate) fn test_caches(&self) -> Vec<usize> { self.read.get().into_iter().flatten().flat_map(Font::test_caches).collect() }

    fn font(&self) -> Option<Font> {
        let mut font = Font::parse_face(&self.file, self.directory).ok()?;
        font.bytes = self.file.clone();
        if self.uncolored { font = font.without_colors(); }
        if !self.place.is_empty() {
            if font.variable.as_ref()?.axes.len() != self.place.len() { return None; }
            font = font.placed(self.place.clone()).ok()?;
        }
        (font.units, font.lines) = (self.units, self.lines);
        Some(font)
    }

    /// This font for this thread. Faces of one font share it here too. There is
    /// none if the file is damaged.
    pub(crate) fn opened(self: &Arc<Self>) -> Option<Arc<Font>> {
        thread_local! { static OPEN: RefCell<HashMap<usize, Weak<Font>>> = RefCell::default(); }
        OPEN.with_borrow_mut(|open| {
            // An open font keeps its twin, so the address stands for one only.
            let at = Arc::as_ptr(self) as usize;
            if let Some(known) = open.get(&at).and_then(Weak::upgrade) { return Some(known); }
            let font = self.read.get_or_init(|| self.font()).as_ref()?.apart();
            open.retain(|_, font| font.strong_count() > 0);
            let font = Arc::new(Font { twin: Twin(self.clone().into()), ..font });
            open.insert(at, Arc::downgrade(&font));
            Some(font)
        })
    }
}

mod bytes {
    use super::*;
    #[cfg(test)]
    use crate::wire::Pick;
    use crate::wire::{once, Broken, Input, Output, Wire};

    /// The file, without what was read from it.
    impl Wire for Sealed {
        fn write(&self, out: &mut Output) {
            let Self { file, directory, units, lines, place, uncolored, read: _ } = self;
            file.len().write(out);
            out.extend_from_slice(file);
            (*directory, *units, *uncolored).write(out);
            lines.write(out);
            place.write(out);
        }
        fn read(input: &mut Input<'_>) -> std::result::Result<Self, Broken> {
            let file: Vec<u8> = Wire::read(input)?;
            let (directory, units, uncolored) = Wire::read(input)?;
            Ok(Self { file: file.into(), directory, units, uncolored, lines: Wire::read(input)?, place: Wire::read(input)?, read: OnceLock::new() })
        }
        #[cfg(test)]
        fn any(pick: &mut Pick) -> Self {
            let font = Font::parse(&if pick.below(2) == 0 { tests::fixture_font() } else { tests::variable_fixture() }).unwrap();
            Self { file: font.bytes, directory: Wire::any(pick), units: Wire::any(pick), lines: Wire::any(pick), place: Wire::any(pick), uncolored: Wire::any(pick), read: OnceLock::new() }
        }
        once!(@shared);
    }
}

impl Clone for Twin { fn clone(&self) -> Self { Self::default() } }

#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub ascent: f32,
    /// Positive distance below the baseline.
    pub descent: f32,
    pub line_gap: f32,
}

#[derive(Debug)]
pub struct GlyphBitmap {
    pub left: i32,
    /// Vertical offset from the baseline in canvas coordinates, normally negative.
    pub top: i32,
    pub width: usize,
    pub height: usize,
    pub coverage: Vec<u8>,
    /// Pen advance for callers drawing one glyph without a separate metrics call.
    #[allow(dead_code)]
    pub advance: f32,
    /// The left and right edge as the font describes them, and those of the
    /// outline in the picture, from the pen. Empty glyphs have none.
    pub ink: Option<[[f32; 2]; 2]>,
}

fn bytes(data: &[u8], at: usize, count: usize) -> Result<&[u8]> {
    let end = at.checked_add(count).ok_or("Font offset overflow.")?;
    data.get(at..end).ok_or_else(|| {
        format!(
            "Truncated font data (offset {at}, length {count}, table size {}).",
            data.len()
        )
    })
}
fn u16_at(data: &[u8], at: usize) -> Result<u16> {
    let value = bytes(data, at, 2)?;
    Ok(u16::from_be_bytes([value[0], value[1]]))
}
fn i16_at(data: &[u8], at: usize) -> Result<i16> {
    Ok(u16_at(data, at)? as i16)
}
fn u32_at(data: &[u8], at: usize) -> Result<u32> {
    let value = bytes(data, at, 4)?;
    Ok(u32::from_be_bytes([value[0], value[1], value[2], value[3]]))
}
fn checksum(data: &[u8], zero_adjustment: bool) -> u32 {
    let mut sum = 0u32;
    for (index, chunk) in data.chunks(4).enumerate() {
        if zero_adjustment && index == 2 {
            continue;
        }
        let mut word = [0u8; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum = sum.wrapping_add(u32::from_be_bytes(word));
    }
    sum
}

// OpenType's sfnt search fields are uint16, including the largest power of
// two at most numTables multiplied by the 16-byte directory-record size.
// Derive their representability rather than applying an independent table cap.
fn sfnt_search_fields(count: u16) -> Result<[u16; 3]> {
    if count == 0 {
        return Err("Font table directory must contain at least one table.".into());
    }
    let count = u32::from(count);
    let power = 1u32 << count.ilog2();
    let error = "Font table count cannot be represented by sfnt search fields.";
    Ok([
        u16::try_from(power * 16).map_err(|_| error)?,
        u16::try_from(power.ilog2()).map_err(|_| error)?,
        u16::try_from((count - power) * 16).map_err(|_| error)?,
    ])
}

fn decode_woff(data: &[u8]) -> Result<Vec<u8>> {
    bytes(data, 0, 44)?;
    let flavor = u32_at(data, 4)?;
    if ![0x00010000, u32::from_be_bytes(*b"true"), CFF].contains(&flavor) {
        return Err("Unrecognized WOFF font signature.".into());
    }
    if u32_at(data, 8)? as usize != data.len() || u16_at(data, 14)? != 0 {
        return Err("Invalid WOFF length or reserved field.".into());
    }
    let count = u16_at(data, 12)?;
    let search_fields = sfnt_search_fields(count)?;
    let count = usize::from(count);
    let total = u32_at(data, 16)? as usize;
    if total > MAX_FONT_BYTES {
        return Err("WOFF decoded size exceeds the 16 MiB limit.".into());
    }
    let directory_end = 44 + count * 20;
    bytes(data, 0, directory_end)?;
    let mut ranges = Vec::new();
    ranges.try_reserve_exact(count + 3)
        .map_err(|_| "Cannot allocate WOFF table ranges.")?;
    ranges.push((0usize, directory_end));
    let mut decoded_size = 12 + 16 * count;
    let mut previous_tag = None;
    for index in 0..count {
        let at = 44 + index * 20;
        let tag = u32_at(data, at)?;
        let offset = u32_at(data, at + 4)? as usize;
        let compressed = u32_at(data, at + 8)? as usize;
        let original = u32_at(data, at + 12)? as usize;
        if previous_tag.is_some_and(|last| tag <= last)
            || !offset.is_multiple_of(4)
            || compressed > original
            || original > MAX_FONT_BYTES
        {
            return Err("Invalid WOFF table directory.".into());
        }
        previous_tag = Some(tag);
        bytes(data, offset, compressed)?;
        if compressed > 0 {
            ranges.push((offset, offset + compressed));
        }
        decoded_size = decoded_size
            .checked_add((original + 3) & !3)
            .ok_or("WOFF size overflow.")?;
    }
    if decoded_size != total || decoded_size > MAX_FONT_BYTES {
        return Err("WOFF totalSfntSize does not match its tables.".into());
    }
    for (offset_field, length_field) in [(24, 28), (36, 40)] {
        let offset = u32_at(data, offset_field)? as usize;
        let len = u32_at(data, length_field)? as usize;
        if offset == 0 {
            if len != 0 || (offset_field == 24 && u32_at(data, 32)? != 0) {
                return Err("Invalid optional WOFF block.".into());
            }
        } else {
            if !offset.is_multiple_of(4)
                || len == 0
                || (offset_field == 24 && u32_at(data, 32)? == 0)
            {
                return Err("Invalid optional WOFF block.".into());
            }
            bytes(data, offset, len)?;
            ranges.push((offset, offset + len));
        }
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return Err("Overlapping WOFF blocks.".into());
    }
    // The complete directory has now validated the decoded size. Reserve that
    // actual size fallibly so later table appends cannot double past its budget.
    let mut output = Vec::new();
    output.try_reserve_exact(total)
        .map_err(|_| "Cannot allocate decoded WOFF font.")?;
    output.resize(12 + count * 16, 0);
    output[..4].copy_from_slice(&flavor.to_be_bytes());
    output[4..6].copy_from_slice(&(count as u16).to_be_bytes());
    for (index, field) in search_fields.into_iter().enumerate() {
        output[6 + index * 2..8 + index * 2].copy_from_slice(&field.to_be_bytes());
    }
    let mut head_start = None;
    for index in 0..count {
        let at = 44 + index * 20;
        let tag = bytes(data, at, 4)?;
        let offset = u32_at(data, at + 4)? as usize;
        let compressed = u32_at(data, at + 8)? as usize;
        let original = u32_at(data, at + 12)? as usize;
        let expected = u32_at(data, at + 16)?;
        let packed = bytes(data, offset, compressed)?;
        let decoded;
        let table = if compressed < original {
            decoded = crate::compression::zlib(packed, original, &|| Ok(()))?;
            if decoded.len() != original {
                return Err("WOFF table decompression length does not match.".into());
            }
            decoded.as_slice()
        } else {
            packed
        };
        if checksum(table, tag == b"head") != expected {
            return Err("WOFF table checksum does not match.".into());
        }
        let target = 12 + index * 16;
        let start = output.len();
        output[target..target + 4].copy_from_slice(tag);
        output[target + 4..target + 8].copy_from_slice(&expected.to_be_bytes());
        output[target + 8..target + 12].copy_from_slice(&(start as u32).to_be_bytes());
        output[target + 12..target + 16].copy_from_slice(&(original as u32).to_be_bytes());
        output.extend_from_slice(table);
        while !output.len().is_multiple_of(4) {
            output.push(0);
        }
        if tag == b"head" {
            if original < 12 {
                return Err("Truncated WOFF head table.".into());
            }
            output[start + 8..start + 12].fill(0);
            head_start = Some(start);
        }
    }
    if let Some(start) = head_start {
        let adjustment = 0xb1b0afbau32;
        let adjustment = adjustment.wrapping_sub(checksum(&output, false));
        output[start + 8..start + 12].copy_from_slice(&adjustment.to_be_bytes());
    }
    Ok(output)
}

/// Where a font of a file starts, by its number there.
fn face_start(source: &[u8], index: usize) -> Result<usize> {
    if !source.starts_with(b"ttcf") { return if index == 0 { Ok(0) } else { Err(NO_FACE.into()) }; }
    if index >= u32_at(source, 8)? as usize { return Err(NO_FACE.into()); }
    Ok(u32_at(source, 12 + 4 * index)? as usize)
}

impl Font {
    /// The first face with a MATH table, from a single font or a collection.
    pub(crate) fn parse_math(source: &[u8]) -> Result<Self> {
        if source.len() > MAX_FONT_BYTES {
            return Err("Font exceeds the 16 MiB limit.".into());
        }
        if bytes(source, 0, 4)? != b"ttcf" {
            return Self::parse(source).and_then(|font| if font.extra[0].is_some() { Ok(font) }
                else { Err("Font has no MATH table.".into()) });
        }
        for face in 0..u32_at(source, 8)?.min(16) as usize {
            let at = u32_at(source, 12 + 4 * face)? as usize;
            let count = usize::from(u16_at(source, at.saturating_add(4))?);
            let records = bytes(source, at + 12, 16 * count)?;
            if records.as_chunks::<16>().0.iter().any(|record| record.starts_with(b"MATH")) {
                return Self::parse_face(source, at);
            }
        }
        Err("Font collection has no MATH table.".into())
    }

    /// What the unpacked file takes, and where it is. Copies of a font with
    /// other measures or axes share it.
    pub(crate) fn size(&self) -> usize { self.bytes.len() }
    pub(crate) fn file(&self) -> usize { self.bytes.as_ptr() as usize }

    /// The same font for another thread. Both share the file and what was read
    /// from it, which never changes, and nothing that drawing leaves behind.
    pub(crate) fn apart(&self) -> Self {
        Self {
            programs: self.programs.as_ref().map(|programs| Arc::new(programs.apart())),
            documents: self.documents.as_ref().map(|documents| Arc::new(documents.apart())),
            edges: Default::default(),
            ..self.clone()
        }
    }

    /// Where drawing leaves something behind.
    #[cfg(test)]
    pub(crate) fn test_caches(&self) -> Vec<usize> {
        let programs = self.programs.as_ref().map(|programs| Arc::as_ptr(programs) as usize);
        let documents = self.documents.as_ref().map(|documents| Arc::as_ptr(documents) as usize);
        [Some(Arc::as_ptr(&self.edges) as usize), programs, documents].into_iter().flatten().collect()
    }

    /// What another side gets of this font, always the same one.
    pub(crate) fn sealed(&self) -> Arc<Sealed> {
        self.twin.0.get_or_init(|| Arc::new(Sealed {
            file: self.bytes.clone(), directory: self.directory, units: self.units, lines: self.lines, place: self.place().to_vec(),
            uncolored: self.colors.is_none() && self.pictures.is_none() && self.documents.is_none(),
            read: OnceLock::from(Some(self.apart())),
        })).clone()
    }

    pub fn parse(source: &[u8]) -> Result<Self> {
        Self::parse_named(source, None)
    }

    /// The font of a file. A collection gives the font with a PostScript name,
    /// or its first one.
    pub(crate) fn parse_named(source: &[u8], name: Option<&str>) -> Result<Self> {
        if source.len() > MAX_FONT_BYTES {
            return Err("Font exceeds the 16 MiB limit.".into());
        }
        let signature = bytes(source, 0, 4)?;
        let decoded;
        let source = if signature == b"wOFF" {
            decoded = decode_woff(source)?;
            decoded.as_slice()
        } else if signature == b"wOF2" {
            decoded = woff2::decode(source, name)?;
            decoded.as_slice()
        } else if signature == b"ttcf" {
            return Self::parse_face(source, collection_face(source, name)?);
        } else {
            source
        };
        Self::parse_face(source, 0)
    }

    /// A font of a file by its number there.
    pub(crate) fn parse_index(source: &[u8], index: usize) -> Result<Self> {
        if index == 0 { return Self::parse(source); }
        if source.len() > MAX_FONT_BYTES { return Err("Font exceeds the 16 MiB limit.".into()); }
        Self::parse_face(source, face_start(source, index)?)
    }

    /// The same for a large font of the system.
    pub(crate) fn parse_installed(source: &[u8], index: usize) -> Result<Self> {
        if source.len() > MAX_INSTALLED_BYTES { return Err("Font exceeds the 32 MiB limit.".into()); }
        Self::parse_face(source, face_start(source, index)?)
    }

    /// Table offsets count from the start of the file, also in a collection.
    fn parse_face(source: &[u8], directory: usize) -> Result<Self> {
        let version = u32_at(source, directory)?;
        if ![0x00010000, u32::from_be_bytes(*b"true"), CFF].contains(&version) {
            return Err("Unrecognized font signature.".into());
        }
        let count = u16_at(source, directory + 4)?;
        sfnt_search_fields(count)?;
        let count = usize::from(count);
        let directory_end = directory + 12 + 16 * count;
        bytes(source, directory, 12 + 16 * count)?;
        // BTreeMap allocation remains infallible. Search-field representation
        // bounds this temporary directory to at most 4095 unique table records.
        let mut tables = BTreeMap::new();
        let mut ranges = Vec::new();
        ranges.try_reserve_exact(count + 1)
            .map_err(|_| "Cannot allocate TrueType table ranges.")?;
        ranges.push((directory, directory_end));
        for index in 0..count {
            let at = directory + 12 + index * 16;
            let tag: [u8; 4] = bytes(source, at, 4)?.try_into().unwrap();
            let table = Table {
                start: u32_at(source, at + 8)? as usize,
                len: u32_at(source, at + 12)? as usize,
            };
            bytes(source, table.start, table.len)?;
            if !table.start.is_multiple_of(4) || tables.insert(tag, table).is_some() {
                return Err("Invalid or duplicate TrueType table.".into());
            }
            if table.len > 0 {
                ranges.push((table.start, table.start + table.len));
            }
        }
        ranges.sort_unstable();
        if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
            return Err("Overlapping TrueType tables.".into());
        }
        let get = |name: &[u8; 4]| -> Result<&[u8]> {
            let table = tables.get(name).ok_or_else(|| {
                format!("Missing TrueType {} table.", String::from_utf8_lossy(name))
            })?;
            bytes(source, table.start, table.len)
        };
        let head = get(b"head")?;
        let maxp = get(b"maxp")?;
        let hhea = get(b"hhea")?;
        let hmtx = get(b"hmtx")?;
        bytes(head, 0, 54)?;
        bytes(hhea, 0, 36)?;
        // Every font has these tables. A major version that is not known
        // counts as an absent table, and a minor one only adds to it.
        // https://learn.microsoft.com/en-us/typography/opentype/spec/otff#table-version-numbers
        let major = |table: &[u8]| u16_at(table, 0);
        if major(head)? != 1 || u32_at(head, 12)? != 0x5f0f3cf5 || i16_at(head, 52)? != 0 {
            return Err("Invalid TrueType head table.".into());
        }
        if major(hhea)? != 1 || i16_at(hhea, 32)? != 0 {
            return Err("Invalid TrueType hhea table.".into());
        }
        let pictures = pictures::Pictures::read(source, &tables);
        // A font can have pictures only.
        let bare = version != CFF && pictures.is_some() && !tables.contains_key(b"glyf");
        // The short form of this table has the number of glyphs only.
        if major(maxp)? > 1 || version != CFF && !bare && (major(maxp)? != 1 || maxp.len() < 32) {
            return Err("Invalid TrueType maxp table.".into());
        }
        bytes(get(b"name")?, 0, 6)?;
        bytes(get(b"OS/2")?, 0, 68)?;
        if !(1..=3).contains(&major(bytes(get(b"post")?, 0, 32)?)?) {
            return Err("Invalid TrueType post table.".into());
        }
        let units = u16_at(head, 18)?;
        if !(16..=16384).contains(&units) {
            return Err("Invalid TrueType unitsPerEm.".into());
        }
        let glyph_count = usize::from(u16_at(maxp, 4)?);
        let metric_count = usize::from(u16_at(hhea, 34)?);
        if glyph_count == 0 || metric_count == 0 || metric_count > glyph_count {
            return Err("Invalid TrueType glyph or metric count.".into());
        }
        bytes(hmtx, 0, metric_count * 4 + (glyph_count - metric_count) * 2)?;
        let advances = (0..glyph_count)
            .map(|glyph| u16_at(hmtx, glyph.min(metric_count - 1) * 4))
            .collect::<Result<Vec<_>>>()?;
        let outlines = if version == CFF {
            let (tag, two) = if tables.contains_key(b"CFF2") { (b"CFF2", true) } else { (b"CFF ", false) };
            let face = cff::Face::parse(get(tag)?, two, glyph_count, units)?;
            Outlines::Cff(tables[tag], face)
        } else if bare {
            Outlines::TrueType(Table { start: 0, len: 0 }, vec![0; glyph_count + 1])
        } else {
            let loca = get(b"loca")?;
            let long = i16_at(head, 50)?;
            let glyf = *tables.get(b"glyf").ok_or("Missing TrueType glyf table.")?;
            Outlines::TrueType(glyf, read_loca(loca, long, glyph_count, glyf.len)?)
        };
        let cmap = cmap::read(get(b"cmap")?, tables[b"cmap"].start)?;
        // A font with damaged axes still has its default outlines.
        let axes = get(b"fvar").and_then(|fvar| variations::axes(fvar, get(b"avar").ok())).unwrap_or_default();
        let variable = (!axes.is_empty()).then(|| Arc::new(Variable { axes, tables: [b"gvar", b"HVAR", b"MVAR", b"cvar"].map(|tag| tables.get(tag).copied()), named: [b"fvar", b"name"].map(|tag| tables.get(tag).copied()) }));
        // Kerning is optional, and so is a table with damage in it. Its values
        // cannot vary, so that it does not count in variable fonts.
        let kern = get(b"kern").ok().filter(|_| variable.is_none()).and_then(|kern| kern::read(kern).ok()).unwrap_or_default();
        let mut ascent = i16_at(hhea, 4)?;
        let mut descent = i16_at(hhea, 6)?;
        let mut line_gap = i16_at(hhea, 8)?;
        if let Some(table) = tables.get(b"OS/2") {
            let os2 = &source[table.start..table.start + table.len];
            if os2.len() >= 74 && u16_at(os2, 62)? & 0x0080 != 0 {
                ascent = i16_at(os2, 68)?;
                descent = i16_at(os2, 70)?;
                line_gap = i16_at(os2, 72)?;
            }
        }
        if ascent <= 0 || descent > 0 {
            return Err("Unsupported TrueType vertical metrics.".into());
        }
        let programs = if version == CFF || bare { None } else { fitting::Programs::read(source, &tables, maxp)? };
        Ok(Self {
            bytes: Arc::from(source),
            directory,
            outlines: Arc::new(outlines),
            advances: advances.into(),
            file_units: units,
            units: units.into(),
            lines: [None; 3],
            ascent,
            descent,
            line_gap,
            cmap: Arc::new(cmap),
            kern: Arc::new(kern),
            variable,
            instance: None,
            extra: [b"MATH", b"OS/2", b"post", b"GDEF", b"GSUB", b"GPOS", b"vhea", b"vmtx", b"VORG", b"VVAR"].map(|tag| tables.get(tag).copied()),
            gasp: tables.get(b"gasp").copied(),
            programs: programs.map(Arc::new),
            colors: color::Colors::read(source, &tables).map(Arc::new),
            pictures: pictures.map(Arc::new),
            documents: documents::Documents::read(source, &tables).map(Arc::new),
            edges: Default::default(),
            twin: Default::default(),
        })
    }

    /// This font with other measures than those of its file. A multiplier of
    /// zero leaves glyphs without any size.
    /// https://drafts.csswg.org/css-fonts-5/#size-adjust-desc
    pub(crate) fn measured(self: &Arc<Self>, multiplier: f64, lines: [Option<f64>; 3]) -> Arc<Self> {
        let units = f64::from(self.file_units) / multiplier;
        let lines = lines.map(|line| line.map(|line| line * multiplier));
        if (units, lines) == (self.units, self.lines) { return self.clone(); }
        Arc::new(Self { units, lines, ..(**self).clone() })
    }

    /// Ascent, descent or line gap of a page rule, for text of one pixel.
    pub(crate) fn own_line(&self, index: usize) -> Option<f64> { self.lines[index] }

    fn table(&self, table: &Table) -> &[u8] { &self.bytes[table.start..table.start + table.len] }

    fn extra(&self, index: usize) -> Option<&[u8]> { self.extra[index].as_ref().map(|table| self.table(table)) }

    /// The rules of the font for its glyphs.
    pub(crate) fn layout(&self) -> layout::Tables<'_> {
        layout::Tables { definitions: self.extra(3), substitution: self.extra(4), positioning: self.extra(5), values: &[] }
    }

    pub(crate) fn has_layout(&self) -> bool { self.extra[4].is_some() || self.extra[5].is_some() }

    /// The place of an instance on the axes, and nothing for other fonts.
    pub(crate) fn place(&self) -> &[i16] { self.instance.as_ref().map_or(&[], |instance| &instance.place) }

    /// Lowest, default and highest value of an axis.
    pub(crate) fn axis(&self, tag: &[u8; 4]) -> Option<[f64; 3]> {
        self.variable.as_ref()?.axes.iter().find(|axis| axis.tag == *tag).map(variations::Axis::range)
    }

    /// The values of an instance that the font names itself, in any language.
    /// https://www.w3.org/TR/css-fonts-4/#font-named-instance
    pub(crate) fn named_instance(&self, name: &str) -> Option<Vec<([u8; 4], f64)>> {
        let variable = self.variable.as_ref()?;
        let [Some(fvar), Some(names)] = variable.named.map(|table| table.map(|table| self.table(&table))) else { return None };
        names::instance(fvar, names, &variable.axes, name).ok()?
    }

    /// The font with these values. Axes without one have their default, and
    /// values outside of an axis are those of its end.
    pub(crate) fn instance(&self, values: &[([u8; 4], f64)]) -> Result<Self> {
        let axes = self.variable.iter().flat_map(|variable| &variable.axes);
        self.placed(axes.map(|axis| values.iter().rfind(|value| value.0 == axis.tag).map_or(0, |value| axis.normalized(value.1))).collect())
    }

    /// The font at a place on its axes.
    fn placed(&self, place: Vec<i16>) -> Result<Self> {
        let mut font = Self { instance: None, ..self.clone() };
        // This can be an instance already.
        if let Some(instance) = &self.instance { [font.ascent, font.descent, font.line_gap] = instance.lines; }
        let lines = [font.ascent, font.descent, font.line_gap];
        let Some(variable) = &self.variable else { return Ok(font) };
        if place.iter().all(|at| *at == 0) { return Ok(font); }
        let table = |index: usize| variable.tables[index].as_ref().map(|table| self.table(table));
        let count = self.advances.len();
        let regions = match &*self.outlines {
            Outlines::Cff(place_of, face) => face.store(self.table(place_of)).map(|store| variations::regions(store, &place)).transpose()?.unwrap_or_default(),
            Outlines::TrueType(..) => Vec::new(),
        };
        // Advances come from their own table, or from the points for the
        // metrics of each glyph.
        let changes = match (table(1).map(|own| variations::advances(own, &place, count)), &*self.outlines, table(0)) {
            (Some(Ok(changes)), ..) => changes,
            (_, Outlines::TrueType(..), Some(glyphs)) => {
                let mut work = variations::MAX_ADVANCE_WORK;
                (0..count).map(|glyph| Ok(variations::sides(glyphs, &place, glyph, self.point_count(glyph as u16)?, &mut work)?[1])).collect::<Result<_>>()?
            }
            (Some(Err(error)), ..) => return Err(error),
            (None, ..) => vec![0.0; count],
        };
        let advances = self.advances.iter().zip(changes).map(|(advance, change)| (f64::from(*advance) + change).max(0.0) as f32).collect();
        let metrics = table(2).and_then(|metrics| variations::metrics(metrics, &place).ok()).unwrap_or_default();
        // These are the metrics of lines when the font says so.
        if self.extra(1).is_some_and(|os2| u16_at(os2, 62).is_ok_and(|flags| flags & 0x80 != 0)) {
            for (at, value) in [(68, &mut font.ascent), (70, &mut font.descent), (72, &mut font.line_gap)] {
                let change: f64 = metrics.iter().filter(|metric| (metric.0, metric.1) == (0, at)).map(|metric| metric.2).sum();
                *value = (f64::from(*value) + change).round() as i16;
            }
        }
        font.programs = self.programs.as_ref().map(|programs| Arc::new(programs.varied(table(3), &place)));
        font.instance = Some(Arc::new(Instance { place, lines, advances, regions, metrics }));
        Ok(font)
    }

    /// Points of a simple glyph, or parts of a composite one.
    fn point_count(&self, glyph: u16) -> Result<usize> {
        let data = self.glyph_data(glyph)?;
        if data.is_empty() { return Ok(0); }
        match usize::try_from(i16_at(data, 0)?) {
            Ok(0) => Ok(0),
            Ok(contours) => Ok(usize::from(u16_at(data, 8 + 2 * contours)?) + 1),
            Err(_) => {
                let (mut cursor, mut count) = (Cursor::new(data, 10), 1);
                loop {
                    let flags = cursor.u16()?;
                    if flags & 0x20 == 0 { return Ok(count); }
                    let scale = if flags & 8 != 0 { 2 } else if flags & 0x40 != 0 { 4 } else if flags & 0x80 != 0 { 8 } else { 0 };
                    cursor.skip(2 + if flags & 1 != 0 { 4 } else { 2 } + scale)?;
                    count += 1;
                }
            }
        }
    }

    /// The outline of a glyph in the `glyf` table. Blank glyphs have none.
    fn glyph_data(&self, glyph: u16) -> Result<&[u8]> { Ok(&self.bytes[self.glyph_place(glyph)?]) }

    /// Where this outline is in the file.
    fn glyph_place(&self, glyph: u16) -> Result<std::ops::Range<usize>> {
        let Outlines::TrueType(glyf, offsets) = &*self.outlines else { return Ok(0..0) };
        let ends = offsets.get(usize::from(glyph)).zip(offsets.get(usize::from(glyph) + 1)).ok_or("Glyph index exceeds the font.")?;
        Ok(glyf.start + *ends.0 as usize..glyf.start + *ends.1 as usize)
    }

    /// What this instance adds to the points of a glyph.
    fn glyph_changes(&self, glyph: u16, points: usize, outline: Option<&Outline>, work: &mut usize) -> Result<Option<Vec<[f64; 2]>>> {
        let (Some(instance), Some(variable)) = (&self.instance, &self.variable) else { return Ok(None) };
        let Some(table) = &variable.tables[0] else { return Ok(None) };
        variations::glyph(self.table(table), &instance.place, glyph.into(), points + 4, outline, work)
    }

    /// A metric field in em units, with the change of this instance.
    fn metric(&self, table: usize, at: usize) -> Option<f64> {
        let value = f64::from(i16_at(self.extra(table + 1)?, at).ok()?);
        let change: f64 = self.instance.iter().flat_map(|instance| &instance.metrics).filter(|metric| (metric.0, metric.1) == (table, at)).map(|metric| metric.2).sum();
        Some((value + change) / self.units)
    }

    pub(crate) fn math_data(&self) -> Option<&[u8]> { self.extra(0) }

    /// A signed OS/2 field in em units. Older table versions end earlier.
    pub(crate) fn os2(&self, at: usize) -> Option<f64> {
        self.metric(0, at)
    }

    /// The upper side of an underline, above the baseline. Zero says nothing.
    pub(crate) fn underline_position(&self) -> Option<f64> {
        self.metric(1, 8).filter(|place| *place != 0.0)
    }

    pub(crate) fn underline_thickness(&self) -> Option<f64> {
        self.metric(1, 10)
    }

    pub(crate) fn units(&self) -> f64 { self.units }

    /// Left, bottom, right and top ink edges in em units, with y upward.
    pub(crate) fn bounds(&self, glyph: u16) -> Option<[f64; 4]> {
        self.outline_bounds(glyph).or_else(|| self.picture_bounds(glyph))
    }

    /// This font with outlines only, if it has colors and an outline for the
    /// character.
    pub(crate) fn uncolored(&self, character: char) -> Option<Self> {
        if !self.has_colors() { return None; }
        self.outline_bounds(self.glyph_index(character))?;
        Some(self.without_colors())
    }

    fn without_colors(&self) -> Self { Self { colors: None, pictures: None, documents: None, edges: Default::default(), ..self.clone() } }

    fn outline_bounds(&self, glyph: u16) -> Option<[f64; 4]> {
        // The file has the edges of default TrueType outlines.
        if self.instance.is_some() || matches!(*self.outlines, Outlines::Cff(..)) {
            let edges = self.outline(glyph, &mut Vec::new(), &mut Budget::default()).ok()?.edges()?;
            return Some(edges.map(|edge| f64::from(edge) / self.units)).filter(|e| e[0] < e[2] && e[1] < e[3]);
        }
        let data = self.glyph_data(glyph).ok()?;
        let mut edges = [0.0; 4];
        for (slot, edge) in edges.iter_mut().enumerate() {
            *edge = f64::from(i16_at(data, 2 + 2 * slot).ok()?) / self.units;
        }
        Some(edges).filter(|e| e[0] < e[2] && e[1] < e[3])
    }

    /// Coverage of a glyph under separate axis scales and a fractional origin.
    pub(crate) fn coverage(&self, glyph: u16, size: [f64; 2], origin: [f64; 2]) -> Result<GlyphBitmap> {
        let outline = self.outline(glyph, &mut Vec::new(), &mut Budget::default())?;
        raster::draw(outline, size.map(|size| (size / self.units) as f32), origin.map(|at| at as f32), 0.0, raster::Ink::Gray)
    }

    pub fn glyph_index(&self, character: char) -> u16 {
        self.existing(self.cmap.glyph(&self.bytes, character as u32)).unwrap_or(0)
    }

    /// The glyph for a character with a variation selector, if the font knows it.
    pub(crate) fn variant(&self, character: char, selector: char) -> Option<u16> {
        self.existing(self.cmap.variant(&self.bytes, character as u32, selector as u32)?).filter(|glyph| *glyph != 0)
    }

    /// The glyph for a character of a text, which a variation selector may follow.
    pub(crate) fn glyph_before(&self, character: char, next: Option<char>) -> u16 {
        next.and_then(|next| self.variant(character, next)).unwrap_or_else(|| self.glyph_index(character))
    }

    fn existing(&self, glyph: u32) -> Option<u16> {
        u16::try_from(glyph).ok().filter(|glyph| usize::from(*glyph) < self.advances.len())
    }

    pub fn advance(&self, glyph: u16, size: f32) -> f32 {
        let at = usize::from(glyph).min(self.advances.len() - 1);
        self.instance.as_ref().map_or(f32::from(self.advances[at]), |instance| instance.advances[at]) * self.scale(size)
    }

    pub(crate) fn advance_units(&self, glyph: u16) -> f32 {
        let at = usize::from(glyph).min(self.advances.len() - 1);
        self.instance.as_ref().map_or(f32::from(self.advances[at]), |instance| instance.advances[at])
    }

    pub(crate) fn kerning_units(&self, left: u16, right: u16) -> f32 { self.kern.value(left, right) as f32 }

    pub fn metrics(&self, size: f32) -> Metrics {
        let scale = self.scale(size);
        let line = |index: usize, value: f32| self.lines[index].map_or(value * scale, |line| (line * f64::from(size.clamp(0.0, 512.0))).min(1_000_000.0) as f32);
        Metrics {
            ascent: line(0, f32::from(self.ascent)),
            descent: line(1, -f32::from(self.descent)),
            line_gap: line(2, f32::from(self.line_gap.max(0))),
        }
    }

    pub fn kerning(&self, left: u16, right: u16, size: f32) -> f32 {
        self.kern.value(left, right) as f32 * self.scale(size)
    }

    fn scale(&self, size: f32) -> f32 {
        if size.is_finite() {
            size.clamp(0.0, 512.0) / self.units as f32
        } else {
            0.0
        }
    }

    /// Contours of on-curve and off-curve points in em units, with y upward.
    /// Vector consumers flatten these at their own precision.
    pub(crate) fn contours(&self, glyph: u16) -> Result<Vec<Vec<(f64, f64, bool)>>> {
        let outline = self.outline(glyph, &mut Vec::new(), &mut Budget::default())?;
        let units = self.units;
        let mut first = 0;
        Ok(outline
            .ends
            .iter()
            .map(|&end| {
                let contour = &outline.points[first..=end];
                first = end + 1;
                contour.iter().map(|p| (f64::from(p.x) / units, f64::from(p.y) / units, p.on)).collect()
            })
            .collect())
    }

    pub fn rasterize(&self, glyph: u16, size: f32) -> Result<GlyphBitmap> {
        if !size.is_finite() || !(0.25..=512.0).contains(&size) {
            return Err("Font pixel size must be between 0.25 and 512.".into());
        }
        if usize::from(glyph) >= self.advances.len() {
            return Err("Glyph index exceeds the font.".into());
        }
        if let Some(picture) = [false, true].into_iter().find_map(|scaled| self.shaded_picture(glyph, size, scaled)) { return Ok(picture); }
        self.drawn(glyph, size)
    }

    /// The outline of a glyph as pixels.
    fn drawn(&self, glyph: u16, size: f32) -> Result<GlyphBitmap> {
        let advance = self.advance(glyph, size);
        let wish = self.wish(f64::from(size) / self.units * f64::from(self.file_units));
        let (fitted, dropouts) = if wish.grid || !wish.gray { self.fitted(glyph, size, wish) } else { (None, None) };
        let ink = if wish.gray { raster::Ink::Gray } else { raster::Ink::Plain(dropouts) };
        // Points that a program has moved out of all bounds are of no use.
        let ideal = self.sides(glyph, size);
        let edges = fitted.as_ref().and_then(|outline| outline.edges()).map(|edges| [edges[0], edges[2]]);
        if let Some(bitmap) = fitted.and_then(|outline| raster::draw(outline, [1.0; 2], [0.0; 2], advance, ink).ok()) {
            return Ok(GlyphBitmap { ink: ideal.zip(edges).map(|(ideal, edges)| [ideal, edges]), ..bitmap });
        }
        let hinted = match &*self.outlines {
            Outlines::Cff(table, face) if wish.grid => {
                let regions = self.instance.as_ref().map_or(&[][..], |instance| &instance.regions);
                face.fitted(self.table(table), glyph, regions, f64::from(size) / self.units).ok()
            }
            _ => None,
        };
        let outline = match hinted { Some(outline) => outline, None => self.outline(glyph, &mut Vec::new(), &mut Budget::default())? };
        Ok(GlyphBitmap { ink: ideal.map(|ideal| [ideal; 2]), ..raster::draw(outline, [self.scale(size); 2], [0.0; 2], advance, ink)? })
    }

    /// The left and the right edge of an outline, in pixels from the pen.
    fn sides(&self, glyph: u16, size: f32) -> Option<[f32; 2]> {
        let edges = self.outline_bounds(glyph)?;
        Some([edges[0], edges[2]].map(|edge| (edge * f64::from(size)) as f32)).filter(|sides| sides.iter().all(|side| side.is_finite()))
    }

    /// Letters of all shapes have one width, so that lines have columns.
    pub(crate) fn has_columns(&self) -> bool {
        let [narrow, wide] = ['i', 'M'].map(|character| self.glyph_index(character));
        narrow != 0 && wide != 0 && self.advance_units(narrow) == self.advance_units(wide)
    }

    fn outline(&self, glyph: u16, ancestors: &mut Vec<u16>, budget: &mut Budget) -> Result<Outline> {
        if ancestors.len() >= MAX_DEPTH || ancestors.contains(&glyph) || budget.components == 0 {
            return Err("Composite glyph recursion or component limit exceeded.".into());
        }
        budget.components -= 1;
        if usize::from(glyph) >= self.advances.len() {
            return Err("Composite glyph index exceeds the font.".into());
        }
        if let Outlines::Cff(table, face) = &*self.outlines {
            return face.outline(self.table(table), glyph, self.instance.as_ref().map_or(&[], |instance| &instance.regions));
        }
        let data = self.glyph_data(glyph)?;
        if data.is_empty() {
            return Ok(Outline::default());
        }
        bytes(data, 0, 10)?;
        let count = i16_at(data, 0)?;
        if count >= 0 {
            let mut outline = simple_outline(data, count as usize)?;
            let count = outline.points.len();
            if let Some(changes) = self.glyph_changes(glyph, count, Some(&outline), &mut budget.variations)? {
                // The first point for metrics is where the glyph starts.
                let origin = if ancestors.is_empty() { changes[count][0] } else { 0.0 };
                for (point, change) in outline.points.iter_mut().zip(changes) {
                    (point.x, point.y) = ((f64::from(point.x) + change[0] - origin) as f32, (f64::from(point.y) + change[1]) as f32);
                }
            }
            return Ok(outline);
        }
        if count != -1 {
            return Err("Invalid TrueType contour count.".into());
        }
        ancestors.push(glyph);
        let result = self.composite_outline(data, ancestors, budget);
        ancestors.pop();
        result
    }

    fn composite_outline(
        &self,
        data: &[u8],
        ancestors: &mut Vec<u16>,
        budget: &mut Budget,
    ) -> Result<Outline> {
        let mut result = Outline::default();
        let (parts, _) = composite_parts(data)?;
        let glyph = *ancestors.last().ok_or("Composite glyph without a number.")?;
        let changes = self.glyph_changes(glyph, parts.len(), None, &mut budget.variations)?.unwrap_or_default();
        for (index, part) in parts.iter().enumerate() {
            let (flags, [arg1, arg2], [a, b, c, d]) = (part.flags, part.args, part.matrix);
            let mut child = self.outline(part.glyph, ancestors, budget)?;
            for point in &mut child.points {
                let (x, y) = (point.x, point.y);
                point.x = a * x + c * y;
                point.y = b * x + d * y;
            }
            let change = changes.get(index).map_or([0.0; 2], |change| change.map(|change| change as f32));
            let xy = flags & 2 != 0;
            let (mut dx, mut dy) = if xy {
                (arg1 as f32 + change[0], arg2 as f32 + change[1])
            } else {
                let parent = result
                    .points
                    .get(arg1 as usize)
                    .ok_or("Composite parent anchor is out of range.")?;
                let anchor = child
                    .points
                    .get(arg2 as usize)
                    .ok_or("Composite component anchor is out of range.")?;
                (parent.x - anchor.x, parent.y - anchor.y)
            };
            // An offset with both of its flags, or none, is not scaled.
            if xy && flags & 0x1800 == 0x0800 {
                (dx, dy) = (a * dx + c * dy, b * dx + d * dy);
            }
            if result.points.len() + child.points.len() > MAX_POINTS
                || result.ends.len() + child.ends.len() > MAX_CONTOURS
            {
                return Err("Composite glyph outline exceeds its limit.".into());
            }
            for point in &mut child.points {
                point.x += dx;
                point.y += dy;
                if point.x.abs() > 1_048_576.0 || point.y.abs() > 1_048_576.0 {
                    return Err("Composite glyph coordinate exceeds its limit.".into());
                }
            }
            let offset = result.points.len();
            result
                .ends
                .extend(child.ends.into_iter().map(|end| end + offset));
            result.points.extend(child.points);
        }
        if let Some(origin) = changes.get(parts.len()).filter(|_| ancestors.len() == 1) {
            result.points.iter_mut().for_each(|point| point.x -= origin[0] as f32);
        }
        Ok(result)
    }
}

/// One glyph in a composite one.
#[derive(Debug)]
struct Part { flags: u16, glyph: u16, args: [i32; 2], matrix: [f32; 4] }

/// The parts of a composite glyph, and where its own program is in the data.
fn composite_parts(data: &[u8]) -> Result<(Vec<Part>, std::ops::Range<usize>)> {
    let mut cursor = Cursor::new(data, 10);
    let mut parts = Vec::new();
    loop {
        let (flags, glyph) = (cursor.u16()?, cursor.u16()?);
        if (flags & 0x00c8).count_ones() > 1 { return Err("Invalid composite glyph flags.".into()); }
        // Offsets have a sign, and numbers of points have none.
        let args = match flags & 3 {
            0 => [cursor.u8()?.into(), cursor.u8()?.into()],
            1 => [cursor.u16()?.into(), cursor.u16()?.into()],
            2 => [i32::from(cursor.u8()? as i8), i32::from(cursor.u8()? as i8)],
            _ => [cursor.i16()?.into(), cursor.i16()?.into()],
        };
        let mut matrix = [1.0, 0.0, 0.0, 1.0];
        if flags & 8 != 0 {
            matrix = [cursor.f2dot14()?, 0.0, 0.0, 0.0];
            matrix[3] = matrix[0];
        } else if flags & 0x40 != 0 {
            matrix = [cursor.f2dot14()?, 0.0, 0.0, cursor.f2dot14()?];
        } else if flags & 0x80 != 0 {
            for value in &mut matrix { *value = cursor.f2dot14()?; }
        }
        parts.push(Part { flags, glyph, args, matrix });
        if flags & 0x20 == 0 { break; }
    }
    let count = if parts.iter().any(|part| part.flags & 0x100 != 0) { usize::from(cursor.u16()?) } else { 0 };
    let start = cursor.at;
    cursor.skip(count)?;
    Ok((parts, start..start + count))
}

/// Where the program of a simple glyph is in its data.
fn simple_program(data: &[u8]) -> Result<std::ops::Range<usize>> {
    let start = 12 + 2 * usize::from(u16_at(data, 0)?);
    let count = usize::from(u16_at(data, start - 2)?);
    bytes(data, start, count)?;
    Ok(start..start + count)
}

/// The offsets of the glyphs and the end of the last one.
fn read_loca(loca: &[u8], format: i16, glyph_count: usize, size: usize) -> Result<Vec<u32>> {
    let long = match format {
        0 => false,
        1 => true,
        _ => return Err("Invalid TrueType loca format.".into()),
    };
    bytes(loca, 0, (glyph_count + 1) * if long { 4 } else { 2 })?;
    let mut offsets = Vec::with_capacity(glyph_count + 1);
    for glyph in 0..=glyph_count {
        let offset = if long {
            u32_at(loca, glyph * 4)?
        } else {
            u32::from(u16_at(loca, glyph * 2)?) * 2
        };
        if offset as usize > size || offsets.last().is_some_and(|&last| offset < last) {
            return Err("Invalid TrueType glyph offsets.".into());
        }
        offsets.push(offset);
    }
    Ok(offsets)
}

struct Cursor<'a> {
    data: &'a [u8],
    at: usize,
}
impl<'a> Cursor<'a> {
    fn new(data: &'a [u8], at: usize) -> Self {
        Self { data, at }
    }
    fn skip(&mut self, n: usize) -> Result<()> {
        bytes(self.data, self.at, n)?;
        self.at += n;
        Ok(())
    }
    fn u8(&mut self) -> Result<u8> {
        let value = bytes(self.data, self.at, 1)?[0];
        self.at += 1;
        Ok(value)
    }
    fn u16(&mut self) -> Result<u16> {
        let value = u16_at(self.data, self.at)?;
        self.at += 2;
        Ok(value)
    }
    fn i16(&mut self) -> Result<i16> {
        Ok(self.u16()? as i16)
    }
    fn f2dot14(&mut self) -> Result<f32> {
        Ok(f32::from(self.i16()?) / 16384.0)
    }
}

#[derive(Clone, Copy, Debug)]
struct Point {
    x: f32,
    y: f32,
    on: bool,
}
#[derive(Clone, Default, Debug)]
struct Outline {
    points: Vec<Point>,
    ends: Vec<usize>,
}

impl Outline {
    /// Left, bottom, right and top edges of the curves. Control points can lie
    /// outside of them. Contours are closed, can begin anywhere, and have a
    /// point halfway between two control points.
    fn edges(&self) -> Option<[f32; 4]> {
        let mut edges: Option<[f32; 4]> = None;
        let mut add = |x: f32, y: f32| edges = Some(edges.map_or([x, y, x, y], |[a, b, c, d]| [a.min(x), b.min(y), c.max(x), d.max(y)]));
        let mut start = 0;
        for &end in &self.ends {
            let contour = self.points.get(start..=end)?;
            start = end + 1;
            for (at, point) in contour.iter().enumerate() {
                if point.on { add(point.x, point.y); continue; }
                let beside = |other: usize| {
                    let other = contour[other % contour.len()];
                    if other.on { [other.x, other.y] } else { [(other.x + point.x) / 2.0, (other.y + point.y) / 2.0] }
                };
                let (a, c) = (beside(at + contour.len() - 1), beside(at + 1));
                let turn = |a: f32, b: f32, c: f32| {
                    let t = ((a - b) / (a - 2.0 * b + c)).clamp(0.0, 1.0);
                    if t.is_finite() { (1.0 - t) * (1.0 - t) * a + 2.0 * t * (1.0 - t) * b + t * t * c } else { a }
                };
                // The ends count for a control point next to another one.
                add(a[0], a[1]);
                add(turn(a[0], point.x, c[0]), turn(a[1], point.y, c[1]));
                add(c[0], c[1]);
            }
        }
        edges
    }
}

fn simple_outline(data: &[u8], count: usize) -> Result<Outline> {
    if count > MAX_CONTOURS {
        return Err("Glyph contours exceed their limit.".into());
    }
    if count == 0 {
        return Ok(Outline::default());
    }
    let mut cursor = Cursor::new(data, 10);
    let mut ends = Vec::with_capacity(count);
    for _ in 0..count {
        let end = usize::from(cursor.u16()?);
        if ends.last().is_some_and(|last| end <= *last) {
            return Err("Invalid glyph contour endpoints.".into());
        }
        ends.push(end);
    }
    let n = ends.last().unwrap() + 1;
    if n > MAX_POINTS {
        return Err("Glyph points exceed their limit.".into());
    }
    let instructions = usize::from(cursor.u16()?);
    cursor.skip(instructions)?;
    let mut flags = Vec::with_capacity(n);
    while flags.len() < n {
        let flag = cursor.u8()?;
        if flag & 0x80 != 0 {
            return Err("Invalid TrueType point flags.".into());
        }
        let repeats = if flag & 8 != 0 {
            usize::from(cursor.u8()?) + 1
        } else {
            1
        };
        if flags.len() + repeats > n {
            return Err("Glyph flag repeat exceeds point count.".into());
        }
        flags.extend(std::iter::repeat_n(flag, repeats));
    }
    let mut points = vec![
        Point {
            x: 0.0,
            y: 0.0,
            on: false
        };
        n
    ];
    for (axis, short, same) in [(0, 2, 16), (1, 4, 32)] {
        let mut value = 0i32;
        for (index, &flag) in flags.iter().enumerate() {
            let delta = if flag & short != 0 {
                let delta = i32::from(cursor.u8()?);
                if flag & same != 0 {
                    delta
                } else {
                    -delta
                }
            } else if flag & same != 0 {
                0
            } else {
                i32::from(cursor.i16()?)
            };
            value = value
                .checked_add(delta)
                .ok_or("Glyph coordinate overflow.")?;
            if value.abs() > 1_048_576 {
                return Err("Glyph coordinate exceeds its limit.".into());
            }
            if axis == 0 {
                points[index].x = value as f32;
                points[index].on = flag & 1 != 0;
            } else {
                points[index].y = value as f32;
            }
        }
    }
    Ok(Outline { points, ends })
}

#[cfg(test)]
#[path = "font_tests.rs"]
pub(crate) mod tests;
