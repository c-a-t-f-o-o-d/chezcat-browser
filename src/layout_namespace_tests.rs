//! Elements of other namespaces that share a name with an element of HTML.
//! https://dom.spec.whatwg.org/#concept-element-local-name
use super::*;

const OTHER: &str = "xmlns='urn:example:other'";

fn page(body: &str) -> (Document, Layout) {
    let text = format!("<html xmlns='http://www.w3.org/1999/xhtml'><head><style>body{{margin:0}}</style></head><body>{body}</body></html>");
    let doc = crate::html::xml::parse_page(&text, None, false, &|| Ok(())).unwrap().0;
    let page = build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new());
    (doc, page)
}
fn words(page: &Layout) -> Vec<String> {
    page.runs.iter().map(|run| run.text.trim().to_string()).filter(|text| !text.is_empty()).collect()
}

#[test]
fn names_of_html_mean_nothing_in_other_namespaces() {
    for name in ["iframe", "object", "style", "script", "title", "template", "head", "datalist", "link", "meta", "base", "noscript"] {
        let (_, other) = page(&format!("<p>a <{name} {OTHER}>inside</{name}> b</p>"));
        assert!(words(&other).join(" ").contains("inside"), "{name}: {:?}", words(&other));
        // The element of HTML keeps its rules.
        if name != "noscript" {
            let (_, html) = page(&format!("<p>a <{name}>inside</{name}> b</p>"));
            assert!(!words(&html).join(" ").contains("inside"), "{name}: {:?}", words(&html));
        }
    }
}

#[test]
fn pictures_and_breaks_are_elements_of_html_alone() {
    let pictures = |page: &Layout| page.items.iter().filter(|item| matches!(item, PaintItem::Image { .. })).count();
    let (_, other) = page(&format!("<p>a<img {OTHER}>text</img>b</p>"));
    assert_eq!((pictures(&other), words(&other).concat()), (0, "atextb".to_string()));
    // A break ends a line only in HTML.
    let lines = |body: &str| { let page = page(body).1; let mut rows: Vec<i32> = page.runs.iter().filter(|run| !run.text.trim().is_empty()).map(|run| run.y).collect(); rows.dedup(); rows.len() };
    assert_eq!((lines("<p>a<br/>b</p>"), lines(&format!("<p>a<br {OTHER}/>b</p>"))), (2, 1));
    assert_eq!(lines(&format!("<div style='float:left'>a<br {OTHER}/>b</div>")), 1);
    // As an item of a flex container or a grid it is a box with its text.
    for display in ["flex", "grid", "table"] {
        let (_, page) = page(&format!("<div style='display:{display}'><style {OTHER}>one</style></div>"));
        assert_eq!(words(&page), ["one"], "{display}");
    }
}

#[test]
fn parts_of_a_drawing_need_a_drawing() {
    let svg = "xmlns='http://www.w3.org/2000/svg'";
    let (doc, page) = page(&format!("<p>a<g {svg}>lost<rect width='10' height='10'>this</rect></g>b</p><div style='display:flex'><text {svg}>no</text><i>yes</i></div><p>c<svg {svg} width='20' height='10'><rect width='5' height='5'/></svg></p>"));
    assert_eq!(words(&page).concat(), "abyesc");
    // A drawing in the same page stays a picture.
    let root = (0..doc.nodes.len()).find(|&node| matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "svg")).unwrap();
    assert!(page.border_rects[root].is_some());
}
