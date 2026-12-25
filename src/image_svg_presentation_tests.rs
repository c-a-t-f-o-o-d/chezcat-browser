//! Dashes, paint order, paint fallbacks and invalid presentation values.
//! Expected coverage follows from the authored lengths along each path.
use super::*;

const RED: u32 = 0xffff0000;
const BLUE: u32 = 0xff0000ff;

fn image(body: &str) -> Bitmap {
    let source = format!("<svg width='40' height='20'>{body}</svg>");
    super::decode(source.as_bytes(), &|| Ok(())).unwrap_or_else(|error| panic!("{error}: {body}"))
}
fn pixel(image: &Bitmap, x: usize, y: usize) -> u32 {
    image.pixels[y * image.width + x]
}
/// Opaque red runs along one row, as half-open ranges.
fn runs(image: &Bitmap, y: usize) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for x in (0..image.width).filter(|&x| pixel(image, x, y) == RED) {
        match out.last_mut() {
            Some(last) if last.1 == x => last.1 += 1,
            _ => out.push((x, x + 1)),
        }
    }
    out
}
fn line(attrs: &str) -> Vec<(usize, usize)> {
    runs(&image(&format!("<path d='M0 5H40' stroke='red' stroke-width='6' {attrs}/>")), 5)
}

#[test]
fn svg_presentation_dash_lists_repeat_and_odd_lists_double() {
    assert_eq!(line("stroke-dasharray='10 5'"), [(0, 10), (15, 25), (30, 40)]);
    assert_eq!(line("stroke-dasharray='10'"), [(0, 10), (20, 30)]);
    assert_eq!(line("stroke-dasharray='4, 2 6'"), [(0, 4), (6, 12), (16, 18), (24, 28), (30, 36)]);
    assert_eq!(line("style='stroke-dasharray:10px,5px'"), [(0, 10), (15, 25), (30, 40)]);
    // Percentages use the normalized viewport diagonal.
    let ten = 10. / ((40f64 * 40. + 20. * 20.) / 2.).sqrt() * 100.;
    assert_eq!(line(&format!("stroke-dasharray='{ten}%'")), [(0, 10), (20, 30)]);
}

#[test]
fn svg_presentation_dash_offsets_shift_in_both_directions() {
    assert_eq!(line("stroke-dasharray='10 5' stroke-dashoffset='5'"), [(0, 5), (10, 20), (25, 35)]);
    assert_eq!(line("stroke-dasharray='10 5' stroke-dashoffset='-5'"), [(5, 15), (20, 30), (35, 40)]);
    assert_eq!(line("stroke-dasharray='10 5' stroke-dashoffset='150'"), [(0, 10), (15, 25), (30, 40)]);
    assert_eq!(line("stroke-dasharray='10' stroke-dashoffset='10'"), [(10, 20), (30, 40)]);
}

#[test]
fn svg_presentation_empty_and_invalid_dash_lists_stay_solid() {
    for list in ["none", "0", "0 0", "5 -1", "", "5 bogus", "5,,5"] {
        assert_eq!(line(&format!("stroke-dasharray='{list}'")), [(0, 40)], "{list:?}");
    }
}

#[test]
fn svg_presentation_path_length_scales_dashes() {
    assert_eq!(line("pathLength='4' stroke-dasharray='1'"), [(0, 10), (20, 30)]);
    assert_eq!(line("pathLength='4' stroke-dasharray='1' stroke-dashoffset='1'"), [(10, 20), (30, 40)]);
    for ignored in ["-4", "bogus"] {
        assert_eq!(line(&format!("pathLength='{ignored}' stroke-dasharray='10'")), [(0, 10), (20, 30)], "{ignored}");
    }
    assert_eq!(line("pathLength='0' stroke-dasharray='1'"), [(0, 40)]);
    // A quarter ring runs clockwise from three o'clock.
    let ring = image("<circle cx='10' cy='10' r='7' fill='none' stroke='red' stroke-width='4' pathLength='100' stroke-dasharray='25 75'/>");
    assert_eq!(pixel(&ring, 14, 14), RED);
    for (x, y) in [(14, 5), (5, 5), (5, 14)] {
        assert_eq!(pixel(&ring, x, y), 0, "{x},{y}");
    }
}

#[test]
fn svg_presentation_dashes_follow_each_subpath_and_closed_corners() {
    let two = image("<path d='M0 3H15M0 13H15' stroke='red' stroke-width='4' stroke-dasharray='10 10'/>");
    assert_eq!((runs(&two, 3), runs(&two, 13)), (vec![(0, 10)], vec![(0, 10)]));
    let rect = image("<rect x='5' y='5' width='20' height='10' fill='none' stroke='red' stroke-width='2' stroke-dasharray='20 10'/>");
    assert_eq!(runs(&rect, 4), [(5, 25)]);
    assert_eq!(runs(&rect, 10), []);
    assert_eq!(runs(&rect, 14), [(5, 25)]);
    // A dash through the starting corner keeps its join.
    let wrapped = image("<rect x='5' y='5' width='20' height='10' fill='none' stroke='red' stroke-width='4' stroke-dasharray='50 5' stroke-dashoffset='10'/>");
    assert_eq!(pixel(&wrapped, 3, 3), RED);
}

#[test]
fn svg_presentation_dash_caps_extend_and_zero_dashes_make_dots() {
    assert_eq!(line("stroke-dasharray='10 10' stroke-linecap='square'"), [(0, 13), (17, 33)]);
    assert_eq!(line("stroke-dasharray='0 10'"), []);
    // The path ends before a dash can start at its exact length.
    assert_eq!(line("stroke-dasharray='0 10' stroke-linecap='square'"), [(0, 3), (7, 13), (17, 23), (27, 33)]);
    let dots = image("<path d='M0 10H40' stroke='red' stroke-width='6' stroke-dasharray='0 10' stroke-linecap='round'/>");
    assert_eq!(pixel(&dots, 10, 10), RED);
    assert_eq!(pixel(&dots, 15, 10), 0);
    assert_ne!(pixel(&dots, 12, 12), RED, "round dots do not fill the square corner");
    // Square dots turn with the path.
    let diagonal = image("<path d='M20 0L40 20' stroke='red' stroke-width='6' stroke-dasharray='0 14.142135623730951' stroke-linecap='square'/>");
    assert_ne!(pixel(&diagonal, 30, 13), 0);
    assert_ne!(pixel(&diagonal, 32, 7), RED);
}

#[test]
fn svg_presentation_dashes_respect_scaling_modes() {
    let dashes = |effect: &str| {
        let source = format!("<svg width='40' height='20' viewBox='0 0 20 10'><path d='M0 5H20' stroke='red' stroke-width='2' stroke-dasharray='5' {effect}/></svg>");
        runs(&super::decode(source.as_bytes(), &|| Ok(())).unwrap(), 10)
    };
    assert_eq!(dashes(""), [(0, 10), (20, 30)]);
    assert_eq!(dashes("vector-effect='non-scaling-stroke'"), [(0, 5), (10, 15), (20, 25), (30, 35)]);
}

#[test]
fn svg_presentation_paint_order_moves_the_stroke_below_the_fill() {
    for (order, inner) in [
        ("normal", RED), ("fill", RED), ("markers", RED), ("fill stroke", RED), ("stroke", BLUE),
        ("stroke fill", BLUE), ("markers stroke", BLUE), ("stroke stroke", RED), ("bogus", RED),
    ] {
        let img = image(&format!("<rect x='8' y='4' width='24' height='12' fill='blue' stroke='red' stroke-width='4' paint-order='{order}'/>"));
        assert_eq!(pixel(&img, 9, 10), inner, "{order}");
        assert_eq!(pixel(&img, 7, 10), RED, "{order}");
        assert_eq!(pixel(&img, 20, 10), BLUE, "{order}");
    }
}

#[test]
fn svg_presentation_invalid_values_keep_the_previous_value() {
    for (group, bad) in [
        ("fill='red'", "fill='bogus'"),
        ("fill='red'", "fill='#ggg'"),
        ("fill='red'", "style='fill:12px'"),
        ("fill='red'", "fill-opacity='x'"),
        ("fill='red' stroke='none'", "stroke='bogus'"),
        ("fill='red'", "fill-rule='sideways'"),
        ("fill='red'", "opacity='none'"),
        ("fill='red'", "visibility='maybe'"),
        ("fill='red'", "display='bogus'"),
        ("fill='red'", "stroke-linecap='bogus' stroke-linejoin='bogus' stroke-miterlimit='-1' stroke-width='-3'"),
        ("fill='red'", "marker-start='none' marker-mid='none' marker-end='none' filter='none'"),
    ] {
        let img = image(&format!("<g {group}><rect width='40' height='20' {bad}/></g>"));
        assert!(img.pixels.iter().all(|&p| p == RED), "{bad}");
    }
    // Later invalid declarations lose to an earlier valid one.
    let img = image("<rect width='40' height='20' style='fill:red;fill:bogus;opacity:1;opacity:none'/>");
    assert!(img.pixels.iter().all(|&p| p == RED));
    // An external paint server is never requested and leaves its fallback.
    let img = image("<rect width='20' height='20' fill='url(https://unrequested.invalid/a#b)'/><rect x='20' width='20' height='20' fill='url(a.svg#b) red'/>");
    assert_eq!((pixel(&img, 10, 10), pixel(&img, 30, 10)), (0, RED));
    // Malformed colors are invalid. Mixed and relative colors are not.
    for text in ["rgb(0 0 0) url(#a)", "rgb(1 2", "hsl(1)", "url(#a) url(b.svg#c)"] {
        assert!(super::presentation::paint(text).is_none(), "{text}");
    }
    for (text, color) in [
        ("rgb(from red r g b)", RED), ("rgb(calc(1 + 2) 0 0)", 0xff030000), ("color-mix(in srgb, red, blue)", 0xff800080),
        ("LightGoldenrodYellow", 0xfffafad2),
        ("color-mix(in srgb, currentcolor, blue)", 0xff004080),
        ("url(#none) rgb(from currentcolor g r b)", 0xff800000),
    ] {
        let img = image(&format!("<rect color='green' width='40' height='20' fill='{text}'/>"));
        assert_eq!(pixel(&img, 10, 10), color, "{text}");
    }
    // Valid but unavailable features stay explicit.
    for (attrs, message) in [("clip-path='circle(4lh)'", "not implemented")] {
        let source = format!("<svg width='4' height='4'><rect width='4' height='4' {attrs}/></svg>");
        let error = super::decode(source.as_bytes(), &|| Ok(())).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn svg_presentation_wide_keywords_reset_to_initial_or_inherited_values() {
    let group = |child: &str| {
        image(&format!("<g fill='red' stroke='blue' stroke-width='4' opacity='.5'><path d='M10 0V20H30V0' {child}/></g>"))
    };
    let edge = |img: &Bitmap| pixel(img, 8, 10) >> 24 != 0;
    assert!(edge(&group("")));
    assert!(edge(&group("style='stroke-width:unset'")));
    assert!(!edge(&group("style='stroke-width:initial'")));
    assert!(!edge(&group("style='stroke:initial'")));
    // Opacity does not inherit, so unset restores the opaque initial value.
    assert_eq!(pixel(&group("opacity='.5' style='opacity:unset'"), 20, 10) >> 24, 128);
}

#[test]
fn svg_presentation_missing_paint_servers_use_the_fallback() {
    for (paint, expected) in [
        ("url(#none) red", RED), ("url(#none)", 0), ("url(#none) none", 0),
        ("url(#none) currentColor", BLUE), ("url('#none') #f00", RED), ("url(#shape) red", RED), ("url(#ok) red", BLUE),
    ] {
        let img = image(&format!("<linearGradient id='ok'><stop stop-color='blue'/></linearGradient><g id='shape'/><rect width='40' height='20' color='blue' fill=\"{paint}\"/>"));
        assert_eq!(pixel(&img, 20, 10), expected, "{paint}");
    }
}

#[test]
fn svg_presentation_font_relative_stroke_lengths_use_the_final_font_size() {
    let img = image("<path d='M0 10H40' style='stroke:red;stroke-width:.5em;font-size:16px'/>");
    assert_eq!((pixel(&img, 20, 6), pixel(&img, 20, 13), pixel(&img, 20, 5), pixel(&img, 20, 14)), (RED, RED, 0, 0));
}
