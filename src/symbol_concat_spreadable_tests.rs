//! Original well-known concat symbol metadata, identity and realm witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn symbol_concat_spreadable_metadata_description_and_registry_distinction(){
 check(r#"var key=Symbol.isConcatSpreadable;if(typeof key!=='symbol'||key.description!=='Symbol.isConcatSpreadable'||key.toString()!=='Symbol(Symbol.isConcatSpreadable)'||Object(key).valueOf()!==key)throw 'metadata';if(Symbol.keyFor(key)!==undefined||Symbol('Symbol.isConcatSpreadable')===key||Symbol.for('Symbol.isConcatSpreadable')===key||Symbol.for('Symbol.isConcatSpreadable')!==Symbol.for('Symbol.isConcatSpreadable'))throw 'identity/registry';if(key===Symbol.iterator||key===Symbol.species||key===Symbol.toPrimitive||key===Symbol.toStringTag)throw 'other well-known identity';"#);
}
#[test]
fn symbol_concat_spreadable_immutable_descriptor_refused_writes_delete_and_definition(){
 check(r#"var key=Symbol.isConcatSpreadable,other=Symbol('other'),d=Object.getOwnPropertyDescriptor(Symbol,'isConcatSpreadable');if(!d||d.value!==key||d.writable||d.enumerable||d.configurable||Object.hasOwn(d,'get'))throw 'data descriptor';if(Reflect.set(Symbol,'isConcatSpreadable',other)||Reflect.deleteProperty(Symbol,'isConcatSpreadable')||Reflect.defineProperty(Symbol,'isConcatSpreadable',{value:other})||!Reflect.defineProperty(Symbol,'isConcatSpreadable',{value:key})||Symbol.isConcatSpreadable!==key)throw 'reflect refusal';Symbol.isConcatSpreadable=other;if(delete Symbol.isConcatSpreadable)throw 'non-strict delete';function write(){'use strict';Symbol.isConcatSpreadable=other;}function remove(){'use strict';delete Symbol.isConcatSpreadable;}for(var action of [write,remove,function(){Object.defineProperty(Symbol,'isConcatSpreadable',{writable:true});}]){var caught=undefined;try{action();}catch(e){caught=e;}if(!(caught instanceof TypeError)||Symbol.isConcatSpreadable!==key)throw 'throwing refusal';}if(Object.keys(Symbol).indexOf('isConcatSpreadable')!==-1)throw 'enumeration';"#);
}
#[test]
fn symbol_concat_spreadable_computed_property_accessors_copy_and_key_identity(){
 check(r#"var key=Symbol.isConcatSpreadable,holder={},raw={},stored,gets=0,sets=0;holder.isConcatSpreadable='named';Object.defineProperty(holder,key,{enumerable:true,configurable:true,get:function(){'use strict';if(this!==holder)throw 'Get receiver';gets++;return stored;},set:function(v){'use strict';if(this!==holder)throw 'Set receiver';sets++;stored=v;}});holder[key]=raw;if(holder[key]!==raw||sets!==1||gets!==1||holder.isConcatSpreadable!=='named'||Object.keys(holder).join(',')!=='isConcatSpreadable')throw 'computed access';var symbols=Object.getOwnPropertySymbols(holder),keys=Reflect.ownKeys(holder);if(symbols.length!==1||symbols[0]!==key||keys.length!==2||keys[0]!=='isConcatSpreadable'||keys[1]!==key)throw 'own keys';var copy=Object.assign({},holder),d=Object.getOwnPropertyDescriptor(copy,key);if(copy[key]!==raw||!d||!d.writable||!d.enumerable||!d.configurable||gets!==2||sets!==1)throw 'copy raw symbol property';"#);
}
#[test]
fn symbol_concat_spreadable_shared_agent_key_distinct_constructors_and_realm_descriptors(){
 let mut r=Runtime::for_capacity_test();let key=r.symbol_is_concat_spreadable;let count=r.symbols.len();let realm=r.allocate_intrinsic_realm().unwrap();assert_eq!(r.symbol_is_concat_spreadable,key);assert_eq!(r.symbols.len(),count);let symbol=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"Symbol")).unwrap();r.define_global("ChildSymbol",symbol).unwrap();r.execute(r#"var key=Symbol.isConcatSpreadable;if(ChildSymbol===Symbol||ChildSymbol.isConcatSpreadable!==key||ChildSymbol.keyFor(key)!==undefined||ChildSymbol('Symbol.isConcatSpreadable')===key||ChildSymbol.prototype.toString.call(key)!=='Symbol(Symbol.isConcatSpreadable)')throw 'agent shared key';var d=Object.getOwnPropertyDescriptor(ChildSymbol,'isConcatSpreadable');if(!d||d.value!==key||d.writable||d.enumerable||d.configurable||Reflect.deleteProperty(ChildSymbol,'isConcatSpreadable'))throw 'child descriptor';var holder={};holder[key]=7;if(holder[ChildSymbol.isConcatSpreadable]!==7)throw 'shared property identity';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert!(r.transient_registration_is_empty());
}
#[test]
fn symbol_concat_spreadable_retained_keys_and_parent_jobs_survive_realm_bootstrap(){
 let mut r=Runtime::for_capacity_test();r.execute("var key=Symbol.isConcatSpreadable,held={},jobs=0;held[key]={value:7};Promise.resolve().then(function(){if(Symbol.isConcatSpreadable!==key||held[key].value!==7)throw 'retained key';jobs++;});",&mut NoHost).unwrap();let count=r.symbols.len();assert!(r.has_microtasks());r.allocate_intrinsic_realm().unwrap();assert_eq!(r.symbols.len(),count);r.collect_environments();assert!(r.has_microtasks());assert!(r.microtask_checkpoint(&mut NoHost).unwrap().is_empty());r.begin_job();r.execute("if(jobs!==1||held[Symbol.isConcatSpreadable].value!==7||Object.getOwnPropertySymbols(held)[0]!==key)throw 'fresh retained key/job';",&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert!(r.transient_registration_is_empty());
}
