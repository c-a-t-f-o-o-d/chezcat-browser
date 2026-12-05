//! Canonical NodeList item bindings and real node reads.
use super::*;

#[test]
fn reflect_own_descriptor_actual_native_collection_flags_keys_and_child_origin(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var expected=document.getElementById('target'),list=document.body.childNodes,children=document.body.children,raw=String.fromCharCode(0xD800);expected.id=raw;var a=Reflect.getOwnPropertyDescriptor(list,'0'),b=Reflect.getOwnPropertyDescriptor(children,'0'),named=Reflect.getOwnPropertyDescriptor(children,raw);
if(a.value!==expected||!a.writable||!a.enumerable||!a.configurable||b.value!==expected||!b.writable||!b.enumerable||!b.configurable||named.value!==expected||!named.writable||named.enumerable||!named.configurable)throw 'native descriptors';
var symbol=Symbol('native'),marker={};children[symbol]=marker;if(Reflect.getOwnPropertyDescriptor(children,symbol).value!==marker||Reflect.getOwnPropertyDescriptor(list,'999')!==undefined)throw 'native symbol and absence';
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var query=frame.contentWindow.Function('list','return Reflect.getOwnPropertyDescriptor(list,"0");');if(query(list).value!==expected)throw 'same origin child';
"#);
 p.set_location(&crate::navigation::address("https://foreign-descriptor.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute("query(list);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
 p.set_location(&crate::navigation::address("https://node-item.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(query(list).value!==expected||Reflect.getOwnPropertyDescriptor(children,raw).value!==expected)throw 'native descriptor recovery';");
}

#[test]
fn reflect_array_construct_actual_native_list_and_child_intrinsic_fallback(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var list=document.body.childNodes,expected=document.getElementById('target'),frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,Other=w.Function('');Other.prototype=17;
var a=Reflect.construct(Array,list,Other);if(!Array.isArray(a)||a[0]!==expected||Object.getPrototypeOf(a)!==w.Array.prototype)throw 'child array fallback';a.length=0;if(a.length||Object.hasOwn(a,'0'))throw 'real array storage';
var query=w.Function('list','Other','return Reflect.construct(Array,list,Other);');if(query(list,Other)[0]!==expected)throw 'child array native list';
"#);
 p.set_location(&crate::navigation::address("https://foreign-array.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute("query(list,Other);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
 p.set_location(&crate::navigation::address("https://node-item.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(query(list,Other)[0]!==expected)throw 'array native recovery';");
}

#[test]
fn reflect_construct_native_list_actual_nodes_child_origin_and_new_target_realm(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var list=document.body.childNodes,expected=document.getElementById('target'),calls=0;function Target(node){calls++;this.node=node;this.observed=new.target;}if(Reflect.construct(Target,list).node!==expected)throw 'native argument identity';
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,query=w.Function('list','Target','return Reflect.construct(Target,list);');if(query(list,Target).node!==expected)throw 'child native argument identity';var Other=w.Function('');Other.prototype=17;var made=Reflect.construct(Target,[],Other);if(made.observed!==Other||Object.getPrototypeOf(made)!==w.Object.prototype)throw 'newTarget realm fallback';
"#);
 p.set_location(&crate::navigation::address("https://foreign-node-list.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute("query(list,Target);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
 p.set_location(&crate::navigation::address("https://node-item.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(query(list,Target).node!==expected)throw 'native construction recovery';");
}

#[test]
fn reflect_apply_native_list_actual_nodes_and_child_origin(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var list=document.body.childNodes,expected=document.getElementById('target'),first=function(node){return node;};if(Reflect.apply(first,null,list)!==expected)throw 'native argument identity';
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,query=w.Function('list','first','return Reflect.apply(first,null,list);');if(query(list,first)!==expected)throw 'child native argument identity';
"#);
 p.set_location(&crate::navigation::address("https://foreign-node-list.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute("query(list,first);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
 p.set_location(&crate::navigation::address("https://node-item.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(query(list,first)!==expected)throw 'native apply recovery';");
}

#[test]
fn reflect_deletion_native_legacy_false_dataset_record_and_actual_child_origin(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
'use strict';var list=document.body.childNodes,collection=document.body.children,node=document.getElementById('target'),data=node.dataset,raw='raw\ud800Name';
if(Reflect.deleteProperty(list,0)!==false||Reflect.deleteProperty(collection,'target')!==false||Reflect.deleteProperty(list,99)!==true)throw 'legacy native boolean';list.author=17;if(!Reflect.deleteProperty(list,'author')||Object.hasOwn(list,'author'))throw 'native shadow';
data[raw]='native\udfff';var watch=new MutationObserver(function(){});watch.observe(node,{attributes:true,attributeOldValue:true});if(!Reflect.deleteProperty(data,raw)||Object.hasOwn(data,raw))throw 'native attribute deletion';var records=watch.takeRecords();if(records.length!==1||records[0].target!==node||records[0].attributeName!=='data-raw\ud800-name'||records[0].oldValue!=='native\udfff')throw 'actual native record';watch.disconnect();
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,query=w.Function('list',"'use strict';return Reflect.deleteProperty(list,0);");if(query(list)!==false)throw 'child native boolean';
"#);
 p.set_location(&crate::navigation::address("https://foreign-node-list.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute("query(list);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
 p.set_location(&crate::navigation::address("https://node-item.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(query(list)!==false)throw 'native deletion recovery';");
}

#[test]
fn reflect_has_native_membership_getter_free_and_actual_child_origin(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var list=document.body.childNodes,collection=document.body.children,data=document.getElementById('target').dataset;data.ready='';
var reads=0;Object.defineProperty(NodeList.prototype,'presenceProbe',{configurable:true,get:function(){reads++;throw 'getter';}});
if(!Reflect.has(list,0)||Reflect.has(list,99)||!Reflect.has(list,'item')||!Reflect.has(list,'presenceProbe')||!Reflect.has(collection,'target')||!Reflect.has(data,'ready')||Reflect.has(data,'missing')||reads)throw 'native presence';delete NodeList.prototype.presenceProbe;
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,query=w.Function('list','return Reflect.has(list,0);');if(!query(list))throw 'child presence';
"#);
 p.set_location(&crate::navigation::address("https://foreign-node-list.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute("query(list);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
 p.set_location(&crate::navigation::address("https://node-item.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(!query(list)||reads)throw 'native presence recovery';");
}

#[test]
fn reflect_prototype_native_identity_and_actual_child_origin(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var list=document.body.childNodes,collection=document.body.children;
if(Reflect.getPrototypeOf(list)!==NodeList.prototype||Reflect.getPrototypeOf(collection)!==HTMLCollection.prototype)throw 'native prototype';
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,query=w.Function('list','return Reflect.getPrototypeOf(list);'),expected=Object.getPrototypeOf(list);if(query(list)!==expected)throw 'child native prototype';
"#);
 p.set_location(&crate::navigation::address("https://foreign-node-list.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute("query(list);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
 p.set_location(&crate::navigation::address("https://node-item.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(query(list)!==expected)throw 'native prototype recovery';");
}

#[test]
fn reflect_prevention_native_legacy_false_and_actual_child_origin(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var lists=[document.body.childNodes,document.body.children,document.getElementById('target').dataset];
for(var list of lists)if(Reflect.preventExtensions(list)!==false||!Reflect.isExtensible(list))throw 'legacy native refusal';
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,prevent=w.Function('list','return Reflect.preventExtensions(list);');if(prevent(lists[0])!==false)throw 'child native refusal';
"#);
 p.set_location(&crate::navigation::address("https://foreign-node-list.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute("prevent(lists[0]);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
 p.set_location(&crate::navigation::address("https://node-item.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(prevent(lists[0])!==false)throw 'native prevention recovery';");
}

#[test]
fn reflect_extensibility_native_legacy_families_and_actual_child_origin(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var lists=[document.body.childNodes,document.body.children,document.getElementById('target').dataset];
for(var list of lists){if(Reflect.isExtensible(list)!==true)throw 'native reflection';try{Object.preventExtensions(list);}catch(e){if(!(e instanceof TypeError))throw e;}if(!Reflect.isExtensible(list))throw 'legacy state';}
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,query=w.Function('list','return Reflect.isExtensible(list);');if(!query(lists[0]))throw 'child native query';
"#);
 p.set_location(&crate::navigation::address("https://foreign-node-list.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute("query(lists[0]);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
 p.set_location(&crate::navigation::address("https://node-item.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(!query(lists[0]))throw 'native origin recovery';");
}

#[test]
fn node_list_integrity_work_deadline_refusal_and_copy_free_recovery(){
 for expired in [false,true]{
  let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var list=document.body.childNodes;");p.begin_job();
  let before=(format!("{:?}",d.nodes),p.state.dom_commits);
  if expired{p.state.execution_deadline=Some(Instant::now());}else{p.state.host_work=0;}
  let error=p.runtime.execute("Object.isExtensible(list);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();
  assert!(error.contains(if expired{"computation time"}else{"work"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
  p.state.execution_deadline=None;p.begin_job();p.state.copy_work=0;
  let limit=p.state.retained_limit;p.state.retained_limit=p.state.retained;
  run(&mut d,&mut f,&mut p,"if(!Object.isExtensible(list)||Object.isSealed(list)||Object.isFrozen(list))throw 'copy free recovery';");
  p.state.retained_limit=limit;assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
 }
}

#[test]
fn node_list_integrity_empty_live_and_static_refusal_preserves_membership(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');
var live=owner.body.childNodes,empty=owner.querySelectorAll('aside');owner.body.appendChild(a);var snapshot=owner.querySelectorAll('p');
for(var list of [live,empty,snapshot,document.body.childNodes]){
 if(!Object.isExtensible(list)||Object.isSealed(list)||Object.isFrozen(list))throw 'NodeList integrity queries';
 for(var method of ['preventExtensions','seal','freeze']){var caught;try{Object[method](list);}catch(e){caught=e;}if(!(caught instanceof TypeError)||!Object.isExtensible(list)||Object.isSealed(list)||Object.isFrozen(list))throw 'NodeList integrity refusal';}
}
owner.body.removeChild(a);if(live.length!==0||snapshot.length!==1||snapshot.item(0)!==a||empty.length!==0)throw 'native live and static membership';
owner.body.appendChild(a);if(live.item(0)!==a||snapshot.item(0)!==a)throw 'membership recovery';
"#);}

#[test]
fn node_list_integrity_getter_free_refusal_and_actual_child_caller(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var list=document.body.childNodes,calls=0;
Object.defineProperty(NodeList.prototype,Symbol.toPrimitive,{get:function(){calls++;throw 'coercion getter';},configurable:true});
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,query=w.Function('list','return Object.isExtensible(list);'),prevent=w.Function('list','return Object.preventExtensions(list);');
if(!query(list))throw 'child query';var caught;try{prevent(list);}catch(e){caught=e;}if(!(caught instanceof w.TypeError)||calls)throw 'child native refusal';delete NodeList.prototype[Symbol.toPrimitive];
"#);
 p.set_location(&crate::navigation::address("https://foreign-node-list.test/source",&crate::navigation::Location::home()).unwrap());
 for source in ["query(list);","prevent(list);"]{p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}
 p.set_location(&crate::navigation::address("https://node-item.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(!query(list)||calls)throw 'NodeList authority recovery';");
}
fn fixture()->(Document,Forms,Page){
    let mut doc=crate::html::parse("<!doctype html><html><body><p id=target>text</p></body></html>");doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);let mut page=Page::new();let location=crate::navigation::address("https://node-item.test/source",&crate::navigation::Location::home()).unwrap();page.set_location(&location);page.set_resource_base(&location);assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);(doc,forms,page)
}
fn run(doc:&mut Document,forms:&mut Forms,page:&mut Page,source:&str){page.runtime.execute(source,&mut Bridge{doc,forms,state:&mut page.state}).unwrap();}
#[test]
fn node_list_item_canonical_metadata_overrides_deletion_and_saved_brand(){
    let(mut doc,mut forms,mut page)=fixture();run(&mut doc,&mut forms,&mut page,r#"
var P=NodeList.prototype,d=Object.getOwnPropertyDescriptor(P,'item'),list=document.querySelectorAll('#target'),p=document.getElementById('target');
if(!d||typeof d.value!=='function'||d.value.name!=='item'||d.value.length!==1||!d.enumerable||!d.writable||!d.configurable||Object.hasOwn(list,'item'))throw 'canonical item';
var item=d.value;if(list.item!==item||item.call(list,0)!==p||item.call(list,1)!==null)throw 'saved actual nodes';
list.item=function(){return 17;};if(list.item()!==17)throw 'own override';delete list.item;P.item=function(){return 23;};if(list.item()!==23)throw 'prototype override';delete P.item;if(list.item!==undefined||'item' in list)throw 'ghost item';if(item.call(list,0)!==p)throw 'saved after delete';
var n=0;try{item.call({}, {valueOf:function(){n++;return 0;}});throw 'missing brand';}catch(e){if(!(e instanceof TypeError))throw e;}if(n!==0)throw 'conversion before brand';
"#);}
#[test]
fn node_list_item_unsigned_long_once_conversion_live_reads_and_abrupt_effects(){
    let(mut doc,mut forms,mut page)=fixture();run(&mut doc,&mut forms,&mut page,r#"
var p=document.getElementById('target'),root=document.createElement('div'),a=document.createElement('span'),b=document.createElement('span');root.appendChild(a);root.appendChild(b);var list=root.childNodes,n=0;
if(list.item(undefined)!==a||list.item(NaN)!==a||list.item(Infinity)!==a||list.item(-Infinity)!==a||list.item(4294967296)!==a||list.item(4294967297.9)!==b||list.item(-4294967295)!==b||list.item(-1)!==null)throw 'unsigned long conversion';
var value=list.item({valueOf:function(){n++;root.removeChild(a);return 0;}}, {valueOf:function(){throw 'extra conversion';}});if(n!==1||value!==b)throw 'once conversion then live read';
var marker={};try{list.item({valueOf:function(){p.className='effect';throw marker;}});throw 'missing abrupt';}catch(e){if(e!==marker)throw e;}if(p.className!=='effect')throw 'conversion effect lost';
try{list.item();throw 'missing argument accepted';}catch(e){if(!(e instanceof TypeError))throw e;}try{list.item(Symbol());throw 'symbol accepted';}catch(e){if(!(e instanceof TypeError))throw e;}try{list.item(BigInt(1));throw 'BigInt accepted';}catch(e){if(!(e instanceof TypeError))throw e;}
"#);}
#[test]
fn node_list_item_static_live_inert_and_child_owner_real_identities(){
    let(mut doc,mut forms,mut page)=fixture();run(&mut doc,&mut forms,&mut page,r#"
var item=NodeList.prototype.item,p=document.getElementById('target'),snapshot=document.querySelectorAll('#target');p.remove();if(item.call(snapshot,0)!==p)throw 'static retained node';
var inert=document.implementation.createHTMLDocument('inert'),node=inert.createElement('div');inert.body.appendChild(node);if(item.call(inert.body.childNodes,0)!==node)throw 'inert node';
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,child=w.document.body.childNodes,childItem=w.NodeList.prototype.item;if(typeof childItem!=='function'||childItem===item||childItem.name!=='item'||childItem.length!==1||childItem.call(snapshot,0)!==p||item.call(child,0)!==null)throw 'child owner method';
"#);}
#[test]
fn node_list_item_saved_child_method_checks_origin_before_conversion_and_recovers(){
    let(mut doc,mut forms,mut page)=fixture();run(&mut doc,&mut forms,&mut page,"var list=document.querySelectorAll('#target'),frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var item=frame.contentWindow.NodeList.prototype.item,calls=0;item.call(list,{valueOf:function(){calls++;return 0;}});if(calls!==1)throw 'same origin';calls=0;");
    let before=format!("{:?}",doc.nodes);let commits=page.state.dom_commits;
    page.set_location(&crate::navigation::address("https://foreign-item.test/source",&crate::navigation::Location::home()).unwrap());page.begin_job();let error=page.runtime.execute("item.call(list,{valueOf:function(){calls++;return 0;}})",&mut Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!(format!("{:?}",doc.nodes),before);assert_eq!(page.state.dom_commits,commits);
    page.set_location(&crate::navigation::address("https://node-item.test/source",&crate::navigation::Location::home()).unwrap());page.begin_job();run(&mut doc,&mut forms,&mut page,"if(calls!==0)throw 'conversion before origin';if(item.call(list,0)!==document.getElementById('target'))throw 'fresh recovery';");
}

#[test]
fn node_list_item_native_work_refusal_preserves_nodes_and_fresh_job_recovers(){
    let(mut doc,mut forms,mut page)=fixture();run(&mut doc,&mut forms,&mut page,"var root=document.getElementById('target'),list=root.childNodes,item=NodeList.prototype.item,first=list[0];");
    let before=format!("{:?}",doc.nodes);let commits=page.state.dom_commits;
    page.begin_job();page.state.host_work=0;let error=page.runtime.execute("item.call(list,0)",&mut Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}).unwrap_err();assert!(error.contains("work")||error.contains("allowance"),"{error}");assert_eq!(format!("{:?}",doc.nodes),before);assert_eq!(page.state.dom_commits,commits);
    page.begin_job();run(&mut doc,&mut forms,&mut page,"if(item.call(list,0)!==first||first.nodeType!==3||first.data!=='text')throw 'fresh native Text recovery';");
}
