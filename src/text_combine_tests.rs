use super::*;
use crate::css::TextOrientation;
use crate::font::layout::tests::{lookup, single, table};
use crate::font::tests::fixture_font_with;

fn font(tables: Vec<([u8; 4], Vec<u8>)>, orientation: TextOrientation, combine: Combine) -> FontSpec {
    let mut book = Book::empty();
    let more = [(0x31, 2), (0x32, 3), (0x65e5, 3), (0xff21, 4)];
    book.add("Own".into(), 400, false, Arc::new(crate::font::Font::parse(&fixture_font_with(&more, tables)).unwrap())).unwrap();
    FontSpec::new(&book, &["Own".into()], 400, false, 100.0).unwrap().with_orientation(orientation, combine)
}

fn places(shape: &Shape) -> Vec<i32> { (0..=shape.len()).map(|at| shape.x(at)).collect() }

#[test]
fn only_short_rows_of_digits_share_a_room() {
    let word = |text: &str, combine: Combine| combine.parts(&text.chars().collect::<Vec<_>>());
    assert_eq!(word("20a123b4", Combine::Digits(2)), [0..2, 7..8]);
    assert_eq!(word("20a123b4", Combine::Digits(3)), [0..2, 3..6, 7..8]);
    assert_eq!(word("a\u{ff11}\u{661}", Combine::Digits(4)), []);
    assert_eq!(word("No 1", Combine::All), [0..4]);
    assert_eq!(word("12", Combine::None), []);
}

#[test]
fn combined_letters_have_the_room_of_one_in_every_orientation() {
    use TextOrientation::*;
    for orientation in [Mixed, Upright, Sideways] {
        let digits = font(Vec::new(), orientation, Combine::Digits(2));
        assert_eq!(places(&digits.shape("12")), [0, 100, 100]);
        let around = digits.shape("\u{65e5}12\u{65e5}");
        assert_eq!(around.x(3) - around.x(1), 100);
        assert_eq!(places(&font(Vec::new(), orientation, Combine::All).shape("A 1")), [0, 100, 100, 100]);
        // More digits lie or stand as usual.
        assert_eq!(places(&digits.shape("121")), places(&font(Vec::new(), orientation, Combine::None).shape("121")));
        // They are side by side at one place of the line.
        let shape = digits.shape("12");
        let at: Vec<[f32; 2]> = shape.glyphs.iter().map(|glyph| glyph.upright.unwrap()).collect();
        assert_eq!((shape.glyphs[0].x, shape.glyphs[1].x, at[0][1]), (0.0, 0.0, at[1][1]));
        assert!(at[0][0] < at[1][0]);
        assert_eq!((shape.glyphs[1].first, shape.glyphs[1].count), (0, 2));
    }
}

#[test]
fn wide_text_takes_narrow_forms_or_becomes_narrow() {
    let level = |text: &str| {
        let own = font(Vec::new(), TextOrientation::Mixed, Combine::All);
        own.level.as_ref().unwrap().measure(text) as f32
    };
    let ids = |shape: &Shape| shape.glyphs.iter().map(|glyph| glyph.id).collect::<Vec<_>>();
    let own = font(Vec::new(), TextOrientation::Mixed, Combine::All);
    let wide = own.shape("1212");
    assert!(level("1212") > 100.0 && (wide.glyphs[0].narrow - 100.0 / level("1212")).abs() < 0.02);
    // The font has narrow forms of both letters, or of one only.
    let half = |pairs: &[(u16, u16)]| vec![(*b"GSUB", table(b"DFLT", &[(b"hwid", &[0])], vec![lookup(1, 0, vec![single(pairs)])]))];
    let text = "12";
    assert!(level(text) > 100.0, "{}", level(text));
    assert_eq!(ids(&font(half(&[(2, 4), (3, 4)]), TextOrientation::Mixed, Combine::All).shape(text)), [4, 4]);
    assert_eq!(ids(&font(half(&[(2, 4)]), TextOrientation::Mixed, Combine::All).shape(text)), [2, 3]);
    // Wide letters take their usual form when they are not alone.
    assert_eq!(ids(&own.shape("\u{ff21}")), [4]);
    assert_eq!(ids(&own.shape("\u{ff21}1")), ids(&own.shape("A1")));
}

#[test]
fn combined_text_has_the_order_of_a_line_of_its_own() {
    let mut book = Book::empty();
    let more = [(0x31, 2), (0x5d0, 3), (0x5d1, 4)];
    book.add("Own".into(), 400, false, Arc::new(crate::font::Font::parse(&fixture_font_with(&more, Vec::new())).unwrap())).unwrap();
    let font = FontSpec::new(&book, &["Own".into()], 400, false, 100.0).unwrap().with_orientation(TextOrientation::Mixed, Combine::All);
    let from_left = |text: &str| {
        let shape = font.shape(text);
        let mut all: Vec<(f32, char)> = shape.glyphs.iter().map(|glyph| (glyph.upright.unwrap()[0], glyph.character)).collect();
        all.sort_by(|one, other| one.0.total_cmp(&other.0));
        all.into_iter().map(|glyph| glyph.1).collect::<String>()
    };
    assert_eq!(from_left("A1"), "A1");
    assert_eq!(from_left("\u{5d0}\u{5d1}"), "\u{5d1}\u{5d0}");
    assert_eq!(from_left("\u{5d0}\u{5d1}A"), "A\u{5d1}\u{5d0}");
    assert_eq!(from_left("A\u{5d0}\u{5d1}1"), "A1\u{5d1}\u{5d0}");
}

#[test]
fn a_narrow_picture_keeps_its_ink() {
    let bitmap = GlyphBitmap { left: -1, top: -2, width: 4, height: 2, coverage: vec![255, 255, 255, 255, 0, 200, 0, 0], advance: 4.0, ink: None };
    let half = narrowed(&bitmap, 0.5);
    assert_eq!((half.left, half.top, half.width, half.height), (-1, -2, 3, 2));
    assert_eq!(half.coverage, [128, 255, 128, 0, 100, 0]);
    let same = narrowed(&bitmap, 1.0);
    assert_eq!((same.left, same.width, same.coverage), (-1, 4, bitmap.coverage));
}

#[test]
fn every_way_to_measure_combined_text_gives_the_same_length() {
    for orientation in [TextOrientation::Mixed, TextOrientation::Upright, TextOrientation::Sideways] {
        for combine in [Combine::Digits(2), Combine::Digits(3), Combine::Digits(4)] {
            let font = font(Vec::new(), orientation, combine);
            for text in ["12", "A12\u{65e5}1", "121 12", "\u{65e5}2121\u{65e5}21A", "12121"] {
                for letter in [0, 7, -3] {
                    let mut pen = Pen::default();
                    for character in text.chars() { font.feed_spaced(&mut pen, character, 0, letter); }
                    let shape = font.shape(text).with_letter_spacing(letter);
                    assert!((font.pen_width(&mut pen) - shape.width()).abs() <= 1, "{orientation:?} {combine:?} {text} {letter}");
                }
                assert_eq!(font.measure(text), font.shape(text).width(), "{text}");
            }
        }
    }
}

#[test]
fn the_middle_of_the_letters_is_that_of_the_room() {
    let font = font(Vec::new(), TextOrientation::Mixed, Combine::Digits(2));
    let shape = font.shape("11");
    let ink = |glyph: &Glyph| {
        let bitmap = shape.picture(glyph.face.as_ref().unwrap(), glyph).unwrap();
        let left = glyph.upright.unwrap()[0] + bitmap.left as f32;
        [left, left + bitmap.width as f32]
    };
    let level = font.level.as_ref().unwrap().shape("11");
    let half = level.width() as f32 / 2.0 * shape.glyphs[0].narrow;
    let metrics = font.primary.metrics(font.size);
    let middle = (metrics.ascent - metrics.descent) / 2.0 - font.central() as f32;
    let [first, last] = [ink(&shape.glyphs[0]), ink(&shape.glyphs[1])];
    assert!(first[0] >= middle - half - 2.0 && last[1] <= middle + half + 2.0 && first[1] <= last[0] + 2.0, "{first:?} {last:?} {middle} {half}");
}

#[test]
fn no_selection_ends_between_letters_of_one_room() {
    let digits = font(Vec::new(), TextOrientation::Mixed, Combine::Digits(2));
    let shape = digits.shape("\u{65e5}12\u{65e5}");
    assert_eq!(shape.stops(), [0, 1, 3, 4]);
    let (start, end) = (shape.x(1), shape.x(3));
    assert_eq!([start - 1, start + 1, start + 49, start + 51, end - 1, end + 1].map(|x| shape.hit(x)), [1, 1, 1, 3, 3, 3]);
    // A letter and its accent count as before, and digits beside each other too.
    let apart = font(Vec::new(), TextOrientation::Upright, Combine::None);
    assert_eq!(apart.shape("12").stops(), [0, 1, 2]);
    assert_eq!(apart.shape("1\u{301}2").stops(), [0, 2, 3]);
    assert_eq!(font(Vec::new(), TextOrientation::Mixed, Combine::All).shape("A 1").stops(), [0, 3]);
}
