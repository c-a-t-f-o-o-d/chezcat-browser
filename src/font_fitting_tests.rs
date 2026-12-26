//! Fonts with programs that are written here, byte by byte.
use super::super::tests::{put16, sfnt, tables};
use super::super::variations::tests::{fvar, gvar, packed_deltas, packed_points, store, tuple, words, WEIGHT};
use super::*;

const FULL: Wish = Wish { grid: true, gray: true };

/// A glyph with contours of straight lines and a program.
pub(in crate::font) fn glyph(contours: &[&[(i32, i32)]], program: &[u8]) -> Vec<u8> {
    let points: Vec<_> = contours.iter().copied().flatten().copied().collect();
    let edge = |side: fn(&(i32, i32)) -> i32, most: bool| { let all = points.iter().map(side); if most { all.max() } else { all.min() }.unwrap() };
    let mut out = words(&[contours.len() as i32, edge(|p| p.0, false), edge(|p| p.1, false), edge(|p| p.0, true), edge(|p| p.1, true)]);
    let mut last = -1;
    for contour in contours { last += contour.len() as i32; out.extend(words(&[last])); }
    out.extend(words(&[program.len() as i32]));
    out.extend(program);
    out.extend(points.iter().map(|_| 1u8));
    for side in [|p: &(i32, i32)| p.0, |p: &(i32, i32)| p.1] {
        let mut before = 0;
        for point in &points { out.extend(words(&[side(point) - before])); before = side(point); }
    }
    out
}

/// Flags, glyph and two offsets of each part, and a program for the whole.
fn composite(parts: &[(i32, i32, [i32; 2])], program: &[u8]) -> Vec<u8> {
    let mut out = words(&[-1, 0, 0, 0, 0]);
    for (index, (flags, glyph, [x, y])) in parts.iter().enumerate() {
        out.extend(words(&[flags | 1 | if index + 1 < parts.len() { 0x20 } else { 0x100 }, *glyph, *x, *y]));
    }
    out.extend(words(&[program.len() as i32]));
    out.extend(program);
    out
}

/// A font of 1000 units with these glyphs from the third one on. Its tables
/// have room for four cells of storage and eight points of the twilight zone.
pub(in crate::font) fn data(glyphs: &[Vec<u8>], more: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut all = tables();
    let (mut glyf, mut loca) = (Vec::new(), vec![0u8; 8]);
    for index in 0..6 {
        loca.extend((glyf.len() as u32).to_be_bytes());
        if let Some(glyph) = glyphs.get(index) { glyf.extend(glyph); }
        while glyf.len() % 4 != 0 { glyf.push(0); }
    }
    loca.extend((glyf.len() as u32).to_be_bytes());
    all.insert(*b"glyf", glyf);
    all.insert(*b"loca", loca);
    let maxp = all.get_mut(b"maxp").unwrap();
    for (at, value) in [(14, 2), (16, 8), (18, 4), (20, 8), (24, 32)] { put16(maxp, at, value); }
    more.iter().for_each(|(tag, data)| { all.insert(**tag, data.clone()); });
    sfnt(all)
}

fn font(glyphs: &[Vec<u8>], more: &[(&[u8; 4], Vec<u8>)]) -> Font { Font::parse(&data(glyphs, more)).unwrap() }

/// A bar from 110 to 290 units and up to 720 units. At 16 pixels its sides
/// are at 1.76 and 4.64 and its upper side is at 11.52.
const BAR: &[(i32, i32)] = &[(110, 0), (110, 720), (290, 720), (290, 0)];
/// The left side to the grid, then the other one at the rounded distance, and
/// the rest after them. The same for the height.
const TO_GRID: &[u8] = &[0x01, 0xb0, 0, 0x2f, 0xb0, 3, 0xc4, 0x31, 0x00, 0xb0, 0, 0x2f, 0xb0, 1, 0xc4, 0x30];

/// A font whose letter A is a bar that nearly fills its place. At 16 pixels it
/// is 9.6 wide in a place of 10.88, and its program makes that 10.
pub(crate) fn fitted_bars() -> Vec<u8> {
    data(&[glyph(&[&[(40, 0), (40, 720), (640, 720), (640, 0)]], TO_GRID)], &[(b"prep", vec![0xb0, 0, 0x21])])
}

/// A table that asks for text without shades at every size.
pub(crate) fn plain_sizes() -> ([u8; 4], Vec<u8>) { (*b"gasp", gasp(0, &[(0xffff, 1)])) }

fn places(font: &Font, glyph: u16, size: f32) -> Option<Vec<[f32; 2]>> {
    font.fitted(glyph, size, FULL).0.map(|outline| outline.points.iter().map(|point| [point.x, point.y]).collect())
}

/// The edges of a bar.
fn edges(font: &Font, glyph: u16, size: f32) -> Option<[f32; 4]> {
    places(font, glyph, size).map(|all| [all[0][0], all[0][1], all[2][0], all[2][1]])
}

#[test]
fn glyph_programs_bring_the_outline_to_the_grid() {
    let program = [(b"prep", vec![0xb0, 0, 0x21])];
    let (fitted, plain) = (font(&[glyph(&[BAR], TO_GRID)], &program), font(&[glyph(&[BAR], TO_GRID)], &[]));
    assert_eq!(edges(&fitted, 2, 16.0), Some([2.0, 0.0, 5.0, 12.0]));
    let shades = |font: &Font| font.rasterize(2, 16.0).unwrap().coverage.into_iter().filter(|cover| !matches!(cover, 0 | 255)).count();
    assert_eq!(shades(&fitted), 0);
    // A font without any program of its own is drawn from its outline, as
    // before, and so is a glyph without one. The advance is the linear one.
    assert_eq!(edges(&plain, 2, 16.0), None);
    assert!(shades(&plain) > 20);
    assert_eq!(edges(&font(&[glyph(&[BAR], &[])], &program), 2, 16.0), None);
    assert_eq!(fitted.rasterize(2, 16.0).unwrap().advance, plain.advance(2, 16.0));
    // Vector consumers and pictures between pixels keep the outline.
    assert_eq!(fitted.contours(2).unwrap(), plain.contours(2).unwrap());
    assert_eq!(fitted.coverage(2, [16.0; 2], [0.5; 2]).unwrap().coverage, plain.coverage(2, [16.0; 2], [0.5; 2]).unwrap().coverage);
}

#[test]
fn programs_find_the_width_of_a_glyph_on_whole_pixels() {
    // The place of the letter is 10.88 pixels wide, which its program sees as
    // 11. Points 2 and 3 go there, and point 1 to the top of the line.
    let program = [0x01, 0xb0, 5, 0x10, 0xb1, 2, 3, 0x3c, 0x3c, 0x00, 0xb0, 6, 0x10, 0xb0, 1, 0x3c];
    let shown = font(&[glyph(&[BAR], &program)], &[(b"prep", vec![0x22])]);
    let all = places(&shown, 2, 16.0).unwrap();
    assert_eq!((all[2][0], all[3][0], all[0][0]), (11.0, 11.0, 1.765625));
    assert_eq!(all[1][1].fract(), 0.0);
    // A distance in the outline is the one before that: 4.64 and 10.88.
    let far = font(&[glyph(&[BAR], &[0x01, 0xb0, 5, 0x10, 0xb0, 3, 0xc0])], &[(b"prep", vec![0x22])]);
    assert_eq!(places(&far, 2, 16.0).unwrap()[3][0], 11.0 - 399.0 / 64.0);
    // A stroke of one pixel beside that place is one pixel wide in plain
    // black. The place of glyph 7 is 700 units wide, 10.5 pixels at 15: there
    // the stroke would cover the centers of two pixels.
    let shift = |point: u8| [0xb0, point, 0xb8, 0xff, 0xc0, 0x38];
    let stroke = [&[0x01, 0xb0, 5, 0x10, 0xb1, 0, 1, 0x3c, 0x3c, 0xb1, 2, 3, 0x3c, 0x3c][..], &shift(0), &shift(1)].concat();
    let (tag, plain) = plain_sizes();
    let plain = font(&vec![glyph(&[BAR], &stroke); 6], &[(b"prep", vec![0x22]), (&tag, plain)]);
    assert_eq!(plain.advance(7, 15.0), 10.5);
    for size in [14.0, 15.0, 16.0] {
        let picture = plain.rasterize(7, size).unwrap();
        let row = picture.height / 2 * picture.width;
        assert_eq!(picture.coverage[row..row + picture.width].iter().filter(|&&cover| cover == 255).count(), 1, "{size}");
    }
}

#[test]
fn a_failed_program_leaves_the_plain_outline() {
    let good = glyph(&[BAR], TO_GRID);
    let prep = vec![0xb0, 0, 0x21];
    let plain = font(&[good.clone()], &[]).rasterize(2, 16.0).unwrap();
    // The glyph, the font program, the control program, half a control value,
    // too many of them, and a point far away.
    let away = [0x01, 0xb8, 0x7f, 0xff, 0xb8, 0x7f, 0xff, 0x63, 0xb0, 0, 0x23, 0x38];
    for (index, wrong) in [
        font(&[glyph(&[BAR], &[TO_GRID, &[0x21][..]].concat())], &[(b"prep", prep.clone())]),
        font(&[good.clone()], &[(b"fpgm", vec![0x21]), (b"prep", prep.clone())]),
        font(&[good.clone()], &[(b"prep", vec![0x21])]),
        font(&[good.clone()], &[(b"prep", prep.clone()), (b"cvt ", vec![0, 1, 2])]),
        font(&[good.clone()], &[(b"prep", prep.clone()), (b"cvt ", vec![0; 2 * MAX_VALUES + 2])]),
        font(&[glyph(&[BAR], &away)], &[(b"prep", prep.clone())]),
    ].iter().enumerate() {
        // The last one ends well, but nobody could draw it.
        assert_eq!(edges(wrong, 2, 16.0).is_some(), index == 5, "{index}");
        let bitmap = wrong.rasterize(2, 16.0).unwrap();
        assert_eq!((bitmap.left, bitmap.top, &bitmap.coverage), (plain.left, plain.top, &plain.coverage), "{index}");
    }
    assert!(edges(&font(&[good.clone()], &[(b"prep", prep.clone()), (b"cvt ", vec![0; 2 * MAX_VALUES])]), 2, 16.0).is_some());
    // The next glyph of the font is fitted again.
    let mixed = font(&[glyph(&[BAR], &[0x21]), good], &[(b"prep", prep)]);
    assert_eq!((edges(&mixed, 2, 16.0), edges(&mixed, 3, 16.0)), (None, Some([2.0, 0.0, 5.0, 12.0])));
}

/// A table of ranges.
fn gasp(version: i32, ranges: &[(i32, i32)]) -> Vec<u8> {
    let mut out = words(&[version, ranges.len() as i32]);
    ranges.iter().for_each(|range| out.extend(words(&[range.0, range.1])));
    out
}

#[test]
fn ranges_choose_the_grid_and_the_shades() {
    let with = |table: Vec<u8>| font(&[glyph(&[BAR], TO_GRID)], &[(b"prep", vec![0x22]), (b"gasp", table)]);
    let wish = |font: &Font, ppem: f64| { let wish = font.wish(ppem); (wish.grid, wish.gray) };
    let ranges = [(8, 2), (16, 1), (20, 0), (0xffff, 3)];
    for version in [0, 1, 2] {
        let font = with(gasp(version, &ranges));
        // The first range that reaches the size. Parts of a pixel round up.
        let found: Vec<_> = [7.5, 8.0, 8.01, 16.0, 16.5, 20.0, 20.1, 400.0].iter().map(|&ppem| wish(&font, ppem)).collect();
        assert_eq!(found, [(false, true), (false, true), (true, false), (true, false), (false, false), (false, false), (true, true), (true, true)]);
    }
    // The two flags for ClearType are neither the grid nor the shades.
    assert_eq!(wish(&with(gasp(1, &[(0xffff, 4 | 8)])), 12.0), (false, false));
    assert_eq!(wish(&with(gasp(1, &[(0xffff, 2 | 4 | 8)])), 12.0), (false, true));
    // No table, one that ends early, one out of order and one without a last
    // range: every size is fitted and has shades.
    assert_eq!(font(&[], &[]).wish(12.0), FULL);
    let mut short = gasp(1, &ranges);
    short.truncate(12);
    for table in [short, gasp(1, &[(16, 1), (8, 0), (0xffff, 0)]), gasp(1, &[(8, 0)]), vec![0], Vec::new()] { assert_eq!(with(table).wish(12.0), FULL); }

    // What is drawn: shades of the outline, whole pixels on the grid, whole
    // pixels of the outline, and the grid with shades.
    let font = with(gasp(1, &ranges));
    let shades = |size: f32| font.rasterize(2, size).unwrap().coverage.iter().any(|cover| !matches!(cover, 0 | 255));
    assert_eq!([8.0, 12.0, 18.0].map(shades), [true, false, false]);
    let area = |size: f32| font.rasterize(2, size).unwrap().coverage.iter().filter(|cover| **cover != 0).count();
    // At 18 pixels the plain bar goes from 1.98 to 5.22 and up to 12.96.
    assert_eq!((area(12.0), area(18.0)), (2 * 9, 3 * 13));
}

#[test]
fn compact_outlines_have_shades_or_whole_pixels() {
    // Their hints are no TrueType programs, whatever other tables say.
    let program = (*b"prep", vec![0x21]);
    for two in [false, true] {
        let draw = |ranges: &[(i32, i32)]| Font::parse(&super::super::cff::tests::letter_font_with(two, vec![(*b"gasp", gasp(0, ranges)), program.clone()])).unwrap().rasterize(2, 20.0).unwrap();
        let (gray, plain) = (draw(&[(0xffff, 3)]), draw(&[(0xffff, 1)]));
        assert_eq!((gray.width, gray.height), (plain.width, plain.height));
        assert!(gray.coverage.iter().any(|cover| !matches!(cover, 0 | 255)));
        assert!(plain.coverage.iter().all(|cover| matches!(cover, 0 | 255)));
        // Pixels that are inside are the same in both.
        assert!(gray.coverage.iter().zip(&plain.coverage).all(|(gray, plain)| *gray != 255 || *plain == 255));
    }
}

#[test]
fn page_rules_and_instances_change_the_size_that_counts() {
    // A page rule draws the glyphs twice as large.
    let base = Arc::new(font(&[glyph(&[BAR], TO_GRID)], &[(b"prep", vec![0x22]), (b"gasp", gasp(1, &[(12, 2), (0xffff, 1)]))]));
    let gray = |font: &Font, size: f32| font.rasterize(2, size).unwrap().coverage.iter().any(|cover| !matches!(cover, 0 | 255));
    assert_eq!((gray(&base, 10.0), gray(&base.measured(2.0, [None; 3]), 10.0), gray(&base, 20.0)), (true, false, false));
    assert_eq!(edges(&base.measured(2.0, [None; 3]), 2, 8.0), Some([2.0, 0.0, 5.0, 12.0]));
    // MVAR moves the first limit by eight. The last one has no limit.
    let store = store(&[&[[0.0, 1.0, 1.0]]], &[&[8], &[-9]]);
    let mut changes = words(&[1, 0, 0, 8, 2, 28]);
    for (tag, item) in [(b"gsp0", 0), (b"gsp1", 1)] { changes.extend(tag); changes.extend(words(&[0, item])); }
    changes.extend(store);
    let font = font(&[], &[(b"fvar", fvar(&[WEIGHT])), (b"MVAR", changes), (b"gasp", gasp(1, &[(12, 2), (0xffff, 1)]))]);
    let heavy = font.instance(&[(*b"wght", 900.0)]).unwrap();
    assert_eq!([12.0, 13.0, 20.0, 21.0, 65535.0].map(|ppem| (font.wish(ppem).gray, heavy.wish(ppem).gray)), [(true, true), (false, true), (false, true), (false, false), (false, false)]);
}

#[test]
fn the_control_program_decides_about_the_others() {
    // Function 3 of the font program moves point 0 to a control value.
    let program = [0x01, 0xb1, 0, 1, 0x3f];
    let (fpgm, cvt) = (vec![0xb0, 3, 0x2c, 0xb0, 7, 0x2d], words(&[0, 200]));
    let x = |prep: &[u8], program: &[u8], size: f32| {
        let font = font(&[glyph(&[BAR], program)], &[(b"fpgm", fpgm.clone()), (b"prep", prep.to_vec()), (b"cvt ", cvt.clone())]);
        places(&font, 2, size).map(|all| all[0][0])
    };
    // 200 units are 3.2 pixels, too far from 1.76 for the usual limit.
    assert_eq!(x(&[0x22], &program, 16.0), Some(2.0));
    let wide = [0xb0, 200, 0x1d];
    assert_eq!(x(&wide, &program, 16.0), Some(3.0));
    // Selector 2: the glyphs start from the usual state. Selector 1: no glyph
    // program runs at all. Selector 3 changes nothing.
    assert_eq!(x(&[&wide[..], &[0xb1, 2, 2, 0x8e]].concat(), &program, 16.0), Some(2.0));
    assert_eq!(x(&[&wide[..], &[0xb1, 1, 1, 0x8e]].concat(), &program, 16.0), None);
    for value in [0, 4] { assert_eq!(x(&[&wide[..], &[0xb1, value, 3, 0x8e]].concat(), &program, 16.0), Some(3.0)); }
    // Directions, references and rounding start again for each glyph.
    assert_eq!(x(&[0x00, 0x7a, 0xb0, 2, 0x10, 0xb0, 0, 0x16], &[0xb0, 0, 0x2f], 16.0), Some(2.0));
    // It runs for each size: only below 20 pixels the first value is one pixel.
    let sized = [0x4b, 0xb0, 20, 0x50, 0x58, 0xb1, 1, 64, 0x44, 0x59, 0xb1, 0, 200, 0x22, 0xb0, 255, 0x1d];
    let font = font(&[glyph(&[BAR], &program)], &[(b"prep", sized.to_vec()), (b"cvt ", cvt.clone())]);
    for _ in 0..2 { assert_eq!([16.0, 24.0, 16.0].map(|size| places(&font, 2, size).unwrap()[0][0]), [1.0, 5.0, 1.0]); }
    // More sizes than a font keeps.
    for size in 10..40 { places(&font, 2, size as f32).unwrap(); }
    assert_eq!(places(&font, 2, 16.0).unwrap()[0][0], 1.0);
}

#[test]
fn programs_know_whether_the_picture_has_shades() {
    // The program moves point 0 by a pixel when it is for shades.
    let program = [0xb0, 32, 0x88, 0x58, 0xb1, 0, 64, 0x38, 0x59, 0xb0, 0, 0x2e];
    let font = font(&[glyph(&[BAR], &program)], &[(b"prep", vec![0x22])]);
    let x = |gray| font.fitted(2, 16.0, Wish { grid: true, gray }).0.unwrap().points[0].x;
    for _ in 0..2 { assert_eq!((x(true), x(false)), (177.0 / 64.0, 113.0 / 64.0)); }
}

#[test]
fn parts_are_fitted_before_the_whole() {
    let bar = glyph(&[BAR], TO_GRID);
    // The second part is 300 units to the right, which is 4.8 pixels, and
    // goes to the grid only with its flag. The first one stands on its place.
    let whole = |flags: i32, program: &[u8]| font(&[bar.clone(), composite(&[(2, 2, [0, 0]), (2 | flags, 2, [300, 0])], program)], &[(b"prep", vec![0x22])]);
    let x = |font: &Font| places(font, 3, 16.0).unwrap()[4][0];
    assert!((x(&whole(0, &[])) - 6.8).abs() < 0.01);
    assert_eq!(x(&whole(4, &[])), 7.0);
    // The program of the whole takes the fitted parts as its outline: the
    // distance is five pixels, and points count through all parts.
    let font = whole(4, &[0x01, 0xb0, 0, 0x2e, 0xb1, 4, 128, 0x3b, 0xb0, 7, 0xc0]);
    let all = places(&font, 3, 16.0).unwrap();
    assert_eq!((all[4][0], all[7][0]), (4.0, 7.0));
    // Points of the parts can meet: the lower left one on the lower right one.
    let meet = super::tests::font(&[bar.clone(), composite(&[(2, 2, [0, 0]), (0, 2, [3, 0])], &[])], &[(b"prep", vec![0x22])]);
    assert_eq!(x(&meet), 5.0);
    // The start of the line moves with the point that stands for it, here in
    // a part whose metrics the whole uses.
    let start = glyph(&[BAR], &[TO_GRID, &[0x01, 0xb1, 4, 64, 0x38][..]].concat());
    for (flags, expected) in [(2, 2.0), (2 | 0x200, 1.0)] {
        let font = super::tests::font(&[start.clone(), composite(&[(flags, 2, [0, 0])], &[])], &[(b"prep", vec![0x22])]);
        assert_eq!((places(&font, 2, 16.0).unwrap()[0][0], places(&font, 3, 16.0).unwrap()[0][0]), (1.0, expected), "{flags}");
    }
    // Glyphs that are parts of themselves have no picture at all.
    let ring = super::tests::font(&[composite(&[(2, 2, [0, 0])], &[])], &[(b"prep", vec![0x22])]);
    assert!(edges(&ring, 2, 16.0).is_none() && ring.rasterize(2, 16.0).is_err());
}

#[test]
fn what_glyphs_write_lasts_as_long_as_the_rules_say() {
    // The part adds one to storage 0 and to control value 0, and moves a point
    // of the twilight zone by a pixel. The whole shifts point 0 by all three.
    let writes = [0xb2, 0, 0, 0, 0x43, 0xb0, 64, 0x60, 0x42, 0x21, 0xb2, 0, 0, 0, 0x45, 0xb0, 64, 0x60, 0x44, 0x21,
        0x01, 0xb0, 0, 0x16, 0xb1, 1, 64, 0x38, 0xb0, 1, 0x16];
    let reads = |which: u8| match which {
        0 => vec![0x01, 0xb2, 0, 0, 0, 0x43, 0x38, 0x21],
        1 => vec![0x01, 0xb2, 0, 0, 0, 0x45, 0x38, 0x21],
        _ => vec![0x01, 0xb1, 0, 1, 0xb0, 0, 0x15, 0x46, 0xb0, 1, 0x15, 0x38],
    };
    for which in 0..3u8 {
        let glyphs = [glyph(&[BAR], &writes), composite(&[(2, 2, [0, 0])], &reads(which)), glyph(&[BAR], &reads(which))];
        let font = font(&glyphs, &[(b"prep", vec![0x22]), (b"cvt ", words(&[0]))]);
        let x = |glyph: u16| (places(&font, glyph, 16.0).unwrap()[0][0] - 1.76).round() as i32;
        // A composite glyph sees what its parts have written. Another glyph
        // sees only the twilight zone, until the control program runs again.
        assert_eq!(x(4), 0, "{which}");
        assert_eq!((x(3), x(3)), if which == 2 { (1, 2) } else { (1, 1) }, "{which}");
        assert_eq!(x(4), if which == 2 { 2 } else { 0 }, "{which}");
        for size in 20..30 { places(&font, 4, size as f32); }
        assert_eq!(x(4), 0, "{which}");
    }
}

/// A `cvar` table with one region up to the highest weight.
fn cvar(points: Option<&[usize]>, deltas: &[i32]) -> Vec<u8> {
    let own = [packed_points(points), packed_deltas(deltas)].concat();
    [words(&[1, 0, 1, 14, own.len() as i32, 0xa000u16 as i32, 0x4000]), own].concat()
}

#[test]
fn instances_have_their_own_control_values_and_points() {
    // Point 0 goes to control value 1, and the others follow.
    let program = [0x01, 0xb1, 0, 1, 0x3e, 0xb0, 3, 0xc0, 0x31];
    let build = |table: Vec<u8>| {
        let bold = [(0, 0), (0, 0), (100, 0), (100, 0), (0, 0), (50, 0), (0, 0), (0, 0)];
        let changes: Vec<Vec<_>> = (0..8).map(|index| if index == 2 { vec![tuple(&[1.0], None, &bold)] } else { Vec::new() }).collect();
        Font::parse(&data(&[glyph(&[BAR], &program)], &[(b"prep", vec![0x22]), (b"cvt ", words(&[0, 125, 0])), (b"fvar", fvar(&[WEIGHT])),
            (b"gvar", gvar(1, &changes, false)), (b"cvar", table)])).unwrap()
    };
    let sides = |font: &Font, weight: f64| edges(&font.instance(&[(*b"wght", weight)]).unwrap(), 2, 16.0).map(|edges| [edges[0], edges[2]]);
    for table in [cvar(Some(&[1]), &[125]), cvar(None, &[5, 125, 7]), cvar(Some(&[1, 1]), &[100, 25])] {
        let font = build(table);
        // The bar is 180 units wide, and 280 at the highest weight.
        assert_eq!(sides(&font, 400.0), Some([2.0, 2.0 + 184.0 / 64.0]));
        assert_eq!(sides(&font, 900.0), Some([4.0, 4.0 + 287.0 / 64.0]));
        assert_eq!(sides(&font, 650.0).unwrap()[0], 3.0);
    }
    // An entry that does not exist, and a region without its own peak, turn
    // the programs of the instance off. An unknown version counts as no table.
    let mut shared = cvar(Some(&[1]), &[125]);
    shared[10] = 0x20;
    for wrong in [cvar(Some(&[3]), &[125]), shared, cvar(None, &[5, 125])] {
        let font = build(wrong);
        assert_eq!((sides(&font, 900.0), sides(&font, 400.0)), (None, Some([2.0, 2.0 + 184.0 / 64.0])));
    }
    let mut unknown = cvar(Some(&[1]), &[125]);
    unknown[1] = 2;
    assert_eq!(sides(&build(unknown), 900.0).unwrap()[0], 2.0);
}

#[test]
fn glyph_programs_can_choose_their_dropout_rule() {
    // A stroke of a fifth of a pixel between two centers at 16 pixels.
    let thin: &[(i32, i32)] = &[(102, 0), (102, 720), (114, 720), (114, 0)];
    let ranges = (b"gasp", gasp(0, &[(0xffff, 1)]));
    let count = |prep: &[u8], program: &[u8]| {
        let font = font(&[glyph(&[thin], program)], &[(b"prep", prep.to_vec()), ranges.clone()]);
        font.rasterize(2, 16.0).unwrap().coverage.iter().filter(|cover| **cover != 0).count()
    };
    let (always, still) = ([0xb8, 1, 0xff, 0x85, 0xb0, 0, 0x8d], [0x22]);
    assert_eq!(count(&still, &still), 0);
    // For the whole font, also for a glyph without a program and when no
    // glyph program may run, and for one glyph only.
    for (prep, program) in [(&always[..], &still[..]), (&always, &[]), (&[&always[..], &[0xb1, 1, 1, 0x8e]].concat(), &still), (&still, &always)] {
        assert_eq!(count(prep, program), 12, "{prep:?} {program:?}");
    }
    assert_eq!(count(&always, &[0xb0, 2, 0x8d]), 0);
}
