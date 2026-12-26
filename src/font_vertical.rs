//! Measures of fonts for lines from top to bottom, and how characters stand
//! in such lines.
//! https://learn.microsoft.com/en-us/typography/opentype/spec/vmtx
//! https://learn.microsoft.com/en-us/typography/opentype/spec/vorg
//! https://learn.microsoft.com/en-us/typography/opentype/spec/vvar
//! https://www.unicode.org/reports/tr50/
use super::{bytes, i16_at, u16_at, variations, Font, Outlines, Result};
use crate::text_unicode_data::ORIENTATIONS;

/// How a character stands in vertical text of mixed orientation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Orientation {
    Sideways,
    Upright,
    /// Upright with the vertical form of the font, and sideways without one.
    FormOrSideways,
    /// Upright, with the vertical form of the font if it has one.
    FormOrUpright,
}

fn own(character: char) -> Orientation {
    let code = character as u32;
    let at = ORIENTATIONS.partition_point(|range| range.1 < code);
    match ORIENTATIONS.get(at).filter(|range| range.0 <= code).map(|range| range.2) {
        Some(1) => Orientation::Upright,
        Some(2) => Orientation::FormOrSideways,
        Some(3) => Orientation::FormOrUpright,
        _ => Orientation::Sideways,
    }
}

/// The orientation of a grapheme cluster is that of its first character. One
/// with an enclosing mark, of the general category Me, is upright.
pub(crate) fn orientation(cluster: &[char]) -> Orientation {
    let encloses = |character: &char| matches!(character, '\u{488}' | '\u{489}' | '\u{1abe}' | '\u{20dd}'..='\u{20e0}' | '\u{20e2}'..='\u{20e4}' | '\u{a670}'..='\u{a672}');
    if cluster.iter().any(encloses) { return Orientation::Upright; }
    cluster.first().map_or(Orientation::Sideways, |&character| own(character))
}

impl Font {
    /// How far the line goes on below an upright glyph, and how far the start
    /// of the glyph is above its baseline, in em units. Fonts without vertical
    /// metrics have none, and neither do damaged ones.
    pub(crate) fn vertical(&self, glyph: u16) -> Option<[f64; 2]> { self.vertical_units(glyph).ok().map(|units| units.map(|value| value / self.units)) }

    fn vertical_units(&self, glyph: u16) -> Result<[f64; 2]> {
        const MISSING: &str = "Font has no vertical metrics.";
        let (header, metrics) = (self.extra(6).ok_or(MISSING)?, self.extra(7).ok_or(MISSING)?);
        let (index, glyphs) = (usize::from(glyph), self.advances.len());
        let long = usize::from(u16_at(bytes(header, 0, 36)?, 34)?);
        if u16_at(header, 0)? != 1 || long == 0 || long > glyphs || index >= glyphs { return Err("Invalid vertical metrics.".into()); }
        // The tables count together. Glyphs after the long entries have the
        // height of the last one.
        bytes(metrics, 0, 4 * long + 2 * (glyphs - long))?;
        let height = f64::from(u16_at(metrics, 4 * index.min(long - 1))?);
        let side = f64::from(i16_at(metrics, if index < long { 4 * index + 2 } else { 4 * long + 2 * (index - long) })?);
        let own = self.instance.as_ref().zip(self.extra(9)).map(|(instance, table)| variations::heights(table, &instance.place, index));
        match &*self.outlines {
            Outlines::Cff(..) => {
                // These outlines have no points for the metrics.
                let [change, tops, origins] = own.transpose()?.unwrap_or_default().map(|change| change.unwrap_or(0.0));
                let start = match self.extra(8).and_then(|table| origin(table, glyph).ok()) {
                    Some(start) => start + origins,
                    None => self.top(glyph) + side + tops,
                };
                Ok([(height + change).max(0.0), start])
            }
            Outlines::TrueType(..) => {
                // What the table does not change, the points for the metrics do.
                let [change, tops, _] = own.and_then(Result::ok).unwrap_or_default();
                let points = if change.is_some() && tops.is_some() { [0.0; 2] } else { self.vertical_changes(glyph)? };
                let start = match tops {
                    Some(tops) => self.top(glyph) + tops,
                    None => self.glyph_data(glyph).ok().filter(|data| !data.is_empty()).map_or(Ok(0), |data| i16_at(data, 8)).map(f64::from)? + points[0],
                };
                Ok([(height + change.unwrap_or(points[1])).max(0.0), start + side])
            }
        }
    }

    /// The top of the outline of a glyph in this instance.
    fn top(&self, glyph: u16) -> f64 { self.bounds(glyph).map_or(0.0, |edges| edges[3] * self.units) }

    /// What this instance adds to the start of a glyph and to its height.
    fn vertical_changes(&self, glyph: u16) -> Result<[f64; 2]> {
        if self.instance.is_none() || matches!(*self.outlines, Outlines::Cff(..)) { return Ok([0.0; 2]); }
        let points = self.point_count(glyph)?;
        let changes = self.glyph_changes(glyph, points, None, &mut variations::MAX_WORK.clone())?;
        Ok(changes.map_or([0.0; 2], |changes| [changes[points + 2][1], changes[points + 2][1] - changes[points + 3][1]]))
    }
}

/// The height of the start of a glyph in `VORG`.
fn origin(table: &[u8], glyph: u16) -> Result<f64> {
    if u16_at(table, 0)? != 1 { return Err("Unknown version of vertical origins.".into()); }
    let records = bytes(table, 8, 4 * usize::from(u16_at(table, 6)?))?.as_chunks::<4>().0;
    let found = records.binary_search_by_key(&glyph, |record| u16::from_be_bytes([record[0], record[1]]));
    Ok(f64::from(found.map_or(i16_at(table, 4)?, |at| i16::from_be_bytes([records[at][2], records[at][3]]))))
}

#[cfg(test)]
#[path = "font_vertical_tests.rs"]
pub(crate) mod tests;
