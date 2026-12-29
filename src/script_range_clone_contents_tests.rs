//! Original Range content-copy witnesses; source trees remain native.
use super::*;
fn fixture()->(Document,Forms,Page){
 let mut d=crate::html::parse_loaded_document("<!doctype html><html><body><div id=root><b id=a>A😀B</b><span id=middle data-note=seed>M<i>I</i></span><em id=z>XY</em></div><input id=neighbor value=seed></body></html>",&||Ok(())).unwrap();
 d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();
 p.set_location(&crate::navigation::address("https://range-copy.test/source",&crate::navigation::Location::home()).unwrap());
 assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
 run(&mut d,&mut f,&mut p,"var root=document.getElementById('root'),a=document.getElementById('a'),middle=document.getElementById('middle'),z=document.getElementById('z');");
 (d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){p.begin_job();p.runtime.execute(s,&mut Bridge{doc:d,forms:f,state:&mut p.state}).unwrap();}
#[test]
fn range_clone_contents_unsupported_producers_preserve_recovery(){
 let(mut d,mut f,mut p)=fixture();p.begin_job();
 run(&mut d,&mut f,&mut p,"var shape=document.createElementNS('http://www.w3.org/2000/svg','g');shape.setAttribute('is','exact');if(shape.getAttribute('is')!=='exact')throw 'plain data';");
 run(&mut d,&mut f,&mut p,"var r=document.createRange();r.selectNode(document.getElementById('neighbor'));");
 p.begin_job();let before=(p.state.retained,p.state.inert_documents.backing_bytes(),d.nodes.len(),p.state.dom_commits);
 let error=p.runtime.execute("r.cloneContents();",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();
 assert!(error.contains("native control state"),"{error}");
 assert_eq!((p.state.retained,p.state.inert_documents.backing_bytes(),d.nodes.len(),p.state.dom_commits),before);
 run(&mut d,&mut f,&mut p,"r.selectNode(middle);if(r.cloneContents().firstChild.textContent!=='MI'||middle.textContent!=='MI')throw 'guard recovery';");
}
#[test]
fn range_clone_contents_collapsed_and_split_surrogate_character_data(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var r=document.createRange(),text=a.firstChild;r.setStart(text,2);r.setEnd(text,3);
var descriptor=Object.getOwnPropertyDescriptor(Range.prototype,'cloneContents'),canonical=descriptor.value;
if(typeof canonical!=='function'||canonical.name!=='cloneContents'||canonical.length!==0||descriptor.get!==undefined||!descriptor.writable||!descriptor.configurable||!descriptor.enumerable||canonical!==r.cloneContents)throw 'canonical deferred data method';
var fragment=r.cloneContents(),clone=fragment.firstChild;
if(fragment.nodeType!==11||fragment.ownerDocument!==document||fragment.parentNode!==null||fragment.childNodes.length!==1||clone===text||clone.parentNode!==fragment||clone.ownerDocument!==document||clone.nodeType!==3||clone.nodeValue.length!==1||clone.nodeValue.charCodeAt(0)!==56832)throw 'exact independent partial CharacterData';
if(r.startContainer!==text||r.startOffset!==2||r.endOffset!==3||text.nodeValue!=='A😀B')throw 'source and range changed';
clone.nodeValue='Changed';if(text.nodeValue!=='A😀B')throw 'data aliases';
r.collapse(true);var empty=r.cloneContents();if(empty===fragment||empty.firstChild!==null||empty.childNodes.length||empty.ownerDocument!==document)throw 'collapsed fragment';
var comment=document.createComment('Q😀Z');root.appendChild(comment);r.setStart(comment,1);r.setEnd(comment,3);
var cc=r.cloneContents().firstChild;if(cc.nodeType!==8||cc.nodeValue!=='😀'||comment.nodeValue!=='Q😀Z')throw 'partial comment kind';
delete Range.prototype.cloneContents;if(r.cloneContents!==undefined||canonical.call(r).firstChild.nodeValue!=='😀')throw 'captured method after deletion';
"#);
}
#[test]
fn range_clone_contents_partial_ancestors_whole_nodes_and_independent_attributes(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var r=document.createRange(),text=a.firstChild,last=z.firstChild,calls=0;middle.secret=99;middle.addEventListener('copy-check',function(){calls++;});
r.setStart(text,1);r.setEnd(last,1);var frag=r.cloneContents(),x=frag.childNodes;
if(x.length!==3||x[0].localName!=='b'||x[0].textContent!=='😀B'||x[1].localName!=='span'||x[1].textContent!=='MI'||x[2].localName!=='em'||x[2].textContent!=='X')throw 'partial ancestor structure and order';
if(x[1]===middle||x[1].secret!==undefined||x[1].firstChild===middle.firstChild||x[1].getAttribute('data-note')!=='seed'||x[1].getAttributeNode('data-note').ownerDocument!==document)throw 'native identity attributes and author properties';
var event=document.createEvent('Event');event.initEvent('copy-check',false,false);x[1].dispatchEvent(event);if(calls)throw 'listener copied';
x[1].setAttribute('data-note','copy');if(middle.getAttribute('data-note')!=='seed'||root.childNodes.length!==3||r.startContainer!==text||r.endContainer!==last||r.startOffset!==1||r.endOffset!==1)throw 'source aliases or boundaries changed';
r.selectNode(middle);var whole=r.cloneContents();if(whole.childNodes.length!==1||whole.firstChild.textContent!=='MI'||whole.firstChild===middle)throw 'whole subtree';
"#);
}
#[test]
fn range_clone_contents_svg_and_template_native_owners_and_inactive_payload(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var svg=document.createElementNS('http://www.w3.org/2000/svg','svg'),g=document.createElementNS('http://www.w3.org/2000/svg','g');g.setAttribute('data-note','exact');svg.appendChild(g);root.appendChild(svg);
var r=document.createRange();r.selectNode(svg);var copy=r.cloneContents().firstChild;
if(copy===svg||copy.namespaceURI!=='http://www.w3.org/2000/svg'||copy.firstChild.namespaceURI!=='http://www.w3.org/2000/svg'||copy.firstChild.getAttribute('data-note')!=='exact'||copy.ownerDocument!==document)throw 'namespace and independent owner';
middle.setAttributeNS('urn:copy','p:note','exact');r.selectNode(middle);var named=r.cloneContents().firstChild;if(named.getAttributeNS('urn:copy','note')!=='exact'||named.getAttributeNodeNS('urn:copy','note').ownerDocument!==document)throw 'arbitrary attribute namespace copy';
var template=document.createElement('template');template.innerHTML='<span>Saved</span><template id=n><b>Nested</b></template>';root.appendChild(template);r.selectNode(template);
var tc=r.cloneContents().firstChild;
if(tc===template||tc.ownerDocument!==document||tc.content===template.content||tc.content.ownerDocument!==template.content.ownerDocument||tc.content.firstChild.textContent!=='Saved'||tc.content.lastChild.content.textContent!=='Nested'||tc.childNodes.length||tc.content.isConnected)throw 'template appropriate owner and content roots';
tc.content.firstChild.textContent='Copy';if(template.content.firstChild.textContent!=='Saved')throw 'template payload aliases';
"#);assert!(!p.has_navigation_request());assert!(p.take_dynamic_scripts().is_empty());assert!(p.take_dynamic_stylesheets().is_empty());
}
#[test]
fn range_clone_contents_hierarchy_errors_preserve_source_and_range(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var r=document.createRange(),doctype=document.doctype,caught=0;r.selectNodeContents(document);
try{r.cloneContents();}catch(e){if(e.name==='HierarchyRequestError')caught++;}
if(r.startContainer!==document||r.startOffset!==0||r.endContainer!==document||doctype.parentNode!==document)throw 'doctype error changed source';
try{r.setStart(doctype,0);}catch(e){if(e.name==='InvalidNodeTypeError')caught++;}
try{r.selectNodeContents(doctype);}catch(e){if(e.name==='InvalidNodeTypeError')caught++;}
try{Range.prototype.cloneContents.call({});}catch(e){if(e instanceof TypeError)caught++;}
if(caught!==4)throw 'range hierarchy and concrete receiver';
r.selectNode(middle);if(r.cloneContents().firstChild.textContent!=='MI')throw 'fresh recovery';
"#);
}

#[test]
fn range_clone_uses_only_the_selected_processing_instruction_attributes() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var pi=document.createProcessingInstruction('go','a="1" b="2"'),range=document.createRange();
if(pi.getAttributeNames().join(',')!=='a,b')throw 'initial';
range.setStart(pi,6);range.setEnd(pi,11);
var copy=range.cloneContents().firstChild;
if(copy===pi||copy.nodeType!==7||copy.target!=='go'||copy.data!=='b="2"')throw 'slice';
if(copy.getAttributeNames().join(',')!=='b'||copy.getAttribute('b')!=='2'||copy.getAttribute('a')!==null)throw 'map';
if(pi.getAttributeNames().join(',')!=='a,b'||pi.getAttribute('b')!=='2')throw 'source';
"#);
}

#[test]
fn range_clone_with_one_boundary_on_the_common_ancestor_keeps_direct_edges() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
for(var left of [true,false]){
    var box=document.createElement('div');box.innerHTML='abc<b>M</b>xyz';
    var range=document.createRange(),middle=box.childNodes[1];
    if(left){range.setStart(box.firstChild,1);range.setEnd(box,2);}
    else{range.setStart(box,1);range.setEnd(box.lastChild,2);}
    var part=range.cloneContents(),edge=left?part.firstChild:part.lastChild,whole=left?part.lastChild:part.firstChild;
    if(part.childNodes.length!==2||edge.nodeType!==3||edge.data!==(left?'bc':'xy'))throw 'edge';
    if(whole.nodeName!=='B'||whole.textContent!=='M'||whole===middle)throw 'middle';
    if(box.textContent!=='abcMxyz')throw 'source';
}
"#);
}

#[test]
fn cloning_an_attributed_element_does_not_notify_source_observers() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var observer=new MutationObserver(function(){}),range=document.createRange();
observer.observe(root,{attributes:true,childList:true,subtree:true});
range.selectNode(middle);
var copy=range.cloneContents().firstChild,attr=copy.getAttributeNode('data-note');
if(observer.takeRecords().length!==0)throw 'clone observed';
if(copy===middle||attr===middle.getAttributeNode('data-note')||attr.ownerDocument!==document||copy.getAttribute('data-note')!=='seed')throw 'attribute';
middle.setAttribute('data-note','changed');
if(observer.takeRecords().length!==1||copy.getAttribute('data-note')!=='seed')throw 'observer control';
"#);
}

#[test]
fn range_clones_keep_template_contents_separate_from_ordinary_children() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var holder=document.createElement('div'),range=document.createRange();
holder.innerHTML='<section data-k="v"><b>normal</b></section><template><i>hidden</i></template>';
range.selectNodeContents(holder);
var copy=range.cloneContents(),plain=copy.firstChild,t=copy.lastChild,original=holder.lastChild;
if(plain.getAttribute('data-k')!=='v'||plain.firstChild.textContent!=='normal'||plain.content!==undefined)throw 'ordinary';
if(original.firstChild!==null||t.firstChild!==null||t.content===original.content||t.content.firstChild.textContent!=='hidden')throw 'template';
if(t.content.ownerDocument!==original.content.ownerDocument||t.content.ownerDocument===document)throw 'owner';
t.content.firstChild.textContent='changed';
if(original.content.firstChild.textContent!=='hidden')throw 'alias';
"#);
}
