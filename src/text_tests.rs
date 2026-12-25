use super::*;

#[path = "text_latin_tracking_tests.rs"]
mod latin_tracking_tests;
#[path = "text_shaping_tests.rs"]
mod shaping_tests;

pub(crate) fn fixture() -> FontSpec {
    let mut book = Book::empty();
    let font = Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap());
    book.add("Geometry".into(), 400, false, font).unwrap();
    FontSpec::new(&book, &["Geometry".into()], 400, false, 40.0).unwrap()
}

#[test]
fn bold_and_slanted_text_is_made_unless_the_style_forbids_it() {
    use crate::fonts::{Slant, SlantSynthesis, Synthesis};
    let mut book = Book::empty();
    let font = Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap());
    book.add("Geometry".into(), 400, false, font).unwrap();
    let draw = |wanted: Wanted| {
        let shape = FontSpec::matching(&book, &["Geometry".into()], wanted, 40.0).unwrap().shape("AV");
        let mut canvas = Canvas::new(160, 60);
        canvas.fill_rect(0, 0, 160, 60, 0xffffff);
        shape.draw(&mut canvas, 40, 5, 0);
        (canvas.pixels, shape.paint_bounds())
    };
    let made = |weight, slant, bold, style| draw(Wanted { slant, synthesis: Synthesis { weight: bold, style }, ..Wanted::new(weight, false) });
    let (auto, none, oblique) = (SlantSynthesis::Auto, SlantSynthesis::None, SlantSynthesis::ObliqueOnly);
    let plain = made(400, Slant::UPRIGHT, true, auto);
    let bold = made(700, Slant::UPRIGHT, true, auto);
    let italic = made(400, Slant::Italic, true, auto);
    assert!(bold.0 != plain.0 && italic.0 != plain.0 && bold.0 != italic.0);
    assert_eq!(made(700, Slant::UPRIGHT, false, auto).0, plain.0);
    assert_eq!(made(700, Slant::Italic, false, auto).0, italic.0);
    assert_eq!(made(700, Slant::Italic, true, none).0, bold.0);
    assert_eq!(made(400, Slant::Italic, true, oblique).0, plain.0);
    assert_eq!(made(400, Slant::Oblique(300), true, none).0, plain.0);
    // The same slant with an angle, a steeper one, and one to the left.
    assert_eq!(made(400, Slant::Oblique(113), true, oblique).0, italic.0);
    let right = |slant| made(400, slant, true, auto).1.right;
    assert!(right(Slant::Oblique(300)) > right(Slant::Italic) && right(Slant::Italic) > right(Slant::UPRIGHT));
    assert!(made(400, Slant::Oblique(-300), true, auto).1.left < plain.1.left);
}

#[test]
fn fitting_count_removes_kerning_across_the_requested_substring_boundary() {
    let mut book = Book::empty();
    book.add("Geometry".into(), 400, false,
        Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
    let font = FontSpec::new(&book, &["Geometry".into()], 400, false, 100.0).unwrap();
    let shape = font.shape("oAV");
    // The following V reduces A's caret advance; it cannot make standalone oA fit.
    assert!(shape.x(2) <= 124);
    assert!(font.measure("oA") > 124);
    assert_eq!(shape.fitting_count(0, 124), 1);
    assert_eq!(shape.fitting_count(1, 127), 1);
    assert_eq!(shape.fitting_count(1, 128), 2);
}

#[test]
fn proportional_advances_kerning_and_caret_boundaries_agree() {
    let font = fixture();
    let shape = font.shape("AV oé");
    assert_eq!(shape.width(), font.measure("AV oé"));
    assert!(font.measure("AV") < font.measure("A") + font.measure("V"));
    assert_ne!(font.measure("A"), font.measure(" "));
    for i in 0..=shape.len() {
        assert_eq!(shape.hit(shape.x(i)), i);
    }
    assert_eq!(shape.fitting_count(0, shape.x(2)), 2);
    assert_eq!(shape.fitting_count(2, shape.x(4) - shape.x(2)), 2);
    assert!(font.measure(&font.fit("AV oé AV oé", 90)) <= 90);
}

#[test]
fn glyph_painting_keeps_coverage_and_respects_the_existing_clip() {
    let font = fixture();
    let shape = font.shape("AV oé");
    let mut canvas = Canvas::new(180, 90);
    canvas.fill_rect(0, 0, 180, 90, 0xffffff);
    let clip = crate::paint::ClipRect::new(20, 10, 55, 40);
    canvas.set_clip(Some(clip));
    shape.draw(&mut canvas, 10, 3, 0);
    assert!(canvas
        .pixels
        .iter()
        .any(|&pixel| pixel != 0 && pixel != 0xffffff));
    assert!(canvas.pixels.contains(&0));
    for (i, &pixel) in canvas.pixels.iter().enumerate() {
        if !clip.contains((i % 180) as i32, (i / 180) as i32) {
            assert_eq!(pixel, 0xffffff);
        }
    }
    assert_eq!(canvas.clip(), clip);
}

#[test]
fn ellipsis_fitting_includes_the_new_boundary_kerning_pair() {
    let mut book = Book::empty();
    book.add(
        "Boundary".into(),
        400,
        false,
        Arc::new(
            crate::font::Font::parse(&crate::font::tests::positive_boundary_fixture()).unwrap(),
        ),
    )
    .unwrap();
    let font = FontSpec::new(&book, &["Boundary".into()], 400, false, 40.0).unwrap();
    assert!(font.measure("A") + font.measure("...") <= 64);
    assert!(font.measure("A...") > 64);
    assert_eq!(font.fit("AAAA", 64), "...");
}

#[test]
fn unseen_characters_have_no_width_or_picture() {
    let font = fixture();
    let draw = |shape: &Shape| {
        let mut canvas = Canvas::new(180, 90);
        canvas.fill_rect(0, 0, 180, 90, 0xffffff);
        shape.draw(&mut canvas, 10, 3, 0);
        canvas.pixels.clone()
    };
    let plain = font.shape("AVo");
    for unseen in ['\u{200b}', '\u{200c}', '\u{200d}', '\u{200e}', '\u{2060}', '\u{2069}', '\u{fe0f}', '\u{feff}', '\u{61c}', '\u{e0100}', '\u{e007f}'] {
        for at in 0..=3 {
            let mut text: Vec<char> = "AVo".chars().collect();
            text.insert(at, unseen);
            let text: String = text.into_iter().collect();
            let shape = font.shape(&text);
            assert_eq!((shape.len(), shape.width(), font.measure(&text)), (4, plain.width(), plain.width()), "{text:?}");
            assert!(draw(&shape) == draw(&plain), "{text:?}");
            // The caret has the same place on both of its sides.
            assert_eq!(shape.x(at), shape.x(at + 1), "{text:?}");
            assert_eq!(shape.paint_bounds().right, plain.paint_bounds().right);
        }
    }
    // Other characters that the font does not have keep their box.
    assert!(font.shape("A\u{4e00}V").width() > font.shape("AV").width());
    let spaced = |text: &str| (font.shape(text).with_word_spacing(7).width(), font.measure_word_spaced(text, 7));
    assert_eq!(spaced("A \u{200d}V"), spaced("A V"));
    // They count as characters where a line is cut.
    assert_eq!(font.shape("A\u{200d}V").fitting_count(0, font.measure("A")), 2);
    assert_eq!(font.fit("AAAA\u{200d}AAAA", 90).chars().filter(|&c| c == 'A').count(), font.fit("AAAAAAAA", 90).chars().filter(|&c| c == 'A').count());
}

#[test]
fn variation_selectors_choose_the_glyph_of_the_font() {
    let mut book = Book::empty();
    let font = Arc::new(crate::font::Font::parse(&crate::font::tests::sequence_fixture(false)).unwrap());
    book.add("Sequences".into(), 400, false, font).unwrap();
    let font = FontSpec::new(&book, &["Sequences".into()], 400, false, 40.0).unwrap();
    let draw = |text: &str| {
        let mut canvas = Canvas::new(180, 90);
        canvas.fill_rect(0, 0, 180, 90, 0xffffff);
        font.shape(text).draw(&mut canvas, 10, 3, 0);
        canvas.pixels.clone()
    };
    // A and V have the same width, and only the pair AV has kerning.
    assert!(draw("A\u{fe00}o") == draw("Vo") && draw("Vo") != draw("Ao"));
    assert!(draw("o A\u{fe0f}") == draw("o V"));
    assert!(draw("A\u{fe00}V") == draw("VV"));
    assert!(draw("A\u{fe01}V") == draw("AV"));
    // Only the first of two selectors is for the letter.
    assert!(draw("A\u{fe01}\u{fe00}o") == draw("Ao"));
    for text in ["A\u{fe01}\u{fe00}o", "A\u{fe00}o", "A\u{fe00}V", "A\u{fe01}V", "oA\u{fe0f}A", "V\u{fe00}", "\u{fe00}A"] {
        assert_eq!(font.shape(text).width(), font.measure(text), "{text:?}");
    }
}

#[test]
fn a_glyph_that_a_selector_makes_wider_moves_the_text_after_it() {
    let mut all = crate::font::tests::sequence_fixture(false);
    // The advance of glyph 3, which is the one for A with the selector.
    let record = (0..11).map(|index| 12 + 16 * index).find(|at| all[*at..].starts_with(b"hmtx")).unwrap();
    let place = u32::from_be_bytes(all[record + 8..record + 12].try_into().unwrap()) as usize;
    all[place + 12..place + 14].copy_from_slice(&1000u16.to_be_bytes());
    let mut book = Book::empty();
    book.add("Wide".into(), 400, false, Arc::new(crate::font::Font::parse(&all).unwrap())).unwrap();
    let font = FontSpec::new(&book, &["Wide".into()], 400, false, 40.0).unwrap();
    let shape = font.shape("A\u{fe00}o");
    assert_eq!((0..=3).map(|at| shape.x(at)).collect::<Vec<_>>(), [0, 40, 40, 64]);
    assert_eq!(font.measure("A\u{fe00}o"), 64);
    assert_eq!(font.measure("Ao"), 51);
    for (text, width) in [("A\u{fe01}\u{fe00}o", 51), ("A\u{fe00}\u{fe0f}o", 64)] {
        assert_eq!((font.measure(text), font.shape(text).width()), (width, width), "{text:?}");
    }
}
