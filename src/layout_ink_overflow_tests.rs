//! What is painted outside of a box without a need to scroll there.
//! https://www.w3.org/TR/css-overflow-3/#overflow-concepts
use super::*;

const BOX: &str = "overflow:auto;width:100px;height:50px;";

fn page(style: &str, body: &str) -> (Document, Layout) {
    let doc = crate::html::parse(&format!("<!doctype html><html><head><style>body{{margin:0;font:16px/20px serif}}p{{margin:0}}{style}</style></head><body>{body}</body></html>"));
    let layout = build_viewport(&doc, 300, 200, 1.0, &HashMap::new(), &HashMap::new());
    (doc, layout)
}
/// The width and the height of the scrolling area of the element `p`.
fn area((doc, layout): &(Document, Layout)) -> (i32, i32) {
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("p")).unwrap();
    (layout.scroll_widths[node].unwrap(), layout.scroll_heights[node].unwrap())
}

#[test]
fn a_page_ends_where_its_content_does() {
    for (style, body, height) in [
        ("", "<div style='height:200px'></div>", 200),
        ("", "<div style='height:180px;margin:10px 0'></div>", 200),
        ("body{padding:5px 0 15px}", "<p>text</p>", 40),
        ("", "<div style='height:20px'><div style='height:90px'></div></div>", 90),
        ("", "<div style='position:absolute;top:400px;width:5px;height:5px'></div>", 405),
        ("", "<div style='position:fixed;top:400px;width:5px;height:5px'></div><p>text</p>", 20),
        ("", "", 1),
    ] {
        assert_eq!(page(style, body).1.height, height, "{style} {body}");
    }
}

#[test]
fn ink_is_painted_and_needs_no_scrolling() {
    let plain = page("", &format!("<div id=p style='{BOX}'><p>text</p></div>"));
    for ink in [
        "text-shadow:0 300px red, 400px 0 blue",
        "text-decoration:underline;text-underline-offset:300px",
        "text-decoration:overline 90px",
    ] {
        let own = page("", &format!("<div id=p style='{BOX}{ink}'><p>text</p></div>"));
        assert_eq!(area(&own), area(&plain), "{ink}");
        // The page itself does not get longer for it either.
        let last = page("", &format!("<p style='{ink}'>text</p>"));
        assert_eq!((last.1.height, last.1.viewport_scroll_width), (20, 300), "{ink}");
        let run = &last.1.runs[0];
        let [above, below] = run.reach();
        let ink_below = run.y + run.height() + below;
        assert!(ink_below > 20 || above > 20 || ink.contains("shadow") && run.shadows.is_some(), "{ink}: {above} {below}");
    }
}

#[test]
fn boxes_without_an_area_need_no_scrolling_but_their_content_does() {
    let inside = |content: &str| area(&page("", &format!("<div id=p style='position:relative;{BOX}'>{content}</div>")));
    for side in ["width:0;height:30px", "width:30px;height:0", "width:0;height:0;margin:0 80px 80px 0"] {
        assert_eq!(inside(&format!("<div style='position:absolute;left:300px;top:200px;{side}'></div>")), (100, 50), "{side}");
        assert_eq!(inside(&format!("<div style='position:absolute;left:300px;top:200px;{side}'><div style='width:9px;height:7px'></div></div>")), (309, 207), "{side}");
    }
    assert_eq!(inside("<div style='position:absolute;left:300px;top:200px;width:30px;height:30px'></div>"), (330, 230));
    // A flex item counts with its margins even then.
    assert_eq!(area(&page("", &format!("<div id=p style='display:flex;{BOX}'><div style='flex:none;width:0;height:0;margin:70px 0 0 130px'></div></div>"))), (130, 70));
}

#[test]
fn a_moved_element_counts_where_it_is_seen() {
    let inside = |content: &str| area(&page("", &format!("<div id=p style='position:relative;{BOX}'>{content}</div>")));
    assert_eq!(inside("<div style='position:absolute;left:200px;top:0;width:60px;height:10px;transform:translateX(-200px)'>a</div>"), (100, 50));
    assert_eq!(inside("<div style='position:absolute;left:0;top:0;width:60px;height:10px;transform:translate(90px,70px)'></div>"), (150, 80));
}

#[test]
fn inline_elements_count_with_their_edges() {
    for enabled in [false, true] {
        let mut doc = crate::html::parse("<!doctype html><html><body style='margin:0'><span style='position:relative;top:100px;left:280px;padding:0 30px 40px 0;border-bottom:2px solid'>A</span></body></html>");
        doc.scripting_enabled = enabled;
        let layout = build_viewport(&doc, 300, 200, 1.0, &HashMap::new(), &HashMap::new());
        let run = &layout.runs[0];
        assert!(run.y > 100 && layout.height >= run.y + run.height() + 42, "{}", layout.height);
        assert_eq!(layout.viewport_scroll_width, 280 + 12 + 30);
    }
}
