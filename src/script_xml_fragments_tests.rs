//! Markup that scripts set in XML documents and in documents without a window.
use super::*;

const COMMON: &str = r##"
var HTML='http://www.w3.org/1999/xhtml',SVG='http://www.w3.org/2000/svg',MATH='http://www.w3.org/1998/Math/MathML',XMLNS='http://www.w3.org/2000/xmlns/',XML='http://www.w3.org/XML/1998/namespace';
function is(a,b,what){if(a!==b)throw new Error(what+': '+String(a)+' instead of '+String(b));}
function parse(s,type){return new DOMParser().parseFromString(s,type||'text/xml');}
function text(node){return new XMLSerializer().serializeToString(node);}
function thrown(f,name,what){var e=null;try{f();}catch(x){e=x;}is(e&&e.name,name,what);return e;}
function malformed(f,what){var e=thrown(f,'SyntaxError',what);is(e instanceof DOMException,true,what+' kind');is(e.code,12,what+' code');}
// The names, the values and the order of everything in a tree, without prefixes.
function shape(node){
  if(node.nodeType!==1&&node.nodeType!==11)return node.nodeType+'='+(node.nodeType===7?node.target+' ':'')+node.data;
  var attributes=[],children=[],from=node.localName==='template'&&node.namespaceURI===HTML?node.content:node;
  for(var i=0;node.nodeType===1&&i<node.attributes.length;i++){var a=node.attributes[i];if(a.namespaceURI!==XMLNS)attributes.push('{'+a.namespaceURI+'}'+a.localName+'='+a.value);}
  for(var child=from.firstChild;child;child=child.nextSibling)children.push(shape(child));
  return (node.nodeType===1?'{'+node.namespaceURI+'}'+node.localName:'')+'['+attributes.sort().join()+']('+children.join()+')';
}
"##;

fn started(mut doc: Document, source: &str) -> (Document, Forms, Page) {
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    page.set_location(&crate::navigation::Location::home());
    let outcome = page.start(&mut doc, &mut forms, &[Script { node: 0, label: "XML fragments".into(), source: format!("{COMMON}{source}\nconsole.log('finished');") }]);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    assert!(page.report().contains("finished"), "{}", page.report());
    (doc, forms, page)
}

fn run(source: &str) -> (Document, Forms, Page) {
    started(crate::html::parse("<!doctype html><html><head><title>Page</title></head><body><p id=original>Guard</p></body></html>"), source)
}

/// A page that is an XML document with an entity.
fn run_xhtml(source: &str) -> (Document, Forms, Page) {
    let markup = "<!DOCTYPE html [<!ENTITY own 'declared'>]><html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:s=\"http://www.w3.org/2000/svg\"><head><title>Page</title></head><body><div id=\"box\"><b>old</b></div><p id=\"p\">&own;</p><template id=\"t\"><i>in</i></template><script id=\"code\">1</script></body></html>";
    let mut doc = xml::parse(markup, 1000, &mut |_| Ok(())).unwrap_or_else(|_| panic!("the page is well-formed"));
    doc.content_type = "application/xhtml+xml".into();
    started(doc, source)
}

#[test]
fn a_page_in_xml_parses_its_markup_as_xml() {
    let (doc, ..) = run_xhtml(r##"
var box=document.getElementById('box'),old=box.firstChild;
box.innerHTML='One<br/>two &amp; &#x41;<P>upper</P><!--c--><?go now?><![CDATA[<x>]]><s:svg viewBox="0 0 1 1"><s:linearGradient/></s:svg>';
is(old.parentNode,null,'old child');is(old.textContent,'old','old child keeps its content');is(box.childNodes.length,8,'children');
is(shape(box),'{'+HTML+'}div[{null}id=box](3=One,{'+HTML+'}br[](),3=two & A,{'+HTML+'}P[](3=upper),8=c,7=go now,4=<x>,{'+SVG+'}svg[{null}viewBox=0 0 1 1]({'+SVG+'}linearGradient[]()))','tree');
is(box.childNodes[3].ownerDocument,document,'owner');is(box.childNodes[3].tagName,'P','case');is(box.lastChild.tagName,'s:svg','prefix');is(box.isConnected&&box.lastChild.isConnected,true,'connected');
var before=box.innerHTML,first=box.firstChild;
['<b>','</b>','<b></i>','a</div><div>','</div>','a & b','&own;','&nbsp;','<br>','<b a=1/>','<b a="1" a="2"/>','<q:b/>','<b q:a="1"/>','<!DOCTYPE a>','<?xml version="1.0"?>','\u0001','<b>\ud800</b>','a]]>b','<!--a--b-->','<b xmlns:p=""/>','<b xmlns:xmlns="u"/>','<xmlns:b/>','<b','<!--','</div><!--after-->'].forEach(function(markup){
  malformed(function(){box.innerHTML=markup;},'markup '+markup);
});
is(box.innerHTML,before,'nothing changed');is(box.firstChild,first,'same nodes');
box.innerHTML='';is(box.firstChild,null,'empty');box.innerHTML=null;is(box.childNodes.length,0,'null');box.innerHTML='\ufeffa\r\nb\rc&#13;';is(box.firstChild.data,'\ufeffa\nb\nc\r','line ends');is(box.childNodes.length,1,'one text');
is(document.title,'Page','title');document.querySelector('title').innerHTML='New &lt;title&gt;';is(document.title,'New <title>','new title');
"##);
    assert_eq!(doc.title, "New <title>");
}

#[test]
fn scripts_in_markup_do_not_run_and_observers_see_one_change() {
    run_xhtml(r##"
var box=document.getElementById('box'),old=box.firstChild,watch=new MutationObserver(function(){});window.ran=0;watch.observe(box,{childList:true});
box.innerHTML='<script>window.ran=1;</script><i/>';is(window.ran,0,'script');
var records=watch.takeRecords();is(records.length,1,'records');is(records[0].removedNodes[0],old,'removed');is(records[0].addedNodes.length,2,'added');is(records[0].addedNodes[1],box.lastChild,'added node');
malformed(function(){box.innerHTML='<b>';},'error with an observer');is(watch.takeRecords().length,0,'no record');is(box.childNodes.length,2,'unchanged');
var set=Object.getOwnPropertyDescriptor(Element.prototype,'innerHTML').set;malformed(function(){set.call(box,'<b>');},'accessor');set.call(box,'<u/>');is(box.firstChild.localName,'u','set by the accessor');
// The value is converted in the same way with and without an observer.
var other=parse('<r><a/><b/></r>').documentElement;watch.observe(other.firstChild,{childList:true});
[[undefined,'undefined'],[null,''],[7,'7'],[{toString:function(){return '<i/>';}},'<i xmlns="'+HTML+'"></i>','<i/>']].forEach(function(pair){
  box.innerHTML=pair[0];is(box.innerHTML,pair[1],'page '+pair[1]);var plain=pair[2]||pair[1];
  other.firstChild.innerHTML=pair[0];is(other.firstChild.innerHTML,plain,'observed '+plain);other.lastChild.innerHTML=pair[0];is(other.lastChild.innerHTML,plain,'not observed '+plain);
});
"##);
}

#[test]
fn templates_of_xml_documents_take_xml() {
    run_xhtml(r##"
var t=document.getElementById('t'),content=t.content,old=content.firstChild,watch=new MutationObserver(function(){});watch.observe(content,{childList:true});
t.innerHTML='<b>1</b><template><i>2</i></template><s:g/>';
is(t.content,content,'same content');is(t.childNodes.length,0,'no children');is(old.parentNode,null,'old');is(watch.takeRecords().length,1,'record');
is(shape(t),'{'+HTML+'}template[{null}id=t]({'+HTML+'}b[](3=1),{'+HTML+'}template[]({'+HTML+'}i[](3=2)),{'+SVG+'}g[]())','tree');
is(content.childNodes[1].childNodes.length,0,'inner template');is(content.childNodes[1].content.firstChild.textContent,'2','inner content');is(content.firstChild.ownerDocument,content.ownerDocument,'owner');
is(t.innerHTML,'<b xmlns="'+HTML+'">1</b><template xmlns="'+HTML+'"><i>2</i></template><s:g xmlns:s="'+SVG+'"/>','markup');
malformed(function(){t.innerHTML='<b>';},'error');malformed(function(){t.innerHTML='</template>';},'end of the template');is(content.childNodes.length,3,'unchanged');
var doc=parse('<r xmlns:p="u"><template xmlns="'+HTML+'"/><template/></r>'),inner=doc.documentElement.firstChild;
inner.innerHTML='<p:a/><b/>';is(shape(inner.content),'[]({u}a[](),{'+HTML+'}b[]())','parsed document');is(inner.childNodes.length,0,'parsed template has no children');
var other=doc.documentElement.lastChild;other.innerHTML='<c/>';is(shape(other),'{null}template[]({null}c[]())','element of no namespace');
"##);
}

#[test]
fn a_fragment_has_the_namespaces_of_its_place() {
    run(r##"
var doc=parse('<a xmlns="d1" xmlns:p="u1" xmlns:q="u2"><b xmlns:p="u3" xmlns=""><p:c/></b><q:e/></a>'),b=doc.documentElement.firstChild,c=b.firstChild,e=doc.documentElement.lastChild;
c.innerHTML='<x/><p:y p:n="1" n="2"/><q:z/>';is(shape(c),'{u3}c[]({null}x[](),{u3}y[{null}n=2,{u3}n=1](),{u2}z[]())','nearest declaration');
e.innerHTML='<x/><p:y/>';is(shape(e),'{u2}e[]({d1}x[](),{u1}y[]())','default of the parent');
b.innerHTML='<b xmlns="d2"><c/></b><d/>';is(shape(b),'{null}b[]({d2}b[]({d2}c[]()),{null}d[]())','own default');
// The namespace of an element counts without a declaration.
var made=document.implementation.createDocument('u1','p:a',null).documentElement;made.innerHTML='<p:b/><c/>';is(shape(made),'{u1}a[]({u1}b[](),{null}c[]())','prefix of the element');
made=document.implementation.createDocument('u1','a',null).documentElement;made.setAttributeNS(XMLNS,'xmlns','u2');made.innerHTML='<b/>';is(shape(made),'{u1}a[]({u1}b[]())','the element before its declaration');
made.setAttributeNS(XMLNS,'xmlns:p','urn:%61');made.innerHTML='<p:b/>';is(made.firstChild.namespaceURI,'urn:%61','the name of a namespace is only text');
made.removeAttributeNS(XMLNS,'p');malformed(function(){made.innerHTML='<p:b/>';},'a removed declaration');is(made.firstChild.namespaceURI,'urn:%61','the node keeps its namespace');
made.setAttributeNS(XMLNS,'xmlns:p','');malformed(function(){made.innerHTML='<p:b/>';},'an empty declaration');
var child=made.appendChild(made.ownerDocument.createElement('c'));made.setAttributeNS(XMLNS,'xmlns:p','u');child.setAttributeNS(XMLNS,'xmlns:p','');malformed(function(){child.innerHTML='<p:b/>';},'an empty declaration hides the outer one');
child.innerHTML='<b xml:lang="en"/>';is(child.firstChild.attributes[0].namespaceURI,XML,'xml prefix');
// Markup outside of any tree and markup in a context that XML cannot write.
var loose=doc.createElementNS('u5','k:a');loose.innerHTML='<k:b/>';is(shape(loose),'{u5}a[]({u5}b[]())','detached');
var odd=doc.createElementNS(XMLNS,'xmlns');malformed(function(){odd.innerHTML='a';},'namespace of declarations');
"##);
}

#[test]
fn elements_of_parsed_documents_take_markup_in_their_own_language() {
    run(r##"
var html=parse('<body><div id=d>old</div><textarea>x</textarea><script>1</script><svg></svg><form><p></p></form>','text/html'),d=html.getElementById('d'),old=d.firstChild;
var watch=new MutationObserver(function(){});watch.observe(html.body,{childList:true,subtree:true});
d.innerHTML='<p>One<p>two<br>&nbsp;<td>x<IMG src=a>';is(d.innerHTML,'<p>One</p><p>two<br>&nbsp;x<img src="a"></p>','html');is(old.parentNode,null,'old');is(d.firstChild.ownerDocument,html,'owner');is(d.firstChild.tagName,'P','name');
var records=watch.takeRecords();is(records.length,1,'records');is(records[0].target,d,'target');is(records[0].addedNodes[1],d.lastChild,'added');is(records[0].removedNodes[0],old,'removed');
html.querySelector('textarea').innerHTML='<b>&amp;';is(html.querySelector('textarea').textContent,'<b>&','text only');html.querySelector('script').innerHTML='a<b>&amp;';is(html.querySelector('script').textContent,'a<b>&amp;','raw text');
var svg=html.querySelector('svg');svg.innerHTML='<lineargradient/><p>';is(svg.firstChild.namespaceURI,SVG,'svg');is(svg.firstChild.localName,'linearGradient','svg name');
html.querySelector('form p').innerHTML='<form><b>x</b></form>';is(html.querySelector('form p').innerHTML,'<b>x</b>','form in a form');
d.innerHTML='<table><tr><td>1</table><template><i>2</i></template>';is(d.innerHTML,'<table><tbody><tr><td>1</td></tr></tbody></table><template><i>2</i></template>','table and template');is(d.lastChild.content.firstChild.textContent,'2','template');
d.innerHTML=null;is(d.childNodes.length,0,'null');html.body.innerHTML='<b>all</b>';is(html.body.innerHTML,'<b>all</b>','body');is(d.isConnected,false,'removed element');
var xml=parse('<r><a>1</a></r>'),a=xml.documentElement.firstChild,text1=a.firstChild;a.innerHTML='<B/>&lt;<![CDATA[x]]>';is(a.innerHTML,'<B/>&lt;<![CDATA[x]]>','xml');is(text1.parentNode,null,'old text');
malformed(function(){a.innerHTML='<br>';},'html in xml');is(a.childNodes.length,3,'unchanged');
watch=new MutationObserver(function(){});watch.observe(a,{childList:true});malformed(function(){a.innerHTML='<br>';},'error with an observer');a.innerHTML='';is(watch.takeRecords()[0].removedNodes.length,3,'record');
var out=document.createElementNS('urn:x','k');out.innerHTML='<p>a<p>b';is(out.innerHTML,'<p>a</p><p>b</p>','element of an unknown namespace');
is(document.getElementById('original').textContent,'Guard','page');
"##);
}

#[test]
fn ranges_and_selections_outside_of_the_page_make_fragments() {
    run(r##"
function at(node){var r=node.ownerDocument?node.ownerDocument.createRange():node.createRange();r.setStart(node,0);r.collapse(true);return r;}
var doc=parse('<a xmlns:p="u1" xmlns="d"><b>x</b><![CDATA[y]]></a>'),b=doc.documentElement.firstChild;
var f=at(b.firstChild).createContextualFragment('<p:c/>t<d/>');is(f.nodeType,11,'fragment');is(shape(f),'[]({u1}c[](),3=t,{d}d[]())','from text');is(f.ownerDocument,doc,'owner');is(b.childNodes.length,1,'the place does not change');
is(shape(at(doc.documentElement.lastChild).createContextualFragment('<e/>')),'[]({d}e[]())','from cdata');is(shape(at(doc).createContextualFragment('<e/>')),'[]({'+HTML+'}e[]())','from a document');
malformed(function(){at(b).createContextualFragment('<e>');},'error');malformed(function(){at(b).createContextualFragment('</b>');},'end of the place');malformed(function(){at(doc).createContextualFragment('<p:c/>');},'no prefix in a document');
b.appendChild(f);is(b.childNodes.length,4,'inserted');is(b.lastChild.namespaceURI,'d','inserted node');
var html=parse('<table><tr><td>1</table>','text/html');is(at(html.querySelector('tr')).createContextualFragment('<td>2<td>3').childNodes.length,2,'html row');
is(at(html.documentElement).createContextualFragment('<head><p>1').firstChild.localName,'p','html root');is(at(html).createContextualFragment('<p>1').firstChild.ownerDocument,html,'html document');
"##);
    run_xhtml(r##"
var box=document.getElementById('box'),r=document.createRange();r.selectNodeContents(box);var f=r.createContextualFragment('<i>1</i>&amp;<s:svg/>');
is(shape(f),'[]({'+HTML+'}i[](3=1),3=&,{'+SVG+'}svg[]())','page');is(f.ownerDocument,document,'owner');box.appendChild(f);is(box.lastChild.tagName,'s:svg','inserted');
malformed(function(){r.createContextualFragment('<br>');},'error');malformed(function(){r.createContextualFragment('&own;');},'entity of the page');
r.setStart(document,0);r.collapse(true);is(shape(r.createContextualFragment('<b/>')),'[]({'+HTML+'}b[]())','document');
"##);
}

#[test]
fn written_markup_gives_the_same_tree_again() {
    for seed in 1..=150 {
        run(&format!("var state={};{}", seed * 7919, r##"
function pick(list){state=state*16807%2147483647;return list[Math.floor(state/64)%list.length];}
var spaces=[null,'u1','u2',HTML,SVG,XML],names=['a','b','br','template'],prefixes=['','p:','q:','ns1:'];
function named(space){return space===null?'':space===XML?'xml:':pick(prefixes);}
function element(doc,depth){
  var space=pick(spaces),e=doc.createElementNS(space,named(space)+pick(names)),i;
  for(i=pick([0,0,1]);i>0;i--)e.setAttributeNS(XMLNS,pick(['xmlns','xmlns:p','xmlns:q','xmlns:ns1']),pick(['u1','u2',HTML]));
  for(i=pick([0,1,2]);i>0;i--){space=pick(spaces);e.setAttributeNS(space,(space===null||space===XML?named(space):pick(prefixes))+pick(['x','y']),pick(['1','<&"\t','']));}
  if(depth<3){
    var into=e.localName==='template'&&e.namespaceURI===HTML?e.content:e,last=0;
    for(i=pick([0,1,2,3]);i>0;i--){
      var kind=pick([1,1,1,3,4,7,8]);if(kind===3&&last===3)continue;last=kind;
      into.appendChild(kind===1?element(into.ownerDocument,depth+1):kind===3?into.ownerDocument.createTextNode(pick(['t<&>','\n ',']]>'])):kind===4?into.ownerDocument.createCDATASection('<&>'):kind===7?into.ownerDocument.createProcessingInstruction('go','a b'):into.ownerDocument.createComment(' c '));
    }
  }
  return e;
}
var doc=document.implementation.createDocument(null,'r',null),root=doc.documentElement,outside=doc.createElementNS('u9','p:o');root.appendChild(outside);outside.appendChild(element(doc,0));outside.appendChild(element(doc,1));
// Names without a namespace need a place that has no default one.
var written=outside.innerHTML,wanted=shape(outside),place=doc.createElementNS('u8',pick(['ns1:k','q:k']));root.appendChild(place);
place.innerHTML=written;is(shape(place).slice(shape(place).indexOf('(')),wanted.slice(wanted.indexOf('(')),'markup '+written);
is(shape(parse('<r>'+written+'</r>').documentElement).slice(9),wanted.slice(wanted.indexOf('(')),'document '+written);
"##));
    }
}

#[test]
fn the_name_of_a_namespace_is_compared_as_text() {
    run(r##"
var close=['HTTP://www.w3.org/1999/xhtml','http://www.w3.org/1999/xhtml/','http://www.w3.org/1999/%78html','http://www.w3.org:80/1999/xhtml','http://www.w3.org/1999/./xhtml','xhtml','http://www.w3.org/1999/xhtml '];
var doc=document.implementation.createDocument(null,'r',null),root=doc.documentElement;
close.forEach(function(uri){
  var made=doc.createElementNS(uri,'br'),parsed=parse('<br xmlns="'+uri+'"/>').documentElement;
  root.innerHTML='<br xmlns="'+uri+'"/>';
  [made,parsed,root.firstChild].forEach(function(e,i){is(e.namespaceURI,uri,'name '+i);is(e instanceof HTMLElement,false,'interface '+i);is(e.lookupNamespaceURI(null),uri,'lookup '+i);is(e.isDefaultNamespace(HTML),false,'default '+i);is(text(e),'<br xmlns="'+uri+'"/>','markup '+i);});
});
root.innerHTML='<a xmlns:p="u" xmlns:q="U" p:x="1" q:x="2"/>';is(root.firstChild.getAttributeNS('u','x'),'1','lower');is(root.firstChild.getAttributeNS('U','x'),'2','upper');
malformed(function(){root.innerHTML='<a xmlns:p="u" xmlns:q="u" p:x="1" q:x="2"/>';},'one name twice');
"##);
}

#[test]
fn reserved_prefixes_are_checked_in_fragments() {
    run(r##"
var root=parse('<r/>').documentElement;
['<a xmlns:xml="u"/>','<a xmlns:p="'+XML+'"/>','<a xmlns="'+XML+'"/>','<a xmlns:p="'+XMLNS+'"/>','<a xmlns="'+XMLNS+'"/>','<a xmlns:xmlns="'+XMLNS+'"/>','<xmlns:a/>'].forEach(function(markup){
  malformed(function(){root.innerHTML=markup;},markup);is(parse(markup).querySelector('parsererror')!==null,true,'document '+markup);
});
root.innerHTML='<a xmlns:xml="'+XML+'" xml:lang="en"/>';is(root.firstChild.getAttributeNS(XML,'lang'),'en','the right declaration');
thrown(function(){root.ownerDocument.createElementNS('u','xml:a');},'NamespaceError','factory xml');thrown(function(){root.ownerDocument.createElementNS('u','xmlns:a');},'NamespaceError','factory xmlns');
"##);
}

#[test]
fn copies_keep_their_names_when_a_declaration_changes() {
    run(r##"
var doc=parse('<r xmlns:p="u1"/>'),root=doc.documentElement;root.innerHTML='<p:a p:x="1"><p:b/></p:a>';
var a=root.firstChild,want=shape(a),copy=a.cloneNode(true),other=parse('<o xmlns:p="u9"/>'),brought=other.importNode(a,true);
root.setAttributeNS(XMLNS,'xmlns:p','u2');other.documentElement.appendChild(brought);
[a,copy,brought].forEach(function(node,i){is(shape(node),want,'names '+i);is(node.lookupNamespaceURI('p'),'u1','own prefix '+i);is(node.firstChild.lookupNamespaceURI('p'),'u1','inner prefix '+i);});
is(root.lookupNamespaceURI('p'),'u2','the changed declaration');is(brought.ownerDocument,other,'owner');is(copy.parentNode,null,'copy');
root.innerHTML='<p:c/>';is(root.firstChild.namespaceURI,'u2','markup uses the changed declaration');is(shape(a),want,'the old node');
"##);
}

#[test]
fn templates_of_xml_documents_can_be_copied() {
    run_xhtml(r##"
window.ran=0;var t=document.getElementById('t');t.innerHTML='<b>1</b><script>window.ran=1;</script><template><img src="x.png" onerror="window.ran=2"/></template>';
var deep=t.cloneNode(true),flat=t.cloneNode(false);
is(shape(deep),shape(t),'deep copy');is(deep.content!==t.content,true,'own content');is(deep.content.firstChild!==t.content.firstChild,true,'own nodes');is(deep.content.ownerDocument,t.content.ownerDocument,'owner of the content');is(flat.content.childNodes.length,0,'flat copy');
is(t.content.ownerDocument!==document,true,'the content has another document');is(t.content.ownerDocument.defaultView,null,'without a window');
deep.innerHTML='<i/>';is(t.content.childNodes.length,3,'the original');is(window.ran,0,'nothing runs');
var doc=parse('<template xmlns="'+HTML+'"/>'),x=doc.documentElement;x.innerHTML='<A/><template><b/></template>';is(shape(x.cloneNode(true)),shape(x),'copy in a parsed document');
"##);
}

#[test]
fn limits_change_nothing_and_are_no_syntax_errors() {
    let (mut doc, mut forms, mut page) = run("window.a=parse('<r><a>1</a></r>').documentElement.firstChild;");
    let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
    let Value::Host(element) = page.runtime.execute("window.a", &mut bridge).unwrap() else { panic!("an element") };
    let (copies, strings, retained) = (bridge.state.copy_work, bridge.state.limits.host.string_bytes, bridge.state.retained);
    for mode in 0..3 {
        match mode { 0 => bridge.state.copy_work = 5, 1 => bridge.state.limits.host.string_bytes = 3, _ => bridge.state.host_work = 2 }
        let error = bridge.set_inert_html(element, DomStringRef::Scalar("<b/><c/>")).unwrap_err();
        assert!(error.contains("limit"), "{error}");
        assert_eq!((bridge.state.raised.take(), bridge.state.retained, bridge.inert_children(element).unwrap().len()), (None, retained, 1));
        bridge.state.limits.host.string_bytes = strings;
        bridge.state.copy_work = copies;
    }
    page.begin_job();
    let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
    bridge.set_inert_html(element, DomStringRef::Scalar("<b/><c/>")).unwrap();
    assert_eq!(bridge.inert_children(element).unwrap().len(), 2);
}

#[test]
fn dom_exception_call_requires_new_before_string_conversion_in_html_and_xhtml() {
    let source = r#"
var log='';
function arg(k){log+=k;return {toString:function(){log+='converted';return k;}};}
thrown(function(){DOMException(arg('m'),arg('n'));},'TypeError','ordinary call');
is(log,'mn','evaluation without conversion');
"#;
    run(source);
    run_xhtml(source);
}

#[test]
fn dom_exception_constants_have_the_same_fixed_descriptors_in_html_and_xhtml() {
    let source = r#"
var keys=['INDEX_SIZE','DOMSTRING_SIZE','HIERARCHY_REQUEST','WRONG_DOCUMENT','INVALID_CHARACTER',
    'NO_DATA_ALLOWED','NO_MODIFICATION_ALLOWED','NOT_FOUND','NOT_SUPPORTED','INUSE_ATTRIBUTE',
    'INVALID_STATE','SYNTAX','INVALID_MODIFICATION','NAMESPACE','INVALID_ACCESS','VALIDATION',
    'TYPE_MISMATCH','SECURITY','NETWORK','ABORT','URL_MISMATCH','QUOTA_EXCEEDED','TIMEOUT',
    'INVALID_NODE_TYPE','DATA_CLONE'];
for(var obj of [DOMException,DOMException.prototype]){
    for(var i=0;i<keys.length;i++){
        var key=keys[i]+'_ERR',d=Object.getOwnPropertyDescriptor(obj,key);
        is(d.value,i+1,key);is(d.writable,false,key);is(d.enumerable,true,key);is(d.configurable,false,key);
    }
}
"#;
    run(source);
    run_xhtml(source);
}

#[test]
fn dom_exception_evaluates_extra_arguments_without_converting_them_in_html_and_xhtml() {
    let source = r#"
var log='';
function arg(k){log+=k;return {toString:function(){log+=':'+k;return k;}};}
var ex=new DOMException(arg('m'),arg('n'),arg('x'),arg('y'));
is(log,'mnxy:m:n','order');is(ex.message,'m','message');is(ex.name,'n','name');
"#;
    run(source);
    run_xhtml(source);
}

#[test]
fn dom_exception_codes_use_exact_stored_names_in_html_and_xhtml() {
    let source = r#"
var names=['IndexSize','DOMStringSize','HierarchyRequest','WrongDocument','InvalidCharacter',
    'NoDataAllowed','NoModificationAllowed','NotFound','NotSupported','InUseAttribute',
    'InvalidState','Syntax','InvalidModification','Namespace','InvalidAccess','Validation',
    'TypeMismatch','Security','Network','Abort','URLMismatch','QuotaExceeded','Timeout',
    'InvalidNodeType','DataClone'];
for(var i=0;i<names.length;i++){
    var name=names[i]+'Error',expected=i===1||i===5||i===15?0:i+1,ex=new DOMException('',name);
    is(ex.code,expected,name);
    Object.defineProperty(ex,'name',{value:'Other'});
    is(ex.code,expected,'stored name');is(new DOMException('',name.toLowerCase()).code,0,'case');
}
for(var other of ['Encoding','NotReadable','Unknown','Constraint','Data','TransactionInactive','ReadOnly',
    'Version','Operation','NotAllowed','OptOut','Unlisted'])is(new DOMException('',other+'Error').code,0,other);
"#;
    run(source);
    run_xhtml(source);
}
