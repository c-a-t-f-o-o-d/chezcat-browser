//! Grammar, namespaces and errors of XML documents.
use super::*;

pub(super) fn read(source: &str) -> Result<Document, Problem> {
    match parse(source, 10_000, &mut |_| Ok(())) {
        Ok(document) => Ok(document),
        Err(Failure::Malformed(problem)) => Err(problem),
        Err(Failure::Stopped(message)) => panic!("{message}"),
    }
}

fn shown(document: &Document, node: usize, text: &mut String) {
    let entry = &document.nodes[node];
    let named = |uri: &str, qualified: &str| if uri.is_empty() { qualified.to_owned() } else { format!("{{{uri}}}{qualified}") };
    match &entry.kind {
        NodeKind::Element { tag, expanded_name, attrs, .. } => {
            let uri = match element_names::namespace(entry.namespace, expanded_name).unwrap() {
                element_names::NamespaceRef::Null => "",
                element_names::NamespaceRef::Static(uri) => uri,
                element_names::NamespaceRef::Owned(uri) => uri.as_str(),
            };
            let prefix = element_names::prefix(entry.namespace, expanded_name).unwrap().map_or(String::new(), |prefix| format!("{}:", prefix.as_str()));
            *text += &format!("<{}", named(uri, &format!("{prefix}{tag}")));
            for attr in attrs {
                *text += &format!(" {}={:?}", named(attr.name.namespace_uri().map_or("", |uri| uri.as_str()), attr.name.qualified.as_str()), attr.value.as_str());
            }
            *text += ">";
            for &child in &entry.children { shown(document, child, text); }
            *text += "</>";
        }
        NodeKind::Text(data) => *text += &format!("{:?}", data.as_str()),
        NodeKind::Cdata(data) => *text += &format!("[{:?}]", data.as_str()),
        NodeKind::Comment(data) => *text += &format!("<!--{}-->", data.as_str()),
        NodeKind::ProcessingInstruction { target, data } => *text += &format!("<?{target}|{}?>", data.as_str()),
        NodeKind::DocumentType(data) => *text += &format!("<!{}|{}|{}>", data.name.as_str(), data.public_id.as_str(), data.system_id.as_str()),
        NodeKind::DocumentFragment => unreachable!(),
    }
}

/// Every node with its namespace, in one line.
pub(super) fn tree(source: &str) -> String {
    let document = read(source).unwrap_or_else(|problem| panic!("{source}: {problem:?}"));
    assert_eq!(document.kind, DocumentKind::Xml);
    let mut text = String::new();
    for &child in &document.nodes[0].children { shown(&document, child, &mut text); }
    text
}

pub(super) fn message(source: &str) -> String {
    match read(source) { Ok(_) => panic!("accepted: {source}"), Err(problem) => problem.message }
}

/// Each source is refused with a message that contains the words before it.
pub(super) fn refused(cases: &[(&str, &str)]) {
    for (words, source) in cases {
        let message = message(source);
        assert!(message.contains(words), "{source}: {message}");
    }
}

#[test]
fn elements_attributes_and_text_keep_their_exact_names_and_order() {
    assert_eq!(tree("<Root a='1' B=\"it's\"><Item/><item >x</item ></Root>"), r#"<Root a="1" B="it's"><Item></><item>"x"</></>"#);
    assert_eq!(tree("<a\n  b = '1'\t/>"), r#"<a b="1"></>"#);
    // Names are not limited to ASCII, and nothing is implied or closed.
    assert_eq!(tree("<étage 数='x'><p><p/></p></étage>"), r#"<étage 数="x"><p><p></></></>"#);
    assert_eq!(tree("<html><br/>text</html>"), r#"<html><br></>"text"</>"#);
    refused(&[
        ("does not match", "<a><b></a></b>"), ("does not match", "<a></A>"), ("too early", "<a><b></b>"), ("no start tag", "<a/></a>"),
        ("quoted value", "<a b=c/>"), ("\"=\"", "<a b/>"), ("White space", "<a b='1'c='2'/>"), ("given twice", "<a b='1' b='2'/>"),
        ("not contain \"<\"", "<a b='<'/>"), ("too early", "<a b='1"), ("too early", "<a"), ("name", "< a/>"), ("name", "<1a/>"), ("not a name", "<-a/>"),
        ("\">\"", "<a></a b='1'>"), ("\"/>\"", "<a / >"), ("too early", "<a /"),
    ]);
}

#[test]
fn a_document_has_one_element_and_only_markup_around_it() {
    assert_eq!(tree(" <!--a--> <?b c?>\n<r/>\n<!--d--><?e?> "), "<!--a--><?b|c?><r></><!--d--><?e|?>");
    refused(&[
        ("too early", ""), ("too early", "  "), ("too early", "<!--a-->"), ("only one", "<a/><b/>"), ("only inside", "x<a/>"), ("only inside", "<a/>x"),
        ("only inside", "<a/>&#32;"), ("only inside", "&amp;<a/>"), ("only inside", "<![CDATA[ ]]><a/>"), ("only inside", "<a/><![CDATA[]]>"),
        ("before the document element", "<a/><!DOCTYPE a>"), ("before the document element", "<!DOCTYPE a><!DOCTYPE a><a/>"),
        ("before the document element", "<a><!DOCTYPE a></a>"), ("not allowed here", "<a><!ELEMENT a ANY></a>"), ("too early", "<a><![CDA"),
    ]);
}

#[test]
fn an_xml_declaration_has_a_fixed_form_at_the_very_start() {
    for start in ["<?xml version='1.0'?>", "<?xml version=\"1.0\" encoding='UTF-8' ?>", "<?xml version = '1.0' standalone = \"no\"?>",
        "<?xml\n version='1.0' encoding=\"iso-8859-1\" standalone='yes'?>", "<?xml version='1.7'?>", "\u{FEFF}<?xml version='1.0'?>", "\u{FEFF}"] {
        assert_eq!(tree(&format!("{start}<a/>")), "<a></>", "{start}");
    }
    refused(&[
        ("only at the start", " <?xml version='1.0'?><a/>"), ("only at the start", "<a><?xml version='1.0'?></a>"), ("only at the start", "<a><?XmL b?></a>"),
        ("XML 1.1 is not supported", "<?xml version='1.1'?><a/>"), ("not a version", "<?xml version='2.0'?><a/>"), ("not a version", "<?xml version='1.'?><a/>"),
        ("\"version\"", "<?xml encoding='utf-8'?><a/>"), ("\"version\"", "<?xml ?><a/>"), ("\"?>\"", "<?xml version='1.0' standalone='no' encoding='utf-8'?><a/>"),
        ("\"?>\"", "<?xml version='1.0'encoding='utf-8'?><a/>"), ("quoted value", "<?xml version=1.0?><a/>"), ("name of an encoding", "<?xml version='1.0' encoding='8bit'?><a/>"),
        ("name of an encoding", "<?xml version='1.0' encoding='utf 8'?><a/>"), ("\"yes\" or \"no\"", "<?xml version='1.0' standalone='YES'?><a/>"),
        ("\"?>\"", "<?xml version='1.0' version='1.0'?><a/>"), ("\"?>\"", "<?xml version='1.0'><a/>"), ("too early", "<?xml version='1.0"),
    ]);
    // Another target that begins with the same letters is an instruction.
    assert_eq!(tree("<?xml-stylesheet href='a.css'?><a/>"), "<?xml-stylesheet|href='a.css'?><a></>");
}

#[test]
fn only_the_characters_of_xml_are_accepted_wherever_they_come() {
    assert_eq!(tree("<a b='\u{7F}\u{85}'>\t\u{D7FF}\u{E000}\u{FFFD}\u{10FFFF}</a>"), format!("<a b={:?}>{:?}</>", "\u{7F}\u{85}", "\t\u{D7FF}\u{E000}\u{FFFD}\u{10FFFF}"));
    for ch in ['\0', '\u{1}', '\u{8}', '\u{B}', '\u{C}', '\u{E}', '\u{1F}', '\u{FFFE}', '\u{FFFF}'] {
        for source in [format!("<a>{ch}</a>"), format!("<a b='{ch}'/>"), format!("<!--{ch}--><a/>"), format!("<a><![CDATA[{ch}]]></a>"),
            format!("<?b {ch}?><a/>"), format!("<a/>{ch}"), format!("{ch}<a/>"), format!("<!DOCTYPE a [<!ENTITY b '{ch}'>]><a/>")] {
            assert!(message(&source).contains("character that is not allowed"), "{source:?}");
        }
    }
    // The error that comes first is the one that counts.
    assert_eq!(message("<a></b>\0"), "The end tag \"b\" does not match the start tag \"a\".");
}

#[test]
fn line_ends_become_line_feeds_before_anything_is_read() {
    assert_eq!(tree("<a>1\r\n2\r3\n4\r\r\n5</a>"), r#"<a>"1\n2\n3\n4\n\n5"</>"#);
    assert_eq!(tree("<a><![CDATA[\r\n]]><!--\r--><?b c\r\nd?></a>"), "<a>[\"\\n\"]<!--\n--><?b|c\nd?></>");
    // A reference is not a line end of the source.
    assert_eq!(tree("<a b='x\r\ny&#13;&#10;z'>&#xD;&#xA;</a>"), r#"<a b="x y\r\nz">"\r\n"</>"#);
    assert_eq!(tree("<!DOCTYPE a [<!ENTITY e '1\r\n2\r3'>]><a>&e;</a>"), r#"<!a||><a>"1\n2\n3"</>"#);
}

#[test]
fn comments_and_instructions_are_kept_without_reading_their_text() {
    assert_eq!(tree("<a><!----><!-- <b> &c; ]]> - --></a>"), "<a><!----><!-- <b> &c; ]]> - --></>");
    assert_eq!(tree("<a><?php echo '<b>' & 1 ? > ?><?x   y  ?><?z?></a>"), "<a><?php|echo '<b>' & 1 ? > ?><?x|y  ?><?z|?></>");
    refused(&[
        ("must not contain \"--\"", "<a><!-- a -- b --></a>"), ("must not contain \"--\"", "<a><!--a---></a>"), ("too early", "<a><!--a</a>"), ("too early", "<a><!--a--"),
        ("too early", "<a><!-"), ("name is missing", "<a><? b?></a>"), ("White space", "<a><?b+c?></a>"), ("too early", "<a><?b c></a>"), ("colon", "<a><?b:c d?></a>"),
    ]);
}

#[test]
fn cdata_sections_are_nodes_of_their_own() {
    assert_eq!(tree("<a>1<![CDATA[<b>&c;]] ]>]]>2</a>"), r#"<a>"1"["<b>&c;]] ]>"]"2"</>"#);
    assert_eq!(tree("<a><![CDATA[]]><![CDATA[]]]]></a>"), r#"<a>[""]["]]"]</>"#);
    refused(&[("too early", "<a><![CDATA[x</a>"), ("not allowed here", "<a><![cdata[x]]></a>"), ("not contain \"]]>\"", "<a>x]]>y</a>"), ("not allowed here", "<a><![CDATA [x]]></a>")]);
}

#[test]
fn references_name_characters_or_known_entities() {
    assert_eq!(tree("<a b='&lt;&amp;&gt;&quot;&apos;&#38;'>x&lt;&#60;&#x3c;&#x3C;&#x1F600;&#0000065;y</a>"), format!("<a b={:?}>{:?}</>", "<&>\"'&", "x<<<<\u{1F600}Ay"));
    assert_eq!(tree("<a>&#x10FFFF;&#9;</a>"), format!("<a>{:?}</>", "\u{10FFFF}\t"));
    for reference in ["&#0;", "&#x0;", "&#11;", "&#xD800;", "&#xDFFF;", "&#xFFFE;", "&#x110000;", "&#99999999999999999999;"] {
        for source in [format!("<a>{reference}</a>"), format!("<a b='{reference}'/>")] { assert!(message(&source).contains("names a character that is not allowed"), "{source}"); }
    }
    refused(&[
        ("not complete", "<a>&#;</a>"), ("not complete", "<a>&#x;</a>"), ("not complete", "<a>&#65</a>"), ("not complete", "<a>&#X41;</a>"), ("not complete", "<a>&#4a;</a>"),
        ("must begin a reference", "<a>a & b</a>"), ("must begin a reference", "<a>&</a>"), ("no semicolon", "<a>&amp</a>"), ("no semicolon", "<a b='&lt x'/>"),
        ("must begin a reference", "<a b='&'/>"), ("not declared", "<a>&nbsp;</a>"), ("not declared", "<a b='&copy;'/>"), ("not declared", "<a>&AMP;</a>"), ("colon", "<a>&b:c;</a>"),
    ]);
}

#[test]
fn prefixes_and_defaults_apply_to_the_element_that_declares_them_and_below() {
    assert_eq!(tree("<a xmlns='u'><b/><c xmlns='v'><d/></c><e/></a>"),
        r#"<{u}a {http://www.w3.org/2000/xmlns/}xmlns="u"><{u}b></><{v}c {http://www.w3.org/2000/xmlns/}xmlns="v"><{v}d></></><{u}e></></>"#);
    assert_eq!(tree("<p:a xmlns:p='u'><p:b xmlns:p='v'/><p:c/></p:a>"),
        r#"<{u}p:a {http://www.w3.org/2000/xmlns/}xmlns:p="u"><{v}p:b {http://www.w3.org/2000/xmlns/}xmlns:p="v"></><{u}p:c></></>"#);
    // The empty default leaves the prefixes alone.
    assert_eq!(tree("<a xmlns='u' xmlns:p='v'><b xmlns=''><c/><p:d/></b><e/></a>"),
        concat!(r#"<{u}a {http://www.w3.org/2000/xmlns/}xmlns="u" {http://www.w3.org/2000/xmlns/}xmlns:p="v"><b {http://www.w3.org/2000/xmlns/}xmlns=""><c></>"#, r#"<{v}p:d></></><{u}e></></>"#));
    // A declaration counts for the whole tag that it is in.
    assert_eq!(tree("<p:a p:b='1' xmlns:p='u'/>"), r#"<{u}p:a {u}p:b="1" {http://www.w3.org/2000/xmlns/}xmlns:p="u"></>"#);
    refused(&[("no namespace", "<p:a/>"), ("no namespace", "<a p:b='1'/>"), ("no namespace", "<a><b xmlns:p='u'/><p:c/></a>"), ("no namespace", "<a xmlns:P='u'><p:c/></a>")]);
}

#[test]
fn attributes_without_a_prefix_have_no_namespace() {
    assert_eq!(tree("<a xmlns='u' xmlns:p='u' b='1' p:b='2'/>"),
        r#"<{u}a {http://www.w3.org/2000/xmlns/}xmlns="u" {http://www.w3.org/2000/xmlns/}xmlns:p="u" b="1" {u}p:b="2"></>"#);
    refused(&[
        ("twice in one namespace", "<a xmlns:p='u' xmlns:q='u' p:b='1' q:b='1'/>"), ("twice in one namespace", "<a xmlns:p='u' p:b=''><c xmlns:q='u' p:b='1' q:b='2'/></a>"),
        ("one prefix", "<a:b:c xmlns:a='u'/>"), ("one prefix", "<a b:='1'/>"), ("one prefix", "<a :b='1'/>"), ("one prefix", "<:a/>"), ("one prefix", "<a b:1='1' xmlns:b='u'/>"),
    ]);
    // The namespaces are compared as text, character by character.
    assert!(read("<a xmlns:p='u' xmlns:q='U' p:b='1' q:b='1'/>").is_ok());
    assert!(read("<a xmlns:p='u' xmlns:q='u' p:b='1' q:c='1'/>").is_ok());
}

#[test]
fn the_prefixes_xml_and_xmlns_are_reserved() {
    assert_eq!(tree("<a xml:lang='en' xml:space='preserve'/>"), r#"<a {http://www.w3.org/XML/1998/namespace}xml:lang="en" {http://www.w3.org/XML/1998/namespace}xml:space="preserve"></>"#);
    assert_eq!(tree("<xml:a xmlns:xml='http://www.w3.org/XML/1998/namespace'/>"),
        r#"<{http://www.w3.org/XML/1998/namespace}xml:a {http://www.w3.org/2000/xmlns/}xmlns:xml="http://www.w3.org/XML/1998/namespace"></>"#);
    // Other names that begin so are no error.
    assert!(read("<xmla xmlfoo='1' xmlns:xmlp='u' xmlp:b='1'/>").is_ok());
    refused(&[
        ("reserved", "<a xmlns:xml='u'/>"), ("reserved", "<a xmlns:p='http://www.w3.org/XML/1998/namespace'/>"), ("reserved", "<a xmlns='http://www.w3.org/XML/1998/namespace'/>"),
        ("reserved", "<a xmlns:xmlns='http://www.w3.org/2000/xmlns/'/>"), ("reserved", "<a xmlns:p='http://www.w3.org/2000/xmlns/'/>"),
        ("reserved", "<a xmlns='http://www.w3.org/2000/xmlns/'/>"), ("prefix \"xmlns\"", "<xmlns:a/>"), ("names no namespace", "<a xmlns:p=''/>"),
    ]);
}

#[test]
fn known_namespaces_give_the_elements_of_pages_and_drawings() {
    let document = read("<html xmlns='http://www.w3.org/1999/xhtml'><DIV id='x'/><svg xmlns='http://www.w3.org/2000/svg'><linearGradient/></svg><math xmlns='http://www.w3.org/1998/Math/MathML'/></html>").unwrap();
    let found: Vec<_> = document.nodes.iter().skip(1).map(|node| match &node.kind { NodeKind::Element { tag, .. } => (tag.as_str(), node.namespace), _ => unreachable!() }).collect();
    assert_eq!(found, [("html", Namespace::Html), ("DIV", Namespace::Html), ("svg", Namespace::Svg), ("linearGradient", Namespace::Svg), ("math", Namespace::Other)]);
    assert!(matches!(&document.nodes[2].kind, NodeKind::Element { id: Some(id), .. } if id == "x"));
}

#[test]
fn an_error_tells_where_reading_stopped() {
    let problem = read("<a>\n  <b>é</c>\n</a>").unwrap_err();
    assert_eq!((problem.line, problem.message.as_str()), (2, "The end tag \"c\" does not match the start tag \"b\"."));
    assert!((9..=10).contains(&problem.column), "{problem:?}");
    assert_eq!(read("").unwrap_err(), Problem { message: ENDED.into(), line: 1, column: 1 });
    let document = error_document(&problem).unwrap();
    assert_eq!((document.kind, document.nodes.len()), (DocumentKind::Xml, 3));
    let mut text = String::new();
    shown(&document, 1, &mut text);
    assert!(text.starts_with("<{http://www.mozilla.org/newlayout/xml/parsererror.xml}parsererror>\"XML error on line 2 at column "), "{text}");
}

#[test]
fn limits_and_cancellation_are_no_errors_of_the_document() {
    let stopped = |source: &str, limit, work: usize| {
        let mut left = work;
        match parse(source, limit, &mut |units| { left = left.checked_sub(units).ok_or("no work left")?; Ok(()) }) {
            Err(Failure::Stopped(message)) => message, other => panic!("{other:?}"),
        }
    };
    assert!(stopped("<a><b/><c/></a>", 3, 1000).contains("node limit"));
    assert_eq!(stopped(&format!("<a>{}</a>", "<b/>".repeat(1000)), 10_000, 6000), "no work left");
    let nested = |count: usize| "<a>".repeat(count) + &"</a>".repeat(count);
    assert!(stopped(&nested(10_000), 10_000, usize::MAX).contains("node limit"));
    // Neither deep nor long input nor many bindings need more of the native stack.
    std::thread::Builder::new().stack_size(128 * 1024).spawn(move || {
        assert_eq!(parse(&nested(9_999), 10_000, &mut |_| Ok(())).unwrap().nodes.len(), 10_000);
        let wide = format!("<a>{}</a>", "<b xmlns:p='u' p:c='1'>x</b>".repeat(5000));
        assert_eq!(parse(&wide, 20_000, &mut |_| Ok(())).unwrap().nodes.len(), 10_002);
    }).unwrap().join().unwrap();
}
