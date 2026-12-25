//! Nodes as XML text.
use super::*;

const COMMON: &str = r##"
var HTML='http://www.w3.org/1999/xhtml',SVG='http://www.w3.org/2000/svg',XMLNS='http://www.w3.org/2000/xmlns/',XML='http://www.w3.org/XML/1998/namespace';
function is(a,b,what){if(a!==b)throw new Error(what+': '+String(a)+' instead of '+String(b));}
function parse(s,type){return new DOMParser().parseFromString(s,type||'text/xml');}
function text(node){return new XMLSerializer().serializeToString(node);}
function same(s,what){is(text(parse(s)),s,what||'unchanged');}
function refuses(f,what){var e=null;try{f();}catch(x){e=x;}is(e&&e.name,'InvalidStateError',what);is(e instanceof DOMException,true,what+' kind');}
// The names, the values and the order of everything in a tree, without prefixes.
function shape(node){
  if(node.nodeType!==1)return node.nodeType+'='+(node.nodeType===7?node.target+' ':'')+(node.nodeType===10?node.name+'|'+node.publicId+'|'+node.systemId:node.data);
  var attributes=[],children=[];
  for(var i=0;i<node.attributes.length;i++){var a=node.attributes[i];if(a.namespaceURI!==XMLNS)attributes.push('{'+a.namespaceURI+'}'+a.localName+'='+a.value);}
  for(var child=node.firstChild;child;child=child.nextSibling)children.push(shape(child));
  return '{'+node.namespaceURI+'}'+node.localName+'['+attributes.sort().join()+']('+children.join()+')';
}
function keeps(node,what){var written=text(node),again=parse(written);is(shape(again.documentElement),shape(node),what+' '+written);return written;}
"##;

fn started(doc: Document, source: &str) -> (Document, Forms, Page) {
    started_at(doc, &crate::navigation::Location::home(), source)
}

fn started_at(mut doc: Document, address: &crate::navigation::Location, source: &str) -> (Document, Forms, Page) {
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    page.set_location(address);
    let outcome = page.start(&mut doc, &mut forms, &[Script { node: 0, label: "XML text".into(), source: format!("{COMMON}{source}\nconsole.log('finished');") }]);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    assert!(page.report().contains("finished"), "{}", page.report());
    (doc, forms, page)
}

fn run(source: &str) -> (Document, Forms, Page) {
    started(crate::html::parse("<!doctype html><html><head><title>Page</title></head><body><p id=original class='a b'>Guard</p><br><template id=t><i>in</i></template></body></html>"), source)
}

/// A page that is an XML document.
fn run_xhtml(source: &str) -> (Document, Forms, Page) {
    let markup = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>Page</title></head><body><p id=\"p\" class=\"a\">One<br/>two</p><template id=\"t\"><i>in</i>&amp;</template></body></html>";
    let mut doc = xml::parse(markup, 1000, &mut |_| Ok(())).unwrap_or_else(|_| panic!("the page is well-formed"));
    doc.content_type = "application/xhtml+xml".into();
    started(doc, source)
}

#[test]
fn every_kind_of_node_has_its_own_syntax() {
    run(r##"
same('<?go fast?><!--before--><!DOCTYPE Root PUBLIC "p" "s"><Root a="1"><Child/>x &amp; y<![CDATA[<&>]]><!--in &amp; <b>--><?x y?></Root><!--after--><?end now?>','document');
var global=Object.getOwnPropertyDescriptor(window,'XMLSerializer');is(global.writable&&!global.enumerable&&global.configurable,true,'global');
var doc=parse('<a/>');
is(text(doc.createTextNode('1 < 2 & 3 > 2 "\'\u00a0')),'1 &lt; 2 &amp; 3 &gt; 2 "\'\u00a0','text');is(text(doc.createTextNode('')),'','empty text');
is(text(doc.createCDATASection('<&>')),'<![CDATA[<&>]]>','cdata');is(text(doc.createComment(' <&> ')),'<!-- <&> -->','comment');
is(text(doc.createProcessingInstruction('go','a="&"')),'<?go a="&"?>','instruction');is(text(doc.createProcessingInstruction('go','')),'<?go ?>','no data');
var attribute=doc.createAttribute('n');attribute.value='v';is(text(attribute),'','attribute');
var fragment=doc.createDocumentFragment();is(text(fragment),'','empty fragment');
fragment.appendChild(doc.createTextNode('a'));fragment.appendChild(doc.createElement('b'));fragment.appendChild(doc.createComment('c'));fragment.appendChild(doc.createElement('d'));
is(text(fragment),'a<b/><!--c--><d/>','fragment');
function type(name,publicId,systemId){return text(document.implementation.createDocumentType(name,publicId,systemId));}
is(type('html','',''),'<!DOCTYPE html>','type');is(type('html','p',''),'<!DOCTYPE html PUBLIC "p">','public');is(type('html','','s'),'<!DOCTYPE html SYSTEM "s">','system');
is(type('a:b','p"q',"s'\"t"),"<!DOCTYPE a:b PUBLIC 'p\"q' 's'\"t'>",'quotation marks');
"##);
}

#[test]
fn text_and_attributes_come_back_as_they_were() {
    run(r##"
var doc=parse('<a/>'),root=doc.documentElement,value='\t\n\r"\'<>&amp;\u00a0\u{1f600}]]>';
root.setAttribute('v',value);root.appendChild(doc.createTextNode('\t\n"\'<>&amp;\u00a0\u{1f600}]]>'));
is(text(root),'<a v="&#9;&#xA;&#xD;&quot;\'&lt;>&amp;amp;\u00a0\u{1f600}]]>">\t\n"\'&lt;&gt;&amp;amp;\u00a0\u{1f600}]]&gt;</a>','written');
var again=parse(text(root)).documentElement;is(again.getAttribute('v'),value,'attribute');is(again.textContent,root.textContent,'text');
// The text of scripts and styles is ordinary text in XML.
var page=parse('<script>a<b&&c</script><style>a>b{}</style>','text/html');
is(text(page.querySelector('script')),'<script xmlns="'+HTML+'">a&lt;b&amp;&amp;c</script>','script');
is(text(page.querySelector('style')),'<style xmlns="'+HTML+'">a&gt;b{}</style>','style');
// XMLSerializer does not check what no XML document can contain.
root=parse('<a/>').documentElement;root.setAttribute('v','\u0001');root.appendChild(root.ownerDocument.createComment('a--b-'));
is(text(root),'<a v="\u0001"><!--a--b---></a>','not well-formed');
root=parse('<a/>').documentElement;root.appendChild(root.ownerDocument.createTextNode('x\ud800y'));is(text(root),'<a>x\ud800y</a>','unpaired surrogate');
"##);
}

#[test]
fn empty_elements_depend_on_their_namespace() {
    run(r##"
var names=['area','base','basefont','bgsound','br','col','embed','frame','hr','img','input','keygen','link','menuitem','meta','param','source','track','wbr'];
names.forEach(function(name){
  is(text(document.createElementNS(HTML,name)),'<'+name+' xmlns="'+HTML+'" />',name);
  is(text(document.createElementNS('urn:other',name)),'<'+name+' xmlns="urn:other"/>','other '+name);
  is(text(parse('<'+name+'/>').documentElement),'<'+name+'/>','no namespace '+name);
});
['div','p','script','title','BR','template'].forEach(function(name){is(text(document.createElementNS(HTML,name)),'<'+name+' xmlns="'+HTML+'"></'+name+'>',name);});
is(text(document.createElementNS(HTML,'h:br')),'<h:br xmlns:h="'+HTML+'" />','prefix');is(text(document.createElementNS(HTML,'h:p')),'<h:p xmlns:h="'+HTML+'"></h:p>','prefix and end tag');
var br=parse('<br xmlns="'+HTML+'">text<i/></br>').documentElement;is(text(br),'<br xmlns="'+HTML+'">text<i></i></br>','content of a void element');
is(text(document.createElementNS(SVG,'svg')),'<svg xmlns="'+SVG+'"/>','svg');
"##);
}

#[test]
fn a_document_of_html_becomes_xhtml() {
    let (doc, ..) = run(r##"
is(text(document),'<!DOCTYPE html><html xmlns="'+HTML+'"><head><title>Page</title></head><body><p id="original" class="a b">Guard</p><br /><template id="t"><i>in</i></template></body></html>','page');
var page=parse('<p hidden>1<svg viewBox="0 0 1 1" xlink:href="#a"><linearGradient/></svg><math><mi>x</mi></math>','text/html');
is(text(page.body),'<body xmlns="'+HTML+'"><p hidden="">1<svg xmlns="'+SVG+'" viewBox="0 0 1 1" xmlns:xlink="http://www.w3.org/1999/xlink" xlink:href="#a"><linearGradient/></svg><math xmlns="http://www.w3.org/1998/Math/MathML"><mi>x</mi></math></p></body>','inline svg');
keeps(page.body,'inline svg');
// A detached element, a part of the page and its content.
var svg=document.createElementNS(SVG,'svg');svg.appendChild(document.createElementNS(SVG,'rect')).setAttribute('width','5');document.body.appendChild(svg);
is(text(svg),'<svg xmlns="'+SVG+'"><rect width="5"/></svg>','element of the page');is(text(svg.firstChild),'<rect xmlns="'+SVG+'" width="5"/>','inner element');
is(text(document.getElementById('original').firstChild),'Guard','text of the page');is(document.getElementById('t').innerHTML,'<i>in</i>','html markup');
is(document.body.innerHTML.indexOf('xmlns'),-1,'html markup has no namespaces');
"##);
    assert_eq!(doc.title, "Page");
}

#[test]
fn templates_are_written_with_their_content() {
    run(r##"
var source='<html xmlns="'+HTML+'"><template><b>1</b><x:template xmlns:x="'+HTML+'"><i>2</i></x:template></template><template xmlns="urn:other"><c/></template></html>';
var doc=parse(source);is(doc.querySelector('template').childNodes.length,0,'no children');
is(text(doc),'<html xmlns="'+HTML+'"><template><b>1</b><template xmlns:x="'+HTML+'"><i>2</i></template></template><template xmlns="urn:other"><c/></template></html>','templates');
is(text(doc.querySelector('template').content),'<b xmlns="'+HTML+'">1</b><x:template xmlns:x="'+HTML+'"><x:i>2</x:i></x:template>','content');
doc.querySelector('template').appendChild(doc.createElement('child'));is(text(doc).indexOf('child'),-1,'children of a template');
"##);
}

#[test]
fn declarations_and_prefixes_stay_where_they_are_right() {
    run(r##"
same('<a xmlns="u1" xmlns:p="u2" p:x="1" y="2"><b/><p:c><d xmlns=""><e/></d></p:c></a>','mixed');
same('<p:a xmlns:p="u1" xmlns="u2"><b/><p:c/></p:a>','default for the content');same('<a xml:lang="en" xml:space="preserve"/>','xml prefix');
same('<xml:a/>','element of the xml namespace');same('<a xmlns:p="u1"/>','unused declaration');
same('<a xmlns="u1"><b xmlns="u2"><c xmlns="u1"/></b></a>','changing default');same('<svg xmlns="'+SVG+'" xmlns:xlink="http://www.w3.org/1999/xlink"><use xlink:href="#a"/></svg>','xlink');
is(text(parse('<p:a xmlns="u" xmlns:p="u"><p:b/></p:a>')),'<p:a xmlns="u" xmlns:p="u"><b/></p:a>','content in the default namespace');
is(text(parse('<a xmlns="u"><b xmlns="u"/></a>')),'<a xmlns="u"><b/></a>','repeated default');is(text(parse('<a xmlns:p="u"><b xmlns:p="u"/></a>')),'<a xmlns:p="u"><b/></a>','repeated prefix');
is(text(parse('<a xmlns:xml="'+XML+'"/>')),'<a/>','declaration of xml');
// An own default declaration is preferred to a prefix from outside.
same('<root xmlns:x="uri1"><table xmlns="uri1"/></root>','own default');
is(text(parse('<root xmlns:x="uri1"><y:table xmlns:y="uri1"/></root>')),'<root xmlns:x="uri1"><y:table xmlns:y="uri1"/></root>','own prefix');
// Attributes that only look like declarations are none.
var a=parse('<a/>').documentElement;a.setAttribute('xmlns:p','urn:p');a.appendChild(a.ownerDocument.createElementNS('urn:p','b'));
is(text(a),'<a xmlns:p="urn:p"><b xmlns="urn:p"/></a>','no declaration');
"##);
}

#[test]
fn missing_declarations_are_added() {
    run(r##"
var doc=document.implementation.createDocument('u1','p:root',null),root=doc.documentElement;
is(keeps(root,'prefix'),'<p:root xmlns:p="u1"/>','prefix');
var child=root.appendChild(doc.createElementNS('u1','child'));is(keeps(root,'inherited prefix'),'<p:root xmlns:p="u1"><p:child/></p:root>','inherited prefix');
child.setAttributeNS('u1','x','1');child.setAttributeNS('u2','q:y','2');child.setAttributeNS('u3','z','3');child.setAttribute('w','4');
is(keeps(root,'attributes'),'<p:root xmlns:p="u1"><p:child p:x="1" xmlns:q="u2" q:y="2" xmlns:ns1="u3" ns1:z="3" w="4"/></p:root>','attributes');
root.appendChild(doc.createElementNS('u4','sibling')).setAttributeNS('u3','z','5');root.appendChild(doc.createElement('none'));
is(keeps(root,'siblings'),'<p:root xmlns:p="u1"><p:child p:x="1" xmlns:q="u2" q:y="2" xmlns:ns1="u3" ns1:z="3" w="4"/><sibling xmlns="u4" xmlns:ns2="u3" ns2:z="5"/><none/></p:root>','siblings');
var none=parse('<a xmlns="u"/>').documentElement;none.appendChild(none.ownerDocument.createElementNS(null,'b')).appendChild(none.ownerDocument.createElementNS('u','c'));
is(keeps(none,'no namespace'),'<a xmlns="u"><b xmlns=""><c xmlns="u"/></b></a>','no namespace');
// The declaration is wrong for the element, which another script moved or made.
var wrong=document.implementation.createDocument('u1','a',null).documentElement;wrong.setAttributeNS(XMLNS,'xmlns','u2');wrong.appendChild(wrong.ownerDocument.createElementNS('u2','b'));
is(keeps(wrong,'wrong default'),'<a xmlns="u1"><b xmlns="u2"/></a>','wrong default');
"##);
}

#[test]
fn a_prefix_never_stands_for_two_namespaces() {
    run(r##"
// A generated prefix is new, whatever the page has declared.
var doc=parse('<root xmlns:ns2="uri2"><child xmlns:ns1="uri1" xmlns:NS3="uri1"/></root>'),child=doc.documentElement.firstChild;
child.setAttributeNS('uri3','attr1','value1');child.setAttributeNS('uri4','attr2','value2');
is(keeps(doc.documentElement,'generated'),'<root xmlns:ns2="uri2"><child xmlns:ns1="uri1" xmlns:NS3="uri1" xmlns:ns3="uri3" ns3:attr1="value1" xmlns:ns4="uri4" ns4:attr2="value2"/></root>','generated');
// The attribute has the prefix that its element already uses for something else.
doc=parse('<p:a xmlns:p="u1"><p:b/></p:a>');doc.documentElement.firstChild.setAttributeNS('u2','p:x','1');
is(keeps(doc.documentElement,'used by the element'),'<p:a xmlns:p="u1"><p:b xmlns:ns1="u2" ns1:x="1"/></p:a>','used by the element');
doc=parse('<a xmlns:p="u1"><b p:x="1"/></a>');doc.documentElement.firstChild.setAttributeNS('u2','p:y','2');
is(keeps(doc.documentElement,'used by an attribute'),'<a xmlns:p="u1"><b p:x="1" xmlns:ns1="u2" ns1:y="2"/></a>','used by an attribute');
// A nearer declaration hides the prefix, so the outer one does not count.
doc=parse('<a xmlns:p="u1" xmlns:q="u1"><b xmlns:q="u2"/></a>');child=doc.documentElement.firstChild;child.setAttributeNS('u1','name','v');
is(keeps(doc.documentElement,'hidden for an attribute'),'<a xmlns:p="u1" xmlns:q="u1"><b xmlns:q="u2" p:name="v"/></a>','hidden for an attribute');
doc=parse('<a xmlns:p="u1"><b xmlns:p="u2"/><c/></a>');doc.documentElement.firstChild.appendChild(doc.createElementNS('u1','d'));doc.documentElement.lastChild.appendChild(doc.createElementNS('u1','e'));
is(keeps(doc.documentElement,'hidden for an element'),'<a xmlns:p="u1"><b xmlns:p="u2"><d xmlns="u1"/></b><c><p:e/></c></a>','hidden for an element');
// The element declares its own prefix for another namespace.
doc=document.implementation.createDocument('u1','p:a',null);doc.documentElement.setAttributeNS(XMLNS,'xmlns:p','u2');
is(keeps(doc.documentElement,'declared for something else'),'<ns1:a xmlns:ns1="u1" xmlns:p="u2"/>','declared for something else');
doc=parse('<x xmlns:p="u2"/>');child=doc.documentElement.appendChild(doc.createElementNS('u1','p:a'));child.setAttributeNS(XMLNS,'xmlns:p','u2');child.setAttributeNS('u2','p:n','v');
keeps(doc.documentElement,'declared again for something else');
// The names of the page do not change.
is(child.nodeName,'p:a','name');is(child.attributes.length,2,'attributes');is(child.attributes[1].name,'p:n','attribute name');
"##);
}

#[test]
fn generated_trees_keep_every_name_and_namespace() {
    for seed in 1..=150 {
        run(&format!("var state={};{}", seed * 7919, r##"
function pick(list){state=state*16807%2147483647;return list[Math.floor(state/64)%list.length];}
var spaces=[null,'u1','u2','u3',HTML,XML],names=['a','b','br'],prefixes=['','p:','q:','ns1:','ns2:'];
function named(space){return space===null?'':space===XML?'xml:':pick(prefixes);}
function element(doc,depth){
  var space=pick(spaces),e=doc.createElementNS(space,named(space)+pick(names)),i;
  // Declarations that need not fit the names around them.
  for(i=pick([0,0,1,2]);i>0;i--)e.setAttributeNS(XMLNS,pick(['xmlns','xmlns:p','xmlns:q','xmlns:ns1','xmlns:ns2']),pick(['u1','u2','u3',HTML]));
  for(i=pick([0,1,2,3]);i>0;i--){space=pick(spaces);e.setAttributeNS(space,(space===null||space===XML?named(space):pick(prefixes))+pick(['x','y','z']),pick(['1','<&"','']));}
  if(depth<3)for(i=pick([0,1,2]);i>0;i--)e.appendChild(element(doc,depth+1));
  return e;
}
{
  var doc=document.implementation.createDocument(null,'',null),root=doc.appendChild(element(doc,0)),written=keeps(root,'seed '+state);
  // Text that is written again does not change once it is right.
  keeps(parse(written).documentElement,'again');is(parse(root.outerHTML).documentElement.localName,root.localName,'strict');
}
"##));
    }
}

#[test]
fn markup_in_xml_documents_is_well_formed_xml() {
    run(r##"
var doc=parse('<r xmlns:p="u"><p:a k="&lt;">x<br/></p:a><b/>y</r>'),root=doc.documentElement;
is(root.innerHTML,'<p:a xmlns:p="u" k="&lt;">x<br/></p:a><b/>y','content');is(root.outerHTML,'<r xmlns:p="u"><p:a k="&lt;">x<br/></p:a><b/>y</r>','whole');
is(root.lastChild.previousSibling.innerHTML,'','empty');is(root.firstChild.outerHTML,'<p:a xmlns:p="u" k="&lt;">x<br/></p:a>','inner element');
var two=parse('<r/>').documentElement;two.appendChild(two.ownerDocument.createElementNS('u1','a')).setAttributeNS('u2','x','1');two.appendChild(two.ownerDocument.createElementNS('u1','b')).setAttributeNS('u2','x','1');
is(two.innerHTML,'<a xmlns="u1" xmlns:ns1="u2" ns1:x="1"/><b xmlns="u1" xmlns:ns2="u2" ns2:x="1"/>','children share the numbers');
var html=parse('<p>a<br>b<template><i>&nbsp;</i></template><script>1<2</script></p>','text/html');
is(html.body.innerHTML,'<p>a<br>b<template><i>&nbsp;</i></template><script>1<2</script></p>','parsed html');
is(html.querySelector('br').outerHTML,'<br>','void element');is(html.querySelector('br').innerHTML,'','content of a void element');is(html.querySelector('template').innerHTML,'<i>&nbsp;</i>','template');
is(html.querySelector('i'),null,'the content of a template is apart');is(html.querySelector('template').content.firstChild.outerHTML,'<i>&nbsp;</i>','element of a template');
function strict(change,what){
  var doc=parse('<r><c a="1">t</c></r>'),c=doc.documentElement.firstChild;change(c,doc);
  refuses(function(){return doc.documentElement.innerHTML;},what);refuses(function(){return c.outerHTML;},what+' of the element');
  is(typeof text(c),'string',what+' is written by XMLSerializer');
  while(c.firstChild)c.removeChild(c.firstChild);while(c.attributes.length)c.removeAttributeNode(c.attributes[0]);
}
strict(function(c){c.firstChild.data='\u0001';},'text');strict(function(c){c.firstChild.data='\ud800';},'surrogate');strict(function(c){c.setAttribute('a','\uffff');},'attribute');
strict(function(c){c.setAttribute('a:b','1');},'colon');strict(function(c){c.setAttribute('xmlns','1');},'xmlns');
strict(function(c,doc){c.appendChild(doc.createComment('a--b'));},'comment');strict(function(c,doc){c.appendChild(doc.createComment('a-'));},'end of a comment');
strict(function(c,doc){c.appendChild(doc.createProcessingInstruction('a:b','x'));},'target');strict(function(c,doc){var pi=doc.createProcessingInstruction('a','x');pi.data='?>';c.appendChild(pi);},'instruction');
strict(function(c,doc){c.appendChild(doc.createElementNS(XMLNS,'xmlns:a'));},'prefix xmlns');strict(function(c,doc){c.appendChild(doc.createElementNS(XMLNS,'xmlns'));},'namespace of declarations');
strict(function(c){c.setAttributeNS(XMLNS,'xmlns:p','');},'prefix without a namespace');strict(function(c){c.setAttributeNS(XMLNS,'xmlns:p',XMLNS);},'prefix for declarations');
strict(function(c){c.setAttributeNS(XMLNS,'xmlns:xml','u');},'prefix xml');
var fine=parse('<r><!--a-b--><?XMLa ??x?></r>').documentElement;is(fine.innerHTML,'<!--a-b--><?XMLa ??x?>','allowed');
"##);
}

#[test]
fn an_xhtml_page_reads_its_own_markup_as_xml() {
    run_xhtml(r##"
var p=document.getElementById('p');
is(p.innerHTML,'One<br xmlns="'+HTML+'" />two','content');is(p.outerHTML,'<p xmlns="'+HTML+'" id="p" class="a">One<br />two</p>','whole');
is(document.getElementById('t').innerHTML,'<i xmlns="'+HTML+'">in</i>&amp;','template');is(document.getElementById('t').outerHTML,'<template xmlns="'+HTML+'" id="t"><i>in</i>&amp;</template>','whole template');
is(text(document).indexOf('<html xmlns="'+HTML+'"><head><title>Page</title></head>'),0,'document');
p.setAttribute('a','\u0001');refuses(function(){return p.outerHTML;},'character');is(p.innerHTML,'One<br xmlns="'+HTML+'" />two','the content is still right');
var get=Object.getOwnPropertyDescriptor(Element.prototype,'innerHTML').get;p.firstChild.data='\u0002';refuses(function(){get.call(p);},'accessor');
"##);
}

#[test]
fn deep_and_wide_trees_are_written() {
    run(r##"
var open='',close='';for(var i=0;i<60;i++){open+='<e'+i%7+' xmlns:p'+i+'="u'+i+'">';close='</e'+i%7+'>'+close;}
same(open+'<x/>'+close,'deep');var many='<r>';for(i=0;i<100;i++)many+='<i n="'+i+'"/>';same(many+'</r>','wide');
"##);
}

#[test]
fn strict_text_checks_documents_and_document_types() {
    let (mut doc, mut forms, mut page) = run("window.doc=parse('<a/>');window.empty=document.implementation.createDocument(null,'',null);is(text(empty),'','empty document');\
        function typed(p,s){return document.implementation.createDocument(null,'a',document.implementation.createDocumentType('a',p,s));}\
        window.fine=typed('-//X//Y z','it\\'s');window.badPublic=typed('{','');window.quoted=typed('p\"','');window.badSystem=typed('','\\'\"');window.control=typed('','\\u0001');\
        is(text(badPublic),'<!DOCTYPE a PUBLIC \"{\"><a/>','no check');");
    let mut handle = |name: &str| {
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        let Value::Host(node) = page.runtime.execute(name, &mut bridge).unwrap() else { panic!("a document") };
        (bridge.serialize_xml(node, Part::WellFormed), bridge.state.raised.take())
    };
    assert!(matches!(handle("window.doc"), (Ok(Value::String(text)), None) if text == "<a/>"));
    assert!(matches!(handle("window.fine"), (Ok(Value::String(text)), None) if text == "<!DOCTYPE a PUBLIC \"-//X//Y z\" \"it's\"><a/>"));
    for name in ["window.badPublic", "window.quoted", "window.badSystem", "window.control"] {
        assert!(matches!(handle(name), (Err(message), Some(("InvalidStateError", raised))) if message == raised), "{name}");
    }
    assert!(matches!(handle("window.empty"), (Err(message), Some(("InvalidStateError", raised))) if message == raised));
}

#[test]
fn limits_end_the_operation_and_leave_nothing_behind() {
    let (mut doc, mut forms, mut page) = run("window.root=parse('<a xmlns:p=\"u\"><p:b/>text</a>').documentElement;");
    let Value::Host(node) = page.runtime.execute("window.root", &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state }).unwrap() else { panic!("an element") };
    let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
    let (copies, retained) = (bridge.state.copy_work, bridge.state.retained);
    bridge.state.copy_work = 3;
    assert!(bridge.serialize_xml(node, Part::Whole).unwrap_err().contains("work limit reached"));
    assert_eq!((bridge.state.raised.take(), bridge.state.retained), (None, retained));
    bridge.state.copy_work = copies;
    assert!(matches!(bridge.serialize_xml(node, Part::Whole), Ok(Value::String(text)) if text == "<a xmlns:p=\"u\"><p:b/>text</a>"));
}

#[test]
fn a_blank_child_document_can_be_written() {
    let mut doc = crate::html::parse("<!doctype html><html><head></head><body></body></html>");
    doc.scripting_enabled = true;
    let address = crate::navigation::address("https://frames.test/", &crate::navigation::Location::home()).unwrap();
    started_at(doc, &address, r##"
var f=document.createElement('iframe');f.hidden=true;document.body.appendChild(f);var frame=f.contentDocument;
is(text(frame),'<html xmlns="'+HTML+'"><head></head><body></body></html>','child document');is(text(frame.body),'<body xmlns="'+HTML+'"></body>','child element');
// The interface of the frame has its own prototype and errors and takes nodes of the page.
var w=f.contentWindow,other=new w.XMLSerializer();is(w.XMLSerializer===XMLSerializer,false,'constructor');is(Object.getPrototypeOf(other),w.XMLSerializer.prototype,'prototype');
is(other instanceof XMLSerializer,false,'other realm');is(other.serializeToString(document.createElementNS('u','a')),'<a xmlns="u"/>','node of the page');
is(XMLSerializer.prototype.serializeToString.call(other,frame.body),text(frame.body),'receiver of the frame');
var error=null;try{other.serializeToString({});}catch(e){error=e;}is(error instanceof w.TypeError,true,'error of the frame');is(error instanceof TypeError,false,'not of the page');
"##);
}
