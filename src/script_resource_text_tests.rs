//! Changes of the text of style and script elements, in the page and outside.
use super::*;

const PAGE: &str = "<!doctype html><html><head><style id=css>i{}</style><script id=code type=text/plain>i{}</script></head><body><p id=p>x</p><svg><style id=drawing>i{}</style><script id=svgcode type=text/plain>i{}</script></svg></body></html>";

fn page(markup: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse_loaded_document_with_scripting(markup, true, &|| Ok(())).unwrap();
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    page.set_location(&crate::navigation::Location::home());
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    (doc, forms, page)
}

fn eval(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    assert_eq!(page.console_eval(doc, forms, source).errors, 0, "{source}: {}", page.report());
}

/// The number of rules of all sheets, and the color of the paragraph.
fn rules(page: &Page) -> usize { page.state.stylesheets.source_rules }
fn color(doc: &mut Document, forms: &mut Forms, page: &mut Page, expected: &str) {
    eval(doc, forms, page, &format!("var is=getComputedStyle(document.getElementById('p')).color;if(is!=='{expected}')throw 'color '+is;"));
}

#[test]
fn every_way_of_changing_the_text_changes_the_rules() {
    let ways = [
        ("x.appendChild(document.createTextNode(css))", "i{}b{color:red}"), ("x.append(css)", "i{}b{color:red}"),
        ("x.prepend(css)", "b{color:red}i{}"), ("x.insertBefore(document.createTextNode(css),x.firstChild)", "b{color:red}i{}"),
        ("var part=new DocumentFragment();part.append(css,document.createComment('b{}'),css);x.appendChild(part)", "i{}b{color:red}b{color:red}"),
        ("x.insertAdjacentText('beforeend',css)", "i{}b{color:red}"), ("x.insertAdjacentText('afterbegin',css)", "b{color:red}i{}"),
        ("x.textContent=css", "b{color:red}"), ("x.innerHTML=css", "b{color:red}"), ("x.replaceChildren(css,css)", "b{color:red}b{color:red}"),
        ("x.replaceChildren()", ""), ("x.textContent=''", ""), ("x.innerHTML=''", ""),
        ("x.firstChild.data=css", "b{color:red}"), ("x.firstChild.nodeValue=css", "b{color:red}"), ("x.firstChild.appendData(css)", "i{}b{color:red}"),
        ("x.firstChild.insertData(0,css)", "b{color:red}i{}"), ("x.firstChild.replaceData(0,1,'p')", "p{}"),
        ("x.firstChild.remove()", ""), ("x.removeChild(x.firstChild)", ""), ("document.createElement('p').append(x.firstChild)", ""),
        ("x.replaceChild(document.createTextNode(css),x.firstChild)", "b{color:red}"), ("x.firstChild.replaceWith(css,css)", "b{color:red}b{color:red}"),
        ("x.firstChild.before(css)", "b{color:red}i{}"), ("x.firstChild.after(css)", "i{}b{color:red}"),
        ("x.append(css);x.moveBefore(x.lastChild,x.firstChild)", "b{color:red}i{}"),
        ("x.firstChild.splitText(1);x.childNodes[1].data='{}'+css", "i{}b{color:red}"), ("x.append(css);x.normalize();x.firstChild.data+='u{}'", "i{}b{color:red}u{}"),
        ("var range=new Range();range.selectNodeContents(x);range.insertNode(document.createTextNode(css))", "b{color:red}i{}"),
        ("var range=new Range();range.selectNodeContents(x);range.deleteContents()", ""),
    ];
    for (name, make, in_page) in [
        ("parsed", "x=document.getElementById('css')", true), ("drawing", "x=document.getElementById('drawing')", true),
        ("created", "x=document.createElement('style');x.append('i{}')", false),
        ("connected", "x=document.createElement('style');document.body.append(x);x.append('i{}')", true),
        ("created drawing", "x=document.createElementNS('http://www.w3.org/2000/svg','style');document.querySelector('svg').append(x);x.append('i{}')", true),
        ("parsed script", "x=document.getElementById('code')", false), ("drawing script", "x=document.getElementById('svgcode')", false),
        ("created script", "x=document.createElement('script');x.type='text/plain';document.body.append(x);x.append('i{}')", false),
    ] {
        for (way, expected) in ways {
            let (mut doc, mut forms, mut page) = page(PAGE);
            eval(&mut doc, &mut forms, &mut page, &format!("var x,css='b{{color:red}}';{make};var log=new MutationObserver(function(){{}});log.observe(x,{{childList:true,characterData:true,subtree:true}});"));
            let before = rules(&page);
            eval(&mut doc, &mut forms, &mut page, &format!("{way};if(x.textContent!=='{expected}')throw 'text '+x.textContent;if(!log.takeRecords().length)throw 'records';"));
            let after = if in_page { before - 1 + expected.matches('{').count() } else { before };
            assert_eq!(rules(&page), after, "{name}: {way}");
        }
    }
}

#[test]
fn a_style_in_the_page_takes_effect_with_its_text() {
    let (mut doc, mut forms, mut page) = page("<!doctype html><html><head></head><body><p id=p>x</p></body></html>");
    for (source, expected) in [
        ("var style=document.createElement('style');document.head.appendChild(style);style.appendChild(document.createTextNode('p{color:rgb(1,1,1)}'))", "rgb(1, 1, 1)"),
        ("style.append('p{color:rgb(2,2,2)}')", "rgb(2, 2, 2)"),
        ("style.lastChild.remove()", "rgb(1, 1, 1)"),
        ("style.firstChild.data='p{color:rgb(3,3,3)}'", "rgb(3, 3, 3)"),
        ("style.media='print'", "rgb(38, 54, 74)"),
        ("style.media='all'", "rgb(3, 3, 3)"),
        ("style.remove();style.textContent='p{color:rgb(4,4,4)}'", "rgb(38, 54, 74)"),
        ("document.body.append(style)", "rgb(4, 4, 4)"),
        ("style.replaceChildren()", "rgb(38, 54, 74)"),
    ] {
        eval(&mut doc, &mut forms, &mut page, source);
        color(&mut doc, &mut forms, &mut page, expected);
    }
    assert_eq!((page.state.stylesheets.source_bytes, rules(&page)), (0, 0));
}

#[test]
fn styles_in_markup_take_effect_where_they_are() {
    let (mut doc, mut forms, mut page) = page("<!doctype html><html><head></head><body><div id=box></div><p id=p>x</p></body></html>");
    page.state.dynamic.policy.add_header("style-src 'nonce-Good'");
    for (markup, expected, count) in [
        ("<div><style nonce=Good>p{color:rgb(1,1,1)}</style></div>", "rgb(1, 1, 1)", 1),
        ("<style nonce=Good>p{color:rgb(1,1,1)}</style><svg><style nonce=Good>p{color:rgb(2,2,2)}</style></svg>", "rgb(2, 2, 2)", 2),
        ("<style>p{color:rgb(3,3,3)}</style><style nonce=Good>i{}</style>", "rgb(38, 54, 74)", 1),
        ("none", "rgb(38, 54, 74)", 0),
    ] {
        for way in ["box.innerHTML=markup", "var part=document.createElement('div');part.innerHTML=markup;box.replaceChildren(part)",
            "var range=new Range();range.selectNodeContents(box);box.replaceChildren(range.createContextualFragment(markup))",
            "var held=document.createElement('template');held.innerHTML=markup;box.replaceChildren(document.importNode(held.content,true))",
            "box.innerHTML=markup;var copy=box.cloneNode(true);box.replaceWith(copy)"] {
            eval(&mut doc, &mut forms, &mut page, &format!("var box=document.getElementById('box'),markup='{markup}';{way};"));
            assert_eq!(rules(&page), count, "{markup}");
            color(&mut doc, &mut forms, &mut page, expected);
        }
    }
}

#[test]
fn the_policy_applies_to_each_new_text() {
    let (mut doc, mut forms, mut page) = page("<!doctype html><html><head><style id=plain></style><style id=named nonce=Good></style></head><body><p id=p>x</p><svg><style id=drawing></style></svg></body></html>");
    page.state.dynamic.policy.add_header("style-src 'nonce-Good'");
    for id in ["plain", "drawing"] {
        eval(&mut doc, &mut forms, &mut page, &format!("document.getElementById('{id}').append('p{{color:rgb(1,1,1)}}');"));
        color(&mut doc, &mut forms, &mut page, "rgb(38, 54, 74)");
        assert_eq!(rules(&page), 0, "{id}");
    }
    assert!(page.report().contains("Content Security Policy"), "{}", page.report());
    eval(&mut doc, &mut forms, &mut page, "document.getElementById('named').append('p{color:rgb(2,2,2)}');");
    color(&mut doc, &mut forms, &mut page, "rgb(2, 2, 2)");
    // Another type than CSS has no rules either.
    eval(&mut doc, &mut forms, &mut page, "var named=document.getElementById('named');named.setAttribute('type','text/other');named.append('p{}');");
    color(&mut doc, &mut forms, &mut page, "rgb(38, 54, 74)");
    assert_eq!(rules(&page), 0);
}

#[test]
fn a_sheet_over_the_limit_has_no_rules_until_it_is_smaller() {
    let (mut doc, mut forms, mut page) = page("<!doctype html><html><head><style id=css>p{color:rgb(1,1,1)}</style></head><body><p id=p>x</p></body></html>");
    doc.stylesheet_limits.sheet_bytes = 40;
    eval(&mut doc, &mut forms, &mut page, "var css=document.getElementById('css');css.append('p{color:rgb(2,2,2)}p{color:rgb(3,3,3)}');if(css.childNodes.length!==2)throw 'text';");
    assert_eq!((rules(&page), page.state.stylesheets.source_bytes), (0, 0));
    assert!(page.report().contains("byte allowance"), "{}", page.report());
    color(&mut doc, &mut forms, &mut page, "rgb(38, 54, 74)");
    eval(&mut doc, &mut forms, &mut page, "css.firstChild.remove();css.firstChild.data='p{color:rgb(4,4,4)}';");
    color(&mut doc, &mut forms, &mut page, "rgb(4, 4, 4)");
    assert_eq!(rules(&page), 1);
}

#[test]
fn an_empty_script_in_the_page_runs_once_it_has_text() {
    for make in ["x=document.createElement('script');document.body.append(x)", "x=document.getElementById('empty')"] {
        for way in ["x.appendChild(document.createTextNode(code))", "x.append(code)", "x.prepend(code)", "x.insertAdjacentText('beforeend',code)", "x.textContent=code", "x.text=code",
            "x.innerText=code", "x.innerHTML=code", "x.replaceChildren(code)", "x.append('');x.firstChild.data=code", "x.append('');x.firstChild.replaceWith(code)", "x.append('');x.replaceChild(document.createTextNode(code),x.firstChild)"] {
            let (mut doc, mut forms, mut page) = page("<!doctype html><html><head></head><body><script id=empty></script></body></html>");
            eval(&mut doc, &mut forms, &mut page, &format!("var ran=0,code='ran++;',x;{make};{way};"));
            eval(&mut doc, &mut forms, &mut page, &format!("if(ran!==1)throw {way:?}+ran;x.append(code);x.textContent='ran=9';x.innerHTML='ran=8';x.firstChild.data=code;"));
            eval(&mut doc, &mut forms, &mut page, &format!("if(ran!==1)throw 'again '+{way:?}+ran;if(x.text!==code)throw x.text;"));
        }
    }
}

#[test]
fn a_waiting_script_runs_when_text_leaves_it() {
    for way in ["note.remove()", "x.removeChild(note)", "document.body.append(note)", "document.createElement('p').append(note)", "note.replaceWith()", "document.body.replaceChild(note,document.getElementById('p'))"] {
        let (mut doc, mut forms, mut page) = page("<!doctype html><html><head></head><body><p id=p>x</p></body></html>");
        eval(&mut doc, &mut forms, &mut page, "var ran=0,x=document.createElement('script'),note=document.createTextNode(';');x.type='text/plain';x.append('ran++;',note);document.body.append(x);x.type='';if(ran!==0)throw 'data';");
        eval(&mut doc, &mut forms, &mut page, &format!("{way};if(ran!==1||x.text!=='ran++;')throw {way:?}+ran;"));
    }
}

#[test]
fn a_script_that_changes_its_own_text_runs_its_first_text() {
    let mut doc = crate::html::parse_loaded_document_with_scripting("<!doctype html><html><body><script>var own=document.currentScript;own.textContent='document.title=1';own.append(';document.title=2');document.title='own '+own.childNodes.length;</script></body></html>", true, &|| Ok(())).unwrap();
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    let node = (0..doc.nodes.len()).find(|&node| tag(&doc, node) == "script").unwrap();
    let NodeKind::Text(source) = &doc.nodes[doc.nodes[node].children[0]].kind else { panic!("inline source") };
    let script = Script { node, source: source.to_string().into(), label: "inline".into() };
    assert_eq!(page.start(&mut doc, &mut forms, &[script]).errors, 0, "{}", page.report());
    assert_eq!(doc.title, "own 2");
}

#[test]
fn markup_is_text_and_elements_are_refused_inside() {
    let (mut doc, mut forms, mut page) = page(PAGE);
    eval(&mut doc, &mut forms, &mut page, r#"
for (var id of ['css','code']) {
    var x=document.getElementById(id);
    x.innerHTML='<b>&amp;\r\n</b><!--c-->';
    if(x.childNodes.length!==1||x.firstChild.data!=='<b>&amp;\n</b><!--c-->')throw 'markup '+x.firstChild.data;
    x.innerHTML='a\ud800';
    if(x.firstChild.data!=='a\ud800')throw 'units';
    x.append(document.createComment('note'),document.createProcessingInstruction('a','b'));
    if(x.childNodes.length!==3||x.lastChild.previousSibling.data!=='note'||x.textContent!=='a\ud800')throw 'other nodes';
    var caught=0,part=new DocumentFragment();part.append('t',document.createElement('b'));
    for (var change of [()=>x.append(document.createElement('b')),()=>x.append(part),()=>x.replaceChild(document.createElement('b'),x.firstChild),()=>x.replaceChildren(part)])
        try{change();}catch(error){if(error.name==='NotSupportedError')caught++;}
    if(caught!==4||x.childNodes.length!==3||part.childNodes.length!==2)throw 'elements '+caught;
}
"#);
}
