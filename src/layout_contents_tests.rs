//! Pages with elements that make no box, against pages without them.
use super::super::*;

const LOOK: &str = "body{margin:0}.c{display:contents;margin:30px;border:9px solid red;padding:7px;background:red;opacity:.5;overflow:hidden;position:relative;width:10px;z-index:4;transform:translate(9px,9px)}\
    i,b,u{font-style:normal;font-weight:400;text-decoration:none}";

fn page(css: &str, body: &str) -> (Document, Layout) {
    let doc = crate::html::parse(&format!("<!doctype html><html><head><style>{LOOK}{css}</style></head><body>{body}</body></html>"));
    let page = layout(&doc, 400);
    (doc, page)
}

/// Texts and boxes with their places, by the ids of the elements.
fn seen(css: &str, body: &str) -> (Vec<(String, i32, i32)>, Vec<String>, i32) {
    let (doc, page) = page(css, body);
    let mut boxes: Vec<String> = (0..doc.nodes.len()).filter_map(|node| {
        let id = doc.attr(node, "id")?;
        Some(format!("{id} {:?}", page.border_rects[node].as_ref().map(|rect| (rect.x, rect.y, rect.width, rect.height))))
    }).collect();
    boxes.sort();
    (page.runs.iter().map(|run| (run.text.clone(), run.x, run.y)).collect(), boxes, page.height)
}

/// `<c>` and `</c>` stand for the element without a box.
fn same(css: &str, body: &str) {
    let with = seen(css, &body.replace("<c>", "<div class=c>").replace("</c>", "</div>"));
    let twice = seen(css, &body.replace("<c>", "<div class=c><span class=c>").replace("</c>", "</span></div>"));
    let without = seen(css, &body.replace("<c>", "").replace("</c>", ""));
    assert!(!without.0.is_empty(), "{body}");
    assert_eq!(with, without, "{css} {body}");
    assert_eq!(twice, without, "{css} {body}");
}

#[test]
fn children_stand_where_the_element_would_be() {
    same("", "<p id=a>one</p><c><p id=b>two</p>three</c><p id=d>four</p>");
    same("", "a <c>b <b id=b>c</b></c><u>d</u><c>e</c>");
    same("#a{width:50%}", "<div id=o style='width:200px'><c><div id=a>one</div></c></div>");
    same("", "<c><p id=a>one</p></c>");
    same("p{margin:10px 0}", "<div id=o><c><p id=a>one</p></c><p id=b>two</p></div>");
    same("#f{float:left;width:50px;height:50px}", "<c><div id=f></div></c><c>one two</c>");
    same("#a{position:absolute;left:5px;top:6px}", "<div id=o style='position:relative;margin:20px'>x<c><span id=a>one</span></c></div>");
    same("", "<ul><c><li id=a>one</li></c><li id=b>two</li></ul>");
}

#[test]
fn children_are_items_of_the_container_around() {
    let items = "<c><i id=a>one</i><b id=b>two</b></c><u id=d>three</u>";
    for css in ["#o{display:flex}", "#o{display:flex;gap:10px;flex-direction:column}", "#o{display:flex}#a{order:3}#d{order:1}", "#o{display:flex}#a{flex:1}#b{margin-left:auto}",
        "#o{display:inline-flex}", "#o{display:grid}", "#o{display:grid;grid-template-columns:100px 1fr}", "#o{display:grid;grid-template-columns:1fr 1fr}#b{order:-1}", "#o{display:inline-grid;grid-template-columns:50px 60px}"] {
        same(css, &format!("<div id=o>{items}</div>"));
        same(css, &format!("<div id=o>{items}</div>").replace("<c>", "<c>text "));
    }
}

#[test]
fn children_are_parts_of_the_table_around() {
    let css = "table{border-spacing:0}td{padding:0}";
    same(css, "<table id=o><tbody><c><tr id=r><td id=a>one</td><td id=b>two</td></tr></c><tr><td id=d>three</td><td>four</td></tr></table>");
    for body in ["<table id=o><tr class=c><td id=a>one</td><td id=b>two</td></table>", "<table id=o><tbody class=c><tr><td id=a>one</td><td id=b>two</td></table>"] {
        let found = seen(css, body);
        assert_eq!(found.1[..2], seen(css, "<table id=o><tr><td id=a>one</td><td id=b>two</td></table>").1[..2], "{body}");
    }
}

#[test]
fn links_labels_and_events_go_on_by_the_document() {
    let (doc, page) = page("#o{display:flex}", "<div id=o><a id=a class=c href='#x'><i id=i>one</i>two</a></div><label id=l class=c>three<input id=n type=checkbox></label>");
    let by_id = |id: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id));
    let at = |word: &str| { let run = page.runs.iter().find(|run| run.text.trim() == word).unwrap(); (run.x + 2, run.y + 2) };
    let ((x, y), (u, v), (s, t)) = (at("one"), at("two"), at("three"));
    assert_eq!([page.link_node_at(x, y), page.link_node_at(u, v)], [by_id("a"); 2]);
    assert_eq!([page.element_node_at(x, y), page.element_node_at(u, v), page.element_node_at(s, t)], [by_id("i"), by_id("a"), by_id("l")]);
    assert_eq!(page.control_at(s, t), by_id("n"));
    assert_eq!(page.link_node_at(s, t), None);
}

#[test]
fn a_closed_details_keeps_its_content_hidden() {
    let texts = |body: &str| seen("summary{list-style:none}", body).0.into_iter().map(|run| run.0.trim().to_owned()).collect::<Vec<_>>();
    assert_eq!(texts("<details class=c><summary>one</summary>two</details>three"), ["one", "three"]);
    assert_eq!(texts("<details class=c open><summary>one</summary>two</details>three"), ["one", "two", "three"]);
    assert_eq!(texts("<details><summary class=c>one</summary><p class=c>two</details>three"), ["one", "three"]);
    assert_eq!(texts("<style class=c>x{}</style><script class=c>var y</script>three"), ["three"]);
}

#[test]
fn a_flow_root_holds_its_floats_and_margins() {
    let css = "#f{float:left;width:50px;height:40px}p{margin:10px 0}";
    let inside = "<div id=f></div><p id=p>one</p>";
    assert_eq!(seen(css, &format!("<div id=o style='display:flow-root'>{inside}</div><div id=n>two</div>")),
        seen(css, &format!("<div id=o style='overflow:hidden'>{inside}</div><div id=n>two</div>")));
    assert_ne!(seen(css, &format!("<div id=o>{inside}</div><div id=n>two</div>")).1,
        seen(css, &format!("<div id=o style='display:flow-root'>{inside}</div><div id=n>two</div>")).1);
}

#[test]
fn a_grid_and_a_table_stand_in_a_line() {
    let place = |found: &(Vec<(String, i32, i32)>, Vec<String>, i32), word: &str| found.0.iter().find(|run| run.0.trim() == word).map(|run| (run.1, run.2)).unwrap();
    for (css, body) in [
        ("#o{display:inline-grid;grid-template-columns:50px 50px}", "a<div id=o><i>one</i><b>two</b><u>three</u></div>z"),
        ("#o{display:inline-table;border-spacing:0}td{padding:0}", "a<table id=o><tr><td>one<td>two<tr><td>three</table>z"),
    ] {
        let found = seen(css, body);
        let y = place(&found, "a").1;
        // The line stands on the first row.
        for word in ["one", "two", "z"] { assert_eq!(place(&found, word).1, y, "{css} {word}"); }
        assert!(place(&found, "three").1 > y && place(&found, "z").0 > place(&found, "two").0 && place(&found, "one").0 >= 12, "{css}");
    }
    // Without content the lower edge stands on the line.
    let found = seen("#o{display:inline-grid;width:20px;height:50px}", "a<div id=o></div>z");
    assert!(place(&found, "a").1 > 30, "{found:?}");
}

#[test]
fn many_elements_without_boxes_nest_and_follow_each_other() {
    let deep = format!("{}one{}", "<div class=c>".repeat(3000), "</div>".repeat(3000));
    assert_eq!(seen("", &deep).0, seen("", "one").0);
    let wide = "<div class=c><i>x</i></div>".repeat(3000);
    assert_eq!(seen("#o{display:flex;flex-wrap:wrap}", &format!("<div id=o>{wide}</div>")).2, seen("#o{display:flex;flex-wrap:wrap}", &format!("<div id=o>{}</div>", "<i>x</i>".repeat(3000))).2);
}

/// The edges and limits of a container belong to it and not to its text.
#[test]
fn the_text_of_a_flex_container_has_no_edges() {
    for css in ["padding:0 20px;border:3px solid red", "min-width:30px;padding:0 40px", "max-width:300px;padding:0 50px"] {
        let text = seen(&format!("#o{{display:inline-flex;{css}}}"), "<div id=o>some words</div>");
        let item = seen(&format!("#o{{display:inline-flex;{css}}}"), "<div id=o><i>some words</i></div>");
        assert_eq!(text, item, "{css}");
    }
}
