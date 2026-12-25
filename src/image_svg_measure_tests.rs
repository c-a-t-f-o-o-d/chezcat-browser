//! Geometry that scripts ask for, against values that follow from the markup.
use super::*;

const VIEW: (usize, usize) = (200, 100);

/// A source of a page whose elements are numbered in document order.
fn source(text: &str) -> DrawnSource {
    let source = format!("<svg xmlns='http://www.w3.org/2000/svg' {}", text.trim_start());
    let mut left = MAX_WORK;
    let check = || Ok(());
    let mut work = Work { left, since_check: 0, segments: 0, clips: 0, layers: 0, filtered: 0, scissor: Rect::default(), damage: Rect::default(), parent: None, check: &check };
    let nodes = parse_xml(&source, false, &mut work).unwrap();
    left = nodes.iter().filter(|node| node.name != "#text").count();
    let document = crate::html::parse(&format!("<html><body>{source}</body></html>"));
    let computed = crate::css::compute_with_environment_and_properties(&document, &HashMap::new(), None, None);
    let root = (0..document.nodes.len()).find(|&at| document.nodes[at].namespace == crate::html::Namespace::Svg).unwrap();
    let drawn = crate::app::page_presentation::drawn_source(&document, root, &computed.computed_properties, None).unwrap();
    assert_eq!(drawn.elements.len(), left);
    drawn
}
fn view() -> View { View { size: VIEW, zoom: 1., fonts: None } }
fn node(source: &DrawnSource, at: usize) -> usize { source.elements[at].node }
fn place(text: &str, at: usize) -> PlacedElement {
    let source = source(text);
    let node = node(&source, at);
    let one = placed_elements(&source, &view(), None, Some(node), &|| Ok(())).unwrap();
    let all = placed_elements(&source, &view(), None, None, &|| Ok(())).unwrap();
    // One element and all elements give the same answer.
    assert_eq!(one.as_slice(), &all.iter().filter(|place| place.node == node).copied().collect::<Vec<_>>());
    one[0]
}
fn boxed(text: &str, at: usize, parts: BoxParts) -> Option<[f64; 4]> {
    let source = source(text);
    let node = node(&source, at);
    element_box(&source, &view(), None, node, parts, &|| Ok(())).unwrap()
}
fn outline(text: &str, at: usize, stroke: bool) -> ShapeOutline {
    let source = source(text);
    let node = node(&source, at);
    element_shape(&source, &view(), None, node, stroke, &|| Ok(())).unwrap().expect(text)
}
fn close<const N: usize>(found: [f64; N], expected: [f64; N], text: &str) {
    assert!(found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 0.01), "{found:?} {expected:?}: {text}");
}

#[test]
fn svg_matrices_lead_to_the_viewport_and_to_the_drawing() {
    let nested = "viewBox='0 0 100 50'><g transform='translate(10 5)'><svg x='4' y='2' width='20' height='20' viewBox='0 0 10 10'>
        <rect transform='rotate(90)' width='2' height='1'/></svg><circle r='3' transform='scale(2)'/></g></svg>";
    // Two pixels for each unit.
    close(place(nested, 0).near, [2., 0., 0., 2., 0., 0.], "root");
    close(place(nested, 1).near, [2., 0., 0., 2., 20., 10.], "group");
    // The coordinates inside of a viewport, seen from the one around it.
    close(place(nested, 2).near, [4., 0., 0., 4., 28., 14.], "viewport");
    close(place(nested, 3).near, [0., 2., -2., 0., 4., 2.], "inside");
    close(place(nested, 3).far, [0., 4., -4., 0., 28., 14.], "far");
    close(place(nested, 4).near, [4., 0., 0., 4., 20., 10.], "circle");
    // Definitions and hidden elements have a place too.
    let hidden = "><defs><path transform='translate(3 4)' d='M0 0H5V5'/></defs><g display='none'><rect x='1' width='2' height='3'/></g></svg>";
    close(place(hidden, 2).near, [1., 0., 0., 1., 3., 4.], "definition");
    assert_eq!(place(hidden, 4).area, Some([1., 0., 2., 3.]));
}

#[test]
fn svg_boxes_contain_the_fill_of_an_element() {
    for (text, at, expected) in [
        ("><rect x='10' y='20' width='30' height='40' rx='5' stroke='red' stroke-width='9'/></svg>", 1, [10., 20., 30., 40.]),
        ("><circle cx='50' cy='50' r='25' transform='translate(9 9)'/></svg>", 1, [25., 25., 50., 50.]),
        // A curve is not its control points.
        ("><path d='M0 0C0 40 40 40 40 0'/></svg>", 1, [0., 0., 40., 30.]),
        ("viewBox='0 0 100000 50000'><path d='M0 0C0 40 40 40 40 0'/></svg>", 1, [0., 0., 40., 30.]),
        ("><line x1='5' y1='7' x2='5' y2='30'/></svg>", 1, [5., 7., 0., 23.]),
        ("><g transform='scale(3)'><rect width='4' height='4'/><g transform='translate(10 0)'><rect width='1' height='9'/></g><rect display='none' width='99' height='99'/></g></svg>", 1, [0., 0., 11., 9.]),
        // A drawing uses the space of its content.
        ("viewBox='0 0 20 10'><rect x='2' y='3' width='4' height='5'/></svg>", 0, [2., 3., 4., 5.]),
        ("><svg x='50' width='50' height='50' viewBox='0 0 5 5'><rect x='1' y='1' width='2' height='8'/></svg></svg>", 1, [1., 1., 2., 8.]),
        ("><defs><rect id='a' width='6' height='7'/></defs><use href='#a' x='3' y='4'/></svg>", 3, [3., 4., 6., 7.]),
    ] {
        close(boxed(text, at, BoxParts::FILL).expect(text), expected, text);
        close(place(text, at).area.expect(text), expected, text);
    }
    assert_eq!(boxed("><g/></svg>", 1, BoxParts::FILL), None);
    assert_eq!(boxed("><rect width='0' height='5'/></svg>", 1, BoxParts::FILL), None);
}

#[test]
fn svg_boxes_contain_the_parts_that_are_asked_for() {
    let fill = BoxParts::FILL;
    let rect = "><rect x='10' y='20' width='30' height='40' stroke='red' stroke-width='4'/></svg>";
    close(boxed(rect, 1, BoxParts { stroke: true, ..fill }).unwrap(), [8., 18., 34., 44.], "stroke");
    close(boxed(&rect.replace("red", "none"), 1, BoxParts { stroke: true, ..fill }).unwrap(), [10., 20., 30., 40.], "no stroke");
    assert_eq!(boxed(rect, 1, BoxParts { fill: false, ..fill }), None);
    // The parts of a group are those of its content.
    let group = "><g><g transform='scale(2)'><rect width='10' height='10' stroke='red' stroke-width='2'/></g></g></svg>";
    close(boxed(group, 1, BoxParts { stroke: true, ..fill }).unwrap(), [-2., -2., 24., 24.], "group");
    // Four pixels are one unit here.
    let constant = "viewBox='0 0 50 25'><rect x='10' y='5' width='10' height='10' stroke='red' stroke-width='4' vector-effect='non-scaling-stroke'/></svg>";
    close(boxed(constant, 1, BoxParts { stroke: true, ..fill }).unwrap(), [9.5, 4.5, 11., 11.], "constant width");
    let marked = "><marker id='m' markerWidth='6' markerHeight='6' refX='3' refY='3' markerUnits='userSpaceOnUse'><rect width='6' height='9'/></marker><path d='M20 20H60' marker-end='url(#m)'/></svg>";
    close(boxed(marked, 3, BoxParts { markers: true, ..fill }).unwrap(), [20., 17., 43., 9.], "marker");
    close(boxed(marked, 3, BoxParts { markers: true, clipped: true, ..fill }).unwrap(), [20., 17., 43., 6.], "clipped marker");
    let clipped = "><clipPath id='c'><rect x='15' y='0' width='10' height='30'/></clipPath><g clip-path='url(#c)'><rect x='10' y='20' width='30' height='40'/></g></svg>";
    close(boxed(clipped, 3, BoxParts { clipped: true, ..fill }).unwrap(), [15., 20., 10., 10.], "clip");
    close(boxed(clipped, 3, fill).unwrap(), [10., 20., 30., 40.], "without the clip");
    // The shape of a clip refers to the box of the stroke.
    let shaped = "><rect x='10' y='20' width='30' height='40' stroke='red' stroke-width='10' clip-path='inset(10px 0 20px 15px)'/></svg>";
    close(boxed(shaped, 1, BoxParts { clipped: true, ..fill }).unwrap(), [20., 25., 20., 20.], "shape");
    close(boxed(shaped, 1, BoxParts { clipped: true, stroke: true, ..fill }).unwrap(), [20., 25., 25., 20.], "shape and stroke");
}

#[test]
fn svg_paths_are_measured_in_their_own_space() {
    let tau = std::f64::consts::TAU;
    for (shape, length) in [
        ("<path d='M0 0H30V40'/>", 70.), ("<path d='M0 0H30V40Z'/>", 120.), ("<path d='M0 0H10M50 50h5'/>", 15.),
        ("<circle r='50' transform='scale(.01)'/>", 50. * tau), ("<circle r='.01'/>", 0.01 * tau), ("<rect width='30' height='20'/>", 100.),
        ("<rect width='30' height='20' rx='5'/>", 60. + 5. * tau), ("<line x2='3' y2='4'/>", 5.), ("<polyline points='0,0 0,9 9,9'/>", 18.),
        ("<path pathLength='7' d='M0 0H30'/>", 30.), ("<path d=''/>", 0.), ("<path d='M4 5'/>", 0.),
        // Data counts up to its first error.
        ("<path d='M0 0H30Vx'/>", 30.),
    ] {
        let found = outline(&format!(">{shape}</svg>"), 1, false).length();
        assert!((found - length).abs() < 0.001 * length.max(1.), "{found} {length}: {shape}");
        // A shape outside of every drawing has the same path.
        let tag = shape[1..].split(' ').next().unwrap();
        let attribute = |name: &str| { let (_, rest) = shape.split_once(&format!(" {name}='"))?; rest.split('\'').next() };
        let own = own_shape(tag, &attribute, false, &|| Ok(())).unwrap().unwrap().length();
        assert!((own - length).abs() < 0.001 * length.max(1.), "{own} {length}: {shape}");
    }
    let path = outline("><path d='M10 10H40V30M100 0V10'/></svg>", 1, false);
    for (distance, x, y) in [(0., 10., 10.), (-5., 10., 10.), (15., 25., 10.), (30., 40., 10.), (45., 40., 25.), (55., 100., 5.), (999., 100., 10.)] {
        let point = path.point(distance).unwrap();
        close([point.0, point.1], [x, y], &distance.to_string());
    }
    assert!(outline("><path/></svg>", 1, false).point(1.).is_none());
    assert_eq!(outline("><path d='M4 5'/></svg>", 1, false).point(3.), Some((4., 5.)));
}

#[test]
fn svg_points_are_in_the_fill_or_the_stroke() {
    let check = |text: &str, inside: &[(f64, f64)], outside: &[(f64, f64)], stroke: bool| {
        let outline = outline(text, 1, stroke);
        let hit = |point| if stroke { outline.in_stroke(point) } else { outline.in_fill(point) };
        assert!(inside.iter().all(|&point| hit(point)), "inside: {text}");
        assert!(!outside.iter().any(|&point| hit(point)), "outside: {text}");
    };
    // The path itself is inside, and paint does not matter.
    check("><circle cx='50' cy='50' r='25' fill='none' visibility='hidden'/></svg>", &[(50., 50.), (75., 50.), (50., 25.), (50. + 25. * 0.6, 50. + 25. * 0.8)], &[(75.1, 50.), (68., 68.), (f64::NAN, 50.), (50., f64::INFINITY)], false);
    // An open path is closed for its area.
    check("><path d='M0 0H20V20'/></svg>", &[(15., 5.), (10., 10.), (20., 20.)], &[(5., 10.), (21., 5.)], false);
    let star = "><path fill-rule='RULE' d='M0 0H30V30H0ZM10 10H20V20H10Z'/></svg>";
    check(&star.replace("RULE", "nonzero"), &[(15., 15.), (5., 5.)], &[(31., 5.)], false);
    check(&star.replace("RULE", "evenodd"), &[(5., 5.), (10., 15.)], &[(15., 15.)], false);
    check("><path d='M10 10H50' stroke-width='4'/></svg>", &[(30., 10.), (30., 12.), (10., 8.)], &[(30., 12.1), (9.9, 10.), (30., 40.)], true);
    check("><path d='M10 10H50' stroke-width='4' stroke-linecap='square' stroke-dasharray='10'/></svg>", &[(8., 10.), (22., 10.), (28.5, 10.)], &[(25., 10.), (7.9, 10.)], true);
    // Two pixels wide, which is half a unit.
    check("viewBox='0 0 50 25'><path d='M10 10H40' stroke-width='2' vector-effect='non-scaling-stroke'/></svg>", &[(20., 10.2)], &[(20., 10.3)], true);
}

#[test]
fn svg_boxes_of_a_group_ignore_how_its_content_was_placed() {
    // The inner transform refers to a box of its own, whatever is measured.
    let turned = "><g><rect x='20' y='10' width='20' height='10' stroke='red' stroke-width='4' style='transform:scale(2);transform-origin:0 0;transform-box:BOX'/></g></svg>";
    let stroke = BoxParts { stroke: true, ..BoxParts::FILL };
    for (area, fill, painted) in [("fill-box", [20., 10., 40., 20.], [16., 6., 48., 28.]), ("stroke-box", [22., 12., 40., 20.], [18., 8., 48., 28.])] {
        let text = turned.replace("BOX", area);
        close(boxed(&text, 1, BoxParts::FILL).unwrap(), fill, &text);
        close(boxed(&text, 1, stroke).unwrap(), painted, &text);
    }
}

#[test]
fn svg_measurements_follow_the_document_time() {
    let source = source("><rect width='10' height='10'><animate attributeName='x' values='0;40' calcMode='discrete' dur='2s'/><animateTransform attributeName='transform' type='translate' values='0;5' calcMode='discrete' dur='2s'/></rect></svg>");
    let node = node(&source, 1);
    for (time, x, shift) in [(0., 0., 0.), (1., 40., 5.)] {
        let place = placed_elements(&source, &view(), Some(time), Some(node), &|| Ok(())).unwrap()[0];
        close(place.area.unwrap(), [x, 0., 10., 10.], "box");
        close(place.near, [1., 0., 0., 1., shift, 0.], "matrix");
    }
}
