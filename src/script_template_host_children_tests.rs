//! Template hosts keep ordinary children apart from their inert contents.
//! https://html.spec.whatwg.org/multipage/scripting.html#the-template-element
use super::*;

const SOURCE: &str = "<!doctype html><html><head><title>Hosts</title></head><body>\
<div id=mount></div>\
<template id=parsed data-kind=parsed><p id=inside class=item>Parsed <b>contents</b></p><template id=nested><i>Deep</i></template></template>\
<p id=after class=item>After</p></body></html>";

const CHECK: &str = "var NS='http://www.w3.org/1999/xhtml';\
function check(value,name){if(!value)throw new Error('failed: '+name);}\
function same(actual,expected,name){if(actual!==expected)throw new Error('failed: '+name+' expected '+String(expected)+' got '+String(actual));}\
function fails(action,type,name){var caught=null;try{action();}catch(error){caught=error;}\
if(!caught)throw new Error('no exception: '+name);if(caught.name!==type)throw new Error('failed: '+name+' threw '+caught.name+' '+caught.message);}";

fn fixture() -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(SOURCE);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_location(&crate::navigation::address("https://template-hosts.test/", &crate::navigation::Location::home()).unwrap());
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    (doc, forms, page)
}

fn run(source: &str) {
    let (mut doc, mut forms, mut page) = fixture();
    run_in(&mut doc, &mut forms, &mut page, source);
}

fn run_in(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    let source = format!("(function(){{{CHECK}{source}}})();");
    assert_eq!(page.console_eval(doc, forms, &source).errors, 0, "{source}\n{}", page.report());
}

#[test]
fn template_host_children_owner_is_one_inert_document_per_source() {
    run("var sources=[document,document.implementation.createHTMLDocument('a'),document.implementation.createHTMLDocument('b'),\
document.implementation.createDocument(null,''),document.implementation.createDocument(null,'')],owners=[];\
for(var i=0;i<sources.length;i++){var source=sources[i],first=source.createElementNS(NS,'template'),second=source.createElementNS(NS,'template');\
var owner=first.content.ownerDocument;check(first.content!==second.content,'distinct fragments '+i);\
same(second.content.ownerDocument,owner,'owner reuse '+i);check(owner!==source,'owner is not the source '+i);\
check(owner instanceof Document,'Document interface '+i);check(!(owner instanceof XMLDocument),'generic interface '+i);\
same(owner.contentType,'application/xml','content type '+i);same(owner.URL,'about:blank','URL '+i);same(owner.defaultView,null,'no browsing context '+i);\
same(owner.childNodes.length,0,'owner starts empty '+i);for(var j=0;j<owners.length;j++)check(owners[j]!==owner,'separate owners '+i+' '+j);owners.push(owner);}\
same(document.createElement('template').content.ownerDocument,owners[0],'later template reuses the owner');\
same(document.getElementById('parsed').content.ownerDocument,owners[0],'parsed template shares the owner');");
}

#[test]
fn template_host_children_nested_factories_reuse_the_algorithm_owner() {
    run("var hosts=[document.createElement('template'),document.implementation.createDocument(null,'').createElementNS(NS,'template')];\
for(var i=0;i<hosts.length;i++){var owner=hosts[i].content.ownerDocument,parent=hosts[i],seen=[hosts[i].content];\
for(var depth=0;depth<3;depth++){var next=owner.createElementNS(NS,'template'),sibling=owner.createElementNS(NS,'template');\
parent.content.appendChild(next);parent.content.appendChild(sibling);\
for(var item of [next,sibling]){same(item.ownerDocument,owner,'nested host owner');same(item.content.ownerDocument,owner,'nested content owner '+i+' '+depth);\
check(seen.indexOf(item.content)<0,'distinct nested content');seen.push(item.content);same(item.content,item.content,'stable nested content');}\
parent=next;}same(seen.length,7,'all fragments');}");
}

#[test]
fn template_host_children_owner_kind_controls_factories_not_the_mime_type() {
    run("var html=document.createElement('template').content.ownerDocument,xml=document.implementation.createDocument(null,'').createElementNS(NS,'template').content.ownerDocument;\
same(html.contentType,xml.contentType,'equal content types');\
same(html.createElement('MiXeD').localName,'mixed','HTML element case');same(html.createElement('MiXeD').namespaceURI,NS,'HTML element namespace');\
same(xml.createElement('MiXeD').localName,'MiXeD','XML element case');same(xml.createElement('MiXeD').namespaceURI,null,'XML element namespace');\
same(html.createAttribute('MiXeD').name,'mixed','HTML attribute case');same(xml.createAttribute('MiXeD').name,'MiXeD','XML attribute case');\
same(html.createElementNS(NS,'div').tagName,'DIV','HTML tagName');same(xml.createElementNS(NS,'div').tagName,'div','XML tagName');\
same(xml.createCDATASection('x').nodeType,4,'XML CDATA');fails(function(){html.createCDATASection('x');},'NotSupportedError','HTML CDATA');\
var copy=xml.createElementNS(NS,'template').cloneNode(true);same(copy.content.ownerDocument,xml,'kind through a copy');\
same(copy.content.ownerDocument.createElement('MiXeD').localName,'MiXeD','copied kind');");
}

#[test]
fn template_host_children_created_host_accepts_ordinary_children() {
    run("var host=document.createElement('template'),content=host.content,list=host.childNodes,elements=host.children;\
host.innerHTML='<u>inside</u>';var inner=content.firstChild,child=document.createElement('span'),text=document.createTextNode('tail');\
child.textContent='ordinary';same(host.hasChildNodes(),false,'initially empty');same(host.appendChild(child),child,'append result');host.appendChild(text);\
same(list.length,2,'live childNodes');same(list[0],child,'first list item');same(elements.length,1,'live children');same(host.childNodes,list,'stable list');\
same(host.hasChildNodes(),true,'hasChildNodes');same(host.firstChild,child,'firstChild');same(host.lastChild,text,'lastChild');\
same(host.firstElementChild,child,'firstElementChild');same(host.childElementCount,1,'childElementCount');\
same(child.parentNode,host,'parentNode');same(child.parentElement,host,'parentElement');same(child.ownerDocument,document,'ordinary owner');\
same(child.nextSibling,text,'nextSibling');same(text.previousSibling,child,'previousSibling');\
same(host.textContent,'ordinarytail','ordinary text');same(host.innerHTML,'<u>inside</u>','innerHTML reads contents');\
same(host.outerHTML,'<template><u>inside</u></template>','serialization uses contents');\
same(host.content,content,'stable content');same(content.childNodes.length,1,'separate contents');same(content.firstChild,inner,'content child');\
same(content.parentNode,null,'content parent');same(inner.parentNode,content,'content child parent');\
same(content.contains(child),false,'content does not contain host children');same(host.contains(child),true,'host contains children');same(host.contains(inner),false,'host does not contain contents');\
same(host.querySelector('span'),child,'host query');same(host.querySelector('u'),null,'host query skips contents');same(content.querySelector('span'),null,'content query');\
same(child.getRootNode(),host,'root');same(inner.getRootNode(),content,'content root');");
}

#[test]
fn template_host_children_parsed_host_separates_its_contents() {
    run("var host=document.getElementById('parsed'),list=host.childNodes;same(list.length,0,'no ordinary children');same(host.hasChildNodes(),false,'no child nodes');\
var child=document.createElement('em');child.id='ordinary';child.className='item';child.textContent='Ordinary';host.appendChild(child);\
var content=host.content,inside=content.firstChild;same(list.length,1,'live list');same(list[0],child,'ordinary child');same(host.firstChild,child,'firstChild');\
same(content.childNodes.length,2,'contents kept');same(inside.id,'inside','content child');same(inside.textContent,'Parsed contents','content text');\
same(content.lastChild.id,'nested','nested host');same(content.lastChild.childNodes.length,0,'nested host children');same(content.lastChild.content.firstChild.textContent,'Deep','nested contents');\
same(document.getElementById('ordinary'),child,'ordinary child is in the document');same(document.getElementById('inside'),null,'contents are not in the document');\
same(child.isConnected,true,'connected child');same(inside.isConnected,false,'disconnected contents');\
same(document.querySelectorAll('.item').length,2,'document query');same(document.querySelectorAll('.item')[0],child,'document order');\
same(document.querySelector('template > em'),child,'child combinator');same(document.getElementsByClassName('item').length,2,'live class collection');\
same(document.getElementsByTagName('em')[0],child,'live tag collection');same(document.getElementsByTagName('b').length,0,'contents stay out of collections');\
same(child.closest('template'),host,'closest');same(child.matches('#parsed > :only-child'),true,'structural selector');\
same(host.textContent,'Ordinary','host text');check(host.innerHTML.indexOf('Parsed <b>contents</b>')>0,'innerHTML');check(document.body.innerHTML.indexOf('Ordinary')<0,'ordinary children are not serialized');\
check(document.body.textContent.indexOf('Ordinary')>=0,'body text includes ordinary children');check(document.body.textContent.indexOf('Parsed')<0,'body text excludes contents');");
}

#[test]
fn template_host_children_every_mutation_entry_keeps_both_trees() {
    run("for(var host of [document.createElement('template'),document.getElementById('parsed'),document.implementation.createHTMLDocument('x').createElement('template')]){\
var doc=host.ownerDocument,held=host.content,count=held.childNodes.length,make=function(name){return doc.createElement(name);},names=function(){var out='';for(var node of host.childNodes)out+=node.nodeType===1?node.localName+' ':'# ';return out;};\
var a=make('a'),b=make('b'),c=make('i'),d=make('s');host.appendChild(b);host.insertBefore(a,b);same(names(),'a b ','insertBefore');\
host.replaceChild(c,b);same(names(),'a i ','replaceChild');same(b.parentNode,null,'replaced child');host.removeChild(a);same(names(),'i ','removeChild');\
host.append(d,'text');same(names(),'i s # ','append');host.prepend(b);same(names(),'b i s # ','prepend');c.remove();same(names(),'b s # ','remove');\
d.before(a);d.after(c);same(names(),'b a s i # ','before and after');b.replaceWith(d);same(names(),'s a i # ','replaceWith');\
var fragment=doc.createDocumentFragment();fragment.appendChild(make('u'));fragment.appendChild(make('q'));host.appendChild(fragment);same(names(),'s a i # u q ','fragment');\
same(fragment.childNodes.length,0,'fragment emptied');fails(function(){host.removeChild(b);},'NotFoundError','foreign child');\
fails(function(){host.insertBefore(make('p'),b);},'NotFoundError','foreign reference');fails(function(){host.appendChild(host);},'HierarchyRequestError','self insertion');\
fails(function(){a.appendChild(host);},'HierarchyRequestError','ancestor insertion');same(names(),'s a i # u q ','refusals change nothing');\
host.replaceChildren(a);same(names(),'a ','replaceChildren');host.textContent='plain';same(names(),'# ','textContent');same(host.firstChild.data,'plain','replacement text');\
host.textContent='';same(host.hasChildNodes(),false,'cleared');same(host.content,held,'content identity');same(held.childNodes.length,count,'content children');}");
}

#[test]
fn template_host_children_mutation_records_and_ranges_use_the_host() {
    run("var host=document.getElementById('parsed'),child=document.createElement('em'),observer=new MutationObserver(function(){});observer.observe(document.body,{childList:true,subtree:true});\
host.appendChild(child);var records=observer.takeRecords();same(records.length,1,'one record');same(records[0].target,host,'host target');same(records[0].addedNodes[0],child,'added child');same(records[0].previousSibling,null,'no parked sibling');\
host.content.appendChild(host.content.ownerDocument.createElement('u'));same(observer.takeRecords().length,0,'contents are outside the observed tree');\
var range=document.createRange();range.selectNodeContents(host);same(range.startOffset,0,'range start');same(range.endOffset,1,'range end');\
host.removeChild(child);same(range.endOffset,0,'live range');records=observer.takeRecords();same(records.length,1,'removal record');same(records[0].removedNodes[0],child,'removed child');");
}

#[test]
fn template_host_children_native_content_ignores_author_properties() {
    run("for(var host of [document.createElement('template'),document.getElementById('parsed')]){if(!host.content.firstChild)host.innerHTML='<p id=inside>Parsed</p>';\
var held=host.content,child=document.createElement('span'),reads=0;child.textContent='ordinary';host.appendChild(child);\
Object.defineProperty(host,'content',{configurable:true,get:function(){reads++;throw new Error('author content');}});\
var deep=host.cloneNode(true),shallow=host.cloneNode(false),imported=document.importNode(host,true);\
for(var copy of [deep,imported]){same(copy.childNodes.length,1,'cloned ordinary children');same(copy.firstChild.textContent,'ordinary','cloned ordinary text');check(copy.firstChild!==child,'new child');\
same(copy.content.childNodes.length,held.childNodes.length,'cloned contents');same(copy.content.firstChild.id,'inside','cloned content child');check(copy.content!==held,'new contents');same(copy.content.ownerDocument,held.ownerDocument,'shared owner');}\
same(shallow.childNodes.length,0,'shallow children');same(shallow.content.childNodes.length,0,'shallow contents');\
deep.firstChild.textContent='changed';deep.content.firstChild.textContent='changed';same(child.textContent,'ordinary','source child');same(held.firstChild.textContent.indexOf('Parsed'),0,'source contents');\
var target=document.implementation.createHTMLDocument('target');same(target.adoptNode(host),host,'adopted host');same(host.firstChild,child,'adopted child');\
same(child.ownerDocument,target,'adopted child owner');same(held.firstChild.id,'inside','native contents survive');check(held.ownerDocument!==target,'content owner stays inert');same(reads,0,'author getter unused');\
delete host.content;same(host.content,held,'same contents');host.removeChild(child);}");
}

#[test]
fn template_host_children_adoption_moves_contents_to_the_new_owner_in_place() {
    run("var host=document.createElement('template');host.innerHTML='<p data-x=v>Text</p><template><i>Deep</i></template>';\
var content=host.content,p=content.firstChild,attr=p.getAttributeNode('data-x'),text=p.firstChild,nested=content.lastChild,deep=nested.content,leaf=deep.firstChild;\
var ordinary=document.createElement('span');host.appendChild(ordinary);var first=content.ownerDocument;\
var xml=document.implementation.createDocument(null,''),probe=xml.createElementNS(NS,'template').content.ownerDocument;\
var saved=[content,p,text,nested,deep,leaf,leaf.firstChild];\
var owned=function(owner,name){for(var i=0;i<saved.length;i++)same(saved[i].ownerDocument,owner,name+' '+i);same(attr.ownerDocument,owner,name+' attribute');};\
var intact=function(name){same(host.content,content,name+' content');same(content.firstChild,p,name+' child');same(p.firstChild,text,name+' text');same(p.getAttributeNode('data-x'),attr,name+' attribute');\
same(attr.ownerElement,p,name+' ownerElement');same(content.lastChild,nested,name+' nested');same(nested.content,deep,name+' nested content');same(deep.firstChild,leaf,name+' leaf');same(content.parentNode,null,name+' parent');same(host.firstChild,ordinary,name+' ordinary');};\
owned(first,'before');same(xml.adoptNode(host),host,'XML adoption');same(host.ownerDocument,xml,'host owner');same(ordinary.ownerDocument,xml,'ordinary owner');owned(probe,'XML');intact('XML');\
same(content.ownerDocument.createElement('MiXeD').localName,'MiXeD','XML kind');\
same(first.adoptNode(host),host,'template owner adoption');same(host.ownerDocument,first,'algorithm-created owner');owned(first,'reused owner');intact('reused owner');\
same(content.ownerDocument.createElement('MiXeD').localName,'mixed','HTML kind');\
same(document.adoptNode(host),host,'return');same(host.ownerDocument,document,'returned owner');owned(first,'returned');intact('returned');\
document.getElementById('mount').appendChild(host);same(host.isConnected,true,'reconnected');owned(first,'connected');same(host.firstChild,ordinary,'connected ordinary child');same(ordinary.isConnected,true,'connected child');");
}

#[test]
fn template_host_children_parsed_host_adoption_removes_it_from_the_document() {
    run("var host=document.getElementById('parsed'),after=document.getElementById('after'),target=document.implementation.createHTMLDocument('target');\
var observer=new MutationObserver(function(){});observer.observe(document.body,{childList:true});same(target.adoptNode(host),host,'same host');\
same(host.parentNode,null,'removed');same(document.getElementById('parsed'),null,'no longer connected');same(observer.takeRecords().length,1,'source removal record');\
same(host.ownerDocument,target,'owner');same(host.getAttribute('data-kind'),'parsed','attributes');same(host.content.childNodes.length,2,'contents');\
var owner=host.content.ownerDocument;same(target.createElement('template').content.ownerDocument,owner,'associated owner');same(host.content.lastChild.content.ownerDocument,owner,'nested owner');\
target.body.appendChild(host);same(target.querySelector('#parsed'),host,'inserted');same(target.querySelector('#inside'),null,'contents stay inert');same(after.isConnected,true,'sibling kept');");
}

#[test]
fn template_host_children_equality_and_normalization_follow_ordinary_children() {
    run("for(var host of [document.createElement('template'),document.implementation.createHTMLDocument('x').createElement('template')]){var doc=host.ownerDocument,other=host.cloneNode(true);\
host.innerHTML='<b>one</b>';same(host.isEqualNode(other),true,'contents do not take part in equality');host.appendChild(doc.createTextNode('a'));same(host.isEqualNode(other),false,'ordinary children do');\
other.appendChild(doc.createTextNode('a'));same(host.isEqualNode(other),true,'equal children');host.appendChild(doc.createTextNode('b'));host.normalize();same(host.childNodes.length,1,'normalized');same(host.firstChild.data,'ab','joined');\
same(host.children.length,0,'no element children');host.appendChild(doc.createElement('i'));same(host.children.length,1,'element child');same(host.lastElementChild.localName,'i','lastElementChild');\
same(host.compareDocumentPosition(host.lastChild)&16,16,'contained position');}");
}

#[test]
fn template_host_children_resource_refusal_changes_nothing_and_recovers() {
    let (mut doc, mut forms, mut page) = fixture();
    run_in(&mut doc, &mut forms, &mut page, "window.host=document.getElementById('parsed');window.child=document.createElement('em');");
    let host = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("parsed")).unwrap();
    let child = doc.nodes.len() - 1;
    let limits = (page.state.retained_limit, page.state.copy_work);
    for storage in [true, false] {
        let commits = page.state.dom_commits;
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        if storage { bridge.state.retained_limit = bridge.state.retained; } else { bridge.state.copy_work = 0; }
        assert!(bridge.call(node_handle(host), "appendChild", &[Value::Host(node_handle(child))]).is_err());
        assert_eq!(bridge.state.dom_commits, commits);
        (bridge.state.retained_limit, bridge.state.copy_work) = limits;
        run_in(&mut doc, &mut forms, &mut page, "same(host.childNodes.length,0,'no partial child');same(child.parentNode,null,'detached child');same(host.content.childNodes.length,2,'contents kept');same(host.content.firstChild.id,'inside','content child');");
    }
    run_in(&mut doc, &mut forms, &mut page, "host.appendChild(child);same(host.firstChild,child,'recovered');same(host.content.childNodes.length,2,'contents after recovery');");
}

#[test]
fn template_host_children_whole_subtrees_carry_both_trees() {
    run("var box=document.createElement('section');made=document.createElement('template'),p=document.createElement('p');made.innerHTML='<b>made</b>';p.textContent='text';box.append(made,p);\
var mount=document.getElementById('mount'),host=document.getElementById('parsed'),note=document.createElement('em');note.id='note';note.textContent='note';\
mount.appendChild(box);made.appendChild(note);var inner=document.createElement('template');inner.innerHTML='<i>inner</i>';inner.appendChild(document.createElement('s'));made.appendChild(inner);\
box.appendChild(host);same(host.content.childNodes.length,2,'moved parsed contents');same(document.getElementById('parsed'),host,'moved parsed host');\
var copy=box.cloneNode(true);same(copy.childNodes.length,3,'copied siblings');same(copy.firstChild.firstChild.textContent,'note','copied ordinary child');\
same(copy.firstChild.content.firstChild.textContent,'made','copied contents');same(copy.firstChild.lastChild.content.firstChild.textContent,'inner','copied nested contents');\
same(copy.firstChild.lastChild.childNodes.length,1,'copied nested ordinary child');same(copy.lastChild.childNodes.length,0,'copied parsed host stays empty');same(copy.lastChild.content.firstChild.id,'inside','copied parsed contents');\
same(copy.isEqualNode(box),true,'equal copies');same(box.querySelectorAll('s').length,1,'nested host child');same(box.querySelectorAll('i,b').length,0,'contents stay out of queries');\
same(document.getElementById('note'),note,'indexed id');mount.removeChild(box);same(document.getElementById('note'),null,'removed with its host');same(note.isConnected,false,'disconnected');\
box.textContent='';same(host.parentNode,null,'cleared host');same(host.content.firstChild.id,'inside','cleared contents');mount.innerHTML='';mount.appendChild(host);same(host.isConnected,true,'returned');\
var range=document.createRange();range.selectNode(host);var held=range.cloneContents().firstChild;same(held.content.firstChild.id,'inside','range contents');host.appendChild(note);\
held=range.cloneContents().firstChild;same(held.firstChild.textContent,'note','range ordinary child');same(held.content.childNodes.length,2,'range contents beside children');same(range.toString(),'note','range text');");
}

#[test]
fn template_host_children_reach_live_document_consumers() {
    run("var host=document.getElementById('parsed'),details=document.createElement('details');details.setAttribute('name','group');details.open=true;host.appendChild(details);var other=document.createElement('details');other.setAttribute('name','group');other.open=true;\
document.body.appendChild(other);same(other.open,false,'group includes the host child');var named=document.createElement('a');named.setAttribute('name','mark');host.appendChild(named);same(document.getElementsByName('mark')[0],named,'name lookup');\
var inert=document.implementation.createHTMLDocument('x'),parent=inert.createElement('template'),label=inert.createElement('label'),field=inert.createElement('output');inert.body.appendChild(parent);parent.appendChild(label);label.appendChild(field);\
same(label.control,field,'label inside an inert host');same(inert.getElementsByTagName('output')[0],field,'inert collection');same(inert.querySelector('template > label'),label,'inert selector');\
var reads=0,child=document.createElement('p');for(var kind of ['childNodes','children','parentNode'])Object.defineProperty(host,kind,{configurable:true,get:function(){reads++;return null;}});host.appendChild(child);same(child.parentNode,host,'native parent');same(reads,0,'author readers unused');");
}
