//! Copies, imports and moves of elements keep every attribute, and an
//! attribute node that moves has the effect of a write.
use super::any_attribute_tests::{open, title};

/// Write the attributes that every test looks for, and read them back in order.
const HELPERS: &str = r#"
    var mark=function(e){e.setAttribute('is','x-part');e.setAttribute('title','first');
        e.setAttributeNS('urn:one','a:title','second');e.setAttributeNS('urn:two','title','third\ud800');
        e.setAttributeNS('http://www.w3.org/XML/1998/namespace','xml:lang','de');e.setAttributeNS('http://www.w3.org/2000/xmlns/','xmlns:q','urn:q');return e;};
    var show=function(e){return Array.prototype.slice.call(e.attributes).map(function(a){return a.prefix+'|'+a.localName+'|'+a.namespaceURI+'|'+a.value;}).join(' ');};
    var expect=function(e,from,label){if(show(e)!==show(from)||e.attributes.length!==from.attributes.length)throw label+': '+show(e);
        for(var i=0;i<e.attributes.length;i++)if(e.attributes[i]===from.attributes[i]||e.attributes[i].ownerElement!==e||e.attributes[i].ownerDocument!==e.ownerDocument)throw label+' node '+i;};
"#;

/// Run a test in a new page for every kind of element. The page cannot copy
/// or move some kinds at all, whatever their attributes are.
fn each(fixed: &[&str], body: &str) {
    let wrong = TAGS.iter().filter(|tag| !fixed.contains(tag)).filter_map(|tag| {
        let result = title(&mut open("<body><div id=host></div>"), &format!("{HELPERS}var tag='{tag}';{body}document.title='done';"));
        (result != "done").then(|| format!("{tag}: {result}"))
    }).collect::<Vec<_>>();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const TAGS: &[&str] = &["p", "div", "span", "a", "li", "area", "datalist", "param", "optgroup", "x-widget", "template", "style", "input", "textarea", "button", "meta-data", "noscript", "table", "slot"];

#[test]
fn copies_in_the_page_keep_every_attribute() {
    each(&["input", "button"], r#"
        var e=mark(document.createElement(tag));e.className='c';var copy=e.cloneNode(true);expect(copy,e,'copy');
        var box=document.createElement('div');box.appendChild(e);var deep=box.cloneNode(true);expect(deep.firstChild,e,'deep');
        deep.firstChild.removeAttribute('is');if(e.getAttribute('is')!=='x-part')throw 'shared';
    "#);
}

#[test]
fn imports_and_moves_between_documents_keep_every_attribute() {
    each(&["input", "button", "textarea", "template", "noscript"], r#"
        var other=document.implementation.createHTMLDocument('o'),e=mark(other.createElement(tag));other.body.appendChild(e);
        expect(document.importNode(e,true),e,'import');expect(other.importNode(e,true),e,'import in place');expect(e.cloneNode(true),e,'copy');
        var before=show(e),node=e.getAttributeNodeNS('urn:one','title'),host=document.getElementById('host');
            host.appendChild(e);if(show(e)!==before||e.getAttributeNodeNS('urn:one','title')!==node||node.ownerDocument!==document||!e.isConnected)throw 'move '+show(e);
            expect(e.cloneNode(false),e,'copy after the move');
    "#);
}

#[test]
fn templates_ranges_and_markup_keep_every_attribute() {
    let mut page = open("<body><div id=host></div>");
    assert_eq!(title(&mut page, &format!(r#"{HELPERS}
        var t=document.createElement('template');t.innerHTML='<p is=x-part title=t><b is=y>b</b></p>';mark(t.content.firstChild);
        var host=document.getElementById('host'),copy=t.content.cloneNode(true);expect(copy.firstChild,t.content.firstChild,'template content');
        host.appendChild(document.importNode(t.content,true));expect(host.firstChild,t.content.firstChild,'imported content');
        var r=document.createRange();r.selectNode(host.firstChild);expect(r.cloneContents().firstChild,host.firstChild,'range');
        var made=r.createContextualFragment('<button is=z>x</button><span is=q>y</span><svg><g is=w /></svg>');
        host.innerHTML='<ul is=list><li is=item>1</li></ul><button is=big><div is=in>x</div></button>';
        host.appendChild(t.content);document.title=[made.childNodes.length,made.firstChild.getAttribute('is'),host.firstChild.getAttribute('is'),host.firstChild.firstChild.getAttribute('is'),
            host.childNodes[1].firstChild.getAttribute('is'),host.lastChild.getAttributeNS('urn:one','title')].join();"#)), "3,z,list,item,in,second");
}

#[test]
fn an_attribute_node_moves_between_elements_of_every_kind() {
    each(&["input", "button"], r#"
        var from=mark(document.createElement('p')),to=document.createElement(tag);while(from.attributes.length){
            var node=from.attributes[0];from.removeAttributeNode(node);if(node.ownerElement!==null)throw 'removed';
            if(to.setAttributeNode(node)!==null||node.ownerElement!==to)throw 'set';}
        expect(to.cloneNode(false),to,'moved');
        var next=document.createAttributeNS('urn:one','b:title');next.value='new';var old=to.setAttributeNodeNS(next);
        if(old.value!=='second'||old.prefix!=='a'||old.ownerElement!==null||to.attributes[2]!==next||to.getAttributeNS('urn:one','title')!=='new')throw 'the place stays';
        var adopted=document.implementation.createHTMLDocument('').createAttribute('data-from');adopted.value='far';to.setAttributeNode(adopted);
        if(adopted.ownerDocument!==document||to.getAttribute('data-from')!=='far')throw 'from another document';
        try{document.createElement('i').setAttributeNode(adopted);throw 'in use';}catch(e){if(e.name!=='InUseAttributeError')throw e;}
    "#);
}

#[test]
fn documents_without_a_window_keep_names_and_namespaces() {
    let mut page = open("<body><div id=host><p id=live>x</p></div>");
    for code in [
        r#"var x=document.implementation.createDocument('urn:r','r',null),e=mark(x.createElementNS('urn:r','q:e'));e.setAttribute('Mixed','1');e.setAttribute('mixed','2');
            x.documentElement.appendChild(e);expect(e.cloneNode(true),e,'copy');expect(x.cloneNode(true).documentElement.firstChild,e,'document');if(e.getAttribute('Mixed')!=='1')throw 'case';"#,
        r#"var r=new DOMParser().parseFromString('<r xmlns:a="urn:one" b="1" a:b="2"/>','application/xml').documentElement;
            if(show(r)!=='xmlns|a|http://www.w3.org/2000/xmlns/|urn:one null|b|null|1 a|b|urn:one|2')throw show(r);expect(r.cloneNode(true),r,'parsed');"#,
        r#"var live=mark(document.getElementById('live')),n=live.getAttributeNode('is'),o=document.implementation.createHTMLDocument('o'),before=show(live);o.adoptNode(live);
            if(show(live)!==before||n.ownerElement!==live||n.ownerDocument!==o)throw 'adopted '+show(live);document.getElementById('host').appendChild(live);if(show(live)!==before||n.ownerDocument!==document)throw 'back';"#,
        r#"var e=mark(document.createElementNS('urn:r','q:e'));expect(e.cloneNode(true),e,'copy');"#,
    ] { assert_eq!(title(&mut page, &format!("{HELPERS}{code}document.title='good';")), "good"); }
}

#[test]
fn made_and_copied_attribute_nodes_have_no_owner() {
    let mut page = open("<body>");
    assert_eq!(title(&mut page, r#"var a=document.createAttribute('Up'),b=document.createAttributeNS(null,'Up'),p=document.createElement('p'),out=[a.name,b.name,a.ownerElement];
        p.setAttributeNode(a);p.setAttributeNodeNS(b);out.push(p.getAttributeNames().join('+'));
        var copy=a.cloneNode(true),far=document.implementation.createHTMLDocument('').importNode(a,true);
        out.push(copy!==a,copy.ownerElement,copy.name,far.ownerElement,far.ownerDocument!==document,a.ownerElement===p,a.parentNode);
        ['','a b','a>','a=','a/','<'].forEach(function(name){try{p.setAttribute(name,'v');out.push(name);}catch(e){out.push(e.name);}});document.title=out.join();"#),
        "up,Up,,up+Up,true,,up,,true,true,,InvalidCharacterError,InvalidCharacterError,InvalidCharacterError,InvalidCharacterError,InvalidCharacterError,<");
}

/// What the page wants to load after a script changed an element.
fn requests(markup: &str, code: &str) -> String {
    let mut page = open(markup);
    let mut result = title(&mut page, &format!("var get=function(id){{return document.getElementById(id);}},node=function(name,value){{var a=document.createAttribute(name);a.value=value;return a;}};{code}document.title='done';"));
    let dynamic = &page.2.state.dynamic;
    result.push_str(&format!(" scripts {} sheets {} pictures {}", dynamic.pending.len(), page.2.state.stylesheets.pending.len(), page.2.state.images.has_changes()));
    result
}

#[test]
fn an_attribute_node_loads_what_a_written_attribute_loads() {
    let markup = "<body><script id=s></script><link id=l><style id=c>p{color:red}</style><img id=i>";
    for (id, name, value, loads) in [
        ("s", "src", "/a.js", "done scripts 1 sheets 0 pictures false"),
        ("l", "href", "/a.css", "done scripts 0 sheets 0 pictures false"),
        ("c", "media", "print", "done scripts 0 sheets 0 pictures false"),
        ("i", "src", "/a.png", "done scripts 0 sheets 0 pictures true"),
    ] {
        let written = requests(markup, &format!("get('{id}').setAttribute('{name}','{value}');"));
        assert_eq!(requests(markup, &format!("get('{id}').setAttributeNode(node('{name}','{value}'));")), written, "{id} {name}");
        assert_eq!(written, loads, "{id} {name}");
    }
    let sheet = "get('l').setAttribute('rel','stylesheet');";
    let written = requests(markup, &format!("{sheet}get('l').setAttribute('href','/a.css');"));
    assert_eq!(requests(markup, &format!("{sheet}get('l').setAttributeNode(node('href','/a.css'));")), written);
    assert_eq!(requests(markup, "get('l').setAttributeNode(node('href','/a.css'));get('l').setAttributeNode(node('rel','stylesheet'));"), written);
    assert_eq!(written, "done scripts 0 sheets 1 pictures false");
}
