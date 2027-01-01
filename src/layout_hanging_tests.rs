//! Hanging signs, with letters that are 12 pixels wide.
use super::*;

/// The paragraph begins 40 pixels in and has 100 pixels for its lines.
fn page(style: &str, body: &str) -> (Document, Layout) {
    let mut doc = crate::html::parse(&format!("<!doctype html><style>body{{margin:0 40px;font:16px/20px serif}}p{{margin:0}}#p{{width:100px;{style}}}</style><body><div id=p>{body}</div>"));
    doc.scripting_enabled = true;
    let layout = build_viewport(&doc, 400, 400, 1.0, &HashMap::new(), &HashMap::new());
    (doc, layout)
}

/// The visible letters of each line from the left, with their distance from
/// the left side of the paragraph.
fn lines(style: &str, body: &str) -> Vec<Vec<(char, i32)>> {
    let layout = page(style, body).1;
    let mut lines: BTreeMap<i32, Vec<(char, i32)>> = BTreeMap::new();
    for run in &layout.runs {
        for (at, character) in run.text.chars().enumerate().filter(|letter| letter.1 == '\u{3000}' || !letter.1.is_whitespace()) {
            lines.entry(run.y).or_default().push((character, run.part(at, at + 1).0 - 40));
        }
    }
    lines.into_values().map(|mut line| { line.sort_by_key(|letter| letter.1); line }).collect()
}

/// Each line as its text and the place where it begins.
fn starts(style: &str, body: &str) -> Vec<(String, i32)> {
    lines(style, body).into_iter().map(|line| (line.iter().map(|letter| letter.0).collect(), line[0].1)).collect()
}

fn owned(lines: &[(&str, i32)]) -> Vec<(String, i32)> { lines.iter().map(|line| (line.0.to_owned(), line.1)).collect() }

const FIRST: &str = "hanging-punctuation:first;";
const LAST: &str = "hanging-punctuation:last;text-align:right;";
const FORCE: &str = "hanging-punctuation:force-end;";
const ALLOW: &str = "hanging-punctuation:allow-end;";

#[test]
fn an_opening_sign_hangs_over_the_start_of_the_first_line() {
    for sign in ["\u{201c}", "\u{2018}", "\u{ab}", "\u{bb}", "\u{201d}", "'", "\"", "(", "[", "\u{300c}", "\u{ff08}", "\u{3000}"] {
        for space in ["normal", "nowrap", "pre", "pre-line", "pre-wrap", "break-spaces"] {
            let found = lines(&format!("{FIRST}white-space:{space}"), &format!("{sign}ab"));
            assert_eq!(found, [[(sign.chars().next().unwrap(), -12), ('a', 0), ('b', 12)]], "{sign} {space}");
        }
        assert_eq!(starts("", &format!("{sign}ab"))[0].1, 0);
    }
    for sign in [")", "\u{300d}", ".", "-", "a"] { assert_eq!(starts(FIRST, &format!("{sign}ab"))[0].1, 0, "{sign}"); }
    // Only one sign does, and only that of the first line.
    assert_eq!(starts(FIRST, "((a"), owned(&[("((a", -12)]));
    assert_eq!(starts(FIRST, "(aaaaaa (bb (c"), owned(&[("(aaaaaa", -12), ("(bb(c", 0)]));
    assert_eq!(starts(FIRST, "<br>(a"), owned(&[("(a", 0)]));
    // The room at the end of the line is larger by the sign.
    assert_eq!(starts(FIRST, "(aaa bbbb"), owned(&[("(aaabbbb", -12)]));
    assert_eq!(starts("", "(aaa bbbb"), owned(&[("(aaa", 0), ("bbbb", 0)]));
}

#[test]
fn an_opening_sign_follows_alignment_and_direction() {
    for (style, x) in [("text-align:center", 26), ("text-align:right", 64), ("text-indent:28px", 16), ("text-indent:28px hanging", -12)] {
        assert_eq!(lines(&format!("{FIRST}{style}"), "(ab")[0], [('(', x), ('a', x + 12), ('b', x + 24)], "{style}");
    }
    // An element of its own shows the place of the sign: it is on the right.
    let hebrew = "<b>\u{201c}</b>\u{5d0}\u{5d1}";
    for (align, x) in [("start", 76), ("left", 0), ("center", 38)] {
        let line = &lines(&format!("{FIRST}direction:rtl;text-align:{align}"), hebrew)[0];
        assert_eq!((line[0].1, line[2]), (x, ('\u{201c}', x + 24)), "{align}");
    }
    assert_eq!(lines(&format!("{FIRST}direction:rtl"), "(ab")[0], [('a', 76), ('b', 88), ('(', 100)]);
    assert_eq!(lines(FIRST, hebrew)[0][0], ('\u{201c}', -12));
    // Text with a direction of its own can begin the line too, unless another
    // direction around it puts it elsewhere.
    assert_eq!(starts(FIRST, "<bdi>(ab</bdi> c"), owned(&[("(abc", -12)]));
    assert_eq!(starts(FIRST, "<span dir=rtl><span dir=ltr>(ab</span> \u{5d0}</span>")[0].1, 0);
    // Beside a float it hangs over the edge of the float.
    assert_eq!(starts(FIRST, "<div style='float:left;width:30px;height:10px'></div>(ab"), owned(&[("(ab", 18)]));
}

#[test]
fn an_opening_sign_belongs_to_the_first_line_of_its_block() {
    assert_eq!(starts(FIRST, "<p>(a</p><p>(b</p>"), owned(&[("(a", -12), ("(b", -12)]));
    assert_eq!(starts(FIRST, "a<p>(b</p>(c"), owned(&[("a", 0), ("(b", -12), ("(c", 0)]));
    assert_eq!(starts(FIRST, " <b> <i>(a</i></b>"), owned(&[("(a", -12)]));
    assert_eq!(starts(FIRST, "<b>(</b>a"), owned(&[("(a", -12)]));
    // Padding and borders keep it inside, margins do not.
    for (style, x) in [("padding-left:5px", 5), ("border-left:3px solid", 3), ("margin-left:5px", -7), ("padding-right:5px", -12)] {
        assert_eq!(starts(FIRST, &format!("<b style='{style}'>(a</b>")), owned(&[("(a", x)]), "{style}");
    }
    assert_eq!(starts(FIRST, "<b style='hanging-punctuation:none'>(a</b>"), owned(&[("(a", 0)]));
    assert_eq!(starts("", "<b style='hanging-punctuation:first'>(a</b>"), owned(&[("(a", -12)]));
    // Preformatted text of a page does not inherit it.
    assert_eq!(starts(FIRST, "<pre style='margin:0'>(a</pre>"), owned(&[("(a", 0)]));
}

#[test]
fn a_closing_sign_hangs_over_the_end_of_the_last_line() {
    for sign in ["\u{201d}", "\u{2019}", "\u{201c}", "'", "\"", ")", "]", "\u{300d}"] {
        for space in ["normal", "nowrap", "pre", "pre-line", "pre-wrap", "break-spaces"] {
            let found = lines(&format!("{LAST}white-space:{space}"), &format!("ab{sign}"));
            assert_eq!(found, [[('a', 76), ('b', 88), (sign.chars().next().unwrap(), 100)]], "{sign} {space}");
        }
    }
    for sign in ["(", ".", "a"] { assert_eq!(starts(LAST, &format!("ab{sign}"))[0].1, 64, "{sign}"); }
    assert_eq!(starts(LAST, "a)<br>b)"), owned(&[("a)", 76), ("b)", 88)]));
    for (space, end) in [("pre", "\n"), ("pre-wrap", "\n"), ("pre-line", "\n"), ("normal", "<br>"), ("normal", " \n ")] {
        assert_eq!(starts(&format!("{LAST}white-space:{space}"), &format!("a)\nb){end}")).last().unwrap().1, if space == "normal" { 52 } else { 88 }, "{space} {end:?}");
    }
    // What follows makes another line the last one.
    assert_eq!(starts(LAST, "a)<p>b)</p>"), owned(&[("a)", 76), ("b)", 88)]));
    assert_eq!(starts(LAST, "<p>a)</p>b)"), owned(&[("a)", 88), ("b)", 88)]));
    assert_eq!(starts(LAST, "a)<br><br>"), owned(&[("a)", 76)]));
    for (style, x) in [("padding-right:5px", 71), ("border-right:3px solid", 73), ("margin-right:5px", 83), ("padding-left:5px", 88)] {
        assert_eq!(starts(LAST, &format!("<b style='{style}'>a)</b>")), owned(&[("a)", x)]), "{style}");
    }
    assert_eq!(starts(LAST, "aaa bbbb)"), owned(&[("aaabbbb)", 4)]));
    assert_eq!(lines(&format!("{LAST}direction:rtl;text-align:left"), "\u{5d0}\u{5d1}<b>\u{201d}</b>")[0][0], ('\u{201d}', -12));
    // At both edges at once, and a lone sign hangs once.
    assert_eq!(starts("hanging-punctuation:first last;text-align:center", "(ab)"), owned(&[("(ab)", 26)]));
    assert_eq!(starts("hanging-punctuation:first last", "\""), owned(&[("\"", -12)]));
}

#[test]
fn stops_and_commas_hang_at_the_end_of_every_line() {
    for sign in ",.\u{60c}\u{6d4}\u{3001}\u{3002}\u{ff0c}\u{ff0e}\u{fe50}\u{fe51}\u{fe52}\u{ff61}\u{ff64}".chars() {
        assert_eq!(starts(&format!("{FORCE}text-align:right;unicode-bidi:bidi-override"), &format!("ab{sign}"))[0].1, 76, "{sign}");
        assert_eq!(starts(&format!("{ALLOW}text-align:right;unicode-bidi:bidi-override"), &format!("ab{sign}"))[0].1, 64, "{sign}");
    }
    for sign in [";", ":", "!", ")"] { assert_eq!(starts(&format!("{FORCE}text-align:right"), &format!("ab{sign}"))[0].1, 64, "{sign}"); }
    // Nine characters fit where eight have room.
    for style in [FORCE, ALLOW] {
        assert_eq!(starts(style, "aa bb cc, a, b."), owned(&[("aabbcc,", 0), ("a,b.", 0)]), "{style}");
        assert_eq!(starts(style, "\u{4e2d}\u{4e2d}\u{4e2d}\u{4e2d}\u{4e2d}\u{4e2d}\u{4e2d}\u{4e2d}\u{3002}\u{4e2d}\u{4e2d}"), owned(&[("\u{4e2d}\u{4e2d}\u{4e2d}\u{4e2d}\u{4e2d}\u{4e2d}\u{4e2d}\u{4e2d}\u{3002}", 0), ("\u{4e2d}\u{4e2d}", 0)]), "{style}");
        assert_eq!(starts(style, "aa bb cc<b>,</b> dd"), owned(&[("aabbcc,", 0), ("dd", 0)]), "{style}");
        assert_eq!(starts(&format!("{style}white-space:pre-wrap"), "aa bb cc, dd"), owned(&[("aabbcc,", 0), ("dd", 0)]), "{style}");
        // Padding behind the sign needs its room.
        assert_eq!(starts(style, "aa bb <b style='padding-right:1px'>cc,</b> d"), owned(&[("aabb", 0), ("cc,d", 0)]), "{style}");
        // Only one sign hangs.
        assert_eq!(starts(style, "aa bb cc.. d"), owned(&[("aabb", 0), ("cc..d", 0)]), "{style}");
    }
    assert_eq!(starts("", "aa bb cc, a, b."), owned(&[("aabb", 0), ("cc,a,", 0), ("b.", 0)]));
    // What does not fit hangs, or all of the sign.
    assert_eq!(starts(&format!("{ALLOW}text-align:right"), "aa bb cc, a."), owned(&[("aabbcc,", 0), ("a.", 76)]));
    assert_eq!(starts(&format!("{FORCE}text-align:right"), "aa bb cc, a."), owned(&[("aabbcc,", 4), ("a.", 88)]));
    // The sign takes part when the line is filled.
    assert_eq!(lines(&format!("{FORCE}text-align:justify"), "aa bb cc, dd")[0], [('a', 0), ('a', 12), ('b', 38), ('b', 50), ('c', 76), ('c', 88), (',', 100)]);
    assert_eq!(lines(&format!("{ALLOW}text-align:justify"), "aa bb c, dddddd")[0], [('a', 0), ('a', 12), ('b', 38), ('b', 50), ('c', 76), (',', 88)]);
}

#[test]
fn hanging_signs_do_not_widen_their_block() {
    let width = |style: &str, body: &str| {
        let (doc, page) = page(style, body);
        let p = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("p")).unwrap();
        page.border_rects[p].as_ref().unwrap().width
    };
    for space in ["normal", "nowrap", "pre", "pre-wrap", "break-spaces"] {
        for body in ["(ab)", "<b>(</b>ab<i>)</i>", "<b>(a</b>b)"] {
            for (value, wanted) in [("none", 48), ("first", 36), ("last", 36), ("first last", 24)] {
                for size in ["max-content", "min-content", "fit-content"] {
                    let style = format!("width:{size};white-space:{space};hanging-punctuation:{value}");
                    assert_eq!((width(&style, body), lines(&style, body).len()), (wanted, 1), "{style} {body}");
                }
            }
        }
        for (value, most, least) in [("none", 36, 36), ("force-end", 24, 24), ("allow-end", 36, if matches!(space, "nowrap" | "pre") { 36 } else { 24 })] {
            for body in ["ab.", "a<b>b.</b>", "ab<b>.</b>"] {
                for (size, wanted) in [("max-content", most), ("min-content", least)] {
                    let style = format!("width:{size};white-space:{space};hanging-punctuation:{value}");
                    assert_eq!((width(&style, body), lines(&style, body).len()), (wanted, 1), "{style} {body}");
                }
            }
        }
    }
    assert_eq!(width(&format!("width:min-content;{FORCE}"), "aa bbb, c"), 36);
    assert_eq!(width(&format!("width:max-content;{FORCE}"), "aa bbb, c"), 108);
    assert_eq!(width(&format!("width:min-content;{FORCE}"), "\u{4e2d}\u{4e2d}\u{3002}\u{4e2d}"), 12);
    assert_eq!(width(&format!("width:max-content;{FORCE}"), "ab,<br>abc"), 36);
    assert_eq!(width("width:max-content;hanging-punctuation:first", "<b style='padding-left:5px'>(a</b>"), 29);
}

#[test]
fn hanging_signs_need_no_scrolling() {
    let scroll = |style: &str, body: &str| {
        let (doc, page) = page(&format!("overflow:auto;{style}"), body);
        let p = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("p")).unwrap();
        page.scroll_widths[p]
    };
    assert_eq!(scroll("white-space:nowrap", "aaaaaaaa,"), Some(108));
    assert_eq!(scroll(&format!("white-space:nowrap;{FORCE}"), "aaaaaaaa,"), Some(100));
    assert_eq!(scroll(&format!("{FORCE}text-align:right"), "aa,"), Some(100));
    assert_eq!(scroll(FIRST, "<p dir=rtl>(\u{5d0}"), Some(100));
}

#[test]
fn letters_keep_their_distances_beside_hanging_signs() {
    for style in ["letter-spacing:4px", "word-spacing:5px", "letter-spacing:-2px;direction:rtl"] {
        let gaps = |value: &str| lines(&format!("width:300px;{style};hanging-punctuation:{value}"), "(ab cd)")[0].windows(2).map(|pair| pair[1].1 - pair[0].1).collect::<Vec<_>>();
        assert_eq!(gaps("first last"), gaps("none"), "{style}");
    }
}
