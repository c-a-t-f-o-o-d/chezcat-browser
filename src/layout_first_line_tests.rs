//! Pages with styles for first lines against the same pages with elements
//! around those lines. Letters are 12 pixels wide at 16 pixels.
use super::*;
use crate::html::Document;

const BASE: &str = "body{margin:0;font:16px/20px serif}p{margin:0}";

fn document(style: &str, body: &str) -> Document { crate::html::parse(&format!("<!doctype html><style>{BASE}{style}</style><body>{body}")) }

fn page(doc: &Document, zoom: f32) -> ViewportLayout { build_viewport(doc, 400, 400, zoom, &HashMap::new(), &HashMap::new()).viewport }

#[test]
fn a_first_line_ends_where_its_own_letters_end() {
    let doc = document("p{width:120px}p::first-line{font-size:32px;line-height:40px;color:red}", "<p>abcd efgh ij klmnopqr");
    let page = page(&doc, 1.);
    let places: Vec<_> = page.runs.iter().map(|run| (run.text.as_str(), run.x, run.y, run.color == 0xff0000)).collect();
    assert_eq!(places, [("abcd", 0, 2, true), ("efgh", 0, 41, false), ("ij", 60, 41, false), ("klmnopqr", 0, 61, false)]);
}

/// Everything in a layout names nodes of the document.
fn known(doc: &Document, page: &ViewportLayout) {
    let count = doc.nodes.len();
    assert!(page.runs.iter().all(|run| run.node < count) && page.hits.iter().chain(&page.raw_hits).all(|hit| hit.node < count) && page.target_nodes.iter().all(|&node| node < count));
    assert!(page.items.iter().all(|item| match item {
        PaintItem::Rect { node, .. } | PaintItem::RoundedRect { node, .. } | PaintItem::Background { node, .. } | PaintItem::Image { node, .. } | PaintItem::HitBox { node, .. } => *node < count,
        _ => true,
    }));
    assert_eq!([page.border_rects.len(), page.client_boxes.len(), page.offset_parents.len()], [count; 3]);
    assert!(page.offset_parents.iter().all(|parent| !matches!(parent, OffsetParent::Element(node) if *node >= count)));
}

/// What shows, without the colors of texts, and where the elements are.
fn picture(page: &ViewportLayout) -> Vec<String> {
    let mut shown: Vec<String> = page.items.iter().enumerate().filter_map(|(index, item)| {
        let clip = page.paint_clip(index);
        Some(match item {
            PaintItem::Text(run) => {
                let run = &page.runs[*run];
                format!("{} {:?} {} {} {} {} {} {clip:?}", run.node, run.shaped.as_ref().map_or_else(|| run.text.clone(), |shape| shape.pictures()), run.x, run.y, run.width(), run.height(), run.separator_before)
            }
            PaintItem::Rect { node, x, y, width, height, color, .. } => format!("{node} {x} {y} {width} {height} {color:x} {clip:?}"),
            PaintItem::HitBox { .. } => return None,
            _ => String::from("other"),
        })
    }).collect();
    shown.push(page.height.to_string());
    for (node, rect) in page.border_rects.iter().enumerate() {
        let Some(rect) = rect else { continue };
        let parts = page.inline_fragments.get(&node).map(|parts| parts.iter().filter(|part| part[2] != 0).collect::<Vec<_>>()).filter(|parts| parts.len() > 1);
        shown.push(format!("{node}: {} {} {} {} {parts:?}", rect.x, rect.y, rect.width, rect.height));
    }
    shown
}

const BLOCKS: &[&str] = &["", "p{width:130px}", "p{width:61px}", "p{width:130px;text-align:justify}", "p{width:130px;text-align:right}", "p{width:130px;direction:rtl}", "p{width:130px;text-align:center;text-indent:20px}",
    "p{display:inline-block}", "p{display:inline-block;max-width:150px}", "p{float:left;width:min-content}", "p{float:right;max-width:170px}", "p{width:max-content;border:1px solid}", "p{writing-mode:vertical-rl;height:130px}",
    "p{width:130px;white-space:pre-wrap}", "p{width:130px;white-space:break-spaces}", "p{width:130px;white-space:pre-line}", "p{width:130px;white-space:nowrap}", "p{width:40px;overflow-wrap:anywhere}", "p{width:40px;word-break:break-all}",
    "p{width:130px;line-break:anywhere}", "p{width:130px;letter-spacing:3px;word-spacing:5px}", "p{width:70px;text-transform:uppercase}", "p{width:130px;hanging-punctuation:last allow-end}", "body{display:flex}", "body{display:grid}", "p{width:130px;position:relative;left:9px}"];

const TEXTS: &[&str] = &["<p>bcd efgh ijkl mnop qrst uvwx yz ab cd ef</p><p>x</p>", "<p>ab</p>", "<p></p><p> </p>", "<p>abcdefghijklmnopqrstuvwxyz</p>", "<p>ab <b>cde fgh ijk lmn</b> opq rst</p>",
    "<p>ab <b style='padding:0 7px;border:2px solid red;background:lime;margin:0 5px'>cde fgh ijk lmn opq</b> rst uvw</p>", "<p><b><i style='padding:3px;background:lime'>abc def ghi jkl mno</i> pqr</b> stu vwx</p>",
    "<p>abc def <b style='padding:9px'> ghijkl mno</b> pqr</p>", "<p>abc<b>def</b>ghi<i>jkl</i>mno pqr</p>", "<p>abc def<br>ghi jkl mno pqr</p>", "<p><br>abc def ghi jkl</p>", "<p><b>abc def<br>ghi jkl</b> mno pqr</p>",
    "<p>abc de <span style='display:inline-block;width:70px;height:30px;background:red'>z</span> fgh ijk</p>", "<p>abc <a href=x>def ghi jkl mno</a> pqr</p>", "<p>abc\u{ad}def\u{ad}ghi\u{ad}jkl\u{ad}mno\u{ad}pqr</p>",
    "<p>ab <b>cd\u{ad}efg\u{ad}hij\u{ad}klm\u{ad}nop</b></p>", "<p>\u{5d0}\u{5d1}\u{5d2} abc \u{5d3}\u{5d4} def \u{5d5}\u{5d6}\u{5d7} ghi</p>", "<p>\u{4e00}\u{4e8c}\u{4e09}\u{56db}\u{4e94}\u{516d}\u{4e03}\u{516b}\u{4e5d}\u{5341}</p>",
    "<p>abc  def\n ghi\tjkl   mno\n\npqr</p>", "<p>abc-def-ghi-jkl-mno</p>", "<p>abc <span style='float:left;width:30px;height:50px;background:red'></span>def ghi jkl mno pqr stu vwx</p>", "<p>abc def <span style='position:relative;left:3px;background:lime'>ghi jkl mno <i>pqr</i></span> stu</p>",
    "<div style='float:left;width:50px;height:70px;background:blue'></div><p>abc def ghi jkl mno pqr stu</p><p>vwx yz</p>", "<p><span>abc def ghi jkl<div>mno pqr</div>stu</span></p>", "<p>abc, def. ghi, jkl. mno</p>", "<p>abc def <span style='vertical-align:super;font-size:20px'>ghi jkl mno</span> pqr</p>",
    "<p>abc <span style='opacity:.5;background:lime'>def ghi jkl mno</span> pqr</p>", "<table><tr><td><p>abc def ghi jkl</p><td>mno</table>", "<p>abc \u{df}\u{df}\u{df} \u{fb01}jk \u{df}mno pqr \u{fb03}</p>", "<p>abc <span style='display:contents'>def ghi jkl <b>mno</b></span> pqr</p>"];

#[test]
fn a_first_line_that_changes_only_the_color_moves_nothing() {
    let mut wrong = Vec::new();
    for style in BLOCKS {
        for text in TEXTS {
            let pages = ["", "p::first-line{color:red}"].map(|rule| {
                let mut doc = document(&format!("{style}{rule}"), text);
                doc.scripting_enabled = true;
                doc
            });
            for zoom in [1., 1.5] {
                let [plain, lined] = pages.each_ref().map(|doc| page(doc, zoom));
                known(&pages[1], &lined);
                let [mut one, mut two] = [&plain, &lined].map(picture);
                // Each part is a layer of its own then, behind what is before it.
                if text.contains("opacity") || text.contains("relative") { (one.sort(), two.sort()); }
                if one != two {
                    let differs: Vec<_> = one.iter().zip(&two).filter(|(one, two)| one != two).take(2).collect();
                    wrong.push(format!("{style} {text} {zoom}: {} {} {differs:#?}", one.len(), two.len()));
                }
                // What is red is the first line of each block, and all of it.
                let red: Vec<_> = lined.runs.iter().filter(|run| run.color == 0xff0000).collect();
                if lined.runs.iter().any(|run| !run.text.is_empty()) && red.is_empty() && !text.contains("<br>") { wrong.push(format!("{style} {text} {zoom}: nothing is red")); }
            }
        }
    }
    assert!(wrong.is_empty(), "{} differ\n{}", wrong.len(), wrong.iter().take(14).cloned().collect::<Vec<_>>().join("\n"));
}

/// Every item that shows with its color, for pages that differ in their nodes.
fn colors(page: &ViewportLayout) -> Vec<String> {
    let groups = page.opacity_groups.iter().map(|group| format!("{} {} {}", group.start, group.end, group.opacity));
    page.items.iter().filter_map(|item| Some(match item {
        PaintItem::Text(run) => {
            let run = &page.runs[*run];
            if run.text.is_empty() { return None; }
            format!("{:?} {} {} {} {} {:x} {}", run.shaped.as_ref().map_or_else(|| run.text.clone(), |shape| shape.pictures()), run.x, run.y, run.width(), run.height(), run.color, run.lines.is_some())
        }
        PaintItem::Rect { x, y, width, height, color, .. } => format!("{x} {y} {width} {height} {color:x}"),
        PaintItem::HitBox { .. } => return None,
        _ => String::from("other"),
    })).chain(groups).chain([page.height.to_string()]).collect()
}

#[test]
fn a_first_line_looks_like_an_element_around_its_words() {
    // At this width each line ends at the same word in both pages.
    let pairs = [("<p>abc defghijkl mno pqr</p>", "<p><x>abc</x> defghijkl mno pqr</p>"), ("<p>abc<br>defg hij</p>", "<p><x>abc</x><br>defg hij</p>"), ("<p><b>abc defghijkl</b> mno</p>", "<p><x><b>abc</b></x> <b>defghijkl</b> mno</p>"),
        ("<p>abc</p>", "<p><x>abc</x></p>"), ("<div>  <p>abc defghijkl</p>mno</div>", "<div>  <p><x>abc</x> defghijkl</p>mno</div>"), ("<div><div style=float:left>z</div><p>abc defghijkl</p></div>", "<div><div style=float:left>z</div><p><x>abc</x> defghijkl</p></div>"),
        ("<p>abc<u> defghijkl</u></p>", "<p><x>abc</x><u> defghijkl</u></p>"), ("<p style=white-space:pre>abc\ndefg hij</p>", "<p style=white-space:pre><x>abc</x>\ndefg hij</p>"), ("<ul><li>abc defghijkl</ul>", "<ul><li><x>abc</x> defghijkl</ul>"),
        ("<table><tr><td>abc defghijkl</table>", "<table><tr><td><x>abc</x> defghijkl</table>"), ("<p style=float:left>abc defghijkl</p>", "<p style=float:left><x>abc</x> defghijkl</p>")];
    for rule in ["color:red", "background:lime", "font-weight:bold;color:blue", "opacity:.5", "text-decoration:underline", "text-transform:uppercase", "letter-spacing:3px", "background:lime;opacity:.5;color:red", "font-style:italic"] {
        for (own, other) in pairs {
            let width = "p,li,td{width:110px;overflow-wrap:normal}";
            let pages = [document(&format!("{width}p::first-line,li:first-line,td::first-line{{{rule}}}"), own), document(&format!("{width}x{{{rule}}}"), other)];
            let [line, element] = pages.each_ref().map(|doc| colors(&page(doc, 1.)));
            assert_eq!(line, element, "{rule} {own}");
        }
    }
}

#[test]
fn the_height_of_a_first_line_is_its_own() {
    // The letters stand in the middle of a line of 10 or 50 pixels.
    for (rule, tops, height) in [("line-height:10px", [-4, 11, 31], 50), ("line-height:50px", [16, 51, 71], 90), ("font-size:8px", [5, 21, 41], 60)] {
        let doc = document(&format!("p{{width:40px}}p::first-line{{{rule}}}"), "<p>abc def ghi</p>");
        let layout = page(&doc, 1.);
        assert_eq!(layout.runs.iter().map(|run| run.y).collect::<Vec<_>>(), tops, "{rule}");
        assert_eq!(layout.height - 16, height, "{rule}");
    }
}

#[test]
fn lines_of_blocks_in_blocks_lie_in_each_other() {
    let doc = document("div::first-line{color:red;background:yellow;font-weight:bold}p{width:80px}p::first-line{background:lime;letter-spacing:1px}", "<div><p>abc def ghi</p><p>jkl mno pqr</p></div>");
    let layout = page(&doc, 1.);
    let runs: Vec<_> = layout.runs.iter().map(|run| (run.text.as_str(), run.color, run.bold)).collect();
    let plain = css::Style::default().color;
    assert_eq!(runs, [("abc", 0xff0000, true), ("def", plain, false), ("ghi", plain, false), ("jkl", plain, false), ("mno", plain, false), ("pqr", plain, false)]);
    let backs: Vec<_> = layout.items.iter().filter_map(|item| match item { PaintItem::Rect { x, y, width, color, .. } if *color != 0xffffff => Some((*x, *y, *width, *color)), _ => None }).collect();
    assert_eq!(backs, [(0, 1, 38, 0xffff00), (0, 1, 38, 0x00ff00), (0, 61, 38, 0x00ff00)]);
}

#[test]
fn elements_on_the_line_inherit_from_it() {
    let doc = document("p{width:100px;--x:blue;opacity:1}p::first-line{color:red;font-size:32px;line-height:20px;--x:lime}b{font-size:50%}i{color:var(--x)}em{font-size:inherit;background:inherit}s{text-decoration:none;line-height:1}",
        "<p><b>ab cd ef gh ij kl</b></p><p><i>ab cd ef gh ij kl</i></p><p>a <span style=display:inline-block>z</span> ef</p>");
    let layout = page(&doc, 1.);
    let plain = css::Style::default().color;
    let first: Vec<_> = layout.runs.iter().filter(|run| run.y < 30).map(|run| (run.text.as_str(), run.color, run.width())).collect();
    // Half of 32 pixels is the size of the block, and half of that one less.
    assert_eq!(first[..3], [("ab", 0xff0000, 24), ("cd", 0xff0000, 24), ("ef", 0xff0000, 24)]);
    assert!(layout.runs.iter().filter(|run| (20..40).contains(&run.y) && run.color == plain).count() > 0);
    // A property of the page's own comes from the element, not from the line.
    let blue: Vec<_> = layout.runs.iter().filter(|run| run.color == 0x0000ff).map(|run| run.text.as_str()).collect();
    assert_eq!(blue, ["ab", "cd", "ef", "gh", "ij", "kl"]);
    assert!(!layout.runs.iter().any(|run| run.color == 0x00ff00));
    // A box in the line inherits as well.
    let last = doc.nodes.iter().rposition(|node| matches!(&node.kind, NodeKind::Text(text) if &**text == "z")).unwrap();
    assert_eq!(layout.runs.iter().find(|run| run.node == last).map(|run| (run.color, run.width())), Some((0xff0000, 24)));
}

#[test]
fn a_first_letter_stands_in_the_first_line() {
    let doc = document("p{width:100px}p::first-line{color:red;font-size:32px;line-height:40px}p::first-letter{font-weight:bold;font-size:50%}", "<p>abc def ghi</p>");
    let layout = page(&doc, 1.);
    let runs: Vec<_> = layout.runs.iter().map(|run| (run.text.as_str(), run.x, run.color == 0xff0000, run.bold)).collect();
    assert_eq!(runs, [("a", 0, true, true), ("bc", 12, true, false), ("def", 0, false, false), ("ghi", 48, false, false)]);
    known(&doc, &layout);
}

#[test]
fn a_line_follows_floats_that_move() {
    // The first paragraph is higher while all of its text is large. The line
    // beside the float below it is known only after that.
    let doc = document("p{width:200px}p::first-line{font-size:32px;line-height:40px;color:red}div{float:left;clear:left;width:110px;height:45px}",
        "<p>ab cd ef gh ij kl mn</p><div></div><p>ab cd ef gh ij kl mn</p><p>ab cd ef gh ij</p>");
    let layout = page(&doc, 1.);
    let red: Vec<_> = layout.runs.iter().filter(|run| run.color == 0xff0000).map(|run| (run.text.as_str(), run.x)).collect();
    assert_eq!(red, [("ab", 0), ("cd", 72), ("ef", 144), ("ab", 110), ("ab", 0), ("cd", 72), ("ef", 144)]);
    known(&doc, &layout);
}

#[test]
fn a_link_and_a_label_go_on_behind_the_line() {
    let doc = document("p{width:100px}p::first-line{color:red}", "<p><a href=x id=a>abc def ghi jkl</a></p><p><label id=b>abc def ghi <input></label></p>");
    let layout = page(&doc, 1.);
    assert_eq!(layout.targets, ["x"]);
    let link = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
    for (x, y) in [(5, 10), (5, 30)] { assert_eq!(layout.hit_at(x, y).map(|hit| (hit.node, hit.link)), Some((link, Some((link, "x")))), "{x} {y}"); }
    let control = layout.controls[0].node;
    for (x, y) in [(5, 50), (5, 70)] { assert_eq!(layout.hit_at(x, y).and_then(|hit| hit.region.control), Some(control), "{x} {y}"); }
}

#[test]
fn a_first_line_works_in_old_pages_and_in_drawings() {
    // Without a doctype only the letters make a line high.
    let doc = crate::html::parse(&format!("<style>{BASE}p{{width:60px}}p::first-line{{color:red;line-height:10px}}</style><body><p>abc def ghi</p>"));
    let layout = page(&doc, 1.);
    assert_eq!(layout.runs.iter().map(|run| (run.y, run.color == 0xff0000)).collect::<Vec<_>>(), [(-4, true), (11, false), (31, false)]);
    // The blocks in a drawing are laid out on their own, and so are those of a
    // drawing in it. Lines and letters of the page around it change nothing.
    for (around, rule) in [("", ""), ("<p>jkl mno pqr stu</p>", ""), ("<p>jkl</p>", "p::first-letter{font-weight:bold}")] {
        let drawing = |inner: &str| format!("<svg width=100 height=100><foreignObject width=60 height=90>{inner}</foreignObject></svg>");
        let body = format!("{}{around}", drawing(&format!("<p>abc def ghi</p>{}", drawing("<p>vw xy z</p>"))));
        let doc = document(&format!("p::first-line{{color:red;opacity:.5;line-height:10px}}{rule}"), &body);
        let layout = page(&doc, 1.);
        known(&doc, &layout);
        let inside = |page: &ViewportLayout| page.foreign.values().flatten().flat_map(|content| content.page.runs.iter().map(|run| (run.text.to_string(), run.y, run.color == 0xff0000))).collect::<Vec<_>>();
        let shown = |text: [&str; 2], rest: Vec<(&str, i32, bool)>| {
            let first = if rule.is_empty() { vec![(text.concat(), -4, true)] } else { text.map(|part| (part.to_string(), -4, true)).to_vec() };
            first.into_iter().chain(rest.into_iter().map(|(text, y, red)| (text.to_string(), y, red))).collect::<Vec<_>>()
        };
        assert_eq!(inside(&layout), shown(["a", "bc"], vec![("def", 11, false), ("ghi", 31, false)]), "{around} {rule}");
        let deeper = &layout.foreign.values().flatten().next().unwrap().page;
        assert!(!deeper.opacity_groups.is_empty());
        assert_eq!(inside(deeper), shown(["v", "w"], vec![("xy", -4, true), ("z", 11, false)]), "{around} {rule}");
    }
}

#[test]
fn a_line_ends_in_every_kind_of_content() {
    // The end stands before a picture, in letters that change, and in a word.
    for (style, body, first) in [
        ("font-size:32px", "<p>abc <img width=60 height=10>def</p>", vec!["abc"]), ("text-transform:uppercase", "<p>\u{df}\u{df} \u{df}\u{df}\u{df} ab</p>", vec!["\u{df}\u{df}"]),
        ("text-transform:uppercase;letter-spacing:4px", "<p>ab cd ef gh</p>", vec!["ab", "cd"]), ("font-size:32px;overflow-wrap:anywhere", "<p>abcdefgh</p>", vec!["abcd"]),
        ("font-size:32px", "<p>a<b>b</b><i> </i><u>cdef</u></p>", vec!["a", "b"]), ("font-size:32px", "<p>ab   <b>  cdef</b></p>", vec!["ab"]), ("white-space:nowrap", "<p>abc def ghi jkl</p>", vec!["abc", "def", "ghi", "jkl"]),
        ("font-size:32px", "<p style=white-space:pre-wrap>ab   cdef</p>", vec!["ab   "]), ("font-size:8px", "<p>ab cd ef gh ij kl mn op</p>", vec!["ab", "cd", "ef", "gh", "ij"]),
    ] {
        let doc = document(&format!("p{{width:100px}}p::first-line{{color:red;{style}}}"), body);
        let layout = page(&doc, 1.);
        let red: Vec<_> = layout.runs.iter().filter(|run| run.color == 0xff0000).map(|run| run.text.to_string()).collect();
        assert_eq!(red, first, "{style} {body}");
        assert!(layout.runs.iter().filter(|run| run.color == 0xff0000).all(|run| run.y < 20), "{style} {body}");
        known(&doc, &layout);
    }
}
