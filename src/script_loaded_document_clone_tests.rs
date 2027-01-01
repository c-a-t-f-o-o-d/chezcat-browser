//! Loaded and child documents clone into independent inert documents.
//! https://dom.spec.whatwg.org/#concept-node-clone
use super::*;

const SOURCE: &str = "<!doctype html><html lang=en><head><title>Loaded</title><base id=base href=/assets/></head><body class=page>\
<!--note--><p id=first data-x=v>One <b>two</b></p><template id=host><i id=inside>Deep</i><template><u>Nested</u></template></template>\
<form id=form><input id=text name=t value=start><input id=check type=checkbox><textarea id=area>words</textarea><select id=pick><option>a<option selected>b</select><button id=go>Go</button></form>\
<svg id=art viewBox='0 0 1 1'><path d='M0 0'/></svg><script id=code>window.runs=(window.runs||0)+1;</script></body></html>";

const CHECK: &str = "var NS='http://www.w3.org/1999/xhtml';\
function check(value,name){if(!value)throw new Error('failed: '+name);}\
function same(actual,expected,name){if(actual!==expected)throw new Error('failed: '+name+' expected '+String(expected)+' got '+String(actual));}\
function fails(action,type,name){var caught=null;try{action();}catch(error){caught=error;}\
if(!caught)throw new Error('no exception: '+name);if(caught.name!==type)throw new Error('failed: '+name+' threw '+caught.name+' '+caught.message);}\
function all(root){var out=[],stack=[root];while(stack.length){var node=stack.pop();out.push(node);for(var i=node.childNodes.length-1;i>=0;i--)stack.push(node.childNodes[i]);}return out;}";

fn load(source: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(source);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_location(&crate::navigation::address("https://clone.test/dir/page?q=1#part", &crate::navigation::Location::home()).unwrap());
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    (doc, forms, page)
}

fn run_in(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    let source = format!("(function(){{{CHECK}{source}}})();");
    assert_eq!(page.console_eval(doc, forms, &source).errors, 0, "{source}\n{}", page.report());
}

fn run(source: &str) {
    let (mut doc, mut forms, mut page) = load(SOURCE);
    run_in(&mut doc, &mut forms, &mut page, source);
}

#[test]
fn loaded_document_clone_deep_copy_has_new_identities_and_equal_structure() {
    run("var copy=document.cloneNode(true),old=all(document),made=all(copy);check(copy!==document,'new document');same(Object.getPrototypeOf(copy),Document.prototype,'interface');\
same(copy.nodeType,9,'type');same(copy.ownerDocument,null,'ownerDocument');same(copy.defaultView,null,'no browsing context');same(copy.isEqualNode(document),true,'equal tree');same(made.length,old.length,'node count');\
for(var i=1;i<made.length;i++){check(made[i]!==old[i],'new node '+i);same(made[i].nodeType,old[i].nodeType,'node type '+i);same(made[i].nodeName,old[i].nodeName,'node name '+i);same(made[i].ownerDocument,copy,'new owner '+i);\
same(old[i].ownerDocument,document,'old owner '+i);same(made[i].isConnected,true,'connected in copy '+i);for(var kind of [Element,HTMLElement,SVGElement,HTMLTemplateElement,HTMLInputElement,HTMLSelectElement,HTMLScriptElement,Text,Comment,DocumentType])same(made[i] instanceof kind,old[i] instanceof kind,'interface '+made[i].nodeName);}\
check(copy.doctype!==document.doctype&&copy.doctype.name==='html','doctype');same(copy.documentElement,copy.childNodes[1],'root');same(copy.head.parentNode,copy.documentElement,'head');same(copy.body.className,'page','body');\
same(copy.getElementById('first').textContent,'One two','lookup');same(copy.querySelector('p > b').textContent,'two','selector');same(copy.title,'Loaded','title');same(copy.getElementsByTagName('path')[0].namespaceURI,'http://www.w3.org/2000/svg','namespace');");
}

#[test]
fn loaded_document_clone_shallow_copy_keeps_only_metadata() {
    run("for(var argument of [[],[false],[undefined]]){var copy=document.cloneNode.apply(document,argument);same(copy.childNodes.length,0,'no children');same(copy.documentElement,null,'no root');same(copy.doctype,null,'no doctype');\
same(copy.body,null,'no body');same(copy.contentType,'text/html','content type');same(copy.compatMode,'CSS1Compat','mode');same(copy.characterSet,document.characterSet,'encoding');same(copy.URL,document.URL,'URL');\
same(copy.baseURI,document.URL,'base without the base element');same(copy.createElement('DIV').localName,'div','HTML kind');var root=copy.createElement('html');copy.appendChild(root);same(copy.documentElement,root,'usable copy');}\
same(document.childNodes.length,2,'source kept');");
}

#[test]
fn loaded_document_clone_keeps_mode_encoding_and_content_type() {
    for (source, compat, mode) in [
        ("<html><body>x</body></html>", "BackCompat", crate::html::DocumentMode::Quirks),
        ("<!doctype html PUBLIC \"-//W3C//DTD HTML 4.01 Transitional//EN\" \"x\"><html><body>x</body></html>", "CSS1Compat", crate::html::DocumentMode::LimitedQuirks),
        ("<!doctype html><html><body>x</body></html>", "CSS1Compat", crate::html::DocumentMode::NoQuirks),
    ] {
        let mut doc = crate::html::parse(source);
        assert_eq!(doc.mode, mode);
        doc.scripting_enabled = true;
        doc.encoding = crate::text_codec::Encoding::label("windows-1252").unwrap();
        doc.content_type = "text/plain".into();
        let mut forms = Forms::new(&doc);
        let mut page = Page::new();
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        run_in(&mut doc, &mut forms, &mut page, &format!("for(var deep of [true,false]){{var copy=document.cloneNode(deep),again=copy.cloneNode(deep);\
for(var item of [copy,again]){{same(item.compatMode,'{compat}','mode');same(item.characterSet,'windows-1252','encoding');same(item.contentType,'text/plain','content type');same(item.URL,'about:blank','URL');}}}}"));
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        let Value::Host(copy) = bridge.clone_node(DOCUMENT, true).unwrap() else { panic!("document copy") };
        assert_eq!(bridge.inert_document_mode_for_node(copy), Some(mode));
        assert_eq!(bridge.inert_document_kind_for_node(copy), Some(crate::html::DocumentKind::Html));
    }
}

#[test]
fn loaded_document_clone_has_its_own_implementation() {
    run("var one=document.cloneNode(true),two=document.cloneNode(false);check(one.implementation!==document.implementation,'new implementation');check(one.implementation!==two.implementation,'separate implementations');\
same(one.implementation,one.implementation,'stable');same(one.implementation.createHTMLDocument('x').title,'x','usable');var type=one.implementation.createDocumentType('html','','');same(type.ownerDocument,one,'associated document');");
}

#[test]
fn loaded_document_clone_has_its_own_base_url() {
    let (mut doc, mut forms, mut page) = load(SOURCE);
    run_in(&mut doc, &mut forms, &mut page, "window.copy=document.cloneNode(true);window.bare=document.cloneNode(false);\
same(copy.URL,document.URL,'document URL');same(copy.baseURI,'https://clone.test/assets/','base element in copy');same(bare.baseURI,document.URL,'its own address');");
    page.set_location(&crate::navigation::address("https://moved.test/elsewhere/", &crate::navigation::Location::home()).unwrap());
    run_in(&mut doc, &mut forms, &mut page, "same(document.baseURI,'https://moved.test/elsewhere/','source base changed');\
same(copy.baseURI,'https://clone.test/assets/','independent of source');same(bare.baseURI,'https://clone.test/dir/page?q=1#part','its own address stays');var held=copy.getElementById('base');held.setAttribute('href','/mine/');same(copy.baseURI,'https://clone.test/mine/','current element in copy');\
held.parentNode.removeChild(held);same(copy.URL,'https://clone.test/dir/page?q=1#part','URL stays separate');same(copy.baseURI,copy.URL,'its own address without the element');\
var root=bare.createElement('html'),later=bare.createElement('base');later.setAttribute('href','https://later.test/x/');root.appendChild(later);bare.appendChild(root);same(bare.baseURI,'https://later.test/x/','later base');\
bare.removeChild(root);same(bare.baseURI,bare.URL,'its own address again');");
}

#[test]
fn loaded_document_clone_copies_template_contents_to_a_new_owner() {
    run("var host=document.getElementById('host'),ordinary=document.createElement('em');host.appendChild(ordinary);var owner=host.content.ownerDocument,copy=document.cloneNode(true),made=copy.getElementById('host');\
same(made.childNodes.length,1,'ordinary child');same(made.firstChild.ownerDocument,copy,'ordinary owner');check(made.content!==host.content,'new contents');same(made.content.childNodes.length,2,'contents');same(made.content.firstChild.id,'inside','content child');\
var target=made.content.ownerDocument;check(target!==owner&&target!==copy&&target!==document,'new template owner');same(copy.createElement('template').content.ownerDocument,target,'associated owner');\
same(made.content.lastChild.content.ownerDocument,target,'nested owner');same(made.content.lastChild.content.firstChild.textContent,'Nested','nested contents');same(copy.getElementById('inside'),null,'contents are not document descendants');\
made.content.firstChild.textContent='changed';same(host.content.firstChild.textContent,'Deep','source contents');same(host.content.ownerDocument,owner,'source owner');\
var shallow=document.cloneNode(false);check(shallow.createElement('template').content.ownerDocument!==target,'owner per copy');");
}

#[test]
fn loaded_document_clone_and_source_change_independently() {
    run("var hits=0,first=document.getElementById('first');first.addEventListener('ping',function(){hits++;});first.extra={};document.extra=1;var observer=new MutationObserver(function(){});observer.observe(document,{childList:true,attributes:true,characterData:true,subtree:true});\
var length=document.getElementsByTagName('*').length,copy=document.cloneNode(true),made=copy.getElementById('first');same(observer.takeRecords().length,0,'no source records');same(copy.extra,undefined,'document property');same(made.extra,undefined,'node property');\
made.dispatchEvent(new Event('ping'));same(hits,0,'listeners stay with the source');made.setAttribute('data-x','copy');made.firstChild.data='changed ';made.appendChild(copy.createElement('hr'));copy.querySelector('title').textContent='Copy';\
same(first.getAttribute('data-x'),'v','source attribute');same(first.textContent,'One two','source text');same(document.title,'Loaded','source title');same(document.getElementsByTagName('*').length,length,'source tree');same(observer.takeRecords().length,0,'no records from the copy');\
first.setAttribute('data-x','source');first.firstChild.data='later ';same(made.getAttribute('data-x'),'copy','copy attribute');same(made.firstChild.data,'changed ','copy text');same(copy.title,'Copy','copy title');same(window.runs,undefined,'scripts in the copy do not run');");
}

#[test]
fn loaded_document_clone_keeps_changed_control_state_through_import() {
    run("var text=document.getElementById('text'),check_=document.getElementById('check'),area=document.getElementById('area');text.value='typed';check_.checked=true;area.value='edited';\
var copy=document.cloneNode(true),again=copy.cloneNode(true);same(copy.getElementById('text').getAttribute('value'),'start','default stays');text.value='later';check_.checked=false;area.value='after';\
for(var item of [copy,again]){var a=document.importNode(item.getElementById('text'),true),b=document.importNode(item.getElementById('check'),true),c=document.importNode(item.getElementById('area'),true);\
same(a.value,'typed','value');same(a.defaultValue,'start','default value');same(b.checked,true,'checkedness');same(b.defaultChecked,false,'default checkedness');same(c.value,'edited','raw value');same(c.defaultValue,'words','textarea default');\
a.setAttribute('value','new');same(a.value,'typed','dirty value');b.setAttribute('checked','');b.removeAttribute('checked');same(b.checked,true,'dirty checkedness');}\
copy.getElementById('text').setAttribute('data-kept','1');same(document.importNode(copy.getElementById('text'),true).value,'typed','state after an attribute change');");
    run("var copy=document.cloneNode(true),field=copy.getElementById('text');field.setAttribute('value','changed default');same(document.importNode(field,true).value,'changed default','clean value follows its default');\
same(document.importNode(copy.getElementById('check'),true).checked,false,'clean checkedness');");
}

#[test]
fn loaded_document_clone_nodes_can_return_to_the_document() {
    run("var copy=document.cloneNode(true),made=copy.getElementById('first'),mount=document.body;var moved=document.adoptNode(made);same(moved,made,'same node');same(copy.getElementById('first'),null,'left the copy');\
moved.id='second';mount.appendChild(moved);same(document.getElementById('second'),made,'connected');same(made.ownerDocument,document,'owner');var other=document.importNode(copy.body.firstChild,true);same(other.data,'note','imported comment');");
}

#[test]
fn loaded_document_clone_works_for_child_documents() {
    let (mut doc, mut forms, mut page) = load(SOURCE);
    run_in(&mut doc, &mut forms, &mut page, "var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var child=frame.contentDocument;\
for(var deep of [true,false]){var copy=child.cloneNode(deep);check(copy!==child&&copy!==document,'new document');same(copy.ownerDocument,null,'owner');same(copy.defaultView,null,'no browsing context');\
same(copy.characterSet,child.characterSet,'encoding');same(copy.contentType,'text/html','content type');same(copy.URL,'about:blank','URL');same(copy.baseURI,'about:blank','a copy has the base of its own address');check(copy.implementation!==document.implementation,'implementation');\
same(copy.childNodes.length,deep?child.childNodes.length:0,'children');if(deep){same(copy.isEqualNode(child),true,'equal');same(copy.body.ownerDocument,copy,'body owner');same(copy.head.parentNode,copy.documentElement,'head');\
copy.body.appendChild(copy.createElement('p'));same(copy.body.childNodes.length,1,'changed copy');}}same(child.body.ownerDocument,child,'source owner');\
var saved=frame.contentWindow.Node.prototype.cloneNode;same(saved.call(document,true).title,'Loaded','saved child method');");
    let bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
    let mode = bridge.contains_child_document(512).unwrap().mode;
    let copies = bridge.inert_node_count();
    assert!(copies > 0 && bridge.loaded_document(513));
    let mut bridge = bridge;
    let Value::Host(copy) = bridge.clone_node(513, true).unwrap() else { panic!("child copy") };
    assert_eq!(bridge.inert_document_mode_for_node(copy), Some(mode));
}

#[test]
fn loaded_document_clone_refusal_changes_nothing_and_recovers() {
    let (mut doc, mut forms, mut page) = load(SOURCE);
    run_in(&mut doc, &mut forms, &mut page, "document.getElementById('host').content;window.copy=document.cloneNode(true);");
    let limits = (page.state.retained_limit, page.state.copy_work);
    for storage in [true, false] {
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        let before = (bridge.state.retained, bridge.state.dom_commits, bridge.inert_node_count(), bridge.doc.nodes.len());
        if storage { bridge.state.retained_limit = bridge.state.retained; } else { bridge.state.copy_work = 0; }
        assert!(bridge.clone_node(DOCUMENT, true).is_err());
        (bridge.state.retained_limit, bridge.state.copy_work) = limits;
        assert_eq!((bridge.state.retained, bridge.state.dom_commits, bridge.inert_node_count(), bridge.doc.nodes.len()), before);
    }
    run_in(&mut doc, &mut forms, &mut page, "same(document.cloneNode(true).isEqualNode(document),true,'recovered');same(copy.isEqualNode(document),true,'earlier copy kept');");
}

#[test]
fn loaded_document_clone_attributes_are_exact_and_detached() {
    run("var source=document.createElement('p');source.setAttribute('data-raw','a\\ud800b');source.setAttributeNS('urn:x','p:Name','kept');document.body.appendChild(source);var free=document.createAttributeNS('urn:y','q:Free');free.value='\\udc00x';\
var observer=new MutationObserver(function(){});observer.observe(source,{attributes:true});for(var attr of [source.getAttributeNode('data-raw'),source.getAttributeNodeNS('urn:x','Name'),free]){var holder=attr.ownerElement;same(holder,attr===free?null:source,'source state');attr.extra=1;\
var inert=document.implementation.createDocument(null,'');for(var copy of [attr.cloneNode(false),attr.cloneNode(true),document.importNode(attr,true),inert.importNode(attr,false)]){check(copy!==attr,'new attribute');same(copy.ownerElement,null,'detached');\
same(copy.namespaceURI,attr.namespaceURI,'namespace');same(copy.prefix,attr.prefix,'prefix');same(copy.localName,attr.localName,'local name');same(copy.name,attr.name,'name');same(copy.value,attr.value,'value units');same(copy.childNodes.length,0,'no children');same(copy.extra,undefined,'no author property');}\
same(attr.cloneNode(true).ownerDocument,document,'clone owner');same(inert.importNode(attr,true).ownerDocument,inert,'import owner');same(attr.ownerElement,holder,'source owner');}same(observer.takeRecords().length,0,'no records');");
}

#[test]
fn loaded_document_clone_includes_raw_text_and_fallback_content() {
    let (mut doc, mut forms, mut page) = load("<!doctype html><html><head><style id=sheet>#none{color:red}</style></head><body onload='window.hit=1'>\
<noscript id=plain><p>Fallback</p></noscript><iframe id=frame hidden>raw <b>text</b></iframe><object id=plugin hidden><param name=a><b id=other>alternative</b></object>\
<img id=art src=/none.png onerror='window.hit=2'><video id=clip></video><canvas id=board></canvas><custom-item is=odd>x</custom-item></body></html>");
    run_in(&mut doc, &mut forms, &mut page, "var hit=window.hit,copy=document.cloneNode(true),again=copy.cloneNode(true);for(var item of [copy,again]){var nodes=all(item);for(var node of nodes)if(node!==item)same(node.ownerDocument,item,'owner');\
same(item.getElementById('sheet').textContent,'#none{color:red}','style text');same(item.getElementById('plain').firstChild.nodeName,'P','noscript child');same(item.getElementById('plain').textContent,'Fallback','noscript text');same(item.getElementById('frame').textContent,'raw <b>text</b>','iframe text');\
same(item.getElementById('plugin').childNodes.length,2,'object children');same(item.getElementById('other').parentNode,item.getElementById('plugin'),'object fallback');same(item.body.getAttribute('onload'),'window.hit=1','handler text');\
same(item.getElementById('art').getAttribute('src'),'/none.png','image source');same(item.querySelector('custom-item').getAttribute('is'),'odd','is attribute');\
same(item.querySelectorAll('video,canvas').length,2,'media elements');}same(again.isEqualNode(copy),true,'equal copies');same(window.hit,hit,'inert handlers');");
}

#[test]
fn loaded_document_clone_refuses_unknown_namespaces_without_a_partial_copy() {
    let (mut doc, mut forms, mut page) = load("<!doctype html><html><body><p>x</p><math><mi>y</mi></math></body></html>");
    // The HTML parser proves every document namespace, so mark this one by hand.
    for node in &mut doc.nodes {
        if node.namespace == crate::html::Namespace::Other { node.namespace = crate::html::Namespace::UnknownForeign; }
    }
    let before = (page.state.dom_commits, doc.nodes.len());
    run_in(&mut doc, &mut forms, &mut page, "fails(function(){document.cloneNode(true);},'NotSupportedError','unknown namespace');same(document.cloneNode(false).contentType,'text/html','metadata copy');same(document.querySelector('p').textContent,'x','source kept');");
    assert_eq!((page.state.dom_commits, doc.nodes.len()), before);
    let mut doc = crate::html::parse("<!doctype html><html><body><p>x</p></body></html>");
    let mut parent = doc.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "p")).unwrap();
    for _ in 0..300 {
        let kind = NodeKind::Element { expanded_name: Vec::new(), tag: "div".into(), id: None, href: None, attrs: Vec::new() };
        doc.nodes.push(Node { kind, namespace: crate::html::Namespace::Html, children: Vec::new() });
        let child = doc.nodes.len() - 1;
        doc.nodes[parent].children.push(child);
        parent = child;
    }
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    run_in(&mut doc, &mut forms, &mut page, "var copy=document.cloneNode(true);same(copy.getElementsByTagName('div').length,300,'deep copy');same(document.cloneNode(false).childNodes.length,0,'shallow copy');");
}
