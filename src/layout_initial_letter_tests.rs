//! Large first letters: their size, their place, and the lines beside them.
//!
//! The text is 20 pixels high in lines of 30. The font has capitals of 0.7 em,
//! so the first baseline is 22 pixels below the upper edge of a block and the
//! capitals begin at 8. Over three lines a letter is 2 * 30 + 14 = 74 pixels
//! high. That makes its font 105.7 pixels high, with 72 pixels for an A, whose
//! ink begins 3 pixels from its left side and ends 69 pixels from there.
//! Bold letters have one pixel more at their right side.
use super::*;

fn page(css: &str, body: &str, zoom: f32) -> (Document, Layout) {
    let mut fonts = crate::fonts::Book::empty();
    let font = crate::font::Font::parse(&crate::font::tests::fixture_font_mapping(&[(0x5d0, 2), (0x915, 2), (0x6c38, 2)])).unwrap();
    fonts.add("One".into(), 400, false, std::sync::Arc::new(font)).unwrap();
    let doc = crate::html::parse(&format!("<!doctype html><style>html,body,p,div,td{{margin:0;padding:0}}body{{font:20px/30px One}}{css}</style><body>{body}</body>"));
    let page = build_viewport_with_fonts(&doc, 400, 600, zoom, &HashMap::new(), &HashMap::new(), None, &fonts);
    (doc, page)
}

/// The boxes of the elements with an id, and then the texts with the places of
/// their lines. For large letters these are the edges of their ink.
fn show(css: &str, body: &str) -> String {
    let (doc, page) = page(css, body, 1.0);
    let boxes = (0..doc.nodes.len()).filter_map(|node| {
        let rect = page.border_rects[node].as_ref()?;
        Some(format!("{}:{},{} {}x{}", doc.attr(node, "id")?, rect.x, rect.y, rect.width, rect.height))
    });
    let texts = page.runs.iter().map(|run| match run.shaped.as_ref().map(|shape| shape.ink()) {
        Some(ink) if ink.rows.len() > 25 => format!("{}@{},{}-{}", run.text, run.x, run.y + ink.top, run.y + ink.bottom()),
        _ => format!("{}@{},{}", run.text, run.x, run.y - 4),
    });
    boxes.chain(texts).collect::<Vec<_>>().join(" ")
}

#[track_caller]
fn check(css: &str, body: &str, wanted: &str) { assert_eq!(show(css, body), wanted, "{css} {body}"); }

const THREE: &str = "b{initial-letter:3}";

#[test]
fn a_letter_meets_the_first_and_the_last_of_its_lines() {
    check("p::first-letter{initial-letter:3}", "<p id=p>AVA</p>", "p:0,0 400x30 A@0,8-82 VA@69,0");
    check(THREE, "<p><b id=b>A</b>VA</p>", "b:3,8 67x74 A@0,8-82 VA@70,0");
    // One that is higher than it is deep goes up, and the first line moves
    // down for it. One that is deeper than high begins with the first line.
    check("p::first-letter{initial-letter:3 2}", "<p id=p>AVA</p>", "p:0,0 400x52 A@0,0-74 VA@69,22");
    check("b{initial-letter:3 raise}", "<p id=p><b>A</b>VA</p>", "p:0,0 400x82 A@0,0-74 VA@70,52");
    check("b{initial-letter:2 3}", "<p id=p><b>A</b>VA</p>", "p:0,0 400x30 A@0,8-52 VA@42,0");
    // The lines stay away from all of its depth.
    check("b{initial-letter:2 3}p{width:80px}", "<p><b id=b>A</b>VA VA VA VA</p>", "b:1,8 41x74 A@0,8-52 VA@42,0 VA@42,30 VA@42,60 VA@0,90");
    // The same at the first line alone, where a space stays.
    check("b{initial-letter:2 1}", "<p><b id=b>A</b> VA</p>", "b:1,0 41x44 A@0,0-44 VA@48,22");
}

#[test]
fn lines_go_around_a_letter_until_its_lower_edge() {
    let text = "VA ".repeat(14);
    let found = show("b{initial-letter:3}p{width:170px}", &format!("<p id=p><b>A</b>{text}</p>"));
    assert_eq!(found, "p:0,0 170x120 A@0,8-82 VA@70,0 VA@103,0 VA@136,0 VA@70,30 VA@103,30 VA@136,30 VA@70,60 VA@103,60 VA@136,60 VA@0,90 VA@33,90 VA@66,90 VA@99,90 VA@132,90");
    // Its margins count, and so does its box.
    check("b{initial-letter:3;margin:10px}", "<p id=p><b id=b>A</b>VA</p>", "p:0,0 400x32 b:13,10 67x74 A@10,10-84 VA@90,2");
    check("b{initial-letter:3;padding:4px;border:2px solid;margin:3px}", "<p id=p><b id=b>A</b>VA</p>", "p:0,0 400x31 b:3,3 79x86 A@6,9-83 VA@85,1");
    // Without room beside it the first line is below.
    check("b{initial-letter:3}#p{width:40px}", "<p id=p><b id=b>A</b>VA</p>", "p:0,0 40x112 b:3,8 67x74 A@0,8-82 VA@0,82");
    // Lines that end in the markup are beside it as well.
    check(THREE, "<p id=p><b>A</b><br>VA</p>", "p:0,0 400x60 A@0,8-82 VA@70,30");
}

#[test]
fn the_points_that_meet_can_be_chosen() {
    // The edges of the lines: 90 pixels, so 90 / 0.7 * 0.68 for the letter.
    check("b{initial-letter:3;initial-letter-align:leading}", "<p><b id=b>A</b>VA</p>", "b:3,0 82x90 A@0,0-90 VA@85,0");
    // The border box: 62 pixels are left for the letter.
    check("b{initial-letter:3;padding:4px;border:2px solid;margin:3px;initial-letter-align:border-box}", "<p id=p><b id=b>A</b>VA</p>", "p:0,0 400x30 b:3,8 69x74 A@7,14-76 VA@75,0");
    // Ideographs and the line that letters hang from, for these languages.
    check(THREE, "<p lang=zh><b id=b>\u{6c38}</b>\u{6c38}</p>", "b:3,8 67x74 \u{6c38}@0,8-82 \u{6c38}@70,0");
    check(THREE, "<p lang=hi><b id=b>\u{915}</b>\u{915}</p>", "b:3,8 67x74 \u{915}@0,8-82 \u{915}@70,0");
}

#[test]
fn boxes_have_the_height_of_the_lines() {
    check("b{initial-letter:3;display:inline-block;width:50px}", "<p><b id=b></b>VA</p>", "b:0,8 50x74 VA@50,0");
    check("b{initial-letter:3;display:inline-block;width:50px;padding:5px 0}", "<p><b id=b></b>VA</p>", "b:0,3 50x84 VA@50,0");
    check("b{initial-letter:3;display:inline-block;width:50px;padding:5px 0;initial-letter-align:border-box}", "<p><b id=b></b>VA</p>", "b:0,8 50x74 VA@50,0");
    check("b{initial-letter:2 3;display:inline-block;width:50px}", "<p><b id=b></b>VA</p>", "b:0,8 50x74 VA@50,0");
    check("b{initial-letter:3;display:inline-block;width:50px;height:20px}", "<p><b id=b></b>VA</p>", "b:0,62 50x20 VA@0,0");
    check("img{initial-letter:3}", "<p><img id=b width=20>VA</p>", "b:0,8 20x74 VA@20,0");
    check("b{initial-letter:3}", "<p><b id=b><img width=20 height=40></b>VA</p>", "b:0,8 20x74 VA@20,0");
    // Sizes of its own count for a letter too.
    check("b{initial-letter:3;width:100px;height:120px;text-align:center}", "<p><b id=b>A</b>VA</p>", "b:0,8 100x120 A@14,8-82 VA@100,0");
}

#[test]
fn lines_can_follow_the_shape() {
    let text = format!("<p><b>A</b>{}</p>", "VA ".repeat(12));
    let starts = |css: &str| {
        let (_, page) = page(&format!("b{{initial-letter:3;{css}}}p{{width:170px}}"), &text, 1.0);
        let mut lines: Vec<(i32, i32)> = Vec::new();
        for run in &page.runs[1..] { if lines.last().is_none_or(|line| line.0 != run.y) { lines.push((run.y, run.x)); } }
        lines.into_iter().map(|line| line.1).collect::<Vec<_>>()
    };
    assert_eq!(starts(""), [70, 70, 70, 0]);
    assert_eq!(starts("initial-letter-wrap:first"), [52, 70, 70, 0]);
    assert_eq!(starts("initial-letter-wrap:all"), [52, 62, 70, 0]);
    assert_eq!(starts("initial-letter-wrap:-10px"), [60, 70, 70, 0]);
    assert_eq!(starts("initial-letter-wrap:10%"), [77, 70, 70, 0]);
    // Without that sign in the font it counts as wide as the text is high.
    assert_eq!(starts("initial-letter-wrap:grid;font-weight:400"), [80, 80, 80, 0, 0]);
    assert_eq!(starts("initial-letter-wrap:all;margin-right:8px"), [60, 70, 78, 0]);
    // Before a space the first line stays away.
    check("b{initial-letter:3;initial-letter-wrap:first}", "<p><b>A</b> VA</p>", "A@0,8-82 VA@70,0");
    check("b{initial-letter:3;initial-letter-wrap:first}", "<p dir=rtl><b>\u{5d0}</b>\u{5d0}</p>", "\u{5d0}@328,8-82 \u{5d0}@335,0");
}

#[test]
fn a_letter_moves_with_its_line() {
    check("p{width:200px;text-align:center}b{initial-letter:3}", "<p><b id=b>A</b>VA</p>", "b:54,8 67x74 A@51,8-82 VA@121,0");
    check("p{width:200px;text-align:right}b{initial-letter:3}", "<p><b id=b>A</b>VA VA VA VA VA</p>", "b:7,8 67x74 A@4,8-82 VA@74,0 VA@107,0 VA@140,0 VA@173,0 VA@173,30");
    check("p{text-indent:20px}b{initial-letter:3}", "<p><b id=b>A</b>VA<br>VA</p>", "b:23,8 67x74 A@20,8-82 VA@90,0 VA@90,30");
    check(THREE, "<p dir=rtl><b id=b>\u{5d0}</b>\u{5d0}\u{5d0}</p>", "b:331,8 67x74 \u{5d0}@328,8-82 \u{5d0}\u{5d0}@304,0");
    check(THREE, "<p dir=rtl><bdo dir=rtl><b id=b>A</b></bdo>VA</p>", "b:331,8 67x74 A@328,8-82 VA@304,0");
    check(THREE, "<p dir=auto><b id=b>\u{5d0}</b>\u{5d0}</p>", "b:331,8 67x74 \u{5d0}@328,8-82 \u{5d0}@317,0");
}

#[test]
fn what_follows_a_short_block_makes_room_too() {
    // Lines of the next block stand beside the letter as well.
    check(THREE, "<p id=p><b>A</b></p><p id=q>VA</p>", "p:0,0 400x30 q:0,30 400x30 A@0,8-82 VA@70,30");
    // A block with a letter or a flow of its own, and one that clears that
    // side, begin below.
    check(THREE, "<p><b>A</b></p><p id=q><b>A</b>VA</p>", "q:0,82 400x30 A@0,8-82 A@0,90-164 VA@70,82");
    check(THREE, "<p><b>A</b></p><div id=q style='overflow:hidden'>VA</div>", "q:0,82 400x30 A@0,8-82 VA@0,82");
    check(THREE, "<p><b>A</b></p><div id=q style='clear:left'>VA</div>", "q:0,82 400x30 A@0,8-82 VA@0,82");
    check(THREE, "<p><b>A</b></p><div id=q style='clear:right'>VA</div>", "q:0,30 400x30 A@0,8-82 VA@70,30");
    // A box with a flow of its own holds it.
    check("b{initial-letter:3}#p{float:left}", "<p id=p><b>A</b>VA VA</p>", "p:0,0 130x82 A@0,8-82 VA@70,0 VA@103,0");
    check(THREE, "<table cellspacing=0><tr><td id=q><b>A</b>VA</td></tr></table>", "q:0,0 97x82 A@0,8-82 VA@70,0");
}

#[test]
fn floats_go_to_the_edge_or_below_the_letter() {
    let css = "b{initial-letter:3}u{float:left;width:30px;height:10px}";
    check(css, "<p><b id=b>A</b><u id=u></u>VA</p>", "b:33,8 67x74 u:0,0 30x10 A@30,8-82 VA@100,0");
    check(css, "<p><b id=b>A</b>VA<br>VA <u id=u></u>VA</p>", "b:3,8 67x74 u:0,82 30x10 A@0,8-82 VA@70,0 VA@70,30 VA@103,30");
    check(&format!("{css}u{{float:right}}"), "<p><b id=b>A</b>VA<br>VA <u id=u></u>VA</p>", "b:3,8 67x74 u:370,30 30x10 A@0,8-82 VA@70,0 VA@70,30 VA@103,30");
    // What clears a side for a float does not look at the letter.
    check(&format!("{css}u{{float:right;clear:left}}"), "<p><b>A</b>VA<br><u id=u></u>VA</p>", "u:370,30 30x10 A@0,8-82 VA@70,0 VA@70,30");
}

#[test]
fn baselines_come_from_the_line_beside_the_letter() {
    // The font has no digits. Those of the other one are higher, and stand on
    // the same baseline.
    check(THREE, "<ol style='margin:0'><li><b>A</b>VA<li>VA</ol>", "1.@-10,-3 A@32,8-82 VA@102,0 2.@-10,27 VA@102,30");
    check("b{initial-letter:3 2}td{vertical-align:baseline}", "<table cellspacing=0><tr><td><b>A</b>VA</td><td id=r>VA</td></tr></table>", "r:97,0 27x74 A@0,0-74 VA@70,22 VA@97,22");
    check("b{initial-letter:3 2}#p{display:inline-flex;align-items:baseline}", "VA<div id=p><div><b>A</b>VA</div><div>VA</div></div>VA", "p:27,0 124x74 VA@0,22 A@27,0-74 VA@97,22 VA@124,22 VA@151,22");
    check("b{initial-letter:3}#p{display:inline-block}", "VA<div id=p><b>A</b>VA</div>VA", "p:27,0 97x82 VA@0,0 A@27,8-82 VA@97,0 VA@124,0");
}

#[test]
fn vertical_lines_have_large_letters() {
    // The page turned by a quarter: its lines begin at the right.
    let found = show("b{initial-letter:3}#p{writing-mode:vertical-rl;height:200px}", "<p id=p><b id=b>A</b>VA VA</p>");
    assert!(found.starts_with("p:0,0 82x200 b:0,3 74x67 ") && found.ends_with(" VA@56,66 VA@56,99"), "{found}");
}

#[test]
fn only_what_begins_a_block_is_a_large_letter() {
    let usual = "A@0,0 VA@14,0";
    for body in ["<p>A<b>VA</b></p>", "<p><u>A</u><b>VA</b></p>"] {
        check("b,u{font-weight:400;text-decoration:none}b{initial-letter:3}", body, usual);
    }
    for css in ["float:left", "initial-letter:normal"] { check(&format!("p::first-letter{{initial-letter:3;{css}}}"), "<p>AVA</p>", usual); }
    check("b{initial-letter:3}", "<p><b id=b> </b>VA</p>", "VA@0,0");
    // Letters of the other direction are not at the beginning of their line.
    check(THREE, "<p><b>\u{5d0}</b>\u{5d0}</p>", "\u{5d0}@14,0 \u{5d0}@0,0");
    // Blank text, comments, floats and outer inline elements may be before it.
    check(THREE, "<p> <!-- x --><u><i><b>A</b>VA</i></u></p>", "A@0,8-82 VA@70,0");
}

#[test]
fn several_lines_of_a_letter_have_their_own_height() {
    check(THREE, "<p id=p><b>A<br>A</b>VA</p>", "p:0,0 400x112 A@0,0-74 A@0,90-164 VA@70,82");
}

#[test]
fn zoom_and_edges_of_the_numbers() {
    let (_, double) = page(THREE, "<p><b>A</b>VA</p>", 2.0);
    let ink = double.runs[0].shaped.as_ref().unwrap().ink();
    assert_eq!((double.runs[0].y + ink.top, double.runs[0].y + ink.bottom()), (16, 164));
    for css in ["b{initial-letter:1000000}", "b{initial-letter:1e30 1}", "b{initial-letter:2 2000000000}", "b{initial-letter:3}p{line-height:0}", "b{initial-letter:3}p{font-size:0}", "b{initial-letter:3;margin:-500px}", "b{initial-letter:3;padding:9999px}",
        "b{initial-letter:3;initial-letter-wrap:-9999px}", "b{initial-letter:3;initial-letter-wrap:all}p{line-height:10000px}"] {
        for zoom in [0.25, 1.0, 5.0] {
            let (_, page) = page(css, "<p><b>A</b>VA VA</p><p><b>A</b></p>", zoom);
            // Nothing stands below the end of the page.
            let texts: Vec<_> = page.runs.iter().map(|run| &run.text[..]).collect();
            let huge = ["000000}", "1e30"].iter().any(|size| css.contains(size));
            assert!(texts == ["A", "VA", "VA", "A"] || huge && texts.first() == Some(&"A"), "{css} {zoom} {texts:?}");
        }
    }
}
