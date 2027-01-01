//! Marks at letters that are 12 pixels wide and 14 high at a size of 16
//! pixels, with 4 more below the baseline. A mark is as large as a letter of 8
//! pixels: 6 wide, and 7 and 2 high.
use super::*;

fn zoomed(style: &str, body: &str, zoom: f32) -> Layout {
    let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font:16px/20px serif;color:#102030}}p{{margin:0}}{style}</style><body>{body}"));
    build_viewport(&doc, 400, 400, zoom, &HashMap::new(), &HashMap::new())
}
fn page(style: &str, body: &str) -> Layout { zoomed(style, body, 1.0) }

/// A page whose letters come from a font, at a size of 40 pixels.
fn with_font(body: &str) -> Layout {
    let mut fonts = Book::empty();
    let more = [(0x2e, 3), (0x31, 2), (0x32, 3), (0x33, 2), (0x34, 3), (0x35, 2), (0x61, 2), (0x62, 3), (0x5d0, 2), (0x5d1, 3), (0x5d2, 2)];
    let font = crate::font::Font::parse(&crate::font::tests::fixture_font_with(&more, Vec::new())).unwrap();
    fonts.add("Own".into(), 400, false, std::sync::Arc::new(font)).unwrap();
    let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font:40px Own}}</style><body>{body}"));
    build_viewport_with_fonts(&doc, 2_000, 2_000, 1.0, &HashMap::new(), &HashMap::new(), None, &fonts)
}

/// Each text with its marks: the upper side of their room, and their middles.
fn marks(page: &ViewportLayout) -> Vec<(String, Option<(i32, Vec<i32>)>)> {
    page.runs.iter().filter(|run| !run.text.trim().is_empty())
        .map(|run| (run.text.trim().to_owned(), run.marks.as_ref().map(|marks| (marks.top, marks.middles.to_vec())))).collect()
}
fn only(page: &ViewportLayout) -> (i32, Vec<i32>) {
    let found: Vec<_> = marks(page).into_iter().filter_map(|text| text.1).collect();
    assert_eq!(found.len(), 1);
    found.into_iter().next().unwrap()
}

#[test]
fn marks_stand_over_or_under_the_middle_of_each_character() {
    // Of the 9 pixels that they need, one is free over the text and one under
    // it. As with annotations, both make room, so the line grows by 7.
    let over = page("", "<p style='text-emphasis:\"x\"'>ab<p>c");
    assert_eq!((only(&over), over.runs[0].y, over.runs[1].y), ((-9, vec![6, 18]), 8, 28));
    let under = page("", "<p style='text-emphasis:\"x\";text-emphasis-position:under'>ab<p>c");
    assert_eq!((only(&under), under.runs[0].y, under.runs[1].y), ((18, vec![6, 18]), 1, 28));
    // Lines with enough room between them stay as they are.
    let high = page("p{line-height:40px}", "<p style='text-emphasis:dot'>ab<p>c");
    assert_eq!((only(&high), high.runs[0].y, high.runs[1].y), ((-9, vec![6, 18]), 11, 51));
    // Letters of twice the size have marks of twice the size.
    assert_eq!(only(&page("", "<p style='font-size:32px;text-emphasis:dot'>ab")), (-18, vec![12, 36]));
    assert_eq!(only(&zoomed("", "<p style='text-emphasis:dot'>ab", 2.0)), (-18, vec![12, 36]));
}

#[test]
fn some_characters_have_no_mark() {
    for (text, expected) in [("a", true), ("1", true), ("\u{6f22}", true), ("+", true), ("$", true), ("\u{2030}", true), ("&", true), ("#", true), ("@", true), ("\u{ff05}", true), ("\u{303d}", true), ("\u{1f600}", true),
        ("e\u{301}", true), (" \u{301}", true), ("\u{a0}\u{308}", true),
        (" ", false), ("\u{a0}", false), ("\u{3000}", false), (".", false), ("\u{3001}", false), ("\u{ff01}", false), ("(", false), ("-", false), ("\u{2026}", false), ("*", false), ("\u{ad}", false), ("\u{200d}", false), ("\u{7}", false), ("\u{378}", false), ("\u{301}", false), ("", false)] {
        assert_eq!(marked(&text.chars().collect::<Vec<_>>()), expected, "{text:?}");
    }
    let split: Vec<_> = marks(&page("", "<p style='text-emphasis:dot'>a, b!")).into_iter().map(|text| (text.0, text.1.unwrap().1)).collect();
    assert_eq!(split, [("a,".to_owned(), vec![6]), ("b!".to_owned(), vec![6])]);
    // A letter with its signs has one.
    assert_eq!(only(&page("", "<p style='text-emphasis:dot'>e\u{301}x")).1.len(), 2);
}

#[test]
fn only_the_first_character_of_a_text_is_a_mark() {
    for (mark, expected) in [("dot", "\u{2022}"), ("open dot", "\u{25e6}"), ("circle", "\u{25cf}"), ("open circle", "\u{25cb}"), ("double-circle", "\u{25c9}"), ("open double-circle", "\u{25ce}"), ("triangle", "\u{25b2}"), ("open triangle", "\u{25b3}"),
        ("sesame", "\u{fe45}"), ("open sesame", "\u{fe46}"), ("filled", "\u{25cf}"), ("open", "\u{25cb}"), ("\"xyz\"", "x"), ("\"e\u{301}f\"", "e\u{301}")] {
        let page = page("", &format!("<p style='text-emphasis:{mark}'>a"));
        assert_eq!(page.runs[0].marks.as_ref().unwrap().shape.pictures(), expected, "{mark}");
    }
    let down = page("", "<p style='writing-mode:vertical-rl;text-emphasis:open'>a");
    assert_eq!(down.runs[0].marks.as_ref().unwrap().shape.pictures(), "\u{fe46}");
    for none in ["none", "\"\"", "dot transparent"] { assert!(page("", &format!("<p style='text-emphasis:{none}'>a")).runs[0].marks.is_none(), "{none}"); }
}

#[test]
fn marks_stand_outside_of_annotations() {
    let found = page("", "<p style='text-emphasis:dot'><ruby>ab<rt>c</rt></ruby>d");
    let texts = marks(&found);
    assert_eq!(texts.iter().map(|text| (text.0.as_str(), text.1.is_some())).collect::<Vec<_>>(), [("ab", true), ("c", false), ("d", true)]);
    let run = |text: &str| found.runs.iter().find(|run| run.text == text).unwrap();
    // The annotation takes 9 pixels, and its text has the marks over it.
    let top = |text: &str| run(text).marks.as_ref().unwrap().top;
    assert_eq!((top("ab"), top("d")), (-18, -9));
    assert!(run("ab").y + top("ab") + 9 <= run("c").y + 1);
    // On the other side they stand at the text.
    assert_eq!(marks(&page("", "<p style='text-emphasis:dot;text-emphasis-position:under'><ruby>ab<rt>c</rt></ruby>"))[0].1.as_ref().unwrap().0, 18);
    // An annotation can ask for its own marks.
    let own = page("", "<p style='text-emphasis:dot'><ruby>ab<rt style='text-emphasis:dot'>c</rt></ruby>");
    assert!(own.runs.iter().all(|run| run.marks.is_some()));
}

#[test]
fn raised_text_takes_its_marks_along_and_lines_make_room_for_them() {
    let found = page("", "<p>a<span style='vertical-align:10px;text-emphasis:dot'>b</span><p>c");
    assert_eq!(only(&found), (-9, vec![6]));
    let [first, raised, next] = [0, 1, 2].map(|at| found.runs[at].y);
    assert_eq!((first - raised, raised - 9), (10, -1));
    assert_eq!(next, first + 14 + 5 + 1);
}

#[test]
fn room_between_letters_does_not_move_marks_away() {
    let spaced = page("", "<p style='text-emphasis:dot;letter-spacing:8px'>abc");
    assert_eq!(only(&spaced).1, [6, 26, 46]);
    // Lines that are filled give their room to spaces and ideographs.
    let filled = page("p{width:100px;text-align:justify;text-emphasis:dot}", "<p>ab cd efgh");
    let first = marks(&filled).into_iter().filter_map(|text| text.1).collect::<Vec<_>>();
    assert_eq!(filled.runs[0].x + first[0].1[0], 6);
    let line: Vec<i32> = filled.runs.iter().filter(|run| run.y == filled.runs[0].y).flat_map(|run| run.marks.iter().flat_map(|marks| marks.middles.iter()).map(|middle| run.x + middle)).collect();
    assert_eq!((line.len(), *line.last().unwrap()), (4, 94));
    let eastern = page("p{width:80px;text-align:justify;text-justify:inter-character;text-emphasis:dot}", "<p>\u{6f22}\u{5b57}\u{6f22}\u{5b57}\u{6f22}\u{5b57}\u{6f22}");
    let run = &eastern.runs[0];
    let count = run.text.chars().count();
    assert_eq!(run.marks.as_ref().unwrap().middles.last(), Some(&(80 - 6)));
    assert_eq!(run.marks.as_ref().unwrap().middles.len(), count);
}

#[test]
fn marks_follow_the_order_of_letters_from_right_to_left() {
    let found = with_font("<p dir=rtl style='text-emphasis:dot'>\u{5d0}.\u{5d1}\u{5d2}");
    let run = &found.runs[0];
    let middles = run.marks.as_ref().unwrap().middles.to_vec();
    assert_eq!(middles.len(), 3);
    // Kerning moves places between letters by up to 3 pixels, and no mark.
    for (middle, at) in middles.iter().zip([0, 2, 3]) {
        let sides = [run.character_x(at), run.character_x(at + 1)];
        assert!(sides[1] < sides[0] && (2 * middle - sides[0] - sides[1]).abs() <= 4, "{middle} {sides:?}");
    }
}

#[test]
fn first_lines_and_first_letters_have_marks_of_their_own() {
    let found = page("p{width:60px}p::first-line{text-emphasis:dot}", "<p>abcd efgh");
    assert_eq!(marks(&found).into_iter().map(|text| (text.0, text.1.is_some())).collect::<Vec<_>>(), [("abcd".to_owned(), true), ("efgh".to_owned(), false)]);
    let found = page("p::first-letter{text-emphasis:'x' red}", "<p>abcd");
    assert_eq!(marks(&found), [("a".to_owned(), Some((-9, vec![6]))), ("bcd".to_owned(), None)]);
    assert_eq!(found.runs[0].marks.as_ref().unwrap().color, 0xffff_0000);
}

#[test]
fn text_that_runs_down_has_its_marks_on_the_side_that_it_asks_for() {
    for mode in ["vertical-rl", "vertical-lr"] {
        for (position, right) in [("over", true), ("under right", true), ("over left", false), ("under left", false)] {
            let found = page("", &format!("<p style='writing-mode:{mode};text-emphasis:dot;text-emphasis-position:{position}'>ab"));
            let run = &found.runs[0];
            let marks = run.marks.as_ref().unwrap();
            let room = run.quarters_at(run.y).out(crate::paint::ClipRect::new(run.x, run.y + marks.top, run.length(), marks.shape.height()));
            let text = run.area(0, 2);
            assert!(if right { room.left >= text.right - 1 } else { room.right <= text.left + 1 }, "{mode} {position} {room:?} {text:?}");
            // The line has room for them, but for the pixel that it had before.
            assert!(room.left >= -1, "{mode} {position} {room:?}");
        }
    }
    // Lines that only lie have the sides of other lines.
    let lying = page("", "<p style='writing-mode:sideways-rl;text-emphasis:dot;text-emphasis-position:under right'>ab");
    assert!(only(&lying).0 > 0);
}

#[test]
fn digits_that_share_a_room_have_one_mark() {
    let found = with_font("<p style='writing-mode:vertical-rl;text-emphasis:dot;text-combine-upright:digits 2'>a12b345");
    let all: usize = found.runs.iter().map(|run| run.marks.as_ref().unwrap().middles.len()).sum();
    assert_eq!(all, 1 + 1 + 1 + 3);
    let whole = with_font("<p style='writing-mode:vertical-rl;text-emphasis:dot'>a<span style='text-combine-upright:all'>(1)</span>");
    let all: usize = whole.runs.iter().map(|run| run.marks.as_ref().unwrap().middles.len()).sum();
    assert_eq!(all, 2);
}

#[test]
fn links_lend_their_color_to_marks_without_one() {
    let found = page("", "<p style='text-emphasis:dot'><a href=x>a</a><p style='text-emphasis:dot red'><a href=x>b</a>");
    let own: Vec<_> = found.runs.iter().map(|run| { let marks = run.marks.as_ref().unwrap(); (marks.linked, marks.color) }).collect();
    assert_eq!(own, [(true, 0xff00_0000 | found.runs[0].color), (false, 0xffff_0000)]);
}

#[test]
fn mixed_pages_change_nothing_but_the_height_of_their_lines() {
    let mut state = 5u32;
    let mut next = |most: u32| { state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345); (state >> 16) % most };
    let mut count = 0;
    for round in 0..600 {
        let mut body = String::new();
        let mut open: Vec<&str> = Vec::new();
        for _ in 0..30 {
            match next(14) {
                0 => { body.push_str("<u>"); open.push("</u>"); }
                1 => { body.push_str("<em style='MARK:open circle red'>"); open.push("</em>"); }
                2 => { body.push_str("<span style='MARK-position:under left;padding:0 3px'>"); open.push("</span>"); }
                3 => { body.push_str("<sup>"); open.push("</sup>"); }
                4 => { body.push_str("<b style=display:inline-block;width:50px>"); open.push("</b>"); }
                5 => { body.push_str("<i style=float:left>"); open.push("</i>"); }
                6 => body.push_str("<ruby>\u{6f22}<rt>\u{304b}<u>\u{3093}</u></rt></ruby>"),
                7 => { body.push_str("<div style='white-space:pre-wrap'>"); open.push("</div>"); }
                8 => { body.push_str("<span style='font-size:32px;MARK:\"x\"'>"); open.push("</span>"); }
                9 => body.push_str("<img width=9 height=9>"),
                10 => body.push_str(" \u{5d0}\u{5d1}\u{5d2} "),
                11 | 12 => if let Some(end) = open.pop() { body.push_str(end); },
                _ => body.push_str(["one two, three", "  ", "x", "four\n five "][next(4) as usize]),
            }
        }
        while let Some(end) = open.pop() { body.push_str(end); }
        let style = ["", "section{writing-mode:vertical-rl;height:150px}", "section{width:90px}section::first-line{MARK:dot}", "section{width:90px;text-align:justify}section::first-letter{MARK:dot}"][round % 4];
        let text = format!("<!doctype html><style>section{{MARK:sesame}}{style}</style><body><section>{body}</section>");
        let [with, without] = ["text-emphasis", "no-emphasis"].map(|name| layout(&crate::html::parse(&text.replace("MARK", name)), 300));
        let lines = |page: &Layout| page.runs.iter().map(|run| (run.text.clone(), run.length())).collect::<Vec<_>>();
        // Floats can have another place beside lines of another height.
        if !body.contains("float") { assert_eq!(lines(&with), lines(&without), "{text}"); }
        let annotations: usize = with.runs.iter().filter(|run| run.marks.is_none() && run.text.chars().any(|character| character.is_alphanumeric())).map(|run| run.text.chars().count()).sum();
        assert_eq!(annotations, 2 * body.matches("<ruby>").count(), "{text}");
        for run in &with.runs {
            let Some(marks) = &run.marks else { continue };
            assert_eq!(marks.middles.len(), run.text.chars().filter(|character| character.is_alphanumeric()).count(), "{text}");
            assert!(marks.top + marks.shape.height() <= 0 || marks.top >= run.thickness(), "{} {text}", marks.top);
            assert!(marks.middles.iter().all(|&middle| middle > 0 && middle < run.length()), "{text}");
            count += marks.middles.len();
        }
        assert!(without.runs.iter().all(|run| run.marks.is_none()));
    }
    assert!(count > 10_000, "{count}");
}

#[test]
fn extreme_values_are_taken() {
    for style in ["font-size:10000px;text-emphasis:dot", "font-size:0;text-emphasis:dot", "line-height:0;text-emphasis:dot", "letter-spacing:-50px;text-emphasis:dot", "text-emphasis:\"\u{200d}\"", "text-emphasis:\" \"", "vertical-align:9999999px;text-emphasis:dot"] {
        let found = page("", &format!("<p><span style='{style}'>ab \u{6f22}</span>"));
        let mut canvas = crate::paint::Canvas::new(50, 50);
        for run in &found.runs { if let Some(marks) = &run.marks { let _ = marks.bounds(); marks.draw(&mut canvas, [run.x, run.y], marks.color); } }
    }
}
