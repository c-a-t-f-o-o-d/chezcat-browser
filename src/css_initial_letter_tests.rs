use super::*;

fn read(css: &str, body: &str) -> Vec<(String, InitialLetter)> {
    let doc = crate::html::parse(&format!("<!doctype html><style>{css}</style>{body}"));
    let styles = compute(&doc, &HashMap::new());
    (0..doc.nodes.len()).filter_map(|node| Some((doc.attr(node, "id")?.to_string(), styles[node].initial.clone()))).collect()
}

#[test]
fn letters_have_a_size_and_a_depth() {
    for (value, size, sink) in [("3", 3., 3), ("3 3", 3., 3), ("3 drop", 3., 3), ("drop 3", 3., 3), ("3 2", 3., 2), ("3 1", 3., 1), ("3 raise", 3., 1), ("raise 3", 3., 1), ("2.51 3", 2.51, 3), ("2.51", 2.51, 2),
        ("1.9 drop", 1.9, 1), ("1", 1., 1), ("calc(1 + 2)", 3., 3), ("calc(.2)", 1., 1), ("2 calc(1.5)", 2., 2), ("2 calc(-4)", 2., 1), ("2 +4", 2., 4), ("3 99999999999", 3., i32::MAX)] {
        let found = read(&format!("#a{{initial-letter:{value}}}"), "<p id=a>x<i id=b>y</i></p>");
        assert_eq!(found[0].1.lines, Some(Lines { size, sink }), "{value}");
        assert_eq!(found[1].1.lines, None, "{value}");
    }
    for value in ["normal", "0", "0.99", "3 0", "3 1.5", "drop", "3 drop 2", "3em", "3, 2"] {
        assert_eq!(read(&format!("#a{{initial-letter:{value}}}"), "<p id=a>x")[0].1.lines, None, "{value}");
    }
}

#[test]
fn points_follow_the_language_that_an_attribute_names() {
    use Points::*;
    for (language, points) in [("zh", Ideographic), ("ja-JP", Ideographic), ("KO", Ideographic), ("ii", Ideographic), ("hi", Hanging), ("kok-IN", Hanging), ("sa", Hanging), ("en", Alphabetic), ("", Alphabetic), ("zhx", Alphabetic),
        ("ja-Latn", Alphabetic), ("zh-Latn-pinyin", Alphabetic), ("sd-Cyrl", Alphabetic), ("en-Hani", Ideographic), ("sa-Hant-TW", Ideographic), ("ja-x-latn", Ideographic)] {
        let found = read("", &format!("<p id=a lang='{language}'><b id=b>x</b></p>"));
        assert_eq!(found.iter().map(|entry| entry.1.points()).collect::<Vec<_>>(), [points; 2], "{language}");
    }
    // A rule of the page counts more, and an inner language more than that.
    let found = read("p{initial-letter-align:border-box leading}", "<p id=a lang=ja>x<b id=b>y</b><i id=c lang=hi>z</i></p>");
    assert_eq!(found.iter().map(|entry| (entry.1.border, entry.1.points())).collect::<Vec<_>>(), [(true, Leading), (true, Leading), (false, Hanging)]);
}

#[test]
fn lengths_for_the_shape_are_computed_where_they_are_set() {
    let found = read("#a{font-size:20px;initial-letter-wrap:-.5em}#b{font-size:40px}#c{initial-letter-wrap:calc(50% - 1em)}", "<p id=a>x<b id=b>y</b><i id=c>z</i></p>");
    assert_eq!(found[0].1.wrap, Wrap::Length(Length::Px(-10.)));
    assert_eq!(found[1].1.wrap, found[0].1.wrap);
    assert_eq!(found[2].1.text("initial-letter-wrap").unwrap(), "calc(50% - 20px)");
}

#[test]
fn punctuation_around_a_letter_has_rules_of_its_own() {
    let letters = |css: &str, body: &str| {
        let doc = crate::html::parse(&format!("<!doctype html><style>{css}</style>{body}"));
        compute_with_environment_and_properties(&doc, &HashMap::new(), None, None).computed_properties.first_letters().to_vec()
    };
    let found = letters("p::first-letter{color:#010203;font-size:20px}p::first-letter::prefix{color:#040506;font-size:2em}p::First-Letter/**/::/**/SUFFIX {font-weight:700}", "<p>\u{201c}\u{2018}Who?\u{201d} he said</p><p>\u{201c}A,\u{201d} b</p><p>plain</p>");
    assert_eq!(found.iter().map(|letter| letter.parts.iter().map(|part| part.as_ref().map(|part| part.range.clone())).collect::<Vec<_>>()).collect::<Vec<_>>(),
        [vec![Some(0..2), None], vec![Some(0..1), Some(2..4)], vec![None, None]]);
    let [Some(prefix), Some(suffix)] = &found[1].parts else { panic!() };
    assert_eq!((prefix.boxes[0].color, prefix.boxes[0].font_size, prefix.boxes[0].font_weight), (0x040506, 40., 400));
    assert_eq!((suffix.boxes[0].color, suffix.boxes[0].font_size, suffix.boxes[0].font_weight), (0x010203, 20., 700));
    // The parts of outer blocks are around those of inner ones, and all of
    // them are inside of both letters. Rules for a part alone are enough.
    let found = letters("div::first-letter::prefix{color:#010101}p::first-letter{color:#020202}p:first-letter::prefix{font-size:30px}", "<div><p>(a) b</p></div>");
    assert_eq!((found.len(), found[0].boxes.len(), found[0].range.clone()), (1, 2, 0..3));
    let Some(prefix) = &found[0].parts[0] else { panic!() };
    assert_eq!(prefix.boxes.iter().map(|style| (style.color, style.font_size)).collect::<Vec<_>>(), [(0x010101, 16.), (0x010101, 30.)]);
    assert!(found[0].parts[1].is_none());
    // A part belongs to a first letter alone.
    for selector in ["p::prefix", "p::first-line::prefix", "p::first-letter::before", "p::first-letter::prefix::suffix", "p::first-letter ::prefix", "p::first-letter:prefix", "p::first-letter::postfix"] {
        assert!(!supports::rule(&format!("selector({selector})")), "{selector}");
        assert!(letters(&format!("{selector}{{color:red}}"), "<p>(a)</p>").is_empty(), "{selector}");
    }
    for selector in ["p::first-letter::prefix", "p:first-letter::suffix", "p::first-letter::suffix "] { assert!(supports::rule(&format!("selector({selector})")), "{selector}"); }
}

#[test]
fn only_initial_letters_take_sizes() {
    let doc = crate::html::parse("<!doctype html><style>p::first-letter{width:50px;min-height:9px;box-sizing:border-box}#a::first-letter{initial-letter:2}</style><p id=a>x</p><p>y</p>");
    let found = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None).computed_properties.first_letters().to_vec();
    let sizes = |at: usize| { let style = &found[at].boxes[0]; (style.width.clone(), style.min_height.clone(), style.border_box) };
    assert_eq!(sizes(0), (Length::Px(50.), Length::Px(9.), true));
    assert_eq!(sizes(1), (Style::default().width, Style::default().min_height, false));
}
