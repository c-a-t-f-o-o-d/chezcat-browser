//! A document tells the same about itself and has the same nodes, whether it
//! was loaded, parsed by a script, copied or made by a factory.
use super::*;

/// Runs a script in a page that was loaded from this markup.
fn check(markup: &str, encoding: crate::text_codec::Encoding, script: &str) {
    let mut doc = crate::html::parse_loaded_document(markup, &|| Ok(())).unwrap();
    doc.scripting_enabled = true;
    doc.encoding = encoding;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    let address = crate::navigation::address("https://made.test/page?a#b", &crate::navigation::Location::home()).unwrap();
    page.set_location(&address);
    page.set_resource_base(&address);
    page.set_history_context(crate::session_history::Data::Null, true, 1);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    page.state.ready = "interactive";
    let source = format!("var MARKUP={markup:?};{}{script}", r#"
var I=document.implementation,P=new DOMParser();
function same(a,b,what){if(a!==b)throw new Error(what+': '+(typeof a==='object'?'an object':String(a))+' instead of '+String(b));}
function fails(name,f,what){try{f();}catch(e){same(e.name,name,what);return;}throw new Error(what+': no exception');}
function html(text){return P.parseFromString(text,'text/html');}
function units(text){var out=[];for(var i=0;i<text.length;i++)out.push(text.charCodeAt(i).toString(16));return out.join(' ');}
function shape(node){
  var out=node.nodeType+' '+node.nodeName;
  if(node.nodeType===10)out+=' '+JSON.stringify([node.name,node.publicId,node.systemId]);
  else if(node.nodeType===1){var list=[];for(var i=0;i<node.attributes.length;i++){var a=node.attributes[i];list.push([a.namespaceURI,a.prefix,a.localName,a.value]);}out+=' '+JSON.stringify([node.namespaceURI,node.prefix,node.localName,list]);}
  else if(node.nodeType!==9)out+=' '+JSON.stringify(node.data);
  var inside=[];for(var child=node.firstChild;child;child=child.nextSibling)inside.push(shape(child));
  if(node.localName==='template')inside.push('content '+shape(node.content));
  return out+'('+inside.join(',')+')';
}
"#);
    assert_eq!(page.console_eval(&mut doc, &mut forms, &source).errors, 0, "{}", page.report());
}

fn utf8(markup: &str, script: &str) { check(markup, crate::text_codec::Encoding::UTF8, script); }

const SOURCES: [(&str, &str); 7] = [
    ("<!doctype html><title>a</title><p>one<table><tr><td>two</table><!--c-->", "CSS1Compat"),
    ("<p>one<table><tr><td>two</table>", "BackCompat"),
    ("<!--first--><!DOCTYPE HTML PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd\"><!--second--><body class=x>t</body></html><!--last-->", "CSS1Compat"),
    ("<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 3.2 Final//EN\"><p>a<table></table>", "BackCompat"),
    ("<!DOCTYPE other SYSTEM 'about:legacy-compat'><svg viewbox='0 0 1 1'><a xlink:href='#q'><foreignObject><p>x</foreignObject></svg><math><mi>y</mi></math>", "BackCompat"),
    ("<!doctype html><template id=t><b>in</b><template><i>deep</i></template></template><b><i>x</b>y</i>", "CSS1Compat"),
    ("<!doctype html><head><meta name=a content='&lt;b&amp;'></head><frameset cols='1,2'><frame></frameset>", "CSS1Compat"),
];

#[test]
fn a_loaded_a_parsed_and_a_copied_document_have_the_same_nodes_and_mode() {
    for (markup, mode) in SOURCES {
        utf8(markup, &format!("var MODE='{mode}';{}", r#"
var parsed=html(MARKUP);
[['loaded',document],['parsed',parsed],['copy of the page',document.cloneNode(true)],['copy of the parsed',parsed.cloneNode(true)]].forEach(function(entry){
  var what=entry[0],d=entry[1];
  same(shape(d),shape(document),what);
  same(d.compatMode,MODE,what+' mode');same(d.contentType,'text/html',what+' type');same(d.nodeType,9,what+' node type');
  same(d.URL,'https://made.test/page?a#b',what+' address');same(d.documentURI,d.URL,what+' documentURI');same(d.characterSet,'UTF-8',what+' encoding');
  var type=null;for(var n=d.firstChild;n;n=n.nextSibling)if(n.nodeType===10)type=n;
  same(d.doctype,type,what+' doctype');if(type){same(type.ownerDocument,d,what+' doctype owner');same(type.parentNode,d,what+' doctype parent');}
});
"#));
    }
}

#[test]
fn only_the_document_of_the_page_has_a_window_a_location_and_a_load() {
    utf8("<!doctype html><p>x", r#"
same(document.defaultView,window,'window');same(document.location,location,'location');same(document.readyState,'interactive','state');
var made={parsed:html('<p>y'),xml:P.parseFromString('<a/>','text/xml'),factory:I.createHTMLDocument('t'),'XML factory':I.createDocument(null,'a'),built:new Document(),copy:document.cloneNode(true),'shallow copy':document.cloneNode(false)};
for(var name in made){
  var d=made[name];
  same(d.defaultView,null,name+' window');same(d.location,null,name+' location');same(d.readyState,'complete',name+' state');
  fails('TypeError',function(){d.location='/other';},name+' assignment');
  same(d.characterSet,'UTF-8',name+' encoding');
}
var owner=(function(){var t=document.createElement('template');return t.content.ownerDocument;})();
same(owner.defaultView,null,'template window');same(owner.location,null,'template location');same(owner.URL,'about:blank','template address');
same(new Document().URL,'about:blank','built address');same(I.createDocument(null,'a').URL,'about:blank','XML address');same(I.createHTMLDocument('t').URL,'about:blank','factory address');
"#);
}

#[test]
fn a_copy_keeps_the_encoding_and_a_parsed_document_has_its_own() {
    check("<!doctype html><meta charset=windows-1252><p>x", crate::text_codec::Encoding::label("windows-1252").unwrap(), r#"
same(document.characterSet,'windows-1252','page');
var copy=document.cloneNode(true);same(copy.characterSet,'windows-1252','copy');same(copy.charset,'windows-1252','charset');same(copy.inputEncoding,'windows-1252','inputEncoding');
same(copy.cloneNode(false).characterSet,'windows-1252','copy of the copy');
same(html(MARKUP).characterSet,'UTF-8','parsed');same(html(MARKUP).cloneNode(true).characterSet,'UTF-8','copy of the parsed');
same(P.parseFromString('<?xml version="1.0" encoding="windows-1252"?><a/>','text/xml').characterSet,'UTF-8','XML');
same(I.createHTMLDocument('').characterSet,'UTF-8','factory');
"#);
}

#[test]
fn a_doctype_keeps_its_exact_identifiers_in_every_document() {
    utf8("<!DOCTYPE Html PUBLIC '  Mixed Case  ' \"sys'tem\">", r#"
var type=document.doctype;same(type.name,'html','name');same(type.publicId,'  Mixed Case  ','public');same(type.systemId,"sys'tem",'system');
same(type,document.firstChild,'identity');same(document.doctype,type,'same object');
var made=I.createDocumentType('Mi:Xed','PuB','SyS');same(made.name,'Mi:Xed','made name');same(made.publicId,'PuB','made public');same(made.systemId,'SyS','made system');
same(made.ownerDocument,document,'made owner');same(made.parentNode,null,'made parent');
var d=I.createDocument(null,'a',made);same(d.doctype,made,'placed');same(made.ownerDocument,d,'new owner');same(d.firstChild,made,'first');
var copy=d.cloneNode(true).doctype;same(copy===made,false,'another node');same(copy.name+copy.publicId+copy.systemId,'Mi:XedPuBSyS','copied identifiers');
made.remove();same(d.doctype,null,'removed');
var exact=I.createDocumentType('a','\ud800','\udc00b');same(units(exact.publicId),'d800','public surrogate');same(units(exact.systemId),'dc00 62','system surrogate');
var read=html('<!doctype A\ud800 public "\udc00P" "s\ud801">').doctype;same(units(read.name),'61 d800','parsed name');same(units(read.publicId),'dc00 50','parsed public');same(units(read.systemId),'73 d801','parsed system');
var xml=P.parseFromString('<!DOCTYPE Aa PUBLIC "p  q" "S"><Aa/>','application/xml').doctype;same(xml.name,'Aa','XML name');same(xml.publicId,'p  q','XML public');same(xml.systemId,'S','XML system');
same(html('<p>').doctype,null,'none');same(html('<!doctype>').doctype.name,'','empty name');
"#);
}

#[test]
fn a_document_is_parsed_from_markup_with_unpaired_surrogates() {
    utf8("<!doctype html>", r#"
var d=html('<title>t\ud800</title><p id="a\udc00" x\ud801=1>one\ud800two&amp;<!--c\udfff--><b\ud802>in</b\ud802>after</p><textarea>\ud803</textarea><svg><g\ud804/></svg><script>s\ud805<\/script>');
var p=d.querySelector('p');
same(units(d.title),'74 d800','title');same(units(p.id),'61 dc00','id');same(d.getElementById('a\udc00'),p,'found');same(d.getElementById('a\ufffd'),null,'not by its display');
same(units(p.attributes[1].name),'78 d801','attribute name');same(p.getAttribute('x\ud801'),'1','attribute value');
same(units(p.firstChild.data),'6f 6e 65 d800 74 77 6f 26','text');same(units(p.childNodes[1].data),'63 dfff','comment');
same(units(p.childNodes[2].localName),'62 d802','element');same(p.childNodes[2].textContent,'in','inside');same(p.lastChild.data,'after','after');
same(units(d.querySelector('textarea').textContent),'d803','textarea');same(units(d.querySelector('svg').firstChild.localName),'67 d804','svg');
same(units(d.querySelector('script').textContent),'73 d805','script');
same(units(html('\ud83d\ude00').body.textContent),'d83d de00','a pair');same(units(html('\ude00\ud83d').body.textContent),'de00 d83d','no pair');
var copy=d.cloneNode(true);same(shape(copy),shape(d),'copy');
"#);
}

#[test]
fn markup_with_unpaired_surrogates_has_the_limits_of_other_markup() {
    for (markup, refused) in [("'x\\ud800'.repeat(50)", false), ("'x\\ud800'.repeat(200)", true)] {
        for call in ["P.parseFromString(MARKUP,'text/html')", "P.parseFromString('<p>','text/html').body.innerHTML=MARKUP", "document.createElement('p').innerHTML=MARKUP"] {
            let mut doc = crate::html::parse_loaded_document("<p>", &|| Ok(())).unwrap();
            doc.scripting_enabled = true;
            let (mut forms, mut page) = (Forms::new(&doc), Page::new());
            assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
            assert_eq!(page.console_eval(&mut doc, &mut forms, &format!("var P=new DOMParser(),MARKUP={markup};")).errors, 0);
            page.state.limits.host.string_bytes = 500;
            assert_eq!(page.console_eval(&mut doc, &mut forms, call).errors, usize::from(refused), "{call}: {}", page.report());
        }
    }
}

#[test]
fn every_markup_entry_takes_unpaired_surrogates() {
    utf8("<!doctype html><body><div id=host></div><template id=t></template></body>", r#"
var M='<p title="\ud800">a\udc00<i\ud801>b</i\ud801></p>';
function right(root,what){var p=root.firstChild;same(units(p.getAttribute('title')),'d800',what+' attribute');same(units(p.firstChild.data),'61 dc00',what+' text');same(units(p.lastChild.localName),'69 d801',what+' name');same(p.lastChild.textContent,'b',what+' inside');}
var host=document.getElementById('host');
host.innerHTML=M;right(host,'page');
var loose=document.createElement('div');loose.innerHTML=M;right(loose,'loose');
var t=document.getElementById('t');t.innerHTML=M;right(t.content,'template');
var made=html('<body></body>');made.body.innerHTML=M;right(made.body,'made');
var inner=made.createElement('template');inner.innerHTML=M;right(inner.content,'made template');
var range=document.createRange();range.selectNodeContents(host);right(range.createContextualFragment(M),'range');
range=document.createRange();right(range.createContextualFragment(M),'range at the document');
range=made.createRange();range.selectNodeContents(made.body);right(range.createContextualFragment(M),'made range');
range=made.createRange();right(range.createContextualFragment(M),'made range at the document');
"#);
}

#[test]
fn markup_is_parsed_in_the_mode_of_the_document_that_gets_it() {
    // Only in quirks mode can a table stay inside an open paragraph.
    let script = r#"
var M='<p><table></table>',Q='<body></body>',S='<!doctype html><body></body>';
function inside(root){return root.firstChild.firstChild!==null;}
function entries(d,quirks,what){
  var div=d.createElement('div');div.innerHTML=M;same(inside(div),quirks,what+' loose');
  d.body.innerHTML=M;same(inside(d.body),quirks,what+' body');
  var t=d.createElement('template');t.innerHTML=M;same(inside(t.content),quirks,what+' template');
  // The contents of a template belong to a document without quirks.
  var nested=t.content.ownerDocument.createElement('div');nested.innerHTML=M;same(inside(nested),false,what+' in a template');
  var deep=t.content.ownerDocument.createElement('template');deep.innerHTML=M;same(inside(deep.content),false,what+' template in a template');
  var range=d.createRange();same(inside(range.createContextualFragment(M)),quirks,what+' range at the document');
  range.selectNodeContents(d.documentElement);same(inside(range.createContextualFragment(M)),quirks,what+' range at the root');
  range.selectNodeContents(d.body);same(inside(range.createContextualFragment(M)),quirks,what+' range');
}
entries(document,PAGE,'page');entries(html(Q),true,'quirks');entries(html(S),false,'no quirks');entries(html(Q).cloneNode(true),true,'copy');
entries(I.createHTMLDocument(''),false,'factory');
var moved=html(Q).createElement('div');document.adoptNode(moved);moved.innerHTML=M;same(inside(moved),PAGE,'adopted');
var copied=document.importNode(html(Q).createElement('template'),true);copied.innerHTML=M;same(inside(copied.content),PAGE,'imported');
"#;
    for (markup, quirks) in [("<body></body>", true), ("<!doctype html><body></body>", false)] {
        utf8(markup, &format!("var PAGE={quirks};{script}"));
    }
}

#[test]
fn a_template_in_a_form_can_hold_forms_and_a_plain_element_cannot() {
    utf8("<!doctype html><body><form><template id=t></template><div id=d></div></form>", r#"
var t=document.getElementById('t'),d=document.getElementById('d');
t.innerHTML='<form><b>x</b></form>';same(t.content.firstChild.localName,'form','template');
d.innerHTML='<form><b>x</b></form>';same(d.firstChild.localName,'b','element');
"#);
}

#[test]
fn a_document_keeps_its_address_apart_from_its_base_and_from_its_copies() {
    utf8("<!doctype html><head><base href='/first/'></head><p>x", r#"
document.querySelector('base').href='/base/';
var copy=document.cloneNode(true);
same(document.URL,'https://made.test/page?a#b','address');same(document.baseURI,'https://made.test/base/','base');same(copy.baseURI,'https://made.test/base/','base of the copy');
history.pushState(null,'','/next?c#d');
same(document.URL,'https://made.test/next?c#d','after pushState');same(document.documentURI,document.URL,'documentURI');same(document.baseURI,'https://made.test/base/','base stays');
same(copy.URL,'https://made.test/page?a#b','the copy keeps its address');same(html('').URL,'https://made.test/next?c#d','parsed later');
document.querySelector('base').remove();same(document.baseURI,document.URL,'base without the element');same(copy.baseURI,'https://made.test/base/','the copy keeps its base');
copy.querySelector('base').remove();same(copy.baseURI,copy.URL,'the copy without the element');
"#);
}

#[test]
fn nodes_that_change_their_document_leave_its_facts_behind() {
    check("<!doctype html><p id=p><b>x</b></p>", crate::text_codec::Encoding::label("windows-1252").unwrap(), r#"
var d=I.createHTMLDocument('d'),p=document.getElementById('p');
function facts(x){return [x.URL,x.baseURI,x.characterSet,x.readyState,x.compatMode,x.contentType].join(' ');}
var page=facts(document),made=facts(d);
var copy=d.importNode(p,true);same(copy.ownerDocument,d,'imported');same(copy.firstChild.ownerDocument,d,'imported child');same(copy.firstChild.firstChild.ownerDocument,d,'imported text');
same(copy.baseURI,'about:blank','base of the imported');same(p.ownerDocument,document,'source');same(p.parentNode,document.body,'source place');
d.body.appendChild(copy);same(facts(d),made,'after import');same(facts(document),page,'page after import');
var moved=d.adoptNode(p);same(moved,p,'adopted');same(p.firstChild.ownerDocument,d,'adopted child');same(p.baseURI,'about:blank','base of the adopted');same(document.getElementById('p'),null,'left');
same(facts(document),page,'page after adoption');same(facts(d),made,'after adoption');
document.body.appendChild(copy);same(copy.ownerDocument,document,'back');same(copy.baseURI,document.baseURI,'base again');same(facts(d),made,'after the way back');
"#);
}

#[test]
fn a_factory_checks_a_doctype_name_and_the_parser_takes_any() {
    utf8("<!doctype html>", r#"
['a b','a>b','a\0b','a\tb','a\nb'].forEach(function(name){fails('InvalidCharacterError',function(){I.createDocumentType(name,'','');},JSON.stringify(name));});
['','1','a:b:c','<','\ud800'].forEach(function(name){same(I.createDocumentType(name,'p','s').name,name,'factory '+JSON.stringify(name));});
same(html('<!doctype 1:<a>').doctype.name,'1:<a','parser');same(html('<!doctype A\0>').doctype.name,'a\ufffd','parser NUL');
"#);
}
