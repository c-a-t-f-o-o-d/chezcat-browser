//! Original marker symbol, native text and ownership witnesses.
use super::*;
#[test]
fn predefined_marker_layout_emits_distinct_symbols_without_changing_content_or_links() {
    for zoom in [0.5,1.0,2.0] {
        let d=crate::html::parse("<style>body{margin:0;padding:0}ul{margin:0;padding-left:40px}li{font-size:16px;color:#123456;line-height:24px}</style><ul><li id=disc style='list-style-type:disc'><a href='#one'>First</a></li><li id=circle style='list-style-type:circle'>Second</li><li id=square style='list-style-type:square'>Third</li></ul>");
        let p=build_viewport(&d,640,360,zoom,&HashMap::new(),&HashMap::new());
        for(name,symbol)in[("disc","\u{2022}"),("circle","\u{25e6}"),("square","\u{25aa}")] {
            let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap();
            let r=p.runs.iter().find(|r|r.node==n&&r.link.is_none()).expect("Native marker run");
            assert_eq!(r.text,symbol,"{name} at zoom{zoom}");assert_eq!(r.color,0x123456);assert!(r.width()>0);
            assert!(p.link_node_at(r.x+r.width()/2,r.y+r.height()/2).is_none());
        }
        let r=p.runs.iter().find(|r|r.text=="First").unwrap();assert_eq!(p.link_at(r.x+1,r.y+1),Some("#one"));
        assert_eq!(p.runs.iter().filter(|r|matches!(r.text.as_str(),"First"|"Second"|"Third")).count(),3);
    }
}
#[test]
fn predefined_marker_layout_decimal_none_and_hidden_controls() {
    let d=crate::html::parse("<ol start=-2><li>A</li><li value=7>B</li><li>C</li><li style='list-style-type:none'>D</li><li style='display:none'>Hidden</li></ol>");let p=layout(&d,640);
    for s in ["-2.","7.","8.","A","B","C","D"] {assert!(p.runs.iter().any(|r|r.text==s),"{s}");}
    assert!(!p.runs.iter().any(|r|r.text=="9."||r.text=="Hidden"));
}

/// Markers show the counter of the list, also where the boxes of a page are
/// laid out more than once or in another order.
#[test]
fn predefined_marker_layout_follows_the_counters_of_the_page() {
    let markers = |sheet: &str, body: &str| {
        let d = crate::html::parse(&format!("<!doctype html><style>li,i{{list-style-type:decimal}}{sheet}</style>{body}"));
        let p = layout(&d, 640);
        let mut runs: Vec<_> = p.runs.iter().filter(|run| run.text.ends_with('.')).map(|run| (run.y, run.x, run.text.clone())).collect();
        runs.sort();
        runs.into_iter().map(|run| run.2).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(markers("", "<ol reversed><li>a<li>b<li>c</ol>"), "3. 2. 1.");
    assert_eq!(markers("li{counter-increment:list-item 5}", "<ol start=3><li>a<li>b</ol>"), "7. 12.");
    assert_eq!(markers("ol{display:flex;flex-direction:column}li{padding:3px}", "<ol><li>a<li>b<li>c</ol>"), "1. 2. 3.");
    assert_eq!(markers("ol{display:flex;flex-direction:column-reverse}", "<ol><li>a<li>b<li>c</ol>"), "3. 2. 1.");
    assert_eq!(markers("li::first-line{color:red}li::first-letter{color:blue}", "<ol><li>ab<li>cd<ol><li>ef</ol><li>gh</ol>"), "1. 2. 1. 3.");
    assert_eq!(markers("p::before{content:'x';display:list-item;list-style:decimal}", "<div><p>a</p><p>b</p></div>"), "1. 1.");
    assert_eq!(markers("div{counter-reset:list-item 4}p::before{content:'x';display:list-item;list-style:decimal}", "<div><p>a</p><p>b</p></div>"), "5. 6.");
}

/// The place of a marker follows from its own text: what stands at the end of
/// it touches the item, and a space there keeps them apart.
#[test]
fn markers_are_texts_and_numbers_of_any_style() {
    let marker = |sheet: &str, item: &str| {
        let d = crate::html::parse(&format!("<!doctype html><style>body,ol{{margin:0;padding:0}}ol{{padding-left:200px}}@counter-style own{{symbols:'*';prefix:'<';suffix:'>'}}{sheet}</style><ol start=2><li {item}>item</ol>"));
        let p = layout(&d, 640);
        let item = p.runs.iter().find(|run| run.text == "item").unwrap().x;
        let runs: Vec<_> = p.runs.iter().filter(|run| run.x < item).collect();
        let end = runs.iter().map(|run| run.x + run.width()).max();
        (runs.iter().map(|run| run.text.as_str()).collect::<String>(), end.map_or(0, |end| item - end))
    };
    for (value, text, gap) in [("decimal", "2.", 12), ("hebrew", "\u{5d1}.", 12), ("cjk-decimal", "\u{4e8c}\u{3001}", 0), ("own", "<**>", 0), ("'->'", "->", 0), ("'-> '", "->", 12), ("symbols('a' 'b')", "b", 12),
        ("disclosure-open", "\u{25be}", 12), ("none", "", 0), ("''", "", 0), ("unknown", "2.", 12)] {
        assert_eq!(marker(&format!("li{{list-style-type:{value}}}"), ""), (text.into(), gap), "{value}");
        assert_eq!(marker(&format!("li{{list-style:inside;list-style:{value} outside}}"), ""), (text.into(), gap), "{value}");
    }
    for (kind, text) in [("1", "2."), ("a", "b."), ("A", "B."), ("i", "ii."), ("I", "II."), ("DISC", "\u{2022}"), ("circle", "\u{25e6}"), ("Square", "\u{25aa}"), ("none", ""), ("x", "2."), ("", "2.")] {
        assert_eq!(marker("", &format!("type='{kind}'")).0, text, "{kind}");
    }
    assert_eq!(marker("li{list-style-type:decimal}", "type=a").0, "2.", "a style sheet comes after the attribute");
}

#[test]
fn a_closed_arrow_points_along_the_text() {
    for (direction, arrow) in [("ltr", "\u{25b8}"), ("rtl", "\u{25c2}")] {
        let d = crate::html::parse(&format!("<!doctype html><ul dir={direction}><li style='list-style-type:disclosure-closed'>a</ul>"));
        assert!(layout(&d, 640).runs.iter().any(|run| run.text == arrow), "{direction}");
    }
}

/// Lists and their items have the styles of their `type` attributes, and only
/// the attribute of the list reaches all of its items.
#[test]
fn the_type_of_a_list_is_for_all_of_its_items() {
    let markers = |body: &str| {
        let d = crate::html::parse(&format!("<!doctype html>{body}"));
        let mut runs: Vec<_> = layout(&d, 640).runs.iter().filter(|run| run.text != "x").map(|run| (run.y, run.text.clone())).collect();
        runs.sort();
        runs.into_iter().map(|run| run.1).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(markers("<ol type=A><li>x<li type=i>x<li>x</ol>"), "A. ii. C.");
    assert_eq!(markers("<ul type=square><li>x<li type=1>x</ul>"), "\u{25aa} 2.");
    assert_eq!(markers("<ol type=square><li>x</ol><ul type=a><li>x</ul>"), "1. \u{2022}");
}
