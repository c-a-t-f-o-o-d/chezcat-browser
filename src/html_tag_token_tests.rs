//! Original witnesses for shared HTML tag and attribute token states.
use super::*;
use super::tokenizer::{Token, Tokenizer};
use std::cell::Cell;

fn token(source: &str) -> Tag { recorded(source).0 }

fn recorded(source: &str) -> (Tag, Vec<&'static str>) {
    let mut tokenizer = Tokenizer::new();
    tokenizer.record_errors();
    let Token::Tag(tag) = tokenizer.next(source, true, false, None).unwrap() else { panic!("missing tag token: {source:?}") };
    // Every witness is exactly one token long.
    assert!(matches!(tokenizer.next(source, true, false, None).unwrap(), Token::End), "{source:?}");
    let errors = tokenizer.errors().iter().map(|error| error.code).collect();
    (tag, errors)
}

fn attrs(tag: &Tag) -> Vec<(&str, &str)> {
    tag.attrs.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect()
}

fn element(doc: &Document, name: &str) -> usize {
    doc.nodes.iter().position(|node| matches!(&node.kind,
        NodeKind::Element { tag, .. } if tag == name)).unwrap_or_else(|| panic!("missing {name:?}"))
}

fn text(doc: &Document) -> String {
    doc.nodes.iter().filter_map(|node| match &node.kind {
        NodeKind::Text(value) => Some(value.render_projection()),
        _ => None,
    }).collect()
}

fn documents(source: &str) -> [Document; 2] {
    [parse_loaded_document(source, &|| Ok(())).unwrap(),
     parse_inert_html(source, 1000, &|| Ok(())).unwrap().0]
}

#[test]
fn tag_names_keep_non_delimiters_and_unicode() {
    for name in ["x.foo", "x-é", "x=part", "x\"part", "x'part", "x<part", "x?part", "x!part"] {
        let source = format!("<{name} id=keep>");
        let tag = token(&source);
        assert_eq!(tag.name, name, "{source:?}");
        assert_eq!(attrs(&tag), [("id", "keep")]);
    }
}

#[test]
fn tag_and_attribute_names_fold_only_ascii() {
    let tag = token("<X-É DATA-É='MiXeD' ID=Actual>");
    assert_eq!(tag.name, "x-É");
    assert_eq!(attrs(&tag), [("data-É", "MiXeD"), ("id", "Actual")]);
    assert_eq!(tag.id.as_deref(), Some("Actual"));
}

#[test]
fn tag_names_use_exact_html_space_delimiters() {
    for space in [' ', '\t', '\n', '\r', '\x0c'] {
        let tag = token(&format!("<DiV{space}A{space}={space}x{space}>"));
        assert_eq!(tag.name, "div");
        assert_eq!(attrs(&tag), [("a", "x")]);
    }
}

#[test]
fn vertical_tab_never_aliases_a_native_tag_name() {
    for name in ["div", "script", "style", "iframe", "textarea"] {
        let source = format!("<{name}\x0bsrc=x>");
        let tag = token(&source);
        assert_eq!(tag.name, format!("{name}\x0bsrc=x"));
        assert!(tag.attrs.is_empty());
    }
}

#[test]
fn vertical_tab_is_literal_attribute_name_and_value_data() {
    let tag = token("<div A\x0bB=x\x0bY q='a\x0bb' d=\"c\x0bd\">");
    assert_eq!(attrs(&tag), [("a\x0bb", "x\x0bY"), ("q", "a\x0bb"), ("d", "c\x0bd")]);
}

#[test]
fn tag_name_nulls_become_replacement_characters() {
    for (source, expected) in [("<x\0a>", "x\u{fffd}a"), ("<script\0>", "script\u{fffd}"), ("</X\0É>", "x\u{fffd}É")] {
        let tag = token(source);
        assert_eq!(tag.name, expected);
        assert_eq!(tag.closing, source.starts_with("</"));
        assert!(tag.attrs.is_empty());
    }
}

#[test]
fn attribute_names_and_all_value_states_replace_literal_nulls() {
    let tag = token("<div A\0B='x\0y' c=\"x\0y\" d=x\0y e='&#0;&#xD800;\0'>");
    assert_eq!(attrs(&tag), [("a\u{fffd}b", "x\u{fffd}y"), ("c", "x\u{fffd}y"),
        ("d", "x\u{fffd}y"), ("e", "\u{fffd}\u{fffd}\u{fffd}")]);
}

#[test]
fn initial_equals_belongs_to_the_attribute_name() {
    for (source, expected) in [
        ("<div =x='a>b'>", vec![("=x", "a>b")]),
        ("<div ==\">\">", vec![("=", ">")]),
        ("<div =='>x'>", vec![("=", ">x")]),
        ("<div = =next>", vec![("=", "next")]),
    ] {
        let tag = token(source);
        assert_eq!(attrs(&tag), expected, "{source:?}");
    }
}

#[test]
fn adjacent_quoted_attributes_reconsume_without_losing_data() {
    let tag = token("<div a='A'b=\"B\"c=C>");
    assert_eq!(attrs(&tag), [("a", "A"), ("b", "B"), ("c", "C")]);
    assert_eq!(recorded("<svg a='A'b='B'>").1, ["missing-whitespace-between-attributes"]);
}

#[test]
fn unquoted_values_keep_slashes_quotes_and_parse_error_characters() {
    let tag = token("<div a=b/ b=`x\"'<=y c=&amp=1 d=&amp;=2>");
    assert_eq!(attrs(&tag), [("a", "b/"), ("b", "`x\"'<=y"), ("c", "&amp=1"), ("d", "&=2")]);
    assert!(!tag.self_closing);
    assert_eq!(attrs(&token("<div a=b/>")), [("a", "b/")]);
}

#[test]
fn boolean_and_empty_attributes_follow_before_value_state() {
    let tag = token("<div a b = c d=>");
    assert_eq!(attrs(&tag), [("a", ""), ("b", "c"), ("d", "")]);
    assert_eq!(attrs(&token("<div a='' b=\"\" c>")), [("a", ""), ("b", ""), ("c", "")]);
}

#[test]
fn self_closing_recovery_keeps_the_real_token_flag_and_svg_evidence() {
    assert!(token("<div/>").self_closing);
    assert!(!token("<div/ a=x>").self_closing);
    assert_eq!(attrs(&token("<div/ a=x>")), [("a", "x")]);
    assert!(!token("<div / >").self_closing);
    assert!(recorded("<svg/>").1.is_empty());
    assert_eq!(recorded("<svg//>").1, ["unexpected-solidus-in-tag"]);
    assert_eq!(recorded("<svg / >").1, ["unexpected-solidus-in-tag"]);
}

#[test]
fn duplicate_names_compare_after_ascii_and_null_normalization() {
    let tag = token("<div A\0B=first a\u{fffd}b=second ID=original id=other>");
    assert_eq!(attrs(&tag), [("a\u{fffd}b", "first"), ("id", "original")]);
    assert!(tag.duplicate_attributes);
    assert_eq!(tag.id.as_deref(), Some("original"));
}

#[test]
fn end_tag_tokens_share_attribute_states_and_keep_consumed_boundary() {
    let source = "</X.foo =name='a>b' A=one a=two/>";
    let tag = token(source);
    assert_eq!(tag.name, "x.foo");
    assert!(tag.closing);
    assert_eq!(attrs(&tag), [("=name", "a>b"), ("a", "one")]);
    assert!(tag.duplicate_attributes);
    // The slash remains in the discarded duplicate unquoted value.
    assert!(!tag.self_closing);
}

#[test]
fn eof_in_tag_attribute_and_self_closing_states_drops_the_token() {
    for source in ["<div", "<div ", "<div a", "<div a=", "<div a='x", "<div a=\"x", "<div a=x", "<div/", "<div a='x'", "<x.foo", "<div =='>"] {
        let mut tokenizer = Tokenizer::new();
        tokenizer.record_errors();
        assert!(matches!(tokenizer.next(source, true, false, None).unwrap(), Token::End), "{source:?}");
        assert_eq!(tokenizer.errors().last().map(|error| (error.code, error.offset)), Some(("eof-in-tag", source.len())), "{source:?}");
    }
    for source in ["<", "</", "<1x>", "<é>"] {
        assert!(matches!(Tokenizer::new().next(source, true, false, None).unwrap(), Token::Characters(text) if text == source), "{source:?}");
    }
    for source in ["<table", "<textarea a='"] { assert_eq!(fragment_shape(source, "div"), "", "{source:?}"); }
}

#[test]
fn loaded_and_inert_documents_keep_actual_names_attributes_and_tail() {
    for doc in documents("<x.foo ID=kept =x='a>b' a\0b='x\0y'>A</x.foo><p>tail</p>") {
        let node = element(&doc, "x.foo");
        assert_eq!(doc.attr(node, "id"), Some("kept"));
        assert_eq!(doc.attr(node, "=x"), Some("a>b"));
        assert_eq!(doc.attr(node, "a\u{fffd}b"), Some("x\u{fffd}y"));
        assert_eq!(text(&doc), "Atail");
        assert_eq!(doc.nodes[node].namespace, Namespace::Html);
        assert!(!doc.nodes[node].children.contains(&element(&doc, "p")));
    }
}

#[test]
fn loaded_and_inert_resource_like_names_do_not_become_resource_elements() {
    for doc in documents("<script\0 id=a>A<b>B</b></script\0><style\x0b id=c>C<i>D</i></style\x0b>") {
        assert!(!doc.nodes.iter().any(|node| matches!(&node.kind, NodeKind::Element {tag,..} if tag=="script"||tag=="style")));
        element(&doc, "script\u{fffd}");
        element(&doc, "style\x0b");
        element(&doc, "b");
        element(&doc, "i");
        assert_eq!(text(&doc), "ABCD");
    }
}

#[test]
fn rawtext_and_rcdata_vt_end_names_stay_literal_until_real_end() {
    for name in ["style", "iframe", "xmp", "noembed", "noframes", "title", "textarea"] {
        let source = format!("<{name}>A</{name}\x0b>B</{name}><p>tail</p>");
        for doc in documents(&source) {
            let node = element(&doc, name);
            let [child] = doc.nodes[node].children.as_slice() else { panic!("single raw/RCDATA child") };
            assert!(matches!(&doc.nodes[*child].kind, NodeKind::Text(value) if value.render_projection()==format!("A</{name}\x0b>B")));
            assert_eq!(text(&doc), format!("A</{name}\x0b>Btail"));
        }
    }
}

#[test]
fn fragments_keep_unusual_names_nulls_and_foreign_attributes() {
    for context in ["div", "template"] {
        for scripting in [false, true] {
            let doc = parse_fragment("<x.foo =x='a>b'>A</x.foo><p>tail</p>", context, scripting).unwrap();
            assert_eq!(doc.attr(element(&doc, "x.foo"), "=x"), Some("a>b"));
            assert_eq!(text(&doc), "Atail");
            let doc = parse_fragment("<x\0a>A\0B</x\0a><p a\0b='x\0y'>", context, scripting).unwrap();
            assert_eq!(text(&doc), "AB");
            assert_eq!(doc.nodes[0].children, [element(&doc, "x\u{fffd}a"), element(&doc, "p")]);
            assert_eq!(doc.attr(element(&doc, "p"), "a\u{fffd}b"), Some("x\u{fffd}y"));
        }
    }
    for (source, name, value) in [("<svg><g id='a'id='b'></g></svg>", "id", Some("a")), ("<svg><g//></svg>", "id", None),
        ("<svg><g data-v=x\x0by></g></svg>", "data-v", Some("x\x0by")), ("<svg><g =x='a>b'></g></svg>", "=x", Some("a>b"))] {
        let doc = parse_fragment(source, "template", false).unwrap();
        assert_eq!(shape(&doc, 0), "<svg><g></g></svg>", "{source:?}");
        assert_eq!(doc.attr(element(&doc, "g"), name), value, "{source:?}");
    }
    let valid = parse_fragment("<svg><g data-value='literal'><rect width='1'/></g></svg>", "template", false).unwrap();
    assert_eq!(valid.nodes[element(&valid, "svg")].namespace, Namespace::Svg);
}

#[test]
fn checked_style_end_attribute_recovery_discards_attributes_and_preserves_tail() {
    for closing in ["</style =foo>", "</style =name='a>b'>", "</style ==\">\">"] {
        let source = format!("<style id=kept>A{closing}<p id=tail>tail</p>");
        for context in ["div", "template"] {
            for scripting in [false, true] {
                let doc = parse_fragment(&source, context, scripting).unwrap();
                let style = element(&doc, "style");
                let tail = element(&doc, "p");
                assert_eq!(doc.nodes[0].children, [style, tail]);
                let NodeKind::Element { attrs, .. } = &doc.nodes[style].kind else { unreachable!() };
                assert_eq!(attrs.len(), 1);
                assert_eq!(doc.attr(style, "id"), Some("kept"));
                assert_eq!(doc.attr(tail, "id"), Some("tail"));
                let [child] = doc.nodes[style].children.as_slice() else { panic!("single STYLE text child") };
                assert!(matches!(&doc.nodes[*child].kind, NodeKind::Text(value) if value == "A"));
                assert_eq!(text(&doc), "Atail");
            }
        }
    }
}

#[test]
fn duplicate_resource_attributes_retain_nonce_unsafe_evidence() {
    for doc in documents("<script id=s nonce=one NONCE=two></script><style id=c nonce=one nonce=two></style><link id=l href=one HREF=two>") {
        for (name, key, value) in [("script", "nonce", "one"), ("style", "nonce", "one"), ("link", "href", "one")] {
            let node = element(&doc, name);
            assert_eq!(doc.attr(node, key), Some(value));
            assert!(doc.nonce_unsafe_nodes.contains(&node));
        }
    }
}

#[test]
fn long_tag_scans_cancel_and_fresh_parse_recovers() {
    let long = "a".repeat(262_144);
    for source in [format!("<x{long}"), format!("<div {}", " ".repeat(262_144)),
        format!("<div a{long}"), format!("<div a {}", " ".repeat(262_144)),
        format!("<div a={}{}", " ".repeat(262_144), long),
        format!("<div a='{long}"), format!("<div a={long}")]
    {
        let count = Cell::new(0usize);
        let result = Tokenizer::new().next(&source, true, false, Some(&|| {
            let next = count.get() + 1; count.set(next);
            if next == 8 { Err("tag token cancelled".into()) } else { Ok(()) }
        }));
        assert!(matches!(result, Err(error) if error=="tag token cancelled"), "source prefix {:?}, polls {}", &source[..source.len().min(20)], count.get());
        assert_eq!(count.get(), 8);
        assert_eq!(attrs(&token("<div id=recovered>")), [("id", "recovered")]);
    }
}

#[test]
fn native_node_refusal_and_parser_cancellation_do_not_return_a_prefix() {
    assert!(parse_inert_html("<x.foo id=one></x.foo><p>tail</p>", 4, &|| Ok(())).is_err());
    let count = Cell::new(0usize);
    let source = format!("<x{}>", "a".repeat(262_144));
    let result = parse_loaded_document(&source, &|| {
        let next = count.get() + 1; count.set(next);
        if next == 10 { Err("loaded tag cancelled".into()) } else { Ok(()) }
    });
    assert!(matches!(result, Err(error) if error=="loaded tag cancelled"));
    assert_eq!(count.get(), 10);
    let recovered = parse_inert_html("<p id=kept>ready</p>", 20, &|| Ok(())).unwrap().0;
    assert_eq!(recovered.attr(element(&recovered, "p"), "id"), Some("kept"));
    assert_eq!(text(&recovered), "ready");
}
