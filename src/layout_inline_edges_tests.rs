//! Edges of inline elements in lines of both directions.
use super::*;
use crate::font::tests::fixture_font_with;
use crate::fonts::Book;

const STYLE: &str = "body{margin:0;font:10px/20px One;word-spacing:3px}p{margin:0}b{padding:0 12px 0 6px;background:#0000ff}i{margin:0 1px 0 2px;border:solid #00ff00;border-width:0 5px 0 4px}";

/// Letters take 6 pixels each, and so do spaces.
fn page(style: &str, body: &str, width: i32, zoom: f32) -> (Document, Layout) {
    let letters: Vec<(u32, u32)> = (0x5d0..=0x5ea).chain(0x61..=0x7a).chain(0x30..=0x39).filter(|code| *code != 0x6f).map(|code| (code, 4)).collect();
    let mut fonts = Book::empty();
    fonts.add("One".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&fixture_font_with(&letters, Vec::new())).unwrap())).unwrap();
    let doc = crate::html::parse(&format!("<!doctype html><style>{STYLE}{style}</style><body>{body}</body>"));
    let layout = build_viewport_with_fonts(&doc, width, 400, zoom, &HashMap::new(), &HashMap::new(), None, &fonts);
    (doc, layout)
}

/// Each text with its line and its two sides, in the order of the source.
fn texts(layout: &Layout) -> Vec<(String, i32, [i32; 2])> {
    layout.runs.iter().filter(|run| !run.text.is_empty()).map(|run| (run.text.clone(), run.y / 20, [run.x, run.x + run.width()])).collect()
}

/// The painted boxes of the element b: the line and the two sides.
fn boxes(layout: &Layout) -> Vec<(i32, [i32; 2])> {
    let mut boxes: Vec<_> = layout.items.iter().filter_map(|item| match item {
        PaintItem::Rect { x, y, width, color: 0x0000ff, .. } => Some((*y / 20, [*x, *x + *width])),
        _ => None,
    }).collect();
    boxes.sort();
    boxes
}

fn sides(layout: &Layout, text: &str) -> [i32; 2] { texts(layout).into_iter().find(|found| found.0 == text).unwrap_or_else(|| panic!("no {text}")).2 }

#[test]
fn edges_stand_beside_the_outer_boxes_of_an_element() {
    // Two words against the direction of the line: the second is on the left.
    let (_, layout) = page("", "<p>ab <b>אב גד</b> cd", 600, 1.0);
    assert_eq!([sides(&layout, "ab"), sides(&layout, "גד"), sides(&layout, "אב"), sides(&layout, "cd")], [[0, 12], [24, 36], [42, 54], [72, 84]]);
    assert_eq!(boxes(&layout), [(0, [18, 66])]);
    let (_, layout) = page("", "<p dir=rtl>אב <b>ab cd</b> גד", 600, 1.0);
    assert_eq!([sides(&layout, "גד"), sides(&layout, "ab"), sides(&layout, "cd"), sides(&layout, "אב")], [[516, 528], [540, 552], [558, 570], [588, 600]]);
    assert_eq!(boxes(&layout), [(0, [534, 582])]);
    // Another part divides the element, and only its outer sides have edges.
    let (_, layout) = page("", "<p>ab <b>cd אב</b> גד ef", 600, 1.0);
    assert_eq!(boxes(&layout), [(0, [18, 36]), (0, [60, 84])]);
    assert_eq!([sides(&layout, "cd"), sides(&layout, "גד"), sides(&layout, "אב"), sides(&layout, "ef")], [[24, 36], [42, 54], [60, 72], [90, 102]]);
}

#[test]
fn edges_of_nested_elements_add_up_on_their_side() {
    // 2, 4 and 6 pixels on the left, 12, 5 and 1 on the right.
    let (doc, layout) = page("", "<p>ab <i id=i><b>אב גד</b></i> cd", 600, 1.0);
    assert_eq!([sides(&layout, "גד"), sides(&layout, "אב"), sides(&layout, "cd")], [[30, 42], [48, 60], [84, 96]]);
    assert_eq!(boxes(&layout), [(0, [24, 72])]);
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("i")).unwrap();
    let green: Vec<_> = layout.items.iter().filter_map(|item| match item { PaintItem::Rect { x, width, color: 0x00ff00, .. } => Some([*x, *x + *width]), _ => None }).collect();
    assert!(green.contains(&[20, 24]) && green.contains(&[72, 77]), "{green:?} of {node}");
    // The inner one stands at one side of the outer one only.
    let (_, layout) = page("", "<p><i>אב <b>גד</b></i> cd", 600, 1.0);
    assert_eq!([sides(&layout, "גד"), sides(&layout, "אב"), sides(&layout, "cd")], [[12, 24], [42, 54], [66, 78]]);
    // Elements beside each other, and one without a box in it.
    let (_, layout) = page("", "<p><b>אב</b> <b>גד</b> cd", 600, 1.0);
    assert_eq!([sides(&layout, "גד"), sides(&layout, "אב"), sides(&layout, "cd")], [[6, 18], [42, 54], [72, 84]]);
    assert_eq!(boxes(&layout), [(0, [0, 30]), (0, [36, 66])]);
    let (_, layout) = page("", "<p dir=rtl>אב<b></b> גד", 600, 1.0);
    assert_eq!((boxes(&layout), sides(&layout, "גד")), (vec![(0, [570, 588])], [552, 564]));
}

#[test]
fn an_element_reaches_around_the_edges_in_it() {
    // The two sides of the element i: painted, and as scripts get them.
    let outer = |body: &str| {
        let (mut doc, markup) = page("", body, 600, 1.0);
        doc.scripting_enabled = true;
        let painted: Vec<[i32; 2]> = markup.items.iter().filter_map(|item| match item { PaintItem::Rect { x, width, color: 0x00ff00, .. } => Some([*x, *x + *width]), _ => None }).collect();
        let layout = build_viewport_with_fonts(&doc, 600, 400, 1.0, &HashMap::new(), &HashMap::new(), None, &Book::empty());
        let node = (0..doc.nodes.len()).find(|&node| matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "i")).unwrap();
        let rect = layout.border_rects[node].unwrap();
        let sides = [painted.iter().map(|part| part[0]).min().unwrap(), painted.iter().map(|part| part[1]).max().unwrap()];
        assert_eq!([rect.x, rect.x + rect.width], sides, "{body}");
        sides
    };
    // 9 pixels of its own edges, and those of the elements in it.
    assert_eq!(outer("<p><i><b>ab</b></i> cd"), [2, 41]);
    assert_eq!(outer("<p><i><b><b>ab</b></b></i> cd"), [2, 59]);
    assert_eq!(outer("<p><i><b>ab</b><b>cd</b></i> cd"), [2, 71]);
    assert_eq!(outer("<p><i><u style='margin-right:7px'><b>ab</b></u></i> cd"), [2, 48]);
    // So do the margins of a picture. Those of its own stay outside.
    assert_eq!(outer("<p><i><img width=30 height=9 style='margin:0 3px 0 8px'></i> cd"), [2, 52]);
    assert_eq!(outer("<p><b><i>ab</i></b> cd"), [8, 29]);
}

#[test]
fn an_element_begins_where_the_one_around_it_does() {
    // On two lines the edges are at the side where the paragraph begins and
    // ends, although the element has the other direction.
    let (_, layout) = page("", "<p dir=rtl>אב <b dir=ltr>gh ij kl mn</b> אב", 60, 1.0);
    assert_eq!(boxes(&layout), [(0, [0, 42]), (1, [24, 60])]);
    assert_eq!([sides(&layout, "gh"), sides(&layout, "ij"), sides(&layout, "kl"), sides(&layout, "mn")], [[0, 12], [18, 30], [30, 42], [48, 60]]);
    let (_, layout) = page("", "<p>ab <b dir=rtl>gh ij kl mn</b> ab", 60, 1.0);
    assert_eq!(boxes(&layout), [(0, [18, 54]), (1, [0, 42])]);
    // A direction alone changes nothing about the place of the edges.
    for style in ["", "b{direction:rtl}", "p{direction:ltr}"] {
        let (_, layout) = page(style, "<p><b>ab</b> cd", 600, 1.0);
        assert_eq!((boxes(&layout), sides(&layout, "ab"), sides(&layout, "cd")), (vec![(0, [0, 30])], [6, 18], [36, 48]), "{style}");
    }
    // The element in it takes its sides from that direction.
    let (_, layout) = page("u{direction:rtl}", "<p><u><b>ab</b></u> cd", 600, 1.0);
    assert_eq!((boxes(&layout), sides(&layout, "ab"), sides(&layout, "cd")), (vec![(0, [0, 30])], [6, 18], [36, 48]));
}

#[test]
fn edges_go_to_the_next_line_with_their_first_word() {
    let (_, layout) = page("", "<p>ab cdef <b>gh ij</b> kl", 60, 1.0);
    assert_eq!(boxes(&layout), [(1, [0, 48])]);
    assert_eq!([sides(&layout, "gh"), sides(&layout, "ij"), sides(&layout, "kl")], [[6, 18], [24, 36], [0, 12]]);
    // All elements that begin there go with it, those that end do not.
    let (_, layout) = page("", "<p><b>abcde</b> <i><b>gh</b></i>", 60, 1.0);
    assert_eq!(boxes(&layout), [(0, [0, 48]), (1, [6, 36])]);
    assert_eq!(sides(&layout, "gh"), [12, 24]);
    // The first line has its alignment without them.
    for (align, x) in [("left", [0, 6]), ("center", [15, 15]), ("right", [30, 24])] {
        let (_, layout) = page(&format!("p{{text-align:{align}}}"), "<p>abcde <b>ghij</b>", 60, 1.0);
        assert_eq!([sides(&layout, "abcde")[0], sides(&layout, "ghij")[0]], x, "{align}");
    }
    // White space that is kept hangs at the end of the line.
    let (_, layout) = page("p{white-space:pre-wrap;text-align:right}", "<p>abcd <b>ghij</b></p>", 48, 1.0);
    assert_eq!([texts(&layout)[0].2[0], boxes(&layout)[0].1[0]], [24, 6]);
    // Pictures and inline blocks wrap in the same way.
    for inner in ["<img width=30 height=9>", "<u style='display:inline-block;width:30px'>x</u>", "<input style='width:30px;padding:0;border:0;margin:0'>"] {
        let (_, layout) = page("", &format!("<p>abcde <b>{inner}</b>"), 60, 1.0);
        assert_eq!(boxes(&layout), [(1, [0, 48])], "{inner}");
    }
    let (_, layout) = page("", "<p dir=rtl>אבגדה <b>גדהו</b>", 60, 1.0);
    assert_eq!((boxes(&layout), sides(&layout, "גדהו")), (vec![(1, [18, 60])], [24, 48]));
}

#[test]
fn edges_beside_floats_and_in_blocks() {
    let (_, layout) = page("u{float:left;width:20px;height:40px}", "<p><u></u>abcd <b>gh</b>", 60, 1.0);
    assert_eq!((boxes(&layout), sides(&layout, "gh")), (vec![(1, [20, 50])], [26, 38]));
    // A block ends the line of the element. Its edge stays on that line.
    let (_, layout) = page("", "<p>ab</p><b>cd<div>ef</div>gh</b>", 200, 1.0);
    assert_eq!([sides(&layout, "cd"), sides(&layout, "ef"), sides(&layout, "gh")], [[6, 18], [0, 12], [0, 12]]);
    let (_, layout) = page("", "<b><div>ef</div>gh</b>", 200, 1.0);
    assert_eq!(sides(&layout, "gh"), [0, 12]);
    // Zoom takes all of it along.
    for zoom in [1.0, 2.0] {
        let (_, layout) = page("", "<p>ab <b>אב גד</b> cd", 1200, zoom);
        let z = zoom as i32;
        assert_eq!([sides(&layout, "גד"), sides(&layout, "אב"), sides(&layout, "cd")], [[24 * z, 36 * z], [42 * z, 54 * z], [72 * z, 84 * z]], "{zoom}");
    }
}

#[test]
fn many_edges_in_one_line_are_quick() {
    let body = format!("<p style='white-space:nowrap'>{}", "<b>אב גד</b> ".repeat(4_000));
    let start = std::time::Instant::now();
    let (_, layout) = page("", &body, 600, 1.0);
    assert!(layout.runs.len() >= 4_000);
    assert!(start.elapsed() < std::time::Duration::from_secs(20), "{:?}", start.elapsed());
}
