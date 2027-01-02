//! SVG and MathML in markup that scripts insert, compared with the page parser.
use super::*;

const CONTENT: &[&str] = &[
    "<svg><title>Close</title><path d='M0 0H1'/></svg>",
    "<svg><g><text x=1>A<tspan>b</tspan></text>loose</g><image href='/i.png'/></svg>",
    "<svg viewbox='0 0 1 1'><path><rect/></path><foreignobject><p>a<b>b</b></p></foreignobject><desc><i>x</i></desc></svg>",
    "<svg><use href='https://unrequested.test/i.svg#x'/><a href='/n'><circle r=1 /></a><filter id=f><fegaussianblur stddeviation=2 /></filter></svg>",
    "<math><mfrac><mi>x</mi><mrow><mn>1</mn><mo>+</mo></mrow></mfrac></math>",
    "<math definitionurl=u display=block><mtext>a<b>c</b></mtext><annotation-xml encoding='text/html'><p>h</p></annotation-xml><semantics><annotation>t</annotation></semantics></math>",
    "<svg><canvas></canvas><slot name=s></slot><label for=x>l</label><output></output><details open></details><dialog open></dialog><progress></progress><map name=m></map><picture></picture></svg>",
    "<p>one<math><mi>x</mi></math>two<svg><circle r=1 /></svg>three</p>",
];
fn page(markup: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(markup);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    (doc, forms, page)
}
const DUMP: &str = r#"function dump(n){var s='';for(var c=n.firstChild;c;c=c.nextSibling){if(c.nodeType===1){s+='<'+c.namespaceURI+' '+c.localName;for(var i=0;i<c.attributes.length;i++){var a=c.attributes[i];s+=' '+a.namespaceURI+' '+a.name+'='+a.value}s+='>'+dump(c)+'</>'}else s+=c.nodeType+':'+c.data}return s}"#;

#[test]
fn inserted_foreign_markup_gives_the_nodes_of_the_page_parser() {
    let ways = [
        ("innerHTML, connected", "var t=document.getElementById('host');t.innerHTML=SOURCE;"),
        ("innerHTML, detached", "var t=document.createElement('div');t.innerHTML=SOURCE;"),
        ("contextual fragment", "var r=document.createRange();r.selectNodeContents(document.getElementById('host'));var t=r.createContextualFragment(SOURCE);"),
        ("template import", "var m=document.createElement('template');m.innerHTML=SOURCE;var t=document.importNode(m.content,true);"),
        ("template append", "var m=document.createElement('template');m.innerHTML=SOURCE;var t=document.createElement('div');t.appendChild(m.content);"),
        ("parsed template clone", "var t=document.getElementById('kept').content.cloneNode(true);"),
        ("replaced", "var t=document.getElementById('host');t.innerHTML=SOURCE;t.innerHTML='';t.innerHTML=SOURCE;"),
        ("moved", "var h=document.createElement('div'),t=document.createElement('div');h.innerHTML=SOURCE;while(h.firstChild)t.appendChild(h.firstChild);document.body.appendChild(t);"),
        ("cloned", "var h=document.createElement('div');h.innerHTML=SOURCE;var t=h.cloneNode(true);"),
    ];
    for (name, way) in ways {
        for source in CONTENT {
            let (mut doc, mut forms, mut page) = page(&format!("<!doctype html><html><body><div id=host></div><div id=expected>{source}</div><template id=kept>{source}</template></body></html>"));
            let _ = (page.take_image_changes(), page.take_dynamic_stylesheets());
            let script = format!("{DUMP}var SOURCE={source:?};{way}var want=dump(document.getElementById('expected'));if(!want||dump(t)!==want)throw 'differs: '+dump(t)+' / '+want;");
            assert_eq!(page.console_eval(&mut doc, &mut forms, &script).errors, 0, "{name}: {source}\n{}", page.report());
            assert_no_requests(&mut page, source);
        }
    }
}

fn assert_no_requests(page: &mut Page, source: &str) {
    let (images, sources, other) = page.take_image_changes();
    assert!(images.is_empty() && sources.is_empty() && other.is_empty(), "{source}");
    assert!(page.take_dynamic_scripts().is_empty() && page.take_dynamic_stylesheets().is_empty(), "{source}");
    assert!(!page.has_navigation_request(), "{source}");
}

#[test]
fn foreign_elements_receive_markup_in_their_own_namespace() {
    let (mut doc, mut forms, mut page) = page("<!doctype html><body><svg id=icon><path d=M0 /></svg><math id=formula><mi>a</mi></math><svg><foreignObject id=island></foreignObject></svg></body>");
    let script = format!(r#"{DUMP}
var svg='http://www.w3.org/2000/svg',math='http://www.w3.org/1998/Math/MathML',html='http://www.w3.org/1999/xhtml';
var icon=document.getElementById('icon'),old=icon.firstChild;
icon.innerHTML='<g><path d="M1 1"/><title>x</title></g>text<lineargradient/>';
if(old.parentNode!==null||dump(icon)!=='<'+svg+' g><'+svg+' path null d=M1 1></><'+svg+' title>3:x</></>3:text<'+svg+' linearGradient></>')throw dump(icon);
icon.innerHTML='<![CDATA[a<b]]>';if(icon.textContent!=='a<b')throw 'character data';
var formula=document.getElementById('formula');
formula.innerHTML='<mi definitionurl=u>x</mi><mo>+</mo>';
if(dump(formula)!=='<'+math+' mi null definitionURL=u>3:x</><'+math+' mo>3:+</>')throw dump(formula);
var made=document.createElementNS(math,'mtext');made.innerHTML='a<b>c</b>';
if(dump(made)!=='3:a<'+html+' b>3:c</>')throw dump(made);
var island=document.getElementById('island');island.innerHTML='<p>a<svg></svg></p>';
if(dump(island)!=='<'+html+' p>3:a<'+svg+' svg></></>')throw dump(island);
icon.innerHTML='';if(icon.firstChild!==null)throw 'cleared';
var x=formula.firstChild;x.removeAttribute('absent');x.setAttribute('mathvariant','bold');x.setAttribute('Mixed','1');
if(x.getAttribute('mathvariant')!=='bold'||x.getAttribute('Mixed')!=='1'||x.getAttribute('mixed')!==null)throw 'formula attributes';
x.removeAttribute('mathvariant');if(x.hasAttribute('mathvariant'))throw 'removed attribute';
"#);
    assert_eq!(page.console_eval(&mut doc, &mut forms, &script).errors, 0, "{}", page.report());
    assert_no_requests(&mut page, "receivers");
}

#[test]
fn foreign_markup_with_names_of_html_starts_nothing() {
    for (source, scripts) in [
        ("<svg><script>window.ran=1</script></svg>", true),
        ("<svg><iframe src=\"/f\"></iframe></svg>", false),
        ("<math><script>window.ran=1</script></math>", false),
        ("<math><mi><iframe src='/f'></iframe></mi></math>", true),
    ] {
        for (at, way) in [
            "host.innerHTML=SOURCE;",
            "var r=document.createRange();r.selectNodeContents(host);host.replaceChildren(r.createContextualFragment(SOURCE));",
            "var m=document.createElement('template');m.innerHTML=SOURCE;host.replaceChildren(document.importNode(m.content,true));",
            "var m=document.createElement('template');m.innerHTML=SOURCE;host.textContent='';host.appendChild(m.content);",
        ].into_iter().enumerate() {
            let (mut doc, mut forms, mut page) = page("<!doctype html><body><div id=host><b>kept</b></div></body>");
            let result = page.console_eval(&mut doc, &mut forms, &format!("var host=document.getElementById('host'),SOURCE={source:?};{way}"));
            // A frame is refused. A script of a drawing stays data in the
            // markup of a script, and is refused from another document.
            let refused = scripts && (at != 0 || source.contains("iframe"));
            assert_eq!(result.errors, usize::from(refused), "{source}: {way}\n{}", page.report());
            let kept = if refused { if at == 3 { "" } else { "<b>kept</b>" } } else { source };
            let result = page.console_eval(&mut doc, &mut forms, &format!("if(document.getElementById('host').innerHTML!=={kept:?}||window.ran!==undefined)throw 'changed '+document.getElementById('host').innerHTML;"));
            assert_eq!(result.errors, 0, "{source}: {way}\n{}", page.report());
            assert_no_requests(&mut page, source);
        }
    }
}

#[test]
fn a_script_address_in_an_inserted_drawing_does_not_run() {
    let (mut doc, mut forms, mut page) = page("<!doctype html><body><div id=host></div></body>");
    let result = page.console_eval(&mut doc, &mut forms, "var host=document.getElementById('host');host.innerHTML='<svg><a href=\"javascript:window.ran=1\"><circle r=1 /></a></svg>';var link=host.firstChild.firstChild,clicks=0;link.addEventListener('click',function(){clicks++});");
    assert_eq!(result.errors, 0, "{}", page.report());
    let link = (0..doc.nodes.len()).find(|&node| doc.attr(node, "href").is_some()).unwrap();
    page.begin_job();
    let input = AnchorMouseInput { button: 0, client_x: 1.0, client_y: 1.0, screen_x: 1.0, screen_y: 1.0, ctrl: false, shift: false, alt: false, meta: false };
    let outcome = page.anchor_mouse(&mut doc, &mut forms, link, input);
    assert_eq!((outcome.errors, outcome.prevented), (0, false), "{}", page.report());
    let result = page.console_eval(&mut doc, &mut forms, "if(clicks!==1||window.ran!==undefined||link.getAttribute('href')!=='javascript:window.ran=1')throw 'ran';");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert!(!page.has_navigation_request());
}

#[test]
fn an_inserted_button_with_a_drawing_has_the_caption_of_a_parsed_one() {
    let source = "<button type=button> Go <svg><title>Close</title><path d='M0 0H1'/><text>t</text></svg><math><mi>x</mi></math></button>";
    for way in [
        "host.innerHTML=SOURCE;",
        "var h=document.createElement('div');h.innerHTML=SOURCE;host.appendChild(h.firstChild);",
        "var r=document.createRange();r.selectNodeContents(host);host.appendChild(r.createContextualFragment(SOURCE));",
        "var m=document.createElement('template');m.innerHTML=SOURCE;host.appendChild(document.importNode(m.content,true));",
        "host.innerHTML='<button type=button> Go </button>';var h=document.createElement('div');h.innerHTML='<svg><title>Close</title><path d=\"M0 0H1\"/><text>t</text></svg><math><mi>x</mi></math>';while(h.firstChild)host.firstChild.appendChild(h.firstChild);",
    ] {
        let (mut doc, mut forms, mut page) = page(&format!("<!doctype html><body><div id=expected>{source}</div><div id=host></div></body>"));
        let script = format!("{DUMP}var host=document.getElementById('host'),SOURCE={source:?};{way}if(host.textContent!==document.getElementById('expected').textContent)throw host.textContent;");
        assert_eq!(page.console_eval(&mut doc, &mut forms, &script).errors, 0, "{way}\n{}", page.report());
        let captions: Vec<_> = forms.controls.iter().filter(|(&node, _)| doc.nodes.connected(node)).map(|(_, control)| control.caption.as_str()).collect();
        assert_eq!(captions, ["Go tx", "Go tx"], "{way}");
    }
}
