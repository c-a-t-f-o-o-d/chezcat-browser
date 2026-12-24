//! Tree shapes and coded errors of every insertion mode and recovery rule.
use super::*;
use super::tree_builder::{build, build_with_errors, Options};

fn options(context: Option<FragmentContext<'_>>, scripting: bool) -> Options<'_> {
    Options { context, scripting, nodes: MAX_NODES, strict: true, details: true, check: &|| Ok(()) }
}

fn outline(document: &Document) -> String {
    let root = &document.nodes[0].children;
    root.iter().map(|&node| match &document.nodes[node].kind {
        NodeKind::Element { tag, .. } => format!("<{tag}>{}</{tag}>", shape(document, node)),
        NodeKind::Comment(text) => format!("<!--{text}-->"),
        NodeKind::Text(text) => text.render_projection().to_string(),
        _ => String::new(),
    }).collect()
}

/// Compare the tree and the errors. Production parsing records no errors, so
/// its tree is compared as well.
fn check(context: Option<FragmentContext<'_>>, scripting: bool, source: &str, expected: &str, errors: &str) -> Document {
    let (document, found) = build_with_errors(source, options(context, scripting)).unwrap_or_else(|error| panic!("{source:?}: {error}"));
    let found: Vec<_> = found.iter().map(|error| error.code).collect();
    assert_eq!((outline(&document).as_str(), found.join(" ").as_str()), (expected, errors), "{source:?}");
    let plain = build(source, options(context, scripting)).unwrap().0;
    assert_eq!(format!("{:?}", plain.nodes), format!("{:?}", document.nodes), "{source:?}");
    document
}

/// A document that starts with a standard doctype. `head` and `body` are the
/// contents of the two elements that every document without frames has.
fn page(source: &str, head: &str, body: &str, errors: &str) -> Document {
    check(None, false, &format!("<!DOCTYPE html>{source}"), &format!("<html><head>{head}</head><body>{body}</body></html>"), errors)
}
fn body(source: &str, expected: &str, errors: &str) { page(source, "", expected, errors); }
fn fragment(context: &str, source: &str, expected: &str, errors: &str) {
    check(Some(FragmentContext::html(context)), true, source, expected, errors);
}

#[test]
fn initial_mode_selects_the_document_mode() {
    let transitional = "\"-//W3C//DTD HTML 4.01 Transitional//EN\"";
    for (source, mode, errors) in [
        ("x", DocumentMode::Quirks, "missing-doctype"),
        ("<!DOCTYPE html>x", DocumentMode::NoQuirks, ""),
        (" <!--a--><!DOCTYPE html>x", DocumentMode::NoQuirks, ""),
        ("<!DOCTYPE html SYSTEM 'about:legacy-compat'>x", DocumentMode::NoQuirks, ""),
        ("<!DOCTYPE other>x", DocumentMode::Quirks, "non-conforming-doctype"),
        (&format!("<!DOCTYPE html PUBLIC {transitional}>x"), DocumentMode::Quirks, "non-conforming-doctype"),
        (&format!("<!DOCTYPE html PUBLIC {transitional} 'a'>x"), DocumentMode::LimitedQuirks, "non-conforming-doctype"),
        ("<!DOCTYPE html PUBLIC '-//w3c//dtd xhtml 1.0 frameset//en' 'a'>x", DocumentMode::LimitedQuirks, "non-conforming-doctype"),
        ("<!DOCTYPE html SYSTEM 'http://www.ibm.com/data/dtd/v11/ibmxhtml1-transitional.dtd'>x", DocumentMode::Quirks, "non-conforming-doctype"),
        ("<!DOCTYPE html><p><!DOCTYPE other>x", DocumentMode::NoQuirks, "unexpected-doctype"),
    ] {
        let (document, found) = build_with_errors(source, options(None, false)).unwrap();
        assert_eq!((document.mode, found.iter().map(|error| error.code).collect::<Vec<_>>().join(" ").as_str()), (mode, errors), "{source}");
    }
    // Quirks mode keeps a paragraph open around a table.
    check(None, false, "<p><table></table>", "<html><head></head><body><p><table></table></p></body></html>", "missing-doctype");
    body("<p><table></table>", "<p></p><table></table>", "");
}

#[test]
fn root_and_head_modes_imply_missing_elements() {
    check(None, false, "<!DOCTYPE html><!--a--> <html></html><!--b-->", "<!--a--><html><head></head><body></body></html><!--b-->", "");
    page("</p><p>x", "", "<p>x</p>", "unexpected-end-tag");
    page("</br>", "", "<br></br>", "unexpected-end-tag");
    check(None, false, "<!DOCTYPE html><html><!--a--><head></head> <!--b--><body>x",
        "<html><!--a--><head></head> <!--b--><body>x</body></html>", "");
    page("<title>a<b></title><style><b></style><meta><link>x", "<title>a<b></title><style><b></style><meta></meta><link></link>", "x", "");
    page("<head><head><title>a</title></head>", "<title>a</title>", "", "unexpected-start-tag");
    page("<head></head><title>a</title><p>x", "<title>a</title>", "<p>x</p>", "metadata-after-head");
    page("<head></head></p><p>x", "", "<p>x</p>", "unexpected-end-tag");
    page("<noscript><link><style>a</style></noscript>x", "<noscript><link></link><style>a</style></noscript>", "x", "");
    page("<noscript><p>x</noscript>", "<noscript></noscript>", "<p>x</p>", "unexpected-content-in-head-noscript unexpected-end-tag");
    check(None, true, "<!DOCTYPE html><noscript><p>x</noscript>", "<html><head><noscript><p>x</noscript></head><body></body></html>", "");
}

#[test]
fn repeated_roots_add_only_missing_attributes() {
    let document = page("<html a=1><body b=2><html a=3 c=4><body b=5 d=6>x<html c=7>", "", "x",
        "unexpected-start-tag unexpected-start-tag unexpected-start-tag");
    let of = |name: &str| {
        let node = document.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == name)).unwrap();
        ["a", "b", "c", "d"].map(|name| document.attr(node, name).unwrap_or("-").to_owned()).join("")
    };
    assert_eq!((of("html"), of("body")), ("1-4-".into(), "-2-6".into()));
}

#[test]
fn after_body_modes_return_to_the_body() {
    check(None, false, "<!DOCTYPE html><body>a</body><!--b--></html><!--c-->",
        "<html><head></head><body>a</body><!--b--></html><!--c-->", "");
    body("<body>a</body>b", "ab", "content-after-body");
    body("<body>a</body></html> b<p>c", "a b<p>c</p>", "content-after-body");
    body("<body><div>a</body>", "<div>a</div>", "end-tag-with-open-elements");
}

#[test]
fn text_mode_ends_with_the_input_and_newlines_are_skipped_once() {
    body("<body><textarea>\nx", "<textarea>x</textarea>", "eof-in-text");
    body("<pre>\nx</pre><pre>\n\nx</pre>", "<pre>x</pre><pre>\nx</pre>", "");
    // The null character is the first token, so the newline stays.
    body("<pre>\0\nx</pre>", "<pre>\nx</pre>", "unexpected-null-character null-character-in-content");
    body("<listing>\n</listing>\n", "<listing></listing>\n", "");
}

#[test]
fn table_modes_imply_rows_and_move_other_content_before_the_table() {
    let row = |cell: &str| format!("<tbody><tr><td>{cell}</td></tr></tbody>");
    let table = |rows: &str| format!("<table>{rows}</table>");
    body("<table>a<tr><td>d</table>", &format!("a{}", table(&row("d"))), "unexpected-character-in-table");
    body("<table><b>c</b><tr><td>d</table>", &format!("<b>c</b>{}", table(&row("d"))),
        "unexpected-start-tag-in-table unexpected-character-in-table unexpected-end-tag-in-table");
    body("<table><td>x</table>", &table(&row("x")), "cell-without-row");
    body("<table><tr><td>x</tr>y</table>", &format!("y{}", table(&row("x"))), "unexpected-character-in-table");
    body("<table><input type=hidden><input></table>", "<input></input><table><input></input></table>",
        "hidden-input-in-table unexpected-start-tag-in-table");
    body("<table><form><tr><td>x</table>", &table(&format!("<form></form>{}", row("x"))), "form-in-table");
    body("<table><caption>a<tr><td>b</table>", &table(&format!("<caption>a</caption>{}", row("b"))), "");
    body("<table><caption><div>a</caption></table>", "<table><caption><div>a</div></caption></table>", "end-tag-with-open-elements");
    body("<table><col><tr><td>x</table>", &table(&format!("<colgroup><col></col></colgroup>{}", row("x"))), "");
    body("<table><tr><td>a<td>b<th>c<tbody><tr><td>d</table>",
        "<table><tbody><tr><td>a</td><td>b</td><th>c</th></tr></tbody><tbody><tr><td>d</td></tr></tbody></table>", "");
    body("<table><tr><td>a</table>b", &format!("{}b", table(&row("a"))), "");
    body("<table><table>x</table>", "<table></table>x<table></table>",
        "nested-table-start-tag unexpected-character-in-table");
    body("<table><tr><td></tbody></td></body></td></table>", &table(&row("")), "unexpected-end-tag unexpected-end-tag unexpected-end-tag");
}

#[test]
fn null_characters_never_decide_where_table_or_template_content_goes() {
    let null = "unexpected-null-character null-character-in-content";
    body("<table> \0 <tr></table>", "<table>  <tbody><tr></tr></tbody></table>", null);
    body("<table><colgroup><col>\0<tr></table>", "<table><colgroup><col></col></colgroup><tbody><tr></tr></tbody></table>", null);
    page("<template>\0a</template>", "<template>a</template>", "", null);
    // Ignored characters do not reopen the formatting element.
    body("<p><b></p>\0<p>x</b>", "<p><b></b></p><p><b>x</b></p>", &format!("end-tag-with-open-elements {null}"));
    // Text states and foreign content replace the character.
    body("<body><textarea>a\0</textarea><svg>b\0</svg>", "<textarea>a\u{fffd}</textarea><svg>b\u{fffd}</svg>",
        "unexpected-null-character unexpected-null-character null-character-in-content");
}

#[test]
fn templates_choose_a_mode_from_their_first_content() {
    page("<template><td>x</td></template><template><tr></tr></template><template><caption>a</caption></template>",
        "<template><td>x</td></template><template><tr></tr></template><template><caption>a</caption></template>", "", "");
    page("<template><col><div>x</div></template>", "<template><col></col></template>", "",
        "unexpected-tag-in-column-group unexpected-character unexpected-tag-in-column-group");
    page("<template><p>a<tr></template>b", "<template><p>a</p></template>", "b", "unexpected-start-tag");
    page("<template><template><td>x", "<template><template><td>x</td></template></template>", "", "eof-in-template eof-in-template");
    page("</template><p>x", "", "<p>x</p>", "unexpected-end-tag");
    body("<table><template><tr><td>x</template><tr><td>y</table>",
        "<table><template><tr><td>x</td></tr></template><tbody><tr><td>y</td></tr></tbody></table>", "");
}

#[test]
fn framesets_replace_an_untouched_body() {
    let frames = |source: &str, expected: &str, errors: &str| {
        check(None, false, &format!("<!DOCTYPE html>{source}"), &format!("<html><head></head>{expected}"), errors);
    };
    frames("<frameset><frame><frameset></frameset></frameset> <noframes><p></noframes></html><!--z-->",
        "<frameset><frame></frame><frameset></frameset></frameset> <noframes><p></noframes></html><!--z-->", "");
    frames("<frameset>x </frameset>y</html>z", "<frameset> </frameset></html>",
        "unexpected-character unexpected-character unexpected-character");
    frames("<p><frameset></frameset>", "<frameset></frameset></html>", "unexpected-start-tag");
    frames("<frameset><p></p>", "<frameset></frameset></html>", "unexpected-start-tag-in-frameset unexpected-end-tag-in-frameset eof-in-frameset");
    body("<p>x<frameset></frameset>", "<p>x</p>", "unexpected-start-tag unexpected-end-tag");
}

#[test]
fn formatting_elements_reopen_and_misnested_ends_are_repaired() {
    body("<p><b>1<p>2</b>", "<p><b>1</b></p><p><b>2</b></p>", "end-tag-with-open-elements");
    body("<b>1<i>2</b>3</i>", "<b>1<i>2</i></b><i>3</i>", "misnested-formatting-end-tag");
    body("<a>1<div>2</a>3</div>", "<a>1</a><div><a>2</a>3</div>", "misnested-formatting-end-tag");
    body("<a>1<a>2</a>", "<a>1</a><a>2</a>", "nested-link-start-tag");
    body("<nobr>1<nobr>2</nobr>", "<nobr>1</nobr><nobr>2</nobr>", "nested-nobr-start-tag");
    body("<div></b></div>", "<div></div>", "unexpected-end-tag");
    // Only three equal entries reopen.
    let nested = |count: usize, text: &str| format!("<p>{}{text}{}</p>", "<b>".repeat(count), "</b>".repeat(count));
    body(&format!("<p>{}x<p>y", "<b>".repeat(5)), &(nested(5, "x") + &nested(3, "y")), "end-tag-with-open-elements eof-with-open-elements");
    // Each of the three entries moves the block out once. Later ends are ignored.
    body(&format!("<div>{}<div>{}</div></div><p>x", "<b>".repeat(5), "</b>".repeat(5)),
        "<div><b><b><b><b><b></b></b></b><div><b><b><b></b></b></b></div></b></b></div><p>x</p>",
        "misnested-formatting-end-tag misnested-formatting-end-tag misnested-formatting-end-tag unexpected-end-tag unexpected-end-tag end-tag-with-open-elements");
}

#[test]
fn block_ends_close_what_they_imply() {
    body("<ul><li>a<li>b</ul><dl><dt>a<dd>b</dl>", "<ul><li>a</li><li>b</li></ul><dl><dt>a</dt><dd>b</dd></dl>", "");
    body("<h1>a<h2>b</h1>c", "<h1>a</h1><h2>b</h2>c", "nested-heading-start-tag end-tag-with-open-elements");
    body("a</p>b", "a<p></p>b", "unexpected-end-tag");
    body("<button>a<button>b</button>", "<button>a</button><button>b</button>", "nested-button-start-tag");
    body("<image><div/>x</div>", "<img></img><div>x</div>", "image-start-tag non-void-html-element-start-tag-with-trailing-solidus");
    body("<div><span>a</div>b</span>", "<div><span>a</span></div>b", "end-tag-with-open-elements unexpected-end-tag");
    body("<ruby>a<rb>b<rt>c<rp>d</ruby>", "<ruby>a<rb>b</rb><rt>c</rt><rp>d</rp></ruby>", "");
    body("<div>x", "<div>x</div>", "eof-with-open-elements");
}

#[test]
fn form_pointer_ignores_nested_forms_outside_templates() {
    body("<form>a<form>b</form>c</form>", "<form>ab</form>c", "nested-form-start-tag unexpected-end-tag");
    body("<div><form></div>x</form>", "<div><form></form></div>x", "end-tag-with-open-elements unexpected-end-tag");
    body("<form><template><form></form></template></form>", "<form><template><form></form></template></form>", "");
    let inside = FragmentContext { in_form: true, ..FragmentContext::html("div") };
    check(Some(inside), true, "<form>a</form><b>c</b>", "a<b>c</b>", "nested-form-start-tag unexpected-end-tag");
    // The next parser starts without a form.
    fragment("div", "<form>a</form>", "<form>a</form>", "");
}

#[test]
fn select_content_follows_the_current_rules() {
    body("<select><div><option>a<hr><option>b</div></select>",
        "<select><div><option>a</option><hr></hr><option>b</option></div></select>", "");
    body("<select><optgroup><option>a<optgroup><option>b</select>",
        "<select><optgroup><option>a</option></optgroup><optgroup><option>b</option></optgroup></select>", "");
    body("<select><option>a<select>b", "<select><option>a</option></select>b", "nested-select-start-tag");
    body("<select><input>", "<select></select><input></input>", "input-in-select");
    body("<option>a<option>b<optgroup>c", "<option>a</option><option>b</option><optgroup>c</optgroup>", "");
}

#[test]
fn foreign_content_uses_integration_points_and_adjusted_names() {
    body("<svg><foreignobject><p>x</p></foreignobject><lineargradient/></svg><math><mi><b>y</b></mi><annotation-xml encoding=text/html><p>z</p></annotation-xml></math>",
        "<svg><foreignObject><p>x</p></foreignObject><linearGradient></linearGradient></svg><math><mi><b>y</b></mi><annotation-xml><p>z</p></annotation-xml></math>", "");
    body("<svg><g><p>x", "<svg><g></g></svg><p>x</p>", "html-start-tag-in-foreign-content");
    body("<svg><font/></svg><svg><font size=1></font>", "<svg><font></font></svg><svg></svg><font></font>", "html-start-tag-in-foreign-content");
    body("<svg><g></p>", "<svg><g></g></svg><p></p>", "html-end-tag-in-foreign-content unexpected-end-tag");
    body("<svg><![CDATA[a<b]]></svg><![CDATA[c]]>", "<svg>a<b</svg><!--[CDATA[c]]-->", "cdata-in-html-content");
    body("<svg><g>x</SVG>y", "<svg><g>x</g></svg>y", "unexpected-end-tag");
}

#[test]
fn every_fragment_context_selects_its_own_mode() {
    for context in ["div", "p", "li", "a", "button", "form", "caption", "td", "th", "option", "optgroup", "body", "head"] {
        fragment(context, "<b>x</b><i>y</i>", "<b>x</b><i>y</i>", "");
    }
    fragment("table", "<tr><td>a", "<tbody><tr><td>a</td></tr></tbody>", "");
    fragment("tbody", "<tr><td>a<tr><td>b", "<tr><td>a</td></tr><tr><td>b</td></tr>", "");
    fragment("tr", "<td>a<td>b", "<td>a</td><td>b</td>", "");
    fragment("td", "a</td><td>b", "ab", "unexpected-end-tag unexpected-start-tag");
    fragment("colgroup", "<col>", "<col></col>", "");
    fragment("select", "<option>a<option>b", "<option>a</option><option>b</option>", "");
    fragment("frameset", "<frame>", "<frame></frame>", "");
    fragment("html", "<title>a</title><p>b", "<head><title>a</title></head><body><p>b</p></body>", "");
    fragment("template", "<tr><td>a</td></tr>", "<tr><td>a</td></tr>", "");
    for context in ["title", "textarea"] { fragment(context, "<b>&amp;</b>", "<b>&</b>", ""); }
    for context in ["style", "script", "xmp", "iframe", "noembed", "noframes", "noscript", "plaintext"] {
        fragment(context, "<b>&amp;</b>", "<b>&amp;</b>", "");
    }
    let foreign = |name, namespace| FragmentContext { namespace, ..FragmentContext::html(name) };
    check(Some(foreign("svg", Namespace::Svg)), true, "<lineargradient/><![CDATA[a]]>", "<linearGradient></linearGradient>a", "");
    let document = check(Some(foreign("title", Namespace::Svg)), true, "<b>x</b>", "<b>x</b>", "");
    assert!(document.nodes.iter().any(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "b") && node.namespace == Namespace::Html));
}

#[test]
fn limits_and_cancellation_stop_every_kind_of_move() {
    let limited = |nodes, source: &str| build(source, Options { nodes, details: false, ..options(None, false) }).map(|built| built.0.nodes.len());
    let count = limited(100, "<!DOCTYPE html><p>a<b>c").unwrap();
    assert_eq!(limited(count, "<!DOCTYPE html><p>a<b>c").unwrap(), count);
    assert_eq!(limited(count - 1, "<!DOCTYPE html><p>a<b>c").unwrap_err(), format!("HTML document node limit reached ({} nodes).", count - 1));
    let deep = "<div>".repeat(MAX_DEPTH + 1);
    assert!(build(&deep, options(None, false)).unwrap_err().starts_with("HTML document nesting limit reached"));
    assert!(build(&deep, options(Some(FragmentContext::html("div")), false)).unwrap_err().contains("fragment depth"));
    let source = format!("<table>{}</table>", "<a>x<div>y</a>".repeat(3000));
    let calls = std::cell::Cell::new(0);
    let counted = || { calls.set(calls.get() + 1); Ok(()) };
    let _ = build(&source, Options { check: &counted, ..options(None, false) });
    let total = calls.get();
    assert!(total > 3);
    for stop in [0, 1, total / 2, total - 1] {
        let left = std::cell::Cell::new(stop);
        let cancel = || if left.get() == 0 { Err("cancelled".into()) } else { left.set(left.get() - 1); Ok(()) };
        assert_eq!(build(&source, Options { check: &cancel, ..options(None, false) }).unwrap_err(), "cancelled", "{stop}");
    }
}
