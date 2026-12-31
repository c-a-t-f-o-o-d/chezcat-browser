use super::*;

const MODES: [(&str, WritingMode); 4] = [("vertical-rl", WritingMode::VerticalRl), ("vertical-lr", WritingMode::VerticalLr),
    ("sideways-rl", WritingMode::SidewaysRl), ("sideways-lr", WritingMode::SidewaysLr)];

fn page(body: &str) -> (Document, Layout) { page_at(body, 1.0) }

fn page_at(body: &str, zoom: f32) -> (Document, Layout) {
    let mut doc = crate::html::parse(&format!("<!doctype html><html><head><style>body{{margin:0}}</style></head><body>{body}</body></html>"));
    doc.scripting_enabled = true;
    let layout = build_viewport(&doc, 600, 500, zoom, &HashMap::new(), &HashMap::new());
    (doc, layout)
}

fn node(doc: &Document, id: &str) -> usize { (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap() }

fn rect(doc: &Document, layout: &Layout, id: &str) -> [i32; 4] {
    let rect = layout.border_rects[node(doc, id)].unwrap_or_else(|| panic!("{id} has no box"));
    [rect.x, rect.y, rect.width, rect.height]
}

/// The boxes with a name and the texts, from the corner of `r`.
fn places(body: &str, zoom: f32) -> ([i32; 2], Vec<(String, [i32; 4])>, Vec<(String, [i32; 4], u8)>) {
    let (doc, layout) = page_at(body, zoom);
    let [left, top, width, height] = rect(&doc, &layout, "r");
    let boxes = (0..doc.nodes.len()).filter_map(|node| {
        let (id, rect) = (doc.attr(node, "id")?, layout.border_rects[node]?);
        Some((id.to_owned(), [rect.x - left, rect.y - top, rect.width, rect.height]))
    }).collect();
    let texts = layout.runs.iter().map(|run| (run.text.clone(), [run.x - left, run.y - top, run.width(), run.height()], run.quarters)).collect();
    ([width, height], boxes, texts)
}

/// Every box in lines that run down lies where its twin in ordinary lines
/// lies, turned. In lines with their upper side at the end of the line box
/// only the place along the line is compared for what stands in the line.
fn twins(style: &str, inside: &str, lines: &[&str]) {
    for zoom in [1.0, 0.75, 1.5, 2.0] { twins_at(zoom, style, inside, lines); }
}

fn twins_at(zoom: f32, style: &str, inside: &str, lines: &[&str]) {
    let of = |mode: &str| places(&format!("<div id=r style='writing-mode:{mode};inline-size:200px;display:flow-root;text-orientation:sideways;{style}'>{inside}</div>"), zoom);
    let (size, boxes, texts) = of("horizontal-tb");
    assert!(boxes.len() > 1 || !texts.is_empty());
    for (name, mode) in MODES {
        let turn = Turn::of(mode);
        let (own, turned, lying) = of(name);
        assert_eq!(own, turn.size(size), "{name} {inside}");
        assert_eq!(turned.len(), boxes.len(), "{name} {inside}");
        for ((id, place), (twin, level)) in turned.iter().zip(&boxes) {
            assert_eq!(id, twin);
            let expected = turn.place(*level, size);
            if mode == WritingMode::VerticalLr && lines.contains(&id.as_str()) { assert_eq!((place[1], place[3]), (expected[1], expected[3]), "{name} #{id} {inside}"); }
            else { assert_eq!(*place, expected, "{name} #{id} {inside}"); }
        }
        assert_eq!(lying.len(), texts.len(), "{name} {inside}");
        for ((text, place, quarter), (twin, level, _)) in lying.iter().zip(&texts) {
            assert_eq!((text, *quarter), (twin, quarters(mode)), "{name}");
            let expected = turn.place(*level, size);
            if mode == WritingMode::VerticalLr { assert_eq!((place[1], place[3]), (expected[1], expected[3]), "{name} {text} {inside}"); }
            else { assert_eq!(*place, expected, "{name} {text} {inside}"); }
        }
    }
}

#[test]
fn turns_come_after_each_other_and_go_back() {
    let all = MODES.map(|(_, mode)| Turn::of(mode)).into_iter().chain([Turn::default(), Turn::MIRROR]).collect::<Vec<_>>();
    let (place, size) = ([3, 5, 20, 7], [100, 60]);
    for &one in &all {
        assert_eq!(one.then(one.inverse()), Turn::default());
        assert_eq!(one.inverse().place(one.place(place, size), one.size(size)), place);
        for &other in &all {
            assert_eq!(one.then(other).place(place, size), other.place(one.place(place, size), one.size(size)), "{one:?} {other:?}");
            assert_eq!(one.then(other).sides(&[1, 2, 3, 4]), other.sides(&one.sides(&[1, 2, 3, 4])));
            assert_eq!(one.then(other).ends([true, false]), other.ends(one.ends([true, false])));
        }
    }
    // The sides of a box say the same as the table of the properties.
    for (name, mode) in MODES {
        let mut sides = [0; 4];
        for (own, side) in mode.sides().into_iter().enumerate() { sides[side] = own; }
        assert_eq!(Turn::of(mode).sides(&[0, 1, 2, 3]), sides, "{name}");
        assert_eq!(Turn::of(mode).place([0, 0, 10, 4], [100, 60])[2..], [4, 10]);
    }
}

#[test]
fn blocks_in_vertical_lines_are_the_turned_blocks_of_ordinary_ones() {
    twins("", "<p id=a>one two three four five</p><p id=b>six</p>", &[]);
    twins("padding-block:3px 5px;padding-inline:7px 11px;border-block:2px solid red;border-inline:4px solid blue", "<div id=a style='margin-block:9px 1px;margin-inline:6px 2px;padding-inline-start:5px'>one two three four</div>", &[]);
    twins("block-size:300px", "<div id=a style='block-size:50%;inline-size:25%;margin-inline:auto'></div><div id=b style='block-size:20px'></div>", &[]);
    twins("text-align:center", "one<div id=a style='text-align:end'>two</div>", &[]);
    twins("text-indent:20px", "one two three four five six seven", &[]);
    // Margins meet along the blocks.
    twins("", "<div id=a style='margin-block:10px'><div id=b style='margin-block:30px;block-size:5px'></div></div><div id=c style='margin-block-start:20px;block-size:5px'></div>", &[]);
    twins("direction:rtl", "<div id=a style='inline-size:50px;block-size:10px'></div>one two three four five", &[]);
}

#[test]
fn floats_items_and_positioned_boxes_follow_the_lines() {
    twins("", "<div id=a style='float:left;inline-size:60px;block-size:30px'></div><div id=b style='float:right;inline-size:20px;block-size:50px'></div>one two three four five six<div id=c style='clear:both;block-size:9px'></div>", &[]);
    twins("", "<div id=a style='position:relative;inset-inline-start:7px;inset-block-start:4px;block-size:10px'></div><div id=b>one</div>", &[]);
    twins("position:relative;block-size:90px", "<div id=a style='position:absolute;inset-inline-end:7px;inset-block-end:4px;inline-size:20px;block-size:10px'></div>", &[]);
    twins("position:relative;block-size:90px", "one<div id=a style='position:absolute;inline-size:20px;block-size:10px'></div>", &[]);
    twins("", "<div id=f style='display:flex;gap:5px'><div id=a style='flex:1'>one</div><div id=b style='inline-size:30px;block-size:40px'></div></div>", &[]);
}

#[test]
fn inline_elements_and_boxes_lie_in_their_lines() {
    twins("", "one <span id=a style='padding-inline:3px 5px;border-inline-end:2px solid red'>two three four</span> five", &["a"]);
    twins("", "one <span id=a style='display:inline-block;inline-size:40px;block-size:30px;margin-inline:3px 5px'></span> five", &["a"]);
}

#[test]
fn letters_in_lines_from_the_left_have_their_upper_side_on_the_right() {
    let (doc, layout) = page("<div id=r style='writing-mode:vertical-lr;text-orientation:sideways;block-size:100px'>one<span id=b style='display:inline-block;inline-size:10px;block-size:50px;margin-block:1px 6px'></span></div>");
    let [x, _, width, _] = rect(&doc, &layout, "b");
    let run = &layout.runs[0];
    assert_eq!(width, 50);
    // The baseline is 4 from the left side of the letters, and 1 from the box,
    // whose margin on the left is that of the block start.
    assert_eq!(run.x + 4, x - 1);
    assert!(run.x >= 0 && run.x < 5);
}

#[test]
fn a_vertical_box_takes_the_width_of_its_lines() {
    let vertical = "writing-mode:vertical-rl";
    let (doc, layout) = page(&format!("<div id=a style='{vertical}'>one two</div><div id=b style='{vertical};height:50px'>one two</div><div id=c>three</div>"));
    // Seven letters of 12 and one line of 20.
    assert_eq!(rect(&doc, &layout, "a"), [0, 0, 20, 84]);
    assert_eq!(rect(&doc, &layout, "b"), [0, 84, 40, 50]);
    assert_eq!(rect(&doc, &layout, "c"), [0, 134, 600, 20]);
    // Lines end at the height of the window.
    let (doc, layout) = page(&format!("<div id=a style='{vertical}'>{}</div>", "word ".repeat(20)));
    assert_eq!(rect(&doc, &layout, "a"), [0, 0, 60, 500]);
    // Boxes in a line, floats, items and cells are as wide as that too.
    for style in ["display:inline-block", "float:left"] {
        let (doc, layout) = page(&format!("<div id=a style='{vertical};{style};padding:1px 2px 3px 4px'>one two</div>"));
        let place = rect(&doc, &layout, "a");
        assert_eq!((place[0], place[2], place[3]), (0, 26, 88), "{style}");
    }
    let (doc, layout) = page(&format!("<div style='display:flex'><div id=a style='{vertical}'>one two</div><div id=b>three</div></div>"));
    assert_eq!((rect(&doc, &layout, "a"), rect(&doc, &layout, "b")[0]), ([0, 0, 20, 84], 20));
    let (doc, layout) = page(&format!("<table cellspacing=0 cellpadding=0><tr><th id=a style='{vertical}'>one two</th><td id=b>three</td></tr></table>"));
    assert_eq!((rect(&doc, &layout, "a")[2], rect(&doc, &layout, "a")[3], rect(&doc, &layout, "b")[0]), (20, 84, 20));
}

#[test]
fn ordinary_boxes_in_vertical_lines_stay_level() {
    let (doc, layout) = page("<div id=r style='writing-mode:vertical-rl;height:200px;width:300px'><div id=a style='writing-mode:horizontal-tb;margin-right:5px'>one two</div><div id=b style='width:10px'></div></div>");
    assert_eq!(rect(&doc, &layout, "a"), [211, 0, 84, 20]);
    assert_eq!(rect(&doc, &layout, "b"), [201, 0, 10, 200]);
    assert!(layout.runs.iter().all(|run| run.quarters == 0 && run.width() == 36 && run.height() == 18));
    // Pictures never lie, and a control has the size that its style gives.
    let (doc, layout) = page("<div id=r style='writing-mode:vertical-rl;width:300px;height:200px'><canvas id=a width=50 height=30></canvas><br><input id=b style='width:80px;height:25px'></div>");
    assert_eq!(rect(&doc, &layout, "a")[1..], [0, 50, 30]);
    assert_eq!(rect(&doc, &layout, "b")[1..], [0, 80, 25]);
    assert!(rect(&doc, &layout, "a")[0] > rect(&doc, &layout, "b")[0]);
}

#[test]
fn the_body_turns_the_whole_page() {
    let (doc, layout) = page("<style>body{writing-mode:vertical-rl}</style><p id=a style='margin:0'>one</p><p id=b style='margin:0;width:700px'>two</p>");
    // The page starts at its right side and is as high as the window.
    assert_eq!(rect(&doc, &layout, "a"), [580, 0, 20, 500]);
    assert_eq!(rect(&doc, &layout, "b"), [-120, 0, 700, 500]);
    assert!(layout.viewport_from_right && layout.viewport_scroll_width == 720);
    let (doc, layout) = page("<style>html{writing-mode:vertical-lr}</style><p id=a style='margin:0'>one</p>");
    assert_eq!(rect(&doc, &layout, "a"), [0, 0, 20, 500]);
    assert!(!layout.viewport_from_right);
}

#[test]
fn colors_and_borders_keep_their_sides() {
    let (doc, layout) = page("<div id=r style='writing-mode:vertical-rl;height:100px'><div id=a style='width:40px;border-top:3px solid #010203;border-right:5px solid #040506;background:#070809'></div></div>");
    let node = node(&doc, "a");
    assert_eq!(rect(&doc, &layout, "a"), [0, 0, 45, 100]);
    let colored = |wanted: u32| layout.items.iter().find_map(|item| match *item {
        PaintItem::Rect { node: own, x, y, width, height, color, .. } if own == node && color == wanted => Some([x, y, width, height]), _ => None });
    assert_eq!(colored(0x070809), Some([0, 0, 45, 100]));
    assert_eq!(colored(0x010203), Some([0, 0, 45, 3]));
    assert_eq!(colored(0x040506), Some([40, 0, 5, 100]));
}

#[test]
fn a_part_of_a_text_and_its_ink_are_turned_with_it() {
    for (name, _) in MODES {
        let (_, layout) = page(&format!("<div style='writing-mode:{name};margin:50px'>one</div>"));
        let run = &layout.runs[0];
        let area = run.area(0, 1);
        let start = if name == "sideways-lr" { run.y + run.height() - 12 } else { run.y };
        assert_eq!((area.left, area.right, area.top, area.bottom), (run.x, run.x + run.width(), start, start + 12), "{name}");
        let ink = run.opacity_paint_bounds();
        assert!(ink.bottom - ink.top >= run.height() && ink.bottom - ink.top > ink.right - ink.left, "{name}");
    }
}

#[test]
fn boxes_and_letters_of_mixed_text_meet_in_their_middle() {
    // The line is 60 wide, and what is in it has its middle at 30.
    for mode in ["vertical-rl", "vertical-lr"] {
        let (doc, layout) = page(&format!("<div id=r style='writing-mode:{mode};block-size:100px'>one <span id=b style='display:inline-block;inline-size:10px;block-size:60px'></span><small>two</small></div>"));
        let [x, _, width, _] = rect(&doc, &layout, "b");
        assert_eq!((x, width), if mode == "vertical-rl" { (40, 60) } else { (0, 60) });
        for run in &layout.runs { assert!((run.x * 2 + run.width() - 2 * x - width).abs() <= 1, "{mode} {} {} {}", run.text, run.x, run.width()); }
        // Letters that all lie stand on their baseline, like the box.
        let (doc, layout) = page(&format!("<div id=r style='writing-mode:{mode};text-orientation:sideways;block-size:100px'>one <span id=b style='display:inline-block;inline-size:10px;block-size:60px'></span></div>"));
        assert_eq!(rect(&doc, &layout, "b")[0], layout.runs[0].x + 4, "{mode}");
    }
}

/// Left and right are the ends of the lines here, and top and bottom are the
/// sides of their letters.
/// https://www.w3.org/TR/css-writing-modes-4/#line-mappings
#[test]
fn names_of_sides_follow_the_lines() {
    for direction in ["ltr", "rtl"] {
        for align in ["left", "right", "center", "start", "end"] { twins(&format!("direction:{direction};text-align:{align}"), "<p id=a style='margin:0'>one two</p>", &[]); }
        for clear in ["left", "right", "both"] {
            twins(&format!("direction:{direction}"), &format!("<div id=a style='float:left;inline-size:60px;block-size:30px'></div><div id=b style='float:right;inline-size:20px;block-size:50px'></div><div id=c style='clear:{clear};block-size:9px'>one</div>"), &[]);
        }
    }
    for side in ["top", "bottom"] { twins("", &format!("<table id=t cellspacing=0 cellpadding=0 style='caption-side:{side}'><caption id=a style='text-align:left'>one</caption><tr><td id=b>two three</table>"), &[]); }
    for align in ["top", "bottom", "text-top", "text-bottom", "super", "sub", "6px", "-6px"] {
        for mode in ["vertical-rl", "sideways-rl", "sideways-lr"] {
            let turn = Turn::of(MODES.iter().find(|own| own.0 == mode).unwrap().1);
            let of = |mode: &str| places(&format!("<div id=r style='writing-mode:{mode};text-orientation:sideways;inline-size:200px;display:flow-root'>one <span id=a style='display:inline-block;inline-size:9px;block-size:50px'></span> <span style='vertical-align:{align}'>two</span></div>"), 1.0);
            let ((size, _, level), (_, _, own)) = (of("horizontal-tb"), of(mode));
            for (level, own) in level.iter().zip(&own) { assert_eq!((&own.0, own.1), (&level.0, turn.place(level.1, size)), "{mode} {align}"); }
        }
    }
}

/// Without a font, letters reach 14 above their baseline and 4 below it at 16
/// px, and their middle is 5 above it.
#[test]
fn parts_of_a_line_with_other_letters_meet_the_baseline_of_their_parent() {
    // How far the middle of the letters is from the left side of the page.
    let middle = |body: &str, wanted: &str| { let [x, _, width, _] = text(body, wanted); x * 2 + width };
    let level = |body: &str, wanted: &str| text(body, wanted)[0];
    for mode in ["vertical-rl", "vertical-lr"] { for (open, close) in [("", ""), ("<span>", "</span>"), ("<span style='display:contents'>", "</span>"), ("<bdo dir=ltr>", "</bdo>")] {
        // Letters of one size share both baselines, whichever counts.
        for (outer, inner) in [("mixed", "sideways"), ("upright", "sideways"), ("sideways", "mixed"), ("sideways", "upright")] {
            let body = format!("<div id=r style='writing-mode:{mode};text-orientation:{outer};block-size:100px'>one <i style='text-orientation:{inner}'>{open}two{close}</i> three</div>");
            assert_eq!(middle(&body, "two"), middle(&body, "one"), "{mode} {outer} {inner} {open}");
        }
    } }
    for mode in ["vertical-rl", "vertical-lr"] {
        // Small letters lie around the middle of large ones that stand, and on
        // the baseline of large ones that lie.
        let body = |outer: &str, inner: &str, more: &str| format!("<div id=r style='writing-mode:{mode};text-orientation:{outer};block-size:100px;font-size:32px'>one <span style='font-size:16px;text-orientation:{inner};{more}'>two</span></div>");
        assert!((middle(&body("mixed", "sideways", ""), "two") - middle(&body("mixed", "sideways", ""), "one")).abs() <= 2, "{mode}");
        let lying = body("sideways", "sideways", "");
        for inner in ["mixed", "upright"] { assert_eq!(middle(&body("sideways", inner, ""), "two") - middle(&body("sideways", inner, ""), "one"), middle(&lying, "two") - middle(&lying, "one"), "{mode} {inner}"); }
        // A shift counts from there. The upper side of the letters is right.
        for (inner, more) in [("sideways", "vertical-align:7px"), ("mixed", "vertical-align:7px")] { for outer in ["mixed", "sideways"] {
            let [with, without] = [more, ""].map(|more| { let body = body(outer, inner, more); level(&body, "two") - level(&body, "one") });
            assert_eq!(with - without, 7, "{mode} {outer} {inner}");
        } }
        // Two such edges cancel out.
        let twice = format!("<div id=r style='writing-mode:{mode};block-size:100px'>one <i style='text-orientation:sideways'><b style='font-weight:400;text-orientation:mixed'>two</b></i></div>");
        assert_eq!(middle(&twice, "two"), middle(&twice, "one"), "{mode}");
        // The lines of a box in a line do the same.
        for kind in ["inline-block", "inline-flex", "inline-grid"] { for (outer, inner) in [("mixed", "sideways"), ("sideways", "mixed")] {
            let boxed = format!("<div id=r style='writing-mode:{mode};text-orientation:{outer};block-size:100px'>one <span style='display:{kind};text-orientation:{inner}'><span>two</span></span></div>");
            assert_eq!(middle(&boxed, "two"), middle(&boxed, "one"), "{mode} {kind} {outer}");
        } }
    }
    // Lines of the other modes have one baseline.
    for mode in ["horizontal-tb", "sideways-rl", "sideways-lr"] {
        let of = |inner: &str| { let (_, layout) = page(&format!("<div style='writing-mode:{mode};block-size:100px'>one <i style='text-orientation:{inner}'>two</i></div>")); layout.runs.iter().map(|run| (run.x, run.y)).collect::<Vec<_>>() };
        assert_eq!(of("sideways"), of("mixed"), "{mode}");
    }
}

/// https://www.w3.org/TR/css-writing-modes-4/#dimension-mapping
/// https://www.w3.org/TR/css-writing-modes-4/#logical-direction-layout
#[test]
fn placed_boxes_take_margins_and_percentages_from_the_lines_of_their_container() {
    // A container that is 300 wide and 100 high.
    let of = |style: &str, own: &str| { let [r, a] = rects(&format!("<div id=r style='position:relative;width:300px;height:100px;{style}'><div id=a style='position:absolute;inset:0;width:40px;height:20px;margin:auto;{own}'></div></div>"), &["r", "a"])[..] else { panic!() }; [a[0] - r[0], a[1] - r[1], a[2], a[3]] };
    for mode in ["horizontal-tb", "vertical-rl", "vertical-lr", "sideways-rl", "sideways-lr"] {
        let across = mode != "horizontal-tb";
        for direction in ["ltr", "rtl"] {
            let style = format!("writing-mode:{mode};direction:{direction}");
            assert_eq!(of(&style, ""), [130, 40, 40, 20], "{style}");
            // Too large by 60 along the lines and by 40 along the blocks: only
            // the blocks keep it in the middle.
            let up = across && (mode == "sideways-lr") != (direction == "rtl");
            let (wide, high) = (of(&style, "width:360px"), of(&style, "height:160px"));
            assert_eq!(wide[0], if across { -30 } else if direction == "rtl" { -60 } else { 0 }, "{style}");
            assert_eq!(high[1], if !across { -30 } else if up { -60 } else { 0 }, "{style}");
            // Margins and paddings are parts of the length of the lines.
            let line = if across { 100 } else { 300 };
            assert_eq!(of(&style, "inset:auto auto auto 0;top:0;right:auto;margin:10%;padding:0 5%;width:0;height:0")[..2], [line / 10; 2], "{style}");
            assert_eq!(of(&style, "padding:10%")[2..], [40 + line / 5, 20 + line / 5], "{style}");
            assert_eq!(of(&style, "margin:calc(10% + 1px);right:auto;bottom:auto")[..2], [line / 10 + 1; 2], "{style}");
            // The mode of the box itself does not matter.
            assert_eq!(of(&style, "padding:10%;writing-mode:horizontal-tb")[2..], [40 + line / 5, 20 + line / 5], "{style}");
            assert_eq!(of(&style, "padding:10%;writing-mode:vertical-rl")[2..], [40 + line / 5, 20 + line / 5], "{style}");
        }
    }
    // The window has the lines of the body.
    for (mode, along) in [("horizontal-tb", 60), ("vertical-rl", 50)] {
        let mut doc = crate::html::parse(&format!("<!doctype html><html><body style='margin:0;writing-mode:{mode}'><div id=a style='position:fixed;top:0;left:0;margin:10%;width:5px;height:5px'></div></body></html>"));
        doc.scripting_enabled = true;
        let layout = build_viewport(&doc, 600, 500, 1.0, &HashMap::new(), &HashMap::new());
        assert_eq!(rect(&doc, &layout, "a")[..2], [along; 2], "{mode}");
    }
}

#[test]
fn upright_text_goes_down_in_every_script() {
    let (_, layout) = page("<div style='writing-mode:vertical-rl;text-orientation:upright'>one שלום two</div>");
    let texts: Vec<_> = layout.runs.iter().map(|run| (run.text.as_str(), run.y)).collect();
    assert!(texts.windows(2).all(|pair| pair[0].1 < pair[1].1), "{texts:?}");
    assert_eq!(texts.iter().map(|text| text.0).collect::<String>(), "oneשלוםtwo");
}

#[test]
fn table_plain_in_vertical_modes() { twins("", "<div id=t style='display:table'><div id=q style='display:table-row'><div id=a style='display:table-cell'>one</div><div id=b style='display:table-cell'>two three</div></div><div id=s style='display:table-row'><div id=c style='display:table-cell'>four</div><div id=d style='display:table-cell'>five</div></div></div>", &[]); }

#[test]
fn table_edges_in_vertical_modes() { twins("", "<table id=t cellspacing=3 cellpadding=0 style='border-block:2px solid red;border-inline:5px solid red'><tr id=q><td id=a style='padding-block:1px 9px;background:#123456'>one<td id=b>two<tr style='background:#654321' id=s><td id=c>three<td id=d>four</table>", &[]); }

#[test]
fn table_valign_in_vertical_modes() { twins("", "<table id=t cellspacing=0 cellpadding=0><tr><td id=a style='vertical-align:middle'><p id=x style='margin:0'>one</p><td id=b style='block-size:70px'>two<td id=c style='vertical-align:bottom'><p id=y style='margin:0'>three</p></table>", &[]); }

#[test]
fn table_width_in_vertical_modes() { twins("", "<table id=t cellspacing=0 cellpadding=0 style='inline-size:100%;block-size:90px'><tr><td id=a style='inline-size:25%'>one<td id=b>two</table>", &[]); }

#[test]
fn table_span_in_vertical_modes() { twins("", "<table id=t cellspacing=0 cellpadding=0><tr><td id=a colspan=2>one two<tr><td id=b>three<td id=c>four</table>", &[]); }

#[test]
fn flex_row_in_vertical_modes() { twins("", "<div id=f style='display:flex;gap:5px'><div id=a style='flex:1'>one</div><div id=b style='inline-size:30px;block-size:40px'></div><div id=c>two</div></div>", &[]); }

#[test]
fn flex_align_in_vertical_modes() { twins("", "<div id=f style='display:flex;block-size:80px;align-items:center;justify-content:space-between'><div id=a>one</div><div id=b style='align-self:flex-end'>two</div><div id=c style='align-self:stretch'>x</div></div>", &[]); }

#[test]
fn flex_wrap_in_vertical_modes() { twins("", "<div id=f style='display:flex;flex-wrap:wrap;gap:4px'><div id=a style='inline-size:90px'>one</div><div id=b style='inline-size:90px'>two</div><div id=c style='inline-size:90px;block-size:33px'></div></div>", &[]); }

#[test]
fn flex_column_in_vertical_modes() { twins("", "<div id=f style='display:flex;flex-direction:column;block-size:200px'><div id=a>one</div><div id=b style='flex:1'>two</div><div id=c style='align-self:flex-start'>three</div></div>", &[]); }

#[test]
fn flex_baseline_in_vertical_modes() { twins("", "<div id=f style='display:flex;align-items:baseline'><div id=a style='padding-block-start:9px'>one</div><div id=b>two</div></div>", &[]); }

#[test]
fn flex_nested_in_vertical_modes() { twins("", "<div id=f style='display:flex'><div id=a style='display:flex;flex-direction:column'><div id=x>one</div><div id=y style='flex:1'>two</div></div><div id=b style='block-size:90px'>three</div></div>", &[]); }

#[test]
fn flex_rtl_in_vertical_modes() { twins("direction:rtl", "<div id=f style='display:flex;gap:5px'><div id=a>one</div><div id=b>two</div></div>", &[]); }

#[test]
fn flex_reverse_in_vertical_modes() { twins("", "<div id=f style='display:flex;flex-direction:row-reverse'><div id=a>one</div><div id=b>two</div></div>", &[]); }

#[test]
fn grid_plain_in_vertical_modes() { twins("", "<div id=f style='display:grid;grid-template-columns:50px 1fr;gap:4px'><div id=a>one</div><div id=b>two three four</div><div id=c>five</div><div id=d style='block-size:40px'></div></div>", &[]); }

#[test]
fn grid_align_in_vertical_modes() { twins("", "<div id=f style='display:grid;grid-template-columns:90px 90px;justify-items:center'><div id=a>one</div><div id=b style='block-size:60px'></div></div>", &[]); }

#[test]
fn inline_table_in_vertical_modes() { twins("", "one <div id=t style='display:inline-table'><div style='display:table-row'><div id=a style='display:table-cell'>two</div></div></div> three", &["t", "a"]); }

#[test]
fn inline_flex_in_vertical_modes() { twins("", "one <div id=t style='display:inline-flex'><div id=a>two</div><div id=b style='block-size:50px;inline-size:9px'></div></div> three", &["t", "a", "b"]); }

const DOWN: &str = "writing-mode:vertical-rl;text-orientation:sideways";

fn rects(body: &str, ids: &[&str]) -> Vec<[i32; 4]> {
    let (doc, layout) = page(body);
    ids.iter().map(|id| rect(&doc, &layout, id)).collect()
}

fn text(body: &str, wanted: &str) -> [i32; 4] {
    let (_, layout) = page(body);
    let run = layout.runs.iter().find(|run| run.text == wanted).unwrap();
    [run.x, run.y, run.width(), run.height()]
}

#[test]
fn turned_items_stretch_grow_and_align_in_a_row() {
    let row = |style: &str, item: &str| format!("<div style='display:flex;{style}'><div id=a style='{DOWN};{item}'>one two</div><div id=b style='width:30px;height:150px'></div></div>");
    // Seven letters of 12 in one line of 20.
    assert_eq!(rects(&row("", ""), &["a", "b"]), [[0, 0, 20, 150], [20, 0, 30, 150]]);
    assert_eq!(rects(&row("align-items:center", ""), &["a"]), [[0, 33, 20, 84]]);
    assert_eq!(rects(&row("align-items:flex-end", ""), &["a"]), [[0, 66, 20, 84]]);
    assert_eq!(rects(&row("", "flex:1"), &["a", "b"]), [[0, 0, 570, 150], [570, 0, 30, 150]]);
    // The line stays at the right side of a wider item.
    let place = text(&row("", "flex:1"), "one");
    assert_eq!((place[0] + place[2], place[1]), (569, 0));
    // A stretched item centers its text in its new length.
    assert_eq!(text(&row("", "text-align:center"), "one")[1], 33);
    // Its padding stays, and what is in it can use the new length.
    assert_eq!(rects(&row("", "padding:10px 1px 5px 2px"), &["a"]), [[0, 0, 23, 150]]);
    let inner = format!("<div style='display:flex'><div id=a style='{DOWN}'><p id=c style='margin:0'>one</p></div><div style='width:30px;height:150px'></div></div>");
    assert_eq!(rects(&inner, &["a", "c"]), [[0, 0, 20, 150]; 2]);
}

#[test]
fn turned_items_in_a_column_and_a_grid() {
    let column = format!("<div style='display:flex;flex-direction:column;width:200px;height:300px'><div id=a style='{DOWN};flex:1'>one two</div><div id=b style='{DOWN};align-self:center'>one</div></div>");
    assert_eq!(rects(&column, &["a", "b"]), [[0, 0, 200, 264], [90, 264, 20, 36]]);
    let grid = |style: &str| format!("<div style='display:grid;grid-template-columns:100px 50px;{style}'><div id=a style='{DOWN}'>one two</div><div id=b style='height:150px'></div></div>");
    assert_eq!(rects(&grid(""), &["a", "b"]), [[0, 0, 100, 150], [100, 0, 50, 150]]);
    assert_eq!(rects(&grid("justify-items:end"), &["a"]), [[80, 0, 20, 150]]);
}

#[test]
fn turned_cells_fill_their_row_and_align_in_it() {
    let table = |style: &str| format!("<table cellspacing=0 cellpadding=0><tr><td id=a style='{DOWN};{style}'>one two<td id=b style='height:150px'>x</table>");
    assert_eq!(rects(&table(""), &["a"]), [[0, 0, 20, 150]]);
    // The place in the row is that along the lines of a turned cell.
    assert_eq!(text(&table("vertical-align:top"), "one")[1], 0);
    let place = text(&table("width:60px;vertical-align:top"), "one");
    assert_eq!((place[0] + place[2], rects(&table("width:60px"), &["a"])[0]), (59, [0, 0, 60, 150]));
}

#[test]
fn level_items_in_containers_that_run_down() {
    let row = |style: &str| format!("<div style='display:flex;writing-mode:vertical-rl;height:200px;{style}'><div id=a style='writing-mode:horizontal-tb'>one two</div><div id=b style='width:150px;height:30px'></div></div>");
    assert_eq!(rects(&row(""), &["a", "b"]).iter().map(|rect| [rect[1], rect[2], rect[3]]).collect::<Vec<_>>(), [[0, 150, 20], [20, 150, 30]]);
    let [a, b] = rects(&row("align-items:center"), &["a", "b"])[..] else { panic!() };
    assert_eq!((a[2], a[0] - b[0]), (84, 33));
}

#[test]
fn turned_items_follow_heights_that_come_late() {
    let tall = "<div style='width:30px;height:150px'></div>";
    // These lines begin at the lower side.
    let up = format!("<div style='display:flex'><div id=a style='writing-mode:sideways-lr'>one two</div>{tall}</div>");
    assert_eq!(rects(&up, &["a"]), [[0, 0, 20, 150]]);
    let place = text(&up, "one");
    assert_eq!(place[1] + place[3], 150);
    // The least height of the container.
    let least = format!("<div style='display:flex;min-height:150px'><div id=a style='{DOWN};text-align:center'>one two</div></div>");
    assert_eq!((rects(&least, &["a"]), text(&least, "one")[1]), (vec![[0, 0, 20, 150]], 33));
    // A container inside of another, and one inside of a grid.
    for outer in ["flex", "grid;grid-template-columns:200px 30px"] {
        let nested = format!("<div style='display:{outer}'><div style='display:flex'><div id=a style='{DOWN};text-align:center'>one two</div><p id=b style='margin:0'>x</p></div>{tall}</div>");
        assert_eq!((rects(&nested, &["a"]), text(&nested, "one")[1]), (vec![[0, 0, 20, 150]], 33), "{outer}");
    }
    let grid = format!("<div style='display:grid;grid-template-columns:50px 50px'><div id=a style='{DOWN};text-align:center'>one two</div>{tall}</div>");
    assert_eq!((rects(&grid, &["a"]), text(&grid, "one")[1]), (vec![[0, 0, 50, 150]], 33));
    let column = format!("<div style='display:flex;flex-direction:column;height:150px'><div id=a style='{DOWN};flex:1;text-align:center'>one two</div></div>");
    assert_eq!(text(&column, "one")[1], 33);
    // Percentages of the final height.
    let part = format!("<div style='display:flex'><div style='{DOWN}'><p id=c style='margin:0;height:50%'>one</p></div>{tall}</div>");
    assert_eq!(rects(&part, &["c"])[0][3], 75);
    // Other text around them is where it was.
    let beside = format!("<p style='margin:0'>before</p>{least}<p style='margin:0'>after</p>");
    assert_eq!([text(&beside, "before")[1], text(&beside, "after")[1]], [1, 171]);
}

#[test]
fn turned_items_inside_of_turned_ones_follow_too() {
    // The level item takes the width of its container, whose lines run down.
    let level = format!("<div style='display:flex'><div style='{DOWN};display:flex'><div id=a style='writing-mode:horizontal-tb;text-align:center'>x</div><div style='width:100px;height:9px'></div></div><div style='width:30px;height:150px'></div></div>");
    assert_eq!((rects(&level, &["a"])[0][2], text(&level, "x")[0] - rects(&level, &["a"])[0][0]), (100, 44));
    // Lines that begin at the other side begin there in a wider item.
    let other = "<div style='display:flex;writing-mode:vertical-lr;width:100px'><div id=a style='writing-mode:vertical-rl'>one</div></div>";
    let place = text(other, "one");
    assert_eq!((rects(other, &["a"])[0], place[0] + place[2]), ([0, 0, 100, 36], 99));
}

#[test]
fn a_turned_cell_stands_on_the_end_of_its_content() {
    let table = format!("<table cellspacing=0 cellpadding=0><tr><td id=a style='{DOWN};vertical-align:baseline'>one<br>one two<td style='vertical-align:baseline'>x</table>");
    // The baseline of a line of 20 is 15 below its upper side.
    assert_eq!((text(&table, "x")[1], text(&table, "one")[1]), (84 - 14, 0));
}

#[test]
fn boxes_in_a_line_share_its_baseline_in_every_mode() {
    // The upper sides of the letters are on one line, also with edges and more
    // lines around them.
    for zoom in [1.0, 1.5] { for (name, _) in MODES { for (kind, inner) in [("inline-block", "two"), ("inline-flex", "<div>two</div>"),
        ("inline-table", "<div style='display:table-row'><div style='display:table-cell'>two</div></div>"), ("inline-grid", "<div>two</div>")] {
        for edges in ["", "padding-block:9px 2px", "margin-block:3px 8px", "border-block-end:7px solid red"] {
            let body = format!("<div id=r style='writing-mode:{name};text-orientation:sideways;inline-size:300px;display:flow-root'>one <div style='display:{kind};{edges}'>{inner}</div></div>");
            let (_, _, texts) = places(&body, zoom);
            assert_eq!(texts[0].1[0], texts[1].1[0], "{name} {kind} {edges} {zoom}");
        }
    } } }
    // The last line of an inline block counts, and the first of a table.
    for (name, _) in MODES {
        let block = format!("<div id=r style='writing-mode:{name};text-orientation:sideways;inline-size:300px;display:flow-root'>one <div style='display:inline-block'>two<br>three</div></div>");
        let (_, _, texts) = places(&block, 1.0);
        assert_eq!(texts[0].1[0], texts[2].1[0], "{name}");
        // A last line without text has a baseline too.
        let empty = format!("<div id=r style='writing-mode:{name};text-orientation:sideways;inline-size:300px;display:flow-root'>one <div style='display:inline-block'>two<br><br></div></div>");
        let (_, _, texts) = places(&empty, 1.0);
        assert_eq!((texts[0].1[0] - texts[1].1[0]).abs(), 20, "{name}");
    }
}

#[test]
fn boxes_that_cross_each_other_often_are_laid_out_once_each() {
    let mut body = String::from("one");
    for level in 0..24 { body = format!("<div style='display:inline-block;writing-mode:{}'>{body}</div>", ["vertical-rl", "horizontal-tb"][level % 2]); }
    let (_, layout) = page(&body);
    assert_eq!((layout.runs.len(), layout.reached_limit.get().map(|reached| reached.limit)), (1, None));
}

#[test]
fn sideways_page_text_turns_once_in_the_direction_of_its_line() {
    for (mode, quarters) in [("vertical-rl", 1), ("vertical-lr", 1), ("sideways-rl", 1), ("sideways-lr", 3)] {
        let (_, layout) = page(&format!("<div style='writing-mode:{mode};text-orientation:sideways'>AB</div>"));
        let run = &layout.runs[0];
        assert_eq!((run.text.as_str(), run.quarters), ("AB", quarters), "{mode}");
        let (a, b) = (run.area(0, 1), run.area(1, 2));
        assert_eq!(a.left, b.left);
        assert_eq!(a.top < b.top, quarters == 1, "{mode}");
        assert_eq!(a.bottom.max(b.bottom) - a.top.min(b.top), run.height());
    }
}

#[test]
fn hiragana_in_columns_keeps_both_spellings_iteration_marks_and_the_digraph() {
    let text = "\u{304c}\u{304b}\u{3099}\u{309d}\u{309e}\u{309f}";
    for mode in ["horizontal-tb", "vertical-rl", "vertical-lr"] {
        let (_, layout) = page(&format!("<div style='writing-mode:{mode};text-orientation:upright'>{text}</div>"));
        let logical: String = layout.runs.iter().map(|run| run.text.as_str()).collect();
        assert_eq!(logical, text, "{mode}");
        for run in &layout.runs {
            assert_eq!(run.lies(), mode != "horizontal-tb");
            for (i, c) in run.text.chars().enumerate() {
                if matches!(c, '\u{309d}' | '\u{309e}' | '\u{309f}') {
                    let area = run.area(i, i + 1);
                    assert!(area.right > area.left && area.bottom > area.top);
                }
            }
        }
    }
}

#[test]
fn controls_have_the_turned_size_of_level_ones() {
    let controls = "<input id=a value=one><textarea id=b cols=5 rows=3>two</textarea><select id=c><option>three</select>\
        <button id=d style='padding-inline:3px 9px;padding-block:1px 4px'>four</button><input id=e type=submit style='inline-size:90px'><input id=f type=checkbox>";
    let ids = ["a", "b", "c", "d", "e", "f"];
    let found = |mode: &str, root: bool| {
        let (doc, layout) = if root { page(&format!("<style>body{{writing-mode:{mode};margin:0}}</style>{controls}")) }
            else { page(&format!("<style>input,textarea,select,button{{writing-mode:{mode}}}</style>{controls}")) };
        ids.map(|id| { let own = node(&doc, id); layout.controls.iter().find(|control| control.node == own).unwrap().clone() })
    };
    let level = found("horizontal-tb", true);
    assert!(level.iter().all(|control| control.quarters == 0 && !control.mirrored && control.width > control.height || control.node == level[5].node));
    for (mode, quarters) in [("vertical-rl", 1), ("vertical-lr", 1), ("sideways-rl", 1), ("sideways-lr", 3)] {
        // In a page of such lines, and alone in an ordinary page.
        for root in [true, false] {
            let own = found(mode, root);
            for (one, two) in level.iter().zip(&own).take(5) {
                assert_eq!((one.width, one.height, quarters), (two.height, two.width, two.quarters), "{mode} {root}");
                assert_eq!(two.mirrored, mode == "vertical-lr");
                let back = two.level();
                assert_eq!((back.x, back.y, back.width, back.height, back.quarters), (two.x, two.y, one.width, one.height, 0));
                if mode != "vertical-lr" { assert_eq!(back.padding, one.padding, "{mode} {root}"); }
            }
            // The mark of a checkbox stands.
            assert_eq!((own[5].width, own[5].height, own[5].quarters, own[5].mirrored), (level[5].width, level[5].height, 0, false), "{mode} {root}");
        }
    }
}

#[test]
fn arrow_keys_follow_the_lines_of_a_control() {
    const KEYS: [u32; 4] = [0x25, 0x26, 0x27, 0x28];
    let keys = |mode: &str| {
        let (_, layout) = page(&format!("<textarea style='writing-mode:{mode}'>one</textarea>"));
        for key in [0x23, 0x24, 0x41] { assert_eq!(layout.controls[0].arrow(key), key); }
        KEYS.map(|key| layout.controls[0].arrow(key))
    };
    let [left, up, right, down] = KEYS;
    // What left, up, right and down do: the next letter is on the right of
    // level text, and the next row is below.
    assert_eq!(keys("horizontal-tb"), KEYS);
    assert_eq!(keys("vertical-rl"), [down, left, up, right]);
    assert_eq!(keys("vertical-lr"), [up, left, down, right]);
    assert_eq!(keys("sideways-lr"), [up, right, down, left]);
}
