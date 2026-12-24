//! The shape of the box tree for each way to arrange boxes.
use super::*;
use super::box_tree::{FinishedBox, FINISHED};

fn tree(body: &str) -> (Document, Layout, Vec<FinishedBox>) {
    let doc = crate::html::parse_loaded_document(
        &format!("<!doctype html><style>body{{margin:0}}</style><body>{body}"), &|| Ok(())).unwrap();
    let layout = build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new());
    let boxes = FINISHED.take();
    // Parents and children agree, and nobody is a descendant of itself.
    for (index, item) in boxes.iter().enumerate() {
        assert!(item.children.iter().all(|&child| boxes[child].parent == Some(index)), "{index} {item:?}");
        assert!(item.parent.is_none_or(|parent| boxes[parent].children.contains(&index)), "{index} {item:?}");
        assert!(std::iter::successors(item.parent, |&parent| boxes[parent].parent).take(boxes.len() + 1).count() <= boxes.len());
    }
    assert_eq!(boxes.iter().filter(|item| item.parent.is_none()).count(), 1, "one root");
    (doc, layout, boxes)
}

fn find(doc: &Document, boxes: &[FinishedBox], id: &str) -> usize {
    boxes.iter().position(|item| item.node.is_some_and(|node| doc.attr(node, "id") == Some(id))).unwrap_or_else(|| panic!("no box for {id}"))
}

#[test]
fn boxes_have_kinds_and_the_parents_of_their_formatting() {
    let (doc, _, boxes) = tree("<div id=a><p id=b>one</p><p id=c>two</p></div>\
        <div id=f style='display:flex'><div id=g>x</div>text<div id=h>y</div></div>\
        <div id=r style='display:grid'><div id=s>x</div></div>");
    let at = |id| find(&doc, &boxes, id);
    for (id, kind) in [("a", BoxKind::Block), ("b", BoxKind::Block), ("f", BoxKind::Flex), ("g", BoxKind::Block), ("r", BoxKind::Grid)] {
        assert_eq!(boxes[at(id)].kind, kind, "{id}");
    }
    assert_eq!(boxes[at("a")].children, [at("b"), at("c")]);
    assert_eq!(boxes[at("f")].children, [at("g"), at("h")]);
    assert_eq!(boxes[at("r")].children, [at("s")]);
    // An inline element makes no box of its own here, and is not in between.
    let (doc, _, boxes) = tree("<div id=a><span><span id=i style='display:inline-block'>x</span></span></div>");
    assert_eq!(boxes[find(&doc, &boxes, "a")].children, [find(&doc, &boxes, "i")]);
}

#[test]
fn rows_are_boxes_with_or_without_an_element() {
    let (doc, page, boxes) = tree("<table id=t style='border-spacing:0'><tr id=r><td id=a>one<td id=b>two</table>");
    let at = |id| find(&doc, &boxes, id);
    let row = &boxes[at("r")];
    assert_eq!((boxes[at("t")].kind, row.kind, boxes[at("a")].kind), (BoxKind::Table, BoxKind::TableRow, BoxKind::TableCell));
    assert_eq!((&row.children[..], row.parent), (&[at("a"), at("b")][..], Some(at("t"))));
    // The element's client geometry comes from the box.
    let client = page.client_boxes[row.node.unwrap()].unwrap();
    assert_eq!([client.width, client.height], [row.bounds[2], row.bounds[3]]);
    assert!(client.height > 0);

    let (doc, _, boxes) = tree("<div style='padding-top:30px'><div id=t style='display:table;border-spacing:0'>\
        <div id=a style='display:table-cell'>one</div><div id=b style='display:table-cell'>two</div></div></div>");
    let at = |id| find(&doc, &boxes, id);
    let [row] = boxes[at("t")].children[..] else { panic!("{boxes:?}") };
    assert_eq!((boxes[row].kind, boxes[row].node), (BoxKind::TableRow, None));
    assert_eq!(boxes[row].children, [at("a"), at("b")]);
    assert_eq!(boxes[row].bounds[1], 30);
}

#[test]
fn a_row_without_an_element_moves_with_its_table() {
    let table = |style: &str| tree(&format!("<div style='display:flex;height:200px;{style}'><div id=t style='display:table;border-spacing:0'>\
        <div style='display:table-cell'>one</div></div></div>")).2.into_iter().find(|item| item.kind == BoxKind::TableRow).unwrap().bounds;
    let [x, y, width, height] = table("align-items:flex-start");
    assert_eq!(y, 0);
    assert_eq!(table("align-items:flex-end"), [x, 200 - height, width, height]);
    assert_eq!(table("align-items:flex-start;transform:translate(7px,9px)"), [x + 7, y + 9, width, height]);
}

#[test]
fn positioned_boxes_belong_to_the_nearest_box_around_them() {
    let (doc, _, boxes) = tree("<div id=a style='position:relative'><p id=b>flow</p><span>\
        <i id=c style='position:absolute'>x<b id=d style='position:absolute'>y</b></i></span></div><p id=e>after</p>");
    let at = |id| find(&doc, &boxes, id);
    assert_eq!(boxes[at("a")].children, [at("b"), at("c")]);
    assert_eq!(boxes[at("c")].children, [at("d")]);
    assert!(at("c") > at("e"), "placed after the flow");
}

#[test]
fn laying_out_again_leaves_no_box_of_the_first_pass() {
    // Stretched items of wrapping columns are laid out twice.
    let items = "<p class=i style='height:60px'><b style='display:inline-block'>x</b></p>".repeat(5);
    let (doc, _, boxes) = tree(&format!("<p>before</p><div id=w style='display:flex;flex-flow:column wrap;width:300px;height:130px'>{items}</div>"));
    assert_eq!(boxes[find(&doc, &boxes, "w")].children.len(), 5);
    let mut nodes: Vec<_> = boxes.iter().filter_map(|item| item.node).collect();
    let count = nodes.len();
    nodes.sort_unstable();
    nodes.dedup();
    assert_eq!(nodes.len(), count, "one box for each node");
}
