use super::*;

/// Without fonts a letter of 16 pixels is 12 wide and reaches 14 above and 4
/// below the baseline, its line 15 and 5.
fn page(style: &str, body: &str) -> (Document, Layout) {
    let mut doc = crate::html::parse(&format!("<!doctype html><style>*{{margin:0;padding:0}}body{{font-size:16px}}{style}</style><body>{body}</body>"));
    doc.scripting_enabled = true;
    let page = layout(&doc, 400);
    (doc, page)
}

/// The upper edge of the letters of a text.
fn letters(page: &Layout, text: &str) -> i32 {
    page.runs.iter().find(|run| run.text == text).unwrap_or_else(|| panic!("no {text}: {:?}", page.runs.iter().map(|run| &run.text).collect::<Vec<_>>())).y
}

fn rect((doc, page): &(Document, Layout), id: &str) -> [i32; 4] {
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
    let rect = page.border_rects[node].as_ref().unwrap_or_else(|| panic!("no box of {id}"));
    [rect.x, rect.y, rect.width, rect.height]
}

#[test]
fn text_is_raised_and_lowered_and_its_line_holds_it() {
    // How far b is above a, how far a is below the upper edge of the line, and
    // the height of the line.
    for (value, raised, first, height) in [("baseline", 0, 1, 20), ("alphabetic", 0, 1, 20), ("5px", 5, 6, 25), ("-7px", -7, 1, 27), ("50%", 10, 11, 30), ("-10%", -2, 1, 22),
        ("super", 5, 6, 25), ("sub", -3, 1, 23), ("0.5em", 8, 9, 28), ("calc(50% - 4px)", 6, 7, 26), ("middle", 0, 1, 20), ("text-top 5px", 5, 6, 25), ("text-bottom", 0, 1, 20)] {
        let page = page("", &format!("<div id=d>a<span style='vertical-align:{value}'>b</span></div>"));
        assert_eq!(letters(&page.1, "a") - letters(&page.1, "b"), raised, "{value}");
        assert_eq!((letters(&page.1, "a"), rect(&page, "d")[3]), (first, height), "{value}");
    }
}

#[test]
fn raised_elements_add_up_and_the_longhands_do_the_same() {
    let twice = page("", "<div id=d>a<sup>b<sup>c</sup></sup><sub>e</sub>f</div>");
    // The second one is 4 above the first, a third of 12.8 pixels. Its own
    // letters are smaller and reach 7 above the baseline instead of 14.
    assert_eq!(["b", "c", "e", "f"].map(|text| letters(&twice.1, "a") - letters(&twice.1, text)), [5, 9 - 7, -3, 0]);
    assert_eq!(rect(&twice, "d")[3], (15 + 5) + (5 + 3));
    let one = page("", "<div id=d>a<span style='vertical-align:text-top 3px'>b</span></div>");
    let two = page("", "<div id=d>a<span style='alignment-baseline:text-top;baseline-shift:3px'>b</span></div>");
    assert_eq!(letters(&one.1, "b"), letters(&two.1, "b"));
}

#[test]
fn another_size_of_text_meets_the_kind_of_baseline() {
    // Letters of 32 pixels reach 28 above, 8 below, and x has 20 pixels.
    for (value, raised) in [("baseline", 0), ("text-top", 14 - 28), ("text-bottom", -4 + 8), ("ideographic", -4 + 8), ("middle", 5 - 10), ("central", 5 - 10), ("mathematical", 5 - 10)] {
        let page = page("", &format!("<div>a<span style='font-size:32px;vertical-align:{value}'>b</span></div>"));
        assert_eq!(letters(&page.1, "a") + 14 - (letters(&page.1, "b") + 28), raised, "{value}");
    }
}

#[test]
fn boxes_stand_with_their_margins_on_the_line() {
    // The box is 40 high with 4 above and 6 below: 50 in all.
    let boxed = |value: &str, inner: &str| page("#b{display:inline-block;width:10px;height:40px;margin:4px 0 6px}", &format!("<div id=d>a<span id=b style='vertical-align:{value}'>{inner}</span></div>"));
    for (value, above) in [("baseline", 50), ("text-bottom", 50 - 4), ("text-top", 14), ("middle", 5 + 25), ("central", 5 + 25), ("8px", 58), ("sub", 47)] {
        let page = boxed(value, "");
        let baseline = letters(&page.1, "a") + 14;
        assert_eq!(baseline - (rect(&page, "b")[1] - 4), above, "{value}");
        assert_eq!(rect(&page, "d")[3], above.max(15) + (50 - above).max(5), "{value}");
    }
    // Its last line gives the baseline, or its first.
    let lines = "x<br>y";
    let last = boxed("baseline", lines);
    assert_eq!(letters(&last.1, "a"), letters(&last.1, "y"));
    let first = boxed("first", lines);
    assert_eq!(letters(&first.1, "a"), letters(&first.1, "x"));
    for display in ["inline-flex", "inline-grid", "inline-table"] {
        let of = |value: &str| page("", &format!("<div>a<span style='display:{display};vertical-align:{value}'>x<br>y</span></div>")).1;
        for (value, line) in [("baseline", "x"), ("first", "x"), ("last", "y")] {
            let page = of(value);
            assert_eq!(letters(&page, "a"), letters(&page, line), "{display} {value}");
        }
    }
}

#[test]
fn a_picture_stands_on_the_end_of_its_margin() {
    let page = page("", "<div id=d>a<canvas id=b width=10 height=30 style='margin:2px 0 6px;padding:3px;border:1px solid'></canvas></div>");
    assert_eq!(letters(&page.1, "a") + 14, rect(&page, "b")[1] + 38 + 6);
    assert_eq!(rect(&page, "d")[3], 46 + 5);
}

#[test]
fn boxes_follow_the_sides_of_the_line() {
    let small = "display:inline-block;width:10px;height:10px";
    let page = page("", &format!("<div id=d>a<i style='display:inline-block;width:5px;height:60px'></i><b id=t style='{small};vertical-align:top'></b><b id=c style='{small};vertical-align:center'></b><b id=u style='{small};vertical-align:bottom'></b></div>"));
    assert_eq!(rect(&page, "d")[3], 65);
    assert_eq!(["t", "c", "u"].map(|id| rect(&page, id)[1]), [0, 27, 55]);
}

#[test]
fn a_line_grows_for_a_box_that_follows_its_side() {
    let tall = |side: &str| page("", &format!("<div id=d>a<b id=b style='display:inline-block;width:10px;height:60px;vertical-align:{side}'></b></div>e"));
    for (side, first) in [("top", 1), ("bottom", 41), ("center", 21)] {
        let page = tall(side);
        assert_eq!((letters(&page.1, "a"), rect(&page, "b")[1], rect(&page, "d")[3], letters(&page.1, "e")), (first, 0, 60, 61), "{side}");
    }
}

#[test]
fn what_stands_in_an_element_at_a_side_goes_with_it() {
    // The element has a line of 20, and b in it is raised by 6.
    let page = page("", "<div id=d>a<i style='display:inline-block;width:5px;height:60px'></i><span id=s style='vertical-align:top'>x<span style='vertical-align:6px'>b</span></span></div>");
    assert_eq!((letters(&page.1, "b"), letters(&page.1, "x")), (1, 7));
    assert_eq!(rect(&page, "s")[1], 7);
    // One that follows another side leaves it.
    let page = self::page("", "<div>a<i style='display:inline-block;width:5px;height:60px'></i><span style='vertical-align:top'>x<span style='vertical-align:bottom'>b</span></span></div>");
    assert_eq!((letters(&page.1, "x"), letters(&page.1, "b")), (1, 46));
}

#[test]
fn an_element_over_many_lines_stands_the_same_in_each() {
    for (value, raised) in [("5px", 5i32), ("-3px", -3)] {
        let page = page("", &format!("<div id=d style='width:60px'>a <span style='vertical-align:{value}'>bb cc<br>dd</span> e</div>"));
        let line = 20 + raised.abs();
        let first = 1 + raised.max(0);
        assert_eq!((letters(&page.1, "a"), letters(&page.1, "bb")), (first, first - raised), "{value}");
        assert_eq!(letters(&page.1, "cc") % line, first - raised, "{value}");
        assert_eq!((letters(&page.1, "dd") % line, letters(&page.1, "e") % line), (first - raised, first), "{value}");
        assert_eq!(rect(&page, "d")[3], 3 * line);
    }
    let page = page("", "<div id=d style='width:60px'>a <span style='vertical-align:top'>bb cc<br>dd</span> e</div>");
    assert_eq!(["a", "bb", "cc", "dd", "e"].map(|text| letters(&page.1, text)), [1, 1, 21, 41, 41]);
}

#[test]
fn an_element_has_the_box_of_its_own_font() {
    let page = page("span{background:#123456}", "<div>a<span id=s>b<sup id=u>c</sup><i style='display:inline-block;width:5px;height:60px'></i></span></div>");
    let top = letters(&page.1, "b");
    assert_eq!((rect(&page, "s")[1], rect(&page, "s")[3]), (top, 18));
    assert_eq!((rect(&page, "u")[1], rect(&page, "u")[3]), (top - 5, 18));
    let painted: Vec<_> = page.1.items.iter().filter_map(|item| match item { PaintItem::Rect { y, height, color: 0x123456, .. } => Some((*y, *height)), _ => None }).collect();
    assert_eq!(painted, [(top, 18)]);
    // One with letters of another font at a side of the line.
    let side = self::page("span{background:#123456;vertical-align:bottom}", "<div>a<i style='display:inline-block;width:5px;height:60px'></i><span id=s>b<sup>c</sup></span></div>");
    assert_eq!(rect(&side, "s")[1], letters(&side.1, "b"));
}

#[test]
fn an_element_keeps_its_box_around_one_at_another_side() {
    let page = page("#s{background:#123456;vertical-align:top}#u{vertical-align:bottom}", "<div>a<i style='display:inline-block;width:5px;height:60px'></i><span id=s>x<span id=u>b</span></span></div>");
    assert_eq!((letters(&page.1, "x"), letters(&page.1, "b")), (1, 46));
    assert_eq!((rect(&page, "s")[1], rect(&page, "s")[3]), (1, 18));
    let painted: Vec<_> = page.1.items.iter().filter_map(|item| match item { PaintItem::Rect { y, height, color: 0x123456, .. } => Some((*y, *height)), _ => None }).collect();
    assert_eq!(painted, [(1, 18)]);
}

#[test]
fn a_raised_line_makes_room_beside_floats() {
    // The second float begins 25 pixels below the line, which is 20 high, or
    // 40 with b. Then a has to begin beside both.
    let place = |value: &str| {
        let (_, page) = page("", &format!("<div style='width:100px'><i style='float:left;width:20px;height:25px'></i><i style='float:left;clear:left;width:50px;height:30px'></i>a<span style='vertical-align:{value}'>b</span></div>"));
        page.runs.iter().find(|run| run.text == "a").unwrap().x
    };
    assert_eq!((place("0"), place("20px"), place("-20px")), (20, 50, 50));
}

#[test]
fn deeply_nested_elements_at_the_sides_are_quick() {
    let (open, close) = ("<b style='vertical-align:top'>a".repeat(3_000), "</b>".repeat(3_000));
    let words = "<i>b</i>".repeat(5_000);
    let started = std::time::Instant::now();
    let page = page("", &format!("<div>{open}{words}{close}</div>"));
    assert!(page.1.runs.len() > 3_000);
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

#[test]
fn empty_elements_count_with_their_height_and_empty_lines_do_not() {
    // An element without text has a line of its own font.
    let page = page("", "<div id=d>a<span style='vertical-align:10px'></span></div><div id=e><span style='vertical-align:10px'></span></div>");
    assert_eq!((rect(&page, "d")[3], rect(&page, "e")[3]), (30, 0));
    // The marks of empty elements stand where their text would.
    let marks = self::page("", "<div>a<span id=s style='vertical-align:7px'></span><span style='vertical-align:7px'>b</span></div>");
    assert_eq!(rect(&marks, "s")[1], letters(&marks.1, "b"));
}

#[test]
fn lines_have_no_room_between_them_and_less_than_none_in_them() {
    // A line of 8 pixels takes 5 from both sides of the letters.
    let page = page("", "<div id=d style='line-height:8px'>a<span style='vertical-align:-4px'>b</span><br>c</div>");
    assert_eq!((letters(&page.1, "a"), letters(&page.1, "b"), rect(&page, "d")[3]), (-5, -1, 20));
    assert_eq!(letters(&page.1, "c"), 12 - 5);
    // A number is multiplied by the size of each element, a length is not.
    for (height, all) in [("2", 64), ("2em", 26 + 11)] {
        let page = self::page("", &format!("<div id=d style='line-height:{height}'>a<span style='font-size:32px'>b</span></div>"));
        assert_eq!(rect(&page, "d")[3], all, "{height}");
    }
}

#[test]
fn elements_without_a_box_leave_the_place_to_those_around() {
    let page = page("", "<div>a<big style='font-size:32px'><span style='display:contents;vertical-align:20px;font-size:8px'><i style='vertical-align:super;font-size:16px'>b</i></span></big></div>");
    // A third of the 32 pixels of the element with a box.
    assert_eq!(letters(&page.1, "a") - letters(&page.1, "b"), 11);
}

#[test]
fn cells_place_their_content_in_the_row() {
    let row = |cell: &str, value: &str| page("table{border-spacing:0}td{font-size:16px}", &format!("<table><tr {value}><td {cell}>a<td style='height:100px'>b<br>c</table>")).1;
    for (cell, row_value, place) in [("style='vertical-align:top'", "", 0), ("style='vertical-align:bottom'", "", 80), ("", "", 40), ("style='vertical-align:middle'", "", 40), ("valign=top", "", 0), ("", "valign=bottom", 80),
        ("valign=top style='vertical-align:bottom'", "", 80), ("", "style='vertical-align:top'", 0), ("valign=nonsense", "", 40)] {
        assert_eq!(letters(&row(cell, row_value), "a"), place + 1, "{cell} {row_value}");
    }
    // Cells on the baseline share it, and the row has room for them.
    let shared = page("table{border-spacing:0}td{vertical-align:baseline;font-size:16px}", "<table id=t><tr><td>a<td style='font-size:32px'>b<br>c<td style='padding-top:30px'>e<td style='vertical-align:top'>f</table>");
    assert_eq!([letters(&shared.1, "a") + 14, letters(&shared.1, "b") + 28, letters(&shared.1, "e") + 14, letters(&shared.1, "f")], [45, 45, 45, 1]);
    // The first line of b begins 15 pixels below the row and has 80 with c.
    assert_eq!(rect(&shared, "t")[3], 45 - 30 + 80);
    // The height of a cell counts for its row. Its content stands in all of it.
    for (value, place) in [("top", 0), ("middle", 40), ("bottom", 80), ("baseline", 0)] {
        let own = page("table{border-spacing:0}td{font-size:16px}", &format!("<table id=t><tr><td style='height:100px;vertical-align:{value}'>a</table>"));
        assert_eq!((letters(&own.1, "a"), rect(&own, "t")[3]), (place + 1, 100), "{value}");
    }
    // A cell without a line has its baseline at the end of its content.
    let empty = page("table{border-spacing:0}td{vertical-align:baseline;font-size:16px}", "<table id=t><tr><td style='height:40px'>a<td style='height:40px'><canvas width=9 height=20 style='display:block'></canvas></table>");
    assert_eq!((letters(&empty.1, "a") + 14, rect(&empty, "t")[3]), (20, 40));
    // Boxes that are cells by their style only stand on the baseline.
    let plain = page("i{display:table-cell}", "<div style='display:table'><div style='display:table-row'><i>a</i><i style='height:80px'>b</i></div></div>").1;
    assert_eq!(letters(&plain, "a"), 1);
}

#[test]
fn attributes_of_pictures_place_them() {
    let above = |value: &str| {
        let mut doc = crate::html::parse(&format!("<!doctype html><style>*{{margin:0}}</style><body><div>a<iframe></iframe><input type=image id=b width=10 height=40 src=x align={value} alt=q></div>"));
        doc.scripting_enabled = true;
        let page = layout(&doc, 400);
        let style = crate::css::compute(&doc, &HashMap::new());
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("b")).unwrap();
        let _ = page;
        (style[node].alignment_baseline, style[node].baseline_shift.clone())
    };
    use AlignmentBaseline::*;
    for (value, line, shift) in [("top", Baseline, BaselineShift::Top), ("texttop", TextTop, BaselineShift::NONE), ("absmiddle", Middle, BaselineShift::NONE), ("ABSBOTTOM", Baseline, BaselineShift::Bottom),
        ("middle", MiddleOnBaseline, BaselineShift::NONE), ("bottom", Baseline, BaselineShift::NONE), ("nonsense", Baseline, BaselineShift::NONE)] {
        assert_eq!(above(value), (line, shift), "{value}");
    }
}

#[test]
fn boxes_that_are_blocks_do_not_follow_the_property() {
    let place = |value: &str| { let page = page("", &format!("<div style='display:flex;height:50px;align-items:flex-start'><b id=x style='vertical-align:{value}'>a</b></div><canvas id=y width=5 height=5 style='display:block;vertical-align:{value}'></canvas><b id=z style='float:left;vertical-align:{value}'>c</b>")); ["x", "y", "z"].map(|id| rect(&page, id)) };
    for value in ["top", "20px", "middle"] { assert_eq!(place(value), place("baseline"), "{value}"); }
}

#[test]
fn zoom_scales_what_is_raised() {
    let mut doc = crate::html::parse("<!doctype html><style>*{margin:0}</style><body style='font-size:16px'>a<span style='vertical-align:6px'>b</span><span style='vertical-align:super'>c</span>");
    doc.scripting_enabled = true;
    for (zoom, raised) in [(1.0, [6, 5]), (2.0, [12, 11]), (0.5, [3, 3])] {
        let page = build_viewport(&doc, 400, 300, zoom, &HashMap::new(), &HashMap::new());
        assert_eq!(["b", "c"].map(|text| letters(&page, "a") - letters(&page, text)), raised, "{zoom}");
    }
}

#[test]
fn boxes_share_the_dominant_baseline_of_their_parent() {
    let raised = |value: &str, markup: &str| {
        let page = page("big{font-size:32px}", &format!("<div style='dominant-baseline:{value}'>{markup}</div>"));
        letters(&page.1, "a") + 14 - (letters(&page.1, "b") + 28)
    };
    for (value, height) in [("auto", 0), ("alphabetic", 0), ("text-top", 14 - 28), ("text-bottom", -4 + 8), ("ideographic", 4), ("middle", 5 - 10), ("central", 5 - 10), ("mathematical", 5 - 10), ("hanging", -11)] {
        assert_eq!(raised(value, "a<big>b</big>"), height, "{value}");
        // An element between them has the metrics of its parent.
        assert_eq!(raised(value, "a<i><big>b</big></i>"), height, "{value} nested");
        assert_eq!(raised(value, "a<big style='vertical-align:alphabetic'>b</big>"), 0, "{value} alphabetic");
        assert_eq!(raised(value, "a<big style='vertical-align:3px'>b</big>"), height + 3, "{value} 3px");
    }
    assert_eq!(raised("middle", "a<big style='vertical-align:text-top'>b</big>"), 14 - 28);
    assert_eq!(raised("text-top", "<i style='dominant-baseline:auto'>a<big>b</big></i>"), 0);
    // A box without letters has its edges.
    let page = page("", "<div style='dominant-baseline:text-top'>a<canvas id=c width=9 height=30></canvas></div>");
    assert_eq!(rect(&page, "c")[1], letters(&page.1, "a"));
}

/// The height of the element d in the three modes of a document.
fn heights(style: &str, body: &str) -> [i32; 3] {
    ["", "<!doctype html public '-//W3C//DTD XHTML 1.0 Transitional//EN' 'x'>", "<!doctype html>"].map(|kind| {
        let doc = crate::html::parse(&format!("{kind}<style>*{{margin:0;padding:0}}body{{font-size:16px}}table{{border-spacing:0}}{style}</style><body>{body}</body>"));
        let page = layout(&doc, 400);
        rect(&(doc, page), "d")[3]
    })
}

#[test]
fn lines_of_old_pages_have_no_strut() {
    // A picture leaves no room below itself for letters that are not there.
    let picture = "<img width=10 height=30>";
    assert_eq!(heights("", &format!("<div id=d>{picture}</div>")), [30, 30, 35]);
    assert_eq!(heights("", &format!("<table id=d><tr><td>{picture}</table>")), [30, 30, 35]);
    assert_eq!(heights("", &format!("<div id=d><a href=x>{picture}</a> {picture}</div>")), [30, 30, 35]);
    assert_eq!(heights("", &format!("<div style='display:flex'><div id=d>{picture}</div></div>")), [30, 30, 35]);
    assert_eq!(heights("", &format!("<b id=d style='display:inline-block'>{picture}</b>")), [30, 30, 35]);
    // The height of lines counts where text is.
    assert_eq!(heights("#d{line-height:60px}i{line-height:20px}", "<div id=d><i>a</i></div>"), [20, 20, 60]);
    assert_eq!(heights("#d{line-height:60px}i{line-height:20px}", "<div id=d><i>a</i>b</div>"), [60; 3]);
    assert_eq!(heights("i{line-height:60px}b{line-height:20px}", "<div id=d><i><b>a</b></i></div>"), [20, 20, 60]);
    assert_eq!(heights("i{line-height:60px}", "<div id=d>a<i></i></div>"), [20, 20, 60]);
    // Edges at the sides of an element count as text does, others do not.
    assert_eq!(heights("i{line-height:60px;padding-left:1px}", "<div id=d>a<i></i></div>"), [60; 3]);
    assert_eq!(heights("i{line-height:60px;border-right:1px solid}", "<div id=d><i></i></div>"), [60; 3]);
    assert_eq!(heights("i{line-height:60px;padding-top:1px;margin-left:3px}", "<div id=d>a<i></i></div>"), [20, 20, 60]);
    assert_eq!(heights("i{line-height:60px;margin-left:3px}", "<div id=d><i></i></div>"), [0, 0, 60]);
}

#[test]
fn text_and_forced_ends_have_their_line_in_old_pages() {
    for (style, body, height) in [("", "<div id=d>a</div>", 20), ("", "<div id=d><br></div>", 20), ("", "<div id=d>a<br><br>b</div>", 60), ("#d{line-height:33px}", "<div id=d><br></div>", 33),
        ("#d{white-space:pre}", "<div id=d>\n\na</div>", 60), ("#d{white-space:pre}", "<div id=d>\t</div>", 20), ("#d{white-space:pre}", "<div id=d> </div>", 20), ("", "<div id=d> </div>", 0),
        ("", "<div id=d><i><br></i></div>", 20), ("", "<ul><li id=d>a</li></ul>", 20)] {
        assert_eq!(heights(style, body), [height; 3], "{body:?}");
    }
}

#[test]
fn letters_of_another_font_count_when_the_height_is_normal() {
    use std::sync::Arc;
    let font = |more: &[(u32, u32)]| crate::font::Font::parse(&crate::font::tests::fixture_font_with(more, Vec::new())).unwrap();
    // The second font reaches 32 pixels up and 16 down. Only it has an f.
    let tall = Arc::new(font(&[(0x66, 2)])).measured(1.0, [Some(2.0), Some(1.0), Some(0.0)]);
    let mut fonts = Book::empty();
    fonts.add("First".into(), 400, false, Arc::new(font(&[]))).unwrap();
    fonts.add("Tall".into(), 400, false, tall).unwrap();
    let height = |kind: &str, style: &str, body: &str| {
        let doc = crate::html::parse(&format!("{kind}<style>*{{margin:0;padding:0}}body{{font:16px First,Tall}}{style}</style><body><div id=d>{body}</div></body>"));
        let page = build_viewport_with_fonts(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new(), None, &fonts);
        rect(&(doc, page), "d")[3]
    };
    for kind in ["<!doctype html>", ""] {
        let plain = height(kind, "", "A");
        assert!(plain < 48);
        assert_eq!(height(kind, "", "Af"), 48);
        assert_eq!(height(kind, "", "A<i>f</i>"), 48);
        assert_eq!(height(kind, "", "A<i style='vertical-align:5px'>f</i>"), 48);
        // Any other height belongs to the first font alone.
        assert_eq!(height(kind, "#d{line-height:20px}", "Af"), 20);
        assert_eq!(height(kind, "#d{line-height:1.5}", "A<i>f</i>"), 24);
    }
}

#[test]
fn many_elements_at_the_sides_are_quick() {
    let body = "<b style='vertical-align:top'>a<i style='vertical-align:bottom'>b</i></b>".repeat(4_900);
    let started = std::time::Instant::now();
    let page = page("", &format!("<div style='white-space:nowrap'>{body}</div>"));
    assert_eq!(page.1.runs.len(), 9_800);
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}
