//! WOFF2 files made here from the project's own test font.
use super::super::tests::{fixture_font, math_fixture};
use super::super::{fragment, Font};
use super::*;

type Table = ([u8; 4], Vec<u8>);

fn tables(font: &[u8]) -> Vec<Table> {
    (0..usize::from(u16_at(font, 4).unwrap())).map(|index| {
        let record = &font[12 + 16 * index..];
        let at = |slot| u32_at(record, slot).unwrap() as usize;
        (record[..4].try_into().unwrap(), font[at(8)..at(8) + at(12)].to_vec())
    }).collect()
}
fn find<'a>(tables: &'a [Table], tag: &[u8; 4]) -> &'a [u8] { &tables.iter().find(|table| &table.0 == tag).unwrap().1 }
fn table<'a>(tables: &'a mut [Table], tag: &[u8; 4]) -> &'a mut Vec<u8> { &mut tables.iter_mut().find(|table| &table.0 == tag).unwrap().1 }

fn long(mut value: usize) -> Vec<u8> {
    let mut out = vec![(value & 127) as u8];
    while value > 127 {
        value >>= 7;
        out.insert(0, (value & 127) as u8 | 128);
    }
    out
}
fn short(value: usize) -> Vec<u8> {
    match value {
        0..=252 => vec![value as u8],
        253..=508 => vec![255, (value - 253) as u8],
        509..=761 => vec![254, (value - 506) as u8],
        _ => [&[253][..], &(value as u16).to_be_bytes()].concat(),
    }
}
/// A stream of stored blocks.
fn stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    // The window size takes the first bit, so that each block starts at an
    // odd place. The blocks after it start on a byte.
    for (at, part) in data.chunks(65_536).enumerate() {
        let shift = u32::from(at == 0);
        let head = (part.len() as u32 - 1) << 3 | 1 << 19;
        out.extend(&(head << shift).to_le_bytes()[..3]);
        out.extend(part);
    }
    out.push(if data.is_empty() { 6 } else { 3 });
    out
}

/// One table as it is stored: its tag, transform, first size and data.
type Stored = ([u8; 4], u8, usize, Vec<u8>);

fn directory(tables: &[Stored]) -> Vec<u8> {
    let mut out = Vec::new();
    for (tag, transform, original, data) in tables {
        let known = TAGS.chunks(4).position(|known| known == tag);
        out.push(transform << 6 | known.unwrap_or(63) as u8);
        if known.is_none() { out.extend(tag); }
        out.extend(long(*original));
        let outlines = matches!(tag, b"glyf" | b"loca");
        if outlines != (*transform != 0) { out.extend(long(data.len())); }
    }
    out
}
fn file(flavor: &[u8; 4], tables: &[Stored], faces: &[u8]) -> Vec<u8> {
    packed_file(flavor, tables, faces, stored(&tables.iter().flat_map(|table| table.3.clone()).collect::<Vec<_>>()))
}
fn packed_file(flavor: &[u8; 4], tables: &[Stored], faces: &[u8], packed: Vec<u8>) -> Vec<u8> {
    let directory = [directory(tables), faces.to_vec()].concat();
    let mut out = [b"wOF2", &flavor[..]].concat();
    out.extend(((48 + directory.len() + packed.len()) as u32).to_be_bytes());
    out.extend((tables.len() as u16).to_be_bytes());
    // The reserved field and the size of the font say nothing here.
    out.extend([7, 7, 0, 0, 0, 1]);
    out.extend((packed.len() as u32).to_be_bytes());
    out.resize(48, 0);
    out.extend(directory);
    out.extend(packed);
    out
}
const TRUETYPE: [u8; 4] = [0, 1, 0, 0];

/// The flag and data of the step to a point. Section 5.2.
fn triplet(dx: i32, dy: i32, on: bool) -> (u8, Vec<u8>) {
    let (x, y) = (dx.unsigned_abs() as usize, dy.unsigned_abs() as usize);
    let signs = usize::from(dx >= 0) + 2 * usize::from(dy >= 0);
    let (flag, data) = if dx == 0 && y < 1280 {
        (2 * (y >> 8) + usize::from(dy >= 0), vec![y as u8])
    } else if dy == 0 && x < 1280 {
        (10 + 2 * (x >> 8) + usize::from(dx >= 0), vec![x as u8])
    } else if (1..=64).contains(&x) && (1..=64).contains(&y) {
        (20 + (x - 1 >> 4 << 4) + (y - 1 >> 4 << 2) + signs, vec![((x - 1 & 15) << 4 | y - 1 & 15) as u8])
    } else if (1..=768).contains(&x) && (1..=768).contains(&y) {
        (84 + 12 * (x - 1 >> 8) + 4 * (y - 1 >> 8) + signs, vec![(x - 1) as u8, (y - 1) as u8])
    } else if x < 4096 && y < 4096 {
        (120 + signs, vec![(x >> 4) as u8, ((x & 15) << 4 | y >> 8) as u8, y as u8])
    } else {
        (124 + signs, vec![(x >> 8) as u8, x as u8, (y >> 8) as u8, y as u8])
    };
    (flag as u8 | if on { 0 } else { 128 }, data)
}

/// The transform of the outlines that the fixture has: glyphs without
/// instructions and one with two parts. `boxes` keeps every bounding box.
fn transform(glyf: &[u8], loca: &[u8], long: bool, boxes: bool) -> Vec<u8> {
    let count = loca.len() / 4 - 1;
    let mut streams: [Vec<u8>; 7] = Default::default();
    let [contours, points, flags, coordinates, composites, rest, _] = &mut streams;
    let mut bitmap = vec![0u8; count.div_ceil(32) * 4];
    for glyph in 0..count {
        let place = |at: usize| u32_at(loca, 4 * at).unwrap() as usize;
        let data = &glyf[place(glyph)..place(glyph + 1)];
        if data.is_empty() {
            contours.extend([0, 0]);
            continue;
        }
        contours.extend(&data[..2]);
        let kind = i16_at(data, 0).unwrap();
        if boxes || kind < 0 {
            bitmap[glyph / 8] |= 128 >> (glyph % 8);
            rest.extend(&data[2..10]);
        }
        if kind < 0 {
            composites.extend(&data[10..]);
            continue;
        }
        let mut before = 0;
        for contour in 0..kind as usize {
            let end = usize::from(u16_at(data, 10 + 2 * contour).unwrap()) + 1;
            points.extend(short(end - before));
            before = end;
        }
        // The fixture writes one flag for each point and full coordinates.
        let start = 12 + 2 * kind as usize;
        for point in 0..before {
            let delta = |axis: usize| i32::from(i16_at(data, start + before + 2 * (axis * before + point)).unwrap());
            let (flag, data) = triplet(delta(0), delta(1), data[start + point] & 1 != 0);
            flags.push(flag);
            coordinates.extend(data);
        }
        coordinates.push(0);
    }
    rest.splice(0..0, bitmap);
    let mut out = vec![0, 0, 0, 0];
    out.extend((count as u16).to_be_bytes());
    out.extend([0, u8::from(long)]);
    for stream in &streams { out.extend((stream.len() as u32).to_be_bytes()); }
    out.extend(streams.concat());
    out
}

/// The tables of the fixture with transformed outlines.
fn transformed(font: &[u8], long: bool, boxes: bool) -> Vec<Stored> {
    let mut all = tables(font);
    let glyphs = find(&all, b"loca").len() / 4;
    let data = transform(find(&all, b"glyf"), find(&all, b"loca"), long, boxes);
    let size = find(&all, b"glyf").len();
    table(&mut all, b"head")[51] = u8::from(long);
    let mut out = all.into_iter().filter(|(tag, _)| !matches!(tag, b"glyf" | b"loca"))
        .map(|(tag, data)| (tag, 0, data.len(), data)).collect::<Vec<_>>();
    out.push((*b"glyf", 0, size, data));
    out.push((*b"loca", 0, glyphs * if long { 4 } else { 2 }, vec![]));
    out
}
fn replace(tables: &mut [Stored], tag: &[u8; 4], transform: u8, data: Vec<u8>) {
    let table = tables.iter_mut().find(|table| &table.0 == tag).unwrap();
    (table.1, table.3) = (transform, data);
}

fn same(font: &Font, want: &Font) {
    for text in ['A', 'V', 'o', 'é', ' ', '😀', '?'] {
        let glyph = want.glyph_index(text);
        assert_eq!(font.glyph_index(text), glyph);
        assert_eq!(font.contours(glyph).unwrap(), want.contours(glyph).unwrap(), "{text}");
        let (one, two) = (font.rasterize(glyph, 37.0).unwrap(), want.rasterize(glyph, 37.0).unwrap());
        assert_eq!((one.left, one.top, one.width, one.advance, one.coverage), (two.left, two.top, two.width, two.advance, two.coverage), "{text}");
    }
    assert_eq!(font.kerning(2, 3, 20.0), want.kerning(2, 3, 20.0));
}

/// The project's font as WOFF2, for tests of pages and drawings.
pub(crate) fn fixture_woff2() -> Vec<u8> { file(&TRUETYPE, &transformed(&fixture_font(), false, false), &[]) }

#[test]
fn woff2_font_has_the_outlines_and_metrics_of_its_source() {
    let source = fixture_font();
    let want = Font::parse(&source).unwrap();
    for (long, boxes) in [(false, false), (false, true), (true, false), (true, true)] {
        same(&Font::parse(&file(&TRUETYPE, &transformed(&source, long, boxes), &[])).unwrap(), &want);
    }
    // Tables that are stored as they are, which is transform 3 for outlines.
    let plain = tables(&source).into_iter()
        .map(|(tag, data)| (tag, if matches!(&tag, b"glyf" | b"loca") { 3 } else { 0 }, data.len(), data)).collect::<Vec<_>>();
    let restored = decode(&file(&TRUETYPE, &plain, &[]), None).unwrap();
    assert_eq!(tables(&restored).len(), plain.len());
    for (tag, data) in tables(&restored) {
        let mut want = find(&tables(&source), &tag).to_vec();
        if &tag == b"head" {
            // The whole file has the fixed sum again.
            assert_eq!(checksum(&restored, false), 0xb1b0_afba);
            want[8..12].copy_from_slice(&data[8..12]);
        }
        assert_eq!(data, want, "{}", String::from_utf8_lossy(&tag));
    }
    same(&Font::parse(&restored).unwrap(), &want);
}

#[test]
fn woff2_point_steps_cover_each_form() {
    for dx in [-4097, -4095, -769, -768, -257, -65, -64, -17, -1, 0, 1, 16, 64, 255, 256, 512, 767, 1279, 1280, 4095, 4096, 32767] {
        for dy in [-32767, -4096, -1280, -1279, -700, -300, -49, -2, 0, 3, 33, 64, 65, 256, 257, 768, 769, 4000, 5000] {
            for on in [false, true] {
                let (flag, data) = triplet(dx, dy, on);
                let mut source = Stream(&data);
                assert_eq!(step(flag, &mut source).unwrap(), (dx, dy), "{flag}");
                assert!(source.0.is_empty());
                if !data.is_empty() { assert!(step(flag, &mut Stream(&data[1..])).is_err()); }
            }
        }
    }
}

#[test]
fn woff2_outline_keeps_instructions_overlaps_and_repeated_flags() {
    // One contour of 300 points on a line, the first glyph of two.
    let mut data = vec![0, 0, 0, 1, 0, 2, 0, 1];
    let points = 300;
    let streams: [Vec<u8>; 7] = [vec![0, 1, 0, 0], short(points), vec![11; points], [vec![1; points], short(260)].concat(), vec![], vec![0; 4], vec![9; 260]];
    for stream in &streams { data.extend((stream.len() as u32).to_be_bytes()); }
    data.extend(streams.concat());
    assert!(glyphs(&data, 12).is_err(), "the overlap bitmap is missing");
    data.push(0x80);
    let (glyf, loca, long) = glyphs(&data, 12).unwrap();
    assert!(long);
    let ends = [0, 4, 8].map(|at| u32_at(&loca, at).unwrap() as usize);
    assert_eq!(ends, [0, glyf.len(), glyf.len()]);
    // The box from the points: 1 to 300, on the base line.
    assert_eq!([0, 2, 4, 6, 8].map(|at| i16_at(&glyf, at).unwrap()), [1, 1, 0, 300, 0]);
    assert_eq!((u16_at(&glyf, 10).unwrap(), u16_at(&glyf, 12).unwrap()), (299, 260));
    assert_eq!(glyf[14..274], [9; 260]);
    // On the curve, short positive x, same y. The first point also overlaps.
    // Then one flag for 256 points and one for the 43 that are left.
    assert_eq!(glyf[274..279], [0x73, 0x3b, 255, 0x3b, 42]);
    assert_eq!(glyf[279..579], [1; 300]);
    let mut wrong = data.clone();
    wrong.push(0);
    assert!(glyphs(&wrong, 12).unwrap_err().contains("no glyph uses"));
    assert!(glyphs(&data, 6).unwrap_err().contains("loca size"));
}

#[test]
fn woff2_metrics_take_side_bearings_from_the_outlines() {
    let source = fixture_font();
    let mut font = transformed(&source, false, false);
    let widths = [700u16, 300, 680, 680, 600, 0, 600, 700];
    // Four full metrics, then bearings only.
    let hhea = font.iter_mut().find(|table| &table.0 == b"hhea").unwrap();
    hhea.3[34..36].copy_from_slice(&4u16.to_be_bytes());
    let advances = widths[..4].iter().flat_map(|width| width.to_be_bytes()).collect::<Vec<_>>();
    let bearings = |values: &[i16]| values.iter().flat_map(|value| value.to_be_bytes()).collect::<Vec<_>>();
    let edges = [40i16, 0, 30, 20, 50, 240, 50, 50];
    for flags in [1u8, 2, 3] {
        let mut data = [vec![flags], advances.clone()].concat();
        if flags & 1 == 0 { data.extend(bearings(&[-7, 8, 9, 10])); }
        if flags & 2 == 0 { data.extend(bearings(&[-3, 4, 5, 6])); }
        let mut font = font.clone();
        replace(&mut font, b"hmtx", 1, data);
        let restored = decode(&file(&TRUETYPE, &font, &[]), None).unwrap();
        let all = tables(&restored);
        let hmtx = find(&all, b"hmtx");
        assert_eq!(hmtx.len(), 4 * 4 + 4 * 2);
        let first = [0, 1, 2, 3].map(|at| i16_at(hmtx, 4 * at + 2).unwrap());
        let rest = [0, 1, 2, 3].map(|at| i16_at(hmtx, 16 + 2 * at).unwrap());
        assert_eq!(first, if flags & 1 != 0 { edges[..4].try_into().unwrap() } else { [-7, 8, 9, 10] }, "{flags}");
        assert_eq!(rest, if flags & 2 != 0 { edges[4..].try_into().unwrap() } else { [-3, 4, 5, 6] }, "{flags}");
        assert_eq!([0, 1, 2, 3].map(|at| u16_at(hmtx, 4 * at).unwrap()), widths[..4]);
    }
    for data in [vec![0], vec![4], [vec![3], advances.clone(), vec![0]].concat(), [vec![1], advances].concat()] {
        let mut font = font.clone();
        replace(&mut font, b"hmtx", 1, data);
        assert!(decode(&file(&TRUETYPE, &font, &[]), None).is_err());
    }
}

/// A collection of the plain font and the one with mathematical data. They
/// share most tables, and each has a name of its own.
fn collection() -> Vec<u8> {
    let mut all = transformed(&fixture_font(), false, false);
    let place = |all: &[Stored], tag: &[u8; 4]| all.iter().position(|table| &table.0 == tag).unwrap();
    let second = tables(&math_fixture());
    let plain = (0..all.len()).collect::<Vec<_>>();
    let mut math = plain.clone();
    let mut name = find(&second, b"name").to_vec();
    let at = name.windows(2).rposition(|pair| pair == [0, b'y']).unwrap();
    name[at + 1] = b'Z';
    for (tag, data) in [(*b"name", name), (*b"cmap", find(&second, b"cmap").to_vec()), (*b"MATH", find(&second, b"MATH").to_vec())] {
        if &tag == b"MATH" { math.push(all.len()); } else { let at = place(&all, &tag); math[at] = all.len(); }
        all.push((tag, 0, data.len(), data));
    }
    let mut faces = vec![0, 1, 0, 0];
    faces.extend(short(2));
    for tables in [plain, math] {
        faces.extend(short(tables.len()));
        faces.extend(TRUETYPE);
        for table in tables { faces.extend(short(table)); }
    }
    file(b"ttcf", &all, &faces)
}

#[test]
fn woff2_collection_gives_the_font_that_is_named() {
    let data = collection();
    let (plain, math) = (Font::parse(&fixture_font()).unwrap(), Font::parse_math(&math_fixture()).unwrap());
    for name in [None, Some("ChezCatGeometry")] {
        let font = Font::parse_named(&data, name).unwrap();
        same(&font, &plain);
        assert!(font.math_data().is_none());
    }
    let font = Font::parse_named(&data, Some("ChezCatGeometrZ")).unwrap();
    assert_eq!((font.glyph_index('√'), font.math_data()), (7, math.math_data()));
    for name in ["ChezCat Geometry", "chezcatgeometry", "Other"] {
        assert_eq!(Font::parse_named(&data, Some(name)).err().unwrap(), super::super::NO_FACE);
    }
    // A file with one font has no name to select.
    assert!(Font::parse_named(&fixture_woff2(), Some("Other")).is_ok());
    assert_eq!(fragment("a.woff2#Chez%43at-2").unwrap().as_deref(), Some("ChezCat-2"));
    assert_eq!((fragment("a.woff2"), fragment("a.woff2#")), (Ok(None), Ok(None)));
    let long = format!("a.woff2#{}", "x".repeat(63));
    assert!(fragment(&long).is_ok());
    for wrong in [&format!("{long}x"), "a#b c", "a#b%20c", "a#b/c", "a#50%", "a#%C3%A9", "a#(b)"] { assert!(fragment(wrong).is_err(), "{wrong}"); }
}

#[test]
fn woff2_and_plain_collections_share_cff_outlines() {
    let want = Font::parse(&fixture_font()).unwrap();
    for two in [false, true] {
        let source = super::super::cff::tests::letter_font(two);
        let mut all = tables(&source).into_iter().map(|(tag, data)| (tag, 0, data.len(), data)).collect::<Vec<Stored>>();
        for glyph in [2, 3, 7] {
            let font = Font::parse(&file(b"OTTO", &all, &[])).unwrap();
            assert_eq!(font.contours(glyph).unwrap(), want.contours(glyph).unwrap());
        }
        // A second font of the collection has other advances and a name.
        let place = |all: &[Stored], tag: &[u8; 4]| all.iter().position(|table| &table.0 == tag).unwrap();
        let first = (0..all.len()).collect::<Vec<_>>();
        let mut second = first.clone();
        for (tag, at, value) in [(*b"hmtx", 12, 9), (*b"name", usize::MAX, b'Z')] {
            let old = place(&all, &tag);
            let mut table = all[old].clone();
            let at = at.min(table.3.len() - 1);
            table.3[at] = value;
            second[old] = all.len();
            all.push(table);
        }
        let mut faces = vec![0, 1, 0, 0, 2];
        for tables in [&first, &second] {
            faces.extend(short(tables.len()));
            faces.extend(b"OTTO");
            for &table in tables { faces.extend(short(table)); }
        }
        let packed = file(b"ttcf", &all, &faces);
        let [one, other] = [None, Some("ChezCatGeometrZ")].map(|name| Font::parse_named(&packed, name).unwrap());
        assert_eq!(one.contours(3).unwrap(), other.contours(3).unwrap());
        assert_eq!((one.advance(3, 1000.0 / 2.0), other.advance(3, 1000.0 / 2.0)), (340.0, f32::from(u16::from_be_bytes([9, 0xa8])) / 2.0));
    }
}

#[test]
fn woff2_directory_rules_reject_a_file() {
    let source = fixture_font();
    let good = transformed(&source, false, false);
    let error = |tables: &[Stored]| decode(&file(&TRUETYPE, tables, &[]), None).unwrap_err();
    let mut twice = good.clone();
    twice.push(good[0].clone());
    assert!(error(&twice).contains("Duplicate"));
    let mut swapped = good.clone();
    let count = swapped.len();
    swapped.swap(count - 1, count - 2);
    assert!(error(&swapped).contains("belong together"));
    assert!(error(&good[..count - 1]).contains("belong together"));
    let mut mixed = good.clone();
    replace(&mut mixed, b"loca", 3, vec![0; 18]);
    assert!(error(&mixed).contains("belong together"));
    for (tag, version) in [(*b"glyf", 1), (*b"loca", 2), (*b"cmap", 1), (*b"hmtx", 2)] {
        let mut unknown = good.clone();
        unknown.iter_mut().find(|table| table.0 == tag).unwrap().1 = version;
        assert!(error(&unknown).contains("transform"), "{version}");
    }
    let mut full = good.clone();
    replace(&mut full, b"loca", 0, vec![0]);
    assert!(error(&full).contains("not empty"));
    assert!(error(&[]).contains("empty"));
    let mut large = good.clone();
    large.push((*b"DATA", 0, MAX_FONT_BYTES, vec![]));
    assert!(error(&large).contains("16 MiB"));
    // The stream has to give exactly the sizes of the directory.
    let mut missing = good.clone();
    missing.push((*b"DATA", 0, 5, vec![1; 4]));
    assert!(error(&missing).contains("expected size"));
    for (bytes, value) in [(vec![0x3f], Some(63)), (vec![0x81, 0], Some(128)), (vec![0x8f, 255, 255, 255, 127], Some(u32::MAX as usize)),
        (vec![0x80, 1], None), (vec![0x90, 255, 255, 255, 127], None), (vec![0x81, 129, 129, 129, 129, 1], None), (vec![0x81], None)] {
        assert_eq!(Stream(&bytes).long().ok(), value, "{bytes:?}");
    }
    for value in [0, 252, 253, 508, 509, 761, 762, 65_535] { assert_eq!(Stream(&short(value)).short().unwrap(), value); }
}

#[test]
fn woff2_header_and_optional_blocks_are_checked() {
    let good = fixture_woff2();
    for length in 0..good.len() { assert!(Font::parse(&good[..length]).is_err(), "{length}"); }
    let put = |data: &mut [u8], at: usize, value: usize| data[at..at + 4].copy_from_slice(&(value as u32).to_be_bytes());
    let mut longer = good.clone();
    longer.push(0);
    assert!(Font::parse(&longer).unwrap_err().contains("length"));
    // Metadata and private data at the next multiples of four.
    let first = good.len().next_multiple_of(4);
    let mut blocks = good.clone();
    blocks.resize(first + 16, 0);
    let size = blocks.len();
    put(&mut blocks, 8, size);
    for (at, value) in [(28, first), (32, 5), (36, 9), (40, first + 8), (44, 8)] { put(&mut blocks, at, value); }
    assert!(Font::parse(&blocks).is_ok());
    for (at, value) in [(28, first + 1), (28, first - 4), (32, 0), (32, 9), (40, first + 4), (44, 9), (44, u32::MAX as usize)] {
        let mut wrong = blocks.clone();
        put(&mut wrong, at, value);
        assert!(Font::parse(&wrong).is_err(), "{at} {value}");
    }
    let mut outlines = good;
    outlines[4..8].copy_from_slice(b"OTTO");
    assert!(Font::parse(&outlines).unwrap_err().contains("CFF"));
}

#[test]
fn woff2_damage_ends_with_an_error() {
    // The font data is stored, so that each changed byte reaches a table.
    for source in [fixture_woff2(), collection()] {
        let mut errors = 0;
        for at in 0..source.len() {
            for change in [1, 0x80, 0xff] {
                let mut data = source.clone();
                data[at] ^= change;
                match Font::parse(&data) {
                    Ok(font) => for glyph in 0..8 { let _ = font.rasterize(glyph, 12.0); },
                    Err(_) => errors += 1,
                }
            }
        }
        assert!(errors > 200, "{errors}");
    }
}

struct Folder(std::path::PathBuf);
impl Drop for Folder { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

/// The project's font with a table that a word of the format completes.
fn with_word() -> Vec<u8> {
    let mut tables = transformed(&fixture_font(), false, false);
    let data = tables.iter().flat_map(|table| table.3.clone()).collect::<Vec<_>>();
    tables.push((*b"zzzz", 0, 5, b"adown".to_vec()));
    let mut packed = stored(&data);
    // The empty block at the end makes room for the last one.
    packed.pop();
    packed.extend(crate::brotli::tests::ending(data.len()));
    packed_file(&TRUETYPE, &tables, &[], packed)
}

#[test]
fn woff2_font_with_words_of_the_format_is_drawn_by_a_page() {
    let font = decode(&with_word(), None).unwrap();
    assert_eq!(find(&self::tables(&font), b"zzzz"), b"adown");
    let folder = Folder(std::env::temp_dir().join(format!("chezcat-woff2-words-{}", std::process::id())));
    std::fs::create_dir_all(&folder.0).unwrap();
    std::fs::write(folder.0.join("words.woff2"), with_word()).unwrap();
    let mut damaged = with_word();
    // The last bytes hold the distance to the word.
    let end = damaged.len() - 1;
    damaged.truncate(end);
    let size = damaged.len() as u32;
    damaged[8..12].copy_from_slice(&size.to_be_bytes());
    std::fs::write(folder.0.join("damaged.woff2"), damaged).unwrap();
    let page = folder.0.join("page.html");
    std::fs::write(&page, "<style>
        @font-face{font-family:Words;src:url(words.woff2) format('woff2')}
        @font-face{font-family:Damaged;src:url(damaged.woff2),url(words.woff2)}
        </style><p style='font-family:Words'>AV<p style='font-family:Damaged'>AV").unwrap();
    let loaded = crate::loader::local(&crate::navigation::explicit(&page).unwrap()).unwrap();
    for family in ["Words", "Damaged"] {
        let face = loaded.fonts.select(&[crate::css::FontFamily::Named(family.into())], 400, false).unwrap_or_else(|| panic!("{family} {:?}", loaded.events));
        same(&face.font, &Font::parse(&fixture_font()).unwrap());
    }
    assert!(loaded.events.iter().any(|event| event.contains("damaged.woff2")), "{:?}", loaded.events);
}

#[test]
fn woff2_page_fonts_load_and_share_one_collection_file() {
    let folder = Folder(std::env::temp_dir().join(format!("chezcat-woff2-{}", std::process::id())));
    std::fs::create_dir_all(&folder.0).unwrap();
    std::fs::write(folder.0.join("one.woff2"), fixture_woff2()).unwrap();
    std::fs::write(folder.0.join("both.woff2"), collection()).unwrap();
    std::fs::write(folder.0.join("cubic.otf"), super::super::cff::tests::letter_font(false)).unwrap();
    let page = folder.0.join("page.html");
    std::fs::write(&page, "<style>
        @font-face{font-family:One;src:url(one.woff2) format('woff2')}
        @font-face{font-family:Plain;src:url(both.woff2#ChezCatGeometry) format(collection)}
        @font-face{font-family:'Math';src:url(both.woff2#ChezCatGeometrZ)}
        @font-face{font-family:Other;src:url(both.woff2#Other),url(one.woff2)}
        @font-face{font-family:Wrong;src:url('missing.woff2#not a name')}
        @font-face{font-family:Cubic;src:url(cubic.otf) format('opentype')}
        </style><p style='font-family:Cubic'>AV<p style='font-family:One'>AV<p style='font-family:Plain'>AV<p style='font-family:\"Math\"'>AV
        <p style='font-family:Other'>AV<p style='font-family:Wrong'>AV").unwrap();
    let loaded = crate::loader::local(&crate::navigation::explicit(&page).unwrap()).unwrap();
    let face = |family: &str| loaded.fonts.select(&[crate::css::FontFamily::Named(family.into())], 400, false).map(|face| face.font.clone());
    assert_eq!(loaded.fonts.len(), 5, "{:?}", loaded.events);
    same(&face("One").unwrap(), &Font::parse(&fixture_font()).unwrap());
    assert_eq!(face("Cubic").unwrap().contours(3), face("One").unwrap().contours(3));
    assert!(face("Plain").unwrap().math_data().is_none());
    assert!(face("Math").unwrap().math_data().is_some());
    assert!(std::sync::Arc::ptr_eq(&face("One").unwrap(), &face("Other").unwrap()));
    let event = |text: &str| loaded.events.iter().any(|event| event.contains(text));
    assert!(event("no font of this name") && event("not a PostScript name"), "{:?}", loaded.events);
    // Each file is read once.
    let bytes = fixture_woff2().len() + collection().len() + super::super::cff::tests::letter_font(false).len();
    assert!(event(&format!("5 page face(s), {bytes} source bytes")), "{:?}", loaded.events);
}

#[test]
fn woff2_metadata_and_private_bytes_do_not_change_the_font() {
    let good = fixture_woff2();
    let plain = decode(&good, None).unwrap();
    // No stream, a stream of another size, a font, and what begins one.
    for (metadata, length, private) in [(&b"<metadata"[..], 9usize, &b""[..]), (&[0xff; 64], u32::MAX as usize, b"\0"), (&good, 5, &good), (b"", 0, b"wOF2\0\x01\0\0"), (b"\x06", 0, b"glyf")] {
        let mut file = good.clone();
        let put = |file: &mut [u8], at: usize, value: usize| file[at..at + 4].copy_from_slice(&(value as u32).to_be_bytes());
        for (field, block) in [(28, metadata), (40, private)] {
            if block.is_empty() { continue; }
            file.resize(file.len().next_multiple_of(4), 0);
            let start = file.len();
            put(&mut file, field, start);
            put(&mut file, if field == 28 { 32 } else { 44 }, block.len());
            file.extend_from_slice(block);
        }
        put(&mut file, 36, length);
        let size = file.len();
        put(&mut file, 8, size);
        assert!(decode(&file, None).unwrap() == plain, "{} {length} {}", metadata.len(), private.len());
        assert_eq!(Font::parse(&file).unwrap().glyph_index('A'), 2);
    }
}
