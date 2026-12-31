//! Justified lines, with letters that are 12 pixels wide.
use super::*;

/// The paragraph `p` begins at the left side of the page, 20 pixels in, and
/// has 100 pixels for its lines.
fn page(style: &str, body: &str) -> (Document, Layout) {
    let mut doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0 20px;font:16px/20px serif}}#p{{width:100px;margin:0;text-align:justify;{style}}}</style><body><div id=p>{body}</div>"));
    doc.scripting_enabled = true;
    let layout = build_viewport(&doc, 400, 400, 1.0, &HashMap::new(), &HashMap::new());
    (doc, layout)
}

/// The visible letters of each line in their order from the left, with their
/// distance from the left side of the paragraph.
fn lines(style: &str, body: &str) -> Vec<Vec<(char, i32)>> {
    let layout = page(style, body).1;
    let mut lines: BTreeMap<i32, Vec<(char, i32)>> = BTreeMap::new();
    for run in &layout.runs {
        for (at, character) in run.text.chars().enumerate().filter(|letter| !letter.1.is_whitespace() && !crate::text::unseen(letter.1)) {
            lines.entry(run.y).or_default().push((character, run.part(at, at + 1).0 - 20));
        }
    }
    lines.into_values().map(|mut line| { line.sort_by_key(|letter| letter.1); line }).collect()
}

/// The places of the letters in the first line.
fn first(style: &str, body: &str) -> Vec<i32> { lines(style, body)[0].iter().map(|letter| letter.1).collect() }
fn ends(line: &[(char, i32)]) -> (i32, i32) { (line[0].1, line[line.len() - 1].1 + 12) }

#[test]
fn words_go_apart_until_each_line_but_the_last_is_full() {
    let found = lines("", "aa bb cc aa bb a b c");
    // Three words and two spaces leave 4 pixels.
    assert_eq!(found[0], [('a', 0), ('a', 12), ('b', 38), ('b', 50), ('c', 76), ('c', 88)]);
    assert_eq!(found[1], [('a', 0), ('a', 12), ('b', 44), ('b', 56), ('a', 88)]);
    assert_eq!(found[2], [('b', 0), ('c', 24)]);
    // The line before a forced break or a block is a last one.
    for (style, body) in [("", "a b<br>cc dd"), ("white-space:pre-line", "a b\ncc dd"), ("white-space:pre-wrap", "a b\ncc dd"), ("", "a b<div>cc</div>")] {
        assert_eq!(lines(style, body)[0], [('a', 0), ('b', 24)], "{style} {body}");
    }
    // What stands beside a float or behind an indentation has less room.
    assert_eq!(first("", "<div style='float:left;width:40px;height:10px'></div>aa b cc"), [40, 52, 88]);
    assert_eq!(first("text-indent:28px", "aa b cc dd"), [28, 40, 88]);
    // The attribute asks for it too, and leaves blocks where they are.
    let doc = crate::html::parse("<!doctype html><style>body{margin:0;font:16px/20px serif}</style><body><div align=justify style='width:100px'>aa bb cc dd<p id=b style='margin:0;width:20px'></div>");
    let layout = build_viewport(&doc, 400, 400, 1.0, &HashMap::new(), &HashMap::new());
    assert_eq!(layout.runs.iter().map(|run| run.x).collect::<Vec<_>>(), [0, 38, 76, 0]);
}

#[test]
fn the_last_line_has_its_own_alignment() {
    for rtl in [false, true] {
        let direction = if rtl { "rtl" } else { "ltr" };
        let [start, end] = if rtl { [64, 0] } else { [0, 64] };
        // Two letters and a space leave 64 pixels.
        for (value, x) in [("auto", start), ("start", start), ("end", end), ("left", 0), ("right", 64), ("center", 32)] {
            let found = lines(&format!("direction:{direction};text-align-last:{value}"), "aa bb cc a b");
            assert_eq!((ends(&found[0]), ends(&found[1])), ((0, 100), (x, x + 36)), "{direction} {value}");
        }
        for style in ["text-align-last:justify", "text-align:justify-all"] {
            let found = lines(&format!("direction:{direction};{style}"), "aa bb cc a b");
            assert_eq!((ends(&found[0]), ends(&found[1])), ((0, 100), (0, 100)), "{direction} {style}");
        }
        // Text in both directions fills the line too.
        assert_eq!(ends(&lines(&format!("direction:{direction};width:120px"), "שלום ab שלום ab")[0]), (0, 120));
    }
    // It counts for lines that are not justified, and a line that finds its
    // own direction starts on that side.
    let found = lines("text-align:right;text-align-last:left", "aa bb cc a b");
    assert_eq!((ends(&found[0]), ends(&found[1])), ((4, 100), (0, 36)));
    for value in ["auto", "start"] {
        let found = lines(&format!("direction:rtl;unicode-bidi:plaintext;text-align-last:{value}"), "aa bb cc a b");
        assert_eq!((ends(&found[0]), ends(&found[1])), ((0, 100), (0, 36)), "{value}");
    }
}

/// https://www.w3.org/TR/css-text-4/#justify-limits
#[test]
fn a_line_that_cannot_be_stretched_stands_like_the_last_one() {
    for (value, x) in [("auto", 0), ("left", 0), ("right", 28), ("center", 14), ("justify", 14)] {
        assert_eq!(ends(&lines(&format!("text-align-last:{value}"), "aaaaaa bbbbbb c")[0]), (x, x + 72), "{value}");
        assert_eq!(ends(&lines(&format!("text-justify:none;text-align-last:{value}"), "aa bbb cccc")[0]), (x, x + 72), "{value}");
    }
}

#[test]
fn each_script_is_stretched_in_its_own_way() {
    // Between ideographs, and between them and other letters.
    assert_eq!(first("", "日本語日本語日本語日"), [0, 12, 25, 37, 50, 62, 75, 88]);
    assert_eq!(first("", "日本aa語 日本語日"), [0, 12, 25, 37, 50, 75, 88]);
    assert_eq!(first("", "日本、「語」日本語日"), [0, 12, 25, 37, 50, 62, 75, 88]);
    // Dots and lines of two letters stay together.
    assert_eq!(first("", "日本……日本日本日"), [0, 12, 25, 37, 50, 62, 75, 88]);
    // Nothing goes between letters that join, whether they do here or not.
    for method in ["auto", "inter-word", "inter-character"] {
        let arabic = first(&format!("width:120px;text-justify:{method}"), "سلام سلام س");
        assert_eq!(arabic, [0, 12, 24, 36, 72, 84, 96, 108], "{method}");
    }
    // Thai stretches its spaces by half a letter first.
    assert_eq!(first("word-break:manual", "กข กข กข กข"), [0, 12, 38, 50, 76, 88]);
    assert_eq!(first("word-break:manual", "กข กขค กขคงจ"), [0, 17, 54, 71, 88]);
    // Korean text has spaces between its words, and other text with its
    // letters has not.
    assert_eq!(first("", "<span lang=ko>한국 한국 한국 한</span>"), [0, 12, 38, 50, 76, 88]);
    assert_eq!(first("", "한국 한국 한국 한"), [0, 12, 37, 50, 75, 88]);
}

#[test]
fn text_justify_says_where_a_line_is_stretched() {
    for method in ["inter-character", "distribute"] {
        // A space is a letter like the others, with a place on both sides.
        assert_eq!(first(&format!("text-justify:{method}"), "ab cde fghi"), [0, 17, 52, 70, 88]);
    }
    // A mark goes with its letter.
    assert_eq!(first("text-justify:inter-character", "ae\u{301}iou uu"), [0, 19, 31, 50, 69, 88]);
    assert_eq!(first("text-justify:inter-word", "日本 日本 日本 日"), [0, 12, 38, 50, 76, 88]);
    // Between two elements, the nearest one around both decides.
    assert_eq!(first("", "<i style='text-justify:none'>日本語日</i>本語日本日"), [0, 12, 24, 36, 49, 62, 75, 88]);
    let own = "<b style='text-justify:inter-character'>";
    assert_eq!(first("", &format!("{own}ab</b>{own}cd</b> ef gg")), [0, 17, 29, 46, 76, 88]);
}

#[test]
fn spaces_that_stay_are_stretched_too() {
    // The last space hangs.
    assert_eq!(first("white-space:pre-wrap", "a b c d e f"), [0, 29, 58, 88]);
    assert_eq!(first("", "a&nbsp;b cc dd"), [0, 38, 76, 88]);
    // What stands before a tab keeps its place.
    assert_eq!(first("white-space:pre-wrap;tab-size:4", "a b\tc d eee"), [0, 24, 48, 88]);
}

#[test]
fn boxes_go_with_the_text_around_them() {
    let body = "a <span id=s style='display:inline-block'>b</span> c dd ee";
    let (doc, layout) = page("", body);
    assert_eq!(first("", body), [0, 25, 50, 76, 88]);
    let node = |doc: &Document, id: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
    let rect = |doc: &Document, layout: &Layout, id: &str| { let rect = layout.border_rects[node(doc, id)].as_ref().unwrap(); (rect.x - 20, rect.width) };
    assert_eq!(rect(&doc, &layout, "s"), (25, 12));
    // The box of an inline element holds the stretched text.
    let (doc, layout) = page("", "aa <span id=s>bb cc</span> dd");
    assert_eq!(rect(&doc, &layout, "s"), (38, 62));
    // An element without content stands where the text goes on.
    for (body, x) in [("<span id=s></span>aa bb cc dd", 0), ("aa bb<span id=s></span> cc dd", 62), ("aa bb cc<span id=s></span> dd", 100)] {
        let (doc, layout) = page("", body);
        assert_eq!(rect(&doc, &layout, "s"), (x, 0), "{body}");
    }
}

#[test]
fn lines_that_run_down_are_stretched_too() {
    for mode in ["vertical-rl", "vertical-lr", "sideways-rl"] {
        let layout = page(&format!("width:auto;height:100px;writing-mode:{mode}"), "aa bb cc dd").1;
        assert_eq!(layout.runs.iter().map(|run| run.y).collect::<Vec<_>>(), [0, 38, 76, 0], "{mode}");
        let layout = page(&format!("width:auto;height:100px;writing-mode:{mode};text-align-last:justify"), "日本<br>aa bb").1;
        let last = layout.runs.last().unwrap();
        assert_eq!(last.y + last.height(), 100, "{mode}");
    }
}

#[test]
fn a_box_is_as_wide_as_its_text_and_not_as_its_room() {
    for style in ["display:inline-block", "float:left", "position:absolute", "width:max-content"] {
        let (doc, layout) = page("", &format!("<div id=s style='{style};text-align-last:justify'>a b</div>"));
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("s")).unwrap();
        assert_eq!(layout.border_rects[node].as_ref().unwrap().width, 36, "{style}");
    }
}

#[test]
fn many_justified_lines_take_linear_time() {
    let text = format!("{}<b>x</b>", "日本 aa <i>b</i> ".repeat(4_000));
    for method in ["auto", "inter-character"] {
        let start = std::time::Instant::now();
        let layout = page(&format!("width:9000px;text-justify:{method}"), &text).1;
        assert!(layout.runs.len() > 10_000);
        assert!(start.elapsed().as_secs() < 20, "{method} {:?}", start.elapsed());
    }
}
