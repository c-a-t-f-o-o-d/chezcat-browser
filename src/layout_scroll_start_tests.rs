//! The start side of boxes and of their scrolling areas: the right side in
//! text from right to left, and the end in reversed flex containers.
use super::*;

const STYLE: &str = "html,body{margin:0}.i{width:40px;height:20px}";

fn lay_out(body: &str) -> (Document, Layout) {
    let doc = crate::html::parse(&format!("<html><head><style>{STYLE}</style></head>{body}</html>"));
    let layout = build_viewport(&doc, 300, 200, 1.0, &HashMap::new(), &HashMap::new());
    (doc, layout)
}

fn node(doc: &Document, id: &str) -> usize {
    (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap_or_else(|| panic!("no element {id}"))
}

fn rect(page: &(Document, Layout), id: &str) -> [i32; 4] {
    let rect = page.1.border_rects[node(&page.0, id)].unwrap_or_else(|| panic!("no box {id}"));
    [rect.x, rect.y, rect.width, rect.height]
}

/// The left side and the width of each named box.
fn sides(page: &(Document, Layout), ids: &str) -> Vec<(i32, i32)> {
    ids.split(' ').map(|id| { let [x, _, width, _] = rect(page, id); (x, width) }).collect()
}

/// What a page looks like in a mirror: every box as far from the right side of
/// the window as it was from the left side.
fn mirrored(places: &[(i32, i32)]) -> Vec<(i32, i32)> {
    places.iter().map(|&(x, width)| (300 - x - width, width)).collect()
}

#[test]
fn boxes_from_right_to_left_are_the_mirror_image() {
    let three = "<div id=a class=i></div><div id=b class=i></div><div id=c class=i></div>";
    let text = "<div id=a style='width:40px'>a</div><div id=b style='width:60px'>b</div><div id=c style='width:30px'>c</div>";
    let mut checked = 0;
    for (what, box_style, content, ids) in [
        ("block", "", "<div id=a class=i></div><div id=b style='width:100px'><div id=c class=i></div></div>", "a b c"),
        ("wide block", "width:100px", "<div id=a style='width:160px;height:9px'></div>", "a"),
        ("centered block", "", "<div id=a style='width:100px;margin:auto'></div>", "a"),
        ("wide centered block", "width:60px", "<div id=a style='width:100px;margin:auto'></div>", "a"),
        ("padding", "padding:0 9px;border:2px solid", "<div id=a class=i></div>", "a"),
        ("row", "display:flex", three, "a b c"),
        ("row with gaps", "display:flex;gap:7px", three, "a b c"),
        ("row reverse", "display:flex;flex-direction:row-reverse", three, "a b c"),
        ("row that shrinks", "display:flex;width:90px", three, "a b c"),
        ("row that overflows", "display:flex;width:90px", &three.replace("class=i", "class=i style=flex:none"), "a b c"),
        ("wrapped row", "display:flex;flex-wrap:wrap;width:90px", three, "a b c"),
        ("wrapped row in reverse", "display:flex;flex-wrap:wrap-reverse;width:90px;height:60px", three, "a b c"),
        ("row to the end", "display:flex;justify-content:flex-end", three, "a b c"),
        ("row to the logical end", "display:flex;justify-content:end", three, "a b c"),
        ("reversed row to the logical end", "display:flex;flex-direction:row-reverse;justify-content:end", three, "a b c"),
        ("row in the middle", "display:flex;justify-content:center", three, "a b c"),
        ("row with spaces between", "display:flex;justify-content:space-between", three, "a b c"),
        ("row with even spaces", "display:flex;justify-content:space-evenly", three, "a b c"),
        ("column", "display:flex;flex-direction:column", three, "a b c"),
        ("column to the end", "display:flex;flex-direction:column;align-items:flex-end", three, "a b c"),
        ("column to the logical start", "display:flex;flex-direction:column;align-items:start", three, "a b c"),
        ("column to the own end", "display:flex;flex-direction:column;align-items:self-end", three, "a b c"),
        ("column in the middle", "display:flex;flex-direction:column;align-items:center", three, "a b c"),
        ("wrapped column", "display:flex;flex-flow:column wrap;height:45px", three, "a b c"),
        ("wrapped column in reverse", "display:flex;flex-flow:column wrap-reverse;height:45px", three, "a b c"),
        ("wrapped column to the end", "display:flex;flex-flow:column wrap;height:45px;align-content:flex-end", three, "a b c"),
        ("grid", "display:grid;grid-template-columns:50px 80px 60px", three, "a b c"),
        ("grid with gaps", "display:grid;grid-template-columns:50px 80px;column-gap:9px", three, "a b c"),
        ("wide grid", "display:grid;grid-template-columns:150px 80px 90px;width:200px", three, "a b c"),
        ("grid to the end", "display:grid;grid-template-columns:50px 80px 60px;justify-content:end", three, "a b c"),
        ("grid with spaces", "display:grid;grid-template-columns:50px 80px 60px;justify-content:space-between", three, "a b c"),
        ("grid items to the end", "display:grid;grid-template-columns:50px 80px 60px;justify-items:end", three, "a b c"),
        ("grid items to their own start", "display:grid;grid-template-columns:50px 80px 60px;justify-items:self-start", three, "a b c"),
        ("grid items in the middle", "display:grid;grid-template-columns:50px 80px 60px;justify-items:center", three, "a b c"),
        ("grid without columns", "display:grid", three, "a b c"),
        ("table", "display:table;border-spacing:3px", "<div style='display:table-row'><div id=a style='display:table-cell;width:40px'>a</div><div id=b style='display:table-cell;width:70px'>b</div></div><div style='display:table-row'><div id=c style='display:table-cell'>c</div></div>", "a b c"),
        ("text", "", text, "a b c"),
        ("absolute box in its place", "position:relative", "<div id=a class=i style='position:absolute'></div>", "a"),
        ("absolute box behind text", "position:relative", "aa<span id=a class=i style='position:absolute'></span>", "a"),
        ("absolute box with margins", "position:relative", "<div id=a class=i style='position:absolute;margin:0 5px'></div>", "a"),
    ] {
        let page = |direction: &str| {
            // The mirror image also has mirrored sides.
            lay_out(&format!("<body dir={direction}><div id=box style='{box_style}'>{content}</div></body>"))
        };
        let (left, right) = (page("ltr"), page("rtl"));
        let ids = format!("box {ids}");
        assert_eq!(sides(&right, &ids), mirrored(&sides(&left, &ids)), "{what}");
        for id in ids.split(' ') {
            assert_eq!(rect(&right, id)[1], rect(&left, id)[1], "{what}: height of {id}");
        }
        checked += 1;
    }
    assert_eq!(checked, 40);
}

#[test]
fn values_that_name_a_side_do_not_turn() {
    for (container, item, left) in [
        ("display:flex;justify-content:left", "", 0),
        ("display:flex;justify-content:right", "", 260),
        ("display:flex;flex-direction:row-reverse;justify-content:left", "", 0),
        ("display:flex;justify-content:safe right", "", 260),
        ("display:grid;justify-items:left", "", 0),
        ("display:grid;justify-items:right", "", 260),
        ("display:grid", "justify-self:self-start;direction:ltr", 0),
        ("display:grid", "justify-self:self-end;direction:ltr", 260),
        ("display:flex;flex-direction:column", "align-self:self-start;direction:ltr", 0),
        ("display:flex;flex-direction:column", "align-self:self-end;direction:ltr", 260),
        ("display:flex", "margin-left:auto", 260),
        ("display:flex", "margin-right:auto", 0),
        ("", "margin-left:7px;margin-right:auto", 7),
        ("", "margin-left:auto;margin-right:7px", 253),
        ("position:relative", "position:absolute;left:3px", 3),
        ("position:relative", "position:absolute;right:3px", 257),
        // Of two sides that contradict each other the start counts.
        ("position:relative", "position:absolute;left:3px;right:4px", 256),
        ("", "position:relative;left:3px;right:4px", 256),
        ("", "margin:0 5px 0 90px", 255),
    ] {
        let page = lay_out(&format!("<body dir=rtl><div style='{container}'><div id=a class=i style='{item}'></div></div></body>"));
        assert_eq!(rect(&page, "a")[0], left, "{container} / {item}");
    }
    // The old attributes name sides too.
    let page = lay_out("<body dir=rtl><div align=left><div id=a class=i></div></div><div align=right><div id=b class=i></div></div><center><div id=c class=i></div></center></body>");
    assert_eq!(sides(&page, "a b c"), [(0, 40), (260, 40), (130, 40)]);
}

/// The size of the scrolling area of a box and its least and greatest offset.
fn area(page: &(Document, Layout), id: &str, horizontal: bool) -> (i32, (i32, i32)) {
    let node = node(&page.0, id);
    let extents = if horizontal { &page.1.scroll_widths } else { &page.1.scroll_heights };
    (extents[node].unwrap(), page.1.scroll_range(node, horizontal).unwrap())
}

#[test]
fn a_scrolling_area_goes_from_the_start_of_its_box() {
    let wide = "<div style='width:500px;height:20px'></div>";
    let row = "<div style='flex:none;width:200px;height:20px'></div>".repeat(3);
    let tall = "<div style='flex:none;height:60px'></div>".repeat(3);
    for (style, content, across, down) in [
        ("", wide, (500, (0, 400)), (50, (0, 0))),
        ("direction:rtl", wide, (500, (-400, 0)), (50, (0, 0))),
        ("direction:rtl;padding:0 10px", wide, (520, (-400, 0)), (50, (0, 0))),
        ("padding:0 10px 0 7px", wide, (517, (0, 400)), (50, (0, 0))),
        ("padding:0 10px;white-space:nowrap", "aaaaaaaaaa <b>aaaaaaaaaa</b>", (272, (0, 152)), (50, (0, 0))),
        ("display:flex;padding:0 10px", &row, (620, (0, 500)), (50, (0, 0))),
        ("direction:rtl;white-space:nowrap", "aaaaaaaaaa aaaaaaaaaa", (252, (-152, 0)), (50, (0, 0))),
        ("white-space:nowrap", "aaaaaaaaaa aaaaaaaaaa", (252, (0, 152)), (50, (0, 0))),
        ("display:flex", &row, (600, (0, 500)), (50, (0, 0))),
        ("display:flex;direction:rtl", &row, (600, (-500, 0)), (50, (0, 0))),
        ("display:flex;flex-direction:row-reverse", &row, (600, (-500, 0)), (50, (0, 0))),
        ("display:flex;flex-direction:row-reverse;direction:rtl", &row, (600, (0, 500)), (50, (0, 0))),
        ("display:flex;flex-direction:column", &tall, (100, (0, 0)), (180, (0, 130))),
        ("display:flex;flex-direction:column-reverse", &tall, (100, (0, 0)), (180, (-130, 0))),
        ("display:flex;flex-direction:column-reverse;padding:7px 0", &tall, (100, (0, 0)), (194, (-130, 0))),
        ("display:flex;flex-wrap:wrap", &tall.replace("height", "width:80px;height"), (100, (0, 0)), (180, (0, 130))),
        ("display:flex;flex-wrap:wrap-reverse", &tall.replace("height", "width:80px;height"), (100, (0, 0)), (180, (-130, 0))),
        ("display:grid;grid-template-columns:200px 200px;direction:rtl", "<i></i><b>b</b>", (400, (-300, 0)), (50, (0, 0))),
    ] {
        let page = lay_out(&format!("<body><div id=p style='overflow:auto;width:100px;height:50px;{style}'>{content}</div></body>"));
        assert_eq!((area(&page, "p", true), area(&page, "p", false)), (across, down), "{style}");
        // A box hides what it scrolls from the page.
        assert!(page.1.viewport_scroll_width <= 300, "{style}");
    }
}

#[test]
fn what_lies_before_the_start_cannot_be_reached() {
    for (direction, side, reached) in [("ltr", "left", false), ("ltr", "right", true), ("rtl", "right", false), ("rtl", "left", true)] {
        let page = lay_out(&format!(
            "<body><div id=p style='position:relative;overflow:auto;width:100px;height:50px;direction:{direction}'>\
             <div style='position:absolute;{side}:-70px;top:90px;width:20px;height:20px'></div></div></body>"));
        let (width, range) = area(&page, "p", true);
        assert_eq!(width, if reached { 170 } else { 100 }, "{direction} {side}");
        assert_eq!(range, if !reached { (0, 0) } else if direction == "rtl" { (-70, 0) } else { (0, 70) });
        // What cannot be reached sideways makes the box no taller either.
        assert_eq!(area(&page, "p", false).0, if reached { 110 } else { 50 }, "{direction} {side}");
    }
}

#[test]
fn the_page_scrolls_from_the_side_that_its_body_starts_at() {
    let wide = "<div id=w style='width:700px;height:20px'></div>";
    for (html, body, range, left) in [
        ("", "", (0, 400), 0),
        ("", "dir=rtl", (-400, 0), -400),
        ("dir=rtl", "", (-400, 0), -400),
        ("dir=rtl", "dir=ltr", (0, 400), 0),
        ("", "style='direction:rtl'", (-400, 0), -400),
    ] {
        let doc = crate::html::parse(&format!("<html {html}><head><style>{STYLE}</style></head><body {body}>{wide}</body></html>"));
        let layout = build_viewport(&doc, 300, 200, 1.0, &HashMap::new(), &HashMap::new());
        let mut page = (doc, layout);
        assert_eq!(page.1.viewport_scroll_range(300), range, "{html} {body}");
        assert_eq!(rect(&page, "w")[0], left, "{html} {body}");
        // Every offset beyond the range ends at its last one.
        for (asked, got) in [(9_000, range.1), (-9_000, range.0), (-150, (-150).max(range.0)), (0, 0)] {
            page.1.set_root_scroll_x(asked, 300);
            assert_eq!(page.1.root_scroll_x(), got, "{html} {body} {asked}");
        }
    }
    // A narrow page does not scroll.
    let page = lay_out("<body dir=rtl><div style='width:70px'>a</div></body>");
    assert_eq!(page.1.viewport_scroll_range(300), (0, 0));
}

#[test]
fn a_box_that_starts_at_its_end_scrolls_backward() {
    for (style, horizontal, size) in [
        ("direction:rtl", true, "width:500px;height:20px"),
        ("display:flex;flex-direction:row-reverse", true, "flex:none;width:500px;height:20px"),
        ("display:flex;flex-direction:column-reverse", false, "flex:none;height:450px"),
    ] {
        let (doc, mut page) = lay_out(&format!(
            "<body><div id=p style='overflow:auto;width:100px;height:50px;{style}'><div id=c style='{size};background:red'></div></div></body>"));
        let (panel, content) = (node(&doc, "p"), node(&doc, "c"));
        let place = |page: &Layout| page.items.iter().find_map(|item| match item {
            PaintItem::Rect { node, x, y, .. } if *node == content => Some(if horizontal { *x } else { *y }),
            _ => None,
        }).unwrap();
        let scroll = |page: &mut Layout, offset| if horizontal { page.set_nested_scroll_x(&doc, panel, offset) }
            else { page.set_nested_scroll(&doc, panel, offset) }.unwrap();
        // At the start the end of the content is seen, and it goes no further.
        assert_eq!(place(&page), -400, "{style}");
        assert!(!scroll(&mut page, 70), "{style}");
        assert!(scroll(&mut page, -150), "{style}");
        assert_eq!(place(&page), -250, "{style}");
        assert!(scroll(&mut page, -9_000), "{style}");
        assert_eq!(place(&page), 0, "{style}");
        assert!(scroll(&mut page, 5), "{style}");
        assert_eq!(place(&page), -400, "{style}");
    }
}
