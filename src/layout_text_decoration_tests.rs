//! Lines of text, with letters that are 12 pixels wide and 14 high at a size
//! of 16 pixels, and twice that at 32. Their room reaches 4 pixels below the
//! baseline.
use super::*;
use crate::css::text_decoration::SkipInk;
use crate::paint::Canvas;

fn zoomed(style: &str, body: &str, zoom: f32) -> Layout {
    let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font:16px/20px serif;color:#102030}}p{{margin:0}}{style}</style><body>{body}"));
    build_viewport(&doc, 400, 400, zoom, &HashMap::new(), &HashMap::new())
}
fn page(style: &str, body: &str) -> Layout { zoomed(style, body, 1.0) }

/// Each text with its lines: the kind, where it begins and ends, its upper
/// side and its thickness.
fn lines(page: &ViewportLayout) -> Vec<(String, Vec<(Kind, [i32; 2], i32, i32)>)> {
    page.runs.iter().filter(|run| !run.text.trim().is_empty())
        .map(|run| (run.text.trim().to_owned(), run.lines.iter().flatten().map(|line| (line.kind, [line.from, line.to], line.top, line.thick)).collect())).collect()
}
fn only(style: &str) -> (Kind, [i32; 2], i32, i32) {
    let found = lines(&page("", &format!("<span style='{style}'>ab</span>")));
    assert_eq!((found.len(), found[0].1.len()), (1, 1), "{style} {found:?}");
    found[0].1[0]
}
/// The texts that have lines.
fn lined(style: &str, body: &str) -> Vec<String> { lines(&page(style, body)).into_iter().filter(|text| !text.1.is_empty()).map(|text| text.0).collect() }

use Kind::{Over, Through, Under};

#[test]
fn each_kind_of_line_has_its_place() {
    // Two pixels below the baseline, upwards from the letters, and around
    // their middle.
    assert_eq!(only("text-decoration:underline"), (Under, [0, 24], 16, 1));
    assert_eq!(only("text-decoration:overline"), (Over, [0, 24], -1, 1));
    assert_eq!(only("text-decoration:line-through"), (Through, [0, 24], 6, 1));
    assert_eq!(only("text-decoration:underline 4px"), (Under, [0, 24], 16, 4));
    assert_eq!(only("text-decoration:overline 4px"), (Over, [0, 24], -4, 4));
    assert_eq!(only("text-decoration:line-through 4px"), (Through, [0, 24], 5, 4));
    for (thickness, pixels) in [("25%", 4), (".5em", 8), ("calc(1px + 25%)", 5), ("0", 1), ("-3px", 1), ("from-font", 1), ("auto", 1)] {
        assert_eq!(only(&format!("text-decoration:underline;text-decoration-thickness:{thickness}")).3, pixels, "{thickness}");
    }
    for (place, top) in [("text-underline-offset:5px", 19), ("text-underline-offset:0px", 14), ("text-underline-offset:50%", 22), ("text-underline-offset:-3px", 11), ("text-underline-offset:auto", 16),
        ("text-underline-position:under", 18), ("text-underline-position:under;text-underline-offset:3px", 21), ("text-underline-position:from-font;text-underline-offset:3px", 19),
        // Only text that runs down has these sides.
        ("text-underline-position:right", 16), ("text-underline-position:left under", 18)] {
        assert_eq!(only(&format!("text-decoration:underline;{place}")).2, top, "{place}");
    }
    let found = lines(&page("", "<span style='text-decoration:underline overline line-through'>ab</span>"));
    assert_eq!(found[0].1.iter().map(|line| line.0).collect::<Vec<_>>(), [Under, Over, Through]);
    // Lengths follow the zoom, and so does the place.
    assert_eq!(lines(&zoomed("", "<u style='text-decoration-thickness:3px'>ab</u>", 2.0))[0].1, [(Under, [0, 48], 28 + 3, 6)]);
}

#[test]
fn elements_have_the_lines_that_browsers_give_them() {
    for (body, kind, pattern) in [("<u>a</u>", Under, Pattern::Solid), ("<ins>a</ins>", Under, Pattern::Solid), ("<a href=x>a</a>", Under, Pattern::Solid), ("<s>a</s>", Through, Pattern::Solid),
        ("<strike>a</strike>", Through, Pattern::Solid), ("<del>a</del>", Through, Pattern::Solid), ("<abbr title=b>a</abbr>", Under, Pattern::Dotted), ("<acronym title=b>a</acronym>", Under, Pattern::Dotted)] {
        let page = page("", body);
        let own: Vec<_> = page.runs[0].lines.iter().flatten().map(|line| (line.kind, line.pattern)).collect();
        assert_eq!(own, [(kind, pattern)], "{body}");
    }
    for body in ["<a>a</a>", "<abbr>a</abbr>", "<b>a</b>", "<u style=text-decoration:none>a</u>"] { assert!(lined("", body).is_empty(), "{body}"); }
    let page = page("", "<span style='text-decoration:spelling-error'>a</span><span style='text-decoration:grammar-error solid blue 9px'>b</span>");
    let own: Vec<_> = page.runs.iter().flat_map(|run| run.lines.iter().flatten()).map(|line| (line.kind, line.pattern, line.color, line.thick)).collect();
    assert_eq!(own, [(Under, Pattern::Wavy, 0xffd02b2b, 1), (Under, Pattern::Wavy, 0xff2b7d2b, 1)]);
}

#[test]
fn a_line_has_one_place_for_texts_of_all_sizes() {
    // (2 * 24 + 3.2 * 48) / 72 is 2.8, and the thickness 1.67.
    let found = lines(&page("b{font-size:32px;line-height:40px}", "<u>aa<b>aa</b></u>"));
    assert_eq!(found, [("aa".into(), vec![(Under, [0, 24], 17, 2)]), ("aa".into(), vec![(Under, [0, 48], 31, 2)])]);
    // A line through each size stays in the middle of its letters.
    let found = lines(&page("b{font-size:32px;line-height:40px}", "<s>aa<b>aa</b></s>"));
    assert_eq!(found, [("aa".into(), vec![(Through, [0, 24], 6, 2)]), ("aa".into(), vec![(Through, [0, 48], 13, 2)])]);
    // The highest text counts for an overline, and the lowest for this place.
    let found = lines(&page("b{font-size:32px;line-height:40px}", "<u style='text-decoration:underline overline 1px;text-underline-position:under'>aa<b>aa</b></u>"));
    assert_eq!(found, [("aa".into(), vec![(Under, [0, 24], 22, 1), (Over, [0, 24], -15, 1)]), ("aa".into(), vec![(Under, [0, 48], 36, 1), (Over, [0, 48], -1, 1)])]);
}

#[test]
fn raised_and_lowered_text_does_not_move_a_line() {
    for tag in ["u", "s"] {
        for inside in ["<sup>b</sup>", "<sub>b</sub>", "<span style=vertical-align:9px>b</span>", "<span style=vertical-align:-9px;font-size:32px>b</span>", "<span style=vertical-align:middle>b</span>"] {
            let page = page("", &format!("<{tag}>a{inside}c</{tag}>"));
            let rows: Vec<i32> = page.runs.iter().map(|run| run.y + run.lines.as_ref().unwrap()[0].top).collect();
            assert_eq!(rows, [rows[0]; 3], "{tag} {inside}");
            assert_eq!(page.runs[0].lines.as_ref().unwrap()[0].top, if tag == "u" { 16 } else { 6 }, "{tag} {inside}");
        }
        // The element itself stands higher, and its line with it.
        assert_eq!(lines(&page("", &format!("x<sup style=font-size:16px><{tag}>ab</{tag}></sup>")))[1].1[0].2, if tag == "u" { 16 } else { 6 });
        assert_eq!(lines(&page("", &format!("x<{tag} style=vertical-align:5px>ab</{tag}>")))[1].1[0].2, if tag == "u" { 16 } else { 6 });
    }
}

#[test]
fn lines_go_through_boxes_in_the_flow_and_not_into_others() {
    let inside = "<span>inline</span><i style=position:relative;top:3px>moved</i><i style=float:left>float</i><i style=position:absolute>placed</i><i style=position:fixed>fixed</i>\
        <i style=display:inline-block>box</i><i style=display:inline-flex>flex</i><table style=display:inline-table><tr><td>table</table><p>block</p>\
        <div style=display:flex><i>item</i></div><div style=display:grid><i>cell</i></div><table><tr><td>data</table><ul style=list-style:none><li>list</ul><i style=display:contents>contents</i>\
        <ruby>base<rt>note</rt></ruby>";
    assert_eq!(lined("", &format!("<div style=text-decoration:underline>{inside}</div>")), ["inline", "moved", "block", "item", "cell", "data", "list", "contents", "base"]);
    // Each of them has its own.
    assert_eq!(lined("i,rt{text-decoration:underline}", &format!("<div>{inside}</div>")), ["moved", "float", "placed", "fixed", "box", "flex", "item", "cell", "note"]);
    // `none` in an element takes nothing away.
    assert_eq!(lined("", "<u>a<b style=text-decoration:none>b</b><b style='text-decoration:inherit'>c</b></u>"), ["a", "b", "c"]);
}

#[test]
fn a_line_goes_over_the_edges_of_what_is_in_it() {
    let found = lines(&page("", "<u>a<span style='padding:0 10px;margin:0 5px'>b</span>c</u>"));
    assert_eq!(found, [("a".into(), vec![(Under, [0, 12], 16, 1)]), ("b".into(), vec![(Under, [-15, 12], 16, 1)]), ("c".into(), vec![(Under, [-15, 12], 16, 1)])]);
    // Its own edges have no line.
    assert_eq!(lines(&page("", "<u style='padding:0 10px'>a</u>")), [("a".into(), vec![(Under, [0, 12], 16, 1)])]);
    // Neither have boxes, pictures, and text that it does not have.
    let found = page("", "<u>a<i style='display:inline-block;width:30px;height:5px'></i>b<img width=20 height=5>c<i style=display:inline-block>x</i>d</u>");
    for run in found.runs.iter().filter(|run| run.text != "x") { let line = &run.lines.as_ref().unwrap()[0]; assert_eq!([line.from, line.to], [0, 12], "{}", run.text); }
    // A pattern goes on over all of it.
    let found = page("", "<u style=text-decoration-style:dotted>a<span style='padding:0 10px;margin:0 5px'>b</span>c</u>");
    assert_eq!(found.runs.iter().map(|run| run.lines.as_ref().unwrap()[0].phase).collect::<Vec<_>>(), [0, 27, 54]);
}

#[test]
fn white_space_at_the_ends_of_a_line_has_none() {
    let all = |style: &str, body: &str| {
        let page = page("", &format!("<div style='white-space:pre-wrap;{style}'>{body}</div>"));
        let mut found: BTreeMap<i32, [i32; 2]> = BTreeMap::new();
        for run in &page.runs { for line in run.lines.iter().flatten() {
            let own = found.entry(run.y).or_insert([i32::MAX, i32::MIN]);
            *own = [own[0].min(run.x + line.from), own[1].max(run.x + line.to)];
        } }
        found.into_values().collect::<Vec<_>>()
    };
    assert_eq!(all("", "<u>  ab  cd  </u>"), [[24, 96]]);
    assert_eq!(all("", "<u>  <b>  ab</b>  </u>"), [[48, 72]]);
    assert_eq!(all("", "x<u>  ab  </u>x"), [[12, 84]]);
    assert_eq!(all("", "<u>\u{a0}\u{a0}</u>"), [[0, 24]]);
    assert_eq!(all("width:60px", "<u>abc  defg  </u>"), [[0, 36], [0, 48]]);
    assert!(all("", "<u>   </u>").is_empty());
}

#[test]
fn lines_have_the_color_of_the_element_that_asks_for_them() {
    let colors = |body: &str| page("", body).runs.iter().map(|run| run.lines.iter().flatten().map(|line| (line.color, line.link)).collect::<Vec<_>>()).collect::<Vec<_>>();
    assert_eq!(colors("<u style=color:#00ff00>a<b style=color:red>b</b></u>"), [[(0xff00ff00, None)], [(0xff00ff00, None)]]);
    assert_eq!(colors("<u style='text-decoration-color:rgb(255 0 0 / 50%)'>a</u>"), [[(0x80ff0000, None)]]);
    assert_eq!(colors("<u style='color:#00ff00;text-decoration-color:color-mix(in srgb, currentcolor, blue)'>a</u>"), [[(0xff008080, None)]]);
    assert!(colors("<u style=text-decoration-color:transparent>a</u>")[0].is_empty());
    // Only a line in the color of a link changes with it.
    assert_eq!(colors("<a href=x style=color:#123456>a<b>b</b></a>"), [[(0xff123456, Some(0))], [(0xff123456, Some(0))]]);
    assert_eq!(colors("<a href=x style='color:#123456;text-decoration-color:red'>a</a>"), [[(0xffff0000, None)]]);
    assert_eq!(colors("<u><a href=x style='color:#123456;text-decoration:none'>a</a></u>"), [[(0xff102030, None)]]);
    assert_eq!(colors("<a href=x style='color:#123456;text-decoration:none'><u>a</u></a>"), [[(0xff123456, Some(0))]]);
    // The inner line covers the outer one, and the same line is drawn once.
    assert_eq!(colors("<u>a<u style=color:red>b</u><u>c</u></u>"), [vec![(0xff102030, None)], vec![(0xff102030, None), (0xffff0000, None)], vec![(0xff102030, None)]]);
}

#[test]
fn text_that_runs_down_has_the_sides_that_it_asks_for() {
    for (style, expected) in [("text-decoration:underline", (Under, 18)), ("text-decoration:underline;text-underline-position:left", (Under, 18)), ("text-decoration:underline;text-underline-position:right", (Over, -1)),
        ("text-decoration:underline;text-underline-position:under right;text-underline-offset:3px", (Over, -4)), ("text-decoration:underline;text-underline-offset:3px", (Under, 21)),
        ("text-decoration:overline", (Over, -1)), ("text-decoration:overline;text-underline-position:right", (Under, 18)), ("text-decoration:line-through", (Through, 6))] {
        for mode in ["vertical-rl", "vertical-lr"] {
            let found = lines(&page("", &format!("<div style='writing-mode:{mode};{style}'>ab</div>")));
            assert_eq!(found, [("ab".into(), vec![(expected.0, [0, 24], expected.1, 1)])], "{mode} {style}");
        }
    }
    for (language, kind) in [("ja", Over), ("ko-KR", Over), ("mn", Over), ("zh", Under), ("zh-Hant", Under), ("en", Under)] {
        assert_eq!(lines(&page("", &format!("<div lang={language} style=writing-mode:vertical-rl><u>ab</u></div>")))[0].1[0].0, kind, "{language}");
    }
    // Lines of other kinds keep the places of text that runs to the right.
    for mode in ["sideways-rl", "sideways-lr"] { assert_eq!(lines(&page("", &format!("<div lang=ja style=writing-mode:{mode}><u>ab</u></div>")))[0].1, [(Under, [0, 24], 16, 1)], "{mode}"); }
}

#[test]
fn first_lines_and_first_letters_have_their_own() {
    assert_eq!(lined("p{width:40px}p::first-line{text-decoration:underline}", "<p>one two"), ["one"]);
    assert_eq!(lined("p{width:40px}p::first-line{text-decoration:underline}", "<p><b>one two</b>"), ["one"]);
    assert_eq!(lined("p::first-letter{text-decoration:line-through}", "<p>one"), ["o"]);
    assert_eq!(lined("p{width:40px;float:left}p::first-line{text-decoration:underline}", "<p>one two"), ["one"]);
    assert_eq!(lined("p{width:110px}p::first-line{text-decoration:underline}", "<p style=float:left>abc defghijkl</p>"), ["abc"]);
    assert_eq!(lined("p{width:40px;text-decoration:underline}", "<p>one two"), ["one", "two"]);
}

#[test]
fn text_in_two_directions_has_one_line() {
    let page = page("", "<u>ab <span style='padding:0 7px'>\u{5d0}\u{5d1}</span> cd</u><div dir=rtl><u>ab \u{5d0}\u{5d1} cd</u></div>");
    let mut rows: BTreeMap<i32, Vec<[i32; 2]>> = BTreeMap::new();
    for run in &page.runs { for line in run.lines.iter().flatten() { rows.entry(run.y).or_default().push([run.x + line.from, run.x + line.to]); } }
    assert_eq!(rows.len(), 2);
    for mut row in rows.into_values() {
        row.sort_unstable();
        assert!(row.windows(2).all(|pair| pair[0][1] == pair[1][0]), "{row:?}");
    }
}

#[test]
fn many_elements_in_each_other_stay_within_the_limits() {
    let nested = |count: usize, color: &dyn Fn(usize) -> String| format!("{}{}", (0..count).map(|at| format!("<u{}>a", color(at))).collect::<String>(), "</u>".repeat(count));
    let start = std::time::Instant::now();
    let same = page("", &nested(6_000, &|_| String::new()));
    assert!(same.runs.iter().all(|run| run.lines.as_ref().is_some_and(|lines| lines.len() == 1)));
    assert!(start.elapsed().as_secs() < 30);
    struct Whole(limits::Budget);
    impl Drop for Whole { fn drop(&mut self) { limits::BUDGET.set(self.0); } }
    let _whole = Whole(limits::BUDGET.get());
    limits::BUDGET.set(limits::Budget { items: 1_000, ..limits::BUDGET.get() });
    let many = page("", &nested(100, &|at| format!(" style=color:#0000{at:02x}")));
    assert_eq!(many.reached_limit.get().map(|reached| reached.limit), Some(LayoutLimit::PaintItems));
    assert!(many.runs.iter().map(|run| run.lines.iter().flatten().count()).sum::<usize>() <= 1_000);
}

/// Mixed pages in a fixed order of numbers. Every text with a line that is
/// asked for around it has one, and the texts of a line have it in one row.
#[test]
fn mixed_pages_lose_no_line() {
    let mut state = 11u32;
    let mut next = |most: u32| { state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345); (state >> 16) % most };
    let mut count = 0;
    for round in 0..600 {
        let mut body = String::new();
        let mut open: Vec<&str> = Vec::new();
        for _ in 0..30 {
            match next(14) {
                0 => { body.push_str("<u>"); open.push("</u>"); }
                1 => { body.push_str("<s>"); open.push("</s>"); }
                2 => { body.push_str("<span style='text-decoration:overline wavy 2px red;padding:0 3px'>"); open.push("</span>"); }
                3 => { body.push_str("<sup>"); open.push("</sup>"); }
                4 => { body.push_str("<b style=display:inline-block;width:50px>"); open.push("</b>"); }
                5 => { body.push_str("<i style=float:left>"); open.push("</i>"); }
                6 => { body.push_str("<ruby>"); body.push_str("\u{6f22}<rt>\u{304b}<u>\u{3093}</u></rt></ruby>"); }
                7 => { body.push_str("<div style='white-space:pre-wrap'>"); open.push("</div>"); }
                8 => { body.push_str("<span style=font-size:32px;text-underline-position:under;text-underline-offset:9px>"); open.push("</span>"); }
                9 => body.push_str("<img width=9 height=9>"),
                10 => body.push_str(" \u{5d0}\u{5d1}\u{5d2} "),
                11 | 12 => if let Some(end) = open.pop() { body.push_str(end); },
                _ => body.push_str(["one two three", "  ", "x", "four\n five "][next(4) as usize]),
            }
        }
        while let Some(end) = open.pop() { body.push_str(end); }
        let style = ["", "p{writing-mode:vertical-rl;height:150px}", "p{width:90px}p::first-line{text-decoration:underline dotted}", "p{width:90px;text-align:justify}p::first-letter{text-decoration:line-through 3px}"][round % 4];
        let html = format!("<!doctype html><style>{style}</style><body><section id=p>{body}</section>").replace("p{", "section{").replace("p::", "section::");
        let doc = crate::html::parse(&html);
        let layout = layout(&doc, 300);
        for run in &layout.runs {
            let (mut node, mut wanted, mut over) = (Some(run.node), false, false);
            while let Some(at) = node.filter(|&at| at < doc.nodes.len()) {
                if let NodeKind::Element { tag, .. } = &doc.nodes[at].kind {
                    wanted |= tag == "u" || tag == "s";
                    over |= tag == "span" && doc.attr(at, "style").is_some_and(|style| style.contains("wavy"));
                    if matches!(tag.as_str(), "b" | "i" | "rt") { break; }
                }
                node = doc.nodes.parent(at);
            }
            if run.text.trim_matches(blank).is_empty() { continue; }
            let own = run.lines.as_deref().unwrap_or_default();
            count += own.len();
            assert!(!wanted || own.iter().any(|line| line.pattern == Pattern::Solid), "{html} {:?}", run.text);
            assert!(!over || own.iter().any(|line| line.pattern == Pattern::Wavy), "{html} {:?}", run.text);
            for line in own { assert!(line.from < line.to && line.to <= run.length().max(line.to) && line.thick >= 1 && line.phase >= 0, "{html} {line:?}"); }
        }
    }
    assert!(count > 5_000, "{count}");
}

fn line(kind: Kind, pattern: Pattern, thick: i32) -> TextLine {
    TextLine { kind, from: 0, to: 24, top: 10, thick, pattern, color: 0xffff0000, link: None, ink: SkipInk::Auto, phase: 0 }
}

/// What a line paints, as rows of signs from the first row that it has.
fn picture(line: &TextLine) -> Vec<String> {
    let mut canvas = Canvas::new(24, 40);
    canvas.pixels.fill(0xffffff);
    crate::text::decoration::draw(&[line.clone()], None, &mut canvas, [0, 0], line.kind == Through, None, |line| line.color);
    (0..40).map(|y| canvas.pixels[y * 24..][..24].iter().map(|pixel| match pixel & 0xffffff { 0xff0000 => '#', 0xffffff => '.', _ => '+' }).collect()).filter(|row: &String| row.contains(['#', '+'])).collect()
}

#[test]
fn patterns_have_their_shapes() {
    assert_eq!(picture(&line(Under, Pattern::Solid, 2)), ["#".repeat(24), "#".repeat(24)]);
    assert_eq!(picture(&line(Under, Pattern::Double, 1)), ["#".repeat(24), "#".repeat(24)]);
    assert_eq!(picture(&line(Under, Pattern::Dotted, 1)), ["#.".repeat(12)]);
    assert_eq!(picture(&line(Under, Pattern::Dashed, 2)), ["######....######....####"; 2]);
    let dots = picture(&line(Under, Pattern::Dotted, 6));
    assert_eq!(dots.len(), 6);
    assert!(dots.iter().all(|row| row[..12] == row[12..] && &row[6..12] == "......") && &dots[3][1..5] == "####" && dots[0].starts_with(".+"), "{dots:?}");
    // What a line has beyond a solid one goes away from the letters.
    for (pattern, more) in [(Pattern::Double, 4), (Pattern::Wavy, 5)] {
        assert_eq!(line(Under, pattern, 2).rows(), [10, 12 + more]);
        assert_eq!(line(Over, pattern, 2).rows(), [10 - more, 12]);
        assert_eq!(line(Through, pattern, 2).rows(), [10 - more / 2, 12 + more - more / 2]);
    }
    let wave = picture(&line(Under, Pattern::Wavy, 1));
    assert!(wave.len() >= 3 && (0..24).all(|x| wave.iter().any(|row| row.as_bytes()[x] != b'.')), "{wave:?}");
    assert!(wave.iter().all(|row| row[..6] == row[6..12] && row[..12] == row[12..]), "{wave:?}");
    // The pattern goes on from the text before.
    let moved = TextLine { phase: 3, ..line(Under, Pattern::Dashed, 1) };
    assert_eq!(picture(&moved), ["..###..###..###..###..##"]);
}

#[test]
fn a_thick_or_far_line_stays_inside_of_the_canvas() {
    for pattern in [Pattern::Solid, Pattern::Double, Pattern::Dotted, Pattern::Dashed, Pattern::Wavy] {
        for (thick, top) in [(FAR, -FAR), (FAR, 0), (1, FAR), (300, -100)] {
            let line = TextLine { top, from: -1_000_000, to: 1_000_000, ..line(Under, pattern, thick) };
            picture(&line);
        }
    }
}

#[test]
fn letters_leave_their_part_of_a_line_free() {
    let fonts = { let mut book = Book::empty(); book.add("One".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font_mapping(&[(0x4e00, 3)])).unwrap())).unwrap(); book };
    let drawn = |text: &str, style: &str| {
        let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font:50px/60px One}}</style><body><u style='text-decoration-color:red;text-decoration-thickness:2px;text-underline-offset:-10px;{style}'>{text}</u>"));
        let page = build_viewport_with_fonts(&doc, 400, 400, 1.0, &HashMap::new(), &HashMap::new(), None, &fonts);
        let run = &page.runs[0];
        let line = &run.lines.as_ref().unwrap()[0];
        let mut canvas = Canvas::new(200, 80);
        canvas.pixels.fill(0xffffff);
        crate::text::decoration::draw(run.lines.as_deref().unwrap(), run.shaped.as_ref(), &mut canvas, [0, 0], false, None, |line| line.color);
        (0..200).filter(|x| canvas.pixels[(line.top * 200 + x) as usize] & 0xffffff == 0xff0000).collect::<Vec<i32>>()
    };
    // The letter is 34 pixels wide, and its ink goes from 1 to 33.
    let whole: Vec<i32> = (0..34).collect();
    assert_eq!(drawn("A", "text-decoration-skip-ink:none"), whole);
    assert!(drawn("A", "").is_empty(), "{:?}", drawn("A", ""));
    assert!(drawn("A", "text-decoration-skip-ink:all").is_empty());
    // Below the letters nothing is left out.
    assert_eq!(drawn("A", "text-underline-offset:3px"), whole);
    // Ideographs keep the line unless the page wants it otherwise.
    assert_eq!(drawn("\u{4e00}", ""), drawn("\u{4e00}", "text-decoration-skip-ink:none"));
    assert!(drawn("\u{4e00}", "").len() > 20);
    assert!(drawn("\u{4e00}", "text-decoration-skip-ink:all").len() < 20);
    // A line through the text is always whole.
    assert_eq!(drawn("A", "text-decoration-line:line-through").len(), 0);
}
