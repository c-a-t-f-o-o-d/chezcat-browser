//! What is painted over what around floats.
//! https://www.w3.org/TR/2011/REC-CSS2-20110607/zindex.html#painting-order
use super::*;

const RULES: &str = "html,body{margin:0}i{float:left;width:100px;height:50px}.a{background:#0000aa}.b{background:#0000bb}.c{background:#0000cc}.d{background:#0000dd}";

/// The backgrounds by their last digits and the texts, from the lowest up.
fn painted(css: &str, body: &str) -> String {
    let doc = crate::html::parse(&format!("<!doctype html><style>{RULES}{css}</style><body>{body}</body>"));
    let page = layout(&doc, 400);
    assert_eq!(page.items.len(), page.item_clips.len());
    page.items.iter().filter_map(|item| match item {
        PaintItem::Rect { color, .. } | PaintItem::RoundedRect { color, .. } => Some(format!("{color:x}")),
        PaintItem::Text(run) => Some(page.runs[*run].text.clone()),
        _ => None,
    }).collect::<Vec<_>>().join(" ")
}

#[test]
fn a_float_lies_over_later_blocks_and_under_their_text() {
    assert_eq!(painted("", "<i class=a>f</i><div class=b>x</div>"), "bb aa f x");
    assert_eq!(painted("", "<div class=b>x<i class=a>f</i></div><p class=c>y</p>"), "bb cc aa f x y");
    // Without floats nothing changes its order.
    assert_eq!(painted("i{float:none;display:block}", "<i class=a>f</i><div class=b>x</div>"), "aa f bb x");
}

/// The pointer meets what is painted last.
#[test]
fn the_pointer_finds_the_float_before_the_block_under_it() {
    let doc = crate::html::parse(&format!("<!doctype html><style>{RULES}</style><body><i id=f class=a></i><div id=b class=b style='height:20px'></div></body>"));
    let page = layout(&doc, 400);
    let at = |x, y| page.element_node_at(x, y).and_then(|node| doc.attr(node, "id"));
    assert_eq!([at(10, 10), at(10, 30), at(150, 10)], [Some("f"), Some("f"), Some("b")]);
}

#[test]
fn a_float_is_painted_as_a_whole() {
    assert_eq!(painted("", "<i class=a>f<b class=c style='display:block'>g</b></i><i class=d>h</i><div class=b>x</div>"), "bb aa f cc g dd h x");
    // Floats in floats, and in boxes of a line.
    assert_eq!(painted("", "<i class=a><i class=c>f</i><div class=d>g</div></i><div class=b>x</div>"), "bb aa dd cc f g x");
    assert_eq!(painted("s{display:inline-block}", "<div class=b>x<s class=a><i class=c>f</i><div class=d>g</div></s></div>"), "bb x aa dd cc f g");
}

#[test]
fn positioned_boxes_stay_above_floats() {
    assert_eq!(painted("p{position:relative}", "<p class=c>y</p><i class=a>f</i><div class=b>x</div>"), "bb aa f x cc y");
    assert_eq!(painted("p{position:relative;z-index:-1}", "<p class=c>y</p><i class=a>f</i><div class=b>x</div>"), "cc y bb aa f x");
    assert_eq!(painted("p{position:relative}", "<p class=d><i class=a>f</i><b style='display:block' class=c>y</b></p><div class=b>x</div>"), "bb x dd cc aa f y");
    assert_eq!(painted("p{opacity:.5}", "<p class=d><i class=a>f</i><b style='display:block' class=c>y</b></p><i class=b>x</i>"), "bb x dd cc aa f y");
}
