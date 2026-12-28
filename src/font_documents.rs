//! Glyphs that a font describes with SVG documents.
//! https://learn.microsoft.com/en-us/typography/opentype/spec/svg
use super::color::ColorBitmap;
use super::*;
use crate::image::{GlyphDocument, GlyphView};
use std::sync::Mutex;

/// The text of a compressed document.
const MAX_TEXT: usize = 8 * 1024 * 1024;

#[derive(Debug)]
pub(super) struct Documents {
    /// The list of documents, up to the end of the table.
    list: Table,
    /// The colors of the first palette.
    palette: Option<Table>,
    /// The last document. One can have all glyphs of a font.
    last: Mutex<Option<(Table, Option<Arc<GlyphDocument>>)>>,
}

impl Documents {
    pub fn read(source: &[u8], tables: &BTreeMap<[u8; 4], Table>) -> Option<Self> {
        let table = tables.get(b"SVG ")?;
        let data = bytes(source, table.start, table.len).ok()?;
        let start = u32_at(data, 2).ok()? as usize;
        if u16_at(data, 0).ok()? != 0 || start == 0 || u16_at(data.get(start..)?, 0).ok()? == 0 { return None; }
        Some(Self { list: Table { start: table.start + start, len: table.len - start }, palette: color::palette(source, tables), last: Mutex::new(None) })
    }
}

impl Documents {
    /// The same documents, without the one that was read last.
    pub(super) fn apart(&self) -> Self { Self { list: self.list, palette: self.palette, last: Mutex::new(None) } }
}

/// Where the document of a glyph is in the list.
fn place(list: &[u8], glyph: u16) -> Option<std::ops::Range<usize>> {
    let records = list.get(2..)?.as_chunks::<12>().0;
    let records = &records[..records.len().min(u16_at(list, 0).ok()?.into())];
    let word = |record: &[u8; 12], at: usize| u16::from_be_bytes([record[at], record[at + 1]]);
    let after = records.partition_point(|record| word(record, 0) <= glyph);
    let record = records[..after].last().filter(|record| word(record, 2) >= glyph)?;
    let (start, count) = (u32_at(record, 4).ok()? as usize, u32_at(record, 8).ok()? as usize);
    let end = start.checked_add(count).filter(|end| start > 0 && count > 0 && *end <= list.len())?;
    Some(start..end)
}

fn read(data: &[u8]) -> Option<GlyphDocument> {
    if data.starts_with(&[0x1f, 0x8b, 8]) { return GlyphDocument::parse(&crate::compression::gzip(data, MAX_TEXT, &|| Ok(())).ok()?).ok(); }
    GlyphDocument::parse(data).ok()
}

impl Font {
    /// The picture that a document has for a glyph, next to text of this color.
    pub(super) fn described_picture(&self, glyph: u16, size: f32, text: u32) -> Option<ColorBitmap> {
        let documents = self.documents.as_ref()?;
        let place = place(self.table(&documents.list), glyph)?;
        let place = Table { start: documents.list.start + place.start, len: place.len() };
        let mut last = documents.last.lock().ok()?;
        if last.as_ref().is_none_or(|(kept, _)| (kept.start, kept.len) != (place.start, place.len)) {
            *last = Some((place, read(self.table(&place)).map(Arc::new)));
        }
        let document = last.as_ref()?.1.clone()?;
        drop(last);
        let palette: Vec<u32> = documents.palette.as_ref().map_or(&[][..], |palette| self.table(palette)).as_chunks::<4>().0.iter().map(|color| u32::from_le_bytes(*color)).collect();
        let view = GlyphView {
            units: self.file_units.into(), scale: f64::from(size) / self.units, advance: self.advance_units(glyph).into(), text: text & 0xffffff, palette: &palette,
        };
        let picture = document.draw(&format!("glyph{glyph}"), &view).ok().flatten()?;
        Some(ColorBitmap { left: picture.left, top: picture.top, width: picture.bitmap.width, height: picture.bitmap.height, pixels: picture.bitmap.pixels, foreground: picture.foreground })
    }
}

#[cfg(test)]
#[path = "font_documents_tests.rs"]
pub(crate) mod tests;
