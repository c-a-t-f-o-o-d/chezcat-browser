use super::*;

/// The upright letters of this font are 100 high at this size.
fn fonts() -> Book {
    let mut book = Book::empty();
    let more = [(0x31, 2), (0x32, 3), (0x33, 2), (0x34, 3), (0x65e5, 3), (0xa0, 1)];
    let font = crate::font::Font::parse(&crate::font::tests::fixture_font_with(&more, Vec::new())).unwrap();
    book.add("Own".into(), 400, false, std::sync::Arc::new(font)).unwrap();
    book
}

fn page(style: &str, body: &str) -> Layout {
    let doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font:100px/100px Own;writing-mode:vertical-rl}}{style}</style><body><div id=t>{body}</div></body>"));
    build_viewport_with_fonts(&doc, 2_000, 2_000, 1.0, &HashMap::new(), &HashMap::new(), None, &fonts())
}

/// The texts of a page, each with its length in its line.
fn texts(style: &str, body: &str) -> Vec<(String, i32)> {
    page(style, body).runs.iter().filter(|run| !run.text.is_empty()).map(|run| (run.text.clone(), length(run))).collect()
}

/// A run that is turned has its length from top to bottom.
fn length(run: &TextRun) -> i32 { if run.quarters % 2 == 1 { run.height() } else { run.width() } }

fn lengths(style: &str, body: &str) -> Vec<i32> { texts(style, body).into_iter().map(|text| text.1).collect() }

#[test]
fn digits_of_a_date_take_one_letter_each() {
    let own = lengths("#t{text-combine-upright:digits 2}", "\u{65e5}12\u{65e5}3\u{65e5}");
    assert_eq!(own.iter().sum::<i32>(), 500);
    // Four digits lie as they do without the property.
    assert_eq!(lengths("#t{text-combine-upright:digits 2}", "1234"), lengths("", "1234"));
    assert_eq!(lengths("#t{text-combine-upright:digits 4}", "1234"), [100]);
    // Other modes have no upright letters to share a room with.
    for mode in ["horizontal-tb", "sideways-rl", "sideways-lr"] {
        let mode = format!("body{{writing-mode:{mode}}}");
        assert_eq!(lengths(&format!("{mode}#t{{text-combine-upright:all}}"), "12"), lengths(&mode, "12"), "{mode}");
    }
}

/// https://www.w3.org/TR/css-writing-modes-4/#text-combine-runs
#[test]
fn a_row_that_an_element_interrupts_does_not_combine() {
    for value in ["digits 4", "all"] {
        let style = format!("i{{text-combine-upright:{value}}}");
        let level = |text: &str| lengths("", text)[0];
        let own = texts(&style, "<i>12<b>34</b></i>");
        assert_eq!(own, [("12".into(), level("12")), ("34".into(), level("34"))], "{value}");
        for body in ["12<i><b>34</b></i>", "12<i><b></b>34</i>", "12<i>34<b></b></i>"] {
            assert_eq!(texts(&style, body), [("12".into(), level("12")), ("34".into(), 100)], "{value} {body}");
        }
        // A box of its own or the end of a line stands between them.
        for between in ["<br>", "<u style='display:inline-block'></u>"] {
            assert_eq!(texts(&style, &format!("<i>12{between}<b>34</b></i>")), [("12".into(), 100), ("34".into(), 100)], "{value} {between}");
        }
    }
    // Only the row at the edge is held.
    assert_eq!(texts("#t{text-combine-upright:digits 2}", "12\u{65e5}1<b>2</b>").iter().map(|text| text.1).sum::<i32>(), 200 + lengths("", "1")[0] + lengths("", "2")[0]);
    assert_eq!(lengths("#t{text-combine-upright:digits 2}", "12\u{65e5}<b>12</b>").iter().sum::<i32>(), 300);
}

/// Comments and scripts divide a text, and the page shows no edge there.
#[test]
fn texts_beside_each_other_share_a_room_like_one_text() {
    let shown = |style: &str, body: &str| texts(style, body).into_iter().map(|(text, length)| (text.replace(' ', ""), length)).collect::<Vec<_>>();
    for (value, bodies) in [
        ("digits 2", &["1|2", "\u{65e5}1|2\u{65e5}", "12|\u{65e5}", "\u{65e5}|1||2|\u{65e5}3|4", "1|2\u{65e5}3|4\u{65e5}5", "1| 2"][..]),
        ("digits 4", &["1|2|3|4", "12|34", "123|4\u{65e5}12|41"][..]),
        ("all", &["1|2", "\u{65e5}|1|2", " 1 | 2 ", "| 1||2|", "1| |2", " | "][..]),
    ] {
        for body in bodies { for space in ["normal", "pre-wrap", "nowrap"] {
            let style = format!("i{{text-combine-upright:{value};white-space:{space}}}");
            for between in ["<!--x-->", "<!--x--><!---->", "<u style='display:none'>3</u>"] {
                let [divided, one] = [between, ""].map(|between| shown(&style, &format!("A<i>{}</i>A", body.replace('|', between))));
                let sum = |texts: &[(String, i32)]| (texts.iter().map(|text| text.0.as_str()).collect::<String>(), texts.iter().map(|text| text.1).sum::<i32>());
                assert_eq!(sum(&divided), sum(&one), "{value} {space} {body}");
            }
        } }
    }
    // They do not if there are too many, or if the row goes on in another
    // element.
    for (value, length, bodies) in [("digits 2", 2, ["1<!---->23", "12<!---->3"]), ("digits 2", 3, ["1<!---->2<!---->3", "1<!---->2<b>3</b>"]),
        ("digits 4", 3, ["12<!---->34<!---->1", "<b>3</b>1<!---->2"]), ("all", 3, ["1<!---->2<b>3</b>", "<b>3</b>1<!---->2"])] {
        for body in bodies {
            let sum = |style: &str| texts(style, &format!("<i>{body}</i>")).iter().map(|text| text.1).sum::<i32>();
            assert_eq!(texts("", &format!("<i>{body}</i>")).len(), length);
            assert_eq!(sum(&format!("i{{text-combine-upright:{value}}}")), sum(""), "{value} {body}");
        }
    }
}

#[test]
fn all_text_of_an_element_is_one_letter_without_the_space_around_it() {
    let style = "i{text-combine-upright:all;letter-spacing:9px;word-spacing:50px}";
    assert_eq!(texts(style, "<i>  A \n o </i>"), [("A o".into(), 100)]);
    for mode in ["pre", "pre-wrap", "pre-line", "nowrap", "break-spaces"] {
        assert_eq!(lengths(&format!("i{{text-combine-upright:all;white-space:{mode}}}"), "<i>A\no V</i>"), [100], "{mode}");
    }
    let long = "A1".repeat(3_000);
    assert_eq!(lengths("i{text-combine-upright:all}", &format!("<i>{long}</i>")), [100]);
    assert_eq!(texts("i{text-combine-upright:all}", "A<i> </i>o").len(), 2);
}

#[test]
fn no_line_divides_a_shared_room() {
    for breaking in ["", "word-break:break-all", "line-break:anywhere", "overflow-wrap:anywhere", "white-space:pre-wrap;overflow-wrap:anywhere", "white-space:break-spaces;word-break:break-all"] {
        for value in ["digits 3", "all"] {
            let style = format!("#t{{height:10px;{breaking}}}i{{text-combine-upright:{value}}}");
            assert_eq!(texts(&style, "<i>123</i>"), [("123".into(), 100)], "{style}");
        }
        // The parts of a number that is too long stay as they are.
        let parts = texts(&format!("#t{{height:10px;text-combine-upright:digits 2;{breaking}}}"), "1212");
        assert_eq!(parts.iter().map(|part| part.0.as_str()).collect::<String>(), "1212");
        for (text, length) in &parts { assert_eq!(*length, lengths("", text)[0], "{breaking} {text}"); }
        assert_eq!(parts.len(), if breaking.is_empty() { 1 } else { 4 }, "{breaking}");
    }
}

#[test]
fn boxes_are_as_long_as_their_combined_text() {
    let length = |style: &str, body: &str| {
        let mut doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0;font:100px/100px Own;writing-mode:vertical-rl}}#t{{float:left;background:red;{style}}}</style><body><div id=t>{body}</div></body>"));
        doc.scripting_enabled = true;
        let page = build_viewport_with_fonts(&doc, 2_000, 2_000, 1.0, &HashMap::new(), &HashMap::new(), None, &fonts());
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).unwrap();
        page.border_rects[node].unwrap().height
    };
    for space in ["normal", "pre", "pre-wrap", "break-spaces"] {
        assert_eq!(length(&format!("white-space:{space};text-combine-upright:digits 2"), "\u{65e5}12\u{65e5}"), 300, "{space}");
        assert_eq!(length(&format!("white-space:{space};text-combine-upright:all"), "A 12"), 100, "{space}");
        assert_eq!(length(&format!("white-space:{space};letter-spacing:10px;text-combine-upright:digits 2"), "\u{65e5}12\u{65e5}"), 320, "{space}");
        for breaking in ["overflow-wrap:anywhere", "word-break:break-all"] {
            assert_eq!(length(&format!("height:min-content;white-space:{space};text-combine-upright:digits 2;{breaking}"), "12"), 100, "{space} {breaking}");
            assert_eq!(length(&format!("height:min-content;white-space:{space};text-combine-upright:digits 2;{breaking}"), "1212"),
                length(&format!("height:min-content;white-space:{space};{breaking}"), "1212"), "{space} {breaking}");
        }
    }
}

#[test]
fn combined_text_is_one_letter_for_the_order_of_a_line() {
    let own = page("i{text-combine-upright:all}#t{direction:rtl}", "\u{5d0}<i>A 1\u{5d0}</i>\u{5d0}");
    let run = own.runs.iter().filter(|run| length(run) == 100 && run.text.contains('A')).count();
    assert_eq!(run, 1);
}

#[test]
fn a_long_row_of_digits_is_as_long_as_without_the_property() {
    for count in [64, 65, 129, 257, 258, 514, 700] {
        let digits = "1".repeat(count);
        let own = texts("#t{white-space:nowrap;text-combine-upright:digits 4}", &digits);
        assert_eq!(own, texts("#t{white-space:nowrap}", &digits), "{count}");
    }
}

#[test]
fn a_place_in_a_shared_room_belongs_to_its_end() {
    let mut style = css::compute(&crate::html::parse("<b style='writing-mode:vertical-rl;text-combine-upright:digits 3'>"), &HashMap::new()).pop().unwrap();
    let characters: Vec<char> = "a123b1234 12\u{fff0}3".chars().collect();
    let ends: Vec<usize> = (0..=characters.len()).map(|at| after(&characters, at, &style)).collect();
    assert_eq!(ends, [0, 1, 4, 4, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]);
    style.writing.combine = Combine::None;
    assert_eq!(after(&characters, 2, &style), 2);
}

#[test]
fn many_combined_texts_take_linear_time() {
    let start = std::time::Instant::now();
    let body = "<b>12</b>\u{65e5}<i>1</i><i>2</i>".repeat(4_000);
    page("#t{text-combine-upright:digits 2}", &body);
    for value in ["digits 2", "digits 4", "all"] { for body in ["1<!---->2\u{65e5}", "1<!---->"] {
        page(&format!("#t{{text-combine-upright:{value}}}"), &body.repeat(6_000));
    } }
    for space in ["normal", "pre-wrap"] { page(&format!("#t{{float:left;height:min-content;white-space:{space};text-combine-upright:digits 2;overflow-wrap:anywhere}}"), &"1".repeat(20_000)); }
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}
