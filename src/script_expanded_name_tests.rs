//! Names and attributes with namespaces: the same checks in the page, in
//! documents that scripts make or parse, and in the contents of templates.
//! https://dom.spec.whatwg.org/#concept-element
use super::*;

const KINDS: [&str; 7] = ["page", "html", "xml", "bare", "parsed", "parsedxml", "template"];

const HELP: [&str; 2] = [r#"var X='http://www.w3.org/1999/xhtml',V='http://www.w3.org/2000/svg',M='http://www.w3.org/1998/Math/MathML',N='http://www.w3.org/2000/xmlns/',L='http://www.w3.org/XML/1998/namespace';
var made={page:function(){return document},html:function(){return document.implementation.createHTMLDocument('')},xml:function(){return document.implementation.createDocument(null,'root',null)},
bare:function(){var d=new Document();d.appendChild(d.createElementNS('urn:r','r:root'));return d},parsed:function(){return new DOMParser().parseFromString('<p>x','text/html')},
parsedxml:function(){return new DOMParser().parseFromString('<root xmlns="urn:r"/>','application/xml')},template:function(){return document.createElement('template').content.ownerDocument}};
var docs={};function D(k){return docs[k]||(docs[k]=made[k]())}
function R(k){if(k==='template')return document.createElement('template').content;var d=D(k);return d.body||d.documentElement}
function e(x){return [x.namespaceURI,x.prefix,x.localName,x.nodeName].map(String).join('|')}
function a(x){return [x.namespaceURI,x.prefix,x.localName,x.name,x.value].map(String).join('|')}
function all(x){return Array.prototype.map.call(x.attributes,a).join(' ')}
function er(f){try{f();return 'none'}catch(x){return x.name}}
function same(g,w,what){if(!Object.is(g,w))throw (what||'value')+' '+String(g)+' is not '+String(w)}
function list(g,w,what){same(g.length,w.length,what+' count');for(var i=0;i<w.length;i++)same(g[i],w[i],what+' '+i)}"#,
r#"function deep(x){return x.nodeType===1?[x.namespaceURI,x.prefix,x.localName].map(String).join('|')+'['+all(x)+']('+Array.prototype.map.call(x.childNodes,deep).join(',')+')':x.nodeType+':'+x.nodeValue}
function tree(d){var o=d.createElementNS(X,'Ab');o.setAttributeNS('urn:1','p:a','1');o.setAttributeNS('urn:2','q:a','2');o.setAttributeNS(null,'a','3');o.setAttributeNS(N,'xmlns:p','urn:9');
[[null,'Ab'],['urn:x','p:Ab'],['urn:x','Ab'],[V,'linearGradient'],[V,'s:G'],[M,'mi'],[M,'m:Mi'],[X,'h:Div'],[X,'div'],['urn:x','input'],[null,'iframe'],[V,'img']].forEach(function(n){var c=d.createElementNS(n[0],n[1]);
c.setAttributeNS('urn:1','z:A','\u00e9\u0000x');c.setAttributeNS(null,'B','2');c.setAttributeNS(L,'xml:lang','de');o.appendChild(c)});o.appendChild(d.createTextNode('t'));o.appendChild(d.createComment('c'));return o}
function owners(x,d){if(x.ownerDocument!==d)throw 'document of '+x.nodeName;if(x.attributes)for(var i=0;i<x.attributes.length;i++)if(x.attributes[i].ownerDocument!==d||x.attributes[i].ownerElement!==x)throw 'owner of '+x.attributes[i].name;
for(var c=x.firstChild;c;c=c.nextSibling)owners(c,d)}"#];

struct Fixture { doc: Document, forms: Forms, page: Page }

impl Fixture {
    fn new() -> Self {
        let mut doc = crate::html::parse("<!DOCTYPE html><title>t</title><body><p id=p>x</p><button><noscript>abc</noscript></button>");
        doc.scripting_enabled = true;
        let forms = Forms::new(&doc);
        let mut fixture = Self { doc, forms, page: Page::with_limits(crate::javascript::limits::BROWSER) };
        assert_eq!(fixture.page.start(&mut fixture.doc, &mut fixture.forms, &[]).errors, 0);
        for source in HELP { fixture.run(source); }
        fixture
    }
    fn run(&mut self, source: &str) {
        let errors = self.page.console_eval(&mut self.doc, &mut self.forms, source).errors;
        assert_eq!(errors, 0, "{}\n{source}", self.page.report());
    }
}

fn page(source: &str) { Fixture::new().run(source); }

/// Runs a check with a document `d`, a place `r` in it, and whether names of
/// HTML elements fold there.
fn everywhere(source: &str) {
    for kind in KINDS {
        let html = matches!(kind, "page" | "html" | "parsed" | "template");
        Fixture::new().run(&format!("var k='{kind}',d=D(k),r=R(k),fold={html};{source}"));
    }
}

/// The same with an element `x` of each namespace, alone and in the tree.
fn on_elements(source: &str) {
    everywhere(&format!("[[X,'b'],[V,'g'],[null,'b'],['urn:x','p:b'],[M,'mi'],[V,'img'],['urn:x','input']].forEach(function(n){{for(var placed=0;placed<2;placed++){{
        var x=d.createElementNS(n[0],n[1]),h=fold&&n[0]===X;if(placed)r.appendChild(x);{source}}}}})"));
}

#[test]
fn created_elements_keep_namespace_prefix_and_local_name() {
    everywhere(r#"[['urn:x','p:Ab'],[null,'Ab'],['','Ab'],[X,'DiV'],[X,'h:DiV'],[V,'s:linearGradient'],[M,'Mi'],['urn:x','_a'],['urn:x','a:b:c'],['urn:x','é'],['urn:x','a"b'],['urn:x','1:b'],[X,'template'],[X,'x-y'],[V,'script'],[null,'script'],['urn:x','iframe']].forEach(function(n){
        var x=d.createElementNS(n[0],n[1]),at=n[1].indexOf(':'),name=fold&&n[0]===X?n[1].toUpperCase():n[1];
        same(x.namespaceURI,n[0]||null,n+' namespace');same(x.prefix,at<0?null:n[1].slice(0,at),n+' prefix');same(x.localName,n[1].slice(at+1),n+' local name');same(x.nodeName,name,n+' node name');same(x.tagName,name,n+' tag name');same(x.ownerDocument,d)});
        same(e(d.createElement('DiV')),fold?X+'|null|div|DIV':'null|null|DiV|DiV');same(e(d.createElement('p:Q')),fold?X+'|null|p:q|P:Q':'null|null|p:Q|p:Q')"#);
}

#[test]
fn parsed_names_are_those_of_the_source() {
    page(r#"var d=new DOMParser().parseFromString('<p:Ab xmlns:p="urn:x" p:c="1" c="2" xmlns="urn:d"><Ab q="3"/><Ab xmlns=""/></p:Ab>','application/xml'),x=d.documentElement;
        same(e(x),'urn:x|p|Ab|p:Ab');same(all(x),N+'|xmlns|p|xmlns:p|urn:x urn:x|p|c|p:c|1 null|null|c|c|2 '+N+'|null|xmlns|xmlns|urn:d');same(e(x.firstChild),'urn:d|null|Ab|Ab');same(e(x.lastChild),'null|null|Ab|Ab');
        var h=new DOMParser().parseFromString('<svg><lineargradient xlink:href=a viewbox=b definitionurl=c></svg><math definitionurl=c><MI></math><p:B Xml:Lang=d>','text/html').body,g=h.firstChild.firstChild;
        same(e(g),V+'|null|linearGradient|linearGradient');same(all(g),'http://www.w3.org/1999/xlink|xlink|href|xlink:href|a null|null|viewBox|viewBox|b null|null|definitionurl|definitionurl|c');
        same(all(h.childNodes[1]),'null|null|definitionURL|definitionURL|c');same(e(h.childNodes[1].firstChild),M+'|null|mi|mi');same(e(h.lastChild),X+'|null|p:b|P:B');same(all(h.lastChild),'null|null|xml:lang|xml:lang|d')"#);
}

#[test]
fn wrong_names_are_errors_without_a_node() {
    everywhere(r#"[[null,'a:b','Namespace'],['','a:b','Namespace'],['urn:x','xml:a','Namespace'],['urn:x','xmlns','Namespace'],['urn:x','xmlns:a','Namespace'],[N,'a','Namespace'],[N,'b:a','Namespace'],['urn:x','a b','InvalidCharacter'],['urn:x','','InvalidCharacter'],
        ['urn:x','a:','InvalidCharacter'],['urn:x',':a','InvalidCharacter'],['urn:x','a>','InvalidCharacter'],['urn:x','p/:a','InvalidCharacter'],['urn:x','p:1','InvalidCharacter'],[null,'a:b c','InvalidCharacter']].forEach(function(n){
        same(er(function(){d.createElementNS(n[0],n[1])}),n[2]+'Error','element '+n)});
        [[null,'a:b','Namespace'],['urn:x','xml:a','Namespace'],[null,'xmlns','Namespace'],['urn:x','xmlns:a','Namespace'],[N,'a','Namespace'],['urn:x','a b','InvalidCharacter'],[null,'a=','InvalidCharacter'],[null,'','InvalidCharacter'],['urn:x','a:','InvalidCharacter']].forEach(function(n){
        var x=d.createElementNS('urn:y','y');same(er(function(){d.createAttributeNS(n[0],n[1])}),n[2]+'Error','attribute '+n);same(er(function(){x.setAttributeNS(n[0],n[1],'v')}),n[2]+'Error','set '+n);same(x.attributes.length,0)});
        d.createElementNS(N,'xmlns:a');d.createAttributeNS(N,'xmlns');d.createAttributeNS(null,'1');same(a(d.createAttribute('FoO')),fold?'null|null|foo|foo|':'null|null|FoO|FoO|');
        same(er(function(){d.createAttribute('a b')}),'InvalidCharacterError');same(er(function(){d.createAttribute('')}),'InvalidCharacterError')"#);
}

#[test]
fn markup_has_the_qualified_name_of_unknown_namespaces() {
    everywhere(r#"var x=d.createElementNS(X,'div');[['urn:x','p:B'],['urn:x','b'],[null,'br'],[V,'s:g'],[M,'m:mi'],[X,'h:i']].forEach(function(n){x.appendChild(d.createElementNS(n[0],n[1])).setAttributeNS('urn:y','q:C','1')});
        if(fold)same(x.innerHTML,'<p:B q:C="1"></p:B><b q:C="1"></b><br q:C="1"></br><g q:C="1"></g><mi q:C="1"></mi><i q:C="1"></i>')"#);
}

#[test]
fn factories_take_options() {
    everywhere("[undefined,null,{},'x-y',{is:'x-y'}].forEach(function(o){same(d.createElement('b',o).localName,'b');same(d.createElementNS('urn:x','p:b',o).prefix,'p');same(d.createElementNS(V,'g',o).namespaceURI,V);same(d.createElementNS(X,'b',o).hasAttribute('is'),false)})");
    page(r#"['application/xhtml+xml','text/xml'].forEach(function(t){var o=new DOMParser().parseFromString('<r/>',t),x=o.createElement('Ab');same(x.localName,'Ab');same(x.namespaceURI,t==='text/xml'?null:X)});
        same(document.implementation.createDocument(X,'html').createElement('Ab').namespaceURI,X)"#);
}

#[test]
fn equal_names_of_different_namespaces_are_different_attributes() {
    on_elements(r#"x.setAttributeNS('urn:1','p:a','1');x.setAttributeNS('urn:2','p:a','2');x.setAttributeNS(null,'a','3');x.setAttribute('p:a','4');x.setAttributeNS('urn:2','zz:a','5');
        same(all(x),'urn:1|p|a|p:a|4 urn:2|p|a|p:a|5 null|null|a|a|3');list([x.getAttribute('p:a'),x.getAttributeNS('urn:2','a'),x.getAttributeNS('','a'),x.getAttributeNS('urn:3','a'),x.hasAttributeNS('urn:1','p:a'),x.hasAttributeNS('urn:1','a')],['4','5','3',null,false,true],'read');
        x.removeAttribute('p:a');x.removeAttributeNS(null,'b');x.removeAttributeNS('urn:1','a');x.removeAttributeNS('','a');same(all(x),'urn:2|p|a|p:a|5');x.removeAttributeNS('urn:2','a');
        ['c','a','b'].forEach(function(n){x.setAttribute(n,n)});x.setAttribute('a','z');x.removeAttribute('c');x.setAttribute('c','y');same(x.getAttributeNames().join(),'a,b,c');same(all(x),'null|null|a|a|z null|null|b|b|b null|null|c|c|y')"#);
}

#[test]
fn only_html_elements_of_html_documents_fold_names() {
    on_elements(r#"x.setAttribute('FoO','1');x.setAttribute('foo','2');same(all(x),h?'null|null|foo|foo|2':'null|null|FoO|FoO|1 null|null|foo|foo|2');same(x.getAttribute('FOO'),h?'2':null);same(x.hasAttribute('fOO'),h);
        x.removeAttribute('FoO');x.removeAttribute('foo');x.setAttributeNS(null,'FoO','1');same(x.getAttribute('FoO'),h?null:'1');same(x.hasAttribute('FoO'),!h);same(x.getAttributeNS(null,'FoO'),'1');same(all(x),'null|null|FoO|FoO|1');x.removeAttributeNS(null,'FoO');
        list([x.toggleAttribute('QQ'),x.toggleAttribute('QQ',true),x.hasAttribute('QQ'),x.toggleAttribute('QQ'),x.toggleAttribute('QQ',false),x.attributes.length],[true,true,true,false,false,0],'toggle')"#);
}

#[test]
fn namespace_declarations_are_attributes_and_rename_nothing() {
    on_elements(r#"var b=e(x);x.setAttributeNS(N,'xmlns:k','urn:k');x.setAttributeNS(N,'xmlns','urn:d');list([e(x),x.lookupNamespaceURI('k'),x.lookupPrefix('urn:k'),x.getAttributeNS(N,'k'),x.getAttribute('xmlns')],[b,'urn:k','k','urn:k','urn:d'],'declared');
        same(all(x),N+'|xmlns|k|xmlns:k|urn:k '+N+'|null|xmlns|xmlns|urn:d')"#);
}

#[test]
fn attribute_nodes_keep_their_identity() {
    on_elements(r#"var n=d.createAttributeNS('urn:1','p:a');n.value='1';same(n.ownerElement,null);same(n.ownerDocument,d);same(x.setAttributeNode(n),null);same(n.ownerElement,x);same(x.attributes[0],n);same(x.getAttributeNode('p:a'),n);same(x.getAttributeNodeNS('urn:1','a'),n);same(x.setAttributeNode(n),n);
        x.setAttribute('p:a','2');same(n.value,'2');x.removeAttributeNS('urn:1','a');same(n.ownerElement,null);n.value='3';list([x.attributes.length,n.parentNode,n.nodeType,n.specified,n.value],[0,null,2,true,'3'],'detached');
        var o=d.createAttributeNS('urn:1','q:a');x.setAttribute('f','0');x.setAttributeNodeNS(o);x.setAttribute('l','9');same(x.setAttributeNode(n),o);same(o.ownerElement,null);same(n.ownerElement,x);same(all(x),'null|null|f|f|0 urn:1|p|a|p:a|3 null|null|l|l|9');
        var m=x.attributes;same(m.getNamedItem('p:a'),n);same(m.item(0).name,'f');same(m[0],m.f);same(m.getNamedItemNS(null,'a'),null);same(er(function(){m.removeNamedItemNS(null,'a')}),'NotFoundError');same(er(function(){m.removeNamedItem('a')}),'NotFoundError');
        same(m.removeNamedItemNS('urn:1','a'),n);same(n.ownerElement,null);same(m.length,2);same(m.removeNamedItem('f').value,'0');same(x.attributes,m)"#);
}

#[test]
fn an_attribute_belongs_to_one_element() {
    on_elements(r#"var y=d.createElementNS('urn:x','y'),n=d.createAttributeNS('urn:1','a');y.setAttributeNode(n);same(er(function(){x.setAttributeNode(n)}),'InUseAttributeError');same(er(function(){x.attributes.setNamedItem(n)}),'InUseAttributeError');
        same(er(function(){x.removeAttributeNode(n)}),'NotFoundError');same(n.ownerElement,y);same(x.attributes.length,0);same(y.removeAttributeNode(n),n);same(x.setAttributeNodeNS(n),null);same(n.ownerElement,x);x.removeAttributeNode(n);
        var o=document.implementation.createDocument(null,'o',null),f=o.createAttributeNS('urn:1','p:A');f.value='7';x.setAttributeNode(f);same(f.ownerDocument,d);same(f.ownerElement,x);same(all(x),'urn:1|p|A|p:A|7')"#);
}

#[test]
fn copies_of_attributes_stand_alone() {
    on_elements(r#"x.setAttributeNS('urn:1','p:A','7\u0000\u00e9\ud800');var n=x.attributes[0],q=n.cloneNode(true),i=d.importNode(n),whole='urn:1|p|A|p:A|7\u0000\u00e9\ud800';q.value='8';same(q===n,false);same(q.ownerElement,null);same(q.ownerDocument,d);same(a(q),'urn:1|p|A|p:A|8');
        same(i.ownerElement,null);same(a(i),whole);same(a(n),whole);var z=document.implementation.createDocument(null,'o',null),w=z.importNode(n);same(w.ownerDocument,z);same(w.ownerElement,null);same(a(w),whole);same(x.attributes.length,1);
        var t=d.createElementNS('urn:t','t');t.setAttributeNode(i);same(i.ownerElement,t);same(n.ownerElement,x)"#);
}

#[test]
fn searches_follow_namespaces() {
    everywhere(r#"var x=tree(d);r.appendChild(x);[['*','Ab',3],['urn:x','*',3],['urn:x','Ab',2],[null,'Ab',1],['','*',2],[X,'div',1],[X,'Div',1],['*','*',12]].forEach(function(q){same(x.getElementsByTagNameNS(q[0],q[1]).length,q[2],'by namespace '+q)});
        [['Ab',2,2],['ab',0,0],['p:Ab',1,1],['P:AB',0,0],['div',1,1],['h:div',0,0],['h:Div',0,1],['linearGradient',1,1],['LINEARGRADIENT',0,0],['s:G',1,1],['INPUT',0,0],['input',1,1],['*',12,12]].forEach(function(q){same(x.getElementsByTagName(q[0]).length,q[fold?1:2],'by name '+q)})"#);
}

#[test]
fn copies_and_moves_keep_every_name() {
    everywhere("var x=tree(d),y=x.cloneNode(true),z=x.cloneNode(false);same(deep(y),deep(x));same(y===x,false);owners(y,d);same(e(z)+all(z),e(x)+all(x));same(z.childNodes.length,0);same(y.isEqualNode(x),true)");
    for to in KINDS {
        everywhere(&format!("var j='{to}',o=D(j),x=tree(d),b=deep(x),y=o.importNode(x,true);R(j).appendChild(y);same(deep(y),b,'import');same(y===x,false);owners(y,o);owners(x,d);y.remove();
            var f=x.firstChild,n=f.attributes[0];r.appendChild(x);same(o.adoptNode(x),x);same(x.parentNode,null);same(deep(x),b,'adopt');owners(x,o);same(x.firstChild,f);same(f.attributes[0],n);
            R(j).appendChild(x);same(deep(x),b,'insert');owners(x,o);r.appendChild(x);same(deep(x),b,'move');owners(x,d);R(j).appendChild(x);same(deep(x),b,'move on');owners(x,o);
            same(x.childNodes[7].tagName,['page','html','parsed','template'].indexOf(j)<0?'h:Div':'H:DIV');x.remove()"));
    }
}

#[test]
fn elements_have_the_members_of_their_namespace() {
    page(r#"var html='offsetParent offsetTop offsetLeft offsetWidth offsetHeight title lang translate dir hidden inert accessKey contentEditable isContentEditable enterKeyHint inputMode draggable spellcheck click popover'.split(' '),drawn='style dataset tabIndex focus blur onclick autofocus'.split(' ');
        [[V,'g'],[M,'mi'],['urn:x','x'],[V,'input'],['urn:x','input']].forEach(function(n){var x=document.createElementNS(n[0],n[1]),other=n[0]==='urn:x';document.body.appendChild(x);
            html.forEach(function(p){same(x[p],undefined,n+p);same(p in x,false,n+p)});drawn.forEach(function(p){same(p in x,!other,n+p);same(x[p]===undefined,other,n+p)});
            x.title='own';same(x.title,'own');same(Object.hasOwn(x,'title'),true);same(x.attributes.length,0);same(x.value,undefined);same(x.form,undefined);
            x.classList.add('k');same(x.getAttribute('class'),'k');same(x.matches('.k'),true);x.remove()});
        var x=document.createElementNS('urn:x','a');same(Object.getPrototypeOf(x),Element.prototype);same(Object.prototype.toString.call(x),'[object Element]')"#);
}

#[test]
fn names_of_html_give_other_elements_no_behavior() {
    let mut fixture = Fixture::new();
    let controls = fixture.forms.controls.len();
    fixture.run(r#"var count=document.images.length;
        [V,M,'urn:x',null].forEach(function(n){['iframe','img','input','form','a','link','base','meta','video','object','template','select','option','button','title'].forEach(function(name){if(n===V&&name==='a')return;
            var x=document.createElementNS(n,name);x.setAttribute('src','https://x.test/a');x.setAttribute('href','https://x.test/b');x.setAttribute('data','https://x.test/c');x.setAttribute('rel','stylesheet');x.textContent='inside';
            var c=x.cloneNode(true);document.body.append(x,c);same(x.contentWindow,undefined,name);same(x.src,undefined,name);same(x.content,undefined,name);same(c.textContent,'inside',name)})});
        same(document.images.length,count);same(document.title,'t');same(document.baseURI.indexOf('x.test'),-1)"#);
    assert_eq!(fixture.forms.controls.len(), controls);
    assert!(!fixture.page.has_navigation_request());
    assert!(!fixture.page.has_host_tasks());
}

#[test]
fn controls_work_inside_of_drawings() {
    let mut fixture = Fixture::new();
    fixture.run(r#"var f=document.createElement('form'),s=document.createElementNS(V,'foreignObject'),i=document.createElement('input'),b=document.createElement('input');i.value='typed';b.type='checkbox';b.checked=true;document.body.appendChild(f);f.appendChild(s);s.append(i,b);
        same(i.form,f);same(b.form,f);same(i.value,'typed');same(b.checked,true);same(f.elements===undefined?2:f.elements.length,2);s.innerHTML='<textarea>x</textarea>';same(s.firstChild.value,'x');same(s.firstChild.form,f);same(i.form,null);same(i.value,'typed')"#);
}

#[test]
fn a_script_of_a_drawing_runs_once_when_it_is_inserted() {
    page(r#"var S=document.createElementNS(V,'script');S.appendChild(document.createTextNode('window.ran=(window.ran||0)+1;window.current=document.currentScript'));same(window.ran,undefined);document.body.appendChild(S);same(window.ran,1);same(window.current,S);
        var c=S.cloneNode(true);document.body.appendChild(c);document.body.appendChild(S);same(window.ran,1,'copy');same(S.src,undefined);same(S.text,undefined);
        var late=document.createElementNS(V,'script');document.body.appendChild(late);late.textContent='window.late=1';same(window.late,1);
        ['urn:x',M,null].forEach(function(n){var x=document.createElementNS(n,'script');x.textContent='window.other=1';document.body.appendChild(x)});same(window.other,undefined)"#);
    page("document.write('<svg><script>window.written=(window.written||0)+1<'+'/script></svg>');same(window.written,1)");
    let mut fixture = Fixture::new();
    fixture.page.set_location(&crate::navigation::address("https://x.test/", &crate::navigation::Location::home()).unwrap());
    fixture.run("var x=document.createElementNS(V,'script');document.body.appendChild(x);x.setAttributeNS('http://www.w3.org/1999/xlink','xlink:href','/a.js');var y=document.createElementNS(V,'script');y.setAttribute('href','/b.js');y.setAttribute('src','/no.js');document.body.appendChild(y)");
    let asked: Vec<_> = fixture.page.take_dynamic_scripts().iter().map(|script| format!("{:?}", script.target.url)).collect();
    assert_eq!(asked.len(), 2);
    assert!(asked[0].contains("a.js") && asked[1].contains("b.js"), "{asked:?}");
    for script in ["<svg><script href=/a.js></scr'+'ipt></svg>", "<script src=/a.js></scr'+'ipt>"] {
        let mut fixture = Fixture::new();
        fixture.page.set_location(&crate::navigation::address("https://x.test/", &crate::navigation::Location::home()).unwrap());
        fixture.run(&format!("document.write('{script}<b id=late></b>');same(document.getElementById('late'),null,'the parser waits')"));
    }
}

#[test]
fn markup_of_a_script_makes_scripts_that_never_run() {
    page(r#"window.ran=0;var h=document.createElement('div');document.body.appendChild(h);
        ['<svg><script>window.ran++</scr'+'ipt></svg>','<b></b><script>window.ran++</scr'+'ipt>','<math><script>window.ran++</scr'+'ipt></math>'].forEach(function(m){
            h.innerHTML=m;same(h.innerHTML,m);same(window.ran,0,m);var s=h.querySelector('script');h.appendChild(s);s.appendChild(document.createTextNode(';1'));same(window.ran,0,'moved '+m);
            document.body.appendChild(s.cloneNode(true));document.body.appendChild(h.cloneNode(true)).cloneNode(true);same(window.ran,0,'copied '+m);document.body.append(s.cloneNode(true).cloneNode(true));same(window.ran,0,'copied again '+m)})"#);
    // Whether a script of another document may still run is not known.
    for source in ["document.body.appendChild(document.importNode(new DOMParser().parseFromString('<svg><script>window.ran=1</scr'+'ipt></svg>','text/html').body.firstChild,true))",
        "document.body.appendChild(new DOMParser().parseFromString('<svg><script>window.ran=1</scr'+'ipt></svg>','text/html').body.firstChild)",
        "document.body.appendChild(document.importNode(new DOMParser().parseFromString('<svg xmlns=\"http://www.w3.org/2000/svg\"><script>window.ran=1</scr'+'ipt></svg>','image/svg+xml').documentElement,true))",
        "var t=document.createElement('template');t.innerHTML='<svg><script>window.ran=1</scr'+'ipt></svg>';document.body.appendChild(t.content)",
        "var t=document.createElement('template');t.innerHTML='<svg><script>window.ran=1</scr'+'ipt></svg>';document.body.appendChild(document.importNode(t.content,true))"] {
        let mut fixture = Fixture::new();
        assert_eq!(fixture.page.console_eval(&mut fixture.doc, &mut fixture.forms, source).errors, 1, "{source}");
        fixture.run("same(window.ran,undefined);same(document.querySelector('script'),null)");
    }
}

#[test]
fn null_empties_the_data_of_every_document() {
    everywhere("[d.createTextNode('a'),d.createComment('b'),d.createProcessingInstruction('p','c')].forEach(function(x){x.data=null;same(x.data,'');x.data=undefined;same(x.data,'undefined');x.data='z';x.nodeValue=null;same(x.data,'')});same(d.createTextNode(null).data,'null')");
}

#[test]
fn hidden_text_changes_inside_of_controls_and_players() {
    let mut fixture = Fixture::new();
    fixture.run(r#"var hidden=[document.querySelector('noscript').firstChild];
        ['input','video','audio','iframe'].forEach(function(name){var f=document.createElement(name),x=document.createTextNode('abc');if(name==='input')document.body.appendChild(f);f.appendChild(x);hidden.push(x)});
        hidden.forEach(function(x){var n=x.parentNode.localName;x.appendData('d');x.insertData(0,'0');x.deleteData(1,1);x.replaceData(0,1,'z');same(x.data,'zbcd',n);x.data+='!';x.nodeValue+='?';same(x.textContent,'zbcd!?',n);
            var tail=x.splitText(2);same(x.data+'|'+tail.data,'zb|cd!?',n);x.parentNode.normalize();same(x.data,'zbcd!?',n);same(x.nextSibling,null,n)});var b=document.querySelector('button');b.append('label')"#);
    for change in ["", "document.querySelector('noscript').firstChild.data='no label'"] {
        fixture.run(change);
        let caption = fixture.forms.controls.values().filter(|control| control.kind == forms::Kind::Submit).map(|control| control.caption.as_str()).collect::<Vec<_>>();
        assert_eq!(caption, ["label"], "{change}");
    }
}

#[test]
fn a_method_works_on_every_object_of_its_interface() {
    everywhere(r#"[document,d].forEach(function(from,i){var to=i?document:d,at=i?document.body:r,p=from.createElement.call(to,'i');same(p.ownerDocument,to);p.setAttribute('id','borrowed');
        ['createTextNode','createComment','createAttribute'].forEach(function(name){same(from[name].call(to,'n').ownerDocument,to,name)});same(from.createElementNS.call(to,V,'g').ownerDocument,to);same(from.createAttributeNS.call(to,null,'g').ownerDocument,to);
        same(from.createDocumentFragment.call(to).ownerDocument,to);same(from.createProcessingInstruction.call(to,'a','b').ownerDocument,to);same(from.createRange.call(to).startContainer,to);same(from.createTreeWalker.call(to,to).root,to);
        same(from.importNode.call(to,document.createElement('b')).ownerDocument,to);same(from.adoptNode.call(to,document.createElement('b')).ownerDocument,to);
        if(at.nodeType===1){at.appendChild(p);same(from.getElementById.call(to,'borrowed'),p);same(from.querySelector.call(to,'#borrowed'),p);same(from.querySelectorAll.call(to,'#borrowed').length,1);same(from.getElementsByTagName.call(to,p.localName)[0],p);same(from.getElementsByTagNameNS.call(to,'*','i')[0],p);p.remove()}
        [{},document.body,null].forEach(function(bad){same(er(function(){document.createElement.call(bad||{},'p')}),'TypeError')})});
        var x=d.createElement('q');document.body.setAttribute.call(x,'a','1');same(document.body.getAttribute.call(x,'a'),'1');same(document.body.appendChild.call(x,d.createElement('i')).parentNode,x)"#);
}

#[test]
fn the_lists_of_plugins_convert_their_index() {
    page("var calls=0,index={valueOf:function(){calls++;return 99}};[navigator.plugins,navigator.mimeTypes].forEach(function(l){same(l.item(index),null);same(l.item({}),l.item(0));same(l.item(4294967296),l.item(0));same(er(function(){l.item(Symbol())}),'TypeError');same(er(function(){l.item()}),'TypeError')});same(calls,2)");
}

#[test]
fn normalize_joins_text_under_every_parent() {
    everywhere(r#"[[X,'button'],[X,'video'],[X,'b'],[V,'text'],[M,'mi'],['urn:x','x'],[null,'iframe']].forEach(function(n){var x=d.createElementNS(n[0],n[1]),t=d.createTextNode('a');r.appendChild(x);x.append(t,d.createTextNode(''),d.createTextNode('b'));r.normalize();same(x.childNodes.length,1,n);same(x.firstChild,t,n);same(t.data,'ab',n);x.remove()})"#);
}

#[test]
fn inline_styles_take_pictures_in_content_and_markers() {
    page(r#"var s=document.getElementById('p').style;[['content','content'],['listStyleImage','list-style-image']].forEach(function(n){['url(a.png)','url("a;b}.png")','url(#a)'].forEach(function(value){
        s.cssText='';s[n[0]]=value;var one=s[n[0]];if(!one)throw n+value;s.cssText='';s.setProperty(n[1],value);same(s.getPropertyValue(n[1]),one);s.cssText=n[1]+':'+value;same(s[n[0]],one);
        ['url(a b.png)','url(a.png);color:red','url(a.png)}','5px','url(a.png) !important'].forEach(function(bad){s[n[0]]=bad;same(s[n[0]],one,n+bad);same(s.color,'')})})});
        s.cssText='';s.content='"a" url(b.png)';if(!s.content)throw 'text and picture'"#);
}
