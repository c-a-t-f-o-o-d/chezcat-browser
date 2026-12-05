//! Deletion through admitted ordinary Proxy targets preserves exact keys and live invariants.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}

#[test]
fn proxy_deletion_dynamic_inherited_trap_exact_keys_and_once_conversion(){
 let mut runtime=Runtime::for_test();runtime.execute(r#"
var target={x:1},parent={},handler=Object.create(parent),p=new Proxy(target,handler),lookups=0,calls=0,converted=0,expected;
Object.defineProperty(parent,'deleteProperty',{configurable:true,get:function(){if(this!==handler)throw 'getter receiver';lookups++;return function(t,key){'use strict';if(this!==handler||t!==target||arguments.length!==2||key!==expected)throw 'trap inputs';calls++;return Reflect.deleteProperty(t,key);};}});
var raw=String.fromCharCode(120,0xd800),symbol=Symbol('exact');target[raw]=2;target[symbol]=3;
for(var key of ['x',raw,symbol]){expected=key;if(Reflect.deleteProperty(p,key)!==true||Object.hasOwn(target,key))throw 'exact deletion';}
target.once=4;expected='once';var key={};key[Symbol.toPrimitive]=function(hint){if(hint!=='string')throw 'hint';converted++;return 'once';};
if(!Reflect.deleteProperty(p,key)||converted!==1||calls!==4||lookups!==4||Object.hasOwn(target,'once'))throw 'conversion count';
delete parent.deleteProperty;Object.defineProperty(target,'accessor',{configurable:true,get:function(){throw 'deletion read value';}});target[raw]=5;target[symbol]=6;if(!Reflect.deleteProperty(p,'accessor')||Object.hasOwn(target,'accessor')||!Reflect.deleteProperty(p,raw)||!Reflect.deleteProperty(p,symbol)||Object.hasOwn(target,raw)||Object.hasOwn(target,symbol))throw 'getter free exact fallback';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
 let wrapper=runtime.objects.iter().find(|object|object.proxy.is_some()).unwrap();
 assert!(wrapper.properties.is_empty()&&wrapper.symbol_properties.is_empty());
}

#[test]
fn proxy_deletion_boolean_refusal_and_strict_operator_policy(){
 Runtime::for_test().execute(r#"
var target={},handler={deleteProperty:function(){return 0;}},p=new Proxy(target,handler);Object.defineProperty(target,'fixed',{value:7});Object.preventExtensions(target);
if(Reflect.deleteProperty(p,'fixed')!==false||delete p.fixed!==false)throw 'false result';
var caught;try{(function(){'use strict';delete p.fixed;})();}catch(e){caught=e;}if(!(caught instanceof TypeError)||target.fixed!==7)throw 'strict refusal';
handler.deleteProperty=null;if(Reflect.deleteProperty(p,'fixed')!==false||Reflect.deleteProperty(p,'absent')!==true)throw 'null fallback';
"#,&mut NoHost).unwrap();
}

#[test]
fn proxy_deletion_truthy_results_check_live_descriptors_and_extensibility(){
 Runtime::for_test().execute(r#"
var target={x:1},handler={deleteProperty:function(t,key){Object.defineProperty(t,key,{configurable:false});return {}; }},p=new Proxy(target,handler),caught;
try{Reflect.deleteProperty(p,'x');}catch(e){caught=e;}if(!(caught instanceof TypeError)||target.x!==1)throw 'newly fixed invariant';
var closed={x:2},q=new Proxy(closed,{deleteProperty:function(t){Object.preventExtensions(t);return true;}});caught=undefined;try{Reflect.deleteProperty(q,'x');}catch(e){caught=e;}if(!(caught instanceof TypeError)||closed.x!==2||Object.isExtensible(closed))throw 'live closed invariant';
var removed={x:3},r=new Proxy(removed,{deleteProperty:function(t,key){delete t[key];Object.preventExtensions(t);return 'truthy';}});if(!Reflect.deleteProperty(r,'x')||Object.hasOwn(removed,'x')||Object.isExtensible(removed)||!Reflect.deleteProperty(r,'missing'))throw 'absent before extensibility';
var configurable={x:4},s=new Proxy(configurable,{deleteProperty:function(){return {};}});if(!Reflect.deleteProperty(s,'x')||configurable.x!==4)throw 'truthy need not delete configurable open target';
"#,&mut NoHost).unwrap();
}

#[test]
fn proxy_deletion_abrupt_lookup_callability_callback_and_strictness(){
 let mut runtime=Runtime::for_test();runtime.execute(r#"
var target={x:1},handler={},p=new Proxy(target,handler),marker={},caught,fixed={};Object.defineProperty(fixed,'x',{value:2});
Object.defineProperty(handler,'deleteProperty',{configurable:true,get:function(){throw marker;}});try{Reflect.deleteProperty(p,'x');}catch(e){caught=e;}if(caught!==marker)throw 'lookup identity';
Object.defineProperty(handler,'deleteProperty',{configurable:true,writable:true,value:7});caught=undefined;try{Reflect.deleteProperty(p,'x');}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'callability';
handler.deleteProperty=function(){'use strict';var refused;try{delete fixed.x;}catch(e){refused=e;}if(!(refused instanceof TypeError))throw 'callback strictness';target.effect=9;throw marker;};caught=undefined;try{Reflect.deleteProperty(p,'x');}catch(e){caught=e;}if(caught!==marker||target.effect!==9||target.x!==1)throw 'callback identity and effects';
handler.deleteProperty=undefined;if(!Reflect.deleteProperty(p,'x')||Object.hasOwn(target,'x'))throw 'fallback recovery';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}

#[test]
fn proxy_deletion_generic_pop_and_abrupt_later_write_keep_prior_deletion(){
 Runtime::for_test().execute(r#"
var target={0:17,1:23,length:2},p=new Proxy(target,{});if(Array.prototype.pop.call(p)!==23||target.length!==1||Object.hasOwn(target,'1')||target[0]!==17)throw 'generic pop';
var marker={},other={0:31,length:1},q=new Proxy(other,{set:function(t,key){if(t!==other||key!=='length')throw 'set inputs';throw marker;}}),caught;try{Array.prototype.pop.call(q);}catch(e){caught=e;}if(caught!==marker||Object.hasOwn(other,'0')||other.length!==1)throw 'later write keeps deletion';
var refused={0:41,length:1},r=new Proxy(refused,{deleteProperty:function(){return false;}});caught=undefined;try{Array.prototype.pop.call(r);}catch(e){caught=e;}if(!(caught instanceof TypeError)||refused[0]!==41||refused.length!==1)throw 'generic deletion throws on false';
"#,&mut NoHost).unwrap();
}

#[test]
fn proxy_deletion_later_unsupported_descriptor_keeps_prior_effects(){
 let mut runtime=Runtime::for_test();runtime.execute("var target={0:31,length:1},calls=0,p=new Proxy(target,{getOwnPropertyDescriptor:function(){calls++;throw 'must remain refused';}});",&mut NoHost).unwrap();
 let error=runtime.execute("Array.prototype.pop.call(p);",&mut NoHost).unwrap_err();assert!(error.contains("Proxy getOwnPropertyDescriptor trap is not implemented"),"{error}");assert!(runtime.transient_registration_is_empty());
 runtime.begin_job();runtime.execute("if(calls||Object.hasOwn(target,'0')||target.length!==1)throw 'prior deletion and unsupported trap boundary';",&mut NoHost).unwrap();
}

#[test]
fn proxy_deletion_copy_refusal_restores_roots_and_fresh_job_recovers(){
 let mut runtime=Runtime::for_test();runtime.execute("var target={},calls=0,raw=String.fromCharCode(120,0xd800),p=new Proxy(target,{deleteProperty:function(t,key){calls++;return Reflect.deleteProperty(t,key);}});target[raw]=17;",&mut NoHost).unwrap();
 runtime.begin_job();runtime.copy_bytes=0;
 let error=runtime.execute("Reflect.deleteProperty(p,raw);",&mut NoHost).unwrap_err();assert!(error.contains("copy work limit"),"{error}");assert!(runtime.transient_registration_is_empty());
 runtime.begin_job();runtime.execute("if(calls||target[raw]!==17||!Reflect.deleteProperty(p,raw)||calls!==1||Object.hasOwn(target,raw))throw 'fresh deletion recovery';",&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}
