//! Changes of the children of the page's own document.
use super::*;

fn page(source: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(source);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_location(&crate::navigation::address("https://document.test/page", &crate::navigation::Location::home()).unwrap());
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    (doc, forms, page)
}

const SOURCE: &str = "<!doctype html><!--first--><html><head><title>Old</title></head><body><p id=p>Text</p></body></html>";
const HELP: &str = r#"
var same=function(a,b,m){if(a!==b)throw m+': '+a+' instead of '+b;};
var fails=function(name,f,m){var e=null;try{f();}catch(x){e=x;}if(!e)throw m+': no exception';same(e.name,name,m);};
var names=function(d){var r=[],c=(d||document).childNodes;for(var i=0;i<c.length;i++)r.push(c[i].nodeName);return r.join(' ');};
var root=document.documentElement,p=document.getElementById('p');
"#;

fn each(cases: &[&str]) {
    for source in cases {
        let (mut doc, mut forms, mut page) = page(SOURCE);
        let out = page.console_eval(&mut doc, &mut forms, &format!("(function(){{{HELP}{source}}})();"));
        assert_eq!(out.errors, 0, "{source}\n{}", page.report());
    }
}

#[test]
fn invalid_changes_of_the_document_have_the_exceptions_of_the_standard() {
    each(&[
        "fails('HierarchyRequestError',function(){document.insertBefore(document,p);},'the document first');",
        "fails('TypeError',function(){document.appendChild(window);},'append');fails('TypeError',function(){document.removeChild(document.childNodes);},'remove');fails('TypeError',function(){document.replaceChild(document.createComment('x'),p.style);},'replace');fails('TypeError',function(){document.insertBefore(document.createComment('x'),window);},'insert');",
        "fails('HierarchyRequestError',function(){document.append('text');},'x');",
        "fails('HierarchyRequestError',function(){document.appendChild(document.createElement('p'));},'x');",
        "fails('HierarchyRequestError',function(){document.appendChild(document.createTextNode('p'));},'x');",
        "fails('HierarchyRequestError',function(){document.appendChild(document);},'x');",
        "fails('HierarchyRequestError',function(){document.appendChild(document.createAttribute('a'));},'x');",
        "fails('NotFoundError',function(){document.insertBefore(document.createElement('p'),p);},'x');",
        "fails('NotFoundError',function(){document.removeChild(p);},'x');",
        "fails('NotFoundError',function(){document.replaceChild(document.createComment('x'),p);},'x');",
        "fails('TypeError',function(){document.appendChild({});},'x');",
        "fails('TypeError',function(){document.insertBefore(document.createComment('x'));},'x');",
        "fails('HierarchyRequestError',function(){document.appendChild(document.doctype);},'x');",
        "fails('HierarchyRequestError',function(){document.insertBefore(root,document.doctype);},'x');",
    ]);
}

#[test]
fn ranges_observers_and_live_lists_follow_the_children_of_the_document() {
    each(&[
        "var c=document.childNodes[1],o=new MutationObserver(function(){});o.observe(document,{childList:true});p.replaceChildren(c);var l=o.takeRecords();same(l.length,1,'records');same(l[0].target,document,'target');same(l[0].removedNodes[0],c,'removed');same(l[0].nextSibling,root,'next');same(p.firstChild,c,'moved');",
        "var r=document.createRange();r.setStart(document,2);r.setEnd(document,3);document.insertBefore(document.createComment('r'),document.firstChild);same(r.startOffset,3,'s');same(r.endOffset,4,'e');same(r.startContainer,document,'c');",
        "var r=document.createRange();r.setStart(p,0);document.removeChild(root);same(r.startContainer,document,'c');same(r.startOffset,2,'o');",
        "var o=new MutationObserver(function(){});o.observe(document,{childList:true});document.appendChild(document.createComment('m'));document.removeChild(root);var l=o.takeRecords();same(l.length,2,'l');same(l[0].target,document,'t');same(l[0].previousSibling,root,'p');same(l[1].removedNodes[0],root,'d');",
        "var c=document.childNodes;document.appendChild(document.createComment('m'));same(c.length,4,'l');same(document.children.length,1,'c');same(document.children[0],root,'k');",
    ]);
}

#[test]
fn nodes_of_fragments_templates_and_other_documents_enter_the_document() {
    each(&[
        "var f=document.createDocumentFragment();f.appendChild(document.createComment('a'));f.appendChild(document.createComment('b'));document.appendChild(f);same(names(),'html #comment HTML #comment #comment','n');",
        "var c=document.implementation.createHTMLDocument('m').createComment('x');document.appendChild(c);same(c.ownerDocument,document,'o');",
        "var t=document.createElement('template');t.innerHTML='<!--t-->';document.appendChild(t.content);same(names(),'html #comment HTML #comment','n');",
        "var t=document.createElement('template');t.innerHTML='<p>x</p>';document.removeChild(root);document.appendChild(t.content);same(document.documentElement.textContent,'x','n');",
        "var d=document.implementation.createDocumentType('a','b','c');document.replaceChild(d,document.doctype);same(document.doctype,d,'n');",
    ]);
}

#[test]
fn the_root_element_can_leave_return_and_be_replaced() {
    each(&[
        "document.removeChild(root);same(names(),'html #comment','n');same(document.documentElement,null,'e');same(document.body,null,'b');same(document.head,null,'h');same(root.parentNode,null,'p');same(document.title,'','t');",
        "document.removeChild(root);document.appendChild(root);same(document.documentElement,root,'e');same(document.body.firstChild,p,'b');same(document.title,'Old','t');",
        "root.remove();document.append(root);same(names(),'html #comment HTML','n');",
        "var h=document.createElement('html');same(document.replaceChild(h,root),root,'r');same(document.documentElement,h,'e');h.innerHTML='<head></head><body>new</body>';same(document.body.textContent,'new','b');",
        "var h=document.createElement('html');root.replaceWith(h);same(document.documentElement,h,'e');",
        "var h=document.createElement('p');document.replaceChild(h,root);same(document.documentElement,h,'e');same(document.body,null,'b');",
        "var s=document.createElementNS('http://www.w3.org/2000/svg','svg');document.replaceChild(s,root);same(document.documentElement,s,'n');",
        "document.documentElement.remove();same(document.querySelector('p'),null,'q');same(document.getElementById('p'),null,'g');document.appendChild(document.createElement('html'));document.documentElement.appendChild(document.createElement('body')).id='n';same(document.getElementById('n'),document.body,'h');",
    ]);
}

#[test]
fn comments_and_the_doctype_move_among_the_children_of_the_document() {
    each(&[
        "var i=document.createProcessingInstruction('note','x');document.insertBefore(i,root);same(names(),'html #comment note HTML','in');same(i.parentNode,document,'parent');document.removeChild(i);same(names(),'html #comment HTML','out');",
        "var d=document.doctype;d.remove();document.prepend(d);same(names(),'html #comment HTML','prepend');d.remove();fails('HierarchyRequestError',function(){document.append(d);},'append');",
        "var c=document.createComment('x');same(document.appendChild(c),c,'r');same(names(),'html #comment HTML #comment','n');same(c.parentNode,document,'p');",
        "var c=document.createComment('x');document.insertBefore(c,root);same(names(),'html #comment #comment HTML','n');",
        "document.doctype.remove();same(names(),'#comment HTML','n');same(document.doctype,null,'d');",
        "var d=document.doctype;document.removeChild(d);document.insertBefore(d,document.firstChild);same(document.doctype,d,'d');",
        "document.prepend(document.createComment('a'));same(names(),'#comment html #comment HTML','n');",
        "document.replaceChildren();same(names(),'','n');",
        "document.replaceChildren(document.createComment('z'));same(names(),'#comment','n');",
        "document.appendChild(document.firstChild.nextSibling);same(names(),'html HTML #comment','n');",
        "document.body.appendChild(document.childNodes[1]);same(names(),'html HTML','n');",
        "Node.prototype.appendChild.call(document,document.createComment('q'));same(names(),'html #comment HTML #comment','n');",
        "document.moveBefore(document.childNodes[1],null);same(names(),'html HTML #comment','n');",
    ]);
}

#[test]
fn replaced_children_of_the_document_do_not_count() {
    each(&[
        "var n=document.createElement('p');document.replaceChildren(n);same(names(),'P','n');same(document.documentElement,n,'e');same(root.parentNode,null,'old');",
        "document.replaceChildren(root);same(names(),'HTML','n');same(document.body.firstChild,p,'b');",
        "var o=new MutationObserver(function(){});o.observe(document,{childList:true});document.replaceChildren(document.createElement('a'),document.createComment('c'));var l=o.takeRecords();same(l.length,1,'records');same(l[0].removedNodes.length,3,'removed');same(l[0].addedNodes.length,2,'added');",
        "fails('HierarchyRequestError',function(){document.replaceChildren(document.createElement('a'),document.createElement('b'));},'two');same(names(),'html #comment HTML','tree');",
    ]);
}

#[test]
fn a_refused_change_leaves_the_document_as_it_was() {
    each(&[
        "var before=names();[function(){document.append(document.createComment('a'),document.createElement('p'));},function(){document.replaceChildren('text');},function(){document.prepend('text');},function(){document.replaceChild(document.createTextNode('x'),root);}].forEach(function(f,i){fails('HierarchyRequestError',f,'step '+i);same(names(),before,'step '+i);same(document.documentElement,root,'root '+i);});",
        "var f=document.createDocumentFragment();f.appendChild(document.createElement('a'));f.appendChild(document.createElement('b'));fails('HierarchyRequestError',function(){document.replaceChild(f,root);},'two');same(f.childNodes.length,2,'kept');same(names(),'html #comment HTML','tree');",
    ]);
}

#[test]
fn classes_extend_document() {
    each(&[
        "var d=new Document();d.own=3;same(d.own,3,'field');same('own' in d,true,'in');same(Object.keys(d).sort().join(),'location,own','keys');",
        "class D extends Document{constructor(){super();this.own=7;}get size(){return this.childNodes.length;}}var d=new D();same(d instanceof D&&d instanceof Document&&d instanceof Node,true,'is');same(Object.getPrototypeOf(d),D.prototype,'prototype');same(d.own,7,'own');same(d.size,0,'getter');same(d.nodeType,9,'type');d.appendChild(d.createElement('p'));same(d.size,1,'child');same(d.firstChild.ownerDocument,d,'owner');same(d===document,false,'new');",
        "class A extends Document{}class B extends A{name(){return 'b';}}var b=new B();same(b.name(),'b','method');same(b instanceof A,true,'chain');same(Object.getPrototypeOf(new Document()),Document.prototype,'plain');",
        "class D extends Document{}var d=Reflect.construct(Document,[],D);same(Object.getPrototypeOf(d),D.prototype,'reflect');var P=function(){};P.prototype=null;var e=Reflect.construct(Document,[],P);same(Object.getPrototypeOf(e),Document.prototype,'default');",
        "fails('TypeError',function(){class X extends XMLDocument{}new X();},'xml');fails('TypeError',function(){class N extends Node{}new N();},'node');fails('TypeError',function(){Document();},'call');",
    ]);
}

#[test]
fn a_made_document_keeps_every_character_of_its_title() {
    each(&[
        "['a\\uD800b','\\uDC00','x\\0y','\\r\\n z'].forEach(function(t){var d=document.implementation.createHTMLDocument(t),e=d.querySelector('title');same(e.firstChild.data,t,'data');same(e.textContent.length,t.length,'length');same(d.cloneNode(true).querySelector('title').textContent,t,'clone');});same(document.implementation.createHTMLDocument(' a  b ').title,'a b','stripped');same(document.implementation.createHTMLDocument('').querySelector('title').childNodes.length,1,'empty text');same(document.implementation.createHTMLDocument().querySelector('title'),null,'none');",
    ]);
}

#[test]
fn emphasis_marks_of_a_style_attribute_can_be_strings() {
    each(&[
        "p.style.textEmphasisStyle='\"x\"';same(p.style.textEmphasisStyle,'\"x\"','style');p.style.cssText='text-emphasis:\"*\" red';same(p.style.textEmphasis,'\"*\" red','shorthand');p.style.textEmphasis='\"a\" \"b\"';same(p.style.textEmphasis,'\"*\" red','two strings');p.style.color='\"x\"';same(p.style.color,'','color');",
    ]);
}
