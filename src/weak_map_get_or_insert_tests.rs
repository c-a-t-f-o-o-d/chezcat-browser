//! Original weak insertion, owner validation and ephemeron witnesses.
use super::*;
use std::cell::Cell;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}

#[test]
fn weak_map_get_or_insert_metadata_brands_and_invalid_keys(){succeeds(r#"
for(var name of ['getOrInsert','getOrInsertComputed']){var f=WeakMap.prototype[name],d=Object.getOwnPropertyDescriptor(WeakMap.prototype,name);if(f.name!==name||f.length!==2||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';var caught;try{new f();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';for(var receiver of [null,undefined,{},new Map(),new WeakSet(),new Proxy({},{})]){caught=undefined;try{f.call(receiver,{},function(){throw 'callback';});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'brand';}if(WeakSet.prototype.getOrInsert!==undefined||WeakSet.prototype.getOrInsertComputed!==undefined)throw 'WeakSet pollution';
var m=new WeakMap(),calls=0;for(var key of [undefined,null,false,0,NaN,'key',Symbol.for('registered')]){for(var f of [WeakMap.prototype.getOrInsert,WeakMap.prototype.getOrInsertComputed]){var caught;try{f.call(m,key,function(){calls++;return 1;});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'invalid key';}}if(calls)throw 'invalid key callback';
"#);}

#[test]
fn weak_map_get_or_insert_identity_existing_undefined_and_no_coercion(){succeeds(r#"
var m=new WeakMap(),a={},b={},f=function(){},g=function(){},s=Symbol('s'),t=Symbol('s'),keys=[a,b,f,g,s,t,Symbol.iterator],calls=0;
for(var i=0;i<keys.length;i++){if(m.getOrInsert(keys[i],i)!==i)throw 'insert';}for(var i=0;i<keys.length;i++){if(m.getOrInsert(keys[i],99)!==i||m.getOrInsertComputed(keys[i],function(){calls++;})!==i)throw 'identity';}if(calls)throw 'hit callback';
var u={};if(m.getOrInsert(u,undefined)!==undefined||!m.has(u)||m.getOrInsertComputed(u,function(){throw 'skip';})!==undefined)throw 'existing undefined';for(var bad of [undefined,null,1,{},'callback']){var caught;try{m.getOrInsertComputed(u,bad);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'validation even hit';}
var poison={toString:function(){throw 'coercion';},valueOf:function(){throw 'coercion';},[Symbol.toPrimitive]:function(){throw 'coercion';}};if(m.getOrInsert(poison,8)!==8||m.getOrInsertComputed(poison,function(){throw 'skip';})!==8)throw 'no coercion';
"#);}

#[test]
fn weak_map_get_or_insert_computed_arguments_recheck_nested_and_throw_effects(){succeeds(r#"
var m=new WeakMap(),key={},out={},calls=0;var v=m.getOrInsertComputed(key,function(k){'use strict';calls++;if(this!==undefined||arguments.length!==1||k!==key)throw 'arguments';m.set(k,'temporary');return out;});if(v!==out||m.get(key)!==out||calls!==1)throw 'recheck';
var other={};if(m.getOrInsertComputed(other,function(k){m.set(k,1);m.delete(k);return 2;})!==2||m.get(other)!==2)throw 'delete';var nested={};if(m.getOrInsertComputed(nested,function(k){if(m.getOrInsertComputed(k,function(){return 'inner';})!=='inner')throw 'inner';return 'outer';})!=='outer'||m.get(nested)!=='outer')throw 'nested';
var fail={},marker={},published,caught;try{m.getOrInsertComputed(fail,function(k){published={kept:7};m.set(k,'author');throw marker;});}catch(e){caught=e;}if(caught!==marker||published.kept!==7||m.get(fail)!=='author')throw 'prior effects';if(m.getOrInsertComputed({},function(){return 5;})!==5)throw 'fresh';
"#);}

#[test]
fn weak_map_get_or_insert_native_operations_ignore_overridden_methods(){succeeds(r#"
var f=WeakMap.prototype.getOrInsert,c=WeakMap.prototype.getOrInsertComputed,ctor=WeakMap,get=WeakMap.prototype.get,set=WeakMap.prototype.set,has=WeakMap.prototype.has,m=new WeakMap(),a={},b={},calls=0;
for(var name of ['get','set','has'])Object.defineProperty(WeakMap.prototype,name,{get:function(){calls++;throw 'method hook';},configurable:true});WeakMap=function(){throw 'constructor';};if(f.call(m,a,1)!==1||c.call(m,b,function(){return 2;})!==2||c.call(m,a,function(){throw 'hit';})!==1)throw 'native';WeakMap=ctor;Object.defineProperty(WeakMap.prototype,'get',{value:get,writable:true,configurable:true});Object.defineProperty(WeakMap.prototype,'set',{value:set,writable:true,configurable:true});Object.defineProperty(WeakMap.prototype,'has',{value:has,writable:true,configurable:true});if(calls||m.get(a)!==1||m.get(b)!==2)throw 'hooks';
"#);}

#[test]
fn weak_map_get_or_insert_owner_is_checked_before_callback_and_after_author_code(){
    struct OwnerHost{allow:Cell<bool>,checks:Cell<usize>,calls:usize}
    impl Host for OwnerHost{
        fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("key get")}
        fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("key set")}
        fn call(&mut self,_:u32,method:&str,args:&[Value])->Result<Value,String>{assert_eq!(method,"deny");assert!(matches!(args,[Value::Host(50)]));self.calls+=1;self.allow.set(false);Ok(Value::Number(9.0))}
        fn native_access_owner(&self,h:u32)->Option<u32>{if h==50{Some(2)}else{None}}
        fn validate_window_access(&self,caller:Option<u32>,owner:u32)->Result<(),String>{assert_eq!((caller,owner),(Some(1),2));self.checks.set(self.checks.get()+1);if self.allow.get(){Ok(())}else{Err("native owner denied".into())}}
    }
    let mut r=Runtime::for_test();let mut h=OwnerHost{allow:Cell::new(true),checks:Cell::new(0),calls:0};r.native_access_caller=Some(Some(1));
    let map=r.construct_collection(Kind::WeakMap,&[],None,&mut h).unwrap();let callback=r.host_function(99,"deny").unwrap();let before=(r.host_objects.len(),r.native_expando_owners.len());
    r.weak_map_method("getOrInsert",&[Value::Host(50),Value::Number(1.0)],map.clone(),&mut h).unwrap();
    assert!(matches!(r.weak_map_method("getOrInsertComputed",&[Value::Host(50),callback.clone()],map.clone(),&mut h).unwrap(),Value::Number(n) if n==1.0));assert_eq!(h.calls,0);
    h.allow.set(false);let entries=r.collection_entries;
    for method in ["getOrInsert","getOrInsertComputed"]{let error=r.weak_map_method(method,&[Value::Host(50),callback.clone()],map.clone(),&mut h).unwrap_err();assert!(error.message.contains("native owner denied"));assert_eq!(r.collection_entries,entries);assert_eq!(h.calls,0);}
    let checks=h.checks.get();assert!(r.weak_map_method("getOrInsertComputed",&[Value::Host(50),callback.clone()],Value::Null,&mut h).is_err());assert_eq!(h.checks.get(),checks);
    h.allow.set(true);r.weak_map_method("delete",&[Value::Host(50)],map.clone(),&mut h).unwrap();
    let error=r.weak_map_method("getOrInsertComputed",&[Value::Host(50),callback],map.clone(),&mut h).unwrap_err();assert!(error.message.contains("native owner denied"));assert_eq!(h.calls,1);assert_eq!(r.collection_entries,0);assert_eq!((r.host_objects.len(),r.native_expando_owners.len()),before);assert!(r.transient_registration_is_empty());
    h.allow.set(true);assert!(matches!(r.weak_map_method("getOrInsert",&[Value::Host(50),Value::Number(3.0)],map,&mut h).unwrap(),Value::Number(n) if n==3.0));
}

#[test]
fn weak_map_get_or_insert_entry_guard_hit_skip_and_callback_recheck(){
    let mut r=Runtime::for_test();r.execute("var wi=new WeakMap(),wc=new WeakMap(),wk={},wx={},wy={},wCalls=0,wPublished;wi.set(wk,undefined);",&mut NoHost).unwrap();let cap=r.limits.test_collection_entries;r.limits.test_collection_entries=Some((1,16384));
    r.execute("if(wi.getOrInsert(wk,4)!==undefined||wi.getOrInsertComputed(wk,function(){throw 'skip';})!==undefined)throw 'hit';if(wc.getOrInsertComputed(wx,function(k){wc.set(k,1);return 9;})!==9||wc.get(wx)!==9)throw 'recheck at cap';",&mut NoHost).unwrap();
    let error=r.execute("wi.getOrInsertComputed(wy,function(){wCalls++;wPublished={kept:7};return 8;});",&mut NoHost).unwrap_err();assert!(error.contains("Collection entry limit"),"{error}");assert!(r.transient_registration_is_empty());r.limits.test_collection_entries=cap;
    r.execute("if(wCalls!==1||wPublished.kept!==7||wi.has(wy))throw 'prior effects';if(wi.getOrInsert(wy,3)!==3)throw 'fresh';",&mut NoHost).unwrap();
}

#[test]
fn weak_map_get_or_insert_work_step_deadline_retained_refusals_recover(){
    for mode in 0..4{
        let mut r=Runtime::for_test();r.begin_job();let map=r.construct_collection(Kind::WeakMap,&[],None,&mut NoHost).unwrap();let key=Value::Object(r.new_object(None).unwrap());let before=r.value_bytes;let retained=r.limits.heap.retained_values;r.begin_job();
        if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else if mode==2{r.steps=256;r.job_deadline=std::time::Instant::now();}else{r.limits.heap.retained_values=before;}
        let error=r.weak_map_method("getOrInsert",&[key.clone(),Value::String("value".into())],map.clone(),&mut NoHost).unwrap_err();assert!(error.exception.is_none(),"{}",error.message);assert_eq!(r.collection_entries,0);assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());
        r.limits.heap.retained_values=retained;r.begin_job();assert!(matches!(r.weak_map_method("getOrInsert",&[key,Value::Number(3.0)],map,&mut NoHost).unwrap(),Value::Number(n) if n==3.0));
    }
}

#[test]
fn weak_map_get_or_insert_dead_key_sweep_precedes_actual_function_slot_reuse(){
    let mut r=Runtime::new();r.execute("var wm=new WeakMap(),holder={};holder.key=function(){return 11;};wm.getOrInsert(holder.key,'original payload');0;",&mut NoHost).unwrap();
    let Value::Object(map)=r.binding_value(r.global_environment,"wm").unwrap() else{panic!("map")};let Value::Object(holder)=r.binding_value(r.global_environment,"holder").unwrap() else{panic!("holder")};let Value::Function(key)=r.own_property(holder,"key").unwrap() else{panic!("key")};
    r.execute("holder.key=null;0;",&mut NoHost).unwrap();r.retire_proven_inactive_candidate(key).unwrap();assert_eq!(r.objects[map].collection.as_ref().unwrap().weak_slot_count(),0);let replacement=r.native_function(Builtin::IsNaN,"replacement").unwrap();assert!(matches!(replacement,Value::Function(id) if id==key));r.define_global("replacement",replacement).unwrap();
    r.execute("if(wm.has(replacement)||wm.get(replacement)!==undefined)throw 'reused key';var live={};var value=wm.getOrInsertComputed(live,function(){return function(){return 7;};});value=null;0;",&mut NoHost).unwrap();
    assert_eq!(r.execute("wm.get(live)();",&mut NoHost).unwrap().to_number(),7.0);assert!(r.transient_registration_is_empty());
}

#[test]
fn weak_map_get_or_insert_computed_value_key_cycle_cannot_seed_itself(){
    let mut r=Runtime::new();r.execute("var wm=new WeakMap();function cycle(){var key={},cell={};cell.fn=function(){return key;};wm.getOrInsertComputed(key,function(){return cell.fn;});}cycle();0;",&mut NoHost).unwrap();
    let Value::Object(map)=r.binding_value(r.global_environment,"wm").unwrap() else{panic!("map")};let candidate=*r.object_assigned_closures.iter().next().unwrap();let graph=r.mark_scope_candidate_comparison(true).unwrap();assert!(!graph.functions[candidate],"weak value-to-key cycle cannot become a root");r.retire_proven_inactive_candidate(candidate).unwrap();assert_eq!(r.objects[map].collection.as_ref().unwrap().weak_slot_count(),0);assert!(!r.function_is_occupied(candidate));assert!(r.transient_registration_is_empty());
}
