use super::super::text_tests::with_font_file;
use super::*;
use crate::font::tests::fixture_font_with;
use crate::font::{one_document, one_picture, pictures_only};

const RED: u32 = 0xffff0000;
const BLUE: u32 = 0xff0000ff;

/// The letter A is a square in the color of the text, and a red one to the
/// right of it. Both have a quarter of the font size, which is 100, and stand
/// on the baseline. The letter V is an outline.
fn image(body: &str) -> Bitmap { drawn(&fixture_font_with(&[], one_document()), body) }

fn drawn(font: &[u8], body: &str) -> Bitmap {
    let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='400' height='200' font-size='100' fill='blue'>{body}</svg>");
    with_font_file(font, || super::super::decode(source.as_bytes(), &|| Ok(()))).unwrap_or_else(|error| panic!("{error}: {body}"))
}

fn at(image: &Bitmap, x: usize, y: usize) -> u32 { image.pixels[y * image.width + x] }

/// Left, top, right and bottom edge of all pixels with this color.
fn edges(image: &Bitmap, color: u32) -> Option<[usize; 4]> {
    let found: Vec<(usize, usize)> = (0..image.pixels.len()).filter(|index| image.pixels[*index] == color).map(|index| (index % image.width, index / image.width)).collect();
    let side = |of: fn(&(usize, usize)) -> usize| Some((found.iter().map(of).min()?, found.iter().map(of).max()? + 1));
    let ((left, right), (top, bottom)) = (side(|place| place.0)?, side(|place| place.1)?);
    Some([left, top, right, bottom])
}

/// The edges of the blue and of the red square.
fn squares(body: &str) -> [Option<[usize; 4]>; 2] { let image = image(body); [BLUE, RED].map(|color| edges(&image, color)) }

#[test]
fn letters_have_their_colors_under_transforms() {
    let plain = [Some([10, 75, 35, 100]), Some([35, 75, 60, 100])];
    assert_eq!(squares("<text x='10' y='100'>A</text>"), plain);
    // Without a turn, a place between pixels does not blur.
    let near = image("<text x='10.4' y='99.7'>A</text>");
    assert_eq!([edges(&near, BLUE), edges(&near, RED)], plain);
    assert_eq!(near.pixels.iter().filter(|pixel| ![0, BLUE, RED].contains(pixel)).count(), 0);
    // The second letter is one advance further, and other letters are outlines.
    assert_eq!(squares("<text x='10' y='100'>A<tspan fill='lime'>A</tspan></text>"), [plain[0], Some([35, 75, 128, 100])]);
    let mixed = image("<text x='10' y='100'>AV</text>");
    assert!(edges(&mixed, RED) == plain[1] && edges(&mixed, BLUE).is_some_and(|edges| edges[1] < 35 && edges[2] > 100));
    for (place, blue, red) in [
        ("transform='scale(2)' x='5' y='50'", [10, 50, 60, 100], [60, 50, 110, 100]),
        ("transform='scale(.5)' x='20' y='200'", [10, 87, 22, 100], [23, 87, 35, 100]),
        ("transform='rotate(90 10 100)' x='10' y='100'", [10, 100, 35, 125], [10, 125, 35, 150]),
        ("rotate='180' x='110' y='100'", [85, 100, 110, 125], [60, 100, 85, 125]),
        ("transform='matrix(-1 0 0 1 120 0)' x='10' y='100'", [85, 75, 110, 100], [60, 75, 85, 100]),
        ("transform='scale(2 1)' x='5' y='100'", [10, 75, 60, 100], [60, 75, 110, 100]),
        ("textLength='136' lengthAdjust='spacingAndGlyphs' x='10' y='100'", [10, 75, 60, 100], [60, 75, 110, 100]),
    ] {
        let found = squares(&format!("<text {place}>A</text>"));
        // One pixel at each edge can have both colors.
        for (found, wanted) in found.iter().zip([blue, red]) {
            assert!(found.is_some_and(|found| found.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 1)), "{place}: {found:?} {wanted:?}");
        }
    }
    // Fonts draw up to 512 pixels. This one has 1200.
    let [blue, red] = squares("<text transform='scale(12)' x='1' y='10'>A</text>").map(Option::unwrap);
    assert!(blue[0] == 12 && blue[2].abs_diff(312) <= 2 && red[0].abs_diff(312) <= 2 && red[2] == 400 && blue[3].abs_diff(120) <= 1, "{blue:?} {red:?}");
}

#[test]
fn letters_follow_the_paint_of_their_text() {
    let color = |attributes: &str, x: usize| at(&image(&format!("<text x='10' y='100' {attributes}>A</text>")), x, 90);
    // The fill gives one color, and all others stay.
    assert_eq!([color("fill='lime'", 20), color("fill='lime'", 45), color("fill='currentColor' color='#123456'", 20)], [0xff00ff00, RED, 0xff123456]);
    assert_eq!([color("fill-opacity='.5'", 20) >> 24, color("fill-opacity='.5'", 45) >> 24, color("opacity='.25'", 45) >> 24], [128, 128, 64]);
    // A gradient has no single color, so the property `color` counts.
    let gradient = image("<linearGradient id='g'><stop stop-color='lime'/></linearGradient><text x='10' y='100' fill='url(#g)' color='#123456'>A</text>");
    assert_eq!([at(&gradient, 20, 90), at(&gradient, 45, 90)], [0xff123456, RED]);
    // Without a fill the stroke has the outline of the letter.
    let stroke = image("<text x='10' y='100' fill='none' stroke='lime'>A</text>");
    assert!(edges(&stroke, RED).is_none() && stroke.pixels[..35 * 400].iter().any(|pixel| *pixel != 0));
    assert!(image("<text x='10' y='100' visibility='hidden'>A</text><text x='10' y='100' fill='none'>A</text>").pixels.iter().all(|pixel| *pixel == 0));
    // Lines through the text lie on the picture, and lines above it below.
    let line = image("<text x='10' y='100' fill='lime' text-decoration='line-through overline'>A</text>");
    assert_eq!([at(&line, 45, 70), at(&line, 45, 90)], [0xff00ff00, RED]);
    let low = image("<text x='10' y='100' transform='translate(0 -5)' font-size='100' fill='lime' text-decoration='underline'>A</text>");
    assert_eq!(at(&low, 45, 80), RED);
}

#[test]
fn clips_masks_and_filters_take_letters() {
    let plain = "<text x='10' y='100'";
    assert_eq!(squares(&format!("<clipPath id='c'><rect x='20' width='30' height='200'/></clipPath>{plain} clip-path='url(#c)'>A</text>")), [Some([20, 75, 35, 100]), Some([35, 75, 50, 100])]);
    // As a clip a letter has its outline, which has no colors.
    let clip = image("<clipPath id='c'><text x='10' y='100'>A</text></clipPath><rect width='400' height='200' clip-path='url(#c)'/>");
    let outline = drawn(&fixture_font_with(&[], Vec::new()), "<clipPath id='c'><text x='10' y='100'>A</text></clipPath><rect width='400' height='200' clip-path='url(#c)'/>");
    assert!(clip.pixels == outline.pixels && edges(&clip, BLUE).is_some());
    // A mask counts the light and the opacity of the picture.
    let mask = image("<mask id='m' mask-type='alpha'><text x='10' y='100'>A</text></mask><rect width='400' height='200' fill='lime' mask='url(#m)'/>");
    assert_eq!(edges(&mask, 0xff00ff00), Some([10, 75, 60, 100]));
    let moved = image(&format!("<filter id='f' x='0' y='0' width='400' height='200' filterUnits='userSpaceOnUse'><feOffset dx='100'/></filter>{plain} filter='url(#f)'>A</text>"));
    assert_eq!([BLUE, RED].map(|color| edges(&moved, color)), [Some([110, 75, 135, 100]), Some([135, 75, 160, 100])]);
    // The boxes of the text are those of its characters, as for other letters.
    let boxed = |file: &[u8]| drawn(file, &format!("<linearGradient id='g'><stop stop-color='red'/><stop offset='1' stop-color='blue'/></linearGradient>{plain} fill='url(#g)'>V<tspan fill='none'>A</tspan></text>"));
    assert!(boxed(&fixture_font_with(&[], one_document())).pixels == boxed(&fixture_font_with(&[], Vec::new())).pixels);
}

#[test]
fn fonts_with_pictures_only_have_letters() {
    // Three by two pixels at size 16, one to the right and three up.
    let small = |font: &[u8], size: usize| drawn(font, &format!("<text x='10' y='100' font-size='{size}'>A</text>"));
    assert_eq!([16, 32].map(|size| edges(&small(&pictures_only(true), size), RED)), [Some([11, 95, 14, 97]), Some([12, 90, 18, 94])]);
    // Shades have the color of the text, and only their own size.
    let gray = small(&pictures_only(false), 16);
    assert_eq!((edges(&gray, BLUE), gray.pixels.iter().filter(|pixel| **pixel != 0).count()), (Some([11, 95, 14, 97]), 4));
    assert!(small(&pictures_only(false), 40).pixels.iter().all(|pixel| *pixel == 0));
    // Where the font has an outline, that one counts and not the shades.
    assert!(small(&fixture_font_with(&[], one_picture(false)), 16).pixels == small(&fixture_font_with(&[], Vec::new()), 16).pixels);
}
