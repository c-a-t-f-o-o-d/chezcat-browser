use super::*;
use crate::font::tests::fixture_font_with;
use crate::fonts::Book;

/// Letters take 6 pixels each and spaces take 3.
fn font() -> FontSpec {
    let letters: Vec<(u32, u32)> = (0x5d0..=0x5ea).chain(0x62..=0x6e).chain(0x30..=0x39).map(|code| (code, 4)).collect();
    let mut fonts = Book::empty();
    fonts.add("One".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&fixture_font_with(&letters, Vec::new())).unwrap())).unwrap();
    FontSpec::new(&fonts, &["One".into()], 400, false, 10.0).unwrap()
}

fn places(line: &TextLine) -> Vec<i32> { (0..=line.len()).map(|at| line.x(at)).collect() }

#[test]
fn places_follow_the_order_of_the_levels() {
    let font = font();
    let line = font.line("bc", None);
    assert_eq!((line.width(), line.rtl, places(&line)), (12, false, vec![0, 6, 12]));
    // The letters begin on their right side, and the end belongs to the last.
    let line = font.line("בגד", None);
    assert_eq!((line.width(), line.rtl, places(&line)), (18, true, vec![18, 12, 6, 0]));
    let mixed = font.line("bc בג d", None);
    assert_eq!((mixed.width(), mixed.rtl), (36, false));
    assert_eq!(places(&mixed), [0, 6, 12, 27, 21, 27, 30, 36]);
    // The same text in a line from the right.
    let turned = font.line("bc בג d", Some(true));
    assert_eq!(places(&turned), [24, 30, 24, 21, 15, 9, 0, 6]);
    // Numbers in it keep their order.
    assert_eq!(places(&font.line("ב12", None)), [18, 0, 6, 12]);
    assert_eq!(places(&font.line("", Some(true))), [0]);
    assert_eq!(font.line("", Some(true)).height(), font.line("b", None).height());
}

#[test]
fn a_click_finds_the_nearest_whole_character() {
    let font = font();
    // The mark has room of its own here, and the letter with it has 12 pixels.
    let line = font.line("bc\u{301}d", None);
    let width = line.x(3) - line.x(1);
    for x in 0..=line.width() {
        let at = line.hit(x);
        assert_ne!(at, 2, "{x}");
        if x > line.x(1) && x < line.x(3) { assert_eq!(at, if x < line.x(1) + width / 2 { 1 } else { 3 }, "{x}"); }
    }
    let flags = font.line("\u{1f1e9}\u{1f1ea}\u{1f1eb}\u{1f1f7}", None);
    assert!((0..=flags.width()).all(|x| flags.hit(x) % 2 == 0));
    assert_eq!(flags.hit(flags.width()), 4);
}

#[test]
fn the_character_under_a_place_is_found() {
    let font = font();
    for (text, rtl) in [("bc d", None), ("בגד", None), ("bc בג d", None), ("bc בג d", Some(true)), ("b\u{1f1e9}\u{1f1ea}c", None)] {
        let line = font.line(text, rtl);
        let characters: Vec<char> = text.chars().collect();
        for x in 0..line.width() {
            let at = (0..line.len()).find(|&at| line.ranges(at..at + 1).any(|(left, width)| (left..left + width).contains(&x))).unwrap();
            let same = |place| crate::text_graphemes::floor(&characters, place);
            assert_eq!(same(line.under(x)), same(at), "{text} {rtl:?} {x}");
        }
        assert!(line.under(-5) <= line.len() && line.under(line.width() + 5) <= line.len());
    }
}

#[test]
fn arrows_by_word_follow_the_direction_of_the_paragraph() {
    let mut editor = Editor::default();
    editor.chars = "one two\nבג דה".chars().collect();
    for (from, rtl, key, to) in [(0, Some(false), 0x27, 4), (4, Some(false), 0x25, 0), (0, Some(true), 0x25, 4), (0, None, 0x27, 4), (8, None, 0x25, 11), (11, None, 0x27, 8)] {
        editor.move_to(from, false);
        assert!(word_key(&mut editor, rtl, key, false, false));
        assert_eq!(editor.cursor, to, "{from} {rtl:?} {key:#x}");
    }
}

#[test]
fn a_place_leads_back_to_its_character() {
    let font = font();
    for (text, rtl) in [("bc", None), ("בגד", None), ("bc בג d", None), ("bc בג d", Some(true)), ("ב12", None)] {
        let line = font.line(text, rtl);
        let advances = line.advances();
        for at in 0..line.len() {
            assert_eq!(advances[at], line.along(at));
            let (left, width) = line.ranges(at..at + 1).next().unwrap();
            if width < 6 { continue; }
            // The half on the side where the character begins.
            let near = if line.x(at) == left { left } else { left + width - 1 };
            assert_eq!(line.hit(near), at, "{text} {at}");
        }
        assert_eq!(advances[line.len()], line.width());
    }
    let line = font.line("בגד", None);
    assert_eq!((line.hit(-50), line.hit(50)), (3, 0));
}

#[test]
fn a_selection_has_one_place_for_each_direction() {
    let line = font().line("bc בג d", None);
    let of = |range| line.ranges(range).collect::<Vec<_>>();
    assert_eq!(of(0..7), [(0, 15), (15, 12), (27, 9)]);
    assert_eq!(of(1..4), [(6, 9), (21, 6)]);
    assert_eq!(of(4..5), [(15, 6)]);
    assert_eq!(of(3..3), []);
}

#[test]
fn a_field_scrolls_from_the_side_where_its_text_begins() {
    let font = font();
    for (text, rtl) in [("bcdefghi", false), ("בגדהוזחט", true)] {
        let line = font.line(text, None);
        assert_eq!(line.rtl, rtl);
        assert_eq!(line.scrolled(0, 3, 20), 0);
        assert_eq!(line.scrolled(0, 8, 20), 5);
        assert_eq!(line.scrolled(5, 6, 20), 5);
        assert_eq!(line.scrolled(5, 2, 20), 2);
        // The caret is inside of the field at every place.
        for cursor in 0..=8 {
            let origin = line.origin(20, line.scrolled(5, cursor, 20));
            assert!((0..=20).contains(&(origin + line.x(cursor))), "{text} {cursor}");
        }
    }
    let (left, right) = (font.line("bc", None), font.line("בג", None));
    assert_eq!((left.origin(20, 0), right.origin(20, 0)), (0, 8));
}

fn walk(text: &str, rtl: Option<bool>, from: usize, right: bool) -> Vec<usize> {
    let mut editor = Editor::default();
    editor.insert(text, 100);
    if text.contains('\n') { editor.chars = text.chars().collect(); }
    editor.move_to(from, false);
    let mut found = Vec::new();
    for _ in 0..text.chars().count() {
        let before = editor.cursor;
        arrow(&mut editor, rtl, right, false);
        if editor.cursor == before { break; }
        found.push(editor.cursor);
    }
    found
}

#[test]
fn arrow_keys_go_through_the_line_as_it_is_seen() {
    assert_eq!(walk("bcd", Some(false), 0, true), [1, 2, 3]);
    assert_eq!(walk("bcd", Some(false), 3, false), [2, 1, 0]);
    assert_eq!(walk("בגד", None, 0, false), [1, 2, 3]);
    assert_eq!(walk("בגד", None, 3, true), [2, 1, 0]);
    // Latin letters in a line from the right.
    assert_eq!(walk("ב cd", Some(true), 0, false), [1, 4, 3, 2]);
    assert_eq!(walk("ב cd", Some(true), 2, true), [3, 4, 1, 0]);
    assert_eq!(walk("b גד", Some(false), 0, true), [1, 4, 3, 2]);
    // A letter and its marks are one step.
    assert_eq!(walk("ב\u{5b0}\u{5bc}ג", None, 0, false), [3, 4]);
    // The next paragraph follows the end of the one before.
    assert_eq!(walk("בג\nד", None, 0, false), [1, 2, 3, 4]);
    assert_eq!(walk("בג\nד", None, 4, true), [3, 2, 1, 0]);
    for (text, rtl) in [("bc בג d", Some(false)), ("bc בג d", Some(true)), ("ב12 גד e", None)] {
        let line = font().line(text, rtl);
        let start = (0..=line.len()).min_by_key(|&at| line.x(at)).unwrap();
        let mut last = line.x(start);
        for at in walk(text, rtl, start, true) {
            assert!(line.x(at) >= last, "{text} {at}");
            last = line.x(at);
        }
        assert_eq!(Some(last), places(&line).into_iter().max());
    }
}

#[test]
fn arrow_keys_extend_and_end_a_selection_on_their_side() {
    let mut editor = Editor::default();
    editor.insert("בגדה", 100);
    editor.move_to(1, false);
    arrow(&mut editor, Some(true), false, true);
    arrow(&mut editor, Some(true), false, true);
    assert_eq!(editor.range(), 1..3);
    let kept = (editor.cursor, editor.anchor);
    arrow(&mut editor, Some(true), false, false);
    assert_eq!((editor.cursor, editor.range().is_empty()), (3, true));
    (editor.cursor, editor.anchor) = kept;
    arrow(&mut editor, Some(true), true, false);
    assert_eq!((editor.cursor, editor.range().is_empty()), (1, true));
}
