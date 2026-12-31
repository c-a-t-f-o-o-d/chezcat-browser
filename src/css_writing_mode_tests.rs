use super::*;
use crate::css::{compute, supports};
use std::collections::HashMap;

fn styles(sheet: &str, body: &str) -> (Document, Vec<Style>) {
    let doc = crate::html::parse(&format!("<!doctype html><style>{sheet}</style><body>{body}</body>"));
    let styles = compute(&doc, &HashMap::new());
    (doc, styles)
}

fn of(sheet: &str, body: &str) -> Style {
    let (doc, styles) = styles(sheet, body);
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).unwrap();
    styles[node].clone()
}

#[test]
fn both_properties_are_read_and_inherited() {
    use TextOrientation::*;
    use WritingMode::*;
    for (sheet, body, mode, orientation) in [
        ("", "<b id=t>x</b>", HorizontalTb, Mixed),
        ("#t{writing-mode:VERTICAL-RL}", "<b id=t>x</b>", VerticalRl, Mixed),
        ("div{writing-mode:vertical-lr;text-orientation:upright}", "<div><b id=t>x</b></div>", VerticalLr, Upright),
        ("div{writing-mode:sideways-rl}#t{writing-mode:initial}", "<div><b id=t>x</b></div>", HorizontalTb, Mixed),
        ("div{writing-mode:sideways-lr}#t{writing-mode:unset}", "<div><b id=t>x</b></div>", SidewaysLr, Mixed),
        ("#t{writing-mode:vertical-rl;writing-mode:tilted}", "<b id=t>x</b>", VerticalRl, Mixed),
        ("#t{--m:vertical-lr;writing-mode:var(--m)}", "<b id=t>x</b>", VerticalLr, Mixed),
        ("div{writing-mode:vertical-rl}#t{writing-mode:horizontal-tb;writing-mode:var(--none)}", "<div><b id=t>x</b></div>", VerticalRl, Mixed),
        ("div{writing-mode:vertical-rl;text-orientation:sideways}#t{all:initial}", "<div><b id=t>x</b></div>", HorizontalTb, Mixed),
        ("#t{writing-mode:vertical-rl!important}", "<b id=t style='writing-mode:horizontal-tb'>x</b>", VerticalRl, Mixed),
        ("@layer a{#t{writing-mode:vertical-lr}}@layer b{#t{writing-mode:revert-layer}}", "<b id=t>x</b>", VerticalLr, Mixed),
    ] {
        let style = of(sheet, body);
        assert_eq!((style.writing.mode, style.writing.orientation), (mode, orientation), "{sheet}");
    }
}

#[test]
fn only_values_of_the_standard_are_supported() {
    for (name, words) in [("writing-mode", &["horizontal-tb", "vertical-rl", "vertical-lr", "sideways-rl", "sideways-lr"][..]), ("text-orientation", &["mixed", "upright", "sideways"])] {
        for word in words { assert!(supports::declaration(name, word), "{word}"); }
        for word in ["none", "tb-rl", "vertical-rl mixed", "1"] { assert!(!supports::declaration(name, word), "{word}"); }
    }
}

#[test]
fn combined_digits_have_a_number_from_two_to_four() {
    for (value, own, written) in [("none", Combine::None, "none"), ("ALL", Combine::All, "all"), ("digits", Combine::Digits(2), "digits 2"),
        ("Digits   3", Combine::Digits(3), "digits 3"), ("digits +4", Combine::Digits(4), "digits 4")] {
        let style = of(&format!("div{{text-combine-upright:{value}}}"), "<div><b id=t>x</b></div>");
        assert_eq!((style.writing.combine, style.writing.text("text-combine-upright")), (own, written));
        assert!(supports::declaration("text-combine-upright", value));
        // Only letters that can stand upright have one to share a room with.
        assert_eq!(style.writing.combining(), Combine::None);
    }
    for value in ["digits 1", "digits 5", "digits 2.0", "digits 2 3", "digits -2", "all 2", "digits2", "2", "digits  "] {
        assert_eq!(supports::declaration("text-combine-upright", value), value.trim() == "digits", "{value}");
    }
    let style = of("div{text-combine-upright:all}#t{text-combine-upright:initial}", "<div><b id=t>x</b></div>");
    assert_eq!(style.writing.combine, Combine::None);
}

/// https://www.w3.org/TR/css-writing-modes-4/#logical-to-physical
#[test]
fn logical_sides_follow_the_lines() {
    // The physical sides of the block start, the inline end, the block end and
    // the inline start, from the table of the standard.
    for (mode, ltr, rtl) in [
        ("horizontal-tb", [0, 1, 2, 3], [0, 3, 2, 1]),
        ("vertical-rl", [1, 2, 3, 0], [1, 0, 3, 2]),
        ("sideways-rl", [1, 2, 3, 0], [1, 0, 3, 2]),
        ("vertical-lr", [3, 2, 1, 0], [3, 0, 1, 2]),
        ("sideways-lr", [3, 0, 1, 2], [3, 2, 1, 0]),
    ] {
        for (direction, sides) in [("ltr", ltr), ("rtl", rtl)] {
            let style = of(&format!("#t{{writing-mode:{mode};direction:{direction};margin-block:1px 3px;margin-inline:4px 2px;padding-block-start:1px;padding-inline-end:2px;
                padding-block-end:3px;padding-inline-start:4px;inset-block:1px 3px;inset-inline:4px 2px;border-block-start:1px solid red}}"), "<p id=t>x</p>");
            for (value, side) in sides.into_iter().enumerate() {
                let value = Length::Px(value as f32 + 1.0);
                for (what, own) in [("margin", &style.margin), ("padding", &style.padding), ("inset", &style.inset)] {
                    assert_eq!(own[side], value, "{what} {mode} {direction}");
                }
            }
            assert_eq!(style.border_solid, std::array::from_fn(|side| side == sides[0]), "{mode} {direction}");
        }
    }
}

#[test]
fn logical_sizes_and_corners_follow_the_lines() {
    let sheet = |mode: &str| format!("#t{{writing-mode:{mode};inline-size:10px;block-size:20px;min-inline-size:1px;max-block-size:30px;
        border-start-start-radius:1px;border-start-end-radius:2px;border-end-end-radius:3px;border-end-start-radius:4px}}");
    let px = |value: f32| Length::Px(value);
    for (mode, corners) in [("vertical-rl", [4.0, 1.0, 2.0, 3.0]), ("vertical-lr", [1.0, 4.0, 3.0, 2.0]), ("sideways-lr", [2.0, 3.0, 4.0, 1.0])] {
        let style = of(&sheet(mode), "<p id=t>x</p>");
        assert_eq!((style.width, style.height, style.min_height, style.max_width), (px(20.0), px(10.0), px(1.0), Some(px(30.0))), "{mode}");
        assert_eq!(style.border_radius, corners.map(|value| Some(px(value))), "{mode}");
    }
    let style = of(&sheet("horizontal-tb"), "<p id=t>x</p>");
    assert_eq!((style.width, style.height), (px(10.0), px(20.0)));
}

/// A logical side inherits the same logical side of the parent.
#[test]
fn logical_sides_inherit_between_modes() {
    let style = of("div{margin:1px 2px 3px 4px;width:50px;height:60px}#t{writing-mode:vertical-rl;margin:0;margin-block-start:inherit;margin-inline-start:inherit;inline-size:inherit}",
        "<div><p id=t>x</p></div>");
    assert_eq!(style.margin, [4.0, 1.0, 0.0, 0.0].map(Length::Px));
    assert_eq!(style.height, Length::Px(50.0));
}

/// The margins of the browser's own style sheet are logical, and those of the
/// page are where it puts them.
#[test]
fn own_margins_turn_with_the_lines() {
    let style = of("body{writing-mode:vertical-rl}", "<p id=t>x</p>");
    assert_eq!([&style.margin[0], &style.margin[2]], [&Length::Px(0.0); 2]);
    assert!(style.margin[1] != Length::Px(0.0) && style.margin[1] == style.margin[3]);
    let list = of("body{writing-mode:vertical-lr}", "<ul id=t><li>x</ul>");
    let plain = of("", "<ul id=t><li>x</ul>");
    assert_eq!(list.padding[0], plain.padding[3]);
    let page = of("p{writing-mode:vertical-rl;margin:7px 0}", "<p id=t>x</p>");
    assert_eq!(page.margin, [7.0, 0.0, 7.0, 0.0].map(Length::Px));
}

/// https://www.w3.org/TR/css-writing-modes-4/#block-flow
#[test]
fn an_inline_element_with_another_mode_is_an_inline_block() {
    let display = |sheet: &str, body: &str| of(sheet, body).display;
    assert_eq!(display("#t{writing-mode:vertical-rl}", "<p>a<b id=t>x</b></p>"), Display::InlineBlock);
    assert_eq!(display("p{writing-mode:vertical-rl}", "<p>a<b id=t>x</b></p>"), Display::Inline);
    assert_eq!(display("#t{writing-mode:vertical-rl}", "<p id=t>a</p>"), Display::Block);
    assert_eq!(display("p{writing-mode:vertical-rl}#t{writing-mode:horizontal-tb;display:contents}", "<p>a<b id=t>x</b></p>"), Display::Contents);
}
