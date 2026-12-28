use super::*;
use crate::html::parse;

/// Without fonts every letter is 12 px wide and a line 20 px high.
fn boxes(css: &str, html: &str) -> impl Fn(&str) -> [i32; 4] {
    let doc = parse(&format!("<!doctype html><html><head><style>*{{margin:0}}{css}</style></head><body>{html}</body></html>"));
    let page = layout(&doc, 400);
    move |id| {
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
        page.border_rects[node].map_or([-1; 4], |r| [r.x, r.y, r.width, r.height])
    }
}
fn size(css: &str, html: &str) -> [i32; 2] {
    let [_, _, width, height] = boxes(css, html)("t");
    [width, height]
}

#[test]
fn a_block_takes_the_widths_of_its_content() {
    // The example of the standard, with places for 2, 9 and 16 letters.
    for (place, expected) in [(24, [36, 60]), (108, [108, 40]), (192, [132, 20])] {
        assert_eq!(size("#t{width:fit-content}", &format!("<div style=width:{place}px><div id=t>abc def ehg</div></div>")), expected, "{place}");
    }
    let page = |css: &str| size(css, "<div style=width:100px><div id=t>abc def ehg</div></div>");
    assert_eq!(page("#t{width:min-content}"), [36, 60]);
    assert_eq!(page("#t{width:max-content}"), [132, 20]);
    assert_eq!(page("#t{width:stretch}"), [100, 40]);
    assert_eq!(page("#t{width:stretch;margin:0 10px;padding:0 5px;border:1px solid}"), [80, 62]);
    // The words mean the content, whatever box-sizing says.
    for sizing in ["content-box", "border-box"] {
        let edges = format!("box-sizing:{sizing};padding:0 5px;border:1px solid");
        assert_eq!(page(&format!("#t{{width:min-content;{edges}}}")), [48, 62], "{sizing}");
        assert_eq!(page(&format!("#t{{width:max-content;{edges}}}")), [144, 22], "{sizing}");
        assert_eq!(page(&format!("#t{{width:fit-content;{edges}}}")), [100, 42], "{sizing}");
        assert_eq!(page(&format!("#t{{width:stretch;{edges}}}")), [100, 42], "{sizing}");
    }
}

#[test]
fn limits_take_the_widths_of_the_content() {
    let page = |css: &str| size(css, "<div style=width:100px><div id=t>abc def ehg</div></div>")[0];
    assert_eq!(page("#t{width:10px;min-width:min-content}"), 36);
    assert_eq!(page("#t{width:10px;min-width:max-content}"), 132);
    assert_eq!(page("#t{width:10px;min-width:fit-content}"), 100);
    assert_eq!(page("#t{width:10px;min-width:stretch}"), 100);
    assert_eq!(page("#t{width:300px;max-width:min-content}"), 36);
    assert_eq!(page("#t{width:300px;max-width:max-content}"), 132);
    assert_eq!(page("#t{width:300px;max-width:fit-content}"), 100);
    assert_eq!(page("#t{width:300px;max-width:stretch}"), 100);
    // The smallest size counts more than the largest.
    assert_eq!(page("#t{min-width:max-content;max-width:min-content}"), 132);
    assert_eq!(page("#t{width:min-content;min-width:50px}"), 50);
    assert_eq!(page("#t{width:max-content;max-width:50px}"), 50);
}

#[test]
fn a_box_with_words_stands_as_one_with_a_width() {
    let at = boxes("#a{width:fit-content;margin:0 auto}#b{display:inline-block;width:min-content}#c{float:right;width:min-content}#d{float:left;width:max-content}",
        "<div id=a>abcde</div><div><span id=b>ab cd</span></div><div id=c>ab cd</div><div id=d>ab cd</div>");
    assert_eq!(at("a"), [170, 0, 60, 20]);
    assert_eq!(at("b")[2..], [24, 40]);
    assert_eq!([at("c")[0], at("c")[2]], [376, 24]);
    assert_eq!([at("d")[0], at("d")[2]], [0, 60]);
}

#[test]
fn an_outer_box_counts_the_words_of_an_inner_one() {
    let page = |css: &str| boxes(css, "<div id=o><div id=t>abc def ehg</div></div>");
    // The box around shrinks to the size that the words give.
    for (css, outer) in [("min-content", 36), ("max-content", 132), ("fit-content", 132), ("stretch", 132)] {
        assert_eq!(page(&format!("#o{{float:left}}#t{{width:{css}}}"))("o")[2], outer, "{css}");
    }
    assert_eq!(page("#o{float:left}#t{min-width:max-content;width:5px}")("o")[2], 132);
    assert_eq!(page("#o{float:left}#t{max-width:min-content}")("o")[2], 36);
    assert_eq!(page("#o{width:min-content}#t{width:max-content}")("o")[2], 132);
    assert_eq!(page("#o{width:min-content}#t{width:fit-content}")("o")[2], 36);
}

/// The width counts, however little is inside of the box.
#[test]
fn an_outer_box_counts_the_width_of_an_inner_one() {
    for (outer, kinds) in [("display:block", &["block", "inline-block", "flex", "inline-flex"][..]), ("display:grid;grid-template-columns:min-content", &["block", "flex"])] {
        for kind in kinds {
            let page = |css: &str| boxes(&format!("#o{{{outer};width:min-content}}#t{{display:{kind};{css}}}"), "<div id=o><div id=t>ab</div></div>")("o")[2];
            assert_eq!(page("width:90px"), 90, "{outer} {kind}");
            assert_eq!(page("width:90px;margin:0 5px;max-width:70px"), 80, "{outer} {kind}");
            assert_eq!(page("width:50%"), 24, "{outer} {kind}");
        }
    }
}

#[test]
fn heights_follow_the_content_or_the_box_around() {
    let page = |css: &str| size(css, "<div style=height:90px><div id=t>ab<br>cd</div></div>")[1];
    for word in ["min-content", "max-content", "fit-content"] {
        assert_eq!(page(&format!("#t{{height:{word}}}")), 40, "{word}");
        assert_eq!(page(&format!("#t{{height:10px;min-height:{word}}}")), 40, "{word}");
        assert_eq!(page(&format!("#t{{height:70px;max-height:{word}}}")), 40, "{word}");
        assert_eq!(page(&format!("#t{{height:70px;min-height:{word}}}")), 70, "{word}");
        assert_eq!(page(&format!("#t{{height:100%;min-height:{word}}}")), 90, "{word}");
    }
    assert_eq!(page("#t{height:stretch}"), 90);
    assert_eq!(page("#t{height:stretch;margin:5px 0;padding:3px 0}"), 80);
    assert_eq!(page("#t{min-height:stretch}"), 90);
    assert_eq!(page("#t{height:300px;max-height:stretch}"), 90);
    // Without a height around it there is nothing to fill.
    assert_eq!(size("#t{height:stretch}", "<div><div id=t>ab</div></div>")[1], 20);
    assert_eq!(size("#t{height:50px;max-height:stretch}", "<div><div id=t>ab</div></div>")[1], 50);
}

#[test]
fn flex_items_take_the_words() {
    let row = |css: &str| boxes(css, "<div id=o><div id=t>abc def ehg</div><div id=u>x</div></div>");
    let flex = "#o{display:flex;width:200px;height:80px}";
    assert_eq!(row(&format!("{flex}#t{{width:min-content}}"))("t"), [0, 0, 36, 80]);
    assert_eq!(row(&format!("{flex}#t{{flex-basis:min-content}}"))("t")[2], 36);
    assert_eq!(row(&format!("{flex}#t{{flex-basis:max-content;width:5px}}"))("t")[2], 132);
    assert_eq!(row(&format!("{flex}#t{{flex:0 0 stretch}}"))("t")[2], 200);
    assert_eq!(row(&format!("{flex}#t{{flex:1 1 0;max-width:max-content}}"))("t")[2], 132);
    assert_eq!(row(&format!("{flex}#t{{flex:0 0 0;min-width:max-content}}"))("t")[2], 132);
    // It shrinks no further than its longest word.
    assert_eq!(row("#o{display:flex;width:50px}#t{width:max-content}#u{flex:none;width:40px}")("t")[2], 36);
    // A height by the content does not stretch.
    for word in ["min-content", "max-content", "fit-content"] {
        assert_eq!(row(&format!("{flex}#t{{height:{word}}}"))("t")[3], 20, "{word}");
        assert_eq!(row(&format!("{flex}#t{{height:5px;min-height:{word}}}"))("t")[3], 20, "{word}");
        assert_eq!(row(&format!("{flex}#t{{max-height:{word}}}"))("t")[3], 20, "{word}");
    }
    assert_eq!(row(&format!("{flex}#t{{height:stretch;align-self:center}}"))("t")[3], 80);
    let column = "#o{display:flex;flex-direction:column;width:200px;height:80px}";
    assert_eq!(row(&format!("{column}#t{{width:fit-content}}"))("t"), [0, 0, 132, 20]);
    assert_eq!(row(&format!("{column}#t{{width:min-content}}"))("t"), [0, 0, 36, 60]);
    assert_eq!(row(&format!("{column}#t{{height:5px;flex-basis:max-content}}"))("t")[3], 20);
    assert_eq!(row(&format!("{column}#t{{flex:0 0 5px;min-height:min-content}}"))("t")[3], 20);
    assert_eq!(row(&format!("{column}#t{{flex:1;max-height:fit-content}}"))("t")[3], 20);
}

#[test]
fn a_flex_box_grows_with_a_limit_by_its_content() {
    let page = |css: &str, content: usize| {
        let lines = "ab<br>".repeat(content);
        boxes(css, &format!("<div style=height:100px><div id=t><div id=a>{lines}</div><div id=b>x</div></div></div>"))
    };
    for direction in ["column", "row"] {
        let css = format!("#t{{display:flex;flex-direction:{direction};height:100%;min-height:min-content}}#a{{flex:1}}");
        let few = page(&css, 1);
        assert_eq!(few("t")[3], 100, "{direction}");
        let many = page(&css, 9);
        assert_eq!(many("t")[3], if direction == "row" { 180 } else { 200 }, "{direction}");
    }
    let few = page("#t{display:flex;flex-direction:column;height:100%;min-height:fit-content}#a{flex:1}", 1);
    assert_eq!([few("a")[3], few("b")[1]], [80, 80]);
    assert_eq!(page("#t{display:grid;height:10px;min-height:max-content}", 2)("t")[3], 60);
}

#[test]
fn grid_items_take_the_words() {
    let page = |css: &str| boxes(&format!("#o{{display:grid;grid-template-columns:100px 1fr;width:300px}}#u{{min-height:70px}}{css}"),
        "<div id=o><div id=t>abc def ehg</div><div id=u>x</div></div>");
    assert_eq!(page("#t{width:min-content}")("t"), [0, 0, 36, 70]);
    assert_eq!(page("#t{width:max-content}")("t")[2], 132);
    assert_eq!(page("#t{width:fit-content}")("t")[2], 100);
    assert_eq!(page("#u{width:fit-content}")("u")[..3], [100, 0, 12]);
    assert_eq!(page("#t{max-width:min-content}")("t")[2], 36);
    assert_eq!(page("#t{height:fit-content}")("t")[3], 40);
    assert_eq!(page("#t{height:3px;min-height:min-content}")("t")[3], 40);
    assert_eq!(page("#t{height:stretch;align-self:start}")("t")[3], 70);
}

#[test]
fn placed_boxes_take_the_words() {
    let page = |css: &str| boxes(&format!("#o{{position:relative;width:100px;height:90px}}#t{{position:absolute;{css}}}"),
        "<div id=o><div id=t>abc def ehg</div></div>")("t");
    assert_eq!(page("left:0;right:0;width:min-content"), [0, 0, 36, 60]);
    assert_eq!(page("left:0;right:0;width:max-content"), [0, 0, 132, 20]);
    assert_eq!(page("left:10px;right:10px;width:fit-content")[2], 80);
    assert_eq!(page("left:10px;width:stretch")[2], 90);
    assert_eq!(page("top:0;bottom:0;height:fit-content")[3], 40);
    assert_eq!(page("top:0;bottom:0;margin:auto 0;height:fit-content")[1], 25);
    assert_eq!(page("top:0;bottom:10px;height:stretch;width:10px")[3], 80);
    assert_eq!(page("height:5px;min-height:min-content")[3], 40);
}

#[test]
fn pictures_controls_and_cells_take_the_words() {
    let svg = |css: &str| size(css, "<div style=width:100px;height:90px><svg id=t width=40 height=20></svg></div>");
    for word in ["min-content", "max-content", "fit-content"] {
        assert_eq!(svg(&format!("#t{{width:{word}}}")), [40, 20], "{word}");
        assert_eq!(svg(&format!("#t{{width:10px;min-width:{word}}}"))[0], 40, "{word}");
        assert_eq!(svg(&format!("#t{{height:5px;min-height:{word}}}"))[1], 20, "{word}");
    }
    assert_eq!(svg("#t{width:stretch}")[0], 100);
    let auto = size("", "<button id=t>abc</button>");
    for word in ["min-content", "max-content", "fit-content"] {
        assert_eq!(size(&format!("#t{{width:{word};height:{word}}}"), "<button id=t>abc</button>"), auto, "{word}");
        assert_eq!(size(&format!("#t{{width:3px;min-width:{word}}}"), "<button id=t>abc</button>"), auto, "{word}");
    }
    let cell = |css: &str| size(css, "<table cellspacing=0 cellpadding=0><tr><td id=t>abc def<td>x</table>")[0];
    assert_eq!(cell("#t{width:min-content}"), 36);
    assert_eq!(cell("#t{width:max-content}"), 84);
    let table = |css: &str| size(css, "<div style=width:90px><table id=t cellspacing=0 cellpadding=0><tr><td>abc def<td>xy z</table></div>")[0];
    assert_eq!(table("#t{width:min-content}"), 60);
    assert_eq!(table("#t{width:max-content}"), 132);
    // Text in a line and rows have no width of their own.
    assert_eq!(boxes("#t{width:min-content}#e{display:inline-block;width:5px;height:5px}", "<div><span id=t>abc def</span><i id=e></i></div>")("e")[0], 84);
}

#[test]
fn a_box_with_words_is_measured_once() {
    let (open, close) = ("<div class=w>".repeat(300), "</div>".repeat(300));
    let doc = crate::html::parse_loaded_document(&format!("<style>*{{margin:0}}.w{{width:fit-content;min-width:min-content;max-width:max-content}}</style>{open}abc def{close}"), &|| Ok(())).unwrap();
    let start = std::time::Instant::now();
    let page = layout(&doc, 400);
    let inner = (0..doc.nodes.len()).rfind(|&node| doc.attr(node, "class") == Some("w")).unwrap();
    assert_eq!(page.border_rects[inner].unwrap().width, 84);
    assert!(start.elapsed().as_secs() < 20);
}

#[test]
fn box_sizing_takes_the_edges_off_numbers_only() {
    // The edges are 120 px wide, more than the width asks for.
    let page = |css: &str| size(&format!("#t{{padding:0 50px;border:solid;border-width:0 10px;{css}}}"),
        "<div style=width:200px><div id=t>ab</div></div>")[0];
    assert_eq!(page("width:100px"), 220);
    assert_eq!(page("width:100px;box-sizing:border-box"), 120);
    assert_eq!(page("width:130px;box-sizing:border-box"), 130);
    assert_eq!(page("width:50%"), 220);
    assert_eq!(page("width:50%;box-sizing:border-box"), 120);
    assert_eq!(page("width:80%;box-sizing:border-box"), 160);
    for sizing in ["content-box", "border-box"] {
        assert_eq!(page(&format!("box-sizing:{sizing}")), 200, "{sizing}");
        assert_eq!(page(&format!("width:max-content;box-sizing:{sizing}")), 144, "{sizing}");
        // Margins stay outside.
        assert_eq!(page(&format!("margin:0 10px;box-sizing:{sizing}")), 180, "{sizing}");
    }
    let item = |css: &str| size(&format!("#t{{flex:none;padding:0 50px;border:solid;border-width:0 10px;{css}}}"),
        "<div style=display:flex;width:400px><div id=t>ab</div></div>")[0];
    assert_eq!(item("flex-basis:100px"), 220);
    assert_eq!(item("flex-basis:100px;min-width:0;box-sizing:border-box"), 120);
    // Its content keeps an item larger.
    assert_eq!(item("flex-basis:100px;box-sizing:border-box"), 144);
    assert_eq!(item("flex-basis:max-content;box-sizing:border-box"), 144);
}
