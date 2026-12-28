//! The members of base elements, in the page and in documents that scripts hold.
use super::*;

const PAGE: &str = "<!doctype html><html><head><base id=one href=one/ target=side><base id=two href='two.html#part'><base id=none target=_top></head><body><a id=link href=x.html>x</a></body></html>";

fn page(markup: &str, address: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse_loaded_document_with_scripting(markup, true, &|| Ok(())).unwrap();
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    let own = crate::navigation::address(address, &crate::navigation::Location::home()).unwrap();
    page.set_location(&own);
    page.set_resource_base(&own);
    page.set_history_context(crate::session_history::Data::Null, true, 1);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    (doc, forms, page)
}

fn run(source: &str) {
    let (mut doc, mut forms, mut page) = page(PAGE, "https://site.test/dir/page.html?q#top");
    let source = format!("function is(a,b,what){{if(a!==b)throw what+': '+a+' instead of '+b}}function by(id){{return document.getElementById(id)}}{source}");
    let outcome = page.console_eval(&mut doc, &mut forms, &source);
    assert_eq!(outcome.errors, 0, "{source}\n{}", page.report());
}

#[test]
fn both_members_stand_on_the_prototype() {
    run(r#"
var proto=HTMLBaseElement.prototype;is(Object.getPrototypeOf(by('one')),proto,'prototype');is(Object.getPrototypeOf(proto),HTMLElement.prototype,'parent');
['href','target'].forEach(function(name){
  var own=Object.getOwnPropertyDescriptor(proto,name);is(typeof own.get+typeof own.set+own.enumerable+own.configurable,'functionfunctiontruetrue',name);
  is(name in by('one'),true,'in');is(Object.keys(by('one')).length,0,'own keys');
  [document.createElement('a'),{},null,proto].forEach(function(other,at){var told=0,kind='';try{own.set.call(other,{toString:function(){told++;return 'x'}})}catch(error){kind=error.name}is(kind+told,'TypeError0',name+' set '+at);
    kind='';try{own.get.call(other)}catch(error){kind=error.name}is(kind,'TypeError',name+' get '+at)});
});
"#);
}

#[test]
fn href_starts_from_the_page_and_not_from_a_base_element() {
    run(r#"
is([by('one').href,by('two').href,by('none').href].join(),'https://site.test/dir/one/,https://site.test/dir/two.html#part,https://site.test/dir/page.html?q','markup');
is([by('one').target,by('two').target,by('none').target].join(),'side,,_top','target');
var own=document.createElement('base');is(own.href+' '+own.getAttribute('href')+own.target,'https://site.test/dir/page.html?q null','created');
var cases=[['a','https://site.test/dir/a'],['/a b?c d','https://site.test/a%20b?c%20d'],['//other.test','https://other.test/'],[' HTTP://Other.Test:80/x/../y ','http://other.test/y'],['','https://site.test/dir/page.html?q'],
  ['#x','https://site.test/dir/page.html?q#x'],['?z','https://site.test/dir/page.html?z'],['http://[','http://['],['https://a b/','https://a b/'],['data:text/html,x','data:text/html,x'],['JavaScript:1','javascript:1'],['mailto:a','mailto:a']];
cases.forEach(function(one){own.href=one[0];is(own.getAttribute('href'),one[0],'attribute');is(own.href,one[1],'address of '+one[0])});
own.href='a\ud800b';is(own.getAttribute('href'),'a\ufffdb','scalar values');own.target='a\ud800b';is(own.target,'a\ud800b','units');
own.target=null;is(own.getAttribute('target'),'null','null');own.removeAttribute('target');is(own.target,'','removed');
own.setAttributeNS('urn:x','x:href','/no');own.removeAttribute('href');is(own.href,'https://site.test/dir/page.html?q','other namespace');
history.replaceState(null,'','/moved/page');is(by('two').href,'https://site.test/moved/two.html#part','a new address of the page');
"#);
}

#[test]
fn a_new_href_moves_the_base_of_the_page() {
    run(r#"
var link=by('link'),one=by('one'),seen=0,records=new MutationObserver(function(){});records.observe(one,{attributes:true,attributeOldValue:true});
one.href={toString:function(){seen++;return '/new/'}};is(link.href+seen,'https://site.test/new/x.html1','first');
var told=records.takeRecords();is(told.length+told[0].attributeName+told[0].oldValue,'1hrefone/','record');
by('two').href='/second/';is(document.baseURI,'https://site.test/new/','second');
one.target='x';is(link.href,'https://site.test/new/x.html','target');
var own=document.createElement('base');own.href='/created/';is(document.baseURI,'https://site.test/new/','detached');
document.head.prepend(own);is(link.href,'https://site.test/created/x.html','connected');
['data:text/html,x',' da\tta:x','javascript:1','JAVASCRIPT:1','http://['].forEach(function(bad){own.href='/created/';own.href=bad;is(document.baseURI,'https://site.test/dir/page.html?q#top','refused '+bad)});
own.remove();is(link.href,'https://site.test/new/x.html','gone');
"#);
}

#[test]
fn a_policy_refuses_a_base_and_not_its_href() {
    let (mut doc, mut forms, mut page) = page(PAGE, "https://site.test/dir/page.html");
    page.state.dynamic.policy.add_meta("base-uri https://good.test", 1);
    let outcome = page.console_eval(&mut doc, &mut forms, "var own=document.getElementById('one');own.href='https://bad.test/a';if(own.href!=='https://bad.test/a'||document.baseURI!=='https://site.test/dir/page.html')throw own.href+' '+document.baseURI;own.href='https://good.test/a';if(document.baseURI!==own.href)throw document.baseURI");
    assert_eq!(outcome.errors, 0, "{}", page.report());
}

#[test]
fn markup_of_a_script_can_bring_a_base_element() {
    run(r#"
by('one').href='one/'; // The loader names the first base, which this page did not have.
var link=by('link'),box=document.createElement('div');box.innerHTML='<base href=/apart/ target=t>';is(box.firstChild.href+box.firstChild.target,'https://site.test/apart/t','apart');is(link.href,'https://site.test/dir/one/x.html','not in the page');
document.body.innerHTML='<base href=/late/><a id=link href=x.html>x</a>';is(by('link').href,'https://site.test/dir/one/x.html','not the first one');
document.head.innerHTML='<title>t</title><base target=x><base href=/new/><base href=/never/>';is(by('link').href,'https://site.test/new/x.html','head');is(document.head.innerHTML,'<title>t</title><base target="x"><base href="/new/"><base href="/never/">','markup');
document.head.innerHTML='';is(by('link').href,'https://site.test/late/x.html','the one of the body');
document.body.innerHTML='<base href="data:text/html,x"><a id=link href=x.html>x</a>';is(by('link').href,'https://site.test/dir/x.html','refused');
"#);
}

#[test]
fn every_way_of_making_a_base_element_gives_both_members() {
    run(r#"
var html='http://www.w3.org/1999/xhtml',made=[document.createElement('BASE'),document.createElementNS(html,'x:base'),by('two').cloneNode(),document.importNode(new DOMParser().parseFromString('<base href=q>','text/html').head.firstChild,true)];
made.forEach(function(own,at){is(own instanceof HTMLBaseElement,true,'interface '+at);own.href='z';own.target='t';is(own.href+own.target,'https://site.test/dir/zt','members '+at)});
[document.createElementNS('urn:x','base'),document.createElementNS(html,'BASE')].forEach(function(own,at){is(own instanceof HTMLBaseElement,false,'other '+at);is('href' in own,false,'no member '+at)});
var other=document.implementation.createHTMLDocument('x'),own=other.createElement('base');own.href='rel';is(own.href,'rel','no address to start from');own.href='/a:b';is(own.href,'/a:b','a colon later');
own.href='https://far.test/a';is(own.href,'https://far.test/a','absolute');is(other.baseURI,'about:blank','detached');other.head.append(own);is(other.baseURI,'https://far.test/a','other document');own.removeAttribute('href');is(own.href,'','missing');own.href='#x';is(own.href,'about:blank#x','fragment');
own.target='side';is(own.getAttribute('target'),'side','target');
var parsed=new DOMParser().parseFromString('<base href=/p/><base href=q>','text/html');is([].map.call(parsed.querySelectorAll('base'),function(one){return one.href}).join(),'https://site.test/p/,https://site.test/dir/q','parsed');is(parsed.baseURI,'https://site.test/p/','parsed base');
document.adoptNode(own);own.href='back';is(own.href,'https://site.test/dir/back','adopted');
"#);
}

#[test]
fn a_base_element_that_changes_its_document_moves_both_bases() {
    run(r#"
var other=document.implementation.createHTMLDocument('x'),one=by('one'),two=by('two'),link=by('link');
other.adoptNode(one);is(link.href,'https://site.test/dir/x.html','the second element is in charge');is(one.ownerDocument,other,'owner');is(one.href,'one/','nothing to start from');
one.href='https://far.test/a/';other.head.append(one);is(other.baseURI,'https://far.test/a/','the other document');
document.adoptNode(two);is(two.parentNode,null,'taken out');is(link.href,'https://site.test/dir/x.html','without a base element');two.href='/late/';
var copy=document.importNode(one);is(copy.href+(copy===one),'https://far.test/a/false','copy');document.head.append(copy);is(link.href,'https://far.test/a/x.html','copy in the page');
document.head.prepend(two);is(link.href,'https://site.test/late/x.html','back in the page');
document.head.prepend(one);is(link.href,'https://far.test/a/x.html','moved over');is(other.baseURI,'about:blank','left behind');is(one.ownerDocument,document,'owner again');
"#);
}

#[test]
fn a_base_element_of_a_template_counts_only_in_the_page() {
    run(r#"
var link=by('link'),box=document.createElement('template'),own=document.createElement('base');by('one').remove();by('two').remove();
box.content.append(own);own.href='https://far.test/t/';is(own.href,'https://far.test/t/','in the content');is(link.href,'https://site.test/dir/x.html','not in the page');
document.head.append(box.content);is(own.parentNode,document.head,'moved');is(link.href,'https://far.test/t/x.html','from the content');
own.remove();is(link.href,'https://site.test/dir/x.html','taken out');box.content.append(document.importNode(own));is(link.href,'https://site.test/dir/x.html','a copy in the content');
document.head.append(box.content.cloneNode(true));is(link.href,'https://far.test/t/x.html','copy of the content');
"#);
}

#[test]
fn a_page_from_a_file_and_a_reached_limit() {
    let folder = std::env::temp_dir();
    let own = crate::navigation::Location { path: Some(folder.join("page.html")), ..crate::navigation::Location::home() };
    let (mut doc, mut forms, mut page) = page(PAGE, "https://site.test/");
    page.set_location(&own);
    page.set_resource_base(&own);
    let expected = crate::navigation::Location { path: Some(folder.join("one").join("a.html")), ..own.clone() }.display();
    let source = format!("var own=document.createElement('base');own.href='one/a.html';if(own.href!=={expected:?})throw own.href;own.href='https://far.test/a';if(own.href!=='https://far.test/a')throw own.href;own.removeAttribute('href');if(own.href!=={:?})throw own.href", own.display());
    assert_eq!(page.console_eval(&mut doc, &mut forms, &source).errors, 0, "{}", page.report());
    page.state.limits.host.string_bytes = 8;
    let node = doc.first_base().unwrap();
    let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
    let NodeKind::Element { attrs, .. } = &bridge.doc.nodes[node].kind else { unreachable!() };
    let slot = attrs.iter().position(|own| own.name.html_is("target"));
    bridge.doc.nodes.set_attribute(node, slot, crate::html::Attribute { name: crate::html::AttributeName::unqualified("target".into()), value: "123456789".into() });
    assert!(bridge.base_get(node_handle(node), "target").unwrap_err().contains("allowance"));
}
