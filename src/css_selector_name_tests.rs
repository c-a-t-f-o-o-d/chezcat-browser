//! Names in selectors: escapes, and which characters a name can have.
//! https://www.w3.org/TR/selectors-4/ and https://www.w3.org/TR/css-syntax-3/
use super::*;

/// A selector, an attribute of the box with its value, and whether they match.
const CASES: &[(&str, &str, &str, bool)] = &[
    // Class names of common style systems.
    (r".md\:flex", "class", "md:flex", true), (r".w-1\/2", "class", "w-1/2", true), (r".p-0\.5", "class", "p-0.5", true), (r".w-\[16px\]", "class", "w-[16px]", true),
    (r".bg-\[\#fff\]", "class", "bg-[#fff]", true), (r".\!mt-0", "class", "!mt-0", true), (r".top-50\%", "class", "top-50%", true), (r".\@container", "class", "@container", true),
    (r".w-\[calc\(100\%-1px\)\]", "class", "w-[calc(100%-1px)]", true), (r".\[\&\>p\]\:x", "class", "[&>p]:x", true), (r".group-hover\:x:not(.q)", "class", "group-hover:x", true),
    (r".a\,b", "class", "a,b", true), (r".zz,.a\,b", "class", "a,b", true), (r".a\{b", "class", "a{b", true), (r".a\}b", "class", "a}b", true), (r".a\;b", "class", "a;b", true),
    (r#".before\:content-\[\"x\"\]"#, "class", "before:content-[\"x\"]", true), (r".a\/\*b\*\/", "class", "a/*b*/", true), (r".a\'b", "class", "a'b", true), (r".a\+b\~c", "class", "a+b~c", true),
    // Numbers of characters.
    (r".\32 xl", "class", "2xl", true), (r".\000032xl", "class", "2xl", true), (r"#\31 a", "id", "1a", true), (r".\31 ", "class", "1", true), (r".-\31", "class", "-1", true), (r".\e9t\e9", "class", "\u{e9}t\u{e9}", true),
    (".\\31\t2", "class", "12", true), (".\\31\n2", "class", "12", true), (r".\1F600", "class", "\u{1f600}", true), (r".\0", "class", "\u{fffd}", true), (r".\d800", "class", "\u{fffd}", true), (r".\110000", "class", "\u{fffd}", true),
    (r".\61  .b", "class", "b", false), (r".\31 a", "class", "1 a", false),
    // Escapes at every place of a selector.
    (r"#a\ b", "id", "a b", true), (r"#a\ ", "id", "a ", true), (r"d\69 v[title]", "title", "", true), (r"\64iv[title]", "title", "", true), (r":n\6ft(.q)[title]", "title", "", true), (r":n\74h-of-type(1)[title]", "title", "", true),
    (r"[t\69tle=x]", "title", "x", true), (r"[title=a\:b]", "title", "a:b", true), (r#"[title="a\"b"]"#, "title", "a\"b", true), (r#"[title="\61 b"]"#, "title", "ab", true), ("[title=\"a\\\nb\"]", "title", "ab", true),
    (r"[title='\1F600']", "title", "\u{1f600}", true), (r#"[title^="a\:"]"#, "title", "a:b", true), (r#"[title*="\]"]"#, "title", "a]b", true), (r#"[title="a]b,c"]"#, "title", "a]b,c", true), (r"[title=A \69]", "title", "a", true),
    ("[title=\"a\tb\"]", "title", "a\tb", true), ("[title=\"a\u{1}b\"]", "title", "a\u{1}b", true), (r"[title=a\]b]", "title", "a]b", true),
    (r".k:not(.a\:b)", "class", "k a:c", true), (r":is(.a\:b,.c)", "class", "a:b", true), (r":where(.a\)b)", "class", "a)b", true), (r"body>.a\:b", "class", "a:b", true), (r":is(.a\,b,.c)", "class", "a,b", true), (r"body:has(.a\:b) [title]", "title", "", false),
    (r".a\:b/**/.c", "class", "a:b c", true), (r".a\\b", "class", r"a\b", true), (r".\-", "class", "-", true), (r".a\ .b", "class", "a .b", false),
    // Letters and case count.
    (r".A\:b", "class", "A:b", true), (r".A\:b", "class", "a:b", false), (r".a\:b", "class", "ab", false), (r".a\:b", "class", r"a\:b", false),
    (".--x", "class", "--x", true), (".-x", "class", "-x", true), ("._", "class", "_", true), (".\u{e9}t\u{e9}", "class", "\u{e9}t\u{e9}", true), (".\u{1f600}", "class", "\u{1f600}", true), (".a\u{b7}b", "class", "a\u{b7}b", true), (".a\u{200d}b", "class", "a\u{200d}b", true),
    // An escape makes any character a part of a name.
    (".a\\\u{d7}b", "class", "a\u{d7}b", true), (r".a\d7 b", "class", "a\u{d7}b", true),
];
/// These are no selectors at all, although the class has the same letters.
const REFUSED: &[(&str, &str)] = &[
    (".1a", "1a"), ("#1a", "1a"), (".-1", "-1"), (".-", "-"), (".a\u{d7}b", "a\u{d7}b"), (".a\u{a0}b", "a\u{a0}b"), (".a\u{200b}b", "a\u{200b}b"), (".a\u{2192}b", "a\u{2192}b"), (".\u{e000}", "\u{e000}"), (".a\u{3000}b", "a\u{3000}b"),
    (".a\\\nb", "ab"), (".a:b", "a:b"), (".a/b", "a/b"), ("[title='a\nb']", "a b"), ("[title=1a]", "1a"), ("[title=a b]", "a b"), ("[title=a \\69 x]", "a"), (r".a:\69", "a"), (".a::\\62", "a"), (".a$", "a$"), ("[1a]", "1a"),
];

fn page(attribute: &str, value: &str, sheet: &str) -> (Document, usize) {
    let value = value.replace('&', "&amp;").replace('"', "&quot;");
    let doc = crate::html::parse(&format!("<!doctype html><html><head><link id=file rel=stylesheet href=a.css><style>{sheet}</style></head><body><div {attribute}=\"{value}\">x</div></body></html>"));
    let node = (0..doc.nodes.len()).find(|&node| matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "div")).unwrap();
    (doc, node)
}
fn applies(attribute: &str, value: &str, selector: &str) -> [bool; 3] {
    let rule = format!("{selector}{{width:37px}}");
    let (doc, node) = page(attribute, value, &rule);
    let embedded = compute(&doc, &HashMap::new())[node].width == Length::Px(37.0);
    let (doc, node) = page(attribute, value, "");
    let file = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("file")).unwrap();
    let linked = compute(&doc, &HashMap::from([(file, rule)]))[node].width == Length::Px(37.0);
    let queried = valid_query_selector(selector) && query_first(&doc, selector, &[node], None, &mut 1_000_000).unwrap() == Some(node);
    [embedded, linked, queried]
}

#[test]
fn escapes_in_selectors_stand_for_their_characters() {
    let wrong: Vec<_> = CASES.iter().filter(|(selector, attribute, value, expected)| applies(attribute, value, selector) != [*expected; 3])
        .map(|(selector, attribute, value, _)| (selector, value, applies(attribute, value, selector))).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
    for (selector, ..) in CASES { assert!(valid_query_selector(selector), "{selector}"); }
}

#[test]
fn what_is_no_name_makes_the_whole_selector_invalid() {
    for (selector, value) in REFUSED {
        let attribute = if selector.starts_with('#') { "id" } else if selector.starts_with('[') { "title" } else { "class" };
        assert!(!valid_query_selector(selector), "{selector:?}");
        assert!(!valid_query_selector(&format!("div,{selector}")), "{selector:?}");
        assert_eq!(applies(attribute, value, &format!("div,{selector}")), [false; 3], "{selector:?}");
        // Forgiving lists lose this member only.
        if !selector.contains('\n') { assert_eq!(applies(attribute, value, &format!(":is({selector},div)")), [true; 3], "{selector:?}"); }
    }
}

#[test]
fn the_end_of_a_query_closes_what_is_open() {
    for (selector, value) in [("[title=x", "x"), ("[title='x", "x"), ("[title=\"x\"", "x"), ("div:not(.a", "x"), (":is([title=x", "x"), ("[title=x/*", "x"), ("div/*", "x"), ("[title=\\", "\u{fffd}"), ("[title='x\\", "x")] {
        let (doc, node) = page("title", value, "");
        assert_eq!(query_first(&doc, selector, &[node], None, &mut 1_000_000), Ok(Some(node)), "{selector}");
    }
    // Scripts can give the characters that the reader of a file replaces.
    let (doc, node) = page("class", "a\u{fffd}", "");
    assert_eq!(query_first(&doc, "\r\n.a\0\u{c}", &[node], None, &mut 1_000_000), Ok(Some(node)));
    for selector in ["", " ", "div)", "div]", "[title=", "[", ":not(", ".", "#", ".\\\n", "div,", "/*"] { assert!(!valid_query_selector(selector), "{selector:?}"); }
}

#[test]
fn escapes_do_not_change_the_weight_of_a_selector_or_the_limits() {
    let selector = parse_selector(r"d\69 v#a\:b.c\,d[e\=f='\]']:n\6ft(#\31):\62 efore").unwrap();
    assert_eq!((selector.specificity, selector.target), ((2, 2, 2), SelectorTarget::Before));
    let part = &selector.parts[0];
    assert_eq!((part.tag.as_deref(), part.ids[0].as_str(), part.classes[0].as_str(), part.attributes[0].name.as_str(), part.attributes[0].value.as_deref()), (Some("div"), "a:b", "c,d", "e=f", Some("]")));
    assert!(parse_selector(&format!(".{}", r"\:".repeat(MAX_SELECTOR_BYTES / 2 - 1))).is_some());
    assert!(parse_selector(&format!(".{}", r"\:".repeat(MAX_SELECTOR_BYTES))).is_none());
}
