use super::*;
use crate::html::NodeKind;
use std::collections::HashMap;

fn style(sheet: &str, body: &str) -> Style {
    let doc = crate::html::parse(&format!("<!doctype html><style>{sheet}</style>{body}"));
    let node = (0..doc.nodes.len()).rev().find(|&node| matches!(&doc.nodes[node].kind, NodeKind::Element { .. })).unwrap();
    Style::clone(&compute(&doc, &HashMap::new())[node])
}
fn shown(name: &str, sheet: &str, body: &str) -> String {
    let style = style(sheet, body);
    text(name, style.emphasis.as_deref(), style.color)
}
fn own(name: &str, value: &str) -> String { shown(name, &format!("b{{color:#010203;{name}:{value}}}"), "<b></b>") }

#[test]
fn computed_values_have_one_form() {
    for (name, value, expected) in [
        (STYLE, "none", "none"), (STYLE, "DOT", "dot"), (STYLE, "filled dot", "dot"), (STYLE, "sesame open", "open sesame"), (STYLE, "filled", "circle"), (STYLE, "open", "open circle"), (STYLE, "double-circle filled", "double-circle"), (STYLE, "triangle", "triangle"),
        (STYLE, "'Ab'", "\"Ab\""), (STYLE, "\"a\\\"b\"", "\"a\\\"b\""), (STYLE, "'\\41 b c'", "\"Ab c\""), (STYLE, "''", "\"\""), (STYLE, "'\\a'", "\"\\a \""),
        (COLOR, "currentcolor", "rgb(1, 2, 3)"), (COLOR, "rgb(255 0 0 / 50%)", "rgba(255, 0, 0, 0.5)"), (COLOR, "RED", "rgb(255, 0, 0)"),
        (POSITION, "over", "over"), (POSITION, "right under", "under"), (POSITION, "over right", "over"), (POSITION, "LEFT over", "over left"), (POSITION, "under left", "under left"),
        (WHOLE, "red dot open", "open dot rgb(255, 0, 0)"), (WHOLE, "filled sesame rgb(0 0 0 / 50%)", "sesame rgba(0, 0, 0, 0.5)"), (WHOLE, "'X' blue", "\"X\" rgb(0, 0, 255)"), (WHOLE, "blue'X'", "\"X\" rgb(0, 0, 255)"),
        (WHOLE, "red", "rgb(255, 0, 0)"), (WHOLE, "none", "none"), (WHOLE, "none red", "rgb(255, 0, 0)"), (WHOLE, "circle", "circle"),
    ] { assert_eq!(own(name, value), expected, "{name}: {value}"); }
    // The lines of the element choose the figure, and its children keep it.
    assert_eq!(shown(STYLE, "i{writing-mode:vertical-rl;text-emphasis:open}b{writing-mode:horizontal-tb}", "<i><b></b></i>"), "open sesame");
    assert_eq!(shown(STYLE, "b{writing-mode:sideways-rl;text-emphasis:filled}", "<b></b>"), "circle");
}

#[test]
fn wrong_values_leave_what_was_there() {
    for (name, value) in [(STYLE, ""), (STYLE, "dot dot"), (STYLE, "open filled"), (STYLE, "none dot"), (STYLE, "dot circle"), (STYLE, "'a' dot"), (STYLE, "'a' 'b'"), (STYLE, "'a"), (STYLE, "square"), (STYLE, "red"),
        (COLOR, "dot"), (COLOR, "red blue"), (POSITION, "left"), (POSITION, "over under"), (POSITION, "over left right"), (POSITION, "over over"), (POSITION, "auto"),
        (WHOLE, "open red dot"), (WHOLE, "red blue"), (WHOLE, "dot over"), (WHOLE, "none none"), (WHOLE, "red dot blue"), (WHOLE, "")] {
        assert!(!valid(name, value), "{name}: {value}");
        assert!(!supports::declaration(name, value), "{name}: {value}");
    }
    assert_eq!(shown(WHOLE, "b{text-emphasis:dot red;text-emphasis:open red dot;text-emphasis-style:square}", "<b></b>"), "dot rgb(255, 0, 0)");
}

#[test]
fn elements_inherit_marks_and_their_side() {
    let parent = "i{color:red;text-emphasis:dot;text-emphasis-position:under left}";
    assert_eq!(shown(WHOLE, &format!("{parent}b{{color:blue}}"), "<i><b></b></i>"), "dot");
    assert_eq!(shown(COLOR, &format!("{parent}b{{color:blue}}"), "<i><b></b></i>"), "rgb(0, 0, 255)");
    // The shorthand does not touch the side.
    assert_eq!(shown(POSITION, &format!("{parent}b{{text-emphasis:none}}"), "<i><b></b></i>"), "under left");
    for (value, expected) in [("inherit", "dot"), ("unset", "dot"), ("initial", "none"), ("var(--none)", "dot"), ("var(--a)", "\"Q\"")] {
        assert_eq!(shown(STYLE, &format!("{parent}b{{--a:'Q';text-emphasis-style:circle;text-emphasis-style:{value}}}"), "<i><b></b></i>"), expected, "{value}");
    }
    assert_eq!(shown(WHOLE, &format!("{parent}b{{--a:'Q';text-emphasis:var(--a) lime}}"), "<i><b></b></i>"), "\"Q\" rgb(0, 255, 0)");
}

#[test]
fn annotations_have_no_marks_and_languages_have_their_side() {
    assert_eq!(shown(STYLE, "ruby{text-emphasis:dot}", "<ruby><rt></rt></ruby>"), "none");
    assert_eq!(shown(STYLE, "ruby{text-emphasis:dot}", "<ruby><rb></rb></ruby>"), "dot");
    for (body, side) in [("<b lang=zh></b>", "under"), ("<b lang=zh-TW></b>", "under"), ("<b lang=ja></b>", "over"), ("<i lang=ZH><b></b></i>", "under"), ("<b lang=zhx></b>", "over")] { assert_eq!(shown(POSITION, "", body), side, "{body}"); }
    assert_eq!(shown(POSITION, "b{text-emphasis-position:over left}", "<b lang=zh></b>"), "over left");
    // Japanese inside of Chinese text has the side of its own.
    assert_eq!(shown(POSITION, "", "<i lang=zh><b lang=ja></b></i>"), "over");
}
