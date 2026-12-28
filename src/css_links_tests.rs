//! Which sheets of a document count.
use super::*;
use std::collections::HashMap;

fn xml(text: &str) -> Document { crate::html::xml::parse_page(text, None, false, &|| Ok(())).unwrap().0 }

#[test]
fn an_instruction_has_attributes_like_an_element() {
    let read = |text| attributes(text).map(|own| own.into_iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("|"));
    for (text, expected) in [("", ""), (" \n", ""), ("href='a.css'", "href=a.css"), ("href = \"a.css\"\ttype='text/css' ", "href=a.css|type=text/css"),
        ("a='1&amp;2&#x3c;&#51;&quot;&apos;&gt;&lt;'", "a=1&2<3\"'><"), ("x-1=''", "x-1="), ("a='\"' b=\"'\"", "a=\"|b='")] {
        assert_eq!(read(text).as_deref(), Some(expected), "{text}");
    }
    for text in ["href", "href=", "href=a.css", "href='a.css", "href='a.css\"", "a='1'b='2'", "a='1' a='2'", "1='a'", "a='<'", "a='&b;'", "a='&amp'", "a='&#0;'", "a='&#xg;'", "a='&#-1;'", "a='1' b", "='1'", "a:b='1'"] {
        assert_eq!(read(text), None, "{text}");
    }
}

#[test]
fn a_link_or_an_instruction_asks_for_a_sheet() {
    for (attributes, wanted) in [
        ("rel=stylesheet href=a", true), ("rel='x STYLESHEET' href=a", true), ("rel=icon href=a", false), ("href=a", false), ("rel=stylesheet", false),
        ("rel=stylesheet href=a disabled", false), ("rel=stylesheet href=a type=text/less", false), ("rel=stylesheet href=a type=' Text/CSS '", true),
        ("rel=stylesheet href=a type=''", true), ("rel='alternate stylesheet' href=a", false), ("rel='alternate stylesheet' title='' href=a", false),
        ("rel='stylesheet alternate' title=b href=a", true), ("rel=stylesheet href=a media=print", true),
    ] {
        let doc = crate::html::parse(&format!("<link {attributes}>"));
        let node = doc.nodes.iter().position(|node| html::html_name(node) == "link").unwrap();
        assert_eq!(link(&doc, node).is_some(), wanted, "{attributes}");
    }
    let root = "<a xmlns='http://www.w3.org/1999/xhtml'/>";
    for (before, after, wanted) in [
        ("<?xml-stylesheet href='a'?>", "", true), ("<?xml version='1.0'?><!--x--><?xml-stylesheet href='a'?>", "", true), ("", "<?xml-stylesheet href='a'?>", false),
        ("<?xml-style href='a'?>", "", false), ("<?xml-stylesheet href='a' type='text/xsl'?>", "", false), ("<?xml-stylesheet href='a' type='text/css'?>", "", true),
        ("<?xml-stylesheet type='text/css'?>", "", false), ("<?xml-stylesheet href=a?>", "", false), ("<?xml-stylesheet href='a' alternate='yes'?>", "", false),
        ("<?xml-stylesheet href='a' alternate='no'?>", "", true), ("<?xml-stylesheet href='a' alternate='yes' title='b'?>", "", true),
    ] {
        let doc = xml(&format!("{before}{root}{after}"));
        let node = doc.nodes.iter().position(|node| matches!(&node.kind, NodeKind::ProcessingInstruction { target, .. } if target != "xml")).unwrap();
        assert_eq!(link(&doc, node).is_some(), wanted, "{before} {after}");
    }
    let inside = xml("<a xmlns='http://www.w3.org/1999/xhtml'><?xml-stylesheet href='a'?></a>");
    assert!((0..inside.nodes.len()).all(|node| link(&inside, node).is_none()));
}

/// The names of the sheets that count, which are their first selectors.
fn counted(doc: &Document) -> String {
    let files: HashMap<usize, String> = (0..doc.nodes.len()).filter_map(|node| Some((node, format!("{}{{}}", link(doc, node)?.href)))).collect();
    let (sheets, errors, _) = crate::css::accepted_stylesheets(doc, &files);
    assert!(errors.is_empty(), "{errors:?}");
    sheets.iter().map(|(_, text)| text.trim_end_matches("{}")).collect::<Vec<_>>().join(" ")
}

#[test]
fn one_set_of_sheets_with_titles_counts() {
    let link = |href: &str, more: &str| format!("<link rel=stylesheet href={href} {more}>");
    let other = |href: &str, title: &str| format!("<link rel='alternate stylesheet' href={href} title={title}>");
    for (head, expected) in [
        (link("a", "") + &link("b", "title=x") + &link("c", "title=y") + &link("d", "title=x"), "a b d"),
        (other("a", "y") + &link("b", "title=x") + &other("c", "x") + &link("d", ""), "b c d"),
        (other("a", "y") + &other("b", "x"), ""),
        ("<style title=x>a{}</style><style title=y>b{}</style><style>c{}</style>".into(), "a c"),
        ("<style title=x>a{}</style><style title=X>b{}</style>".into(), "a"),
        // A sheet for other media chooses the set too.
        (link("a", "title=x media=print") + &link("b", "title=y") + &link("c", "title=x"), "c"),
        (link("a", "title=x disabled") + &link("b", "title=y"), "b"),
        ("<meta http-equiv=Default-Style content=y>".to_owned() + &link("a", "title=x") + &other("b", "y") + &link("c", ""), "b c"),
        (link("a", "title=x") + &link("b", "title=y") + "<meta http-equiv=default-style content=y>", "b"),
        (link("a", "title=x") + "<meta http-equiv=default-style content=''><meta name=default-style content=y>", "a"),
        (link("a", "title=x") + "<meta http-equiv=default-style content=z>" + &link("b", ""), "b"),
    ] {
        assert_eq!(counted(&crate::html::parse(&format!("<!doctype html><html><head>{head}</head><body></body></html>"))), expected, "{head}");
    }
    // Instructions stand before all elements.
    let page = "<?xml-stylesheet href='a' title='x'?><?xml-stylesheet href='b' title='y'?><?xml-stylesheet href='c'?><html xmlns='http://www.w3.org/1999/xhtml'><head>
        <link rel='stylesheet' href='d'/><link rel='stylesheet' href='e' title='y'/><style title='x'>f{}</style></head></html>";
    assert_eq!(counted(&xml(page)), "a c d f");
}

#[test]
fn nothing_waits_for_an_alternate_sheet() {
    for (attributes, waits) in [("rel=stylesheet href=a", true), ("rel=stylesheet href=a media=print", false), ("rel=stylesheet href=a title=x", true), ("rel='alternate stylesheet' href=a title=x", false)] {
        let doc = crate::html::parse(&format!("<link {attributes}>"));
        let node = doc.nodes.iter().position(|node| html::html_name(node) == "link").unwrap();
        assert_eq!(awaited(&doc, node), waits, "{attributes}");
    }
}
