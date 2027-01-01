use super::*;

fn own(css: &str) -> (Style, Option<String>) {
    let doc = crate::html::parse(&format!("<!doctype html><style>div{{font-size:10px;text-overflow:ellipsis}}p{{font-size:20px;{css}}}</style><body><div><p>x</p></div>"));
    let node = (0..doc.nodes.len()).find(|&node| matches!(&doc.nodes[node].kind, crate::html::NodeKind::Element { tag, .. } if tag == "p")).unwrap();
    let style = compute(&doc, &HashMap::new()).swap_remove(node);
    let text = text(style.line_ends.as_deref());
    (style, text)
}

#[test]
fn values_are_read_and_written() {
    for (css, wanted) in [
        ("", "clip"), ("text-overflow:clip", "clip"), ("text-overflow:ELLIPSIS", "ellipsis"), ("text-overflow:' \\22  End'", "\" \\\" End\""),
        ("text-overflow:clip ellipsis", "clip ellipsis"), ("text-overflow:'<' '>'", "\"<\" \">\""), ("text-overflow:'<''>'", "\"<\" \">\""),
        ("text-overflow:fade", "fade"), ("text-overflow:fade()", "fade"), ("text-overflow:fade(2em) Fade( 30% )", "fade(40px) fade(30%)"),
        ("text-overflow:fade(-3px)", "fade(-3px)"), ("text-overflow:fade(calc(1em + 10%))", "fade(calc(10% + 20px))"),
        ("text-overflow:inherit", "ellipsis"), ("text-overflow:unset", "clip"), ("text-overflow:fade;text-overflow:initial", "clip"),
        ("--a:ellipsis 'B';text-overflow:var(--a)", "ellipsis \"B\""), ("text-overflow:fade;text-overflow:var(--none)", "clip"),
        // What is not valid leaves the value before it.
        ("text-overflow:fade;text-overflow:none", "fade"), ("text-overflow:fade;text-overflow:clip clip clip", "fade"), ("text-overflow:fade;text-overflow:fade(auto)", "fade"),
        ("text-overflow:fade;text-overflow:fade(3)", "fade"), ("text-overflow:fade;text-overflow:clip, clip", "fade"), ("text-overflow:fade;text-overflow:fade(1px 2px)", "fade"),
    ] {
        assert_eq!(own(css).1.as_deref(), Some(wanted), "{css}");
    }
    assert!(own("text-overflow:clip").0.line_ends.is_none());
}
