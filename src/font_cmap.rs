//! Character maps of a font: the `cmap` table of OpenType 1.9.1.
//! https://learn.microsoft.com/en-us/typography/opentype/spec/cmap
//!
//! One Unicode map serves the whole font. Maps for the character sets of old
//! systems are not used, because their codes are not Unicode.
use super::{bytes, u16_at, u32_at, Result, Table};

#[derive(Debug)]
pub(super) struct Cmap {
    base: Base,
    /// Where the glyphs for variation sequences are, format 14.
    variants: Option<Table>,
}

/// The ranges are those of the font file. Parsing has checked them.
#[derive(Debug)]
enum Base {
    /// Format 2, with the whole table.
    Mixed(Table),
    /// Format 4.
    Segments(Vec<Segment>),
    /// Formats 0, 6 and 10: the glyphs of consecutive characters.
    Run { first: u32, wide: bool, glyphs: Table },
    /// Formats 8, 12 and 13.
    Groups { records: Table, kind: Kind },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Consecutive,
    /// Every character of a group has the same glyph.
    Same,
    /// Format 8. The bits of the 16-bit units that start a longer code are here.
    Marked(usize),
}

#[derive(Debug)]
struct Segment {
    start: u16,
    end: u16,
    delta: u16,
    glyphs: Option<Vec<u16>>,
}

#[derive(Debug)]
struct Group {
    start: u32,
    end: u32,
    glyph: u32,
}

impl Group {
    fn read(record: &[u8; 12]) -> Self {
        let word = |at: usize| u32::from_be_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]]);
        Self { start: word(0), end: word(4), glyph: word(8) }
    }
}

fn u24_at(data: &[u8], at: usize) -> Result<u32> {
    let value = bytes(data, at, 3)?;
    Ok(u32::from_be_bytes([0, value[0], value[1], value[2]]))
}

/// How well a format covers Unicode. Format 13 is for fonts of last resort.
fn rank(format: u16) -> Option<u8> {
    [13, 0, 2, 6, 4, 8, 10, 12].iter().position(|known| *known == format).map(|at| at as u8)
}

/// Damaged maps that are passed over before the font counts as damaged.
const MAX_DAMAGED: usize = 16;

/// Reads the table, which starts at this place of the font file.
pub(super) fn read(data: &[u8], source_start: usize) -> Result<Cmap> {
    // A later version of the table only adds to it.
    u16_at(data, 0)?;
    let count = usize::from(u16_at(data, 2)?);
    if count == 0 {
        return Err("Invalid cmap encoding count.".into());
    }
    let (records, _) = bytes(data, 4, count * 8)?.as_chunks::<8>();
    // Each pass takes the best map below the one that was damaged, so that
    // nothing is allocated for the records.
    let mut below = None;
    let mut damage = None;
    let mut tries = 0;
    let base = loop {
        let mut best = None;
        for record in records {
            let (platform, encoding) = (u16_at(record, 0)?, u16_at(record, 2)?);
            let offset = u32_at(record, 4)? as usize;
            if platform != 0 && !(platform == 3 && matches!(encoding, 1 | 10)) { continue; }
            let format = match u16_at(data, offset) {
                Ok(format) => format,
                Err(error) => {
                    damage.get_or_insert(error);
                    continue;
                }
            };
            let Some(rank) = rank(format) else { continue };
            let current = (rank, platform == 0, offset);
            if below.is_none_or(|below| current < below) && best.is_none_or(|best| current > best) {
                best = Some(current);
            }
        }
        let Some((_, _, offset)) = best else {
            return Err(damage.unwrap_or_else(|| "No supported Unicode cmap.".into()));
        };
        match read_base(data, offset, source_start) {
            Ok(base) => break base,
            Err(error) => {
                damage.get_or_insert(error);
                below = best;
                tries += 1;
                if tries == MAX_DAMAGED { return Err("The font has too many damaged cmap subtables.".into()); }
            }
        }
    };
    let variants = records.iter().find(|record| record.starts_with(&[0, 0, 0, 5]))
        .and_then(|record| read_variants(data, u32_at(record, 4).ok()? as usize, source_start).ok());
    Ok(Cmap { base, variants })
}

fn read_base(data: &[u8], offset: usize, source_start: usize) -> Result<Base> {
    let format = u16_at(data, offset)?;
    let wide = format >= 8;
    let len = if wide { u32_at(data, offset + 4)? as usize } else { usize::from(u16_at(data, offset + 2)?) };
    let table = bytes(data, offset, len)?;
    let place = |at: usize, len: usize| -> Result<Table> {
        bytes(table, at, len)?;
        let start = source_start.checked_add(offset).and_then(|start| start.checked_add(at)).ok_or("Font offset overflow.")?;
        Ok(Table { start, len })
    };
    match format {
        0 => Ok(Base::Run { first: 0, wide: false, glyphs: place(6, 256)? }),
        2 => {
            for lead in 0..256 {
                let key = usize::from(u16_at(table, 6 + 2 * lead)?);
                if !key.is_multiple_of(8) { return Err("Invalid cmap format 2 key.".into()); }
                let header = 518 + key;
                let (first, count) = (u16_at(table, header)?, u16_at(table, header + 2)?);
                if u32::from(first) + u32::from(count) > 256 { return Err("Invalid cmap format 2 range.".into()); }
                bytes(table, header + 6 + usize::from(u16_at(table, header + 6)?), 2 * usize::from(count))?;
            }
            Ok(Base::Mixed(place(0, len)?))
        }
        4 => read_segments(table),
        6 | 10 => {
            let (first, count, at, limit) = if wide {
                (u32_at(table, 12)?, u32_at(table, 16)?, 20, 0x11_0000)
            } else {
                (u16_at(table, 6)?.into(), u16_at(table, 8)?.into(), 10, 0x1_0000)
            };
            if first.checked_add(count).is_none_or(|end| end > limit) {
                return Err(format!("Invalid cmap format {format} range."));
            }
            Ok(Base::Run { first, wide: true, glyphs: place(at, 2 * count as usize)? })
        }
        8 | 12 | 13 => {
            let at = if format == 8 { 12 + 8192 } else { 12 };
            let count = u32_at(table, at)? as usize;
            if u16_at(table, 2)? != 0 {
                return Err(format!("Invalid cmap format {format} groups."));
            }
            let records = place(at + 4, count.checked_mul(12).ok_or("Font offset overflow.")?)?;
            let mut previous_end = None;
            for record in bytes(table, at + 4, records.len)?.as_chunks::<12>().0 {
                let group = Group::read(record);
                let steps = if format == 13 { 0 } else { group.end.wrapping_sub(group.start) };
                if group.start > group.end
                    || group.end > 0x10ffff
                    || group.glyph.checked_add(steps).is_none_or(|last| last > 0xffff)
                    || previous_end.is_some_and(|end| end >= group.start)
                {
                    return Err(format!("Invalid cmap format {format} range."));
                }
                previous_end = Some(group.end);
            }
            let kind = match format {
                8 => Kind::Marked(place(12, 8192)?.start),
                13 => Kind::Same,
                _ => Kind::Consecutive,
            };
            Ok(Base::Groups { records, kind })
        }
        _ => Err("No supported Unicode cmap.".into()),
    }
}

fn read_segments(table: &[u8]) -> Result<Base> {
    let doubled = usize::from(u16_at(table, 6)?);
    if doubled == 0 || !doubled.is_multiple_of(2) {
        return Err("Invalid cmap segment count.".into());
    }
    let count = doubled / 2;
    bytes(table, 0, 16 + count * 8)?;
    if u16_at(table, 14 + count * 2)? != 0 {
        return Err("Invalid cmap reserved padding.".into());
    }
    let mut segments: Vec<Segment> = Vec::with_capacity(count);
    for index in 0..count {
        let end = u16_at(table, 14 + index * 2)?;
        let start = u16_at(table, 16 + count * 2 + index * 2)?;
        let delta = u16_at(table, 16 + count * 4 + index * 2)?;
        let range_at = 16 + count * 6 + index * 2;
        let range = usize::from(u16_at(table, range_at)?);
        if start > end || !range.is_multiple_of(2) || segments.last().is_some_and(|last| last.end >= start) {
            return Err("Invalid cmap format 4 segment.".into());
        }
        let glyphs = if range == 0 {
            None
        } else {
            let start_at = range_at + range;
            if start_at < 16 + count * 8 {
                return Err("cmap glyph array overlaps its header.".into());
            }
            let glyphs = bytes(table, start_at, 2 * (usize::from(end - start) + 1))?;
            Some(glyphs.as_chunks::<2>().0.iter().map(|glyph| u16::from_be_bytes(*glyph)).collect())
        };
        segments.push(Segment { start, end, delta, glyphs });
    }
    if segments.last().is_none_or(|segment| segment.end != 0xffff) {
        return Err("Missing cmap terminal segment.".into());
    }
    Ok(Base::Segments(segments))
}

/// A damaged table for sequences leaves the map of single characters usable.
fn read_variants(data: &[u8], offset: usize, source_start: usize) -> Result<Table> {
    if u16_at(data, offset)? != 14 { return Err("Invalid cmap format for sequences.".into()); }
    let len = u32_at(data, offset + 2)? as usize;
    let table = bytes(data, offset, len)?;
    bytes(table, 10, (u32_at(table, 6)? as usize).checked_mul(11).ok_or("Font offset overflow.")?)?;
    Ok(Table { start: source_start.checked_add(offset).ok_or("Font offset overflow.")?, len })
}

/// The last of `count` records of this size that starts at or below `code`.
fn last_record(table: &[u8], at: usize, count: usize, size: usize, code: u32) -> Option<&[u8]> {
    let records = bytes(table, at, count.checked_mul(size)?).ok()?;
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = low + (high - low) / 2;
        if u24_at(records, middle * size).ok()? <= code { low = middle + 1 } else { high = middle }
    }
    bytes(records, low.checked_sub(1)? * size, size).ok()
}

impl Cmap {
    /// The glyph of a character, or 0. It can lie beyond the last glyph.
    pub(super) fn glyph(&self, source: &[u8], code: u32) -> u32 {
        let part = |table: &Table| &source[table.start..table.start + table.len];
        let found = match &self.base {
            Base::Groups { records, kind } => {
                let (records, _) = part(records).as_chunks::<12>();
                let index = records.partition_point(|record| Group::read(record).end < code);
                let marked = |bits: usize, unit: u32| source[bits + unit as usize / 8] & (0x80 >> (unit % 8)) != 0;
                records.get(index).map(Group::read).filter(|group| group.start <= code).and_then(|group| match kind {
                    Kind::Consecutive => Some(group.glyph + code - group.start),
                    Kind::Same => Some(group.glyph),
                    Kind::Marked(bits) => {
                        let long = code > 0xffff;
                        (marked(*bits, if long { code >> 16 } else { code }) == long).then_some(group.glyph + code - group.start)
                    }
                })
            }
            Base::Segments(segments) => u16::try_from(code).ok().and_then(|code| {
                let segment = segments.get(segments.partition_point(|segment| segment.end < code))?;
                let step = usize::from(code.checked_sub(segment.start)?);
                let glyph = match &segment.glyphs {
                    Some(glyphs) => Some(glyphs[step]).filter(|glyph| *glyph != 0)?,
                    None => code,
                };
                Some(glyph.wrapping_add(segment.delta).into())
            }),
            Base::Run { first, wide, glyphs } => code.checked_sub(*first).and_then(|step| {
                let glyphs = part(glyphs);
                if *wide { u16_at(glyphs, 2 * step as usize).ok().map(u32::from) } else { glyphs.get(step as usize).map(|glyph| u32::from(*glyph)) }
            }),
            Base::Mixed(table) => mixed(part(table), code),
        };
        found.unwrap_or(0)
    }

    /// The glyph of a character with a variation selector. Nothing means that
    /// the font does not know the sequence.
    pub(super) fn variant(&self, source: &[u8], code: u32, selector: u32) -> Option<u32> {
        let place = self.variants.as_ref()?;
        let table = &source[place.start..place.start + place.len];
        let record = last_record(table, 10, u32_at(table, 6).ok()? as usize, 11, selector).filter(|record| u24_at(record, 0) == Ok(selector))?;
        let part = |at: usize, size: usize| {
            let offset = u32_at(record, at).ok().filter(|offset| *offset != 0)? as usize;
            last_record(table, offset.checked_add(4)?, u32_at(table, offset).ok()? as usize, size, code)
        };
        // The font's usual glyph is the right one for these.
        if part(3, 4).is_some_and(|range| u24_at(range, 0).is_ok_and(|first| code - first <= range[3].into())) {
            return Some(self.glyph(source, code));
        }
        let own = part(7, 5).filter(|own| u24_at(own, 0) == Ok(code))?;
        u16_at(own, 3).ok().map(u32::from)
    }
}

/// The character map of a font that has not been read itself.
#[derive(Debug)]
pub(crate) struct Map { cmap: Cmap, table: Vec<u8> }

impl Map {
    /// The map of a font by its number in the file. `part` gives bytes of the
    /// file by their place and count.
    pub(crate) fn read(part: &dyn Fn(u64, usize) -> Option<Vec<u8>>, index: usize) -> Option<Self> {
        const MOST: usize = 4 * 1024 * 1024;
        let number = |at: u64| part(at, 4).and_then(|word| u32_at(&word, 0).ok());
        let start = if part(0, 4)? == b"ttcf" {
            if index >= number(8)? as usize { return None; }
            number(12 + 4 * index as u64)?.into()
        } else if index == 0 { 0 } else { return None };
        let count = u16_at(&part(start, 6)?, 4).ok()?;
        let tables = part(start + 12, 16 * usize::from(count))?;
        let own = tables.as_chunks::<16>().0.iter().find(|table| table.starts_with(b"cmap"))?;
        let (at, len) = (u32_at(own, 8).ok()?, u32_at(own, 12).ok()? as usize);
        let table = part(at.into(), Some(len).filter(|len| *len <= MOST)?)?;
        Some(Self { cmap: read(&table, 0).ok()?, table })
    }

    pub(crate) fn has(&self, character: char) -> bool { self.cmap.glyph(&self.table, character as u32) != 0 }
}

/// Format 2: one byte, or two where the first byte has a header of its own.
fn mixed(table: &[u8], code: u32) -> Option<u32> {
    let [0, 0, lead, last] = code.to_be_bytes() else { return None };
    let key = |byte: u8| u16_at(table, 6 + 2 * usize::from(byte)).ok().map(usize::from);
    let header = 518 + if lead == 0 { key(last).filter(|key| *key == 0)? } else { key(lead).filter(|key| *key != 0)? };
    let step = u16::from(last).checked_sub(u16_at(table, header).ok()?)?;
    if step >= u16_at(table, header + 2).ok()? { return None; }
    let glyphs = header + 6 + usize::from(u16_at(table, header + 6).ok()?);
    let glyph = u16_at(table, glyphs + 2 * usize::from(step)).ok().filter(|glyph| *glyph != 0)?;
    Some(glyph.wrapping_add(u16_at(table, header + 4).ok()?).into())
}

#[cfg(test)]
#[path = "font_cmap_tests.rs"]
pub(super) mod tests;
