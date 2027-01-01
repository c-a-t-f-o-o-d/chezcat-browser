//! Pages with first letters against the same pages with elements around them.
//! Letters are 12 pixels wide at 16 pixels.
use super::*;

const BASE: &str = "body{margin:0;font:16px/20px serif}p{margin:0}";

fn document(style: &str, body: &str) -> Document { crate::html::parse(&format!("<!doctype html><style>{BASE}{style}</style><body>{body}")) }

fn page(doc: &Document, zoom: f32) -> ViewportLayout { build_viewport(doc, 400, 400, zoom, &HashMap::new(), &HashMap::new()).viewport }

/// Everything that shows, without the nodes that it belongs to.
fn picture(page: &ViewportLayout) -> Vec<String> {
    let groups = page.opacity_groups.iter().map(|group| format!("{} {} {}", group.start, group.end, group.opacity));
    page.items.iter().enumerate().filter_map(|(index, item)| {
        let clip = page.paint_clip(index);
        Some(match item {
            PaintItem::Text(run) => {
                let run = &page.runs[*run];
                format!("{:?} {} {} {} {} {:x} {} {clip:?}", run.shaped.as_ref().map_or_else(|| run.text.clone(), |shape| shape.pictures()), run.x, run.y, run.width(), run.height(), run.color, run.lines.is_some())
            }
            PaintItem::Rect { x, y, width, height, color, .. } => format!("{x} {y} {width} {height} {color:x} {clip:?}"),
            PaintItem::RoundedRect { x, y, width, height, color, radius, .. } => format!("{x} {y} {width} {height} {color:x} {radius} {clip:?}"),
            PaintItem::HitBox { .. } => return None,
            _ => String::from("other"),
        })
    }).chain(groups).chain([page.height.to_string()]).collect()
}

/// A page with a rule for first letters looks as if an element was there.
fn same(rule: &str, style: &str, bodies: [&str; 2]) {
    let pages = [document(&format!("{style}p::first-letter{{{rule}}}"), bodies[0]), document(&format!("{style}x{{{rule}}}"), bodies[1])];
    for zoom in [1., 1.5] {
        let [letter, element] = pages.each_ref().map(|doc| page(doc, zoom));
        assert_eq!(picture(&letter), picture(&element), "{rule} {style} {bodies:?} {zoom}");
        known(&pages[0], &letter);
    }
}

/// Everything in a layout names nodes of the document.
fn known(doc: &Document, page: &ViewportLayout) {
    let count = doc.nodes.len();
    assert!(page.runs.iter().all(|run| run.node < count) && page.hits.iter().chain(&page.raw_hits).all(|hit| hit.node < count));
    assert!(page.items.iter().all(|item| match item {
        PaintItem::Rect { node, .. } | PaintItem::RoundedRect { node, .. } | PaintItem::Background { node, .. } | PaintItem::Image { node, .. } | PaintItem::HitBox { node, .. } => *node < count,
        _ => true,
    }));
    assert_eq!([page.border_rects.len(), page.client_boxes.len(), page.offset_unavailable.len(), page.offset_parents.len()], [count; 4]);
    for run in &page.runs {
        // The number of a list item belongs to the element.
        let NodeKind::Text(text) = &doc.nodes[run.node].kind else { continue };
        assert!(text.contains(run.text.trim()), "{:?}", run.text);
    }
}

const LONG: &str = "bcd efgh ijkl mnop qrst uvwx yz ab cd ef gh ij kl mn op qr st uv wx yz";

#[test]
fn a_first_letter_looks_like_an_element_in_its_place() {
    let (own, other) = (format!("<p>A{LONG}</p><p>x</p>"), format!("<p><x>A</x>{LONG}</p><p><x>x</x></p>"));
    for rule in ["color:red", "font-size:32px", "font-size:200%;line-height:1", "background:lime", "padding:3px 5px;background:lime", "margin-left:-7px;margin-right:9px", "border:2px solid red",
        "float:left", "float:left;font-size:48px;line-height:40px;padding:3px;color:red;background:lime", "float:right;margin:4px;border:1px solid", "vertical-align:super", "vertical-align:-5px;font-size:10px",
        "letter-spacing:4px", "opacity:.5", "float:left;opacity:.5;background:red", "background:lime;border-radius:5px", "font-weight:bold", "text-transform:uppercase", "border:solid", "visibility:hidden"] {
        for style in ["", "p{width:130px}", "p{width:130px;text-align:justify}", "p{width:130px;text-align:right}", "p{width:90px;direction:rtl}", "p{display:inline-block}", "p{float:left;width:min-content}",
            "p{width:max-content;border:1px solid}", "p{text-indent:20px}", "p{writing-mode:vertical-rl;height:130px}", "p{width:100px;height:50px;overflow:hidden}", "p{opacity:.5}", "p{position:relative;left:5px;top:3px}"] {
            same(rule, style, [&own, &other]);
        }
    }
}

#[test]
fn a_first_letter_is_found_in_every_place() {
    for (own, other) in [
        ("<p>  \u{201c}Ab cd</p>", "<p>  <x>\u{201c}A</x>b cd</p>"), ("<p><b>A</b>b cd</p>", "<p><b><x>A</x></b>b cd</p>"), ("<p><b>A</b> cd</p>", "<p><b><x>A</x></b> cd</p>"), ("<p>A</p>", "<p><x>A</x></p>"),
        ("<p>A bc</p>", "<p><x>A</x> bc</p>"), ("<ul><li><p>Ab</p></ul>", "<ul><li><p><x>A</x>b</p></ul>"), ("<p><a href=x>Ab</a></p>", "<p><a href=x><x>A</x>b</a></p>"),
        ("<p><span style=float:left>z</span>Ab</p>", "<p><span style=float:left>z</span><x>A</x>b</p>"), ("<table><tr><td><p>Ab</p></table>", "<table><tr><td><p><x>A</x>b</p></table>"),
        ("<div style=display:flex><p>Ab</p><p>cd</p></div>", "<div style=display:flex><p><x>A</x>b</p><p><x>c</x>d</p></div>"), ("<p>\u{5d0}\u{5d1}\u{5d2} ab</p>", "<p><x>\u{5d0}</x>\u{5d1}\u{5d2} ab</p>"),
        ("<div style=display:grid><p>Ab</p></div>", "<div style=display:grid><p><x>A</x>b</p></div>"), ("<p style=white-space:pre>  Ab\ncd</p>", "<p style=white-space:pre>  <x>A</x>b\ncd</p>"),
        ("<p style=position:absolute;left:9px>Ab</p>", "<p style=position:absolute;left:9px><x>A</x>b</p>"), ("<div style=display:contents><p>Ab</p></div>", "<div style=display:contents><p><x>A</x>b</p></div>"),
    ] {
        for rule in ["color:red;font-size:32px", "float:left;font-size:32px;background:lime"] { same(rule, "", [own, other]); }
    }
}

#[test]
fn an_initial_stands_beside_its_lines() {
    let doc = document("p{width:120px}p::first-letter{float:left;font-size:32px;line-height:40px;background:lime;padding-right:12px}", "<p>Abcd efgh ij klmnopqr</p>");
    let page = page(&doc, 1.);
    // The letter is 24 pixels wide with 12 behind it, and two lines high.
    let places: Vec<_> = page.runs.iter().map(|run| (run.text.as_str(), run.x, run.y / 20, run.separator_before)).collect();
    assert_eq!(places, [("A", 0, 0, ""), ("bcd", 36, 0, ""), ("efgh", 36, 1, " "), ("ij", 96, 1, " "), ("klmnopqr", 0, 2, " ")]);
    let back = page.items.iter().find_map(|item| match item { PaintItem::Rect { node, x, y, width, height, color: 0x00ff00, .. } => Some((*node, *x, *y, *width, *height)), _ => None });
    let text = page.runs[0].node;
    assert_eq!(back, Some((text, 0, 0, 36, 40)));
    assert!(page.runs.iter().all(|run| run.node == text));
    // A click there reaches the paragraph.
    let paragraph = doc.nodes.parent(text).unwrap();
    for x in [5, 30, 50] { assert_eq!(page.hit_at(x, 10).map(|hit| hit.node), Some(paragraph), "{x}"); }
}

#[test]
fn letters_of_blocks_in_blocks_lie_in_each_other() {
    let doc = document("div::first-letter{background:red;padding:5px}p::first-letter{background:lime;padding:3px;font-size:2em}", "<div><p>Ab</p></div>");
    let layout = page(&doc, 1.);
    let other = document("s{text-decoration:none;background:red;padding:5px}x{background:lime;padding:3px;font-size:2em}", "<div><p><s><x>A</x></s>b</p></div>");
    assert_eq!(picture(&layout), picture(&page(&other, 1.)));
    known(&doc, &layout);
}

#[test]
fn a_floating_letter_is_part_of_its_word() {
    for rule in ["", "float:left"] {
        let doc = document(&format!("p{{text-transform:capitalize}}p::first-letter{{color:red;{rule}}}"), "<p>hello you</p>");
        let layout = page(&doc, 1.);
        let shown: Vec<_> = layout.runs.iter().map(|run| (run.text.clone(), run.shaped.as_ref().map(|shape| shape.pictures()).unwrap_or_else(|| run.text.clone()))).collect();
        assert_eq!(shown, [("h", "H"), ("ello", "ello"), ("you", "You")].map(|(text, shown)| (text.to_string(), shown.to_string())), "{rule}");
        known(&doc, &layout);
    }
}

#[test]
fn a_letter_moves_with_the_box_that_scrolls() {
    let doc = document("p{width:120px;height:40px;overflow:auto}p::first-letter{background:lime}", &format!("<p>A{LONG}</p>"));
    let mut layout = page(&doc, 1.);
    let node = doc.nodes.parent(layout.runs[0].node).unwrap();
    let before = layout.runs[0].y;
    assert!(layout.set_nested_scroll(&doc, node, 20).unwrap());
    let back = layout.items.iter().find_map(|item| match item { PaintItem::Rect { y, color: 0x00ff00, .. } => Some(*y), _ => None });
    assert_eq!((layout.runs[0].y, back), (before - 20, Some(before - 20)));
}

#[test]
fn letters_in_drawings_have_their_boxes() {
    let svg = |inner: &str| format!("<svg width=200 height=100><foreignObject width=200 height=100><p>{inner}</p></foreignObject></svg>");
    let (own, other) = (document("p::first-letter{float:left;font-size:32px}", &svg("Abcd ef")), document("x{float:left;font-size:32px}", &svg("<x>A</x>bcd ef")));
    let [letter, element] = [&own, &other].map(|doc| page(doc, 1.));
    let inner = |page: &ViewportLayout| picture(&page.foreign.values().next().unwrap()[0].page);
    assert_eq!(inner(&letter), inner(&element));
    known(&own, &letter.foreign.values().next().unwrap()[0].page);
    known(&own, &letter);
}
