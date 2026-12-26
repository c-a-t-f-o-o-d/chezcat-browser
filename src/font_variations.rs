//! Variable fonts: `fvar`, `avar`, `gvar`, `HVAR` and `MVAR` of OpenType 1.9.1.
//! https://learn.microsoft.com/en-us/typography/opentype/spec/otvaroverview
//!
//! An instance has a value for each axis of the font. Its outlines and metrics
//! are the default ones and a sum of deltas, each scaled by how near the
//! instance is to the region of the delta.
use super::{bytes, i16_at, u16_at, u32_at, Outline, Result};

/// Points that the deltas of one glyph may touch, over all of its regions.
pub(super) const MAX_WORK: usize = 1 << 22;
/// The same for the advances of all glyphs, when only `gvar` has them.
pub(super) const MAX_ADVANCE_WORK: usize = 1 << 26;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Axis {
    pub(super) tag: [u8; 4],
    /// Lowest, default and highest value, as numbers of 16.16 bits.
    range: [i32; 3],
    /// From and to normalized values of 2.14 bits.
    map: Vec<[i16; 2]>,
}

fn fixed(value: f64) -> i32 { (value * 65536.0).round().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32 }

/// A quotient of 16.16 bits, rounded to the nearest one.
fn ratio(above: i64, below: i64) -> i64 {
    let half = below / 2;
    ((above << 16) + if above < 0 { -half } else { half }) / below
}

/// The axes of the font. A font without any is not variable.
pub(super) fn axes(fvar: &[u8], avar: Option<&[u8]>) -> Result<Vec<Axis>> {
    if u16_at(fvar, 0)? != 1 { return Ok(Vec::new()); }
    let (start, count, size) = (usize::from(u16_at(fvar, 4)?), usize::from(u16_at(fvar, 8)?), usize::from(u16_at(fvar, 10)?));
    if size < 20 { return Err("Invalid font axis size.".into()); }
    let mut axes = Vec::with_capacity(count);
    for index in 0..count {
        let record = bytes(fvar, start + index * size, 20)?;
        let value = |at| Ok::<_, String>(u32_at(record, at)? as i32);
        let range = [value(4)?, value(8)?, value(12)?];
        if range[0] > range[1] || range[1] > range[2] { return Err("Invalid font axis range.".into()); }
        axes.push(Axis { tag: [record[0], record[1], record[2], record[3]], range, map: Vec::new() });
    }
    // Damage in the optional table leaves every axis as it is.
    if let Some(Ok(maps)) = avar.map(|avar| axis_maps(avar, count)) {
        axes.iter_mut().zip(maps).for_each(|(axis, map)| axis.map = map);
    }
    Ok(axes)
}

fn axis_maps(avar: &[u8], axes: usize) -> Result<Vec<Vec<[i16; 2]>>> {
    if u16_at(avar, 0)? != 1 || usize::from(u16_at(avar, 6)?) != axes { return Err("Unknown map of font axes.".into()); }
    let mut at = 8;
    (0..axes).map(|_| {
        let count = usize::from(u16_at(avar, at)?);
        let records = bytes(avar, at + 2, 4 * count)?;
        at += 2 + 4 * count;
        let mut map: Vec<[i16; 2]> = Vec::with_capacity(count);
        for record in records.as_chunks::<4>().0 {
            let [from, to] = [i16_at(record, 0)?, i16_at(record, 2)?];
            // A record that goes back is passed over.
            if map.last().is_none_or(|last| from > last[0] && to >= last[1]) { map.push([from, to]); }
        }
        let needed = [[-0x4000, -0x4000], [0, 0], [0x4000, 0x4000]];
        Ok(if needed.iter().all(|record| map.contains(record)) { map } else { Vec::new() })
    }).collect()
}

impl Axis {
    pub(super) fn range(&self) -> [f64; 3] { self.range.map(|value| f64::from(value) / 65536.0) }

    /// The place of a value between -1 and 1, in 2.14 bits. The steps and their
    /// precision are those of the specification.
    pub(super) fn normalized(&self, value: f64) -> i16 {
        let [low, middle, high] = self.range.map(i64::from);
        let value = i64::from(fixed(value)).clamp(low, high);
        let mut place = if value < middle { -ratio(middle - value, middle - low) } else if value > middle { ratio(value - middle, high - middle) } else { 0 };
        place = place.clamp(-0x1_0000, 0x1_0000);
        if let Some(at) = self.map.iter().position(|record| i64::from(record[0]) << 2 >= place) {
            let [to_from, to] = self.map[at].map(|value| i64::from(value) << 2);
            place = if to_from == place || at == 0 { to } else {
                let [from, start] = self.map[at - 1].map(|value| i64::from(value) << 2);
                let part = ratio(place - from, to_from - from) * (to - start);
                start + ((part + 0x8000) >> 16)
            };
        }
        ((place + 2) >> 2) as i16
    }
}

/// How much a region counts on one axis, from 0 to 1.
fn weight(at: i16, [start, peak, end]: [i16; 3]) -> f64 {
    if peak == 0 || at == peak || start > peak || peak > end || start < 0 && end > 0 { return 1.0; }
    let part = |a: i16, b: i16, c: i16, d: i16| (f64::from(a) - f64::from(b)) / (f64::from(c) - f64::from(d));
    if at <= start || at >= end { 0.0 } else if at < peak { part(at, start, peak, start) } else { part(end, at, end, peak) }
}

/// The weight of each region of an item variation store for this instance.
pub(super) fn regions(store: &[u8], place: &[i16]) -> Result<Vec<f64>> {
    if u16_at(store, 0)? != 1 { return Err("Unknown font variation store.".into()); }
    let list = store.get(u32_at(store, 2)? as usize..).ok_or("Font offset overflow.")?;
    let (axes, count) = (usize::from(u16_at(list, 0)?), usize::from(u16_at(list, 2)?));
    if axes != place.len() { return Err("Wrong number of axes in a font variation store.".into()); }
    let records = bytes(list, 4, axes * count * 6)?;
    (0..count).map(|region| {
        let mut all = 1.0;
        for (axis, at) in place.iter().enumerate() {
            let record = 6 * (region * axes + axis);
            all *= weight(*at, [i16_at(records, record)?, i16_at(records, record + 2)?, i16_at(records, record + 4)?]);
        }
        Ok(all)
    }).collect()
}

/// The regions that one part of the store uses, and where its deltas start.
fn part(store: &[u8], outer: usize) -> Result<(&[u8], usize)> {
    if outer >= usize::from(u16_at(store, 6)?) { return Err("Invalid part of a font variation store.".into()); }
    let data = store.get(u32_at(store, 8 + 4 * outer)? as usize..).ok_or("Font offset overflow.")?;
    let count = usize::from(u16_at(data, 4)?);
    bytes(data, 6, 2 * count)?;
    Ok((data, count))
}

/// The weights of the regions of one part, in the order of its deltas. Without
/// any weights they are those of the default instance.
pub(super) fn part_weights(store: &[u8], weights: &[f64], outer: usize) -> Result<Vec<f64>> {
    let (data, count) = part(store, outer)?;
    if weights.is_empty() { return Ok(vec![0.0; count]); }
    (0..count).map(|at| weights.get(usize::from(u16_at(data, 6 + 2 * at)?)).copied().ok_or_else(|| "Invalid region of a font variation.".into())).collect()
}

/// What one item of the store adds in this instance.
pub(super) fn item_delta(store: &[u8], weights: &[f64], outer: u16, inner: u16) -> Result<f64> {
    if (outer, inner) == (0xffff, 0xffff) || u32_at(store, 8 + 4 * usize::from(outer)).is_ok_and(|offset| offset == 0) { return Ok(0.0); }
    let (data, count) = part(store, outer.into())?;
    if inner >= u16_at(data, 0)? { return Err("Invalid item of a font variation.".into()); }
    let words = u16_at(data, 2)?;
    // The first deltas have twice the size of the other ones.
    let (long, wide) = (words & 0x8000 != 0, usize::from(words & 0x7fff));
    if wide > count { return Err("Invalid deltas of a font variation.".into()); }
    let small = if long { 2 } else { 1 };
    let size = small * (count + wide);
    let row = bytes(data, 6 + 2 * count + size * usize::from(inner), size)?;
    let mut sum = 0.0;
    for at in 0..count {
        let place = small * (at + at.min(wide));
        let delta = match (long, at < wide) {
            (true, true) => f64::from(u32_at(row, place)? as i32),
            (false, false) => f64::from(row[place] as i8),
            _ => f64::from(i16_at(row, place)?),
        };
        if delta != 0.0 { sum += delta * weights.get(usize::from(u16_at(data, 6 + 2 * at)?)).ok_or("Invalid region of a font variation.")?; }
    }
    Ok(sum)
}

/// What `HVAR` adds to the advance of each glyph.
pub(super) fn advances(table: &[u8], place: &[i16], glyphs: usize) -> Result<Vec<f64>> {
    let (store, weights) = measures(table, place)?;
    if u32_at(table, 8)? == 0 { return (0..glyphs).map(|glyph| item_delta(store, &weights, 0, glyph as u16)).collect(); }
    mapped(table, 8, store, &weights, 0..glyphs)
}

/// What `VVAR` adds to the height, the top side and the vertical origin of a
/// glyph, as far as it has changes for them.
pub(super) fn heights(table: &[u8], place: &[i16], glyph: usize) -> Result<[Option<f64>; 3]> {
    let (store, weights) = measures(table, place)?;
    let of = |at: usize| Ok::<_, String>(if u32_at(table, at)? == 0 { None } else { mapped(table, at, store, &weights, glyph..glyph + 1)?.pop() });
    let height = match of(8)? { Some(height) => height, None => item_delta(store, &weights, 0, glyph as u16)? };
    Ok([Some(height), of(12)?, of(20)?])
}

/// The store of a table with changes of measures, and the weights in it.
fn measures<'a>(table: &'a [u8], place: &[i16]) -> Result<(&'a [u8], Vec<f64>)> {
    if u16_at(table, 0)? != 1 { return Err("Unknown version of font advances.".into()); }
    let store = table.get(u32_at(table, 4)? as usize..).ok_or("Font offset overflow.")?;
    Ok((store, regions(store, place)?))
}

/// Which item of a store an index map gives for an index. Indexes past the end
/// use the last entry.
pub(super) fn map_entry(map: &[u8], index: u32) -> Result<(u16, u16)> {
    let form = bytes(map, 0, 2)?;
    let (count, start) = match form[0] { 0 => (u32::from(u16_at(map, 2)?), 4), 1 => (u32_at(map, 2)?, 6), _ => return Err("Unknown map of a font variation.".into()) };
    let (size, bits) = (usize::from(form[1] >> 4 & 3) + 1, u32::from(form[1] & 15) + 1);
    let last = count.checked_sub(1).ok_or("Empty map of a font variation.")?;
    let entry = bytes(map, start + index.min(last) as usize * size, size)?.iter().fold(0u32, |all, byte| all << 8 | u32::from(*byte));
    Ok((u16::try_from(entry >> bits).map_err(|_| "Invalid map of a font variation.")?, (entry & ((1 << bits) - 1)) as u16))
}

/// The changes of some glyphs by the map whose offset is at a place of the table.
fn mapped(table: &[u8], at: usize, store: &[u8], weights: &[f64], glyphs: std::ops::Range<usize>) -> Result<Vec<f64>> {
    let map = table.get(u32_at(table, at)? as usize..).ok_or("Font offset overflow.")?;
    let form = bytes(map, 0, 4)?;
    if form[0] != 0 { return Err("Unknown map of font advances.".into()); }
    bytes(map, 4, usize::from(u16_at(map, 2)?) * (usize::from(form[1] >> 4 & 3) + 1))?;
    glyphs.map(|glyph| {
        let (outer, inner) = map_entry(map, glyph as u32)?;
        item_delta(store, weights, outer, inner)
    }).collect()
}

/// The fields of `OS/2` (0) and `post` (1) that `MVAR` can change.
const METRICS: [(&[u8; 4], usize, usize); 29] = [(b"hasc", 0, 68), (b"hdsc", 0, 70), (b"hlgp", 0, 72), (b"hcla", 0, 74), (b"hcld", 0, 76),
    (b"xhgt", 0, 86), (b"cpht", 0, 88), (b"sbxs", 0, 10), (b"sbys", 0, 12), (b"sbxo", 0, 14), (b"sbyo", 0, 16), (b"spxs", 0, 18), (b"spys", 0, 20),
    (b"spxo", 0, 22), (b"spyo", 0, 24), (b"strs", 0, 26), (b"stro", 0, 28), (b"undo", 1, 8), (b"unds", 1, 10),
    (b"gsp0", RANGES, 0), (b"gsp1", RANGES, 1), (b"gsp2", RANGES, 2), (b"gsp3", RANGES, 3), (b"gsp4", RANGES, 4),
    (b"gsp5", RANGES, 5), (b"gsp6", RANGES, 6), (b"gsp7", RANGES, 7), (b"gsp8", RANGES, 8), (b"gsp9", RANGES, 9)];

/// The number of `gasp` among the tables with metrics. Its places are ranges.
pub(super) const RANGES: usize = usize::MAX;

/// The table, the place in it and the change of each metric of the font.
pub(super) fn metrics(table: &[u8], place: &[i16]) -> Result<Vec<(usize, usize, f64)>> {
    let (size, count, store) = (usize::from(u16_at(table, 6)?), usize::from(u16_at(table, 8)?), usize::from(u16_at(table, 10)?));
    if u16_at(table, 0)? != 1 || count > 0 && size < 8 { return Err("Unknown version of font metrics.".into()); }
    if count == 0 || store == 0 { return Ok(Vec::new()); }
    let store = table.get(store..).ok_or("Font offset overflow.")?;
    let weights = regions(store, place)?;
    let mut found = Vec::new();
    for index in 0..count {
        let record = bytes(table, 12 + index * size, 8)?;
        let known = METRICS.iter().find(|known| record.starts_with(known.0));
        if let Some((_, table, at)) = known { found.push((*table, *at, item_delta(store, &weights, u16_at(record, 4)?, u16_at(record, 6)?)?)); }
    }
    Ok(found)
}

struct Reader<'a> { data: &'a [u8], at: usize }

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let found = bytes(self.data, self.at, count)?;
        self.at += count;
        Ok(found)
    }
    fn byte(&mut self) -> Result<u8> { Ok(self.take(1)?[0]) }
    fn word(&mut self) -> Result<u16> { u16_at(self.take(2)?, 0) }
    fn words(&mut self, count: usize) -> Result<Vec<i16>> { (0..count).map(|_| Ok(self.word()? as i16)).collect() }

    /// The numbers of points, or nothing for all of them.
    fn points(&mut self) -> Result<Option<Vec<usize>>> {
        let first = usize::from(self.byte()?);
        let count = if first & 0x80 != 0 { (first & 0x7f) << 8 | usize::from(self.byte()?) } else { first };
        if first == 0 { return Ok(None); }
        let (mut points, mut last) = (Vec::with_capacity(count), 0);
        while points.len() < count {
            let control = self.byte()?;
            let run = usize::from(control & 0x7f) + 1;
            if points.len() + run > count { return Err("Too many points in a font variation.".into()); }
            for _ in 0..run {
                last += usize::from(if control & 0x80 != 0 { self.word()? } else { self.byte()?.into() });
                points.push(last);
            }
        }
        Ok(Some(points))
    }

    fn deltas(&mut self, count: usize) -> Result<Vec<f64>> {
        let mut deltas = Vec::with_capacity(count);
        while deltas.len() < count {
            let control = self.byte()?;
            let run = usize::from(control & 0x3f) + 1;
            if deltas.len() + run > count { return Err("Too many deltas in a font variation.".into()); }
            for _ in 0..run {
                deltas.push(if control & 0x80 != 0 { 0.0 } else if control & 0x40 != 0 { (self.word()? as i16).into() } else { f64::from(self.byte()? as i8) });
            }
        }
        Ok(deltas)
    }
}

/// What each part of a tuple store that counts for this place says: its
/// weight, the numbers that it is for, or nothing for all of them, and its
/// deltas. The three places are those of the count, the headers and the body.
fn tuples(data: &[u8], place: &[i16], [count, headers, body]: [usize; 3], shared_peaks: Option<(&[u8], u16)>,
    each: &mut dyn FnMut(f64, Option<&[usize]>, Reader) -> Result<()>) -> Result<()> {
    let axes = place.len();
    let count = u16_at(data, count)?;
    let (mut headers, mut body) = (Reader { data, at: headers }, Reader { data, at: body });
    let shared = if count & 0x8000 != 0 { Some(body.points()?) } else { None };
    for _ in 0..count & 0x0fff {
        let (size, index) = (usize::from(headers.word()?), headers.word()?);
        let peak = if index & 0x8000 != 0 { headers.words(axes)? } else {
            let (peaks, count) = shared_peaks.ok_or("Missing region of a font variation.")?;
            if index & 0x0fff >= count { return Err("Invalid region of a glyph variation.".into()); }
            Reader { data: peaks, at: 2 * axes * usize::from(index & 0x0fff) }.words(axes)?
        };
        let sides = if index & 0x4000 != 0 { Some((headers.words(axes)?, headers.words(axes)?)) } else { None };
        let mut own = Reader { data: body.take(size)?, at: 0 };
        let part: f64 = (0..axes).map(|axis| weight(place[axis], match &sides {
            Some((start, end)) => [start[axis], peak[axis], end[axis]],
            None => [peak[axis].min(0), peak[axis], peak[axis].max(0)],
        })).product();
        if part == 0.0 { continue; }
        let private = if index & 0x2000 != 0 { Some(own.points()?) } else { None };
        each(part, private.as_ref().or(shared.as_ref()).ok_or("Missing points of a glyph variation.")?.as_deref(), own)?;
    }
    Ok(())
}

/// Changes the control values of the programs of a font to those of the place.
/// https://learn.microsoft.com/en-us/typography/opentype/spec/cvar
pub(super) fn control_values(table: &[u8], place: &[i16], values: &mut [f64]) -> Result<()> {
    if u16_at(table, 0)? != 1 { return Ok(()); }
    tuples(table, place, [4, 8, u16_at(table, 6)?.into()], None, &mut |part, numbers, mut own| {
        let deltas = own.deltas(numbers.map_or(values.len(), <[usize]>::len))?;
        for (at, delta) in deltas.into_iter().enumerate() {
            // An entry can be there more than once.
            *values.get_mut(numbers.map_or(at, |numbers| numbers[at])).ok_or("Invalid entry of a control value variation.")? += part * delta;
        }
        Ok(())
    })
}

/// What the instance adds to the points of a glyph. The last four are those of
/// its horizontal and vertical metrics. With the default outline, points that
/// have no delta of their own follow their neighbors on the contour.
pub(super) fn glyph(table: &[u8], place: &[i16], glyph: usize, points: usize, outline: Option<&Outline>, work: &mut usize) -> Result<Option<Vec<[f64; 2]>>> {
    if u16_at(table, 0)? != 1 { return Err("Unknown version of glyph variations.".into()); }
    let axes = place.len();
    if usize::from(u16_at(table, 4)?) != axes || glyph >= usize::from(u16_at(table, 12)?) { return Err("Wrong size of the glyph variations.".into()); }
    let offset = |index: usize| if u16_at(table, 14)? & 1 != 0 { u32_at(table, 20 + 4 * index) } else { Ok(2 * u32::from(u16_at(table, 20 + 2 * index)?)) };
    let (start, end) = (offset(glyph)? as usize, offset(glyph + 1)? as usize);
    if start == end { return Ok(None); }
    let base = u32_at(table, 16)? as usize;
    let data = table.get(base..).and_then(|data| data.get(start..end)).ok_or("Invalid offset of a glyph variation.")?;
    let shared_peaks = table.get(u32_at(table, 8)? as usize..).ok_or("Font offset overflow.")?;
    let mut sum: Option<Vec<[f64; 2]>> = None;
    tuples(data, place, [0, 4, u16_at(data, 2)?.into()], Some((shared_peaks, u16_at(table, 6)?)), &mut |part, numbers, mut own| {
        let found = numbers.map_or(points, <[usize]>::len);
        *work = work.checked_sub(found + points).ok_or("Glyph variations exceed their limit.")?;
        let mut x = own.deltas(2 * found)?;
        let y = x.split_off(found);
        let sum = sum.get_or_insert_with(|| vec![[0.0; 2]; points]);
        let Some(numbers) = numbers else {
            for (sum, delta) in sum.iter_mut().zip(x.into_iter().zip(y)) { *sum = [sum[0] + part * delta.0, sum[1] + part * delta.1]; }
            return Ok(());
        };
        let (mut deltas, mut given) = (vec![[0.0; 2]; points], vec![false; points]);
        for (number, delta) in numbers.iter().zip(x.into_iter().zip(y)) {
            // A point can be there more than once.
            let slot = deltas.get_mut(*number).ok_or("Invalid point of a glyph variation.")?;
            *slot = [slot[0] + delta.0, slot[1] + delta.1];
            given[*number] = true;
        }
        if let Some(outline) = outline { infer(outline, &mut deltas, &given); }
        for (sum, delta) in sum.iter_mut().zip(deltas) { *sum = [sum[0] + part * delta[0], sum[1] + part * delta[1]]; }
        Ok(())
    })?;
    Ok(sum)
}

/// Deltas for the points of each contour that have none of their own.
fn infer(outline: &Outline, deltas: &mut [[f64; 2]], given: &[bool]) {
    let mut first = 0;
    for &last in &outline.ends {
        let known: Vec<usize> = (first..=last).filter(|&at| given[at]).collect();
        for (index, &before) in known.iter().enumerate() {
            let after = known[(index + 1) % known.len()];
            let next = |at: usize| if at == last { first } else { at + 1 };
            let mut at = next(before);
            while at != after && at != before {
                for side in 0..2 {
                    let coordinate = |at: usize| if side == 0 { outline.points[at].x } else { outline.points[at].y };
                    let (low, high) = if coordinate(before) <= coordinate(after) { (before, after) } else { (after, before) };
                    let (a, b, own) = (coordinate(low), coordinate(high), coordinate(at));
                    let (from, to) = (deltas[low][side], deltas[high][side]);
                    deltas[at][side] = if a == b { if from == to { from } else { 0.0 } } else if own <= a { from } else if own >= b { to } else {
                        from + (to - from) * f64::from(own - a) / f64::from(b - a)
                    };
                }
                at = next(at);
            }
        }
        first = last + 1;
    }
}

/// How far the metrics points of a glyph move its origin and its advance.
pub(super) fn sides(table: &[u8], place: &[i16], index: usize, points: usize, work: &mut usize) -> Result<[f64; 2]> {
    let deltas = glyph(table, place, index, points + 4, None, work)?;
    Ok(deltas.map_or([0.0; 2], |deltas| [deltas[points][0], deltas[points + 1][0] - deltas[points][0]]))
}

#[cfg(test)]
#[path = "font_variations_tests.rs"]
pub(super) mod tests;
