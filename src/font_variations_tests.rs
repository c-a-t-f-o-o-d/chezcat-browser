//! Variable fonts that are written here from lists of regions and deltas.
use super::super::tests::{fixture_font, put16, put32, sfnt, tables};
use super::super::Font;
use super::*;
use std::collections::BTreeMap;

pub(in crate::font) fn words(values: &[i32]) -> Vec<u8> { values.iter().flat_map(|value| (*value as u16).to_be_bytes()).collect() }
pub(in crate::font) fn long(value: u32) -> Vec<u8> { value.to_be_bytes().to_vec() }
/// A number of 2.14 bits.
fn part_of(value: f64) -> i32 { (value * 16384.0).round() as i32 }

pub(in crate::font) fn fvar(axes: &[(&[u8; 4], [f64; 3])]) -> Vec<u8> {
    let mut out = words(&[1, 0, 16, 2, axes.len() as i32, 20, 0, 4 + 4 * axes.len() as i32]);
    for (tag, range) in axes {
        out.extend(*tag);
        range.iter().for_each(|value| out.extend(long(fixed(*value) as u32)));
        out.extend(words(&[0, 256]));
    }
    out
}

fn avar(maps: &[&[(f64, f64)]]) -> Vec<u8> {
    let mut out = words(&[1, 0, 0, maps.len() as i32]);
    for map in maps {
        out.extend(words(&[map.len() as i32]));
        map.iter().for_each(|(from, to)| out.extend(words(&[part_of(*from), part_of(*to)])));
    }
    out
}

/// A store with one part, which uses its regions in order. Each region has
/// the start, peak and end for each axis, and each item a word per region.
pub(in crate::font) fn store(regions: &[&[[f64; 3]]], items: &[&[i32]]) -> Vec<u8> {
    let mut list = words(&[regions[0].len() as i32, regions.len() as i32]);
    regions.iter().flat_map(|region| region.iter().flatten()).for_each(|value| list.extend(words(&[part_of(*value)])));
    let mut out = [words(&[1]), long(12), words(&[1]), long(12 + list.len() as u32), list].concat();
    out.extend(words(&[items.len() as i32, regions.len() as i32, regions.len() as i32]));
    out.extend(words(&(0..regions.len() as i32).collect::<Vec<_>>()));
    items.iter().for_each(|item| out.extend(words(item)));
    out
}

pub(in crate::font) struct Tuple { peak: Vec<f64>, sides: Option<(Vec<f64>, Vec<f64>)>, points: Option<Vec<usize>>, deltas: Vec<(i32, i32)> }

pub(in crate::font) fn tuple(peak: &[f64], points: Option<&[usize]>, deltas: &[(i32, i32)]) -> Tuple {
    Tuple { peak: peak.to_vec(), sides: None, points: points.map(<[_]>::to_vec), deltas: deltas.to_vec() }
}

pub(in crate::font) fn packed_points(points: Option<&[usize]>) -> Vec<u8> {
    let Some(points) = points else { return vec![0] };
    let mut out = if points.len() > 127 { words(&[0x8000 | points.len() as i32]) } else { vec![points.len() as u8] };
    let mut last = 0;
    for point in points {
        // One run for each point, in the form that fits.
        if point - last > 255 { out.push(0x80); out.extend(words(&[(point - last) as i32])); } else { out.extend([0, (point - last) as u8]); }
        last = *point;
    }
    out
}

pub(in crate::font) fn packed_deltas(values: &[i32]) -> Vec<u8> {
    values.iter().flat_map(|value| match value {
        0 => vec![0x80],
        -128..=127 => vec![0, *value as u8],
        _ => [vec![0x40], words(&[*value])].concat(),
    }).collect()
}

/// The table for these glyphs. The first peak of all is a shared one.
pub(in crate::font) fn gvar(axes: usize, glyphs: &[Vec<Tuple>], wide: bool) -> Vec<u8> {
    let shared = glyphs.iter().flatten().next().map(|tuple| tuple.peak.clone()).unwrap_or_default();
    let (mut data, mut offsets) = (Vec::new(), vec![0usize]);
    for tuples in glyphs {
        if !tuples.is_empty() {
            let (mut headers, mut body) = (Vec::new(), Vec::new());
            for tuple in tuples {
                let split = |side: fn(&(i32, i32)) -> i32| tuple.deltas.iter().map(side).collect::<Vec<_>>();
                let own = [packed_points(tuple.points.as_deref()), packed_deltas(&split(|delta| delta.0)), packed_deltas(&split(|delta| delta.1))].concat();
                let known = tuple.peak == shared;
                headers.extend(words(&[own.len() as i32, 0x2000 | if known { 0 } else { 0x8000 } | if tuple.sides.is_some() { 0x4000 } else { 0 }]));
                let mut place = |values: &[f64]| values.iter().for_each(|value| headers.extend(words(&[part_of(*value)])));
                if !known { place(&tuple.peak); }
                if let Some((start, end)) = &tuple.sides { place(start); place(end); }
                body.extend(own);
            }
            data.extend(words(&[tuples.len() as i32, 4 + headers.len() as i32]));
            data.extend([headers, body].concat());
            if data.len() % 2 != 0 { data.push(0); }
        }
        offsets.push(data.len());
    }
    let size = offsets.len() * if wide { 4 } else { 2 };
    let mut out = words(&[1, 0, axes as i32, i32::from(!shared.is_empty())]);
    out.extend(long((20 + size) as u32));
    out.extend(words(&[glyphs.len() as i32, i32::from(wide)]));
    out.extend(long((20 + size + 2 * shared.len()) as u32));
    for offset in offsets { out.extend(if wide { long(offset as u32) } else { words(&[offset as i32 / 2]) }); }
    out.extend(shared.iter().flat_map(|value| words(&[part_of(*value)])));
    out.extend(data);
    out
}

/// The eight points of A in the first contour and the three of its hole. At
/// the highest weight its right side moves by 100, and so does its advance.
fn heavy_a(peak: &[f64]) -> Tuple {
    tuple(peak, None, &[(0, 0), (0, 0), (100, 0), (100, 0), (100, 0), (100, 0), (0, 0), (0, 0), (0, 0), (100, 0), (50, 0), (0, 0), (100, 0), (0, 0), (0, 0)])
}

fn weight_glyphs() -> Vec<Vec<Tuple>> {
    let mut glyphs: Vec<Vec<Tuple>> = (0..8).map(|_| Vec::new()).collect();
    // A has a heavy form and a light one, and V only moves its points by the
    // neighbors of the second one.
    glyphs[2] = vec![heavy_a(&[1.0]), tuple(&[-1.0], Some(&[0, 1, 2, 3, 4, 5, 6, 7, 9, 12]),
        &[(0, 0), (0, 0), (-60, 0), (-60, 0), (-60, 0), (-60, 0), (0, 0), (0, 0), (-60, 0), (-60, 0)])];
    glyphs[3] = vec![tuple(&[1.0], Some(&[1]), &[(20, 40)])];
    // The accent of the composite glyph goes up, and its advance grows.
    glyphs[6] = vec![tuple(&[1.0], Some(&[1, 3]), &[(0, 80), (30, 0)])];
    glyphs
}

pub(in crate::font) const WEIGHT: (&[u8; 4], [f64; 3]) = (b"wght", [100.0, 400.0, 900.0]);

pub(in crate::font) fn variable(axes: &[(&[u8; 4], [f64; 3])], more: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut all: BTreeMap<[u8; 4], Vec<u8>> = tables();
    all.insert(*b"fvar", fvar(axes));
    more.iter().for_each(|(tag, data)| { all.insert(**tag, data.clone()); });
    sfnt(all)
}

pub(in crate::font) fn weight_table() -> Vec<u8> { gvar(1, &weight_glyphs(), false) }

/// The test font with weights from 100 to 900.
pub(crate) fn variable_fixture() -> Vec<u8> { variable(&[WEIGHT], &[(b"gvar", gvar(1, &weight_glyphs(), false))]) }

/// The test font with widths from 75% to 125% and angles up to 20 degrees. A
/// narrow A has a smaller advance, and a slanted one starts at another place.
pub(crate) fn wide_and_slanted_fixture() -> Vec<u8> {
    let mut glyphs: Vec<Vec<Tuple>> = (0..8).map(|_| Vec::new()).collect();
    glyphs[2] = vec![tuple(&[-1.0, 0.0], Some(&[12]), &[(-100, 0)]), tuple(&[1.0, 0.0], Some(&[12]), &[(200, 0)]), tuple(&[0.0, -1.0], Some(&[0, 1, 2, 3, 4, 5, 6, 7]), &[(80, 0); 8])];
    variable(&[(b"wdth", [75.0, 100.0, 125.0]), (b"slnt", [-20.0, 0.0, 0.0])], &[(b"gvar", gvar(2, &glyphs, false))])
}

/// The same with deltas that cannot be read.
pub(crate) fn damaged_variable_fixture() -> Vec<u8> { variable(&[WEIGHT], &[(b"gvar", vec![0; 8])]) }

fn at(font: &Font, weight: f64) -> Font { font.instance(&[(*b"wght", weight)]).unwrap() }

#[test]
fn axis_values_are_normalized_as_in_the_specification() {
    let maps: &[(f64, f64)] = &[(-1.0, -1.0), (-0.75, -0.5), (0.0, 0.0), (0.4, 0.4), (0.6, 0.9), (1.0, 1.0)];
    let plain = axes(&fvar(&[WEIGHT]), None).unwrap();
    let mapped = axes(&fvar(&[WEIGHT]), Some(&avar(&[maps]))).unwrap();
    // The table of the example, with the values of the axis for each row.
    for (value, first, last) in [
        (100.0, -1.0, -1.0), (175.0, -0.75, -0.5), (250.0, -0.5, -0.3333), (325.0, -0.25, -0.1667), (400.0, 0.0, 0.0),
        (525.0, 0.25, 0.25), (650.0, 0.5, 0.65), (775.0, 0.75, 0.9375), (900.0, 1.0, 1.0), (1.0, -1.0, -1.0), (1000.0, 1.0, 1.0),
    ] {
        assert_eq!(i32::from(plain[0].normalized(value)), part_of(first), "{value}");
        assert!((f64::from(mapped[0].normalized(value)) / 16384.0 - last).abs() < 1e-4, "{value}");
    }
    assert_eq!(plain[0].range(), [100.0, 400.0, 900.0]);
    // An axis can start at its default. Damaged maps leave it as it is.
    let start = axes(&fvar(&[(b"wdth", [100.0, 100.0, 200.0])]), None).unwrap();
    assert_eq!([50.0, 100.0, 150.0].map(|value| start[0].normalized(value)), [0, 0, 0x2000]);
    let without: &[(f64, f64)] = &[(-1.0, -1.0), (0.5, 0.9), (1.0, 1.0)];
    let (mut unknown, mut other) = (avar(&[maps]), avar(&[maps]));
    put16(&mut unknown, 0, 2);
    put16(&mut other, 6, 2);
    for map in [avar(&[without]), avar(&[&[]]), unknown, other, avar(&[maps])[..12].to_vec()] {
        assert_eq!(axes(&fvar(&[WEIGHT]), Some(&map)).unwrap(), plain);
    }
    // A record that goes back is passed over.
    let back: &[(f64, f64)] = &[(-1.0, -1.0), (0.0, 0.0), (0.5, 0.25), (0.6, 0.1), (1.0, 1.0)];
    let back = axes(&fvar(&[WEIGHT]), Some(&avar(&[back]))).unwrap();
    assert_eq!(i32::from(back[0].normalized(775.0)), part_of(0.625));
}

#[test]
fn regions_count_by_their_distance_on_every_axis() {
    // The example has the corners (0.3, 0.15) and (1, 1) and the peak (0.7, 0.5).
    let data = store(&[&[[0.3, 0.7, 1.0], [0.15, 0.5, 1.0]], &[[0.0, 1.0, 1.0], [0.0, 0.0, 0.0]], &[[-1.0, 0.5, 1.0], [0.5, 0.2, 1.0]], &[[-1.0, -1.0, 0.0], [0.0; 3]]],
        &[&[1000, 100, 10, 1]]);
    let found = |place: [f64; 2]| regions(&data, &place.map(|value| part_of(value) as i16)).unwrap();
    assert!((found([0.5, 0.35])[0] - 0.285_714).abs() < 1e-4);
    for (place, expected) in [
        ([0.7, 0.5], [1.0, 0.7, 1.0, 0.0]), ([0.3, 0.5], [0.0, 0.3, 1.0, 0.0]), ([0.2, 0.5], [0.0, 0.2, 1.0, 0.0]), ([1.0, 0.5], [0.0, 1.0, 1.0, 0.0]),
        ([0.85, 0.75], [0.25, 0.85, 1.0, 0.0]), ([-0.5, 0.0], [0.0, 0.0, 1.0, 0.5]), ([-1.0, 1.0], [0.0, 0.0, 1.0, 1.0]),
    ] {
        assert!(found(place).iter().zip(expected).all(|(found, expected)| (found - expected).abs() < 2e-4), "{place:?}: {:?}", found(place));
    }
    let sum = item_delta(&data, &found([0.85, 0.75]), 0, 0).unwrap();
    assert!((sum - (250.0 + 85.0 + 10.0)).abs() < 0.2, "{sum}");
    assert_eq!(item_delta(&data, &found([0.85, 0.75]), 0xffff, 0xffff), Ok(0.0));
    assert!(item_delta(&data, &found([0.0; 2]), 0, 1).is_err() && item_delta(&data, &found([0.0; 2]), 1, 0).is_err());
    assert!(regions(&data, &[0]).is_err() && regions(&data, &[0; 3]).is_err());
}

#[test]
fn deltas_have_one_two_or_four_bytes() {
    let line = [[0.0, 1.0, 1.0]];
    let base = store(&[&line, &line, &line], &[&[0; 3]]);
    let start = base.len() - 6;
    let weights = [1.0; 3];
    for (words, row, expected) in [
        (0, vec![0xff, 2, 0x80], -127.0), (1, vec![1, 0, 0xff, 3], 258.0), (3, vec![1, 0, 0xff, 0xff, 0, 1], 256.0),
        (0x8000, vec![1, 0, 0xff, 0xff, 0, 1], 256.0), (0x8002, vec![0, 1, 0, 0, 0xff, 0xff, 0xff, 0xff, 0, 1], 65_536.0),
    ] {
        let mut data = base[..start].to_vec();
        // The counts of items, long deltas and regions come before three numbers of regions.
        put16(&mut data, start - 10, words);
        data.extend(&row);
        assert_eq!(item_delta(&data, &weights, 0, 0), Ok(expected), "{words:x}");
        data.pop();
        assert!(item_delta(&data, &weights, 0, 0).is_err(), "{words:x}");
    }
}

#[test]
fn points_without_deltas_follow_their_neighbors() {
    let outline = |points: &[(f32, f32)]| Outline { points: points.iter().map(|&(x, y)| super::super::Point { x, y, on: true }).collect(), ends: vec![points.len() - 1] };
    // The example of the specification: x is a quarter of the way to the third point.
    let square = outline(&[(0.0, 100.0), (25.0, 0.0), (100.0, 10.0)]);
    let mut deltas = vec![[28.0, -62.0], [0.0; 2], [-42.0, -57.0]];
    infer(&square, &mut deltas, &[true, false, true]);
    assert_eq!(deltas, [[28.0, -62.0], [10.5, -57.0], [-42.0, -57.0]]);
    // One point moves all of the contour, and none moves nothing.
    let mut deltas = vec![[0.0; 2], [5.0, 7.0], [0.0; 2]];
    infer(&square, &mut deltas, &[false, true, false]);
    assert_eq!(deltas, [[5.0, 7.0]; 3]);
    infer(&square, &mut deltas, &[false; 3]);
    assert_eq!(deltas, [[5.0, 7.0]; 3]);
    // Neighbors at one place with different deltas give nothing, and the
    // search goes past the end of the contour.
    let line = outline(&[(50.0, 0.0), (10.0, 0.0), (10.0, 0.0), (90.0, 0.0)]);
    let mut deltas = vec![[0.0; 2], [4.0, 1.0], [8.0, 1.0], [0.0; 2]];
    infer(&line, &mut deltas, &[false, true, true, false]);
    assert_eq!(deltas, [[0.0, 1.0], [4.0, 1.0], [8.0, 1.0], [0.0, 1.0]]);
}

#[test]
fn an_instance_has_the_outlines_and_advances_of_its_weight() {
    for wide in [false, true] {
        let font = Font::parse(&variable(&[WEIGHT], &[(b"gvar", gvar(1, &weight_glyphs(), wide))])).unwrap();
        let base = Font::parse(&fixture_font()).unwrap();
        assert_eq!((font.axis(b"wght"), font.axis(b"wdth")), (Some([100.0, 400.0, 900.0]), None));
        for same in [&font, &at(&font, 400.0), &font.instance(&[]).unwrap(), &font.instance(&[(*b"wdth", 50.0)]).unwrap()] {
            for glyph in 0..8 {
                assert_eq!(same.contours(glyph).unwrap(), base.contours(glyph).unwrap());
                assert_eq!((same.advance(glyph, 10.0), same.bounds(glyph)), (base.advance(glyph, 10.0), base.bounds(glyph)));
            }
        }
        let x = |font: &Font, glyph: u16, contour: usize, point: usize| (font.contours(glyph).unwrap()[contour][point].0 * 1000.0).round();
        for (weight, right, top, inner, advance) in [(900.0, 750.0, 500.0, 515.0, 780.0), (650.0, 700.0, 450.0, 465.0, 730.0), (250.0, 620.0, 370.0, 385.0, 650.0), (1000.0, 750.0, 500.0, 515.0, 780.0)] {
            let font = at(&font, weight);
            assert_eq!([x(&font, 2, 0, 3), x(&font, 2, 0, 2), x(&font, 2, 1, 1), x(&font, 2, 0, 0)], [right, top, inner, 30.0], "{weight}");
            assert_eq!((font.advance(2, 1000.0 / 2.0) * 2.0).round(), advance as f32, "{weight}");
            assert_eq!((font.bounds(2).unwrap()[2] * 1000.0).round(), right);
            // Glyphs without variations are as they were.
            assert_eq!(font.contours(7).unwrap(), base.contours(7).unwrap());
        }
        let heavy = at(&font, 900.0);
        // One point moves all of V.
        assert!(heavy.contours(3).unwrap()[0].iter().zip(&base.contours(3).unwrap()[0]).all(|(a, b)| (a.0 - b.0 - 0.02).abs() < 1e-6 && (a.1 - b.1 - 0.04).abs() < 1e-6));
        // The second part of the composite glyph moves, and the first one does not.
        let (accented, plain) = (heavy.contours(6).unwrap(), base.contours(6).unwrap());
        assert_eq!(accented[..2], plain[..2]);
        assert!(accented[2].iter().zip(&plain[2]).all(|(a, b)| a.0 == b.0 && (a.1 - b.1 - 0.08).abs() < 1e-6));
        assert_eq!(heavy.advance(6, 100.0), 63.0);
        // The edges of a glyph with parts are those of its points.
        let top = accented.iter().flatten().map(|point| point.1).fold(0.0, f64::max);
        assert!((heavy.bounds(6).unwrap()[3] - top).abs() < 1e-6 && top > base.bounds(6).unwrap()[3] - 1e-6);
        // An instance starts from the font and not from the other instance.
        assert_eq!(at(&heavy, 400.0).contours(2).unwrap(), base.contours(2).unwrap());
        assert_eq!(at(&heavy, 650.0).contours(2).unwrap(), at(&font, 650.0).contours(2).unwrap());
        assert!(heavy.rasterize(2, 40.0).unwrap().width > base.rasterize(2, 40.0).unwrap().width);
    }
}

#[test]
fn regions_of_two_axes_and_with_sides_add_up() {
    let mut glyphs: Vec<Vec<Tuple>> = (0..8).map(|_| Vec::new()).collect();
    let all = |x: i32| vec![(x, 0); 15];
    glyphs[2] = vec![tuple(&[1.0, 0.0], None, &all(100)), tuple(&[0.0, 1.0], None, &all(10)), tuple(&[1.0, 1.0], None, &all(1000)),
        Tuple { sides: Some((vec![0.0, 0.0], vec![1.0, 0.0])), ..tuple(&[0.5, 0.0], None, &all(8)) },
        // The same point twice: both of its deltas count.
        tuple(&[1.0, 0.0], Some(&[0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]), &[(3, 0), (4, 0), (7, 0), (7, 0), (7, 0), (7, 0), (7, 0), (7, 0), (7, 0), (7, 0), (7, 0), (7, 0)])];
    let axes = [WEIGHT, (b"wdth", [100.0, 100.0, 200.0])];
    let font = Font::parse(&variable(&axes, &[(b"gvar", gvar(2, &glyphs, false))])).unwrap();
    let base = Font::parse(&fixture_font()).unwrap().contours(2).unwrap();
    for (weight, width, sum) in [(900.0, 100.0, 107.0), (400.0, 200.0, 10.0), (900.0, 200.0, 1117.0), (650.0, 100.0, 53.5 + 8.0), (775.0, 150.0, 80.25 + 4.0 + 5.0 + 375.0), (100.0, 100.0, 0.0)] {
        let font = font.instance(&[(*b"wght", weight), (*b"wdth", width)]).unwrap();
        // The point for metrics moves too, and glyphs start there.
        let origin = sum - if weight > 400.0 { 7.0 * (weight - 400.0) / 500.0 } else { 0.0 };
        for (found, plain) in font.contours(2).unwrap().iter().flatten().zip(base.iter().flatten()) {
            assert!((found.0 - plain.0 - (sum - origin) / 1000.0).abs() < 1e-5, "{weight} {width}");
        }
        assert_eq!((font.advance(2, 1000.0 / 2.0) * 2.0).round(), 680.0);
    }
}

/// `HVAR` with an item for each glyph, or with a map to items.
fn hvar(items: &[&[i32]], map: Option<&[u8]>) -> Vec<u8> {
    let store = store(&[&[[0.0, 1.0, 1.0]]], items);
    let at = map.map_or(0, |_| 20 + store.len() as u32);
    [words(&[1, 0]), long(20), long(at), long(0), long(0), store, map.unwrap_or_default().to_vec()].concat()
}

#[test]
fn advances_come_from_their_own_table_first() {
    let items: Vec<Vec<i32>> = (0..8).map(|glyph| vec![10 * glyph]).collect();
    let items: Vec<&[i32]> = items.iter().map(Vec::as_slice).collect();
    let glyphs = gvar(1, &weight_glyphs(), false);
    let read = |table: Vec<u8>| Font::parse(&variable(&[WEIGHT], &[(b"gvar", glyphs.clone()), (b"HVAR", table)])).unwrap();
    let heavy = at(&read(hvar(&items, None)), 900.0);
    assert_eq!([2, 3, 6, 7].map(|glyph| heavy.advance(glyph, 100.0)), [70.0, 71.0, 66.0, 77.0]);
    assert_eq!(at(&read(hvar(&items, None)), 650.0).advance(2, 100.0), 69.0);
    // Entries of one byte, with four bits for the item. The last one is for
    // all glyphs that follow.
    let map = [&[0, 3][..], &words(&[4]), &[0, 7, 1, 5]].concat();
    let heavy = at(&read(hvar(&items, Some(&map))), 900.0);
    assert_eq!([0, 1, 2, 3, 7].map(|glyph| heavy.advance(glyph, 100.0)), [70.0, 37.0, 69.0, 73.0, 75.0]);
    // Entries of two bytes, with two bits for the item.
    let map = [&[0, 0x11][..], &words(&[1]), &words(&[3])].concat();
    assert_eq!(at(&read(hvar(&items, Some(&map))), 900.0).advance(2, 100.0), 71.0);
    // With damage in it the points for metrics are used.
    let (mut unknown, mut form) = (hvar(&items, None), hvar(&items, Some(&map)));
    put16(&mut unknown, 0, 2);
    let end = form.len() - 6;
    form[end] = 1;
    for table in [unknown, form, hvar(&items[..3], None), hvar(&items, Some(&[0, 0, 0, 0])), hvar(&items, None)[..30].to_vec()] {
        assert_eq!(at(&read(table), 900.0).advance(2, 100.0), 78.0);
    }
    // A font without either has the advances of its file.
    let font = Font::parse(&variable(&[WEIGHT], &[])).unwrap();
    assert_eq!(at(&font, 900.0).advance(2, 100.0), 68.0);
}

#[test]
fn metrics_of_lines_and_letters_vary() {
    let store = store(&[&[[0.0, 1.0, 1.0]]], &[&[60], &[-40], &[25]]);
    let tags: [(&[u8; 4], i32); 5] = [(b"hasc", 0), (b"hdsc", 1), (b"unds", 2), (b"xhgt", 0), (b"zzzz", 0)];
    let mut table = words(&[1, 0, 0, 8, tags.len() as i32, 12 + 8 * tags.len() as i32]);
    for (tag, item) in tags { table.extend(tag); table.extend(words(&[0, item])); }
    table.extend(store);
    let font = Font::parse(&variable(&[WEIGHT], &[(b"MVAR", table.clone())])).unwrap();
    let heavy = at(&font, 900.0);
    let lines = |font: &Font| { let found = font.metrics(100.0); [found.ascent, found.descent, found.line_gap] };
    assert_eq!((lines(&font), lines(&heavy), lines(&at(&font, 650.0))), ([90.0, 20.0, 10.0], [96.0, 24.0, 10.0], [93.0, 22.0, 10.0]));
    // An instance of an instance starts from the file again.
    assert_eq!((lines(&at(&heavy, 650.0)), lines(&at(&heavy, 400.0)), at(&heavy, 650.0).os2(86)), ([93.0, 22.0, 10.0], [90.0, 20.0, 10.0], Some(0.53)));
    assert_eq!((font.os2(86), heavy.os2(86), heavy.os2(88), heavy.underline_thickness()), (Some(0.5), Some(0.56), Some(0.7), Some(0.025)));
    for (at_byte, value) in [(0, 2), (6, 7), (10, 0xffff), (16, 9)] {
        let mut wrong = table.clone();
        put16(&mut wrong, at_byte, value);
        let font = Font::parse(&variable(&[WEIGHT], &[(b"MVAR", wrong)])).unwrap();
        assert_eq!(lines(&at(&font, 900.0)), [90.0, 20.0, 10.0], "{at_byte}");
    }
}

#[test]
fn damaged_variations_leave_the_default_font() {
    let base = Font::parse(&fixture_font()).unwrap();
    let good = fvar(&[WEIGHT]);
    for (place, value) in [(0, 2), (8, 0), (8, 9), (10, 19), (4, 999), (20, 1000), (28, 100)] {
        let mut wrong = good.clone();
        put16(&mut wrong, place, value);
        let font = Font::parse(&variable(&[WEIGHT], &[(b"fvar", wrong), (b"gvar", gvar(1, &weight_glyphs(), false))])).unwrap();
        assert_eq!(font.axis(b"wght"), None, "{place}");
        assert_eq!(at(&font, 900.0).contours(2).unwrap(), base.contours(2).unwrap());
    }
    // Axes can have longer records.
    let mut longer = good.clone();
    put16(&mut longer, 10, 24);
    longer.extend([0; 4]);
    assert!(Font::parse(&variable(&[WEIGHT], &[(b"fvar", longer)])).unwrap().axis(b"wght").is_some());
    // Every changed byte gives a font or an error, and no glyph a crash.
    let table = gvar(1, &weight_glyphs(), false);
    let mut refused = 0;
    for place in 0..table.len() {
        for value in [0, 0x7f, 0xff] {
            let mut wrong = table.clone();
            wrong[place] = value;
            let font = Font::parse(&variable(&[WEIGHT], &[(b"gvar", wrong)])).unwrap();
            assert_eq!(font.contours(2).unwrap(), base.contours(2).unwrap());
            match font.instance(&[(*b"wght", 800.0)]) {
                Ok(font) => (0..8).for_each(|glyph| { let _ = font.contours(glyph); }),
                Err(_) => refused += 1,
            }
        }
    }
    assert!(refused > 20, "{refused}");
    for size in 0..table.len() {
        let font = Font::parse(&variable(&[WEIGHT], &[(b"gvar", table[..size].to_vec())])).unwrap();
        assert!(font.instance(&[(*b"wght", 800.0)]).is_err() || size + 1 == table.len(), "{size}");
    }
    // The names of formats in pages can have the older ending.
    assert!(["woff2", "woff2-variations", "truetype-variations", "opentype-variations", "woff-variations"].iter().all(|name| super::super::known_format(name)));
    assert!(!super::super::known_format("collection-variations") && !super::super::known_format("svg-variations"));
    // The work for one glyph has a limit.
    let mut work = 40;
    let tables = [Font::parse(&variable_fixture()).unwrap()];
    assert_eq!(tables[0].point_count(2), Ok(11));
    assert!(glyph(&table, &[0x4000], 2, 15, None, &mut work).is_ok());
    assert!(glyph(&table, &[0x4000], 2, 15, None, &mut work).unwrap_err().contains("limit"));
    // All parts of a composite glyph share it.
    let mut glyphs = weight_glyphs();
    glyphs[4] = vec![tuple(&[1.0], Some(&[0]), &[(5, 0)])];
    glyphs[5] = vec![tuple(&[1.0], Some(&[0]), &[(7, 0)])];
    let heavy = at(&Font::parse(&variable(&[WEIGHT], &[(b"gvar", gvar(1, &glyphs, false))])).unwrap(), 900.0);
    let budget = |variations| super::super::Budget { variations, ..Default::default() };
    let needed = (0..200).find(|&work| heavy.outline(6, &mut Vec::new(), &mut budget(work)).is_ok()).unwrap();
    let parts: usize = [4, 5].iter().map(|&part| (0..200).find(|&work| heavy.outline(part, &mut Vec::new(), &mut budget(work)).is_ok()).unwrap()).sum();
    // Its own two deltas, and its two parts with the four points for metrics.
    assert_eq!(needed, parts + 2 + 6);
    assert!(parts > 0);
    let mut large = table;
    put32(&mut large, 8, u32::MAX);
    assert!(glyph(&large, &[0x4000], 2, 15, None, &mut 100).is_err());
}
