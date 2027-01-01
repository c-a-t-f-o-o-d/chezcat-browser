use super::*;
use std::collections::HashMap;

const LISTED: [&str; 6] = ["background", "background-color", "color", "font", "text-decoration", "text-decoration-line"];

fn names(source: &str) -> Vec<String> {
    inline_declaration_names(source, &LISTED, None).unwrap()
}

fn priority(source: &str, name: &str) -> bool {
    inline_declaration_priority(source, &LISTED, name, None).unwrap()
}

/// Whether the element with the ID `target` is underlined.
fn underlined(sheet: &str, body: &str) -> bool {
    let doc = crate::html::parse(&format!("<style>{sheet}</style>{body}"));
    let styles = compute(&doc, &HashMap::new());
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("target")).unwrap();
    styles[node].decoration.as_ref().is_some_and(|own| own.lines & text_decoration::UNDER != 0)
}

#[test]
fn shorthand_names_list_every_longhand_in_the_order_of_the_grammar() {
    for (name, value, expected) in [("background", "red", BACKGROUND), ("font", "12px serif", FONT), ("text-decoration", "underline", DECORATION)] {
        for value in [value, "inherit", "initial", "unset", "revert", "revert-layer", "var(--a)", "var(--a, x)"] {
            assert_eq!(names(&format!("{name}:{value}")), expected, "{name}:{value}");
        }
        for value in ["", "var(--a;", "var(a)", "bad thing", "12px,"] {
            assert!(names(&format!("{name}:{value}")).is_empty(), "{name}:{value}");
        }
    }
}

#[test]
fn shorthand_names_keep_the_place_of_the_last_winner_and_the_priority_of_each_part() {
    let order = names("background-color:red;color:blue;background:none");
    assert_eq!(order[0], "color");
    assert_eq!(&order[1..], BACKGROUND);
    let order = names("background-color:red!important;background:none");
    assert_eq!(order[0], "background-color");
    assert_eq!(&order[1..], &BACKGROUND[..7]);
    assert!(priority("background-color:red!important;background:none", "background-color"));
    assert!(!priority("background-color:red!important;background:none", "background"));
    assert!(priority("background:none!important;background-color:red", "background"));
    assert!(priority("font:12px serif!important", "font"));
    assert!(priority("text-decoration:none!important;text-decoration-line:underline", "text-decoration-line"));
    assert!(!priority("text-decoration:none;text-decoration-line:underline!important", "text-decoration"));
}

#[test]
fn shorthand_names_accept_backgrounds_that_are_not_painted_here() {
    for value in ["linear-gradient(to right, red, blue)", "url(a.png) no-repeat, #fff url('b,c.png') center / cover", "rgb(0 0 0 / 50%)",
        "hsl(120 50% 50%) fixed", "0 0 / 10px 20px url(a.png)", "right 10px bottom 20% local none", "CanvasText", "calc(1px + 2%) top"] {
        assert_eq!(names(&format!("background:{value}")), BACKGROUND, "{value}");
    }
    for value in ["red, none", "red blue", "none none", "potato", "potato(1)", "/ cover", "none,,none", "rgb(1 2 3;", "10 px 5q"] {
        assert!(names(&format!("background:{value}")).is_empty(), "{value}");
    }
}

#[test]
fn shorthand_names_follow_the_grammar_of_the_decoration() {
    for (value, expected) in [("underline", Some(true)), ("overline underline dotted red 2px", Some(true)), ("navy dotted underline", Some(true)),
        ("wavy oklch(60% 0.2 20) from-font line-through", Some(false)), ("underline 10%", Some(true)), ("underline red wavy 1px calc(1px + 2%)", None), ("none", Some(false)), ("none solid", Some(false)), ("red", Some(false)),
        ("auto", Some(false)), ("grammar-error", Some(false)), ("underline underline", None), ("none underline", None), ("underline red overline", None),
        ("underline potato", None), ("solid dashed", None), ("red blue", None), ("spelling-error underline", None), ("underline, red", None)] {
        assert_eq!(text_decoration::read("text-decoration", value).map(|read| read.lines & text_decoration::UNDER != 0), expected, "{value}");
    }
    assert_eq!(text_decoration::read("text-decoration-line", "underline overline").map(|read| read.lines), Some(text_decoration::UNDER | text_decoration::OVER));
    assert!(text_decoration::read("text-decoration-line", "underline red").is_none());
}

#[test]
fn text_decoration_resets_a_line_that_it_does_not_name() {
    let link = "<a id=target href=/x>x</a>";
    assert!(underlined("", link));
    for value in ["none", "inherit", "initial", "unset", "overline", "line-through", "dotted red"] {
        for property in ["text-decoration", "text-decoration-line"] {
            // A style and a color are parts of the shorthand only.
            let kept = value == "dotted red" && property == "text-decoration-line";
            assert_eq!(underlined(&format!("a{{{property}:{value}}}"), link), kept, "{property}:{value}");
            assert!(!underlined(&format!("a{{--v:{value};{property}:var(--v)}}"), link), "{property}:var {value}");
        }
    }
    for value in ["underline", "revert", "underline potato", "underline underline"] {
        assert!(underlined(&format!("a{{text-decoration:{value}}}"), link), "{value}");
    }
    // A variable that gives no decoration still wins over the earlier rule.
    for value in ["potato", "var(--none)", "none", "red"] {
        assert!(!underlined(&format!("p{{--v:{value};text-decoration:underline;text-decoration:var(--v)}}"), "<p id=target>x</p>"), "{value}");
    }
    assert!(underlined("p{text-decoration:var(--none, underline dotted)}", "<p id=target>x</p>"));
    assert!(!underlined("p{text-decoration:underline potato}", "<p id=target>x</p>"));
}

#[test]
fn text_decoration_belongs_to_the_element_that_asks_for_it() {
    let body = "<p><span id=target>x</span></p>";
    for (value, own) in [("line-through", false), ("inherit", true), ("initial", false), ("unset", false), ("dotted red", false)] {
        assert_eq!(underlined(&format!("p{{text-decoration:underline}}span{{text-decoration:{value}}}"), body), own, "{value}");
    }
    assert!(!underlined("p{text-decoration:underline}", body));
}

#[test]
fn shorthand_names_are_paid_for_before_they_are_stored() {
    for source in ["background:none", "font:12px serif", "text-decoration:none"] {
        let (mut work, mut copies) = (1_000_000, 1_000);
        assert!(inline_declaration_names(source, &LISTED, Some(&mut CssBudget::new(&mut work, &mut copies))).is_err(), "{source}");
        let (mut work, mut copies) = (1_000_000, 65_536);
        assert!(!inline_declaration_names(source, &LISTED, Some(&mut CssBudget::new(&mut work, &mut copies))).unwrap().is_empty(), "{source}");
    }
}
