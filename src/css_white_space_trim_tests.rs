use super::*;

fn trim(style: &str, inner: &str) -> (WhiteSpace, String) {
    let doc = crate::html::parse(&format!("<style>div{{{style}}}b{{{inner}}}</style><div><b id=a>x</b></div>"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
    let style = &compute(&doc, &HashMap::new())[node];
    (style.white_space, style.white_space_trim.text())
}

#[test]
fn trimming_has_three_keywords_in_any_order() {
    use WhiteSpace::*;
    for (value, found) in [("none", "none"), ("discard-before", "discard-before"), ("DISCARD-INNER discard-After", "discard-after discard-inner"),
        ("discard-inner discard-before discard-after", "discard-before discard-after discard-inner"), ("var(--x)", "none")] {
        assert_eq!(trim("", &format!("white-space-trim:{value}")), (Normal, found.into()), "{value}");
        assert!(supports::declaration("white-space-trim", value), "{value}");
    }
    for value in ["", "discard", "none discard-before", "discard-before none", "discard-before discard-before", "discard-before, discard-after", "collapse", "none none"] {
        assert_eq!(trim("", &format!("white-space-trim:discard-after;white-space-trim:{value}")).1, "discard-after", "{value}");
    }
}

#[test]
fn trimming_is_a_part_of_white_space_that_is_not_inherited() {
    use WhiteSpace::*;
    for (value, space, found) in [
        ("discard-inner", Normal, "discard-inner"), ("preserve discard-after discard-before nowrap", Pre, "discard-before discard-after"),
        ("nowrap none", NoWrap, "none"), ("discard-before preserve-breaks", PreLine, "discard-before"), ("pre", Pre, "none"),
    ] { assert_eq!(trim("", &format!("white-space-trim:discard-after;white-space:{value}")), (space, found.into()), "{value}"); }
    for value in ["pre none", "normal discard-inner", "discard-before nowrap discard-after", "none discard-inner", "wrap wrap", "preserve collapse"] {
        assert_eq!(trim("", &format!("white-space:nowrap discard-after;white-space:{value}")), (NoWrap, "discard-after".into()), "{value}");
    }
    assert_eq!(trim("white-space:pre-wrap;white-space-trim:discard-inner", ""), (PreWrap, "none".into()));
    for (value, found) in [("inherit", "discard-inner"), ("unset", "none"), ("initial", "none")] {
        assert_eq!(trim("white-space:preserve discard-inner", &format!("white-space:{value}")).1, found, "{value}");
        assert_eq!(trim("white-space:preserve discard-inner", &format!("white-space-trim:discard-after;white-space-trim:{value}")).1, found, "{value}");
    }
}
