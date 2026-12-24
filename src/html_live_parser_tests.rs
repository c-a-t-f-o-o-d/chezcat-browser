use super::*;
use crate::html::parse_loaded_document_with_scripting;

fn load(source: &str) -> Document { parse_loaded_document_with_scripting(source, true, &|| Ok(())).unwrap() }

/// The tree in a form that does not depend on the numbers of the nodes.
fn outline(doc: &Document, node: usize, text: &mut String) {
    match &doc.nodes[node].kind {
        NodeKind::Element { tag, attrs, .. } => {
            text.push_str(&format!("<{tag}"));
            for attr in attrs { text.push_str(&format!(" {}={:?}", attr.name.qualified.as_str(), attr.value.as_str())); }
            text.push('>');
        }
        NodeKind::Text(data) => text.push_str(&format!("{:?}", data.as_str())),
        other => text.push_str(&format!("[{other:?}]")),
    }
    text.push('(');
    for &child in &doc.nodes[node].children { outline(doc, child, text); }
    text.push(')');
}

fn shown(doc: &Document) -> String { let mut text = String::new(); outline(doc, 0, &mut text); text }

fn scripts(doc: &Document) -> Vec<usize> {
    let mut found = Vec::new();
    let mut open = vec![0];
    while let Some(node) = open.pop() {
        if matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "script") { found.push(node); }
        open.extend(doc.nodes[node].children.iter().rev());
    }
    found
}

/// Stop at the first script, and take up the parser there.
fn paused(source: &str) -> (Document, LiveParser) {
    let mut doc = load(source);
    let script = scripts(&doc)[0];
    doc.nodes.rewind_to_script(script);
    let parser = LiveParser::resume(doc.nodes.end_log().unwrap(), script, MAX_LOADED_DOCUMENT_NODES).unwrap();
    (doc, parser)
}

/// Write a text piece by piece, without running the scripts in it.
fn write(doc: &mut Document, parser: &mut LiveParser, mut text: &str) {
    while let Some((_, used)) = parser.write(doc, text).unwrap() { text = &text[used..]; }
}

fn rest(doc: &mut Document, parser: &mut LiveParser) { while parser.advance(doc).unwrap().is_some() {} }

const SCRIPT: &str = "<script>w()</script>";

#[test]
fn written_text_is_parsed_as_if_it_stood_after_the_script() {
    for (before, written, after) in [
        ("<!doctype html><body><p>a", "<b>w</b>", "<i>r</i></p><p>s"),
        ("<body><p>a", "", "b<p>c"),
        ("<body><div>", "<ul><li>one", "<li>two</ul></div>after"),
        ("<body><table><tr><td>", "<b>x<td>y", "z</b><tr><td>q</table>end"),
        ("<body><table><tr>", "loose<td>", "cell</table>t"),
        ("<body><b><p>", "</b>x", "y</p>z"),
        ("<body>", "<di", "v class=x>in</div>out"),
        ("<body>", "&am", "p; &lt"),
        ("<body>", "a\r", "\nb"),
        ("<body>", "<!-- open ", "<p>hidden</p>--><p>seen"),
        ("<body>", "<textarea>\n", "<b>raw</b></textarea><b>bold"),
        ("<body>", "<style>p{}", "</style><p>x"),
        ("<body>", "<a href=1>", "<a href=2>x</a>y"),
        ("<head><title>t</title>", "<meta name=a><p>body", "<title>u</title><p>q"),
        ("", "<title>w</title>", "<title>r</title><body class=k>x"),
        ("<body a=1>", "<body b=2 a=3>", "<body c=4>x</body><p>y"),
        ("<body><svg><g>", "<path d=m>", "<circle></g></svg><p>q"),
        ("<body><select>", "<option>a", "<option>b</select>c"),
        ("<body><template>", "<td>x", "</template>y"),
        ("<body><p>1", "<script>2</script><p>3<script>4</script>5", "<script>6</script>7"),
        ("<body><p>é", "<i>ü", "ö</i>ä"),
        ("<body>", "<plaintext>", "<p>x</p>"),
        ("<body>", "</body>", "<p>x</html>y"),
    ] {
        let source = format!("{before}{SCRIPT}{after}");
        let expected = load(&format!("{before}{SCRIPT}{written}{after}"));
        for size in [1, 2, 3, usize::MAX] {
            let (mut doc, mut parser) = paused(&source);
            let mut pieces = Vec::new();
            for (at, ch) in written.char_indices() {
                if pieces.is_empty() || at.checked_rem(size).unwrap() == 0 { pieces.push(String::new()); }
                pieces.last_mut().unwrap().push(ch);
            }
            for piece in &pieces { write(&mut doc, &mut parser, piece); }
            rest(&mut doc, &mut parser);
            assert_eq!(shown(&doc), shown(&expected), "{source} with {pieces:?}");
            assert_eq!((doc.title.as_str(), doc.mode), (expected.title.as_str(), expected.mode), "{source}");
        }
    }
}

#[test]
fn written_text_is_in_place_before_the_source_goes_on() {
    let (mut doc, mut parser) = paused(&format!("<body><p id=a>a{SCRIPT}<p id=b>b"));
    write(&mut doc, &mut parser, "<p id=w>w<i>x");
    let mut expected = String::new();
    outline(&load(&format!("<body><p id=a>a{SCRIPT}<p id=w>w<i>x")), 0, &mut expected);
    assert_eq!(shown(&doc), expected);
    let open = doc.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "i")).unwrap();
    assert!(parser.is_open(open) && !parser.is_open(scripts(&doc)[0]));
    rest(&mut doc, &mut parser);
}

#[test]
fn elements_of_the_source_keep_their_numbers() {
    let source = format!("<body><p>a{SCRIPT}<img id=i src=x><script id=s>s()</script><input id=n value=1><p id=p>q");
    let ids = |doc: &Document| ["i", "s", "n", "p"].map(|id| doc.nodes.iter().enumerate()
        .position(|(node, _)| doc.attr(node, "id") == Some(id) && doc.nodes.connected(node)).unwrap());
    let before = ids(&load(&source));
    let (mut doc, mut parser) = paused(&source);
    write(&mut doc, &mut parser, "<div><img src=w><b>");
    assert_eq!(parser.advance(&mut doc).unwrap(), Some(before[1]));
    assert_eq!(parser.advance(&mut doc).unwrap(), None);
    assert_eq!((ids(&doc), parser.dropped().count()), (before, 0));
}

#[test]
fn a_write_needs_room_only_for_what_it_adds() {
    let after = "<p>a<b>b</b>c<table><td>d</table>".repeat(200);
    let source = format!("<body>{SCRIPT}{after}");
    let count = load(&source).nodes.len();
    let mut doc = load(&source);
    let script = scripts(&doc)[0];
    doc.nodes.rewind_to_script(script);
    let mut parser = LiveParser::resume(doc.nodes.end_log().unwrap(), script, count + 4).unwrap();
    write(&mut doc, &mut parser, "<i>w</i><i>w</i>");
    rest(&mut doc, &mut parser);
    assert_eq!(doc.nodes.len(), count + 4);
    assert_eq!(shown(&doc), shown(&load(&format!("<body>{SCRIPT}<i>w</i><i>w</i>{after}"))));
}

#[test]
fn elements_that_the_written_text_hides_are_dropped() {
    let (mut doc, mut parser) = paused(&format!("<body>{SCRIPT}<p>gone<script>gone()</script>--><p>kept"));
    write(&mut doc, &mut parser, "<!--");
    assert_eq!(parser.advance(&mut doc).unwrap(), None);
    let mut dropped: Vec<_> = parser.dropped().map(|node| html_name(&doc, node).to_owned()).collect();
    dropped.sort();
    assert_eq!(dropped, ["p", "script"]);
    // The attribute list ends in the source, so the element is another one.
    let (mut doc, mut parser) = paused(&format!("<body>{SCRIPT}<p title=a>x"));
    write(&mut doc, &mut parser, "<div class=b ");
    rest(&mut doc, &mut parser);
    assert_eq!(shown(&doc), shown(&load(&format!("<body>{SCRIPT}<div class=b <p title=a>x"))));
    assert_eq!(parser.dropped().count(), 1);
}

#[test]
fn changes_of_scripts_stay_while_the_parser_goes_on() {
    let (mut doc, mut parser) = paused(&format!("<body><div id=d><p>a{SCRIPT}b<p>c</div>e"));
    let find = |doc: &Document, name: &str| doc.nodes.iter().enumerate().position(|(at, node)|
        matches!(&node.kind, NodeKind::Element { tag, .. } if tag == name) && doc.nodes.connected(at)).unwrap();
    // The open elements leave the document. The parser still fills them.
    let div = find(&doc, "div");
    doc.nodes.take_out(div);
    write(&mut doc, &mut parser, "<i>w</i>");
    rest(&mut doc, &mut parser);
    assert!(doc.nodes.parent(div).is_none());
    let mut inside = String::new();
    outline(&doc, div, &mut inside);
    assert_eq!(inside, r#"<div id="d">(<p>("a"()<script>("w()"())<i>("w"())"b"())<p>("c"()))"#);
    let body = find(&doc, "body");
    assert_eq!(doc.nodes[body].children.len(), 1);
}

#[test]
fn every_change_is_reported_once() {
    let (mut doc, mut parser) = paused(&format!("<body><b><p>{SCRIPT}x"));
    assert!(parser.changes().is_empty());
    write(&mut doc, &mut parser, "<i>w</i></b>");
    let changes = parser.changes();
    let count = |test: &dyn Fn(&Played) -> bool| changes.iter().filter(|change| test(change)).count();
    // The element, its text, and the copy of the misnested b element.
    assert_eq!(count(&|change| matches!(change, Played::New(_))), 3);
    assert!(count(&|change| matches!(change, Played::Move(moved) if moved.from.is_some())) > 0);
    assert!(parser.changes().is_empty());
    write(&mut doc, &mut parser, "<body onload=x>");
    assert!(matches!(parser.changes().as_slice(), [Played::Attribute(_, name)] if name == "onload"));
}

#[test]
fn the_node_limit_ends_the_parser_with_an_error() {
    let source = format!("<body>{SCRIPT}");
    let mut doc = load(&source);
    let script = scripts(&doc)[0];
    doc.nodes.rewind_to_script(script);
    let limit = doc.nodes.len() + 2;
    let mut parser = LiveParser::resume(doc.nodes.end_log().unwrap(), script, limit).unwrap();
    assert!(parser.write(&mut doc, "<i></i><i></i>").unwrap().is_none());
    let error = parser.write(&mut doc, "<i></i>").unwrap_err();
    assert_eq!(error, format!("HTML document node limit reached ({limit} nodes)."));
    assert_eq!(doc.nodes.len(), limit);
}

#[test]
fn a_script_that_the_source_ends_in_is_known() {
    for (source, cut) in [("<p>a<script>x()", true), ("<script>x()</script", true), ("<script>x()</script>", false),
        ("<script>a()</script><script>", true), ("<title>x", false), ("<table><b>q</table><script>x", true)] {
        assert_eq!(load(source).nodes.cut_script().is_some(), cut, "{source}");
    }
    let doc = load("<script>a()</script><script id=c>b()");
    assert_eq!(doc.attr(doc.nodes.cut_script().unwrap(), "id"), Some("c"));
    // The written start tag takes the rest of the source.
    let (mut doc, mut parser) = paused(&format!("<body>{SCRIPT}<p>x"));
    write(&mut doc, &mut parser, "<script>");
    assert_eq!(parser.advance(&mut doc).unwrap(), None);
    assert_eq!(doc.nodes.cut_script(), Some(scripts(&doc)[1]));
}
