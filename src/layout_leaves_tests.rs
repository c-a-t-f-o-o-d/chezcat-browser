//! Leaves and line fragments are drawn once, in document order, where layout
//! left them.
use super::*;

fn page(body: &str) -> Layout {
    let doc = crate::html::parse_loaded_document(
        &format!("<!doctype html><style>body{{margin:0}}</style><body>{body}"), &|| Ok(())).unwrap();
    let images = doc.nodes.iter().enumerate()
        .filter(|(_, node)| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "img"))
        .map(|(index, _)| (index, (20, 10))).collect();
    build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &images)
}

/// The display list without hit regions, with the words of its text.
fn drawn(page: &Layout) -> Vec<&str> {
    page.items.iter().filter_map(|item| match item {
        PaintItem::Text(run) => Some(page.runs[*run].text.as_str()),
        PaintItem::Control(_) => Some("(control)"),
        PaintItem::Image { .. } => Some("(image)"),
        PaintItem::HitBox { .. } => None,
        _ => Some("(color)"),
    }).collect()
}

/// Rectangles of one color.
fn colored(page: &Layout, wanted: u32) -> Vec<[i32; 4]> {
    page.items.iter().filter_map(|item| match item {
        PaintItem::Rect { x, y, width, height, color, .. } if *color == wanted => Some([*x, *y, *width, *height]),
        _ => None,
    }).collect()
}

#[test]
fn leaves_and_boxes_share_one_order() {
    let page = page("one<img src=a><input><div style='background:#010203'>two</div><button>go</button>three");
    assert_eq!(drawn(&page), ["one", "(image)", "(control)", "(color)", "two", "(control)", "three"]);
}

#[test]
fn a_repeated_layout_leaves_no_second_copy() {
    // The stretched items of a wrapping column are laid out twice.
    let page = page("<div style='display:flex;flex-flow:column wrap;height:60px;width:300px'>\
        <a id=first href=/one style='height:40px'>one<img src=a></a>\
        <a id=second href=/two style='height:40px'>two<input></a></div>");
    assert_eq!(drawn(&page), ["one", "(image)", "two", "(control)"]);
    assert_eq!(page.targets, ["/one", "/two"]);
    let anchors: Vec<_> = page.anchors.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(anchors, ["first", "second"]);
    // Text keeps the link of its last layout.
    let links: Vec<_> = page.runs.iter().map(|run| run.link).collect();
    assert_eq!(links, [Some(0), Some(1)]);
}

#[test]
fn leaves_move_with_the_box_around_them() {
    let inner = "<div>text<img src=a><input></div>";
    let places = |page: &Layout| -> Vec<(i32, i32)> {
        page.items.iter().filter_map(|item| match item {
            PaintItem::Text(run) => Some((page.runs[*run].x, page.runs[*run].y)),
            PaintItem::Control(control) => Some((page.controls[*control].x, page.controls[*control].y)),
            PaintItem::Image { x, y, .. } => Some((*x, *y)),
            _ => None,
        }).collect()
    };
    let still = places(&page(inner));
    let moved = places(&page(&format!("<div style='position:relative;left:30px;top:7px'>{inner}</div>")));
    assert_eq!(still.len(), 3);
    assert_eq!(moved, still.iter().map(|(x, y)| (x + 30, y + 7)).collect::<Vec<_>>());
}

#[test]
fn an_inline_background_keeps_the_line_and_not_the_moved_child() {
    let still = page("<span style='background:#010203'>aa <b>bb</b></span>");
    let moved = page("<span style='background:#010203'>aa <b style='position:relative;top:50px'>bb</b></span>");
    assert_eq!(colored(&still, 0x010203).len(), 1);
    assert_eq!(colored(&moved, 0x010203), colored(&still, 0x010203));
    let shifted = page("<div style='position:relative;left:9px;top:50px'><span style='background:#010203'>aa <b>bb</b></span></div>");
    let [x, y, width, height] = colored(&still, 0x010203)[0];
    assert_eq!(colored(&shifted, 0x010203), [[x + 9, y + 50, width, height]]);
}

#[test]
fn an_inline_border_opens_on_the_first_line_and_closes_on_the_last() {
    let page = page("<span style='border:2px solid #010203'>one<br>two<br>three</span>");
    // Three tops and three bottoms, one left side and one right side.
    let sides = colored(&page, 0x010203);
    assert_eq!(sides.iter().filter(|side| side[2] == 2).count(), 2);
    assert_eq!(sides.iter().filter(|side| side[3] == 2).count(), 6);
}
