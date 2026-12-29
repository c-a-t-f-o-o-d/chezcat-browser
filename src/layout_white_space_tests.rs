//! Which white space of a page takes room, against the same page without it.
use super::*;

fn page(style: &str, body: &str) -> (Document, Layout) {
    let doc = crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;{style}}}</style><body>{body}</body>"));
    let page = layout(&doc, 400);
    (doc, page)
}

/// The text on each line with the places of its parts.
fn parts(page: &Layout) -> Vec<(String, i32, i32)> { page.runs.iter().filter(|run| !run.text.is_empty()).map(|run| (run.text.clone(), run.x, run.y)).collect() }

/// The letters with their places, however the text is divided.
fn letters(page: &Layout) -> Vec<(char, i32, i32)> {
    page.runs.iter().flat_map(|run| run.text.chars().enumerate().map(|(at, letter)| (letter, run.x + run.character_x(at), run.y))).collect()
}

fn same(style: &str, body: &str, twin: &str) {
    assert_eq!(letters(&page(style, body).1), letters(&page(style, twin).1), "{style} {body:?}");
}

fn width(doc: &Document, page: &Layout, id: &str) -> i32 {
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
    page.border_rects[node].as_ref().unwrap().width
}

#[test]
fn lines_of_source_in_scripts_without_spaces_belong_together() {
    for (body, twin) in [
        ("中文\n文字", "中文文字"), ("中文 \t\n  文字", "中文文字"), ("中文\n\n文字", "中文文字"),
        ("ひら\nカタ", "ひらカタ"), ("句。\n「引", "句。「引"), ("ｱ\nｲ", "ｱｲ"),
        // The characters next to the break can stand in other elements.
        ("<b>中</b>\n<i>文</i>", "<b>中</b><i>文</i>"), ("<b>中\n</b><i>文</i>", "<b>中</b><i>文</i>"), ("中<b>\n </b>文", "中<b></b>文"),
        ("中<!-- -->\n<!-- -->文", "中文"),
        // A place that already lets the line end needs no space.
        ("a\u{200b}\nb", "a\u{200b}b"), ("a\n\u{200b}b", "a\u{200b}b"),
    ] { same("", body, twin); }
    for (body, twin) in [
        ("中文 文字", "中文&#32;文字"), ("中\nb", "中 b"), ("a\n文", "a 文"), ("a\nb", "a b"),
        // Hangul has spaces between its words, and pictures stand like words.
        ("한\n글", "한 글"), ("한\n文", "한 文"), ("😀\n😀", "😀 😀"),
        ("中<img width=10 height=10>\n文", "中<img width=10 height=10> 文"),
    ] { same("", body, twin); }
    // Where lines are kept, their ends stay.
    let kept = page("white-space:pre-line", "中文\n文字").1;
    assert_eq!(parts(&kept).iter().map(|part| part.2).collect::<std::collections::BTreeSet<_>>().len(), 2);
}

#[test]
fn joined_lines_can_still_end_there_and_make_boxes_narrower() {
    let (doc, narrow) = page("", "<div style='width:24px'>中文\n文字</div>");
    assert_eq!(letters(&narrow).iter().map(|letter| (letter.1, letter.2 - letters(&narrow)[0].2)).collect::<Vec<_>>(), [(0, 0), (12, 0), (0, 20), (12, 20)]);
    drop(doc);
    let (doc, boxes) = page("", "<span id=a style='display:inline-block'>中文\n文字</span> <span id=b style='display:inline-block'>中文文字</span>");
    assert_eq!((width(&doc, &boxes, "a"), width(&doc, &boxes, "b")), (48, 48));
}

#[test]
fn direction_marks_do_not_keep_two_spaces_apart() {
    for (body, twin) in [
        ("a \u{200e} b", "a \u{200e}b"), ("a \u{200f}\u{200e} \u{200e} b", "a \u{200f}\u{200e}\u{200e}b"),
        ("a <b>\u{200e} b</b>", "a <b>\u{200e}b</b>"),
    ] { same("", body, twin); }
    same("white-space:pre", "a \u{200e} b", "a \u{200e}&#32;b");
}

#[test]
fn trimming_takes_the_space_around_an_element() {
    for (trim, body, twin) in [
        ("discard-before", "a <b>x</b> c", "a<b>x</b> c"), ("discard-after", "a <b>x</b> c", "a <b>x</b>c"),
        ("discard-after discard-before", "a \n <b>x</b>\t c", "a<b>x</b>c"),
        ("discard-before", "a<i> </i> <b>x</b> c", "a<i></i><b>x</b> c"),
        ("discard-inner", "a<b> x y </b>c", "a<b>x y</b>c"), ("discard-inner", "a<b> <i> x </i> </b>c", "a<b><i>x</i></b>c"),
        ("discard-inner", "a<b> \n </b>c", "a<b></b>c"), ("none", "a <b> x </b> c", "a <b>x </b>c"),
        // A box in the line trims the space beside it as well.
        ("discard-before discard-after", "a <b style='display:inline-block'>x</b> c", "a<b style='display:inline-block'>x</b>c"),
    ] { same("", &format!("<style>b{{white-space-trim:{trim}}}</style>{body}"), twin); }
    // Space that is kept is not collapsible, so only the inner kind takes it.
    let kept = |trim: &str| format!("<style>b{{white-space-trim:{trim}}}</style>a <b> x </b> c");
    same("white-space:pre", &kept("discard-before discard-after"), "a <b> x </b> c");
    same("white-space:pre", &kept("discard-inner"), "a <b>x</b> c");
}

#[test]
fn trimming_the_inside_of_a_block_keeps_the_indent_of_its_lines() {
    let block = |body: &str| format!("<div style='white-space:pre;white-space-trim:discard-inner'>{body}</div>");
    let plain = "<div style='white-space:pre'>  some\nlines\n  text</div>";
    // The parser takes the first end of a line in `pre`, so this is a `div`.
    for body in ["\n  some\nlines\n  text\n", " \n\n  some\nlines\n  text\n\t \n", "\n  some\nlines\n  text"] { same("", &block(body), plain); }
    // On the line of the text, the space stays.
    same("", &block("  a  "), "<div style='white-space:pre'>  a  </div>");
    same("", &block("\n<b>\n a</b>"), "<div style='white-space:pre'><b> a</b></div>");
    let (doc, page) = page("", &format!("<div id=a>{}</div>", block(" \n \n")));
    assert_eq!(page.border_rects[(0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap()].as_ref().unwrap().height, 0);
}

#[test]
fn many_elements_that_trim_the_same_space_are_quick() {
    let count = 4_000;
    let spaces = " ".repeat(200_000);
    let body = format!("<style>b{{white-space-trim:discard-before discard-after discard-inner}}</style>a{spaces}{}{spaces}c", "<b></b>".repeat(count));
    let started = std::time::Instant::now();
    same("", &body, &format!("a{}c", "<b></b>".repeat(count)));
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

#[test]
fn other_spaces_hang_at_the_end_of_a_line() {
    let last = |mode: &str, text: &str| {
        let page = page("", &format!("<div style='width:100px;text-align:right;white-space:{mode}'>{text}</div>")).1;
        letters(&page)[0].1
    };
    for mode in ["normal", "nowrap", "pre-line", "preserve-breaks nowrap"] {
        for space in ["\u{3000}", "\u{2003}", "\u{205f}\u{3000}"] {
            assert_eq!(last(mode, &format!("ab{space}")), 76, "{mode} {space:?}");
            assert_eq!(last(mode, &format!("ab{space}<br>c")), 76, "{mode} {space:?}");
        }
        // A space that does not break is like a letter.
        assert_eq!(last(mode, "ab\u{a0}"), 64, "{mode}");
    }
    // Preserved spaces hang before a forced end only if they do not fit.
    assert_eq!((last("pre-wrap", "ab\u{3000}\nc"), last("pre-wrap", "abcdefgh\u{3000}\nc")), (64, 0));
    assert_eq!((last("pre", "ab\u{3000}"), last("break-spaces", "ab\u{3000}")), (64, 64));
}

#[test]
fn a_space_that_hangs_needs_no_room() {
    let (_, narrow) = page("", "<div style='width:24px'>中文\u{3000}文</div>");
    let found = letters(&narrow);
    assert_eq!(found.iter().map(|letter| (letter.1, letter.2 - found[0].2)).collect::<Vec<_>>(), [(0, 0), (12, 0), (24, 0), (0, 20)]);
    let (doc, boxes) = page("", "<span id=a style='display:inline-block'>中文\u{3000}</span><span id=b style='display:inline-block'>中\u{3000}文</span><span id=c style='display:inline-block;white-space:pre'>中文\u{3000}</span>\
        <span id=d style='display:inline-block;width:min-content'>中文\u{3000}</span><span id=e style='display:inline-block;white-space:pre-line'>中文\u{3000}\n文</span>");
    assert_eq!(["a", "b", "c", "d", "e"].map(|id| width(&doc, &boxes, id)), [24, 36, 36, 12, 24]);
}

#[test]
fn the_mark_of_ogham_goes_from_the_end_of_a_line() {
    let texts = |style: &str, body: &str| page(style, body).1.runs.iter().map(|run| run.text.clone()).collect::<String>();
    assert_eq!(texts("", "ab\u{1680}\u{1680}"), "ab");
    assert_eq!(texts("", "ab\u{1680}cd"), "ab\u{1680}cd");
    assert_eq!(texts("white-space:pre-wrap", "ab\u{1680}"), "ab\u{1680}");
    assert_eq!(letters(&page("", "<div style='width:100px;text-align:right'>ab\u{1680}</div>").1)[0].1, 76);
}

#[test]
fn a_carriage_return_is_a_space_and_ends_no_line() {
    for (mode, twin) in [("normal", "a b"), ("pre", "a b"), ("pre-line", "a b"), ("pre-wrap", "a b")] {
        same(&format!("white-space:{mode}"), "a&#13;b", twin);
    }
}

#[test]
fn stops_of_tabs_count_the_spacing_of_their_block() {
    let second = |style: &str| letters(&page(&format!("white-space:pre;tab-size:4;{style}"), "a\tb").1).last().unwrap().1;
    // The width of four spaces with their spacing.
    assert_eq!([second(""), second("letter-spacing:2px"), second("word-spacing:3px"), second("letter-spacing:2px;word-spacing:3px")], [48, 56, 60, 68]);
    // The block decides, and not the element with the tab.
    let inner = page("white-space:pre;tab-size:4", "a<b style='word-spacing:9px'>\tb</b>").1;
    assert_eq!(letters(&inner).last().unwrap().1, 48);
}
