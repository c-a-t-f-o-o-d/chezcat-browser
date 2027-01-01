//! Documents that scripts make: what they take from other documents, what
//! they create and what they tell about themselves.
use super::*;

/// Runs a script in a page with a heading, a template and some loose nodes.
fn check(script: &str) {
    let mut doc = crate::html::parse_loaded_document("<!doctype html><html><head><title>main</title></head><body><h1 id=h>one<b>two</b></h1><div id=outer><template id=t></template></div></body></html>", &|| Ok(())).unwrap();
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_location(&crate::navigation::address("https://made.test/page", &crate::navigation::Location::home()).unwrap());
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    // The page still loads, and what it makes does not.
    page.state.ready = "interactive";
    let source = format!("{}{script}", r#"
var I=document.implementation,H='http://www.w3.org/1999/xhtml',S='http://www.w3.org/2000/svg';
function same(a,b,what){if(a!==b)throw new Error(what+': '+(typeof a==='object'?'an object':String(a)));}
function fails(name,f,what){try{f();}catch(e){same(e.name,name,what);return;}throw new Error(what+': no exception');}
"#);
    assert_eq!(page.console_eval(&mut doc, &mut forms, &source).errors, 0, "{}", page.report());
}

#[test]
fn a_made_document_takes_nodes_of_the_page_with_their_content() {
    check(r#"
var h=document.getElementById('h'),b=h.lastChild,text=h.firstChild,d=I.createDocument(null,''),watch=new MutationObserver(function(){});
watch.observe(document.body,{childList:true});watch.observe(d,{childList:true});
same(d.appendChild(h),h,'result');
same(d.documentElement,h,'root');same(h.ownerDocument,d,'owner');same(b.ownerDocument,d,'owner below');same(text.ownerDocument,d,'owner of the text');
same(h.parentNode,d,'parent');same(h.isConnected,true,'connected');same(document.getElementById('h'),null,'left the page');
same(h.textContent,'onetwo','text');same(h.firstChild,text,'same text');
var rows=watch.takeRecords();same(rows.length,2,'records');
same(rows[0].target,document.body,'left');same(rows[0].removedNodes[0],h,'left node');same(rows[0].nextSibling.id,'outer','next');
same(rows[1].target,d,'joined');same(rows[1].addedNodes[0],h,'joined node');
document.body.appendChild(h);same(h.ownerDocument,document,'back');same(d.documentElement,null,'empty again');same(document.getElementById('h'),h,'found again');
"#);
}

#[test]
fn a_made_document_takes_nodes_of_other_made_documents() {
    check(r#"
var a=I.createHTMLDocument('a'),b=I.createDocument('urn:b','p:r'),body=a.body,leaf=a.createElement('i');body.appendChild(leaf);
var range=a.createRange();range.setStart(a.documentElement,1);range.setEnd(a.documentElement,2);
b.documentElement.insertBefore(body,null);
same(body.ownerDocument,b,'owner');same(leaf.ownerDocument,b,'owner below');same(a.body,null,'left');same(range.endOffset,1,'range');
var c=a.createComment('c'),e=a.createElement('e');
same(b.documentElement.replaceChild(e,body),body,'replaced');same(body.parentNode,null,'loose');same(body.ownerDocument,b,'keeps its owner');same(e.ownerDocument,b,'replacement');
b.insertBefore(c,b.documentElement);same(b.firstChild,c,'comment first');same(c.ownerDocument,b,'comment owner');
var made=I.createDocument(null,'');made.appendChild(document.createElement('div'));made.replaceChild(a.createElement('p'),made.documentElement);
same(made.documentElement.localName,'p','new root');same(made.childNodes.length,1,'one root');
"#);
}

#[test]
fn a_loose_node_of_another_document_takes_nodes_of_its_new_document() {
    check(r#"
var box=document.adoptNode(I.createHTMLDocument('x').createElement('section')),p=document.createElement('p'),h=document.getElementById('h');
box.appendChild(p);box.insertBefore(h,p);
same(p.parentNode,box,'parent');same(h.ownerDocument,document,'owner');same(document.getElementById('h'),null,'not in the page');
document.body.appendChild(box);same(document.getElementById('h'),h,'in the page again');same(box.textContent,'onetwo','content');same(box.childNodes.length,2,'children');
"#);
}

#[test]
fn a_replacement_tells_the_old_place_of_a_node_of_the_page() {
    check(r#"
var d=I.createDocument(null,'r'),old=d.documentElement,h=document.getElementById('h'),watch=new MutationObserver(function(){});
watch.observe(document.body,{childList:true});watch.observe(d,{childList:true});d.replaceChild(h,old);
var rows=watch.takeRecords();same(rows.length,2,'records');same(rows[0].target,document.body,'left');same(rows[0].removedNodes[0],h,'left node');
same(rows[1].target,d,'changed');same(rows[1].addedNodes[0],h,'new');same(rows[1].removedNodes[0],old,'old');
"#);
}

#[test]
fn a_fragment_gives_its_children_and_stays_with_its_document() {
    check(r#"
[document,I.createHTMLDocument('x')].forEach(function(from,at){
 var d=I.createDocument(null,'r'),root=d.documentElement,f=from.createDocumentFragment(),nodes=[];
 root.appendChild(d.createTextNode('z'));
 for(var i=0;i<5;i++){nodes.push(from.createElement('n'+i));f.appendChild(nodes[i]);}
 var watch=new MutationObserver(function(){});watch.observe(root,{childList:true});watch.observe(f,{childList:true});
 same(root.insertBefore(f,root.firstChild),f,'result '+at);
 same([].map.call(root.childNodes,function(n){return n.nodeName.toLowerCase();}).join(),'n0,n1,n2,n3,n4,#text','order '+at);
 nodes.forEach(function(n){same(n.ownerDocument,d,'owner '+at);});
 same(f.ownerDocument,from,'fragment '+at);same(f.childNodes.length,0,'empty '+at);
 var rows=watch.takeRecords();same(rows.length,2,'records '+at);same(rows[0].target,f,'gave '+at);same(rows[0].removedNodes.length,5,'given '+at);
 same(rows[1].addedNodes.length,5,'added '+at);same(rows[1].nextSibling.nodeType,3,'before the text '+at);
 f.appendChild(from.createElement('again'));root.replaceChild(f,nodes[2]);
 same(root.childNodes[2].localName,'again','replaced '+at);same(nodes[2].parentNode,null,'removed '+at);same(root.childNodes.length,6,'count '+at);
});
"#);
}

#[test]
fn a_large_fragment_of_another_document_is_taken_whole() {
    check(r#"
var d=I.createDocument(null,'r'),f=document.createDocumentFragment();
for(var i=0;i<3000;i++)f.appendChild(document.createComment(String(i)));
d.documentElement.appendChild(f);
same(d.documentElement.childNodes.length,3000,'count');same(d.documentElement.firstChild.data,'0','first');same(d.documentElement.lastChild.data,'2999','last');
"#);
}

#[test]
fn an_invalid_insertion_changes_neither_document() {
    check(r#"
var d=I.createDocument(null,'r'),h=document.getElementById('h'),text=h.firstChild,q=I.createDocumentType('q','','');
fails('HierarchyRequestError',function(){d.appendChild(h);},'second root');same(h.parentNode,document.body,'still in the page');
fails('HierarchyRequestError',function(){d.appendChild(text);},'text below a document');same(text.parentNode,h,'text stays');
fails('HierarchyRequestError',function(){d.appendChild(q);},'doctype after the root');same(q.ownerDocument,document,'doctype stays');
fails('HierarchyRequestError',function(){d.documentElement.appendChild(q);},'doctype below an element');
fails('HierarchyRequestError',function(){d.documentElement.appendChild(document);},'a document');
fails('NotFoundError',function(){d.insertBefore(document.createComment('c'),h);},'foreign reference');
fails('NotFoundError',function(){d.removeChild(h);},'foreign child');
var f=document.createDocumentFragment();f.append(document.createElement('a'),document.createElement('b'));
fails('HierarchyRequestError',function(){d.replaceChild(f,d.documentElement);},'two roots');same(f.childNodes.length,2,'fragment stays');
same(d.childNodes.length,1,'document stays');
var leaf=d.documentElement.appendChild(d.createElement('leaf')),image=document.createElement('img');
fails('NotSupportedError',function(){d.documentElement.replaceChild(image,leaf);},'an image');same(leaf.parentNode,d.documentElement,'leaf stays');same(image.ownerDocument,document,'image stays');
var t=document.getElementById('t');
fails('HierarchyRequestError',function(){t.content.appendChild(document.getElementById('outer'));},'the holder of the template');same(t.parentNode.id,'outer','template stays');
"#);
}

#[test]
fn a_document_type_moves_between_documents() {
    check(r#"
var d=I.createDocument(null,'r'),q=I.createDocumentType('a','b','c');
d.insertBefore(q,d.documentElement);same(d.doctype,q,'inserted');same(q.ownerDocument,d,'owner');
fails('HierarchyRequestError',function(){d.insertBefore(I.createDocumentType('z','',''),q);},'second one');
var next=I.createDocumentType('n','','');d.replaceChild(next,q);same(d.doctype,next,'replaced');same(q.parentNode,null,'loose');same(next.ownerDocument,d,'new owner');
var e=I.createHTMLDocument();e.replaceChild(next,e.doctype);same(d.doctype,null,'left');same(e.doctype,next,'joined');
var main=document.doctype,g=I.createDocument(null,'');g.appendChild(main);same(document.doctype,null,'the page gave it');same(g.doctype,main,'taken');same(main.ownerDocument,g,'its owner');
"#);
}

#[test]
fn the_content_of_a_template_takes_trees_of_the_page() {
    check(r#"
var t=document.getElementById('t'),h=document.getElementById('h');
t.content.appendChild(h);same(h.ownerDocument,t.content.ownerDocument,'owner');same(t.content.firstChild,h,'child');same(h.textContent,'onetwo','text');
t.content.insertBefore(document.createElement('p'),h);same(t.content.childNodes.length,2,'two');
document.body.appendChild(t.content.cloneNode(true));same(document.querySelectorAll('h1').length,1,'copy in the page');
"#);
}

#[test]
fn a_missing_root_name_makes_an_empty_document() {
    check(r#"
same(I.createDocument(null,null).documentElement,null,'null');same(I.createDocument(null,'').documentElement,null,'empty');
same(I.createDocument('urn:x',null).childNodes.length,0,'namespace alone');same(I.createDocument(H,null).contentType,'application/xhtml+xml','type of the namespace');
same(I.createDocument(null,undefined).documentElement.localName,'undefined','undefined is a name');same(I.createDocument(undefined,'a').documentElement.namespaceURI,null,'namespace');
fails('TypeError',function(){I.createDocument(null);},'one argument');fails('NamespaceError',function(){I.createDocument(null,'a:b');},'prefix');
"#);
}

#[test]
fn create_element_follows_the_type_of_the_document() {
    check(r#"
var made=I.createDocument(H,'html'),parsed=new DOMParser().parseFromString('<a/>','application/xhtml+xml');
[made,parsed,made.cloneNode(false)].forEach(function(d,at){var e=d.createElement('DiV');same(e.namespaceURI,H,'namespace '+at);same(e.localName,'DiV','case '+at);same(e.tagName,'DiV','tag '+at);});
same(made.createElement('p').constructor,HTMLParagraphElement,'interface');
made.documentElement.remove();same(made.createElement('p').namespaceURI,H,'without a root');
[I.createDocument(S,'svg'),I.createDocument(null,'html'),new Document()].forEach(function(d,at){same(d.createElement('p').namespaceURI,null,'no namespace '+at);});
"#);
}

#[test]
fn a_made_document_tells_its_own_state() {
    check(r#"
document.cookie='a=1';
var docs=[I.createHTMLDocument('x'),I.createDocument(null,'r'),new Document(),new DOMParser().parseFromString('<p>','text/html'),document.getElementById('t').content.ownerDocument,document.cloneNode(true)];
docs.forEach(function(d,at){
 same(d.readyState,'complete','state '+at);same(d.referrer,'','referrer '+at);same(d.cookie,'','cookie '+at);same(d.defaultView,null,'window '+at);
 d.cookie='b=2';same(d.cookie,'','cookie stays '+at);
});
same(document.cookie,'a=1','cookie of the page');same(document.readyState,'interactive','state of the page');
var of=function(name){return Object.getOwnPropertyDescriptor(Document.prototype,name);};
['URL','documentURI','compatMode','contentType','referrer','readyState','head','defaultView','title','cookie'].forEach(function(name){
 var p=of(name);same(typeof p.get,'function',name);same(typeof p.set,name==='title'||name==='cookie'?'function':'undefined','setter of '+name);same(p.enumerable&&p.configurable,true,'attributes of '+name);
 same(p.get.call(docs[0]),docs[0][name],'of a made document '+name);same(p.get.call(document),document[name],'of the page '+name);same(Object.hasOwn(docs[0],name),false,'own '+name);
 fails('TypeError',function(){p.get.call(document.body);},'of an element '+name);
});
document.URL='ignored';docs[0].readyState='ignored';same(docs[0].readyState,'complete','read-only state');same(of('URL').get.call(document),'https://made.test/page','address');same(of('contentType').get.call(docs[1]),'application/xml','type');
"#);
}

#[test]
fn the_title_of_a_made_document_can_be_set() {
    check(r#"
var d=I.createHTMLDocument('a'),t=d.head.firstChild,watch=new MutationObserver(function(){});watch.observe(t,{childList:true});
d.title=' b  c ';same(d.title,'b c','title');same(t.text,' b  c ','element');same(d.head.childNodes.length,1,'same element');same(watch.takeRecords().length,1,'record');
t.remove();d.title='new';same(d.title,'new','made again');same(d.head.lastChild.localName,'title','in the head');same(d.head.lastChild.ownerDocument,d,'owner');
d.head.remove();d.title='lost';same(d.title,'','no head');
var s=I.createDocument(S,'svg');s.documentElement.appendChild(s.createElementNS(S,'g'));s.title='drawing';
same(s.title,'drawing','drawing');same(s.documentElement.firstChild.namespaceURI,S,'namespace');same(s.documentElement.firstChild.localName,'title','first');
var x=I.createDocument(null,'r');x.title='none';same(x.title,'','other root');same(x.documentElement.childNodes.length,0,'nothing added');
new Document().title='none';document.title='still';same(document.title,'still','the page');
"#);
}
