//! Elements that `content` makes pictures.
use super::*;
use crate::css::generated_content::shown;

/// A page where the pictures at these addresses have come.
fn page(sheet: &str, body: &str, loaded: &[(&str, (usize, usize))]) -> (Document, Layout) {
    let doc = crate::html::parse_loaded_document(&format!("<!doctype html><html><head><style>body,p,div,h1{{margin:0;padding:0}}h1{{font-size:16px}}{sheet}</style></head><body>{body}</body></html>"), &|| Ok(())).unwrap();
    let build = |sizes: &HashMap<usize, (usize, usize)>| build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), sizes);
    let first = build(&HashMap::new());
    let sizes = first.unpainted_backgrounds.iter().filter(|(number, _)| shown(*number))
        .filter_map(|(number, image)| Some((*number, loaded.iter().find(|one| one.0 == image.url)?.1))).collect();
    let page = build(&sizes);
    (doc, page)
}

/// The boxes of elements with an id, pictures as `#` and texts, with places.
fn seen(sheet: &str, body: &str, loaded: &[(&str, (usize, usize))]) -> String {
    let (doc, page) = page(sheet, body, loaded);
    let boxes = (0..doc.nodes.len()).filter_map(|node| {
        let rect = page.border_rects[node].as_ref()?;
        Some(format!("{}:{},{} {}x{}", doc.attr(node, "id")?, rect.x, rect.y, rect.width, rect.height))
    });
    let pictures = page.items.iter().filter_map(|item| match item {
        PaintItem::Image { node, x, y, width, height, .. } => Some(format!("{}@{x},{y} {width}x{height}", if shown(*node) { "#" } else { "img" })),
        _ => None,
    });
    boxes.chain(pictures).chain(page.runs.iter().map(|run| format!("{}@{},{}", run.text, run.x, run.y - 1))).collect::<Vec<_>>().join(" ")
}

const A: &[(&str, (usize, usize))] = &[("a.png", (40, 30))];

/// Every kind of element looks like an `img` with the same style.
#[test]
fn a_picture_takes_the_place_of_an_element() {
    for style in ["", "width:80px", "height:60px", "width:50%", "width:80px;height:10px;object-fit:contain", "display:block", "display:block;margin:0 auto;padding:3px;border:2px solid", "float:right", "position:absolute;right:5px;top:7px",
        "vertical-align:top", "max-width:20px", "display:inline-block;margin:4px", "display:none", "visibility:hidden", "display:block;width:auto;height:50%", "writing-mode:vertical-rl", "min-width:100px", "aspect-ratio:1"] {
        let doc = crate::html::parse(&format!("<!doctype html><style>body,p{{margin:0}}img{{display:inline;{style}}}</style><p>x<img id=a>y</p>"));
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
        let like = build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::from([(node, (40, 30))]));
        let places = |page: &Layout| page.items.iter().filter_map(|item| match item { PaintItem::Image { x, y, width, height, presentation, .. } => Some(format!("{x},{y} {width}x{height} {presentation:?}")), _ => None })
            .chain(page.runs.iter().map(|run| format!("{}@{},{}", run.text, run.x, run.y))).collect::<Vec<_>>();
        for tag in ["b", "a", "div", "h1", "img", "canvas", "video", "li", "ul", "iframe", "button-like", "object"] {
            let (_, page) = page(&format!("#a{{margin:0;padding:0;border:0;display:inline;font:inherit;object-fit:fill;{style};content:url(a.png)}}"), &if tag == "img" { "<div>x<img id=a src=c.png alt=words>y</div>".into() } else { format!("<div>x<{tag} id=a>text <i>more</i></{tag}>y</div>") }, A);
            assert_eq!(places(&page), places(&like), "{tag} {style}");
        }
    }
}

#[test]
fn nothing_else_of_the_element_shows() {
    assert_eq!(seen("#a{content:url(a.png)}#a::before{content:'<'}#a::after{content:url(a.png)}#a::first-letter{font-size:40px}#a::first-line{color:red}", "<p id=a>text<b id=b>c</b></p><p>x</p>", A), "a:0,0 40x30 #@0,0 40x30 x@0,30");
    assert_eq!(seen("li{content:url(a.png);display:list-item}li::marker{content:'m'}", "<li id=a>text</li>", A), "a:0,0 40x30 #@0,0 40x30");
    // Counters and quotation marks inside are not there.
    assert_eq!(seen("b{counter-increment:c}q{quotes:'<' '>' '(' ')'}p::after{content:counter(c)}#a{content:url(a.png);position:absolute}", "<div id=a><b>1</b><b>2</b><q></div><p><b></b></p>", A), "a:0,0 40x30 #@0,0 40x30 1@0,0");
    // The first letter behind a picture is not the first thing on the line.
    assert_eq!(seen("p::first-letter{font-size:32px}b{content:url(a.png)}", "<p><b>t</b>x</p>", A), "#@0,0 40x30 x@40,15");
}

/// A picture that is late, missing or without an address is empty and has no
/// size. The element does not come back.
#[test]
fn a_picture_that_is_not_there_has_no_size() {
    for address in ["b.png", "", "a\\9 b.png"] {
        assert_eq!(seen(&format!("b{{content:url('{address}')}}"), "<p>x<b>text</b>y</p>", A), "x@0,0 y@12,0", "{address}");
        assert_eq!(seen(&format!("b{{content:url('{address}');display:block;width:50px;height:20px}}"), "<p>x<b id=b>text</b>y</p>", A), "b:0,20 50x20 #@0,20 50x20 x@0,0 y@0,40", "{address}");
    }
    // An image element does not go back to its own file.
    let doc = crate::html::parse("<!doctype html><style>body{margin:0}img{content:url(b.png)}</style><img id=a src=c.png alt=words width=30 height=20>");
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
    let page = build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::from([(node, (70, 70))]));
    let PaintItem::Image { node, width, height, .. } = page.items.iter().find(|item| matches!(item, PaintItem::Image { .. })).unwrap() else { unreachable!() };
    assert_eq!((shown(*node), width, height), (true, &30, &20));
}

/// Texts, lists and `none` are for generated boxes. An element stays as it is,
/// and keeps its contents, so that no box beside it gets them.
#[test]
fn other_values_change_no_element() {
    for value in ["normal", "none", "'text'", "contents", "''", "url(a.png) 'b'", "'b' url(a.png)", "url(a.png) url(a.png)", "contents contents", "open-quote", "counter(c)", "attr(id)"] {
        assert_eq!(seen(&format!("#a{{content:{value}}}#a::after{{content:contents}}"), "<p id=a>x<b>y</b></p>", A), "a:0,0 400x20 x@0,0 y@12,0", "{value}");
    }
}

#[test]
fn some_elements_cannot_be_replaced() {
    for body in ["<button id=a>x</button>", "<input id=a value=x>", "<textarea id=a>x</textarea>", "<select id=a><option>x</select>", "<input type=hidden id=a>"] {
        let controls = |sheet: &str| { let (_, page) = page(sheet, body, A); (page.controls.len(), page.items.iter().filter(|item| matches!(item, PaintItem::Image { .. })).count()) };
        assert_eq!(controls("#a{content:url(a.png)}"), controls(""), "{body}");
    }
    assert_eq!(seen("html{content:url(a.png)}", "<p>x</p>", A), "x@0,0");
    assert_eq!(seen("body{content:url(a.png)}", "<p>x</p>", A), "#@0,0 40x30");
}

/// The computed value hides an element that would be its contents.
#[test]
fn a_replaced_element_cannot_be_its_contents() {
    assert_eq!(seen("b{display:contents;content:url(a.png)}", "<p>x<b>text</b>y</p>", A), "x@0,0 y@12,0");
    assert_eq!(seen("b{display:contents;content:'a'}", "<p>x<b>t</b>y</p>", A), "x@0,0 t@12,0 y@24,0");
}

/// Only pictures that can show are loaded, once for each element.
#[test]
fn pictures_of_elements_without_a_box_do_not_load() {
    let (_, page) = page("b{content:url(a.png)}i{content:url(c.png)}s{display:none}", "<p><b>x<i>y</i></b><i></i><s><b></b></s><b style=display:none></b></p>", &[]);
    let mut names: Vec<_> = page.unpainted_backgrounds.iter().map(|one| one.1.url.as_str()).collect();
    names.sort();
    assert_eq!(names, ["a.png", "c.png"]);
}

/// A link around or on the picture is the target of a click, and the picture
/// scrolls with its box.
#[test]
fn a_replaced_element_is_hit_and_scrolls() {
    let (doc, mut page) = page("a{content:url(a.png)}div{height:50px;overflow:auto}", "<div><a href=x>text</a><p style=height:200px></p></div>", A);
    let node = |name: &str| (0..doc.nodes.len()).find(|&node| matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == name)).unwrap();
    let hit = page.hit_at(10, 10).unwrap();
    assert_eq!((hit.node, hit.link.is_some()), (node("a"), true));
    let (other, labeled) = self::page("label{content:url(a.png)}", "<input type=checkbox id=c><br><label for=c>text</label>", A);
    let place = labeled.items.iter().find_map(|item| match item { PaintItem::Image { x, y, .. } => Some((*x, *y)), _ => None }).unwrap();
    assert_eq!(labeled.hit_at(place.0 + 5, place.1 + 5).unwrap().region.control, (0..other.nodes.len()).find(|&node| other.attr(node, "id") == Some("c")));
    let top = |page: &Layout| page.items.iter().find_map(|item| match item { PaintItem::Image { y, .. } => Some(*y), _ => None }).unwrap();
    assert_eq!(top(&page), 0);
    assert!(page.set_nested_scroll(&doc, node("div"), 20).unwrap());
    assert_eq!(top(&page), -20);
}
