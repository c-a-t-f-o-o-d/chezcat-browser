//! XML documents that scripts get from DOMParser.
use super::*;

fn run(source: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse("<!doctype html><html><head><title>Page</title></head><body><p id=original>Guard</p></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    page.set_location(&crate::navigation::Location::home());
    let common = "function is(a,b,what){if(a!==b)throw new Error(what+': '+String(a)+' instead of '+String(b));}\nfunction parse(s,type){return new DOMParser().parseFromString(s,type||'text/xml');}\n";
    let outcome = page.start(&mut doc, &mut forms, &[Script { node: 0, label: "XML documents".into(), source: format!("{common}{source}\ndocument.title='done';") }]);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    assert_eq!(doc.title, "done", "{}", page.report());
    (doc, forms, page)
}

#[test]
fn every_xml_type_gives_an_xml_document_with_that_content_type() {
    run(r#"
['text/xml','application/xml','application/xhtml+xml','image/svg+xml'].forEach(function(type){
  var doc=parse('<?xml version="1.0" encoding="utf-8"?><!DOCTYPE Root PUBLIC "p" "s"><!--c--><Root a="1"><Child/></Root><?x y?>',type);
  is(doc instanceof XMLDocument,true,'interface');is(doc instanceof Document,true,'document');
  is(doc.contentType,type,'type');is(doc.URL,document.URL,'address');is(doc.characterSet,'UTF-8','encoding');is(doc.compatMode,'CSS1Compat','mode');
  is(doc.defaultView,null,'window');is(doc.childNodes.length,4,'children');is(doc.firstChild.name,'Root','name');is(doc.doctype,doc.firstChild,'doctype');
  is(doc.doctype.publicId,'p','public');is(doc.doctype.systemId,'s','system');is(doc.childNodes[1].nodeType,8,'comment');
  is(doc.lastChild.nodeType,7,'instruction');is(doc.lastChild.target,'x','target');is(doc.lastChild.data,'y','data');
  is(doc.documentElement.nodeName,'Root','case');is(doc.documentElement.tagName,'Root','tag');is(doc.documentElement.namespaceURI,null,'namespace');
  is(doc.documentElement.ownerDocument,doc,'owner');is(doc.documentElement.parentNode,doc,'parent');is(doc.head,null,'head');is(doc.body,null,'body');
});
['text/plain','application/rss+xml','TEXT/XML','text/xml ',''].forEach(function(type){
  var name='';try{new DOMParser().parseFromString('<a/>',type);}catch(e){name=e.name;}is(name,'TypeError','other type '+type);
});
"#);
}

#[test]
fn a_feed_can_be_read_by_name_namespace_and_selector() {
    run(r#"
var feed=parse('<rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/"><channel><title>News &amp; more</title>'+
 '<item><title><![CDATA[First <b>item</b>]]></title><pubDate>today</pubDate><dc:creator>Ann</dc:creator><link>http://x.test/1</link></item>'+
 '<item><title>Second</title><dc:creator xmlns:dc="urn:other">Bob</dc:creator></item></channel></rss>');
is(feed.documentElement.getAttribute('version'),'2.0','attribute');
var items=feed.getElementsByTagName('item');is(items.length,2,'items');
is(items[0].getElementsByTagName('title')[0].textContent,'First <b>item</b>','cdata text');
is(items[0].firstChild.firstChild.nodeType,4,'cdata node');
is(items[0].querySelector('pubDate').textContent,'today','selector keeps case');is(items[0].querySelector('pubdate'),null,'other case');
is(items[0].getElementsByTagName('pubdate').length,0,'name of other case');
is(feed.getElementsByTagNameNS('http://purl.org/dc/elements/1.1/','creator').length,1,'namespace');
is(feed.getElementsByTagNameNS('*','creator').length,2,'every namespace');is(feed.getElementsByTagName('dc:creator').length,2,'qualified');
var creator=items[0].getElementsByTagName('dc:creator')[0];
is(creator.prefix,'dc','prefix');is(creator.localName,'creator','local');is(creator.lookupNamespaceURI('dc'),'http://purl.org/dc/elements/1.1/','lookup');
is(items[0].querySelector('link').textContent,'http://x.test/1','link is no void element');
is(feed.querySelector('channel > title').textContent,'News & more','title');is(feed.querySelectorAll('item').length,2,'all');
is(feed.documentElement.firstChild.childNodes.length,3,'child nodes');
"#);
}

#[test]
fn an_input_with_an_error_gives_a_document_that_describes_it() {
    let (_, _, page) = run(r#"
['','<a>','<a><b></a>','<a>&nbsp;</a>','<p:a/>','<a/><b/>','plain','<a b=c/>','<a>\u0001</a>','<a>\ud800</a>'].forEach(function(source){
  ['text/xml','application/xhtml+xml','image/svg+xml'].forEach(function(type){
    var doc=parse(source,type),root=doc.documentElement;
    is(doc instanceof XMLDocument,true,'interface');is(doc.contentType,type,'type');is(doc.childNodes.length,1,'children');
    is(root.localName,'parsererror','name of '+source);is(root.namespaceURI,'http://www.mozilla.org/newlayout/xml/parsererror.xml','namespace');
    is(doc.getElementsByTagName('parsererror').length,1,'by name');is(doc.querySelector('parsererror'),root,'by selector');
    is(root.textContent.indexOf('XML error on line 1'),0,'text '+root.textContent);
  });
});
is(parse('<a/>').getElementsByTagName('parsererror').length,0,'next document');
is(parse('<a>\ud83d\ude00</a>').documentElement.textContent,'\ud83d\ude00','a pair is one character');
"#);
    assert!(page.state.dynamic.pending.is_empty());
}

#[test]
fn declarations_of_the_document_type_change_what_a_script_reads() {
    run(r#"
var doc=parse('<!DOCTYPE a [<!ENTITY who "World"><!ENTITY part "<b>&who;</b>"><!ATTLIST a kind NMTOKEN " x " lang CDATA "en">]><a lang="de">Hello &part;!</a>');
var a=doc.documentElement;is(a.textContent,'Hello World!','text');is(a.childNodes.length,3,'nodes');is(a.childNodes[1].nodeName,'b','element');
is(a.getAttribute('kind'),'x','default');is(a.getAttribute('lang'),'de','given');is(a.attributes.length,2,'attributes');
is(doc.doctype.name,'a','name');
is(parse('<!DOCTYPE a SYSTEM "file:///C:/x.dtd" [<!ENTITY e SYSTEM "http://x.test/y">]><a>1&e;2&f;3</a>').documentElement.textContent,'123','not read');
"#);
}

#[test]
fn nothing_in_a_parsed_document_runs_or_loads() {
    let (_, _, page) = run(r#"
var ran=0;
var doc=parse('<?xml-stylesheet href="a.css"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title> A  page </title><script>ran=1</script><link rel="stylesheet" href="b.css"/></head>'+
 '<body onload="ran=2"><img src="c.png" onerror="ran=3"/><svg xmlns="http://www.w3.org/2000/svg"><script>ran=4</script></svg></body></html>','application/xhtml+xml');
is(ran,0,'scripts');is(doc.title,'A page','title');is(doc.head.localName,'head','head');is(doc.body.childNodes.length,2,'body');
is(doc.body instanceof HTMLBodyElement,true,'interface');is(doc.documentElement.tagName,'html','XML documents keep the case');
is(doc.querySelector('svg').namespaceURI,'http://www.w3.org/2000/svg','namespace');
is(parse('<svg xmlns="http://www.w3.org/2000/svg"><title>Chart</title></svg>','image/svg+xml').title,'Chart','title of a drawing');
"#);
    assert!(page.state.dynamic.pending.is_empty());
    assert!(page.state.images.entries.is_empty());
}

#[test]
fn contents_of_a_template_belong_to_the_template() {
    run(r#"
var doc=parse('<html xmlns="http://www.w3.org/1999/xhtml"><body><template><P/><br/></template><t:template xmlns:t="urn:t"><i/></t:template></body></html>','application/xhtml+xml');
var host=doc.querySelector('template');is(host.childNodes.length,0,'children');is(host.content.childNodes.length,2,'contents');
is(host.content.firstChild.localName,'P','case');is(host.content.ownerDocument===doc,false,'owner');is(host.content.firstChild.ownerDocument,host.content.ownerDocument,'owner of contents');
is(doc.body.lastChild.childNodes.length,1,'another namespace');
"#);
}

#[test]
fn a_parsed_drawing_can_move_into_the_page() {
    let (doc, ..) = run(r#"
var svg=parse('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><linearGradient id="g"/><path d="M0 0h5"/></svg>','image/svg+xml').documentElement;
is(svg.getAttribute('viewBox'),'0 0 10 10','attribute');
var copy=document.importNode(svg,true);document.body.appendChild(copy);
is(copy.ownerDocument,document,'owner');is(copy.firstChild.nodeName,'linearGradient','name');is(svg.ownerDocument===document,false,'source');
is(document.querySelector('svg path').getAttribute('d'),'M0 0h5','in the page');
"#);
    assert!(doc.nodes.iter().any(|node| node.namespace == crate::html::Namespace::Svg && matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "linearGradient")));
}

#[test]
fn a_parsed_document_can_be_changed() {
    run(r#"
var doc=parse('<list><item n="1"/></list>'),list=doc.documentElement;
var item=doc.createElement('Item');is(item.nodeName,'Item','case');item.setAttribute('N','2');list.appendChild(item);
is(list.childNodes.length,2,'added');is(item.getAttribute('N'),'2','attribute');is(item.getAttribute('n'),null,'attribute case');
list.removeChild(list.firstChild);is(list.firstChild,item,'removed');
item.textContent='a<b';is(item.firstChild.data,'a<b','text');
is(doc.createCDATASection('x').nodeType,4,'cdata');
is(doc.cloneNode(true).documentElement.firstChild.nodeName,'Item','copy');
"#);
}

#[test]
fn a_refused_document_leaves_no_identities_behind() {
    let (mut doc, mut forms, mut page) = run("var parser=new DOMParser(),kept=parser.parseFromString('<a>kept</a>','text/xml');");
    let before = (page.state.inert_documents.entries.len(), page.state.retained);
    let allowance = page.state.limits.host.extra_nodes;
    page.state.limits.host.extra_nodes = before.0 + 4;
    assert_eq!(page.console_eval(&mut doc, &mut forms, "parser.parseFromString('<a><b/><b/><b/></a>','text/xml');").errors, 1);
    assert!(page.report().contains("limit"), "{}", page.report());
    assert_eq!((page.state.inert_documents.entries.len(), page.state.retained), before);
    page.state.limits.host.extra_nodes = allowance;
    let outcome = page.console_eval(&mut doc, &mut forms, "is(kept.documentElement.textContent,'kept','kept');is(parser.parseFromString('<a><b/></a>','text/xml').documentElement.childNodes.length,1,'again');");
    assert_eq!(outcome.errors, 0, "{}", page.report());
}
