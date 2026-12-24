//! Geometry comes from the final boxes, after stretching and repeated layout.
use super::*;

fn page(body: &str) -> (Document, Layout) {
    let doc = crate::html::parse_loaded_document(
        &format!("<!doctype html><style>body{{margin:0}}td{{padding:0}}</style><body>{body}"), &|| Ok(())).unwrap();
    let images = doc.nodes.iter().enumerate()
        .filter(|(_, node)| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "img"))
        .map(|(index, _)| (index, (20, 10))).collect();
    let page = build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &images);
    (doc, page)
}

fn node(doc: &Document, id: &str) -> usize {
    (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap()
}

#[test]
fn a_stretched_image_has_one_size_everywhere() {
    let (doc, page) = page("<div style='display:flex;height:80px'><img id=i src=a style='padding:1px 2px 3px 4px;border:5px solid'></div>");
    let i = node(&doc, "i");
    let client = page.client_boxes[i].unwrap();
    let rect = page.border_rects[i].unwrap();
    let Some((width, height)) = page.items.iter().find_map(|item| match item {
        PaintItem::Image { node, width, height, .. } if *node == i => Some((*width, *height)),
        _ => None,
    }) else { panic!("no image") };
    assert_eq!(client.padding, [1, 2, 3, 4]);
    assert_eq!((client.width, client.height), (width + 6, height + 4));
    assert_eq!((rect.width, rect.height), (client.width + 10, client.height + 10));
    assert_eq!(rect.height, 80);
}

#[test]
fn row_groups_keep_their_extent_in_a_repeated_layout() {
    let table = "<table id=t cellspacing=0><tbody id=a><tr><td style='height:20px'></td></tr><tr><td style='height:30px'></td></tr></tbody>\
        <tbody id=b><tr><td style='height:7px'></td></tr></tbody></table>";
    let extents = |body: &str| {
        let (doc, page) = page(body);
        ["a", "b"].map(|id| page.client_boxes[node(&doc, id)].unwrap().height)
    };
    let once = extents(table);
    assert_eq!(once, [50, 7]);
    // Stretched items of a wrapping column are laid out twice.
    assert_eq!(extents(&format!("<div style='display:flex;flex-flow:column wrap;height:200px'><div>{table}</div><div>x</div></div>")), once);
}

#[test]
fn a_hidden_table_leaves_no_geometry_for_its_groups() {
    let (doc, page) = page("<div style='display:none'><table><tbody id=a><tr><td>x</td></tr></tbody></table></div>");
    assert!(page.client_boxes[node(&doc, "a")].is_none());
    assert!(!page.offset_unavailable[node(&doc, "a")]);
}
