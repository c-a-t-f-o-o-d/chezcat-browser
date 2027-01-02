//! Boxes before and behind the content of elements in a finished layout.
use super::*;

const PLAIN: &str = "body{margin:0}p,div,ul{margin:0;padding:0}";

/// The texts with their places, and the boxes of the elements that have an id.
fn page(sheet: &str, body: &str) -> (Document, Layout) {
    let doc = crate::html::parse(&format!("<!doctype html><style>{PLAIN}{sheet}</style><body>{body}"));
    let page = layout(&doc, 400);
    (doc, page)
}

fn seen(sheet: &str, body: &str) -> String {
    let (doc, page) = page(sheet, body);
    let boxes = (0..doc.nodes.len()).filter_map(|node| {
        let rect = page.border_rects[node].as_ref()?;
        Some(format!("{}:{},{} {}x{}", doc.attr(node, "id")?, rect.x, rect.y, rect.width, rect.height))
    });
    boxes.chain(page.runs.iter().map(|run| format!("{}@{},{}", run.text, run.x, run.y - 1))).collect::<Vec<_>>().join(" ")
}

#[test]
fn generated_text_stands_in_the_lines() {
    assert_eq!(seen("b::before{content:'<'}b::after{content:'>'}", "<p>a<b id=b>c</b>d</p>"), "a@0,0 <@12,0 c@24,0 >@36,0 d@48,0");
    // White space goes together over the edges of the boxes.
    assert_eq!(seen("p::before{content:'a '}p::after{content:' b'}", "<p> c </p>"), "a@0,0 c@24,0 b@48,0");
    assert_eq!(seen("p::after{content:'a\\a b';white-space:pre}", "<p></p>"), "a@0,0 b@0,20");
    // Generated text wraps like any other.
    assert_eq!(seen("p{width:60px}p::after{content:' bbb ccc'}", "<p>aaa</p>"), "aaa@0,0 bbb@0,20 ccc@0,40");
}

#[test]
fn boxes_take_part_like_elements() {
    assert_eq!(seen("#p::before{content:'';display:block;height:30px}", "<p id=p>x</p>"), "p:0,0 400x50 x@0,30");
    assert_eq!(seen("#p::before{content:'a';display:inline-block;width:50px;height:30px;vertical-align:top}", "<p id=p>x</p>"), "p:0,0 400x30 a@0,0 x@50,0");
    assert_eq!(seen("#p::before{content:'a';float:right}", "<p id=p>x</p>"), "p:0,0 400x20 a@388,0 x@0,0");
    assert_eq!(seen("#p{display:flex;gap:10px}#p::before{content:'a'}#p::after{content:'b';margin-left:auto}", "<p id=p><i>x</i></p>"), "p:0,0 400x20 a@0,0 x@22,0 b@388,0");
    assert_eq!(seen("#p{display:flex}#p::after{content:'b';order:-1}", "<p id=p><i>x</i></p>"), "p:0,0 400x20 x@12,0 b@0,0");
    assert_eq!(seen("#p{display:grid;grid-template-columns:100px 100px}#p::before{content:'a'}", "<div id=p><i>x</i></div>"), "p:0,0 400x20 a@0,0 x@100,0");
    assert_eq!(seen("#p{position:relative}#p::after{content:'a';position:absolute;right:0;bottom:-5px}", "<p id=p>x</p>"), "p:0,0 400x20 x@0,0 a@388,5");
    assert_eq!(seen("#p::after{content:'a';position:relative;left:7px;top:3px}", "<p id=p>x</p>"), "p:0,0 400x20 x@0,0 a@19,3");
    assert_eq!(seen("#p::after{content:'a';display:inline-block;transform:translate(10px,5px)}", "<p id=p>x</p>"), "p:0,0 400x20 x@0,0 a@22,5");
    assert_eq!(seen("p::before{content:'a';display:table-cell;width:40px}", "<p>x</p>"), seen("s{display:table-cell;width:40px}", "<p><s>a</s>x</p>"));
}

/// An element as wide as its content has room for the generated part.
/// Positioned content anywhere on the page leaves texts in the order of the
/// document, which selections and searches follow.
#[test]
fn texts_keep_their_order_beside_positioned_content() {
    let texts = |sheet: &str| page(sheet, "<p>x <u>u</u></p><p>y</p><i style='position:absolute'>z</i>").1.runs.iter().map(|run| run.text.clone()).collect::<Vec<_>>().join(" ");
    assert_eq!(texts("p::before{content:'a'}p::after{content:'b'}"), "a x u b a y b z");
    assert_eq!(texts("p::before{content:'a';position:absolute}"), "a x u a y z");
    assert_eq!(texts("p::before{content:'ab'}p::first-letter{color:red}"), "a b x u a b y z");
}

#[test]
fn generated_text_counts_for_widths() {
    assert_eq!(seen("#p{display:inline-block}#p::before{content:'aa'}#p::after{content:'bbb'}", "<div id=p>x</div>"), "p:0,0 72x20 aa@0,0 x@24,0 bbb@36,0");
    assert_eq!(seen("#p{float:left}#p::before{content:'';padding-left:30px}", "<div id=p>x</div>"), seen("#p{float:left}i{padding-left:30px}", "<div id=p><i></i>x</div>"));
}

#[test]
fn an_empty_element_shows_its_boxes() {
    assert_eq!(seen("#p::before{content:'a'}", "<p id=p></p>"), "p:0,0 400x20 a@0,0");
    assert_eq!(seen("#p::before{content:''}", "<p id=p></p>"), "p:0,0 400x0");
    assert_eq!(seen("#p::before{content:'';display:inline-block;width:10px;height:10px;background:red}", "<div id=p></div>"), "p:0,0 400x20");
}

#[test]
fn display_contents_and_hidden_elements() {
    assert_eq!(seen("b{display:contents}b::before{content:'a'}", "<p><b>x</b></p>"), "a@0,0 x@12,0");
    assert_eq!(seen("p::before{content:'a';display:contents;color:red}", "<p>x</p>"), "a@0,0 x@12,0");
    assert_eq!(seen("b{visibility:hidden}b::before{content:'a';visibility:visible}", "<p><b>x</b></p>"), "a@0,0");
}

#[test]
fn first_letters_and_lines_see_generated_text() {
    let colors = |sheet: &str, body: &str| {
        let (_, page) = page(sheet, body);
        page.runs.iter().map(|run| format!("{}#{:x}", run.text, run.color)).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(colors("p{color:#000001}p::before{content:'ab'}p::first-letter{color:#000002}", "<p>cd</p>"), "a#2 b#1 cd#1");
    // A letter in another box than the punctuation before it has no style.
    assert_eq!(colors("p{color:#000001}p::before{content:'\"'}p::first-letter{color:#000002}", "<p>cd</p>"), "\"#1 cd#1");
    assert_eq!(colors("p{color:#000001;width:60px}p::before{content:'ab'}p::first-line{color:#000002}", "<p> cd ef</p>"), "ab#2 cd#2 ef#1");
    assert_eq!(colors("p{color:#000001;width:60px}p::after{content:' ef'}p::first-line{color:#000002}", "<p>ab cd</p>"), "ab#2 cd#2 ef#1");
    assert_eq!(colors("p{color:#000001}p::before{content:'ab';color:#000003}p::first-line{color:#000002}", "<p>cd</p>"), "ab#3 cd#2");
}

#[test]
fn a_box_belongs_to_its_element_for_the_pointer() {
    let (doc, page) = page("a::after{content:'>>'}#p::before{content:'';display:block;height:40px;background:#123456}", "<p><a id=a href=x>y</a></p><p id=p>z</p>");
    let node = |id: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
    assert_eq!((page.link_at(18, 10), page.link_at(30, 10), page.link_at(50, 10)), (Some("x"), Some("x"), None));
    assert_eq!(page.element_node_at(30, 10), Some(node("a")));
    assert_eq!(page.element_node_at(30, 40), Some(node("p")));
}

/// Boxes that scroll take their generated content along, and it stays inside.
#[test]
fn generated_content_scrolls_with_its_element() {
    let sheet = "#s{overflow:auto;height:40px;width:100px}#s::before{content:'a';display:block;height:30px;background:#123456}#s::after{content:'b';display:block;height:60px}#t::before{content:'c'}";
    let (doc, mut page) = page(sheet, "<div id=s><p id=t>x</p></div>");
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("s")).unwrap();
    let places = |page: &Layout| page.runs.iter().map(|run| (run.text.clone(), run.y - 1)).collect::<Vec<_>>();
    let before = places(&page);
    assert_eq!(before.iter().map(|run| run.1).collect::<Vec<_>>(), [0, 30, 30, 50]);
    assert!(page.set_nested_scroll(&doc, node, 25).unwrap());
    assert_eq!(places(&page), before.iter().map(|(text, y)| (text.clone(), y - 25)).collect::<Vec<_>>());
    let top = page.items.iter().find_map(|item| match item { PaintItem::Rect { y, color: 0x123456, .. } => Some(*y), _ => None });
    assert_eq!(top, Some(-25));
    for run in 0..page.runs.len() { assert_eq!(page.run_clip(run).map(|clip| (clip.top, clip.bottom)), Some((0, 40)), "{run}"); }
}

/// The same for the boxes of first lines and first letters.
#[test]
fn lines_and_letters_scroll_with_their_element() {
    let (doc, mut page) = page("#s{overflow:auto;height:40px;width:100px}p{height:200px}p::first-line{color:red}p::first-letter{color:blue}", "<div id=s><p>abc <b id=b>d</b></p></div>");
    let node = |id: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
    assert!(page.set_nested_scroll(&doc, node("s"), 25).unwrap());
    assert!(page.runs.iter().all(|run| run.y == -24), "{:?}", page.runs.iter().map(|run| (&run.text, run.y)).collect::<Vec<_>>());
    assert_eq!(page.nested_scrollports_at(&doc, 5, 10, false), [node("s")]);
}

/// A page whose pictures have come: the size of each in the order of the boxes.
fn with_pictures(sheet: &str, body: &str, sizes: &[(usize, usize)]) -> (Document, Layout) {
    let doc = crate::html::parse(&format!("<!doctype html><style>body,p{{margin:0}}{sheet}</style><body>{body}"));
    let asked = crate::layout::build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new());
    let numbers: Vec<usize> = asked.background_sources().map(|(number, _)| number).collect();
    assert_eq!(numbers.len(), sizes.len());
    let sizes = numbers.into_iter().zip(sizes.iter().copied()).collect();
    let page = crate::layout::build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &sizes);
    (doc, page)
}

fn with_places(page: &Layout) -> String {
    let pictures = page.items.iter().filter_map(|item| match item { PaintItem::Image { x, y, width, height, .. } => Some(format!("[{x},{y} {width}x{height}]")), _ => None });
    pictures.chain(page.runs.iter().map(|run| format!("{}@{},{}", run.text, run.x, run.y - 1))).collect::<Vec<_>>().join(" ")
}

/// A picture stands on the line like an `img` element there.
#[test]
fn pictures_stand_in_the_lines() {
    for (content, parts) in [("url(a)", "<img src=a>"), ("'x' url(a) 'y'", "x<img src=a>y")] {
        for style in ["", "display:block;padding:5px;text-align:center", "float:right", "display:inline-block;width:200px;height:9px", "display:flex", "position:absolute;right:0;bottom:0", "vertical-align:top;font-size:32px", "white-space:nowrap;line-height:3"] {
            let (_, own) = with_pictures(&format!("#p::before{{content:{content};{style}}}"), "<p id=p>text</p>", &[(30, 50)]);
            let doc = crate::html::parse(&format!("<!doctype html><style>body,p{{margin:0}}s{{text-decoration:none;{style}}}</style><body><p id=p><s>{parts}</s>text</p>"));
            let image = (0..doc.nodes.len()).find(|&node| doc.attr(node, "src").is_some()).unwrap();
            let like = crate::layout::build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::from([(image, (30, 50))]));
            assert_eq!(with_places(&own), with_places(&like), "{content} {style}");
            assert!(with_places(&own).contains("30x50"), "{}", with_places(&own));
        }
    }
    // The box does not give the picture its size or its decoration.
    let (_, page) = with_pictures("p::before{content:url(a)url(b);display:block;width:100px;height:60px;border:1px solid}", "<p>x</p>", &[(30, 50), (20, 20)]);
    assert_eq!(with_places(&page), "[1,1 30x50] [31,31 20x20] x@0,62");
}

/// Nothing of a picture is there until it has come, and it is asked for even
/// where nobody sees it.
#[test]
fn a_picture_that_is_missing_leaves_nothing() {
    let sheet = "p::before{content:'a' url(x) 'b'}b{visibility:hidden}b::after{content:url(y)}i{display:none}i::after{content:url(z)}";
    let (_, page) = page(sheet, "<p>c</p><b>d</b><i>e</i>");
    assert_eq!(with_places(&page), "a@0,0 b@12,0 c@24,0");
    assert_eq!(page.background_sources().map(|(_, image)| image.url.as_str()).collect::<Vec<_>>(), ["x", "y"]);
    // The numbers stay the same when nodes come behind them.
    let numbers = |body: &str| super::generated_content_tests::page(sheet, body).1.background_sources().map(|(number, _)| number).collect::<Vec<_>>();
    assert_eq!(numbers("<p>c</p><b>d</b>"), numbers("<p>c</p><b>d</b><p>more</p>")[..2]);
}

#[test]
fn a_picture_belongs_to_its_box() {
    let (doc, mut page) = with_pictures("#s{overflow:auto;height:40px}a::before{content:url(x);background:url(y)}#s::after{content:'';display:block;height:200px}a{display:inline-block}a::before{display:inline-block}", "<div id=s><a href=z>t</a></div>", &[(30, 20), (30, 20)]);
    let node = |id: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
    assert_eq!((page.link_at(10, 10), page.link_at(36, 10)), (Some("z"), Some("z")));
    let places = |page: &Layout| page.items.iter().filter_map(|item| match item { PaintItem::Image { y, .. } | PaintItem::Background { y, .. } => Some(*y), _ => None }).collect::<Vec<_>>();
    let before = places(&page);
    assert_eq!(before.len(), 2);
    assert!(page.set_nested_scroll(&doc, node("s"), 9).unwrap());
    assert_eq!(places(&page), before.iter().map(|y| y - 9).collect::<Vec<_>>());
    // A first letter does not stand behind a picture.
    let (_, page) = with_pictures("p::before{content:url(x) 'ab'}p::first-letter{color:red}", "<p>cd</p>", &[(30, 20)]);
    assert!(page.runs.iter().all(|run| run.color != 0xff0000));
    // Behind its text the numbers of the texts stay right.
    let (_, page) = with_pictures("p::before{content:'ab' url(x) 'c'}p::first-letter{color:red}", "<p>d</p>", &[(30, 20)]);
    assert_eq!(page.runs.iter().map(|run| (run.text.as_str(), run.color == 0xff0000)).collect::<Vec<_>>(), [("a", true), ("b", false), ("c", false), ("d", false)]);
}

/// A picture of a box moves with the box, and keeps its number when the
/// document grows.
#[test]
fn background_pictures_have_numbers_of_their_own() {
    let sheet = "#s{overflow:auto;height:40px;background:url(a)}#s::before{content:'x y';display:inline-block;background:url(b)}#s::after{content:'';display:block;height:90px;background:url(c)}#s::first-line{color:red}";
    let pictures = |page: &Layout| page.items.iter().filter_map(|item| match item { PaintItem::Background { node, y, .. } => Some((*node, *y)), _ => None }).collect::<Vec<_>>();
    let (doc, mut one) = page(sheet, "<div id=s></div>");
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("s")).unwrap();
    let first = pictures(&one);
    assert_eq!(first.iter().map(|picture| picture.0).collect::<std::collections::HashSet<_>>().len(), 3, "{first:?}");
    assert_eq!(first, pictures(&page(sheet, "<div id=s></div><p>more</p>").1));
    assert!(one.set_nested_scroll(&doc, node, 7).unwrap());
    assert_eq!(pictures(&one), first.iter().map(|&(own, y)| (own, if own == node { y } else { y - 7 })).collect::<Vec<_>>());
}

#[test]
fn the_page_itself_and_drawings_have_boxes_too() {
    assert_eq!(seen("html::before{content:'a';display:block}body::before{content:'b'}body::after{content:'c';display:block}", "<p>x</p>"), "a@0,0 b@0,20 x@0,40 c@0,60");
    let (doc, page) = page("p::before{content:'a '}p::after{content:'b';display:block;background:#123456}p::first-letter{color:red}", "<svg width=200 height=100><foreignObject width=200 height=100><p>x</p></foreignObject></svg><p>y</p>");
    let inner = &page.foreign.values().next().unwrap()[0].page;
    assert_eq!(inner.runs.iter().map(|run| (run.text.as_str(), run.color)).collect::<Vec<_>>(), [("a", 0xff0000), ("x", 0x26364a), ("b", 0x26364a)]);
    assert_eq!(page.runs.iter().map(|run| (run.text.as_str(), run.color)).collect::<Vec<_>>(), [("a", 0xff0000), ("y", 0x26364a), ("b", 0x26364a)]);
    assert!(inner.hits.iter().all(|hit| hit.node < doc.nodes.len()));
}

/// The children of a closed disclosure and of `display: none` stay hidden.
#[test]
fn hidden_parts_hide_their_boxes() {
    assert_eq!(seen("b::before{content:'a'}", "<details><summary>s</summary><b>x</b></details>"), seen("", "<details><summary>s</summary><b>x</b></details>"));
    assert_eq!(seen("b::before{content:'a'}div{display:none}", "<div><b>x</b></div><p>y</p>"), "y@0,0");
}

#[test]
fn script_geometry_of_a_page_names_only_elements() {
    let (doc, page) = page("p::before{content:'a'}p::after{content:'b';position:absolute}", "<p>x</p><p>y</p>");
    assert_eq!(page.border_rects.len(), doc.nodes.len());
    assert!(page.hits.iter().all(|hit| hit.node < doc.nodes.len()));
    assert!(page.target_nodes.iter().all(|&node| node < doc.nodes.len()));
}
