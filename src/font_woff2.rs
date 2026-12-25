//! The WOFF 2.0 container and its table transforms. The result is an ordinary
//! font file that the font reader checks again.
//! https://www.w3.org/TR/2024/REC-WOFF2-20240808/
use super::{bytes, checksum, i16_at, is_named, sfnt_search_fields, u16_at, u32_at, Result, MAX_FONT_BYTES, NO_FACE};
use std::borrow::Cow;

const TAGS: &[u8; 252] = b"cmapheadhheahmtxmaxpnameOS/2postcvt fpgmglyflocaprepCFF VORGEBDTEBLCgasphdmxkernLTSHPCLTVDMXvheavmtxBASEGDEFGPOSGSUBEBSCJSTFMATHCBDTCBLCCOLRCPALSVG sbixacntavarbdatblocbslncvarfdscfeatfmtxfvargvarhstyjustlcarmortmorxopbdproptrakZapfSilfGlatGlocFeatSill";
const COLLECTION: u32 = u32::from_be_bytes(*b"ttcf");
const DAMAGED: &str = "Truncated or damaged WOFF2 glyph data.";

/// Bytes that are read from front to back.
struct Stream<'a>(&'a [u8]);

impl<'a> Stream<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(count).ok_or(DAMAGED)?;
        self.0 = tail;
        Ok(head)
    }
    fn u8(&mut self) -> Result<u8> { Ok(self.take(1)?[0]) }
    fn u16(&mut self) -> Result<u16> { u16_at(self.take(2)?, 0) }
    fn i16(&mut self) -> Result<i16> { i16_at(self.take(2)?, 0) }
    fn u32(&mut self) -> Result<u32> { u32_at(self.take(4)?, 0) }
    /// 255UInt16. Section 3.1.
    fn short(&mut self) -> Result<usize> {
        Ok(match self.u8()? {
            253 => usize::from(self.u16()?),
            254 => usize::from(self.u8()?) + 506,
            255 => usize::from(self.u8()?) + 253,
            value => usize::from(value),
        })
    }
    /// UIntBase128. Section 3.1.
    fn long(&mut self) -> Result<usize> {
        let mut value = 0u32;
        for at in 0..5 {
            let byte = self.u8()?;
            if at == 0 && byte == 0x80 || value >> 25 != 0 { break; }
            value = value << 7 | u32::from(byte & 127);
            if byte < 128 { return Ok(value as usize); }
        }
        Err("Invalid number in a WOFF2 directory.".into())
    }
}

#[derive(Clone, Copy)]
struct Entry {
    tag: [u8; 4],
    /// The size in the font, which is only a hint for a transformed table.
    original: usize,
    /// The place in the decompressed data.
    start: usize,
    length: usize,
    transformed: bool,
}

/// The font file inside of WOFF2 data. A collection gives the font with a
/// PostScript name, or its first one.
pub(super) fn decode(data: &[u8], name: Option<&str>) -> Result<Vec<u8>> {
    let header = bytes(data, 0, 48).map_err(|_| "Truncated WOFF2 header.")?;
    let flavor = u32_at(header, 4)?;
    // The reserved field and the size of the font file are not checked.
    if u32_at(header, 8)? as usize != data.len() { return Err("Invalid WOFF2 length.".into()); }
    let count = u16_at(header, 12)?;
    if count == 0 { return Err("WOFF2 table directory is empty.".into()); }
    let mut directory = Stream(&data[48..]);
    let mut size = 0usize;
    let entries = (0..count).map(|_| {
        let entry = entry(&mut directory, size)?;
        size = size.checked_add(entry.length).filter(|size| *size <= MAX_FONT_BYTES).ok_or("WOFF2 decoded size exceeds the 16 MiB limit.")?;
        Ok(entry)
    }).collect::<Result<Vec<_>>>()?;
    let faces = if flavor == COLLECTION { collection(&mut directory, entries.len())? } else { vec![(flavor, (0..entries.len()).collect())] };
    for (_, tables) in &faces { paired(&entries, tables, flavor == COLLECTION)?; }
    let start = data.len() - directory.0.len();
    let packed = bytes(data, start, u32_at(header, 20)? as usize)?;
    other_blocks(data, start + packed.len())?;
    let plain = crate::brotli::decode(packed, size, &|| Ok(()))?;
    let named = |tables: &[usize], name| tables.iter().map(|&at| entries[at]).find(|entry| &entry.tag == b"name")
        .is_some_and(|entry| is_named(&plain[entry.start..entry.start + entry.length], name));
    let (flavor, tables) = match name.filter(|_| flavor == COLLECTION) {
        Some(name) => faces.iter().find(|(_, tables)| named(tables, name)).ok_or(NO_FACE)?,
        None => &faces[0],
    };
    let tables = tables.iter().map(|&at| entries[at]).collect::<Vec<_>>();
    assemble(*flavor, restore(&plain, &tables)?)
}

/// One entry of the table directory. Section 4.1.
fn entry(directory: &mut Stream<'_>, start: usize) -> Result<Entry> {
    let flags = directory.u8()?;
    let known = usize::from(flags & 63);
    let tag = if known == 63 { directory.take(4)? } else { &TAGS[4 * known..4 * known + 4] };
    let tag: [u8; 4] = tag.try_into().unwrap();
    let original = directory.long()?;
    let transformed = match (&tag, flags >> 6) {
        (b"glyf" | b"loca", 0) | (b"hmtx", 1) => true,
        (b"glyf" | b"loca", 3) => false,
        (b"glyf" | b"loca", _) | (_, 1..) => return Err("Unknown WOFF2 table transform.".into()),
        _ => false,
    };
    let length = if transformed { directory.long()? } else { original };
    if transformed && &tag == b"loca" && length != 0 { return Err("Transformed WOFF2 loca table is not empty.".into()); }
    Ok(Entry { tag, original, start, length, transformed })
}

/// The fonts of a collection with the numbers of their tables. Section 4.2.
fn collection(directory: &mut Stream<'_>, entries: usize) -> Result<Vec<(u32, Vec<usize>)>> {
    if !matches!(directory.u32()?, 0x0001_0000 | 0x0002_0000) { return Err("Unknown version of a WOFF2 collection.".into()); }
    let count = directory.short()?;
    if count == 0 { return Err("WOFF2 collection is empty.".into()); }
    (0..count).map(|_| {
        let count = directory.short()?;
        let flavor = directory.u32()?;
        let tables = (0..count).map(|_| directory.short()).collect::<Result<Vec<_>>>()?;
        if tables.is_empty() || tables.iter().any(|at| *at >= entries) { return Err("Invalid table number in a WOFF2 collection.".into()); }
        Ok((flavor, tables))
    }).collect()
}

/// Whether each table is there once and the outlines have their own offsets.
fn paired(entries: &[Entry], tables: &[usize], adjacent: bool) -> Result<()> {
    let mut tags = tables.iter().map(|&at| entries[at].tag).collect::<Vec<_>>();
    tags.sort_unstable();
    if tags.windows(2).any(|pair| pair[0] == pair[1]) { return Err("Duplicate WOFF2 table.".into()); }
    let find = |tag: &[u8; 4]| tables.iter().copied().find(|&at| &entries[at].tag == tag);
    match (find(b"glyf"), find(b"loca")) {
        (None, None) => Ok(()),
        (Some(glyf), Some(loca)) if entries[glyf].transformed == entries[loca].transformed
            && (if adjacent { loca == glyf + 1 } else { loca > glyf }) => Ok(()),
        _ => Err("WOFF2 glyf and loca tables do not belong together.".into()),
    }
}

/// The metadata and private blocks follow the font data. Only their places
/// matter, because nothing reads them.
fn other_blocks(data: &[u8], mut end: usize) -> Result<()> {
    for (offset, length) in [(28, 32), (40, 44)] {
        let (offset, length) = (u32_at(data, offset)? as usize, u32_at(data, length)? as usize);
        if offset == 0 && length == 0 { continue; }
        if length == 0 || !offset.is_multiple_of(4) || offset < end { return Err("Invalid optional WOFF2 block.".into()); }
        bytes(data, offset, length)?;
        end = offset + length;
    }
    Ok(())
}

type Tables<'a> = Vec<([u8; 4], Cow<'a, [u8]>)>;

/// Undo the transforms of the tables of one font.
fn restore<'a>(plain: &'a [u8], entries: &[Entry]) -> Result<Tables<'a>> {
    let find = |tag: &[u8; 4]| entries.iter().find(|entry| &entry.tag == tag);
    let raw = |entry: &Entry| &plain[entry.start..entry.start + entry.length];
    let mut outlines = None;
    if let (Some(glyf), Some(loca)) = (find(b"glyf"), find(b"loca")) {
        if glyf.transformed { outlines = Some(glyphs(raw(glyf), loca.original)?); }
    }
    let mut metrics = None;
    if let Some(entry) = find(b"hmtx").filter(|entry| entry.transformed) {
        let (Some(hhea), Some(glyf), Some(loca)) = (find(b"hhea"), find(b"glyf"), find(b"loca")) else {
            return Err("Transformed WOFF2 metrics need the outlines of the font.".into());
        };
        let long = match &outlines {
            Some((_, _, long)) => *long,
            None => i16_at(raw(find(b"head").ok_or("Missing WOFF2 head table.")?), 50)? != 0,
        };
        let (glyf, loca) = match &outlines { Some((glyf, loca, _)) => (&glyf[..], &loca[..]), None => (raw(glyf), raw(loca)) };
        metrics = Some(bearings(raw(entry), usize::from(u16_at(raw(hhea), 34)?), glyf, loca, long)?);
    }
    let mut tables = Vec::with_capacity(entries.len());
    for entry in entries {
        let table = match (&entry.tag, &mut outlines) {
            (b"glyf", Some((glyf, _, _))) => Cow::Owned(std::mem::take(glyf)),
            (b"loca", Some((_, loca, _))) => Cow::Owned(std::mem::take(loca)),
            (b"hmtx", _) if metrics.is_some() => Cow::Owned(metrics.take().unwrap()),
            _ => Cow::Borrowed(raw(entry)),
        };
        tables.push((entry.tag, table));
    }
    Ok(tables)
}

/// The glyf and loca tables, and whether the offsets take four bytes.
/// Section 5.1.
fn glyphs(data: &[u8], loca_size: usize) -> Result<(Vec<u8>, Vec<u8>, bool)> {
    let mut data = Stream(data);
    data.u16()?;
    let options = data.u16()?;
    let count = usize::from(data.u16()?);
    let long = match data.u16()? { 0 => false, 1 => true, _ => return Err("Invalid WOFF2 glyph offsets.".into()) };
    if loca_size != (count + 1) * if long { 4 } else { 2 } { return Err("WOFF2 loca size does not match its glyphs.".into()); }
    let mut sizes = [0; 7];
    for size in &mut sizes { *size = data.u32()? as usize; }
    let [contours, points, flags, coordinates, composites, boxes, instructions] = sizes;
    let mut streams = [contours, points, flags, coordinates, composites].map(|size| data.take(size)).into_iter();
    let mut next = || Ok::<_, String>(Stream(streams.next().unwrap()?));
    let (mut contours, mut points, mut flags, mut coordinates, mut composites) = (next()?, next()?, next()?, next()?, next()?);
    let mut boxes = Stream(data.take(boxes)?);
    let boxed = boxes.take(count.div_ceil(32) * 4)?;
    let mut instructions = Stream(data.take(instructions)?);
    let overlaps = if options & 1 != 0 { Some(data.take(count.div_ceil(8))?) } else { None };
    let bit = |map: &[u8], glyph: usize| map[glyph / 8] >> (7 - glyph % 8) & 1 != 0;
    let mut glyf = Vec::new();
    let mut loca = Vec::new();
    loca.try_reserve_exact(loca_size).map_err(|_| "Cannot allocate WOFF2 glyph offsets.")?;
    for glyph in 0..count {
        offset(&mut loca, glyf.len(), long)?;
        let start = glyf.len();
        let kind = contours.i16()?;
        let explicit = bit(boxed, glyph);
        if kind == 0 {
            if explicit { return Err("An empty WOFF2 glyph has a bounding box.".into()); }
            continue;
        }
        if kind < -1 || kind == -1 && !explicit { return Err("Invalid WOFF2 glyph.".into()); }
        glyf.extend(kind.to_be_bytes());
        glyf.extend(if explicit { boxes.take(8)? } else { &[0; 8] });
        if kind == -1 {
            if composite(&mut composites, &mut glyf)? {
                let size = coordinates.short()?;
                glyf.extend((size as u16).to_be_bytes());
                glyf.extend(instructions.take(size)?);
            }
        } else {
            let mut total = 0;
            for _ in 0..kind {
                total += points.short()?;
                // A contour without points cannot be told from its neighbor.
                if total == 0 || total > 65_536 { return Err(DAMAGED.into()); }
                glyf.extend(((total - 1) as u16).to_be_bytes());
            }
            let (outline, edges) = outline(flags.take(total)?, &mut coordinates, overlaps.is_some_and(|map| bit(map, glyph)))?;
            if !explicit { for (at, edge) in edges.into_iter().enumerate() { glyf[start + 2 + 2 * at..][..2].copy_from_slice(&edge.to_be_bytes()); } }
            let size = coordinates.short()?;
            glyf.extend((size as u16).to_be_bytes());
            glyf.extend(instructions.take(size)?);
            glyf.extend(outline);
        }
        let align = if long { 4 } else { 2 };
        glyf.resize(glyf.len().next_multiple_of(align), 0);
        if glyf.len() > MAX_FONT_BYTES { return Err("WOFF2 decoded size exceeds the 16 MiB limit.".into()); }
    }
    offset(&mut loca, glyf.len(), long)?;
    if [contours, points, flags, coordinates, composites, boxes, instructions, data].iter().any(|stream| !stream.0.is_empty()) {
        return Err("WOFF2 glyph data has bytes that no glyph uses.".into());
    }
    Ok((glyf, loca, long))
}

fn offset(loca: &mut Vec<u8>, at: usize, long: bool) -> Result<()> {
    if long {
        loca.extend((at as u32).to_be_bytes());
    } else {
        loca.extend(u16::try_from(at / 2).map_err(|_| "WOFF2 glyphs are too large for their offsets.")?.to_be_bytes());
    }
    Ok(())
}

/// Copy the parts of a composite glyph. Returns whether instructions follow.
fn composite(source: &mut Stream<'_>, glyf: &mut Vec<u8>) -> Result<bool> {
    let mut instructions = false;
    loop {
        let flags = source.u16()?;
        glyf.extend(flags.to_be_bytes());
        let arguments = if flags & 1 != 0 { 4 } else { 2 };
        let scale = if flags & 0x08 != 0 { 2 } else if flags & 0x40 != 0 { 4 } else if flags & 0x80 != 0 { 8 } else { 0 };
        glyf.extend(source.take(2 + arguments + scale)?);
        instructions |= flags & 0x100 != 0;
        if flags & 0x20 == 0 { return Ok(instructions); }
    }
}

/// The step from one point to the next. Section 5.2.
fn step(flag: u8, source: &mut Stream<'_>) -> Result<(i32, i32)> {
    let flag = i32::from(flag & 127);
    let x_sign = if flag & 1 != 0 { 1 } else { -1 };
    let y_sign = if flag & 2 != 0 { 1 } else { -1 };
    let mut byte = || source.u8().map(i32::from);
    Ok(match flag {
        0..=9 => (0, x_sign * ((flag >> 1 << 8) + byte()?)),
        10..=19 => (x_sign * (((flag - 10) >> 1 << 8) + byte()?), 0),
        20..=83 => {
            let (at, both) = (flag - 20, byte()?);
            (x_sign * (1 + (at & 0x30) + (both >> 4)), y_sign * (1 + ((at & 0x0c) << 2) + (both & 15)))
        }
        84..=119 => {
            let at = flag - 84;
            (x_sign * (1 + (at / 12 << 8) + byte()?), y_sign * (1 + (at % 12 >> 2 << 8) + byte()?))
        }
        120..=123 => {
            let (first, middle, last) = (byte()?, byte()?, byte()?);
            (x_sign * ((first << 4) + (middle >> 4)), y_sign * (((middle & 15) << 8) + last))
        }
        _ => (x_sign * ((byte()? << 8) + byte()?), y_sign * ((byte()? << 8) + byte()?)),
    })
}

/// The flags and coordinates of a simple glyph in the form of the glyf table,
/// and the left, bottom, right and top edges of its points.
fn outline(flags: &[u8], source: &mut Stream<'_>, overlap: bool) -> Result<(Vec<u8>, [i16; 4])> {
    let (mut out, mut xs, mut ys) = (Vec::with_capacity(3 * flags.len()), Vec::new(), Vec::new());
    let (mut x, mut y) = (0i32, 0i32);
    let mut edges = [i16::MAX, i16::MAX, i16::MIN, i16::MIN];
    let mut last = None;
    for (at, &flag) in flags.iter().enumerate() {
        let (dx, dy) = step(flag, source)?;
        (x, y) = (x + dx, y + dy);
        let (Ok(left), Ok(bottom)) = (i16::try_from(x), i16::try_from(y)) else { return Err("A WOFF2 point is out of range.".into()); };
        edges = [edges[0].min(left), edges[1].min(bottom), edges[2].max(left), edges[3].max(bottom)];
        let mut bits = u8::from(flag < 128) | if overlap && at == 0 { 0x40 } else { 0 };
        for (delta, bytes, short, same) in [(dx, &mut xs, 2, 0x10), (dy, &mut ys, 4, 0x20)] {
            match delta {
                0 => bits |= same,
                -255..=255 => {
                    bits |= short | if delta > 0 { same } else { 0 };
                    bytes.push(delta.unsigned_abs() as u8);
                }
                _ => bytes.extend(i16::try_from(delta).map_err(|_| "A WOFF2 point is out of range.")?.to_be_bytes()),
            }
        }
        // A flag that repeats has a count behind it.
        match &mut last {
            Some((value, 0)) if *value == bits => {
                *out.last_mut().unwrap() |= 8;
                out.push(1);
                last = Some((bits, 1));
            }
            Some((value, count @ 1..=254)) if *value == bits => {
                *count += 1;
                *out.last_mut().unwrap() = *count;
            }
            _ => {
                out.push(bits);
                last = Some((bits, 0));
            }
        }
    }
    out.extend(xs);
    out.extend(ys);
    Ok((out, edges))
}

/// The hmtx table, with side bearings from the outlines. Section 5.4.
fn bearings(data: &[u8], metrics: usize, glyf: &[u8], loca: &[u8], long: bool) -> Result<Vec<u8>> {
    let count = (loca.len() / if long { 4 } else { 2 }).saturating_sub(1);
    let mut data = Stream(data);
    let flags = data.u8()?;
    if flags == 0 || flags > 3 || metrics == 0 || metrics > count { return Err("Invalid WOFF2 metrics transform.".into()); }
    let mut widths = Stream(data.take(2 * metrics)?);
    let mut kept = |omitted: bool, count: usize| Ok::<_, String>(if omitted { None } else { Some(Stream(data.take(2 * count)?)) });
    let mut first = kept(flags & 1 != 0, metrics)?;
    let mut rest = kept(flags & 2 != 0, count - metrics)?;
    if !data.0.is_empty() { return Err("WOFF2 metrics have the wrong size.".into()); }
    let place = |glyph: usize| if long { u32_at(loca, 4 * glyph).map(|at| at as usize) } else { u16_at(loca, 2 * glyph).map(|at| 2 * usize::from(at)) };
    let mut out = Vec::with_capacity(2 * (metrics + count));
    for glyph in 0..count {
        if glyph < metrics { out.extend(widths.take(2)?); }
        let bearing = match if glyph < metrics { &mut first } else { &mut rest } {
            Some(values) => values.i16()?,
            None if place(glyph)? == place(glyph + 1)? => 0,
            None => i16_at(glyf, place(glyph)? + 2)?,
        };
        out.extend(bearing.to_be_bytes());
    }
    Ok(out)
}

/// Write a font file with a sorted directory and new checksums.
fn assemble(flavor: u32, mut tables: Tables<'_>) -> Result<Vec<u8>> {
    tables.sort_unstable_by_key(|(tag, _)| *tag);
    let count = u16::try_from(tables.len()).map_err(|_| "Too many WOFF2 tables.")?;
    let fields = sfnt_search_fields(count)?;
    let directory = 12 + 16 * tables.len();
    let size = tables.iter().fold(directory, |size, (_, table)| size + table.len().next_multiple_of(4));
    if size > MAX_FONT_BYTES { return Err("WOFF2 decoded size exceeds the 16 MiB limit.".into()); }
    let mut out = Vec::new();
    out.try_reserve_exact(size).map_err(|_| "Cannot allocate decoded WOFF2 font.")?;
    out.extend(flavor.to_be_bytes());
    for field in [count, fields[0], fields[1], fields[2]] { out.extend(field.to_be_bytes()); }
    out.resize(directory, 0);
    let mut head = None;
    for (at, (tag, table)) in tables.iter().enumerate() {
        let start = out.len();
        out.extend_from_slice(table);
        if tag == b"head" {
            if table.len() < 12 { return Err("Truncated WOFF2 head table.".into()); }
            out[start + 8..start + 12].fill(0);
            head = Some(start);
        }
        out.resize(out.len().next_multiple_of(4), 0);
        let sum = checksum(table, tag == b"head");
        let record = &mut out[12 + 16 * at..][..16];
        record[..4].copy_from_slice(tag);
        for (slot, value) in [sum, start as u32, table.len() as u32].into_iter().enumerate() {
            record[4 + 4 * slot..][..4].copy_from_slice(&value.to_be_bytes());
        }
    }
    if let Some(head) = head {
        let sum = 0xb1b0_afbau32.wrapping_sub(checksum(&out, false));
        out[head + 8..head + 12].copy_from_slice(&sum.to_be_bytes());
    }
    Ok(out)
}

#[cfg(test)]
#[path = "font_woff2_tests.rs"]
pub(super) mod tests;
