//! Fonts that style sheets carry in `data:` addresses.
//! https://www.w3.org/TR/css-fonts-4/#font-face-rule
use crate::css::{self, FontSource};
use crate::font::Font;
use crate::fonts::Book;
use std::sync::Arc;

/// Decoded bytes of all fonts in one file, as for the fonts of a page.
const MAX_BYTES: usize = 16 * 1024 * 1024;

/// Add the fonts of a file to those of the system. The file can load nothing
/// from outside, so that other addresses are skipped. A face without a usable
/// source does not exist.
pub(crate) fn book<'s>(sheets: impl Iterator<Item = &'s str>, check: &dyn Fn() -> Result<(), String>) -> Result<Option<Book>, String> {
    let mut book: Option<Book> = None;
    let mut left = MAX_BYTES;
    for sheet in sheets {
        check()?;
        for face in css::font_faces_with_limits(sheet, css::StylesheetLimits::default()) {
            if face.error.is_some() { continue; }
            for source in &face.sources {
                check()?;
                let font = match source {
                    FontSource::Local(name) => Book::system().local(name, face.weight, face.italic).map(|face| face.font.clone()),
                    FontSource::Url { unsupported_technology: true, .. } => None,
                    FontSource::Url { format: Some(format), .. } if !crate::font::known_format(format) => None,
                    FontSource::Url { url, .. } => read(url, &mut left, check)?,
                };
                let Some(font) = font else { continue };
                let book = book.get_or_insert_with(Book::system);
                // A full book keeps the faces that came first.
                if book.add_face(face.family.clone(), (face.weight, face.heaviest), face.italic, font, face.ranges.clone()).is_err() { return Ok(Some(book.clone())); }
                break;
            }
        }
    }
    Ok(book)
}

/// The font of an address, or nothing for one that is outside or damaged.
fn read(address: &str, left: &mut usize, check: &dyn Fn() -> Result<(), String>) -> Result<Option<Arc<Font>>, String> {
    if !crate::image_data::is_data(address) { return Ok(None); }
    let Ok(name) = crate::font::fragment(address) else { return Ok(None) };
    let bytes = crate::image_data::open(address).and_then(|data| data.bytes(check));
    check()?;
    let Ok(bytes) = bytes else { return Ok(None) };
    let Some(rest) = left.checked_sub(bytes.len()) else { return Ok(None) };
    *left = rest;
    let font = Font::parse_named(&bytes, name.as_deref());
    check()?;
    Ok(font.ok().map(Arc::new))
}

#[cfg(test)]
#[path = "font_embedded_tests.rs"]
mod tests;
