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
    text(name, (style.decoration.as_deref(), &style.underlining), style.color).unwrap()
}
fn own(name: &str, value: &str) -> String { shown(name, &format!("b{{color:#010203;font-size:20px;{name}:{value}}}"), "<b></b>") }

#[test]
fn computed_values_have_one_form() {
    for (name, value, expected) in [
        (LINE, "line-through overline underline", "underline overline line-through"), (LINE, "NONE", "none"), (LINE, "blink", "blink"), (LINE, "spelling-error", "spelling-error"), (LINE, "grammar-error", "grammar-error"),
        (STYLE, "wavy", "wavy"), (STYLE, "solid", "solid"), (COLOR, "currentcolor", "rgb(1, 2, 3)"), (COLOR, "red", "rgb(255, 0, 0)"), (COLOR, "rgb(255 0 0 / 50%)", "rgba(255, 0, 0, 0.5)"), (COLOR, "transparent", "rgba(0, 0, 0, 0)"),
        (THICKNESS, "auto", "auto"), (THICKNESS, "from-font", "from-font"), (THICKNESS, "2px", "2px"), (THICKNESS, ".5em", "10px"), (THICKNESS, "10%", "10%"), (THICKNESS, "calc(1em + 10%)", "calc(10% + 20px)"),
        (POSITION, "auto", "auto"), (POSITION, "right under", "under right"), (POSITION, "left", "left"), (POSITION, "from-font left", "from-font left"), (POSITION, "under", "under"),
        (OFFSET, "auto", "auto"), (OFFSET, "-1px", "-1px"), (OFFSET, "1em", "20px"), (OFFSET, "25%", "25%"), (INK, "none", "none"), (INK, "all", "all"), (INK, "auto", "auto"),
        ("text-decoration", "red wavy underline 2px", "underline 2px wavy rgb(255, 0, 0)"), ("text-decoration", "none", "none"), ("text-decoration", "solid auto underline", "underline"), ("text-decoration", "dotted", "dotted"),
    ] { assert_eq!(own(name, value), expected, "{name}: {value}"); }
}

#[test]
fn wrong_values_leave_what_was_there() {
    for (name, value) in [(LINE, "underline underline"), (LINE, "none overline"), (LINE, "spelling-error grammar-error"), (LINE, "underline spelling-error"), (LINE, "red"), (LINE, ""), (STYLE, "solid wavy"), (STYLE, "groove"), (COLOR, "auto"), (COLOR, "red blue"),
        (THICKNESS, "1"), (THICKNESS, "none"), (THICKNESS, "1px 2px"), (POSITION, "auto left"), (POSITION, "left auto"), (POSITION, "left right"), (POSITION, "under from-font"), (POSITION, "over"), (OFFSET, "1"), (OFFSET, "from-font"), (INK, "objects"),
        ("text-decoration", "underline red overline"), ("text-decoration", "solid solid"), ("text-decoration", "auto from-font"), ("text-decoration", "1px 2px")] {
        assert!(!valid(name, value), "{name}: {value}");
        assert!(!crate::css::supports::declaration(name, value), "{name}: {value}");
    }
}

#[test]
fn elements_inherit_the_place_of_a_line_and_not_the_line() {
    let parent = "i{text-decoration:underline wavy red 3px;text-underline-position:under;text-underline-offset:2em;text-decoration-skip-ink:none;font-size:10px}";
    let child = style(parent, "<i><b></b></i>");
    assert!(child.decoration.is_none());
    assert_eq!(child.underlining, Underlining { near: Near::Under, side: None, offset: Some(Length::Px(20.)), ink: SkipInk::None });
    for (name, expected) in [(LINE, "underline"), (STYLE, "wavy"), (COLOR, "rgb(255, 0, 0)"), (THICKNESS, "3px"), ("text-decoration", "underline 3px wavy rgb(255, 0, 0)")] {
        assert_eq!(shown(name, &format!("{parent}b{{{name}:inherit}}"), "<i><b></b></i>"), expected);
        assert_ne!(shown(name, &format!("{parent}b{{{name}:unset}}"), "<i><b></b></i>"), expected);
    }
    for (name, expected) in [(POSITION, "auto"), (OFFSET, "auto"), (INK, "auto")] {
        assert_eq!(shown(name, &format!("{parent}b{{{name}:initial}}"), "<i><b></b></i>"), expected);
        assert_ne!(shown(name, &format!("{parent}b{{{name}:unset}}"), "<i><b></b></i>"), expected);
    }
}

#[test]
fn parts_and_the_shorthand_follow_the_order_of_the_rules() {
    assert_eq!(shown("text-decoration", "b{text-decoration-style:wavy;text-decoration:underline}", "<b></b>"), "underline");
    assert_eq!(shown("text-decoration", "b{text-decoration:underline;text-decoration-style:wavy;text-decoration-color:blue}", "<b></b>"), "underline wavy rgb(0, 0, 255)");
    assert_eq!(shown("text-decoration", "b{--a:overline 2px;text-decoration:var(--a)}", "<b></b>"), "overline 2px");
    assert_eq!(shown("text-decoration", "b{text-decoration-line:overline!important;text-decoration:underline dotted}", "<b></b>"), "overline dotted");
    // The browser has its own look for some elements, and `revert` shows it.
    for (sheet, expected) in [("", "line-through"), ("s{text-decoration:underline;text-decoration:revert}", "line-through"), ("s{text-decoration-color:red}", "line-through rgb(255, 0, 0)"), ("s{all:unset}", "none")] {
        assert_eq!(shown("text-decoration", sheet, "<s></s>"), expected, "{sheet}");
    }
    assert_eq!(shown(POSITION, "", "<b lang=ja></b>"), "right");
    assert_eq!(shown(POSITION, "", "<b lang=zh-TW></b>"), "left");
    assert_eq!(shown(POSITION, "b{text-underline-position:under}", "<b lang=ja></b>"), "under");
}
