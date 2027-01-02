use super::*;

fn place(sheet: &str, body: &str, width: i32, pictures: &[(&str, (usize, usize))]) -> (Document, Layout) {
    let doc = crate::html::parse(&format!("<!doctype html><html><style>*{{margin:0;padding:0}}ol,ul{{padding-left:100px}}ol ol,ol ul,ul ol,ul ul{{padding-left:60px}}{sheet}</style><body>{body}"));
    let styles = css::compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    let sizes = styles.computed_properties.generated().iter().flat_map(|made| made.pictures())
        .filter_map(|(number, image)| Some((number, pictures.iter().find(|picture| picture.0 == image.url)?.1))).collect();
    let page = build_viewport(&doc, width, 400, 1.0, &HashMap::new(), &sizes);
    (doc, page)
}

fn pictures_of(page: &Layout) -> Vec<(i32, i32)> {
    page.items.iter().filter_map(|item| match item { PaintItem::Image { x, y, .. } => Some((*x, *y)), _ => None }).collect()
}

/// The texts of a page with their corners, from the top and then the left.
fn texts(page: &Layout) -> Vec<(String, i32, i32)> {
    let mut runs: Vec<_> = page.runs.iter().filter(|run| !run.text.trim().is_empty()).map(|run| (run.text.trim_end().to_string(), run.x, run.y)).collect();
    runs.sort_by_key(|run| (run.2, run.1));
    runs
}

fn shown(sheet: &str, body: &str) -> String {
    texts(&place(sheet, body, 600, &[]).1).iter().map(|(text, x, y)| format!("{text}@{x},{y}")).collect::<Vec<_>>().join(" ")
}

/// A rule for markers gives them a box, and that stands where the text of
/// those without one does.
#[test]
fn a_marker_with_a_box_stands_where_one_without_does() {
    let bodies = ["<ol><li>ab<li>cd</ol>", "<ul><li>ab<ul><li>c</ul></ul>", "<ol dir=rtl><li class=p>ab</ol>", "<ol><li><p>ab</p>c</ol>", "<ol><li><big>ab</big> c</ol>", "<ol><li></li><li>a</ol>", "<ol><li><br>a</ol>",
        "<ol><li><table><tr><td>a<td>b</table></ol>", "<ol><li><div class=f>a</div>b</ol>", "<ol><li><div class=i>a<br>b</div>c</ol>", "<ol><li><div class=x>a</div></ol>", "<ol><li class=e>a</ol>", "<ol><li class=p>a<li class=q>b</ol>"];
    let sheet = "big{font-size:32px}.f{float:left;font-size:32px}.i{display:inline-block}.x{display:flex}.e{border:3px solid;padding:5px 7px}.p{list-style-type:'a'}.q{list-style-type:upper-roman}li{margin-top:5px}";
    for body in bodies {
        let plain = shown(sheet, body);
        for rule in ["li::marker{color:red}", "::marker{color:red}", "*::MARKER{--a:b}", "ol::marker,li::marker{width:50px;margin:9px;padding:8px;border:3px solid;position:absolute;display:none;float:right;background:red;opacity:0;text-decoration:underline;text-indent:50px;vertical-align:top}"] {
            assert_eq!(shown(&format!("{sheet}{rule}"), body), plain, "{body} {rule}");
        }
    }
}

#[test]
fn rules_style_the_marker_and_not_the_item() {
    let (_, page) = place("li{color:#010101;text-transform:uppercase}li::marker{color:#020202;content:'<' counter(list-item) '>x '}li+li::marker{text-transform:uppercase;font-size:32px}", "<ol><li>a<li>b</ol>", 600, &[]);
    let run = |text: &str| page.runs.iter().find(|run| run.text.trim_end() == text).unwrap_or_else(|| panic!("{text} {:?}", texts(&page)));
    assert_eq!((run("<1>x").color, run("a").color), (0x020202, 0x010101));
    let big = run("<2>x");
    assert_eq!(big.width(), 5 * 24);
    // A large marker stands on the same baseline.
    assert_eq!(big.y + big.ascent(), run("b").y + run("b").ascent());
    assert_eq!(shown("li::marker{content:none}", "<ol><li>a</ol>"), "a@100,1");
    assert_eq!(shown("li{list-style:none}li::marker{content:'x'}", "<ol><li>a</ol>"), "x@88,1 a@100,1");
    assert_eq!(shown("li{list-style:none}li::marker{color:red}", "<ol><li>a</ol>"), "a@100,1");
    assert_eq!(shown("p::marker{content:'x'}", "<p>a"), "a@0,1", "only items have a marker");
    assert_eq!(shown("p{display:list-item;margin-left:50px;list-style-type:'x'}", "<p>a"), "x@38,1 a@50,1");
}

/// The baseline of the first line counts, and where it is.
#[test]
fn a_marker_stands_on_the_baseline_of_the_first_line() {
    let check = |sheet: &str, body: &str, text: &str| for rule in ["", "li::marker{color:red}"] {
        let (_, page) = place(&format!("big{{font-size:32px}}li{{list-style-type:'*'}}{sheet}{rule}"), body, 600, &[]);
        let run = |text: &str| page.runs.iter().find(|run| run.text.trim_end() == text).unwrap_or_else(|| panic!("{text} {:?}", texts(&page)));
        assert_eq!(run("*").y + run("*").ascent(), run(text).y + run(text).ascent(), "{body} {rule}");
    };
    check("", "<ul><li>a<big>b</big></ul>", "a");
    check("", "<ul><li><big>b</big></ul>", "b");
    check("p{margin:20px 0}", "<ul><li><p>a</p>b</ul>", "a");
    check("li{line-height:50px}", "<ul><li>a</ul>", "a");
    check("div{float:left;font-size:32px}", "<ul><li><div>a</div>b</ul>", "b");
    check("div{display:inline-block;padding-top:30px}", "<ul><li><div>a<br>x</div>b</ul>", "b");
    check("div{display:flex;padding-top:30px}", "<ul><li><div>a</div>b</ul>", "a");
    check("td{padding-top:30px}", "<ul><li><table><tr><td>a</table>b</ul>", "a");
    check("div{position:absolute;top:90px}", "<ul><li><div>a</div>b</ul>", "b");
    check("li::first-letter{font-size:48px}", "<ul><li>ab</ul>", "b");
}

/// A marker outside takes no room, whatever its size. Without a line in the
/// item it stands where the first one would be.
#[test]
fn a_marker_outside_changes_no_height() {
    for (sheet, heights) in [("", [0, 20]), ("li::marker{color:red;font-size:99px}", [0, 20]), ("li{list-style:none}", [0, 20]), ("li::marker{content:'a\\a b\\a c'}", [0, 20]), ("li{list-style-position:inside}", [20, 20]),
        ("li{padding:3px}", [6, 26]), ("li{height:7px}", [7, 7]), ("li::before{content:'';display:block;height:30px}", [30, 50])] {
        let (doc, page) = place(sheet, "<ol><li id=a></li><li id=b>x</ol>", 600, &[]);
        let height = |id: &str| page.border_rects[(0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap()].unwrap().height;
        assert_eq!([height("a"), height("b")], heights, "{sheet}");
    }
}

#[test]
fn an_item_without_lines_has_its_marker_at_the_first_place() {
    for rule in ["", "li::marker{color:red}"] {
        let shown = |sheet: &str, body: &str| shown(&format!("li{{list-style-type:'m'}}{sheet}{rule}"), body);
        assert_eq!(shown("", "<ul><li></ul>"), "m@88,1", "{rule}");
        assert_eq!(shown("li{padding-top:9px;line-height:40px}", "<ul><li></ul>"), "m@88,20", "{rule}");
        assert_eq!(shown("div{height:30px}", "<ul><li><div></div></ul>"), "m@88,1", "{rule}");
        // The margins of an empty item meet, and it moves with them.
        assert_eq!(shown("p,li{margin:10px 0}b{display:block;margin-top:30px}", "<p>a</p><ul><li></ul><b>c</b>"), "a@0,11 m@88,41 c@0,61", "{rule}");
        let (doc, page) = place(&format!("p,li{{margin:10px 0}}#b{{margin-top:30px}}{rule}"), "<p>a</p><ul><li id=a></li><li id=b>c</ul>", 600, &[]);
        let item = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
        assert_eq!(texts(&page)[1].2, page.border_rects[item].unwrap().y + 1, "{rule}");
    }
}

/// A marker inside is the first text of its item. It takes part in the lines
/// and in the widths that follow from the content.
#[test]
fn a_marker_inside_is_a_part_of_the_first_line() {
    assert_eq!(shown("li{list-style:decimal inside}", "<ol><li>ab<li>cd</ol>"), "1.@100,1 ab@136,1 2.@100,21 cd@136,21");
    assert_eq!(shown("li{list-style:decimal inside;text-align:right}", "<ol><li>ab</ol>"), "1.@540,1 ab@576,1");
    assert_eq!(shown("li{list-style:inside;list-style-type:'x'}li::before{content:'<'}", "<ol><li>ab</ol>"), "x@100,1 <@112,1 ab@124,1");
    assert_eq!(shown("li{list-style:decimal inside}", "<ol style='width:60px'><li>ab cd</ol>"), "1.@100,1 ab@136,1 cd@100,21");
    // Before a block the marker has a line of its own.
    assert_eq!(shown("li{list-style:decimal inside}", "<ol><li><p>ab</p></ol>"), "1.@100,1 ab@100,21");
    for (place, wide) in [("inside", 60), ("outside", 24)] {
        let (doc, page) = place_of(place);
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
        assert_eq!(page.border_rects[node].unwrap().width, wide, "{place}");
    }
    fn place_of(at: &str) -> (Document, Layout) { place(&format!("ol{{float:left;padding:0}}li{{list-style:decimal {at}}}li::marker{{color:red}}"), "<ol id=a><li>ab</ol>", 600, &[]) }
}

#[test]
fn items_in_a_line_have_their_marker_there() {
    assert_eq!(shown("i{display:inline list-item;list-style:'x'}", "a<i>b</i>c"), "a@0,1 x@12,1 b@24,1 c@36,1");
    assert_eq!(shown("i{display:inline flow-root list-item;list-style:'x';margin-left:30px}", "a<i>b</i>c"), "a@0,1 x@30,1 b@42,1 c@54,1");
    assert_eq!(shown("i{display:inline flow-root list-item;list-style:'x' inside}", "a<i>b</i>c"), "a@0,1 x@12,1 b@24,1 c@36,1");
    assert_eq!(shown("i{display:inline list-item;list-style:'x';float:left;margin-left:30px}", "<i>b</i>c"), "x@18,1 b@30,1 c@42,1");
}

/// Boxes before and behind the content can be items too.
#[test]
fn generated_boxes_have_markers() {
    let base = "p::before{content:'a';display:list-item;list-style:'x';margin-left:50px}";
    assert_eq!(shown(base, "<p>b"), "x@38,1 a@50,1 b@0,21");
    assert_eq!(shown(&format!("{base}p::before::marker{{content:'yz'}}"), "<p>b"), "yz@26,1 a@50,1 b@0,21");
    assert_eq!(shown(&format!("{base}p::marker{{content:'yz'}}::marker{{content:'yz'}}"), "<p>b"), "x@38,1 a@50,1 b@0,21");
    assert_eq!(shown(&format!("{base}p::before{{list-style-position:inside}}"), "<p>b"), "x@50,1 a@62,1 b@0,21");
    assert_eq!(shown("p::after{content:'a';display:list-item;list-style:'x' inside}p:after::marker{content:'<' counter(list-item) '>'}", "<p>b"), "b@0,1 <1>@0,21 a@36,21");
    assert_eq!(shown("::marker::before{content:'a'}::marker::marker{content:'b'}", "<ul><li>x</ul>"), shown("", "<ul><li>x</ul>"));
}

/// The marker stands on the side where the lines of its item or of its list
/// begin.
#[test]
fn marker_side_names_who_gives_the_direction() {
    let body = "<ul style='padding:0 100px'><li>ab<li dir=rtl>cd</ul>";
    for rule in ["", "li::marker{color:red}"] {
        assert_eq!(shown(&format!("li{{list-style-type:'x '}}{rule}"), body), "x@76,1 ab@100,1 cd@476,21 x@512,21");
        assert_eq!(shown(&format!("ul{{marker-side:match-parent}}li{{list-style-type:'x '}}{rule}"), body), "x@76,1 ab@100,1 x@88,21 cd@476,21");
        assert_eq!(shown(&format!("ul{{marker-side:match-parent;direction:rtl}}li{{list-style-type:'x '}}{rule}"), &body.replace("<li>", "<li dir=ltr>")), "ab@100,1 x@500,1 cd@476,21 x@512,21");
    }
}

/// The place comes from the list. The order of the text in the marker is that
/// of the item, or what a rule for the marker says.
#[test]
fn the_side_of_a_marker_does_not_turn_its_text() {
    let marks = |sheet: &str| {
        let (_, page) = place(&format!("ul{{marker-side:match-parent}}li{{list-style-type:decimal}}{sheet}"), "<ul><li dir=rtl>ab</ul>", 600, &[]);
        let mut runs: Vec<_> = page.runs.iter().filter(|run| run.x < 100).map(|run| (run.x, run.text.trim().to_string())).collect();
        runs.sort();
        runs.into_iter().map(|run| run.1).collect::<String>()
    };
    assert_eq!([marks(""), marks("li::marker{color:red}"), marks("li::marker{direction:ltr}")], [".1", ".1", "1."]);
}

/// The lines of the list run across those of its item. The marker stands where
/// a line of the list begins, and its edge or its middle is on the baseline.
#[test]
fn a_marker_can_stand_across_the_lines_of_its_item() {
    let found = |sheet: &str| {
        let mut all = ["", "li::marker{color:red}"].map(|rule| {
            let (doc, page) = place(&format!("ul{{marker-side:match-parent;padding:60px;width:200px;height:200px}}li{{list-style-type:'m';width:50px;height:50px}}{sheet}{rule}"), "<ul><li id=a>b</ul>", 600, &[]);
            let item = page.border_rects[(0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap()].unwrap();
            let run = page.runs.iter().find(|run| run.text == "m").unwrap();
            [run.x - item.x, run.y - item.y, run.width(), run.height()]
        });
        assert_eq!(all[0], all[1], "{sheet}");
        std::mem::take(&mut all[0])
    };
    // A list across the page: the lower edge of the turned marker is on the
    // baseline, 15 below the top of the item.
    assert_eq!(found("li{writing-mode:vertical-rl}"), [-19, 3, 18, 12]);
    assert_eq!(found("li{writing-mode:vertical-rl}ul{direction:rtl}li{direction:ltr}"), [51, 3, 18, 12]);
    assert_eq!(found("li{writing-mode:sideways-lr}"), [-19, 3, 18, 12]);
    assert_eq!(found("li{writing-mode:vertical-rl;dominant-baseline:central}")[1], 4);
    // A list down the page: the middle of the marker is on the middle of the
    // first line, 10 away from the side where the lines begin.
    assert_eq!(found("ul{writing-mode:vertical-rl}li{writing-mode:horizontal-tb}"), [34, -19, 12, 18]);
    assert_eq!(found("ul{writing-mode:vertical-lr}li{writing-mode:horizontal-tb}"), [4, -19, 12, 18]);
    assert_eq!(found("ul{writing-mode:vertical-rl;direction:rtl}li{writing-mode:horizontal-tb;direction:ltr}"), [34, 51, 12, 18]);
    // Lines that lie have the baseline of their letters.
    assert_eq!(found("ul{writing-mode:sideways-rl}li{writing-mode:horizontal-tb}"), [35, -19, 12, 18]);
    assert_eq!(found("ul{writing-mode:sideways-lr}li{writing-mode:horizontal-tb}"), [3, 51, 12, 18]);
    // Without match-parent the item alone counts.
    assert_eq!(found("ul{marker-side:match-self}li{writing-mode:vertical-rl}"), [31, -12, 18, 12]);
}

/// Lines that run down have their markers above or below.
#[test]
fn markers_follow_the_writing_mode() {
    for rule in ["", "li::marker{color:red}"] {
        for (mode, rtl) in [("vertical-rl", false), ("vertical-lr", false), ("sideways-rl", false), ("sideways-lr", false), ("vertical-rl", true), ("vertical-lr", true)] {
            let sheet = format!("ul{{writing-mode:{mode};padding:0;height:300px;padding-block:0;padding-inline:100px;direction:{}}}li{{list-style-type:'xx '}}big{{font-size:32px}}{rule}", if rtl { "rtl" } else { "ltr" });
            let (_, page) = place(&sheet, "<ul><li>ab<big>c</big><li>d</ul>", 600, &[]);
            let of = |text: &str| page.runs.iter().filter(|run| run.text.trim_end() == text).map(|run| (run.x, run.y, run.width(), run.height())).collect::<Vec<_>>();
            let (marks, text, last) = (of("xx"), of("ab")[0], of("d")[0]);
            // The large letter is on the side of the marker then.
            let marks_first = text;
            let up = rtl != (mode == "sideways-lr");
            for (mark, text) in marks.iter().zip([text, last]) {
                // The space at its end is a part of the text in a box.
                let mark = if up && mark.3 == 36 { (mark.0, mark.1 + 12, mark.2, 24) } else { *mark };
                assert_eq!((mark.0, mark.2), (text.0, text.2), "{mode} {rtl} {rule}");
                let gap = if up { mark.1 - (text.1 + text.3) } else { text.1 - (mark.1 + 24) };
                assert_eq!(gap, if rtl && text == marks_first { 36 } else { 12 }, "{mode} {rtl} {rule} {marks:?} {text:?}");
            }
        }
    }
    // An arrow shows where the lines and the blocks go on.
    let arrows = |mode: &str, direction: &str| ["disclosure-closed", "disclosure-open"].map(|kind| {
        let (_, page) = place(&format!("ul{{writing-mode:{mode};direction:{direction}}}li{{list-style-type:{kind}}}"), "<ul><li>a</ul>", 600, &[]);
        page.runs.iter().find(|run| run.text != "a").unwrap().text.clone()
    }).concat();
    for (mode, direction, signs) in [("horizontal-tb", "ltr", "▸▾"), ("horizontal-tb", "rtl", "◂▾"), ("vertical-rl", "ltr", "▾◂"), ("vertical-lr", "ltr", "▾▸"), ("vertical-rl", "rtl", "▴◂"), ("sideways-rl", "ltr", "▸▾")] {
        assert_eq!(arrows(mode, direction), signs, "{mode} {direction}");
    }
}

/// A picture is the marker when it is there. Until then, and without it, the
/// kind of marker counts.
#[test]
fn a_picture_can_be_the_marker() {
    let there = [("a.png", (30, 10))];
    for (style, pictures, expected, text) in [
        ("url(a.png)", &there[..], Some((58, 5)), ""), ("url(a.png)", &[], None, "\u{2022}"), ("url(b.png) square", &there, None, "\u{25aa}"), ("none url(b.png)", &there, None, ""),
        ("inside url(a.png)", &there, Some((100, 5)), ""), ("none", &there, None, ""),
    ] {
        let (_, page) = place(&format!("li{{list-style:{style}}}"), "<ul><li>ab</ul>", 600, pictures);
        assert_eq!(pictures_of(&page).first().copied(), expected, "{style}");
        let others: String = page.runs.iter().filter(|run| run.text != "ab").map(|run| run.text.trim().to_string()).collect();
        assert_eq!(others, text, "{style}");
    }
    // A tall picture stands on the baseline too, and a rule can replace it.
    let (_, page) = place("li{list-style-image:url(a.png)}", "<ul><li>ab</ul>", 600, &[("a.png", (30, 60))]);
    assert_eq!((pictures_of(&page)[0].0, pictures_of(&page)[0].1 + 60), (58, 15));
    assert_eq!(shown("li{list-style-image:url(a.png)}li::marker{content:'x'}", "<ul><li>ab</ul>"), "x@88,1 ab@100,1");
}

/// The item scrolls its content and not its marker. Its own edges do not cut
/// the marker, and those around it do.
#[test]
fn a_marker_stays_when_its_item_scrolls() {
    for rule in ["", "li::marker{color:red}", "li::first-line{color:blue}li::marker{color:red}"] {
        for overflow in ["auto", "hidden", "scroll"] {
            let (doc, mut page) = place(&format!("div{{height:90px;overflow:hidden;width:300px}}li{{list-style-type:'m';height:40px;overflow:{overflow}}}{rule}"), "<div><ul><li id=a>b<br>c<br>d<br>e</ul></div>", 600, &[]);
            let item = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
            let place = |page: &Layout, text: &str| { let at = page.runs.iter().position(|run| run.text == text).unwrap(); (page.runs[at].x, page.runs[at].y, page.run_clip(at)) };
            let around = Some(ClipRect::new(0, 0, 300, 90));
            assert_eq!((place(&page, "m"), place(&page, "b").1), ((88, 1, around), 1), "{overflow} {rule}");
            assert_ne!(place(&page, "b").2, around);
            assert_eq!(page.scroll_widths[item], Some(200));
            assert!(page.set_nested_scroll(&doc, item, 20).unwrap());
            assert_eq!((place(&page, "m"), place(&page, "b").1), ((88, 1, around), -19), "{overflow} {rule}");
        }
    }
}

/// Floats push lines aside, and not the marker.
#[test]
fn a_marker_does_not_go_around_floats() {
    for rule in ["", "li::marker{color:red}"] {
        for (float, x) in [("", 100), ("b{float:left;width:150px;height:30px}", 150), ("b{float:left;width:220px;height:30px}", 220)] {
            assert_eq!(shown(&format!("li{{list-style-type:'m'}}{float}{rule}"), "<b></b><ul><li>a</ul>"), format!("m@88,1 a@{x},1"), "{float} {rule}");
        }
        // It is painted with the lines, above the background of a float.
        let (_, page) = place(&format!("li{{list-style-type:'m'}}b{{float:left;width:150px;height:30px;background:lime}}{rule}"), "<b></b><ul><li>a</ul>", 600, &[]);
        let order: Vec<_> = page.items.iter().filter_map(|item| match item { PaintItem::Text(run) => Some(page.runs[*run].text.as_str()), PaintItem::Rect { color: 0x00ff00, .. } => Some("float"), _ => None }).collect();
        assert_eq!(order, ["float", "m", "a"], "{rule}");
    }
}

/// The space at the end of a marker follows `white-space`, which is `pre`
/// unless a rule says something else.
#[test]
fn spaces_in_a_marker_follow_its_white_space() {
    assert_eq!(shown("li{list-style-type:'a  b  '}li::marker{color:red}", "<ul><li>c</ul>"), "a  b@28,1 c@100,1");
    assert_eq!(shown("li{list-style-type:'a  b  '}", "<ul><li>c</ul>"), "a  b@28,1 c@100,1");
    assert_eq!(shown("li{list-style-type:'a  b  '}li::marker{white-space:normal}", "<ul><li>c</ul>").split(' ').next_back(), Some("c@100,1"));
    assert!(shown("li{list-style-type:'a  b  '}li::marker{white-space:normal}", "<ul><li>c</ul>").starts_with("a@64,1 b@88,1"));
}

/// A marker moves with what is around its item.
#[test]
fn markers_move_with_their_item() {
    let plain = shown("li{list-style-type:'x'}", "<ul><li>ab</ul>");
    assert_eq!(plain, "x@88,1 ab@100,1");
    for rule in ["", "li::marker{color:red}"] {
        assert_eq!(shown(&format!("li{{list-style-type:'x';position:relative;left:10px;top:5px}}{rule}"), "<ul><li>ab</ul>"), "x@98,6 ab@110,6");
        assert_eq!(shown(&format!("ul{{position:absolute;left:20px;top:30px}}li{{list-style-type:'x'}}{rule}"), "<ul><li>ab</ul>"), "x@108,31 ab@120,31");
        assert_eq!(shown(&format!("ul{{display:flex;flex-direction:column;height:100px;justify-content:flex-end}}li{{list-style-type:'x'}}{rule}"), "<ul><li>ab</ul>"), "x@88,81 ab@100,81");
        assert_eq!(shown(&format!("td{{height:60px;vertical-align:middle}}li{{list-style-type:'x'}}{rule}"), "<table><tr><td><ul><li>ab</ul></table>"), "x@90,23 ab@102,23");
        assert_eq!(shown(&format!("b{{float:left;height:50px;width:30px}}li{{list-style-type:'x';overflow:hidden}}{rule}"), "<b></b><ul><li>ab</ul>"), "x@88,1 ab@100,1");
    }
}

#[test]
fn the_first_letter_and_the_first_line_are_not_those_of_the_marker() {
    let (_, page) = place("li{list-style:'xy' inside;color:#010101}li::first-letter{color:#020202}", "<ul><li>ab</ul>", 600, &[]);
    let color = |text: &str| page.runs.iter().find(|run| run.text == text).unwrap_or_else(|| panic!("{text} {:?}", texts(&page))).color;
    assert_eq!((color("xy"), color("a"), color("b")), (0x010101, 0x020202, 0x010101));
    let (_, page) = place("li{list-style:'xy' inside;color:#010101}li::before{content:'q'}li::first-line{color:#020202}", "<ul><li>ab<br>cd</ul>", 600, &[]);
    assert_eq!(page.runs.iter().map(|run| (run.text.as_str(), run.color)).collect::<Vec<_>>(), [("xy", 0x020202), ("q", 0x020202), ("ab", 0x020202), ("cd", 0x010101)]);
    let (_, page) = place("li{list-style:'xy' inside;color:#010101}li::first-line{color:#020202}", "<ul><li>ab<br>cd</ul>", 600, &[]);
    let color = |text: &str| page.runs.iter().find(|run| run.text == text).unwrap().color;
    assert_eq!((color("xy"), color("ab"), color("cd")), (0x020202, 0x020202, 0x010101));
    let (_, page) = place("li{list-style:'xy';color:#010101}li::first-line{color:#020202}li::marker{font-weight:bold}", "<ul><li>ab</ul>", 600, &[]);
    let color = |text: &str| page.runs.iter().find(|run| run.text == text).unwrap().color;
    assert_eq!((color("xy"), color("ab"), page.runs.len()), (0x010101, 0x020202, 2));
}

/// Lists in lists, items without a list in quirks mode, and `summary`.
#[test]
fn the_browser_has_rules_for_markers_too() {
    let marks = |text: &str| {
        let doc = crate::html::parse(text);
        let page = build_viewport(&doc, 600, 400, 1.0, &HashMap::new(), &HashMap::new());
        let mut runs: Vec<_> = page.runs.iter().collect();
        runs.sort_by_key(|run| (run.y, run.x));
        runs.iter().map(|run| run.text.trim()).collect::<Vec<_>>().join(" ")
    };
    let list = |outer: &str| format!("<!doctype html><{outer}><li>a<ul><li>b<ul><li>c<ul><li>d</ul></ul></ul></{outer}>");
    assert_eq!(marks(&list("ul")), "• a ◦ b ▪ c ▪ d");
    assert_eq!(marks(&list("ol")), "1. a ◦ b ▪ c ▪ d");
    assert_eq!(marks(&list("div")), "• a • b ◦ c ▪ d");
    assert_eq!(marks("<!doctype html><menu><li>a<menu><li>b</menu><ol><li>c</ol></menu>"), "• a ◦ b 1. c");
    assert_eq!(marks("<!doctype html><style>ul{list-style:square}</style><ul><li>a<ul><li>b</ul></ul>"), "▪ a ▪ b");
    assert_eq!(marks("<!doctype html><details><summary>a</summary>b</details><details open><summary>c</summary>d</details>"), "▸ a ▾ c d");
    assert_eq!(marks("<!doctype html><details open><summary>a</summary><summary>b</summary></details><summary>c</summary>"), "▾ a b c");
    assert_eq!(marks("<!doctype html><style>summary{list-style:none}</style><details><summary>a</summary></details>"), "a");
    assert_eq!(marks("<!doctype html><style>summary{display:block}</style><details><summary>a</summary></details>"), "a");
    assert_eq!(marks("<!doctype html><details><summary dir=rtl>a</summary></details>"), "a ◂");
    assert_eq!(marks("<!doctype html><ol><li>a</li><details><summary>b</summary></details><li>c</ol>"), "1. a ▸ b 2. c");
    for (doctype, inside) in [("<!doctype html>", [false, false, false]), ("", [true, false, false])] {
        let doc = crate::html::parse(&format!("{doctype}<li id=a>a<ul><li id=b>b</ul></li><ul><li id=c>c</ul>"));
        let styles = css::compute(&doc, &HashMap::new());
        let found = ["a", "b", "c"].map(|id| styles[(0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap()].list_inside);
        assert_eq!(found, inside, "{doctype}");
    }
}
