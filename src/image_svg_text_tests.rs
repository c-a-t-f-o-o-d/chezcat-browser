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

fn decode(body: &str) -> ImageResult<Bitmap> { decode_mapping(&[], body) }

/// Run with this font as the only one that SVG text can use.
pub(crate) fn with_font<T>(more: &[(u32, u32)], run: impl FnOnce() -> T) -> T {
    with_font_file(&crate::font::tests::fixture_font_mapping(more), run)
}

pub(super) fn with_font_file<T>(file: &[u8], run: impl FnOnce() -> T) -> T {
    let font = Arc::new(crate::font::Font::parse(file).unwrap());
    let mut book = crate::fonts::Book::empty();
    book.add("Fixture".into(), 400, false, font.clone()).unwrap();
    book.add_installed(crate::css::font_families::Generic::Serif, font);
    BOOK.with(|slot| *slot.borrow_mut() = Some(book));
    let result = run();
    BOOK.with(|slot| *slot.borrow_mut() = None);
    result
}

/// With glyphs of the font for further characters.
fn decode_mapping(more: &[(u32, u32)], body: &str) -> ImageResult<Bitmap> {
    let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='400' height='200' font-size='100'>{body}</svg>");
    with_font(more, || super::decode(source.as_bytes(), &|| Ok(())))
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
fn svg_text_uses_the_glyphs_of_variation_sequences() {
    // A with the first selector looks like V, and the other one is not known.
    with_font_file(&crate::font::tests::sequence_fixture(false), || {
        let source = "<svg xmlns='http://www.w3.org/2000/svg' width='400' height='200' font-size='100'><text x='10' y='100'>A\u{fe00}A\u{fe01}V</text></svg>";
        let img = super::decode(source.as_bytes(), &|| Ok(())).unwrap();
        assert!(is_v(&img, 10., 100., 100.) && !is_v(&img, 78., 100., 100.));
        assert!(is_v(&img, 146., 100., 100.));
    });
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
fn svg_text_directions_without_text_do_not_matter() {
    // Text properties outside rendered text do not matter.
    image("<g direction='rtl' writing-mode='vertical-rl'><rect width='4' height='4'/></g>");
}

/// Whether paint covers the glyph point at (dx, dy) em of a V whose origin
/// lies at a point with the given direction.
fn turned(image: &Bitmap, origin: (f64, f64), degrees: f64, size: f64) -> bool {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let at = |dx: f64, dy: f64| {
        let (x, y) = (dx * size, -dy * size);
        pixel(image, origin.0 + x * cos - y * sin, origin.1 + x * sin + y * cos) >> 24
    };
    at(0.06, 0.65) == 255 && at(0.34, 0.6) == 0 && at(-0.06, 0.6) == 0 && at(0.09, 0.76) == 0
}
const LINE: &str = "<path id='p' d='M100 60H300' fill='none'/>";

#[test]
fn svg_text_paths_place_glyphs_along_the_curve() {
    let small = "font-size='50'";
    let along = |path: &str, attrs: &str| image(&format!("{path}<text {small}><textPath href='#p' {attrs}>V</textPath></text>"));
    assert!(turned(&along(LINE, ""), (100., 60.), 0., 50.));
    // Offsets are lengths, percentages of the path, or shares of pathLength.
    assert!(turned(&along(LINE, "startOffset='30'"), (130., 60.), 0., 50.));
    assert!(turned(&along(LINE, "startOffset='50%'"), (200., 60.), 0., 50.));
    assert!(turned(&along(&LINE.replace("id=", "pathLength='10' id="), "startOffset='5'"), (200., 60.), 0., 50.));
    // V advances 34 units, and anchors work around the offset.
    assert!(turned(&along(LINE, "startOffset='50%' text-anchor='middle'"), (183., 60.), 0., 50.));
    assert!(turned(&along(LINE, "startOffset='100%' text-anchor='end'"), (266., 60.), 0., 50.));
    // The path turns the glyphs. Its own transform applies too.
    let down = "<path id='p' d='M200 20V180'/>".replace("<path", "<path fill='none'");
    assert!(turned(&along(&down, "startOffset='20'"), (200., 40.), 90., 50.));
    assert!(turned(&along("<path id='p' transform='translate(100 60)' fill='none' d='M0 0H200'/>", ""), (100., 60.), 0., 50.));
    // The right side runs backwards under the path.
    assert!(turned(&along(LINE, "side='right'"), (300., 60.), 180., 50.));
    let own = image(&format!("<text {small}><textPath path='M50 80H200' href='#missing'>V</textPath></text>"));
    assert!(turned(&own, (50., 80.), 0., 50.));
}

#[test]
fn svg_text_paths_hide_glyphs_past_the_ends() {
    let count = |img: &Bitmap| img.pixels.iter().filter(|&&p| p >> 24 > 0).count();
    let short = image("<path id='p' d='M100 60H150' fill='none'/><text font-size='50'><textPath href='#p'>VVVV</textPath></text>");
    let one = image("<text x='100' y='60' font-size='50'>V</text>");
    // Only the first glyph has its middle on the path.
    assert_eq!(count(&short), count(&one));
    let before = image(&format!("{LINE}<text font-size='50'><textPath href='#p' startOffset='-40'>VV</textPath></text>"));
    assert!(turned(&before, (94., 60.), 0., 50.));
    assert_eq!(count(&before), count(&one));
    for body in ["<text><textPath href='#none'>V</textPath></text>", "<text><textPath>V</textPath></text>",
        "<path id='p' d='M9 9'/><text><textPath href='#p'>V</textPath></text>", "<g id='p'/><text><textPath href='#p'>V</textPath></text>",
        "<text><textPath href='https://unrequested.invalid/a.svg#p'>V</textPath></text>"] {
        assert_eq!(count(&image(body)), 0, "{body}");
    }
}

#[test]
fn svg_text_paths_wrap_closed_shapes() {
    // A square of 400 units that starts at its top left corner.
    let square = "<rect id='p' x='100' y='50' width='100' height='100' fill='none'/>";
    let along = |attrs: &str| image(&format!("{square}<text font-size='20'><textPath href='#p' {attrs}>V</textPath></text>"));
    assert!(turned(&along("startOffset='25%'"), (200., 50.), 90., 20.));
    assert!(turned(&along("startOffset='110'"), (200., 60.), 90., 20.));
    // The middle of the text sits on the start corner of the closed path.
    let centered = along("startOffset='410' text-anchor='middle' font-size='50'");
    assert!(turned(&centered, (93., 50.), 0., 50.));
}

#[test]
fn svg_text_paths_keep_the_surrounding_text_flow() {
    let img = image(&format!("{LINE}<text x='10' y='180' font-size='50'>V<textPath href='#p'>V<tspan dy='20' fill='red'>V</tspan></textPath></text>"));
    assert!(turned(&img, (10., 180.), 0., 50.));
    assert!(turned(&img, (100., 60.), 0., 50.));
    // An offset moves the rest of the text away from the path.
    assert!(turned(&img, (134., 80.), 0., 50.));
    assert_eq!(pixel(&img, 134. + 3., 80. - 32.), RED);
    let after = image(&format!("{LINE}<text font-size='50'><textPath href='#p'>V</textPath>V</text>"));
    // Following text continues at the end of the path.
    assert!(turned(&after, (300., 60.), 0., 50.));
}

/// Hebrew letters as V, A and o with a mark, Arabic letters whose forms are
/// V, a symbol and o, brackets as A and V, and an ideograph as V.
pub(crate) const LETTERS: &[(u32, u32)] = &[(0x28, 2), (0x29, 3), (0x5b8, 5), (0x5d0, 3), (0x5d1, 2), (0x5d2, 4), (0x627, 4), (0x628, 2), (0x644, 2), (0x4e2d, 3),
    (0xfe90, 4), (0xfe91, 3), (0xfe92, 7), (0xfefb, 3)];

#[track_caller]
fn letters(body: &str, origins: &[(f64, f64)]) -> Bitmap {
    let image = decode_mapping(LETTERS, body).unwrap_or_else(|error| panic!("{error}: {body}"));
    assert!(has(&image, origins, 100.), "{body}");
    image
}

#[test]
fn svg_text_runs_from_right_to_left() {
    letters("<text x='50' y='100'>\u{5d0}\u{5d0}</text>", &[(50., 100.), (118., 100.)]);
    // The first letter is on the right. A and V kern by their places.
    letters("<text x='50' y='100'>\u{5d0}\u{5d1}</text>", &[(110., 100.)]);
    // Words in both directions, with o advancing 60.
    letters("<text x='50' y='100'>V\u{5d0}\u{5d2}V</text>", &[(50., 100.), (178., 100.), (246., 100.)]);
    letters("<text x='350' y='100' direction='rtl'>V\u{5d2}\u{5d0}</text>", &[(282., 100.), (154., 100.)]);
    // The bracket mirrors into the A of the other one.
    letters("<text x='50' y='100'>\u{5d1}(\u{5d1}</text>", &[(110., 100.)]);
    letters("<text x='50' y='100'>\u{5d1}\u{5d2}</text><text x='200' y='100'>V\u{200f}\u{ad}\u{200b}V</text>", &[(200., 100.), (268., 100.)]);
}

#[test]
fn svg_text_anchors_and_places_right_to_left_text() {
    for (anchor, x) in [("start", 64.), ("middle", 132.), ("end", 200.)] {
        letters(&format!("<text x='200' y='100' direction='rtl' text-anchor='{anchor}'>\u{5d0}\u{5d0}</text>"), &[(x, 100.), (x + 68., 100.)]);
    }
    // Every absolute position has the right edge of its letter.
    letters("<text x='300 150' y='90 190' direction='rtl'>\u{5d0}\u{5d0}</text>", &[(232., 90.), (82., 190.)]);
    // A list belongs to the letters in reading order.
    letters("<text x='50' y='100' dy='0 50'>\u{5d0}\u{5d0}</text>", &[(118., 100.), (50., 150.)]);
    letters("<text x='50' y='100' textLength='236'>\u{5d0}\u{5d0}</text>", &[(50., 100.), (218., 100.)]);
    letters("<text x='50' y='100'><tspan textLength='236'>\u{5d0}\u{5d0}</tspan>V</text>", &[(50., 100.), (218., 100.), (286., 100.)]);
    let line = letters("<text x='50' y='100' text-decoration='underline'>\u{5d0} \u{5d0}</text>", &[(50., 100.), (148., 100.)]);
    assert!((50..216).all(|x| pixel(&line, f64::from(x) + 0.5, 113.) == BLACK));
    assert_eq!((pixel(&line, 47., 113.), pixel(&line, 219., 113.)), (0, 0));
}

#[test]
fn svg_text_mirrors_the_signs_of_old_scripts() {
    use crate::font::layout::tests::{lookup, single, table};
    let slanted = [(0x10300, 6), (0x14400, 6), (0x10a60, 6), (0x102a0, 6)];
    let draw = |rules: Vec<([u8; 4], Vec<u8>)>, letter: &str, direction: &str| with_font_file(&crate::font::tests::fixture_font_with(&slanted, rules), || {
        let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='200' height='120' font-size='100'><text y='100' x='{}' direction='{direction}' unicode-bidi='bidi-override'>{letter}</text></svg>", if direction == "rtl" { 160 } else { 40 });
        super::decode(source.as_bytes(), &|| Ok(())).unwrap()
    });
    // Edges are as smooth on either side, but for the way they are rounded.
    let mirrors = |one: &Bitmap, other: &Bitmap| one.pixels.chunks(one.width).flat_map(|row| row.iter().rev()).zip(&other.pixels).map(|(one, other)| (one >> 24).abs_diff(other >> 24)).max().unwrap();
    // The text starts as far from the one side as from the other.
    for (letter, turns) in [("\u{10300}", true), ("\u{14400}", true), ("\u{10a60}", true), ("\u{102a0}", false)] {
        let [right, left] = ["ltr", "rtl"].map(|direction| draw(Vec::new(), letter, direction));
        assert_eq!(mirrors(&right, &right), 255);
        let most = mirrors(&right, &left);
        assert!(if turns { most <= 4 } else { most == 255 }, "{letter:?} {most}");
    }
    // The form of the font is not mirrored again.
    let forms = |tag, feature| vec![(*b"GSUB", table(tag, &[(feature, &[0])], vec![lookup(1, 0, vec![single(&[(6, 3)])])]))];
    let form = draw(forms(b"ital", b"rtlm"), "\u{10300}", "rtl");
    assert!(is_v(&form, 160. - 68., 100., 100.));
}

#[test]
fn svg_text_elements_change_the_order() {
    letters("<text x='50' y='100' unicode-bidi='bidi-override' direction='rtl' text-anchor='end'>VA</text>", &[(110., 100.)]);
    letters("<text x='50' y='100'>\u{5d2}<tspan style='unicode-bidi:bidi-override;direction:ltr'>\u{5d0}\u{5d1}</tspan></text>", &[(50., 100.)]);
    // An isolate leaves the letters around it in their order.
    letters("<text x='50' y='100'>V<tspan unicode-bidi='isolate' direction='rtl'>\u{5d2}o</tspan>V</text>", &[(50., 100.), (238., 100.)]);
    letters("<text x='50' y='100' unicode-bidi='plaintext'>\u{5d2}V</text>", &[(50., 100.)]);
}

#[test]
fn svg_text_joins_letters_and_places_their_marks() {
    letters("<text x='50' y='100'>\u{628}\u{628}\u{628}</text>", &[(180., 100.)]);
    letters("<text x='50' y='100'>\u{628}<tspan fill='red'>\u{628}</tspan></text>", &[(110., 100.)]);
    letters("<text x='50' y='100'>\u{644}\u{627}V</text>", &[(50., 100.), (118., 100.)]);
    // Without the common picture both letters remain.
    let apart: Vec<(u32, u32)> = LETTERS.iter().copied().filter(|pair| pair.0 != 0xfefb).chain([(0xfedf, 3), (0xfe8e, 4)]).collect();
    assert!(is_v(&decode_mapping(&apart, "<text x='50' y='100'>\u{644}\u{627}</text>").unwrap(), 110., 100., 100.));
    // The mark has its middle over the middle of its letter, and no width.
    let marked = letters("<text x='50' y='100'>\u{5d0}\u{5b8}\u{5d0}\u{5b8}</text>", &[(50., 100.), (118., 100.)]);
    for x in [84., 152.] {
        assert_eq!((pixel(&marked, x, 18.) >> 24, pixel(&marked, x - 9., 18.), pixel(&marked, x + 8., 18.)), (255, 0, 0), "{x}");
    }
    // Absolute positions of a mark do not take it from its letter.
    letters("<text x='50 300 200' y='100' direction='rtl' text-anchor='end'>\u{5d0}\u{5b8}\u{5d0}</text>", &[(50., 100.), (200., 100.)]);
}

#[test]
fn svg_text_is_slanted_by_its_angle_and_made_bold_only_when_allowed() {
    let draw = |style: &str| image(&format!("<text x='100' y='100' style='{style}'>V</text>")).pixels;
    let (plain, italic, bold) = (draw(""), draw("font-style:italic"), draw("font-weight:700"));
    assert!(plain != italic && plain != bold);
    for (style, expected) in [
        ("font-style:oblique 0deg", &plain), ("font-style:oblique 95deg", &plain), ("font-style:italic;font-synthesis:none", &plain), ("font-style:italic;font-synthesis-style:oblique-only", &plain),
        ("font-weight:700;font-synthesis:style", &plain), ("font-weight:700;font-synthesis-weight:none", &plain), ("font-weight:700;font-synthesis:weight", &bold),
        ("font-style:italic;font-synthesis:style", &italic), ("font:italic condensed 100px sans-serif", &italic), ("font-style:italic;font-stretch:condensed", &italic),
        ("font-synthesis:none;font:700 100px sans-serif", &plain), ("font-synthesis:none;font-synthesis:maybe;font-weight:700", &plain),
    ] {
        assert!(draw(style) == *expected, "{style}");
    }
    // A steeper angle moves the top of the letter further, also in the shorthand.
    let steep = draw("font-style:oblique 30deg");
    assert!(steep != italic && steep != plain && steep == draw("font:oblique 30deg 100px sans-serif"));
    assert!(draw("font-style:oblique -30deg") != steep);
    // The values inherit, and the attribute has them too.
    let group = |attributes: &str| image(&format!("<g {attributes}><text x='100' y='100'>V</text></g>")).pixels;
    assert!(group("font-style='oblique 30deg'") == steep && group("font-weight='700' font-synthesis='none'") == plain);
}

#[test]
fn svg_text_runs_downward() {
    // Upright glyphs stand in the middle of the line, one em apart.
    let up = 10. + 100. * 0.9 / 1.1;
    let two = [(166., up), (166., up + 100.)];
    letters("<text x='200' y='10' writing-mode='vertical-rl'>\u{4e2d}\u{4e2d}</text>", &two);
    letters("<text x='200' y='10' style='writing-mode:tb;text-orientation:upright'>VV</text>", &two);
    letters("<text x='200' y='10' writing-mode='vertical-lr' glyph-orientation-vertical='0'>V\u{5d0}</text>", &two);
    // Angles count by value.
    for zero in ["0.0", "0DEG", "0turn", "calc(1deg - 1deg)"] {
        letters(&format!("<text x='200' y='10' writing-mode='vertical-rl' glyph-orientation-vertical='{zero}'>VV</text>"), &two);
    }
    letters("<text x='200' y='110' writing-mode='vertical-rl' text-anchor='middle'>\u{4e2d}\u{4e2d}</text>", &two);
    letters("<text x='100 250' y='10 60' writing-mode='vertical-rl'>\u{4e2d}\u{4e2d}</text>", &[(66., up), (216., up + 50.)]);
    letters("<text x='200' y='10' dx='0 40' writing-mode='vertical-rl'>\u{4e2d}\u{4e2d}</text>", &[(166., up), (206., up + 100.)]);
    // Other letters turn. Their middle is on the line.
    let same = |one: &str, two: &str| {
        let text = |angle: &str| image(&format!("<svg xmlns='http://www.w3.org/2000/svg' width='60' height='90'><text x='30' y='5' font-size='20' style='writing-mode:vertical-rl;glyph-orientation-vertical:0;glyph-orientation-vertical:{angle}'>VL</text></svg>"));
        text(one).pixels == text(two).pixels
    };
    for right in ["90", "90.0deg", "9e1", "100grad", ".25turn", "calc(45deg * 2)"] { assert!(same(right, "90deg"), "{right}"); }
    for other in ["45deg", "180", "1.57rad", "90px"] { assert!(same(other, "0"), "{other}"); }
    assert!(!same("90", "0"));
    let turn = |body: &str, places: &[(f64, f64)], degrees: f64| {
        let image = decode_mapping(LETTERS, body).unwrap();
        assert!(places.iter().all(|&place| turned(&image, place, degrees, 100.)), "{body}");
        image
    };
    turn("<text x='200' y='10' writing-mode='vertical-rl'>VV</text>", &[(165., 10.), (165., 78.)], 90.);
    turn("<text x='200' y='10' writing-mode='vertical-rl' text-orientation='sideways'>\u{4e2d}V</text>", &[(165., 10.), (165., 78.)], 90.);
    turn("<text x='200' y='10' writing-mode='vertical-rl' textLength='186'>VV</text>", &[(165., 10.), (165., 128.)], 90.);
    turn("<text x='200' y='10' writing-mode='vertical-rl' dominant-baseline='alphabetic'>V</text>", &[(200., 10.)], 90.);
    turn("<text x='200' y='10' writing-mode='sideways-rl'>VV</text>", &[(200., 10.), (200., 78.)], 90.);
    turn("<text x='200' y='190' letter-spacing='10' writing-mode='sideways-lr'>VV</text>", &[(200., 190.), (200., 112.)], -90.);
    // A right-to-left word runs upward, and its line has no gap.
    let line = turn("<text x='200' y='10' writing-mode='vertical-rl' text-decoration='underline'>\u{5d2}\u{5d0}</text>", &[(165., 10.)], 90.);
    assert!((11..137).all(|y| pixel(&line, 151., f64::from(y) + 0.5) == BLACK));
    // Paths keep horizontal text.
    let path = letters("<path id='p' d='M50 100H390' fill='none'/><text writing-mode='vertical-rl'><textPath href='#p'>V</textPath></text>", &[(50., 100.)]);
    assert_eq!(pixel(&path, 300., 100.), 0);
}

#[test]
fn svg_text_has_the_axes_that_it_asks_for() {
    let mut book = crate::fonts::Book::empty();
    let font = std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::variable_fixture()).unwrap());
    let rule = crate::css::font_faces("@font-face{font-family:V;src:url(a.ttf);font-weight:100 900}").remove(0);
    book.add_page_font(&rule, &font).unwrap();
    BOOK.with(|slot| *slot.borrow_mut() = Some(book));
    let draw = |attributes: &str| {
        let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='400' height='120' font-family='V' font-size='100'><g font-variation-settings='\"wght\" 900'><text x='10' y='100' {attributes}>AA</text></g></svg>");
        super::super::decode(source.as_bytes()).unwrap().pixels
    };
    let (heavy, plain) = (draw(""), draw("font-variation-settings='normal'"));
    for (attributes, expected) in [
        ("style='font-variation-settings:\"wght\" 400'", &plain), ("style='font-variation-settings:initial'", &plain), ("style='font:100px V'", &plain),
        ("style='font-variation-settings:\"wght\" 400;font-variation-settings:inherit'", &heavy), ("font-variation-settings='wght 400'", &heavy), ("font-variation-settings='\"opsz\" 1'", &plain),
        ("font-weight='900' font-variation-settings='normal'", &heavy), ("font-feature-settings='\"smcp\"'", &heavy),
    ] {
        assert!(draw(attributes) == *expected, "{attributes}");
    }
    assert!(heavy != plain);
    BOOK.with(|slot| *slot.borrow_mut() = None);
}

#[test]
fn svg_text_has_the_language_that_it_names() {
    use crate::font::layout::tests::{lookup, single, table_in};
    let data = crate::font::tests::fixture_font_with(&[], vec![(*b"GSUB", table_in(b"latn", b"TRK ", &[(b"locl", &[0])], vec![lookup(1, 0, vec![single(&[(4, 7)])])]))]);
    let mut book = crate::fonts::Book::empty();
    book.add("T".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&data).unwrap())).unwrap();
    BOOK.with(|slot| *slot.borrow_mut() = Some(book));
    let draw = |attributes: &str| {
        let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='400' height='120' font-family='T' font-size='100'><g font-language-override='\"TRK\"'><text x='10' y='100' {attributes}>oo</text></g></svg>");
        super::super::decode(source.as_bytes()).unwrap().pixels
    };
    let (turkish, plain) = (draw(""), draw("font-language-override='normal'"));
    assert!(turkish != plain);
    for (attributes, expected) in [("font-language-override='TRK'", &turkish), ("style='font-language-override:\"DEU\"'", &plain), ("style='font:100px T'", &plain), ("style='font-language-override:inherit'", &turkish)] {
        assert!(draw(attributes) == *expected, "{attributes}");
    }
    BOOK.with(|slot| *slot.borrow_mut() = None);
}

#[test]
fn only_svg_text_with_a_place_asks_for_its_font() {
    for (content, wanted) in [
        ("<text font-family='F'>a</text>", 1), ("<text font-family='F'>\n <tspan font-family='G'>a</tspan>\n</text>", 0), ("<text font-family='F' xml:space='preserve'> </text>", 1),
        ("<text font-family='F'>1</text>", 0), ("<text font-family='F' display='none'>a</text>", 0), ("<defs><text font-family='F'>a</text></defs>", 0),
        ("<text font-family='G, F'>a<tspan font-weight='700'>b</tspan></text>", 1),
    ] {
        let book = crate::fonts::tests::unloaded("@font-face{font-family:F;src:url(a);unicode-range:U+20,U+61-7A}");
        BOOK.with(|slot| *slot.borrow_mut() = Some(book.clone()));
        let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'>{content}</svg>");
        super::super::decode(source.as_bytes()).unwrap();
        BOOK.with(|slot| *slot.borrow_mut() = None);
        assert_eq!(book.page_fonts.take_wanted().len(), wanted, "{content}");
        assert_eq!(book.page_fonts.take_unseen().len(), wanted, "{content}");
    }
}

/// Rules with a V as the common glyph of f and i and as the first form of beh,
/// and a point on the o for the accent.
fn rules() -> Vec<u8> {
    use crate::font::layout::tests::{definitions_of, ligatures, lookup, marks_on, single, table};
    crate::font::tests::fixture_font_with(&[(0x66, 2), (0x69, 4), (0x301, 5), (0x5b8, 5), (0x5d2, 4), (0x628, 2), (0x62f, 4)], vec![
        (*b"GDEF", definitions_of(&[[1, 4, 1], [5, 5, 3], [6, 7, 1]])),
        (*b"GSUB", table(b"DFLT", &[(b"init", &[1]), (b"liga", &[0])], vec![lookup(4, 0, vec![ligatures(&[(2, &[(&[4], 3)])])]), lookup(1, 0, vec![single(&[(2, 3)])])])),
        (*b"GPOS", table(b"DFLT", &[(b"mark", &[0])], vec![lookup(4, 0, vec![marks_on(&[(5, [350, 740])], &[(4, [300, 400])])])])),
    ])
}
fn ruled(body: &str) -> Bitmap {
    let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='400' height='200' font-size='100'>{body}</svg>");
    with_font_file(&rules(), || super::decode(source.as_bytes(), &|| Ok(()))).unwrap_or_else(|error| panic!("{error}: {body}"))
}

#[test]
fn svg_text_has_the_ligatures_of_its_font() {
    let shown = |body: &str, origins: &[(f64, f64)]| assert!(has(&ruled(body), origins, 100.), "{body}");
    // The common glyph is 68 wide.
    shown("<text x='50' y='100'>fifi</text>", &[(50., 100.), (118., 100.)]);
    shown("<text x='50' y='100' text-anchor='middle'>fi</text>", &[(16., 100.)]);
    // Only the first character has a place, and offsets go to the next glyph.
    shown("<text x='50' y='100' dx='0 20'>fifi</text>", &[(50., 100.), (138., 100.)]);
    shown("<text x='50' y='100' textLength='166'>fifi</text>", &[(50., 100.), (148., 100.)]);
    shown("<path id='p' d='M50 100H390' fill='none'/><text><textPath href='#p'>fi</textPath></text>", &[(50., 100.)]);
    // Spacing, elements and positions keep the letters apart.
    for body in ["<text x='50' y='100' letter-spacing='1'>fi</text>", "<text x='50' y='100'>f<tspan>i</tspan></text>", "<text x='50 200' y='100'>fi</text>", "<text x='50' y='100' font-feature-settings='\"liga\" 0'>fi</text>"] {
        assert!(!is_v(&ruled(body), 50., 100., 100.), "{body}");
    }
    // A character without a picture takes no space.
    let spaced = |text: &str| ruled(&format!("<text x='50' y='100' letter-spacing='10'>{text}</text>")).pixels;
    assert!(spaced("o\u{ad}o\u{200b}o") == spaced("ooo") && spaced("oo") != spaced("ooo"));
}

#[test]
fn svg_text_joins_letters_over_its_elements() {
    // The first form is a V. The dal after it is 60 wide and on the left.
    for body in ["\u{628}\u{62f}", "\u{628}<tspan fill='red'>\u{62f}</tspan>", "<tspan>\u{628}</tspan>\u{62f}"] {
        assert!(is_v(&ruled(&format!("<text x='50' y='100'>{body}</text>")), 110., 100., 100.), "{body}");
    }
    assert!(!is_v(&ruled("<text x='50' y='100'>\u{62f}\u{628}</text>"), 50., 100., 100.));
    // Spacing divides no word, also where two of its letters do not join.
    for word in ["\u{628}\u{62f}", "\u{62f}\u{628}", "\u{62f}<tspan>\u{628}</tspan>\u{62f}"] {
        assert!(ruled(&format!("<text x='50' y='100' letter-spacing='10'>{word}</text>")).pixels == ruled(&format!("<text x='50' y='100'>{word}</text>")).pixels, "{word}");
    }
    // A position of its own does not change the form either.
    assert!(is_v(&ruled("<text x='118 300' y='100' direction='rtl'>\u{628}\u{62f}</text>"), 50., 100., 100.));
}

#[test]
fn svg_text_has_marks_where_the_font_puts_them() {
    // The columns and rows that change with the mark.
    let ink = |body: &str| {
        let (with, without) = (ruled(body), ruled(&body.replace(['\u{301}', '\u{5b8}'], "")));
        let all: Vec<_> = (0..with.pixels.len()).filter(|&at| with.pixels[at] != without.pixels[at]).map(|at| (at % with.width, at / with.width)).collect();
        [all.iter().map(|at| at.0).min(), all.iter().map(|at| at.0).max(), all.iter().map(|at| at.1).min(), all.iter().map(|at| at.1).max()].map(|at| at.expect(body))
    };
    // The point of the o is at 30, 40 and that of the mark at 35, 74.
    let flat = ink("<text x='50' y='100'>o\u{301}o</text>");
    assert_eq!(flat, [69, 86, 48, 59]);
    // The same letter as a part of a word from right to left.
    assert_eq!(ink("<text x='50' y='100'>\u{5d2}\u{5d2}\u{5b8}</text>"), flat);
    // The mark turns with its letter around the begin of the letter.
    assert_eq!(ink("<text x='50' y='100' rotate='90'>o\u{301}</text>"), [90, 101, 119, 136]);
}

#[test]
fn scripts_measure_a_ligature_as_one_character() {
    let text = "<svg xmlns='http://www.w3.org/2000/svg' width='400' height='200' font-size='100'><text x='50' y='100'>ofio</text></svg>";
    let document = crate::html::parse(&format!("<html><body>{text}</body></html>"));
    let computed = crate::css::compute_with_environment_and_properties(&document, &std::collections::HashMap::new(), None, None);
    let root = (0..document.nodes.len()).find(|&at| document.nodes[at].namespace == crate::html::Namespace::Svg).unwrap();
    let source = crate::app::page_presentation::drawn_source(&document, root, &computed.computed_properties, None).unwrap();
    let view = View { size: (400, 200), zoom: 1., fonts: None };
    let placed = with_font_file(&rules(), || placed_text(&source, &view, None, None, &|| Ok(()))).unwrap().remove(0);
    let near = |a: f64, b: f64| assert!((a - b).abs() < 0.01, "{a} is not {b}");
    // The first character has the whole width of 68, and both have one place.
    assert_eq!(placed.len(), 4);
    for (range, wanted) in [(0..4, 188.), (1..2, 68.), (2..3, 0.), (1..3, 68.)] { near(placed.length(range), wanted); }
    for unit in [1, 2] {
        near(placed.start(unit).unwrap().0, 110.);
        near(placed.end(unit).unwrap().0, 178.);
        near(placed.extent(unit).unwrap()[2], 68.);
    }
    assert_eq!([placed.at(0..4, (120., 90.)), placed.at(0..4, (170., 90.)), placed.at(0..4, (180., 90.))], [Some(1), Some(1), Some(3)]);
}

/// A font whose V is an ideograph, the vertical form of the o and the turned
/// form of the A. The o stands for a bracket, a long sound and a small kana.
fn vertical_file(forms: bool, heights: bool) -> Vec<u8> {
    use crate::font::layout::tests::{lookup, single, table};
    let map = [(0x65e5, 3), (0x300c, 4), (0x30fc, 4), (0x3041, 4), (0x301, 5), (0x20dd, 5), (0x31, 3)];
    let mut tables = Vec::new();
    if forms { tables.push((*b"GSUB", table(b"DFLT", &[(b"vert", &[0]), (b"vrtr", &[1])], vec![lookup(1, 0, vec![single(&[(4, 3)])]), lookup(1, 0, vec![single(&[(2, 3)])])]))); }
    if heights { tables.extend(crate::font::vertical::tests::metrics()); }
    crate::font::tests::fixture_font_with(&map, tables)
}

/// Vertical text of a size of 50 whose line starts at 200, 10.
fn down(file: &[u8], attributes: &str, text: &str) -> Bitmap {
    let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='400' height='200' font-size='50'><text x='200' y='10' writing-mode='vertical-rl' {attributes}>{text}</text></svg>");
    with_font_file(file, || super::decode(source.as_bytes(), &|| Ok(()))).unwrap()
}

#[test]
fn svg_text_stands_upright_by_the_metrics_of_its_font() {
    // The V is 34 wide, 40 high and starts 40 above its baseline.
    let tall = down(&vertical_file(true, true), "", "\u{65e5}\u{65e5}\u{65e5}");
    assert!(has(&tall, &[(183., 50.), (183., 90.), (183., 130.)], 50.));
    // Without such metrics each letter takes the font size, and its ascent of
    // 900 and descent of 200 are fitted into it.
    let plain = down(&vertical_file(true, false), "", "\u{65e5}\u{65e5}");
    let first = 10. + 50. * 9. / 11.;
    assert!(has(&plain, &[(183., first), (183., first + 50.)], 50.));
    // Spacing and the end of the text follow the heights.
    let file = vertical_file(true, true);
    assert!(has(&down(&file, "letter-spacing='10'", "\u{65e5}\u{65e5}"), &[(183., 50.), (183., 100.)], 50.));
    assert!(has(&down(&file, "text-anchor='end' dy='90'", "\u{65e5}\u{65e5}"), &[(183., 60.), (183., 100.)], 50.));
    // Twice the length makes the letters twice as high.
    let long = down(&file, "textLength='80' lengthAdjust='spacingAndGlyphs'", "\u{65e5}");
    assert_eq!([(186., 23.), (189., 23.), (200., 23.), (200., 85.)].map(|(x, y)| pixel(&long, x, y) >> 24), [255, 255, 0, 255]);
}

#[test]
fn svg_text_takes_vertical_forms_and_turns_the_rest_once() {
    let (file, plain) = (vertical_file(true, true), vertical_file(false, true));
    let same = |a: Bitmap, b: Bitmap, what: &str| assert!(a.pixels == b.pixels, "{what}");
    let ideograph = |attributes: &str| down(&file, attributes, "\u{65e5}");
    // Brackets, long sounds and small letters have a form in this font.
    for text in ["\u{300c}", "\u{30fc}", "\u{3041}"] { same(down(&file, "", text), ideograph(""), text); }
    // Without one, a bracket and a long sound lie on their side as Latin
    // letters do, and a small letter stands.
    let lying = down(&plain, "", "o");
    for text in ["\u{300c}", "\u{30fc}"] {
        same(down(&plain, "", text), down(&plain, "", "o"), text);
        same(down(&plain, "text-orientation='upright'", text), down(&plain, "", "o"), text);
    }
    same(down(&plain, "", "\u{3041}"), down(&plain, "text-orientation='upright'", "o"), "small letter");
    assert!(lying.pixels != down(&plain, "text-orientation='upright'", "o").pixels);
    // The A gets its turned form and is turned: up is to the right, and the
    // middle between ascent and descent is on the line.
    let turned = down(&file, "", "A");
    let at = |along: f64, up: f64| pixel(&turned, 200. + (up - 0.35) * 50., 10. + along * 50.) >> 24;
    assert_eq!([at(0.05, 0.67), at(0.12, 0.67), at(0.34, 0.67), at(0.09, 0.73)], [255, 255, 0, 0]);
    same(down(&file, "text-orientation='sideways'", "\u{65e5}"), down(&file, "", "A"), "sideways");
    // Text that lies as a whole is text from left to right that is turned.
    let whole = |text: &str| {
        let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='400' height='200' font-size='50'><text x='200' y='10' writing-mode='sideways-rl'>{text}</text></svg>");
        with_font_file(&file, || super::decode(source.as_bytes(), &|| Ok(()))).unwrap()
    };
    assert!(whole("A").pixels != whole("\u{65e5}").pixels && whole("\u{300c}").pixels == whole("o").pixels);
    // The page cannot mix the forms, and does not get those of vrt2.
    for setting in ["&quot;vert&quot; 1", "&quot;vert&quot; 0", "&quot;vrt2&quot; 1", "&quot;vrtr&quot; 0"] {
        let style = format!("style='font-feature-settings:{setting}'");
        same(down(&file, &style, "\u{65e5}A\u{300c}o"), down(&file, "", "\u{65e5}A\u{300c}o"), setting);
    }
}

#[test]
fn svg_text_keeps_marks_with_their_upright_letter() {
    for forms in [false, true] {
        let file = vertical_file(forms, true);
        let marked = down(&file, "", "\u{65e5}\u{301}\u{65e5}");
        assert!(has(&marked, &[(183., 90.)], 50.), "{forms}");
        // The mark has its picture from 740 to 900 above the baseline.
        let ink = |image: &Bitmap| (0..10).flat_map(|y| (0..image.width).map(move |x| (x, y))).filter(|(x, y)| image.pixels[y * image.width + x] >> 24 != 0).count();
        assert!(ink(&marked) > 20 && ink(&down(&file, "", "\u{65e5}\u{65e5}")) == 0, "{forms}");
        // A circle around it makes a digit stand.
        assert!(has(&down(&file, "", "1\u{20dd}"), &[(183., 50.)], 50.), "{forms}");
        assert!(!has(&down(&file, "", "1"), &[(183., 50.)], 50.), "{forms}");
    }
}

#[test]
fn scripts_measure_upright_and_turned_letters_in_one_line() {
    let text = "<svg xmlns='http://www.w3.org/2000/svg' width='400' height='200' font-size='50'><text x='200' y='10' writing-mode='vertical-rl'>\u{65e5}A\u{300c}</text></svg>";
    let document = crate::html::parse(&format!("<html><body>{text}</body></html>"));
    let computed = crate::css::compute_with_environment_and_properties(&document, &std::collections::HashMap::new(), None, None);
    let root = (0..document.nodes.len()).find(|&at| document.nodes[at].namespace == crate::html::Namespace::Svg).unwrap();
    let source = crate::app::page_presentation::drawn_source(&document, root, &computed.computed_properties, None).unwrap();
    let view = View { size: (400, 200), zoom: 1., fonts: None };
    let placed = with_font_file(&vertical_file(true, true), || placed_text(&source, &view, None, None, &|| Ok(()))).unwrap().remove(0);
    let near = |a: f64, b: f64| assert!((a - b).abs() < 0.01, "{a} is not {b}");
    // The upright letters are 40 high, and the turned one is as long as it is
    // wide. The text has three characters, whatever glyphs stand for them.
    assert_eq!(placed.len(), 3);
    let ends = [10., 50., 84., 124.];
    for unit in 0..3 {
        let (start, end) = (placed.start(unit).unwrap(), placed.end(unit).unwrap());
        for (own, wanted) in [(start.0, 200.), (start.1, ends[unit]), (end.0, 200.), (end.1, ends[unit + 1])] { near(own, wanted); }
        near(placed.length(unit..unit + 1), ends[unit + 1] - ends[unit]);
        // Each cell reaches over ascent and descent on both sides of the line.
        let [x, y, width, height] = placed.extent(unit).unwrap();
        for (own, wanted) in [(x, 172.5), (y, ends[unit]), (width, 55.), (height, ends[unit + 1] - ends[unit])] { near(own, wanted); }
    }
    assert_eq!([12., 48., 52., 80., 88., 120., 130.].map(|y| placed.at(0..3, (200., y))), [Some(0), Some(0), Some(1), Some(1), Some(2), Some(2), None]);
}

#[test]
fn svg_text_has_the_variants_of_its_style() {
    let file = crate::font::tests::fixture_font_with(&[(0x61, 4)], Vec::new());
    let draw = |attributes: &str, text: &str| {
        let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='400' height='200' font-size='100'><text x='10' y='150' {attributes}>{text}</text></svg>");
        with_font_file(&file, || super::decode(source.as_bytes(), &|| Ok(()))).unwrap().pixels
    };
    let two = draw("", "<tspan font-size='70'>A</tspan><tspan font-size='100'>A</tspan>");
    assert!(two != draw("", "aA"));
    for attributes in ["font-variant='small-caps'", "font-variant-caps='small-caps'", "style='font-variant:small-caps'"] { assert!(two == draw(attributes, "aA"), "{attributes}"); }
    assert!(draw("style='font:small-caps 100px sans-serif'", "aA") == draw("style='font:100px sans-serif;font-variant:small-caps'", "aA"));
    // The other attributes, and a declaration that is not valid.
    assert!(draw("font-variant='small-caps' style='font-variant:normal'", "aA") == draw("", "aA") && draw("font-variant='small'", "aA") == draw("", "aA"));
    assert!(draw("font-kerning='none'", "AV") != draw("", "AV"));
    // The place is rounded in another order.
    let (raised, placed) = (draw("font-variant-position='super'", "A"), draw("", "<tspan font-size='65' dy='-35'>A</tspan>"));
    let far = raised.iter().zip(&placed).map(|(a, b)| (a >> 24).abs_diff(b >> 24)).max();
    assert!(far <= Some(1) && raised != draw("", "A"), "{far:?}");
}
