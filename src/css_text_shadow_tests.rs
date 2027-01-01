use super::*;
use crate::html::NodeKind;
use std::collections::HashMap;

fn style(sheet: &str, body: &str) -> Style {
    let doc = crate::html::parse(&format!("<!doctype html><style>{sheet}</style>{body}"));
    let node = (0..doc.nodes.len()).rev().find(|&node| matches!(&doc.nodes[node].kind, NodeKind::Element { .. })).unwrap();
    Style::clone(&compute(&doc, &HashMap::new())[node])
}
fn shown(sheet: &str, body: &str) -> String {
    let style = style(sheet, body);
    text(style.shadows.as_deref(), style.color).unwrap()
}
fn own(value: &str) -> String { shown(&format!("b{{color:#010203;font-size:20px;text-shadow:{value}}}"), "<b></b>") }

#[test]
fn computed_values_have_one_form() {
    for (value, expected) in [
        ("none", "none"), ("NONE", "none"), ("1px 2px", "rgb(1, 2, 3) 1px 2px 0px"), ("1px 2px 3px red", "rgb(255, 0, 0) 1px 2px 3px"), ("RED 1PX 2px", "rgb(255, 0, 0) 1px 2px 0px"),
        ("0 0 0 4px", "rgb(1, 2, 3) 0px 0px 0px 4px"), ("inset 1px 2px 3px 4px blue", "rgb(0, 0, 255) 1px 2px 3px 4px inset"), ("blue -1px -2px inset", "rgb(0, 0, 255) -1px -2px 0px inset"), ("inset blue 1px 1px", "rgb(0, 0, 255) 1px 1px 0px inset"),
        (".5em 1em rgb(0 0 0 / 50%)", "rgba(0, 0, 0, 0.5) 10px 20px 0px"), ("calc(1px + 1em) 0 calc(2px * 3)", "rgb(1, 2, 3) 21px 0px 6px"), ("1px 1px calc(-1 * 3px)", "rgb(1, 2, 3) 1px 1px 0px"),
        ("1px 1px red,2px 2px,0 0 3px rgb(1,2,3)", "rgb(255, 0, 0) 1px 1px 0px, rgb(1, 2, 3) 2px 2px 0px, rgb(1, 2, 3) 0px 0px 3px"), ("1px 1px currentcolor", "rgb(1, 2, 3) 1px 1px 0px"),
    ] { assert_eq!(own(value), expected, "{value}"); }
}

#[test]
fn wrong_values_leave_what_was_there() {
    for value in ["", "1px", "red", "1px 2px 3px 4px 5px", "1px 2px -3px", "1px 2px 3px -4px", "1px red 2px", "1px 2px red blue", "red 1px 2px red", "inset 1px 2px inset", "1px 2px,", ",1px 2px", "1px 2px none", "none none", "none,1px 1px",
        "1% 2px", "1px 2px 10%", "calc(1px + 1%) 2px", "1 2", "1px / 2px", "auto 1px", "1px 2px outset", "red inset 1px 2px 3px 4px 5px"] {
        assert!(read(value).is_none(), "{value}");
        assert!(!supports::declaration(NAME, value), "{value}");
        if !value.is_empty() { assert_eq!(own(&format!("3px 3px;text-shadow:{value}")), "rgb(1, 2, 3) 3px 3px 0px", "{value}"); }
    }
}

#[test]
fn elements_inherit_shadows_and_controls_have_none() {
    let parent = "i{color:red;font-size:10px;text-shadow:1em 1px,2px 2px lime}";
    // Lengths are those of the parent, and the color is that of each text.
    assert_eq!(shown(&format!("{parent}b{{color:blue;font-size:30px}}"), "<i><b></b></i>"), "rgb(0, 0, 255) 10px 1px 0px, rgb(0, 255, 0) 2px 2px 0px");
    for (value, expected) in [("inherit", "rgb(255, 0, 0) 10px 1px 0px, rgb(0, 255, 0) 2px 2px 0px"), ("unset", "rgb(255, 0, 0) 10px 1px 0px, rgb(0, 255, 0) 2px 2px 0px"), ("initial", "none"), ("var(--a)", "rgb(255, 0, 0) 3px 3px 0px")] {
        assert_eq!(shown(&format!("{parent}b{{--a:3px 3px;text-shadow:9px 9px;text-shadow:{value}}}"), "<i><b></b></i>"), expected, "{value}");
    }
    for tag in ["button", "textarea", "select"] { assert_eq!(shown(parent, &format!("<i><{tag}></{tag}></i>")), "none", "{tag}"); }
    assert_eq!(shown("button{text-shadow:1px 1px red}", "<button></button>"), "rgb(255, 0, 0) 1px 1px 0px");
}
