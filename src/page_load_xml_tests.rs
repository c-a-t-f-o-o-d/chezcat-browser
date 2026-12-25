//! XHTML, SVG and other XML documents from received bytes to a page.
use super::*;
use crate::text_codec::Encoding;

const XHTML: &str = "http://www.w3.org/1999/xhtml";

fn xml(content_type: &str, body: &[u8]) -> ReceivedDocument {
    ReceivedDocument { kind: DocumentKind::Xml, content_type: content_type.into(), document_type: "application/xhtml+xml".into(), ..document(body) }
}
fn page(body: &str) -> Loaded { open_with(xml("", body.as_bytes()), &LoadOptions::default()).unwrap() }
fn find(document: &html::Document, id: &str) -> usize {
    (0..document.nodes.len()).find(|&node| document.attr(node, "id") == Some(id)).unwrap()
}
fn text(document: &html::Document) -> String {
    document.nodes.iter().filter_map(|node| match &node.kind { NodeKind::Text(text) => Some(text.as_str()), _ => None }).collect()
}
/// The message of the document that stands for a wrong input.
fn error(loaded: &Loaded) -> String {
    let root = loaded.document.nodes[0].children[0];
    assert!(matches!(&loaded.document.nodes[root].kind, NodeKind::Element { tag, .. } if tag == "parsererror"), "{}", text(&loaded.document));
    let message = text(&loaded.document);
    assert!(loaded.events.contains(&message), "{message}");
    message
}

#[test]
fn local_files_in_the_xml_syntax_open_through_the_xml_parser() {
    let files = Files::new("xml-files");
    for (name, kind) in [("a.xhtml", "application/xhtml+xml"), ("b.XHT", "application/xhtml+xml"), ("c.svg", "image/svg+xml"), ("d.xml", "text/xml")] {
        let received = files.received(name, b"<Root xmlns='urn:r'><Child/></Root>").unwrap();
        assert_eq!((received.kind, &received.document_type[..]), (DocumentKind::Xml, kind), "{name}");
        let loaded = open_with(received, &LoadOptions::default()).unwrap();
        assert_eq!((loaded.document.kind, &loaded.document.content_type[..]), (html::DocumentKind::Xml, kind));
        assert!(loaded.raw.starts_with("<Root"));
        // No html, head or body element appears, and names keep their case.
        let names: Vec<_> = loaded.document.nodes.iter().skip(1).map(|node| match &node.kind { NodeKind::Element { tag, .. } => tag.as_str(), _ => "" }).collect();
        assert_eq!(names, ["Root", "Child"], "{name}");
    }
    // The same bytes under another name are HTML.
    let loaded = open_with(files.received("e.html", b"<Root/>").unwrap(), &LoadOptions::default()).unwrap();
    assert_eq!(loaded.document.kind, html::DocumentKind::Html);
}

#[test]
fn the_encoding_of_an_xml_page_follows_mark_header_signature_and_declaration() {
    let utf16 = |big: bool, text: &str| text.encode_utf16().flat_map(|unit| if big { unit.to_be_bytes() } else { unit.to_le_bytes() }).collect::<Vec<_>>();
    let latin = b"<?xml version='1.0' encoding='windows-1252'?><a>\x80</a>";
    let marked = [&b"\xef\xbb\xbf"[..], "<?xml version='1.0' encoding='windows-1252'?><a>\u{20ac}</a>".as_bytes()].concat();
    let named = "<?xml version='1.0' encoding='utf-16'?><a>\u{20ac}</a>";
    for (header, bytes, encoding) in [
        ("text/xml", latin.to_vec(), Encoding::WINDOWS1252),
        ("text/xml; charset=windows-1252", b"<?xml version='1.0' encoding='utf-8'?><a>\x80</a>".to_vec(), Encoding::WINDOWS1252),
        ("text/xml; charset=windows-1252", marked, Encoding::UTF8),
        // An unknown name in the header does not count.
        ("text/xml; charset=nothing", latin.to_vec(), Encoding::WINDOWS1252),
        ("", utf16(true, named), Encoding::UTF16BE),
        ("", utf16(false, named), Encoding::UTF16LE),
        ("", utf16(true, &format!("\u{feff}{named}")), Encoding::UTF16BE),
        // The declaration was readable, so the text cannot be in UTF-16.
        ("", named.as_bytes().to_vec(), Encoding::UTF8),
        ("", "<a>\u{20ac}</a>".as_bytes().to_vec(), Encoding::UTF8),
    ] {
        let loaded = open_with(xml(header, &bytes), &LoadOptions::default()).unwrap();
        assert_eq!((loaded.document.encoding, &text(&loaded.document)[..]), (encoding, "\u{20ac}"), "{header} {bytes:?}");
    }
}

#[test]
fn bytes_that_are_no_text_are_errors_with_their_place() {
    let broken = |bytes: &[u8]| error(&open_with(xml("", bytes), &LoadOptions::default()).unwrap());
    assert_eq!(broken(b"<a>\n<b/>x\xffy</a>"), "XML error on line 2 at column 6: The input contains bytes that are not valid in UTF-8.");
    // What is wrong before that place counts first.
    assert_eq!(broken(b"<a></b>\xff"), "XML error on line 1 at column 7: The end tag \"b\" does not match the start tag \"a\".");
    // The replacement character itself is an ordinary character.
    assert_eq!(text(&page("<a>\u{fffd}</a>").document), "\u{fffd}");
    assert_eq!(broken(b"<?xml version='1.0' encoding='nothing'?><a/>"), "XML error on line 1 at column 1: The encoding \"nothing\" is not known.");
    // A document in an encoding with a mark for every byte still has its limit.
    assert!(open_with(ReceivedDocument { text_limit: 4, ..xml("", b"<ab/>") }, &LoadOptions::default()).is_err());
}

#[test]
fn a_wrong_xml_page_shows_its_error_and_runs_nothing() {
    let source = "<html xmlns='http://www.w3.org/1999/xhtml'><head><title>Whole</title><script>var ran</script></head><body><p>text</body></html>";
    for (javascript, name) in [(true, "with scripts"), (false, "without scripts")] {
        let loaded = open_with(xml("", source.as_bytes()), &LoadOptions { javascript, ..LoadOptions::default() }).unwrap();
        assert_eq!(error(&loaded), "XML error on line 1 at column 120: The end tag \"body\" does not match the start tag \"p\".", "{name}");
        assert_eq!((&loaded.document.title[..], &loaded.raw[..]), ("", source), "{name}");
        assert!(loaded.document.nodes.iter().all(|node| html::resource_name(node) != "script"), "{name}");
    }
    // The next document is not affected.
    assert_eq!(page(&source.replace("<p>text", "<p>text</p>")).document.title, "Whole");
}

#[test]
fn xhtml_pages_use_their_policy_base_and_title() {
    let source = format!("<html xmlns='{XHTML}'><head><title> A
        name </title><meta http-equiv='Content-Security-Policy' content=\"img-src 'none'\"/><base href='/b/'/></head><body><details name='g' open='open' id='one'/><details name='g' open='open' id='two'/><noscript><i id='inside'/></noscript></body></html>");
    let location = Location { url: Some(navigation::address("https://example.test/a/page", &Location::home()).unwrap().url.unwrap()), path: None, root: None, fragment: None };
    let loaded = open_with(ReceivedDocument { location: location.clone(), ..xml("", source.as_bytes()) }, &LoadOptions::default()).unwrap();
    assert_eq!(loaded.document.title, "A name");
    assert_eq!(loaded.base.display(), "https://example.test/b/");
    assert_ne!(loaded.csp, csp::PolicySet::new(&location));
    assert_eq!([find(&loaded.document, "one"), find(&loaded.document, "two")].map(|node| loaded.document.attr(node, "open").is_some()), [true, false]);
    // Names in another namespace are not the HTML elements.
    let other = page("<html><head><title>No</title><base href='/b/'/></head></html>");
    assert_eq!((&other.document.title[..], other.base_is_document_url), ("", true));
    // The title of a drawing is a child of its outermost element.
    let svg = "<svg xmlns='http://www.w3.org/2000/svg'><g><title>Part</title></g><title>Whole</title></svg>";
    assert_eq!(page(svg).document.title, "Whole");
    assert_eq!(page(&svg.replace("<title>Whole</title>", "")).document.title, "");
}

#[test]
fn xhtml_document_types_declare_the_names_of_html() {
    let source = |public: &str, more: &str, body: &str| format!("<!DOCTYPE html PUBLIC \"{public}\" \"https://unrequested.invalid/x.dtd\"{more}><html xmlns='{XHTML}' title='&copy;'>{body}</html>");
    for public in [
        "-//W3C//DTD XHTML 1.0 Transitional//EN", "-//W3C//DTD XHTML 1.1//EN", "-//W3C//DTD XHTML 1.0 Strict//EN",
        "-//W3C//DTD XHTML 1.0 Frameset//EN", "-//W3C//DTD XHTML Basic 1.0//EN", "-//W3C//DTD XHTML 1.1 plus MathML 2.0//EN",
        "-//W3C//DTD XHTML 1.1 plus MathML 2.0 plus SVG 1.1//EN", "-//W3C//DTD MathML 2.0//EN", "-//WAPFORUM//DTD XHTML Mobile 1.0//EN",
        "-//WAPFORUM//DTD XHTML Mobile 1.1//EN", "-//WAPFORUM//DTD XHTML Mobile 1.2//EN", " -//W3C//DTD  XHTML 1.1//EN\n",
    ] {
        // One character, two characters, and characters that begin markup.
        let loaded = page(&source(public, "", "&nbsp;&ngE;&AMP;&LT;&nvlt;b&amp;"));
        assert_eq!(text(&loaded.document), "\u{a0}\u{2267}\u{338}&<<\u{20d2}b&", "{public}");
        let root = *loaded.document.nodes[0].children.last().unwrap();
        assert_eq!(loaded.document.attr(root, "title"), Some("\u{a9}"), "{public}");
        // The declared names are known, so another one is an error.
        assert!(error(&page(&source(public, "", "&nothing;"))).ends_with("The entity \"nothing\" is not declared."));
        assert!(error(&page(&source(public, "", "&NBSP;"))).ends_with("The entity \"NBSP\" is not declared."));
    }
    let strict = "-//W3C//DTD XHTML 1.0 Strict//EN";
    // The document's own declaration counts first.
    assert_eq!(text(&page(&source(strict, " [<!ENTITY nbsp 'own'>]", "&nbsp;&reg;")).document), "own\u{ae}");
    // A document that stands alone declares its names itself.
    let alone = format!("<?xml version='1.0' standalone='yes'?>{}", source(strict, "", "&nbsp;"));
    assert!(error(&page(&alone)).ends_with("is not declared."));
    // Other identifiers mean an unread file, whose names stay unknown.
    for public in ["-//W3C//DTD XHTML 2.0//EN", "-//w3c//DTD XHTML 1.1//EN", "-//W3C//DTD SVG 1.1//EN", ""] {
        assert_eq!(text(&page(&source(public, "", "a&nbsp;b")).document), "ab", "{public}");
    }
    // No document type, no names.
    assert!(error(&page("<a>&nbsp;</a>")).ends_with("The entity \"nbsp\" is not declared."));
    // A parameter entity with the same identifier declares them too.
    let parameter = |public: &str| format!("<!DOCTYPE a [<!ENTITY copy 'first'><!ENTITY % names PUBLIC '{public}' 'https://unrequested.invalid/n'>%names;<!ENTITY reg 'late'>]><a>&copy;&reg;&nbsp;</a>");
    assert_eq!(text(&page(&parameter(strict)).document), "first\u{ae}\u{a0}");
    assert_eq!(text(&page(&parameter("-//W3C//ENTITIES Latin 1 for XHTML//EN")).document), "first");
}

#[test]
fn a_log_shows_the_document_up_to_each_script() {
    let source = format!("<html xmlns='{XHTML}' xmlns:s='http://www.w3.org/2000/svg'><p/><script id='one'>1</script>text<s:script id='two'/><i><script id='three'/></i><b/></html>");
    let mut loaded = page(&source);
    let nodes = |document: &html::Document| document.nodes.iter().enumerate().filter(|&(node, _)| document.nodes.connected(node))
        .map(|(_, node)| match &node.kind { NodeKind::Element { tag, .. } => tag.as_str(), NodeKind::Text(text) => text.as_str(), _ => "" }.to_owned()).collect::<Vec<_>>().join(" ");
    let scripts = ["one", "two", "three"].map(|id| find(&loaded.document, id));
    assert!(scripts.iter().all(|&script| loaded.document.nodes.logs_script(script)));
    let whole = nodes(&loaded.document);
    loaded.document.nodes.rewind_to_script(scripts[0]);
    assert_eq!(nodes(&loaded.document), "#document html p script 1");
    for (script, expected) in [(Some(scripts[1]), "#document html p script 1 text script"), (Some(scripts[2]), "#document html p script 1 text script i script"), (None, &whole[..])] {
        loaded.document.nodes.replay_to_script(script, &mut |_, _| {});
        assert_eq!(nodes(&loaded.document), expected);
    }
    // Nothing is written down for a page that runs no scripts.
    let quiet = open_with(xml("", source.as_bytes()), &LoadOptions { javascript: false, ..LoadOptions::default() }).unwrap();
    assert!(!quiet.document.nodes.logs_script(find(&quiet.document, "one")));
}
