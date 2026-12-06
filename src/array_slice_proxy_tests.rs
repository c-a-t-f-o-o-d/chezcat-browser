//! Original ordinary-Proxy slice receivers, live presence and realm boundaries.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();let strict=r.strict;r.execute(s,&mut NoHost).unwrap();assert_eq!(r.strict,strict);assert!(r.transient_registration_is_empty());}
#[test]
fn array_slice_proxy_exact_length_bounds_has_get_order_and_receivers(){
 check(r#"var target={0:'A',2:'C',length:3},order=[],handler={get:function(t,k,receiver){if(this!==handler||receiver!==proxy)throw 'Get receiver';if(k==='constructor')throw 'species';order.push('G'+k);return t[k];},has:function(t,k){if(this!==handler)throw 'Has receiver';order.push('H'+k);return k in t;}},proxy=new Proxy(target,handler),start={valueOf:function(){order.push('I');return 0;}},end={valueOf:function(){order.push('E');return 3;}};var result=Array.prototype.slice.call(proxy,start,end);if(order.join(',')!=='Glength,I,E,H0,G0,H1,H2,G2'||result.length!==3||result[0]!=='A'||Object.hasOwn(result,'1')||result[2]!=='C'||Object.getPrototypeOf(result)!==Array.prototype)throw 'slice order';"#);
}
#[test]
fn array_slice_proxy_sparse_inherited_raw_values_and_constructor_nonobservation(){
 check(r#"var key=Symbol('raw'),object={},proto={1:'inherited'},target=Object.create(proto);target[0]='\ud800';target[2]=key;target[3]=object;target.length=5;Object.defineProperty(target,'constructor',{get:function(){throw 'target constructor';}});var proxy=new Proxy(target,{get:function(t,k){if(k==='constructor')throw 'proxy constructor';return t[k];},has:function(t,k){return k in t;}});var result=Array.prototype.slice.call(proxy);if(result.length!==5||result[0]!=='\ud800'||result[1]!=='inherited'||result[2]!==key||result[3]!==object||Object.hasOwn(result,'4')||!Object.hasOwn(result,'1')||target.length!==5)throw 'raw sparse';var d=Object.getOwnPropertyDescriptor(result,'2');if(!d.writable||!d.enumerable||!d.configurable)throw 'own result data';if(Array.prototype.slice.call(proxy,-2)[0]!==object||Array.prototype.slice.call(proxy,3,1).length!==0)throw 'relative bounds';"#);
}
#[test]
fn array_slice_proxy_captured_length_conversion_and_live_indices(){
 check(r#"var target={0:'A',1:'B',2:'C',length:3},order='',proxy=new Proxy(target,{get:function(t,k){if(k==='length'){order+='L';return {valueOf:function(){order+='N';return t.length;}};}if(k==='0'){delete t[1];t[2]='Z';}return t[k];},has:function(t,k){order+='H'+k;return k in t;}}),start={valueOf:function(){order+='I';target.length=9;target[3]='late';return 0;}};var result=Array.prototype.slice.call(proxy,start);if(order!=='LNIH0H1H2'||result.length!==3||result[0]!=='A'||Object.hasOwn(result,'1')||result[2]!=='Z'||target.length!==9)throw 'captured live';"#);
}
#[test]
fn array_slice_proxy_abrupt_has_get_and_revocation_preserve_identity(){
 check(r#"for(var mode of ['has','get']){var marker={},target={0:'A',1:'B',length:2},proxy=new Proxy(target,{get:function(t,k){if(mode==='get'&&k==='1')throw marker;return t[k];},has:function(t,k){if(mode==='has'&&k==='1')throw marker;return k in t;}}),caught=undefined;try{Array.prototype.slice.call(proxy);}catch(e){caught=e;}if(caught!==marker||target[0]!=='A'||target[1]!=='B'||target.length!==2)throw 'abrupt identity';}var pair=Proxy.revocable({0:'A',1:'B',length:2},{get:function(t,k){if(k==='0')pair.revoke();return t[k];}}),caught=undefined;try{Array.prototype.slice.call(pair.proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'revocation';"#);
}
#[test]
fn array_slice_proxy_same_source_getter_reentry(){
 check(r#"var target={0:'A',1:'B',length:2},busy=false,inner,order='',proxy=new Proxy(target,{get:function(t,k){if(k==='0'){order+=busy?'I':'O';if(!busy){busy=true;inner=Array.prototype.slice.call(proxy,0,1);busy=false;}}return t[k];}});var outer=Array.prototype.slice.call(proxy);if(order!=='OI'||outer===inner||outer.join('')!=='AB'||inner.join('')!=='A'||target.length!==2||target[0]!=='A')throw 'reentry';"#);
}
#[test]
fn array_slice_proxy_capacity_fatal_roots_and_fresh_jobs(){
 let mut r=Runtime::for_test();r.execute("var target={0:'A',1:'B',length:2},fatal=true,reads=0,proxy=new Proxy(target,{get:function(t,k){if(k==='1'&&fatal){while(true){}}return t[k];},has:function(t,k){reads++;return k in t;}});",&mut NoHost).unwrap();let limit=r.limits.heap.array_length;r.limits.heap.array_length=1;r.begin_job();let error=r.execute("Array.prototype.slice.call(proxy);",&mut NoHost).unwrap_err();assert!(error.contains("Array"),"{error}");assert!(r.transient_registration_is_empty());r.limits.heap.array_length=limit;r.begin_job();r.execute("if(reads!==0)throw 'capacity before indices';",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let error=r.execute("Array.prototype.slice.call(proxy);",&mut NoHost).unwrap_err();assert!(error.contains("2048"),"{error}");assert!(r.transient_registration_is_empty());r.limits.steps=steps;r.begin_job();r.execute("if(target[0]!=='A'||target[1]!=='B'||target.length!==2)throw 'fatal source';fatal=false;var result,tail=0;Promise.resolve().then(function(){result=Array.prototype.slice.call(proxy);});Promise.resolve().then(function(){tail++;});",&mut NoHost).unwrap();assert!(r.microtask_checkpoint(&mut NoHost).unwrap().is_empty());r.begin_job();r.execute("if(result.join('')!=='AB'||tail!==1)throw 'fresh queue';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn array_slice_proxy_callee_array_error_and_caller_traps_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();let method=r.with_intrinsic_realm(Some(realm),|r|{let a=r.binding_value(r.global_environment,"Array")?;let p=r.read_property(&a,"prototype",&mut NoHost)?;r.read_property(&p,"slice",&mut NoHost)}).unwrap();let array=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"Array")).unwrap();let error=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"TypeError")).unwrap();r.define_global("ChildSlice",method).unwrap();r.define_global("ChildArray",array).unwrap();r.define_global("ChildTypeError",error).unwrap();r.execute(r#"var target={0:'A',length:1},proxy=new Proxy(target,{get:function(t,k,receiver){if(receiver!==proxy||Object.getPrototypeOf([])!==Array.prototype)throw 'Get caller realm';if(k==='constructor')throw 'nonArray species';return t[k];},has:function(t,k){if(Object.getPrototypeOf([])!==Array.prototype)throw 'Has caller realm';return k in t;}});var result=ChildSlice.call(proxy);if(Object.getPrototypeOf(result)!==ChildArray.prototype||result[0]!=='A'||result.length!==1)throw 'callee Array';var caught;try{ChildSlice.call(proxy,Symbol('bound'));}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||caught instanceof TypeError||Object.getPrototypeOf([])!==Array.prototype)throw 'callee error restore';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert!(r.transient_registration_is_empty());
}
