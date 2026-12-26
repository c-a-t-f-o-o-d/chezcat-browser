//! Fonts with measures for vertical text, and the orientation of characters.
use super::super::cff::tests::letter_font_with;
use super::super::tests::{fixture_font, fixture_font_with, put16};
use super::super::variations::tests::{gvar, long, store, tuple, variable, words, WEIGHT};
use super::*;
use std::sync::Arc;

type Tables = Vec<([u8; 4], Vec<u8>)>;

fn vhea(long: i32) -> Vec<u8> {
    let mut out = vec![0u8; 36];
    put16(&mut out, 0, 1);
    put16(&mut out, 34, long as u16);
    out
}

/// Heights and top sides of glyphs 0 to 3, and top sides of the others.
pub(crate) fn metrics() -> Tables {
    vec![(*b"vhea", vhea(4)), (*b"vmtx", words(&[1000, 0, 500, 0, 1200, 150, 800, 100, 60, 0, 70, 80]))]
}

fn units(font: &Font, glyph: u16) -> Option<[f64; 2]> { font.vertical(glyph).map(|own| own.map(|value| (value * 10_000.0).round() / 10.0)) }

#[test]
fn characters_stand_as_unicode_says() {
    use Orientation::*;
    for (text, expected) in [
        ("A", Sideways), ("1", Sideways), ("(", Sideways), ("\u{5d0}", Sideways), ("\u{628}", Sideways), ("\u{e01}", Sideways), ("\u{1820}", Sideways), ("\u{ff61}", Sideways),
        ("\u{65e5}", Upright), ("\u{3042}", Upright), ("\u{ac00}", Upright), ("\u{a9}", Upright), ("\u{a015}", Upright), ("\u{1f600}", Upright), ("\u{ff21}", Upright),
        // Reserved places among the ideographs, and private characters.
        ("\u{2ffff}", Sideways), ("\u{2fffd}", Upright), ("\u{e000}", Upright), ("\u{10ffff}", Sideways),
        ("\u{300c}", FormOrSideways), ("\u{ff08}", FormOrSideways), ("\u{30fc}", FormOrSideways), ("\u{ff1a}", FormOrSideways), ("\u{301c}", FormOrSideways),
        ("\u{3001}", FormOrUpright), ("\u{3041}", FormOrUpright), ("\u{30e3}", FormOrUpright), ("\u{337f}", FormOrUpright), ("\u{ff01}", FormOrUpright),
        // The first character decides for its marks, but not against a mark
        // that goes around it.
        ("\u{304b}\u{3099}", Upright), ("e\u{301}", Sideways), ("1\u{20dd}", Upright), ("1\u{fe0f}\u{20e3}", Upright), ("\u{430}\u{488}", Upright), ("", Sideways),
    ] {
        assert_eq!(orientation(&text.chars().collect::<Vec<_>>()), expected, "{text:?}");
    }
    assert!(ORIENTATIONS.windows(2).all(|pair| pair[0].1 < pair[1].0) && ORIENTATIONS.iter().all(|range| range.0 <= range.1 && (1..=3).contains(&range.2)));
}

#[test]
fn glyphs_have_the_heights_and_origins_of_their_font() {
    let font = Font::parse(&fixture_font_with(&[], metrics())).unwrap();
    // The top of A and V is at 700. Later glyphs have the last height.
    assert_eq!([2, 3].map(|glyph| units(&font, glyph)), [Some([1200.0, 850.0]), Some([800.0, 800.0])]);
    assert_eq!([5, 7].map(|glyph| units(&font, glyph)), [Some([800.0, 900.0]), Some([800.0, 780.0])]);
    // A glyph without a picture has its height only.
    assert_eq!(units(&font, 1), Some([500.0, 0.0]));
    assert_eq!(units(&font, 8), None);
    // The table of origins is not for outlines of this kind.
    let more = metrics().into_iter().chain([(*b"VORG", words(&[1, 0, 333, 0]))]).collect();
    assert_eq!(units(&Font::parse(&fixture_font_with(&[], more)).unwrap(), 3), Some([800.0, 800.0]));
    // A page rule makes the glyphs larger together with their measures.
    assert_eq!(units(&Arc::new(font).measured(2.0, [None; 3]), 3), Some([1600.0, 1600.0]));
    assert_eq!(units(&Font::parse(&fixture_font()).unwrap(), 3), None);
}

#[test]
fn origins_of_postscript_outlines_have_a_table() {
    for two in [false, true] {
        let read = |more: Tables| Font::parse(&letter_font_with(two, metrics().into_iter().chain(more).collect())).unwrap();
        assert_eq!([2, 3].map(|glyph| units(&read(Vec::new()), glyph)), [Some([1200.0, 850.0]), Some([800.0, 800.0])]);
        let font = read(vec![(*b"VORG", words(&[1, 0, 880, 2, 3, 910, 7, -20]))]);
        assert_eq!([2, 3, 4, 7].map(|glyph| units(&font, glyph)), [Some([1200.0, 880.0]), Some([800.0, 910.0]), Some([800.0, 880.0]), Some([800.0, -20.0])]);
        // Without origins that can be read, the outline tells them.
        for table in [words(&[2, 0, 880, 0]), words(&[1, 0, 880, 3, 3, 910]), words(&[1])] { assert_eq!(units(&read(vec![(*b"VORG", table)]), 3), Some([800.0, 800.0])); }
    }
}

#[test]
fn damaged_vertical_metrics_leave_the_font_usable() {
    let mut unknown = vhea(4);
    put16(&mut unknown, 0, 2);
    let heights = || metrics().remove(1).1;
    for tables in [
        vec![(*b"vhea", vhea(4))], vec![(*b"vmtx", heights())], vec![(*b"vhea", vhea(0)), (*b"vmtx", heights())], vec![(*b"vhea", vhea(9)), (*b"vmtx", heights())],
        vec![(*b"vhea", unknown), (*b"vmtx", heights())], vec![(*b"vhea", vhea(5)), (*b"vmtx", heights())], vec![(*b"vhea", vhea(4)[..35].to_vec()), (*b"vmtx", heights())], vec![(*b"vhea", vhea(4)), (*b"vmtx", heights()[..23].to_vec())],
    ] {
        let font = Font::parse(&fixture_font_with(&[], tables)).unwrap();
        assert_eq!((units(&font, 3), font.advance(3, 100.0)), (None, 68.0));
    }
}

#[test]
fn a_height_of_zero_is_not_an_absent_one() {
    // The newer version of the header has the same places.
    let mut newer = vhea(8);
    put16(&mut newer, 2, 0x1000);
    let font = Font::parse(&fixture_font_with(&[], vec![(*b"vhea", newer), (*b"vmtx", words(&[0; 16]))])).unwrap();
    assert_eq!([1, 3].map(|glyph| units(&font, glyph)), [Some([0.0, 0.0]), Some([0.0, 700.0])]);
}

/// `VVAR` with an item for each glyph, and maps for the top sides and the
/// origins to the item with this number.
fn vvar(items: &[&[i32]], tops: Option<u8>, origins: Option<u8>) -> Vec<u8> {
    let store = store(&[&[[0.0, 1.0, 1.0]]], items);
    let map = |item: Option<u8>| item.map(|item| [&[0, 3][..], &words(&[1]), &[item, 0]].concat()).unwrap_or_default();
    let at = 24 + store.len();
    let offset = |item: Option<u8>, at: usize| long(item.map_or(0, |_| at as u32));
    [words(&[1, 0]), long(24), long(0), offset(tops, at), long(0), offset(origins, at + map(tops).len()), store, map(tops), map(origins)].concat()
}

#[test]
fn variable_fonts_change_heights_and_origins() {
    let items: Vec<[i32; 1]> = (0..8).map(|glyph| [10 * glyph]).collect();
    let items: Vec<&[i32]> = items.iter().map(<[i32; 1]>::as_slice).collect();
    // The points of A move its top up by 40 at the highest weight. The one for
    // the start of its line goes up by 60, and the one for its end down by 30.
    let mut glyphs: Vec<Vec<_>> = (0..8).map(|_| Vec::new()).collect();
    glyphs[2] = vec![tuple(&[1.0], None, &[(0, 0), (0, 40), (0, 40), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0), (0, 60), (0, -30)])];
    let read = |more: Tables| {
        let more: Vec<_> = metrics().into_iter().chain([(*b"gvar", gvar(1, &glyphs, false))]).chain(more).collect();
        Font::parse(&variable(&[WEIGHT], &more.iter().map(|(tag, data)| (tag, data.clone())).collect::<Vec<_>>())).unwrap()
    };
    let at = |font: &Font, weight: f64| font.instance(&[(*b"wght", weight)]).unwrap();
    let points = read(Vec::new());
    assert_eq!([400.0, 650.0, 900.0].map(|weight| units(&at(&points, weight), 2)), [Some([1200.0, 850.0]), Some([1245.0, 880.0]), Some([1290.0, 910.0])]);
    assert_eq!(units(&at(&points, 900.0), 3), Some([800.0, 800.0]));
    // The table has the last word about what it has changes for.
    let heights = read(vec![(*b"VVAR", vvar(&items, None, None))]);
    assert_eq!([2, 3].map(|glyph| units(&at(&heights, 900.0), glyph)), [Some([1220.0, 910.0]), Some([830.0, 800.0])]);
    assert_eq!(units(&at(&heights, 650.0), 2), Some([1210.0, 880.0]));
    let tops = read(vec![(*b"VVAR", vvar(&items, Some(5), Some(7)))]);
    assert_eq!([2, 3].map(|glyph| units(&at(&tops, 900.0), glyph)), [Some([1220.0, 940.0]), Some([830.0, 850.0])]);
    // With damage in it the points count again.
    for damaged in [vec![0; 24], vvar(&items[..2], None, None)] { assert_eq!(units(&at(&read(vec![(*b"VVAR", damaged)]), 900.0), 2), Some([1290.0, 910.0])); }
    // Origins of the other kind of outlines vary with their own map.
    let axis = || (*b"fvar", super::super::variations::tests::fvar(&[WEIGHT]));
    let postscript = |more: Tables| at(&Font::parse(&letter_font_with(true, metrics().into_iter().chain([axis()]).chain(more).collect())).unwrap(), 900.0);
    let table = || (*b"VORG", words(&[1, 0, 880, 0]));
    assert_eq!(units(&postscript(vec![table(), (*b"VVAR", vvar(&items, Some(5), Some(7)))]), 3), Some([830.0, 950.0]));
    assert_eq!(units(&postscript(vec![table(), (*b"VVAR", vvar(&items, Some(5), None))]), 3), Some([830.0, 880.0]));
    assert_eq!(units(&postscript(vec![(*b"VVAR", vvar(&items, Some(5), None))]), 3), Some([830.0, 850.0]));
    assert_eq!(units(&postscript(vec![table()]), 3), Some([800.0, 880.0]));
}
