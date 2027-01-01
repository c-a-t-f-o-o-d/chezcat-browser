use super::*;
use crate::font::tests::fixture_font_with;
use crate::fonts::Book;
use crate::text::FontSpec;

/// Letters take 6 pixels each and spaces take 3.
fn font() -> FontSpec {
    let letters: Vec<(u32, u32)> = (0x5d0..=0x5ea).chain(0x61..=0x6e).chain([0x22, 0x28, 0x29, 0x2c, 0x2e, 0x3001, 0x4e00, 0x4e01, 0x4e02]).map(|code| (code, 4)).collect();
    let mut fonts = Book::empty();
    fonts.add("One".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&fixture_font_with(&letters, Vec::new())).unwrap())).unwrap();
    FontSpec::new(&fonts, &["One".into()], 400, false, 10.0).unwrap()
}

const USUAL: ControlLines = ControlLines { room: 60, align: Align::Left, end: Some(false), last: LastAlign::Auto, justify: TextJustify::Auto, korean: false, half: 5,
    indent: 0, indent_hanging: false, indent_each: false, hanging: HangingPunctuation::NONE };
const INNER: Stand = Stand { first: false, begins: false, ends: false, closes: false };

fn line(text: &str, rtl: bool, lines: &ControlLines, stand: Stand) -> TextLine {
    let characters: Vec<char> = text.chars().collect();
    font().loose_line(text, Some(rtl)).placed(lines, &characters, stand, lines.room)
}

fn left(text: &str, rtl: bool, lines: &ControlLines, stand: Stand) -> i32 { line(text, rtl, lines, stand).origin(lines.room, 0) }

/// Where each character begins in the room.
fn places(text: &str, rtl: bool, lines: &ControlLines, stand: Stand) -> Vec<i32> {
    let line = line(text, rtl, lines, stand);
    (0..=line.len()).map(|at| line.origin(lines.room, 0) + line.x(at)).collect()
}

#[test]
fn a_line_stands_where_its_alignment_says() {
    for (align, end, [ltr, rtl]) in [(Align::Left, Some(false), [0, 42]), (Align::Right, Some(true), [42, 0]), (Align::Left, None, [0, 0]), (Align::Right, None, [42, 42]), (Align::Center, None, [21, 21])] {
        let lines = ControlLines { align, end, ..USUAL };
        assert_eq!([left("bcd", false, &lines, Stand::ALONE), left("\u{5d1}\u{5d2}\u{5d3}", true, &lines, Stand::ALONE)], [ltr, rtl], "{align:?} {end:?}");
        // A line without room for it begins at its start.
        assert_eq!([left("bcdbcdbcdbc", false, &lines, Stand::ALONE), left("\u{5d1}\u{5d2}\u{5d3}\u{5d1}\u{5d2}\u{5d3}\u{5d1}\u{5d2}\u{5d3}\u{5d1}\u{5d2}", true, &lines, Stand::ALONE)], [0, -6], "{align:?} {end:?}");
    }
    // Spaces behind a line that goes on take no room, and those at the end do.
    let right = ControlLines { align: Align::Right, end: None, ..USUAL };
    assert_eq!([left("bcd  ", false, &right, INNER), left("bcd  ", false, &right, Stand::ALONE)], [42, 36]);
    assert_eq!(left("bcdbcdbcd    ", false, &right, Stand::ALONE), 0);
}

#[test]
fn the_last_line_has_its_own_alignment() {
    for (last, [inner, end]) in [(LastAlign::Auto, [21, 21]), (LastAlign::Start, [21, 0]), (LastAlign::End, [21, 42]), (LastAlign::Left, [21, 0]), (LastAlign::Right, [21, 42]), (LastAlign::Center, [21, 21])] {
        let lines = ControlLines { align: Align::Center, end: None, last, ..USUAL };
        assert_eq!([left("bcd", false, &lines, INNER), left("bcd", false, &lines, Stand { ends: true, ..INNER })], [inner, end], "{last:?}");
    }
    let justify = ControlLines { align: Align::Justify, end: None, ..USUAL };
    assert_eq!([left("bcd b", false, &justify, Stand::ALONE), left("\u{5d1}", true, &justify, Stand::ALONE)], [0, 54]);
}

#[test]
fn a_justified_line_fills_its_room() {
    let justify = ControlLines { align: Align::Justify, end: None, ..USUAL };
    // 60 pixels without 5 letters and 2 spaces leave 24 for two places.
    assert_eq!(places("bc d ef", false, &justify, INNER), [0, 6, 12, 27, 33, 48, 54, 60]);
    // The space at the end takes no part.
    assert_eq!(places("bc de ", false, &justify, INNER)[..5], [0, 6, 12, 48, 54]);
    // From the right, and with both directions.
    assert_eq!(places("\u{5d1} \u{5d2}", true, &justify, INNER), [60, 54, 6, 0]);
    assert_eq!(places("b \u{5d1}\u{5d2}", false, &justify, INNER)[..2], [0, 6]);
    for (method, text, all) in [(TextJustify::InterCharacter, "bcd", vec![0, 27, 54, 60]), (TextJustify::Auto, "\u{4e00}\u{4e01}\u{4e02}", vec![0, 27, 54, 60]),
        // One that cannot be stretched is in the middle.
        (TextJustify::InterWord, "bcd", vec![0, 6, 12, 18]), (TextJustify::None, "b cd", vec![0, 6, 9, 15, 21]),
        (TextJustify::Auto, "bcd", vec![0, 6, 12, 18])] {
        assert_eq!(places(text, false, &ControlLines { justify: method, ..justify.clone() }, INNER), all, "{method:?} {text}");
    }
    let all = ControlLines { last: LastAlign::Justify, ..justify };
    assert_eq!(places("b c", false, &all, Stand::ALONE), [0, 6, 54, 60]);
    assert_eq!(left("bcd", false, &all, Stand::ALONE), 21);
}

#[test]
fn indentation_follows_the_kind_of_line() {
    let inner = Stand { begins: true, ends: true, ..INNER };
    for (hanging, each, all) in [(false, false, [9, 0, 0]), (false, true, [9, 9, 0]), (true, false, [0, 9, 9]), (true, true, [0, 0, 9])] {
        let lines = ControlLines { indent: 9, indent_hanging: hanging, indent_each: each, ..USUAL };
        assert_eq!([Stand::ALONE, inner, INNER].map(|stand| left("bcd", false, &lines, stand)), all, "{hanging} {each}");
        assert_eq!([Stand::ALONE, inner, INNER].map(|stand| left("\u{5d1}\u{5d2}\u{5d3}", true, &lines, stand)), all.map(|indent| 42 - indent), "{hanging} {each}");
    }
    let center = ControlLines { indent: 10, align: Align::Center, end: None, ..USUAL };
    assert_eq!(left("bcd", false, &center, Stand::ALONE), 26);
    assert_eq!(left("bcd", false, &ControlLines { indent: -10, ..USUAL }, Stand::ALONE), -10);
}

#[test]
fn signs_hang_over_the_edges() {
    let hang = |first, last, stops| ControlLines { hanging: HangingPunctuation { first, last, stops }, ..USUAL };
    let right = |lines: ControlLines| ControlLines { align: Align::Right, end: None, ..lines };
    assert_eq!(left("(bc)", false, &hang(true, true, HangingStops::None), Stand::ALONE), -6);
    assert_eq!(left("(bc)", false, &right(hang(true, true, HangingStops::None)), Stand::ALONE), 42);
    assert_eq!(left("(bc)", false, &right(hang(true, false, HangingStops::None)), INNER), 36);
    assert_eq!(left("(\u{5d1})", true, &hang(true, true, HangingStops::None), Stand::ALONE), 48);
    assert_eq!([left("bc.", false, &right(hang(false, false, HangingStops::Force)), INNER), left("bc.", false, &right(hang(false, false, HangingStops::Allow)), INNER)], [48, 42]);
    // Ten letters fill the room, and the stop is too much.
    for stops in [HangingStops::Force, HangingStops::Allow] { assert_eq!(left("bcdbcdbcdb.", false, &right(hang(false, false, stops)), INNER), 0, "{stops:?}"); }
    // The caret stays in the room.
    let both = line("(bc)", false, &ControlLines { room: 12, ..hang(true, true, HangingStops::None) }, Stand::ALONE);
    assert_eq!((both.origin(12, 0), (0..=4).map(|at| both.x(at) - 6).collect::<Vec<_>>(), both.scrolled(0, 4, 10)), (-6, vec![0, 0, 6, 12, 12], 0));
    // The only sign hangs before its edge.
    assert_eq!(left("(", false, &right(hang(true, true, HangingStops::None)), Stand::ALONE), 54);
}

#[test]
fn a_line_that_fits_is_never_scrolled() {
    let right = ControlLines { align: Align::Right, end: None, ..USUAL };
    let fits = line("bcdbcdbcdb", false, &right, Stand::ALONE);
    for cursor in 0..=10 { assert_eq!(fits.scrolled(3, cursor, right.room - 2), 0); }
    let long = line("bcdbcdbcdbcdbcd", false, &ControlLines { indent: 12, ..right }, Stand::ALONE);
    // The indentation goes away with the first letter.
    assert_eq!((long.scrolled(0, 8, 58), long.origin(60, 0), long.origin(60, 2)), (1, 12, -12));
    assert_eq!(long.scrolled(0, 7, 58), 0);
}

#[test]
fn room_between_letters_and_words_counts_in_every_part() {
    let font = font().with_spacing([2, 5]);
    let line = |text: &str, rtl| { let line = font.loose_line(text, Some(rtl)); (line.width(), (0..=line.len()).map(|at| line.x(at)).collect::<Vec<_>>()) };
    // Two between all characters, and five more behind the space.
    assert_eq!(line("bc d", false), (6 + 2 + 6 + 2 + 3 + 5 + 2 + 6, vec![0, 8, 16, 26, 32]));
    assert_eq!(line("b\u{5d1}c", false).0, 3 * 6 + 2 * 2);
    // Six signs would take 46 pixels, and five take 38.
    assert_eq!(font.fit("bcdefgh", 41), "bc...");
}
