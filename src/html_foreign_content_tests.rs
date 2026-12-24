//! Original cases for SVG, MathML and CDATA in full HTML documents.
use super::*;

fn show(doc: &Document, node: usize, out: &mut String) {
    let item = &doc.nodes[node];
    match &item.kind {
        NodeKind::Element { tag, attrs, expanded_name, .. } => {
            let uri = match element_names::namespace(item.namespace, expanded_name) {
                Ok(element_names::NamespaceRef::Static(uri)) => uri,
                Ok(element_names::NamespaceRef::Owned(uri)) => uri.scalar().unwrap(),
                Ok(element_names::NamespaceRef::Null) => "null",
                Err(_) => "unknown",
            };
            out.push_str(match uri {
                "http://www.w3.org/1999/xhtml" => "",
                "http://www.w3.org/2000/svg" => "svg:",
                "http://www.w3.org/1998/Math/MathML" => "math:",
                _ => "?:",
            });
            out.push_str(tag);
            if !attrs.is_empty() {
                let names: Vec<_> = attrs.iter().map(|attr| {
                    let space = match attr.name.namespace_uri().map(|uri| uri.scalar().unwrap()) {
                        None => "",
                        Some("http://www.w3.org/1999/xlink") => "{xlink}",
                        Some("http://www.w3.org/XML/1998/namespace") => "{xml}",
                        Some("http://www.w3.org/2000/xmlns/") => "{xmlns}",
                        Some(_) => "{?}",
                    };
                    format!("{space}{}={}", attr.name.local(), attr.value)
                }).collect();
                out.push_str(&format!("[{}]", names.join(" ")));
            }
            if !item.children.is_empty() {
                out.push('(');
                for (index, &child) in item.children.iter().enumerate() {
                    if index != 0 { out.push(','); }
                    show(doc, child, out);
                }
                out.push(')');
            }
        }
        NodeKind::Text(text) => out.push_str(&format!("'{text}'")),
        NodeKind::Comment(text) => out.push_str(&format!("!{text}!")),
        other => out.push_str(&format!("{other:?}")),
    }
}

fn body(doc: &Document) -> String {
    let find = |name: &str| (0..doc.nodes.len()).find(|&n| doc.nodes[n].namespace == Namespace::Html
        && matches!(&doc.nodes[n].kind, NodeKind::Element { tag, .. } if tag == name)).unwrap();
    let mut out = String::new();
    for (index, &child) in doc.nodes[find("body")].children.iter().enumerate() {
        if index != 0 { out.push(','); }
        show(doc, child, &mut out);
    }
    out
}

fn loaded(source: &str) -> Document {
    parse_loaded_document(&format!("<!doctype html><html><head></head><body>{source}"), &|| Ok(())).unwrap()
}

fn cases(cases: &[(&str, &str)]) {
    let mut wrong = Vec::new();
    for &(source, expected) in cases {
        let page = body(&loaded(source));
        if page != expected { wrong.push(format!("page  {source:?}\n   want {expected}\n   got  {page}")); }
        let full = format!("<!doctype html><html><head></head><body>{source}");
        let inert = body(&parse_inert_html(&full, MAX_LOADED_DOCUMENT_NODES, &|| Ok(())).unwrap().0);
        if inert != expected { wrong.push(format!("inert {source:?}\n   want {expected}\n   got  {inert}")); }
    }
    assert!(wrong.is_empty(), "{} mismatches\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn foreign_content_elements_keep_their_namespace() {
    cases(&[
        ("<svg><g><circle/><path></path></g></svg>x", "svg:svg(svg:g(svg:circle,svg:path)),'x'"),
        ("<math><mi>a</mi><mo>+</mo><mrow><mn>1</mn></mrow></math>x", "math:math(math:mi('a'),math:mo('+'),math:mrow(math:mn('1'))),'x'"),
        ("<svg><text>Hello <tspan>there</tspan></text></svg>", "svg:svg(svg:text('Hello ',svg:tspan('there')))"),
        ("<svg/><math/>x", "svg:svg,math:math,'x'"),
        ("<math><svg/></math><svg><math/></svg>", "math:math(math:svg),svg:svg(svg:math)"),
        ("<svg><html/><input><g/></input><xmp><g/></xmp><textarea><g/></textarea><iframe><g/></iframe></svg>",
            "svg:svg(svg:html,svg:input(svg:g),svg:xmp(svg:g),svg:textarea(svg:g),svg:iframe(svg:g))"),
        ("<svg><script>a&lt;b</script><style><g/></style></svg>", "svg:svg(svg:script('a<b'),svg:style(svg:g))"),
        ("<svg><!--c--><!doctype x></svg>", "svg:svg(!c!)"),
        ("<select><svg><g/></svg></select>x", "select(svg:svg(svg:g)),'x'"),
        ("<template><svg><foreignObject><p>x</p></foreignObject></svg></template>y", "template(svg:svg(svg:foreignObject(p('x')))),'y'"),
    ]);
}

#[test]
fn foreign_content_adjusts_tag_and_attribute_names() {
    cases(&[
        ("<svg><CLIPPATH/><lineargradient/><radialgradient/><fedropshadow/><fegaussianblur/><animatemotion/><glyphref/><textpath>t</textpath><other-Name/></svg>",
            "svg:svg(svg:clipPath,svg:linearGradient,svg:radialGradient,svg:feDropShadow,svg:feGaussianBlur,svg:animateMotion,svg:glyphRef,svg:textPath('t'),svg:other-name)"),
        ("<svg VIEWBOX=1 preserveaspectratio=2 stddeviation=3 definitionurl=4 zoomandpan=5 DATA-Name=6></svg>",
            "svg:svg[viewBox=1 preserveAspectRatio=2 stdDeviation=3 definitionurl=4 zoomAndPan=5 data-name=6]"),
        ("<math definitionurl=1 viewbox=2><clippath/></math>", "math:math[definitionURL=1 viewbox=2](math:clippath)"),
        ("<svg xlink:href=1 xlink:title=2 xlink:foo=3 xml:lang=4 xml:space=5 xml:base=6 xmlns=7 xmlns:xlink=8 xmlns:foo=9></svg>",
            "svg:svg[{xlink}href=1 {xlink}title=2 xlink:foo=3 {xml}lang=4 {xml}space=5 xml:base=6 {xmlns}xmlns=7 {xmlns}xlink=8 xmlns:foo=9]"),
        ("<math xlink:type=1 xml:lang=2></math>", "math:math[{xlink}type=1 {xml}lang=2]"),
        ("<div viewbox=1 xlink:href=2 definitionurl=3></div><clippath></clippath>", "div[viewbox=1 xlink:href=2 definitionurl=3],clippath"),
        ("<svg><foreignobject viewbox=1><div viewbox=2></div></foreignobject></svg>", "svg:svg(svg:foreignObject[viewBox=1](div[viewbox=2]))"),
    ]);
}

#[test]
fn foreign_content_integration_points_use_html_rules() {
    cases(&[
        ("<svg><foreignObject><div>x</div></foreignObject><desc><b>y</b></desc><title><i>z</i></title></svg>w",
            "svg:svg(svg:foreignObject(div('x')),svg:desc(b('y')),svg:title(i('z'))),'w'"),
        ("<math><mi>a<p>b</p></mi><mtext><table><tr><td>c</table></mtext></math>", "math:math(math:mi('a',p('b')),math:mtext(table(tbody(tr(td('c'))))))"),
        ("<math><mi><mglyph/><malignmark></malignmark><b>x</b></mi></math>", "math:math(math:mi(math:mglyph,math:malignmark,b('x')))"),
        ("<math><mrow><mglyph/><mi/></mrow></math>", "math:math(math:mrow(math:mglyph,math:mi))"),
        ("<math><annotation-xml><svg><g/></svg><mi/></annotation-xml></math>", "math:math(math:annotation-xml(svg:svg(svg:g),math:mi))"),
        ("<math><annotation-xml encoding='text/HTML'><div>x</div></annotation-xml></math>", "math:math(math:annotation-xml[encoding=text/HTML](div('x')))"),
        ("<math><annotation-xml encoding='application/xhtml+xml'><p>x</p></annotation-xml></math>", "math:math(math:annotation-xml[encoding=application/xhtml+xml](p('x')))"),
        ("<math><annotation-xml encoding='text/xml'><div>x</div></annotation-xml></math>", "math:math(math:annotation-xml[encoding=text/xml]),div('x')"),
        ("<svg><foreignObject><svg><g/></svg><math><mi/></math></foreignObject></svg>", "svg:svg(svg:foreignObject(svg:svg(svg:g),math:math(math:mi)))"),
        ("<math><ms>x<svg/>y</ms></math>", "math:math(math:ms('x',svg:svg,'y'))"),
        ("<p>a<svg><desc><p>b</desc></svg>c", "p('a',svg:svg(svg:desc(p('bc'))))"),
        ("<ul><li><svg><desc><li>x</ul>y", "ul(li(svg:svg(svg:desc(li('xy')))))"),
        ("<button><svg><desc><button>x", "button(svg:svg(svg:desc(button('x'))))"),
    ]);
}

#[test]
fn foreign_content_breakout_tags_return_to_html() {
    cases(&[
        ("<svg><g><div>x</div></g></svg>y", "svg:svg(svg:g),div('x'),'y'"),
        ("<math><mrow><p>x</p></mrow></math>y", "math:math(math:mrow),p('x'),'y'"),
        ("<svg><font>x</font><font COLOR=red>y</font></svg>", "svg:svg(svg:font('x')),font[color=red]('y')"),
        ("<svg><image/><img src=x></svg>y", "svg:svg(svg:image),img[src=x],'y'"),
        ("<svg><desc><math><mrow><span>x</span></mrow></math></desc></svg>", "svg:svg(svg:desc(math:math(math:mrow),span('x')))"),
        ("<svg></p>x", "svg:svg,p,'x'"),
        ("<svg><desc></p>x", "svg:svg(svg:desc(p,'x'))"),
        ("<svg></br>x", "svg:svg,br,'x'"),
        ("<svg><br>x", "svg:svg,br,'x'"),
        ("<table><tr><td><svg><g><ul><li>x</table>", "table(tbody(tr(td(svg:svg(svg:g),ul(li('x'))))))"),
    ]);
    let doc = loaded("<svg><g><body data-late=1>x");
    assert_eq!(body(&doc), "svg:svg(svg:g),'x'");
    assert!((0..doc.nodes.len()).any(|n| doc.attr(n, "data-late") == Some("1")));
}

#[test]
fn foreign_content_end_tags_follow_the_open_element_stack() {
    cases(&[
        ("<p><svg></p>x", "p(svg:svg),'x'"),
        ("<div><svg><g></div>x", "div(svg:svg(svg:g)),'x'"),
        ("<svg><foreignobject></FOREIGNOBJECT><g/></svg>x", "svg:svg(svg:foreignObject,svg:g),'x'"),
        ("<svg><a><b1></a>x</svg>y", "svg:svg(svg:a(svg:b1),'x'),'y'"),
        ("<svg><g></missing>x</g></svg>", "svg:svg(svg:g('x'))"),
        ("<svg><foreignObject><p>x</foreignObject></svg>y", "svg:svg(svg:foreignObject(p('xy')))"),
        ("<b><svg><desc>x</b>y</desc></svg>z</b>w", "b(svg:svg(svg:desc('xy')),'z'),'w'"),
        ("<b><svg></b>y", "b(svg:svg),'y'"),
        ("<svg></svg></svg>x", "svg:svg,'x'"),
        ("<form><svg><foreignObject></form><p>x", "form(svg:svg(svg:foreignObject(p('x'))))"),
    ]);
}

#[test]
fn foreign_content_works_inside_tables() {
    cases(&[
        ("<table><tr><td><svg><desc><td>x</table>y", "table(tbody(tr(td(svg:svg(svg:desc)),td('x')))),'y'"),
        ("<table><svg><g/></svg><tr><td>x</table>", "svg:svg(svg:g),table(tbody(tr(td('x'))))"),
        ("<table><tr><td><svg><tr/></svg>y</table>", "table(tbody(tr(td(svg:svg(svg:tr),'y'))))"),
        ("<table><tr><td><math><mi></td></tr></table>x", "table(tbody(tr(td(math:math(math:mi))))),'x'"),
        ("<table><caption><svg><desc><p>x</caption><tr><td>y</table>", "table(caption(svg:svg(svg:desc(p('x')))),tbody(tr(td('y'))))"),
        ("<svg><desc><td>x</td><b>y", "svg:svg(svg:desc('x',b('y')))"),
        ("<table><svg><g>x</g></svg></table>", "svg:svg(svg:g('x')),table"),
    ]);
}

#[test]
fn foreign_content_cdata_sections_are_text() {
    cases(&[
        ("<svg><![CDATA[a<b>&amp;]]c]]>d</svg>", "svg:svg('a<b>&amp;]]cd')"),
        ("<svg><desc><![CDATA[x]]]></desc></svg>", "svg:svg(svg:desc('x]'))"),
        ("<math><mi><![CDATA[y]]></mi><![CDATA[]]></math>", "math:math(math:mi('y'))"),
        ("<svg><![CDATA[open", "svg:svg('open')"),
        ("<svg><![CDATA[a]]", "svg:svg('a]]')"),
        ("<svg><![CDATA[a]", "svg:svg('a]')"),
        ("<svg><![CDATA[]]]]>x", "svg:svg(']]x')"),
        ("<svg><![CDATA[a]]b]>c]]>d", "svg:svg('a]]b]>cd')"),
        ("<svg><![cdata[x]]></svg>", "svg:svg(![cdata[x]]!)"),
        ("<div><![CDATA[x]]></div>", "div(![CDATA[x]]!)"),
        ("<svg><foreignObject><div><![CDATA[x]]></div><![CDATA[y]]></foreignObject></svg>", "svg:svg(svg:foreignObject(div(![CDATA[x]]!),'y'))"),
    ]);
}

#[test]
fn foreign_content_nulls_depend_on_the_insertion_rules() {
    cases(&[
        ("<svg>a\0b</svg>", "svg:svg('a\u{fffd}b')"),
        ("<svg><desc>a\0b</desc></svg>", "svg:svg(svg:desc('ab'))"),
        ("<math><mrow>\0</mrow><mi>\0c</mi></math>", "math:math(math:mrow('\u{fffd}'),math:mi('c'))"),
        ("<svg><![CDATA[a\0b]]><desc><![CDATA[a\0b]]></desc></svg>", "svg:svg('a\u{fffd}b',svg:desc('ab'))"),
        ("<svg> < </svg>", "svg:svg(' < ')"),
    ]);
}

#[test]
fn foreign_content_titles_and_metadata_do_not_affect_the_document() {
    let doc = parse_loaded_document("<!doctype html><html><head><title>Page</title></head><body><svg><title>Label</title></svg><svg><title>Other", &|| Ok(())).unwrap();
    assert_eq!(doc.title, "Page");
    let doc = parse_loaded_document("<!doctype html><body><svg><title>Label</title></svg><title>Late</title>", &|| Ok(())).unwrap();
    assert_eq!(doc.title, "Late");
    let doc = loaded("<math><details open name=a></details></math><details open name=a>x</details>");
    assert_eq!(body(&doc), "math:math(math:details[open= name=a]),details[open= name=a]('x')");
}

#[test]
fn foreign_content_limits_and_cancellation_publish_nothing() {
    let deep = format!("<!doctype html><body><svg>{}", "<g>".repeat(MAX_DEPTH));
    assert!(parse_loaded_document(&deep, &|| Ok(())).unwrap_err().contains("nesting limit"));
    let wide = format!("<!doctype html><body><svg>{}</svg>", "<circle/>".repeat(64));
    assert!(parse_inert_html(&wide, 32, &|| Ok(())).unwrap_err().contains("node limit"));
    assert!(parse_inert_html(&format!("<!doctype html><body><svg>{}", "<![CDATA[x]]><g/>".repeat(32)), 24, &|| Ok(())).is_err());
    let polls = std::cell::Cell::new(0);
    let long = format!("<!doctype html><body><svg><![CDATA[{}]]></svg>", "x".repeat(200_000));
    let stopped = parse_loaded_document(&long, &|| { polls.set(polls.get() + 1); if polls.get() > 6 { Err("stop".into()) } else { Ok(()) } });
    assert_eq!(stopped.unwrap_err(), "stop");
    assert_eq!(body(&loaded("<svg><g/></svg>")), "svg:svg(svg:g)");
}

#[test]
fn foreign_content_fragments_use_the_document_rules() {
    for context in ["template", "div"] {
        for (source, expected) in [("<math><mi>x</mi></math>", "<math><mi>x</mi></math>"), ("<svg><script></script></svg>", "<svg><script></script></svg>"),
            ("<svg><foreignObject><p>x</foreignObject></svg>", "<svg><foreignObject><p>x</p></foreignObject></svg>"),
            ("<svg><![CDATA[<x>]]></svg>", "<svg><x></svg>"), ("<svg><g><p>x", "<svg><g></g></svg><p>x</p>")] {
            assert_eq!(fragment_shape(source, context), expected, "{source}");
        }
    }
    let shapes = parse_fragment("<svg viewBox='0 0 1 1'><path d='M0 0'/></svg>", "template", true).unwrap();
    assert!(shapes.nodes[1..].iter().all(|node| node.namespace == Namespace::Svg));
}
