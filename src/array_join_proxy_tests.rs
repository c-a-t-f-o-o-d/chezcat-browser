//! Original ordinary-Proxy join and toString observable conversion witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn array_join_proxy_captured_length_separator_then_live_gets_without_has(){
 check(r#"var trace=[],target={0:'A',1:'B',length:2},handler={get:function(t,k,r){if(this!==handler||r!==p)throw 'Get receiver';trace.push('G'+k);if(k==='length')return {valueOf:function(){trace.push('L');return 2;}};return t[k];},has:function(){throw 'Has';},set:function(){throw 'source Set';}},p=new Proxy(target,handler),sep={toString:function(){trace.push('S');target.length=0;target[1]='C';return '-';}};if(Array.prototype.join.call(p,sep)!=='A-C'||trace.join(',')!=='Glength,L,S,G0,G1'||target.length!==0)throw 'capture/order/live';"#);
}
#[test]
fn array_join_proxy_raw_units_nullish_holes_and_inherited_values(){
 check(r#"var proto={1:'\ud800'},t=Object.create(proto);t[0]='\udfff';t[2]=null;t.length=4;Object.defineProperty(t,'constructor',{get:function(){throw 'constructor';}});var p=new Proxy(t,{has:function(){throw 'Has';}});if(Array.prototype.join.call(p,'\0')!=='\udfff\0\ud800\0\0'||Array.prototype.join.call(p,'')!=='\udfff\ud800'||Array.prototype.join.call(p,undefined)!=='\udfff,\ud800,,')throw 'raw inherited holes';if(Object.hasOwn(t,'1')||Object.hasOwn(t,'3'))throw 'source unchanged';"#);
}
#[test]
fn array_join_proxy_abrupt_and_revocation_preserve_order(){
 check(r#"var marker={},trace=[],p=new Proxy({0:'A',1:'B',length:2},{get:function(t,k){trace.push(k);if(k==='0')return {toString:function(){throw marker;}};return t[k];}}),caught;try{Array.prototype.join.call(p);}catch(e){caught=e;}if(caught!==marker||trace.join(',')!=='length,0')throw 'abrupt conversion';var calls=0,rev=Proxy.revocable({length:0},{get:function(t,k){rev.revoke();return t[k];}});if(Array.prototype.join.call(rev.proxy,{toString:function(){calls++;return '-';}})!==''||calls!==1)throw 'empty separator conversion after revocation';rev=Proxy.revocable({0:'A',length:1},{get:function(t,k){if(k==='length')rev.revoke();return t[k];}});caught=undefined;try{Array.prototype.join.call(rev.proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'revoked indexed Get';"#);
}
#[test]
fn array_join_proxy_same_source_reentry_keeps_outer_saved_value(){
 check(r#"var busy=false,inner,target={0:'A',1:'B',length:2},p=new Proxy(target,{get:function(t,k){var value=t[k];if(k==='0'&&!busy){busy=true;inner=Array.prototype.join.call(p,'/');busy=false;t[1]='C';}return value;}});if(Array.prototype.join.call(p,'-')!=='A-C'||inner!=='A/B'||target[1]!=='C')throw 'reentrant saved value';"#);
}
#[test]
fn array_join_proxy_capacity_fatal_conversion_and_fresh_jobs(){
 let mut r=Runtime::for_test();r.execute("var bad=true,calls=0,published,sepCalls=0,target={0:{toString:function(){calls++;published=p;target.kept=9;if(bad)while(true){}return 'A';}},1:'B',length:2},p=new Proxy(target,{}),sep={toString:function(){sepCalls++;return '-';}};",&mut NoHost).unwrap();let length=r.limits.heap.array_length;r.limits.heap.array_length=1;r.begin_job();let error=r.execute("Array.prototype.join.call(p,sep);",&mut NoHost).unwrap_err();assert!(error.contains("Array-like length limit"),"{error}");assert!(r.transient_registration_is_empty());r.limits.heap.array_length=length;r.begin_job();r.execute("if(calls||sepCalls)throw 'guard';",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let error=r.execute("Array.prototype.join.call(p,sep);",&mut NoHost).unwrap_err();assert!(error.contains("2048"),"{error}");assert!(r.transient_registration_is_empty());r.limits.steps=steps;r.begin_job();r.execute("if(published!==p||target.kept!==9||calls!==1)throw 'fatal effects';bad=false;var answer,tail=0;Promise.resolve().then(function(){answer=Array.prototype.join.call(p,'/');});Promise.resolve().then(function(){tail++;});",&mut NoHost).unwrap();assert!(r.microtask_checkpoint(&mut NoHost).unwrap().is_empty());r.begin_job();r.execute("if(answer!=='A/B'||tail!==1)throw 'fresh jobs';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn array_join_proxy_callee_errors_caller_traps_and_conversions(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();let method=r.with_intrinsic_realm(Some(realm),|r|{let a=r.binding_value(r.global_environment,"Array")?;let p=r.read_property(&a,"prototype",&mut NoHost)?;r.read_property(&p,"join",&mut NoHost)}).unwrap();r.define_global("ChildJoin",method).unwrap();let error=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"TypeError")).unwrap();r.define_global("ChildTypeError",error).unwrap();r.execute(r#"var target={0:{toString:function(){if(Object.getPrototypeOf([])!==Array.prototype)throw 'conversion realm';return 'A';}},length:1},p=new Proxy(target,{get:function(t,k,r){if(r!==p||Object.getPrototypeOf([])!==Array.prototype)throw 'caller trap';return t[k];}});if(ChildJoin.call(p)!=='A')throw 'join';var caught;try{ChildJoin.call(p,Symbol('separator'));}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||caught instanceof TypeError||Object.getPrototypeOf([])!==Array.prototype)throw 'callee error restore';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert!(r.transient_registration_is_empty());
}
#[test]
fn array_join_proxy_to_string_delegates_exact_receiver_or_brand_fallback(){
 check(r#"var calls=0,reads=[],target={join:function(){if(this!==p||arguments.length!==0)throw 'join call';calls++;return 17;}},p=new Proxy(target,{get:function(t,k){reads.push(k);return t[k];}});if(Array.prototype.toString.call(p)!==17||calls!==1||reads.join(',')!=='join')throw 'delegate raw return';target.join=7;if(Array.prototype.toString.call(p)!=='[object Object]')throw 'fallback';reads=[];var a=new Proxy({0:1,1:2,length:2,join:Array.prototype.join},{get:function(t,k){reads.push(k);return t[k];}});if(Array.prototype.toString.call(a)!=='1,2'||reads.join(',')!=='join,length,0,1')throw 'ordinary Proxy builtin join';"#);
}
