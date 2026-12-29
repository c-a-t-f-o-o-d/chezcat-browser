use super::*;

const MODES: [(&str, WritingMode); 4] = [("vertical-rl", WritingMode::VerticalRl), ("vertical-lr", WritingMode::VerticalLr),
    ("sideways-rl", WritingMode::SidewaysRl), ("sideways-lr", WritingMode::SidewaysLr)];

fn page(body: &str) -> (Document, Layout) {
    let mut doc = crate::html::parse(&format!("<!doctype html><html><head><style>body{{margin:0}}</style></head><body>{body}</body></html>"));
    doc.scripting_enabled = true;
    let layout = build_viewport(&doc, 600, 500, 1.0, &HashMap::new(), &HashMap::new());
    (doc, layout)
}

fn node(doc: &Document, id: &str) -> usize { (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap() }

fn rect(doc: &Document, layout: &Layout, id: &str) -> [i32; 4] {
    let rect = layout.border_rects[node(doc, id)].unwrap_or_else(|| panic!("{id} has no box"));
    [rect.x, rect.y, rect.width, rect.height]
}

/// The boxes with a name and the texts, from the corner of `r`.
fn places(body: &str) -> ([i32; 2], Vec<(String, [i32; 4])>, Vec<(String, [i32; 4], u8)>) {
    let (doc, layout) = page(body);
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
    let of = |mode: &str| places(&format!("<div id=r style='writing-mode:{mode};inline-size:200px;display:flow-root;text-orientation:sideways;{style}'>{inside}</div>"));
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
    // Pictures and controls never lie.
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

#[test]
fn upright_text_goes_down_in_every_script() {
    let (_, layout) = page("<div style='writing-mode:vertical-rl;text-orientation:upright'>one שלום two</div>");
    let texts: Vec<_> = layout.runs.iter().map(|run| (run.text.as_str(), run.y)).collect();
    assert!(texts.windows(2).all(|pair| pair[0].1 < pair[1].1), "{texts:?}");
    assert_eq!(texts.iter().map(|text| text.0).collect::<String>(), "oneשלוםtwo");
}

#[test]
fn boxes_that_cross_each_other_often_are_laid_out_once_each() {
    let mut body = String::from("one");
    for level in 0..24 { body = format!("<div style='display:inline-block;writing-mode:{}'>{body}</div>", ["vertical-rl", "horizontal-tb"][level % 2]); }
    let (_, layout) = page(&body);
    assert_eq!((layout.runs.len(), layout.reached_limit.get().map(|reached| reached.limit)), (1, None));
}
