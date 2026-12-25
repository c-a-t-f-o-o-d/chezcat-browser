//! Drawings shared by the tests of image files and of drawings in a page. The
//! font size is 10 and the viewport is 40 by 20.
const R: u32 = 0xffff0000;
const N: u32 = 0;

/// A value of clip-path for a red square of 20 by 20, and the colors at some
/// points.
pub(super) type Clip = (&'static str, &'static [(usize, usize, u32)]);

pub(super) const SHAPES: &[Clip] = &[
    // Circles and ellipses.
    ("circle()", &[(10, 10, R), (10, 1, R), (1, 1, N), (18, 18, N)]),
    ("circle(5px)", &[(10, 10, R), (6, 10, R), (3, 10, N), (10, 4, N)]),
    ("CIRCLE( .5em AT 50% )", &[(10, 10, R), (6, 10, R), (3, 10, N)]),
    ("circle(calc(10% + 3px))", &[(10, 10, R), (6, 10, R), (3, 10, N)]),
    ("circle(farthest-side at left top)", &[(18, 1, R), (18, 18, N)]),
    ("circle(closest-corner at 5px 5px)", &[(5, 10, R), (5, 13, N), (0, 0, R)]),
    ("circle(farthest-corner at 0 0)", &[(18, 18, R)]),
    ("circle(5px at right 5px bottom 25%)", &[(15, 15, R), (5, 5, N), (15, 8, N)]),
    ("circle(5px at bottom)", &[(10, 18, R), (10, 10, N), (3, 18, N)]),
    ("circle(5px at top left)", &[(1, 1, R), (10, 1, N)]),
    ("circle(5px at center left)", &[(1, 10, R), (10, 10, N)]),
    ("circle(0)", &[(10, 10, N)]),
    ("ellipse(10px 4px)", &[(2, 10, R), (10, 7, R), (10, 4, N)]),
    ("ellipse(closest-side farthest-side at 5px 5px)", &[(5, 18, R), (11, 5, N)]),
    ("ellipse(farthest-corner at 0 0)", &[(18, 18, R)]),
    ("ellipse(5px)", &[(6, 10, R), (3, 10, N)]),
    // Rectangles.
    ("inset(5px)", &[(6, 6, R), (4, 10, N), (16, 10, N), (10, 16, N)]),
    ("inset(0 10px 5px)", &[(10, 1, N), (9, 1, N)]),
    ("inset(0 10px 5px 0)", &[(8, 1, R), (11, 1, N), (8, 16, N)]),
    ("inset(75% 0 50% 0)", &[(10, 10, N), (10, 12, N)]),
    ("inset(-5px 25%)", &[(6, 0, R), (4, 10, N), (16, 10, N)]),
    ("inset(0 round 10px 0 0 0)", &[(1, 1, N), (18, 1, R), (18, 18, R), (1, 18, R)]),
    ("inset(0 round 0 0 10px)", &[(1, 1, R), (18, 1, R), (18, 18, N), (1, 18, R)]),
    ("inset(0 round 20px 0 0 0/4px)", &[(1, 1, N), (18, 1, R), (1, 5, R)]),
    ("inset(0 round 30px)", &[(1, 1, N), (10, 1, R), (18, 18, N)]),
    ("rect(5px 15px 15px 5px)", &[(6, 6, R), (4, 6, N), (16, 6, N)]),
    ("rect(auto 50% auto auto round 5px)", &[(8, 10, R), (11, 10, N), (0, 0, N), (5, 1, R)]),
    ("rect(10px 0 0 20px)", &[(10, 5, N), (10, 12, N)]),
    ("xywh(5px 5px 50% 10px)", &[(6, 6, R), (14, 14, R), (4, 6, N), (6, 16, N)]),
    ("xywh(0 0 100% 100% round 10px)", &[(1, 1, N), (10, 1, R)]),
    // Polygons.
    ("polygon(0 0, 20px 0, 0 20px)", &[(3, 3, R), (17, 17, N)]),
    ("polygon(evenodd,0 0,100% 0,100% 100%,0 100%,0 0,5px 5px,15px 5px,15px 15px,5px 15px,5px 5px)", &[(10, 10, N), (2, 10, R)]),
    ("polygon(0 0,100% 0,100% 100%,0 100%,0 0,5px 5px,15px 5px,15px 15px,5px 15px,5px 5px)", &[(10, 10, R), (2, 10, R)]),
    ("polygon(round 8px, 0 0, 20px 0, 20px 20px, 0 20px)", &[(1, 1, N), (10, 1, R), (18, 18, N)]),
    ("polygon(nonzero round 50px, 0 0, 20px 0, 20px 20px, 0 20px)", &[(2, 2, N), (10, 1, R), (1, 10, R)]),
    ("polygon(round 4px, 0 0, 20px 0, 20px 20px, 10px 20px, 10px 10px, 0 10px)", &[(9, 10, R), (6, 14, N), (15, 15, R), (3, 3, R)]),
    ("polygon(0 0)", &[(0, 0, N)]),
    // Paths.
    ("path(\"M0 0H10V20H0Z\")", &[(5, 5, R), (15, 5, N)]),
    ("path( evenodd , \"M0 0H20V20H0ZM5 5H15V15H5Z\" )", &[(10, 10, N), (2, 10, R)]),
    ("path(nonzero,\"M0 0H20V20H0ZM5 5H15V15H5Z\")", &[(10, 10, R)]),
    ("shape(from 0 0, hline to 10px, vline to 100%, hline by -10px, close)", &[(5, 5, R), (15, 5, N)]),
    ("shape(from left top, hline to center, vline to bottom, line to left bottom)", &[(5, 5, R), (15, 5, N)]),
    ("shape(evenodd from 0 0, line by 100% 0, line by 0 100%, hline to x-start, close, move to 5px 5px, hline to 15px, vline to 15px, hline to 5px)",
        &[(10, 10, N), (2, 10, R)]),
    ("shape(from 0 10px, arc to 20px 10px of 10px cw, close)", &[(10, 3, R), (10, 15, N)]),
    ("shape(from 0 10px, arc to 20px 10px of 50%, close)", &[(10, 3, N), (10, 15, R)]),
    ("shape(from 10px 0, arc by -10px 10px cw of 10px large, close)", &[(15, 15, R), (3, 3, N)]),
    ("shape(from 10px 0, arc by -10px 10px small of 10px 10px cw rotate 90deg, close)", &[(6, 6, R), (12, 12, N), (3, 3, N)]),
    ("shape(from 0 20px, curve to 20px 20px with 10px -20px, close)", &[(10, 3, R), (2, 3, N)]),
    ("shape(from 0 20px, curve by 20px 0 with -10px -40px from end, close)", &[(10, 3, R), (2, 3, N)]),
    ("shape(from 0 20px, curve by 20px 0 with 10px -20px from origin, close)", &[(10, 3, R), (2, 3, N)]),
    ("shape(from 0 20px, curve to right bottom with 0 -5px/0 -25px from end, close)", &[(10, 4, R), (3, 1, N)]),
    ("shape(from 0 10px, curve by 10px 0 with 5px -20px, smooth by 10px 0, vline to 20px, hline to 0, close)",
        &[(5, 3, R), (15, 12, N), (5, 15, R)]),
    ("shape(from 0 10px, smooth to 20px 10px with 20px -20px, close)", &[(15, 5, R), (3, 3, N), (10, 15, N)]),
    // Comments.
    ("circle(/* the radius */5px)", &[(10, 10, R), (3, 10, N)]),
    ("none", &[(1, 1, R), (18, 18, R)]),
];

/// Values that are errors.
pub(super) const INVALID: &[&str] = &[
    "circle(-5px)", "circle(5)", "circle(5px 5px)", "circle(5px at)", "circle(5px at left 10px top)", "circle(5px at top 10px)", "circle(5px at left right)",
    "circle(5px at 10px 10px 10px)", "circle(at 0 0 5px)", "ellipse(5%)", "ellipse(5px -5px)", "ellipse(5px 5px 5px)", "ellipse(closest-corner 5px)",
    "inset()", "inset(5px 5px 5px 5px 5px)", "inset(5px round)", "inset(5px round -5px)", "inset(5px, 5px)", "inset(auto)", "inset(0 round 5px /)",
    "rect(5px 5px 5px)", "rect(5px, 5px, 5px, 5px)", "xywh(0 0 -5px 5px)", "xywh(0 0 5px)", "polygon()", "polygon(evenodd)", "polygon(0 0,)",
    "polygon(0 0 0, 5px 5px)", "polygon(round 5%, 0 0, 5px 5px)", "polygon(round -5px, 0 0)", "path()", "path(\"\")", "path(M0 0H5)", "path(\"M0 0H\")",
    "path(\"H5\")", "path(wrong, \"M0 0H5\")", "path(\"M0 0H5\", nonzero)", "shape(from 0 0)", "shape(from 0, )", "shape(hline to 5px)",
    "shape(from 0 0, jump to 5px 5px)", "shape(from 0 0, line 5px 5px)", "shape(from 0 0, line by left top)", "shape(from 0 0, arc to 5px 5px)",
    "shape(from 0 0, arc to 5px 5px of 5px cw ccw)", "shape(from 0 0, hline by center)", "shape(from 0 0, hline to top)", "shape(from 0 0, curve to 5px 5px)",
    "shape(from 0 0, curve by 5px 5px with center)", "shape(from 0 0, curve to 5px 5px with center from start)", "shape(from 0 0, close close)",
    "fill-box fill-box", "circle() circle()", "circle() none", "url(#a) fill-box", "wrong-box", "circle", "blob(5px)", "circle() fill-box view-box",
];

/// Whole drawings.
pub(super) const DRAWINGS: &[Clip] = &[
    // The end of the value closes its functions.
    ("<rect width='20' height='20' fill='red' clip-path='inset(calc(2px + 3px'/>", &[(6, 6, R), (4, 10, N)]),
    // The box around the fill, the stroke or the viewport.
    ("<rect x='5' y='5' width='10' height='10' fill='red' stroke='red' stroke-width='4' clip-path='fill-box'/>", &[(6, 6, R), (4, 10, N), (15, 10, N)]),
    ("<rect x='5' y='5' width='10' height='10' fill='red' stroke='red' stroke-width='4' clip-path='stroke-box'/>", &[(4, 10, R), (16, 10, R)]),
    ("<rect x='5' y='5' width='10' height='10' fill='red' stroke='red' stroke-width='4' clip-path='inset(2px)'/>", &[(6, 6, R), (4, 10, N), (15, 10, N)]),
    ("<rect x='5' y='5' width='10' height='10' fill='red' stroke='red' stroke-width='4' clip-path='padding-box inset(2px)'/>", &[(8, 8, R), (6, 10, N)]),
    ("<rect x='10' width='30' height='20' fill='red' clip-path='inset(0 50% 0 0)view-box'/>", &[(15, 5, R), (22, 5, N)]),
    ("<rect x='10' width='30' height='20' fill='red' clip-path='view-box'/>", &[(15, 5, R), (39, 19, R)]),
    ("<svg viewBox='0 0 4 2'><rect x='1' width='3' height='2' fill='red' clip-path='inset(0 50% 0 0) view-box'/></svg>", &[(15, 5, R), (22, 5, N)]),
    ("<svg width='20' height='20'><rect width='40' height='20' fill='red' clip-path='inset(0 50% 0 0) view-box'/></svg>", &[(8, 5, R), (12, 5, N)]),
    // A part has the size of its box, wherever the box is.
    ("<rect x='20' width='20' height='20' fill='red' clip-path='circle(25%)'/>", &[(30, 10, R), (26, 10, R), (23, 10, N)]),
    ("<rect width='40' height='20' fill='red' clip-path='circle(25%)'/>", &[(20, 10, R), (13, 10, R), (11, 10, N)]),
    ("<rect width='40' height='20' fill='red' clip-path='ellipse()'/>", &[(2, 10, R), (2, 2, N), (20, 1, R)]),
    ("<g clip-path='inset(0 25% 0 0)'><rect width='10' height='20' fill='red'/><rect x='10' width='10' height='20' fill='red'/></g>", &[(14, 5, R), (16, 5, N)]),
    ("<g transform='scale(2)'><rect width='10' height='10' fill='red' clip-path='inset(0 5px 0 0)'/></g>", &[(9, 5, R), (11, 5, N)]),
    ("<use href='#r' clip-path='inset(0 5px 0 0)'/><defs><rect id='r' width='20' height='20' fill='red'/></defs>", &[(14, 5, R), (16, 5, N)]),
    ("<g fill='red' clip-path='circle()'/>", &[(5, 5, N)]),
    // An element without an area still has a box around its stroke.
    ("<path d='M0 10H20' stroke='red' stroke-width='10' clip-path='inset(0 10px 0 0)'/>", &[(5, 10, R), (12, 10, N)]),
    ("<path d='M0 10H20' stroke='red' stroke-width='10' clip-path='fill-box'/>", &[(5, 10, N)]),
    // Shapes inside of clip paths and masks.
    ("<clipPath id='c' clip-path='inset(0 10px 0 0) view-box'><rect width='40' height='20'/></clipPath><rect width='40' height='20' fill='red' clip-path='url(#c)'/>", &[(28, 5, R), (32, 5, N)]),
    ("<clipPath id='c'><rect width='20' height='20' clip-path='circle(5px)'/></clipPath><rect width='40' height='20' fill='red' clip-path='url(#c)'/>", &[(10, 10, R), (3, 10, N)]),
    ("<mask id='m'><rect width='20' height='20' fill='#fff' clip-path='circle(5px)'/></mask><rect width='40' height='20' fill='red' mask='url(#m)'/>", &[(10, 10, R), (3, 10, N)]),
    ("<g style='clip-path:circle(5px)'><rect width='20' height='20' fill='red' style='clip-path:inherit'/></g>", &[(10, 10, R), (3, 10, N)]),
    ("<style>rect{clip-path:var(--shape)}</style><rect width='20' height='20' fill='red' style='--shape:circle(var(--r));--r:5px'/>", &[(10, 10, R), (3, 10, N)]),
];

/// Values of mask properties for a red area of 40 by 20. The mask `a` shows
/// the pixels 0 to 10, and `b` those from 5 to 15.
pub(super) const MASKS: &[Clip] = &[
    ("mask:url(#a),url(#b)", &[(2, 5, R), (7, 5, R), (12, 5, R), (18, 5, N)]),
    ("mask:url(#a) subtract, url(#b)", &[(2, 5, R), (7, 5, N), (12, 5, N), (18, 5, N)]),
    ("mask:url(#b) subtract, url(#a)", &[(2, 5, N), (7, 5, N), (12, 5, R), (18, 5, N)]),
    ("mask:intersect url(#a), url(#b)", &[(2, 5, N), (7, 5, R), (12, 5, N), (18, 5, N)]),
    ("mask:url(#a) exclude, url(#b)", &[(2, 5, R), (7, 5, N), (12, 5, R), (18, 5, N)]),
    ("mask-image:url(#a),url(#b);mask-composite:INTERSECT", &[(2, 5, N), (7, 5, R), (12, 5, N)]),
    // The last operator has no layer below it.
    ("mask:url(#a),url(#b) subtract", &[(2, 5, R), (7, 5, R), (12, 5, R), (18, 5, N)]),
    ("mask:url(#a) subtract", &[(2, 5, R), (12, 5, N)]),
    // All layers below come first: b and c together, then a without them.
    ("mask-image:url(#b),url(#a),url(#a);mask-composite:subtract,add", &[(2, 5, N), (7, 5, N), (12, 5, R)]),
    ("mask-image:url(#a),url(#b),url(#b);mask-composite:exclude,subtract", &[(2, 5, R), (7, 5, R), (12, 5, N)]),
    // The shorthand resets the other properties.
    ("mask-composite:intersect;mask:url(#a),url(#b)", &[(2, 5, R), (12, 5, R)]),
    ("mask:url(#a),url(#b);mask-composite:intersect", &[(2, 5, N), (7, 5, R)]),
    // A layer without an image or with a missing one is transparent.
    ("mask-image:none,url(#a)", &[(2, 5, R), (12, 5, N)]),
    ("mask-image:none,none", &[(2, 5, N)]),
    ("mask:none", &[(2, 5, R), (30, 5, R)]),
    ("mask:intersect", &[(2, 5, R), (30, 5, R)]),
    ("mask-image:url(#none),url(#a)", &[(2, 5, R), (12, 5, N)]),
    ("mask-image:url(#none),url(#a);mask-composite:intersect", &[(2, 5, N)]),
    // Each layer has its mode, and a short list repeats. All of d is dark.
    ("mask-image:url(#d);mask-mode:alpha", &[(2, 5, R)]),
    ("mask-image:url(#d),url(#b);mask-mode:alpha,luminance", &[(2, 5, R), (30, 5, R)]),
    ("mask-image:url(#d),url(#b);mask-mode:luminance", &[(2, 5, N), (7, 5, R)]),
    ("mask:luminance url(#d), url(#b)", &[(2, 5, N), (7, 5, R)]),
    // Positions, sizes, repetition and boxes have no effect on a mask element.
    ("mask:url(#a) no-repeat center/cover", &[(2, 5, R), (7, 5, R), (12, 5, N)]),
    ("mask:left 5px top 5px / 10px auto url(#a) repeat-x border-box no-clip alpha add", &[(2, 5, R), (7, 5, R), (12, 5, N)]),
    ("mask:url(#a);mask-position:right;mask-size:5px;mask-repeat:space round;mask-origin:fill-box;mask-clip:no-clip", &[(2, 5, R), (12, 5, N)]),
    // An error leaves the value before it.
    ("mask:url(#a);mask:url(#b) url(#b)", &[(2, 5, R), (12, 5, N)]),
    ("mask:url(#a);mask:url(#b),", &[(2, 5, R), (12, 5, N)]),
    ("mask:url(#a);mask:url(#b) add add", &[(2, 5, R), (12, 5, N)]),
    ("mask:url(#a);mask:left left url(#b)", &[(2, 5, R), (12, 5, N)]),
    ("mask:url(#a);mask:url(#b) / cover", &[(2, 5, R), (12, 5, N)]),
    ("mask:url(#a);mask:url(#b) fill-box fill-box fill-box", &[(2, 5, R), (12, 5, N)]),
    ("mask:url(#a),url(#b);mask-composite:intersect;mask-composite:wrong", &[(2, 5, N), (7, 5, R)]),
];

pub(super) const LAYERS: &str = "<mask id='a' style='mask-type:alpha'><rect width='10' height='20'/></mask><mask id='b'><rect x='5' width='10' height='20' fill='#fff'/></mask>\
    <mask id='d'><rect width='40' height='20'/></mask>";

/// The body of each drawing and its points.
pub(super) fn all() -> Vec<(String, &'static [(usize, usize, u32)])> {
    let shapes = SHAPES.iter().map(|(value, points)| (format!("<rect width='20' height='20' fill='red' style='clip-path:{value}'/>"), *points));
    let attributes = SHAPES.iter().filter(|(value, _)| !value.contains("/*")).map(|(value, points)| (format!("<rect width='20' height='20' fill='red' clip-path='{value}'/>"), *points));
    let invalid = INVALID.iter().map(|value| (format!("<rect width='20' height='20' fill='red' style='clip-path:inset(5px);clip-path:{value}'/>"), &[(6, 6, R), (4, 10, N)][..]));
    let masks = MASKS.iter().map(|(value, points)| (format!("{LAYERS}<rect width='40' height='20' fill='red' style='{value}'/>"), *points));
    shapes.chain(attributes).chain(invalid).chain(DRAWINGS.iter().map(|(body, points)| (body.to_string(), *points))).chain(masks).collect()
}
