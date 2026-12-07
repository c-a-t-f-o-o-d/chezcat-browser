//! Original raw UTF-16 String iterator and consumer regression witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("string iteration must not read native state")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("string iteration must not write native state")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("string iteration must not call native state")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.eval_depth,0);}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}
#[test]
fn raw_string_iterator_exact_pairs_unmatched_units_and_consumers(){
 check(r#"var raw='A\ud800\ud83d\ude00\udfffZ',expected=['A','\ud800','\ud83d\ude00','\udfff','Z'];function exact(a){if(a.length!==5)throw 'count';for(var i=0;i<5;i++)if(a[i]!==expected[i])throw 'exact unit or pair';}exact(Array.from(raw));exact([...raw]);var loop=[];for(var v of raw)loop.push(v);exact(loop);exact(Array.from(new Set(raw)));var edges=['\ud800','\udfff','\ud800\ud800','\udfff\ud800','\ud800A','\ud83d\ude00\ud800','\ud800\ud83d\ude00'];var counts=[1,1,2,2,2,2,2];for(var i=0;i<edges.length;i++)if(Array.from(edges[i]).length!==counts[i])throw 'surrogate edge';if(Array.from('').length!==0||Array.from('A\ud83d\ude00Z').length!==3)throw 'scalar controls';"#);
}
#[test]
fn raw_string_iterator_explicit_next_brand_completion_and_own_result(){
 check(r#"var it='\ud800\ud83d\ude00\udfff'[Symbol.iterator](),next=it.next;if(it[Symbol.iterator]()!==it||Object.prototype.toString.call(it)!=='[object String Iterator]')throw 'iterator identity';var expected=['\ud800','\ud83d\ude00','\udfff'];for(var i=0;i<3;i++){var result=next.call(it);if(result.done!==false||result.value!==expected[i]||!Object.hasOwn(result,'done')||!Object.hasOwn(result,'value'))throw 'next value';}for(var j=0;j<3;j++){var done=it.next();if(done.done!==true||done.value!==undefined)throw 'sticky completion';}var caught;try{next.call({});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'brand';for(var invalid of [null,undefined,Symbol('x')]){caught=undefined;try{String.prototype[Symbol.iterator].call(invalid);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'invalid conversion';}"#);
}
#[test]
fn raw_string_iterator_observable_conversion_once_and_abrupt_identity(){
 check(r#"var reads=0,calls=0,raw='\ud800\ud83d\ude00',source={};Object.defineProperty(source,Symbol.toPrimitive,{get:function(){reads++;return function(hint){if(this!==source||hint!=='string'||arguments.length!==1)throw 'coercion args';calls++;return raw;};},configurable:true});var it=String.prototype[Symbol.iterator].call(source);if(reads!==1||calls!==1)throw 'factory conversion once';if(it.next().value!=='\ud800'||it.next().value!=='\ud83d\ude00'||!it.next().done||reads!==1||calls!==1)throw 'snapshot conversion';var marker={},caught;Object.defineProperty(source,Symbol.toPrimitive,{get:function(){throw marker;},configurable:true});try{String.prototype[Symbol.iterator].call(source);}catch(e){caught=e;}if(caught!==marker)throw 'getter abrupt';var bad={toString:function(){throw marker;}};caught=undefined;try{String.prototype[Symbol.iterator].call(bad);}catch(e){caught=e;}if(caught!==marker)throw 'fallback abrupt';"#);
}
#[test]
fn raw_string_iterator_callee_realm_and_array_mapper_caller_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for(name,key)in [("ChildArray","Array"),("ChildString","String"),("ChildObject","Object")]{let v=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,key)).unwrap();r.define_global(name,v).unwrap();}
 r.execute(r#"var raw='\ud800\ud83d\ude00X',it=ChildString.prototype[Symbol.iterator].call(raw),result=it.next();if(Object.getPrototypeOf(result)!==ChildObject.prototype||result.value!=='\ud800')throw 'callee next realm';var maps=0,marker={},out=ChildArray.from(raw,function(v,i){'use strict';if(this!==marker||Object.getPrototypeOf([])!==Array.prototype||arguments.length!==2)throw 'caller mapper';maps++;return v;},marker);if(Object.getPrototypeOf(out)!==ChildArray.prototype||out.length!==3||out[1]!=='\ud83d\ude00'||maps!==3||Object.getPrototypeOf({})!==Object.prototype)throw 'callee Array/caller restore';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);clean(&r);
}
#[test]
fn raw_string_iterator_real_storage_admission_and_completion_release(){
 let mut r=Runtime::for_capacity_test();let units=vec![0xd800;64];let bytes=units.len()*2;let retained=r.value_bytes;let objects=r.objects.len();let cap=r.limits.capacity.string_bytes;let heap=r.limits.heap.retained_values;
 r.limits.capacity.string_bytes=bytes-1;assert!(r.new_raw_string_iterator(units.clone()).is_err());assert_eq!(r.objects.len(),objects);assert_eq!(r.value_bytes,retained);r.limits.capacity.string_bytes=cap;
 r.limits.heap.retained_values=retained+bytes-1;assert!(r.new_raw_string_iterator(units.clone()).is_err());assert_eq!(r.objects.len(),objects);assert_eq!(r.value_bytes,retained);r.limits.heap.retained_values=heap;
 r.begin_job();r.copy_bytes=bytes-1;assert!(r.new_raw_string_iterator(units.clone()).is_err());assert_eq!(r.objects.len(),objects);assert_eq!(r.value_bytes,retained);clean(&r);
 r.begin_job();let id=r.new_raw_string_iterator(units).unwrap();assert_eq!(r.value_bytes,retained+bytes);for _ in 0..64{assert!(matches!(r.next_native_iterator(id,&mut NoHost).unwrap(),Some(Value::StringUnits(v)) if v==[0xd800]));}assert!(r.next_native_iterator(id,&mut NoHost).unwrap().is_none());assert_eq!(r.value_bytes,retained);assert!(r.next_native_iterator(id,&mut NoHost).unwrap().is_none());assert_eq!(r.value_bytes,retained);clean(&r);
}
#[test]
fn raw_string_iterator_step_refusal_keeps_cursor_and_fresh_job_recovers(){
 let mut r=Runtime::for_capacity_test();for units in [vec![0xd800],vec![0xd83d,0xde00,0xd800]]{r.begin_job();let id=r.new_raw_string_iterator(units.clone()).unwrap();let charge=if units.len()==1{2}else{4};r.copy_bytes=charge-1;let e=r.next_native_iterator(id,&mut NoHost).unwrap_err();assert!(e.exception.is_none());assert_eq!(r.objects[id].iterator.as_ref().unwrap().next,0);assert!(r.objects[id].iterator.as_ref().unwrap().text.is_some());clean(&r);r.begin_job();let v=r.next_native_iterator(id,&mut NoHost).unwrap().unwrap();if charge==2{assert!(matches!(v,Value::StringUnits(v) if v==[0xd800]));}else{assert!(matches!(v,Value::String(v) if v=="\u{1f600}"));assert!(matches!(r.next_native_iterator(id,&mut NoHost).unwrap(),Some(Value::StringUnits(v)) if v==[0xd800]));}assert!(r.next_native_iterator(id,&mut NoHost).unwrap().is_none());clean(&r);}
 r.begin_job();r.execute(r#"if(Array.from('\ud800X')[0]!=='\ud800')throw 'fresh consumer';"#,&mut NoHost).unwrap();clean(&r);
}
