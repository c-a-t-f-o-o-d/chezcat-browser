//! Exact HTMLCollection named lookup through real native collections.
use super::*;

#[test]
fn collection_indexed_delete_live_support_strict_refusal_and_numeric_boundaries(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='9';var list=owner.body.children;
if((delete list[0])!==false||list[0]!==a||(delete list[9])!==true||list.namedItem('9')!==a)throw 'supported versus unsupported index';
function strictDelete(){'use strict';return delete list[0];}var caught;try{strictDelete();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'strict index refusal';
for(var key of ['1','9','4294967294'])if((delete list[key])!==true)throw 'absent canonical index';
a.id='01';if((delete list['01'])!==false)throw 'noncanonical named key';a.id='4294967295';if((delete list['4294967295'])!==false)throw 'nonindex maximum';
owner.body.removeChild(a);if((delete list[0])!==true||list[0]!==undefined)throw 'live empty support';owner.body.appendChild(a);if((delete list[0])!==false||list[0]!==a)throw 'live support recovery';
"#);}

#[test]
fn collection_indexed_delete_ignores_prototype_getters_and_converts_key_once(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,calls=0,P=HTMLCollection.prototype;
Object.defineProperty(P,'0',{get:function(){throw 'supported prototype getter';},configurable:true});Object.defineProperty(P,'9',{get:function(){throw 'absent prototype getter';},configurable:true});
if((delete list[0])!==false||(delete list[9])!==true)throw 'prototype deletion';delete P[0];delete P[9];
var key={toString:function(){calls++;owner.body.removeChild(a);return '0';}};if((delete list[key])!==true||calls!==1)throw 'conversion observes live removal';
var marker={},bad={toString:function(){owner.body.appendChild(a);throw marker;}};var caught;try{delete list[bad];}catch(e){caught=e;}if(caught!==marker||list[0]!==a||(delete list[0])!==false)throw 'abrupt conversion retains effects';
"#);}

#[test]
fn collection_integrity_work_deadline_refusal_and_fresh_job_recovery(){
 for expired in [false,true]{
  let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var owner=document.implementation.createHTMLDocument('owner'),list=owner.body.children;");
  p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);
  if expired{p.state.execution_deadline=Some(Instant::now());}else{p.state.host_work=0;}
  let error=p.runtime.execute("Object.isExtensible(list);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();
  assert!(error.contains(if expired{"computation time"}else{"work"}),"{error}");
  assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
  p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(!Object.isExtensible(list)||Object.isSealed(list)||Object.isFrozen(list))throw 'fresh integrity recovery';");
 }
}

#[test]
fn collection_integrity_saved_child_native_authority_refusal_and_recovery(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var list=document.body.children,frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,query=w.Function('list','return Object.isExtensible(list);'),prevent=w.Function('list','return Object.preventExtensions(list);');if(!query(list))throw 'borrowed query';var caught;try{prevent(list);}catch(e){caught=e;}if(!(caught instanceof w.TypeError))throw 'borrowed native TypeError';");
 p.set_location(&crate::navigation::address("https://foreign-collection.test/source",&crate::navigation::Location::home()).unwrap());
 for source in ["query(list);","prevent(list);"]{p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}
 p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(!query(list))throw 'authority recovery';list.after=9;if(list.after!==9)throw 'expando recovery';");
}

#[test]
fn collection_integrity_refusal_keeps_empty_and_live_collections_extensible(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');
for(var list of [owner.body.children,document.images,document.getElementsByTagName('aside')]){
 if(!Object.isExtensible(list)||Object.isSealed(list)||Object.isFrozen(list))throw 'collection integrity queries';
 for(var method of ['preventExtensions','seal','freeze']){
  var caught;try{Object[method](list);}catch(e){caught=e;}
  if(!(caught instanceof TypeError)||!Object.isExtensible(list)||Object.isSealed(list)||Object.isFrozen(list))throw 'collection must remain extensible';
  if(list!==document.images){list.recovery=7;if(list.recovery!==7||!delete list.recovery)throw 'ordinary expando recovery';}
 }
}
owner.body.appendChild(a);a.id='live';var list=owner.body.children;
try{Object.freeze(list);}catch(e){}a.id='changed';if(list[0]!==a||list.changed!==a||list.live!==undefined)throw 'live membership after refusal';
"#);}

#[test]
fn collection_integrity_refusal_does_not_invoke_expando_or_prototype_getters(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),list=owner.body.children,calls=0;
Object.defineProperty(list,'ordinary',{get:function(){calls++;throw 'own getter';},configurable:true});
Object.defineProperty(HTMLCollection.prototype,Symbol.toPrimitive,{get:function(){calls++;throw 'coercion getter';},configurable:true});
for(var method of ['preventExtensions','seal','freeze']){var caught;try{Object[method](list);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'native TypeError';}
if(calls||!Object.getOwnPropertyDescriptor(list,'ordinary').configurable)throw 'integrity side effects';
delete HTMLCollection.prototype[Symbol.toPrimitive];
"#);}

#[test]
fn collection_own_names_native_work_copy_deadline_refusal_and_recovery(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='visible';var list=owner.body.children;");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);if mode==0{p.state.host_work=0;}else if mode==1{p.state.copy_work=0;}else{p.state.execution_deadline=Some(Instant::now());}let error=p.runtime.execute("Object.getOwnPropertyNames(list);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==2{"computation time"}else{"work"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(Object.getOwnPropertyNames(list).join('|')!=='0|visible')throw 'fresh key recovery';");}
}
#[test]
fn collection_own_names_main_saved_child_origin_refusal_and_recovery(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var a=document.createElement('aside');a.id='mainKey';document.body.appendChild(a);var list=document.getElementsByTagName('aside'),frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,names=w.Function('list','return Object.getOwnPropertyNames(list);');if(names(list).join('|')!=='0|mainKey')throw 'main child key snapshot';");
 p.set_location(&crate::navigation::address("https://foreign-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute("names(list);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(names(list).join('|')!=='0|mainKey')throw 'key origin recovery';");
}

#[test]
fn collection_own_names_tree_order_raw_units_duplicates_and_non_enumerable(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p'),b=owner.createElement('p'),c=owner.createElement('p');owner.body.appendChild(a);owner.body.appendChild(b);owner.body.appendChild(c);var raw=String.fromCharCode(0xd800);a.id='alpha';a.setAttribute('name','beta');b.id='beta';b.setAttribute('name',raw);c.id='omega';var list=owner.body.children,names=Object.getOwnPropertyNames(list);if(names.join('|')!==['0','1','2','alpha','beta',raw,'omega'].join('|'))throw 'supported name order';if(Reflect.ownKeys(list).join('|')!==names.join('|'))throw 'reflect names';if(Object.keys(list).join('|')!=='0|1|2')throw 'named enumerable';if(!Object.hasOwn(list,raw)||list[raw]!==b)throw 'raw identity';
"#);}
#[test]
fn collection_own_names_hidden_ordinary_and_prototype_without_getters(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,calls=0,P=HTMLCollection.prototype,raw=String.fromCharCode(0xd801);Object.defineProperty(list,'ordinary',{get:function(){calls++;throw 'own getter';},enumerable:true,configurable:true});a.id='ordinary';a.setAttribute('name','hidden');Object.defineProperty(P,'hidden',{get:function(){calls++;throw 'prototype getter';},enumerable:true,configurable:true});var symbol=Symbol('last');list[symbol]=7;var keys=Reflect.ownKeys(list);if(keys.length!==3||keys[0]!=='0'||keys[1]!=='ordinary'||keys[2]!==symbol||calls)throw 'hidden key order';delete P.hidden;a.id=raw;var names=Object.getOwnPropertyNames(list);if(names.join('|')!==['0',raw,'hidden','ordinary'].join('|')||calls)throw 'visible raw order';if(Object.keys(list).join('|')!=='0|ordinary'||calls)throw 'enumerable own getter';
"#);}
#[test]
fn collection_own_names_live_namespaces_and_numeric_suppression(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p'),b=owner.createElementNS('urn:foreign','p');owner.body.appendChild(a);owner.body.appendChild(b);a.id='9';a.setAttribute('name','01');b.id='foreign';b.setAttribute('name','excluded');var list=owner.body.children;if(Object.getOwnPropertyNames(list).join('|')!=='0|1|01|foreign')throw 'namespace or index';a.id='4294967295';owner.body.insertBefore(b,a);if(Object.getOwnPropertyNames(list).join('|')!=='0|1|foreign|4294967295|01')throw 'live reorder';owner.body.removeChild(b);a.removeAttribute('name');if(Object.getOwnPropertyNames(list).join('|')!=='0|4294967295')throw 'live removal';
"#);}

#[test]
fn collection_indexed_set_supported_readonly_data_ignores_receiver_and_prototype(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,calls=0,r={},value={toString:function(){throw 'value coerced';}};Object.defineProperty(r,'0',{set:function(){calls++;throw 'receiver setter';}});Object.defineProperty(HTMLCollection.prototype,'0',{set:function(){calls++;throw 'prototype setter';},configurable:true});var proxy=new Proxy({}, {getOwnPropertyDescriptor:function(){calls++;throw 'receiver trap';},defineProperty:function(){calls++;throw 'receiver define';}});for(var receiver of [list,r,proxy,null,undefined,7])if(Reflect.set(list,'0',value,receiver)!==false)throw 'readonly index';delete HTMLCollection.prototype[0];if(calls||list[0]!==a)throw 'readonly callback or mutation';
"#);}
#[test]
fn collection_indexed_set_unsupported_prototype_setter_keeps_actual_receiver_and_abrupt(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),list=owner.body.children,P=HTMLCollection.prototype,calls=0,seen,value={},r={};Object.defineProperty(P,'9',{set:function(v){'use strict';calls++;seen=this;if(v!==value)throw 'setter value';return false;},configurable:true});for(var receiver of [list,r,null,undefined,7]){if(Reflect.set(list,'9',value,receiver)!==true||seen!==receiver)throw 'indexed setter receiver';}if(calls!==5||Object.hasOwn(r,'9'))throw 'setter calls';delete P[9];var marker={},caught;Object.defineProperty(P,'9',{set:function(){throw marker;},configurable:true});try{Reflect.set(list,'9',value,r);}catch(e){caught=e;}delete P[9];if(caught!==marker)throw 'indexed setter abrupt';
"#);}
#[test]
fn collection_indexed_set_ordinary_data_receiver_and_native_receiver_definition_refusal(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='9';var list=owner.body.children,r={},value={};if(Reflect.set(list,'9',value,r)!==true||r[9]!==value||list[9]!==undefined)throw 'unsupported index ordinary receiver';var descriptor=Object.getOwnPropertyDescriptor(r,'9');if(!descriptor.writable||!descriptor.enumerable||!descriptor.configurable)throw 'receiver flags';for(var key of ['0','9','4294967294']){if(Reflect.set({},key,value,list)!==false)throw 'native index receiver';}if(Reflect.set(list,'9',value)!==false||Reflect.set(list,'9',value,null)!==false||Reflect.set(list,'9',value,undefined)!==false||list[0]!==a||list[9]!==undefined)throw 'invalid indexed data receiver';
"#);}
#[test]
fn collection_indexed_set_conversion_once_live_support_and_canonical_boundaries(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,r={},calls=0,key={toString:function(){calls++;owner.body.removeChild(a);return '0';}};if(Reflect.set(list,key,7,r)!==true||calls!==1||r[0]!==7)throw 'converted live removal';var add={toString:function(){owner.body.appendChild(a);return '0';}};if(Reflect.set(list,add,9,r)!==false||r[0]!==7||list[0]!==a)throw 'converted live insertion';var marker={},caught;try{Reflect.set(list,{toString:function(){a.id='committed';throw marker;}},11,r);}catch(e){caught=e;}if(caught!==marker||a.id!=='committed'||r[0]!==7)throw 'setter key abrupt effects';for(var name of ['01','4294967295','-1']){var ordinary={};if(Reflect.set({},name,13,ordinary)!==true||ordinary[name]!==13)throw 'ordinary nonindex control';}
"#);}
#[test]
fn collection_indexed_set_native_work_copy_deadline_refusal_and_fresh_recovery(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,r={};");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);if mode==0{p.state.host_work=0;}else if mode==1{p.state.copy_work=0;}else{p.state.execution_deadline=Some(Instant::now());}let error=p.runtime.execute("Reflect.set(list,'0',7,r);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==2{"computation time"}else{"work"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(Reflect.set(list,'0',7,r)!==false||Object.hasOwn(r,'0')||list[0]!==a)throw 'fresh indexed Set recovery';");}
}
#[test]
fn collection_indexed_set_saved_child_and_foreign_receiver_guards(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,write=w.Function('list','key','value','r','return Reflect.set(list,key,value,r);'),owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,r={},calls=0;if(write(list,'0',7,r)!==false)throw 'same origin indexed Set';Object.defineProperty(HTMLCollection.prototype,'9',{configurable:true,set:function(){calls++;}});");
 p.set_location(&crate::navigation::address("https://foreign-collection.test/source",&crate::navigation::Location::home()).unwrap());for source in ["write(list,'0',7,r);","Reflect.set(list,'0',7,w);","Reflect.set(list,'9',7,w);","Reflect.set({},'9',7,w);"]{p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}
 p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(calls||write(list,'0',7,r)!==false||list[0]!==a)throw 'indexed Set origin recovery';delete HTMLCollection.prototype[9];");
}



#[test]
fn collection_indexed_definition_single_data_and_accessors_reject_with_typeerror(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,calls=0;
for(var key of ['0','9','4294967294'])for(var descriptor of [{value:7},{get:function(){calls++;throw 'getter invoked';}},{value:a,writable:false,enumerable:true,configurable:true}]){var caught=false;try{Object.defineProperty(list,key,descriptor);}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'indexed definition must reject';}if(calls||list[0]!==a||list[9]!==undefined||list.length!==1)throw 'indexed definition mutated';
"#);}
#[test]
fn collection_indexed_definition_key_and_descriptor_conversion_precede_refusal(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,log='',descriptor={};Object.defineProperty(descriptor,'value',{get:function(){log+='v';a.id='committed';return 7;}});var key={toString:function(){log+='k';return '9';}},caught=false;try{Object.defineProperty(list,key,descriptor);}catch(e){caught=e instanceof TypeError;}if(!caught||log!=='kv'||a.id!=='committed'||list[9]!==undefined)throw 'conversion before index refusal';var marker={},error;Object.defineProperty(descriptor,'enumerable',{get:function(){throw marker;}});try{Object.defineProperty(list,'0',descriptor);}catch(e){error=e;}if(error!==marker||list[0]!==a)throw 'descriptor abrupt identity';
"#);}
#[test]
fn collection_indexed_definition_bulk_collects_before_index_rejection(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,defs={},log='',descriptor={};Object.defineProperty(descriptor,'value',{get:function(){log+='v';return 7;}});Object.defineProperty(defs,'9',{get:function(){log+='i';return descriptor;},enumerable:true});Object.defineProperty(defs,'author',{get:function(){log+='a';return {value:17};},enumerable:true});var caught=false;try{Object.defineProperties(list,defs);}catch(e){caught=e instanceof TypeError;}if(!caught||log!=='iva'||Object.hasOwn(list,'author')||list[9]!==undefined||list[0]!==a)throw 'bulk collection/refusal';var marker={},error;Object.defineProperty(defs,'later',{get:function(){throw marker;},enumerable:true});try{Object.defineProperties(list,defs);}catch(e){error=e;}if(error!==marker||Object.hasOwn(list,'author'))throw 'bulk abrupt before apply';
"#);}
#[test]
fn collection_indexed_definition_nonindex_and_symbol_definitions_stay_ordinary(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,s=Symbol('author');for(var key of ['01','4294967295','-1']){Object.defineProperty(list,key,{value:7,configurable:true});if(list[key]!==7)throw 'ordinary nonindex definition';}Object.defineProperty(list,s,{value:9,configurable:true});if(list[s]!==9)throw 'ordinary Symbol definition';Object.defineProperties(list,{author:{value:11,configurable:true}});if(list.author!==11||list[0]!==a)throw 'ordinary bulk definition';
"#);}
#[test]
fn collection_indexed_definition_runtime_refusal_and_fresh_recovery(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var owner=document.implementation.createHTMLDocument('owner'),list=owner.body.children,calls=0,descriptor={};Object.defineProperty(descriptor,'value',{get:function(){calls++;return 7;}});");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);p.runtime.constrain_job(if mode==0{0}else{usize::MAX},if mode==1{0}else{usize::MAX},usize::MAX,if mode==2{Instant::now()}else{Instant::now()+std::time::Duration::from_secs(30)});let source=if mode==2{"for(var burn=0;burn<1024;burn++){};Object.defineProperty(list,'9',descriptor);"}else{"Object.defineProperty(list,'9',descriptor);"};let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.to_lowercase().contains(if mode==0{"step limit"}else if mode==1{"work"}else{"time limit"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.begin_job();run(&mut d,&mut f,&mut p,"if(calls)throw 'refused descriptor callback';var caught=false;try{Object.defineProperty(list,'9',descriptor);}catch(e){caught=e instanceof TypeError;}if(!caught||calls!==1||list[9]!==undefined)throw 'fresh indexed definition recovery';");}
}
#[test]
fn collection_indexed_definition_saved_child_owner_refusal_and_recovery(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,single=w.Object.defineProperty,bulk=w.Object.defineProperties,owner=document.implementation.createHTMLDocument('owner'),list=owner.body.children,calls=0,descriptor={};Object.defineProperty(descriptor,'value',{get:function(){calls++;return 7;}});var caught=false;try{single(list,'9',descriptor);}catch(e){caught=e instanceof w.TypeError;}if(!caught||calls!==1)throw 'same-origin borrowed refusal';");
 p.set_location(&crate::navigation::address("https://foreign-collection.test/source",&crate::navigation::Location::home()).unwrap());for source in ["single(list,'9',descriptor);","bulk(list,{'9':descriptor});"]{p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}
 p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(calls!==1)throw 'foreign descriptor callback';var caught=false;try{single(list,'9',descriptor);}catch(e){caught=e instanceof w.TypeError;}if(!caught||calls!==2||list[9]!==undefined)throw 'borrowed index recovery';");
}



#[test]
fn collection_indexed_reflect_supported_data_ignores_receiver_and_numeric_prototype(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var lists=[owner.body.children,owner.getElementsByTagName('p')],calls=0,r={};Object.defineProperty(r,'0',{get:function(){calls++;throw 'receiver observed';}});var proxy=new Proxy({}, {get:function(){calls++;throw 'receiver proxy';}});Object.defineProperty(HTMLCollection.prototype,'0',{get:function(){calls++;throw 'prototype hides index';},configurable:true});
for(var list of lists)for(var receiver of [r,proxy,null,undefined,7,true,'primitive'])if(Reflect.get(list,'0',receiver)!==a)throw 'native index data';delete HTMLCollection.prototype[0];if(calls)throw 'unexpected index callback';
"#);}
#[test]
fn collection_indexed_reflect_unsupported_index_ordinary_receiver_and_no_named_lookup(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='9';var list=owner.body.children,P=HTMLCollection.prototype,calls=0;if(Reflect.get(list,'9',{})!==undefined)throw 'numeric named lookup';Object.defineProperty(P,'9',{get:function(){'use strict';calls++;return this;},configurable:true});for(var r of [null,undefined,7,true,'primitive',{}])if(Reflect.get(list,'9',r)!==r)throw 'index fallback receiver';if(calls!==6)throw 'fallback calls';delete P[9];if(Reflect.get(list,'9',{})!==undefined)throw 'missing numeric index';var marker={},caught;Object.defineProperty(P,'9',{get:function(){throw marker;},configurable:true});try{Reflect.get(list,'9',{});}catch(e){caught=e;}delete P[9];if(caught!==marker)throw 'index abrupt getter';
"#);}
#[test]
fn collection_indexed_reflect_key_conversion_live_membership_and_abrupt_effects(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p'),b=owner.createElement('p');owner.body.appendChild(a);owner.body.appendChild(b);var list=owner.body.children,calls=0,key={toString:function(){calls++;owner.body.removeChild(a);return '0';}};if(Reflect.get(list,key,{})!==b||calls!==1||Reflect.get(list,'1',{})!==undefined)throw 'live converted index';owner.body.insertBefore(a,b);if(Reflect.get(list,'0',{})!==a||Reflect.get(list,'1',{})!==b)throw 'live reorder';var marker={},caught;try{Reflect.get(list,{toString:function(){owner.body.removeChild(a);throw marker;}},{});}catch(e){caught=e;}if(caught!==marker||Reflect.get(list,'0',{})!==b||list.length!==1)throw 'retained conversion effects';
"#);}
#[test]
fn collection_indexed_reflect_canonical_index_and_nonindex_name_boundaries(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,r={};for(var name of ['9','4294967294']){a.id=name;if(Reflect.get(list,name,r)!==undefined)throw 'unsupported canonical index name';}for(var name of ['01','4294967295','-1']){a.id=name;if(Reflect.get(list,name,r)!==a)throw 'nonindex name';}if(Reflect.get(list,0,r)!==a||Reflect.get(list,-0,r)!==a||Reflect.get(list,'1',r)!==undefined)throw 'canonical zero';
"#);}
#[test]
fn collection_indexed_reflect_native_work_copy_deadline_refusal_and_fresh_recovery(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children;");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);if mode==0{p.state.host_work=0;}else if mode==1{p.state.copy_work=0;}else{p.state.execution_deadline=Some(Instant::now());}let error=p.runtime.execute("Reflect.get(list,'0',{});",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==2{"computation time"}else{"work"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(Reflect.get(list,'0',{})!==a)throw 'fresh indexed recovery';");}
}
#[test]
fn collection_indexed_reflect_saved_child_owner_and_foreign_receiver_refusal(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,read=w.Function('list','key','r','return Reflect.get(list,key,r);'),owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,calls=0;if(read(list,'0',{})!==a)throw 'same origin index';Object.defineProperty(HTMLCollection.prototype,'9',{configurable:true,get:function(){calls++;return 7;}});"#);
 p.set_location(&crate::navigation::address("https://foreign-collection.test/source",&crate::navigation::Location::home()).unwrap());for source in ["read(list,'0',{});","Reflect.get(list,'0',w);","Reflect.get(list,'9',w);"]{p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}
 p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(calls||read(list,'0',{})!==a)throw 'foreign no callback and recovery';delete HTMLCollection.prototype[9];");
}



#[test]
fn collection_symbol_reflect_own_data_ignores_receiver_properties_and_hooks(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),list=owner.body.children,s=Symbol('own'),value={},hits=0,r={toString:function(){throw 'receiver conversion';}};list[s]=value;Object.defineProperty(r,s,{get:function(){hits++;throw 'receiver getter';}});var proxy=new Proxy({}, {get:function(){hits++;throw 'receiver proxy';}});for(var receiver of [r,proxy,null,undefined,7,true,'primitive'])if(Reflect.get(list,s,receiver)!==value)throw 'symbol data receiver';if(hits||Reflect.get(list,Symbol('absent'),r)!==undefined)throw 'receiver observed';
"#);}
#[test]
fn collection_symbol_reflect_own_and_prototype_accessors_keep_actual_receiver(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),list=owner.body.children,s=Symbol('get'),P=HTMLCollection.prototype,calls=0;
Object.defineProperty(P,s,{configurable:true,get:function(){'use strict';calls++;return this;}});for(var r of [null,undefined,7,true,'primitive',{}])if(Reflect.get(list,s,r)!==r)throw 'symbol prototype receiver';if(Reflect.get(list,s)!==list||Reflect.get(list,s,undefined)!==undefined||calls!==8)throw 'symbol default receiver';Object.defineProperty(list,s,{get:function(){'use strict';return this;},configurable:true});var receiver={};if(Reflect.get(list,s,receiver)!==receiver||calls!==8)throw 'own symbol getter';delete list[s];var marker={},caught;delete P[s];Object.defineProperty(P,s,{get:function(){throw marker;},configurable:true});try{Reflect.get(list,s,{});}catch(e){caught=e;}if(caught!==marker)throw 'symbol abrupt getter';delete P[s];
"#);}
#[test]
fn collection_symbol_reflect_well_known_identity_and_live_ordinary_shadow(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p'),list=owner.body.children,P=HTMLCollection.prototype,s=Symbol('shadow'),value={},r={};if(Reflect.get(list,Symbol.toStringTag,r)!=='HTMLCollection'||Reflect.get(list,Symbol.iterator,r)!==list[Symbol.iterator])throw 'well known symbol';
P[s]=7;list[s]=value;owner.body.appendChild(a);a.id='named';if(Reflect.get(list,s,r)!==value||list.length!==1||list.named!==a)throw 'live own symbol';delete list[s];if(Reflect.get(list,s,r)!==7)throw 'prototype symbol restored';delete P[s];if(Reflect.get(list,s,r)!==undefined)throw 'absent symbol restored';
var node=a;
"#);for source in ["Reflect.get(node,'nodeType',{});","Reflect.get(node,Symbol.toStringTag,{});","Reflect.get(node,'id',{});"]{p.begin_job();let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("different receiver on a native target is not implemented"),"{error}");}
}
#[test]
fn collection_symbol_reflect_key_conversion_once_live_mutation_and_abrupt_effects(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),list=owner.body.children,s=Symbol('key'),calls=0,r={},key={toString:function(){calls++;list[s]=9;return s;}};if(Reflect.get(list,key,r)!==9||calls!==1)throw 'symbol key conversion';var marker={},caught;try{Reflect.get(list,{toString:function(){list[s]=11;throw marker;}},r);}catch(e){caught=e;}if(caught!==marker||Reflect.get(list,s,r)!==11)throw 'symbol abrupt effect';
"#);}
#[test]
fn collection_symbol_reflect_runtime_step_copy_deadline_refusal_and_fresh_recovery(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var owner=document.implementation.createHTMLDocument('owner'),list=owner.body.children,s=Symbol('getter'),calls=0;Object.defineProperty(list,s,{get:function(){calls++;return 7;},configurable:true});");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let deadline=if mode==2{Instant::now()}else{Instant::now()+std::time::Duration::from_secs(30)};p.runtime.constrain_job(if mode==0{0}else{usize::MAX},if mode==1{0}else{usize::MAX},usize::MAX,deadline);let source=if mode==2{"for(var burn=0;burn<1024;burn++){};Reflect.get(list,s,{});"}else{"Reflect.get(list,s,{});"};let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.to_lowercase().contains(if mode==0{"step limit"}else if mode==1{"work"}else{"time limit"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.begin_job();run(&mut d,&mut f,&mut p,"if(calls||Reflect.get(list,s,{})!==7||calls!==1)throw 'fresh Symbol getter recovery';");}
}
#[test]
fn collection_symbol_reflect_saved_child_owner_and_foreign_receiver_refusal(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,read=w.Function('list','key','r','return Reflect.get(list,key,r);'),owner=document.implementation.createHTMLDocument('owner'),list=owner.body.children,s=Symbol('data'),probe=Symbol('get'),calls=0;list[s]=9;if(read(list,s,{})!==9)throw 'same origin Symbol data';Object.defineProperty(HTMLCollection.prototype,probe,{configurable:true,get:function(){calls++;return 7;}});"#);
 p.set_location(&crate::navigation::address("https://foreign-collection.test/source",&crate::navigation::Location::home()).unwrap());for source in ["read(list,s,{});","Reflect.get(list,s,w);","Reflect.get(list,probe,w);"]{p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}
 p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(calls||read(list,s,{})!==9)throw 'Symbol foreign no callback and recovery';delete HTMLCollection.prototype[probe];");
}


#[test]
fn collection_scalar_reflect_native_data_ignores_actual_receiver_properties(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var lists=[owner.body.children,owner.getElementsByTagName('p')],calls=0,r={toString:function(){throw 'receiver conversion';}};Object.defineProperty(r,'named',{get:function(){calls++;throw 'receiver getter';}});var proxy=new Proxy({}, {get:function(){calls++;throw 'receiver proxy';}});
for(var list of lists){for(var receiver of [r,proxy,null,undefined,7,true,'primitive'])if(Reflect.get(list,'named',receiver)!==a)throw 'native data receiver';if(Reflect.get(list,'missing',r)!==undefined)throw 'absent native data';}if(calls)throw 'receiver observed';
"#);}
#[test]
fn collection_scalar_reflect_ordinary_accessors_preserve_receiver_and_abrupt_identity(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var list=owner.body.children,P=HTMLCollection.prototype;
Object.defineProperty(P,'named',{configurable:true,get:function(){'use strict';return this;}});for(var r of [null,undefined,7,true,'primitive',{}])if(Reflect.get(list,'named',r)!==r)throw 'prototype strict receiver';if(Reflect.get(list,'named')!==list||Reflect.get(list,'named',undefined)!==undefined)throw 'default versus explicit undefined';delete P.named;
a.id='parked';Object.defineProperty(list,'named',{configurable:true,get:function(){'use strict';return this;}});a.id='named';var receiver={};if(Reflect.get(list,'named',receiver)!==receiver)throw 'own getter receiver';delete list.named;
var marker={},caught;Object.defineProperty(P,'named',{configurable:true,get:function(){throw marker;}});try{Reflect.get(list,'named',{});}catch(e){caught=e;}if(caught!==marker)throw 'getter abrupt identity';delete P.named;if(Reflect.get(list,'named',{})!==a)throw 'native restored';
"#);}
#[test]
fn collection_scalar_reflect_key_conversion_live_state_and_abrupt_effects(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p'),b=owner.createElement('p');owner.body.appendChild(a);owner.body.appendChild(b);a.id='named';b.setAttribute('name','named');var list=owner.body.children,r={},calls=0,key={toString:function(){calls++;a.id='changed';return 'named';}};if(Reflect.get(list,key,r)!==b||calls!==1)throw 'converted live native name';var P=HTMLCollection.prototype,shadow={toString:function(){P.named=17;return 'named';}};if(Reflect.get(list,shadow,r)!==17)throw 'converted prototype shadow';delete P.named;
var marker={},caught;try{Reflect.get(list,{toString:function(){b.setAttribute('name','committed');throw marker;}},r);}catch(e){caught=e;}if(caught!==marker||b.getAttribute('name')!=='committed'||Reflect.get(list,'named',r)!==undefined)throw 'abrupt retained effects';
"#);}
#[test]
fn collection_scalar_reflect_idl_getter_actual_receiver_brand_and_remaining_guards(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner');owner.body.appendChild(owner.createElement('p'));var list=owner.body.children,other=document.implementation.createHTMLDocument('other');other.body.appendChild(other.createElement('p'));other.body.appendChild(other.createElement('p'));var second=other.body.children;
if(Reflect.get(list,'length',second)!==2||typeof Reflect.get(list,'namedItem',{})!=='function')throw 'IDL actual receiver';var caught=false;try{Reflect.get(list,'length',{});}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'IDL receiver brand';var node=owner.body.firstChild;
"#);for source in ["Reflect.get(node,'nodeType',{});","Reflect.get(node,Symbol.toStringTag,{});","Reflect.get(node,'id',{});"]{p.begin_job();let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("different receiver on a native target is not implemented"),"{error}");}run(&mut d,&mut f,&mut p,"if(list.length!==1||second.length!==2)throw 'receiver guard recovery';");
}
#[test]
fn collection_scalar_reflect_native_work_copy_deadline_refusal_and_recovery(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var list=owner.body.children;");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);if mode==0{p.state.host_work=0;}else if mode==1{p.state.copy_work=0;}else{p.state.execution_deadline=Some(Instant::now());}let error=p.runtime.execute("Reflect.get(list,'named',{});",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==2{"computation time"}else{"work"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(Reflect.get(list,'named',{})!==a)throw 'fresh scalar Reflect recovery';");}
}
#[test]
fn collection_scalar_reflect_saved_child_owner_and_foreign_receiver_refusal(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,read=w.Function('list','key','r','return Reflect.get(list,key,r);'),owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var list=owner.body.children,calls=0;if(read(list,'named',{})!==a)throw 'same origin native scalar';Object.defineProperty(HTMLCollection.prototype,'probe',{configurable:true,get:function(){calls++;return 'author';}});"#);
 p.set_location(&crate::navigation::address("https://foreign-collection.test/source",&crate::navigation::Location::home()).unwrap());for source in ["read(list,'named',{});","Reflect.get(list,'named',w);","Reflect.get(list,'probe',w);"]{p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}
 p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(calls||read(list,'named',{})!==a)throw 'foreign scalar no callback and recovery';delete HTMLCollection.prototype.probe;");
}


#[test]
fn collection_scalar_presence_removed_canonical_members_track_native_names(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,P=HTMLCollection.prototype;
for(var key of ['namedItem','item','length']){var descriptor=Object.getOwnPropertyDescriptor(P,key);delete P[key];a.id=key;if(list[key]!==a||!(key in list)||!Object.hasOwn(list,key)||(delete list[key])!==false)throw 'removed canonical native present';var caught=false;try{(function(){'use strict';delete list[key];})();}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'strict canonical native deletion';a.id='parked';if(key in list||list[key]!==undefined||(delete list[key])!==true)throw 'removed canonical absent';Object.defineProperty(P,key,descriptor);}
"#);}
#[test]
fn collection_scalar_presence_prototype_undefined_and_accessors_hide_native_without_calls(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var list=owner.body.children,P=HTMLCollection.prototype,calls=0;
Object.defineProperty(P,'named',{configurable:true,get:function(){calls++;throw 'getter during presence/delete';}});if(!('named' in list)||(delete list.named)!==true||Object.hasOwn(list,'named')||calls)throw 'prototype hides native';delete P.named;if(!('named' in list)||(delete list.named)!==false)throw 'native restored';
a.id='parked';list.named=undefined;a.id='named';if(!('named' in list)||!Object.hasOwn(list,'named')||(delete list.named)!==true||!('named' in list)||(delete list.named)!==false)throw 'ordinary undefined collision';
"#);}
#[test]
fn collection_scalar_presence_live_key_conversion_and_abrupt_author_effects(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='first';var list=owner.body.children,calls=0,key={toString:function(){calls++;a.id='after';return 'after';}};if(!(key in list)||calls!==1||('first' in list))throw 'presence key conversion';
var deletion={toString:function(){calls++;a.id='deletedName';return 'deletedName';}};if((delete list[deletion])!==false||calls!==2||!('deletedName' in list))throw 'delete key conversion';var marker={},caught;try{delete list[{toString:function(){a.id='committed';throw marker;}}];}catch(e){caught=e;}if(caught!==marker||!('committed' in list)||list.committed!==a)throw 'abrupt author effects';
"#);}
#[test]
fn collection_scalar_presence_absence_indices_symbols_and_live_membership(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='9';var list=owner.body.children;
if('missing' in list||(delete list.missing)!==true||'9' in list||list['9']!==undefined||!('0' in list))throw 'absence and index boundary';
a.id='named';if(!('named' in list)||(delete list.named)!==false)throw 'native membership';owner.body.removeChild(a);if('named' in list||(delete list.named)!==true)throw 'live removal';owner.body.appendChild(a);if(!('named' in list))throw 'live restore';
var s=Symbol('ordinary');list[s]=7;if(!(s in list)||(delete list[s])!==true||s in list)throw 'ordinary symbol';
"#);}
#[test]
fn collection_scalar_presence_work_copy_deadline_refusal_and_recovery(){
 for expression in ["'named' in list","delete list.named"]{for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var list=owner.body.children;");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);if mode==0{p.state.host_work=0;}else if mode==1{p.state.copy_work=0;}else{p.state.execution_deadline=Some(Instant::now());}let error=p.runtime.execute(expression,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==2{"computation time"}else{"work"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(!('named' in list)||(delete list.named)!==false||list.named!==a)throw 'presence fresh recovery';");}}
}
#[test]
fn collection_scalar_presence_saved_child_owner_refusal_and_recovery(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,has=w.Function('list','return \\'named\\' in list;'),remove=w.Function('list','return delete list.named;'),owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var list=owner.body.children;if(!has(list)||remove(list)!==false)throw 'same origin presence/delete';");
 p.set_location(&crate::navigation::address("https://foreign-collection.test/source",&crate::navigation::Location::home()).unwrap());for expression in ["has(list)","remove(list)"]{p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute(expression,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}
 p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(!has(list)||remove(list)!==false||list.named!==a)throw 'presence owner recovery';");
}

#[test]
fn collection_scalar_dispatch_prototype_read_presence_delete_and_restoration(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var children=owner.body.children,tags=owner.getElementsByTagName('p'),P=HTMLCollection.prototype,calls=0,expected,marker={};
Object.defineProperty(P,'named',{configurable:true,get:function(){if(this!==expected)throw 'scalar receiver';calls++;return marker;}});for(var list of [children,tags]){expected=list;if(!('named' in list)||Object.hasOwn(list,'named')||Object.getOwnPropertyDescriptor(list,'named')!==undefined||calls!==0)throw 'prototype presence without getter';if((delete list.named)!==true||calls!==0)throw 'hidden native deletion';if(list.named!==marker||calls!==1)throw 'prototype getter read';calls=0;}delete P.named;if(children.named!==a||tags.named!==a||calls!==0)throw 'native restored';
P.named=undefined;if(children.named!==undefined||!('named' in children)||Object.hasOwn(children,'named')||(delete children.named)!==true)throw 'undefined prototype shadow';delete P.named;
"#);}
#[test]
fn collection_scalar_dispatch_assignment_setters_readonly_and_ordinary_expandos(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var list=owner.body.children,P=HTMLCollection.prototype,value={toString:function(){throw 'must not convert assignment value';}},calls=0;
Object.defineProperty(P,'named',{configurable:true,set:function(v){if(this!==list||v!==value)throw 'scalar setter receiver';calls++;}});list.named=value;if(calls!==1||Object.hasOwn(list,'named'))throw 'inherited setter';delete P.named;
P.named=3;list.named=value;if(Object.hasOwn(list,'named')||P.named!==3)throw 'native hidden write no-op';var caught=false;try{(function(){'use strict';list.named=value;})();}catch(e){caught=e instanceof TypeError;}if(!caught||Object.hasOwn(list,'named'))throw 'strict native hidden refusal';delete P.named;
list.author=value;if(list.author!==value||!Object.hasOwn(list,'author')||!Object.getOwnPropertyDescriptor(list,'author').writable)throw 'ordinary absent name assignment';a.id='author';list.author=7;if(list.author!==7)throw 'existing own collision write';if(!(delete list.author)||list.author!==a)throw 'ordinary collision delete';
"#);}
#[test]
fn collection_scalar_dispatch_live_key_conversion_abrupt_and_canonical_shadow(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var list=owner.body.children,P=HTMLCollection.prototype,calls=0,key={toString:function(){calls++;P.named='shadow';return 'named';}};if(list[key]!=='shadow'||calls!==1)throw 'key conversion before prototype read';delete P.named;var marker={},caught;try{list[{toString:function(){a.id='committed';throw marker;}}];}catch(e){caught=e;}if(caught!==marker||list.committed!==a)throw 'abrupt author effect';
var descriptor=Object.getOwnPropertyDescriptor(P,'namedItem');delete P.namedItem;a.id='namedItem';if(list.namedItem!==a)throw 'removed canonical member exposes named node';Object.defineProperty(P,'namedItem',descriptor);if(typeof list.namedItem!=='function')throw 'canonical method restored';
"#);}
#[test]
fn collection_scalar_dispatch_fixed_own_and_prototype_assignment_guards(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,P=HTMLCollection.prototype,caught=0;
Object.defineProperty(P,'fixed',{value:3,configurable:true});list.fixed=4;if(list.fixed!==3||Object.hasOwn(list,'fixed'))throw 'fixed prototype sloppy';try{(function(){'use strict';list.fixed=4;})();}catch(e){if(e instanceof TypeError)caught++;}delete P.fixed;
Object.defineProperty(list,'own',{value:5});a.id='own';list.own=6;try{(function(){'use strict';list.own=6;})();}catch(e){if(e instanceof TypeError)caught++;}if(caught!==2||list.own!==5)throw 'fixed ordinary strict';
"#);}
#[test]
fn collection_scalar_dispatch_work_copy_deadline_refusal_and_recovery(){
 for expression in ["list.named","list.author=7"]{for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var list=owner.body.children;");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);if mode==0{p.state.host_work=0;}else if mode==1{p.state.copy_work=0;}else{p.state.execution_deadline=Some(Instant::now());}let error=p.runtime.execute(expression,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==2{"computation time"}else{"work"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(Object.hasOwn(list,'author')||list.named!==a)throw 'failed scalar dispatch leaked';list.author=8;if(list.author!==8)throw 'fresh scalar dispatch recovery';");}}
}
#[test]
fn collection_scalar_dispatch_saved_child_owner_refusal_and_recovery(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var list=owner.body.children,P=HTMLCollection.prototype;P.named='shadow';var saved=frame.contentWindow.Function('list','return list.named;'),write=frame.contentWindow.Function('list','return list.author=7;');if(saved(list)!=='shadow')throw 'same origin scalar dispatch';");
 p.set_location(&crate::navigation::address("https://foreign-collection.test/source",&crate::navigation::Location::home()).unwrap());for expression in ["saved(list)","write(list)"]{p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute(expression,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}
 p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(saved(list)!=='shadow'||Object.hasOwn(list,'author'))throw 'scalar dispatch owner recovery';delete P.named;");
}
#[test]
fn collection_bulk_definition_mixed_keys_accessors_and_return_identity(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,raw='B\ud800z',symbol=Symbol('bulk'),calls=0,defs={first:{value:7,writable:true,enumerable:true,configurable:true},access:{get:function(){if(this!==list)throw 'bulk receiver';calls++;return 9;},configurable:true}};defs[raw]={value:8,configurable:true};defs[symbol]={value:10,configurable:true};
if(Object.defineProperties(list,defs)!==list||list.first!==7||list[raw]!==8||list[symbol]!==10||calls!==0)throw 'bulk mixed keys';var desc=Object.getOwnPropertyDescriptor(list,'access');if(typeof desc.get!=='function'||desc.enumerable||!desc.configurable||calls!==0||list.access!==9||calls!==1)throw 'bulk accessor';if(!Object.getOwnPropertyDescriptor(list,'first').enumerable||!Object.hasOwn(list,raw))throw 'bulk ordinary flags';
"#);}
#[test]
fn collection_bulk_definition_converts_all_before_apply_and_keeps_prior_commits(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var list=owner.body.children,order='',defs={get first(){order+='a';return {get value(){order+='b';return 7;},enumerable:true,configurable:true};},get named(){if(Object.hasOwn(list,'first'))throw 'applied before collected';order+='c';return {get value(){order+='d';return 8;}};}},caught;
try{Object.defineProperties(list,defs);}catch(e){caught=e;}if(!(caught instanceof TypeError)||order!=='abcd'||list.first!==7||Object.getOwnPropertyDescriptor(list,'named').value!==a)throw 'ordered partial application';
"#);}
#[test]
fn collection_bulk_definition_abrupt_collection_keeps_author_effects_without_application(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,marker={},caught,defs={first:{value:7},second:{get enumerable(){a.id='committed';throw marker;}}};try{Object.defineProperties(list,defs);}catch(e){caught=e;}if(caught!==marker||a.id!=='committed'||Object.hasOwn(list,'first')||Object.hasOwn(list,'second'))throw 'abrupt collect transaction';
"#);}
#[test]
fn collection_bulk_definition_live_native_recheck_and_existing_ordinary_update(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,calls=0,caught;try{Object.defineProperties(list,{introduced:{get value(){calls++;a.id='introduced';return 7;}}});}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls!==1||Object.getOwnPropertyDescriptor(list,'introduced').value!==a)throw 'live definition refusal';
Object.defineProperty(list,'author',{value:3,writable:true,configurable:true});a.id='author';Object.defineProperties(list,{author:{value:4}});if(list.author!==4||Object.getOwnPropertyDescriptor(list,'author').value!==4)throw 'existing own bulk update';
"#);}
#[test]
fn collection_bulk_definition_work_copy_deadline_refusal_and_recovery(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,defs={author:{value:7,configurable:true}};");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);if mode==0{p.state.host_work=0;}else if mode==1{p.state.copy_work=0;}else{p.state.execution_deadline=Some(Instant::now());}let error=p.runtime.execute("Object.defineProperties(list,defs)",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==2{"computation time"}else{"work"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(Object.hasOwn(list,'author'))throw 'failed bulk leaked';Object.defineProperties(list,defs);if(list.author!==7)throw 'bulk recovery';");}
}
#[test]
fn collection_bulk_definition_saved_child_owner_refusal_and_recovery(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var saved=frame.contentWindow.Object.defineProperties,owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,calls=0,defs={get author(){calls++;return {value:7,writable:true,configurable:true};}};saved(list,defs);if(list.author!==7||calls!==1)throw 'same origin bulk';");
 p.set_location(&crate::navigation::address("https://foreign-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute("saved(list,defs)",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
 p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(calls!==1)throw 'foreign collected descriptors';saved(list,defs);if(calls!==2||list.author!==7)throw 'bulk origin recovery';");
}
#[test]
fn collection_scalar_reflection_native_flags_live_unicode_and_index_boundaries(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p'),b=owner.createElement('p');owner.body.appendChild(a);owner.body.appendChild(b);a.id='named';b.setAttribute('name','named');var list=owner.body.children,tags=owner.getElementsByTagName('p');
for(var c of [list,tags]){var desc=Object.getOwnPropertyDescriptor(c,'named');if(!desc||desc.value!==a||desc.writable!==false||desc.enumerable!==false||desc.configurable!==true||!Object.hasOwn(c,'named')||!Object.prototype.hasOwnProperty.call(c,'named')||Object.prototype.propertyIsEnumerable.call(c,'named'))throw 'native scalar flags';var index=Object.getOwnPropertyDescriptor(c,'0');if(!index||index.value!==a||!index.enumerable||index.writable)throw 'indexed path';}
a.id='changed';if(Object.getOwnPropertyDescriptor(list,'named').value!==b)throw 'live name';b.setAttribute('name','');if(Object.getOwnPropertyDescriptor(list,'named')!==undefined||Object.hasOwn(list,'named'))throw 'live removal';
for(var key of ['supp\ud83d\ude00','01','4294967295','-1']){a.id=key;var desc=Object.getOwnPropertyDescriptor(list,key);if(!desc||desc.value!==a||desc.enumerable||!Object.hasOwn(list,key))throw 'scalar exact or nonindex';}a.id='9';if(Object.getOwnPropertyDescriptor(list,'9')!==undefined||Object.hasOwn(list,'9'))throw 'unsupported index suppresses name';
"#);}
#[test]
fn collection_scalar_reflection_ordinary_precedence_without_getters(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);var list=owner.body.children,P=HTMLCollection.prototype,calls=0,get=function(){calls++;throw 'must not get';};
Object.defineProperty(list,'named',{configurable:true,enumerable:true,get:get});a.id='named';var own=Object.getOwnPropertyDescriptor(list,'named');if(own.get!==get||!own.enumerable||!Object.hasOwn(list,'named')||!Object.prototype.propertyIsEnumerable.call(list,'named')||calls!==0)throw 'own accessor';delete list.named;
Object.defineProperty(P,'named',{configurable:true,get:get});if(Object.getOwnPropertyDescriptor(list,'named')!==undefined||Object.hasOwn(list,'named')||Object.prototype.propertyIsEnumerable.call(list,'named')||calls!==0)throw 'prototype hides';delete P.named;if(Object.getOwnPropertyDescriptor(list,'named').value!==a||calls!==0)throw 'native restored';
a.id='parked';Object.defineProperty(list,'named',{configurable:true,value:undefined,writable:false,enumerable:false});a.id='named';own=Object.getOwnPropertyDescriptor(list,'named');if(own.value!==undefined||own.writable||!Object.hasOwn(list,'named')||Object.prototype.propertyIsEnumerable.call(list,'named'))throw 'own undefined';
for(var key of ['length','item','namedItem','constructor','toString']){a.id=key;if(Object.getOwnPropertyDescriptor(list,key)!==undefined||Object.hasOwn(list,key))throw 'inherited names';}
"#);}
#[test]
fn collection_scalar_reflection_key_conversion_reentry_and_abrupt_effects(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p'),b=owner.createElement('p');owner.body.appendChild(a);owner.body.appendChild(b);a.id='named';b.setAttribute('name','named');var list=owner.body.children,calls=0,key={toString:function(){calls++;a.id='changed';return 'named';}};if(Object.getOwnPropertyDescriptor(list,key).value!==b||calls!==1)throw 'convert then live descriptor';var marker={},caught;try{Object.hasOwn(list,{toString:function(){b.setAttribute('name','committed');throw marker;}});}catch(e){caught=e;}if(caught!==marker||b.getAttribute('name')!=='committed')throw 'abrupt author effects';
"#);}
#[test]
fn collection_scalar_reflection_work_copy_deadline_refusal_and_recovery(){
 for expression in ["Object.getOwnPropertyDescriptor(list,'named')","Object.hasOwn(list,'named')"]{for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var list=owner.body.children;");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);if mode==0{p.state.host_work=0;}else if mode==1{p.state.copy_work=0;}else{p.state.execution_deadline=Some(Instant::now());}let error=p.runtime.execute(expression,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==0{"work"}else if mode==1{"work"}else{"computation time"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(Object.getOwnPropertyDescriptor(list,'named').value!==a||!Object.hasOwn(list,'named'))throw 'scalar recovery';");}}
}
#[test]
fn collection_scalar_reflection_saved_child_owner_refusal_and_recovery(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var saved=frame.contentWindow.Object.getOwnPropertyDescriptor,has=frame.contentWindow.Object.hasOwn,owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var list=owner.body.children;if(saved(list,'named').value!==a||!has(list,'named'))throw 'borrowed scalar reflection';");
 p.set_location(&crate::navigation::address("https://foreign-collection.test/source",&crate::navigation::Location::home()).unwrap());for expression in ["saved(list,'named')","has(list,'named')"]{p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute(expression,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}
 p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(saved(list,'named').value!==a||!has(list,'named'))throw 'scalar owner recovery';");
}
#[test]
fn collection_scalar_reflection_definition_refusal_conversion_and_existing_own(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p');owner.body.appendChild(a);a.id='named';var list=owner.body.children,P=HTMLCollection.prototype,caught=0,calls=0,desc={get value(){calls++;a.id='introduced';return 7;}};
try{Object.defineProperty(list,'introduced',desc);}catch(e){if(e instanceof TypeError)caught++;}if(caught!==1||calls!==1||a.id!=='introduced'||Object.getOwnPropertyDescriptor(list,'introduced').value!==a)throw 'convert descriptor then recheck native';
P.introduced=undefined;try{Object.defineProperty(list,'introduced',{value:2});}catch(e){if(e instanceof TypeError)caught++;}delete P.introduced;if(caught!==2||Object.getOwnPropertyDescriptor(list,'introduced').value!==a)throw 'hidden native still refuses definition';
if(Object.defineProperty(list,'author',{value:3,writable:true,configurable:true})!==list)throw 'target identity';a.id='author';Object.defineProperty(list,'author',{value:4});if(Object.getOwnPropertyDescriptor(list,'author').value!==4)throw 'existing own update';if(list.author!==4)throw 'ordinary own read';list.author=5;if(list.author!==5||Object.getOwnPropertyDescriptor(list,'author').value!==5)throw 'ordinary own assignment';var copy=Object.assign({},list);if(copy.author!==undefined)throw 'nonenumerable expando copied';Object.defineProperty(list,'author',{enumerable:true});copy=Object.assign({},list);if(copy.author!==5)throw 'enumerable expando omitted';if(!(delete list.author)||Object.getOwnPropertyDescriptor(list,'author').value!==a)throw 'ordinary deletion restores native';Object.defineProperty(list,'fixed',{value:8});a.id='fixed';var refused=false;try{(function(){'use strict';delete list.fixed;})();}catch(e){refused=e instanceof TypeError;}if(!refused||list.fixed!==8)throw 'fixed ordinary deletion';
var marker={},abrupt;try{Object.defineProperty(list,'another',{get enumerable(){a.id='committed';throw marker;}});}catch(e){abrupt=e;}if(abrupt!==marker||a.id!=='committed'||Object.hasOwn(list,'another'))throw 'descriptor abrupt author effect';
"#);}
fn fixture()->(Document,Forms,Page){
    let mut doc=crate::html::parse("<!doctype html><html><body><div id=host><img id='A�z'><img id=literal name='A�z'></div></body></html>");doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);let mut page=Page::new();let location=crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap();page.set_location(&location);page.set_resource_base(&location);assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);(doc,forms,page)
}
fn run(doc:&mut Document,forms:&mut Forms,page:&mut Page,source:&str){page.runtime.execute(source,&mut Bridge{doc,forms,state:&mut page.state}).unwrap();}
#[test]
fn collection_named_exact_public_inert_id_name_order_and_live_updates(){
    let(mut doc,mut forms,mut page)=fixture();run(&mut doc,&mut forms,&mut page,r#"
var d=document.implementation.createHTMLDocument('owner'),a=d.createElement('p'),b=d.createElement('p'),c=d.createElement('p'),raw='A\ud800z';
d.body.appendChild(a);d.body.appendChild(b);d.body.appendChild(c);a.setAttribute('id',raw);b.setAttribute('name','A�z');c.setAttribute('id','A�z');var list=d.body.children,tag=d.getElementsByTagName('p'),saved=HTMLCollection.prototype.namedItem;
if(list.namedItem(raw)!==a||tag.namedItem(raw)!==a||saved.call(list,{toString:function(){return raw;}})!==a)throw 'exact raw ID';
if(list.namedItem('A�z')!==b||list['A�z']!==b||tag.namedItem('A�z')!==b)throw 'first exact ID or HTML name';
a.getAttributeNode('id').value='changed';c.setAttribute('name',raw);if(list.namedItem(raw)!==c||list.namedItem('changed')!==a)throw 'live records';
a.setAttributeNS(null,'id',raw);if(list.namedItem(raw)!==a)throw 'first exact update';d.body.removeChild(a);if(list.namedItem(raw)!==c||list.namedItem('')!==null||list.namedItem('absent')!==null)throw 'live removal and misses';
"#);}
#[test]
fn collection_named_exact_saved_conversion_brands_and_abrupt_effects(){
    let(mut doc,mut forms,mut page)=fixture();run(&mut doc,&mut forms,&mut page,r#"
var d=document.implementation.createHTMLDocument('owner'),p=d.createElement('p');d.body.appendChild(p);var list=d.body.children,f=HTMLCollection.prototype.namedItem,n=0,raw='A\udfffz';
if(f.name!=='namedItem'||f.length!==1)throw 'canonical metadata';
if(f.call(list,{toString:function(){n++;p.setAttribute('id',raw);return raw;}})!==p||n!==1)throw 'once conversion before live read';
var marker={},caught=false;try{f.call(list,{toString:function(){p.setAttribute('id','changed');throw marker;}});}catch(e){caught=e===marker;}if(!caught||list.namedItem('changed')!==p)throw 'abrupt author effect';
var count=0;try{f.call({}, {toString:function(){n++;return raw;}});}catch(e){if(e instanceof TypeError)count++;}try{f.call(list,Symbol());}catch(e){if(e instanceof TypeError)count++;}try{f.call(list);}catch(e){if(e instanceof TypeError)count++;}if(count!==3||n!==1)throw 'brand arity symbol';
p.setAttribute('id','null');if(f.call(list,null)!==p)throw 'null conversion';p.setAttribute('id','undefined');if(f.call(list,undefined)!==p)throw 'undefined conversion';
"#);}
#[test]
fn collection_named_exact_main_and_image_native_raw_records_skip_projection_aliases(){
    let(mut doc,mut forms,mut page)=fixture();let image=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("A�z")).unwrap();
    let NodeKind::Element{attrs,..}=&mut doc.nodes[image].kind else{unreachable!()};attrs.iter_mut().find(|a|a.name.html_is("id")).unwrap().value=DomString::from_units(&[65,0xd800,122],4096).unwrap();
    run(&mut doc,&mut forms,&mut page,r#"
var first=document.images[0],literal=document.getElementById('literal'),raw='A\ud800z',list=document.getElementById('host').children,f=HTMLCollection.prototype.namedItem;
if(list.namedItem(raw)!==first||document.getElementsByTagName('img').namedItem(raw)!==first||document.images.namedItem(raw)!==first||f.call(document.images,raw)!==first)throw 'actual raw node';
if(list.namedItem('A�z')!==literal||list['A�z']!==literal||document.images.namedItem('A�z')!==literal||document.images['A�z']!==literal)throw 'literal name skips raw alias';
"#);}
#[test]
fn collection_named_exact_saved_child_origin_precedes_conversion_and_recovers(){
    let(mut doc,mut forms,mut page)=fixture();run(&mut doc,&mut forms,&mut page,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var f=frame.contentWindow.HTMLCollection.prototype.namedItem,d=document.implementation.createHTMLDocument('owner'),p=d.createElement('p'),raw='A\\ud800z',calls=0;d.body.appendChild(p);p.setAttribute('id',raw);var list=d.body.children;if(f.call(list,raw)!==p)throw 'same origin borrowed';");
    page.set_location(&crate::navigation::address("https://foreign-collection.test/source",&crate::navigation::Location::home()).unwrap());page.begin_job();let nodes=format!("{:?}",doc.nodes);let commits=page.state.dom_commits;
    let error=page.runtime.execute("f.call(list,{toString:function(){calls++;return raw;}})",&mut Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!(format!("{:?}",doc.nodes),nodes);assert_eq!(page.state.dom_commits,commits);
    page.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());page.begin_job();run(&mut doc,&mut forms,&mut page,"if(calls!==0||f.call(list,raw)!==p)throw 'fresh origin recovery';");
}
#[test]
fn collection_named_exact_native_work_copy_refusal_preserves_records_and_recovers(){
    let(mut doc,mut forms,mut page)=fixture();run(&mut doc,&mut forms,&mut page,"var d=document.implementation.createHTMLDocument('owner'),p=d.createElement('p'),raw='A\\ud800z';d.body.appendChild(p);p.setAttribute('id',raw);var list=d.body.children;");
    let nodes=format!("{:?}",doc.nodes);let commits=page.state.dom_commits;let retained=page.state.retained;
    for mode in 0..2{page.begin_job();if mode==0{page.state.host_work=0;}else{page.state.copy_work=0;}let error=page.runtime.execute("list.namedItem(raw)",&mut Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}).unwrap_err();assert!(error.contains("work")||error.contains("allowance"),"{error}");assert_eq!(format!("{:?}",doc.nodes),nodes);assert_eq!(page.state.dom_commits,commits);assert_eq!(page.state.retained,retained);}
    page.begin_job();run(&mut doc,&mut forms,&mut page,"if(list.namedItem(raw)!==p||p.getAttribute('id')!==raw)throw 'fresh exact recovery';");
}

#[test]
fn collection_named_exact_borrowed_match_needs_no_copy_headroom_and_keeps_key_limit(){
    let(mut doc,mut forms,mut page)=fixture();let image=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("A�z")).unwrap();let units=[65,0xd800,122];
    let NodeKind::Element{attrs,..}=&mut doc.nodes[image].kind else{unreachable!()};attrs.iter_mut().find(|a|a.name.html_is("id")).unwrap().value=DomString::from_units(&units,4096).unwrap();
    let nodes=format!("{:?}",doc.nodes);let retained=page.state.retained;let limit=page.state.retained_limit;
    {let mut bridge=Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state};bridge.state.host_work=0;
    assert!(bridge.collection_element_named_match(node_handle(image),crate::dom_string::DomStringRef::Raw(&units)).unwrap_err().contains("work"));
    bridge.state.host_work=bridge.state.limits.host_work;bridge.state.copy_work=0;bridge.state.retained_limit=retained;
    assert!(bridge.collection_element_named_match(node_handle(image),crate::dom_string::DomStringRef::Raw(&units)).unwrap());assert_eq!(bridge.state.retained,retained);}
    assert_eq!(format!("{:?}",doc.nodes),nodes);page.state.retained_limit=limit;page.begin_job();
    run(&mut doc,&mut forms,&mut page,"var d=document.implementation.createHTMLDocument('owner'),p=d.createElement('p'),raw='A\\ud800z';d.body.appendChild(p);p.setAttribute('id',raw);var list=d.body.children;");
    let strings=page.state.limits.host.string_bytes;
    for source in ["list.namedItem(raw)","document.images.namedItem(raw)"]{page.begin_job();page.state.limits.host.string_bytes=4;let error=page.runtime.execute(source,&mut Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}).unwrap_err();assert!(error.contains("string allowance"),"{error}");page.state.limits.host.string_bytes=strings;}
    page.begin_job();run(&mut doc,&mut forms,&mut page,"if(list.namedItem(raw)!==p||document.images.namedItem(raw)!==document.images[0])throw 'fresh bounded lookup';");
}


#[test]
fn collection_raw_named_live_main_inert_foreign_names_and_exact_units(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var raw='A\ud800z';
for(var owner of [document,document.implementation.createHTMLDocument('owner'),document.implementation.createDocument(null,'root')]){
 var root=owner.createElement('div'),foreign=owner.createElementNS('http://www.w3.org/2000/svg','svg'),a=owner.createElementNS('http://www.w3.org/1999/xhtml','p'),b=owner.createElementNS('http://www.w3.org/1999/xhtml','p');root.appendChild(foreign);root.appendChild(a);root.appendChild(b);a.setAttribute('id',raw);b.setAttribute('name',raw);
 var children=root.children,tags=root.getElementsByTagName('*');for(var list of [children,tags]){if(list[raw]!==a||list[raw]!==list.namedItem(raw)||list[0]!==foreign)throw 'native exact first name';}
 a.setAttribute('id','changed');if(children[raw]!==b||tags[raw]!==b)throw 'live ID update';root.removeChild(foreign);if(children[raw]!==b||tags[raw]!==b)throw 'live membership';b.setAttribute('name','A�z');if(children[raw]!==undefined||children['A�z']!==b||children[Symbol('absent')]!==undefined)throw 'no scalar alias';
}
"#);}
#[test]
fn collection_raw_named_own_prototype_precedence_accessors_and_restoration(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='P\udfffz';owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children,P=HTMLCollection.prototype,calls=0,marker={};
node.setAttribute('id','parked');list[raw]='own';node.setAttribute('id',raw);if(list[raw]!=='own')throw 'ordinary own wins';delete list[raw];if(list[raw]!==node)throw 'own deletion restores native';
Object.defineProperty(P,raw,{configurable:true,get:function(){if(this!==list)throw 'prototype accessor receiver';calls++;return marker;}});if(list[raw]!==marker||calls!==1)throw 'prototype accessor precedence';delete P[raw];if(list[raw]!==node||calls!==1)throw 'prototype deletion restores native';
node.setAttribute('id','parked');Object.defineProperty(list,raw,{configurable:true,get:function(){if(this!==list)throw 'own accessor receiver';throw marker;}});node.setAttribute('id',raw);var caught;try{list[raw];}catch(e){caught=e;}if(caught!==marker)throw 'own abrupt identity';delete list[raw];
var parent=Object.getPrototypeOf(P),custom=Object.create(parent);custom[raw]='custom';Object.setPrototypeOf(P,custom);if(list[raw]!=='custom')throw 'actual ordinary prototype chain';delete custom[raw];if(list[raw]!==node)throw 'custom deletion restores native';Object.setPrototypeOf(P,parent);var symbol=Symbol('own');list[symbol]=9;if(list[symbol]!==9||list[0]!==node)throw 'ordinary symbols and index';
"#);p.begin_job();let error=p.runtime.execute("Object.setPrototypeOf(list,{});",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("Native host object prototypes cannot be changed"),"{error}");p.begin_job();run(&mut d,&mut f,&mut p,"if(list[raw]!==node||list[0]!==node)throw 'native prototype refusal recovery';");}
#[test]
fn collection_raw_named_key_conversion_reentry_and_abrupt_effects(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),root=owner.body,a=owner.createElement('p'),b=owner.createElement('p'),raw='R\ud800z';root.appendChild(a);root.appendChild(b);a.setAttribute('id',raw);b.setAttribute('name',raw);var list=root.children,calls=0,key={toString:function(){calls++;a.setAttribute('id','changed');return raw;}};
if(list[key]!==b||calls!==1)throw 'convert once before live lookup';var marker={},bad={toString:function(){b.setAttribute('name','committed');throw marker;}},caught;try{list[bad];}catch(e){caught=e;}if(caught!==marker||b.getAttribute('name')!=='committed'||list[raw]!==undefined)throw 'prior author effect retained';
"#);}
#[test]
fn collection_raw_named_work_copy_deadline_refusal_preserves_native_state_and_recovers(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='R\\ud800z';owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children;");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);if mode==0{p.state.host_work=0;}else if mode==1{p.state.copy_work=0;}else{p.state.execution_deadline=Some(Instant::now());}let error=p.runtime.execute("list[raw];",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==0{"DOM work"}else if mode==1{"DOM string work"}else{"computation time"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(list[raw]!==node||list.namedItem(raw)!==node)throw 'lookup recovery';");}
}

#[test]
fn collection_raw_named_foreign_native_fixture_keeps_id_and_html_name_distinct(){
 let mut d=crate::html::parse("<!doctype html><body><svg name=placeholder></svg><svg id=placeholder></svg><p id=placeholder></p></body>");
 for node in &mut d.nodes{if let NodeKind::Element{attrs,..}=&mut node.kind{for attr in attrs{if attr.value=="placeholder"{attr.value=DomString::from_units(&[65,0xd800,122],4096).unwrap();}}}}
 d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);run(&mut d,&mut f,&mut p,r#"var raw='A\ud800z',svg=document.getElementsByTagName('svg'),native=svg[1],html=document.getElementsByTagName('p')[0],children=document.body.children,tags=document.getElementsByTagName('*');if(children[raw]!==native||tags[raw]!==native)throw 'foreign ID and ignored foreign name';native.remove();if(children[raw]!==html||tags[raw]!==html||children.namedItem(raw)!==html)throw 'live native fixture membership';"#);
}
#[test]
fn collection_raw_named_saved_child_reader_origin_guard_and_recovery(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var read=frame.contentWindow.Function('list','key','return list[key];'),owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='A\ud800z';owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children;if(read(list,raw)!==node)throw 'same origin raw read';"#);
 p.set_location(&crate::navigation::address("https://foreign-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute("read(list,raw);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(read(list,raw)!==node)throw 'raw reader recovery';");
}

#[test]
fn collection_raw_reflect_native_data_and_actual_accessor_receivers(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='G\ud800z';owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children,P=HTMLCollection.prototype,calls=0,receiver={toString:function(){throw 'receiver converted';},valueOf:function(){throw 'receiver converted';}};Object.defineProperty(receiver,raw,{get:function(){throw 'receiver property read';}});
for(var r of [receiver,null,undefined,7,true,'primitive'])if(Reflect.get(list,raw,r)!==node)throw 'native data ignores receiver';
Object.defineProperty(P,raw,{configurable:true,get:function(){'use strict';calls++;return this;}});for(var r of [receiver,null,undefined,7,true,'primitive'])if(Reflect.get(list,raw,r)!==r)throw 'strict prototype receiver';if(Reflect.get(list,raw)!==list||Reflect.get(list,raw,undefined)!==undefined||calls!==8)throw 'omitted versus explicit receiver';delete P[raw];
node.setAttribute('id','parked');Object.defineProperty(list,raw,{configurable:true,get:function(){'use strict';return this;}});node.setAttribute('id',raw);if(Reflect.get(list,raw,receiver)!==receiver)throw 'own accessor receiver';delete list[raw];var marker={},caught;Object.defineProperty(P,raw,{configurable:true,get:function(){throw marker;}});try{Reflect.get(list,raw,receiver);}catch(e){caught=e;}if(caught!==marker)throw 'accessor abrupt identity';delete P[raw];if(Reflect.get(list,raw,receiver)!==node)throw 'native restored';
"#);}
#[test]
fn collection_raw_reflect_key_conversion_reentry_and_prior_author_effects(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p'),b=owner.createElement('p'),raw='K\udfffz';owner.body.appendChild(a);owner.body.appendChild(b);a.setAttribute('id',raw);b.setAttribute('name',raw);var list=owner.body.children,calls=0,r={},key={toString:function(){calls++;a.setAttribute('id','changed');return raw;}};if(Reflect.get(list,key,r)!==b||calls!==1)throw 'key conversion before native lookup';var marker={},bad={toString:function(){b.setAttribute('name','committed');throw marker;}},caught;try{Reflect.get(list,bad,r);}catch(e){caught=e;}if(caught!==marker||b.getAttribute('name')!=='committed'||Reflect.get(list,raw,r)!==undefined)throw 'abrupt prior author effect';
"#);}
#[test]
fn collection_raw_reflect_native_work_copy_deadline_refusal_and_recovery(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='C\ud800z';owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children;"#);p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);if mode==0{p.state.host_work=0;}else if mode==1{p.state.copy_work=0;}else{p.state.execution_deadline=Some(Instant::now());}let error=p.runtime.execute("Reflect.get(list,raw,{});",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==0{"DOM work"}else if mode==1{"DOM string work"}else{"computation time"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(Reflect.get(list,raw,{})!==node)throw 'native Reflect recovery';");}
}
#[test]
fn collection_raw_reflect_other_native_and_nonraw_receiver_restrictions_remain(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var node=document.createElement('p'),list=document.body.children;");for source in ["Reflect.get(node,'id',{});","Reflect.get(node,'nodeType',{});","Reflect.get(node,Symbol.toStringTag,{});"]{p.begin_job();let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("different receiver on a native target is not implemented"),"{error}");}p.begin_job();run(&mut d,&mut f,&mut p,"if(Reflect.get(list,'length')!==list.length||node.nodeType!==1)throw 'other native refusal recovery';");
}
#[test]
fn collection_raw_reflect_saved_child_owner_and_foreign_receiver_guards(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,read=w.Function('list','key','r','return Reflect.get(list,key,r);'),owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='S\ud800z',probe='P\ud800z',calls=0;owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children;if(read(list,raw,{})!==node)throw 'same origin native Reflect';Object.defineProperty(HTMLCollection.prototype,probe,{configurable:true,get:function(){calls++;return 'author';}});"#);
 p.set_location(&crate::navigation::address("https://foreign-reflect-collection.test/source",&crate::navigation::Location::home()).unwrap());let before=(format!("{:?}",d.nodes),p.state.dom_commits);for source in ["read(list,raw,{});","Reflect.get(list,raw,w);","Reflect.get(list,probe,w);"]{p.begin_job();let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(calls||read(list,raw,{})!==node)throw 'foreign receiver no callback and recovery';delete HTMLCollection.prototype[probe];");
}

#[test]
fn collection_raw_presence_live_native_names_and_ordinary_undefined_accessors(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p'),b=owner.createElement('p'),raw='I\ud800z',other='I\ud801z',literal='I�z';owner.body.appendChild(a);owner.body.appendChild(b);a.setAttribute('id',raw);b.setAttribute('name',other);var list=owner.body.children,tag=owner.getElementsByTagName('p');
if(!(raw in list)||!(raw in tag)||!(other in list)||(literal in list))throw 'native exact raw presence';
a.setAttribute('id','changed');if(raw in list)throw 'live id removal';b.setAttribute('name',raw);if(!(raw in list))throw 'live name addition';owner.body.removeChild(b);if(raw in list)throw 'live member removal';
Object.defineProperty(list,raw,{configurable:true,value:undefined});if(!(raw in list))throw 'own undefined presence';delete list[raw];
Object.defineProperty(HTMLCollection.prototype,raw,{configurable:true,get:function(){throw 'presence invoked getter';}});if(!(raw in list))throw 'prototype accessor presence';delete HTMLCollection.prototype[raw];if(raw in list)throw 'absent after author removal';
"#);
}
#[test]
fn collection_raw_presence_conversion_reentry_and_abrupt_prior_effects(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='K\ud800z';owner.body.appendChild(node);var list=owner.body.children,calls=0,key={toString:function(){calls++;node.setAttribute('id',raw);return raw;}};if(!(key in list)||calls!==1)throw 'converted once current native name';var marker={},bad={toString:function(){node.setAttribute('id','committed');throw marker;}};try{bad in list;throw 'missing abrupt';}catch(e){if(e!==marker)throw e;}if(node.id!=='committed'||raw in list)throw 'prior author commit';
"#);
}
#[test]
fn collection_raw_presence_work_copy_deadline_refusal_and_recovery(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='W\ud800z';owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children;"#);p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);if mode==0{p.state.host_work=0;}else if mode==1{p.state.copy_work=0;}else{p.state.execution_deadline=Some(Instant::now());}let error=p.runtime.execute("raw in list;",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==0{"DOM work"}else if mode==1{"DOM string work"}else{"computation time"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(!(raw in list))throw 'native presence recovery';");}
}
#[test]
fn collection_raw_presence_saved_child_owner_guard_and_recovery(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,read=w.Function('list','key','return key in list;'),owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='O\ud800z';owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children;if(!read(list,raw))throw 'same origin presence';"#);p.set_location(&crate::navigation::address("https://foreign-presence-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute("read(list,raw);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(!read(list,raw))throw 'presence owner recovery';");
}

#[test]
fn collection_raw_presence_absent_native_name_visits_proxy_has_once(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var owner=document.implementation.createHTMLDocument('owner'),raw='Q\ud800z',list=owner.body.children,base=Object.getPrototypeOf(HTMLCollection.prototype),calls=0,present=false,proxy=new Proxy(base,{has:function(target,key){if(key===raw){calls++;return present;}return key in target;}});Object.setPrototypeOf(HTMLCollection.prototype,proxy);if(raw in list||calls!==1)throw 'absent has once';present=true;calls=0;if(!(raw in list)||calls!==1)throw 'ordinary has once';Object.setPrototypeOf(HTMLCollection.prototype,base);if(raw in list)throw 'restored absence';"#);
}

#[test]
fn collection_raw_delete_visible_names_strict_sloppy_live_and_exact(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='D\ud800z',other='D\ud801z',literal='D�z';owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children,tag=owner.getElementsByTagName('p');if((delete list[raw])!==false||(delete tag[raw])!==false||list[raw]!==node||node.id!==raw)throw 'native visible refusal';if((delete list[other])!==true||(delete list[literal])!==true)throw 'exact absent succeeds';function strictDelete(){'use strict';return delete list[raw];}try{strictDelete();throw 'strict accepted';}catch(e){if(!(e instanceof TypeError))throw e;}if(list[raw]!==node)throw 'strict preserved native';node.setAttribute('id','changed');if((delete list[raw])!==true)throw 'live id absence';node.setAttribute('name',raw);if((delete list[raw])!==false)throw 'live name refusal';owner.body.removeChild(node);if((delete list[raw])!==true)throw 'live member absence';
"#);
}
#[test]
fn collection_raw_delete_ordinary_own_and_prototype_precedence_without_getters(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='O\ud800z',fixed='F\ud800z';owner.body.appendChild(node);var list=owner.body.children;Object.defineProperty(list,raw,{configurable:true,get:function(){throw 'own deletion invoked getter';}});node.setAttribute('id',raw);if((delete list[raw])!==true||list[raw]!==node||(delete list[raw])!==false)throw 'own removal reveals native';Object.defineProperty(HTMLCollection.prototype,raw,{configurable:true,get:function(){throw 'prototype deletion invoked getter';}});if((delete list[raw])!==true||list.namedItem(raw)!==node)throw 'hidden native ordinary deletion';delete HTMLCollection.prototype[raw];if((delete list[raw])!==false)throw 'native visible after prototype removal';Object.defineProperty(list,fixed,{configurable:false,value:undefined});node.setAttribute('id',fixed);if((delete list[fixed])!==false)throw 'fixed own refusal';function strictDelete(){'use strict';return delete list[fixed];}try{strictDelete();throw 'fixed accepted';}catch(e){if(!(e instanceof TypeError))throw e;}if(!(fixed in list)||node.id!==fixed)throw 'fixed own preserved';
"#);
}
#[test]
fn collection_raw_delete_conversion_reentry_and_abrupt_prior_effects(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='R\ud800z';owner.body.appendChild(node);var list=owner.body.children,calls=0,key={toString:function(){calls++;node.setAttribute('id',raw);return raw;}};if((delete list[key])!==false||calls!==1||list[raw]!==node)throw 'current name conversion once';var marker={},bad={toString:function(){node.setAttribute('id','committed');throw marker;}};try{delete list[bad];throw 'missing abrupt';}catch(e){if(e!==marker)throw e;}if(node.id!=='committed'||(delete list[raw])!==true)throw 'prior author commit';
"#);
}
#[test]
fn collection_raw_delete_work_copy_deadline_refusal_and_recovery(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='W\ud800z';owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children;"#);p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);if mode==0{p.state.host_work=0;}else if mode==1{p.state.copy_work=0;}else{p.state.execution_deadline=Some(Instant::now());}let error=p.runtime.execute("delete list[raw];",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==0{"DOM work"}else if mode==1{"DOM string work"}else{"computation time"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if((delete list[raw])!==false||list[raw]!==node)throw 'native deletion recovery';");}
}
#[test]
fn collection_raw_delete_saved_child_owner_guard_and_recovery(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,remove=w.Function('list','key','return delete list[key];'),owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='C\ud800z';owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children;if(remove(list,raw)!==false)throw 'same origin deletion refusal';"#);p.set_location(&crate::navigation::address("https://foreign-delete-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute("remove(list,raw);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(remove(list,raw)!==false||list[raw]!==node)throw 'deletion owner recovery';");
}

#[test]
fn collection_raw_presence_isolation_descriptors_preserve_author_precedence(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='B\ud800z',own='E\ud800z';owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children,desc=Object.getOwnPropertyDescriptor(list,raw);if(desc!==undefined&&(desc.value!==node||desc.writable!==false||desc.enumerable!==false||desc.configurable!==true))throw 'collection must not use dataset descriptor flags';Object.defineProperty(list,own,{value:'author',writable:false,enumerable:false,configurable:true});node.setAttribute('id',own);desc=Object.getOwnPropertyDescriptor(list,own);if(!desc||desc.value!=='author'||desc.writable!==false||desc.enumerable!==false||desc.configurable!==true)throw 'own descriptor before native';"#);
}
#[test]
fn collection_raw_presence_isolation_own_queries_do_not_count_hidden_native_names(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='H\ud800z',own='A\ud800z',calls=0;owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children;Object.defineProperty(HTMLCollection.prototype,raw,{configurable:true,get:function(){calls++;throw 'own query getter';}});if(Object.hasOwn(list,raw)||Object.prototype.hasOwnProperty.call(list,raw)||calls)throw 'prototype-hidden name not own';delete HTMLCollection.prototype[raw];Object.defineProperty(list,own,{configurable:true,value:undefined});if(!Object.hasOwn(list,own)||!Object.prototype.hasOwnProperty.call(list,own))throw 'ordinary undefined own';"#);
}

#[test]
fn collection_raw_reflection_native_flags_own_predicates_live_and_exact(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),a=owner.createElement('p'),b=owner.createElement('p'),raw='D\ud800z',other='D\ud801z',literal='D�z';owner.body.appendChild(a);owner.body.appendChild(b);a.setAttribute('id',raw);b.setAttribute('name',other);var list=owner.body.children,tag=owner.getElementsByTagName('p');function check(c,k,n){var x=Object.getOwnPropertyDescriptor(c,k);if(!x||x.value!==n||x.writable!==false||x.enumerable!==false||x.configurable!==true||!Object.hasOwn(c,k)||!Object.prototype.hasOwnProperty.call(c,k)||Object.prototype.propertyIsEnumerable.call(c,k))throw 'native raw own data contract';}check(list,raw,a);check(tag,other,b);if(Object.hasOwn(list,literal)||Object.getOwnPropertyDescriptor(list,literal)!==undefined)throw 'no replacement alias';a.setAttribute('id','changed');if(Object.hasOwn(list,raw)||Object.getOwnPropertyDescriptor(list,raw)!==undefined)throw 'live old key absent';b.setAttribute('name',raw);check(list,raw,b);owner.body.removeChild(b);if(Object.hasOwn(list,raw))throw 'live removed name';
"#);
}
#[test]
fn collection_raw_reflection_ordinary_descriptors_and_hidden_native_precedence(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='O\ud800z',calls=0,marker={},getter=function(){calls++;return marker;};owner.body.appendChild(node);var list=owner.body.children;Object.defineProperty(list,raw,{configurable:true,enumerable:true,get:getter});node.setAttribute('id',raw);var x=Object.getOwnPropertyDescriptor(list,raw);if(!x||x.get!==getter||x.enumerable!==true||x.configurable!==true||calls||!Object.hasOwn(list,raw)||!Object.prototype.propertyIsEnumerable.call(list,raw))throw 'ordinary accessor descriptor first';delete list[raw];Object.defineProperty(HTMLCollection.prototype,raw,{configurable:true,get:getter});if(Object.getOwnPropertyDescriptor(list,raw)!==undefined||Object.hasOwn(list,raw)||Object.prototype.propertyIsEnumerable.call(list,raw)||calls)throw 'prototype hides native own property';delete HTMLCollection.prototype[raw];x=Object.getOwnPropertyDescriptor(list,raw);if(!x||x.value!==node||calls)throw 'native descriptor restored';
"#);
}
#[test]
fn collection_raw_reflection_assignment_and_definition_native_readonly_with_setters(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='W\ud800z',own='E\ud800z',calls=0,poison={toString:function(){throw 'value converted';}};owner.body.appendChild(node);var list=owner.body.children;Object.defineProperty(list,own,{configurable:true,writable:true,value:1});node.setAttribute('id',raw);list[raw]=poison;if(list[raw]!==node)throw 'sloppy native assignment ignored';function strictWrite(){'use strict';list[raw]=poison;}try{strictWrite();throw 'strict write accepted';}catch(e){if(!(e instanceof TypeError))throw e;}try{Object.defineProperty(list,raw,{value:poison});throw 'native definition accepted';}catch(e){if(!(e instanceof TypeError))throw e;}
Object.defineProperty(HTMLCollection.prototype,raw,{configurable:true,writable:true,value:'prototype'});list[raw]=poison;if(Object.hasOwn(list,raw)||HTMLCollection.prototype[raw]!=='prototype'||list.namedItem(raw)!==node)throw 'writable prototype cannot permit native definition';try{strictWrite();throw 'hidden supported strict write accepted';}catch(e){if(!(e instanceof TypeError))throw e;}delete HTMLCollection.prototype[raw];Object.defineProperty(HTMLCollection.prototype,raw,{configurable:true,set:function(v){if(this!==list||v!==poison)throw 'setter receiver/value';calls++;}});list[raw]=poison;if(calls!==1||Object.hasOwn(list,raw))throw 'inherited setter retained';try{Object.defineProperty(list,raw,{value:7});throw 'hidden supported name defined';}catch(e){if(!(e instanceof TypeError))throw e;}delete HTMLCollection.prototype[raw];node.setAttribute('id',own);list[own]=2;Object.defineProperty(list,own,{value:3});if(list[own]!==3)throw 'existing author own writable';delete list[own];if(list[own]!==node)throw 'native revealed after existing author own';
"#);
}
#[test]
fn collection_raw_reflection_definition_conversion_and_prior_commits(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='N\ud800z',extra='E\ud800z',order='',calls=0;owner.body.appendChild(node);var list=owner.body.children,descriptor={get value(){calls++;node.setAttribute('id',raw);return 7;}};try{Object.defineProperty(list,raw,descriptor);throw 'reentrant supported name defined';}catch(e){if(!(e instanceof TypeError))throw e;}if(calls!==1||node.id!==raw||list[raw]!==node)throw 'descriptor author effect retained';var specs={};Object.defineProperty(specs,extra,{enumerable:true,get:function(){order+='E';return{value:5,configurable:true};}});Object.defineProperty(specs,raw,{enumerable:true,get:function(){order+='N';return{get value(){order+='V';return 9;}};}});try{Object.defineProperties(list,specs);throw 'multiple native definition accepted';}catch(e){if(!(e instanceof TypeError))throw e;}if(order!=='ENV'||list[extra]!==5||list[raw]!==node)throw 'all conversions then prior committed definition';
"#);
}
#[test]
fn collection_raw_reflection_native_work_copy_deadline_refusal_and_recovery(){
 for query in ["Object.getOwnPropertyDescriptor(list,raw);","Object.hasOwn(list,raw);","list[raw]=7;","Object.defineProperty(list,raw,{value:7});"]{for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='B\ud800z';owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children;"#);p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);if mode==0{p.state.host_work=0;}else if mode==1{p.state.copy_work=0;}else{p.state.execution_deadline=Some(Instant::now());}let error=p.runtime.execute(query,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==0{"DOM work"}else if mode==1{"DOM string work"}else{"computation time"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(!Object.hasOwn(list,raw)||Object.getOwnPropertyDescriptor(list,raw).value!==node)throw 'native own query recovery';");}}
}
#[test]
fn collection_raw_reflection_saved_child_owner_refusal_and_recovery(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,read=w.Function('list','key','return Object.getOwnPropertyDescriptor(list,key).value;'),owns=w.Function('list','key','return Object.hasOwn(list,key);'),define=w.Function('list','key','return Object.defineProperty(list,key,{value:1});'),owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),raw='C\ud800z',other='A\ud800z';owner.body.appendChild(node);node.setAttribute('id',raw);var list=owner.body.children;if(read(list,raw)!==node||!owns(list,raw))throw 'same origin own reflection';"#);p.set_location(&crate::navigation::address("https://foreign-own-collection.test/source",&crate::navigation::Location::home()).unwrap());let before=(format!("{:?}",d.nodes),p.state.dom_commits);for source in ["read(list,raw);","owns(list,raw);","define(list,other);"]{p.begin_job();let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(read(list,raw)!==node||!owns(list,raw)||Object.hasOwn(list,other))throw 'own reflection owner recovery';");
}
