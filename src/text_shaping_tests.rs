//! Text in a font with its own rules: ligatures, kerning and marks.
use super::*;
use crate::font::layout::tests::{definitions_of, shorter, ligatures, lookup, marks_on, multiple, pairs, single, table, table_in};
use crate::font::layout::Tag;
use crate::font::tests::fixture_font_with;

#[path = "text_variants_tests.rs"]
mod variants;
#[path = "text_widths_tests.rs"]
mod widths;
#[path = "text_orthography_tests.rs"]
mod orthography;
#[path = "font_emoji_tests.rs"]
mod emoji;

const MORE: [(u32, u32); 4] = [(0x66, 6), (0x69, 4), (0x301, 5), (0x416, 2)];

/// The letters f and i are one glyph, o and V stand closer together, and the
/// acute accent has its place on A and o.
fn rules() -> Vec<([u8; 4], Vec<u8>)> {
    vec![
        (*b"GDEF", definitions_of(&[[1, 4, 1], [5, 5, 3], [6, 7, 1]])),
        (*b"GSUB", table(b"latn", &[(b"liga", &[0])], vec![lookup(4, 8, vec![ligatures(&[(6, &[(&[4], 7)])])])])),
        (*b"GPOS", table(b"latn", &[(b"kern", &[0]), (b"mark", &[1])], vec![
            lookup(2, 8, vec![pairs(4, &[(3, -100)])]),
            lookup(4, 0, vec![marks_on(&[(5, [350, 740])], &[(2, [340, 700]), (4, [300, 600])])]),
        ])),
    ]
}

fn font_of(fonts: &[(&str, Vec<u8>)]) -> FontSpec {
    let mut book = Book::empty();
    for (family, data) in fonts { book.add((*family).into(), 400, false, Arc::new(crate::font::Font::parse(data).unwrap())).unwrap(); }
    let families: Vec<crate::css::FontFamily> = fonts.iter().map(|font| font.0.into()).collect();
    FontSpec::new(&book, &families, 400, false, 100.0).unwrap()
}
fn ruled() -> FontSpec { font_of(&[("Rules", fixture_font_with(&MORE, rules()))]) }
fn places(shape: &Shape) -> Vec<i32> { (0..=shape.len()).map(|at| shape.x(at)).collect() }
fn glyphs(shape: &Shape) -> Vec<(u16, i32, i32)> { shape.glyphs.iter().map(|glyph| (glyph.id, glyph.x.round() as i32, glyph.y.round() as i32)).collect() }
fn canvas() -> Canvas {
    let mut canvas = Canvas::new(420, 160);
    canvas.pixels.fill(0xffffff);
    canvas
}

#[test]
fn a_ligature_has_a_place_for_each_of_its_characters() {
    let font = ruled();
    let shape = font.shape("ofio");
    assert_eq!(glyphs(&shape), [(4, 0, 0), (7, 60, 0), (4, 130, 0)]);
    assert_eq!((shape.len(), places(&shape), font.measure("ofio")), (4, vec![0, 60, 95, 130, 190], 190));
    for at in 0..=4 { assert_eq!(shape.hit(shape.x(at)), at); }
    assert_eq!([0, 59, 60, 95, 130, 190].map(|pixels| shape.fitting_count(0, pixels)), [0, 0, 1, 2, 3, 4]);
    // Tracked text keeps its letters apart.
    let apart = font.clone().with_ligatures(false).shape("ofio").with_letter_spacing(10);
    assert_eq!((glyphs(&apart).iter().map(|glyph| glyph.0).collect::<Vec<_>>(), places(&apart)), (vec![4, 6, 4, 4], vec![0, 70, 140, 210, 270]));
    // A glyph that the font makes in any case stays whole.
    let whole = font.shape("ofio").with_letter_spacing(10);
    assert_eq!((glyphs(&whole), places(&whole)), (vec![(4, 0, 0), (7, 70, 0), (4, 150, 0)], vec![0, 70, 105, 150, 210]));
    // The pen that looks for the end of a line measures the same.
    let font = &font.clone().with_ligatures(false);
    for text in ["oA\u{301}Vo\u{301} fi", "A\u{200b}\u{301}V", "\u{416}o\u{ad}V", "\u{301}oo"] {
        let (mut pen, mut read) = (Pen::default(), String::new());
        for character in text.chars() {
            read.push(character);
            assert_eq!(font.advance_pen_letter_spaced(&mut pen, character, 0, 10), font.shape(&read).with_letter_spacing(10).width(), "{read:?}");
        }
    }
    let font = ruled();
    // Characters without a picture can join the letters or keep them apart.
    assert_eq!(glyphs(&font.shape("f\u{200d}i")), [(7, 0, 0)]);
    assert_eq!(glyphs(&font.shape("f\u{200c}i")), [(6, 0, 0), (4, 60, 0)]);
    assert_eq!(places(&font.shape("f\u{200c}i")), [0, 60, 60, 120]);
}

#[test]
fn parts_of_a_ligature_are_painted_on_their_own() {
    let shape = ruled().shape("ofio");
    let paint = |ranges: &[[usize; 2]]| {
        let mut canvas = canvas();
        canvas.set_clip(Some(crate::paint::ClipRect::new(12, 4, 300, 140)));
        let clip = canvas.clip();
        for range in ranges { shape.draw_range(&mut canvas, 10, 5, 0, range[0], range[1]); }
        assert_eq!(canvas.clip(), clip);
        canvas.pixels
    };
    let ink = |pixels: &[u32]| pixels.iter().enumerate().filter(|pixel| *pixel.1 != 0xffffff).map(|pixel| (pixel.0 % 420) as i32 - 10).collect::<Vec<_>>();
    assert!(paint(&[[0, 2], [2, 4]]) == paint(&[[0, 4]]));
    let part = ink(&paint(&[[1, 2]]));
    assert!(!part.is_empty() && part.iter().all(|x| (60..95).contains(x)), "{part:?}");
    assert!(ink(&paint(&[[2, 2]])).is_empty());
}

#[test]
fn the_kerning_of_the_rules_replaces_the_older_table() {
    let font = ruled();
    let shape = font.shape("oVoV");
    assert_eq!((places(&shape), font.measure("oVoV")), (vec![0, 50, 118, 168, 236], 236));
    // A letter at the end of a line has its full width.
    assert_eq!([117, 118, 178].map(|pixels| shape.fitting_count(0, pixels)), [1, 2, 3]);
    assert_eq!([59, 60].map(|pixels| shape.fitting_count(0, pixels)), [0, 1]);
    // The font also has a kern table with the pair AV.
    assert_eq!(font.measure("AV"), 136);
    let old = font_of(&[("Old", fixture_font_with(&MORE, rules().into_iter().filter(|table| &table.0 != b"GPOS").collect()))]);
    assert_eq!((old.measure("AV"), old.shape("fiAV").width()), (128, 198));
    assert_eq!(font.measure("A V"), 68 + 30 + 68);
}

#[test]
fn marks_stand_on_their_letters_and_take_no_space() {
    let font = ruled();
    let shape = font.shape("o\u{301}VA\u{301}");
    assert_eq!(glyphs(&shape), [(4, 0, 0), (5, -5, -14), (3, 50, 0), (2, 118, 0), (5, 117, -4)]);
    assert_eq!(places(&shape), [0, 50, 50, 118, 186, 186]);
    // The mark is painted lower than the accent of the font on its own.
    let top = |text: &str| {
        let mut canvas = canvas();
        font.shape(text).draw(&mut canvas, 100, 40, 0);
        canvas.pixels.iter().position(|&pixel| pixel != 0xffffff).unwrap() / 420
    };
    assert_eq!(top("o\u{301}") - top("\u{301}"), 14);
    assert!(shape.paint_bounds().left <= 0 && shape.paint_bounds().top <= 14);
}

#[test]
fn one_font_draws_a_letter_with_its_marks() {
    let second = MORE.map(|(code, glyph)| (code, if code == 0x69 { 2 } else { glyph }));
    let fonts = [("First", fixture_font_with(&MORE[..2], rules())), ("Second", fixture_font_with(&second, rules()))];
    let faces = |text: &str| {
        let shape = font_of(&fonts).shape(text);
        shape.glyphs.iter().map(|glyph| glyph.face.as_ref().unwrap().family.clone()).collect::<Vec<_>>()
    };
    assert_eq!(faces("oo\u{301}o"), ["First", "Second", "Second", "First"]);
    // Other scripts are words of their own.
    assert_eq!(faces("o\u{416}\u{301}"), ["First", "Second", "Second"]);
    // A mark that no font has together with the letter comes from its own one.
    let apart = [("First", fixture_font_with(&[(0x4e00, 2)], rules())), ("Second", crate::font::tests::fixture_font_mapping(&[(0x301, 5)]))];
    let shape = font_of(&apart).shape("\u{4e00}\u{301}");
    assert_eq!((shape.len(), shape.glyphs.len(), shape.glyphs[1].face.as_ref().unwrap().family.as_str()), (2, 2, "Second"));
}

#[test]
fn every_beginning_of_a_text_measures_as_its_shape_does() {
    let mixed = font_of(&[("Rules", fixture_font_with(&MORE, rules())), ("Plain", crate::font::tests::fixture_font_mapping(&[(0x4e00, 7), (0x5d0, 4)]))]);
    let long: String = "oVfi".chars().cycle().take(150).collect();
    let marks: String = std::iter::once('o').chain(std::iter::repeat_n('\u{301}', 300)).chain("Vfi".chars()).collect();
    for size in [100.0, 13.0, 17.3] {
        let font = mixed.resized(size);
        for text in [&long, &marks, "oV fi\u{a0}fi  oV", "f\u{200d}io\u{301}V\u{4e00}oV\u{4e00}\u{301}\u{200b}fi\u{5d0}fi", "\u{301}oV", "AV\u{e000}AV"] {
            let characters: Vec<char> = text.chars().collect();
            let mut pen = Pen::default();
            for end in 0..characters.len() {
                let width = font.advance_pen(&mut pen, characters[end]);
                let before: String = characters[..=end].iter().collect();
                let shape = font.shape(&before);
                assert_eq!((shape.width(), shape.len(), font.measure(&before)), (width, end + 1, width), "{size} {before:?}");
                assert!(places(&shape).is_sorted(), "{size} {before:?} {:?}", places(&shape));
            }
        }
    }
    // Kerning goes on where a long word is divided.
    let kerned: String = std::iter::once('o').chain("oV".chars().cycle().take(200)).collect();
    assert_eq!(mixed.measure(&kerned), 60 + 100 * 118);
}

#[test]
fn pages_measure_and_break_the_words_that_they_paint() {
    let mut book = Book::empty();
    book.add("Rules".into(), 400, false, Arc::new(crate::font::Font::parse(&fixture_font_with(&MORE, rules())).unwrap())).unwrap();
    let none = std::collections::HashMap::new();
    let lines = |style: &str, text: &str| {
        let doc = crate::html::parse(&format!("<style>body{{margin:0;font:100px/120px Rules}}div{{{style}}}</style><body><div>{text}</div></body>"));
        let layout = crate::layout::build_viewport_with_fonts(&doc, 1000, 800, 1.0, &std::collections::HashMap::new(), &none, None, &book);
        layout.runs.iter().map(|run| (run.text.clone(), run.y / 120, run.x, run.width())).collect::<Vec<_>>()
    };
    let run = |text: &str, line, x, width| (text.to_owned(), line, x, width);
    // The ligature and the kerning decide whether both words fit.
    assert_eq!(lines("width:456px", "ofio oVoV"), [run("ofio", 0, 0, 190), run("oVoV", 0, 220, 236)]);
    assert_eq!(lines("width:455px", "ofio oVoV"), [run("ofio", 0, 0, 190), run("oVoV", 1, 0, 236)]);
    let kept = |width| lines(&format!("white-space:pre-wrap;width:{width}px"), "ofio oVoV").iter().map(|run| run.1).max();
    assert_eq!((kept(456), kept(455)), (Some(0), Some(1)));
    // The box around the text is as wide as the text.
    for style in ["float:left", "float:left;white-space:pre", "float:left;white-space:pre-wrap", "width:min-content", "float:left;letter-spacing:10px"] {
        let width = if style.contains("letter") { 270 } else { 190 };
        assert_eq!(lines(style, "ofio"), [run("ofio", 0, 0, width)], "{style}");
    }
    assert_eq!(lines("overflow-wrap:anywhere;width:100px", "ofio"), [run("o", 0, 0, 60), run("fi", 1, 0, 70), run("o", 2, 0, 60)]);
}

/// Beh has forms for its place in the word, alef only one for the end.
fn joining_font() -> FontSpec {
    let map = [(0x628, 6), (0x627, 4), (0x64e, 5), (0x5d0, 2), (0x28, 1), (0x29, 3)];
    let forms = table(b"arab", &[(b"fina", &[2]), (b"init", &[0]), (b"medi", &[1])], vec![
        lookup(1, 0, vec![single(&[(6, 2)])]), lookup(1, 0, vec![single(&[(6, 3)])]), lookup(1, 0, vec![single(&[(4, 1), (6, 7)])]),
    ]);
    font_of(&[("Joining", fixture_font_with(&map, vec![(*b"GSUB", forms)]))])
}

#[test]
fn letters_from_right_to_left_take_the_form_for_their_place() {
    let font = joining_font().with_right_to_left(true);
    let of = |text: &str| glyphs(&font.shape(text)).iter().map(|glyph| glyph.0).collect::<Vec<_>>();
    assert_eq!(of("\u{628}"), [6]);
    assert_eq!(of("\u{628}\u{628}\u{628}"), [2, 3, 7]);
    // Alef joins to the letter before it, and never to the one after it.
    assert_eq!(of("\u{628}\u{627}\u{628}"), [2, 1, 6]);
    assert_eq!(of("\u{628}\u{200c}\u{628}"), [6, 6]);
    assert_eq!(of("\u{628}\u{200d}"), [2]);
    // A word of any length joins as a whole.
    let long = of(&"\u{628}".repeat(100));
    assert_eq!((long[0], long[99], long[1..99].iter().all(|glyph| *glyph == 3)), (2, 7, true));
    // Brackets show their partner, with or without rules for the word.
    assert_eq!(of("(\u{5d0})"), [3, 2, 1]);
    assert_eq!(glyphs(&joining_font().shape("()")).iter().map(|glyph| glyph.0).collect::<Vec<_>>(), [1, 3]);
}

#[test]
fn parts_of_a_text_know_the_letters_around_them() {
    let font = joining_font().with_right_to_left(true);
    let of = |text: &str, joined: [bool; 2]| glyphs(&font.shape_joined(text, joined)).iter().map(|glyph| glyph.0).collect::<Vec<_>>();
    assert_eq!([[false, false], [true, false], [false, true], [true, true]].map(|joined| of("\u{628}", joined)), [[6], [7], [2], [3]]);
    assert_eq!(of("\u{628}\u{628}", [true, true]), [3, 3]);
    // Only the first and the last word have such a neighbor.
    assert_eq!(of("\u{628} \u{628} \u{628}", [true, true]).iter().filter(|glyph| [2, 3, 6, 7].contains(glyph)).copied().collect::<Vec<_>>(), [7, 6, 2]);
    // The pen measures what a part of the text has when it is painted.
    let text = "\u{628}\u{628}\u{627} \u{628}\u{628}";
    for joined in [[false, false], [true, false], [false, true], [true, true]] {
        for count in 1..=6 {
            let part: String = text.chars().take(count).collect();
            let mut pen = Pen::after(joined[0]);
            part.chars().for_each(|character| font.feed_spaced(&mut pen, character, 0, 0));
            assert_eq!(font.pen_width_joined(&mut pen, joined[1]), font.shape_joined(&part, joined).width(), "{part} {joined:?}");
        }
    }
    // A font without rules has the same forms as characters.
    let map = [(0x628, 6), (0xfe90, 7), (0xfe91, 2), (0xfe92, 3)];
    let older = font_of(&[("Older", fixture_font_with(&map, Vec::new()))]).with_right_to_left(true);
    assert_eq!(glyphs(&older.shape_joined("\u{628}\u{628}", [true, true])).iter().map(|glyph| glyph.0).collect::<Vec<_>>(), [3, 3]);
}

#[test]
fn letters_of_two_fonts_join() {
    // The second font brings the letter teh with the same forms.
    let forms = || vec![(*b"GSUB", table(b"arab", &[(b"fina", &[2]), (b"init", &[0]), (b"medi", &[1])], vec![
        lookup(1, 0, vec![single(&[(6, 2)])]), lookup(1, 0, vec![single(&[(6, 3)])]), lookup(1, 0, vec![single(&[(6, 7)])]),
    ]))];
    let font = font_of(&[("One", fixture_font_with(&[(0x628, 6)], forms())), ("Two", fixture_font_with(&[(0x62a, 6)], forms()))]).with_right_to_left(true);
    let of = |text: &str| glyphs(&font.shape(text)).iter().map(|glyph| glyph.0).collect::<Vec<_>>();
    assert_eq!(of("\u{628}\u{62a}\u{628}"), [2, 3, 7]);
    assert_eq!(of("\u{62a}\u{628} \u{62a}").iter().filter(|glyph| [2, 3, 6, 7].contains(glyph)).copied().collect::<Vec<_>>(), [2, 7, 6]);
}

#[test]
fn places_from_right_to_left_count_from_the_right_side() {
    let font = joining_font().with_right_to_left(true);
    let text = "\u{628}\u{628}\u{627} \u{5d0}(";
    let shape = font.shape(text);
    let along: Vec<i32> = (0..=shape.len()).map(|at| shape.along(at)).collect();
    assert_eq!((shape.width(), font.measure(text)), (along[shape.len()], along[shape.len()]));
    assert!(along.windows(2).all(|pair| pair[0] < pair[1]), "{along:?}");
    assert_eq!(places(&shape), along.iter().map(|along| shape.width() - along).collect::<Vec<_>>());
    for at in 0..=shape.len() { assert_eq!(shape.hit(shape.x(at)), at); }
    // Every glyph stands on the left side of its own part.
    let drawn: Vec<i32> = shape.glyphs.iter().map(|glyph| shape.left(glyph)).collect();
    assert_eq!(drawn, (1..=shape.len()).map(|at| shape.x(at)).collect::<Vec<_>>());
    assert_eq!(shape.fitting_count(0, along[2]), 2);
    // Two parts of the text give the picture of the whole.
    let paint = |ranges: &[[usize; 2]]| {
        let mut canvas = canvas();
        for range in ranges { shape.draw_range(&mut canvas, 4, 5, 0, range[0], range[1]); }
        canvas.pixels
    };
    assert!(paint(&[[0, 2], [2, 6]]) == paint(&[[0, 6]]) && paint(&[[0, 2]]) != paint(&[[0, 6]]));
}

#[test]
fn fonts_without_joining_rules_use_their_joined_characters() {
    // The forms on its own, at the end, at the begin and in the middle.
    let map = [(0x628, 6), (0xfe90, 7), (0xfe91, 2), (0xfe92, 3), (0x627, 4), (0x644, 5), (0xfefb, 1)];
    let font = font_of(&[("Older", fixture_font_with(&map, Vec::new()))]).with_right_to_left(true);
    let of = |text: &str| glyphs(&font.shape(text)).iter().map(|glyph| glyph.0).collect::<Vec<_>>();
    assert_eq!(of("\u{628}\u{628}\u{628}"), [2, 3, 7]);
    // Lam and alef are one picture with a place for each of them.
    let both = font.shape("\u{644}\u{627}");
    assert_eq!((glyphs(&both).len(), both.glyphs[0].id, both.glyphs[0].count), (1, 1, 2));
    assert!(both.x(1) < both.x(0) && both.x(2) < both.x(1));
    // Without that picture each has its own form, also with a mark between.
    let map = [(0x644, 5), (0x627, 4), (0xfedf, 2), (0xfee0, 3), (0xfe8e, 7), (0x628, 6), (0xfe91, 1), (0x64e, 5)];
    let font = font_of(&[("Apart", fixture_font_with(&map, Vec::new()))]).with_right_to_left(true);
    let of = |text: &str| glyphs(&font.shape(text)).iter().map(|glyph| glyph.0).collect::<Vec<_>>();
    assert_eq!(of("\u{644}\u{627}"), [2, 7]);
    assert_eq!(of("\u{628}\u{644}\u{64e}\u{627}"), [1, 3, 5, 7]);
}

/// The letters ka, ra and ta, the halant, the sign i and the dotted circle.
const HINDI: [(u32, u32); 6] = [(0x915, 2), (0x924, 3), (0x94d, 5), (0x93f, 4), (0x930, 6), (0x25cc, 7)];

/// Ka has a half form in fonts with this name of the script, and the sign i
/// stands closer to the letter in fonts with that one.
fn indic(name: &[u8; 4], places: &[u8; 4]) -> Vec<([u8; 4], Vec<u8>)> {
    vec![
        (*b"GSUB", table(name, &[(b"half", &[0])], vec![lookup(4, 0, vec![ligatures(&[(2, &[(&[5], 7)])])])])),
        (*b"GPOS", table(places, &[(b"dist", &[0])], vec![lookup(2, 0, vec![pairs(4, &[(3, -100)])])])),
    ]
}
fn hindi(rules: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> { fixture_font_with(&HINDI, rules) }
fn ids(shape: &Shape) -> Vec<u16> { shape.glyphs.iter().map(|glyph| glyph.id).collect() }

#[test]
fn a_syllable_has_the_order_of_its_script() {
    let font = font_of(&[("Rules", hindi(indic(b"dev2", b"dev2")))]);
    let shape = font.shape("क्ति");
    assert_eq!(ids(&shape), [4, 7, 3]);
    // Its glyphs stand for all of its characters. The caret has a place for
    // each of the consonants.
    assert!(shape.glyphs.iter().all(|glyph| (glyph.first, glyph.count) == (0, 4)));
    let all = places(&shape);
    assert!(all.is_sorted() && all.len() == 5 && all[1] == all[2] && all[3] == all[4] && all[1] * 2 == all[4], "{all:?}");
    assert_eq!(ids(&font.shape("तिक्ति")), [4, 3, 4, 7, 3]);
    // The older rules work also, and Odia has only newer ones.
    assert_eq!(ids(&font_of(&[("Older", hindi(indic(b"deva", b"deva")))]).shape("क्ति")), [4, 7, 3]);
    let odia = |name| fixture_font_with(&[(0xb15, 2), (0xb47, 4)], indic(name, name));
    assert_eq!([b"ory2", b"orya"].map(|name| ids(&font_of(&[("Odia", odia(name))]).shape("\u{b15}\u{b47}"))), [vec![4, 2], vec![2, 4]]);
}

#[test]
fn places_come_from_rules_of_the_same_kind() {
    let width = |substitutions, positions| font_of(&[("Rules", hindi(indic(substitutions, positions)))]).measure("ति");
    let all = width(b"dev2", b"grek");
    assert_eq!([width(b"dev2", b"dev2"), width(b"deva", b"deva"), width(b"dev2", b"DFLT")], [all - 10; 3]);
    assert_eq!([width(b"dev2", b"deva"), width(b"deva", b"dev2")], [all; 2]);
}

#[test]
fn a_font_with_rules_for_the_script_writes_whole_syllables() {
    let fonts = [("Plain", hindi(Vec::new())), ("Rules", hindi(indic(b"dev2", b"dev2")))];
    let faces = |fonts: &[(&str, Vec<u8>)], text: &str| {
        let shape = font_of(fonts).shape(text);
        shape.glyphs.iter().map(|glyph| (glyph.face.as_ref().unwrap().family.chars().next().unwrap(), glyph.id)).collect::<Vec<_>>()
    };
    assert_eq!(faces(&fonts, "क"), [('P', 2)]);
    assert_eq!(faces(&fonts, "क्ति"), [('R', 4), ('R', 7), ('R', 3)]);
    // Without such a font the first one shows the characters in their order.
    assert_eq!(faces(&fonts[..1], "कि"), [('P', 2), ('P', 4)]);
    // A font that lacks a character of the syllable is no help.
    let part = [fonts[0].clone(), ("Rules", fixture_font_with(&HINDI[..2], indic(b"dev2", b"dev2")))];
    assert_eq!(faces(&part, "क्ति").iter().map(|glyph| glyph.0).collect::<String>(), "PPPP");
}

#[test]
fn long_words_are_not_cut_inside_of_a_syllable() {
    let font = font_of(&[("Rules", hindi(indic(b"dev2", b"dev2")))]);
    for before in 25..40 {
        let text: String = std::iter::repeat_n('त', before).chain("क्ति".chars()).chain(std::iter::repeat_n('त', 40)).collect();
        let shape = font.shape(&text);
        assert_eq!(ids(&shape)[before..before + 3], [4, 7, 3], "{before}");
    }
    let text = "क्तिर्कि ति क्\u{200d}त ि र्र्र् a\u{a0}िक्ति".repeat(4);
    let characters: Vec<char> = text.chars().collect();
    let mut pen = Pen::default();
    for end in 0..characters.len() {
        let width = font.advance_pen(&mut pen, characters[end]);
        let before: String = characters[..=end].iter().collect();
        let shape = font.shape(&before);
        assert_eq!((shape.width(), shape.len(), font.measure(&before)), (width, end + 1, width), "{before:?}");
        assert!(places(&shape).is_sorted(), "{before:?} {:?}", places(&shape));
    }
}

/// The letter o has a wider form in Turkish.
fn turkish() -> Vec<u8> {
    fixture_font_with(&MORE, vec![(*b"GSUB", table_in(b"latn", b"TRK ", &[(b"locl", &[0])], vec![lookup(1, 0, vec![single(&[(4, 7)])])]))])
}

#[test]
fn a_language_chooses_its_own_forms() {
    let font = font_of(&[("Turkish", turkish())]);
    let of = |language: Option<&[u8; 4]>, text: &str| ids(&font.clone().with_language(language.copied()).shape(text));
    // The same words again, so that remembered ones stay apart.
    for _ in 0..2 {
        assert_eq!((of(None, "oo"), of(Some(b"TRK "), "oo"), of(Some(b"DEU "), "oo")), (vec![4, 4], vec![7, 7], vec![4, 4]));
    }
    let measure = |language: Option<&[u8; 4]>| font.clone().with_language(language.copied()).measure("oo");
    assert_eq!((measure(None), measure(Some(b"TRK "))), (120, 140));
}

#[test]
fn the_style_and_the_rule_choose_a_language_before_the_text() {
    let file = std::sync::Arc::new(crate::font::Font::parse(&turkish()).unwrap());
    let shaped = |rule: &str, own: &str, language: Option<&[u8; 4]>| {
        let rule = crate::css::font_faces(&format!("@font-face{{font-family:F;src:url(a.ttf);{rule}}}")).remove(0);
        let mut book = Book::empty();
        book.add_page_font(&rule, &file).unwrap();
        let mut settings = crate::css::FontSettings::default();
        assert!(settings.read("font-language-override", own));
        let font = FontSpec::new(&book, &["F".into()], 400, false, 100.0).unwrap().with_language(language.copied()).with_settings(settings.shared());
        // Again, so that remembered words stay apart.
        assert_eq!(ids(&font.shape("oo")), ids(&font.shape("oo")));
        (ids(&font.shape("oo"))[0], font.measure("oo"))
    };
    let (usual, turkish) = ((4, 120), (7, 140));
    let rule = "font-language-override:'TRK'";
    for (rule, own, language, expected) in [
        ("", "normal", None, usual), ("", "'TRK'", None, turkish), ("", "'TRK '", Some(b"DEU "), turkish), ("", "'DEU'", Some(b"TRK "), usual), ("", "'trk'", Some(b"TRK "), usual), ("", "normal", Some(b"TRK "), turkish),
        (rule, "normal", None, turkish), (rule, "normal", Some(b"DEU "), turkish), (rule, "'DEU'", None, usual), (rule, "'DEU'", Some(b"TRK "), usual),
        ("font-language-override:'DEU'", "normal", Some(b"TRK "), usual), ("font-language-override:'DEU'", "'TRK'", None, turkish),
    ] {
        assert_eq!(shaped(rule, own, language), expected, "{rule} {own} {language:?}");
    }
}

#[test]
fn pages_give_their_language_to_the_font() {
    let mut book = Book::empty();
    book.add("Turkish".into(), 400, false, Arc::new(crate::font::Font::parse(&turkish()).unwrap())).unwrap();
    let none = std::collections::HashMap::new();
    let widths = |body: &str| {
        let doc = crate::html::parse(&format!("<style>body{{margin:0;font:100px/120px Turkish}}</style><body>{body}</body>"));
        let layout = crate::layout::build_viewport_with_fonts(&doc, 1000, 800, 1.0, &std::collections::HashMap::new(), &none, None, &book);
        layout.runs.iter().map(|run| run.width()).collect::<Vec<_>>()
    };
    assert_eq!(widths("<div>oo</div><div lang=tr>oo</div><div lang=TR-tr><span>oo</span></div><div lang=de>oo</div><div lang=tr><div lang=''>oo</div></div>"), [120, 140, 140, 120, 120]);
    assert_eq!(widths("<div style='font-language-override:\"TRK\"'>oo<div lang=de>oo</div><div style='font-language-override:normal'>oo</div></div><div lang=tr style='font-language-override:\"DEU\"'>oo</div>"), [140, 140, 120, 120]);
    // A box is as wide as the form of its text.
    assert_eq!(widths("<div lang=tr style='width:139px;overflow-wrap:anywhere'>oo</div>"), [70, 70]);
}

/// Besides the usual rules, f and o have a rare ligature, o has other forms,
/// and a feature of the font itself moves it.
fn choices() -> Vec<([u8; 4], Vec<u8>)> {
    vec![
        (*b"GSUB", table(b"latn", &[(b"dlig", &[1]), (b"liga", &[0]), (b"rlig", &[4]), (b"salt", &[2]), (b"smcp", &[3])], vec![
            lookup(4, 0, vec![ligatures(&[(6, &[(&[4], 7)])])]),
            lookup(4, 0, vec![ligatures(&[(3, &[(&[4], 7)])])]),
            lookup(3, 0, vec![multiple(&[(4, &[6, 2, 7])])]),
            lookup(1, 0, vec![single(&[(4, 2)])]),
            lookup(1, 0, vec![single(&[(2, 7)])]),
        ])),
        (*b"GPOS", table(b"latn", &[(b"PUSH", &[1]), (b"kern", &[0])], vec![lookup(2, 0, vec![pairs(4, &[(3, -100)])]), lookup(2, 0, vec![pairs(4, &[(4, 300)])])])),
    ]
}

/// A face with descriptors of the page, and text with settings of its own.
fn chosen(tables: Vec<([u8; 4], Vec<u8>)>, rule: &str, own: &[(&str, &str)]) -> FontSpec {
    let mut book = Book::empty();
    let face = crate::css::font_faces(&format!("@font-face{{font-family:F;src:url(a.ttf);{rule}}}")).remove(0);
    book.add_page_font(&face, &Arc::new(crate::font::Font::parse(&fixture_font_with(&MORE, tables)).unwrap())).unwrap();
    let mut settings = crate::css::FontSettings::default();
    for (name, value) in own { assert!(settings.read(name, value), "{value}"); }
    FontSpec::new(&book, &["F".into()], 400, false, 100.0).unwrap().with_settings(settings.shared())
}
fn featured(rule: &str, own: &str) -> FontSpec {
    let rule = if rule.is_empty() { String::new() } else { format!("font-feature-settings:{rule}") };
    chosen(choices(), &rule, &[("font-feature-settings", if own.is_empty() { "normal" } else { own })])
}
fn numbers(shape: &Shape) -> Vec<u16> { shape.glyphs.iter().map(|glyph| glyph.id).collect() }

#[test]
fn the_text_the_spacing_and_the_face_choose_features_in_this_order() {
    let settings = [("", None), ("'TAG'", Some(true)), ("'TAG' off", Some(false))];
    let mut cases = 0;
    for (tag, text, usual) in [("liga", "fi", true), ("dlig", "Vo", false), ("smcp", "o", false)] {
        for (rule, of_face) in settings {
            for (own, of_text) in settings {
                for spaced in [false, true] {
                    let font = featured(&rule.replace("TAG", tag), &own.replace("TAG", tag)).with_ligatures(!spaced);
                    let before = of_face.unwrap_or(usual) && !(spaced && tag != "smcp");
                    let on = numbers(&font.shape(text)) != numbers(&featured("'liga' 0", "").shape(text));
                    assert_eq!(on, of_text.unwrap_or(before), "{tag} {rule} {own} {spaced}");
                    assert_eq!(font.measure(text), font.shape(text).width());
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 54);
}

#[test]
fn numbers_choose_among_the_forms_of_a_letter() {
    let forms = |own: &str| numbers(&featured("", own).shape("o"));
    assert_eq!(["", "'salt' 0", "'salt'", "'salt' 1", "'salt' 2", "'salt' 3"].map(forms), [vec![4], vec![4], vec![6], vec![6], vec![7], vec![7]]);
    // The font has no fourth form. Rules without a choice take any number.
    assert_eq!(["'salt' 4", "'salt' 4294967295", "'smcp' 9"].map(forms), [vec![4], vec![4], vec![7]]);
    // The last one of equal names counts, and names have a case.
    assert_eq!(["'salt' 2, 'salt' 1", "'salt', 'salt' 0", "'SALT'", "'none'"].map(forms), [vec![6], vec![4], vec![4], vec![4]]);
    let faces = |own: &str| featured("", own).face('o').unwrap();
    assert!(faces("'none', 'SALT'").font.glyph_index('o') == 4 && faces("'none'").shaper.kerns(Default::default()));
}

#[test]
fn needed_features_stay_and_others_place_letters() {
    // The glyph that comes from the small capital is replaced again.
    assert_eq!(numbers(&featured("", "'smcp', 'rlig' 0").shape("o")), [7]);
    let width = |rule: &str, own: &str| featured(rule, own).measure("ooV");
    // The letters are 60, 60 and 68 wide, and the last two stand closer by 10.
    assert_eq!((width("", ""), width("", "'kern' 0"), width("'kern' off", ""), width("'kern' off", "'kern' on")), (178, 188, 188, 178));
    assert_eq!((width("", "'PUSH'"), width("'PUSH'", ""), width("'PUSH'", "'PUSH' 0"), width("", "'push'")), (208, 208, 178, 178));
    // Fonts with the older table only.
    let older = |rule: &str, own: &[(&str, &str)]| chosen(Vec::new(), rule, own).measure("AV");
    let kerned = older("", &[]);
    assert!(older("", &[("font-feature-settings", "'kern' 0")]) > kerned);
    assert_eq!((older("font-feature-settings:'kern' 0", &[]), older("font-feature-settings:'kern' 0", &[("font-feature-settings", "'kern'")])), (older("", &[("font-feature-settings", "'kern' 0")]), kerned));
}

#[test]
fn joined_letters_keep_their_forms() {
    let tables = || vec![(*b"GSUB", table(b"arab", &[(b"calt", &[1]), (b"init", &[0]), (b"ss01", &[2])], vec![
        lookup(1, 0, vec![single(&[(4, 6)])]), lookup(1, 0, vec![single(&[(3, 2)])]), lookup(1, 0, vec![single(&[(6, 7)])]),
    ]))];
    let shape = |own: &str| {
        let more = [(0x628, 4), (0x62a, 3)];
        let mut book = Book::empty();
        book.add("F".into(), 400, false, Arc::new(crate::font::Font::parse(&fixture_font_with(&more, tables())).unwrap())).unwrap();
        let mut settings = crate::css::FontSettings::default();
        assert!(settings.read("font-feature-settings", own));
        let font = FontSpec::new(&book, &["F".into()], 400, false, 100.0).unwrap().with_settings(settings.shared()).with_right_to_left(true);
        numbers(&font.shape("\u{628}\u{62a}"))
    };
    assert_eq!((shape("normal"), shape("'init' 0"), shape("'init' 0, 'calt' 0"), shape("'ss01'")), (vec![6, 2], vec![6, 2], vec![6, 3], vec![7, 2]));
}

#[test]
fn a_face_remembers_rules_for_some_settings_at_a_time() {
    let font = featured("", "");
    let mut shapes = Vec::new();
    for number in 0..200u32 {
        let mut settings = crate::css::FontSettings::default();
        settings.read("font-feature-settings", &format!("'salt' {}, 'x{:03}'", number % 5, number));
        shapes.push(numbers(&font.clone().with_settings(settings.shared()).shape("o"))[0]);
    }
    assert!(shapes.chunks(5).all(|forms| forms == [4, 6, 7, 7, 4]), "{shapes:?}");
}

/// The letters ka and ra, the halant, the signs e and aa of Sinhala, and the
/// dotted circle. The vowel oo is all of its parts in one glyph.
const SINHALA: [(u32, u32); 7] = [(0xddd, 1), (0xd9a, 2), (0xdbb, 3), (0xdca, 4), (0xdd9, 5), (0xdcf, 6), (0x25cc, 7)];

fn sinhala(features: &[(&[u8; 4], &[u16])], rules: Vec<crate::font::layout::tests::Lookup>) -> FontSpec {
    font_of(&[("Sinhala", fixture_font_with(&SINHALA, vec![(*b"GSUB", table(b"sinh", features, rules))]))])
}

#[test]
fn clusters_have_their_order_in_every_font() {
    let font = font_of(&[("Sinhala", fixture_font_with(&SINHALA, Vec::new()))]);
    for (text, wanted) in [("\u{d9a}\u{dd9}", vec![5, 2]), ("\u{d9a}\u{ddd}\u{d9a}", vec![5, 2, 6, 4, 2]), ("\u{dd9}", vec![5, 7]), ("\u{d9a}\u{dca}\u{d9a}\u{dd9}", vec![2, 4, 5, 2])] {
        assert_eq!(ids(&font.shape(text)), wanted, "{text:?}");
    }
    let shape = font.shape("\u{d9a}\u{ddd}\u{d9a}");
    assert_eq!(shape.glyphs.iter().map(|glyph| (glyph.first, glyph.count)).collect::<Vec<_>>(), [(0, 2), (0, 2), (0, 2), (0, 2), (2, 1)]);
    let all = places(&shape);
    assert!(all.len() == 4 && all[0] == 0 && all[1] == all[2] && all[2] < all[3], "{all:?}");
}

#[test]
fn a_font_forms_clusters_in_their_stages() {
    let pair = |first: u16, second: u16| lookup(4, 0, vec![ligatures(&[(first, &[(&[second], 7)])])]);
    let shaped = |feature: &[u8; 4], rule, text: &str| ids(&sinhala(&[(feature, &[0])], vec![rule]).shape(text));
    // A halant that the font replaces holds no sign back.
    assert_eq!(shaped(b"half", pair(2, 4), "\u{d9a}\u{dca}\u{d9a}\u{dd9}"), [5, 7, 2]);
    // The form of ra goes behind its letter, and is made only at the start.
    assert_eq!(shaped(b"rphf", pair(3, 4), "\u{dbb}\u{dca}\u{d9a}\u{dd9}"), [5, 2, 7]);
    assert_eq!(shaped(b"rphf", pair(3, 4), "\u{d9a}\u{dca}\u{dbb}\u{dca}\u{d9a}"), [2, 4, 3, 4, 2]);
    // The other one goes in front, and vowels before it.
    assert_eq!(shaped(b"pref", pair(4, 3), "\u{d9a}\u{dca}\u{dbb}\u{dd9}"), [5, 7, 2]);
    // The rules for forms stay in a cluster and see the order of the text.
    // Those after them see the new order and the whole run.
    let two = "\u{d9a}\u{d9a}\u{dd9}";
    for (feature, across, signs) in [(b"cjct", vec![2, 5, 2], vec![2, 7]), (b"akhn", vec![2, 5, 2], vec![2, 7]), (b"psts", vec![2, 5, 2], vec![7, 2])] {
        assert_eq!((shaped(feature, pair(2, 2), two), shaped(feature, pair(2, 5), two)), (across, signs), "{feature:?}");
    }
    assert_eq!(shaped(b"pres", pair(5, 2), two), [2, 7]);
}

#[test]
fn clusters_in_vertical_text_have_its_forms_and_no_ligatures() {
    let pair = || lookup(4, 0, vec![ligatures(&[(2, &[(&[2], 7)])])]);
    let to = |glyph| lookup(1, 0, vec![single(&[(2, glyph)])]);
    let two = "\u{d9a}\u{d9a}";
    for (tag, upright) in [(b"rlig", vec![2, 2]), (b"liga", vec![2, 2]), (b"clig", vec![2, 2]), (b"abvs", vec![7]), (b"akhn", vec![2, 2])] {
        let font = sinhala(&[(tag, &[0])], vec![pair()]);
        assert_eq!(forms(&font, two, Stance::Upright), upright, "{tag:?}");
        // Text on its side has the rules of a line.
        let level = forms(&font, two, Stance::Level);
        assert_eq!(forms(&font, two, Stance::Sideways), level, "{tag:?}");
        assert_eq!(level, if tag == b"akhn" { vec![2, 2] } else { vec![7] }, "{tag:?}");
    }
    // Each stance has its own form, after the signs have their order, and the
    // glyphs that a font has turned are not used.
    let font = sinhala(&[(b"vert", &[0]), (b"vrt2", &[1]), (b"vrtr", &[2])], vec![to(3), to(4), to(6)]);
    for (stance, wanted) in [(Stance::Level, [5, 2]), (Stance::Upright, [5, 3]), (Stance::Sideways, [5, 6])] {
        assert_eq!(forms(&font, "\u{d9a}\u{dd9}", stance), wanted, "{stance:?}");
    }
}

#[test]
fn rules_give_marks_their_width_in_clusters() {
    let width = |rules| font_of(&[("Sinhala", fixture_font_with(&SINHALA, rules))]).measure("\u{d9a}\u{dd9}");
    let marks = || (*b"GDEF", definitions_of(&[[1, 4, 1], [5, 5, 3], [6, 7, 1]]));
    let base = font_of(&[("Sinhala", fixture_font_with(&SINHALA, Vec::new()))]).measure("\u{d9a}");
    assert_eq!(width(vec![marks()]), base);
    let wide = (*b"GPOS", table(b"sinh", &[(b"dist", &[0])], vec![lookup(2, 0, vec![pairs(5, &[(2, 300)])])]));
    assert_eq!(width(vec![marks(), wide]), base + 30);
}

#[test]
fn letters_of_phags_pa_take_the_form_for_their_place() {
    let rules = table(b"phag", &[(b"fina", &[1]), (b"init", &[0])], vec![lookup(1, 0, vec![single(&[(2, 4)])]), lookup(1, 0, vec![single(&[(2, 5)])])]);
    let font = font_of(&[("Phags-pa", fixture_font_with(&[(0xa843, 2)], vec![(*b"GSUB", rules)]))]);
    assert_eq!(ids(&font.shape("\u{a843}\u{a843}\u{a843}")), [4, 2, 5]);
}

/// The letter ka, the medial ra, the halant, and the signs e and u of Myanmar.
const BURMESE: [(u32, u32); 6] = [(0x1000, 2), (0x103c, 3), (0x1039, 4), (0x1031, 5), (0x102f, 6), (0x25cc, 7)];

fn burmese(name: &[u8; 4], features: &[(&[u8; 4], &[u16])], rules: Vec<crate::font::layout::tests::Lookup>) -> Vec<u8> {
    fixture_font_with(&BURMESE, vec![(*b"GSUB", table(name, features, rules))])
}

#[test]
fn myanmar_has_its_order_in_fonts_with_the_newer_rules() {
    let pair = |first: u16, second: u16| lookup(4, 0, vec![ligatures(&[(first, &[(&[second], 7)])])]);
    let shaped = |name: &[u8; 4], feature: &[u8; 4], rule, text: &str| ids(&font_of(&[("Rules", burmese(name, &[(feature, &[0])], vec![rule]))]).shape(text));
    let word = "\u{1000}\u{103c}\u{1031}\u{102f}";
    // Rules see the new order, and those for forms only one cluster.
    assert_eq!(shaped(b"mym2", b"pref", pair(3, 2), word), [5, 7, 6]);
    assert_eq!(shaped(b"mym2", b"blwf", pair(4, 2), "\u{1000}\u{1039}\u{1000}\u{1031}"), [5, 2, 7]);
    let two = "\u{1000}\u{1000}";
    assert_eq!((shaped(b"mym2", b"pstf", pair(2, 2), two), shaped(b"mym2", b"psts", pair(2, 2), two)), (vec![2, 2], vec![7]));
    // The older rules keep the order of the text.
    assert_eq!(shaped(b"mymr", b"rlig", pair(3, 2), word), [2, 3, 5, 6]);
    let shape = font_of(&[("Rules", burmese(b"mym2", &[(b"pref", &[0])], vec![pair(3, 2)]))]).shape(word);
    assert!(shape.glyphs.iter().all(|glyph| (glyph.first, glyph.count) == (0, 4)) && places(&shape).is_sorted());
}

#[test]
fn a_later_font_with_the_newer_rules_writes_myanmar() {
    let rules = || vec![lookup(1, 0, vec![single(&[(7, 6)])])];
    let fonts = [("Older", burmese(b"mymr", &[(b"locl", &[0])], rules())), ("Newer", burmese(b"mym2", &[(b"locl", &[0])], rules()))];
    // A font for all text comes after those that the page names.
    let mut listed = vec![("Other", fixture_font_with(&[], vec![])), ("serif", fonts[1].1.clone())];
    listed.splice(1..1, fonts.clone());
    let last = font_of(&listed).shape("\u{1000}\u{1031}");
    assert!(last.glyphs.iter().all(|glyph| glyph.face.as_ref().unwrap().family == "Newer"));
    let faces = |text: &str| font_of(&fonts).shape(text).glyphs.iter().map(|glyph| (glyph.face.as_ref().unwrap().family.chars().next().unwrap(), glyph.id)).collect::<Vec<_>>();
    assert_eq!(faces("\u{1000}\u{1031}"), [('N', 5), ('N', 2)]);
    assert_eq!(faces("\u{1000}"), [('O', 2)]);
}

/// A font without rules that has these characters besides the usual ones.
fn letters(more: &[(u32, u32)]) -> Vec<u8> { fixture_font_with(more, vec![]) }

#[test]
fn fonts_without_rules_draw_either_form_of_an_accent() {
    let [parts, whole] = [&[(0x65, 2), (0x302, 5)][..], &[(0x65, 2), (0xea, 6)]].map(letters);
    let fonts = [font_of(&[("Parts", parts.clone())]), font_of(&[("Whole", whole.clone())])];
    for text in ["\u{ea}", "e\u{302}"] {
        assert_eq!(fonts.each_ref().map(|font| ids(&font.shape(text))), [vec![2, 5], vec![6]], "{text:?}");
    }
    // Both characters of the text have a place, and the letter has the width.
    let shape = fonts[1].shape("oe\u{302}o");
    let [letter, accent] = ["o", "\u{ea}"].map(|text| fonts[1].measure(text));
    assert_eq!((ids(&shape), places(&shape)), (vec![4, 6, 4], vec![0, letter, letter + accent, letter + accent, 2 * letter + accent]));
    // Measuring goes the same way, one character at a time.
    let mut pen = Pen::default();
    let widths: Vec<i32> = "oe\u{302}o".chars().map(|character| fonts[1].advance_pen(&mut pen, character)).collect();
    assert_eq!(widths, [letter, letter + fonts[1].measure("e"), letter + accent, 2 * letter + accent]);
    // The first font that can draw the letter with its accent does so.
    let family = |fonts: &[(&str, Vec<u8>)], text: &str| font_of(fonts).shape(text).glyphs.iter().map(|glyph| glyph.face.as_ref().unwrap().family.clone()).collect::<Vec<_>>();
    let letter = letters(&[(0x65, 2)]);
    assert_eq!(family(&[("Letter", letter.clone()), ("Whole", whole.clone()), ("Parts", parts.clone())], "e\u{302}"), ["Whole"]);
    assert_eq!(family(&[("Letter", letter.clone()), ("Parts", parts.clone())], "\u{ea}"), ["Parts", "Parts"]);
    assert_eq!(family(&[("Letter", letter), ("Whole", whole)], "e"), ["Letter"]);
}

#[test]
fn rules_see_the_characters_that_the_font_has() {
    // The accent has a place only on glyph 4, which stands for the letter with
    // a dot below.
    let font = font_of(&[("Rules", fixture_font_with(&[(0x65, 2), (0x1eb9, 4), (0x302, 5)], vec![(*b"GDEF", definitions_of(&[[2, 4, 1], [5, 5, 3]])),
        (*b"GPOS", table(b"latn", &[(b"mark", &[0])], vec![lookup(4, 0, vec![marks_on(&[(5, [0, 0])], &[(4, [100, 200])])])]))]))]);
    for text in ["\u{1ec7}", "e\u{323}\u{302}", "e\u{302}\u{323}", "\u{1eb9}\u{302}"] {
        let shape = font.shape(text);
        assert_eq!((ids(&shape), glyphs(&shape)[1].2), (vec![4, 5], 20), "{text:?}");
        assert_eq!(font.measure(text), font.measure("\u{1eb9}"));
    }
}

#[test]
fn korean_letters_are_drawn_as_syllables() {
    let syllables = font_of(&[("Syllables", letters(&[(0xac00, 6), (0xac01, 7), (0x1100, 2), (0x1161, 3)]))]);
    assert_eq!(["\u{1100}\u{1161}", "\u{1100}\u{1161}\u{11a8}", "\u{ac00}\u{11a8}", "\u{1100}\u{1161}\u{1100}\u{1161}"].map(|text| ids(&syllables.shape(text))), [vec![6], vec![7], vec![7], vec![6, 6]]);
    let single = font_of(&[("Letters", letters(&[(0x1100, 2), (0x1161, 3), (0x11a8, 6)]))]);
    assert_eq!(ids(&single.shape("\u{ac01}")), [2, 3, 6]);
    assert_eq!(places(&syllables.shape("\u{1100}\u{1161}\u{11a8}")).last(), Some(&syllables.measure("\u{ac01}")));
}

#[test]
fn a_letter_with_a_dot_that_the_font_lacks_keeps_its_syllable() {
    // The letter qa of Devanagari is ka with a dot. The vowel i goes in front.
    let font = font_of(&[("Rules", fixture_font_with(&[(0x915, 2), (0x93c, 5), (0x93f, 6)], vec![(*b"GSUB", table(b"dev2", &[(b"locl", &[0])], vec![lookup(1, 0, vec![single(&[(7, 6)])])]))]))]);
    for (text, count) in [("\u{958}\u{93f}", 2), ("\u{915}\u{93c}\u{93f}", 3)] {
        let shape = font.shape(text);
        assert_eq!(ids(&shape), [6, 2, 5], "{text:?}");
        assert!(shape.glyphs.iter().all(|glyph| (glyph.first, glyph.count) == (0, count)) && shape.len() == count);
    }
}

#[test]
fn letters_of_old_korean_have_the_forms_of_their_syllable() {
    // All letters have the picture of an A, and a form for each place.
    let more = [(0x1112, 2), (0x119e, 2), (0x11ab, 2), (0x115f, 1), (0x1160, 1), (0xac00, 7), (0x302e, 5)];
    let rules = vec![(*b"GSUB", table(b"hang", &[(b"ljmo", &[0]), (b"tjmo", &[2]), (b"vjmo", &[1])],
        vec![lookup(1, 0, vec![single(&[(2, 3)])]), lookup(1, 0, vec![single(&[(2, 4)])]), lookup(1, 0, vec![single(&[(2, 6)])])]))];
    let font = font_of(&[("Rules", fixture_font_with(&more, rules))]);
    let shape = font.shape("\u{1112}\u{119e}\u{11ab}\u{ac00}");
    assert_eq!(shape.glyph_ids().collect::<Vec<_>>(), [3, 4, 6, 7]);
    // The caret stands beside the syllable and not inside of it.
    let places = places(&shape);
    assert!(places[1] == places[3] && places[0] < places[1] && places[3] < places[4], "{places:?}");
    // The usual features come after the forms, also between syllables.
    let rules = vec![(*b"GSUB", table(b"hang", &[(b"liga", &[1]), (b"ljmo", &[0]), (b"rlig", &[2])],
        vec![lookup(1, 0, vec![single(&[(2, 3)])]), lookup(4, 0, vec![ligatures(&[(7, &[(&[7], 6)])])]), lookup(1, 0, vec![single(&[(3, 4)])])]))];
    let font = font_of(&[("Rules", fixture_font_with(&more, rules))]);
    assert_eq!(font.shape("\u{1112}\u{119e}\u{ac00}\u{ac00}").glyph_ids().collect::<Vec<_>>(), [4, 2, 6]);
    // A font without rules keeps the letters as they are.
    let plain = font_of(&[("Plain", fixture_font_with(&more, Vec::new()))]);
    assert_eq!(plain.shape("\u{1112}\u{119e}\u{11ab}").glyph_ids().collect::<Vec<_>>(), [2, 2, 2]);
}

#[test]
fn soft_hyphens_are_invisible_until_a_line_ends() {
    // The rules of the font see the letters next to each other.
    let font = ruled();
    for (hidden, plain) in [("of\u{ad}io", "ofio"), ("o\u{ad}V", "oV"), ("A\u{ad}A", "AA")] {
        assert_eq!(font.shape(hidden).width(), font.shape(plain).width(), "{plain}");
        assert_eq!(font.measure(hidden), font.measure(plain), "{plain}");
    }
    // The own character of the hyphen comes first.
    for (map, id) in [(vec![(0x2010, 4), (0x2d, 3)], 4), (vec![(0x2d, 3)], 3)] {
        let font = font_of(&[("Hyphens", fixture_font_with(&map, Vec::new()))]);
        for rtl in [false, true] {
            let font = font.clone().with_right_to_left(rtl);
            let plain = font.shape("A\u{ad}");
            let (letter, hyphen) = (plain.width(), font.hyphen().width());
            assert!(letter > 0 && hyphen > 0);
            let shape = plain.with_hyphen(|own| { assert_eq!(own, rtl); font.hyphen() }, 5);
            assert_eq!((shape.len(), shape.width()), (2, letter + 5 + hyphen));
            assert_eq!(shape.glyphs.last().map(|glyph| (glyph.id, glyph.first)), Some((id, 1)));
            // It stands behind the letter, in the direction of the text.
            let sides: Vec<i32> = shape.glyphs.iter().map(|glyph| shape.left(glyph)).collect();
            assert_eq!([sides[0], sides[sides.len() - 1]], if rtl { [hyphen + 5, 0] } else { [0, letter + 5] });
            // There is only one, and none without a soft hyphen.
            assert_eq!(shape.with_hyphen(|_| font.hyphen(), 5).width(), letter + 5 + hyphen);
            assert_eq!(font.shape("A").with_hyphen(|_| font.hyphen(), 5).width(), letter);
        }
    }
}

#[test]
fn letters_keep_their_joined_forms_where_a_soft_hyphen_divides_them() {
    let map = [(0x628, 6), (0x2d, 4)];
    let forms = table(b"arab", &[(b"fina", &[2]), (b"init", &[0]), (b"medi", &[1])], vec![
        lookup(1, 0, vec![single(&[(6, 2)])]), lookup(1, 0, vec![single(&[(6, 3)])]), lookup(1, 0, vec![single(&[(6, 7)])]),
    ]);
    let mut book = Book::empty();
    book.add("Joining".into(), 400, false, Arc::new(crate::font::Font::parse(&fixture_font_with(&map, vec![(*b"GSUB", forms)])).unwrap())).unwrap();
    let none = std::collections::HashMap::new();
    for mode in ["normal", "pre-wrap"] {
        for text in ["\u{628}\u{628}&shy;\u{628}\u{628}", "\u{628}\u{628}&shy;<b>\u{628}\u{628}</b>"] {
            let ids = |width: &str| {
                let doc = crate::html::parse(&format!("<style>body{{margin:0;font:100px/120px Joining}}b{{font-weight:400}}div{{white-space:{mode};width:{width}}}</style><body><div dir=rtl>{text}</div></body>"));
                let layout = crate::layout::build_viewport_with_fonts(&doc, 1000, 800, 1.0, &std::collections::HashMap::new(), &none, None, &book);
                layout.runs.iter().filter_map(|run| run.shaped.as_ref()).flat_map(|shape| glyphs(shape)).map(|glyph| glyph.0).collect::<Vec<_>>()
            };
            assert_eq!(ids("900px"), [2, 3, 3, 7], "{mode} {text}");
            assert_eq!(ids("1px"), [2, 3, 4, 3, 7], "{mode} {text}");
        }
    }
}

/// The V is the vertical form of the o and the turned form of the A. The
/// diamond is the form of the V in fonts that turn all glyphs themselves.
fn vertical_font(more: Vec<([u8; 4], Vec<u8>)>) -> FontSpec {
    let map = [(0x65e5, 3), (0x300c, 4), (0x301c, 2), (0x66, 6), (0x69, 4), (0x628, 6), (0x301, 5)];
    let forms = table(b"DFLT", &[(b"calt", &[0]), (b"fina", &[1]), (b"isol", &[2]), (b"vert", &[3]), (b"vrt2", &[4]), (b"vrtr", &[5])], vec![
        lookup(1, 0, vec![single(&[(3, 2)])]), lookup(1, 0, vec![single(&[(6, 2)])]), lookup(1, 0, vec![single(&[(6, 7)])]),
        lookup(1, 0, vec![single(&[(4, 3)])]), lookup(1, 0, vec![single(&[(3, 7), (2, 7), (4, 7)])]), lookup(1, 0, vec![single(&[(2, 3)])]),
    ]);
    font_of(&[("Vertical", fixture_font_with(&map, [vec![(*b"GSUB", forms)], more].concat()))])
}

/// The glyphs of a text with their places and heights in hundredths.
fn standing(font: &FontSpec, text: &str, stance: Stance) -> Vec<(u16, i32, i32, i32)> {
    let text: Vec<char> = text.chars().collect();
    font.clone().with_stance(stance).runs(&text, [false; 2]).iter().flat_map(|run| run.word.as_ref().unwrap().glyphs.clone())
        .map(|glyph| (glyph.glyph, (glyph.x * 100.0).round() as i32, (glyph.y * 100.0).round() as i32, (glyph.down * 100.0).round() as i32)).collect()
}
fn forms(font: &FontSpec, text: &str, stance: Stance) -> Vec<u16> { standing(font, text, stance).iter().map(|glyph| glyph.0).collect() }

#[test]
fn a_glyph_takes_the_form_for_its_stance_and_never_two() {
    let font = vertical_font(Vec::new());
    // The V becomes an A by its neighbors only where letters stand side by side.
    for (stance, expected) in [(Stance::Level, vec![2, 4, 2]), (Stance::Upright, vec![2, 3, 3]), (Stance::Sideways, vec![3, 4, 3])] {
        assert_eq!(forms(&font, "Ao\u{65e5}", stance), expected, "{stance:?}");
    }
    // The page cannot ask for the form of another stance, or for glyphs that
    // the font has turned.
    for tag in [b"vert", b"vrtr", b"vrt2", b"calt"] {
        for value in [0, 1] {
            let settings = crate::css::FontSettings { features: vec![(*tag, value)], ..Default::default() };
            let own = font.clone().with_settings(Some(Arc::new(settings)));
            assert_eq!(forms(&own, "Ao\u{65e5}", Stance::Upright), [2, 3, 3], "{tag:?} {value}");
            if tag != b"calt" { assert_eq!(forms(&own, "Ao\u{65e5}", Stance::Sideways), [3, 4, 3], "{tag:?} {value}"); }
        }
    }
    // Which characters have a form for upright text.
    let word: Vec<char> = "Ao\u{65e5}\u{300c}\u{301c}".chars().collect();
    assert_eq!(font.standing(&word), [false, true, false, true, false]);
    assert_eq!(font_of(&[("Plain", fixture_font_with(&[(0x300c, 4)], Vec::new()))]).standing(&['\u{300c}']), [false]);
    // The same words side by side do not take the glyphs of the other ones.
    assert_eq!(forms(&font, "Ao\u{65e5}", Stance::Level), [2, 4, 2]);
}

#[test]
fn letters_below_each_other_are_not_joined_or_kerned() {
    let font = vertical_font(Vec::new());
    assert_eq!(forms(&font, "\u{628}\u{628}", Stance::Upright), [7, 7]);
    // Kerning of the letters A and V moves nothing in upright text.
    let kerned = font_of(&[("Kerned", fixture_font_with(&[], vec![(*b"GSUB", table(b"DFLT", &[(b"vert", &[0]), (b"vrtr", &[0])], vec![lookup(1, 0, vec![single(&[(4, 7)])])]))]))]);
    assert_eq!(standing(&kerned, "AV", Stance::Sideways)[1].1, 60);
    assert_eq!(standing(&kerned, "AV", Stance::Upright)[1].1, 68);
    let spaced = |tag: &Tag, more: &[(Tag, u32)]| {
        let rules = table(b"DFLT", &[(tag, &[0])], vec![lookup(1, 0, vec![shorter(&[3], -30)])]);
        let settings = crate::css::FontSettings { features: more.to_vec(), ..Default::default() };
        standing(&vertical_font(vec![(*b"GPOS", rules)]).with_settings(Some(Arc::new(settings))), "\u{65e5}", Stance::Upright)[0].3
    };
    // Vertical kerning is on until the page turns it off, and other heights
    // wait for the page.
    assert_eq!([spaced(b"vkrn", &[]), spaced(b"vkrn", &[(*b"vkrn", 0)])], [-3, 0]);
    assert_eq!([spaced(b"vpal", &[]), spaced(b"vpal", &[(*b"vpal", 1)])], [0, -3]);
    let both = table(b"DFLT", &[(b"vkrn", &[0]), (b"vpal", &[1])], vec![lookup(1, 0, vec![shorter(&[3], -30)]), lookup(1, 0, vec![shorter(&[3], -50)])]);
    assert_eq!(standing(&vertical_font(vec![(*b"GPOS", both)]), "\u{65e5}", Stance::Upright)[0].3, 0);
}

#[test]
fn a_joiner_does_not_hide_the_picture_after_it() {
    // The joiner and the letter after it are one glyph of their own.
    let rules = vec![(*b"GSUB", table(b"latn", &[(b"liga", &[0])], vec![lookup(4, 0, vec![ligatures(&[(5, &[(&[4], 7)])])])]))];
    let shape = font_of(&[("Joined", fixture_font_with(&[(0x69, 4), (0x200d, 5)], rules))]).shape("i\u{200d}i");
    assert_eq!(shape.glyphs.iter().map(|glyph| (glyph.id, glyph.character, glyph.first, glyph.count)).collect::<Vec<_>>(), [(4, 'i', 0, 1), (7, 'i', 1, 2)]);
    let inked = |from: usize, to: usize| { let mut canvas = canvas(); shape.draw_range(&mut canvas, 0, 0, 0, from, to); canvas.pixels.iter().filter(|pixel| **pixel != 0xffffff).count() };
    assert!(inked(0, 3) > inked(0, 1));
}

#[test]
fn glyphs_keep_their_own_colors() {
    // Glyph 2 is a green square of another glyph, and glyph 4 has the color of
    // the text.
    let words = |values: &[u16]| values.iter().flat_map(|value| value.to_be_bytes()).collect::<Vec<u8>>();
    let colors = vec![(*b"CPAL", [words(&[0, 1, 1, 1, 0, 14, 0]), vec![0, 255, 0, 255]].concat()), (*b"COLR", words(&[0, 2, 0, 14, 0, 26, 2, 2, 0, 1, 4, 1, 1, 2, 0, 4, 0xffff]))];
    let data = fixture_font_with(&MORE, colors);
    let paint = |bold: bool, text: &str, color: u32| {
        let mut book = Book::empty();
        book.add("Own".into(), 400, false, Arc::new(crate::font::Font::parse(&data).unwrap())).unwrap();
        let shape = FontSpec::new(&book, &["Own".into()], if bold { 700 } else { 400 }, bold, 100.0).unwrap().shape(text);
        let mut canvas = canvas();
        shape.draw(&mut canvas, 0, 0, color);
        canvas.pixels
    };
    let count = |pixels: &[u32], color: u32| pixels.iter().filter(|pixel| **pixel == color).count();
    let plain = paint(false, "\u{416}", 0xff0000);
    assert!(count(&plain, 0x00ff00) > 100 && count(&plain, 0xff0000) == 0);
    // Neither the text's color nor a weight or slant that the font lacks has
    // an effect.
    assert!(plain == paint(false, "\u{416}", 0x0000ff) && plain == paint(true, "\u{416}", 0xff0000));
    let [red, blue] = [0xff0000, 0x0000ff].map(|color| paint(false, "i", color));
    assert!(count(&red, 0xff0000) > 100 && count(&red, 0xff0000) == count(&blue, 0x0000ff));
}

#[test]
fn pictures_of_a_font_are_drawn_in_text() {
    let paint = |red: bool, weight: u16, color: u32| {
        let mut book = Book::empty();
        // The font asks for text without shades, so its picture counts.
        let more = crate::font::one_picture(red).into_iter().chain([crate::font::plain_sizes()]).collect();
        let font = crate::font::Font::parse(&fixture_font_with(&[], more)).unwrap();
        book.add("Own".into(), 400, false, Arc::new(font)).unwrap();
        let shape = FontSpec::new(&book, &["Own".into()], weight, false, 16.0).unwrap().shape("A");
        let mut canvas = canvas();
        shape.draw(&mut canvas, 0, 0, color);
        let marked: Vec<u32> = canvas.pixels.iter().copied().filter(|pixel| *pixel != 0xffffff).collect();
        marked
    };
    // Shades have the color of the text, and its bold form is one pixel wider.
    assert_eq!((paint(false, 400, 0x0000ff), paint(false, 700, 0x0000ff)), (vec![0x0000ff; 4], vec![0x0000ff; 7]));
    // Colors stay as they are.
    assert_eq!((paint(true, 400, 0x0000ff), paint(true, 700, 0x0000ff)), (vec![0xff0000; 6], vec![0xff0000; 6]));
}

#[test]
fn fitted_letters_keep_their_gaps() {
    let mut book = Book::empty();
    book.add("Bars".into(), 400, false, Arc::new(crate::font::Font::parse(&crate::font::fitted_bars()).unwrap())).unwrap();
    let font = FontSpec::new(&book, &["Bars".into()], 400, false, 16.0).unwrap();
    // The ink of the row where every letter is.
    let row = |shape: &Shape, start: usize, end: usize| {
        let mut canvas = canvas();
        shape.draw_range(&mut canvas, 4, 0, 0, start, end);
        let y = shape.ascent as usize - 4;
        canvas.pixels[y * 420..][..420].iter().map(|pixel| *pixel != 0xffffff).collect::<Vec<bool>>()
    };
    let runs = |row: &[bool]| {
        let ends: Vec<usize> = (1..row.len()).filter(|&at| row[at] != row[at - 1]).collect();
        ends.windows(2).map(|pair| pair[1] - pair[0]).collect::<Vec<_>>()
    };
    let shape = font.shape(&"A".repeat(30));
    let whole = row(&shape, 0, 30);
    // Letters of ten pixels need eleven for each, and there are 10.88. So three
    // pixels are missing in 29 steps, and no more letters touch than that.
    let found = runs(&whole);
    assert!(found.iter().skip(1).step_by(2).all(|gap| *gap == 1), "{found:?}");
    assert_eq!(whole.iter().filter(|ink| **ink).count(), 300);
    assert_eq!(found.iter().step_by(2).filter(|ink| **ink == 20).count(), 3);
    // A part is drawn where it is in the whole, and the caret has its old places.
    let part = row(&shape, 10, 20);
    assert!((0..420).all(|at| !part[at] || whole[at]));
    assert_eq!(part.iter().filter(|ink| **ink).count(), 100);
    assert_eq!(places(&shape)[..4], [0, 11, 22, 33]);
    // Space between letters moves them all, and the edges hold the ink.
    let spaced = font.shape(&"A".repeat(20)).with_letter_spacing(3);
    assert!(runs(&row(&spaced, 0, 20)).iter().skip(1).step_by(2).all(|gap| (3..=5).contains(gap)));
    let bounds = spaced.paint_bounds();
    let ink = row(&spaced, 0, 20);
    let [first, last] = [ink.iter().position(|ink| *ink), ink.iter().rposition(|ink| *ink)].map(|at| at.unwrap() as i32 - 4);
    assert!(bounds.left <= first && last < bounds.right);
}

#[test]
fn documents_of_a_font_are_drawn_in_text() {
    let font = Arc::new(crate::font::Font::parse(&fixture_font_with(&[], crate::font::one_document())).unwrap());
    let mut book = Book::empty();
    book.add("Own".into(), 400, false, font).unwrap();
    let paint = |weight: u16, color: u32| {
        let shape = FontSpec::new(&book, &["Own".into()], weight, false, 16.0).unwrap().shape("A");
        let mut canvas = canvas();
        shape.draw(&mut canvas, 0, 0, color);
        [color, 0xff0000].map(|color| canvas.pixels.iter().filter(|pixel| **pixel == color).count())
    };
    // One square has the color of each text, one after the other, and the
    // other one is red. A bold form is not made up.
    assert_eq!([paint(400, 0x0000ff), paint(400, 0x00ff00), paint(700, 0x0000ff)], [[16, 16]; 3]);
}
