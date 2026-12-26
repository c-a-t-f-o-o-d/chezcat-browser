//! Fonts with pictures that are written here, byte by byte. Most pictures are
//! three pixels wide and two high: `# #` above ` ##`.
use super::super::fitting::tests::{data, glyph};
use super::super::tests::{sfnt, tables};
use super::super::variations::tests::{fvar, long, words, WEIGHT};
use super::*;
use crate::compression::{adler32, crc32};

const TEXT: u32 = 0x112233;
const INK: u32 = 0xff112233;
const RED: u32 = 0xffff0000;
const GREEN: u32 = 0xff00ff00;
const BLUE: u32 = 0xff0000ff;
/// Two rows of three columns, with their left and upper edge.
const SMALL: [u8; 5] = [2, 3, 1, 5, 9];
const LARGE: [u8; 8] = [2, 3, 1, 5, 9, 77, 78, 79];
const SHAPE: [u8; 6] = [255, 0, 255, 0, 255, 255];

struct Size { size: [u8; 2], depth: u8, flags: u8, ranges: Vec<([i32; 2], Vec<u8>)> }

/// All sizes for the same data.
fn size(side: u8, depth: u8, ranges: Vec<([i32; 2], Vec<u8>)>) -> Size { Size { size: [side; 2], depth, flags: 1, ranges } }

fn locator(major: i32, sizes: &[Size]) -> Vec<u8> {
    let (mut out, mut lists) = ([words(&[major, 0]), long(sizes.len() as u32)].concat(), Vec::new());
    for size in sizes {
        let start = 8 + 48 * sizes.len() + lists.len();
        let (mut list, mut tables) = (Vec::new(), Vec::new());
        for (glyphs, table) in &size.ranges {
            list.extend(words(glyphs));
            list.extend(long((8 * size.ranges.len() + tables.len()) as u32));
            tables.extend(table);
        }
        out.extend([long(start as u32), long((list.len() + tables.len()) as u32), long(size.ranges.len() as u32), long(0), vec![0; 24], words(&[0, 9]), size.size.to_vec(), vec![size.depth, size.flags]].concat());
        lists.extend([list, tables].concat());
    }
    [out, lists].concat()
}

fn head(index: i32, image: i32, start: usize) -> Vec<u8> { [words(&[index, image]), long(start as u32)].concat() }

/// One glyph with its data at this place.
fn one(glyph: i32, image: i32, start: usize, count: usize) -> ([i32; 2], Vec<u8>) {
    ([glyph; 2], [head(1, image, start), long(0), long(count as u32)].concat())
}

/// The data of glyphs and the ranges for them. All have the same image format.
fn glyphs(major: i32, image: i32, all: &[(i32, Vec<u8>)]) -> (Vec<([i32; 2], Vec<u8>)>, Vec<u8>) {
    let (mut ranges, mut out) = (Vec::new(), words(&[major, 0]));
    for (glyph, data) in all { ranges.push(one(*glyph, image, out.len(), data.len())); out.extend(data); }
    (ranges, out)
}

/// Glyph 2 has 400 units from (100, 0), glyph 3 has 200 from (300, 200), and
/// glyph 4 has 100 at the origin. The other ones are empty.
fn font_of(more: &[(&[u8; 4], Vec<u8>)]) -> Font {
    let square = |left: i32, bottom: i32, size: i32| glyph(&[&[(left, bottom), (left, bottom + size), (left + size, bottom + size), (left + size, bottom)]], &[]);
    Font::parse(&data(&[square(100, 0, 400), square(300, 200, 200), square(0, 0, 100)], more)).unwrap()
}

fn gray(sizes: &[Size], data: Vec<u8>) -> Font { font_of(&[(b"EBLC", locator(2, sizes)), (b"EBDT", data)]) }
/// The tables for glyph 2 at 16 pixels, with shades or with red pixels.
pub(crate) fn one_picture(red: bool) -> Vec<([u8; 4], Vec<u8>)> {
    let pixels = png(3, &[RED; 6], &[]);
    let data = if red { [&SMALL[..], &long(pixels.len() as u32), &pixels].concat() } else { [&SMALL[..], &[0b1010_1100]].concat() };
    let (major, image, depth) = if red { (3, 17, 32) } else { (2, 2, 1) };
    let (ranges, data) = glyphs(major, image, &[(2, data)]);
    let places = locator(major, &[size(16, depth, ranges)]);
    if red { vec![(*b"CBLC", places), (*b"CBDT", data)] } else { vec![(*b"EBLC", places), (*b"EBDT", data)] }
}

/// The same tables in a font that has no outlines at all.
pub(crate) fn pictures_only(red: bool) -> Vec<u8> {
    let mut all = tables();
    for name in [b"glyf", b"loca"] { all.remove(name); }
    all.extend(one_picture(red));
    sfnt(all)
}

fn colored(sizes: &[Size], data: Vec<u8>) -> Font { font_of(&[(b"CBLC", locator(3, sizes)), (b"CBDT", data)]) }

/// Left, top, width and the shades of a glyph.
fn shades(font: &Font, glyph: u16, size: f32) -> (i32, i32, usize, Vec<u8>) {
    let image = font.rasterize(glyph, size).unwrap();
    (image.left, image.top, image.width, image.coverage)
}

fn color(font: &Font, glyph: u16, size: f32) -> Option<ColorBitmap> { font.color_glyph(glyph, size, TEXT) }

fn chunk(name: &[u8], data: &[u8]) -> Vec<u8> {
    let body = [name, data].concat();
    [long(data.len() as u32), body.clone(), long(crc32(&body))].concat()
}

/// A PNG with red, green, blue and alpha of each pixel.
fn png(width: usize, colors: &[u32], more: &[u8]) -> Vec<u8> {
    let rows: Vec<u8> = colors.chunks(width).flat_map(|row| std::iter::once(0).chain(row.iter().flat_map(|color| color.rotate_left(8).to_be_bytes()))).collect();
    let count = rows.len() as u16;
    let packed = [&[0x78, 1, 1][..], &count.to_le_bytes(), &(!count).to_le_bytes(), &rows, &long(adler32(&rows))].concat();
    let head = [long(width as u32), long((colors.len() / width) as u32), vec![8, 6, 0, 0, 0]].concat();
    [b"\x89PNG\r\n\x1a\n".to_vec(), chunk(b"IHDR", &head), more.to_vec(), chunk(b"IDAT", &packed), chunk(b"IEND", &[])].concat()
}

/// The tables of `sbix` with sizes, each with its density and glyphs.
fn own_table(flags: i32, sizes: &[(i32, i32, Vec<(usize, Vec<u8>)>)]) -> Vec<u8> {
    let (mut heads, mut out) = (Vec::new(), Vec::new());
    for (side, density, glyphs) in sizes {
        heads.extend(long((8 + 4 * sizes.len() + out.len()) as u32));
        let count = font_of(&[]).advances.len();
        let (mut places, mut data) = (Vec::new(), Vec::new());
        for glyph in 0..=count {
            places.extend(long((4 + 4 * (count + 1) + data.len()) as u32));
            if let Some(found) = glyphs.iter().find(|found| found.0 == glyph) { data.extend(&found.1); }
        }
        out.extend([words(&[*side, *density]), places, data].concat());
    }
    [words(&[1, flags]), long(sizes.len() as u32), heads, out].concat()
}

/// A font with weights and with one picture. The contours of its glyph 2 end
/// with a control point, begin with one, and have two side by side. Those of
/// glyph 3 have no other points.
pub(crate) fn curved_fixture() -> Vec<u8> {
    let off = |mut glyph: Vec<u8>, contours: usize, points: &[usize]| { points.iter().for_each(|point| glyph[12 + 2 * contours + point] = 0); glyph };
    let curved = glyph(&[&[(0, 0), (0, 400), (400, 200)], &[(-400, 200), (0, 400), (0, 0)], &[(100, -100), (300, -100), (300, -300)]], &[]);
    let round = glyph(&[&[(0, 0), (0, 400), (400, 400), (400, 0)]], &[]);
    let pictures = own_table(1, &[(20, 72, [2, 3].map(|glyph| (glyph, picture([0, 0], b"png ", png(2, &[RED; 4], &[])))).to_vec())]);
    data(&[off(curved, 3, &[2, 3, 7, 8]), off(round, 1, &[0, 1, 2, 3])], &[(b"fvar", fvar(&[WEIGHT])), (b"sbix", pictures)])
}

fn picture(offset: [i32; 2], name: &[u8; 4], data: Vec<u8>) -> Vec<u8> { [words(&offset), name.to_vec(), data].concat() }

#[test]
fn every_index_finds_the_glyph() {
    // Three glyphs of six bytes. The second one has the shape.
    let blank = [&SMALL[..], &[0; 2]].concat();
    let shape = [&SMALL[..], &[0b1010_0000, 0b0110_0000]].concat();
    let data = [words(&[2, 0]), blank.clone(), shape, blank].concat();
    let bare = [words(&[2, 0]), vec![0, 0b1010_1100, 0]].concat();
    let shared = [long(1), LARGE.to_vec()].concat();
    let tables = [
        ([4, 6], [head(1, 1, 4), long(0), long(7), long(14), long(21)].concat(), &data),
        ([4, 6], [head(3, 1, 4), words(&[0, 7, 14, 21])].concat(), &data),
        ([2, 9], [head(4, 1, 4), long(3), words(&[2, 0, 5, 7, 9, 14, 0, 21])].concat(), &data),
        ([4, 6], [head(2, 5, 4), shared.clone()].concat(), &bare),
        ([2, 9], [head(5, 5, 4), shared, long(3), words(&[2, 5, 9])].concat(), &bare),
    ];
    for (index, (glyphs, table, data)) in tables.into_iter().enumerate() {
        let font = gray(&[size(16, 1, vec![(glyphs, table)])], data.clone());
        assert_eq!(shades(&font, 5, 16.0), (1, -5, 3, SHAPE.to_vec()), "{index}");
        // The font size has to be the same, and glyphs that the table does
        // not name keep their outline. Glyph 3 is empty in one of the ranges.
        assert_eq!(shades(&font, 5, 17.0).3.len(), 0);
        assert_eq!(shades(&font, 3, 16.0), shades(&font_of(&[]), 3, 16.0));
    }
}

#[test]
fn every_format_has_the_same_picture() {
    let make = |format: i32, depth: u8, flags: u8, data: Vec<u8>| {
        let (ranges, data) = glyphs(2, format, &[(5, data)]);
        gray(&[Size { flags, ..size(16, depth, ranges) }], data)
    };
    for (format, metrics) in [(1, &SMALL[..]), (6, &LARGE)] {
        for (depth, rows) in [(1, vec![0b1010_0000, 0b0110_0000]), (2, vec![0b1100_1100, 0b0011_1100]), (4, vec![0xf0, 0xf0, 0x0f, 0xf0]), (8, SHAPE.to_vec())] {
            assert_eq!(shades(&make(format, depth, 1, [metrics, &rows].concat()), 5, 16.0), (1, -5, 3, SHAPE.to_vec()), "{format} {depth}");
        }
    }
    for (format, metrics) in [(2, &SMALL[..]), (7, &LARGE)] {
        for (depth, bits) in [(1, vec![0b1010_1100]), (2, vec![0b1100_1100, 0b1111_0000]), (4, vec![0xf0, 0xf0, 0xff]), (8, SHAPE.to_vec())] {
            assert_eq!(shades(&make(format, depth, 1, [metrics, &bits].concat()), 5, 16.0), (1, -5, 3, SHAPE.to_vec()), "{format} {depth}");
        }
    }
    // Shades between, and edges below zero.
    let font = make(1, 2, 1, vec![1, 4, 0xfe, 0xff, 9, 0b0001_1011]);
    assert_eq!(shades(&font, 5, 16.0), (-2, 1, 4, vec![0, 85, 170, 255]));
    // Data that is too short, unknown formats and depths, and small metrics for
    // vertical lines only leave the outline, which is empty here.
    let good = [&SMALL[..], &[0b1010_1100]].concat();
    for font in [make(2, 1, 1, good[..5].to_vec()), make(3, 1, 1, good.clone()), make(4, 1, 1, good.clone()), make(17, 1, 1, good.clone()), make(2, 3, 1, good.clone()), make(2, 32, 1, [good.clone(), vec![0; 40]].concat()), make(2, 1, 2, good.clone())] {
        assert_eq!(shades(&font, 5, 16.0).3.len(), 0);
    }
    assert_eq!(shades(&make(2, 1, 3, good), 5, 16.0).3, SHAPE);
}

#[test]
fn pictures_are_made_of_others() {
    let part = |glyph: i32, x: i8, y: i8| [words(&[glyph]), vec![x as u8, y as u8]].concat();
    let small = |width: u8, height: u8, parts: &[Vec<u8>]| [vec![height, width, 1, 5, 9, 0], words(&[parts.len() as i32]), parts.concat()].concat();
    let large = |width: u8, height: u8, parts: &[Vec<u8>]| [vec![height, width, 1, 5, 9, 0, 0, 0], words(&[parts.len() as i32]), parts.concat()].concat();
    let (mut ranges, mut out) = glyphs(2, 2, &[(5, [&SMALL[..], &[0b1010_1100]].concat())]);
    for (glyph, format, data) in [(6, 8, small(4, 3, &[part(5, 0, 0), part(5, 1, 1)])), (7, 9, large(3, 2, &[part(6, -1, -1)])), (3, 8, small(3, 2, &[part(5, 0, 0), part(4, 0, 0)])), (4, 9, large(3, 2, &[part(3, 0, 0)])), (2, 8, small(3, 2, &[part(9, 0, 0)]))] {
        ranges.push(one(glyph, format, out.len(), data.len()));
        out.extend(data);
    }
    let font = gray(&[size(16, 1, ranges)], out);
    assert_eq!(shades(&font, 6, 16.0), (1, -5, 4, vec![255, 0, 255, 0, 0, 255, 255, 255, 0, 0, 255, 255]));
    // Parts of parts, cut at the edges.
    assert_eq!(shades(&font, 7, 16.0), (1, -5, 3, vec![255, 255, 255, 0, 255, 255]));
    // Two that contain each other, and one with an unknown part.
    for glyph in [2, 3, 4] { assert_eq!(shades(&font, glyph, 16.0), shades(&font_of(&[]), glyph, 16.0)); }
    // Parts that repeat until they cost too much.
    let many = |glyph: i32| large(255, 255, &vec![part(glyph, 0, 0); 400]);
    let (mut ranges, mut out) = glyphs(2, 9, &[(6, many(7)), (7, many(8)), (8, many(5))]);
    let whole = [vec![255, 255, 0, 0, 0], vec![255; 255 * 32]].concat();
    ranges.push(one(5, 1, out.len(), whole.len()));
    out.extend(whole);
    assert_eq!(shades(&gray(&[size(16, 1, ranges)], out), 6, 16.0).3.len(), 0);
}

#[test]
fn black_and_white_pictures_are_for_text_without_shades() {
    let make = |depth: u8, rows: Vec<u8>, ranges: Option<&[i32]>| {
        let (places, data) = glyphs(2, 1, &[(2, [&SMALL[..], &rows].concat()), (5, [&SMALL[..], &rows].concat())]);
        let mut more = vec![(b"EBLC", locator(2, &[size(16, depth, places)])), (b"EBDT", data)];
        if let Some(ranges) = ranges { more.push((b"gasp", words(ranges))); }
        font_of(&more)
    };
    let one = || vec![0b1010_0000, 0b0110_0000];
    let picture = (1, -5, 3, SHAPE.to_vec());
    let outline = shades(&font_of(&[]), 2, 16.0);
    assert_ne!(outline, picture);
    // No shades up to 12 pixels and from 15 to 16, and shades between and after.
    let mixed: &[i32] = &[0, 4, 12, 1, 14, 3, 16, 1, 0xffff, 3];
    assert_eq!(shades(&make(1, one(), Some(mixed)), 2, 16.0), picture);
    for smooth in [None, Some(&[0, 1, 0xffff, 2][..]), Some(&[0, 2, 15, 1, 0xffff, 3])] {
        let font = make(1, one(), smooth);
        assert_eq!(shades(&font, 2, 16.0), outline, "{smooth:?}");
        // A glyph without an outline has nothing else.
        assert_eq!(shades(&font, 5, 16.0), picture, "{smooth:?}");
    }
    // Pictures with shades of their own stay.
    assert_eq!(shades(&make(8, SHAPE.to_vec(), None), 2, 16.0), picture);
}

#[test]
fn colored_pictures_come_before_outlines() {
    let colors = [RED, GREEN, BLUE, 0, 0x80ff0000, RED];
    let packed = png(3, &colors, &[]);
    let with = |head: &[u8]| [head, &long(packed.len() as u32), &packed].concat();
    for (format, data) in [(17, with(&SMALL)), (18, with(&LARGE))] {
        let (ranges, data) = glyphs(3, format, &[(2, data)]);
        let font = colored(&[size(16, 32, ranges)], data);
        assert!(font.has_colors());
        let image = color(&font, 2, 16.0).unwrap();
        assert_eq!((image.left, image.top, image.width, image.height, image.foreground), (1, -5, 3, 2, false));
        assert_eq!(image.pixels, colors);
        assert!(color(&font, 3, 16.0).is_none());
    }
    let data = [words(&[3, 0]), long(packed.len() as u32), packed.clone()].concat();
    let table = [head(2, 19, 4), long(4 + packed.len() as u32), LARGE.to_vec()].concat();
    assert_eq!(color(&colored(&[size(16, 32, vec![([2, 2], table)])], data), 2, 16.0).unwrap().pixels, colors);
    // Blue, green, red and alpha, where the alpha is part of the others, and
    // shades in the color of the text.
    let (ranges, data) = glyphs(3, 1, &[(2, [&[1, 3, 0, 1, 9][..], &[0, 128, 0, 128, 0, 0, 255, 255, 9, 9, 9, 0]].concat())]);
    assert_eq!(color(&colored(&[size(16, 32, ranges)], data), 2, 16.0).unwrap().pixels, [0x8000ff00, RED, 0]);
    let (ranges, data) = glyphs(3, 2, &[(2, [&SMALL[..], &[0b1010_1100]].concat())]);
    let image = color(&colored(&[size(16, 1, ranges)], data), 2, 16.0).unwrap();
    assert_eq!((image.pixels, image.foreground), (vec![INK, TEXT, INK, TEXT, INK, INK], true));
    // A picture with other chunks, another size, or damage is not used.
    let wrong = [png(3, &colors, &chunk(b"gAMA", &[0, 0, 0, 9])), png(2, &colors, &[]), packed[..packed.len() - 13].to_vec(), [&packed[..60], &[1], &packed[61..]].concat(), b"GIF89a".to_vec()];
    for wrong in wrong {
        let (ranges, data) = glyphs(3, 17, &[(2, [&SMALL[..], &long(wrong.len() as u32), &wrong].concat())]);
        let font = colored(&[size(16, 32, ranges)], data);
        assert!(color(&font, 2, 16.0).is_none() && !shades(&font, 2, 16.0).3.is_empty());
    }
}

#[test]
fn the_best_size_is_scaled() {
    // The color tells the size: 10, 20, 40 and 80 pixels.
    let sides = [40, 10, 80, 20];
    let shades = |side: u8| 0xff00_0000 | u32::from(side);
    let square = |side: u8, color: u32| { let image = png(side.into(), &vec![color; usize::from(side).pow(2)], &[]); [&[side, side, 0, side, 0][..], &long(image.len() as u32), &image].concat() };
    let mut out = words(&[3, 0]);
    let sizes: Vec<Size> = sides.iter().map(|side| {
        let data = square(*side, shades(*side));
        let range = one(if *side == 80 { 6 } else { 5 }, 17, out.len(), data.len());
        out.extend(data);
        size(*side, 32, vec![range])
    }).collect();
    let font = colored(&sizes, out);
    // The next larger one, or the largest one. A size without the glyph does
    // not count.
    for (wanted, side) in [(5.0, 10), (10.0, 10), (11.0, 20), (20.5, 40), (40.0, 40), (100.0, 40)] {
        let image = color(&font, 5, wanted).unwrap();
        let count = wanted.round() as usize;
        assert_eq!((image.left, image.top, image.width, image.height), (0, -(count as i32), count, count), "{wanted}");
        assert!(image.pixels.iter().all(|pixel| *pixel == shades(side)), "{wanted}");
    }
    assert_eq!(color(&font, 6, 5.0).unwrap().pixels, vec![shades(80); 25]);
    // Sizes that are not square.
    let order = |sizes: &[[f64; 2]], wanted| sorted(sizes.iter().map(|size| (*size, 96, ())).collect(), wanted).into_iter().map(|size| size.0).collect::<Vec<_>>();
    assert_eq!(order(&[[8.0, 40.0], [30.0, 20.0], [0.0, 16.0], [16.0, 24.0], [12.0, 12.0]], 16.0), [[16.0, 24.0], [30.0, 20.0], [12.0, 12.0], [8.0, 40.0]]);
}

#[test]
fn light_is_mixed_when_sizes_change() {
    // Two pixels become one, with the average of their light and alpha.
    assert_eq!(resized(&[0xffff_ffff, 0xff00_0000], [2, 1], [1, 1]), [0xffbc_bcbc]);
    assert_eq!(resized(&[RED, 0], [2, 1], [1, 1]), [0x80ff_0000]);
    // Larger pictures pass from one color to the next one, and edges stay.
    let wide = resized(&[0xffff_ffff, 0xff00_0000], [1, 2], [2, 4]);
    assert_eq!(wide.iter().step_by(2).map(|pixel| pixel & 255).collect::<Vec<_>>(), [255, 225, 137, 0]);
    assert!(wide.chunks(2).all(|row| row[0] == row[1] && row[0] >> 24 == 255));
    assert_eq!((resized(&[], [0, 3], [0, 9]).len(), resized(&[BLUE; 35], [7, 5], [3, 11])), (0, vec![BLUE; 33]));
}

#[test]
fn sizes_are_made_as_the_font_says() {
    let (ranges, data) = glyphs(2, 1, &[(5, [&[2, 2, 1, 3, 9][..], &[0b1100_0000, 0b1100_0000]].concat())]);
    let record = |target: [u8; 2], other: [u8; 2]| [vec![0; 24], target.to_vec(), other.to_vec()].concat();
    let scales = [words(&[2, 0]), long(4), record([15, 15], [9, 9]), record([20, 30], [10, 10]), record([20, 20], [10, 10]), record([25, 25], [10, 10])].concat();
    let tables = |scales: Vec<u8>| font_of(&[(b"EBLC", locator(2, &[size(10, 1, ranges.clone())])), (b"EBDT", data.clone()), (b"EBSC", scales)]);
    let font = tables(scales.clone());
    assert_eq!([10.0, 20.0, 25.0].map(|size| shades(&font, 5, size)), [(1, -3, 2, vec![255; 4]), (2, -6, 4, vec![255; 16]), (3, -8, 5, vec![255; 25])]);
    // Size 15 names one that does not exist, and nothing names 30.
    for size in [15.0, 30.0] { assert_eq!(shades(&font, 5, size).3.len(), 0); }
    let mut other = scales;
    other[1] = 3;
    assert_eq!(shades(&tables(other), 5, 20.0).3.len(), 0);
}

#[test]
fn pictures_of_the_other_table_have_kinds() {
    let square = |color: u32| png(2, &[color; 4], &[]);
    let one_size = |flags: i32, glyphs: Vec<(usize, Vec<u8>)>| font_of(&[(b"sbix", own_table(flags, &[(20, 72, glyphs)]))]);
    // Glyph 2 has its outline from (100, 0), and glyph 3 from (300, 200). The
    // offsets count from there, and from the pen where no outline is.
    let font = one_size(1, vec![(2, picture([1, -1], b"png ", square(RED))), (3, picture([0, 0], b"png ", square(GREEN))), (5, picture([3, 4], b"png ", square(BLUE))), (6, picture([0, 0], b"dupe", words(&[7]))), (7, picture([1, 0], b"dupe", words(&[5])))]);
    let place = |image: &ColorBitmap| (image.left, image.top, image.width, image.height, image.pixels[0]);
    assert_eq!([2, 3, 5].map(|glyph| place(&color(&font, glyph, 20.0).unwrap())), [(3, -1, 2, 2, RED), (6, -6, 2, 2, GREEN), (3, -6, 2, 2, BLUE)]);
    assert_eq!([6, 7].map(|glyph| place(&color(&font, glyph, 20.0).unwrap())), [(3, -6, 2, 2, BLUE); 2]);
    assert_eq!(place(&color(&font, 5, 40.0).unwrap()), (6, -12, 4, 4, BLUE));
    assert!(color(&font, 4, 20.0).is_none() && !shades(&font, 4, 20.0).3.is_empty());
    // Data can be filled up to a multiple of some bytes.
    for more in 1..5 {
        let filled = [square(RED), vec![0; more]].concat();
        assert_eq!(color(&one_size(1, vec![(5, picture([0, 0], b"png ", filled))]), 5, 20.0).unwrap().pixels, [RED; 4]);
    }
    // The kind has to be known and that of the data, and glyphs that name each
    // other have no picture.
    let gif = b"GIF89a\x01\0\x01\0\0\0\0;".to_vec();
    let font = one_size(1, vec![(2, picture([0, 0], b"jpg ", square(RED))), (3, picture([0, 0], b"png ", gif)), (4, picture([0, 0], b"pdf ", square(RED))), (5, picture([0, 0], b"dupe", words(&[6]))), (6, picture([0, 0], b"dupe", words(&[5]))), (7, picture([0, 0], b"dupe", words(&[999])))]);
    assert!((0..8).all(|glyph| color(&font, glyph, 20.0).is_none()));
    // The outline comes on top when the font asks for it. Without one there is
    // the picture alone.
    let both = |flags| { let font = one_size(flags, vec![(4, picture([1, 0], b"png ", square(RED))), (5, picture([0, 0], b"png ", square(RED)))]); [4, 5].map(|glyph| color(&font, glyph, 20.0).unwrap()) };
    let [with, without] = both(3);
    let at = |x: i32, y: i32| with.pixels[(y - with.top) as usize * with.width + (x - with.left) as usize];
    assert!(with.foreground);
    assert_eq!([(0, -2), (1, -2), (2, -2), (0, -1), (1, -1), (2, -1)].map(|(x, y)| at(x, y)), [INK, INK, RED, INK, INK, RED]);
    assert_eq!(with.pixels.iter().filter(|pixel| **pixel >> 24 != 0).count(), 6);
    assert_eq!((without.pixels, without.foreground), (vec![RED; 4], false));
    assert_eq!(both(1)[0].pixels, [RED; 4]);
}

#[test]
fn contours_can_begin_and_end_with_control_points() {
    let font = Font::parse(&curved_fixture()).unwrap();
    // The picture begins at the corner of the curves.
    let place = |glyph: u16| color(&font, glyph, 20.0).map(|image| (image.left, image.top, image.pixels));
    assert_eq!([place(2), place(3)], [Some((-4, 3, vec![RED; 4])), Some((0, -2, vec![RED; 4]))]);
    // Other weights take the edges from the curves as well.
    let heavy = font.instance(&[(*b"wght", 900.0)]).unwrap();
    let edges = |glyph: u16| heavy.bounds(glyph).unwrap().map(|edge| (edge * 1000.0).round());
    assert_eq!([edges(2), edges(3)], [[-200.0, -233.0, 300.0, 400.0], [0.0, 0.0, 400.0, 400.0]]);
}

#[test]
fn the_density_decides_between_equal_sizes() {
    let shown = |sizes: &[(i32, i32, u32)], glyph: u16, size: f32| {
        let sizes: Vec<_> = sizes.iter().map(|(side, density, color)| (*side, *density, vec![(5, picture([0, 0], b"png ", png(1, &[*color], &[])))])).collect();
        color(&font_of(&[(b"sbix", own_table(1, &sizes))]), glyph, size).map(|image| image.pixels[0])
    };
    let sizes = [(20, 300, RED), (20, 72, GREEN), (20, 144, BLUE), (64, 96, INK)];
    assert_eq!([20.0, 18.0, 30.0].map(|size| shown(&sizes, 5, size)), [Some(GREEN), Some(GREEN), Some(INK)]);
    // The first one counts when the distance is the same.
    assert_eq!([[RED, BLUE], [BLUE, RED]].map(|[a, b]| shown(&[(20, 90, a), (20, 102, b)], 5, 20.0)), [Some(RED), Some(BLUE)]);
}

#[test]
fn a_size_of_the_font_comes_first() {
    let square = |color: u32| png(1, &[color], &[]);
    let (ranges, data) = glyphs(3, 17, &[(5, [&[1, 1, 0, 1, 0][..], &long(square(RED).len() as u32), &square(RED)].concat())]);
    let (gray_ranges, gray_data) = glyphs(2, 2, &[(5, [&SMALL[..], &[0b1010_1100]].concat())]);
    let own = own_table(1, &[(20, 72, vec![(5, picture([0, 0], b"png ", square(GREEN)))])]);
    let font = font_of(&[(b"CBLC", locator(3, &[size(10, 32, ranges)])), (b"CBDT", data), (b"sbix", own), (b"EBLC", locator(2, &[size(20, 1, gray_ranges.clone()), size(30, 1, gray_ranges)])), (b"EBDT", gray_data)]);
    let first = |size: f32| color(&font, 5, size).map(|image| image.pixels[0]);
    assert_eq!([10.0, 15.0, 20.0, 30.0].map(first), [Some(RED), Some(RED), Some(GREEN), None]);
    assert_eq!(shades(&font, 5, 30.0).3, SHAPE);
    // A page rule that makes glyphs larger asks for another size.
    let larger = Arc::new(font).measured(2.0, [None; 3]);
    assert_eq!([5.0, 10.0, 15.0].map(|size| color(&larger, 5, size).map(|image| image.pixels[0])), [Some(RED), Some(GREEN), None]);
}

#[test]
fn a_font_can_have_pictures_only() {
    let bare = |more: Vec<(&[u8; 4], Vec<u8>)>| {
        let mut all = tables();
        for name in [b"glyf", b"loca"] { all.remove(name); }
        all.extend(more.into_iter().map(|(name, data)| (*name, data)));
        Font::parse(&sfnt(all))
    };
    assert!(bare(Vec::new()).is_err());
    let (ranges, data) = glyphs(3, 17, &[(2, [&SMALL[..], &long(png(3, &[RED; 6], &[]).len() as u32), &png(3, &[RED; 6], &[])].concat())]);
    let font = bare(vec![(b"CBLC", locator(3, &[size(16, 32, ranges)])), (b"CBDT", data)]).unwrap();
    assert_eq!(color(&font, font.glyph_index('A'), 16.0).unwrap().pixels, [RED; 6]);
    // The other glyphs are blank, and all of them keep their width.
    let other = font.glyph_index('V');
    assert!(color(&font, other, 16.0).is_none() && shades(&font, other, 16.0).3.is_empty() && font.bounds(other).is_none());
    assert_eq!(font.advance(other, 16.0), Font::parse(&sfnt(tables())).unwrap().advance(other, 16.0));
}

#[test]
fn pictures_have_edges_where_no_outline_is() {
    let [red, gray] = [true, false].map(|red| Font::parse(&pictures_only(red)).unwrap());
    let glyph = red.glyph_index('A');
    // Three by two pixels at size 16, one to the right and three up.
    for _ in 0..2 { assert_eq!(red.bounds(glyph), Some([1.0 / 16.0, 3.0 / 16.0, 4.0 / 16.0, 5.0 / 16.0])); }
    assert_eq!((red.bounds(red.glyph_index('V')), red.bounds(999)), (None, None));
    // Measures of the page count for them too.
    let half = Arc::new(red.clone()).measured(0.5, [None; 3]);
    assert_eq!(half.bounds(glyph), Some([1.0 / 32.0, 3.0 / 32.0, 4.0 / 32.0, 5.0 / 32.0]));
    // Shades take the color of the text. An outline comes before them here.
    let shown = gray.picture(glyph, 16.0, TEXT).unwrap();
    assert_eq!((shown.left, shown.top, shown.foreground, shown.pixels), (1, -5, true, [INK, 0, INK, 0, INK, INK].map(|pixel| if pixel == 0 { TEXT } else { pixel }).to_vec()));
    let both = Font::parse(&crate::font::tests::fixture_font_with(&[], one_picture(false))).unwrap();
    assert!(both.has_pictures() && !both.has_colors() && both.picture(glyph, 16.0, TEXT).is_none());
}

#[test]
fn damage_ends_at_the_glyph() {
    let (ranges, data) = glyphs(2, 2, &[(5, [&SMALL[..], &[0b1010_1100]].concat())]);
    let places = locator(2, &[size(16, 1, ranges)]);
    let own = own_table(3, &[(20, 72, vec![(5, picture([0, 0], b"png ", png(1, &[RED], &[])))])]);
    let read = |places: Vec<u8>, own: Vec<u8>| { let font = font_of(&[(b"EBLC", places), (b"EBDT", data.clone()), (b"sbix", own)]); for size in [16.0, 20.0, 33.0] { let _ = (color(&font, 5, size), font.rasterize(5, size)); } };
    for index in 0..places.len() { for value in [0, 1, 0x7f, 0xff] { let mut wrong = places.clone(); wrong[index] = value; read(wrong, own.clone()); } }
    for index in 0..own.len() { for value in [0, 1, 0x7f, 0xff] { let mut wrong = own.clone(); wrong[index] = value; read(places.clone(), wrong); } }
    for end in 0..places.len() { read(places[..end].to_vec(), own[..end.min(own.len())].to_vec()); }
    // Many sizes that all have the same long list of ranges, and none of them
    // the glyph.
    let mut wide = [words(&[2, 0]), long(20000)].concat();
    let record = [long(8 + 48 * 20000), long(0), long(u32::MAX), long(0), vec![0; 24], words(&[0, 9]), vec![16, 16, 1, 1]].concat();
    for _ in 0..20000 { wide.extend(&record); }
    wide.extend(vec![0; 1 << 20]);
    let start = std::time::Instant::now();
    read(wide, own);
    assert!(start.elapsed() < std::time::Duration::from_secs(20));
}

#[test]
fn pictures_can_be_jpeg_and_tiff() {
    // One block without any differences, which is the middle shade.
    let jpeg = [&[0xff, 0xd8, 0xff, 0xdb, 0, 67, 0][..], &[1; 64], &[0xff, 0xc0, 0, 11, 8, 0, 8, 0, 8, 1, 1, 0x11, 0],
        &[0xff, 0xc4, 0, 20, 0, 1], &[0; 16], &[0xff, 0xc4, 0, 20, 0x10, 1], &[0; 16], &[0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0, 0x3f, 0xff, 0xd9]].concat();
    // Two shades next to each other after the only directory.
    let entry = |tag: u16, value: u16| [tag.to_le_bytes(), 3u16.to_le_bytes(), [1, 0], [0; 2], value.to_le_bytes(), [0; 2]].concat();
    let entries = [(256, 2), (257, 1), (258, 8), (259, 1), (262, 1), (273, 122), (277, 1), (278, 1), (279, 2)];
    let tiff = [b"II*\0\x08\0\0\0\x09\0".to_vec(), entries.iter().flat_map(|(tag, value)| entry(*tag, *value)).collect(), vec![0; 4], vec![0x40, 0xc0]].concat();
    let font = font_of(&[(b"sbix", own_table(1, &[(20, 72, vec![(5, picture([0, 0], b"jpg ", jpeg.clone())), (6, picture([0, 0], b"tiff", tiff.clone())), (7, picture([0, 0], b"tiff", jpeg))])]))]);
    let image = color(&font, 5, 20.0).unwrap();
    assert_eq!((image.width, image.height, image.pixels), (8, 8, vec![0xff80_8080; 64]));
    let image = color(&font, 6, 20.0).unwrap();
    assert_eq!((image.width, image.height, image.pixels), (2, 1, vec![0xff40_4040, 0xffc0_c0c0]));
    assert!(color(&font, 7, 20.0).is_none());
}
