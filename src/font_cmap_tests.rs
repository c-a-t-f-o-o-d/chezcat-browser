use super::super::tests::{put16, put32, sfnt, tables};
use super::super::Font;
use super::*;
use std::collections::BTreeMap;

/// A subtable of any format with A, B and C as the glyphs 2, 3 and 4.
fn letters(format: u16) -> Vec<u8> {
    let mut out = format.to_be_bytes().to_vec();
    let groups = |out: &mut Vec<u8>, groups: &[[u32; 3]]| {
        out.extend((groups.len() as u32).to_be_bytes());
        out.extend(groups.iter().flatten().flat_map(|value| value.to_be_bytes()));
    };
    match format {
        0 => {
            out.extend([0; 4]);
            out.extend((0..=255).map(|code: u8| code.checked_sub(63).filter(|glyph| (2..5).contains(glyph)).unwrap_or(0)));
        }
        2 => {
            // The bytes 0x30 and 0x82 start codes of two bytes.
            out.resize(518 + 3 * 8, 0);
            put16(&mut out, 6 + 2 * 0x30, 8);
            put16(&mut out, 6 + 2 * 0x82, 16);
            // Each header has a first byte, a count, a delta and the way to its glyphs.
            for (at, value) in [65, 3, 1, 18, 0x42, 2, 0, 16, 0, 1, 0xffff, 12].into_iter().enumerate() {
                put16(&mut out, 518 + 2 * at, value);
            }
            out.extend([1u16, 2, 3, 5, 6, 0].iter().flat_map(|glyph| glyph.to_be_bytes()));
        }
        4 => {
            out.resize(32, 0);
            for (at, value) in [(6, 4), (14, 67), (16, 0xffff), (20, 65), (22, 0xffff), (24, 2u16.wrapping_sub(65)), (26, 1)] { put16(&mut out, at, value); }
        }
        6 => out.extend([0u16, 0, 65, 3, 2, 3, 4].iter().flat_map(|value| value.to_be_bytes())),
        8 => {
            out.resize(12 + 8192, 0);
            out[12] = 0x40; // Unit 1 starts codes such as U+1F600.
            groups(&mut out, &[[65, 67, 2], [0x1f600, 0x1f600, 7]]);
        }
        10 => {
            out.resize(12, 0);
            out.extend([65u32, 3].iter().flat_map(|value| value.to_be_bytes()));
            out.extend([2u16, 3, 4].iter().flat_map(|value| value.to_be_bytes()));
        }
        12 => {
            out.resize(12, 0);
            groups(&mut out, &[[65, 67, 2], [0x1f600, 0x1f600, 7]]);
        }
        13 => {
            out.resize(12, 0);
            groups(&mut out, &[[65, 0x10ffff, 7]]);
        }
        _ => unreachable!(),
    }
    let len = out.len();
    if format >= 8 { put32(&mut out, 4, len as u32) } else { put16(&mut out, 2, len as u16) }
    out
}

/// A `cmap` table with these platforms, encodings and subtables.
fn map(parts: &[(u16, u16, &[u8])]) -> Vec<u8> {
    let mut out = [0, parts.len() as u16].iter().flat_map(|value| value.to_be_bytes()).collect::<Vec<_>>();
    let mut at = 4 + 8 * parts.len();
    for (platform, encoding, data) in parts {
        out.extend([*platform, *encoding].iter().flat_map(|value| value.to_be_bytes()));
        out.extend((at as u32).to_be_bytes());
        at += data.len();
    }
    parts.iter().for_each(|part| out.extend(part.2));
    out
}

fn font(cmap: Vec<u8>) -> Result<Font> {
    let mut all = tables();
    all.insert(*b"cmap", cmap);
    Font::parse(&sfnt(all))
}

fn glyphs(font: &Font, text: &str) -> Vec<u16> {
    text.chars().map(|character| font.glyph_index(character)).collect()
}

#[test]
fn every_map_format_gives_the_glyphs_of_its_characters() {
    for format in [0, 2, 4, 6, 8, 10, 12] {
        let font = font(map(&[(3, 1, &letters(format))])).unwrap();
        assert_eq!(glyphs(&font, "@ABCDa"), [0, 2, 3, 4, 0, 0], "format {format}");
        assert_eq!(font.glyph_index('😀'), if matches!(format, 8 | 12) { 7 } else { 0 }, "format {format}");
    }
    let last_resort = font(map(&[(3, 10, &letters(13))])).unwrap();
    assert_eq!(glyphs(&last_resort, "@AZ\u{10ffff}"), [0, 7, 7, 7]);
    // Codes of two bytes, a glyph of 0 in the list, and a delta below zero.
    let mixed = font(map(&[(0, 3, &letters(2))])).unwrap();
    assert_eq!(glyphs(&mixed, "\u{3041}\u{3042}\u{3043}\u{3044}\u{8200}\u{8201}\u{30}"), [0, 5, 6, 0, 0, 0, 0]);
    // A character of 16 bits cannot have the first unit of a longer code.
    let mut marked = letters(8);
    marked[12 + 65 / 8] |= 0x80 >> (65 % 8);
    marked[12] = 0;
    assert_eq!(glyphs(&font(map(&[(3, 10, &marked)])).unwrap(), "AB😀"), [0, 3, 0]);
}

#[test]
fn full_unicode_maps_and_the_unicode_platform_come_first() {
    // Every map gives A another glyph, so that the result names the map.
    let other = |format: u16, glyph: u16| {
        let mut data = letters(format);
        match format {
            4 => put16(&mut data, 24, glyph.wrapping_sub(65)),
            6 => put16(&mut data, 10, glyph),
            10 => put16(&mut data, 20, glyph),
            _ => put32(&mut data, 24, glyph.into()),
        }
        data
    };
    for (parts, expected) in [
        ([(0, 3, other(4, 2)), (3, 10, other(12, 5))], 5),
        ([(3, 10, other(12, 5)), (0, 4, other(10, 2))], 5),
        ([(0, 3, other(6, 2)), (3, 1, other(4, 5))], 5),
        ([(0, 6, other(13, 2)), (3, 1, other(6, 5))], 5),
        ([(3, 10, other(12, 2)), (0, 4, other(12, 5))], 5),
        ([(0, 4, other(12, 5)), (3, 10, other(12, 2))], 5),
        // Maps for other character sets are not Unicode.
        ([(1, 0, other(12, 2)), (3, 1, other(4, 5))], 5),
        ([(3, 0, other(12, 2)), (3, 1, other(4, 5))], 5),
    ] {
        let parts = parts.each_ref().map(|part| (part.0, part.1, &part.2[..]));
        assert_eq!(font(map(&parts)).unwrap().glyph_index('A'), expected, "{:?}", parts.map(|part| (part.0, part.1)));
    }
    for (platform, encoding) in [(1, 0), (3, 0), (3, 2), (2, 1)] {
        assert!(font(map(&[(platform, encoding, &letters(4))])).unwrap_err().contains("No supported Unicode cmap"));
    }
    // A later version of the table keeps what it had.
    let mut later = map(&[(3, 1, &letters(4))]);
    put16(&mut later, 0, 1);
    assert_eq!(font(later).unwrap().glyph_index('A'), 2);
}

#[test]
fn damaged_maps_leave_the_next_one_in_use() {
    let damaged = |format: u16, at: usize, value: u16| {
        let mut data = letters(format);
        put16(&mut data, at, value);
        data
    };
    for (format, at, value) in [
        (0, 2, 261), (0, 2, 9999), (2, 6, 4), (2, 6, 8 * 999), (2, 520, 192), (2, 524, 9999), (4, 6, 3), (4, 14, 9), (6, 8, 4), (6, 6, 0xffff),
        (8, 2, 1), (8, 8204, 1), (8, 8208, 1), (10, 12, 0x11), (10, 16, 1), (12, 2, 1), (12, 22, 0), (12, 28, 0), (12, 24, 1), (13, 20, 0x11), (13, 24, 1),
    ] {
        let wrong = damaged(format, at, value);
        assert!(font(map(&[(3, 10, &wrong)])).is_err(), "format {format} at {at}");
        // The other map comes later in the order of preference.
        let font = font(map(&[(0, 4, &wrong), (3, 10, &letters(13))])).unwrap();
        assert_eq!(font.glyph_index('A'), 7, "format {format} at {at}");
    }
    // An address beyond the table is passed over too.
    let mut outside = map(&[(0, 4, &letters(12)), (3, 1, &letters(4))]);
    put32(&mut outside, 8, 0xffff_fff0);
    assert_eq!(glyphs(&font(outside).unwrap(), "A😀"), [2, 0]);
    // A font with nothing but damaged maps ends the search early.
    let wrong = damaged(4, 6, 3);
    let good = letters(6);
    for (count, usable) in [(15, true), (16, false)] {
        let mut parts = vec![(3u16, 1u16, &wrong[..]); count];
        parts.push((3, 1, &good));
        assert_eq!(font(map(&parts)).is_ok(), usable, "{count}");
    }
}

/// The test font, where A with the selector U+FE00 is the glyph of V.
pub(crate) fn fixture_sequences(mut all: BTreeMap<[u8; 4], Vec<u8>>) -> Vec<u8> {
    let base = all[b"cmap"][12..].to_vec();
    let mut own = sequences();
    let end = own.len();
    put16(&mut own, end - 2, 3);
    all.insert(*b"cmap", map(&[(0, 5, &own), (3, 10, &base)]));
    sfnt(all)
}

/// A table with an own glyph for A and one selector, and the usual glyphs of
/// B and C with the same one. The last selector has no lists.
fn sequences() -> Vec<u8> {
    let u24 = |value: u32| value.to_be_bytes()[1..].to_vec();
    let mut out = [14u16, 0, 0, 0, 3].iter().flat_map(|value| value.to_be_bytes()).collect::<Vec<_>>();
    for (selector, usual, own) in [(0xfe00u32, 43u32, 51u32), (0xfe0f, 0, 51), (0xe0100, 0, 0)] {
        out.extend(u24(selector));
        out.extend(usual.to_be_bytes());
        out.extend(own.to_be_bytes());
    }
    out.extend(1u32.to_be_bytes());
    out.extend(u24(66));
    out.push(1);
    out.extend(1u32.to_be_bytes());
    out.extend(u24(65));
    out.extend(5u16.to_be_bytes());
    let len = out.len();
    put32(&mut out, 2, len as u32);
    out
}

#[test]
fn variation_sequences_have_usual_and_own_glyphs() {
    let base = letters(12);
    let good = map(&[(0, 5, &sequences()), (3, 10, &base)]);
    let read = font(good.clone()).unwrap();
    let found = |font: &Font, text: &str| {
        let mut characters = text.chars();
        font.variant(characters.next().unwrap(), characters.next().unwrap())
    };
    for (text, expected) in [
        ("A\u{fe00}", Some(5)), ("B\u{fe00}", Some(3)), ("C\u{fe00}", Some(4)), ("D\u{fe00}", None), ("@\u{fe00}", None),
        ("A\u{fe0f}", Some(5)), ("B\u{fe0f}", None), ("A\u{e0100}", None), ("A\u{fe01}", None), ("A\u{e0101}", None),
    ] {
        assert_eq!(found(&read, text), expected, "{text:?}");
    }
    assert_eq!(glyphs(&read, "ABC"), [2, 3, 4]);
    // It is no map of single characters, and damage in it leaves them usable.
    assert!(font(map(&[(0, 5, &sequences())])).unwrap_err().contains("No supported Unicode cmap"));
    for (at, value) in [(20, 13u16), (22, 0xffff), (26, 0xffff), (33, 0xffff), (37, 0xffff), (63, 0xffff), (71, 0xffff)] {
        let mut wrong = good.clone();
        put16(&mut wrong, at, value);
        let font = font(wrong).unwrap();
        assert_eq!(glyphs(&font, "ABC"), [2, 3, 4], "at {at}");
        let _ = ["A\u{fe00}", "B\u{fe00}", "A\u{fe0f}"].map(|text| found(&font, text));
    }
    // A glyph that the font does not have is not used.
    let mut absent = good;
    let end = absent.len() - base.len();
    put16(&mut absent, end - 2, 99);
    assert_eq!(found(&font(absent).unwrap(), "A\u{fe00}"), None);
}
