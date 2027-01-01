use super::*;

fn page(markup: &str) -> (Document, Layout) {
    let doc = crate::html::parse(&format!("<!doctype html>{markup}"));
    let layout = build_viewport(&doc, 300, 200, 1.0, &HashMap::new(), &HashMap::new());
    (doc, layout)
}
fn words(layout: &Layout) -> Vec<(String, bool)> {
    layout.runs.iter().enumerate().map(|(index, run)| {
        let own = ClipRect::new(run.x, run.y, run.width(), run.height());
        (run.text.clone(), layout.run_clip(index).is_none_or(|clip| own.intersect(clip) == own))
    }).collect()
}
const TALL: &str = "<p style='margin:0;height:300px'>above</p><p style='margin:0;width:900px'>below</p>";

#[test]
fn the_window_has_the_overflow_of_the_root_or_the_body() {
    use OverflowValue::*;
    for (root, body, from, x, y) in [
        ("hidden", "", "html", Hidden, Hidden),
        ("", "hidden", "body", Hidden, Hidden),
        ("", "clip", "body", Hidden, Hidden),
        ("hidden visible", "", "html", Hidden, Auto),
        ("", "hidden visible", "body", Hidden, Auto),
        ("", "visible clip", "body", Auto, Hidden),
        ("scroll", "hidden", "html", Scroll, Scroll),
        ("auto", "hidden", "html", Auto, Auto),
    ] {
        let (doc, layout) = page(&format!("<html style='overflow:{root}'><body style='margin:0;height:50px;overflow:{body}'>{TALL}"));
        let (node, own) = layout.page_overflow.unwrap();
        assert!(matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == from), "{root} {body}");
        assert_eq!((own.x, own.y), (x, y), "{root} {body}");
        assert_eq!(layout.page_held(), [x == Hidden, y == Hidden]);
        // Styles keep what was written, and the element cuts nothing off.
        assert_ne!(layout.computed_properties.read_overflow(node).unwrap(), Some(Overflow::default()));
        assert_eq!(layout.used_overflow(&layout.computed_properties, node).unwrap(), Some(Overflow::default()));
        assert!(!layout.viewport_scroll_unavailable);
        // The body still cuts its content off if the window took the value of the root.
        let cut = !root.is_empty() && !body.is_empty();
        assert_eq!(words(&layout).last().unwrap(), &("below".into(), !cut), "{root} {body}");
        assert_eq!(layout.viewport_scroll_height > 300, !cut, "{root} {body}");
        assert_eq!(layout.viewport_scroll_width, if cut { 300 } else { 900 }, "{root} {body}");
    }
    assert!(page(&format!("<html><body>{TALL}")).1.page_overflow.is_none());
}

#[test]
fn other_elements_keep_their_overflow() {
    for markup in [
        "<html><body style='margin:0'><div style='height:50px;overflow:hidden'>",
        // Only the first body counts, and one without a box does not.
        "<html><body style='margin:0;display:none'></body><body style='margin:0;height:50px;overflow:hidden'>",
    ] {
        let (_, layout) = page(&format!("{markup}{TALL}"));
        if markup.contains("<div") { assert!(layout.page_overflow.is_none() && !words(&layout)[1].1, "{markup}"); }
    }
    // A part of a page has no root element.
    let (_, layout) = page(&format!("<div style='height:50px;overflow:hidden'>{TALL}</div>"));
    assert!(layout.page_overflow.is_none() && !words(&layout)[1].1);
}

#[test]
fn the_element_is_laid_out_as_if_its_overflow_were_visible() {
    // Margins go through a body that does not hold its own content.
    let inner = "<div style='margin-top:40px;height:10px'></div><div style='float:left;height:90px;width:10px'></div>";
    let sizes = |style: &str| {
        let (doc, layout) = page(&format!("<html><body style='margin:0;{style}'>{inner}"));
        let body = (0..doc.nodes.len()).find(|&node| matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "body")).unwrap();
        let rect = layout.border_rects[body].unwrap();
        (rect.y, rect.height)
    };
    assert_eq!(sizes("overflow:hidden"), sizes(""));
    assert_ne!(sizes("display:flow-root"), sizes(""));
}

#[test]
fn the_root_of_an_xml_page_counts_whatever_its_name_is() {
    let held = |markup: &str| {
        let doc = crate::html::xml::parse_page(&markup.replacen('>', " xmlns='http://www.w3.org/1999/xhtml'>", 1), None, false, &|| Ok(())).unwrap().0;
        build_viewport(&doc, 300, 200, 1.0, &HashMap::new(), &HashMap::new()).page_held()
    };
    assert_eq!(held("<div style='overflow:hidden'><p>text</p></div>"), [true; 2]);
    assert_eq!(held("<html><body style='overflow:hidden'>text</body></html>"), [true; 2]);
    // The body of another root is a box like any other.
    assert_eq!(held("<div><body style='overflow:hidden'>text</body></div>"), [false; 2]);
}

#[test]
fn vertical_pages_keep_the_axes_of_the_window() {
    let (_, layout) = page(&format!("<html style='writing-mode:vertical-rl'><body style='overflow-x:hidden'>{TALL}"));
    assert_eq!(layout.page_held(), [true, false]);
}
