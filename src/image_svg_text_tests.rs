//! SVG text through the image decoder with the original geometry font.
//! The font has 1000 units per em. V advances 680, A 680 and a space 300,
//! A followed by V kerns by -80, ascent is 900 and descent is 200.
use super::*;
use std::cell::RefCell;

const RED: u32 = 0xffff0000;
const BLACK: u32 = 0xff000000;

thread_local! {
    pub(super) static BOOK: RefCell<Option<crate::fonts::Book>> = const { RefCell::new(None) };
}

fn decode(body: &str) -> ImageResult<Bitmap> {
    let font = Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap());
    let mut book = crate::fonts::Book::empty();
    book.add("Fixture".into(), 400, false, font.clone()).unwrap();
    book.add("serif".into(), 400, false, font).unwrap();
    BOOK.with(|slot| *slot.borrow_mut() = Some(book));
    let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='400' height='200' font-size='100'>{body}</svg>");
    let result = super::decode(source.as_bytes(), &|| Ok(()));
    BOOK.with(|slot| *slot.borrow_mut() = None);
    result
}
fn image(body: &str) -> Bitmap {
    decode(body).unwrap_or_else(|error| panic!("{error}: {body}"))
}
fn pixel(image: &Bitmap, x: f64, y: f64) -> u32 {
    image.pixels[y as usize * image.width + x as usize]
}
/// Whether a V of this size starts at the given origin. The left arm covers
/// x 0.024 to 0.150 em just below its 0.7 em top, and its gap is empty.
fn is_v(image: &Bitmap, x: f64, y: f64, size: f64) -> bool {
    let at = |dx: f64, dy: f64| pixel(image, x + dx * size, y - dy * size) >> 24;
    at(0.05, 0.67) == 255 && at(0.12, 0.67) == 255 && at(0.34, 0.67) == 0 && at(-0.03, 0.67) == 0 && at(0.09, 0.72) == 0
}
fn has(image: &Bitmap, origins: &[(f64, f64)], size: f64) -> bool {
    origins.iter().all(|&(x, y)| is_v(image, x, y, size))
}

#[test]
fn svg_text_paints_outlines_with_advances_and_kerning() {
    let img = image("<text x='10' y='100'>VV</text>");
    assert!(has(&img, &[(10., 100.), (78., 100.)], 100.));
    assert_eq!(pixel(&img, 16., 32.), BLACK);
    // A advances 68 and kerning moves V back by 8.
    assert!(is_v(&image("<text x='10' y='100'>AV</text>"), 70., 100., 100.));
    let small = image("<text x='1em' y='50%' font-size='50' fill='red'>V</text>");
    assert!(is_v(&small, 50., 100., 50.));
    assert_eq!(pixel(&small, 54., 67.), RED);
    assert!(image("<text/><text x='5'></text><text>  </text>").pixels.iter().all(|&p| p == 0));
}

#[test]
fn svg_text_font_properties_select_size_and_family() {
    for style in [
        "font-size='50'", "style='font-size:.5em'", "style='font:50px Fixture'", "style='font:italic 700 50px/1.2 \"Missing One\", Fixture'",
        "style='font-size:200px;font:bold 50px / 2 serif'", "font-size='50' font-family='Missing, Fixture'", "font-size='50' font-weight='bogus' font-family=','",
    ] {
        let img = image(&format!("<text x='10' y='100' {style}>V</text>"));
        // The upright checks do not apply to a slanted face.
        if style.contains("italic") {
            assert_eq!(pixel(&img, 10. + 0.05 * 50. + 0.67 * 50. * 0.2 + 2., 67.) >> 24, 255, "{style}");
        } else {
            assert!(is_v(&img, 10., 100., 50.), "{style}");
        }
    }
    let sheet = image("<style>.label{font-size:50px;fill:red}</style><g class='label'><text x='10' y='100'>V</text></g>");
    assert!(is_v(&sheet, 10., 100., 50.));
    assert_eq!(pixel(&sheet, 14., 67.), RED);
}

#[test]
fn svg_text_anchor_applies_to_each_positioned_chunk() {
    for (anchor, x) in [("start", 200.), ("middle", 132.), ("end", 64.), ("bogus", 200.)] {
        let img = image(&format!("<text x='200' y='100' text-anchor='{anchor}'>VV</text>"));
        assert!(has(&img, &[(x, 100.), (x + 68., 100.)], 100.), "{anchor}");
    }
    let lines = image("<text text-anchor='middle'><tspan x='200' y='90'>VV</tspan><tspan x='200' y='190'>V</tspan></text>");
    assert!(has(&lines, &[(132., 90.), (200., 90.), (166., 190.)], 100.));
}

#[test]
fn svg_text_spans_and_position_lists_place_characters() {
    let img = image("<text x='10' y='90'>V<tspan x='200' dy='50' fill='red'>V</tspan>V</text>");
    assert!(has(&img, &[(10., 90.), (200., 140.), (268., 140.)], 100.));
    assert_eq!([pixel(&img, 16., 23.), pixel(&img, 206., 73.), pixel(&img, 274., 73.)], [BLACK, RED, BLACK]);
    let list = image("<text x='10 200' y='100, 150' dx='0 5 7'>VVV</text>");
    assert!(has(&list, &[(10., 100.), (205., 150.), (280., 150.)], 100.));
    for (attrs, x) in [("", 210.), ("text-anchor='middle'", 142.), ("text-anchor='end'", 74.)] {
        let label = image(&format!("<text x='200' y='100' dx='10' dy='.35em' {attrs}>VV</text>"));
        assert!(has(&label, &[(x, 135.), (x + 68., 135.)], 100.), "{attrs}");
    }
    // A child's list wins over the ancestor value at the same character.
    let nested = image("<text x='10 100 200' y='100'>V<tspan x='300'>V</tspan>V</text>");
    assert!(has(&nested, &[(10., 100.), (300., 100.), (200., 100.)], 100.));
}

#[test]
fn svg_text_rotation_repeats_the_last_angle() {
    let img = image("<text x='100 300' y='100' rotate='0 180'>VV</text>");
    assert!(is_v(&img, 100., 100., 100.));
    // A half turn about the origin places the arm below and to the left.
    assert_eq!(pixel(&img, 300. - 8., 100. + 67.) >> 24, 255);
    let both = image("<text x='100 300' y='100' rotate='180'>VV</text>");
    assert_eq!((pixel(&both, 92., 167.) >> 24, pixel(&both, 292., 167.) >> 24), (255, 255));
}

#[test]
fn svg_text_white_space_collapses_unless_preserved() {
    let img = image("<text x='10' y='100'>\n  V \t\n <tspan> V</tspan>  </text>");
    assert!(has(&img, &[(10., 100.), (108., 100.)], 100.));
    let end = image("<text x='300' y='100' text-anchor='end'>V  </text>");
    assert!(is_v(&end, 232., 100., 100.));
    let kept = image("<text x='10' y='100' xml:space='preserve'> V  V</text>");
    assert!(has(&kept, &[(40., 100.), (168., 100.)], 100.));
    assert!(is_v(&image("<text x='10' y='100'><!-- a --><![CDATA[V]]>&#86;</text>"), 78., 100., 100.));
}

#[test]
fn svg_text_length_adjusts_spacing_or_glyphs() {
    let spaced = image("<text x='10' y='100' textLength='236'>VV</text>");
    assert!(has(&spaced, &[(10., 100.), (178., 100.)], 100.));
    let after = image("<text x='10' y='100'><tspan textLength='186'>VV</tspan>V</text>");
    assert!(has(&after, &[(10., 100.), (128., 100.), (196., 100.)], 100.));
    let glyphs = image("<text x='10' y='100' textLength='272' lengthAdjust='spacingAndGlyphs'>VV</text>");
    // Twice the width doubles each origin and outline horizontally.
    assert_eq!([20., 34., 156., 170.].map(|x| pixel(&glyphs, x, 33.) >> 24), [255; 4]);
    assert_eq!(pixel(&glyphs, 78., 33.), 0);
    for ignored in ["-5", "bogus"] {
        assert!(is_v(&image(&format!("<text x='10' y='100' textLength='{ignored}'>VV</text>")), 78., 100., 100.));
    }
}

#[test]
fn svg_text_letter_and_word_spacing_move_following_characters() {
    assert!(is_v(&image("<text x='10' y='100' letter-spacing='20'>VV</text>"), 98., 100., 100.));
    assert!(is_v(&image("<text x='10' y='100' style='letter-spacing:.2em'>VV</text>"), 98., 100., 100.));
    assert!(is_v(&image("<text x='10' y='100' word-spacing='20'>V V</text>"), 128., 100., 100.));
}

#[test]
fn svg_text_baselines_shift_glyphs() {
    for (attrs, y) in [
        ("dominant-baseline='auto'", 100.), ("dominant-baseline='central'", 135.), ("dominant-baseline='middle'", 125.),
        ("dominant-baseline='hanging'", 172.), ("dominant-baseline='text-before-edge'", 190.), ("dominant-baseline='text-after-edge'", 80.),
        ("dominant-baseline='bogus'", 100.),
    ] {
        assert!(is_v(&image(&format!("<text x='10' y='100' {attrs}>V</text>")), 10., y, 100.), "{attrs}");
    }
    for (shift, y) in [("20", 130.), ("-20", 170.), ("10%", 140.), ("super", 117.), ("sub", 170.), ("baseline", 150.)] {
        let img = image(&format!("<text x='10' y='150'>V<tspan baseline-shift='{shift}'>V</tspan></text>"));
        assert!(has(&img, &[(10., 150.), (78., y)], 100.), "{shift}");
    }
    let aligned = image("<text x='10' y='100'>V<tspan alignment-baseline='central'>V</tspan></text>");
    assert!(has(&aligned, &[(10., 100.), (78., 135.)], 100.));
}

#[test]
fn svg_text_paint_uses_the_whole_text_box() {
    let ramp = "<linearGradient id='g'><stop offset='.5' stop-color='red'/><stop offset='.5' stop-color='blue'/></linearGradient>";
    let img = image(&format!("{ramp}<text x='10' y='100' fill='url(#g)'>V<tspan>V</tspan></text>"));
    assert_eq!([pixel(&img, 16., 33.), pixel(&img, 84., 33.)], [RED, 0xff0000ff]);
    let outline = image("<text x='10' y='100' fill='none' stroke='red' stroke-width='4'>V</text>");
    assert_eq!((pixel(&outline, 18., 30.), pixel(&outline, 18., 36.)), (RED, 0));
    let faded = image("<text x='10' y='100' opacity='.5'>V</text>");
    assert_eq!(pixel(&faded, 16., 33.), 0x80000000);
    let turned = image("<text transform='translate(100 100) scale(2)' font-size='50'>V</text>");
    assert!(is_v(&turned, 100., 100., 100.));
}

#[test]
fn svg_text_hidden_spans_keep_space_and_undisplayed_spans_do_not() {
    let hidden = image("<text x='10' y='100'><tspan visibility='hidden'>V</tspan>V</text>");
    assert!(is_v(&hidden, 78., 100., 100.));
    assert_eq!(pixel(&hidden, 16., 33.), 0);
    let gone = image("<text x='10' y='100'><tspan display='none'>V</tspan>V<title>V</title></text>");
    assert!(is_v(&gone, 10., 100., 100.));
    assert_eq!(pixel(&gone, 84., 33.), 0);
}

#[test]
fn svg_text_clips_and_masks_content() {
    let clip = image("<clipPath id='c'><text x='10' y='100'>V</text></clipPath><rect width='400' height='200' fill='red' clip-path='url(#c)'/>");
    assert_eq!((pixel(&clip, 16., 33.), pixel(&clip, 44., 33.)), (RED, 0));
    let reused = image("<defs><text id='t' x='10' y='100'>V</text></defs><clipPath id='c'><use href='#t' x='100'/></clipPath><rect width='400' height='200' fill='red' clip-path='url(#c)'/><use href='#t' x='200'/>");
    assert_eq!((pixel(&reused, 116., 33.), pixel(&reused, 16., 33.), pixel(&reused, 216., 33.)), (RED, 0, BLACK));
    // The object box of text is its advance by its ascent and descent.
    let half = image("<clipPath id='c' clipPathUnits='objectBoundingBox'><rect width='.5' height='1'/></clipPath><text x='10' y='100' clip-path='url(#c)'>VV</text>");
    assert!(is_v(&half, 10., 100., 100.));
    assert_eq!(pixel(&half, 84., 33.), 0);
}

#[test]
fn svg_text_decorations_follow_the_text() {
    let img = image("<text x='10' y='100' text-decoration='underline'>V V</text>");
    for x in [12., 90., 120., 170.] {
        assert_eq!(pixel(&img, x, 112.), BLACK, "{x}");
    }
    assert_eq!(pixel(&img, 185., 112.), 0);
    let line = image("<text x='10' y='100' style='text-decoration:line-through'>V V</text>");
    assert_eq!(pixel(&line, 90., 70.), BLACK);
}

#[test]
fn svg_text_direction_selects_the_anchored_edge() {
    // V advances 68 units, so the start of right-to-left text is its right edge.
    for (attrs, x) in [("", 10.), ("text-anchor='middle'", 44.), ("text-anchor='end'", 78.)] {
        assert!(is_v(&image(&format!("<text x='78' y='100' direction='rtl' {attrs}>V</text>")), x, 100., 100.), "{attrs}");
    }
}

#[test]
fn svg_text_missing_glyphs_do_not_refuse_the_image() {
    let img = image("<rect x='300' width='100' height='50' fill='red'/><text x='10' y='100'>\u{4e2d}V</text>");
    assert_eq!(pixel(&img, 350., 25.), RED);
    // The missing-glyph box advances 700 units.
    assert!(is_v(&img, 80., 100., 100.));
}

#[test]
fn svg_text_unsupported_layout_stays_explicit() {
    for (body, message) in [
        ("<text><textPath href='#p'>V</textPath></text>", "textPath"),
        ("<text writing-mode='vertical-rl'>V</text>", "writing mode"),
        ("<text>\u{5d0}</text>", "right-to-left"),
    ] {
        let error = decode(body).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
    // Text properties outside rendered text do not matter.
    image("<g direction='rtl' writing-mode='vertical-rl'><rect width='4' height='4'/></g>");
}
