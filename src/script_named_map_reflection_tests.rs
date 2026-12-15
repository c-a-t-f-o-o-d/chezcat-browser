//! Live native NamedNodeMap named reads and legacy visibility.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target title=old></div><input id=field value=seed></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{s}\n{}",p.report());}
#[test]
fn named_map_reflection_live_identity_duplicate_qualified_names_and_removal(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var n=document.getElementById('target'),m=n.attributes,t=m.getNamedItem('title');
if(m!==n.attributes||m.title!==t||m['id']!==m[0]||m.absent!==undefined||!('title' in m)||'absent' in m)throw 'native read and presence';
n.setAttribute('title','changed');if(m.title!==t||t.value!=='changed')throw 'live same Attr';
n.setAttributeNS('urn:a','p:key','first');n.setAttributeNS('urn:b','p:key','second');var a=m['p:key'],b=m.getNamedItemNS('urn:b','key');
if(a!==m.getNamedItemNS('urn:a','key')||a===b)throw 'first qualified name';
n.removeAttributeNS('urn:a','key');if(m['p:key']!==b||a.ownerElement!==null)throw 'duplicate successor';
n.removeAttribute('title');if(m.title!==undefined||'title' in m||t.ownerElement!==null)throw 'live absence';
n.setAttribute('title','fresh');if(m.title===t||m.title.value!=='fresh')throw 'fresh native identity';
document.body.removeChild(n);if(m.title!==n.getAttributeNode('title'))throw 'detached live map';
"#);}
#[test]
fn named_map_reflection_html_filter_is_distinct_from_method_folding_and_foreign_case(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var h=document.getElementById('target');if(h.attributes.TITLE!==undefined||'TITLE' in h.attributes||h.attributes.getNamedItem('TITLE')!==h.attributes.title)throw 'supported names versus method folding';
var xml=document.implementation.createDocument('urn:element','e:Root'),owner=document.implementation.createHTMLDocument('owner'),svg=xml.createElementNS('http://www.w3.org/2000/svg','rect');
for(var n of [h,owner.createElement('div'),xml.documentElement,svg]){n.setAttributeNS('urn:n','p:Case','upper');var a=n.getAttributeNodeNS('urn:n','Case'),html=n.namespaceURI==='http://www.w3.org/1999/xhtml';if(html){if(n.attributes['p:Case']!==undefined||'p:Case' in n.attributes)throw 'HTML exclusion:'+n.ownerDocument.contentType+':main='+(n===h)+':'+n.tagName+':read='+(n.attributes['p:Case']!==undefined)+':has='+('p:Case' in n.attributes);}else{if(n.attributes['p:Case']!==a||!('p:Case' in n.attributes)||n.attributes['p:case']!==undefined)throw 'foreign exact case';}}
"#);}
#[test]
fn named_map_reflection_raw_names_and_numeric_priority_preserve_exact_native_keys(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var n=document.getElementById('target'),m=n.attributes,raw='p:\ud800',other='p:\udfff';n.setAttributeNS('urn:raw',raw,'exact');n.setAttributeNS('urn:other',other,'other');
if(m[raw]!==n.getAttributeNodeNS('urn:raw','\ud800')||m[other]!==n.getAttributeNodeNS('urn:other','\udfff')||m[raw]===m[other]||!(raw in m)||'p:\ufffd' in m)throw 'raw property identity';
var holder=document.createElement('div');holder.innerHTML='<span 00=zeroes 99=named></span>';var e=holder.firstElementChild,mm=e.attributes,a=mm.getNamedItem('00'),z=mm.getNamedItem('99');
if(mm['00']!==a||mm[0]!==a||mm[99]!==undefined||z.value!=='named'||'99' in mm)throw 'canonical index priority';
"#);}
#[test]
fn named_map_reflection_real_prototype_and_own_shadows_preserve_receiver_without_presence_getters(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var n=document.getElementById('target'),m=n.attributes,a=m.title,calls=0;
Object.defineProperty(NamedNodeMap.prototype,'title',{configurable:true,get:function(){calls++;if(this!==m)throw 'receiver';return 41;}});
if(!('title' in m)||calls!==0||Object.hasOwn(m,'title')||calls!==0||m.title!==41||calls!==1)throw 'real prototype visibility';
delete NamedNodeMap.prototype.title;if(m.title!==a||!Object.hasOwn(m,'title'))throw 'native name restored';
Object.defineProperty(m,'localProbe',{value:17,writable:true,configurable:true});if(m.localProbe!==17||!Object.hasOwn(m,'localProbe'))throw 'ordinary own shadow';
Object.defineProperty(Object.prototype,'title',{value:73,configurable:true});if(m.title!==73||Object.hasOwn(m,'title'))throw 'Object prototype precedence';delete Object.prototype.title;
if(m.title!==a||typeof m.item!=='function'||m.constructor!==NamedNodeMap)throw 'native method ancestry';
"#);}
#[test]
fn named_map_reflection_named_descriptor_is_readonly_nonenumerable_and_not_deletable(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var n=document.getElementById('target'),m=n.attributes,a=m.title,d=Object.getOwnPropertyDescriptor(m,'title');
if(d.value!==a||d.writable||d.enumerable||!d.configurable||!Object.hasOwn(m,'title')||m.propertyIsEnumerable('title'))throw 'native descriptor';
m.title=19;if(Reflect.defineProperty(m,'title',{value:19})||delete m.title||m.title!==a||n.title!=='old')throw 'readonly and deletion';
var caught=false;try{(function(){'use strict';m.title=19;})();}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'strict readonly';
if(Object.getOwnPropertyDescriptor(m,'absent')!==undefined||Object.hasOwn(m,'length'))throw 'missing and inherited';
"#);}
#[test]
fn named_map_reflection_presence_is_lazy_and_copy_refusal_keeps_native_storage_atomic(){
 let(mut d,mut f,mut p)=fixture();let node=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let map=script_named_map::handle(node_handle(node));
 let before=(b.state.attributes.len(),b.state.attached_attributes.len(),b.state.retained,b.state.dom_commits);let copies=b.state.copy_work;let limit=b.state.retained_limit;b.state.copy_work=0;b.state.retained_limit=b.state.retained;
 assert!(b.named_map_has(map,"title").unwrap());assert!(!b.named_map_has(map,"TITLE").unwrap());assert!(!b.named_map_has(map,"missing").unwrap());assert_eq!((b.state.attributes.len(),b.state.attached_attributes.len(),b.state.retained,b.state.dom_commits),before);
 assert!(b.named_map_get(map,"title").is_err());assert_eq!((b.state.attributes.len(),b.state.attached_attributes.len(),b.state.retained,b.state.dom_commits),before);
 b.state.copy_work=copies;b.state.retained_limit=limit;assert!(matches!(b.named_map_get(map,"title").unwrap(),Value::Host(_)));assert!(b.named_map_own_data(map,"title").unwrap_err().contains("legacy property path"));assert!(b.own_keys(map).unwrap_err().contains("enumeration"));assert_eq!(b.state.dom_commits,before.3);
 assert!(b.named_map_get(0xc200_0000,"title").is_err());
}
#[test]
fn named_map_reflection_in_does_not_materialize_attrs_and_reads_do_not_emit_mutations(){
 let(mut d,mut f,mut p)=fixture();let before=p.state.attributes.len();run(&mut d,&mut f,&mut p,"var n=document.getElementById('target'),m=n.attributes; if(!('title' in m)||'absent' in m)throw 'presence';");assert_eq!(p.state.attributes.len(),before);
 let commits=p.state.dom_commits;run(&mut d,&mut f,&mut p,"var watch=new MutationObserver(function(){});watch.observe(n,{attributes:true});var alias=m.title;if(alias!==n.getAttributeNode('title')||watch.takeRecords().length!==0)throw 'read side effects';");assert_eq!(p.state.dom_commits,commits);
}

#[test]
fn named_map_reflection_reflect_set_remains_an_explicit_native_residual(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var n=document.getElementById('target'),m=n.attributes;");let before=(p.state.dom_commits,d.attr((0..d.nodes.len()).find(|&i|d.attr(i,"id")==Some("target")).unwrap(),"title").unwrap().to_string());
 assert_eq!(p.console_eval(&mut d,&mut f,"Reflect.set(m,'title',19);").errors,1);assert!(p.report().contains("Reflect.set on a native target is not implemented"));assert_eq!(p.state.dom_commits,before.0);run(&mut d,&mut f,&mut p,"if(n.title!=='old'||m.title!==n.getAttributeNode('title'))throw 'unsupported write changed data';");
}
