//! Real child/type positions, strict shared parsing and finite matching work.
use super::*;
fn id(d: &Document, name: &str) -> usize {
    (0..d.nodes.len())
        .find(|&n| d.attr(n, "id") == Some(name))
        .unwrap()
}
fn fixture() -> Document {
    crate::html::parse("<ul id=parent>text<!--c--><li id=a></li> <span id=x></span><li id=b> </li><li id=c><!--c--></li></ul><div id=single><p id=only></p></div>")
}
#[test]
fn structural_selectors_count_only_real_element_siblings_and_share_the_cascade() {
    for (selector, wanted) in [
        ("li:first-child", vec!["a"]),
        ("li:last-child", vec!["c"]),
        ("li:nth-child(3)", vec!["b"]),
        ("li:nth-child(2n + 1)", vec!["a", "b"]),
        ("li:nth-last-child(-n+2)", vec!["b", "c"]),
        ("li:nth-of-type(even)", vec!["b"]),
        ("li:nth-last-of-type(2)", vec!["b"]),
        ("span:only-of-type", vec!["x"]),
        ("p:only-child", vec!["only"]),
        ("li:empty", vec!["a", "b", "c"]),
        ("li:not(:first-of-type):last-of-type", vec!["c"]),
    ] {
        let css = format!("{selector}{{width:37px}}");
        let external = HashMap::new();
        let d=crate::html::parse(&format!("<style>{css}</style><ul id=parent>text<!--c--><li id=a></li> <span id=x></span><li id=b> </li><li id=c><!--c--></li></ul><div id=single><p id=only></p></div>"));
        let candidates = ["a", "x", "b", "c", "only"].map(|name| id(&d, name));
        let mut work = 100_000;
        let got = query_all(&d, selector, &candidates, None, &mut work).unwrap();
        assert_eq!(
            got,
            wanted.iter().map(|name| id(&d, name)).collect::<Vec<_>>(),
            "{selector}"
        );
        let styles = compute(&d, &external);
        for &node in &candidates {
            assert_eq!(
                styles[node].width == Length::Px(37.0),
                got.contains(&node),
                "cascade {selector}"
            );
        }
    }
}
#[test]
fn structural_selector_formula_syntax_refuses_whole_invalid_lists() {
    for invalid in [
        ":nth-child(2 n)",
        ":nth-child(n + -1)",
        ":nth-child()",
        ":nth-child(2n off .x)",
        ":first-child(1)",
        ":nth-of-type(1.5)",
        ":nth-last-child(n++)",
    ] {
        assert!(!valid_query_selector(&format!("li,{invalid}")), "{invalid}");
    }
    for valid in [
        ":nth-child(ODD)",
        ":nth-child(-n + 3)",
        ":nth-last-of-type(+2n-1)",
        ":only-child",
        ":empty",
        ":nth-child(2n of .x)",
    ] {
        assert!(valid_query_selector(valid), "{valid}");
    }
}
#[test]
fn structural_selector_huge_integer_coefficients_keep_exact_cancellation() {
    let d = fixture();
    let a = format!("1{}", "0".repeat(60));
    let b = format!("{}7", "9".repeat(59));
    let selector = format!("li:nth-child({a}n - {b})");
    let mut work = 100_000;
    assert_eq!(
        query_all(
            &d,
            &selector,
            &[id(&d, "a"), id(&d, "b"), id(&d, "c")],
            None,
            &mut work
        )
        .unwrap(),
        vec![id(&d, "b")]
    );
}
#[test]
fn structural_selector_exhaustion_cannot_be_inverted_by_negation() {
    let d = fixture();
    let mut work = d.nodes.len() * 3 + 3;
    let result = query_all(
        &d,
        "li:not(:nth-last-child(2n+1))",
        &[id(&d, "a"), id(&d, "b")],
        None,
        &mut work,
    );
    assert!(result.is_err());
    assert_eq!(work, 0);
}

#[test]
fn structural_selector_signed_formulas_agree_with_finite_integer_progressions() {
    let d = fixture();
    let candidates = ["a", "x", "b", "c"].map(|name| id(&d, name));
    for a in -3i32..=3 {
        for b in -12i32..=20 {
            let selector = format!(
                ":nth-child({a}n {} {})",
                if b < 0 { "-" } else { "+" },
                b.abs()
            );
            let mut work = 100_000;
            let got = query_all(&d, &selector, &candidates, None, &mut work).unwrap();
            let expected = candidates
                .iter()
                .enumerate()
                .filter_map(|(index, &node)| {
                    (0..40)
                        .any(|n| a * n + b == index as i32 + 1)
                        .then_some(node)
                })
                .collect::<Vec<_>>();
            assert_eq!(got, expected, "{selector}");
        }
    }
}
#[test]
fn structural_selector_expanded_types_and_syntax_copy_refusal_are_real() {
    let mut d = fixture();
    let x = id(&d, "x");
    if let NodeKind::Element { tag, .. } = &mut d.nodes[x].kind {
        *tag = "li".into();
    }
    d.nodes[x].namespace = crate::html::Namespace::Svg;
    let mut work = 100_000;
    assert_eq!(
        query_all(
            &d,
            "li:nth-of-type(2)",
            &[id(&d, "a"), x, id(&d, "b"), id(&d, "c")],
            None,
            &mut work
        )
        .unwrap(),
        vec![id(&d, "b")]
    );
    let (mut work, mut copies) = (100_000, 0);
    let parents = vec![None; d.nodes.len()];
    let slots = vec![0; d.nodes.len()];
    let error = query_with_topology(
        &d,
        ":nth-child(2n+1)",
        vec![id(&d, "a")],
        None,
        &mut work,
        &parents,
        &slots,
        false,
        &mut copies,
    )
    .unwrap_err();
    assert!(error.contains("syntax copy allowance"));
    assert_eq!(copies, 0);
}

/// The ids of the elements that a selector finds, with a cross-check that a
/// style sheet and `matches()` agree.
fn found(d: &Document, selector: &str) -> String {
    let nodes: Vec<usize> = (0..d.nodes.len()).filter(|&node| d.attr(node, "id").is_some()).collect();
    query_all(d, selector, &nodes, None, &mut 10_000_000).unwrap().into_iter().map(|node| d.attr(node, "id").unwrap()).collect::<Vec<_>>().join(" ")
}

#[test]
fn a_list_behind_of_chooses_the_siblings_that_count() {
    let d = crate::html::parse("<ul><li id=a class=x></li><li id=b hidden></li><li id=c class=x></li><p id=d class=x></p><li id=e></li><li id=f class='x y'></li></ul>");
    for (selector, wanted) in [
        (":nth-child(1 of .x)", "a"), (":nth-child(2 of .x)", "c"), (":nth-child(3 of .x)", "d"), (":nth-child(4 of .x)", "f"), (":nth-child(5 of .x)", ""),
        (":nth-child(2 of li.x)", "c"), ("li.x:nth-child(2)", ""), ("li:nth-child(3 of .x)", ""), (":nth-child(even of :not([hidden]))", "c e"), (":nth-child(odd of :not([hidden]))", "a d f"),
        (":nth-last-child(1 of .x)", "f"), (":nth-last-child(2 of li.x)", "c"), (":nth-last-child(-n+2 of p, .y)", "d f"), (":nth-child(1 of .none)", ""), (":nth-child(n of .x)", "a c d f"),
        (":nth-child(1 of .x + li)", "b"), (":nth-child(1 of ul > .y)", "f"), (":nth-child(2 of :nth-child(even of .x))", "f"), (":nth-child(1 of :has(+ p))", "c"), (":NTH-CHILD(2 OF .x)", "c"),
        (":nth-child(2 of.x)", "c"), (":nth-child(2 of/**/.x)", "c"), (":nth-child(2/**/of .x)", "c"), (":nth-child(2n/**/of .x)", "c f"), (":nth-child(2n + 1 of .x)", "a d"), (":nth-child(2 \\6f f .x)", "c"),
        (":not(:nth-child(-n+3 of .x))", "b e f"), (":is(:nth-child(1 of p))", "d"), (":nth-child(1 of :is(.x, :unknown))", "a"), (":nth-child(1 of ul of)", ""),
    ] {
        assert_eq!(found(&d, selector), wanted, "{selector}");
    }
    for invalid in [
        ":nth-child(of .x)", ":nth-child(2 of)", ":nth-child(2 of )", ":nth-child(2of .x)", ":nth-child(2nof .x)", ":nth-child(2n+1of .x)", ":nth-child(evenof .x)", ":nth-child(2 .x)", ":nth-child(2 of .x,)", ":nth-child(2 of .x, :unknown)",
        ":nth-child(2 of > .x)", ":nth-child(2 of .x::before)", ":nth-of-type(2 of .x)", ":nth-last-of-type(1 of li)", ":nth-child(2 on .x)",
    ] {
        assert!(!valid_query_selector(&format!("li,{invalid}")), "{invalid}");
    }
}

#[test]
fn a_list_behind_of_adds_its_specificity() {
    let width = |css: &str| {
        let d = crate::html::parse(&format!("<style>{css}</style><p id=a class='x y'></p>"));
        compute(&d, &HashMap::new())[id(&d, "a")].width.clone()
    };
    // One pseudo-class and the strongest selector of the list, whichever matches.
    assert_eq!(width("p:nth-child(1 of .x){width:1px} p.x{width:2px}"), Length::Px(1.));
    assert_eq!(width("p:nth-child(1 of .x){width:1px} p.x.y{width:2px}"), Length::Px(2.));
    assert_eq!(width(":nth-child(1 of .x, #other){width:1px} p.x.y{width:2px}"), Length::Px(1.));
    assert_eq!(width(":nth-child(1 of .x, #other){width:1px} #a.y{width:2px}"), Length::Px(2.));
    // The default namespace also limits the subjects of the list.
    assert_eq!(width("@namespace 'urn:x';*|*:nth-child(1 of .x){width:1px}"), Length::Auto);
    assert_eq!(width("@namespace 'urn:x';*|*:nth-child(1 of *|*.x){width:1px}"), Length::Px(1.));
}

#[test]
fn white_space_of_the_source_leaves_an_element_empty() {
    let mut d = crate::html::parse("<p id=a></p><p id=b> \t\n </p><p id=c> <!-- c --> </p><p id=d>&nbsp;</p><p id=e>x</p><p id=f><b></b></p><p id=g>&#12;</p><p id=h>&#13;</p><p id=i>&#8195;</p><p id=j> <br> </p>");
    assert_eq!(found(&d, "p:empty"), "a b c");
    assert_eq!(found(&d, "p:not(:empty)"), "d e f g h i j");
    let text = d.nodes[id(&d, "b")].children[0];
    d.nodes[text].kind = NodeKind::Text("  .".into());
    assert_eq!(found(&d, "p:empty"), "a c");
    let d = crate::html::xml::parse_page("<r xmlns='http://www.w3.org/1999/xhtml'><p id='a'><![CDATA[ \n]]></p><p id='b'><![CDATA[x]]></p><p id='c'><?pi data?></p><p id='d'>\n\t<!--x--></p></r>", None, false, &|| Ok(())).unwrap().0;
    assert_eq!(found(&d, "p:empty"), "a c d");
}

#[test]
fn hover_behind_of_is_seen() {
    let d = crate::html::parse("<style>li:nth-child(1 of :hover){width:3px}</style><ul><li id=a></li><li id=b></li></ul>");
    d.native_hover.set(Some(id(&d, "b")));
    assert_eq!(compute(&d, &HashMap::new())[id(&d, "b")].width, Length::Px(3.));
    assert!(parse_selector_list_in("li:nth-child(1 of :hover)", true, &Default::default()).unwrap()[0].depends_on_hover());
}
