//! Pictures embedded in SVG images as data URLs.
//! Expected pixels follow from the authored samples and geometry.
use super::*;

const RED: u32 = 0xffff0000;
const LIME: u32 = 0xff00ff00;
const BLUE: u32 = 0xff0000ff;
const WHITE: u32 = 0xffffffff;

/// Two by two samples: red and lime above blue and white.
const QUAD: &str = "data:image/x-portable-pixmap,P3 2 2 255 255 0 0 0 255 0 0 0 255 255 255 255";

fn decode(body: &str) -> ImageResult<Bitmap> {
    super::decode(format!("<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' width='40' height='20'>{body}</svg>").as_bytes(), &|| Ok(()))
}
fn image(body: &str) -> Bitmap {
    decode(body).unwrap_or_else(|error| panic!("{error}: {body}"))
}
fn pixel(image: &Bitmap, x: usize, y: usize) -> u32 {
    image.pixels[y * image.width + x]
}
fn near(found: u32, expected: [f64; 4], tolerance: f64) {
    let channels = [16, 8, 0, 24].map(|shift| f64::from(found >> shift & 255));
    assert!(channels.iter().zip(expected).all(|(a, b)| (a - b).abs() <= tolerance), "{found:08x} is not {expected:?}");
}
/// An embedded document with percent-encoded markup.
fn document(attributes: &str, body: &str) -> String {
    let source = format!("<svg xmlns='http://www.w3.org/2000/svg' {attributes}>{body}</svg>");
    let encoded: String = source.bytes().map(|byte| if byte.is_ascii_alphanumeric() { (byte as char).to_string() } else { format!("%{byte:02X}") }).collect();
    format!("data:image/svg+xml,{encoded}")
}

#[test]
fn svg_picture_paints_exact_samples_at_its_natural_size() {
    let img = image(&format!("<image x='3' y='4' href='{QUAD}'/>"));
    assert_eq!([(3, 4), (4, 4), (3, 5), (4, 5)].map(|(x, y)| pixel(&img, x, y)), [RED, LIME, BLUE, WHITE]);
    assert_eq!(img.pixels.iter().filter(|&&color| color != 0).count(), 4);
    // Base64 with line breaks through the older attribute.
    let img = image("<image xlink:href='data:image/x-portable-pixmap;base64,UDMgMSAx\n IDI1NSAw IDAgMjU1' width='5' height='5'/>");
    assert_eq!([pixel(&img, 4, 4), pixel(&img, 5, 4)], [BLUE, 0]);
}

#[test]
fn svg_picture_keeps_its_ratio_within_the_viewport() {
    let wide = "data:image/x-portable-pixmap,P3 2 1 255 255 0 0 255 0 0";
    let rows = |ratio: &str| {
        let img = image(&format!("<image width='10' height='20' preserveAspectRatio='{ratio}' href='{wide}'/>"));
        let rows: Vec<usize> = (0..20).filter(|&y| pixel(&img, 5, y) == RED).collect();
        assert_eq!(pixel(&img, 10, 10), 0, "{ratio}");
        (rows.first().copied(), rows.len())
    };
    assert_eq!(rows(""), (Some(8), 4));
    assert_eq!(rows("xMidYMin meet"), (Some(0), 5));
    assert_eq!(rows("xMidYMax"), (Some(15), 5));
    assert_eq!(rows("none"), (Some(0), 20));
    assert_eq!(rows("xMidYMid slice"), (Some(0), 20));
    // One missing dimension follows the ratio.
    let img = image(&format!("<image width='12' href='{wide}'/>"));
    assert_eq!([pixel(&img, 11, 5), pixel(&img, 11, 6), pixel(&img, 12, 5)], [RED, 0, 0]);
    let img = image(&format!("<image style='height:4px' href='{wide}'/>"));
    assert_eq!([pixel(&img, 7, 3), pixel(&img, 8, 3), pixel(&img, 7, 4)], [RED, 0, 0]);
}

#[test]
fn svg_picture_enlarges_smoothly_or_with_visible_samples() {
    let pair = "data:image/x-portable-pixmap,P3 2 1 255 0 0 0 200 200 200";
    let draw = |style: &str| image(&format!("<g {style}><image width='40' height='20' href='{pair}'/></g>"));
    let img = draw("style='image-rendering:pixelated'");
    assert_eq!([0, 19, 20, 39].map(|x| pixel(&img, x, 10)), [0xff000000, 0xff000000, 0xffc8c8c8, 0xffc8c8c8]);
    assert_eq!(draw("image-rendering='optimizeSpeed'").pixels, img.pixels);
    let img = draw("");
    // Sample centers lie at 10 and 30. Colors in between are linear.
    for x in 0..40 {
        let position = ((x as f64 + 0.5 - 10.) / 20.).clamp(0., 1.);
        near(pixel(&img, x, 10), [200. * position, 200. * position, 200. * position, 255.], 1.);
    }
}

#[test]
fn svg_picture_reduces_by_area() {
    // Alternating columns average to gray at a quarter of the size.
    let samples: String = (0..64).map(|x| if x % 2 == 0 { " 0 0 0" } else { " 255 255 255" }).collect();
    let img = image(&format!("<image width='16' height='4' preserveAspectRatio='none' href='data:image/x-portable-pixmap,P3 64 1 255{samples}'/>"));
    for x in 0..16 {
        near(pixel(&img, x, 1), [127.5, 127.5, 127.5, 255.], 1.);
    }
    // Three samples over two pixels share the middle one.
    let img = image("<image width='2' height='1' preserveAspectRatio='none' href='data:image/x-portable-pixmap,P3 3 1 255 240 0 0 0 240 0 0 0 240'/>");
    near(pixel(&img, 0, 0), [160., 80., 0., 255.], 1.);
    near(pixel(&img, 1, 0), [0., 80., 160., 255.], 1.);
}

#[test]
fn svg_picture_follows_transforms_clips_and_opacity() {
    let img = image(&format!("<g transform='translate(20 0) rotate(90)' image-rendering='pixelated'><image width='20' height='20' href='{QUAD}'/></g>"));
    // The upper left sample turns to the upper right.
    assert_eq!([(15, 5), (15, 15), (5, 5), (5, 15)].map(|(x, y)| pixel(&img, x, y)), [RED, LIME, BLUE, WHITE]);
    let img = image(&format!("<clipPath id='c' clipPathUnits='objectBoundingBox'><rect width='.5' height='1'/></clipPath><image opacity='.5' clip-path='url(#c)' image-rendering='pixelated' width='20' height='20' href='{QUAD}'/>"));
    near(pixel(&img, 5, 5), [255., 0., 0., 127.5], 1.);
    assert_eq!(pixel(&img, 15, 5), 0);
    // Edges between device pixels are partly covered.
    let img = image(&format!("<image x='.5' width='10' height='10' image-rendering='pixelated' href='{QUAD}'/>"));
    assert_eq!([0, 10].map(|x| pixel(&img, x, 2) >> 24 > 100 && pixel(&img, x, 2) >> 24 < 156), [true; 2]);
    let hidden = image(&format!("<image visibility='hidden' width='10' height='10' href='{QUAD}'/>"));
    assert!(hidden.pixels.iter().all(|&color| color == 0));
}

#[test]
fn svg_picture_draws_vector_documents_at_device_resolution() {
    let circle = document("viewBox='0 0 2 2'", "<rect width='1' height='2' fill='red'/><rect x='1' width='1' height='2' fill='blue'/>");
    let img = image(&format!("<image width='20' height='20' href='{circle}'/>"));
    assert_eq!([0, 9, 10, 19, 20].map(|x| pixel(&img, x, 10)), [RED, RED, BLUE, BLUE, 0]);
    // Without a view box the content scales with the document.
    let small = document("width='4' height='2'", "<rect width='3' height='2' fill='lime'/>");
    let img = image(&format!("<g transform='scale(5)'><image href='{small}'/></g>"));
    assert_eq!([pixel(&img, 14, 9), pixel(&img, 15, 9), pixel(&img, 14, 10)], [LIME, 0, 0]);
    // Documents embed others up to a limit, without affecting the rest.
    let mut nested = document("width='10' height='10'", "<rect width='10' height='10' fill='red'/>");
    for level in 0..6 {
        let img = image(&format!("<rect x='30' width='10' height='10' fill='blue'/><image href='{nested}'/>"));
        assert_eq!([pixel(&img, 5, 5), pixel(&img, 35, 5)], [if level < 3 { RED } else { 0 }, BLUE], "{level}");
        nested = document("width='10' height='10'", &format!("<image href='{nested}'/>"));
    }
}

#[test]
fn svg_picture_that_is_broken_or_external_renders_nothing() {
    for href in ["", "data:image/png;base64,", "data:image/png;base64,AAAA", "data:image/x-portable-pixmap,P3 9 9 255 1", "data:text/html,x", "https://unrequested.invalid/a.png", "#r", "data:image/svg+xml,%3Csvg"] {
        let img = image(&format!("<rect id='r' x='20' width='5' height='5' fill='lime'/><image width='10' height='10' href='{href}'/>"));
        assert_eq!([pixel(&img, 5, 5), pixel(&img, 22, 2)], [0, LIME], "{href}");
    }
    let empty = image(&format!("<image width='0' height='10' href='{QUAD}'/><image/>"));
    assert!(empty.pixels.iter().all(|&color| color == 0));
    // A cancelled decode stops instead of skipping the picture.
    let calls = std::cell::Cell::new(0);
    let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'><image href='{QUAD}'/></svg>");
    let stop = |limit: usize| {
        calls.set(0);
        super::decode(source.as_bytes(), &|| { calls.set(calls.get() + 1); if calls.get() > limit { Err("stopped".into()) } else { Ok(()) } })
    };
    stop(usize::MAX).unwrap();
    for limit in 0..calls.get() {
        assert_eq!(stop(limit).unwrap_err(), "stopped", "{limit}");
    }
}

#[test]
fn svg_picture_accepts_sources_above_a_mebibyte() {
    // 700 by 700 samples as text take more than two mebibytes.
    let samples = " 255 0 0".repeat(700 * 700);
    let img = image(&format!("<image width='20' height='20' href='data:image/x-portable-pixmap,P3 700 700 255{samples}'/>"));
    assert_eq!([pixel(&img, 0, 0), pixel(&img, 19, 19), pixel(&img, 20, 19)], [RED, RED, 0]);
}

#[test]
fn svg_picture_documents_share_one_work_budget() {
    // Each copy covers 800 by 800 pixels many times. Alone it fits.
    let shapes = "<rect width='800' height='800' fill-opacity='.1'/>".repeat(8);
    let heavy = document("width='800' height='800'", &shapes);
    let source = |count: usize| {
        let copies = format!("<image href='{heavy}'/>").repeat(count);
        format!("<svg xmlns='http://www.w3.org/2000/svg' width='800' height='800'>{copies}</svg>")
    };
    super::decode(source(1).as_bytes(), &|| Ok(())).unwrap();
    assert!(super::decode(source(40).as_bytes(), &|| Ok(())).is_err_and(|error| error.contains("work limit")));
    // Broken pictures cost work as well.
    let broken = "<image href='data:image/png;base64,AAAA'/>".repeat(400);
    assert!(decode(&broken).is_err_and(|error| error.contains("work limit")));
}

#[test]
fn svg_picture_feeds_filters() {
    let filter = |primitive: &str| image(&format!("<filter id='f' x='0' y='0' width='1' height='1' color-interpolation-filters='sRGB'>{primitive}</filter><rect id='s' x='30' width='6' height='6' fill='lime'/><rect width='20' height='20' filter='url(#f)' fill='blue'/>"));
    let img = filter(&format!("<feImage image-rendering='pixelated' href='{QUAD}'/>"));
    assert_eq!([(5, 5), (15, 5), (5, 15), (15, 15), (25, 5)].map(|(x, y)| pixel(&img, x, y)), [RED, LIME, BLUE, WHITE, 0]);
    // The subregion positions a picture.
    let img = filter(&format!("<feImage x='10' y='0' width='4' height='4' image-rendering='pixelated' href='{QUAD}'/><feMerge><feMergeNode in='SourceGraphic'/><feMergeNode/></feMerge>"));
    assert_eq!([(9, 1), (10, 1), (13, 1), (14, 1)].map(|(x, y)| pixel(&img, x, y)), [BLUE, RED, LIME, BLUE]);
    // An element is drawn where it stands and then moved.
    let img = filter("<feImage href='#s' x='0' y='0' width='40' height='20'/><feOffset dx='-30' dy='2'/>");
    assert!(img.pixels[..6].iter().all(|&color| color == 0));
    let img = image("<g id='s'><rect width='6' height='6' fill='lime'/></g><filter id='f' filterUnits='userSpaceOnUse' x='0' y='0' width='40' height='20' color-interpolation-filters='sRGB'><feImage href='#s'/><feOffset dx='12' dy='2'/></filter><rect y='15' width='1' height='1' filter='url(#f)'/>");
    assert_eq!([pixel(&img, 12, 2), pixel(&img, 17, 7), pixel(&img, 18, 7), pixel(&img, 2, 2)], [LIME, LIME, 0, LIME]);
    // Missing, external and circular references are transparent.
    for href in ["#none", "https://unrequested.invalid/a.png", "#self"] {
        let img = image(&format!("<filter id='f'><feImage href='{href}'/></filter><rect id='self' width='20' height='20' filter='url(#f)'/>"));
        assert!(img.pixels.iter().all(|&color| color == 0), "{href}");
    }
}
