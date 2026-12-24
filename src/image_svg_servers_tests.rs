//! Patterns, markers and focal gradients. Expected pixels follow from the
//! authored tile, vertex and circle geometry.
use super::*;

const RED: u32 = 0xffff0000;
const BLUE: u32 = 0xff0000ff;
const BLACK: u32 = 0xff000000;

fn decode(body: &str) -> ImageResult<Bitmap> {
    super::decode(format!("<svg width='40' height='20'>{body}</svg>").as_bytes(), &|| Ok(()))
}
fn image(body: &str) -> Bitmap {
    decode(body).unwrap_or_else(|error| panic!("{error}: {body}"))
}
fn pixel(image: &Bitmap, x: usize, y: usize) -> u32 {
    image.pixels[y * image.width + x]
}
fn runs(line: impl Iterator<Item = u32>) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (at, _) in line.enumerate().filter(|&(_, color)| color == RED) {
        match out.last_mut() {
            Some(last) if last.1 == at => last.1 += 1,
            _ => out.push((at, at + 1)),
        }
    }
    out
}
fn row(image: &Bitmap, y: usize) -> Vec<(usize, usize)> {
    runs((0..image.width).map(|x| pixel(image, x, y)))
}
fn column(image: &Bitmap, x: usize) -> Vec<(usize, usize)> {
    runs((0..image.height).map(|y| pixel(image, x, y)))
}
const USER: &str = "patternUnits='userSpaceOnUse' width='10' height='10'";
const STRIPE: &str = "<rect width='5' height='10' fill='red'/>";
fn filled(attrs: &str, content: &str) -> Bitmap {
    image(&format!("<pattern id='p' {attrs}>{content}</pattern><rect width='40' height='20' fill='url(#p)'/>"))
}

#[test]
fn svg_servers_pattern_tiles_repeat_from_their_origin() {
    let img = filled(USER, STRIPE);
    assert_eq!(row(&img, 15), [(0, 5), (10, 15), (20, 25), (30, 35)]);
    assert_eq!(pixel(&img, 7, 7), 0);
    assert_eq!(row(&filled(&format!("x='3' {USER}"), STRIPE), 4), [(3, 8), (13, 18), (23, 28), (33, 38)]);
    // Content outside the tile is clipped and never spills into neighbors.
    assert_eq!(row(&filled(USER, "<rect x='6' width='30' height='10' fill='red'/>"), 4), [(6, 10), (16, 20), (26, 30), (36, 40)]);
}

#[test]
fn svg_servers_pattern_units_follow_the_object_box() {
    let shape = |attrs: &str, content: &str| {
        row(&image(&format!("<pattern id='p' {attrs}>{content}</pattern><rect x='4' width='20' height='20' fill='url(#p)'/>")), 9)
    };
    assert_eq!(shape("width='.5' height='1'", "<rect width='5' height='20' fill='red'/>"), [(4, 9), (14, 19)]);
    assert_eq!(shape("width='50%' height='100%' patternContentUnits='objectBoundingBox'", "<rect width='.25' height='1' fill='red'/>"), [(4, 9), (14, 19)]);
    assert_eq!(shape("width='.5' height='1' viewBox='0 0 2 4'", "<rect width='1' height='4' fill='red'/>"), [(4, 9), (14, 19)]);
}

#[test]
fn svg_servers_pattern_transforms_scale_and_turn_tiles() {
    assert_eq!(row(&filled(&format!("{USER} patternTransform='scale(2)'"), STRIPE), 9), [(0, 10), (20, 30)]);
    assert_eq!(column(&filled(&format!("{USER} patternTransform='rotate(90)'"), STRIPE), 9), [(0, 5), (10, 15)]);
    let source = format!("<svg width='40' height='20' viewBox='0 0 20 10'><pattern id='p' {USER}>{STRIPE}</pattern><rect width='20' height='10' fill='url(#p)'/></svg>");
    assert_eq!(row(&super::decode(source.as_bytes(), &|| Ok(())).unwrap(), 9), [(0, 10), (20, 30)]);
    // Tiles that do not end on device pixels leave no seams.
    let even = filled("patternUnits='userSpaceOnUse' width='2.6' height='3.3'", "<rect width='9' height='9' fill='red'/>");
    assert!(even.pixels.iter().all(|&p| p == RED));
}

#[test]
fn svg_servers_pattern_templates_and_paint_use() {
    let shared = format!("<pattern id='a' {USER}>{STRIPE}</pattern><pattern id='p' href='#a' x='3'/>");
    assert_eq!(row(&image(&format!("{shared}<rect width='40' height='20' fill='url(#p)'/>")), 9), [(3, 8), (13, 18), (23, 28), (33, 38)]);
    let stroke = image(&format!("<pattern id='p' {USER}>{STRIPE}</pattern><path d='M0 10H40' stroke='url(#p)' stroke-width='6'/>"));
    assert_eq!((row(&stroke, 10), row(&stroke, 4)), (vec![(0, 5), (10, 15), (20, 25), (30, 35)], vec![]));
    let faded = image(&format!("<pattern id='p' {USER}>{STRIPE}</pattern><rect width='40' height='20' fill='url(#p)' fill-opacity='.5'/>"));
    assert_eq!((pixel(&faded, 2, 2), pixel(&faded, 7, 2)), (0x80ff0000, 0));
    // Content inherits from the pattern's own ancestors.
    let style = image(&format!("<g fill='red'><pattern id='p' {USER}><rect width='5' height='10'/></pattern></g><rect width='40' height='20' fill='url(#p)'/>"));
    assert_eq!(row(&style, 9)[0], (0, 5));
    let nested = image(&format!("<pattern id='in' {USER}>{STRIPE}</pattern><pattern id='p' patternUnits='userSpaceOnUse' width='20' height='20'><rect width='20' height='20' fill='url(#in)'/></pattern><rect width='40' height='20' fill='url(#p)'/>"));
    assert_eq!(row(&nested, 9), [(0, 5), (10, 15), (20, 25), (30, 35)]);
}

#[test]
fn svg_servers_empty_and_circular_patterns_paint_nothing() {
    for (attrs, content) in [(USER, ""), ("patternUnits='userSpaceOnUse' width='0' height='10'", STRIPE), ("", STRIPE), (USER, "<rect width='5' height='5' fill='url(#p)'/>")] {
        assert!(filled(attrs, content).pixels.iter().all(|&p| p == 0), "{attrs} {content}");
    }
    let looped = image(&format!("<pattern id='a' href='#p' {USER}/><pattern id='p' href='#a'/><rect width='40' height='20' fill='url(#p)'/>"));
    assert!(looped.pixels.iter().all(|&p| p == 0));
    let error = decode("<pattern id='p' href='https://unrequested.invalid/a#b'/><rect width='4' height='4' fill='url(#p)'/>").unwrap_err();
    assert!(error.contains("external"), "{error}");
}

const BOX: &str = "<marker id='m' markerUnits='userSpaceOnUse' markerWidth='8' markerHeight='8' refX='4' refY='4' orient='auto'><rect width='8' height='8' fill='red'/></marker>";
/// Paints only the half in front of the vertex.
const FRONT: &str = "<marker id='m' markerUnits='userSpaceOnUse' markerWidth='8' markerHeight='8' refX='4' refY='4' orient='auto-start-reverse'><rect x='4' width='4' height='8' fill='red'/></marker>";

#[test]
fn svg_servers_markers_sit_on_path_ends_and_scale_with_the_stroke() {
    let line = "<path d='M10 10H30' stroke='black' stroke-width='2' fill='none'";
    let end = image(&format!("{BOX}{line} marker-end='url(#m)'/>"));
    assert_eq!((row(&end, 7), column(&end, 32), pixel(&end, 12, 10)), (vec![(26, 34)], vec![(6, 14)], BLACK));
    let both = image(&format!("{BOX}<g style='marker:url(#m)'>{line}/></g>"));
    assert_eq!(row(&both, 7), [(6, 14), (26, 34)]);
    let scaled = image(&format!("<marker id='m' markerWidth='4' markerHeight='4' refX='2' refY='2'><rect width='4' height='4' fill='red'/></marker>{line} marker-end='url(#m)'/>"));
    assert_eq!(row(&scaled, 7), [(26, 34)]);
    let fitted = image(&format!("<marker id='m' markerUnits='userSpaceOnUse' markerWidth='8' markerHeight='8' viewBox='0 0 2 2' refX='center' refY='1'><rect width='2' height='2' fill='red'/></marker>{line} marker-end='url(#m)'/>"));
    assert_eq!(row(&fitted, 7), [(26, 34)]);
}

#[test]
fn svg_servers_markers_turn_with_the_path() {
    let front = |shape: &str| image(&format!("{FRONT}{shape}"));
    let down = front("<path d='M10 2V10' marker-end='url(#m)'/>");
    assert_eq!((column(&down, 8), row(&down, 12)), (vec![(10, 14)], vec![(6, 14)]));
    let start = front("<path d='M20 10H40' marker-start='url(#m)'/>");
    assert_eq!(row(&start, 8), [(16, 20)]);
    let plain = image(&format!("{}<path d='M20 10H40' marker-start='url(#m)'/>", FRONT.replace("auto-start-reverse", "auto")));
    assert_eq!(row(&plain, 8), [(20, 24)]);
    for angle in ["90", "90deg", ".25turn", "100grad"] {
        let fixed = image(&format!("{}<path d='M20 10H40' marker-start='url(#m)'/>", FRONT.replace("auto-start-reverse", angle)));
        assert_eq!(column(&fixed, 18), [(10, 14)], "{angle}");
    }
    // The tangent at the end of a quarter circle is vertical.
    let arc = front("<path d='M10 2A8 8 0 0 1 18 10' fill='none' marker-end='url(#m)'/>");
    assert_eq!(row(&arc, 12), [(14, 22)]);
    let curve = front("<path d='M2 10C10 10 18 4 18 10' fill='none' marker-end='url(#m)'/>");
    assert_eq!(row(&curve, 12), [(14, 22)]);
}

#[test]
fn svg_servers_mid_markers_bisect_corners_and_close_shapes() {
    let corner = image(&format!("{FRONT}<polyline points='4,4 20,4 20,19' fill='none' marker-mid='url(#m)'/>"));
    // Right then down averages to 45 degrees.
    assert_eq!((pixel(&corner, 21, 6), pixel(&corner, 18, 2), pixel(&corner, 4, 4)), (RED, 0, 0));
    let polygon = image(&format!("{BOX}<polygon points='10,5 30,5 30,15 10,15' fill='none' marker-end='url(#m)'/>"));
    assert_eq!((pixel(&polygon, 10, 5), pixel(&polygon, 10, 15)), (RED, 0));
    let line = image(&format!("{BOX}<line x1='10' y1='10' x2='30' y2='10' marker-end='url(#m)'/><rect x='5' y='5' width='4' height='4' fill='none' marker-start='url(#m)'/>"));
    assert_eq!(row(&line, 7), [(26, 34)]);
}

#[test]
fn svg_servers_marker_overflow_order_and_missing_references() {
    let wide = |overflow: &str| {
        let marker = format!("<marker id='m' {overflow} markerUnits='userSpaceOnUse' markerWidth='4' markerHeight='4'><rect x='-4' width='20' height='4' fill='red'/></marker>");
        row(&image(&format!("<rect width='40' height='20' fill='blue'/>{marker}<path d='M10 10H12' marker-start='url(#m)'/>")), 11)
    };
    assert_eq!(wide(""), [(10, 14)]);
    assert_eq!(wide("overflow='visible'"), [(6, 26)]);
    let order = |order: &str| {
        let img = image(&format!("{BOX}<path d='M10 10H30' stroke='blue' stroke-width='4' paint-order='{order}' marker-end='url(#m)'/>"));
        pixel(&img, 28, 10)
    };
    assert_eq!([order("normal"), order("stroke"), order("markers"), order("fill markers")], [RED, RED, BLUE, BLUE]);
    let missing = image("<path d='M10 10H30' stroke='red' stroke-width='2' marker-end='url(#none)' marker-mid='bogus'/>");
    assert_eq!(row(&missing, 10), [(10, 30)]);
    let looped = image("<marker id='m' markerUnits='userSpaceOnUse' markerWidth='8' markerHeight='8'><path d='M0 4H8' stroke='red' stroke-width='4' marker-end='url(#m)'/></marker><path d='M10 6H30' marker-start='url(#m)'/>");
    assert_eq!(row(&looped, 10), [(10, 18)]);
    let error = decode("<path d='M0 0H4' marker-end='url(https://unrequested.invalid/a#b)'/>").unwrap_err();
    assert!(error.contains("external"), "{error}");
}

#[test]
fn svg_servers_markers_repeat_within_the_work_budget() {
    let points: String = (0..1000).map(|n| format!("{},{} ", n % 40, n % 20)).collect();
    let img = image(&format!("{BOX}<polyline points='{points}' fill='none' marker-mid='url(#m)'/>"));
    assert_eq!((pixel(&img, 10, 10), pixel(&img, 30, 10), pixel(&img, 20, 10)), (RED, RED, 0));
}

#[test]
fn svg_servers_focal_radius_paints_between_two_circles() {
    let ramp = |attrs: &str| {
        image(&format!("<radialGradient id='g' gradientUnits='userSpaceOnUse' cx='20' cy='10' r='10' {attrs}><stop offset='.5' stop-color='red'/><stop offset='.5' stop-color='blue'/></radialGradient><rect width='40' height='20' fill='url(#g)'/>"))
    };
    // Halfway from radius 0 to 10 is 5, and from 6 to 10 is 8.
    assert_eq!(row(&ramp(""), 9), [(15, 25)]);
    assert_eq!(row(&ramp("fr='6'"), 9), [(12, 28)]);
    let moved = ramp("fr='2' fx='16'");
    assert_eq!((pixel(&moved, 16, 10), pixel(&moved, 28, 10)), (RED, BLUE));
}

#[test]
fn svg_servers_context_paint_takes_the_colors_of_the_host() {
    let marker = |content: &str, host: &str| {
        image(&format!("<marker id='m' markerUnits='userSpaceOnUse' markerWidth='10' markerHeight='10' refX='5' refY='5'>{content}</marker>\
            <g fill='blue'><path d='M10 10H30' stroke-width='2' marker-end='url(#m)' {host}/></g>"))
    };
    let square = |paint: &str| format!("<rect width='10' height='10' {paint}/>");
    let at = |img: &Bitmap| pixel(img, 28, 7);
    assert_eq!(at(&marker(&square("fill='context-stroke'"), "stroke='red'")), RED);
    assert_eq!(at(&marker(&square("fill='context-fill'"), "stroke='red'")), BLUE);
    assert_eq!(at(&marker(&square("fill='none' stroke='context-stroke' stroke-width='9'"), "stroke='red'")), RED);
    assert_eq!(at(&marker(&square("fill='context-stroke'"), "color='red' stroke='currentColor'")), RED);
    assert_eq!(at(&marker(&square("fill='context-stroke'"), "")), 0, "a missing stroke paints nothing");
    // Inherited inside the marker, and through a nested reuse.
    assert_eq!(at(&marker(&format!("<g fill='context-stroke'><g>{}</g></g>", square("")), "stroke='red'")), RED);
    assert_eq!(at(&marker(&format!("<defs><g id='s'>{}</g></defs><use href='#s' fill='context-stroke'/>", square("fill='context-fill'")), "stroke='red'")), RED);
    // Outside of a marker or a reused element there is no context.
    let alone = image("<rect width='40' height='20' fill='context-fill' stroke='context-stroke'/>");
    assert!(alone.pixels.iter().all(|&p| p == 0));
    let reused = image("<defs><rect id='r' width='40' height='20' fill='context-fill'/></defs><use href='#r' fill='red'/>");
    assert!(reused.pixels.iter().all(|&p| p == RED));
}

#[test]
fn svg_servers_context_gradients_keep_the_box_of_the_host() {
    // The host box spans x 10 to 30 with a hard stop at x 20.
    let ramp = "<linearGradient id='g'><stop offset='.5' stop-color='red'/><stop offset='.5' stop-color='blue'/></linearGradient>";
    for group in ["", "opacity='.999'", "clip-path='url(#c)'", "filter='opacity(1)'"] {
        let img = image(&format!("{ramp}<clipPath id='c'><rect width='90' height='90'/></clipPath>\
            <marker id='m' markerUnits='userSpaceOnUse' markerWidth='16' markerHeight='16' refX='8' refY='8'><g {group}><rect width='16' height='16' fill='context-fill'/></g></marker>\
            <path d='M10 5H30V15H10Z' fill='url(#g)' marker-start='url(#m)' marker-mid='none' marker-end='none'/><path d='M15 10' marker-start='url(#m)'/>"));
        assert_eq!(pixel(&img, 4, 10), RED, "{group}");
        let wide = image(&format!("{ramp}<clipPath id='c'><rect width='90' height='90'/></clipPath>\
            <defs><g id='s'><rect x='10' width='20' height='20' {group} fill='context-fill'/></g></defs><use href='#s' fill='url(#g)'/>"));
        assert_eq!((pixel(&wide, 12, 10), pixel(&wide, 28, 10)), (RED, BLUE), "{group}");
    }
}
