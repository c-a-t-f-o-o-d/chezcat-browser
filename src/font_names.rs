//! Names in the file of a font, in all their languages, and the instances of a
//! variable font that have one.
//! https://www.w3.org/TR/css-fonts-4/#localized-name-matching
//! https://learn.microsoft.com/en-us/typography/opentype/spec/name
use super::*;
use crate::text_codec::{Decoder, Encoding};

/// The letters of a text without their case, by the full folding of Unicode
/// and without the habits of a language. The case mappings give it for every
/// letter but the dotless i, which keeps its form.
fn folded(text: impl Iterator<Item = char>) -> impl Iterator<Item = char> {
    text.flat_map(|letter| {
        let dotless = (letter == 'ı').then_some(letter);
        let others = dotless.is_none().then(|| letter.to_lowercase().flat_map(char::to_uppercase).flat_map(char::to_lowercase));
        dotless.into_iter().chain(others.into_iter().flatten())
    })
}

/// Whether two names are the same apart from case.
fn same(one: impl Iterator<Item = char>, other: &str) -> bool { folded(one).eq(folded(other.chars())) }

/// A name without its case, to look it up.
pub(crate) fn folded_name(name: &str) -> String {
    if name.is_ascii() { name.to_ascii_lowercase() } else { folded(name.chars()).collect() }
}

/// Whether two names of families are the same. Most have ASCII letters alone.
/// https://www.w3.org/TR/css-fonts-4/#localized-name-matching
pub(crate) fn same_name(one: &str, other: &str) -> bool {
    // Most pairs differ in their first letter already.
    if let (Some(first), Some(second)) = (one.as_bytes().first(), other.as_bytes().first()) {
        if first.is_ascii() && second.is_ascii() && !first.eq_ignore_ascii_case(second) { return false; }
    }
    one.eq_ignore_ascii_case(other) || !(one.is_ascii() && other.is_ascii()) && same(one.chars(), other)
}

/// Whether the bytes of a record are this name.
fn is(platform: u16, encoding: u16, text: &[u8], name: &str) -> bool {
    // The codes of the old Macintosh scripts, and of Windows before Unicode.
    let label = match (platform, encoding) {
        (0, _) | (3, 0 | 1 | 10) => {
            let units = text.as_chunks::<2>().0.iter().map(|unit| u16::from_be_bytes(*unit));
            return text.len() % 2 == 0 && same(char::decode_utf16(units).map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER)), name);
        }
        (1, 0) => "macintosh",
        (1, 1) | (3, 2) => "shift_jis",
        (1, 2) | (3, 4) => "big5",
        (1, 3) | (3, 5) => "euc-kr",
        (1, 7) => "x-mac-cyrillic",
        (1, 25) | (3, 3) => "gbk",
        _ => return false,
    };
    // Without its case a letter becomes three at most, so a longer text than
    // this is another name.
    let (mut decoded, mut left) = (String::new(), 3 * name.chars().count());
    let decoder = Encoding::label(label).map(|encoding| Decoder::new(encoding, true, true));
    decoder.is_some_and(|mut decoder| decoder.decode_to(text, false, |letters| {
        left = left.checked_sub(letters.chars().count()).ok_or(())?;
        decoded.push_str(letters);
        Ok::<_, ()>(())
    }).is_ok()) && same(decoded.chars(), name)
}

/// The numbers of the records with this name in any language.
fn numbers(table: &[u8], name: &str) -> Result<Vec<u16>> {
    let (count, strings) = (usize::from(u16_at(table, 2)?), usize::from(u16_at(table, 4)?));
    let mut found = Vec::new();
    for record in 0..count {
        let word = |at| u16_at(table, 6 + 12 * record + at);
        // Damage in one name leaves the others.
        let Ok(text) = bytes(table, strings + usize::from(word(10)?), word(8)?.into()) else { continue };
        if is(word(0)?, word(2)?, text, name) { found.push(word(6)?); }
    }
    Ok(found)
}

/// The values of the axes in the first instance with this name.
pub(super) fn instance(fvar: &[u8], names: &[u8], axes: &[variations::Axis], name: &str) -> Result<Option<Vec<([u8; 4], f64)>>> {
    let numbers = numbers(names, name)?;
    if numbers.is_empty() { return Ok(None); }
    let word = |at| u16_at(fvar, at).map(usize::from);
    let (start, count, size) = (word(4)? + word(8)? * word(10)?, word(12)?, word(14)?);
    if size < 4 + 4 * axes.len() { return Err("Invalid font instance size.".into()); }
    for index in 0..count {
        let record = bytes(fvar, start + index * size, size)?;
        if !numbers.contains(&u16_at(record, 0)?) { continue; }
        return axes.iter().enumerate().map(|(at, axis)| Ok((axis.tag, f64::from(u32_at(record, 4 + 4 * at)? as i32) / 65536.0))).collect::<Result<_>>().map(Some);
    }
    Ok(None)
}

#[cfg(test)]
#[path = "font_names_tests.rs"]
pub(super) mod tests;
